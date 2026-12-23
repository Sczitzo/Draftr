//! Windows-only pieces: the global hold-to-talk key, typing/pasting into the
//! app the person was using, and a single-instance guard.

use crate::storage::Hotkey;

pub(crate) fn locks_recording(held: f32) -> bool {
    held < crate::engine::LOCK_TAP_S
}

pub(crate) fn starts_recording(held: f32) -> bool {
    held >= crate::engine::ANNOUNCE_S
}

pub(crate) fn exceeds_recording_limit(elapsed: f32) -> bool {
    elapsed > crate::engine::MAX_REC_S
}

pub(crate) fn clipboard_sequence() -> Option<u32> {
    #[cfg(windows)]
    { clipboard_win::seq_num().map(std::num::NonZeroU32::get) }
    #[cfg(target_os = "macos")]
    { crate::macos::paste::clipboard_sequence() }
    #[cfg(not(any(windows, target_os = "macos")))]
    { None }
}

#[cfg(all(windows, test))]
pub(crate) fn copy_if_clipboard_unchanged(text: &str, start: Option<u32>) -> bool {
    clipboard_paste::write_clipboard_if_unchanged(text, None, start).is_some()
}

#[cfg(windows)]
pub(crate) fn copy_for_manual_paste(
    text: &str,
    start: Option<u32>,
    restore_clipboard: bool,
) -> bool {
    copy_for_manual_paste_with_html(text, None, start, restore_clipboard)
}

#[cfg(windows)]
pub(crate) fn copy_for_manual_paste_with_html(
    text: &str,
    html: Option<&str>,
    start: Option<u32>,
    restore_clipboard: bool,
) -> bool {
    if restore_clipboard {
        clipboard_paste::stage_manual_paste_with_html(text, html, start, true)
    } else {
        clipboard_paste::write_clipboard_if_unchanged(text, html, start).is_some()
    }
}

#[cfg(all(target_os = "macos", test))]
pub(crate) fn copy_if_clipboard_unchanged(text: &str, start: Option<u32>) -> bool {
    crate::macos::paste::copy_if_clipboard_unchanged(text, start)
}

#[cfg(target_os = "macos")]
pub(crate) fn copy_for_manual_paste(
    text: &str,
    start: Option<u32>,
    restore_clipboard: bool,
) -> bool {
    crate::macos::paste::copy_for_manual_paste(text, start, restore_clipboard)
}

#[cfg(target_os = "macos")]
pub(crate) fn copy_for_manual_paste_with_html(
    text: &str,
    html: Option<&str>,
    start: Option<u32>,
    restore_clipboard: bool,
) -> bool {
    crate::macos::paste::copy_for_manual_paste_with_html(text, html, start, restore_clipboard)
}

#[cfg(all(not(any(windows, target_os = "macos")), test))]
pub(crate) fn copy_if_clipboard_unchanged(_text: &str, _start: Option<u32>) -> bool {
    false
}

#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) fn copy_for_manual_paste(
    text: &str,
    start: Option<u32>,
    restore_clipboard: bool,
) -> bool {
    copy_for_manual_paste_with_html(text, None, start, restore_clipboard)
}

#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) fn copy_for_manual_paste_with_html(
    _text: &str,
    _html: Option<&str>,
    _start: Option<u32>,
    _restore_clipboard: bool,
) -> bool {
    false
}

/// Virtual-key codes for supported ergonomic mouse-button dictation triggers.
pub const VK_MBUTTON: i32 = 0x04;
pub const VK_XBUTTON1: i32 = 0x05;
pub const VK_XBUTTON2: i32 = 0x06;

/// Metadata for supported mouse-button hotkeys: `(setting_id, human_label, virtual_key)`.
#[allow(dead_code)]
pub const MOUSE_BUTTON_BINDINGS: &[(&str, &str, i32)] = &[
    ("mouse_back", "Mouse Back", VK_XBUTTON1),
    ("mouse_forward", "Mouse Forward", VK_XBUTTON2),
    ("mouse_middle", "Mouse Middle", VK_MBUTTON),
];

/// Maps a mouse-button hotkey ID (`mouse_back`, `mouse_forward`, `mouse_middle`) to its Win32 VK code.
pub fn mouse_button_binding(name: &str) -> Option<i32> {
    MOUSE_BUTTON_BINDINGS
        .iter()
        .find(|&&(id, _, _)| id == name)
        .map(|&(_, _, vk)| vk)
}

