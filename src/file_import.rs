//! Local streaming audio/video file decoding (pure-Rust WAV + Windows Media Foundation)
//! and chunked local transcription without loading multi-hour recordings into memory.

use crate::audio::StreamResampler;
use crate::meeting::split_next_quiet_chunk_16k;
use crate::speech::{peak_window_rms, SAMPLE_RATE};
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// Extensions highlighted in the file picker and drag-and-drop hints.
pub const SUPPORTED_EXTENSIONS: &[&str] = &["wav", "mp3", "m4a", "mp4", "flac", "wma", "aac"];

/// Maximum seconds per transcription chunk (matches live meeting chunking).
const IMPORT_CHUNK_SECS: usize = 25;
/// Bounded WAV read frame batch (~4096 frames per read).
const WAV_READ_FRAMES: usize = 4096;

#[derive(Clone, Debug, Default)]
pub struct FileTranscribeProgress {
    pub progress: f32,
    pub duration_secs: u64,
    pub partial_text: String,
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

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum SampleEncoding {
        Pcm8,
        Pcm16,
        Pcm24,
        Pcm32,
        Float32,
        Float64,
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
            if channels == 0 || sample_rate == 0 || block_align == 0 {
                return Err(WavDecodeError::Fatal("WAV header has zero channels, rate, or frame size.".into()));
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
            let batch_bytes = WAV_READ_FRAMES.saturating_mul(f.block_align).max(f.block_align);
            let mut raw = vec![0u8; batch_bytes];
            let mut mono = Vec::with_capacity(WAV_READ_FRAMES);
            let mut resampled = Vec::with_capacity(WAV_READ_FRAMES);
            let mut resampler = StreamResampler::new(f.sample_rate, SAMPLE_RATE as u32);
            let bytes_per_sample = match f.encoding {
                SampleEncoding::Pcm8 => 1,
                SampleEncoding::Pcm16 => 2,
                SampleEncoding::Pcm24 => 3,
                SampleEncoding::Pcm32 | SampleEncoding::Float32 => 4,
                SampleEncoding::Float64 => 8,
            };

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
                mono.clear();
                for frame in raw[..usable].chunks_exact(f.block_align) {
                    let mut sum = 0.0f32;
                    for ch in 0..f.channels {
                        let off = ch * bytes_per_sample;
                        let s = match f.encoding {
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
                    mono.push((sum / f.channels as f32).clamp(-1.0, 1.0));
                }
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
    let cancel = AtomicBool::new(false);
    let mut out = Vec::new();
    decode_wav_stream(path, &cancel, |chunk, _, _| {
        let remain = MAX_SAMPLES.saturating_sub(out.len());
        if remain > 0 {
            let take = chunk.len().min(remain);
            out.extend_from_slice(&chunk[..take]);
        }
        Ok(())
    })
    .map_err(|e| match e {
        WavDecodeError::UnsupportedTag(msg) | WavDecodeError::Fatal(msg) => msg,
    })?;
    Ok(out)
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
    let mut parts: Vec<String> = Vec::new();
    let mut last_duration_secs = 0u64;
    let mut last_progress = 0.0f32;
    let mut total_samples_16k = 0u64;

    let decode_res = decode_audio_stream(path, cancel, |samples, progress, dur_secs| {
        total_samples_16k += samples.len() as u64;
        last_duration_secs = dur_secs.max(total_samples_16k / SAMPLE_RATE as u64);
        last_progress = progress;
        carry.extend_from_slice(samples);

        while let Some((chunk, tail)) = split_next_quiet_chunk_16k(&carry, IMPORT_CHUNK_SECS) {
            if cancel.load(Ordering::Acquire) {
                return Err("Cancelled.".into());
            }
            let chunk_owned = chunk.to_vec();
            let tail_owned = tail.to_vec();
            if peak_window_rms(&chunk_owned) >= 1e-4 {
                let text = transcribe_chunk(&chunk_owned)?;
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    parts.push(trimmed.to_owned());
                }
            }
            carry = tail_owned;
            on_progress(FileTranscribeProgress {
                progress: last_progress,
                duration_secs: last_duration_secs,
                partial_text: parts.join(" "),
            });
        }
        on_progress(FileTranscribeProgress {
            progress: last_progress,
            duration_secs: last_duration_secs,
            partial_text: parts.join(" "),
        });
        Ok(())
    });

    if let Err(err) = decode_res {
        let partial_text = parts.join(" ");
        if cancel.load(Ordering::Acquire) {
            return Ok(FileTranscribeOutcome {
                text: partial_text.clone(),
                duration_secs: last_duration_secs,
                partial: !partial_text.is_empty(),
                cancelled: true,
            });
        }
        if !partial_text.is_empty() {
            return Ok(FileTranscribeOutcome {
                text: partial_text,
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
        match transcribe_chunk(&carry) {
            Ok(text) => {
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    parts.push(trimmed.to_owned());
                }
            }
            Err(e) => {
                let partial_text = parts.join(" ");
                if !partial_text.is_empty() {
                    return Ok(FileTranscribeOutcome {
                        text: partial_text,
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
    Ok(FileTranscribeOutcome {
        text: parts.join(" "),
        duration_secs: final_dur,
        partial: cancelled && !parts.is_empty(),
        cancelled,
    })
}

#[cfg(windows)]
pub fn pick_audio_file() -> Option<PathBuf> {
    win_mf::pick_audio_file_sta()
}

#[cfg(not(windows))]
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
    use super::{AtomicBool, Ordering, Path, PathBuf, StreamResampler, SAMPLE_RATE};
    use libloading::os::windows::{Library as WinLibrary, LOAD_LIBRARY_SEARCH_SYSTEM32};
    use std::ffi::c_void;
    use std::sync::OnceLock;
    use windows::core::{Interface, HSTRING, HRESULT, PCWSTR, PROPVARIANT, PWSTR};
    use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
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
        FileOpenDialog, IFileOpenDialog, FILEOPENDIALOGOPTIONS, FOS_FILEMUSTEXIST,
        FOS_NOCHANGEDIR, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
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
    struct AudioFormat {
        sample_rate: u32,
        channels: usize,
        bits: u32,
        is_float: bool,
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
        if sample_rate == 0 || channels == 0 {
            return Err("Audio stream reported zero sample rate or channels.".into());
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

    fn bytes_to_mono_f32(bytes: &[u8], fmt: AudioFormat, mono: &mut Vec<f32>) {
        mono.clear();
        let bps = (fmt.bits / 8).max(1) as usize;
        let frame_bytes = fmt.channels.saturating_mul(bps);
        if frame_bytes == 0 {
            return;
        }
        for frame in bytes.chunks_exact(frame_bytes) {
            let mut sum = 0.0f32;
            for ch in 0..fmt.channels {
                let off = ch * bps;
                let s = if fmt.is_float && bps == 4 {
                    let v = f32::from_le_bytes([
                        frame[off],
                        frame[off + 1],
                        frame[off + 2],
                        frame[off + 3],
                    ]);
                    if v.is_finite() { v } else { 0.0 }
                } else if !fmt.is_float && bps == 2 {
                    i16::from_le_bytes([frame[off], frame[off + 1]]) as f32 / 32768.0
                } else if !fmt.is_float && bps == 3 {
                    let b0 = frame[off] as i32;
                    let b1 = frame[off + 1] as i32;
                    let b2 = (frame[off + 2] as i8) as i32;
                    ((b0 | (b1 << 8) | (b2 << 16)) as f32) / 8_388_608.0
                } else if !fmt.is_float && bps == 4 {
                    i32::from_le_bytes([frame[off], frame[off + 1], frame[off + 2], frame[off + 3]])
                        as f32
                        / 2_147_483_648.0
                } else if !fmt.is_float && bps == 1 {
                    (frame[off] as f32 - 128.0) / 128.0
                } else {
                    0.0
                };
                sum += s;
            }
            mono.push((sum / fmt.channels as f32).clamp(-1.0, 1.0));
        }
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
        if unsafe { dialog.Show(None) }.is_err() {
            return None;
        }
        let item = unsafe { dialog.GetResult() }.ok()?;
        let raw_path = unsafe { item.GetDisplayName(SIGDN_FILESYSPATH) }.ok()?;
        let _guard = CoTaskStr(raw_path);
        let len = (0..32768)
            .position(|i| unsafe { *raw_path.0.add(i) } == 0)
            .unwrap_or(0);
        let slice = unsafe { std::slice::from_raw_parts(raw_path.0, len) };
        Some(PathBuf::from(String::from_utf16_lossy(slice)))
    }

    pub(super) fn pick_audio_file_sta() -> Option<PathBuf> {
        let name1: Vec<u16> = "Audio & Video files"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let spec1: Vec<u16> = "*.wav;*.mp3;*.m4a;*.mp4;*.flac;*.wma;*.aac"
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
        show_open_dialog_sta(FOS_FILEMUSTEXIST, "Open audio file to transcribe", &filters)
    }

    pub(super) fn pick_folder_sta(title: &str) -> Option<PathBuf> {
        show_open_dialog_sta(FOS_PICKFOLDERS, title, &[])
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
}
