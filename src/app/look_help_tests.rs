//! Help as drawn for the two redesigns: each question has a button that fixes it, all that
//! Original's Help can do is there, and nothing overlaps in any window.
use super::look_home_tests::{Seen, Stage, LOOKS, WINDOWS};
use super::*;
use crate::look_style::{Look, LookPages};
use crate::theme::LayoutId;
use crate::tour::{BUILT_IN_TOUR_STEPS, CHECKLIST_MILESTONES};
use crate::ui::help::FEATURE_JUMP_DIRECTORY;
use crate::ui::{DictionaryTab, InsightsTab};
use eframe::egui::{Event, Key};

type Window = (LayoutId, bool, f32, f32);

/// Help is not in the menu of Dictation Only.
fn windows() -> impl Iterator<Item = Window> {
    WINDOWS.into_iter().filter(|w| !w.1)
}

fn help(label: &str) -> (std::path::PathBuf, DraftrApp) {
    let path = close_policy_tests::test_profile(label);
    let app = close_policy_tests::make_test_app(&path);
    (path, app)
}

fn on(app: &mut DraftrApp, look: Look, window: Window) -> Stage {
    app.help_ui = Default::default();
    app.toast = None;
    let mut stage = Stage::at(app, look, window, Page::Help);
    // Tall enough for the page with everything unfolded.
    stage.size.y = 6000.0;
    stage
}

#[track_caller]
fn has(does: &[UiAction], right: impl Fn(&UiAction) -> bool, at: &str) {
    assert!(does.iter().any(right), "{at} did not do its job. It did: {does:?}");
}

fn words(seen: &Seen) -> String {
    seen.texts.iter().map(|t| t.0.trim()).collect::<Vec<_>>().join(" ")
}

fn esc(stage: &Stage, app: &mut DraftrApp) {
    let press = Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
    let _ = stage.ctx.run(egui::RawInput { events: vec![press], ..Default::default() }, |ctx| app.shortcuts(ctx));
}

/// Presses a button and lets the app do what it asks for.
fn does(stage: &Stage, app: &mut DraftrApp, name: &str) {
    let actions = stage.click(app, name);
    app.handle_actions(&stage.ctx, actions);
    stage.run(app, vec![]);
}

