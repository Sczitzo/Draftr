//! Local streaming audio/video file decoding (pure-Rust WAV + Windows Media Foundation)
//! and chunked local transcription without loading multi-hour recordings into memory.

use crate::audio::StreamResampler;
use crate::meeting::split_next_quiet_chunk_16k;
use crate::speech::{peak_window_rms, SAMPLE_RATE};
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
pub use crate::meeting::INCOMPLETE_WARNING;

pub fn label_copy(incomplete: bool, text: String) -> String {
    if incomplete && !text.trim().is_empty() {
        format!("{INCOMPLETE_WARNING}\n\n{text}")
    } else {
        text
    }
}

pub fn history_copy(entry: &crate::storage::HistoryEntry, text: &str) -> String {
    label_copy(entry.outcome == "audio file (partial)", text.to_owned())
}

/// Extensions highlighted in the file picker and drag-and-drop hints.
pub const SUPPORTED_EXTENSIONS: &[&str] = &["wav", "mp3", "m4a", "mp4", "flac", "wma", "aac"];

/// Human-readable comma-separated extension list derived from [`SUPPORTED_EXTENSIONS`].
pub fn supported_extensions_display() -> String {
    SUPPORTED_EXTENSIONS
        .iter()
        .map(|ext| format!(".{ext}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Semicolon-separated wildcard glob filter derived from [`SUPPORTED_EXTENSIONS`].
pub fn supported_extensions_glob() -> String {
    SUPPORTED_EXTENSIONS
        .iter()
        .map(|ext| format!("*.{ext}"))
        .collect::<Vec<_>>()
        .join(";")
}

/// Format a duration in seconds concisely for import/status labels (`42s`, `15m 00s`, `1h 05m`).
pub fn format_duration_brief(secs: u64) -> String {
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m {:02}s", secs / 60, secs % 60)
    } else {
        let h = secs / 3600;
        let m = (secs % 3600) / 60;
        let s = secs % 60;
        if s == 0 {
            format!("{h}h {m:02}m")
        } else {
            format!("{h}h {m:02}m {s:02}s")
        }
    }
}

/// Maximum seconds per transcription chunk (matches live meeting chunking).
const IMPORT_CHUNK_SECS: usize = 25;
/// Bounded WAV read frame batch (~4096 frames per read).
const WAV_READ_FRAMES: usize = 4096;
/// Sanity bounds for untrusted audio headers (prevents 1 Hz resampler OOM / 65 KiB block_align DoS).
const MIN_AUDIO_SAMPLE_RATE: u32 = 4_000;
const MAX_AUDIO_SAMPLE_RATE: u32 = 384_000;
const MAX_AUDIO_CHANNELS: usize = 16;
const MAX_WAV_BLOCK_ALIGN: usize = 512;
const MAX_WAV_BATCH_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
enum SampleEncoding {
    Pcm8,
    Pcm16,
    Pcm24,
    Pcm32,
    Float32,
    Float64,
}

fn decode_frames_to_mono(
    bytes: &[u8],
    encoding: SampleEncoding,
    channels: usize,
    frame_bytes: usize,
    mono: &mut Vec<f32>,
) {
    mono.clear();
    if channels == 0 || frame_bytes == 0 {
        return;
    }
    let bps = match encoding {
        SampleEncoding::Pcm8 => 1,
        SampleEncoding::Pcm16 => 2,
        SampleEncoding::Pcm24 => 3,
        SampleEncoding::Pcm32 | SampleEncoding::Float32 => 4,
        SampleEncoding::Float64 => 8,
    };
    if frame_bytes < channels.saturating_mul(bps) {
        return;
    }
    for frame in bytes.chunks_exact(frame_bytes) {
        let mut sum = 0.0f32;
        for ch in 0..channels {
            let off = ch * bps;
            let s = match encoding {
                SampleEncoding::Pcm8 => (frame[off] as f32 - 128.0) / 128.0,
                SampleEncoding::Pcm16 => {
                    i16::from_le_bytes([frame[off], frame[off + 1]]) as f32 / 32768.0
                }
                SampleEncoding::Pcm24 => {
                    let b0 = frame[off] as i32;
                    let b1 = frame[off + 1] as i32;
                    let b2 = (frame[off + 2] as i8) as i32;
                    ((b0 | (b1 << 8) | (b2 << 16)) as f32) / 8_388_608.0
                }
                SampleEncoding::Pcm32 => {
                    i32::from_le_bytes([frame[off], frame[off + 1], frame[off + 2], frame[off + 3]])
                        as f32
                        / 2_147_483_648.0
                }
                SampleEncoding::Float32 => {
                    let v = f32::from_le_bytes([
                        frame[off],
                        frame[off + 1],
                        frame[off + 2],
                        frame[off + 3],
                    ]);
                    if v.is_finite() { v } else { 0.0 }
                }
                SampleEncoding::Float64 => {
                    let v = f64::from_le_bytes([
                        frame[off],
                        frame[off + 1],
                        frame[off + 2],
                        frame[off + 3],
                        frame[off + 4],
                        frame[off + 5],
                        frame[off + 6],
                        frame[off + 7],
                    ]) as f32;
                    if v.is_finite() { v } else { 0.0 }
                }
            };
            sum += s;
        }
        mono.push((sum / channels as f32).clamp(-1.0, 1.0));
    }
}

#[derive(Clone, Debug, Default)]
pub struct FileTranscribeProgress {
    pub progress: f32,
    pub duration_secs: u64,
    pub partial_text: Option<String>,
    pub transcribing_tail: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileTranscribeOutcome {
    pub text: String,
    pub duration_secs: u64,
    pub partial: bool,
    pub cancelled: bool,
}

pub fn is_supported_audio_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .is_some_and(|ext| SUPPORTED_EXTENSIONS.contains(&ext.as_str()))
}

#[derive(Debug)]
enum WavDecodeError {
    UnsupportedTag(String),
    Fatal(String),
}

/// Pure-Rust streaming WAV decoder supporting PCM 8/16/24/32, IEEE float 32/64,
/// and `WAVE_FORMAT_EXTENSIBLE`, resampling incrementally to 16 kHz mono `f32`.
fn decode_wav_stream(
    path: &Path,
    cancel: &AtomicBool,
    mut on_samples: impl FnMut(&[f32], f32, u64) -> Result<(), String>,
) -> Result<u64, WavDecodeError> {
    let file = File::open(path).map_err(|e| WavDecodeError::Fatal(format!("Could not open file: {e}")))?;
    let file_len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mut reader = BufReader::with_capacity(64 * 1024, file);

    let mut riff = [0u8; 12];
    reader
        .read_exact(&mut riff)
        .map_err(|_| WavDecodeError::Fatal("WAV file is truncated or unreadable.".into()))?;
    if &riff[0..4] != b"RIFF" || &riff[8..12] != b"WAVE" {
        return Err(WavDecodeError::UnsupportedTag("Not a RIFF/WAVE container.".into()));
    }

    struct Fmt {
        encoding: SampleEncoding,
        channels: usize,
        sample_rate: u32,
        block_align: usize,
    }

    let mut fmt: Option<Fmt> = None;
    let mut found_data = false;
    let mut total_samples_16k = 0u64;

    loop {
        if cancel.load(Ordering::Acquire) {
            return Err(WavDecodeError::Fatal("Cancelled.".into()));
        }
        let mut chunk_hdr = [0u8; 8];
        match reader.read_exact(&mut chunk_hdr) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(WavDecodeError::Fatal(format!("Could not read WAV chunk: {e}"))),
        }
        let chunk_id = &chunk_hdr[0..4];
        let chunk_size = u32::from_le_bytes([chunk_hdr[4], chunk_hdr[5], chunk_hdr[6], chunk_hdr[7]]) as u64;

        if chunk_id == b"fmt " {
            if chunk_size < 16 || chunk_size > 1024 * 1024 {
                return Err(WavDecodeError::Fatal("Invalid WAV format header.".into()));
            }
            let mut buf = vec![0u8; chunk_size as usize];
            reader
                .read_exact(&mut buf)
                .map_err(|_| WavDecodeError::Fatal("Truncated WAV format header.".into()))?;
            if chunk_size & 1 == 1 {
                let _ = reader.seek(SeekFrom::Current(1));
            }
            let tag = u16::from_le_bytes([buf[0], buf[1]]);
            let channels = u16::from_le_bytes([buf[2], buf[3]]) as usize;
            let sample_rate = u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]);
            let block_align = u16::from_le_bytes([buf[12], buf[13]]) as usize;
            let bits = u16::from_le_bytes([buf[14], buf[15]]);
            if channels == 0
                || channels > MAX_AUDIO_CHANNELS
                || !(MIN_AUDIO_SAMPLE_RATE..=MAX_AUDIO_SAMPLE_RATE).contains(&sample_rate)
                || block_align == 0
                || block_align > MAX_WAV_BLOCK_ALIGN
            {
                return Err(WavDecodeError::Fatal(
                    "WAV header has unsupported channels, sample rate, or frame size.".into(),
                ));
            }
            let eff_tag = if tag == 0xFFFE && buf.len() >= 40 {
                // WAVE_FORMAT_EXTENSIBLE: KSDATAFORMAT_SUBTYPE_PCM (1) or IEEE_FLOAT (3)
                const EXT_TAIL: [u8; 14] = [
                    0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b,
                    0x71,
                ];
                let sub = &buf[24..40];
                if sub[2..16] == EXT_TAIL {
                    u16::from_le_bytes([sub[0], sub[1]])
                } else {
                    0xFFFE
                }
            } else {
                tag
            };
            let encoding = match (eff_tag, bits) {
                (1, 8) => SampleEncoding::Pcm8,
                (1, 16) => SampleEncoding::Pcm16,
                (1, 24) => SampleEncoding::Pcm24,
                (1, 32) => SampleEncoding::Pcm32,
                (3, 32) => SampleEncoding::Float32,
                (3, 64) => SampleEncoding::Float64,
                _ => {
                    return Err(WavDecodeError::UnsupportedTag(format!(
                        "Unsupported WAV format tag {eff_tag} ({bits}-bit)."
                    )));
                }
            };
            let bytes_per_sample = (bits / 8) as usize;
            if block_align < channels.saturating_mul(bytes_per_sample) {
                return Err(WavDecodeError::Fatal("Invalid WAV block alignment.".into()));
            }
            fmt = Some(Fmt {
                encoding,
                channels,
                sample_rate,
                block_align,
            });
        } else if chunk_id == b"data" {
            let Some(ref f) = fmt else {
                return Err(WavDecodeError::Fatal("WAV data chunk appeared before fmt chunk.".into()));
            };
            found_data = true;
            let pos_now = reader.stream_position().unwrap_or(44);
            let avail_bytes = file_len.saturating_sub(pos_now);
            let data_bytes = if chunk_size == 0xFFFF_FFFF && avail_bytes > 0 {
                avail_bytes
            } else {
                chunk_size
            };
            let duration_secs = data_bytes / (f.block_align as u64 * f.sample_rate as u64).max(1);
            let mut remaining = data_bytes;
            let max_frames = (MAX_WAV_BATCH_BYTES / f.block_align).clamp(1, WAV_READ_FRAMES);
            let mut batch_bytes = max_frames * f.block_align;
            if avail_bytes > 0 {
                let avail_capped = avail_bytes.min(batch_bytes as u64) as usize;
                let rounded = avail_capped.div_ceil(f.block_align) * f.block_align;
                batch_bytes = rounded.clamp(f.block_align, batch_bytes);
            }
            let mut raw = vec![0u8; batch_bytes];
            let mut mono = Vec::with_capacity(batch_bytes / f.block_align);
            let mut resampled = Vec::with_capacity(batch_bytes / f.block_align);
            let mut resampler = StreamResampler::new(f.sample_rate, SAMPLE_RATE as u32);

            while remaining >= f.block_align as u64 {
                if cancel.load(Ordering::Acquire) {
                    return Err(WavDecodeError::Fatal("Cancelled.".into()));
                }
                let want = (remaining.min(batch_bytes as u64) as usize / f.block_align) * f.block_align;
                if want == 0 {
                    break;
                }
                let mut filled = 0usize;
                while filled < want {
                    match reader.read(&mut raw[filled..want]) {
                        Ok(0) => break,
                        Ok(n) => filled += n,
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                        Err(e) => {
                            return Err(WavDecodeError::Fatal(format!("Error reading WAV audio: {e}")));
                        }
                    }
                }
                let usable = (filled / f.block_align) * f.block_align;
                if usable == 0 {
                    return Err(WavDecodeError::Fatal("WAV file ended unexpectedly.".into()));
                }
                decode_frames_to_mono(&raw[..usable], f.encoding, f.channels, f.block_align, &mut mono);
                resampled.clear();
                resampler.push(&mono, &mut resampled);
                total_samples_16k += resampled.len() as u64;
                remaining = remaining.saturating_sub(usable as u64);
                let progress = if data_bytes > 0 {
                    ((data_bytes - remaining) as f32 / data_bytes as f32).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                if !resampled.is_empty() {
                    on_samples(&resampled, progress, duration_secs)
                        .map_err(WavDecodeError::Fatal)?;
                }
                if filled < want {
                    return Err(WavDecodeError::Fatal("WAV file ended unexpectedly.".into()));
                }
            }
            break;
        } else {
            let skip = (chunk_size + (chunk_size & 1)) as i64;
            if reader.seek(SeekFrom::Current(skip)).is_err() {
                break;
            }
        }
    }

    if !found_data {
        return Err(WavDecodeError::Fatal("WAV file does not contain an audio data chunk.".into()));
    }
    Ok(total_samples_16k / SAMPLE_RATE as u64)
}

