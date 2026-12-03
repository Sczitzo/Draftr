//! Native macOS 26+ Apple `SpeechAnalyzer` / `SpeechTranscriber` backend.
//!
//! Communicates with the compiled Swift helper `draftr-apple-speech` over
//! newline-delimited JSON on stdin/stdout so `SpeechAnalyzer` stays warm
//! (`modelRetention: .processLifetime`) across dictations without Python or
//! third-party dependencies.

#![allow(dead_code)]

use serde::Deserialize;
use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const APPLE_SPEECH_EXE_NAME: &str = "draftr-apple-speech";
const STARTUP_TIMEOUT: Duration = Duration::from_secs(30);
const INFER_TIMEOUT: Duration = Duration::from_secs(60);
const SHUTDOWN_WAIT: Duration = Duration::from_millis(500);
const STDERR_CAP: usize = 8 * 1024;
const SILENCE_RMS_THRESHOLD: f32 = 1e-4;

static TEMP_WAV_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Deserialize)]
struct HelperProbeResponse {
    ok: bool,
    #[serde(default)]
    available: bool,
    #[serde(default)]
    locale: String,
    #[serde(default)]
    installed: bool,
    #[serde(default)]
    status: String,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Debug, Deserialize)]
struct HelperReadyResponse {
    ok: bool,
    #[serde(default)]
    ready: bool,
    #[serde(default)]
    locale: String,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Debug, Deserialize)]
struct HelperTranscribeResponse {
    ok: bool,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    locale: Option<String>,
    #[serde(default)]
    error: Option<String>,
}

/// Removes a temporary WAV file when dropped, even if transcription returns early.
struct TempWavGuard(PathBuf);

impl Drop for TempWavGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Returns the default installation path for `draftr-apple-speech`.
pub fn expected_helper_path() -> PathBuf {
    crate::storage::data_dir()
        .join("runtimes")
        .join("apple-speech")
        .join(APPLE_SPEECH_EXE_NAME)
}

/// Discovers the compiled `draftr-apple-speech` helper executable if installed
/// (preferring `Draftr.app/Contents/Helpers/` or sibling binaries over the standalone runtime folder).
pub fn helper_exe_path() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if let Some(contents_dir) = dir.parent() {
                let bundled = contents_dir.join("Helpers").join(APPLE_SPEECH_EXE_NAME);
                if bundled.is_file() {
                    return Some(bundled);
                }
            }
            let sibling = dir.join(APPLE_SPEECH_EXE_NAME);
            if sibling.is_file() {
                return Some(sibling);
            }
        }
    }
    let default_path = expected_helper_path();
    if default_path.is_file() {
        return Some(default_path);
    }
    #[cfg(not(windows))]
    if let Some(sys_exe) = crate::storage::find_system_exe(APPLE_SPEECH_EXE_NAME) {
        return Some(sys_exe);
    }
    None
}

/// Maps Draftr's `speech_language` setting (`""`, `"auto"`, `"en"`, `"en-US"`, ...) for the helper.
pub fn normalize_apple_locale(language: &str) -> String {
    let trimmed = language.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
        return "auto".into();
    }
    if trimmed.contains('-') || trimmed.contains('_') {
        return trimmed.replace('_', "-");
    }
    crate::storage::normalize_speech_language(trimmed)
}

/// Encodes 16 kHz mono `f32` PCM samples into a 16-bit PCM RIFF/WAVE buffer.
pub fn encode_wav_16k_mono(samples: &[f32]) -> Vec<u8> {
    let sample_rate = crate::speech::SAMPLE_RATE as u32;
    let data_len = (samples.len() * 2) as u32;
    let mut buf = Vec::with_capacity(44 + data_len as usize);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&(36 + data_len).to_le_bytes());
    buf.extend_from_slice(b"WAVEfmt ");
    buf.extend_from_slice(&16u32.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes()); // PCM
    buf.extend_from_slice(&1u16.to_le_bytes()); // mono
    buf.extend_from_slice(&sample_rate.to_le_bytes());
    buf.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    buf.extend_from_slice(&2u16.to_le_bytes());
    buf.extend_from_slice(&16u16.to_le_bytes());
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_len.to_le_bytes());
    for &s in samples {
        let clean = if s.is_finite() { s } else { 0.0 };
        let v = (clean.clamp(-1.0, 1.0) * 32767.0) as i16;
        buf.extend_from_slice(&v.to_le_bytes());
    }
    buf
}

