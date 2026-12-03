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
use std::collections::{HashSet, VecDeque};
use std::io::Read;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, LazyLock, Mutex};
use std::time::Duration;

pub const ELEVENLABS_ENV_VAR: &str = "ELEVENLABS_API_KEY";
pub const DEFAULT_ELEVENLABS_VOICE_ID: &str = "21m00Tcm4TlvDq8ikWAM"; // Rachel (pre-made voice)
pub const DEFAULT_ELEVENLABS_VOICE_NAME: &str = "Rachel";
const ELEVENLABS_MODEL_ID: &str = "eleven_flash_v2_5";
const PCM_24K_SAMPLE_RATE: u32 = 24_000;
const ELEVENLABS_TIMEOUT: Duration = Duration::from_secs(15);
const ELEVENLABS_META_TIMEOUT: Duration = Duration::from_secs(12);
const MAX_SPEECH_CHARS: usize = 1200;
const MAX_ELEVENLABS_PCM_BYTES: u64 = 6 * 1024 * 1024;
const MAX_ELEVENLABS_VOICES_BYTES: u64 = 2 * 1024 * 1024;
const MAX_ELEVENLABS_PREVIEW_BYTES: u64 = 2 * 1024 * 1024;
const MAX_PREVIEW_CACHE_BYTES: usize = 8 * 1024 * 1024;
const MAX_PREVIEW_CACHE_ENTRIES: usize = 16;
const MIN_SENTENCE_SPLIT_CHARS: usize = 6;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowsVoiceInfo {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ElevenLabsVoiceInfo {
    pub voice_id: String,
    pub name: String,
    pub descriptor: String,
    pub category: String,
    pub preview_url: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TtsVoiceOptions {
    pub use_elevenlabs: bool,
    pub cloud_enabled: bool,
    pub windows_voice: String,
    pub elevenlabs_voice: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VoicePreviewStatus {
    pub active_key: Option<String>,
    pub loading: bool,
    pub error: Option<String>,
}

pub fn default_elevenlabs_voices() -> Vec<ElevenLabsVoiceInfo> {
    const PRESETS: [(&str, &str, &str); 8] = [
        (DEFAULT_ELEVENLABS_VOICE_ID, DEFAULT_ELEVENLABS_VOICE_NAME, "American · female · narration"),
        ("9BWtsMINqrJLrRacOk9x", "Aria", "American · female · expressive"),
        ("CwhRBWXzGAHq8TQ4Fs17", "Roger", "American · male · confident"),
        ("EXAVITQu4vr4xnSDxMaL", "Sarah", "American · female · soft"),
        ("FGY2WhTYpPnrIDTdsKH5", "Laura", "American · female · upbeat"),
        ("IKne3meq5aSn9XLyUdCD", "Charlie", "Australian · male · casual"),
        ("JBFqnCBsd6RMkjVDRZzb", "George", "British · male · warm"),
        ("nPczCjzI2devNBz1zQrb", "Brian", "American · male · deep"),
    ];
    PRESETS
        .into_iter()
        .map(|(voice_id, name, descriptor)| ElevenLabsVoiceInfo {
            voice_id: voice_id.to_owned(),
            name: name.to_owned(),
            descriptor: descriptor.to_owned(),
            category: "premade".to_owned(),
            preview_url: None,
        })
        .collect()
}

pub fn validate_windows_voice_id(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if trimmed.chars().count() > 512 || trimmed.chars().any(|c| c.is_control()) {
        return Err("Windows voice identifier contains invalid characters.".into());
    }
    Ok(trimmed.to_owned())
}

pub fn validate_elevenlabs_voice_id(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if trimmed.len() > 64
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err("ElevenLabs voice ID contains invalid characters.".into());
    }
    Ok(trimmed.to_owned())
}

pub fn sanitize_elevenlabs_voice_name(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(100)
        .collect()
}

pub fn effective_elevenlabs_voice_id(configured: &str) -> &str {
    let trimmed = configured.trim();
    if !trimmed.is_empty()
        && trimmed.len() <= 64
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        trimmed
    } else {
        DEFAULT_ELEVENLABS_VOICE_ID
    }
}

pub(crate) fn is_allowed_elevenlabs_preview_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.len() > 2048 || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    let Some(rest) = trimmed.strip_prefix("https://") else {
        return false;
    };
    let end_auth = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end_auth];
    if authority.is_empty() || authority.contains('@') || authority.contains(':') {
        return false;
    }
    let host = authority.to_ascii_lowercase();
    if !host
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
    {
        return false;
    }
    let path = &rest[end_auth..];
    if path.contains('\\') || path.split(['/', '?', '#']).any(|seg| seg == "..") {
        return false;
    }
    if host == "storage.googleapis.com" {
        return path.starts_with("/eleven-public-prod/") || path.starts_with("/eleven-public-cdn/");
    }
    host == "elevenlabs.io" || host.ends_with(".elevenlabs.io")
}

