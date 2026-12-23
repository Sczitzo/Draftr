//! Keep as drawn for the two redesigns: notes, tasks and history can do all that Original's can, and
//! nothing overlaps in any window.
use super::look_home_tests::{Seen, Stage, LOOKS, WINDOWS};
use super::*;
use crate::look_style::{Look, LookPages};
use crate::scratchpad::FolderScope;
use crate::storage::HistoryEntry;
use crate::tasks::{TaskFilter, TaskPriority};
use crate::theme::LayoutId;
use crate::ui::{FeatureWindow, HistoryGrouping, InsightsTab, NotesPart};
use eframe::egui::{Event, Key};

const LIST: &str = "Things for the trip.\n- [ ] Book the train\n- [x] Pack the camera\n";

fn heard(when: String, raw: &str, text: &str, app: &str, outcome: &str) -> HistoryEntry {
    HistoryEntry { when, raw: raw.into(), cleaned: text.into(), seconds: 4.2, app_name: app.into(), outcome: outcome.into(), ..Default::default() }
}

fn history() -> Vec<HistoryEntry> {
    let day = |back: i64| {
        let t = storage::local_today_ymd();
        let d = crate::insights::civil_from_days(crate::insights::days_from_civil(t.0, t.1, t.2) - back);
        format!("{:04}-{:02}-{:02}", d.0, d.1, d.2)
    };
    vec![
        heard(format!("{} 09:05", day(3)), "Rename the settings panel.", "Rename the settings panel.", "VS Code", "paste confirmed"),
        heard(format!("{} 15:10", day(1)), "um thanks for the quick reply", "Thanks for the quick reply. Friday works for me.", "Outlook", "sent to Windows · paste not confirmed"),
        heard(format!("{} 16:42", day(0)), "I pushed the fix.", "I pushed the fix.", "Slack", "paste confirmed"),
    ]
}

/// One plain note, one with a checklist and older versions, two folders, and tasks of every kind.
fn keep(label: &str) -> (std::path::PathBuf, DraftrApp) {
    let path = close_policy_tests::test_profile(label);
    let mut app = close_policy_tests::make_test_app(&path);
    let ideas = app.folders.create_folder("Ideas", FolderScope::Shared, 1).unwrap().id.clone();
    app.folders.create_folder("Clients", FolderScope::Meetings, 2).unwrap();
    app.scratchpad.notes.clear();
    let now = storage::now_unix();
    app.scratchpad.create_note("Garden", "Water the plants twice a week.", None, "manual", now - 90);
    let id = app.scratchpad.create_note("Trip", LIST, Some(ideas), "voice", now - 60).id;
    let note = app.scratchpad.get_mut(id).unwrap();
    note.versions = vec![
        crate::scratchpad::NoteVersion { saved_unix: now - 7200, reason: "major edit".into(), title: "Trip".into(), body: "Only an idea so far.".into() },
        crate::scratchpad::NoteVersion { saved_unix: now - 3600, reason: "before restore".into(), title: "Trip".into(), body: "Ask Sam about dates.".into() },
    ];
    app.tasks_store.tasks.clear();
    for (text, priority, due) in [("Call the printer", TaskPriority::High, Some("2020-01-02")), ("Reply to the survey", TaskPriority::Normal, Some("next sprint")), ("Send the invoice", TaskPriority::Low, None)] {
        app.tasks_store.add_task_at(text, priority, due.map(str::to_owned), now, (2026, 12, 23)).unwrap();
    }
    app.tasks_store.tasks.iter_mut().find(|t| t.text == "Send the invoice").unwrap().done = true;
    app.refresh_unified_tasks();
    app.history = history();
    (path, app)
}

fn trip(app: &DraftrApp) -> u64 {
    app.scratchpad.notes.iter().find(|n| n.title == "Trip").unwrap().id
}

fn windows() -> impl Iterator<Item = (LayoutId, bool, f32, f32)> {
    WINDOWS.into_iter().filter(|w| !w.1)
}

/// The notes page with the trip open, as a click on it leaves it.
fn open(app: &mut DraftrApp) {
    let id = trip(app);
    let note = app.scratchpad.get(id).unwrap();
    app.scratchpad_ui = crate::ui::ScratchpadUiState { selected_note_id: Some(id), editor_title: note.title.clone(), editor_body: note.body.clone(), compact_editor_open: true, ..Default::default() };
}

