use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::{Mutex, OnceLock};

pub(crate) const FLIGHT_RECORDER_FILE: &str = "flight-recorder.jsonl";
const MAX_FLIGHT_RECEIPTS: usize = 25;
const MAX_FLIGHT_BYTES: usize = 24_576;
pub(crate) const MAX_PROBLEM_DIAGNOSTICS_CHARS: usize = 6_000;
const MAX_DIAG_LOG_ENTRIES: usize = 20;
const MAX_DIAG_LOG_BYTES: usize = 16_384;
const MAX_EVENT_CHARS: usize = 240;
const MAX_BACKTRACE_LINES: usize = 30;
const MAX_BACKTRACE_CHARS: usize = 3_000;
const MAX_ISSUE_URL_BYTES: usize = 1_600;
const MAX_APPROVED_URL_BYTES: usize = 2_000;

pub(crate) const APPROVED_GITHUB_PREFIX: &str = "https://github.com/Sczitzo/draftr/";
const GITHUB_NEW_ISSUE_BASE: &str = "https://github.com/Sczitzo/draftr/issues/new";
pub(crate) const APPROVED_FEEDBACK_ENDPOINT: &str =
    "https://draftr-feedback.sczitzo.workers.dev/v1/feedback";
pub(crate) const MAX_FEEDBACK_COMMENT_CHARS: usize = 2_000;
pub(crate) const MAX_FEEDBACK_CONTACT_CHARS: usize = 160;
const MAX_FEEDBACK_ERROR_BODY_BYTES: u64 = 4_096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FeedbackPayload {
    pub comment: String,
    pub version: String,
    pub contact: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum ReportKind {
    #[default]
    Comment,
    DeliveryIssue,
    Bug,
    Crash,
}

impl ReportKind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Comment => "comment",
            Self::DeliveryIssue => "delivery_issue",
            Self::Bug => "bug",
            Self::Crash => "crash",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Comment => "Comment",
            Self::DeliveryIssue => "Paste / delivery issue",
            Self::Bug => "Bug report",
            Self::Crash => "Crash report",
        }
    }
}

/// Scrubbed on-device technical receipt for one dictation or command delivery.
/// Never stores dictated words, window titles, URLs, or clipboard text.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct DeliveryFlightReceipt {
    pub unix: u64,
    pub app_name: String,
    pub window_class: String,
    pub focus_class: String,
    pub cross_pid_focus: bool,
    pub recording_mode: String,
    pub route: String,
    pub reported_outcome: String,
    pub failure_code: String,
    pub sent_keys: u32,
    pub target_read_clipboard: bool,
    pub null_window_reader: bool,
    pub pre_paste_rendered: bool,
    pub had_html: bool,
    pub clipboard_restored: bool,
    pub char_bucket: String,
    pub multiline: bool,
    pub audio_ms: u32,
    pub processing_ms: u32,
    pub receipt_wait_ms: u32,
    pub speech_engine: String,
    pub formatting_mode: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ProblemReportPayload {
    pub kind: ReportKind,
    pub issue_tag: String,
    pub comment: String,
    pub version: String,
    pub contact: String,
    pub fingerprint: String,
    pub diagnostics: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PendingCrashReport {
    pub stamp: String,
    pub role: String,
    pub source: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum IssueKind {
    Bug,
    Crash,
    Feature,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct DiagnosticContext {
    pub version: String,
    pub os_label: String,
    pub arch: String,
    pub speech_engine: String,
    pub formatting_mode: String,
    pub theme_label: String,
    pub layout_label: String,
    pub data_dir_redacted: String,
    pub last_lab_summary: Option<String>,
    pub recent_events: Vec<String>,
    pub latest_crash: Option<String>,
    /// What macOS allows. `None` on Windows.
    pub permissions: Option<String>,
}

fn diag_log_lock() -> &'static Mutex<()> {
    &crate::storage::DIAGNOSTIC_LOG_IO
}

const MAX_DIAG_READ_BYTES: u64 = 64 * 1024;

fn read_bounded_diag_file(path: &Path) -> Option<String> {
    use std::io::Read;
    let meta = std::fs::symlink_metadata(path).ok()?;
    if crate::project_context::is_reparse_or_symlink(&meta) || !meta.is_file() {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let mut buf = Vec::new();
    file.take(MAX_DIAG_READ_BYTES).read_to_end(&mut buf).ok()?;
    Some(String::from_utf8_lossy(&buf).into_owned())
}

const SECRET_TOKEN_REGEX_SOURCES: &[(&str, &str)] = &[
    (
        r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----(?:.*?-----END [A-Z0-9 ]*PRIVATE KEY-----|.*)",
        "[REDACTED PRIVATE KEY]",
    ),
    (r"(?i)\bBearer\s+[A-Za-z0-9._~+/=-]{8,}", "Bearer [REDACTED]"),
    (r"\bsk-(?:proj-|ant-|svcacct-|admin-|or-v1-)?[A-Za-z0-9_-]{8,}", "[REDACTED]"),
    (r"\bsk_[A-Za-z0-9_-]{16,}", "[REDACTED]"),
    (r"\bAIza[A-Za-z0-9_-]{12,}", "[REDACTED]"),
    (r"\b(?:gh[pousr]|github_pat)_[A-Za-z0-9_-]{10,}", "[REDACTED]"),
    (r"\bgl(?:pat|dt|rt|rtr|ptt|cbt|ft|soat|agent|imt|oas)[-_][A-Za-z0-9_.-]{10,}", "[REDACTED]"),
    (r"\b(?:xox[baprs]-[A-Za-z0-9-]{10,}|(?:AKIA|ASIA)[0-9A-Z]{16})\b", "[REDACTED]"),
    (
        r"(?i)\b(?:postgres|postgresql|mysql|mongodb(?:\+srv)?|redis|amqp)://[^/\s:@]+:[^/\s@]+@",
        "[REDACTED_DB_URI]@",
    ),
    (r#"(?i)([?&](?:api[_-]?key|key|token|access_token)=)[^&\s"']+"#, "$1[REDACTED]"),
    (r"(?i)\b(?:xi-api-key|x-api-key|x-goog-api-key)\s*[:=]\s*[^\s,;]+", "[REDACTED]"),
];

fn secret_patterns() -> &'static [(Regex, &'static str)] {
    static PATTERNS: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        let mut out: Vec<(Regex, &'static str)> = SECRET_TOKEN_REGEX_SOURCES
            .iter()
            .map(|&(src, repl)| (Regex::new(src).expect("secret regex"), repl))
            .collect();
        out.push((
            Regex::new(r#"(?i)\b([A-Z]:[/\\]Users[/\\])[^/\\\s"'<>|]+"#)
                .expect("mixed slash home regex"),
            "$1<user>",
        ));
        out.push((
            Regex::new(r#"(^|[\s"'=(])(?:\\\\|//)[^/\\\s"'<>|]+[/\\][^/\\\s"'<>|]+"#)
                .expect("unc share regex"),
            r"$1\\<host>\<share>",
        ));
        out
    })
}

fn is_path_boundary(c: char) -> bool {
    c == '\\'
        || c == '/'
        || c.is_whitespace()
        || matches!(c, '"' | '\'' | ':' | ')' | ']' | '>' | ',' | ';')
}

fn starts_with_ignore_unicode_case(hay: &str, needle: &str) -> Option<usize> {
    let mut hay_chars = hay.char_indices();
    let mut consumed = 0usize;
    for nc in needle.chars() {
        let (idx, hc) = hay_chars.next()?;
        if !hc.to_lowercase().eq(nc.to_lowercase()) {
            return None;
        }
        consumed = idx + hc.len_utf8();
    }
    Some(consumed)
}

fn replace_case_insensitive_prefix(input: &str, needle: &str, replacement: &str) -> String {
    if needle.is_empty() || input.is_empty() {
        return input.to_owned();
    }
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0usize;
    while cursor < input.len() {
        if let Some(matched_len) = starts_with_ignore_unicode_case(&input[cursor..], needle) {
            let end = cursor + matched_len;
            let next_ok = input[end..].chars().next().is_none_or(is_path_boundary);
            if next_ok {
                out.push_str(replacement);
                cursor = end;
                continue;
            }
        }
        if let Some(ch) = input[cursor..].chars().next() {
            out.push(ch);
            cursor += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

fn scrub_user_home_segments(input: &str) -> String {
    let env_user = std::env::var_os("USERNAME")
        .or_else(|| std::env::var_os("USER"))
        .map(|v| v.to_string_lossy().into_owned())
        .filter(|v| v.chars().count() >= 2);

    let mut current = input.to_owned();
    for marker in ["\\Users\\", "/Users/", "/home/"] {
        let sep = if marker.starts_with('\\') { '\\' } else { '/' };
        let mut out = String::with_capacity(current.len());
        let mut cursor = 0usize;
        while cursor < current.len() {
            let Some(matched_len) = starts_with_ignore_unicode_case(&current[cursor..], marker)
            else {
                if let Some(ch) = current[cursor..].chars().next() {
                    out.push(ch);
                    cursor += ch.len_utf8();
                } else {
                    break;
                }
                continue;
            };
            let after_marker = cursor + matched_len;
            out.push_str(&current[cursor..after_marker]);
            let rest = &current[after_marker..];

            let mut seg_end = None;
            if let Some(ref user) = env_user {
                if let Some(ulen) = starts_with_ignore_unicode_case(rest, user) {
                    if rest[ulen..].chars().next().is_none_or(is_path_boundary) {
                        seg_end = Some(ulen);
                    }
                }
            }
            if seg_end.is_none() {
                // Handle spaced usernames followed directly by a matching path separator (e.g. /Users/John Doe/file)
                if let Some(sep_idx) = rest.find(sep) {
                    let cand = &rest[..sep_idx];
                    if !cand.is_empty()
                        && cand.chars().count() <= 48
                        && !cand.chars().any(|c| {
                            matches!(
                                c,
                                '\\' | '/'
                                    | '\t'
                                    | '\r'
                                    | '\n'
                                    | '"'
                                    | '\''
                                    | ':'
                                    | '('
                                    | ')'
                                    | '['
                                    | ']'
                                    | '<'
                                    | '>'
                                    | ','
                                    | ';'
                            )
                        })
                    {
                        seg_end = Some(sep_idx);
                    }
                }
            }
            let final_end = seg_end.unwrap_or_else(|| {
                rest.find(is_path_boundary).unwrap_or(rest.len())
            });
            if final_end > 0 {
                out.push_str("<user>");
                cursor = after_marker + final_end;
            } else {
                cursor = after_marker;
            }
        }
        current = out;
    }
    current
}

/// Scrubs user directory names, known environment roots, common secret tokens, and control chars.
pub(crate) fn sanitize_diagnostic_text(raw: &str) -> String {
    let mut s = raw.replace('\r', "");
    for (var, label) in [
        ("APPDATA", "%APPDATA%"),
        ("LOCALAPPDATA", "%LOCALAPPDATA%"),
        ("USERPROFILE", "%USERPROFILE%"),
        ("HOME", "$HOME"),
    ] {
        if let Some(val) = std::env::var_os(var).filter(|v| !v.is_empty()) {
            let val_s = val.to_string_lossy();
            s = replace_case_insensitive_prefix(&s, &val_s, label);
        }
    }
    s = scrub_user_home_segments(&s);
    for (re, repl) in secret_patterns() {
        s = re.replace_all(&s, *repl).into_owned();
    }
    let mut clean = String::with_capacity(s.len());
    for ch in s.chars() {
        if ch == '\n' || ch == '\t' || !ch.is_control() {
            clean.push(ch);
        } else {
            clean.push(' ');
        }
    }
    clean
}

fn sanitize_single_line(raw: &str, max_chars: usize) -> String {
    let scrubbed = sanitize_diagnostic_text(raw);
    let mut single = String::with_capacity(scrubbed.len().min(max_chars));
    let mut prev_space = false;
    for ch in scrubbed.chars() {
        if ch == '\n' || ch == '\t' || ch.is_control() || ch == ' ' {
            if !prev_space && !single.is_empty() {
                single.push(' ');
                prev_space = true;
            }
        } else {
            single.push(ch);
            prev_space = false;
        }
    }
    let trimmed = single.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_owned();
    }
    let keep = max_chars.saturating_sub(3);
    let mut out: String = trimmed.chars().take(keep).collect();
    out.push_str("...");
    out
}

/// Returns a cached human-readable OS label (`Windows 11 (Build ...)` / `Windows 10 (Build ...)`).
pub(crate) fn windows_os_label() -> &'static str {
    static OS_LABEL: OnceLock<String> = OnceLock::new();
    OS_LABEL.get_or_init(detect_os_label).as_str()
}

fn detect_os_label() -> String {
    #[cfg(windows)]
    {
        if let Some((build, ubr)) = query_windows_build_numbers() {
            let family = if build >= 22000 { "Windows 11" } else { "Windows 10" };
            return match ubr {
                Some(u) => format!("{family} (Build {build}.{u})"),
                None => format!("{family} (Build {build})"),
            };
        }
        "Windows".to_owned()
    }
    #[cfg(target_os = "macos")]
    {
        let sw = |flag: &str| -> Option<String> {
            let out = std::process::Command::new("/usr/bin/sw_vers")
                .arg(flag)
                .output()
                .ok()?;
            if !out.status.success() {
                return None;
            }
            let s = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            (!s.is_empty()).then_some(s)
        };
        if let Some(ver) = sw("-productVersion") {
            return match sw("-buildVersion") {
                Some(build) => format!("macOS {ver} (Build {build})"),
                None => format!("macOS {ver}"),
            };
        }
        "macOS".to_owned()
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        std::env::consts::OS.to_owned()
    }
}

#[cfg(windows)]
fn query_windows_build_numbers() -> Option<(u32, Option<u32>)> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
        REG_DWORD, REG_SZ,
    };

    struct RegGuard(HKEY);
    impl Drop for RegGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { RegCloseKey(self.0) };
            }
        }
    }

    let subkey: Vec<u16> = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut hkey: HKEY = null_mut();
    let status = unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, subkey.as_ptr(), 0, KEY_READ, &mut hkey) };
    if status != ERROR_SUCCESS || hkey.is_null() {
        return None;
    }
    let _guard = RegGuard(hkey);

    let build_name: Vec<u16> = "CurrentBuildNumber"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut reg_type = 0u32;
    let mut byte_len = 0u32;
    let st = unsafe {
        RegQueryValueExW(
            hkey,
            build_name.as_ptr(),
            null_mut(),
            &mut reg_type,
            null_mut(),
            &mut byte_len,
        )
    };
    if st != ERROR_SUCCESS || reg_type != REG_SZ || byte_len == 0 || byte_len > 256 {
        return None;
    }
    let mut buf = vec![0u16; (byte_len as usize).div_ceil(2)];
    let st = unsafe {
        RegQueryValueExW(
            hkey,
            build_name.as_ptr(),
            null_mut(),
            &mut reg_type,
            buf.as_mut_ptr().cast::<u8>(),
            &mut byte_len,
        )
    };
    if st != ERROR_SUCCESS {
        return None;
    }
    let units = (byte_len as usize) / 2;
    let slice = &buf[..units.min(buf.len())];
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    let build: u32 = String::from_utf16_lossy(&slice[..end]).trim().parse().ok()?;

    let ubr_name: Vec<u16> = "UBR".encode_utf16().chain(std::iter::once(0)).collect();
    let mut ubr_val = 0u32;
    let mut ubr_len = std::mem::size_of::<u32>() as u32;
    let mut ubr_type = 0u32;
    let ubr = unsafe {
        let rc = RegQueryValueExW(
            hkey,
            ubr_name.as_ptr(),
            null_mut(),
            &mut ubr_type,
            (&mut ubr_val as *mut u32).cast::<u8>(),
            &mut ubr_len,
        );
        if rc == ERROR_SUCCESS && ubr_type == REG_DWORD && ubr_len == 4 {
            Some(ubr_val)
        } else {
            None
        }
    };
    let _ = null::<u16>();
    Some((build, ubr))
}

