//! macOS native input, focus capture, clipboard tracking/restore, Cmd+V/Cmd+C synthesis,
//! and POSIX single-instance locking via direct Apple framework FFI.

use super::{
    admit_delivery, binding, exceeds_recording_limit, locks_recording,
    resolve_assistant_hotkey, resolve_command_hotkey, starts_recording, usage_check, write_hotkey,
    Assessment, Binding, Delivery, DeliveryError, Hotkey, Target, VK_MBUTTON, VK_XBUTTON1,
    VK_XBUTTON2,
};
use crate::command_mode::CopySelectionError;
use crate::engine::{Cmd, Core, Phase};
use std::ffi::{c_char, c_void, CStr};
use std::fs::{File, OpenOptions};
use std::os::fd::AsRawFd;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const MAX_CLIPBOARD_UNITS: usize = 100_000;
const CG_EVENT_SOURCE_STATE_HID: i32 = 1;
const CG_HID_EVENT_TAP: u32 = 0;
const CG_EVENT_FLAG_MASK_COMMAND: u64 = 0x0010_0000;
const CG_WINDOW_LIST_OPTION_ON_SCREEN_ONLY: u32 = 1;
const CG_WINDOW_LIST_EXCLUDE_DESKTOP_ELEMENTS: u32 = 16;
const CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;
const CF_NUMBER_SINT32_TYPE: isize = 3;
const CF_NUMBER_SINT64_TYPE: isize = 4;
const AX_ERROR_SUCCESS: i32 = 0;

const CG_KEY_RETURN: u16 = 0x24;
const CG_KEY_SPACE: u16 = 0x31;
const CG_KEY_DELETE: u16 = 0x33;
const CG_KEY_ESCAPE: u16 = 0x35;
const CG_KEY_COMMAND: u16 = 0x37;
const CG_KEY_RIGHT_COMMAND: u16 = 0x36;
const CG_KEY_SHIFT: u16 = 0x38;
const CG_KEY_OPTION: u16 = 0x3A;
const CG_KEY_CONTROL: u16 = 0x3B;
const CG_KEY_RIGHT_SHIFT: u16 = 0x3C;
const CG_KEY_RIGHT_OPTION: u16 = 0x3D;
const CG_KEY_RIGHT_CONTROL: u16 = 0x3E;
const CG_KEY_C: u16 = 0x08;
const CG_KEY_V: u16 = 0x09;

const LOCK_EX: i32 = 2;
const LOCK_NB: i32 = 4;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventSourceKeyState(state_id: i32, key: u16) -> u8;
    fn CGEventSourceButtonState(state_id: i32, button: u32) -> u8;
    fn CGEventSourceCreate(state_id: i32) -> *mut c_void;
    fn CGEventCreateKeyboardEvent(
        source: *const c_void,
        virtual_key: u16,
        key_down: bool,
    ) -> *mut c_void;
    fn CGEventSetFlags(event: *mut c_void, flags: u64);
    fn CGEventPost(tap: u32, event: *mut c_void);
    fn CGWindowListCopyWindowInfo(option: u32, relative_to_window: u32) -> *const c_void;
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXUIElementCreateSystemWide() -> *mut c_void;
    fn AXUIElementCreateApplication(pid: i32) -> *mut c_void;
    fn AXUIElementCopyAttributeValue(
        element: *const c_void,
        attribute: *const c_void,
        value: *mut *const c_void,
    ) -> i32;
    fn AXUIElementGetPid(element: *const c_void, pid: *mut i32) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(cf: *const c_void);
    fn CFArrayGetCount(the_array: *const c_void) -> isize;
    fn CFArrayGetValueAtIndex(the_array: *const c_void, idx: isize) -> *const c_void;
    fn CFDictionaryGetValue(the_dict: *const c_void, key: *const c_void) -> *const c_void;
    fn CFStringCreateWithBytes(
        alloc: *const c_void,
        bytes: *const u8,
        num_bytes: isize,
        encoding: u32,
        is_external_representation: u8,
    ) -> *const c_void;
    fn CFStringGetCString(
        the_string: *const c_void,
        buffer: *mut c_char,
        buffer_size: isize,
        encoding: u32,
    ) -> u8;
    fn CFNumberGetValue(number: *const c_void, the_type: isize, value_ptr: *mut c_void) -> u8;
    fn CFGetTypeID(cf: *const c_void) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFNumberGetTypeID() -> usize;
}

#[link(name = "objc")]
extern "C" {
    fn objc_getClass(name: *const c_char) -> *const c_void;
    fn sel_registerName(name: *const c_char) -> *const c_void;
    fn objc_msgSend();
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}

extern "C" {
    fn flock(fd: i32, operation: i32) -> i32;
    fn kill(pid: i32, sig: i32) -> i32;
    fn proc_pidpath(pid: i32, buffer: *mut c_void, buffersize: u32) -> i32;
}

struct CfGuard(*const c_void);

impl Drop for CfGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) };
        }
    }
}

struct AutoreleasePool(*mut c_void);

impl AutoreleasePool {
    fn enter() -> Self {
        Self(unsafe { objc_autoreleasePoolPush() })
    }
}

impl Drop for AutoreleasePool {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { objc_autoreleasePoolPop(self.0) };
        }
    }
}

fn cf_str(s: &str) -> Option<CfGuard> {
    let ptr = unsafe {
        CFStringCreateWithBytes(
            std::ptr::null(),
            s.as_ptr(),
            s.len() as isize,
            CF_STRING_ENCODING_UTF8,
            0,
        )
    };
    (!ptr.is_null()).then_some(CfGuard(ptr))
}

unsafe fn cf_to_string(cf: *const c_void, max_bytes: usize) -> Option<String> {
    if cf.is_null() || unsafe { CFGetTypeID(cf) != CFStringGetTypeID() } {
        return None;
    }
    let mut buf = vec![0u8; max_bytes.max(16)];
    let ok = unsafe {
        CFStringGetCString(
            cf,
            buf.as_mut_ptr().cast::<c_char>(),
            buf.len() as isize,
            CF_STRING_ENCODING_UTF8,
        )
    };
    if ok == 0 {
        return None;
    }
    let cstr = unsafe { CStr::from_ptr(buf.as_ptr().cast::<c_char>()) };
    let text = cstr.to_string_lossy().trim().to_owned();
    (!text.is_empty()).then_some(text)
}

