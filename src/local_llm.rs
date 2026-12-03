//! Managed local LLM child-process supervisor (`llama-server.exe` from `ggml-org/llama.cpp`, MIT)
//! and Apache-2.0 GGUF model catalog.
//!
//! Safety & VRAM invariants:
//! - ZERO `ggml`, Vulkan, or CUDA libraries are ever loaded inside `draftr.exe` (prevents the
//!   NVIDIA `nvoglv64.dll` `mimalloc` `DLL_THREAD_ATTACH` leak documented in `.ai-context/LESSONS.md`).
//! - `llama-server.exe` runs strictly as an isolated headless child process (`CREATE_NO_WINDOW`)
//!   bound to `127.0.0.1:<ephemeral_port>` with a 32-byte CSPRNG `--api-key` (`ring::rand::SystemRandom`)
//!   and attached to a Win32 `JobGuard` (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`).
//! - Automatic `--n-gpu-layers 0` CPU fallback if Vulkan startup fails.
//! - Idle watchdog wakes every 15 s and terminates the child to **0 MB VRAM** whenever
//!   `in_flight == 0` and either `idle >= idle_unload_secs` or a fullscreen 3D app/game is active
//!   (`SHQueryUserNotificationState` returning `QUNS_RUNNING_D3D_FULL_SCREEN` / `QUNS_BUSY`).

// Wave 1 public supervisor/catalog APIs consumed by Wave 2 UI and engine wiring.

use ring::rand::{SecureRandom, SystemRandom};
use std::collections::VecDeque;
use std::fmt;
use std::io::Read;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

pub const DEFAULT_IDLE_UNLOAD_SECS: u64 = 180;
pub const LOCAL_LLM_CTX_SIZE: u32 = 8192;
pub const WATCHDOG_POLL_INTERVAL: Duration = Duration::from_secs(15);
const STARTUP_READY_TIMEOUT: Duration = Duration::from_secs(45);
const STARTUP_SETTLE_DELAY: Duration = Duration::from_millis(150);
const STARTUP_POLL_INTERVAL: Duration = Duration::from_millis(100);
const MAX_STDERR_CAPTURE_BYTES: usize = 8 * 1024;
const MIN_GGUF_FILE_BYTES: u64 = 1_000_000;

/// Pinned MIT `ggml-org/llama.cpp` Windows Vulkan x64 release metadata.
pub const LLAMA_CPP_PINNED_TAG: &str = "b12900";
pub const LLAMA_CPP_WIN_VULKAN_SHA256: &str =
    "7434b12aca65439475cf5c91d7cc48d08c3e4ee13ca804aaab0dc21aae9e4585";
pub const LLAMA_CPP_WIN_VULKAN_URL: &str =
    "https://github.com/ggml-org/llama.cpp/releases/download/b12900/llama-b12900-bin-win-vulkan-x64.zip";
#[cfg(test)]
pub const LLAMA_CPP_LICENSE: &str = "MIT";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalLlmCatalogEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub filename: &'static str,
    pub tier: &'static str,
    pub disk_mb: u32,
    pub est_vram_mb: u32,
    pub download_url: &'static str,
    pub license: &'static str,
    pub disable_thinking: bool,
    pub note: &'static str,
}