fn write_report(path: &Path, role: &str, event: &str, detail: &str) -> std::io::Result<()> {
    if let Some(directory) = path.parent() {
        std::fs::create_dir_all(directory)?;
    }
    let time = crate::storage::now_unix();
    let clean_event = sanitize_single_line(event, MAX_EVENT_CHARS);
    let clean_detail = sanitize_diagnostic_text(detail);
    let report = format!(
        "Draftr {}\nOS: {} ({})\nTime (Unix seconds): {time}\nProcess: {}\nRole: {role}\nEvent: {clean_event}\n{clean_detail}\n",
        env!("CARGO_PKG_VERSION"),
        windows_os_label(),
        std::env::consts::ARCH,
        std::process::id(),
    );
    crate::storage::atomic_write(path, report.as_bytes())
}

fn capped_sanitized_backtrace() -> String {
    let raw = std::backtrace::Backtrace::force_capture().to_string();
    let mut out = String::new();
    for (idx, line) in raw.lines().take(MAX_BACKTRACE_LINES).enumerate() {
        let clean = sanitize_diagnostic_text(line);
        if idx > 0 {
            out.push('\n');
        }
        if out.len() + clean.len() > MAX_BACKTRACE_CHARS {
            break;
        }
        out.push_str(&clean);
    }
    out
}

fn install_panic_hook(profile: &Path, role: &'static str) {
    let profile_dir = profile.to_path_buf();
    let crash_path = profile.join("last-crash.txt");
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // Panic messages may quote user input. Keep only the source location, thread, and call stack.
        let source = info
            .location()
            .map_or_else(|| "unknown".into(), |location| sanitize_single_line(&location.to_string(), 160));
        let thread_name = sanitize_single_line(
            std::thread::current().name().unwrap_or("unnamed"),
            64,
        );
        let trace = capped_sanitized_backtrace();
        let detail = format!("Thread: {thread_name}\nSource: {source}\n{trace}");
        if let Err(error) = write_report(&crash_path, role, "Unexpected Rust error", &detail) {
            eprintln!("Could not write Draftr's crash report: {:?}", error.kind());
        }
        if let Ok(guard) = diag_log_lock().try_lock() {
            append_event_locked(&profile_dir, role, &format!("Unexpected crash at {source}"));
            drop(guard);
        }
        previous(info);
    }));
}

pub(crate) fn install_crash_report(profile: &Path) {
    install_panic_hook(profile, "ui");
}

pub(crate) fn install_worker_crash_report(profile: &Path) {
    install_panic_hook(profile, "speech-worker");
}

pub(crate) fn error(event: &str) {
    error_at(&crate::storage::data_dir(), event);
}

pub(crate) fn error_at(profile: &Path, event: &str) {
    let path = profile.join("last-error.txt");
    if let Err(error) = write_report(&path, "ui", event, "") {
        eprintln!("Could not write Draftr's error report: {:?}", error.kind());
    }
    record_event_at(profile, "error", event);
}

