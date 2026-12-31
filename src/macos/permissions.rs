//! Reads and asks for macOS permissions. The rules and the words are in `crate::permissions`.

use crate::permissions::{mic_refusal, next_question, real_macos, Access, Mic, Need, State};
use block2::RcBlock;
use objc2::rc::autoreleasepool;
use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send};
use objc2_foundation::{NSProcessInfo, NSString};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

#[link(name = "AVFoundation", kind = "framework")]
extern "C" {
    static AVMediaTypeAudio: &'static NSString;
}

/// Nothing is asked before the person has seen what Draftr does with their voice.
static READY: AtomicBool = AtomicBool::new(false);
static LATEST: Mutex<Option<Access>> = Mutex::new(None);

fn mic() -> Mic {
    // AVAuthorizationStatus: 0 not determined, 1 restricted, 2 denied, 3 authorized.
    let status: isize =
        unsafe { msg_send![class!(AVCaptureDevice), authorizationStatusForMediaType: AVMediaTypeAudio] };
    match status {
        0 => Mic::NotAsked,
        1 => Mic::Restricted,
        2 => Mic::Denied,
        _ => Mic::Allowed,
    }
}

fn read() -> Access {
    autoreleasepool(|_| Access { mic: mic(), keys: super::accessibility_trusted(false) })
}

fn macos() -> (u32, u32) {
    static VERSION: OnceLock<(u32, u32)> = OnceLock::new();
    *VERSION.get_or_init(|| {
        let v = NSProcessInfo::processInfo().operatingSystemVersion();
        real_macos((v.majorVersion.max(0) as u32, v.minorVersion.max(0) as u32))
    })
}

/// The latest answer. `watch` keeps it fresh, so this is cheap enough for every frame.
pub fn now() -> Option<State> {
    let access = *LATEST.lock().unwrap().get_or_insert_with(read);
    Some(State::new(access, macos()))
}

/// From the last look, so it never waits for macOS.
pub(super) fn keys_allowed() -> bool {
    LATEST.lock().unwrap().is_none_or(|access| access.keys)
}

/// Whether the talk key and pasting work now.
pub(super) fn keys_work() -> bool {
    super::accessibility_trusted(false) && keys_allowed()
}

/// macOS stops a program that asks without giving a reason. Only the packaged app has one.
fn has_reason() -> bool {
    static REASON: OnceLock<bool> = OnceLock::new();
    *REASON.get_or_init(|| {
        autoreleasepool(|_| unsafe {
            let bundle: *mut AnyObject = msg_send![class!(NSBundle), mainBundle];
            if bundle.is_null() {
                return false;
            }
            let key = NSString::from_str("NSMicrophoneUsageDescription");
            let reason: *mut AnyObject = msg_send![bundle, objectForInfoDictionaryKey: &*key];
            !reason.is_null()
        })
    })
}

/// Puts the question to macOS. It answers later, and `watch` notices.
pub fn ask(need: Need) {
    match need {
        Need::Mic if has_reason() => autoreleasepool(|_| {
            let done = RcBlock::new(|_allowed: Bool| {});
            unsafe {
                let _: () = msg_send![
                    class!(AVCaptureDevice),
                    requestAccessForMediaType: AVMediaTypeAudio,
                    completionHandler: &*done
                ];
            }
        }),
        Need::Keys => {
            super::accessibility_trusted(true);
        }
        Need::Mic | Need::MeetingSound => {}
    }
}

/// Where the person allows the talk key and pasting on this version of macOS.
pub fn keys_path() -> String {
    crate::permissions::path(Need::Keys, macos())
}

pub fn open_settings(need: Need) -> Result<(), String> {
    super::open_system_settings(match need {
        Need::Mic => "Privacy_Microphone",
        // Still opens the right page after Apple renamed it.
        Need::Keys => "Privacy_Accessibility",
        Need::MeetingSound => "Privacy_ScreenCapture",
    })
}

/// Refuses to open a microphone that macOS would only deliver silence from.
pub fn mic_check() -> Result<(), String> {
    if LATEST.lock().unwrap().is_some_and(|access| access.mic == Mic::Allowed) {
        return Ok(());
    }
    let mic = autoreleasepool(|_| mic());
    if mic == Mic::NotAsked {
        if !has_reason() {
            return Ok(());
        }
        ask(Need::Mic);
    }
    mic_refusal(mic).map_or(Ok(()), Err)
}

/// From now on Draftr may ask for what is missing.
pub fn ready_to_ask() {
    READY.store(true, Ordering::Release);
}

/// Notices changes made in System Settings, and asks for what is missing once per run.
/// This works while the window is hidden too.
pub fn watch(changed: impl Fn() + Send + 'static) {
    let _ = std::thread::Builder::new().name("draftr-permissions".into()).spawn(move || {
        let mut asked = Vec::new();
        let mut can_listen = true;
        for second in 0_u64.. {
            let mut access = read();
            if access.keys && second % 5 == 0 {
                can_listen = super::input::can_listen();
            }
            access.keys &= can_listen;
            if LATEST.lock().unwrap().replace(access) != Some(access) {
                changed();
            }
            if READY.load(Ordering::Acquire) {
                if let Some(need) = next_question(access, &mut asked) {
                    ask(need);
                }
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only reads. Asking from a test would stop it, because it has no reason to give.
    #[test]
    fn macos_answers_without_being_asked_a_question() {
        let state = now().expect("macOS always has an answer");
        assert!(state.macos >= (14, 0), "{:?}", state.macos);
        assert_eq!(read(), state.access);
        assert!(!has_reason());
        ask(Need::Mic);
    }
}
