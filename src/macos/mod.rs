//! macOS-native platform helpers (Accessibility trust, Reduced Motion, System Settings links,
//! single-instance file lock + Unix domain socket, and Cocoa/CoreFoundation links).

pub mod input;
pub mod paste;
pub mod permissions;

use objc2::encode::{Encode, Encoding, RefEncode};
use objc2::rc::autoreleasepool;
use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send};
use std::ffi::{c_char, c_void, CStr};
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

#[link(name = "AppKit", kind = "framework")]
#[link(name = "Foundation", kind = "framework")]
#[link(name = "CoreGraphics", kind = "framework")]
#[link(name = "CoreFoundation", kind = "framework")]
#[link(name = "ApplicationServices", kind = "framework")]
#[link(name = "Carbon", kind = "framework")]
extern "C" {}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXIsProcessTrustedWithOptions(options: *const c_void) -> u8;
    static kAXTrustedCheckOptionPrompt: *const c_void;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFBooleanTrue: *const c_void;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
    fn CFDictionaryCreate(
        allocator: *const c_void,
        keys: *const *const c_void,
        values: *const *const c_void,
        num_values: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> *const c_void;
    fn CFArrayGetCount(the_array: *const c_void) -> isize;
    fn CFArrayGetValueAtIndex(the_array: *const c_void, idx: isize) -> *const c_void;
    fn CFDictionaryGetValue(the_dict: *const c_void, key: *const c_void) -> *const c_void;
    fn CFRelease(cf: *const c_void);
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGWindowListCopyWindowInfo(option: u32, relative_to_window: u32) -> *const c_void;
    fn CGRectMakeWithDictionaryRepresentation(dict: *const c_void, rect: *mut MacRect) -> u8;
    static kCGWindowBounds: *const c_void;
}

static INSTANCE_LOCK: OnceLock<Mutex<Option<std::fs::File>>> = OnceLock::new();
static SHOW_REQUESTED: AtomicBool = AtomicBool::new(false);

/// Returns `true` when Accessibility permission is granted for `CGEventTap` / `CGEventPost` / `AXUIElement`.
/// When `prompt` is `true` and access is missing, asks macOS to show its question. macOS decides if it does.
#[allow(dead_code)]
pub fn accessibility_trusted(prompt: bool) -> bool {
    unsafe {
        if !prompt {
            return AXIsProcessTrusted() != 0;
        }
        let keys = [kAXTrustedCheckOptionPrompt];
        let values = [kCFBooleanTrue];
        let dict = CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            1,
            &kCFTypeDictionaryKeyCallBacks,
            &kCFTypeDictionaryValueCallBacks,
        );
        let trusted = AXIsProcessTrustedWithOptions(dict) != 0;
        if !dict.is_null() {
            CFRelease(dict);
        }
        trusted
    }
}

/// Returns `true` if macOS "Reduce motion" accessibility setting is enabled.
pub fn reduce_motion_enabled() -> bool {
    autoreleasepool(|_| unsafe {
        let ws: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        if ws.is_null() {
            return false;
        }
        let enabled: Bool = msg_send![ws, accessibilityDisplayShouldReduceMotion];
        enabled.as_bool()
    })
}

/// Opens an allowlisted macOS Privacy & Security System Settings pane.
pub fn open_system_settings(pane: &str) -> Result<(), String> {
    let allowed = matches!(
        pane,
        "Privacy_Microphone"
            | "Privacy_Accessibility"
            | "Privacy_ScreenCapture"
            | "Privacy_ListenEvent"
            | "Privacy_Automation"
    );
    if !allowed {
        return Err("Unsupported macOS System Settings pane.".into());
    }
    let url = format!("x-apple.systempreferences:com.apple.preference.security?{pane}");
    let status = std::process::Command::new("/usr/bin/open")
        .arg(&url)
        .status()
        .map_err(|e| format!("Could not open macOS System Settings: {e}"))?;
    if !status.success() {
        return Err("macOS System Settings returned an error.".into());
    }
    Ok(())
}