#[test]
fn every_question_and_door_has_a_button_that_does_its_job() {
    let (path, mut app) = help("look-help-questions");
    type Right = fn(&UiAction) -> bool;
    let list: [(&str, Right); 16] = [
        ("Show me around", |a| matches!(a, UiAction::TourStart)),
        ("Check my mic", |a| matches!(a, UiAction::MicQuizOpen)),
        ("Report a problem", |a| matches!(a, UiAction::OpenProblemReportLatest)),
        ("What's new", |a| matches!(a, UiAction::OpenWhatsNew)),
        ("Teach me a word: It typed the wrong word", |a| matches!(a, UiAction::GoDictionaryTab(DictionaryTab::Dictionary))),
        ("Report it: It typed in the wrong place", |a| matches!(a, UiAction::OpenProblemReportLatest)),
        ("See my snippets: Can I say", |a| matches!(a, UiAction::GoDictionaryTab(DictionaryTab::Snippets))),
        ("Restart it: I stopped hearing you at all", |a| matches!(a, UiAction::RestartListening)),
        ("Change my key: My talk key does nothing", |a| matches!(a, UiAction::ShowSetting("talk-key"))),
        ("Set it up: People can hear me", |a| matches!(a, UiAction::MicQuizOpen)),
        ("See paid AI: What leaves my PC?", |a| matches!(a, UiAction::ShowSetting("cloud"))),
        ("See memory: My game or PC feels slow", |a| matches!(a, UiAction::ShowSetting("memory"))),
        ("Copy the location: Where are my files?", |a| matches!(a, UiAction::CopyText(t, _) if t.ends_with("Draftr"))),
        ("Show shortcuts: Which keys can I use?", |a| matches!(a, UiAction::ShowSetting("shortcuts"))),
        ("See the AI: What is Draftr made of?", |a| matches!(a, UiAction::ShowSetting("tidies"))),
        ("Suggest a feature on GitHub", |a| matches!(a, UiAction::OpenFeatureFeedback)),
    ];
    for look in LOOKS {
        for window in windows() {
            let at = format!("{look:?} {window:?}");
            let stage = on(&mut app, look, window);
            let seen = stage.run(&mut app, vec![]);
            assert!(seen.says("How can I help?") && seen.says("My words didn't show up") && !seen.says("People can hear me"), "{at}");
            stage.click(&mut app, "More answers");
            for (name, right) in list {
                has(&stage.click(&mut app, name), right, &format!("{at}: {name}"));
            }
            // Where the words are now: kept after a failed paste, else in History.
            app.runtime.retained.clear();
            has(&stage.click(&mut app, "See my history: My words"), |a| matches!(a, UiAction::GoInsightsTab(InsightsTab::History)), &at);
            app.runtime.retained.push(("Hello".into(), "The paste failed".into()));
            has(&stage.click(&mut app, "See what I kept: My words"), |a| matches!(a, UiAction::ReviewKept), &at);
            app.runtime.retained.clear();
            stage.click(&mut app, "Fewer answers");
            assert!(!stage.run(&mut app, vec![]).says("People can hear me"), "{at}");
        }
    }
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn the_fixes_really_happen() {
    let (path, mut app) = help("look-help-fixes");
    for look in LOOKS {
        let stage = on(&mut app, look, WINDOWS[0]);
        app.runtime.retained = vec![("Hello there".into(), "The paste failed".into())];
        does(&stage, &mut app, "See what I kept: My words");
        assert!(app.page == Page::Dictate && app.dictate_ui.kept.open, "{look:?}");
        app.runtime.retained.clear();

        // Restarting never cuts off something that is running.
        let stage = on(&mut app, look, WINDOWS[0]);
        app.snap.engine = EngineState::Loading;
        app.handle_actions(&stage.ctx, vec![UiAction::RestartListening]);
        assert!(app.toast.as_ref().is_some_and(|t| t.0.contains("already loading")), "{look:?}: {:?}", app.toast);
        app.snap.engine = EngineState::Ready("CPU".into());
        app.handle_actions(&stage.ctx, vec![UiAction::RestartListening]);
        assert!(app.toast.as_ref().is_some_and(|t| t.0.contains("Starting my listening again")), "{look:?}: {:?}", app.toast);

        for (name, page) in [("Teach me a word", Page::Dictionary), ("See my snippets", Page::Dictionary)] {
            let stage = on(&mut app, look, WINDOWS[0]);
            does(&stage, &mut app, name);
            assert_eq!(app.page, page, "{look:?}: {name}");
        }
        // Each one lands on the setting it names.
        for (name, title) in [("Change my key", "Talk key"), ("See paid AI", "Allow paid AI"), ("See memory", "Graphics memory I use"), ("Show shortcuts", "All shortcuts"), ("See the AI", "What tidies")] {
            let stage = on(&mut app, look, WINDOWS[0]);
            stage.click(&mut app, "More answers");
            does(&stage, &mut app, name);
            let seen = stage.run(&mut app, vec![]);
            assert!(app.page == Page::Settings && words(&seen).contains(title), "{look:?}: {name} should show {title}. It shows {}", words(&seen));
        }
    }
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn setup_steps_and_tips_can_be_done_skipped_and_brought_back() {
    let (path, mut app) = help("look-help-steps");
    for look in LOOKS {
        for window in windows() {
            let at = format!("{look:?} {window:?}");
            app.checklist = Default::default();
            app.settings.dismissed_banners.clear();
            let stage = on(&mut app, look, window);
            assert!(stage.run(&mut app, vec![]).says("0 of 5 steps finished"), "{at}");
            stage.click(&mut app, "Show steps");
            for (step, name) in CHECKLIST_MILESTONES.iter().zip(["Check my mic", "Say something", "Pick what tidies your words", "Teach me a word", "Try a call or a prompt"]) {
                has(&stage.click(&mut app, &format!("Do it: {name}")), |a| matches!(a, UiAction::ChecklistOpenItem(id) if id == step.id), &format!("{at}: {name}"));
                does(&stage, &mut app, &format!("Skip: {name}"));
                assert!(app.checklist.skipped.contains(step.id), "{at}: {name}");
                has(&stage.click(&mut app, &format!("Open: {name}")), |a| matches!(a, UiAction::ChecklistOpenItem(id) if id == step.id), &at);
                does(&stage, &mut app, &format!("Undo: {name}"));
                assert!(!app.checklist.skipped.contains(step.id), "{at}: {name}");
            }
            app.handle_actions(&stage.ctx, vec![UiAction::ChecklistComplete("mic_quiz".into())]);
            let seen = stage.run(&mut app, vec![]);
            assert!(seen.says("1 of 5 steps finished") && seen.says("Done"), "{at}");
            does(&stage, &mut app, "Start over");
            assert!(app.checklist.completed.is_empty() && app.help_ui.checklist_open, "{at}");
            app.handle_actions(&stage.ctx, vec![UiAction::ChecklistDismiss]);
            does(&stage, &mut app, "Show the steps in the left menu");
            assert!(!app.checklist.dismissed, "{at}");
            if window.0 != LayoutId::Sidebar {
                assert!(app.tour_registry.rect_of("sidebar.checklist").is_some(), "{at}");
            }
            stage.click(&mut app, "Hide steps");
            assert!(!app.help_ui.checklist_open, "{at}");

            // Tips.
            assert!(stage.run(&mut app, vec![]).named.iter().all(|n| n.0 != "Bring them back"), "{at}");
            app.settings.dismissed_banners = vec!["hub_banner_quiet_mic".into(), "hub_banner_mcp_cli".into()];
            assert!(stage.run(&mut app, vec![]).says("2 tips put away"), "{at}");
            does(&stage, &mut app, "Bring them back");
            assert!(app.settings.dismissed_banners.is_empty(), "{at}");
        }
    }
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn every_feature_can_be_shown_where_it_is() {
    let (path, mut app) = help("look-help-features");
    let names = [
        "Type what you say",
        "Shape a prompt for an AI",
        "Take notes on a call",
        "Keep your notes and tasks",
        "Show how you talk",
        "Rewrite text you have",
        "Sound like you",
        "Learn your words and snippets",
        "Tidy your words on this PC",
        "Work with your AI agent",
    ];
    assert_eq!(FEATURE_JUMP_DIRECTORY.len(), names.len());
    for look in LOOKS {
        for window in [WINDOWS[0], WINDOWS[5]] {
            for (feature, name) in FEATURE_JUMP_DIRECTORY.iter().map(|f| f.anchor_id).zip(names).chain([("dictate.audio_drop", "Write down a recording")]) {
                let at = format!("{look:?} {window:?}: {name}");
                let stage = on(&mut app, look, window);
                stage.click(&mut app, "Show everything I can do");
                does(&stage, &mut app, &format!("Show me: {name}"));
                let card = app.tour_state.active_card().unwrap_or_else(|| panic!("{at}: nothing is pointed at"));
                for _ in 0..24 {
                    stage.run(&mut app, vec![]);
                }
                assert!(app.tour_registry.rect_of(&card.target_id).is_some(), "{at}: {} is not on the page", card.target_id);
                assert_eq!(card.target_id, feature, "{at}");
                app.handle_actions(&stage.ctx, vec![UiAction::TourFinish]);
            }
            for (name, title) in [("Change text in any app", "Command Mode key"), ("Answer questions about your screen", "Ask Screen key")] {
                let stage = on(&mut app, look, window);
                stage.click(&mut app, "Show everything I can do");
                does(&stage, &mut app, &format!("Show me: {name}"));
                assert!(words(&stage.run(&mut app, vec![])).contains(title), "{look:?} {window:?}: {name}");
            }
        }
    }
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn a_comment_can_be_written_sent_and_never_gets_lost() {
    let (path, mut app) = help("look-help-comment");
    for look in LOOKS {
        for window in windows() {
            let at = format!("{look:?} {window:?}");
            let stage = on(&mut app, look, window);
            does(&stage, &mut app, "Send a comment");
            assert!(stage.ctx.memory(|m| m.has_focus(egui::Id::new(ui::HELP_FEEDBACK_INPUT_ID))), "{at}: you can type at once");
            stage.run(&mut app, vec![Event::Text("I like it".into())]);
            stage.click(&mut app, "Email or handle, if you want a reply");
            stage.run(&mut app, vec![Event::Text("sam".into())]);
            assert_eq!((app.help_ui.feedback_draft.as_str(), app.help_ui.feedback_contact.as_str()), ("I like it", "sam"), "{at}");
            has(&stage.click(&mut app, "Send comment"), |a| matches!(a, UiAction::SubmitHelpFeedback), &at);

            // Closing keeps it.
            stage.click(&mut app, "Close");
            assert!(!stage.run(&mut app, vec![]).says("Your comment") && app.help_ui.feedback_draft == "I like it", "{at}");
            does(&stage, &mut app, "Finish my comment");
            assert!(stage.run(&mut app, vec![]).says("I like it"), "{at}");

            // While it goes out, and when it can't.
            app.help_ui.feedback_sending = true;
            app.help_ui.page = Default::default();
            assert!(stage.run(&mut app, vec![]).says("Sending"), "{at}");
            has(&stage.click(&mut app, "Cancel"), |a| matches!(a, UiAction::CancelHelpFeedback), &at);
            esc(&stage, &mut app);
            assert!(!app.help_ui.feedback_sending, "{at}: Esc stops it");
            does(&stage, &mut app, "Finish my comment");
            app.help_ui.feedback_status = Some(Err("No internet".into()));
            let seen = words(&stage.run(&mut app, vec![]));
            assert!(seen.contains("Your comment is still here.") && seen.contains("No internet"), "{at}");

            // Too long can't be sent, and says why.
            app.help_ui.feedback_draft = "a".repeat(crate::diagnostics::MAX_FEEDBACK_COMMENT_CHARS + 1);
            app.help_ui.feedback_contact = "b".repeat(crate::diagnostics::MAX_FEEDBACK_CONTACT_CHARS + 1);
            let seen = words(&stage.run(&mut app, vec![]));
            assert!(seen.contains("Your comment is too long.") && seen.contains("The email or handle is too long."), "{at}: {seen}");
            assert!(stage.click(&mut app, "Send comment").is_empty(), "{at}");
            has(&stage.click(&mut app, "Clear"), |a| matches!(a, UiAction::ClearHelpFeedback), &at);

            // Sent.
            (app.help_ui.feedback_draft, app.help_ui.feedback_contact) = Default::default();
            app.help_ui.feedback_status = Some(Ok("Thanks".into()));
            assert!(stage.run(&mut app, vec![]).says("Sent. Thank you"), "{at}");
            does(&stage, &mut app, "Send another");
            assert!(app.help_ui.feedback_status.is_none() && stage.run(&mut app, vec![]).says("Your comment"), "{at}");
            app.help_ui.feedback_status = Some(Ok("Thanks".into()));
            stage.run(&mut app, vec![]);
            stage.click(&mut app, "Close");
            assert!(app.help_ui.feedback_status.is_none() && stage.run(&mut app, vec![]).says("Send a comment"), "{at}");
        }
    }
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn search_finds_answers_features_settings_and_shortcuts() {
    let (path, mut app) = help("look-help-search");
    for look in LOOKS {
        for window in windows() {
            let at = format!("{look:?} {window:?}");
            let stage = on(&mut app, look, window);
            for (typed, found) in [
                ("missing paste", "My words didn't show up"),
                ("How do I change my key?", "My talk key does nothing"),
                ("spelling", "It typed the wrong word"),
                // The names Original uses find things too.
                ("dictionary", "Learn your words and snippets"),
                ("prompt lab", "Shape a prompt for an AI"),
                ("speaker clustering", "Take notes on a call"),
                ("mcp", "Work with your AI agent"),
                ("bug", "Report a problem"),
                ("feedback", "Send a comment"),
                ("ctrl+k", "Find anything"),
                ("text size", "Text size"),
                ("vram", "My game or PC feels slow"),
                ("tour", "Show me around"),
                ("xbox", "My talk key does nothing"),
                ("open source", "What is Draftr made of?"),
                ("diagnostics", "Copy a problem summary"),
            ] {
                app.help_ui.search = typed.into();
                let seen = words(&stage.run(&mut app, vec![]));
                assert!(seen.contains(found), "{at}: {typed} should find {found}. It shows {seen}");
                assert!(!seen.contains("Common questions"), "{at}");
            }
            has(&stage.click(&mut app, "Open: Copy a problem summary"), |a| matches!(a, UiAction::ShowSetting("summary")), &at);
            app.help_ui.search = "ctrl".into();
            assert!(stage.run(&mut app, vec![]).says("Shortcuts"), "{at}");
            app.help_ui.search = "ai".into();
            let more = stage.run(&mut app, vec![]).named.iter().map(|n| n.0.clone()).find(|n| n.starts_with("Show all ")).unwrap_or_else(|| panic!("{at}: many settings are about AI"));
            let before = stage.run(&mut app, vec![]).texts.len();
            stage.click(&mut app, &more);
            assert!(stage.run(&mut app, vec![]).texts.len() > before, "{at}");

            // Nothing found: you can ask. Clear and Esc go back.
            app.help_ui.search = "zebra".into();
            assert!(stage.run(&mut app, vec![]).says("Nothing matches that."), "{at}");
            does(&stage, &mut app, "Ask the person who makes me");
            assert!(app.help_ui.search.is_empty() && stage.run(&mut app, vec![]).says("Your comment"), "{at}");
            app.help_ui.search = "zebra".into();
            stage.click(&mut app, "Clear the search");
            assert!(app.help_ui.search.is_empty(), "{at}");
            app.help_ui.search = "zebra".into();
            stage.run(&mut app, vec![]);
            esc(&stage, &mut app);
            assert!(app.help_ui.search.is_empty(), "{at}: Esc");
        }
    }
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn help_never_runs_into_itself_or_off_the_window() {
    let (path, mut app) = help("look-help-tidy");
    let mut wrong = Vec::new();
    for look in LOOKS {
        for window in windows() {
            let stage = on(&mut app, look, window);
            for part in ["front", "unfolded", "too long", "search", "nothing"] {
                match part {
                    "unfolded" => {
                        stage.click(&mut app, "More answers");
                        stage.click(&mut app, "Show steps");
                        stage.click(&mut app, "Show everything I can do");
                        does(&stage, &mut app, "Send a comment");
                    }
                    "too long" => {
                        app.help_ui.feedback_draft = "long words ".repeat(190);
                        app.help_ui.feedback_contact = "sam@example.com".into();
                        app.help_ui.feedback_status = Some(Err("The server did not answer in time. Check your internet, then try again.".into()));
                    }
                    "search" => app.help_ui.search = "ai".into(),
                    "nothing" => app.help_ui.search = "zebra".into(),
                    _ => {}
                }
                app.toast = None;
                stage.run(&mut app, vec![]);
                wrong.extend(stage.run(&mut app, vec![]).untidy(&format!("{look:?} {window:?} {part}")));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn the_tour_uses_the_names_that_are_on_the_new_pages() {
    let (path, mut app) = help("look-help-tour");
    for look in LOOKS {
        for window in [WINDOWS[0], WINDOWS[5]] {
            let stage = on(&mut app, look, window);
            does(&stage, &mut app, "Show me around");
            for (i, step) in BUILT_IN_TOUR_STEPS.iter().enumerate() {
                let at = format!("{look:?} {window:?} stop {}", i + 1);
                for _ in 0..24 {
                    stage.run(&mut app, vec![]);
                }
                let card = app.tour_state.active_card().unwrap_or_else(|| panic!("{at}: the tour stopped"));
                assert_eq!(card.target_id, step.target_id, "{at}");
                assert!(card.title != step.title && card.body != step.body, "{at} has its own words");
                assert!(app.tour_registry.rect_of(step.target_id).is_some(), "{at}: {} is not on the page", step.target_id);
                app.handle_actions(&stage.ctx, vec![UiAction::TourNext]);
            }
            assert!(!app.tour_state.active);
        }
    }
    // Original and Classic keep theirs.
    for (look, pages) in [(Look::Original, LookPages::New), (Look::Line, LookPages::Classic)] {
        app.settings.look_pages = pages;
        let stage = Stage::at(&mut app, look, WINDOWS[0], Page::Help);
        app.handle_actions(&stage.ctx, vec![UiAction::TourStart]);
        stage.run(&mut app, vec![]);
        assert_eq!(app.tour_state.active_card().unwrap().body, BUILT_IN_TOUR_STEPS[0].body);
        app.handle_actions(&stage.ctx, vec![UiAction::TourSkip]);
    }
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn the_new_help_can_do_all_that_the_old_one_can() {
    let old = include_str!("../ui/help.rs");
    let old = &old[..old.find("#[cfg(test)]").unwrap()];
    let new = look_meet_tests::actions_in(include_str!("../ui/help/page.rs"));
    // Its two buttons into Settings open the setting itself now. The report window has GitHub in it,
    // and Settings has the problem summary, which a search in Help finds.
    let report = look_meet_tests::actions_in(include_str!("../ui/report_modal.rs"));
    let settings = look_meet_tests::actions_in(include_str!("../ui/settings/page/plain.rs"));
    assert!(new.contains("ShowSetting") && report.contains("OpenBugReport") && settings.contains("CopyDiagnosticsReport"));
    let elsewhere = ["OpenSettingsSection", "OpenBugReport", "CopyDiagnosticsReport"];
    let missing: Vec<_> = look_meet_tests::actions_in(old).into_iter().filter(|a| !new.contains(a) && !elsewhere.contains(a)).collect();
    assert!(missing.is_empty(), "the new Help can't do {missing:?}");
}