pub(crate) fn record_event(component: &str, event: &str) {
    record_event_at(&crate::storage::data_dir(), component, event);
}

pub(crate) fn record_event_at(profile: &Path, component: &str, event: &str) {
    let _guard = match diag_log_lock().lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    append_event_locked(profile, component, event);
}

fn append_event_locked(profile: &Path, component: &str, event: &str) {
    let log_path = profile.join("diagnostics-log.txt");
    if let Some(directory) = log_path.parent() {
        if std::fs::create_dir_all(directory).is_err() {
            return;
        }
    }
    let clean_comp = sanitize_single_line(component, 32);
    let clean_event = sanitize_single_line(event, MAX_EVENT_CHARS);
    if clean_event.is_empty() {
        return;
    }
    let time = crate::storage::now_unix();
    let new_line = format!("[{time}] [{clean_comp}] {clean_event}");

    let existing = read_bounded_diag_file(&log_path).unwrap_or_default();
    let mut lines: Vec<String> = existing
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect();
    lines.push(new_line);
    if lines.len() > MAX_DIAG_LOG_ENTRIES {
        let drop_n = lines.len() - MAX_DIAG_LOG_ENTRIES;
        lines.drain(..drop_n);
    }
    while lines.len() > 1 {
        let total_bytes: usize = lines.iter().map(|l| l.len() + 1).sum();
        if total_bytes <= MAX_DIAG_LOG_BYTES {
            break;
        }
        lines.remove(0);
    }
    let body = format!("{}\n", lines.join("\n"));
    let _ = crate::storage::atomic_write(&log_path, body.as_bytes());
}

pub(crate) fn read_recent_events(profile: &Path) -> Vec<String> {
    let _guard = match diag_log_lock().lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    let Some(raw) = read_bounded_diag_file(&profile.join("diagnostics-log.txt")) else {
        return Vec::new();
    };
    raw.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| sanitize_single_line(l, MAX_EVENT_CHARS + 48))
        .collect()
}

pub(crate) fn read_latest_crash(profile: &Path) -> Option<String> {
    let raw = read_bounded_diag_file(&profile.join("last-crash.txt"))?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(sanitize_diagnostic_text(trimmed))
}

fn fnv1a_hex(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("fnv-{hash:016x}")
}

/// Loads `last-crash.txt` only if its timestamp/fingerprint has not already been marked seen.
pub(crate) fn load_unseen_crash(profile: &Path) -> Option<PendingCrashReport> {
    let raw = read_bounded_diag_file(&profile.join("last-crash.txt"))?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut stamp = None;
    let mut role = String::from("ui");
    let mut source = String::new();
    for line in trimmed.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("Time (Unix seconds):") {
            let val = rest.trim();
            if !val.is_empty() {
                stamp = Some(val.to_owned());
            }
        } else if let Some(rest) = line.strip_prefix("Role:") {
            let val = sanitize_single_line(rest, 32);
            if !val.is_empty() {
                role = val;
            }
        } else if let Some(rest) = line.strip_prefix("Source:") {
            source = sanitize_single_line(rest, 120);
        }
    }
    let stamp = stamp.unwrap_or_else(|| fnv1a_hex(trimmed.as_bytes()));
    if let Ok(seen) = std::fs::read_to_string(profile.join("last-crash-seen.txt")) {
        if seen.trim() == stamp {
            return None;
        }
    }
    Some(PendingCrashReport { stamp, role, source })
}

pub(crate) fn mark_crash_seen(profile: &Path, stamp: &str) {
    let clean = sanitize_single_line(stamp, 64);
    if clean.is_empty() {
        return;
    }
    if let Some(parent) = profile.join("last-crash-seen.txt").parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = crate::storage::atomic_write(&profile.join("last-crash-seen.txt"), clean.as_bytes());
}

pub(crate) fn format_compact_summary(ctx: &DiagnosticContext) -> String {
    let lab = ctx
        .last_lab_summary
        .as_deref()
        .map(|s| format!(" | {}", sanitize_single_line(s, 140)))
        .unwrap_or_default();
    format!(
        "Version: v{} ({}) | Speech: {} | Formatting: {} | Data: {}{lab}",
        sanitize_single_line(&ctx.version, 32),
        sanitize_single_line(&ctx.os_label, 64),
        sanitize_single_line(&ctx.speech_engine, 64),
        sanitize_single_line(&ctx.formatting_mode, 64),
        sanitize_single_line(&ctx.data_dir_redacted, 96)
    )
}

pub(crate) fn format_markdown_report(ctx: &DiagnosticContext) -> String {
    let mut out = String::new();
    out.push_str("### Draftr Environment\n");
    out.push_str(&format!("- Version: `v{}`\n", sanitize_single_line(&ctx.version, 32)));
    out.push_str(&format!(
        "- OS: {} ({})\n",
        sanitize_single_line(&ctx.os_label, 80),
        sanitize_single_line(&ctx.arch, 24)
    ));
    out.push_str(&format!(
        "- Speech: {}\n",
        sanitize_single_line(&ctx.speech_engine, 80)
    ));
    out.push_str(&format!(
        "- Formatting: {}\n",
        sanitize_single_line(&ctx.formatting_mode, 80)
    ));
    out.push_str(&format!(
        "- UI: {} / {}\n",
        sanitize_single_line(&ctx.theme_label, 48),
        sanitize_single_line(&ctx.layout_label, 32)
    ));
    out.push_str(&format!(
        "- Data dir: `{}`\n",
        sanitize_single_line(&ctx.data_dir_redacted, 120)
    ));
    if let Some(permissions) = &ctx.permissions {
        out.push_str(&format!("- Permissions: {}\n", sanitize_single_line(permissions, 120)));
    }
    if let Some(lab) = &ctx.last_lab_summary {
        out.push_str(&format!("- {}\n", sanitize_single_line(lab, 160)));
    }
    if !ctx.recent_events.is_empty() {
        out.push_str("\n### Recent Diagnostic Events\n```text\n");
        let start = ctx.recent_events.len().saturating_sub(10);
        for line in &ctx.recent_events[start..] {
            out.push_str(&sanitize_single_line(line, MAX_EVENT_CHARS + 48));
            out.push('\n');
        }
        out.push_str("```\n");
    }
    if let Some(crash) = &ctx.latest_crash {
        out.push_str("\n### Latest Crash Report\n```text\n");
        let mut chars = 0usize;
        for line in crash.lines().take(24) {
            let clean = sanitize_diagnostic_text(line);
            if chars + clean.len() > 2_000 {
                break;
            }
            out.push_str(&clean);
            out.push('\n');
            chars += clean.len() + 1;
        }
        out.push_str("```\n");
    }
    out
}

fn percent_encode_query_value(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for &b in raw.as_bytes() {
        let unreserved = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~');
        if unreserved {
            out.push(b as char);
        } else {
            out.push('%');
            let hi = (b >> 4) & 0xF;
            let lo = b & 0xF;
            let hex = |n: u8| -> char {
                match n {
                    0..=9 => (b'0' + n) as char,
                    _ => (b'A' + (n - 10)) as char,
                }
            };
            out.push(hex(hi));
            out.push(hex(lo));
        }
    }
    out
}

/// Builds a pre-filled GitHub Issue URL strictly capped at `MAX_ISSUE_URL_BYTES` (`1,600` bytes).
pub(crate) fn build_github_issue_url(kind: IssueKind, ctx: &DiagnosticContext) -> String {
    let ver = sanitize_single_line(&ctx.version, 24);
    let version_param = format!("v{ver}");
    match kind {
        IssueKind::Feature => format!(
            "{GITHUB_NEW_ISSUE_BASE}?template=feature_request.yml&labels=enhancement&version={}",
            percent_encode_query_value(&version_param)
        ),
        IssueKind::Bug | IssueKind::Crash => {
            let mut prefix = format!(
                "{GITHUB_NEW_ISSUE_BASE}?template=bug_report.yml&labels=bug&version={}",
                percent_encode_query_value(&version_param)
            );
            if kind == IssueKind::Crash {
                let title = if let Some(crash) = &ctx.latest_crash {
                    let src = crash
                        .lines()
                        .find_map(|l| l.strip_prefix("Source:"))
                        .map(|s| sanitize_single_line(s, 72))
                        .filter(|s| !s.is_empty() && s != "unknown")
                        .unwrap_or_else(|| "Unexpected error".to_owned());
                    format!("Crash: {src}")
                } else {
                    "Crash report".to_owned()
                };
                prefix.push_str("&title=");
                prefix.push_str(&percent_encode_query_value(&title));
            }
            let env_raw = format!(
                "OS: {} ({})\nSpeech: {}\nFormatting: {}\nLayout: {} / {}",
                sanitize_single_line(&ctx.os_label, 64),
                sanitize_single_line(&ctx.arch, 16),
                sanitize_single_line(&ctx.speech_engine, 64),
                sanitize_single_line(&ctx.formatting_mode, 64),
                sanitize_single_line(&ctx.layout_label, 24),
                sanitize_single_line(&ctx.theme_label, 32),
            );
            let env_key = "&environment=";
            let budget = MAX_ISSUE_URL_BYTES.saturating_sub(prefix.len() + env_key.len());
            if budget > 0 {
                let mut encoded_env = String::new();
                for ch in env_raw.chars() {
                    let mut buf = [0u8; 4];
                    let piece = percent_encode_query_value(ch.encode_utf8(&mut buf));
                    if encoded_env.len() + piece.len() > budget {
                        break;
                    }
                    encoded_env.push_str(&piece);
                }
                if !encoded_env.is_empty() {
                    prefix.push_str(env_key);
                    prefix.push_str(&encoded_env);
                }
            }
            prefix
        }
    }
}