pub(crate) fn parse_elevenlabs_voices_json(body: &str) -> Result<Vec<ElevenLabsVoiceInfo>, String> {
    let v: serde_json::Value =
        serde_json::from_str(body).map_err(|_| "ElevenLabs returned unreadable voice data.".to_owned())?;
    let Some(arr) = v["voices"].as_array() else {
        return Err("ElevenLabs returned no voices list.".into());
    };
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for item in arr {
        let raw_id = item["voice_id"].as_str().unwrap_or("");
        let Ok(voice_id) = validate_elevenlabs_voice_id(raw_id) else {
            continue;
        };
        if voice_id.is_empty() || !seen.insert(voice_id.clone()) {
            continue;
        }
        let name = item["name"]
            .as_str()
            .unwrap_or("")
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(80)
            .collect::<String>();
        if name.is_empty() {
            continue;
        }
        let category = item["category"]
            .as_str()
            .unwrap_or("premade")
            .trim()
            .to_ascii_lowercase();
        let mut parts = Vec::new();
        if let Some(labels) = item["labels"].as_object() {
            for key in ["accent", "gender", "age", "use_case", "description"] {
                if let Some(val) = labels.get(key).and_then(|s| s.as_str()) {
                    let clean: String = val
                        .trim()
                        .chars()
                        .filter(|c| !c.is_control())
                        .take(36)
                        .collect();
                    if !clean.is_empty()
                        && !parts.iter().any(|p: &String| p.eq_ignore_ascii_case(&clean))
                    {
                        parts.push(clean);
                        if parts.len() >= 3 {
                            break;
                        }
                    }
                }
            }
        }
        if parts.is_empty() && !category.is_empty() && category != "premade" {
            parts.push(category.clone());
        }
        let preview_url = item["preview_url"]
            .as_str()
            .map(str::trim)
            .filter(|u| is_allowed_elevenlabs_preview_url(u))
            .map(ToOwned::to_owned);
        out.push(ElevenLabsVoiceInfo {
            voice_id,
            name,
            descriptor: parts.join(" · "),
            category,
            preview_url,
        });
    }
    let rank = |cat: &str| match cat {
        "cloned" | "personal" | "generated" => 0u8,
        "professional" => 1,
        _ => 2,
    };
    out.sort_by(|a, b| {
        rank(&a.category)
            .cmp(&rank(&b.category))
            .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
    });
    Ok(out)
}

/// Fetch all available ElevenLabs voices for the configured `ELEVENLABS_API_KEY`.
pub fn fetch_elevenlabs_voices(cloud_enabled: bool) -> Result<Vec<ElevenLabsVoiceInfo>, String> {
    if !cloud_enabled {
        return Err("Turn on Paid cloud AI to load ElevenLabs voices.".into());
    }
    let Some(key) = elevenlabs_key() else {
        return Err(format!("Set {ELEVENLABS_ENV_VAR} to load ElevenLabs voices."));
    };
    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout_connect(Duration::from_secs(6))
        .timeout(ELEVENLABS_META_TIMEOUT)
        .try_proxy_from_env(true)
        .build();

    let call = |url: &str| -> Result<String, (Option<u16>, String)> {
        let resp = agent
            .get(url)
            .set("xi-api-key", &key)
            .set("Accept", "application/json")
            .call()
            .map_err(|e| match e {
                ureq::Error::Status(401 | 403, _) => (
                    Some(401),
                    "ElevenLabs rejected ELEVENLABS_API_KEY.".to_owned(),
                ),
                ureq::Error::Status(429, _) => (
                    Some(429),
                    "ElevenLabs rate or quota limit reached.".to_owned(),
                ),
                ureq::Error::Status(code, _) => {
                    (Some(code), format!("ElevenLabs returned HTTP {code}."))
                }
                ureq::Error::Transport(_) => (
                    None,
                    "Could not reach ElevenLabs to list voices.".to_owned(),
                ),
            })?;
        let mut buf = Vec::new();
        resp.into_reader()
            .take(MAX_ELEVENLABS_VOICES_BYTES + 1)
            .read_to_end(&mut buf)
            .map_err(|_| (None, "Failed reading ElevenLabs voices response.".to_owned()))?;
        if buf.len() as u64 > MAX_ELEVENLABS_VOICES_BYTES {
            return Err((None, "ElevenLabs voices response exceeded 2 MB.".to_owned()));
        }
        String::from_utf8(buf)
            .map_err(|_| (None, "ElevenLabs returned invalid UTF-8 voice data.".to_owned()))
    };

    let body = match call("https://api.elevenlabs.io/v2/voices?page_size=100") {
        Ok(b) => b,
        Err((Some(404 | 405 | 422), _)) => {
            call("https://api.elevenlabs.io/v1/voices").map_err(|(_, msg)| msg)?
        }
        Err((_, msg)) => return Err(msg),
    };
    let voices = parse_elevenlabs_voices_json(&body)?;
    if voices.is_empty() {
        return Err("No voices returned for this ElevenLabs account.".into());
    }
    Ok(voices)
}

/// List installed Windows SAPI5 voices (or macOS `say` voices) that offline TTS can speak.
pub fn list_windows_voices() -> Vec<WindowsVoiceInfo> {
    #[cfg(windows)]
    {
        imp::list_windows_voices()
    }
    #[cfg(target_os = "macos")]
    {
        mac_tts::list_windows_voices()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        Vec::new()
    }
}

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

#[derive(Default)]
struct PreviewAudioCache {
    entries: VecDeque<(String, Vec<u8>)>,
    total_bytes: usize,
}

impl PreviewAudioCache {
    fn get(&mut self, key: &str) -> Option<Vec<u8>> {
        let pos = self.entries.iter().position(|(k, _)| k == key)?;
        let (k, bytes) = self.entries.remove(pos)?;
        let out = bytes.clone();
        self.entries.push_back((k, bytes));
        Some(out)
    }

    fn insert(&mut self, key: String, bytes: Vec<u8>) {
        if bytes.is_empty() || bytes.len() > MAX_PREVIEW_CACHE_BYTES {
            return;
        }
        if let Some(pos) = self.entries.iter().position(|(k, _)| k == &key) {
            if let Some((_, old)) = self.entries.remove(pos) {
                self.total_bytes = self.total_bytes.saturating_sub(old.len());
            }
        }
        while (self.entries.len() >= MAX_PREVIEW_CACHE_ENTRIES
            || self.total_bytes + bytes.len() > MAX_PREVIEW_CACHE_BYTES)
            && !self.entries.is_empty()
        {
            if let Some((_, evicted)) = self.entries.pop_front() {
                self.total_bytes = self.total_bytes.saturating_sub(evicted.len());
            }
        }
        self.total_bytes += bytes.len();
        self.entries.push_back((key, bytes));
    }
}