/// Decodes a local WAV file into 16 kHz mono `f32` samples (capped at 30 seconds).
pub(crate) fn decode_wav_to_16k_mono(path: &Path) -> Result<Vec<f32>, String> {
    const MAX_SAMPLES: usize = SAMPLE_RATE * 30;
    const CAP_SENTINEL: &str = "__draftr_wav_cap_reached__";
    let cancel = AtomicBool::new(false);
    let mut out = Vec::new();
    let res = decode_wav_stream(path, &cancel, |chunk, _, _| {
        let remain = MAX_SAMPLES.saturating_sub(out.len());
        if remain > 0 {
            let take = chunk.len().min(remain);
            out.extend_from_slice(&chunk[..take]);
        }
        if out.len() >= MAX_SAMPLES {
            return Err(CAP_SENTINEL.to_owned());
        }
        Ok(())
    });
    match res {
        Ok(_) => Ok(out),
        Err(WavDecodeError::Fatal(msg)) if msg == CAP_SENTINEL => Ok(out),
        Err(WavDecodeError::UnsupportedTag(msg) | WavDecodeError::Fatal(msg)) => Err(msg),
    }
}

fn decode_audio_stream(
    path: &Path,
    cancel: &AtomicBool,
    mut on_samples: impl FnMut(&[f32], f32, u64) -> Result<(), String>,
) -> Result<u64, String> {
    let is_wav = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("wav"));
    if is_wav {
        match decode_wav_stream(path, cancel, &mut on_samples) {
            Ok(secs) => return Ok(secs),
            Err(WavDecodeError::Fatal(msg)) => return Err(msg),
            Err(WavDecodeError::UnsupportedTag(reason)) => {
                #[cfg(windows)]
                {
                    let _ = reason;
                    return win_mf::decode_mf_stream(path, cancel, on_samples);
                }
                #[cfg(not(windows))]
                return Err(reason);
            }
        }
    }
    #[cfg(windows)]
    {
        win_mf::decode_mf_stream(path, cancel, on_samples)
    }
    #[cfg(not(windows))]
    {
        Err("Only WAV files are supported on this platform.".into())
    }
}