pub(crate) fn validate_approved_github_url(url: &str) -> Result<(), &'static str> {
    if !url.starts_with(APPROVED_GITHUB_PREFIX) {
        return Err("Only approved Draftr GitHub URLs can be opened.");
    }
    if url.len() > MAX_APPROVED_URL_BYTES {
        return Err("GitHub report URL exceeded the safe length limit.");
    }
    if !url.is_ascii() || url.bytes().any(|b| b <= 0x20 || b == 0x7F) {
        return Err("URL contains disallowed or control characters.");
    }
    let path_part = url.split(['?', '#']).next().unwrap_or(url);
    let path_tail = &path_part[APPROVED_GITHUB_PREFIX.len()..];
    if path_part.contains('\\')
        || path_part.contains("..")
        || path_part.contains('%')
        || path_tail.contains("//")
    {
        return Err("URL path contains disallowed traversal characters.");
    }
    Ok(())
}

/// Validates that `url` targets `https://github.com/Sczitzo/draftr/` and launches it via Win32 `ShellExecuteW`.
pub(crate) fn open_approved_github_url(url: &str) -> Result<(), String> {
    validate_approved_github_url(url).map_err(str::to_owned)?;
    #[cfg(windows)]
    {
        use std::ptr::null;
        use windows_sys::Win32::Foundation::{HINSTANCE, HWND};
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        #[link(name = "shell32")]
        extern "system" {
            fn ShellExecuteW(
                hwnd: HWND,
                lpOperation: *const u16,
                lpFile: *const u16,
                lpParameters: *const u16,
                lpDirectory: *const u16,
                nShowCmd: i32,
            ) -> HINSTANCE;
        }

        let op: Vec<u16> = "open".encode_utf16().chain(std::iter::once(0)).collect();
        let target: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
        let res = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                op.as_ptr(),
                target.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            )
        };
        if (res as isize) <= 32 {
            return Err("Windows could not open your default browser.".to_owned());
        }
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        let status = std::process::Command::new("/usr/bin/open")
            .arg(url)
            .status()
            .map_err(|e| format!("macOS could not open your default browser: {e}"))?;
        if !status.success() {
            return Err("macOS could not open your default browser.".to_owned());
        }
        Ok(())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        Err("Browser launching is only supported on Windows and macOS.".to_owned())
    }
}

/// Checks whether user-entered text looks like it contains an API key, auth token, or private key.
/// Intentionally ignores ordinary local file paths so users can describe setup issues freely.
pub(crate) fn contains_secret_token(text: &str) -> bool {
    secret_patterns()[..SECRET_TOKEN_REGEX_SOURCES.len()]
        .iter()
        .any(|(re, _)| re.is_match(text))
}

fn clean_feedback_text(raw: &str, allow_newlines: bool) -> String {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(normalized.len());
    for ch in normalized.chars() {
        if allow_newlines && (ch == '\n' || ch == '\t') {
            out.push(ch);
        } else if ch.is_control() {
            if !allow_newlines {
                out.push(' ');
            }
        } else {
            out.push(ch);
        }
    }
    out.trim().to_owned()
}

pub(crate) fn validate_feedback_payload(
    comment_raw: &str,
    version_raw: &str,
    contact_raw: &str,
) -> Result<FeedbackPayload, String> {
    let comment = clean_feedback_text(comment_raw, true);
    let comment_chars = comment.chars().count();
    if comment_chars == 0 {
        return Err("Write or dictate a quick comment before sending.".to_owned());
    }
    if comment_chars > MAX_FEEDBACK_COMMENT_CHARS {
        return Err(format!(
            "Comment must be {MAX_FEEDBACK_COMMENT_CHARS} characters or fewer (currently {comment_chars})."
        ));
    }

    let contact = clean_feedback_text(contact_raw, false);
    if contact.chars().count() > MAX_FEEDBACK_CONTACT_CHARS {
        return Err(format!(
            "Optional reply contact must be {MAX_FEEDBACK_CONTACT_CHARS} characters or fewer."
        ));
    }

    if contains_secret_token(&comment) || contains_secret_token(&contact) {
        return Err(
            "Your note looks like it contains an API key or secret token. Remove secrets before sending."
                .to_owned(),
        );
    }

    let version: String = version_raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-'))
        .take(32)
        .collect();
    let version = if version.is_empty() {
        "unknown".to_owned()
    } else {
        version
    };

    Ok(FeedbackPayload { comment, version, contact })
}

fn validate_feedback_endpoint(endpoint: &str) -> Result<(), String> {
    if endpoint == APPROVED_FEEDBACK_ENDPOINT {
        return Ok(());
    }
    #[cfg(test)]
    if endpoint.starts_with("http://127.0.0.1:") {
        return Ok(());
    }
    Err("Only Draftr's approved feedback endpoint can be used.".to_owned())
}

pub(crate) fn submit_user_feedback(
    payload: &FeedbackPayload,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<(), String> {
    submit_user_feedback_to_url(APPROVED_FEEDBACK_ENDPOINT, payload, cancel, true)
}

pub(crate) fn submit_user_feedback_to_url(
    endpoint: &str,
    payload: &FeedbackPayload,
    cancel: &std::sync::atomic::AtomicBool,
    use_env_proxy: bool,
) -> Result<(), String> {
    use std::io::Read;
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    validate_feedback_endpoint(endpoint)?;
    if cancel.load(Ordering::Acquire) {
        return Err("Stopped waiting — your comment is still here.".to_owned());
    }

    let mut builder = ureq::AgentBuilder::new()
        .redirects(0)
        .tls_config(crate::cloud_tls::config())
        .timeout_connect(Duration::from_secs(8))
        .timeout_read(Duration::from_secs(10))
        .timeout(Duration::from_secs(12));
    if use_env_proxy {
        builder = builder.try_proxy_from_env(true);
    }
    let agent = builder.build();

    let body = serde_json::json!({
        "comment": payload.comment,
        "version": payload.version,
        "contact": payload.contact,
    });
    let ua = format!("draftr/{}", payload.version);

    let res = agent
        .post(endpoint)
        .set("Accept", "application/json")
        .set("X-Draftr-Client", "desktop-v1")
        .set("User-Agent", &ua)
        .send_json(body);

    if cancel.load(Ordering::Acquire) {
        return Err("Stopped waiting — your comment is still here.".to_owned());
    }

    match res {
        Ok(resp) => {
            if (200..=299).contains(&resp.status()) {
                Ok(())
            } else {
                Err(format!(
                    "Feedback service returned HTTP {} — your comment is still here.",
                    resp.status()
                ))
            }
        }
        Err(ureq::Error::Status(code, resp)) => {
            let mut raw = Vec::new();
            let _ = resp
                .into_reader()
                .take(MAX_FEEDBACK_ERROR_BODY_BYTES)
                .read_to_end(&mut raw);
            let server_msg = serde_json::from_slice::<serde_json::Value>(&raw)
                .ok()
                .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(str::to_owned))
                .map(|s| sanitize_single_line(&s, 200))
                .filter(|s| !s.is_empty());
            if let Some(msg) = server_msg {
                return Err(msg);
            }
            match code {
                429 => Err(
                    "Too many comments sent recently. Please wait a few minutes and try again."
                        .to_owned(),
                ),
                400 | 413 => {
                    Err("Comment could not be accepted. Please shorten or edit it and try again.".to_owned())
                }
                _ => Err(format!(
                    "Feedback service returned HTTP {code}. Please try again — your comment is still here."
                )),
            }
        }
        Err(ureq::Error::Transport(_)) => Err(
            "Could not reach the feedback service. Check your internet connection — your comment is still here."
                .to_owned(),
        ),
    }
}

pub(crate) fn char_len_bucket(char_count: usize) -> &'static str {
    match char_count {
        0 => "0",
        1..=40 => "1-40",
        41..=200 => "41-200",
        201..=1_000 => "201-1000",
        _ => "1000+",
    }
}

fn sanitize_delivery_receipt(raw: &DeliveryFlightReceipt) -> DeliveryFlightReceipt {
    DeliveryFlightReceipt {
        unix: raw.unix,
        app_name: sanitize_single_line(&raw.app_name, 64),
        window_class: sanitize_single_line(&raw.window_class, 64),
        focus_class: sanitize_single_line(&raw.focus_class, 64),
        cross_pid_focus: raw.cross_pid_focus,
        recording_mode: sanitize_single_line(&raw.recording_mode, 24),
        route: sanitize_single_line(&raw.route, 32),
        reported_outcome: sanitize_single_line(&raw.reported_outcome, 64),
        failure_code: sanitize_single_line(&raw.failure_code, 48),
        sent_keys: raw.sent_keys,
        target_read_clipboard: raw.target_read_clipboard,
        null_window_reader: raw.null_window_reader,
        pre_paste_rendered: raw.pre_paste_rendered,
        had_html: raw.had_html,
        clipboard_restored: raw.clipboard_restored,
        char_bucket: sanitize_single_line(&raw.char_bucket, 16),
        multiline: raw.multiline,
        audio_ms: raw.audio_ms,
        processing_ms: raw.processing_ms,
        receipt_wait_ms: raw.receipt_wait_ms,
        speech_engine: sanitize_single_line(&raw.speech_engine, 64),
        formatting_mode: sanitize_single_line(&raw.formatting_mode, 64),
    }
}

