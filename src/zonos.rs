//! Managed on-demand local Zonos speech supervisor (`zonos3-server.exe` from
//! `Zyphra/ZONOS3-Mini`, MIT).
//!
//! Safety & VRAM invariants:
//! - Never auto-starts on app launch or when opening Settings (`0 MB VRAM` when idle).
//! - Runs strictly as an isolated headless child process (`CREATE_NO_WINDOW`) bound to
//!   `127.0.0.1:<ephemeral_port>` with a 32-byte CSPRNG `ZONOS3_ACCESS_TOKEN` and Win32
//!   `JobGuard` (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`).
//! - Automatic `--cpu` fallback if GPU startup fails.
//! - Idle watchdog wakes every 15 s (shared idle timeout & fullscreen 3D game guard) and
//!   terminates the child back to `0 MB VRAM` whenever `in_flight == 0`.

use crate::local_llm::{
    allocate_loopback_port, find_exe_in, generate_api_key, is_fullscreen_3d_app_active,
    is_valid_gguf_file, read_stderr_tail, should_unload_idle, sleep_cancellable, spawn_stderr_ring,
    InFlightGuard,
};
#[cfg(windows)]
use crate::local_llm::JobGuard;
use crate::storage::lock_unpoisoned;
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub(crate) const DEFAULT_IDLE_UNLOAD_SECS: u64 = crate::local_llm::DEFAULT_IDLE_UNLOAD_SECS;
const WATCHDOG_POLL_INTERVAL: Duration = Duration::from_secs(15);
const STARTUP_READY_TIMEOUT: Duration = Duration::from_secs(45);
const STARTUP_SETTLE_DELAY: Duration = Duration::from_millis(150);
const STARTUP_POLL_INTERVAL: Duration = Duration::from_millis(100);
const RUNTIME_CACHE_TTL: Duration = Duration::from_secs(5);
const STARTUP_CANCELED_ERR: &str = "Zonos startup was canceled.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ZonosAssets {
    pub(crate) exe: PathBuf,
    pub(crate) backbone_gguf: PathBuf,
    pub(crate) zac_gguf: PathBuf,
    pub(crate) voices_dir: Option<PathBuf>,
}

fn non_empty_env_path(key: &str) -> Option<PathBuf> {
    let val = std::env::var_os(key)?;
    let trimmed = val.to_string_lossy().trim().to_owned();
    if trimmed.is_empty() {
        None
    } else {
        Some(PathBuf::from(trimmed))
    }
}

/// `%LOCALAPPDATA%\Draftr\runtimes\zonos3` or `~/Library/Application Support/Draftr/runtimes/zonos3`
/// (or non-empty `DRAFTR_ZONOS_RUNTIME_DIR`).
pub(crate) fn runtime_dir() -> PathBuf {
    if let Some(custom) = non_empty_env_path("DRAFTR_ZONOS_RUNTIME_DIR") {
        return custom;
    }
    #[cfg(target_os = "macos")]
    {
        crate::storage::data_dir().join("runtimes").join("zonos3")
    }
    #[cfg(not(target_os = "macos"))]
    {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        base.join("Draftr").join("runtimes").join("zonos3")
    }
}

/// `%APPDATA%\Draftr\models\zonos3` (or non-empty `DRAFTR_ZONOS_MODELS_DIR`).
pub(crate) fn models_dir() -> PathBuf {
    if let Some(custom) = non_empty_env_path("DRAFTR_ZONOS_MODELS_DIR") {
        return custom;
    }
    crate::storage::data_dir().join("models").join("zonos3")
}

/// Optional `DRAFTR_ZONOS_VOICES_DIR` override for stock voice directory.
pub(crate) fn voices_dir_override() -> Option<PathBuf> {
    non_empty_env_path("DRAFTR_ZONOS_VOICES_DIR")
}

fn find_zonos_exe_in(dir: &Path) -> Option<PathBuf> {
    let exe_name = if cfg!(windows) {
        "zonos3-server.exe"
    } else {
        "zonos3-server"
    };
    find_exe_in(dir, exe_name)
}

fn find_gguf_by_candidates(dir: &Path, preferred: &[&str], prefix: &str) -> Option<PathBuf> {
    for name in preferred {
        let p = dir.join(name);
        if is_valid_gguf_file(&p) {
            return Some(p);
        }
    }
    let mut matches: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| {
                    let lower = n.to_ascii_lowercase();
                    lower.starts_with(prefix) && lower.ends_with(".gguf")
                })
                && is_valid_gguf_file(p)
        })
        .collect();
    matches.sort();
    matches.into_iter().next()
}

fn check_assets_present(runtime: &Path, models: &Path) -> (bool, bool) {
    let rt_ok = find_zonos_exe_in(runtime).is_some();
    let backbone_ok = find_gguf_by_candidates(
        models,
        &["backbone-ptq.gguf", "backbone-q8_0.gguf", "backbone-f16.gguf"],
        "backbone-",
    )
    .is_some();
    let zac_ok =
        find_gguf_by_candidates(models, &["zac-keep2.gguf", "zac.gguf"], "zac").is_some();
    (rt_ok, backbone_ok && zac_ok)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ZonosVoiceOption {
    pub(crate) key: String,
    pub(crate) label: String,
}

fn resolve_voices_dir(models_dir: &Path, voices_dir_override: Option<&Path>) -> Option<PathBuf> {
    let voices_sub = models_dir.join("voices");
    if let Some(over) = voices_dir_override.filter(|p| p.is_dir()) {
        Some(over.to_path_buf())
    } else if voices_sub.is_dir() {
        Some(voices_sub)
    } else if models_dir.join("AmericanFemale.mp3").is_file()
        || models_dir.join("AmericanFemale.embedding.npy").is_file()
    {
        Some(models_dir.to_path_buf())
    } else {
        None
    }
}

fn title_case_ascii(raw: &str) -> String {
    let mut out = String::new();
    for word in raw.split(['_', '-', ' ']).filter(|w| !w.is_empty()) {
        if !out.is_empty() {
            out.push(' ');
        }
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            out.push(first.to_ascii_uppercase());
            out.push_str(&chars.as_str().to_ascii_lowercase());
        }
    }
    out
}

