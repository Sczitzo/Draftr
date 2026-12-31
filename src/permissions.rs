//! What macOS lets Draftr do, and how to ask for the rest.
//!
//! The rules and the words live here, without any macOS calls, so every platform can test them.
//! `macos::permissions` reads the real answers and asks the real questions.

/// Only a Mac has these permissions, so only a Mac shows their settings.
pub const ON_MAC: bool = cfg!(target_os = "macos");

/// Something the person can allow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    Mic,
    /// Pasting, and on most Macs noticing the talk key too.
    Keys,
    /// Noticing the talk key, when macOS keeps an answer of its own for that. An update can leave an
    /// old one behind that looks on and still blocks Draftr.
    Hearing,
    /// The other side of a call. macOS has no way to look this one up.
    MeetingSound,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mic {
    Allowed,
    NotAsked,
    /// The person said no, or turned it off. macOS never asks a second time.
    Denied,
    /// Someone else decides this, for example a workplace or Screen Time.
    Restricted,
}

/// What macOS says right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Access {
    pub mic: Mic,
    /// Draftr notices the talk key. macOS only says yes or no here and for `press`, so "never asked"
    /// and "said no" look the same.
    pub hear: bool,
    /// Draftr can press keys in every app, which is how it pastes.
    pub press: bool,
}

impl Access {
    /// Which permission for keys to fix next. Hearing comes second: the other one usually brings it
    /// along, and asking too early leaves a "no" behind that blocks the talk key later.
    pub fn keys_missing(&self) -> Option<Need> {
        if !self.press {
            Some(Need::Keys)
        } else if !self.hear {
            Some(Need::Hearing)
        } else {
            None
        }
    }
}

/// What the screens know. There is none of this on Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    pub access: Access,
    pub macos: (u32, u32),
    /// The permission whose steps the person wants, or that Draftr could not turn on for them.
    pub steps: Option<Need>,
    /// Which question the person had Draftr put to macOS since the last change.
    pub asked: Option<Need>,
    /// "Not now", until something changes or they try to record. Saved in the settings.
    pub hidden: bool,
}

impl State {
    pub fn new(access: Access, macos: (u32, u32)) -> Self {
        Self { access, macos, steps: None, asked: None, hidden: false }
    }

    /// Takes in a new answer from macOS. True when it changed.
    pub fn update(&mut self, access: Access) -> bool {
        if self.access == access {
            return false;
        }
        *self = Self::new(access, self.macos);
        true
    }

    pub fn mic_off(&self) -> bool {
        self.access.mic != Mic::Allowed
    }
}

/// A made-up answer for screenshots and tests.
pub fn demo(name: &str) -> Option<State> {
    let (mic, hear, press) = match name {
        "ask" => (Mic::NotAsked, false, false),
        "mic" => (Mic::Denied, false, false),
        "blocked" => (Mic::Restricted, false, false),
        "keys" => (Mic::Allowed, false, false),
        "hearing" => (Mic::Allowed, false, true),
        "pasting" => (Mic::Allowed, true, false),
        "fine" => (Mic::Allowed, true, true),
        _ => return None,
    };
    Some(State::new(Access { mic, hear, press }, (27, 4)))
}

/// The question to put to macOS by itself, one at a time so two windows never cover each other.
/// `asked` holds what this run is done asking. Someone who turns the keys off while Draftr is open
/// did that on purpose, so once they were on, only a button asks for them again.
/// `settled` is false right after a change: macOS can allow hearing a moment after pasting.
pub fn next_question(access: Access, asked: &mut Vec<Need>, settled: bool) -> Option<Need> {
    for (need, on) in [(Need::Keys, access.press), (Need::Hearing, access.hear)] {
        if on && !asked.contains(&need) {
            asked.push(need);
        }
    }
    let need = if access.mic == Mic::NotAsked { Need::Mic } else { access.keys_missing()? };
    if asked.contains(&need) || (need == Need::Hearing && !settled) {
        return None;
    }
    asked.push(need);
    Some(need)
}

