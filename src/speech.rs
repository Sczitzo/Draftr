//! Speech-to-text. Two engines:
//! 1. The bundled native runtime: transcribe.dll (v0.6.0, with v0.4.2 fallback) supporting
//!    Parakeet Unified 0.6B, Parakeet Ultra 0.6B, Cohere Transcribe 2.0 Nano, and Qwen3-ASR 1.7B GGUF models directly.
//! 2. A whisper.cpp server or command-line program, if the person points us at one.

use crate::storage::{Settings, SpeechChoice};
use std::collections::VecDeque;
use std::ffi::{c_char, c_void, CStr, CString};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const SAMPLE_RATE: usize = 16_000;
/// Target audio slice per `whisper-server` request (`8.5 s`), with a `9.6 s` pause-lookahead
/// ceiling leaving `0.64 s` headroom inside fixed `-ac 512` (`10.24 s` = `163,840` samples).
pub const WHISPER_SERVER_MAX_CHUNK_SAMPLES: usize = 8 * SAMPLE_RATE + SAMPLE_RATE / 2;
pub const WHISPER_SERVER_HEADROOM_MAX_SAMPLES: usize = 9 * SAMPLE_RATE + (3 * SAMPLE_RATE) / 5;
pub const WHISPER_SERVER_SEARCH_MIN_SAMPLES: usize = 6 * SAMPLE_RATE;
const WHISPER_SERVER_LOOKBACK_MIN_SAMPLES: usize = 3 * SAMPLE_RATE + SAMPLE_RATE / 2;
const WHISPER_SERVER_AUDIO_CTX: usize = 512;
#[cfg(target_os = "macos")]
const WHISPER_SERVER_HEALTH_TIMEOUT: Duration = Duration::from_secs(30);
#[cfg(not(target_os = "macos"))]
const WHISPER_SERVER_HEALTH_TIMEOUT: Duration = Duration::from_secs(15);
const WHISPER_SERVER_INFER_TIMEOUT: Duration = Duration::from_secs(60);
const WHISPER_STDERR_CAP: usize = 8 * 1024;

pub enum Speech {
    Dll(DllEngine),
    WhisperServer(WhisperServerEngine),
    Cli { exe: PathBuf, model: PathBuf, threads: i32, language: String },
    #[cfg(target_os = "macos")]
    PipeWorker(WhisperPipeWorker),
    #[cfg(target_os = "macos")]
    AppleSpeech(crate::macos_speech::AppleSpeechEngine),
    #[cfg(target_os = "macos")]
    Qwen3Asr(crate::qwen3_asr::Qwen3AsrEngine),
}

impl Speech {
    pub fn label(&self) -> String {
        match self {
            Speech::Dll(e) => e.profile.label.clone(),
            Speech::WhisperServer(srv) => format!(
                "whisper.cpp · {}",
                srv.model.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
            ),
            Speech::Cli { model, .. } => format!(
                "whisper.cpp · {}",
                model.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
            ),
            #[cfg(target_os = "macos")]
            Speech::PipeWorker(w) => format!("whisper.cpp · Metal · {}", w.model_label()),
            #[cfg(target_os = "macos")]
            Speech::AppleSpeech(e) => e.label(),
            #[cfg(target_os = "macos")]
            Speech::Qwen3Asr(e) => e.label(),
        }
    }

    /// Whether `live_preview` can commit incremental finalized pieces while speaking.
    pub fn supports_live_preview(&self) -> bool {
        #[cfg(target_os = "macos")]
        {
            matches!(
                self,
                Speech::Dll(_)
                    | Speech::WhisperServer(_)
                    | Speech::PipeWorker(_)
                    | Speech::AppleSpeech(_)
                    | Speech::Qwen3Asr(_)
            )
        }
        #[cfg(not(target_os = "macos"))]
        {
            matches!(self, Speech::Dll(_) | Speech::WhisperServer(_))
        }
    }

    /// Whether `live_preview` should also run speculative mid-sentence tail transcription.
    pub fn supports_speculative_tail(&self) -> bool {
        match self {
            Speech::Dll(e) => e.profile.speculative_tail,
            #[cfg(target_os = "macos")]
            Speech::WhisperServer(_) | Speech::PipeWorker(_) | Speech::AppleSpeech(_) => true,
            _ => false,
        }
    }

    /// Whether live dictation should wait for longer pieces with this model.
    pub fn prefers_long_pieces(&self) -> bool {
        matches!(self, Speech::Dll(e) if e.profile.long_pieces)
    }

    /// Forgets earlier gaps and sets how loud speech is in the current recording.
    pub fn start_speech_check(&mut self, silence_rms: f32) {
        if let Speech::Dll(e) = self {
            e.missed = Gap::None;
            e.silence_rms = silence_rms;
        }
    }

    /// What stayed blank in a recognized recording even after a retry. Asking again gives nothing.
    pub fn take_missed(&mut self) -> Gap {
        match self {
            Speech::Dll(e) => std::mem::take(&mut e.missed),
            _ => Gap::None,
        }
    }

    /// `(max_chunk_samples, search_min_samples)` used by `live_preview` commit cuts.
    pub fn live_chunk_bounds(&self) -> (usize, usize) {
        match self {
            Speech::Dll(_) => (18 * SAMPLE_RATE, 15 * SAMPLE_RATE),
            Speech::WhisperServer(_) | Speech::Cli { .. } => {
                (WHISPER_SERVER_HEADROOM_MAX_SAMPLES, WHISPER_SERVER_SEARCH_MIN_SAMPLES)
            }
            #[cfg(target_os = "macos")]
            Speech::PipeWorker(_) => (18 * SAMPLE_RATE, 15 * SAMPLE_RATE),
            #[cfg(target_os = "macos")]
            Speech::AppleSpeech(_) | Speech::Qwen3Asr(_) => (15 * SAMPLE_RATE, 12 * SAMPLE_RATE),
        }
    }

    /// Updates the configured speech language in-place without reloading the engine.
    pub fn set_language(&mut self, language: &str) {
        let normalized = crate::storage::normalize_speech_language(language);
        match self {
            Speech::Dll(e) => e.language = normalized,
            Speech::WhisperServer(srv) => srv.language = normalized,
            Speech::Cli { language: lang, .. } => *lang = normalized,
            #[cfg(target_os = "macos")]
            Speech::PipeWorker(w) => w.set_language(&normalized),
            #[cfg(target_os = "macos")]
            Speech::AppleSpeech(e) => e.set_language(&normalized),
            #[cfg(target_os = "macos")]
            Speech::Qwen3Asr(e) => e.set_language(&normalized),
        }
    }

    /// Unloads a heavy GPU speech worker (e.g., Qwen3-ASR 1.7B) when idle past `idle_limit`.
    /// Returns `true` if a loaded worker was actually torn down.
    pub fn unload_idle_gpu(&mut self, idle_limit: Duration) -> bool {
        match self {
            Speech::Dll(e) => e.unload_idle_gpu(idle_limit),
            _ => false,
        }
    }

    /// Immediately unloads a heavy GPU speech worker (e.g., Qwen3-ASR 1.7B) to free VRAM.
    pub fn unload_heavy_gpu_now(&mut self) -> bool {
        match self {
            Speech::Dll(e) => e.unload_heavy_gpu_now(),
            _ => false,
        }
    }

    pub fn transcribe(&mut self, samples: &[f32], vocab: &str) -> Result<String, String> {
        self.transcribe_cancelable(samples, vocab, None)
    }

    pub fn transcribe_cancelable(
        &mut self,
        samples: &[f32],
        vocab: &str,
        cancel: Option<&std::sync::atomic::AtomicBool>,
    ) -> Result<String, String> {
        self.transcribe_inner(samples, vocab, cancel, false)
    }

    pub(crate) fn transcribe_smart(
        &mut self, samples: &[f32], vocab: &str, finishing: bool,
    ) -> Result<String, String> {
        self.transcribe_inner(samples, vocab, None, finishing)
    }

    fn transcribe_inner(
        &mut self, samples: &[f32], vocab: &str,
        cancel: Option<&std::sync::atomic::AtomicBool>, finishing: bool,
    ) -> Result<String, String> {
        let is_canceled = || cancel.is_some_and(|c| c.load(std::sync::atomic::Ordering::Acquire));
        match self {
            Speech::Dll(e) => {
                let chunks = if e.profile.long_pieces { split_long_chunks(samples) } else { split_chunks(samples) };
                let (text, missed) = transcribe_chunks(&chunks, e.silence_rms, is_canceled, |chunk| e.run(chunk, vocab, finishing))?;
                e.missed = e.missed.max(missed);
                Ok(text)
            }
            Speech::WhisperServer(srv) => srv.transcribe_cancelable(samples, vocab, cancel),
            Speech::Cli { exe, model, threads, language } => {
                if is_canceled() {
                    return Err("Cancelled.".into());
                }
                run_cli(exe, model, *threads, language, samples, vocab)
            }
            #[cfg(target_os = "macos")]
            Speech::PipeWorker(w) => {
                let mut parts = Vec::new();
                for chunk in split_chunks(samples) {
                    if is_canceled() {
                        return Err("Cancelled.".into());
                    }
                    if rms(chunk) < 1e-4 {
                        continue;
                    }
                    let t = w.run(chunk, vocab)?;
                    if !t.is_empty() {
                        parts.push(t);
                    }
                }
                Ok(parts.join(" "))
            }
            #[cfg(target_os = "macos")]
            Speech::AppleSpeech(e) => {
                if is_canceled() {
                    return Err("Cancelled.".into());
                }
                e.transcribe(samples, vocab)
            }
            #[cfg(target_os = "macos")]
            Speech::Qwen3Asr(e) => {
                if is_canceled() {
                    return Err("Cancelled.".into());
                }
                e.transcribe(samples, vocab)
            }
        }
    }
}

/// Recognizes each chunk in order. The gap says what stayed blank although other parts were recognized.
fn transcribe_chunks(
    chunks: &[&[f32]],
    silence_rms: f32,
    is_canceled: impl Fn() -> bool,
    mut run: impl FnMut(&[f32]) -> Result<String, String>,
) -> Result<(String, Gap), String> {
    let mut parts = Vec::new();
    let mut missed = Gap::None;
    for chunk in chunks {
        if is_canceled() {
            return Err("Cancelled.".into());
        }
        if rms(chunk) < 1e-4 {
            continue;
        }
        let heard_before = !parts.is_empty();
        let t = run(chunk)?;
        if !t.is_empty() {
            parts.push(t);
            continue;
        }
        let mut voiced = voiced_samples(chunk, silence_rms);
        if voiced < RETRY_VOICED {
            continue;
        }
        let mut speech = speech_samples(chunk, silence_rms);
        // The same audio gives the same blank, so listen once more in two parts.
        if chunk.len() >= 4 * SAMPLE_RATE {
            (voiced, speech) = (0, 0);
            for part in split_chunks_max(chunk, chunk.len() * 6 / 10, chunk.len() * 4 / 10) {
                if is_canceled() {
                    return Err("Cancelled.".into());
                }
                // This second try is a bonus, so a failure here must not cost the chunks before it.
                // A live piece is one chunk, and there the error makes Finish listen to it all again.
                let t = match run(part) {
                    Err(e) if !heard_before || is_canceled() => return Err(e),
                    Err(_) => {
                        missed = Gap::Speech;
                        String::new()
                    }
                    Ok(t) => t,
                };
                if t.is_empty() {
                    voiced += voiced_samples(part, silence_rms);
                    speech += speech_samples(part, silence_rms);
                } else {
                    parts.push(t);
                }
            }
        }
        missed = missed.max(Gap::from_samples(voiced, speech));
    }
    // A fully blank result is the caller's to report.
    Ok((parts.join(" "), if parts.is_empty() { Gap::None } else { missed }))
}

/// Enough sound for a short word: worth asking the model again when it returned nothing.
pub(crate) const RETRY_VOICED: usize = SAMPLE_RATE / 4;
/// Enough sound to tell the user that words may be missing. A click or cough is shorter.
pub(crate) const MISSED_VOICED: usize = SAMPLE_RATE;

/// How many samples sit in 10 ms frames at or above `threshold`.
pub(crate) fn voiced_samples(s: &[f32], threshold: f32) -> usize {
    s.chunks(160).filter(|w| rms(w) >= threshold).map(<[f32]>::len).sum()
}

/// Like [`voiced_samples`], but steady noise, such as a fan, doesn't count however loud it is.
/// Speech gets louder and softer with each syllable, so even without a pause about half of it stands
/// out from its softest moments, and that half counts double. Steady noise never stands out.
fn speech_samples(s: &[f32], threshold: f32) -> usize {
    const FRAME: usize = SAMPLE_RATE * 60 / 1000;
    // A high-pass near 150 Hz. The rumble and hum below it swing too slowly to look steady.
    const KEEP: f32 = 0.94;
    let (mut before, mut high) = (0.0, 0.0);
    let clear: Vec<f32> = s
        .iter()
        .map(|&v| {
            high = KEEP * (high + v - before);
            before = v;
            high
        })
        .collect();
    let levels: Vec<(f32, f32, usize)> =
        s.chunks(FRAME).zip(clear.chunks(FRAME)).map(|(raw, clear)| (rms(raw), rms(clear), raw.len())).collect();
    // Digital silence is padding or a closed microphone, not the sound of the room.
    let mut heard: Vec<f32> = levels.iter().filter(|l| l.0 >= 1e-4).map(|l| l.1).collect();
    heard.sort_by(f32::total_cmp);
    let floor = heard.get(heard.len() / 10).copied().unwrap_or(0.0);
    let standing_out: usize = levels.iter().filter(|l| l.0 >= threshold && l.1 >= floor * 1.5).map(|l| l.2).sum();
    voiced_samples(s, threshold).min(standing_out * 2)
}

/// What a part held that the model left blank. Later ones are worse, so the worst can be kept.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Gap {
    /// Silence, a click or a cough.
    #[default]
    None,
    /// Steady noise, as far as Draftr can tell. Worth hearing again, but no reason to alarm anyone.
    Noise,
    /// Enough speech to tell the user that words may be missing.
    Speech,
}

impl Gap {
    fn from_samples(voiced: usize, speech: usize) -> Self {
        match (voiced >= MISSED_VOICED, speech >= MISSED_VOICED) {
            (false, _) => Gap::None,
            (true, false) => Gap::Noise,
            (true, true) => Gap::Speech,
        }
    }

    pub(crate) fn in_blank(s: &[f32], threshold: f32) -> Self {
        Gap::from_samples(voiced_samples(s, threshold), speech_samples(s, threshold))
    }
}

/// Fluent sound that gets louder and softer like syllables, without a pause. It starts at `level`.
#[cfg(test)]
pub(crate) fn test_syllables(level: f32, len: usize) -> Vec<f32> {
    let (syllable, loud) = (SAMPLE_RATE / 4, SAMPLE_RATE * 3 / 20);
    (0..len)
        .map(|i| if i % syllable < loud { level } else { level * 0.5 })
        .enumerate()
        .map(|(i, v)| if i % 16 < 8 { v } else { -v })
        .collect()
}

/// A fan or air conditioner: a rumble, a hum and some hiss, with an average loudness of `level`.
#[cfg(test)]
pub(crate) fn test_fan(level: f32, len: usize) -> Vec<f32> {
    let (mut seed, mut rumble) = (1_u32, 0.0);
    let sound: Vec<f32> = (0..len)
        .map(|i| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let hiss = (seed >> 8) as f32 / 8_388_608.0 - 1.0;
            rumble = rumble * 0.99 + hiss;
            let hum = (i as f32 * 120.0 / SAMPLE_RATE as f32 * std::f32::consts::TAU).sin();
            rumble + 2.0 * hum
        })
        .collect();
    let gain = level / rms(&sound).max(f32::MIN_POSITIVE);
    sound.iter().map(|v| v * gain).collect()
}

pub fn rms(s: &[f32]) -> f32 {
    if s.is_empty() {
        return 0.0;
    }
    (s.iter().map(|x| (*x as f64) * (*x as f64)).sum::<f64>() / s.len() as f64).sqrt() as f32
}

/// Loudest 100 ms window, used to decide whether anything was said.
pub fn peak_window_rms(s: &[f32]) -> f32 {
    s.chunks(1600).map(rms).fold(0.0, f32::max)
}

/// Cuts `s` into non-overlapping chunks of at most `max_samples`, picking the quietest 100 ms
/// window inside `[search_min_samples, max_samples]` before each forced cut.
pub fn split_chunks_max(s: &[f32], max_samples: usize, search_min_samples: usize) -> Vec<&[f32]> {
    let n = s.len();
    let max_samples = max_samples.max(SAMPLE_RATE);
    let search_min_samples = search_min_samples.min(max_samples);
    let mut out = Vec::new();
    let mut start = 0;
    while start < n {
        let mut end = (start + max_samples).min(n);
        if end < n {
            let lo = (start + search_min_samples).max(end.saturating_sub(3 * SAMPLE_RATE));
            let (mut best, mut best_e) = (lo, f64::MAX);
            let mut at = lo;
            while at < end {
                let w = &s[at..(at + 1600).min(n)];
                let e = w.iter().map(|x| (*x as f64) * (*x as f64)).sum::<f64>() / w.len().max(1) as f64;
                if e < best_e {
                    best_e = e;
                    best = at;
                }
                at += 1600;
            }
            end = (best + 800).min(n);
        }
        out.push(&s[start..end]);
        start = end;
    }
    out
}

/// Same rule as the original: pieces of at most 20 s, each cut at the quietest
/// 100 ms window in the last 3 s before the limit, with no overlap.
pub fn split_chunks(s: &[f32]) -> Vec<&[f32]> {
    split_chunks_max(s, 20 * SAMPLE_RATE, 15 * SAMPLE_RATE)
}

/// Like `split_chunks`, for models that guess when they hear only a word or two.
/// The last chunk is at least 4 s long, unless the whole recording is shorter.
fn split_long_chunks(s: &[f32]) -> Vec<&[f32]> {
    let mut out = Vec::new();
    let mut rest = s;
    while rest.len() > 20 * SAMPLE_RATE {
        let max = (20 * SAMPLE_RATE).min(rest.len() - 4 * SAMPLE_RATE);
        // One extra sample makes `split_chunks_max` choose its quietest cut before `max`.
        let cut = split_chunks_max(&rest[..=max], max, 0)[0].len();
        out.push(&rest[..cut]);
        rest = &rest[cut..];
    }
    if !rest.is_empty() {
        out.push(rest);
    }
    out
}

fn find_pause_spans(
    s: &[f32],
    range_lo: usize,
    range_hi: usize,
    pause_thresh: f32,
) -> Vec<(usize, usize)> {
    const PAUSE_WIN: usize = 2_560; // 160 ms at 16 kHz
    const PAUSE_STEP: usize = 400; // 25 ms at 16 kHz
    let range_hi = range_hi.min(s.len());
    let mut spans = Vec::new();
    if range_hi < range_lo.saturating_add(PAUSE_WIN) {
        return spans;
    }
    let mut pos = range_lo;
    let mut cur: Option<(usize, usize)> = None;
    while pos + PAUSE_WIN <= range_hi {
        if rms(&s[pos..pos + PAUSE_WIN]) < pause_thresh {
            let hi = pos + PAUSE_WIN;
            match &mut cur {
                Some((_, span_hi)) => *span_hi = hi,
                None => cur = Some((pos, hi)),
            }
        } else if let Some(span) = cur.take() {
            spans.push(span);
        }
        pos += PAUSE_STEP;
    }
    if let Some(span) = cur {
        spans.push(span);
    }
    spans
}

fn quietest_cut(s: &[f32], lo: usize, hi: usize, win: usize, step: usize) -> usize {
    let hi = hi.min(s.len());
    let lo = lo.min(hi);
    if lo.saturating_add(win) > hi {
        return lo + (hi - lo) / 2;
    }
    let (mut best, mut best_e) = (lo, f64::INFINITY);
    let mut at = lo;
    while at + win <= hi {
        let w = &s[at..at + win];
        let e = w.iter().map(|x| (*x as f64) * (*x as f64)).sum::<f64>() / win as f64;
        if e < best_e {
            best_e = e;
            best = at;
        }
        at += step;
    }
    best + win / 2
}

fn select_pause_span(spans: &[(usize, usize)]) -> Option<(usize, usize)> {
    const ORPHAN_GAP: usize = SAMPLE_RATE + SAMPLE_RATE / 5; // 1.20 s
    let (&last, rest) = spans.split_last()?;
    if let Some(&prev) = rest.last() {
        if last.0.saturating_sub(prev.1) < ORPHAN_GAP {
            return Some(prev);
        }
    }
    Some(last)
}

/// Pause-aware word-boundary chunker for `WhisperServerEngine` under fixed `-ac 512` (`10.24 s`).
/// Targets `<= 8.5 s` chunks on genuine `>= 160 ms` pauses; when continuous speech crosses `8.5 s`,
/// uses bounded `-ac 512` headroom up to `9.6 s` (or a `3.5..6.16 s` clause pause / `50 ms` valley
/// fallback) so words are not sliced mid-syllable.
pub fn split_whisper_server_chunks(s: &[f32]) -> Vec<&[f32]> {
    const PAUSE_WIN: usize = 2_560; // 160 ms
    const PAUSE_CUT_WIN: usize = 1_600; // 100 ms
    const PAUSE_CUT_STEP: usize = 400; // 25 ms
    const VALLEY_WIN: usize = 800; // 50 ms
    const VALLEY_STEP: usize = 160; // 10 ms
    let n = s.len();
    let mut out = Vec::new();
    let mut start = 0;
    while start < n {
        let rem = n - start;
        if rem <= WHISPER_SERVER_MAX_CHUNK_SAMPLES {
            out.push(&s[start..n]);
            break;
        }
        let end_base = start + WHISPER_SERVER_MAX_CHUNK_SAMPLES;
        let lo_base = start + WHISPER_SERVER_SEARCH_MIN_SAMPLES;
        let inspect_end = (start + WHISPER_SERVER_HEADROOM_MAX_SAMPLES).min(n);
        let peak = peak_window_rms(&s[start..inspect_end]);
        let pause_thresh = 1e-4_f32.max((peak * 0.06).min(0.007));

        // Step A: Prefer genuine >= 160 ms pauses inside [6.0 s .. 8.5 s].
        let spans = find_pause_spans(s, lo_base, end_base, pause_thresh);
        let cut = if let Some(chosen) = select_pause_span(&spans) {
            quietest_cut(s, chosen.0, chosen.1, PAUSE_CUT_WIN, PAUSE_CUT_STEP)
                .clamp(start + SAMPLE_RATE, end_base)
        } else if rem <= WHISPER_SERVER_HEADROOM_MAX_SAMPLES {
            // Step B0: Remaining audio fits inside 9.6 s (-ac 512 headroom); keep phrase intact.
            out.push(&s[start..n]);
            break;
        } else {
            // Step B1: Look ahead in [8.34 s .. 9.6 s] for earliest >= 160 ms pause finishing word/clause.
            let la_spans =
                find_pause_spans(s, end_base.saturating_sub(PAUSE_WIN), inspect_end, pause_thresh);
            if let Some(&first) = la_spans.first() {
                quietest_cut(s, first.0, first.1, PAUSE_CUT_WIN, PAUSE_CUT_STEP)
                    .clamp(start + SAMPLE_RATE, inspect_end)
            } else {
                // Step B2: Look back in [3.5 s .. 6.16 s] (full PAUSE_WIN overlap across 6.0 s seam).
                let lb_spans = find_pause_spans(
                    s,
                    start + WHISPER_SERVER_LOOKBACK_MIN_SAMPLES,
                    lo_base + PAUSE_WIN,
                    pause_thresh,
                );
                if let Some(chosen) = select_pause_span(&lb_spans) {
                    quietest_cut(s, chosen.0, chosen.1, PAUSE_CUT_WIN, PAUSE_CUT_STEP)
                        .clamp(start + SAMPLE_RATE, end_base)
                } else {
                    // Step B3: Unbroken nonstop speech across [3.5 s .. 9.6 s]: fine 50 ms valley in [6.0..8.5 s].
                    quietest_cut(s, lo_base, end_base, VALLEY_WIN, VALLEY_STEP)
                        .clamp(start + SAMPLE_RATE, end_base)
                }
            }
        };
        out.push(&s[start..cut]);
        start = cut;
    }
    out
}

