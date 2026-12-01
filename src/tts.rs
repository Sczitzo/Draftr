//! Cancelable text-to-speech playback for Screen Assistant.
//!
//! Uses built-in Windows SAPI speech (`ISpVoice`) offline by default ($0), with optional
//! ElevenLabs (`ELEVENLABS_API_KEY` env var) streaming raw 24 kHz PCM over `cpal` when explicitly
//! enabled and `cloud_enabled == true`. Drops all audio/COM handles immediately when done or stopped.

use regex::Regex;
use serde_json::json;
use std::io::Read;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

pub const ELEVENLABS_ENV_VAR: &str = "ELEVENLABS_API_KEY";
const ELEVENLABS_VOICE_ID: &str = "21m00Tcm4TlvDq8ikWAM"; // Rachel (pre-made voice)
const ELEVENLABS_MODEL_ID: &str = "eleven_flash_v2_5";
const ELEVENLABS_SAMPLE_RATE: u32 = 24_000;
const ELEVENLABS_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_SPEECH_CHARS: usize = 1200;
const MAX_ELEVENLABS_PCM_BYTES: u64 = 6 * 1024 * 1024;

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
    static WHITESPACE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\s+").unwrap());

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
    for pair in pcm_le_bytes.chunks_exact(2) {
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

    /// Speak `text` asynchronously on a short-lived worker thread. Stops any earlier utterance first.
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
        let on_done: Arc<dyn Fn() + Send + Sync> = Arc::new(on_done);
        let on_done_worker = on_done.clone();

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

        let active_gen = self.active_gen.clone();
        let speaking = self.speaking.clone();
        let last_note = self.last_note.clone();

        if std::thread::Builder::new()
            .name("tts-speak".into())
            .spawn(move || {
                let set_note = |msg: String| {
                    if let Ok(mut slot) = last_note.lock() {
                        *slot = Some(msg);
                    }
                };

                let mut spoke_elevenlabs = false;
                if use_elevenlabs {
                    if !cloud_enabled {
                        set_note("Paid cloud AI is off — spoke with Windows voice.".into());
                    } else if let Some(key) = elevenlabs_key() {
                        match fetch_elevenlabs_pcm(&key, &clean, &stop_flag) {
                            Ok(pcm) => {
                                if !stop_flag.load(Ordering::Acquire) {
                                    match play_pcm_24k_cancellable(&pcm, &stop_flag) {
                                        Ok(()) => spoke_elevenlabs = true,
                                        Err(e) => {
                                            set_note(format!(
                                                "Audio output unavailable ({e}) — tried Windows voice."
                                            ));
                                        }
                                    }
                                } else {
                                    spoke_elevenlabs = true;
                                }
                            }
                            Err(err) => {
                                if !stop_flag.load(Ordering::Acquire) {
                                    set_note(format!(
                                        "{err} — spoke with Windows voice."
                                    ));
                                }
                            }
                        }
                    } else {
                        set_note(format!(
                            "Set {ELEVENLABS_ENV_VAR} to use ElevenLabs — spoke with Windows voice."
                        ));
                    }
                }

                if !spoke_elevenlabs && !stop_flag.load(Ordering::Acquire) {
                    if let Err(err) = speak_windows_sapi(&clean, &stop_flag) {
                        set_note(format!("Spoken playback unavailable ({err})."));
                    }
                }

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
        }
    }
}

impl Drop for TtsSpeaker {
    fn drop(&mut self) {
        self.stop();
    }
}

