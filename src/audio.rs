//! Microphone capture and the little sound cues.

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
        if rate == 0 || start >= end {
            return Vec::new();
        }
        // Use the original sample grid even when a preview starts between device frames.
        // Quiet gain interpolates from the preceding block and needs the whole last block.
        let to = crate::speech::SAMPLE_RATE;
        let ratio = rate as f64 / to as f64;
        let (part, offset, range, end) = {
            let g = buf.lock().unwrap();
            let available = (g.len() as u64 * to as u64 / rate as u64) as usize;
            let end = end.min(available);
            if start >= end {
                return Vec::new();
            }
            let range = if quiet_mode {
                let first = (start / QUIET_BLOCK_SAMPLES).saturating_sub(1);
                let last = end.div_ceil(QUIET_BLOCK_SAMPLES);
                first * QUIET_BLOCK_SAMPLES..(last * QUIET_BLOCK_SAMPLES).min(available)
            } else {
                start..end
            };
            let offset = (range.start as f64 * ratio) as usize;
            let limit = if ratio < 1.0 {
                // Linear interpolation also reads the next source sample.
                ((range.end - 1) as f64 * ratio) as usize + 2
            } else {
                (range.end as f64 * ratio) as usize
            };
            (g[offset..limit.min(g.len())].to_vec(), offset, range, end)
        };
        let skip = start - range.start;
        let mut out = if rate as usize == to { part } else { resample_range(&part, offset, ratio, range) };
        if quiet_mode {
            apply_quiet_gain(&mut out);
            out.copy_within(skip..skip + end - start, 0);
            out.truncate(end - start);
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
        default().ok_or("no Windows default microphone was found")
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
        }
    }

    fn reset(&self) {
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

struct ActiveMeeting {
    _mic_stream: cpal::Stream,
    _loopback_stream: Option<cpal::Stream>,
}

/// Captures microphone + Windows WASAPI system-output loopback simultaneously on a dedicated thread,
/// keeping bounded synchronized 16 kHz mono tracks (or mic-only mono fallback) with incremental draining.
pub struct MeetingRecorder {
    tx: mpsc::Sender<MeetingCmd>,
    mix: Arc<Mutex<MeetingMixBuffer>>,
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
        std::thread::Builder::new()
            .name("meeting-audio".into())
            .spawn(move || {
                meeting_audio_thread(rx, level, mic_level, system_level, mic_muted, mix_worker)
            })
            .expect("meeting-audio thread");
        Self { tx, mix }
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
        let (t, r) = mpsc::channel();
        let _ = self.tx.send(MeetingCmd::Stop(t));
        r.recv_timeout(Duration::from_secs(5)).unwrap_or_default()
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
) {
    let mut current: Option<ActiveMeeting> = None;
    let levels = MeetingLevels::new_with_channels(level, mic_level, system_level);

    for cmd in rx {
        match cmd {
            MeetingCmd::Start(device_name, include_system_audio, gen, abandoned, reply) => {
                current = None;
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

fn open_meeting_streams(
    mic_name: &str,
    include_system_audio: bool,
    mix: Arc<Mutex<MeetingMixBuffer>>,
    levels: MeetingLevels,
    mic_muted: Arc<AtomicBool>,
    abandoned: &AtomicBool,
) -> Result<(ActiveMeeting, MeetingStartInfo), String> {
    let host = cpal::default_host();
    let mic_device = select_input(
        mic_name,
        || host.default_input_device(),
        |name| {
            host.input_devices()
                .ok()
                .and_then(|mut it| it.find(|d| d.name().map(|n| n == name).unwrap_or(false)))
        },
    )?;
    let mic_label = mic_device.name().unwrap_or_else(|_| "Microphone".into());
    let mic_cfg = mic_device
        .default_input_config()
        .map_err(|e| format!("microphone: {e}"))?;
    let mic_fmt = mic_cfg.sample_format();
    let mic_config: cpal::StreamConfig = mic_cfg.into();
    let mic_stream = build_meeting_stream_any(
        &mic_device,
        &mic_config,
        mic_fmt,
        mix.clone(),
        false,
        levels.clone(),
        Some(mic_muted),
    )?;
    mic_stream.play().map_err(|e| format!("microphone: {e}"))?;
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
        mic_label,
        loopback_active: loopback_stream.is_some(),
        loopback_label,
        loopback_warning,
    };
    Ok((
        ActiveMeeting {
            _mic_stream: mic_stream,
            _loopback_stream: loopback_stream,
        },
        info,
    ))
}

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
            move |e| eprintln!("meeting {source_name} error: {e}"),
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
    let out_len = (data.len() as u64 * to as u64 / from as u64) as usize;
    resample_range(data, 0, ratio, 0..out_len)
}

fn resample_range(data: &[f32], offset: usize, ratio: f64, range: std::ops::Range<usize>) -> Vec<f32> {
    let mut out = Vec::with_capacity(range.len());
    if ratio > 1.0 {
        // Downsampling: average the source samples that fall into each output slot.
        for i in range {
            let a = (i as f64 * ratio) as usize - offset;
            let b = (((i + 1) as f64 * ratio) as usize - offset).min(data.len()).max(a + 1);
            out.push(data[a..b].iter().sum::<f32>() / (b - a) as f32);
        }
    } else {
        for i in range {
            let pos = i as f64 * ratio;
            let a = pos as usize;
            let t = (pos - a as f64) as f32;
            let a = a - offset;
            let x0 = data[a];
            let x1 = *data.get(a + 1).unwrap_or(&x0);
            out.push(x0 + (x1 - x0) * t);
        }
    }
    out
}

#[derive(Clone, Copy)]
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
        let _ = play(cue, &pack);
    });
}