unsafe fn cf_to_i64(cf: *const c_void) -> Option<i64> {
    if cf.is_null() || unsafe { CFGetTypeID(cf) != CFNumberGetTypeID() } {
        return None;
    }
    let mut out: i64 = 0;
    let ok = unsafe {
        CFNumberGetValue(
            cf,
            CF_NUMBER_SINT64_TYPE,
            (&mut out as *mut i64).cast::<c_void>(),
        )
    };
    if ok != 0 {
        return Some(out);
    }
    let mut out32: i32 = 0;
    let ok32 = unsafe {
        CFNumberGetValue(
            cf,
            CF_NUMBER_SINT32_TYPE,
            (&mut out32 as *mut i32).cast::<c_void>(),
        )
    };
    (ok32 != 0).then_some(i64::from(out32))
}

pub fn vk(h: Hotkey) -> i32 {
    match h {
        Hotkey::RightCtrl => i32::from(CG_KEY_RIGHT_CONTROL),
        Hotkey::RightShift => i32::from(CG_KEY_RIGHT_SHIFT),
        Hotkey::RightAlt => i32::from(CG_KEY_RIGHT_OPTION),
        Hotkey::Pause => 0x71,      // F15
        Hotkey::ScrollLock => 0x6B, // F14
    }
}

fn win_vk_to_cg_keycode(vk: u32) -> Option<u16> {
    match vk {
        0x41 => Some(0x00), // A
        0x42 => Some(0x0B), // B
        0x43 => Some(0x08), // C
        0x44 => Some(0x02), // D
        0x45 => Some(0x0E), // E
        0x46 => Some(0x03), // F
        0x47 => Some(0x05), // G
        0x48 => Some(0x04), // H
        0x49 => Some(0x22), // I
        0x4A => Some(0x26), // J
        0x4B => Some(0x28), // K
        0x4C => Some(0x25), // L
        0x4D => Some(0x2E), // M
        0x4E => Some(0x2D), // N
        0x4F => Some(0x1F), // O
        0x50 => Some(0x23), // P
        0x51 => Some(0x0C), // Q
        0x52 => Some(0x0F), // R
        0x53 => Some(0x01), // S
        0x54 => Some(0x11), // T
        0x55 => Some(0x20), // U
        0x56 => Some(0x09), // V
        0x57 => Some(0x0D), // W
        0x58 => Some(0x07), // X
        0x59 => Some(0x10), // Y
        0x5A => Some(0x06), // Z
        0x30 => Some(0x1D), // 0
        0x31 => Some(0x12), // 1
        0x32 => Some(0x13), // 2
        0x33 => Some(0x14), // 3
        0x34 => Some(0x15), // 4
        0x35 => Some(0x17), // 5
        0x36 => Some(0x16), // 6
        0x37 => Some(0x1A), // 7
        0x38 => Some(0x1C), // 8
        0x39 => Some(0x19), // 9
        0x70 => Some(0x7A), // F1
        0x71 => Some(0x78), // F2
        0x72 => Some(0x63), // F3
        0x73 => Some(0x76), // F4
        0x74 => Some(0x60), // F5
        0x75 => Some(0x61), // F6
        0x76 => Some(0x62), // F7
        0x77 => Some(0x64), // F8
        0x78 => Some(0x65), // F9
        0x79 => Some(0x6D), // F10
        0x7A => Some(0x67), // F11
        0x7B => Some(0x6F), // F12
        0x7C => Some(0x69), // F13
        0x7D => Some(0x6B), // F14
        0x7E => Some(0x71), // F15
        0x7F => Some(0x6A), // F16
        0x80 => Some(0x40), // F17
        0x81 => Some(0x4F), // F18
        0x82 => Some(0x50), // F19
        0x83 => Some(0x5A), // F20
        0x20 => Some(CG_KEY_SPACE),
        0x0D => Some(CG_KEY_RETURN),
        0x08 => Some(CG_KEY_DELETE),
        0x2E => Some(0x75), // Forward Delete
        0x24 => Some(0x73), // Home
        0x23 => Some(0x77), // End
        0x21 => Some(0x74), // Page Up
        0x22 => Some(0x79), // Page Down
        0x25 => Some(0x7B), // Left Arrow
        0x26 => Some(0x7E), // Up Arrow
        0x27 => Some(0x7C), // Right Arrow
        0x28 => Some(0x7D), // Down Arrow
        0x1B => Some(CG_KEY_ESCAPE),
        _ => None,
    }
}

fn mouse_vk_to_cg_button(vk: i32) -> Option<u32> {
    match vk {
        VK_MBUTTON => Some(2),
        VK_XBUTTON1 => Some(3),
        VK_XBUTTON2 => Some(4),
        _ => None,
    }
}

fn key_down(cg_key: u16) -> bool {
    unsafe { CGEventSourceKeyState(CG_EVENT_SOURCE_STATE_HID, cg_key) != 0 }
}

fn mouse_button_down(button: u32) -> bool {
    unsafe { CGEventSourceButtonState(CG_EVENT_SOURCE_STATE_HID, button) != 0 }
}

pub(crate) fn modifiers_down() -> bool {
    [
        CG_KEY_SHIFT,
        CG_KEY_RIGHT_SHIFT,
        CG_KEY_CONTROL,
        CG_KEY_RIGHT_CONTROL,
        CG_KEY_OPTION,
        CG_KEY_RIGHT_OPTION,
        CG_KEY_COMMAND,
        CG_KEY_RIGHT_COMMAND,
    ]
    .into_iter()
    .any(key_down)
}

fn required_modifiers_down(modifiers: u32) -> bool {
    let opt = (modifiers & 1) == 0 || key_down(CG_KEY_OPTION) || key_down(CG_KEY_RIGHT_OPTION);
    let ctrl = (modifiers & 2) == 0 || key_down(CG_KEY_CONTROL) || key_down(CG_KEY_RIGHT_CONTROL);
    let shift = (modifiers & 4) == 0 || key_down(CG_KEY_SHIFT) || key_down(CG_KEY_RIGHT_SHIFT);
    opt && ctrl && shift
}