/// Strictly verified **Apache-2.0** GGUF model catalog.
/// (`Qwen2.5-3B` is intentionally excluded because it uses the non-Apache-2.0 Qwen Research License.)
pub const LOCAL_LLM_CATALOG: &[LocalLlmCatalogEntry] = &[
    LocalLlmCatalogEntry {
        id: "qwen2.5-1.5b",
        name: "Qwen 2.5 1.5B Instruct (Q4_K_M)",
        filename: "Qwen2.5-1.5B-Instruct-Q4_K_M.gguf",
        tier: "Fast default · ~1.5 GB VRAM",
        disk_mb: 986,
        est_vram_mb: 1550,
        download_url: "https://huggingface.co/bartowski/Qwen2.5-1.5B-Instruct-GGUF/resolve/main/Qwen2.5-1.5B-Instruct-Q4_K_M.gguf",
        license: "Apache-2.0",
        disable_thinking: false,
        note: "Zero-setup fast default for instant dictation cleanup, transforms, and style matching.",
    },
    LocalLlmCatalogEntry {
        id: "qwen3-4b",
        name: "Qwen 3 4B (Q4_K_M)",
        filename: "Qwen3-4B-Q4_K_M.gguf",
        tier: "Balanced · ~3.3 GB VRAM",
        disk_mb: 2497,
        est_vram_mb: 3300,
        download_url: "https://huggingface.co/Qwen/Qwen3-4B-GGUF/resolve/main/Qwen3-4B-Q4_K_M.gguf",
        license: "Apache-2.0",
        disable_thinking: true,
        note: "Balanced everyday quality for Prompt Lab, meeting summaries, and Ask-a-Meeting on 8 GB GPUs.",
    },
    LocalLlmCatalogEntry {
        id: "qwen2.5-7b",
        name: "Qwen 2.5 7B Instruct (Q4_K_M)",
        filename: "Qwen2.5-7B-Instruct-Q4_K_M.gguf",
        tier: "Heavy · ~5.4 GB VRAM",
        disk_mb: 4683,
        est_vram_mb: 5400,
        download_url: "https://huggingface.co/bartowski/Qwen2.5-7B-Instruct-GGUF/resolve/main/Qwen2.5-7B-Instruct-Q4_K_M.gguf",
        license: "Apache-2.0",
        disable_thinking: false,
        note: "Higher-capacity 7B model for complex rewrites and long meeting transcripts.",
    },
    LocalLlmCatalogEntry {
        id: "granite-4.0-h-1b",
        name: "IBM Granite 4.0 H-1B (Q4_K_M)",
        filename: "granite-4.0-h-1b-Q4_K_M.gguf",
        tier: "Ultra-fast · ~1.4 GB VRAM",
        disk_mb: 901,
        est_vram_mb: 1350,
        download_url: "https://huggingface.co/ibm-granite/granite-4.0-h-1b-GGUF/resolve/main/granite-4.0-h-1b-Q4_K_M.gguf",
        license: "Apache-2.0",
        disable_thinking: false,
        note: "1.5B hybrid Mamba-2 + Transformer model for ultra-fast, low-memory dictation cleanup.",
    },
    LocalLlmCatalogEntry {
        id: "qwen3.5-2b",
        name: "Qwen 3.5 2B (Q4_K_M)",
        filename: "Qwen_Qwen3.5-2B-Q4_K_M.gguf",
        tier: "Fast · ~1.9 GB VRAM",
        disk_mb: 1396,
        est_vram_mb: 1900,
        download_url: "https://huggingface.co/bartowski/Qwen_Qwen3.5-2B-GGUF/resolve/main/Qwen_Qwen3.5-2B-Q4_K_M.gguf",
        license: "Apache-2.0",
        disable_thinking: true,
        note: "Compact Qwen 3.5 2B model with thinking disabled for crisp dictation cleanup and transforms.",
    },
    LocalLlmCatalogEntry {
        id: "granite-4.0-h-micro",
        name: "IBM Granite 4.0 H-Micro (Q4_K_M)",
        filename: "granite-4.0-h-micro-Q4_K_M.gguf",
        tier: "Balanced · ~2.5 GB VRAM",
        disk_mb: 1943,
        est_vram_mb: 2450,
        download_url: "https://huggingface.co/ibm-granite/granite-4.0-h-micro-GGUF/resolve/main/granite-4.0-h-micro-Q4_K_M.gguf",
        license: "Apache-2.0",
        disable_thinking: false,
        note: "3B hybrid Mamba-2 + Transformer model for fast cleanup, Prompt Lab, and rewrites on 8 GB GPUs.",
    },
];

pub fn find_catalog_entry(model_id: &str) -> Option<&'static LocalLlmCatalogEntry> {
    LOCAL_LLM_CATALOG.iter().find(|entry| entry.id == model_id)
}

/// Resolves the active Built-in Local AI catalog entry consistently with `engine::uses_builtin_local_ai`.
pub fn active_builtin_model_entry(
    settings: &crate::storage::Settings,
    installed_ids: &std::collections::HashSet<String>,
) -> Option<&'static LocalLlmCatalogEntry> {
    if matches!(
        settings.local_ai_backend,
        crate::storage::LocalAiBackend::Ollama
    ) {
        return None;
    }
    find_catalog_entry(&settings.local_ai_model_id)
        .filter(|e| installed_ids.contains(e.id))
        .or_else(|| {
            LOCAL_LLM_CATALOG
                .iter()
                .find(|e| installed_ids.contains(e.id))
        })
}

/// `%LOCALAPPDATA%\Draftr\runtimes\llama-cpp` (or `~/Library/Application Support/Draftr/runtimes/llama-cpp` on macOS)
pub fn runtime_dir() -> PathBuf {
    crate::storage::local_data_base_dir()
        .join("Draftr")
        .join("runtimes")
        .join("llama-cpp")
}

/// `%APPDATA%\Draftr\models\llm`
pub fn models_dir() -> PathBuf {
    crate::storage::data_dir().join("models").join("llm")
}

pub fn find_llama_server_in(dir: &Path) -> Option<PathBuf> {
    let exe_name = if cfg!(windows) { "llama-server.exe" } else { "llama-server" };
    let direct = dir.join(exe_name);
    if direct.is_file() {
        return Some(direct);
    }
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let nested = path.join(exe_name);
            if nested.is_file() {
                return Some(nested);
            }
            if let Ok(sub) = std::fs::read_dir(&path) {
                for sub_entry in sub.flatten() {
                    let candidate = sub_entry.path().join(exe_name);
                    if candidate.is_file() {
                        return Some(candidate);
                    }
                }
            }
        }
    }
    None
}

pub fn runtime_exe_path() -> Option<PathBuf> {
    if let Some(managed) = find_llama_server_in(&runtime_dir()) {
        return Some(managed);
    }
    #[cfg(not(windows))]
    {
        return crate::storage::find_system_exe("llama-server");
    }
    #[cfg(windows)]
    None
}