/// Whether to try pasting. macOS 27.3 says no here to someone who only allowed single apps, and still
/// lets Draftr paste there. `trusted` says yes for them. But in an open app it also stays yes after
/// the permission is taken away, when macOS drops the paste without a word. So it only counts if
/// pasting was never allowed since Draftr started.
pub fn may_press(now: bool, before: bool, trusted: impl FnOnce() -> bool) -> bool {
    now || (!before && trusted())
}

/// Programs built with older Apple tools are told macOS 26 is 16, and so on. 16 to 25 never shipped.
pub fn real_macos((major, minor): (u32, u32)) -> (u32, u32) {
    (if (16..26).contains(&major) { major + 10 } else { major }, minor)
}

/// The page in Privacy & Security. Apple renamed the one for keys twice in macOS 27.
pub fn page(need: Need, macos: (u32, u32)) -> &'static str {
    match need {
        Need::Mic => "Microphone",
        Need::MeetingSound => "Screen & System Audio Recording",
        Need::Hearing => "Input Monitoring",
        Need::Keys if macos >= (27, 3) => "System & App Protection Override",
        Need::Keys if macos >= (27, 0) => "Device Control and Data Access",
        Need::Keys => "Accessibility",
    }
}

/// Where to go, in one line.
pub fn path(need: Need, macos: (u32, u32)) -> String {
    format!("System Settings \u{2192} Privacy & Security \u{2192} {}", page(need, macos))
}

pub const THEN_KEYS: &str = "After this, your talk key needs an OK too.";

/// For when both are missing and the microphone goes first.
pub fn also_keys(state: &State) -> Option<&'static str> {
    if !state.mic_off() {
        return None;
    }
    let blocked = state.access.mic == Mic::Restricted;
    match (state.access.hear, state.access.press) {
        (true, true) => None,
        (false, false) if blocked => Some("Your talk key and pasting are off too. Draftr's Settings has a way to allow those."),
        (false, true) if blocked => Some("Your talk key is off too. Draftr's Settings has a way to allow it."),
        (true, false) if blocked => Some("Pasting is off too. Draftr's Settings has a way to allow it."),
        (true, false) => Some("After this, pasting needs an OK too."),
        _ => Some(THEN_KEYS),
    }
}

/// For the floating bar, which has room for one line and shows in every app.
pub fn bar_words(mic: Mic) -> Option<&'static str> {
    match mic {
        Mic::Allowed => None,
        Mic::NotAsked => Some("Choose Allow when macOS asks about the microphone, then try again"),
        Mic::Denied => Some("macOS keeps the microphone off. Open Draftr to fix it"),
        Mic::Restricted => Some("This Mac blocks the microphone for Draftr"),
    }
}

/// What a list of microphones says when it is empty. macOS shows none before it allows them.
pub fn no_mics(state: Option<&State>, otherwise: &'static str) -> &'static str {
    if state.is_some_and(State::mic_off) {
        "macOS has to allow the microphone before Draftr can list it. Home shows how."
    } else {
        otherwise
    }
}

/// What a screen says about one missing permission.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub need: Need,
    pub title: &'static str,
    pub says: String,
    /// What to do in System Settings, once the person wants to know.
    pub steps: Vec<String>,
    /// Makes macOS ask. Missing when macOS is sure not to.
    pub ask: Option<&'static str>,
    /// Opens the right page in System Settings.
    pub open: Option<&'static str>,
}

/// The first thing to fix. The microphone comes first, because nothing works without it.
pub fn notice(state: &State) -> Option<Notice> {
    let need = if state.mic_off() { Need::Mic } else { state.access.keys_missing()? };
    Some(about(need, state))
}

