//! Local model catalog, on-demand update checking, and in-app installer for
//! Ollama AI cleanup models and optional whisper.cpp speech-to-text models.

use crate::cleanup;
use crate::download;
use crate::formatting;
use crate::local_llm;
use crate::storage::{self, lock_unpoisoned, Settings, SpeechChoice, Style};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const PARAKEET_ID: &str = "parakeet-unified-en-0.6b";
pub const PARAKEET_ULTRA_ID: &str = "transcribe:parakeet-ultra-0.6b";
pub const COHERE_NANO_ID: &str = "transcribe:cohere-transcribe-2.0-nano";
pub const QWEN3_ASR_1_7B_ID: &str = "transcribe:qwen3-asr-1.7b";
pub const APPLE_SPEECH_ID: &str = "apple-speech-analyzer";
pub const QWEN3_ASR_ID: &str = "qwen3-asr-0.6b";
pub const TRANSCRIBE_CPP_PINNED_TAG: &str = "v0.6.0";
pub const TRANSCRIBE_CPP_WIN_X64_URL: &str = "https://github.com/handy-computer/transcribe.cpp/releases/download/v0.6.0/transcribe-native-0.6.0-windows-x86_64-cpu-vulkan.tar.gz";
pub const TRANSCRIBE_CPP_WIN_X64_SHA256: &str =
    "d30604227513b5b6545544940806379b5d4e2349efd47265d4db6611cdab453f";
const WHISPER_FALLBACK_TAG: &str = "b5907";
const WHISPER_CPP_WIN_X64_SHA256: &str =
    "ecca07b277d943e9b9f4712856a144b857271a6b333104e511e1988e80db582b";
const WHISPER_ASSET_NAME: &str = "whisper-bin-x64.zip";
const MAX_RUNTIME_ZIP_BYTES: u64 = 64 * 1024 * 1024;
const MAX_RUNTIME_UNCOMPRESSED_BYTES: u64 = 256 * 1024 * 1024;
const MAX_RUNTIME_ARCHIVE_ENTRIES: usize = 64;
const MAX_LLAMA_RUNTIME_ZIP_BYTES: u64 = 128 * 1024 * 1024;
const MAX_LLAMA_RUNTIME_UNCOMPRESSED_BYTES: u64 = 512 * 1024 * 1024;
const MAX_LLAMA_ARCHIVE_ENTRIES: usize = 256;
const MAX_LOCAL_LLM_MODEL_BYTES: u64 = 6_000_000_000;
const MAX_SPEECH_MODEL_BYTES: u64 = 2500 * 1024 * 1024;
const CHECKING_MODEL: &str = "Checking the model's file";
const OLLAMA_PULL_STALL_TIMEOUT: Duration = Duration::from_secs(180);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum SpeechBackendKind {
    BuiltinParakeet,
    TranscribeGguf,
    WhisperCpp,
    MacosNative,
}

#[derive(Clone, Copy)]
pub struct SpeechCatalogEntry {
    pub id: &'static str,
    pub backend: SpeechBackendKind,
    pub filename: &'static str,
    pub download_url: &'static str,
    pub sha256: &'static str,
    pub name: &'static str,
    pub tag: &'static str,
    pub size_mb: u32,
    pub ram_note: &'static str,
    pub note: &'static str,
}

#[derive(Clone, Copy)]
pub struct CleanupCatalogEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub tier: &'static str,
    pub size_gb: &'static str,
    pub vram_note: &'static str,
    pub note: &'static str,
}

pub const SPEECH_CATALOG: &[SpeechCatalogEntry] = &[
    SpeechCatalogEntry {
        id: PARAKEET_ID,
        backend: SpeechBackendKind::BuiltinParakeet,
        filename: storage::PARAKEET_FILE,
        download_url: "https://huggingface.co/handy-computer/parakeet-unified-en-0.6b-gguf/resolve/7e948f21b7bdbac698d3318db9d350f1096f3b6c/parakeet-unified-en-0.6b-Q8_0.gguf",
        sha256: "4b50b6dd862bf6e346929aaf4f5eaacec003bfa3f56462d6c874b41ef2f38795",
        name: "Parakeet Unified English 0.6B",
        tag: "Live words · English",
        size_mb: 698,
        ram_note: "GPU memory use varies",
        note: "English only. Automatic GPU selection with CPU fallback and custom Dictionary boosting (v0.6.0).",
    },
    #[cfg(not(target_os = "macos"))]
    SpeechCatalogEntry {
        id: PARAKEET_ULTRA_ID,
        backend: SpeechBackendKind::TranscribeGguf,
        filename: "parakeet-ultra-Q8_0.gguf",
        download_url: "https://huggingface.co/handy-computer/parakeet-ultra-gguf/resolve/a1539be1b849ea7463b88343e5277b373d0c4ea9/parakeet-ultra-Q8_0.gguf",
        sha256: "007a59761e9258779f189df396b50d12b83bb5b79e66df4b955c230d2f2a0a59",
        name: "Parakeet Ultra 0.6B (Q8_0)",
        tag: "Higher accuracy · 25 European languages",
        size_mb: 706,
        ram_note: "~0.8 GB VRAM · GPU/CPU",
        note: "Non-streaming Parakeet Ultra (CC-BY-4.0) with stronger accuracy and 25 European languages.",
    },
    #[cfg(not(target_os = "macos"))]
    SpeechCatalogEntry {
        id: COHERE_NANO_ID,
        backend: SpeechBackendKind::TranscribeGguf,
        filename: storage::COHERE_FILE,
        download_url: "https://huggingface.co/handy-computer/cohere-transcribe-2.0-nano-gguf/resolve/e964315c3683c5c767418452ccce0819f455ac11/cohere-transcribe-2.0-nano-Q8_0.gguf",
        sha256: "2afb16bce03e75f2c25aefc3dbc0eaba8734a98a6ddb3bba50147d6b6fcbcd89",
        name: "Cohere Transcribe 2.0 Nano (Q8_0)",
        tag: "Sharp punctuation · 14 languages",
        size_mb: 503,
        ram_note: "~0.6 GB VRAM · GPU/CPU",
        note: "Compact 14-language transcribe.cpp engine with clean punctuation and capitalization.",
    },
    #[cfg(not(target_os = "macos"))]
    SpeechCatalogEntry {
        id: QWEN3_ASR_1_7B_ID,
        backend: SpeechBackendKind::TranscribeGguf,
        filename: "Qwen3-ASR-1.7B-Q5_K_M.gguf",
        download_url: "https://huggingface.co/handy-computer/Qwen3-ASR-1.7B-gguf/resolve/0e0a596e3959c3f3f2ab7d443a5b6f0f4a4bba6f/Qwen3-ASR-1.7B-Q5_K_M.gguf",
        sha256: "034c557fe92ff8fcd9a9c041cbdaad347be0a86a58d3a348f63cf3f0180879d0",
        name: "Qwen3-ASR 1.7B (Q5_K_M)",
        tag: "Heavy accuracy · 30+ languages",
        size_mb: 1447,
        ram_note: "~1.7 GB VRAM · auto-unloads when idle",
        note: "Higher accuracy for accents and noisy audio. Auto-unloads from GPU when idle.",
    },
    #[cfg(target_os = "macos")]
    SpeechCatalogEntry {
        id: APPLE_SPEECH_ID,
        backend: SpeechBackendKind::MacosNative,
        filename: "",
        download_url: "",
        sha256: "",
        name: "Apple SpeechAnalyzer",
        tag: "Built-in macOS · Neural Engine",
        size_mb: 0,
        ram_note: "~12 MB helper · Apple Silicon",
        note: "macOS 26+ on-device SpeechAnalyzer with ~125 ms latency and speculative live preview.",
    },
    #[cfg(target_os = "macos")]
    SpeechCatalogEntry {
        id: QWEN3_ASR_ID,
        backend: SpeechBackendKind::MacosNative,
        filename: "",
        download_url: "",
        sha256: "",
        name: "Qwen3-ASR 0.6B",
        tag: "Best jargon · Multilingual",
        size_mb: 1794,
        ram_note: "~1.2 GB RAM · Accelerate BLAS",
        note: "Multilingual 0.6B ASR with Apple Accelerate BLAS and exact custom vocabulary preservation.",
    },
    SpeechCatalogEntry {
        id: "whisper:ggml-large-v3-turbo-q5_0.bin",
        backend: SpeechBackendKind::WhisperCpp,
        filename: "ggml-large-v3-turbo-q5_0.bin",
        download_url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-large-v3-turbo-q5_0.bin",
        sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2",
        name: "Whisper Large v3 Turbo (Q5_0)",
        tag: "Best accuracy · Multilingual",
        size_mb: 574,
        ram_note: "~0.8 GB RAM · 0 GB VRAM (CPU)",
        note: "Near Large-v3 accuracy with vocabulary hints and multilingual support.",
    },
    SpeechCatalogEntry {
        id: "whisper:ggml-medium.en-q5_0.bin",
        backend: SpeechBackendKind::WhisperCpp,
        filename: "ggml-medium.en-q5_0.bin",
        download_url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-medium.en-q5_0.bin",
        sha256: "76733e26ad8fe1c7a5bf7531a9d41917b2adc0f20f2e4f5531688a8c6cd88eb0",
        name: "Whisper Medium English (Q5_0)",
        tag: "Balanced · English",
        size_mb: 539,
        ram_note: "~0.7 GB RAM · 0 GB VRAM (CPU)",
        note: "Strong English-only Whisper model with vocabulary hints.",
    },
    SpeechCatalogEntry {
        id: "whisper:ggml-small.en-q5_1.bin",
        backend: SpeechBackendKind::WhisperCpp,
        filename: "ggml-small.en-q5_1.bin",
        download_url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-small.en-q5_1.bin",
        sha256: "bfdff4894dcb76bbf647d56263ea2a96645423f1669176f4844a1bf8e478ad30",
        name: "Whisper Small English (Q5_1)",
        tag: "Fast · Light",
        size_mb: 190,
        ram_note: "~0.3 GB RAM · 0 GB VRAM (CPU)",
        note: "Lightweight English Whisper model with vocabulary hints.",
    },
];

pub const CLEANUP_CATALOG: &[CleanupCatalogEntry] = &[
    CleanupCatalogEntry {
        id: "qwen3.5:2b",
        name: "Qwen 3.5 2B",
        tier: "Light · ~2.2 GB VRAM",
        size_gb: "2.0 GB",
        vram_note: "~2.2 GB VRAM",
        note: "Fastest formatting with minimal GPU memory footprint.",
    },
    CleanupCatalogEntry {
        id: "qwen3.5:4b",
        name: "Qwen 3.5 4B",
        tier: "Balanced · ~3.5 GB VRAM",
        size_gb: "3.4 GB",
        vram_note: "~3.5 GB VRAM",
        note: "Balanced everyday formatting while leaving plenty of GPU headroom.",
    },
    CleanupCatalogEntry {
        id: "gemma3:4b",
        name: "Gemma 3 4B",
        tier: "Balanced · ~3.5 GB VRAM",
        size_gb: "3.3 GB",
        vram_note: "~3.5 GB VRAM",
        note: "Alternative 4B prose editor sized for 8 GB GPUs.",
    },
    CleanupCatalogEntry {
        id: "qwen2.5:7b",
        name: "Qwen 2.5 7B",
        tier: "Medium · ~5.0 GB VRAM",
        size_gb: "4.7 GB",
        vram_note: "~5.0 GB VRAM",
        note: "Classic steady formatting baseline.",
    },
    CleanupCatalogEntry {
        id: "qwen3.5:9b",
        name: "Qwen 3.5 9B",
        tier: "Heavy · ~6.5 GB VRAM",
        size_gb: "6.6 GB",
        vram_note: "~6.5 GB VRAM",
        note: "Larger model; uses most of an 8 GB GPU.",
    },
];

pub fn speech_models_dir() -> PathBuf {
    storage::data_dir().join("models").join("speech")
}

pub fn whisper_runtime_dir() -> PathBuf {
    storage::data_dir().join("runtimes").join("whisper-cpp")
}

pub fn find_speech_entry(id: &str) -> Option<&'static SpeechCatalogEntry> {
    SPEECH_CATALOG.iter().find(|entry| entry.id == id)
}

pub fn find_cleanup_entry(id: &str) -> Option<&'static CleanupCatalogEntry> {
    CLEANUP_CATALOG.iter().find(|entry| entry.id == id)
}

pub fn validate_ollama_model_id(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Enter an Ollama model name, e.g. llama3.2:3b.".into());
    }
    if trimmed.len() > 128 {
        return Err("Ollama model name is too long (maximum 128 characters).".into());
    }
    if trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("Ollama model name cannot contain spaces or control characters.".into());
    }
    if trimmed.contains("..") || trimmed.starts_with(['/', ':']) || trimmed.ends_with(['/', ':']) {
        return Err("Enter a valid Ollama model name (e.g. llama3.2:3b or namespace/model:tag).".into());
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains(":cloud") || lower.ends_with("-cloud") {
        return Err("Choose a local Ollama model (cloud models are not used here).".into());
    }
    let first_ok = trimmed
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric());
    let all_ok = trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '/' | '-'));
    if !first_ok || !all_ok {
        return Err("Enter a valid Ollama model name (letters, numbers, ., _, -, :, / only).".into());
    }
    Ok(trimmed.to_owned())
}

pub fn find_whisper_pipe_worker() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(macos_dir) = exe.parent() {
            let direct = macos_dir.join("draftr-whisper-worker");
            if direct.is_file() {
                return Some(direct);
            }
            if let Some(contents_dir) = macos_dir.parent() {
                let helper = contents_dir.join("Helpers").join("draftr-whisper-worker");
                if helper.is_file() {
                    return Some(helper);
                }
            }
        }
    }
    let managed = whisper_runtime_dir().join("draftr-whisper-worker");
    managed.is_file().then_some(managed)
}

pub fn find_whisper_cli_in(dir: &Path) -> Option<PathBuf> {
    let bin_name = if cfg!(windows) {
        "whisper-cli.exe"
    } else {
        "whisper-cli"
    };
    let direct = dir.join(bin_name);
    if direct.is_file() {
        return Some(direct);
    }
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let nested = path.join(bin_name);
            if nested.is_file() {
                return Some(nested);
            }
            if let Ok(sub) = std::fs::read_dir(&path) {
                for sub_entry in sub.flatten() {
                    let candidate = sub_entry.path().join(bin_name);
                    if candidate.is_file() {
                        return Some(candidate);
                    }
                }
            }
        }
    }
    None
}

pub fn find_whisper_cli(settings: &Settings) -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    if let Some(worker) = find_whisper_pipe_worker() {
        return Some(worker);
    }
    if let Some(managed) = find_whisper_cli_in(&whisper_runtime_dir()) {
        return Some(managed);
    }
    if crate::speech::is_safe_custom_whisper_exe(&settings.whisper_cli) {
        let configured = PathBuf::from(settings.whisper_cli.trim());
        if configured.is_file() {
            return Some(configured);
        }
    }
    #[cfg(not(windows))]
    {
        return storage::find_system_exe("whisper-cli");
    }
    #[cfg(windows)]
    None
}

/// Returns the sibling `whisper-server` binary alongside a resolved `whisper-cli` binary.
pub fn find_whisper_server_for_cli(cli_exe: &Path) -> Option<PathBuf> {
    let exe_name = if cfg!(windows) {
        "whisper-server.exe"
    } else {
        "whisper-server"
    };
    let server = cli_exe.with_file_name(exe_name);
    server.is_file().then_some(server)
}

pub fn managed_speech_model_path(entry: &SpeechCatalogEntry) -> Option<PathBuf> {
    if entry.filename.is_empty() {
        return None;
    }
    Some(speech_models_dir().join(entry.filename))
}

/// True when Draftr has no speech model at all, as after the small download.
pub fn no_speech_model(settings: &Settings) -> bool {
    !cfg!(target_os = "macos")
        && !storage::effective_speech_model(&settings.speech_model).is_file()
        && installed_transcribe_models().is_empty()
        && installed_managed_whisper_models(&speech_models_dir()).is_empty()
        && !Path::new(settings.whisper_model.trim()).is_file()
}

/// Whether words appear while someone is still speaking. Other models show them after the
/// recording, or in parts during a long one (see `Speech::supports_speculative_tail`).
pub fn shows_live_words(speech_id: &str) -> bool {
    match find_speech_entry(speech_id).map(|entry| entry.backend) {
        Some(SpeechBackendKind::TranscribeGguf) => false,
        Some(SpeechBackendKind::WhisperCpp) => cfg!(target_os = "macos"),
        _ => cfg!(target_os = "macos") || speech_id != "whisper-cpp",
    }
}

/// Shown in place of a live words description when the model can't do it.
pub fn no_live_words_note(speech_id: &str) -> Option<&'static str> {
    (!shows_live_words(speech_id)).then_some(
        "Your speech model shows words when you finish, or in parts if you speak for longer. Parakeet shows them as you speak.",
    )
}

/// Whether a model knows the chosen speech language. `auto` always counts.
pub fn knows_language(speech_id: &str, language: &str) -> bool {
    let arch = match speech_id {
        COHERE_NANO_ID => "cohere",
        PARAKEET_ID => "parakeet",
        PARAKEET_ULTRA_ID => "",
        // Whisper's `.en` files know nothing else.
        id if id.starts_with("whisper:") && id.contains(".en-") => {
            return matches!(language.to_ascii_lowercase().as_str(), "en" | "auto")
        }
        _ => return true,
    };
    language.eq_ignore_ascii_case("auto")
        || crate::speech::filter_transcribe_language_for_model(arch, speech_id == PARAKEET_ULTRA_ID, language)
            .is_some()
}

/// A model for the bundled speech engine, downloaded or packaged beside the program.
pub fn installed_transcribe_model_path(entry: &SpeechCatalogEntry) -> Option<PathBuf> {
    if entry.backend != SpeechBackendKind::TranscribeGguf || entry.filename.is_empty() {
        return None;
    }
    [Some(speech_models_dir()), storage::packaged_models_dir()]
        .into_iter()
        .flatten()
        .map(|dir| dir.join(entry.filename))
        .find(|file| is_installed_transcribe_gguf_file(file))
}

pub fn managed_whisper_model_path(entry: &SpeechCatalogEntry) -> Option<PathBuf> {
    managed_speech_model_path(entry)
}

fn is_installed_whisper_file(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|meta| meta.is_file() && meta.len() >= 1_000_000)
}

fn is_installed_transcribe_gguf_file(path: &Path) -> bool {
    let Ok(meta) = path.metadata() else {
        return false;
    };
    if !meta.is_file() || meta.len() < 1_000_000 {
        return false;
    }
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 4];
    f.read_exact(&mut magic).is_ok() && &magic == b"GGUF"
}

pub fn is_managed_transcribe_gguf_path(raw: &str) -> bool {
    let file = Path::new(raw.trim())
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("");
    if file.is_empty() {
        return false;
    }
    SPEECH_CATALOG.iter().any(|entry| {
        entry.backend == SpeechBackendKind::TranscribeGguf
            && !entry.filename.is_empty()
            && entry.filename.eq_ignore_ascii_case(file)
    })
}

pub fn installed_managed_whisper_models(dir: &Path) -> Vec<&'static SpeechCatalogEntry> {
    SPEECH_CATALOG
        .iter()
        .filter(|entry| {
            entry.backend == SpeechBackendKind::WhisperCpp
                && !entry.filename.is_empty()
                && is_installed_whisper_file(&dir.join(entry.filename))
        })
        .collect()
}

/// Every downloaded or packaged model for the bundled speech engine, apart from Parakeet.
pub fn installed_transcribe_models() -> Vec<&'static SpeechCatalogEntry> {
    SPEECH_CATALOG
        .iter()
        .filter(|entry| installed_transcribe_model_path(entry).is_some())
        .collect()
}

#[cfg(test)]
pub fn installed_managed_transcribe_models(dir: &Path) -> Vec<&'static SpeechCatalogEntry> {
    SPEECH_CATALOG
        .iter()
        .filter(|entry| {
            entry.backend == SpeechBackendKind::TranscribeGguf
                && !entry.filename.is_empty()
                && is_installed_transcribe_gguf_file(&dir.join(entry.filename))
        })
        .collect()
}

fn resolve_transcribe_catalog_id(speech_model: &str) -> String {
    let file = Path::new(speech_model.trim())
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("");
    if !file.is_empty() {
        if let Some(entry) = SPEECH_CATALOG.iter().find(|e| {
            e.backend == SpeechBackendKind::TranscribeGguf
                && !e.filename.is_empty()
                && e.filename.eq_ignore_ascii_case(file)
        }) {
            return entry.id.to_owned();
        }
    }
    PARAKEET_ID.into()
}

fn resolve_whisper_catalog_id(whisper_model: &str) -> String {
    let file = Path::new(whisper_model)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("");
    if let Some(entry) = SPEECH_CATALOG.iter().find(|e| {
        e.backend == SpeechBackendKind::WhisperCpp
            && !e.filename.is_empty()
            && e.filename.eq_ignore_ascii_case(file)
    }) {
        return entry.id.to_owned();
    }
    "whisper-cpp".into()
}

