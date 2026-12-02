//! Cancelable streaming text-to-speech playback for Screen Assistant.
//!
//! Supports:
//! - Shared `StreamingPcmPlayer` (24 kHz mono i16 PCM -> live `cpal` output stream) used by
//!   both Gemini Live native audio and chunked ElevenLabs streaming.
//! - Sentence-by-sentence streaming queue (`TtsStreamHandle`) for Windows SAPI (`ISpVoice`,
//!   free/offline default) and ElevenLabs (`ELEVENLABS_API_KEY` env var when `cloud_enabled == true`).
//!
//! Drops all audio/COM handles immediately when finished or stopped.

use regex::Regex;
use serde_json::json;
use std::collections::VecDeque;
use std::io::Read;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, LazyLock, Mutex};
use std::time::Duration;

pub const ELEVENLABS_ENV_VAR: &str = "ELEVENLABS_API_KEY";
const ELEVENLABS_VOICE_ID: &str = "21m00Tcm4TlvDq8ikWAM"; // Rachel (pre-made voice)
const ELEVENLABS_MODEL_ID: &str = "eleven_flash_v2_5";
const PCM_24K_SAMPLE_RATE: u32 = 24_000;
const ELEVENLABS_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_SPEECH_CHARS: usize = 1200;
const MAX_ELEVENLABS_PCM_BYTES: u64 = 6 * 1024 * 1024;
const MIN_SENTENCE_SPLIT_CHARS: usize = 6;

/// Return `true` if `ELEVENLABS_API_KEY` is configured as a non-empty environment variable.
/// Never returns, formats, or logs the secret value itself.
pub fn has_elevenlabs_key() -> bool {
    elevenlabs_key().is_some()
}

pub(crate) fn elevenlabs_key() -> Option<String> {
    let usable = |s: String| {
        let trimmed = s.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    };
    std::env::var(ELEVENLABS_ENV_VAR)
        .ok()
        .and_then(usable)
        .or_else(|| crate::cleanup::windows_user_env(ELEVENLABS_ENV_VAR).and_then(usable))
}

/// Convert markdown-formatted assistant text into clean, natural plain text suitable for TTS,
/// capped at `MAX_SPEECH_CHARS` on a sentence or word boundary.
pub fn sanitize_for_speech(text: &str) -> String {
    static MD_LINK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\[([^\]]+)\]\((?:[^()\s]+|\([^)]*\))+\)").unwrap());
    static HEADING_LINE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?m)^\s{0,3}#{1,6}\s+").unwrap());
    static BULLET_LINE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?m)^\s*(?:[-*+•]\s+|\d+\.\s+)").unwrap());
    static FENCE_LINE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?m)^\s*```[^\n]*$").unwrap());
    static WHITESPACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());

    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let no_fences = FENCE_LINE.replace_all(&normalized, "");
    let no_links = MD_LINK.replace_all(&no_fences, "$1");
    let no_headings = HEADING_LINE.replace_all(&no_links, "");
    let no_bullets = BULLET_LINE.replace_all(&no_headings, "");

    let mut plain = String::with_capacity(no_bullets.len());
    for ch in no_bullets.chars() {
        match ch {
            '`' | '*' => {}
            '_' => plain.push(' '),
            '\n' => {
                if !plain.ends_with(['.', '!', '?', ':', ';', '\n', ' ']) {
                    plain.push('.');
                }
                plain.push(' ');
            }
            _ => plain.push(ch),
        }
    }

    let collapsed = WHITESPACE.replace_all(plain.trim(), " ").into_owned();
    if collapsed.chars().count() <= MAX_SPEECH_CHARS {
        return collapsed;
    }

    let mut cut_byte = collapsed
        .char_indices()
        .nth(MAX_SPEECH_CHARS)
        .map(|(idx, _)| idx)
        .unwrap_or(collapsed.len());
    let slice = &collapsed[..cut_byte];
    if let Some(sent_end) = slice.rfind(['.', '!', '?']).filter(|&p| p >= cut_byte / 2) {
        cut_byte = sent_end + 1;
    } else if let Some(space) = slice.rfind(' ').filter(|&p| p >= cut_byte / 2) {
        cut_byte = space;
    }
    collapsed[..cut_byte].trim().to_owned()
}

fn is_non_sentence_dot(before_dot: &str) -> bool {
    let token = before_dot
        .rsplit(char::is_whitespace)
        .next()
        .unwrap_or("")
        .trim_start_matches(['"', '\'', '(', '[']);
    if token.is_empty() {
        return false;
    }
    if token.contains('.') {
        return true;
    }
    if token.len() == 1 && token.chars().all(|c| c.is_ascii_alphabetic()) {
        return true;
    }
    matches!(
        token.to_ascii_lowercase().as_str(),
        "mr" | "mrs" | "ms" | "dr" | "prof" | "sr" | "jr" | "st" | "vs" | "etc" | "approx"
            | "fig" | "no"
    )
}