fn fetch_elevenlabs_pcm(
    key: &str,
    text: &str,
    stop_flag: &Arc<AtomicBool>,
) -> Result<Vec<u8>, String> {
    if stop_flag.load(Ordering::Acquire) {
        return Err("Spoken reply canceled".into());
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
        .map_err(|e| match e {
            ureq::Error::Status(401 | 403, _) => {
                "ElevenLabs rejected ELEVENLABS_API_KEY".to_owned()
            }
            ureq::Error::Status(429, _) => "ElevenLabs rate or quota limit reached".to_owned(),
            ureq::Error::Status(code, _) => format!("ElevenLabs returned HTTP {code}"),
            ureq::Error::Transport(_) => "ElevenLabs could not be reached".to_owned(),
        })?;

    let mut pcm = Vec::new();
    let read = resp
        .into_reader()
        .take(MAX_ELEVENLABS_PCM_BYTES + 1)
        .read_to_end(&mut pcm)
        .map_err(|_| "Failed while reading ElevenLabs audio stream".to_owned())?;
    if read as u64 > MAX_ELEVENLABS_PCM_BYTES {
        return Err("ElevenLabs audio exceeded the 6 MB safety limit".into());
    }
    if pcm.len() < 2 {
        return Err("ElevenLabs returned empty audio".into());
    }
    Ok(pcm)
}

fn play_pcm_24k_cancellable(pcm_le_bytes: &[u8], stop_flag: &Arc<AtomicBool>) -> Result<(), String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or_else(|| "no default speaker device".to_owned())?;
    let cfg = device.default_output_config().map_err(|e| e.to_string())?;
    let fmt = cfg.sample_format();
    let config: cpal::StreamConfig = cfg.into();
    let dst_rate = config.sample_rate.0.max(1);
    let dst_channels = config.channels.max(1) as usize;

    let samples = Arc::new(resample_pcm_i16_mono_to_f32(
        pcm_le_bytes,
        ELEVENLABS_SAMPLE_RATE,
        dst_rate,
        dst_channels,
    ));
    if samples.is_empty() {
        return Ok(());
    }
    let total_samples = samples.len();
    let cursor = Arc::new(AtomicUsize::new(0));
    let done_flag = Arc::new(AtomicBool::new(false));

    let s_ref = samples.clone();
    let c_ref = cursor.clone();
    let d_ref = done_flag.clone();
    let sf_ref = stop_flag.clone();

    let next_slice = move |len: usize| -> (usize, usize) {
        if sf_ref.load(Ordering::Acquire) {
            d_ref.store(true, Ordering::Release);
            return (0, 0);
        }
        let start = c_ref.load(Ordering::Relaxed);
        if start >= s_ref.len() {
            d_ref.store(true, Ordering::Release);
            return (start, start);
        }
        let end = (start + len).min(s_ref.len());
        c_ref.store(end, Ordering::Relaxed);
        if end >= s_ref.len() {
            d_ref.store(true, Ordering::Release);
        }
        (start, end)
    };

    let s_cb = samples.clone();
    let stream = match fmt {
        cpal::SampleFormat::F32 => {
            let next = next_slice;
            device.build_output_stream(
                &config,
                move |data: &mut [f32], _| {
                    let (start, end) = next(data.len());
                    let count = end.saturating_sub(start);
                    if count > 0 {
                        data[..count].copy_from_slice(&s_cb[start..end]);
                    }
                    if count < data.len() {
                        data[count..].fill(0.0);
                    }
                },
                |_| {},
                None,
            )
        }
        cpal::SampleFormat::I16 => {
            let next = next_slice;
            device.build_output_stream(
                &config,
                move |data: &mut [i16], _| {
                    let (start, end) = next(data.len());
                    let count = end.saturating_sub(start);
                    for (dst, &src) in data[..count].iter_mut().zip(&s_cb[start..end]) {
                        *dst = (src * 32767.0) as i16;
                    }
                    if count < data.len() {
                        data[count..].fill(0);
                    }
                },
                |_| {},
                None,
            )
        }
        cpal::SampleFormat::I32 => {
            let next = next_slice;
            device.build_output_stream(
                &config,
                move |data: &mut [i32], _| {
                    let (start, end) = next(data.len());
                    let count = end.saturating_sub(start);
                    for (dst, &src) in data[..count].iter_mut().zip(&s_cb[start..end]) {
                        *dst = (src * i32::MAX as f32) as i32;
                    }
                    if count < data.len() {
                        data[count..].fill(0);
                    }
                },
                |_| {},
                None,
            )
        }
        cpal::SampleFormat::U16 => {
            let next = next_slice;
            device.build_output_stream(
                &config,
                move |data: &mut [u16], _| {
                    let (start, end) = next(data.len());
                    let count = end.saturating_sub(start);
                    for (dst, &src) in data[..count].iter_mut().zip(&s_cb[start..end]) {
                        *dst = ((src * 0.5 + 0.5).clamp(0.0, 1.0) * u16::MAX as f32) as u16;
                    }
                    if count < data.len() {
                        data[count..].fill(u16::MAX / 2);
                    }
                },
                |_| {},
                None,
            )
        }
        _ => return Err("unsupported speaker format".into()),
    }
    .map_err(|e| e.to_string())?;

    stream.play().map_err(|e| e.to_string())?;
    let max_wait = Duration::from_secs_f64(
        (total_samples as f64 / (dst_rate as f64 * dst_channels as f64)) + 2.0,
    );
    let started = std::time::Instant::now();
    while !stop_flag.load(Ordering::Acquire) && started.elapsed() < max_wait {
        if done_flag.load(Ordering::Acquire) {
            let drain_start = std::time::Instant::now();
            while !stop_flag.load(Ordering::Acquire)
                && drain_start.elapsed() < Duration::from_millis(220)
            {
                std::thread::sleep(Duration::from_millis(25));
            }
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    drop(stream);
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

#[cfg(windows)]
mod imp {
    use super::*;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
    use windows::Win32::Media::Speech::{
        ISpVoice, SpVoice, SPF_ASYNC, SPF_IS_NOT_XML, SPF_PURGEBEFORESPEAK, SPRS_DONE,
        SPVOICESTATUS,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
    };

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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_for_speech_strips_markdown_and_caps_length() {
        let raw = "# Overview\nUse **`ctrl+v`** in [Keywick](https://example.com/docs?x=1)!\n- First item\n2. Second item\n```rust\nlet a = 1;\n```";
        let clean = sanitize_for_speech(raw);
        assert!(!clean.contains('#'));
        assert!(!clean.contains("**"));
        assert!(!clean.contains('`'));
        assert!(!clean.contains("https://example.com"));
        assert!(clean.contains("Keywick"));
        assert!(clean.contains("First item"));
        assert!(clean.contains("let a = 1;"));

        let long_input = "Sentence one here. ".repeat(120);
        let capped = sanitize_for_speech(&long_input);
        assert!(capped.chars().count() <= MAX_SPEECH_CHARS);
        assert!(capped.ends_with('.'));
    }

    #[test]
    fn resample_pcm_i16_mono_to_f32_scales_and_interleaves() {
        // 4 mono samples at 24 kHz -> 8 stereo frames at 48 kHz = 16 floats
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
    fn disabled_tts_speaker_is_safe_and_silent() {
        let tts = TtsSpeaker::disabled();
        assert!(!tts.is_speaking());
        tts.speak("Hello world", true, true, || {});
        assert!(!tts.is_speaking());
        assert!(tts.take_note().is_none());
        tts.stop();
        assert!(!tts.is_speaking());
    }
}