/// Decode `path` in bounded streaming chunks and transcribe incrementally using `transcribe_chunk`.
/// Preserves any already-transcribed partial text on cancellation or mid-file read errors.
pub fn transcribe_file_streaming(
    path: &Path,
    cancel: &AtomicBool,
    mut transcribe_chunk: impl FnMut(&[f32]) -> Result<String, String>,
    mut on_progress: impl FnMut(FileTranscribeProgress),
) -> Result<FileTranscribeOutcome, String> {
    let max_chunk_samples = IMPORT_CHUNK_SECS * SAMPLE_RATE;
    let mut carry: Vec<f32> = Vec::with_capacity(max_chunk_samples + SAMPLE_RATE * 2);
    let mut joined = String::new();
    let mut last_duration_secs = 0u64;
    let mut last_progress = 0.0f32;
    let mut last_reported_progress = -1.0f32;
    let mut last_report_at = Instant::now() - Duration::from_secs(1);
    let mut total_samples_16k = 0u64;

    let append_part = |acc: &mut String, part: &str| {
        let trimmed = part.trim();
        if !trimmed.is_empty() {
            if !acc.is_empty() {
                acc.push(' ');
            }
            acc.push_str(trimmed);
        }
    };

    let decode_res = decode_audio_stream(path, cancel, |samples, progress, dur_secs| {
        total_samples_16k += samples.len() as u64;
        last_duration_secs = dur_secs.max(total_samples_16k / SAMPLE_RATE as u64);
        last_progress = progress;
        carry.extend_from_slice(samples);

        while let Some((chunk, _)) = split_next_quiet_chunk_16k(&carry, IMPORT_CHUNK_SECS) {
            if cancel.load(Ordering::Acquire) {
                return Err("Cancelled.".into());
            }
            let cut = chunk.len();
            let chunk_owned = chunk.to_vec();
            carry.drain(..cut);
            let mut text_changed = false;
            if peak_window_rms(&chunk_owned) >= 1e-4 {
                let text = transcribe_chunk(&chunk_owned)?;
                let before_len = joined.len();
                append_part(&mut joined, &text);
                text_changed = joined.len() != before_len;
            }
            let scaled = (last_progress * 0.85).clamp(0.0, 0.85);
            last_reported_progress = scaled;
            last_report_at = Instant::now();
            on_progress(FileTranscribeProgress {
                progress: scaled,
                duration_secs: last_duration_secs,
                partial_text: text_changed.then(|| joined.clone()),
                transcribing_tail: false,
            });
        }
        let scaled = if joined.is_empty() {
            (last_progress * 0.25).clamp(0.0, 0.25)
        } else {
            (last_progress * 0.85).clamp(0.0, 0.85)
        };
        if (scaled - last_reported_progress).abs() >= 0.01
            || last_report_at.elapsed() >= Duration::from_millis(100)
        {
            last_reported_progress = scaled;
            last_report_at = Instant::now();
            on_progress(FileTranscribeProgress {
                progress: scaled,
                duration_secs: last_duration_secs,
                partial_text: None,
                transcribing_tail: false,
            });
        }
        Ok(())
    });

    if let Err(err) = decode_res {
        if cancel.load(Ordering::Acquire) {
            return Ok(FileTranscribeOutcome {
                partial: !joined.is_empty(),
                text: joined,
                duration_secs: last_duration_secs,
                cancelled: true,
            });
        }
        if !joined.is_empty() {
            return Ok(FileTranscribeOutcome {
                text: joined,
                duration_secs: last_duration_secs,
                partial: true,
                cancelled: false,
            });
        }
        return Err(err);
    }

    let decoded_secs = decode_res.unwrap_or(0);
    let final_dur = last_duration_secs.max(decoded_secs).max(total_samples_16k / SAMPLE_RATE as u64);
    if !carry.is_empty() && !cancel.load(Ordering::Acquire) && peak_window_rms(&carry) >= 1e-4 {
        let tail_progress = if joined.is_empty() { 0.35 } else { 0.90 };
        on_progress(FileTranscribeProgress {
            progress: tail_progress,
            duration_secs: final_dur,
            partial_text: None,
            transcribing_tail: true,
        });
        match transcribe_chunk(&carry) {
            Ok(text) => {
                append_part(&mut joined, &text);
            }
            Err(e) => {
                if cancel.load(Ordering::Acquire) {
                    return Ok(FileTranscribeOutcome {
                        partial: !joined.is_empty(),
                        text: joined,
                        duration_secs: final_dur,
                        cancelled: true,
                    });
                }
                if !joined.is_empty() {
                    return Ok(FileTranscribeOutcome {
                        text: joined,
                        duration_secs: final_dur,
                        partial: true,
                        cancelled: false,
                    });
                }
                return Err(e);
            }
        }
    }

    let cancelled = cancel.load(Ordering::Acquire);
    let partial = cancelled && !joined.is_empty();
    Ok(FileTranscribeOutcome {
        text: joined,
        duration_secs: final_dur,
        partial,
        cancelled,
    })
}

#[cfg(windows)]
pub fn pick_audio_file_for_owner(owner_hwnd: Option<isize>) -> Option<PathBuf> {
    win_mf::pick_audio_file_sta(owner_hwnd)
}

#[cfg(not(windows))]
pub fn pick_audio_file_for_owner(_owner_hwnd: Option<isize>) -> Option<PathBuf> {
    None
}

#[cfg(windows)]
pub fn pick_text_file_for_owner(owner_hwnd: Option<isize>) -> Option<PathBuf> {
    win_mf::pick_text_file_sta(owner_hwnd)
}

#[cfg(not(windows))]
pub fn pick_text_file_for_owner(_owner_hwnd: Option<isize>) -> Option<PathBuf> {
    None
}

#[cfg(windows)]
#[allow(dead_code)]
pub fn pick_audio_file() -> Option<PathBuf> {
    win_mf::pick_audio_file_sta(None)
}

#[cfg(not(windows))]
#[allow(dead_code)]
pub fn pick_audio_file() -> Option<PathBuf> {
    None
}

#[cfg(windows)]
pub fn pick_folder(title: &str) -> Option<PathBuf> {
    win_mf::pick_folder_sta(title)
}

#[cfg(not(windows))]
pub fn pick_folder(_title: &str) -> Option<PathBuf> {
    None
}

/// Sanitize a note title into a safe Windows `.md` filename (strips invalid chars/controls,
/// trims trailing dots/spaces, avoids Windows DOS device names, and enforces `.md`).
pub fn sanitize_markdown_filename(title: &str) -> String {
    let mut mapped = String::with_capacity(title.len());
    let mut prev_space = false;
    for ch in title.chars() {
        if ch.is_control()
            || matches!(
                ch,
                '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}'
            )
            || ch.is_whitespace()
        {
            if !prev_space {
                mapped.push(' ');
                prev_space = true;
            }
        } else if matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
            mapped.push('_');
            prev_space = false;
        } else {
            mapped.push(ch);
            prev_space = false;
        }
    }
    let mut stem = mapped.trim_matches(|c: char| c.is_whitespace() || c == '.');
    let lower = stem.to_ascii_lowercase();
    if lower.ends_with(".markdown") {
        stem = &stem[..stem.len() - ".markdown".len()];
    } else if lower.ends_with(".md") {
        stem = &stem[..stem.len() - ".md".len()];
    }
    let stem = stem.trim_matches(|c: char| c.is_whitespace() || c == '.');
    let mut truncated: String = stem.chars().take(80).collect();
    while truncated.ends_with(|c: char| c.is_whitespace() || c == '.') {
        truncated.pop();
    }
    if truncated.is_empty() {
        return "scratchpad-note.md".to_owned();
    }
    let device_head = truncated
        .split('.')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase();
    let is_reserved = matches!(
        device_head.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    if is_reserved {
        format!("_{truncated}.md")
    } else {
        format!("{truncated}.md")
    }
}

#[cfg(windows)]
pub fn save_markdown_file_for_owner(
    suggested_filename: &str,
    owner_hwnd: Option<isize>,
) -> Option<PathBuf> {
    win_mf::save_markdown_file_sta(suggested_filename, owner_hwnd)
}

#[cfg(not(windows))]
pub fn save_markdown_file_for_owner(
    _suggested_filename: &str,
    _owner_hwnd: Option<isize>,
) -> Option<PathBuf> {
    None
}

/// Decode an audio file (e.g. `.mp3` voice preview sample) into 24 kHz mono signed 16-bit LE PCM,
/// capped at 6 MB so remote preview downloads stay bounded.
pub(crate) fn decode_audio_to_pcm24k_mono(path: &Path, cancel: &AtomicBool) -> Result<Vec<u8>, String> {
    const MAX_PCM_BYTES: usize = 6 * 1024 * 1024;
    const CAP_SENTINEL: &str = "__draftr_pcm_cap_reached__";
    #[cfg(windows)]
    {
        let mut pcm = Vec::new();
        let res = win_mf::decode_mf_stream_at_rate(path, 24_000, cancel, |samples, _, _| {
            for &s in samples {
                if pcm.len() + 2 > MAX_PCM_BYTES {
                    return Err(CAP_SENTINEL.to_owned());
                }
                let clamped = if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 };
                let sample = (clamped * 32767.0).round() as i16;
                pcm.extend_from_slice(&sample.to_le_bytes());
            }
            Ok(())
        });
        match res {
            Ok(_) => {}
            Err(e) if e == CAP_SENTINEL => {}
            Err(e) => return Err(e),
        }
        if pcm.len() < 2 {
            return Err("Audio preview decoded to empty audio.".into());
        }
        Ok(pcm)
    }
    #[cfg(not(windows))]
    {
        let _ = (path, cancel);
        Err("Audio preview decoding requires Windows Media Foundation.".into())
    }
}

#[cfg(windows)]
mod win_mf {
    use super::{
        decode_frames_to_mono, supported_extensions_glob, AtomicBool, MAX_AUDIO_CHANNELS,
        MAX_AUDIO_SAMPLE_RATE, MIN_AUDIO_SAMPLE_RATE, Ordering, Path, PathBuf, SampleEncoding,
        StreamResampler, SAMPLE_RATE,
    };
    use libloading::os::windows::{Library as WinLibrary, LOAD_LIBRARY_SEARCH_SYSTEM32};
    use std::ffi::c_void;
    use std::sync::OnceLock;
    use windows::core::{Interface, HSTRING, HRESULT, PCWSTR, PROPVARIANT, PWSTR};
    use windows::Win32::Foundation::{HWND, RPC_E_CHANGED_MODE};
    use windows::Win32::Media::MediaFoundation::{
        IMFMediaBuffer, IMFMediaType, IMFSample, IMFSourceReader, MFAudioFormat_Float,
        MFAudioFormat_PCM, MFMediaType_Audio, MFSTARTUP_NOSOCKET, MF_E_TOPO_CODEC_NOT_FOUND,
        MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND,
        MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_PD_DURATION, MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED,
        MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READERF_ERROR, MF_SOURCE_READER_ALL_STREAMS,
        MF_SOURCE_READER_FIRST_AUDIO_STREAM, MF_SOURCE_READER_MEDIASOURCE, MF_VERSION,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED,
    };
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{
        FileOpenDialog, FileSaveDialog, IFileOpenDialog, IFileSaveDialog, FILEOPENDIALOGOPTIONS,
        FOS_FILEMUSTEXIST, FOS_NOCHANGEDIR, FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST,
        FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
    };