/// Resolves the Whisper `-l` flag: English-only (`*.en*`) models always force `"en"`, while
/// multilingual models use the normalized configured language (defaulting to `"en"`).
pub fn effective_whisper_language(model: &Path, configured: &str) -> String {
    if model
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.to_ascii_lowercase().contains(".en"))
    {
        return "en".into();
    }
    crate::storage::normalize_speech_language(configured)
}

#[cfg(any(target_os = "macos", test))]
fn try_auto_macos<T>(
    explicit_whisper: bool,
    whisper: impl FnOnce() -> Result<T, String>,
    apple: impl FnOnce() -> Result<T, String>,
    qwen: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let mut errs = Vec::new();
    if explicit_whisper {
        match whisper() {
            Ok(v) => return Ok(v),
            Err(e) => errs.push(e),
        }
        match apple() {
            Ok(v) => return Ok(v),
            Err(e) => errs.push(e),
        }
    } else {
        match apple() {
            Ok(v) => return Ok(v),
            Err(e) => errs.push(e),
        }
        match whisper() {
            Ok(v) => return Ok(v),
            Err(e) => errs.push(e),
        }
    }
    match qwen() {
        Ok(v) => return Ok(v),
        Err(e) => errs.push(e),
    }
    Err(errs.join("; "))
}

pub(crate) fn is_safe_custom_whisper_exe(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || crate::storage::is_disallowed_network_or_device_path(trimmed) {
        return false;
    }
    #[cfg(windows)]
    {
        Path::new(trimmed)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    }
    #[cfg(not(windows))]
    {
        true
    }
}

pub(crate) fn is_safe_custom_speech_file(raw: &str) -> bool {
    let trimmed = raw.trim();
    !trimmed.is_empty() && !crate::storage::is_disallowed_network_or_device_path(trimmed)
}

/// Check that an engine's files are there, without loading anything.
pub fn probe(s: &Settings) -> Result<String, String> {
    #[cfg(target_os = "macos")]
    {
        if s.speech_engine == SpeechChoice::Transcribe {
            return Err("Parakeet is Windows-only. Choose a macOS speech engine in Settings.".into());
        }
        let whisper_ok = || -> Result<String, String> {
            let has_worker = crate::models::find_whisper_pipe_worker().is_some();
            let managed_model = resolve_macos_whisper_model(s);
            let cli_exe = if is_safe_custom_whisper_exe(&s.whisper_cli)
                && Path::new(s.whisper_cli.trim()).is_file()
            {
                Some(PathBuf::from(s.whisper_cli.trim()))
            } else {
                crate::models::find_whisper_cli(s)
            };
            if s.speech_engine == SpeechChoice::WhisperCli
                && cli_exe.as_ref().is_some_and(|p| p.is_file())
                && managed_model.is_some()
            {
                return Ok("whisper.cpp · Metal".into());
            }
            if (has_worker || cli_exe.as_ref().is_some_and(|p| p.is_file()))
                && managed_model.is_some()
            {
                return Ok("whisper.cpp · Metal".into());
            }
            if !has_worker && cli_exe.is_none() {
                return Err("draftr-whisper-worker or whisper.cpp was not found.".into());
            }
            Err("Download a Whisper speech model in Settings → Voice & AI.".into())
        };
        return match s.speech_engine {
            SpeechChoice::Transcribe => unreachable!(),
            SpeechChoice::WhisperCli => whisper_ok(),
            SpeechChoice::AppleSpeech => {
                crate::macos_speech::AppleSpeechEngine::probe(&s.speech_language)
            }
            SpeechChoice::Qwen3Asr => crate::qwen3_asr::Qwen3AsrEngine::probe(),
            SpeechChoice::Auto => {
                let explicit_whisper = is_safe_custom_speech_file(&s.whisper_model)
                    && Path::new(s.whisper_model.trim()).is_file();
                try_auto_macos(
                    explicit_whisper,
                    whisper_ok,
                    || crate::macos_speech::AppleSpeechEngine::probe(&s.speech_language),
                    crate::qwen3_asr::Qwen3AsrEngine::probe,
                )
            }
        };
    }
    #[cfg(not(target_os = "macos"))]
    {
        let dll_ok = || -> Result<String, String> {
            let dir = crate::storage::effective_transcribe_dir(&s.transcribe_dir);
            if !dir.join("transcribe.dll").is_file() {
                return Err("transcribe.dll wasn't found".into());
            }
            let model = crate::storage::effective_speech_model(&s.speech_model);
            if !model.is_file() {
                return Err("the speech model file wasn't found".into());
            }
            let profile = dll_model_profile(&model);
            if profile.requires_v060 && !crate::storage::is_verified_v060_transcribe_dir(&dir) {
                return Err(format!(
                    "Speech engine v0.6.0 is required for {} — click Update Speech Engine in Settings → Voice & AI.",
                    profile.label
                ));
            }
            Ok(profile.label)
        };
        let cli_ok = || -> Result<String, String> {
            if is_safe_custom_whisper_exe(&s.whisper_cli)
                && is_safe_custom_speech_file(&s.whisper_model)
                && Path::new(s.whisper_cli.trim()).is_file()
                && Path::new(s.whisper_model.trim()).is_file()
            {
                Ok("whisper.cpp".into())
            } else {
                Err("no whisper.cpp program is set".into())
            }
        };
        match s.speech_engine {
            SpeechChoice::Transcribe => dll_ok(),
            SpeechChoice::WhisperCli => cli_ok(),
            SpeechChoice::AppleSpeech => Err("Apple SpeechAnalyzer is only available on macOS.".into()),
            SpeechChoice::Qwen3Asr => Err("Qwen3-ASR 0.6B is only available on macOS.".into()),
            SpeechChoice::Auto => dll_ok().or_else(|a| cli_ok().map_err(|b| format!("{a}; {b}"))),
        }
    }
}

#[cfg(target_os = "macos")]
fn resolve_macos_whisper_model(s: &Settings) -> Option<PathBuf> {
    if !s.whisper_model.is_empty() {
        let p = PathBuf::from(&s.whisper_model);
        if p.is_file() {
            return Some(p);
        }
    }
    let dir = crate::models::speech_models_dir();
    for entry in crate::models::installed_managed_whisper_models(&dir) {
        let p = dir.join(entry.filename);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn load_whisper_backend(exe: PathBuf, model: PathBuf, threads: i32, language: String) -> Speech {
    if let Some(server_exe) = crate::models::find_whisper_server_for_cli(&exe) {
        match WhisperServerEngine::spawn(&server_exe, &model, threads, &language) {
            Ok(srv) => return Speech::WhisperServer(srv),
            Err(err) => {
                crate::diagnostics::record_event(
                    "whisper-server",
                    &format!("Startup failed, falling back to whisper-cli: {err}"),
                );
            }
        }
    }
    Speech::Cli { exe, model, threads, language }
}

pub fn load(s: &Settings) -> Result<Speech, String> {
    #[cfg(target_os = "macos")]
    {
        if s.speech_engine == SpeechChoice::Transcribe {
            return Err("Parakeet is Windows-only. Choose a macOS speech engine in Settings.".into());
        }
        let threads = s.speech_threads.clamp(1, 32);
        let load_whisper = || -> Result<Speech, String> {
            let model = resolve_macos_whisper_model(s)
                .ok_or_else(|| "Download a Whisper speech model in Settings → Voice & AI.".to_owned())?;
            if let Some(worker_exe) = crate::models::find_whisper_pipe_worker() {
                return Ok(Speech::PipeWorker(WhisperPipeWorker::start(
                    worker_exe,
                    model,
                    threads,
                    &s.speech_language,
                )?));
            }
            let cli_exe = if is_safe_custom_whisper_exe(&s.whisper_cli)
                && Path::new(s.whisper_cli.trim()).is_file()
            {
                Some(PathBuf::from(s.whisper_cli.trim()))
            } else {
                crate::models::find_whisper_cli(s)
            };
            if let Some(exe) = cli_exe {
                return Ok(load_whisper_backend(
                    exe,
                    model,
                    threads,
                    crate::storage::normalize_speech_language(&s.speech_language),
                ));
            }
            Err("draftr-whisper-worker or whisper-cli was not found.".into())
        };
        return match s.speech_engine {
            SpeechChoice::Transcribe => unreachable!(),
            SpeechChoice::WhisperCli => load_whisper(),
            SpeechChoice::AppleSpeech => {
                crate::macos_speech::AppleSpeechEngine::spawn(&s.speech_language)
                    .map(Speech::AppleSpeech)
            }
            SpeechChoice::Qwen3Asr => {
                crate::qwen3_asr::Qwen3AsrEngine::spawn(&s.speech_language).map(Speech::Qwen3Asr)
            }
            SpeechChoice::Auto => {
                let explicit_whisper = is_safe_custom_speech_file(&s.whisper_model)
                    && Path::new(s.whisper_model.trim()).is_file();
                try_auto_macos(
                    explicit_whisper,
                    load_whisper,
                    || {
                        crate::macos_speech::AppleSpeechEngine::spawn(&s.speech_language)
                            .map(Speech::AppleSpeech)
                    },
                    || {
                        crate::qwen3_asr::Qwen3AsrEngine::spawn(&s.speech_language)
                            .map(Speech::Qwen3Asr)
                    },
                )
            }
        };
    }
    #[cfg(not(target_os = "macos"))]
    {
        let dll = || {
            DllEngine::load_with_language(
                &crate::storage::effective_transcribe_dir(&s.transcribe_dir),
                &crate::storage::effective_speech_model(&s.speech_model),
                s.speech_threads.clamp(1, 32),
                &s.speech_language,
            )
                .map(Speech::Dll)
        };
        let cli = || {
            if !is_safe_custom_whisper_exe(&s.whisper_cli)
                || !is_safe_custom_speech_file(&s.whisper_model)
            {
                return Err("no whisper.cpp program and model are set".to_string());
            }
            let exe = PathBuf::from(s.whisper_cli.trim());
            let model = PathBuf::from(s.whisper_model.trim());
            if exe.is_file() && model.is_file() {
                Ok(load_whisper_backend(
                    exe,
                    model,
                    s.speech_threads.clamp(1, 32),
                    crate::storage::normalize_speech_language(&s.speech_language),
                ))
            } else {
                Err("no whisper.cpp program and model are set".to_string())
            }
        };
        match s.speech_engine {
            SpeechChoice::Transcribe => dll(),
            SpeechChoice::WhisperCli => cli(),
            SpeechChoice::AppleSpeech => Err("Apple SpeechAnalyzer is only available on macOS.".into()),
            SpeechChoice::Qwen3Asr => Err("Qwen3-ASR 0.6B is only available on macOS.".into()),
            SpeechChoice::Auto => dll().or_else(|a| cli().map_err(|b| format!("{a}; {b}"))),
        }
    }
}

/// Loads a specific catalog speech model (`PARAKEET_ID`, `whisper:*`, or macOS native backends) without mutating settings.
pub fn load_for_speech_id(settings: &Settings, speech_id: &str) -> Result<Speech, String> {
    if speech_id == crate::models::APPLE_SPEECH_ID {
        #[cfg(target_os = "macos")]
        {
            return crate::macos_speech::AppleSpeechEngine::spawn(&settings.speech_language)
                .map(Speech::AppleSpeech);
        }
        #[cfg(not(target_os = "macos"))]
        {
            return Err("Apple SpeechAnalyzer is only available on macOS.".into());
        }
    }
    if speech_id == crate::models::QWEN3_ASR_ID {
        #[cfg(target_os = "macos")]
        {
            return crate::qwen3_asr::Qwen3AsrEngine::spawn(&settings.speech_language)
                .map(Speech::Qwen3Asr);
        }
        #[cfg(not(target_os = "macos"))]
        {
            return Err("Qwen3-ASR 0.6B is only available on macOS.".into());
        }
    }
    if speech_id == crate::models::PARAKEET_ID {
        let model = crate::models::parakeet_path(settings);
        if !model.is_file() {
            return Err("Parakeet Unified English 0.6B is not installed.".into());
        }
        return DllEngine::load_with_language(
            &crate::storage::effective_transcribe_dir(&settings.transcribe_dir),
            &model,
            settings.speech_threads.clamp(1, 32),
            &settings.speech_language,
        )
        .map(Speech::Dll);
    }
    let Some(entry) = crate::models::find_speech_entry(speech_id) else {
        return Err(format!("Unknown speech model: {speech_id}"));
    };
    let Some(model) = crate::models::installed_transcribe_model_path(entry)
        .or_else(|| crate::models::managed_speech_model_path(entry))
    else {
        return Err(format!("{} has no managed model file.", entry.name));
    };
    if !model.is_file() {
        return Err(format!("{} is not installed.", entry.name));
    }
    if entry.backend == crate::models::SpeechBackendKind::TranscribeGguf {
        return DllEngine::load_with_language(
            &crate::storage::effective_transcribe_dir(&settings.transcribe_dir),
            &model,
            settings.speech_threads.clamp(1, 32),
            &settings.speech_language,
        )
        .map(Speech::Dll);
    }
    #[cfg(target_os = "macos")]
    if let Some(worker_exe) = crate::models::find_whisper_pipe_worker() {
        return Ok(Speech::PipeWorker(WhisperPipeWorker::start(
            worker_exe,
            model,
            settings.speech_threads.clamp(1, 32),
            &settings.speech_language,
        )?));
    }
    let Some(exe) = crate::models::find_whisper_cli(settings) else {
        return Err("whisper.cpp runtime is not installed.".into());
    };
    Ok(load_whisper_backend(
        exe,
        model,
        settings.speech_threads.clamp(1, 32),
        crate::storage::normalize_speech_language(&settings.speech_language),
    ))
}

#[repr(C)]
struct ModelParams {
    struct_size: u64,
    backend: i32,
    device: *mut c_void,
    no_mmap: bool,
    metadata_only: bool,
}

#[repr(C)]
struct SessionParams {
    struct_size: u64,
    n_threads: i32,
    kv_type: i32,
    n_ctx: i32,
}

#[repr(C)]
struct RunParamsV060 {
    struct_size: u64,
    task: u32,
    timestamps: u32,
    pnc: u32,
    itn: u32,
    diarize: u32,
    language: *const c_char,
    target_language: *const c_char,
    keep_special_tags: bool,
    family: *const c_void,
    spec_k_drafts: i32,
    vocabulary: *const *const c_char,
    n_vocabulary: i32,
    prompt: *const c_char,
    prefix: *const c_char,
    transcript_style: u32,
}

type FnVersion = unsafe extern "C" fn() -> *const c_char;
type FnInitBackends = unsafe extern "C" fn(*const c_char) -> i32;
type FnAbiStructSize = unsafe extern "C" fn(u32) -> usize;
type FnModelParamsInit = unsafe extern "C" fn(*mut ModelParams);
type FnSessionParamsInit = unsafe extern "C" fn(*mut SessionParams);
type FnRunParamsInitV060 = unsafe extern "C" fn(*mut RunParamsV060);
type FnModelLoad = unsafe extern "C" fn(*const c_char, *const ModelParams, *mut *mut c_void) -> i32;
type FnModelSupports = unsafe extern "C" fn(*const c_void, u32) -> bool;
type FnModelArch = unsafe extern "C" fn(*const c_void) -> *const c_char;
type FnSessionInit = unsafe extern "C" fn(*mut c_void, *const SessionParams, *mut *mut c_void) -> i32;
type FnRun = unsafe extern "C" fn(*mut c_void, *const f32, i32, *mut c_void) -> i32;
type FnText = unsafe extern "C" fn(*mut c_void) -> *const c_char;
type FnFree = unsafe extern "C" fn(*mut c_void);
type FnStatus = unsafe extern "C" fn(i32) -> *const c_char;

// Verified against transcribe.cpp v0.6.0 `bindings/rust/sys/src/transcribe_sys.rs` and
// decompiled transcribe.dll 0.4.2 (sha256 bfe89e1a…):
// - ModelParams: 32 bytes (0x20), align 8 (0.4.2 and 0.6.0 compatible).
// - SessionParams: 24 bytes (0x18), align 8 (0.4.2 and 0.6.0 compatible).
// - RunParamsV060: 112 bytes (0x70), align 8 (0.6.0 only; verified via transcribe_abi_struct_size).
// - transcribe_run refuses NaN/infinite samples (status 1), so samples are sanitized first.
const DLL_MODEL_PARAMS_SIZE: u64 = 0x20;
const DLL_SESSION_PARAMS_SIZE: u64 = 0x18;
const DLL_RUN_PARAMS_V060_SIZE: u64 = 112;
const TRANSCRIBE_ABI_MODEL_PARAMS: u32 = 0;
const TRANSCRIBE_ABI_SESSION_PARAMS: u32 = 1;
const TRANSCRIBE_ABI_RUN_PARAMS: u32 = 2;
const TRANSCRIBE_FEAT_VOCABULARY: u32 = 7;
const TRANSCRIBE_STATUS_INVALID_ARG: i32 = 1;
const TRANSCRIBE_STATUS_OOM: i32 = 7;
const TRANSCRIBE_STATUS_BACKEND: i32 = 8;
const TRANSCRIBE_STATUS_OUTPUT_TRUNCATED: i32 = 18;
const TRANSCRIBE_STATUS_OUTPUT_REPETITION: i32 = 19;
const TRANSCRIBE_STATUS_INPUT_TOO_SHORT: i32 = 21;
const GPU_BACKEND_ERR_PREFIX: &str = "[gpu-backend] ";
const MAX_PRIORITY_VOCAB_TERMS: usize = 64;

const MAX_FRAME_STR_BYTES: usize = 64 * 1024;
const MAX_CHUNK_SAMPLES: usize = SAMPLE_RATE * 120;

#[derive(Clone, Debug, PartialEq, Eq)]
struct DllModelProfile {
    label: String,
    speculative_tail: bool,
    /// Guesses at very short clips, so live dictation should send longer pieces.
    long_pieces: bool,
    idle_unload_gpu: bool,
    requires_v060: bool,
}

fn dll_model_profile(model: &Path) -> DllModelProfile {
    let name = model
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if name.contains("cohere-transcribe-2.0-nano") || name.contains("cohere-transcribe") {
        DllModelProfile {
            label: "Cohere Transcribe 2.0 Nano".into(),
            speculative_tail: false,
            long_pieces: true,
            idle_unload_gpu: false,
            requires_v060: true,
        }
    } else if name.contains("qwen3-asr-1.7b") {
        DllModelProfile {
            label: "Qwen3-ASR 1.7B".into(),
            speculative_tail: false,
            long_pieces: false,
            idle_unload_gpu: true,
            requires_v060: true,
        }
    } else if name.contains("qwen3-asr") {
        DllModelProfile {
            label: "Qwen3-ASR".into(),
            speculative_tail: false,
            long_pieces: false,
            idle_unload_gpu: true,
            requires_v060: true,
        }
    } else if name.contains("parakeet-ultra") {
        DllModelProfile {
            label: "Parakeet Ultra 0.6B".into(),
            speculative_tail: false,
            long_pieces: false,
            idle_unload_gpu: false,
            requires_v060: true,
        }
    } else if name.contains("parakeet") || name.is_empty() {
        DllModelProfile {
            label: "Parakeet 0.6B".into(),
            speculative_tail: true,
            long_pieces: false,
            idle_unload_gpu: false,
            requires_v060: false,
        }
    } else {
        let label = model
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("Parakeet 0.6B")
            .to_owned();
        DllModelProfile {
            label,
            speculative_tail: false,
            long_pieces: false,
            idle_unload_gpu: false,
            requires_v060: false,
        }
    }
}

fn parse_priority_vocab_cstrings(vocab: &str) -> Vec<CString> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for raw in vocab.split([',', ';', '\n', '\r']) {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.len() > 128 || trimmed.as_bytes().contains(&0) {
            continue;
        }
        let key = trimmed.to_ascii_lowercase();
        if !seen.insert(key) {
            continue;
        }
        if let Ok(c) = CString::new(trimmed) {
            out.push(c);
            if out.len() >= MAX_PRIORITY_VOCAB_TERMS {
                break;
            }
        }
    }
    out
}

pub(crate) fn filter_transcribe_language_for_model<'a>(
    arch: &str,
    is_parakeet_ultra: bool,
    lang: &'a str,
) -> Option<&'a str> {
    let code = lang.trim();
    if code.is_empty() || code.eq_ignore_ascii_case("auto") {
        return None;
    }
    if is_parakeet_ultra {
        const PARAKEET_ULTRA_LANGS: &[&str] = &[
            "en", "de", "fr", "es", "it", "pt", "ru", "uk", "hr", "sl", "lv", "lt", "et", "fi",
            "sv", "da", "nl", "pl", "cs", "sk", "hu", "ro", "bg", "el", "mt",
        ];
        return PARAKEET_ULTRA_LANGS
            .iter()
            .any(|supported| supported.eq_ignore_ascii_case(code))
            .then_some(code);
    }
    let arch_lc = arch.to_ascii_lowercase();
    if arch_lc.contains("parakeet") {
        return code.eq_ignore_ascii_case("en").then_some(code);
    }
    if arch_lc.contains("cohere") {
        const COHERE_V2_LANGS: &[&str] = &[
            "en", "fr", "de", "it", "es", "pt", "el", "nl", "pl", "zh", "ja", "ko", "vi", "ar",
        ];
        return COHERE_V2_LANGS
            .iter()
            .any(|supported| supported.eq_ignore_ascii_case(code))
            .then_some(code);
    }
    let valid_iso = (2..=3).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_alphabetic());
    valid_iso.then_some(code)
}

