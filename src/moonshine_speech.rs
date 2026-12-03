//! Native macOS arm64 speech-to-text engine backed by Moonshine v2 Medium (245M, MIT).
//!
//! Loads `libmoonshine.dylib` (and its adjacent `@rpath/libonnxruntime.1.23.2.dylib`) directly
//! via Apple `libSystem` `dlopen`/`dlsym` FFI with zero Python runtime dependencies and zero
//! extra Cargo dependencies.

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::{Path, PathBuf};

pub const SAMPLE_RATE: i32 = 16_000;
pub const MOONSHINE_HEADER_VERSION: i32 = 30_000;
pub const MOONSHINE_MODEL_ARCH_MEDIUM_STREAMING: u32 = 5;
pub const MOONSHINE_RUNTIME_DYLIB: &str = "libmoonshine.dylib";
pub const MOONSHINE_ORT_DYLIB: &str = "libonnxruntime.1.23.2.dylib";
pub const MAX_KEYTERMS: usize = 200;

/// All required model files for Moonshine v2 Medium (`medium-streaming-en`).
pub const REQUIRED_MODEL_FILES: &[&str] = &[
    "adapter.ort",
    "cross_kv.ort",
    "decoder_kv.ort",
    "encoder.ort",
    "frontend.model.ort",
    "frontend.weights.ort",
    "streaming_config.json",
    "tokenizer.bin",
];

const ENGINE_LABEL: &str = "Moonshine v2 Medium · CPU";

#[cfg(target_os = "macos")]
const RTLD_NOW: c_int = 0x2;
#[cfg(target_os = "macos")]
const RTLD_LOCAL: c_int = 0x4;

#[cfg(target_os = "macos")]
extern "C" {
    fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    fn dlclose(handle: *mut c_void) -> c_int;
    fn dlerror() -> *const c_char;
}

#[repr(C)]
struct MoonshineOption {
    name: *const c_char,
    value: *const c_char,
}

#[repr(C)]
struct TranscriptLine {
    text: *const c_char,
    audio_data: *const f32,
    audio_data_count: usize,
    start_time: f32,
    duration: f32,
    id: u64,
    is_complete: i8,
    is_updated: i8,
    is_new: i8,
    has_text_changed: i8,
    have_speakers_changed: i8,
    speaker_spans: *const c_void,
    speaker_span_count: u64,
    last_transcription_latency_ms: u32,
    words: *const c_void,
    word_count: u64,
}

#[repr(C)]
struct Transcript {
    lines: *mut TranscriptLine,
    line_count: u64,
}

type FnGetVersion = unsafe extern "C" fn() -> i32;
type FnErrorToString = unsafe extern "C" fn(i32) -> *const c_char;
type FnLoadTranscriberFromFiles = unsafe extern "C" fn(
    *const c_char,
    u32,
    *const MoonshineOption,
    u64,
    i32,
) -> i32;
type FnFreeTranscriber = unsafe extern "C" fn(i32);
type FnTranscribeWithoutStreaming = unsafe extern "C" fn(
    i32,
    *mut f32,
    u64,
    i32,
    u32,
    *mut *mut Transcript,
) -> i32;
type FnTranscriberSetKeyterms = unsafe extern "C" fn(i32, *const c_char) -> i32;

/// Returns the base Draftr data directory matching `storage::data_dir()`.
pub fn default_draftr_dir() -> PathBuf {
    let base = if let Some(dir) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
        PathBuf::from(dir)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(|h| PathBuf::from(h).join("Library").join("Application Support"))
            .unwrap_or_else(std::env::temp_dir)
    } else if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        PathBuf::from(xdg)
    } else if let Some(h) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
        PathBuf::from(h).join(".local").join("share")
    } else {
        std::env::temp_dir()
    };
    base.join("Draftr")
}

/// Default Moonshine native runtime directory:
/// `~/Library/Application Support/Draftr/runtimes/moonshine` on macOS.
pub fn default_runtime_dir() -> PathBuf {
    default_draftr_dir().join("runtimes").join("moonshine")
}

/// Default Moonshine v2 Medium model directory:
/// `~/Library/Application Support/Draftr/models/speech/moonshine-v2-medium` on macOS.
pub fn default_model_dir() -> PathBuf {
    default_draftr_dir()
        .join("models")
        .join("speech")
        .join("moonshine-v2-medium")
}

