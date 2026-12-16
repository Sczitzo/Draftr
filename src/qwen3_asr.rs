//! Native Qwen3-ASR 0.6B speech-to-text backend via persistent stdio server
//! (`draftr-qwen3-asr-server`, built from MIT-licensed `antirez/qwen-asr` + Apple Accelerate BLAS)
//! and Apache-2.0 `Qwen/Qwen3-ASR-0.6B` weights.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use crate::speech::{rms, split_chunks_max, SAMPLE_RATE};

pub const QWEN3_ASR_MODEL_DIR_NAME: &str = "qwen3-asr-0.6b";
pub const QWEN3_ASR_SERVER_BIN_NAME: &str = if cfg!(windows) {
    "draftr-qwen3-asr-server.exe"
} else {
    "draftr-qwen3-asr-server"
};

/// Maximum slice sent in a single request (25 s keeps encoder & KV cache memory bounded on 8 GB Macs).
pub const QWEN_MAX_CHUNK_SAMPLES: usize = 25 * SAMPLE_RATE;
pub const QWEN_SEARCH_MIN_SAMPLES: usize = 20 * SAMPLE_RATE;
/// Minimum non-silent clip length (0.2 s) so mel spectrogram & 3x stride-2 conv stem always have frames.
const QWEN_MIN_CHUNK_SAMPLES: usize = SAMPLE_RATE / 5;
const QWEN_STARTUP_TIMEOUT: Duration = Duration::from_secs(30);
const QWEN_STDERR_CAP: usize = 8 * 1024;
const QWEN_MIN_SAFETENSORS_BYTES: u64 = 100 * 1024 * 1024;

pub fn runtime_dir() -> PathBuf {
    crate::storage::data_dir().join("runtimes").join("qwen3-asr")
}

pub fn server_exe_path() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if let Some(contents_dir) = dir.parent() {
                let bundled = contents_dir.join("Helpers").join(QWEN3_ASR_SERVER_BIN_NAME);
                if is_runtime_installed(&bundled) {
                    return bundled;
                }
            }
            let sibling = dir.join(QWEN3_ASR_SERVER_BIN_NAME);
            if is_runtime_installed(&sibling) {
                return sibling;
            }
        }
    }
    let managed = runtime_dir().join(QWEN3_ASR_SERVER_BIN_NAME);
    if is_runtime_installed(&managed) {
        return managed;
    }
    #[cfg(not(windows))]
    if let Some(sys_exe) = crate::storage::find_system_exe(QWEN3_ASR_SERVER_BIN_NAME) {
        if is_runtime_installed(&sys_exe) {
            return sys_exe;
        }
    }
    managed
}

pub fn model_dir() -> PathBuf {
    crate::models::speech_models_dir().join(QWEN3_ASR_MODEL_DIR_NAME)
}

/// Verifies that the required Qwen3-ASR 0.6B config, tokenizer, and safetensors weight files exist.
pub fn is_model_installed(dir: &Path) -> bool {
    if !dir.join("config.json").is_file()
        || !dir.join("vocab.json").is_file()
        || !dir.join("merges.txt").is_file()
    {
        return false;
    }
    let single = dir.join("model.safetensors");
    if let Ok(meta) = std::fs::metadata(&single) {
        return meta.is_file() && meta.len() >= QWEN_MIN_SAFETENSORS_BYTES;
    }
    dir.join("model.safetensors.index.json").is_file()
}

pub fn is_runtime_installed(exe: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(exe)
            .map(|m| m.is_file() && (m.permissions().mode() & 0o111) != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        exe.is_file()
    }
}