fn trim_runaway_tail_repetition(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.len() < 4 {
        return text.trim().to_owned();
    }
    let norm: Vec<String> = words
        .iter()
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric())
                .to_ascii_lowercase()
        })
        .collect();
    for phrase_len in 1..=6usize {
        if words.len() < phrase_len * 4 {
            continue;
        }
        let tail_start = words.len() - phrase_len;
        let pat = &norm[tail_start..];
        if pat.iter().all(|s| s.is_empty()) {
            continue;
        }
        let mut reps = 1usize;
        let mut pos = tail_start;
        while pos >= phrase_len && &norm[pos - phrase_len..pos] == pat {
            pos -= phrase_len;
            reps += 1;
        }
        if reps >= 4 {
            let keep_end = pos + phrase_len;
            return words[..keep_end].join(" ");
        }
    }
    text.trim().to_owned()
}

fn is_gpu_backend_error_msg(msg: &str) -> bool {
    msg.starts_with(GPU_BACKEND_ERR_PREFIX)
}

/// Local `transcribe.dll` speech engine, isolated in a headless worker process on Windows
/// so OpenGL driver hooks (`nvoglv64.dll` `mimalloc`) never attach to `ggml-cpu` threads.
pub struct DllEngine {
    dir: PathBuf,
    model: PathBuf,
    threads: i32,
    language: String,
    profile: DllModelProfile,
    last_used: Instant,
    backend: Option<DllBackend>,
    missed: Gap,
    silence_rms: f32,
}

enum DllBackend {
    #[cfg(any(not(windows), test))]
    InProcess(InProcessEngine),
    #[cfg(windows)]
    #[cfg_attr(test, allow(dead_code))]
    Worker(WorkerEngine),
}

#[cfg(windows)]
fn hybrid_threads(requested: i32, logical: usize, classes: &[u8]) -> i32 {
    // The default eight threads contend on the tested six performance plus
    // four efficiency core layout. Preserve other budgets and unknown layouts.
    if requested != 8 || logical != 16 || classes.len() != 10 {
        return requested;
    }
    let high = classes.iter().max().unwrap();
    let low = classes.iter().min().unwrap();
    if classes.iter().filter(|c| *c == high).count() == 6
        && classes.iter().filter(|c| *c == low).count() == 4
    {
        6
    } else {
        requested
    }
}

#[cfg(windows)]
fn physical_core_classes(mut bytes: &[u8]) -> Option<Vec<u8>> {
    use std::mem::{offset_of, size_of};
    use windows_sys::Win32::System::SystemInformation::{
        RelationProcessorCore, PROCESSOR_RELATIONSHIP as Core,
        SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX as Info,
    };
    let processor = offset_of!(Info, Anonymous);
    let mut classes = Vec::new();
    while !bytes.is_empty() {
        let kind = i32::from_ne_bytes(bytes.get(..4)?.try_into().ok()?);
        let size = u32::from_ne_bytes(bytes.get(4..8)?.try_into().ok()?) as usize;
        if kind != RelationProcessorCore || size < processor + size_of::<Core>() {
            return None;
        }
        let record = bytes.get(..size)?;
        classes.push(*record.get(processor + offset_of!(Core, EfficiencyClass))?);
        bytes = &bytes[size..];
    }
    Some(classes)
}

#[cfg(windows)]
fn parakeet_threads(requested: i32) -> i32 {
    use windows_sys::Win32::System::SystemInformation::{
        GetLogicalProcessorInformationEx, RelationProcessorCore,
    };
    let logical = std::thread::available_parallelism().map_or(0, usize::from);
    if requested != 8 || logical != 16 {
        return requested;
    }
    // Query physical cores once at model load. Variable-size Windows records
    // are not an array of Info. Fall back on unsupported or truncated data.
    #[repr(align(8))]
    struct Buffer([u8; 1024]);
    let mut storage = Buffer([0; 1024]);
    let mut bytes = storage.0.len() as u32;
    // SAFETY: the aligned buffer lives throughout the call, and bytes
    // specifies its capacity. Only parse the returned range on success.
    let ok = unsafe {
        GetLogicalProcessorInformationEx(
            RelationProcessorCore, storage.0.as_mut_ptr().cast(), &mut bytes,
        )
    };
    if ok == 0 {
        return requested;
    }
    storage.0.get(..bytes as usize)
        .and_then(physical_core_classes)
        .map_or(requested, |classes| hybrid_threads(requested, logical, &classes))
}

// Windows probes Vulkan in the isolated worker. Unknown overrides stay on CPU.
fn speech_gpu_requested() -> bool {
    cfg!(windows) && prefer_gpu(std::env::var_os("DRAFTR_SPEECH_GPU").as_deref())
}

fn prefer_gpu(setting: Option<&std::ffi::OsStr>) -> bool {
    setting.is_none() || setting == Some(std::ffi::OsStr::new("1"))
}

#[cfg(windows)]
fn load_speech_worker<T>(gpu: bool, mut start: impl FnMut(bool) -> Result<T, String>) -> Result<T, String> {
    if gpu {
        if let Ok(worker) = start(true) { return Ok(worker); }
    }
    start(false)
}

impl DllEngine {
    fn spawn_backend(dir: &Path, model: &Path, threads: i32) -> Result<DllBackend, String> {
        #[cfg(all(windows, not(test)))]
        {
            let threads = parakeet_threads(threads);
            load_speech_worker(speech_gpu_requested(), |gpu| WorkerEngine::spawn(dir, model, threads, gpu))
                .map(DllBackend::Worker)
        }
        #[cfg(any(not(windows), test))]
        {
            InProcessEngine::load(dir, model, threads, false).map(DllBackend::InProcess)
        }
    }

    #[allow(dead_code)]
    pub fn load(dir: &Path, model: &Path, threads: i32) -> Result<Self, String> {
        Self::load_with_language(dir, model, threads, "en")
    }

    pub fn load_with_language(
        dir: &Path,
        model: &Path,
        threads: i32,
        language: &str,
    ) -> Result<Self, String> {
        let dll = dir.join("transcribe.dll");
        if !dll.is_file() {
            return Err(format!("transcribe.dll wasn't found in {}", dir.display()));
        }
        if !model.is_file() {
            return Err(format!("the speech model wasn't found at {}", model.display()));
        }
        let profile = dll_model_profile(model);
        let backend = Self::spawn_backend(dir, model, threads)?;
        Ok(Self {
            dir: dir.to_path_buf(),
            model: model.to_path_buf(),
            threads,
            language: crate::storage::normalize_speech_language(language),
            profile,
            last_used: Instant::now(),
            missed: Gap::None,
            silence_rms: crate::audio::NORMAL_SILENCE_RMS,
            backend: Some(backend),
        })
    }

    fn unload_idle_gpu(&mut self, idle_limit: Duration) -> bool {
        if !self.profile.idle_unload_gpu || idle_limit.is_zero() || self.backend.is_none() {
            return false;
        }
        if self.last_used.elapsed() < idle_limit {
            return false;
        }
        self.backend = None;
        crate::diagnostics::record_event(
            "speech-worker",
            &format!("Unloaded idle {} worker to free VRAM", self.profile.label),
        );
        true
    }

    fn unload_heavy_gpu_now(&mut self) -> bool {
        if !self.profile.idle_unload_gpu || self.backend.is_none() {
            return false;
        }
        self.backend = None;
        crate::diagnostics::record_event(
            "speech-worker",
            &format!("Unloaded {} worker on VRAM free request", self.profile.label),
        );
        true
    }

    fn run(&mut self, chunk: &[f32], vocab: &str, _finishing: bool) -> Result<String, String> {
        if self.backend.is_none() {
            self.backend = Some(Self::spawn_backend(&self.dir, &self.model, self.threads)?);
        }
        self.last_used = Instant::now();
        let res = match self.backend.as_mut().expect("backend initialized") {
            #[cfg(any(not(windows), test))]
            DllBackend::InProcess(e) => {
                let clean: Vec<_> = chunk.iter().map(|&s| finite_sample(s)).collect();
                e.run_finite(&clean, vocab, &self.language)
            }
            #[cfg(windows)]
            DllBackend::Worker(w) => w.run(chunk, vocab, &self.language, _finishing),
        };
        self.last_used = Instant::now();
        res.map_err(|e| e.strip_prefix(GPU_BACKEND_ERR_PREFIX).unwrap_or(&e).to_owned())
    }
}

struct InProcessEngine {
    model: *mut c_void,
    session: *mut c_void,
    is_v060: bool,
    supports_vocabulary: bool,
    is_parakeet_ultra: bool,
    model_arch: String,
    run_params_init_v060: Option<FnRunParamsInitV060>,
    run: FnRun,
    text: FnText,
    status: Option<FnStatus>,
    session_free: FnFree,
    model_free: FnFree,
    _lib: libloading::Library,
}

// The handles are only ever used behind a Mutex, from one thread at a time.
unsafe impl Send for InProcessEngine {}

impl InProcessEngine {
    fn load(dir: &Path, model: &Path, threads: i32, gpu: bool) -> Result<Self, String> {
        let abs_dir = std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf());
        let dll = abs_dir.join("transcribe.dll");
        if !dll.is_file() {
            return Err(format!("transcribe.dll wasn't found in {}", abs_dir.display()));
        }
        if !model.is_file() {
            return Err(format!("the speech model wasn't found at {}", model.display()));
        }
        #[cfg(windows)]
        set_dll_dir(&abs_dir);
        unsafe {
            let lib = libloading::Library::new(&dll).map_err(|e| format!("couldn't load transcribe.dll: {e}"))?;
            macro_rules! sym {
                ($t:ty, $n:literal) => {
                    *lib.get::<$t>($n).map_err(|e| {
                        format!("transcribe.dll has no {}: {e}", String::from_utf8_lossy(&$n[..$n.len() - 1]))
                    })?
                };
            }
            let version: FnVersion = sym!(FnVersion, b"transcribe_version\0");
            let init: FnInitBackends = sym!(FnInitBackends, b"transcribe_init_backends\0");
            let mp_init: FnModelParamsInit = sym!(FnModelParamsInit, b"transcribe_model_load_params_init\0");
            let sp_init: FnSessionParamsInit = sym!(FnSessionParamsInit, b"transcribe_session_params_init\0");
            let model_load: FnModelLoad = sym!(FnModelLoad, b"transcribe_model_load_file\0");
            let session_init: FnSessionInit = sym!(FnSessionInit, b"transcribe_session_init\0");
            let run: FnRun = sym!(FnRun, b"transcribe_run\0");
            let text: FnText = sym!(FnText, b"transcribe_full_text\0");
            let session_free: FnFree = sym!(FnFree, b"transcribe_session_free\0");
            let model_free: FnFree = sym!(FnFree, b"transcribe_model_free\0");
            let status: Option<FnStatus> = lib.get::<FnStatus>(b"transcribe_status_string\0").ok().map(|s| *s);
            let why = |code: i32| -> String {
                match status {
                    Some(f) => {
                        let p = f(code);
                        if p.is_null() { format!("status {code}") } else { format!("{} (status {code})", CStr::from_ptr(p).to_string_lossy()) }
                    }
                    None => format!("status {code}"),
                }
            };

            let v = version();
            let vs = if v.is_null() { String::new() } else { CStr::from_ptr(v).to_string_lossy().into_owned() };
            let is_v060 = match vs.as_str() {
                "0.6.0" => true,
                "0.4.2" => false,
                _ => {
                    return Err(format!(
                        "transcribe.dll is version {vs:?}; version 0.6.0 or 0.4.2 is needed"
                    ));
                }
            };
            let profile = dll_model_profile(model);
            if !is_v060 && profile.requires_v060 {
                return Err(format!(
                    "Speech engine v0.6.0 is required for {} — click Update Speech Engine in Settings → Voice & AI.",
                    profile.label
                ));
            }
            let run_params_init_v060 = if is_v060 {
                let abi_size: FnAbiStructSize = sym!(FnAbiStructSize, b"transcribe_abi_struct_size\0");
                let mp_sz = abi_size(TRANSCRIBE_ABI_MODEL_PARAMS);
                let sp_sz = abi_size(TRANSCRIBE_ABI_SESSION_PARAMS);
                let rp_sz = abi_size(TRANSCRIBE_ABI_RUN_PARAMS);
                if mp_sz != std::mem::size_of::<ModelParams>()
                    || sp_sz != std::mem::size_of::<SessionParams>()
                    || rp_sz != std::mem::size_of::<RunParamsV060>()
                {
                    return Err(format!(
                        "transcribe.dll ABI struct sizes ({mp_sz}/{sp_sz}/{rp_sz}) don't match this app"
                    ));
                }
                Some(sym!(FnRunParamsInitV060, b"transcribe_run_params_init\0"))
            } else {
                None
            };
            let model_supports: Option<FnModelSupports> = is_v060
                .then(|| lib.get::<FnModelSupports>(b"transcribe_model_supports\0").ok().map(|s| *s))
                .flatten();
            let model_arch_fn: Option<FnModelArch> = is_v060
                .then(|| lib.get::<FnModelArch>(b"transcribe_model_arch\0").ok().map(|s| *s))
                .flatten();

            let cdir = CString::new(abs_dir.to_string_lossy().as_bytes()).map_err(|_| "bad runtime folder name")?;
            if init(cdir.as_ptr()) != 0 {
                return Err("the speech runtime couldn't start its backend".into());
            }
            let mut mp: ModelParams = std::mem::zeroed();
            let mut sp: SessionParams = std::mem::zeroed();
            mp_init(&mut mp);
            sp_init(&mut sp);
            if mp.struct_size != DLL_MODEL_PARAMS_SIZE
                || sp.struct_size != DLL_SESSION_PARAMS_SIZE
                || std::mem::size_of::<ModelParams>() as u64 != DLL_MODEL_PARAMS_SIZE
                || std::mem::size_of::<SessionParams>() as u64 != DLL_SESSION_PARAMS_SIZE
            {
                return Err("transcribe.dll uses settings this app doesn't understand".into());
            }
            mp.backend = if gpu { 3 } else { 1 }; // Vulkan / CPU
            type ModelBackend = unsafe extern "C" fn(*const c_void) -> *const std::ffi::c_char;
            let backend = if gpu {
                Some(sym!(ModelBackend, b"transcribe_model_backend\0"))
            } else {
                None
            };
            sp.n_threads = threads;
            let cmodel = CString::new(model.to_string_lossy().as_bytes()).map_err(|_| "bad model file name")?;
            let mut m: *mut c_void = std::ptr::null_mut();
            let rc = model_load(cmodel.as_ptr(), &mp, &mut m);
            if rc != 0 || m.is_null() {
                return Err(format!("the speech model couldn't be loaded: {}", why(rc)));
            }
            if let Some(backend) = backend {
                let name = backend(m);
                if name.is_null() || !CStr::from_ptr(name).to_bytes().starts_with(b"Vulkan") {
                    model_free(m);
                    return Err("Vulkan speech acceleration unavailable".into());
                }
            }
            let supports_vocabulary = model_supports.is_some_and(|f| f(m, TRANSCRIBE_FEAT_VOCABULARY));
            let model_arch = model_arch_fn
                .and_then(|f| {
                    let p = f(m);
                    (!p.is_null()).then(|| CStr::from_ptr(p).to_string_lossy().into_owned())
                })
                .unwrap_or_default();
            let is_parakeet_ultra = model
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.to_ascii_lowercase().contains("parakeet-ultra"));
            let mut s: *mut c_void = std::ptr::null_mut();
            let rc = session_init(m, &sp, &mut s);
            if rc != 0 || s.is_null() {
                model_free(m);
                return Err(format!("the speech session couldn't start: {}", why(rc)));
            }
            Ok(InProcessEngine {
                model: m,
                session: s,
                is_v060,
                supports_vocabulary,
                is_parakeet_ultra,
                model_arch,
                run_params_init_v060,
                run,
                text,
                status,
                session_free,
                model_free,
                _lib: lib,
            })
        }
    }

    // The worker validates samples as it decodes the request. Don't allocate
    // and copy the full recording a second time immediately before inference.
    fn run_finite(&mut self, clean: &[f32], vocab: &str, language: &str) -> Result<String, String> {
        if clean.is_empty() {
            return Ok(String::new());
        }
        unsafe {
            let rc = if self.is_v060 {
                if let Some(rp_init) = self.run_params_init_v060 {
                    let mut rp: RunParamsV060 = std::mem::zeroed();
                    rp_init(&mut rp);
                    if rp.struct_size != DLL_RUN_PARAMS_V060_SIZE {
                        return Err("transcribe.dll run settings size mismatch".into());
                    }
                    let vocab_cstrings = if self.supports_vocabulary {
                        parse_priority_vocab_cstrings(vocab)
                    } else {
                        Vec::new()
                    };
                    let vocab_ptrs: Vec<*const c_char> =
                        vocab_cstrings.iter().map(|c| c.as_ptr()).collect();
                    if !vocab_ptrs.is_empty() {
                        rp.vocabulary = vocab_ptrs.as_ptr();
                        rp.n_vocabulary = vocab_ptrs.len() as i32;
                    }
                    let lang_cstr = filter_transcribe_language_for_model(
                        &self.model_arch,
                        self.is_parakeet_ultra,
                        language,
                    )
                    .and_then(|code| CString::new(code).ok());
                    if let Some(ref c) = lang_cstr {
                        rp.language = c.as_ptr();
                    }
                    let rc = (self.run)(
                        self.session,
                        clean.as_ptr(),
                        clean.len() as i32,
                        std::ptr::from_mut(&mut rp).cast(),
                    );
                    drop(lang_cstr);
                    drop(vocab_ptrs);
                    drop(vocab_cstrings);
                    rc
                } else {
                    (self.run)(self.session, clean.as_ptr(), clean.len() as i32, std::ptr::null_mut())
                }
            } else {
                // 0.4.2 uses the library's per-run defaults; CPU threads are set at session init.
                (self.run)(self.session, clean.as_ptr(), clean.len() as i32, std::ptr::null_mut())
            };
            if rc == TRANSCRIBE_STATUS_INPUT_TOO_SHORT
                || (rc == TRANSCRIBE_STATUS_INVALID_ARG && clean.len() < 320)
            {
                return Ok(String::new());
            }
            if rc == TRANSCRIBE_STATUS_OUTPUT_TRUNCATED || rc == TRANSCRIBE_STATUS_OUTPUT_REPETITION {
                let p = (self.text)(self.session);
                if p.is_null() {
                    return Ok(String::new());
                }
                let raw = CStr::from_ptr(p).to_string_lossy();
                return Ok(trim_runaway_tail_repetition(raw.trim()));
            }
            if rc != 0 {
                let msg = match self.status {
                    Some(f) => {
                        let p = f(rc);
                        if p.is_null() {
                            format!("status {rc}")
                        } else {
                            format!("{} (status {rc})", CStr::from_ptr(p).to_string_lossy())
                        }
                    }
                    None => format!("status {rc}"),
                };
                if rc == TRANSCRIBE_STATUS_OOM || rc == TRANSCRIBE_STATUS_BACKEND {
                    return Err(format!("{GPU_BACKEND_ERR_PREFIX}speech recognition failed: {msg}"));
                }
                return Err(format!("speech recognition failed: {msg}"));
            }
            let p = (self.text)(self.session);
            if p.is_null() {
                return Err("speech recognition returned nothing".into());
            }
            Ok(CStr::from_ptr(p).to_string_lossy().trim().to_string())
        }
    }
}

impl Drop for InProcessEngine {
    fn drop(&mut self) {
        unsafe {
            if !self.session.is_null() {
                (self.session_free)(self.session);
            }
            if !self.model.is_null() {
                (self.model_free)(self.model);
            }
        }
    }
}

fn clamp_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn write_str_frame(w: &mut impl Write, s: &str) -> io::Result<()> {
    if s.len() > MAX_FRAME_STR_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "framed string exceeds limit"));
    }
    w.write_all(&(s.len() as u32).to_le_bytes())?;
    w.write_all(s.as_bytes())
}

fn read_str_frame(r: &mut impl Read) -> io::Result<String> {
    let mut len_buf = [0u8; 4];
    r.read_exact(&mut len_buf)?;
    let len = u32::from_le_bytes(len_buf) as usize;
    if len > MAX_FRAME_STR_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "framed string exceeds limit"));
    }
    let mut bytes = vec![0u8; len];
    r.read_exact(&mut bytes)?;
    String::from_utf8(bytes).map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid UTF-8 in framed string"))
}

fn write_init_req(w: &mut impl Write, dir: &Path, model: &Path, threads: i32) -> io::Result<()> {
    let dir_s = dir.to_string_lossy();
    let model_s = model.to_string_lossy();
    write_str_frame(w, &dir_s)?;
    write_str_frame(w, &model_s)?;
    w.write_all(&threads.to_le_bytes())
}

fn read_init_req(r: &mut impl Read) -> io::Result<(PathBuf, PathBuf, i32)> {
    let dir = PathBuf::from(read_str_frame(r)?);
    let model = PathBuf::from(read_str_frame(r)?);
    let mut tb = [0u8; 4];
    r.read_exact(&mut tb)?;
    Ok((dir, model, i32::from_le_bytes(tb)))
}

fn write_status_reply(w: &mut impl Write, res: Result<&str, &str>) -> io::Result<()> {
    match res {
        Ok(s) => {
            w.write_all(&[0u8])?;
            write_str_frame(w, clamp_utf8(s, MAX_FRAME_STR_BYTES))
        }
        Err(e) => {
            w.write_all(&[1u8])?;
            write_str_frame(w, clamp_utf8(e, MAX_FRAME_STR_BYTES))
        }
    }
}

fn read_status_reply(r: &mut impl Read) -> io::Result<Result<String, String>> {
    let mut tag = [0u8; 1];
    r.read_exact(&mut tag)?;
    match tag[0] {
        0 => Ok(Ok(read_str_frame(r)?)),
        1 => Ok(Err(read_str_frame(r)?)),
        _ => Err(io::Error::new(io::ErrorKind::InvalidData, "invalid speech worker status tag")),
    }
}

// transcribe_run refuses the entire chunk on a single NaN or infinity.
fn finite_sample(sample: f32) -> f32 {
    if sample.is_finite() { sample } else { 0.0 }
}

#[derive(Debug, PartialEq)]
struct RunRequest {
    samples: Vec<f32>,
    vocab: String,
    language: String,
}