fn write_temp_wav(samples: &[f32]) -> io::Result<TempWavGuard> {
    let seq = TEMP_WAV_SEQ.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "draftr-apple-speech-{}-{seq}.wav",
        std::process::id()
    ));
    let bytes = encode_wav_16k_mono(samples);
    std::fs::write(&path, bytes)?;
    Ok(TempWavGuard(path))
}

fn build_transcribe_request_json(wav_path: &Path, locale: &str, vocab: &str) -> String {
    let terms = crate::storage::vocab_words(vocab);
    let mut obj = serde_json::Map::new();
    obj.insert(
        "wav".into(),
        serde_json::Value::String(wav_path.to_string_lossy().into_owned()),
    );
    obj.insert(
        "locale".into(),
        serde_json::Value::String(locale.to_owned()),
    );
    if !terms.is_empty() {
        obj.insert(
            "vocab".into(),
            serde_json::Value::Array(terms.into_iter().map(serde_json::Value::String).collect()),
        );
    }
    serde_json::Value::Object(obj).to_string()
}

fn spawn_stderr_ring(mut stderr: ChildStderr) -> Arc<Mutex<VecDeque<u8>>> {
    let ring = Arc::new(Mutex::new(VecDeque::with_capacity(STDERR_CAP)));
    let ring_w = Arc::clone(&ring);
    let _ = std::thread::Builder::new()
        .name("apple-speech-stderr".into())
        .spawn(move || {
            let mut buf = [0u8; 1024];
            while let Ok(n) = stderr.read(&mut buf) {
                if n == 0 {
                    break;
                }
                if let Ok(mut g) = ring_w.lock() {
                    for &b in &buf[..n] {
                        if g.len() >= STDERR_CAP {
                            g.pop_front();
                        }
                        g.push_back(b);
                    }
                }
            }
        });
    ring
}

fn read_stderr_tail(ring: &Arc<Mutex<VecDeque<u8>>>) -> String {
    let bytes: Vec<u8> = ring
        .lock()
        .map(|g| g.iter().copied().collect())
        .unwrap_or_default();
    String::from_utf8_lossy(&bytes).trim().to_owned()
}

fn spawn_stdout_reader(stdout: ChildStdout) -> Receiver<io::Result<String>> {
    let (tx, rx) = mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("apple-speech-stdout".into())
        .spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut line = String::new();
                match reader.read_line(&mut line) {
                    Ok(0) => break,
                    Ok(_) => {
                        if tx.send(Ok(line)).is_err() {
                            break;
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(Err(e));
                        break;
                    }
                }
            }
        });
    rx
}

fn format_helper_failure(prefix: &str, stderr_ring: &Option<Arc<Mutex<VecDeque<u8>>>>) -> String {
    let tail = stderr_ring
        .as_ref()
        .map(read_stderr_tail)
        .filter(|s| !s.is_empty());
    match tail {
        Some(msg) => format!("{prefix}: {msg}"),
        None => prefix.to_owned(),
    }
}

