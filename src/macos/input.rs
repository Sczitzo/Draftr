//! macOS global hotkey & mouse-button listener via a non-blocking `CGEventTap`,
//! plus hotkey validation/persistence and `Target` modifier state queries.

use super::paste::capture_target;
use crate::engine::{Cmd, Core, Phase};
use crate::storage::{self, Hotkey};
use crate::winput::{
    binding, exceeds_recording_limit, locks_recording, resolve_assistant_hotkey,
    resolve_command_hotkey, starts_recording, Binding, Target, VK_MBUTTON, VK_XBUTTON1,
    VK_XBUTTON2,
};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const K_CG_SESSION_EVENT_TAP: u32 = 1;
const K_CG_HEAD_INSERT_EVENT_TAP: u32 = 0;
const K_CG_EVENT_TAP_OPTION_LISTEN_ONLY: u32 = 1;
const K_CG_EVENT_SOURCE_STATE_COMBINED: i32 = 1;

const K_CG_EVENT_KEY_DOWN: u32 = 10;
const K_CG_EVENT_KEY_UP: u32 = 11;
const K_CG_EVENT_FLAGS_CHANGED: u32 = 12;
const K_CG_EVENT_OTHER_MOUSE_DOWN: u32 = 25;
const K_CG_EVENT_OTHER_MOUSE_UP: u32 = 26;
const K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT: u32 = 0xFFFF_FFFE;
const K_CG_EVENT_TAP_DISABLED_BY_USER_INPUT: u32 = 0xFFFF_FFFF;

const K_CG_MOUSE_EVENT_BUTTON_NUMBER: u32 = 3;
const K_CG_KEYBOARD_EVENT_KEYCODE: u32 = 9;

const K_CG_EVENT_FLAG_MASK_SHIFT: u64 = 0x0002_0000;
const K_CG_EVENT_FLAG_MASK_CONTROL: u64 = 0x0004_0000;
const K_CG_EVENT_FLAG_MASK_ALTERNATE: u64 = 0x0008_0000;
const K_CG_EVENT_FLAG_MASK_COMMAND: u64 = 0x0010_0000;
const K_CG_EVENT_FLAG_MASK_SECONDARY_FN: u64 = 0x0080_0000;

const NX_DEVICELCTLKEYMASK: u64 = 0x0000_0001;
const NX_DEVICERSHIFTKEYMASK: u64 = 0x0000_0004;
const NX_DEVICERCMDKEYMASK: u64 = 0x0000_0010;
const NX_DEVICERALTKEYMASK: u64 = 0x0000_0040;
const NX_DEVICERCTLKEYMASK: u64 = 0x0000_2000;

const K_CF_RUN_LOOP_RUN_TIMED_OUT: i32 = 3;

const SECURE_INPUT: &str = "Your talk key is paused. Another app has locked the keyboard, which happens in password boxes and in Terminal's Secure Keyboard Entry. It works again when you leave that app.";

const K_VK_MAC_ESCAPE: u16 = 0x35;
const K_VK_MAC_RIGHT_CMD: u16 = 0x36;
const K_VK_MAC_LEFT_CTRL: u16 = 0x3B;
const K_VK_MAC_RIGHT_SHIFT: u16 = 0x3C;
const K_VK_MAC_RIGHT_ALT: u16 = 0x3D;
const K_VK_MAC_RIGHT_CTRL: u16 = 0x3E;
const K_VK_MAC_FN: u16 = 0x3F;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventTapCreate(
        tap: u32,
        place: u32,
        options: u32,
        events_of_interest: u64,
        callback: extern "C" fn(*mut c_void, u32, *mut c_void, *mut c_void) -> *mut c_void,
        user_info: *mut c_void,
    ) -> *mut c_void;
    fn CGEventTapEnable(tap: *mut c_void, enable: bool);
    fn CGEventGetFlags(event: *mut c_void) -> u64;
    fn CGEventGetIntegerValueField(event: *mut c_void, field: u32) -> i64;
    fn CGEventSourceFlagsState(state_id: i32) -> u64;
    fn CGEventSourceKeyState(state_id: i32, key: u16) -> bool;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFRunLoopCommonModes: *const c_void;
    static kCFRunLoopDefaultMode: *const c_void;
    fn CFMachPortCreateRunLoopSource(
        allocator: *const c_void,
        port: *mut c_void,
        order: isize,
    ) -> *mut c_void;
    fn CFRunLoopGetCurrent() -> *mut c_void;
    fn CFRunLoopAddSource(rl: *mut c_void, source: *mut c_void, mode: *const c_void);
    fn CFRunLoopRunInMode(mode: *const c_void, seconds: f64, return_after_source_handled: u8) -> i32;
    fn CFMachPortInvalidate(port: *mut c_void);
    fn CFRelease(cf: *const c_void);
}

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn IsSecureEventInputEnabled() -> bool;
}