/// Formats any supported hotkey identifier (legacy key, mouse button, controller button,
/// or registered chord) into a human-readable UI label.
pub fn hotkey_label(value: &str) -> String {
    if let Some(hk) = crate::settings_bridge::parse_hotkey(value) {
        return hk.label().to_owned();
    }
    if let Some(&(_, label, _)) = MOUSE_BUTTON_BINDINGS.iter().find(|&&(id, _, _)| id == value) {
        return label.to_owned();
    }
    if let Some(rest) = value.strip_prefix("controller_") {
        let pretty = rest
            .split('_')
            .filter(|part| !part.is_empty())
            .map(|part| match part {
                "dpad" => "D-Pad".to_owned(),
                "a" | "b" | "x" | "y" => part.to_ascii_uppercase(),
                other => {
                    let mut chars = other.chars();
                    match chars.next() {
                        Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                        None => String::new(),
                    }
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        if !pretty.is_empty() {
            return format!("Controller {pretty}");
        }
    }
    value
        .split('+')
        .map(|part| match part.to_ascii_lowercase().as_str() {
            "cmd" | "command" => {
                if cfg!(target_os = "macos") {
                    "\u{2318}".into()
                } else {
                    "Cmd".into()
                }
            }
            "ctrl" => "Ctrl".into(),
            "alt" | "opt" | "option" => {
                if cfg!(target_os = "macos") {
                    "Option".into()
                } else {
                    "Alt".into()
                }
            }
            "shift" => "Shift".into(),
            "arrow_right" => "Right Arrow".into(),
            "arrow_left" => "Left Arrow".into(),
            "arrow_up" => "Up Arrow".into(),
            "arrow_down" => "Down Arrow".into(),
            "page_up" => "Page Up".into(),
            "page_down" => "Page Down".into(),
            "space" => "Space".into(),
            "enter" => "Enter".into(),
            "backspace" => "Backspace".into(),
            "insert" => "Insert".into(),
            "delete" => "Delete".into(),
            "home" => "Home".into(),
            "end" => "End".into(),
            other => other.to_uppercase(),
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

pub(crate) fn is_autolearn_denylisted_app_name(exe_name: &str) -> bool {
    let base = exe_name
        .trim()
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .trim();
    if base.is_empty() {
        return false;
    }
    let lower = base.to_ascii_lowercase();
    let stem = lower
        .strip_suffix(".exe")
        .or_else(|| lower.strip_suffix(".app"))
        .unwrap_or(&lower);
    matches!(
        stem,
        "1password"
            | "bitwarden"
            | "keepass"
            | "keepassxc"
            | "dashlane"
            | "enpass"
            | "lastpass"
            | "nordpass"
            | "roboform"
            | "keeperpasswordmanager"
            | "keeper"
            | "protonpass"
            | "credentialuibroker"
            | "mstsc"
            | "keychain access"
            | "passwords"
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Binding {
    Legacy(Hotkey),
    Registered { modifiers: u32, key: u32 },
    Controller(u16),
    MouseButton(i32),
}

pub(crate) fn binding(value: &str) -> Option<Binding> {
    if let Some(key) = crate::settings_bridge::parse_hotkey(value) {
        return Some(Binding::Legacy(key));
    }
    if let Some(button) = crate::controller::binding(value) {
        return Some(Binding::Controller(button));
    }
    if let Some(vk) = mouse_button_binding(value) {
        return Some(Binding::MouseButton(vk));
    }
    if value.len() > 32 || matches!(value, "alt+f4" | "ctrl+alt+delete") {
        return None;
    }
    let (prefix, trigger) = value.rsplit_once('+').unwrap_or(("", value));
    let modifiers = if cfg!(target_os = "macos") {
        if prefix.is_empty() && value == trigger {
            0
        } else {
            let mut bits = 0_u32;
            let mut last_rank: Option<u8> = None;
            for part in prefix.split('+') {
                let (rank, bit) = match part {
                    "cmd" | "command" => (0, 8),
                    "ctrl" => (1, 2),
                    "alt" | "opt" | "option" => (2, 1),
                    "shift" => (3, 4),
                    _ => return None,
                };
                if last_rank.is_some_and(|prev| rank <= prev) {
                    return None;
                }
                last_rank = Some(rank);
                bits |= bit;
            }
            bits
        }
    } else {
        match prefix {
            "" if value == trigger => 0,
            "alt" => 1,
            "ctrl" => 2,
            "ctrl+alt" => 3,
            "shift" => 4,
            "alt+shift" => 5,
            "ctrl+shift" => 6,
            "ctrl+alt+shift" => 7,
            _ => return None,
        }
    };
    let function = trigger.strip_prefix('f')
        .and_then(|number| number.parse::<u32>().ok())
        .filter(|number| (1..=24).contains(number) && *number != 12
            && trigger == format!("f{number}"));
    let key = if let Some(function) = function {
        0x6F + function
    } else if modifiers == 0 {
        return None;
    } else {
        match trigger {
            "space" => 0x20, "enter" => 0x0D, "backspace" => 0x08,
            "arrow_left" => 0x25, "arrow_up" => 0x26, "arrow_right" => 0x27, "arrow_down" => 0x28,
            "page_up" => 0x21, "page_down" => 0x22, "end" => 0x23, "home" => 0x24,
            "insert" => 0x2D, "delete" => 0x2E,
            _ => match trigger.as_bytes() {
                [byte] if byte.is_ascii_lowercase() || byte.is_ascii_digit() => u32::from(byte.to_ascii_uppercase()),
                _ => return None,
            },
        }
    };
    Some(Binding::Registered { modifiers, key })
}

#[cfg(windows)]
pub(crate) fn registered_keyboard_shortcut(value: &str) -> Option<(u32, u32)> {
    match binding(value)? {
        Binding::Registered { modifiers, key } => Some((key, modifiers)),
        _ => None,
    }
}

/// Plain-English explanation for system-reserved keys that cannot be bound as dictation hotkeys.
pub fn reserved_hotkey_reason(choice: &str) -> Option<&'static str> {
    let norm = choice.trim().to_ascii_lowercase();
    let key = norm.rsplit_once('+').map_or(norm.as_str(), |(_, k)| k);
    match key {
        "caps_lock" | "capslock" | "caps" => {
            Some("Caps Lock toggles your keyboard — choose another key.")
        }
        "num_lock" | "numlock" => Some("Num Lock toggles your keypad — choose another key."),
        "print_screen" | "printscreen" | "prtsc" | "snapshot" => {
            Some("Print Screen opens Snipping Tool — choose another key.")
        }
        "win" | "lwin" | "rwin" | "super" | "meta" => {
            Some("The Windows key opens the Start menu — choose another key.")
        }
        "menu" | "apps" | "context_menu" => {
            Some("The Menu key opens context menus — choose another key.")
        }
        _ => None,
    }
}

type Assessment = (&'static str, &'static str);

fn usage_check(value: &str, parsed: Binding) -> Assessment {
    if matches!(parsed, Binding::Controller(_)) {
        return ("warning", "Other apps still receive this button. Use a button they do not need.");
    }
    if matches!(parsed, Binding::MouseButton(_)) {
        return ("warning", "Other apps may still see this mouse button. Use a button they do not need.");
    }
    let Binding::Registered { modifiers, key } = parsed else { return ("clear", "") };
    if value == "ctrl+c" {
        return (
            "warning",
            "Overrides Copy (Ctrl+C) system-wide and pauses Draftr Command Mode while bound.",
        );
    }
    if matches!(value, "ctrl+1" | "ctrl+2" | "ctrl+3" | "ctrl+4" | "ctrl+k" | "ctrl+s" | "ctrl+enter") {
        return ("warning", "Draftr already uses this shortcut. Using it for dictation takes priority.");
    }
    if modifiers & 3 == 3 && ((0x30..=0x5A).contains(&key) || key == 0x20) {
        return ("warning", "This shortcut can override characters typed with AltGr on some keyboards.");
    }
    if matches!(modifiers, 0 | 1 | 4)
        || modifiers == 2
            && (b"ACDFHKNOPRSTVWXYZ".iter().any(|letter| u32::from(*letter) == key)
                || key == 0x74
                || key == 0x20)
    {
        return ("warning", "This shortcut is common in other apps. Using it here can override their shortcut.");
    }
    ("clear", "")
}

#[derive(Debug, PartialEq, Eq)]
pub enum DeliveryError {
    NotSent(String),
    NotSentKeepClipboard(String),
    Uncertain(String),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Delivery {
    Confirmed,
    Sent,
    Copied,
}

/// Scrubbed technical telemetry captured from the most recent Windows paste transaction.
/// Contains zero dictated words, window titles, or clipboard text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct PasteFlightTelemetry {
    pub route: &'static str,
    pub sent_keys: u32,
    pub target_read_clipboard: bool,
    pub null_window_reader: bool,
    pub pre_paste_rendered: bool,
    pub had_html: bool,
    pub restore_clipboard_enabled: bool,
    pub clipboard_restored: bool,
    pub receipt_wait_ms: u32,
    pub failure_code: &'static str,
}

impl Delivery {
    // OpenClipboard(NULL) can be a browser or an unrelated reader.
    // Keep the transport receipt for restoration, but do not claim insertion.
    pub(crate) fn for_status(self, receipt: Option<&PasteFlightTelemetry>) -> Self {
        match self {
            Self::Confirmed if receipt.is_some_and(|r| r.null_window_reader) => Self::Sent,
            other => other,
        }
    }
}

#[cfg(test)]
#[test]
fn anonymous_clipboard_read_is_not_proof_of_insertion() {
    let mut receipt = PasteFlightTelemetry {
        route: "clipboard_ctrl_v", sent_keys: 4, clipboard_restored: true,
        target_read_clipboard: true, null_window_reader: true, ..Default::default()
    };
    assert_eq!(Delivery::Confirmed.for_status(Some(&receipt)), Delivery::Sent);
    assert_eq!(Delivery::Sent.for_status(Some(&receipt)), Delivery::Sent);
    assert_eq!(Delivery::Copied.for_status(Some(&receipt)), Delivery::Copied);
    receipt.null_window_reader = false;
    assert_eq!(Delivery::Confirmed.for_status(Some(&receipt)), Delivery::Confirmed);
    assert_eq!(Delivery::Confirmed.for_status(None), Delivery::Confirmed);
}

impl From<&str> for DeliveryError {
    fn from(message: &str) -> Self {
        Self::NotSent(message.into())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    window: isize,
    pid: u32,
    focus_pid: u32,
    thread: u32,
    focus: isize,
}

impl Target {
    #[cfg(target_os = "macos")]
    pub(crate) fn from_macos(pid: u32, window: isize) -> Self {
        Self { window, pid, focus_pid: pid, thread: 0, focus: 0 }
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn pid_raw(self) -> u32 {
        self.pid
    }

    #[cfg(windows)]
    pub(crate) fn native_editor_identity(self) -> (usize, u32, usize, u32) {
        (self.window as usize, self.pid, self.focus as usize, self.thread)
    }

    #[cfg(test)]
    pub(crate) fn fixture() -> Self {
        let pid = std::process::id().wrapping_add(1);
        Self { window: 11, pid, focus_pid: pid, thread: 12, focus: 42 }
    }

    #[cfg(test)]
    pub(crate) fn our_fixture() -> Self {
        let pid = std::process::id();
        Self { window: 13, pid, focus_pid: pid, thread: 14, focus: 44 }
    }

    pub fn window(self) -> isize {
        self.window
    }

    pub fn same_window_owner(self, other: Self) -> bool {
        self.window != 0
            && self.window == other.window
            && self.pid == other.pid
            && self.thread == other.thread
    }

    pub fn is_ours(self) -> bool {
        self.pid == std::process::id()
    }

    pub fn has_cross_pid_focus(self) -> bool {
        self.focus_pid != 0 && self.focus_pid != self.pid
    }

    /// Reads the target top-level and focused Win32 window class names (e.g. `Chrome_WidgetWin_1`)
    /// strictly for scrubbed delivery diagnostics. Never reads window titles or text contents.
    pub fn target_window_classes(self) -> (String, String) {
        if self.is_ours() {
            return ("draftr".to_owned(), "draftr".to_owned());
        }
        #[cfg(windows)]
        { imp::target_window_classes(self) }
        #[cfg(target_os = "macos")]
        { (self.app_name().unwrap_or_default(), String::new()) }
        #[cfg(not(any(windows, target_os = "macos")))]
        { (String::new(), String::new()) }
    }

    pub fn history_app(self) -> Option<(String, Option<String>)> {
        #[cfg(windows)]
        { imp::history_app(self) }
        #[cfg(target_os = "macos")]
        { crate::macos::paste::history_app(self) }
        #[cfg(not(any(windows, target_os = "macos")))]
        { None }
    }

    pub fn app_name(self) -> Option<String> {
        #[cfg(windows)]
        { imp::app_name(self) }
        #[cfg(target_os = "macos")]
        { crate::macos::paste::app_name(self) }
        #[cfg(not(any(windows, target_os = "macos")))]
        { None }
    }

    /// Transiently reads the target window's title into a fixed stack buffer `[u16; 256]`
    /// strictly for browser web-app tone classification. Never stored on `Target`,
    /// logged, or included in `history_app()`.
    pub fn browser_tone_title(self) -> Option<String> {
        #[cfg(windows)]
        { imp::browser_tone_title(self) }
        #[cfg(target_os = "macos")]
        { crate::macos::paste::browser_tone_title(self) }
        #[cfg(not(any(windows, target_os = "macos")))]
        { None }
    }
}

fn is_ctrl_c_hotkey(hk: Option<&str>) -> bool {
    hk.is_some_and(|hk| hk.trim().eq_ignore_ascii_case("ctrl+c"))
}

fn matches_optional_hotkey_id(hk: Option<&str>, target: Hotkey) -> bool {
    let id = crate::settings_bridge::hotkey_id(target);
    hk.is_some_and(|raw| raw.trim().eq_ignore_ascii_case(id))
}

pub(crate) fn resolve_command_hotkey(
    command_hotkey: Option<Hotkey>,
    primary_hotkey: Hotkey,
    registered_hotkey: Option<&str>,
    clean_hotkey: Option<&str>,
) -> Option<Hotkey> {
    if is_ctrl_c_hotkey(registered_hotkey) || is_ctrl_c_hotkey(clean_hotkey) {
        return None;
    }
    command_hotkey.filter(|&ch| {
        !matches_optional_hotkey_id(registered_hotkey, ch)
            && !matches_optional_hotkey_id(clean_hotkey, ch)
            && (registered_hotkey.is_some() || ch != primary_hotkey)
    })
}

pub(crate) fn resolve_assistant_hotkey(
    assistant_hotkey: Option<Hotkey>,
    command_hotkey: Option<Hotkey>,
    primary_hotkey: Hotkey,
    registered_hotkey: Option<&str>,
    clean_hotkey: Option<&str>,
) -> Option<Hotkey> {
    let resolved_cmd =
        resolve_command_hotkey(command_hotkey, primary_hotkey, registered_hotkey, clean_hotkey);
    assistant_hotkey.filter(|&ah| {
        !matches_optional_hotkey_id(registered_hotkey, ah)
            && !matches_optional_hotkey_id(clean_hotkey, ah)
            && (registered_hotkey.is_some() || ah != primary_hotkey)
            && Some(ah) != resolved_cmd
    })
}

fn should_poll_cmd_other_keys(announced: bool, injecting_copy: bool) -> bool {
    !announced && !injecting_copy
}

#[cfg(any(windows, test))]
fn app_label(path: &std::path::Path) -> Option<String> {
    let name = path.file_stem()?.to_str()?.trim();
    if name.is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) {
        return None;
    }
    let label = match name.to_ascii_lowercase().as_str() {
        "code" => "VS Code", "notepad" => "Notepad", "explorer" => "File Explorer",
        "chrome" => "Google Chrome", "msedge" => "Microsoft Edge", "firefox" => "Firefox",
        _ => name,
    };
    Some(label.to_owned())
}

pub(crate) fn admit_delivery(
    target: Target,
    foreground: Option<Target>,
    modifiers_down: bool,
) -> Result<(), &'static str> {
    if target.is_ours() || Some(target) != foreground {
        return Err("The original destination lost focus. Your text was kept in Draftr.");
    }
    if modifiers_down {
        return Err("A modifier key is still held. Your text was kept in Draftr.");
    }
    Ok(())
}

#[cfg(windows)]
#[path = "clipboard_paste.rs"]
mod clipboard_paste;
#[cfg(windows)]
#[path = "multiline.rs"]
mod multiline;
#[cfg(all(windows, debug_assertions))]
pub use multiline::check_native as check_multiline;

#[cfg(windows)]
mod smart;

#[cfg(windows)]
mod imp {
    use super::smart::{Action, FinishTiming, Gesture, Session};
    use super::{
        admit_delivery, binding, resolve_assistant_hotkey, resolve_command_hotkey,
        should_poll_cmd_other_keys, usage_check, Assessment, Binding, Delivery, DeliveryError,
        Hotkey, Target,
    };
    use crate::engine::{Cmd, Core, Phase};
    use super::{exceeds_recording_limit, locks_recording, starts_recording};
    use crate::storage;
    use std::cell::Cell;
    use std::ptr::{null, null_mut};
    use std::sync::atomic::Ordering;
    use std::sync::mpsc::{self, SyncSender};
    use std::sync::{Arc, OnceLock};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HWND, ERROR_HOTKEY_ALREADY_REGISTERED};
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, RegisterHotKey, UnregisterHotKey, MOD_NOREPEAT, VK_INSERT, VK_V,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, GetClassNameW, GetForegroundWindow, GetGUIThreadInfo,
        GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, GUITHREADINFO, HHOOK,
        IsChild, IsIconic, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MsgWaitForMultipleObjects,
        PeekMessageW, MSG, PM_REMOVE, QS_ALLINPUT, SetWindowsHookExW, TranslateMessage,
        UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_HOTKEY, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN,
        WM_SYSKEYUP,
    };

    const VK_ESCAPE: i32 = 0x1B;

    pub fn vk(h: Hotkey) -> i32 {
        match h {
            Hotkey::RightCtrl => 0xA3,
            Hotkey::RightShift => 0xA1,
            Hotkey::RightAlt => 0xA5,
            Hotkey::Pause => 0x13,
            Hotkey::ScrollLock => 0x91,
            Hotkey::RightCommand | Hotkey::FnKey | Hotkey::LeftCtrl => 0,
        }
    }

    fn down(vk: i32) -> bool {
        unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 }
    }

    const UNAVAILABLE: Assessment = ("blocked", "Windows could not confirm this shortcut. Try again.");
    const INVALID: Assessment = ("blocked", "Choose a supported key combination. Windows reserves some shortcuts.");

    fn conflict_assessment(role: &str) -> Assessment {
        let msg = match role {
            "Dictate & Paste" => {
                "Already assigned to Dictate & Paste. Choose a different shortcut."
            }
            "Dictate, Clean & Paste" => {
                "Already assigned to Dictate, Clean & Paste. Choose a different shortcut."
            }
            "Command Mode" => "Already assigned to Command Mode. Choose a different shortcut.",
            "Screen Assistant" => {
                "Already assigned to Screen Assistant. Choose a different shortcut."
            }
            _ => "Already assigned to another Draftr shortcut. Choose a different shortcut.",
        };
        ("blocked", msg)
    }

    pub(super) enum ControlAction {
        Configure {
            slot: crate::settings_bridge::HotkeySlot,
            choice: String,
            acknowledge_warning: Option<bool>,
        },
        ClearClean,
    }

    pub(super) struct Control {
        pub(super) action: ControlAction,
        pub(super) expires: Instant,
        pub(super) reply: SyncSender<Assessment>,
    }

    static HOTKEY_CONTROL: OnceLock<SyncSender<Control>> = OnceLock::new();

    fn configure(
        core: &Core,
        slot: crate::settings_bridge::HotkeySlot,
        choice: &str,
        acknowledgement: Option<bool>,
    ) -> Assessment {
        use crate::settings_bridge::HotkeySlot;
        let Some(parsed) = binding(choice) else {
            if let Some(reason) = super::reserved_hotkey_reason(choice) {
                return ("blocked", reason);
            }
            return INVALID;
        };
        if matches!(slot, HotkeySlot::CommandMode | HotkeySlot::ScreenAssistant)
            && !matches!(parsed, Binding::Legacy(_))
        {
            return INVALID;
        }
        if !core.capture_paused.load(Ordering::Acquire) || core.phase() != Phase::Idle {
            return UNAVAILABLE;
        }
        let conflict = {
            let settings = core.settings.lock().unwrap();
            crate::settings_bridge::hotkey_conflict_role(choice, &settings, slot)
        };
        if let Some(role) = conflict {
            return conflict_assessment(role);
        }
        if core.preview {
            let check = usage_check(choice, parsed);
            if acknowledgement.is_some_and(|allow| check.0 == "clear" || allow) {
                write_hotkey_for_slot(core, slot, choice, parsed)
                    .then_some(("saved", ""))
                    .unwrap_or(UNAVAILABLE)
            } else {
                check
            }
        } else {
            let Some(worker) = HOTKEY_CONTROL.get() else { return UNAVAILABLE };
            let timeout = Duration::from_secs(2);
            let (reply, receive) = mpsc::sync_channel(1);
            let control = Control {
                action: ControlAction::Configure {
                    slot,
                    choice: choice.to_string(),
                    acknowledge_warning: acknowledgement,
                },
                expires: Instant::now() + timeout,
                reply,
            };
            if worker.try_send(control).is_err() {
                return UNAVAILABLE;
            }
            receive.recv_timeout(timeout).unwrap_or(UNAVAILABLE)
        }
    }

    pub fn check_hotkey_for_slot(
        core: &Core,
        slot: crate::settings_bridge::HotkeySlot,
        choice: &str,
    ) -> Assessment {
        configure(core, slot, choice, None)
    }

    pub fn save_hotkey_for_slot(
        core: &Core,
        slot: crate::settings_bridge::HotkeySlot,
        choice: &str,
        warning_acknowledged: bool,
    ) -> bool {
        configure(core, slot, choice, Some(warning_acknowledged)).0 == "saved"
    }

    pub fn clear_clean_hotkey(core: &Core) -> bool {
        if core.phase() != Phase::Idle {
            return false;
        }
        if core.preview {
            let mut settings = core.settings.lock().unwrap();
            settings.clean_hotkey = None;
            return true;
        }
        let Some(worker) = HOTKEY_CONTROL.get() else {
            return false;
        };
        let timeout = Duration::from_secs(2);
        let (reply, receive) = mpsc::sync_channel(1);
        let control = Control {
            action: ControlAction::ClearClean,
            expires: Instant::now() + timeout,
            reply,
        };
        if worker.try_send(control).is_err() {
            return false;
        }
        receive.recv_timeout(timeout).is_ok_and(|res| res.0 == "saved")
    }

    #[cfg(test)]
    pub fn check_hotkey(core: &Core, choice: &str) -> Assessment {
        check_hotkey_for_slot(core, crate::settings_bridge::HotkeySlot::PlainDictation, choice)
    }

    #[cfg(test)]
    pub fn save_hotkey(core: &Core, choice: &str, warning_acknowledged: bool) -> bool {
        save_hotkey_for_slot(
            core,
            crate::settings_bridge::HotkeySlot::PlainDictation,
            choice,
            warning_acknowledged,
        )
    }

    fn apply_hotkey_slot_to_settings(
        target: &mut crate::storage::Settings,
        slot: crate::settings_bridge::HotkeySlot,
        choice: &str,
        parsed: Binding,
    ) -> bool {
        use crate::settings_bridge::HotkeySlot;
        match (slot, parsed) {
            (HotkeySlot::PlainDictation, Binding::Legacy(key)) => {
                target.hotkey = key;
                target.registered_hotkey = None;
                true
            }
            (
                HotkeySlot::PlainDictation,
                Binding::Registered { .. } | Binding::Controller(_) | Binding::MouseButton(_),
            ) => {
                target.registered_hotkey = Some(choice.into());
                true
            }
            (HotkeySlot::CleanDictation, _) => {
                target.clean_hotkey = Some(choice.into());
                true
            }
            (HotkeySlot::CommandMode, Binding::Legacy(key)) => {
                target.command_hotkey = Some(key);
                true
            }
            (HotkeySlot::ScreenAssistant, Binding::Legacy(key)) => {
                target.assistant_hotkey = Some(key);
                true
            }
            (_, _) => false,
        }
    }

    fn write_hotkey_for_slot(
        core: &Core,
        slot: crate::settings_bridge::HotkeySlot,
        choice: &str,
        parsed: Binding,
    ) -> bool {
        let mut proposed = core.settings.lock().unwrap().clone();
        if crate::settings_bridge::hotkey_conflict_role(choice, &proposed, slot).is_some() {
            return false;
        }
        if !apply_hotkey_slot_to_settings(&mut proposed, slot, choice, parsed) {
            return false;
        }
        if !core.preview && !core.settings_read_only.load(Ordering::Acquire) {
            let mut ok = false;
            let res = storage::mutate_settings_locked(|disk| {
                if crate::settings_bridge::hotkey_conflict_role(choice, disk, slot).is_none() {
                    ok = apply_hotkey_slot_to_settings(disk, slot, choice, parsed);
                }
            });
            return match res {
                Ok(persisted) if ok => {
                    *core.settings.lock().unwrap() = persisted;
                    true
                }
                _ => false,
            };
        }
        *core.settings.lock().unwrap() = proposed;
        true
    }

    pub(super) struct Registration {
        id: i32,
        binding: Binding,
        at: u32,
        system_owned: bool,
    }

    impl Registration {
        fn new(id: i32, binding: Binding) -> Result<Self, Assessment> {
            let Binding::Registered { modifiers, key } = binding else { return Err(INVALID) };
            if unsafe { RegisterHotKey(null_mut(), id, modifiers | MOD_NOREPEAT, key) } == 0 {
                return Err(if unsafe { GetLastError() } == ERROR_HOTKEY_ALREADY_REGISTERED {
                    ("blocked", "Another app already registered this shortcut in Windows.")
                } else {
                    UNAVAILABLE
                });
            }
            Ok(Self { id, binding, at: unsafe { GetTickCount() }, system_owned: true })
        }

        fn release(self) -> bool {
            !self.system_owned || unsafe { UnregisterHotKey(null_mut(), self.id) != 0 }
        }

        fn yield_to_editor(&mut self) -> bool {
            if self.system_owned && unsafe { UnregisterHotKey(null_mut(), self.id) } != 0 {
                self.system_owned = false;
            }
            !self.system_owned
        }

        fn reclaim(&mut self) -> bool {
            if self.system_owned {
                return true;
            }
            if let Ok(replacement) = Self::new(self.id, self.binding) {
                *self = replacement;
            }
            self.system_owned
        }

        fn keyboard_shortcut(&self) -> Option<crate::live_editor::Shortcut> {
            match self.binding {
                Binding::Registered { key, modifiers } => Some((key, modifiers)),
                _ => None,
            }
        }
    }

    fn alloc_hotkey_id(
        next_id: &mut i32,
        plain_reg: Option<&Registration>,
        clean_reg: Option<&Registration>,
    ) -> i32 {
        for _ in 0..0xBFFF {
            let id = *next_id;
            *next_id = if id >= 0xBFFF { 1 } else { id + 1 };
            let in_use = plain_reg.is_some_and(|r| r.id == id) || clean_reg.is_some_and(|r| r.id == id);
            if !in_use {
                return id;
            }
        }
        let id = *next_id;
        *next_id = if id >= 0xBFFF { 1 } else { id + 1 };
        id
    }

    pub(super) fn handle_control(
        core: &Core,
        request: &Control,
        plain_reg: &mut Option<Registration>,
        clean_reg: &mut Option<Registration>,
        next_id: &mut i32,
    ) -> (Assessment, bool) {
        use crate::settings_bridge::HotkeySlot;
        match &request.action {
            ControlAction::ClearClean => {
                if Instant::now() >= request.expires || core.phase() != Phase::Idle {
                    return (UNAVAILABLE, false);
                }
                if !core.preview && !core.settings_read_only.load(Ordering::Acquire) {
                    match storage::mutate_settings_locked(|disk| {
                        disk.clean_hotkey = None;
                    }) {
                        Ok(persisted) => {
                            *core.settings.lock().unwrap() = persisted;
                        }
                        Err(_) => return (UNAVAILABLE, false),
                    }
                } else {
                    core.settings.lock().unwrap().clean_hotkey = None;
                }
                let failed = clean_reg.take().is_some_and(|old| !old.release());
                (("saved", ""), failed)
            }
            ControlAction::Configure { slot, choice, acknowledge_warning } => {
                if Instant::now() >= request.expires
                    || !core.capture_paused.load(Ordering::Acquire)
                    || core.phase() != Phase::Idle
                {
                    return (UNAVAILABLE, false);
                }
                let Some(parsed) = binding(choice) else { return (INVALID, false) };
                if matches!(slot, HotkeySlot::CommandMode | HotkeySlot::ScreenAssistant)
                    && !matches!(parsed, Binding::Legacy(_))
                {
                    return (INVALID, false);
                }
                let conflict = {
                    let settings = core.settings.lock().unwrap();
                    crate::settings_bridge::hotkey_conflict_role(choice, &settings, *slot)
                };
                if let Some(role) = conflict {
                    return (conflict_assessment(role), false);
                }
                let check = usage_check(choice, parsed);
                let uses_registration_slot =
                    matches!(slot, HotkeySlot::PlainDictation | HotkeySlot::CleanDictation);
                let reused = match slot {
                    HotkeySlot::PlainDictation => {
                        plain_reg.as_ref().is_some_and(|r| r.binding == parsed)
                    }
                    HotkeySlot::CleanDictation => {
                        clean_reg.as_ref().is_some_and(|r| r.binding == parsed)
                    }
                    HotkeySlot::CommandMode | HotkeySlot::ScreenAssistant => false,
                };
                let proposed = if uses_registration_slot
                    && !reused
                    && matches!(parsed, Binding::Registered { .. })
                {
                    let id = alloc_hotkey_id(next_id, plain_reg.as_ref(), clean_reg.as_ref());
                    match Registration::new(id, parsed) {
                        Ok(registration) => Some(registration),
                        Err(check) => return (check, false),
                    }
                } else {
                    None
                };
                let Some(allow_warning) = *acknowledge_warning else {
                    let failed = proposed.is_some_and(|registration| !registration.release());
                    return (if failed { UNAVAILABLE } else { check }, failed);
                };
                let ready = match parsed {
                    Binding::Legacy(key) => !down(vk(key)),
                    Binding::Registered { key, .. } => !down(key as i32),
                    Binding::Controller(button) => {
                        !crate::controller::read().into_iter().flatten().any(|pad| pad & button != 0)
                    }
                    Binding::MouseButton(vk) => !down(vk),
                } && !modifiers_down();
                if (check.0 == "warning" && !allow_warning)
                    || !ready
                    || !write_hotkey_for_slot(core, *slot, choice, parsed)
                {
                    let failed = proposed.is_some_and(|registration| !registration.release());
                    return (UNAVAILABLE, failed);
                }
                let failed = match slot {
                    HotkeySlot::PlainDictation => {
                        !reused && std::mem::replace(plain_reg, proposed).is_some_and(|old| !old.release())
                    }
                    HotkeySlot::CleanDictation => {
                        !reused && std::mem::replace(clean_reg, proposed).is_some_and(|old| !old.release())
                    }
                    HotkeySlot::CommandMode | HotkeySlot::ScreenAssistant => false,
                };
                (("saved", ""), failed)
            }
        }
    }

    #[derive(Clone, Copy)]
    struct Press {
        registration: usize,
        tick: u32,
        target: Option<Target>,
    }

    #[derive(Clone, Copy)]
    struct LocalPress {
        press: Press,
        editor: bool,
    }

    thread_local! {
        static OBSERVED_BINDINGS: Cell<[Option<(usize, Binding)>; 2]> = const { Cell::new([None, None]) };
        static OBSERVED_PRESS: Cell<Option<Press>> = const { Cell::new(None) };
        static OBSERVED_DOWN: Cell<[bool; 2]> = const { Cell::new([false, false]) };
        static FINISH_TIMING: Cell<FinishTiming> = Cell::default();
        static HOOK_MODIFIERS: Cell<u8> = const { Cell::new(0) };
        static EDITOR_GATES: Cell<[Option<Target>; 2]> = const { Cell::new([None; 2]) };
        static LOCAL_PRESSES: Cell<[Option<LocalPress>; 2]> = const { Cell::new([None; 2]) };
        static SUPPRESS_REPEATS: Cell<[bool; 2]> = const { Cell::new([false; 2]) };
    }

    const OBSERVED_PRESS_MAX_SKEW_MS: u32 = 100;

    pub(super) fn any_ctrl_v_bound(bindings: [Option<(usize, Binding)>; 2]) -> bool {
        bindings.into_iter().any(|slot| {
            matches!(
                slot,
                Some((_, Binding::Registered { modifiers: 2, key })) if key == u32::from(VK_V)
            )
        })
    }

    fn update_hook_modifiers(mods: u8, vk_code: u32, is_down: bool) -> u8 {
        let bit = match vk_code {
            0x12 | 0xA4 | 0xA5 => 0x01, // Alt
            0x11 | 0xA2 | 0xA3 => 0x02, // Ctrl
            0x10 | 0xA0 | 0xA1 => 0x04, // Shift
            0x5B | 0x5C => 0x08,        // Win
            _ => return mods,
        };
        if is_down { mods | bit } else { mods & !bit }
    }

    pub(super) fn is_manual_paste_keydown(
        vk_code: u32,
        ctrl: bool,
        shift: bool,
        alt: bool,
        win: bool,
        ctrl_v_bound_as_hotkey: bool,
    ) -> bool {
        if vk_code == u32::from(VK_V) {
            if ctrl_v_bound_as_hotkey && !shift {
                return false;
            }
            return ctrl && !alt && !win;
        }
        vk_code == u32::from(VK_INSERT) && shift && !ctrl && !alt && !win
    }

    unsafe extern "system" fn observe_shortcut(code: i32, message: usize, data: isize) -> isize {
        let mut suppress = false;
        if code == 0 && data != 0 {
            let event = unsafe { &*(data as *const KBDLLHOOKSTRUCT) };
            if event.flags & LLKHF_INJECTED == 0 {
                let msg = message as u32;
                let is_keydown = matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN);
                let is_keyup = matches!(msg, WM_KEYUP | WM_SYSKEYUP);
                if is_keydown || is_keyup {
                    let mut timing = FINISH_TIMING.get();
                    timing.observe(event.vkCode, is_keydown, event.time);
                    FINISH_TIMING.set(timing);
                    HOOK_MODIFIERS.set(update_hook_modifiers(
                        HOOK_MODIFIERS.get(),
                        event.vkCode,
                        is_keydown,
                    ));
                }
                let hm = HOOK_MODIFIERS.get();
                let alt = (hm & 0x01) != 0 || down(0x12);
                let ctrl = (hm & 0x02) != 0 || down(0x11);
                let shift = (hm & 0x04) != 0 || down(0x10);
                let win = (hm & 0x08) != 0 || down(0x5B) || down(0x5C);
                let bindings = OBSERVED_BINDINGS.get();
                let ctrl_v_bound = any_ctrl_v_bound(bindings);
                if is_keydown
                    && is_manual_paste_keydown(event.vkCode, ctrl, shift, alt, win, ctrl_v_bound)
                {
                    super::clipboard_paste::record_user_paste_gesture();
                }
                let mut down_state = OBSERVED_DOWN.get();
                let mut down_changed = false;
                let gates = EDITOR_GATES.get();
                let mut local_presses = LOCAL_PRESSES.get();
                let mut repeat_mask = SUPPRESS_REPEATS.get();
                for (slot_idx, slot) in bindings.into_iter().enumerate() {
                    if let Some((registration, Binding::Registered { modifiers, key })) = slot {
                        if event.vkCode == key {
                            match msg {
                                WM_KEYUP | WM_SYSKEYUP => {
                                    repeat_mask[slot_idx] = false;
                                    if down_state[slot_idx] {
                                        down_state[slot_idx] = false;
                                        down_changed = true;
                                    }
                                }
                                WM_KEYDOWN | WM_SYSKEYDOWN => {
                                    let was = down_state[slot_idx];
                                    if was {
                                        suppress |= repeat_mask[slot_idx]
                                            || gates[slot_idx].is_some_and(|target| {
                                                capture_target() != Some(target)
                                            });
                                    }
                                    down_state[slot_idx] = true;
                                    down_changed = true;
                                    if !was {
                                        let active_modifiers = u32::from(alt)
                                            | (u32::from(ctrl) << 1)
                                            | (u32::from(shift) << 2);
                                        if active_modifiers == modifiers && !win {
                                            let press = Press {
                                                registration,
                                                tick: event.time,
                                                target: capture_target(),
                                            };
                                            if let Some(expected) = gates[slot_idx] {
                                                let editor = press.target == Some(expected);
                                                local_presses[slot_idx] = Some(LocalPress { press, editor });
                                                // Focus can switch between polling the TSF bridge
                                                // and the physical key. Keep the ordinary
                                                // recording shortcut for that brief handoff.
                                                suppress |= !editor;
                                                repeat_mask[slot_idx] = !editor;
                                            } else {
                                                OBSERVED_PRESS.set(Some(press));
                                            }
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
                if down_changed {
                    OBSERVED_DOWN.set(down_state);
                }
                LOCAL_PRESSES.set(local_presses);
                SUPPRESS_REPEATS.set(repeat_mask);
            }
        }
        if suppress { 1 } else { unsafe { CallNextHookEx(null_mut(), code, message, data) } }
    }

    struct ShortcutObserver(HHOOK);

    impl Drop for ShortcutObserver {
        fn drop(&mut self) {
            if !self.0.is_null() { unsafe { UnhookWindowsHookEx(self.0) }; }
        }
    }

    fn matching_target(press: Option<Press>, id: usize, tick: u32) -> Option<Target> {
        press
            .filter(|press| {
                press.registration == id
                    && tick.wrapping_sub(press.tick) <= OBSERVED_PRESS_MAX_SKEW_MS
            })
            .and_then(|press| press.target)
    }

    #[test]
    fn an_unmatched_shortcut_never_uses_the_later_foreground() {
        let target = Target { window: 1, pid: 2, focus_pid: 2, thread: 3, focus: 4 };
        let observed = Some(Press { registration: 8, tick: 120, target: Some(target) });
        assert_eq!(matching_target(observed, 8, 120), Some(target));
        assert_eq!(matching_target(observed, 8, 136), Some(target));
        assert_eq!(matching_target(observed, 8, 220), Some(target));
        let wrap = Some(Press { registration: 8, tick: u32::MAX - 5, target: Some(target) });
        assert_eq!(matching_target(wrap, 8, 10), Some(target));
        assert_eq!(matching_target(observed, 8, 221), None);
        assert_eq!(matching_target(observed, 8, 119), None);
        assert_eq!(matching_target(observed, 9, 120), None);
        assert_eq!(matching_target(None, 8, 120), None);
    }

    #[test]
    fn manual_paste_keydown_matches_ctrl_v_ctrl_shift_v_and_shift_insert_only() {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_INSERT, VK_V};
        let v = u32::from(VK_V);
        let ins = u32::from(VK_INSERT);
        assert!(is_manual_paste_keydown(v, true, false, false, false, false));
        assert!(is_manual_paste_keydown(v, true, true, false, false, false));
        assert!(is_manual_paste_keydown(ins, false, true, false, false, false));

        // When Ctrl+V is bound as Draftr's own shortcut, Ctrl+V is intercepted by RegisterHotKey,
        // while Ctrl+Shift+V and Shift+Insert remain manual paste gestures.
        assert!(!is_manual_paste_keydown(v, true, false, false, false, true));
        assert!(is_manual_paste_keydown(v, true, true, false, false, true));
        assert!(is_manual_paste_keydown(ins, false, true, false, false, true));

        assert!(!is_manual_paste_keydown(v, false, false, false, false, false));
        assert!(!is_manual_paste_keydown(v, true, false, true, false, false));
        assert!(!is_manual_paste_keydown(v, true, false, false, true, false));
        assert!(!is_manual_paste_keydown(ins, false, false, false, false, false));
        assert!(!is_manual_paste_keydown(ins, true, false, false, false, false));
        assert!(!is_manual_paste_keydown(ins, false, true, true, false, false));
        assert!(!is_manual_paste_keydown(ins, false, true, false, true, false));
        assert!(!is_manual_paste_keydown(0x43, true, false, false, false, false));
    }

    #[test]
    fn hook_modifiers_tracks_keydown_and_keyup_for_fast_rolloff() {
        let mut m = 0u8;
        m = update_hook_modifiers(m, 0xA2, true); // LCtrl down
        assert_eq!(m, 0x02);
        m = update_hook_modifiers(m, 0xA0, true); // LShift down
        assert_eq!(m, 0x06);
        m = update_hook_modifiers(m, 0xA4, true); // LAlt down
        assert_eq!(m, 0x07);
        m = update_hook_modifiers(m, 0x5B, true); // LWin down
        assert_eq!(m, 0x0F);
        m = update_hook_modifiers(m, 0x56, true); // 'V' ignored
        assert_eq!(m, 0x0F);
        m = update_hook_modifiers(m, 0x5C, false); // RWin up clears Win bit
        assert_eq!(m, 0x07);
        m = update_hook_modifiers(m, 0x12, false); // generic Alt up
        assert_eq!(m, 0x06);
        m = update_hook_modifiers(m, 0xA1, false); // RShift up
        assert_eq!(m, 0x02);
        m = update_hook_modifiers(m, 0xA3, false); // RCtrl up
        assert_eq!(m, 0x00);
    }

    #[cfg(test)]
    pub(super) fn set_observed_press_for_test(registration: usize, tick: u32, target: Option<Target>) {
        OBSERVED_PRESS.set(Some(Press { registration, tick, target }));
    }

    pub(super) fn take_matching_target(id: usize, tick: u32) -> Option<Target> {
        let press = OBSERVED_PRESS.get();
        let matched = matching_target(press, id, tick);
        if matched.is_some()
            || press.is_some_and(|p| {
                p.registration == id || tick.wrapping_sub(p.tick) > OBSERVED_PRESS_MAX_SKEW_MS
            })
        {
            OBSERVED_PRESS.set(None);
        }
        matched
    }

    /// The destination for one Smart Taps poll. `Some(None)` is a registered shortcut
    /// whose press could not be matched to a window: it still records, and the text is
    /// kept in Draftr. It must not pick up whatever window is in front on a later poll.
    fn smart_target(
        message: Option<Option<Target>>,
        unverified: &mut bool,
        live: impl FnOnce() -> Option<Target>,
    ) -> Option<Option<Target>> {
        if let Some(pressed) = message {
            *unverified = pressed.is_none();
            return Some(pressed);
        }
        if *unverified { Some(None) } else { live().map(Some) }
    }

    #[test]
    fn a_shortcut_without_a_verified_destination_still_records_for_manual_recovery() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let elsewhere = Target { window: 1, pid: 2, focus_pid: 2, thread: 3, focus: 4 };
        let live = || Some(elsewhere);

        // Software-sent keys reach WM_HOTKEY but not the physical-key hook, so the
        // press has no destination. Holding still records and never adopts `elsewhere`.
        let (mut smart, mut unverified) = (Gesture::default(), false);
        let target = smart_target(Some(None), &mut unverified, live);
        assert_eq!(smart.step(at(0), Session::Idle(4), target, true, true, false), None);
        let target = smart_target(None, &mut unverified, live);
        assert_eq!(
            smart.step(at(160), Session::Idle(4), target, false, true, false),
            Some(Action::Start(None, false))
        );

        // A double tap is hands-free, again without a destination.
        let (mut smart, mut unverified) = (Gesture::default(), false);
        let mut result = None;
        for (ms, edge, down) in [(0, true, true), (40, false, false), (100, true, true), (140, false, false), (400, false, false)] {
            let target = smart_target(edge.then_some(None), &mut unverified, live);
            result = smart.step(at(ms), Session::Idle(4), target, edge, down, false);
        }
        assert_eq!(result, Some(Action::Start(None, true)));

        // A verified press keeps its own destination and still stops when focus moves.
        let (mut smart, mut unverified) = (Gesture::default(), true);
        let target = smart_target(Some(Some(elsewhere)), &mut unverified, || None);
        assert_eq!(target, Some(Some(elsewhere)));
        assert_eq!(smart.step(at(0), Session::Idle(4), target, true, true, false), None);
        let target = smart_target(None, &mut unverified, || None);
        assert_eq!(smart.step(at(160), Session::Idle(4), target, false, true, false), None);

        // Single-key shortcuts have no message. With nothing focused they stay quiet.
        assert_eq!(smart_target(None, &mut false, || None), None);
    }

    fn registration_matches_msg(registration: &Registration, event: &MSG) -> bool {
        let packed = event.lParam as u32;
        let event_binding = Binding::Registered { modifiers: packed & 0xF, key: packed >> 16 };
        let age = unsafe { GetTickCount() }.wrapping_sub(event.time);
        let newer = event.time.wrapping_sub(registration.at);
        event.wParam == registration.id as usize
            && age <= 100
            && registration.binding == event_binding
            && (1..0x8000_0000).contains(&newer)
    }

    fn received_press(
        plain_reg: Option<&Registration>,
        clean_reg: Option<&Registration>,
    ) -> [Option<Option<Target>>; 2] {
        let mut pressed = [None, None];
        let mut event: MSG = unsafe { std::mem::zeroed() };
        while unsafe { PeekMessageW(&mut event, null_mut(), 0, 0, PM_REMOVE) } != 0 {
            if event.message == WM_HOTKEY {
                if let Some(reg) = plain_reg.filter(|r| r.system_owned && registration_matches_msg(r, &event)) {
                    // shortcut: unmatched Windows and physical events can still record for manual recovery.
                    pressed[0] = Some(take_matching_target(reg.id as usize, event.time));
                } else if let Some(reg) = clean_reg.filter(|r| r.system_owned && registration_matches_msg(r, &event)) {
                    pressed[1] = Some(take_matching_target(reg.id as usize, event.time));
                }
            } else if !event.hwnd.is_null() {
                unsafe {
                    TranslateMessage(&event);
                    DispatchMessageW(&event);
                }
            }
        }
        pressed
    }

    pub fn capture_target() -> Option<Target> {
        let window = unsafe { GetForegroundWindow() };
        if window.is_null() || unsafe { IsIconic(window) } != 0 {
            return None;
        }
        let mut class = [0u16; 256];
        let count = unsafe { GetClassNameW(window, class.as_mut_ptr(), class.len() as i32) };
        if count == 0 || matches!(String::from_utf16_lossy(&class[..count as usize]).as_str(),
            "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "NotifyIconOverflowWindow" |
            "TopLevelWindowForOverflowXamlIsland" | "Progman" | "WorkerW") {
            return None;
        }
        let mut pid = 0;
        let thread = unsafe { GetWindowThreadProcessId(window, &mut pid) };
        if thread == 0 || pid == 0 {
            return None;
        }
        let mut info: GUITHREADINFO = unsafe { std::mem::zeroed() };
        info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
        let have_info = unsafe { GetGUIThreadInfo(thread, &mut info) } != 0;
        if have_info && info.flags & (0x0004 | 0x0008 | 0x0010) != 0 {
            return None;
        }
        let mut focus = if have_info { info.hwndFocus } else { null_mut() };
        // WebView2 / XAML islands / embedded cross-thread child windows attach keyboard focus
        // to the child thread, leaving the top-level window's thread `hwndFocus` null.
        if focus.is_null() {
            let mut fg_info: GUITHREADINFO = unsafe { std::mem::zeroed() };
            fg_info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
            if unsafe { GetGUIThreadInfo(0, &mut fg_info) } != 0 {
                if fg_info.flags & (0x0004 | 0x0008 | 0x0010) != 0 {
                    return None;
                }
                if !fg_info.hwndFocus.is_null()
                    && (fg_info.hwndFocus == window || unsafe { IsChild(window, fg_info.hwndFocus) } != 0)
                {
                    focus = fg_info.hwndFocus;
                }
            }
        }
        // Modern GPU/Electron/custom windows may leave `hwndFocus` null or point to an owned
        // overlay while `window` itself is the active foreground input target.
        if focus.is_null() || (focus != window && unsafe { IsChild(window, focus) } == 0) {
            focus = window;
        }
        if unsafe { GetForegroundWindow() } != window {
            return None;
        }
        let mut focus_pid = 0;
        let _ = unsafe { GetWindowThreadProcessId(focus, &mut focus_pid) };
        if focus_pid == 0 {
            focus_pid = pid;
        }
        Some(Target { window: window as isize, pid, focus_pid, thread, focus: focus as isize })
    }

    fn target_executable(target: Target) -> Option<std::path::PathBuf> {
        let still_owned = || {
            let mut pid = 0;
            let thread = unsafe { GetWindowThreadProcessId(target.window as HWND, &mut pid) };
            thread == target.thread && pid == target.pid
        };
        if !still_owned() { return None; }
        let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, target.pid) };
        if process.is_null() { return None; }
        let mut path = vec![0u16; 32768];
        let mut length = path.len() as u32;
        let queried = unsafe {
            let result = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut length);
            CloseHandle(process);
            result != 0
        };
        if !queried || !still_owned() { return None; }
        String::from_utf16(&path[..length as usize]).ok().map(Into::into)
    }

    pub(super) fn app_name(target: Target) -> Option<String> {
        let path = target_executable(target)?;
        super::app_label(&path)
    }

    fn read_hwnd_class_ascii(hwnd: HWND) -> String {
        if hwnd.is_null() {
            return String::new();
        }
        let mut buf = [0u16; 128];
        let count = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        if count <= 0 {
            return String::new();
        }
        let raw = String::from_utf16_lossy(&buf[..(count as usize).min(buf.len())]);
        raw.trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(64)
            .collect()
    }

    pub(super) fn target_window_classes(target: Target) -> (String, String) {
        if target.window == 0 {
            return (String::new(), String::new());
        }
        let hwnd = target.window as HWND;
        let mut pid = 0u32;
        let thread = unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        if thread != target.thread || pid != target.pid {
            return (String::new(), String::new());
        }
        let top = read_hwnd_class_ascii(hwnd);
        let focus = if target.focus != 0 && target.focus != target.window {
            let mut fpid = 0u32;
            let fthread = unsafe { GetWindowThreadProcessId(target.focus as HWND, &mut fpid) };
            if fthread != 0 && fpid != 0 && (target.focus_pid == 0 || fpid == target.focus_pid) {
                read_hwnd_class_ascii(target.focus as HWND)
            } else {
                String::new()
            }
        } else {
            top.clone()
        };
        (top, focus)
    }

    pub(super) fn browser_tone_title(target: Target) -> Option<String> {
        if target.window == 0 {
            return None;
        }
        let hwnd = target.window as HWND;
        let still_owned = || {
            let mut pid = 0;
            let thread = unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
            thread == target.thread && pid == target.pid
        };
        if !still_owned() {
            return None;
        }
        let len = unsafe { GetWindowTextLengthW(hwnd) };
        if len <= 0 {
            return None;
        }
        let mut buf = [0u16; 256];
        let copied = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        if copied <= 0 || !still_owned() {
            return None;
        }
        let title = String::from_utf16_lossy(&buf[..(copied as usize).min(buf.len())]);
        let trimmed = title.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    }

    pub(super) fn history_app(target: Target) -> Option<(String, Option<String>)> {
        let path = target_executable(target)?;
        let name = super::app_label(&path)?;
        let icon = crate::history_icon::from_executable(&path);
        let mut pid = 0;
        let thread = unsafe { GetWindowThreadProcessId(target.window as HWND, &mut pid) };
        (thread == target.thread && pid == target.pid).then_some((name, icon))
    }

    /// Keys that count as "another key" while the hotkey is held (so Right Ctrl+C stays a shortcut).
    fn other_keys(hot: i32) -> [bool; 256] {
        let mut out = [false; 256];
        for k in 0x08..=0xFEi32 {
            if k == hot || (0x10..=0x12).contains(&k) {
                continue;
            }
            out[k as usize] = down(k);
        }
        out
    }

    pub(super) enum St {
        Idle,
        Pressed { at: Instant, trigger_up: Option<Instant>, announced: bool, target: Option<Target>, before: [bool; 256] },
        Locked { since: Instant },
        Finishing,
        WaitRelease,
    }

    #[derive(Clone, Copy, Default, PartialEq, Eq)]
    struct DictationSlotConfig {
        hot: i32,
        registered: bool,
        required_modifiers: u32,
        pad_button: Option<u16>,
        mouse_button: Option<i32>,
    }

    fn resolve_plain_slot_config(
        settings: &storage::Settings,
        active: Option<Binding>,
    ) -> DictationSlotConfig {
        match active {
            Some(Binding::Registered { modifiers, key }) => DictationSlotConfig {
                hot: key as i32,
                registered: true,
                required_modifiers: modifiers,
                pad_button: None,
                mouse_button: None,
            },
            _ => DictationSlotConfig {
                hot: settings.registered_hotkey.is_none().then(|| vk(settings.hotkey)).unwrap_or(0),
                registered: false,
                required_modifiers: 0,
                pad_button: settings.registered_hotkey.as_deref().and_then(crate::controller::binding),
                mouse_button: settings.registered_hotkey.as_deref().and_then(super::mouse_button_binding),
            },
        }
    }

    #[allow(dead_code)]
    fn resolve_clean_slot_config(
        settings: &storage::Settings,
        active: Option<Binding>,
    ) -> DictationSlotConfig {
        let Some(clean) = settings.clean_hotkey.as_deref() else {
            return DictationSlotConfig::default();
        };
        if crate::settings_bridge::hotkey_conflict_role(
            clean,
            settings,
            crate::settings_bridge::HotkeySlot::CleanDictation,
        )
        .is_some()
        {
            return DictationSlotConfig::default();
        }
        match active {
            Some(Binding::Registered { modifiers, key }) => DictationSlotConfig {
                hot: key as i32,
                registered: true,
                required_modifiers: modifiers,
                pad_button: None,
                mouse_button: None,
            },
            _ => match binding(clean) {
                Some(Binding::Legacy(key)) => DictationSlotConfig {
                    hot: vk(key),
                    registered: false,
                    required_modifiers: 0,
                    pad_button: None,
                    mouse_button: None,
                },
                Some(Binding::Controller(button)) => DictationSlotConfig {
                    hot: 0,
                    registered: false,
                    required_modifiers: 0,
                    pad_button: Some(button),
                    mouse_button: None,
                },
                Some(Binding::MouseButton(mvk)) => DictationSlotConfig {
                    hot: 0,
                    registered: false,
                    required_modifiers: 0,
                    pad_button: None,
                    mouse_button: Some(mvk),
                },
                Some(Binding::Registered { .. }) | None => DictationSlotConfig::default(),
            },
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn step_dictation_hotkey(
        st: St,
        now: Instant,
        pad_or_mouse: bool,
        trigger_down: bool,
        is_down: bool,
        edge: bool,
        other_busy: bool,
        phase: Phase,
        stacked_messages: bool,
        can_accept_stacked_start: bool,
        esc_down: bool,
        poll_other_keys: impl FnOnce() -> [bool; 256],
        resolve_target: impl FnOnce() -> Option<Target>,
        make_start: impl FnOnce(Option<Target>, bool) -> Cmd,
        mut send_cmd: impl FnMut(Cmd),
    ) -> St {
        match st {
            St::Idle => {
                if edge && !other_busy {
                    match phase {
                        Phase::Idle => St::Pressed {
                            at: now,
                            trigger_up: (!trigger_down).then_some(now),
                            announced: false,
                            target: resolve_target(),
                            before: if pad_or_mouse { [false; 256] } else { poll_other_keys() },
                        },
                        Phase::Recording => St::Finishing,
                        Phase::Working => {
                            if stacked_messages && can_accept_stacked_start {
                                let target = resolve_target();
                                if !target.is_some_and(Target::is_ours) {
                                    St::Pressed {
                                        at: now,
                                        trigger_up: (!trigger_down).then_some(now),
                                        announced: false,
                                        target,
                                        before: if pad_or_mouse {
                                            [false; 256]
                                        } else {
                                            poll_other_keys()
                                        },
                                    }
                                } else {
                                    St::WaitRelease
                                }
                            } else {
                                St::WaitRelease
                            }
                        }
                    }
                } else {
                    St::Idle
                }
            }
            St::Pressed { at, mut trigger_up, mut announced, target, before } => {
                if trigger_down {
                    trigger_up = None;
                } else if trigger_up.is_none() {
                    trigger_up = Some(now);
                }
                let shortcut = !pad_or_mouse
                    && poll_other_keys().iter().enumerate().any(|(key, &pressed)| {
                        pressed && !before[key] && key != VK_ESCAPE as usize
                    });
                let held = trigger_up.unwrap_or(now).duration_since(at).as_secs_f32();
                if shortcut || esc_down {
                    if announced {
                        send_cmd(Cmd::Cancel);
                    }
                    St::WaitRelease
                } else if !is_down {
                    if locks_recording(held) {
                        if !announced {
                            send_cmd(make_start(target, true));
                        } else {
                            send_cmd(Cmd::MarkHandsFree);
                        }
                        St::Locked { since: now }
                    } else {
                        send_cmd(Cmd::Finish);
                        St::Idle
                    }
                } else {
                    if trigger_up.is_none() && !announced && starts_recording(held) {
                        send_cmd(make_start(target, false));
                        announced = true;
                    }
                    St::Pressed { at, trigger_up, announced, target, before }
                }
            }
            St::Locked { since } => {
                if phase != Phase::Recording && now.duration_since(since).as_secs_f32() > 0.6 {
                    St::Idle // recording was refused, finished or cancelled elsewhere
                } else if esc_down {
                    send_cmd(Cmd::Cancel);
                    St::Idle
                } else if edge {
                    St::Finishing
                } else {
                    St::Locked { since }
                }
            }
            St::Finishing => {
                if esc_down {
                    send_cmd(Cmd::Cancel);
                    St::WaitRelease
                } else if is_down {
                    St::Finishing
                } else {
                    send_cmd(Cmd::Finish);
                    St::Idle
                }
            }
            St::WaitRelease => {
                if is_down {
                    St::WaitRelease
                } else {
                    St::Idle
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn step_secondary_hotkey(
        st: St,
        hotkey: i32,
        key_down: bool,
        key_edge: bool,
        other_busy: bool,
        phase: Phase,
        core: &Core,
        injecting_copy: bool,
        make_start: impl FnOnce(Option<Target>, bool) -> Cmd,
    ) -> St {
        match st {
            St::Idle => {
                if key_edge && !other_busy {
                    match phase {
                        Phase::Idle => St::Pressed {
                            at: Instant::now(),
                            trigger_up: (!key_down).then(Instant::now),
                            announced: false,
                            target: capture_target(),
                            before: other_keys(hotkey),
                        },
                        Phase::Recording => St::Finishing,
                        Phase::Working => St::WaitRelease,
                    }
                } else {
                    St::Idle
                }
            }
            St::Pressed { at, mut trigger_up, mut announced, target, before } => {
                if key_down {
                    trigger_up = None;
                } else if trigger_up.is_none() {
                    trigger_up = Some(Instant::now());
                }
                let shortcut = should_poll_cmd_other_keys(announced, injecting_copy)
                    && other_keys(hotkey).iter().enumerate().any(|(key, &pressed)| {
                        pressed && !before[key] && key != VK_ESCAPE as usize
                    });
                let held = trigger_up.unwrap_or_else(Instant::now).duration_since(at).as_secs_f32();
                if shortcut || down(VK_ESCAPE) {
                    if announced {
                        core.send(Cmd::Cancel);
                    }
                    St::WaitRelease
                } else if !key_down {
                    if locks_recording(held) {
                        if !announced {
                            core.send(make_start(target, true));
                        } else {
                            core.send(Cmd::MarkHandsFree);
                        }
                        St::Locked { since: Instant::now() }
                    } else {
                        core.send(Cmd::Finish);
                        St::Idle
                    }
                } else {
                    if trigger_up.is_none() && !announced && starts_recording(held) {
                        core.send(make_start(target, false));
                        announced = true;
                    }
                    St::Pressed { at, trigger_up, announced, target, before }
                }
            }
            St::Locked { since } => {
                if phase == Phase::Idle && since.elapsed().as_secs_f32() > 0.6 {
                    St::Idle
                } else if down(VK_ESCAPE) {
                    core.send(Cmd::Cancel);
                    St::Idle
                } else if key_edge {
                    St::Finishing
                } else {
                    St::Locked { since }
                }
            }
            St::Finishing => {
                if down(VK_ESCAPE) {
                    core.send(Cmd::Cancel);
                    St::WaitRelease
                } else if key_down {
                    St::Finishing
                } else {
                    core.send(Cmd::Finish);
                    St::Idle
                }
            }
            St::WaitRelease => {
                if key_down {
                    St::WaitRelease
                } else {
                    St::Idle
                }
            }
        }
    }

    pub fn spawn_hotkey_thread(core: Arc<Core>) {
        let (control, requests) = mpsc::sync_channel::<Control>(1);
        if HOTKEY_CONTROL.set(control).is_err() {
            return;
        }
        std::thread::Builder::new()
            .name("hotkey".into())
            .spawn(move || {
                let _observer = ShortcutObserver(unsafe {
                    SetWindowsHookExW(WH_KEYBOARD_LL, Some(observe_shortcut), GetModuleHandleW(std::ptr::null()), 0)
                });
                // A saved chord that Windows rejects must not quietly fall back to a different key.
                // Retired clean_hotkey is ignored at runtime so single-key gestures own dictation.
                let saved_plain = {
                    let s = core.settings.lock().unwrap();
                    s.registered_hotkey.clone()
                };
                let mut next_id = 1;
                let plain_registered = saved_plain
                    .as_deref()
                    .and_then(binding)
                    .filter(|choice| matches!(choice, Binding::Registered { .. }));
                let mut plain_reg = plain_registered.and_then(|parsed| {
                    let id = alloc_hotkey_id(&mut next_id, None, None);
                    Registration::new(id, parsed).ok()
                });
                let mut clean_reg: Option<Registration> = None;
                if plain_registered.is_some() && plain_reg.is_none() {
                    core.set_shortcut_error("Windows could not start the saved shortcut. Open Settings to choose another.");
                }
                let mut smart = Gesture::default();
                let mut smart_binding = None;
                // Remember a queued hands-free start until the controller reports its
                // generation. A rejected start never blocks retry or another shortcut.
                let mut pending_smart = None;
                let mut smart_before = [false; 256];
                let mut smart_unverified = false;
                let mut plain_st = St::WaitRelease;
                let mut plain_was_down = false;
                let mut plain_pad = crate::controller::Gesture::default();
                let mut clean_st = St::WaitRelease;
                let mut clean_was_down = false;
                let mut clean_pad = crate::controller::Gesture::default();
                let mut cmd_st = St::WaitRelease;
                let mut cmd_was_down = false;
                let mut asst_st = St::WaitRelease;
                let mut asst_was_down = false;
                let mut esc_was_down = false;
                let mut bridge_checked = None;
                let mut native_targets = [None; 2];
                let mut next_reclaim = [Instant::now(); 2];
                let mut reclaim_failed = [false; 2];
                loop {
                    unsafe { MsgWaitForMultipleObjects(0, null(), 0, 8, QS_ALLINPUT) };
                    if let Ok(request) = requests.try_recv() {
                        let (result, stop) = handle_control(
                            &core,
                            &request,
                            &mut plain_reg,
                            &mut clean_reg,
                            &mut next_id,
                        );
                        let _ = request.reply.send(result);
                        if stop {
                            if let Some(registration) = plain_reg.take() { registration.release(); }
                            if let Some(registration) = clean_reg.take() { registration.release(); }
                            core.set_shortcut_error("Windows could not update the shortcut. Reopen Draftr to try again.");
                            return;
                        }
                        if result.0 == "saved" { core.set_shortcut_error(""); }
                    }
                    let (plain_cfg, clean_cfg, cmd_hot, asst_hot, stacked_messages, smart_taps) = {
                        let settings = core.settings.lock().unwrap();
                        if let Some(old) = clean_reg.take() {
                            let _ = old.release();
                        }
                        let cmd_hot = resolve_command_hotkey(
                            settings.effective_command_hotkey(),
                            settings.hotkey,
                            settings.registered_hotkey.as_deref(),
                            None,
                        )
                        .map(vk)
                        .unwrap_or(0);
                        let asst_hot = resolve_assistant_hotkey(
                            settings.effective_assistant_hotkey(),
                            settings.effective_command_hotkey(),
                            settings.hotkey,
                            settings.registered_hotkey.as_deref(),
                            None,
                        )
                        .map(vk)
                        .unwrap_or(0);
                        let plain_cfg = resolve_plain_slot_config(
                            &settings,
                            plain_reg.as_ref().map(|r| r.binding),
                        );
                        let clean_cfg = DictationSlotConfig::default();
                        (plain_cfg, clean_cfg, cmd_hot, asst_hot, settings.stacked_messages, true)
                    };
                    if smart_binding != Some((plain_cfg, smart_taps)) {
                        if let Some(generation) = smart.interrupt(&mut pending_smart) {
                            core.send(Cmd::CancelSmart { generation });
                        }
                        smart_binding = Some((plain_cfg, smart_taps));
                    }
                    use crate::live_editor::ShortcutRole;
                    let shortcuts = if core.preview || _observer.0.is_null() {
                        [None; 2]
                    } else {
                        [if smart_taps { &None } else { &plain_reg }, &clean_reg].map(|reg| {
                            reg.as_ref().and_then(Registration::keyboard_shortcut)
                        })
                    };
                    let now = Instant::now();
                    if bridge_checked.is_none_or(|last: Instant| now.duration_since(last) >= Duration::from_millis(300)) {
                        crate::live_editor::set_shortcuts(shortcuts);
                        bridge_checked = Some(now);
                    }
                    let paused = core.capture_paused.load(Ordering::Acquire);
                    let old_registration_error = reclaim_failed.iter().any(|failed| *failed);
                    for ((role, registration), trigger) in ShortcutRole::ALL.into_iter()
                        .zip([&mut plain_reg, &mut clean_reg]).zip([plain_cfg.hot, clean_cfg.hot])
                    {
                        let slot = role as usize;
                        let Some(registration) = registration.as_mut() else {
                            native_targets[slot] = None;
                            reclaim_failed[slot] = false;
                            continue;
                        };
                        let target = shortcuts[slot].filter(|_| !paused)
                            .and_then(|shortcut| crate::live_editor::ready_target(role, shortcut))
                            .filter(|target| capture_target() == Some(*target));
                        if let Some(target) = target {
                            if !registration.system_owned || !down(trigger) && registration.yield_to_editor() {
                                native_targets[slot] = Some(target);
                                reclaim_failed[slot] = false;
                            }
                        } else if registration.system_owned {
                            native_targets[slot] = None;
                        } else if !down(trigger) && now >= next_reclaim[slot] {
                            next_reclaim[slot] = now + Duration::from_millis(500);
                            native_targets[slot] = None;
                            reclaim_failed[slot] = !registration.reclaim();
                        }
                    }
                    let registration_error = reclaim_failed.iter().any(|failed| *failed);
                    if registration_error != old_registration_error {
                        core.set_shortcut_error(if registration_error {
                            "Windows could not reclaim a dictation shortcut. Check Settings."
                        } else {
                            ""
                        });
                    }
                    EDITOR_GATES.set(native_targets);
                    let mut timing = FINISH_TIMING.get();
                    let finish_key = if smart_taps && !paused && !plain_cfg.registered
                        && plain_cfg.hot > 0 && plain_cfg.pad_button.is_none() && plain_cfg.mouse_button.is_none()
                    {
                        core.smart_generation().map(|generation| (generation, plain_cfg.hot as u32))
                    } else {
                        None
                    };
                    timing.arm(finish_key);
                    FINISH_TIMING.set(timing);
                    let observation = [
                        plain_reg.as_ref().map(|r| (r.id as usize, r.binding)),
                        clean_reg.as_ref().map(|r| (r.id as usize, r.binding)),
                    ];
                    let prev_obs = OBSERVED_BINDINGS.replace(observation);
                    if prev_obs != observation {
                        OBSERVED_PRESS.set(None);
                        LOCAL_PRESSES.set([None; 2]);
                        let mut down_state = OBSERVED_DOWN.get();
                        if prev_obs[0] != observation[0] {
                            down_state[0] = false;
                        }
                        if prev_obs[1] != observation[1] {
                            down_state[1] = false;
                        }
                        OBSERVED_DOWN.set(down_state);
                    }
                    let regs = [plain_reg.as_ref(), clean_reg.as_ref()];
                    let mut message_edges = received_press(regs[0], regs[1]);
                    let local_presses = LOCAL_PRESSES.replace([None; 2]);
                    for role in ShortcutRole::ALL {
                        let slot = role as usize;
                        if let Some(local) = local_presses[slot].filter(|local| {
                            regs[slot].is_some_and(|reg| reg.id as usize == local.press.registration)
                                && unsafe { GetTickCount() }.wrapping_sub(local.press.tick) <= OBSERVED_PRESS_MAX_SKEW_MS
                        }) {
                            if local.editor {
                                if let Some(target) = local.press.target {
                                    crate::live_editor::note_physical_press(role, target);
                                }
                            }
                            message_edges[slot] = Some(local.press.target);
                        }
                    }
                    let [plain_msg_edge, clean_msg_edge] = message_edges;
                    {
                        let mut down_state = OBSERVED_DOWN.get();
                        let mut cleared = false;
                        if plain_cfg.registered && plain_cfg.hot != 0 && !down(plain_cfg.hot) && down_state[0] {
                            down_state[0] = false;
                            cleared = true;
                        }
                        if clean_cfg.registered && clean_cfg.hot != 0 && !down(clean_cfg.hot) && down_state[1] {
                            down_state[1] = false;
                            cleared = true;
                        }
                        if cleared {
                            OBSERVED_DOWN.set(down_state);
                        }
                    }
                    HOOK_MODIFIERS.set(
                        u8::from(down(0x12))
                            | (u8::from(down(0x11)) << 1)
                            | (u8::from(down(0x10)) << 2)
                            | (u8::from(down(0x5B) || down(0x5C)) << 3),
                    );
                    if core.capture_paused.load(Ordering::Acquire) {
                        if let Some(generation) = smart.interrupt(&mut pending_smart) {
                            core.send(Cmd::CancelSmart { generation });
                        }
                        if plain_msg_edge.is_some() || clean_msg_edge.is_some() {
                            let captured = {
                                let s = core.settings.lock().unwrap();
                                if plain_msg_edge.is_some() {
                                    s.registered_hotkey.clone()
                                } else {
                                    s.clean_hotkey.clone()
                                }
                            };
                            if let Some(val) = captured.filter(|v| !v.trim().is_empty()) {
                                *core.captured_registered_hotkey.lock().unwrap() = Some(val);
                                core.repaint();
                            }
                        }
                        if let Some(capture) = core.controller_capture.lock().unwrap().as_mut() {
                            if capture.poll(crate::controller::read()) { core.repaint(); }
                        }
                        plain_st = St::WaitRelease;
                        clean_st = St::WaitRelease;
                        cmd_st = St::WaitRelease;
                        asst_st = St::WaitRelease;
                        plain_pad = crate::controller::Gesture::default();
                        clean_pad = crate::controller::Gesture::default();
                        plain_was_down = true;
                        clean_was_down = true;
                        cmd_was_down = true;
                        asst_was_down = true;
                        esc_was_down = down(VK_ESCAPE);
                        continue;
                    }
                    let pads_snapshot = if plain_cfg.pad_button.is_some() || clean_cfg.pad_button.is_some() {
                        Some(crate::controller::read())
                    } else {
                        None
                    };
                    let (plain_ctrl_down, plain_cancel_ctrl) = plain_cfg.pad_button.map_or((false, false), |button| {
                        plain_pad.poll(pads_snapshot.unwrap_or([None; 4]), button)
                    });
                    if plain_cancel_ctrl {
                        if let Some(generation) = smart.interrupt(&mut pending_smart) {
                            core.send(Cmd::CancelSmart { generation });
                        } else if core.phase() == Phase::Recording || matches!(plain_st, St::Pressed { announced: true, .. }) {
                            core.send(Cmd::Cancel);
                        }
                        plain_st = St::WaitRelease;
                    }
                    let (clean_ctrl_down, clean_cancel_ctrl) = clean_cfg.pad_button.map_or((false, false), |button| {
                        clean_pad.poll(pads_snapshot.unwrap_or([None; 4]), button)
                    });
                    if clean_cancel_ctrl {
                        if core.phase() == Phase::Recording || matches!(clean_st, St::Pressed { announced: true, .. }) {
                            core.send(Cmd::Cancel);
                        }
                        clean_st = St::WaitRelease;
                    }
                    let plain_mouse_down = plain_cfg.mouse_button.is_some_and(down);
                    let plain_trigger_down = plain_ctrl_down || plain_mouse_down || (plain_cfg.hot != 0 && down(plain_cfg.hot));
                    let plain_held_modifiers = [(1, 0x12), (2, 0x11), (4, 0x10)].iter()
                        .any(|(flag, key)| plain_cfg.required_modifiers & flag != 0 && down(*key));
                    let plain_is_down = plain_trigger_down || plain_held_modifiers;
                    let plain_edge = if plain_cfg.registered {
                        plain_msg_edge.is_some()
                    } else {
                        plain_trigger_down && !plain_was_down
                    };
                    plain_was_down = plain_is_down;

                    let clean_active = clean_cfg.registered
                        || clean_cfg.hot != 0
                        || clean_cfg.pad_button.is_some()
                        || clean_cfg.mouse_button.is_some();
                    let clean_mouse_down = clean_cfg.mouse_button.is_some_and(down);
                    let clean_trigger_down = clean_ctrl_down || clean_mouse_down || (clean_cfg.hot != 0 && down(clean_cfg.hot));
                    let clean_held_modifiers = [(1, 0x12), (2, 0x11), (4, 0x10)].iter()
                        .any(|(flag, key)| clean_cfg.required_modifiers & flag != 0 && down(*key));
                    let clean_is_down = clean_trigger_down || clean_held_modifiers;
                    let clean_edge = if !clean_active {
                        false
                    } else if clean_cfg.registered {
                        clean_msg_edge.is_some()
                    } else {
                        clean_trigger_down && !clean_was_down
                    };
                    clean_was_down = clean_active && clean_is_down;
                    if !clean_active {
                        clean_st = St::Idle;
                        clean_pad = crate::controller::Gesture::default();
                    }

                    let cmd_down = cmd_hot != 0 && down(cmd_hot);
                    let cmd_edge = cmd_down && !cmd_was_down;
                    cmd_was_down = cmd_down;
                    if cmd_hot == 0 {
                        cmd_st = St::Idle;
                    }

                    let asst_down = asst_hot != 0 && down(asst_hot);
                    let asst_edge = asst_down && !asst_was_down;
                    asst_was_down = asst_down;
                    if asst_hot == 0 {
                        asst_st = St::Idle;
                    }

                    let esc_now = down(VK_ESCAPE);
                    let esc_edge = esc_now && !esc_was_down;
                    esc_was_down = esc_now;

                    let phase = core.phase();
                    if phase == Phase::Idle && esc_edge && core.is_quick_menu_open() {
                        core.close_quick_menu();
                    }
                    if phase != Phase::Recording
                        && esc_edge
                        && (core.assistant_active() || core.tts_speaking())
                    {
                        core.cancel_assistant_stream();
                    }

                    // Safety limit, whichever way recording started.
                    if phase == Phase::Recording {
                        let started = core.shared.lock().unwrap().started;
                        if started.is_some_and(|t| exceeds_recording_limit(t.elapsed().as_secs_f32())) {
                            core.send(Cmd::Finish);
                            smart = Gesture::default();
                            plain_st = St::Idle;
                            clean_st = St::Idle;
                            cmd_st = St::Idle;
                            asst_st = St::Idle;
                            continue;
                        }
                    }

                    let now = Instant::now();
                    let can_accept_stacked = stacked_messages && core.can_accept_stacked_start();
                    let clean_busy = !matches!(clean_st, St::Idle);
                    let cmd_busy = !matches!(cmd_st, St::Idle);
                    let asst_busy = !matches!(asst_st, St::Idle);
                    let plain_initially_idle = matches!(plain_st, St::Idle);
                    let clean_initially_idle = matches!(clean_st, St::Idle);

                    if let Some(expected) = pending_smart {
                        if phase == Phase::Recording || core.shared.lock().unwrap().rec_gen > expected {
                            pending_smart = None;
                        } else if esc_now {
                            pending_smart = None;
                            core.send(Cmd::CancelSmart { generation: expected });
                        }
                    }
                    if plain_initially_idle
                        && clean_initially_idle
                        && !cmd_busy
                        && !asst_busy
                        && phase == Phase::Recording
                        && !matches!(smart, Gesture::Holding(_))
                        && esc_now
                    {
                        core.send(Cmd::Cancel);
                    }

                    // Preserve legacy behavior for other recording modes. A pending tap
                    // belongs only to the session in which it was physically pressed.
                    let smart_generation = (phase == Phase::Recording)
                        .then(|| core.smart_generation()).flatten();
                    if (smart_taps && phase != Phase::Recording) || smart_generation.is_some() || smart.busy() {
                        let ready = !matches!(plain_st, St::WaitRelease) || !plain_is_down;
                        if ready { plain_st = St::Idle; }
                        if ready && (plain_edge || smart.busy()) {
                            let session = match smart_generation {
                                Some(generation) => Session::Recording(generation),
                                None => Session::Idle(core.shared.lock().unwrap().rec_gen),
                            };
                            if !smart.busy() {
                                smart_unverified = false;
                            }
                            let target = if phase != Phase::Recording {
                                smart_target(plain_msg_edge, &mut smart_unverified, capture_target)
                            } else {
                                None
                            };
                            let keyboard = plain_cfg.pad_button.is_none() && plain_cfg.mouse_button.is_none();
                            let mut timing = FINISH_TIMING.get();
                            if plain_edge && !smart.busy() {
                                timing.accept_first();
                            }
                            let completed = timing.reconcile(&mut smart, session, unsafe { GetTickCount() });
                            FINISH_TIMING.set(timing);
                            let mut shortcut = false;
                            if keyboard
                                && !crate::command_mode::is_injecting_copy()
                                && (!completed || plain_trigger_down)
                            {
                                let keys = other_keys(plain_cfg.hot);
                                if plain_edge {
                                    smart_before = keys;
                                }
                                shortcut = smart.shortcut(&keys, &smart_before, plain_edge, plain_cfg.hot);
                            }
                            let abort = esc_now || shortcut || clean_busy || cmd_busy || asst_busy
                                || (phase == Phase::Working && (!can_accept_stacked || target.flatten().is_some_and(Target::is_ours)))
                                || (phase == Phase::Recording && smart_generation.is_none());
                            // The gesture decision window starts on release. Refresh
                            // the preview hint after a slow first press too.
                            let released = !plain_trigger_down && matches!(smart,
                                Gesture::Counting { count: 0, pressed: true, .. });
                            if !abort && ((plain_edge && !smart.busy()) || released) {
                                if let Session::Recording(generation) = session {
                                    core.prepare_smart_finish(generation);
                                }
                            }
                            if abort {
                                FINISH_TIMING.set(FinishTiming::default());
                            }
                            match smart.step(now, session, target, plain_edge, plain_trigger_down, abort) {
                                Some(Action::Start(target, hands_free)) => {
                                    if let Session::Idle(previous) = session {
                                        pending_smart = hands_free.then_some(previous + 1);
                                    }
                                    let (dict_only, ctrl_c_bound) = {
                                        let s = core.settings.lock().unwrap();
                                        (
                                            s.dictation_only,
                                            super::is_ctrl_c_hotkey(s.registered_hotkey.as_deref()),
                                        )
                                    };
                                    if !dict_only && !ctrl_c_bound {
                                        if let Some(saved_target) = core.take_quick_menu_voice_target() {
                                            core.emit(crate::engine::UiEvent::QuickMenuDismiss);
                                            core.send(Cmd::StartCommand {
                                                target: saved_target.or(target),
                                                selected_text: None,
                                                hands_free,
                                                smart: true,
                                            });
                                            continue;
                                        }
                                    } else if core.is_quick_menu_open() {
                                        core.close_quick_menu();
                                    }
                                    core.send(Cmd::StartSmart { target, hands_free });
                                }
                                Some(Action::Finish(generation, plain)) => {
                                    core.send(Cmd::FinishSmart { generation, plain });
                                }
                                Some(Action::Cancel(generation)) => core.send(Cmd::CancelSmart { generation }),
                                Some(Action::Menu(saved_target)) if phase == Phase::Idle => {
                                    core.request_quick_menu(saved_target.flatten().or_else(capture_target));
                                }
                                Some(Action::Menu(_)) => {}
                                None => {}
                            }
                        }
                    } else {
                        plain_st = step_dictation_hotkey(
                            plain_st,
                            now,
                            plain_cfg.pad_button.is_some() || plain_cfg.mouse_button.is_some(),
                            plain_trigger_down,
                            plain_is_down,
                            plain_edge,
                            clean_busy || cmd_busy || asst_busy,
                            phase,
                            stacked_messages,
                            can_accept_stacked,
                            esc_now,
                            || other_keys(plain_cfg.hot),
                            || {
                                if plain_cfg.registered {
                                    plain_msg_edge.flatten()
                                } else {
                                    capture_target()
                                }
                            },
                            |target, hands_free| Cmd::StartPlain { target, hands_free },
                            |cmd| core.send(cmd),
                        );
                    }
                    let plain_now_busy = smart.busy() || !matches!(plain_st, St::Idle);
                    if clean_active {
                        clean_st = step_dictation_hotkey(
                            clean_st,
                            now,
                            clean_cfg.pad_button.is_some() || clean_cfg.mouse_button.is_some(),
                            clean_trigger_down,
                            clean_is_down,
                            clean_edge,
                            plain_now_busy || cmd_busy || asst_busy,
                            phase,
                            stacked_messages,
                            can_accept_stacked,
                            esc_now,
                            || other_keys(clean_cfg.hot),
                            || {
                                if clean_cfg.registered {
                                    clean_msg_edge.flatten()
                                } else {
                                    capture_target()
                                }
                            },
                            |target, hands_free| Cmd::StartClean { target, hands_free },
                            |cmd| core.send(cmd),
                        );
                    }

                    let dictate_busy = plain_now_busy || !matches!(clean_st, St::Idle);
                    if cmd_hot != 0 {
                        cmd_st = step_secondary_hotkey(
                            cmd_st,
                            cmd_hot,
                            cmd_down,
                            cmd_edge,
                            dictate_busy || asst_busy,
                            phase,
                            &core,
                            crate::command_mode::is_injecting_copy(),
                            |target, hands_free| Cmd::StartCommand {
                                target,
                                selected_text: None,
                                hands_free,
                                smart: false,
                            },
                        );
                    }
                    if asst_hot != 0 {
                        let cmd_now_busy = !matches!(cmd_st, St::Idle);
                        asst_st = step_secondary_hotkey(
                            asst_st,
                            asst_hot,
                            asst_down,
                            asst_edge,
                            dictate_busy || cmd_now_busy,
                            phase,
                            &core,
                            false,
                            |target, hands_free| Cmd::StartAssistant { target, hands_free },
                        );
                    }
                }
            })
            .expect("hotkey thread");
    }

    pub(super) fn modifiers_down() -> bool {
        [0x10, 0x11, 0x12, 0x5B, 0x5C, 0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5]
            .iter()
            .any(|k| down(*k))
    }

    const MAX_UNICODE_UNITS: usize = 4096;
    const MAX_CLIPBOARD_UNITS: usize = 100_000;

    fn can_send_unicode(text: &str) -> bool {
        !text.contains(['\r', '\n', '\t'])
            && text.chars().all(|c| (c as u32) <= 0xFFFF)
            && text.encode_utf16().count() <= MAX_UNICODE_UNITS
    }

    fn send_unicode_real(
        text: &str,
        target: Target,
        ready: impl FnOnce() -> Result<(), DeliveryError>,
    ) -> Result<Delivery, DeliveryError> {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
            SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
            KEYEVENTF_UNICODE,
        };
        let units: Vec<u16> = text.encode_utf16().collect();
        let mut events = Vec::with_capacity(units.len() * 2);
        for unit in units {
            for flags in [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP] {
                events.push(INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT { wVk: 0, wScan: unit, dwFlags: flags, time: 0, dwExtraInfo: 0 },
                    },
                });
            }
        }
        ready()?;
        // Final hardware-level guard right before SendInput.
        if unsafe { GetForegroundWindow() } != target.window as HWND {
            return Err("The original destination lost focus. Your text was kept in Draftr.".into());
        }
        let expected = events.len() as u32;
        let accepted = unsafe {
            SendInput(expected, events.as_ptr(), std::mem::size_of::<INPUT>() as i32)
        };
        if accepted == expected {
            Ok(Delivery::Sent)
        } else if accepted == 0 {
            let code = unsafe { GetLastError() };
            Err(DeliveryError::NotSent(format!(
                "Windows did not accept text entry (error {code}). Your text is saved in Draftr."
            )))
        } else {
            Err(DeliveryError::Uncertain(
                "Some text may already be in the destination. Check it before copying again.".into(),
            ))
        }
    }

    const ELEVATED_TARGET_ERROR: &str =
        "Target window runs as administrator — paste manually from Draftr.";

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum ProcessElevation {
        NonElevated,
        Elevated,
        Unreadable,
    }

    fn is_taskmgr_exe_path(path: &std::path::Path) -> bool {
        path.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case("taskmgr.exe"))
    }

    fn is_uipi_blocked_target_with(
        self_elevated: Option<bool>,
        target: Target,
        own_pid: u32,
        inspect: impl Fn(u32) -> (bool, ProcessElevation),
    ) -> bool {
        if self_elevated != Some(false) {
            return false;
        }
        let check_pid = |pid: u32| -> bool {
            if pid == 0 || pid == own_pid {
                return false;
            }
            let (is_taskmgr, elev) = inspect(pid);
            is_taskmgr || elev == ProcessElevation::Elevated
        };
        check_pid(target.pid)
            || (target.focus_pid != 0 && target.focus_pid != target.pid && check_pid(target.focus_pid))
    }

    fn token_elevation_status(token: windows_sys::Win32::Foundation::HANDLE) -> ProcessElevation {
        use windows_sys::Win32::Security::{
            GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TokenElevation,
            TokenIntegrityLevel, TokenUIAccess, TOKEN_ELEVATION, TOKEN_MANDATORY_LABEL,
        };
        const SECURITY_MANDATORY_HIGH_RID: u32 = 0x3000;

        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut returned = 0u32;
        let elev_ok = unsafe {
            GetTokenInformation(
                token,
                TokenElevation,
                (&mut elevation as *mut TOKEN_ELEVATION).cast(),
                std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                &mut returned,
            )
        };
        if elev_ok != 0 && elevation.TokenIsElevated != 0 {
            return ProcessElevation::Elevated;
        }

        let mut ui_access: u32 = 0;
        let mut ui_len = 0u32;
        if unsafe {
            GetTokenInformation(
                token,
                TokenUIAccess,
                (&mut ui_access as *mut u32).cast(),
                std::mem::size_of::<u32>() as u32,
                &mut ui_len,
            )
        } != 0
            && ui_access != 0
        {
            return ProcessElevation::Elevated;
        }

        let mut il_len = 0u32;
        unsafe { GetTokenInformation(token, TokenIntegrityLevel, null_mut(), 0, &mut il_len) };
        if il_len as usize >= std::mem::size_of::<TOKEN_MANDATORY_LABEL>() {
            let mut buf = vec![0u64; (il_len as usize).div_ceil(std::mem::size_of::<u64>())];
            let il_ok = unsafe {
                GetTokenInformation(
                    token,
                    TokenIntegrityLevel,
                    buf.as_mut_ptr().cast(),
                    il_len,
                    &mut il_len,
                )
            };
            if il_ok != 0 {
                let label = unsafe { &*(buf.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()) };
                if !label.Label.Sid.is_null() {
                    let count_ptr = unsafe { GetSidSubAuthorityCount(label.Label.Sid) };
                    if !count_ptr.is_null() {
                        let count = unsafe { *count_ptr };
                        if count > 0 {
                            let rid_ptr = unsafe {
                                GetSidSubAuthority(label.Label.Sid, u32::from(count - 1))
                            };
                            if !rid_ptr.is_null() {
                                let rid = unsafe { *rid_ptr };
                                if rid >= SECURITY_MANDATORY_HIGH_RID {
                                    return ProcessElevation::Elevated;
                                }
                                return ProcessElevation::NonElevated;
                            }
                        }
                    }
                }
            }
        }

        if elev_ok != 0 {
            ProcessElevation::NonElevated
        } else {
            ProcessElevation::Unreadable
        }
    }

    fn is_current_process_elevated() -> Option<bool> {
        use windows_sys::Win32::Foundation::HANDLE;
        use windows_sys::Win32::Security::TOKEN_QUERY;
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

        let mut token: HANDLE = null_mut();
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0
            || token.is_null()
        {
            return None;
        }
        let status = token_elevation_status(token);
        unsafe { CloseHandle(token) };
        match status {
            ProcessElevation::Elevated => Some(true),
            ProcessElevation::NonElevated => Some(false),
            ProcessElevation::Unreadable => None,
        }
    }

    fn inspect_process_uipi(pid: u32) -> (bool, ProcessElevation) {
        use windows_sys::Win32::Foundation::{GetLastError, ERROR_ACCESS_DENIED, HANDLE};
        use windows_sys::Win32::Security::TOKEN_QUERY;
        use windows_sys::Win32::System::Threading::OpenProcessToken;

        let proc = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if proc.is_null() {
            let err = unsafe { GetLastError() };
            let elev = if err == ERROR_ACCESS_DENIED {
                ProcessElevation::Elevated
            } else {
                ProcessElevation::Unreadable
            };
            return (false, elev);
        }
        let mut path = vec![0u16; 4096];
        let mut length = path.len() as u32;
        let is_taskmgr = unsafe {
            QueryFullProcessImageNameW(proc, 0, path.as_mut_ptr(), &mut length) != 0
        } && String::from_utf16(&path[..length as usize])
            .ok()
            .is_some_and(|s| is_taskmgr_exe_path(std::path::Path::new(&s)));

        let mut token: HANDLE = null_mut();
        let elev = if unsafe { OpenProcessToken(proc, TOKEN_QUERY, &mut token) } != 0
            && !token.is_null()
        {
            let status = token_elevation_status(token);
            unsafe { CloseHandle(token) };
            status
        } else if unsafe { GetLastError() } == ERROR_ACCESS_DENIED {
            ProcessElevation::Elevated
        } else {
            ProcessElevation::Unreadable
        };
        unsafe { CloseHandle(proc) };
        (is_taskmgr, elev)
    }

    pub(crate) fn is_hwnd_uipi_blocked(hwnd: isize) -> bool {
        if hwnd == 0 || is_current_process_elevated() != Some(false) {
            return false;
        }
        let mut pid = 0u32;
        let thread = unsafe { GetWindowThreadProcessId(hwnd as HWND, &mut pid) };
        if thread == 0 || pid == 0 {
            return false;
        }
        let mut info: GUITHREADINFO = unsafe { std::mem::zeroed() };
        info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
        let mut focus = if unsafe { GetGUIThreadInfo(thread, &mut info) } != 0 {
            info.hwndFocus
        } else {
            null_mut()
        };
        if focus.is_null() {
            let mut fg_info: GUITHREADINFO = unsafe { std::mem::zeroed() };
            fg_info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
            if unsafe { GetGUIThreadInfo(0, &mut fg_info) } != 0
                && !fg_info.hwndFocus.is_null()
                && (fg_info.hwndFocus == hwnd as HWND
                    || unsafe { IsChild(hwnd as HWND, fg_info.hwndFocus) } != 0)
            {
                focus = fg_info.hwndFocus;
            }
        }
        let mut focus_pid = pid;
        if !focus.is_null() {
            let mut fpid = 0u32;
            let fthread = unsafe { GetWindowThreadProcessId(focus, &mut fpid) };
            if fthread != 0 && fpid != 0 {
                focus_pid = fpid;
            }
        }
        let target = Target {
            window: hwnd,
            pid,
            focus_pid,
            thread,
            focus: if focus.is_null() { hwnd } else { focus as isize },
        };
        is_uipi_blocked_target_with(Some(false), target, std::process::id(), inspect_process_uipi)
    }

    pub(crate) fn is_foreign_private_clipboard_open_now() -> bool {
        super::clipboard_paste::is_foreign_private_clipboard_currently_open()
    }

    fn check_target_uipi(target: Target) -> Result<(), DeliveryError> {
        if is_uipi_blocked_target_with(
            is_current_process_elevated(),
            target,
            std::process::id(),
            inspect_process_uipi,
        ) {
            return Err(DeliveryError::NotSent(ELEVATED_TARGET_ERROR.into()));
        }
        Ok(())
    }

    pub(crate) fn deliver_draft(
        text: &str,
        target: Option<Target>,
        allow_ctrl_v: bool,
        restore_clipboard: bool,
    ) -> Result<Delivery, DeliveryError> {
        deliver_with_focus(text, target, allow_ctrl_v, restore_clipboard, || (capture_target(), modifiers_down()))
    }

    pub(crate) fn deliver_dictation(
        text: &str,
        target: Option<Target>,
        allow_ctrl_v: bool,
        restore_clipboard: bool,
    ) -> Result<Delivery, DeliveryError> {
        deliver_with_focus(text, target, allow_ctrl_v, restore_clipboard, || (capture_target(), modifiers_down()))
    }

    pub(super) fn deliver_with_focus(
        text: &str,
        target: Option<Target>,
        allow_ctrl_v: bool,
        restore_clipboard: bool,
        focus: impl Fn() -> (Option<Target>, bool),
    ) -> Result<Delivery, DeliveryError> {
        deliver_with_transport(
            text,
            target,
            allow_ctrl_v,
            restore_clipboard,
            &focus,
            check_target_uipi,
            |text, target, ready| send_unicode_real(text, target, ready),
            |text, target, restore, ready| super::clipboard_paste::deliver(text, target, restore, ready),
        )
    }

    fn prepare_delivery<'a>(
        text: &str,
        target: Option<Target>,
        focus: &'a dyn Fn() -> (Option<Target>, bool),
        check_uipi: impl FnOnce(Target) -> Result<(), DeliveryError>,
    ) -> Result<(Target, impl Fn() -> Result<(), DeliveryError> + 'a), DeliveryError> {
        let target = target.ok_or("No verified destination. Your text was kept in Draftr.")?;
        let count = text.encode_utf16().count();
        if count == 0
            || count > MAX_CLIPBOARD_UNITS
            || text.chars().any(|c| {
                (c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
                    || matches!(c, '\u{2028}' | '\u{2029}')
            })
        {
            return Err("This text needs manual paste. It was kept in Draftr.".into());
        }
        let started = Instant::now();
        loop {
            let (foreground, modifiers) = focus();
            admit_delivery(target, foreground, false)?;
            if !modifiers || started.elapsed() >= Duration::from_millis(1500) {
                break;
            }
            std::thread::sleep(Duration::from_millis(4));
        }
        let ready = move || {
            let (foreground, modifiers) = focus();
            admit_delivery(target, foreground, modifiers).map_err(DeliveryError::from)
        };
        ready()?;
        check_uipi(target)?;
        Ok((target, ready))
    }

    #[allow(clippy::too_many_arguments)]
    fn deliver_with_transport(
        text: &str,
        target: Option<Target>,
        allow_ctrl_v: bool,
        restore_clipboard: bool,
        focus: &dyn Fn() -> (Option<Target>, bool),
        check_uipi: impl FnOnce(Target) -> Result<(), DeliveryError>,
        send_unicode: impl FnOnce(&str, Target, &dyn Fn() -> Result<(), DeliveryError>) -> Result<Delivery, DeliveryError>,
        send_clipboard: impl FnOnce(&str, Target, bool, &dyn Fn() -> Result<(), DeliveryError>) -> Result<Delivery, DeliveryError>,
    ) -> Result<Delivery, DeliveryError> {
        let (target, ready) = prepare_delivery(text, target, focus, check_uipi)?;

        // Tier 1: Direct verified edit in classic Win32 Edit or plain-text Unicode RichEdit.
        match super::multiline::try_deliver(text, target, &ready) {
            super::multiline::DirectResult::Confirmed => {
                super::clipboard_paste::record_paste_telemetry(super::PasteFlightTelemetry {
                    route: "direct_win32_edit",
                    restore_clipboard_enabled: restore_clipboard,
                    failure_code: "none",
                    ..Default::default()
                });
                return Ok(Delivery::Confirmed);
            }
            super::multiline::DirectResult::Failed(error) => {
                super::clipboard_paste::record_paste_telemetry(super::PasteFlightTelemetry {
                    route: "direct_win32_edit",
                    restore_clipboard_enabled: restore_clipboard,
                    failure_code: "direct_edit_failed",
                    ..Default::default()
                });
                return Err(error);
            }
            super::multiline::DirectResult::Unsupported => {}
        }

        // Tier 2 (default for modern apps): Instant delayed-render Ctrl+V paste with
        // receipt attribution and automatic clipboard snapshot/restore.
        if allow_ctrl_v {
            match send_clipboard(text, target, restore_clipboard, &ready) {
                Err(DeliveryError::NotSentKeepClipboard(_))
                    if !clipboard_recovery_pending() && can_send_unicode(text) =>
                {
                    // Clipboard held an unsnapshottable format (e.g. Office GDI/huge image)
                    // before anything was staged; fall back to direct Unicode typing so
                    // single-line dictation still lands without touching the clipboard.
                    let res = send_unicode(text, target, &ready);
                    super::clipboard_paste::record_paste_telemetry(super::PasteFlightTelemetry {
                        route: "unicode_fallback",
                        restore_clipboard_enabled: restore_clipboard,
                        failure_code: if res.is_ok() { "none" } else { "unicode_fallback_failed" },
                        ..Default::default()
                    });
                    return res;
                }
                other => return other,
            }
        }

        // Tier 3 (fallback when Ctrl+V is bound as the dictation hotkey): Single-line BMP
        // text via direct Unicode keystrokes so dictation still works without Ctrl+V.
        if can_send_unicode(text) {
            let res = send_unicode(text, target, &ready);
            super::clipboard_paste::record_paste_telemetry(super::PasteFlightTelemetry {
                route: "unicode_keystrokes",
                restore_clipboard_enabled: restore_clipboard,
                failure_code: if res.is_ok() { "none" } else { "unicode_send_failed" },
                ..Default::default()
            });
            return res;
        }
        Err("Automatic Ctrl+V is paused while Ctrl+V is your dictation shortcut. Your text is saved in Draftr.".into())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn paste_rich_html_with_transport(
        plain_text: &str,
        html_fragment: &str,
        target: Option<Target>,
        allow_ctrl_v: bool,
        restore_clipboard: bool,
        focus: &dyn Fn() -> (Option<Target>, bool),
        check_uipi: impl FnOnce(Target) -> Result<(), DeliveryError>,
        recovery_pending: impl FnOnce() -> bool,
        send_unicode: impl FnOnce(&str, Target, &dyn Fn() -> Result<(), DeliveryError>) -> Result<Delivery, DeliveryError>,
        send_rich_clipboard: impl FnOnce(&str, &str, Target, bool, &dyn Fn() -> Result<(), DeliveryError>) -> Result<Delivery, DeliveryError>,
    ) -> Result<Delivery, DeliveryError> {
        let (target, ready) = prepare_delivery(plain_text, target, focus, check_uipi)?;
        if !allow_ctrl_v {
            return Err(
                "Automatic Ctrl+V is paused while Ctrl+V is your dictation shortcut. Your text is saved in Draftr."
                    .into(),
            );
        }
        // Rich HTML must never be intercepted by `multiline::try_deliver` with plain text.
        match send_rich_clipboard(plain_text, html_fragment, target, restore_clipboard, &ready) {
            Err(DeliveryError::NotSentKeepClipboard(_))
                if !recovery_pending() && can_send_unicode(plain_text) =>
            {
                send_unicode(plain_text, target, &ready)
            }
            other => other,
        }
    }

    pub fn paste_rich_html_and_restore(
        plain_text: &str,
        html_fragment: &str,
        target: Option<Target>,
        allow_ctrl_v: bool,
        restore_clipboard: bool,
    ) -> Result<Delivery, DeliveryError> {
        let focus = || (capture_target(), modifiers_down());
        paste_rich_html_with_transport(
            plain_text,
            html_fragment,
            target,
            allow_ctrl_v,
            restore_clipboard,
            &focus,
            check_target_uipi,
            clipboard_recovery_pending,
            |text, target, ready| send_unicode_real(text, target, ready),
            |text, html, target, restore, ready| {
                super::clipboard_paste::paste_rich_html_and_restore(
                    text, html, target, restore, ready,
                )
            },
        )
    }

    #[allow(unused_imports)]
    pub(crate) use super::clipboard_paste::{
        autolearn_observer_gen_is_current, invalidate_autolearn_observers,
        is_autolearn_denylisted_exe,
    };
    #[cfg(test)]
    pub(crate) use super::clipboard_paste::current_autolearn_observer_gen;
    #[allow(unused_imports)]
    pub use super::clipboard_paste::spawn_post_paste_edit_observer;

    pub(crate) fn clipboard_recovery_pending() -> bool {
        super::clipboard_paste::has_pending()
    }

    pub(crate) type CommandClipboardSnapshot = super::clipboard_paste::CommandClipboardSnapshot;

    pub(crate) fn snapshot_clipboard_for_command(
        restore_clipboard: bool,
    ) -> Result<Option<CommandClipboardSnapshot>, String> {
        super::clipboard_paste::snapshot_for_command(restore_clipboard)
    }

    #[allow(dead_code)]
    pub(crate) fn restore_clipboard_after_command_checked(
        snapshot: Option<CommandClipboardSnapshot>,
        post_copy_seq: Option<u32>,
    ) -> Result<(), String> {
        super::clipboard_paste::restore_after_command(snapshot, post_copy_seq)
    }

    pub(crate) fn restore_delivery_clipboard(confirmed: bool) -> serde_json::Value {
        super::clipboard_paste::restore_pending(confirmed)
    }

    pub(crate) fn discard_delivery_clipboard(confirmed: bool) -> serde_json::Value {
        super::clipboard_paste::discard_pending(confirmed)
    }

    pub(crate) fn prewarm_clipboard() {
        super::clipboard_paste::prewarm_owner();
    }

    pub(crate) fn shutdown_clipboard() {
        super::clipboard_paste::shutdown();
    }

    pub(crate) fn read_clipboard_text_safely() -> Option<String> {
        super::clipboard_paste::read_clipboard_text_safely()
    }

    pub(crate) fn take_last_paste_telemetry() -> Option<super::PasteFlightTelemetry> {
        super::clipboard_paste::take_last_paste_telemetry()
    }

    pub(crate) fn is_escape_down() -> bool {
        down(0x1B)
    }

    #[test]
    fn modern_window_receives_single_line_dictation_without_classic_edit_control() {
        use windows_sys::w;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, WS_EX_NOACTIVATE, WS_POPUP, WS_VISIBLE,
        };
        struct TestWindow(HWND);
        impl Drop for TestWindow {
            fn drop(&mut self) {
                if !self.0.is_null() {
                    unsafe { DestroyWindow(self.0) };
                }
            }
        }
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE, w!("STATIC"), w!("Modern App Surface"),
                WS_POPUP | WS_VISIBLE, -30_000, -30_000, 320, 120,
                null_mut(), null_mut(), null_mut(), std::ptr::null(),
            )
        };
        assert!(!hwnd.is_null());
        let _guard = TestWindow(hwnd);
        let mut pid = 0;
        let thread = unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        // Non-self pid simulates an external modern app (Antigravity / VS Code / Craft Anything)
        // whose focused HWND is the top-level surface rather than a classic Win32 Edit control.
        let ext_pid = pid.wrapping_add(1);
        let external = Target { window: hwnd as isize, focus: hwnd as isize, thread, pid: ext_pid, focus_pid: ext_pid };

        // Default modern-app path: single-line dictation pastes instantaneously via Ctrl+V
        // (never visibly typing character-by-character).
        let pasted = std::cell::RefCell::new((String::new(), false));
        let focus = || (Some(external), false);
        let result = deliver_with_transport(
            "Hello from dictation. ",
            Some(external),
            true,
            true,
            &focus,
            |_| Ok(()),
            |_, _, _| panic!("Modern apps should use instant clipboard paste when Ctrl+V is allowed"),
            |text, target, restore, ready| {
                ready()?;
                assert_eq!(target, external);
                *pasted.borrow_mut() = (text.to_owned(), restore);
                Ok(Delivery::Confirmed)
            },
        );
        assert_eq!(result, Ok(Delivery::Confirmed));
        assert_eq!(*pasted.borrow(), ("Hello from dictation. ".to_owned(), true));

        // Fallback when Ctrl+V is bound as the dictation hotkey: single-line BMP still delivers via Unicode.
        let unicode_received = std::cell::RefCell::new(String::new());
        let fallback = deliver_with_transport(
            "Fallback when ctrl+v is hotkey. ",
            Some(external),
            false,
            true,
            &focus,
            |_| Ok(()),
            |text, target, ready| {
                ready()?;
                assert_eq!(target, external);
                *unicode_received.borrow_mut() = text.to_owned();
                Ok(Delivery::Sent)
            },
            |_, _, _, _| panic!("Must not send Ctrl+V when allow_ctrl_v is false"),
        );
        assert_eq!(fallback, Ok(Delivery::Sent));
        assert_eq!(unicode_received.borrow().as_str(), "Fallback when ctrl+v is hotkey. ");

        // Fallback when clipboard cannot be snapshotted (e.g. Office GDI/large image) before staging.
        let gdi_fallback_text = std::cell::RefCell::new(String::new());
        let gdi_fallback = deliver_with_transport(
            "Keep Office clipboard safe. ",
            Some(external),
            true,
            true,
            &focus,
            |_| Ok(()),
            |text, target, ready| {
                ready()?;
                assert_eq!(target, external);
                *gdi_fallback_text.borrow_mut() = text.to_owned();
                Ok(Delivery::Sent)
            },
            |_, _, _, _| Err(DeliveryError::NotSentKeepClipboard("Clipboard kept untouched.".into())),
        );
        assert_eq!(gdi_fallback, Ok(Delivery::Sent));
        assert_eq!(gdi_fallback_text.borrow().as_str(), "Keep Office clipboard safe. ");
    }

    #[test]
    fn multiline_and_emoji_dictation_routes_to_clipboard_paste_with_restore_flag() {
        use windows_sys::w;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, WS_EX_NOACTIVATE, WS_POPUP, WS_VISIBLE,
        };
        struct TestWindow(HWND);
        impl Drop for TestWindow {
            fn drop(&mut self) {
                if !self.0.is_null() {
                    unsafe { DestroyWindow(self.0) };
                }
            }
        }
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE, w!("STATIC"), w!("Modern App Multiline"),
                WS_POPUP | WS_VISIBLE, -30_000, -30_000, 320, 120,
                null_mut(), null_mut(), null_mut(), std::ptr::null(),
            )
        };
        assert!(!hwnd.is_null());
        let _guard = TestWindow(hwnd);
        let mut pid = 0;
        let thread = unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        let ext_pid = pid.wrapping_add(1);
        let external = Target { window: hwnd as isize, focus: hwnd as isize, thread, pid: ext_pid, focus_pid: ext_pid };
        let focus = || (Some(external), false);

        for sample in ["Shopping:\n- apples\n- milk", "Ship it 🚀", "col1\tcol2"] {
            let pasted = std::cell::RefCell::new((String::new(), false));
            let result = deliver_with_transport(
                sample,
                Some(external),
                true,
                true,
                &focus,
                |_| Ok(()),
                |_, _, _| panic!("Multiline or emoji text must use clipboard paste, not Unicode keystrokes"),
                |text, target, restore, ready| {
                    ready()?;
                    assert_eq!(target, external);
                    *pasted.borrow_mut() = (text.to_owned(), restore);
                    Ok(Delivery::Confirmed)
                },
            );
            assert_eq!(result, Ok(Delivery::Confirmed));
            assert_eq!(*pasted.borrow(), (sample.to_owned(), true));
        }

        // Focus switch blocks both Unicode and clipboard paste.
        let shifted = Target { window: external.window.wrapping_add(1), ..external };
        let lost_focus = || (Some(shifted), false);
        let blocked = deliver_with_transport(
            "Do not send",
            Some(external),
            true,
            true,
            &lost_focus,
            |_| Ok(()),
            |_, _, _| panic!("Must never send after focus changed"),
            |_, _, _, _| panic!("Must never paste after focus changed"),
        );
        assert!(matches!(blocked, Err(DeliveryError::NotSent(_))));

        // Ctrl+V hotkey pauses automatic Ctrl+V on multiline text.
        let paused = deliver_with_transport(
            "Line 1\nLine 2",
            Some(external),
            false,
            true,
            &focus,
            |_| Ok(()),
            |_, _, _| panic!("Multiline text cannot use Unicode typing"),
            |_, _, _, _| panic!("Ctrl+V must stay paused when Ctrl+V is the hotkey"),
        );
        assert!(matches!(paused, Err(DeliveryError::NotSent(_))));
    }

    #[test]
    fn uipi_elevated_target_detection_avoids_false_positives_and_fails_fast_before_delivery() {
        let target = Target {
            window: 100,
            pid: 4000,
            focus_pid: 4000,
            thread: 10,
            focus: 100,
        };
        let own_pid = 2000;

        // 1. Non-elevated target or unreadable/synthetic PID is never flagged as elevated.
        assert!(!is_uipi_blocked_target_with(Some(false), target, own_pid, |_| {
            (false, ProcessElevation::NonElevated)
        }));
        assert!(!is_uipi_blocked_target_with(Some(false), target, own_pid, |_| {
            (false, ProcessElevation::Unreadable)
        }));

        // 2. Elevated target or Taskmgr.exe is flagged ONLY when Draftr itself is non-elevated.
        assert!(is_uipi_blocked_target_with(Some(false), target, own_pid, |_| {
            (false, ProcessElevation::Elevated)
        }));
        assert!(is_uipi_blocked_target_with(Some(false), target, own_pid, |_| {
            (true, ProcessElevation::Unreadable)
        }));
        assert!(!is_uipi_blocked_target_with(Some(true), target, own_pid, |_| {
            (true, ProcessElevation::Elevated)
        }));
        assert!(!is_uipi_blocked_target_with(None, target, own_pid, |_| {
            (true, ProcessElevation::Elevated)
        }));

        // 3. Distinct child focus_pid (e.g., sandboxed WebView2 vs elevated child) is handled accurately.
        let split_target = Target { focus_pid: 4004, ..target };
        assert!(!is_uipi_blocked_target_with(
            Some(false),
            split_target,
            own_pid,
            |_| (false, ProcessElevation::NonElevated),
        ));
        assert!(is_uipi_blocked_target_with(
            Some(false),
            split_target,
            own_pid,
            |pid| (false, if pid == 4004 { ProcessElevation::Elevated } else { ProcessElevation::NonElevated }),
        ));

        // 4. Task Manager image name check is case-insensitive on the basename only.
        assert!(is_taskmgr_exe_path(std::path::Path::new(r"C:\Windows\System32\Taskmgr.exe")));
        assert!(is_taskmgr_exe_path(std::path::Path::new("taskmgr.exe")));
        assert!(!is_taskmgr_exe_path(std::path::Path::new(r"C:\Windows\System32\notepad.exe")));

        // 5. Real Win32 target fixtures are never falsely flagged as elevated.
        assert_eq!(check_target_uipi(Target::fixture()), Ok(()));
        assert_eq!(check_target_uipi(Target::our_fixture()), Ok(()));

        // 6. When UIPI-blocked, deliver_with_transport fails fast with NotSent before clipboard/SendInput.
        let focus = || (Some(target), false);
        let uipi_err = deliver_with_transport(
            "Do not touch clipboard",
            Some(target),
            true,
            true,
            &focus,
            |_| Err(DeliveryError::NotSent(ELEVATED_TARGET_ERROR.into())),
            |_, _, _| panic!("Must not call send_unicode when target is UIPI-blocked"),
            |_, _, _, _| panic!("Must not call send_clipboard when target is UIPI-blocked"),
        );
        assert_eq!(
            uipi_err,
            Err(DeliveryError::NotSent(ELEVATED_TARGET_ERROR.into()))
        );
    }

    #[test]
    fn closing_to_the_tray_hides_a_maximised_window_and_brings_it_back_maximised() {
        use windows_sys::Win32::Foundation::RECT;
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        struct TestWindow(HWND);
        impl Drop for TestWindow {
            fn drop(&mut self) {
                unsafe { DestroyWindow(self.0) };
            }
        }
        let rect = |h: HWND| unsafe {
            let mut r: RECT = std::mem::zeroed();
            GetWindowRect(h, &mut r);
            (r.left, r.top, r.right, r.bottom)
        };
        for maximised in [false, true] {
            // Fully transparent and click-through, so nothing appears on the desktop.
            let window = TestWindow(unsafe {
                CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE,
                    windows_sys::w!("STATIC"), windows_sys::w!("Draftr park test"),
                    WS_OVERLAPPEDWINDOW, 200, 150, 900, 600,
                    null_mut(), null_mut(), null_mut(), std::ptr::null(),
                )
            });
            let h = window.0;
            assert!(!h.is_null());
            unsafe {
                SetLayeredWindowAttributes(h, 0, 0, LWA_ALPHA);
                let mut place: WINDOWPLACEMENT = std::mem::zeroed();
                place.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
                GetWindowPlacement(h, &mut place);
                place.showCmd = if maximised { SW_SHOWMAXIMIZED } else { SW_SHOWNOACTIVATE } as u32;
                SetWindowPlacement(h, &place);
            }
            let before = rect(h);
            assert_eq!(unsafe { IsZoomed(h) } != 0, maximised);

            let parked = unsafe { park(h) };
            let hidden = rect(h);
            assert!(
                hidden.2 <= unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) },
                "maximised={maximised}: still on the desktop at {hidden:?}"
            );
            // Windows only paints, and so keeps the app running, while the window counts as shown.
            assert!(unsafe { IsWindowVisible(h) } != 0);

            unsafe { unpark(h, parked) };
            assert_eq!((rect(h), unsafe { IsZoomed(h) } != 0), (before, maximised));
            if maximised {
                unsafe { ShowWindow(h, SW_SHOWNOACTIVATE) };
                assert_eq!(rect(h), (200, 150, 1100, 750), "un-maximising must return to the old size and place");
            }
        }
    }

    /// Auto-reset event signaled when a second Draftr.exe launch asks the running instance to show its window.
    static SHOW_EVENT: std::sync::OnceLock<isize> = std::sync::OnceLock::new();

    /// Returns false when another copy is already running (and signals it to show its window).
    pub fn single_instance() -> bool {
        use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
        use windows_sys::Win32::System::Threading::{CreateEventW, CreateMutexW, OpenEventW, SetEvent, EVENT_MODIFY_STATE};
        let name = crate::storage::to_wide_null(crate::storage::SINGLE_INSTANCE_MUTEX_NAME);
        let show_name: Vec<u16> = "Local\\DraftrShowWindow\0".encode_utf16().collect();
        unsafe {
            let h = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
            if !h.is_null() && GetLastError() != ERROR_ALREADY_EXISTS {
                let ev = CreateEventW(std::ptr::null(), 0, 0, show_name.as_ptr());
                if !ev.is_null() {
                    let _ = SHOW_EVENT.set(ev as isize);
                }
                true
            } else {
                let ev = OpenEventW(EVENT_MODIFY_STATE, 0, show_name.as_ptr());
                if !ev.is_null() {
                    SetEvent(ev);
                    CloseHandle(ev);
                }
                false
            }
        }
    }

    /// Returns true once whenever another Draftr.exe launch asked to bring this window to the front.
    pub fn take_show_request() -> bool {
        use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
        use windows_sys::Win32::System::Threading::WaitForSingleObject;
        let Some(&ev) = SHOW_EVENT.get() else { return false };
        unsafe { WaitForSingleObject(ev as windows_sys::Win32::Foundation::HANDLE, 0) == WAIT_OBJECT_0 }
    }

    /// Where the window was before it was tucked away, so "Open Draftr" puts it back.
    static PARKED: std::sync::Mutex<Option<Parked>> = std::sync::Mutex::new(None);

    struct Parked {
        x: i32,
        y: i32,
        maximised: Option<windows_sys::Win32::UI::WindowsAndMessaging::WINDOWPLACEMENT>,
    }

    unsafe fn park(h: HWND) -> Parked {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let mut r: windows_sys::Win32::Foundation::RECT = std::mem::zeroed();
        GetWindowRect(h, &mut r);
        let maximised = (IsZoomed(h) != 0).then(|| {
            let mut place: WINDOWPLACEMENT = std::mem::zeroed();
            place.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
            GetWindowPlacement(h, &mut place);
            place
        });
        let parked = Parked { x: r.left, y: r.top, maximised };
        ShowWindow(h, SW_HIDE);
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        SetWindowLongPtrW(h, GWL_EXSTYLE, (ex | WS_EX_TOOLWINDOW as isize) & !(WS_EX_APPWINDOW as isize));
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let (mut w, mut height, mut keep_size) = (r.right - r.left, 0, SWP_NOSIZE);
        if let Some(place) = &parked.maximised {
            // Windows always puts a maximised window back on a monitor, so park it at its usual size.
            let usual = place.rcNormalPosition;
            (w, height, keep_size) = (usual.right - usual.left, usual.bottom - usual.top, 0);
            SetWindowLongPtrW(h, GWL_STYLE, GetWindowLongPtrW(h, GWL_STYLE) & !(WS_MAXIMIZE as isize));
        }
        SetWindowPos(h, std::ptr::null_mut(), vx - w - 200, vy, w, height, keep_size | SWP_NOZORDER | SWP_NOACTIVATE);
        ShowWindow(h, SW_SHOWNOACTIVATE);
        parked
    }

    unsafe fn unpark(h: HWND, parked: Parked) {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        ShowWindow(h, SW_HIDE);
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        SetWindowLongPtrW(h, GWL_EXSTYLE, ex & !(WS_EX_TOOLWINDOW as isize));
        if let Some(place) = parked.maximised {
            SetWindowPlacement(h, &place);
        } else {
            SetWindowPos(h, std::ptr::null_mut(), parked.x, parked.y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }

    /// "Hide" the main window (close → hide; Quit lives in the tray).
    ///
    /// A truly hidden window (SW_HIDE) stops getting paint messages, which froze the app's frame
    /// loop (measured: 2 frames in 3 s), and with it the floating pill and the tray icon. So the
    /// window is instead taken off the taskbar and Alt+Tab (tool-window style) and parked just
    /// outside every monitor, where it keeps running.
    pub fn hide_window(hwnd: isize) {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        if hwnd == 0 || is_parked() {
            return;
        }
        unsafe {
            let h = hwnd as HWND;
            if IsIconic(h) != 0 {
                ShowWindow(h, SW_RESTORE);
            }
            let parked = park(h);
            *PARKED.lock().unwrap() = Some(parked);
        }
    }

    /// Bring the window back where it was, on the taskbar, in front ("Open Draftr" in the tray).
    pub fn show_window(hwnd: isize) {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        if hwnd == 0 {
            return;
        }
        unsafe {
            let h = hwnd as HWND;
            // Showing or moving a window sends other Windows messages synchronously.
            let parked = PARKED.lock().unwrap().take();
            if let Some(parked) = parked {
                unpark(h, parked);
            }
            ShowWindow(h, if IsIconic(h) != 0 { SW_RESTORE } else { SW_SHOW });
            SetForegroundWindow(h);
        }
    }

    /// True while the window is tucked away by `hide_window`.
    pub fn is_parked() -> bool {
        PARKED.lock().unwrap().is_some()
    }

    pub fn window_visible(hwnd: isize) -> bool {
        use windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible;
        hwnd != 0 && unsafe { IsWindowVisible(hwnd as HWND) != 0 } && !is_parked()
    }

    /// Hides or reveals a top-level Draftr HWND from screen capture/sharing via
    /// Win32 `SetWindowDisplayAffinity` (`WDA_EXCLUDEFROMCAPTURE` / `WDA_NONE`).
    /// Gracefully returns `false` on older Windows builds or invalid handles.
    pub fn set_window_exclude_from_capture(hwnd: isize, exclude: bool) -> bool {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
        };
        if hwnd == 0 {
            return false;
        }
        let affinity = if exclude { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
        unsafe { SetWindowDisplayAffinity(hwnd as HWND, affinity) != 0 }
    }

    /// Returns `true` when `target` still refers to a live, visible, non-minimized external
    /// top-level window owned by the original `(thread, pid)` (guarding against recycled HWNDs).
    pub fn target_window_live_and_visible(target: Target) -> bool {
        if target.is_ours() || target.window == 0 {
            return false;
        }
        #[cfg(test)]
        if target == Target::fixture() {
            return true;
        }
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible,
        };
        unsafe {
            let h = target.window as HWND;
            if IsWindow(h) == 0 || IsIconic(h) != 0 || IsWindowVisible(h) == 0 {
                return false;
            }
            let mut pid = 0u32;
            let tid = GetWindowThreadProcessId(h, &mut pid);
            tid != 0 && tid == target.thread && pid == target.pid
        }
    }

    /// Restores foreground focus to an external target window only when it is still live,
    /// visible, non-minimized, and owned by the original `(thread, pid)`.
    pub fn restore_target_focus(target: Target) -> bool {
        use windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
        if !target_window_live_and_visible(target) {
            return false;
        }
        unsafe { SetForegroundWindow(target.window as HWND) != 0 }
    }

    /// Configures a focusable top-level Draftr popup window (e.g. Quick Snippet Launcher):
    /// keeps it off the taskbar (`WS_EX_TOOLWINDOW`), ensures `WS_EX_NOACTIVATE` is clear so
    /// keyboard search works, applies Win11 native rounded corners (`DWMWCP_ROUND`), and syncs
    /// screen-capture exclusion.
    pub fn configure_focusable_popup_window(title: &str, exclude_from_capture: bool) -> Option<isize> {
        use windows_sys::Win32::{
            Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE},
            System::Threading::GetCurrentThreadId,
            UI::WindowsAndMessaging::{
                FindWindowW, GetWindowLongPtrW, GetWindowThreadProcessId, SetWindowLongPtrW,
                GWL_EXSTYLE, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
            },
        };
        let wide: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
        unsafe {
            let hwnd = FindWindowW(std::ptr::null(), wide.as_ptr());
            let mut owner = 0u32;
            if hwnd.is_null()
                || GetWindowThreadProcessId(hwnd, &mut owner) != GetCurrentThreadId()
                || owner != std::process::id()
            {
                return None;
            }
            let old = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let desired = (old | (WS_EX_TOOLWINDOW as isize))
                & !((WS_EX_APPWINDOW | WS_EX_NOACTIVATE) as isize);
            if desired != old {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, desired);
            }
            let round: u32 = 2; // DWMWCP_ROUND
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                &round as *const u32 as *const std::ffi::c_void,
                std::mem::size_of::<u32>() as u32,
            );
            let _ = set_window_exclude_from_capture(hwnd as isize, exclude_from_capture);
            Some(hwnd as isize)
        }
    }

    pub fn activate_popup_window(hwnd: isize) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            IsWindow, SetForegroundWindow, ShowWindow, SW_SHOW,
        };
        if hwnd == 0 {
            return;
        }
        unsafe {
            let h = hwnd as HWND;
            if IsWindow(h) != 0 {
                ShowWindow(h, SW_SHOW);
                SetForegroundWindow(h);
            }
        }
    }

    pub fn hide_popup_window(hwnd: isize) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindow, ShowWindow, SW_HIDE};
        if hwnd == 0 {
            return;
        }
        unsafe {
            let h = hwnd as HWND;
            if IsWindow(h) != 0 {
                ShowWindow(h, SW_HIDE);
            }
        }
    }
}