pub(crate) fn format_zonos_voice_label(stem: &str) -> String {
    let trimmed = stem.trim();
    match trimmed {
        "AmericanFemale" => return "American Female".into(),
        "AmericanMale" => return "American Male".into(),
        "BritishFemale" => return "British Female".into(),
        _ => {}
    }
    let parts: Vec<&str> = trimmed.split('_').collect();
    if parts.len() >= 3 {
        let name = parts[0];
        let lang_tag = parts[1];
        let gender = parts[2];
        let descriptor = lang_tag
            .split_once('-')
            .map(|(_, d)| d)
            .unwrap_or(lang_tag);
        let desc_clean = match descriptor.to_ascii_lowercase().as_str() {
            "announcervoice" => "Announcer".into(),
            "asrm" | "asmr" => "ASMR".into(),
            "energetic" => "Energetic".into(),
            "american" => "American".into(),
            "british" => "British".into(),
            "irish" => "Irish".into(),
            "witch" => "Witch".into(),
            "anime" => "Anime".into(),
            _ => title_case_ascii(descriptor),
        };
        let g = match gender.to_ascii_uppercase().as_str() {
            "F" => Some("F"),
            "M" => Some("M"),
            _ => None,
        };
        return match (desc_clean.is_empty(), g) {
            (false, Some(gs)) => format!("{name} ({desc_clean} · {gs})"),
            (false, None) => format!("{name} ({desc_clean})"),
            (true, Some(gs)) => format!("{name} ({gs})"),
            (true, None) => title_case_ascii(trimmed),
        };
    }
    let mut spaced = String::new();
    let mut prev_lower = false;
    for ch in trimmed.chars() {
        if matches!(ch, '_' | '-') {
            if !spaced.ends_with(' ') && !spaced.is_empty() {
                spaced.push(' ');
            }
            prev_lower = false;
            continue;
        }
        if ch.is_ascii_uppercase() && prev_lower && !spaced.ends_with(' ') {
            spaced.push(' ');
        }
        spaced.push(ch);
        prev_lower = ch.is_ascii_lowercase();
    }
    if spaced.is_empty() {
        trimmed.to_owned()
    } else {
        spaced
    }
}

fn collect_voice_stems_in(dir: &Path, stems: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let stem = name
            .strip_suffix(".embedding.npy")
            .or_else(|| name.strip_suffix(".codes.npy"));
        if let Some(stem) = stem.filter(|s| !s.trim().is_empty()) {
            stems.push(stem.to_owned());
        }
    }
}

pub(crate) fn list_local_zonos_voices(
    models_dir: &Path,
    voices_dir_override: Option<&Path>,
) -> Vec<ZonosVoiceOption> {
    let Some(dir) = resolve_voices_dir(models_dir, voices_dir_override) else {
        return Vec::new();
    };
    let mut stems = Vec::new();
    collect_voice_stems_in(&dir, &mut stems);
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                collect_voice_stems_in(&p, &mut stems);
            }
        }
    }
    stems.sort();
    stems.dedup();
    let mut options: Vec<ZonosVoiceOption> = stems
        .into_iter()
        .map(|key| {
            let label = format_zonos_voice_label(&key);
            ZonosVoiceOption { key, label }
        })
        .collect();
    options.sort_by_key(|a| a.label.to_ascii_lowercase());
    options
}

pub(crate) fn discover_zonos_assets(
    runtime_dir: &Path,
    models_dir: &Path,
    voices_dir_override: Option<&Path>,
) -> Result<ZonosAssets, String> {
    let exe = find_zonos_exe_in(runtime_dir).ok_or_else(|| {
        format!(
            "Local Zonos runtime (zonos3-server.exe) was not found in {}.",
            runtime_dir.display()
        )
    })?;
    let backbone_gguf = find_gguf_by_candidates(
        models_dir,
        &["backbone-ptq.gguf", "backbone-q8_0.gguf", "backbone-f16.gguf"],
        "backbone-",
    )
    .ok_or_else(|| {
        format!(
            "Zonos backbone GGUF (backbone-ptq.gguf) was not found in {}.",
            models_dir.display()
        )
    })?;
    let zac_gguf = find_gguf_by_candidates(models_dir, &["zac-keep2.gguf", "zac.gguf"], "zac")
        .ok_or_else(|| {
            format!(
                "Zonos ZAC decoder GGUF (zac-keep2.gguf) was not found in {}.",
                models_dir.display()
            )
        })?;

    let voices_dir = resolve_voices_dir(models_dir, voices_dir_override);

    Ok(ZonosAssets {
        exe,
        backbone_gguf,
        zac_gguf,
        voices_dir,
    })
}

pub(crate) fn build_zonos_server_args(
    assets: &ZonosAssets,
    port: u16,
    cpu_fallback: bool,
) -> Vec<String> {
    let mut args = vec![
        assets.backbone_gguf.to_string_lossy().into_owned(),
        "--zac".into(),
        assets.zac_gguf.to_string_lossy().into_owned(),
        "--host".into(),
        "127.0.0.1".into(),
        "--port".into(),
        port.to_string(),
        "--batch".into(),
        "1".into(),
        if cpu_fallback { "--cpu" } else { "--gpu" }.into(),
    ];
    if let Some(ref voices) = assets.voices_dir {
        args.push("--tts-default-voices-dir".into());
        args.push(voices.to_string_lossy().into_owned());
    }
    args
}

pub(crate) fn build_zonos_child_path_with_cuda_roots(
    exe: &Path,
    cuda_path_env: Option<&OsStr>,
    cuda_toolkit_root: Option<&Path>,
    existing_path: Option<&OsStr>,
) -> OsString {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(dir) = exe.parent() {
        candidates.push(dir.to_path_buf());
        let bin = dir.join("bin");
        if bin.is_dir() {
            candidates.push(bin);
        }
    }
    if let Some(cuda_env) = cuda_path_env.filter(|v| !v.is_empty()) {
        let bin = PathBuf::from(cuda_env).join("bin");
        if bin.is_dir() {
            candidates.push(bin);
        }
    }
    if let Some(root) = cuda_toolkit_root.filter(|p| p.is_dir()) {
        if let Ok(entries) = std::fs::read_dir(root) {
            let mut version_bins: Vec<((u32, u32, String), PathBuf)> = entries
                .flatten()
                .filter_map(|e| {
                    let p = e.path();
                    if !p.is_dir() {
                        return None;
                    }
                    let name = e.file_name().to_string_lossy().into_owned();
                    let ver = name.strip_prefix('v')?;
                    let mut parts = ver.split('.');
                    let major = parts.next()?.parse::<u32>().ok()?;
                    let minor = parts
                        .next()
                        .and_then(|s| s.parse::<u32>().ok())
                        .unwrap_or(0);
                    let bin = p.join("bin");
                    bin.is_dir().then_some(((major, minor, name), bin))
                })
                .collect();
            version_bins.sort_by(|a, b| b.0.cmp(&a.0));
            for (_, bin) in version_bins {
                candidates.push(bin);
            }
        }
    }
    if let Some(existing) = existing_path {
        candidates.extend(std::env::split_paths(existing));
    }

    let mut seen: HashSet<String> = HashSet::new();
    let mut deduped: Vec<PathBuf> = Vec::with_capacity(candidates.len());
    for dir in candidates {
        let raw = dir.to_string_lossy();
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = if cfg!(windows) {
            trimmed.to_ascii_lowercase()
        } else {
            trimmed.to_owned()
        };
        if seen.insert(key) {
            deduped.push(dir);
        }
    }
    std::env::join_paths(deduped).unwrap_or_default()
}

