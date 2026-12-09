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
pub const DEFAULT_ZONOS_URL: &str = "http://127.0.0.1:1929";
pub const ZONOS_STOCK_VOICE_LABEL: &str = "AmericanFemale";
const ELEVENLABS_MODEL_ID: &str = "eleven_flash_v2_5";
const PCM_24K_SAMPLE_RATE: u32 = 24_000;
const ZONOS_DEFAULT_SAMPLE_RATE: u32 = 44_100;
const ELEVENLABS_TIMEOUT: Duration = Duration::from_secs(15);
const ELEVENLABS_META_TIMEOUT: Duration = Duration::from_secs(12);
const ZONOS_CONNECT_TIMEOUT: Duration = Duration::from_millis(1500);
const ZONOS_PROBE_POLL_TIMEOUT: Duration = Duration::from_millis(150);
const ZONOS_PROBE_OVERALL_TIMEOUT: Duration = Duration::from_secs(3);
const ZONOS_STREAM_POLL_TIMEOUT: Duration = Duration::from_millis(150);
const ZONOS_STREAM_OVERALL_TIMEOUT: Duration = Duration::from_secs(45);
const MAX_SPEECH_CHARS: usize = 1200;
const MAX_ELEVENLABS_PCM_BYTES: u64 = 6 * 1024 * 1024;
const MAX_ZONOS_PCM_BYTES: u64 = 16 * 1024 * 1024;
const MAX_ZONOS_META_BYTES: usize = 512 * 1024;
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

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TtsVoiceOptions {
    pub use_elevenlabs: bool,
    pub use_zonos: bool,
    pub cloud_enabled: bool,
    pub windows_voice: String,
    pub elevenlabs_voice: String,
    pub zonos_url: String,
    pub zonos_voice: String,
    pub zonos_style: crate::storage::ZonosVoiceStyle,
    pub zonos_speed: f32,
    pub idle_unload_secs: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZonosSpeakerInfo {
    pub id: String,
    pub label: String,
    pub original_name: String,
    pub is_default: bool,
    pub has_reference: bool,
    pub has_embedding: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ZonosGenerateParams {
    pub speaker_mode: &'static str,
    pub temperature: f32,
    pub speaking_rate: f32,
    pub loudness: f32,
    pub fmax: f32,
}

impl Default for ZonosGenerateParams {
    fn default() -> Self {
        zonos_generate_params(crate::storage::ZonosVoiceStyle::Natural, 1.0, true, true)
    }
}

pub(crate) fn zonos_generate_params(
    style: crate::storage::ZonosVoiceStyle,
    speed: f32,
    has_reference: bool,
    has_embedding: bool,
) -> ZonosGenerateParams {
    let spd = crate::storage::clamp_zonos_speed(speed);
    let base_rate = 16.2 * spd;
    let ref_or_emb = if has_reference || !has_embedding {
        "reference"
    } else {
        "embedding"
    };
    let emb_or_ref = if has_embedding || !has_reference {
        "embedding"
    } else {
        "reference"
    };
    match style {
        crate::storage::ZonosVoiceStyle::Natural => ZonosGenerateParams {
            speaker_mode: ref_or_emb,
            temperature: 0.78,
            speaking_rate: base_rate.clamp(8.5, 25.0),
            loudness: -18.0,
            fmax: 19_945.0,
        },
        crate::storage::ZonosVoiceStyle::Upbeat => ZonosGenerateParams {
            speaker_mode: ref_or_emb,
            temperature: 0.88,
            speaking_rate: (base_rate + 1.4).clamp(9.0, 26.0),
            loudness: -16.5,
            fmax: 19_945.0,
        },
        crate::storage::ZonosVoiceStyle::Calm => ZonosGenerateParams {
            speaker_mode: emb_or_ref,
            temperature: 0.65,
            speaking_rate: (base_rate - 1.2).clamp(8.0, 23.0),
            loudness: -21.5,
            fmax: 17_765.0,
        },
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ZonosStatus {
    pub reachable: bool,
    pub voice_id: Option<String>,
    pub voice_label: Option<String>,
    pub speakers: Vec<ZonosSpeakerInfo>,
    pub sample_rate: Option<u32>,
    pub detail: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZonosPcmEncoding {
    Float32,
    Pcm16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZonosAudioFormat {
    pub sample_rate: u32,
    pub channels: usize,
    pub encoding: ZonosPcmEncoding,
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

pub fn validate_zonos_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("Zonos server URL cannot be empty.".into());
    }
    if trimmed.len() > 128 || trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("Zonos server URL contains invalid characters.".into());
    }
    let Some(authority) = trimmed.strip_prefix("http://") else {
        return Err("Zonos must run over http://127.0.0.1:<port>.".into());
    };
    if authority.contains('/')
        || authority.contains('?')
        || authority.contains('#')
        || authority.contains('@')
    {
        return Err(
            "Zonos URL must be http://127.0.0.1:<port> with no path or credentials.".into(),
        );
    }
    let Some((host, port_str)) = authority.rsplit_once(':') else {
        return Err(
            "Zonos URL must include a loopback port (for example http://127.0.0.1:1929).".into(),
        );
    };
    if !matches!(host.to_ascii_lowercase().as_str(), "127.0.0.1" | "localhost") {
        return Err("Zonos URL must stay on loopback (127.0.0.1 or localhost).".into());
    }
    let port: u16 = port_str
        .parse()
        .ok()
        .filter(|&p| p > 0)
        .ok_or_else(|| "Zonos port must be between 1 and 65535.".to_owned())?;
    Ok(format!("http://127.0.0.1:{port}"))
}

pub fn validate_optional_zonos_url(raw: &str) -> Result<String, String> {
    if raw.trim().is_empty() {
        return Ok(String::new());
    }
    validate_zonos_url(raw)
}

pub(crate) fn parse_zonos_loopback(raw: &str) -> Result<(String, u16), String> {
    let candidate = if raw.trim().is_empty() {
        DEFAULT_ZONOS_URL
    } else {
        raw
    };
    let clean = validate_zonos_url(candidate)?;
    let port = clean
        .rsplit_once(':')
        .and_then(|(_, p)| p.parse::<u16>().ok())
        .ok_or_else(|| "Invalid Zonos port.".to_owned())?;
    Ok(("127.0.0.1".to_owned(), port))
}

pub fn probe_zonos_server(url: &str, bearer_token: Option<&str>) -> ZonosStatus {
    probe_zonos_server_cancelable(url, bearer_token, None, None)
}

pub(crate) fn probe_zonos_server_cancelable(
    url: &str,
    bearer_token: Option<&str>,
    cancel: Option<&AtomicBool>,
    external_cancel: Option<&Arc<AtomicBool>>,
) -> ZonosStatus {
    let (host, port) = match parse_zonos_loopback(url) {
        Ok(v) => v,
        Err(err) => {
            return ZonosStatus {
                reachable: false,
                detail: err,
                ..Default::default()
            };
        }
    };
    let deadline = std::time::Instant::now() + ZONOS_PROBE_OVERALL_TIMEOUT;
    match zonos_loopback_get(&host, port, "/v2/health", bearer_token, cancel, external_cancel, deadline) {
        Ok((200, _)) => {}
        Ok((code, _)) => {
            return ZonosStatus {
                reachable: false,
                detail: format!("health returned HTTP {code}"),
                ..Default::default()
            };
        }
        Err(err) => {
            return ZonosStatus {
                reachable: false,
                detail: err,
                ..Default::default()
            };
        }
    }
    let speakers = match zonos_loopback_get(
        &host,
        port,
        "/v2/speakers",
        bearer_token,
        cancel,
        external_cancel,
        deadline,
    ) {
        Ok((200, body)) => parse_zonos_speakers_list(&body),
        Ok((_, _)) => Vec::new(),
        Err(err) => {
            return ZonosStatus {
                reachable: false,
                detail: err,
                ..Default::default()
            };
        }
    };
    let (voice_id, voice_label) = match select_zonos_speaker(&speakers, "") {
        Some(sp) => (Some(sp.id.clone()), Some(sp.label.clone())),
        None => (None, None),
    };
    let detail = match voice_label.as_deref() {
        Some(lbl) => format!("Ready ({lbl})"),
        None => "Ready (default voice)".to_owned(),
    };
    ZonosStatus {
        reachable: true,
        voice_id,
        voice_label,
        speakers,
        sample_rate: Some(ZONOS_DEFAULT_SAMPLE_RATE),
        detail,
    }
}

fn normalize_speaker_key(raw: &str) -> String {
    let mut s = raw.trim().rsplit(['/', '\\']).next().unwrap_or("").trim();
    for ext in [".embedding.npy", ".codes.npy", ".mp3", ".wav", ".ogg", ".npy"] {
        if let Some(stripped) = s.strip_suffix(ext) {
            s = stripped;
            break;
        }
    }
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn parse_zonos_speakers_list(body: &str) -> Vec<ZonosSpeakerInfo> {
    let Some(v) = serde_json::from_str::<serde_json::Value>(body).ok() else {
        return Vec::new();
    };
    let Some(speakers) = v["speakers"].as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for sp in speakers {
        let id = sp["id"].as_str().unwrap_or("").trim();
        if id.is_empty() {
            continue;
        }
        let raw_label = sp["label"].as_str().unwrap_or(id).trim();
        let mut label: String = raw_label
            .chars()
            .filter(|c| !c.is_control())
            .take(40)
            .collect();
        if label.is_empty() {
            label = id.chars().filter(|c| !c.is_control()).take(40).collect();
        }
        let original_name = sp["original_name"]
            .as_str()
            .unwrap_or("")
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(80)
            .collect::<String>();
        let modes = sp["speaker_modes"].as_array();
        let has_reference =
            modes.is_some_and(|arr| arr.iter().any(|m| m.as_str() == Some("reference")));
        let has_embedding =
            modes.is_some_and(|arr| arr.iter().any(|m| m.as_str() == Some("embedding")));
        let is_default = sp["is_default"].as_bool() == Some(true);
        out.push(ZonosSpeakerInfo {
            id: id.to_owned(),
            label,
            original_name,
            is_default,
            has_reference,
            has_embedding,
        });
    }
    out
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct SelectedZonosSpeaker<'a> {
    pub speaker: &'a ZonosSpeakerInfo,
    pub fell_back: bool,
}

pub(crate) fn resolve_zonos_speaker<'a>(
    speakers: &'a [ZonosSpeakerInfo],
    requested: &str,
) -> Option<SelectedZonosSpeaker<'a>> {
    let req_trim = requested.trim();
    if !req_trim.is_empty() {
        if let Some(sp) = speakers.iter().find(|sp| sp.id == req_trim) {
            return Some(SelectedZonosSpeaker {
                speaker: sp,
                fell_back: false,
            });
        }
        let req_norm = normalize_speaker_key(req_trim);
        if !req_norm.is_empty() {
            if let Some(sp) = speakers.iter().find(|sp| {
                normalize_speaker_key(&sp.label) == req_norm
                    || normalize_speaker_key(&sp.original_name) == req_norm
            }) {
                return Some(SelectedZonosSpeaker {
                    speaker: sp,
                    fell_back: false,
                });
            }
            if let Some(sp) = speakers.iter().find(|sp| {
                let lbl = normalize_speaker_key(&sp.label);
                let orig = normalize_speaker_key(&sp.original_name);
                lbl.starts_with(&req_norm) || orig.starts_with(&req_norm)
            }) {
                return Some(SelectedZonosSpeaker {
                    speaker: sp,
                    fell_back: false,
                });
            }
        }
    }
    let fallback = speakers
        .iter()
        .find(|sp| {
            sp.label.eq_ignore_ascii_case(ZONOS_STOCK_VOICE_LABEL)
                || sp
                    .original_name
                    .rsplit(['/', '\\'])
                    .next()
                    .is_some_and(|f| f.starts_with(ZONOS_STOCK_VOICE_LABEL))
        })
        .or_else(|| speakers.iter().find(|sp| sp.is_default))
        .or_else(|| speakers.first())?;
    Some(SelectedZonosSpeaker {
        speaker: fallback,
        fell_back: !req_trim.is_empty(),
    })
}

pub(crate) fn select_zonos_speaker<'a>(
    speakers: &'a [ZonosSpeakerInfo],
    requested: &str,
) -> Option<&'a ZonosSpeakerInfo> {
    resolve_zonos_speaker(speakers, requested).map(|sel| sel.speaker)
}

fn align_frame_bytes(bytes: &[u8], frame_bytes: usize, carry: &mut Vec<u8>) -> Vec<u8> {
    let unit = frame_bytes.max(1);
    let mut combined = Vec::with_capacity(carry.len() + bytes.len());
    combined.extend_from_slice(carry);
    carry.clear();
    combined.extend_from_slice(bytes);
    let rem = combined.len() % unit;
    if rem > 0 {
        let split = combined.len() - rem;
        carry.extend_from_slice(&combined[split..]);
        combined.truncate(split);
    }
    combined
}

pub(crate) fn align_f32_frame_bytes(
    bytes: &[u8],
    channels: usize,
    carry: &mut Vec<u8>,
) -> Vec<u8> {
    align_frame_bytes(bytes, 4usize.saturating_mul(channels.max(1)), carry)
}

pub(crate) fn align_i16_frame_bytes(
    bytes: &[u8],
    channels: usize,
    carry: &mut Vec<u8>,
) -> Vec<u8> {
    align_frame_bytes(bytes, 2usize.saturating_mul(channels.max(1)), carry)
}

fn resample_mono_f32_to_interleaved(
    mono: &[f32],
    src_rate: u32,
    dst_rate: u32,
    dst_channels: usize,
) -> Vec<f32> {
    if mono.is_empty() || src_rate == 0 || dst_rate == 0 || dst_channels == 0 {
        return Vec::new();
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

pub(crate) fn resample_pcm_f32_to_f32(
    pcm_le_bytes: &[u8],
    src_rate: u32,
    src_channels: usize,
    dst_rate: u32,
    dst_channels: usize,
) -> Vec<f32> {
    let ch = src_channels.max(1);
    let frame_bytes = 4 * ch;
    let src_frames = pcm_le_bytes.len() / frame_bytes;
    if src_frames == 0 || src_rate == 0 || dst_rate == 0 || dst_channels == 0 {
        return Vec::new();
    }
    let mut mono = Vec::with_capacity(src_frames);
    for frame in pcm_le_bytes.chunks_exact(frame_bytes) {
        let mut sum = 0.0f32;
        for sample_bytes in frame.as_chunks::<4>().0 {
            let s = f32::from_le_bytes(*sample_bytes);
            if s.is_finite() {
                sum += s;
            }
        }
        mono.push((sum / ch as f32).clamp(-1.0, 1.0));
    }
    resample_mono_f32_to_interleaved(&mono, src_rate, dst_rate, dst_channels)
}

fn decode_whole_chunked_body(raw: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < raw.len() {
        let rel_end = raw[pos..].windows(2).position(|w| w == b"\r\n")?;
        let line = std::str::from_utf8(&raw[pos..pos + rel_end]).ok()?;
        let hex_part = line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(hex_part, 16).ok()?;
        pos += rel_end + 2;
        if size == 0 {
            return Some(out);
        }
        let Some(end) = pos.checked_add(size) else {
            return None;
        };
        let Some(next_pos) = end.checked_add(2) else {
            return None;
        };
        if next_pos > raw.len() {
            return None;
        }
        out.extend_from_slice(&raw[pos..end]);
        pos = next_pos;
    }
    None
}

fn zonos_loopback_get(
    host: &str,
    port: u16,
    path: &str,
    bearer_token: Option<&str>,
    cancel: Option<&AtomicBool>,
    external_cancel: Option<&Arc<AtomicBool>>,
    deadline: std::time::Instant,
) -> Result<(u16, String), String> {
    use std::io::Write;
    use std::net::{SocketAddr, TcpStream};

    let is_canceled = || {
        cancel.is_some_and(|c| c.load(Ordering::Acquire))
            || external_cancel.is_some_and(|c| c.load(Ordering::Acquire))
    };
    if is_canceled() {
        return Err("Zonos status check canceled".into());
    }
    let rem = deadline
        .checked_duration_since(std::time::Instant::now())
        .filter(|d| !d.is_zero())
        .ok_or_else(|| "timed out reading Zonos server".to_owned())?;

    let addr: SocketAddr = format!("{host}:{port}")
        .parse()
        .map_err(|_| "Invalid Zonos loopback address.".to_owned())?;
    let mut stream = TcpStream::connect_timeout(&addr, rem.min(ZONOS_CONNECT_TIMEOUT))
        .map_err(|_| "server not running".to_owned())?;
    let _ = stream.set_read_timeout(Some(rem.min(ZONOS_PROBE_POLL_TIMEOUT)));
    let _ = stream.set_write_timeout(Some(rem.min(ZONOS_PROBE_POLL_TIMEOUT)));
    let auth_header = bearer_token
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(|t| format!("Authorization: Bearer {t}\r\n"))
        .unwrap_or_default();
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {host}:{port}\r\n{auth_header}Accept: application/json\r\nConnection: close\r\n\r\n"
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|_| "could not write probe request".to_owned())?;

    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        if is_canceled() {
            return Err("Zonos status check canceled".into());
        }
        let Some(rem) = deadline
            .checked_duration_since(std::time::Instant::now())
            .filter(|d| !d.is_zero())
        else {
            return Err("timed out reading Zonos server".into());
        };
        let _ = stream.set_read_timeout(Some(rem.min(ZONOS_PROBE_POLL_TIMEOUT)));
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if raw.len().saturating_add(n) > MAX_ZONOS_META_BYTES {
                    return Err("Zonos metadata response exceeded 512 KB".into());
                }
                raw.extend_from_slice(&buf[..n]);
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                continue;
            }
            Err(_) => return Err("connection closed while probing Zonos".into()),
        }
    }
    let Some(hdr_end) = raw.windows(4).position(|w| w == b"\r\n\r\n") else {
        return Err("invalid HTTP response from Zonos".into());
    };
    let head = String::from_utf8_lossy(&raw[..hdr_end]);
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or(0);
    let body_raw = &raw[hdr_end + 4..];
    let is_chunked = head.lines().any(|line| {
        line.split_once(':').is_some_and(|(k, v)| {
            k.trim().eq_ignore_ascii_case("transfer-encoding")
                && v.to_ascii_lowercase().contains("chunked")
        })
    });
    let decoded = if is_chunked {
        decode_whole_chunked_body(body_raw)
            .ok_or_else(|| "Zonos sent incomplete chunked metadata".to_owned())?
    } else {
        body_raw.to_vec()
    };
    let body = String::from_utf8_lossy(&decoded).into_owned();
    Ok((status, body))
}

