//! Home while you talk: your words are large at once, stay five seconds after you finish, and a
//! failed paste keeps them. Original and Classic stay as they were.
use super::look_home_tests::{Seen, Stage, LOOKS, WINDOWS};
use super::*;
use crate::engine::RecordingMode;
use crate::look_style::{Look, LookPages};
use crate::storage::HistoryEntry;
use crate::theme::LayoutId;
use eframe::egui::{Event, Key};

const SAID: &str = "Move the review to Friday and tell Dana the numbers are ready.";

fn home(label: &str) -> (std::path::PathBuf, DraftrApp) {
    let path = close_policy_tests::test_profile(label);
    let mut app = close_policy_tests::make_test_app(&path);
    app.history = vec![entry("Call the printer before lunch.", "paste confirmed", "")];
    app.mics = vec!["USB microphone".into()];
    (path, app)
}

fn entry(text: &str, outcome: &str, kind: &str) -> HistoryEntry {
    HistoryEntry { when: "2026-12-23 16:02".into(), raw: text.into(), cleaned: text.into(), seconds: 6.0, app_name: "Notepad".into(), outcome: outcome.into(), kind: kind.into(), ..Default::default() }
}

fn talk(app: &mut DraftrApp, words: &str) {
    app.snap.phase = Phase::Recording;
    app.snap.live_text = words.into();
    app.snap.started = Some(Instant::now());
}

/// The words land the way the engine reports them: first the entry, then it goes idle.
fn finish(app: &mut DraftrApp, entry: HistoryEntry) {
    app.snap.phase = Phase::Working;
    app.core.emit(UiEvent::History(entry));
    app.drain_events();
    app.snap.phase = Phase::Idle;
}

fn miss(app: &mut DraftrApp) -> u64 {
    let reason = "Not sent · Notepad runs as administrator.".into();
    app.core.emit(UiEvent::Retained { text: SAID.into(), reason, kind: crate::engine::RetainedKind::MissedDelivery });
    finish(app, entry(SAID, "kept in Draftr", ""));
    *app.runtime.retained_ids.last().unwrap()
}

fn reset(app: &mut DraftrApp) {
    (app.snap.phase, app.snap.started, app.snap.engine) = (Phase::Idle, None, EngineState::Ready("CPU".into()));
    (app.snap.status, app.snap.live_text, app.snap.live_note) = Default::default();
    app.snap_hands_free = false;
    app.runtime.retained.clear();
    app.dictate_ui = Default::default();
    app.history.truncate(1);
    app.assistant_reply = None;
    app.toast = None;
}

fn words(seen: &Seen) -> String {
    seen.texts.iter().map(|t| t.0.trim()).collect::<Vec<_>>().join(" ")
}

/// The dashboard is there when its switches are.
fn dashboard(seen: &Seen) -> bool {
    seen.says("Last 7 days") && seen.says("Ready when you are")
}

fn large(seen: &Seen, words: &str) -> bool {
    seen.texts.iter().any(|(t, r)| t.contains(words) && r.height() >= 20.0)
}