/// Extract complete speakable sentences from an incrementally streamed buffer `buf`, leaving any
/// unfinished sentence inside `buf`. When `flush` is true, drains the remaining tail as well.
pub(crate) fn extract_ready_sentences(buf: &mut String, flush: bool) -> Vec<String> {
    let mut out = Vec::new();
    loop {
        let leading_ws = buf.len().saturating_sub(buf.trim_start().len());
        if leading_ws > 0 {
            buf.drain(..leading_ws);
        }
        if buf.is_empty() {
            break;
        }
        let mut split_at: Option<usize> = None;
        if let Some(para) = buf.find("\n\n") {
            let clean = buf[..para].trim();
            if !clean.is_empty() {
                split_at = Some(para + 2);
            }
        }
        let bytes = buf.as_bytes();
        for (idx, ch) in buf.char_indices() {
            if idx < MIN_SENTENCE_SPLIT_CHARS {
                continue;
            }
            if !matches!(ch, '.' | '!' | '?') {
                continue;
            }
            let after_punct = idx + ch.len_utf8();
            let mut end = after_punct;
            while end < bytes.len() && matches!(bytes[end], b'"' | b'\'' | b')' | b']') {
                end += 1;
            }
            if end >= bytes.len() {
                continue;
            }
            let next_ch = buf[end..].chars().next();
            if !next_ch.is_some_and(char::is_whitespace) {
                continue;
            }
            if ch == '.' && is_non_sentence_dot(&buf[..idx]) {
                continue;
            }
            split_at = Some(match split_at {
                Some(prev) => prev.min(end),
                None => end,
            });
            break;
        }
        let Some(pos) = split_at else {
            break;
        };
        let chunk = buf[..pos].trim().to_owned();
        buf.drain(..pos);
        let trimmed_start = buf.trim_start().len();
        let drop_ws = buf.len().saturating_sub(trimmed_start);
        if drop_ws > 0 {
            buf.drain(..drop_ws);
        }
        if !chunk.is_empty() {
            out.push(chunk);
        }
    }
    if flush {
        let tail = std::mem::take(buf);
        let clean = tail.trim();
        if !clean.is_empty() {
            out.push(clean.to_owned());
        }
    }
    out
}

/// Decode mono little-endian 16-bit PCM (`src_rate`), linearly resample to `dst_rate`, and
/// interleave across `dst_channels` in `[-1.0, 1.0]`.
pub(crate) fn resample_pcm_i16_mono_to_f32(
    pcm_le_bytes: &[u8],
    src_rate: u32,
    dst_rate: u32,
    dst_channels: usize,
) -> Vec<f32> {
    let mono_len = pcm_le_bytes.len() / 2;
    if mono_len == 0 || src_rate == 0 || dst_rate == 0 || dst_channels == 0 {
        return Vec::new();
    }
    let mut mono = Vec::with_capacity(mono_len);
    for pair in pcm_le_bytes.as_chunks::<2>().0 {
        let s = i16::from_le_bytes([pair[0], pair[1]]) as f32 / 32768.0;
        mono.push(s.clamp(-1.0, 1.0));
    }
    let dst_frames = if src_rate == dst_rate {
        mono.len()
    } else {
        (((mono.len() as u64) * (dst_rate as u64)).div_ceil(src_rate as u64) as usize).max(1)
    };
    let mut out = Vec::with_capacity(dst_frames * dst_channels);
    for frame in 0..dst_frames {
        let sample = if src_rate == dst_rate {
            mono[frame]
        } else {
            let pos = (frame as f64) * (src_rate as f64) / (dst_rate as f64);
            let idx = (pos.floor() as usize).min(mono.len() - 1);
            let frac = (pos - idx as f64) as f32;
            let a = mono[idx];
            let b = mono[(idx + 1).min(mono.len() - 1)];
            a + (b - a) * frac
        };
        for _ in 0..dst_channels {
            out.push(sample);
        }
    }
    out
}

/// Live streaming 24 kHz mono `i16` PCM output player built over `cpal`.
/// Holds no audio device open before the first chunk arrives and drops `cpal::Stream` on finish/drop.
pub(crate) struct StreamingPcmPlayer {
    enabled: bool,
    stop_flag: Arc<AtomicBool>,
    queue: Arc<Mutex<VecDeque<f32>>>,
    stream: Option<cpal::Stream>,
    dst_rate: u32,
    dst_channels: usize,
    carry_byte: Option<u8>,
}