fn held_any_required_modifier(modifiers: u32) -> bool {
    let checks = [
        (1u32, CG_KEY_OPTION, CG_KEY_RIGHT_OPTION),
        (2u32, CG_KEY_CONTROL, CG_KEY_RIGHT_CONTROL),
        (4u32, CG_KEY_SHIFT, CG_KEY_RIGHT_SHIFT),
    ];
    checks
        .into_iter()
        .any(|(bit, left, right)| (modifiers & bit) != 0 && (key_down(left) || key_down(right)))
}

fn other_keys_snapshot(ignore: Option<u16>) -> [bool; 128] {
    let mut keys = [false; 128];
    for code in 0u16..128u16 {
        if Some(code) == ignore || code == CG_KEY_ESCAPE {
            continue;
        }
        keys[usize::from(code)] = key_down(code);
    }
    keys
}

pub(crate) fn ax_is_trusted() -> bool {
    unsafe { AXIsProcessTrusted() != 0 }
}

fn post_cmd_key(cg_key: u16) -> Result<(), String> {
    let source = unsafe { CGEventSourceCreate(CG_EVENT_SOURCE_STATE_HID) };
    if source.is_null() {
        return Err("macOS could not create an input event source.".into());
    }
    let _src_guard = CfGuard(source.cast::<c_void>());
    let down = unsafe { CGEventCreateKeyboardEvent(source.cast::<c_void>(), cg_key, true) };
    let up = unsafe { CGEventCreateKeyboardEvent(source.cast::<c_void>(), cg_key, false) };
    if down.is_null() || up.is_null() {
        if !down.is_null() {
            unsafe { CFRelease(down.cast::<c_void>()) };
        }
        if !up.is_null() {
            unsafe { CFRelease(up.cast::<c_void>()) };
        }
        return Err("macOS could not construct the paste shortcut event.".into());
    }
    let _down_guard = CfGuard(down.cast::<c_void>());
    let _up_guard = CfGuard(up.cast::<c_void>());
    unsafe {
        CGEventSetFlags(down, CG_EVENT_FLAG_MASK_COMMAND);
        CGEventSetFlags(up, CG_EVENT_FLAG_MASK_COMMAND);
        CGEventPost(CG_HID_EVENT_TAP, down);
    }
    std::thread::sleep(Duration::from_millis(4));
    unsafe {
        CGEventPost(CG_HID_EVENT_TAP, up);
    }
    Ok(())
}

fn ax_focused_app_pid() -> Option<i32> {
    if !ax_is_trusted() {
        return None;
    }
    let system = unsafe { AXUIElementCreateSystemWide() };
    if system.is_null() {
        return None;
    }
    let _sys_guard = CfGuard(system.cast::<c_void>());
    let attr = cf_str("AXFocusedApplication")?;
    let mut app_ref: *const c_void = std::ptr::null();
    let err = unsafe { AXUIElementCopyAttributeValue(system.cast::<c_void>(), attr.0, &mut app_ref) };
    if err != AX_ERROR_SUCCESS || app_ref.is_null() {
        return None;
    }
    let _app_guard = CfGuard(app_ref);
    let mut pid: i32 = 0;
    let pid_err = unsafe { AXUIElementGetPid(app_ref, &mut pid) };
    (pid_err == AX_ERROR_SUCCESS && pid > 0).then_some(pid)
}

struct WindowCandidate {
    pid: u32,
    window_number: isize,
    owner_name: Option<String>,
}

fn query_layer0_windows() -> Vec<WindowCandidate> {
    let mut out = Vec::new();
    let list = unsafe {
        CGWindowListCopyWindowInfo(
            CG_WINDOW_LIST_OPTION_ON_SCREEN_ONLY | CG_WINDOW_LIST_EXCLUDE_DESKTOP_ELEMENTS,
            0,
        )
    };
    if list.is_null() {
        return out;
    }
    let _list_guard = CfGuard(list);
    let Some(k_layer) = cf_str("kCGWindowLayer") else {
        return out;
    };
    let Some(k_pid) = cf_str("kCGWindowOwnerPID") else {
        return out;
    };
    let Some(k_num) = cf_str("kCGWindowNumber") else {
        return out;
    };
    let Some(k_owner) = cf_str("kCGWindowOwnerName") else {
        return out;
    };

    let count = unsafe { CFArrayGetCount(list) };
    for idx in 0..count {
        let dict = unsafe { CFArrayGetValueAtIndex(list, idx) };
        if dict.is_null() {
            continue;
        }
        let layer = unsafe { cf_to_i64(CFDictionaryGetValue(dict, k_layer.0)) };
        if layer != Some(0) {
            continue;
        }
        let Some(pid) = unsafe { cf_to_i64(CFDictionaryGetValue(dict, k_pid.0)) }
            .and_then(|p| u32::try_from(p).ok())
            .filter(|&p| p > 0)
        else {
            continue;
        };
        let window_number = unsafe { cf_to_i64(CFDictionaryGetValue(dict, k_num.0)) }
            .and_then(|n| isize::try_from(n).ok())
            .unwrap_or(0);
        let owner_name = unsafe { cf_to_string(CFDictionaryGetValue(dict, k_owner.0), 256) };
        out.push(WindowCandidate {
            pid,
            window_number,
            owner_name,
        });
    }
    out
}

pub fn capture_target() -> Option<Target> {
    let focused_pid = ax_focused_app_pid().and_then(|p| u32::try_from(p).ok());
    let windows = query_layer0_windows();
    if let Some(pid) = focused_pid {
        let window = windows
            .iter()
            .find(|w| w.pid == pid && w.window_number != 0)
            .map_or(0, |w| w.window_number);
        return Some(Target {
            window,
            pid,
            focus_pid: pid,
            thread: 0,
            focus: 0,
        });
    }
    let top = windows.first()?;
    Some(Target {
        window: top.window_number,
        pid: top.pid,
        focus_pid: top.pid,
        thread: 0,
        focus: 0,
    })
}