fn write_run_req(w: &mut impl Write, samples: &[f32], vocab: &str, language: &str) -> io::Result<()> {
    if samples.len() > MAX_CHUNK_SAMPLES {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "speech chunk exceeds limit"));
    }
    if samples.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "speech chunk is empty"));
    }
    let mut payload = vec![[0u8; 4]; samples.len() + 1];
    payload[0] = (samples.len() as u32).to_le_bytes();
    for (word, &sample) in payload[1..].iter_mut().zip(samples) {
        *word = finite_sample(sample).to_le_bytes();
    }
    w.write_all(payload.as_flattened())?;
    write_str_frame(w, clamp_utf8(vocab, MAX_FRAME_STR_BYTES))?;
    write_str_frame(w, clamp_utf8(language, 64))
}

fn write_shutdown_req(w: &mut impl Write) -> io::Result<()> {
    w.write_all(&0u32.to_le_bytes())
}

fn read_run_req(r: &mut impl Read) -> io::Result<Option<RunRequest>> {
    let mut hdr = [0u8; 4];
    match r.read(&mut hdr[..1])? {
        0 => return Ok(None),
        1 => r.read_exact(&mut hdr[1..])?,
        _ => unreachable!(),
    }
    let count = u32::from_le_bytes(hdr) as usize;
    if count == 0 {
        return Ok(None);
    }
    if count > MAX_CHUNK_SAMPLES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "speech chunk exceeds limit"));
    }
    let mut bytes = vec![[0u8; 4]; count];
    r.read_exact(bytes.as_flattened_mut())?;
    let samples = bytes.iter().map(|&b| finite_sample(f32::from_le_bytes(b))).collect();
    let vocab = read_str_frame(r)?;
    let language = read_str_frame(r)?;
    Ok(Some(RunRequest { samples, vocab, language }))
}

#[cfg(windows)]
fn isolate_protocol_stdout() -> Option<(std::fs::File, Option<std::fs::File>)> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle};
    use windows_sys::Win32::Foundation::{
        CloseHandle, DuplicateHandle, DUPLICATE_SAME_ACCESS, HANDLE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::System::Console::{GetStdHandle, SetStdHandle, STD_OUTPUT_HANDLE};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    const O_WRONLY: i32 = 1;
    extern "C" {
        fn _open_osfhandle(osfhandle: isize, flags: i32) -> i32;
        fn _dup2(fd1: i32, fd2: i32) -> i32;
        fn _close(fd: i32) -> i32;
    }

    unsafe {
        let raw_out = GetStdHandle(STD_OUTPUT_HANDLE);
        if raw_out.is_null() || raw_out == INVALID_HANDLE_VALUE {
            return None;
        }
        let proc = GetCurrentProcess();
        let mut dup: HANDLE = std::ptr::null_mut();
        if DuplicateHandle(proc, raw_out, proc, &mut dup, 0, 0, DUPLICATE_SAME_ACCESS) == 0 || dup.is_null() {
            return None;
        }
        let proto = std::fs::File::from_raw_handle(dup as _);
        let nul_guard = std::fs::OpenOptions::new().write(true).open("NUL").ok()?;
        let nul_raw = nul_guard.as_raw_handle() as HANDLE;
        if SetStdHandle(STD_OUTPUT_HANDLE, nul_raw) == 0 {
            return None;
        }
        let mut nul_crt: HANDLE = std::ptr::null_mut();
        if DuplicateHandle(proc, nul_raw, proc, &mut nul_crt, 0, 0, DUPLICATE_SAME_ACCESS) == 0
            || nul_crt.is_null()
        {
            return None;
        }
        let nul_fd = _open_osfhandle(nul_crt as isize, O_WRONLY);
        if nul_fd < 0 {
            let _ = CloseHandle(nul_crt);
            return None;
        }
        if nul_fd != 1 {
            let ok = _dup2(nul_fd, 1) == 0;
            let _ = _close(nul_fd);
            if !ok {
                return None;
            }
        }
        Some((proto, Some(nul_guard)))
    }
}

/// Entry point for the headless `draftr.exe --speech-worker` child process.
pub fn run_worker_main() -> i32 {
    #[cfg(windows)]
    {
        if !speech_gpu_requested() {
            std::env::set_var("VK_DRIVER_FILES", "nonexistent");
            std::env::set_var("VK_ICD_FILENAMES", "nonexistent");
        }

        let Some((proto_file, _nul_guard)) = isolate_protocol_stdout() else {
            return 1;
        };
        let mut out = BufWriter::new(proto_file);
        let stdin = io::stdin();
        let mut inp = BufReader::new(stdin.lock());
        run_worker_loop(&mut inp, &mut out)
    }
    #[cfg(not(windows))]
    {
        let stdin = io::stdin();
        let stdout = io::stdout();
        let mut inp = BufReader::new(stdin.lock());
        let mut out = BufWriter::new(stdout.lock());
        run_worker_loop(&mut inp, &mut out)
    }
}

// Only in the disposable worker. Closing its pipe lets the parent replay the audio on CPU.
fn gpu_deadline(timeout: Duration) -> std::sync::mpsc::Sender<()> {
    use std::sync::mpsc::{channel, RecvTimeoutError};
    let (guard, cancel) = channel();
    std::thread::spawn(move || {
        if cancel.recv_timeout(timeout) == Err(RecvTimeoutError::Timeout) {
            // A stalled GPU driver may hold locks needed by normal DLL shutdown.
            #[cfg(windows)]
            unsafe {
                use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
                TerminateProcess(GetCurrentProcess(), 124);
            }
            std::process::exit(124);
        }
    });
    guard
}

fn run_worker_loop(inp: &mut impl Read, out: &mut impl Write) -> i32 {
    let (dir, model, threads) = match read_init_req(inp) {
        Ok(cfg) => cfg,
        Err(e) => {
            let _ = write_status_reply(out, Err(&format!("bad speech worker init: {e}")));
            let _ = out.flush();
            return 1;
        }
    };
    let gpu = speech_gpu_requested();
    let guard = gpu.then(|| gpu_deadline(Duration::from_secs(30)));
    let loaded = InProcessEngine::load(&dir, &model, threads, gpu).and_then(|mut e| {
        // Prime the Vulkan compute graph while startup CPU standby is still serving
        // immediate dictations so the first real utterance after standby reap stays on GPU.
        if gpu {
            let warmup = vec![0.0_f32; 3 * SAMPLE_RATE];
            e.run_finite(&warmup, "", "")?;
        }
        Ok(e)
    });
    drop(guard);
    let mut engine = match loaded {
        Ok(e) => {
            if write_status_reply(out, Ok("")).is_err() || out.flush().is_err() {
                return 1;
            }
            e
        }
        Err(msg) => {
            let reply_msg = if gpu && !is_gpu_backend_error_msg(&msg) {
                format!("{GPU_BACKEND_ERR_PREFIX}{msg}")
            } else {
                msg
            };
            let _ = write_status_reply(out, Err(&reply_msg));
            let _ = out.flush();
            return 1;
        }
    };
    loop {
        match read_run_req(inp) {
            Ok(Some(req)) => {
                let guard = gpu.then(|| {
                    gpu_deadline(Duration::from_secs(10 + (req.samples.len() / SAMPLE_RATE) as u64))
                });
                let res = engine.run_finite(&req.samples, &req.vocab, &req.language);
                drop(guard);
                let wire = match &res {
                    Ok(t) => write_status_reply(out, Ok(t)),
                    Err(e) => write_status_reply(out, Err(e)),
                };
                if wire.is_err() || out.flush().is_err() {
                    return 1;
                }
            }
            Ok(None) => return 0,
            Err(_) => return 1,
        }
    }
}

#[cfg(windows)]
struct JobGuard(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
unsafe impl Send for JobGuard {}

#[cfg(windows)]
impl JobGuard {
    fn create() -> Option<Self> {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::JobObjects::{
            CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        };
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return None;
            }
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                std::ptr::from_ref(&info).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            if ok == 0 {
                CloseHandle(job);
                return None;
            }
            Some(Self(job))
        }
    }

    fn assign(&self, child: &std::process::Child) -> bool {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Foundation::HANDLE;
        use windows_sys::Win32::System::JobObjects::AssignProcessToJobObject;
        unsafe { AssignProcessToJobObject(self.0, child.as_raw_handle() as HANDLE) != 0 }
    }
}

#[cfg(windows)]
impl Drop for JobGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                windows_sys::Win32::Foundation::CloseHandle(self.0);
            }
        }
    }
}

#[cfg(windows)]
fn format_exit_status(status: Option<std::process::ExitStatus>) -> String {
    match status.and_then(|s| s.code()) {
        Some(code) => {
            let u = code as u32;
            if u >= 0x8000_0000 {
                format!("exit 0x{u:08X}")
            } else {
                format!("exit {code}")
            }
        }
        None => "unknown exit".to_owned(),
    }
}

#[cfg(windows)]
type WorkerReply = io::Result<Result<String, String>>;

#[cfg(windows)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PendingReply {
    None,
    Init,
    Chunk,
}

#[cfg(windows)]
struct WorkerReplies {
    rx: std::sync::mpsc::Receiver<WorkerReply>,
    pending: PendingReply,
}

#[cfg(windows)]
impl WorkerReplies {
    fn start_with_init(
        stdout: BufReader<std::process::ChildStdout>,
        on_init: Option<Box<dyn FnOnce(bool) + Send>>,
    ) -> io::Result<Self> {
        Self::start_reader_with_init(stdout, on_init)
    }

    fn start_reader_with_init<R: Read + Send + 'static>(
        mut reader: R,
        mut on_init: Option<Box<dyn FnOnce(bool) + Send>>,
    ) -> io::Result<Self> {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        std::thread::Builder::new().name("speech-replies".into()).spawn(move || loop {
            let reply = read_status_reply(&mut reader);
            let init_ok = matches!(reply, Ok(Ok(_)));
            let failed = reply.is_err();
            let sent = tx.send(reply).is_ok();
            // Queue the init reply into `rx` BEFORE triggering standby reap so
            // `exchange()` never sees `GpuReady` while `rx` is still empty.
            if let Some(cb) = on_init.take() {
                cb(init_ok);
            }
            if !sent || failed { break; }
        })?;
        Ok(Self { rx, pending: PendingReply::None })
    }

    fn wait(&self) -> WorkerReply {
        self.rx.recv().map_err(|_| io::ErrorKind::BrokenPipe)?
    }

    fn poll(&self, budget: Duration) -> io::Result<Option<Result<String, String>>> {
        use std::sync::mpsc::RecvTimeoutError;
        match self.rx.recv_timeout(budget) {
            Ok(result) => result.map(Some),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err(io::ErrorKind::BrokenPipe.into()),
        }
    }

    fn exchange(
        &mut self,
        stdin: &mut impl Write,
        chunk: &[f32],
        vocab: &str,
        language: &str,
        budget: Option<Duration>,
        mut cpu: impl FnMut() -> Result<String, String>,
    ) -> WorkerReply {
        // No request IDs. Drain the startup ack or exactly one obsolete reply before sending again.
        let mut budget = budget;
        // A blank fallback cannot supersede valid speech still on the GPU.
        let mut fallback = || cpu().ok().filter(|text| !text.trim().is_empty());
        if self.pending != PendingReply::None {
            let was_init = self.pending == PendingReply::Init;
            let previous = match self.poll(Duration::ZERO)? {
                Some(reply) => reply,
                None => {
                    if let Some(text) = fallback() { return Ok(Ok(text)); }
                    budget = None;
                    self.wait()?
                }
            };
            self.pending = PendingReply::None;
            if let Err(err_msg) = previous {
                if was_init || is_gpu_backend_error_msg(&err_msg) {
                    return Ok(Err(err_msg));
                }
                // Non-fatal error from an already-superseded timed-out chunk; discard it
                // so the current chunk still runs normally on the healthy GPU worker.
            }
        }
        write_run_req(stdin, chunk, vocab, language)?;
        stdin.flush()?;
        if let Some(limit) = budget {
            if let Some(reply) = self.poll(limit)? { return Ok(reply); }
            if let Some(text) = fallback() {
                self.pending = PendingReply::Chunk;
                return Ok(Ok(text));
            }
        }
        // On CPU failure the current GPU reply is still valid and covered by the child watchdog.
        self.wait()
    }
}

// Short previews can be fast before the first sentence-sized GPU request is ready.
#[cfg(windows)]
#[derive(Default)]
struct GpuWarmup {
    fast: u8,
}

#[cfg(windows)]
impl GpuWarmup {
    const SHORT_PREVIEWS: u8 = 12;

    fn active(&self) -> bool {
        self.fast < Self::SHORT_PREVIEWS
    }

    fn budget(&self, gpu: bool, finishing: bool, samples: usize) -> Option<Duration> {
        // A new input length can stall even a warm GPU. Only actual stops
        // retain the startup deadline, never ordinary background previews.
        (gpu && (self.active() || finishing))
            .then(|| Duration::from_millis(100 + 10 * (samples / SAMPLE_RATE) as u64))
    }

    fn observe(&mut self, missed_budget: bool, samples: usize) {
        if !self.active() { return; }
        self.fast = if missed_budget { 0 } else { self.fast + 1 };
        if self.fast >= 4 && samples >= 3 * SAMPLE_RATE {
            self.fast = Self::SHORT_PREVIEWS;
        }
    }
}

#[cfg(windows)]
enum InitStandby<T> {
    WaitingForGpu,
    GpuReady,
    GpuFailed,
    Armed(T),
    InUse { reap_on_return: bool, prior_failed: bool },
}

#[cfg(windows)]
struct StandbyCell<T>(std::sync::Mutex<InitStandby<T>>);

#[cfg(windows)]
impl<T> StandbyCell<T> {
    fn new() -> Self {
        Self(std::sync::Mutex::new(InitStandby::WaitingForGpu))
    }

    fn arm(&self, standby: T) -> Option<T> {
        let mut g = crate::storage::lock_unpoisoned(&self.0);
        match *g {
            InitStandby::WaitingForGpu | InitStandby::GpuFailed => {
                *g = InitStandby::Armed(standby);
                None
            }
            InitStandby::GpuReady | InitStandby::InUse { .. } => Some(standby),
            InitStandby::Armed(_) => {
                match std::mem::replace(&mut *g, InitStandby::Armed(standby)) {
                    InitStandby::Armed(prev) => Some(prev),
                    _ => None,
                }
            }
        }
    }

    fn on_gpu_init(&self, ok: bool) -> Option<T> {
        let mut g = crate::storage::lock_unpoisoned(&self.0);
        if ok {
            match &mut *g {
                InitStandby::InUse { reap_on_return, .. } => {
                    *reap_on_return = true;
                    None
                }
                _ => match std::mem::replace(&mut *g, InitStandby::GpuReady) {
                    InitStandby::Armed(v) => Some(v),
                    _ => None,
                },
            }
        } else {
            match &mut *g {
                InitStandby::WaitingForGpu => *g = InitStandby::GpuFailed,
                InitStandby::InUse { prior_failed, .. } => *prior_failed = true,
                _ => {}
            }
            None
        }
    }

    fn take(&self) -> Option<T> {
        let mut g = crate::storage::lock_unpoisoned(&self.0);
        if matches!(*g, InitStandby::Armed(_)) {
            match std::mem::replace(&mut *g, InitStandby::GpuReady) {
                InitStandby::Armed(v) => Some(v),
                _ => None,
            }
        } else {
            None
        }
    }

    /// Runs `f` on the standby (spawning via `init` if needed) WITHOUT holding the mutex
    /// across blocking process spawn or transcription I/O. Returns any standby that must
    /// be reaped outside the lock if GPU init completed while it was checked out.
    fn with_or_init<E>(
        &self,
        init: impl FnOnce() -> Result<T, E>,
        f: impl FnOnce(&mut T) -> Result<String, E>,
    ) -> (Result<String, E>, Option<T>) {
        let (existing, was_waiting) = {
            let mut g = crate::storage::lock_unpoisoned(&self.0);
            let prior_failed = matches!(*g, InitStandby::GpuFailed);
            let was_waiting = matches!(*g, InitStandby::WaitingForGpu);
            let prev = std::mem::replace(
                &mut *g,
                InitStandby::InUse { reap_on_return: false, prior_failed },
            );
            let existing = match prev {
                InitStandby::Armed(v) => Some(v),
                _ => None,
            };
            (existing, was_waiting)
        };

        let mut standby = match existing {
            Some(v) => v,
            None => match init() {
                Ok(v) => v,
                Err(e) => {
                    let mut g = crate::storage::lock_unpoisoned(&self.0);
                    if let InitStandby::InUse { reap_on_return, prior_failed } = *g {
                        *g = if reap_on_return {
                            InitStandby::GpuReady
                        } else if prior_failed {
                            InitStandby::GpuFailed
                        } else if was_waiting {
                            InitStandby::WaitingForGpu
                        } else {
                            InitStandby::GpuReady
                        };
                    }
                    return (Err(e), None);
                }
            },
        };

        let result = f(&mut standby);
        let reap = {
            let mut g = crate::storage::lock_unpoisoned(&self.0);
            match *g {
                InitStandby::InUse { reap_on_return: true, .. } => {
                    *g = InitStandby::GpuReady;
                    Some(standby)
                }
                _ => {
                    *g = InitStandby::Armed(standby);
                    None
                }
            }
        };
        (result, reap)
    }

    fn is_armed(&self) -> bool {
        let g = crate::storage::lock_unpoisoned(&self.0);
        matches!(*g, InitStandby::Armed(_))
    }
}

#[cfg(windows)]
fn reap_standby_async(cpu: WorkerEngine) {
    let _ = std::thread::Builder::new()
        .name("speech-standby-reap".into())
        .spawn(move || drop(cpu));
}

#[cfg(windows)]
#[cfg_attr(test, allow(dead_code))]
struct WorkerEngine {
    child: std::process::Child,
    stdin: Option<BufWriter<std::process::ChildStdin>>,
    replies: WorkerReplies,
    standby: std::sync::Arc<StandbyCell<WorkerEngine>>,
    warmup: GpuWarmup,
    _job: Option<JobGuard>,
    exe: PathBuf,
    dir: PathBuf,
    model: PathBuf,
    threads: i32,
    gpu: bool,
}

#[cfg(windows)]
#[cfg_attr(test, allow(dead_code))]
impl WorkerEngine {
    fn spawn(dir: &Path, model: &Path, threads: i32, gpu: bool) -> Result<Self, String> {
        let exe = std::env::current_exe()
            .map_err(|e| format!("couldn't locate Draftr executable for speech worker: {e}"))?;
        Self::spawn_with_exe(&exe, dir, model, threads, gpu)
    }

    fn spawn_with_exe(
        exe: &Path,
        dir: &Path,
        model: &Path,
        threads: i32,
        gpu: bool,
    ) -> Result<Self, String> {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};

