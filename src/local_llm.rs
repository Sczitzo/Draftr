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

use crate::storage::lock_unpoisoned;
use ring::rand::{SecureRandom, SystemRandom};
use std::collections::VecDeque;
use std::fmt;
use std::io::Read;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub(crate) const DEFAULT_IDLE_UNLOAD_SECS: u64 = 180;
const LOCAL_LLM_CTX_SIZE: u32 = 8192;
const WATCHDOG_POLL_INTERVAL: Duration = Duration::from_secs(15);
const STARTUP_READY_TIMEOUT: Duration = Duration::from_secs(45);
const STARTUP_SETTLE_DELAY: Duration = Duration::from_millis(150);
const STARTUP_POLL_INTERVAL: Duration = Duration::from_millis(100);
const MODEL_SWITCH_DRAIN_TIMEOUT: Duration = Duration::from_secs(10);
const MODEL_SWITCH_DRAIN_POLL: Duration = Duration::from_millis(25);
const RUNTIME_CACHE_TTL: Duration = Duration::from_secs(5);
const STARTUP_CANCELED_ERR: &str = "Local AI startup was canceled.";
const MAX_STDERR_CAPTURE_BYTES: usize = 8 * 1024;
const MIN_GGUF_FILE_BYTES: u64 = 1_000_000;

/// Pinned MIT `ggml-org/llama.cpp` Windows Vulkan x64 release metadata.
pub(crate) const LLAMA_CPP_PINNED_TAG: &str = "b12900";
pub(crate) const LLAMA_CPP_WIN_VULKAN_SHA256: &str =
    "7434b12aca65439475cf5c91d7cc48d08c3e4ee13ca804aaab0dc21aae9e4585";
pub(crate) const LLAMA_CPP_WIN_VULKAN_URL: &str =
    "https://github.com/ggml-org/llama.cpp/releases/download/b12900/llama-b12900-bin-win-vulkan-x64.zip";
#[cfg(test)]
const LLAMA_CPP_LICENSE: &str = "MIT";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LocalLlmCatalogEntry {
    pub(crate) id: &'static str,
    pub(crate) name: &'static str,
    pub(crate) filename: &'static str,
    pub(crate) tier: &'static str,
    pub(crate) disk_mb: u32,
    pub(crate) est_vram_mb: u32,
    pub(crate) download_url: &'static str,
    pub(crate) sha256: &'static str,
    pub(crate) license: &'static str,
    pub(crate) disable_thinking: bool,
    pub(crate) note: &'static str,
}

/// Strictly verified **Apache-2.0** GGUF model catalog.
/// (`Qwen2.5-3B` is intentionally excluded because it uses the non-Apache-2.0 Qwen Research License.)
pub(crate) const LOCAL_LLM_CATALOG: &[LocalLlmCatalogEntry] = &[
    LocalLlmCatalogEntry {
        id: "qwen2.5-1.5b",
        name: "Qwen 2.5 1.5B Instruct (Q4_K_M)",
        filename: "Qwen2.5-1.5B-Instruct-Q4_K_M.gguf",
        tier: "Fast default · ~1.5 GB VRAM",
        disk_mb: 986,
        est_vram_mb: 1550,
        download_url: "https://huggingface.co/bartowski/Qwen2.5-1.5B-Instruct-GGUF/resolve/9eadc66189c7641e1ddd226b8267a9119b2ce2d4/Qwen2.5-1.5B-Instruct-Q4_K_M.gguf",
        sha256: "1adf0b11065d8ad2e8123ea110d1ec956dab4ab038eab665614adba04b6c3370",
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
        download_url: "https://huggingface.co/Qwen/Qwen3-4B-GGUF/resolve/bc640142c66e1fdd12af0bd68f40445458f3869b/Qwen3-4B-Q4_K_M.gguf",
        sha256: "7485fe6f11af29433bc51cab58009521f205840f5b4ae3a32fa7f92e8534fdf5",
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
        download_url: "https://huggingface.co/bartowski/Qwen2.5-7B-Instruct-GGUF/resolve/8911e8a47f92bac19d6f5c64a2e2095bd2f7d031/Qwen2.5-7B-Instruct-Q4_K_M.gguf",
        sha256: "65b8fcd92af6b4fefa935c625d1ac27ea29dcb6ee14589c55a8f115ceaaa1423",
        license: "Apache-2.0",
        disable_thinking: false,
        note: "Higher-capacity 7B model for complex rewrites and long meeting transcripts.",
    },
    LocalLlmCatalogEntry {
        id: "qwen3.5-2b",
        name: "Qwen 3.5 2B (Q4_K_M)",
        filename: "Qwen_Qwen3.5-2B-Q4_K_M.gguf",
        tier: "Fast · ~1.9 GB VRAM",
        disk_mb: 1396,
        est_vram_mb: 1900,
        download_url: "https://huggingface.co/bartowski/Qwen_Qwen3.5-2B-GGUF/resolve/7d26695454df6de5fbcce2e58681e62dae06ce43/Qwen_Qwen3.5-2B-Q4_K_M.gguf",
        sha256: "57a1085840f497d764a7fc5d346922dbde961efb54cc792ea81d694fd846a1d8",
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
        download_url: "https://huggingface.co/ibm-granite/granite-4.0-h-micro-GGUF/resolve/4a3531463f3d8d2294ee6f629e2f691f15f8f5c3/granite-4.0-h-micro-Q4_K_M.gguf",
        sha256: "bcc78b9b25450101d1ad90d4b9a264e1bac892f534dfb76066f4eec792fdf023",
        license: "Apache-2.0",
        disable_thinking: false,
        note: "3B hybrid Mamba-2 + Transformer model for fast cleanup, Prompt Lab, and rewrites on 8 GB GPUs.",
    },
];

pub(crate) fn find_catalog_entry(model_id: &str) -> Option<&'static LocalLlmCatalogEntry> {
    LOCAL_LLM_CATALOG.iter().find(|entry| entry.id == model_id)
}

/// Resolves the active Built-in Local AI catalog entry consistently with `engine::uses_builtin_local_ai`.
pub(crate) fn active_builtin_model_entry(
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

/// Strictly resolves ONLY the selected Built-in Local AI catalog entry when it is installed,
/// never silently switching to another installed catalog model.
pub(crate) fn selected_builtin_model_entry(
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
}

/// `%LOCALAPPDATA%\Draftr\runtimes\llama-cpp`
pub(crate) fn runtime_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        crate::storage::data_dir().join("runtimes").join("llama-cpp")
    }
    #[cfg(not(target_os = "macos"))]
    {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        base.join("Draftr").join("runtimes").join("llama-cpp")
    }
}

/// `%APPDATA%\Draftr\models\llm`
pub(crate) fn models_dir() -> PathBuf {
    crate::storage::data_dir().join("models").join("llm")
}