pub(super) fn app_name_from_macos_path(path: &str) -> Option<String> {
    let normalized = path.trim().replace('\\', "/");
    if normalized.is_empty() {
        return None;
    }
    let raw_name = Path::new(&normalized)
        .ancestors()
        .find_map(|ancestor| {
            ancestor
                .extension()
                .and_then(|ext| ext.to_str())
                .filter(|ext| ext.eq_ignore_ascii_case("app"))
                .and_then(|_| ancestor.file_stem())
                .and_then(|stem| stem.to_str())
        })
        .or_else(|| Path::new(&normalized).file_stem()?.to_str())?
        .trim();
    if raw_name.is_empty() || raw_name.chars().count() > 80 || raw_name.chars().any(char::is_control)
    {
        return None;
    }
    let mapped = match raw_name.to_ascii_lowercase().as_str() {
        "visual studio code" | "code" => "VS Code",
        "google chrome" => "Google Chrome",
        "microsoft edge" => "Microsoft Edge",
        _ => raw_name,
    };
    Some(mapped.to_owned())
}

fn process_path_for_pid(pid: u32) -> Option<String> {
    let mut buf = vec![0u8; 4096];
    let len = unsafe { proc_pidpath(pid as i32, buf.as_mut_ptr().cast::<c_void>(), buf.len() as u32) };
    if len <= 0 {
        return None;
    }
    let slice = &buf[..(len as usize).min(buf.len())];
    let path = String::from_utf8_lossy(slice).trim_end_matches('\0').trim().to_owned();
    (!path.is_empty()).then_some(path)
}

pub(super) fn app_name(target: Target) -> Option<String> {
    if let Some(path) = process_path_for_pid(target.pid) {
        if let Some(label) = app_name_from_macos_path(&path) {
            return Some(label);
        }
    }
    query_layer0_windows()
        .into_iter()
        .find(|w| w.pid == target.pid)
        .and_then(|w| w.owner_name)
}

pub(super) fn history_app(target: Target) -> Option<(String, Option<String>)> {
    app_name(target).map(|name| (name, None))
}

pub(super) fn browser_tone_title(target: Target) -> Option<String> {
    if !ax_is_trusted() || target.pid == 0 {
        return None;
    }
    let app = unsafe { AXUIElementCreateApplication(target.pid as i32) };
    if app.is_null() {
        return None;
    }
    let _app_guard = CfGuard(app.cast::<c_void>());
    let attr_win = cf_str("AXFocusedWindow")?;
    let mut win_ref: *const c_void = std::ptr::null();
    let err = unsafe { AXUIElementCopyAttributeValue(app.cast::<c_void>(), attr_win.0, &mut win_ref) };
    if err != AX_ERROR_SUCCESS || win_ref.is_null() {
        return None;
    }
    let _win_guard = CfGuard(win_ref);
    let attr_title = cf_str("AXTitle")?;
    let mut title_ref: *const c_void = std::ptr::null();
    let terr = unsafe { AXUIElementCopyAttributeValue(win_ref, attr_title.0, &mut title_ref) };
    if terr != AX_ERROR_SUCCESS || title_ref.is_null() {
        return None;
    }
    let _title_guard = CfGuard(title_ref);
    unsafe { cf_to_string(title_ref, 512) }
}

static CLIPBOARD_LOCK: Mutex<()> = Mutex::new(());

pub(super) fn clipboard_sequence() -> Option<u32> {
    let _pool = AutoreleasePool::enter();
    unsafe {
        let cls = objc_getClass(c"NSPasteboard".as_ptr());
        if cls.is_null() {
            return None;
        }
        let sel_general = sel_registerName(c"generalPasteboard".as_ptr());
        let sel_change_count = sel_registerName(c"changeCount".as_ptr());
        let get_pb: unsafe extern "C" fn(*const c_void, *const c_void) -> *const c_void =
            std::mem::transmute(objc_msgSend as *const c_void);
        let pb = get_pb(cls, sel_general);
        if pb.is_null() {
            return None;
        }
        let get_count: unsafe extern "C" fn(*const c_void, *const c_void) -> isize =
            std::mem::transmute(objc_msgSend as *const c_void);
        let count = get_count(pb, sel_change_count);
        Some(count as u32)
    }
}

pub(super) fn copy_if_clipboard_unchanged(text: &str, start: Option<u32>) -> bool {
    if start.is_none() || text.is_empty() || text.contains('\0') {
        return false;
    }
    let _guard = CLIPBOARD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if clipboard_sequence() != start {
        return false;
    }
    let Ok(mut cb) = arboard::Clipboard::new() else {
        return false;
    };
    cb.set_text(text).is_ok()
}

pub(super) fn copy_for_manual_paste(
    text: &str,
    start: Option<u32>,
    _restore_clipboard: bool,
) -> bool {
    copy_if_clipboard_unchanged(text, start)
}

pub(crate) type CommandClipboardSnapshot = Option<String>;

pub(crate) fn snapshot_clipboard_for_command(
    restore_clipboard: bool,
) -> Result<Option<CommandClipboardSnapshot>, String> {
    if !restore_clipboard {
        return Ok(None);
    }
    let _guard = CLIPBOARD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut cb = arboard::Clipboard::new().map_err(|e| format!("couldn't open clipboard: {e}"))?;
    let prev = cb.get_text().ok();
    Ok(Some(prev))
}

pub(crate) fn restore_clipboard_after_command_checked(
    snapshot: Option<CommandClipboardSnapshot>,
    post_copy_seq: Option<u32>,
) -> Result<(), String> {
    let Some(Some(prev)) = snapshot else {
        return Ok(());
    };
    if post_copy_seq.is_none() {
        return Ok(());
    }
    let _guard = CLIPBOARD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if clipboard_sequence() != post_copy_seq {
        return Ok(());
    }
    let mut cb = arboard::Clipboard::new().map_err(|e| format!("couldn't open clipboard: {e}"))?;
    cb.set_text(prev)
        .map_err(|e| format!("couldn't restore clipboard: {e}"))
}

#[allow(dead_code)]
pub(crate) fn restore_clipboard_after_command(
    snapshot: Option<CommandClipboardSnapshot>,
    post_copy_seq: Option<u32>,
) {
    let _ = restore_clipboard_after_command_checked(snapshot, post_copy_seq);
}