    const MF_MISSING_MSG: &str =
        "Windows Media Foundation is missing on this PC (on Windows N editions, install the Media Feature Pack).";

    type FnMfStartup = unsafe extern "system" fn(u32, u32) -> HRESULT;
    type FnMfShutdown = unsafe extern "system" fn() -> HRESULT;
    type FnMfCreateMediaType = unsafe extern "system" fn(*mut *mut c_void) -> HRESULT;
    type FnMfCreateSourceReaderFromUrl =
        unsafe extern "system" fn(PCWSTR, *mut c_void, *mut *mut c_void) -> HRESULT;

    struct MfApi {
        _mfplat: WinLibrary,
        _mfreadwrite: WinLibrary,
        mf_startup: FnMfStartup,
        mf_shutdown: FnMfShutdown,
        mf_create_media_type: FnMfCreateMediaType,
        mf_create_source_reader_from_url: FnMfCreateSourceReaderFromUrl,
    }

    static MF_API: OnceLock<Result<MfApi, String>> = OnceLock::new();

    impl MfApi {
        fn get() -> Result<&'static Self, String> {
            MF_API.get_or_init(Self::load).as_ref().map_err(Clone::clone)
        }

        fn load() -> Result<Self, String> {
            unsafe {
                let mfplat = WinLibrary::load_with_flags("mfplat.dll", LOAD_LIBRARY_SEARCH_SYSTEM32)
                    .map_err(|_| MF_MISSING_MSG.to_owned())?;
                let mfreadwrite =
                    WinLibrary::load_with_flags("mfreadwrite.dll", LOAD_LIBRARY_SEARCH_SYSTEM32)
                        .map_err(|_| MF_MISSING_MSG.to_owned())?;
                let mf_startup = *mfplat
                    .get::<FnMfStartup>(b"MFStartup\0")
                    .map_err(|_| MF_MISSING_MSG.to_owned())?;
                let mf_shutdown = *mfplat
                    .get::<FnMfShutdown>(b"MFShutdown\0")
                    .map_err(|_| MF_MISSING_MSG.to_owned())?;
                let mf_create_media_type = *mfplat
                    .get::<FnMfCreateMediaType>(b"MFCreateMediaType\0")
                    .map_err(|_| MF_MISSING_MSG.to_owned())?;
                let mf_create_source_reader_from_url = *mfreadwrite
                    .get::<FnMfCreateSourceReaderFromUrl>(b"MFCreateSourceReaderFromURL\0")
                    .map_err(|_| MF_MISSING_MSG.to_owned())?;
                Ok(Self {
                    _mfplat: mfplat,
                    _mfreadwrite: mfreadwrite,
                    mf_startup,
                    mf_shutdown,
                    mf_create_media_type,
                    mf_create_source_reader_from_url,
                })
            }
        }

        fn create_media_type(&self) -> Result<IMFMediaType, String> {
            let mut raw: *mut c_void = std::ptr::null_mut();
            unsafe { (self.mf_create_media_type)(&mut raw) }
                .ok()
                .map_err(format_mf_error)?;
            if raw.is_null() {
                return Err("Could not allocate Media Foundation media type.".into());
            }
            Ok(unsafe { IMFMediaType::from_raw(raw) })
        }

