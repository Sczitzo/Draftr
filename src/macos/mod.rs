//! macOS-native platform helpers (Accessibility trust, Reduced Motion, System Settings links,
//! single-instance file lock + Unix domain socket, and Cocoa/CoreFoundation links).

pub mod input;
pub mod paste;

use objc2::rc::autoreleasepool;
use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send};
use std::ffi::c_void;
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
    fn CFRelease(cf: *const c_void);
}

static INSTANCE_LOCK: OnceLock<Mutex<Option<std::fs::File>>> = OnceLock::new();
static SHOW_REQUESTED: AtomicBool = AtomicBool::new(false);

/// Returns `true` when Accessibility permission is granted for `CGEventTap` / `CGEventPost` / `AXUIElement`.
/// When `prompt` is `true` and access is missing, asks macOS to display the Accessibility prompt once.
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
#[allow(dead_code)]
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

    let dir = crate::storage::data_dir();
    let lock_path = dir.join(".instance.lock");
    let sock_path = dir.join("draftr.sock");

    let Ok(file) = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(&lock_path)
    else {
        return true;
    };

    let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if rc != 0 {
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