/// The words for one permission that is missing.
pub fn about(need: Need, state: &State) -> Notice {
    let page = page(need, state.macos);
    let asked = state.asked == Some(need);
    let asked_again = "Draftr asked macOS again. If no question appeared, macOS won't show one, and these steps turn it on:";
    let (title, says, ask, open, steps) = match (need, state.access.mic) {
        (Need::Mic, Mic::NotAsked | Mic::Allowed) => (
            "Draftr needs your microphone",
            if asked {
                "macOS should be asking now. Choose Allow in its question. It can be behind another window."
            } else {
                "macOS asks you once. Choose Allow in its question."
            }
            .to_owned(),
            Some("Allow microphone"),
            None,
            Vec::new(),
        ),
        (Need::Mic, Mic::Denied) => (
            "The microphone is off for Draftr",
            "macOS asks only once, so Draftr can't bring that question back. You can turn it on in System Settings.".to_owned(),
            None,
            Some("Open microphone settings"),
            vec![
                format!("In Privacy & Security, open {page}."),
                "Turn on Draftr.".to_owned(),
                "If macOS asks to quit and reopen Draftr, let it.".to_owned(),
            ],
        ),
        (Need::Mic, Mic::Restricted) => (
            "This Mac blocks the microphone",
            "A work, school or Screen Time setting decides this. Whoever manages it can change it.".to_owned(),
            None,
            None,
            Vec::new(),
        ),
        (Need::Hearing, _) => (
            "Your talk key is off",
            if asked {
                asked_again.to_owned()
            } else {
                format!("macOS has a second page for this, called {page}. After an update, Draftr's switch there can look on and still not work. Draftr uses it to notice your talk key.")
            },
            Some("Ask again"),
            Some("Open System Settings"),
            vec![
                format!("In Privacy & Security, open {page}."),
                "If Draftr is listed, remove it with \u{2212}, even if its switch is on.".to_owned(),
                "Choose +, pick Draftr from Applications, and make sure its switch is on.".to_owned(),
                "If macOS offers to quit and reopen Draftr, let it. If this message stays, do that yourself.".to_owned(),
            ],
        ),
        (Need::Keys, _) => (
            if state.access.hear { "Pasting is off" } else { "Your talk key and pasting are off" },
            if asked {
                asked_again.to_owned()
            } else if state.access.hear {
                format!("macOS lets Draftr notice your talk key, but not paste into every app yet. That needs your OK under {page}. It can warn that Draftr could control other apps.")
            } else {
                format!("macOS needs your OK first, under {page}. It can warn that Draftr could read your keys and control other apps. Draftr uses it to notice your talk key, to paste, and to match your tone to the web page you're on.")
            },
            Some("Ask again"),
            Some("Open System Settings"),
            key_steps(state.macos),
        ),
        (Need::MeetingSound, _) => (
            "The other side of a call",
            "macOS asks the first time you record a meeting. Draftr can't see what you chose.".to_owned(),
            None,
            Some("Open settings"),
            Vec::new(),
        ),
    };
    Notice { need, title, says, steps, ask, open }
}

fn key_steps(macos: (u32, u32)) -> Vec<String> {
    let page = page(Need::Keys, macos);
    let mut steps = vec![format!("In Privacy & Security, open {page}.")];
    if macos >= (27, 3) {
        steps.push("Choose +, pick Draftr from Applications, then Add. If an old Draftr is listed, remove it first.".to_owned());
        steps.push("Choose Override System Protections. With Choose Apps, your talk key or pasting can stay off.".to_owned());
        steps.push(format!("Read the warnings. If you agree, choose Allow {page} and confirm."));
    } else {
        steps.push("Turn on Draftr. If it isn't listed, choose + and pick it from Applications.".to_owned());
        steps.push("Already on? Remove it with \u{2212} and add it again. macOS can forget it after an update.".to_owned());
    }
    steps.push("If this message stays, quit Draftr and open it again.".to_owned());
    steps
}

/// Why a recording can't start, to follow "Couldn't start recording:". `None` when it can.
pub fn mic_refusal(mic: Mic) -> Option<String> {
    match mic {
        Mic::Allowed => None,
        Mic::NotAsked => Some("macOS is asking if Draftr may use the microphone. Choose Allow, then try again".to_owned()),
        Mic::Denied => Some(format!("the microphone is off for Draftr. Turn it on in {}", path(Need::Mic, (0, 0)))),
        Mic::Restricted => Some("this Mac blocks the microphone for Draftr".to_owned()),
    }
}

