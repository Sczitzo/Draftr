//! Microphone capture and the little sound cues.

use crate::look::sounds;
use crate::look_style::Look;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

pub fn input_devices() -> Vec<String> {
    cpal::default_host()
        .input_devices()
        .map(|it| it.filter_map(|d| d.name().ok()).collect())
        .unwrap_or_default()
}

/// Silence detection threshold (peak 100 ms window RMS) for normal dictation.
pub const NORMAL_SILENCE_RMS: f32 = 0.004;
/// Lower silence detection threshold used in Quiet / Whisper Mode.
pub const QUIET_SILENCE_RMS: f32 = 0.0012;

const QUIET_GAIN: f32 = 3.5;
const QUIET_NOISE_FLOOR: f32 = 0.0004;
const QUIET_WHISPER_START: f32 = 0.0010;
const QUIET_BLOCK_SAMPLES: usize = 160; // 10 ms at 16 kHz
const SOFT_LIMIT_KNEE: f32 = 0.60;
const SOFT_LIMIT_CEIL: f32 = 0.95;

/// Silence detection threshold for the active recording mode.
pub fn silence_rms(quiet_mode: bool) -> f32 {
    if quiet_mode {
        QUIET_SILENCE_RMS
    } else {
        NORMAL_SILENCE_RMS
    }
}

/// C1-smooth soft-knee limiter: unity transfer below `0.60`, smooth tanh compression
/// asymptotically bounded within `[-0.95, 0.95]`.
#[inline]
fn soft_limit(x: f32) -> f32 {
    if !x.is_finite() {
        return 0.0;
    }
    let ax = x.abs();
    if ax <= SOFT_LIMIT_KNEE {
        return x;
    }
    let headroom = SOFT_LIMIT_CEIL - SOFT_LIMIT_KNEE;
    let compressed = SOFT_LIMIT_KNEE + headroom * ((ax - SOFT_LIMIT_KNEE) / headroom).tanh();
    x.signum() * compressed.min(SOFT_LIMIT_CEIL)
}

#[inline]
fn block_quiet_gain(block: &[f32]) -> f32 {
    if block.is_empty() {
        return 1.0;
    }
    let sum_sq: f64 = block
        .iter()
        .map(|&s| {
            let v = if s.is_finite() { s as f64 } else { 0.0 };
            v * v
        })
        .sum();
    let rms = (sum_sq / block.len() as f64).sqrt() as f32;
    let t = ((rms - QUIET_NOISE_FLOOR) / (QUIET_WHISPER_START - QUIET_NOISE_FLOOR)).clamp(0.0, 1.0);
    let smooth = t * t * (3.0 - 2.0 * t);
    1.0 + (QUIET_GAIN - 1.0) * smooth
}

/// Apply gentle 3.5x whisper boost with noise-floor protection and smooth soft-knee limiting.
/// Output samples are always finite and bounded within `[-0.95, 0.95]`.
pub fn apply_quiet_gain(samples: &mut [f32]) {
    if samples.is_empty() {
        return;
    }
    let mut prev_gain: Option<f32> = None;
    for block in samples.chunks_mut(QUIET_BLOCK_SAMPLES) {
        let target_gain = block_quiet_gain(block);
        let start_gain = prev_gain.unwrap_or(target_gain);
        let len = block.len();
        for (i, s) in block.iter_mut().enumerate() {
            let v = if s.is_finite() { *s } else { 0.0 };
            let frac = if len <= 1 { 1.0 } else { (i + 1) as f32 / len as f32 };
            let gain = start_gain + (target_gain - start_gain) * frac;
            *s = soft_limit(v * gain);
        }
        prev_gain = Some(target_gain);
    }
}

/// Keep the silence threshold paired with the gain applied to these samples,
/// even when a later recording starts before this one finishes processing.
#[derive(Default)]
pub struct Recording {
    pub samples: Vec<f32>,
    pub quiet_mode: bool,
}

enum Cmd {
    Start(String, bool, Arc<AtomicBool>, mpsc::Sender<Result<String, String>>),
    Stop(mpsc::Sender<Recording>),
    Cancel,
}

struct LiveTapState {
    buf: Arc<Mutex<Vec<f32>>>,
    rate: u32,
    quiet_mode: bool,
}

/// A read-only window onto the recording in progress, for the live preview.
/// Holds the capture buffer (at the device rate) while a recording runs.
#[derive(Clone, Default)]
pub struct LiveTap(Arc<Mutex<Option<LiveTapState>>>);

impl LiveTap {
    /// A tap whose 16 kHz audio the test appends itself.
    #[cfg(test)]
    pub(crate) fn for_test() -> (Self, Arc<Mutex<Vec<f32>>>) {
        let buf = Arc::new(Mutex::new(Vec::new()));
        let tap = Self::default();
        tap.set(Some(LiveTapState { buf: buf.clone(), rate: 16_000, quiet_mode: false }));
        (tap, buf)
    }

    /// How many 16 kHz samples have been captured so far (0 when not recording).
    pub fn len_16k(&self) -> usize {
        let g = self.0.lock().unwrap();
        match g.as_ref() {
            Some(state) => {
                let n = state.buf.lock().unwrap().len();
                (n as u64 * crate::speech::SAMPLE_RATE as u64 / state.rate.max(1) as u64) as usize
            }
            None => 0,
        }
    }

    /// 16 kHz samples `start..end` of the recording so far, without stopping it.
    /// Only the needed part of the buffer is copied, and the lock is held only for the copy.
    pub fn range_16k(&self, start: usize, end: usize) -> Vec<f32> {
        let (buf, rate, quiet_mode) = match self.0.lock().unwrap().as_ref() {
            Some(state) => (state.buf.clone(), state.rate, state.quiet_mode),
            None => return Vec::new(),
        };
        let to = crate::speech::SAMPLE_RATE as u64;
        let a = (start as u64 * rate as u64 / to) as usize;
        let b = (end as u64 * rate as u64 / to) as usize;
        let part: Vec<f32> = {
            let g = buf.lock().unwrap();
            let b = b.min(g.len());
            if a >= b {
                return Vec::new();
            }
            g[a..b].to_vec()
        };
        let mut out = resample(&part, rate, to as u32);
        if quiet_mode {
            apply_quiet_gain(&mut out);
        }
        out
    }

    fn set(&self, v: Option<LiveTapState>) {
        *self.0.lock().unwrap() = v;
    }
}

/// Owns the microphone on its own thread (audio streams can't move between threads).
pub struct Recorder {
    tx: mpsc::Sender<Cmd>,
    tap: LiveTap,
}

impl Recorder {
    pub fn spawn(level: Arc<AtomicU32>) -> Self {
        let (tx, rx) = mpsc::channel();
        let tap = LiveTap::default();
        let t = tap.clone();
        std::thread::Builder::new()
            .name("audio".into())
            .spawn(move || audio_thread(rx, level, t))
            .expect("audio thread");
        Recorder { tx, tap }
    }

    /// A handle the live-preview worker reads the growing recording through.
    pub fn tap(&self) -> LiveTap {
        self.tap.clone()
    }

    pub fn start_with_options(&self, device: &str, quiet_mode: bool) -> Result<String, String> {
        crate::permissions::mic_check()?;
        let (t, r) = mpsc::channel();
        let abandoned = Arc::new(AtomicBool::new(false));
        let _ = self.tx.send(Cmd::Start(
            device.to_string(),
            quiet_mode,
            abandoned.clone(),
            t,
        ));
        match r.recv_timeout(Duration::from_secs(5)) {
            Ok(res) => res,
            Err(_) => {
                abandoned.store(true, Ordering::Release);
                Err("the microphone didn't respond".into())
            }
        }
    }

    /// Stop and return 16 kHz mono samples.
    pub fn stop(&self) -> Recording {
        let (t, r) = mpsc::channel();
        let _ = self.tx.send(Cmd::Stop(t));
        r.recv_timeout(Duration::from_secs(5)).unwrap_or_default()
    }

    pub fn cancel(&self) {
        let _ = self.tx.send(Cmd::Cancel);
    }
}

struct Capture {
    stream: cpal::Stream,
    buf: Arc<Mutex<Vec<f32>>>,
    rate: u32,
    quiet_mode: bool,
}

fn audio_thread(rx: mpsc::Receiver<Cmd>, level: Arc<AtomicU32>, tap: LiveTap) {
    let mut current: Option<Capture> = None;
    for cmd in rx {
        match cmd {
            Cmd::Start(name, quiet_mode, abandoned, reply) => {
                current = None;
                tap.set(None);
                if abandoned.load(Ordering::Acquire) {
                    continue;
                }
                match open(&name, level.clone(), quiet_mode) {
                    Ok((stream, buf, rate, label)) => {
                        if abandoned.load(Ordering::Acquire) || reply.send(Ok(label)).is_err() {
                            // Drop the stream BEFORE resetting level so callbacks never re-dirty it.
                            drop(stream);
                            tap.set(None);
                            level.store(0, Ordering::Relaxed);
                        } else {
                            tap.set(Some(LiveTapState {
                                buf: buf.clone(),
                                rate,
                                quiet_mode,
                            }));
                            current = Some(Capture {
                                stream,
                                buf,
                                rate,
                                quiet_mode,
                            });
                        }
                    }
                    Err(e) => {
                        let _ = reply.send(Err(e));
                    }
                }
            }
            Cmd::Stop(reply) => {
                tap.set(None);
                let out = if let Some(cap) = current.take() {
                    drop(cap.stream);
                    let data = std::mem::take(&mut *cap.buf.lock().unwrap());
                    let mut resampled = resample_recording(&data, cap.rate);
                    if cap.quiet_mode {
                        apply_quiet_gain(&mut resampled);
                    }
                    Recording { samples: resampled, quiet_mode: cap.quiet_mode }
                } else {
                    Recording::default()
                };
                level.store(0, Ordering::Relaxed);
                let _ = reply.send(out);
            }
            Cmd::Cancel => {
                tap.set(None);
                current = None;
                level.store(0, Ordering::Relaxed);
            }
        }
    }
}

fn open(
    name: &str,
    level: Arc<AtomicU32>,
    quiet_mode: bool,
) -> Result<(cpal::Stream, Arc<Mutex<Vec<f32>>>, u32, String), String> {
    let host = cpal::default_host();
    let device = select_input(name, || host.default_input_device(), |name| {
        host.input_devices()
            .ok()
            .and_then(|mut it| it.find(|d| d.name().map(|n| n == name).unwrap_or(false)))
    })?;
    let label = device.name().unwrap_or_else(|_| "Microphone".into());
    let cfg = device.default_input_config().map_err(|e| format!("microphone: {e}"))?;
    let fmt = cfg.sample_format();
    let config: cpal::StreamConfig = cfg.into();
    let rate = config.sample_rate.0;
    let buf = Arc::new(Mutex::new(Vec::with_capacity(rate as usize * 30)));
    let stream = match fmt {
        cpal::SampleFormat::F32 => build::<f32>(&device, &config, buf.clone(), level, quiet_mode),
        cpal::SampleFormat::I16 => build::<i16>(&device, &config, buf.clone(), level, quiet_mode),
        cpal::SampleFormat::U16 => build::<u16>(&device, &config, buf.clone(), level, quiet_mode),
        cpal::SampleFormat::I32 => build::<i32>(&device, &config, buf.clone(), level, quiet_mode),
        other => Err(format!("this microphone's format ({other:?}) isn't supported")),
    }?;
    stream.play().map_err(|e| format!("microphone: {e}"))?;
    Ok((stream, buf, rate, label))
}

fn open_level_stream(name: &str, level: Arc<AtomicU32>) -> Result<cpal::Stream, String> {
    let host = cpal::default_host();
    let device = select_input(name, || host.default_input_device(), |name| {
        host.input_devices()
            .ok()
            .and_then(|mut it| it.find(|d| d.name().map(|n| n == name).unwrap_or(false)))
    })?;
    let cfg = device.default_input_config().map_err(|e| format!("microphone: {e}"))?;
    let fmt = cfg.sample_format();
    let config: cpal::StreamConfig = cfg.into();
    let stream = match fmt {
        cpal::SampleFormat::F32 => build_level_only::<f32>(&device, &config, level),
        cpal::SampleFormat::I16 => build_level_only::<i16>(&device, &config, level),
        cpal::SampleFormat::U16 => build_level_only::<u16>(&device, &config, level),
        cpal::SampleFormat::I32 => build_level_only::<i32>(&device, &config, level),
        other => Err(format!("this microphone's format ({other:?}) isn't supported")),
    }?;
    stream.play().map_err(|e| format!("microphone: {e}"))?;
    Ok(stream)
}

fn build_level_only<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    level: Arc<AtomicU32>,
) -> Result<cpal::Stream, String>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    let ch = config.channels.max(1) as usize;
    hush_look_sounds();
    device
        .build_input_stream(
            config,
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                let mut sum = 0f32;
                let mut n = 0usize;
                for frame in data.chunks(ch) {
                    let s = frame
                        .iter()
                        .map(|x| <f32 as cpal::FromSample<T>>::from_sample_(*x))
                        .sum::<f32>()
                        / ch as f32;
                    sum += s * s;
                    n += 1;
                }
                if n > 0 {
                    let rms = (sum / n as f32).sqrt();
                    level.store(rms.to_bits(), Ordering::Relaxed);
                }
            },
            |e| eprintln!("mic level monitor error: {e}"),
            None,
        )
        .map_err(|e| format!("microphone: {e}"))
}

/// Short-lived zero-buffer RMS level monitor for the Mic & Quiet-Room Calibration Quiz.
/// Releases the underlying microphone stream immediately on drop.
pub struct MicLevelMonitor {
    level: Arc<AtomicU32>,
    stop_tx: Option<mpsc::Sender<()>>,
    join: Option<std::thread::JoinHandle<()>>,
}

impl MicLevelMonitor {
    pub fn start(device: &str) -> Result<Self, String> {
        crate::permissions::mic_check().map_err(|why| format!("Couldn't use the microphone: {why}."))?;
        let level = Arc::new(AtomicU32::new(0));
        let level_bg = Arc::clone(&level);
        let device_owned = device.to_owned();
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let join = std::thread::Builder::new()
            .name("mic-quiz-level".into())
            .spawn(move || {
                match open_level_stream(&device_owned, level_bg.clone()) {
                    Ok(stream) => {
                        let _ = ready_tx.send(Ok(()));
                        let _ = stop_rx.recv();
                        drop(stream);
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                    }
                }
                level_bg.store(0, Ordering::Relaxed);
            })
            .map_err(|e| format!("could not start mic monitor: {e}"))?;

        match ready_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(())) => Ok(Self {
                level,
                stop_tx: Some(stop_tx),
                join: Some(join),
            }),
            Ok(Err(err)) => {
                let _ = stop_tx.send(());
                let _ = join.join();
                Err(err)
            }
            Err(_) => {
                let _ = stop_tx.send(());
                Err("the microphone didn't respond".into())
            }
        }
    }

    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed)).clamp(0.0, 1.0)
    }
}

impl Drop for MicLevelMonitor {
    fn drop(&mut self) {
        self.stop_tx.take();
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
        self.level.store(0, Ordering::Relaxed);
    }
}

fn select_input<T>(name: &str, default: impl FnOnce() -> Option<T>, named: impl FnOnce(&str) -> Option<T>) -> Result<T, &'static str> {
    if name.is_empty() {
        default().ok_or(if cfg!(target_os = "macos") {
            "no macOS default microphone was found"
        } else {
            "no Windows default microphone was found"
        })
    } else {
        named(name).ok_or("saved microphone not connected; reconnect it or choose another in Settings")
    }
}

#[cfg(test)]
#[test]
fn missing_saved_input_never_uses_the_default() {
    assert!(select_input("Unplugged microphone", || panic!("opened default"), |_| None::<u8>).is_err());
    assert_eq!(select_input("", || Some(1), |_| panic!("looked for a named input")), Ok(1));
    assert_eq!(select_input("Desk microphone", || panic!("opened default"), |name| (name == "Desk microphone").then_some(2)), Ok(2));
}

fn build<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    buf: Arc<Mutex<Vec<f32>>>,
    level: Arc<AtomicU32>,
    quiet_mode: bool,
) -> Result<cpal::Stream, String>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    let ch = config.channels.max(1) as usize;
    hush_look_sounds();
    device
        .build_input_stream(
            config,
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                let mut sum = 0f32;
                let mut n = 0usize;
                let mut b = buf.lock().unwrap();
                for frame in data.chunks(ch) {
                    let s = frame.iter().map(|x| <f32 as cpal::FromSample<T>>::from_sample_(*x)).sum::<f32>() / ch as f32;
                    b.push(s);
                    sum += s * s;
                    n += 1;
                }
                if n > 0 {
                    let rms = (sum / n as f32).sqrt();
                    let display = if quiet_mode && rms >= QUIET_NOISE_FLOOR {
                        let t = ((rms - QUIET_NOISE_FLOOR) / (QUIET_WHISPER_START - QUIET_NOISE_FLOOR)).clamp(0.0, 1.0);
                        let gain = 1.0 + (QUIET_GAIN - 1.0) * (t * t * (3.0 - 2.0 * t));
                        (rms * gain).min(SOFT_LIMIT_CEIL)
                    } else {
                        rms
                    };
                    level.store(display.to_bits(), Ordering::Relaxed);
                }
            },
            |e| eprintln!("audio error: {e}"),
            None,
        )
        .map_err(|e| format!("microphone: {e}"))
}

/// Hard safety cap on undrained meeting audio in RAM (60 minutes at 16 kHz mono ≈ 220 MB).
/// When callers drain chunks incrementally every 25–30 s via `MeetingRecorder::take_chunk_16k`,
/// live audio RAM stays under ~2 MB for meetings of any length.
pub const MEETING_MAX_SECS: usize = 60 * 60;
pub const MEETING_MAX_SAMPLES_16K: usize = MEETING_MAX_SECS * crate::speech::SAMPLE_RATE;

const MEETING_SYNC_LAG_16K: usize = crate::speech::SAMPLE_RATE / 4; // 250 ms alignment buffer
const MEETING_RESYNC_DRIFT_16K: usize = crate::speech::SAMPLE_RATE / 10; // 100 ms resync threshold
const MEETING_MIC_STALL_TIMEOUT: Duration = Duration::from_millis(500);
const MEETING_LEVEL_HOLD: Duration = Duration::from_millis(120);
const MEETING_LEVEL_DECAY_TAU_SECS: f32 = 0.12;
const MEETING_LEVEL_FLOOR: f32 = 0.0005;

/// Status returned when starting a dual-capture meeting recording.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeetingStartInfo {
    pub mic_label: String,
    pub loopback_active: bool,
    pub loopback_label: Option<String>,
    pub loopback_warning: Option<String>,
}

/// Synchronized dual-channel 16 kHz mono audio chunk from a meeting recording.
/// When `loopback_active` is `false` (mono fallback), `system` is empty.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeetingTracksChunk {
    pub start_sample: u64,
    pub mic: Vec<f32>,
    pub system: Vec<f32>,
}

/// Mix microphone and system-loopback 16 kHz mono streams with smooth soft-knee limiting
/// so neither side clips even when local and remote voices overlap loudly.
#[allow(dead_code)]
pub fn mix_streams(mic: &[f32], loopback: &[f32]) -> Vec<f32> {
    let len = mic.len().max(loopback.len());
    let mut out = Vec::with_capacity(len);
    for i in 0..len {
        let m = mic.get(i).copied().filter(|x| x.is_finite()).unwrap_or(0.0);
        let l = loopback.get(i).copied().filter(|x| x.is_finite()).unwrap_or(0.0);
        out.push(soft_limit(m + l));
    }
    out
}

pub(crate) struct StreamResampler {
    from_rate: u32,
    to_rate: u32,
    carry: Vec<f32>,
    phase: f64,
}

impl StreamResampler {
    pub(crate) fn new(from_rate: u32, to_rate: u32) -> Self {
        Self {
            from_rate,
            to_rate,
            carry: Vec::with_capacity(1024),
            phase: 0.0,
        }
    }