/// Checks that the Moonshine runtime and v2 Medium weights exist at the default install paths.
pub fn probe() -> Result<String, String> {
    probe_paths(&default_runtime_dir(), &default_model_dir())
}

/// Checks that the Moonshine runtime and v2 Medium weights exist under `runtime_dir` and `model_dir`.
pub fn probe_paths(runtime_dir: &Path, model_dir: &Path) -> Result<String, String> {
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (runtime_dir, model_dir);
        return Err("Moonshine native runtime is only supported on macOS arm64.".into());
    }

    #[cfg(target_os = "macos")]
    {
        if !runtime_dir.join(MOONSHINE_RUNTIME_DYLIB).is_file() {
            return Err(format!(
                "Moonshine runtime missing: {} not found in {}",
                MOONSHINE_RUNTIME_DYLIB,
                runtime_dir.display()
            ));
        }
        if !runtime_dir.join(MOONSHINE_ORT_DYLIB).is_file() {
            return Err(format!(
                "Moonshine ONNX Runtime missing: {} not found in {}",
                MOONSHINE_ORT_DYLIB,
                runtime_dir.display()
            ));
        }
        if !model_dir.is_dir() {
            return Err(format!(
                "Moonshine v2 Medium model folder not found: {}",
                model_dir.display()
            ));
        }
        for file in REQUIRED_MODEL_FILES {
            if !model_dir.join(file).is_file() {
                return Err(format!(
                    "Moonshine v2 Medium model file missing: {} in {}",
                    file,
                    model_dir.display()
                ));
            }
        }
        Ok(ENGINE_LABEL.into())
    }
}

/// Persistent in-process Moonshine v2 Medium ASR engine.
pub struct MoonshineEngine {
    #[cfg(target_os = "macos")]
    lib_handle: *mut c_void,
    transcriber_handle: i32,
    #[cfg(target_os = "macos")]
    error_to_string: FnErrorToString,
    #[cfg(target_os = "macos")]
    free_transcriber: FnFreeTranscriber,
    #[cfg(target_os = "macos")]
    transcribe_without_streaming: FnTranscribeWithoutStreaming,
    #[cfg(target_os = "macos")]
    set_keyterms: FnTranscriberSetKeyterms,
    last_keyterms: String,
}

// Moonshine's C API serializes calls on a single transcriber handle internally and is
// documented as thread-safe across threads.
unsafe impl Send for MoonshineEngine {}

impl MoonshineEngine {
    /// Probes default paths without loading weights.
    pub fn probe() -> Result<String, String> {
        probe()
    }

    /// Loads `libmoonshine.dylib` and the Moonshine v2 Medium model weights from default paths.
    pub fn spawn() -> Result<Self, String> {
        Self::spawn_from_paths(&default_runtime_dir(), &default_model_dir())
    }