        let mut cmd = Command::new(exe);
        cmd.env("DRAFTR_SPEECH_GPU", if gpu { "1" } else { "0" });
        if !gpu {
            cmd.env("VK_DRIVER_FILES", "nonexistent")
                .env("VK_ICD_FILENAMES", "nonexistent");
        }
        cmd.arg("--speech-worker")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("couldn't start speech worker: {e}"))?;

        let job = JobGuard::create();
        if let Some(ref j) = job {
            let _ = j.assign(&child);
        }

        let mut stdin = child
            .stdin
            .take()
            .map(BufWriter::new)
            .ok_or_else(|| "speech worker stdin missing".to_string())?;
        let stdout = child
            .stdout
            .take()
            .map(BufReader::new)
            .ok_or_else(|| "speech worker stdout missing".to_string())?;

        let standby = std::sync::Arc::new(StandbyCell::new());
        let init_res = (|| -> Result<WorkerReplies, String> {
            write_init_req(&mut stdin, dir, model, threads)
                .and_then(|_| stdin.flush())
                .map_err(|e| format!("couldn't send speech worker setup: {e}"))?;
            let on_init: Option<Box<dyn FnOnce(bool) + Send>> = gpu.then(|| {
                let standby_reap = std::sync::Arc::clone(&standby);
                Box::new(move |ok: bool| {
                    if let Some(cpu) = standby_reap.on_gpu_init(ok) {
                        reap_standby_async(cpu);
                    }
                }) as Box<dyn FnOnce(bool) + Send>
            });
            let mut replies = WorkerReplies::start_with_init(stdout, on_init)
                .map_err(|e| format!("couldn't read speech worker replies: {e}"))?;
            // Only report ready when at least one worker has actually loaded the requested model.
            let reply = if gpu {
                match replies.poll(Duration::from_millis(100)) {
                    Ok(None) => {
                        if let Ok(cpu) = Self::spawn_with_exe(exe, dir, model, threads, false) {
                            if let Some(extra) = standby.arm(cpu) {
                                reap_standby_async(extra);
                            }
                            replies.pending = PendingReply::Init;
                            return Ok(replies);
                        }
                        replies.wait()
                    }
                    Ok(Some(reply)) => Ok(reply),
                    Err(e) => Err(e),
                }
            } else {
                replies.wait()
            };
            reply.map_err(|e| format!("speech worker stopped during load: {e}"))??;
            Ok(replies)
        })();

        if let Err(err) = init_res {
            drop(stdin);
            let exit_note = match child.try_wait() {
                Ok(Some(st)) => format_exit_status(Some(st)),
                _ => {
                    let _ = child.kill();
                    format_exit_status(child.wait().ok())
                }
            };
            crate::diagnostics::record_event(
                "speech-worker",
                &format!("Startup failed ({exit_note}): {err}"),
            );
            return Err(err);
        }

        Ok(Self {
            child,
            stdin: Some(stdin),
            replies: init_res?,
            standby,
            warmup: GpuWarmup::default(),
            _job: job,
            exe: exe.to_path_buf(),
            dir: dir.to_path_buf(),
            model: model.to_path_buf(),
            threads,
            gpu,
        })
    }

    fn try_exchange(
        &mut self,
        chunk: &[f32],
        vocab: &str,
        language: &str,
        finishing: bool,
    ) -> io::Result<Result<String, String>> {
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| io::Error::new(io::ErrorKind::BrokenPipe, "speech worker stdin closed"))?;
        // Keep the tight warmup deadline while a startup CPU standby is already warm;
        // once reaped, only cold-spawn a CPU standby on a genuine >1.5 s GPU stall.
        let budget = self
            .warmup
            .budget(self.gpu, finishing, chunk.len())
            .map(|b| if self.standby.is_armed() { b } else { b.max(Duration::from_millis(1_500)) });
        let mut missed_budget = false;
        let exe = &self.exe;
        let dir = &self.dir;
        let model = &self.model;
        let threads = self.threads;
        let standby = &self.standby;
        let result = self.replies.exchange(stdin, chunk, vocab, language, budget, || {
            missed_budget = true;
            let (out, reap) = standby.with_or_init(
                || Self::spawn_with_exe(exe, dir, model, threads, false),
                |cpu| cpu.run(chunk, vocab, language, false),
            );
            if let Some(cpu) = reap {
                reap_standby_async(cpu);
            }
            out
        });
        if budget.is_some() && matches!(result, Ok(Ok(_))) {
            // Retain the standby across a late reply and consecutive stop checks.
            if missed_budget && finishing {
                self.warmup = GpuWarmup::default();
            }
            self.warmup.observe(missed_budget, chunk.len());
            if !self.warmup.active() {
                if let Some(cpu) = self.standby.take() {
                    reap_standby_async(cpu);
                }
            }
        }
        result
    }

    fn run(
        &mut self,
        chunk: &[f32],
        vocab: &str,
        language: &str,
        finishing: bool,
    ) -> Result<String, String> {
        if chunk.is_empty() {
            return Ok(String::new());
        }
        match self.try_exchange(chunk, vocab, language, finishing) {
            Ok(Err(ref msg)) if self.gpu && is_gpu_backend_error_msg(msg) => {
                self.shutdown_child();
                *self = match self.standby.take() {
                    Some(cpu) => cpu,
                    None => Self::spawn_with_exe(&self.exe, &self.dir, &self.model, self.threads, false)?,
                };
                self.run(chunk, vocab, language, false)
            }
            Ok(res) => res,
            Err(err)
                if matches!(
                    err.kind(),
                    io::ErrorKind::BrokenPipe | io::ErrorKind::UnexpectedEof
                ) =>
            {
                let exit_note = format_exit_status(self.shutdown_child());
                crate::diagnostics::record_event(
                    "speech-worker",
                    &format!("Worker exited unexpectedly ({exit_note}), respawning"),
                );
                // A retained standby may also have exited. Let it perform its one normal restart.
                if let Some(cpu) = self.standby.take() {
                    *self = cpu;
                    return self.run(chunk, vocab, language, false);
                }
                let mut fresh = Self::spawn_with_exe(&self.exe, &self.dir, &self.model, self.threads, false)?;
                let retry = fresh.try_exchange(chunk, vocab, language, false);
                match retry {
                    Ok(res) => {
                        *self = fresh;
                        res
                    }
                    Err(e) => {
                        if e.kind() != io::ErrorKind::InvalidInput {
                            let retry_exit = format_exit_status(fresh.shutdown_child());
                            crate::diagnostics::record_event(
                                "speech-worker",
                                &format!("Respawned worker failed ({retry_exit}): {e}"),
                            );
                        }
                        *self = fresh;
                        Err(format!("speech worker communication failed: {e}"))
                    }
                }
            }
            Err(err) => {
                if err.kind() != io::ErrorKind::InvalidInput {
                    let exit_note = format_exit_status(self.shutdown_child());
                    crate::diagnostics::record_event(
                        "speech-worker",
                        &format!("Communication failed ({exit_note}): {err}"),
                    );
                }
                Err(format!("speech worker communication failed: {err}"))
            }
        }
    }

    fn shutdown_child(&mut self) -> Option<std::process::ExitStatus> {
        if let Some(mut stdin) = self.stdin.take() {
            let _ = write_shutdown_req(&mut stdin);
            let _ = stdin.flush();
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(500);
        loop {
            match self.child.try_wait() {
                Ok(Some(status)) => return Some(status),
                Ok(None) if std::time::Instant::now() < deadline => {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                _ => {
                    let _ = self.child.kill();
                    return self.child.wait().ok();
                }
            }
        }
    }
}

#[cfg(windows)]
impl Drop for WorkerEngine {
    fn drop(&mut self) {
        let _ = self.standby.take();
        self.shutdown_child();
    }
}

#[cfg(windows)]
fn set_dll_dir(dir: &Path) {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    unsafe {
        windows_sys::Win32::System::LibraryLoader::SetDllDirectoryW(wide.as_ptr());
    }
}

fn write_wav_bytes(samples: &[f32]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut buf = Vec::with_capacity(44 + data_len as usize);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&(36 + data_len).to_le_bytes());
    buf.extend_from_slice(b"WAVEfmt ");
    buf.extend_from_slice(&16u32.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes()); // PCM
    buf.extend_from_slice(&1u16.to_le_bytes()); // mono
    buf.extend_from_slice(&(SAMPLE_RATE as u32).to_le_bytes());
    buf.extend_from_slice(&(SAMPLE_RATE as u32 * 2).to_le_bytes());
    buf.extend_from_slice(&2u16.to_le_bytes());
    buf.extend_from_slice(&16u16.to_le_bytes());
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_len.to_le_bytes());
    for &s in samples {
        let clean = if s.is_finite() { s } else { 0.0 };
        let v = (clean.clamp(-1.0, 1.0) * 32767.0) as i16;
        buf.extend_from_slice(&v.to_le_bytes());
    }
    buf
}

#[allow(dead_code)]
fn write_wav(path: &Path, samples: &[f32]) -> std::io::Result<()> {
    let bytes = write_wav_bytes(samples);
    std::fs::write(path, bytes)
}

fn bounded_whisper_prompt(vocab: &str) -> String {
    const MAX_PROMPT_CHARS: usize = 500;
    let joined = crate::storage::vocab_words(vocab).join(", ");
    if joined.is_empty() {
        return String::new();
    }
    let normalized: String = joined
        .chars()
        .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
        .collect();
    let Some((limit_byte, next_ch)) = normalized.char_indices().nth(MAX_PROMPT_CHARS) else {
        return normalized;
    };
    let prefix = &normalized[..limit_byte];
    let is_sep = |c: char| c == ',' || c.is_whitespace();
    if is_sep(next_ch) {
        let trimmed = prefix.trim_end_matches(is_sep);
        return if trimmed.is_empty() {
            prefix.to_owned()
        } else {
            trimmed.to_owned()
        };
    }
    if let Some(cut_idx) = prefix.rfind(is_sep) {
        let trimmed = prefix[..cut_idx].trim_end_matches(is_sep);
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }
    prefix.to_owned()
}

pub fn build_whisper_server_args(
    model: &Path,
    port: u16,
    threads: i32,
    language: &str,
) -> Vec<String> {
    let eff_lang = effective_whisper_language(model, language);
    let mut args = vec![
        "-m".into(),
        model.to_string_lossy().into_owned(),
        "--host".into(),
        "127.0.0.1".into(),
        "--port".into(),
        port.to_string(),
        "-t".into(),
        threads.clamp(1, 32).to_string(),
        "-l".into(),
        eff_lang,
        "-bo".into(),
        "1".into(),
        "-bs".into(),
        "1".into(),
        "-nf".into(),
        "-nt".into(),
    ];
    if !cfg!(target_os = "macos") {
        args.push("-ng".into());
    }
    args.push("-ac".into());
    args.push(WHISPER_SERVER_AUDIO_CTX.to_string());
    args
}

/// Builds an RFC 7578 `multipart/form-data` request body for `whisper-server.exe /inference`.
/// Deliberately omits `audio_ctx`: shrinking per-request `audio_ctx` on reused server contexts
/// triggers corruption in `whisper.cpp` `b5907`.
pub fn build_multipart_inference_body(
    boundary: &str,
    wav_bytes: &[u8],
    language: &str,
    prompt: &str,
) -> Vec<u8> {
    let mut body = Vec::with_capacity(wav_bytes.len() + 512);
    let push_field = |buf: &mut Vec<u8>, name: &str, value: &str| {
        buf.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        buf.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
        );
        buf.extend_from_slice(value.as_bytes());
        buf.extend_from_slice(b"\r\n");
    };

    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        b"Content-Disposition: form-data; name=\"file\"; filename=\"audio.wav\"\r\n",
    );
    body.extend_from_slice(b"Content-Type: audio/wav\r\n\r\n");
    body.extend_from_slice(wav_bytes);
    body.extend_from_slice(b"\r\n");

    push_field(&mut body, "response_format", "json");
    push_field(&mut body, "language", language);
    if !prompt.is_empty() {
        push_field(&mut body, "prompt", prompt);
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    body
}

pub fn compute_whisper_cli_audio_ctx(samples_len: usize) -> Option<usize> {
    let secs = samples_len as f64 / SAMPLE_RATE as f64;
    if secs > 25.0 {
        return None;
    }
    let raw = ((secs + 2.0) * 50.0).ceil() as usize;
    let ac = raw.next_multiple_of(64).clamp(256, 1500);
    (ac < 1500).then_some(ac)
}

pub fn build_whisper_cli_args(
    model: &Path,
    wav: &Path,
    threads: i32,
    language: &str,
    samples_len: usize,
    vocab: &str,
) -> Vec<String> {
    let eff_lang = effective_whisper_language(model, language);
    let mut args = vec![
        "-m".into(),
        model.to_string_lossy().into_owned(),
        "-f".into(),
        wav.to_string_lossy().into_owned(),
        "-l".into(),
        eff_lang,
        "-nt".into(),
        "-np".into(),
        "-bo".into(),
        "1".into(),
        "-bs".into(),
        "1".into(),
        "-nf".into(),
        "-ng".into(),
        "-t".into(),
        threads.clamp(1, 32).to_string(),
    ];
    if let Some(ac) = compute_whisper_cli_audio_ctx(samples_len) {
        args.push("-ac".into());
        args.push(ac.to_string());
    }
    let prompt = bounded_whisper_prompt(vocab);
    if !prompt.is_empty() {
        args.push("--prompt".into());
        args.push(prompt);
    }
    args
}

fn spawn_whisper_stderr_ring(stderr: std::process::ChildStderr) -> Arc<Mutex<VecDeque<u8>>> {
    let ring = Arc::new(Mutex::new(VecDeque::with_capacity(1024)));
    let sink = Arc::clone(&ring);
    let _ = std::thread::Builder::new()
        .name("whisper-server-stderr".into())
        .spawn(move || {
            let mut reader = stderr;
            let mut buf = [0u8; 1024];
            while let Ok(n) = reader.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let mut g = sink.lock().unwrap_or_else(|e| e.into_inner());
                for &b in &buf[..n] {
                    if g.len() >= WHISPER_STDERR_CAP {
                        g.pop_front();
                    }
                    g.push_back(b);
                }
            }
        });
    ring
}

fn read_whisper_stderr_tail(ring: &Arc<Mutex<VecDeque<u8>>>) -> String {
    let bytes: Vec<u8> = ring.lock().unwrap_or_else(|e| e.into_inner()).iter().copied().collect();
    String::from_utf8_lossy(&bytes)
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("")
        .trim()
        .to_owned()
}

pub struct WhisperServerEngine {
    server_exe: PathBuf,
    model: PathBuf,
    threads: i32,
    language: String,
    port: u16,
    child: Child,
    #[cfg(windows)]
    _job: Option<JobGuard>,
    agent: ureq::Agent,
}

impl WhisperServerEngine {
    pub fn spawn(
        server_exe: &Path,
        model: &Path,
        threads: i32,
        language: &str,
    ) -> Result<Self, String> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|e| format!("couldn't reserve loopback port for whisper-server: {e}"))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("couldn't read loopback port for whisper-server: {e}"))?
            .port();
        drop(listener);

        let norm_lang = crate::storage::normalize_speech_language(language);
        let args = build_whisper_server_args(model, port, threads, &norm_lang);
        let mut cmd = Command::new(server_exe);
        cmd.args(&args)
            .env("VK_DRIVER_FILES", "nonexistent")
            .env("VK_ICD_FILENAMES", "nonexistent")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        if let Some(dir) = server_exe.parent() {
            cmd.current_dir(dir);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("couldn't start whisper-server: {e}"))?;
        #[cfg(target_os = "macos")]
        crate::winput::register_child_pid(child.id());

        #[cfg(windows)]
        let job = {
            let j = JobGuard::create();
            if let Some(ref g) = j {
                let _ = g.assign(&child);
            }
            j
        };

        let stderr_ring = child.stderr.take().map(spawn_whisper_stderr_ring);
        let agent = ureq::AgentBuilder::new()
            .redirects(0)
            .try_proxy_from_env(false)
            .timeout_connect(Duration::from_secs(3))
            .timeout_read(WHISPER_SERVER_INFER_TIMEOUT)
            .build();

        let health_url = format!("http://127.0.0.1:{port}/health");
        let deadline = Instant::now() + WHISPER_SERVER_HEALTH_TIMEOUT;
        std::thread::sleep(Duration::from_millis(80));
        while Instant::now() < deadline {
            match child.try_wait() {
                Ok(Some(status)) => {
                    let tail = stderr_ring
                        .as_ref()
                        .map(read_whisper_stderr_tail)
                        .filter(|s| !s.is_empty());
                    return Err(match tail {
                        Some(msg) => format!("whisper-server exited ({status}): {msg}"),
                        None => format!("whisper-server exited ({status})"),
                    });
                }
                Ok(None) => {}
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("couldn't monitor whisper-server: {e}"));
                }
            }
            if let Ok(resp) = agent.get(&health_url).timeout(Duration::from_secs(1)).call() {
                if resp.status() == 200 {
                    let srv = Self {
                        server_exe: server_exe.to_path_buf(),
                        model: model.to_path_buf(),
                        threads: threads.clamp(1, 32),
                        language: norm_lang,
                        port,
                        child,
                        #[cfg(windows)]
                        _job: job,
                        agent,
                    };
                    #[cfg(target_os = "macos")]
                    {
                        let warm = vec![0.0f32; SAMPLE_RATE / 4];
                        let _ = srv.infer_chunk(&warm, "");
                    }
                    return Ok(srv);
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }

        let _ = child.kill();
        let _ = child.wait();
        let tail = stderr_ring
            .as_ref()
            .map(read_whisper_stderr_tail)
            .filter(|s| !s.is_empty());
        Err(match tail {
            Some(msg) => format!("timed out waiting for whisper-server /health: {msg}"),
            None => "timed out waiting for whisper-server /health".into(),
        })
    }

    fn infer_chunk(&self, chunk: &[f32], prompt: &str) -> Result<String, (bool, String)> {
        static REQ_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = REQ_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let boundary = format!("----DraftrWhisperBoundary{}-{seq}", std::process::id());
        let wav_bytes = write_wav_bytes(chunk);
        let eff_lang = effective_whisper_language(&self.model, &self.language);
        let body = build_multipart_inference_body(&boundary, &wav_bytes, &eff_lang, prompt);
        let url = format!("http://127.0.0.1:{}/inference", self.port);
        let ctype = format!("multipart/form-data; boundary={boundary}");

        match self
            .agent
            .post(&url)
            .set("Content-Type", &ctype)
            .timeout(WHISPER_SERVER_INFER_TIMEOUT)
            .send_bytes(&body)
        {
            Ok(resp) => {
                let raw = resp
                    .into_string()
                    .map_err(|e| (true, format!("couldn't read whisper-server response: {e}")))?;
                let val: serde_json::Value = serde_json::from_str(&raw)
                    .map_err(|e| (false, format!("invalid whisper-server JSON: {e}")))?;
                Ok(val["text"].as_str().unwrap_or("").trim().to_owned())
            }
            Err(ureq::Error::Status(code, resp)) => {
                let body_txt = resp.into_string().unwrap_or_default();
                let snippet = body_txt.lines().next().unwrap_or("").trim();
                Err((
                    code >= 500,
                    if snippet.is_empty() {
                        format!("whisper-server returned HTTP {code}")
                    } else {
                        format!("whisper-server returned HTTP {code}: {snippet}")
                    },
                ))
            }
            Err(ureq::Error::Transport(t)) => {
                Err((true, format!("whisper-server connection error: {t}")))
            }
        }
    }

    pub fn transcribe(&mut self, samples: &[f32], vocab: &str) -> Result<String, String> {
        self.transcribe_cancelable(samples, vocab, None)
    }

    pub fn transcribe_cancelable(
        &mut self,
        samples: &[f32],
        vocab: &str,
        cancel: Option<&std::sync::atomic::AtomicBool>,
    ) -> Result<String, String> {
        let is_canceled = || cancel.is_some_and(|c| c.load(std::sync::atomic::Ordering::Acquire));
        let prompt = bounded_whisper_prompt(vocab);
        let mut parts = Vec::new();
        for chunk in split_whisper_server_chunks(samples) {
            if is_canceled() {
                return Err("Cancelled.".into());
            }
            if rms(chunk) < 1e-4 {
                continue;
            }
            let text = match self.infer_chunk(chunk, &prompt) {
                Ok(t) => t,
                Err((true, err)) => {
                    if is_canceled() {
                        return Err("Cancelled.".into());
                    }
                    crate::diagnostics::record_event(
                        "whisper-server",
                        &format!("Worker failed ({err}), respawning"),
                    );
                    self.shutdown_child();
                    let fresh = Self::spawn(
                        &self.server_exe,
                        &self.model,
                        self.threads,
                        &self.language,
                    )?;
                    *self = fresh;
                    if is_canceled() {
                        return Err("Cancelled.".into());
                    }
                    self.infer_chunk(chunk, &prompt).map_err(|(_, e)| e)?
                }
                Err((false, err)) => return Err(err),
            };
            if !text.is_empty() {
                parts.push(text);
            }
        }
        Ok(parts.join(" "))
    }

    fn shutdown_child(&mut self) {
        #[cfg(target_os = "macos")]
        let pid = self.child.id();
        let _ = self.child.kill();
        let deadline = Instant::now() + Duration::from_millis(500);
        loop {
            match self.child.try_wait() {
                Ok(Some(_)) => {
                    #[cfg(target_os = "macos")]
                    crate::winput::unregister_child_pid(pid);
                    return;
                }
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                _ => {
                    #[cfg(target_os = "macos")]
                    crate::winput::unregister_child_pid(pid);
                    return;
                }
            }
        }
    }
}

impl Drop for WhisperServerEngine {
    fn drop(&mut self) {
        self.shutdown_child();
    }
}

fn run_cli(
    exe: &Path,
    model: &Path,
    threads: i32,
    language: &str,
    samples: &[f32],
    vocab: &str,
) -> Result<String, String> {
    struct TempWavGuard(PathBuf);
    impl Drop for TempWavGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    static WAV_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = WAV_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let wav = std::env::temp_dir().join(format!("draftr-{}-{seq}.wav", std::process::id()));
    write_wav(&wav, samples).map_err(|e| format!("couldn't write audio: {e}"))?;
    let _wav_guard = TempWavGuard(wav.clone());
    let args = build_whisper_cli_args(model, &wav, threads, language, samples.len(), vocab);
    let mut cmd = std::process::Command::new(exe);
    cmd.args(&args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // no console window
    }
    let child = cmd
        .spawn()
        .map_err(|e| format!("couldn't run whisper.cpp: {e}"))?;
    #[cfg(windows)]
    let _job = {
        let j = JobGuard::create();
        if let Some(ref g) = j {
            let _ = g.assign(&child);
        }
        j
    };
    let out = child
        .wait_with_output()
        .map_err(|e| format!("couldn't run whisper.cpp: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "whisper.cpp failed: {}",
            String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or("")
        ));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    Ok(text.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" "))
}

#[allow(dead_code)]
const PIPE_FRAME_MAGIC: u32 = 0x4452_5731;
#[allow(dead_code)]
const PIPE_MAX_VOCAB_BYTES: usize = 4096;
#[allow(dead_code)]
const PIPE_IDLE_UNLOAD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(180);

#[allow(dead_code)]
pub(crate) fn should_pipe_idle_unload(
    in_flight: usize,
    idle_elapsed: std::time::Duration,
    timeout: std::time::Duration,
) -> bool {
    in_flight == 0 && idle_elapsed >= timeout
}

#[allow(dead_code)]
pub(crate) fn write_pipe_whisper_req(
    w: &mut impl Write,
    vocab: &str,
    samples: &[f32],
) -> io::Result<()> {
    if samples.len() > MAX_CHUNK_SAMPLES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "audio chunk exceeded max sample count",
        ));
    }
    let prompt_bytes = vocab.as_bytes();
    let bounded_len = prompt_bytes.len().min(PIPE_MAX_VOCAB_BYTES);
    let mut end = bounded_len;
    while end > 0 && !vocab.is_char_boundary(end) {
        end -= 1;
    }
    let slice = &prompt_bytes[..end];
    w.write_all(&PIPE_FRAME_MAGIC.to_le_bytes())?;
    w.write_all(&(slice.len() as u32).to_le_bytes())?;
    w.write_all(slice)?;
    w.write_all(&(samples.len() as u32).to_le_bytes())?;
    for &s in samples {
        let clean = if s.is_finite() { s } else { 0.0 };
        w.write_all(&clean.to_le_bytes())?;
    }
    w.flush()
}

#[allow(dead_code)]
pub(crate) fn write_pipe_whisper_shutdown(w: &mut impl Write) -> io::Result<()> {
    w.write_all(&PIPE_FRAME_MAGIC.to_le_bytes())?;
    w.write_all(&0u32.to_le_bytes())?;
    w.write_all(&0u32.to_le_bytes())?;
    w.flush()
}

#[allow(dead_code)]
pub(crate) fn read_pipe_whisper_req(
    r: &mut impl Read,
) -> io::Result<Option<(String, Vec<f32>)>> {
    let mut magic_b = [0u8; 4];
    match r.read_exact(&mut magic_b) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let magic = u32::from_le_bytes(magic_b);
    if magic != PIPE_FRAME_MAGIC {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid whisper pipe frame magic",
        ));
    }
    let read_u32_le = |reader: &mut dyn Read| -> io::Result<u32> {
        let mut b = [0u8; 4];
        reader.read_exact(&mut b)?;
        Ok(u32::from_le_bytes(b))
    };
    let vocab_len = read_u32_le(r)? as usize;
    if vocab_len > PIPE_MAX_VOCAB_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "whisper pipe vocab frame too large",
        ));
    }
    let mut vocab_buf = vec![0u8; vocab_len];
    r.read_exact(&mut vocab_buf)?;
    let vocab = String::from_utf8(vocab_buf)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let sample_count = read_u32_le(r)? as usize;
    if sample_count == 0 {
        return Ok(None);
    }
    if sample_count > MAX_CHUNK_SAMPLES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "whisper pipe sample count exceeded limit",
        ));
    }
    let mut samples = Vec::with_capacity(sample_count);
    let mut raw = [0u8; 4];
    for _ in 0..sample_count {
        r.read_exact(&mut raw)?;
        let f = f32::from_le_bytes(raw);
        samples.push(if f.is_finite() { f } else { 0.0 });
    }
    Ok(Some((vocab, samples)))
}

#[allow(dead_code)]
pub(crate) fn write_pipe_whisper_reply(
    w: &mut impl Write,
    res: Result<&str, &str>,
) -> io::Result<()> {
    write_status_reply(w, res)
}

#[allow(dead_code)]
pub(crate) fn read_pipe_whisper_reply(r: &mut impl Read) -> io::Result<Result<String, String>> {
    read_status_reply(r)
}

#[cfg(target_os = "macos")]
struct PipeChildHandle {
    child: std::process::Child,
    stdin: BufWriter<std::process::ChildStdin>,
    stdout: BufReader<std::process::ChildStdout>,
    last_used: std::time::Instant,
}