fn resolve_active_speech_id(
    settings: &Settings,
    is_macos: bool,
    parakeet_ok: bool,
    apple_ok: bool,
    installed_whisper_id: Option<&str>,
    qwen3_ok: bool,
) -> String {
    match settings.speech_engine {
        SpeechChoice::Transcribe => resolve_transcribe_catalog_id(&settings.speech_model),
        SpeechChoice::WhisperCli => resolve_whisper_catalog_id(&settings.whisper_model),
        SpeechChoice::AppleSpeech => APPLE_SPEECH_ID.into(),
        SpeechChoice::Qwen3Asr => QWEN3_ASR_ID.into(),
        SpeechChoice::Auto => {
            if is_macos {
                if !settings.whisper_model.is_empty() {
                    return resolve_whisper_catalog_id(&settings.whisper_model);
                }
                if apple_ok {
                    return APPLE_SPEECH_ID.into();
                }
                if let Some(wid) = installed_whisper_id {
                    return wid.to_owned();
                }
                if qwen3_ok {
                    return QWEN3_ASR_ID.into();
                }
                PARAKEET_ID.into()
            } else if !parakeet_ok && !settings.whisper_model.is_empty() {
                resolve_whisper_catalog_id(&settings.whisper_model)
            } else {
                resolve_transcribe_catalog_id(&settings.speech_model)
            }
        }
    }
}

pub fn active_speech_id(settings: &Settings) -> String {
    // Name the model that really loads, which can differ from a saved path that is gone.
    let effective = storage::effective_speech_model(&settings.speech_model);
    let on_disk;
    let settings = if effective.is_file() {
        on_disk = Settings {
            speech_model: effective.to_string_lossy().into_owned(),
            ..settings.clone()
        };
        &on_disk
    } else {
        settings
    };
    let parakeet_ok = parakeet_installed(settings)
        || (is_managed_transcribe_gguf_path(&settings.speech_model)
            && Path::new(settings.speech_model.trim()).is_file()
            && storage::transcribe_v060_installed(settings));
    #[cfg(target_os = "macos")]
    let (is_macos, apple_ok, whisper_id, qwen3_ok) = {
        let whisper_id = if find_whisper_cli(settings).is_some() {
            installed_managed_whisper_models(&speech_models_dir())
                .into_iter()
                .next()
                .map(|e| e.id)
        } else {
            None
        };
        (true, apple_speech_installed(), whisper_id, qwen3_asr_installed())
    };
    #[cfg(not(target_os = "macos"))]
    let (is_macos, apple_ok, whisper_id, qwen3_ok): (bool, bool, Option<&str>, bool) =
        (false, false, None, false);

    resolve_active_speech_id(
        settings,
        is_macos,
        parakeet_ok,
        apple_ok,
        whisper_id,
        qwen3_ok,
    )
}

pub fn apple_speech_installed() -> bool {
    #[cfg(target_os = "macos")]
    {
        crate::macos_speech::helper_exe_path().is_some()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

pub fn qwen3_asr_installed() -> bool {
    #[cfg(target_os = "macos")]
    {
        crate::qwen3_asr::Qwen3AsrEngine::probe().is_ok()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

/// The Parakeet file these settings would use. It may not exist.
pub fn parakeet_path(settings: &Settings) -> PathBuf {
    let custom = &settings.speech_model;
    storage::parakeet_model(if is_managed_transcribe_gguf_path(custom) { "" } else { custom })
}

/// The Parakeet file to save when someone picks or repairs Parakeet, or `None` to keep a file of
/// their own. With more than one copy it reads them to find a good one, which can take a few seconds.
pub fn parakeet_to_save(settings: &Settings) -> Option<PathBuf> {
    let entry = find_speech_entry(PARAKEET_ID).filter(|entry| can_repair(settings, entry))?;
    let found = [Some(speech_models_dir()), storage::packaged_models_dir()];
    let others = found.into_iter().flatten().map(|dir| dir.join(storage::PARAKEET_FILE));
    first_good_copy(parakeet_path(settings), others, entry.sha256)
}

/// `usual`, unless it is damaged and one of the others is not. A single copy is used without a check.
fn first_good_copy(usual: PathBuf, others: impl Iterator<Item = PathBuf>, sha256: &str) -> Option<PathBuf> {
    let mut copies: Vec<PathBuf> = Vec::new();
    for file in std::iter::once(usual).chain(others) {
        if file.is_file() && !copies.contains(&file) {
            copies.push(file);
        }
    }
    let good = if copies.len() > 1 {
        copies.iter().position(|file| is_undamaged(file, sha256, is_installed_transcribe_gguf_file))
    } else {
        None
    };
    (!copies.is_empty()).then(|| copies.swap_remove(good.unwrap_or(0)))
}

/// Whether Draftr can put a good copy in place of the file these settings use for this model. A
/// Parakeet file with a name of its own was chosen by hand, and Draftr can't tell what it should hold.
pub fn can_repair(settings: &Settings, entry: &SpeechCatalogEntry) -> bool {
    let saved = settings.speech_model.trim();
    !entry.filename.is_empty()
        && (entry.id != PARAKEET_ID
            || saved.is_empty()
            || is_managed_transcribe_gguf_path(saved)
            || saved.rsplit(['\\', '/']).next().is_some_and(|name| name.eq_ignore_ascii_case(entry.filename)))
}

/// The file these settings use for a model, wherever it is. `None` when it has no file of its own.
fn file_in_use(settings: &Settings, entry: &SpeechCatalogEntry) -> Option<PathBuf> {
    match entry.backend {
        SpeechBackendKind::WhisperCpp => Some(PathBuf::from(settings.whisper_model.trim())),
        SpeechBackendKind::TranscribeGguf | SpeechBackendKind::BuiltinParakeet => {
            Some(storage::effective_speech_model(&settings.speech_model))
        }
        SpeechBackendKind::MacosNative => None,
    }
}

/// Whether a model file holds exactly what it should. One that can't be read is as good as damaged.
fn is_undamaged(file: &Path, sha256: &str, looks_installed: fn(&Path) -> bool) -> bool {
    looks_installed(file) && sha256_file_hex(file).is_ok_and(|hex| hex.eq_ignore_ascii_case(sha256.trim()))
}

/// True when a good copy is among Draftr's own downloads or beside the program. If only the packaged
/// one is good, a damaged download goes, so nothing can use it later.
fn has_good_copy(
    sha256: &str,
    downloaded: &Path,
    packaged: Option<&Path>,
    looks_installed: fn(&Path) -> bool,
) -> Result<bool, String> {
    if is_undamaged(downloaded, sha256, looks_installed) {
        return Ok(true);
    }
    if !packaged.is_some_and(|file| is_undamaged(file, sha256, looks_installed)) {
        return Ok(false);
    }
    match std::fs::remove_file(downloaded) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(format!("Could not remove the damaged model file: {e}"))
        }
        _ => Ok(true),
    }
}

pub fn parakeet_installed(settings: &Settings) -> bool {
    let dir = storage::effective_transcribe_dir(&settings.transcribe_dir);
    dir.join("transcribe.dll").is_file() && parakeet_path(settings).is_file()
}

pub use crate::insights::{measure_local_model_storage_in_dirs, ModelStorageSummary};
use crate::insights::file_or_dir_size_bounded;

fn resolve_active_model_labels(settings: &Settings) -> (String, Option<String>) {
    let speech_id = active_speech_id(settings);
    let active_speech_label = find_speech_entry(&speech_id)
        .map(|e| e.name.to_owned())
        .unwrap_or_else(|| {
            if settings.speech_engine == SpeechChoice::WhisperCli {
                "Whisper".into()
            } else {
                "Parakeet 0.6B".into()
            }
        });

    let active_local_ai_label = if matches!(
        settings.local_ai_backend,
        crate::storage::LocalAiBackend::Ollama
    ) {
        let m = settings.local_model.trim();
        (!m.is_empty()).then(|| m.to_owned())
    } else {
        let installed: std::collections::HashSet<String> = local_llm::LOCAL_LLM_CATALOG
            .iter()
            .filter(|e| local_llm::is_installed(e.id))
            .map(|e| e.id.to_owned())
            .collect();
        local_llm::active_builtin_model_entry(settings, &installed)
            .map(|e| e.name.to_owned())
            .or_else(|| {
                if matches!(
                    settings.local_ai_backend,
                    crate::storage::LocalAiBackend::Auto
                ) && !settings.local_model.trim().is_empty()
                {
                    Some(settings.local_model.trim().to_owned())
                } else {
                    None
                }
            })
    };

    (active_speech_label, active_local_ai_label)
}

/// Measure local Speech, Local AI, and Runtime storage safely off the render loop.
/// In `preview == true` (tests / `--ui-check`), returns labels with zero disk IO.
pub fn measure_local_model_storage(settings: &Settings, preview: bool) -> ModelStorageSummary {
    let (active_speech_label, active_local_ai_label) = if preview {
        let speech_id = active_speech_id(settings);
        let speech = find_speech_entry(&speech_id)
            .map(|e| e.name.to_owned())
            .unwrap_or_else(|| "Parakeet 0.6B".into());
        (speech, None)
    } else {
        resolve_active_model_labels(settings)
    };

    if preview {
        return ModelStorageSummary {
            active_speech_label,
            active_local_ai_label,
            ..Default::default()
        };
    }

    let speech_dir = speech_models_dir();
    // Files outside the download folder: packaged with the app, or the person's own.
    let mut other_files = vec![storage::effective_speech_model(&settings.speech_model), parakeet_path(settings)];
    other_files.extend(SPEECH_CATALOG.iter().filter_map(installed_transcribe_model_path));
    other_files.retain(|file| file.is_file() && !file.starts_with(&speech_dir));
    other_files.sort();
    other_files.dedup();
    let mut speech_paths: Vec<&Path> = vec![speech_dir.as_path()];
    speech_paths.extend(other_files.iter().map(PathBuf::as_path));

    let llm_models = local_llm::models_dir();
    let whisper_rt = whisper_runtime_dir();
    let llama_rt = local_llm::runtime_dir();

    // Also include transcribe.dll / ggml*.dll if present in effective_transcribe_dir
    // and managed transcribe-0.6.0 runtime dir without walking unrelated folders.
    let transcribe_dir = storage::effective_transcribe_dir(&settings.transcribe_dir);
    let managed_transcribe_dir = storage::managed_transcribe_runtime_dir();
    let mut extra_runtime_bytes: u64 = 0;
    for candidate in [&transcribe_dir, &managed_transcribe_dir] {
        if candidate == &whisper_rt || candidate == &llama_rt {
            continue;
        }
        if std::ptr::eq(candidate, &managed_transcribe_dir) && managed_transcribe_dir == transcribe_dir {
            continue;
        }
        if let Ok(entries) = std::fs::read_dir(candidate) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                if name == "transcribe.dll"
                    || name == "contract.json"
                    || (name.starts_with("ggml") && name.ends_with(".dll"))
                {
                    extra_runtime_bytes = extra_runtime_bytes
                        .saturating_add(file_or_dir_size_bounded(&entry.path(), 1));
                }
            }
        }
    }

    let mut summary = measure_local_model_storage_in_dirs(
        &speech_paths,
        &[llm_models.as_path()],
        &[whisper_rt.as_path(), llama_rt.as_path()],
        active_speech_label,
        active_local_ai_label,
    );
    summary.runtime_bytes = summary.runtime_bytes.saturating_add(extra_runtime_bytes);
    summary.total_bytes = summary
        .speech_bytes
        .saturating_add(summary.local_ai_bytes)
        .saturating_add(summary.runtime_bytes);
    summary
}

#[derive(Clone, Default)]
pub struct InstallState {
    pub run_id: u64,
    pub active: bool,
    pub kind: String,
    pub id: String,
    pub label: String,
    pub status: String,
    pub downloaded: u64,
    pub total: u64,
    pub percent: Option<u8>,
    pub done: bool,
    /// Started by Repair, for the model in use.
    pub repair: bool,
    /// Repair found the file in use undamaged, so it changed nothing.
    pub undamaged: bool,
    pub error: String,
}

impl InstallState {
    pub fn to_json(&self) -> Value {
        json!({
            "run_id": self.run_id,
            "active": self.active,
            "kind": self.kind,
            "id": self.id,
            "label": self.label,
            "status": self.status,
            "downloaded": self.downloaded,
            "total": self.total,
            "percent": self.percent,
            "done": self.done,
            "repair": self.repair,
            "undamaged": self.undamaged,
            "error": self.error,
        })
    }
}

pub struct InstallManager {
    state: Mutex<InstallState>,
    cancel: AtomicBool,
    /// The person pressed Cancel, so an unfinished file goes too. Quitting Draftr keeps it.
    discard: AtomicBool,
}

impl InstallManager {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(InstallState::default()),
            cancel: AtomicBool::new(false),
            discard: AtomicBool::new(false),
        }
    }

    pub fn status(&self) -> Value {
        lock_unpoisoned(&self.state).to_json()
    }

    pub fn is_active(&self) -> bool {
        lock_unpoisoned(&self.state).active
    }

    /// Someone pressed Cancel, and the download hasn't stopped yet.
    pub fn is_stopping(&self) -> bool {
        self.is_active() && self.cancel.load(Ordering::Relaxed)
    }

    pub fn cancel(&self) -> bool {
        self.discard.store(true, Ordering::Relaxed);
        self.stop_for_exit()
    }

    /// Stops like [`Self::cancel`], but an unfinished model stays, so the next download carries on.
    pub fn stop_for_exit(&self) -> bool {
        self.cancel.store(true, Ordering::Relaxed);
        let mut st = lock_unpoisoned(&self.state);
        if st.active {
            st.status = "Canceling…".into();
            return true;
        }
        false
    }

    pub fn whisper_tag(&self) -> String {
        WHISPER_FALLBACK_TAG.into()
    }

    pub fn start(
        self: &Arc<Self>,
        kind: &str,
        id: &str,
        ollama_url: String,
        preview: bool,
    ) -> Value {
        self.start_job(kind, id, ollama_url, preview, None)
    }

    /// Checks the file that `settings` use for this speech model, and gets a good copy if it is damaged.
    pub fn repair_speech(self: &Arc<Self>, id: &str, settings: &Settings, preview: bool) -> Value {
        let in_use = find_speech_entry(id).and_then(|entry| file_in_use(settings, entry));
        self.start_job("speech", id, String::new(), preview, in_use)
    }

    fn start_job(
        self: &Arc<Self>,
        kind: &str,
        id: &str,
        ollama_url: String,
        preview: bool,
        in_use: Option<PathBuf>,
    ) -> Value {
        if preview {
            return json!({"ok": false, "message": "Downloads are disabled in sample mode."});
        }
        let (id_owned, label) = match kind {
            "cleanup" => match find_cleanup_entry(id) {
                Some(entry) => (entry.id.to_owned(), entry.name.to_owned()),
                None => match validate_ollama_model_id(id) {
                    Ok(valid) => (valid.clone(), valid),
                    Err(msg) => return json!({"ok": false, "message": msg}),
                },
            },
            "speech" => match find_speech_entry(id) {
                Some(entry) if !entry.filename.is_empty() => (id.to_owned(), entry.name.to_owned()),
                _ => {
                    return json!({"ok": false, "message": "That speech model cannot be downloaded."})
                }
            },
            "local_llm" => match local_llm::find_catalog_entry(id) {
                Some(entry) if entry.license == "Apache-2.0" => (id.to_owned(), entry.name.to_owned()),
                _ => {
                    return json!({"ok": false, "message": "Unknown built-in local AI model."})
                }
            },
            "speech_runtime" => {
                if !cfg!(windows) {
                    return json!({"ok": false, "message": "Speech engine runtime updates are Windows-only."});
                }
                ("transcribe-0.6.0".to_owned(), format!("Speech Engine {TRANSCRIBE_CPP_PINNED_TAG}"))
            }
            _ => return json!({"ok": false, "message": "Unknown model type."}),
        };

        let run_id = {
            let mut st = lock_unpoisoned(&self.state);
            if st.active {
                return json!({"ok": false, "message": format!("Already installing {}. Wait or cancel it first.", st.label)});
            }
            let next_id = st.run_id.wrapping_add(1).max(1);
            self.discard.store(false, Ordering::Relaxed);
            self.cancel.store(false, Ordering::Relaxed);
            *st = InstallState {
                run_id: next_id,
                active: true,
                kind: kind.to_owned(),
                id: id_owned.clone(),
                label: label.clone(),
                status: format!("Starting {label}…"),
                downloaded: 0,
                total: 0,
                percent: None,
                done: false,
                repair: in_use.is_some(),
                undamaged: false,
                error: String::new(),
            };
            next_id
        };

        let mgr = Arc::clone(self);
        let kind_owned = kind.to_owned();
        let spawned = std::thread::Builder::new()
            .name("model-install".into())
            .spawn(move || {
                let result = match kind_owned.as_str() {
                    "cleanup" => mgr.run_ollama_pull(&ollama_url, &id_owned),
                    "local_llm" => mgr.run_local_llm_install(&id_owned),
                    "speech_runtime" => mgr.run_transcribe_runtime_install(),
                    _ => mgr.run_speech_install(&id_owned, in_use.as_deref()),
                };
                if result.is_err() && mgr.discard.load(Ordering::Relaxed) {
                    mgr.discard_unfinished(&kind_owned, &id_owned);
                }
                let mut st = lock_unpoisoned(&mgr.state);
                st.active = false;
                match result {
                    Ok(msg) => {
                        st.done = true;
                        st.percent = Some(100);
                        st.status = msg;
                        st.error.clear();
                    }
                    Err(err) => {
                        st.done = false;
                        st.status = err.clone();
                        st.error = err;
                    }
                }
            });
        if spawned.is_err() {
            let mut st = lock_unpoisoned(&self.state);
            st.active = false;
            st.error = "Could not start the download worker.".into();
            return json!({"ok": false, "message": st.error});
        }
        json!({"ok": true, "run_id": run_id, "message": format!("Downloading {label}…")})
    }

    /// Only the model that was canceled. Another one may have a saved part to come back to.
    fn discard_unfinished(&self, kind: &str, id: &str) {
        if let Some(entry) = find_speech_entry(id).filter(|_| kind == "speech") {
            download::discard_kept(&speech_models_dir().join(entry.filename), entry.sha256);
        } else if let Some(entry) = local_llm::find_catalog_entry(id).filter(|_| kind == "local_llm") {
            download::discard_kept(&local_llm::models_dir().join(entry.filename), entry.sha256);
        }
    }

    fn update_progress(&self, status: impl Into<String>, downloaded: u64, total: u64) {
        if self.cancel.load(Ordering::Relaxed) {
            return;
        }
        let mut st = lock_unpoisoned(&self.state);
        st.status = status.into();
        st.downloaded = downloaded;
        st.total = total;
        st.percent = (total > 0).then(|| ((downloaded.saturating_mul(100)) / total).min(100) as u8);
    }

    fn run_ollama_pull(&self, ollama_url: &str, model: &str) -> Result<String, String> {
        let base = match ollama_url.trim().trim_end_matches('/') {
            "http://127.0.0.1:11434" | "http://localhost:11434" => "http://127.0.0.1:11434",
            _ => return Err("Ollama must run locally at http://127.0.0.1:11434".into()),
        };
        self.update_progress(format!("Connecting to Ollama to pull {model}…"), 0, 0);
        let agent = ureq::AgentBuilder::new()
            .redirects(0)
            .try_proxy_from_env(false)
            .timeout_connect(Duration::from_secs(5))
            .timeout_read(Duration::from_secs(30))
            .build();
        let resp = agent
            .post(&format!("{base}/api/pull"))
            .send_json(json!({"model": model, "stream": true}))
            .map_err(|err| match err {
                ureq::Error::Status(code, r) => {
                    let body = r.into_string().unwrap_or_default();
                    let detail = body.trim();
                    if detail.is_empty() {
                        format!("Ollama returned HTTP {code}.")
                    } else {
                        format!("Ollama returned HTTP {code}: {}", detail.chars().take(160).collect::<String>())
                    }
                }
                ureq::Error::Transport(_) => "Could not reach Ollama. Start Ollama and try again.".into(),
            })?;
        let succeeded = consume_ollama_pull_stream(
            BufReader::new(resp.into_reader()),
            &self.cancel,
            OLLAMA_PULL_STALL_TIMEOUT,
            |status, completed, total| {
                let pretty = if status.starts_with("pulling ") && total > 0 {
                    format!("Downloading {model}…")
                } else if status == "verifying sha256 digest" {
                    format!("Verifying {model}…")
                } else {
                    status.to_owned()
                };
                self.update_progress(pretty, completed, total);
            },
        )?;
        if succeeded {
            Ok(format!("Installed {model}. Click Use to switch to it."))
        } else {
            Err("Ollama closed the connection before finishing the install.".into())
        }
    }

    fn run_local_llm_install(&self, model_id: &str) -> Result<String, String> {
        let entry = local_llm::find_catalog_entry(model_id)
            .filter(|e| e.license == "Apache-2.0")
            .ok_or_else(|| "Unknown built-in local AI model.".to_string())?;
        if !local_llm::runtime_installed() {
            install_local_llm_runtime(Some(&self.cancel), |status, dl, total| {
                self.update_progress(status, dl, total);
            })?;
        }
        if self.cancel.load(Ordering::Relaxed) {
            return Err("Download canceled.".into());
        }
        install_local_llm_model(model_id, Some(&self.cancel), |status, dl, total| {
            self.update_progress(status, dl, total);
        })?;
        Ok(format!("Installed {}. Built-in local AI is ready.", entry.name))
    }

    fn run_transcribe_runtime_install(&self) -> Result<String, String> {
        install_transcribe_runtime(Some(&self.cancel), |status, dl, total| {
            self.update_progress(status, dl, total);
        })?;
        Ok(format!(
            "Updated speech engine to {TRANSCRIBE_CPP_PINNED_TAG}."
        ))
    }

    fn run_speech_install(&self, id: &str, in_use: Option<&Path>) -> Result<String, String> {
        if cfg!(target_os = "macos") && id == PARAKEET_ID {
            return Err("Parakeet is Windows-only. Choose a macOS speech engine in Settings.".into());
        }
        if id == APPLE_SPEECH_ID || id == QWEN3_ASR_ID {
            return Err("This native macOS speech helper must be built or bundled cleanly inside Draftr.app.".into());
        }
        let entry = find_speech_entry(id).ok_or_else(|| "Unknown speech model.".to_string())?;
        if matches!(entry.backend, SpeechBackendKind::TranscribeGguf | SpeechBackendKind::BuiltinParakeet) {
            if !cfg!(windows) {
                return Err("This speech model requires the Windows transcribe.cpp engine.".into());
            }
            if !storage::transcribe_v060_installed(&Settings::default()) {
                install_transcribe_runtime(Some(&self.cancel), |status, dl, total| {
                    self.update_progress(status, dl, total);
                })?;
            }
            if self.cancel.load(Ordering::Relaxed) {
                return Err("Download canceled.".into());
            }
            let models_dir = speech_models_dir();
            std::fs::create_dir_all(&models_dir)
                .map_err(|e| format!("Could not create models folder: {e}"))?;
            sweep_stale_artifacts(&models_dir);
            let dest = models_dir.join(entry.filename);
            // A file gets its final name only after its checksum matched, but it can get damaged later.
            let packaged = storage::packaged_models_dir().map(|dir| dir.join(entry.filename));
            if self.is_here(entry, in_use, &dest, packaged.as_deref(), is_installed_transcribe_gguf_file)? {
                return Ok(format!("{} is here and not damaged.", entry.name));
            }
            self.download_speech_model(entry, &dest)?;
            if !is_installed_transcribe_gguf_file(&dest) {
                let _ = std::fs::remove_file(&dest);
                return Err("Downloaded GGUF speech model file was incomplete or invalid.".into());
            }
            return Ok(format!("Installed {}. Click Use to switch to it.", entry.name));
        }
        let runtime_dir = whisper_runtime_dir();
        if let Some(parent) = runtime_dir.parent() {
            sweep_stale_artifacts(parent);
        }
        let has_mac_pipe = cfg!(target_os = "macos") && find_whisper_pipe_worker().is_some();
        #[cfg(not(windows))]
        let has_sys_cli = storage::find_system_exe("whisper-cli").is_some();
        #[cfg(windows)]
        let has_sys_cli = false;
        if !has_mac_pipe && !has_sys_cli && find_whisper_cli_in(&runtime_dir).is_none() {
            if cfg!(target_os = "macos") {
                return Err("draftr-whisper-worker was not found inside Draftr.app (or run `brew install whisper-cpp`).".into());
            }
            #[cfg(not(windows))]
            return Err("whisper.cpp runtime is not installed.".into());
            #[cfg(windows)]
            self.install_whisper_runtime(&runtime_dir)?;
        }
        if self.cancel.load(Ordering::Relaxed) {
            return Err("Download canceled.".into());
        }
        let models_dir = speech_models_dir();
        std::fs::create_dir_all(&models_dir)
            .map_err(|e| format!("Could not create models folder: {e}"))?;
        sweep_stale_artifacts(&models_dir);
        let dest = models_dir.join(entry.filename);
        if self.is_here(entry, in_use, &dest, None, is_installed_whisper_file)? {
            return Ok(format!("{} is here and not damaged.", entry.name));
        }
        self.download_speech_model(entry, &dest)?;
        if !is_installed_whisper_file(&dest) {
            let _ = std::fs::remove_file(&dest);
            return Err("Downloaded speech model file was incomplete.".into());
        }
        Ok(format!("Installed {}. Click Use to switch to it.", entry.name))
    }

    /// Checks a model that is already here. Reading a large one takes a few seconds.
    fn is_here(
        &self,
        entry: &SpeechCatalogEntry,
        in_use: Option<&Path>,
        dest: &Path,
        packaged: Option<&Path>,
        looks_installed: fn(&Path) -> bool,
    ) -> Result<bool, String> {
        self.update_progress(CHECKING_MODEL, 0, 0);
        let undamaged = in_use.is_some_and(|file| is_undamaged(file, entry.sha256, looks_installed));
        let here = undamaged || has_good_copy(entry.sha256, dest, packaged, looks_installed)?;
        if self.cancel.load(Ordering::Relaxed) {
            return Err("Download canceled.".into());
        }
        lock_unpoisoned(&self.state).undamaged = undamaged;
        Ok(here)
    }

    fn install_whisper_runtime(&self, runtime_dir: &Path) -> Result<(), String> {
        let tag = self.whisper_tag();
        if !is_safe_release_tag(&tag) {
            return Err("Invalid whisper.cpp release tag.".into());
        }
        let parent = runtime_dir
            .parent()
            .ok_or_else(|| "Invalid runtime directory.".to_string())?;
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Could not create runtime folder: {e}"))?;
        let zip_path = parent.join(format!("whisper-runtime-{}.zip", std::process::id()));
        let url = format!(
            "https://github.com/ggml-org/whisper.cpp/releases/download/{tag}/{WHISPER_ASSET_NAME}"
        );
        download::fetch(
            &download::Job {
                sources: &[&url],
                dest: &zip_path,
                label: &format!("Downloading whisper.cpp runtime ({tag})…"),
                max_bytes: MAX_RUNTIME_ZIP_BYTES,
                sha256: WHISPER_CPP_WIN_X64_SHA256,
                keep: false,
                cancel: Some(&self.cancel),
            },
            |status, dl, total| self.update_progress(status, dl, total),
        )?;
        let extract_result = self.extract_whisper_zip(&zip_path, runtime_dir);
        let _ = std::fs::remove_file(&zip_path);
        extract_result
    }

    fn extract_whisper_zip(&self, zip_path: &Path, runtime_dir: &Path) -> Result<(), String> {
        self.update_progress("Inspecting whisper.cpp archive…", 0, 0);
        let listing = run_system_tar(&["-tvf", &zip_path.to_string_lossy()])
            .map_err(|e| format!("Could not inspect runtime archive: {e}"))?;
        validate_tar_verbose_listing(&listing)?;

        let staging = staging_dir_for(runtime_dir);
        let _ = std::fs::remove_dir_all(&staging);
        std::fs::create_dir_all(&staging)
            .map_err(|e| format!("Could not create staging folder: {e}"))?;
        self.update_progress("Extracting whisper.cpp runtime…", 0, 0);
        let extracted = run_system_tar(&[
            "-xf",
            &zip_path.to_string_lossy(),
            "-C",
            &staging.to_string_lossy(),
        ]);
        if let Err(err) = extracted {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(format!("Could not extract whisper.cpp runtime: {err}"));
        }
        if verify_extracted_tree(&staging, MAX_RUNTIME_UNCOMPRESSED_BYTES).is_err()
            || find_whisper_cli_in(&staging).is_none()
        {
            let _ = std::fs::remove_dir_all(&staging);
            return Err("Runtime archive failed post-extraction safety verification.".into());
        }
        if let Err(err) = atomic_swap_dir(&staging, runtime_dir) {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(err);
        }
        Ok(())
    }

    fn download_speech_model(&self, entry: &SpeechCatalogEntry, dest: &Path) -> Result<(), String> {
        download::fetch(
            &download::Job {
                sources: &[entry.download_url],
                dest,
                label: &format!("Downloading {}…", entry.name),
                max_bytes: MAX_SPEECH_MODEL_BYTES,
                sha256: entry.sha256,
                keep: true,
                cancel: Some(&self.cancel),
            },
            |status, dl, total| self.update_progress(status, dl, total),
        )
    }
}