fn run_oneshot_helper(helper_exe: &Path, args: &[&str]) -> Result<HelperProbeResponse, String> {
    let mut cmd = Command::new(helper_exe);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(dir) = helper_exe.parent() {
        cmd.current_dir(dir);
    }
    let output = cmd
        .output()
        .map_err(|e| format!("couldn't run {}: {e}", helper_exe.display()))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let last_line = stdout.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("");
    if let Ok(resp) = serde_json::from_str::<HelperProbeResponse>(last_line) {
        if resp.ok && output.status.success() {
            return Ok(resp);
        }
        return Err(resp.error.unwrap_or_else(|| {
            format!(
                "Apple Speech probe failed (locale='{}', status='{}')",
                resp.locale, resp.status
            )
        }));
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    if !stderr.is_empty() {
        Err(format!(
            "Apple Speech helper failed ({}): {stderr}",
            output.status
        ))
    } else {
        Err(format!(
            "Apple Speech helper failed ({}) with unexpected output: {}",
            output.status,
            stdout.trim()
        ))
    }
}

/// Persistent Apple `SpeechAnalyzer` / `SpeechTranscriber` worker wrapper.
pub struct AppleSpeechEngine {
    helper_exe: PathBuf,
    language: String,
    child: Child,
    stdin: Option<BufWriter<ChildStdin>>,
    stdout_rx: Receiver<io::Result<String>>,
    stderr_ring: Option<Arc<Mutex<VecDeque<u8>>>>,
}

impl AppleSpeechEngine {
    /// Checks whether Apple `SpeechTranscriber` is available and supports `language`.
    pub fn probe(language: &str) -> Result<String, String> {
        let exe = helper_exe_path().ok_or_else(|| {
            format!(
                "Apple Speech helper not installed at {}",
                expected_helper_path().display()
            )
        })?;
        Self::probe_with_exe(&exe, language)
    }

    /// Probes availability using an explicit `draftr-apple-speech` binary path.
    pub fn probe_with_exe(helper_exe: &Path, language: &str) -> Result<String, String> {
        let locale = normalize_apple_locale(language);
        let resp = run_oneshot_helper(helper_exe, &["--probe", "--locale", &locale])?;
        if !resp.available {
            return Err("Apple SpeechTranscriber is unavailable on this Mac".into());
        }
        let state = if resp.installed { "installed" } else { resp.status.as_str() };
        Ok(format!("Apple SpeechAnalyzer · {} ({state})", resp.locale))
    }

    /// Ensures on-device speech assets for `language` are downloaded and ready.
    pub fn ensure_assets(language: &str) -> Result<String, String> {
        let exe = helper_exe_path().ok_or_else(|| {
            format!(
                "Apple Speech helper not installed at {}",
                expected_helper_path().display()
            )
        })?;
        let locale = normalize_apple_locale(language);
        let resp = run_oneshot_helper(&exe, &["--ensure-assets", "--locale", &locale])?;
        Ok(format!("Apple SpeechAnalyzer · {} ({})", resp.locale, resp.status))
    }

    /// Spawns and warms the persistent `draftr-apple-speech` helper process.
    pub fn spawn(language: &str) -> Result<Self, String> {
        let exe = helper_exe_path().ok_or_else(|| {
            format!(
                "Apple Speech helper not installed at {}",
                expected_helper_path().display()
            )
        })?;
        Self::spawn_with_exe(&exe, language)
    }

    /// Spawns a persistent helper using an explicit executable path.
    pub fn spawn_with_exe(helper_exe: &Path, language: &str) -> Result<Self, String> {
        let locale = normalize_apple_locale(language);
        let mut cmd = Command::new(helper_exe);
        cmd.args(["--serve", "--locale", &locale])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(dir) = helper_exe.parent() {
            cmd.current_dir(dir);
        }

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("couldn't start {}: {e}", helper_exe.display()))?;
        let child_pid = child.id();
        #[cfg(target_os = "macos")]
        crate::winput::register_child_pid(child_pid);

        let stdin = child.stdin.take().map(BufWriter::new);
        let stdout = match child.stdout.take() {
            Some(s) => s,
            None => {
                let _ = child.kill();
                let _ = child.wait();
                #[cfg(target_os = "macos")]
                crate::winput::unregister_child_pid(child_pid);
                return Err("draftr-apple-speech stdout pipe unavailable".into());
            }
        };
        let stdout_rx = spawn_stdout_reader(stdout);
        let stderr_ring = child.stderr.take().map(spawn_stderr_ring);

        let ready_line = match stdout_rx.recv_timeout(STARTUP_TIMEOUT) {
            Ok(Ok(line)) => line,
            Ok(Err(e)) => {
                let _ = child.kill();
                let _ = child.wait();
                #[cfg(target_os = "macos")]
                crate::winput::unregister_child_pid(child_pid);
                return Err(format_helper_failure(
                    &format!("failed reading draftr-apple-speech startup line: {e}"),
                    &stderr_ring,
                ));
            }
            Err(RecvTimeoutError::Timeout) => {
                let _ = child.kill();
                let _ = child.wait();
                #[cfg(target_os = "macos")]
                crate::winput::unregister_child_pid(child_pid);
                return Err(format_helper_failure(
                    "timed out waiting for draftr-apple-speech readiness",
                    &stderr_ring,
                ));
            }
            Err(RecvTimeoutError::Disconnected) => {
                let status = child.wait().ok();
                #[cfg(target_os = "macos")]
                crate::winput::unregister_child_pid(child_pid);
                let msg = match status {
                    Some(st) => format!("draftr-apple-speech exited during startup ({st})"),
                    None => "draftr-apple-speech closed stdout during startup".into(),
                };
                return Err(format_helper_failure(&msg, &stderr_ring));
            }
        };

        let ready: HelperReadyResponse = serde_json::from_str(ready_line.trim()).map_err(|e| {
            let _ = child.kill();
            let _ = child.wait();
            #[cfg(target_os = "macos")]
            crate::winput::unregister_child_pid(child_pid);
            format_helper_failure(
                &format!("invalid draftr-apple-speech startup JSON ({e}): {}", ready_line.trim()),
                &stderr_ring,
            )
        })?;

        if !ready.ok || !ready.ready {
            let _ = child.kill();
            let _ = child.wait();
            #[cfg(target_os = "macos")]
            crate::winput::unregister_child_pid(child_pid);
            return Err(ready.error.unwrap_or_else(|| {
                format_helper_failure("draftr-apple-speech failed to initialize", &stderr_ring)
            }));
        }

        let resolved_lang = if ready.locale.is_empty() {
            locale
        } else {
            ready.locale
        };

        Ok(Self {
            helper_exe: helper_exe.to_path_buf(),
            language: resolved_lang,
            child,
            stdin,
            stdout_rx,
            stderr_ring,
        })
    }

    /// Updates the target recognition language/locale in-place for subsequent requests.
    pub fn set_language(&mut self, language: &str) {
        self.language = normalize_apple_locale(language);
    }

    /// Returns the active locale/language string.
    pub fn language(&self) -> &str {
        &self.language
    }

    /// Returns a human-readable engine label for UI display.
    pub fn label(&self) -> String {
        format!("Apple SpeechAnalyzer · {}", self.language)
    }

    fn send_request_once(&mut self, wav_path: &Path, vocab: &str) -> Result<String, (bool, String)> {
        let req_line = build_transcribe_request_json(wav_path, &self.language, vocab);
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| (true, "draftr-apple-speech stdin closed".to_owned()))?;
        if let Err(e) = writeln!(stdin, "{req_line}").and_then(|()| stdin.flush()) {
            return Err((
                true,
                format_helper_failure(
                    &format!("failed sending request to draftr-apple-speech: {e}"),
                    &self.stderr_ring,
                ),
            ));
        }

        let line = match self.stdout_rx.recv_timeout(INFER_TIMEOUT) {
            Ok(Ok(l)) => l,
            Ok(Err(e)) => {
                return Err((
                    true,
                    format_helper_failure(
                        &format!("failed reading draftr-apple-speech response: {e}"),
                        &self.stderr_ring,
                    ),
                ));
            }
            Err(RecvTimeoutError::Timeout) => {
                return Err((
                    true,
                    format_helper_failure(
                        "timed out waiting for draftr-apple-speech transcription",
                        &self.stderr_ring,
                    ),
                ));
            }
            Err(RecvTimeoutError::Disconnected) => {
                return Err((
                    true,
                    format_helper_failure(
                        "draftr-apple-speech exited unexpectedly",
                        &self.stderr_ring,
                    ),
                ));
            }
        };

        let resp: HelperTranscribeResponse = serde_json::from_str(line.trim()).map_err(|e| {
            (
                false,
                format!("invalid draftr-apple-speech JSON ({e}): {}", line.trim()),
            )
        })?;
        if resp.ok {
            Ok(resp.text.unwrap_or_default().trim().to_owned())
        } else {
            Err((
                false,
                resp.error
                    .unwrap_or_else(|| "Apple SpeechAnalyzer returned an error".into()),
            ))
        }
    }

    /// Transcribes 16 kHz mono `f32` PCM samples using the persistent Apple SpeechAnalyzer worker.
    pub fn transcribe(&mut self, samples: &[f32], vocab: &str) -> Result<String, String> {
        if samples.is_empty() || crate::speech::rms(samples) < SILENCE_RMS_THRESHOLD {
            return Ok(String::new());
        }

        let temp_wav = write_temp_wav(samples)
            .map_err(|e| format!("couldn't write temporary WAV for Apple Speech: {e}"))?;

        match self.send_request_once(&temp_wav.0, vocab) {
            Ok(text) => Ok(text),
            Err((true, err)) => {
                crate::diagnostics::record_event(
                    "apple-speech",
                    &format!("Worker failed ({err}), respawning"),
                );
                self.shutdown_child();
                let fresh = Self::spawn_with_exe(&self.helper_exe, &self.language)?;
                *self = fresh;
                self.send_request_once(&temp_wav.0, vocab)
                    .map_err(|(_, e)| e)
            }
            Err((false, err)) => Err(err),
        }
    }

    fn shutdown_child(&mut self) {
        let pid = self.child.id();
        if let Some(mut stdin) = self.stdin.take() {
            let _ = writeln!(stdin, "{{\"cmd\":\"quit\"}}");
            let _ = stdin.flush();
        }
        let deadline = Instant::now() + SHUTDOWN_WAIT;
        let mut exited = false;
        while Instant::now() < deadline {
            match self.child.try_wait() {
                Ok(Some(_)) => {
                    exited = true;
                    break;
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(10)),
                Err(_) => break,
            }
        }
        if !exited {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        #[cfg(target_os = "macos")]
        crate::winput::unregister_child_pid(pid);
    }
}