#[cfg(target_os = "macos")]
fn terminate_pipe_child(mut handle: PipeChildHandle) {
    let pid = handle.child.id();
    let _ = write_pipe_whisper_shutdown(&mut handle.stdin);
    drop(handle.stdin);
    let deadline = Instant::now() + Duration::from_millis(500);
    loop {
        match handle.child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            _ => {
                let _ = handle.child.kill();
                let _ = handle.child.wait();
                break;
            }
        }
    }
    crate::winput::unregister_child_pid(pid);
}

#[cfg(target_os = "macos")]
struct PipeWorkerInner {
    exe: PathBuf,
    model: PathBuf,
    threads: i32,
    lang: std::sync::Mutex<String>,
    child: std::sync::Mutex<Option<PipeChildHandle>>,
    in_flight: std::sync::atomic::AtomicUsize,
    shutdown: std::sync::atomic::AtomicBool,
}

#[cfg(target_os = "macos")]
impl PipeWorkerInner {
    fn spawn_child(&self) -> Result<PipeChildHandle, String> {
        use std::io::BufRead;
        use std::process::{Command, Stdio};

        let lang = self.lang.lock().unwrap().clone();
        let mut cmd = Command::new(&self.exe);
        cmd.arg("--model")
            .arg(&self.model)
            .arg("--threads")
            .arg(self.threads.to_string())
            .arg("--lang")
            .arg(&lang)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Could not launch draftr-whisper-worker: {e}"))?;
        let pid = child.id();
        crate::winput::register_child_pid(pid);
        let kill_and_unregister = |child: &mut std::process::Child| {
            let _ = child.kill();
            let _ = child.wait();
            crate::winput::unregister_child_pid(pid);
        };
        let Some(stdin) = child.stdin.take() else {
            kill_and_unregister(&mut child);
            return Err("draftr-whisper-worker stdin unavailable".to_owned());
        };
        let Some(stdout) = child.stdout.take() else {
            kill_and_unregister(&mut child);
            return Err("draftr-whisper-worker stdout unavailable".to_owned());
        };
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        if let Err(e) = reader.read_line(&mut line) {
            kill_and_unregister(&mut child);
            return Err(format!("draftr-whisper-worker failed during Metal init: {e}"));
        }
        let trimmed = line.trim();
        if trimmed != "READY" {
            kill_and_unregister(&mut child);
            let detail = trimmed.strip_prefix("ERR ").unwrap_or(trimmed);
            return Err(if detail.is_empty() {
                "draftr-whisper-worker exited before becoming ready.".into()
            } else {
                format!("draftr-whisper-worker init failed: {detail}")
            });
        }
        Ok(PipeChildHandle {
            child,
            stdin: BufWriter::new(stdin),
            stdout: reader,
            last_used: std::time::Instant::now(),
        })
    }

    fn run_once(&self, samples: &[f32], prompt: &str) -> Result<String, String> {
        let mut guard = self.child.lock().unwrap();
        if guard.is_none() {
            *guard = Some(self.spawn_child()?);
        }
        let handle = guard.as_mut().unwrap();
        let res = (|| -> io::Result<Result<String, String>> {
            write_pipe_whisper_req(&mut handle.stdin, prompt, samples)?;
            read_pipe_whisper_reply(&mut handle.stdout)
        })();
        match res {
            Ok(inner) => {
                handle.last_used = std::time::Instant::now();
                inner
            }
            Err(err) => {
                if let Some(mut dead) = guard.take() {
                    let pid = dead.child.id();
                    let _ = dead.child.kill();
                    let _ = dead.child.wait();
                    crate::winput::unregister_child_pid(pid);
                }
                Err(format!("whisper worker pipe error: {err}"))
            }
        }
    }
}

#[cfg(target_os = "macos")]
pub struct WhisperPipeWorker {
    inner: std::sync::Arc<PipeWorkerInner>,
    watchdog: Option<std::thread::JoinHandle<()>>,
}

#[cfg(target_os = "macos")]
impl WhisperPipeWorker {
    pub fn start(
        exe: PathBuf,
        model: PathBuf,
        threads: i32,
        language: &str,
    ) -> Result<Self, String> {
        let lang = effective_whisper_language(&model, language);
        let inner = std::sync::Arc::new(PipeWorkerInner {
            exe,
            model,
            threads: threads.clamp(1, 32),
            lang: std::sync::Mutex::new(lang),
            child: std::sync::Mutex::new(None),
            in_flight: std::sync::atomic::AtomicUsize::new(0),
            shutdown: std::sync::atomic::AtomicBool::new(false),
        });
        // Warm immediately on load so first dictation has zero model-load latency.
        let initial = inner.spawn_child()?;
        *inner.child.lock().unwrap() = Some(initial);

        let watch_inner = std::sync::Arc::clone(&inner);
        let watchdog = std::thread::Builder::new()
            .name("draftr-whisper-idle".into())
            .spawn(move || loop {
                std::thread::sleep(std::time::Duration::from_secs(15));
                if watch_inner.shutdown.load(std::sync::atomic::Ordering::Acquire) {
                    break;
                }
                let idle_handle = {
                    let mut guard = watch_inner.child.lock().unwrap();
                    let in_flight = watch_inner
                        .in_flight
                        .load(std::sync::atomic::Ordering::Acquire);
                    let expired = guard.as_ref().is_some_and(|h| {
                        should_pipe_idle_unload(
                            in_flight,
                            h.last_used.elapsed(),
                            PIPE_IDLE_UNLOAD_TIMEOUT,
                        )
                    });
                    if expired {
                        guard.take()
                    } else {
                        None
                    }
                };
                if let Some(handle) = idle_handle {
                    terminate_pipe_child(handle);
                }
            })
            .ok();

        Ok(Self { inner, watchdog })
    }

    pub fn set_language(&self, language: &str) {
        let next = effective_whisper_language(&self.inner.model, language);
        let mut lang_guard = self.inner.lang.lock().unwrap();
        if *lang_guard == next {
            return;
        }
        *lang_guard = next;
        drop(lang_guard);
        if let Some(handle) = self.inner.child.lock().unwrap().take() {
            terminate_pipe_child(handle);
        }
    }

    pub fn model_label(&self) -> String {
        self.inner
            .model
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    pub fn run(&self, samples: &[f32], vocab: &str) -> Result<String, String> {
        struct Flight<'a>(&'a std::sync::atomic::AtomicUsize);
        impl Drop for Flight<'_> {
            fn drop(&mut self) {
                self.0.fetch_sub(1, std::sync::atomic::Ordering::Release);
            }
        }
        self.inner
            .in_flight
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        let _flight = Flight(&self.inner.in_flight);
        let prompt_words = crate::storage::vocab_words(vocab).join(", ");
        let prompt: String = prompt_words.chars().take(500).collect();

        match self.inner.run_once(samples, &prompt) {
            Ok(text) => Ok(text),
            Err(first_err) => {
                // Retry once by respawning a fresh worker after an unexpected crash.
                if first_err.starts_with("whisper worker pipe error:") {
                    self.inner.run_once(samples, &prompt)
                } else {
                    Err(first_err)
                }
            }
        }
    }
}