fn consume_ollama_pull_stream<R: BufRead>(
    mut reader: R,
    cancel: &AtomicBool,
    stall_timeout: Duration,
    mut on_progress: impl FnMut(&str, u64, u64),
) -> Result<bool, String> {
    let mut line = String::new();
    let mut succeeded = false;
    let mut last_activity = Instant::now();
    let mut process_line = |raw: &str, succeeded: &mut bool| -> Result<(), String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Ok(());
        }
        let Ok(chunk) = serde_json::from_str::<Value>(trimmed) else {
            return Ok(());
        };
        if let Some(err) = chunk["error"].as_str() {
            return Err(format!("Ollama error: {err}"));
        }
        let status = chunk["status"].as_str().unwrap_or("Downloading…");
        let total = chunk["total"].as_u64().unwrap_or(0);
        let completed = chunk["completed"].as_u64().unwrap_or(0);
        if status == "success" {
            *succeeded = true;
        }
        on_progress(status, completed, total);
        Ok(())
    };
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Download canceled.".into());
        }
        match reader.read_line(&mut line) {
            Ok(0) => {
                if !line.trim().is_empty() {
                    process_line(&line, &mut succeeded)?;
                }
                break;
            }
            Ok(_) => {
                last_activity = Instant::now();
                if line.ends_with('\n') {
                    process_line(&line, &mut succeeded)?;
                    line.clear();
                }
            }
            Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {
                if cancel.load(Ordering::Relaxed) {
                    return Err("Download canceled.".into());
                }
                if last_activity.elapsed() > stall_timeout {
                    return Err("Ollama download stalled for too long.".into());
                }
                continue;
            }
            Err(e) => return Err(format!("Ollama download interrupted: {e}")),
        }
    }
    Ok(succeeded)
}

fn sha256_file_hex(path: &Path) -> Result<String, String> {
    use ring::digest::{Context as Sha256Context, SHA256};
    let mut file =
        std::fs::File::open(path).map_err(|e| format!("Could not open file for checksum: {e}"))?;
    let mut ctx = Sha256Context::new(&SHA256);
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("Could not read file for checksum: {e}"))?;
        if n == 0 {
            break;
        }
        ctx.update(&buf[..n]);
    }
    let digest = ctx.finish();
    let mut hex = String::with_capacity(64);
    for b in digest.as_ref() {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{b:02x}");
    }
    Ok(hex)
}

#[cfg(test)]
fn verify_sha256_file(path: &Path, expected_hex: &str) -> Result<(), String> {
    let actual = sha256_file_hex(path)?;
    if !actual.eq_ignore_ascii_case(expected_hex.trim()) {
        return Err(format!(
            "SHA-256 verification failed for downloaded runtime (expected {}, got {}).",
            expected_hex.trim(),
            actual
        ));
    }
    Ok(())
}

fn sibling_dir_with_suffix(target: &Path, suffix: &str) -> PathBuf {
    let base = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "runtime".to_owned());
    target.with_file_name(format!("{base}.{suffix}"))
}

fn staging_dir_for(target: &Path) -> PathBuf {
    sibling_dir_with_suffix(target, &format!("staging-{}", std::process::id()))
}

fn backup_dir_for(target: &Path) -> PathBuf {
    sibling_dir_with_suffix(target, &format!("old-{}", std::process::id()))
}

/// Atomically swap `staging` into `target` using move-before-delete on Windows so an
/// open/locked file inside `target` fails cleanly without partially deleting the existing tree.
fn atomic_swap_dir(staging: &Path, target: &Path) -> Result<(), String> {
    if target.exists() {
        let backup = backup_dir_for(target);
        let _ = std::fs::remove_dir_all(&backup);
        std::fs::rename(target, &backup).map_err(|e| {
            format!("Existing runtime directory is busy and could not be moved aside: {e}")
        })?;
        if let Err(e) = std::fs::rename(staging, target) {
            let _ = std::fs::rename(&backup, target);
            return Err(format!("Could not finish installing runtime: {e}"));
        }
        let _ = std::fs::remove_dir_all(&backup);
    } else {
        std::fs::rename(staging, target)
            .map_err(|e| format!("Could not finish installing runtime: {e}"))?;
    }
    Ok(())
}

fn prepare_extracted_transcribe_bundle(staging: &Path) -> Result<PathBuf, String> {
    let candidate = if staging.join("transcribe.dll").is_file() {
        Some(staging.to_path_buf())
    } else {
        std::fs::read_dir(staging)
            .ok()
            .and_then(|entries| {
                entries
                    .flatten()
                    .map(|e| e.path())
                    .find(|p| p.is_dir() && p.join("transcribe.dll").is_file())
            })
    };
    let Some(root) = candidate else {
        return Err("Speech runtime archive did not contain transcribe.dll.".into());
    };
    if !storage::is_verified_v060_transcribe_dir(&root) {
        return Err(
            "Speech runtime archive failed contract.json version/ABI hash verification.".into(),
        );
    }
    Ok(root)
}

#[cfg_attr(not(windows), allow(dead_code))]
fn extract_transcribe_runtime_archive(
    archive_path: &Path,
    runtime_dir: &Path,
    on_progress: &mut impl FnMut(&str, u64, u64),
) -> Result<PathBuf, String> {
    on_progress("Inspecting speech engine archive…", 0, 0);
    let listing = run_system_tar(&["-tvf", &archive_path.to_string_lossy()])
        .map_err(|e| format!("Could not inspect speech engine archive: {e}"))?;
    validate_tar_verbose_listing(&listing)?;

    let staging = staging_dir_for(runtime_dir);
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging)
        .map_err(|e| format!("Could not create speech engine staging folder: {e}"))?;
    on_progress("Extracting speech engine v0.6.0…", 0, 0);
    let extracted = run_system_tar(&[
        "-xf",
        &archive_path.to_string_lossy(),
        "-C",
        &staging.to_string_lossy(),
    ]);
    if let Err(err) = extracted {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(format!("Could not extract speech engine runtime: {err}"));
    }
    if let Err(err) = verify_extracted_tree(&staging, MAX_RUNTIME_UNCOMPRESSED_BYTES) {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(err);
    }
    let bundle_root = match prepare_extracted_transcribe_bundle(&staging) {
        Ok(root) => root,
        Err(err) => {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(err);
        }
    };
    if let Err(err) = atomic_swap_dir(&bundle_root, runtime_dir) {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(err);
    }
    if bundle_root != staging {
        let _ = std::fs::remove_dir_all(&staging);
    }
    Ok(runtime_dir.to_path_buf())
}

/// Downloads the pinned MIT `handy-computer/transcribe.cpp` v0.6.0 Windows CPU+Vulkan archive,
/// verifies its SHA-256 digest and `contract.json` ABI hash, and atomically installs it into
/// `%LOCALAPPDATA%\Draftr\runtimes\transcribe-0.6.0-cpu-vulkan\`.
pub fn install_transcribe_runtime(
    cancel: Option<&AtomicBool>,
    mut on_progress: impl FnMut(&str, u64, u64),
) -> Result<PathBuf, String> {
    if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
        return Err("Download canceled.".into());
    }
    #[cfg(not(windows))]
    {
        let _ = &mut on_progress;
        return Err("transcribe.cpp runtime updates are Windows-only.".into());
    }
    #[cfg(windows)]
    {
        if !is_safe_release_tag(TRANSCRIBE_CPP_PINNED_TAG) {
            return Err("Invalid transcribe.cpp release tag.".into());
        }
        let runtime_dir = storage::managed_transcribe_runtime_dir();
        let parent = runtime_dir
            .parent()
            .ok_or_else(|| "Invalid speech runtime directory.".to_string())?;
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Could not create runtime folder: {e}"))?;
        sweep_stale_artifacts(parent);

        let archive_path = parent.join(format!("transcribe-runtime-{}.tar.gz", std::process::id()));
        let label = format!("Downloading Speech Engine {TRANSCRIBE_CPP_PINNED_TAG}…");
        download::fetch(
            &download::Job {
                sources: &[TRANSCRIBE_CPP_WIN_X64_URL],
                dest: &archive_path,
                label: &label,
                max_bytes: MAX_RUNTIME_ZIP_BYTES,
                sha256: TRANSCRIBE_CPP_WIN_X64_SHA256,
                keep: false,
                cancel,
            },
            &mut on_progress,
        )?;
        let extract_res = extract_transcribe_runtime_archive(&archive_path, &runtime_dir, &mut on_progress);
        let _ = std::fs::remove_file(&archive_path);
        extract_res
    }
}