pub(crate) fn record_delivery_receipt(receipt: &DeliveryFlightReceipt) {
    record_delivery_receipt_at(&crate::storage::data_dir(), receipt);
}

pub(crate) fn record_delivery_receipt_at(profile: &Path, receipt: &DeliveryFlightReceipt) {
    let _guard = match diag_log_lock().lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    let path = profile.join(FLIGHT_RECORDER_FILE);
    if let Some(parent) = path.parent() {
        if std::fs::create_dir_all(parent).is_err() {
            return;
        }
    }
    let clean = sanitize_delivery_receipt(receipt);
    let Ok(new_line) = serde_json::to_string(&clean) else {
        return;
    };
    let existing = read_bounded_diag_file(&path).unwrap_or_default();
    let mut lines: Vec<String> = existing
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect();
    lines.push(new_line);
    if lines.len() > MAX_FLIGHT_RECEIPTS {
        let drop_n = lines.len() - MAX_FLIGHT_RECEIPTS;
        lines.drain(..drop_n);
    }
    while lines.len() > 1 {
        let total_bytes: usize = lines.iter().map(|l| l.len() + 1).sum();
        if total_bytes <= MAX_FLIGHT_BYTES {
            break;
        }
        lines.remove(0);
    }
    let body = format!("{}\n", lines.join("\n"));
    let _ = crate::storage::atomic_write(&path, body.as_bytes());
}

pub(crate) fn read_delivery_receipts(profile: &Path) -> Vec<DeliveryFlightReceipt> {
    let _guard = match diag_log_lock().lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    let Some(raw) = read_bounded_diag_file(&profile.join(FLIGHT_RECORDER_FILE)) else {
        return Vec::new();
    };
    raw.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .filter_map(|line| serde_json::from_str::<DeliveryFlightReceipt>(line).ok())
        .map(|r| sanitize_delivery_receipt(&r))
        .collect()
}

pub(crate) fn find_or_synthesize_receipt_for_history(
    profile: &Path,
    entry: &crate::storage::HistoryEntry,
    formatting_mode: &str,
) -> DeliveryFlightReceipt {
    let receipts = read_delivery_receipts(profile);
    let entry_app = sanitize_single_line(&entry.app_name, 64);
    if let Some(found) = receipts.into_iter().rev().find(|r| {
        r.unix.abs_diff(entry.unix) <= 2
            && (entry_app.is_empty()
                || r.app_name.is_empty()
                || r.app_name.eq_ignore_ascii_case(&entry_app))
    }) {
        return found;
    }
    let text = entry.text();
    let audio_ms = (entry.seconds.max(0.0) * 1000.0).round() as u32;
    let processing_ms = (entry.processing_secs.max(0.0) * 1000.0).round() as u32;
    let mode = if entry.kind.eq_ignore_ascii_case("command") {
        "command"
    } else {
        "dictation"
    };
    sanitize_delivery_receipt(&DeliveryFlightReceipt {
        unix: entry.unix,
        app_name: entry_app,
        window_class: String::new(),
        focus_class: String::new(),
        cross_pid_focus: false,
        recording_mode: mode.to_owned(),
        route: "history_metadata_only".to_owned(),
        reported_outcome: entry.outcome.clone(),
        failure_code: "none".to_owned(),
        sent_keys: 0,
        target_read_clipboard: entry.outcome.eq_ignore_ascii_case("paste confirmed"),
        null_window_reader: false,
        pre_paste_rendered: false,
        had_html: false,
        clipboard_restored: false,
        char_bucket: char_len_bucket(text.chars().count()).to_owned(),
        multiline: text.contains('\n'),
        audio_ms,
        processing_ms,
        receipt_wait_ms: 0,
        speech_engine: entry.engine.clone(),
        formatting_mode: formatting_mode.to_owned(),
    })
}

pub(crate) fn compute_report_fingerprint(
    kind: ReportKind,
    receipt: Option<&DeliveryFlightReceipt>,
    crash: Option<&PendingCrashReport>,
) -> String {
    let key = match kind {
        ReportKind::DeliveryIssue => {
            let Some(r) = receipt else {
                return String::new();
            };
            format!(
                "delivery|{}|{}|{}|{}|{}|{}",
                r.app_name.trim().to_ascii_lowercase(),
                r.window_class.trim().to_ascii_lowercase(),
                r.focus_class.trim().to_ascii_lowercase(),
                r.route.trim().to_ascii_lowercase(),
                r.reported_outcome.trim().to_ascii_lowercase(),
                r.failure_code.trim().to_ascii_lowercase(),
            )
        }
        ReportKind::Crash => {
            let Some(c) = crash.filter(|c| !c.source.trim().is_empty() && c.source.trim() != "unknown") else {
                return String::new();
            };
            format!(
                "crash|{}|{}",
                c.role.trim().to_ascii_lowercase(),
                c.source.trim().to_ascii_lowercase(),
            )
        }
        ReportKind::Bug | ReportKind::Comment => return String::new(),
    };
    let hash = fnv1a_hex(key.as_bytes());
    hash.replacen("fnv-", "fp-", 1)
}