pub fn runtime_installed() -> bool {
    runtime_exe_path().is_some()
}

pub fn model_path(model_id: &str) -> Option<PathBuf> {
    let entry = find_catalog_entry(model_id)?;
    Some(models_dir().join(entry.filename))
}

pub fn is_valid_gguf_file(path: &Path) -> bool {
    let Ok(meta) = path.metadata() else {
        return false;
    };
    if !meta.is_file() || meta.len() < MIN_GGUF_FILE_BYTES {
        return false;
    }
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 4];
    file.read_exact(&mut magic).is_ok() && &magic == b"GGUF"
}

pub fn model_file_installed(model_id: &str) -> bool {
    model_path(model_id).is_some_and(|p| is_valid_gguf_file(&p))
}

/// Returns `true` when both the managed `llama-server.exe` runtime and the selected Apache-2.0 GGUF
/// model file are installed and ready to run.
pub fn is_installed(model_id: &str) -> bool {
    runtime_installed() && model_file_installed(model_id)
}

/// Returns the first catalog model ID that is fully installed (runtime + GGUF), preferring the
/// fast default entry first.
pub fn any_installed_model_id() -> Option<&'static str> {
    if !runtime_installed() {
        return None;
    }
    LOCAL_LLM_CATALOG
        .iter()
        .find(|entry| model_file_installed(entry.id))
        .map(|entry| entry.id)
}

/// Generates a 32-byte (64 lowercase hex characters) cryptographically random API key via `ring`.
pub fn generate_api_key() -> Result<String, String> {
    let rng = SystemRandom::new();
    let mut bytes = [0u8; 32];
    rng.fill(&mut bytes)
        .map_err(|_| "Could not generate a secure local LLM API key.".to_string())?;
    let mut hex = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{b:02x}");
    }
    Ok(hex)
}

fn allocate_loopback_port() -> Result<u16, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("Could not allocate a local loopback port: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("Could not inspect allocated loopback port: {e}"))?
        .port();
    drop(listener);
    if port == 0 {
        return Err("OS returned port 0 for local LLM server.".into());
    }
    Ok(port)
}

fn build_llama_server_args(
    model_path: &Path,
    port: u16,
    api_key: &str,
    cpu_fallback: bool,
) -> Vec<String> {
    let ngl = if cpu_fallback { "0" } else { "99" };
    let flash_attn = if cpu_fallback { "off" } else { "on" };
    let mut args = vec![
        "--model".into(),
        model_path.to_string_lossy().into_owned(),
        "--host".into(),
        "127.0.0.1".into(),
        "--port".into(),
        port.to_string(),
        "--api-key".into(),
        api_key.to_owned(),
        "--ctx-size".into(),
        LOCAL_LLM_CTX_SIZE.to_string(),
        "--n-gpu-layers".into(),
        ngl.into(),
        "--flash-attn".into(),
        flash_attn.into(),
        "--parallel".into(),
        "1".into(),
        "--no-webui".into(),
    ];
    #[cfg(target_os = "macos")]
    if !cpu_fallback {
        args.extend([
            "--cache-type-k".into(),
            "q8_0".into(),
            "--cache-type-v".into(),
            "q8_0".into(),
        ]);
    }
    args
}

fn lock_unpoisoned<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Pure watchdog decision function: determines whether an active `llama-server.exe` child should
/// be terminated to drop VRAM usage back to 0 MB.
pub fn should_unload_idle(
    running: bool,
    in_flight: usize,
    idle_elapsed: Duration,
    idle_unload_secs: u64,
    fullscreen_3d_busy: bool,
) -> bool {
    if !running || in_flight > 0 {
        return false;
    }
    if fullscreen_3d_busy {
        return true;
    }
    idle_unload_secs > 0 && idle_elapsed >= Duration::from_secs(idle_unload_secs)
}

/// Detects Windows fullscreen Direct3D games or exclusive busy apps via `SHQueryUserNotificationState`.
#[cfg(windows)]
pub fn is_fullscreen_3d_app_active() -> bool {
    use windows::Win32::UI::Shell::{
        SHQueryUserNotificationState, QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN,
    };
    unsafe {
        matches!(
            SHQueryUserNotificationState(),
            Ok(state) if state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_BUSY
        )
    }
}