/// Manages cancellable spoken playback for Screen Assistant without holding audio devices or
/// threads open when idle.
pub struct TtsSpeaker {
    enabled: bool,
    state: Arc<Mutex<TtsState>>,
    active_gen: Arc<AtomicU64>,
    speaking: Arc<AtomicBool>,
    last_note: Arc<Mutex<Option<String>>>,
    preview_status: Arc<Mutex<VoicePreviewStatus>>,
    preview_cache: Arc<Mutex<PreviewAudioCache>>,
}

impl TtsSpeaker {
    pub fn new() -> Self {
        Self {
            enabled: true,
            state: Arc::new(Mutex::new(TtsState::default())),
            active_gen: Arc::new(AtomicU64::new(0)),
            speaking: Arc::new(AtomicBool::new(false)),
            last_note: Arc::new(Mutex::new(None)),
            preview_status: Arc::new(Mutex::new(VoicePreviewStatus::default())),
            preview_cache: Arc::new(Mutex::new(PreviewAudioCache::default())),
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
            preview_status: Arc::new(Mutex::new(VoicePreviewStatus::default())),
            preview_cache: Arc::new(Mutex::new(PreviewAudioCache::default())),
        }
    }

    pub fn is_speaking(&self) -> bool {
        self.enabled && self.speaking.load(Ordering::Acquire)
    }

    pub fn preview_status(&self) -> VoicePreviewStatus {
        self.preview_status
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default()
    }

    pub fn clear_preview_error(&self) {
        if let Ok(mut s) = self.preview_status.lock() {
            s.error = None;
        }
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
        if let Ok(mut pv) = self.preview_status.lock() {
            pv.active_key = None;
            pv.loading = false;
        }
    }

    fn begin_generation(&self, preview_key: Option<String>, loading: bool) -> (u64, Arc<AtomicBool>) {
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
        if let Ok(mut pv) = self.preview_status.lock() {
            pv.active_key = preview_key;
            pv.loading = loading;
            pv.error = None;
        }
        (my_gen, stop_flag)
    }

    /// Open a streaming sentence-by-sentence TTS queue. Cancels any prior playback first.
    pub fn begin_stream(
        &self,
        opts: TtsVoiceOptions,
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

        let (my_gen, stop_flag) = self.begin_generation(None, false);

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
                    opts,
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
        opts: TtsVoiceOptions,
        on_done: impl Fn() + Send + Sync + 'static,
    ) {
        let clean = sanitize_for_speech(text);
        if !self.enabled || clean.is_empty() {
            return;
        }
        let mut handle = self.begin_stream(opts, on_done);
        handle.send_sentence(clean);
        handle.finish();
    }

    /// Preview an installed Windows SAPI voice offline.
    pub fn preview_windows_voice(
        &self,
        voice_id: String,
        voice_name: String,
        on_update: impl Fn() + Send + Sync + 'static,
    ) {
        if !self.enabled {
            return;
        }
        let key = format!("win:{voice_id}");
        let (my_gen, stop_flag) = self.begin_generation(Some(key), false);
        self.speaking.store(true, Ordering::Release);
        let active_gen = self.active_gen.clone();
        let speaking = self.speaking.clone();
        let preview_status = self.preview_status.clone();
        let on_update: Arc<dyn Fn() + Send + Sync> = Arc::new(on_update);
        on_update();
        let on_update_worker = on_update.clone();
        let sample = if voice_name.trim().is_empty() || voice_id.trim().is_empty() {
            "Hi, this is how I'll read your Screen Assistant answers.".to_owned()
        } else {
            format!("Hi, I'm {voice_name}. This is how I'll read your Screen Assistant answers.")
        };
        if std::thread::Builder::new()
            .name("tts-preview".into())
            .spawn(move || {
                let res = speak_windows_sapi(&sample, &voice_id, &stop_flag);
                if active_gen.load(Ordering::Acquire) == my_gen {
                    speaking.store(false, Ordering::Release);
                    if let Ok(mut pv) = preview_status.lock() {
                        pv.active_key = None;
                        pv.loading = false;
                        if let Err(err) = res {
                            if !stop_flag.load(Ordering::Acquire) {
                                pv.error = Some(err);
                            }
                        }
                    }
                }
                on_update_worker();
            })
            .is_err()
        {
            if self.active_gen.load(Ordering::Acquire) == my_gen {
                self.speaking.store(false, Ordering::Release);
                if let Ok(mut pv) = self.preview_status.lock() {
                    pv.active_key = None;
                    pv.loading = false;
                    pv.error = Some("Could not start voice preview thread.".into());
                }
            }
            on_update();
        }
    }

