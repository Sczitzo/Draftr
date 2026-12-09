use regex::Regex;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

const MAX_DIAG_LOG_ENTRIES: usize = 20;
const MAX_DIAG_LOG_BYTES: usize = 16_384;
const MAX_EVENT_CHARS: usize = 240;
const MAX_BACKTRACE_LINES: usize = 30;
const MAX_BACKTRACE_CHARS: usize = 3_000;
const MAX_ISSUE_URL_BYTES: usize = 1_600;
const MAX_APPROVED_URL_BYTES: usize = 2_000;

pub(crate) const APPROVED_GITHUB_PREFIX: &str = "https://github.com/Sczitzo/draftr/";
const GITHUB_NEW_ISSUE_BASE: &str = "https://github.com/Sczitzo/draftr/issues/new";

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
}

fn diag_log_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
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

fn secret_patterns() -> &'static [(Regex, &'static str)] {
    static PATTERNS: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        vec![
            (
                Regex::new(r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----(?:.*?-----END [A-Z0-9 ]*PRIVATE KEY-----|.*)")
                    .expect("pem regex"),
                "[REDACTED PRIVATE KEY]",
            ),
            (
                Regex::new(r"(?i)\bBearer\s+[A-Za-z0-9._~+/=-]{8,}").expect("bearer regex"),
                "Bearer [REDACTED]",
            ),
            (
                Regex::new(r"\bsk-(?:proj-|ant-|svcacct-|admin-|or-v1-)?[A-Za-z0-9_-]{8,}").expect("sk regex"),
                "[REDACTED]",
            ),
            (
                Regex::new(r"\bsk_[A-Za-z0-9_-]{16,}").expect("elevenlabs sk_ regex"),
                "[REDACTED]",
            ),
            (
                Regex::new(r"\bAIza[A-Za-z0-9_-]{12,}").expect("google key regex"),
                "[REDACTED]",
            ),
            (
                Regex::new(r"\b(?:gh[pousr]|github_pat|glpat)_[A-Za-z0-9_-]{10,}")
                    .expect("vcs token regex"),
                "[REDACTED]",
            ),
            (
                Regex::new(r"\b(?:xox[baprs]-[A-Za-z0-9-]{10,}|(?:AKIA|ASIA)[0-9A-Z]{16})\b")
                    .expect("cloud token regex"),
                "[REDACTED]",
            ),
            (
                Regex::new(r"(?i)\b(?:postgres|postgresql|mysql|mongodb(?:\+srv)?|redis|amqp)://[^/\s:@]+:[^/\s@]+@")
                    .expect("db uri regex"),
                "[REDACTED_DB_URI]@",
            ),
            (
                Regex::new(r#"(?i)([?&](?:api[_-]?key|key|token|access_token)=)[^&\s"']+"#)
                    .expect("query secret regex"),
                "$1[REDACTED]",
            ),
            (
                Regex::new(r"(?i)\b(?:xi-api-key|x-api-key|x-goog-api-key)\s*[:=]\s*[^\s,;]+")
                    .expect("api header regex"),
                "[REDACTED]",
            ),
            (
                Regex::new(r#"(?i)\b([A-Z]:[/\\]Users[/\\])[^/\\\s"'<>|]+"#)
                    .expect("mixed slash home regex"),
                "$1<user>",
            ),
            (
                Regex::new(r#"(^|[\s"'=(])(?:\\\\|//)[^/\\\s"'<>|]+[/\\][^/\\\s"'<>|]+"#)
                    .expect("unc share regex"),
                r"$1\\<host>\<share>",
            ),
        ]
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
    #[cfg(not(windows))]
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
    #[cfg(not(windows))]
    {
        Err("Browser launching is only supported on Windows.".to_owned())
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
}