fn deliver_internal(
    plain_text: &str,
    html_fragment: Option<&str>,
    target: Option<Target>,
    allow_ctrl_v: bool,
    restore_clipboard: bool,
) -> Result<Delivery, DeliveryError> {
    let target = target.ok_or("No verified destination. Your text was kept in Draftr.")?;
    let count = plain_text.encode_utf16().count();
    if count == 0
        || count > MAX_CLIPBOARD_UNITS
        || plain_text.chars().any(|c| {
            (c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
                || matches!(c, '\u{2028}' | '\u{2029}')
        })
    {
        return Err("This text needs manual paste. It was kept in Draftr.".into());
    }
    if !ax_is_trusted() {
        return Err(DeliveryError::NotSent(
            "Grant Accessibility permission in System Settings → Privacy & Security → Accessibility so Draftr can paste into other apps. Your text is saved in Draftr."
                .into(),
        ));
    }
    if !allow_ctrl_v {
        return Err("Your shortcut blocks Cmd+V paste. Your text was kept in Draftr.".into());
    }
    let started = Instant::now();
    let mut last_focus_check = Instant::now();
    admit_delivery(target, capture_target(), false).map_err(DeliveryError::from)?;
    while modifiers_down() && started.elapsed() < Duration::from_millis(1500) {
        std::thread::sleep(Duration::from_millis(4));
        if last_focus_check.elapsed() >= Duration::from_millis(40) {
            admit_delivery(target, capture_target(), false).map_err(DeliveryError::from)?;
            last_focus_check = Instant::now();
        }
    }
    admit_delivery(target, capture_target(), modifiers_down()).map_err(DeliveryError::from)?;

    let (prev_text, seq_after) = {
        let _guard = CLIPBOARD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut cb = arboard::Clipboard::new()
            .map_err(|e| DeliveryError::NotSent(format!("Clipboard unavailable ({e}).")))?;
        let prev_text = if restore_clipboard {
            cb.get_text().ok()
        } else {
            None
        };
        if let Some(html) = html_fragment {
            cb.set_html(html, Some(plain_text))
                .map_err(|e| DeliveryError::NotSent(format!("Could not write clipboard ({e}).")))?;
        } else {
            cb.set_text(plain_text)
                .map_err(|e| DeliveryError::NotSent(format!("Could not write clipboard ({e}).")))?;
        }
        (prev_text, clipboard_sequence())
    };

    if let Err(err) = post_cmd_key(CG_KEY_V) {
        return Err(DeliveryError::NotSent(err));
    }

    if let (true, Some(old), Some(seq)) = (restore_clipboard, prev_text, seq_after) {
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(240));
            let _guard = CLIPBOARD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            if clipboard_sequence() == Some(seq) {
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    let _ = cb.set_text(old);
                }
            }
        });
    }

    Ok(Delivery::Sent)
}

pub(crate) fn deliver_draft(
    text: &str,
    target: Option<Target>,
    allow_ctrl_v: bool,
    restore_clipboard: bool,
) -> Result<Delivery, DeliveryError> {
    deliver_internal(text, None, target, allow_ctrl_v, restore_clipboard)
}

pub(crate) fn deliver_dictation(
    text: &str,
    target: Option<Target>,
    allow_ctrl_v: bool,
    restore_clipboard: bool,
) -> Result<Delivery, DeliveryError> {
    deliver_internal(text, None, target, allow_ctrl_v, restore_clipboard)
}

#[allow(dead_code)]
pub fn paste_rich_html_and_restore(
    plain_text: &str,
    html_fragment: &str,
    target: Option<Target>,
    allow_ctrl_v: bool,
    restore_clipboard: bool,
) -> Result<Delivery, DeliveryError> {
    deliver_internal(
        plain_text,
        Some(html_fragment),
        target,
        allow_ctrl_v,
        restore_clipboard,
    )
}