    pub(crate) fn push(&mut self, input: &[f32], out: &mut Vec<f32>) {
        if input.is_empty() {
            return;
        }
        if self.from_rate == self.to_rate || self.from_rate == 0 || self.to_rate == 0 {
            out.extend(input.iter().map(|&s| if s.is_finite() { s } else { 0.0 }));
            return;
        }
        self.carry.extend_from_slice(input);
        let ratio = self.from_rate as f64 / self.to_rate as f64;
        let mut pos = self.phase;
        if ratio > 1.0 {
            while pos + ratio <= self.carry.len() as f64 {
                let end = pos + ratio;
                let first = pos.floor() as usize;
                let last = (end.ceil() as usize).min(self.carry.len());
                let mut acc = 0.0f64;
                for idx in first..last {
                    let lo = (idx as f64).max(pos);
                    let hi = ((idx + 1) as f64).min(end);
                    let w = (hi - lo).max(0.0);
                    let s = self.carry[idx];
                    let v = if s.is_finite() { s as f64 } else { 0.0 };
                    acc += v * w;
                }
                out.push((acc / ratio) as f32);
                pos = end;
            }
        } else {
            while (pos.floor() as usize) + 1 < self.carry.len() {
                let a = pos.floor() as usize;
                let t = (pos - a as f64) as f32;
                let x0 = if self.carry[a].is_finite() { self.carry[a] } else { 0.0 };
                let x1 = if self.carry[a + 1].is_finite() { self.carry[a + 1] } else { 0.0 };
                out.push(x0 + (x1 - x0) * t);
                pos += ratio;
            }
        }
        let consumed = (pos.floor() as usize).min(self.carry.len());
        if consumed > 0 {
            self.carry.drain(..consumed);
            pos -= consumed as f64;
        }
        self.phase = pos;
    }
}

const MAX_QPC_CAPTURE_AHEAD: Duration = Duration::from_millis(20);
const MAX_QPC_CALLBACK_LAG: Duration = Duration::from_millis(1000);
const MAX_QPC_DRIFT: Duration = Duration::from_millis(500);

pub(crate) trait ClockPoint: Copy + Ord {
    fn elapsed_since(self, earlier: Self) -> Option<Duration>;
    fn checked_sub(self, dur: Duration) -> Option<Self>;
}

impl ClockPoint for cpal::StreamInstant {
    fn elapsed_since(self, earlier: Self) -> Option<Duration> {
        self.duration_since(&earlier)
    }

    fn checked_sub(self, dur: Duration) -> Option<Self> {
        self.sub(dur)
    }
}

#[derive(Clone, Debug)]
struct TrackClockState<T> {
    last_qpc: Option<T>,
    last_wall: Option<Instant>,
    qpc_broken: bool,
}

impl<T> Default for TrackClockState<T> {
    fn default() -> Self {
        Self {
            last_qpc: None,
            last_wall: None,
            qpc_broken: false,
        }
    }
}

#[derive(Clone, Debug)]
struct QpcTimeline<T = cpal::StreamInstant> {
    wall_origin: Option<Instant>,
    qpc_origin: Option<T>,
    mic: TrackClockState<T>,
    loopback: TrackClockState<T>,
}

impl<T> Default for QpcTimeline<T> {
    fn default() -> Self {
        Self {
            wall_origin: None,
            qpc_origin: None,
            mic: TrackClockState::default(),
            loopback: TrackClockState::default(),
        }
    }
}

impl<T: ClockPoint> QpcTimeline<T> {
    fn resolve_packet_start_16k(
        &mut self,
        is_loopback: bool,
        sample_count: usize,
        qpc_capture: Option<T>,
        qpc_callback: Option<T>,
        now: Instant,
    ) -> u64 {
        let packet_dur =
            Duration::from_secs_f64(sample_count as f64 / crate::speech::SAMPLE_RATE as f64);
        let wall_capture = now.checked_sub(packet_dur).unwrap_or(now);
        let wall_origin = *self.wall_origin.get_or_insert(wall_capture);
        let wall_elapsed = wall_capture.saturating_duration_since(wall_origin);

        let Some(cap) = qpc_capture else {
            return (wall_elapsed.as_secs_f64() * crate::speech::SAMPLE_RATE as f64).round() as u64;
        };

        let track = if is_loopback {
            &mut self.loopback
        } else {
            &mut self.mic
        };

        if track.qpc_broken {
            return (wall_elapsed.as_secs_f64() * crate::speech::SAMPLE_RATE as f64).round() as u64;
        }

        if let Some(cb) = qpc_callback {
            if cap
                .elapsed_since(cb)
                .is_some_and(|ahead| ahead > MAX_QPC_CAPTURE_AHEAD)
                || cb
                    .elapsed_since(cap)
                    .is_some_and(|lag| lag > MAX_QPC_CALLBACK_LAG)
            {
                track.qpc_broken = true;
                return (wall_elapsed.as_secs_f64() * crate::speech::SAMPLE_RATE as f64).round()
                    as u64;
            }
        }

        if let (Some(prev_qpc), Some(prev_wall)) = (track.last_qpc, track.last_wall) {
            match cap.elapsed_since(prev_qpc) {
                None => {
                    track.qpc_broken = true;
                    return (wall_elapsed.as_secs_f64() * crate::speech::SAMPLE_RATE as f64).round()
                        as u64;
                }
                Some(qpc_step) => {
                    let wall_step = now.saturating_duration_since(prev_wall);
                    if qpc_step.abs_diff(wall_step) > MAX_QPC_DRIFT {
                        track.qpc_broken = true;
                        return (wall_elapsed.as_secs_f64() * crate::speech::SAMPLE_RATE as f64)
                            .round() as u64;
                    }
                }
            }
        }

        if self.qpc_origin.is_none() {
            self.qpc_origin = cap.checked_sub(wall_elapsed).or(Some(cap));
        }

        let chosen_elapsed = if let Some(origin_qpc) = self.qpc_origin {
            if let Some(d) = cap.elapsed_since(origin_qpc) {
                if d.abs_diff(wall_elapsed) > MAX_QPC_DRIFT {
                    track.qpc_broken = true;
                    wall_elapsed
                } else {
                    d
                }
            } else if let Some(neg) = origin_qpc.elapsed_since(cap) {
                if neg > MAX_QPC_DRIFT {
                    track.qpc_broken = true;
                    wall_elapsed
                } else {
                    Duration::ZERO
                }
            } else {
                wall_elapsed
            }
        } else {
            wall_elapsed
        };

        if !track.qpc_broken {
            track.last_qpc = Some(cap);
            track.last_wall = Some(now);
        }

        (chosen_elapsed.as_secs_f64() * crate::speech::SAMPLE_RATE as f64).round() as u64
    }

    #[cfg(any(target_os = "macos", test))]
    fn resolve_wall_capture_16k(
        &mut self,
        sample_count: usize,
        hw_lag: Option<Duration>,
        now: Instant,
    ) -> u64 {
        let lag = hw_lag.unwrap_or_else(|| {
            Duration::from_secs_f64(sample_count as f64 / crate::speech::SAMPLE_RATE as f64)
        });
        let wall_capture = now.checked_sub(lag).unwrap_or(now);
        let wall_origin = *self.wall_origin.get_or_insert(wall_capture);
        let wall_elapsed = wall_capture.saturating_duration_since(wall_origin);
        (wall_elapsed.as_secs_f64() * crate::speech::SAMPLE_RATE as f64).round() as u64
    }
}

struct MeetingMixBuffer<T: ClockPoint = cpal::StreamInstant> {
    gen: u64,
    loopback_active: bool,
    mic_pending: Vec<f32>,
    loop_pending: Vec<f32>,
    mic_ready: Vec<f32>,
    loop_ready: Vec<f32>,
    base_sample_16k: u64,
    ready_start_sample_16k: u64,
    total_samples_16k: u64,
    dropped_samples: u64,
    max_buffered_samples: usize,
    last_mic_push: Option<Instant>,
    last_loop_push: Option<Instant>,
    sync: QpcTimeline<T>,
}

impl MeetingMixBuffer<cpal::StreamInstant> {
    fn new(max_buffered_samples: usize) -> Self {
        Self::new_with_clock(max_buffered_samples)
    }
}

impl<T: ClockPoint> MeetingMixBuffer<T> {
    fn new_with_clock(max_buffered_samples: usize) -> Self {
        Self {
            gen: 0,
            loopback_active: false,
            mic_pending: Vec::with_capacity(MEETING_SYNC_LAG_16K * 2),
            loop_pending: Vec::with_capacity(MEETING_SYNC_LAG_16K * 2),
            mic_ready: Vec::with_capacity(crate::speech::SAMPLE_RATE * 30),
            loop_ready: Vec::with_capacity(crate::speech::SAMPLE_RATE * 30),
            base_sample_16k: 0,
            ready_start_sample_16k: 0,
            total_samples_16k: 0,
            dropped_samples: 0,
            max_buffered_samples,
            last_mic_push: None,
            last_loop_push: None,
            sync: QpcTimeline::default(),
        }
    }

    fn reset_for_gen(&mut self, gen: u64) {
        self.gen = gen;
        self.loopback_active = false;
        self.mic_pending.clear();
        self.loop_pending.clear();
        self.mic_ready.clear();
        self.mic_ready.shrink_to(crate::speech::SAMPLE_RATE * 30);
        self.loop_ready.clear();
        self.loop_ready.shrink_to(crate::speech::SAMPLE_RATE * 30);
        self.base_sample_16k = 0;
        self.ready_start_sample_16k = 0;
        self.total_samples_16k = 0;
        self.dropped_samples = 0;
        self.last_mic_push = None;
        self.last_loop_push = None;
        self.sync = QpcTimeline::default();
    }

    fn set_loopback_active(&mut self, active: bool) {
        self.loopback_active = active;
        if active && self.loop_ready.len() < self.mic_ready.len() {
            self.loop_ready.resize(self.mic_ready.len(), 0.0);
        }
    }

    fn mic_is_stalled(&self, now: Instant) -> bool {
        match self.last_mic_push {
            None => true,
            Some(last) => now.saturating_duration_since(last) > MEETING_MIC_STALL_TIMEOUT,
        }
    }

    fn loop_is_stalled(&self, now: Instant) -> bool {
        match self.last_loop_push {
            None => true,
            Some(last) => now.saturating_duration_since(last) > MEETING_MIC_STALL_TIMEOUT,
        }
    }

    fn has_active_clock(&self) -> bool {
        self.sync.wall_origin.is_some()
    }

    #[cfg(test)]
    fn push_mic(&mut self, samples: &[f32]) {
        self.push_mic_at(samples, Instant::now());
    }

    #[cfg(test)]
    fn push_mic_at(&mut self, samples: &[f32], now: Instant) {
        if samples.is_empty() {
            return;
        }
        self.last_mic_push = Some(now);
        self.mic_pending.extend(samples.iter().map(|&s| if s.is_finite() { s } else { 0.0 }));
        self.flush_ready_at(now);
    }

    fn push_mic_with_clock(
        &mut self,
        samples: &[f32],
        qpc_capture: Option<T>,
        qpc_callback: Option<T>,
        now: Instant,
    ) {
        if samples.is_empty() {
            return;
        }
        self.last_mic_push = Some(now);
        let target_start =
            self.sync
                .resolve_packet_start_16k(false, samples.len(), qpc_capture, qpc_callback, now);
        let max_pending = self.max_buffered_samples.saturating_add(MEETING_SYNC_LAG_16K * 2);
        Self::append_aligned(
            &mut self.mic_pending,
            self.base_sample_16k,
            target_start,
            max_pending,
            samples,
        );
        self.flush_ready_at(now);
    }

    #[cfg(test)]
    fn push_loopback(&mut self, samples: &[f32]) {
        self.push_loop_at(samples, Instant::now());
    }

    #[cfg(test)]
    fn push_loop_at(&mut self, samples: &[f32], now: Instant) {
        if samples.is_empty() {
            return;
        }
        if !self.loopback_active {
            self.set_loopback_active(true);
        }
        self.last_loop_push = Some(now);
        let mic_len = self.mic_pending.len();
        let loop_len = self.loop_pending.len();
        // WASAPI loopback stops delivering packets during system audio silence.
        // When playback resumes, pad zeros so remote speech aligns onto the live mic timeline.
        if loop_len + samples.len() + MEETING_RESYNC_DRIFT_16K < mic_len {
            let target_start = mic_len.saturating_sub(samples.len());
            if target_start > loop_len {
                self.loop_pending.resize(target_start, 0.0);
            }
        }
        self.loop_pending
            .extend(samples.iter().map(|&s| if s.is_finite() { s } else { 0.0 }));

        let mic_len = self.mic_pending.len();
        let loop_len = self.loop_pending.len();
        if loop_len > mic_len + MEETING_SYNC_LAG_16K * 2 {
            if self.mic_is_stalled(now) {
                // Mic is silent/stalled (> 500 ms or never pushed): flush loopback into
                // output with zero mic samples instead of discarding remote speech.
                let flush = loop_len.saturating_sub(MEETING_SYNC_LAG_16K);
                if flush > 0 {
                    self.mix_prefix(flush);
                }
            } else {
                // Mic is actively pushing (<= 500 ms): clamp loopback drift/bursts.
                let excess = loop_len - (mic_len + MEETING_SYNC_LAG_16K);
                self.loop_pending.drain(..excess);
            }
        }
    }

    fn push_loop_with_clock(
        &mut self,
        samples: &[f32],
        qpc_capture: Option<T>,
        qpc_callback: Option<T>,
        now: Instant,
    ) {
        if samples.is_empty() {
            return;
        }
        if !self.loopback_active {
            self.set_loopback_active(true);
        }
        self.last_loop_push = Some(now);
        let target_start =
            self.sync
                .resolve_packet_start_16k(true, samples.len(), qpc_capture, qpc_callback, now);
        let max_pending = self.max_buffered_samples.saturating_add(MEETING_SYNC_LAG_16K * 2);
        Self::append_aligned(
            &mut self.loop_pending,
            self.base_sample_16k,
            target_start,
            max_pending,
            samples,
        );
        self.flush_ready_at(now);
    }

    #[cfg(any(target_os = "macos", test))]
    fn push_loop_with_wall_lag(
        &mut self,
        samples: &[f32],
        hw_lag: Option<Duration>,
        now: Instant,
    ) {
        if samples.is_empty() {
            return;
        }
        if !self.loopback_active {
            self.set_loopback_active(true);
        }
        self.last_loop_push = Some(now);
        let target_start = self.sync.resolve_wall_capture_16k(samples.len(), hw_lag, now);
        let max_pending = self.max_buffered_samples.saturating_add(MEETING_SYNC_LAG_16K * 2);
        Self::append_aligned(
            &mut self.loop_pending,
            self.base_sample_16k,
            target_start,
            max_pending,
            samples,
        );
        self.flush_ready_at(now);
    }

    fn append_aligned(
        pending: &mut Vec<f32>,
        base_sample_16k: u64,
        target_start: u64,
        max_pending: usize,
        samples: &[f32],
    ) {
        let cur_end = base_sample_16k + pending.len() as u64;
        if target_start > cur_end {
            let gap = (target_start - cur_end) as usize;
            let initial_align = pending.is_empty() && base_sample_16k == 0;
            if initial_align || gap > MEETING_RESYNC_DRIFT_16K {
                let target_len = (target_start - base_sample_16k) as usize;
                let capped = target_len.min(max_pending);
                if capped > pending.len() {
                    pending.resize(capped, 0.0);
                }
            }
        }
        let room = max_pending.saturating_sub(pending.len());
        let take = samples.len().min(room);
        pending.extend(
            samples[..take]
                .iter()
                .map(|&s| if s.is_finite() { s } else { 0.0 }),
        );
    }

    fn flush_ready(&mut self) {
        self.flush_ready_at(Instant::now());
    }

    fn flush_ready_at(&mut self, now: Instant) {
        let ready = if !self.has_active_clock() || !self.loopback_active {
            self.mic_pending.len().saturating_sub(MEETING_SYNC_LAG_16K)
        } else {
            let mic_len = self.mic_pending.len();
            let loop_len = self.loop_pending.len();
            let mic_stalled = self.mic_is_stalled(now);
            let loop_stalled = self.loop_is_stalled(now);
            match (mic_stalled, loop_stalled) {
                (false, false) => mic_len.min(loop_len).saturating_sub(MEETING_SYNC_LAG_16K),
                (true, false) => loop_len.saturating_sub(MEETING_SYNC_LAG_16K),
                (false, true) => mic_len.saturating_sub(MEETING_SYNC_LAG_16K),
                (true, true) => mic_len.max(loop_len).saturating_sub(MEETING_SYNC_LAG_16K),
            }
        };
        if ready == 0 {
            return;
        }
        self.mix_prefix(ready);
    }

    fn mix_prefix(&mut self, count: usize) {
        let room = self.max_buffered_samples.saturating_sub(self.mic_ready.len());
        let to_store = count.min(room);
        for i in 0..to_store {
            let m = self
                .mic_pending
                .get(i)
                .copied()
                .filter(|x| x.is_finite())
                .unwrap_or(0.0);
            self.mic_ready.push(m);
            if self.loopback_active {
                let l = self
                    .loop_pending
                    .get(i)
                    .copied()
                    .filter(|x| x.is_finite())
                    .unwrap_or(0.0);
                self.loop_ready.push(l);
            }
        }
        if count > to_store {
            self.dropped_samples += (count - to_store) as u64;
        }
        let mic_drain = count.min(self.mic_pending.len());
        self.mic_pending.drain(..mic_drain);
        let loop_drain = count.min(self.loop_pending.len());
        self.loop_pending.drain(..loop_drain);
        self.base_sample_16k += count as u64;
        self.total_samples_16k += count as u64;
    }

    fn take_tracks(&mut self) -> MeetingTracksChunk {
        self.flush_ready();
        let start_sample = self.ready_start_sample_16k;
        let mic = std::mem::take(&mut self.mic_ready);
        let system = if self.loopback_active {
            std::mem::take(&mut self.loop_ready)
        } else {
            self.loop_ready.clear();
            Vec::new()
        };
        self.ready_start_sample_16k += mic.len() as u64;
        MeetingTracksChunk {
            start_sample,
            mic,
            system,
        }
    }

    fn finish_tracks(&mut self) -> MeetingTracksChunk {
        let remaining = self.mic_pending.len().max(self.loop_pending.len());
        if remaining > 0 {
            self.mix_prefix(remaining);
        }
        self.mic_pending.clear();
        self.loop_pending.clear();
        let start_sample = self.ready_start_sample_16k;
        let mic = std::mem::take(&mut self.mic_ready);
        let system = if self.loopback_active {
            std::mem::take(&mut self.loop_ready)
        } else {
            self.loop_ready.clear();
            Vec::new()
        };
        self.ready_start_sample_16k += mic.len() as u64;
        MeetingTracksChunk {
            start_sample,
            mic,
            system,
        }
    }

    fn take_chunk(&mut self) -> Vec<f32> {
        let tracks = self.take_tracks();
        mix_streams(&tracks.mic, &tracks.system)
    }

    #[cfg(test)]
    fn finish(&mut self) -> Vec<f32> {
        let tracks = self.finish_tracks();
        mix_streams(&tracks.mic, &tracks.system)
    }

    fn buffered_len(&self) -> usize {
        let pending_ready = if !self.has_active_clock() || !self.loopback_active {
            self.mic_pending.len().saturating_sub(MEETING_SYNC_LAG_16K)
        } else {
            let mic_len = self.mic_pending.len();
            let loop_len = self.loop_pending.len();
            let now = Instant::now();
            match (self.mic_is_stalled(now), self.loop_is_stalled(now)) {
                (false, false) => mic_len.min(loop_len).saturating_sub(MEETING_SYNC_LAG_16K),
                (true, false) => loop_len.saturating_sub(MEETING_SYNC_LAG_16K),
                (false, true) => mic_len.saturating_sub(MEETING_SYNC_LAG_16K),
                (true, true) => mic_len.max(loop_len).saturating_sub(MEETING_SYNC_LAG_16K),
            }
        };
        self.mic_ready.len() + pending_ready
    }

    fn total_duration_secs(&self) -> u64 {
        let total =
            self.total_samples_16k + self.mic_pending.len().max(self.loop_pending.len()) as u64;
        total / crate::speech::SAMPLE_RATE as u64
    }
}

fn decay_stale_level(peak: f32, last_at: Option<Instant>, now: Instant) -> f32 {
    match last_at {
        None => 0.0,
        Some(t) => {
            let silence = now.saturating_duration_since(t);
            if silence <= MEETING_LEVEL_HOLD {
                peak
            } else {
                let over_secs = (silence - MEETING_LEVEL_HOLD).as_secs_f32();
                let decayed = peak * (-over_secs / MEETING_LEVEL_DECAY_TAU_SECS).exp();
                if decayed < MEETING_LEVEL_FLOOR {
                    0.0
                } else {
                    decayed
                }
            }
        }
    }
}

struct MeetingLevelState {
    mic_peak: f32,
    mic_rms: f32,
    last_mic_at: Option<Instant>,
    loop_peak: f32,
    loop_rms: f32,
    last_loop_at: Option<Instant>,
}