impl StreamingPcmPlayer {
    pub(crate) fn new(stop_flag: Arc<AtomicBool>, enabled: bool) -> Self {
        Self {
            enabled,
            stop_flag,
            queue: Arc::new(Mutex::new(VecDeque::new())),
            stream: None,
            dst_rate: 48_000,
            dst_channels: 2,
            carry_byte: None,
        }
    }

    fn ensure_stream(&mut self) -> Result<(), String> {
        if self.stream.is_some() {
            return Ok(());
        }
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| "no default speaker device".to_owned())?;
        let cfg = device.default_output_config().map_err(|e| e.to_string())?;
        let fmt = cfg.sample_format();
        let config: cpal::StreamConfig = cfg.into();
        self.dst_rate = config.sample_rate.0.max(1);
        self.dst_channels = config.channels.max(1) as usize;

        let queue_cb = self.queue.clone();
        let stop_cb = self.stop_flag.clone();
        let stream = match fmt {
            cpal::SampleFormat::F32 => device.build_output_stream(
                &config,
                move |data: &mut [f32], _| {
                    if stop_cb.load(Ordering::Acquire) {
                        if let Ok(mut q) = queue_cb.lock() {
                            q.clear();
                        }
                        data.fill(0.0);
                        return;
                    }
                    let mut filled = 0;
                    if let Ok(mut q) = queue_cb.lock() {
                        for dst in data.iter_mut() {
                            if let Some(v) = q.pop_front() {
                                *dst = v;
                                filled += 1;
                            } else {
                                break;
                            }
                        }
                    }
                    if filled < data.len() {
                        data[filled..].fill(0.0);
                    }
                },
                |_| {},
                None,
            ),
            cpal::SampleFormat::I16 => device.build_output_stream(
                &config,
                move |data: &mut [i16], _| {
                    if stop_cb.load(Ordering::Acquire) {
                        if let Ok(mut q) = queue_cb.lock() {
                            q.clear();
                        }
                        data.fill(0);
                        return;
                    }
                    let mut filled = 0;
                    if let Ok(mut q) = queue_cb.lock() {
                        for dst in data.iter_mut() {
                            if let Some(v) = q.pop_front() {
                                *dst = (v * 32767.0) as i16;
                                filled += 1;
                            } else {
                                break;
                            }
                        }
                    }
                    if filled < data.len() {
                        data[filled..].fill(0);
                    }
                },
                |_| {},
                None,
            ),
            cpal::SampleFormat::I32 => device.build_output_stream(
                &config,
                move |data: &mut [i32], _| {
                    if stop_cb.load(Ordering::Acquire) {
                        if let Ok(mut q) = queue_cb.lock() {
                            q.clear();
                        }
                        data.fill(0);
                        return;
                    }
                    let mut filled = 0;
                    if let Ok(mut q) = queue_cb.lock() {
                        for dst in data.iter_mut() {
                            if let Some(v) = q.pop_front() {
                                *dst = (v * i32::MAX as f32) as i32;
                                filled += 1;
                            } else {
                                break;
                            }
                        }
                    }
                    if filled < data.len() {
                        data[filled..].fill(0);
                    }
                },
                |_| {},
                None,
            ),
            cpal::SampleFormat::U16 => device.build_output_stream(
                &config,
                move |data: &mut [u16], _| {
                    if stop_cb.load(Ordering::Acquire) {
                        if let Ok(mut q) = queue_cb.lock() {
                            q.clear();
                        }
                        data.fill(u16::MAX / 2);
                        return;
                    }
                    let mut filled = 0;
                    if let Ok(mut q) = queue_cb.lock() {
                        for dst in data.iter_mut() {
                            if let Some(v) = q.pop_front() {
                                *dst = ((v * 0.5 + 0.5).clamp(0.0, 1.0) * u16::MAX as f32) as u16;
                                filled += 1;
                            } else {
                                break;
                            }
                        }
                    }
                    if filled < data.len() {
                        data[filled..].fill(u16::MAX / 2);
                    }
                },
                |_| {},
                None,
            ),
            _ => return Err("unsupported speaker format".into()),
        }
        .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        self.stream = Some(stream);
        Ok(())
    }

    pub(crate) fn push_pcm_24k(&mut self, bytes: &[u8]) -> Result<(), String> {
        if !self.enabled || self.stop_flag.load(Ordering::Acquire) || bytes.is_empty() {
            return Ok(());
        }
        let aligned = align_pcm_bytes(bytes, &mut self.carry_byte);
        if aligned.is_empty() {
            return Ok(());
        }
        self.ensure_stream()?;
        let floats = resample_pcm_i16_mono_to_f32(
            &aligned,
            PCM_24K_SAMPLE_RATE,
            self.dst_rate,
            self.dst_channels,
        );
        if !floats.is_empty() {
            if let Ok(mut q) = self.queue.lock() {
                q.extend(floats);
            }
        }
        Ok(())
    }

    pub(crate) fn wait_until_drained(mut self) {
        if !self.enabled || self.stream.is_none() {
            return;
        }
        let max_wait = Duration::from_secs(90);
        let started = std::time::Instant::now();
        while !self.stop_flag.load(Ordering::Acquire) && started.elapsed() < max_wait {
            let empty = self.queue.lock().map(|q| q.is_empty()).unwrap_or(true);
            if empty {
                let tail_start = std::time::Instant::now();
                while !self.stop_flag.load(Ordering::Acquire)
                    && tail_start.elapsed() < Duration::from_millis(220)
                {
                    std::thread::sleep(Duration::from_millis(25));
                }
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        if let Ok(mut q) = self.queue.lock() {
            q.clear();
        }
        self.stream.take();
    }
}

pub(crate) fn align_pcm_bytes(bytes: &[u8], carry: &mut Option<u8>) -> Vec<u8> {
    let mut combined = Vec::with_capacity(bytes.len() + usize::from(carry.is_some()));
    if let Some(prev) = carry.take() {
        combined.push(prev);
    }
    combined.extend_from_slice(bytes);
    if combined.len() % 2 == 1 {
        *carry = combined.pop();
    }
    combined
}

/// Handle for pushing text deltas or finished sentences into an active TTS worker.
pub struct TtsStreamHandle {
    tx: Option<mpsc::Sender<String>>,
    buf: String,
    remaining_chars: usize,
    enabled: bool,
}

impl TtsStreamHandle {
    /// Push a partial AI text chunk; complete sentences are queued for speech immediately.
    pub fn push_delta(&mut self, delta: &str) {
        if !self.enabled || delta.is_empty() || self.remaining_chars == 0 {
            return;
        }
        let max_raw = MAX_SPEECH_CHARS.saturating_mul(4);
        let avail_raw = max_raw.saturating_sub(self.buf.len());
        if avail_raw > 0 {
            for ch in delta.chars() {
                if self.buf.len() + ch.len_utf8() > max_raw {
                    break;
                }
                self.buf.push(ch);
            }
        }
        for sentence in extract_ready_sentences(&mut self.buf, false) {
            self.send_sentence(sentence);
        }
    }

    fn send_sentence(&mut self, raw: String) {
        if self.remaining_chars == 0 {
            return;
        }
        let clean = sanitize_for_speech(&raw);
        if clean.is_empty() {
            return;
        }
        let clipped: String = clean.chars().take(self.remaining_chars).collect();
        self.remaining_chars = self.remaining_chars.saturating_sub(clipped.chars().count());
        if !clipped.is_empty() {
            if let Some(tx) = &self.tx {
                let _ = tx.send(clipped);
            }
        }
    }

    /// Flush any remaining text and close the queue cleanly so the TTS worker exits after draining.
    pub fn finish(mut self) {
        if self.enabled {
            for sentence in extract_ready_sentences(&mut self.buf, true) {
                self.send_sentence(sentence);
            }
        }
        self.tx.take();
    }
}

impl Drop for TtsStreamHandle {
    fn drop(&mut self) {
        self.tx.take();
    }
}

#[derive(Default)]
struct TtsState {
    next_gen: u64,
    active_stop: Option<Arc<AtomicBool>>,
}

/// Manages cancellable spoken playback for Screen Assistant without holding audio devices or
/// threads open when idle.
pub struct TtsSpeaker {
    enabled: bool,
    state: Arc<Mutex<TtsState>>,
    active_gen: Arc<AtomicU64>,
    speaking: Arc<AtomicBool>,
    last_note: Arc<Mutex<Option<String>>>,
}

impl TtsSpeaker {
    pub fn new() -> Self {
        Self {
            enabled: true,
            state: Arc::new(Mutex::new(TtsState::default())),
            active_gen: Arc::new(AtomicU64::new(0)),
            speaking: Arc::new(AtomicBool::new(false)),
            last_note: Arc::new(Mutex::new(None)),
        }
    }

    /// No-op speaker for `--ui-check`, preview mode, and unit tests so OS audio devices are untouched.
    pub fn disabled() -> Self {
        Self {
            enabled: false,
            state: Arc::new(Mutex::new(TtsState::default())),
            active_gen: Arc::new(AtomicU64::new(0)),
            speaking: Arc::new(AtomicBool::new(false)),
            last_note: Arc::new(Mutex::new(None)),
        }
    }

    pub fn is_speaking(&self) -> bool {
        self.enabled && self.speaking.load(Ordering::Acquire)
    }

    pub fn take_note(&self) -> Option<String> {
        self.last_note.lock().ok()?.take()
    }

    pub fn stop(&self) {
        if let Ok(mut st) = self.state.lock() {
            if let Some(flag) = st.active_stop.take() {
                flag.store(true, Ordering::Release);
            }
            st.next_gen = st.next_gen.wrapping_add(1);
            self.active_gen.store(st.next_gen, Ordering::Release);
        }
        self.speaking.store(false, Ordering::Release);
    }

    /// Open a streaming sentence-by-sentence TTS queue. Cancels any prior playback first.
    pub fn begin_stream(
        &self,
        use_elevenlabs: bool,
        cloud_enabled: bool,
        on_done: impl Fn() + Send + Sync + 'static,
    ) -> TtsStreamHandle {
        if !self.enabled {
            return TtsStreamHandle {
                tx: None,
                buf: String::new(),
                remaining_chars: 0,
                enabled: false,
            };
        }

        let stop_flag = Arc::new(AtomicBool::new(false));
        let my_gen = {
            let mut st = self.state.lock().unwrap();
            if let Some(prev) = st.active_stop.take() {
                prev.store(true, Ordering::Release);
            }
            st.next_gen = st.next_gen.wrapping_add(1);
            if st.next_gen == 0 {
                st.next_gen = 1;
            }
            st.active_stop = Some(stop_flag.clone());
            self.active_gen.store(st.next_gen, Ordering::Release);
            st.next_gen
        };

        if let Ok(mut n) = self.last_note.lock() {
            *n = None;
        }
        self.speaking.store(true, Ordering::Release);

        let (tx, rx) = mpsc::channel::<String>();
        let active_gen = self.active_gen.clone();
        let speaking = self.speaking.clone();
        let last_note = self.last_note.clone();
        let on_done: Arc<dyn Fn() + Send + Sync> = Arc::new(on_done);
        let on_done_worker = on_done.clone();

        if std::thread::Builder::new()
            .name("tts-stream".into())
            .spawn(move || {
                run_tts_stream_worker(
                    rx,
                    use_elevenlabs,
                    cloud_enabled,
                    &stop_flag,
                    &last_note,
                );
                if active_gen.load(Ordering::Acquire) == my_gen {
                    speaking.store(false, Ordering::Release);
                }
                on_done_worker();
            })
            .is_err()
        {
            if self.active_gen.load(Ordering::Acquire) == my_gen {
                self.speaking.store(false, Ordering::Release);
            }
            on_done();
            return TtsStreamHandle {
                tx: None,
                buf: String::new(),
                remaining_chars: 0,
                enabled: false,
            };
        }

        TtsStreamHandle {
            tx: Some(tx),
            buf: String::new(),
            remaining_chars: MAX_SPEECH_CHARS,
            enabled: true,
        }
    }

    /// Speak a complete text block asynchronously on a short-lived worker thread.
    pub fn speak(
        &self,
        text: &str,
        use_elevenlabs: bool,
        cloud_enabled: bool,
        on_done: impl Fn() + Send + Sync + 'static,
    ) {
        let clean = sanitize_for_speech(text);
        if !self.enabled || clean.is_empty() {
            return;
        }
        let mut handle = self.begin_stream(use_elevenlabs, cloud_enabled, on_done);
        handle.send_sentence(clean);
        handle.finish();
    }
}

impl Drop for TtsSpeaker {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run_tts_stream_worker(
    rx: mpsc::Receiver<String>,
    mut try_elevenlabs: bool,
    cloud_enabled: bool,
    stop_flag: &Arc<AtomicBool>,
    last_note: &Arc<Mutex<Option<String>>>,
) {
    let set_note = |msg: String| {
        if let Ok(mut slot) = last_note.lock() {
            if slot.is_none() {
                *slot = Some(msg);
            }
        }
    };

    let mut eleven_key: Option<String> = None;
    if try_elevenlabs {
        if !cloud_enabled {
            set_note("Paid cloud AI is off — spoke with Windows voice.".into());
            try_elevenlabs = false;
        } else if let Some(key) = elevenlabs_key() {
            eleven_key = Some(key);
        } else {
            set_note(format!(
                "Set {ELEVENLABS_ENV_VAR} to use ElevenLabs — spoke with Windows voice."
            ));
            try_elevenlabs = false;
        }
    }

    let mut player = if try_elevenlabs {
        Some(StreamingPcmPlayer::new(stop_flag.clone(), true))
    } else {
        None
    };

    while !stop_flag.load(Ordering::Acquire) {
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(sentence) => {
                if stop_flag.load(Ordering::Acquire) {
                    break;
                }
                let mut spoke = false;
                if try_elevenlabs {
                    if let (Some(key), Some(pl)) = (eleven_key.as_deref(), player.as_mut()) {
                        match stream_elevenlabs_into_player(key, &sentence, pl, stop_flag) {
                            Ok(()) => spoke = true,
                            Err((err, audio_sent)) => {
                                try_elevenlabs = false;
                                if let Some(old_pl) = player.take() {
                                    old_pl.wait_until_drained();
                                }
                                if audio_sent {
                                    // Partial ElevenLabs audio already played; don't repeat this sentence.
                                    spoke = true;
                                    if !stop_flag.load(Ordering::Acquire) {
                                        set_note(format!(
                                            "{err} — switched remaining sentences to Windows voice."
                                        ));
                                    }
                                } else if !stop_flag.load(Ordering::Acquire) {
                                    set_note(format!("{err} — spoke with Windows voice."));
                                }
                            }
                        }
                    }
                }
                if !spoke && !stop_flag.load(Ordering::Acquire) {
                    if let Err(err) = speak_windows_sapi(&sentence, stop_flag) {
                        set_note(format!("Spoken playback unavailable ({err})."));
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    if let Some(pl) = player.take() {
        pl.wait_until_drained();
    }
}

fn stream_elevenlabs_into_player(
    key: &str,
    text: &str,
    player: &mut StreamingPcmPlayer,
    stop_flag: &Arc<AtomicBool>,
) -> Result<(), (String, bool)> {
    if stop_flag.load(Ordering::Acquire) {
        return Err(("Spoken reply canceled".into(), false));
    }
    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout_connect(Duration::from_secs(6))
        .timeout(ELEVENLABS_TIMEOUT)
        .try_proxy_from_env(true)
        .build();
    let url = format!(
        "https://api.elevenlabs.io/v1/text-to-speech/{ELEVENLABS_VOICE_ID}?output_format=pcm_24000"
    );
    let body = json!({
        "text": text,
        "model_id": ELEVENLABS_MODEL_ID,
    });
    let resp = agent
        .post(&url)
        .set("xi-api-key", key)
        .set("Accept", "application/octet-stream")
        .send_json(body)
        .map_err(|e| {
            let msg = match e {
                ureq::Error::Status(401 | 403, _) => {
                    "ElevenLabs rejected ELEVENLABS_API_KEY".to_owned()
                }
                ureq::Error::Status(429, _) => "ElevenLabs rate or quota limit reached".to_owned(),
                ureq::Error::Status(code, _) => format!("ElevenLabs returned HTTP {code}"),
                ureq::Error::Transport(_) => "ElevenLabs could not be reached".to_owned(),
            };
            (msg, false)
        })?;

    let mut reader = resp.into_reader().take(MAX_ELEVENLABS_PCM_BYTES + 1);
    let mut chunk = [0u8; 4096];
    let mut total_bytes: u64 = 0;
    loop {
        if stop_flag.load(Ordering::Acquire) {
            return Ok(());
        }
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                total_bytes = total_bytes.saturating_add(n as u64);
                if total_bytes > MAX_ELEVENLABS_PCM_BYTES {
                    return Err((
                        "ElevenLabs audio exceeded the 6 MB safety limit".into(),
                        total_bytes > n as u64,
                    ));
                }
                if let Err(err) = player.push_pcm_24k(&chunk[..n]) {
                    return Err((err, total_bytes > n as u64));
                }
            }
            Err(_) => {
                if stop_flag.load(Ordering::Acquire) {
                    return Ok(());
                }
                return Err((
                    "Failed while streaming ElevenLabs audio".into(),
                    total_bytes > 0,
                ));
            }
        }
    }
    if total_bytes < 2 && !stop_flag.load(Ordering::Acquire) {
        return Err(("ElevenLabs returned empty audio".into(), false));
    }
    Ok(())
}

fn speak_windows_sapi(text: &str, stop_flag: &Arc<AtomicBool>) -> Result<(), String> {
    #[cfg(windows)]
    {
        imp::speak_windows_sapi(text, stop_flag)
    }
    #[cfg(not(windows))]
    {
        let _ = (text, stop_flag);
        Err("Windows speech is only supported on Windows".into())
    }
}

/// Synthesize spoken audio silently to an in-memory 16 kHz mono `f32` buffer using Windows SAPI
/// (used to benchmark local speech recognition models offline without touching audio output).
pub(crate) fn synthesize_sapi_wav_16k(text: &str) -> Result<Vec<f32>, String> {
    #[cfg(windows)]
    {
        imp::synthesize_sapi_wav_16k(text)
    }
    #[cfg(not(windows))]
    {
        let _ = text;
        Err("Speech recognition benchmarking requires Windows SAPI.".into())
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use windows::core::{GUID, PCWSTR};
    use windows::Win32::Foundation::{BOOL, RPC_E_CHANGED_MODE};
    use windows::Win32::Media::Audio::WAVEFORMATEX;
    use windows::Win32::Media::Speech::{
        ISpStream, ISpVoice, SpStream, SpVoice, SPF_ASYNC, SPF_IS_NOT_XML, SPF_PURGEBEFORESPEAK,
        SPFM_CREATE_ALWAYS, SPRS_DONE, SPVOICESTATUS,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
    };

    const SPDFID_WAVE_FORMAT_EX: GUID = GUID::from_u128(0xc31adbae_527f_4ff5_a230_f62bb61ff70c);
    static SYNTH_SEQ: AtomicU64 = AtomicU64::new(0);

    struct TempFileGuard(std::path::PathBuf);

    impl Drop for TempFileGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    struct ComInitGuard {
        should_uninit: bool,
    }

    impl ComInitGuard {
        fn init_sta() -> Result<Self, String> {
            let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            if hr.is_ok() {
                Ok(Self { should_uninit: true })
            } else if hr == RPC_E_CHANGED_MODE {
                Ok(Self { should_uninit: false })
            } else {
                Err(format!("COM initialization failed ({:#x})", hr.0))
            }
        }
    }

    impl Drop for ComInitGuard {
        fn drop(&mut self) {
            if self.should_uninit {
                unsafe { CoUninitialize() };
            }
        }
    }

    pub(super) fn speak_windows_sapi(text: &str, stop_flag: &Arc<AtomicBool>) -> Result<(), String> {
        let _com = ComInitGuard::init_sta()?;
        let voice: ISpVoice = unsafe { CoCreateInstance(&SpVoice, None, CLSCTX_ALL) }
            .map_err(|e| format!("Windows SAPI voice unavailable: {e}"))?;

        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let flags = (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0 | SPF_IS_NOT_XML.0) as u32;
        unsafe { voice.Speak(PCWSTR(wide.as_ptr()), flags, None) }
            .map_err(|e| format!("Windows voice playback failed: {e}"))?;

        loop {
            if stop_flag.load(Ordering::Acquire) {
                let purge_flags = (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0) as u32;
                let _ = unsafe { voice.Speak(PCWSTR::null(), purge_flags, None) };
                break;
            }
            let _ = unsafe { voice.WaitUntilDone(50) };
            let mut status = SPVOICESTATUS::default();
            if unsafe { voice.GetStatus(&mut status, std::ptr::null_mut()) }.is_err() {
                break;
            }
            if status.dwRunningState == SPRS_DONE.0 as u32 {
                break;
            }
        }
        Ok(())
    }

    pub(super) fn synthesize_sapi_wav_16k(text: &str) -> Result<Vec<f32>, String> {
        let clean = sanitize_for_speech(text);
        if clean.is_empty() {
            return Err("Speech benchmark prompt text is empty.".into());
        }
        let _com = ComInitGuard::init_sta()?;
        let voice: ISpVoice = unsafe { CoCreateInstance(&SpVoice, None, CLSCTX_ALL) }
            .map_err(|e| format!("Windows SAPI voice unavailable: {e}"))?;
        let stream: ISpStream = unsafe { CoCreateInstance(&SpStream, None, CLSCTX_ALL) }
            .map_err(|e| format!("Windows SAPI audio stream unavailable: {e}"))?;

        let seq = SYNTH_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_path = std::env::temp_dir()
            .join(format!("draftr-sbench-{}-{seq}.wav", std::process::id()));
        let _cleanup = TempFileGuard(tmp_path.clone());

        let path_wide: Vec<u16> = tmp_path
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let wfex = WAVEFORMATEX {
            wFormatTag: 1, // WAVE_FORMAT_PCM
            nChannels: 1,
            nSamplesPerSec: 16_000,
            nAvgBytesPerSec: 32_000,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        unsafe {
            stream.BindToFile(
                PCWSTR(path_wide.as_ptr()),
                SPFM_CREATE_ALWAYS,
                Some(&SPDFID_WAVE_FORMAT_EX),
                Some(&wfex),
                0,
            )
        }
        .map_err(|e| format!("Could not bind SAPI WAV output: {e}"))?;

        unsafe { voice.SetOutput(&stream, BOOL(0)) }
            .map_err(|e| format!("Could not route SAPI voice to WAV stream: {e}"))?;

        let text_wide: Vec<u16> = clean.encode_utf16().chain(std::iter::once(0)).collect();
        let speak_res = unsafe {
            voice.Speak(
                PCWSTR(text_wide.as_ptr()),
                SPF_IS_NOT_XML.0 as u32,
                None,
            )
        };
        let _ = unsafe { stream.Close() };
        drop(voice);
        drop(stream);
        speak_res.map_err(|e| format!("Windows SAPI speech synthesis failed: {e}"))?;

        let samples = crate::file_import::decode_wav_to_16k_mono(&tmp_path)?;
        if crate::speech::peak_window_rms(&samples) <= 1e-4 {
            return Err(
                "Windows SAPI produced silent audio; cannot benchmark speech recognition.".into(),
            );
        }
        Ok(samples)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_for_speech_strips_markdown_and_caps_length() {
        let raw = "# Overview\nUse **`ctrl+v`** in [Draftr](https://example.com/docs?x=1)!\n- First item\n2. Second item\n```rust\nlet a = 1;\n```";
        let clean = sanitize_for_speech(raw);
        assert!(!clean.contains('#'));
        assert!(!clean.contains("**"));
        assert!(!clean.contains('`'));
        assert!(!clean.contains("https://example.com"));
        assert!(clean.contains("Draftr"));
        assert!(clean.contains("First item"));
        assert!(clean.contains("let a = 1;"));

        let long_input = "Sentence one here. ".repeat(120);
        let capped = sanitize_for_speech(&long_input);
        assert!(capped.chars().count() <= MAX_SPEECH_CHARS);
        assert!(capped.ends_with('.'));
    }

    #[test]
    fn extract_ready_sentences_respects_decimals_abbreviations_and_flush() {
        let mut buf = String::from("Version v1.3.0 is faster, e.g. with Dr. Smith! Check src/app.rs now. Next thought");
        let ready = extract_ready_sentences(&mut buf, false);
        assert_eq!(
            ready,
            vec![
                "Version v1.3.0 is faster, e.g. with Dr. Smith!",
                "Check src/app.rs now.",
            ]
        );
        assert_eq!(buf, "Next thought");
        assert_eq!(extract_ready_sentences(&mut buf, true), vec!["Next thought"]);
        assert!(buf.is_empty());

        let mut leading = String::from("\n\nFirst paragraph.\n\nSecond sentence still typing");
        assert_eq!(
            extract_ready_sentences(&mut leading, false),
            vec!["First paragraph."]
        );
        assert_eq!(leading, "Second sentence still typing");
    }

    #[test]
    fn align_pcm_bytes_handles_odd_chunk_boundaries() {
        let mut carry = None;
        let a = align_pcm_bytes(&[1, 2, 3], &mut carry);
        assert_eq!(a, vec![1, 2]);
        assert_eq!(carry, Some(3));
        let b = align_pcm_bytes(&[4, 5, 6], &mut carry);
        assert_eq!(b, vec![3, 4, 5, 6]);
        assert_eq!(carry, None);
    }

    #[test]
    fn resample_pcm_i16_mono_to_f32_scales_and_interleaves() {
        let mut bytes = Vec::new();
        for s in [0i16, 16384, -16384, 32767] {
            bytes.extend_from_slice(&s.to_le_bytes());
        }
        let out = resample_pcm_i16_mono_to_f32(&bytes, 24_000, 48_000, 2);
        assert_eq!(out.len(), 16);
        assert_eq!(out[0], out[1]);
        assert!((out[0] - 0.0).abs() < 1e-4);
        assert!(out.iter().all(|v| (-1.0..=1.0).contains(v)));
    }

    #[test]
    fn disabled_tts_speaker_and_stream_are_safe_and_silent() {
        let tts = TtsSpeaker::disabled();
        assert!(!tts.is_speaking());
        tts.speak("Hello world", true, true, || {});
        let mut stream = tts.begin_stream(true, true, || {});
        stream.push_delta("First sentence. Second part");
        stream.finish();
        assert!(!tts.is_speaking());
        assert!(tts.take_note().is_none());
        tts.stop();
        assert!(!tts.is_speaking());
    }

    #[cfg(windows)]
    #[test]
    fn synthesize_sapi_wav_16k_produces_audible_mono_samples_and_cleans_up() {
        let samples = synthesize_sapi_wav_16k("Testing speech benchmark audio.").unwrap();
        assert!(
            samples.len() > crate::speech::SAMPLE_RATE / 4,
            "expected at least 0.25s of synthesized audio, got {} samples",
            samples.len()
        );
        assert!(
            crate::speech::peak_window_rms(&samples) > 1e-4,
            "synthesized SAPI WAV should contain non-silent speech"
        );
        let prefix = format!("draftr-sbench-{}-", std::process::id());
        let leftovers: Vec<_> = std::fs::read_dir(std::env::temp_dir())
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_str()
                    .is_some_and(|name| name.starts_with(&prefix))
            })
            .collect();
        assert!(
            leftovers.is_empty(),
            "temp SAPI WAV files must be cleaned up on drop: {leftovers:?}"
        );
    }
}