pub(crate) fn build_zonos_child_path(exe: &Path, existing_path: Option<&OsStr>) -> OsString {
    let cuda_env = std::env::var_os("CUDA_PATH");
    #[cfg(windows)]
    let toolkit_root = Some(Path::new(r"C:\Program Files\NVIDIA GPU Computing Toolkit\CUDA"));
    #[cfg(not(windows))]
    let toolkit_root: Option<&Path> = None;
    build_zonos_child_path_with_cuda_roots(exe, cuda_env.as_deref(), toolkit_root, existing_path)
}

pub(crate) struct ZonosEndpoint {
    pub(crate) base_url: String,
    pub(crate) access_token: String,
    pub(crate) voice_id: Option<String>,
    pub(crate) voice_label: Option<String>,
    pub(crate) speakers: Vec<crate::tts::ZonosSpeakerInfo>,
    pub(crate) cpu_fallback: bool,
    _in_flight: Option<InFlightGuard>,
}

pub(crate) struct ResolvedZonosSpeaker<'a> {
    pub(crate) id: Option<&'a str>,
    pub(crate) label: Option<&'a str>,
    pub(crate) has_reference: bool,
    pub(crate) has_embedding: bool,
    pub(crate) fell_back: bool,
}

impl ZonosEndpoint {
    pub(crate) fn resolve_speaker(&self, requested: &str) -> ResolvedZonosSpeaker<'_> {
        if let Some(sel) = crate::tts::resolve_zonos_speaker(&self.speakers, requested) {
            return ResolvedZonosSpeaker {
                id: Some(sel.speaker.id.as_str()),
                label: Some(sel.speaker.label.as_str()),
                has_reference: sel.speaker.has_reference,
                has_embedding: sel.speaker.has_embedding,
                fell_back: sel.fell_back,
            };
        }
        ResolvedZonosSpeaker {
            id: self.voice_id.as_deref(),
            label: self.voice_label.as_deref(),
            has_reference: false,
            has_embedding: true,
            fell_back: !requested.trim().is_empty(),
        }
    }
}

impl fmt::Debug for ZonosEndpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ZonosEndpoint")
            .field("base_url", &self.base_url)
            .field("access_token", &"[redacted]")
            .field("voice_id", &self.voice_id)
            .field("voice_label", &self.voice_label)
            .field("cpu_fallback", &self.cpu_fallback)
            .finish()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ZonosSupervisorStatus {
    pub(crate) runtime_installed: bool,
    pub(crate) models_installed: bool,
    pub(crate) running: bool,
    pub(crate) cpu_fallback: bool,
    pub(crate) in_flight: usize,
    pub(crate) idle_unload_secs: u64,
    pub(crate) voice_label: Option<String>,
    pub(crate) last_error: Option<String>,
}

struct RunningZonosChild {
    child: Child,
    #[cfg(windows)]
    _job: Option<JobGuard>,
    port: u16,
    access_token: String,
    voice_id: Option<String>,
    voice_label: Option<String>,
    speakers: Vec<crate::tts::ZonosSpeakerInfo>,
    cpu_fallback: bool,
}