    /// Loads `libmoonshine.dylib` and Moonshine v2 Medium weights from explicit directories.
    pub fn spawn_from_paths(runtime_dir: &Path, model_dir: &Path) -> Result<Self, String> {
        probe_paths(runtime_dir, model_dir)?;

        #[cfg(not(target_os = "macos"))]
        {
            let _ = (runtime_dir, model_dir);
            return Err("Moonshine native runtime is only supported on macOS arm64.".into());
        }

        #[cfg(target_os = "macos")]
        unsafe {
            let dylib_path = runtime_dir.join(MOONSHINE_RUNTIME_DYLIB);
            let c_dylib = CString::new(dylib_path.to_string_lossy().as_bytes())
                .map_err(|_| "Moonshine runtime path contains interior NUL byte".to_string())?;
            let lib_handle = dlopen(c_dylib.as_ptr(), RTLD_NOW | RTLD_LOCAL);
            if lib_handle.is_null() {
                return Err(format!("couldn't load {MOONSHINE_RUNTIME_DYLIB}: {}", last_dlerror()));
            }

            let load_all = || -> Result<Self, String> {
                let get_version: FnGetVersion = resolve_sym(lib_handle, b"moonshine_get_version\0")?;
                let error_to_string: FnErrorToString =
                    resolve_sym(lib_handle, b"moonshine_error_to_string\0")?;
                let load_from_files: FnLoadTranscriberFromFiles =
                    resolve_sym(lib_handle, b"moonshine_load_transcriber_from_files\0")?;
                let free_transcriber: FnFreeTranscriber =
                    resolve_sym(lib_handle, b"moonshine_free_transcriber\0")?;
                let transcribe_without_streaming: FnTranscribeWithoutStreaming =
                    resolve_sym(lib_handle, b"moonshine_transcribe_without_streaming\0")?;
                let set_keyterms: FnTranscriberSetKeyterms =
                    resolve_sym(lib_handle, b"moonshine_transcriber_set_keyterms\0")?;

                let ver = get_version();
                if ver < MOONSHINE_HEADER_VERSION {
                    return Err(format!(
                        "libmoonshine version {ver} is older than required {MOONSHINE_HEADER_VERSION}"
                    ));
                }

                let c_model_dir = CString::new(model_dir.to_string_lossy().as_bytes())
                    .map_err(|_| "Moonshine model path contains interior NUL byte".to_string())?;

                // CPU-only is Moonshine's recommended default on macOS (CoreML EP fails on
                // dynamic empty k_self cache shapes in decoder_kv.ort).
                let handle = load_from_files(
                    c_model_dir.as_ptr(),
                    MOONSHINE_MODEL_ARCH_MEDIUM_STREAMING,
                    std::ptr::null(),
                    0,
                    MOONSHINE_HEADER_VERSION,
                );
                if handle < 0 {
                    let msg = c_error_str(error_to_string, handle);
                    return Err(format!("failed to load Moonshine v2 Medium: {msg}"));
                }

                Ok(Self {
                    lib_handle,
                    transcriber_handle: handle,
                    error_to_string,
                    free_transcriber,
                    transcribe_without_streaming,
                    set_keyterms,
                    last_keyterms: String::new(),
                })
            };

            match load_all() {
                Ok(engine) => Ok(engine),
                Err(err) => {
                    let _ = dlclose(lib_handle);
                    Err(err)
                }
            }
        }
    }

    /// Transcribes 16 kHz mono float PCM (`[-1.0, 1.0]`), applying contextual biasing from `vocab`.
    pub fn transcribe(&mut self, samples: &[f32], vocab: &str) -> Result<String, String> {
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (samples, vocab);
            return Err("Moonshine native runtime is only supported on macOS arm64.".into());
        }

        #[cfg(target_os = "macos")]
        {
            if samples.is_empty() || rms(samples) < 1e-4 {
                return Ok(String::new());
            }

            let keyterms = format_keyterms(vocab);
            if keyterms != self.last_keyterms {
                let c_terms = CString::new(keyterms.as_str())
                    .map_err(|_| "vocab contains invalid NUL byte".to_string())?;
                let rc = unsafe { (self.set_keyterms)(self.transcriber_handle, c_terms.as_ptr()) };
                if rc != 0 {
                    let msg = unsafe { c_error_str(self.error_to_string, rc) };
                    return Err(format!("moonshine_transcriber_set_keyterms failed: {msg}"));
                }
                self.last_keyterms = keyterms;
            }

            let mut clean = sanitize_audio(samples);
            let mut transcript: *mut Transcript = std::ptr::null_mut();
            let rc = unsafe {
                (self.transcribe_without_streaming)(
                    self.transcriber_handle,
                    clean.as_mut_ptr(),
                    clean.len() as u64,
                    SAMPLE_RATE,
                    0,
                    &mut transcript,
                )
            };
            if rc != 0 {
                let msg = unsafe { c_error_str(self.error_to_string, rc) };
                return Err(format!("Moonshine transcription failed: {msg}"));
            }
            if transcript.is_null() {
                return Ok(String::new());
            }

            let lines = unsafe {
                let t = &*transcript;
                if t.lines.is_null() || t.line_count == 0 {
                    &[][..]
                } else {
                    std::slice::from_raw_parts(t.lines, t.line_count as usize)
                }
            };
            let mut parts = Vec::with_capacity(lines.len());
            for line in lines {
                if line.text.is_null() {
                    continue;
                }
                let s = unsafe { CStr::from_ptr(line.text) }
                    .to_string_lossy()
                    .trim()
                    .to_owned();
                if !s.is_empty() {
                    parts.push(s);
                }
            }
            Ok(parts.join(" "))
        }
    }
}

