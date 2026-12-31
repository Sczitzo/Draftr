//! Reads and asks for macOS permissions. The rules and the words are in `crate::permissions`.

use crate::permissions::{mic_refusal, next_question, real_macos, Access, Mic, Need, State};
use block2::RcBlock;
use objc2::rc::autoreleasepool;
use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send};
use objc2_foundation::{NSProcessInfo, NSString};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[link(name = "AVFoundation", kind = "framework")]
extern "C" {
    static AVMediaTypeAudio: &'static NSString;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightListenEventAccess() -> bool;
    fn CGPreflightPostEventAccess() -> bool;
    fn CGRequestListenEventAccess() -> bool;
}

// Part of libSystem, which every program has.
extern "C" {
    fn notify_register_check(name: *const std::ffi::c_char, token: *mut i32) -> u32;
    fn notify_check(token: i32, changed: *mut i32) -> u32;
}

/// Nothing is asked before the person has seen what Draftr does with their voice.
static READY: AtomicBool = AtomicBool::new(false);
static LATEST: Mutex<Option<Access>> = Mutex::new(None);
/// Whether pasting was allowed at any time since Draftr started.
static PRESSED: AtomicBool = AtomicBool::new(false);
/// Someone just went to change a permission.
static CHANGING: AtomicBool = AtomicBool::new(false);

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

/// `Draftr --look-up-keys` answers with its exit code and does nothing else.
///
/// macOS keeps telling an open app what was true when it started. A new process hears the current
/// answer. Looking up these two never shows a question, unlike `AXIsProcessTrusted`, and they tell
/// apart what macOS 27.3 split up: that one also says yes to an app that may only control some apps.
pub const LOOK_UP_KEYS: &str = "--look-up-keys";
const ANSWER: i32 = 64;

fn look_up_keys() -> (bool, bool) {
    unsafe { (CGPreflightListenEventAccess(), CGPreflightPostEventAccess()) }
}

pub fn answer_keys() -> i32 {
    let (hear, press) = look_up_keys();
    ANSWER + i32::from(hear) + 2 * i32::from(press)
}

/// Hear and press, or nothing when the code isn't an answer.
fn understand(code: Option<i32>) -> Option<(bool, bool)> {
    let answer = code? - ANSWER;
    (0..4).contains(&answer).then_some((answer & 1 != 0, answer & 2 != 0))
}

fn ask_new_process() -> Option<(bool, bool)> {
    use std::process::{Command, Stdio};
    let mut look = Command::new(std::env::current_exe().ok()?)
        .arg(LOOK_UP_KEYS)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let start = Instant::now();
    loop {
        match look.try_wait() {
            Ok(Some(status)) => return understand(status.code()),
            Ok(None) if start.elapsed() < Duration::from_secs(1) => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = look.kill();
                let _ = look.wait();
                return None;
            }
        }
    }
}

/// Whether Draftr can hear the talk key, and press keys to paste. A look that fails says nothing
/// about the permissions, so it keeps the answer from before.
fn keys(before: Option<(bool, bool)>) -> (bool, bool) {
    let (hear, press) = ask_new_process().or(before).unwrap_or_else(look_up_keys);
    if press {
        PRESSED.store(true, Ordering::Release);
    }
    // A listener that opens beats a "no", which must not keep a working talk key off.
    (hear || (press && super::input::can_listen()), press)
}

fn read() -> Access {
    let (hear, press) = keys(None);
    Access { mic: autoreleasepool(|_| mic()), hear, press }
}

/// macOS announces when someone changes a permission.
struct Changes(Option<i32>);

impl Changes {
    fn listen() -> Self {
        let mut token = 0;
        let ok = unsafe { notify_register_check(c"com.apple.tcc.access.changed".as_ptr(), &mut token) } == 0;
        Self(ok.then_some(token))
    }

    fn any(&self) -> bool {
        let mut changed = 0;
        self.0.is_some_and(|token| unsafe { notify_check(token, &mut changed) } == 0 && changed != 0)
    }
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

/// Whether macOS lets Draftr notice the talk key. From the last look, so it never waits for macOS.
pub(super) fn hears() -> bool {
    LATEST.lock().unwrap().is_some_and(|access| access.hear)
}

/// Whether to try pasting.
pub(super) fn may_press() -> bool {
    let now = LATEST.lock().unwrap().is_some_and(|access| access.press);
    crate::permissions::may_press(now, PRESSED.load(Ordering::Acquire), || super::accessibility_trusted(false))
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
    CHANGING.store(true, Ordering::Release);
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
        Need::Hearing => {
            unsafe { CGRequestListenEventAccess() };
        }
        Need::Mic | Need::MeetingSound => {}
    }
}

/// Where the person allows the talk key and pasting on this version of macOS.
pub fn keys_path() -> String {
    crate::permissions::path(Need::Keys, macos())
}

pub fn open_settings(need: Need) -> Result<(), String> {
    CHANGING.store(true, Ordering::Release);
    super::open_system_settings(match need {
        Need::Mic => "Privacy_Microphone",
        // Still opens the right page after Apple renamed it.
        Need::Keys => "Privacy_Accessibility",
        Need::Hearing => "Privacy_ListenEvent",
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
        // Often only while someone may be fixing it, to spare the battery.
        const SOON: Duration = Duration::from_secs(5);
        const LATER: Duration = Duration::from_secs(30);
        const FIXING: Duration = Duration::from_secs(300);
        let changes = Changes::listen();
        let mut asked = Vec::new();
        let mut access = now().map_or_else(read, |state| state.access);
        let mut same_since = Instant::now();
        let mut busy_since = same_since;
        let mut last_look = same_since;
        loop {
            std::thread::sleep(Duration::from_secs(1));
            // macOS can announce a change before it counts, so this keeps looking for a while.
            let told = changes.any();
            if told | CHANGING.swap(false, Ordering::AcqRel) {
                busy_since = Instant::now();
            }
            let fixing = busy_since.elapsed() < FIXING && access.keys_missing().is_some();
            let settling = busy_since.elapsed() < 2 * SOON;
            access.mic = autoreleasepool(|_| mic());
            if told || last_look.elapsed() >= if fixing || settling { SOON } else { LATER } {
                (access.hear, access.press) = keys(Some((access.hear, access.press)));
                last_look = Instant::now();
            }
            if LATEST.lock().unwrap().replace(access) != Some(access) {
                same_since = Instant::now();
                busy_since = same_since;
                changed();
            }
            if READY.load(Ordering::Acquire) {
                if let Some(need) = next_question(access, &mut asked, same_since.elapsed() > 2 * SOON) {
                    ask(need);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_real_answer_counts() {
        let answers = [Some((false, false)), Some((true, false)), Some((false, true)), Some((true, true))];
        assert_eq!([64, 65, 66, 67].map(|code| understand(Some(code))), answers);
        // Stopped by a signal, a normal exit, a crash, or a program that doesn't know the question.
        assert_eq!([None, Some(0), Some(1), Some(63), Some(68), Some(101)].map(understand), [None; 6]);
        assert_eq!(understand(Some(answer_keys())), Some(look_up_keys()));
    }

    /// This test program doesn't know the question, so every look from here fails.
    #[test]
    fn a_failed_look_keeps_the_last_answer() {
        assert_eq!(ask_new_process(), None);
        assert_eq!(keys(Some((true, false))), (true, false));
        assert_eq!(keys(Some((false, false))), (false, false));
        assert_eq!(keys(None).1, look_up_keys().1);
    }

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