impl RunningZonosChild {
    fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn terminate(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct SupervisorState {
    running: Option<RunningZonosChild>,
    idle_unload_secs: u64,
    last_error: Option<String>,
    active_cancel: Option<Arc<AtomicBool>>,
    cached_assets: Option<((bool, bool), Instant)>,
}

pub(crate) struct ZonosSupervisor {
    lifecycle_lock: Mutex<()>,
    state: Arc<Mutex<SupervisorState>>,
    in_flight: Arc<AtomicUsize>,
    last_activity: Arc<Mutex<Instant>>,
    startup_gen: AtomicU64,
    watchdog_started: AtomicBool,
    watchdog_handle: Mutex<Option<JoinHandle<()>>>,
    reapers: Mutex<Vec<JoinHandle<()>>>,
    stop_signal: Arc<(Mutex<bool>, Condvar)>,
    poll_interval: Duration,
}

impl ZonosSupervisor {
    pub(crate) fn new() -> Self {
        Self::new_with_poll_interval(WATCHDOG_POLL_INTERVAL)
    }

    pub(crate) fn new_with_poll_interval(poll_interval: Duration) -> Self {
        Self {
            lifecycle_lock: Mutex::new(()),
            state: Arc::new(Mutex::new(SupervisorState {
                running: None,
                idle_unload_secs: DEFAULT_IDLE_UNLOAD_SECS,
                last_error: None,
                active_cancel: None,
                cached_assets: None,
            })),
            in_flight: Arc::new(AtomicUsize::new(0)),
            last_activity: Arc::new(Mutex::new(Instant::now())),
            startup_gen: AtomicU64::new(0),
            watchdog_started: AtomicBool::new(false),
            watchdog_handle: Mutex::new(None),
            reapers: Mutex::new(Vec::new()),
            stop_signal: Arc::new((Mutex::new(false), Condvar::new())),
            poll_interval,
        }
    }

    fn track_reaper(&self, handle: JoinHandle<()>) {
        let mut reapers = lock_unpoisoned(&self.reapers);
        let mut i = 0;
        while i < reapers.len() {
            if reapers[i].is_finished() {
                let done = reapers.swap_remove(i);
                let _ = done.join();
            } else {
                i += 1;
            }
        }
        reapers.push(handle);
    }

    fn join_reapers(&self) {
        let handles: Vec<JoinHandle<()>> = {
            let mut reapers = lock_unpoisoned(&self.reapers);
            std::mem::take(&mut *reapers)
        };
        for handle in handles {
            let _ = handle.join();
        }
    }

    pub(crate) fn set_idle_unload_secs(&self, secs: u64) {
        let effective = if secs == 0 {
            DEFAULT_IDLE_UNLOAD_SECS
        } else {
            secs
        };
        lock_unpoisoned(&self.state).idle_unload_secs = effective;
        let (lock, cv) = &*self.stop_signal;
        let _guard = lock_unpoisoned(lock);
        cv.notify_all();
    }

    pub(crate) fn invalidate_asset_cache(&self) {
        let mut st = lock_unpoisoned(&self.state);
        st.cached_assets = None;
        st.last_error = None;
    }

    fn acquire_in_flight(&self) -> InFlightGuard {
        InFlightGuard::acquire(Arc::clone(&self.in_flight), Arc::clone(&self.last_activity))
    }

    fn ensure_watchdog_running(&self) {
        if self
            .watchdog_started
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        {
            let (lock, _) = &*self.stop_signal;
            *lock_unpoisoned(lock) = false;
        }
        let state = Arc::clone(&self.state);
        let in_flight = Arc::clone(&self.in_flight);
        let last_activity = Arc::clone(&self.last_activity);
        let stop_signal = Arc::clone(&self.stop_signal);
        let poll_interval = self.poll_interval;
        let spawned = std::thread::Builder::new()
            .name("zonos-watchdog".into())
            .spawn(move || loop {
                let (lock, cv) = &*stop_signal;
                let stopped = {
                    let guard = lock_unpoisoned(lock);
                    if *guard {
                        true
                    } else {
                        let (guard, _) = cv
                            .wait_timeout(guard, poll_interval)
                            .unwrap_or_else(|e| e.into_inner());
                        *guard
                    }
                };
                if stopped {
                    break;
                }
                let fullscreen_busy = is_fullscreen_3d_app_active();
                let child_to_kill = {
                    let mut st = lock_unpoisoned(&state);
                    if let Some(ref mut proc) = st.running {
                        if !proc.is_alive() {
                            st.running.take()
                        } else {
                            let inflight_now = in_flight.load(Ordering::Acquire);
                            let idle = lock_unpoisoned(&last_activity).elapsed();
                            if should_unload_idle(
                                true,
                                inflight_now,
                                idle,
                                st.idle_unload_secs,
                                fullscreen_busy,
                            ) {
                                st.running.take()
                            } else {
                                None
                            }
                        }
                    } else {
                        None
                    }
                };
                if let Some(child) = child_to_kill {
                    child.terminate();
                }
            });
        match spawned {
            Ok(handle) => {
                *lock_unpoisoned(&self.watchdog_handle) = Some(handle);
            }
            Err(_) => {
                self.watchdog_started.store(false, Ordering::Release);
            }
        }
    }

    pub(crate) fn ensure_ready(
        &self,
        idle_unload_secs: u64,
        cancel: Option<&Arc<AtomicBool>>,
    ) -> Result<ZonosEndpoint, String> {
        let rt = runtime_dir();
        let models = models_dir();
        let voices = voices_dir_override();
        let assets = discover_zonos_assets(&rt, &models, voices.as_deref())?;
        {
            lock_unpoisoned(&self.state).cached_assets = Some(((true, true), Instant::now()));
        }
        self.ensure_ready_with_spawner(idle_unload_secs, cancel, |cpu_fallback, child_cancel| {
            spawn_and_wait_ready(&assets, cpu_fallback, child_cancel, cancel)
        })
    }

    fn ensure_ready_with_spawner(
        &self,
        idle_unload_secs: u64,
        external_cancel: Option<&Arc<AtomicBool>>,
        mut spawn_attempt: impl FnMut(bool, &AtomicBool) -> Result<RunningZonosChild, String>,
    ) -> Result<ZonosEndpoint, String> {
        let effective_idle = if idle_unload_secs == 0 {
            DEFAULT_IDLE_UNLOAD_SECS
        } else {
            idle_unload_secs
        };

        let _lifecycle = lock_unpoisoned(&self.lifecycle_lock);
        self.ensure_watchdog_running();

        let cancel_token = Arc::new(AtomicBool::new(false));
        let my_gen;
        let stale_child;
        {
            let mut st = lock_unpoisoned(&self.state);
            st.idle_unload_secs = effective_idle;
            if let Some(ref mut running) = st.running {
                if running.is_alive() {
                    let guard = self.acquire_in_flight();
                    return Ok(ZonosEndpoint {
                        base_url: format!("http://127.0.0.1:{}", running.port),
                        access_token: running.access_token.clone(),
                        voice_id: running.voice_id.clone(),
                        voice_label: running.voice_label.clone(),
                        speakers: running.speakers.clone(),
                        cpu_fallback: running.cpu_fallback,
                        _in_flight: Some(guard),
                    });
                }
                stale_child = st.running.take();
            } else {
                stale_child = None;
            }
            my_gen = self.startup_gen.load(Ordering::Acquire);
            st.active_cancel = Some(Arc::clone(&cancel_token));
        }

        if let Some(old) = stale_child {
            old.terminate();
        }

        let is_canceled = || {
            external_cancel.is_some_and(|c| c.load(Ordering::Acquire))
                || cancel_token.load(Ordering::Acquire)
                || self.startup_gen.load(Ordering::Acquire) != my_gen
        };

        if is_canceled() {
            let mut st = lock_unpoisoned(&self.state);
            if st
                .active_cancel
                .as_ref()
                .is_some_and(|c| Arc::ptr_eq(c, &cancel_token))
            {
                st.active_cancel = None;
            }
            st.last_error = None;
            return Err(STARTUP_CANCELED_ERR.into());
        }

        // Attempt 1: GPU (`--batch 1 --gpu`).
        let spawned = match spawn_attempt(false, &cancel_token) {
            Ok(child) => Ok(child),
            Err(gpu_err) => {
                if is_canceled() {
                    Err(STARTUP_CANCELED_ERR.to_owned())
                } else {
                    // Attempt 2: Automatic CPU fallback (`--batch 1 --cpu`) if GPU startup fails.
                    spawn_attempt(true, &cancel_token).map_err(|cpu_err| {
                        if is_canceled() {
                            STARTUP_CANCELED_ERR.to_owned()
                        } else {
                            crate::diagnostics::record_event(
                                "zonos",
                                &format!("Startup failed: GPU={gpu_err} | CPU={cpu_err}"),
                            );
                            format!(
                                "Local Zonos could not start (GPU: {gpu_err}; CPU fallback: {cpu_err})"
                            )
                        }
                    })
                }
            }
        };

        match spawned {
            Ok(running) => {
                let mut st = lock_unpoisoned(&self.state);
                if st
                    .active_cancel
                    .as_ref()
                    .is_some_and(|c| Arc::ptr_eq(c, &cancel_token))
                {
                    st.active_cancel = None;
                }
                if is_canceled() {
                    st.last_error = None;
                    drop(st);
                    running.terminate();
                    return Err(STARTUP_CANCELED_ERR.into());
                }
                let guard = self.acquire_in_flight();
                let endpoint = ZonosEndpoint {
                    base_url: format!("http://127.0.0.1:{}", running.port),
                    access_token: running.access_token.clone(),
                    voice_id: running.voice_id.clone(),
                    voice_label: running.voice_label.clone(),
                    speakers: running.speakers.clone(),
                    cpu_fallback: running.cpu_fallback,
                    _in_flight: Some(guard),
                };
                st.last_error = None;
                st.running = Some(running);
                Ok(endpoint)
            }
            Err(err) => {
                let mut st = lock_unpoisoned(&self.state);
                if st
                    .active_cancel
                    .as_ref()
                    .is_some_and(|c| Arc::ptr_eq(c, &cancel_token))
                {
                    st.active_cancel = None;
                }
                if is_canceled() || err == STARTUP_CANCELED_ERR {
                    st.last_error = None;
                    Err(STARTUP_CANCELED_ERR.into())
                } else {
                    st.last_error = Some(err.clone());
                    Err(err)
                }
            }
        }
    }

    pub(crate) fn request_unload(&self) -> bool {
        struct ReaperChild(Option<RunningZonosChild>);
        impl Drop for ReaperChild {
            fn drop(&mut self) {
                if let Some(proc) = self.0.take() {
                    proc.terminate();
                }
            }
        }

        self.startup_gen.fetch_add(1, Ordering::AcqRel);
        let (child, canceled_startup) = {
            let mut st = lock_unpoisoned(&self.state);
            st.last_error = None;
            let canceled = if let Some(cancel) = st.active_cancel.take() {
                cancel.store(true, Ordering::Release);
                true
            } else {
                false
            };
            (st.running.take(), canceled)
        };
        let had_child = child.is_some();
        if let Some(proc) = child {
            let mut guarded = ReaperChild(Some(proc));
            if let Ok(handle) = std::thread::Builder::new()
                .name("zonos-unload".into())
                .spawn(move || {
                    let _ = &mut guarded;
                    drop(guarded);
                })
            {
                self.track_reaper(handle);
            }
        }
        had_child || canceled_startup
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn unload_now(&self) {
        self.startup_gen.fetch_add(1, Ordering::AcqRel);
        {
            let mut st = lock_unpoisoned(&self.state);
            st.last_error = None;
            if let Some(cancel) = st.active_cancel.take() {
                cancel.store(true, Ordering::Release);
            }
        }
        let _lifecycle = lock_unpoisoned(&self.lifecycle_lock);
        let child = {
            let mut st = lock_unpoisoned(&self.state);
            if let Some(cancel) = st.active_cancel.take() {
                cancel.store(true, Ordering::Release);
            }
            st.running.take()
        };
        if let Some(proc) = child {
            proc.terminate();
        }
        self.join_reapers();
    }

    pub(crate) fn shutdown_blocking(&self) {
        self.startup_gen.fetch_add(1, Ordering::AcqRel);
        {
            let mut st = lock_unpoisoned(&self.state);
            if let Some(cancel) = st.active_cancel.take() {
                cancel.store(true, Ordering::Release);
            }
        }
        {
            let (lock, cv) = &*self.stop_signal;
            *lock_unpoisoned(lock) = true;
            cv.notify_all();
        }
        let _lifecycle = lock_unpoisoned(&self.lifecycle_lock);
        let child = {
            let mut st = lock_unpoisoned(&self.state);
            if let Some(cancel) = st.active_cancel.take() {
                cancel.store(true, Ordering::Release);
            }
            st.running.take()
        };
        if let Some(proc) = child {
            proc.terminate();
        }
        self.join_reapers();
        {
            let (lock, cv) = &*self.stop_signal;
            *lock_unpoisoned(lock) = true;
            cv.notify_all();
        }
        if let Some(handle) = lock_unpoisoned(&self.watchdog_handle).take() {
            let _ = handle.join();
        }
        self.watchdog_started.store(false, Ordering::Release);
    }

    pub(crate) fn status(&self) -> ZonosSupervisorStatus {
        let mut st = lock_unpoisoned(&self.state);
        if let Some(ref mut proc) = st.running {
            if !proc.is_alive() {
                if let Some(dead) = st.running.take() {
                    dead.terminate();
                }
            }
        }
        let (runtime_installed, models_installed) = match st.cached_assets {
            Some((val, ts)) if ts.elapsed() < RUNTIME_CACHE_TTL => val,
            _ => {
                let val = check_assets_present(&runtime_dir(), &models_dir());
                st.cached_assets = Some((val, Instant::now()));
                val
            }
        };
        ZonosSupervisorStatus {
            runtime_installed,
            models_installed,
            running: st.running.is_some(),
            cpu_fallback: st.running.as_ref().is_some_and(|r| r.cpu_fallback),
            in_flight: self.in_flight.load(Ordering::Acquire),
            idle_unload_secs: st.idle_unload_secs,
            voice_label: st.running.as_ref().and_then(|r| r.voice_label.clone()),
            last_error: st.last_error.clone(),
        }
    }
}

impl Default for ZonosSupervisor {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for ZonosSupervisor {
    fn drop(&mut self) {
        self.shutdown_blocking();
    }
}

pub(crate) fn supervisor() -> &'static ZonosSupervisor {
    static SUPERVISOR: OnceLock<ZonosSupervisor> = OnceLock::new();
    SUPERVISOR.get_or_init(ZonosSupervisor::new)
}

fn canceled_either(cancel: &AtomicBool, external_cancel: Option<&Arc<AtomicBool>>) -> bool {
    cancel.load(Ordering::Acquire) || external_cancel.is_some_and(|c| c.load(Ordering::Acquire))
}

fn sleep_cancellable_either(
    total: Duration,
    cancel: &AtomicBool,
    external_cancel: Option<&Arc<AtomicBool>>,
) -> bool {
    let deadline = Instant::now() + total;
    loop {
        if canceled_either(cancel, external_cancel) {
            return false;
        }
        let Some(rem) = deadline.checked_duration_since(Instant::now()) else {
            return true;
        };
        if rem.is_zero() {
            return true;
        }
        if !sleep_cancellable(rem.min(Duration::from_millis(25)), cancel) {
            return false;
        }
    }
}

#[cfg(windows)]
fn attach_job_or_kill<J>(
    child: &mut Child,
    create_job: impl FnOnce() -> Option<J>,
    assign_job: impl FnOnce(&J, &Child) -> bool,
) -> Result<J, String> {
    let Some(job) = create_job() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("could not create Windows process group for zonos3-server".into());
    };
    if !assign_job(&job, child) {
        let _ = child.kill();
        let _ = child.wait();
        return Err("could not attach zonos3-server to Windows process group".into());
    }
    Ok(job)
}

fn spawn_and_wait_ready(
    assets: &ZonosAssets,
    cpu_fallback: bool,
    cancel: &AtomicBool,
    external_cancel: Option<&Arc<AtomicBool>>,
) -> Result<RunningZonosChild, String> {
    if canceled_either(cancel, external_cancel) {
        return Err(STARTUP_CANCELED_ERR.into());
    }
    let port = allocate_loopback_port()?;
    let access_token = generate_api_key()?;
    let args = build_zonos_server_args(assets, port, cpu_fallback);
    let child_path = build_zonos_child_path(&assets.exe, std::env::var_os("PATH").as_deref());

    let mut cmd = Command::new(&assets.exe);
    cmd.args(&args)
        .env("ZONOS3_ACCESS_TOKEN", &access_token)
        .env("PATH", child_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    if let Some(dir) = assets.exe.parent() {
        cmd.current_dir(dir);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }

    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("could not launch zonos3-server: {e}"))?;

    #[cfg(windows)]
    let job = Some(attach_job_or_kill(
        &mut child,
        JobGuard::create,
        JobGuard::assign,
    )?);

    wait_for_child_ready(
        child,
        #[cfg(windows)]
        job,
        port,
        access_token,
        cpu_fallback,
        STARTUP_READY_TIMEOUT,
        cancel,
        external_cancel,
    )
}

struct PendingChildGuard {
    child: Option<Child>,
    #[cfg(windows)]
    job: Option<JobGuard>,
}

impl PendingChildGuard {
    fn new(child: Child, #[cfg(windows)] job: Option<JobGuard>) -> Self {
        Self {
            child: Some(child),
            #[cfg(windows)]
            job,
        }
    }

    fn child_mut(&mut self) -> &mut Child {
        self.child.as_mut().expect("pending child already taken")
    }

    #[cfg(windows)]
    fn disarm(mut self) -> (Child, Option<JobGuard>) {
        let child = self.child.take().expect("pending child already taken");
        let job = self.job.take();
        (child, job)
    }

    #[cfg(not(windows))]
    fn disarm(mut self) -> Child {
        self.child.take().expect("pending child already taken")
    }
}

impl Drop for PendingChildGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn wait_for_child_ready(
    mut child: Child,
    #[cfg(windows)] job: Option<JobGuard>,
    port: u16,
    access_token: String,
    cpu_fallback: bool,
    ready_timeout: Duration,
    cancel: &AtomicBool,
    external_cancel: Option<&Arc<AtomicBool>>,
) -> Result<RunningZonosChild, String> {
    let mut stderr_capture = child.stderr.take().map(spawn_stderr_ring);
    let mut guard = PendingChildGuard::new(child, #[cfg(windows)] job);

    if canceled_either(cancel, external_cancel) {
        return Err(STARTUP_CANCELED_ERR.into());
    }

    let base_url = format!("http://127.0.0.1:{port}");
    let health_url = format!("{base_url}/v2/health");
    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .try_proxy_from_env(false)
        .timeout_connect(Duration::from_secs(1))
        .timeout_read(Duration::from_secs(2))
        .build();
    let deadline = Instant::now() + ready_timeout;

    if !sleep_cancellable_either(STARTUP_SETTLE_DELAY, cancel, external_cancel) {
        return Err(STARTUP_CANCELED_ERR.into());
    }

    while Instant::now() < deadline {
        if canceled_either(cancel, external_cancel) {
            return Err(STARTUP_CANCELED_ERR.into());
        }
        match guard.child_mut().try_wait() {
            Ok(Some(status)) => {
                // Process already exited; clear child before guard drops the job handle.
                let _ = guard.child.take();
                if let Some((_, ref mut handle_opt)) = stderr_capture {
                    if let Some(handle) = handle_opt.take() {
                        let _ = handle.join();
                    }
                }
                let tail = stderr_capture
                    .as_ref()
                    .map(|(ring, _)| read_stderr_tail(ring, &access_token))
                    .filter(|s| !s.is_empty());
                return Err(match tail {
                    Some(msg) => format!("exited with {status}: {msg}"),
                    None => format!("exited with {status}"),
                });
            }
            Ok(None) => {}
            Err(e) => {
                return Err(format!("could not monitor zonos3-server: {e}"));
            }
        }

        match agent
            .get(&health_url)
            .set("Authorization", &format!("Bearer {access_token}"))
            .call()
        {
            Ok(resp) if resp.status() == 200 => {
                if canceled_either(cancel, external_cancel) {
                    return Err(STARTUP_CANCELED_ERR.into());
                }
                let probed = crate::tts::probe_zonos_server_cancelable(
                    &base_url,
                    Some(&access_token),
                    Some(cancel),
                    external_cancel,
                );
                if canceled_either(cancel, external_cancel) {
                    return Err(STARTUP_CANCELED_ERR.into());
                }
                #[cfg(windows)]
                let (child, job) = guard.disarm();
                #[cfg(not(windows))]
                let child = guard.disarm();
                return Ok(RunningZonosChild {
                    child,
                    #[cfg(windows)]
                    _job: job,
                    port,
                    access_token,
                    voice_id: probed.voice_id,
                    voice_label: probed.voice_label,
                    speakers: probed.speakers,
                    cpu_fallback,
                });
            }
            Ok(_) | Err(_) => {}
        }

        if !sleep_cancellable_either(STARTUP_POLL_INTERVAL, cancel, external_cancel) {
            return Err(STARTUP_CANCELED_ERR.into());
        }
    }

    Err("timed out waiting for zonos3-server /v2/health readiness".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let unique = format!(
            "draftr-zonos-test-{}-{}-{}",
            name,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        );
        let dir = std::env::temp_dir().join(unique);
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    fn write_dummy_gguf(path: &Path) {
        let mut bytes = vec![0u8; 1_000_064];
        bytes[..4].copy_from_slice(b"GGUF");
        std::fs::write(path, bytes).unwrap();
    }

    #[cfg(windows)]
    fn spawn_dummy_sleeping_child() -> (Child, Option<JobGuard>) {
        use std::os::windows::process::CommandExt;
        let child = Command::new("cmd")
            .args(["/C", "ping -n 30 127.0.0.1 >nul"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .creation_flags(0x0800_0000)
            .spawn()
            .expect("spawn dummy sleeping child");
        let job = JobGuard::create();
        if let Some(ref g) = job {
            let _ = g.assign(&child);
        }
        (child, job)
    }

    #[test]
    fn build_zonos_server_args_uses_positional_backbone_zac_batch1_and_gpu_or_cpu() {
        let assets = ZonosAssets {
            exe: PathBuf::from(r"C:\rt\zonos3-server.exe"),
            backbone_gguf: PathBuf::from(r"C:\models\backbone-ptq.gguf"),
            zac_gguf: PathBuf::from(r"C:\models\zac-keep2.gguf"),
            voices_dir: Some(PathBuf::from(r"C:\voices")),
        };
        let gpu_args = build_zonos_server_args(&assets, 43210, false);
        assert_eq!(gpu_args[0], r"C:\models\backbone-ptq.gguf");
        assert!(gpu_args
            .windows(2)
            .any(|w| w == ["--zac", r"C:\models\zac-keep2.gguf"]));
        assert!(gpu_args.windows(2).any(|w| w == ["--host", "127.0.0.1"]));
        assert!(gpu_args.windows(2).any(|w| w == ["--port", "43210"]));
        assert!(gpu_args.windows(2).any(|w| w == ["--batch", "1"]));
        assert!(gpu_args.contains(&"--gpu".to_owned()));
        assert!(!gpu_args.contains(&"--cpu".to_owned()));
        assert!(gpu_args
            .windows(2)
            .any(|w| w == ["--tts-default-voices-dir", r"C:\voices"]));

        let mut no_voices = assets;
        no_voices.voices_dir = None;
        let cpu_args = build_zonos_server_args(&no_voices, 43211, true);
        assert!(cpu_args.contains(&"--cpu".to_owned()));
        assert!(!cpu_args.contains(&"--gpu".to_owned()));
        assert!(!cpu_args.iter().any(|a| a == "--tts-default-voices-dir"));
    }

    #[test]
    fn discover_zonos_assets_validates_exe_and_gguf_files_and_voices_dir() {
        let root = temp_dir("discover");
        let rt = root.join("rt");
        let nested_rt = rt.join("build-cuda");
        let models = root.join("models");
        let voices = root.join("voices");
        std::fs::create_dir_all(&nested_rt).unwrap();
        std::fs::create_dir_all(&models).unwrap();
        std::fs::create_dir_all(&voices).unwrap();

        let exe = nested_rt.join(if cfg!(windows) {
            "zonos3-server.exe"
        } else {
            "zonos3-server"
        });
        std::fs::write(&exe, b"MZ").unwrap();

        assert!(discover_zonos_assets(&rt, &models, None).is_err());

        let backbone = models.join("backbone-ptq.gguf");
        let zac = models.join("zac-keep2.gguf");
        std::fs::write(&backbone, b"NOTGGUF").unwrap();
        write_dummy_gguf(&zac);
        assert!(discover_zonos_assets(&rt, &models, None).is_err());

        write_dummy_gguf(&backbone);
        let found = discover_zonos_assets(&rt, &models, Some(&voices)).unwrap();
        assert_eq!(found.exe, exe);
        assert_eq!(found.backbone_gguf, backbone);
        assert_eq!(found.zac_gguf, zac);
        assert_eq!(found.voices_dir.as_deref(), Some(voices.as_path()));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn build_zonos_child_path_includes_exe_bin_and_sorted_cuda_dirs_without_duplicates() {
        let root = temp_dir("path");
        let exe_dir = root.join("runtime");
        let exe_bin = exe_dir.join("bin");
        let cuda_root = root.join("cuda_toolkit");
        let cuda_v12_4_bin = cuda_root.join("v12.4").join("bin");
        let cuda_v12_8_bin = cuda_root.join("v12.8").join("bin");
        let cuda_v12_10_bin = cuda_root.join("v12.10").join("bin");
        let cuda_env_root = root.join("cuda_env");
        let cuda_env_bin = cuda_env_root.join("bin");
        for d in [
            &exe_bin,
            &cuda_v12_4_bin,
            &cuda_v12_8_bin,
            &cuda_v12_10_bin,
            &cuda_env_bin,
        ] {
            std::fs::create_dir_all(d).unwrap();
        }
        let exe = exe_dir.join("zonos3-server.exe");
        let existing = std::env::join_paths([&exe_bin, &root]).unwrap();
        let joined = build_zonos_child_path_with_cuda_roots(
            &exe,
            Some(cuda_env_root.as_os_str()),
            Some(&cuda_root),
            Some(existing.as_os_str()),
        );
        let dirs: Vec<PathBuf> = std::env::split_paths(&joined).collect();
        assert_eq!(dirs[0], exe_dir);
        assert_eq!(dirs[1], exe_bin);
        assert_eq!(dirs[2], cuda_env_bin);
        assert!(
            dirs.iter().position(|d| d == &cuda_v12_10_bin).unwrap()
                < dirs.iter().position(|d| d == &cuda_v12_8_bin).unwrap(),
            "numeric CUDA version v12.10 must precede v12.8: {dirs:?}"
        );
        assert!(
            dirs.iter().position(|d| d == &cuda_v12_8_bin).unwrap()
                < dirs.iter().position(|d| d == &cuda_v12_4_bin).unwrap(),
            "newest CUDA version dir must come first: {dirs:?}"
        );
        let exe_bin_count = dirs.iter().filter(|d| *d == &exe_bin).count();
        assert_eq!(exe_bin_count, 1, "must deduplicate PATH entries: {dirs:?}");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn list_local_zonos_voices_scans_dedups_and_formats_labels() {
        assert_eq!(format_zonos_voice_label("AmericanFemale"), "American Female");
        assert_eq!(
            format_zonos_voice_label("Savannah_en-American_F_1"),
            "Savannah (American · F)"
        );
        assert_eq!(
            format_zonos_voice_label("Jett_en-energetic_M_1"),
            "Jett (Energetic · M)"
        );
        assert_eq!(
            format_zonos_voice_label("Thaddeus_en-announcervoice_M_1"),
            "Thaddeus (Announcer · M)"
        );
        assert_eq!(
            format_zonos_voice_label("Willow_en-asrm_F_1"),
            "Willow (ASMR · F)"
        );

        let root = temp_dir("voices");
        let models = root.join("models");
        let voices = models.join("voices");
        let nested = voices.join("English");
        std::fs::create_dir_all(&nested).unwrap();

        std::fs::write(voices.join("AmericanFemale.embedding.npy"), b"x").unwrap();
        std::fs::write(voices.join("AmericanFemale.codes.npy"), b"x").unwrap();
        std::fs::write(voices.join("AmericanFemale.mp3"), b"x").unwrap();
        std::fs::write(nested.join("Savannah_en-American_F_1.codes.npy"), b"x").unwrap();
        std::fs::write(nested.join("Jett_en-energetic_M_1.embedding.npy"), b"x").unwrap();

        let opts = list_local_zonos_voices(&models, None);
        assert_eq!(opts.len(), 3);
        assert!(opts
            .iter()
            .any(|o| o.key == "AmericanFemale" && o.label == "American Female"));
        assert!(opts
            .iter()
            .any(|o| o.key == "Savannah_en-American_F_1" && o.label == "Savannah (American · F)"));
        assert!(opts
            .iter()
            .any(|o| o.key == "Jett_en-energetic_M_1" && o.label == "Jett (Energetic · M)"));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn zonos_endpoint_debug_redacts_access_token() {
        let ep = ZonosEndpoint {
            base_url: "http://127.0.0.1:41234".into(),
            access_token: "super-secret-token".into(),
            voice_id: Some("default_1".into()),
            voice_label: Some("AmericanFemale".into()),
            speakers: Vec::new(),
            cpu_fallback: false,
            _in_flight: None,
        };
        let dbg = format!("{ep:?}");
        assert!(!dbg.contains("super-secret-token"), "token leaked: {dbg}");
        assert!(dbg.contains("[redacted]"), "expected redaction: {dbg}");
    }

    #[cfg(windows)]
    #[test]
    fn supervisor_reuses_child_falls_back_to_cpu_and_unloads_on_idle_with_inflight_protection() {
        let sup = Arc::new(ZonosSupervisor::new_with_poll_interval(Duration::from_millis(25)));
        assert!(!sup.status().running);
        assert_eq!(sup.status().idle_unload_secs, DEFAULT_IDLE_UNLOAD_SECS);

        let attempts = Arc::new(Mutex::new(Vec::<bool>::new()));
        let attempts_ref = Arc::clone(&attempts);
        let ep1 = sup
            .ensure_ready_with_spawner(60, None, |cpu_fallback, _cancel| {
                attempts_ref.lock().unwrap().push(cpu_fallback);
                if !cpu_fallback {
                    return Err("cuda init failed".into());
                }
                let (child, job) = spawn_dummy_sleeping_child();
                Ok(RunningZonosChild {
                    child,
                    _job: job,
                    port: 49100,
                    access_token: "tok1".into(),
                    voice_id: Some("default_af".into()),
                    voice_label: Some("AmericanFemale".into()),
                    speakers: Vec::new(),
                    cpu_fallback: true,
                })
            })
            .expect("CPU fallback should succeed");
        assert_eq!(*attempts.lock().unwrap(), vec![false, true]);
        assert!(ep1.cpu_fallback);
        assert_eq!(sup.status().in_flight, 1);
        assert!(sup.status().running);

        let ep2 = sup
            .ensure_ready_with_spawner(1, None, |_, _| panic!("must reuse running child"))
            .expect("reuse running child");
        assert_eq!(ep2.base_url, "http://127.0.0.1:49100");
        assert_eq!(sup.status().in_flight, 2);
        std::thread::sleep(Duration::from_millis(80));
        assert!(sup.status().running, "must not unload while requests are in flight");

        drop(ep1);
        drop(ep2);
        assert_eq!(sup.status().in_flight, 0);
        if let Some(past) = Instant::now().checked_sub(Duration::from_secs(5)) {
            *lock_unpoisoned(&sup.last_activity) = past;
        }
        sup.set_idle_unload_secs(1);
        let deadline = Instant::now() + Duration::from_secs(2);
        while sup.status().running && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(15));
        }
        assert!(
            !sup.status().running,
            "idle watchdog must unload Zonos back to 0 MB VRAM"
        );

        sup.shutdown_blocking();
    }

    #[cfg(windows)]
    #[test]
    fn supervisor_cancels_before_cpu_fallback_and_unloads_cleanly() {
        let sup = Arc::new(ZonosSupervisor::new());
        let ext_cancel = Arc::new(AtomicBool::new(false));
        let cpu_called = Arc::new(AtomicBool::new(false));
        let cpu_ref = Arc::clone(&cpu_called);
        let cancel_ref = Arc::clone(&ext_cancel);
        let res = sup.ensure_ready_with_spawner(180, Some(&ext_cancel), |cpu_fallback, _cancel| {
            if cpu_fallback {
                cpu_ref.store(true, Ordering::Release);
                panic!("CPU fallback must not run after external cancel");
            }
            cancel_ref.store(true, Ordering::Release);
            Err("gpu aborted".into())
        });
        assert_eq!(res.err().as_deref(), Some(STARTUP_CANCELED_ERR));
        assert!(!cpu_called.load(Ordering::Acquire));
        assert_eq!(sup.status().last_error, None);

        let (child, job) = spawn_dummy_sleeping_child();
        {
            let mut st = lock_unpoisoned(&sup.state);
            st.running = Some(RunningZonosChild {
                child,
                _job: job,
                port: 49101,
                access_token: "tok".into(),
                voice_id: None,
                voice_label: None,
                speakers: Vec::new(),
                cpu_fallback: false,
            });
        }
        assert!(sup.status().running);
        assert!(sup.request_unload());
        assert!(!sup.status().running);
        sup.unload_now();
        assert!(lock_unpoisoned(&sup.reapers).is_empty());
        sup.shutdown_blocking();
    }

    #[cfg(windows)]
    #[test]
    fn attach_job_or_kill_terminates_child_when_job_creation_or_assignment_fails() {
        let (mut c1, _g1) = spawn_dummy_sleeping_child();
        let err1 = attach_job_or_kill(
            &mut c1,
            || -> Option<()> { None },
            |_, _| true,
        )
        .unwrap_err();
        assert!(err1.contains("process group"), "got: {err1}");
        assert!(c1.try_wait().unwrap().is_some(), "child must be killed on create failure");

        let (mut c2, _g2) = spawn_dummy_sleeping_child();
        let err2 = attach_job_or_kill(
            &mut c2,
            || Some(()),
            |_, _| false,
        )
        .unwrap_err();
        assert!(err2.contains("process group"), "got: {err2}");
        assert!(c2.try_wait().unwrap().is_some(), "child must be killed on assign failure");
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires local Zonos runtime + GGUFs via DRAFTR_ZONOS_* env vars"]
    fn zonos_supervisor_live_on_demand_and_unload() {
        let sup = ZonosSupervisor::new_with_poll_interval(Duration::from_millis(50));
        assert!(!sup.status().running, "Zonos must not start until requested");

        let cancel = Arc::new(AtomicBool::new(false));
        let ep = sup
            .ensure_ready(180, Some(&cancel))
            .expect("on-demand Zonos supervisor start failed");
        assert!(sup.status().running);
        assert!(
            ep.base_url.starts_with("http://127.0.0.1:"),
            "expected loopback URL, got {}",
            ep.base_url
        );

        // Unauthenticated requests to the supervised child must be rejected (403).
        let unauth = crate::tts::probe_zonos_server(&ep.base_url, None);
        assert!(!unauth.reachable);
        assert!(unauth.detail.contains("403"), "got: {:?}", unauth);

        // Authenticated requests succeed with named English stock voices + style/speed params.
        let stop = Arc::new(AtomicBool::new(false));
        let sav = ep.resolve_speaker("Savannah");
        let jett = ep.resolve_speaker("Jett");
        let runs = [
            (
                sav.id,
                crate::tts::zonos_generate_params(
                    crate::storage::ZonosVoiceStyle::Upbeat,
                    1.10,
                    sav.has_reference,
                    sav.has_embedding,
                ),
                "Short check with Savannah upbeat.",
            ),
            (
                jett.id.or(ep.voice_id.as_deref()),
                crate::tts::zonos_generate_params(
                    crate::storage::ZonosVoiceStyle::Calm,
                    0.95,
                    jett.has_reference,
                    jett.has_embedding,
                ),
                "Second alternating sentence verifying reused stateful Zonos server context on the RTX 4060.",
            ),
        ];
        for (voice_id, params, prompt) in runs {
            let mut player = crate::tts::StreamingPcmPlayer::new(stop.clone(), false);
            let mut first = false;
            let fmt = crate::tts::stream_zonos_into_player(
                &ep.base_url,
                Some(&ep.access_token),
                voice_id,
                params,
                prompt,
                &mut player,
                &stop,
                || first = true,
            )
            .expect("live Zonos stream failed");
            assert!(first, "expected non-empty streamed PCM chunks");
            assert_eq!(fmt.sample_rate, 44_100);
            assert_eq!(fmt.channels, 1);
            assert_eq!(fmt.encoding, crate::tts::ZonosPcmEncoding::Float32);
        }

        let bound_port: u16 = ep
            .base_url
            .rsplit_once(':')
            .unwrap()
            .1
            .parse()
            .unwrap();
        drop(ep);
        assert_eq!(sup.status().in_flight, 0);

        sup.unload_now();
        assert!(!sup.status().running);
        assert!(
            std::net::TcpStream::connect(("127.0.0.1", bound_port)).is_err(),
            "ephemeral loopback port {bound_port} must be released after unload"
        );
        sup.shutdown_blocking();
    }
}