pub type Assessment = (&'static str, &'static str);

#[derive(Clone, Copy, Debug)]
enum TapSignal {
    Key { down: bool, keycode: u16, flags: u64 },
    Flags { keycode: u16, flags: u64 },
    Mouse { down: bool, button: i64 },
}

struct TapContext {
    tx: mpsc::SyncSender<TapSignal>,
    tap: std::sync::atomic::AtomicPtr<c_void>,
}

static LIVE_FLAGS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static TAP_ACTIVE: AtomicBool = AtomicBool::new(false);
static HOTKEY_CONTROL: OnceLock<Mutex<()>> = OnceLock::new();

pub(crate) fn modifiers_down() -> bool {
    let flags = unsafe { CGEventSourceFlagsState(K_CG_EVENT_SOURCE_STATE_COMBINED) };
    (flags
        & (K_CG_EVENT_FLAG_MASK_SHIFT
            | K_CG_EVENT_FLAG_MASK_CONTROL
            | K_CG_EVENT_FLAG_MASK_ALTERNATE
            | K_CG_EVENT_FLAG_MASK_COMMAND))
        != 0
}

fn key_state(keycode: u16) -> bool {
    unsafe { CGEventSourceKeyState(K_CG_EVENT_SOURCE_STATE_COMBINED, keycode) }
}

fn hotkey_mac_keycode(h: Hotkey) -> u16 {
    match h {
        Hotkey::RightAlt => K_VK_MAC_RIGHT_ALT,
        Hotkey::RightCommand => K_VK_MAC_RIGHT_CMD,
        Hotkey::RightShift => K_VK_MAC_RIGHT_SHIFT,
        Hotkey::FnKey => K_VK_MAC_FN,
        Hotkey::LeftCtrl => K_VK_MAC_LEFT_CTRL,
        Hotkey::RightCtrl => K_VK_MAC_RIGHT_CTRL,
        Hotkey::Pause | Hotkey::ScrollLock => 0,
    }
}

fn hotkey_device_mask(h: Hotkey) -> u64 {
    match h {
        Hotkey::RightAlt => NX_DEVICERALTKEYMASK,
        Hotkey::RightCommand => NX_DEVICERCMDKEYMASK,
        Hotkey::RightShift => NX_DEVICERSHIFTKEYMASK,
        Hotkey::FnKey => K_CG_EVENT_FLAG_MASK_SECONDARY_FN,
        Hotkey::LeftCtrl => NX_DEVICELCTLKEYMASK,
        Hotkey::RightCtrl => NX_DEVICERCTLKEYMASK,
        Hotkey::Pause | Hotkey::ScrollLock => 0,
    }
}

fn hotkey_generic_mask(h: Hotkey) -> u64 {
    match h {
        Hotkey::RightAlt => K_CG_EVENT_FLAG_MASK_ALTERNATE,
        Hotkey::RightCommand => K_CG_EVENT_FLAG_MASK_COMMAND,
        Hotkey::RightShift => K_CG_EVENT_FLAG_MASK_SHIFT,
        Hotkey::FnKey => K_CG_EVENT_FLAG_MASK_SECONDARY_FN,
        Hotkey::LeftCtrl | Hotkey::RightCtrl => K_CG_EVENT_FLAG_MASK_CONTROL,
        Hotkey::Pause | Hotkey::ScrollLock => 0,
    }
}

fn is_hotkey_down(h: Hotkey, flags: u64) -> bool {
    let dev = hotkey_device_mask(h);
    if dev == 0 {
        return false;
    }
    if (flags & dev) != 0 {
        return true;
    }
    // Fallback if a third-party keyboard driver sets only the generic modifier flag.
    let gen = hotkey_generic_mask(h);
    let kc = hotkey_mac_keycode(h);
    kc != 0 && (flags & gen) != 0 && key_state(kc)
}