pub(crate) fn find_exe_in(dir: &Path, exe_name: &str) -> Option<PathBuf> {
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

pub(crate) fn find_llama_server_in(dir: &Path) -> Option<PathBuf> {
    let exe_name = if cfg!(windows) { "llama-server.exe" } else { "llama-server" };
    find_exe_in(dir, exe_name)
}

pub(crate) fn runtime_exe_path() -> Option<PathBuf> {
    if let Some(managed) = find_llama_server_in(&runtime_dir()) {
        return Some(managed);
    }
    #[cfg(not(windows))]
    {
        crate::storage::find_system_exe("llama-server")
    }
    #[cfg(windows)]
    {
        None
    }
}

pub(crate) fn runtime_installed() -> bool {
    runtime_exe_path().is_some()
}

pub(crate) fn model_path(model_id: &str) -> Option<PathBuf> {
    let entry = find_catalog_entry(model_id)?;
    Some(models_dir().join(entry.filename))
}

pub(crate) fn is_valid_gguf_file(path: &Path) -> bool {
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

fn model_file_installed(model_id: &str) -> bool {
    model_path(model_id).is_some_and(|p| is_valid_gguf_file(&p))
}

/// Returns `true` when both the managed `llama-server.exe` runtime and the selected Apache-2.0 GGUF
/// model file are installed and ready to run.
pub(crate) fn is_installed(model_id: &str) -> bool {
    runtime_installed() && model_file_installed(model_id)
}

/// Generates a 32-byte (64 lowercase hex characters) cryptographically random API key via `ring`.
pub(crate) fn generate_api_key() -> Result<String, String> {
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

pub(crate) fn allocate_loopback_port() -> Result<u16, String> {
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

// b12900 matches the text being dictated against the prompt and verifies
// proposed tokens with the same model. Older runtimes can reject these flags.
// Check the launcher, argument parser and server once per startup.
fn supports_prompt_lookup(exe: &Path) -> bool {
    let matches = |path: &Path, digest: &str| {
        crate::update_manifest::sha256_size_and_pe_check(path).is_ok_and(|(hash, _)| hash == digest)
    };
    matches(exe, "596d562e41cd7c407433a40ac1c3c1913110e63c80c627f99f62c86af395bfc6")
        && matches(&exe.with_file_name("llama-common.dll"),
            "09eb51ac1ac81cab7b73391292180469806c3e538c467daafeca9662b0a43404")
        && matches(&exe.with_file_name("llama-server-impl.dll"),
            "ce4cc5f87a58d23e029d7c87a1043a325acf7fd918b4c3cedfe9340878bffb36")
}

fn model_supports_prompt_lookup(model_path: &Path) -> bool {
    ["qwen2.5-1.5b", "qwen3-4b"].into_iter().any(|id| {
        find_catalog_entry(id).is_some_and(|model| {
            model_path.file_name() == Some(std::ffi::OsStr::new(model.filename))
        })
    })
}

fn build_llama_server_args(
    model_path: &Path,
    port: u16,
    api_key: &str,
    cpu_fallback: bool,
    lookup_supported: bool,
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
    #[cfg(target_os = "macos")]
    if cpu_fallback {
        if let Some(perf) = crate::storage::apple_perf_core_count() {
            let t = perf.to_string();
            args.extend(["--threads".into(), t.clone(), "--threads-batch".into(), t]);
        }
    }
    if lookup_supported && !cpu_fallback && model_supports_prompt_lookup(model_path) {
        args.extend([
            "--spec-type", "ngram-simple",
            "--spec-ngram-simple-size-n", "4",
            "--spec-ngram-simple-size-m", "12",
        ].map(String::from));
    }
    args
}

/// Pure watchdog decision function: determines whether an active `llama-server.exe` child should
/// be terminated to drop VRAM usage back to 0 MB.
pub(crate) fn should_unload_idle(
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
pub(crate) fn is_fullscreen_3d_app_active() -> bool {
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
pub(crate) fn is_fullscreen_3d_app_active() -> bool {
    false
}

#[cfg(windows)]
pub(crate) struct JobGuard(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
unsafe impl Send for JobGuard {}

#[cfg(windows)]
impl JobGuard {
    pub(crate) fn create() -> Option<Self> {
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

    pub(crate) fn assign(&self, child: &Child) -> bool {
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
pub(crate) struct InFlightGuard {
    in_flight: Arc<AtomicUsize>,
    last_activity: Arc<Mutex<Instant>>,
}

impl InFlightGuard {
    pub(crate) fn acquire(in_flight: Arc<AtomicUsize>, last_activity: Arc<Mutex<Instant>>) -> Self {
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
pub(crate) struct LocalLlmEndpoint {
    pub(crate) base_url: String,
    pub(crate) api_key: String,
    pub(crate) model_id: String,
    pub(crate) disable_thinking: bool,
    pub(crate) cpu_fallback: bool,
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
pub(crate) struct LocalLlmStatus {
    pub(crate) runtime_installed: bool,
    pub(crate) running: bool,
    pub(crate) model_id: Option<String>,
    pub(crate) cpu_fallback: bool,
    pub(crate) in_flight: usize,
    pub(crate) idle_unload_secs: u64,
    pub(crate) last_error: Option<String>,
}

const VRAM_LEASE_ACTIVE_PREFIX: &str =
    "Built-in local AI is already active in another Draftr process";

#[cfg(windows)]
fn try_acquire_vram_lease_at(path: &Path) -> Result<std::fs::File, String> {
    use std::os::windows::fs::OpenOptionsExt;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .share_mode(0)
        .open(path)
        .map_err(|e| {
            if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION) {
                format!("{VRAM_LEASE_ACTIVE_PREFIX} (skipping duplicate GPU load).")
            } else {
                format!("could not open VRAM lease file ({}): {e}", path.display())
            }
        })
}

#[cfg(unix)]
fn try_acquire_vram_lease_at(path: &Path) -> Result<std::fs::File, String> {
    use std::os::fd::AsRawFd;
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(|e| format!("could not open VRAM lease file ({}): {e}", path.display()))?;
    let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if rc == 0 {
        return Ok(file);
    }
    let err = std::io::Error::last_os_error();
    let raw = err.raw_os_error();
    if raw == Some(libc::EWOULDBLOCK) || raw == Some(libc::EAGAIN) {
        Err(format!("{VRAM_LEASE_ACTIVE_PREFIX} (skipping duplicate GPU load)."))
    } else {
        Err(format!("could not lock VRAM lease file ({}): {err}", path.display()))
    }
}

#[cfg(not(any(windows, unix)))]
fn try_acquire_vram_lease_at(path: &Path) -> Result<std::fs::File, String> {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .open(path)
        .map_err(|e| format!("could not open VRAM lease file: {e}"))
}

struct RunningChild {
    child: Child,
    #[cfg(windows)]
    _job: Option<JobGuard>,
    _vram_lease: Option<std::fs::File>,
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
        #[cfg(target_os = "macos")]
        let pid = self.child.id();
        let _ = self.child.kill();
        let _ = self.child.wait();
        #[cfg(target_os = "macos")]
        crate::winput::unregister_child_pid(pid);
        // Dropping `_job` closes the Win32 Job handle (JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE).
    }
}

/// A child being ended on another thread. It holds the VRAM lease until its process has exited,
/// so the next start waits for `closing` to reach zero.
struct ClosingChild {
    proc: Option<RunningChild>,
    closing: Arc<AtomicUsize>,
}

impl ClosingChild {
    /// Call with the supervisor state still locked, so no start can miss the count.
    fn new(proc: RunningChild, closing: &Arc<AtomicUsize>) -> Self {
        closing.fetch_add(1, Ordering::AcqRel);
        Self { proc: Some(proc), closing: Arc::clone(closing) }
    }
}

impl Drop for ClosingChild {
    fn drop(&mut self) {
        if let Some(proc) = self.proc.take() {
            proc.terminate();
        }
        self.closing.fetch_sub(1, Ordering::AcqRel);
    }
}

struct SupervisorState {
    running: Option<RunningChild>,
    kv_warmed_base_url: Option<String>,
    idle_unload_secs: u64,
    last_error: Option<String>,
    active_cancel: Option<Arc<AtomicBool>>,
    cached_runtime_installed: Option<(bool, Instant)>,
}

pub(crate) struct LocalLlmSupervisor {
    /// Serializes process spawn/unload transitions without blocking `status()` or `request_unload()`.
    lifecycle_lock: Mutex<()>,
    state: Arc<Mutex<SupervisorState>>,
    in_flight: Arc<AtomicUsize>,
    closing: Arc<AtomicUsize>,
    last_activity: Arc<Mutex<Instant>>,
    startup_gen: AtomicU64,
    watchdog_started: AtomicBool,
    watchdog_handle: Mutex<Option<JoinHandle<()>>>,
    reapers: Mutex<Vec<JoinHandle<()>>>,
    stop_signal: Arc<(Mutex<bool>, Condvar)>,
}

impl LocalLlmSupervisor {
    fn new() -> Self {
        Self {
            lifecycle_lock: Mutex::new(()),
            state: Arc::new(Mutex::new(SupervisorState {
                running: None,
                kv_warmed_base_url: None,
                idle_unload_secs: DEFAULT_IDLE_UNLOAD_SECS,
                last_error: None,
                active_cancel: None,
                cached_runtime_installed: None,
            })),
            in_flight: Arc::new(AtomicUsize::new(0)),
            closing: Arc::new(AtomicUsize::new(0)),
            last_activity: Arc::new(Mutex::new(Instant::now())),
            startup_gen: AtomicU64::new(0),
            watchdog_started: AtomicBool::new(false),
            watchdog_handle: Mutex::new(None),
            reapers: Mutex::new(Vec::new()),
            stop_signal: Arc::new((Mutex::new(false), Condvar::new())),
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

    /// Immediately updates the active idle watchdog threshold (`0` normalizes to `DEFAULT_IDLE_UNLOAD_SECS`).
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

    /// Invalidates the 5-second `runtime_installed` cache used by `status()`.
    pub(crate) fn invalidate_runtime_cache(&self) {
        lock_unpoisoned(&self.state).cached_runtime_installed = None;
    }

    /// Acquires an RAII in-flight guard manually (primarily for tests or multi-step sessions).
    fn acquire_in_flight(&self) -> InFlightGuard {
        InFlightGuard::acquire(Arc::clone(&self.in_flight), Arc::clone(&self.last_activity))
    }

    #[cfg(test)]
    fn in_flight_count(&self) -> usize {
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
        {
            let (lock, _) = &*self.stop_signal;
            *lock_unpoisoned(lock) = false;
        }
        let state = Arc::clone(&self.state);
        let in_flight = Arc::clone(&self.in_flight);
        let closing = Arc::clone(&self.closing);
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
                        let taken = if let Some(ref mut proc) = st.running {
                            if !proc.is_alive() {
                                st.kv_warmed_base_url = None;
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
                                    st.kv_warmed_base_url = None;
                                    st.running.take()
                                } else {
                                    None
                                }
                            }
                        } else {
                            None
                        };
                        taken.map(|proc| ClosingChild::new(proc, &closing))
                    };
                    drop(child_to_kill);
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

    /// Ensures the managed `llama-server.exe` child process is running and healthy for `model_id`,
    /// returning an authenticated loopback endpoint holding an RAII `InFlightGuard`.
    pub(crate) fn ensure_ready(
        &self,
        model_id: &str,
        idle_unload_secs: u64,
    ) -> Result<LocalLlmEndpoint, String> {
        self.ensure_ready_cancelable(model_id, idle_unload_secs, None)
    }

    pub(crate) fn ensure_ready_cancelable(
        &self,
        model_id: &str,
        idle_unload_secs: u64,
        external_cancel: Option<&AtomicBool>,
    ) -> Result<LocalLlmEndpoint, String> {
        if external_cancel.is_some_and(|c| c.load(Ordering::Acquire)) {
            return Err(STARTUP_CANCELED_ERR.into());
        }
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
        {
            lock_unpoisoned(&self.state).cached_runtime_installed = Some((true, Instant::now()));
        }
        self.ensure_ready_with_spawner_ext(
            entry,
            idle_unload_secs,
            external_cancel,
            |cpu_fallback, cancel| {
                spawn_and_wait_ready(&exe, &gguf, entry, cpu_fallback, cancel, external_cancel)
            },
        )
    }

    #[cfg(test)]
    fn ensure_ready_with_spawner(
        &self,
        entry: &'static LocalLlmCatalogEntry,
        idle_unload_secs: u64,
        spawn_attempt: impl FnMut(bool, &AtomicBool) -> Result<RunningChild, String>,
    ) -> Result<LocalLlmEndpoint, String> {
        self.ensure_ready_with_spawner_ext(entry, idle_unload_secs, None, spawn_attempt)
    }

    fn ensure_ready_with_spawner_ext(
        &self,
        entry: &'static LocalLlmCatalogEntry,
        idle_unload_secs: u64,
        external_cancel: Option<&AtomicBool>,
        mut spawn_attempt: impl FnMut(bool, &AtomicBool) -> Result<RunningChild, String>,
    ) -> Result<LocalLlmEndpoint, String> {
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
                st.kv_warmed_base_url = None;
            } else {
                stale_child = None;
            }
            my_gen = self.startup_gen.load(Ordering::Acquire);
            st.active_cancel = Some(Arc::clone(&cancel_token));
        }

        let is_canceled = || {
            cancel_token.load(Ordering::Acquire)
                || self.startup_gen.load(Ordering::Acquire) != my_gen
                || external_cancel.is_some_and(|c| c.load(Ordering::Acquire))
        };

        if let Some(old) = stale_child {
            // Stop admitting new requests (already taken from st.running) and wait boundedly
            // for any in-flight stream to finish before terminating the previous child.
            let drained = wait_for_inflight_drain(
                &self.in_flight,
                MODEL_SWITCH_DRAIN_TIMEOUT,
                &is_canceled,
            );
            old.terminate();
            if !drained && is_canceled() {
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
        }

        // An unload or the idle timer may still be ending the previous child on its own thread.
        // A timeout here falls through to the lease check, which reports the conflict.
        let _ = wait_for_inflight_drain(&self.closing, MODEL_SWITCH_DRAIN_TIMEOUT, &is_canceled);

        // Attempt 1: Vulkan GPU offload (`--n-gpu-layers 99 --flash-attn on`).
        let spawned = match spawn_attempt(false, &cancel_token) {
            Ok(child) => Ok(child),
            Err(vulkan_err) => {
                if is_canceled() {
                    Err(STARTUP_CANCELED_ERR.to_owned())
                } else if vulkan_err.starts_with(VRAM_LEASE_ACTIVE_PREFIX) {
                    // Another Draftr process already holds the cross-process VRAM lease;
                    // do not retry on CPU or emit a duplicated Vulkan+CPU failure message.
                    Err(vulkan_err)
                } else {
                    // Attempt 2: Automatic `--n-gpu-layers 0` CPU fallback if Vulkan startup fails.
                    spawn_attempt(true, &cancel_token).map_err(|cpu_err| {
                        if is_canceled() {
                            STARTUP_CANCELED_ERR.to_owned()
                        } else {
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
                let endpoint = LocalLlmEndpoint {
                    base_url: format!("http://127.0.0.1:{}", running.port),
                    api_key: running.api_key.clone(),
                    model_id: running.model_id.clone(),
                    disable_thinking: running.disable_thinking,
                    cpu_fallback: running.cpu_fallback,
                    _in_flight: Some(guard),
                };
                st.last_error = None;
                st.kv_warmed_base_url = None;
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

    /// Non-blocking unload for UI and controller paths: cancels any in-flight startup generation
    /// and reaps any running `llama-server.exe` child on a tracked background reaper thread
    /// without acquiring `lifecycle_lock`.
    pub(crate) fn request_unload(&self) -> bool {
        self.startup_gen.fetch_add(1, Ordering::AcqRel);
        let (child, canceled_startup) = {
            let mut st = lock_unpoisoned(&self.state);
            let canceled = if let Some(cancel) = st.active_cancel.take() {
                cancel.store(true, Ordering::Release);
                true
            } else {
                false
            };
            st.kv_warmed_base_url = None;
            let child = st.running.take().map(|proc| ClosingChild::new(proc, &self.closing));
            (child, canceled)
        };
        let had_child = child.is_some();
        if let Some(closing_child) = child {
            // If the thread cannot start, dropping the closure ends the child here instead.
            if let Ok(handle) = std::thread::Builder::new()
                .name("local-llm-unload".into())
                .spawn(move || drop(closing_child))
            {
                self.track_reaper(handle);
            }
        }
        had_child || canceled_startup
    }

    /// Immediately terminates the managed `llama-server.exe` child process, joins any tracked
    /// async unload reaper threads, and frees 100% of VRAM / file locks.
    pub(crate) fn unload_now(&self) {
        self.startup_gen.fetch_add(1, Ordering::AcqRel);
        {
            let mut st = lock_unpoisoned(&self.state);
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
            st.kv_warmed_base_url = None;
            st.running.take()
        };
        if let Some(proc) = child {
            proc.terminate();
        }
        self.join_reapers();
    }

    /// Cancels any startup, stops the watchdog thread, terminates any owned `llama-server.exe`
    /// child, and joins all tracked reaper threads before process exit.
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
            st.kv_warmed_base_url = None;
            st.running.take()
        };
        if let Some(proc) = child {
            proc.terminate();
        }
        self.join_reapers();
        {
            // Re-assert stop signal after acquiring lifecycle_lock in case ensure_watchdog_running()
            // reset it to false while holding lifecycle_lock before shutdown_blocking() acquired it.
            let (lock, cv) = &*self.stop_signal;
            *lock_unpoisoned(lock) = true;
            cv.notify_all();
        }
        if let Some(handle) = lock_unpoisoned(&self.watchdog_handle).take() {
            let _ = handle.join();
        }
        self.watchdog_started.store(false, Ordering::Release);
    }

    /// Claims the one-time system-prompt KV-cache pre-warm for the currently running GPU child at
    /// `base_url` only when the caller is the sole active request (`in_flight == 1`).
    pub(crate) fn try_claim_kv_warm(&self, base_url: &str) -> bool {
        if self.in_flight.load(Ordering::Acquire) != 1 {
            return false;
        }
        let mut st = lock_unpoisoned(&self.state);
        if self.in_flight.load(Ordering::Acquire) != 1 {
            return false;
        }
        let matches_gpu_running = st.running.as_ref().is_some_and(|r| {
            !r.cpu_fallback && format!("http://127.0.0.1:{}", r.port) == base_url
        });
        if !matches_gpu_running || st.kv_warmed_base_url.as_deref() == Some(base_url) {
            return false;
        }
        st.kv_warmed_base_url = Some(base_url.to_owned());
        true
    }

    /// Non-blocking snapshot of the local LLM supervisor state for UI and diagnostics.
    pub(crate) fn status(&self) -> LocalLlmStatus {
        let mut st = lock_unpoisoned(&self.state);
        if let Some(ref mut proc) = st.running {
            if !proc.is_alive() {
                st.kv_warmed_base_url = None;
                if let Some(dead) = st.running.take() {
                    dead.terminate();
                }
            }
        }
        let runtime_installed = match st.cached_runtime_installed {
            Some((val, ts)) if ts.elapsed() < RUNTIME_CACHE_TTL => val,
            _ => {
                let val = runtime_installed();
                st.cached_runtime_installed = Some((val, Instant::now()));
                val
            }
        };
        LocalLlmStatus {
            runtime_installed,
            running: st.running.is_some(),
            model_id: st.running.as_ref().map(|r| r.model_id.clone()),
            cpu_fallback: st.running.as_ref().is_some_and(|r| r.cpu_fallback),
            in_flight: self.in_flight.load(Ordering::Acquire),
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
        self.shutdown_blocking();
    }
}

/// Process-wide singleton supervisor for the managed `llama-server.exe` child process.
pub(crate) fn supervisor() -> &'static LocalLlmSupervisor {
    static SUPERVISOR: OnceLock<LocalLlmSupervisor> = OnceLock::new();
    SUPERVISOR.get_or_init(LocalLlmSupervisor::new)
}

fn wait_for_inflight_drain(
    in_flight: &AtomicUsize,
    timeout: Duration,
    is_canceled: &impl Fn() -> bool,
) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if in_flight.load(Ordering::Acquire) == 0 {
            return true;
        }
        if is_canceled() || Instant::now() >= deadline {
            return false;
        }
        let rem = deadline.saturating_duration_since(Instant::now());
        std::thread::sleep(MODEL_SWITCH_DRAIN_POLL.min(rem));
    }
}

pub(crate) fn sleep_cancellable(total: Duration, cancel: &AtomicBool) -> bool {
    sleep_cancellable_either(total, cancel, None)
}

fn sleep_cancellable_either(
    total: Duration,
    cancel: &AtomicBool,
    external_cancel: Option<&AtomicBool>,
) -> bool {
    let deadline = Instant::now() + total;
    loop {
        if cancel.load(Ordering::Acquire)
            || external_cancel.is_some_and(|c| c.load(Ordering::Acquire))
        {
            return false;
        }
        let Some(rem) = deadline.checked_duration_since(Instant::now()) else {
            return true;
        };
        if rem.is_zero() {
            return true;
        }
        std::thread::sleep(rem.min(Duration::from_millis(25)));
    }
}

pub(crate) fn spawn_stderr_ring(
    stderr: std::process::ChildStderr,
) -> (Arc<Mutex<VecDeque<u8>>>, Option<JoinHandle<()>>) {
    let buf = Arc::new(Mutex::new(VecDeque::with_capacity(1024)));
    let sink = Arc::clone(&buf);
    let handle = std::thread::Builder::new()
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
        })
        .ok();
    (buf, handle)
}

pub(crate) fn read_stderr_tail(ring: &Arc<Mutex<VecDeque<u8>>>, api_key: &str) -> String {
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
    cancel: &AtomicBool,
    external_cancel: Option<&AtomicBool>,
) -> Result<RunningChild, String> {
    if cancel.load(Ordering::Acquire)
        || external_cancel.is_some_and(|c| c.load(Ordering::Acquire))
    {
        return Err(STARTUP_CANCELED_ERR.into());
    }
    let lease_path = models_dir()
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("builtin-llm.lock");
    let vram_lease = try_acquire_vram_lease_at(&lease_path)?;
    let port = allocate_loopback_port()?;
    let api_key = generate_api_key()?;
    let args = build_llama_server_args(
        gguf, port, &api_key, cpu_fallback,
        !cpu_fallback && matches!(entry.id, "qwen2.5-1.5b" | "qwen3-4b") && supports_prompt_lookup(exe),
    );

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

    let mut running = wait_for_child_ready_ext(
        child,
        #[cfg(windows)]
        job,
        port,
        api_key,
        entry.id,
        entry.disable_thinking,
        cpu_fallback,
        STARTUP_READY_TIMEOUT,
        cancel,
        external_cancel,
    )?;
    running._vram_lease = Some(vram_lease);
    Ok(running)
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn wait_for_child_ready(
    child: Child,
    #[cfg(windows)] job: Option<JobGuard>,
    port: u16,
    api_key: String,
    model_id: &str,
    disable_thinking: bool,
    cpu_fallback: bool,
    ready_timeout: Duration,
    cancel: &AtomicBool,
) -> Result<RunningChild, String> {
    wait_for_child_ready_ext(
        child,
        #[cfg(windows)]
        job,
        port,
        api_key,
        model_id,
        disable_thinking,
        cpu_fallback,
        ready_timeout,
        cancel,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn wait_for_child_ready_ext(
    mut child: Child,
    #[cfg(windows)] job: Option<JobGuard>,
    port: u16,
    api_key: String,
    model_id: &str,
    disable_thinking: bool,
    cpu_fallback: bool,
    ready_timeout: Duration,
    cancel: &AtomicBool,
    external_cancel: Option<&AtomicBool>,
) -> Result<RunningChild, String> {
    let is_canceled = || {
        cancel.load(Ordering::Acquire)
            || external_cancel.is_some_and(|c| c.load(Ordering::Acquire))
    };
    let mut stderr_capture = child.stderr.take().map(spawn_stderr_ring);
    let kill_child = |child: &mut Child| {
        let _ = child.kill();
        let _ = child.wait();
    };

    if is_canceled() {
        kill_child(&mut child);
        #[cfg(windows)]
        drop(job);
        return Err(STARTUP_CANCELED_ERR.into());
    }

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
    if !sleep_cancellable_either(STARTUP_SETTLE_DELAY, cancel, external_cancel) {
        kill_child(&mut child);
        #[cfg(windows)]
        drop(job);
        return Err(STARTUP_CANCELED_ERR.into());
    }

    while Instant::now() < deadline {
        if is_canceled() {
            kill_child(&mut child);
            #[cfg(windows)]
            drop(job);
            return Err(STARTUP_CANCELED_ERR.into());
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                if let Some((_, ref mut handle_opt)) = stderr_capture {
                    if let Some(handle) = handle_opt.take() {
                        let _ = handle.join();
                    }
                }
                let tail = stderr_capture
                    .as_ref()
                    .map(|(ring, _)| read_stderr_tail(ring, &api_key))
                    .filter(|s| !s.is_empty());
                return Err(match tail {
                    Some(msg) => format!("exited with {status}: {msg}"),
                    None => format!("exited with {status}"),
                });
            }
            Ok(None) => {}
            Err(e) => {
                kill_child(&mut child);
                #[cfg(windows)]
                drop(job);
                return Err(format!("could not monitor llama-server: {e}"));
            }
        }

        match agent
            .get(&health_url)
            .set("Authorization", &format!("Bearer {api_key}"))
            .call()
        {
            Ok(resp) if resp.status() == 200 => {
                if is_canceled() {
                    kill_child(&mut child);
                    #[cfg(windows)]
                    drop(job);
                    return Err(STARTUP_CANCELED_ERR.into());
                }
                return Ok(RunningChild {
                    child,
                    #[cfg(windows)]
                    _job: job,
                    _vram_lease: None,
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
        if !sleep_cancellable_either(STARTUP_POLL_INTERVAL, cancel, external_cancel) {
            kill_child(&mut child);
            #[cfg(windows)]
            drop(job);
            return Err(STARTUP_CANCELED_ERR.into());
        }
    }

    kill_child(&mut child);
    #[cfg(windows)]
    drop(job);
    Err("timed out waiting for llama-server /health readiness".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_strictly_apache2_and_excludes_qwen25_3b() {
        assert_eq!(LOCAL_LLM_CATALOG.len(), 5);
        let ids: Vec<&str> = LOCAL_LLM_CATALOG.iter().map(|e| e.id).collect();
        assert_eq!(
            ids,
            vec![
                "qwen2.5-1.5b",
                "qwen3-4b",
                "qwen2.5-7b",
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
                !entry.id.eq_ignore_ascii_case("qwen2.5-3b")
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
    fn prompt_lookup_uses_only_the_tested_local_runtime() {
        let model = Path::new("Qwen2.5-1.5B-Instruct-Q4_K_M.gguf");
        let args = build_llama_server_args(model, 51234, "test", false, true);
        assert!(args.windows(2).any(|p| p == ["--spec-type", "ngram-simple"]));
        assert!(args.windows(2).any(|p| p == ["--spec-ngram-simple-size-n", "4"]));
        assert!(args.windows(2).any(|p| p == ["--spec-ngram-simple-size-m", "12"]));
        assert!(!supports_prompt_lookup(Path::new("missing-server.exe")));
        for (path, fallback, supported) in [
            (model, false, false), (model, true, true), (Path::new("other.gguf"), false, true),
        ] {
            let ordinary = build_llama_server_args(path, 51234, "test", fallback, supported);
            assert!(ordinary.iter().all(|flag| !flag.starts_with("--spec")));
        }
    }

    #[cfg(windows)]
    #[test]
    fn all_catalog_models_enable_prompt_lookup_on_vulkan_and_claim_kv_warm_once_per_spawn() {
        for id in ["qwen2.5-1.5b", "qwen3-4b"] {
            let entry = find_catalog_entry(id).unwrap();
            let model = Path::new(entry.filename);
            let gpu_args = build_llama_server_args(model, 51234, "test", false, true);
            assert!(
                gpu_args.windows(2).any(|p| p == ["--spec-type", "ngram-simple"]),
                "expected --spec-type ngram-simple for {}",
                entry.id
            );
            assert!(gpu_args.windows(2).any(|p| p == ["--spec-ngram-simple-size-n", "4"]));
            assert!(gpu_args.windows(2).any(|p| p == ["--spec-ngram-simple-size-m", "12"]));

            let cpu_args = build_llama_server_args(model, 51234, "test", true, true);
            assert!(cpu_args.iter().all(|flag| !flag.starts_with("--spec")));
        }
        let untested_7b = find_catalog_entry("qwen2.5-7b").unwrap();
        let args_7b = build_llama_server_args(Path::new(untested_7b.filename), 51234, "test", false, true);
        assert!(args_7b.iter().all(|flag| !flag.starts_with("--spec")));
        let other = build_llama_server_args(Path::new("other.gguf"), 51234, "test", false, true);
        assert!(other.iter().all(|flag| !flag.starts_with("--spec")));

        let sup = LocalLlmSupervisor::new();
        let (child1, job1) = spawn_dummy_sleeping_child();
        {
            let mut st = lock_unpoisoned(&sup.state);
            st.running = Some(RunningChild {
                child: child1,
                _job: job1,
                _vram_lease: None,
                model_id: "qwen3-4b".into(),
                port: 50011,
                api_key: "k1".into(),
                disable_thinking: true,
                cpu_fallback: false,
            });
        }
        // Without an active InFlightGuard (in_flight == 0) or with contention (in_flight == 2), skip KV warm.
        assert!(!sup.try_claim_kv_warm("http://127.0.0.1:50011"));
        let guard1 = sup.acquire_in_flight();
        {
            let _guard2 = sup.acquire_in_flight();
            assert!(!sup.try_claim_kv_warm("http://127.0.0.1:50011"));
        }
        assert!(sup.try_claim_kv_warm("http://127.0.0.1:50011"));
        assert!(!sup.try_claim_kv_warm("http://127.0.0.1:50011"));
        assert!(!sup.try_claim_kv_warm("http://127.0.0.1:59999"));
        drop(guard1);

        // CPU fallback child must never claim GPU KV pre-warm.
        sup.unload_now();
        let (child_cpu, job_cpu) = spawn_dummy_sleeping_child();
        {
            let mut st = lock_unpoisoned(&sup.state);
            st.running = Some(RunningChild {
                child: child_cpu,
                _job: job_cpu,
                _vram_lease: None,
                model_id: "qwen3-4b".into(),
                port: 50013,
                api_key: "k_cpu".into(),
                disable_thinking: true,
                cpu_fallback: true,
            });
        }
        let guard_cpu = sup.acquire_in_flight();
        assert!(!sup.try_claim_kv_warm("http://127.0.0.1:50013"));
        drop(guard_cpu);

        // Fresh GPU child after unload gets one new KV warm claim.
        sup.unload_now();
        let (child2, job2) = spawn_dummy_sleeping_child();
        {
            let mut st = lock_unpoisoned(&sup.state);
            st.running = Some(RunningChild {
                child: child2,
                _job: job2,
                _vram_lease: None,
                model_id: "qwen3-4b".into(),
                port: 50012,
                api_key: "k2".into(),
                disable_thinking: true,
                cpu_fallback: false,
            });
        }
        let guard2 = sup.acquire_in_flight();
        assert!(sup.try_claim_kv_warm("http://127.0.0.1:50012"));
        assert!(!sup.try_claim_kv_warm("http://127.0.0.1:50012"));
        drop(guard2);
        sup.shutdown_blocking();
    }

    #[test]
    fn server_args_cover_vulkan_and_cpu_fallback_modes() {
        let model = Path::new(r"C:\Models\Qwen3-4B-Q4_K_M.gguf");
        let gpu_args = build_llama_server_args(model, 51234, "deadbeef", false, true);
        assert!(gpu_args.windows(2).any(|w| w == ["--host", "127.0.0.1"]));
        assert!(gpu_args.windows(2).any(|w| w == ["--port", "51234"]));
        assert!(gpu_args.windows(2).any(|w| w == ["--api-key", "deadbeef"]));
        assert!(gpu_args.windows(2).any(|w| w == ["--ctx-size", "8192"]));
        assert!(gpu_args.windows(2).any(|w| w == ["--n-gpu-layers", "99"]));
        assert!(!gpu_args.iter().any(|a| a == "--ngl"));
        assert!(gpu_args.windows(2).any(|w| w == ["--flash-attn", "on"]));
        assert!(gpu_args.windows(2).any(|w| w == ["--parallel", "1"]));
        assert!(gpu_args.iter().any(|a| a == "--no-webui"));

        let cpu_args = build_llama_server_args(model, 51235, "deadbeef", true, true);
        assert!(cpu_args.windows(2).any(|w| w == ["--n-gpu-layers", "0"]));
        assert!(!cpu_args.iter().any(|a| a == "--ngl"));
        assert!(cpu_args.windows(2).any(|w| w == ["--flash-attn", "off"]));
        assert!(!cpu_args.iter().any(|a| a == "--cache-type-k"));
        if cfg!(target_os = "macos") {
            assert!(gpu_args.windows(2).any(|w| w == ["--cache-type-k", "q8_0"]));
            assert!(gpu_args.windows(2).any(|w| w == ["--cache-type-v", "q8_0"]));
            if crate::storage::apple_perf_core_count().is_some() {
                assert!(cpu_args.windows(2).any(|w| w[0] == "--threads"));
                assert!(cpu_args.windows(2).any(|w| w[0] == "--threads-batch"));
            }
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
        let mut child = cmd.spawn().expect("spawn cmd");
        // How long Windows needs to run `cmd` says nothing about the wait that is measured here.
        for _ in 0..1000 {
            if child.try_wait().unwrap().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }

        let started = Instant::now();
        let cancel = AtomicBool::new(false);
        let Err(err) = wait_for_child_ready(
            child,
            None,
            port,
            "testkey".into(),
            "qwen2.5-1.5b",
            false,
            false,
            Duration::from_secs(5),
            &cancel,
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

    /// Wait until a start on another thread has taken over from the previous model.
    #[cfg(windows)]
    fn wait_for_startup(sup: &LocalLlmSupervisor) {
        for _ in 0..1000 {
            if lock_unpoisoned(&sup.state).active_cancel.is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the start did not begin");
    }

    #[cfg(windows)]
    fn spawn_dummy_sleeping_child() -> (Child, Option<JobGuard>) {
        crate::test_child::spawn_sleeping_child()
    }

    #[cfg(windows)]
    #[test]
    fn request_unload_does_not_block_on_lifecycle_lock_and_joins_reaper_on_shutdown() {
        let sup = Arc::new(LocalLlmSupervisor::new());
        let (child, job) = spawn_dummy_sleeping_child();
        {
            let mut st = lock_unpoisoned(&sup.state);
            st.running = Some(RunningChild {
                child,
                _job: job,
                _vram_lease: None,
                model_id: "qwen2.5-1.5b".into(),
                port: 50001,
                api_key: "k".into(),
                disable_thinking: false,
                cpu_fallback: false,
            });
        }

        // Hold `lifecycle_lock` on a background thread, proving `request_unload()` returns immediately.
        let lock_held = Arc::new(AtomicBool::new(false));
        let release_lock = Arc::new(AtomicBool::new(false));
        let sup_bg = Arc::clone(&sup);
        let held_flag = Arc::clone(&lock_held);
        let rel_flag = Arc::clone(&release_lock);
        let holder = std::thread::spawn(move || {
            let _guard = lock_unpoisoned(&sup_bg.lifecycle_lock);
            held_flag.store(true, Ordering::Release);
            while !rel_flag.load(Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(10));
            }
        });
        while !lock_held.load(Ordering::Acquire) {
            std::thread::sleep(Duration::from_millis(5));
        }

        let t0 = Instant::now();
        let unloaded = sup.request_unload();
        let elapsed = t0.elapsed();
        assert!(unloaded);
        assert!(
            elapsed < Duration::from_millis(200),
            "request_unload blocked behind lifecycle_lock: {elapsed:?}"
        );
        assert!(!sup.status().running);

        release_lock.store(true, Ordering::Release);
        holder.join().unwrap();

        // `shutdown_blocking()` joins the tracked `local-llm-unload` reaper thread cleanly.
        sup.shutdown_blocking();
        assert!(lock_unpoisoned(&sup.reapers).is_empty());

        // Re-verify `unload_now()` joins tracked reapers cleanly too.
        let (child2, job2) = spawn_dummy_sleeping_child();
        {
            let mut st = lock_unpoisoned(&sup.state);
            st.running = Some(RunningChild {
                child: child2,
                _job: job2,
                _vram_lease: None,
                model_id: "qwen2.5-1.5b".into(),
                port: 50002,
                api_key: "k".into(),
                disable_thinking: false,
                cpu_fallback: false,
            });
        }
        assert!(sup.request_unload());
        sup.unload_now();
        assert!(lock_unpoisoned(&sup.reapers).is_empty());
    }

    /// The unloaded child keeps the VRAM lease until its process has really ended. A start right
    /// behind it used to fail as "already active in another Draftr process".
    #[cfg(windows)]
    #[test]
    fn a_start_right_after_an_unload_waits_for_the_old_child_to_release_the_vram_lease() {
        let entry = find_catalog_entry("qwen2.5-1.5b").unwrap();
        let lock_path = std::env::temp_dir()
            .join(format!("draftr-unload-restart-test-{}.lock", std::process::id()));
        let start = |sup: &LocalLlmSupervisor| {
            sup.ensure_ready_with_spawner(entry, 180, |_cpu, _cancel| {
                let lease = try_acquire_vram_lease_at(&lock_path)?;
                let (child, job) = spawn_dummy_sleeping_child();
                Ok(RunningChild {
                    child,
                    _job: job,
                    _vram_lease: Some(lease),
                    model_id: entry.id.into(),
                    port: 50021,
                    api_key: "k".into(),
                    disable_thinking: false,
                    cpu_fallback: false,
                })
            })
            .map(drop)
        };

        let sup = LocalLlmSupervisor::new();
        start(&sup).expect("first start");
        for round in 0..10 {
            assert!(sup.request_unload());
            start(&sup).unwrap_or_else(|e| panic!("restart {round} after an unload: {e}"));
        }

        // The idle timer ends the child on its own thread and must be waited for as well.
        for round in 0..10 {
            let idle_since = Instant::now().checked_sub(Duration::from_secs(5));
            *lock_unpoisoned(&sup.last_activity) = idle_since.expect("PC has been up for 5 s");
            let deadline = Instant::now() + Duration::from_secs(10);
            while sup.status().running {
                assert!(Instant::now() < deadline, "idle timer never unloaded");
                sup.set_idle_unload_secs(1); // also wakes the timer thread
                std::thread::yield_now();
            }
            start(&sup).unwrap_or_else(|e| panic!("restart {round} after idling: {e}"));
        }
        sup.shutdown_blocking();
        let _ = std::fs::remove_file(&lock_path);
    }

    #[cfg(windows)]
    #[test]
    fn wait_for_child_ready_aborts_on_cancel_and_joins_stderr_on_fast_exit() {
        use std::os::windows::process::CommandExt;

        // 1. Fast exit with stderr output: stderr thread is joined so diagnostic tail is never truncated.
        let port1 = allocate_loopback_port().expect("ephemeral port 1");
        let mut cmd1 = Command::new("cmd");
        cmd1.args(["/C", "echo fast-stderr-diagnostic 1>&2 & exit 3"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .creation_flags(0x0800_0000);
        let child1 = cmd1.spawn().expect("spawn cmd1");
        let cancel1 = AtomicBool::new(false);
        let Err(err1) = wait_for_child_ready(
            child1,
            None,
            port1,
            "secret".into(),
            "qwen2.5-1.5b",
            false,
            false,
            Duration::from_secs(5),
            &cancel1,
        ) else {
            panic!("expected fast exit failure");
        };
        assert!(
            err1.contains("fast-stderr-diagnostic"),
            "stderr tail should be captured after thread join: {err1}"
        );

        // 2. Active poll loop aborts promptly between /health polls when `cancel` flips to `true`.
        let port2 = allocate_loopback_port().expect("ephemeral port 2");
        let (child2, job2) = spawn_dummy_sleeping_child();
        let cancel2 = Arc::new(AtomicBool::new(false));
        let cancel2_bg = Arc::clone(&cancel2);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(220));
            cancel2_bg.store(true, Ordering::Release);
        });
        let started = Instant::now();
        let Err(err2) = wait_for_child_ready(
            child2,
            job2,
            port2,
            "secret".into(),
            "qwen2.5-1.5b",
            false,
            false,
            Duration::from_secs(10),
            &cancel2,
        ) else {
            panic!("expected cancellation error");
        };
        assert_eq!(err2, STARTUP_CANCELED_ERR);
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "cancellation took too long: {:?}",
            started.elapsed()
        );
    }

    #[cfg(windows)]
    #[test]
    fn ensure_ready_cancels_before_cpu_fallback_discards_superseded_and_drains_inflight_on_switch() {
        let entry_a = find_catalog_entry("qwen2.5-1.5b").unwrap();
        let entry_b = find_catalog_entry("qwen3-4b").unwrap();

        // 1. Cancel during Vulkan startup skips CPU fallback completely and clears last_error.
        let sup1 = Arc::new(LocalLlmSupervisor::new());
        let sup1_bg = Arc::clone(&sup1);
        let cpu_called = Arc::new(AtomicBool::new(false));
        let cpu_called_ref = Arc::clone(&cpu_called);
        let res1 = sup1.ensure_ready_with_spawner(entry_a, 180, |cpu_fallback, _cancel| {
            if cpu_fallback {
                cpu_called_ref.store(true, Ordering::SeqCst);
                panic!("CPU fallback must never run after cancellation");
            }
            assert!(sup1_bg.request_unload());
            Err("vulkan failed".into())
        });
        assert_eq!(res1.err().as_deref(), Some(STARTUP_CANCELED_ERR));
        assert!(!cpu_called.load(Ordering::SeqCst));
        assert_eq!(sup1.status().last_error, None);
        sup1.shutdown_blocking();

        // 2. Late startup whose generation was superseded by request_unload() is terminated & discarded.
        let sup2 = Arc::new(LocalLlmSupervisor::new());
        let sup2_bg = Arc::clone(&sup2);
        let res2 = sup2.ensure_ready_with_spawner(entry_a, 180, |_cpu_fallback, _cancel| {
            let (child, job) = spawn_dummy_sleeping_child();
            // Simulate request_unload() arriving right as spawn_and_wait_ready succeeded.
            assert!(sup2_bg.request_unload());
            Ok(RunningChild {
                child,
                _job: job,
                _vram_lease: None,
                model_id: entry_a.id.into(),
                port: 50003,
                api_key: "k".into(),
                disable_thinking: false,
                cpu_fallback: false,
            })
        });
        assert_eq!(res2.err().as_deref(), Some(STARTUP_CANCELED_ERR));
        assert!(!sup2.status().running);
        sup2.shutdown_blocking();

        // 3. Model switch takes old child out of st.running and waits for in_flight == 0 before terminating it.
        let sup3 = Arc::new(LocalLlmSupervisor::new());
        let (old_child, old_job) = spawn_dummy_sleeping_child();
        {
            let mut st = lock_unpoisoned(&sup3.state);
            st.running = Some(RunningChild {
                child: old_child,
                _job: old_job,
                _vram_lease: None,
                model_id: entry_a.id.into(),
                port: 50004,
                api_key: "k".into(),
                disable_thinking: false,
                cpu_fallback: false,
            });
        }
        let guard = sup3.acquire_in_flight();
        let sup3_worker = Arc::clone(&sup3);
        let spawner_ran = Arc::new(AtomicBool::new(false));
        let spawner_ran_bg = Arc::clone(&spawner_ran);

        let handle = std::thread::spawn(move || {
            sup3_worker.ensure_ready_with_spawner(entry_b, 90, |_cpu, _cancel| {
                spawner_ran_bg.store(true, Ordering::Release);
                let (child, job) = spawn_dummy_sleeping_child();
                Ok(RunningChild {
                    child,
                    _job: job,
                    _vram_lease: None,
                    model_id: entry_b.id.into(),
                    port: 50005,
                    api_key: "k2".into(),
                    disable_thinking: true,
                    cpu_fallback: false,
                })
            })
        });

        wait_for_startup(&sup3);
        // Give it time to run on, if it does not wait for the request in flight.
        std::thread::sleep(Duration::from_millis(100));
        assert!(
            !spawner_ran.load(Ordering::Acquire),
            "must wait for in_flight == 0 before terminating old child and spawning new one"
        );
        // Old child is already removed from st.running so no new requests admit against it.
        assert!(!sup3.status().running);

        drop(guard);
        let switched_ep = handle.join().unwrap().expect("model switch succeeds");
        assert!(spawner_ran.load(Ordering::Acquire));
        assert_eq!(switched_ep.model_id, entry_b.id);
        drop(switched_ep);
        sup3.shutdown_blocking();
    }

    #[test]
    fn set_idle_unload_secs_and_runtime_cache_invalidation_update_status_immediately() {
        let sup = LocalLlmSupervisor::new();
        assert_eq!(sup.status().idle_unload_secs, DEFAULT_IDLE_UNLOAD_SECS);
        sup.set_idle_unload_secs(45);
        assert_eq!(sup.status().idle_unload_secs, 45);
        sup.set_idle_unload_secs(0);
        assert_eq!(sup.status().idle_unload_secs, DEFAULT_IDLE_UNLOAD_SECS);

        // Seed stale cached runtime_installed value, confirm status() uses cache until invalidated or TTL expires.
        let real_installed = runtime_installed();
        {
            let mut st = lock_unpoisoned(&sup.state);
            st.cached_runtime_installed = Some((!real_installed, Instant::now()));
        }
        assert_eq!(sup.status().runtime_installed, !real_installed);
        sup.invalidate_runtime_cache();
        assert_eq!(sup.status().runtime_installed, real_installed);

        // Expired cache (> RUNTIME_CACHE_TTL) also refreshes automatically on status().
        if let Some(expired_at) = Instant::now().checked_sub(RUNTIME_CACHE_TTL + Duration::from_secs(1)) {
            {
                let mut st = lock_unpoisoned(&sup.state);
                st.cached_runtime_installed = Some((!real_installed, expired_at));
            }
            assert_eq!(sup.status().runtime_installed, real_installed);
        }
        sup.shutdown_blocking();
    }

    #[cfg(windows)]
    #[test]
    fn model_switch_drain_aborts_promptly_on_request_unload() {
        let entry_a = find_catalog_entry("qwen2.5-1.5b").unwrap();
        let entry_b = find_catalog_entry("qwen3-4b").unwrap();
        let sup = Arc::new(LocalLlmSupervisor::new());
        let (old_child, old_job) = spawn_dummy_sleeping_child();
        {
            let mut st = lock_unpoisoned(&sup.state);
            st.running = Some(RunningChild {
                child: old_child,
                _job: old_job,
                _vram_lease: None,
                model_id: entry_a.id.into(),
                port: 50006,
                api_key: "k".into(),
                disable_thinking: false,
                cpu_fallback: false,
            });
        }
        let guard = sup.acquire_in_flight();
        let sup_worker = Arc::clone(&sup);
        let spawner_ran = Arc::new(AtomicBool::new(false));
        let spawner_ran_bg = Arc::clone(&spawner_ran);
        let started = Instant::now();
        let handle = std::thread::spawn(move || {
            sup_worker.ensure_ready_with_spawner(entry_b, 90, |_cpu, _cancel| {
                spawner_ran_bg.store(true, Ordering::Release);
                unreachable!("spawner must not run when canceled during drain");
            })
        });

        wait_for_startup(&sup);
        assert!(sup.request_unload(), "request_unload must cancel active drain");
        let res = handle.join().unwrap();
        let elapsed = started.elapsed();
        assert_eq!(res.err().as_deref(), Some(STARTUP_CANCELED_ERR));
        assert!(!spawner_ran.load(Ordering::Acquire));
        assert!(
            elapsed < Duration::from_secs(2),
            "drain cancellation should abort well before 10s timeout: {elapsed:?}"
        );
        drop(guard);
        sup.shutdown_blocking();
    }

    #[cfg(windows)]
    #[test]
    fn set_idle_unload_secs_wakes_watchdog_and_shutdown_does_not_deadlock() {
        let entry = find_catalog_entry("qwen2.5-1.5b").unwrap();
        let sup = Arc::new(LocalLlmSupervisor::new());
        sup.set_idle_unload_secs(300);
        let (child, job) = spawn_dummy_sleeping_child();
        {
            let mut st = lock_unpoisoned(&sup.state);
            st.running = Some(RunningChild {
                child,
                _job: job,
                _vram_lease: None,
                model_id: entry.id.into(),
                port: 50007,
                api_key: "k".into(),
                disable_thinking: false,
                cpu_fallback: false,
            });
        }
        if let Some(past) = Instant::now().checked_sub(Duration::from_secs(60)) {
            *lock_unpoisoned(&sup.last_activity) = past;
        }
        sup.ensure_watchdog_running();
        // Let the watchdog enter its 15 s condvar wait before lowering the threshold.
        std::thread::sleep(Duration::from_millis(60));
        assert!(sup.status().running);

        let started = Instant::now();
        while sup.status().running && started.elapsed() < Duration::from_secs(2) {
            // Again each time: on a busy PC the watchdog may only now begin to wait.
            sup.set_idle_unload_secs(30);
            std::thread::sleep(Duration::from_millis(15));
        }
        assert!(
            !sup.status().running,
            "watchdog must wake immediately when idle_unload_secs is lowered (< 2s vs 15s poll)"
        );

        // Also stress concurrent ensure_watchdog_running / shutdown_blocking on a background thread
        // under a hard completion check to guard against stop_signal clobbering.
        let sup2 = Arc::clone(&sup);
        {
            let _lifecycle = lock_unpoisoned(&sup2.lifecycle_lock);
            let sup_exit = Arc::clone(&sup2);
            let (done_tx, done_rx) = std::sync::mpsc::channel();
            let exit_handle = std::thread::spawn(move || {
                sup_exit.shutdown_blocking();
                let _ = done_tx.send(());
            });
            // Let shutdown_blocking set stop_signal = true and block on lifecycle_lock.
            std::thread::sleep(Duration::from_millis(30));
            // Simulate ensure_watchdog_running spawning while holding lifecycle_lock after shutdown set stop_signal.
            sup2.ensure_watchdog_running();
            drop(_lifecycle);
            done_rx
                .recv_timeout(Duration::from_secs(3))
                .expect("shutdown_blocking must re-assert stop_signal and never deadlock");
            exit_handle.join().unwrap();
        }
    }

    #[test]
    fn selected_builtin_model_entry_is_strict_and_never_falls_back_to_other_models() {
        use std::collections::HashSet;

        let mut installed = HashSet::new();
        installed.insert("qwen2.5-1.5b".to_owned());

        let mut settings = crate::storage::Settings::default();
        settings.local_ai_backend = crate::storage::LocalAiBackend::BuiltIn;
        settings.local_ai_model_id = "qwen3-4b".into();

        // Existing active_builtin_model_entry keeps its fallback behavior for callers that rely on it,
        // while selected_builtin_model_entry MUST be strict and return None when qwen3-4b is missing.
        assert_eq!(
            active_builtin_model_entry(&settings, &installed).map(|e| e.id),
            Some("qwen2.5-1.5b")
        );
        assert!(
            selected_builtin_model_entry(&settings, &installed).is_none(),
            "missing selected built-in model must never silently switch to another installed model"
        );

        installed.insert("qwen3-4b".to_owned());
        assert_eq!(
            selected_builtin_model_entry(&settings, &installed).map(|e| e.id),
            Some("qwen3-4b")
        );

        settings.local_ai_backend = crate::storage::LocalAiBackend::Ollama;
        assert!(selected_builtin_model_entry(&settings, &installed).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn f13_slice2_vram_lease_blocks_duplicate_owner() {
        let lock_path = std::env::temp_dir().join(format!(
            "draftr-vram-lease-test-{}.lock",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&lock_path);
        let first = try_acquire_vram_lease_at(&lock_path).expect("first lease must succeed");
        let conflict = try_acquire_vram_lease_at(&lock_path)
            .expect_err("second concurrent owner must fail fast without spawning duplicate llama-server");
        assert!(
            conflict.starts_with(VRAM_LEASE_ACTIVE_PREFIX),
            "sharing violation should report active-process lease error, got: {conflict}"
        );
        // Non-sharing-violation error (e.g., passing an existing directory path) must not be
        // mislabeled as an active-process VRAM lease conflict.
        let dir_err = try_acquire_vram_lease_at(&std::env::temp_dir())
            .expect_err("opening a directory as lease file must fail");
        assert!(
            !dir_err.starts_with(VRAM_LEASE_ACTIVE_PREFIX),
            "non-sharing error must not masquerade as VRAM lease conflict: {dir_err}"
        );
        drop(first);
        let second = try_acquire_vram_lease_at(&lock_path)
            .expect("lease must be re-acquirable immediately after drop");
        drop(second);
        let _ = std::fs::remove_file(&lock_path);
    }
}