    /// Preview an ElevenLabs voice using a 0-credit `preview_url` clip when available,
    /// falling back to a short `eleven_flash_v2_5` sample and caching PCM in RAM.
    pub fn preview_elevenlabs_voice(
        &self,
        voice_id: String,
        voice_name: String,
        preview_url: Option<String>,
        cloud_enabled: bool,
        on_update: impl Fn() + Send + Sync + 'static,
    ) {
        if !self.enabled {
            return;
        }
        let resolved_id = effective_elevenlabs_voice_id(&voice_id).to_owned();
        let key = format!("11:{resolved_id}");
        if !cloud_enabled {
            self.stop();
            if let Ok(mut pv) = self.preview_status.lock() {
                pv.error = Some("Turn on Paid cloud AI to preview ElevenLabs voices.".into());
            }
            on_update();
            return;
        }
        let (my_gen, stop_flag) = self.begin_generation(Some(key.clone()), true);
        self.speaking.store(true, Ordering::Release);
        let active_gen = self.active_gen.clone();
        let speaking = self.speaking.clone();
        let preview_status = self.preview_status.clone();
        let preview_cache = self.preview_cache.clone();
        let on_update: Arc<dyn Fn() + Send + Sync> = Arc::new(on_update);
        on_update();
        let on_update_worker = on_update.clone();

        if std::thread::Builder::new()
            .name("tts-preview".into())
            .spawn(move || {
                let clear_loading = || {
                    if active_gen.load(Ordering::Acquire) == my_gen {
                        if let Ok(mut pv) = preview_status.lock() {
                            pv.loading = false;
                        }
                    }
                    on_update_worker();
                };

                let res: Result<(), String> = (|| {
                    if let Some(cached) = preview_cache.lock().ok().and_then(|mut c| c.get(&key)) {
                        clear_loading();
                        let mut player = StreamingPcmPlayer::new(stop_flag.clone(), true);
                        player.push_pcm_24k(&cached)?;
                        player.wait_until_drained();
                        return Ok(());
                    }

                    let mut sample_err: Option<String> = None;
                    if let Some(url) = preview_url.as_deref().filter(|u| is_allowed_elevenlabs_preview_url(u)) {
                        match fetch_and_decode_elevenlabs_preview(url, &stop_flag) {
                            Ok(pcm) => {
                                if !stop_flag.load(Ordering::Acquire) {
                                    if let Ok(mut c) = preview_cache.lock() {
                                        c.insert(key.clone(), pcm.clone());
                                    }
                                    clear_loading();
                                    let mut player = StreamingPcmPlayer::new(stop_flag.clone(), true);
                                    player.push_pcm_24k(&pcm)?;
                                    player.wait_until_drained();
                                }
                                return Ok(());
                            }
                            Err(e) => {
                                if stop_flag.load(Ordering::Acquire) {
                                    return Ok(());
                                }
                                sample_err = Some(e);
                            }
                        }
                    }

                    let Some(api_key) = elevenlabs_key() else {
                        return Err(sample_err.unwrap_or_else(|| {
                            format!("Set {ELEVENLABS_ENV_VAR} to preview ElevenLabs voices.")
                        }));
                    };

                    let display = if voice_name.trim().is_empty() {
                        DEFAULT_ELEVENLABS_VOICE_NAME
                    } else {
                        voice_name.trim()
                    };
                    let phrase = format!(
                        "Hi, I'm {display}. This is how I'll read your Screen Assistant answers."
                    );
                    let mut player = StreamingPcmPlayer::new(stop_flag.clone(), true);
                    let mut captured = Vec::new();
                    let mut first_audio = false;
                    let stream_res = stream_elevenlabs_into_player_with_capture(
                        &api_key,
                        &resolved_id,
                        &phrase,
                        &mut player,
                        &stop_flag,
                        Some(&mut captured),
                        || {
                            if !first_audio {
                                first_audio = true;
                                clear_loading();
                            }
                        },
                    );
                    match stream_res {
                        Ok(()) => {
                            if !stop_flag.load(Ordering::Acquire) && !captured.is_empty() {
                                if let Ok(mut c) = preview_cache.lock() {
                                    c.insert(key.clone(), captured);
                                }
                            }
                            player.wait_until_drained();
                            Ok(())
                        }
                        Err((err, _)) => {
                            player.wait_until_drained();
                            Err(err)
                        }
                    }
                })();

                if active_gen.load(Ordering::Acquire) == my_gen {
                    speaking.store(false, Ordering::Release);
                    if let Ok(mut pv) = preview_status.lock() {
                        pv.active_key = None;
                        pv.loading = false;
                        if let Err(err) = res {
                            if !stop_flag.load(Ordering::Acquire) {
                                pv.error = Some(err);
                            }
                        }
                    }
                }
                on_update_worker();
            })
            .is_err()
        {
            if self.active_gen.load(Ordering::Acquire) == my_gen {
                self.speaking.store(false, Ordering::Release);
                if let Ok(mut pv) = self.preview_status.lock() {
                    pv.active_key = None;
                    pv.loading = false;
                    pv.error = Some("Could not start voice preview thread.".into());
                }
            }
            on_update();
        }
    }

    /// Preview a Gemini Live voice using a short `clientContent` turn and session RAM cache.
    pub fn preview_gemini_live_voice(
        &self,
        api_key: String,
        model: String,
        voice: String,
        on_update: impl Fn() + Send + Sync + 'static,
    ) {
        if !self.enabled {
            return;
        }
        let resolved_voice = crate::gemini_live::effective_live_voice(&voice).to_owned();
        let resolved_model = crate::gemini_live::effective_live_model(&model).to_owned();
        let key = format!("live:{resolved_voice}");
        let cache_key = format!("live:{resolved_model}:{resolved_voice}");
        let (my_gen, stop_flag) = self.begin_generation(Some(key), true);
        self.speaking.store(true, Ordering::Release);
        let active_gen = self.active_gen.clone();
        let speaking = self.speaking.clone();
        let preview_status = self.preview_status.clone();
        let preview_cache = self.preview_cache.clone();
        let on_update: Arc<dyn Fn() + Send + Sync> = Arc::new(on_update);
        on_update();
        let on_update_worker = on_update.clone();

        if std::thread::Builder::new()
            .name("tts-preview".into())
            .spawn(move || {
                let clear_loading = || {
                    if active_gen.load(Ordering::Acquire) == my_gen {
                        if let Ok(mut pv) = preview_status.lock() {
                            pv.loading = false;
                        }
                    }
                    on_update_worker();
                };

                let res: Result<(), String> = (|| {
                    if let Some(cached) = preview_cache.lock().ok().and_then(|mut c| c.get(&cache_key)) {
                        clear_loading();
                        let mut player = StreamingPcmPlayer::new(stop_flag.clone(), true);
                        player.push_pcm_24k(&cached)?;
                        player.wait_until_drained();
                        return Ok(());
                    }

                    let mut player = StreamingPcmPlayer::new(stop_flag.clone(), true);
                    let mut first_audio = false;
                    let pcm = crate::gemini_live::preview_voice_stream(
                        crate::gemini_live::GEMINI_LIVE_WS_URL,
                        &api_key,
                        &resolved_model,
                        &resolved_voice,
                        &stop_flag,
                        |chunk| {
                            if !first_audio {
                                first_audio = true;
                                clear_loading();
                            }
                            player.push_pcm_24k(chunk)
                        },
                    );
                    match pcm {
                        Ok(full_pcm) => {
                            if !stop_flag.load(Ordering::Acquire) && !full_pcm.is_empty() {
                                if let Ok(mut c) = preview_cache.lock() {
                                    c.insert(cache_key.clone(), full_pcm);
                                }
                            }
                            player.wait_until_drained();
                            Ok(())
                        }
                        Err(err) => {
                            player.wait_until_drained();
                            Err(err)
                        }
                    }
                })();

                if active_gen.load(Ordering::Acquire) == my_gen {
                    speaking.store(false, Ordering::Release);
                    if let Ok(mut pv) = preview_status.lock() {
                        pv.active_key = None;
                        pv.loading = false;
                        if let Err(err) = res {
                            if !stop_flag.load(Ordering::Acquire) {
                                pv.error = Some(err);
                            }
                        }
                    }
                }
                on_update_worker();
            })
            .is_err()
        {
            if self.active_gen.load(Ordering::Acquire) == my_gen {
                self.speaking.store(false, Ordering::Release);
                if let Ok(mut pv) = self.preview_status.lock() {
                    pv.active_key = None;
                    pv.loading = false;
                    pv.error = Some("Could not start voice preview thread.".into());
                }
            }
            on_update();
        }
    }
}

