//! Missing Mac permissions, pressed through like a person would. Every platform runs these with
//! made-up answers, so they never touch the real permissions.
use super::look_home_tests::{Stage, WINDOWS};
use super::*;
use crate::look_style::Look;
use crate::permissions::{self, Access, Mic, Need, State};
use crate::theme::LayoutId;
use crate::ui::first_launch::{FirstLaunch, Moment};
use crate::ui::HomeDrawer;

const LOOKS: [Look; 3] = [Look::Original, Look::CommandDeck, Look::Line];
const SMALL: (LayoutId, bool, f32, f32) = (LayoutId::Compact, false, 480.0, 760.0);

fn mac(label: &str, state: Option<State>) -> (std::path::PathBuf, DraftrApp) {
    let path = close_policy_tests::test_profile(label);
    let mut app = close_policy_tests::make_test_app(&path);
    app.dictate_ui.permissions = state;
    app.mics = vec!["Built-in".into()];
    (path, app)
}

fn state(app: &DraftrApp) -> State {
    app.dictate_ui.permissions.expect("a Mac")
}

/// Presses a button and lets the app do what it does.
fn press(stage: &Stage, app: &mut DraftrApp, name: &str) {
    let actions = stage.click(app, name);
    assert!(!actions.is_empty(), "{name} does nothing");
    app.handle_actions(&stage.ctx, actions);
}