#[cfg(windows)]
pub use imp::*;

#[cfg(target_os = "macos")]
mod imp {
    use super::{Assessment, Delivery, DeliveryError, Hotkey, Target};
    use crate::engine::Core;
    use std::sync::Arc;

    pub fn vk(_h: Hotkey) -> i32 {
        0
    }
    pub fn check_hotkey_for_slot(
        core: &Core,
        slot: crate::settings_bridge::HotkeySlot,
        choice: &str,
    ) -> Assessment {
        crate::macos::input::check_hotkey_for_slot(core, slot, choice)
    }
    pub fn save_hotkey_for_slot(
        core: &Core,
        slot: crate::settings_bridge::HotkeySlot,
        choice: &str,
        warning_acknowledged: bool,
    ) -> bool {
        crate::macos::input::save_hotkey_for_slot(core, slot, choice, warning_acknowledged)
    }
    pub fn clear_clean_hotkey(core: &Core) -> bool {
        crate::macos::input::clear_clean_hotkey(core)
    }
    #[cfg(test)]
    pub fn check_hotkey(core: &Core, choice: &str) -> Assessment {
        check_hotkey_for_slot(core, crate::settings_bridge::HotkeySlot::PlainDictation, choice)
    }
    #[cfg(test)]
    pub fn save_hotkey(core: &Core, choice: &str, warning_acknowledged: bool) -> bool {
        save_hotkey_for_slot(
            core,
            crate::settings_bridge::HotkeySlot::PlainDictation,
            choice,
            warning_acknowledged,
        )
    }
    pub fn capture_target() -> Option<Target> {
        crate::macos::paste::capture_target()
    }
    pub fn spawn_hotkey_thread(core: Arc<Core>) {
        crate::macos::input::spawn_hotkey_thread(core);
    }
    pub(crate) fn is_hwnd_uipi_blocked(_hwnd: isize) -> bool {
        false
    }
    pub(crate) fn is_foreign_private_clipboard_open_now() -> bool {
        false
    }
    pub(crate) fn is_escape_down() -> bool {
        crate::macos::input::is_escape_down()
    }
    pub(crate) fn read_clipboard_text_safely() -> Option<String> {
        arboard::Clipboard::new().ok().and_then(|mut cb| cb.get_text().ok())
    }
    #[allow(dead_code)]
    pub(crate) fn is_autolearn_denylisted_exe(exe_name: &str) -> bool {
        super::is_autolearn_denylisted_app_name(exe_name)
    }
    pub(crate) fn deliver_draft(
        text: &str,
        target: Option<Target>,
        allow_ctrl_v: bool,
        restore_clipboard: bool,
    ) -> Result<Delivery, DeliveryError> {
        crate::macos::paste::deliver_draft(text, target, allow_ctrl_v, restore_clipboard)
    }
    pub(crate) fn deliver_dictation(
        text: &str,
        target: Option<Target>,
        allow_ctrl_v: bool,
        restore_clipboard: bool,
    ) -> Result<Delivery, DeliveryError> {
        crate::macos::paste::deliver_dictation(text, target, allow_ctrl_v, restore_clipboard)
    }
    #[allow(dead_code)]
    pub(crate) fn delivery_status() -> serde_json::Value {
        crate::macos::paste::delivery_status()
    }
    pub(crate) fn clipboard_recovery_pending() -> bool {
        crate::macos::paste::clipboard_recovery_pending()
    }
    pub(crate) type CommandClipboardSnapshot = crate::macos::paste::CommandClipboardSnapshot;
    pub(crate) fn snapshot_clipboard_for_command(
        restore_clipboard: bool,
    ) -> Result<Option<CommandClipboardSnapshot>, String> {
        crate::macos::paste::snapshot_clipboard_for_command(restore_clipboard)
    }
    #[allow(dead_code)]
    pub(crate) fn restore_clipboard_after_command(
        snapshot: Option<CommandClipboardSnapshot>,
        post_copy_seq: Option<u32>,
    ) {
        let _ = crate::macos::paste::restore_clipboard_after_command_checked(snapshot, post_copy_seq);
    }
    #[allow(dead_code)]
    pub(crate) fn restore_clipboard_after_command_checked(
        snapshot: Option<CommandClipboardSnapshot>,
        post_copy_seq: Option<u32>,
    ) -> Result<(), String> {
        crate::macos::paste::restore_clipboard_after_command_checked(snapshot, post_copy_seq)
    }
    pub(crate) fn restore_delivery_clipboard(confirmed: bool) -> serde_json::Value {
        crate::macos::paste::restore_delivery_clipboard(confirmed)
    }
    pub(crate) fn discard_delivery_clipboard(confirmed: bool) -> serde_json::Value {
        crate::macos::paste::discard_delivery_clipboard(confirmed)
    }
    pub(crate) fn prewarm_clipboard() {}
    pub(crate) fn shutdown_clipboard() {}
    pub fn register_child_pid(pid: u32) {
        crate::macos::register_child_pid(pid);
    }
    pub fn unregister_child_pid(pid: u32) {
        crate::macos::unregister_child_pid(pid);
    }
    pub fn sweep_orphaned_children() {
        crate::macos::sweep_orphaned_children();
    }
    pub fn single_instance() -> bool {
        crate::macos::single_instance()
    }
    pub fn take_show_request() -> bool {
        crate::macos::take_show_request()
    }
    pub fn hide_window(_hwnd: isize) {}
    pub fn show_window(_hwnd: isize) {
        crate::macos::activate_app();
    }
    pub fn is_parked() -> bool {
        false
    }
    pub fn window_visible(_hwnd: isize) -> bool {
        true
    }
    #[allow(dead_code)]
    pub fn set_window_exclude_from_capture(_hwnd: isize, _exclude: bool) -> bool {
        false
    }
    #[allow(dead_code)]
    pub fn target_window_live_and_visible(target: Target) -> bool {
        !target.is_ours() && target.window != 0
    }
    #[allow(dead_code)]
    pub fn restore_target_focus(_target: Target) -> bool {
        false
    }
    #[allow(dead_code)]
    pub fn configure_focusable_popup_window(_title: &str, _exclude_from_capture: bool) -> Option<isize> {
        None
    }
    #[allow(dead_code)]
    pub fn activate_popup_window(_hwnd: isize) {}
    #[allow(dead_code)]
    pub fn hide_popup_window(_hwnd: isize) {}
    pub(crate) fn show_quit_error(_hwnd: isize) {}
    #[allow(dead_code)]
    pub fn paste_rich_html_and_restore(
        plain_text: &str,
        html_fragment: &str,
        target: Option<Target>,
        allow_ctrl_v: bool,
        restore_clipboard: bool,
    ) -> Result<Delivery, DeliveryError> {
        crate::macos::paste::paste_rich_html_and_restore(
            plain_text,
            html_fragment,
            target,
            allow_ctrl_v,
            restore_clipboard,
        )
    }
    #[allow(dead_code)]
    pub(crate) fn take_last_paste_telemetry() -> Option<super::PasteFlightTelemetry> {
        None
    }
    static AUTOLEARN_OBSERVER_GEN: std::sync::atomic::AtomicU64 =
        std::sync::atomic::AtomicU64::new(1);