#[cfg(not(windows))]
pub fn is_fullscreen_3d_app_active() -> bool {
    false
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

    fn assign(&self, child: &Child) -> bool {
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

/// RAII guard tracking an active in-flight inference request against `LocalLlmSupervisor`.
/// While any guard is alive, `in_flight > 0` and the idle watchdog will never terminate the child.
pub struct InFlightGuard {
    in_flight: Arc<AtomicUsize>,
    last_activity: Arc<Mutex<Instant>>,
}

impl InFlightGuard {
    fn acquire(in_flight: Arc<AtomicUsize>, last_activity: Arc<Mutex<Instant>>) -> Self {
        in_flight.fetch_add(1, Ordering::AcqRel);
        *lock_unpoisoned(&last_activity) = Instant::now();
        Self { in_flight, last_activity }
    }
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        // Refresh last_activity BEFORE decrementing in_flight so the watchdog never sees
        // in_flight == 0 with a stale timestamp from before a long inference request.
        *lock_unpoisoned(&self.last_activity) = Instant::now();
        self.in_flight.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Active loopback connection handle for the managed `llama-server.exe` child process.
/// Holds an RAII `InFlightGuard` for the lifetime of the request.
pub struct LocalLlmEndpoint {
    pub base_url: String,
    pub api_key: String,
    pub model_id: String,
    pub disable_thinking: bool,
    pub cpu_fallback: bool,
    _in_flight: Option<InFlightGuard>,
}

impl LocalLlmEndpoint {
    /// Constructs a test endpoint pointing at a mock `127.0.0.1` server without spawning a child.
    #[cfg(test)]
    pub(crate) fn for_test(
        base_url: impl Into<String>,
        api_key: impl Into<String>,
        model_id: impl Into<String>,
        disable_thinking: bool,
    ) -> Self {
        Self {
            base_url: base_url.into(),
            api_key: api_key.into(),
            model_id: model_id.into(),
            disable_thinking,
            cpu_fallback: false,
            _in_flight: None,
        }
    }
}

impl fmt::Debug for LocalLlmEndpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LocalLlmEndpoint")
            .field("base_url", &self.base_url)
            .field("api_key", &"[redacted]")
            .field("model_id", &self.model_id)
            .field("disable_thinking", &self.disable_thinking)
            .field("cpu_fallback", &self.cpu_fallback)
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalLlmStatus {
    pub runtime_installed: bool,
    pub running: bool,
    pub model_id: Option<String>,
    pub port: Option<u16>,
    pub cpu_fallback: bool,
    pub in_flight: usize,
    pub idle_secs: u64,
    pub idle_unload_secs: u64,
    pub last_error: Option<String>,
}

struct RunningChild {
    child: Child,
    #[cfg(windows)]
    _job: Option<JobGuard>,
    model_id: String,
    port: u16,
    api_key: String,
    disable_thinking: bool,
    cpu_fallback: bool,
}

impl RunningChild {
    fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn terminate(mut self) {
        let pid = self.child.id();
        let _ = self.child.kill();
        let _ = self.child.wait();
        #[cfg(target_os = "macos")]
        crate::winput::unregister_child_pid(pid);
        // Dropping `_job` closes the Win32 Job handle (JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE).
    }
}

struct SupervisorState {
    running: Option<RunningChild>,
    idle_unload_secs: u64,
    last_error: Option<String>,
}

pub struct LocalLlmSupervisor {
    /// Serializes process spawn/unload transitions without blocking `status()` reads from UI.
    lifecycle_lock: Mutex<()>,
    state: Arc<Mutex<SupervisorState>>,
    in_flight: Arc<AtomicUsize>,
    last_activity: Arc<Mutex<Instant>>,
    watchdog_started: AtomicBool,
    stop_signal: Arc<(Mutex<bool>, Condvar)>,
}

impl LocalLlmSupervisor {
    pub fn new() -> Self {
        Self {
            lifecycle_lock: Mutex::new(()),
            state: Arc::new(Mutex::new(SupervisorState {
                running: None,
                idle_unload_secs: DEFAULT_IDLE_UNLOAD_SECS,
                last_error: None,
            })),
            in_flight: Arc::new(AtomicUsize::new(0)),
            last_activity: Arc::new(Mutex::new(Instant::now())),
            watchdog_started: AtomicBool::new(false),
            stop_signal: Arc::new((Mutex::new(false), Condvar::new())),
        }
    }

    /// Acquires an RAII in-flight guard manually (primarily for tests or multi-step sessions).
    pub fn acquire_in_flight(&self) -> InFlightGuard {
        InFlightGuard::acquire(Arc::clone(&self.in_flight), Arc::clone(&self.last_activity))
    }

    #[cfg(test)]
    pub fn in_flight_count(&self) -> usize {
        self.in_flight.load(Ordering::Acquire)
    }

    fn ensure_watchdog_running(&self) {
        if self
            .watchdog_started
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        let state = Arc::clone(&self.state);
        let in_flight = Arc::clone(&self.in_flight);
        let last_activity = Arc::clone(&self.last_activity);
        let stop_signal = Arc::clone(&self.stop_signal);
        let spawned = std::thread::Builder::new()
            .name("local-llm-watchdog".into())
            .spawn(move || {
                loop {
                    let (lock, cv) = &*stop_signal;
                    let stopped = {
                        let guard = lock_unpoisoned(lock);
                        if *guard {
                            true
                        } else {
                            let (guard, _) = cv
                                .wait_timeout(guard, WATCHDOG_POLL_INTERVAL)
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
                }
            });
        if spawned.is_err() {
            self.watchdog_started.store(false, Ordering::Release);
        }
    }

    /// Ensures the managed `llama-server.exe` child process is running and healthy for `model_id`,
    /// returning an authenticated loopback endpoint holding an RAII `InFlightGuard`.
    pub fn ensure_ready(
        &self,
        model_id: &str,
        idle_unload_secs: u64,
    ) -> Result<LocalLlmEndpoint, String> {
        let entry = find_catalog_entry(model_id)
            .ok_or_else(|| format!("Unknown built-in local AI model: {model_id}"))?;
        if entry.license != "Apache-2.0" {
            return Err("Selected local AI model does not carry an approved permissive license.".into());
        }
        let exe = runtime_exe_path()
            .ok_or_else(|| "Built-in local AI runtime (llama-server.exe) is not installed.".to_string())?;
        let gguf = models_dir().join(entry.filename);
        if !is_valid_gguf_file(&gguf) {
            return Err(format!("Built-in local AI model {} is not installed.", entry.name));
        }
        let effective_idle = if idle_unload_secs == 0 {
            DEFAULT_IDLE_UNLOAD_SECS
        } else {
            idle_unload_secs
        };

        let _lifecycle = lock_unpoisoned(&self.lifecycle_lock);
        self.ensure_watchdog_running();

        // Fast path: reuse healthy child already serving the requested model.
        let mut stale_child = None;
        {
            let mut st = lock_unpoisoned(&self.state);
            st.idle_unload_secs = effective_idle;
            if let Some(ref mut running) = st.running {
                if running.model_id == entry.id && running.is_alive() {
                    let guard = self.acquire_in_flight();
                    return Ok(LocalLlmEndpoint {
                        base_url: format!("http://127.0.0.1:{}", running.port),
                        api_key: running.api_key.clone(),
                        model_id: running.model_id.clone(),
                        disable_thinking: running.disable_thinking,
                        cpu_fallback: running.cpu_fallback,
                        _in_flight: Some(guard),
                    });
                }
                stale_child = st.running.take();
            }
        }
        if let Some(old) = stale_child {
            old.terminate();
        }

        // Attempt 1: Vulkan GPU offload (`--n-gpu-layers 99 --flash-attn on`).
        let spawned = match spawn_and_wait_ready(&exe, &gguf, entry, false) {
            Ok(child) => Ok(child),
            Err(vulkan_err) => {
                // Attempt 2: Automatic `--n-gpu-layers 0` CPU fallback if Vulkan startup fails.
                spawn_and_wait_ready(&exe, &gguf, entry, true).map_err(|cpu_err| {
                    crate::diagnostics::record_event(
                        "local-ai",
                        &format!(
                            "Startup failed (model={}): Vulkan={} | CPU={}",
                            entry.id, vulkan_err, cpu_err
                        ),
                    );
                    format!(
                        "Built-in local AI could not start (Vulkan: {vulkan_err}; CPU fallback: {cpu_err})"
                    )
                })
            }
        };

        match spawned {
            Ok(running) => {
                let guard = self.acquire_in_flight();
                let endpoint = LocalLlmEndpoint {
                    base_url: format!("http://127.0.0.1:{}", running.port),
                    api_key: running.api_key.clone(),
                    model_id: running.model_id.clone(),
                    disable_thinking: running.disable_thinking,
                    cpu_fallback: running.cpu_fallback,
                    _in_flight: Some(guard),
                };
                let mut st = lock_unpoisoned(&self.state);
                st.last_error = None;
                st.running = Some(running);
                Ok(endpoint)
            }
            Err(err) => {
                lock_unpoisoned(&self.state).last_error = Some(err.clone());
                Err(err)
            }
        }
    }

    /// Immediately terminates the managed `llama-server.exe` child process, freeing 100% of VRAM.
    pub fn unload_now(&self) {
        let _lifecycle = lock_unpoisoned(&self.lifecycle_lock);
        let child = lock_unpoisoned(&self.state).running.take();
        if let Some(proc) = child {
            proc.terminate();
        }
    }

    /// Non-blocking snapshot of the local LLM supervisor state for UI and diagnostics.
    pub fn status(&self) -> LocalLlmStatus {
        let mut st = lock_unpoisoned(&self.state);
        if let Some(ref mut proc) = st.running {
            if !proc.is_alive() {
                if let Some(dead) = st.running.take() {
                    dead.terminate();
                }
            }
        }
        let idle_secs = if st.running.is_some() {
            lock_unpoisoned(&self.last_activity).elapsed().as_secs()
        } else {
            0
        };
        LocalLlmStatus {
            runtime_installed: runtime_installed(),
            running: st.running.is_some(),
            model_id: st.running.as_ref().map(|r| r.model_id.clone()),
            port: st.running.as_ref().map(|r| r.port),
            cpu_fallback: st.running.as_ref().is_some_and(|r| r.cpu_fallback),
            in_flight: self.in_flight.load(Ordering::Acquire),
            idle_secs,
            idle_unload_secs: st.idle_unload_secs,
            last_error: st.last_error.clone(),
        }
    }
}

impl Default for LocalLlmSupervisor {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for LocalLlmSupervisor {
    fn drop(&mut self) {
        {
            let (lock, cv) = &*self.stop_signal;
            *lock_unpoisoned(lock) = true;
            cv.notify_all();
        }
        self.unload_now();
    }
}

/// Process-wide singleton supervisor for the managed `llama-server.exe` child process.
pub fn supervisor() -> &'static LocalLlmSupervisor {
    static SUPERVISOR: OnceLock<LocalLlmSupervisor> = OnceLock::new();
    SUPERVISOR.get_or_init(LocalLlmSupervisor::new)
}

fn spawn_stderr_ring(stderr: std::process::ChildStderr) -> Arc<Mutex<VecDeque<u8>>> {
    let buf = Arc::new(Mutex::new(VecDeque::with_capacity(1024)));
    let sink = Arc::clone(&buf);
    let _ = std::thread::Builder::new()
        .name("local-llm-stderr".into())
        .spawn(move || {
            let mut reader = stderr;
            let mut chunk = [0u8; 1024];
            while let Ok(n) = reader.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                let mut ring = lock_unpoisoned(&sink);
                for &b in &chunk[..n] {
                    if ring.len() >= MAX_STDERR_CAPTURE_BYTES {
                        ring.pop_front();
                    }
                    ring.push_back(b);
                }
            }
        });
    buf
}

fn read_stderr_tail(ring: &Arc<Mutex<VecDeque<u8>>>, api_key: &str) -> String {
    let bytes: Vec<u8> = lock_unpoisoned(ring).iter().copied().collect();
    let raw = String::from_utf8_lossy(&bytes);
    let tail = raw
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("")
        .trim();
    let scrubbed = if api_key.is_empty() {
        tail.to_owned()
    } else {
        tail.replace(api_key, "[redacted]")
    };
    crate::cleanup::sanitize_provider_detail(&scrubbed)
}

fn spawn_and_wait_ready(
    exe: &Path,
    gguf: &Path,
    entry: &'static LocalLlmCatalogEntry,
    cpu_fallback: bool,
) -> Result<RunningChild, String> {
    let port = allocate_loopback_port()?;
    let api_key = generate_api_key()?;
    let args = build_llama_server_args(gguf, port, &api_key, cpu_fallback);

    let mut cmd = Command::new(exe);
    cmd.args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir);
    }
    if cpu_fallback {
        // Prevent a failing Vulkan ICD from crashing the CPU fallback process.
        cmd.env("VK_DRIVER_FILES", "nonexistent")
            .env("VK_ICD_FILENAMES", "nonexistent");
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }

    let child = cmd
        .spawn()
        .map_err(|e| format!("could not launch llama-server: {e}"))?;
    #[cfg(target_os = "macos")]
    crate::winput::register_child_pid(child.id());

    #[cfg(windows)]
    let job = {
        let j = JobGuard::create();
        if let Some(ref guard) = j {
            let _ = guard.assign(&child);
        }
        j
    };

    wait_for_child_ready(
        child,
        #[cfg(windows)]
        job,
        port,
        api_key,
        entry.id,
        entry.disable_thinking,
        cpu_fallback,
        STARTUP_READY_TIMEOUT,
    )
}

#[allow(clippy::too_many_arguments)]
fn wait_for_child_ready(
    mut child: Child,
    #[cfg(windows)] job: Option<JobGuard>,
    port: u16,
    api_key: String,
    model_id: &str,
    disable_thinking: bool,
    cpu_fallback: bool,
    ready_timeout: Duration,
) -> Result<RunningChild, String> {
    let stderr_ring = child.stderr.take().map(spawn_stderr_ring);

    let health_url = format!("http://127.0.0.1:{port}/health");
    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .try_proxy_from_env(false)
        .timeout_connect(Duration::from_secs(1))
        .timeout_read(Duration::from_secs(2))
        .build();
    let deadline = Instant::now() + ready_timeout;

    // Brief pre-poll settle so a fast-exiting child (e.g. bad flag or missing DLL) surfaces on
    // the first try_wait() instead of burning ~1 s in Windows loopback TCP SYN retries.
    std::thread::sleep(STARTUP_SETTLE_DELAY);

    while Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(status)) => {
                #[cfg(target_os = "macos")]
                crate::winput::unregister_child_pid(child.id());
                let tail = stderr_ring
                    .as_ref()
                    .map(|ring| read_stderr_tail(ring, &api_key))
                    .filter(|s| !s.is_empty());
                return Err(match tail {
                    Some(msg) => format!("exited with {status}: {msg}"),
                    None => format!("exited with {status}"),
                });
            }
            Ok(None) => {}
            Err(e) => {
                let pid = child.id();
                let _ = child.kill();
                let _ = child.wait();
                #[cfg(target_os = "macos")]
                crate::winput::unregister_child_pid(pid);
                return Err(format!("could not monitor llama-server: {e}"));
            }
        }

        match agent
            .get(&health_url)
            .set("Authorization", &format!("Bearer {api_key}"))
            .call()
        {
            Ok(resp) if resp.status() == 200 => {
                return Ok(RunningChild {
                    child,
                    #[cfg(windows)]
                    _job: job,
                    model_id: model_id.to_owned(),
                    port,
                    api_key,
                    disable_thinking,
                    cpu_fallback,
                });
            }
            Ok(_) => {}
            Err(ureq::Error::Status(503, _)) => {
                // Model is still loading into VRAM/RAM; keep polling.
            }
            Err(_) => {}
        }
        std::thread::sleep(STARTUP_POLL_INTERVAL);
    }

    let pid = child.id();
    let _ = child.kill();
    let _ = child.wait();
    #[cfg(target_os = "macos")]
    crate::winput::unregister_child_pid(pid);
    Err("timed out waiting for llama-server /health readiness".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_strictly_apache2_and_excludes_qwen25_3b() {
        assert_eq!(LOCAL_LLM_CATALOG.len(), 6);
        let ids: Vec<&str> = LOCAL_LLM_CATALOG.iter().map(|e| e.id).collect();
        assert_eq!(
            ids,
            vec![
                "qwen2.5-1.5b",
                "qwen3-4b",
                "qwen2.5-7b",
                "granite-4.0-h-1b",
                "qwen3.5-2b",
                "granite-4.0-h-micro",
            ]
        );

        for entry in LOCAL_LLM_CATALOG {
            assert_eq!(
                entry.license, "Apache-2.0",
                "model {} must be Apache-2.0",
                entry.id
            );
            assert!(
                !entry.id.to_ascii_lowercase().contains("qwen2.5-3b")
                    && !entry.filename.to_ascii_lowercase().contains("qwen2.5-3b"),
                "Qwen2.5-3B must never appear in catalog"
            );
            assert!(entry.download_url.starts_with("https://huggingface.co/"));
            assert!(entry.filename.ends_with(".gguf"));
            assert!(entry.disk_mb > 0 && entry.est_vram_mb > 0);
        }

        assert!(find_catalog_entry("qwen2.5-1.5b").is_some_and(|e| !e.disable_thinking));
        assert!(find_catalog_entry("qwen3-4b").is_some_and(|e| e.disable_thinking));
        assert!(find_catalog_entry("qwen2.5-7b").is_some_and(|e| !e.disable_thinking));
        assert!(find_catalog_entry("granite-4.0-h-1b").is_some_and(|e| !e.disable_thinking));
        assert!(find_catalog_entry("qwen3.5-2b").is_some_and(|e| e.disable_thinking));
        assert!(find_catalog_entry("granite-4.0-h-micro").is_some_and(|e| !e.disable_thinking));
        assert!(find_catalog_entry("qwen2.5-3b").is_none());
        assert_eq!(LLAMA_CPP_LICENSE, "MIT");
        assert_eq!(LLAMA_CPP_WIN_VULKAN_SHA256.len(), 64);
        assert!(LLAMA_CPP_WIN_VULKAN_SHA256
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
    }

    #[test]
    fn csprng_api_key_is_64_lowercase_hex_and_unique_and_redacted_in_debug() {
        let k1 = generate_api_key().expect("key 1");
        let k2 = generate_api_key().expect("key 2");
        assert_eq!(k1.len(), 64);
        assert_eq!(k2.len(), 64);
        assert!(k1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        assert!(k2.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        assert_ne!(k1, k2);

        let ep = LocalLlmEndpoint::for_test("http://127.0.0.1:41234", &k1, "qwen2.5-1.5b", false);
        let dbg = format!("{ep:?}");
        assert!(!dbg.contains(&k1), "Debug must never leak api_key: {dbg}");
        assert!(dbg.contains("[redacted]"));

        let ring = Arc::new(Mutex::new(VecDeque::from(
            format!("vk init failed for --api-key {k1} Bearer {k2}\n").into_bytes(),
        )));
        let tail = read_stderr_tail(&ring, &k1);
        assert!(!tail.contains(&k1), "stderr tail leaked api_key: {tail}");
        assert!(!tail.contains(&k2), "stderr tail leaked Bearer key: {tail}");
        assert!(tail.contains("[redacted]"));
    }

    #[test]
    fn server_args_cover_vulkan_and_cpu_fallback_modes() {
        let model = Path::new(r"C:\Models\Qwen3-4B-Q4_K_M.gguf");
        let gpu_args = build_llama_server_args(model, 51234, "deadbeef", false);
        assert!(gpu_args.windows(2).any(|w| w == ["--host", "127.0.0.1"]));
        assert!(gpu_args.windows(2).any(|w| w == ["--port", "51234"]));
        assert!(gpu_args.windows(2).any(|w| w == ["--api-key", "deadbeef"]));
        assert!(gpu_args.windows(2).any(|w| w == ["--ctx-size", "8192"]));
        assert!(gpu_args.windows(2).any(|w| w == ["--n-gpu-layers", "99"]));
        assert!(!gpu_args.iter().any(|a| a == "--ngl"));
        assert!(gpu_args.windows(2).any(|w| w == ["--flash-attn", "on"]));
        assert!(gpu_args.windows(2).any(|w| w == ["--parallel", "1"]));
        assert!(gpu_args.iter().any(|a| a == "--no-webui"));

        let cpu_args = build_llama_server_args(model, 51235, "deadbeef", true);
        assert!(cpu_args.windows(2).any(|w| w == ["--n-gpu-layers", "0"]));
        assert!(!cpu_args.iter().any(|a| a == "--ngl"));
        assert!(cpu_args.windows(2).any(|w| w == ["--flash-attn", "off"]));
        assert!(!cpu_args.iter().any(|a| a == "--cache-type-k"));
        if cfg!(target_os = "macos") {
            assert!(gpu_args.windows(2).any(|w| w == ["--cache-type-k", "q8_0"]));
            assert!(gpu_args.windows(2).any(|w| w == ["--cache-type-v", "q8_0"]));
        }
    }

    #[test]
    fn idle_watchdog_state_machine_respects_in_flight_timeout_and_fullscreen_games() {
        // Not running -> never unload
        assert!(!should_unload_idle(false, 0, Duration::from_secs(999), 180, true));

        // Active in-flight request -> NEVER unload even if idle time exceeded or fullscreen game active
        assert!(!should_unload_idle(true, 1, Duration::from_secs(999), 180, false));
        assert!(!should_unload_idle(true, 2, Duration::from_secs(999), 180, true));

        // Idle below threshold and no fullscreen game -> stay warm
        assert!(!should_unload_idle(true, 0, Duration::from_secs(179), 180, false));

        // Idle at/above threshold and in_flight == 0 -> unload to 0 MB VRAM
        assert!(should_unload_idle(true, 0, Duration::from_secs(180), 180, false));
        assert!(should_unload_idle(true, 0, Duration::from_secs(240), 180, false));

        // Fullscreen 3D game active and in_flight == 0 -> immediate unload even after 1 s
        assert!(should_unload_idle(true, 0, Duration::from_secs(1), 180, true));

        // idle_unload_secs == 0 disables timed unload (still unloads on fullscreen 3D game)
        assert!(!should_unload_idle(true, 0, Duration::from_secs(9999), 0, false));
        assert!(should_unload_idle(true, 0, Duration::from_secs(0), 0, true));
    }

    #[test]
    fn in_flight_guard_raii_tracks_nested_requests_and_refreshes_activity() {
        let sup = LocalLlmSupervisor::new();
        assert_eq!(sup.in_flight_count(), 0);
        {
            let g1 = sup.acquire_in_flight();
            assert_eq!(sup.in_flight_count(), 1);
            {
                let g2 = sup.acquire_in_flight();
                assert_eq!(sup.in_flight_count(), 2);
                assert!(!should_unload_idle(
                    true,
                    sup.in_flight_count(),
                    Duration::from_secs(600),
                    180,
                    true,
                ));
                drop(g2);
            }
            assert_eq!(sup.in_flight_count(), 1);
            drop(g1);
        }
        assert_eq!(sup.in_flight_count(), 0);
        let status = sup.status();
        assert!(!status.running);
        assert_eq!(status.in_flight, 0);
    }

    #[test]
    fn gguf_validation_checks_size_and_magic_header() {
        let dir = std::env::temp_dir().join(format!("draftr-gguf-check-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let tiny = dir.join("tiny.gguf");
        std::fs::write(&tiny, b"GGUF\x03\x00\x00\x00").unwrap();
        assert!(!is_valid_gguf_file(&tiny));

        let bad_magic = dir.join("html.gguf");
        let mut fake = vec![b'X'; 1_000_010];
        fake[..4].copy_from_slice(b"<htm");
        std::fs::write(&bad_magic, &fake).unwrap();
        assert!(!is_valid_gguf_file(&bad_magic));

        let good = dir.join("ok.gguf");
        let mut valid = vec![0u8; 1_000_010];
        valid[..4].copy_from_slice(b"GGUF");
        std::fs::write(&good, &valid).unwrap();
        assert!(is_valid_gguf_file(&good));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn job_guard_creates_successfully_for_local_llm() {
        assert!(JobGuard::create().is_some());
    }

    #[cfg(windows)]
    #[test]
    fn wait_for_child_ready_fast_fails_without_loopback_syn_burn() {
        use std::os::windows::process::CommandExt;

        let port = allocate_loopback_port().expect("ephemeral port");
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", "exit", "2"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .creation_flags(0x0800_0000);
        let child = cmd.spawn().expect("spawn cmd");

        let started = Instant::now();
        let Err(err) = wait_for_child_ready(
            child,
            None,
            port,
            "testkey".into(),
            "qwen2.5-1.5b",
            false,
            false,
            Duration::from_secs(5),
        ) else {
            panic!("fast-exiting child must fail readiness");
        };
        let elapsed = started.elapsed();

        assert!(err.contains("exited with"), "unexpected error: {err}");
        assert!(
            elapsed >= Duration::from_millis(40),
            "expected >= 40 ms settle before poll, elapsed={elapsed:?}"
        );
        assert!(
            elapsed < Duration::from_millis(750),
            "fast-exiting child should not burn ~1s+ in loopback TCP SYN retries, elapsed={elapsed:?}"
        );
    }
}