/// One line for the problem report. It has no names or devices in it.
pub fn summary(access: Access) -> String {
    let mic = match access.mic {
        Mic::Allowed => "allowed",
        Mic::NotAsked => "not asked",
        Mic::Denied => "denied",
        Mic::Restricted => "restricted",
    };
    let or = |on: bool| if on { "allowed" } else { "missing" };
    format!("microphone {mic}, talk key {}, pasting {}", or(access.hear), or(access.press))
}

#[cfg(target_os = "macos")]
pub use crate::macos::permissions::{ask, mic_check, now, open_settings, ready_to_ask, watch};

/// Everywhere else the system has no such questions.
#[cfg(not(target_os = "macos"))]
mod elsewhere {
    use super::{Need, State};

    #[cfg(test)]
    thread_local! {
        /// What macOS says about the microphone, for tests on this thread.
        pub static PRETEND_MIC: std::cell::Cell<Option<super::Mic>> = const { std::cell::Cell::new(None) };
    }

    pub fn now() -> Option<State> {
        #[cfg(test)]
        if let Some(mic) = PRETEND_MIC.get() {
            return Some(State::new(super::Access { mic, hear: true, press: true }, (27, 4)));
        }
        None
    }
    pub fn mic_check() -> Result<(), String> {
        #[cfg(test)]
        if let Some(why) = PRETEND_MIC.get().and_then(super::mic_refusal) {
            return Err(why);
        }
        Ok(())
    }
    pub fn ask(_need: Need) {}
    pub fn ready_to_ask() {}
    pub fn open_settings(_need: Need) -> Result<(), String> {
        Ok(())
    }
}
#[cfg(not(target_os = "macos"))]
pub use elsewhere::{ask, mic_check, now, open_settings, ready_to_ask};
#[cfg(all(test, not(target_os = "macos")))]
pub use elsewhere::PRETEND_MIC;

#[cfg(test)]
mod tests {
    use super::*;

    const ALL_GOOD: Access = Access { mic: Mic::Allowed, hear: true, press: true };
    const VERSIONS: [(u32, u32); 6] = [(14, 2), (15, 8), (26, 1), (27, 0), (27, 2), (27, 4)];

    fn state(mic: Mic, keys: bool, macos: (u32, u32)) -> State {
        State::new(Access { mic, hear: keys, press: keys }, macos)
    }

    #[test]
    fn each_macos_version_gets_the_name_its_settings_page_has() {
        let names = VERSIONS.map(|v| page(Need::Keys, v));
        assert_eq!(names[..3], ["Accessibility"; 3]);
        assert_eq!(names[3..5], ["Device Control and Data Access"; 2]);
        assert_eq!(names[5], "System & App Protection Override");
        assert_eq!(page(Need::Keys, (27, 3)), names[5]);
        assert_eq!(page(Need::Keys, (28, 0)), names[5]);
        // An app built with older tools hears 16 for macOS 26.
        assert_eq!(real_macos((16, 2)), (26, 2));
        assert_eq!(real_macos((17, 3)), (27, 3));
        assert_eq!(real_macos((15, 6)), (15, 6));
        assert_eq!(real_macos((27, 4)), (27, 4));
    }

    #[test]
    fn it_asks_one_question_at_a_time_and_each_only_once() {
        for mic in [Mic::Allowed, Mic::Denied, Mic::Restricted] {
            let mut asked = Vec::new();
            let new = Access { mic: Mic::NotAsked, hear: false, press: false };
            assert_eq!(next_question(new, &mut asked, true), Some(Need::Mic));
            // While the microphone question is open, the other one waits.
            assert_eq!(next_question(new, &mut asked, true), None);
            let answered = Access { mic, ..new };
            assert_eq!(next_question(answered, &mut asked, true), Some(Need::Keys), "{mic:?}");
            assert_eq!(next_question(answered, &mut asked, true), None, "{mic:?}");
            // macOS can allow hearing a second after pasting, so that question waits for it.
            let pastes = Access { press: true, ..answered };
            assert_eq!(next_question(pastes, &mut asked, false), None, "{mic:?}");
            assert_eq!(next_question(pastes, &mut asked, true), Some(Need::Hearing), "{mic:?}");
            assert_eq!(next_question(pastes, &mut asked, true), None, "{mic:?}");
        }
        assert_eq!(next_question(ALL_GOOD, &mut Vec::new(), true), None);
        // A denied microphone is never asked for: macOS would ignore it.
        assert_eq!(next_question(Access { mic: Mic::Denied, ..ALL_GOOD }, &mut Vec::new(), true), None);
    }