/// Acquires the per-user single-instance `flock` lock in `~/Library/Application Support/Draftr/`.
/// If another instance is already running, asks it to reveal its window via `draftr.sock` and returns `false`.
pub fn single_instance() -> bool {
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;

    let dir = crate::storage::data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let lock_path = dir.join(crate::storage::MACOS_INSTANCE_LOCK_FILENAME);
    let sock_path = dir.join("draftr.sock");

    let Ok(file) = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&lock_path)
    else {
        return true;
    };

    // Retry briefly on EWOULDBLOCK so a microsecond LOCK_SH probe from `draftr mcp`
    // can never cause a simultaneously launching GUI window to misdetect contention.
    let mut locked = false;
    for attempt in 0..6 {
        let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        if rc == 0 {
            locked = true;
            break;
        }
        match std::io::Error::last_os_error().raw_os_error() {
            Some(code) if code == libc::EINTR => continue,
            Some(code) if (code == libc::EWOULDBLOCK || code == libc::EAGAIN) && attempt < 5 => {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            _ => break,
        }
    }
    if !locked {
        if let Ok(mut stream) = UnixStream::connect(&sock_path) {
            let _ = stream.write_all(b"SHOW\n");
        }
        return false;
    }

    *INSTANCE_LOCK
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap() = Some(file);

    if let Ok(meta) = std::fs::symlink_metadata(&sock_path) {
        if !meta.file_type().is_symlink() {
            let _ = std::fs::remove_file(&sock_path);
        }
    }
    if let Ok(listener) = UnixListener::bind(&sock_path) {
        let _ = std::fs::set_permissions(&sock_path, std::fs::Permissions::from_mode(0o600));
        let _ = std::thread::Builder::new()
            .name("draftr-instance-sock".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    let mut buf = [0u8; 64];
                    let mut stream = stream;
                    if let Ok(n) = stream.read(&mut buf) {
                        if buf[..n].starts_with(b"SHOW") {
                            SHOW_REQUESTED.store(true, Ordering::Release);
                        }
                    }
                }
            });
    }
    true
}

pub fn take_show_request() -> bool {
    SHOW_REQUESTED.swap(false, Ordering::AcqRel)
}

#[allow(dead_code)]
pub fn activate_app() {
    autoreleasepool(|_| unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        if !app.is_null() {
            let _: () = msg_send![app, activateIgnoringOtherApps: Bool::YES];
        }
    });
}

extern "C" {
    fn proc_pidpath(pid: i32, buffer: *mut c_void, buffersize: u32) -> i32;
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

fn process_path_for_pid(pid: u32) -> Option<String> {
    let mut buf = vec![0u8; 4096];
    let len = unsafe { proc_pidpath(pid as i32, buf.as_mut_ptr().cast::<c_void>(), buf.len() as u32) };
    if len <= 0 {
        return None;
    }
    let slice = &buf[..(len as usize).min(buf.len())];
    let path = String::from_utf8_lossy(slice)
        .trim_end_matches('\0')
        .trim()
        .to_owned();
    (!path.is_empty()).then_some(path)
}

fn is_managed_helper_path(path: &str) -> bool {
    std::path::Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|name| {
            matches!(
                name,
                "whisper-server"
                    | "llama-server"
                    | "draftr-apple-speech"
                    | "draftr-qwen3-asr-server"
                    | "draftr-whisper-worker"
            )
        })
}

pub fn register_child_pid(pid: u32) {
    if pid == 0 {
        return;
    }
    let mut g = CHILD_PIDS.lock().unwrap_or_else(|e| e.into_inner());
    if !g.contains(&pid) {
        g.push(pid);
        persist_child_pids(&g);
    }
}

pub fn unregister_child_pid(pid: u32) {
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

pub fn sweep_orphaned_children() {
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
                libc::kill(pid as i32, libc::SIGTERM);
            }
        }
    }
    let _ = std::fs::remove_file(path);
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
struct MacPoint {
    x: f64,
    y: f64,
}

unsafe impl Encode for MacPoint {
    const ENCODING: Encoding = Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]);
}

unsafe impl RefEncode for MacPoint {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Self::ENCODING);
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
struct MacSize {
    width: f64,
    height: f64,
}

unsafe impl Encode for MacSize {
    const ENCODING: Encoding = Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]);
}

unsafe impl RefEncode for MacSize {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Self::ENCODING);
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
struct MacRect {
    origin: MacPoint,
    size: MacSize,
}

unsafe impl Encode for MacRect {
    const ENCODING: Encoding =
        Encoding::Struct("CGRect", &[MacPoint::ENCODING, MacSize::ENCODING]);
}