impl Drop for AppleSpeechEngine {
    fn drop(&mut self) {
        self.shutdown_child();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_wav_writes_valid_16khz_mono_header_and_clamps() {
        let samples = [0.0f32, 1.0, -1.0, 2.5, -2.5, f32::NAN, f32::INFINITY];
        let wav = encode_wav_16k_mono(&samples);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..16], b"WAVEfmt ");
        let channels = u16::from_le_bytes([wav[22], wav[23]]);
        let sr = u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]);
        let bits = u16::from_le_bytes([wav[34], wav[35]]);
        let data_len = u32::from_le_bytes([wav[40], wav[41], wav[42], wav[43]]);
        assert_eq!(channels, 1);
        assert_eq!(sr, 16_000);
        assert_eq!(bits, 16);
        assert_eq!(data_len as usize, samples.len() * 2);
        assert_eq!(wav.len(), 44 + samples.len() * 2);

        let s = |idx: usize| -> i16 {
            let off = 44 + idx * 2;
            i16::from_le_bytes([wav[off], wav[off + 1]])
        };
        assert_eq!(s(0), 0);
        assert_eq!(s(1), 32767);
        assert_eq!(s(2), -32767);
        assert_eq!(s(3), 32767);
        assert_eq!(s(4), -32767);
        assert_eq!(s(5), 0);
        assert_eq!(s(6), 0);
    }

    #[test]
    fn normalize_locale_handles_auto_region_and_short_codes() {
        assert_eq!(normalize_apple_locale(""), "auto");
        assert_eq!(normalize_apple_locale("auto"), "auto");
        assert_eq!(normalize_apple_locale("AUTO"), "auto");
        assert_eq!(normalize_apple_locale("en"), "en");
        assert_eq!(normalize_apple_locale("en-US"), "en-US");
        assert_eq!(normalize_apple_locale("en_GB"), "en-GB");
        assert_eq!(normalize_apple_locale("fr"), "fr");
    }

    #[test]
    fn build_request_json_includes_vocab_only_when_nonempty() {
        let p = Path::new("/tmp/test_clip.wav");
        let no_vocab = build_transcribe_request_json(p, "en-US", "");
        let v1: serde_json::Value = serde_json::from_str(&no_vocab).unwrap();
        assert_eq!(v1["wav"], "/tmp/test_clip.wav");
        assert_eq!(v1["locale"], "en-US");
        assert!(v1.get("vocab").is_none());

        let with_vocab = build_transcribe_request_json(p, "en", "Draftr, SpeechAnalyzer\nmacOS");
        let v2: serde_json::Value = serde_json::from_str(&with_vocab).unwrap();
        assert_eq!(v2["locale"], "en");
        assert_eq!(
            v2["vocab"],
            serde_json::json!(["Draftr", "SpeechAnalyzer", "macOS"])
        );
    }

    #[test]
    fn temp_wav_guard_cleans_up_on_drop() {
        let path = {
            let guard = write_temp_wav(&[0.1, -0.1, 0.2]).expect("write temp wav");
            assert!(guard.0.is_file());
            guard.0.clone()
        };
        assert!(!path.exists());
    }

    #[cfg(unix)]
    #[test]
    fn mock_helper_roundtrip_set_language_and_drop_cleanup() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir().join(format!("draftr-apple-mock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("mock-apple-speech");
        std::fs::write(
            &script,
            r#"#!/bin/sh
if [ "$1" = "--probe" ]; then
  echo '{"ok":true,"available":true,"locale":"en_US","installed":true,"status":"installed"}'
  exit 0
fi
echo '{"ok":true,"ready":true,"locale":"en_US","ms":5}'
while IFS= read -r line; do
  case "$line" in
    *'"cmd":"quit"'*) exit 0 ;;
    *)
      wav=$(printf '%s' "$line" | sed -n 's/.*"wav":"\([^"]*\)".*/\1/p')
      if [ -f "$wav" ]; then
        echo '{"ok":true,"text":"hello mock apple speech","locale":"en_US","ms":1}'
      else
        echo '{"ok":false,"error":"missing wav","ms":1}'
      fi
      ;;
  esac
done
"#,
        )
        .unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();

        let probe_msg = AppleSpeechEngine::probe_with_exe(&script, "en").unwrap();
        assert!(probe_msg.contains("en_US"));

        let mut engine = AppleSpeechEngine::spawn_with_exe(&script, "en").unwrap();
        assert_eq!(engine.language(), "en_US");
        engine.set_language("fr-FR");
        assert_eq!(engine.language(), "fr-FR");

        // Silence skips helper invocation cleanly.
        assert_eq!(engine.transcribe(&[0.0; 800], "").unwrap(), "");

        // Non-silent audio writes temp WAV, transcribes, and removes temp WAV.
        let samples: Vec<f32> = (0..1600).map(|i| (i as f32 * 0.05).sin() * 0.2).collect();
        let out = engine.transcribe(&samples, "Draftr").unwrap();
        assert_eq!(out, "hello mock apple speech");

        drop(engine);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(target_os = "macos")]
    #[ignore]
    #[test]
    fn apple_speech_live_smoke() {
        let probe = AppleSpeechEngine::probe("en").expect("probe Apple SpeechAnalyzer");
        eprintln!("probe: {probe}");
        let t_spawn = Instant::now();
        let mut engine = AppleSpeechEngine::spawn("en").expect("spawn AppleSpeechEngine");
        let spawn_ms = t_spawn.elapsed().as_millis();

        // Generate a speech clip with `/usr/bin/say` and read raw 16 kHz mono i16 samples.
        let wav_path = std::env::temp_dir().join(format!(
            "draftr-apple-smoke-{}.wav",
            std::process::id()
        ));
        let status = Command::new("/usr/bin/say")
            .args([
                "-o",
                wav_path.to_str().unwrap(),
                "--data-format=LEI16@16000",
                "Testing Draftr Apple SpeechAnalyzer on macOS twenty seven",
            ])
            .status()
            .expect("run /usr/bin/say");
        assert!(status.success());
        let raw = std::fs::read(&wav_path).unwrap();
        let _ = std::fs::remove_file(&wav_path);
        // Find "data" chunk
        let data_pos = raw.windows(4).position(|w| w == b"data").expect("data chunk") + 8;
        let samples: Vec<f32> = raw[data_pos..]
            .chunks_exact(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0)
            .collect();

        let t1 = Instant::now();
        let text1 = engine
            .transcribe(&samples, "Draftr, SpeechAnalyzer, macOS")
            .expect("transcribe 1");
        let d1_ms = t1.elapsed().as_millis();

        let t2 = Instant::now();
        let text2 = engine
            .transcribe(&samples, "Draftr, SpeechAnalyzer, macOS")
            .expect("transcribe 2");
        let d2_ms = t2.elapsed().as_millis();

        eprintln!(
            "apple_speech_live_smoke: spawn={spawn_ms}ms req1={d1_ms}ms ({text1:?}) req2={d2_ms}ms ({text2:?})"
        );
        assert!(!text1.is_empty());
        assert!(!text2.is_empty());
    }
}