#[derive(Clone)]
struct MeetingLevels {
    state: Arc<Mutex<MeetingLevelState>>,
    combined: Arc<AtomicU32>,
    mic_out: Arc<AtomicU32>,
    loop_out: Arc<AtomicU32>,
    mic_lost: Arc<AtomicBool>,
    loop_lost: Arc<AtomicBool>,
}

impl MeetingLevels {
    #[cfg(test)]
    fn new(combined: Arc<AtomicU32>) -> Self {
        Self::new_with_channels(
            combined,
            Arc::new(AtomicU32::new(0)),
            Arc::new(AtomicU32::new(0)),
        )
    }

    fn new_with_channels(
        combined: Arc<AtomicU32>,
        mic_out: Arc<AtomicU32>,
        loop_out: Arc<AtomicU32>,
    ) -> Self {
        Self {
            state: Arc::new(Mutex::new(MeetingLevelState {
                mic_peak: 0.0,
                mic_rms: 0.0,
                last_mic_at: None,
                loop_peak: 0.0,
                loop_rms: 0.0,
                last_loop_at: None,
            })),
            combined,
            mic_out,
            loop_out,
            mic_lost: Arc::default(),
            loop_lost: Arc::default(),
        }
    }

    fn mark_lost(&self, is_loopback: bool) {
        let flag = if is_loopback { &self.loop_lost } else { &self.mic_lost };
        flag.store(true, Ordering::Release);
    }

    fn take_lost(&self, is_loopback: bool) -> bool {
        let flag = if is_loopback { &self.loop_lost } else { &self.mic_lost };
        flag.swap(false, Ordering::AcqRel)
    }

    fn reset(&self) {
        self.mic_lost.store(false, Ordering::Release);
        self.loop_lost.store(false, Ordering::Release);
        let mut st = self.state.lock().unwrap();
        st.mic_peak = 0.0;
        st.mic_rms = 0.0;
        st.last_mic_at = None;
        st.loop_peak = 0.0;
        st.loop_rms = 0.0;
        st.last_loop_at = None;
        self.combined.store(0, Ordering::Relaxed);
        self.mic_out.store(0, Ordering::Relaxed);
        self.loop_out.store(0, Ordering::Relaxed);
    }

    fn update_loopback(&self, rms: f32) {
        self.update_loopback_at(rms, Instant::now());
    }

    fn update_loopback_at(&self, rms: f32, now: Instant) {
        let rms = if rms.is_finite() { rms.max(0.0) } else { 0.0 };
        let mut st = self.state.lock().unwrap();
        st.loop_peak = rms;
        st.loop_rms = rms;
        st.last_loop_at = Some(now);
        st.mic_rms = decay_stale_level(st.mic_peak, st.last_mic_at, now);
        self.mic_out.store(st.mic_rms.to_bits(), Ordering::Relaxed);
        self.loop_out.store(st.loop_rms.to_bits(), Ordering::Relaxed);
        self.combined
            .store(st.loop_rms.max(st.mic_rms).to_bits(), Ordering::Relaxed);
    }

    fn update_mic(&self, rms: f32) {
        self.update_mic_at(rms, Instant::now());
    }

    fn update_mic_at(&self, rms: f32, now: Instant) {
        let rms = if rms.is_finite() { rms.max(0.0) } else { 0.0 };
        let mut st = self.state.lock().unwrap();
        st.mic_peak = rms;
        st.mic_rms = rms;
        st.last_mic_at = Some(now);
        st.loop_rms = decay_stale_level(st.loop_peak, st.last_loop_at, now);
        self.mic_out.store(st.mic_rms.to_bits(), Ordering::Relaxed);
        self.loop_out.store(st.loop_rms.to_bits(), Ordering::Relaxed);
        self.combined
            .store(st.mic_rms.max(st.loop_rms).to_bits(), Ordering::Relaxed);
    }

    #[cfg(test)]
    fn loop_level(&self) -> f32 {
        self.state.lock().unwrap().loop_rms
    }

    #[cfg(test)]
    fn combined_level(&self) -> f32 {
        f32::from_bits(self.combined.load(Ordering::Relaxed))
    }
}

enum MeetingCmd {
    Start(String, bool, u64, Arc<AtomicBool>, mpsc::Sender<Result<MeetingStartInfo, String>>),
    Stop(mpsc::Sender<MeetingTracksChunk>),
    Cancel,
}

#[cfg(target_os = "macos")]
type LoopbackStream = mac_loopback::MacLoopbackStream;

#[cfg(not(target_os = "macos"))]
type LoopbackStream = cpal::Stream;

/// One recorded device of a running meeting. `stream` is `None` while the device is gone.
struct MeetingSource<S> {
    stream: Option<S>,
    label: String,
    opened: Instant,
    /// How often this device was opened without any audio coming from it.
    silent_tries: u32,
    /// Nothing is coming from it, also after opening it again.
    silent: bool,
    /// The new Windows default that could not be opened, so the old device is still recorded.
    refused: Option<String>,
}

impl<S> MeetingSource<S> {
    fn new(stream: S, label: String) -> Self {
        Self { stream: Some(stream), label, opened: Instant::now(), silent_tries: 0, silent: false, refused: None }
    }

    /// Whether nothing has been heard for longer than `limit`, as when a device stops without an error.
    fn went_quiet(&mut self, last_audio: Option<Instant>, limit: Duration) -> bool {
        let heard = last_audio.is_some_and(|at| at >= self.opened);
        let silence = last_audio.map_or(self.opened, |at| at.max(self.opened)).elapsed();
        // One that stayed silent may only be slow to start, so opening it again waits longer.
        let patience = if self.silent_tries > 0 { limit * 3 } else { limit };
        let quiet = silence > patience;
        if heard {
            (self.silent_tries, self.silent) = (0, false);
        } else {
            // A Bluetooth headset can be slow to start, so one silent try is no reason to alarm anyone.
            self.silent |= self.silent_tries > 0 && silence > limit;
            self.silent_tries += u32::from(quiet);
        }
        quiet
    }

    /// Whether the speaker being recorded is gone. While Windows uses `default` instead, a quiet one
    /// is no sign of that: `follow` tries the new one and keeps this one if it cannot be opened.
    fn speaker_is_lost(&mut self, default: Option<&str>, last_audio: Option<Instant>, limit: Duration) -> bool {
        let quiet = self.went_quiet(last_audio, limit);
        default.is_none_or(|name| quiet && name == self.label)
    }

    /// Keep recording when a device changes or disappears. `wanted` is the current Windows default,
    /// or `None` when the user picked the device.
    fn follow(
        &mut self,
        lost: bool,
        wanted: Option<&str>,
        open: impl FnOnce() -> Result<(S, String), String>,
    ) {
        let moved = wanted.filter(|name| *name != self.label);
        if self.stream.is_some() && !lost && moved.is_none() {
            self.refused = None;
            return;
        }
        match open() {
            Ok((stream, label)) => {
                if self.stream.is_none() || self.label != label {
                    (self.silent_tries, self.silent) = (0, false);
                }
                self.stream = Some(stream);
                self.label = label;
                self.opened = Instant::now();
                self.refused = None;
            }
            Err(_) if lost => self.stream = None,
            // A device that still works is better than none.
            Err(_) => self.refused = moved.map(ToOwned::to_owned),
        }
    }
}

struct ActiveMeeting {
    /// The microphone picked in Settings. Empty means the Windows default.
    mic_name: String,
    mic: MeetingSource<cpal::Stream>,
    loopback: Option<MeetingSource<LoopbackStream>>,
    /// What the user was last told about the devices.
    told: MeetingDeviceNotice,
}

/// How often a running meeting checks that it still records the right devices.
const MEETING_DEVICE_CHECK: Duration = Duration::from_secs(2);
/// A working microphone sends audio all the time, even when the room is silent.
const MEETING_MIC_LOST_AFTER: Duration = Duration::from_secs(4);
/// A speaker sends nothing while nobody talks, so a quiet one is only opened again, to be sure.
const MEETING_SPEAKER_REOPEN_AFTER: Duration = Duration::from_secs(30);

fn follow_meeting_devices(
    active: &mut ActiveMeeting,
    mix: &Arc<Mutex<MeetingMixBuffer>>,
    levels: &MeetingLevels,
    mic_muted: &Arc<AtomicBool>,
) -> Option<MeetingDeviceNotice> {
    let host = cpal::default_host();
    let (last_mic, last_speaker) = {
        let mix = mix.lock().unwrap();
        (mix.last_mic_push, mix.last_loop_push)
    };
    let mic_quiet = active.mic.went_quiet(last_mic, MEETING_MIC_LOST_AFTER);
    let default_mic = active
        .mic_name
        .is_empty()
        .then(|| host.default_input_device().and_then(|d| d.name().ok()))
        .flatten();
    active.mic.follow(levels.take_lost(false) || mic_quiet, default_mic.as_deref(), || {
        open_meeting_mic(&host, &active.mic_name, mix.clone(), levels.clone(), mic_muted.clone())
    });
    if let Some(speaker) = &mut active.loopback {
        let default_speaker = host.default_output_device().and_then(|d| d.name().ok());
        // The Mac recorder listens to every output, so only Windows follows the default speaker.
        let gone = cfg!(windows)
            && speaker.speaker_is_lost(default_speaker.as_deref(), last_speaker, MEETING_SPEAKER_REOPEN_AFTER);
        let wanted = default_speaker.as_deref().filter(|_| cfg!(windows));
        speaker.follow(levels.take_lost(true) || gone, wanted, || {
            open_loopback_stream(&host, mix.clone(), levels.clone())
        });
    }
    let now = meeting_device_state(&active.mic, active.loopback.as_ref());
    (now != active.told).then(|| {
        active.told = now.clone();
        now
    })
}

fn meeting_device_state<M, L>(mic: &MeetingSource<M>, speaker: Option<&MeetingSource<L>>) -> MeetingDeviceNotice {
    let mic_down = mic.stream.is_none();
    let speaker_down = speaker.is_some_and(|s| s.stream.is_none());
    let mut problems: Vec<String> = Vec::new();
    if mic_down && speaker_down {
        problems.push("Not recording: the microphone and speaker are disconnected. Reconnect one to continue.".into());
    } else {
        if mic_down {
            problems.push("Microphone disconnected, so your voice is not being recorded. Reconnect it to continue.".into());
        } else if mic.silent {
            problems.push("Your microphone is sending no sound, so your voice is not being recorded. Check that it is switched on.".into());
        } else if let Some(new) = &mic.refused {
            problems.push(format!("Could not switch to the microphone {new}. Still recording {}.", mic.label));
        }
        if speaker_down {
            problems.push("Speaker disconnected, so other people are not being recorded. Reconnect it to continue.".into());
        } else if let Some((s, new)) = speaker.and_then(|s| Some((s, s.refused.as_ref()?))) {
            problems.push(format!(
                "Could not switch to the speaker {new}, so other people may not be recorded. Still recording {}.",
                s.label,
            ));
        }
    }
    if problems.is_empty() {
        let text = meeting_status_text(&mic.label, speaker.map(|s| s.label.as_str()));
        MeetingDeviceNotice { text, lost: false }
    } else {
        MeetingDeviceNotice { text: problems.join(" "), lost: true }
    }
}

/// Something about the recorded devices changed while a meeting was running.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeetingDeviceNotice {
    pub text: String,
    /// Someone may not be recorded until the user does something.
    pub lost: bool,
}

pub fn meeting_status_text(mic: &str, system: Option<&str>) -> String {
    match system {
        Some(system) => format!("Recording meeting ({mic} + {system})…"),
        None => format!("Recording meeting ({mic} · mic only)…"),
    }
}

/// Captures microphone + Windows WASAPI system-output loopback simultaneously on a dedicated thread,
/// keeping bounded synchronized 16 kHz mono tracks (or mic-only mono fallback) with incremental draining.
pub struct MeetingRecorder {
    tx: mpsc::Sender<MeetingCmd>,
    mix: Arc<Mutex<MeetingMixBuffer>>,
    notice: Arc<Mutex<Option<MeetingDeviceNotice>>>,
}

impl MeetingRecorder {
    pub fn spawn_with_channels(
        level: Arc<AtomicU32>,
        mic_level: Arc<AtomicU32>,
        system_level: Arc<AtomicU32>,
        mic_muted: Arc<AtomicBool>,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let mix = Arc::new(Mutex::new(MeetingMixBuffer::new(MEETING_MAX_SAMPLES_16K)));
        let mix_worker = mix.clone();
        let notice = Arc::new(Mutex::new(None));
        let notice_worker = notice.clone();
        std::thread::Builder::new()
            .name("meeting-audio".into())
            .spawn(move || {
                meeting_audio_thread(
                    rx, level, mic_level, system_level, mic_muted, mix_worker, notice_worker,
                )
            })
            .expect("meeting-audio thread");
        Self { tx, mix, notice }
    }

    /// What changed about the recorded devices since the last call, if anything.
    pub fn take_device_notice(&self) -> Option<MeetingDeviceNotice> {
        self.notice.lock().unwrap().take()
    }

    /// Start capturing the selected microphone and optionally default system output loopback
    /// tagged with `gen` so stale drain workers from earlier meetings cannot read or steal samples.
    /// If loopback is enabled but cannot be opened, falls back cleanly to mic-only with `loopback_active: false`.
    pub fn start_meeting_for_gen(
        &self,
        device: &str,
        include_system_audio: bool,
        gen: u64,
    ) -> Result<MeetingStartInfo, String> {
        crate::permissions::mic_check().map_err(|why| format!("Couldn't start recording: {why}."))?;
        let (t, r) = mpsc::channel();
        let abandoned = Arc::new(AtomicBool::new(false));
        let _ = self.tx.send(MeetingCmd::Start(
            device.to_string(),
            include_system_audio,
            gen,
            abandoned.clone(),
            t,
        ));
        match r.recv_timeout(Duration::from_secs(5)) {
            Ok(res) => res,
            Err(_) => {
                abandoned.store(true, Ordering::Release);
                Err("the meeting recorder didn't respond".into())
            }
        }
    }

    /// Drain synchronized 16 kHz mono tracks (`mic` and `system`) accumulated since the last call,
    /// atomically gated on `gen` so a detached drain thread from an earlier meeting gets nothing.
    pub fn take_tracks_16k_for_gen(&self, gen: u64) -> MeetingTracksChunk {
        let mut mix = self.mix.lock().unwrap();
        if mix.gen != gen {
            return MeetingTracksChunk::default();
        }
        mix.take_tracks()
    }

    /// Drain all ready mixed 16 kHz mono samples accumulated since the last call without stopping,
    /// atomically gated on `gen` so a detached drain thread from an earlier meeting gets nothing.
    #[cfg(test)]
    pub fn take_chunk_16k_for_gen(&self, gen: u64) -> Vec<f32> {
        let mut mix = self.mix.lock().unwrap();
        if mix.gen != gen {
            return Vec::new();
        }
        mix.take_chunk()
    }

    /// Number of mixed 16 kHz samples currently ready to drain for `gen`, or `0` if `gen` is stale.
    pub fn buffered_len_16k_for_gen(&self, gen: u64) -> usize {
        let mix = self.mix.lock().unwrap();
        if mix.gen != gen {
            return 0;
        }
        mix.buffered_len()
    }

    /// Total elapsed meeting audio duration in whole seconds for `gen`, or `None` if `gen` is stale.
    pub fn total_duration_secs_for_gen(&self, gen: u64) -> Option<u64> {
        let mix = self.mix.lock().unwrap();
        if mix.gen != gen {
            return None;
        }
        Some(mix.total_duration_secs())
    }

    /// Stop both capture streams and return any remaining undrained synchronized tracks.
    pub fn stop_tracks(&self) -> MeetingTracksChunk {
        self.stop_tracks_within(Duration::from_secs(5))
    }

    fn stop_tracks_within(&self, limit: Duration) -> MeetingTracksChunk {
        let (t, r) = mpsc::channel();
        let _ = self.tx.send(MeetingCmd::Stop(t));
        r.recv_timeout(limit).unwrap_or_else(|_| {
            // The recorder is still busy opening a device. The audio is here, so take it.
            let tail = self.mix.lock().unwrap().finish_tracks();
            if tail.mic.is_empty() && tail.system.is_empty() {
                // Unless the recorder took it a moment ago.
                return r.recv_timeout(Duration::from_millis(200)).unwrap_or(tail);
            }
            tail
        })
    }

    /// Stop both capture streams and discard any buffered audio.
    pub fn cancel(&self) {
        let _ = self.tx.send(MeetingCmd::Cancel);
    }
}

fn meeting_audio_thread(
    rx: mpsc::Receiver<MeetingCmd>,
    level: Arc<AtomicU32>,
    mic_level: Arc<AtomicU32>,
    system_level: Arc<AtomicU32>,
    mic_muted: Arc<AtomicBool>,
    mix: Arc<Mutex<MeetingMixBuffer>>,
    notice: Arc<Mutex<Option<MeetingDeviceNotice>>>,
) {
    let mut current: Option<ActiveMeeting> = None;
    let levels = MeetingLevels::new_with_channels(level, mic_level, system_level);

    loop {
        let cmd = match current.as_mut() {
            None => match rx.recv() {
                Ok(cmd) => cmd,
                Err(_) => break,
            },
            Some(active) => match rx.recv_timeout(MEETING_DEVICE_CHECK) {
                Ok(cmd) => cmd,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if let Some(news) = follow_meeting_devices(active, &mix, &levels, &mic_muted) {
                        *notice.lock().unwrap() = Some(news);
                    }
                    continue;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            },
        };
        match cmd {
            MeetingCmd::Start(device_name, include_system_audio, gen, abandoned, reply) => {
                current = None;
                *notice.lock().unwrap() = None;
                levels.reset();
                mic_muted.store(false, Ordering::Release);
                if abandoned.load(Ordering::Acquire) {
                    mix.lock().unwrap().reset_for_gen(0);
                    continue;
                }
                mix.lock().unwrap().reset_for_gen(gen);

                match open_meeting_streams(
                    &device_name,
                    include_system_audio,
                    mix.clone(),
                    levels.clone(),
                    mic_muted.clone(),
                    &abandoned,
                ) {
                    Ok((active, info)) => {
                        if abandoned.load(Ordering::Acquire) {
                            drop(active);
                            levels.reset();
                            mix.lock().unwrap().reset_for_gen(0);
                            continue;
                        }
                        mix.lock().unwrap().set_loopback_active(info.loopback_active);
                        if reply.send(Ok(info)).is_err() {
                            // Drop both streams before resetting levels and mix buffer.
                            drop(active);
                            levels.reset();
                            mix.lock().unwrap().reset_for_gen(0);
                        } else {
                            current = Some(active);
                        }
                    }
                    Err(e) => {
                        mix.lock().unwrap().reset_for_gen(0);
                        let _ = reply.send(Err(e));
                    }
                }
            }
            MeetingCmd::Stop(reply) => {
                // Drop both streams before draining the mix buffer so no callback runs after flush.
                drop(current.take());
                levels.reset();
                mic_muted.store(false, Ordering::Release);
                let tail = {
                    let mut guard = mix.lock().unwrap();
                    let tail = guard.finish_tracks();
                    guard.gen = 0;
                    tail
                };
                let _ = reply.send(tail);
            }
            MeetingCmd::Cancel => {
                drop(current.take());
                levels.reset();
                mic_muted.store(false, Ordering::Release);
                mix.lock().unwrap().reset_for_gen(0);
            }
        }
    }
}

fn open_meeting_mic(
    host: &cpal::Host,
    mic_name: &str,
    mix: Arc<Mutex<MeetingMixBuffer>>,
    levels: MeetingLevels,
    mic_muted: Arc<AtomicBool>,
) -> Result<(cpal::Stream, String), String> {
    let device = select_input(
        mic_name,
        || host.default_input_device(),
        |name| {
            host.input_devices()
                .ok()
                .and_then(|mut it| it.find(|d| d.name().map(|n| n == name).unwrap_or(false)))
        },
    )?;
    let label = device.name().unwrap_or_else(|_| "Microphone".into());
    let cfg = device
        .default_input_config()
        .map_err(|e| format!("microphone: {e}"))?;
    let fmt = cfg.sample_format();
    let config: cpal::StreamConfig = cfg.into();
    let stream =
        build_meeting_stream_any(&device, &config, fmt, mix, false, levels, Some(mic_muted))?;
    stream.play().map_err(|e| format!("microphone: {e}"))?;
    Ok((stream, label))
}