/// Maps Draftr's configured language code (e.g. `"en"`, `"zh"`, `"auto"`) to the full English
/// language name expected by `qwen_asr --language`, or `None` for automatic language detection.
pub fn map_language_to_qwen(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "" | "auto" => None,
        "zh" | "chinese" => Some("Chinese"),
        "en" | "english" => Some("English"),
        "yue" | "cantonese" => Some("Cantonese"),
        "ar" | "arabic" => Some("Arabic"),
        "de" | "german" => Some("German"),
        "fr" | "french" => Some("French"),
        "es" | "spanish" => Some("Spanish"),
        "pt" | "portuguese" => Some("Portuguese"),
        "id" | "indonesian" => Some("Indonesian"),
        "it" | "italian" => Some("Italian"),
        "ko" | "korean" => Some("Korean"),
        "ru" | "russian" => Some("Russian"),
        "th" | "thai" => Some("Thai"),
        "vi" | "vietnamese" => Some("Vietnamese"),
        "ja" | "japanese" => Some("Japanese"),
        "tr" | "turkish" => Some("Turkish"),
        "hi" | "hindi" => Some("Hindi"),
        "ms" | "malay" => Some("Malay"),
        "nl" | "dutch" => Some("Dutch"),
        "sv" | "swedish" => Some("Swedish"),
        "da" | "danish" => Some("Danish"),
        "fi" | "finnish" => Some("Finnish"),
        "pl" | "polish" => Some("Polish"),
        "cs" | "czech" => Some("Czech"),
        "fil" | "tl" | "filipino" => Some("Filipino"),
        "fa" | "persian" => Some("Persian"),
        "el" | "greek" => Some("Greek"),
        "ro" | "romanian" => Some("Romanian"),
        "hu" | "hungarian" => Some("Hungarian"),
        "mk" | "macedonian" => Some("Macedonian"),
        _ => None,
    }
}

/// Formats Draftr's custom dictionary / vocabulary hint as a concise system prompt for Qwen3-ASR.
pub fn format_vocab_prompt(vocab: &str) -> String {
    let cleaned: String = vocab
        .chars()
        .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let body: String = trimmed.chars().take(460).collect();
    format!("Preserve spelling: {}", body.trim())
}

fn default_threads() -> i32 {
    if let Some(perf) = crate::storage::apple_perf_core_count() {
        return perf.clamp(1, 32);
    }
    std::thread::available_parallelism()
        .map(|n| n.get() as i32)
        .unwrap_or(4)
        .clamp(1, 32)
}

fn spawn_stderr_ring(stderr: ChildStderr) -> Arc<Mutex<VecDeque<u8>>> {
    let ring = Arc::new(Mutex::new(VecDeque::with_capacity(1024)));
    let sink = Arc::clone(&ring);
    let _ = std::thread::Builder::new()
        .name("qwen3-asr-stderr".into())
        .spawn(move || {
            let mut reader = stderr;
            let mut buf = [0u8; 1024];
            while let Ok(n) = reader.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let mut g = sink.lock().unwrap_or_else(|e| e.into_inner());
                for &b in &buf[..n] {
                    if g.len() >= QWEN_STDERR_CAP {
                        g.pop_front();
                    }
                    g.push_back(b);
                }
            }
        });
    ring
}

fn read_stderr_tail(ring: &Arc<Mutex<VecDeque<u8>>>) -> String {
    let bytes: Vec<u8> = ring.lock().unwrap_or_else(|e| e.into_inner()).iter().copied().collect();
    String::from_utf8_lossy(&bytes)
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("")
        .trim()
        .to_owned()
}

pub struct Qwen3AsrEngine {
    server_exe: PathBuf,
    model_dir: PathBuf,
    threads: i32,
    language: String,
    child: Child,
    stdin: Option<BufWriter<ChildStdin>>,
    stdout: Option<BufReader<ChildStdout>>,
    stderr_ring: Option<Arc<Mutex<VecDeque<u8>>>>,
}

impl Qwen3AsrEngine {
    pub fn label(&self) -> String {
        "Qwen3-ASR 0.6B · Accelerate".into()
    }

    pub fn language(&self) -> &str {
        &self.language
    }

    pub fn probe() -> Result<String, String> {
        Self::probe_paths(&server_exe_path(), &model_dir())
    }

    pub fn probe_paths(exe: &Path, model: &Path) -> Result<String, String> {
        if !is_runtime_installed(exe) {
            return Err(format!(
                "Qwen3-ASR server runtime wasn't found at {}",
                exe.display()
            ));
        }
        if !is_model_installed(model) {
            return Err(format!(
                "Qwen3-ASR 0.6B model files weren't found in {}",
                model.display()
            ));
        }
        Ok("Qwen3-ASR 0.6B · Accelerate".into())
    }

    pub fn spawn(language: &str) -> Result<Self, String> {
        let exe = server_exe_path();
        let model = model_dir();
        Self::probe_paths(&exe, &model)?;
        Self::spawn_with_paths(&exe, &model, default_threads(), language)
    }