impl Drop for TtsSpeaker {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run_tts_stream_worker(
    rx: mpsc::Receiver<String>,
    opts: TtsVoiceOptions,
    stop_flag: &Arc<AtomicBool>,
    last_note: &Arc<Mutex<Option<String>>>,
) {
    let mut try_elevenlabs = opts.use_elevenlabs;
    let eleven_voice = effective_elevenlabs_voice_id(&opts.elevenlabs_voice).to_owned();
    let windows_voice = opts.windows_voice;
    let set_note = |msg: String| {
        if let Ok(mut slot) = last_note.lock() {
            if slot.is_none() {
                *slot = Some(msg);
            }
        }
    };

    let mut eleven_key: Option<String> = None;
    if try_elevenlabs {
        if !opts.cloud_enabled {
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
                        match stream_elevenlabs_into_player(
                            key,
                            &eleven_voice,
                            &sentence,
                            pl,
                            stop_flag,
                        ) {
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
                    if let Err(err) = speak_windows_sapi(&sentence, &windows_voice, stop_flag) {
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

struct TempFileGuard(std::path::PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn fetch_and_decode_elevenlabs_preview(
    url: &str,
    stop_flag: &Arc<AtomicBool>,
) -> Result<Vec<u8>, String> {
    if !is_allowed_elevenlabs_preview_url(url) {
        return Err("Blocked invalid ElevenLabs preview URL.".into());
    }
    if stop_flag.load(Ordering::Acquire) {
        return Err("Preview canceled.".into());
    }
    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout_connect(Duration::from_secs(6))
        .timeout(ELEVENLABS_META_TIMEOUT)
        .try_proxy_from_env(true)
        .build();
    let resp = agent
        .get(url)
        .call()
        .map_err(|_| "Could not download ElevenLabs voice preview.".to_owned())?;
    let mut reader = resp.into_reader().take(MAX_ELEVENLABS_PREVIEW_BYTES + 1);
    let mut raw = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        if stop_flag.load(Ordering::Acquire) {
            return Err("Preview canceled.".into());
        }
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if raw.len() + n > MAX_ELEVENLABS_PREVIEW_BYTES as usize {
                    return Err("ElevenLabs preview sample exceeded 2 MB limit.".into());
                }
                raw.extend_from_slice(&buf[..n]);
            }
            Err(_) => return Err("Failed downloading ElevenLabs preview sample.".into()),
        }
    }
    if raw.len() < 16 {
        return Err("ElevenLabs preview sample was empty.".into());
    }
    let seq = PREVIEW_TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_path = std::env::temp_dir().join(format!(
        "draftr-el-preview-{}-{seq}.mp3",
        std::process::id()
    ));
    let _guard = TempFileGuard(tmp_path.clone());
    std::fs::write(&tmp_path, &raw)
        .map_err(|e| format!("Could not stage audio preview ({e})."))?;
    crate::file_import::decode_audio_to_pcm24k_mono(&tmp_path, stop_flag)
}

static PREVIEW_TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn stream_elevenlabs_into_player(
    key: &str,
    voice_id: &str,
    text: &str,
    player: &mut StreamingPcmPlayer,
    stop_flag: &Arc<AtomicBool>,
) -> Result<(), (String, bool)> {
    stream_elevenlabs_into_player_with_capture(
        key,
        voice_id,
        text,
        player,
        stop_flag,
        None,
        || {},
    )
}

fn stream_elevenlabs_into_player_with_capture(
    key: &str,
    voice_id: &str,
    text: &str,
    player: &mut StreamingPcmPlayer,
    stop_flag: &Arc<AtomicBool>,
    mut capture: Option<&mut Vec<u8>>,
    mut on_first_audio: impl FnMut(),
) -> Result<(), (String, bool)> {
    if stop_flag.load(Ordering::Acquire) {
        return Err(("Spoken reply canceled".into(), false));
    }
    let safe_voice_id = effective_elevenlabs_voice_id(voice_id);
    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout_connect(Duration::from_secs(6))
        .timeout(ELEVENLABS_TIMEOUT)
        .try_proxy_from_env(true)
        .build();
    let url = format!(
        "https://api.elevenlabs.io/v1/text-to-speech/{safe_voice_id}?output_format=pcm_24000"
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
                let first = total_bytes == 0;
                total_bytes = total_bytes.saturating_add(n as u64);
                if total_bytes > MAX_ELEVENLABS_PCM_BYTES {
                    return Err((
                        "ElevenLabs audio exceeded the 6 MB safety limit".into(),
                        total_bytes > n as u64,
                    ));
                }
                if first {
                    on_first_audio();
                }
                if let Some(buf) = capture.as_deref_mut() {
                    let avail = (MAX_ELEVENLABS_PREVIEW_BYTES as usize).saturating_sub(buf.len());
                    if avail > 0 {
                        buf.extend_from_slice(&chunk[..n.min(avail)]);
                    }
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

fn speak_windows_sapi(
    text: &str,
    voice_id: &str,
    stop_flag: &Arc<AtomicBool>,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        imp::speak_windows_sapi(text, voice_id, stop_flag)
    }
    #[cfg(target_os = "macos")]
    {
        mac_tts::speak_windows_sapi(text, voice_id, stop_flag)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (text, voice_id, stop_flag);
        Err("Windows speech is only supported on Windows".into())
    }
}

/// Synthesize spoken audio silently to an in-memory 16 kHz mono `f32` buffer using Windows SAPI
/// or macOS `/usr/bin/say` (used to benchmark local speech recognition models offline).
pub(crate) fn synthesize_sapi_wav_16k(text: &str) -> Result<Vec<f32>, String> {
    #[cfg(windows)]
    {
        imp::synthesize_sapi_wav_16k(text)
    }
    #[cfg(target_os = "macos")]
    {
        mac_tts::synthesize_sapi_wav_16k(text)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = text;
        Err("Speech recognition benchmarking requires Windows SAPI.".into())
    }
}

#[cfg(target_os = "macos")]
mod mac_tts {
    use super::*;
    use std::process::{Command, Stdio};

    pub(super) fn parse_say_voices(output: &str) -> Vec<WindowsVoiceInfo> {
        let mut seen = HashSet::new();
        let mut voices = Vec::new();
        for line in output.lines() {
            let head = line.split('#').next().unwrap_or("").trim();
            if head.is_empty() {
                continue;
            }
            let Some((raw_name, raw_locale)) = head.rsplit_once(char::is_whitespace) else {
                continue;
            };
            let id = raw_name.trim();
            let locale = raw_locale.trim();
            if id.is_empty() || locale.is_empty() || !seen.insert(id.to_owned()) {
                continue;
            }
            voices.push(WindowsVoiceInfo {
                id: id.to_owned(),
                name: format!("{id} ({locale})"),
            });
        }
        voices.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
        voices
    }

    pub(super) fn list_windows_voices() -> Vec<WindowsVoiceInfo> {
        let Ok(out) = Command::new("/usr/bin/say")
            .args(["-v", "?"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
        else {
            return Vec::new();
        };
        if !out.status.success() {
            return Vec::new();
        }
        parse_say_voices(&String::from_utf8_lossy(&out.stdout))
    }

    pub(super) fn speak_windows_sapi(
        text: &str,
        voice_id: &str,
        stop_flag: &Arc<AtomicBool>,
    ) -> Result<(), String> {
        let clean = sanitize_for_speech(text);
        if clean.is_empty() || stop_flag.load(Ordering::Acquire) {
            return Ok(());
        }
        let mut cmd = Command::new("/usr/bin/say");
        let trimmed_voice = voice_id.trim();
        if !trimmed_voice.is_empty() {
            cmd.arg("-v").arg(trimmed_voice);
        }
        let mut child = cmd
            .arg("--")
            .arg(&clean)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("macOS speech could not start: {e}"))?;
        loop {
            if stop_flag.load(Ordering::Acquire) {
                let _ = child.kill();
                let _ = child.wait();
                return Ok(());
            }
            match child.try_wait() {
                Ok(Some(status)) => {
                    if status.success() {
                        return Ok(());
                    }
                    let mut stderr = String::new();
                    if let Some(mut err_pipe) = child.stderr.take() {
                        let _ = err_pipe.read_to_string(&mut stderr);
                    }
                    let tail = stderr.lines().last().unwrap_or("").trim();
                    return Err(if tail.is_empty() {
                        format!("macOS speech exited with status {status}")
                    } else {
                        format!("macOS speech failed: {tail}")
                    });
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(25)),
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("macOS speech monitor error: {e}"));
                }
            }
        }
    }

    pub(super) fn synthesize_sapi_wav_16k(text: &str) -> Result<Vec<f32>, String> {
        static BENCH_SEQ: AtomicU64 = AtomicU64::new(0);
        let clean = sanitize_for_speech(text);
        if clean.is_empty() {
            return Err("Speech benchmark prompt text is empty.".into());
        }
        let seq = BENCH_SEQ.fetch_add(1, Ordering::Relaxed);
        let wav_path =
            std::env::temp_dir().join(format!("draftr-tts-bench-{}-{seq}.wav", std::process::id()));
        let output = Command::new("/usr/bin/say")
            .arg("--data-format=LEI16@16000")
            .arg("--channels=1")
            .arg("-o")
            .arg(&wav_path)
            .arg("--")
            .arg(&clean)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output();
        let decode_res = match output {
            Ok(out) if out.status.success() => crate::file_import::decode_wav_to_16k_mono(&wav_path),
            Ok(out) => {
                let stderr = String::from_utf8_lossy(&out.stderr);
                let tail = stderr.lines().last().unwrap_or("").trim();
                Err(if tail.is_empty() {
                    format!("macOS speech synthesis exited with status {}", out.status)
                } else {
                    format!("macOS speech synthesis failed: {tail}")
                })
            }
            Err(e) => Err(format!("could not run /usr/bin/say: {e}")),
        };
        let _ = std::fs::remove_file(&wav_path);
        let samples = decode_res?;
        if samples.is_empty() {
            return Err("macOS speech synthesis produced empty audio.".into());
        }
        Ok(samples)
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use windows::core::{GUID, PCWSTR, PWSTR};
    use windows::Win32::Foundation::{BOOL, RPC_E_CHANGED_MODE};
    use windows::Win32::Media::Audio::WAVEFORMATEX;
    use windows::Win32::Media::Speech::{
        ISpObjectToken, ISpObjectTokenCategory, ISpStream, ISpVoice, SpObjectTokenCategory,
        SpStream, SpVoice, SPCAT_VOICES, SPF_ASYNC, SPF_IS_NOT_XML, SPF_PURGEBEFORESPEAK,
        SPFM_CREATE_ALWAYS, SPRS_DONE, SPVOICESTATUS,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        COINIT_APARTMENTTHREADED,
    };

    struct CoTaskPwstr(PWSTR);
    impl Drop for CoTaskPwstr {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CoTaskMemFree(Some(self.0 .0.cast())) };
            }
        }
    }

    fn read_pwstr(pw: PWSTR) -> String {
        let guard = CoTaskPwstr(pw);
        if guard.0.is_null() {
            return String::new();
        }
        unsafe { guard.0.to_string() }.unwrap_or_default()
    }

    fn enum_sapi_tokens() -> Result<Vec<(String, String, ISpObjectToken)>, String> {
        let cat: ISpObjectTokenCategory =
            unsafe { CoCreateInstance(&SpObjectTokenCategory, None, CLSCTX_ALL) }
                .map_err(|e| format!("Windows SAPI voice category unavailable: {e}"))?;
        unsafe { cat.SetId(SPCAT_VOICES, BOOL(0)) }
            .map_err(|e| format!("Windows SAPI voice category lookup failed: {e}"))?;
        let en = unsafe { cat.EnumTokens(PCWSTR::null(), PCWSTR::null()) }
            .map_err(|e| format!("Windows SAPI voice enumeration failed: {e}"))?;
        let mut count = 0u32;
        unsafe { en.GetCount(&mut count) }
            .map_err(|e| format!("Windows SAPI voice count failed: {e}"))?;
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for idx in 0..count {
            let Ok(tok) = (unsafe { en.Item(idx) }) else {
                continue;
            };
            let Ok(id_raw) = (unsafe { tok.GetId() }) else {
                continue;
            };
            let id = read_pwstr(id_raw).trim().to_owned();
            if id.is_empty() || !seen.insert(id.clone()) {
                continue;
            }
            let name = unsafe { tok.GetStringValue(PCWSTR::null()) }
                .map(read_pwstr)
                .unwrap_or_default()
                .trim()
                .to_owned();
            let display = if name.is_empty() {
                id.rsplit('\\').next().unwrap_or(&id).to_owned()
            } else {
                name
            };
            out.push((id, display, tok));
        }
        Ok(out)
    }

    pub(super) fn list_windows_voices() -> Vec<WindowsVoiceInfo> {
        let Ok(_com) = ComInitGuard::init_sta() else {
            return Vec::new();
        };
        let Ok(tokens) = enum_sapi_tokens() else {
            return Vec::new();
        };
        let mut out: Vec<WindowsVoiceInfo> = tokens
            .into_iter()
            .map(|(id, name, _)| WindowsVoiceInfo { id, name })
            .collect();
        out.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
        out
    }

    fn find_windows_voice_token(voice_id: &str) -> Option<ISpObjectToken> {
        let needle = voice_id.trim();
        if needle.is_empty() {
            return None;
        }
        let tokens = enum_sapi_tokens().ok()?;
        if let Some((_, _, tok)) = tokens
            .iter()
            .find(|(id, _, _)| id.eq_ignore_ascii_case(needle))
        {
            return Some(tok.clone());
        }
        tokens
            .into_iter()
            .find(|(_, name, _)| name.eq_ignore_ascii_case(needle))
            .map(|(_, _, tok)| tok)
    }

    const SPDFID_WAVE_FORMAT_EX: GUID = GUID::from_u128(0xc31adbae_527f_4ff5_a230_f62bb61ff70c);
    static SYNTH_SEQ: AtomicU64 = AtomicU64::new(0);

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

    pub(super) fn speak_windows_sapi(
        text: &str,
        voice_id: &str,
        stop_flag: &Arc<AtomicBool>,
    ) -> Result<(), String> {
        let _com = ComInitGuard::init_sta()?;
        let voice: ISpVoice = unsafe { CoCreateInstance(&SpVoice, None, CLSCTX_ALL) }
            .map_err(|e| format!("Windows SAPI voice unavailable: {e}"))?;

        if let Some(tok) = find_windows_voice_token(voice_id) {
            let _ = unsafe { voice.SetVoice(&tok) };
        }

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
        let opts = TtsVoiceOptions {
            use_elevenlabs: true,
            cloud_enabled: true,
            windows_voice: String::new(),
            elevenlabs_voice: String::new(),
        };
        tts.speak("Hello world", opts.clone(), || {});
        let mut stream = tts.begin_stream(opts, || {});
        stream.push_delta("First sentence. Second part");
        stream.finish();
        tts.preview_windows_voice("id".into(), "David".into(), || {});
        tts.preview_elevenlabs_voice("EXAVITQu4vr4xnSDxMaL".into(), "Sarah".into(), None, true, || {});
        tts.preview_gemini_live_voice("key".into(), String::new(), "Aoede".into(), || {});
        assert!(!tts.is_speaking());
        assert!(tts.take_note().is_none());
        assert!(tts.preview_status().active_key.is_none());
        tts.stop();
        assert!(!tts.is_speaking());
    }

    #[test]
    fn voice_id_validation_and_elevenlabs_preview_url_allowlist() {
        assert_eq!(validate_windows_voice_id("  ").unwrap(), "");
        assert!(validate_windows_voice_id("bad\0id").is_err());
        assert_eq!(
            validate_windows_voice_id("TTS_MS_EN-US_ZIRA_11.0").unwrap(),
            "TTS_MS_EN-US_ZIRA_11.0"
        );

        assert_eq!(validate_elevenlabs_voice_id("").unwrap(), "");
        assert_eq!(
            validate_elevenlabs_voice_id("  EXAVITQu4vr4xnSDxMaL ").unwrap(),
            "EXAVITQu4vr4xnSDxMaL"
        );
        assert!(validate_elevenlabs_voice_id("../foo?x=1").is_err());
        assert!(validate_elevenlabs_voice_id("bad voice").is_err());
        assert_eq!(effective_elevenlabs_voice_id(""), DEFAULT_ELEVENLABS_VOICE_ID);
        assert_eq!(effective_elevenlabs_voice_id("../bad"), DEFAULT_ELEVENLABS_VOICE_ID);
        assert_eq!(effective_elevenlabs_voice_id("EXAVITQu4vr4xnSDxMaL"), "EXAVITQu4vr4xnSDxMaL");

        assert!(is_allowed_elevenlabs_preview_url(
            "https://storage.googleapis.com/eleven-public-prod/premade/voices/21m00Tcm4TlvDq8ikWAM/preview.mp3"
        ));
        assert!(is_allowed_elevenlabs_preview_url(
            "https://api.elevenlabs.io/v1/samples/abc.mp3"
        ));
        assert!(!is_allowed_elevenlabs_preview_url(
            "http://storage.googleapis.com/eleven-public-prod/x.mp3"
        ));
        assert!(!is_allowed_elevenlabs_preview_url(
            "https://storage.googleapis.com/other-bucket/x.mp3"
        ));
        assert!(!is_allowed_elevenlabs_preview_url(
            "https://storage.googleapis.com@evil.com/eleven-public-prod/x.mp3"
        ));
        assert!(!is_allowed_elevenlabs_preview_url(
            "https://evil.example.com/preview.mp3"
        ));
        assert!(!is_allowed_elevenlabs_preview_url(
            "https://storage.googleapis.com/eleven-public-prod/../secret/x.mp3"
        ));
        assert!(!is_allowed_elevenlabs_preview_url(
            "https://storage.googleapis.com/eleven-public-prod\\x.mp3"
        ));
    }

    #[test]
    fn parse_elevenlabs_voices_json_handles_v1_v2_labels_sorting_and_unsafe_urls() {
        let payload = r#"{
            "voices": [
                {
                    "voice_id": "21m00Tcm4TlvDq8ikWAM",
                    "name": "Rachel",
                    "category": "premade",
                    "labels": {"accent": "american", "gender": "female", "use_case": "narration"},
                    "preview_url": "https://storage.googleapis.com/eleven-public-prod/premade/voices/21m00Tcm4TlvDq8ikWAM/1.mp3"
                },
                {
                    "voice_id": "custom_01",
                    "name": "My Studio Voice",
                    "category": "cloned",
                    "labels": {"gender": "male"},
                    "preview_url": "https://evil.test/steal.mp3"
                },
                {
                    "voice_id": "../bad_id",
                    "name": "Bad",
                    "category": "premade"
                },
                {
                    "voice_id": "custom_01",
                    "name": "Duplicate",
                    "category": "cloned"
                }
            ]
        }"#;
        let voices = parse_elevenlabs_voices_json(payload).unwrap();
        assert_eq!(voices.len(), 2);
        assert_eq!(voices[0].voice_id, "custom_01");
        assert_eq!(voices[0].preview_url, None);
        assert_eq!(voices[1].voice_id, "21m00Tcm4TlvDq8ikWAM");
        assert_eq!(voices[1].descriptor, "american · female · narration");
        assert!(voices[1].preview_url.is_some());
    }

    #[test]
    fn preview_audio_cache_enforces_entry_and_byte_caps() {
        let mut cache = PreviewAudioCache::default();
        for i in 0..20 {
            cache.insert(format!("k{i}"), vec![1u8; 64]);
        }
        assert_eq!(cache.entries.len(), MAX_PREVIEW_CACHE_ENTRIES);
        assert!(cache.get("k0").is_none());
        assert!(cache.get("k19").is_some());

        let mut byte_cache = PreviewAudioCache::default();
        byte_cache.insert("big1".into(), vec![1u8; 5 * 1024 * 1024]);
        byte_cache.insert("big2".into(), vec![2u8; 5 * 1024 * 1024]);
        assert!(byte_cache.total_bytes <= MAX_PREVIEW_CACHE_BYTES);
        assert!(byte_cache.get("big1").is_none());
        assert!(byte_cache.get("big2").is_some());
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn list_windows_voices_returns_valid_sorted_entries() {
        let voices = list_windows_voices();
        assert!(!voices.is_empty(), "expected at least one installed offline voice");
        assert!(voices.iter().all(|v| !v.id.is_empty() && !v.name.is_empty()));
        for pair in voices.windows(2) {
            assert!(pair[0].name.to_ascii_lowercase() <= pair[1].name.to_ascii_lowercase());
        }
    }

    #[cfg(any(windows, target_os = "macos"))]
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
            "synthesized speech WAV should contain non-silent speech"
        );
        let win_prefix = format!("draftr-sbench-{}-", std::process::id());
        let mac_prefix = format!("draftr-tts-bench-{}-", std::process::id());
        let leftovers: Vec<_> = std::fs::read_dir(std::env::temp_dir())
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_str()
                    .is_some_and(|name| name.starts_with(&win_prefix) || name.starts_with(&mac_prefix))
            })
            .collect();
        assert!(
            leftovers.is_empty(),
            "temp speech WAV files must be cleaned up: {leftovers:?}"
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn parse_say_voices_parses_multiword_names_and_dedups() {
        let sample = "\
Albert              en_US    # Hello! My name is Albert.\n\
Bad News            en_US    # Hello! My name is Bad News.\n\
Amélie              fr_CA    # Bonjour! Je m'appelle Amélie.\n\
Bad News            en_GB    # Duplicate id ignored.\n";
        let voices = mac_tts::parse_say_voices(sample);
        assert_eq!(voices.len(), 3);
        assert_eq!(voices[0].id, "Albert");
        assert_eq!(voices[0].name, "Albert (en_US)");
        assert_eq!(voices[1].id, "Amélie");
        assert_eq!(voices[2].id, "Bad News");
        assert_eq!(voices[2].name, "Bad News (en_US)");
    }
}