fn open_meeting_streams(
    mic_name: &str,
    include_system_audio: bool,
    mix: Arc<Mutex<MeetingMixBuffer>>,
    levels: MeetingLevels,
    mic_muted: Arc<AtomicBool>,
    abandoned: &AtomicBool,
) -> Result<(ActiveMeeting, MeetingStartInfo), String> {
    let host = cpal::default_host();
    let (mic_stream, mic_label) =
        open_meeting_mic(&host, mic_name, mix.clone(), levels.clone(), mic_muted)?;
    if abandoned.load(Ordering::Acquire) {
        drop(mic_stream);
        return Err("the meeting recorder didn't respond".into());
    }

    let (loopback_stream, loopback_label, loopback_warning) = if include_system_audio {
        match open_loopback_stream(&host, mix, levels) {
            Ok((stream, label)) => (Some(stream), Some(label), None),
            Err(reason) => (None, None, Some(reason)),
        }
    } else {
        (None, None, None)
    };

    let info = MeetingStartInfo {
        mic_label: mic_label.clone(),
        loopback_active: loopback_stream.is_some(),
        loopback_label: loopback_label.clone(),
        loopback_warning,
    };
    let mic = MeetingSource::new(mic_stream, mic_label);
    let loopback = loopback_stream.map(|stream| MeetingSource::new(stream, loopback_label.unwrap_or_default()));
    let told = meeting_device_state(&mic, loopback.as_ref());
    Ok((ActiveMeeting { mic_name: mic_name.to_owned(), mic, loopback, told }, info))
}

#[cfg(windows)]
fn open_loopback_stream(
    host: &cpal::Host,
    mix: Arc<Mutex<MeetingMixBuffer>>,
    levels: MeetingLevels,
) -> Result<(cpal::Stream, String), String> {
    let device = host
        .default_output_device()
        .ok_or_else(|| "no default speaker was found for system audio loopback".to_string())?;
    let label = device.name().unwrap_or_else(|_| "System audio".into());
    // On cpal 0.15 WASAPI, render endpoints expose their shared mix format via
    // `default_output_config()`, and `build_input_stream` sets `AUDCLNT_STREAMFLAGS_LOOPBACK`.
    let cfg = device
        .default_output_config()
        .map_err(|e| format!("system audio loopback unavailable: {e}"))?;
    let fmt = cfg.sample_format();
    let config: cpal::StreamConfig = cfg.into();
    let stream = build_meeting_stream_any(
        &device,
        &config,
        fmt,
        mix,
        true,
        levels,
        None,
    )?;
    stream
        .play()
        .map_err(|e| format!("system audio loopback couldn't start: {e}"))?;
    Ok((stream, label))
}

#[cfg(target_os = "macos")]
fn open_loopback_stream(
    _host: &cpal::Host,
    mix: Arc<Mutex<MeetingMixBuffer>>,
    levels: MeetingLevels,
) -> Result<(LoopbackStream, String), String> {
    mac_loopback::open_loopback_stream(mix, levels)
}

#[cfg(all(not(windows), not(target_os = "macos")))]
fn open_loopback_stream(
    _host: &cpal::Host,
    _mix: Arc<Mutex<MeetingMixBuffer>>,
    _levels: MeetingLevels,
) -> Result<(LoopbackStream, String), String> {
    Err("System audio loopback is not supported on this OS.".into())
}

#[cfg(target_os = "macos")]
pub(crate) mod mac_loopback {
    use super::{MeetingLevels, MeetingMixBuffer, StreamResampler, MAX_QPC_CALLBACK_LAG};
    use objc2::rc::autoreleasepool;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2::{class, msg_send};
    use std::ffi::{c_char, c_void, CStr, CString};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    pub(super) const K_AUDIO_OBJECT_SYSTEM_OBJECT: u32 = 1;
    pub(super) const K_AUDIO_OBJECT_UNKNOWN: u32 = 0;
    pub(super) const K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL: u32 = u32::from_be_bytes(*b"glob");
    pub(super) const K_AUDIO_OBJECT_PROPERTY_SCOPE_INPUT: u32 = u32::from_be_bytes(*b"inpt");
    pub(super) const K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN: u32 = 0;
    pub(super) const K_AUDIO_OBJECT_PROPERTY_NAME: u32 = u32::from_be_bytes(*b"lnam");
    pub(super) const K_AUDIO_HARDWARE_PROPERTY_DEFAULT_OUTPUT_DEVICE: u32 =
        u32::from_be_bytes(*b"dOut");
    pub(super) const K_AUDIO_HARDWARE_PROPERTY_TRANSLATE_PID_TO_PROCESS_OBJECT: u32 =
        u32::from_be_bytes(*b"id2p");
    pub(super) const K_AUDIO_DEVICE_PROPERTY_DEVICE_UID: u32 = u32::from_be_bytes(*b"uid ");
    pub(super) const K_AUDIO_DEVICE_PROPERTY_STREAM_FORMAT: u32 = u32::from_be_bytes(*b"sfmt");
    pub(super) const K_AUDIO_TAP_PROPERTY_UID: u32 = u32::from_be_bytes(*b"tuid");
    pub(super) const K_AUDIO_TAP_PROPERTY_FORMAT: u32 = u32::from_be_bytes(*b"tfmt");
    pub(super) const K_AUDIO_FORMAT_LINEAR_PCM: u32 = u32::from_be_bytes(*b"lpcm");
    pub(super) const K_AUDIO_FORMAT_FLAG_IS_FLOAT: u32 = 1 << 0;
    pub(super) const K_AUDIO_FORMAT_FLAG_IS_BIG_ENDIAN: u32 = 1 << 1;
    pub(super) const K_AUDIO_FORMAT_FLAG_IS_SIGNED_INTEGER: u32 = 1 << 2;
    pub(super) const K_AUDIO_FORMAT_FLAG_IS_NON_INTERLEAVED: u32 = 1 << 5;
    pub(super) const K_LINEAR_PCM_FORMAT_FLAGS_SAMPLE_FRACTION_MASK: u32 = 0x3F << 7;
    pub(super) const K_AUDIO_TIMESTAMP_HOST_TIME_VALID: u32 = 1 << 1;
    pub(super) const MAX_TAP_CHANNELS: usize = 16;
    pub(super) const MAX_CALLBACK_FRAMES: usize = 65_536;
    const LOOPBACK_UID_PREFIX: &str = "com.sczitzo.draftr.loopback.";