fn vk_to_mac_keycode(vk: u32) -> Option<u16> {
    let kc = match vk {
        0x41 => 0x00, // A
        0x53 => 0x01, // S
        0x44 => 0x02, // D
        0x46 => 0x03, // F
        0x48 => 0x04, // H
        0x47 => 0x05, // G
        0x5A => 0x06, // Z
        0x58 => 0x07, // X
        0x43 => 0x08, // C
        0x56 => 0x09, // V
        0x42 => 0x0B, // B
        0x51 => 0x0C, // Q
        0x57 => 0x0D, // W
        0x45 => 0x0E, // E
        0x52 => 0x0F, // R
        0x59 => 0x10, // Y
        0x54 => 0x11, // T
        0x31 => 0x12, // 1
        0x32 => 0x13, // 2
        0x33 => 0x14, // 3
        0x34 => 0x15, // 4
        0x36 => 0x16, // 6
        0x35 => 0x17, // 5
        0x39 => 0x19, // 9
        0x37 => 0x1A, // 7
        0x38 => 0x1C, // 8
        0x30 => 0x1D, // 0
        0x4F => 0x1F, // O
        0x55 => 0x20, // U
        0x49 => 0x22, // I
        0x50 => 0x23, // P
        0x0D => 0x24, // Return
        0x4C => 0x25, // L
        0x4A => 0x26, // J
        0x4B => 0x28, // K
        0x4E => 0x2D, // N
        0x4D => 0x2E, // M
        0x20 => 0x31, // Space
        0x08 => 0x33, // Delete / Backspace
        0x70 => 0x7A, // F1
        0x71 => 0x78, // F2
        0x72 => 0x63, // F3
        0x73 => 0x76, // F4
        0x74 => 0x60, // F5
        0x75 => 0x61, // F6
        0x76 => 0x62, // F7
        0x77 => 0x64, // F8
        0x78 => 0x65, // F9
        0x79 => 0x6D, // F10
        0x7A => 0x67, // F11
        0x7B => 0x6F, // F12
        0x7C => 0x69, // F13
        0x7D => 0x6B, // F14
        0x7E => 0x71, // F15
        0x7F => 0x6A, // F16
        0x80 => 0x40, // F17
        0x81 => 0x4F, // F18
        0x82 => 0x50, // F19
        0x83 => 0x5A, // F20
        0x24 => 0x73, // Home
        0x21 => 0x74, // PageUp
        0x2E => 0x75, // ForwardDelete
        0x23 => 0x77, // End
        0x22 => 0x79, // PageDown
        0x25 => 0x7B, // LeftArrow
        0x27 => 0x7C, // RightArrow
        0x28 => 0x7D, // DownArrow
        0x26 => 0x7E, // UpArrow
        _ => return None,
    };
    Some(kc)
}

fn mouse_button_number(vk: i32) -> Option<i64> {
    match vk {
        VK_MBUTTON => Some(2),
        VK_XBUTTON1 => Some(3),
        VK_XBUTTON2 => Some(4),
        _ => None,
    }
}

fn mac_modifier_mask(modifiers: u32) -> u64 {
    let mut mask = 0_u64;
    if modifiers & 1 != 0 {
        mask |= K_CG_EVENT_FLAG_MASK_ALTERNATE;
    }
    if modifiers & 2 != 0 {
        mask |= K_CG_EVENT_FLAG_MASK_CONTROL;
    }
    if modifiers & 4 != 0 {
        mask |= K_CG_EVENT_FLAG_MASK_SHIFT;
    }
    if modifiers & 8 != 0 {
        mask |= K_CG_EVENT_FLAG_MASK_COMMAND;
    }
    mask
}

fn usage_check(value: &str, parsed: Binding) -> Assessment {
    if matches!(parsed, Binding::MouseButton(_)) {
        return (
            "warning",
            "Other apps may still see this mouse button. Use a button they do not need.",
        );
    }
    let Binding::Registered { modifiers, key } = parsed else {
        return ("clear", "");
    };
    if matches!(value, "ctrl+c" | "cmd+c") {
        return (
            "warning",
            "Overrides Copy and pauses Draftr Command Mode while bound.",
        );
    }
    if matches!(value, "ctrl+space" | "cmd+space") {
        return (
            "warning",
            "This shortcut is common on macOS (Spotlight or input source switching). Using it here can conflict.",
        );
    }
    if matches!(
        value,
        "cmd+1"
            | "cmd+2"
            | "cmd+3"
            | "cmd+4"
            | "cmd+k"
            | "cmd+s"
            | "cmd+enter"
            | "ctrl+1"
            | "ctrl+2"
            | "ctrl+3"
            | "ctrl+4"
            | "ctrl+k"
            | "ctrl+s"
            | "ctrl+enter"
    ) {
        return (
            "warning",
            "Draftr already uses this shortcut. Using it for dictation takes priority.",
        );
    }
    if modifiers == 8 && (b"ACDFHKNOPQRSTVWXZ".iter().any(|b| u32::from(*b) == key)) {
        return (
            "warning",
            "This Command shortcut is common in macOS apps. Using it here can conflict.",
        );
    }
    if matches!(modifiers, 0 | 1 | 4) && !(0x70..=0x87).contains(&key) {
        return (
            "warning",
            "This shortcut is common in other apps. Using it here can override typing.",
        );
    }
    ("clear", "")
}