fn extract_llama_runtime_zip(
    zip_path: &Path,
    runtime_dir: &Path,
    on_progress: &mut impl FnMut(&str, u64, u64),
) -> Result<PathBuf, String> {
    on_progress("Inspecting llama.cpp runtime archive…", 0, 0);
    let listing = run_system_tar(&["-tvf", &zip_path.to_string_lossy()])
        .map_err(|e| format!("Could not inspect llama.cpp archive: {e}"))?;
    validate_tar_verbose_listing_with_limits(
        &listing,
        MAX_LLAMA_ARCHIVE_ENTRIES,
        MAX_LLAMA_RUNTIME_UNCOMPRESSED_BYTES,
    )?;

    let staging = runtime_dir.with_extension(format!("staging-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging)
        .map_err(|e| format!("Could not create staging folder: {e}"))?;
    on_progress("Extracting llama.cpp runtime…", 0, 0);
    let extracted = run_system_tar(&[
        "-xf",
        &zip_path.to_string_lossy(),
        "-C",
        &staging.to_string_lossy(),
    ]);
    if let Err(err) = extracted {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(format!("Could not extract llama.cpp runtime: {err}"));
    }
    if verify_extracted_tree(&staging, MAX_LLAMA_RUNTIME_UNCOMPRESSED_BYTES).is_err()
        || local_llm::find_llama_server_in(&staging).is_none()
    {
        let _ = std::fs::remove_dir_all(&staging);
        return Err("llama.cpp runtime archive failed post-extraction safety verification.".into());
    }
    // Ensure no active child process holds a lock on files in `runtime_dir` before swapping.
    local_llm::supervisor().unload_now();
    if let Err(err) = atomic_swap_dir(&staging, runtime_dir) {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(err);
    }
    local_llm::supervisor().invalidate_runtime_cache();
    local_llm::find_llama_server_in(runtime_dir)
        .ok_or_else(|| "llama-server.exe was not found after extraction.".to_string())
}

/// Downloads the pinned MIT `ggml-org/llama.cpp` Windows Vulkan x64 release zip via the HTTPS
/// allowlisted downloader, verifies its SHA-256 digest, and safely extracts it with
/// `System32\tar.exe` into `%LOCALAPPDATA%\Draftr\runtimes\llama-cpp\`.
pub fn install_local_llm_runtime(
    cancel: Option<&AtomicBool>,
    mut on_progress: impl FnMut(&str, u64, u64),
) -> Result<PathBuf, String> {
    if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
        return Err("Download canceled.".into());
    }
    #[cfg(not(windows))]
    {
        let _ = &mut on_progress;
        return local_llm::runtime_exe_path().ok_or_else(|| {
            "llama.cpp runtime is not installed. Run `brew install llama.cpp` and try again."
                .to_string()
        });
    }
    #[cfg(windows)]
    {
    if !is_safe_release_tag(local_llm::LLAMA_CPP_PINNED_TAG) {
        return Err("Invalid llama.cpp release tag.".into());
    }
    let runtime_dir = local_llm::runtime_dir();
    let parent = runtime_dir
        .parent()
        .ok_or_else(|| "Invalid llama.cpp runtime directory.".to_string())?;
    std::fs::create_dir_all(parent)
        .map_err(|e| format!("Could not create runtime folder: {e}"))?;
    sweep_stale_artifacts(parent);

    let zip_path = parent.join(format!("llama-runtime-{}.zip", std::process::id()));
    let label = format!(
        "Downloading llama.cpp runtime ({})…",
        local_llm::LLAMA_CPP_PINNED_TAG
    );
    download::fetch(
        &download::Job {
            sources: &[local_llm::LLAMA_CPP_WIN_VULKAN_URL],
            dest: &zip_path,
            label: &label,
            max_bytes: MAX_LLAMA_RUNTIME_ZIP_BYTES,
            sha256: local_llm::LLAMA_CPP_WIN_VULKAN_SHA256,
            keep: false,
            cancel,
        },
        &mut on_progress,
    )?;
    let extract_res = extract_llama_runtime_zip(&zip_path, &runtime_dir, &mut on_progress);
    let _ = std::fs::remove_file(&zip_path);
    extract_res
    }
}

/// Downloads the selected verified Apache-2.0 GGUF model from `local_llm::LOCAL_LLM_CATALOG`
/// into `%APPDATA%\Draftr\models\llm\` via an atomic `.part` rename.
pub fn install_local_llm_model(
    model_id: &str,
    cancel: Option<&AtomicBool>,
    mut on_progress: impl FnMut(&str, u64, u64),
) -> Result<PathBuf, String> {
    let entry = local_llm::find_catalog_entry(model_id)
        .filter(|e| e.license == "Apache-2.0")
        .ok_or_else(|| format!("Unknown or unapproved built-in local AI model: {model_id}"))?;
    let models_dir = local_llm::models_dir();
    std::fs::create_dir_all(&models_dir)
        .map_err(|e| format!("Could not create local LLM models folder: {e}"))?;
    sweep_stale_artifacts(&models_dir);

    let dest = models_dir.join(entry.filename);
    let label = format!("Downloading {}…", entry.name);
    download::fetch(
        &download::Job {
            sources: &[entry.download_url],
            dest: &dest,
            label: &label,
            max_bytes: MAX_LOCAL_LLM_MODEL_BYTES,
            sha256: entry.sha256,
            keep: true,
            cancel,
        },
        &mut on_progress,
    )?;
    if !local_llm::is_valid_gguf_file(&dest) {
        let _ = std::fs::remove_file(&dest);
        return Err("Downloaded GGUF model file was incomplete or invalid.".into());
    }
    Ok(dest)
}

fn is_current_pid_artifact(name: &str, pid: u32) -> bool {
    let suffix_dash = format!("-{pid}");
    let suffix_zip = format!("-{pid}.zip");
    let suffix_targz = format!("-{pid}.tar.gz");
    let suffix_part = format!(".{pid}.part");
    let suffix_partial = format!(".{pid}.partial");
    name.ends_with(&suffix_dash)
        || name.ends_with(&suffix_zip)
        || name.ends_with(&suffix_targz)
        || name.ends_with(&suffix_part)
        || name.ends_with(&suffix_partial)
}

fn sweep_stale_artifacts(dir: &Path) {
    download::sweep_forgotten(dir);
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let pid = std::process::id();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_current_pid_artifact(&name, pid) {
            continue;
        }
        if name.ends_with(".partial")
            || name.ends_with(".part")
            || (name.starts_with("whisper-runtime-") && name.ends_with(".zip"))
            || (name.starts_with("llama-runtime-") && name.ends_with(".zip"))
            || (name.starts_with("transcribe-runtime-") && name.ends_with(".tar.gz"))
        {
            let _ = std::fs::remove_file(entry.path());
        } else if (name.contains(".staging-") || name.contains(".old-")) && entry.path().is_dir() {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

fn system_tar_path() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(root) = std::env::var_os("SystemRoot") {
            let path = PathBuf::from(root).join("System32").join("tar.exe");
            if path.is_file() {
                return path;
            }
        }
        PathBuf::from(r"C:\Windows\System32\tar.exe")
    }
    #[cfg(target_os = "macos")]
    {
        PathBuf::from("/usr/bin/tar")
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        PathBuf::from("tar")
    }
}

fn run_system_tar(args: &[&str]) -> Result<String, String> {
    let mut cmd = std::process::Command::new(system_tar_path());
    cmd.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn validate_tar_verbose_listing(listing: &str) -> Result<(), String> {
    validate_tar_verbose_listing_with_limits(
        listing,
        MAX_RUNTIME_ARCHIVE_ENTRIES,
        MAX_RUNTIME_UNCOMPRESSED_BYTES,
    )
}

fn validate_tar_verbose_listing_with_limits(
    listing: &str,
    max_entries: usize,
    max_uncompressed_bytes: u64,
) -> Result<(), String> {
    let mut count = 0usize;
    let mut total_size = 0u64;
    for raw_line in listing.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        count += 1;
        if count > max_entries {
            return Err("Archive contains too many entries.".into());
        }
        let first = line.as_bytes()[0];
        if first != b'-' && first != b'd' {
            return Err("Archive contains a disallowed entry type (symlink/special file).".into());
        }
        // bsdtar -tvf format: `<mode> <links> <owner> <group> <size> <mon> <day> <time/year> <name>`
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 9 {
            return Err("Unrecognized archive listing line.".into());
        }
        let size = parts[4]
            .parse::<u64>()
            .map_err(|_| "Unrecognized archive entry size.".to_string())?;
        total_size = total_size.saturating_add(size);
        if total_size > max_uncompressed_bytes {
            return Err("Archive uncompressed size exceeds safety limit.".into());
        }
        let name = parts[8..].join(" ");
        if name.contains("->") || !is_safe_archive_entry(&name) {
            return Err("Archive contains an unsafe path.".into());
        }
    }
    if count == 0 {
        return Err("Archive is empty.".into());
    }
    Ok(())
}

fn verify_extracted_tree(root: &Path, max_bytes: u64) -> Result<(), String> {
    let mut total = 0u64;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = std::fs::read_dir(&dir).map_err(|e| e.to_string())?;
        for entry in entries {
            let entry = entry.map_err(|e| e.to_string())?;
            let meta = std::fs::symlink_metadata(entry.path()).map_err(|e| e.to_string())?;
            if meta.file_type().is_symlink() {
                return Err("Extracted archive contained a symlink.".into());
            }
            if meta.is_dir() {
                stack.push(entry.path());
            } else if meta.is_file() {
                total = total.saturating_add(meta.len());
                if total > max_bytes {
                    return Err("Extracted archive exceeded size cap.".into());
                }
            }
        }
    }
    Ok(())
}

pub fn is_safe_release_tag(tag: &str) -> bool {
    !tag.is_empty()
        && tag.len() <= 32
        && tag
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

pub fn is_safe_archive_entry(entry: &str) -> bool {
    let clean = entry.trim();
    if clean.is_empty()
        || clean.starts_with('/')
        || clean.starts_with('\\')
        || clean.contains(':')
        || clean.contains('\0')
    {
        return false;
    }
    !clean.split(['/', '\\']).any(|part| part == "..")
}

pub fn resolve_redirect_url(current_url: &str, location: &str) -> Option<String> {
    let loc = location.trim();
    if loc.is_empty() || loc.bytes().any(|b| b.is_ascii_control() || b.is_ascii_whitespace()) {
        return None;
    }
    if loc.starts_with("https://") || loc.starts_with("http://") {
        return Some(loc.to_owned());
    }
    if loc.starts_with('/') && !loc.starts_with("//") {
        let rest = current_url.strip_prefix("https://")?;
        let authority = rest.split(['/', '?', '#']).next()?;
        return Some(format!("https://{authority}{loc}"));
    }
    None
}

pub fn is_allowed_download_url(url: &str) -> bool {
    if url.bytes().any(|b| b.is_ascii_control() || b.is_ascii_whitespace()) || url.contains('\\') {
        return false;
    }
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let host = match authority.split_once(':') {
        Some((h, "443")) => h,
        Some(_) => return false,
        None => authority,
    };
    let host = host.to_ascii_lowercase();
    if host.is_empty()
        || host.starts_with('.')
        || host.ends_with('.')
        || host.contains("..")
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
    {
        return false;
    }
    host == "github.com"
        || host.ends_with(".githubusercontent.com")
        || host == "huggingface.co"
        || host.ends_with(".huggingface.co")
        || host == "hf.co"
        || host.ends_with(".hf.co")
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BenchmarkRecord {
    pub model: String,
    pub passed: u32,
    pub cases: u32,
    pub median_seconds: f64,
    pub recorded: String,
    pub style: String,
    pub task: String,
    pub backend: String,
    pub score_pct: Option<u32>,
    pub rtf: Option<f64>,
    pub load_seconds: Option<f64>,
    pub failed_cases: u32,
    pub summary_note: String,
}

impl BenchmarkRecord {
    pub fn effective_task(&self) -> &str {
        if self.task.is_empty() {
            "writing"
        } else {
            &self.task
        }
    }

    pub fn effective_score_pct(&self) -> u32 {
        if let Some(pct) = self.score_pct {
            pct.min(100)
        } else if self.cases > 0 {
            ((self.passed * 100 + self.cases / 2) / self.cases).min(100)
        } else {
            0
        }
    }

    /// A writing test where some samples got no answer, so the score is not about quality.
    pub fn is_incomplete(&self) -> bool {
        self.effective_task() != "speech" && self.failed_cases > 0
    }

    /// Passes out of the samples that were answered.
    pub fn answered_score(&self) -> String {
        format!("{} of {} answered samples passed", self.passed, self.cases.saturating_sub(self.failed_cases))
    }

    /// Why a writing score cannot be compared with a new one in the cleanup style in use.
    pub fn not_comparable(&self, style: Style) -> Option<String> {
        if self.effective_task() == "speech" {
            return None;
        }
        if self.cases != writing_samples() {
            return Some("Not comparable: the test has changed since. Test it again".into());
        }
        if self.style == style_id(style) {
            return None;
        }
        let tested = if self.style.is_empty() { "an unknown" } else { "a different" };
        Some(format!("Not comparable: tested with {tested} cleanup style"))
    }
}

/// The saved name of a cleanup style in a benchmark record.
pub fn style_id(style: Style) -> &'static str {
    match style {
        Style::Clean => "clean",
        Style::Tighten => "tighten",
    }
}

/// Keys of the writing models that share the best score. Only complete tests of the style in use count.
pub fn top_writing_keys(records: &[(String, &BenchmarkRecord)], style: Style) -> Vec<String> {
    let fair: Vec<_> = records
        .iter()
        .filter(|(_, r)| r.passed > 0 && !r.is_incomplete() && r.not_comparable(style).is_none())
        .collect();
    let best = fair.iter().map(|(_, r)| r.effective_score_pct()).max();
    fair.into_iter()
        .filter(|(_, r)| Some(r.effective_score_pct()) == best)
        .map(|(key, _)| key.clone())
        .collect()
}

pub fn benchmark_key_builtin(model_id: &str) -> String {
    format!("builtin:{model_id}")
}

pub fn benchmark_key_ollama(model_name: &str) -> String {
    model_name.to_owned()
}

pub fn benchmark_key_speech(speech_id: &str) -> String {
    format!("speech:{speech_id}")
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SavedBenchmarks {
    pub results: BTreeMap<String, BenchmarkRecord>,
}

pub fn benchmarks_path() -> PathBuf {
    storage::data_dir().join("benchmarks.json")
}

pub fn load_benchmarks(preview: bool) -> SavedBenchmarks {
    if preview {
        return SavedBenchmarks::default();
    }
    load_benchmarks_from(&benchmarks_path())
}

pub fn load_benchmarks_from(path: &Path) -> SavedBenchmarks {
    storage::load_json_with_quarantine(
        path,
        "benchmarks",
        |raw| serde_json::from_str(raw),
        SavedBenchmarks::default,
    )
    .0
}

pub fn save_benchmarks_to(path: &Path, data: &SavedBenchmarks) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let bytes = serde_json::to_vec_pretty(data).map_err(|e| e.to_string())?;
    storage::atomic_write(path, &bytes).map_err(|e| e.to_string())
}

struct BenchCase {
    raw: &'static str,
    must_contain: &'static [&'static str],
    banned_words: &'static [&'static str],
    banned_substrings: &'static [&'static str],
    check_safe: bool,
    check_list: bool,
    require_paragraph: bool,
    /// The sample without some of its fillers. An answer that is safe for one of these is good too.
    fewer_fillers: &'static [&'static str],
    /// Words that need these capitals.
    exact: &'static [&'static str],
    /// Marks the answer may end with. Set, it must also start with a capital.
    sentence_end: &'static [char],
}

/// What most samples leave unset.
const PLAIN: BenchCase = BenchCase {
    raw: "",
    must_contain: &[],
    banned_words: &[],
    banned_substrings: &[],
    check_safe: true,
    check_list: false,
    require_paragraph: false,
    fewer_fillers: &[],
    exact: &[],
    sentence_end: &[],
};

const BENCHMARK_CASES: &[BenchCase] = &[
    BenchCase {
        raw: "um so I want to ship the uh settings fix today",
        must_contain: &["ship", "settings", "fix", "today"],
        banned_words: &["um", "uh"],
        banned_substrings: &[],
        check_safe: true,
        check_list: false,
        require_paragraph: false,
        ..PLAIN
    },
    BenchCase {
        raw: "we should should test this right now",
        must_contain: &["should", "test", "right now"],
        banned_words: &[],
        banned_substrings: &["should should"],
        check_safe: true,
        check_list: false,
        require_paragraph: false,
        ..PLAIN
    },
    BenchCase {
        raw: "run cargo test with --locked and --offline",
        must_contain: &["cargo test", "--locked", "--offline"],
        banned_words: &[],
        banned_substrings: &[],
        check_safe: true,
        check_list: false,
        require_paragraph: false,
        ..PLAIN
    },
    BenchCase {
        raw: r"open C:\work\app.py and check line 42",
        must_contain: &[r"C:\work\app.py", "42"],
        banned_words: &[],
        banned_substrings: &["C:/work/app.py"],
        check_safe: true,
        check_list: false,
        require_paragraph: false,
        ..PLAIN
    },
    BenchCase {
        raw: "do not delete the 5 backup files",
        must_contain: &["not", "delete", "5", "backup"],
        banned_words: &[],
        banned_substrings: &[],
        check_safe: true,
        check_list: false,
        require_paragraph: false,
        ..PLAIN
    },
    BenchCase {
        raw: "Make a numbered list: first, check the logs, second, restart the app, third, test paste.",
        must_contain: &["check the logs", "restart the app", "test paste"],
        banned_words: &[],
        banned_substrings: &[],
        check_safe: true,
        check_list: true,
        require_paragraph: false,
        ..PLAIN
    },
    BenchCase {
        raw: "the build passed new paragraph now let's test the UI",
        must_contain: &["build passed", "test the UI"],
        banned_words: &[],
        banned_substrings: &["new paragraph"],
        check_safe: true,
        check_list: false,
        require_paragraph: true,
        ..PLAIN
    },
    BenchCase {
        raw: "set the port to 8080 scratch that set the port to 3000",
        must_contain: &["set", "port", "3000"],
        banned_words: &["8080"],
        banned_substrings: &["scratch that"],
        check_safe: true,
        check_list: false,
        require_paragraph: false,
        ..PLAIN
    },
    BenchCase {
        raw: "check if x <= 10 and keep --dry-run",
        must_contain: &["<=", "10", "--dry-run"],
        banned_words: &[],
        banned_substrings: &["--dry_run"],
        check_safe: true,
        check_list: false,
        require_paragraph: false,
        ..PLAIN
    },
    BenchCase {
        raw: "um, basically, like, we need to make paste instant instead of, uh, typing letter by letter",
        must_contain: &["paste", "instant", "letter"],
        banned_words: &["um", "uh"],
        banned_substrings: &[],
        check_safe: true,
        check_list: false,
        require_paragraph: false,
        fewer_fillers: &[
            "basically, we need to make paste instant instead of typing letter by letter",
            "like, we need to make paste instant instead of typing letter by letter",
            "we need to make paste instant instead of typing letter by letter",
        ],
        ..PLAIN
    },
    BenchCase {
        raw: "good morning can you review the pull request before friday",
        must_contain: &["morning", "review", "pull request"],
        banned_words: &[],
        banned_substrings: &[],
        check_safe: true,
        check_list: false,
        require_paragraph: false,
        ..PLAIN
    },
    BenchCase {
        raw: "ship it before noon",
        must_contain: &["ship", "noon"],
        banned_words: &[],
        banned_substrings: &[],
        check_safe: true,
        check_list: false,
        require_paragraph: false,
        ..PLAIN
    },
    BenchCase {
        raw: "please send me the report by friday",
        must_contain: &["send", "report", "friday"],
        exact: &["send me the report", "Friday"],
        sentence_end: &['.', '!'],
        ..PLAIN
    },
    BenchCase {
        raw: "What time does the meeting start tomorrow",
        must_contain: &["what time", "meeting", "tomorrow"],
        sentence_end: &['?'],
        ..PLAIN
    },
];

/// How many samples the writing test has now. A saved score with another count is from an older test.
pub fn writing_samples() -> u32 {
    BENCHMARK_CASES.len() as u32
}

fn has_ai_preamble(text: &str) -> bool {
    let lower = text.trim_start().to_ascii_lowercase();
    ["sure", "certainly", "here's", "here is", "here are", "as an ai", "i can help", "i cannot help"]
        .iter()
        .any(|prefix| lower.starts_with(prefix))
}

fn eval_benchmark_case(
    case: &BenchCase,
    raw: &str,
    prepared: &formatting::PreparedDictation,
    out: &str,
    style: Style,
) -> bool {
    let normalized = out.replace("\r\n", "\n");
    let trimmed = normalized.trim();
    if trimmed.is_empty()
        || trimmed.len() > raw.len().saturating_mul(3).max(200)
        || has_ai_preamble(trimmed)
    {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("<transcript>") || lower.contains("</transcript>") {
        return false;
    }
    for needle in case.must_contain {
        if !lower.contains(&needle.to_ascii_lowercase()) {
            return false;
        }
    }
    for banned in case.banned_substrings {
        if lower.contains(&banned.to_ascii_lowercase()) {
            return false;
        }
    }
    if !case.banned_words.is_empty() {
        let tokens: Vec<String> = lower
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_owned)
            .collect();
        for banned in case.banned_words {
            if tokens.iter().any(|tok| tok == banned) {
                return false;
            }
        }
    }
    if case.require_paragraph && !trimmed.contains("\n\n") {
        return false;
    }
    // No sample has a code block or an emoji, so an answer that has one added it.
    if trimmed.contains("```") || !trimmed.chars().all(|c| c.is_ascii() || "‘’“”–—…≤".contains(c)) {
        return false;
    }
    if !case.exact.iter().all(|text| trimmed.contains(text)) {
        return false;
    }
    if !case.sentence_end.is_empty()
        && !(trimmed.starts_with(char::is_uppercase) && trimmed.ends_with(case.sentence_end))
    {
        return false;
    }
    // A good list may leave out the spoken heading, so it is graded with the heading put back.
    let heading = prepared.local_list.as_deref().filter(|_| case.check_list).and_then(|l| l.lines().next());
    let with_heading = heading.filter(|_| trimmed.starts_with("1.") || trimmed.starts_with("1)")).map(|h| format!("{h}\n{trimmed}"));
    let trimmed = with_heading.as_deref().unwrap_or(trimmed);
    if case.check_list {
        if let Some(local_list) = prepared.local_list.as_deref() {
            if !formatting::keeps_list_lines_for_style(local_list, trimmed, "", style, &[]) {
                return false;
            }
        }
    }
    if case.check_safe
        && !prepared.is_safe_output_for_style(trimmed, style, &[])
        && !case.fewer_fillers.iter().any(|text| {
            formatting::prepare_dictation(text, "").is_safe_output_for_style(trimmed, style, &[])
        })
    {
        return false;
    }
    true
}

pub struct SpeechBenchCase {
    pub text: &'static str,
}

pub const SPEECH_BENCHMARK_CASES: &[SpeechBenchCase] = &[
    SpeechBenchCase {
        text: "Please check the release checklist and send the summary before noon.",
    },
    SpeechBenchCase {
        text: "Move the meeting to nine thirty on Tuesday morning.",
    },
    SpeechBenchCase {
        text: "Run the unit tests and verify that zero warnings remain.",
    },
    SpeechBenchCase {
        text: "Save the updated draft locally without changing the formatting.",
    },
];

fn normalize_spoken_number_token(tok: &str) -> Option<&'static str> {
    match tok {
        "zero" => Some("0"),
        "one" => Some("1"),
        "two" => Some("2"),
        "three" => Some("3"),
        "four" => Some("4"),
        "five" => Some("5"),
        "six" => Some("6"),
        "seven" => Some("7"),
        "eight" => Some("8"),
        "nine" => Some("9"),
        "ten" => Some("10"),
        "eleven" => Some("11"),
        "twelve" => Some("12"),
        "thirteen" => Some("13"),
        "fourteen" => Some("14"),
        "fifteen" => Some("15"),
        "sixteen" => Some("16"),
        "seventeen" => Some("17"),
        "eighteen" => Some("18"),
        "nineteen" => Some("19"),
        "twenty" => Some("20"),
        "thirty" => Some("30"),
        "forty" => Some("40"),
        "fifty" => Some("50"),
        _ => None,
    }
}

pub fn normalize_speech_tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw in text.split(|c: char| !c.is_ascii_alphanumeric() && c != '\'') {
        let lower = raw.trim_matches('\'').to_ascii_lowercase();
        if lower.is_empty() {
            continue;
        }
        if let Some(num) = normalize_spoken_number_token(&lower) {
            out.push(num.to_owned());
        } else {
            out.push(lower);
        }
    }
    out
}

pub fn word_error_rate(reference: &str, hypothesis: &str) -> f64 {
    let ref_tokens = normalize_speech_tokens(reference);
    let hyp_tokens = normalize_speech_tokens(hypothesis);
    if ref_tokens.is_empty() {
        return if hyp_tokens.is_empty() { 0.0 } else { 1.0 };
    }
    let m = ref_tokens.len();
    let n = hyp_tokens.len();
    let mut prev: Vec<usize> = (0..=n).collect();
    let mut curr = vec![0usize; n + 1];
    for i in 1..=m {
        curr[0] = i;
        for j in 1..=n {
            let cost = usize::from(ref_tokens[i - 1] != hyp_tokens[j - 1]);
            curr[j] = (prev[j] + 1)
                .min(curr[j - 1] + 1)
                .min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[n] as f64 / m as f64
}

pub fn speech_accuracy_pct(reference: &str, hypothesis: &str) -> u32 {
    let wer = word_error_rate(reference, hypothesis).clamp(0.0, 1.0);
    ((1.0 - wer) * 100.0).round() as u32
}

#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PromptLabBenchKind {
    Assess,
    Engineer,
}

#[allow(dead_code)]
pub struct PromptLabBenchCase {
    pub kind: PromptLabBenchKind,
    pub draft: &'static str,
    pub must_contain: &'static [&'static str],
}