pub(crate) fn copy_selection_cmd_c_checked(
    expected_hwnd: Option<isize>,
    allow_modifier_wait: bool,
) -> Result<Option<String>, CopySelectionError> {
    if !ax_is_trusted() {
        return Err(CopySelectionError::Other(
            "Grant Accessibility permission in System Settings → Privacy & Security → Accessibility to use Command Mode."
                .into(),
        ));
    }
    if let Some(expected) = expected_hwnd {
        if capture_target().map(Target::window) != Some(expected) {
            return Err(CopySelectionError::ForegroundChanged);
        }
    }
    if modifiers_down() {
        if !allow_modifier_wait {
            return Err(CopySelectionError::ModifiersHeld);
        }
        let deadline = Instant::now() + Duration::from_millis(350);
        while modifiers_down() {
            if Instant::now() >= deadline {
                return Err(CopySelectionError::ModifiersHeld);
            }
            if let Some(expected) = expected_hwnd {
                if capture_target().map(Target::window) != Some(expected) {
                    return Err(CopySelectionError::ForegroundChanged);
                }
            }
            std::thread::sleep(Duration::from_millis(8));
        }
    }
    if let Some(expected) = expected_hwnd {
        if capture_target().map(Target::window) != Some(expected) {
            return Err(CopySelectionError::ForegroundChanged);
        }
    }
    let seq_before = clipboard_sequence();
    post_cmd_key(CG_KEY_C).map_err(CopySelectionError::Other)?;
    let deadline = Instant::now() + Duration::from_millis(220);
    while Instant::now() < deadline {
        if clipboard_sequence() != seq_before {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    if clipboard_sequence() == seq_before {
        return Ok(None);
    }
    let _guard = CLIPBOARD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut cb = arboard::Clipboard::new()
        .map_err(|e| CopySelectionError::Other(format!("Clipboard unavailable ({e}).")))?;
    let Ok(text) = cb.get_text() else {
        return Ok(None);
    };
    if text.is_empty() {
        Ok(None)
    } else {
        Ok(Some(text))
    }
}

const ACCESSIBILITY_HINT: &str =
    "Grant Accessibility permission in System Settings → Privacy & Security → Accessibility for global hotkeys and pasting.";

fn assess_macos_binding(choice: &str) -> Result<(Binding, Assessment), Assessment> {
    let Some(parsed) = binding(choice) else {
        return Err(("blocked", "Choose a supported key combination."));
    };
    match parsed {
        Binding::Controller(_) => Err(("blocked", "Controller hotkeys are only supported on Windows.")),
        Binding::Registered { key, .. } if win_vk_to_cg_keycode(key).is_none() => {
            Err(("blocked", "That key is not mapped on macOS yet."))
        }
        _ => Ok((parsed, usage_check(choice, parsed))),
    }
}

pub fn check_hotkey(core: &Core, choice: &str) -> Assessment {
    if !core.capture_paused.load(Ordering::Acquire) || core.phase() != Phase::Idle {
        return ("blocked", "Finish the current recording before changing the hotkey.");
    }
    match assess_macos_binding(choice) {
        Ok((_, assessment)) => assessment,
        Err(assessment) => assessment,
    }
}

pub fn save_hotkey(core: &Core, choice: &str, warning_acknowledged: bool) -> bool {
    if !core.capture_paused.load(Ordering::Acquire) || core.phase() != Phase::Idle {
        return false;
    }
    let Ok((parsed, check)) = assess_macos_binding(choice) else {
        return false;
    };
    if check.0 == "warning" && !warning_acknowledged {
        return false;
    }
    if !write_hotkey(core, choice, parsed) {
        return false;
    }
    if ax_is_trusted() {
        core.set_shortcut_error("");
    }
    true
}

use std::sync::atomic::Ordering;

enum St {
    Idle,
    Pressed {
        at: Instant,
        trigger_up: Option<Instant>,
        announced: bool,
        target: Option<Target>,
        before: [bool; 128],
    },
    Locked {
        since: Instant,
    },
    Finishing,
    WaitRelease,
}

#[allow(clippy::too_many_arguments)]
fn step_secondary_hotkey(
    st: St,
    hotkey_cg: u16,
    key_down_now: bool,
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
                        trigger_up: (!key_down_now).then(Instant::now),
                        announced: false,
                        target: capture_target(),
                        before: other_keys_snapshot(Some(hotkey_cg)),
                    },
                    Phase::Recording => St::Finishing,
                    Phase::Working => St::WaitRelease,
                }
            } else {
                St::Idle
            }
        }
        St::Pressed {
            at,
            mut trigger_up,
            mut announced,
            target,
            before,
        } => {
            if key_down_now {
                trigger_up = None;
            } else if trigger_up.is_none() {
                trigger_up = Some(Instant::now());
            }
            let shortcut = super::should_poll_cmd_other_keys(announced, injecting_copy)
                && other_keys_snapshot(Some(hotkey_cg))
                    .iter()
                    .enumerate()
                    .any(|(code, &pressed)| pressed && !before[code]);
            let held = trigger_up
                .unwrap_or_else(Instant::now)
                .duration_since(at)
                .as_secs_f32();
            if shortcut || key_down(CG_KEY_ESCAPE) {
                if announced {
                    core.send(Cmd::Cancel);
                }
                St::WaitRelease
            } else if !key_down_now {
                if locks_recording(held) {
                    if !announced {
                        core.send(make_start(target, true));
                    } else {
                        core.send(Cmd::MarkHandsFree);
                    }
                    St::Locked {
                        since: Instant::now(),
                    }
                } else {
                    core.send(Cmd::Finish);
                    St::Idle
                }
            } else {
                if trigger_up.is_none() && !announced && starts_recording(held) {
                    core.send(make_start(target, false));
                    announced = true;
                }
                St::Pressed {
                    at,
                    trigger_up,
                    announced,
                    target,
                    before,
                }
            }
        }
        St::Locked { since } => {
            if phase == Phase::Idle && since.elapsed().as_secs_f32() > 0.6 {
                St::Idle
            } else if key_down(CG_KEY_ESCAPE) {
                core.send(Cmd::Cancel);
                St::Idle
            } else if key_edge {
                St::Finishing
            } else {
                St::Locked { since }
            }
        }
        St::Finishing => {
            if key_down(CG_KEY_ESCAPE) {
                core.send(Cmd::Cancel);
                St::WaitRelease
            } else if key_down_now {
                St::Finishing
            } else {
                core.send(Cmd::Finish);
                St::Idle
            }
        }
        St::WaitRelease => {
            if key_down_now {
                St::WaitRelease
            } else {
                St::Idle
            }
        }
    }
}