pub fn is_escape_down() -> bool {
    key_state(K_VK_MAC_ESCAPE)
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
            Binding::Registered { .. } | Binding::MouseButton(_),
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

pub fn check_hotkey_for_slot(
    core: &Core,
    slot: crate::settings_bridge::HotkeySlot,
    choice: &str,
) -> Assessment {
    use crate::settings_bridge::HotkeySlot;
    let Some(parsed) = binding(choice) else {
        return (
            "blocked",
            "Choose a supported macOS key combination or preset.",
        );
    };
    if matches!(parsed, Binding::Controller(_)) {
        return ("blocked", "Controller bindings are only supported on Windows.");
    }
    if matches!(slot, HotkeySlot::CommandMode | HotkeySlot::ScreenAssistant)
        && !matches!(parsed, Binding::Legacy(_))
    {
        return ("blocked", "Choose one of the single-key presets for this slot.");
    }
    if let Binding::Registered { key, .. } = parsed {
        if vk_to_mac_keycode(key).is_none() {
            return ("blocked", "That key is not supported on macOS.");
        }
    }
    let settings = core.settings.lock().unwrap().clone();
    if let Some(other) = crate::settings_bridge::hotkey_conflict_role(choice, &settings, slot) {
        return match other {
            "Dictate & Paste" => ("blocked", "Already used by Dictate & Paste."),
            "Dictate, Clean & Paste" => ("blocked", "Already used by Dictate, Clean & Paste."),
            "Command Mode" => ("blocked", "Already used by Command Mode."),
            "Screen Assistant" => ("blocked", "Already used by Screen Assistant."),
            _ => ("blocked", "Already used by another shortcut."),
        };
    }
    usage_check(choice, parsed)
}

pub fn save_hotkey_for_slot(
    core: &Core,
    slot: crate::settings_bridge::HotkeySlot,
    choice: &str,
    warning_acknowledged: bool,
) -> bool {
    let _guard = HOTKEY_CONTROL
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap();
    if core.phase() != Phase::Idle {
        return false;
    }
    let check = check_hotkey_for_slot(core, slot, choice);
    if check.0 == "blocked" || (check.0 == "warning" && !warning_acknowledged) {
        return false;
    }
    let Some(parsed) = binding(choice) else {
        return false;
    };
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
        match res {
            Ok(persisted) if ok => {
                *core.settings.lock().unwrap() = persisted;
                core.set_shortcut_error("");
                return true;
            }
            _ => return false,
        }
    }
    *core.settings.lock().unwrap() = proposed;
    core.set_shortcut_error("");
    true
}

pub fn clear_clean_hotkey(core: &Core) -> bool {
    let _guard = HOTKEY_CONTROL
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap();
    if core.phase() != Phase::Idle {
        return false;
    }
    if !core.preview && !core.settings_read_only.load(Ordering::Acquire) {
        let res = storage::mutate_settings_locked(|disk| {
            disk.clean_hotkey = None;
        });
        return match res {
            Ok(persisted) => {
                *core.settings.lock().unwrap() = persisted;
                true
            }
            Err(_) => false,
        };
    }
    core.settings.lock().unwrap().clean_hotkey = None;
    true
}

extern "C" fn event_tap_callback(
    _proxy: *mut c_void,
    event_type: u32,
    event: *mut c_void,
    user_info: *mut c_void,
) -> *mut c_void {
    if user_info.is_null() {
        return event;
    }
    let ctx = unsafe { &*(user_info as *const TapContext) };
    if event_type == K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT
        || event_type == K_CG_EVENT_TAP_DISABLED_BY_USER_INPUT
    {
        let tap = ctx.tap.load(Ordering::Acquire);
        if !tap.is_null() {
            unsafe { CGEventTapEnable(tap, true) };
        }
        return event;
    }
    if event.is_null() {
        return event;
    }
    let flags = unsafe { CGEventGetFlags(event) };
    LIVE_FLAGS.store(flags, Ordering::Relaxed);
    let sig = match event_type {
        K_CG_EVENT_FLAGS_CHANGED => {
            let keycode = unsafe { CGEventGetIntegerValueField(event, K_CG_KEYBOARD_EVENT_KEYCODE) } as u16;
            Some(TapSignal::Flags { keycode, flags })
        }
        K_CG_EVENT_KEY_DOWN => {
            let keycode = unsafe { CGEventGetIntegerValueField(event, K_CG_KEYBOARD_EVENT_KEYCODE) } as u16;
            Some(TapSignal::Key {
                down: true,
                keycode,
                flags,
            })
        }
        K_CG_EVENT_KEY_UP => {
            let keycode = unsafe { CGEventGetIntegerValueField(event, K_CG_KEYBOARD_EVENT_KEYCODE) } as u16;
            Some(TapSignal::Key {
                down: false,
                keycode,
                flags,
            })
        }
        K_CG_EVENT_OTHER_MOUSE_DOWN => {
            let button = unsafe { CGEventGetIntegerValueField(event, K_CG_MOUSE_EVENT_BUTTON_NUMBER) };
            Some(TapSignal::Mouse { down: true, button })
        }
        K_CG_EVENT_OTHER_MOUSE_UP => {
            let button = unsafe { CGEventGetIntegerValueField(event, K_CG_MOUSE_EVENT_BUTTON_NUMBER) };
            Some(TapSignal::Mouse { down: false, button })
        }
        _ => None,
    };
    if let Some(s) = sig {
        let _ = ctx.tx.try_send(s);
    }
    event
}