#[test]
fn a_missing_permission_is_clear_in_every_look_and_window() {
    let (path, mut app) = mac("permissions-looks", None);
    for look in LOOKS {
        for window in WINDOWS {
            for (name, title, buttons) in [
                ("keys", "Your talk key and pasting are off", &["Open System Settings", "Ask again", "Steps", "Not now"][..]),
                ("hearing", "Your talk key is off", &["Open System Settings", "Ask again", "Steps", "Not now"]),
                ("pasting", "Pasting is off", &["Open System Settings", "Ask again", "Steps", "Not now"]),
                ("mic", "The microphone is off for Draftr", &["Open microphone settings", "Steps", "Not now"]),
                ("ask", "Draftr needs your microphone", &["Allow microphone", "Not now"]),
                ("blocked", "This Mac blocks the microphone", &["Not now"]),
            ] {
                let at = format!("{name} {look:?} {window:?}");
                app.dictate_ui.permissions = permissions::demo(name);
                let stage = Stage::at(&mut app, look, window, Page::Dictate);
                let seen = stage.run(&mut app, vec![]);
                assert!(seen.says(title), "{at}");
                assert!(seen.untidy(&at).iter().all(|w| !w.contains(title)), "{at}");
                for button in buttons {
                    let (_, place) = seen.named.iter().find(|(n, _)| n == button).unwrap_or_else(|| panic!("{at}: no {button}"));
                    assert!(place.bottom() < window.3 && place.right() < window.2, "{at}: {button} is off the screen");
                }
                // macOS shows the microphone question once, so nothing may promise it again.
                assert_eq!(seen.named.iter().any(|(n, _)| n == "Ask again"), ["keys", "hearing", "pasting"].contains(&name), "{at}");
            }
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn nothing_shows_on_windows_or_when_all_is_allowed() {
    let (path, mut app) = mac("permissions-fine", None);
    for look in LOOKS {
        for answer in [None, permissions::demo("fine")] {
            app.dictate_ui.permissions = answer;
            let stage = Stage::at(&mut app, look, SMALL, Page::Dictate);
            let seen = stage.run(&mut app, vec![]);
            for words in ["macOS", "Ask again", "talk key is off", "Mic off", "Key off"] {
                assert!(!seen.says(words), "{look:?} {answer:?}: {words}");
            }
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn each_button_leads_to_the_next_step() {
    let (path, mut app) = mac("permissions-press", permissions::demo("keys"));
    let stage = Stage::at(&mut app, Look::Original, SMALL, Page::Dictate);
    let steps = "Choose Override System Protections";
    assert!(!stage.run(&mut app, vec![]).says(steps), "short until someone wants them");

    press(&stage, &mut app, "Ask again");
    assert_eq!(state(&app).asked, Some(Need::Keys));
    let seen = stage.run(&mut app, vec![]);
    assert!(seen.says("If no question appeared") && seen.says(steps));

    // Out of the way, but never gone.
    press(&stage, &mut app, "Not now");
    let seen = stage.run(&mut app, vec![]);
    assert!(seen.says("Your talk key and pasting are off") && !seen.says(steps));
    press(&stage, &mut app, "Fix it");
    assert!(stage.run(&mut app, vec![]).says(steps));

    app.dictate_ui.permissions = permissions::demo("keys");
    assert!(!stage.run(&mut app, vec![]).says(steps));
    press(&stage, &mut app, "Open System Settings");
    assert!(stage.run(&mut app, vec![]).says(steps), "the steps stay readable next to System Settings");

    // Allowed in System Settings while Draftr is open: the message goes away by itself.
    app.permissions_are(Access { mic: Mic::Allowed, hear: true, press: true });
    let seen = stage.run(&mut app, vec![]);
    assert!(!seen.says("Your talk key and pasting are off") && !seen.says("Key off"));
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

/// After an update, macOS can keep an old answer on two pages. Fixing the first has to lead to the
/// second, by name. Draftr used to go on pointing at the page that was already right.
#[test]
fn the_message_moves_on_to_the_second_page() {
    for look in LOOKS {
        let (path, mut app) = mac("permissions-second", permissions::demo("keys"));
        let stage = Stage::at(&mut app, look, SMALL, Page::Dictate);
        // Lines can break inside a page's name.
        let all = |seen: &super::look_home_tests::Seen| seen.texts.iter().flat_map(|(t, _)| t.split_whitespace()).collect::<Vec<_>>().join(" ");
        let first = all(&stage.run(&mut app, vec![]));
        assert!(first.contains("System & App Protection Override") && !first.contains("Input Monitoring"), "{look:?}: {first}");

        app.permissions_are(Access { mic: Mic::Allowed, hear: false, press: true });
        let second = all(&stage.run(&mut app, vec![]));
        assert!(second.contains("Input Monitoring") && !second.contains("System & App Protection Override"), "{look:?}: {second}");
        press(&stage, &mut app, "Open System Settings");
        assert!(stage.run(&mut app, vec![]).says("even if its switch is on"), "{look:?}");
        press(&stage, &mut app, "Ask again");
        assert_eq!(state(&app).asked, Some(Need::Hearing), "{look:?}");
        let steps = stage.run(&mut app, vec![]);
        assert!(steps.says("If no question appeared") && steps.says("even if its switch is on"), "{look:?}");
        assert!(steps.cut.is_empty(), "{look:?}: {:?}", steps.cut);

        app.permissions_are(Access { mic: Mic::Allowed, hear: true, press: true });
        let done = stage.run(&mut app, vec![]);
        assert!(!done.says("Input Monitoring") && !done.says("talk key is off") && !done.says("Key off"), "{look:?}");
        drop(app);
        close_policy_tests::remove_test_profile(&path);
    }
}

#[test]
fn only_a_deaf_talk_key_is_called_off() {
    let (path, mut app) = mac("permissions-half", None);
    for (name, off) in [("keys", true), ("hearing", true), ("pasting", false), ("fine", false)] {
        app.dictate_ui.permissions = permissions::demo(name);
        assert_eq!(app.dictate_ui.keys_off(), off, "{name}");
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn a_blocked_microphone_never_starts_a_recording() {
    for (name, asked) in [("mic", None), ("ask", Some(Need::Mic))] {
        let (path, mut app) = mac("permissions-record", permissions::demo(name));
        let ctx = egui::Context::default();
        app.dictate_ui.permissions.as_mut().unwrap().hidden = true;
        app.handle_actions(&ctx, vec![UiAction::StartDictation]);
        // The voice test opens in the same step that starts a recording.
        assert!(app.dictate_ui.active_drawer != HomeDrawer::VoiceTest, "{name}");
        assert!(!state(&app).hidden, "{name}: trying to record brings the message back");
        assert_eq!(state(&app).asked, asked, "{name}");

        // With the answer in, it starts.
        app.permissions_are(Access { mic: Mic::Allowed, hear: false, press: false });
        app.mics = vec!["Built-in".into()];
        app.handle_actions(&ctx, vec![UiAction::StartDictation]);
        assert!(app.dictate_ui.active_drawer == HomeDrawer::VoiceTest, "{name}");
        drop(app);
        close_policy_tests::remove_test_profile(&path);
    }
}

#[test]
fn an_answer_clears_the_error_it_caused() {
    // A no counts too: "Choose Allow" next to "macOS won't ask again" would contradict itself.
    for (before, answer) in [(Mic::Denied, Mic::Allowed), (Mic::NotAsked, Mic::Denied), (Mic::NotAsked, Mic::Allowed)] {
        let (path, mut app) = mac("permissions-error", Some(State::new(Access { mic: before, hear: true, press: true }, (27, 4))));
        let error = format!("Couldn't start recording: {}.", permissions::mic_refusal(before).unwrap());
        app.core.shared.lock().unwrap().recording_error = error.clone();
        app.snap.recording_error = error.clone();
        app.mic_quiz.error = Some(error);
        app.permissions_are(Access { mic: answer, hear: true, press: true });
        assert!(app.snap.recording_error.is_empty() && app.mic_quiz.error.is_none(), "{before:?} {answer:?}");
        assert!(app.core.shared.lock().unwrap().recording_error.is_empty(), "{before:?} {answer:?}");
        drop(app);
        close_policy_tests::remove_test_profile(&path);
    }
}

#[test]
fn every_start_in_the_app_leads_to_the_fix() {
    let (path, mut app) = mac("permissions-starts", None);
    let ctx = egui::Context::default();
    let notes = app.scratchpad_ui.selected_note_id;
    for (name, action, from) in [
        ("home", UiAction::StartDictation, Page::Insights),
        ("meeting", UiAction::MeetingStart, Page::Meetings),
        ("note", UiAction::ScratchpadStartDictation, Page::Scratchpad),
        ("mic check", UiAction::MicQuizOpen, Page::Settings),
    ] {
        app.dictate_ui.permissions = permissions::demo("mic");
        app.core.shared.lock().unwrap().outcome = None;
        app.page = from;
        app.handle_actions(&ctx, vec![action]);
        assert!(app.page == Page::Dictate, "{name}: Home has the way to fix it");
        assert_eq!(state(&app).steps, Some(Need::Mic), "{name}");
        assert!(!app.mic_quiz.open && !app.meeting_ui.active, "{name}");
        assert_eq!(app.scratchpad_ui.selected_note_id, notes, "{name}: no empty note");
        // Nobody looks at the window when they start a meeting from the menu bar.
        let said = app.core.shared.lock().unwrap().outcome.clone().map(|o| o.0);
        assert_eq!(said.as_deref(), permissions::bar_words(Mic::Denied), "{name}");
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

/// Command Mode and Ask Screen run on their own thread, so this reads the source.
#[test]
fn every_failed_start_says_why_on_the_floating_bar() {
    let source = include_str!("../engine.rs");
    let starts: Vec<_> = source.match_indices("format!(\"Couldn't start ").filter(|(i, _)| source[*i..].lines().next().unwrap().contains("recording: {e}")).collect();
    assert_eq!(starts.len(), 3);
    for (i, _) in starts {
        let rest: String = source[i..].lines().take(6).collect();
        assert!(rest.contains("say_why_no_microphone()"), "{rest}");
    }
}

/// macOS gives a blocked app silence instead of an error, so each way in has to look first.
#[test]
#[cfg(not(target_os = "macos"))]
fn a_blocked_microphone_is_never_opened() {
    use crate::audio::{MicLevelMonitor, Recorder};
    for mic in [Mic::NotAsked, Mic::Denied, Mic::Restricted] {
        permissions::PRETEND_MIC.set(Some(mic));
        let why = permissions::mic_refusal(mic).unwrap();
        let recorder = Recorder::spawn(Default::default());
        assert_eq!(recorder.start_with_options("", false).unwrap_err(), why);
        assert_eq!(MicLevelMonitor::start("").err().unwrap(), format!("Couldn't use the microphone: {why}."));
        permissions::PRETEND_MIC.set(None);
    }
}

#[test]
fn not_now_lasts_and_any_change_takes_it_back() {
    let (path, mut app) = mac("permissions-later", permissions::demo("keys"));
    let ctx = egui::Context::default();
    app.handle_actions(&ctx, vec![UiAction::HidePermissionNotice]);
    assert!(app.settings.permission_notice_hidden);
    let saved = serde_json::to_string(&app.settings).unwrap();
    assert!(serde_json::from_str::<crate::storage::Settings>(&saved).unwrap().permission_notice_hidden);
    app.handle_actions(&ctx, vec![UiAction::ShowPermissionSteps]);
    assert!(!app.settings.permission_notice_hidden);

    app.handle_actions(&ctx, vec![UiAction::HidePermissionNotice]);
    app.permissions_are(Access { mic: Mic::Allowed, hear: true, press: true });
    assert!(!app.settings.permission_notice_hidden);
    // Taken away later, for example by an update: the full message is back.
    app.permissions_are(Access { mic: Mic::Allowed, hear: false, press: false });
    let stage = Stage::at(&mut app, Look::Original, SMALL, Page::Dictate);
    assert!(stage.run(&mut app, vec![]).named.iter().any(|(n, _)| n == "Open System Settings"));
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn an_empty_list_never_sends_a_mac_to_windows_settings() {
    let (path, mut app) = mac("permissions-list", None);
    app.settings_ui.section = SettingsSection::General;
    let ctx = egui::Context::default();
    for look in LOOKS {
        app.dictate_ui.permissions = permissions::demo("ask");
        app.mics.clear();
        let stage = Stage::at(&mut app, look, SMALL, Page::Settings);
        app.settings_ui.page.to = Some("microphone");
        stage.run(&mut app, vec![]);
        let seen = stage.run(&mut app, vec![]);
        for wrong in ["No microphone detected", "I can't find a microphone"] {
            assert!(!seen.says(wrong), "{look:?}: {wrong}");
        }
        app.handle_actions(&ctx, vec![UiAction::RefreshMics]);
        assert_eq!(state(&app).asked, Some(Need::Mic), "{look:?}: looking again asks macOS");
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

/// The listener kept its reason to itself for months. Whatever it stores has to reach a screen.
#[test]
fn why_the_talk_key_is_off_reaches_the_screen() {
    let (path, mut app) = mac("permissions-trouble", permissions::demo("fine"));
    app.core.set_shortcut_error("Your talk key is paused. Another app has locked the keyboard.");
    app.refresh_snap();
    for look in LOOKS {
        let stage = Stage::at(&mut app, look, SMALL, Page::Dictate);
        assert!(stage.run(&mut app, vec![]).says("Your talk key is paused"), "{look:?}");
    }
    // Pasting can be off at the same time, and both have to show.
    app.dictate_ui.permissions = permissions::demo("pasting");
    for look in LOOKS {
        let stage = Stage::at(&mut app, look, SMALL, Page::Dictate);
        let seen = stage.run(&mut app, vec![]);
        assert!(seen.says("Pasting is off") && seen.says("Your talk key is paused"), "{look:?}");
    }
    // Windows has its own words for these.
    app.dictate_ui.permissions = None;
    app.dictate_ui.key_trouble.clear();
    app.refresh_snap();
    assert!(app.dictate_ui.key_trouble.is_empty());
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn settings_shows_every_permission_with_a_way_to_change_it() {
    let (path, mut app) = mac("permissions-settings", permissions::demo("keys"));
    app.settings_ui.section = SettingsSection::System;
    for window in WINDOWS {
        app.dictate_ui.permissions = permissions::demo("keys");
        let stage = Stage::at(&mut app, Look::Original, window, Page::Settings);
        let seen = stage.run(&mut app, vec![]);
        for row in ["Mac permissions", "Microphone", "Talk key and pasting", "System & App Protection Override"] {
            assert!(seen.says(row), "{window:?}: {row}");
        }
        assert_eq!(seen.says("The other side of a call"), !window.1, "{window:?}: meetings are not in Dictation Only");
        press(&stage, &mut app, "Ask again");
        assert_eq!(state(&app).asked, Some(Need::Keys), "{window:?}");
        assert!(stage.run(&mut app, vec![]).says("Choose Override System Protections"), "{window:?}");
    }
    // Each half has its own row once macOS answers differently for the two.
    for (name, off, page, steps) in [
        ("hearing", Need::Hearing, "Off. macOS calls this Input Monitoring", "even if its switch is on"),
        ("pasting", Need::Keys, "Off. macOS calls this System & App Protection Override", "Choose Override System Protections"),
    ] {
        app.dictate_ui.permissions = permissions::demo(name);
        let stage = Stage::at(&mut app, Look::Original, SMALL, Page::Settings);
        let seen = stage.run(&mut app, vec![]);
        assert!(seen.says("Talk key") && seen.says("Pasting") && !seen.says("Talk key and pasting"), "{name}");
        assert!(seen.says(page), "{name}: {page}");
        press(&stage, &mut app, "Ask again");
        assert_eq!(state(&app).asked, Some(off), "{name}");
        assert!(stage.run(&mut app, vec![]).says(steps), "{name}: {steps}");
    }
    // Each row's button explains that row, even while the microphone is missing too.
    for name in ["mic", "ask", "blocked"] {
        app.dictate_ui.permissions = permissions::demo(name);
        let stage = Stage::at(&mut app, Look::Original, SMALL, Page::Settings);
        app.handle_actions(&stage.ctx, vec![UiAction::OpenPermissionSettings(Need::Keys)]);
        assert!(stage.run(&mut app, vec![]).says("Choose Override System Protections"), "{name}");
    }
    app.dictate_ui.permissions = None;
    let stage = Stage::at(&mut app, Look::Original, SMALL, Page::Settings);
    assert!(!stage.run(&mut app, vec![]).says("Mac permissions"), "not on Windows");
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
#[cfg(target_os = "macos")]
fn the_newer_settings_page_has_the_same_rows() {
    let (path, mut app) = mac("permissions-newer", None);
    for look in [Look::CommandDeck, Look::Line] {
        app.dictate_ui.permissions = permissions::demo("mic");
        let stage = Stage::at(&mut app, look, SMALL, Page::Settings);
        app.settings_ui.page.to = Some("permissions");
        stage.run(&mut app, vec![]);
        assert!(stage.run(&mut app, vec![]).says("Talk key and pasting"), "{look:?}");
        press(&stage, &mut app, "Ask again: Talk key and pasting");
        assert!(stage.run(&mut app, vec![]).says("Choose Override System Protections"), "{look:?}");
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn the_first_launch_asks_before_the_first_try() {
    for (width, height) in [(480.0, 760.0), (1140.0, 760.0)] {
        for (name, moment, words, button) in [
            ("ask", Moment::Voice, "Your microphone", "Allow microphone"),
            ("mic", Moment::Voice, "macOS asks only once", "Open microphone settings"),
            ("keys", Moment::Voice, "Press the button", "Press to speak"),
            ("keys", Moment::End(true), "System & App Protection Override", "Open System Settings"),
            ("mic", Moment::End(true), permissions::THEN_KEYS, "Open microphone settings"),
            ("blocked", Moment::Voice, "manages it can change it", "Skip this"),
            ("blocked", Moment::End(true), "Settings has a way", "Open Draftr"),
            ("fine", Moment::End(true), "Talk anywhere", "Open Draftr"),
        ] {
            let at = format!("{name} {moment:?} {width}");
            let (path, mut app) = mac("permissions-first", None);
            let stage = Stage::at(&mut app, Look::Original, SMALL, Page::Dictate);
            let stage = Stage { ctx: stage.ctx, size: vec2(width, height) };
            app.dictate_ui.permissions = permissions::demo(name);
            let mut screens = FirstLaunch::new(true, "en");
            screens.moment = moment;
            app.first_launch = Some(Box::new(screens));
            stage.run(&mut app, vec![]);
            stage.run(&mut app, vec![]);
            let seen = stage.run(&mut app, vec![]);
            assert!(seen.says(words), "{at}: {words} in {:?}", seen.texts);
            for (text, place) in &seen.texts {
                assert!(place.left() >= 0.0 && place.right() <= width, "{at}: {text:?} runs off the window");
            }
            assert!(seen.cut.is_empty(), "{at}: {:?}", seen.cut);
            let (_, place) = seen.named.iter().find(|(n, _)| n == button).unwrap_or_else(|| panic!("{at}: no {button}"));
            assert!(place.bottom() <= height && place.right() <= width, "{at}: {button} is off the window");
            if name == "ask" {
                stage.press(&mut app, place.center());
                assert_eq!(state(&app).asked, Some(Need::Mic), "{at}");
                let seen = stage.run(&mut app, vec![]);
                assert!(seen.says("macOS should be asking now"), "{at}");
                assert!(!seen.named.iter().any(|(n, _)| n == "Ask again"), "{at}: macOS asks once");
            }
            app.first_launch = None;
            drop(app);
            close_policy_tests::remove_test_profile(&path);
        }
    }
}

#[test]
fn the_message_works_from_the_keyboard() {
    let (path, mut app) = mac("permissions-keyboard", permissions::demo("keys"));
    let event = |key, pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE };
    for look in LOOKS {
        let stage = Stage::at(&mut app, look, SMALL, Page::Dictate);
        let named = stage.run(&mut app, vec![]).named;
        let mut done = Vec::new();
        // Enter only on the message's own buttons: "More" opens a menu that keeps the keyboard.
        for _ in 0..40 {
            stage.run(&mut app, vec![event(egui::Key::Tab, true)]);
            stage.run(&mut app, vec![event(egui::Key::Tab, false)]);
            let focus = stage.ctx.memory(|m| m.focused()).and_then(|id| stage.ctx.read_response(id)).map(|r| r.rect.center());
            for name in ["Open System Settings", "Ask again", "Steps", "Not now"] {
                if named.iter().any(|(n, place)| n == name && focus.is_some_and(|at| place.contains(at))) {
                    done.extend(stage.run(&mut app, vec![event(egui::Key::Enter, true)]).actions);
                    stage.run(&mut app, vec![event(egui::Key::Enter, false)]);
                }
            }
        }
        assert!(done.iter().any(|a| matches!(a, UiAction::OpenPermissionSettings(Need::Keys))), "{look:?}: open");
        assert!(done.iter().any(|a| matches!(a, UiAction::AskPermission(Need::Keys))), "{look:?}: ask");
        assert!(done.iter().any(|a| matches!(a, UiAction::ShowPermissionSteps)), "{look:?}: steps");
        assert!(done.iter().any(|a| matches!(a, UiAction::HidePermissionNotice)), "{look:?}: not now");
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

/// On a Mac, looking for microphones can freeze the window behind a question that is still open.
#[test]
fn draftr_looks_for_microphones_only_once_they_are_allowed() {
    let look = || vec!["Desk".to_owned()];
    for mic in [Mic::NotAsked, Mic::Denied, Mic::Restricted] {
        let state = State::new(Access { mic, hear: true, press: true }, (27, 4));
        let found = super::list_mics(false, Some(state), || panic!("looked while {mic:?}"));
        assert!(found.is_empty(), "{mic:?}");
    }
    let allowed = State::new(Access { mic: Mic::Allowed, hear: false, press: false }, (27, 4));
    assert_eq!(super::list_mics(false, Some(allowed), look), ["Desk"]);
    // Windows has no such question.
    assert_eq!(super::list_mics(false, None, look), ["Desk"]);
}
