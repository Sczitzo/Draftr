//! Opt-in `draftr://` Windows protocol registration (`HKCU`, zero UAC),
//! strict allowlist URI parser, and single-instance `WM_COPYDATA` IPC dispatch.


use std::path::Path;

/// Maximum UTF-8 byte length accepted for any `draftr://` deep-link URI.
pub const MAX_DEEPLINK_BYTES: usize = 512;

/// Fixed `COPYDATASTRUCT.dwData` tag (`"DRFT"`) authenticating deep-link `WM_COPYDATA` messages.
pub const COPYDATA_DEEPLINK_MAGIC: usize = 0x4452_4654;

/// Validated deep-link destination parsed strictly from the allowlist.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeepLinkTarget {
    Page(String),
    Settings(String),
    Meeting(String),
    Note(String),
    TourStart,
    TourMicQuiz,
    TourSpotlight(String),
    DictateStart,
    DictateStop,
}

const ALLOWED_PAGES: &[&str] = &[
    "dictate",
    "home",
    "lab",
    "meetings",
    "scratchpad",
    "tasks",
    "insights",
    "profile",
    "history",
    "transforms",
    "dictionary",
    "dict",
    "snippets",
    "style",
    "settings",
    "help",
];

fn normalize_settings_section(section: &str) -> Option<&'static str> {
    match section {
        "general" => Some("general"),
        "voice-ai" | "voice_ai" => Some("voice-ai"),
        "snippets" => Some("snippets"),
        "appearance" => Some("appearance"),
        "prompt-lab" | "prompt_lab" => Some("prompt-lab"),
        "system" => Some("system"),
        "integrations" => Some("integrations"),
        _ => None,
    }
}