/// Whether macOS lets Draftr hear keys right now. After the permission is taken away, macOS keeps
/// telling an open app that it has it, and only opening a new listener shows the truth.
/// Ask only while `accessibility_trusted` says yes: without the permission this makes macOS ask.
pub(super) fn can_listen() -> bool {
    extern "C" fn ignore(_: *mut c_void, _: u32, event: *mut c_void, _: *mut c_void) -> *mut c_void {
        event
    }
    unsafe {
        let tap = CGEventTapCreate(
            K_CG_SESSION_EVENT_TAP,
            K_CG_HEAD_INSERT_EVENT_TAP,
            K_CG_EVENT_TAP_OPTION_LISTEN_ONLY,
            1_u64 << K_CG_EVENT_KEY_DOWN,
            ignore,
            std::ptr::null_mut(),
        );
        if tap.is_null() {
            return false;
        }
        CGEventTapEnable(tap, false);
        CFMachPortInvalidate(tap);
        CFRelease(tap);
    }
    true
}

fn spawn_event_tap_loop(core: Arc<Core>, tx: mpsc::SyncSender<TapSignal>) {
    let _ = std::thread::Builder::new()
        .name("draftr-cgeventtap".into())
        .spawn(move || {
            loop {
                // `permissions::watch` asks for it, and the screens say what is missing.
                if !super::permissions::keys_work() {
                    TAP_ACTIVE.store(false, Ordering::Release);
                    core.set_shortcut_error("");
                    std::thread::sleep(Duration::from_secs(2));
                    continue;
                }
                let mask = (1_u64 << K_CG_EVENT_KEY_DOWN)
                    | (1_u64 << K_CG_EVENT_KEY_UP)
                    | (1_u64 << K_CG_EVENT_FLAGS_CHANGED)
                    | (1_u64 << K_CG_EVENT_OTHER_MOUSE_DOWN)
                    | (1_u64 << K_CG_EVENT_OTHER_MOUSE_UP);
                let ctx = Box::new(TapContext {
                    tx: tx.clone(),
                    tap: std::sync::atomic::AtomicPtr::new(std::ptr::null_mut()),
                });
                let ctx_ptr = Box::into_raw(ctx);
                let tap = unsafe {
                    CGEventTapCreate(
                        K_CG_SESSION_EVENT_TAP,
                        K_CG_HEAD_INSERT_EVENT_TAP,
                        K_CG_EVENT_TAP_OPTION_LISTEN_ONLY,
                        mask,
                        event_tap_callback,
                        ctx_ptr.cast(),
                    )
                };
                if tap.is_null() {
                    unsafe { drop(Box::from_raw(ctx_ptr)) };
                    TAP_ACTIVE.store(false, Ordering::Release);
                    core.set_shortcut_error(
                        "macOS isn't letting Draftr notice your talk key yet. Quit Draftr and open it again.",
                    );
                    std::thread::sleep(Duration::from_secs(2));
                    continue;
                }
                unsafe { (*ctx_ptr).tap.store(tap, Ordering::Release) };
                let src = unsafe { CFMachPortCreateRunLoopSource(std::ptr::null(), tap, 0) };
                if src.is_null() {
                    unsafe {
                        CFMachPortInvalidate(tap);
                        CFRelease(tap);
                        drop(Box::from_raw(ctx_ptr));
                    }
                    std::thread::sleep(Duration::from_secs(2));
                    continue;
                }
                TAP_ACTIVE.store(true, Ordering::Release);
                core.set_shortcut_error("");
                unsafe {
                    let rl = CFRunLoopGetCurrent();
                    CFRunLoopAddSource(rl, src, kCFRunLoopCommonModes);
                    CGEventTapEnable(tap, true);
                    // macOS doesn't say when the permission is taken away, so look up every second.
                    // `watch` does the asking: this thread hears every key and must never wait.
                    while CFRunLoopRunInMode(kCFRunLoopDefaultMode, 1.0, 0) == K_CF_RUN_LOOP_RUN_TIMED_OUT
                        && super::permissions::keys_allowed()
                    {}
                    // This also takes it off the run loop, so nothing late can still use `ctx_ptr`.
                    CGEventTapEnable(tap, false);
                    CFMachPortInvalidate(tap);
                    CFRelease(src);
                    CFRelease(tap);
                    drop(Box::from_raw(ctx_ptr));
                }
                TAP_ACTIVE.store(false, Ordering::Release);
                std::thread::sleep(Duration::from_secs(1));
            }
        });
}

enum St {
    Idle,
    Pressed {
        at: Instant,
        trigger_up: Option<Instant>,
        announced: bool,
        target: Option<Target>,
        chord_used: bool,
    },
    Locked {
        since: Instant,
    },
    Finishing,
    WaitRelease,
}