    #[test]
    fn turning_the_keys_off_on_purpose_brings_no_question() {
        let mut asked = Vec::new();
        assert_eq!(next_question(ALL_GOOD, &mut asked, true), None);
        assert_eq!(next_question(Access { press: false, ..ALL_GOOD }, &mut asked, true), None);
        assert_eq!(next_question(Access { hear: false, ..ALL_GOOD }, &mut asked, true), None);
    }

    /// Asked while pasting is still off, macOS writes down a "no" that later blocks the talk key.
    #[test]
    fn hearing_is_never_asked_for_before_pasting_is_allowed() {
        for mic in [Mic::Allowed, Mic::NotAsked, Mic::Denied, Mic::Restricted] {
            for hear in [false, true] {
                let access = Access { mic, hear, press: false };
                assert_ne!(access.keys_missing(), Some(Need::Hearing));
                let mut asked = Vec::new();
                for _ in 0..4 {
                    assert_ne!(next_question(access, &mut asked, true), Some(Need::Hearing), "{access:?}");
                }
            }
        }
    }

    /// macOS drops a paste it doesn't allow without an error, and the words would be gone.
    #[test]
    fn a_paste_is_not_tried_once_the_permission_is_taken_away() {
        assert!(may_press(true, true, || panic!("allowed already")));
        assert!(may_press(false, false, || true), "someone who only allowed single apps can paste there");
        assert!(!may_press(false, false, || false));
        assert!(!may_press(false, true, || true), "an open app still hears yes after it was taken away");
    }

    #[test]
    fn each_half_of_the_keys_leads_to_its_own_page() {
        for macos in VERSIONS {
            let hearing = notice(&State::new(Access { hear: false, ..ALL_GOOD }, macos)).unwrap();
            assert_eq!((hearing.need, hearing.title), (Need::Hearing, "Your talk key is off"));
            assert!(hearing.says.contains("Input Monitoring") && hearing.steps[0].contains("Input Monitoring"));
            assert!(!hearing.says.contains(page(Need::Keys, macos)), "that page is fine already");
            assert!(hearing.steps[1].contains("even if its switch is on"), "off and on isn't enough");
            assert!(hearing.ask.is_some() && hearing.open.is_some());

            let pasting = notice(&State::new(Access { press: false, ..ALL_GOOD }, macos)).unwrap();
            assert_eq!((pasting.need, pasting.title), (Need::Keys, "Pasting is off"));
            assert!(pasting.says.contains(page(Need::Keys, macos)));
        }
    }

    #[test]
    fn nothing_promises_what_a_managed_mac_will_not_do() {
        let s = state(Mic::Restricted, false, (27, 4));
        let all = [&notice(&s).unwrap().says, also_keys(&s).unwrap(), bar_words(Mic::Restricted).unwrap()].join(" ");
        for promise in ["After this", "fix it", "Choose Allow", "turn it on"] {
            assert!(!all.contains(promise), "{promise}: {all}");
        }
        assert_eq!(also_keys(&state(Mic::Denied, false, (27, 4))), Some(THEN_KEYS));
        assert_eq!(also_keys(&state(Mic::Denied, true, (27, 4))), None);
        assert_eq!(also_keys(&state(Mic::Allowed, false, (27, 4))), None);
        // Only what is really off gets a mention.
        for mic in [Mic::NotAsked, Mic::Denied, Mic::Restricted] {
            let also = |hear, press| also_keys(&State::new(Access { mic, hear, press }, (27, 4))).map(str::to_lowercase);
            assert_eq!(also(true, true), None);
            let (deaf, mute) = (also(false, true).unwrap(), also(true, false).unwrap());
            assert!(deaf.contains("talk key") && !deaf.contains("pasting"), "{deaf}");
            assert!(mute.contains("pasting") && !mute.contains("talk key"), "{mute}");
        }
        // While macOS is asking, "off" would contradict its question.
        assert!(bar_words(Mic::NotAsked).unwrap().contains("Allow") && !bar_words(Mic::NotAsked).unwrap().contains("off"));
    }