    type AudioObjectID = u32;
    type AudioDeviceIOProcID = *mut c_void;
    type AudioDeviceIOProc = unsafe extern "C" fn(
        in_device: AudioObjectID,
        in_now: *const AudioTimeStamp,
        in_input_data: *const AudioBufferList,
        in_input_time: *const AudioTimeStamp,
        out_output_data: *mut AudioBufferList,
        in_output_time: *const AudioTimeStamp,
        in_client_data: *mut c_void,
    ) -> i32;
    type CreateProcessTapFn =
        unsafe extern "C" fn(in_description: *mut AnyObject, out_tap_id: *mut AudioObjectID) -> i32;
    type DestroyProcessTapFn = unsafe extern "C" fn(in_tap_id: AudioObjectID) -> i32;

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub(super) struct AudioObjectPropertyAddress {
        pub m_selector: u32,
        pub m_scope: u32,
        pub m_element: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub(super) struct AudioStreamBasicDescription {
        pub m_sample_rate: f64,
        pub m_format_id: u32,
        pub m_format_flags: u32,
        pub m_bytes_per_packet: u32,
        pub m_frames_per_packet: u32,
        pub m_bytes_per_frame: u32,
        pub m_channels_per_frame: u32,
        pub m_bits_per_channel: u32,
        pub m_reserved: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub(super) struct AudioBuffer {
        pub m_number_channels: u32,
        pub m_data_byte_size: u32,
        pub m_data: *mut c_void,
    }

    #[repr(C)]
    pub(super) struct AudioBufferList {
        pub m_number_buffers: u32,
        pub m_buffers: [AudioBuffer; 1],
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub(super) struct SMPTETime {
        pub m_subframes: i16,
        pub m_subframe_divisor: i16,
        pub m_counter: u32,
        pub m_type: u32,
        pub m_flags: u32,
        pub m_hours: i16,
        pub m_minutes: i16,
        pub m_seconds: i16,
        pub m_frames: i16,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub(super) struct AudioTimeStamp {
        pub m_sample_time: f64,
        pub m_host_time: u64,
        pub m_rate_scalar: f64,
        pub m_word_clock_time: u64,
        pub m_smpte_time: SMPTETime,
        pub m_flags: u32,
        pub m_reserved: u32,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(super) enum TapSampleKind {
        Float32,
        Int16,
        Int32,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(super) struct TapPcmSpec {
        pub sample_rate: u32,
        pub channels: usize,
        pub kind: TapSampleKind,
        pub planar: bool,
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRelease(cf: *const c_void);
    }

    #[link(name = "Foundation", kind = "framework")]
    extern "C" {}

    #[link(name = "CoreAudio", kind = "framework")]
    extern "C" {
        pub(super) fn AudioConvertHostTimeToNanos(in_host_time: u64) -> u64;
        fn AudioObjectGetPropertyData(
            in_object_id: AudioObjectID,
            in_address: *const AudioObjectPropertyAddress,
            in_qualifier_data_size: u32,
            in_qualifier_data: *const c_void,
            io_data_size: *mut u32,
            out_data: *mut c_void,
        ) -> i32;
        fn AudioHardwareCreateAggregateDevice(
            in_description: *const c_void,
            out_device_id: *mut AudioObjectID,
        ) -> i32;
        fn AudioHardwareDestroyAggregateDevice(in_device_id: AudioObjectID) -> i32;
        fn AudioDeviceCreateIOProcID(
            in_device: AudioObjectID,
            in_proc: AudioDeviceIOProc,
            in_client_data: *mut c_void,
            out_io_proc_id: *mut AudioDeviceIOProcID,
        ) -> i32;
        fn AudioDeviceDestroyIOProcID(
            in_device: AudioObjectID,
            in_io_proc_id: AudioDeviceIOProcID,
        ) -> i32;
        fn AudioDeviceStart(in_device: AudioObjectID, in_proc_id: AudioDeviceIOProcID) -> i32;
        fn AudioDeviceStop(in_device: AudioObjectID, in_proc_id: AudioDeviceIOProcID) -> i32;
    }

    /// Resolve macOS 14.2+ CoreAudio Process Tap symbols dynamically so older macOS
    /// versions never crash at `dyld` startup before our runtime version check runs.
    pub(super) fn resolve_process_tap_fns() -> Option<(CreateProcessTapFn, DestroyProcessTapFn)> {
        let create_sym = unsafe {
            libc::dlsym(libc::RTLD_DEFAULT, c"AudioHardwareCreateProcessTap".as_ptr())
        };
        let destroy_sym = unsafe {
            libc::dlsym(libc::RTLD_DEFAULT, c"AudioHardwareDestroyProcessTap".as_ptr())
        };
        if create_sym.is_null() || destroy_sym.is_null() {
            return None;
        }
        // SAFETY: Both symbol signatures are verified against MacOSX.sdk
        // `CoreAudio/AudioHardwareTapping.h` (`API_AVAILABLE(macos(14.2))`).
        let create_fn: CreateProcessTapFn = unsafe { std::mem::transmute(create_sym) };
        let destroy_fn: DestroyProcessTapFn = unsafe { std::mem::transmute(destroy_sym) };
        Some((create_fn, destroy_fn))
    }

    pub(super) fn validate_tap_asbd(asbd: &AudioStreamBasicDescription) -> Result<TapPcmSpec, String> {
        if asbd.m_format_id != K_AUDIO_FORMAT_LINEAR_PCM {
            return Err("system audio tap returned a non-PCM format".into());
        }
        if (asbd.m_format_flags & K_AUDIO_FORMAT_FLAG_IS_BIG_ENDIAN) != 0 {
            return Err("system audio tap returned unsupported big-endian PCM".into());
        }
        if (asbd.m_format_flags & K_LINEAR_PCM_FORMAT_FLAGS_SAMPLE_FRACTION_MASK) != 0 {
            return Err("system audio tap returned unsupported fixed-point PCM".into());
        }
        if asbd.m_frames_per_packet != 1 {
            return Err(format!(
                "system audio tap returned unsupported frames-per-packet ({})",
                asbd.m_frames_per_packet
            ));
        }
        if !asbd.m_sample_rate.is_finite() || !(4_000.0..=384_000.0).contains(&asbd.m_sample_rate) {
            return Err(format!(
                "system audio tap returned unsupported sample rate ({})",
                asbd.m_sample_rate
            ));
        }
        let channels = asbd.m_channels_per_frame as usize;
        if !(1..=MAX_TAP_CHANNELS).contains(&channels) {
            return Err(format!(
                "system audio tap returned unsupported channel count ({channels})"
            ));
        }
        let is_float = (asbd.m_format_flags & K_AUDIO_FORMAT_FLAG_IS_FLOAT) != 0;
        let is_signed = (asbd.m_format_flags & K_AUDIO_FORMAT_FLAG_IS_SIGNED_INTEGER) != 0;
        let kind = match (is_float, is_signed, asbd.m_bits_per_channel) {
            (true, _, 32) => TapSampleKind::Float32,
            (false, true, 16) => TapSampleKind::Int16,
            (false, true, 32) => TapSampleKind::Int32,
            _ => {
                return Err(format!(
                    "system audio tap returned unsupported PCM bit depth ({}-bit, flags 0x{:x})",
                    asbd.m_bits_per_channel, asbd.m_format_flags
                ));
            }
        };
        let planar = (asbd.m_format_flags & K_AUDIO_FORMAT_FLAG_IS_NON_INTERLEAVED) != 0;
        let sb = sample_bytes(kind);
        let expected_bpf = if planar { sb } else { channels * sb };
        if asbd.m_bytes_per_frame != 0 && asbd.m_bytes_per_frame as usize != expected_bpf {
            return Err(format!(
                "system audio tap returned unpacked PCM stride ({} bytes/frame, expected {expected_bpf})",
                asbd.m_bytes_per_frame
            ));
        }
        Ok(TapPcmSpec {
            sample_rate: asbd.m_sample_rate.round() as u32,
            channels,
            kind,
            planar,
        })
    }

    #[inline]
    fn sample_bytes(kind: TapSampleKind) -> usize {
        match kind {
            TapSampleKind::Float32 | TapSampleKind::Int32 => 4,
            TapSampleKind::Int16 => 2,
        }
    }

    #[inline]
    fn read_sample(bytes: &[u8], offset: usize, kind: TapSampleKind) -> f32 {
        match kind {
            TapSampleKind::Float32 => {
                let s = f32::from_ne_bytes([
                    bytes[offset],
                    bytes[offset + 1],
                    bytes[offset + 2],
                    bytes[offset + 3],
                ]);
                if s.is_finite() { s } else { 0.0 }
            }
            TapSampleKind::Int16 => {
                let v = i16::from_ne_bytes([bytes[offset], bytes[offset + 1]]);
                (v as f32) / 32_768.0
            }
            TapSampleKind::Int32 => {
                let v = i32::from_ne_bytes([
                    bytes[offset],
                    bytes[offset + 1],
                    bytes[offset + 2],
                    bytes[offset + 3],
                ]);
                ((v as f64) / 2_147_483_648.0) as f32
            }
        }
    }

    /// Decodes a CoreAudio `AudioBufferList` into finite mono `f32` samples in `out_mono`.
    ///
    /// # Safety
    /// If `list` is non-null, it must be properly aligned and point to a valid `AudioBufferList`
    /// with at least `(*list).m_number_buffers` initialized `AudioBuffer` entries whose non-null
    /// `m_data` pointers remain valid for `m_data_byte_size` bytes for the duration of this call.
    pub(super) unsafe fn decode_coreaudio_buffer_list_to_mono(
        list: *const AudioBufferList,
        spec: TapPcmSpec,
        out_mono: &mut Vec<f32>,
    ) {
        out_mono.clear();
        if list.is_null() {
            return;
        }
        let n_bufs = (*list).m_number_buffers as usize;
        if n_bufs == 0 {
            return;
        }
        // Derive provenance from `list: *const AudioBufferList` (never `&(*list).m_buffers[0]`)
        // so indexing trailing buffers `1..n_bufs` at offset `8 + i * 16` is sound.
        let first_buf = std::ptr::addr_of!((*list).m_buffers).cast::<AudioBuffer>();
        let sb = sample_bytes(spec.kind);

        if spec.planar {
            if n_bufs < spec.channels || spec.channels == 0 || spec.channels > MAX_TAP_CHANNELS {
                return;
            }
            let num_ch = spec.channels;
            let mut slices: [&[u8]; MAX_TAP_CHANNELS] = [&[]; MAX_TAP_CHANNELS];
            let mut min_frames = usize::MAX;
            for (i, slot) in slices.iter_mut().enumerate().take(num_ch) {
                let buf = *first_buf.add(i);
                if buf.m_number_channels != 1 || buf.m_data.is_null() || buf.m_data_byte_size == 0 {
                    return;
                }
                let byte_len = buf.m_data_byte_size as usize;
                let frames = byte_len / sb;
                if frames == 0 || frames > MAX_CALLBACK_FRAMES {
                    return;
                }
                min_frames = min_frames.min(frames);
                *slot = std::slice::from_raw_parts(buf.m_data.cast::<u8>(), byte_len);
            }
            let inv_ch = 1.0 / (num_ch as f32);
            out_mono.reserve(min_frames);
            for frame in 0..min_frames {
                let off = frame * sb;
                let mut sum = 0.0f32;
                for slice in slices.iter().take(num_ch) {
                    sum += read_sample(slice, off, spec.kind);
                }
                let s = sum * inv_ch;
                out_mono.push(if s.is_finite() { s } else { 0.0 });
            }
        } else {
            if n_bufs != 1 {
                return;
            }
            let buf = *first_buf;
            if buf.m_data.is_null() || buf.m_data_byte_size == 0 {
                return;
            }
            let ch = if buf.m_number_channels > 0 {
                let reported = buf.m_number_channels as usize;
                if reported > MAX_TAP_CHANNELS {
                    return;
                }
                reported
            } else {
                spec.channels.clamp(1, MAX_TAP_CHANNELS)
            };
            let frame_bytes = ch * sb;
            let byte_len = buf.m_data_byte_size as usize;
            let frames = byte_len / frame_bytes;
            if frames == 0 || frames > MAX_CALLBACK_FRAMES {
                return;
            }
            let bytes = std::slice::from_raw_parts(buf.m_data.cast::<u8>(), byte_len);
            let inv_ch = 1.0 / (ch as f32);
            out_mono.reserve(frames);
            for frame in 0..frames {
                let base = frame * frame_bytes;
                let mut sum = 0.0f32;
                for c in 0..ch {
                    sum += read_sample(bytes, base + c * sb, spec.kind);
                }
                let s = sum * inv_ch;
                out_mono.push(if s.is_finite() { s } else { 0.0 });
            }
        }
    }

    /// Converts a CoreAudio `AudioTimeStamp` host-time field to nanoseconds.
    ///
    /// # Safety
    /// If `ts` is non-null, it must be properly aligned and point to a valid `AudioTimeStamp`.
    pub(super) unsafe fn host_time_to_nanos(ts: *const AudioTimeStamp) -> Option<u64> {
        if ts.is_null() {
            return None;
        }
        let (flags, host_time) = ((*ts).m_flags, (*ts).m_host_time);
        if (flags & K_AUDIO_TIMESTAMP_HOST_TIME_VALID) == 0 || host_time == 0 {
            return None;
        }
        Some(AudioConvertHostTimeToNanos(host_time))
    }

    /// Computes CoreAudio capture latency (`in_now - in_input_time`), bounded by `MAX_QPC_CALLBACK_LAG`.
    ///
    /// # Safety
    /// Any non-null pointer passed for `in_input_time` or `in_now` must be properly aligned and
    /// point to a valid `AudioTimeStamp`.
    pub(super) unsafe fn capture_lag_from_timestamps(
        in_input_time: *const AudioTimeStamp,
        in_now: *const AudioTimeStamp,
    ) -> Option<Duration> {
        let cap_ns = host_time_to_nanos(in_input_time)?;
        let now_ns = host_time_to_nanos(in_now)?;
        let diff = now_ns.checked_sub(cap_ns)?;
        let lag = Duration::from_nanos(diff);
        if lag <= MAX_QPC_CALLBACK_LAG {
            Some(lag)
        } else {
            None
        }
    }

    fn get_audio_property<T: Copy + Default>(
        obj_id: AudioObjectID,
        selector: u32,
        scope: u32,
        qualifier: Option<(*const c_void, u32)>,
    ) -> Option<T> {
        let addr = AudioObjectPropertyAddress {
            m_selector: selector,
            m_scope: scope,
            m_element: K_AUDIO_OBJECT_PROPERTY_ELEMENT_MAIN,
        };
        let (q_ptr, q_size) = qualifier.unwrap_or((std::ptr::null(), 0));
        let mut out = T::default();
        let expected = std::mem::size_of::<T>() as u32;
        let mut size = expected;
        let status = unsafe {
            AudioObjectGetPropertyData(
                obj_id,
                &addr,
                q_size,
                q_ptr,
                &mut size,
                (&mut out as *mut T).cast::<c_void>(),
            )
        };
        if status == 0 && size == expected {
            Some(out)
        } else {
            None
        }
    }

    fn read_cf_string_property(obj_id: AudioObjectID, selector: u32, scope: u32) -> Option<String> {
        let raw_ptr = get_audio_property::<usize>(obj_id, selector, scope, None)?;
        let cf_str = raw_ptr as *const c_void;
        if cf_str.is_null() {
            return None;
        }
        let out = autoreleasepool(|_| unsafe {
            let cstr: *const c_char = msg_send![cf_str as *mut AnyObject, UTF8String];
            if cstr.is_null() {
                None
            } else {
                Some(CStr::from_ptr(cstr).to_string_lossy().into_owned())
            }
        });
        unsafe { CFRelease(cf_str) };
        out
    }

    unsafe fn ns_cstr(c: &CStr) -> Option<*mut AnyObject> {
        let ptr: *mut AnyObject = msg_send![class!(NSString), stringWithUTF8String: c.as_ptr()];
        (!ptr.is_null()).then_some(ptr)
    }

    unsafe fn ns_string(s: &str) -> Option<*mut AnyObject> {
        let clean = s.replace('\0', "");
        let cstr = CString::new(clean).ok()?;
        ns_cstr(&cstr)
    }

    fn default_output_device_info() -> Result<(String, Option<String>), String> {
        let dev_id = get_audio_property::<AudioObjectID>(
            K_AUDIO_OBJECT_SYSTEM_OBJECT,
            K_AUDIO_HARDWARE_PROPERTY_DEFAULT_OUTPUT_DEVICE,
            K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL,
            None,
        )
        .filter(|&id| id != K_AUDIO_OBJECT_UNKNOWN)
        .ok_or_else(|| "no default speaker was found for system audio loopback".to_string())?;
        let label = read_cf_string_property(
            dev_id,
            K_AUDIO_OBJECT_PROPERTY_NAME,
            K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL,
        )
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "System audio".into());
        let uid = read_cf_string_property(
            dev_id,
            K_AUDIO_DEVICE_PROPERTY_DEVICE_UID,
            K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL,
        )
        .filter(|s| !s.trim().is_empty());
        Ok((label, uid))
    }

    fn current_process_audio_object_id() -> Option<AudioObjectID> {
        let pid: i32 = unsafe { libc::getpid() };
        get_audio_property::<AudioObjectID>(
            K_AUDIO_OBJECT_SYSTEM_OBJECT,
            K_AUDIO_HARDWARE_PROPERTY_TRANSLATE_PID_TO_PROCESS_OBJECT,
            K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL,
            Some((
                (&pid as *const i32).cast::<c_void>(),
                std::mem::size_of::<i32>() as u32,
            )),
        )
        .filter(|&id| id != K_AUDIO_OBJECT_UNKNOWN)
    }

    struct MacTapCallbackCtx {
        spec: TapPcmSpec,
        resampler: StreamResampler,
        mono_scratch: Vec<f32>,
        out_16k: Vec<f32>,
        mix: Arc<Mutex<MeetingMixBuffer>>,
        levels: MeetingLevels,
        stopping: Arc<AtomicBool>,
    }

    unsafe extern "C" fn io_proc_cb(
        _in_device: AudioObjectID,
        in_now: *const AudioTimeStamp,
        in_input_data: *const AudioBufferList,
        in_input_time: *const AudioTimeStamp,
        _out_output_data: *mut AudioBufferList,
        _in_output_time: *const AudioTimeStamp,
        in_client_data: *mut c_void,
    ) -> i32 {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if in_client_data.is_null() || in_input_data.is_null() {
                return;
            }
            let ctx = &mut *in_client_data.cast::<MacTapCallbackCtx>();
            if ctx.stopping.load(Ordering::Acquire) {
                return;
            }
            decode_coreaudio_buffer_list_to_mono(in_input_data, ctx.spec, &mut ctx.mono_scratch);
            if ctx.mono_scratch.is_empty() {
                return;
            }
            let sum_sq: f32 = ctx.mono_scratch.iter().map(|&s| s * s).sum();
            let rms = (sum_sq / ctx.mono_scratch.len() as f32).sqrt();
            ctx.levels.update_loopback(rms);

            ctx.out_16k.clear();
            ctx.resampler.push(&ctx.mono_scratch, &mut ctx.out_16k);
            if ctx.out_16k.is_empty() {
                return;
            }
            let now = Instant::now();
            let hw_lag = capture_lag_from_timestamps(in_input_time, in_now);
            if let Ok(mut guard) = ctx.mix.lock() {
                guard.push_loop_with_wall_lag(&ctx.out_16k, hw_lag, now);
            }
        }));
        0
    }

    pub(super) struct MacLoopbackStream {
        destroy_tap_fn: DestroyProcessTapFn,
        tap_id: AudioObjectID,
        agg_id: AudioObjectID,
        io_proc_id: AudioDeviceIOProcID,
        ctx_ptr: *mut MacTapCallbackCtx,
        stopping: Arc<AtomicBool>,
        started: bool,
    }

    impl Drop for MacLoopbackStream {
        fn drop(&mut self) {
            self.stopping.store(true, Ordering::SeqCst);
            let mut safe_to_free_ctx = true;
            if self.started && self.agg_id != K_AUDIO_OBJECT_UNKNOWN && !self.io_proc_id.is_null() {
                unsafe {
                    let _ = AudioDeviceStop(self.agg_id, self.io_proc_id);
                }
            }
            if self.agg_id != K_AUDIO_OBJECT_UNKNOWN && !self.io_proc_id.is_null() {
                let st = unsafe { AudioDeviceDestroyIOProcID(self.agg_id, self.io_proc_id) };
                if self.started && st != 0 {
                    // Never risk UAF if CoreAudio refuses to unregister a started IOProc.
                    safe_to_free_ctx = false;
                }
            }
            if self.agg_id != K_AUDIO_OBJECT_UNKNOWN {
                unsafe {
                    let _ = AudioHardwareDestroyAggregateDevice(self.agg_id);
                }
            }
            if self.tap_id != K_AUDIO_OBJECT_UNKNOWN {
                unsafe {
                    let _ = (self.destroy_tap_fn)(self.tap_id);
                }
            }
            if safe_to_free_ctx && !self.ctx_ptr.is_null() {
                unsafe {
                    drop(Box::from_raw(self.ctx_ptr));
                }
            }
        }
    }

    pub(super) fn open_loopback_stream(
        mix: Arc<Mutex<MeetingMixBuffer>>,
        levels: MeetingLevels,
    ) -> Result<(MacLoopbackStream, String), String> {
        let (label, output_uid) = default_output_device_info()?;
        let Some((create_tap_fn, destroy_tap_fn)) = resolve_process_tap_fns() else {
            return Err(
                "System audio capture requires macOS 14.2 or newer (recording microphone only)."
                    .into(),
            );
        };
        let Some(tap_cls) = AnyClass::get(c"CATapDescription") else {
            return Err(
                "System audio capture requires macOS 14.2 or newer (recording microphone only)."
                    .into(),
            );
        };

        let stopping = Arc::new(AtomicBool::new(false));
        // Build `MacLoopbackStream` incrementally so a single `Drop` cleans up any partial step.
        let mut stream = MacLoopbackStream {
            destroy_tap_fn,
            tap_id: K_AUDIO_OBJECT_UNKNOWN,
            agg_id: K_AUDIO_OBJECT_UNKNOWN,
            io_proc_id: std::ptr::null_mut(),
            ctx_ptr: std::ptr::null_mut(),
            stopping: stopping.clone(),
            started: false,
        };

        let own_proc_obj = current_process_audio_object_id();
        let (tap_id, fallback_uuid) = autoreleasepool(|_| unsafe {
            let exclude_arr: *mut AnyObject = if let Some(proc_obj) = own_proc_obj {
                let num: *mut AnyObject =
                    msg_send![class!(NSNumber), numberWithUnsignedInt: proc_obj];
                if num.is_null() {
                    return Err("Could not allocate CoreAudio process ID wrapper.".to_string());
                }
                msg_send![class!(NSArray), arrayWithObject: num]
            } else {
                msg_send![class!(NSArray), array]
            };
            if exclude_arr.is_null() {
                return Err("Could not allocate CoreAudio exclusion list.".to_string());
            }
            let alloc: *mut AnyObject = msg_send![tap_cls, alloc];
            let desc: *mut AnyObject =
                msg_send![alloc, initMonoGlobalTapButExcludeProcesses: exclude_arr];
            if desc.is_null() {
                return Err("Could not create macOS CoreAudio process tap description.".to_string());
            }
            let _: *mut AnyObject = msg_send![desc, autorelease];

            let Some(ns_name) = ns_cstr(c"Draftr Meeting System Audio") else {
                return Err("Could not allocate CoreAudio tap name.".to_string());
            };
            let uuid: *mut AnyObject = msg_send![class!(NSUUID), UUID];
            if uuid.is_null() {
                return Err("Could not allocate CoreAudio tap UUID.".to_string());
            }
            let uuid_ns: *mut AnyObject = msg_send![uuid, UUIDString];
            let uuid_str = if uuid_ns.is_null() {
                String::new()
            } else {
                let uuid_cstr: *const c_char = msg_send![uuid_ns, UTF8String];
                if uuid_cstr.is_null() {
                    String::new()
                } else {
                    CStr::from_ptr(uuid_cstr).to_string_lossy().into_owned()
                }
            };
            let _: () = msg_send![desc, setName: ns_name];
            let _: () = msg_send![desc, setUUID: uuid];
            let _: () = msg_send![desc, setPrivate: Bool::YES];
            let _: () = msg_send![desc, setMuteBehavior: 0isize]; // CATapUnmuted

            let mut out_tap: AudioObjectID = K_AUDIO_OBJECT_UNKNOWN;
            let status = create_tap_fn(desc, &mut out_tap);
            if status != 0 || out_tap == K_AUDIO_OBJECT_UNKNOWN {
                return Err(format!(
                    "System audio capture isn't allowed or available (CoreAudio status {status}) — allow Draftr under System Settings → Privacy & Security → Screen & System Audio Recording (System Audio Recording Only)."
                ));
            }
            Ok((out_tap, uuid_str))
        })?;
        stream.tap_id = tap_id;

        let tap_uid = read_cf_string_property(
            tap_id,
            K_AUDIO_TAP_PROPERTY_UID,
            K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL,
        )
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(fallback_uuid);
        if tap_uid.is_empty() {
            return Err("CoreAudio process tap returned an empty UID.".into());
        }

        let agg_id = autoreleasepool(|_| unsafe {
            let ns_yes: *mut AnyObject = msg_send![class!(NSNumber), numberWithBool: Bool::YES];
            let ns_no: *mut AnyObject = msg_send![class!(NSNumber), numberWithBool: Bool::NO];
            let (Some(k_uid), Some(k_drift), Some(v_tap_uid)) =
                (ns_cstr(c"uid"), ns_cstr(c"drift"), ns_string(&tap_uid))
            else {
                return Err("Could not allocate CoreAudio sub-tap dictionary keys.".to_string());
            };
            if ns_yes.is_null() || ns_no.is_null() {
                return Err("Could not allocate CoreAudio boolean wrapper.".to_string());
            }
            let sub_tap_keys = [k_uid, k_drift];
            let sub_tap_vals = [v_tap_uid, ns_yes];
            let sub_tap_dict: *mut AnyObject = msg_send![
                class!(NSDictionary),
                dictionaryWithObjects: sub_tap_vals.as_ptr(),
                forKeys: sub_tap_keys.as_ptr(),
                count: 2usize
            ];
            if sub_tap_dict.is_null() {
                return Err("Could not build CoreAudio sub-tap dictionary.".to_string());
            }
            let tap_list: *mut AnyObject =
                msg_send![class!(NSArray), arrayWithObject: sub_tap_dict];
            if tap_list.is_null() {
                return Err("Could not build CoreAudio tap list.".to_string());
            }

            let agg_uid = format!("{LOOPBACK_UID_PREFIX}{tap_uid}");
            let (
                Some(k_name),
                Some(k_priv),
                Some(k_stacked),
                Some(k_autostart),
                Some(k_taps),
                Some(k_clock),
                Some(v_name),
                Some(v_agg_uid),
            ) = (
                ns_cstr(c"name"),
                ns_cstr(c"private"),
                ns_cstr(c"stacked"),
                ns_cstr(c"tapautostart"),
                ns_cstr(c"taps"),
                ns_cstr(c"clock"),
                ns_cstr(c"Draftr System Audio Tap"),
                ns_string(&agg_uid),
            )
            else {
                return Err("Could not allocate CoreAudio aggregate dictionary keys.".to_string());
            };

            let create_agg = |clock_uid: Option<&str>| -> Result<AudioObjectID, i32> {
                let mut keys = [
                    k_name,
                    k_uid,
                    k_priv,
                    k_stacked,
                    k_autostart,
                    k_taps,
                    std::ptr::null_mut(),
                ];
                let mut vals = [
                    v_name,
                    v_agg_uid,
                    ns_yes,
                    ns_no,
                    ns_yes,
                    tap_list,
                    std::ptr::null_mut(),
                ];
                let mut count = 6usize;
                if let Some(uid_str) = clock_uid {
                    if let Some(v_clock) = ns_string(uid_str) {
                        // Use `clock` (not `subdevices`) so AirPods/headset mic inputs are never
                        // opened or prepended to `inInputData`.
                        keys[count] = k_clock;
                        vals[count] = v_clock;
                        count += 1;
                    }
                }
                let agg_dict: *mut AnyObject = msg_send![
                    class!(NSDictionary),
                    dictionaryWithObjects: vals.as_ptr(),
                    forKeys: keys.as_ptr(),
                    count: count
                ];
                if agg_dict.is_null() {
                    return Err(-1);
                }
                let mut out_agg: AudioObjectID = K_AUDIO_OBJECT_UNKNOWN;
                let status =
                    AudioHardwareCreateAggregateDevice(agg_dict.cast::<c_void>(), &mut out_agg);
                if status == 0 && out_agg != K_AUDIO_OBJECT_UNKNOWN {
                    Ok(out_agg)
                } else {
                    Err(status)
                }
            };

            match output_uid.as_deref() {
                Some(uid_str) => create_agg(Some(uid_str)).or_else(|_| create_agg(None)),
                None => create_agg(None),
            }
            .map_err(|status| {
                format!("Could not create private CoreAudio tap device (status {status}).")
            })
        })?;
        stream.agg_id = agg_id;

        // Query the tap's own format first because `tap_id` always knows its PCM format
        // immediately, even before `tapautostart` receives its first audio packet.
        let asbd = get_audio_property::<AudioStreamBasicDescription>(
            tap_id,
            K_AUDIO_TAP_PROPERTY_FORMAT,
            K_AUDIO_OBJECT_PROPERTY_SCOPE_GLOBAL,
            None,
        )
        .or_else(|| {
            get_audio_property::<AudioStreamBasicDescription>(
                agg_id,
                K_AUDIO_DEVICE_PROPERTY_STREAM_FORMAT,
                K_AUDIO_OBJECT_PROPERTY_SCOPE_INPUT,
                None,
            )
        })
        .ok_or_else(|| "Could not read audio format from CoreAudio system tap.".to_string())?;
        let spec = validate_tap_asbd(&asbd)?;

        let ctx_box = Box::new(MacTapCallbackCtx {
            spec,
            resampler: StreamResampler::new(spec.sample_rate, crate::speech::SAMPLE_RATE as u32),
            mono_scratch: Vec::with_capacity(4096),
            out_16k: Vec::with_capacity(2048),
            mix,
            levels,
            stopping,
        });
        stream.ctx_ptr = Box::into_raw(ctx_box);

        let mut io_proc_id: AudioDeviceIOProcID = std::ptr::null_mut();
        let create_io_status = unsafe {
            AudioDeviceCreateIOProcID(
                agg_id,
                io_proc_cb,
                stream.ctx_ptr.cast::<c_void>(),
                &mut io_proc_id,
            )
        };
        if create_io_status != 0 || io_proc_id.is_null() {
            return Err(format!(
                "Could not attach CoreAudio system-audio callback (status {create_io_status})."
            ));
        }
        stream.io_proc_id = io_proc_id;

        let start_status = unsafe { AudioDeviceStart(agg_id, io_proc_id) };
        if start_status != 0 {
            return Err(format!(
                "System audio capture could not start (CoreAudio status {start_status}) — allow Draftr under System Settings → Privacy & Security → Screen & System Audio Recording (System Audio Recording Only)."
            ));
        }
        stream.started = true;
        Ok((stream, label))
    }
}

#[inline]
fn apply_mic_mute_gate(samples: &mut [f32], rms: f32, muted: bool) -> f32 {
    if muted {
        samples.fill(0.0);
        0.0
    } else {
        rms
    }
}

fn build_meeting_stream_any(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    fmt: cpal::SampleFormat,
    mix: Arc<Mutex<MeetingMixBuffer>>,
    is_loopback: bool,
    levels: MeetingLevels,
    mic_muted: Option<Arc<AtomicBool>>,
) -> Result<cpal::Stream, String> {
    match fmt {
        cpal::SampleFormat::F32 => build_meeting_stream::<f32>(
            device, config, mix, is_loopback, levels, mic_muted,
        ),
        cpal::SampleFormat::I16 => build_meeting_stream::<i16>(
            device, config, mix, is_loopback, levels, mic_muted,
        ),
        cpal::SampleFormat::U16 => build_meeting_stream::<u16>(
            device, config, mix, is_loopback, levels, mic_muted,
        ),
        cpal::SampleFormat::I32 => build_meeting_stream::<i32>(
            device, config, mix, is_loopback, levels, mic_muted,
        ),
        other => Err(format!(
            "{} format ({other:?}) isn't supported",
            if is_loopback { "system audio" } else { "microphone" }
        )),
    }
}

fn build_meeting_stream<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    mix: Arc<Mutex<MeetingMixBuffer>>,
    is_loopback: bool,
    levels: MeetingLevels,
    mic_muted: Option<Arc<AtomicBool>>,
) -> Result<cpal::Stream, String>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    let ch = config.channels.max(1) as usize;
    let rate = config.sample_rate.0;
    let mut resampler = StreamResampler::new(rate, crate::speech::SAMPLE_RATE as u32);
    let mut mono_scratch = Vec::with_capacity(1024);
    let mut out_16k = Vec::with_capacity(512);
    let source_name = if is_loopback { "system audio loopback" } else { "microphone" };
    let lost_levels = levels.clone();

    hush_look_sounds();
    device
        .build_input_stream(
            config,
            move |data: &[T], info: &cpal::InputCallbackInfo| {
                let ts = info.timestamp();
                let now = Instant::now();
                let muted = !is_loopback
                    && mic_muted
                        .as_ref()
                        .is_some_and(|flag| flag.load(Ordering::Relaxed));
                mono_scratch.clear();
                let mut sum_sq = 0f32;
                if muted {
                    let frames = data.chunks(ch).len();
                    mono_scratch.resize(frames, 0.0);
                } else {
                    for frame in data.chunks(ch) {
                        let s = frame
                            .iter()
                            .map(|x| <f32 as cpal::FromSample<T>>::from_sample_(*x))
                            .sum::<f32>()
                            / ch as f32;
                        let s = if s.is_finite() { s } else { 0.0 };
                        mono_scratch.push(s);
                        sum_sq += s * s;
                    }
                }
                if !mono_scratch.is_empty() {
                    let raw_rms = (sum_sq / mono_scratch.len() as f32).sqrt();
                    let rms = apply_mic_mute_gate(&mut mono_scratch, raw_rms, muted);
                    if is_loopback {
                        levels.update_loopback(rms);
                    } else {
                        levels.update_mic(rms);
                    }

                    out_16k.clear();
                    resampler.push(&mono_scratch, &mut out_16k);
                    if muted {
                        out_16k.fill(0.0);
                    }
                    if !out_16k.is_empty() {
                        let mut guard = mix.lock().unwrap();
                        if is_loopback {
                            guard.push_loop_with_clock(
                                &out_16k,
                                Some(ts.capture),
                                Some(ts.callback),
                                now,
                            );
                        } else {
                            guard.push_mic_with_clock(
                                &out_16k,
                                Some(ts.capture),
                                Some(ts.callback),
                                now,
                            );
                        }
                    }
                }
            },
            move |e| {
                eprintln!("meeting {source_name} error: {e}");
                lost_levels.mark_lost(is_loopback);
            },
            None,
        )
        .map_err(|e| format!("{source_name}: {e}"))
}