impl Drop for MoonshineEngine {
    fn drop(&mut self) {
        #[cfg(target_os = "macos")]
        unsafe {
            if self.transcriber_handle >= 0 {
                (self.free_transcriber)(self.transcriber_handle);
                self.transcriber_handle = -1;
            }
            if !self.lib_handle.is_null() {
                let _ = dlclose(self.lib_handle);
                self.lib_handle = std::ptr::null_mut();
            }
        }
    }
}

#[cfg(target_os = "macos")]
unsafe fn resolve_sym<T: Copy>(handle: *mut c_void, name: &[u8]) -> Result<T, String> {
    let sym = dlsym(handle, name.as_ptr() as *const c_char);
    if sym.is_null() {
        let sym_name = CStr::from_bytes_with_nul(name)
            .map(|c| c.to_string_lossy().into_owned())
            .unwrap_or_else(|_| "unknown".into());
        return Err(format!("missing symbol {sym_name} in {MOONSHINE_RUNTIME_DYLIB}: {}", last_dlerror()));
    }
    Ok(std::mem::transmute_copy(&sym))
}

#[cfg(target_os = "macos")]
unsafe fn last_dlerror() -> String {
    let p = dlerror();
    if p.is_null() {
        "unknown dlopen error".into()
    } else {
        CStr::from_ptr(p).to_string_lossy().into_owned()
    }
}

#[cfg(target_os = "macos")]
unsafe fn c_error_str(err_fn: FnErrorToString, code: i32) -> String {
    let p = err_fn(code);
    if p.is_null() {
        format!("error code {code}")
    } else {
        format!("{} ({code})", CStr::from_ptr(p).to_string_lossy())
    }
}

fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples
        .iter()
        .map(|&s| {
            let v = if s.is_finite() { s as f64 } else { 0.0 };
            v * v
        })
        .sum();
    (sum_sq / samples.len() as f64).sqrt() as f32
}

fn sanitize_audio(samples: &[f32]) -> Vec<f32> {
    samples
        .iter()
        .map(|&s| if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 })
        .collect()
}