#[cfg(target_os = "macos")]
impl Drop for WhisperPipeWorker {
    fn drop(&mut self) {
        self.inner
            .shutdown
            .store(true, std::sync::atomic::Ordering::Release);
        if let Some(handle) = self.inner.child.lock().unwrap().take() {
            terminate_pipe_child(handle);
        }
        let _ = self.watchdog.take();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[cfg(windows)]
    #[test]
    fn standby_cell_reaps_armed_cpu_when_gpu_init_succeeds() {
        let cell = StandbyCell::new();
        assert!(cell.arm("cpu-1").is_none());
        assert!(cell.is_armed());
        assert_eq!(cell.on_gpu_init(true), Some("cpu-1"));
        assert!(!cell.is_armed());
        assert_eq!(cell.take(), None);
    }

    #[cfg(windows)]
    #[test]
    fn standby_cell_reaps_late_cpu_if_gpu_finished_during_cpu_spawn() {
        let cell = StandbyCell::new();
        assert_eq!(cell.on_gpu_init(true), None);
        assert_eq!(cell.arm("cpu-late"), Some("cpu-late"));
        assert!(!cell.is_armed());
        assert_eq!(cell.take(), None);
    }

    #[cfg(windows)]
    #[test]
    fn standby_cell_preserves_cpu_on_gpu_init_failure_before_or_after_spawn() {
        let fail_first = StandbyCell::new();
        assert_eq!(fail_first.on_gpu_init(false), None);
        assert_eq!(fail_first.arm("cpu-after-fail"), None);
        assert!(fail_first.is_armed());
        assert_eq!(fail_first.take(), Some("cpu-after-fail"));

        let arm_first = StandbyCell::new();
        assert_eq!(arm_first.arm("cpu-before-fail"), None);
        assert_eq!(arm_first.on_gpu_init(false), None);
        assert!(arm_first.is_armed());
        assert_eq!(arm_first.take(), Some("cpu-before-fail"));
    }

    #[cfg(windows)]
    #[test]
    fn standby_cell_respawns_on_demand_after_startup_reap() {
        let cell = StandbyCell::new();
        assert!(cell.arm("cpu-startup").is_none());
        assert_eq!(cell.on_gpu_init(true), Some("cpu-startup"));
        assert!(!cell.is_armed());

        let mut spawns = 0usize;
        let (out, reap): (Result<String, String>, Option<&str>) = cell.with_or_init(
            || {
                spawns += 1;
                Ok("cpu-runtime")
            },
            |cpu| Ok(format!("from-{cpu}")),
        );
        assert_eq!(out.unwrap(), "from-cpu-runtime");
        assert_eq!(reap, None);
        assert_eq!(spawns, 1);
        assert!(cell.is_armed());
        assert_eq!(cell.take(), Some("cpu-runtime"));
        assert!(!cell.is_armed());
    }

    #[cfg(windows)]
    #[test]
    fn standby_cell_reaps_without_blocking_when_gpu_finishes_mid_fallback() {
        let cell = StandbyCell::new();
        assert!(cell.arm("cpu-startup").is_none());
        let (out, reap): (Result<String, String>, Option<&str>) = cell.with_or_init(
            || unreachable!("already armed"),
            |cpu| {
                // GPU init finishes while CPU fallback is running unlocked.
                assert_eq!(cell.on_gpu_init(true), None);
                Ok(format!("from-{cpu}"))
            },
        );
        assert_eq!(out.unwrap(), "from-cpu-startup");
        assert_eq!(reap, Some("cpu-startup"));
        assert!(!cell.is_armed());
        assert_eq!(cell.take(), None);
    }

    #[cfg(windows)]
    #[test]
    fn worker_replies_queues_init_ack_before_reaping_standby() {
        let mut framed = Vec::new();
        write_status_reply(&mut framed, Ok("")).unwrap();
        write_status_reply(&mut framed, Ok("first gpu words")).unwrap();

        let standby = std::sync::Arc::new(StandbyCell::new());
        assert!(standby.arm("cpu-startup").is_none());
        let (reaped_tx, reaped_rx) = std::sync::mpsc::channel();
        let standby_cb = std::sync::Arc::clone(&standby);
        let mut replies = WorkerReplies::start_reader_with_init(
            Cursor::new(framed),
            Some(Box::new(move |ok| {
                let reaped = standby_cb.on_gpu_init(ok);
                let _ = reaped_tx.send(reaped);
            })),
        )
        .unwrap();
        replies.pending = PendingReply::Init;

        assert_eq!(reaped_rx.recv_timeout(Duration::from_secs(2)).unwrap(), Some("cpu-startup"));
        assert!(!standby.is_armed());
        let mut wire = Vec::new();
        // Because `tx.send(init_ack)` ran before `on_init`, `poll(ZERO)` drains the init ack
        // immediately and never invokes the CPU fallback closure.
        let reply = replies
            .exchange(&mut wire, &[0.1], "", "en", Some(Duration::from_secs(1)), || {
                panic!("CPU fallback must not run after init ack was queued")
            })
            .unwrap();
        assert_eq!(reply, Ok("first gpu words".into()));
        assert_eq!(replies.pending, PendingReply::None);
    }

    #[cfg(windows)]
    #[test]
    fn warm_gpu_never_reloads_the_cpu_for_a_slow_preview() {
        let mut warmup = GpuWarmup::default();
        for _ in 0..4 { warmup.observe(false, SAMPLE_RATE); }
        assert!(warmup.active());
        warmup.observe(true, 3 * SAMPLE_RATE);
        for _ in 0..3 { warmup.observe(false, 3 * SAMPLE_RATE); }
        assert!(warmup.active());
        warmup.observe(false, 3 * SAMPLE_RATE);
        assert!(!warmup.active());
        warmup.observe(true, SAMPLE_RATE);
        assert!(!warmup.active());

        let mut short = GpuWarmup::default();
        for _ in 0..12 { short.observe(false, SAMPLE_RATE); }
        assert!(!short.active());
    }

    #[cfg(windows)]
    #[test]
    fn a_new_final_chunk_can_stall_even_after_gpu_warmup() {
        let mut gpu = GpuWarmup::default();
        for _ in 0..12 { gpu.observe(false, 16_000); }
        assert!(!gpu.active());
        assert_eq!(gpu.budget(true, false, 42_804), None);
        assert_eq!(gpu.budget(false, true, 42_804), None);
        assert_eq!(gpu.budget(true, true, 42_804), Some(Duration::from_millis(120)));
    }

    #[cfg(windows)]
    #[test]
    fn cold_gpu_never_queues_audio_or_reuses_a_late_transcript() {
        let (tx, rx) = std::sync::mpsc::sync_channel(2);
        let mut replies = WorkerReplies { rx, pending: PendingReply::None };
        let mut wire = Vec::new();
        let budget = Some(Duration::ZERO);
        let cpu = || Ok("early words".to_owned());
        for sample in [0.1, 0.2] {
            assert_eq!(replies.exchange(&mut wire, &[sample], "", "en", budget, cpu).unwrap(), cpu());
        }
        tx.send(Ok(Ok("late words".to_owned()))).unwrap();
        tx.send(Ok(Ok("new words".to_owned()))).unwrap();
        assert_eq!(replies.exchange(&mut wire, &[0.3], "", "en", budget, cpu).unwrap(), Ok("new words".into()));
        let mut sent = Cursor::new(wire);
        assert_eq!(read_run_req(&mut sent).unwrap().unwrap().samples, [0.1]);
        assert_eq!(read_run_req(&mut sent).unwrap().unwrap().samples, [0.3]);
        assert_eq!(sent.position(), sent.get_ref().len() as u64);
        assert_eq!(replies.exchange(&mut Vec::new(), &[0.4], "", "en", budget, cpu).unwrap(), cpu());
        drop(tx);
        let failure = replies.exchange(&mut Vec::new(), &[0.5], "", "en", budget, cpu).unwrap_err();
        assert_eq!(failure.kind(), io::ErrorKind::BrokenPipe);
    }

    #[cfg(windows)]
    #[test]
    fn cpu_failure_keeps_the_current_gpu_reply_without_resending() {
        for pending in [PendingReply::None, PendingReply::Chunk] {
            let (tx, rx) = std::sync::mpsc::sync_channel(2);
            let mut replies = WorkerReplies { rx, pending };
            let mut wire = Vec::new();
            let reply = replies.exchange(&mut wire, &[0.1], "", "en", Some(Duration::ZERO), || {
                if pending != PendingReply::None { tx.send(Ok(Ok("previous".into()))).unwrap(); }
                tx.send(Ok(Ok("current".into()))).unwrap();
                Err("CPU unavailable".into())
            });
            assert_eq!(reply.unwrap(), Ok("current".into()));
            let mut sent = Cursor::new(wire);
            assert_eq!(read_run_req(&mut sent).unwrap().unwrap().samples, [0.1]);
            assert_eq!(sent.position(), sent.get_ref().len() as u64);
        }
    }

    #[cfg(windows)]
    #[test]
    fn blank_cpu_reply_cannot_replace_the_final_words() {
        for pending in [PendingReply::None, PendingReply::Chunk] {
            let (tx, rx) = std::sync::mpsc::sync_channel(2);
            let mut replies = WorkerReplies { rx, pending };
            let mut wire = Vec::new();
            let reply = replies.exchange(&mut wire, &[0.2], "", "en", Some(Duration::ZERO), || {
                if pending != PendingReply::None { tx.send(Ok(Ok("obsolete words".into()))).unwrap(); }
                tx.send(Ok(Ok("do not send".into()))).unwrap();
                Ok("  ".into())
            });
            assert_eq!(reply.unwrap(), Ok("do not send".into()));
            assert_eq!(replies.pending, PendingReply::None);
            let mut sent = Cursor::new(wire);
            assert_eq!(read_run_req(&mut sent).unwrap().unwrap().samples, [0.2]);
            assert_eq!(sent.position(), sent.get_ref().len() as u64);
        }
    }

    #[cfg(windows)]
    #[test]
    fn late_gpu_setup_failure_does_not_send_audio_to_an_unready_worker() {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let mut replies = WorkerReplies { rx, pending: PendingReply::Init };
        let mut wire = Vec::new();
        tx.send(Ok(Err("GPU unavailable".into()))).unwrap();
        let result = replies.exchange(&mut wire, &[0.1], "", "en", Some(Duration::ZERO), || unreachable!());
        assert_eq!(result.unwrap(), Err("GPU unavailable".into()));
        assert!(wire.is_empty());
        assert_eq!(replies.pending, PendingReply::None);

        // Non-fatal error from an obsolete timed-out chunk is discarded so the current chunk still runs.
        let (tx2, rx2) = std::sync::mpsc::sync_channel(2);
        let mut replies2 = WorkerReplies { rx: rx2, pending: PendingReply::Chunk };
        let mut wire2 = Vec::new();
        tx2.send(Ok(Err("speech recognition failed: invalid argument (status 1)".into()))).unwrap();
        tx2.send(Ok(Ok("fresh transcript".into()))).unwrap();
        let result2 = replies2.exchange(&mut wire2, &[0.25], "", "en", Some(Duration::from_secs(1)), || unreachable!());
        assert_eq!(result2.unwrap(), Ok("fresh transcript".into()));
        assert!(!wire2.is_empty());
        assert_eq!(replies2.pending, PendingReply::None);
    }

    #[cfg(windows)]
    #[test]
    fn gpu_deadline_only_exits_a_stalled_worker() {
        const CHILD: &str = "DRAFTR_TEST_STALLED_CHILD";
        if std::env::var_os(CHILD).is_some() {
            let _guard = gpu_deadline(Duration::from_millis(30));
            std::thread::sleep(Duration::from_secs(2));
            return;
        }
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "speech::tests::gpu_deadline_only_exits_a_stalled_worker"])
            .env(CHILD, "1")
            .status().unwrap();
        assert_eq!(status.code(), Some(124));
    }

    #[cfg(windows)]
    #[test]
    fn automatic_speech_uses_gpu_unless_overridden_and_pins_cpu_recovery() {
        assert!(prefer_gpu(None));
        assert!(prefer_gpu(Some("1".as_ref())));
        for value in ["0", "", "unknown"] {
            assert!(!prefer_gpu(Some(value.as_ref())));
        }
        let mut attempts = Vec::new();
        let result = load_speech_worker(prefer_gpu(None), |gpu| {
            attempts.push(gpu);
            Err::<(), _>(if gpu { "GPU unavailable" } else { "CPU unavailable" }.to_owned())
        });
        assert_eq!(attempts, [true, false]);
        assert_eq!(result.unwrap_err(), "CPU unavailable");
    }

    #[cfg(windows)]
    #[test]
    fn speech_worker_falls_back_only_after_a_gpu_failure() {
        for (gpu, fail, expected) in [
            (false, false, vec![false]), (true, false, vec![true]), (true, true, vec![true, false]),
        ] {
            let mut attempts = Vec::new();
            let active = load_speech_worker(gpu, |use_gpu| {
                attempts.push(use_gpu);
                if use_gpu && fail { Err("GPU unavailable".into()) } else { Ok(use_gpu) }
            }).unwrap();
            assert_eq!(attempts, expected);
            assert_eq!(active, gpu && !fail);
        }
    }

    #[cfg(windows)]
    #[test]
    fn hybrid_thread_budget_requires_a_measured_topology() {
        let mixed = [2, 1, 2, 1, 2, 2, 1, 1, 2, 2];
        assert_eq!(hybrid_threads(8, 16, &mixed), 6);
        for manual in [1, 4, 5, 6, 7, 9, 12] {
            assert_eq!(hybrid_threads(manual, 16, &mixed), manual);
        }
        assert_eq!(hybrid_threads(8, 8, &mixed), 8);
        assert_eq!(hybrid_threads(8, 16, &[]), 8);
        assert_eq!(hybrid_threads(8, 16, &[1; 10]), 8);
        assert_eq!(hybrid_threads(8, 16, &[1, 1, 1, 1, 1, 1, 1, 1, 2, 2]), 8);
        assert_eq!(hybrid_threads(8, 16, &[1, 1, 2, 2, 3, 3, 3, 3, 3, 3]), 8);
    }

    #[cfg(windows)]
    #[test]
    fn topology_parser_rejects_truncated_or_malformed_windows_records() {
        let mut record = [0u8; 48];
        record[4..8].copy_from_slice(&48u32.to_ne_bytes());
        record[9] = 1;
        assert_eq!(physical_core_classes(&record), Some(vec![1]));
        for end in 1..record.len() {
            assert_eq!(physical_core_classes(&record[..end]), None);
        }
        let mut two = record.repeat(2);
        two[48 + 9] = 0;
        assert_eq!(physical_core_classes(&two), Some(vec![1, 0]));
        two[48 + 4] = 0;
        assert_eq!(physical_core_classes(&two), None);
        record[0] = 1;
        assert_eq!(physical_core_classes(&record), None);
    }

    #[test]
    fn worker_init_and_status_framing_round_trip() {
        let mut buf = Vec::new();
        let dir = Path::new(r"C:\Draftr\runtime");
        let model = Path::new(r"C:\Draftr\models\parakeet.gguf");
        write_init_req(&mut buf, dir, model, 8).unwrap();
        let (got_dir, got_model, got_threads) = read_init_req(&mut Cursor::new(&buf)).unwrap();
        assert_eq!(got_dir, dir);
        assert_eq!(got_model, model);
        assert_eq!(got_threads, 8);

        let mut replies = Vec::new();
        write_status_reply(&mut replies, Ok("")).unwrap();
        write_status_reply(&mut replies, Ok("Hello world")).unwrap();
        write_status_reply(&mut replies, Err("model missing")).unwrap();
        let mut cur = Cursor::new(&replies);
        assert_eq!(read_status_reply(&mut cur).unwrap(), Ok(String::new()));
        assert_eq!(read_status_reply(&mut cur).unwrap(), Ok("Hello world".into()));
        assert_eq!(read_status_reply(&mut cur).unwrap(), Err("model missing".into()));
    }

    #[test]
    fn try_auto_macos_orders_fallbacks_by_explicit_whisper_preference() {
        let order = std::cell::RefCell::new(Vec::new());
        let res = try_auto_macos(
            false,
            || {
                order.borrow_mut().push("whisper");
                Ok("whisper")
            },
            || {
                order.borrow_mut().push("apple");
                Err("apple missing".into())
            },
            || {
                order.borrow_mut().push("qwen");
                Ok("qwen")
            },
        );
        assert_eq!(res.unwrap(), "whisper");
        assert_eq!(*order.borrow(), vec!["apple", "whisper"]);

        let order2 = std::cell::RefCell::new(Vec::new());
        let res2 = try_auto_macos(
            true,
            || {
                order2.borrow_mut().push("whisper");
                Err("whisper missing".into())
            },
            || {
                order2.borrow_mut().push("apple");
                Err("apple missing".into())
            },
            || {
                order2.borrow_mut().push("qwen");
                Ok("qwen")
            },
        );
        assert_eq!(res2.unwrap(), "qwen");
        assert_eq!(*order2.borrow(), vec!["whisper", "apple", "qwen"]);
    }

    #[test]
    fn worker_run_framing_sanitizes_non_finite_and_handles_shutdown() {
        let mut stream = Vec::new();
        write_run_req(&mut stream, &[0.25, f32::NAN, f32::INFINITY, -0.5], "", "en").unwrap();
        write_shutdown_req(&mut stream).unwrap();

        let mut cur = Cursor::new(&stream);
        let got = read_run_req(&mut cur).unwrap().expect("expected audio chunk");
        assert_eq!(got.samples, vec![0.25, 0.0, 0.0, -0.5]);
        assert_eq!(read_run_req(&mut cur).unwrap(), None);
        assert_eq!(read_run_req(&mut Cursor::new(Vec::<u8>::new())).unwrap(), None);
    }

    #[test]
    fn worker_checks_received_samples_even_when_sender_skips_cleanup() {
        let mut wire = 4_u32.to_le_bytes().to_vec();
        for v in [f32::NEG_INFINITY, -0.0, f32::NAN, -0.75] {
            wire.extend_from_slice(&v.to_le_bytes());
        }
        write_str_frame(&mut wire, "").unwrap();
        write_str_frame(&mut wire, "").unwrap();
        let req = read_run_req(&mut Cursor::new(&wire)).unwrap().unwrap();
        assert_eq!(req.samples, [0.0, -0.0, 0.0, -0.75]);
        assert!(req.samples[1].is_sign_negative());
        wire.pop();
        assert_eq!(read_run_req(&mut Cursor::new(wire)).unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
    }

    #[test]
    fn worker_framing_rejects_oversized_frames() {
        let too_long = (MAX_FRAME_STR_BYTES as u32 + 1).to_le_bytes();
        let err = read_str_frame(&mut Cursor::new(too_long)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);

        let too_many = (MAX_CHUNK_SAMPLES as u32 + 1).to_le_bytes();
        let err = read_run_req(&mut Cursor::new(too_many)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    }

    #[cfg(windows)]
    #[test]
    fn job_guard_creates_kill_on_close_job() {
        assert!(JobGuard::create().is_some());
    }

    #[test]
    fn pipe_whisper_framing_round_trips_and_handles_idle_unload() {
        let mut wire = Vec::new();
        write_pipe_whisper_req(&mut wire, "Draftr, Parakeet", &[0.125, f32::NAN, -0.25]).unwrap();
        write_pipe_whisper_shutdown(&mut wire).unwrap();

        let mut cur = Cursor::new(&wire);
        let (vocab, samples) = read_pipe_whisper_req(&mut cur)
            .unwrap()
            .expect("expected request frame");
        assert_eq!(vocab, "Draftr, Parakeet");
        assert_eq!(samples, vec![0.125, 0.0, -0.25]);
        assert_eq!(read_pipe_whisper_req(&mut cur).unwrap(), None);

        let mut replies = Vec::new();
        write_pipe_whisper_reply(&mut replies, Ok("Hello macOS")).unwrap();
        write_pipe_whisper_reply(&mut replies, Err("metal error")).unwrap();
        let mut rcur = Cursor::new(&replies);
        assert_eq!(read_pipe_whisper_reply(&mut rcur).unwrap(), Ok("Hello macOS".into()));
        assert_eq!(read_pipe_whisper_reply(&mut rcur).unwrap(), Err("metal error".into()));

        assert!(!should_pipe_idle_unload(
            1,
            std::time::Duration::from_secs(300),
            PIPE_IDLE_UNLOAD_TIMEOUT,
        ));
        assert!(!should_pipe_idle_unload(
            0,
            std::time::Duration::from_secs(179),
            PIPE_IDLE_UNLOAD_TIMEOUT,
        ));
        assert!(should_pipe_idle_unload(
            0,
            std::time::Duration::from_secs(180),
            PIPE_IDLE_UNLOAD_TIMEOUT,
        ));
    }

    #[test]
    fn whisper_cli_args_default_en_greedy_and_dynamic_ac() {
        let turbo = Path::new(r"C:\models\ggml-large-v3-turbo-q5_0.bin");
        let en_model = Path::new(r"C:\models\ggml-small.en-q5_1.bin");
        let wav = Path::new(r"C:\temp\clip.wav");

        assert_eq!(compute_whisper_cli_audio_ctx(SAMPLE_RATE), Some(256));
        assert_eq!(compute_whisper_cli_audio_ctx(4 * SAMPLE_RATE), Some(320));
        assert_eq!(compute_whisper_cli_audio_ctx(15 * SAMPLE_RATE), Some(896));
        assert_eq!(compute_whisper_cli_audio_ctx(25 * SAMPLE_RATE), Some(1408));
        assert_eq!(compute_whisper_cli_audio_ctx(30 * SAMPLE_RATE), None);

        let args_4s = build_whisper_cli_args(turbo, wav, 8, "en", 4 * SAMPLE_RATE, "Draftr, Rust");
        assert!(args_4s.windows(2).any(|w| w == ["-l", "en"]));
        assert!(args_4s.windows(2).any(|w| w == ["-bo", "1"]));
        assert!(args_4s.windows(2).any(|w| w == ["-bs", "1"]));
        assert!(args_4s.contains(&"-nf".to_string()));
        assert!(args_4s.contains(&"-ng".to_string()));
        assert!(args_4s.windows(2).any(|w| w == ["-ac", "320"]));
        assert!(args_4s.windows(2).any(|w| w == ["--prompt", "Draftr, Rust"]));

        // .en models must always override "auto" to "en".
        let args_en = build_whisper_cli_args(en_model, wav, 8, "auto", 30 * SAMPLE_RATE, "");
        assert!(args_en.windows(2).any(|w| w == ["-l", "en"]));
        assert!(!args_en.contains(&"-ac".to_string()));
    }

    #[test]
    fn whisper_server_args_fixed_ac_512_and_no_gpu() {
        let turbo = Path::new(r"C:\models\ggml-large-v3-turbo-q5_0.bin");
        let args = build_whisper_server_args(turbo, 54321, 8, "en");
        assert!(args.windows(2).any(|w| w == ["--host", "127.0.0.1"]));
        assert!(args.windows(2).any(|w| w == ["--port", "54321"]));
        assert!(args.windows(2).any(|w| w == ["-l", "en"]));
        assert!(args.windows(2).any(|w| w == ["-bo", "1"]));
        assert!(args.windows(2).any(|w| w == ["-bs", "1"]));
        assert!(args.contains(&"-nf".to_string()));
        assert!(args.contains(&"-nt".to_string()));
        if cfg!(target_os = "macos") {
            assert!(!args.contains(&"-ng".to_string()));
        } else {
            assert!(args.contains(&"-ng".to_string()));
        }
        assert!(args.windows(2).any(|w| w == ["-ac", "512"]));
    }

    #[test]
    fn multipart_inference_body_omits_audio_ctx_and_encodes_wav() {
        let wav = write_wav_bytes(&[0.0, 0.5, f32::NAN, -0.5]);
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(wav.len(), 44 + 8);

        let body = build_multipart_inference_body("BOUNDARY123", &wav, "en", "Draftr, Rust");
        let text = String::from_utf8_lossy(&body);
        assert!(text.contains("--BOUNDARY123\r\n"));
        assert!(text.contains("name=\"file\"; filename=\"audio.wav\""));
        assert!(text.contains("name=\"response_format\"\r\n\r\njson"));
        assert!(text.contains("name=\"language\"\r\n\r\nen"));
        assert!(text.contains("name=\"prompt\"\r\n\r\nDraftr, Rust"));
        assert!(
            !text.contains("audio_ctx"),
            "per-request audio_ctx corrupts reused whisper-server contexts"
        );
        assert!(text.ends_with("--BOUNDARY123--\r\n"));
    }

    #[test]
    fn steady_noise_is_not_lost_speech_but_a_phrase_inside_it_is() {
        let sr = SAMPLE_RATE;
        for level in [0.008, 0.02, 0.1] {
            assert_eq!(Gap::in_blank(&test_fan(level, 12 * sr), 0.004), Gap::Noise, "fan at {level}");
        }
        // Padding and a plain hum change nothing.
        let mut padded = test_fan(0.008, sr * 3 / 2);
        padded.resize(4 * sr, 0.0);
        assert_eq!(Gap::in_blank(&padded, 0.004), Gap::Noise);
        let hum: Vec<f32> = (0..6 * sr).map(|i| 0.02 * (i as f32 * 60.0 * std::f32::consts::TAU / sr as f32).sin()).collect();
        assert_eq!(Gap::in_blank(&hum, 0.004), Gap::Noise);
        // Speech without a pause counts in full, also while the fan runs.
        let phrase = test_syllables(0.05, 2 * sr);
        assert_eq!(speech_samples(&phrase, 0.004), phrase.len());
        let mut fan = test_fan(0.008, 12 * sr);
        for (i, v) in phrase.iter().enumerate() {
            fan[5 * sr + i] += v;
        }
        assert_eq!(Gap::in_blank(&fan, 0.004), Gap::Speech);
        assert_eq!(Gap::in_blank(&phrase[..sr / 2], 0.004), Gap::None);
        assert_eq!(Gap::in_blank(&[], 0.004), Gap::None);
    }

    #[test]
    fn blank_long_chunk_is_retried_in_two_parts_and_never_lost_silently() {
        let sr = SAMPLE_RATE;
        let first = test_syllables(0.05, 18 * sr);
        let second = test_syllables(0.06, 10 * sr);
        let chunks = [&first[..], &second[..]];
        // The first chunk comes back blank as a whole, but not in parts.
        let (text, missed) = transcribe_chunks(&chunks, 0.004, || false, |c| Ok(match c {
            c if c[0] > 0.055 => "second".into(),
            c if c.len() == 18 * sr => String::new(),
            c => { assert!(c.len() >= 6 * sr); "part".into() }
        })).unwrap();
        assert_eq!(text, "part part second");
        assert_eq!(missed, Gap::None);
        // Still blank after one retry: keep the rest and report the gap.
        let mut calls = 0;
        let (text, missed) = transcribe_chunks(&chunks, 0.004, || false, |c| {
            calls += 1;
            Ok(if c[0] > 0.055 { "second".into() } else { String::new() })
        }).unwrap();
        assert_eq!((text.as_str(), missed, calls), ("second", Gap::Speech, 4));
        // A failed retry keeps the words before it, unless there are none or the user cancelled.
        for (heard, canceled) in [(true, false), (false, false), (true, true)] {
            let stop = std::cell::Cell::new(false);
            let result = transcribe_chunks(&[&second, &first], 0.004, || stop.get(), |c| match c {
                c if c[0] > 0.055 => Ok(if heard { "second".into() } else { String::new() }),
                c if c.len() == 18 * sr => Ok(String::new()),
                _ => { stop.set(canceled); Err("status 7".into()) }
            });
            let expected = if heard && !canceled { Ok(("second".into(), Gap::Speech)) } else { Err("status 7".into()) };
            assert_eq!(result, expected);
        }
        // One recovered half must not hide the other.
        let mut ramp = test_syllables(0.05, 18 * sr);
        ramp[7 * sr..].copy_from_slice(&test_syllables(0.07, 11 * sr));
        let (text, missed) = transcribe_chunks(&[&ramp, &second], 0.004, || false,
            |c| Ok(match c {
                c if c.len() == 18 * sr || c[..sr].iter().any(|v| *v > 0.065) => String::new(),
                c if c[0] > 0.055 => "second".into(),
                _ => "first".into(),
            })).unwrap();
        assert_eq!((text.as_str(), missed), ("first second", Gap::Speech));
        // Quiet mode uses a lower threshold, so soft speech is retried there.
        let soft = test_syllables(0.002, 18 * sr);
        for (threshold, expected) in [(0.0012, Gap::Speech), (0.004, Gap::None)] {
            let (_, missed) = transcribe_chunks(&[&soft, &second], threshold, || false,
                |c| Ok(if c[0] > 0.055 { "second".into() } else { String::new() })).unwrap();
            assert_eq!(missed, expected);
        }
        // Room noise or a click is not lost speech and costs no extra request.
        let mut quiet = vec![0.002; 18 * sr];
        quiet[sr..sr + 1600].fill(0.1);
        let mut calls = 0;
        let (text, missed) = transcribe_chunks(&[&quiet, &second], 0.004, || false, |c| {
            calls += 1;
            Ok(if c[0] > 0.055 { "second".into() } else { String::new() })
        }).unwrap();
        assert_eq!((text.as_str(), missed, calls), ("second", Gap::None, 2));
        // A fan can be louder than soft speech. The model listens again, but no words were lost.
        for level in [0.008, 0.02, 0.1] {
            let fan = test_fan(level, 18 * sr);
            let mut calls = 0;
            let (text, missed) = transcribe_chunks(&[&fan, &second], 0.004, || false, |c| {
                calls += 1;
                Ok(if c.len() == 10 * sr { "second".into() } else { String::new() })
            }).unwrap();
            assert_eq!((text.as_str(), missed, calls), ("second", Gap::Noise, 4), "fan at {level}");
        }
        assert!(transcribe_chunks(&chunks, 0.004, || true, |_| Ok("x".into())).is_err());
    }

    #[test]
    fn long_piece_models_never_get_a_tiny_last_chunk() {
        let sr = SAMPLE_RATE;
        for tenths in (10..900).step_by(7) {
            let audio = vec![0.05; tenths * sr / 10];
            let chunks = split_long_chunks(&audio);
            assert_eq!(chunks.iter().map(|c| c.len()).sum::<usize>(), audio.len());
            assert!(chunks.iter().all(|c| c.len() <= 20 * sr));
            if chunks.len() > 1 {
                assert!(chunks.iter().all(|c| c.len() >= 4 * sr), "{tenths}");
            }
        }
        let profile = |name: &str| dll_model_profile(Path::new(name));
        assert!(profile("cohere-transcribe-2.0-nano-Q8_0.gguf").long_pieces);
        assert!(!profile("parakeet-unified-en-0.6b-Q8_0.gguf").long_pieces);
    }

    #[test]
    fn split_chunks_max_caps_whisper_chunks_at_8_5s() {
        let audio = vec![0.05f32; 22 * SAMPLE_RATE];
        let chunks = split_chunks_max(
            &audio,
            WHISPER_SERVER_MAX_CHUNK_SAMPLES,
            WHISPER_SERVER_SEARCH_MIN_SAMPLES,
        );
        assert!(chunks.len() >= 3);
        let total: usize = chunks.iter().map(|c| c.len()).sum();
        assert_eq!(total, audio.len());
        for c in chunks {
            assert!(c.len() <= WHISPER_SERVER_MAX_CHUNK_SAMPLES);
        }
    }

    #[test]
    fn split_whisper_server_chunks_uses_headroom_to_avoid_mid_word_cut_near_8_5s() {
        // 15.0 s active speech with an 80 ms stop-consonant dip at 8.12..8.20 s ("wor[k]flows")
        // and a genuine 240 ms sentence silence at 8.56..8.80 s.
        let mut audio = vec![0.20f32; 15 * SAMPLE_RATE];
        let dip_lo = 8 * SAMPLE_RATE + (12 * SAMPLE_RATE) / 100;
        let dip_hi = 8 * SAMPLE_RATE + (20 * SAMPLE_RATE) / 100;
        audio[dip_lo..dip_hi].fill(0.004);
        let pause_lo = 8 * SAMPLE_RATE + (56 * SAMPLE_RATE) / 100;
        let pause_hi = 8 * SAMPLE_RATE + (80 * SAMPLE_RATE) / 100;
        audio[pause_lo..pause_hi].fill(0.0);

        let chunks = split_whisper_server_chunks(&audio);
        assert_eq!(chunks.len(), 2, "expected 2 sentence-aligned chunks, got {}", chunks.len());
        let cut = chunks[0].len();
        assert_eq!(cut, 137_840, "Rust/Python parity cut offset for 8.56..8.80 s pause");
        assert!(
            !(dip_lo..=dip_hi).contains(&cut),
            "must not cut inside 80 ms stop-consonant dip [{dip_lo}, {dip_hi}], got {cut}"
        );
        assert!(
            (pause_lo..=pause_hi).contains(&cut),
            "expected cut inside 8.56..8.80 s sentence silence [{pause_lo}, {pause_hi}], got {cut}"
        );
        let mut rejoined = Vec::with_capacity(audio.len());
        for c in &chunks {
            assert!(c.len() <= WHISPER_SERVER_HEADROOM_MAX_SAMPLES);
            rejoined.extend_from_slice(c);
        }
        assert_eq!(rejoined, audio);

        // 8.97 s clip with active speech through 8.76 s and only a 60 ms consonant dip at 8.42 s
        // ("pre[p]are" in 03_messy_speech): must stay 1 single chunk inside 9.6 s headroom.
        let mut messy = vec![0.20f32; 143_520];
        let p_dip_lo = 8 * SAMPLE_RATE + (42 * SAMPLE_RATE) / 100;
        let p_dip_hi = p_dip_lo + (6 * SAMPLE_RATE) / 100;
        messy[p_dip_lo..p_dip_hi].fill(0.004);
        messy[8 * SAMPLE_RATE + (76 * SAMPLE_RATE) / 100..].fill(0.0);

        let messy_chunks = split_whisper_server_chunks(&messy);
        assert_eq!(
            messy_chunks.len(),
            1,
            "8.97 s clip with no pause in [6.0..8.5 s] should stay 1 chunk, got {}",
            messy_chunks.len()
        );
        assert_eq!(messy_chunks[0].len(), messy.len());
    }

    #[test]
    fn split_whisper_server_chunks_prefers_earlier_sentence_pause_over_short_orphan_opener() {
        // Case A: two pauses inside [6.0..8.5 s] separated by 0.42 s (< 1.20 s, e.g. ". Worse, ...").
        let mut orphan = vec![0.20f32; 16 * SAMPLE_RATE];
        let p1_lo = 7 * SAMPLE_RATE + (40 * SAMPLE_RATE) / 100;
        let p1_hi = 7 * SAMPLE_RATE + (66 * SAMPLE_RATE) / 100;
        let p2_lo = 8 * SAMPLE_RATE + (8 * SAMPLE_RATE) / 100;
        let p2_hi = 8 * SAMPLE_RATE + (28 * SAMPLE_RATE) / 100;
        orphan[p1_lo..p1_hi].fill(0.0);
        orphan[p2_lo..p2_hi].fill(0.0);
        let chunks_a = split_whisper_server_chunks(&orphan);
        let cut_a = chunks_a[0].len();
        assert_eq!(cut_a, 119_200, "Rust/Python parity cut offset for earlier sentence pause");
        assert!(
            (p1_lo..=p1_hi).contains(&cut_a),
            "expected earlier sentence pause [{p1_lo}, {p1_hi}], got {cut_a} (second pause [{p2_lo}, {p2_hi}])"
        );

        // Case B: continuous speech across [4.84..12.0 s], with a 240 ms clause pause at 4.60..4.84 s.
        let mut lookback = vec![0.20f32; 16 * SAMPLE_RATE];
        let lb_lo = 4 * SAMPLE_RATE + (60 * SAMPLE_RATE) / 100;
        let lb_hi = 4 * SAMPLE_RATE + (84 * SAMPLE_RATE) / 100;
        lookback[lb_lo..lb_hi].fill(0.0);
        let chunks_b = split_whisper_server_chunks(&lookback);
        let cut_b = chunks_b[0].len();
        assert_eq!(cut_b, 74_400, "Rust/Python parity cut offset for lookback clause pause");
        assert!(
            (lb_lo..=lb_hi).contains(&cut_b),
            "expected lookback clause pause [{lb_lo}, {lb_hi}], got {cut_b}"
        );

        // Case B2 (6.00 s seam): a 240 ms room-floor pause (0.003 < 0.007) straddling 6.00 s
        // (5.91..6.15 s) must be caught by Step B2 instead of falling through the Step A / Step B2
        // boundary into Step B3 and slicing a brief 80 ms stop-consonant dip (0.0) at 7.50..7.58 s.
        let mut seam = vec![0.20f32; 16 * SAMPLE_RATE];
        let seam_lo = 5 * SAMPLE_RATE + (91 * SAMPLE_RATE) / 100; // 94_560
        let seam_hi = 6 * SAMPLE_RATE + (15 * SAMPLE_RATE) / 100; // 98_400
        seam[seam_lo..seam_hi].fill(0.003);
        let seam_dip_lo = 7 * SAMPLE_RATE + (50 * SAMPLE_RATE) / 100;
        let seam_dip_hi = seam_dip_lo + (8 * SAMPLE_RATE) / 100;
        seam[seam_dip_lo..seam_dip_hi].fill(0.0);
        let chunks_seam = split_whisper_server_chunks(&seam);
        let cut_seam = chunks_seam[0].len();
        assert!(
            (seam_lo..=seam_hi).contains(&cut_seam),
            "expected 6.00 s seam pause [{seam_lo}, {seam_hi}], got {cut_seam}"
        );

        // Case A2 (select_pause_span negative branch): two pauses >= 1.20 s apart (6.20..6.40 s and
        // 8.00..8.20 s, 1.60 s gap) must select the later pause to keep chunks full.
        let mut spaced = vec![0.20f32; 16 * SAMPLE_RATE];
        let s1_lo = 6 * SAMPLE_RATE + (20 * SAMPLE_RATE) / 100;
        let s1_hi = 6 * SAMPLE_RATE + (40 * SAMPLE_RATE) / 100;
        let s2_lo = 8 * SAMPLE_RATE;
        let s2_hi = 8 * SAMPLE_RATE + (20 * SAMPLE_RATE) / 100;
        spaced[s1_lo..s1_hi].fill(0.0);
        spaced[s2_lo..s2_hi].fill(0.0);
        let chunks_spaced = split_whisper_server_chunks(&spaced);
        let cut_spaced = chunks_spaced[0].len();
        assert!(
            (s2_lo..=s2_hi).contains(&cut_spaced),
            "expected later spaced pause [{s2_lo}, {s2_hi}], got {cut_spaced}"
        );

        // Case H (headroom boundary): exact 9.6 s (153_600) stays 1 chunk; 9.6 s + 1 (153_601) splits.
        let exact_headroom = vec![0.20f32; WHISPER_SERVER_HEADROOM_MAX_SAMPLES];
        assert_eq!(split_whisper_server_chunks(&exact_headroom).len(), 1);
        let over_headroom = vec![0.20f32; WHISPER_SERVER_HEADROOM_MAX_SAMPLES + 1];
        let over_chunks = split_whisper_server_chunks(&over_headroom);
        assert_eq!(over_chunks.len(), 2);
        for c in &over_chunks {
            assert!(c.len() <= WHISPER_SERVER_HEADROOM_MAX_SAMPLES);
        }

        // Case C: unbroken nonstop speech across 0..22 s with a 50 ms valley at 7.20..7.25 s.
        let mut nonstop = vec![0.20f32; 22 * SAMPLE_RATE];
        let v_lo = 7 * SAMPLE_RATE + (20 * SAMPLE_RATE) / 100;
        let v_hi = 7 * SAMPLE_RATE + (25 * SAMPLE_RATE) / 100;
        nonstop[v_lo..v_hi].fill(0.03);
        let chunks_c = split_whisper_server_chunks(&nonstop);
        let cut_c = chunks_c[0].len();
        assert!(
            (v_lo..=v_hi).contains(&cut_c),
            "expected 50 ms valley cut inside [{v_lo}, {v_hi}], got {cut_c}"
        );
        for (idx, c) in chunks_c.iter().enumerate() {
            assert!(c.len() <= WHISPER_SERVER_HEADROOM_MAX_SAMPLES);
            if idx + 1 < chunks_c.len() {
                assert!(c.len() <= WHISPER_SERVER_MAX_CHUNK_SAMPLES);
            }
        }
        assert_eq!(chunks_c.iter().map(|c| c.len()).sum::<usize>(), nonstop.len());

        // Case D: empty, pure silence (22 s), constant tone (22 s), and non-finite NaN/Inf samples.
        assert!(split_whisper_server_chunks(&[]).is_empty());
        for flat in [
            vec![0.0f32; 22 * SAMPLE_RATE],
            vec![0.05f32; 22 * SAMPLE_RATE],
            vec![f32::NAN; 22 * SAMPLE_RATE],
            vec![f32::INFINITY; 22 * SAMPLE_RATE],
        ] {
            let chunks = split_whisper_server_chunks(&flat);
            assert!(chunks.len() >= 3);
            assert_eq!(chunks.iter().map(|c| c.len()).sum::<usize>(), flat.len());
            for c in chunks {
                assert!(!c.is_empty());
                assert!(c.len() <= WHISPER_SERVER_MAX_CHUNK_SAMPLES);
            }
        }
    }

    #[test]
    fn transcribe_cancelable_stops_immediately_when_canceled() {
        let mut speech = Speech::Cli {
            exe: PathBuf::from("nonexistent_whisper_cli.exe"),
            model: PathBuf::from("nonexistent.bin"),
            threads: 1,
            language: "en".into(),
        };
        let cancel = std::sync::atomic::AtomicBool::new(true);
        let err = speech
            .transcribe_cancelable(&[0.2f32; 1600], "", Some(&cancel))
            .unwrap_err();
        assert_eq!(err, "Cancelled.");
    }

    #[test]
    fn bounded_whisper_prompt_truncates_at_comma_or_word_boundary() {
        // Under limit: returned intact.
        assert_eq!(bounded_whisper_prompt("Draftr, Rust, Whisper"), "Draftr, Rust, Whisper");

        // Comma-separated terms exceeding 500 chars: must not cut mid-word or leave trailing comma/space.
        let terms: Vec<String> = (0..60).map(|i| format!("TermNumber{i:02}")).collect();
        let vocab = terms.join(", ");
        let bounded = bounded_whisper_prompt(&vocab);
        assert!(bounded.chars().count() <= 500, "len={}", bounded.chars().count());
        assert!(!bounded.ends_with(','), "should trim trailing comma: {bounded:?}");
        assert!(!bounded.ends_with(char::is_whitespace), "should trim trailing whitespace: {bounded:?}");
        // Every included term must be complete (not truncated like "TermNumber3").
        for part in bounded.split(", ") {
            assert!(
                terms.iter().any(|t| t == part),
                "unexpected truncated token {part:?} in {bounded:?}"
            );
        }

        // Word-boundary truncation inside a long multi-word hint straddling 500 chars.
        let prefix = "Alpha";
        let words: Vec<&str> = std::iter::repeat_n("kubernetes", 60).collect();
        let multi_word_vocab = format!("{prefix}, {}", words.join(" "));
        let bounded_words = bounded_whisper_prompt(&multi_word_vocab);
        assert!(bounded_words.chars().count() <= 500);
        assert!(
            bounded_words.ends_with("kubernetes"),
            "expected clean word boundary, got tail: {:?}",
            &bounded_words[bounded_words.len().saturating_sub(24)..]
        );

        // Exact boundary when the 501st char is a separator keeps the 500-char term intact.
        let exact_500 = "x".repeat(500);
        let with_next = format!("{exact_500}, extra");
        assert_eq!(bounded_whisper_prompt(&with_next), exact_500);

        // Single unbroken token > 500 chars (multi-byte Unicode) falls back cleanly to 500 chars.
        let unbroken = "é".repeat(520);
        let fallback = bounded_whisper_prompt(&unbroken);
        assert_eq!(fallback.chars().count(), 500);
        assert_eq!(fallback, "é".repeat(500));
    }

    #[test]
    fn custom_whisper_path_validation_blocks_unc_device_and_non_exe() {
        assert!(!is_safe_custom_whisper_exe(r"\\attacker\share\whisper-cli.exe"));
        assert!(!is_safe_custom_whisper_exe("//attacker/share/whisper-cli.exe"));
        assert!(!is_safe_custom_whisper_exe(r"\\.\pipe\evil.exe"));
        #[cfg(windows)]
        {
            assert!(!is_safe_custom_whisper_exe(r"C:\tools\payload.bat"));
            assert!(!is_safe_custom_whisper_exe(r"C:\tools\payload.cmd"));
        }
        #[cfg(not(windows))]
        assert!(is_safe_custom_whisper_exe("/opt/homebrew/bin/whisper-cli"));
        assert!(is_safe_custom_whisper_exe(r"G:\Apps\Draftr\runtime\whisper-cli.exe"));
        assert!(!is_safe_custom_speech_file(r"\\attacker\share\ggml-small.bin"));
        assert!(!is_safe_custom_speech_file(r"\\?\UNC\attacker\share\model.bin"));
        assert!(is_safe_custom_speech_file(r"G:\Apps\Draftr\models\ggml-small.bin"));
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "live RTX 4060 Vulkan startup standby reaper smoke test"]
    fn vulkan_worker_reaps_cpu_standby_automatically_once_gpu_loads() {
        let exe = std::env::var_os("DRAFTR_LIVE_SMOKE_EXE")
            .map(PathBuf::from)
            .expect("set DRAFTR_LIVE_SMOKE_EXE to packaged Draftr.exe");
        assert!(exe.is_file(), "missing exe: {}", exe.display());
        let local_app_data = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .expect("LOCALAPPDATA must be set");
        let runtime_dir = local_app_data
            .join("Draftr")
            .join("runtimes")
            .join("transcribe-0.4.2-cpu-vulkan");
        assert!(
            runtime_dir.join("transcribe.dll").is_file(),
            "missing runtime at {}",
            runtime_dir.display()
        );
        let user_profile = std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .expect("USERPROFILE must be set");
        let model = user_profile
            .join(".cache")
            .join("huggingface")
            .join("hub")
            .join("models--handy-computer--parakeet-unified-en-0.6b-gguf")
            .join("snapshots")
            .join("7e948f21b7bdbac698d3318db9d350f1096f3b6c")
            .join("parakeet-unified-en-0.6b-Q8_0.gguf");
        assert!(model.is_file(), "missing model at {}", model.display());

        let t0 = Instant::now();
        let mut worker = WorkerEngine::spawn_with_exe(&exe, &runtime_dir, &model, 6, true)
            .expect("spawn GPU WorkerEngine");
        let spawn_ms = t0.elapsed().as_millis();
        let gpu_pid = worker.child.id();
        let initially_armed = worker.standby.is_armed();

        let deadline = Instant::now() + Duration::from_secs(15);
        while worker.standby.is_armed() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        let reaped_ms = t0.elapsed().as_millis();
        assert!(
            !worker.standby.is_armed(),
            "CPU standby stayed armed after {reaped_ms} ms (spawn={spawn_ms} ms)"
        );
        // Allow the detached `speech-standby-reap` thread to finish shutting down the CPU child.
        std::thread::sleep(Duration::from_millis(600));

        let sample = crate::tts::synthesize_sapi_wav_16k("Testing automatic standby cleanup on Vulkan.")
            .expect("SAPI synthesis");
        let run_res = worker.run(&sample, "", "en", true);
        let text = run_res.expect("GPU run after standby reap failed");
        assert!(worker.gpu, "worker must remain on GPU after standby reap");
        assert!(
            !worker.standby.is_armed(),
            "GPU run should not re-arm CPU standby on normal RTX 4060 inference"
        );
        assert!(
            text.to_ascii_lowercase().contains("standby") || text.to_ascii_lowercase().contains("testing"),
            "unexpected GPU transcript: {text:?}"
        );
        eprintln!(
            "vulkan_worker_reaps_cpu_standby: gpu_pid={gpu_pid} spawn={spawn_ms}ms initially_armed={initially_armed} reaped_at={reaped_ms}ms text={text:?}"
        );
        drop(worker);
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "live binary smoke test requires installed whisper-server.exe and ggml-large-v3-turbo-q5_0.bin"]
    fn whisper_server_live_smoke() {
        let s = Settings::default();
        let Some(cli) = crate::models::find_whisper_cli(&s) else {
            return;
        };
        let Some(srv_exe) = crate::models::find_whisper_server_for_cli(&cli) else {
            return;
        };
        let model = crate::storage::data_dir()
            .join("models")
            .join("speech")
            .join("ggml-large-v3-turbo-q5_0.bin");
        if !model.is_file() {
            return;
        }
        let samples_short = crate::tts::synthesize_sapi_wav_16k(
            "Testing a quick four second dictation to verify whisper server speed.",
        )
        .expect("SAPI synthesis");
        let samples_long = crate::tts::synthesize_sapi_wav_16k(
            "This is a longer sentence to confirm that repeated requests through the persistent whisper server stay accurate and fast without dropping words.",
        )
        .expect("SAPI synthesis");

        let t_spawn = Instant::now();
        let mut engine = WhisperServerEngine::spawn(&srv_exe, &model, 8, "en")
            .expect("spawn whisper-server");
        let spawn_secs = t_spawn.elapsed().as_secs_f32();

        let t1 = Instant::now();
        let out1 = engine.transcribe(&samples_short, "Draftr, Rust").expect("transcribe short");
        let d1 = t1.elapsed().as_secs_f32();

        let t2 = Instant::now();
        let out2 = engine.transcribe(&samples_long, "Draftr, Rust").expect("transcribe long");
        let d2 = t2.elapsed().as_secs_f32();

        eprintln!("whisper_server_live_smoke: spawn={spawn_secs:.2}s short={d1:.2}s ({out1:?}) long={d2:.2}s ({out2:?})");
        assert!(out1.to_ascii_lowercase().contains("whisper"), "unexpected short: {out1}");
        assert!(out2.to_ascii_lowercase().contains("accurate"), "unexpected long: {out2}");
        assert!(d1 <= 6.5, "short clip too slow: {d1:.2}s");
    }

    #[test]
    fn v060_ffi_struct_layouts_match_bindgen() {
        use std::mem::{align_of, offset_of, size_of};
        assert_eq!(size_of::<ModelParams>(), 32);
        assert_eq!(align_of::<ModelParams>(), 8);
        assert_eq!(size_of::<SessionParams>(), 24);
        assert_eq!(align_of::<SessionParams>(), 8);
        assert_eq!(size_of::<RunParamsV060>(), 112);
        assert_eq!(align_of::<RunParamsV060>(), 8);
        assert_eq!(offset_of!(RunParamsV060, language), 32);
        assert_eq!(offset_of!(RunParamsV060, vocabulary), 72);
        assert_eq!(offset_of!(RunParamsV060, n_vocabulary), 80);
        assert_eq!(offset_of!(RunParamsV060, prompt), 88);
        assert_eq!(offset_of!(RunParamsV060, prefix), 96);
        assert_eq!(offset_of!(RunParamsV060, transcript_style), 104);
    }

    #[test]
    fn speech_worker_run_frame_roundtrips_samples_vocab_and_language() {
        let mut wire = Vec::new();
        write_run_req(&mut wire, &[0.5, -0.25], "Draftr, kubectl, café", "en").unwrap();
        write_shutdown_req(&mut wire).unwrap();

        let mut cur = Cursor::new(&wire);
        let req = read_run_req(&mut cur).unwrap().expect("expected run request");
        assert_eq!(req.samples, vec![0.5, -0.25]);
        assert_eq!(req.vocab, "Draftr, kubectl, café");
        assert_eq!(req.language, "en");
        assert!(read_run_req(&mut cur).unwrap().is_none());
    }

    #[test]
    fn parse_priority_vocab_cstrings_filters_nuls_and_caps_count() {
        let mut raw = String::from("kubectl, Draftr, kubectl, bad\0word, ");
        for i in 0..80 {
            raw.push_str(&format!("term{i}, "));
        }
        let terms = parse_priority_vocab_cstrings(&raw);
        assert_eq!(terms.len(), 64);
        assert_eq!(terms[0].to_str().unwrap(), "kubectl");
        assert_eq!(terms[1].to_str().unwrap(), "Draftr");
        assert!(terms.iter().all(|t| !t.as_bytes().contains(&0)));
    }

    #[test]
    fn cohere_language_filter_and_repetition_trimmer() {
        assert_eq!(filter_transcribe_language_for_model("parakeet", false, "en"), Some("en"));
        assert_eq!(filter_transcribe_language_for_model("parakeet", false, "es"), None);
        assert_eq!(filter_transcribe_language_for_model("parakeet", true, "en"), Some("en"));
        assert_eq!(filter_transcribe_language_for_model("parakeet", true, "de"), Some("de"));
        assert_eq!(filter_transcribe_language_for_model("parakeet", true, "mt"), Some("mt"));
        assert_eq!(filter_transcribe_language_for_model("parakeet", true, "ja"), None);
        assert_eq!(filter_transcribe_language_for_model("parakeet", true, "auto"), None);
        assert_eq!(filter_transcribe_language_for_model("cohere_v2", false, "ja"), Some("ja"));
        assert_eq!(filter_transcribe_language_for_model("cohere_v2", false, "hi"), None);
        assert_eq!(filter_transcribe_language_for_model("cohere_v2", false, "auto"), None);
        assert_eq!(filter_transcribe_language_for_model("qwen3_asr", false, "hi"), Some("hi"));
        assert_eq!(filter_transcribe_language_for_model("qwen3_asr", false, "auto"), None);

        // Pathological repetition tail collapses cleanly.
        let looped = "We finished the build. thank you thank you thank you thank you thank you thank you";
        assert_eq!(trim_runaway_tail_repetition(looped), "We finished the build. thank you");
        // Normal repeated words stay untouched.
        assert_eq!(trim_runaway_tail_repetition("zero zero one"), "zero zero one");
        assert_eq!(trim_runaway_tail_repetition("very very good"), "very very good");
    }

    #[test]
    fn non_gpu_transcribe_errors_do_not_trigger_gpu_worker_suicide() {
        assert!(is_gpu_backend_error_msg("[gpu-backend] speech recognition failed: OOM (status 7)"));
        assert!(!is_gpu_backend_error_msg("speech recognition failed: unsupported language (status 10)"));
        assert!(!is_gpu_backend_error_msg("speech recognition failed: invalid argument (status 1)"));
    }

    #[test]
    fn dll_model_profile_sets_labels_speculative_and_idle_unload() {
        let p_prof = dll_model_profile(Path::new("models/parakeet-unified-en-0.6b-Q8_0.gguf"));
        assert_eq!(p_prof.label, "Parakeet 0.6B");
        assert!(p_prof.speculative_tail);
        assert!(!p_prof.idle_unload_gpu);
        assert!(!p_prof.requires_v060);

        let u_prof = dll_model_profile(Path::new("models/parakeet-ultra-Q8_0.gguf"));
        assert_eq!(u_prof.label, "Parakeet Ultra 0.6B");
        assert!(!u_prof.speculative_tail);
        assert!(!u_prof.idle_unload_gpu);
        assert!(u_prof.requires_v060);

        let c_prof = dll_model_profile(Path::new("models/cohere-transcribe-2.0-nano-Q8_0.gguf"));
        assert_eq!(c_prof.label, "Cohere Transcribe 2.0 Nano");
        assert!(!c_prof.speculative_tail);
        assert!(!c_prof.idle_unload_gpu);
        assert!(c_prof.requires_v060);

        let q_prof = dll_model_profile(Path::new("models/Qwen3-ASR-1.7B-Q5_K_M.gguf"));
        assert_eq!(q_prof.label, "Qwen3-ASR 1.7B");
        assert!(!q_prof.speculative_tail);
        assert!(q_prof.idle_unload_gpu);
        assert!(q_prof.requires_v060);
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "live dual-ABI v0.6.0 + v0.4.2 Vulkan/CPU speech worker smoke test"]
    fn transcribe_v060_and_v042_dual_abi_live_smoke() {
        let exe = std::env::var_os("DRAFTR_LIVE_SMOKE_EXE")
            .map(PathBuf::from)
            .expect("set DRAFTR_LIVE_SMOKE_EXE to built draftr.exe");
        assert!(exe.is_file(), "missing exe: {}", exe.display());

        let v060_dir = std::env::var_os("DRAFTR_LIVE_SMOKE_V060_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                std::env::current_dir()
                    .unwrap()
                    .join(r"dist\Draftr\runtime\transcribe-0.6.0-cpu-vulkan")
            });
        assert!(
            crate::storage::is_verified_v060_transcribe_dir(&v060_dir),
            "v0.6.0 runtime missing or contract mismatch at {}",
            v060_dir.display()
        );

        let v042_dir = std::env::var_os("DRAFTR_LIVE_SMOKE_V042_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                let local = std::env::var_os("LOCALAPPDATA")
                    .map(PathBuf::from)
                    .unwrap_or_default()
                    .join("Draftr")
                    .join("runtimes")
                    .join("transcribe-0.4.2-cpu-vulkan");
                if local.join("transcribe.dll").is_file() {
                    local
                } else {
                    PathBuf::from(r"G:\Apps\Listen\dist\Draftr\runtime\transcribe-0.4.2-cpu-vulkan")
                }
            });
        assert!(
            v042_dir.join("transcribe.dll").is_file(),
            "v0.4.2 runtime missing at {}",
            v042_dir.display()
        );

        let model = std::env::var_os("DRAFTR_LIVE_SMOKE_MODEL")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                let hf = std::env::var_os("USERPROFILE")
                    .map(PathBuf::from)
                    .unwrap_or_default()
                    .join(".cache")
                    .join("huggingface")
                    .join("hub")
                    .join("models--handy-computer--parakeet-unified-en-0.6b-gguf")
                    .join("snapshots")
                    .join("7e948f21b7bdbac698d3318db9d350f1096f3b6c")
                    .join("parakeet-unified-en-0.6b-Q8_0.gguf");
                if hf.is_file() {
                    hf
                } else {
                    PathBuf::from(r"G:\Apps\Listen\dist\Draftr\models\parakeet-unified-en-0.6b-Q8_0.gguf")
                }
            });
        assert!(model.is_file(), "Parakeet model missing at {}", model.display());

        let clip1 = crate::tts::synthesize_sapi_wav_16k(
            "Testing speech engine version zero point six on Vulkan.",
        )
        .expect("SAPI clip1");
        let clip2 = crate::tts::synthesize_sapi_wav_16k(
            "Testing custom dictionary vocabulary support inside Draftr.",
        )
        .expect("SAPI clip2");

        // 1. Live v0.6.0 worker: two alternating requests (without vocab, then with priority vocab).
        let mut w060 = WorkerEngine::spawn_with_exe(&exe, &v060_dir, &model, 6, true)
            .expect("spawn v0.6.0 WorkerEngine");
        let t1 = Instant::now();
        let out1 = w060.run(&clip1, "", "en", true).expect("v0.6.0 run 1 (no vocab)");
        let d1 = t1.elapsed().as_millis();
        let t2 = Instant::now();
        let out2 = w060
            .run(&clip2, "Draftr, kubectl", "en", true)
            .expect("v0.6.0 run 2 (with vocab)");
        let d2 = t2.elapsed().as_millis();
        eprintln!(
            "v0.6.0 smoke: gpu={} run1={}ms ({out1:?}) run2={}ms ({out2:?})",
            w060.gpu, d1, d2
        );
        assert!(!out1.trim().is_empty(), "v0.6.0 run 1 returned empty transcript");
        assert!(!out2.trim().is_empty(), "v0.6.0 run 2 returned empty transcript");
        assert!(
            out1.to_ascii_lowercase().contains("testing")
                || out1.to_ascii_lowercase().contains("speech"),
            "unexpected v0.6.0 run 1 text: {out1:?}"
        );
        assert!(
            out2.to_ascii_lowercase().contains("dictionary")
                || out2.to_ascii_lowercase().contains("vocabulary"),
            "unexpected v0.6.0 run 2 text: {out2:?}"
        );
        drop(w060);

        // 2. Live v0.4.2 fallback worker: safely ignores priority vocab and transcribes cleanly.
        let mut w042 = WorkerEngine::spawn_with_exe(&exe, &v042_dir, &model, 6, true)
            .expect("spawn v0.4.2 fallback WorkerEngine");
        let t3 = Instant::now();
        let out3 = w042
            .run(&clip1, "Draftr, kubectl", "en", true)
            .expect("v0.4.2 fallback run");
        let d3 = t3.elapsed().as_millis();
        eprintln!("v0.4.2 fallback smoke: gpu={} run={}ms ({out3:?})", w042.gpu, d3);
        assert!(!out3.trim().is_empty(), "v0.4.2 fallback returned empty transcript");
        drop(w042);
    }
}