#[allow(clippy::too_many_arguments)]
fn step_secondary(
    st: St,
    key_down: bool,
    key_edge: bool,
    other_key_pressed: bool,
    esc_down: bool,
    other_busy: bool,
    phase: Phase,
    core: &Core,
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
                        chord_used: false,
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
            mut chord_used,
        } => {
            if key_down {
                trigger_up = None;
            } else if trigger_up.is_none() {
                trigger_up = Some(Instant::now());
            }
            if other_key_pressed {
                chord_used = true;
            }
            let held = trigger_up
                .unwrap_or_else(Instant::now)
                .duration_since(at)
                .as_secs_f32();
            if chord_used || esc_down {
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
                    chord_used,
                }
            }
        }
        St::Locked { since } => {
            if phase != Phase::Recording && since.elapsed().as_secs_f32() > 0.6 {
                St::Idle
            } else if esc_down {
                core.send(Cmd::Cancel);
                St::Idle
            } else if key_edge {
                St::Finishing
            } else {
                St::Locked { since }
            }
        }
        St::Finishing => {
            if esc_down {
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum MacDictationBind {
    Legacy(Hotkey),
    Registered(u32, u16),
    Mouse(i64),
}

fn resolve_mac_dictation_bind(choice: Option<&str>, fallback: Option<Hotkey>) -> Option<MacDictationBind> {
    match choice.and_then(binding) {
        Some(Binding::Legacy(hk)) => Some(MacDictationBind::Legacy(hk)),
        Some(Binding::Registered { modifiers, key }) => {
            vk_to_mac_keycode(key).map(|kc| MacDictationBind::Registered(modifiers, kc))
        }
        Some(Binding::MouseButton(vk)) => mouse_button_number(vk).map(MacDictationBind::Mouse),
        Some(Binding::Controller(_)) => None,
        None => fallback.map(MacDictationBind::Legacy),
    }
}

#[allow(clippy::too_many_arguments)]
fn step_dictation(
    st: St,
    trigger_down: bool,
    is_down: bool,
    edge: bool,
    is_legacy: bool,
    other_key_down: bool,
    esc_now: bool,
    other_busy: bool,
    stacked_messages: bool,
    phase: Phase,
    core: &Core,
    make_start: impl Fn(Option<Target>, bool) -> Cmd,
) -> St {
    match st {
        St::Idle => {
            if edge && !other_busy {
                match phase {
                    Phase::Idle => St::Pressed {
                        at: Instant::now(),
                        trigger_up: (!trigger_down).then(Instant::now),
                        announced: false,
                        target: capture_target(),
                        chord_used: false,
                    },
                    Phase::Recording => St::Finishing,
                    Phase::Working => {
                        if stacked_messages && core.can_accept_stacked_start() {
                            let target = capture_target();
                            if !target.is_some_and(Target::is_ours) {
                                St::Pressed {
                                    at: Instant::now(),
                                    trigger_up: (!trigger_down).then(Instant::now),
                                    announced: false,
                                    target,
                                    chord_used: false,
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
                if !other_busy && phase == Phase::Recording && esc_now {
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
            mut chord_used,
        } => {
            if trigger_down {
                trigger_up = None;
            } else if trigger_up.is_none() {
                trigger_up = Some(Instant::now());
            }
            if is_legacy && other_key_down {
                chord_used = true;
            }
            let held = trigger_up
                .unwrap_or_else(Instant::now)
                .duration_since(at)
                .as_secs_f32();
            if chord_used || esc_now {
                if announced {
                    core.send(Cmd::Cancel);
                }
                St::WaitRelease
            } else if !is_down {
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
                    chord_used,
                }
            }
        }
        St::Locked { since } => {
            if phase != Phase::Recording && since.elapsed().as_secs_f32() > 0.6 {
                St::Idle
            } else if esc_now {
                core.send(Cmd::Cancel);
                St::Idle
            } else if edge {
                St::Finishing
            } else {
                St::Locked { since }
            }
        }
        St::Finishing => {
            if esc_now {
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
    }
}

pub fn spawn_hotkey_thread(core: Arc<Core>) {
    static STARTED: OnceLock<()> = OnceLock::new();
    if STARTED.set(()).is_err() {
        return;
    }
    let (tx, rx) = mpsc::sync_channel::<TapSignal>(256);
    spawn_event_tap_loop(core.clone(), tx);

    let _ = std::thread::Builder::new()
        .name("draftr-hotkey-mac".into())
        .spawn(move || {
            let mut st = St::WaitRelease;
            let mut was_down = false;
            let mut clean_st = St::WaitRelease;
            let mut clean_was_down = false;
            let mut cmd_st = St::WaitRelease;
            let mut cmd_was_down = false;
            let mut asst_st = St::WaitRelease;
            let mut asst_was_down = false;
            let mut esc_was_down = false;

            let mut active_mouse_down: Option<i64> = None;
            let mut active_plain_reg_down = false;
            let mut active_clean_reg_down = false;
            let mut latest_flags = unsafe { CGEventSourceFlagsState(K_CG_EVENT_SOURCE_STATE_COMBINED) };

            loop {
                std::thread::sleep(Duration::from_millis(8));

                let (plain_bind, clean_bind, cmd_hot, asst_hot, stacked_messages) = {
                    let s = core.settings.lock().unwrap();
                    let cmd_hot = resolve_command_hotkey(
                        s.command_hotkey,
                        s.hotkey,
                        s.registered_hotkey.as_deref(),
                        None,
                    );
                    let asst_hot = resolve_assistant_hotkey(
                        s.assistant_hotkey,
                        s.command_hotkey,
                        s.hotkey,
                        s.registered_hotkey.as_deref(),
                        None,
                    );
                    let plain_bind =
                        resolve_mac_dictation_bind(s.registered_hotkey.as_deref(), Some(s.hotkey));
                    let clean_bind = None;
                    (plain_bind, clean_bind, cmd_hot, asst_hot, s.stacked_messages)
                };

                let plain_reg = match plain_bind {
                    Some(MacDictationBind::Registered(m, kc)) => Some((m, kc)),
                    _ => None,
                };
                let clean_reg = match clean_bind {
                    Some(MacDictationBind::Registered(m, kc)) => Some((m, kc)),
                    _ => None,
                };
                let plain_mouse = match plain_bind {
                    Some(MacDictationBind::Mouse(b)) => Some(b),
                    _ => None,
                };
                let clean_mouse = match clean_bind {
                    Some(MacDictationBind::Mouse(b)) => Some(b),
                    _ => None,
                };

                let mut other_key_down = false;
                let mut plain_reg_edge = false;
                let mut clean_reg_edge = false;
                while let Ok(sig) = rx.try_recv() {
                    match sig {
                        TapSignal::Flags { flags, .. } => {
                            latest_flags = flags;
                        }
                        TapSignal::Key { down, keycode, flags } => {
                            latest_flags = flags;
                            if down && keycode != K_VK_MAC_ESCAPE {
                                let matches_plain = plain_reg.is_some_and(|(_, kc)| kc == keycode);
                                let matches_clean = clean_reg.is_some_and(|(_, kc)| kc == keycode);
                                if !matches_plain && !matches_clean {
                                    other_key_down = true;
                                }
                            }
                            let relevant = flags
                                & (K_CG_EVENT_FLAG_MASK_SHIFT
                                    | K_CG_EVENT_FLAG_MASK_CONTROL
                                    | K_CG_EVENT_FLAG_MASK_ALTERNATE
                                    | K_CG_EVENT_FLAG_MASK_COMMAND);
                            if let Some((mods, reg_kc)) = plain_reg {
                                if keycode == reg_kc {
                                    if down {
                                        if relevant == mac_modifier_mask(mods) && !active_plain_reg_down {
                                            active_plain_reg_down = true;
                                            plain_reg_edge = true;
                                        }
                                    } else {
                                        active_plain_reg_down = false;
                                    }
                                }
                            }
                            if let Some((mods, reg_kc)) = clean_reg {
                                if keycode == reg_kc {
                                    if down {
                                        if relevant == mac_modifier_mask(mods) && !active_clean_reg_down {
                                            active_clean_reg_down = true;
                                            clean_reg_edge = true;
                                        }
                                    } else {
                                        active_clean_reg_down = false;
                                    }
                                }
                            }
                        }
                        TapSignal::Mouse { down, button } => {
                            if Some(button) == plain_mouse || Some(button) == clean_mouse {
                                active_mouse_down = down.then_some(button);
                            }
                        }
                    }
                }

                let secure = unsafe { IsSecureEventInputEnabled() };
                if secure && TAP_ACTIVE.load(Ordering::Relaxed) {
                    core.set_shortcut_error(SECURE_INPUT);
                } else if !secure && TAP_ACTIVE.load(Ordering::Relaxed) {
                    let cur_err = core.shared.lock().unwrap().shortcut_error.clone();
                    if cur_err == SECURE_INPUT {
                        core.set_shortcut_error("");
                    }
                }

                if core.capture_paused.load(Ordering::Acquire) {
                    st = St::WaitRelease;
                    clean_st = St::WaitRelease;
                    cmd_st = St::WaitRelease;
                    asst_st = St::WaitRelease;
                    was_down = true;
                    clean_was_down = true;
                    cmd_was_down = true;
                    asst_was_down = true;
                    active_plain_reg_down = false;
                    active_clean_reg_down = false;
                    esc_was_down = key_state(K_VK_MAC_ESCAPE);
                    continue;
                }

                let esc_now = key_state(K_VK_MAC_ESCAPE);
                let esc_edge = esc_now && !esc_was_down;
                esc_was_down = esc_now;

                let phase = core.phase();
                if phase != Phase::Recording && esc_edge {
                    if core.assistant_active() {
                        core.cancel_assistant_stream();
                    } else if core.tts_speaking() {
                        core.stop_tts();
                    }
                }

                if phase == Phase::Recording {
                    let started = core.shared.lock().unwrap().started;
                    if started.is_some_and(|t| exceeds_recording_limit(t.elapsed().as_secs_f32())) {
                        core.send(Cmd::Finish);
                        st = St::Idle;
                        clean_st = St::Idle;
                        cmd_st = St::Idle;
                        asst_st = St::Idle;
                        continue;
                    }
                }

                let sample_dictation = |bind: Option<MacDictationBind>,
                                        reg_down: bool,
                                        reg_edge: bool,
                                        prev_down: &mut bool|
                 -> (bool, bool, bool) {
                    let (t_down, down, edge) = match bind {
                        Some(MacDictationBind::Registered(mods, _)) => {
                            let req = mac_modifier_mask(mods);
                            let mods_held = (latest_flags & req) != 0;
                            (reg_down, reg_down || mods_held, reg_edge)
                        }
                        Some(MacDictationBind::Mouse(btn)) => {
                            let d = active_mouse_down == Some(btn);
                            let e = d && !*prev_down;
                            (d, d, e)
                        }
                        Some(MacDictationBind::Legacy(hk)) => {
                            let d = is_hotkey_down(hk, latest_flags);
                            let e = d && !*prev_down;
                            (d, d, e)
                        }
                        None => (false, false, false),
                    };
                    *prev_down = down;
                    (t_down, down, edge)
                };

                let (trigger_down, is_down, edge) =
                    sample_dictation(plain_bind, active_plain_reg_down, plain_reg_edge, &mut was_down);
                let (clean_trigger_down, clean_is_down, clean_edge) =
                    sample_dictation(clean_bind, active_clean_reg_down, clean_reg_edge, &mut clean_was_down);
                if clean_bind.is_none() {
                    clean_st = St::Idle;
                }

                let cmd_down = cmd_hot.is_some_and(|h| is_hotkey_down(h, latest_flags));
                let cmd_edge = cmd_down && !cmd_was_down;
                cmd_was_down = cmd_down;
                if cmd_hot.is_none() {
                    cmd_st = St::Idle;
                }

                let asst_down = asst_hot.is_some_and(|h| is_hotkey_down(h, latest_flags));
                let asst_edge = asst_down && !asst_was_down;
                asst_was_down = asst_down;
                if asst_hot.is_none() {
                    asst_st = St::Idle;
                }

                let clean_busy = !matches!(clean_st, St::Idle);
                let cmd_busy = !matches!(cmd_st, St::Idle);
                let asst_busy = !matches!(asst_st, St::Idle);
                st = step_dictation(
                    st,
                    trigger_down,
                    is_down,
                    edge,
                    matches!(plain_bind, Some(MacDictationBind::Legacy(_))),
                    other_key_down,
                    esc_now,
                    clean_busy || cmd_busy || asst_busy,
                    stacked_messages,
                    phase,
                    &core,
                    |target, hands_free| Cmd::StartPlain { target, hands_free },
                );

                let plain_busy = !matches!(st, St::Idle);
                if clean_bind.is_some() {
                    clean_st = step_dictation(
                        clean_st,
                        clean_trigger_down,
                        clean_is_down,
                        clean_edge,
                        matches!(clean_bind, Some(MacDictationBind::Legacy(_))),
                        other_key_down,
                        esc_now,
                        plain_busy || cmd_busy || asst_busy,
                        stacked_messages,
                        phase,
                        &core,
                        |target, hands_free| Cmd::StartClean { target, hands_free },
                    );
                }

                let dictate_busy = !matches!(st, St::Idle) || !matches!(clean_st, St::Idle);
                if cmd_hot.is_some() {
                    cmd_st = step_secondary(
                        cmd_st,
                        cmd_down,
                        cmd_edge,
                        other_key_down,
                        esc_now,
                        dictate_busy || asst_busy,
                        phase,
                        &core,
                        |target, hands_free| Cmd::StartCommand {
                            target,
                            selected_text: None,
                            hands_free,
                            smart: false,
                        },
                    );
                }
                if asst_hot.is_some() {
                    let cmd_now_busy = !matches!(cmd_st, St::Idle);
                    asst_st = step_secondary(
                        asst_st,
                        asst_down,
                        asst_edge,
                        other_key_down,
                        esc_now,
                        dictate_busy || cmd_now_busy,
                        phase,
                        &core,
                        |target, hands_free| Cmd::StartAssistant { target, hands_free },
                    );
                }
            }
        });
}