        fn create_source_reader_from_url(&self, url: &HSTRING) -> Result<IMFSourceReader, String> {
            let mut raw: *mut c_void = std::ptr::null_mut();
            unsafe {
                (self.mf_create_source_reader_from_url)(
                    PCWSTR(url.as_ptr()),
                    std::ptr::null_mut(),
                    &mut raw,
                )
            }
            .ok()
            .map_err(format_mf_error)?;
            if raw.is_null() {
                return Err("Could not open audio file with Windows Media Foundation.".into());
            }
            Ok(unsafe { IMFSourceReader::from_raw(raw) })
        }
    }

    struct ComGuard(bool);
    impl ComGuard {
        fn init_mta() -> Result<Self, String> {
            let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            if hr.is_ok() {
                Ok(Self(true))
            } else if hr == RPC_E_CHANGED_MODE {
                Ok(Self(false))
            } else {
                Err(format!("Windows COM initialization failed: {hr:?}"))
            }
        }

        fn init_sta() -> Result<Self, String> {
            let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            if hr.is_ok() {
                Ok(Self(true))
            } else if hr == RPC_E_CHANGED_MODE {
                Ok(Self(false))
            } else {
                Err(format!("Windows COM STA initialization failed: {hr:?}"))
            }
        }
    }
    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    struct MfGuard {
        api: &'static MfApi,
    }
    impl MfGuard {
        fn startup() -> Result<Self, String> {
            let api = MfApi::get()?;
            unsafe { (api.mf_startup)(MF_VERSION, MFSTARTUP_NOSOCKET) }
                .ok()
                .map_err(format_mf_error)?;
            Ok(Self { api })
        }
    }
    impl Drop for MfGuard {
        fn drop(&mut self) {
            let _ = unsafe { (self.api.mf_shutdown)() };
        }
    }

    struct BufferLock<'a>(&'a IMFMediaBuffer);
    impl Drop for BufferLock<'_> {
        fn drop(&mut self) {
            let _ = unsafe { self.0.Unlock() };
        }
    }

    struct CoTaskStr(PWSTR);
    impl Drop for CoTaskStr {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CoTaskMemFree(Some(self.0 .0.cast())) };
            }
        }
    }

    fn format_mf_error(err: windows::core::Error) -> String {
        let code = err.code();
        if code == MF_E_TOPO_CODEC_NOT_FOUND {
            return "Windows does not have a decoder for this audio format (on Windows N editions, install the Media Feature Pack).".into();
        }
        if code.0 as u32 == 0x8007007E {
            return "Windows Media Foundation is missing on this PC (on Windows N editions, install the Media Feature Pack).".into();
        }
        format!("Could not decode this audio file ({err}).")
    }

    #[derive(Clone, Copy)]
    pub(super) struct AudioFormat {
        pub(super) sample_rate: u32,
        pub(super) channels: usize,
        pub(super) bits: u32,
        pub(super) is_float: bool,
    }

    fn read_audio_format(media_type: &IMFMediaType) -> Result<AudioFormat, String> {
        let subtype = unsafe { media_type.GetGUID(&MF_MT_SUBTYPE) }.map_err(format_mf_error)?;
        let is_float = subtype == MFAudioFormat_Float;
        let is_pcm = subtype == MFAudioFormat_PCM;
        if !is_float && !is_pcm {
            return Err("Decoder returned an unsupported PCM format.".into());
        }
        let sample_rate =
            unsafe { media_type.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND) }.map_err(format_mf_error)?;
        let channels =
            unsafe { media_type.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS) }.map_err(format_mf_error)? as usize;
        let bits = unsafe { media_type.GetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE) }
            .unwrap_or(if is_float { 32 } else { 16 });
        if !(MIN_AUDIO_SAMPLE_RATE..=MAX_AUDIO_SAMPLE_RATE).contains(&sample_rate)
            || channels == 0
            || channels > MAX_AUDIO_CHANNELS
        {
            return Err("Audio stream reported unsupported sample rate or channel count.".into());
        }
        let valid_bits = match (is_float, bits) {
            (true, 32 | 64) | (false, 8 | 16 | 24 | 32) => true,
            _ => false,
        };
        if !valid_bits {
            return Err(format!("Decoder returned unsupported {bits}-bit audio format."));
        }
        Ok(AudioFormat {
            sample_rate,
            channels,
            bits,
            is_float,
        })
    }

    fn configure_reader_pcm(api: &MfApi, reader: &IMFSourceReader) -> Result<AudioFormat, String> {
        unsafe {
            reader
                .SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)
                .map_err(format_mf_error)?;
            reader
                .SetStreamSelection(MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32, true)
                .map_err(format_mf_error)?;
        }
        let req_float = api.create_media_type()?;
        unsafe {
            req_float
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)
                .map_err(format_mf_error)?;
            req_float
                .SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float)
                .map_err(format_mf_error)?;
            req_float
                .SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 32)
                .map_err(format_mf_error)?;
        }
        let set_float = unsafe {
            reader.SetCurrentMediaType(
                MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32,
                None,
                &req_float,
            )
        };
        if let Err(float_err) = set_float {
            let req_pcm = api.create_media_type()?;
            unsafe {
                req_pcm
                    .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)
                    .map_err(format_mf_error)?;
                req_pcm
                    .SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)
                    .map_err(format_mf_error)?;
                req_pcm
                    .SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)
                    .map_err(format_mf_error)?;
                reader
                    .SetCurrentMediaType(
                        MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32,
                        None,
                        &req_pcm,
                    )
                    .map_err(|_| format_mf_error(float_err))?;
            }
        }
        let actual = unsafe {
            reader.GetCurrentMediaType(MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32)
        }
        .map_err(format_mf_error)?;
        read_audio_format(&actual)
    }

    fn propvariant_to_i64(pv: &PROPVARIANT) -> Option<i64> {
        const VT_I4: u16 = 3;
        const VT_UI4: u16 = 19;
        const VT_I8: u16 = 20;
        const VT_UI8: u16 = 21;
        let raw = pv.as_raw();
        unsafe {
            match raw.Anonymous.Anonymous.vt {
                VT_I8 => Some(raw.Anonymous.Anonymous.Anonymous.hVal),
                VT_UI8 => i64::try_from(raw.Anonymous.Anonymous.Anonymous.uhVal).ok(),
                VT_I4 => Some(i64::from(raw.Anonymous.Anonymous.Anonymous.lVal)),
                VT_UI4 => Some(i64::from(raw.Anonymous.Anonymous.Anonymous.ulVal)),
                _ => None,
            }
        }
    }

    fn read_duration_100ns(reader: &IMFSourceReader) -> Option<i64> {
        let pv = unsafe {
            reader
                .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
                .ok()?
        };
        propvariant_to_i64(&pv).filter(|&val| val > 0)
    }

    pub(super) fn bytes_to_mono_f32(bytes: &[u8], fmt: AudioFormat, mono: &mut Vec<f32>) {
        let encoding = match (fmt.is_float, fmt.bits) {
            (true, 32) => SampleEncoding::Float32,
            (true, 64) => SampleEncoding::Float64,
            (false, 8) => SampleEncoding::Pcm8,
            (false, 16) => SampleEncoding::Pcm16,
            (false, 24) => SampleEncoding::Pcm24,
            (false, 32) => SampleEncoding::Pcm32,
            _ => {
                mono.clear();
                return;
            }
        };
        let bps = (fmt.bits / 8) as usize;
        let frame_bytes = fmt.channels.saturating_mul(bps);
        decode_frames_to_mono(bytes, encoding, fmt.channels, frame_bytes, mono);
    }

    pub(super) fn decode_mf_stream(
        path: &Path,
        cancel: &AtomicBool,
        on_samples: impl FnMut(&[f32], f32, u64) -> Result<(), String>,
    ) -> Result<u64, String> {
        decode_mf_stream_at_rate(path, SAMPLE_RATE as u32, cancel, on_samples)
    }

    pub(super) fn decode_mf_stream_at_rate(
        path: &Path,
        target_rate: u32,
        cancel: &AtomicBool,
        mut on_samples: impl FnMut(&[f32], f32, u64) -> Result<(), String>,
    ) -> Result<u64, String> {
        let target_rate = target_rate.max(1);
        let _com = ComGuard::init_mta()?;
        let mf = MfGuard::startup()?;
        let url = HSTRING::from(path.as_os_str());
        let mut total_samples_out = 0u64;

        {
            let reader = mf.api.create_source_reader_from_url(&url)?;
            let mut fmt = configure_reader_pcm(mf.api, &reader)?;
            let duration_100ns = read_duration_100ns(&reader);
            let duration_secs_est = duration_100ns
                .map(|d| (d.max(0) as u64) / 10_000_000)
                .unwrap_or(0);
            let mut resampler = StreamResampler::new(fmt.sample_rate, target_rate);
            let mut mono = Vec::with_capacity(8192);
            let mut resampled = Vec::with_capacity(8192);

            loop {
                if cancel.load(Ordering::Acquire) {
                    return Err("Cancelled.".into());
                }
                let mut flags = 0u32;
                let mut timestamp = 0i64;
                let mut sample: Option<IMFSample> = None;
                unsafe {
                    reader
                        .ReadSample(
                            MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32,
                            0,
                            None,
                            Some(&mut flags),
                            Some(&mut timestamp),
                            Some(&mut sample),
                        )
                        .map_err(format_mf_error)?;
                }
                if (flags & MF_SOURCE_READERF_ERROR.0 as u32) != 0 {
                    return Err("Audio decoding failed partway through the file.".into());
                }
                if (flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32) != 0 {
                    let actual = unsafe {
                        reader.GetCurrentMediaType(MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32)
                    }
                    .map_err(format_mf_error)?;
                    fmt = read_audio_format(&actual)?;
                    resampler = StreamResampler::new(fmt.sample_rate, target_rate);
                }
                if let Some(sample) = sample {
                    let buffer =
                        unsafe { sample.ConvertToContiguousBuffer() }.map_err(format_mf_error)?;
                    let mut ptr = std::ptr::null_mut();
                    let mut cur_len = 0u32;
                    unsafe { buffer.Lock(&mut ptr, None, Some(&mut cur_len)) }
                        .map_err(format_mf_error)?;
                    let _lock = BufferLock(&buffer);
                    if !ptr.is_null() && cur_len > 0 {
                        let bytes = unsafe { std::slice::from_raw_parts(ptr, cur_len as usize) };
                        bytes_to_mono_f32(bytes, fmt, &mut mono);
                    } else {
                        mono.clear();
                    }
                    drop(_lock);

                    if !mono.is_empty() {
                        resampled.clear();
                        resampler.push(&mono, &mut resampled);
                        total_samples_out += resampled.len() as u64;
                        let dur_secs =
                            duration_secs_est.max(total_samples_out / target_rate as u64);
                        let progress = match duration_100ns {
                            Some(total) if total > 0 && timestamp >= 0 => {
                                (timestamp as f32 / total as f32).clamp(0.0, 1.0)
                            }
                            _ => 0.0,
                        };
                        if !resampled.is_empty() {
                            on_samples(&resampled, progress, dur_secs)?;
                        }
                    }
                }
                if (flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                    break;
                }
            }
        }

        Ok(total_samples_out / target_rate as u64)
    }

    fn show_open_dialog_sta(
        extra_opts: FILEOPENDIALOGOPTIONS,
        title: &str,
        filters: &[COMDLG_FILTERSPEC],
        owner_hwnd: Option<isize>,
    ) -> Option<PathBuf> {
        let _com = ComGuard::init_sta().ok()?;
        let dialog: IFileOpenDialog =
            unsafe { CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) }.ok()?;
        let opts = unsafe { dialog.GetOptions() }.ok()?;
        unsafe {
            dialog
                .SetOptions(opts | extra_opts | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR)
                .ok()?;
            if !filters.is_empty() {
                let _ = dialog.SetFileTypes(filters);
                let _ = dialog.SetFileTypeIndex(1);
            }
            let _ = dialog.SetTitle(&HSTRING::from(title));
        }
        let show_res = unsafe {
            match owner_hwnd.filter(|&h| h != 0) {
                Some(h) => dialog.Show(HWND(h as *mut c_void)),
                None => dialog.Show(None),
            }
        };
        if show_res.is_err() {
            return None;
        }
        let item = unsafe { dialog.GetResult() }.ok()?;
        let raw_path = unsafe { item.GetDisplayName(SIGDN_FILESYSPATH) }.ok()?;
        let _guard = CoTaskStr(raw_path);
        if raw_path.is_null() {
            return None;
        }
        let len = (0..32768)
            .position(|i| unsafe { *raw_path.0.add(i) } == 0)
            .unwrap_or(0);
        let slice = unsafe { std::slice::from_raw_parts(raw_path.0, len) };
        Some(PathBuf::from(String::from_utf16_lossy(slice)))
    }

    fn pick_filtered_file_sta(
        title: &str,
        filter_label: &str,
        filter_glob: &str,
        owner_hwnd: Option<isize>,
    ) -> Option<PathBuf> {
        let name1: Vec<u16> = filter_label
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let spec1: Vec<u16> = filter_glob
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let name2: Vec<u16> = "All files"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let spec2: Vec<u16> = "*.*".encode_utf16().chain(std::iter::once(0)).collect();
        let filters = [
            COMDLG_FILTERSPEC {
                pszName: PCWSTR(name1.as_ptr()),
                pszSpec: PCWSTR(spec1.as_ptr()),
            },
            COMDLG_FILTERSPEC {
                pszName: PCWSTR(name2.as_ptr()),
                pszSpec: PCWSTR(spec2.as_ptr()),
            },
        ];
        show_open_dialog_sta(FOS_FILEMUSTEXIST, title, &filters, owner_hwnd)
    }

    pub(super) fn pick_audio_file_sta(owner_hwnd: Option<isize>) -> Option<PathBuf> {
        pick_filtered_file_sta(
            "Open audio file to transcribe",
            "Audio & Video files",
            &supported_extensions_glob(),
            owner_hwnd,
        )
    }

    pub(super) fn pick_text_file_sta(owner_hwnd: Option<isize>) -> Option<PathBuf> {
        pick_filtered_file_sta(
            "Select Toolbox Markdown or Text File",
            "Markdown & Text files",
            "*.md;*.markdown;*.txt",
            owner_hwnd,
        )
    }

    pub(super) fn pick_folder_sta(title: &str) -> Option<PathBuf> {
        show_open_dialog_sta(FOS_PICKFOLDERS, title, &[], None)
    }

    pub(super) fn save_markdown_file_sta(
        suggested_filename: &str,
        owner_hwnd: Option<isize>,
    ) -> Option<PathBuf> {
        let _com = ComGuard::init_sta().ok()?;
        let dialog: IFileSaveDialog =
            unsafe { CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER) }.ok()?;
        let name1: Vec<u16> = "Markdown files"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let spec1: Vec<u16> = "*.md".encode_utf16().chain(std::iter::once(0)).collect();
        let name2: Vec<u16> = "All files"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let spec2: Vec<u16> = "*.*".encode_utf16().chain(std::iter::once(0)).collect();
        let filters = [
            COMDLG_FILTERSPEC {
                pszName: PCWSTR(name1.as_ptr()),
                pszSpec: PCWSTR(spec1.as_ptr()),
            },
            COMDLG_FILTERSPEC {
                pszName: PCWSTR(name2.as_ptr()),
                pszSpec: PCWSTR(spec2.as_ptr()),
            },
        ];
        let opts = unsafe { dialog.GetOptions() }.ok()?;
        unsafe {
            dialog
                .SetOptions(opts | FOS_OVERWRITEPROMPT | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR)
                .ok()?;
            let _ = dialog.SetFileTypes(&filters);
            let _ = dialog.SetFileTypeIndex(1);
            let _ = dialog.SetDefaultExtension(&HSTRING::from("md"));
            let _ = dialog.SetFileName(&HSTRING::from(suggested_filename));
            let _ = dialog.SetTitle(&HSTRING::from("Export Scratchpad note as Markdown"));
        }
        let show_res = unsafe {
            match owner_hwnd.filter(|&h| h != 0) {
                Some(h) => dialog.Show(HWND(h as *mut c_void)),
                None => dialog.Show(None),
            }
        };
        if show_res.is_err() {
            return None;
        }
        let item = unsafe { dialog.GetResult() }.ok()?;
        let raw_path = unsafe { item.GetDisplayName(SIGDN_FILESYSPATH) }.ok()?;
        let _guard = CoTaskStr(raw_path);
        if raw_path.is_null() {
            return None;
        }
        let len = (0..32768)
            .position(|i| unsafe { *raw_path.0.add(i) } == 0)
            .unwrap_or(0);
        let slice = unsafe { std::slice::from_raw_parts(raw_path.0, len) };
        Some(PathBuf::from(String::from_utf16_lossy(slice)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    fn temp_wav_path(name: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!("draftr_test_{}_{}.wav", std::process::id(), name));
        p
    }

    struct TempFileGuard(PathBuf);
    impl Drop for TempFileGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn write_wav_bytes(
        path: &Path,
        tag: u16,
        channels: u16,
        sample_rate: u32,
        bits: u16,
        extra_chunk: Option<(&[u8; 4], &[u8])>,
        data: &[u8],
    ) {
        let block_align = channels * (bits / 8);
        let byte_rate = sample_rate * block_align as u32;
        let mut body = Vec::new();
        body.extend_from_slice(b"WAVE");
        if let Some((id, payload)) = extra_chunk {
            body.extend_from_slice(id);
            body.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            body.extend_from_slice(payload);
            if payload.len() & 1 == 1 {
                body.push(0);
            }
        }
        body.extend_from_slice(b"fmt ");
        body.extend_from_slice(&16u32.to_le_bytes());
        body.extend_from_slice(&tag.to_le_bytes());
        body.extend_from_slice(&channels.to_le_bytes());
        body.extend_from_slice(&sample_rate.to_le_bytes());
        body.extend_from_slice(&byte_rate.to_le_bytes());
        body.extend_from_slice(&block_align.to_le_bytes());
        body.extend_from_slice(&bits.to_le_bytes());
        body.extend_from_slice(b"data");
        body.extend_from_slice(&(data.len() as u32).to_le_bytes());
        body.extend_from_slice(data);
        let mut full = Vec::with_capacity(8 + body.len());
        full.extend_from_slice(b"RIFF");
        full.extend_from_slice(&(body.len() as u32).to_le_bytes());
        full.extend_from_slice(&body);
        std::fs::write(path, full).unwrap();
    }

    #[test]
    fn supported_extensions_match_case_insensitively() {
        assert!(is_supported_audio_path(Path::new("clip.WAV")));
        assert!(is_supported_audio_path(Path::new("call.m4a")));
        assert!(is_supported_audio_path(Path::new("video.Mp4")));
        assert!(is_supported_audio_path(Path::new("song.flac")));
        assert!(!is_supported_audio_path(Path::new("notes.txt")));
    }

    #[test]
    fn streaming_wav_decodes_pcm_and_float_stereo_and_resamples_with_extra_chunks() {
        let path = temp_wav_path("pcm16_48k_stereo");
        let _guard = TempFileGuard(path.clone());
        // 48 kHz stereo 16-bit PCM for 0.5 s (24,000 frames) with odd-length JUNK chunk.
        let mut data = Vec::with_capacity(24_000 * 4);
        for i in 0..24_000 {
            let v = ((i as f32 / 48.0).sin() * 0.4 * 32767.0) as i16;
            data.extend_from_slice(&v.to_le_bytes());
            data.extend_from_slice(&v.to_le_bytes());
        }
        write_wav_bytes(&path, 1, 2, 48_000, 16, Some((b"JUNK", b"odd")), &data);

        let cancel = AtomicBool::new(false);
        let mut all = Vec::new();
        let secs = decode_wav_stream(&path, &cancel, |s, _p, _d| {
            all.extend_from_slice(s);
            Ok(())
        })
        .unwrap();
        assert_eq!(secs, 0);
        // 0.5 s at 16 kHz = ~8000 samples.
        assert!((7_900..=8_050).contains(&all.len()), "got {} samples", all.len());

        // Also verify 32-bit float and 24-bit PCM.
        let path_f32 = temp_wav_path("f32_44100");
        let _guard2 = TempFileGuard(path_f32.clone());
        let mut fdata = Vec::with_capacity(4410 * 4);
        for i in 0..4410 {
            let s = (i as f32 * 0.05).sin() * 0.25;
            fdata.extend_from_slice(&s.to_le_bytes());
        }
        write_wav_bytes(&path_f32, 3, 1, 44_100, 32, None, &fdata);
        let mut out_f32 = Vec::new();
        decode_wav_stream(&path_f32, &cancel, |s, _, _| {
            out_f32.extend_from_slice(s);
            Ok(())
        })
        .unwrap();
        assert!((1_550..=1_650).contains(&out_f32.len()), "got {} samples", out_f32.len());
    }

    #[test]
    fn streaming_wav_supports_pcm8_24_32_float64_and_extensible() {
        let cancel = AtomicBool::new(false);

        // 8-bit unsigned PCM (16 kHz, 1 ch)
        let p8 = temp_wav_path("pcm8");
        let _g8 = TempFileGuard(p8.clone());
        let d8 = vec![128u8, 192, 64, 128];
        write_wav_bytes(&p8, 1, 1, 16_000, 8, None, &d8);
        let mut s8 = Vec::new();
        decode_wav_stream(&p8, &cancel, |s, _, _| {
            s8.extend_from_slice(s);
            Ok(())
        })
        .unwrap();
        assert_eq!(s8.len(), 4);
        assert!(s8[0].abs() < 1e-6 && (s8[1] - 0.5).abs() < 0.01 && (s8[2] + 0.5).abs() < 0.01);

        // 24-bit signed PCM (16 kHz, 1 ch)
        let p24 = temp_wav_path("pcm24");
        let _g24 = TempFileGuard(p24.clone());
        let d24: Vec<u8> = [0i32, 4_194_304, -4_194_304]
            .into_iter()
            .flat_map(|v| {
                let b = v.to_le_bytes();
                [b[0], b[1], b[2]]
            })
            .collect();
        write_wav_bytes(&p24, 1, 1, 16_000, 24, None, &d24);
        let mut s24 = Vec::new();
        decode_wav_stream(&p24, &cancel, |s, _, _| {
            s24.extend_from_slice(s);
            Ok(())
        })
        .unwrap();
        assert_eq!(s24.len(), 3);
        assert!(s24[0].abs() < 1e-6 && (s24[1] - 0.5).abs() < 0.01 && (s24[2] + 0.5).abs() < 0.01);

        // 32-bit signed PCM & 64-bit IEEE float
        let p32 = temp_wav_path("pcm32");
        let _g32 = TempFileGuard(p32.clone());
        let d32: Vec<u8> = [0i32, 1_073_741_824, -1_073_741_824]
            .into_iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        write_wav_bytes(&p32, 1, 1, 16_000, 32, None, &d32);
        let mut s32 = Vec::new();
        decode_wav_stream(&p32, &cancel, |s, _, _| {
            s32.extend_from_slice(s);
            Ok(())
        })
        .unwrap();
        assert_eq!(s32.len(), 3);
        assert!((s32[1] - 0.5).abs() < 1e-5 && (s32[2] + 0.5).abs() < 1e-5);

        let p64 = temp_wav_path("f64");
        let _g64 = TempFileGuard(p64.clone());
        let d64: Vec<u8> = [0.0f64, 0.25, -0.25]
            .into_iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        write_wav_bytes(&p64, 3, 1, 16_000, 64, None, &d64);
        let mut s64 = Vec::new();
        decode_wav_stream(&p64, &cancel, |s, _, _| {
            s64.extend_from_slice(s);
            Ok(())
        })
        .unwrap();
        assert_eq!(s64.len(), 3);
        assert!((s64[1] - 0.25).abs() < 1e-6 && (s64[2] + 0.25).abs() < 1e-6);

        // WAVE_FORMAT_EXTENSIBLE (tag 0xFFFE, 40-byte fmt chunk with PCM subformat GUID)
        let pext = temp_wav_path("extensible");
        let _gext = TempFileGuard(pext.clone());
        let mut body = Vec::new();
        body.extend_from_slice(b"WAVEfmt ");
        body.extend_from_slice(&40u32.to_le_bytes());
        body.extend_from_slice(&0xFFFEu16.to_le_bytes());
        body.extend_from_slice(&1u16.to_le_bytes());
        body.extend_from_slice(&16_000u32.to_le_bytes());
        body.extend_from_slice(&32_000u32.to_le_bytes());
        body.extend_from_slice(&2u16.to_le_bytes());
        body.extend_from_slice(&16u16.to_le_bytes());
        body.extend_from_slice(&22u16.to_le_bytes()); // cbSize
        body.extend_from_slice(&16u16.to_le_bytes()); // validBitsPerSample
        body.extend_from_slice(&4u32.to_le_bytes()); // channelMask
        body.extend_from_slice(&[
            1, 0, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b,
            0x71,
        ]);
        body.extend_from_slice(b"data");
        body.extend_from_slice(&4u32.to_le_bytes());
        body.extend_from_slice(&16_384i16.to_le_bytes());
        body.extend_from_slice(&(-16_384i16).to_le_bytes());
        let mut riff = Vec::with_capacity(8 + body.len());
        riff.extend_from_slice(b"RIFF");
        riff.extend_from_slice(&(body.len() as u32).to_le_bytes());
        riff.extend_from_slice(&body);
        std::fs::write(&pext, riff).unwrap();
        let mut sext = Vec::new();
        decode_wav_stream(&pext, &cancel, |s, _, _| {
            sext.extend_from_slice(s);
            Ok(())
        })
        .unwrap();
        assert_eq!(sext.len(), 2);
        assert!((sext[0] - 0.5).abs() < 1e-3 && (sext[1] + 0.5).abs() < 1e-3);
    }

    #[test]
    fn streaming_wav_rejects_malformed_and_truncated_files() {
        let path = temp_wav_path("bad");
        let _guard = TempFileGuard(path.clone());
        std::fs::write(&path, b"NOT_A_WAV").unwrap();
        let cancel = AtomicBool::new(false);
        assert!(decode_audio_stream(&path, &cancel, |_, _, _| Ok(())).is_err());

        // Valid header claiming 16,000 bytes of audio, but truncated at 100 bytes.
        write_wav_bytes(&path, 1, 1, 16_000, 16, None, &[0u8; 100]);
        let mut raw = std::fs::read(&path).unwrap();
        let data_len_offset = raw.len() - 104;
        raw[data_len_offset..data_len_offset + 4].copy_from_slice(&16_000u32.to_le_bytes());
        std::fs::write(&path, raw).unwrap();
        assert!(decode_wav_stream(&path, &cancel, |_, _, _| Ok(())).is_err());
    }

    #[test]
    fn transcribe_file_streaming_preserves_partial_text_on_cancel_and_skips_silence() {
        let path = temp_wav_path("multi_chunk");
        let _guard = TempFileGuard(path.clone());
        // 52 seconds at 16 kHz mono 16-bit PCM: first 26 s voiced, next 26 s voiced.
        let total = 52 * SAMPLE_RATE;
        let mut data = Vec::with_capacity(total * 2);
        for i in 0..total {
            let v = ((i as f32 * 0.08).sin() * 0.35 * 32767.0) as i16;
            data.extend_from_slice(&v.to_le_bytes());
        }
        write_wav_bytes(&path, 1, 1, 16_000, 16, None, &data);

        let cancel = AtomicBool::new(false);
        let calls = AtomicUsize::new(0);
        let cancel_ref = &cancel;
        let outcome = transcribe_file_streaming(
            &path,
            &cancel,
            |_chunk| {
                let n = calls.fetch_add(1, Ordering::Relaxed) + 1;
                if n == 2 {
                    cancel_ref.store(true, Ordering::Release);
                }
                Ok(format!("Segment {n}."))
            },
            |_| {},
        )
        .unwrap();

        assert!(outcome.cancelled);
        assert!(outcome.partial);
        assert!(outcome.text.starts_with("Segment 1."));
        assert_eq!(outcome.duration_secs, 52);

        // Pure silence file skips STT completely and yields empty text.
        let silent = temp_wav_path("silent");
        let _guard2 = TempFileGuard(silent.clone());
        write_wav_bytes(&silent, 1, 1, 16_000, 16, None, &vec![0u8; SAMPLE_RATE * 2 * 2]);
        let cancel2 = AtomicBool::new(false);
        let out_silent = transcribe_file_streaming(
            &silent,
            &cancel2,
            |_| panic!("silent chunk must be skipped"),
            |_| {},
        )
        .unwrap();
        assert_eq!(out_silent.text, "");
        assert!(!out_silent.cancelled);
    }

    #[cfg(windows)]
    #[test]
    fn windows_media_foundation_decodes_wav_stream_cleanly() {
        let path = temp_wav_path("mf_smoke");
        let _guard = TempFileGuard(path.clone());
        let mut data = Vec::with_capacity(16_000 * 2);
        for i in 0..16_000 {
            let v = ((i as f32 * 0.05).sin() * 0.3 * 32767.0) as i16;
            data.extend_from_slice(&v.to_le_bytes());
        }
        write_wav_bytes(&path, 1, 1, 16_000, 16, None, &data);

        let cancel = AtomicBool::new(false);
        let mut samples = Vec::new();
        let secs = win_mf::decode_mf_stream(&path, &cancel, |s, _, _| {
            samples.extend_from_slice(s);
            Ok(())
        })
        .unwrap();
        assert!(samples.len() >= 15_000, "expected ~16000 samples, got {}", samples.len());
        assert_eq!(secs, 1);
    }

    #[test]
    fn rejects_untrusted_wav_headers_and_bounds_buffer() {
        let cancel = AtomicBool::new(false);
        let path_low_rate = temp_wav_path("low_rate");
        let _g1 = TempFileGuard(path_low_rate.clone());
        write_wav_bytes(&path_low_rate, 1, 1, 1, 8, None, &[128u8; 64]);
        assert!(
            decode_wav_stream(&path_low_rate, &cancel, |_, _, _| Ok(())).is_err(),
            "sample_rate = 1 Hz must be rejected"
        );

        let path_high_ch = temp_wav_path("high_ch");
        let _g2 = TempFileGuard(path_high_ch.clone());
        write_wav_bytes(&path_high_ch, 1, 32, 16_000, 16, None, &[0u8; 64]);
        assert!(
            decode_wav_stream(&path_high_ch, &cancel, |_, _, _| Ok(())).is_err(),
            "channels = 32 must be rejected"
        );

        let path_huge_align = temp_wav_path("huge_align");
        let _g3 = TempFileGuard(path_huge_align.clone());
        // Craft header claiming block_align = 65535
        let mut body = Vec::new();
        body.extend_from_slice(b"WAVEfmt ");
        body.extend_from_slice(&16u32.to_le_bytes());
        body.extend_from_slice(&1u16.to_le_bytes());
        body.extend_from_slice(&1u16.to_le_bytes());
        body.extend_from_slice(&16_000u32.to_le_bytes());
        body.extend_from_slice(&32_000u32.to_le_bytes());
        body.extend_from_slice(&65535u16.to_le_bytes());
        body.extend_from_slice(&16u16.to_le_bytes());
        body.extend_from_slice(b"data");
        body.extend_from_slice(&100u32.to_le_bytes());
        let mut full = Vec::with_capacity(8 + body.len());
        full.extend_from_slice(b"RIFF");
        full.extend_from_slice(&(body.len() as u32).to_le_bytes());
        full.extend_from_slice(&body);
        std::fs::write(&path_huge_align, full).unwrap();
        assert!(
            decode_wav_stream(&path_huge_align, &cancel, |_, _, _| Ok(())).is_err(),
            "block_align = 65535 must be rejected"
        );
    }

    #[test]
    fn decode_wav_to_16k_mono_short_circuits_at_30s() {
        let path = temp_wav_path("short_circuit_30s");
        let _guard = TempFileGuard(path.clone());
        // Write 35s header, but only 31s of audio bytes (truncated at 31s).
        // If decode_wav_to_16k_mono short-circuits at 30s, it succeeds without hitting the truncation!
        let actual_samples = SAMPLE_RATE * 31;
        let data = vec![0u8; actual_samples * 2];
        write_wav_bytes(&path, 1, 1, 16_000, 16, None, &data);
        let mut raw = std::fs::read(&path).unwrap();
        let data_len_offset = raw.len() - data.len() - 4;
        let claimed_bytes = (SAMPLE_RATE * 35 * 2) as u32;
        raw[data_len_offset..data_len_offset + 4].copy_from_slice(&claimed_bytes.to_le_bytes());
        std::fs::write(&path, raw).unwrap();

        let out = decode_wav_to_16k_mono(&path).expect("must stop at 30s without hitting truncated tail");
        assert_eq!(out.len(), SAMPLE_RATE * 30);
    }

    #[cfg(windows)]
    #[test]
    fn win_mf_bytes_to_mono_decodes_float64() {
        let fmt = win_mf::AudioFormat {
            sample_rate: 16_000,
            channels: 1,
            bits: 64,
            is_float: true,
        };
        let bytes: Vec<u8> = [0.25f64, -0.5f64]
            .into_iter()
            .flat_map(f64::to_le_bytes)
            .collect();
        let mut mono = Vec::new();
        win_mf::bytes_to_mono_f32(&bytes, fmt, &mut mono);
        assert_eq!(mono.len(), 2);
        assert!((mono[0] - 0.25).abs() < 1e-6 && (mono[1] + 0.5).abs() < 1e-6);
    }

    #[test]
    fn streaming_progress_holds_below_100_until_final_chunk() {
        let path = temp_wav_path("short_clip_prog");
        let _guard = TempFileGuard(path.clone());
        let total = 3 * SAMPLE_RATE;
        let mut data = Vec::with_capacity(total * 2);
        for i in 0..total {
            let v = ((i as f32 * 0.08).sin() * 0.35 * 32767.0) as i16;
            data.extend_from_slice(&v.to_le_bytes());
        }
        write_wav_bytes(&path, 1, 1, 16_000, 16, None, &data);

        let cancel = AtomicBool::new(false);
        let mut seen = Vec::new();
        let mut saw_tail_stage = false;
        let out = transcribe_file_streaming(
            &path,
            &cancel,
            |_chunk| Ok("Hello world".into()),
            |prog| {
                seen.push(prog.progress);
                if prog.transcribing_tail {
                    saw_tail_stage = true;
                }
            },
        )
        .unwrap();
        assert_eq!(out.text, "Hello world");
        assert!(saw_tail_stage, "final <25s tail must report transcribing_tail = true");
        assert!(
            seen.iter().all(|&p| p < 0.99),
            "progress for <25s clip must not jump to 1.0 before final transcription finishes: {seen:?}"
        );
    }

    #[test]
    fn format_duration_brief_and_supported_extensions_helpers() {
        assert_eq!(format_duration_brief(0), "0s");
        assert_eq!(format_duration_brief(42), "42s");
        assert_eq!(format_duration_brief(900), "15m 00s");
        assert_eq!(format_duration_brief(3912), "1h 05m 12s");
        assert_eq!(format_duration_brief(3600), "1h 00m");
        assert!(supported_extensions_display().contains(".wma, .aac"));
        assert!(supported_extensions_glob().contains("*.wma;*.aac"));
    }

    #[test]
    fn decode_frames_to_mono_handles_all_encodings_including_float64() {
        let mut out = Vec::new();
        // Stereo 64-bit float: (0.5, -0.25) -> mono 0.125
        let bytes: Vec<u8> = [0.5f64, -0.25f64].into_iter().flat_map(f64::to_le_bytes).collect();
        decode_frames_to_mono(&bytes, SampleEncoding::Float64, 2, 16, &mut out);
        assert_eq!(out.len(), 1);
        assert!((out[0] - 0.125).abs() < 1e-6);

        // Stereo 16-bit PCM: (16384, 16384) -> mono ~0.5
        let bytes16: Vec<u8> = [16_384i16, 16_384i16]
            .into_iter()
            .flat_map(i16::to_le_bytes)
            .collect();
        decode_frames_to_mono(&bytes16, SampleEncoding::Pcm16, 2, 4, &mut out);
        assert_eq!(out.len(), 1);
        assert!((out[0] - 0.5).abs() < 1e-3);
    }

    #[test]
    fn canceling_during_tail_returns_cancelled_outcome() {
        // 1. Short <=25s clip canceled during tail must report cancelled=true, partial=false (no error)
        let short_path = temp_wav_path("cancel_short_tail");
        let _short_guard = TempFileGuard(short_path.clone());
        let short_samples = 2 * SAMPLE_RATE;
        let short_data: Vec<u8> = (0..short_samples)
            .flat_map(|i| (((i as f32 * 0.08).sin() * 0.35 * 32767.0) as i16).to_le_bytes())
            .collect();
        write_wav_bytes(&short_path, 1, 1, 16_000, 16, None, &short_data);

        let cancel_short = AtomicBool::new(false);
        let short_out = transcribe_file_streaming(
            &short_path,
            &cancel_short,
            |_chunk| {
                cancel_short.store(true, Ordering::Release);
                Err("Cancelled.".into())
            },
            |_| {},
        )
        .expect("canceling <=25s tail should return Ok(cancelled: true), not Err");
        assert!(short_out.cancelled);
        assert!(!short_out.partial);
        assert!(short_out.text.is_empty());

        // 2. Long >25s clip canceled during tail must keep earlier chunks and report cancelled=true
        let long_path = temp_wav_path("cancel_long_tail");
        let _long_guard = TempFileGuard(long_path.clone());
        let long_samples = 27 * SAMPLE_RATE;
        let long_data: Vec<u8> = (0..long_samples)
            .flat_map(|i| (((i as f32 * 0.08).sin() * 0.35 * 32767.0) as i16).to_le_bytes())
            .collect();
        write_wav_bytes(&long_path, 1, 1, 16_000, 16, None, &long_data);

        let cancel_long = AtomicBool::new(false);
        let mut calls = 0usize;
        let long_out = transcribe_file_streaming(
            &long_path,
            &cancel_long,
            |_chunk| {
                calls += 1;
                if calls == 1 {
                    Ok("First chunk.".into())
                } else {
                    cancel_long.store(true, Ordering::Release);
                    Err("Cancelled.".into())
                }
            },
            |_| {},
        )
        .expect("canceling >25s tail should return partial cancelled outcome");
        assert_eq!(calls, 2);
        assert!(long_out.cancelled);
        assert!(long_out.partial);
        assert_eq!(long_out.text, "First chunk.");
    }

    #[test]
    fn sanitize_markdown_filename_strips_invalid_chars_controls_and_windows_device_names() {
        assert_eq!(sanitize_markdown_filename("Q4 Plan: Ship / Fix?"), "Q4 Plan_ Ship _ Fix_.md");
        assert_eq!(sanitize_markdown_filename("  ...hello\x07world...  "), "hello world.md");
        assert_eq!(sanitize_markdown_filename(""), "scratchpad-note.md");
        assert_eq!(sanitize_markdown_filename("CON"), "_CON.md");
        assert_eq!(sanitize_markdown_filename("nul.md"), "_nul.md");
        assert_eq!(sanitize_markdown_filename("COM1"), "_COM1.md");
        assert_eq!(sanitize_markdown_filename("lpt9.txt"), "_lpt9.txt.md");
        assert_eq!(sanitize_markdown_filename("Release Notes.MD"), "Release Notes.md");
        assert_eq!(sanitize_markdown_filename("safe\u{202E}fdp.exe\u{0085}ok"), "safe fdp.exe ok.md");
    }
}