/// Formats Draftr's vocabulary string into Moonshine's comma-separated `keyterms` list.
/// Preserves the first-seen casing, deduplicates case-insensitively, strips NULs, and caps at
/// `MAX_KEYTERMS` (200) to avoid degrading baseline accuracy.
pub fn format_keyterms(vocab: &str) -> String {
    let mut terms: Vec<String> = Vec::new();
    let mut seen_lower: Vec<String> = Vec::new();
    for raw in vocab.split([',', '\n', ';']) {
        let cleaned = raw.replace('\0', "");
        let term = cleaned.trim();
        if term.is_empty() {
            continue;
        }
        let lower = term.to_lowercase();
        if seen_lower.iter().any(|s| s == &lower) {
            continue;
        }
        seen_lower.push(lower);
        terms.push(term.to_owned());
        if terms.len() >= MAX_KEYTERMS {
            break;
        }
    }
    terms.join(",")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    fn temp_dir(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "draftr-moonshine-test-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn c_abi_struct_layout_matches_header_v30000() {
        assert_eq!(size_of::<TranscriptLine>(), 88);
        assert_eq!(size_of::<Transcript>(), 16);
        assert_eq!(offset_of!(TranscriptLine, text), 0);
        assert_eq!(offset_of!(TranscriptLine, audio_data), 8);
        assert_eq!(offset_of!(TranscriptLine, audio_data_count), 16);
        assert_eq!(offset_of!(TranscriptLine, start_time), 24);
        assert_eq!(offset_of!(TranscriptLine, duration), 28);
        assert_eq!(offset_of!(TranscriptLine, id), 32);
        assert_eq!(offset_of!(TranscriptLine, is_complete), 40);
        assert_eq!(offset_of!(TranscriptLine, speaker_spans), 48);
        assert_eq!(offset_of!(TranscriptLine, last_transcription_latency_ms), 64);
        assert_eq!(offset_of!(TranscriptLine, words), 72);
        assert_eq!(offset_of!(TranscriptLine, word_count), 80);
    }

    #[test]
    fn format_keyterms_normalizes_dedups_and_caps() {
        assert_eq!(format_keyterms(""), "");
        assert_eq!(
            format_keyterms(" Draftr, moonshine\nDRAFTR ; macOS \0 "),
            "Draftr,moonshine,macOS"
        );
        let many = (0..250).map(|i| format!("term{i}")).collect::<Vec<_>>().join(",");
        let capped = format_keyterms(&many);
        assert_eq!(capped.split(',').count(), MAX_KEYTERMS);
    }

    #[test]
    fn sanitize_audio_clamps_and_zeroes_non_finite() {
        let out = sanitize_audio(&[0.5, f32::NAN, f32::INFINITY, -1.5, 2.0]);
        assert_eq!(out, vec![0.5, 0.0, 0.0, -1.0, 1.0]);
        assert_eq!(rms(&[0.0; 100]), 0.0);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn probe_paths_validates_runtime_and_model_files() {
        let rt = temp_dir("rt");
        let mdl = temp_dir("mdl");

        let err = probe_paths(&rt, &mdl).unwrap_err();
        assert!(err.contains(MOONSHINE_RUNTIME_DYLIB));

        std::fs::write(rt.join(MOONSHINE_RUNTIME_DYLIB), b"stub").unwrap();
        let err = probe_paths(&rt, &mdl).unwrap_err();
        assert!(err.contains(MOONSHINE_ORT_DYLIB));

        std::fs::write(rt.join(MOONSHINE_ORT_DYLIB), b"stub").unwrap();
        for f in REQUIRED_MODEL_FILES {
            if *f != "tokenizer.bin" {
                std::fs::write(mdl.join(f), b"stub").unwrap();
            }
        }
        let err = probe_paths(&rt, &mdl).unwrap_err();
        assert!(err.contains("tokenizer.bin"));

        std::fs::write(mdl.join("tokenizer.bin"), b"stub").unwrap();
        assert_eq!(probe_paths(&rt, &mdl).unwrap(), ENGINE_LABEL);

        let _ = std::fs::remove_dir_all(&rt);
        let _ = std::fs::remove_dir_all(&mdl);
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires installed Moonshine v2 Medium runtime & weights and /usr/bin/say"]
    fn moonshine_live_smoke() {
        let label = MoonshineEngine::probe().expect("probe should succeed when installed");
        assert_eq!(label, ENGINE_LABEL);

        let t0 = std::time::Instant::now();
        let mut engine = MoonshineEngine::spawn().expect("spawn should load Moonshine v2 Medium");
        let load_ms = t0.elapsed().as_millis();

        assert_eq!(engine.transcribe(&[], "").unwrap(), "");
        assert_eq!(engine.transcribe(&vec![0.0; 16_000], "").unwrap(), "");

        let wav = std::env::temp_dir().join(format!("draftr-moonshine-smoke-{}.wav", std::process::id()));
        let status = std::process::Command::new("/usr/bin/say")
            .args(["-o"])
            .arg(&wav)
            .args(["--data-format=LEI16@16000", "--channels=1", "Hello Draftr, testing Moonshine version two medium."])
            .status()
            .expect("/usr/bin/say should run");
        assert!(status.success());

        let bytes = std::fs::read(&wav).unwrap();
        let _ = std::fs::remove_file(&wav);
        let mut pos = 12usize;
        let mut samples = Vec::new();
        while pos + 8 <= bytes.len() {
            let chunk_sz = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().unwrap()) as usize;
            if &bytes[pos..pos + 4] == b"data" {
                let data = &bytes[pos + 8..(pos + 8 + chunk_sz).min(bytes.len())];
                for pair in data.chunks_exact(2) {
                    let s = i16::from_le_bytes([pair[0], pair[1]]);
                    samples.push(s as f32 / 32768.0);
                }
                break;
            }
            pos += 8 + chunk_sz + (chunk_sz & 1);
        }
        assert!(!samples.is_empty());

        let t1 = std::time::Instant::now();
        let text = engine.transcribe(&samples, "Draftr, Moonshine").unwrap();
        let infer1_ms = t1.elapsed().as_millis();
        let t2 = std::time::Instant::now();
        let text2 = engine.transcribe(&samples, "Draftr, Moonshine").unwrap();
        let infer2_ms = t2.elapsed().as_millis();
        println!("load={load_ms}ms infer1={infer1_ms}ms infer2={infer2_ms}ms text={text:?}");
        assert!(text.to_lowercase().contains("draft"), "expected draft/Draftr in {text:?}");
        assert!(text.to_lowercase().contains("moonshine"), "expected Moonshine in {text:?}");
        assert_eq!(text, text2);
    }
}