fn is_safe_id(segment: &str) -> bool {
    !segment.is_empty()
        && segment.len() <= 64
        && segment
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn is_safe_spotlight_target(segment: &str) -> bool {
    !segment.is_empty()
        && segment.len() <= 80
        && !segment.starts_with('.')
        && !segment.ends_with('.')
        && !segment.contains("..")
        && segment
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

/// Strictly parses a `draftr://` URI against the fixed destination allowlist.
///
/// Allowed forms:
/// - `draftr://page/<name>`
/// - `draftr://settings/<section>`
/// - `draftr://meeting/<id>`
/// - `draftr://note/<id>`
/// - `draftr://tour/start`
/// - `draftr://tour/mic-quiz`
/// - `draftr://tour/spotlight/<target_id>`
/// - `draftr://dictate/start`
/// - `draftr://dictate/stop`
///
/// Rejects control characters, whitespace, percent-encoding, backslashes, query/fragment
/// suffixes, path traversal (`..`), URIs exceeding 512 bytes, or unknown schemes/hosts.
pub fn parse_deeplink(raw: &str) -> Result<DeepLinkTarget, String> {
    if raw.is_empty() {
        return Err("Deep link URI is empty.".into());
    }
    if raw.len() > MAX_DEEPLINK_BYTES {
        return Err(format!(
            "Deep link URI exceeds {MAX_DEEPLINK_BYTES} bytes."
        ));
    }
    if raw.bytes().any(|b| {
        !(0x21..0x7F).contains(&b)
            || matches!(b, b'\\' | b'?' | b'#' | b'%' | b'"' | b'\'' | b'<' | b'>')
    }) {
        return Err("Deep link URI contains disallowed characters.".into());
    }

    let Some(scheme_prefix) = raw.get(..9) else {
        return Err("Deep link URI must use the draftr:// scheme.".into());
    };
    if !scheme_prefix.eq_ignore_ascii_case("draftr://") {
        return Err("Deep link URI must use the draftr:// scheme.".into());
    }
    let body = &raw[9..];
    if body.is_empty() {
        return Err("Deep link URI is missing a target.".into());
    }
    // Windows shell protocol dispatch may append a single trailing slash.
    let body = match body.strip_suffix('/') {
        Some(stripped) if !stripped.ends_with('/') => stripped,
        Some(_) => return Err("Deep link URI contains empty path segments.".into()),
        None => body,
    };

    let segments: Vec<&str> = body.split('/').collect();
    if segments.iter().any(|s| s.is_empty() || *s == "." || *s == "..") {
        return Err("Deep link URI contains invalid or traversal segments.".into());
    }

    let host = segments[0].to_ascii_lowercase();
    let tail = &segments[1..];
    match (host.as_str(), tail) {
        ("page", [name]) => {
            let lower = name.to_ascii_lowercase();
            if ALLOWED_PAGES.contains(&lower.as_str()) {
                Ok(DeepLinkTarget::Page(lower))
            } else {
                Err(format!("Unknown Draftr page '{name}'."))
            }
        }
        ("settings", [section]) => {
            let lower = section.to_ascii_lowercase();
            normalize_settings_section(&lower)
                .map(|canon| DeepLinkTarget::Settings(canon.to_owned()))
                .ok_or_else(|| format!("Unknown Draftr settings section '{section}'."))
        }
        ("meeting", [id]) => {
            if is_safe_id(id) {
                Ok(DeepLinkTarget::Meeting((*id).to_owned()))
            } else {
                Err("Invalid meeting ID in deep link.".into())
            }
        }
        ("note", [id]) => {
            if is_safe_id(id) {
                Ok(DeepLinkTarget::Note((*id).to_owned()))
            } else {
                Err("Invalid note ID in deep link.".into())
            }
        }
        ("tour", [action]) => match action.to_ascii_lowercase().as_str() {
            "start" => Ok(DeepLinkTarget::TourStart),
            "mic-quiz" => Ok(DeepLinkTarget::TourMicQuiz),
            _ => Err(format!("Unknown Draftr tour action '{action}'.")),
        },
        ("tour", [action, target_id]) if action.eq_ignore_ascii_case("spotlight") => {
            if is_safe_spotlight_target(target_id) {
                Ok(DeepLinkTarget::TourSpotlight((*target_id).to_owned()))
            } else {
                Err("Invalid tour spotlight target ID.".into())
            }
        }
        ("dictate", [action]) => match action.to_ascii_lowercase().as_str() {
            "start" => Ok(DeepLinkTarget::DictateStart),
            "stop" => Ok(DeepLinkTarget::DictateStop),
            _ => Err(format!("Unknown dictate action '{action}'.")),
        },
        _ => Err("Unsupported Draftr deep link destination.".into()),
    }
}

/// Validates and encodes a `draftr://` URI into a `(dwData, bytes)` payload for `WM_COPYDATA`.
pub fn encode_copydata_deeplink(uri: &str) -> Result<(usize, Vec<u8>), String> {
    let _ = parse_deeplink(uri)?;
    Ok((COPYDATA_DEEPLINK_MAGIC, uri.as_bytes().to_vec()))
}

/// Validates and decodes an incoming `WM_COPYDATA` deep-link payload.
pub fn decode_copydata_deeplink(dw_data: usize, bytes: &[u8]) -> Result<DeepLinkTarget, String> {
    if dw_data != COPYDATA_DEEPLINK_MAGIC {
        return Err("Unrecognized WM_COPYDATA tag.".into());
    }
    if bytes.is_empty() || bytes.len() > MAX_DEEPLINK_BYTES {
        return Err(format!(
            "WM_COPYDATA deep-link payload must be 1..={MAX_DEEPLINK_BYTES} bytes."
        ));
    }
    let uri = std::str::from_utf8(bytes)
        .map_err(|_| "WM_COPYDATA deep-link payload is not valid UTF-8.".to_owned())?;
    parse_deeplink(uri)
}

/// Formats the `shell\open\command` registry value for `HKCU\Software\Classes\draftr`.
pub(crate) fn format_protocol_command(exe_path: &Path) -> Result<String, String> {
    let raw = exe_path
        .to_str()
        .ok_or_else(|| "Executable path must be valid UTF-8.".to_owned())?
        .trim();
    if raw.is_empty() {
        return Err("Executable path cannot be empty.".into());
    }
    if raw.chars().any(|c| c.is_control() || c == '"') {
        return Err("Executable path contains disallowed characters.".into());
    }
    Ok(format!("\"{raw}\" --deeplink \"%1\""))
}

/// Registers the `draftr://` URL protocol strictly under `HKEY_CURRENT_USER\Software\Classes\draftr`
/// (zero UAC elevation required).
pub fn register_protocol(exe_path: &Path) -> Result<(), String> {
    let command = format_protocol_command(exe_path)?;
    #[cfg(windows)]
    {
        let icon = format!(
            "\"{}\",0",
            exe_path
                .to_str()
                .ok_or_else(|| "Executable path must be valid UTF-8.".to_owned())?
                .trim()
        );
        win::register_protocol_hkcu(&command, &icon)
    }
    #[cfg(not(windows))]
    {
        let _ = command;
        Err("Protocol registration is only supported on Windows.".into())
    }
}

/// Removes `HKEY_CURRENT_USER\Software\Classes\draftr` cleanly (idempotent if already absent).
pub fn unregister_protocol() -> Result<(), String> {
    #[cfg(windows)]
    {
        win::unregister_protocol_hkcu()
    }
    #[cfg(not(windows))]
    {
        Ok(())
    }
}

/// Returns `true` when `HKEY_CURRENT_USER\Software\Classes\draftr` is registered with a
/// `--deeplink` command handler.
pub fn is_protocol_registered() -> bool {
    #[cfg(windows)]
    {
        win::is_protocol_registered_hkcu()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Validates `uri` and forwards it to an already-running Draftr instance via Win32 `WM_COPYDATA`.
pub fn send_deeplink_to_running_instance(uri: &str) -> Result<(), String> {
    let (dw_data, bytes) = encode_copydata_deeplink(uri)?;
    #[cfg(windows)]
    {
        win::send_copydata_to_running_instance(dw_data, &bytes)
    }
    #[cfg(not(windows))]
    {
        let _ = (dw_data, bytes);
        Err("Deep link forwarding is only supported on Windows.".into())
    }
}

/// Win32 `COPYDATASTRUCT` ABI layout for `WM_COPYDATA` (zero extra `windows-sys` features).
#[cfg(windows)]
#[repr(C)]
struct CopyDataStruct {
    dw_data: usize,
    cb_data: u32,
    lp_data: *mut std::ffi::c_void,
}

/// Safely decodes a Win32 `WM_COPYDATA` `LPARAM` pointer when `dwData == COPYDATA_DEEPLINK_MAGIC`.
///
/// Returns `None` if the message does not carry [`COPYDATA_DEEPLINK_MAGIC`] (so unrelated
/// `WM_COPYDATA` messages pass through untouched).
///
/// # Safety
/// `lparam` must be the `LPARAM` received directly from a live Windows `WM_COPYDATA` message.
#[cfg(windows)]
pub unsafe fn decode_copydata_lparam(lparam: isize) -> Option<Result<DeepLinkTarget, String>> {
    if lparam == 0 {
        return None;
    }
    let cds = unsafe { &*(lparam as *const CopyDataStruct) };
    if cds.dw_data != COPYDATA_DEEPLINK_MAGIC {
        return None;
    }
    let len = cds.cb_data as usize;
    if len == 0 || len > MAX_DEEPLINK_BYTES || cds.lp_data.is_null() {
        return Some(Err(format!(
            "WM_COPYDATA deep-link payload must be 1..={MAX_DEEPLINK_BYTES} bytes."
        )));
    }
    let bytes = unsafe { std::slice::from_raw_parts(cds.lp_data.cast::<u8>(), len) };
    Some(decode_copydata_deeplink(cds.dw_data, bytes))
}

#[cfg(windows)]
mod win {
    use super::CopyDataStruct;
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, HWND, LPARAM,
    };
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegOpenKeyExW, RegQueryValueExW,
        RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE,
        REG_SZ,
    };
    use windows_sys::Win32::System::Threading::{
        OpenEventW, OpenProcess, QueryFullProcessImageNameW, SetEvent, EVENT_MODIFY_STATE,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
        SendMessageTimeoutW, SMTO_ABORTIFHUNG, SMTO_BLOCK, WM_COPYDATA,
    };

    const BASE_SUBKEY: &str = "Software\\Classes\\draftr";
    const ICON_SUBKEY: &str = "Software\\Classes\\draftr\\DefaultIcon";
    const CMD_SUBKEY: &str = "Software\\Classes\\draftr\\shell\\open\\command";

    struct RegKeyGuard(HKEY);
    impl Drop for RegKeyGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { RegCloseKey(self.0) };
            }
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn create_hkcu_key(subkey: &str) -> Result<RegKeyGuard, String> {
        let subkey_w = wide(subkey);
        let mut hkey: HKEY = null_mut();
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                subkey_w.as_ptr(),
                0,
                null(),
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                null(),
                &mut hkey,
                null_mut(),
            )
        };
        if status != ERROR_SUCCESS || hkey.is_null() {
            return Err(format!(
                "Could not create HKCU\\{subkey} (Win32 error {status})."
            ));
        }
        Ok(RegKeyGuard(hkey))
    }

    fn set_sz_value(hkey: HKEY, name: Option<&str>, value: &str) -> Result<(), String> {
        let name_w = name.map(wide);
        let name_ptr = name_w.as_ref().map_or(null(), |v| v.as_ptr());
        let val_w = wide(value);
        let byte_len = (val_w.len() * std::mem::size_of::<u16>()) as u32;
        let status = unsafe {
            RegSetValueExW(
                hkey,
                name_ptr,
                0,
                REG_SZ,
                val_w.as_ptr().cast::<u8>(),
                byte_len,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(format!("Could not write registry value (Win32 error {status})."));
        }
        Ok(())
    }

    fn query_sz_value(hkey: HKEY, name: Option<&str>) -> Option<String> {
        let name_w = name.map(wide);
        let name_ptr = name_w.as_ref().map_or(null(), |v| v.as_ptr());
        let mut reg_type = 0u32;
        let mut byte_len = 0u32;
        let status = unsafe {
            RegQueryValueExW(hkey, name_ptr, null_mut(), &mut reg_type, null_mut(), &mut byte_len)
        };
        if status != ERROR_SUCCESS || reg_type != REG_SZ || byte_len == 0 || byte_len > 65_536 {
            return None;
        }
        let mut buf = vec![0u16; (byte_len as usize).div_ceil(2)];
        let status = unsafe {
            RegQueryValueExW(
                hkey,
                name_ptr,
                null_mut(),
                &mut reg_type,
                buf.as_mut_ptr().cast::<u8>(),
                &mut byte_len,
            )
        };
        if status != ERROR_SUCCESS {
            return None;
        }
        let units = (byte_len as usize) / 2;
        let slice = &buf[..units.min(buf.len())];
        let trimmed = slice
            .iter()
            .position(|&c| c == 0)
            .map_or(slice, |nul| &slice[..nul]);
        Some(String::from_utf16_lossy(trimmed))
    }

    pub(super) fn register_protocol_hkcu(command: &str, icon: &str) -> Result<(), String> {
        let root = create_hkcu_key(BASE_SUBKEY)?;
        set_sz_value(root.0, None, "URL:Draftr Protocol")?;
        set_sz_value(root.0, Some("URL Protocol"), "")?;

        let icon_key = create_hkcu_key(ICON_SUBKEY)?;
        set_sz_value(icon_key.0, None, icon)?;

        let cmd_key = create_hkcu_key(CMD_SUBKEY)?;
        set_sz_value(cmd_key.0, None, command)?;
        Ok(())
    }

    pub(super) fn unregister_protocol_hkcu() -> Result<(), String> {
        let subkey_w = wide(BASE_SUBKEY);
        let status = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, subkey_w.as_ptr()) };
        if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            Err(format!(
                "Could not remove HKCU\\{BASE_SUBKEY} (Win32 error {status})."
            ))
        }
    }

    pub(super) fn is_protocol_registered_hkcu() -> bool {
        let base_w = wide(BASE_SUBKEY);
        let mut base_key: HKEY = null_mut();
        if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, base_w.as_ptr(), 0, KEY_READ, &mut base_key) }
            != ERROR_SUCCESS
        {
            return false;
        }
        let _base_guard = RegKeyGuard(base_key);
        if query_sz_value(base_key, Some("URL Protocol")).is_none() {
            return false;
        }

        let cmd_w = wide(CMD_SUBKEY);
        let mut cmd_key: HKEY = null_mut();
        if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, cmd_w.as_ptr(), 0, KEY_READ, &mut cmd_key) }
            != ERROR_SUCCESS
        {
            return false;
        }
        let _cmd_guard = RegKeyGuard(cmd_key);
        query_sz_value(cmd_key, None)
            .is_some_and(|cmd| !cmd.trim().is_empty() && cmd.contains("--deeplink"))
    }

    fn process_exe_stem(pid: u32) -> Option<String> {
        unsafe {
            let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if proc.is_null() {
                return None;
            }
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(proc, 0, buf.as_mut_ptr(), &mut len);
            CloseHandle(proc);
            if ok == 0 || len == 0 {
                return None;
            }
            let full = String::from_utf16_lossy(&buf[..len as usize]);
            std::path::Path::new(&full)
                .file_stem()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase())
        }
    }

    fn find_running_draftr_window() -> Option<HWND> {
        struct Search {
            own_pid: u32,
            own_stem: Option<String>,
            found: HWND,
        }

        unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> i32 {
            let state = unsafe { &mut *(lparam as *mut Search) };
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
            if pid == 0 || pid == state.own_pid {
                return 1;
            }
            let len = unsafe { GetWindowTextLengthW(hwnd) };
            if !(6..=64).contains(&len) {
                return 1;
            }
            let mut buf = [0u16; 64];
            let copied = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
            if copied <= 0 {
                return 1;
            }
            let title = String::from_utf16_lossy(&buf[..(copied as usize).min(buf.len())]);
            if title != "Draftr" {
                return 1;
            }
            let matches_exe = process_exe_stem(pid).is_some_and(|stem| {
                stem == "draftr" || state.own_stem.as_deref() == Some(stem.as_str())
            });
            if matches_exe {
                state.found = hwnd;
                return 0;
            }
            1
        }

        let own_stem = std::env::current_exe()
            .ok()
            .and_then(|p| p.file_stem().and_then(|s| s.to_str()).map(|s| s.to_ascii_lowercase()));
        let mut search = Search {
            own_pid: std::process::id(),
            own_stem,
            found: null_mut(),
        };
        unsafe {
            let _ = EnumWindows(Some(enum_proc), (&mut search as *mut Search) as LPARAM);
        }
        (!search.found.is_null()).then_some(search.found)
    }

    pub(super) fn send_copydata_to_running_instance(
        dw_data: usize,
        bytes: &[u8],
    ) -> Result<(), String> {
        let hwnd = find_running_draftr_window()
            .ok_or_else(|| "No running Draftr window found.".to_owned())?;
        let cds = CopyDataStruct {
            dw_data,
            cb_data: bytes.len() as u32,
            lp_data: bytes.as_ptr() as *mut c_void,
        };
        let mut result = 0usize;
        let sent = unsafe {
            SendMessageTimeoutW(
                hwnd,
                WM_COPYDATA,
                0,
                (&cds as *const CopyDataStruct) as LPARAM,
                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                2_000,
                &mut result,
            )
        };
        if sent == 0 {
            return Err("Running Draftr instance did not respond to deep link.".into());
        }
        // Also signal the show-window event so a tray-parked Draftr window restores cleanly.
        let show_name = wide("Local\\DraftrShowWindow");
        unsafe {
            let ev = OpenEventW(EVENT_MODIFY_STATE, 0, show_name.as_ptr());
            if !ev.is_null() {
                SetEvent(ev);
                CloseHandle(ev);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_deeplink_accepts_every_allowlisted_route() {
        assert_eq!(
            parse_deeplink("draftr://page/insights"),
            Ok(DeepLinkTarget::Page("insights".into()))
        );
        assert_eq!(
            parse_deeplink("DRAFTR://page/Dictate/"),
            Ok(DeepLinkTarget::Page("dictate".into()))
        );
        assert_eq!(
            parse_deeplink("draftr://page/scratchpad"),
            Ok(DeepLinkTarget::Page("scratchpad".into()))
        );
        assert_eq!(
            parse_deeplink("draftr://page/snippets"),
            Ok(DeepLinkTarget::Page("snippets".into()))
        );
        assert_eq!(
            parse_deeplink("draftr://page/dict"),
            Ok(DeepLinkTarget::Page("dict".into()))
        );
        assert_eq!(
            parse_deeplink("draftr://settings/snippets"),
            Ok(DeepLinkTarget::Settings("snippets".into()))
        );
        assert_eq!(
            parse_deeplink("draftr://settings/voice-ai"),
            Ok(DeepLinkTarget::Settings("voice-ai".into()))
        );
        assert_eq!(
            parse_deeplink("draftr://settings/prompt_lab"),
            Ok(DeepLinkTarget::Settings("prompt-lab".into()))
        );
        assert_eq!(
            parse_deeplink("draftr://settings/integrations"),
            Ok(DeepLinkTarget::Settings("integrations".into()))
        );
        assert_eq!(
            parse_deeplink("draftr://meeting/mtg_2026-12-01"),
            Ok(DeepLinkTarget::Meeting("mtg_2026-12-01".into()))
        );
        assert_eq!(
            parse_deeplink("draftr://note/42"),
            Ok(DeepLinkTarget::Note("42".into()))
        );
        assert_eq!(
            parse_deeplink("draftr://tour/start"),
            Ok(DeepLinkTarget::TourStart)
        );
        assert_eq!(
            parse_deeplink("draftr://tour/mic-quiz"),
            Ok(DeepLinkTarget::TourMicQuiz)
        );
        assert_eq!(
            parse_deeplink("draftr://tour/spotlight/dictate.puck"),
            Ok(DeepLinkTarget::TourSpotlight("dictate.puck".into()))
        );
        assert_eq!(
            parse_deeplink("draftr://dictate/start"),
            Ok(DeepLinkTarget::DictateStart)
        );
        assert_eq!(
            parse_deeplink("draftr://dictate/stop"),
            Ok(DeepLinkTarget::DictateStop)
        );
    }

    #[test]
    fn parse_deeplink_rejects_malicious_oversized_and_unknown_inputs() {
        let oversized = format!("draftr://page/{}", "a".repeat(MAX_DEEPLINK_BYTES));
        assert!(parse_deeplink(&oversized).is_err());

        for bad in [
            "",
            "http://page/insights",
            "file:///C:/Windows/system32/cmd.exe",
            "javascript:alert(1)",
            "draftr://",
            "draftr://exec/calc",
            "draftr://page/unknown_page",
            "draftr://page/insights/extra",
            "draftr://page//insights",
            "draftr://page/insights//",
            "draftr://page/..",
            "draftr://meeting/../etc/passwd",
            "draftr://meeting/id.with.dots",
            "draftr://note/foo%2fbar",
            "draftr://note/foo\\bar",
            "draftr://page/insights?cmd=1",
            "draftr://page/insights#frag",
            "draftr://page/insights\n",
            "draftr://page/insights\0",
            "draftr://page/insights ",
            "draftr://settings/unknown",
            "draftr://tour/spotlight/../secret",
            "draftr://tour/spotlight/.hidden",
            "draftr://tour/spotlight/trailing.",
            "draftr://dictate/toggle",
        ] {
            assert!(
                parse_deeplink(bad).is_err(),
                "expected deep link to be rejected: {bad:?}"
            );
        }
    }

    #[test]
    fn copydata_codec_enforces_magic_tag_size_cap_and_utf8_allowlist() {
        let (dw, bytes) = encode_copydata_deeplink("draftr://tour/spotlight/dictate.puck").unwrap();
        assert_eq!(dw, COPYDATA_DEEPLINK_MAGIC);
        assert_eq!(
            decode_copydata_deeplink(dw, &bytes),
            Ok(DeepLinkTarget::TourSpotlight("dictate.puck".into()))
        );

        // Wrong magic tag rejected.
        assert!(decode_copydata_deeplink(0xDEAD_BEEF, &bytes).is_err());
        // Empty payload rejected.
        assert!(decode_copydata_deeplink(COPYDATA_DEEPLINK_MAGIC, b"").is_err());
        // Invalid UTF-8 rejected.
        assert!(decode_copydata_deeplink(COPYDATA_DEEPLINK_MAGIC, &[0xFF, 0xFE]).is_err());
        // Oversized payload rejected.
        let huge = vec![b'a'; MAX_DEEPLINK_BYTES + 1];
        assert!(decode_copydata_deeplink(COPYDATA_DEEPLINK_MAGIC, &huge).is_err());
        // Disallowed URI inside valid magic rejected.
        assert!(decode_copydata_deeplink(COPYDATA_DEEPLINK_MAGIC, b"draftr://exec/cmd").is_err());
    }

    #[test]
    fn format_protocol_command_quotes_exe_path_and_rejects_injection() {
        let cmd = format_protocol_command(Path::new(r"C:\Program Files\Draftr\Draftr.exe"))
            .expect("valid exe path");
        assert_eq!(cmd, "\"C:\\Program Files\\Draftr\\Draftr.exe\" --deeplink \"%1\"");

        assert!(format_protocol_command(Path::new("")).is_err());
        assert!(format_protocol_command(Path::new("C:\\Bad\"Path\\draftr.exe")).is_err());
        assert!(format_protocol_command(Path::new("C:\\Bad\nPath\\draftr.exe")).is_err());
    }

    #[test]
    fn parse_deeplink_allows_profile_page() {
        assert_eq!(
            parse_deeplink("draftr://page/profile"),
            Ok(DeepLinkTarget::Page("profile".into()))
        );
    }
}