    pub fn spawn_with_paths(
        server_exe: &Path,
        model_dir: &Path,
        threads: i32,
        language: &str,
    ) -> Result<Self, String> {
        let threads = threads.clamp(1, 32);
        let norm_lang = crate::storage::normalize_speech_language(language);

        let mut cmd = Command::new(server_exe);
        cmd.arg("-d")
            .arg(model_dir)
            .arg("-t")
            .arg(threads.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(dir) = server_exe.parent() {
            cmd.current_dir(dir);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("couldn't start draftr-qwen3-asr-server: {e}"))?;
        let child_pid = child.id();
        #[cfg(target_os = "macos")]
        crate::winput::register_child_pid(child_pid);

        let stdin = child
            .stdin
            .take()
            .map(BufWriter::new)
            .ok_or_else(|| "draftr-qwen3-asr-server stdin unavailable".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "draftr-qwen3-asr-server stdout unavailable".to_string())?;
        let stderr_ring = child.stderr.take().map(spawn_stderr_ring);

        let (tx, rx) = mpsc::sync_channel::<Result<(BufReader<ChildStdout>, String), String>>(1);
        std::thread::Builder::new()
            .name("qwen3-asr-ready".into())
            .spawn(move || {
                let mut reader = BufReader::new(stdout);
                let mut line = String::new();
                match reader.read_line(&mut line) {
                    Ok(0) => {
                        let _ = tx.send(Err("draftr-qwen3-asr-server closed stdout during startup".into()));
                    }
                    Ok(_) => {
                        let _ = tx.send(Ok((reader, line)));
                    }
                    Err(e) => {
                        let _ = tx.send(Err(format!("failed reading draftr-qwen3-asr-server startup: {e}")));
                    }
                }
            })
            .map_err(|e| format!("couldn't spawn startup waiter thread: {e}"))?;

        let deadline = Instant::now() + QWEN_STARTUP_TIMEOUT;
        loop {
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(Ok((reader, line))) => {
                    if line.trim() == "READY" {
                        return Ok(Self {
                            server_exe: server_exe.to_path_buf(),
                            model_dir: model_dir.to_path_buf(),
                            threads,
                            language: norm_lang,
                            child,
                            stdin: Some(stdin),
                            stdout: Some(reader),
                            stderr_ring,
                        });
                    }
                    Self::kill_child(&mut child);
                    let tail = stderr_ring
                        .as_ref()
                        .map(read_stderr_tail)
                        .filter(|s| !s.is_empty());
                    return Err(match tail {
                        Some(msg) => format!(
                            "unexpected draftr-qwen3-asr-server handshake {:?}: {msg}",
                            line.trim()
                        ),
                        None => format!("unexpected draftr-qwen3-asr-server handshake {:?}", line.trim()),
                    });
                }
                Ok(Err(err)) => {
                    Self::kill_child(&mut child);
                    let tail = stderr_ring
                        .as_ref()
                        .map(read_stderr_tail)
                        .filter(|s| !s.is_empty());
                    return Err(match tail {
                        Some(msg) => format!("{err}: {msg}"),
                        None => err,
                    });
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    Self::kill_child(&mut child);
                    return Err("draftr-qwen3-asr-server startup waiter disconnected".into());
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if let Ok(Some(status)) = child.try_wait() {
                        #[cfg(target_os = "macos")]
                        crate::winput::unregister_child_pid(child_pid);
                        let tail = stderr_ring
                            .as_ref()
                            .map(read_stderr_tail)
                            .filter(|s| !s.is_empty());
                        return Err(match tail {
                            Some(msg) => format!("draftr-qwen3-asr-server exited ({status}): {msg}"),
                            None => format!("draftr-qwen3-asr-server exited ({status})"),
                        });
                    }
                    if Instant::now() >= deadline {
                        Self::kill_child(&mut child);
                        let tail = stderr_ring
                            .as_ref()
                            .map(read_stderr_tail)
                            .filter(|s| !s.is_empty());
                        return Err(match tail {
                            Some(msg) => format!("timed out waiting for Qwen3-ASR READY: {msg}"),
                            None => "timed out waiting for Qwen3-ASR READY".into(),
                        });
                    }
                }
            }
        }
    }

    pub fn set_language(&mut self, language: &str) {
        self.language = crate::storage::normalize_speech_language(language);
    }