unsafe impl RefEncode for MacRect {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Self::ENCODING);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RectTopDown {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl RectTopDown {
    fn contains_point(self, x: f32, y: f32) -> bool {
        x >= self.left && x <= self.right && y >= self.top && y <= self.bottom
    }
}

pub struct LanternWindowInfo {
    pub win_ptr: usize,
    pub work: RectTopDown,
    pub width: f32,
    pub height: f32,
    primary_top: f64,
    pub cursor: Option<(f32, f32)>,
    visible: bool,
    origin_cocoa: (f64, f64),
}

const fn cocoa_rect_to_top_down(rect: MacRect, primary_top: f64) -> RectTopDown {
    let left = rect.origin.x as f32;
    let right = (rect.origin.x + rect.size.width) as f32;
    let top = (primary_top - (rect.origin.y + rect.size.height)) as f32;
    let bottom = (primary_top - rect.origin.y) as f32;
    RectTopDown {
        left,
        top,
        right,
        bottom,
    }
}

const fn cocoa_point_to_top_down(pt: MacPoint, primary_top: f64) -> (f32, f32) {
    (pt.x as f32, (primary_top - pt.y) as f32)
}

const fn top_down_origin_to_cocoa(
    left: f32,
    top: f32,
    height: f64,
    primary_top: f64,
) -> MacPoint {
    MacPoint {
        x: left as f64,
        y: primary_top - (top as f64 + height),
    }
}

unsafe fn cg_window_center_top_down(anchor: isize) -> Option<(f32, f32)> {
    const K_CG_WINDOW_LIST_OPTION_INCLUDING_WINDOW: u32 = 1 << 3;
    if anchor <= 0 {
        return None;
    }
    let list = CGWindowListCopyWindowInfo(K_CG_WINDOW_LIST_OPTION_INCLUDING_WINDOW, anchor as u32);
    if list.is_null() {
        return None;
    }
    let mut center = None;
    if CFArrayGetCount(list) > 0 {
        let dict = CFArrayGetValueAtIndex(list, 0);
        if !dict.is_null() {
            let bounds_dict = CFDictionaryGetValue(dict, kCGWindowBounds);
            if !bounds_dict.is_null() {
                let mut bounds = MacRect {
                    origin: MacPoint { x: 0.0, y: 0.0 },
                    size: MacSize {
                        width: 0.0,
                        height: 0.0,
                    },
                };
                if CGRectMakeWithDictionaryRepresentation(bounds_dict, &mut bounds) != 0
                    && bounds.size.width > 0.0
                    && bounds.size.height > 0.0
                {
                    center = Some((
                        (bounds.origin.x + bounds.size.width * 0.5) as f32,
                        (bounds.origin.y + bounds.size.height * 0.5) as f32,
                    ));
                }
            }
        }
    }
    CFRelease(list);
    center
}

fn screen_visible_work_area(anchor: isize) -> Option<(RectTopDown, f64)> {
    autoreleasepool(|_| unsafe {
        let screens: *mut AnyObject = msg_send![class!(NSScreen), screens];
        if screens.is_null() {
            return None;
        }
        let count: usize = msg_send![screens, count];
        if count == 0 {
            return None;
        }
        let primary: *mut AnyObject = msg_send![screens, objectAtIndex: 0usize];
        if primary.is_null() {
            return None;
        }
        let primary_frame: MacRect = msg_send![primary, frame];
        let primary_top = primary_frame.origin.y + primary_frame.size.height;

        let pick_screen_for_point = |px: f32, py: f32| -> Option<*mut AnyObject> {
            for i in 0..count {
                let s: *mut AnyObject = msg_send![screens, objectAtIndex: i];
                if s.is_null() {
                    continue;
                }
                let frame: MacRect = msg_send![s, frame];
                if cocoa_rect_to_top_down(frame, primary_top).contains_point(px, py) {
                    return Some(s);
                }
            }
            None
        };

        let target_screen = cg_window_center_top_down(anchor)
            .and_then(|(x, y)| pick_screen_for_point(x, y))
            .or_else(|| {
                let mouse: MacPoint = msg_send![class!(NSEvent), mouseLocation];
                let (mx, my) = cocoa_point_to_top_down(mouse, primary_top);
                pick_screen_for_point(mx, my)
            })
            .or_else(|| {
                let main: *mut AnyObject = msg_send![class!(NSScreen), mainScreen];
                (!main.is_null()).then_some(main)
            })
            .unwrap_or(primary);

        let visible: MacRect = msg_send![target_screen, visibleFrame];
        if visible.size.width <= 0.0 || visible.size.height <= 0.0 {
            return None;
        }
        Some((cocoa_rect_to_top_down(visible, primary_top), primary_top))
    })
}

pub fn work_area_dimensions(anchor: isize) -> Option<(f32, f32)> {
    screen_visible_work_area(anchor).map(|(r, _)| {
        ((r.right - r.left).max(1.0), (r.bottom - r.top).max(1.0))
    })
}

unsafe fn find_nswindow_by_title(title: &str) -> *mut AnyObject {
    let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
    if app.is_null() {
        return std::ptr::null_mut();
    }
    let windows: *mut AnyObject = msg_send![app, windows];
    if windows.is_null() {
        return std::ptr::null_mut();
    }
    let count: usize = msg_send![windows, count];
    for i in 0..count {
        let win: *mut AnyObject = msg_send![windows, objectAtIndex: i];
        if win.is_null() {
            continue;
        }
        let ns_title: *mut AnyObject = msg_send![win, title];
        if ns_title.is_null() {
            continue;
        }
        let cptr: *const c_char = msg_send![ns_title, UTF8String];
        if cptr.is_null() {
            continue;
        }
        if CStr::from_ptr(cptr).to_str() == Ok(title) {
            return win;
        }
    }
    std::ptr::null_mut()
}

pub fn prepare_lantern_window(
    title: &str,
    anchor: isize,
    configured_win: &mut usize,
    want_cursor: bool,
) -> Option<LanternWindowInfo> {
    const NS_STATUS_WINDOW_LEVEL: isize = 25;
    // CanJoinAllSpaces | Stationary | IgnoresCycle | FullScreenAuxiliary
    const COLLECTION_BEHAVIOR: usize = (1 << 0) | (1 << 4) | (1 << 6) | (1 << 8);

    autoreleasepool(|_| unsafe {
        let win = find_nswindow_by_title(title);
        if win.is_null() {
            return None;
        }
        let ptr = win as usize;
        if *configured_win != ptr {
            let clear: *mut AnyObject = msg_send![class!(NSColor), clearColor];
            let _: () = msg_send![win, setOpaque: Bool::NO];
            let _: () = msg_send![win, setBackgroundColor: clear];
            let _: () = msg_send![win, setHasShadow: Bool::NO];
            let _: () = msg_send![win, setHidesOnDeactivate: Bool::NO];
            let _: () = msg_send![win, setLevel: NS_STATUS_WINDOW_LEVEL];
            let _: () = msg_send![win, setCollectionBehavior: COLLECTION_BEHAVIOR];
            let _: () = msg_send![win, setExcludedFromWindowsMenu: Bool::YES];
            let _: () = msg_send![win, setMovable: Bool::NO];
            *configured_win = ptr;
        }
        let (work, primary_top) = screen_visible_work_area(anchor)?;
        let frame: MacRect = msg_send![win, frame];
        let visible: Bool = msg_send![win, isVisible];
        let cursor = if want_cursor {
            let mouse: MacPoint = msg_send![class!(NSEvent), mouseLocation];
            Some(cocoa_point_to_top_down(mouse, primary_top))
        } else {
            None
        };
        Some(LanternWindowInfo {
            win_ptr: ptr,
            work,
            width: frame.size.width.max(1.0) as f32,
            height: frame.size.height.max(1.0) as f32,
            primary_top,
            cursor,
            visible: visible.as_bool(),
            origin_cocoa: (frame.origin.x, frame.origin.y),
        })
    })
}

pub fn set_lantern_capture_exclusion(win_ptr: usize, exclude: bool) {
    if win_ptr == 0 {
        return;
    }
    const NS_WINDOW_SHARING_NONE: usize = 0;
    const NS_WINDOW_SHARING_READ_ONLY: usize = 1;
    autoreleasepool(|_| unsafe {
        let win = win_ptr as *mut AnyObject;
        let sharing = if exclude {
            NS_WINDOW_SHARING_NONE
        } else {
            NS_WINDOW_SHARING_READ_ONLY
        };
        let _: () = msg_send![win, setSharingType: sharing];
    });
}

pub fn is_primary_mouse_down() -> bool {
    autoreleasepool(|_| unsafe {
        let mask: usize = msg_send![class!(NSEvent), pressedMouseButtons];
        (mask & 1) != 0
    })
}

/// Resolves the Quartz `CGWindowID` (`NSWindow.windowNumber`) from a raw AppKit `NSView*`.
pub fn window_number_from_ns_view(ns_view: *mut c_void) -> isize {
    if ns_view.is_null() {
        return 0;
    }
    autoreleasepool(|_| unsafe {
        let view = ns_view.cast::<AnyObject>();
        let win: *mut AnyObject = msg_send![view, window];
        if win.is_null() {
            return 0;
        }
        let num: isize = msg_send![win, windowNumber];
        num.max(0)
    })
}

pub fn position_and_show_lantern_window(
    info: &LanternWindowInfo,
    target_left: f32,
    target_top: f32,
    just_configured: bool,
) -> bool {
    if info.win_ptr == 0 {
        return false;
    }
    let max_x = (info.work.right - info.width).max(info.work.left);
    let max_y = (info.work.bottom - info.height).max(info.work.top);
    let clamped_x = target_left.clamp(info.work.left, max_x);
    let clamped_y = target_top.clamp(info.work.top, max_y);
    let cocoa_origin = top_down_origin_to_cocoa(
        clamped_x,
        clamped_y,
        f64::from(info.height),
        info.primary_top,
    );
    autoreleasepool(|_| unsafe {
        let win = info.win_ptr as *mut AnyObject;
        if !info.visible
            || just_configured
            || (info.origin_cocoa.0 - cocoa_origin.x).abs() > 0.25
            || (info.origin_cocoa.1 - cocoa_origin.y).abs() > 0.25
        {
            let _: () = msg_send![win, setFrameOrigin: cocoa_origin];
        }
        if !info.visible || just_configured {
            let _: () = msg_send![win, orderFrontRegardless];
        }
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cocoa_top_down_roundtrip_on_primary_display_respects_menu_bar_and_dock() {
        let primary_top = 1080.0;
        let visible_cocoa = MacRect {
            origin: MacPoint { x: 0.0, y: 70.0 },
            size: MacSize {
                width: 1920.0,
                height: 985.0,
            },
        };
        let work = cocoa_rect_to_top_down(visible_cocoa, primary_top);
        assert_eq!(work.left, 0.0);
        assert_eq!(work.top, 25.0);
        assert_eq!(work.right, 1920.0);
        assert_eq!(work.bottom, 1010.0);

        let card_w = 380.0_f32;
        let card_h = 140.0_f32;
        let tx = (work.right - card_w) * 0.5;
        let ty = work.bottom - card_h - 20.0;
        let origin = top_down_origin_to_cocoa(tx, ty, f64::from(card_h), primary_top);
        assert_eq!(origin.x, 770.0);
        assert_eq!(origin.y, 90.0);
    }

    #[test]
    fn cocoa_top_down_conversion_supports_stacked_secondary_display_above_primary() {
        let primary_top = 1080.0;
        let upper_display = MacRect {
            origin: MacPoint { x: 0.0, y: 1080.0 },
            size: MacSize {
                width: 2560.0,
                height: 1440.0,
            },
        };
        let work = cocoa_rect_to_top_down(upper_display, primary_top);
        assert_eq!(work.left, 0.0);
        assert_eq!(work.top, -1440.0);
        assert_eq!(work.right, 2560.0);
        assert_eq!(work.bottom, 0.0);

        let origin = top_down_origin_to_cocoa(1090.0, -160.0, 140.0, primary_top);
        assert_eq!(origin.x, 1090.0);
        assert_eq!(origin.y, 1100.0);

        let mouse_top = cocoa_point_to_top_down(MacPoint { x: 500.0, y: 1200.0 }, primary_top);
        assert_eq!(mouse_top, (500.0, -120.0));
    }

    #[test]
    fn managed_helper_path_matches_only_draftr_helpers() {
        assert!(is_managed_helper_path("/opt/homebrew/bin/llama-server"));
        assert!(is_managed_helper_path("/opt/homebrew/bin/whisper-server"));
        assert!(is_managed_helper_path(
            "/Applications/Draftr.app/Contents/Helpers/draftr-whisper-worker"
        ));
        assert!(is_managed_helper_path(
            "/Users/test/Library/Application Support/Draftr/runtimes/apple-speech/draftr-apple-speech"
        ));
        assert!(is_managed_helper_path(
            "/Users/test/Library/Application Support/Draftr/runtimes/qwen3-asr/draftr-qwen3-asr-server"
        ));
        assert!(!is_managed_helper_path("/usr/bin/ssh"));
        assert!(!is_managed_helper_path("/usr/bin/draftr-other"));
    }
}