#[test]
fn your_words_are_large_as_soon_as_you_talk() {
    let (path, mut app) = home("look-talk-live");
    for look in LOOKS {
        for window in WINDOWS {
            let at = format!("{look:?} {window:?}");
            reset(&mut app);
            let stage = Stage::at(&mut app, look, window, Page::Dictate);
            assert!(dashboard(&stage.run(&mut app, vec![])), "{at}");
            talk(&mut app, "");
            // The very next picture, with nothing said yet.
            let seen = stage.run(&mut app, vec![]);
            assert!(seen.says("Keep going") && seen.says("Listening") && !dashboard(&seen), "{at}: {}", words(&seen));
            assert!(words(&seen).contains("Your words appear here a couple of seconds after you start."), "{at}");
            talk(&mut app, "Move the review");
            let seen = stage.run(&mut app, vec![]);
            assert!(large(&seen, "Move the review") && seen.says("0:00"), "{at}");
            assert!(words(&seen).contains("Let go of your key to finish. Esc throws it away. This is a rough draft."), "{at}");
            assert!(matches!(stage.click(&mut app, "Finish")[..], [UiAction::FinishDictation]), "{at}");
            assert!(matches!(stage.click(&mut app, "Discard")[..], [UiAction::CancelDictation]), "{at}");
            assert!(app.tour_registry.rect_of("dictate.puck").is_some() && app.tour_registry.rect_of("home.options").is_some(), "{at}");
            app.snap.live_note = "Preview paused".into();
            assert!(stage.run(&mut app, vec![]).says("Preview paused"), "{at}");

            // Thrown away: the dashboard is back at once.
            app.snap.phase = Phase::Idle;
            assert!(dashboard(&stage.run(&mut app, vec![])), "{at}");
        }
    }
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn each_way_to_talk_says_what_it_is_and_how_to_finish() {
    let (path, mut app) = home("look-talk-kinds");
    for look in LOOKS {
        for window in WINDOWS {
            let at = format!("{look:?} {window:?}");
            reset(&mut app);
            let stage = Stage::at(&mut app, look, window, Page::Dictate);
            talk(&mut app, "Shorter");
            for (mode, test, free, title, name, how) in [
                (RecordingMode::Dictation, true, true, "Keep going", "Voice test", if window.1 { "Finish saves it to Recent, below." } else { "Finish saves it to History." }),
                (RecordingMode::Dictation, false, true, "Keep going", "Hands-free", "Tap your key again to finish."),
                (RecordingMode::Command, false, false, "What should I change?", "Command Mode", "Let go of your key to finish."),
                (RecordingMode::Assistant, false, false, "What's your question?", "Ask Screen", "Let go of your key to finish."),
            ] {
                (app.dictate_ui.recording_mode, app.dictate_ui.voice_test, app.snap_hands_free) = (mode, test, free);
                let seen = stage.run(&mut app, vec![]);
                assert!(seen.says(title) && seen.says(name) && words(&seen).contains(how), "{at}: {}", words(&seen));
                assert_eq!(words(&seen).contains("rough draft"), mode == RecordingMode::Dictation, "{at}: {name}");
                assert!(large(&seen, "Shorter"), "{at}: {name}");
            }

            // Live words can be off. You can turn them on from here.
            app.snap.live_text.clear();
            app.settings.live_preview = false;
            assert!(words(&stage.run(&mut app, vec![])).contains("Live words are off. Your text appears when you finish."), "{at}");
            assert!(matches!(stage.click(&mut app, "Turn them on")[..], [UiAction::ShowSetting("live-words")]), "{at}");
            app.settings.live_preview = true;

            // While I work on it.
            (app.snap.phase, app.snap.status) = (Phase::Working, "Editing highlighted text".into());
            app.snap.live_text = "Make it shorter".into();
            let seen = stage.run(&mut app, vec![]);
            assert!(seen.says("One moment") && seen.says("Editing highlighted text") && large(&seen, "Make it shorter"), "{at}");
            (app.snap.live_note, app.dictate_ui.polishing_active) = ("Formatting".into(), true);
            app.dictate_ui.live_clean_stream = "Make".into();
            let seen = stage.run(&mut app, vec![]);
            assert!(large(&seen, "Make") && !seen.says("cipher") && !dashboard(&seen), "{at}");
        }
    }
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn your_words_stay_five_seconds_and_longer_when_you_point_at_them() {
    let (path, mut app) = home("look-talk-after");
    for look in LOOKS {
        for window in WINDOWS {
            let at = format!("{look:?} {window:?}");
            reset(&mut app);
            let stage = Stage::at(&mut app, look, window, Page::Dictate);
            let over = |app: &mut DraftrApp| app.dictate_ui.landed.as_mut().unwrap().until = Instant::now() - Duration::from_millis(1);
            talk(&mut app, "Move the review");
            stage.run(&mut app, vec![]);
            let before = Instant::now();
            finish(&mut app, entry(SAID, "paste confirmed", ""));
            let seen = stage.run(&mut app, vec![]);
            assert!(seen.says("Done") && seen.says("Typed in Notepad") && large(&seen, "Move the review") && !dashboard(&seen), "{at}: {}", words(&seen));
            assert_eq!(words(&seen).matches("Move the review").count(), 1, "{at}: said once");
            assert!(seen.says("Call the printer"), "{at}: older words are still below");
            let stays = app.dictate_ui.landed.as_ref().unwrap().until - before;
            assert!(stays >= Duration::from_secs(5) && stays < Duration::from_secs(6), "{at}: {stays:?}");
            assert!(matches!(&stage.click(&mut app, "Copy")[..], [UiAction::CopyText(t, _)] if t == SAID), "{at}");
            over(&mut app);
            let seen = stage.run(&mut app, vec![]);
            assert!(dashboard(&seen) && seen.says("Move the review"), "{at}: the dashboard is back, and Recent has the words");

            // Pointing at them keeps them. A mouse that was already there does not.
            app.history.truncate(1);
            finish(&mut app, entry(SAID, "paste confirmed", ""));
            let on_words = stage.run(&mut app, vec![]).texts.iter().find(|t| t.0.contains("Move the review")).unwrap().1.center();
            finish(&mut app, entry(SAID, "paste confirmed", ""));
            app.dictate_ui.landed.as_mut().unwrap().text = SAID.into();
            stage.run(&mut app, vec![Event::PointerMoved(on_words)]);
            over(&mut app);
            assert!(dashboard(&stage.run(&mut app, vec![])), "{at}: a resting mouse");
            finish(&mut app, entry(SAID, "paste confirmed", ""));
            stage.run(&mut app, vec![]);
            stage.run(&mut app, vec![Event::PointerMoved(on_words + vec2(3.0, 0.0))]);
            for _ in 0..3 {
                over(&mut app);
                assert!(!dashboard(&stage.run(&mut app, vec![])), "{at}: pointing");
            }
            stage.run(&mut app, vec![Event::PointerGone]);
            over(&mut app);
            assert!(dashboard(&stage.run(&mut app, vec![])), "{at}: pointed away");

            // So does the keyboard on Copy.
            finish(&mut app, entry(SAID, "text sent", ""));
            assert!(stage.run(&mut app, vec![]).says("Sent to Notepad"), "{at}: not proven, so not called typed");
            for _ in 0..80 {
                if app.dictate_ui.landed.as_ref().is_some_and(|l| l.focused()) {
                    break;
                }
                stage.run(&mut app, vec![Event::Key { key: Key::Tab, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }]);
            }
            over(&mut app);
            assert!(!dashboard(&stage.run(&mut app, vec![])), "{at}: Copy has the keyboard");

            // Talking again starts over.
            talk(&mut app, "");
            let seen = stage.run(&mut app, vec![]);
            assert!(!large(&seen, "Move the review") && app.dictate_ui.landed.is_none(), "{at}");
        }
    }
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn a_failed_paste_keeps_your_words_until_you_put_them_away() {
    let (path, mut app) = home("look-talk-failed");
    for look in LOOKS {
        for window in WINDOWS {
            let at = format!("{look:?} {window:?}");
            reset(&mut app);
            let stage = Stage::at(&mut app, look, window, Page::Dictate);
            let id = miss(&mut app);
            app.dictate_ui.landed.as_mut().unwrap().until = Instant::now() - Duration::from_secs(60);
            let seen = stage.run(&mut app, vec![]);
            assert!(seen.says("Your text is safe") && seen.says("Notepad runs as administrator.") && large(&seen, "Move the review"), "{at}: {}", words(&seen));
            assert!(seen.says("1 kept") && !dashboard(&seen), "{at}");
            assert!(matches!(stage.click(&mut app, "Copy")[..], [UiAction::CopyKept(k)] if k == id), "{at}");
            assert!(matches!(stage.click(&mut app, "Report it")[..], [UiAction::OpenProblemReportLatest]), "{at}");
            stage.click(&mut app, "Later");
            let seen = stage.run(&mut app, vec![]);
            assert!(dashboard(&seen) && seen.says("1 kept"), "{at}: put away, still kept");

            // Taken out of Kept, looked at in Kept, or Talk pressed again: they go too.
            for how in 0..3 {
                reset(&mut app);
                let id = miss(&mut app);
                assert!(!dashboard(&stage.run(&mut app, vec![])), "{at}");
                match how {
                    0 => drop(app.remove_retained_at(0)),
                    1 => app.handle_actions(&stage.ctx, vec![UiAction::ReviewKept]),
                    _ => app.handle_actions(&stage.ctx, vec![UiAction::GoPage(Page::Dictate)]),
                }
                let seen = stage.run(&mut app, vec![]);
                assert!(dashboard(&seen) && app.dictate_ui.kept.open == (how == 1), "{at}: {how} {id}");
            }

            // The microphone or speech can break while they wait here. That is still said, with its ways out.
            reset(&mut app);
            miss(&mut app);
            let mics = std::mem::take(&mut app.mics);
            let seen = stage.run(&mut app, vec![]);
            assert!(large(&seen, "Move the review") && seen.says("No microphone found") && seen.says("Refresh mics"), "{at}: {}", words(&seen));
            seen.assert_tidy(&at);
            app.mics = mics;
            assert!(!stage.run(&mut app, vec![]).says("Refresh mics"), "{at}");
            app.snap.engine = EngineState::Unavailable("The speech model is missing.".into());
            let seen = stage.run(&mut app, vec![]);
            assert!(large(&seen, "Move the review") && words(&seen).contains("The speech model is missing."), "{at}: {}", words(&seen));

            // The two other ways a paste can fail.
            for (outcome, title, why) in [
                ("copied to clipboard", "Press Ctrl+V", "I couldn't type it there, so I copied it for you."),
                ("sent to Windows · paste not confirmed", "Did it arrive?", "Check the original app before pasting."),
            ] {
                reset(&mut app);
                finish(&mut app, entry(SAID, outcome, ""));
                app.dictate_ui.landed.as_mut().unwrap().until = Instant::now() - Duration::from_secs(60);
                let seen = stage.run(&mut app, vec![]);
                assert!(seen.says(title) && words(&seen).contains(why) && large(&seen, "Move the review"), "{at}: {}", words(&seen));
            }

            // History could not be saved, so this is the only copy.
            reset(&mut app);
            let reason = "History could not be saved. Copy your text before closing Draftr.".to_owned();
            app.core.emit(UiEvent::Retained { text: SAID.into(), reason, kind: crate::engine::RetainedKind::HistorySaveFailed });
            app.drain_events();
            let seen = stage.run(&mut app, vec![]);
            assert!(seen.says("Copy this first") && words(&seen).contains("History could not be saved.") && large(&seen, "Move the review"), "{at}");
        }
    }
    // Clearing history clears them from the page as well.
    reset(&mut app);
    let stage = Stage::at(&mut app, Look::Line, WINDOWS[0], Page::Dictate);
    finish(&mut app, entry(SAID, "copied to clipboard", ""));
    app.clear_history_with(|| Ok(()), Vec::new);
    assert!(app.history.is_empty() && !words(&stage.run(&mut app, vec![])).contains("Move the review"));
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn a_voice_test_goes_to_its_box_and_an_answer_stays() {
    let (path, mut app) = home("look-talk-test");
    for look in LOOKS {
        let stage = Stage::at(&mut app, look, WINDOWS[0], Page::Dictate);
        reset(&mut app);
        app.core.emit(UiEvent::HomeSandbox(SAID.into()));
        finish(&mut app, entry(SAID, "voice test", "voice_test"));
        let seen = stage.run(&mut app, vec![]);
        assert!(seen.says("Done") && seen.says("Voice test") && large(&seen, "Move the review"), "{look:?}");
        app.dictate_ui.landed = None;
        assert!(dashboard(&stage.run(&mut app, vec![])) && app.dictate_ui.sandbox_text == SAID, "{look:?}");

        // Typing in that box: it stays while you talk, and keeps your cursor.
        let id = egui::Id::new(ui::dictate_lab::DICTATE_SANDBOX_ID);
        stage.ctx.memory_mut(|m| m.request_focus(id));
        stage.run(&mut app, vec![]);
        talk(&mut app, "And one more");
        for _ in 0..3 {
            stage.run(&mut app, vec![]);
        }
        assert!(stage.ctx.memory(|m| m.has_focus(id)), "{look:?}");
        app.core.emit(UiEvent::HomeSandbox("And one more thing.".into()));
        finish(&mut app, entry("And one more thing.", "voice test", "voice_test"));
        assert!(dashboard(&stage.run(&mut app, vec![])) && stage.ctx.memory(|m| m.has_focus(id)), "{look:?}: the words are in the box you are in");
        stage.ctx.memory_mut(|m| m.surrender_focus(id));

        // An answer about your screen has its own card, also while it is being written.
        reset(&mut app);
        talk(&mut app, "What is this error?");
        app.dictate_ui.recording_mode = RecordingMode::Assistant;
        app.snap.phase = Phase::Working;
        app.assistant_reply = Some(crate::engine::AssistantReply { question: "What is this error?".into(), answer: "The disk is full.".into(), streaming: true, ..Default::default() });
        let seen = stage.run(&mut app, vec![]);
        assert!(seen.says("One moment") && seen.says("The disk is full."), "{look:?}: {}", words(&seen));
        app.snap.phase = Phase::Idle;
        let seen = stage.run(&mut app, vec![]);
        assert!(dashboard(&seen) && seen.says("The disk is full."), "{look:?}");
    }
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn original_and_classic_keep_their_own_way_and_the_tour_its_dashboard() {
    let (path, mut app) = home("look-talk-others");
    for (look, pages) in [(Look::Original, LookPages::New), (Look::Line, LookPages::Classic), (Look::CommandDeck, LookPages::Classic)] {
        reset(&mut app);
        app.settings.look_pages = pages;
        let stage = Stage::at(&mut app, look, WINDOWS[0], Page::Dictate);
        talk(&mut app, "Move the review");
        let seen = stage.run(&mut app, vec![]);
        assert!(!seen.says("Keep going") && seen.says("Provisional."), "{look:?}");
        finish(&mut app, entry(SAID, "paste confirmed", ""));
        let seen = stage.run(&mut app, vec![]);
        assert!(app.dictate_ui.landed.is_none() && !large(&seen, "Move the review") && seen.says("Ready when you are"), "{look:?}");
    }
    reset(&mut app);
    app.settings.look_pages = LookPages::New;
    let stage = Stage::at(&mut app, Look::Line, WINDOWS[0], Page::Dictate);
    miss(&mut app);
    app.handle_actions(&stage.ctx, vec![UiAction::TourStart]);
    assert!(stage.run(&mut app, vec![]).says("Last 7 days"), "each stop points at the dashboard");
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn large_words_stay_tidy_and_the_buttons_in_reach() {
    let (path, mut app) = home("look-talk-tidy");
    let long = format!("{} And averyveryverylongwordwithoutasinglespaceinitthatcannotbebrokenanywhereatallbecauseitisalink.", [SAID; 40].join(" "));
    let mut wrong = Vec::new();
    for look in LOOKS {
        for window in WINDOWS {
            for text in ["Hi", SAID, &long] {
                for part in ["talking", "working", "done", "failed"] {
                    let at = format!("{look:?} {window:?} {part} {} letters", text.len());
                    reset(&mut app);
                    let mut stage = Stage::at(&mut app, look, window, Page::Dictate);
                    // The real height: Finish and Copy must be there without scrolling.
                    stage.size.y = window.3;
                    talk(&mut app, text);
                    match part {
                        "working" => (app.snap.phase, app.snap.status) = (Phase::Working, "Editing highlighted text and checking it once more".into()),
                        "done" => finish(&mut app, entry(text, "paste confirmed", "")),
                        "failed" => {
                            let reason = "Not sent · The original destination lost focus. Click the text box there, then paste your words with Ctrl+V.".into();
                            app.core.emit(UiEvent::Retained { text: text.into(), reason, kind: crate::engine::RetainedKind::MissedDelivery });
                            finish(&mut app, entry(text, "kept in Draftr", ""));
                        }
                        _ => {}
                    }
                    stage.run(&mut app, vec![]);
                    let seen = stage.run(&mut app, vec![]);
                    wrong.extend(seen.untidy(&at));
                    // Whole lines, not slices: a line is as high as its letters need.
                    let shown: Vec<_> = seen.texts.iter().filter(|t| !t.0.trim().is_empty() && text.contains(t.0.trim()) && t.0.len() > 1).collect();
                    if text != long && (!words(&seen).contains(text) || shown.iter().any(|t| t.1.height() < 20.0)) {
                        wrong.push(format!("{at}: some of the words are cut off: {shown:?}"));
                    }
                    if text == long && shown.len() < 5 {
                        wrong.push(format!("{at}: only {} lines of a long text", shown.len()));
                    }
                    for button in ["Finish", "Copy", "Later"] {
                        let foot = if window.0 == LayoutId::Compact { 62.0 } else { 0.0 };
                        for (_, r) in seen.named.iter().filter(|n| n.0 == button) {
                            if r.bottom() > window.3 - foot {
                                wrong.push(format!("{at}: {button} is at {r:?}, below the window"));
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    close_policy_tests::remove_test_profile(&path);
}