fn closed(app: &mut DraftrApp) {
    app.scratchpad_ui = Default::default();
}

#[track_caller]
fn has(does: &[UiAction], right: impl Fn(&UiAction) -> bool, at: &str) {
    assert!(does.iter().any(right), "{at} did not do its job");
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

#[test]
fn finding_and_making_notes_is_still_in_reach() {
    let (path, mut app) = keep("look-keep-notes");
    let ideas = app.folders.folders_for_scope(FolderScope::Scratchpad)[0].id.clone();
    for look in LOOKS {
        for window in windows() {
            let at = format!("{look:?} {window:?}");
            closed(&mut app);
            let stage = Stage::at(&mut app, look, window, Page::Scratchpad);
            let id = trip(&app);
            has(&stage.click(&mut app, "Notes options"), |a| matches!(a, UiAction::OpenFeatureOptions { window: FeatureWindow::Scratchpad, .. }), &at);
            has(&stage.click(&mut app, "New note"), |a| matches!(a, UiAction::ScratchpadCreate { folder_id: None }), &at);
            has(&stage.click(&mut app, "Trip."), |a| matches!(a, UiAction::ScratchpadSelect(n) if *n == id), &at);
            let seen = stage.run(&mut app, vec![]);
            assert!(seen.says("2 notes") && seen.named.iter().any(|(n, _)| n.starts_with("Trip.") && n.contains("1 of 2 done") && n.contains("Ideas")), "{at}");

            stage.click(&mut app, "Show: All notes");
            stage.click(&mut app, "Ideas (1)");
            let seen = stage.run(&mut app, vec![]);
            assert!(seen.says("1 of 2 notes") && !seen.named.iter().any(|(n, _)| n.starts_with("Garden.")), "{at}");
            has(&stage.click(&mut app, "New note"), |a| matches!(a, UiAction::ScratchpadCreate { folder_id: Some(f) } if *f == ideas), &at);
            stage.click(&mut app, "Show: Ideas (1)");
            stage.click(&mut app, "Pinned (0)");
            assert!(stage.run(&mut app, vec![]).says("No notes here yet."), "{at}");
            stage.click(&mut app, "Show all notes");

            typed(&stage, &mut app, "Find a note (Ctrl+F)", "plants");
            let seen = stage.run(&mut app, vec![]);
            assert!(seen.named.iter().any(|(n, _)| n.starts_with("Garden.")) && !seen.named.iter().any(|(n, _)| n.starts_with("Trip.")), "{at}");
            stage.click(&mut app, "Clear the search");
            assert!(app.scratchpad_ui.filter.is_empty(), "{at}");
            assert!(app.tour_registry.rect_of("scratchpad.create").is_some(), "{at}");
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn everything_about_a_note_is_still_in_reach() {
    let (path, mut app) = keep("look-keep-note");
    let recipe = app.transforms.recipes[0].clone();
    let ideas = app.folders.folders_for_scope(FolderScope::Scratchpad)[0].id.clone();
    for look in LOOKS {
        for window in windows() {
            let at = format!("{look:?} {window:?}");
            open(&mut app);
            let id = trip(&app);
            let stage = Stage::at(&mut app, look, window, Page::Scratchpad);
            let seen = stage.run(&mut app, vec![]);
            assert!(seen.says("15 words, ") && seen.says("characters. Saved") && seen.says("Checklist, 1 of 2 done"), "{at} {:?}", seen.texts);
            has(&stage.click(&mut app, "Pin"), |a| matches!(a, UiAction::ScratchpadTogglePin(n) if *n == id), &at);
            has(&stage.click(&mut app, "Delete note"), |a| matches!(a, UiAction::ScratchpadDelete(n) if *n == id), &at);
            has(&stage.click(&mut app, "Dictate here"), |a| matches!(a, UiAction::ScratchpadStartDictation), &at);
            has(&stage.click(&mut app, "Add a checklist line"), |a| matches!(a, UiAction::ScratchpadInsertChecklist(n) if *n == id), &at);
            has(&stage.click(&mut app, "Copy note"), |a| matches!(a, UiAction::CopyText(t, _) if t == LIST), &at);
            has(&stage.click(&mut app, "See these in Tasks"), |a| matches!(a, UiAction::OpenTasksFilter(TaskFilter::Scratchpad)), &at);
            stage.click(&mut app, "Folder: Ideas");
            has(&stage.click(&mut app, "No folder"), |a| matches!(a, UiAction::ScratchpadMoveFolder { folder_id: None, .. }), &at);
            stage.click(&mut app, "Folder: Ideas");
            assert!(!stage.click(&mut app, "Ideas").iter().any(|a| matches!(a, UiAction::ScratchpadMoveFolder { folder_id: Some(f), .. } if *f == ideas)), "{at}: it is there already");

            // A tick changes the words, so it is saved with them.
            let does = stage.click(&mut app, "Book the train");
            has(&does, |a| matches!(a, UiAction::ScratchpadUpdate { body, .. } if body.contains("- [x] Book the train") && body.contains("- [x] Pack the camera")), &at);
            assert!(app.scratchpad_ui.dirty && stage.run(&mut app, vec![]).says("Saving"), "{at}");
            has(&typed(&stage, &mut app, "Note name", "Big "), |a| matches!(a, UiAction::ScratchpadUpdate { title, .. } if title.contains("Big ")), &at);
            has(&typed(&stage, &mut app, "Note", "And snacks. "), |a| matches!(a, UiAction::ScratchpadUpdate { body, .. } if body.contains("And snacks. ")), &at);
            for anchor in ["scratchpad.editor", "scratchpad.dictate"] {
                assert!(app.tour_registry.rect_of(anchor).is_some(), "{at}: the tour can't find {anchor}");
            }

            // While you talk, the same button stops it.
            app.snap.phase = Phase::Recording;
            has(&stage.click(&mut app, "Stop dictation"), |a| matches!(a, UiAction::FinishDictation), &at);
            app.snap.phase = Phase::Idle;

            // Older versions.
            open(&mut app);
            stage.click(&mut app, "Older versions");
            let seen = stage.run(&mut app, vec![]);
            let all = words(&seen);
            assert!(all.contains("saved before a big change") && all.contains("saved before you restored another one") && all.contains("Ask Sam about dates."), "{at}: {all}");
            stage.click(&mut app, "Read version 1");
            stage.run(&mut app, vec![]);
            has(&stage.click(&mut app, "Restore version 1"), |a| matches!(a, UiAction::ScratchpadRestoreVersion { version_index: 0, .. }), &at);
            assert_eq!(app.scratchpad_ui.part, NotesPart::Notes, "{at}");

            // More.
            stage.click(&mut app, "More");
            has(&stage.click(&mut app, "Send to Prompt Lab"), |a| matches!(a, UiAction::ScratchpadSendToLab(n) if *n == id), &at);
            has(&stage.click(&mut app, "Copy as Markdown"), |a| matches!(a, UiAction::ScratchpadCopyMarkdown(n) if *n == id), &at);
            has(&stage.click(&mut app, "Save as a .md file"), |a| matches!(a, UiAction::ScratchpadExportMarkdown(n) if *n == id), &at);
            has(&stage.click(&mut app, &format!("Run {}", recipe.name)), |a| matches!(a, UiAction::ScratchpadRunTransform { recipe_id, .. } if *recipe_id == recipe.id), &at);
            stage.click(&mut app, "Back to the note");
            assert_eq!(app.scratchpad_ui.part, NotesPart::Notes, "{at}");
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn an_unsaved_note_and_an_undo_are_said_on_the_page() {
    let (path, mut app) = keep("look-keep-unsaved");
    for look in LOOKS {
        for window in windows() {
            let at = format!("{look:?} {window:?}");
            open(&mut app);
            let id = trip(&app);
            let stage = Stage::at(&mut app, look, window, Page::Scratchpad);
            app.scratchpad_ui.dirty_note = Some(crate::ui::ScratchpadDirtyEdit { note_id: id, title: "Trip".into(), body: "x".into(), validation_failed: true, ..dirty(&app, id) });
            app.scratchpad_ui.error = Some("The disk is full.".into());
            let seen = stage.run(&mut app, vec![]);
            assert!(seen.says("This note is not saved yet") && seen.says("The disk is full."), "{at}");
            has(&stage.click(&mut app, "Keep on Home"), |a| matches!(a, UiAction::ScratchpadKeepDraft(n) if *n == id), &at);
            open(&mut app);
            app.scratchpad_ui.last_undo = Some(crate::ui::ScratchpadUndoRecord::DeletedNote(app.scratchpad.get(id).unwrap().clone()));
            has(&stage.click(&mut app, "Undo"), |a| matches!(a, UiAction::ScratchpadUndo), &at);
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

fn dirty(app: &DraftrApp, id: u64) -> crate::ui::ScratchpadDirtyEdit {
    crate::ui::ScratchpadDirtyEdit {
        note_id: id,
        title: String::new(),
        body: String::new(),
        edited_at: Instant::now(),
        retry_after: None,
        validation_failed: false,
        baseline: app.scratchpad.get(id).unwrap().clone(),
    }
}

#[test]
fn folders_can_be_made_changed_and_deleted() {
    let (path, mut app) = keep("look-keep-folders");
    let ideas = app.folders.folders_for_scope(FolderScope::Scratchpad)[0].id.clone();
    for look in LOOKS {
        for window in windows() {
            let at = format!("{look:?} {window:?}");
            closed(&mut app);
            let stage = Stage::at(&mut app, look, window, Page::Scratchpad);
            stage.click(&mut app, "Show: All notes");
            stage.click(&mut app, "Add or change folders");
            let seen = stage.run(&mut app, vec![]);
            assert!(seen.says("Deleting a folder keeps everything") && seen.says("Notes and calls. 1 note in it") && seen.says("Only calls. 0 notes in it"), "{at}");
            has(&stage.click(&mut app, "Delete Ideas"), |a| matches!(a, UiAction::FolderDelete(f) if *f == ideas), &at);

            stage.click(&mut app, "Edit Ideas");
            typed(&stage, &mut app, "Folder name", "Big ");
            stage.click(&mut app, "Only notes");
            let does = stage.click(&mut app, "Save folder");
            has(&does, |a| matches!(a, UiAction::FolderRename { id, name } if *id == ideas && name.contains("Big")), &at);
            has(&does, |a| matches!(a, UiAction::FolderSetScope { scope: FolderScope::Scratchpad, .. }), &at);
            stage.click(&mut app, "Cancel");

            stage.click(&mut app, "New folder");
            typed(&stage, &mut app, "Folder name", "ideas");
            assert!(stage.run(&mut app, vec![]).says("You already have a folder with that name."), "{at}");
            assert!(stage.click(&mut app, "Save folder").is_empty(), "{at}");
            typed(&stage, &mut app, "Folder name", " two");
            stage.click(&mut app, "Color 3");
            has(&stage.click(&mut app, "Save folder"), |a| matches!(a, UiAction::FolderCreate { scope: FolderScope::Shared, color_slot: 2, .. }), &at);
            stage.click(&mut app, "Cancel");
            stage.click(&mut app, "Back to notes");
            assert_eq!(app.scratchpad_ui.part, NotesPart::Notes, "{at}");
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn everything_about_tasks_is_still_in_reach() {
    let (path, mut app) = keep("look-keep-tasks");
    for look in LOOKS {
        for window in windows() {
            let at = format!("{look:?} {window:?}");
            app.tasks_ui = Default::default();
            let stage = Stage::at(&mut app, look, window, Page::Tasks);
            has(&stage.click(&mut app, "Tasks options"), |a| matches!(a, UiAction::OpenFeatureOptions { window: FeatureWindow::Tasks, .. }), &at);
            let seen = stage.run(&mut app, vec![]);
            for words in ["Late, was due Jan 2, 2020", "High priority", "next sprint", "From Trip", "Added by you", "Open 3", "Done 2", "All 5", "Notes 2", "Added by you 3"] {
                assert!(seen.says(words), "{at}: {words}");
            }
            assert!(!seen.texts.iter().any(|(t, _)| t.contains("Normal ·")), "{at}: normal needs no words");
            has(&stage.click(&mut app, "Call the printer"), |a| matches!(a, UiAction::TaskToggle(_)), &at);
            has(&stage.click(&mut app, "Open source of Book the train"), |a| matches!(a, UiAction::JumpToScratchNote(_)), &at);

            typed(&stage, &mut app, "New task", "Buy stamps");
            stage.click(&mut app, "Priority: Normal priority");
            stage.click(&mut app, "Low priority");
            typed(&stage, &mut app, "Due date or words", "tomorrow");
            has(&stage.click(&mut app, "Add task"), |a| matches!(a, UiAction::TaskAdd { text, priority: TaskPriority::Low, due_date: Some(d) } if text == "Buy stamps" && d == "tomorrow"), &at);
            stage.click(&mut app, "New task");
            has(&stage.run(&mut app, vec![press(Key::Enter)]).actions, |a| matches!(a, UiAction::TaskAdd { .. }), &at);
            app.tasks_ui.error = Some("That task is too long.".into());
            assert!(stage.run(&mut app, vec![]).says("That task is too long."), "{at}");

            stage.click(&mut app, "Edit Call the printer");
            app.tasks_ui.error = None;
            typed(&stage, &mut app, "Task", "Please ");
            stage.click(&mut app, "Priority: High priority");
            stage.click(&mut app, "Normal priority");
            let does = stage.click(&mut app, "Save task");
            has(&does, |a| matches!(a, UiAction::TaskUpdate { text, due_date: Some(d), .. } if text.contains("Please ") && d == "2020-01-02"), &at);
            has(&does, |a| matches!(a, UiAction::TaskSetPriority { priority: TaskPriority::Normal, .. }), &at);
            has(&stage.click(&mut app, "Delete task"), |a| matches!(a, UiAction::TaskDelete(_)), &at);
            stage.click(&mut app, "Cancel");
            assert!(app.tasks_ui.editing_task_id.is_none(), "{at}");

            has(&stage.click(&mut app, "Clear 1 finished task you added"), |a| matches!(a, UiAction::TasksClearCompleted), &at);
            stage.click(&mut app, "Done");
            assert!(stage.run(&mut app, vec![]).says("Pack the camera"), "{at}");
            typed(&stage, &mut app, "Find a task (Ctrl+F)", "zebra");
            assert!(stage.run(&mut app, vec![]).says("No task has these words."), "{at}");
            stage.click(&mut app, "Clear the search");
            app.tasks_ui.last_undo = Some(crate::ui::TasksUndoRecord::ClearedCompleted(vec![app.tasks_store.tasks[0].clone()]));
            has(&stage.click(&mut app, "Undo"), |a| matches!(a, UiAction::TasksUndo), &at);
            for anchor in ["tasks.add", "tasks.list"] {
                assert!(app.tour_registry.rect_of(anchor).is_some(), "{at}: the tour can't find {anchor}");
            }
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

/// The history page as it opens.
fn past(app: &mut DraftrApp, look: Look, window: (LayoutId, bool, f32, f32)) -> Stage {
    app.history = history();
    app.cached_history_stats = None;
    app.history_ui = Default::default();
    app.insights_ui.tab = InsightsTab::History;
    Stage::at(app, look, window, Page::Insights)
}

#[test]
fn everything_about_history_is_still_in_reach() {
    let (path, mut app) = keep("look-keep-history");
    for look in LOOKS {
        for window in windows() {
            let at = format!("{look:?} {window:?}");
            app.settings.app_tone_rules.clear();
            let stage = past(&mut app, look, window);
            has(&stage.click(&mut app, "History options"), |a| matches!(a, UiAction::OpenFeatureOptions { window: FeatureWindow::Insights, .. }), &at);
            let seen = stage.run(&mut app, vec![]);
            for words in ["Today: 1 dictation.", "This week:", "3 dictations", "Yesterday", "16:42", "4.2 s", "Paste not confirmed. Check the original app before pasting."] {
                assert!(seen.says(words) || seen.texts.iter().any(|t| words.starts_with(&t.0)), "{at}: {words}");
            }
            assert!(!seen.says("paste confirmed"), "{at}: a paste that worked needs no words");

            // One entry.
            has(&stage.click(&mut app, "Copy: Thanks for"), |a| matches!(a, UiAction::CopyText(t, _) if t.starts_with("Thanks for the quick")), &at);
            stage.click(&mut app, "More: Thanks for");
            let seen = stage.run(&mut app, vec![]);
            assert!(seen.says("What I heard") && seen.says("um thanks for the quick reply"), "{at}");
            has(&stage.click(&mut app, "Copy original"), |a| matches!(a, UiAction::CopyText(t, _) if t == "um thanks for the quick reply"), &at);
            has(&stage.click(&mut app, "Edit in Write"), |a| matches!(a, UiAction::SendRecentToWriting(t) if t.starts_with("Thanks")), &at);
            has(&stage.click(&mut app, "Report a problem"), |a| matches!(a, UiAction::OpenProblemReportForHistory(1)), &at);
            stage.click(&mut app, "Tone: Auto");
            has(&stage.click(&mut app, "Casual"), |a| matches!(a, UiAction::AddAppToneRule { app, tone: crate::app_tone::TonePreset::Casual, .. } if app == "Outlook"), &at);
            has(&stage.click(&mut app, "Tones for all apps"), |a| matches!(a, UiAction::OpenFeatureOptions { highlight: Some("insights.history"), .. }), &at);
            stage.click(&mut app, "Less: Thanks for");

            // Finding one.
            typed(&stage, &mut app, "Search your words (Ctrl+F)", "settings");
            let seen = stage.run(&mut app, vec![]);
            assert!(seen.says("1 of 3 dictations") && !seen.says("I pushed the fix."), "{at}");
            stage.click(&mut app, "Clear the search");
            stage.click(&mut app, "App: All apps");
            stage.click(&mut app, "Slack");
            let seen = stage.run(&mut app, vec![]);
            assert!(seen.says("I pushed the fix.") && !seen.says("Rename the settings panel."), "{at}");
            stage.click(&mut app, "Clear filters");
            stage.click(&mut app, "Only ones I fixed");
            assert!(app.history_ui.fixes_only, "{at}");
            stage.click(&mut app, "Clear filters");
            app.history_ui.filter = "zebra".into();
            assert!(stage.run(&mut app, vec![]).says("Nothing matches."), "{at}");
            stage.click(&mut app, "Clear the search and filters");

            // Groups.
            stage.click(&mut app, "Group: By day");
            stage.click(&mut app, "By app");
            assert!(app.history_ui.grouping == HistoryGrouping::App && stage.run(&mut app, vec![]).says("VS Code"), "{at}");
            stage.click(&mut app, "Jump to: Jump to");
            stage.click(&mut app, "VS Code (1)");
            assert_eq!(app.history_ui.selected_group.as_deref(), Some("VS Code"), "{at}");
            stage.click(&mut app, "VS Code");
            assert!(!stage.run(&mut app, vec![]).says("Rename the settings panel."), "{at}: a group can be folded");

            // Clearing takes two clicks, and not while words are on their way.
            app.snap.phase = Phase::Recording;
            stage.click(&mut app, "Clear history");
            assert!(!app.history_ui.confirm_clear, "{at}");
            app.snap.phase = Phase::Idle;
            assert!(stage.click(&mut app, "Clear history").is_empty(), "{at}");
            let seen = stage.run(&mut app, vec![]);
            assert!(words(&seen).contains("3 dictations and your Voice Profile"), "{at}");
            stage.click(&mut app, "Keep my history");
            stage.click(&mut app, "Clear history");
            has(&stage.click(&mut app, "Clear it for good"), |a| matches!(a, UiAction::ClearHistory), &at);
            assert!(app.tour_registry.rect_of("insights.history").is_some(), "{at}");
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn a_long_history_loads_in_parts_and_insights_can_filter_it() {
    let (path, mut app) = keep("look-keep-long");
    let mut stage = past(&mut app, Look::CommandDeck, WINDOWS[0]);
    let long = "Many words in a row. ".repeat(40);
    app.history = (0..800).map(|i| heard(format!("2026-01-{:02} 10:00", i / 40 + 1), "x", if i == 799 { &long } else { "Short one." }, "Word", "paste confirmed")).collect();
    app.history_ui = Default::default();
    stage.size.y = 90_000.0;
    stage.run(&mut app, vec![]);
    let seen = stage.run(&mut app, vec![]);
    assert!(seen.says("100 of 800 dictations"));
    stage.click(&mut app, "Show more");
    assert!(stage.run(&mut app, vec![]).says("200 of 800 dictations"));
    stage.click(&mut app, "Show 500 more");
    assert!(stage.run(&mut app, vec![]).says("700 of 800 dictations"));
    let whole = |app: &mut DraftrApp| stage.run(app, vec![]).texts.iter().filter(|t| t.0.contains("Many words")).count();
    let short = whole(&mut app);
    stage.click(&mut app, "More: Many words");
    assert!(whole(&mut app) > short, "More shows the whole text");

    app.history_ui.app_filter = Some("Slack".into());
    let ctx = stage.ctx.clone();
    app.handle_actions(&ctx, vec![UiAction::InsightsDrillHistory { day: Some("2026-01-03".into()), category: None, fixes_only: false, query: None }]);
    let seen = stage.run(&mut app, vec![]);
    assert!(seen.says("40 of 800 dictations") && seen.says("Clear filters"), "the day picked in Insights shows, whatever app was picked before");
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn notes_open_beside_the_list_and_escape_goes_back_one_step() {
    let (path, mut app) = keep("look-keep-list");
    for look in LOOKS {
        open(&mut app);
        let stage = Stage::at(&mut app, look, WINDOWS[0], Page::Scratchpad);
        let seen = stage.run(&mut app, vec![]);
        assert!(seen.says("Garden") && seen.says("Book the train") && !seen.named.iter().any(|n| n.0 == "All notes"), "{look:?}");
        stage.click(&mut app, "Hide list");
        assert!(!stage.run(&mut app, vec![]).says("Garden"), "{look:?}");
        stage.click(&mut app, "Show list");
        assert!(stage.run(&mut app, vec![]).says("Garden"), "{look:?}");
    }
    let stage = Stage::at(&mut app, Look::Line, WINDOWS[5], Page::Scratchpad);
    assert!(!stage.run(&mut app, vec![]).says("Garden"), "a small window shows one at a time");
    has(&stage.click(&mut app, "All notes"), |a| matches!(a, UiAction::ScratchpadCompactBack), "All notes");
    let shortcut = |app: &mut DraftrApp, key: Key, modifiers| {
        let key = Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
        stage.ctx.begin_pass(egui::RawInput { events: vec![key], modifiers, ..Default::default() });
        app.shortcuts(&stage.ctx);
        let _ = stage.ctx.end_pass();
    };
    app.scratchpad_ui.part = NotesPart::Folders;
    app.scratchpad_ui.show_folder_creator = true;
    shortcut(&mut app, Key::Escape, egui::Modifiers::NONE);
    assert!(!app.scratchpad_ui.show_folder_creator && app.scratchpad_ui.part == NotesPart::Folders);
    shortcut(&mut app, Key::Escape, egui::Modifiers::NONE);
    assert!(app.scratchpad_ui.part == NotesPart::Notes && app.scratchpad_ui.compact_editor_open);
    shortcut(&mut app, Key::Escape, egui::Modifiers::NONE);
    assert!(!app.scratchpad_ui.compact_editor_open);
    (app.scratchpad_ui.part, app.scratchpad_ui.hide_list) = (NotesPart::More, true);
    shortcut(&mut app, Key::F, egui::Modifiers { ctrl: true, command: true, ..Default::default() });
    assert!(app.scratchpad_ui.part == NotesPart::Notes && !app.scratchpad_ui.hide_list, "Ctrl+F shows the search");
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn keep_text_never_runs_into_other_text_or_off_the_window() {
    let (path, mut app) = keep("look-keep-overlap");
    app.storage_warnings = vec!["Your notes could not be saved. Check that the disk is not full.".into()];
    let mut wrong = Vec::new();
    for look in LOOKS {
        for window in windows() {
            for state in ["start", "none found", "note", "talking", "unsaved", "versions", "more", "folders", "new folder", "no notes", "tasks", "edit task", "no tasks", "history", "history open", "history apps", "history clear", "no history"] {
                let at = format!("{look:?} {window:?} {state}");
                closed(&mut app);
                app.tasks_ui = Default::default();
                let page = if state.contains("task") { Page::Tasks } else if state.contains("history") { Page::Insights } else { Page::Scratchpad };
                let stage = if page == Page::Insights { past(&mut app, look, window) } else { Stage::at(&mut app, look, window, page) };
                let (notes, unified) = (app.scratchpad.clone(), app.unified_tasks.clone());
                if ["note", "talking", "unsaved", "versions", "more"].contains(&state) {
                    open(&mut app);
                }
                match state {
                    "none found" => app.scratchpad_ui.filter = "zebra crossing".into(),
                    "talking" => app.snap.phase = Phase::Recording,
                    "unsaved" => {
                        let id = trip(&app);
                        app.scratchpad_ui.dirty_note = Some(crate::ui::ScratchpadDirtyEdit { validation_failed: true, ..dirty(&app, id) });
                        app.scratchpad_ui.error = Some("Note title must be at most 200 characters. Shorten it and I will save the note.".into());
                    }
                    "versions" => app.scratchpad_ui.part = NotesPart::Versions,
                    "more" => app.scratchpad_ui.part = NotesPart::More,
                    "folders" | "new folder" => {
                        app.scratchpad_ui.part = NotesPart::Folders;
                        app.scratchpad_ui.show_folder_creator = state == "new folder";
                    }
                    "no notes" => app.scratchpad.notes.clear(),
                    "no tasks" => app.unified_tasks.clear(),
                    "edit task" => _ = stage.click(&mut app, "Edit Reply to the survey"),
                    "history open" => _ = stage.click(&mut app, "More: Thanks for"),
                    "history apps" => app.history_ui.grouping = HistoryGrouping::App,
                    "history clear" => _ = stage.click(&mut app, "Clear history"),
                    "no history" => app.history.clear(),
                    _ => {}
                }
                stage.run(&mut app, vec![]);
                let mut seen = stage.run(&mut app, vec![]);
                // While it records, the narrowest Desk bar scrolls sideways, in Original too.
                seen.cut.retain(|t| window.0 != LayoutId::Desk || !["Settings", "More"].contains(&t.as_str()));
                assert!(seen.texts.len() > 10, "{at}: only {} texts", seen.texts.len());
                wrong.extend(seen.untidy(&at));
                app.snap.phase = Phase::Idle;
                (app.scratchpad, app.unified_tasks) = (notes, unified);
            }
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

fn bottom(seen: &Seen, name: &str) -> f32 {
    seen.named.iter().find(|(n, _)| n.starts_with(name)).unwrap_or_else(|| panic!("{name} is on the page")).1.bottom()
}

#[test]
fn the_next_step_shows_without_scrolling() {
    let (path, mut app) = keep("look-keep-fold");
    for look in LOOKS {
        for (window, dock) in [(WINDOWS[5], 56.0), (WINDOWS[2], 0.0)] {
            for (page, note, names) in [(Page::Scratchpad, false, ["New note", "Garden."]), (Page::Scratchpad, true, ["Dictate here", "Note"]), (Page::Tasks, false, ["Add task", "Call the printer"]), (Page::Insights, false, ["Search your words", "Copy: I pushed"])] {
                if note { open(&mut app) } else { closed(&mut app) }
                app.insights_ui.tab = InsightsTab::History;
                let mut stage = Stage::at(&mut app, look, window, page);
                stage.size.y = window.3;
                stage.run(&mut app, vec![]);
                let seen = stage.run(&mut app, vec![]);
                for name in names {
                    let at = bottom(&seen, name);
                    assert!(at <= window.3 - dock, "{look:?} {window:?} {page:?}: {name} ends at {at}");
                }
            }
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn both_names_find_keep_and_the_old_pages_stay_for_classic_and_original() {
    let (path, mut app) = keep("look-keep-names");
    for look in Look::ALL {
        for pages in [LookPages::New, LookPages::Classic] {
            app.settings.look_pages = pages;
            let new = pages == LookPages::New && look != Look::Original;
            for (page, title, plain) in [(Page::Scratchpad, "Your notes", "Scratchpad"), (Page::Tasks, "Things to do", "Tasks"), (Page::Insights, "Everything you've said", "History")] {
                let at = format!("{look:?} {pages:?} {page:?}");
                closed(&mut app);
                app.insights_ui.tab = InsightsTab::History;
                let stage = Stage::at(&mut app, look, WINDOWS[0], page);
                let seen = stage.run(&mut app, vec![]);
                assert_eq!(seen.texts.iter().filter(|(t, _)| t == title).count(), usize::from(new), "{at}");
                for name in if new { vec![title, plain] } else { vec![plain] } {
                    assert!(app.build_palette_commands().iter().any(|(_, says, _)| says.contains(name)), "{at}: {name}");
                }
            }
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

/// Every action the pages Original draws can send. The new pages have to be able to send them too.
#[test]
fn the_new_pages_can_do_all_that_the_old_ones_can() {
    let between = |code: &'static str, from: &str, to: &str| {
        let code = &code[code.find(from).unwrap()..];
        &code[..code.find(to).unwrap()]
    };
    let notes = include_str!("../ui/scratchpad_tasks.rs");
    let said = include_str!("../ui/meetings_history.rs");
    let new = [include_str!("../ui/scratchpad_tasks/page.rs"), include_str!("../ui/meetings_history/said.rs")].concat();
    let new = look_meet_tests::actions_in(&new);
    for old in [between(notes, "pub fn render_scratchpad(", "#[cfg(test)]"), between(said, "pub fn render_history(", "fn format_segment_ts(")] {
        let missing: Vec<_> = look_meet_tests::actions_in(old).into_iter().filter(|a| !new.contains(a)).collect();
        assert!(missing.is_empty(), "the new Keep pages can't do {missing:?}");
    }
}