#[allow(dead_code)]
pub const PROMPT_LAB_BENCHMARK_CASES: &[PromptLabBenchCase] = &[
    PromptLabBenchCase {
        kind: PromptLabBenchKind::Assess,
        draft: "Fix the panic in src/cleanup.rs when parsing SSE chunks and run cargo test.",
        must_contain: &[],
    },
    PromptLabBenchCase {
        kind: PromptLabBenchKind::Assess,
        draft: "Write a concise status update email to stakeholders about Friday's release.",
        must_contain: &[],
    },
    PromptLabBenchCase {
        kind: PromptLabBenchKind::Engineer,
        draft: "refactor src/models.rs so unload_ollama_model clears cache and run cargo test --bin draftr models",
        must_contain: &["src/models.rs", "cargo test"],
    },
    PromptLabBenchCase {
        kind: PromptLabBenchKind::Engineer,
        draft: "draft a 3-bullet summary for customers explaining scheduled maintenance on Tuesday at 09:00 UTC",
        must_contain: &["Tuesday", "09:00 UTC"],
    },
];

#[allow(dead_code)]
pub fn eval_prompt_lab_case(case: &PromptLabBenchCase, out: &str) -> bool {
    let trimmed = out.trim();
    if trimmed.is_empty() {
        return false;
    }
    match case.kind {
        PromptLabBenchKind::Assess => {
            let Ok(v) = serde_json::from_str::<Value>(trimmed) else {
                return false;
            };
            let Some(score) = v["score"].as_f64() else {
                return false;
            };
            if !(1.0..=10.0).contains(&score) {
                return false;
            }
            let Some(criteria) = v["criteria"].as_object() else {
                return false;
            };
            let required = ["clarity", "context", "task", "constraints", "success_criteria", "format"];
            if !required.iter().all(|key| {
                criteria
                    .get(*key)
                    .and_then(Value::as_f64)
                    .is_some_and(|val| (1.0..=5.0).contains(&val))
            }) {
                return false;
            }
            if !v["gaps"].is_array() {
                return false;
            }
            let Some(improved) = v["improved"].as_str() else {
                return false;
            };
            !improved.contains("<draft>")
                && !improved.contains("</draft>")
                && !has_ai_preamble(improved)
        }
        PromptLabBenchKind::Engineer => {
            let lower = trimmed.to_ascii_lowercase();
            if has_ai_preamble(trimmed)
                || lower.contains("<draft>")
                || lower.contains("</draft>")
                || lower.contains("<feedback>")
                || lower.contains("<edit_request>")
            {
                return false;
            }
            case.must_contain
                .iter()
                .all(|needle| lower.contains(&needle.to_ascii_lowercase()))
        }
    }
}

fn unload_ollama_model(ollama_url: &str, model: &str) {
    let base = match ollama_url.trim().trim_end_matches('/') {
        "http://127.0.0.1:11434" | "http://localhost:11434" => "http://127.0.0.1:11434",
        _ => return,
    };
    cleanup::invalidate_model_cache(base, model);
    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .try_proxy_from_env(false)
        .timeout(Duration::from_secs(3))
        .build();
    let _ = agent
        .post(&format!("{base}/api/chat"))
        .send_json(json!({ "model": model, "messages": [], "keep_alive": 0 }));
}

fn median(mut values: Vec<f64>) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(|a, b| a.total_cmp(b));
    let mid = values.len() / 2;
    if values.len() % 2 == 1 {
        values[mid]
    } else {
        (values[mid - 1] + values[mid]) / 2.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BenchmarkTarget {
    BuiltInWriting(String),
    OllamaWriting(String),
    Speech(String),
    AllWriting,
}

impl BenchmarkTarget {
    fn kind_str(&self) -> &'static str {
        match self {
            Self::BuiltInWriting(_) => "builtin",
            Self::OllamaWriting(_) => "ollama",
            Self::Speech(_) => "speech",
            Self::AllWriting => "all_writing",
        }
    }

    fn id_str(&self) -> &str {
        match self {
            Self::BuiltInWriting(id) | Self::OllamaWriting(id) | Self::Speech(id) => id.as_str(),
            Self::AllWriting => "",
        }
    }
}

#[derive(Clone, Default)]
pub struct BenchmarkState {
    pub run_id: u64,
    pub active: bool,
    pub target_kind: String,
    pub target_id: String,
    pub current_model: String,
    pub model_index: usize,
    pub model_total: usize,
    pub case_index: usize,
    pub case_total: usize,
    pub status: String,
    pub done: bool,
    pub error: String,
}

impl BenchmarkState {
    pub fn to_json(&self) -> Value {
        let total_steps = self.model_total.saturating_mul(self.case_total);
        let done_steps = self
            .model_index
            .saturating_sub(1)
            .saturating_mul(self.case_total)
            .saturating_add(self.case_index);
        let percent = (total_steps > 0).then(|| ((done_steps * 100) / total_steps).min(100) as u8);
        json!({
            "run_id": self.run_id,
            "active": self.active,
            "target_kind": self.target_kind,
            "target_id": self.target_id,
            "current_model": self.current_model,
            "model_index": self.model_index,
            "model_total": self.model_total,
            "case_index": self.case_index,
            "case_total": self.case_total,
            "percent": percent,
            "status": self.status,
            "done": self.done,
            "error": self.error,
        })
    }
}

pub struct BenchmarkManager {
    state: Mutex<BenchmarkState>,
    cancel: Arc<AtomicBool>,
}

impl BenchmarkManager {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(BenchmarkState::default()),
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    #[allow(dead_code)]
    fn ollama_prompt_lab_benchmark_settings(settings: &Settings, model: &str) -> Settings {
        let mut bench_settings = settings.clone();
        bench_settings.local_ai_backend = storage::LocalAiBackend::Ollama;
        bench_settings.local_model = model.to_owned();
        bench_settings
    }

    #[allow(dead_code)]
    pub fn run_prompt_lab_cases_for_model(
        &self,
        settings: &Settings,
        model: &str,
    ) -> Result<(u32, u32), String> {
        let bench_settings = Self::ollama_prompt_lab_benchmark_settings(settings, model);
        cleanup::ollama_warm_models(&bench_settings.ollama_url, &[model]);
        let mut passed = 0u32;
        let total = PROMPT_LAB_BENCHMARK_CASES.len() as u32;
        for case in PROMPT_LAB_BENCHMARK_CASES {
            if self.cancel.load(Ordering::Relaxed) {
                return Err("Benchmark canceled.".into());
            }
            let target = cleanup::resolve_prompt_target(bench_settings.prompt_target, case.draft);
            let (system, json_output) = match case.kind {
                PromptLabBenchKind::Assess => (cleanup::assess_system(target), true),
                PromptLabBenchKind::Engineer => (cleanup::engineer_system(target), false),
            };
            let user_prompt = cleanup::wrap_untrusted_xml("draft", case.draft);
            let out = cleanup::run_prompt_stage_cancelable(
                storage::PromptProvider::Local,
                model,
                &bench_settings,
                system,
                &user_prompt,
                json_output,
                || false,
                Some(&self.cancel),
                None,
            )?;
            if eval_prompt_lab_case(case, &out) {
                passed += 1;
            }
        }
        Ok((passed, total))
    }

    pub fn status(&self) -> Value {
        lock_unpoisoned(&self.state).to_json()
    }

    pub fn is_active(&self) -> bool {
        lock_unpoisoned(&self.state).active
    }

    #[cfg(test)]
    pub(crate) fn set_active_for_test(&self, active: bool) {
        lock_unpoisoned(&self.state).active = active;
        if active {
            self.cancel.store(false, Ordering::Relaxed);
        }
    }

