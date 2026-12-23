//! Rewrite as drawn for the two redesigns: every feature Original has is there, a change touches
//! only what it says it will, and nothing overlaps.
use super::look_home_tests::{Seen, Stage, LOOKS, WINDOWS};
use super::*;
use crate::engine::TransformRunState;
use crate::look_style::{Look, LookPages};
use crate::theme::LayoutId;
use crate::transforms::{TransformResult, TransformTier};
use crate::ui::transform_editor::{EditTarget, Rewrite, INSTRUCTION, RECIPE_PROMPT};
use crate::ui::{FeatureWindow, TRANSFORMS_INPUT_ID};
use eframe::egui::text::{CCursor, CCursorRange};

const DRAFT: &str = "Hey team, so basically I was thinking that we should maybe move the launch to Thursday because the docs aren't really done yet.";

fn writing(label: &str) -> (std::path::PathBuf, DraftrApp) {
    let path = close_policy_tests::test_profile(label);
    let mut app = close_policy_tests::make_test_app(&path);
    app.transforms_ui.input_text = DRAFT.into();
    (path, app)
}

fn windows() -> impl Iterator<Item = (LayoutId, bool, f32, f32)> {
    WINDOWS.into_iter().filter(|w| !w.1)
}

/// Highlights these words, like dragging over them, and then clicks away.
fn highlight(stage: &Stage, app: &DraftrApp, words: &str) {
    let text = &app.transforms_ui.input_text;
    let from = text[..text.find(words).unwrap()].chars().count();
    let id = egui::Id::new(TRANSFORMS_INPUT_ID);
    let mut state = egui::TextEdit::load_state(&stage.ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(from), CCursor::new(from + words.chars().count()))));
    state.store(&stage.ctx, id);
}

/// Where words said right now would go.
fn field(app: &mut DraftrApp, stage: &Stage) -> FocusedDraftrField {
    app.update_focused_draftr_field(&stage.ctx);
    app.focused_draftr_field.clone()
}

fn target(actions: &[UiAction]) -> Option<(&EditTarget, &Rewrite)> {
    actions.iter().find_map(|a| match a {
        UiAction::TransformRewrite { target, rewrite } => Some((target, rewrite)),
        _ => None,
    })
}

/// Runs a change from click to result without an AI.
fn finish(stage: &Stage, app: &mut DraftrApp, target: EditTarget, output: &str) {
    let input = target.draft[target.range.clone()].to_owned();
    app.transforms_ui.editor.start(target, 7, "Polish");
    stage.run(app, vec![]);
    let result = TransformResult { output: output.into(), tier: TransformTier::Tier1Llm, note: None };
    let run = TransformRunState { version: 7, input, result: Some(Ok(result)), ..Default::default() };
    app.transforms_ui.editor.complete(&stage.ctx, &mut app.transforms_ui.input_text, &run, false);
}