    pub fn transcribe(&mut self, samples: &[f32], vocab: &str) -> Result<String, String> {
        if samples.is_empty() || rms(samples) < 1e-4 {
            return Ok(String::new());
        }

        let lang_name = map_language_to_qwen(&self.language).unwrap_or("");
        let prompt = format_vocab_prompt(vocab);
        let mut parts = Vec::new();

        for chunk in split_chunks_max(samples, QWEN_MAX_CHUNK_SAMPLES, QWEN_SEARCH_MIN_SAMPLES) {
            if rms(chunk) < 1e-4 {
                continue;
            }
            let text = match self.infer_chunk(chunk, lang_name, &prompt) {
                Ok(t) => t,
                Err((true, err)) => {
                    crate::diagnostics::record_event(
                        "qwen3-asr",
                        &format!("Worker failed ({err}), respawning"),
                    );
                    self.shutdown_child();
                    let fresh = Self::spawn_with_paths(
                        &self.server_exe,
                        &self.model_dir,
                        self.threads,
                        &self.language,
                    )?;
                    *self = fresh;
                    self.infer_chunk(chunk, lang_name, &prompt)
                        .map_err(|(_, e)| e)?
                }
                Err((false, err)) => return Err(err),
            };
            if !text.is_empty() {
                parts.push(text);
            }
        }

        Ok(parts.join(" "))
    }

    fn infer_chunk(
        &mut self,
        chunk: &[f32],
        lang: &str,
        prompt: &str,
    ) -> Result<String, (bool, String)> {
        let padded_len = chunk.len().max(QWEN_MIN_CHUNK_SAMPLES);
        let header = format!("TRANSCRIBE {padded_len} {} {}\n", lang.len(), prompt.len());

        {
            let stdin = self
                .stdin
                .as_mut()
                .ok_or_else(|| (true, "draftr-qwen3-asr-server stdin closed".to_string()))?;
            stdin
                .write_all(header.as_bytes())
                .and_then(|()| stdin.write_all(lang.as_bytes()))
                .and_then(|()| stdin.write_all(prompt.as_bytes()))
                .map_err(|e| (true, format!("failed writing request header to Qwen3-ASR: {e}")))?;

            for &s in chunk {
                let clean = if s.is_finite() {
                    s.clamp(-1.0, 1.0)
                } else {
                    0.0
                };
                stdin
                    .write_all(&clean.to_le_bytes())
                    .map_err(|e| (true, format!("failed writing samples to Qwen3-ASR: {e}")))?;
            }
            for _ in chunk.len()..padded_len {
                stdin
                    .write_all(&0.0f32.to_le_bytes())
                    .map_err(|e| (true, format!("failed writing padding to Qwen3-ASR: {e}")))?;
            }
            stdin
                .flush()
                .map_err(|e| (true, format!("failed flushing request to Qwen3-ASR: {e}")))?;
        }

        let stdout = self
            .stdout
            .as_mut()
            .ok_or_else(|| (true, "draftr-qwen3-asr-server stdout closed".to_string()))?;

        let mut resp_header = String::new();
        let n = stdout
            .read_line(&mut resp_header)
            .map_err(|e| (true, format!("failed reading response header from Qwen3-ASR: {e}")))?;
        if n == 0 {
            let tail = self
                .stderr_ring
                .as_ref()
                .map(read_stderr_tail)
                .filter(|s| !s.is_empty());
            return Err((
                true,
                match tail {
                    Some(msg) => format!("draftr-qwen3-asr-server closed stdout: {msg}"),
                    None => "draftr-qwen3-asr-server closed stdout".into(),
                },
            ));
        }

        let (tag, len_str) = resp_header
            .trim()
            .split_once(' ')
            .ok_or_else(|| (true, format!("malformed Qwen3-ASR response header: {:?}", resp_header.trim())))?;
        let payload_len: usize = len_str
            .parse()
            .map_err(|_| (true, format!("invalid Qwen3-ASR payload length: {len_str:?}")))?;
        if payload_len > 1024 * 1024 {
            return Err((true, format!("oversized Qwen3-ASR payload: {payload_len} bytes")));
        }

        let mut payload = vec![0u8; payload_len];
        stdout
            .read_exact(&mut payload)
            .map_err(|e| (true, format!("failed reading Qwen3-ASR response payload: {e}")))?;

        let mut trailing_nl = [0u8; 1];
        stdout
            .read_exact(&mut trailing_nl)
            .map_err(|e| (true, format!("failed reading Qwen3-ASR response terminator: {e}")))?;

        let text = String::from_utf8_lossy(&payload).trim().to_owned();
        match tag {
            "OK" => Ok(text),
            "ERR" => Err((false, if text.is_empty() { "Qwen3-ASR returned an error".into() } else { text })),
            other => Err((true, format!("unknown Qwen3-ASR response tag: {other:?}"))),
        }
    }