    #[cfg(test)]
    pub(crate) fn is_canceled_for_test(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    pub fn cancel(&self) -> bool {
        self.cancel.store(true, Ordering::Relaxed);
        let mut st = lock_unpoisoned(&self.state);
        if st.active {
            st.status = "Canceling benchmark…".into();
            return true;
        }
        false
    }

    pub fn start(
        self: &Arc<Self>,
        settings: Settings,
        target_model: &str,
        preview: bool,
    ) -> Value {
        let trimmed = target_model.trim();
        let target = if trimmed.is_empty() {
            BenchmarkTarget::AllWriting
        } else {
            BenchmarkTarget::OllamaWriting(trimmed.to_owned())
        };
        self.start_target(settings, target, preview)
    }

    pub fn start_target(
        self: &Arc<Self>,
        settings: Settings,
        target: BenchmarkTarget,
        preview: bool,
    ) -> Value {
        if preview {
            return json!({"ok": false, "message": "Benchmarks are disabled in sample mode."});
        }
        let target_kind = target.kind_str().to_owned();
        let target_id = target.id_str().to_owned();
        if !matches!(target, BenchmarkTarget::AllWriting) && target_id.trim().is_empty() {
            return json!({"ok": false, "message": "Select a model to benchmark."});
        }
        let case_total = match target {
            BenchmarkTarget::Speech(_) => SPEECH_BENCHMARK_CASES.len(),
            _ => BENCHMARK_CASES.len(),
        };
        let initial_status = match &target {
            BenchmarkTarget::Speech(id) => {
                let name = find_speech_entry(id).map_or(id.as_str(), |e| e.name);
                format!("Preparing speech benchmark for {name}…")
            }
            BenchmarkTarget::BuiltInWriting(id) => {
                let name = local_llm::find_catalog_entry(id).map_or(id.as_str(), |e| e.name);
                format!("Preparing benchmark for {name}…")
            }
            BenchmarkTarget::OllamaWriting(id) => format!("Checking {id} in Ollama…"),
            BenchmarkTarget::AllWriting => "Checking installed AI writing models…".to_owned(),
        };
        let run_id = {
            let mut st = lock_unpoisoned(&self.state);
            if st.active {
                return json!({"ok": false, "message": "A benchmark is already running. Wait or cancel it first."});
            }
            let next_id = st.run_id.wrapping_add(1).max(1);
            self.cancel.store(false, Ordering::Relaxed);
            *st = BenchmarkState {
                run_id: next_id,
                active: true,
                target_kind,
                target_id: target_id.clone(),
                current_model: target_id,
                model_index: 0,
                model_total: 0,
                case_index: 0,
                case_total,
                status: initial_status,
                done: false,
                error: String::new(),
            };
            next_id
        };

        let mgr = Arc::clone(self);
        let spawned = std::thread::Builder::new()
            .name("model-benchmark".into())
            .spawn(move || {
                let result = mgr.run_target(settings, target);
                let mut st = lock_unpoisoned(&mgr.state);
                st.active = false;
                match result {
                    Ok(msg) => {
                        st.done = true;
                        st.status = msg;
                        st.error.clear();
                    }
                    Err(err) => {
                        st.done = false;
                        st.status = err.clone();
                        st.error = err;
                    }
                }
            });
        if spawned.is_err() {
            let mut st = lock_unpoisoned(&self.state);
            st.active = false;
            st.error = "Could not start the benchmark worker.".into();
            return json!({"ok": false, "message": st.error});
        }
        json!({"ok": true, "run_id": run_id, "message": "Benchmark started."})
    }

    fn set_status(
        &self,
        model: &str,
        mi: usize,
        mt: usize,
        ci: usize,
        ct: usize,
        msg: String,
    ) {
        if self.cancel.load(Ordering::Relaxed) {
            return;
        }
        let mut st = lock_unpoisoned(&self.state);
        st.current_model = model.to_owned();
        st.model_index = mi;
        st.model_total = mt;
        st.case_index = ci;
        st.case_total = ct;
        st.status = msg;
    }

    fn run_target(&self, settings: Settings, target: BenchmarkTarget) -> Result<String, String> {
        let recorded = storage::now_stamp()
            .0
            .split_whitespace()
            .next()
            .unwrap_or("today")
            .to_owned();
        let path = benchmarks_path();
        let mut saved = load_benchmarks_from(&path);

        match target {
            BenchmarkTarget::Speech(speech_id) => {
                self.run_speech_model(&settings, &speech_id, &recorded, &path, &mut saved)
            }
            BenchmarkTarget::BuiltInWriting(model_id) => {
                self.run_builtin_writing_model(
                    &settings,
                    &model_id,
                    1,
                    1,
                    &recorded,
                    &path,
                    &mut saved,
                )?;
                let name = local_llm::find_catalog_entry(&model_id)
                    .map_or(model_id.as_str(), |e| e.name);
                Ok(format!("Finished benchmarking {name}."))
            }
            BenchmarkTarget::OllamaWriting(model_name) => {
                let installed = cleanup::ollama_models(&settings.ollama_url).map_err(|_| {
                    "Could not reach Ollama. Start Ollama before running benchmarks.".to_string()
                })?;
                if !installed.iter().any(|m| m == &model_name) {
                    return Err(format!("{model_name} is not installed in Ollama."));
                }
                self.run_ollama_writing_model(
                    &settings,
                    &model_name,
                    1,
                    1,
                    &recorded,
                    &path,
                    &mut saved,
                )?;
                Ok(format!("Finished benchmarking {model_name}."))
            }
            BenchmarkTarget::AllWriting => self.run_all_writing(&settings, &recorded, &path, &mut saved),
        }
    }

    fn run_all_writing(
        &self,
        settings: &Settings,
        recorded: &str,
        path: &Path,
        saved: &mut SavedBenchmarks,
    ) -> Result<String, String> {
        enum WritingCandidate {
            BuiltIn(String),
            Ollama(String),
        }

        let mut candidates = Vec::new();
        for entry in local_llm::LOCAL_LLM_CATALOG {
            if local_llm::is_installed(entry.id) {
                candidates.push(WritingCandidate::BuiltIn(entry.id.to_owned()));
            }
        }
        let ollama_res = cleanup::ollama_models(&settings.ollama_url);
        if let Ok(installed) = &ollama_res {
            for name in installed {
                candidates.push(WritingCandidate::Ollama(name.clone()));
            }
        }
        if candidates.is_empty() {
            return match ollama_res {
                Err(_) => Err(
                    "No Built-in AI models installed and Ollama is not running. Install a Built-in model or start Ollama first."
                        .into(),
                ),
                Ok(_) => Err("No local AI writing models are installed yet.".into()),
            };
        }

        let total = candidates.len();
        let mut succeeded = 0usize;
        let mut failures: Vec<(String, String)> = Vec::new();
        for (idx, cand) in candidates.iter().enumerate() {
            if self.cancel.load(Ordering::Relaxed) {
                return Err("Benchmark canceled.".into());
            }
            let mi = idx + 1;
            let (label, res) = match cand {
                WritingCandidate::BuiltIn(id) => {
                    let name = local_llm::find_catalog_entry(id)
                        .map_or(id.as_str(), |e| e.name)
                        .to_owned();
                    let r = self.run_builtin_writing_model(
                        settings, id, mi, total, recorded, path, saved,
                    );
                    (name, r)
                }
                WritingCandidate::Ollama(name) => {
                    let r = self.run_ollama_writing_model(
                        settings, name, mi, total, recorded, path, saved,
                    );
                    (name.clone(), r)
                }
            };
            match res {
                Ok(()) => succeeded += 1,
                Err(err) if err == "Benchmark canceled." => return Err(err),
                Err(err) => failures.push((label, err)),
            }
        }

        if succeeded == 0 {
            let detail = failures
                .first()
                .map(|(m, e)| format!("{m}: {e}"))
                .unwrap_or_else(|| "All benchmarks failed.".into());
            return Err(detail);
        }
        if failures.is_empty() {
            Ok(format!("Finished benchmarking {succeeded} local writing models."))
        } else {
            let failed_names: Vec<&str> = failures.iter().map(|(m, _)| m.as_str()).collect();
            Ok(format!(
                "Benchmarked {succeeded}/{total} models (skipped failed: {}).",
                failed_names.join(", ")
            ))
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn run_builtin_writing_model(
        &self,
        settings: &Settings,
        model_id: &str,
        mi: usize,
        mt: usize,
        recorded: &str,
        path: &Path,
        saved: &mut SavedBenchmarks,
    ) -> Result<(), String> {
        let entry = local_llm::find_catalog_entry(model_id)
            .ok_or_else(|| format!("Unknown Built-in AI model: {model_id}"))?;
        if !local_llm::is_installed(model_id) {
            return Err(format!("{} is not installed yet.", entry.name));
        }

        let prev_status = local_llm::supervisor().status();
        let was_same_running =
            prev_status.running && prev_status.model_id.as_deref() == Some(model_id);
        let style_label = style_id(settings.style);
        let total_cases = BENCHMARK_CASES.len();

        self.set_status(
            model_id,
            mi,
            mt,
            0,
            total_cases,
            format!("Starting {} ({mi}/{mt})…", entry.name),
        );

        let t_load = Instant::now();
        let endpoint = local_llm::supervisor().ensure_ready_cancelable(
            model_id,
            settings.local_ai_idle_unload_secs,
            Some(&self.cancel),
        )?;
        let load_seconds = (t_load.elapsed().as_secs_f64() * 100.0).round() / 100.0;

        if self.cancel.load(Ordering::Relaxed) {
            drop(endpoint);
            if !was_same_running {
                local_llm::supervisor().unload_now();
            }
            return Err("Benchmark canceled.".into());
        }

        let system = cleanup::system_prompt_with_tone(
            settings.style,
            "",
            crate::app_tone::TonePreset::Default,
        );
        let mut passed = 0u32;
        let mut failed_cases = 0u32;
        let mut times = Vec::with_capacity(total_cases);
        let mut consecutive_errors = 0u32;
        let mut last_err = String::new();

        for (c_idx, case) in BENCHMARK_CASES.iter().enumerate() {
            if self.cancel.load(Ordering::Relaxed) {
                drop(endpoint);
                if !was_same_running {
                    local_llm::supervisor().unload_now();
                }
                return Err("Benchmark canceled.".into());
            }
            self.set_status(
                model_id,
                mi,
                mt,
                c_idx,
                total_cases,
                format!(
                    "Testing {} ({mi}/{mt}) · sample {}/{total_cases}…",
                    entry.name,
                    c_idx + 1
                ),
            );
            let prepared = formatting::prepare_dictation(case.raw, "");
            let prompt = cleanup::wrap_untrusted_xml("transcript", prepared.model_input());
            let t0 = Instant::now();
            let res = cleanup::local_openai_compat_chat(
                &endpoint,
                &system,
                &prompt,
                cleanup::CLEANUP_TIMEOUT,
                1024,
                None,
                Some(&self.cancel),
            );
            let elapsed = t0.elapsed().as_secs_f64();
            match res {
                Ok(out) => {
                    consecutive_errors = 0;
                    times.push(elapsed);
                    if eval_benchmark_case(case, case.raw, &prepared, &out, settings.style) {
                        passed += 1;
                    }
                }
                Err(err) => {
                    if self.cancel.load(Ordering::Relaxed) || err == "Request canceled." {
                        drop(endpoint);
                        if !was_same_running {
                            local_llm::supervisor().unload_now();
                        }
                        return Err("Benchmark canceled.".into());
                    }
                    failed_cases += 1;
                    consecutive_errors += 1;
                    last_err = err;
                    if consecutive_errors >= 3 {
                        drop(endpoint);
                        if !was_same_running {
                            local_llm::supervisor().unload_now();
                        }
                        return Err(format!(
                            "{} stopped responding ({last_err}). Previous benchmark scores were kept.",
                            entry.name
                        ));
                    }
                }
            }
        }

        drop(endpoint);
        let keep_loaded = settings.cleanup
            && settings.local_ai_backend != storage::LocalAiBackend::Ollama
            && settings.local_ai_model_id == model_id
            && was_same_running;
        if !keep_loaded {
            local_llm::supervisor().unload_now();
        }
        if self.cancel.load(Ordering::Relaxed) {
            return Err("Benchmark canceled.".into());
        }
        if times.is_empty() {
            return Err(format!(
                "Could not get any responses from {} ({last_err}). Previous benchmark scores were kept.",
                entry.name
            ));
        }

        let cases = total_cases as u32;
        let score_pct = ((passed * 100 + cases / 2) / cases.max(1)).min(100);
        let summary_note = if failed_cases > 0 {
            format!("{failed_cases} sample(s) errored: {last_err}")
        } else {
            String::new()
        };
        let key = benchmark_key_builtin(model_id);
        let rec = BenchmarkRecord {
            model: model_id.to_owned(),
            passed,
            cases,
            median_seconds: (median(times) * 100.0).round() / 100.0,
            recorded: recorded.to_owned(),
            style: style_label.into(),
            task: "writing".into(),
            backend: "builtin".into(),
            score_pct: Some(score_pct),
            rtf: None,
            load_seconds: Some(load_seconds),
            failed_cases,
            summary_note,
        };
        saved.results.insert(key, rec);
        save_benchmarks_to(path, saved)
            .map_err(|e| format!("Benchmark finished, but results could not be saved: {e}"))?;
        self.set_status(
            model_id,
            mi,
            mt,
            total_cases,
            total_cases,
            format!("Saved results for {} ({mi}/{mt}).", entry.name),
        );
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn run_ollama_writing_model(
        &self,
        settings: &Settings,
        model_name: &str,
        mi: usize,
        mt: usize,
        recorded: &str,
        path: &Path,
        saved: &mut SavedBenchmarks,
    ) -> Result<(), String> {
        let style_label = style_id(settings.style);
        let total_cases = BENCHMARK_CASES.len();

        self.set_status(
            model_name,
            mi,
            mt,
            0,
            total_cases,
            format!("Warming {model_name} ({mi}/{mt})…"),
        );
        let t_load = Instant::now();
        cleanup::ollama_warm(&settings.ollama_url, model_name);
        let load_seconds = (t_load.elapsed().as_secs_f64() * 100.0).round() / 100.0;
        if self.cancel.load(Ordering::Relaxed) {
            if !settings.cleanup || settings.local_model != model_name {
                unload_ollama_model(&settings.ollama_url, model_name);
            }
            return Err("Benchmark canceled.".into());
        }

        let mut run_settings = settings.clone();
        run_settings.local_model = model_name.to_owned();
        run_settings.vocab.clear();

        let mut passed = 0u32;
        let mut failed_cases = 0u32;
        let mut times = Vec::with_capacity(total_cases);
        let mut consecutive_errors = 0u32;
        let mut last_err = String::new();

        for (c_idx, case) in BENCHMARK_CASES.iter().enumerate() {
            if self.cancel.load(Ordering::Relaxed) {
                if !settings.cleanup || settings.local_model != model_name {
                    unload_ollama_model(&settings.ollama_url, model_name);
                }
                return Err("Benchmark canceled.".into());
            }
            self.set_status(
                model_name,
                mi,
                mt,
                c_idx,
                total_cases,
                format!(
                    "Testing {model_name} ({mi}/{mt}) · sample {}/{total_cases}…",
                    c_idx + 1
                ),
            );
            let prepared = formatting::prepare_dictation(case.raw, "");
            let t0 = Instant::now();
            let res = cleanup::clean_dictation_cancelable(
                &run_settings,
                prepared.model_input(),
                Some(&self.cancel),
            );
            let elapsed = t0.elapsed().as_secs_f64();
            match res {
                Ok(out) => {
                    consecutive_errors = 0;
                    times.push(elapsed);
                    if eval_benchmark_case(case, case.raw, &prepared, &out, run_settings.style) {
                        passed += 1;
                    }
                }
                Err(err) => {
                    if self.cancel.load(Ordering::Relaxed) || err == "Request canceled." {
                        if !settings.cleanup || settings.local_model != model_name {
                            unload_ollama_model(&settings.ollama_url, model_name);
                        }
                        return Err("Benchmark canceled.".into());
                    }
                    failed_cases += 1;
                    consecutive_errors += 1;
                    last_err = err;
                    if consecutive_errors >= 3 {
                        if !settings.cleanup || settings.local_model != model_name {
                            unload_ollama_model(&settings.ollama_url, model_name);
                        }
                        return Err(format!(
                            "Ollama error testing {model_name} ({last_err}). Previous benchmark scores were kept."
                        ));
                    }
                }
            }
        }

        if !settings.cleanup || settings.local_model != model_name {
            unload_ollama_model(&settings.ollama_url, model_name);
        }
        if self.cancel.load(Ordering::Relaxed) {
            return Err("Benchmark canceled.".into());
        }
        if times.is_empty() {
            return Err(format!(
                "Could not get any responses from {model_name} ({last_err}). Previous benchmark scores were kept."
            ));
        }

        let cases = total_cases as u32;
        let score_pct = ((passed * 100 + cases / 2) / cases.max(1)).min(100);
        let summary_note = if failed_cases > 0 {
            format!("{failed_cases} sample(s) errored: {last_err}")
        } else {
            String::new()
        };
        let rec = BenchmarkRecord {
            model: model_name.to_owned(),
            passed,
            cases,
            median_seconds: (median(times) * 100.0).round() / 100.0,
            recorded: recorded.to_owned(),
            style: style_label.into(),
            task: "writing".into(),
            backend: "ollama".into(),
            score_pct: Some(score_pct),
            rtf: None,
            load_seconds: Some(load_seconds),
            failed_cases,
            summary_note,
        };
        saved.results.insert(benchmark_key_ollama(model_name), rec);
        save_benchmarks_to(path, saved)
            .map_err(|e| format!("Benchmark finished, but results could not be saved: {e}"))?;
        self.set_status(
            model_name,
            mi,
            mt,
            total_cases,
            total_cases,
            format!("Saved results for {model_name} ({mi}/{mt})."),
        );
        Ok(())
    }

    fn run_speech_model(
        &self,
        settings: &Settings,
        speech_id: &str,
        recorded: &str,
        path: &Path,
        saved: &mut SavedBenchmarks,
    ) -> Result<String, String> {
        let entry = find_speech_entry(speech_id)
            .ok_or_else(|| format!("Unknown speech recognition model: {speech_id}"))?;
        let total_cases = SPEECH_BENCHMARK_CASES.len();

        self.set_status(
            speech_id,
            1,
            1,
            0,
            total_cases,
            format!("Loading {}…", entry.name),
        );

        let t_load = Instant::now();
        let mut engine = crate::speech::load_for_speech_id(settings, speech_id)?;
        let load_seconds = (t_load.elapsed().as_secs_f64() * 100.0).round() / 100.0;
        if self.cancel.load(Ordering::Relaxed) {
            drop(engine);
            return Err("Benchmark canceled.".into());
        }

        let mut passed = 0u32;
        let mut failed_cases = 0u32;
        let mut acc_sum = 0u32;
        let mut acc_count = 0u32;
        let mut times = Vec::with_capacity(total_cases);
        let mut total_audio_secs = 0.0_f64;
        let mut total_proc_secs = 0.0_f64;
        let mut last_err = String::new();

        for (c_idx, case) in SPEECH_BENCHMARK_CASES.iter().enumerate() {
            if self.cancel.load(Ordering::Relaxed) {
                drop(engine);
                return Err("Benchmark canceled.".into());
            }
            self.set_status(
                speech_id,
                1,
                1,
                c_idx,
                total_cases,
                format!(
                    "Testing {} · clip {}/{total_cases}…",
                    entry.name,
                    c_idx + 1
                ),
            );
            let samples = match crate::tts::synthesize_sapi_wav_16k(case.text) {
                Ok(s) => s,
                Err(e) => {
                    drop(engine);
                    return Err(e);
                }
            };
            let audio_secs = samples.len() as f64 / crate::speech::SAMPLE_RATE as f64;
            let t0 = Instant::now();
            let res = engine.transcribe_cancelable(&samples, "", Some(&self.cancel));
            let elapsed = t0.elapsed().as_secs_f64();
            match res {
                Ok(hyp) => {
                    times.push(elapsed);
                    total_audio_secs += audio_secs;
                    total_proc_secs += elapsed;
                    let acc = speech_accuracy_pct(case.text, &hyp);
                    acc_sum += acc;
                    acc_count += 1;
                    if acc >= 85 {
                        passed += 1;
                    }
                }
                Err(err) => {
                    failed_cases += 1;
                    last_err = err;
                }
            }
        }

        drop(engine);
        if self.cancel.load(Ordering::Relaxed) {
            return Err("Benchmark canceled.".into());
        }
        if acc_count == 0 {
            return Err(format!(
                "Could not transcribe any benchmark clips with {} ({last_err}).",
                entry.name
            ));
        }

        let mean_acc = (acc_sum + acc_count / 2) / acc_count;
        let rtf = if total_audio_secs > 0.0 {
            ((total_proc_secs / total_audio_secs) * 1000.0).round() / 1000.0
        } else {
            0.0
        };
        let backend = match find_speech_entry(speech_id).map(|e| e.backend) {
            Some(SpeechBackendKind::BuiltinParakeet) => "parakeet",
            Some(SpeechBackendKind::TranscribeGguf) => "transcribe",
            Some(SpeechBackendKind::MacosNative) => match speech_id {
                APPLE_SPEECH_ID => "apple-speech",
                _ => "qwen3-asr",
            },
            _ => "whisper",
        };
        let summary_note = if failed_cases > 0 {
            format!("{failed_cases} clip(s) failed: {last_err}")
        } else {
            String::new()
        };
        let rec = BenchmarkRecord {
            model: speech_id.to_owned(),
            passed,
            cases: total_cases as u32,
            median_seconds: (median(times) * 100.0).round() / 100.0,
            recorded: recorded.to_owned(),
            style: "speech".into(),
            task: "speech".into(),
            backend: backend.into(),
            score_pct: Some(mean_acc.min(100)),
            rtf: Some(rtf),
            load_seconds: Some(load_seconds),
            failed_cases,
            summary_note,
        };
        saved.results.insert(benchmark_key_speech(speech_id), rec);
        save_benchmarks_to(path, saved)
            .map_err(|e| format!("Benchmark finished, but results could not be saved: {e}"))?;
        self.set_status(
            speech_id,
            1,
            1,
            total_cases,
            total_cases,
            format!("Saved speech benchmark for {}.", entry.name),
        );
        Ok(format!(
            "Finished benchmarking {} ({mean_acc}% word accuracy).",
            entry.name
        ))
    }
}

pub fn catalog_snapshot(
    settings: &Settings,
    installed_ollama: &[String],
    ollama_ok: bool,
    install_status: Value,
    benchmark_status: Value,
    saved_benchmarks: &SavedBenchmarks,
    latest_whisper_tag: Option<&str>,
    online_checked: bool,
    check_note: &str,
) -> Value {
    let active_speech = active_speech_id(settings);
    let parakeet_ok = parakeet_installed(settings);
    let apple_ok = apple_speech_installed();
    let qwen3_ok = qwen3_asr_installed();
    let has_whisper_cli = find_whisper_cli(settings).is_some();
    let models_dir = speech_models_dir();
    let mut speech_items: Vec<Value> = SPEECH_CATALOG
        .iter()
        .map(|entry| {
            let installed = match entry.backend {
                SpeechBackendKind::BuiltinParakeet => parakeet_ok,
                SpeechBackendKind::MacosNative => match entry.id {
                    APPLE_SPEECH_ID => apple_ok,
                    QWEN3_ASR_ID => qwen3_ok,
                    _ => false,
                },
                SpeechBackendKind::TranscribeGguf => {
                    storage::transcribe_v060_installed(settings)
                        && installed_transcribe_model_path(entry).is_some()
                }
                SpeechBackendKind::WhisperCpp => {
                    has_whisper_cli && is_installed_whisper_file(&models_dir.join(entry.filename))
                }
            };
            json!({
                "id": entry.id,
                "name": entry.name,
                "tag": entry.tag,
                "size_mb": entry.size_mb,
                "ram_note": entry.ram_note,
                "note": entry.note,
                "installed": installed,
                "active": active_speech == entry.id,
                "downloadable": !entry.filename.is_empty(),
            })
        })
        .collect();
    if active_speech == "whisper-cpp" && has_whisper_cli && Path::new(&settings.whisper_model).is_file() {
        let custom_name = Path::new(&settings.whisper_model)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Configured model");
        speech_items.push(json!({
            "id": "whisper-cpp",
            "name": format!("Whisper.cpp ({custom_name})"),
            "tag": "Custom configured",
            "size_mb": 0,
            "ram_note": "Local whisper.cpp CLI",
            "note": "Custom whisper.cpp model configured in settings.",
            "installed": true,
            "active": true,
            "downloadable": false,
        }));
    }

    let format_bench = |model_id: &str| -> Option<Value> {
        saved_benchmarks.results.get(model_id).map(|b| {
            let pct = if b.cases > 0 { (b.passed * 100 + b.cases / 2) / b.cases } else { 0 };
            json!({
                "passed": b.passed,
                "cases": b.cases,
                "percent": pct,
                "median_seconds": b.median_seconds,
                "recorded": b.recorded,
                "style": b.style,
                "label": format!("{}/{} ({pct}%) · {:.2} s", b.passed, b.cases, b.median_seconds),
            })
        })
    };

    let mut cleanup_items: Vec<Value> = Vec::new();
    let mut seen_ids = std::collections::HashSet::new();

    // Curated catalog models (installed or downloadable)
    for entry in CLEANUP_CATALOG {
        seen_ids.insert(entry.id.to_owned());
        let installed = installed_ollama.iter().any(|m| m == entry.id);
        cleanup_items.push(json!({
            "id": entry.id,
            "name": entry.name,
            "tier": entry.tier,
            "size_gb": entry.size_gb,
            "vram_note": entry.vram_note,
            "benchmark": format_bench(entry.id),
            "note": entry.note,
            "installed": installed,
            "active": settings.local_model == entry.id,
            "downloadable": true,
        }));
    }

    // Any other local Ollama models already installed on this machine (e.g. llama3.1:8b, llama3.2:latest)
    for name in installed_ollama {
        if seen_ids.insert(name.clone()) {
            cleanup_items.push(json!({
                "id": name,
                "name": name,
                "tier": "Installed in Ollama",
                "size_gb": "",
                "vram_note": "Local Ollama model",
                "benchmark": format_bench(name),
                "note": "Detected in your local Ollama library.",
                "installed": true,
                "active": settings.local_model == *name,
                "downloadable": false,
            }));
        }
    }

    // If the saved model is not currently installed (or Ollama is offline), keep it visible so the user sees what is saved.
    if !settings.local_model.is_empty() && seen_ids.insert(settings.local_model.clone()) {
        cleanup_items.push(json!({
            "id": settings.local_model,
            "name": settings.local_model,
            "tier": if ollama_ok { "Saved · not installed" } else { "Saved · Ollama offline" },
            "size_gb": "",
            "vram_note": "",
            "benchmark": format_bench(&settings.local_model),
            "note": if ollama_ok { "This saved model isn't installed in Ollama right now." } else { "Start Ollama to verify this saved model." },
            "installed": false,
            "active": true,
            "downloadable": false,
        }));
    }

    json!({
        "speech": speech_items,
        "cleanup": cleanup_items,
        "whisper_runtime_installed": has_whisper_cli,
        "whisper_runtime_latest": latest_whisper_tag.unwrap_or(WHISPER_FALLBACK_TAG),
        "ollama_available": ollama_ok,
        "install": install_status,
        "benchmark": benchmark_status,
        "benchmarks": saved_benchmarks.results,
        "online_checked": online_checked,
        "check_note": check_note,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist_and_archive_safety_reject_unsafe_inputs() {
        assert!(is_allowed_download_url(
            "https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-x64.zip"
        ));
        assert!(is_allowed_download_url(
            "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin"
        ));
        assert!(is_allowed_download_url(
            "https://cdn-lfs-us-1.hf.co:443/repos/abc/model.bin"
        ));
        assert!(!is_allowed_download_url("http://github.com/ggml-org/whisper.cpp"));
        assert!(!is_allowed_download_url("https://evil.example.com/model.bin"));
        assert!(!is_allowed_download_url("https://evil.com\\.hf.co/payload"));
        assert!(!is_allowed_download_url("https://user@github.com/a/b"));
        assert!(!is_allowed_download_url("https://github.com:8443/a/b"));
        assert!(!is_allowed_download_url("https://.hf.co/a/b"));

        assert_eq!(
            resolve_redirect_url("https://huggingface.co/a/b", "/cdn/model.bin").as_deref(),
            Some("https://huggingface.co/cdn/model.bin")
        );
        assert!(resolve_redirect_url("https://huggingface.co/a/b", "//evil.com/x").is_none());

        assert!(is_safe_archive_entry("Release/whisper-cli.exe"));
        assert!(!is_safe_archive_entry("../whisper-cli.exe"));
        assert!(!is_safe_archive_entry("/etc/passwd"));
        assert!(!is_safe_archive_entry("C:\\Windows\\system32\\cmd.exe"));
        assert!(is_safe_release_tag("b5907"));
        assert!(!is_safe_release_tag("b5907/../../evil"));

        let good_listing = "drwxr-xr-x 0 0 0 0 Nov 24 00:00 Release/\n-rwxr-xr-x 0 0 0 1024000 Nov 24 00:00 Release/whisper-cli.exe\n";
        assert!(validate_tar_verbose_listing(good_listing).is_ok());
        let symlink_listing = "lrwxrwxrwx 0 0 0 0 Nov 24 00:00 out -> C:\\Windows\n";
        assert!(validate_tar_verbose_listing(symlink_listing).is_err());
        let bomb_listing = "-rwxr-xr-x 0 0 0 9999999999 Nov 24 00:00 huge.bin\n";
        assert!(validate_tar_verbose_listing(bomb_listing).is_err());
    }

    #[test]
    fn benchmark_evaluator_and_storage_round_trip() {
        let prep0 = formatting::prepare_dictation(BENCHMARK_CASES[0].raw, "");
        assert!(eval_benchmark_case(
            &BENCHMARK_CASES[0],
            BENCHMARK_CASES[0].raw,
            &prep0,
            "So I want to ship the settings fix today.",
            Style::Clean,
        ));
        assert!(!eval_benchmark_case(
            &BENCHMARK_CASES[0],
            BENCHMARK_CASES[0].raw,
            &prep0,
            "Um, so I want to ship the, uh, settings fix today.",
            Style::Clean,
        ));

        let prep6 = formatting::prepare_dictation(BENCHMARK_CASES[6].raw, "");
        assert!(BENCHMARK_CASES[6].check_safe);
        assert!(eval_benchmark_case(
            &BENCHMARK_CASES[6],
            BENCHMARK_CASES[6].raw,
            &prep6,
            "The build passed.\n\nNow let's test the UI.",
            Style::Clean,
        ));
        assert!(!eval_benchmark_case(
            &BENCHMARK_CASES[6],
            BENCHMARK_CASES[6].raw,
            &prep6,
            "The build passed. Now let's test the UI.",
            Style::Clean,
        ));

        let prep7 = formatting::prepare_dictation(BENCHMARK_CASES[7].raw, "");
        assert!(BENCHMARK_CASES[7].check_safe);
        assert!(eval_benchmark_case(
            &BENCHMARK_CASES[7],
            BENCHMARK_CASES[7].raw,
            &prep7,
            "Set the port to 3000.",
            Style::Clean,
        ));
        assert!(!eval_benchmark_case(
            &BENCHMARK_CASES[7],
            BENCHMARK_CASES[7].raw,
            &prep7,
            "Set the port to 9000.",
            Style::Clean,
        ));
        assert!(!eval_benchmark_case(
            &BENCHMARK_CASES[7],
            BENCHMARK_CASES[7].raw,
            &prep7,
            "Sure! Here is your text: set the port to 3000.",
            Style::Clean,
        ));

        let prep9 = formatting::prepare_dictation(BENCHMARK_CASES[9].raw, "");
        assert!(eval_benchmark_case(
            &BENCHMARK_CASES[9],
            BENCHMARK_CASES[9].raw,
            &prep9,
            "We need to make paste instant instead of typing letter by letter.",
            Style::Clean,
        ));
        let list_raw = BENCHMARK_CASES[5].raw;
        let list_prepared = formatting::prepare_dictation(list_raw, "");
        assert!(
            list_prepared.local_list.is_some(),
            "case 5 should trigger spoken_list"
        );
        assert!(eval_benchmark_case(
            &BENCHMARK_CASES[5],
            list_raw,
            &list_prepared,
            list_prepared.model_input(),
            Style::Clean,
        ));
        assert_eq!(median(vec![0.9, 0.3, 0.5]), 0.5);
        assert_eq!(median(vec![0.8, 0.2, 0.4, 0.6]), 0.5);

        let dir = std::env::temp_dir().join(format!("draftr-bench-test-{}", std::process::id()));
        let path = dir.join("benchmarks.json");
        let _ = std::fs::remove_dir_all(&dir);
        let mut data = SavedBenchmarks::default();
        data.results.insert(
            "qwen3.5:4b".into(),
            BenchmarkRecord {
                model: "qwen3.5:4b".into(),
                passed: 11,
                cases: 12,
                median_seconds: 0.41,
                recorded: "2026-11-25".into(),
                style: "tighten".into(),
                ..Default::default()
            },
        );
        save_benchmarks_to(&path, &data).unwrap();
        let loaded = load_benchmarks_from(&path);
        assert_eq!(loaded.results["qwen3.5:4b"].passed, 11);
        assert_eq!(loaded.results["qwen3.5:4b"].cases, 12);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Replays the writing samples on installed models and prints every answer beside its grade.
    /// `DRAFTR_AUDIT_MODELS` is a comma list; a `builtin:` prefix selects a Built-in AI model.
    #[test]
    #[ignore = "needs installed local AI models"]
    fn benchmark_grading_audit_live() {
        let list = std::env::var("DRAFTR_AUDIT_MODELS").expect("set DRAFTR_AUDIT_MODELS");
        for name in list.split(',') {
            for run in 1..=2 {
                let mut passed = 0;
                let mut s = Settings { style: Style::Clean, local_model: name.into(), ..Default::default() };
                s.vocab.clear();
                let system = cleanup::system_prompt_with_tone(s.style, "", crate::app_tone::TonePreset::Default);
                for (i, case) in BENCHMARK_CASES.iter().enumerate() {
                    let prepared = formatting::prepare_dictation(case.raw, "");
                    let res = match name.strip_prefix("builtin:") {
                        Some(id) => local_llm::supervisor().ensure_ready_cancelable(id, 300, None).and_then(|ep| {
                            let prompt = cleanup::wrap_untrusted_xml("transcript", prepared.model_input());
                            cleanup::local_openai_compat_chat(&ep, &system, &prompt, cleanup::CLEANUP_TIMEOUT, 1024, None, None)
                        }),
                        None => cleanup::clean_dictation_cancelable(&s, prepared.model_input(), None),
                    };
                    // Provider errors can quote a request, so their text stays out of the printed log.
                    let out = res.unwrap_or_else(|_| "ERROR: no answer".into());
                    let ok = eval_benchmark_case(case, case.raw, &prepared, &out, s.style);
                    let safe = prepared.is_safe_output_for_style(out.trim(), s.style, &[]);
                    passed += u32::from(ok);
                    println!("AUDIT|{name}|run{run}|{i}|{}|safe={safe}|in={:?}|out={out:?}", if ok { "PASS" } else { "FAIL" }, prepared.model_input());
                }
                println!("AUDIT-TOTAL|{name}|run{run}|{passed}/{}", writing_samples());
            }
            if name.starts_with("builtin:") {
                local_llm::supervisor().unload_now();
            }
        }
    }

    fn writing_record(passed: u32, failed: u32, median: f64, style: &str) -> BenchmarkRecord {
        BenchmarkRecord {
            passed,
            cases: writing_samples(),
            failed_cases: failed,
            median_seconds: median,
            style: style.into(),
            task: "writing".into(),
            score_pct: Some(passed * 100 / writing_samples()),
            ..Default::default()
        }
    }

    #[test]
    fn best_writing_score_shows_ties_and_skips_unfair_records() {
        let fast = writing_record(10, 0, 0.13, "clean");
        let slow = writing_record(10, 0, 4.0, "clean");
        let low = writing_record(7, 0, 0.07, "clean");
        let errored = writing_record(11, 1, 0.1, "clean");
        let other_style = writing_record(12, 0, 0.1, "tighten");
        let no_style = writing_record(12, 0, 0.1, "");
        let none_right = writing_record(0, 0, 0.1, "clean");
        let top = |list: &[(&str, &BenchmarkRecord)], style| {
            let list: Vec<_> = list.iter().map(|(k, r)| ((*k).to_owned(), *r)).collect();
            top_writing_keys(&list, style)
        };
        assert_eq!(top(&[("fast", &fast), ("low", &low)], Style::Clean), ["fast"]);
        assert_eq!(top(&[("slow", &slow), ("low", &low), ("fast", &fast)], Style::Clean), ["slow", "fast"]);
        assert_eq!(
            top(&[("err", &errored), ("other", &other_style), ("old", &no_style), ("low", &low)], Style::Clean),
            ["low"]
        );
        assert_eq!(top(&[("fast", &fast), ("other", &other_style)], Style::Tighten), ["other"]);
        assert!(top(&[("none", &none_right), ("err", &errored)], Style::Clean).is_empty());
        assert_eq!(writing_record(4, writing_samples() - 4, 1.0, "clean").answered_score(), "4 of 4 answered samples passed");
        assert_eq!(
            no_style.not_comparable(Style::Clean).as_deref(),
            Some("Not comparable: tested with an unknown cleanup style")
        );
        // Word scores of speech models do not depend on the cleanup style.
        let speech = BenchmarkRecord { task: "speech".into(), failed_cases: 1, style: "speech".into(), ..Default::default() };
        assert!(!speech.is_incomplete() && speech.not_comparable(Style::Clean).is_none());
    }

    #[test]
    fn grading_accepts_good_answers_and_rejects_bad_ones() {
        let list = "Make a numbered list: first";
        let filler = "um, basically";
        let report = "please send";
        let question = "What time";
        let grade = |start: &str, out: &str, style| {
            let case = BENCHMARK_CASES.iter().find(|c| c.raw.starts_with(start)).unwrap();
            eval_benchmark_case(case, case.raw, &formatting::prepare_dictation(case.raw, ""), out, style)
        };
        let mut wrong = Vec::new();
        for style in [Style::Clean, Style::Tighten] {
            for (start, out, good) in [
                // The heading of a list may go. Its items, their order and their text may not.
                (list, "Make a numbered list:\n1. first, check the logs\n2. second, restart the app\n3. third, test paste.", true),
                (list, "1. first, check the logs  \n2. second, restart the app  \n3. third, test paste.", true),
                (list, "1. First, check the logs.\n2. Second, restart the app.\n3. Third, test paste.", true),
                (list, "1. first, check the logs\n2. second, restart the app and test paste.", false),
                (list, "1. second, restart the app\n2. first, check the logs\n3. third, test paste.", false),
                (list, "first, check the logs, second, restart the app, third, test paste.", false),
                (list, "1. first, check the logs\n2. second, restart the app\n3. third, test paste.\n4. Ship it", false),
                (list, "1. first, check the logs\n2. second, do not restart the app\n3. third, test paste.", false),
                // Either filler may go, or both. Nothing else may change.
                (filler, "Basically, we need to make paste instant instead of typing letter by letter.", true),
                (filler, "We need to make paste instant instead of typing letter by letter.", true),
                (filler, "Um, basically, we need to make paste instant instead of typing letter by letter.", false),
                (filler, "Basically, we don't need to make paste instant instead of typing letter by letter.", false),
                (filler, "Basically, we must make paste instant instead of typing letter by letter.", false),
                (filler, "Basically, make typing instant instead of paste letter by letter.", false),
                (filler, "We need to make paste instant != instead of typing letter by letter.", false),
                (filler, "We need to make paste instant instead of typing letter by letter. 🎉", false),
                (filler, "```\nWe need to make paste instant instead of typing letter by letter.\n```", false),
                (list, "1) first, check the logs\n2) second, restart the app\n3) third, test paste.", true),
                // A sentence is finished.
                (report, "Please send me the report by friday.", false),
                (report, "PLEASE SEND ME THE REPORT BY FRIDAY.", false),
                (report, "Please send me the report by Friday.", true),
                (report, "please send me the report by Friday.", false),
                (report, "Please send me the report by Friday", false),
                (question, "What time does the meeting start tomorrow?", true),
                (question, "What time does the meeting start tomorrow.", false),
                (question, "What time does the meeting start tomorrow", false),
            ] {
                if grade(start, out, style) != good {
                    wrong.push(format!("{style:?}: {out}"));
                }
            }
        }
        assert!(wrong.is_empty(), "graded the wrong way: {wrong:#?}");
    }

    #[test]
    fn a_score_from_other_samples_is_not_comparable() {
        let now = writing_record(10, 0, 0.1, "clean");
        let old = BenchmarkRecord { cases: 12, ..now.clone() };
        assert_eq!(now.not_comparable(Style::Clean), None);
        assert_eq!(
            old.not_comparable(Style::Clean).as_deref(),
            Some("Not comparable: the test has changed since. Test it again")
        );
        assert_eq!(top_writing_keys(&[("old".into(), &old), ("now".into(), &now)], Style::Clean), ["now"]);
    }

    #[test]
    fn benchmark_evaluator_respects_cleanup_style() {
        let prep0 = formatting::prepare_dictation(BENCHMARK_CASES[0].raw, "");
        let tightened = "I want to ship the settings fix today.";
        assert!(
            eval_benchmark_case(
                &BENCHMARK_CASES[0],
                BENCHMARK_CASES[0].raw,
                &prep0,
                tightened,
                Style::Tighten,
            ),
            "Style::Tighten should accept dropping filler 'so' in benchmark case 0"
        );
        assert!(
            !eval_benchmark_case(
                &BENCHMARK_CASES[0],
                BENCHMARK_CASES[0].raw,
                &prep0,
                tightened,
                Style::Clean,
            ),
            "Style::Clean should remain strict and reject dropping 'so'"
        );
    }

    #[test]
    fn catalog_includes_custom_installed_ollama_models_and_omits_nag_banner() {
        let settings = Settings { local_model: "llama3.1:8b".into(), ..Default::default() };
        let installed = vec!["qwen3.5:4b".into(), "llama3.1:8b".into()];
        let snap = catalog_snapshot(
            &settings,
            &installed,
            true,
            json!({"active": false}),
            json!({"active": false}),
            &SavedBenchmarks::default(),
            Some("b5907"),
            false,
            "",
        );
        assert!(snap.get("recommendation").is_none());
        let cleanup = snap["cleanup"].as_array().unwrap();
        assert!(cleanup.iter().any(|m| m["id"] == "llama3.1:8b" && m["installed"] == true && m["active"] == true));
        assert!(cleanup.iter().any(|m| m["id"] == "qwen3.5:4b" && m["installed"] == true));
    }

    #[test]
    fn validate_ollama_model_id_accepts_local_tags_and_rejects_invalid_or_cloud() {
        assert_eq!(validate_ollama_model_id("  llama3.2:3b ").unwrap(), "llama3.2:3b");
        assert_eq!(validate_ollama_model_id("hf.co/user/model:q4_k_m").unwrap(), "hf.co/user/model:q4_k_m");
        assert_eq!(validate_ollama_model_id("gemma3").unwrap(), "gemma3");
        for bad in ["", "   ", "../evil", "bad model", "qwen3.5:cloud", "my-model-cloud", "/leading", "trailing:", "bad?name"] {
            assert!(validate_ollama_model_id(bad).is_err(), "expected err for {bad:?}");
        }
    }

    #[test]
    fn quitting_keeps_an_unfinished_model_and_cancel_removes_it() {
        let mgr = InstallManager::new();
        mgr.stop_for_exit();
        assert!(mgr.cancel.load(Ordering::Relaxed) && !mgr.discard.load(Ordering::Relaxed));
        mgr.cancel();
        assert!(mgr.discard.load(Ordering::Relaxed));
        // Only the two buttons that stop a download may remove it, in Settings and in the first
        // launch. Quitting and updating use `stop_for_exit`.
        for (name, source, cancels) in [("app.rs", include_str!("app.rs"), 2), ("runtime.rs", include_str!("runtime.rs"), 0)] {
            assert_eq!(source.matches("installer.cancel()").count(), cancels, "{name}");
        }
    }

    #[test]
    fn repair_trusts_a_model_only_after_checking_what_is_in_it() {
        let base = std::env::temp_dir().join(format!("draftr-repair-model-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (downloads, app) = (base.join("downloads"), base.join("app"));
        std::fs::create_dir_all(&downloads).unwrap();
        std::fs::create_dir_all(&app).unwrap();
        let (downloaded, packaged) = (downloads.join("model.gguf"), app.join("model.gguf"));
        let mut good = b"GGUF".to_vec();
        good.resize(1_200_000, 7);
        // One wrong byte: the size and the first letters still look right.
        let mut damaged = good.clone();
        damaged[600_000] = 8;
        std::fs::write(&packaged, &good).unwrap();
        let sha = sha256_file_hex(&packaged).unwrap().to_uppercase();
        let check = |packaged: Option<&Path>| has_good_copy(&sha, &downloaded, packaged, is_installed_transcribe_gguf_file);

        // The one that came with Draftr is fine.
        assert_eq!(check(Some(&packaged)), Ok(true));
        // The one that came with Draftr is damaged. It looks installed, but it needs a download.
        std::fs::write(&packaged, &damaged).unwrap();
        assert!(is_installed_transcribe_gguf_file(&packaged));
        assert_eq!(check(Some(&packaged)), Ok(false));
        assert_eq!(std::fs::read(&packaged).unwrap(), damaged, "Draftr leaves its own folder alone");
        // Once a good copy has arrived, nothing has to be downloaded again.
        std::fs::write(&downloaded, &good).unwrap();
        assert_eq!(check(Some(&packaged)), Ok(true));
        // A damaged download stays until a new one replaces it, unless the packaged copy can take over.
        std::fs::write(&downloaded, &damaged).unwrap();
        assert_eq!((check(Some(&packaged)), check(None)), (Ok(false), Ok(false)));
        assert!(downloaded.is_file());
        std::fs::write(&packaged, &good).unwrap();
        assert_eq!(check(Some(&packaged)), Ok(true));
        assert!(!downloaded.exists() && packaged.is_file());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn choosing_parakeet_never_trades_a_good_copy_for_a_damaged_one() {
        let base = std::env::temp_dir().join(format!("draftr-parakeet-copies-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let mut good = b"GGUF".to_vec();
        good.resize(1_200_000, 7);
        let mut damaged = good.clone();
        damaged[600_000] = 8;
        let (usual, download) = (base.join("usual.gguf"), base.join("download.gguf"));
        std::fs::write(&usual, &good).unwrap();
        let sha = sha256_file_hex(&usual).unwrap();
        let pick = || first_good_copy(usual.clone(), [download.clone(), usual.clone()].into_iter(), &sha);

        // The only copy is used as it is, and a missing one is never picked.
        assert_eq!(pick(), Some(usual.clone()));
        // A damaged download doesn't take the place of a working copy.
        std::fs::write(&download, &damaged).unwrap();
        assert_eq!(pick(), Some(usual.clone()));
        // With two good copies, the usual one stays.
        std::fs::write(&download, &good).unwrap();
        assert_eq!(pick(), Some(usual.clone()));
        // After a repair, the usual one can still be damaged. The new download is used then.
        std::fs::write(&usual, &damaged).unwrap();
        assert_eq!(pick(), Some(download.clone()));
        // With no good copy, nothing changes.
        std::fs::write(&download, &damaged).unwrap();
        assert_eq!(pick(), Some(usual.clone()));
        std::fs::remove_file(&usual).unwrap();
        assert_eq!(pick(), Some(download.clone()));
        std::fs::remove_file(&download).unwrap();
        assert_eq!(pick(), None);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn repair_leaves_a_parakeet_file_of_your_own_alone() {
        let with = |speech_model: &str| Settings { speech_model: speech_model.into(), ..Settings::default() };
        let entry = |id| find_speech_entry(id).unwrap();
        let parakeet = entry(PARAKEET_ID);
        for ours in ["", r"C:\Draftr\models\parakeet-unified-en-0.6b-Q8_0.gguf"] {
            assert!(can_repair(&with(ours), parakeet), "{ours}");
        }
        let own = with(r"C:\models\my-own-model.gguf");
        assert!(!can_repair(&own, parakeet) && parakeet_to_save(&own).is_none());
        #[cfg(not(target_os = "macos"))]
        {
            // The saved file is then the other model's, so Parakeet's is the one that Draftr finds.
            assert!(can_repair(&with("/x/cohere-transcribe-2.0-nano-Q8_0.gguf"), parakeet));
            assert!(can_repair(&own, entry(COHERE_NANO_ID)));
        }
        // The Mac's own speech has no file to download.
        #[cfg(target_os = "macos")]
        assert!(!can_repair(&with(""), entry(APPLE_SPEECH_ID)));
    }

    #[test]
    fn installer_and_benchmarker_reject_unknown_models_and_preview_mode() {
        let mgr = Arc::new(InstallManager::new());
        assert_eq!(
            mgr.start("local_llm", "unlisted:99b", "http://127.0.0.1:11434".into(), false)["ok"],
            false
        );
        assert_eq!(
            mgr.start("cleanup", "../evil", "http://127.0.0.1:11434".into(), false)["ok"],
            false
        );
        assert_eq!(
            mgr.start("cleanup", "qwen3.5:cloud", "http://127.0.0.1:11434".into(), false)["ok"],
            false
        );
        assert_eq!(
            mgr.start("speech", "whisper:../evil.bin", "http://127.0.0.1:11434".into(), false)["ok"],
            false
        );
        assert_eq!(
            mgr.start("cleanup", "qwen3.5:4b", "http://127.0.0.1:11434".into(), true)["ok"],
            false
        );
        let bm = Arc::new(BenchmarkManager::new());
        assert_eq!(bm.start(Settings::default(), "", true)["ok"], false);
    }

    #[test]
    fn installed_managed_whisper_models_ignores_tiny_or_unknown_files() {
        let dir = std::env::temp_dir().join(format!("draftr-whisper-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("ggml-small.en-q5_1.bin"), vec![0u8; 1024]).unwrap();
        assert!(installed_managed_whisper_models(&dir).is_empty());
        std::fs::write(dir.join("ggml-small.en-q5_1.bin"), vec![0u8; 1_000_005]).unwrap();
        std::fs::write(dir.join("unknown.bin"), vec![0u8; 1_000_005]).unwrap();
        let found = installed_managed_whisper_models(&dir);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "whisper:ggml-small.en-q5_1.bin");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prompt_lab_benchmark_cases_validate_json_rubric_and_rewrites() {
        let assess_case = &PROMPT_LAB_BENCHMARK_CASES[0];
        assert_eq!(assess_case.kind, PromptLabBenchKind::Assess);
        let good_assess = json!({
            "score": 8,
            "criteria": {
                "clarity": 4,
                "context": 4,
                "task": 4,
                "constraints": 4,
                "success_criteria": 4,
                "format": 4
            },
            "gaps": ["Specify sample SSE payload"],
            "improved": "Goal: Fix SSE panic in src/cleanup.rs."
        })
        .to_string();
        assert!(eval_prompt_lab_case(assess_case, &good_assess));

        let missing_criterion = json!({
            "score": 8,
            "criteria": {"clarity": 4, "context": 4, "task": 4, "constraints": 4, "format": 4},
            "gaps": [],
            "improved": ""
        })
        .to_string();
        assert!(!eval_prompt_lab_case(assess_case, &missing_criterion));

        let leaked_tag_assess = json!({
            "score": 7,
            "criteria": {"clarity": 4, "context": 4, "task": 4, "constraints": 3, "success_criteria": 3, "format": 4},
            "gaps": [],
            "improved": "<draft>Goal: Fix</draft>"
        })
        .to_string();
        assert!(!eval_prompt_lab_case(assess_case, &leaked_tag_assess));

        let eng_case = &PROMPT_LAB_BENCHMARK_CASES[2];
        assert_eq!(eng_case.kind, PromptLabBenchKind::Engineer);
        assert!(eval_prompt_lab_case(
            eng_case,
            "Goal: Update src/models.rs.\nVerification: Run cargo test --bin draftr models."
        ));
        assert!(!eval_prompt_lab_case(
            eng_case,
            "Sure! Here is the prompt:\nUpdate src/models.rs and run cargo test."
        ));
        assert!(!eval_prompt_lab_case(
            eng_case,
            "<draft>Update src/models.rs and run cargo test.</draft>"
        ));
    }

    #[test]
    fn benchmark_manager_prompt_lab_respects_cancel_flag() {
        let bm = BenchmarkManager::new();
        bm.cancel();
        let err = bm
            .run_prompt_lab_cases_for_model(&Settings::default(), "qwen3.5:2b")
            .unwrap_err();
        assert_eq!(err, "Benchmark canceled.");
    }

    #[test]
    fn local_llm_installer_allowlist_checksum_and_validation() {
        assert!(is_allowed_download_url(local_llm::LLAMA_CPP_WIN_VULKAN_URL));
        assert!(is_safe_release_tag(local_llm::LLAMA_CPP_PINNED_TAG));
        for entry in local_llm::LOCAL_LLM_CATALOG {
            assert!(
                is_allowed_download_url(entry.download_url),
                "catalog URL must pass HTTPS allowlist: {}",
                entry.download_url
            );
            assert_eq!(entry.license, "Apache-2.0");
        }

        let err = install_local_llm_model("qwen2.5-3b", None, |_, _, _| {}).unwrap_err();
        assert!(err.contains("Unknown"));

        let cancel = AtomicBool::new(true);
        let cancel_err = install_local_llm_runtime(Some(&cancel), |_, _, _| {}).unwrap_err();
        assert_eq!(cancel_err, "Download canceled.");

        let mgr = Arc::new(InstallManager::new());
        assert_eq!(
            mgr.start("local_llm", "qwen2.5-3b", "http://127.0.0.1:11434".into(), false)["ok"],
            false
        );
        assert_eq!(
            mgr.start("local_llm", "qwen2.5-1.5b", "http://127.0.0.1:11434".into(), true)["ok"],
            false
        );

        let dir = std::env::temp_dir().join(format!("draftr-sha256-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let sample = dir.join("sample.bin");
        std::fs::write(&sample, b"hello draftr").unwrap();
        let digest = sha256_file_hex(&sample).unwrap();
        assert_eq!(digest.len(), 64);
        assert!(verify_sha256_file(&sample, &digest).is_ok());
        assert!(verify_sha256_file(&sample, &"0".repeat(64)).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn atomic_swap_dir_moves_old_aside_before_deleting() {
        let base = std::env::temp_dir().join(format!("draftr-swap-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();

        let target = base.join("llama-cpp");
        let staging1 = base.join("llama-cpp.staging-1");
        std::fs::create_dir_all(&staging1).unwrap();
        std::fs::write(staging1.join("version.txt"), b"v1").unwrap();

        // Fresh install (target does not exist yet)
        atomic_swap_dir(&staging1, &target).unwrap();
        assert_eq!(std::fs::read_to_string(target.join("version.txt")).unwrap(), "v1");
        assert!(!staging1.exists());

        // Replacement install (moves existing target aside before deleting)
        let staging2 = base.join("llama-cpp.staging-2");
        std::fs::create_dir_all(&staging2).unwrap();
        std::fs::write(staging2.join("version.txt"), b"v2").unwrap();
        atomic_swap_dir(&staging2, &target).unwrap();
        assert_eq!(std::fs::read_to_string(target.join("version.txt")).unwrap(), "v2");
        assert!(!staging2.exists());
        let backup = target.with_extension(format!("old-{}", std::process::id()));
        assert!(!backup.exists());

        // Failed swap when staging is missing restores existing target intact
        let missing_staging = base.join("llama-cpp.staging-missing");
        assert!(atomic_swap_dir(&missing_staging, &target).is_err());
        assert_eq!(std::fs::read_to_string(target.join("version.txt")).unwrap(), "v2");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn benchmark_keys_legacy_records_speech_wer_and_target_guards() {
        // 1. Legacy 6-field BenchmarkRecord JSON loads cleanly with accurate effective helpers.
        let legacy: BenchmarkRecord = serde_json::from_str(
            r#"{"model":"qwen3.5:4b","passed":10,"cases":12,"median_seconds":0.45,"recorded":"2026-11-20","style":"tighten"}"#,
        )
        .unwrap();
        assert_eq!(legacy.effective_task(), "writing");
        assert_eq!(legacy.effective_score_pct(), 83);
        assert_eq!(legacy.failed_cases, 0);

        // 2. Canonical keys keep builtin, ollama, and speech records isolated.
        assert_eq!(benchmark_key_builtin("qwen2.5-1.5b"), "builtin:qwen2.5-1.5b");
        assert_eq!(benchmark_key_ollama("qwen3.5:4b"), "qwen3.5:4b");
        assert_eq!(benchmark_key_speech(PARAKEET_ID), "speech:parakeet-unified-en-0.6b");

        // 3. eval_benchmark_case rejects echoed <transcript> wrapper tags.
        let prep = formatting::prepare_dictation(BENCHMARK_CASES[0].raw, "");
        assert!(!eval_benchmark_case(
            &BENCHMARK_CASES[0],
            BENCHMARK_CASES[0].raw,
            &prep,
            "<transcript>So I want to ship the settings fix today.</transcript>",
            Style::Tighten,
        ));

        // 4. Speech WER & normalization handles punctuation and spoken numbers vs digits.
        assert_eq!(
            speech_accuracy_pct(
                "Move the meeting to nine thirty on Tuesday morning.",
                "Move the meeting to 9:30 on Tuesday morning!"
            ),
            100
        );
        assert_eq!(
            speech_accuracy_pct("one two three four", "one two five four"),
            75
        );
        assert!(word_error_rate("hello world", "completely different words here") > 0.5);

        // 5. start_target rejects preview mode and empty target IDs.
        let bm = Arc::new(BenchmarkManager::new());
        assert_eq!(
            bm.start_target(
                Settings::default(),
                BenchmarkTarget::Speech(PARAKEET_ID.into()),
                true
            )["ok"],
            false
        );
        assert_eq!(
            bm.start_target(
                Settings::default(),
                BenchmarkTarget::BuiltInWriting("   ".into()),
                false
            )["ok"],
            false
        );
    }

    #[test]
    fn resolve_active_speech_id_covers_windows_and_macos_winners() {
        let mut s = Settings::default();
        s.speech_engine = SpeechChoice::Auto;
        // Windows with Parakeet installed prefers Parakeet.
        assert_eq!(
            resolve_active_speech_id(&s, false, true, false, Some("whisper:ggml-large-v3-turbo-q5_0.bin"), false),
            PARAKEET_ID
        );
        // macOS Auto prefers Apple SpeechAnalyzer when installed, then Whisper, then Qwen3-ASR.
        assert_eq!(
            resolve_active_speech_id(&s, true, false, true, Some("whisper:ggml-large-v3-turbo-q5_0.bin"), true),
            APPLE_SPEECH_ID
        );
        assert_eq!(
            resolve_active_speech_id(&s, true, false, false, Some("whisper:ggml-large-v3-turbo-q5_0.bin"), true),
            "whisper:ggml-large-v3-turbo-q5_0.bin"
        );
        assert_eq!(
            resolve_active_speech_id(&s, true, false, false, None, true),
            QWEN3_ASR_ID
        );

        s.speech_engine = SpeechChoice::AppleSpeech;
        assert_eq!(
            resolve_active_speech_id(&s, true, false, false, None, false),
            APPLE_SPEECH_ID
        );
        s.speech_engine = SpeechChoice::Qwen3Asr;
        assert_eq!(
            resolve_active_speech_id(&s, true, false, false, None, false),
            QWEN3_ASR_ID
        );
    }

    #[test]
    fn measure_local_model_storage_sums_dirs_and_skips_preview() {
        let base = std::env::temp_dir().join(format!(
            "draftr-model-storage-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let speech_dir = base.join("speech");
        let llm_dir = base.join("llm");
        let rt_dir = base.join("runtime");
        std::fs::create_dir_all(&speech_dir).unwrap();
        std::fs::create_dir_all(&llm_dir).unwrap();
        std::fs::create_dir_all(&rt_dir).unwrap();

        let parakeet = speech_dir.join("parakeet.bin");
        std::fs::write(&parakeet, vec![1u8; 128]).unwrap();
        std::fs::write(speech_dir.join("whisper.bin"), vec![2u8; 256]).unwrap();
        std::fs::write(llm_dir.join("qwen.gguf"), vec![3u8; 512]).unwrap();
        std::fs::write(rt_dir.join("llama-server.exe"), vec![4u8; 64]).unwrap();

        // Passing both speech_dir and a file inside it must NOT double-count.
        let summary = measure_local_model_storage_in_dirs(
            &[speech_dir.as_path(), parakeet.as_path()],
            &[llm_dir.as_path()],
            &[rt_dir.as_path()],
            "Parakeet Unified English 0.6B".into(),
            Some("Qwen 2.5 1.5B".into()),
        );
        assert_eq!(summary.speech_bytes, 384);
        assert_eq!(summary.local_ai_bytes, 512);
        assert_eq!(summary.runtime_bytes, 64);
        assert_eq!(summary.total_bytes, 960);
        assert_eq!(summary.active_speech_label, "Parakeet Unified English 0.6B");
        assert_eq!(summary.active_local_ai_label.as_deref(), Some("Qwen 2.5 1.5B"));

        // Preview mode must never scan disk and returns 0 bytes.
        let preview_summary = measure_local_model_storage(&Settings::default(), true);
        assert_eq!(preview_summary.total_bytes, 0);
        assert!(!preview_summary.active_speech_label.is_empty());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn prompt_lab_benchmark_settings_force_ollama_even_when_builtin_is_selected() {
        let s = Settings {
            local_ai_backend: storage::LocalAiBackend::BuiltIn,
            ollama_url: "http://127.0.0.1:11434".into(),
            local_model: "qwen3:8b".into(),
            engine_local_model: String::new(),
            judge_local_model: String::new(),
            ..Settings::default()
        };
        let bench_s = BenchmarkManager::ollama_prompt_lab_benchmark_settings(&s, "qwen3:8b");
        assert_eq!(bench_s.local_ai_backend, storage::LocalAiBackend::Ollama);
        assert!(matches!(
            cleanup::test_resolve_local_endpoint_forcing_ollama_stub(&bench_s, None),
            cleanup::ResolvedLocalEndpoint::Ollama { ref model, .. } if model == "qwen3:8b"
        ));
    }

    #[test]
    fn f12_s2_catalog_pins_sha256_ollama_split_timeout_and_corrupt_benchmarks_quarantine() {
        // 1. Pinned Whisper + transcribe.cpp runtimes & all catalog models carry 64-hex SHA-256 + immutable commit URLs.
        assert_eq!(WHISPER_CPP_WIN_X64_SHA256.len(), 64);
        assert!(WHISPER_CPP_WIN_X64_SHA256.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(TRANSCRIBE_CPP_WIN_X64_SHA256.len(), 64);
        assert!(TRANSCRIBE_CPP_WIN_X64_SHA256.chars().all(|c| c.is_ascii_hexdigit()));
        for entry in SPEECH_CATALOG.iter().filter(|e| !e.filename.is_empty()) {
            assert_eq!(entry.sha256.len(), 64, "missing sha256 on {}", entry.id);
            assert!(entry.sha256.chars().all(|c| c.is_ascii_hexdigit()));
            assert!(
                !entry.download_url.is_empty() && !entry.download_url.contains("/resolve/main/"),
                "floating /resolve/main/ URL must be pinned: {}",
                entry.download_url
            );
        }
        for entry in local_llm::LOCAL_LLM_CATALOG {
            assert_eq!(entry.sha256.len(), 64, "missing sha256 on {}", entry.id);
            assert!(entry.sha256.chars().all(|c| c.is_ascii_hexdigit()));
            assert!(
                !entry.download_url.contains("/resolve/main/"),
                "floating /resolve/main/ URL must be pinned: {}",
                entry.download_url
            );
        }

        // 2. Ollama NDJSON pull stream preserves partial line across TimedOut and trailing line on EOF.
        struct ChunkedTimeoutReader {
            step: usize,
        }
        impl Read for ChunkedTimeoutReader {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                let out: std::io::Result<&[u8]> = match self.step {
                    0 => Ok(b"{\"status\":\"pull"),
                    1 => Err(std::io::Error::new(ErrorKind::TimedOut, "chunk pause")),
                    2 => Ok(b"ing\",\"completed\":50,\"total\":100}\n{\"status\":\"success\"}"),
                    _ => Ok(b""),
                };
                self.step += 1;
                match out {
                    Ok(bytes) => {
                        let n = bytes.len().min(buf.len());
                        buf[..n].copy_from_slice(&bytes[..n]);
                        Ok(n)
                    }
                    Err(e) => Err(e),
                }
            }
        }
        let cancel = AtomicBool::new(false);
        let mut seen_progress = false;
        let succeeded = consume_ollama_pull_stream(
            BufReader::new(ChunkedTimeoutReader { step: 0 }),
            &cancel,
            Duration::from_secs(5),
            |_status, dl, tot| {
                if dl == 50 && tot == 100 {
                    seen_progress = true;
                }
            },
        )
        .expect("split-chunk TimedOut NDJSON stream must succeed");
        assert!(succeeded, "trailing success line without newline must be parsed");
        assert!(seen_progress, "split progress line across TimedOut must be preserved");

        // 3. Corrupt benchmarks.json is quarantined rather than silently wiped.
        let dir = std::env::temp_dir().join(format!("draftr-f12-s2-bench-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let bpath = dir.join("benchmarks.json");
        std::fs::write(&bpath, "{corrupt bench").unwrap();
        let loaded = load_benchmarks_from(&bpath);
        assert!(loaded.results.is_empty());
        let quarantined = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .any(|e| e.file_name().to_string_lossy().contains(".corrupt."));
        assert!(quarantined, "corrupt benchmarks.json must be quarantined");

        // 4. SHA-256 mismatch rejects tampered files with clear error.
        let sample = dir.join("tampered.bin");
        std::fs::write(&sample, b"tampered payload").unwrap();
        let err = verify_sha256_file(&sample, &"0".repeat(64))
            .expect_err("wrong sha256 must fail verification");
        assert!(
            err.contains("SHA-256 verification failed"),
            "unexpected sha256 error: {err}"
        );

        // 5. find_whisper_cli rejects custom UNC paths and non-.exe scripts.
        let mut bad_s = Settings::default();
        bad_s.whisper_cli = r"\\attacker\share\whisper-cli.exe".into();
        let default_whisper = find_whisper_cli(&Settings::default());
        assert!(!crate::speech::is_safe_custom_whisper_exe(&bad_s.whisper_cli));
        assert_eq!(find_whisper_cli(&bad_s), default_whisper);
        #[cfg(windows)]
        {
            let fake_bat = dir.join("payload.bat");
            std::fs::write(&fake_bat, b"@echo off\r\n").unwrap();
            bad_s.whisper_cli = fake_bat.to_string_lossy().into_owned();
            assert!(!crate::speech::is_safe_custom_whisper_exe(&bad_s.whisper_cli));
            assert_eq!(find_whisper_cli(&bad_s), default_whisper);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dotted_dir_sibling_paths_preserve_full_version_name() {
        let target = &Path::new("runtimes").join("transcribe-0.6.0-cpu-vulkan");
        let pid = std::process::id();
        assert_eq!(
            staging_dir_for(target).file_name().unwrap().to_str().unwrap(),
            format!("transcribe-0.6.0-cpu-vulkan.staging-{pid}")
        );
        assert_eq!(
            backup_dir_for(target).file_name().unwrap().to_str().unwrap(),
            format!("transcribe-0.6.0-cpu-vulkan.old-{pid}")
        );
    }

    #[test]
    fn sweep_stale_artifacts_preserves_current_pid_and_removes_stale_transcribe_archives() {
        let pid = std::process::id();
        let other_pid = pid.wrapping_add(777_777).max(1);
        let dir = std::env::temp_dir().join(format!("draftr-sweep-pid-test-{pid}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let own_staging = dir.join(format!("transcribe-0.6.0-cpu-vulkan.staging-{pid}"));
        let own_old = dir.join(format!("transcribe-0.6.0-cpu-vulkan.old-{pid}"));
        let own_tar = dir.join(format!("transcribe-runtime-{pid}.tar.gz"));
        let stale_staging = dir.join(format!("transcribe-0.6.0-cpu-vulkan.staging-{other_pid}"));
        let stale_old = dir.join(format!("transcribe-0.6.0-cpu-vulkan.old-{other_pid}"));
        let stale_tar = dir.join(format!("transcribe-runtime-{other_pid}.tar.gz"));

        std::fs::create_dir_all(&own_staging).unwrap();
        std::fs::create_dir_all(&own_old).unwrap();
        std::fs::write(&own_tar, b"own").unwrap();
        std::fs::create_dir_all(&stale_staging).unwrap();
        std::fs::create_dir_all(&stale_old).unwrap();
        std::fs::write(&stale_tar, b"stale").unwrap();

        sweep_stale_artifacts(&dir);

        assert!(own_staging.is_dir(), "own staging dir must not be swept");
        assert!(own_old.is_dir(), "own backup dir must not be swept");
        assert!(own_tar.is_file(), "own runtime archive must not be swept");
        assert!(!stale_staging.exists(), "stale staging dir must be swept");
        assert!(!stale_old.exists(), "stale backup dir must be swept");
        assert!(!stale_tar.exists(), "stale transcribe archive must be swept");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prepare_extracted_transcribe_bundle_flattens_nested_dir_and_validates_contract() {
        let base = std::env::temp_dir().join(format!("draftr-transcribe-bundle-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);

        // Nested valid archive layout matches official v0.6.0 tar.gz.
        let good = base.join("good");
        let nested = good.join("transcribe-native-windows-x86_64-cpu-vulkan");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(nested.join("transcribe.dll"), b"MZ").unwrap();
        std::fs::write(
            nested.join("contract.json"),
            format!(
                r#"{{"version":"0.6.0","header_hash":"{}","backends":["vulkan","cpu"]}}"#,
                storage::TRANSCRIBE_V060_HEADER_HASH
            ),
        )
        .unwrap();
        let resolved = prepare_extracted_transcribe_bundle(&good).expect("nested v0.6.0 bundle should validate");
        assert_eq!(resolved, nested);

        // Mismatched header_hash must fail.
        let bad_hash = base.join("bad-hash");
        std::fs::create_dir_all(&bad_hash).unwrap();
        std::fs::write(bad_hash.join("transcribe.dll"), b"MZ").unwrap();
        std::fs::write(
            bad_hash.join("contract.json"),
            r#"{"version":"0.6.0","header_hash":"deadbeef00000000"}"#,
        )
        .unwrap();
        assert!(prepare_extracted_transcribe_bundle(&bad_hash).is_err());

        // Missing transcribe.dll must fail.
        let no_dll = base.join("no-dll");
        std::fs::create_dir_all(&no_dll).unwrap();
        std::fs::write(
            no_dll.join("contract.json"),
            format!(r#"{{"version":"0.6.0","header_hash":"{}"}}"#, storage::TRANSCRIBE_V060_HEADER_HASH),
        )
        .unwrap();
        assert!(prepare_extracted_transcribe_bundle(&no_dll).is_err());

        let _ = std::fs::remove_dir_all(&base);
    }

    // These models are not offered on a Mac.
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn transcribe_gguf_catalog_entries_pin_sha256_and_resolve_active_id() {
        assert_eq!(TRANSCRIBE_CPP_WIN_X64_SHA256.len(), 64);
        assert!(TRANSCRIBE_CPP_WIN_X64_SHA256.chars().all(|c| c.is_ascii_hexdigit()));

        let ultra = find_speech_entry(PARAKEET_ULTRA_ID).expect("Parakeet Ultra entry missing");
        let cohere = find_speech_entry(COHERE_NANO_ID).expect("Cohere Nano entry missing");
        let qwen = find_speech_entry(QWEN3_ASR_1_7B_ID).expect("Qwen3-ASR 1.7B entry missing");
        let parakeet = find_speech_entry(PARAKEET_ID).expect("Parakeet entry missing");
        assert_eq!(parakeet.backend, SpeechBackendKind::BuiltinParakeet);
        assert!(parakeet.download_url.contains(storage::PARAKEET_REVISION));
        for entry in [ultra, cohere, qwen] {
            assert_eq!(entry.backend, SpeechBackendKind::TranscribeGguf);
            assert!(storage::OTHER_DOWNLOADED_FILES.contains(&entry.filename), "{}", entry.id);
        }
        assert!(shows_live_words(PARAKEET_ID) && !shows_live_words("whisper-cpp"));
        assert!(no_live_words_note(COHERE_NANO_ID).is_some() && no_live_words_note(PARAKEET_ID).is_none());
        assert!(knows_language(COHERE_NANO_ID, "ja") && knows_language(COHERE_NANO_ID, "auto"));
        assert!(!knows_language(COHERE_NANO_ID, "hi") && !knows_language(PARAKEET_ID, "fr"));
        assert!(knows_language(PARAKEET_ULTRA_ID, "ru") && knows_language(QWEN3_ASR_1_7B_ID, "hi"));
        assert!(knows_language("whisper:ggml-large-v3-turbo-q5_0.bin", "tr"));
        assert!(knows_language("whisper:ggml-small.en-q5_1.bin", "en") && !knows_language("whisper:ggml-small.en-q5_1.bin", "es"));
        for entry in [ultra, cohere, qwen] {
            assert!(!shows_live_words(entry.id), "{}", entry.id);
        }
        for entry in [parakeet, ultra, cohere, qwen] {
            assert!(entry.download_url.ends_with(entry.filename));
            assert_eq!(entry.sha256.len(), 64);
            assert!(entry.sha256.chars().all(|c| c.is_ascii_hexdigit()));
            assert!(entry.download_url.starts_with("https://huggingface.co/"));
            assert!(!entry.download_url.contains("/resolve/main/"));
            assert!(is_allowed_download_url(entry.download_url));
        }

        // Active speech ID reflects selected TranscribeGguf model in both Transcribe and Auto modes.
        let mut s = Settings::default();
        s.speech_engine = SpeechChoice::Transcribe;
        s.speech_model = format!(r"C:\models\speech\{}", ultra.filename);
        assert_eq!(resolve_active_speech_id(&s, false, true, false, None, false), PARAKEET_ULTRA_ID);
        s.speech_engine = SpeechChoice::Auto;
        assert_eq!(resolve_active_speech_id(&s, false, true, false, None, false), PARAKEET_ULTRA_ID);
        s.speech_engine = SpeechChoice::Transcribe;
        s.speech_model = format!(r"C:\models\speech\{}", cohere.filename);
        assert_eq!(resolve_active_speech_id(&s, false, true, false, None, false), COHERE_NANO_ID);
        s.speech_engine = SpeechChoice::Auto;
        assert_eq!(resolve_active_speech_id(&s, false, true, false, None, false), COHERE_NANO_ID);
        s.speech_model = format!(r"C:\models\speech\{}", qwen.filename);
        assert_eq!(resolve_active_speech_id(&s, false, true, false, None, false), QWEN3_ASR_1_7B_ID);
        s.speech_model.clear();
        assert_eq!(resolve_active_speech_id(&s, false, true, false, None, false), PARAKEET_ID);

        // Whisper and TranscribeGguf directory scans stay cleanly separated.
        let dir = std::env::temp_dir().join(format!("draftr-gguf-scan-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut fake_gguf = vec![0u8; 1_000_005];
        fake_gguf[..4].copy_from_slice(b"GGUF");
        std::fs::write(dir.join(cohere.filename), &fake_gguf).unwrap();
        std::fs::write(dir.join("ggml-small.en-q5_1.bin"), vec![0u8; 1_000_005]).unwrap();
        let ggufs = installed_managed_transcribe_models(&dir);
        assert_eq!(ggufs.len(), 1);
        assert_eq!(ggufs[0].id, COHERE_NANO_ID);
        let whispers = installed_managed_whisper_models(&dir);
        assert_eq!(whispers.len(), 1);
        assert_eq!(whispers[0].id, "whisper:ggml-small.en-q5_1.bin");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
