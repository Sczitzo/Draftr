//! Teach as drawn for the two redesigns: words, snippets, style and insights can do all that
//! Original's can, and nothing overlaps in any window.
use super::look_home_tests::{Seen, Stage, LOOKS, WINDOWS};
use super::*;
use crate::app_tone::TonePreset;
use crate::dictionary::DictSource;
use crate::look_style::{Look, LookPages};
use crate::snippets::SnippetFormat;
use crate::storage::HistoryEntry;
use crate::style_profile::{StyleCategory, StyleLevel};
use crate::theme::LayoutId;
use crate::ui::{presets, DictionarySort, DictionaryTab, FeatureWindow, InsightsTab, ToneRuleSource};
use eframe::egui::{Event, Key};

fn day(back: i64) -> String {
    let t = storage::local_today_ymd();
    let d = crate::insights::civil_from_days(crate::insights::days_from_civil(t.0, t.1, t.2) - back);
    format!("{:04}-{:02}-{:02}", d.0, d.1, d.2)
}

fn heard(back: i64, text: &str, app: &str) -> HistoryEntry {
    HistoryEntry { when: format!("{} 10:15", day(back)), raw: text.into(), cleaned: text.into(), seconds: 6.0, app_name: app.into(), outcome: "paste confirmed".into(), ..Default::default() }
}

/// Saved words of each kind, one fix and one name to ask about, three snippets, and a sentence said often.
fn teach(label: &str) -> (std::path::PathBuf, DraftrApp) {
    let path = close_policy_tests::test_profile(label);
    let mut app = close_policy_tests::make_test_app(&path);
    app.dictionary = Default::default();
    app.dictionary.add_entry("para keet", "Parakeet", false, DictSource::AutoLearned).unwrap();
    app.dictionary.add_entry("", "Kubernetes", true, DictSource::Manual).unwrap();
    app.dictionary.entries[0].hits = 6;
    app.dictionary.record_suggestion("wisper flow", "Wispr Flow", "Outlook", 1_796_000_000);
    app.settings.snippets.clear();
    for (say, text, group, format) in [
        ("my signoff", "Best regards,\nSam", "Email", SnippetFormat::Plain),
        ("status update", "**Done:** the draft\n- Next step", "", SnippetFormat::RichHtml),
        ("home address", "12 Example Street", "Personal", SnippetFormat::Plain),
    ] {
        crate::snippets::add_snippet(&mut app.settings.snippets, say, text, group, format).unwrap();
    }
    app.settings.snippets[2].enabled = false;
    app.settings.snippets[0].use_count = 3;
    app.history = vec![
        heard(2, "Please ask Zanzibar about the invoice.", "Outlook"),
        heard(1, "I told Zanzibar the plan for Friday.", "Outlook"),
        heard(0, "Then Zanzibar wrote back.", "Slack"),
    ];
    app.history.extend((0..3).map(|n| heard(n, "Thanks for the quick reply, I will take a look today.", "Outlook")));
    app.insights_dirty = true;
    (path, app)
}

fn windows() -> impl Iterator<Item = (LayoutId, bool, f32, f32)> {
    WINDOWS.into_iter()
}

#[track_caller]
fn has(does: &[UiAction], right: impl Fn(&UiAction) -> bool, at: &str) {
    assert!(does.iter().any(right), "{at} did not do its job. It did: {:?}", does.iter().map(|a| format!("{a:?}").chars().take(60).collect::<String>()).collect::<Vec<_>>());
}

fn press(key: Key) -> Event {
    Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }
}

/// Every line of text on the page, one after the other.
fn words(seen: &Seen) -> String {
    seen.texts.iter().map(|t| t.0.trim()).collect::<Vec<_>>().join(" ")
}

fn typed(stage: &Stage, app: &mut DraftrApp, name: &str, words: &str) -> Vec<UiAction> {
    stage.click(app, name);
    stage.run(app, vec![Event::Text(words.into())]).actions
}

fn shortcut(stage: &Stage, app: &mut DraftrApp, key: Key) {
    let _ = stage.ctx.run(egui::RawInput { events: vec![press(key)], ..Default::default() }, |ctx| app.shortcuts(ctx));
}

fn on(app: &mut DraftrApp, tab: DictionaryTab) {
    app.dictionary_ui = Default::default();
    app.dictionary_ui.tab = tab;
}

