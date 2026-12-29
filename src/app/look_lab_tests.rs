//! Prompt Lab as drawn for the two redesigns: every feature Original has is there, nothing is typed
//! into a prompt you can't see, and nothing overlaps.
use super::look_home_tests::{Seen, Stage, LOOKS, WINDOWS};
use super::*;
use crate::look_style::{Look, LookPages};
use crate::theme::LayoutId;
use crate::ui::dictate_lab::{LAB_ANNOTATION_DRAFT_ID, LAB_DRAFT_ID, LAB_FLOATING_ANNOTATION_ID, LAB_SAMPLE_PROMPT};
use crate::ui::{ArchivedDraftItem, FeatureWindow, LabAssessmentView, LabUndoRecord};
use eframe::egui::text::{CCursor, CCursorRange};
use eframe::egui::{Key, Modifiers};

const PROMPT: &str = "Update the Settings page so new people can find their hotkey.";
/// Folders as this computer writes them. A Mac doesn't split a folder's name at a backslash.
const SITE: &str = if cfg!(windows) { r"C:\code\website" } else { "/Users/me/code/website" };
const TOOLS: &str = if cfg!(windows) { r"C:\code\tools" } else { "/Users/me/code/tools" };
const HELP: [&str; 2] = ["Say how you'll know it worked", "Say which files may change"];

fn assessment(score: f32) -> LabAssessmentView {
    LabAssessmentView {
        score: Some(score),
        prev_score: Some(4.0),
        summary: "Clear task. It needs an easy way to tell when it is done.".into(),
        gaps: HELP.map(str::to_owned).to_vec(),
        gap_tiers: vec!["meaningful".into(), "minor".into()],
        criteria: vec![("task".into(), 4.0), ("success_criteria".into(), 2.0)],
        by: "Built-in AI".into(),
        evaluated_rev: Some(3),
        ready_as_written: false,
        ceiling_reason: None,
    }
}

/// A prompt on its third version that was just checked, with something in every part of the library.
fn fill(app: &mut DraftrApp) {
    let lab = &mut app.lab_ui;
    *lab = Default::default();
    lab.draft = PROMPT.into();
    lab.prev_draft = Some("Make the Settings page better.".into());
    lab.saved_note = "Saved locally".into();
    lab.revisions = (0..3).map(|i| (i, format!("v{} · edit", i + 1))).collect();
    lab.current_rev = 2;
    lab.assessment = Some(assessment(6.0));
    lab.selected_gaps = std::iter::once(0).collect();
    lab.archived = vec![ArchivedDraftItem { id: "old-1".into(), label: "Yesterday, 4:10 PM".into(), text: "Write release notes.".into() }];
}

fn lab(label: &str) -> (std::path::PathBuf, DraftrApp) {
    let path = close_policy_tests::test_profile(label);
    let mut app = close_policy_tests::make_test_app(&path);
    app.runtime.retained = vec![("A rescued rewrite.".into(), "You cancelled this rewrite".into())];
    app.runtime.sync_retained_ids();
    app.favorites = vec![Favorite { name: "Stand-up".into(), text: "Summarize the stand-up.".into(), uses: 3, ..Default::default() }];
    app.settings.lab_recent_folders = vec![SITE.into()];
    app.settings.vibe_coding_roots = vec![TOOLS.into()];
    fill(&mut app);
    (path, app)
}

fn windows() -> impl Iterator<Item = (LayoutId, bool, f32, f32)> {
    WINDOWS.into_iter().filter(|w| !w.1)
}

fn preview() -> crate::project_context::ProjectContextPreview {
    crate::project_context::ProjectContextPreview {
        project_name: "website".into(),
        files_count: 12,
        stack_tags: vec!["HTML".into()],
        commands: vec!["npm test".into()],
        matched_files: vec!["settings.js".into()],
        budget_label: "Built-in AI on this PC".into(),
        preview_body: "Main files: index.html, settings.js".into(),
        ..Default::default()
    }
}

