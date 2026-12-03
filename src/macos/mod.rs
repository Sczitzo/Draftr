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

#[cfg(test)]
mod tests {
    use super::*;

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