pub(crate) fn format_problem_report_preview(
    kind: ReportKind,
    ctx: &DiagnosticContext,
    receipt: Option<&DeliveryFlightReceipt>,
    fingerprint: &str,
) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "Report type: {} | Fingerprint: {}\n",
        kind.label(),
        sanitize_single_line(fingerprint, 40)
    ));
    out.push_str(&format!(
        "Draftr v{} | {} ({})\n",
        sanitize_single_line(&ctx.version, 32),
        sanitize_single_line(&ctx.os_label, 64),
        sanitize_single_line(&ctx.arch, 16)
    ));
    out.push_str(&format!(
        "Speech: {} | Formatting: {} | Layout: {}\n",
        sanitize_single_line(&ctx.speech_engine, 64),
        sanitize_single_line(&ctx.formatting_mode, 64),
        sanitize_single_line(&ctx.layout_label, 24),
    ));
    if let Some(r) = receipt {
        let app = if r.app_name.is_empty() { "Unknown app" } else { &r.app_name };
        let classes = match (r.window_class.is_empty(), r.focus_class.is_empty()) {
            (true, true) => "n/a".to_owned(),
            (false, true) => r.window_class.clone(),
            (true, false) => r.focus_class.clone(),
            (false, false) if r.window_class == r.focus_class => r.window_class.clone(),
            (false, false) => format!("{} -> {}", r.window_class, r.focus_class),
        };
        out.push_str("\nDelivery receipt (no dictated words):\n");
        out.push_str(&format!(
            "- Target: {app} | Classes: {classes} | Cross-PID focus: {}\n",
            r.cross_pid_focus
        ));
        out.push_str(&format!(
            "- Mode: {} | Route: {} | Reported: {} | Code: {}\n",
            if r.recording_mode.is_empty() { "dictation" } else { &r.recording_mode },
            if r.route.is_empty() { "unknown" } else { &r.route },
            if r.reported_outcome.is_empty() { "unknown" } else { &r.reported_outcome },
            if r.failure_code.is_empty() { "none" } else { &r.failure_code },
        ));
        out.push_str(&format!(
            "- Paste signals: keys={} target_read={} null_reader={} pre_rendered={} html={} restored={}\n",
            r.sent_keys,
            r.target_read_clipboard,
            r.null_window_reader,
            r.pre_paste_rendered,
            r.had_html,
            r.clipboard_restored,
        ));
        out.push_str(&format!(
            "- Shape & timing: chars={} multiline={} audio={}ms proc={}ms wait={}ms\n",
            if r.char_bucket.is_empty() { "0" } else { &r.char_bucket },
            r.multiline,
            r.audio_ms,
            r.processing_ms,
            r.receipt_wait_ms,
        ));
    }
    if !ctx.recent_events.is_empty() {
        out.push_str("\nRecent scrubbed events:\n");
        let start = ctx.recent_events.len().saturating_sub(6);
        for line in &ctx.recent_events[start..] {
            out.push_str("- ");
            out.push_str(&sanitize_single_line(line, MAX_EVENT_CHARS));
            out.push('\n');
        }
    }
    if let Some(crash) = &ctx.latest_crash {
        out.push_str("\nLatest crash:\n");
        let mut chars = 0usize;
        for line in crash.lines().take(14) {
            let clean = sanitize_diagnostic_text(line);
            if chars + clean.len() > 1_200 {
                break;
            }
            out.push_str(&clean);
            out.push('\n');
            chars += clean.len() + 1;
        }
    }
    let clean = sanitize_diagnostic_text(&out);
    if clean.chars().count() <= MAX_PROBLEM_DIAGNOSTICS_CHARS {
        clean
    } else {
        let mut cut: String = clean
            .chars()
            .take(MAX_PROBLEM_DIAGNOSTICS_CHARS.saturating_sub(16))
            .collect();
        cut.push_str("\n[truncated]");
        cut
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn validate_problem_report_payload(
    kind: ReportKind,
    issue_tag_raw: &str,
    issue_tag_label: &str,
    note_raw: &str,
    version_raw: &str,
    contact_raw: &str,
    fingerprint_raw: &str,
    diagnostics_raw: &str,
) -> Result<ProblemReportPayload, String> {
    let issue_tag: String = issue_tag_raw
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        .take(48)
        .collect();
    let note = clean_feedback_text(note_raw, true);
    let tag_label = clean_feedback_text(issue_tag_label, false);

    // Ensure `comment` is always non-empty (compatible with both legacy and upgraded Worker)
    // when either a quick tag or a crash report is submitted without typing extra prose.
    let comment = if !note.is_empty() {
        if !tag_label.is_empty() && kind == ReportKind::DeliveryIssue {
            format!("[{tag_label}] {note}")
        } else {
            note
        }
    } else if !tag_label.is_empty() {
        format!("[{}] {tag_label}", kind.label())
    } else if kind == ReportKind::Crash {
        format!("[{}] User reported previous session crash.", kind.label())
    } else {
        return Err("Pick a quick issue tag or write a brief note before sending.".to_owned());
    };

    let comment_chars = comment.chars().count();
    if comment_chars > MAX_FEEDBACK_COMMENT_CHARS {
        return Err(format!(
            "Note must be {MAX_FEEDBACK_COMMENT_CHARS} characters or fewer (currently {comment_chars})."
        ));
    }

    let contact = clean_feedback_text(contact_raw, false);
    if contact.chars().count() > MAX_FEEDBACK_CONTACT_CHARS {
        return Err(format!(
            "Optional reply contact must be {MAX_FEEDBACK_CONTACT_CHARS} characters or fewer."
        ));
    }

    let diagnostics = {
        let cleaned = sanitize_diagnostic_text(diagnostics_raw).trim().to_owned();
        if cleaned.chars().count() > MAX_PROBLEM_DIAGNOSTICS_CHARS {
            let mut cut: String = cleaned
                .chars()
                .take(MAX_PROBLEM_DIAGNOSTICS_CHARS.saturating_sub(16))
                .collect();
            cut.push_str("\n[truncated]");
            cut
        } else {
            cleaned
        }
    };

    if contains_secret_token(&comment)
        || contains_secret_token(&contact)
        || contains_secret_token(&diagnostics)
    {
        return Err(
            "Your report looks like it contains an API key or secret token. Remove secrets before sending."
                .to_owned(),
        );
    }

    let version: String = version_raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-'))
        .take(32)
        .collect();
    let version = if version.is_empty() {
        "unknown".to_owned()
    } else {
        version
    };

    let fingerprint: String = fingerprint_raw
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        .take(40)
        .collect();

    Ok(ProblemReportPayload {
        kind,
        issue_tag,
        comment,
        version,
        contact,
        fingerprint,
        diagnostics,
    })
}

pub(crate) fn submit_problem_report(
    payload: &ProblemReportPayload,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<(), String> {
    submit_problem_report_to_url(APPROVED_FEEDBACK_ENDPOINT, payload, cancel, true)
}

pub(crate) fn submit_problem_report_to_url(
    endpoint: &str,
    payload: &ProblemReportPayload,
    cancel: &std::sync::atomic::AtomicBool,
    use_env_proxy: bool,
) -> Result<(), String> {
    use std::io::Read;
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    validate_feedback_endpoint(endpoint)?;
    if cancel.load(Ordering::Acquire) {
        return Err("Stopped waiting — your report is still here.".to_owned());
    }

    let mut builder = ureq::AgentBuilder::new()
        .redirects(0)
        .tls_config(crate::cloud_tls::config())
        .timeout_connect(Duration::from_secs(8))
        .timeout_read(Duration::from_secs(10))
        .timeout(Duration::from_secs(12));
    if use_env_proxy {
        builder = builder.try_proxy_from_env(true);
    }
    let agent = builder.build();

    let body = serde_json::json!({
        "comment": payload.comment,
        "version": payload.version,
        "contact": payload.contact,
        "kind": payload.kind.as_str(),
        "issue_tag": payload.issue_tag,
        "fingerprint": payload.fingerprint,
        "diagnostics": payload.diagnostics,
    });
    let ua = format!("draftr/{}", payload.version);

    let res = agent
        .post(endpoint)
        .set("Accept", "application/json")
        .set("X-Draftr-Client", "desktop-v1")
        .set("User-Agent", &ua)
        .send_json(body);

    if cancel.load(Ordering::Acquire) {
        return Err("Stopped waiting — your report is still here.".to_owned());
    }

    match res {
        Ok(resp) => {
            if (200..=299).contains(&resp.status()) {
                Ok(())
            } else {
                Err(format!(
                    "Report service returned HTTP {} — your report is still here.",
                    resp.status()
                ))
            }
        }
        Err(ureq::Error::Status(code, resp)) => {
            let mut raw = Vec::new();
            let _ = resp
                .into_reader()
                .take(MAX_FEEDBACK_ERROR_BODY_BYTES)
                .read_to_end(&mut raw);
            let server_msg = serde_json::from_slice::<serde_json::Value>(&raw)
                .ok()
                .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(str::to_owned))
                .map(|s| sanitize_single_line(&s, 200))
                .filter(|s| !s.is_empty());
            if let Some(msg) = server_msg {
                return Err(msg);
            }
            match code {
                429 => Err(
                    "Too many reports sent recently. Please wait a few minutes and try again."
                        .to_owned(),
                ),
                400 | 413 => Err(
                    "Report could not be accepted. Please shorten your note and try again."
                        .to_owned(),
                ),
                _ => Err(format!(
                    "Report service returned HTTP {code}. Please try again — your report is still here."
                )),
            }
        }
        Err(ureq::Error::Transport(_)) => Err(
            "Could not reach the report service. Check your internet connection — your report is still here."
                .to_owned(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_profile(tag: &str) -> std::path::PathBuf {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let id = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "draftr-diag-test-{tag}-{}-{id}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn report_replaces_the_previous_error_and_has_a_date_and_version() {
        let path = std::env::temp_dir().join(format!("draftr-report-{}.txt", std::process::id()));
        write_report(&path, "ui", "Previous error", "").unwrap();
        write_report(&path, "ui", "Latest error", "").unwrap();
        let report = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert!(report.contains(env!("CARGO_PKG_VERSION")));
        assert!(report.contains("Time (Unix seconds):"));
        assert!(report.contains("Latest error"));
        assert!(!report.contains("Previous error"));
    }

    #[test]
    fn sanitize_scrubs_usernames_paths_and_tokens() {
        let raw = concat!(
            "Failed reading \"C:\\Users\\Alice\\AppData\\Roaming\\Draftr\\history.jsonl\" ",
            "and /Users/John Doe/Desktop/key.txt with sk-proj-secretkey123456 ",
            "AIzaSyDummyKeyValue9999999, Bearer tok_abcdef123456, ",
            "x-api-key: hdr_secret_111, xi-api-key=hdr_secret_222, x-goog-api-key: hdr_secret_333"
        );
        let clean = sanitize_diagnostic_text(raw);
        assert!(!clean.contains("Alice"), "leaked Windows user: {clean}");
        assert!(!clean.contains("John"), "leaked spaced Unix user: {clean}");
        assert!(!clean.contains("Doe"), "leaked spaced Unix surname: {clean}");
        assert!(!clean.contains("secretkey123456"), "leaked sk token: {clean}");
        assert!(!clean.contains("AIzaSyDummyKeyValue9999999"), "leaked Gemini key: {clean}");
        assert!(!clean.contains("tok_abcdef123456"), "leaked Bearer token: {clean}");
        assert!(!clean.contains("hdr_secret_111"), "leaked x-api-key: {clean}");
        assert!(!clean.contains("hdr_secret_222"), "leaked xi-api-key: {clean}");
        assert!(!clean.contains("hdr_secret_333"), "leaked x-goog-api-key: {clean}");
        assert!(clean.contains("<user>"));
        assert!(clean.contains("[REDACTED]"));
    }

    #[test]
    fn ring_log_caps_at_20_events_and_preserves_recent_entries() {
        let dir = temp_profile("ring");
        for i in 1..=25 {
            record_event_at(&dir, "speech-worker", &format!("event-{i:02}"));
        }
        let events = read_recent_events(&dir);
        assert_eq!(events.len(), 20);
        assert!(events[0].contains("event-06"));
        assert!(events[19].contains("event-25"));
        let log_bytes = std::fs::read(dir.join("diagnostics-log.txt")).unwrap();
        assert!(log_bytes.len() <= MAX_DIAG_LOG_BYTES);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unseen_crash_surfaces_once_then_resurfaces_on_newer_crash() {
        let dir = temp_profile("crash-once");
        assert!(load_unseen_crash(&dir).is_none());

        std::fs::write(
            dir.join("last-crash.txt"),
            "Draftr 1.5.2\nTime (Unix seconds): 1700000001\nRole: ui\nSource: src\\app.rs:42:5\n",
        )
        .unwrap();
        let first = load_unseen_crash(&dir).expect("fresh crash must load");
        assert_eq!(first.stamp, "1700000001");
        assert_eq!(first.role, "ui");
        assert_eq!(first.source, "src\\app.rs:42:5");

        mark_crash_seen(&dir, &first.stamp);
        assert!(
            load_unseen_crash(&dir).is_none(),
            "marked crash must not nag on next launch"
        );

        std::fs::write(
            dir.join("last-crash.txt"),
            "Draftr 1.5.2\nTime (Unix seconds): 1700000099\nRole: speech-worker\nSource: src\\speech.rs:88:1\n",
        )
        .unwrap();
        let second = load_unseen_crash(&dir).expect("newer crash timestamp must resurface");
        assert_eq!(second.stamp, "1700000099");
        assert_eq!(second.role, "speech-worker");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn github_url_builder_caps_length_and_allowlist_blocks_bad_urls() {
        let ctx = DiagnosticContext {
            version: "1.5.2".into(),
            os_label: "Windows 11 (Build 26300.1)".into(),
            arch: "x86_64".into(),
            speech_engine: "Parakeet 0.6B".repeat(40),
            formatting_mode: "Built-in AI".repeat(40),
            theme_label: "Classic blueprint".into(),
            layout_label: "Sidebar".into(),
            data_dir_redacted: "%APPDATA%\\Draftr".into(),
            last_lab_summary: None,
            recent_events: vec!["[1] [error] sample".into()],
            latest_crash: Some("Source: src\\main.rs:10:1\n".repeat(40)),
            permissions: None,
        };

        let bug_url = build_github_issue_url(IssueKind::Bug, &ctx);
        assert!(bug_url.len() <= MAX_ISSUE_URL_BYTES, "len={}", bug_url.len());
        assert!(validate_approved_github_url(&bug_url).is_ok());

        let crash_url = build_github_issue_url(IssueKind::Crash, &ctx);
        assert!(crash_url.len() <= MAX_ISSUE_URL_BYTES);
        assert!(crash_url.contains("title=Crash%3A%20src%5Cmain.rs%3A10%3A1"));
        assert!(validate_approved_github_url(&crash_url).is_ok());

        let feat_url = build_github_issue_url(IssueKind::Feature, &ctx);
        assert!(validate_approved_github_url(&feat_url).is_ok());
        assert!(feat_url.contains("template=feature_request.yml"));

        for bad in [
            "http://github.com/Sczitzo/draftr/issues/new",
            "https://github.com/OtherUser/draftr/issues/new",
            "https://github.com/Sczitzo/draftr/issues/new & calc.exe",
            "https://github.com/Sczitzo/draftr/issues/new\ncalc",
            "https://github.com/Sczitzo/draftr/issues/../../evil",
            "https://github.com/Sczitzo/draftr/%2e./%2e./OtherUser/evil",
            "https://github.com/Sczitzo/draftr/.%2e/OtherUser/evil",
            "https://github.com/Sczitzo/draftr/%252e%252e/evil",
            "https://github.com/Sczitzo/draftr/%5cevil",
            "https://github.com/Sczitzo/draftr//../evil",
            "javascript:alert(1)",
        ] {
            assert!(
                validate_approved_github_url(bad).is_err(),
                "expected rejection for {bad}"
            );
        }
    }

    #[test]
    fn sanitize_redacts_modern_secrets_mixed_slashes_unc_and_caps_reads() {
        let sample = concat!(
            "eleven=sk_1234567890abcdef1234567890 ",
            "url=https://generativelanguage.googleapis.com/v1?key=AIzaSySecret1234567890&api_key=tok_abc987654 ",
            "aws=AKIAIOSFODNN7EXAMPLE ",
            "slack=xoxb-1234567890-abcdef ",
            "db=postgres://admin:supersecret@db.internal:5432/prod ",
            "pem=-----BEGIN PRIVATE KEY-----\nMIIEvAIBADANBg\n-----END PRIVATE KEY----- ",
            "mixed=C:\\Users/Alice/AppData/Draftr ",
            "unc=\\\\fileserver\\private\\notes.txt"
        );
        let scrubbed = sanitize_diagnostic_text(sample);
        for forbidden in [
            "sk_1234567890abcdef1234567890",
            "AIzaSySecret1234567890",
            "tok_abc987654",
            "AKIAIOSFODNN7EXAMPLE",
            "xoxb-1234567890-abcdef",
            "supersecret",
            "MIIEvAIBADANBg",
            "Alice",
            "fileserver",
        ] {
            assert!(
                !scrubbed.contains(forbidden),
                "sanitize_diagnostic_text leaked {forbidden:?} in: {scrubbed}"
            );
        }

        // Bounded read cap (64 KB) on diagnostics-log.txt & last-crash.txt.
        let dir = std::env::temp_dir().join(format!("draftr-f12-s1-diag-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let big = format!("{}END_MARKER", "A".repeat(80 * 1024));
        std::fs::write(dir.join("last-crash.txt"), &big).unwrap();
        let crash = read_latest_crash(&dir).expect("should read capped prefix");
        assert!(crash.len() <= 64 * 1024 + 64, "crash len exceeded 64KB cap: {}", crash.len());
        assert!(!crash.contains("END_MARKER"), "bytes past 64KB cap should not be read");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn feedback_submission_validates_bounds_rejects_secrets_and_posts_once() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        use std::sync::Arc;

        // 1. Endpoint pinning, bounds & secret validation
        assert_eq!(
            APPROVED_FEEDBACK_ENDPOINT,
            "https://draftr-feedback.sczitzo.workers.dev/v1/feedback"
        );
        assert!(validate_feedback_payload("   \n\t ", "1.23.1", "").is_err());
        let too_long = "é".repeat(MAX_FEEDBACK_COMMENT_CHARS + 1);
        assert!(validate_feedback_payload(&too_long, "1.23.1", "").is_err());
        let max_ok = "é".repeat(MAX_FEEDBACK_COMMENT_CHARS);
        let ok_payload = validate_feedback_payload(&max_ok, "1.23.1", "cam@example.com")
            .expect("2000 Unicode chars should be accepted");
        assert_eq!(ok_payload.comment.chars().count(), MAX_FEEDBACK_COMMENT_CHARS);
        assert_eq!(ok_payload.contact, "cam@example.com");

        let long_contact = "a".repeat(MAX_FEEDBACK_CONTACT_CHARS + 1);
        assert!(validate_feedback_payload("Nice app", "1.23.1", &long_contact).is_err());

        for secret_note in [
            "my key is sk-proj-1234567890abcdef",
            "google key AIzaSyA123456789012345",
            "token ghp_1234567890abcdef",
            concat!("gitlab glpat-", "1234567890abcdefABCD"),
            concat!("gitlab deploy gldt-", "1234567890abcdefABCD"),
            concat!("gitlab runner glrt-", "1234567890abcdefABCD"),
            "-----BEGIN PRIVATE KEY-----\nabc",
        ] {
            let err = validate_feedback_payload(secret_note, "1.23.1", "").unwrap_err();
            assert!(
                err.to_ascii_lowercase().contains("secret")
                    || err.to_ascii_lowercase().contains("api key"),
                "expected secret warning, got {err}"
            );
        }

        // Normal Windows paths and prose must NOT be falsely rejected as secrets.
        assert!(
            validate_feedback_payload(
                "Installed Draftr in C:\\Users\\Cam\\Apps and dictation works great!",
                "1.23.1",
                "",
            )
            .is_ok()
        );

        // 2. Disallowed endpoint URL must be rejected before connecting.
        let valid = validate_feedback_payload("Love the floating pill", "1.23.1", "@cam").unwrap();
        let cancel = AtomicBool::new(false);
        assert!(
            submit_user_feedback_to_url("https://evil.example/v1/feedback", &valid, &cancel, false)
                .is_err()
        );

        // 3. Mock 127.0.0.1 server verifying exact POST payload, header, 201 OK, 429 single-shot (0 retries), and pre-cancel.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_srv = Arc::clone(&hits);
        let server = std::thread::spawn(move || {
            let mut captured = Vec::new();
            for (idx, stream) in listener.incoming().take(2).enumerate() {
                let mut stream = stream.unwrap();
                hits_srv.fetch_add(1, Ordering::SeqCst);
                let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(2)));
                let mut raw = Vec::new();
                let mut tmp = [0u8; 2048];
                let mut expected_total: Option<usize> = None;
                loop {
                    match stream.read(&mut tmp) {
                        Ok(0) => break,
                        Ok(n) => {
                            raw.extend_from_slice(&tmp[..n]);
                            if expected_total.is_none() {
                                if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                                    let hdr = String::from_utf8_lossy(&raw[..pos]).to_ascii_lowercase();
                                    let cl = hdr
                                        .lines()
                                        .find_map(|l| l.strip_prefix("content-length:"))
                                        .and_then(|v| v.trim().parse::<usize>().ok())
                                        .unwrap_or(0);
                                    expected_total = Some(pos + 4 + cl);
                                }
                            }
                            if expected_total.is_some_and(|need| raw.len() >= need) {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
                captured.push(String::from_utf8_lossy(&raw).into_owned());
                if idx == 0 {
                    let _ = stream.write_all(
                        b"HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}",
                    );
                } else {
                    let body = b"{\"ok\":false,\"error\":\"Please wait a few minutes.\"}";
                    let header = format!(
                        "HTTP/1.1 429 Too Many Requests\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(header.as_bytes());
                    let _ = stream.write_all(body);
                }
                let _ = stream.flush();
                let _ = stream.shutdown(std::net::Shutdown::Write);
            }
            captured
        });

        let url = format!("http://{addr}/v1/feedback");
        // Pre-canceled must not hit the server at all.
        let precanceled = AtomicBool::new(true);
        assert!(submit_user_feedback_to_url(&url, &valid, &precanceled, false).is_err());
        assert_eq!(hits.load(Ordering::SeqCst), 0);

        // 201 Created succeeds.
        assert!(submit_user_feedback_to_url(&url, &valid, &cancel, false).is_ok());

        // 429 surfaces server error and never retries.
        let err_429 = submit_user_feedback_to_url(&url, &valid, &cancel, false).unwrap_err();
        assert!(err_429.contains("Please wait a few minutes."), "got {err_429}");

        let captured = server.join().unwrap();
        assert_eq!(hits.load(Ordering::SeqCst), 2);
        let first_req = &captured[0];
        assert!(first_req.starts_with("POST /v1/feedback "));
        assert!(first_req.to_ascii_lowercase().contains("x-draftr-client: desktop-v1"));
        assert!(first_req.contains("\"comment\":\"Love the floating pill\""));
        assert!(first_req.contains("\"version\":\"1.23.1\""));
        assert!(first_req.contains("\"contact\":\"@cam\""));
    }

    #[test]
    fn flight_recorder_stores_bounded_scrubbed_receipts_with_zero_dictated_words() {
        let dir = temp_profile("flight_recorder");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        for i in 0..30u64 {
            let r = DeliveryFlightReceipt {
                unix: 1_700_000_000 + i,
                app_name: if i == 29 { "Slack".into() } else { format!("App{i}") },
                window_class: "Chrome_WidgetWin_1".into(),
                focus_class: "Chrome_RenderWidgetHostHWND".into(),
                cross_pid_focus: false,
                recording_mode: "dictation".into(),
                route: "clipboard_ctrl_v".into(),
                reported_outcome: "paste confirmed".into(),
                failure_code: "none".into(),
                sent_keys: 4,
                target_read_clipboard: true,
                null_window_reader: true,
                pre_paste_rendered: false,
                had_html: false,
                clipboard_restored: true,
                char_bucket: char_len_bucket(42).into(),
                multiline: false,
                audio_ms: 1400,
                processing_ms: 320,
                receipt_wait_ms: 48,
                speech_engine: "Parakeet".into(),
                formatting_mode: "qwen3-4b (Built-in AI)".into(),
            };
            record_delivery_receipt_at(&dir, &r);
        }

        let loaded = read_delivery_receipts(&dir);
        assert_eq!(loaded.len(), MAX_FLIGHT_RECEIPTS);
        assert_eq!(loaded.first().unwrap().unix, 1_700_000_005);
        assert_eq!(loaded.last().unwrap().app_name, "Slack");

        let matching_entry = crate::storage::HistoryEntry {
            when: "2026-12-16 11:04".into(),
            unix: 1_700_000_029,
            raw: "CANARY_SECRET_SPOKEN_WORDS_DO_NOT_LEAK".into(),
            cleaned: "CANARY_SECRET_SPOKEN_WORDS_DO_NOT_LEAK".into(),
            seconds: 1.4,
            processing_secs: 0.32,
            engine: "Parakeet".into(),
            outcome: "paste confirmed".into(),
            app_name: "Slack".into(),
            ..Default::default()
        };
        let matched = find_or_synthesize_receipt_for_history(&dir, &matching_entry, "Off");
        assert_eq!(matched.window_class, "Chrome_WidgetWin_1");
        assert_eq!(matched.route, "clipboard_ctrl_v");
        assert!(matched.null_window_reader);

        let older_entry = crate::storage::HistoryEntry {
            when: "2026-12-01 09:00".into(),
            unix: 1_600_000_000,
            raw: "CANARY_OLDER_PRIVATE_TEXT".into(),
            cleaned: "CANARY_OLDER_PRIVATE_TEXT".into(),
            seconds: 2.5,
            processing_secs: 0.4,
            engine: "Whisper".into(),
            outcome: "paste confirmed".into(),
            app_name: "Notepad".into(),
            ..Default::default()
        };
        let synth = find_or_synthesize_receipt_for_history(&dir, &older_entry, "Off");
        assert_eq!(synth.route, "history_metadata_only");
        assert_eq!(synth.app_name, "Notepad");
        assert_eq!(synth.char_bucket, "1-40");

        let raw_file = std::fs::read_to_string(dir.join(FLIGHT_RECORDER_FILE)).unwrap();
        assert!(!raw_file.contains("CANARY_SECRET_SPOKEN_WORDS_DO_NOT_LEAK"));
        assert!(!raw_file.contains("CANARY_OLDER_PRIVATE_TEXT"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fingerprint_groups_identical_false_positive_pastes_across_sessions() {
        let a = DeliveryFlightReceipt {
            unix: 1_700_000_100,
            app_name: "Slack".into(),
            window_class: "Chrome_WidgetWin_1".into(),
            focus_class: "Chrome_RenderWidgetHostHWND".into(),
            route: "clipboard_ctrl_v".into(),
            reported_outcome: "paste confirmed".into(),
            failure_code: "none".into(),
            audio_ms: 900,
            ..Default::default()
        };
        let b = DeliveryFlightReceipt {
            unix: 1_700_999_999,
            app_name: "slack".into(),
            window_class: "Chrome_WidgetWin_1".into(),
            focus_class: "Chrome_RenderWidgetHostHWND".into(),
            route: "clipboard_ctrl_v".into(),
            reported_outcome: "paste confirmed".into(),
            failure_code: "none".into(),
            audio_ms: 4200,
            ..Default::default()
        };
        let c = DeliveryFlightReceipt {
            app_name: "Notepad".into(),
            window_class: "Notepad".into(),
            focus_class: "RichEditD2DPT".into(),
            ..a.clone()
        };
        let fp_a = compute_report_fingerprint(ReportKind::DeliveryIssue, Some(&a), None);
        let fp_b = compute_report_fingerprint(ReportKind::DeliveryIssue, Some(&b), None);
        let fp_c = compute_report_fingerprint(ReportKind::DeliveryIssue, Some(&c), None);
        assert!(fp_a.starts_with("fp-"));
        assert_eq!(fp_a, fp_b);
        assert_ne!(fp_a, fp_c);
        // General Bug/Comment and missing-receipt/unknown-crash reports must not share a constant fingerprint.
        assert!(compute_report_fingerprint(ReportKind::Bug, None, None).is_empty());
        assert!(compute_report_fingerprint(ReportKind::Comment, None, None).is_empty());
        assert!(compute_report_fingerprint(ReportKind::DeliveryIssue, None, None).is_empty());
        assert!(compute_report_fingerprint(ReportKind::Crash, None, None).is_empty());
    }

    #[test]
    fn problem_report_validation_and_loopback_post_handles_tag_only_secrets_and_429() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        use std::sync::Arc;

        // Empty tag + empty note on bug/delivery fails.
        assert!(validate_problem_report_payload(
            ReportKind::DeliveryIssue,
            "",
            "",
            "   ",
            "1.24.0",
            "",
            "fp-1234",
            "diag",
        )
        .is_err());

        // Tag-only submission synthesizes a non-empty comment for worker compatibility.
        let tag_only = validate_problem_report_payload(
            ReportKind::DeliveryIssue,
            "nothing_pasted",
            "Nothing pasted",
            "",
            "1.24.0",
            "",
            "fp-abc12345",
            "Target: Slack",
        )
        .unwrap();
        assert!(tag_only.comment.contains("Nothing pasted"));
        assert_eq!(tag_only.kind, ReportKind::DeliveryIssue);
        assert_eq!(tag_only.issue_tag, "nothing_pasted");
        assert_eq!(tag_only.fingerprint, "fp-abc12345");

        // Secret inside note or diagnostics is rejected.
        assert!(validate_problem_report_payload(
            ReportKind::DeliveryIssue,
            "nothing_pasted",
            "Nothing pasted",
            "My key sk-proj-1234567890abcdef failed",
            "1.24.0",
            "",
            "fp-abc12345",
            "Target: Slack",
        )
        .is_err());

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_srv = Arc::clone(&hits);
        let server = std::thread::spawn(move || {
            let mut captured = Vec::new();
            for (idx, stream) in listener.incoming().take(2).enumerate() {
                let mut stream = stream.unwrap();
                hits_srv.fetch_add(1, Ordering::SeqCst);
                let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(2)));
                let mut raw = Vec::new();
                let mut tmp = [0u8; 2048];
                let mut expected_total: Option<usize> = None;
                loop {
                    match stream.read(&mut tmp) {
                        Ok(0) => break,
                        Ok(n) => {
                            raw.extend_from_slice(&tmp[..n]);
                            if expected_total.is_none() {
                                if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                                    let hdr = String::from_utf8_lossy(&raw[..pos]).to_ascii_lowercase();
                                    let cl = hdr
                                        .lines()
                                        .find_map(|l| l.strip_prefix("content-length:"))
                                        .and_then(|v| v.trim().parse::<usize>().ok())
                                        .unwrap_or(0);
                                    expected_total = Some(pos + 4 + cl);
                                }
                            }
                            if expected_total.is_some_and(|need| raw.len() >= need) {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
                captured.push(String::from_utf8_lossy(&raw).into_owned());
                if idx == 0 {
                    let _ = stream.write_all(
                        b"HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}",
                    );
                } else {
                    let body = b"{\"ok\":false,\"error\":\"Rate limited for reports.\"}";
                    let header = format!(
                        "HTTP/1.1 429 Too Many Requests\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(header.as_bytes());
                    let _ = stream.write_all(body);
                }
                let _ = stream.flush();
                let _ = stream.shutdown(std::net::Shutdown::Write);
            }
            captured
        });

        let url = format!("http://{addr}/v1/feedback");
        let cancel = AtomicBool::new(false);
        assert!(submit_problem_report_to_url(&url, &tag_only, &cancel, false).is_ok());
        let err = submit_problem_report_to_url(&url, &tag_only, &cancel, false).unwrap_err();
        assert!(err.contains("Rate limited for reports."), "got {err}");

        let captured = server.join().unwrap();
        assert_eq!(hits.load(Ordering::SeqCst), 2);
        let first = &captured[0];
        assert!(first.contains("\"kind\":\"delivery_issue\""));
        assert!(first.contains("\"issue_tag\":\"nothing_pasted\""));
        assert!(first.contains("\"fingerprint\":\"fp-abc12345\""));
        assert!(first.contains("\"diagnostics\":\"Target: Slack\""));
    }
}