#[test]
fn the_comparison_keeps_its_words_together() {
    let (path, mut app) = lab("look-lab-comparison");
    let long = "Connect to the television with `adb connect` and stop if it does not answer.\nInstall the tools first with `winget install Google.PlatformTools`, then ask me before each batch.";
    for look in LOOKS {
        for window in windows() {
            fill(&mut app);
            (app.lab_ui.draft, app.lab_ui.prev_draft) = (format!("{long}\nTell me what changed."), Some(long.into()));
            app.lab_ui.show_diff = true;
            let stage = Stage::at(&mut app, look, window, Page::Lab);
            let seen = stage.run(&mut app, vec![]);
            assert!(seen.says("Before") && seen.says("After"), "{look:?} {window:?}");
            seen.assert_tidy(&format!("{look:?} {window:?}"));
        }
    }
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn every_prompt_lab_feature_is_still_in_reach() {
    let (path, mut app) = lab("look-lab-features");
    for look in LOOKS {
        for window in windows() {
            let at = format!("{look:?} {window:?}");
            fill(&mut app);
            let stage = Stage::at(&mut app, look, window, Page::Lab);
            for anchor in ["writing.tabs", "lab.engineer", "lab.more", "lab.models", "lab.project", "lab.draft", "lab.editor"] {
                assert!(app.tour_registry.rect_of(anchor).is_some(), "{at}: the tour can't find {anchor}");
            }
            let expect = |app: &mut DraftrApp, name: &str, right: &dyn Fn(&UiAction) -> bool| {
                let does = stage.click(app, name);
                assert!(does.iter().any(right), "{at}: {name} did not do its job");
            };
            expect(&mut app, "Rewrite", &|a| matches!(a, UiAction::GoPage(Page::Transforms)));
            expect(&mut app, "New prompt", &|a| matches!(a, UiAction::LabNewDraft));
            expect(&mut app, "Version 1", &|a| matches!(a, UiAction::LabSelectRevision(0)));
            expect(&mut app, "Copy the prompt", &|a| matches!(a, UiAction::CopyText(t, _) if t == PROMPT));
            expect(&mut app, "Check score", &|a| matches!(a, UiAction::LabScoreDraft));
            expect(&mut app, "Rewrite from scratch", &|a| matches!(a, UiAction::LabRewriteScratch));
            expect(&mut app, "Paste into last app", &|a| matches!(a, UiAction::LabPasteDraft));
            expect(&mut app, "Prompt Lab options", &|a| matches!(a, UiAction::OpenFeatureOptions { window: FeatureWindow::PromptLab, .. }));

            // Before and after, then back to the box.
            stage.click(&mut app, "Compare with version 2");
            let seen = stage.run(&mut app, vec![]);
            assert!(seen.says("Before") && seen.says("Make the Settings page better."), "{at}");
            stage.click(&mut app, "Hide the comparison");
            assert!(!app.lab_ui.show_diff, "{at}");

            stage.click(&mut app, "See why");
            let seen = stage.run(&mut app, vec![]);
            assert!(seen.says("Success criteria") && seen.says("Built-in AI"), "{at}");
            stage.click(&mut app, "Hide the reasons");
            assert!(!app.lab_ui.score_breakdown_pinned, "{at}");

            // Pick what to improve, add your own note, and send both.
            let does = stage.click(&mut app, HELP[1]);
            assert!(app.lab_ui.selected_gaps.contains(&1) && does.iter().any(|a| matches!(a, UiAction::LabPreviewInputsChanged)), "{at}");
            app.lab_ui.annotation_draft = "Keep it short".into();
            stage.click(&mut app, "Add note");
            assert_eq!(app.lab_ui.custom_annotations, ["Keep it short"], "{at}");
            expect(&mut app, "Improve with checked", &|a| matches!(a, UiAction::LabEngineer { selected_gaps, note } if selected_gaps.len() == 2 && note == "Keep it short"));
            stage.click(&mut app, "Remove note");
            assert!(app.lab_ui.custom_annotations.is_empty(), "{at}");

            stage.click(&mut app, "Save to library");
            app.lab_ui.save_fav_name = "Settings".into();
            expect(&mut app, "Save prompt", &|a| matches!(a, UiAction::LabSaveFavorite(name) if name == "Settings"));
            app.lab_ui.save_fav_open = false;

            stage.click(&mut app, "Models");
            assert!(app.lab_ui.show_models_popover, "{at}");
            assert!(stage.run(&mut app, vec![]).says("Checking"), "{at}: both AIs can be picked");
            app.lab_ui.show_models_popover = false;

            // Empty page: a sample to try.
            app.lab_ui = Default::default();
            let does = stage.click(&mut app, "Try a sample");
            assert!(does.iter().any(|a| matches!(a, UiAction::LabDraftChanged(t) if t == LAB_SAMPLE_PROMPT)), "{at}");

            fill(&mut app);
            app.lab_ui.busy_label = "Running refine".into();
            assert!(stage.run(&mut app, vec![]).says("Running refine"), "{at}");
            expect(&mut app, "Cancel", &|a| matches!(a, UiAction::LabCancel));
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn the_library_holds_saved_older_and_recovered_prompts() {
    let (path, mut app) = lab("look-lab-library");
    for look in LOOKS {
        for window in windows() {
            let at = format!("{look:?} {window:?}");
            fill(&mut app);
            let stage = Stage::at(&mut app, look, window, Page::Lab);
            type Check<'a> = &'a dyn Fn(&UiAction) -> bool;
            let steps: [(&str, Check<'_>); 9] = [
                ("Open Stand-up", &|a| matches!(a, UiAction::LabLoadFavorite(0))),
                ("Copy Stand-up", &|a| matches!(a, UiAction::CopyText(t, _) if t == "Summarize the stand-up.")),
                ("Delete Stand-up", &|a| matches!(a, UiAction::LabDeleteFavorite(0))),
                ("Restore Yesterday", &|a| matches!(a, UiAction::LabRestoreArchived(id) if id == "old-1")),
                ("Copy Yesterday", &|a| matches!(a, UiAction::CopyText(t, _) if t == "Write release notes.")),
                ("Delete Yesterday", &|a| matches!(a, UiAction::LabDeleteArchived(id) if id == "old-1")),
                ("Open recovered rewrite 1", &|a| matches!(a, UiAction::LabLoadRetained(0))),
                ("Copy recovered rewrite 1", &|a| matches!(a, UiAction::CopyText(t, _) if t == "A rescued rewrite.")),
                ("Remove recovered rewrite 1", &|a| matches!(a, UiAction::DismissRetained(0))),
            ];
            for (name, right) in steps {
                (app.lab_ui.show_library, app.lab_ui.show_archived, app.lab_ui.show_recovery) = (false, false, false);
                stage.click(&mut app, "Library");
                let does = stage.click(&mut app, name);
                assert!(does.iter().any(right), "{at}: {name} did not do its job");
            }
            for anchor in ["writing.tabs", "lab.more", "lab.models", "lab.engineer", "lab.draft", "lab.project"] {
                assert!(app.tour_registry.rect_of(anchor).is_some(), "{at}: the tour can't find {anchor} in the library");
            }
            app.lab_ui.last_undo = Some(LabUndoRecord::DeletedArchived { title: "Notes".into(), draft_json: String::new() });
            assert!(stage.click(&mut app, "Undo").iter().any(|a| matches!(a, UiAction::LabUndo)), "{at}");
            assert!(stage.click(&mut app, "Dismiss").iter().any(|a| matches!(a, UiAction::LabDismissUndo)), "{at}");
            app.lab_ui.last_undo = None;
            app.lab_ui.last_removed_favorite = Some((0, app.favorites[0].clone()));
            assert!(stage.click(&mut app, "Undo").iter().any(|a| matches!(a, UiAction::LabUndoDeleteFavorite)), "{at}");
            stage.click(&mut app, "Back to your prompt");
            assert!(stage.run(&mut app, vec![]).says("Make a prompt clearer"), "{at}");
        }
    }
    // Words that could not be saved are the ones to look at first, and the page says so.
    fill(&mut app);
    (app.lab_ui.show_recovery, app.lab_ui.unsaved_recovery) = (true, true);
    app.lab_ui.error = Some("Could not save the draft".into());
    let stage = Stage::at(&mut app, Look::Line, WINDOWS[1], Page::Lab);
    let seen = stage.run(&mut app, vec![]);
    let y = |words: &str| seen.texts.iter().find(|(t, _)| t.contains(words)).unwrap_or_else(|| panic!("{words} is there")).1.top();
    assert!(y("A rescued rewrite.") < y("Stand-up"));
    assert!(seen.says("Could not save the draft") && seen.says("Copy before"));
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn a_project_folder_shows_what_is_shared_before_anything_is_sent() {
    let (path, mut app) = lab("look-lab-project");
    for look in LOOKS {
        for window in windows() {
            let at = format!("{look:?} {window:?}");
            fill(&mut app);
            let stage = Stage::at(&mut app, look, window, Page::Lab);
            stage.click(&mut app, "Add project folder");
            assert!(app.lab_ui.show_project_popover, "{at}");
            let expect = |app: &mut DraftrApp, name: &str, right: &dyn Fn(&UiAction) -> bool| {
                let does = stage.click(app, name);
                assert!(does.iter().any(right), "{at}: {name} did not do its job");
            };
            expect(&mut app, "Choose a folder", &|a| matches!(a, UiAction::LabBrowseProjectFolder));
            expect(&mut app, "Use website", &|a| matches!(a, UiAction::LabSetProjectFolder(Some(f)) if f == SITE));
            expect(&mut app, "Use tools", &|a| matches!(a, UiAction::LabSetProjectFolder(Some(f)) if f == TOOLS));
            expect(&mut app, "Clear recent folders", &|a| matches!(a, UiAction::LabClearRecentFolders));
            app.lab_ui.project_path_input = r"D:\work".into();
            expect(&mut app, "Use this path", &|a| matches!(a, UiAction::LabSetProjectFolder(Some(f)) if f == r"D:\work"));

            (app.lab_ui.project_folder, app.lab_ui.project_preview) = (Some(SITE.into()), Some(preview()));
            let seen = stage.run(&mut app, vec![]);
            let all: String = seen.texts.iter().map(|t| t.0.trim()).collect::<Vec<_>>().join(" ");
            for words in ["Sent to Built-in AI on this PC", ".env/key files skipped", "settings.js", "npm test"] {
                assert!(all.contains(words), "{at}: {words} is missing from {all}");
            }
            expect(&mut app, "Refresh", &|a| matches!(a, UiAction::LabRefreshProjectFolder));
            expect(&mut app, "Show what is shared", &|a| matches!(a, UiAction::LabToggleProjectContextPreview));
            app.lab_ui.show_project_context_preview = true;
            assert!(stage.run(&mut app, vec![]).says("Main files: index.html"), "{at}");
            expect(&mut app, "Stop using it", &|a| matches!(a, UiAction::LabSetProjectFolder(None)));
            stage.click(&mut app, "Back to your prompt");
            let seen = stage.run(&mut app, vec![]);
            assert!(seen.says("Project: website"), "{at}");
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn a_note_can_be_pinned_on_highlighted_words() {
    let (path, mut app) = lab("look-lab-note");
    for look in LOOKS {
        fill(&mut app);
        let stage = Stage::at(&mut app, look, WINDOWS[1], Page::Lab);
        let id = egui::Id::new(LAB_DRAFT_ID);
        stage.ctx.memory_mut(|m| m.request_focus(id));
        stage.run(&mut app, vec![]);
        let mut state = egui::TextEdit::load_state(&stage.ctx, id).unwrap_or_default();
        state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(11), CCursor::new(24))));
        state.store(&stage.ctx, id);
        stage.run(&mut app, vec![]);
        // Pressing the button takes the cursor out of the box, and the highlight must survive that.
        stage.click(&mut app, "Note on highlighted words");
        let quote = app.lab_ui.floating_annotation.as_ref().map(|f| f.quote.clone());
        assert_eq!(quote.as_deref(), Some("Settings page"), "{look:?}");
        stage.run(&mut app, vec![]);
        assert!(stage.ctx.memory(|m| m.has_focus(egui::Id::new(LAB_FLOATING_ANNOTATION_ID))), "{look:?}: ready to type or talk");
        app.lab_ui.floating_annotation.as_mut().unwrap().note = "Say which part".into();
        let does = stage.click(&mut app, "Pin note");
        assert_eq!(app.lab_ui.custom_annotations, ["On \"Settings page\": Say which part"], "{look:?}");
        assert!(does.iter().any(|a| matches!(a, UiAction::LabPreviewInputsChanged)), "{look:?}");
        assert!(app.lab_ui.floating_annotation.is_none() && app.lab_ui.draft_selection.is_none(), "{look:?}");
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

/// Ctrl+Enter on a prompt with nothing left to do, or Ctrl+Shift+Enter on an empty one. Each answers
/// with a short message and starts nothing.
fn press_enter(stage: &Stage, app: &mut DraftrApp, draft: &str) -> Option<String> {
    app.lab_ui.draft = draft.into();
    app.lab_ui.selected_gaps.clear();
    app.toast = None;
    let modifiers = if draft.is_empty() { Modifiers::COMMAND | Modifiers::SHIFT } else { Modifiers::COMMAND };
    let key = egui::Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers };
    let _ = stage.ctx.run(egui::RawInput { modifiers, events: vec![key], ..Default::default() }, |ctx| app.shortcuts(ctx));
    app.toast.take().map(|t| t.0)
}

#[test]
fn an_older_version_waits_until_the_running_job_is_done() {
    let (path, mut app) = lab("look-lab-busy-versions");
    for look in LOOKS {
        for busy in [false, true] {
            fill(&mut app);
            app.lab_ui.busy_label = if busy { "Improving your prompt".into() } else { String::new() };
            let stage = Stage::at(&mut app, look, WINDOWS[1], Page::Lab);
            let picks = stage.click(&mut app, "Version 1").iter().any(|a| matches!(a, UiAction::LabSelectRevision(0)));
            assert_eq!(picks, !busy, "{look:?}: changing version stops a job that may have been paid for");
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn long_words_in_the_library_can_be_read_in_full() {
    let (path, mut app) = lab("look-lab-read-all");
    let long = |end: &str| format!("{} {end}", "Say what may change. ".repeat(40));
    app.runtime.retained = vec![(long("RECOVEREDEND"), "You cancelled this rewrite".into())];
    app.runtime.sync_retained_ids();
    app.favorites[0].text = long("SAVEDEND");
    for look in LOOKS {
        fill(&mut app);
        app.lab_ui.archived[0].text = long("OLDEREND");
        app.lab_ui.show_library = true;
        let stage = Stage::at(&mut app, look, WINDOWS[1], Page::Lab);
        for (name, end) in [("Stand-up", "SAVEDEND"), ("Yesterday, 4:10 PM", "OLDEREND"), ("recovered rewrite 1", "RECOVEREDEND")] {
            assert!(!stage.run(&mut app, vec![]).says(end), "{look:?}");
            stage.click(&mut app, &format!("Read all of {name}"));
            let seen = stage.run(&mut app, vec![]);
            assert!(seen.says(end), "{look:?}: {name}");
            seen.assert_tidy(&format!("{look:?} {name}"));
            stage.click(&mut app, &format!("Show less of {name}"));
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn the_page_says_how_the_project_folder_is_doing() {
    let (path, mut app) = lab("look-lab-folder-state");
    for look in LOOKS {
        fill(&mut app);
        app.lab_ui.project_folder = Some(SITE.into());
        app.lab_ui.project_scanning = true;
        let stage = Stage::at(&mut app, look, WINDOWS[1], Page::Lab);
        assert!(stage.run(&mut app, vec![]).says("Reading the folder"), "{look:?}");
        (app.lab_ui.project_scanning, app.lab_ui.project_error) = (false, Some("That folder could not be opened.".into()));
        assert!(stage.run(&mut app, vec![]).says("That folder could not be opened."), "{look:?}");
        (app.lab_ui.project_error, app.lab_ui.project_preview) = (None, Some(preview()));
        assert!(stage.run(&mut app, vec![]).says("website, 12 files"), "{look:?}");
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn an_open_note_stays_in_sight_over_the_library() {
    let (path, mut app) = lab("look-lab-note-library");
    app.lab_ui.draft_selection = Some((11, 24, "Settings page".into()));
    let stage = Stage::at(&mut app, Look::CommandDeck, WINDOWS[1], Page::Lab);
    stage.click(&mut app, "Note on highlighted words");
    app.lab_ui.floating_annotation.as_mut().unwrap().note = "Say which part".into();
    app.lab_ui.show_library = true;
    stage.run(&mut app, vec![]);
    let seen = stage.run(&mut app, vec![]);
    assert!(seen.named.iter().any(|(n, _)| n == "Pin note"), "words said now go into it");
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn a_message_takes_the_same_room_in_the_page_and_in_the_bar() {
    let (path, mut app) = lab("look-lab-bar-width");
    for words in 8..34 {
        let rows = [0, 9].map(|gaps| {
            fill(&mut app);
            app.lab_ui.error = Some(format!("Error {}", vec!["word"; words].join(" ")));
            app.lab_ui.assessment.as_mut().unwrap().gaps = (0..gaps).map(|i| format!("Suggestion number {i}")).collect();
            let mut stage = Stage::at(&mut app, Look::Line, WINDOWS[2], Page::Lab);
            // Room to spare, then far too little, so the message is drawn in each place.
            stage.size.y = if gaps == 0 { 1700.0 } else { 560.0 };
            for _ in 0..4 {
                stage.run(&mut app, vec![]);
            }
            let seen = stage.run(&mut app, vec![]);
            seen.texts.iter().filter(|(t, _)| t.starts_with("Error word") || t.starts_with("word")).count()
        });
        assert!(rows[0] > 0 && rows[0] == rows[1], "{words} words take {rows:?} lines, so the bar would come and go");
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn nothing_reaches_a_prompt_you_cannot_see() {
    let (path, mut app) = lab("look-lab-hidden");
    let stage = Stage::at(&mut app, Look::CommandDeck, WINDOWS[1], Page::Lab);
    assert!(app.is_lab_draft_dictation_target(), "on its page, talking adds to the prompt");
    for open in [|l: &mut LabUiState| l.show_library = true, |l: &mut LabUiState| l.show_archived = true, |l: &mut LabUiState| l.show_recovery = true, |l: &mut LabUiState| l.show_project_popover = true] {
        fill(&mut app);
        open(&mut app.lab_ui);
        stage.run(&mut app, vec![]);
        assert!(!app.is_lab_draft_dictation_target());
        assert!(app.lab_draft_hidden(), "so Ctrl+Enter and paste wait too");
        for draft in [PROMPT, ""] {
            assert_eq!(press_enter(&stage, &mut app, draft), None);
        }
    }
    // The same keys on the prompt itself, so silence above means the keys were stopped.
    fill(&mut app);
    assert!(press_enter(&stage, &mut app, PROMPT).is_some_and(|said| said.contains("add a note")));
    assert!(press_enter(&stage, &mut app, "").is_some_and(|said| said.contains("empty")));
    // Classic keeps the prompt on screen next to its library.
    fill(&mut app);
    app.lab_ui.show_library = true;
    app.settings.look_pages = LookPages::Classic;
    assert!(app.is_lab_draft_dictation_target() && !app.lab_draft_hidden());
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn command_deck_prompt_lab_text_never_runs_into_other_text_or_off_the_window() {
    assert_all_states_are_tidy(Look::CommandDeck, "look-lab-overlap-deck");
}

#[test]
fn line_prompt_lab_text_never_runs_into_other_text_or_off_the_window() {
    assert_all_states_are_tidy(Look::Line, "look-lab-overlap-line");
}

fn assert_all_states_are_tidy(look: Look, label: &str) {
    let (path, mut app) = lab(label);
    app.settings.lab_recent_folders = vec![r"C:\Users\someone\Documents\Projects\a-rather-long-folder-name-for-a-website".into()];
    let long = "Say exactly which files, settings and pages may change, and which ones must stay the way they are now, so nothing else is touched by accident.";
    for window in windows() {
        for state in ["empty", "not scored", "scored", "why", "edited", "ready", "versions", "compare", "highlight", "notes", "saving", "busy", "failed", "kept", "library", "empty library", "folder", "shared", "reading"] {
            let at = format!("{look:?} {window:?} {state}");
            fill(&mut app);
            let lab = &mut app.lab_ui;
            match state {
                "empty" | "empty library" => *lab = Default::default(),
                "not scored" => lab.assessment = None,
                "scored" => lab.assessment.as_mut().unwrap().gaps.push(long.into()),
                "why" => {
                    lab.score_breakdown_pinned = true;
                    lab.assessment.as_mut().unwrap().ceiling_reason = Some(long.into());
                }
                "edited" => lab.assessment_stale = true,
                "ready" => lab.assessment = Some(LabAssessmentView { gaps: vec![], gap_tiers: vec![], ready_as_written: true, ..assessment(9.5) }),
                "versions" => lab.revisions = (0..24).map(|i| (i, format!("v{} · edit (6/10)", i + 1))).collect(),
                "compare" => lab.show_diff = true,
                "highlight" => lab.draft_selection = Some((11, 24, "Settings page".into())),
                "notes" => lab.custom_annotations = vec![long.into(), "Short".into()],
                "saving" => lab.save_fav_open = true,
                "busy" => lab.busy_label = "Checking your prompt against the project you added".into(),
                "failed" => lab.error = Some("The local AI is not running. Open Settings, then Voice & AI, and start it. Your prompt is still here.".into()),
                "kept" => (lab.status_note, lab.status_kind, lab.status_retained) = ("The rewrite left out a detail, so your prompt was kept.".into(), "rejected".into(), true),
                "folder" => (lab.show_project_popover, lab.project_error) = (true, Some("That folder could not be opened.".into())),
                "shared" => {
                    (lab.show_project_popover, lab.show_project_context_preview) = (true, true);
                    (lab.project_folder, lab.project_preview) = (Some(SITE.into()), Some(preview()));
                }
                "reading" => (lab.project_folder, lab.project_scanning) = (Some(SITE.into()), true),
                _ => {}
            }
            app.lab_ui.show_library = state.ends_with("library");
            let stage = Stage::at(&mut app, look, window, Page::Lab);
            let seen = stage.run(&mut app, vec![]);
            assert!(seen.texts.len() > 10, "{at}: only {} texts", seen.texts.len());
            assert!(state != "highlight" || seen.says("Note on highlighted words"), "{at}");
            seen.assert_tidy(&at);
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

fn bottom(seen: &Seen, name: &str) -> f32 {
    seen.named.iter().find(|(n, _)| n.starts_with(name)).unwrap_or_else(|| panic!("{name} is on the page")).1.bottom()
}

#[test]
fn improve_stays_on_screen_however_long_the_list_is() {
    let (path, mut app) = lab("look-lab-fold");
    for look in LOOKS {
        for (window, dock) in [(WINDOWS[5], 56.0), (WINDOWS[1], 0.0), (WINDOWS[2], 0.0)] {
            let long = [PROMPT; 60].join("\n\n");
            let warnings = |n| vec!["Your notes could not be saved. Check that the disk is not full.".to_owned(); n];
            for (gaps, draft, warnings) in (0..4).map(|n| (n, PROMPT.to_owned(), warnings(n))).chain([(9, PROMPT.to_owned(), vec![]), (9, long, warnings(1))]) {
                let at = format!("{look:?} {window:?} with {gaps} suggestions and {} warnings", warnings.len());
                fill(&mut app);
                app.lab_ui.draft = draft;
                app.lab_ui.assessment.as_mut().unwrap().gaps = (0..gaps).map(|i| format!("Suggestion number {i}")).collect();
                let mut stage = Stage::at(&mut app, look, window, Page::Lab);
                stage.size.y = window.3;
                app.storage_warnings = warnings.clone();
                for _ in 0..4 {
                    stage.run(&mut app, vec![]);
                }
                let places: Vec<f32> = (0..4).map(|_| bottom(&stage.run(&mut app, vec![]), "Improve")).collect();
                assert!(places.iter().all(|y| *y <= window.3 - dock), "{at}: Improve ends at {places:?}");
                assert!(places.iter().all(|y| *y == places[0]), "{at}: Improve jumps between {places:?}");
                let seen = stage.run(&mut app, vec![]);
                assert_eq!(seen.named.iter().filter(|(n, _)| n.starts_with("Improve")).count(), 1, "{at}: said once");
            }
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn notes_and_prompts_can_be_dictated_and_both_names_are_found() {
    let (path, mut app) = lab("look-lab-names");
    let stage = Stage::at(&mut app, Look::Line, WINDOWS[1], Page::Lab);
    stage.ctx.memory_mut(|m| m.request_focus(egui::Id::new(LAB_ANNOTATION_DRAFT_ID)));
    stage.run(&mut app, vec![]);
    app.update_focused_draftr_field(&stage.ctx);
    assert!(matches!(app.focused_draftr_field, FocusedDraftrField::LabAnnotationNote));
    let names: Vec<String> = app.build_palette_commands().into_iter().map(|c| c.1).collect();
    assert!(names.iter().any(|n| n.contains("Make a prompt clearer") && n.contains("Prompt Lab")), "{names:?}");
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn classic_and_original_keep_the_prompt_lab_they_had() {
    let (path, mut app) = lab("look-lab-classic");
    for look in Look::ALL {
        app.settings.look_pages = LookPages::Classic;
        fill(&mut app);
        let stage = Stage::at(&mut app, look, WINDOWS[1], Page::Lab);
        let seen = stage.run(&mut app, vec![]);
        assert!(seen.says("Annotations") && seen.says("New draft") && !seen.says("Make a prompt clearer"), "{look:?}");
        app.settings.look_pages = LookPages::New;
        let seen = stage.run(&mut app, vec![]);
        assert_eq!(seen.says("Make a prompt clearer"), look != Look::Original, "{look:?}");
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}