    #[allow(dead_code)]
    pub(crate) fn invalidate_autolearn_observers() -> u64 {
        AUTOLEARN_OBSERVER_GEN.fetch_add(1, std::sync::atomic::Ordering::AcqRel) + 1
    }
    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn current_autolearn_observer_gen() -> u64 {
        AUTOLEARN_OBSERVER_GEN.load(std::sync::atomic::Ordering::Acquire)
    }
    #[allow(dead_code)]
    pub(crate) fn autolearn_observer_gen_is_current(gen: u64) -> bool {
        gen == AUTOLEARN_OBSERVER_GEN.load(std::sync::atomic::Ordering::Acquire)
    }
    #[allow(dead_code)]
    pub fn spawn_post_paste_edit_observer<F>(
        _target: Target,
        _pasted_text: String,
        _existing_entries: Vec<crate::dictionary::DictionaryEntry>,
        _on_candidates: F,
    ) where
        F: FnOnce(u64, Vec<(String, String)>) + Send + 'static,
    {
    }
}

#[cfg(target_os = "macos")]
pub use imp::*;

#[cfg(not(any(windows, target_os = "macos")))]
mod imp {
    use super::{Assessment, Delivery, DeliveryError, Hotkey, Target};
    use crate::engine::Core;
    use std::sync::Arc;
    pub fn vk(_h: Hotkey) -> i32 {
        0
    }
    pub fn check_hotkey_for_slot(
        _core: &Core,
        _slot: crate::settings_bridge::HotkeySlot,
        _choice: &str,
    ) -> Assessment {
        ("blocked", "Hotkeys only work on Windows and macOS.")
    }
    pub fn save_hotkey_for_slot(
        _core: &Core,
        _slot: crate::settings_bridge::HotkeySlot,
        _choice: &str,
        _warning_acknowledged: bool,
    ) -> bool {
        false
    }
    pub fn clear_clean_hotkey(_core: &Core) -> bool {
        false
    }
    #[cfg(test)]
    pub fn check_hotkey(core: &Core, choice: &str) -> Assessment {
        check_hotkey_for_slot(core, crate::settings_bridge::HotkeySlot::PlainDictation, choice)
    }
    #[cfg(test)]
    pub fn save_hotkey(core: &Core, choice: &str, warning_acknowledged: bool) -> bool {
        save_hotkey_for_slot(
            core,
            crate::settings_bridge::HotkeySlot::PlainDictation,
            choice,
            warning_acknowledged,
        )
    }
    pub fn capture_target() -> Option<Target> {
        None
    }
    pub fn spawn_hotkey_thread(_core: Arc<Core>) {}
    pub(crate) fn deliver_draft(_text: &str, _target: Option<Target>, _allow_ctrl_v: bool, _restore_clipboard: bool) -> Result<Delivery, DeliveryError> {
        Err("typing into other apps only works on Windows and macOS".into())
    }
    pub(crate) fn deliver_dictation(text: &str, target: Option<Target>, allow_ctrl_v: bool, restore_clipboard: bool) -> Result<Delivery, DeliveryError> {
        deliver_draft(text, target, allow_ctrl_v, restore_clipboard)
    }
    pub(crate) fn clipboard_recovery_pending() -> bool {
        false
    }
    pub(crate) type CommandClipboardSnapshot = ();
    pub(crate) fn snapshot_clipboard_for_command(
        _restore_clipboard: bool,
    ) -> Result<Option<CommandClipboardSnapshot>, String> {
        Ok(None)
    }
    #[allow(dead_code)]
    pub(crate) fn restore_clipboard_after_command_checked(
        _snapshot: Option<CommandClipboardSnapshot>,
        _post_copy_seq: Option<u32>,
    ) -> Result<(), String> {
        Ok(())
    }
    pub(crate) fn restore_delivery_clipboard(_confirmed: bool) -> serde_json::Value {
        serde_json::json!({ "status": "retained", "message": "No clipboard recovery is pending." })
    }
    pub(crate) fn discard_delivery_clipboard(_confirmed: bool) -> serde_json::Value {
        serde_json::json!({ "status": "retained", "message": "No clipboard recovery is pending." })
    }
    pub(crate) fn prewarm_clipboard() {}
    pub(crate) fn shutdown_clipboard() {}
    pub(crate) fn read_clipboard_text_safely() -> Option<String> {
        None
    }
    pub(crate) fn is_escape_down() -> bool {
        false
    }
    pub(crate) fn is_hwnd_uipi_blocked(_hwnd: isize) -> bool {
        false
    }
    pub(crate) fn is_foreign_private_clipboard_open_now() -> bool {
        false
    }
    pub fn single_instance() -> bool {
        true
    }
    pub fn take_show_request() -> bool {
        false
    }
    pub fn hide_window(_hwnd: isize) {}
    pub fn show_window(_hwnd: isize) {}
    pub fn is_parked() -> bool {
        false
    }
    pub fn window_visible(_hwnd: isize) -> bool {
        true
    }
    #[allow(dead_code)]
    pub fn set_window_exclude_from_capture(_hwnd: isize, _exclude: bool) -> bool {
        false
    }
    #[allow(dead_code)]
    pub fn target_window_live_and_visible(target: Target) -> bool {
        !target.is_ours() && target.window != 0
    }
    #[allow(dead_code)]
    pub fn restore_target_focus(_target: Target) -> bool {
        false
    }
    #[allow(dead_code)]
    pub fn configure_focusable_popup_window(_title: &str, _exclude_from_capture: bool) -> Option<isize> {
        None
    }
    #[allow(dead_code)]
    pub fn activate_popup_window(_hwnd: isize) {}
    #[allow(dead_code)]
    pub fn hide_popup_window(_hwnd: isize) {}
    pub(crate) fn show_quit_error(_hwnd: isize) {}
    #[allow(dead_code)]
    pub fn paste_rich_html_and_restore(
        _plain_text: &str,
        _html_fragment: &str,
        _target: Option<Target>,
        _allow_ctrl_v: bool,
        _restore_clipboard: bool,
    ) -> Result<Delivery, DeliveryError> {
        Err("typing into other apps only works on Windows and macOS".into())
    }
    #[allow(dead_code)]
    pub(crate) fn is_autolearn_denylisted_exe(exe_name: &str) -> bool {
        super::is_autolearn_denylisted_app_name(exe_name)
    }
    #[allow(dead_code)]
    pub(crate) fn take_last_paste_telemetry() -> Option<super::PasteFlightTelemetry> {
        None
    }
    static AUTOLEARN_OBSERVER_GEN: std::sync::atomic::AtomicU64 =
        std::sync::atomic::AtomicU64::new(1);