fn play(cue: Cue, pack: &str) -> Result<(), String> {
    let host = cpal::default_host();
    let device = host.default_output_device().ok_or("no speaker")?;
    let cfg = device.default_output_config().map_err(|e| e.to_string())?;
    let fmt = cfg.sample_format();
    let config: cpal::StreamConfig = cfg.into();
    let rate = config.sample_rate.0 as f32;
    let ch = config.channels.max(1) as usize;
    let (total, mut next) = cue_samples_for_pack(cue, pack, rate);
    let stream = match fmt {
        cpal::SampleFormat::F32 => device.build_output_stream(
            &config,
            move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
                for frame in data.chunks_mut(ch) {
                    let v = next();
                    frame.fill(v);
                }
            },
            |_| {},
            None,
        ),
        cpal::SampleFormat::I16 => device.build_output_stream(
            &config,
            move |data: &mut [i16], _: &cpal::OutputCallbackInfo| {
                for frame in data.chunks_mut(ch) {
                    let v = (next() * 32767.0) as i16;
                    frame.fill(v);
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
    fn live_ranges_match_finish_across_device_rates_and_quiet_blocks() {
        let tap = LiveTap::default();
        tap.set(Some(LiveTapState {
            buf: Arc::new(Mutex::new((0..9).map(|i| i as f32).collect())),
            rate: 44_100,
            quiet_mode: false,
        }));
        assert_eq!(tap.range_16k(1, 3), vec![3.0, 6.0]);

        for rate in [44_100, 48_000, 16_000, 8_000, 22_050, 11_025] {
            let samples: Vec<_> = (0..rate / 4 + 17).map(|i| {
                let amplitude = if i / (rate / 100) % 2 == 0 { 0.0003 } else { 0.002 };
                (i as f32 * 0.137).sin() * amplitude
            }).collect();
            for quiet_mode in [false, true] {
                let tap = LiveTap::default();
                tap.set(Some(LiveTapState {
                    buf: Arc::new(Mutex::new(samples.clone())), rate, quiet_mode,
                }));
                let mut full = resample_recording(&samples, rate);
                if quiet_mode {
                    apply_quiet_gain(&mut full);
                }
                let n = tap.len_16k();
                assert_eq!(full.len(), n);
                for (start, end) in [(0, 161), (1, 161), (159, 421), (321, 2188), (n - 43, n + 123)] {
                    let part = tap.range_16k(start, end);
                    let expected = &full[start..end.min(n)];
                    assert_eq!(part.len(), expected.len(), "{rate} Hz, {start}..{end}");
                    assert!(part == expected, "{rate} Hz, quiet={quiet_mode}, {start}..{end}");
                }
                assert!(tap.range_16k(n, n + 20).is_empty());
                assert!(tap.range_16k(400, 200).is_empty());
            }
        }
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
    fn meeting_recorder_generation_gates_drain_and_duration_queries() {
        let (tx, _rx) = mpsc::channel();
        let mix = Arc::new(Mutex::new(MeetingMixBuffer::new(MEETING_MAX_SAMPLES_16K)));
        let rec = MeetingRecorder {
            tx,
            mix: mix.clone(),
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