enum ChunkState {
    SizeLine,
    Data(usize),
    DataCrLf,
    Done,
}

fn push_zonos_audio_slice(
    fmt: ZonosAudioFormat,
    bytes: &[u8],
    player: &mut StreamingPcmPlayer,
    total_bytes: &mut u64,
    on_first_audio: &mut impl FnMut(),
) -> Result<(), (String, bool)> {
    if bytes.is_empty() {
        return Ok(());
    }
    let first = *total_bytes == 0;
    *total_bytes = total_bytes.saturating_add(bytes.len() as u64);
    if *total_bytes > MAX_ZONOS_PCM_BYTES {
        return Err((
            "Zonos audio exceeded the 16 MB safety limit".into(),
            !first,
        ));
    }
    if first {
        on_first_audio();
    }
    let res = match fmt.encoding {
        ZonosPcmEncoding::Float32 => player.push_pcm_f32(bytes, fmt.sample_rate, fmt.channels),
        ZonosPcmEncoding::Pcm16 => player.push_pcm_i16(bytes, fmt.sample_rate, fmt.channels),
    };
    res.map_err(|err| (err, !first))
}

fn drain_chunked_audio(
    buf: &mut Vec<u8>,
    state: &mut ChunkState,
    fmt: ZonosAudioFormat,
    player: &mut StreamingPcmPlayer,
    total_bytes: &mut u64,
    on_first_audio: &mut impl FnMut(),
) -> Result<(), (String, bool)> {
    loop {
        match *state {
            ChunkState::Done => {
                buf.clear();
                return Ok(());
            }
            ChunkState::SizeLine => {
                let Some(pos) = buf.windows(2).position(|w| w == b"\r\n") else {
                    if buf.len() > 1024 {
                        return Err((
                            "Zonos chunk header line exceeded 1 KB".to_owned(),
                            *total_bytes > 0,
                        ));
                    }
                    return Ok(());
                };
                let line = std::str::from_utf8(&buf[..pos]).map_err(|_| {
                    ("Zonos sent invalid chunk framing".to_owned(), *total_bytes > 0)
                })?;
                let hex = line.split(';').next().unwrap_or("").trim();
                let size = usize::from_str_radix(hex, 16).map_err(|_| {
                    (
                        "Zonos sent unreadable chunk size".to_owned(),
                        *total_bytes > 0,
                    )
                })?;
                buf.drain(..pos + 2);
                *state = if size == 0 {
                    ChunkState::Done
                } else {
                    ChunkState::Data(size)
                };
            }
            ChunkState::Data(rem) => {
                if buf.is_empty() {
                    return Ok(());
                }
                let take = rem.min(buf.len());
                let slice: Vec<u8> = buf.drain(..take).collect();
                push_zonos_audio_slice(fmt, &slice, player, total_bytes, on_first_audio)?;
                let left = rem - take;
                *state = if left == 0 {
                    ChunkState::DataCrLf
                } else {
                    ChunkState::Data(left)
                };
            }
            ChunkState::DataCrLf => {
                if buf.len() < 2 {
                    return Ok(());
                }
                if &buf[..2] != b"\r\n" {
                    return Err((
                        "Zonos sent malformed chunk terminator".to_owned(),
                        *total_bytes > 0,
                    ));
                }
                buf.drain(..2);
                *state = ChunkState::SizeLine;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn stream_zonos_into_player(
    url: &str,
    bearer_token: Option<&str>,
    stock_voice_id: Option<&str>,
    params: ZonosGenerateParams,
    text: &str,
    player: &mut StreamingPcmPlayer,
    stop_flag: &Arc<AtomicBool>,
    mut on_first_audio: impl FnMut(),
) -> Result<ZonosAudioFormat, (String, bool)> {
    use std::io::Write;
    use std::net::{SocketAddr, TcpStream};

    if stop_flag.load(Ordering::Acquire) {
        return Err(("Spoken reply canceled".into(), false));
    }
    let (host, port) = parse_zonos_loopback(url).map_err(|e| (e, false))?;
    let addr: SocketAddr = format!("{host}:{port}")
        .parse()
        .map_err(|_| ("Invalid Zonos loopback address".to_owned(), false))?;
    let mut stream = TcpStream::connect_timeout(&addr, ZONOS_CONNECT_TIMEOUT)
        .map_err(|_| (format!("Zonos (local) unavailable at http://{host}:{port}"), false))?;
    let _ = stream.set_read_timeout(Some(ZONOS_STREAM_POLL_TIMEOUT));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));

    let mut payload = serde_json::Map::new();
    payload.insert("text".into(), json!(text));
    payload.insert("stream".into(), json!(true));
    payload.insert("language".into(), json!("en_us"));
    payload.insert("temperature".into(), json!(params.temperature));
    payload.insert(
        "condition_values".into(),
        json!({
            "speaking_rate": params.speaking_rate,
            "loudness": params.loudness,
            "fmax": params.fmax,
        }),
    );
    if let Some(id) = stock_voice_id.filter(|s| !s.trim().is_empty()) {
        payload.insert("speaker_embedding_id".into(), json!(id));
        payload.insert("speaker_mode".into(), json!(params.speaker_mode));
    }
    let body_str = serde_json::Value::Object(payload).to_string();
    let auth_header = bearer_token
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(|t| format!("Authorization: Bearer {t}\r\n"))
        .unwrap_or_default();
    let req = format!(
        "POST /v2/generate HTTP/1.1\r\nHost: {host}:{port}\r\n{auth_header}Content-Type: application/json\r\nAccept: audio/pcm, application/octet-stream\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
        body_str.len(),
        body_str
    );
    stream
        .write_all(req.as_bytes())
        .map_err(|_| ("Failed sending request to Zonos".to_owned(), false))?;

    player.reset_stream_carries();
    let started = std::time::Instant::now();
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    let hdr_end = loop {
        if stop_flag.load(Ordering::Acquire) {
            return Ok(ZonosAudioFormat {
                sample_rate: ZONOS_DEFAULT_SAMPLE_RATE,
                channels: 1,
                encoding: ZonosPcmEncoding::Float32,
            });
        }
        if started.elapsed() >= ZONOS_STREAM_OVERALL_TIMEOUT {
            return Err(("Zonos timed out waiting for audio".into(), false));
        }
        match stream.read(&mut buf) {
            Ok(0) => {
                return Err((
                    "Zonos closed the connection before sending audio".into(),
                    false,
                ));
            }
            Ok(n) => {
                raw.extend_from_slice(&buf[..n]);
                if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                    break pos;
                }
                if raw.len() > 32 * 1024 {
                    return Err(("Zonos response headers exceeded 32 KB".into(), false));
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                continue;
            }
            Err(_) => {
                return Err(("Failed reading Zonos response headers".into(), false));
            }
        }
    };

    let head = String::from_utf8_lossy(&raw[..hdr_end]).into_owned();
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or(0);
    if status != 200 {
        return Err((format!("Zonos returned HTTP {status}"), false));
    }

    let mut sample_rate = ZONOS_DEFAULT_SAMPLE_RATE;
    let mut channels = 1usize;
    let mut encoding = ZonosPcmEncoding::Float32;
    let mut is_chunked = false;
    for line in head.lines().skip(1) {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        if key.eq_ignore_ascii_case("x-audio-sample-rate") {
            if let Ok(sr) = val.parse::<u32>() {
                if (8_000..=192_000).contains(&sr) {
                    sample_rate = sr;
                }
            }
        } else if key.eq_ignore_ascii_case("x-audio-channels") {
            if let Ok(ch) = val.parse::<usize>() {
                if (1..=8).contains(&ch) {
                    channels = ch;
                }
            }
        } else if key.eq_ignore_ascii_case("x-audio-format") {
            if val.eq_ignore_ascii_case("pcm16") {
                encoding = ZonosPcmEncoding::Pcm16;
            } else {
                encoding = ZonosPcmEncoding::Float32;
            }
        } else if key.eq_ignore_ascii_case("transfer-encoding")
            && val.to_ascii_lowercase().contains("chunked")
        {
            is_chunked = true;
        }
    }
    let fmt = ZonosAudioFormat {
        sample_rate,
        channels,
        encoding,
    };

    let mut body_buf = raw.split_off(hdr_end + 4);
    let mut total_bytes = 0u64;
    let mut chunk_state = ChunkState::SizeLine;
    if is_chunked {
        drain_chunked_audio(
            &mut body_buf,
            &mut chunk_state,
            fmt,
            player,
            &mut total_bytes,
            &mut on_first_audio,
        )?;
    } else if !body_buf.is_empty() {
        push_zonos_audio_slice(fmt, &body_buf, player, &mut total_bytes, &mut on_first_audio)?;
        body_buf.clear();
    }

    while !matches!(chunk_state, ChunkState::Done) {
        if stop_flag.load(Ordering::Acquire) {
            return Ok(fmt);
        }
        if started.elapsed() >= ZONOS_STREAM_OVERALL_TIMEOUT {
            return Err((
                "Zonos timed out while streaming audio".into(),
                total_bytes > 0,
            ));
        }
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if is_chunked {
                    body_buf.extend_from_slice(&buf[..n]);
                    drain_chunked_audio(
                        &mut body_buf,
                        &mut chunk_state,
                        fmt,
                        player,
                        &mut total_bytes,
                        &mut on_first_audio,
                    )?;
                } else {
                    push_zonos_audio_slice(
                        fmt,
                        &buf[..n],
                        player,
                        &mut total_bytes,
                        &mut on_first_audio,
                    )?;
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                continue;
            }
            Err(_) => {
                if stop_flag.load(Ordering::Acquire) {
                    return Ok(fmt);
                }
                return Err(("Failed while streaming Zonos audio".into(), total_bytes > 0));
            }
        }
    }

    if is_chunked && !matches!(chunk_state, ChunkState::Done) && !stop_flag.load(Ordering::Acquire)
    {
        return Err((
            "Zonos audio stream ended unexpectedly".into(),
            total_bytes > 0,
        ));
    }

    let min_bytes = match encoding {
        ZonosPcmEncoding::Float32 => 4 * channels as u64,
        ZonosPcmEncoding::Pcm16 => 2 * channels as u64,
    };
    if total_bytes < min_bytes && !stop_flag.load(Ordering::Acquire) {
        return Err(("Zonos returned empty audio".into(), false));
    }
    Ok(fmt)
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

/// List installed Windows SAPI5 voices that `ISpVoice::SetVoice` can speak offline.
pub fn list_windows_voices() -> Vec<WindowsVoiceInfo> {
    #[cfg(windows)]
    {
        imp::list_windows_voices()
    }
    #[cfg(not(windows))]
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

pub(crate) fn resample_pcm_i16_to_f32(
    pcm_le_bytes: &[u8],
    src_rate: u32,
    src_channels: usize,
    dst_rate: u32,
    dst_channels: usize,
) -> Vec<f32> {
    let ch = src_channels.max(1);
    let frame_bytes = 2 * ch;
    let src_frames = pcm_le_bytes.len() / frame_bytes;
    if src_frames == 0 || src_rate == 0 || dst_rate == 0 || dst_channels == 0 {
        return Vec::new();
    }
    let mut mono = Vec::with_capacity(src_frames);
    for frame in pcm_le_bytes.chunks_exact(frame_bytes) {
        let mut sum = 0.0f32;
        for pair in frame.as_chunks::<2>().0 {
            sum += i16::from_le_bytes([pair[0], pair[1]]) as f32 / 32768.0;
        }
        mono.push((sum / ch as f32).clamp(-1.0, 1.0));
    }
    resample_mono_f32_to_interleaved(&mono, src_rate, dst_rate, dst_channels)
}

/// Decode mono little-endian 16-bit PCM (`src_rate`), linearly resample to `dst_rate`, and
/// interleave across `dst_channels` in `[-1.0, 1.0]`.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn resample_pcm_i16_mono_to_f32(
    pcm_le_bytes: &[u8],
    src_rate: u32,
    dst_rate: u32,
    dst_channels: usize,
) -> Vec<f32> {
    resample_pcm_i16_to_f32(pcm_le_bytes, src_rate, 1, dst_rate, dst_channels)
}

/// Live streaming PCM output player built over `cpal`.
/// Holds no audio device open before the first chunk arrives and drops `cpal::Stream` on finish/drop.
pub(crate) struct StreamingPcmPlayer {
    enabled: bool,
    stop_flag: Arc<AtomicBool>,
    queue: Arc<Mutex<VecDeque<f32>>>,
    stream: Option<cpal::Stream>,
    dst_rate: u32,
    dst_channels: usize,
    carry_i16: Vec<u8>,
    carry_f32: Vec<u8>,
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
            carry_i16: Vec::with_capacity(4),
            carry_f32: Vec::with_capacity(4),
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
        self.push_pcm_i16(bytes, PCM_24K_SAMPLE_RATE, 1)
    }

    pub(crate) fn push_pcm_i16(
        &mut self,
        bytes: &[u8],
        src_rate: u32,
        src_channels: usize,
    ) -> Result<(), String> {
        if !self.enabled || self.stop_flag.load(Ordering::Acquire) || bytes.is_empty() {
            return Ok(());
        }
        let ch = src_channels.max(1);
        let aligned = align_i16_frame_bytes(bytes, ch, &mut self.carry_i16);
        if aligned.is_empty() {
            return Ok(());
        }
        self.ensure_stream()?;
        let floats = resample_pcm_i16_to_f32(
            &aligned,
            src_rate.max(1),
            ch,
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

    pub(crate) fn reset_stream_carries(&mut self) {
        self.carry_i16.clear();
        self.carry_f32.clear();
    }

    pub(crate) fn push_pcm_f32(
        &mut self,
        bytes: &[u8],
        src_rate: u32,
        src_channels: usize,
    ) -> Result<(), String> {
        if !self.enabled || self.stop_flag.load(Ordering::Acquire) || bytes.is_empty() {
            return Ok(());
        }
        let ch = src_channels.max(1);
        let aligned = align_f32_frame_bytes(bytes, ch, &mut self.carry_f32);
        if aligned.is_empty() {
            return Ok(());
        }
        self.ensure_stream()?;
        let floats = resample_pcm_f32_to_f32(
            &aligned,
            src_rate.max(1),
            ch,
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

#[cfg(test)]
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
        // Keep `speaking` false until the first sentence actually arrives so `Esc` / UI
        // never misclassifies Vision AI "Thinking…" latency as active speech playback.
        self.speaking.store(false, Ordering::Release);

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
                    &speaking,
                    &active_gen,
                    my_gen,
                    &on_done_worker,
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

    /// Preview the selected local Zonos voice (auto-managed on-demand or custom loopback URL).
    pub fn preview_zonos_voice(
        &self,
        zonos_url: String,
        zonos_voice: String,
        zonos_style: crate::storage::ZonosVoiceStyle,
        zonos_speed: f32,
        idle_unload_secs: u64,
        on_update: impl Fn() + Send + Sync + 'static,
    ) {
        if !self.enabled {
            return;
        }
        let key = "zonos:stock".to_owned();
        let (my_gen, stop_flag) = self.begin_generation(Some(key), true);
        self.speaking.store(true, Ordering::Release);
        let active_gen = self.active_gen.clone();
        let speaking = self.speaking.clone();
        let preview_status = self.preview_status.clone();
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
                    let managed = zonos_url.trim().is_empty();
                    let (_managed_ep, url, token, voice_id, has_ref, has_emb) = if managed {
                        let ep = crate::zonos::supervisor()
                            .ensure_ready(idle_unload_secs, Some(&stop_flag))?;
                        let resolved = ep.resolve_speaker(&zonos_voice);
                        let (voice_id, has_ref, has_emb) = if resolved.id.is_some() {
                            (
                                resolved.id.map(str::to_owned),
                                resolved.has_reference,
                                resolved.has_embedding,
                            )
                        } else {
                            let probed = probe_zonos_server_cancelable(
                                &ep.base_url,
                                Some(&ep.access_token),
                                None,
                                Some(&stop_flag),
                            );
                            if let Some(sel) = resolve_zonos_speaker(&probed.speakers, &zonos_voice)
                            {
                                (
                                    Some(sel.speaker.id.clone()),
                                    sel.speaker.has_reference,
                                    sel.speaker.has_embedding,
                                )
                            } else {
                                (probed.voice_id, false, true)
                            }
                        };
                        let u = ep.base_url.clone();
                        let t = ep.access_token.clone();
                        (Some(ep), u, Some(t), voice_id, has_ref, has_emb)
                    } else {
                        let status = probe_zonos_server_cancelable(
                            &zonos_url,
                            None,
                            None,
                            Some(&stop_flag),
                        );
                        if !status.reachable {
                            return Err(status.detail);
                        }
                        let (voice_id, has_ref, has_emb) =
                            if let Some(sel) = resolve_zonos_speaker(&status.speakers, &zonos_voice)
                            {
                                (
                                    Some(sel.speaker.id.clone()),
                                    sel.speaker.has_reference,
                                    sel.speaker.has_embedding,
                                )
                            } else {
                                (status.voice_id, false, true)
                            };
                        (None, zonos_url.clone(), None, voice_id, has_ref, has_emb)
                    };
                    let gen_params =
                        zonos_generate_params(zonos_style, zonos_speed, has_ref, has_emb);
                    let mut player = StreamingPcmPlayer::new(stop_flag.clone(), true);
                    let mut first_audio = false;
                    let phrase = "Hi, I'm Zonos local. This is how I'll read your Screen Assistant answers.";
                    match stream_zonos_into_player(
                        &url,
                        token.as_deref(),
                        voice_id.as_deref(),
                        gen_params,
                        phrase,
                        &mut player,
                        &stop_flag,
                        || {
                            if !first_audio {
                                first_audio = true;
                                clear_loading();
                            }
                        },
                    ) {
                        Ok(_) => {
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
}

impl Drop for TtsSpeaker {
    fn drop(&mut self) {
        self.stop();
    }
}

#[allow(clippy::too_many_arguments)]
fn run_tts_stream_worker(
    rx: mpsc::Receiver<String>,
    opts: TtsVoiceOptions,
    stop_flag: &Arc<AtomicBool>,
    last_note: &Arc<Mutex<Option<String>>>,
    speaking: &Arc<AtomicBool>,
    active_gen: &Arc<AtomicU64>,
    my_gen: u64,
    on_state_change: &Arc<dyn Fn() + Send + Sync>,
) {
    let mut marked_speaking = false;
    let mut try_zonos = opts.use_zonos;
    let mut try_elevenlabs = !try_zonos && opts.use_elevenlabs;
    let eleven_voice = effective_elevenlabs_voice_id(&opts.elevenlabs_voice).to_owned();
    let windows_voice = opts.windows_voice;
    let custom_zonos_url = opts.zonos_url.trim().to_owned();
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

    let mut managed_zonos_ep: Option<crate::zonos::ZonosEndpoint> = None;
    let mut active_zonos_url = String::new();
    let mut active_zonos_token: Option<String> = None;
    let mut zonos_voice_id: Option<String> = None;
    let mut zonos_has_reference = false;
    let mut zonos_has_embedding = true;
    let mut zonos_ready = false;

    let mut player = if try_zonos || try_elevenlabs {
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
                if !marked_speaking && active_gen.load(Ordering::Acquire) == my_gen {
                    speaking.store(true, Ordering::Release);
                    marked_speaking = true;
                    on_state_change();
                }
                if opts.use_zonos {
                    if !try_zonos {
                        continue;
                    }
                    if !zonos_ready {
                        zonos_ready = true;
                        if custom_zonos_url.is_empty() {
                            match crate::zonos::supervisor()
                                .ensure_ready(opts.idle_unload_secs, Some(stop_flag))
                            {
                                Ok(ep) => {
                                    active_zonos_url = ep.base_url.clone();
                                    active_zonos_token = Some(ep.access_token.clone());
                                    let resolved = ep.resolve_speaker(&opts.zonos_voice);
                                    if resolved.id.is_some() {
                                        zonos_voice_id = resolved.id.map(str::to_owned);
                                        zonos_has_reference = resolved.has_reference;
                                        zonos_has_embedding = resolved.has_embedding;
                                        if resolved.fell_back && !stop_flag.load(Ordering::Acquire) {
                                            let fb = resolved.label.unwrap_or("default voice");
                                            set_note(format!(
                                                "Selected Zonos voice was not found — using {fb}."
                                            ));
                                        }
                                    } else {
                                        let probed = probe_zonos_server_cancelable(
                                            &active_zonos_url,
                                            active_zonos_token.as_deref(),
                                            None,
                                            Some(stop_flag),
                                        );
                                        if let Some(sel) = resolve_zonos_speaker(
                                            &probed.speakers,
                                            &opts.zonos_voice,
                                        ) {
                                            zonos_voice_id = Some(sel.speaker.id.clone());
                                            zonos_has_reference = sel.speaker.has_reference;
                                            zonos_has_embedding = sel.speaker.has_embedding;
                                            if sel.fell_back && !stop_flag.load(Ordering::Acquire) {
                                                set_note(format!(
                                                    "Selected Zonos voice was not found — using {}.",
                                                    sel.speaker.label
                                                ));
                                            }
                                        } else {
                                            zonos_voice_id = probed.voice_id;
                                            zonos_has_reference = false;
                                            zonos_has_embedding = true;
                                        }
                                    }
                                    managed_zonos_ep = Some(ep);
                                }
                                Err(err) => {
                                    try_zonos = false;
                                    if let Some(old_pl) = player.take() {
                                        old_pl.wait_until_drained();
                                    }
                                    if !stop_flag.load(Ordering::Acquire) {
                                        set_note(format!("{err} — reply kept as text."));
                                    }
                                    continue;
                                }
                            }
                        } else {
                            let resolved = validate_zonos_url(&custom_zonos_url)
                                .unwrap_or_else(|_| custom_zonos_url.clone());
                            let status = probe_zonos_server_cancelable(
                                &resolved,
                                None,
                                None,
                                Some(stop_flag),
                            );
                            if !status.reachable {
                                try_zonos = false;
                                if let Some(old_pl) = player.take() {
                                    old_pl.wait_until_drained();
                                }
                                if !stop_flag.load(Ordering::Acquire) {
                                    set_note(format!(
                                        "Zonos (local) unavailable at {resolved} — reply kept as text."
                                    ));
                                }
                                continue;
                            }
                            active_zonos_url = resolved;
                            if let Some(sel) =
                                resolve_zonos_speaker(&status.speakers, &opts.zonos_voice)
                            {
                                zonos_voice_id = Some(sel.speaker.id.clone());
                                zonos_has_reference = sel.speaker.has_reference;
                                zonos_has_embedding = sel.speaker.has_embedding;
                                if sel.fell_back && !stop_flag.load(Ordering::Acquire) {
                                    set_note(format!(
                                        "Selected Zonos voice was not found — using {}.",
                                        sel.speaker.label
                                    ));
                                }
                            } else {
                                zonos_voice_id = status.voice_id;
                                zonos_has_reference = false;
                                zonos_has_embedding = true;
                            }
                        }
                    }
                    if let Some(pl) = player.as_mut() {
                        let gen_params = zonos_generate_params(
                            opts.zonos_style,
                            opts.zonos_speed,
                            zonos_has_reference,
                            zonos_has_embedding,
                        );
                        match stream_zonos_into_player(
                            &active_zonos_url,
                            active_zonos_token.as_deref(),
                            zonos_voice_id.as_deref(),
                            gen_params,
                            &sentence,
                            pl,
                            stop_flag,
                            || {},
                        ) {
                            Ok(_) => {}
                            Err((err, _audio_sent)) => {
                                try_zonos = false;
                                managed_zonos_ep = None;
                                if let Some(old_pl) = player.take() {
                                    old_pl.wait_until_drained();
                                }
                                if !stop_flag.load(Ordering::Acquire) {
                                    set_note(format!("{err} — reply kept as text."));
                                }
                            }
                        }
                    }
                    continue;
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
    drop(managed_zonos_ep);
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
        .timeout_write(Duration::from_secs(6))
        .timeout_read(Duration::from_secs(3))
        .try_proxy_from_env(true)
        .build();
    let deadline = std::time::Instant::now() + ELEVENLABS_TIMEOUT;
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
        if std::time::Instant::now() >= deadline {
            return Err((
                "ElevenLabs audio timed out before finishing".into(),
                total_bytes > 0,
            ));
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
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                if stop_flag.load(Ordering::Acquire) {
                    return Ok(());
                }
                if std::time::Instant::now() >= deadline {
                    return Err((
                        "ElevenLabs audio timed out before finishing".into(),
                        total_bytes > 0,
                    ));
                }
                continue;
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
    #[cfg(not(windows))]
    {
        let _ = (text, voice_id, stop_flag);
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
        let seq = SYNTH_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_path = std::env::temp_dir()
            .join(format!("draftr-sbench-{}-{seq}.wav", std::process::id()));
        // Declared before COM + SAPI handles so `_cleanup` drops last after `stream`/`voice` release the file.
        let _cleanup = TempFileGuard(tmp_path.clone());
        let _com = ComInitGuard::init_sta()?;
        let voice: ISpVoice = unsafe { CoCreateInstance(&SpVoice, None, CLSCTX_ALL) }
            .map_err(|e| format!("Windows SAPI voice unavailable: {e}"))?;
        let stream: ISpStream = unsafe { CoCreateInstance(&SpStream, None, CLSCTX_ALL) }
            .map_err(|e| format!("Windows SAPI audio stream unavailable: {e}"))?;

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
            use_zonos: false,
            cloud_enabled: true,
            windows_voice: String::new(),
            elevenlabs_voice: String::new(),
            zonos_url: String::new(),
            zonos_voice: String::new(),
            zonos_style: crate::storage::ZonosVoiceStyle::Natural,
            zonos_speed: 1.0,
            idle_unload_secs: 180,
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

    #[cfg(windows)]
    #[test]
    fn list_windows_voices_returns_valid_sorted_entries() {
        let voices = list_windows_voices();
        assert!(!voices.is_empty(), "expected at least one installed SAPI5 voice on Windows");
        assert!(voices.iter().all(|v| !v.id.is_empty() && !v.name.is_empty()));
        for pair in voices.windows(2) {
            assert!(pair[0].name.to_ascii_lowercase() <= pair[1].name.to_ascii_lowercase());
        }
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

    #[test]
    fn validate_zonos_url_and_optional_url_enforce_loopback_only() {
        assert_eq!(validate_optional_zonos_url("   ").unwrap(), "");
        assert_eq!(
            validate_zonos_url("http://127.0.0.1:1929/").unwrap(),
            "http://127.0.0.1:1929"
        );
        assert_eq!(
            validate_zonos_url("http://localhost:1935").unwrap(),
            "http://127.0.0.1:1935"
        );
        assert_eq!(
            parse_zonos_loopback("").unwrap(),
            ("127.0.0.1".to_owned(), 1929)
        );
        for bad in [
            "",
            "https://127.0.0.1:1929",
            "http://example.com:1929",
            "http://127.0.0.1",
            "http://127.0.0.1:0",
            "http://127.0.0.1:1929/v2",
            "http://user@127.0.0.1:1929",
        ] {
            assert!(validate_zonos_url(bad).is_err(), "expected error for {bad:?}");
        }
        assert!(validate_optional_zonos_url("https://example.invalid:1929").is_err());
    }

    #[test]
    fn align_and_resample_f32_pcm_converts_44100_mono_to_48000_stereo() {
        let mut carry = Vec::new();
        let samples = [0.0f32, 0.5, -0.5, 1.25];
        let mut bytes = Vec::new();
        for s in samples {
            bytes.extend_from_slice(&s.to_le_bytes());
        }
        let p1 = align_f32_frame_bytes(&bytes[..5], 1, &mut carry);
        assert_eq!(p1.len(), 4);
        assert_eq!(carry.len(), 1);
        let p2 = align_f32_frame_bytes(&bytes[5..], 1, &mut carry);
        assert_eq!(p2.len(), 12);
        assert!(carry.is_empty());

        let out = resample_pcm_f32_to_f32(&bytes, 44_100, 1, 48_000, 2);
        assert_eq!(out.len(), 5 * 2);
        assert_eq!(out[0], out[1]);
        assert!(out.iter().all(|v| (-1.0..=1.0).contains(v)));
    }

    #[test]
    fn zonos_probe_stream_bearer_auth_and_cancel_with_mock_loopback_server() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let url = format!("http://127.0.0.1:{port}");
        let expected_token = "secret-zonos-tok";

        let closed_probe = probe_zonos_server("http://127.0.0.1:1", None);
        assert!(!closed_probe.reachable);

        let srv = std::thread::spawn(move || {
            for _ in 0..5 {
                let Ok((mut conn, _)) = listener.accept() else {
                    break;
                };
                let mut req_buf = [0u8; 4096];
                let n = conn.read(&mut req_buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&req_buf[..n]);
                let auth_ok = req
                    .lines()
                    .any(|l| l.eq_ignore_ascii_case("Authorization: Bearer secret-zonos-tok"));
                if !auth_ok {
                    let _ = conn.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 13\r\n\r\nAccess denied");
                    continue;
                }
                if req.starts_with("GET /v2/health ") {
                    let _ = conn.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}");
                } else if req.starts_with("GET /v2/speakers ") {
                    let body = r#"{"speakers":[{"id":"default_abc123","label":"AmericanFemale","original_name":"AmericanFemale.mp3","is_default":true,"speaker_modes":["reference","embedding"]}]}"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = conn.write_all(resp.as_bytes());
                } else if req.starts_with("POST /v2/generate ") {
                    let hdr = "HTTP/1.1 200 OK\r\nContent-Type: audio/pcm\r\nTransfer-Encoding: chunked\r\nX-Audio-Sample-Rate: 44100\r\nX-Audio-Channels: 1\r\nX-Audio-Format: float32\r\n\r\n";
                    let _ = conn.write_all(hdr.as_bytes());
                    let mut pcm = Vec::new();
                    for i in 0..64 {
                        pcm.extend_from_slice(&((i as f32 * 0.01).to_le_bytes()));
                    }
                    let chunk1 = format!("{:x}\r\n", pcm.len());
                    let _ = conn.write_all(chunk1.as_bytes());
                    let _ = conn.write_all(&pcm);
                    let _ = conn.write_all(b"\r\n0\r\n\r\n");
                }
            }
        });

        // Missing token is rejected clearly when server requires Bearer auth.
        let unauth = probe_zonos_server(&url, None);
        assert!(!unauth.reachable);
        assert!(unauth.detail.contains("403"), "got: {:?}", unauth);

        // Matching Bearer token succeeds and picks AmericanFemale.
        let status = probe_zonos_server(&url, Some(expected_token));
        assert!(status.reachable, "expected reachable: {:?}", status);
        assert_eq!(status.voice_id.as_deref(), Some("default_abc123"));
        assert_eq!(status.voice_label.as_deref(), Some("AmericanFemale"));

        let stop = Arc::new(AtomicBool::new(false));
        let mut player = StreamingPcmPlayer::new(stop.clone(), false);
        let mut first_hit = false;
        let fmt = stream_zonos_into_player(
            &url,
            Some(expected_token),
            status.voice_id.as_deref(),
            ZonosGenerateParams::default(),
            "Hello world.",
            &mut player,
            &stop,
            || first_hit = true,
        )
        .unwrap();
        assert!(first_hit);
        assert_eq!(fmt.sample_rate, 44_100);
        assert_eq!(fmt.channels, 1);
        assert_eq!(fmt.encoding, ZonosPcmEncoding::Float32);

        let stop_cancel = Arc::new(AtomicBool::new(false));
        let mut cancel_player = StreamingPcmPlayer::new(stop_cancel.clone(), false);
        let cancel_flag = stop_cancel.clone();
        let cancel_res = stream_zonos_into_player(
            &url,
            Some(expected_token),
            status.voice_id.as_deref(),
            ZonosGenerateParams::default(),
            "Cancel me.",
            &mut cancel_player,
            &stop_cancel,
            move || cancel_flag.store(true, Ordering::Release),
        );
        assert!(cancel_res.is_ok());
        assert!(stop_cancel.load(Ordering::Acquire));

        let speaker = TtsSpeaker::new();
        let done_flag = Arc::new(AtomicBool::new(false));
        let done_cb = done_flag.clone();
        let mut stream = speaker.begin_stream(
            TtsVoiceOptions {
                use_elevenlabs: false,
                use_zonos: true,
                cloud_enabled: false,
                windows_voice: String::new(),
                elevenlabs_voice: String::new(),
                zonos_url: "http://127.0.0.1:1".into(),
                zonos_voice: String::new(),
                zonos_style: crate::storage::ZonosVoiceStyle::Natural,
                zonos_speed: 1.0,
                idle_unload_secs: 180,
            },
            move || done_cb.store(true, Ordering::Release),
        );
        stream.push_delta("Text stays visible.");
        stream.finish();
        for _ in 0..100 {
            if done_flag.load(Ordering::Acquire) {
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        assert!(done_flag.load(Ordering::Acquire));
        let note = speaker.take_note().expect("expected unavailable Zonos note");
        assert!(note.contains("Zonos (local)"), "got: {note}");

        let _ = srv.join();
    }

    #[test]
    fn zonos_chunked_decoder_rejects_premature_eof_and_oversized_size_lines() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        // 1. decode_whole_chunked_body rejects incomplete chunked metadata missing 0\r\n\r\n.
        assert_eq!(decode_whole_chunked_body(b"2\r\nhi\r\n"), None);
        assert_eq!(decode_whole_chunked_body(b"2\r\nhi\r\n0\r\n\r\n").as_deref(), Some(b"hi".as_slice()));

        // 2. stream_zonos_into_player returns Err on premature EOF after sending >= 4 PCM bytes.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let url = format!("http://127.0.0.1:{port}");
        let srv = std::thread::spawn(move || {
            for idx in 0..2 {
                let Ok((mut conn, _)) = listener.accept() else {
                    break;
                };
                let mut req = [0u8; 2048];
                let _ = conn.read(&mut req);
                let hdr = "HTTP/1.1 200 OK\r\nContent-Type: audio/pcm\r\nTransfer-Encoding: chunked\r\nX-Audio-Sample-Rate: 44100\r\nX-Audio-Channels: 1\r\nX-Audio-Format: float32\r\n\r\n";
                let _ = conn.write_all(hdr.as_bytes());
                if idx == 0 {
                    let pcm = 0.25f32.to_le_bytes();
                    let _ = conn.write_all(format!("{:x}\r\n", pcm.len()).as_bytes());
                    let _ = conn.write_all(&pcm);
                    let _ = conn.write_all(b"\r\n");
                    // Intentionally omit terminating 0\r\n\r\n and drop socket.
                } else {
                    let garbage = vec![b'a'; 1200];
                    let _ = conn.write_all(&garbage);
                }
            }
        });

        let stop = Arc::new(AtomicBool::new(false));
        let mut p1 = StreamingPcmPlayer::new(stop.clone(), false);
        let err1 = stream_zonos_into_player(
            &url,
            None,
            None,
            ZonosGenerateParams::default(),
            "Truncated.",
            &mut p1,
            &stop,
            || {},
        )
        .unwrap_err();
        assert!(err1.0.contains("ended unexpectedly"), "got: {err1:?}");
        assert!(err1.1);

        let mut p2 = StreamingPcmPlayer::new(stop.clone(), false);
        let err2 = stream_zonos_into_player(
            &url,
            None,
            None,
            ZonosGenerateParams::default(),
            "Header.",
            &mut p2,
            &stop,
            || {},
        )
        .unwrap_err();
        assert!(err2.0.contains("exceeded 1 KB"), "got: {err2:?}");

        let _ = srv.join();
    }

    #[test]
    fn zonos_speaker_selection_and_generate_params_cover_voices_modes_and_speed() {
        let json_body = r#"{"speakers":[
            {"id":"default_af","label":"AmericanFemale","original_name":"AmericanFemale.mp3","is_default":true,"speaker_modes":["reference","embedding"]},
            {"id":"default_sav","label":"Savannah en American F 1","original_name":"Savannah_en-American_F_1.mp3","is_default":false,"speaker_modes":["reference","embedding"]},
            {"id":"default_emb","label":"EmbeddingOnly","original_name":"EmbeddingOnly.embedding.npy","is_default":false,"speaker_modes":["embedding"]}
        ]}"#;
        let list = parse_zonos_speakers_list(json_body);
        assert_eq!(list.len(), 3);
        assert_eq!(select_zonos_speaker(&list, "").unwrap().id, "default_af");
        assert_eq!(
            select_zonos_speaker(&list, "Savannah_en-American_F_1").unwrap().id,
            "default_sav"
        );
        assert_eq!(
            select_zonos_speaker(&list, "Savannah").unwrap().id,
            "default_sav"
        );
        assert_eq!(
            select_zonos_speaker(&list, "default_emb").unwrap().id,
            "default_emb"
        );
        assert_eq!(
            select_zonos_speaker(&list, "nonexistent").unwrap().id,
            "default_af"
        );

        let nat = zonos_generate_params(crate::storage::ZonosVoiceStyle::Natural, 1.0, true, true);
        assert_eq!(nat.speaker_mode, "reference");
        assert!((nat.temperature - 0.78).abs() < 0.01);
        assert!((nat.speaking_rate - 16.2).abs() < 0.05);

        let up = zonos_generate_params(crate::storage::ZonosVoiceStyle::Upbeat, 1.25, true, true);
        assert_eq!(up.speaker_mode, "reference");
        assert!(up.temperature > nat.temperature);
        assert!(up.speaking_rate > nat.speaking_rate);
        assert!(up.loudness > nat.loudness);

        let calm = zonos_generate_params(crate::storage::ZonosVoiceStyle::Calm, 0.85, true, true);
        assert_eq!(calm.speaker_mode, "embedding");
        assert!(calm.temperature < nat.temperature);
        assert!(calm.speaking_rate < nat.speaking_rate);

        let no_ref = zonos_generate_params(crate::storage::ZonosVoiceStyle::Upbeat, 1.0, false, true);
        assert_eq!(no_ref.speaker_mode, "embedding");
    }

    #[test]
    fn zonos_stream_request_sends_reference_mode_temperature_and_condition_values() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let url = format!("http://127.0.0.1:{port}");
        let (tx, rx) = std::sync::mpsc::channel::<String>();

        let srv = std::thread::spawn(move || {
            if let Ok((mut conn, _)) = listener.accept() {
                let mut req_buf = [0u8; 8192];
                let n = conn.read(&mut req_buf).unwrap_or(0);
                let _ = tx.send(String::from_utf8_lossy(&req_buf[..n]).into_owned());
                let hdr = "HTTP/1.1 200 OK\r\nContent-Type: audio/pcm\r\nTransfer-Encoding: chunked\r\nX-Audio-Sample-Rate: 44100\r\nX-Audio-Channels: 1\r\nX-Audio-Format: float32\r\n\r\n";
                let _ = conn.write_all(hdr.as_bytes());
                let pcm = 0.25f32.to_le_bytes();
                let _ = conn.write_all(format!("{:x}\r\n", pcm.len()).as_bytes());
                let _ = conn.write_all(&pcm);
                let _ = conn.write_all(b"\r\n0\r\n\r\n");
            }
        });

        let stop = Arc::new(AtomicBool::new(false));
        let mut player = StreamingPcmPlayer::new(stop.clone(), false);
        let params = zonos_generate_params(crate::storage::ZonosVoiceStyle::Upbeat, 1.15, true, true);
        let fmt = stream_zonos_into_player(
            &url,
            None,
            Some("default_sav"),
            params,
            "Hello upbeat.",
            &mut player,
            &stop,
            || {},
        )
        .unwrap();
        assert_eq!(fmt.sample_rate, 44_100);

        let raw_req = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let body_str = raw_req.split("\r\n\r\n").nth(1).unwrap();
        let json: serde_json::Value = serde_json::from_str(body_str).unwrap();
        assert_eq!(json["speaker_embedding_id"], "default_sav");
        assert_eq!(json["speaker_mode"], "reference");
        assert!(json["temperature"].as_f64().unwrap() > 0.8);
        assert!(json["condition_values"]["speaking_rate"].as_f64().unwrap() > 18.0);
        assert!(json["condition_values"]["loudness"].as_f64().unwrap() < -15.0);
        assert!(json["condition_values"]["fmax"].as_f64().unwrap() > 18000.0);

        let _ = srv.join();
    }

    #[test]
    fn zonos_probe_cancels_quickly_on_trickling_server_and_respects_mode_and_stereo_pcm16() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        // 1. Trickling /v2/speakers server must abort promptly when cancel is set.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let url = format!("http://127.0.0.1:{port}");
        let srv_stop = Arc::new(AtomicBool::new(false));
        let srv_stop_t = srv_stop.clone();
        let srv = std::thread::spawn(move || {
            for _ in 0..2 {
                let Ok((mut conn, _)) = listener.accept() else {
                    break;
                };
                let mut req = [0u8; 2048];
                let n = conn.read(&mut req).unwrap_or(0);
                let txt = String::from_utf8_lossy(&req[..n]);
                if txt.starts_with("GET /v2/health ") {
                    let _ = conn.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}");
                } else {
                    let _ = conn.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n");
                    while !srv_stop_t.load(Ordering::Acquire) {
                        if conn.write_all(b"X-Slow: 1\r\n").is_err() {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(80));
                    }
                }
            }
        });

        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_bg = cancel.clone();
        let trigger = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(120));
            cancel_bg.store(true, Ordering::Release);
        });
        let t0 = std::time::Instant::now();
        let status = probe_zonos_server_cancelable(&url, None, None, Some(&cancel));
        let elapsed = t0.elapsed();
        assert!(!status.reachable);
        assert!(elapsed < Duration::from_secs(1), "probe stalled too long: {elapsed:?}");
        srv_stop.store(true, Ordering::Release);
        let _ = trigger.join();
        let _ = srv.join();

        // 2. Calm style respects reference-only speakers, and fallback flags missing voices.
        let calm_ref_only = zonos_generate_params(
            crate::storage::ZonosVoiceStyle::Calm,
            1.0,
            true,
            false,
        );
        assert_eq!(calm_ref_only.speaker_mode, "reference");

        let speakers = vec![ZonosSpeakerInfo {
            id: "default_af".into(),
            label: "AmericanFemale".into(),
            original_name: "AmericanFemale.mp3".into(),
            is_default: true,
            has_reference: true,
            has_embedding: true,
        }];
        let fallback = resolve_zonos_speaker(&speakers, "deleted_voice").unwrap();
        assert!(fallback.fell_back);
        assert_eq!(fallback.speaker.id, "default_af");
        let exact = resolve_zonos_speaker(&speakers, "AmericanFemale").unwrap();
        assert!(!exact.fell_back);

        // 3. Stereo 16-bit PCM downmixes 2 channels into mono frames before output interleaving.
        let mut stereo_bytes = Vec::new();
        for (l, r) in [(16_384i16, 0i16), (-16_384i16, 0i16)] {
            stereo_bytes.extend_from_slice(&l.to_le_bytes());
            stereo_bytes.extend_from_slice(&r.to_le_bytes());
        }
        let downmixed = resample_pcm_i16_to_f32(&stereo_bytes, 44_100, 2, 44_100, 1);
        assert_eq!(downmixed.len(), 2);
        assert!((downmixed[0] - 0.25).abs() < 0.01, "got {:?}", downmixed);
        assert!((downmixed[1] + 0.25).abs() < 0.01, "got {:?}", downmixed);
    }

    #[test]
    fn begin_stream_stays_not_speaking_until_first_sentence_arrives() {
        let tts = TtsSpeaker::new();
        let opts = TtsVoiceOptions {
            use_elevenlabs: false,
            use_zonos: false,
            cloud_enabled: false,
            ..Default::default()
        };
        let handle = tts.begin_stream(opts, || {});
        assert!(
            !tts.is_speaking(),
            "begin_stream must stay not speaking while waiting for Vision AI tokens"
        );
        tts.stop();
        drop(handle);
        assert!(!tts.is_speaking());
    }

    #[test]
    fn decode_whole_chunked_body_rejects_usize_overflow_chunk_size() {
        assert_eq!(decode_whole_chunked_body(b"ffffffffffffffff\r\nabc"), None);
        assert_eq!(decode_whole_chunked_body(b"fffffffffffffffe\r\nabc"), None);
    }
}