    #[allow(dead_code)]
    pub(crate) fn invalidate_autolearn_observers() -> u64 {
        AUTOLEARN_OBSERVER_GEN.fetch_add(1, std::sync::atomic::Ordering::AcqRel) + 1
    }
    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn current_autolearn_observer_gen() -> u64 {
        AUTOLEARN_OBSERVER_GEN.load(std::sync::atomic::Ordering::Acquire)
    }
    #[allow(dead_code)]
    pub(crate) fn autolearn_observer_gen_is_current(gen: u64) -> bool {
        gen == AUTOLEARN_OBSERVER_GEN.load(std::sync::atomic::Ordering::Acquire)
    }
    #[allow(dead_code)]
    pub fn spawn_post_paste_edit_observer<F>(
        _target: Target,
        _pasted_text: String,
        _existing_entries: Vec<crate::dictionary::DictionaryEntry>,
        _on_candidates: F,
    ) where
        F: FnOnce(u64, Vec<(String, String)>) + Send + 'static,
    {
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
pub use imp::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    #[ignore = "opens the clipboard to check its generation without reading or writing its contents"]
    fn stale_clipboard_sequence_is_never_written() {
        let current = clipboard_sequence().expect("Windows clipboard sequence is available");
        assert!(!copy_if_clipboard_unchanged("Must stay out of the clipboard.", Some(current.wrapping_sub(1))));
        assert_eq!(clipboard_sequence(), Some(current));
    }

    #[test]
    fn keyboard_combinations_match_the_existing_picker() {
        assert_eq!(binding("ctrl+shift+f8"), Some(Binding::Registered { modifiers: 6, key: 0x77 }));
        assert_eq!(binding("alt+shift+arrow_left"), Some(Binding::Registered { modifiers: 5, key: 0x25 }));
        assert_eq!(binding("f24"), Some(Binding::Registered { modifiers: 0, key: 0x87 }));
        assert_eq!(binding("pause"), Some(Binding::Legacy(Hotkey::Pause)));
        for invalid in ["f12", "f01", "f+1", "+f8", "shift+ctrl+f8", "ctrl+ctrl+f8",
            "ctrl+a+f8", "win+a", "alt+f4", "ctrl+alt+delete", "a", "alt+F8"] {
            assert!(binding(invalid).is_none(), "accepted {invalid}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn fixture_respects_capture_and_requires_warning_confirmation() {
        use std::sync::atomic::Ordering;
        let (core, _) = crate::engine::Core::new(crate::storage::Settings::default(), true);
        assert!(!save_hotkey(&core, "ctrl+shift+f8", false));
        core.capture_paused.store(true, Ordering::Release);
        assert_eq!(check_hotkey(&core, "ctrl+1").0, "warning");
        assert!(!save_hotkey(&core, "ctrl+1", false));
        assert!(save_hotkey(&core, "ctrl+1", true));
        assert_eq!(core.settings.lock().unwrap().registered_hotkey.as_deref(), Some("ctrl+1"));
        assert!(save_hotkey(&core, "pause", false));
        let settings = core.settings.lock().unwrap();
        assert_eq!(settings.hotkey, Hotkey::Pause);
        assert_eq!(settings.registered_hotkey, None);
    }

    #[test]
    fn only_the_original_window_and_focused_control_can_receive_text() {
        let target = Target::fixture();
        assert!(admit_delivery(target, Some(target), false).is_ok());
        assert!(admit_delivery(target, Some(target), true).is_err());
        assert!(admit_delivery(target, None, false).is_err());
        for changed in [Target { focus: 43, ..target }, Target { window: 13, ..target },
            Target { pid: target.pid.wrapping_add(1), ..target }, Target { thread: 16, ..target }] {
            assert!(admit_delivery(target, Some(changed), false).is_err());
        }
        let own = Target { pid: std::process::id(), ..target };
        assert!(admit_delivery(own, Some(own), false).is_err());
    }

    #[test]
    fn command_mode_hotkey_guards_ctrl_c_and_other_key_polling() {
        // Primary registered hotkey "ctrl+c" (any case) disables Command Mode activation.
        assert_eq!(
            resolve_command_hotkey(Some(Hotkey::RightShift), Hotkey::RightCtrl, Some("ctrl+c"), None),
            None
        );
        assert_eq!(
            resolve_command_hotkey(Some(Hotkey::RightShift), Hotkey::RightCtrl, Some("Ctrl+C"), None),
            None
        );
        assert_eq!(
            resolve_command_hotkey(Some(Hotkey::RightShift), Hotkey::RightCtrl, Some("ctrl+shift+f8"), None),
            Some(Hotkey::RightShift)
        );
        // Same key as primary legacy hotkey is still refused.
        assert_eq!(
            resolve_command_hotkey(Some(Hotkey::RightCtrl), Hotkey::RightCtrl, None, None),
            None
        );
        // Poll other_keys in cmd_st ONLY while !announced && !injecting_copy.
        assert!(should_poll_cmd_other_keys(false, false));
        assert!(!should_poll_cmd_other_keys(true, false));
        assert!(!should_poll_cmd_other_keys(false, true));
        assert!(!should_poll_cmd_other_keys(true, true));

        // 3-way hotkey conflict resolution between primary, Command Mode, and Screen Assistant.
        assert_eq!(
            resolve_assistant_hotkey(
                Some(Hotkey::Pause),
                Some(Hotkey::RightShift),
                Hotkey::RightCtrl,
                None,
                None
            ),
            Some(Hotkey::Pause)
        );
        assert_eq!(
            resolve_assistant_hotkey(
                Some(Hotkey::RightCtrl),
                Some(Hotkey::RightShift),
                Hotkey::RightCtrl,
                None,
                None
            ),
            None
        );
        assert_eq!(
            resolve_assistant_hotkey(
                Some(Hotkey::RightShift),
                Some(Hotkey::RightShift),
                Hotkey::RightCtrl,
                None,
                None
            ),
            None
        );
        assert_eq!(
            resolve_assistant_hotkey(
                Some(Hotkey::RightCtrl),
                Some(Hotkey::RightShift),
                Hotkey::RightCtrl,
                Some("ctrl+alt+a"),
                None
            ),
            Some(Hotkey::RightCtrl)
        );
    }

    #[test]
    fn dictation_only_suppresses_secondary_hotkeys_without_erasing_saved_fields() {
        let mut settings = crate::storage::Settings {
            hotkey: Hotkey::RightCtrl,
            command_hotkey: Some(Hotkey::RightShift),
            assistant_hotkey: Some(Hotkey::Pause),
            dictation_only: true,
            ..crate::storage::Settings::default()
        };

        assert_eq!(
            resolve_command_hotkey(
                settings.effective_command_hotkey(),
                settings.hotkey,
                settings.registered_hotkey.as_deref(),
                settings.clean_hotkey.as_deref(),
            ),
            None
        );
        assert_eq!(
            resolve_assistant_hotkey(
                settings.effective_assistant_hotkey(),
                settings.effective_command_hotkey(),
                settings.hotkey,
                settings.registered_hotkey.as_deref(),
                settings.clean_hotkey.as_deref(),
            ),
            None
        );
        assert_eq!(settings.command_hotkey, Some(Hotkey::RightShift));
        assert_eq!(settings.assistant_hotkey, Some(Hotkey::Pause));

        settings.dictation_only = false;
        assert_eq!(
            resolve_command_hotkey(
                settings.effective_command_hotkey(),
                settings.hotkey,
                settings.registered_hotkey.as_deref(),
                settings.clean_hotkey.as_deref(),
            ),
            Some(Hotkey::RightShift)
        );
        assert_eq!(
            resolve_assistant_hotkey(
                settings.effective_assistant_hotkey(),
                settings.effective_command_hotkey(),
                settings.hotkey,
                settings.registered_hotkey.as_deref(),
                settings.clean_hotkey.as_deref(),
            ),
            Some(Hotkey::Pause)
        );
    }

    #[cfg(windows)]
    #[test]
    fn browser_tone_title_reads_window_title_transiently_and_handles_empty_or_stale() {
        use windows_sys::w;
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, GetWindowThreadProcessId, WS_EX_NOACTIVATE, WS_POPUP,
        };
        struct TestWindow(HWND);
        impl Drop for TestWindow {
            fn drop(&mut self) {
                if !self.0.is_null() {
                    unsafe { DestroyWindow(self.0) };
                }
            }
        }
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!("Inbox - Gmail - Google Chrome"),
                WS_POPUP,
                -30_000,
                -30_000,
                120,
                40,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        assert!(!hwnd.is_null());
        let _guard = TestWindow(hwnd);
        let mut pid = 0;
        let thread = unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        let target = Target {
            window: hwnd as isize,
            pid,
            focus_pid: pid,
            thread,
            focus: hwnd as isize,
        };
        assert_eq!(
            target.browser_tone_title().as_deref(),
            Some("Inbox - Gmail - Google Chrome")
        );

        // Stale PID (reused HWND) returns None.
        let stale = Target { pid: pid.wrapping_add(1), ..target };
        assert_eq!(stale.browser_tone_title(), None);

        // Empty title window returns None.
        let empty_hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                -30_000,
                -30_000,
                120,
                40,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        assert!(!empty_hwnd.is_null());
        let _empty_guard = TestWindow(empty_hwnd);
        let mut empty_pid = 0;
        let empty_thread = unsafe { GetWindowThreadProcessId(empty_hwnd, &mut empty_pid) };
        let empty_target = Target {
            window: empty_hwnd as isize,
            pid: empty_pid,
            focus_pid: empty_pid,
            thread: empty_thread,
            focus: empty_hwnd as isize,
        };
        assert_eq!(empty_target.browser_tone_title(), None);
    }

    #[test]
    fn mouse_button_bindings_parse_label_and_warn_ergonomically() {
        assert_eq!(mouse_button_binding("mouse_back"), Some(VK_XBUTTON1));
        assert_eq!(mouse_button_binding("mouse_forward"), Some(VK_XBUTTON2));
        assert_eq!(mouse_button_binding("mouse_middle"), Some(VK_MBUTTON));
        assert_eq!(mouse_button_binding("mouse_left"), None);
        assert_eq!(mouse_button_binding("mouse_right"), None);

        assert_eq!(binding("mouse_back"), Some(Binding::MouseButton(0x05)));
        assert_eq!(binding("mouse_forward"), Some(Binding::MouseButton(0x06)));
        assert_eq!(binding("mouse_middle"), Some(Binding::MouseButton(0x04)));

        assert_eq!(hotkey_label("mouse_back"), "Mouse Back");
        assert_eq!(hotkey_label("mouse_forward"), "Mouse Forward");
        assert_eq!(hotkey_label("mouse_middle"), "Mouse Middle");
        assert_eq!(hotkey_label("ctrl+shift+f8"), "Ctrl + Shift + F8");
        assert_eq!(hotkey_label("controller_left_bumper"), "Controller Left Bumper");

        for id in ["mouse_back", "mouse_forward", "mouse_middle"] {
            let parsed = binding(id).unwrap();
            let (level, msg) = usage_check(id, parsed);
            assert_eq!(level, "warning");
            assert!(msg.contains("mouse button"), "unexpected message: {msg}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn mouse_button_hotkey_saves_with_warning_acknowledgement() {
        use std::sync::atomic::Ordering;
        let (core, _) = crate::engine::Core::new(crate::storage::Settings::default(), true);
        core.capture_paused.store(true, Ordering::Release);
        assert_eq!(check_hotkey(&core, "mouse_back").0, "warning");
        assert!(!save_hotkey(&core, "mouse_back", false));
        assert!(save_hotkey(&core, "mouse_back", true));
        assert_eq!(
            core.settings.lock().unwrap().registered_hotkey.as_deref(),
            Some("mouse_back")
        );
        assert!(save_hotkey(&core, "mouse_forward", true));
        assert_eq!(
            core.settings.lock().unwrap().registered_hotkey.as_deref(),
            Some("mouse_forward")
        );
        assert!(save_hotkey(&core, "mouse_middle", true));
        assert_eq!(
            core.settings.lock().unwrap().registered_hotkey.as_deref(),
            Some("mouse_middle")
        );
    }

    #[cfg(windows)]
    #[test]
    fn exclude_from_capture_handles_zero_and_toggles_on_test_window() {
        use windows_sys::w;
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, GetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE,
            WDA_NONE, WS_EX_NOACTIVATE, WS_POPUP,
        };
        assert!(!set_window_exclude_from_capture(0, true));
        assert!(!set_window_exclude_from_capture(0, false));

        struct TestWindow(HWND);
        impl Drop for TestWindow {
            fn drop(&mut self) {
                if !self.0.is_null() {
                    unsafe { DestroyWindow(self.0) };
                }
            }
        }
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!("Draftr Display Affinity Test"),
                WS_POPUP,
                -30_000,
                -30_000,
                120,
                40,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        assert!(!hwnd.is_null());
        let _guard = TestWindow(hwnd);
        if set_window_exclude_from_capture(hwnd as isize, true) {
            let mut affinity = 0u32;
            assert_ne!(unsafe { GetWindowDisplayAffinity(hwnd, &mut affinity) }, 0);
            assert_eq!(affinity, WDA_EXCLUDEFROMCAPTURE);

            assert!(set_window_exclude_from_capture(hwnd as isize, false));
            assert_ne!(unsafe { GetWindowDisplayAffinity(hwnd, &mut affinity) }, 0);
            assert_eq!(affinity, WDA_NONE);
        }
    }

    #[cfg(windows)]
    #[test]
    fn paste_rich_html_not_sent_keep_clipboard_falls_back_to_send_unicode() {
        use windows_sys::w;
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, GetWindowThreadProcessId, ES_AUTOHSCROLL,
            ES_MULTILINE, WS_EX_NOACTIVATE, WS_POPUP,
        };
        struct TestWindow(HWND);
        impl Drop for TestWindow {
            fn drop(&mut self) {
                if !self.0.is_null() {
                    unsafe { DestroyWindow(self.0) };
                }
            }
        }
        // Classic Edit control ensures we prove `multiline::try_deliver` does NOT intercept RichHtml.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE,
                w!("Edit"),
                w!(""),
                WS_POPUP | (ES_MULTILINE | ES_AUTOHSCROLL) as u32,
                -30_000,
                -30_000,
                320,
                120,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        assert!(!hwnd.is_null());
        let _guard = TestWindow(hwnd);
        let mut pid = 0;
        let thread = unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        let ext_pid = pid.wrapping_add(1);
        let external = Target {
            window: hwnd as isize,
            focus: hwnd as isize,
            thread,
            pid: ext_pid,
            focus_pid: ext_pid,
        };
        let focus = || (Some(external), false);

        // 1. When allow_ctrl_v == true, RichHtml routes to send_rich_clipboard (never multiline::try_deliver).
        let rich_called = std::cell::Cell::new(false);
        let ok = imp::paste_rich_html_with_transport(
            "Bold text",
            "<strong>Bold</strong> text",
            Some(external),
            true,
            true,
            &focus,
            |_| Ok(()),
            || false,
            |_, _, _| panic!("must not call send_unicode on rich clipboard success"),
            |plain, html, target, restore, ready| {
                ready()?;
                assert_eq!(plain, "Bold text");
                assert_eq!(html, "<strong>Bold</strong> text");
                assert_eq!(target, external);
                assert!(restore);
                rich_called.set(true);
                Ok(Delivery::Confirmed)
            },
        );
        assert_eq!(ok, Ok(Delivery::Confirmed));
        assert!(rich_called.get());

        // 2. NotSentKeepClipboard falls back to send_unicode when !recovery_pending() && can_send_unicode().
        let unicode_received = std::cell::RefCell::new(String::new());
        let fallback_ok = imp::paste_rich_html_with_transport(
            "Bold text",
            "<strong>Bold</strong> text",
            Some(external),
            true,
            true,
            &focus,
            |_| Ok(()),
            || false,
            |text, target, ready| {
                ready()?;
                assert_eq!(target, external);
                *unicode_received.borrow_mut() = text.to_owned();
                Ok(Delivery::Sent)
            },
            |_, _, _, _, _| {
                Err(DeliveryError::NotSentKeepClipboard(
                    "Clipboard kept untouched.".into(),
                ))
            },
        );
        assert_eq!(fallback_ok, Ok(Delivery::Sent));
        assert_eq!(unicode_received.borrow().as_str(), "Bold text");

        // 3. Recovery pending blocks send_unicode fallback and preserves NotSentKeepClipboard.
        let blocked_pending = imp::paste_rich_html_with_transport(
            "Bold text",
            "<strong>Bold</strong> text",
            Some(external),
            true,
            true,
            &focus,
            |_| Ok(()),
            || true,
            |_, _, _| panic!("must not call send_unicode when clipboard recovery is pending"),
            |_, _, _, _, _| {
                Err(DeliveryError::NotSentKeepClipboard(
                    "Clipboard kept untouched.".into(),
                ))
            },
        );
        assert!(matches!(
            blocked_pending,
            Err(DeliveryError::NotSentKeepClipboard(_))
        ));

        // 4. Non-BMP / multiline text blocks send_unicode fallback and preserves NotSentKeepClipboard.
        for non_unicode in ["Line 1\nLine 2", "Ship 🚀"] {
            let blocked_text = imp::paste_rich_html_with_transport(
                non_unicode,
                "<p>Rich</p>",
                Some(external),
                true,
                true,
                &focus,
                |_| Ok(()),
                || false,
                |_, _, _| panic!("must not call send_unicode when can_send_unicode is false"),
                |_, _, _, _, _| {
                    Err(DeliveryError::NotSentKeepClipboard(
                        "Clipboard kept untouched.".into(),
                    ))
                },
            );
            assert!(matches!(
                blocked_text,
                Err(DeliveryError::NotSentKeepClipboard(_))
            ));
        }

        // 5. allow_ctrl_v == false returns paused error without touching clipboard or unicode.
        let paused = imp::paste_rich_html_with_transport(
            "Bold text",
            "<strong>Bold</strong> text",
            Some(external),
            false,
            true,
            &focus,
            |_| Ok(()),
            || false,
            |_, _, _| panic!("must not send unicode when allow_ctrl_v is false"),
            |_, _, _, _, _| panic!("must not paste when allow_ctrl_v is false"),
        );
        assert!(matches!(paused, Err(DeliveryError::NotSent(_))));
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn slot_hotkey_conflict_rejection_never_overwrites_other_slots() {
        use crate::settings_bridge::HotkeySlot;
        use std::sync::atomic::Ordering;

        let initial = crate::storage::Settings {
            hotkey: Hotkey::RightCtrl,
            registered_hotkey: None,
            clean_hotkey: Some("ctrl+shift+f8".into()),
            command_hotkey: Some(Hotkey::Pause),
            assistant_hotkey: Some(Hotkey::ScrollLock),
            ..crate::storage::Settings::default()
        };
        let (core, _) = crate::engine::Core::new(initial, true);
        core.capture_paused.store(true, Ordering::Release);

        // Retired clean_hotkey no longer blocks PlainDictation, while CommandMode and ScreenAssistant still do.
        let (clean_level, _clean_msg) = check_hotkey_for_slot(&core, HotkeySlot::PlainDictation, "ctrl+shift+f8");
        assert_ne!(clean_level, "blocked", "retired clean_hotkey must not block PlainDictation");
        for (choice, role_hint) in [
            ("pause", "Command Mode"),
            ("scroll_lock", "Screen Assistant"),
        ] {
            let (level, msg) = check_hotkey_for_slot(&core, HotkeySlot::PlainDictation, choice);
            assert_eq!(level, "blocked", "choice={choice} msg={msg}");
            assert!(msg.contains(role_hint), "choice={choice} msg={msg}");
            assert!(!save_hotkey_for_slot(&core, HotkeySlot::PlainDictation, choice, true));
        }
        {
            let s = core.settings.lock().unwrap();
            assert_eq!(s.hotkey, Hotkey::RightCtrl);
            assert_eq!(s.registered_hotkey, None);
            assert_eq!(s.clean_hotkey.as_deref(), Some("ctrl+shift+f8"));
            assert_eq!(s.command_hotkey, Some(Hotkey::Pause));
            assert_eq!(s.assistant_hotkey, Some(Hotkey::ScrollLock));
        }

        // CleanDictation rejects PlainDictation, CommandMode, and ScreenAssistant without overwriting.
        for (choice, role_hint) in [
            ("ctrl_r", "Dictate & Paste"),
            ("pause", "Command Mode"),
            ("scroll_lock", "Screen Assistant"),
        ] {
            let (level, msg) = check_hotkey_for_slot(&core, HotkeySlot::CleanDictation, choice);
            assert_eq!(level, "blocked", "choice={choice} msg={msg}");
            assert!(msg.contains(role_hint), "choice={choice} msg={msg}");
            assert!(!save_hotkey_for_slot(&core, HotkeySlot::CleanDictation, choice, true));
        }
        {
            let s = core.settings.lock().unwrap();
            assert_eq!(s.clean_hotkey.as_deref(), Some("ctrl+shift+f8"));
            assert_eq!(s.command_hotkey, Some(Hotkey::Pause));
            assert_eq!(s.assistant_hotkey, Some(Hotkey::ScrollLock));
        }

        // CleanDictation accepts a free shortcut without modifying any other slot.
        assert_eq!(check_hotkey_for_slot(&core, HotkeySlot::CleanDictation, "ctrl+shift+f9").0, "clear");
        assert!(save_hotkey_for_slot(&core, HotkeySlot::CleanDictation, "ctrl+shift+f9", false));
        {
            let s = core.settings.lock().unwrap();
            assert_eq!(s.hotkey, Hotkey::RightCtrl);
            assert_eq!(s.registered_hotkey, None);
            assert_eq!(s.clean_hotkey.as_deref(), Some("ctrl+shift+f9"));
            assert_eq!(s.command_hotkey, Some(Hotkey::Pause));
            assert_eq!(s.assistant_hotkey, Some(Hotkey::ScrollLock));
        }

        // CommandMode & ScreenAssistant reject collisions with active slots (PlainDictation / each other),
        // ignore retired clean_hotkey, and accept free legacy keys without overwriting any other slot.
        assert_eq!(check_hotkey_for_slot(&core, HotkeySlot::CommandMode, "ctrl_r").0, "blocked");
        assert!(!save_hotkey_for_slot(&core, HotkeySlot::CommandMode, "ctrl_r", true));
        assert_eq!(check_hotkey_for_slot(&core, HotkeySlot::CommandMode, "scroll_lock").0, "blocked");
        assert!(!save_hotkey_for_slot(&core, HotkeySlot::CommandMode, "scroll_lock", true));
        assert!(save_hotkey_for_slot(&core, HotkeySlot::CleanDictation, "shift_r", false));
        assert_eq!(check_hotkey_for_slot(&core, HotkeySlot::CommandMode, "shift_r").0, "clear");
        assert_eq!(check_hotkey_for_slot(&core, HotkeySlot::ScreenAssistant, "shift_r").0, "clear");
        assert_eq!(check_hotkey_for_slot(&core, HotkeySlot::CommandMode, "alt_r").0, "clear");
        assert!(save_hotkey_for_slot(&core, HotkeySlot::CommandMode, "alt_r", false));
        {
            let s = core.settings.lock().unwrap();
            assert_eq!(s.command_hotkey, Some(Hotkey::RightAlt));
            assert_eq!(s.clean_hotkey.as_deref(), Some("shift_r"));
            assert_eq!(s.assistant_hotkey, Some(Hotkey::ScrollLock));
        }
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn clean_hotkey_starts_unassigned_and_clears_via_clear_clean_hotkey() {
        use crate::settings_bridge::HotkeySlot;
        use std::sync::atomic::Ordering;

        let default_settings = crate::storage::Settings::default();
        assert_eq!(default_settings.clean_hotkey, None);

        let (core, _) = crate::engine::Core::new(default_settings, true);
        core.capture_paused.store(true, Ordering::Release);
        assert!(save_hotkey_for_slot(&core, HotkeySlot::CleanDictation, "ctrl+shift+f8", false));
        assert_eq!(core.settings.lock().unwrap().clean_hotkey.as_deref(), Some("ctrl+shift+f8"));

        // Must refuse clearing while recording/working.
        core.shared.lock().unwrap().phase = crate::engine::Phase::Recording;
        assert!(!clear_clean_hotkey(&core));
        assert_eq!(core.settings.lock().unwrap().clean_hotkey.as_deref(), Some("ctrl+shift+f8"));

        // Clearing succeeds in Idle even when capture_paused is false (e.g. direct Settings button).
        core.shared.lock().unwrap().phase = crate::engine::Phase::Idle;
        core.capture_paused.store(false, Ordering::Release);
        assert!(clear_clean_hotkey(&core));
        assert_eq!(core.settings.lock().unwrap().clean_hotkey, None);

        // Idempotent when already None.
        assert!(clear_clean_hotkey(&core));
        assert_eq!(core.settings.lock().unwrap().clean_hotkey, None);
    }

    #[cfg(windows)]
    #[test]
    fn ctrl_v_manual_paste_guard_applies_to_either_dictation_slot() {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_INSERT, VK_V};

        let ctrl_v = Binding::Registered { modifiers: 2, key: u32::from(VK_V) };
        let other = Binding::Registered { modifiers: 6, key: 0x77 };

        assert!(!imp::any_ctrl_v_bound([None, None]));
        assert!(!imp::any_ctrl_v_bound([Some((1, other)), Some((2, other))]));
        assert!(imp::any_ctrl_v_bound([Some((1, ctrl_v)), None]));
        assert!(imp::any_ctrl_v_bound([None, Some((2, ctrl_v))]));
        assert!(imp::any_ctrl_v_bound([Some((1, other)), Some((2, ctrl_v))]));

        let v = u32::from(VK_V);
        let ins = u32::from(VK_INSERT);
        assert!(!imp::is_manual_paste_keydown(
            v,
            true,
            false,
            false,
            false,
            imp::any_ctrl_v_bound([None, Some((2, ctrl_v))]),
        ));
        assert!(imp::is_manual_paste_keydown(
            v,
            true,
            true,
            false,
            false,
            imp::any_ctrl_v_bound([None, Some((2, ctrl_v))]),
        ));
        assert!(imp::is_manual_paste_keydown(
            ins,
            false,
            true,
            false,
            false,
            imp::any_ctrl_v_bound([None, Some((2, ctrl_v))]),
        ));
    }

    #[test]
    fn secondary_hotkey_resolution_rejects_clean_hotkey_and_ctrl_c() {
        // clean_hotkey == "ctrl+c" disables Command Mode activation regardless of casing.
        assert_eq!(
            resolve_command_hotkey(Some(Hotkey::RightShift), Hotkey::RightCtrl, None, Some("ctrl+c")),
            None
        );
        assert_eq!(
            resolve_command_hotkey(Some(Hotkey::RightShift), Hotkey::RightCtrl, None, Some("Ctrl+C")),
            None
        );
        // clean_hotkey matching command_hotkey or assistant_hotkey rejects that secondary hotkey.
        assert_eq!(
            resolve_command_hotkey(Some(Hotkey::RightShift), Hotkey::RightCtrl, None, Some("shift_r")),
            None
        );
        assert_eq!(
            resolve_command_hotkey(Some(Hotkey::RightShift), Hotkey::RightCtrl, None, Some("ctrl+shift+f8")),
            Some(Hotkey::RightShift)
        );
        assert_eq!(
            resolve_assistant_hotkey(
                Some(Hotkey::Pause),
                Some(Hotkey::RightShift),
                Hotkey::RightCtrl,
                None,
                Some("pause"),
            ),
            None
        );
        assert_eq!(
            resolve_assistant_hotkey(
                Some(Hotkey::Pause),
                Some(Hotkey::RightShift),
                Hotkey::RightCtrl,
                None,
                Some("ctrl+c"),
            ),
            Some(Hotkey::Pause)
        );
    }

    #[test]
    fn reserved_keys_return_plain_english_explanations() {
        assert!(reserved_hotkey_reason("caps_lock").is_some_and(|m| m.contains("Caps Lock")));
        assert!(reserved_hotkey_reason("num_lock").is_some_and(|m| m.contains("Num Lock")));
        assert!(reserved_hotkey_reason("print_screen").is_some_and(|m| m.contains("Snipping Tool")));
        assert!(reserved_hotkey_reason("lwin").is_some_and(|m| m.contains("Start menu")));
        assert!(reserved_hotkey_reason("menu").is_some_and(|m| m.contains("context menus")));
        assert_eq!(reserved_hotkey_reason("ctrl_r"), None);
        assert_eq!(reserved_hotkey_reason("scroll_lock"), None);
    }

    #[cfg(windows)]
    #[test]
    fn step_dictation_hotkey_hold_and_tap_lock_parity_for_plain_and_clean_slots() {
        use crate::engine::{Cmd, Phase};
        use std::time::{Duration, Instant};

        for is_clean in [false, true] {
            let mut sent: Vec<Cmd> = Vec::new();
            let t0 = Instant::now();
            let target = Target::fixture();
            let no_keys = [false; 256];
            let mut st = imp::St::Idle;

            let make_cmd = |tgt, hands_free| -> Cmd {
                if is_clean {
                    Cmd::StartClean { target: tgt, hands_free }
                } else {
                    Cmd::StartPlain { target: tgt, hands_free }
                }
            };

            // 1. Mutual exclusion: other_busy suppresses edge from Idle.
            st = imp::step_dictation_hotkey(
                st,
                t0,
                false,
                true,
                true,
                true,
                true,
                Phase::Idle,
                false,
                false,
                false,
                || no_keys,
                || Some(target),
                make_cmd,
                |cmd| sent.push(cmd),
            );
            assert!(matches!(st, imp::St::Idle), "is_clean={is_clean}");
            assert!(sent.is_empty());

            // 2. Hold-to-talk: press -> hold past ANNOUNCE_S -> Start(..., false) -> release after LOCK_TAP_S -> Finish.
            st = imp::step_dictation_hotkey(
                st,
                t0,
                false,
                true,
                true,
                true,
                false,
                Phase::Idle,
                false,
                false,
                false,
                || no_keys,
                || Some(target),
                make_cmd,
                |cmd| sent.push(cmd),
            );
            assert!(matches!(st, imp::St::Pressed { announced: false, .. }));

            let t_announce = t0 + Duration::from_secs_f32(crate::engine::ANNOUNCE_S + 0.05);
            st = imp::step_dictation_hotkey(
                st,
                t_announce,
                false,
                true,
                true,
                false,
                false,
                Phase::Idle,
                false,
                false,
                false,
                || no_keys,
                || None,
                make_cmd,
                |cmd| sent.push(cmd),
            );
            assert!(matches!(st, imp::St::Pressed { announced: true, .. }));
            assert_eq!(sent.len(), 1);
            if is_clean {
                assert!(matches!(sent[0], Cmd::StartClean { target: Some(t), hands_free: false } if t == target));
            } else {
                assert!(matches!(sent[0], Cmd::StartPlain { target: Some(t), hands_free: false } if t == target));
            }

            let t_release = t0 + Duration::from_secs_f32(crate::engine::LOCK_TAP_S + 0.1);
            st = imp::step_dictation_hotkey(
                st,
                t_release,
                false,
                false,
                false,
                false,
                false,
                Phase::Recording,
                false,
                false,
                false,
                || no_keys,
                || None,
                make_cmd,
                |cmd| sent.push(cmd),
            );
            assert!(matches!(st, imp::St::Idle));
            assert_eq!(sent.len(), 2);
            assert!(matches!(sent[1], Cmd::Finish));

            // 3. Tap-to-lock hands-free: quick press & release (< LOCK_TAP_S) -> Start(..., true) + Locked -> second tap -> Finishing -> Finish.
            sent.clear();
            let t1 = t_release + Duration::from_secs(1);
            st = imp::step_dictation_hotkey(
                st,
                t1,
                false,
                true,
                true,
                true,
                false,
                Phase::Idle,
                false,
                false,
                false,
                || no_keys,
                || Some(target),
                make_cmd,
                |cmd| sent.push(cmd),
            );
            let t1_up = t1 + Duration::from_millis(50);
            st = imp::step_dictation_hotkey(
                st,
                t1_up,
                false,
                false,
                false,
                false,
                false,
                Phase::Idle,
                false,
                false,
                false,
                || no_keys,
                || None,
                make_cmd,
                |cmd| sent.push(cmd),
            );
            assert!(matches!(st, imp::St::Locked { .. }), "is_clean={is_clean}");
            if is_clean {
                assert!(matches!(sent.as_slice(), [Cmd::StartClean { target: Some(t), hands_free: true }] if *t == target));
            } else {
                assert!(matches!(sent.as_slice(), [Cmd::StartPlain { target: Some(t), hands_free: true }] if *t == target));
            }

            // Second tap while Phase::Recording finishes recording on release.
            let t2 = t1_up + Duration::from_millis(100);
            st = imp::step_dictation_hotkey(
                st,
                t2,
                false,
                true,
                true,
                true,
                false,
                Phase::Recording,
                false,
                false,
                false,
                || no_keys,
                || None,
                make_cmd,
                |cmd| sent.push(cmd),
            );
            assert!(matches!(st, imp::St::Finishing));
            st = imp::step_dictation_hotkey(
                st,
                t2 + Duration::from_millis(40),
                false,
                false,
                false,
                false,
                false,
                Phase::Recording,
                false,
                false,
                false,
                || no_keys,
                || None,
                make_cmd,
                |cmd| sent.push(cmd),
            );
            assert!(matches!(st, imp::St::Idle));
            assert!(matches!(sent.last(), Some(Cmd::Finish)));

            // 4. Chord cancel (other_keys) when !pad_or_mouse cancels announced recording; ignored when pad_or_mouse == true.
            sent.clear();
            let t3 = t2 + Duration::from_secs(1);
            st = imp::step_dictation_hotkey(
                st,
                t3,
                false,
                true,
                true,
                true,
                false,
                Phase::Idle,
                false,
                false,
                false,
                || no_keys,
                || Some(target),
                make_cmd,
                |cmd| sent.push(cmd),
            );
            let t3_ann = t3 + Duration::from_secs_f32(crate::engine::ANNOUNCE_S + 0.05);
            st = imp::step_dictation_hotkey(
                st,
                t3_ann,
                false,
                true,
                true,
                false,
                false,
                Phase::Idle,
                false,
                false,
                false,
                || no_keys,
                || None,
                make_cmd,
                |cmd| sent.push(cmd),
            );
            let mut chord_keys = [false; 256];
            chord_keys[0x43] = true; // 'C' pressed while key held
            st = imp::step_dictation_hotkey(
                st,
                t3_ann + Duration::from_millis(10),
                false,
                true,
                true,
                false,
                false,
                Phase::Recording,
                false,
                false,
                false,
                || chord_keys,
                || None,
                make_cmd,
                |cmd| sent.push(cmd),
            );
            assert!(matches!(st, imp::St::WaitRelease));
            assert!(matches!(sent.last(), Some(Cmd::Cancel)));

            // Release to return to Idle.
            st = imp::step_dictation_hotkey(
                st,
                t3_ann + Duration::from_millis(30),
                false,
                false,
                false,
                false,
                false,
                Phase::Idle,
                false,
                false,
                false,
                || no_keys,
                || None,
                make_cmd,
                |cmd| sent.push(cmd),
            );
            assert!(matches!(st, imp::St::Idle));

            // 5. pad_or_mouse == true ignores keyboard other_keys; quick release after ANNOUNCE_S emits MarkHandsFree.
            sent.clear();
            let t4 = t3_ann + Duration::from_secs(1);
            st = imp::step_dictation_hotkey(
                st,
                t4,
                true,
                true,
                true,
                true,
                false,
                Phase::Idle,
                false,
                false,
                false,
                || no_keys,
                || Some(target),
                make_cmd,
                |cmd| sent.push(cmd),
            );
            let t4_ann = t4 + Duration::from_secs_f32(crate::engine::ANNOUNCE_S + 0.05);
            st = imp::step_dictation_hotkey(
                st,
                t4_ann,
                true,
                true,
                true,
                false,
                false,
                Phase::Idle,
                false,
                false,
                false,
                || chord_keys,
                || None,
                make_cmd,
                |cmd| sent.push(cmd),
            );
            assert!(matches!(st, imp::St::Pressed { announced: true, .. }));
            if is_clean {
                assert!(matches!(sent.as_slice(), [Cmd::StartClean { hands_free: false, .. }]));
            } else {
                assert!(matches!(sent.as_slice(), [Cmd::StartPlain { hands_free: false, .. }]));
            }

            st = imp::step_dictation_hotkey(
                st,
                t4_ann + Duration::from_millis(20),
                true,
                false,
                false,
                false,
                false,
                Phase::Recording,
                false,
                false,
                false,
                || no_keys,
                || None,
                make_cmd,
                |cmd| sent.push(cmd),
            );
            assert!(matches!(st, imp::St::Locked { .. }));
            assert!(matches!(sent.last(), Some(Cmd::MarkHandsFree)));

            // Escape cancels from Locked and returns to Idle.
            st = imp::step_dictation_hotkey(
                st,
                t4_ann + Duration::from_millis(40),
                true,
                false,
                false,
                false,
                false,
                Phase::Recording,
                false,
                false,
                true,
                || no_keys,
                || None,
                make_cmd,
                |cmd| sent.push(cmd),
            );
            assert!(matches!(st, imp::St::Idle));
            assert!(matches!(sent.last(), Some(Cmd::Cancel)));

            // 6. Stacked start in Phase::Working allows external targets when enabled, rejects our own window.
            let t5 = t4_ann + Duration::from_secs(1);
            let own_target = Target::our_fixture();
            let stacked_own = imp::step_dictation_hotkey(
                imp::St::Idle,
                t5,
                false,
                true,
                true,
                true,
                false,
                Phase::Working,
                true,
                true,
                false,
                || no_keys,
                || Some(own_target),
                make_cmd,
                |_| {},
            );
            assert!(matches!(stacked_own, imp::St::WaitRelease));

            let stacked_ext = imp::step_dictation_hotkey(
                imp::St::Idle,
                t5,
                false,
                true,
                true,
                true,
                false,
                Phase::Working,
                true,
                true,
                false,
                || no_keys,
                || Some(target),
                make_cmd,
                |_| {},
            );
            assert!(matches!(stacked_ext, imp::St::Pressed { target: Some(t), .. } if t == target));
        }
    }

    #[cfg(windows)]
    #[test]
    fn handle_control_checks_conflicts_first_and_preserves_other_slot_observed_press() {
        use crate::settings_bridge::HotkeySlot;
        use std::sync::atomic::Ordering;
        use std::sync::mpsc;
        use std::time::{Duration, Instant};

        let initial = crate::storage::Settings {
            hotkey: Hotkey::RightCtrl,
            clean_hotkey: Some("ctrl+shift+f8".into()),
            command_hotkey: Some(Hotkey::Pause),
            ..crate::storage::Settings::default()
        };
        let (core, _) = crate::engine::Core::new(initial, true);
        core.capture_paused.store(true, Ordering::Release);

        let mut plain_reg = None;
        let mut clean_reg = None;
        let mut next_id = 1;
        let (reply, _rx) = mpsc::sync_channel(1);
        let conflict_req = imp::Control {
            action: imp::ControlAction::Configure {
                slot: HotkeySlot::PlainDictation,
                choice: "pause".into(),
                acknowledge_warning: Some(true),
            },
            expires: Instant::now() + Duration::from_secs(2),
            reply,
        };
        let (res, stop) =
            imp::handle_control(&core, &conflict_req, &mut plain_reg, &mut clean_reg, &mut next_id);
        assert_eq!(res.0, "blocked");
        assert!(res.1.contains("Command Mode"));
        assert!(!stop);
        assert_eq!(next_id, 1);

        let (reply, _rx) = mpsc::sync_channel(1);
        let clear_req = imp::Control {
            action: imp::ControlAction::ClearClean,
            expires: Instant::now() + Duration::from_secs(2),
            reply,
        };
        let (res, stop) =
            imp::handle_control(&core, &clear_req, &mut plain_reg, &mut clean_reg, &mut next_id);
        assert_eq!(res, ("saved", ""));
        assert!(!stop);
        assert_eq!(core.settings.lock().unwrap().clean_hotkey, None);
        assert_eq!(core.settings.lock().unwrap().command_hotkey, Some(Hotkey::Pause));

        // Slot 1 unmatched lookup must not wipe a fresh observed press belonging to slot 2.
        let target2 = Target::fixture();
        imp::set_observed_press_for_test(2, 100, Some(target2));
        assert_eq!(imp::take_matching_target(1, 105), None);
        assert_eq!(imp::take_matching_target(2, 110), Some(target2));
        assert_eq!(imp::take_matching_target(2, 110), None);
    }
}