    fn kill_child(child: &mut Child) {
        let pid = child.id();
        let _ = child.kill();
        let _ = child.wait();
        #[cfg(target_os = "macos")]
        crate::winput::unregister_child_pid(pid);
    }

    fn shutdown_child(&mut self) {
        if let Some(mut stdin) = self.stdin.take() {
            let _ = stdin.write_all(b"QUIT\n");
            let _ = stdin.flush();
        }
        let _ = self.stdout.take();

        let pid = self.child.id();
        let deadline = Instant::now() + Duration::from_millis(300);
        let exited = loop {
            match self.child.try_wait() {
                Ok(Some(_)) => break true,
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                _ => break false,
            }
        };
        if !exited {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        #[cfg(target_os = "macos")]
        crate::winput::unregister_child_pid(pid);
    }
}

impl Drop for Qwen3AsrEngine {
    fn drop(&mut self) {
        self.shutdown_child();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_language_to_qwen_covers_draftr_presets_and_auto() {
        assert_eq!(map_language_to_qwen("auto"), None);
        assert_eq!(map_language_to_qwen(""), None);
        assert_eq!(map_language_to_qwen("en"), Some("English"));
        assert_eq!(map_language_to_qwen("EN"), Some("English"));
        assert_eq!(map_language_to_qwen("zh"), Some("Chinese"));
        assert_eq!(map_language_to_qwen("ja"), Some("Japanese"));
        assert_eq!(map_language_to_qwen("es"), Some("Spanish"));
        assert_eq!(map_language_to_qwen("fr"), Some("French"));
        assert_eq!(map_language_to_qwen("de"), Some("German"));
        assert_eq!(map_language_to_qwen("it"), Some("Italian"));
        assert_eq!(map_language_to_qwen("pt"), Some("Portuguese"));
        assert_eq!(map_language_to_qwen("ko"), Some("Korean"));
        assert_eq!(map_language_to_qwen("hi"), Some("Hindi"));
        assert_eq!(map_language_to_qwen("ru"), Some("Russian"));
        assert_eq!(map_language_to_qwen("pl"), Some("Polish"));
        assert_eq!(map_language_to_qwen("tr"), Some("Turkish"));
        assert_eq!(map_language_to_qwen("ar"), Some("Arabic"));
        assert_eq!(map_language_to_qwen("nl"), Some("Dutch"));
        assert_eq!(map_language_to_qwen("xx"), None);
    }

    #[test]
    fn format_vocab_prompt_normalizes_newlines_and_caps_length() {
        assert_eq!(format_vocab_prompt(""), "");
        assert_eq!(format_vocab_prompt("  \r\n  "), "");
        assert_eq!(
            format_vocab_prompt("Draftr\nmacOS, Qwen3-ASR"),
            "Preserve spelling: Draftr macOS, Qwen3-ASR"
        );
        let huge = "a".repeat(600);
        let formatted = format_vocab_prompt(&huge);
        assert!(formatted.starts_with("Preserve spelling: "));
        assert!(formatted.len() <= 480);
    }

    #[test]
    fn is_model_installed_requires_config_tokenizer_and_weights() {
        let dir = std::env::temp_dir().join(format!("draftr-qwen3-model-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!is_model_installed(&dir));

        std::fs::write(dir.join("config.json"), b"{}").unwrap();
        std::fs::write(dir.join("vocab.json"), b"{}").unwrap();
        std::fs::write(dir.join("merges.txt"), b"").unwrap();
        // Tiny/partial safetensors must be rejected.
        std::fs::write(dir.join("model.safetensors"), b"tiny").unwrap();
        assert!(!is_model_installed(&dir));

        // Sharded index marker is accepted when config + tokenizer exist.
        let _ = std::fs::remove_file(dir.join("model.safetensors"));
        std::fs::write(dir.join("model.safetensors.index.json"), b"{}").unwrap();
        assert!(is_model_installed(&dir));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn probe_paths_reports_missing_runtime_or_model() {
        let missing = Path::new("/nonexistent/draftr-qwen3-asr-server");
        let model = Path::new("/nonexistent/qwen3-asr-0.6b");
        let err = Qwen3AsrEngine::probe_paths(missing, model).unwrap_err();
        assert!(err.contains("runtime"), "unexpected error: {err}");
    }

    #[cfg(unix)]
    #[test]
    fn mock_stdio_server_round_trip_and_drop_cleanup() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!("draftr-qwen3-mock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let script = dir.join("mock-server.sh");
        let pid_file = dir.join("server.pid");
        let body = format!(
            "#!/bin/sh\n\
             echo $$ > \"{}\"\n\
             echo READY\n\
             while IFS= read -r line; do\n\
               [ \"$line\" = \"QUIT\" ] && exit 0\n\
               set -- $line\n\
               n=$2; l=$3; p=$4\n\
               total=$((l + p + n * 4))\n\
               dd bs=1 count=$total of=/dev/null 2>/dev/null\n\
               echo \"OK 12\"\n\
               echo \"hello draftr\"\n\
             done\n",
            pid_file.display()
        );
        std::fs::write(&script, body).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

        let mut engine = Qwen3AsrEngine::spawn_with_paths(&script, &dir, 4, "en")
            .expect("spawn mock stdio server");
        assert_eq!(engine.label(), "Qwen3-ASR 0.6B · Accelerate");

        // Silence skips IPC cleanly.
        assert_eq!(engine.transcribe(&[0.0f32; 1600], "Draftr").unwrap(), "");

        // Audible clip completes round-trip.
        let tone = vec![0.1f32; 3200];
        let text = engine.transcribe(&tone, "Draftr, macOS").unwrap();
        assert_eq!(text, "hello draftr");

        engine.set_language("fr");
        assert_eq!(engine.language(), "fr");

        let pid_str = std::fs::read_to_string(&pid_file).unwrap();
        let pid: i32 = pid_str.trim().parse().unwrap();
        drop(engine);

        // Confirm child process is gone after Drop.
        std::thread::sleep(Duration::from_millis(50));
        let alive = Command::new("kill")
            .args(["-0", &pid.to_string()])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        assert!(!alive, "mock server pid {pid} should be terminated on Drop");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "live binary smoke test requires installed draftr-qwen3-asr-server and qwen3-asr-0.6b weights"]
    fn qwen3_asr_live_smoke() {
        if Qwen3AsrEngine::probe().is_err() {
            return;
        }
        let samples_short = crate::tts::synthesize_sapi_wav_16k(
            "Testing Draftr voice dictation with Qwen3 ASR on macOS.",
        )
        .expect("say synthesis short");
        let samples_long = crate::tts::synthesize_sapi_wav_16k(
            "Hello, this is a longer twelve second benchmark recording for Draftr on Apple Silicon macOS. We are testing custom terms like Draftr, macOS, Qwen3-ASR, Rust, and Accelerate BLAS to verify accuracy and latency.",
        )
        .expect("say synthesis long");

        let t_spawn = Instant::now();
        let mut engine = Qwen3AsrEngine::spawn("en").expect("spawn Qwen3AsrEngine");
        let cold_load_secs = t_spawn.elapsed().as_secs_f32();

        let t1 = Instant::now();
        let out1 = engine
            .transcribe(&samples_short, "Draftr, macOS, Qwen3-ASR")
            .expect("transcribe short");
        let d1 = t1.elapsed().as_secs_f32();

        let t2 = Instant::now();
        let out2 = engine
            .transcribe(&samples_long, "Draftr, macOS, Qwen3-ASR, Rust, Accelerate BLAS")
            .expect("transcribe long");
        let d2 = t2.elapsed().as_secs_f32();

        eprintln!(
            "qwen3_asr_live_smoke: cold_load={cold_load_secs:.2}s short={d1:.2}s ({out1:?}) long={d2:.2}s ({out2:?})"
        );
        assert!(!out1.is_empty(), "short transcript was empty");
        assert!(!out2.is_empty(), "long transcript was empty");
    }
}