pub(crate) fn resample_recording(data: &[f32], rate: u32) -> Vec<f32> {
    resample(data, rate, crate::speech::SAMPLE_RATE as u32)
}

pub fn resample(data: &[f32], from: u32, to: u32) -> Vec<f32> {
    if data.is_empty() || from == 0 || to == 0 {
        return Vec::new();
    }
    if from == to {
        return data.to_vec();
    }
    let ratio = from as f64 / to as f64;
    let out_len = (data.len() as f64 / ratio).floor() as usize;
    let mut out = Vec::with_capacity(out_len);
    if ratio > 1.0 {
        // Downsampling: average the source samples that fall into each output slot.
        for i in 0..out_len {
            let a = (i as f64 * ratio) as usize;
            let b = (((i + 1) as f64 * ratio) as usize).min(data.len()).max(a + 1);
            out.push(data[a..b].iter().sum::<f32>() / (b - a) as f32);
        }
    } else {
        for i in 0..out_len {
            let pos = i as f64 * ratio;
            let a = pos as usize;
            let t = (pos - a as f64) as f32;
            let x0 = data[a];
            let x1 = *data.get(a + 1).unwrap_or(&x0);
            out.push(x0 + (x1 - x0) * t);
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cue {
    Start,
    Stop,
    Cancel,
    Error,
    Copied,
    DeliveryMissed,
}

#[allow(dead_code)]
pub fn play_cue(cue: Cue) {
    play_cue_pack(cue, "default");
}

pub fn play_cue_pack(cue: Cue, pack: &str) {
    let pack = pack.trim().to_ascii_lowercase();
    std::thread::spawn(move || {
        let _ = play(|rate| {
            let (total, mut next) = cue_samples_for_pack(cue, &pack, rate);
            (total, move || [next(); 2])
        });
    });
}

/// Goes up each time the microphone opens. Longer sounds that began earlier fade out when it does.
static MIC_OPENED: AtomicU32 = AtomicU32::new(0);
const HUSH_SECS: f32 = 0.025;

/// Quiets a redesign's sounds at once, so none of them ends up in a recording.
pub fn hush_look_sounds() {
    MIC_OPENED.fetch_add(1, Ordering::Relaxed);
}

/// Plays one of a redesign's own recordings.
pub fn play_look_sound(look: Look, night: bool, cue: Cue) {
    if cue == Cue::Start {
        hush_look_sounds();
    }
    let born = MIC_OPENED.load(Ordering::Relaxed);
    std::thread::spawn(move || {
        let _ = play(|rate| {
            let clip = sounds::render(look, night, cue, rate);
            let total = clip.len();
            let hush = move || MIC_OPENED.load(Ordering::Relaxed) != born;
            (total, fade_when(clip, rate, hush))
        });
    });
}

fn fade_when(clip: Vec<[f32; 2]>, rate: f32, hush: impl Fn() -> bool + Send) -> impl FnMut() -> [f32; 2] + Send {
    let mut left = 1.0_f32;
    let mut clip = clip.into_iter();
    move || {
        if hush() {
            left = (left - 1.0 / (HUSH_SECS * rate)).max(0.0);
        }
        clip.next().unwrap_or_default().map(|v| v * left)
    }
}

/// Plays samples on the default speaker. `make` gets the speaker's rate and gives back how many
/// samples there are and a source of left and right pairs.
fn play<N>(make: impl FnOnce(f32) -> (usize, N)) -> Result<(), String>
where
    N: FnMut() -> [f32; 2] + Send + 'static,
{
    let host = cpal::default_host();
    let device = host.default_output_device().ok_or("no speaker")?;
    let cfg = device.default_output_config().map_err(|e| e.to_string())?;
    let fmt = cfg.sample_format();
    let config: cpal::StreamConfig = cfg.into();
    let rate = config.sample_rate.0 as f32;
    let ch = config.channels.max(1) as usize;
    let (total, mut next) = make(rate);
    let stream = match fmt {
        cpal::SampleFormat::F32 => device.build_output_stream(
            &config,
            move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
                for frame in data.chunks_mut(ch) {
                    let v = next();
                    frame.iter_mut().zip(v.iter().cycle()).for_each(|(to, v)| *to = *v);
                }
            },
            |_| {},
            None,
        ),
        cpal::SampleFormat::I16 => device.build_output_stream(
            &config,
            move |data: &mut [i16], _: &cpal::OutputCallbackInfo| {
                for frame in data.chunks_mut(ch) {
                    let v = next().map(|v| (v * 32767.0) as i16);
                    frame.iter_mut().zip(v.iter().cycle()).for_each(|(to, v)| *to = *v);
                }
            },
            |_| {},
            None,
        ),
        _ => return Err("unsupported speaker format".into()),
    }
    .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    std::thread::sleep(Duration::from_secs_f32(total as f32 / rate + 0.12));
    Ok(())
}

pub(crate) fn cue_samples(cue: Cue, rate: f32) -> (usize, impl FnMut() -> f32) {
    let notes: &[f32] = match cue {
        Cue::Start => &[660.0, 880.0],
        Cue::Stop => &[880.0, 660.0],
        Cue::Cancel => &[440.0],
        Cue::Error => &[330.0, 330.0],
        Cue::Copied => &[880.0],
        Cue::DeliveryMissed => &[523.0, 392.0, 523.0],
    };
    let samples_per_note = (rate * 0.09) as usize;
    let total = samples_per_note * notes.len();
    let mut i = 0usize;
    let mut phase = 0f32;
    let next = move || {
        if i >= total {
            return 0.0;
        }
        let p = (i % samples_per_note) as f32 / samples_per_note as f32;
        let f = notes[i / samples_per_note];
        phase += std::f32::consts::TAU * f / rate;
        i += 1;
        0.16 * (std::f32::consts::PI * p).sin() * phase.sin()
    };
    (total, next)
}

pub(crate) fn cue_samples_for_pack(
    cue: Cue,
    pack: &str,
    rate: f32,
) -> (usize, Box<dyn FnMut() -> f32 + Send>) {
    match pack.trim().to_ascii_lowercase().as_str() {
        "soft" => {
            let notes: &[f32] = match cue {
                Cue::Start => &[495.0, 660.0],
                Cue::Stop => &[660.0, 495.0],
                Cue::Cancel => &[330.0],
                Cue::Error => &[247.5, 247.5],
                Cue::Copied => &[660.0],
                Cue::DeliveryMissed => &[392.25, 294.0, 392.25],
            };
            let samples_per_note = (rate * 0.11) as usize;
            let total = samples_per_note * notes.len();
            let mut i = 0usize;
            let mut phase = 0f32;
            (
                total,
                Box::new(move || {
                    if i >= total {
                        return 0.0;
                    }
                    let p = (i % samples_per_note) as f32 / samples_per_note as f32;
                    let f = notes[i / samples_per_note];
                    phase += std::f32::consts::TAU * f / rate;
                    i += 1;
                    let env = 0.5 * (1.0 - (std::f32::consts::TAU * p).cos());
                    0.11 * env * phase.sin()
                }),
            )
        }
        "crisp" => {
            let notes: &[f32] = match cue {
                Cue::Start => &[825.0, 1100.0],
                Cue::Stop => &[1100.0, 825.0],
                Cue::Cancel => &[550.0],
                Cue::Error => &[412.5, 412.5],
                Cue::Copied => &[1100.0],
                Cue::DeliveryMissed => &[653.75, 490.0, 653.75],
            };
            let samples_per_note = (rate * 0.055) as usize;
            let total = samples_per_note * notes.len();
            let mut i = 0usize;
            let mut phase = 0f32;
            (
                total,
                Box::new(move || {
                    if i >= total {
                        return 0.0;
                    }
                    let p = (i % samples_per_note) as f32 / samples_per_note as f32;
                    let f = notes[i / samples_per_note];
                    phase += std::f32::consts::TAU * f / rate;
                    i += 1;
                    let decay = (1.0 - p) * (1.0 - p);
                    let env = (std::f32::consts::PI * p).sin() * decay;
                    0.15 * env * (phase.sin() + 0.22 * (2.0 * phase).sin())
                }),
            )
        }
        "minimal" => {
            let freq = match cue {
                Cue::Start | Cue::Copied => 520.0,
                Cue::Stop | Cue::DeliveryMissed => 420.0,
                Cue::Cancel | Cue::Error => 300.0,
            };
            let total = (rate * 0.038) as usize;
            let mut i = 0usize;
            let mut phase = 0f32;
            (
                total,
                Box::new(move || {
                    if i >= total {
                        return 0.0;
                    }
                    let p = i as f32 / total as f32;
                    phase += std::f32::consts::TAU * freq / rate;
                    i += 1;
                    0.09 * (std::f32::consts::PI * p).sin() * phase.sin()
                }),
            )
        }
        _ => {
            let (total, next) = cue_samples(cue, rate);
            (total, Box::new(next))
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_microphone_quiets_the_styles_before_it_opens() {
        let source = include_str!("audio.rs").replace("\r\n", "\n");
        let opens: Vec<&str> = source.split(concat!(".build_input", "_stream(\n")).collect();
        assert!(opens.len() > 3, "dictation, the microphone check and meetings");
        for before in &opens[..opens.len() - 1] {
            assert!(before.ends_with("hush_look_sounds();\n    device\n        "), "{}", &before[before.len() - 160..]);
        }
    }

    #[test]
    fn a_look_sound_is_gone_within_a_moment_of_the_microphone_opening() {
        let (rate, open_at) = (48_000.0, 1_000);
        let opened = std::sync::Arc::new(AtomicBool::new(false));
        let mic = opened.clone();
        let mut next = super::fade_when(vec![[0.5, -0.25]; 10_000], rate, move || mic.load(Ordering::Relaxed));
        let out: Vec<[f32; 2]> = (0..9_000)
            .map(|i| {
                opened.store(i >= open_at, Ordering::Relaxed);
                next()
            })
            .collect();
        assert!(out[..open_at].iter().all(|s| *s == [0.5, -0.25]), "untouched until then");
        let gone = open_at + (super::HUSH_SECS * rate) as usize + 1;
        assert!(out[gone..].iter().flatten().all(|v| *v == 0.0), "silent after {} ms", super::HUSH_SECS * 1000.0);
        assert!(out.windows(2).all(|w| (w[0][0] - w[1][0]).abs() < 0.01 || w[1] == [0.0; 2]), "no click");
    }

    use super::*;

    fn rms(xs: &[f32]) -> f32 {
        if xs.is_empty() {
            return 0.0;
        }
        (xs.iter().map(|&x| (x as f64) * (x as f64)).sum::<f64>() / xs.len() as f64).sqrt() as f32
    }

    #[test]
    fn silence_rms_returns_quiet_and_normal_thresholds() {
        assert_eq!(silence_rms(false), 0.004);
        assert_eq!(silence_rms(true), QUIET_SILENCE_RMS);
        assert_eq!(QUIET_SILENCE_RMS, 0.0012);
    }

    #[test]
    fn sound_pack_profiles_are_distinct_and_default_matches_cue_samples() {
        let rate = 48_000.0;
        let (n_def, mut f_def) = cue_samples(Cue::Start, rate);
        let ref_samples: Vec<f32> = (0..n_def).map(|_| f_def()).collect();

        let (n_pdef, mut f_pdef) = cue_samples_for_pack(Cue::Start, "default", rate);
        let pdef_samples: Vec<f32> = (0..n_pdef).map(|_| f_pdef()).collect();
        assert_eq!(n_def, n_pdef);
        assert_eq!(ref_samples, pdef_samples);

        let collect = |pack: &str| {
            let (n, mut f) = cue_samples_for_pack(Cue::Start, pack, rate);
            let xs: Vec<f32> = (0..n).map(|_| f()).collect();
            (n, rms(&xs))
        };
        let (n_soft, r_soft) = collect("soft");
        let (n_crisp, r_crisp) = collect("crisp");
        let (n_min, r_min) = collect("minimal");

        assert!(n_soft > n_def && n_crisp < n_def && n_min < n_crisp);
        assert!(r_soft > 0.01 && r_crisp > 0.01 && r_min > 0.01);
        assert!((r_soft - rms(&ref_samples)).abs() > 0.005);
    }

    #[test]
    fn quiet_gain_boosts_whisper_limits_peaks_and_preserves_silence() {
        // 1. Whisper-level sine wave (~0.015 peak) gets clean ~3.5x amplification.
        let mut whisper: Vec<f32> = (0..1600)
            .map(|i| 0.015 * (std::f32::consts::TAU * 300.0 * i as f32 / 16_000.0).sin())
            .collect();
        let before = rms(&whisper);
        apply_quiet_gain(&mut whisper);
        let after = rms(&whisper);
        let ratio = after / before;
        assert!(
            (ratio - 3.5).abs() < 0.05,
            "expected ~3.5x whisper boost, got {ratio:.3}x ({before:.5} -> {after:.5})"
        );

        // 2. Loud speech & extreme peaks stay smoothly bounded within [-0.95, 0.95].
        let mut loud = vec![0.4, -0.4, 0.85, -0.92, 1.5, -3.0, 10.0, -10.0];
        apply_quiet_gain(&mut loud);
        for &s in &loud {
            assert!(s.is_finite(), "output must be finite");
            assert!(
                (-0.95..=0.95).contains(&s),
                "soft limiter exceeded [-0.95, 0.95]: got {s}"
            );
        }
        assert!(loud[2] > 0.90 && loud[2] <= 0.95);
        assert!(loud[3] < -0.90 && loud[3] >= -0.95);

        // 3. Near-zero silence / noise floor is NOT amplified recklessly.
        let mut silence = vec![0.0001f32; 1600];
        apply_quiet_gain(&mut silence);
        assert!(
            rms(&silence) < 0.0002,
            "noise floor should remain quiet, got {}",
            rms(&silence)
        );
        let mut zeros = vec![0.0f32; 320];
        apply_quiet_gain(&mut zeros);
        assert!(zeros.iter().all(|&s| s == 0.0));

        // 4. Non-finite samples are sanitized to 0.0.
        let mut bad = vec![f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.02];
        apply_quiet_gain(&mut bad);
        assert!(bad.iter().all(|s| s.is_finite() && (-0.95..=0.95).contains(s)));
        assert_eq!(bad[0], 0.0);
        assert_eq!(bad[1], 0.0);
        assert_eq!(bad[2], 0.0);
    }

    #[test]
    fn live_tap_applies_quiet_gain_only_when_quiet_mode_enabled() {
        let raw_buf = Arc::new(Mutex::new(vec![0.02f32; 1600]));
        let tap = LiveTap::default();

        tap.set(Some(LiveTapState {
            buf: raw_buf.clone(),
            rate: 16_000,
            quiet_mode: false,
        }));
        let normal = tap.range_16k(0, 1600);
        assert!((rms(&normal) - 0.02).abs() < 0.001);

        tap.set(Some(LiveTapState {
            buf: raw_buf,
            rate: 16_000,
            quiet_mode: true,
        }));
        let boosted = tap.range_16k(0, 1600);
        assert!(
            (rms(&boosted) - 0.07).abs() < 0.002,
            "expected boosted LiveTap RMS ~0.07, got {}",
            rms(&boosted)
        );
    }

    #[test]
    fn stream_resampler_preserves_length_and_dc_across_chunk_boundaries() {
        let mut r44 = StreamResampler::new(44_100, 16_000);
        let mut out = Vec::new();
        for _ in 0..100 {
            let chunk = vec![0.25f32; 512];
            r44.push(&chunk, &mut out);
        }
        let expected = ((51_200f64) / (44_100.0 / 16_000.0)).floor() as usize;
        assert!(
            out.len().abs_diff(expected) <= 1,
            "expected ~{expected} samples, got {}",
            out.len()
        );
        assert!(out.iter().all(|&s| (s - 0.25).abs() < 1e-4));

        let mut r48 = StreamResampler::new(48_000, 16_000);
        let mut out48 = Vec::new();
        r48.push(&vec![0.5f32; 480], &mut out48);
        assert_eq!(out48.len(), 160);
        assert!(out48.iter().all(|&s| (s - 0.5).abs() < 1e-5));
    }

    #[test]
    fn mix_streams_balances_mic_and_loopback_with_soft_limiting() {
        let mic = vec![0.2, 0.8, -0.9, f32::NAN];
        let loopback = vec![0.0, 0.8, -0.9, 0.3];
        let mixed = mix_streams(&mic, &loopback);
        assert_eq!(mixed.len(), 4);
        assert!((mixed[0] - 0.2).abs() < 1e-5);
        assert!(mixed[1] > 0.90 && mixed[1] <= 0.95);
        assert!(mixed[2] < -0.90 && mixed[2] >= -0.95);
        assert!((mixed[3] - 0.3).abs() < 1e-5);
    }

    #[test]
    fn meeting_mix_buffer_drains_chunks_resyncs_loopback_and_enforces_cap() {
        let mut buf = MeetingMixBuffer::new(MEETING_MAX_SAMPLES_16K);

        // Push 1 second of mic audio only (simulating silent speakers).
        buf.push_mic(&vec![0.1f32; 16_000]);
        let chunk1 = buf.take_chunk();
        assert_eq!(chunk1.len(), 16_000 - MEETING_SYNC_LAG_16K);
        assert!(chunk1.iter().all(|&s| (s - 0.1).abs() < 1e-5));
        assert_eq!(buf.buffered_len(), 0);

        // Now push 160 samples of loopback audio after silence: should align near the live edge.
        buf.push_loopback(&vec![0.2f32; 160]);
        // Advance mic by 0.5s so the aligned loopback packet flushes out of the 250ms sync window.
        buf.push_mic(&vec![0.1f32; 8_000]);
        let chunk2 = buf.take_chunk();
        assert_eq!(chunk2.len(), 8_000);
        let mixed_count = chunk2.iter().filter(|&&s| (s - 0.3).abs() < 1e-4).count();
        assert_eq!(mixed_count, 160, "expected 160 aligned mic+loopback samples");

        let tail = buf.finish();
        assert_eq!(tail.len(), MEETING_SYNC_LAG_16K);
        assert_eq!(chunk1.len() + chunk2.len() + tail.len(), 24_000);
        assert_eq!(buf.total_duration_secs(), 1);

        // Verify hard buffer cap prevents unbounded memory growth if never drained.
        let mut capped = MeetingMixBuffer::new(1_000);
        capped.push_mic(&vec![0.1f32; 10_000]);
        let out = capped.finish();
        assert_eq!(out.len(), 1_000);
        assert!(capped.dropped_samples >= 9_000);
    }

    #[test]
    fn meeting_mix_buffer_advances_loopback_when_mic_stalls() {
        let t0 = Instant::now();

        // 1. Mic has never pushed (`last_mic_push == None`): loopback audio must advance
        //    into `mixed` with zero mic samples instead of being drained/discarded.
        let mut no_mic = MeetingMixBuffer::new(MEETING_MAX_SAMPLES_16K);
        for i in 0..150 {
            // 150 * 160 = 24_000 samples (1.5 s) of loopback audio.
            let t = t0 + Duration::from_millis(i * 10);
            no_mic.push_loop_at(&vec![0.25f32; 160], t);
        }
        let chunk = no_mic.take_chunk();
        assert!(
            chunk.len() >= 16_000,
            "expected loopback audio to advance into mixed when mic never pushed, got {} samples",
            chunk.len()
        );
        assert!(chunk.iter().all(|&s| (s - 0.25).abs() < 1e-5));
        let tail = no_mic.finish();
        assert_eq!(
            chunk.len() + tail.len(),
            24_000,
            "no loopback audio should be discarded when mic never pushed"
        );
        assert!(tail.iter().all(|&s| (s - 0.25).abs() < 1e-5));

        // 2. Mic pushed at t0, then stalls (> 500 ms silent): loopback audio must flush into
        //    `mixed` with zero mic samples after the buffered mic prefix.
        let mut stalled = MeetingMixBuffer::new(MEETING_MAX_SAMPLES_16K);
        stalled.push_mic_at(&vec![0.1f32; 16_000], t0);
        let initial = stalled.take_chunk();
        assert_eq!(initial.len(), 16_000 - MEETING_SYNC_LAG_16K);

        // Stall mic for > 500 ms, then stream 1.5 s of loopback audio.
        let stall_start = t0 + Duration::from_millis(600);
        for i in 0..150 {
            let t = stall_start + Duration::from_millis(i * 10);
            stalled.push_loop_at(&vec![0.3f32; 160], t);
        }
        let stalled_chunk = stalled.take_chunk();
        assert!(
            stalled_chunk.len() >= 16_000,
            "expected stalled-mic loopback to advance into mixed, got {} samples",
            stalled_chunk.len()
        );
        // Count pure-loopback (0.3) + overlapped (0.4) samples across chunk + tail.
        let stalled_tail = stalled.finish();
        let loop_samples: usize = stalled_chunk
            .iter()
            .chain(stalled_tail.iter())
            .filter(|&&s| (s - 0.3).abs() < 1e-4 || (s - 0.4).abs() < 1e-4)
            .count();
        assert_eq!(
            loop_samples, 24_000,
            "all 24_000 loopback samples must be preserved when mic stalls"
        );

        // 3. Active-mic drift clamping (<= 500 ms since last mic push): loopback excess
        //    must still be clamped instead of flushing zero-mic audio into `mixed`.
        let mut active = MeetingMixBuffer::new(MEETING_MAX_SAMPLES_16K);
        active.push_mic_at(&vec![0.1f32; 160], t0);
        // Push > 2 * MEETING_SYNC_LAG_16K of loopback at exact 500 ms boundary (still active).
        let active_t = t0 + Duration::from_millis(500);
        for _ in 0..100 {
            active.push_loop_at(&vec![0.25f32; 160], active_t);
        }
        assert!(
            active.take_chunk().is_empty(),
            "active mic (<= 500 ms) must not flush loopback with zero mic samples"
        );
        assert!(
            active.loop_pending.len() <= active.mic_pending.len() + MEETING_SYNC_LAG_16K * 2,
            "active mic drift clamping must bound loop_pending, got {}",
            active.loop_pending.len()
        );

        // Once clock advances past 500 ms without mic pushes, further loopback advances into mixed.
        let past_stall = t0 + Duration::from_millis(501);
        active.push_loop_at(&vec![0.25f32; 12_000], past_stall);
        assert!(
            !active.take_chunk().is_empty(),
            "loopback must flush into mixed once mic stall exceeds 500 ms"
        );

        // 4. Loopback level decays smoothly toward 0.0 when WASAPI loopback stops firing
        //    callbacks on speaker silence while mic callbacks continue.
        let combined = Arc::new(AtomicU32::new(0));
        let levels = MeetingLevels::new(combined);
        levels.update_loopback_at(0.5, t0);
        assert!((levels.loop_level() - 0.5).abs() < 1e-5);
        assert!((levels.combined_level() - 0.5).abs() < 1e-5);

        // Within normal packet jitter (50 ms), loopback level holds steady.
        levels.update_mic_at(0.02, t0 + Duration::from_millis(50));
        assert!((levels.loop_level() - 0.5).abs() < 1e-5);
        assert!((levels.combined_level() - 0.5).abs() < 1e-5);

        // After 250 ms of loopback silence, loop_level has started decaying.
        levels.update_mic_at(0.02, t0 + Duration::from_millis(250));
        let mid_loop = levels.loop_level();
        assert!(
            mid_loop < 0.45 && mid_loop > 0.01,
            "expected partial decay at 250 ms silence, got {mid_loop}"
        );

        // After extended loopback silence (1.5 s), loop_level decays to 0.0 and
        // combined_level falls back to mic level instead of remaining frozen.
        levels.update_mic_at(0.02, t0 + Duration::from_millis(1500));
        assert_eq!(
            levels.loop_level(),
            0.0,
            "loop_level must decay to 0.0 on extended loopback silence"
        );
        assert!(
            (levels.combined_level() - 0.02).abs() < 1e-5,
            "combined_level should reflect mic RMS once loopback decays, got {}",
            levels.combined_level()
        );

        // When speaker audio resumes, loop_level immediately recovers.
        levels.update_loopback_at(0.4, t0 + Duration::from_millis(1600));
        assert!((levels.loop_level() - 0.4).abs() < 1e-5);
        assert!((levels.combined_level() - 0.4).abs() < 1e-5);
    }

    #[test]
    fn a_meeting_moves_to_the_new_device_and_keeps_trying_a_lost_one() {
        let mic = MeetingSource::new(0, "Mic".into());
        let mut speaker = MeetingSource::new(1, "Speakers".into());
        let state = |speaker: &MeetingSource<i32>| meeting_device_state(&mic, Some(speaker));
        // Nothing changed: the device is not opened again.
        speaker.follow(false, Some("Speakers"), || panic!("reopened a working device"));
        speaker.follow(false, None, || panic!("reopened a working device"));
        let fine = state(&speaker);
        assert!(!fine.lost);

        // Headphones become the Windows default halfway through the call.
        speaker.follow(false, Some("Headphones"), || Ok((2, "Headphones".into())));
        assert_eq!((speaker.stream, speaker.label.as_str()), (Some(2), "Headphones"));
        assert_ne!(state(&speaker), fine);

        // A new default that cannot be opened never costs the one that still works, but the user must know.
        speaker.follow(false, Some("Broken"), || Err("no".into()));
        assert_eq!((speaker.stream, speaker.label.as_str()), (Some(2), "Headphones"));
        assert!(state(&speaker).lost && state(&speaker).text.contains("Broken"), "{:?}", state(&speaker));
        speaker.follow(false, Some("Headphones"), || panic!("reopened a working device"));
        assert!(!state(&speaker).lost);

        // Unplugged: tried again until it is back.
        speaker.follow(true, Some("Headphones"), || Err("gone".into()));
        assert_eq!(speaker.stream, None);
        speaker.follow(false, None, || Err("gone".into()));
        assert!(state(&speaker).lost);
        speaker.follow(false, None, || Ok((3, "Headphones".into())));
        assert_eq!(speaker.stream, Some(3));
        assert!(!state(&speaker).lost);
    }

    #[test]
    fn a_quiet_speaker_is_kept_while_the_new_default_cannot_be_opened() {
        let limit = Duration::from_millis(20);
        let mut speaker = MeetingSource::new(1, "Speakers".into());
        std::thread::sleep(limit * 2);
        // Nobody spoke for a while, and Windows now prefers a device that does not open.
        let lost = speaker.speaker_is_lost(Some("Headphones"), None, limit);
        speaker.follow(lost, Some("Headphones"), || Err("no".into()));
        assert_eq!((lost, speaker.stream), (false, Some(1)));

        // The same silence from the default speaker may mean it was replugged. None at all is gone.
        let mut speaker = MeetingSource::new(1, "Speakers".into());
        std::thread::sleep(limit * 2);
        assert!(speaker.speaker_is_lost(Some("Speakers"), None, limit));
        assert!(speaker.speaker_is_lost(None, Some(Instant::now()), limit));
        assert!(!speaker.speaker_is_lost(Some("Speakers"), Some(Instant::now()), limit));
    }

    #[test]
    fn a_microphone_that_sends_nothing_is_reported_until_it_does() {
        // Time passes by moving the start back, so a busy PC cannot change the result.
        let limit = Duration::from_secs(5);
        let pass = |mic: &mut MeetingSource<i32>, time: Duration| mic.opened = mic.opened.checked_sub(time).unwrap();
        let mut mic = MeetingSource::new(1, "Mic".into());
        let told = |mic: &MeetingSource<i32>| meeting_device_state(mic, None::<&MeetingSource<i32>>);
        let fine = told(&mic);
        assert!(!mic.went_quiet(None, limit), "a microphone needs a moment to start");
        pass(&mut mic, limit * 2);

        // A headset that is slow to start gets a second try before anyone is alarmed.
        assert!(mic.went_quiet(None, limit));
        mic.follow(true, None, || Ok((1, "Mic".into())));
        assert!(!mic.went_quiet(None, limit));
        assert_eq!(told(&mic), fine);

        // The user hears about it soon, but opening it again so soon would start its wait over.
        pass(&mut mic, limit * 2);
        assert!(!mic.went_quiet(None, limit));
        assert!(told(&mic).lost, "{:?}", told(&mic));
        pass(&mut mic, limit * 2);

        // Opening it again changes nothing, so the user keeps seeing the problem.
        for stream in 2..4 {
            assert!(mic.went_quiet(None, limit));
            mic.follow(true, None, || Ok((stream, "Mic".into())));
            assert!(!mic.went_quiet(None, limit));
            assert!(told(&mic).lost && told(&mic).text.contains("no sound"), "{:?}", told(&mic));
            pass(&mut mic, limit * 4);
        }
        assert!(!mic.went_quiet(Some(Instant::now()), limit));
        assert_eq!(told(&mic), fine);

        // One that worked and then stopped is opened again before anyone is alarmed.
        pass(&mut mic, limit * 3);
        assert!(mic.went_quiet(Instant::now().checked_sub(limit * 2), limit));
        mic.follow(true, None, || Ok((9, "Mic".into())));
        assert_eq!(told(&mic), fine);
    }

    #[test]
    fn stopping_keeps_the_last_words_when_the_recorder_is_busy_with_a_device() {
        let (tx, _busy) = mpsc::channel();
        let mix = Arc::new(Mutex::new(MeetingMixBuffer::new(MEETING_MAX_SAMPLES_16K)));
        mix.lock().unwrap().push_mic(&[0.25; 8_000]);
        let rec = MeetingRecorder { tx, mix, notice: Arc::default() };
        assert_eq!(rec.stop_tracks_within(Duration::from_millis(20)).mic, vec![0.25; 8_000]);
    }

    #[test]
    fn speech_after_a_device_change_lands_at_its_real_time() {
        let t0 = Instant::now();
        let mut mix = MeetingMixBuffer::<cpal::StreamInstant>::new(MEETING_MAX_SAMPLES_16K);
        mix.set_loopback_active(true);
        let mut at = |ms: u64, mic: Option<f32>, system: Option<f32>| {
            let now = t0 + Duration::from_millis(ms + 10);
            if let Some(v) = mic {
                mix.push_mic_with_clock(&[v; 160], None, None, now);
            }
            if let Some(v) = system {
                mix.push_loop_with_clock(&[v; 160], None, None, now);
            }
        };
        // The speaker goes quiet at 2 s and the headphones take over at 5 s.
        for i in 0..200 {
            at(i * 10, Some(0.1), Some(0.2));
        }
        for i in 200..500 {
            at(i * 10, Some(0.1), None);
        }
        for i in 500..700 {
            at(i * 10, Some(0.1), Some(0.3));
        }
        // Then the microphone drops out for a second.
        for i in 700..800 {
            at(i * 10, None, Some(0.3));
        }
        for i in 800..900 {
            at(i * 10, Some(0.4), Some(0.3));
        }
        let all = mix.finish_tracks();
        let first = |track: &[f32], v: f32| track.iter().position(|&s| (s - v).abs() < 1e-6).unwrap();
        assert!(first(&all.system, 0.3).abs_diff(5 * 16_000) < 1_600);
        assert!(first(&all.mic, 0.4).abs_diff(8 * 16_000) < 1_600);
    }

    #[test]
    fn meeting_recorder_generation_gates_drain_and_duration_queries() {
        let (tx, _rx) = mpsc::channel();
        let mix = Arc::new(Mutex::new(MeetingMixBuffer::new(MEETING_MAX_SAMPLES_16K)));
        let rec = MeetingRecorder {
            tx,
            mix: mix.clone(),
            notice: Arc::default(),
        };

        {
            let mut m = mix.lock().unwrap();
            m.reset_for_gen(2);
            m.push_mic(&vec![0.15f32; 16_000]);
        }

        // Stale generation (Meeting #1) must never read length, duration, or steal samples from Meeting #2.
        assert_eq!(rec.buffered_len_16k_for_gen(1), 0);
        assert_eq!(rec.total_duration_secs_for_gen(1), None);
        assert!(rec.take_chunk_16k_for_gen(1).is_empty());

        // Active generation (Meeting #2) still sees all buffered samples untouched.
        let expected_len = 16_000 - MEETING_SYNC_LAG_16K;
        assert_eq!(rec.buffered_len_16k_for_gen(2), expected_len);
        assert_eq!(rec.total_duration_secs_for_gen(2), Some(1));
        let drained = rec.take_chunk_16k_for_gen(2);
        assert_eq!(drained.len(), expected_len);
        assert!(drained.iter().all(|&s| (s - 0.15).abs() < 1e-5));

        // Once stopped/reset to gen 0, gen 2 becomes stale too.
        mix.lock().unwrap().reset_for_gen(0);
        assert_eq!(rec.buffered_len_16k_for_gen(2), 0);
        assert_eq!(rec.total_duration_secs_for_gen(2), None);
        assert!(rec.take_chunk_16k_for_gen(2).is_empty());
    }

    #[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
    struct TestQpc(i128);

    impl ClockPoint for TestQpc {
        fn elapsed_since(self, earlier: Self) -> Option<Duration> {
            if self.0 < earlier.0 {
                None
            } else {
                u64::try_from(self.0 - earlier.0).ok().map(Duration::from_nanos)
            }
        }

        fn checked_sub(self, dur: Duration) -> Option<Self> {
            self.0.checked_sub(dur.as_nanos() as i128).map(TestQpc)
        }
    }

    #[test]
    fn qpc_dual_channel_aligns_tracks_and_preserves_simultaneous_speech() {
        let t0 = Instant::now();
        let q0 = TestQpc(100_000_000_000); // arbitrary QPC epoch 100 s
        let mut buf: MeetingMixBuffer<TestQpc> = MeetingMixBuffer::new_with_clock(MEETING_MAX_SAMPLES_16K);
        buf.reset_for_gen(1);
        buf.set_loopback_active(true);

        // Push 1.0 s of mic audio (100 ms packets = 1,600 samples) while loopback is silent.
        for i in 0..10u64 {
            let cap = TestQpc(q0.0 + (i * 100_000_000) as i128);
            let cb = TestQpc(cap.0 + 5_000_000);
            let now = t0 + Duration::from_millis((i + 1) * 100);
            buf.push_mic_with_clock(&vec![0.2f32; 1_600], Some(cap), Some(cb), now);
        }

        // Loopback resumes at t = 1.0 s with simultaneous speech on both tracks (0.5 s).
        // Even if OS callback scheduling delays `now` by 80 ms, QPC `cap` keeps alignment exact!
        for i in 10..15u64 {
            let cap = TestQpc(q0.0 + (i * 100_000_000) as i128);
            let cb = TestQpc(cap.0 + 5_000_000);
            let mic_now = t0 + Duration::from_millis((i + 1) * 100);
            let loop_now = mic_now + Duration::from_millis(80);
            buf.push_mic_with_clock(&vec![0.2f32; 1_600], Some(cap), Some(cb), mic_now);
            buf.push_loop_with_clock(&vec![-0.35f32; 1_600], Some(cap), Some(cb), loop_now);
        }

        let tracks = buf.finish_tracks();
        assert_eq!(tracks.start_sample, 0);
        assert_eq!(tracks.mic.len(), 24_000);
        assert_eq!(tracks.system.len(), 24_000);

        // First 1.0 s of system track is zero-padded; overlapping 0.5 s preserves BOTH voices!
        assert!(tracks.system[..16_000].iter().all(|&s| s == 0.0));
        assert!(tracks.system[16_000..].iter().all(|&s| (s + 0.35).abs() < 1e-5));
        assert!(tracks.mic.iter().all(|&s| (s - 0.2).abs() < 1e-5));
    }

    #[test]
    fn qpc_glitch_non_monotonic_and_drift_fallback_to_instant_now() {
        let t0 = Instant::now();
        let q0 = TestQpc(50_000_000_000);
        let mut buf: MeetingMixBuffer<TestQpc> = MeetingMixBuffer::new_with_clock(MEETING_MAX_SAMPLES_16K);
        buf.reset_for_gen(1);
        buf.set_loopback_active(true);

        // 1. Valid initial packet at t = 0..100ms
        buf.push_mic_with_clock(
            &vec![0.1f32; 1_600],
            Some(q0),
            Some(TestQpc(q0.0 + 2_000_000)),
            t0 + Duration::from_millis(100),
        );
        // 2. Glitchy USB mic reports non-monotonic QPC (goes backwards by 50ms) -> falls back to Instant::now().
        buf.push_mic_with_clock(
            &vec![0.1f32; 1_600],
            Some(TestQpc(q0.0 - 50_000_000)),
            Some(TestQpc(q0.0 - 45_000_000)),
            t0 + Duration::from_millis(200),
        );
        assert!(buf.sync.mic.qpc_broken);

        // 3. Glitchy loopback reports huge QPC jump (+10s vs 100ms wall) -> falls back to Instant::now().
        buf.push_loop_with_clock(
            &vec![0.3f32; 1_600],
            Some(TestQpc(q0.0 + 10_000_000_000)),
            Some(TestQpc(q0.0 + 10_005_000_000)),
            t0 + Duration::from_millis(200),
        );
        assert!(buf.sync.loopback.qpc_broken);

        // Subsequent packets continue aligned via Instant::now() without dropping audio.
        buf.push_mic_with_clock(
            &vec![0.1f32; 1_600],
            Some(TestQpc(0)),
            Some(TestQpc(0)),
            t0 + Duration::from_millis(300),
        );
        buf.push_loop_with_clock(
            &vec![0.3f32; 1_600],
            Some(TestQpc(0)),
            Some(TestQpc(0)),
            t0 + Duration::from_millis(300),
        );

        let tracks = buf.finish_tracks();
        assert_eq!(tracks.mic.len(), 4_800);
        assert_eq!(tracks.system.len(), 4_800);
        assert!(tracks.system[..1_600].iter().all(|&s| s == 0.0));
        assert!(tracks.system[1_600..].iter().all(|&s| (s - 0.3).abs() < 1e-5));
    }

    #[test]
    fn meeting_mix_buffer_mono_fallback_leaves_system_empty() {
        let mut buf = MeetingMixBuffer::new(MEETING_MAX_SAMPLES_16K);
        buf.reset_for_gen(1);
        buf.set_loopback_active(false);
        buf.push_mic(&vec![0.25f32; 8_000]);
        let tracks = buf.finish_tracks();
        assert_eq!(tracks.mic.len(), 8_000);
        assert!(tracks.system.is_empty());
    }

    #[test]
    fn set_loopback_active_pads_loop_ready_after_preactivation_mic_flushes() {
        let t0 = Instant::now();
        let q0 = TestQpc(10_000_000_000);
        let mut buf: MeetingMixBuffer<TestQpc> =
            MeetingMixBuffer::new_with_clock(MEETING_MAX_SAMPLES_16K);
        buf.reset_for_gen(1);

        // Simulate mic flushing into `mic_ready` before `open_loopback_stream` completes.
        for i in 0..8u64 {
            let cap = TestQpc(q0.0 + (i * 100_000_000) as i128);
            let cb = TestQpc(cap.0 + 2_000_000);
            buf.push_mic_with_clock(
                &vec![0.15f32; 1_600],
                Some(cap),
                Some(cb),
                t0 + Duration::from_millis((i + 1) * 100),
            );
        }
        assert!(!buf.mic_ready.is_empty());
        assert!(buf.loop_ready.is_empty());

        // Now loopback activates: `loop_ready` must be zero-padded to match `mic_ready`.
        buf.set_loopback_active(true);
        assert_eq!(buf.loop_ready.len(), buf.mic_ready.len());

        // Subsequent simultaneous mic + loopback packets stay aligned with equal track lengths.
        for i in 8..12u64 {
            let cap = TestQpc(q0.0 + (i * 100_000_000) as i128);
            let cb = TestQpc(cap.0 + 2_000_000);
            let now = t0 + Duration::from_millis((i + 1) * 100);
            buf.push_mic_with_clock(&vec![0.15f32; 1_600], Some(cap), Some(cb), now);
            buf.push_loop_with_clock(&vec![0.4f32; 1_600], Some(cap), Some(cb), now);
        }
        let chunk = buf.take_tracks();
        assert_eq!(chunk.mic.len(), chunk.system.len());
        let tail = buf.finish_tracks();
        assert_eq!(tail.mic.len(), tail.system.len());
        assert_eq!(chunk.mic.len() + tail.mic.len(), 19_200);
        assert!(chunk.system[..12_800].iter().all(|&s| s == 0.0));
        assert!(
            chunk
                .system
                .iter()
                .chain(tail.system.iter())
                .skip(12_800)
                .all(|&s| (s - 0.4).abs() < 1e-5)
        );
    }

    #[test]
    fn resample_zero_rates_return_empty_without_panic() {
        let input = [0.25f32, -0.5, 0.75, 0.1];
        assert!(resample(&input, 0, 16_000).is_empty());
        assert!(resample(&input, 48_000, 0).is_empty());
        assert!(resample(&[], 48_000, 16_000).is_empty());
    }

    #[test]
    fn meeting_levels_expose_dual_channels_and_mic_mute_gate_zeroes_samples() {
        let combined = Arc::new(AtomicU32::new(0));
        let mic_out = Arc::new(AtomicU32::new(0));
        let sys_out = Arc::new(AtomicU32::new(0));
        let levels = MeetingLevels::new_with_channels(combined.clone(), mic_out.clone(), sys_out.clone());
        let t0 = Instant::now();

        levels.update_mic_at(0.25, t0);
        levels.update_loopback_at(0.60, t0);
        assert!((f32::from_bits(mic_out.load(Ordering::Relaxed)) - 0.25).abs() < 1e-5);
        assert!((f32::from_bits(sys_out.load(Ordering::Relaxed)) - 0.60).abs() < 1e-5);
        assert!((f32::from_bits(combined.load(Ordering::Relaxed)) - 0.60).abs() < 1e-5);

        levels.reset();
        assert_eq!(f32::from_bits(mic_out.load(Ordering::Relaxed)), 0.0);
        assert_eq!(f32::from_bits(sys_out.load(Ordering::Relaxed)), 0.0);

        // Mute gate zeroes mic samples in-place while preserving exact length.
        let mut samples = vec![0.3f32, -0.4, 0.5, 0.1];
        let muted_rms = apply_mic_mute_gate(&mut samples, 0.35, true);
        assert_eq!(muted_rms, 0.0);
        assert!(samples.iter().all(|&s| s == 0.0));
        assert_eq!(samples.len(), 4);
    }
}

#[cfg(all(test, target_os = "macos"))]
mod mac_loopback_tests {
    use super::mac_loopback::*;
    use objc2::rc::autoreleasepool;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2::{class, msg_send};
    use std::ffi::{c_char, c_void, CStr};

    #[repr(C)]
    struct TwoBufferList {
        m_number_buffers: u32,
        m_buffers: [AudioBuffer; 2],
    }

    #[test]
    fn coreaudio_ffi_struct_layouts_match_macos_sdk_abi() {
        assert_eq!(std::mem::size_of::<AudioObjectPropertyAddress>(), 12);
        assert_eq!(std::mem::size_of::<AudioStreamBasicDescription>(), 40);
        assert_eq!(std::mem::offset_of!(AudioStreamBasicDescription, m_sample_rate), 0);
        assert_eq!(std::mem::offset_of!(AudioStreamBasicDescription, m_format_id), 8);
        assert_eq!(std::mem::offset_of!(AudioStreamBasicDescription, m_format_flags), 12);
        assert_eq!(std::mem::offset_of!(AudioStreamBasicDescription, m_channels_per_frame), 28);
        assert_eq!(std::mem::offset_of!(AudioStreamBasicDescription, m_bits_per_channel), 32);

        assert_eq!(std::mem::size_of::<AudioBuffer>(), 16);
        assert_eq!(std::mem::offset_of!(AudioBuffer, m_data), 8);

        assert_eq!(std::mem::size_of::<AudioBufferList>(), 24);
        assert_eq!(std::mem::offset_of!(AudioBufferList, m_buffers), 8);
        assert_eq!(std::mem::offset_of!(TwoBufferList, m_buffers), 8);

        assert_eq!(std::mem::size_of::<SMPTETime>(), 24);
        assert_eq!(std::mem::size_of::<AudioTimeStamp>(), 64);
        assert_eq!(std::mem::offset_of!(AudioTimeStamp, m_host_time), 8);
        assert_eq!(std::mem::offset_of!(AudioTimeStamp, m_flags), 56);
    }

    #[test]
    fn catap_description_objc_selectors_and_encodings_work_without_tcc() {
        autoreleasepool(|_| unsafe {
            let cls = AnyClass::get(c"CATapDescription").expect("CATapDescription class");
            let empty_arr: *mut AnyObject = msg_send![class!(NSArray), array];
            assert!(!empty_arr.is_null());

            let alloc: *mut AnyObject = msg_send![cls, alloc];
            let desc: *mut AnyObject =
                msg_send![alloc, initMonoGlobalTapButExcludeProcesses: empty_arr];
            assert!(!desc.is_null());

            let name_bytes = c"Draftr Meeting System Audio";
            let ns_name: *mut AnyObject =
                msg_send![class!(NSString), stringWithUTF8String: name_bytes.as_ptr()];
            let _: () = msg_send![desc, setName: ns_name];

            let uuid: *mut AnyObject = msg_send![class!(NSUUID), UUID];
            let _: () = msg_send![desc, setUUID: uuid];
            let _: () = msg_send![desc, setPrivate: Bool::YES];
            let _: () = msg_send![desc, setMuteBehavior: 0isize];

            let is_mono: Bool = msg_send![desc, isMono];
            let is_excl: Bool = msg_send![desc, isExclusive];
            let is_priv: Bool = msg_send![desc, isPrivate];
            let muted: isize = msg_send![desc, isMuted];
            assert!(is_mono.as_bool());
            assert!(is_excl.as_bool());
            assert!(is_priv.as_bool());
            assert_eq!(muted, 0);

            let out_uuid: *mut AnyObject = msg_send![desc, UUID];
            let uuid_ns: *mut AnyObject = msg_send![out_uuid, UUIDString];
            let cstr: *const c_char = msg_send![uuid_ns, UTF8String];
            let uuid_str = CStr::from_ptr(cstr).to_string_lossy();
            assert_eq!(uuid_str.len(), 36, "UUID string should be 36 chars, got {uuid_str}");

            let _: () = msg_send![desc, release];
        });
    }

    #[test]
    fn validate_tap_asbd_accepts_supported_pcm_and_rejects_invalid_formats() {
        let base_f32 = AudioStreamBasicDescription {
            m_sample_rate: 48_000.0,
            m_format_id: K_AUDIO_FORMAT_LINEAR_PCM,
            m_format_flags: K_AUDIO_FORMAT_FLAG_IS_FLOAT,
            m_bytes_per_packet: 4,
            m_frames_per_packet: 1,
            m_bytes_per_frame: 4,
            m_channels_per_frame: 1,
            m_bits_per_channel: 32,
            m_reserved: 0,
        };
        assert_eq!(
            validate_tap_asbd(&base_f32).unwrap(),
            TapPcmSpec {
                sample_rate: 48_000,
                channels: 1,
                kind: TapSampleKind::Float32,
                planar: false,
            }
        );

        let planar_stereo_i16 = AudioStreamBasicDescription {
            m_sample_rate: 44_100.0,
            m_format_flags: K_AUDIO_FORMAT_FLAG_IS_SIGNED_INTEGER
                | K_AUDIO_FORMAT_FLAG_IS_NON_INTERLEAVED,
            m_bytes_per_frame: 2,
            m_channels_per_frame: 2,
            m_bits_per_channel: 16,
            ..base_f32
        };
        assert_eq!(
            validate_tap_asbd(&planar_stereo_i16).unwrap(),
            TapPcmSpec {
                sample_rate: 44_100,
                channels: 2,
                kind: TapSampleKind::Int16,
                planar: true,
            }
        );

        let interleaved_i32 = AudioStreamBasicDescription {
            m_format_flags: K_AUDIO_FORMAT_FLAG_IS_SIGNED_INTEGER,
            m_bytes_per_frame: 8,
            m_channels_per_frame: 2,
            m_bits_per_channel: 32,
            ..base_f32
        };
        assert_eq!(validate_tap_asbd(&interleaved_i32).unwrap().kind, TapSampleKind::Int32);

        // Reject invalid formats, unpacked stride, fixed-point flags, and non-1 frames/packet
        assert!(validate_tap_asbd(&AudioStreamBasicDescription {
            m_format_id: u32::from_be_bytes(*b"aac "),
            ..base_f32
        })
        .is_err());
        assert!(validate_tap_asbd(&AudioStreamBasicDescription {
            m_format_flags: K_AUDIO_FORMAT_FLAG_IS_FLOAT | K_AUDIO_FORMAT_FLAG_IS_BIG_ENDIAN,
            ..base_f32
        })
        .is_err());
        assert!(validate_tap_asbd(&AudioStreamBasicDescription {
            m_format_flags: K_AUDIO_FORMAT_FLAG_IS_SIGNED_INTEGER | (1 << 7),
            m_bits_per_channel: 16,
            m_bytes_per_frame: 2,
            ..base_f32
        })
        .is_err());
        assert!(validate_tap_asbd(&AudioStreamBasicDescription {
            m_frames_per_packet: 2,
            ..base_f32
        })
        .is_err());
        assert!(validate_tap_asbd(&AudioStreamBasicDescription {
            m_format_flags: K_AUDIO_FORMAT_FLAG_IS_SIGNED_INTEGER,
            m_bits_per_channel: 16,
            m_bytes_per_frame: 4, // unpacked 16-in-32
            ..base_f32
        })
        .is_err());
        assert!(validate_tap_asbd(&AudioStreamBasicDescription {
            m_sample_rate: 0.0,
            ..base_f32
        })
        .is_err());
        assert!(validate_tap_asbd(&AudioStreamBasicDescription {
            m_sample_rate: f64::NAN,
            ..base_f32
        })
        .is_err());
        assert!(validate_tap_asbd(&AudioStreamBasicDescription {
            m_channels_per_frame: 0,
            ..base_f32
        })
        .is_err());
        assert!(validate_tap_asbd(&AudioStreamBasicDescription {
            m_channels_per_frame: 17,
            ..base_f32
        })
        .is_err());
        assert!(validate_tap_asbd(&AudioStreamBasicDescription {
            m_format_flags: K_AUDIO_FORMAT_FLAG_IS_SIGNED_INTEGER,
            m_bits_per_channel: 24,
            ..base_f32
        })
        .is_err());
    }

    #[test]
    fn process_tap_dlsym_symbols_resolve_on_macos_14_2_plus() {
        assert!(
            resolve_process_tap_fns().is_some(),
            "CoreAudio Process Tap symbols should resolve via dlsym on macOS 14.2+"
        );
    }

    #[test]
    fn decode_coreaudio_buffer_list_handles_mono_interleaved_planar_and_edge_cases() {
        let mut out = Vec::new();

        // 1. Mono f32 with NaN and Inf sanitization
        let mut mono = [0.25f32, f32::NAN, -0.5, f32::INFINITY];
        let mono_list = AudioBufferList {
            m_number_buffers: 1,
            m_buffers: [AudioBuffer {
                m_number_channels: 1,
                m_data_byte_size: (mono.len() * 4) as u32,
                m_data: mono.as_mut_ptr().cast::<c_void>(),
            }],
        };
        let mono_spec = TapPcmSpec {
            sample_rate: 48_000,
            channels: 1,
            kind: TapSampleKind::Float32,
            planar: false,
        };
        unsafe { decode_coreaudio_buffer_list_to_mono(&mono_list, mono_spec, &mut out) };
        assert_eq!(out, vec![0.25, 0.0, -0.5, 0.0]);

        // 2. Interleaved stereo f32
        let mut interleaved = [0.8f32, 0.2, -0.6, 0.6];
        let inter_list = AudioBufferList {
            m_number_buffers: 1,
            m_buffers: [AudioBuffer {
                m_number_channels: 2,
                m_data_byte_size: (interleaved.len() * 4) as u32,
                m_data: interleaved.as_mut_ptr().cast::<c_void>(),
            }],
        };
        let stereo_inter = TapPcmSpec {
            sample_rate: 48_000,
            channels: 2,
            kind: TapSampleKind::Float32,
            planar: false,
        };
        unsafe { decode_coreaudio_buffer_list_to_mono(&inter_list, stereo_inter, &mut out) };
        assert_eq!(out.len(), 2);
        assert!((out[0] - 0.5).abs() < 1e-6);
        assert!((out[1] - 0.0).abs() < 1e-6);

        // 3. Non-interleaved (planar) stereo f32 across 2 AudioBuffers
        let mut left = [1.0f32, -0.4, 0.2];
        let mut right = [0.0f32, 0.8, -0.2];
        let planar_list = TwoBufferList {
            m_number_buffers: 2,
            m_buffers: [
                AudioBuffer {
                    m_number_channels: 1,
                    m_data_byte_size: (left.len() * 4) as u32,
                    m_data: left.as_mut_ptr().cast::<c_void>(),
                },
                AudioBuffer {
                    m_number_channels: 1,
                    m_data_byte_size: (right.len() * 4) as u32,
                    m_data: right.as_mut_ptr().cast::<c_void>(),
                },
            ],
        };
        let stereo_planar = TapPcmSpec {
            sample_rate: 48_000,
            channels: 2,
            kind: TapSampleKind::Float32,
            planar: true,
        };
        unsafe {
            decode_coreaudio_buffer_list_to_mono(
                (&planar_list as *const TwoBufferList).cast::<AudioBufferList>(),
                stereo_planar,
                &mut out,
            );
        }
        assert_eq!(out.len(), 3);
        assert!((out[0] - 0.5).abs() < 1e-6);
        assert!((out[1] - 0.2).abs() < 1e-6);
        assert!((out[2] - 0.0).abs() < 1e-6);

        // 4. Interleaved stereo i16 + truncated trailing byte
        let mut pcm16: [i16; 4] = [i16::MAX, 0, i16::MIN, i16::MIN];
        let i16_list = AudioBufferList {
            m_number_buffers: 1,
            m_buffers: [AudioBuffer {
                m_number_channels: 2,
                m_data_byte_size: 7,
                m_data: pcm16.as_mut_ptr().cast::<c_void>(),
            }],
        };
        let i16_spec = TapPcmSpec {
            sample_rate: 48_000,
            channels: 2,
            kind: TapSampleKind::Int16,
            planar: false,
        };
        unsafe { decode_coreaudio_buffer_list_to_mono(&i16_list, i16_spec, &mut out) };
        assert_eq!(out.len(), 1);
        assert!((out[0] - 0.5).abs() < 1e-3);

        // 5. Planar i32
        let mut l32: [i32; 2] = [i32::MAX, 0];
        let mut r32: [i32; 2] = [0, i32::MIN];
        let i32_list = TwoBufferList {
            m_number_buffers: 2,
            m_buffers: [
                AudioBuffer {
                    m_number_channels: 1,
                    m_data_byte_size: 8,
                    m_data: l32.as_mut_ptr().cast::<c_void>(),
                },
                AudioBuffer {
                    m_number_channels: 1,
                    m_data_byte_size: 8,
                    m_data: r32.as_mut_ptr().cast::<c_void>(),
                },
            ],
        };
        let i32_spec = TapPcmSpec {
            sample_rate: 48_000,
            channels: 2,
            kind: TapSampleKind::Int32,
            planar: true,
        };
        unsafe {
            decode_coreaudio_buffer_list_to_mono(
                (&i32_list as *const TwoBufferList).cast::<AudioBufferList>(),
                i32_spec,
                &mut out,
            );
        }
        assert_eq!(out.len(), 2);
        assert!((out[0] - 0.5).abs() < 1e-4);
        assert!((out[1] + 0.5).abs() < 1e-4);

        // 6. Guard mismatched buffer shapes, > MAX_TAP_CHANNELS, > MAX_CALLBACK_FRAMES, and nulls
        let too_many_ch = AudioBufferList {
            m_number_buffers: 1,
            m_buffers: [AudioBuffer {
                m_number_channels: (MAX_TAP_CHANNELS + 1) as u32,
                m_data_byte_size: 256,
                m_data: mono.as_mut_ptr().cast::<c_void>(),
            }],
        };
        unsafe { decode_coreaudio_buffer_list_to_mono(&too_many_ch, stereo_inter, &mut out) };
        assert!(out.is_empty(), "interleaved > MAX_TAP_CHANNELS must be rejected");

        // Interleaved spec with 2 buffers must be rejected instead of dropping buffer 1
        unsafe {
            decode_coreaudio_buffer_list_to_mono(
                (&planar_list as *const TwoBufferList).cast::<AudioBufferList>(),
                stereo_inter,
                &mut out,
            );
        }
        assert!(out.is_empty(), "interleaved mode with n_bufs != 1 must be rejected");

        // Planar spec where buffer claims 2 channels must be rejected
        let bad_planar = TwoBufferList {
            m_number_buffers: 2,
            m_buffers: [
                AudioBuffer {
                    m_number_channels: 2,
                    m_data_byte_size: 12,
                    m_data: left.as_mut_ptr().cast::<c_void>(),
                },
                AudioBuffer {
                    m_number_channels: 1,
                    m_data_byte_size: 12,
                    m_data: right.as_mut_ptr().cast::<c_void>(),
                },
            ],
        };
        unsafe {
            decode_coreaudio_buffer_list_to_mono(
                (&bad_planar as *const TwoBufferList).cast::<AudioBufferList>(),
                stereo_planar,
                &mut out,
            );
        }
        assert!(out.is_empty(), "planar buffer with m_number_channels != 1 must be rejected");

        // Oversized callback byte count (> MAX_CALLBACK_FRAMES) must not allocate
        let huge_list = AudioBufferList {
            m_number_buffers: 1,
            m_buffers: [AudioBuffer {
                m_number_channels: 1,
                m_data_byte_size: ((MAX_CALLBACK_FRAMES + 1) * 4) as u32,
                m_data: mono.as_mut_ptr().cast::<c_void>(),
            }],
        };
        unsafe { decode_coreaudio_buffer_list_to_mono(&huge_list, mono_spec, &mut out) };
        assert!(out.is_empty(), "oversized callback frame count must be rejected");

        unsafe { decode_coreaudio_buffer_list_to_mono(std::ptr::null(), mono_spec, &mut out) };
        assert!(out.is_empty());
        let null_data = AudioBufferList {
            m_number_buffers: 1,
            m_buffers: [AudioBuffer {
                m_number_channels: 1,
                m_data_byte_size: 16,
                m_data: std::ptr::null_mut(),
            }],
        };
        unsafe { decode_coreaudio_buffer_list_to_mono(&null_data, mono_spec, &mut out) };
        assert!(out.is_empty());
    }

    #[test]
    fn host_time_to_nanos_and_capture_lag_validate_flags_and_convert_ticks() {
        extern "C" {
            fn mach_absolute_time() -> u64;
        }
        assert!(unsafe { host_time_to_nanos(std::ptr::null()) }.is_none());

        let missing_flag = AudioTimeStamp {
            m_host_time: 123_456,
            m_flags: 0,
            ..Default::default()
        };
        assert!(unsafe { host_time_to_nanos(&missing_flag) }.is_none());

        let zero_ticks = AudioTimeStamp {
            m_host_time: 0,
            m_flags: K_AUDIO_TIMESTAMP_HOST_TIME_VALID,
            ..Default::default()
        };
        assert!(unsafe { host_time_to_nanos(&zero_ticks) }.is_none());

        let now_ticks = unsafe { mach_absolute_time() };
        let valid = AudioTimeStamp {
            m_host_time: now_ticks,
            m_flags: K_AUDIO_TIMESTAMP_HOST_TIME_VALID,
            ..Default::default()
        };
        let expected_nanos = unsafe { AudioConvertHostTimeToNanos(now_ticks) };
        assert_eq!(unsafe { host_time_to_nanos(&valid) }, Some(expected_nanos));

        let earlier = AudioTimeStamp {
            m_host_time: now_ticks.saturating_sub(240_000),
            m_flags: K_AUDIO_TIMESTAMP_HOST_TIME_VALID,
            ..Default::default()
        };
        let lag = unsafe { capture_lag_from_timestamps(&earlier, &valid) }.expect("valid capture lag");
        assert!(lag > std::time::Duration::ZERO && lag <= std::time::Duration::from_millis(1000));
        assert!(unsafe { capture_lag_from_timestamps(&valid, &earlier) }.is_none());
    }

    #[test]
    fn push_loop_with_wall_lag_preserves_alignment_without_false_stall() {
        use super::{MeetingMixBuffer, MEETING_MAX_SAMPLES_16K};
        use std::time::{Duration, Instant};

        let mut buf: MeetingMixBuffer = MeetingMixBuffer::new(MEETING_MAX_SAMPLES_16K);
        buf.reset_for_gen(1);
        buf.set_loopback_active(true);

        let t0 = Instant::now();
        let pkt = vec![0.25f32; 1_600]; // 100 ms at 16 kHz

        // 1. Typical short CoreAudio lag (4 ms < 100 ms packet duration)
        buf.push_loop_with_wall_lag(&pkt, Some(Duration::from_millis(4)), t0 + Duration::from_millis(100));
        assert!(!buf.loop_is_stalled(t0 + Duration::from_millis(150)));

        // 2. High HAL lag (600 ms > 500 ms MEETING_MIC_STALL_TIMEOUT): last_loop_push must stay on
        // unmodified `now` so a concurrent mic packet never mistakes loopback as stalled.
        let t_late = t0 + Duration::from_millis(800);
        buf.push_loop_with_wall_lag(&pkt, Some(Duration::from_millis(600)), t_late);
        assert!(
            !buf.loop_is_stalled(t_late + Duration::from_millis(10)),
            "high capture lag must not backdate last_loop_push into a false stall"
        );
    }
}