    #[test]
    fn every_missing_permission_has_words_and_a_way_forward() {
        for macos in VERSIONS {
            assert_eq!(notice(&State::new(ALL_GOOD, macos)), None);
            for mic in [Mic::NotAsked, Mic::Denied, Mic::Restricted] {
                let found = notice(&state(mic, false, macos)).expect("a notice");
                assert_eq!(found.need, Need::Mic, "the microphone comes first");
                // Only a question that macOS will really show gets a button.
                assert_eq!(found.ask.is_some(), mic == Mic::NotAsked, "{mic:?}");
                assert_eq!(found.open.is_some(), mic == Mic::Denied, "{mic:?}");
            }
            let keys = notice(&state(Mic::Allowed, false, macos)).expect("a notice");
            assert_eq!((keys.need, keys.ask, keys.open), (Need::Keys, Some("Ask again"), Some("Open System Settings")));
            assert!(keys.says.contains(page(Need::Keys, macos)), "{macos:?}: {}", keys.says);
            assert!(keys.steps[0].contains(page(Need::Keys, macos)), "{macos:?}");
        }
    }

    #[test]
    fn the_steps_match_the_page_people_find() {
        let old = key_steps((26, 1)).join(" ");
        assert!(old.contains("Turn on Draftr") && !old.contains("Override"));
        let new = key_steps((27, 4)).join(" ");
        assert!(new.contains("Choose Override System Protections") && new.contains("Allow System & App Protection Override"));
        assert!(!new.contains("Accessibility"), "that page is empty for Draftr on 27.3 and later");
    }

    #[test]
    fn asking_again_says_what_to_do_when_macos_stays_silent() {
        let mut s = state(Mic::Allowed, false, (27, 4));
        assert!(!notice(&s).unwrap().says.contains("asked macOS again"));
        s.asked = Some(Need::Keys);
        assert!(notice(&s).unwrap().says.contains("If no question appeared"));
    }

    #[test]
    fn a_new_answer_starts_the_notice_afresh() {
        let mut s = state(Mic::Denied, false, (27, 4));
        (s.steps, s.asked, s.hidden) = (Some(Need::Mic), Some(Need::Mic), true);
        assert!(!s.update(s.access), "nothing new keeps what the person chose");
        assert!(s.hidden && s.steps.is_some());
        assert!(s.update(Access { mic: Mic::Allowed, hear: false, press: false }));
        assert_eq!((s.steps, s.asked, s.hidden), (None, None, false));
        assert_eq!(s.macos, (27, 4));
    }

    #[test]
    fn a_blocked_microphone_never_looks_like_a_silent_recording() {
        assert_eq!(mic_refusal(Mic::Allowed), None);
        for mic in [Mic::NotAsked, Mic::Denied, Mic::Restricted] {
            let why = mic_refusal(mic).expect("a reason");
            assert!(why.contains("microphone") && !why.ends_with('.'), "{why}");
        }
        assert!(mic_refusal(Mic::Denied).unwrap().contains("Privacy & Security \u{2192} Microphone"));
    }

    #[test]
    fn the_problem_report_line_only_has_states() {
        assert_eq!(summary(ALL_GOOD), "microphone allowed, talk key allowed, pasting allowed");
        assert_eq!(summary(Access { mic: Mic::Denied, hear: false, press: true }), "microphone denied, talk key missing, pasting allowed");
    }
}