pub fn spawn_hotkey_thread(core: Arc<Core>) {
    static STARTED: OnceLock<()> = OnceLock::new();
    if STARTED.set(()).is_err() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("macos-hotkey".into())
        .spawn(move || {
            let mut st = St::WaitRelease;
            let mut was_down = false;
            let mut cmd_st = St::WaitRelease;
            let mut cmd_was_down = false;
            let mut asst_st = St::WaitRelease;
            let mut asst_was_down = false;
            let mut esc_was_down = false;
            let mut last_trusted = ax_is_trusted();
            if !last_trusted {
                core.set_shortcut_error(ACCESSIBILITY_HINT);
            }
            let mut last_trust_check = Instant::now();

            loop {
                std::thread::sleep(Duration::from_millis(8));

                if last_trust_check.elapsed() >= Duration::from_secs(1) {
                    last_trust_check = Instant::now();
                    let trusted = ax_is_trusted();
                    if trusted != last_trusted {
                        last_trusted = trusted;
                        core.set_shortcut_error(if trusted { "" } else { ACCESSIBILITY_HINT });
                    }
                }

                let (hot_cg, registered, required_modifiers, mouse_btn, cmd_cg, asst_cg) = {
                    let settings = core.settings.lock().unwrap();
                    let cmd_cg = resolve_command_hotkey(
                        settings.effective_command_hotkey(),
                        settings.hotkey,
                        settings.registered_hotkey.as_deref(),
                    )
                    .map(|hk| vk(hk) as u16);
                    let asst_cg = resolve_assistant_hotkey(
                        settings.effective_assistant_hotkey(),
                        settings.effective_command_hotkey(),
                        settings.hotkey,
                        settings.registered_hotkey.as_deref(),
                    )
                    .map(|hk| vk(hk) as u16);
                    let reg = settings.registered_hotkey.as_deref().and_then(binding);
                    match reg {
                        Some(Binding::Registered { modifiers, key }) => {
                            (win_vk_to_cg_keycode(key), true, modifiers, None, cmd_cg, asst_cg)
                        }
                        Some(Binding::MouseButton(mvk)) => {
                            (None, false, 0, mouse_vk_to_cg_button(mvk), cmd_cg, asst_cg)
                        }
                        Some(Binding::Controller(_)) => (None, false, 0, None, cmd_cg, asst_cg),
                        _ => (Some(vk(settings.hotkey) as u16), false, 0, None, cmd_cg, asst_cg),
                    }
                };

                if core.capture_paused.load(Ordering::Acquire) {
                    st = St::WaitRelease;
                    cmd_st = St::WaitRelease;
                    asst_st = St::WaitRelease;
                    was_down = true;
                    cmd_was_down = true;
                    asst_was_down = true;
                    esc_was_down = key_down(CG_KEY_ESCAPE);
                    continue;
                }

                let mouse_down = mouse_btn.is_some_and(mouse_button_down);
                let key_trigger_down = if registered {
                    hot_cg.is_some_and(key_down) && required_modifiers_down(required_modifiers)
                } else {
                    hot_cg.is_some_and(key_down)
                };
                let trigger_down = mouse_down || key_trigger_down;
                let held_mods = registered
                    && was_down
                    && (hot_cg.is_some_and(key_down)
                        || held_any_required_modifier(required_modifiers));
                let is_down = trigger_down || held_mods;
                let edge = trigger_down && !was_down;
                was_down = is_down;

                let cmd_down = cmd_cg.is_some_and(key_down);
                let cmd_edge = cmd_down && !cmd_was_down;
                cmd_was_down = cmd_down;
                if cmd_cg.is_none() {
                    cmd_st = St::Idle;
                }

                let asst_down = asst_cg.is_some_and(key_down);
                let asst_edge = asst_down && !asst_was_down;
                asst_was_down = asst_down;
                if asst_cg.is_none() {
                    asst_st = St::Idle;
                }

                let esc_now = key_down(CG_KEY_ESCAPE);
                let esc_edge = esc_now && !esc_was_down;
                esc_was_down = esc_now;

                let phase = core.phase();
                if phase != Phase::Recording && esc_edge && core.tts_speaking() {
                    core.stop_tts();
                }

                if phase == Phase::Recording {
                    let started = core.shared.lock().unwrap().started;
                    if started.is_some_and(|t| exceeds_recording_limit(t.elapsed().as_secs_f32())) {
                        core.send(Cmd::Finish);
                        st = St::Idle;
                        cmd_st = St::Idle;
                        asst_st = St::Idle;
                        continue;
                    }
                }

                let cmd_busy = !matches!(cmd_st, St::Idle);
                let asst_busy = !matches!(asst_st, St::Idle);
                let secondary_busy = cmd_busy || asst_busy;
                let ignore_key = if registered { None } else { hot_cg };

                st = match st {
                    St::Idle => {
                        if edge && !secondary_busy {
                            match phase {
                                Phase::Idle => St::Pressed {
                                    at: Instant::now(),
                                    trigger_up: (!trigger_down).then(Instant::now),
                                    announced: false,
                                    target: capture_target(),
                                    before: if mouse_btn.is_some() || registered {
                                        [false; 128]
                                    } else {
                                        other_keys_snapshot(ignore_key)
                                    },
                                },
                                Phase::Recording => St::Finishing,
                                Phase::Working => St::WaitRelease,
                            }
                        } else {
                            if !secondary_busy && phase == Phase::Recording && key_down(CG_KEY_ESCAPE)
                            {
                                core.send(Cmd::Cancel);
                            }
                            St::Idle
                        }
                    }
                    St::Pressed {
                        at,
                        mut trigger_up,
                        mut announced,
                        target,
                        before,
                    } => {
                        if trigger_down {
                            trigger_up = None;
                        } else if trigger_up.is_none() {
                            trigger_up = Some(Instant::now());
                        }
                        let shortcut = mouse_btn.is_none()
                            && !registered
                            && other_keys_snapshot(ignore_key)
                                .iter()
                                .enumerate()
                                .any(|(code, &pressed)| pressed && !before[code]);
                        let held = trigger_up
                            .unwrap_or_else(Instant::now)
                            .duration_since(at)
                            .as_secs_f32();
                        if shortcut || key_down(CG_KEY_ESCAPE) {
                            if announced {
                                core.send(Cmd::Cancel);
                            }
                            St::WaitRelease
                        } else if !is_down {
                            if locks_recording(held) {
                                if !announced {
                                    core.send(Cmd::Start {
                                        target,
                                        hands_free: true,
                                    });
                                } else {
                                    core.send(Cmd::MarkHandsFree);
                                }
                                St::Locked {
                                    since: Instant::now(),
                                }
                            } else {
                                core.send(Cmd::Finish);
                                St::Idle
                            }
                        } else {
                            if trigger_up.is_none() && !announced && starts_recording(held) {
                                core.send(Cmd::Start {
                                    target,
                                    hands_free: false,
                                });
                                announced = true;
                            }
                            St::Pressed {
                                at,
                                trigger_up,
                                announced,
                                target,
                                before,
                            }
                        }
                    }
                    St::Locked { since } => {
                        if phase == Phase::Idle && since.elapsed().as_secs_f32() > 0.6 {
                            St::Idle
                        } else if key_down(CG_KEY_ESCAPE) {
                            core.send(Cmd::Cancel);
                            St::Idle
                        } else if edge {
                            St::Finishing
                        } else {
                            St::Locked { since }
                        }
                    }
                    St::Finishing => {
                        if key_down(CG_KEY_ESCAPE) {
                            core.send(Cmd::Cancel);
                            St::WaitRelease
                        } else if is_down {
                            St::Finishing
                        } else {
                            core.send(Cmd::Finish);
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
                };

                let dictate_busy = !matches!(st, St::Idle);
                if let Some(cmd_key) = cmd_cg {
                    cmd_st = step_secondary_hotkey(
                        cmd_st,
                        cmd_key,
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
                        },
                    );
                }
                if let Some(asst_key) = asst_cg {
                    let cmd_now_busy = !matches!(cmd_st, St::Idle);
                    asst_st = step_secondary_hotkey(
                        asst_st,
                        asst_key,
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
        });
}

pub(crate) fn delivery_status() -> serde_json::Value {
    serde_json::json!({ "pending": false, "message": "" })
}

pub(crate) fn clipboard_recovery_pending() -> bool {
    false
}

pub(crate) fn restore_delivery_clipboard(_confirmed: bool) -> serde_json::Value {
    serde_json::json!({ "status": "retained", "message": "No clipboard recovery is pending." })
}

pub(crate) fn discard_delivery_clipboard(_confirmed: bool) -> serde_json::Value {
    serde_json::json!({ "status": "retained", "message": "No clipboard recovery is pending." })
}

pub(crate) fn prewarm_clipboard() {}

pub(crate) fn shutdown_clipboard() {}

pub fn single_instance() -> bool {
    static LOCK_FILE: OnceLock<File> = OnceLock::new();
    if LOCK_FILE.get().is_some() {
        return true;
    }
    let path = crate::storage::data_dir().join("draftr.lock");
    let Ok(file) = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(path)
    else {
        return true;
    };
    if unsafe { flock(file.as_raw_fd(), LOCK_EX | LOCK_NB) } == 0 {
        let _ = LOCK_FILE.set(file);
        true
    } else {
        false
    }
}

static CHILD_PIDS: Mutex<Vec<u32>> = Mutex::new(Vec::new());

fn child_pids_file() -> std::path::PathBuf {
    crate::storage::data_dir().join("child-pids.txt")
}

fn persist_child_pids(pids: &[u32]) {
    let path = child_pids_file();
    if pids.is_empty() {
        let _ = std::fs::remove_file(path);
        return;
    }
    let body = pids
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    let _ = std::fs::write(path, body);
}

fn is_managed_helper_path(path: &str) -> bool {
    Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| {
            matches!(
                name,
                "whisper-server"
                    | "llama-server"
                    | "draftr-apple-speech"
                    | "draftr-qwen3-asr-server"
            )
        })
}

pub(crate) fn register_child_pid(pid: u32) {
    if pid == 0 {
        return;
    }
    let mut g = CHILD_PIDS.lock().unwrap_or_else(|e| e.into_inner());
    if !g.contains(&pid) {
        g.push(pid);
        persist_child_pids(&g);
    }
}

pub(crate) fn unregister_child_pid(pid: u32) {
    if pid == 0 {
        return;
    }
    let mut g = CHILD_PIDS.lock().unwrap_or_else(|e| e.into_inner());
    let before = g.len();
    g.retain(|&p| p != pid);
    if g.len() != before {
        persist_child_pids(&g);
    }
}

pub(crate) fn sweep_orphaned_children() {
    const SIGTERM: i32 = 15;
    let path = child_pids_file();
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return;
    };
    for line in raw.lines() {
        let Ok(pid) = line.trim().parse::<u32>() else {
            continue;
        };
        if pid == 0 || pid == std::process::id() {
            continue;
        }
        if process_path_for_pid(pid).is_some_and(|exe| is_managed_helper_path(&exe)) {
            unsafe {
                kill(pid as i32, SIGTERM);
            }
        }
    }
    let _ = std::fs::remove_file(path);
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
pub fn spawn_post_paste_edit_observer<F>(
    _target: Target,
    _pasted_text: String,
    _existing_entries: Vec<crate::dictionary::DictionaryEntry>,
    _on_candidates: F,
) where
    F: FnOnce(Vec<(String, String)>) + Send + 'static,
{
}

#[cfg(test)]
mod macos_tests {
    use super::*;

    #[test]
    fn macos_keycode_and_mouse_mapping_covers_legacy_chords_and_buttons() {
        assert_eq!(vk(Hotkey::RightAlt), 0x3D);
        assert_eq!(vk(Hotkey::RightCtrl), 0x3E);
        assert_eq!(vk(Hotkey::RightShift), 0x3C);
        assert_eq!(vk(Hotkey::Pause), 0x71);
        assert_eq!(vk(Hotkey::ScrollLock), 0x6B);

        assert_eq!(win_vk_to_cg_keycode(b'A' as u32), Some(0x00));
        assert_eq!(win_vk_to_cg_keycode(b'C' as u32), Some(0x08));
        assert_eq!(win_vk_to_cg_keycode(b'V' as u32), Some(0x09));
        assert_eq!(win_vk_to_cg_keycode(0x20), Some(0x31)); // Space
        assert_eq!(win_vk_to_cg_keycode(0x70), Some(0x7A)); // F1
        assert_eq!(win_vk_to_cg_keycode(0x83), Some(0x5A)); // F20
        assert_eq!(win_vk_to_cg_keycode(0x84), None); // F21 unsupported

        assert_eq!(mouse_vk_to_cg_button(VK_MBUTTON), Some(2));
        assert_eq!(mouse_vk_to_cg_button(VK_XBUTTON1), Some(3));
        assert_eq!(mouse_vk_to_cg_button(VK_XBUTTON2), Some(4));
        assert_eq!(mouse_vk_to_cg_button(0), None);
    }

    #[test]
    fn app_name_from_macos_path_extracts_bundle_names() {
        assert_eq!(
            app_name_from_macos_path(
                "/Applications/Visual Studio Code.app/Contents/MacOS/Electron"
            ),
            Some("VS Code".into())
        );
        assert_eq!(
            app_name_from_macos_path("/System/Applications/Notes.app/Contents/MacOS/Notes"),
            Some("Notes".into())
        );
        assert_eq!(
            app_name_from_macos_path("/Applications/Slack.app/Contents/MacOS/Slack"),
            Some("Slack".into())
        );
        assert_eq!(
            app_name_from_macos_path("/usr/local/bin/nvim"),
            Some("nvim".into())
        );
        assert_eq!(app_name_from_macos_path(""), None);
    }

    #[test]
    fn pasteboard_change_count_is_readable_on_macos() {
        assert!(clipboard_sequence().is_some());
    }

    #[test]
    fn managed_helper_path_check_matches_draftr_managed_helpers_only() {
        assert!(is_managed_helper_path(
            "/opt/homebrew/Cellar/llama.cpp/1.1.0/bin/llama-server"
        ));
        assert!(is_managed_helper_path("/opt/homebrew/bin/whisper-server"));
        assert!(is_managed_helper_path(
            "/Users/test/Library/Application Support/Draftr/runtimes/apple-speech/draftr-apple-speech"
        ));
        assert!(is_managed_helper_path(
            "/Users/test/Library/Application Support/Draftr/runtimes/qwen3-asr/draftr-qwen3-asr-server"
        ));
        assert!(!is_managed_helper_path("/usr/bin/draftr-apple-speech-other"));
        assert!(!is_managed_helper_path("/usr/bin/ssh"));
        assert!(!is_managed_helper_path(
            "/Applications/Notes.app/Contents/MacOS/Notes"
        ));
        assert!(!is_managed_helper_path(""));
    }
}