#[test]
fn words_can_be_added_found_starred_changed_and_removed() {
    let (path, mut app) = teach("look-teach-words");
    let bird = app.dictionary.entries[0].id;
    for look in LOOKS {
        for window in windows() {
            let at = format!("{look:?} {window:?}");
            on(&mut app, DictionaryTab::Dictionary);
            let stage = Stage::at(&mut app, look, window, Page::Dictionary);
            let seen = words(&stage.run(&mut app, vec![]));
            for part in ["Words I should know", "Saved words, 2", "When I hear para keet", "Used 6 times", "Learned from your fix", "A word to listen for", "Capital letters must match", "Learn from my corrections"] {
                assert!(seen.contains(part), "{at}: {part} is not in {seen}");
            }
            has(&stage.click(&mut app, "Dictionary options"), |a| matches!(a, UiAction::OpenFeatureOptions { window: FeatureWindow::Dictionary, .. }), &at);
            has(&stage.click(&mut app, "Star Parakeet"), |a| matches!(a, UiAction::DictToggleStar(id) if *id == bird), &at);
            has(&stage.click(&mut app, "Learn from my corrections"), |a| matches!(a, UiAction::SetAutoLearnEdits(_)), &at);
            assert!(app.tour_registry.rect_of("dictionary.add").is_some(), "{at}");

            // Finding.
            typed(&stage, &mut app, "Find a word", "kube");
            let seen = stage.run(&mut app, vec![]);
            assert!(seen.says("Kubernetes") && !seen.says("Parakeet"), "{at}");
            app.dictionary_ui.dict_search = "nothing like this".into();
            stage.click(&mut app, "Clear filters");
            assert!(app.dictionary_ui.dict_search.is_empty(), "{at}");
            stage.click(&mut app, "Only starred");
            assert!(app.dictionary_ui.only_starred && stage.run(&mut app, vec![]).says("No words match."), "{at}");
            stage.click(&mut app, "Clear filters");
            stage.click(&mut app, "Sort: Starred first");
            stage.click(&mut app, "Newest");
            assert!(app.dictionary_ui.sort == DictionarySort::Newest, "{at}");

            // Adding. Enter saves too.
            stage.click(&mut app, "Add a word");
            typed(&stage, &mut app, "Correct spelling", "Draftr");
            typed(&stage, &mut app, "What I hear instead", "drafter");
            stage.click(&mut app, "Only when the capital letters match too");
            let right = |a: &UiAction| matches!(a, UiAction::DictAddEntry { wrong, right, case_sensitive: true } if wrong == "drafter" && right == "Draftr");
            has(&stage.click(&mut app, "Save word"), right, &at);
            stage.click(&mut app, "Correct spelling");
            has(&stage.run(&mut app, vec![press(Key::Enter)]).actions, right, &at);
            app.dictionary_ui.error = Some("That word is there already.".into());
            assert!(words(&stage.run(&mut app, vec![])).contains("That word is there already."), "{at}");
            stage.click(&mut app, "Cancel");
            assert!(!app.dictionary_ui.dict_composer_open && app.dictionary_ui.right_input.is_empty() && app.dictionary_ui.error.is_none(), "{at}");

            // Changing.
            stage.click(&mut app, "Edit Parakeet");
            has(&stage.click(&mut app, "Save word"), |a| matches!(a, UiAction::DictUpdateEntry { id, wrong, right, case_sensitive: false } if *id == bird && wrong == "para keet" && right == "Parakeet"), &at);
            has(&stage.click(&mut app, "Delete word"), |a| matches!(a, UiAction::DictRemoveEntry(id) if *id == bird), &at);
            assert!(app.dictionary_ui.editing_entry_id.is_none(), "{at}");
            stage.click(&mut app, "Edit Parakeet");
            shortcut(&stage, &mut app, Key::Escape);
            assert!(app.dictionary_ui.editing_entry_id.is_none(), "{at}: Esc");

            // Undoing.
            app.dictionary_ui.last_removed = Some(crate::ui::DictionaryUndoRecord::RemovedEntry(app.dictionary.entries[0].clone()));
            assert!(words(&stage.run(&mut app, vec![])).contains("Removed rule “para keet” → “Parakeet”"), "{at}");
            has(&stage.click(&mut app, "Undo"), |a| matches!(a, UiAction::DictionaryUndoDelete), &at);
            has(&stage.click(&mut app, "Dismiss"), |a| matches!(a, UiAction::DictionaryDismissUndo), &at);
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn new_words_are_asked_one_at_a_time_on_words() {
    let (path, mut app) = teach("look-teach-ask");
    for look in LOOKS {
        for window in windows() {
            let at = format!("{look:?} {window:?}");
            on(&mut app, DictionaryTab::Dictionary);
            let stage = Stage::at(&mut app, look, window, Page::Dictionary);
            let seen = words(&stage.run(&mut app, vec![]));
            for part in ["wisper flow should be Wispr Flow", "You fixed this 1 time in Outlook. Should I remember it for all apps?", "1 more. Or press Y or N."] {
                assert!(seen.contains(part), "{at}: {part} is not in {seen}");
            }
            assert!(!seen.contains("Zanzibar"), "{at}: only one word at a time");
            has(&stage.click(&mut app, "Remember it"), |a| matches!(a, UiAction::VocabTriageAccept(c) if c.term == "Wispr Flow"), &at);
            has(&stage.click(&mut app, "Ignore"), |a| matches!(a, UiAction::VocabTriageDismiss(c) if c.term == "Wispr Flow"), &at);
            if window.1 {
                assert!(!stage.run(&mut app, vec![]).named.iter().any(|(n, _)| n == "See uses"), "{at}");
            } else {
                has(&stage.click(&mut app, "See uses"), |a| matches!(a, UiAction::InsightsDrillHistory { query: Some(q), .. } if q == "Wispr Flow"), &at);
            }

            // The keys answer the word on the page, and typing a Y never does.
            typed(&stage, &mut app, "Find a word", "y");
            shortcut(&stage, &mut app, Key::Y);
            assert_eq!((app.dictionary.entries.len(), app.dictionary.suggestions.len()), (2, 1), "{at}: that Y was typed");
            on(&mut app, DictionaryTab::Dictionary);
            let stage = Stage::at(&mut app, look, window, Page::Dictionary);
            shortcut(&stage, &mut app, Key::Y);
            assert!(app.dictionary.entries.iter().any(|e| e.right == "Wispr Flow") && app.dictionary.suggestions.is_empty(), "{at}");
            assert!(words(&stage.run(&mut app, vec![])).contains("Zanzibar"), "{at}: the next one");
            assert!(words(&stage.run(&mut app, vec![])).contains("I heard this 3 times in"), "{at}");
            has(&stage.click(&mut app, "Undo last answer"), |a| matches!(a, UiAction::VocabTriageUndo), &at);
            shortcut(&stage, &mut app, Key::N);
            assert!(app.settings.vocab_dismissed.iter().any(|w| w.eq_ignore_ascii_case("Zanzibar")), "{at}");
            assert!(words(&stage.run(&mut app, vec![])).contains("No new words to check."), "{at}");
            has(&stage.click(&mut app, "Bring back 1 ignored"), |a| matches!(a, UiAction::ClearDismissedVocab), &at);
            shortcut(&stage, &mut app, Key::Z);
            assert!(!app.settings.vocab_dismissed.iter().any(|w| w.eq_ignore_ascii_case("Zanzibar")), "{at}: Z takes it back");

            // As it was, for the next window.
            app.dictionary.entries.retain(|e| e.right != "Wispr Flow");
            app.dictionary.record_suggestion("wisper flow", "Wispr Flow", "Outlook", 1_796_000_000);
            app.insights_ui.vocab_undo = None;
            app.toast = None;
            app.insights_dirty = true;
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn a_filter_on_insights_never_hides_a_new_word() {
    let (path, mut app) = teach("look-teach-filter");
    let stage = Stage::at(&mut app, Look::Line, WINDOWS[0], Page::Insights);
    app.handle_actions(&stage.ctx, vec![UiAction::InsightsSetCategoryFilter(Some(crate::insights::AppCategory::CodeAndTerminal))]);
    stage.run(&mut app, vec![]);
    app.handle_actions(&stage.ctx, vec![UiAction::GoDictionaryTab(DictionaryTab::Dictionary)]);
    assert!(words(&stage.run(&mut app, vec![])).contains("1 more. Or press Y or N."));
    // And Insights still has it when you go back.
    app.handle_actions(&stage.ctx, vec![UiAction::GoInsightsTab(InsightsTab::Overview)]);
    stage.run(&mut app, vec![]);
    assert!(app.insights_report.active_filter.is_some());
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn snippets_can_be_found_switched_written_and_removed() {
    let (path, mut app) = teach("look-teach-snippets");
    for look in LOOKS {
        for window in windows() {
            let at = format!("{look:?} {window:?}");
            on(&mut app, DictionaryTab::Snippets);
            let stage = Stage::at(&mut app, look, window, Page::Dictionary);
            let seen = words(&stage.run(&mut app, vec![]));
            for part in ["Say a little, type a lot", "Say “my signoff”", "Email · Used 3 times", "Rich text", "12 Example Street", "You said this 3 times.", "nothing was sent"] {
                assert!(seen.contains(part), "{at}: {part} is not in {seen}");
            }
            has(&stage.click(&mut app, "Use my signoff"), |a| matches!(a, UiAction::SetSnippetEnabled { index: 0, enabled: false }), &at);
            has(&stage.click(&mut app, "Use home address"), |a| matches!(a, UiAction::SetSnippetEnabled { index: 2, enabled: true }), &at);
            has(&stage.click(&mut app, "Quick launcher"), |a| matches!(a, UiAction::OpenSnippetLauncher), &at);
            typed(&stage, &mut app, "Find a snippet", "address");
            let found = stage.run(&mut app, vec![]);
            assert!(found.says("home address") && !found.says("my signoff"), "{at}");
            app.dictionary_ui.snippet_search = "nothing like this".into();
            stage.click(&mut app, "Clear filters");
            assert!(app.dictionary_ui.snippet_search.is_empty(), "{at}");

            // A sentence you say often.
            has(&stage.click(&mut app, "Save snippet"), |a| matches!(a, UiAction::AcceptLocalPhraseSuggestion { expansion, .. } if expansion.starts_with("Thanks for the quick reply")), &at);
            has(&stage.click(&mut app, "Ignore"), |a| matches!(a, UiAction::DismissLocalPhraseSuggestion { .. }), &at);
            stage.click(&mut app, "Change it first");
            assert!(app.dictionary_ui.snippet_expansion.starts_with("Thanks for the quick reply") && app.dictionary_ui.snippet_category == "Replies", "{at}");
            stage.click(&mut app, "Cancel");
            assert!(!app.dictionary_ui.snippet_composer_open && app.dictionary_ui.snippet_expansion.is_empty(), "{at}");

            // Writing a new one.
            stage.click(&mut app, "New snippet");
            let empty = stage.run(&mut app, vec![]);
            assert!(empty.says("New snippet") && empty.says("Your text shows here."), "{at}");
            stage.click(&mut app, "Email sign-off");
            assert!(app.dictionary_ui.snippet_trigger == "my signoff" && !app.dictionary_ui.snippet_expansion.is_empty(), "{at}");
            app.dictionary_ui.clear_snippet_form();
            typed(&stage, &mut app, "Phrase you say", "meeting intro");
            typed(&stage, &mut app, "Text I type", "Hello, today is");
            stage.click(&mut app, "Add a blank: Weekday");
            stage.run(&mut app, vec![Event::Text(".".into())]);
            assert_eq!(app.dictionary_ui.snippet_expansion, "Hello, today is{{weekday}}.", "{at}");
            stage.click(&mut app, "Rich text");
            typed(&stage, &mut app, "Group", "Work");
            assert!(words(&stage.run(&mut app, vec![])).contains("start a line with - for a list"), "{at}");
            has(&stage.click(&mut app, "Save snippet"), |a| matches!(a, UiAction::AddRichSnippet { trigger, expansion, category, format: SnippetFormat::RichHtml } if trigger == "meeting intro" && expansion.contains("weekday") && category == "Work"), &at);
            app.dictionary_ui.snippet_error = Some("That phrase is taken.".into());
            assert!(stage.run(&mut app, vec![]).says("That phrase is taken."), "{at}");
            shortcut(&stage, &mut app, Key::Escape);
            assert!(!app.dictionary_ui.snippet_composer_open, "{at}: Esc");

            // Changing one keeps it off when it was off.
            stage.click(&mut app, "Edit home address");
            assert!(stage.run(&mut app, vec![]).says("Edit snippet"), "{at}");
            has(&stage.click(&mut app, "Save snippet"), |a| matches!(a, UiAction::UpdateRichSnippet { index: 2, trigger, enabled: false, .. } if trigger == "home address"), &at);
            has(&stage.click(&mut app, "Delete snippet"), |a| matches!(a, UiAction::DeleteSnippet(2)), &at);
            stage.click(&mut app, "All snippets");
            assert!(stage.run(&mut app, vec![]).says("Say “home address”"), "{at}");
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn a_blank_goes_where_you_were_typing() {
    let (path, mut app) = teach("look-teach-blank");
    on(&mut app, DictionaryTab::Snippets);
    let stage = Stage::at(&mut app, Look::CommandDeck, WINDOWS[0], Page::Dictionary);
    stage.click(&mut app, "New snippet");
    typed(&stage, &mut app, "Text I type", "Sent on é from here");
    stage.run(&mut app, vec![press(Key::ArrowLeft); " from here".len()]);
    stage.click(&mut app, "Add a blank: Long date");
    stage.run(&mut app, vec![Event::Text("!".into())]);
    assert_eq!(app.dictionary_ui.snippet_expansion, "Sent on é{{date_long}}! from here");
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn presets_open_from_both_and_can_be_undone() {
    let (path, mut app) = teach("look-teach-presets");
    for look in LOOKS {
        for tab in [DictionaryTab::Dictionary, DictionaryTab::Snippets] {
            on(&mut app, tab);
            let stage = Stage::at(&mut app, look, WINDOWS[0], Page::Dictionary);
            stage.click(&mut app, "Presets");
            assert!(app.dictionary_ui.presets.is_open(), "{look:?} {tab:?}");
        }
        on(&mut app, DictionaryTab::Dictionary);
        let stage = Stage::at(&mut app, look, WINDOWS[0], Page::Dictionary);
        app.handle_actions(&stage.ctx, vec![UiAction::Preset(presets::Change::Words { pack: "_word".into(), terms: vec!["PostgreSQL".into()] })]);
        let seen = words(&stage.run(&mut app, vec![]));
        assert!(seen.contains("From Presets") && seen.contains("Added 1"), "{seen}");
        let undo = stage.click(&mut app, "Undo");
        has(&undo, |a| matches!(a, UiAction::Preset(presets::Change::UndoWords)), "Undo");
        app.handle_actions(&stage.ctx, undo);
        assert_eq!(app.dictionary.entries.len(), 2);
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

/// Every way the pages can look, for checks that should hold in all of them.
fn each_state(app: &mut DraftrApp, mut check: impl FnMut(&mut DraftrApp, &str)) {
    use DictionaryTab::{Dictionary, Snippets};
    type Set = fn(&mut DraftrApp);
    let states: [(&str, DictionaryTab, Set); 6] = [
        ("words", Dictionary, |_| {}),
        ("a new word", Dictionary, |a| a.dictionary_ui.dict_composer_open = true),
        ("an undo", Dictionary, |a| a.dictionary_ui.last_removed = Some(crate::ui::DictionaryUndoRecord::RemovedEntry(a.dictionary.entries[0].clone()))),
        ("snippets", Snippets, |_| {}),
        ("a new snippet", Snippets, |a| a.dictionary_ui.snippet_composer_open = true),
        ("an old snippet", Snippets, |a| {
            (a.dictionary_ui.snippet_composer_open, a.dictionary_ui.editing_snippet_idx) = (true, Some(1));
            a.dictionary_ui.snippet_expansion = a.settings.snippets[1].expansion.clone();
            a.dictionary_ui.snippet_format = SnippetFormat::RichHtml;
        }),
    ];
    for (name, tab, set) in states {
        on(app, tab);
        set(app);
        check(app, name);
    }
}

#[test]
fn nothing_overlaps_on_words_and_snippets() {
    let (path, mut app) = teach("look-teach-tidy");
    let mut wrong = Vec::new();
    for look in LOOKS {
        for window in windows() {
            each_state(&mut app, |app, state| {
                let ui = app.dictionary_ui.clone();
                let stage = Stage::at(app, look, window, Page::Dictionary);
                app.dictionary_ui = ui;
                wrong.extend(stage.run(app, vec![]).untidy(&format!("{look:?} {window:?} {state}")));
            });
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

/// Two weeks of talking in two apps, with fixes, snippets and one call.
fn talked(label: &str) -> (std::path::PathBuf, DraftrApp) {
    let (path, mut app) = teach(label);
    for n in 0..14 {
        let mut e = heard(n, "Let's move the launch to Friday, sounds good to me. The launch plan is ready.", if n % 3 == 0 { "Slack" } else { "Outlook" });
        e.fixes.dictionary = u32::from(n % 2 == 0);
        app.history.push(e);
    }
    let call = crate::meeting::MeetingNote { id: 7, ts: format!("{} 09:00:00", day(1)), title: "Weekly".into(), duration_secs: 3900, ..Default::default() };
    app.meeting_ui.notes = vec![call];
    app.insights_ui = Default::default();
    app.insights_ui.range_days = 7;
    (app.insights_dirty, app.voice_profile_dirty) = (true, true);
    (path, app)
}

fn insights(app: &mut DraftrApp, look: Look, window: (LayoutId, bool, f32, f32), tab: InsightsTab) -> Stage {
    app.insights_ui.tab = tab;
    (app.insights_dirty, app.voice_profile_dirty) = (true, true);
    let mut stage = Stage::at(app, look, window, Page::Insights);
    // One column of everything is long.
    stage.size.y = 5000.0;
    stage.run(app, vec![]);
    stage
}

/// Dictation Only has no Insights.
fn full() -> impl Iterator<Item = (LayoutId, bool, f32, f32)> {
    windows().filter(|w| !w.1)
}

#[test]
fn insights_shows_every_number_and_opens_what_is_behind_it() {
    let (path, mut app) = talked("look-teach-insights");
    let today = day(0);
    for look in LOOKS {
        for window in full() {
            let at = format!("{look:?} {window:?}");
            app.insights_ui.show_all_kpis = false;
            let stage = insights(&mut app, look, window, InsightsTab::Overview);
            let seen = words(&stage.run(&mut app, vec![]));
            for part in ["How you talk", "Total words", "Time saved", "Talking speed", "Clean rate", "Last 16 weeks", "Where you talk", "Your calls", "1 call, 1 h 5 min in total", "days in a row now", "In 2 apps"] {
                assert!(seen.contains(part), "{at}: {part} is not in {seen}");
            }
            assert!(!seen.contains("Space used by AI") && !seen.contains("Milestones"), "{at}: the rest waits behind a button");
            assert!(seen.contains("than the 7 days before"), "{at}: {seen}");
            for spot in ["insights.overview", "insights.vocabulary"] {
                assert!(app.tour_registry.rect_of(spot).is_some(), "{at}: {spot}");
            }

            has(&stage.click(&mut app, "Insights options"), |a| matches!(a, UiAction::OpenFeatureOptions { window: FeatureWindow::Insights, .. }), &at);
            has(&stage.click(&mut app, "Voice Profile"), |a| matches!(a, UiAction::GoInsightsTab(InsightsTab::VoiceProfile)), &at);
            has(&stage.click(&mut app, "The last 30 days"), |a| matches!(a, UiAction::InsightsSetWindowDays(30)), &at);
            has(&stage.click(&mut app, "All time"), |a| matches!(a, UiAction::InsightsSetWindowDays(0)), &at);
            stage.click(&mut app, "Kind of writing: All kinds");
            has(&stage.click(&mut app, "Documents"), |a| matches!(a, UiAction::InsightsSetCategoryFilter(Some(crate::insights::AppCategory::Documents))), &at);
            has(&stage.click(&mut app, "Email: "), |a| matches!(a, UiAction::InsightsSetCategoryFilter(Some(crate::insights::AppCategory::Email))), &at);
            has(&stage.click(&mut app, "See what I fixed"), |a| matches!(a, UiAction::InsightsDrillHistory { day: None, fixes_only: true, .. }), &at);
            has(&stage.click(&mut app, "Open Meet"), |a| matches!(a, UiAction::GoPage(Page::Meetings)), &at);
            has(&stage.click(&mut app, &format!("{today} (Today)")), |a| matches!(a, UiAction::InsightsDrillHistory { day: Some(d), fixes_only: false, .. } if *d == today), &at);
            app.insights_ui.selected_day = None;

            // The number on the button is the number of questions on Words.
            let waiting = crate::ui::personalize::to_check(&app.insights_report, &app.dictionary).len();
            assert!(waiting > 1, "{at}");
            has(&stage.click(&mut app, &format!("{waiting} words to check")), |a| matches!(a, UiAction::GoDictionaryTab(DictionaryTab::Dictionary)), &at);

            // The last bar of a chart is today.
            for (name, fixes) in [("Total words chart", false), ("Clean rate chart", true)] {
                let seen = stage.run(&mut app, vec![]);
                let r = seen.named.iter().find(|(n, _)| n.starts_with(name)).unwrap_or_else(|| panic!("{at}: no {name}")).1;
                has(&stage.press(&mut app, r.right_center() - vec2(6.0, 0.0)), |a| matches!(a, UiAction::InsightsDrillHistory { day: Some(d), fixes_only, .. } if *d == today && *fixes_only == fixes), &at);
            }

            stage.click(&mut app, "Show all charts");
            let seen = words(&stage.run(&mut app, vec![]));
            for part in ["Snippets used", "2 snippets are on", "Wait after you stop", "Active days", "Space used by AI", "Milestones", "Busiest hours", "Show 4 charts"] {
                assert!(seen.contains(part), "{at}: {part} is not in {seen}");
            }
            has(&stage.click(&mut app, "Open Snippets"), |a| matches!(a, UiAction::GoDictionaryTab(DictionaryTab::Snippets)), &at);
            has(&stage.click(&mut app, "Open Speech and AI"), |a| matches!(a, UiAction::GoSettingsSection(SettingsSection::VoiceAi)), &at);
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn numbers_for_one_kind_or_all_time_never_say_too_much() {
    let (path, mut app) = talked("look-teach-scope");
    app.insights_ui.range_days = 0;
    let stage = insights(&mut app, Look::Line, WINDOWS[0], InsightsTab::Overview);
    let seen = words(&stage.run(&mut app, vec![]));
    assert!(!seen.contains("days before"), "nothing comes before all time: {seen}");
    app.insights_ui.category_filter = Some(crate::insights::AppCategory::Email);
    let stage = insights(&mut app, Look::Line, WINDOWS[0], InsightsTab::Overview);
    let seen = words(&stage.run(&mut app, vec![]));
    assert!(seen.contains("New words to check") && !seen.contains(" 1 word to check") && !seen.contains("2 words to check"), "that count is for one kind only: {seen}");
    // Picking the same kind again shows all of them.
    has(&stage.click(&mut app, "Email: "), |a| matches!(a, UiAction::InsightsSetCategoryFilter(None)), "email");

    app.history.clear();
    app.meeting_ui.notes = Default::default();
    app.insights_ui.category_filter = None;
    for (tab, says) in [(InsightsTab::Overview, "Nothing to show yet"), (InsightsTab::VoiceProfile, "Nothing yet")] {
        let stage = insights(&mut app, Look::Line, WINDOWS[0], tab);
        assert!(words(&stage.run(&mut app, vec![])).contains(says), "{tab:?}");
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn the_picture_is_shown_before_it_is_saved() {
    let (path, mut app) = talked("look-teach-share");
    for look in LOOKS {
        for window in full() {
            let at = format!("{look:?} {window:?}");
            let stage = insights(&mut app, look, window, InsightsTab::Overview);
            assert!(!has_any(&stage.click(&mut app, "Share as picture")), "{at}: looking saves nothing");
            let seen = stage.run(&mut app, vec![]);
            assert!(words(&seen).contains("It never includes your messages."), "{at}");
            seen.assert_tidy(&at);
            has(&stage.click(&mut app, "Save picture"), |a| matches!(a, UiAction::InsightsExportCardPng), &at);
            app.insights_ui.export_status = Some("Saved to your Draftr folder".into());
            stage.click(&mut app, "Dismiss");
            assert!(app.insights_ui.export_status.is_none(), "{at}");
            shortcut(&stage, &mut app, Key::Escape);
            assert!(words(&stage.run(&mut app, vec![])).contains("Last 16 weeks"), "{at}: Esc goes back");
            stage.click(&mut app, "Share as picture");
            stage.click(&mut app, "Back to Insights");
            assert!(app.insights_ui.sharing.is_none(), "{at}");
            // Another page does not leave it open.
            stage.click(&mut app, "Share as picture");
            app.switch_page(Page::Dictate);
            assert!(app.insights_ui.sharing.is_none(), "{at}");

            // What you see is what is saved: never the picture from before you talked more, or cleared it all.
            let stage = insights(&mut app, look, window, InsightsTab::Overview);
            let picture = |app: &mut DraftrApp| {
                stage.run(app, vec![]);
                stage.ctx.data(|d| d.get_temp::<(usize, egui::TextureHandle)>(egui::Id::new("look-share-picture"))).map(|t| t.1.id())
            };
            stage.click(&mut app, "Share as picture");
            let first = picture(&mut app);
            assert!(first.is_some() && first == picture(&mut app), "{at}: made once");
            app.history.push(heard(1, "One more thing before lunch.", "Slack"));
            let second = picture(&mut app);
            assert!(second.is_some() && first != second, "{at}: you talked while it was open");
            shortcut(&stage, &mut app, Key::Escape);
            assert!(picture(&mut app).is_none(), "{at}: closed");
            app.history.pop();
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

fn has_any(does: &[UiAction]) -> bool {
    does.iter().any(|a| matches!(a, UiAction::InsightsExportCardPng))
}

#[test]
fn voice_profile_says_what_it_knows_and_can_write_a_summary() {
    let (path, mut app) = talked("look-teach-voice");
    for look in LOOKS {
        for window in full() {
            let at = format!("{look:?} {window:?}");
            app.voice_profile_cache = Default::default();
            app.insights_ui.generating_narrative = false;
            app.insights_ui.narrative_error = None;
            let stage = insights(&mut app, look, window, InsightsTab::VoiceProfile);
            let seen = words(&stage.run(&mut app, vec![]));
            let kind = app.voice_profile.archetype.label();
            for part in ["Your voice", kind, "Busiest time and place", "Mostly in Outlook", "Most used word", "launch", "Catchphrase", "Most corrected word", "Your week", "Monday", "Sunday", "The AI on this PC can describe how you talk."] {
                assert!(seen.contains(part), "{at}: {part} is not in {seen}");
            }
            let who = &app.voice_profile;
            for why in who.evidence.iter().filter(|why| !why.contains(&who.peak_label)) {
                assert!(seen.contains(why.split(' ').next().unwrap()), "{at}: {why}");
            }
            assert_eq!(seen.matches(&who.peak_label).count(), 1, "{at}: said once");
            assert!(app.tour_registry.rect_of("insights.voice").is_some(), "{at}");
            has(&stage.click(&mut app, "See uses"), |a| matches!(a, UiAction::InsightsDrillHistory { day: None, query: Some(q), .. } if q == "launch"), &at);
            has(&stage.click(&mut app, "Open Words"), |a| matches!(a, UiAction::GoDictionaryTab(DictionaryTab::Dictionary)), &at);
            has(&stage.click(&mut app, "Write my summary"), |a| matches!(a, UiAction::VoiceProfileGenerateNarrative), &at);
            app.insights_ui.generating_narrative = true;
            has(&stage.click(&mut app, "Cancel"), |a| matches!(a, UiAction::VoiceProfileCancelNarrative), &at);
            app.insights_ui.generating_narrative = false;
            app.insights_ui.narrative_error = Some("The writing model is not installed.".into());
            app.voice_profile_cache = crate::voice_profile::VoiceProfileCache {
                narrative: "You keep it short.".into(),
                model_used: "Gemma".into(),
                generated_unix: 1,
                archetype_id: app.voice_profile.archetype.id().into(),
                ..Default::default()
            };
            let seen = words(&stage.run(&mut app, vec![]));
            for part in ["You keep it short.", "Written on this PC with Gemma.", "You talked more since then.", "The writing model is not installed."] {
                assert!(seen.contains(part), "{at}: {part} is not in {seen}");
            }
            has(&stage.click(&mut app, "Write it again"), |a| matches!(a, UiAction::VoiceProfileGenerateNarrative), &at);
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn nothing_overlaps_on_insights() {
    let (path, mut app) = talked("look-teach-insights-tidy");
    let mut wrong = Vec::new();
    for look in LOOKS {
        for window in full() {
            for (days, all, tab) in [(7, true, InsightsTab::Overview), (0, false, InsightsTab::Overview), (7, false, InsightsTab::VoiceProfile)] {
                (app.insights_ui.range_days, app.insights_ui.show_all_kpis) = (days, all);
                app.insights_ui.export_status = Some("Saved to your Draftr folder".into());
                let stage = insights(&mut app, look, window, tab);
                wrong.extend(stage.run(&mut app, vec![]).untidy(&format!("{look:?} {window:?} {days} {tab:?}")));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

// ---- Style ----

fn style(label: &str) -> (std::path::PathBuf, DraftrApp) {
    let (path, mut app) = teach(label);
    app.settings_ui.style_ui = Default::default();
    app.settings_ui.style_ui.selected_category = StyleCategory::WorkMessages;
    app.style_profile_path = Some(path.join("style.json"));
    app.style_profile = Default::default();
    app.style_profile.add_sample(StyleCategory::WorkMessages, "Morning all. Quick update on the launch.", 1).unwrap();
    app.settings.app_tone_rules = vec![crate::app_tone::validate_rule("Slack", TonePreset::Polished).unwrap()];
    for (n, text) in ["Can we move the sync to three?", "The build is green, shipping now.", "The build is green, shipping now."].iter().enumerate() {
        app.history.push(heard(n as i64, text, "Slack"));
    }
    (path, app)
}

#[test]
fn every_style_control_is_on_its_own_page() {
    let (path, mut app) = style("look-teach-style");
    let work = StyleCategory::WorkMessages;
    for look in LOOKS {
        for window in full() {
            let at = format!("{look:?} {window:?}");
            app.settings_ui.style_ui = Default::default();
            app.settings_ui.style_ui.selected_category = work;
            app.settings.cleanup = false;
            let mut stage = Stage::at(&mut app, look, window, Page::Style);
            stage.size.y = 5000.0;
            let seen = words(&stage.run(&mut app, vec![]));
            for part in ["Make me sound like you", "Writing preferences", "How should I sound in work messages?", "Slack, Microsoft Teams and apps like them.", "You said: Sounds like we can't make the um 3pm sync", "I changed:", "Hear all five", "Samples of your writing", "Morning all. Quick update on the launch.", "1 of 5.", "Apps with their own tone", "Apps you used lately"] {
                assert!(seen.contains(part), "{at}: {part} is not in {seen}");
            }
            assert_eq!(app.page, Page::Style, "{at}: it stays a page of its own");
            for spot in ["style.cards", "settings.dictation_tone", "settings.writing_preferences"] {
                assert!(app.tour_registry.rect_of(spot).is_some(), "{at}: {spot}");
            }

            has(&stage.click(&mut app, "Formal"), |a| matches!(a, UiAction::StyleSetLevel { level: StyleLevel::Formal, category } if *category == work), &at);
            // Pointing at a tone shows the example in it, before anything is saved.
            let spot = stage.run(&mut app, vec![]).named.iter().find(|(n, _)| n == "Very casual").unwrap().1.center();
            let seen = words(&stage.run(&mut app, vec![Event::PointerMoved(spot)]));
            let seen = if seen.contains("Click to use Very casual.") { seen } else { words(&stage.run(&mut app, vec![Event::PointerMoved(spot)])) };
            assert!(seen.contains("Click to use Very casual.") && seen.contains("sounds like we can't make"), "{at}: {seen}");
            stage.run(&mut app, vec![Event::PointerGone]);

            stage.click(&mut app, "Fine-tune");
            has(&stage.click(&mut app, "Start with a small letter"), |a| matches!(a, UiAction::StyleSetFlags { lowercase_start: true, .. }), &at);
            has(&stage.click(&mut app, "Drop the last period"), |a| matches!(a, UiAction::StyleSetFlags { .. }), &at);
            has(&stage.click(&mut app, "Keep short forms"), |a| matches!(a, UiAction::StyleSetFlags { keep_contractions: false, .. }), &at);
            has(&stage.click(&mut app, "Take out filler words"), |a| matches!(a, UiAction::StyleSetAutoCleanup { .. }), &at);
            stage.click(&mut app, "Change the example");
            typed(&stage, &mut app, "Example sentence", "We can't go.");
            assert!(words(&stage.run(&mut app, vec![])).contains("You said: We can't go."), "{at}");
            stage.click(&mut app, "Reset");
            assert!(app.settings_ui.style_ui.preview_input.is_empty(), "{at}");

            has(&stage.click(&mut app, "Show all five"), |a| matches!(a, UiAction::StartToneComparison { source } if source.starts_with("I'll send the notes")), &at);
            app.settings_ui.style_ui.tone_comparison.rows = std::array::from_fn(|i| Some(if i == 4 { Err("Timed out".into()) } else { Ok(crate::engine::TonePreview { text: format!("Version {i}"), warning: (i == 0).then(|| "Check the names".into()) }) }));
            let seen = words(&stage.run(&mut app, vec![]));
            for part in ["Version 0", "Version 3", "Very casual. Check the names", "I couldn't write this one", "Excited. Timed out", "In use"] {
                assert!(seen.contains(part), "{at}: {part} is not in {seen}");
            }
            has(&stage.click(&mut app, "Use Formal"), |a| matches!(a, UiAction::StyleSetLevel { level: StyleLevel::Formal, .. }), &at);
            has(&stage.click(&mut app, "Close the five versions"), |a| matches!(a, UiAction::CancelToneComparison), &at);
            app.settings_ui.style_ui.tone_comparison.running = true;
            has(&stage.click(&mut app, "Cancel"), |a| matches!(a, UiAction::CancelToneComparison), &at);

            has(&stage.click(&mut app, "Remove this sample"), |a| matches!(a, UiAction::StyleRemoveSample(_)), &at);
            app.settings_ui.style_ui.removed = None;
            typed(&stage, &mut app, "Writing sample", "Thanks, looks good.");
            has(&stage.click(&mut app, "Add this sample"), |a| matches!(a, UiAction::StyleAddSample { text, .. } if text == "Thanks, looks good."), &at);
            app.settings_ui.style_ui.new_sample_text = "a".repeat(401);
            assert!(words(&stage.run(&mut app, vec![])).contains("401 of 400 letters. Make it shorter."), "{at}");
            assert!(!stage.click(&mut app, "Add this sample").iter().any(|a| matches!(a, UiAction::StyleAddSample { .. })), "{at}");
            app.settings_ui.style_ui.new_sample_text.clear();
            stage.click(&mut app, "Pick from History");
            let seen = stage.run(&mut app, vec![]);
            assert_eq!(seen.named.iter().filter(|(n, _)| n.starts_with("Add: The build")).count(), 1, "{at}: the same words once");
            has(&stage.click(&mut app, "Add: Can we move the sync"), |a| matches!(a, UiAction::StyleImportSampleFromHistory { text, .. } if text.starts_with("Can we move")), &at);

            has(&stage.click(&mut app, "Match the tone to the app"), |a| matches!(a, UiAction::SetAutoAppTone(_)), &at);
            stage.click(&mut app, "Tone in Slack: Polished");
            has(&stage.click(&mut app, "Technical"), |a| matches!(a, UiAction::UpdateAppToneRule { index: 0, tone: TonePreset::Technical }), &at);
            has(&stage.click(&mut app, "Remove Slack"), |a| matches!(a, UiAction::DeleteAppToneRule(0)), &at);
            app.settings_ui.style_ui.removed = None;
            typed(&stage, &mut app, "App name", "Chrome");
            assert!(words(&stage.run(&mut app, vec![])).contains("every website in that browser"), "{at}");
            has(&stage.click(&mut app, "Add app"), |a| matches!(a, UiAction::AddAppToneRule { app, source: ToneRuleSource::Style, .. } if app == "Chrome"), &at);

            has(&stage.click(&mut app, "Email"), |a| matches!(a, UiAction::CancelToneComparison), &at);
            assert!(words(&stage.run(&mut app, vec![])).contains("How should I sound in email?"), "{at}");
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn style_says_what_a_tone_already_decides() {
    let (path, mut app) = style("look-teach-style-locks");
    let work = StyleCategory::WorkMessages;
    app.settings_ui.style_ui.fine_tune_open = true;
    for (level, ai, says) in [(StyleLevel::VeryCasual, false, "Very casual always does this"), (StyleLevel::Excited, true, "Excited ends with ! instead")] {
        app.style_profile.config_for_mut(work).level = level;
        app.style_profile.config_for_mut(work).normalize_forced_flags();
        app.settings.cleanup = ai;
        let stage = Stage::at(&mut app, Look::Line, WINDOWS[0], Page::Style);
        let seen = words(&stage.run(&mut app, vec![]));
        assert!(seen.contains(says), "{seen}");
        assert_eq!(seen.contains("AI cleanup already does this"), ai);
        assert!(!stage.click(&mut app, "Drop the last period").iter().any(|a| matches!(a, UiAction::StyleSetFlags { .. })), "{level:?}");
        assert_eq!(stage.click(&mut app, "Take out filler words").iter().any(|a| matches!(a, UiAction::StyleSetAutoCleanup { .. })), !ai);
    }
    // Changed switches can go back, from the row or by picking the same tone again.
    app.style_profile.config_for_mut(work).level = StyleLevel::Neutral;
    app.style_profile.config_for_mut(work).lowercase_start = true;
    let stage = Stage::at(&mut app, Look::Line, WINDOWS[0], Page::Style);
    for button in ["Undo fine-tuning", "Neutral"] {
        has(&stage.click(&mut app, button), |a| matches!(a, UiAction::StyleSetLevel { level: StyleLevel::Neutral, .. }), button);
    }
    // An app that breaks with the tone of its kind says so.
    app.settings.cleanup = true;
    app.style_profile.config_for_mut(work).level = StyleLevel::Casual;
    let stage = Stage::at(&mut app, Look::Line, WINDOWS[0], Page::Style);
    assert!(words(&stage.run(&mut app, vec![])).contains("Used here instead of Casual for work messages"));
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn what_you_remove_from_style_comes_back() {
    let (path, mut app) = style("look-teach-style-undo");
    let stage = Stage::at(&mut app, Look::CommandDeck, WINDOWS[0], Page::Style);
    for (button, gone) in [("Remove this sample", "Removed that sample"), ("Remove Slack", "Removed Slack")] {
        let does = stage.click(&mut app, button);
        app.handle_actions(&stage.ctx, does);
        assert!(words(&stage.run(&mut app, vec![])).contains(gone), "{gone}");
        let does = stage.click(&mut app, "Undo");
        app.handle_actions(&stage.ctx, does);
        assert!(!words(&stage.run(&mut app, vec![])).contains(gone), "{gone}");
    }
    assert_eq!(app.style_profile.samples_for(StyleCategory::WorkMessages)[0].text, "Morning all. Quick update on the launch.");
    assert_eq!((app.settings.app_tone_rules[0].app.as_str(), app.settings.app_tone_rules[0].tone), ("Slack", TonePreset::Polished));
    drop(app);
    std::fs::remove_file(path.join("style.json")).unwrap();
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn every_way_to_style_opens_the_right_place() {
    let (path, mut app) = style("look-teach-style-ways");
    let ctx = egui::Context::default();
    let two = [(Look::CommandDeck, LookPages::New), (Look::Line, LookPages::New), (Look::Line, LookPages::Classic), (Look::Original, LookPages::New)];
    for (look, pages) in two {
        (app.settings.look, app.settings.look_pages) = (look, pages);
        let (page, section) = if app.settings.new_pages() { (Page::Style, None) } else { (Page::Settings, Some(SettingsSection::VoiceAi)) };
        for way in [UiAction::GoPage(Page::Style), UiAction::OpenWritingPreferences, UiAction::OpenStyleCategory(StyleCategory::Email), UiAction::TourSpotlight("settings.writing_preferences".into())] {
            let at = format!("{look:?} {pages:?} {way:?}");
            app.page = Page::Dictate;
            app.settings_ui.section = SettingsSection::General;
            app.handle_actions(&ctx, vec![way]);
            assert_eq!(app.page, page, "{at}");
            assert!(section.is_none_or(|s| app.settings_ui.section == s), "{at}");
            app.tour_state.skip();
        }
        assert_eq!(app.settings_ui.style_ui.selected_category, StyleCategory::Email);
        let named = app.build_palette_commands().iter().any(|(_, name, _)| name.contains("Make me sound like you · Writing preferences"));
        assert_eq!(named, app.settings.new_pages(), "{look:?} {pages:?}: both names find it");
    }

    // Leaving stops a comparison. Going back to Original opens the same controls in Settings.
    (app.settings.look, app.settings.look_pages) = (Look::Line, LookPages::New);
    app.page = Page::Style;
    app.settings_ui.style_ui.tone_comparison.running = true;
    app.switch_page(Page::Dictate);
    assert!(!app.settings_ui.style_ui.tone_comparison.running);
    let stage = Stage::at(&mut app, Look::Line, WINDOWS[0], Page::Style);
    app.settings_ui.style_ui.tone_comparison.running = true;
    shortcut(&stage, &mut app, Key::Escape);
    assert!(!app.settings_ui.style_ui.tone_comparison.running, "Esc stops it");
    app.settings.look = Look::Original;
    app.sync_style_page();
    assert_eq!((app.page, app.settings_ui.section), (Page::Settings, SettingsSection::VoiceAi));
    // Dictation Only has no Style at all.
    app.settings.look = Look::Line;
    app.page = Page::Style;
    app.settings.dictation_only = true;
    app.sync_style_page();
    assert_eq!(app.page, Page::Dictate);
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn nothing_overlaps_on_style() {
    let (path, mut app) = style("look-teach-style-tidy");
    let mut wrong = Vec::new();
    for look in LOOKS {
        for window in full() {
            for busy in [false, true] {
                let s = &mut app.settings_ui.style_ui;
                (s.fine_tune_open, s.preview_edit_open, s.paste_open) = (busy, busy, busy);
                s.tone_comparison.rows = std::array::from_fn(|i| busy.then(|| Ok(crate::engine::TonePreview { text: format!("Version {i} of a sentence that is long enough to need two lines in a small window"), warning: None })));
                s.exception_app_input = if busy { "Chrome".into() } else { String::new() };
                let mut stage = Stage::at(&mut app, look, window, Page::Style);
                stage.size.y = 5000.0;
                stage.run(&mut app, vec![]);
                wrong.extend(stage.run(&mut app, vec![]).untidy(&format!("{look:?} {window:?} {busy}")));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn original_and_classic_keep_the_old_words_page() {
    let (path, mut app) = teach("look-teach-classic");
    for (look, pages) in [(Look::Original, LookPages::New), (Look::Line, LookPages::Classic)] {
        app.settings.look_pages = pages;
        on(&mut app, DictionaryTab::Dictionary);
        let stage = Stage::at(&mut app, look, WINDOWS[0], Page::Dictionary);
        let seen = stage.run(&mut app, vec![]);
        assert!(!seen.says("Words I should know"), "{look:?} {pages:?}");
        shortcut(&stage, &mut app, Key::Y);
        assert_eq!(app.dictionary.suggestions.len(), 1, "{look:?} {pages:?}: Y belongs to Insights there");
        let stage = insights(&mut app, look, WINDOWS[0], InsightsTab::Overview);
        assert!(!stage.run(&mut app, vec![]).says("How you talk"), "{look:?} {pages:?}");
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn the_new_teach_pages_can_do_all_that_the_old_ones_can() {
    let old = include_str!("../ui/personalize.rs");
    let old = &old[old.find("fn undo_text(").unwrap()..old.find("fn app_tone_conflicts_with_level(").unwrap()];
    let new = look_meet_tests::actions_in(include_str!("../ui/personalize/words.rs"));
    // The two that answer a learned fix: the one place for new words answers those as well.
    let same = ["DictAcceptSuggestion", "DictDismissSuggestion"];
    let missing: Vec<_> = look_meet_tests::actions_in(old).into_iter().filter(|a| !new.contains(a) && !same.contains(a)).collect();
    assert!(missing.is_empty(), "the new Teach pages can't do {missing:?}");

    let old = include_str!("../ui/insights_view.rs");
    let old = &old[old.find("pub fn render_insights(").unwrap()..old.find("mod tests {").unwrap()];
    let here = look_meet_tests::actions_in(include_str!("../ui/insights_view/page.rs"));
    let missing: Vec<_> = look_meet_tests::actions_in(old).into_iter().filter(|a| !here.contains(a) && !new.contains(a)).collect();
    assert!(missing.is_empty(), "the new Insights page can't do {missing:?}");

    let old = include_str!("../ui/personalize.rs");
    let old = &old[old.find("pub(super) fn render_style_tone_and_preferences(").unwrap()..old.find("enum RuleNote").unwrap()];
    let here = look_meet_tests::actions_in(include_str!("../ui/personalize/style.rs"));
    // Opening the page asks for the AI's state. Original asks when its drawer opens.
    let missing: Vec<_> = look_meet_tests::actions_in(old).into_iter().filter(|a| !here.contains(a) && *a != "RefreshStyleAiStatus").collect();
    assert!(missing.is_empty(), "the new Style page can't do {missing:?}");
}