#[test]
fn every_rewrite_feature_is_still_in_reach() {
    let (path, mut app) = writing("look-write-features");
    app.runtime.retained.push(("An older draft.".into(), "Replaced".into()));
    app.runtime.sync_retained_ids();
    for look in LOOKS {
        for window in windows() {
            let at = format!("{look:?} {window:?}");
            app.transforms_ui.previous_draft = app.runtime.retained_ids.last().copied();
            app.transforms_ui.input_text = DRAFT.into();
            app.transforms_ui.editor.replace_draft();
            let stage = Stage::at(&mut app, look, window, Page::Transforms);
            let mut expect = |app: &mut DraftrApp, name: &str, right: &dyn Fn(&UiAction) -> bool| {
                let does = stage.click(app, name);
                assert!(does.iter().any(right), "{at}: {name} did not do its job");
            };
            expect(&mut app, "Rewrite options", &|a| matches!(a, UiAction::OpenFeatureOptions { window: FeatureWindow::Rewrite, highlight: None, .. }));
            expect(&mut app, "Prompt Lab", &|a| matches!(a, UiAction::GoPage(Page::Lab)));
            expect(&mut app, "AI: ", &|a| matches!(a, UiAction::ToggleEnginePopover(FeatureWindow::Rewrite)));
            expect(&mut app, "Command Mode", &|a| matches!(a, UiAction::OpenFeatureOptions { highlight: Some("rewrite.command"), .. }));
            expect(&mut app, "Copy the whole draft", &|a| matches!(a, UiAction::CopyText(t, _) if t == DRAFT));
            expect(&mut app, "Back to my previous draft", &|a| matches!(a, UiAction::ReturnToDraft(_)));
            for starred in ["Polish & Clarify", "Prompt Engineer", "Make Concise"] {
                expect(&mut app, starred, &|a| matches!(a, UiAction::TransformRewrite { target, .. } if target.range == (0..DRAFT.len())));
            }
            app.transforms_ui.editor.instruction_text = "make it warmer".into();
            expect(&mut app, "Change it", &|a| matches!(a, UiAction::TransformRewrite { rewrite: Rewrite::Instruction(t), .. } if t == "make it warmer"));

            // After a change: use it, undo it, or take only the new words.
            finish(&stage, &mut app, EditTarget { draft: DRAFT.into(), range: 0..8 }, "Hi team");
            let changed = app.transforms_ui.input_text.clone();
            assert!(changed.starts_with("Hi team,") || changed.starts_with("Hi team"), "{at}: {changed}");
            expect(&mut app, "Paste into last app", &|a| matches!(a, UiAction::TransformPasteOutput(t) if *t == changed));
            expect(&mut app, "Send to Prompt Lab", &|a| matches!(a, UiAction::TransformSendToLab(t) if *t == changed));
            expect(&mut app, "Copy only what changed", &|a| matches!(a, UiAction::CopyText(t, _) if t == "Hi team"));
            stage.click(&mut app, "Undo rewrite");
            assert_eq!(app.transforms_ui.input_text, DRAFT, "{at}");

            // Clear, then the sample.
            stage.click(&mut app, "Clear the draft");
            assert_eq!(app.transforms_ui.input_text, "", "{at}");
            stage.click(&mut app, "Try a sample");
            assert_eq!(app.transforms_ui.input_text, crate::ui::transform_editor::SAMPLE, "{at}");

            for anchor in ["writing.tabs", "transforms.grid"] {
                assert!(app.tour_registry.rect_of(anchor).is_some(), "{at}: the tour can't find {anchor}");
            }
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn every_recipe_feature_is_still_in_reach() {
    let (path, mut app) = writing("look-write-recipes");
    let own = app.transforms.add_custom("Stand-up note", "", "Turn this into a short stand-up note.").unwrap().id.clone();
    app.transforms.add_auto_apply_app(&own, "Slack").unwrap();
    app.transforms.edit_recipe("make-concise", "Make Concise", "Shorter", "Cut it down.").unwrap();
    for look in LOOKS {
        for window in windows() {
            let at = format!("{look:?} {window:?}");
            app.transforms_ui.close_recipe_form();
            app.transforms_ui.editor.replace_draft();
            app.transforms_ui.last_deleted_recipe = None;
            let stage = Stage::at(&mut app, look, window, Page::Transforms);
            stage.click(&mut app, "All recipes");
            let seen = stage.run(&mut app, vec![]);
            let words: Vec<_> = seen.texts.iter().map(|t| t.0.trim()).collect();
            assert!(seen.says("Your recipes") && words.join(" ").contains("Runs by itself in Slack"), "{at}: {words:?}");
            for anchor in ["writing.tabs", "transforms.grid"] {
                assert!(app.tour_registry.rect_of(anchor).is_some(), "{at}: the tour can't find {anchor}");
            }
            let does = stage.click(&mut app, "Star Fix Grammar");
            assert!(does.iter().any(|a| matches!(a, UiAction::TransformToggleFavorite(id) if id == "fix-grammar")), "{at}");

            stage.click(&mut app, "Edit Stand-up note");
            assert_eq!(app.transforms_ui.editing_recipe.as_deref(), Some(own.as_str()), "{at}");
            app.transforms_ui.auto_apply_app_input = "Outlook".into();
            let does = stage.click(&mut app, "Add app");
            assert!(does.iter().any(|a| matches!(a, UiAction::TransformAddAutoApplyApp { app, .. } if app == "Outlook")), "{at}");
            let does = stage.click(&mut app, "Remove Slack");
            assert!(does.iter().any(|a| matches!(a, UiAction::TransformRemoveAutoApplyApp { app, .. } if app == "Slack")), "{at}");
            let does = stage.click(&mut app, "Save recipe");
            assert!(does.iter().any(|a| matches!(a, UiAction::TransformUpdateRecipe { id, .. } if *id == own)), "{at}");
            let does = stage.click(&mut app, "Delete recipe");
            assert!(does.iter().any(|a| matches!(a, UiAction::TransformDeleteCustom(id) if *id == own)), "{at}");
            assert!(!app.transforms_ui.recipe_form_open(), "{at}: the form of a deleted recipe closes");

            app.transforms_ui.last_deleted_recipe = app.transforms.get(&own).cloned();
            let does = stage.click(&mut app, "Undo");
            assert!(does.iter().any(|a| matches!(a, UiAction::TransformUndoDelete)), "{at}");
            let does = stage.click(&mut app, "Dismiss");
            assert!(does.iter().any(|a| matches!(a, UiAction::TransformDismissUndo)), "{at}");

            stage.click(&mut app, "Edit Make Concise");
            let does = stage.click(&mut app, "Reset wording");
            assert!(does.iter().any(|a| matches!(a, UiAction::TransformResetBuiltin(id) if id == "make-concise")), "{at}");

            stage.click(&mut app, "New recipe");
            (app.transforms_ui.custom_name, app.transforms_ui.custom_prompt) = ("Mine".into(), "Do it.".into());
            let does = stage.click(&mut app, "Save recipe");
            assert!(does.iter().any(|a| matches!(a, UiAction::TransformAddCustom { name, .. } if name == "Mine")), "{at}");
            // Words said into the instruction land there.
            stage.ctx.memory_mut(|m| m.request_focus(egui::Id::new(RECIPE_PROMPT)));
            stage.run(&mut app, vec![]);
            assert!(matches!(field(&mut app, &stage), FocusedDraftrField::TransformRecipePrompt(_)), "{at}");
            stage.click(&mut app, "Cancel");

            let does = stage.click(&mut app, "Use Make Concise");
            assert!(matches!(target(&does), Some((t, Rewrite::Recipe(id))) if t.range == (0..DRAFT.len()) && id == "make-concise"), "{at}");
            assert!(!app.transforms_ui.editor.manage_recipes, "{at}: back at the draft to see it happen");
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn a_change_touches_the_highlighted_words_or_the_whole_draft() {
    let (path, mut app) = writing("look-write-target");
    for look in LOOKS {
        app.transforms_ui.input_text = DRAFT.into();
        app.transforms_ui.editor.replace_draft();
        let stage = Stage::at(&mut app, look, WINDOWS[1], Page::Transforms);
        assert!(stage.run(&mut app, vec![]).says("Changes the whole draft."), "{look:?}");
        highlight(&stage, &app, "so basically I");
        assert!(stage.run(&mut app, vec![]).says("Changes only the 3 highlighted words."), "{look:?}");
        let from = DRAFT.find("so basically I").unwrap();
        let does = stage.click(&mut app, "Polish & Clarify");
        let (picked, _) = target(&does).expect("it starts");
        assert_eq!(picked.range, from..from + 14, "{look:?}");

        // The old highlight is gone afterwards, or the next change would hit whatever moved there.
        finish(&stage, &mut app, picked.clone(), "I");
        assert!(stage.run(&mut app, vec![]).says("Changes the whole draft."), "{look:?}");
        let does = stage.click(&mut app, "Make Concise");
        assert_eq!(target(&does).unwrap().0.range, 0..app.transforms_ui.input_text.len(), "{look:?}");

        // Undo puts the words back with the same highlight, so you can try another recipe on them.
        stage.click(&mut app, "Undo rewrite");
        assert_eq!(app.transforms_ui.input_text, DRAFT, "{look:?}");
        assert!(stage.run(&mut app, vec![]).says("3 highlighted words"), "{look:?}");
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn an_instruction_can_be_said_and_never_blocks_your_draft() {
    let (path, mut app) = writing("look-write-ask");
    let stage = Stage::at(&mut app, Look::Line, WINDOWS[1], Page::Transforms);
    stage.ctx.memory_mut(|m| m.request_focus(egui::Id::new(INSTRUCTION)));
    stage.run(&mut app, vec![]);
    assert!(matches!(field(&mut app, &stage), FocusedDraftrField::TransformInstruction(_)));
    app.transforms_ui.editor.instruction_text = "make it warmer".into();
    assert!(app.can_switch_rewrite_draft(), "the box is always there, so it can't hold a draft back");
    app.replace_rewrite_draft(&stage.ctx, "Another draft.".into(), "Replaced");
    assert_eq!(app.transforms_ui.editor.instruction_text, "make it warmer", "what you typed is not lost");

    // It empties once it worked, and stays when it did not.
    stage.run(&mut app, vec![]);
    let does = stage.click(&mut app, "Change it");
    let (picked, _) = target(&does).unwrap();
    let mut failed = TransformRunState { version: 7, input: "Another draft.".into(), result: Some(Err("No AI.".into())), ..Default::default() };
    app.transforms_ui.editor.start(picked.clone(), 7, "custom edit");
    app.transforms_ui.editor.complete(&stage.ctx, &mut app.transforms_ui.input_text, &failed, false);
    assert_eq!(app.transforms_ui.editor.instruction_text, "make it warmer");
    assert!(stage.run(&mut app, vec![]).says("No AI."), "and it says why");
    stage.click(&mut app, "Change it");
    failed.result = Some(Ok(TransformResult { output: "A lovely draft.".into(), tier: TransformTier::Tier1Llm, note: None }));
    app.transforms_ui.editor.start(picked.clone(), 7, "custom edit");
    app.transforms_ui.editor.complete(&stage.ctx, &mut app.transforms_ui.input_text, &failed, false);
    assert_eq!((app.transforms_ui.editor.instruction_text.as_str(), app.transforms_ui.input_text.as_str()), ("", "A lovely draft."));

    // Classic keeps its own rule: an open instruction belongs to one passage.
    app.settings.look_pages = LookPages::Classic;
    stage.run(&mut app, vec![]);
    assert_eq!(app.transforms_ui.editor.instruction_id(), None);
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn cancel_keeps_your_instruction_and_sample_waits_for_the_running_change() {
    let (path, mut app) = writing("look-write-cancel");
    for look in LOOKS {
        app.transforms_ui.input_text = DRAFT.into();
        app.transforms_ui.editor.replace_draft();
        app.transforms_ui.editor.instruction_text = "make it warmer".into();
        let stage = Stage::at(&mut app, look, WINDOWS[1], Page::Transforms);
        let does = stage.click(&mut app, "Change it");
        app.transforms_ui.editor.start(target(&does).unwrap().0.clone(), 6, "Your instruction");
        app.transforms_ui.editor.cancel_pending();
        let does = stage.click(&mut app, "Polish & Clarify");
        let recipe = target(&does).unwrap().0.clone();
        finish(&stage, &mut app, recipe.clone(), "Shall we move the launch to Thursday?");
        assert_eq!(app.transforms_ui.editor.instruction_text, "make it warmer", "{look:?}: it was never carried out");

        app.transforms_ui.editor.start(recipe, 8, "Polish");
        app.transforms_ui.input_text.clear();
        stage.click(&mut app, "Try a sample");
        assert!(app.transforms_ui.input_text.is_empty(), "{look:?}: the running change still has its Cancel");
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn rewrite_text_never_runs_into_other_text_or_off_the_window() {
    let (path, mut app) = writing("look-write-overlap");
    let long = app.transforms.add_custom("Weekly summary for the whole leadership team and everyone who asked", "", "Summarize it.").unwrap().id.clone();
    app.transforms.toggle_favorite(&long);
    for look in LOOKS {
        for window in windows() {
            for state in ["empty", "draft", "highlight", "rewriting", "done", "failed", "recipes", "new recipe", "edit recipe"] {
                let at = format!("{look:?} {window:?} {state}");
                app.transforms_ui.close_recipe_form();
                app.transforms_ui.input_text = if state == "empty" { String::new() } else { DRAFT.into() };
                app.transforms_ui.editor.replace_draft();
                app.transforms_ui.error = (state == "failed").then(|| "A recipe with this name already exists.".into());
                let stage = Stage::at(&mut app, look, window, Page::Transforms);
                let whole = EditTarget { draft: DRAFT.into(), range: 0..DRAFT.len() };
                match state {
                    "highlight" => highlight(&stage, &app, "so basically I"),
                    "rewriting" => app.transforms_ui.editor.start(whole, 7, "Polish"),
                    "done" => finish(&stage, &mut app, EditTarget { range: 0..8, ..whole }, "Hi team"),
                    "failed" => app.transforms_ui.editor.reject("The local AI is not running. Open Settings, then Voice & AI, and start it. Your words are still here."),
                    "recipes" => app.transforms_ui.editor.manage_recipes = true,
                    "new recipe" => {
                        app.transforms_ui.editor.manage_recipes = true;
                        app.transforms_ui.begin_create_custom();
                    }
                    "edit recipe" => {
                        app.transforms_ui.editor.manage_recipes = true;
                        let recipe = app.transforms.get(&long).cloned().unwrap();
                        app.transforms_ui.begin_edit_recipe(&recipe);
                        // A name longer than its box scrolls inside it.
                        app.transforms_ui.custom_name = "Weekly summary".into();
                    }
                    _ => {}
                }
                stage.run(&mut app, vec![]);
                let seen = stage.run(&mut app, vec![]);
                assert!(seen.texts.len() > 10, "{at}: only {} texts", seen.texts.len());
                seen.assert_tidy(&at);
            }
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

fn bottom(seen: &Seen, name: &str) -> f32 {
    seen.named.iter().find(|(n, _)| n.starts_with(name)).unwrap_or_else(|| panic!("{name} is on the page")).1.bottom()
}

#[test]
fn the_buttons_stay_on_screen_under_a_long_draft() {
    let (path, mut app) = writing("look-write-fold");
    app.transforms_ui.input_text = [DRAFT; 40].join("\n\n");
    app.storage_warnings = vec!["Your notes could not be saved. Check that the disk is not full.".into()];
    for look in LOOKS {
        for (window, dock) in [(WINDOWS[5], 56.0), (WINDOWS[1], 0.0)] {
            let mut stage = Stage::at(&mut app, look, window, Page::Transforms);
            stage.size.y = window.3;
            stage.run(&mut app, vec![]);
            let seen = stage.run(&mut app, vec![]);
            for name in ["Polish & Clarify", "Change it"] {
                let at = bottom(&seen, name);
                assert!(at <= window.3 - dock, "{look:?} {window:?}: {name} ends at {at}");
            }
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn the_text_box_ends_before_the_next_line() {
    let (path, mut app) = writing("look-write-box");
    app.lab_ui.draft = DRAFT.into();
    for look in LOOKS {
        for window in windows() {
            for (page, under, copy) in [(Page::Transforms, "Changes the whole", "Copy the whole draft"), (Page::Lab, "Highlight words to pin", "Copy")] {
                let at = format!("{look:?} {window:?} {page:?}");
                let mut stage = Stage::at(&mut app, look, window, page);
                stage.size.y = window.3;
                stage.run(&mut app, vec![]);
                let seen = stage.run(&mut app, vec![]);
                let line = |words: &str| seen.texts.iter().find(|(t, _)| t.starts_with(words)).unwrap_or_else(|| panic!("{at}: no {words:?}")).1;
                let (draft, under) = (line("Hey team"), line(under));
                let surface = app.palette().surface;
                let around: Vec<egui::Rect> = seen.boxes.iter().filter(|(r, fill)| *fill == surface && r.contains(draft.center())).map(|b| b.0).collect();
                assert!(!around.is_empty(), "{at}: the draft has no box");
                assert!(around.iter().all(|r| r.bottom() <= under.top()), "{at}: {under:?} is inside the box {around:?}");
                assert!(under.top() - around[0].bottom() < 24.0, "{at}: {under:?} is far below {around:?}");
                let copy = seen.named.iter().find(|(n, _)| n.starts_with(copy)).unwrap_or_else(|| panic!("{at}: no copy")).1;
                assert!((copy.center().y - under.center().y).abs() < 14.0, "{at}: copy {copy:?} is not level with {under:?}");
            }
        }
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

#[test]
fn both_names_are_on_the_page_and_in_search() {
    let (path, mut app) = writing("look-write-names");
    for look in LOOKS {
        let stage = Stage::at(&mut app, look, WINDOWS[1], Page::Transforms);
        let seen = stage.run(&mut app, vec![]);
        for name in ["Say it better", "Writing"] {
            assert_eq!(seen.texts.iter().filter(|(t, _)| t == name).count(), 1, "{look:?}: {name}");
        }
        for query in ["say it better", "rewrite text"] {
            assert!(app.build_palette_commands().iter().any(|(_, name, cmd)| matches!(cmd, PCmd::Go(Page::Transforms)) && finds(query, name)), "{look:?}: {query}");
        }
    }
    app.settings.look = Look::Original;
    assert!(!app.build_palette_commands().iter().any(|(_, name, _)| finds("say it better", name)), "Original has its own names");
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}

fn finds(query: &str, name: &str) -> bool {
    let name = name.to_lowercase();
    query.split(' ').all(|word| name.contains(word))
}

#[test]
fn classic_and_original_keep_the_page_they_had() {
    let (path, mut app) = writing("look-write-classic");
    for look in Look::ALL {
        app.settings.look_pages = LookPages::Classic;
        let stage = Stage::at(&mut app, look, WINDOWS[1], Page::Transforms);
        let seen = stage.run(&mut app, vec![]);
        assert!(seen.says("Select passage") && seen.says("Manage recipes"), "{look:?}");
        assert!(!seen.says("Say it better"), "{look:?}");
        // The choice changes nothing in Original.
        app.settings.look_pages = LookPages::New;
        let seen = stage.run(&mut app, vec![]);
        assert_eq!(seen.says("Say it better"), look != Look::Original, "{look:?}");
    }
    drop(app);
    close_policy_tests::remove_test_profile(&path);
}
