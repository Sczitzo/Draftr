//! Rewrite as drawn for Command deck and the Line: your words in one large box, your starred
//! recipes under it, and a line to say it your own way.
//!
//! Only the arrangement lives here. The box, its right-click tools, undo and what a rewrite may
//! replace are the same code Original uses.
use super::*;
use crate::app::Page;
use crate::ui::{
    feature_options,
    look_pages::{self as look, Kind, GAP},
    personalize::render_inline_error,
    FeatureWindow,
};

const TITLE: &str = "Say it better";
const PLAIN: &str = "Writing";

pub(crate) fn render_page(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut TransformsUiState, actions: &mut Vec<UiAction>) {
    let mut editor = std::mem::take(&mut state.editor);
    editor.always_ask = true;
    // One opened in the other design keeps its words, and now follows the highlight like any other.
    editor.instruction = None;
    editor.keys(&ui.ctx().clone(), state, actions);
    ui.spacing_mut().item_spacing.y = 0.0;
    if editor.manage_recipes && state.recipe_form_open() {
        recipe_form(ui, p, view, state, actions);
    } else if editor.manage_recipes {
        editor.recipes(ui, p, view, state, actions);
    } else {
        editor.write(ui, p, view, state, actions);
    }
    state.editor = editor;
}

/// The guided tour still finds its stops while a recipe panel is open.
fn track_panel(view: &UiView<'_>, head: &[egui::Response]) {
    if let Some(resp) = head.first() {
        view.tour_registry.track("writing.tabs", resp);
        view.tour_registry.track("transforms.grid", resp);
    }
}

impl TransformEditor {
    /// The highlighted words, or everything when nothing is highlighted.
    fn target(&self, ctx: &egui::Context, draft: &str) -> EditTarget {
        EditTarget { draft: draft.to_owned(), range: selection(ctx, draft).unwrap_or(0..draft.len()) }
    }

    fn write(&mut self, ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut TransformsUiState, actions: &mut Vec<UiAction>) {
        let ctx = ui.ctx().clone();
        let options = look::head(ui, p, TITLE, PLAIN, &[("Options", "Rewrite options (Ctrl+,)", Kind::Plain, true)]);
        if options[0].clicked() {
            actions.push(if view.feature_options_open == Some(FeatureWindow::Rewrite) {
                UiAction::CloseFeatureOptions
            } else {
                UiAction::OpenFeatureOptions { window: FeatureWindow::Rewrite, home_tab: None, highlight: None }
            });
        }
        ui.add_space(12.0);
        look::write_tabs(ui, p, view, Page::Transforms, actions);
        ui.add_space(14.0);

        let canvas = ui.clip_rect();
        let most = look::pad_room(ui, canvas.height());
        let style = BoxStyle::large(most, format!("Type here, or hold {} and talk.", view.hotkey_display));
        look::pad(ui, p, Id::new(EDITOR), most, |ui| self.draft_box(ui, p, view, &mut state.input_text, style, canvas, actions));
        self.under_the_box(ui, p, state, actions);
        ui.add_space(6.0);

        let busy = self.pending.is_some();
        let empty = state.input_text.trim().is_empty();
        let after = !busy && self.applied.as_ref().is_some_and(|edit| edit.after == state.input_text);
        if busy {
            if look::working(ui, p, "Rewriting") {
                actions.push(UiAction::TransformCancel);
            }
        } else {
            let why = if empty { "Write or paste something first" } else { "" };
            let row = ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(GAP, GAP);
                for (i, recipe) in view.transforms.recipes.iter().filter(|r| r.favorite).enumerate() {
                    let kind = if i == 0 && !after { Kind::Main } else { Kind::Plain };
                    let tip = if empty { why } else { recipe.description.trim() };
                    if look::button(ui, p, &recipe.name, kind, !empty, tip).clicked() {
                        let target = self.target(&ctx, &state.input_text);
                        actions.push(UiAction::TransformRewrite { target, rewrite: Rewrite::Recipe(recipe.id.clone()) });
                    }
                }
                if look::button(ui, p, "All recipes", Kind::Plain, true, "Use, star, change or add a recipe").clicked() {
                    self.manage_recipes = true;
                }
            });
            view.tour_registry.track("transforms.grid", &row.response);
        }

        ui.add_space(12.0);
        let send = look::row_width(ui, &["Change it"]);
        let ready = !busy && !empty && !self.instruction_text.trim().is_empty();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            let room = ui.available_width() - send - GAP - 1.0;
            let hint = "Or say how, like: make it warmer";
            let typed = look::field(ui, p, Id::new(INSTRUCTION), &mut self.instruction_text, "How to change it", hint, room);
            let enter = typed.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let tip = if empty { "Write or paste something first" } else if ready || busy { "" } else { "Say how to change it first" };
            if (look::button(ui, p, "Change it", Kind::Plain, ready, tip).clicked() || enter) && ready {
                let text = self.instruction_text.trim().to_owned();
                self.asked = Some(text.clone());
                let target = self.target(&ctx, &state.input_text);
                actions.push(UiAction::TransformRewrite { target, rewrite: Rewrite::Instruction(text) });
            }
        });

        if !busy && !self.status.is_empty() {
            ui.add_space(12.0);
            look::note(ui, p, &self.status);
        }
        if after {
            ui.add_space(12.0);
            self.after_rewrite(ui, p, state, actions);
        }
        if let Some(id) = state.previous_draft.filter(|_| !view.settings.dictation_only) {
            ui.add_space(12.0);
            let tip = "Your current words stay in Kept";
            if look::button(ui, p, "Back to my previous draft", Kind::Plain, !view.transform_run.running, tip).clicked() {
                actions.push(UiAction::ReturnToDraft(id));
            }
        }

        // Who does the rewriting, and the same thing in any other app.
        ui.add_space(20.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(GAP, 6.0);
            feature_options::render_engine_quick_chips(ui, p, view, FeatureWindow::Rewrite, false, true, actions);
            let (label, tint) = match view.settings.command_hotkey {
                Some(key) => (format!("Command Mode · {}", key.label()), Some(p.accent)),
                None => ("Command Mode: Off · Set key".to_owned(), None),
            };
            let chip = widgets::clickable_badge(ui, p, &label, tint).on_hover_text("Edit highlighted text in any app with your voice");
            chip.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
            if chip.clicked() {
                actions.push(UiAction::OpenFeatureOptions { window: FeatureWindow::Rewrite, home_tab: None, highlight: Some("rewrite.command") });
            }
        });
    }

    /// What the next change will touch, with Copy and Clear beside it.
    fn under_the_box(&mut self, ui: &mut Ui, p: &Palette, state: &mut TransformsUiState, actions: &mut Vec<UiAction>) {
        let ctx = ui.ctx().clone();
        let empty = state.input_text.trim().is_empty();
        let picked = selection(&ctx, &state.input_text).filter(|r| *r != (0..state.input_text.len()));
        let says = match picked.map(|r| state.input_text[r].split_whitespace().count()) {
            Some(1) => "Changes only the highlighted word.".to_owned(),
            Some(n) => format!("Changes only the {n} highlighted words."),
            None => "Changes the whole draft. Highlight words to change only those.".to_owned(),
        };
        ui.add_space(6.0);
        let keys = if empty { look::row_width(ui, &["Try a sample"]) } else { look::SYMBOL * 2.0 + GAP };
        let words = |ui: &mut Ui| {
            ui.add_space(9.0);
            look::note(ui, p, &says).on_hover_text("Triple-click picks a whole paragraph");
        };
        look::beside(ui, keys, 150.0, words, |ui| {
            if empty {
                if look::button(ui, p, "Try a sample", Kind::Plain, self.pending.is_none(), "").clicked() {
                    crate::ui::clear_transforms_text_edit_state(&ctx);
                    self.replace_draft();
                    self.sample_loaded = true;
                    state.input_text = SAMPLE.to_owned();
                }
                return;
            }
            if look::symbol(ui, p, Icon::Copy, "Copy the whole draft", None, true).clicked() {
                actions.push(UiAction::CopyText(state.input_text.clone(), "Copied full draft"));
            }
            if look::symbol(ui, p, Icon::Close, "Clear the draft", None, self.pending.is_none()).clicked() {
                crate::ui::clear_transforms_text_edit_state(&ctx);
                state.input_text.clear();
                self.replace_draft();
            }
        });
    }

    fn after_rewrite(&mut self, ui: &mut Ui, p: &Palette, state: &mut TransformsUiState, actions: &mut Vec<UiAction>) {
        let ctx = ui.ctx().clone();
        let part = self.applied.as_ref().filter(|edit| edit.target.range != (0..edit.target.draft.len())).map(|edit| edit.output.clone());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(GAP, GAP);
            if look::button(ui, p, "Paste into last app", Kind::Main, true, "").clicked() {
                actions.push(UiAction::TransformPasteOutput(state.input_text.clone()));
            }
            if look::button(ui, p, "Send to Prompt Lab", Kind::Plain, true, "").clicked() {
                actions.push(UiAction::TransformSendToLab(state.input_text.clone()));
            }
            if look::button(ui, p, "Undo rewrite", Kind::Plain, true, "Undo rewrite (Ctrl+Z)").clicked() {
                self.restore(&ctx, &mut state.input_text);
            }
            if let Some(part) = part {
                if look::button(ui, p, "Copy only what changed", Kind::Plain, true, "").clicked() {
                    actions.push(UiAction::CopyText(part, "Copied transformed output"));
                }
            }
        });
    }

    fn recipes(&mut self, ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut TransformsUiState, actions: &mut Vec<UiAction>) {
        undo_delete(ui, p, state, actions);
        let head = look::head(ui, p, "Your recipes", PLAIN, &[
            ("New recipe", "New recipe", Kind::Main, true),
            ("Back to your draft", "Back to your draft", Kind::Plain, true),
        ]);
        track_panel(view, &head);
        if head[0].clicked() {
            state.begin_create_custom();
        }
        if head[1].clicked() {
            self.manage_recipes = false;
        }
        ui.add_space(8.0);
        look::note(ui, p, "Starred recipes sit under your draft.");
        ui.add_space(8.0);
        if let Some(err) = &state.error {
            render_inline_error(ui, p, err);
        }
        let ctx = ui.ctx().clone();
        let can_use = self.pending.is_none() && !state.input_text.trim().is_empty();
        let why = if can_use { "" } else if self.pending.is_some() { "Wait for the current rewrite" } else { "Write or paste something first" };
        let keys = look::SYMBOL + GAP + look::row_width(ui, &["Use", "Edit"]);
        for (i, recipe) in view.transforms.recipes.iter().enumerate() {
            look::item(ui, p, i == 0, &recipe.name, &about(recipe), keys, |ui| {
                let star = format!("Star {}", recipe.name);
                if look::symbol(ui, p, Icon::Star, &star, Some(recipe.favorite), true).clicked() {
                    actions.push(UiAction::TransformToggleFavorite(recipe.id.clone()));
                }
                if look::named_button(ui, p, "Use", &format!("Use {}", recipe.name), Kind::Plain, can_use, why).clicked() {
                    self.manage_recipes = false;
                    let target = self.target(&ctx, &state.input_text);
                    actions.push(UiAction::TransformRewrite { target, rewrite: Rewrite::Recipe(recipe.id.clone()) });
                }
                if look::named_button(ui, p, "Edit", &format!("Edit {}", recipe.name), Kind::Plain, true, "").clicked() {
                    state.selected_recipe_id.clone_from(&recipe.id);
                    state.auto_apply_app_input.clear();
                    state.begin_edit_recipe(recipe);
                }
            });
        }
    }
}

/// What a recipe does, where it runs by itself, and how often you used it.
fn about(recipe: &TransformRecipe) -> String {
    let what = if recipe.description.trim().is_empty() { recipe.prompt.trim() } else { recipe.description.trim() };
    let mut says: String = what.split_whitespace().collect::<Vec<_>>().join(" ");
    if says.chars().count() > 140 {
        says = says.chars().take(137).collect::<String>().trim_end().to_owned() + "...";
    } else if !says.ends_with(['.', '!', '?']) {
        says.push('.');
    }
    if !recipe.auto_apply_apps.is_empty() {
        says += &format!(" Runs by itself in {}.", recipe.auto_apply_apps.join(", "));
    }
    match recipe.use_count {
        0 => {}
        1 => says += " Used once.",
        n => says += &format!(" Used {n} times."),
    }
    says
}

fn undo_delete(ui: &mut Ui, p: &Palette, state: &TransformsUiState, actions: &mut Vec<UiAction>) {
    if let Some(recipe) = &state.last_deleted_recipe {
        match look::undo_bar(ui, p, &format!("Deleted {}", recipe.name)) {
            Some(true) => actions.push(UiAction::TransformUndoDelete),
            Some(false) => actions.push(UiAction::TransformDismissUndo),
            None => {}
        }
    }
}

fn recipe_form(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut TransformsUiState, actions: &mut Vec<UiAction>) {
    let recipe = state.editing_recipe.as_deref().and_then(|id| view.transforms.get(id));
    let head = look::head(ui, p, if recipe.is_some() { "Edit recipe" } else { "New recipe" }, PLAIN, &[("Back to your recipes", "Back to your recipes", Kind::Plain, true)]);
    track_panel(view, &head);
    let mut leave = head[0].clicked();
    ui.set_max_width(ui.available_width().min(600.0));

    let full = ui.available_width();
    look::field_name(ui, p, "Name", "");
    look::field(ui, p, Id::new("look-recipe-name"), &mut state.custom_name, "Recipe name", "Recipe name", full);
    look::field_name(ui, p, "What should I do?", "");
    look::lines(ui, p, Id::new(RECIPE_PROMPT), &mut state.custom_prompt, "What should I do?", "Like: turn this into three short bullets", 5);
    look::field_name(ui, p, "What it is for", "Shown in your recipe list. You can leave it empty.");
    look::field(ui, p, Id::new("look-recipe-about"), &mut state.custom_desc, "What it is for", "Short description", full);

    if let Some(recipe) = recipe {
        look::field_name(ui, p, "Run it by itself in these apps", "Every dictation into these apps gets this recipe.");
        let clash = recipe.auto_apply_apps.iter().any(|app| view.settings.app_tone_rules.iter().any(|rule| crate::app_tone::same_app_rule(&rule.app, app)));
        if !view.settings.cleanup {
            look::note(ui, p, "AI cleanup is off, so for now this works in Dictate, Clean & Paste only.");
            ui.add_space(6.0);
        } else if clash {
            look::note(ui, p, "This wins over the App exceptions you set for the same app.");
            ui.add_space(6.0);
        }
        for app in &recipe.auto_apply_apps {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if look::symbol(ui, p, Icon::Close, &format!("Remove {app}"), None, true).clicked() {
                    actions.push(UiAction::TransformRemoveAutoApplyApp { recipe_id: recipe.id.clone(), app: app.clone() });
                }
                ui.add(egui::Label::new(RichText::new(app).size(15.0).color(p.fg)).truncate());
            });
        }
        let add = look::row_width(ui, &["Add app"]);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            let typed = look::field(ui, p, Id::new("look-recipe-app"), &mut state.auto_apply_app_input, "App name", "App name, like Slack", full - add - GAP - 1.0);
            let enter = typed.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let ready = !state.auto_apply_app_input.trim().is_empty();
            if (look::button(ui, p, "Add app", Kind::Plain, ready, "").clicked() || enter) && ready {
                actions.push(UiAction::TransformAddAutoApplyApp { recipe_id: recipe.id.clone(), app: state.auto_apply_app_input.clone() });
            }
        });
    }
    if let Some(err) = &state.error {
        ui.add_space(10.0);
        render_inline_error(ui, p, err);
    }

    ui.add_space(20.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(GAP, GAP);
        let ready = !state.custom_name.trim().is_empty() && !state.custom_prompt.trim().is_empty();
        if look::button(ui, p, "Save recipe", Kind::Main, ready, if ready { "" } else { "Give it a name and an instruction" }).clicked() {
            let (name, description, prompt) = (state.custom_name.clone(), state.custom_desc.clone(), state.custom_prompt.clone());
            actions.push(match &state.editing_recipe {
                Some(id) => UiAction::TransformUpdateRecipe { id: id.clone(), name, description, prompt },
                None => UiAction::TransformAddCustom { name, description, prompt },
            });
        }
        leave |= look::button(ui, p, "Cancel", Kind::Plain, true, "Cancel (Esc)").clicked();
        if let Some(recipe) = recipe {
            if !recipe.builtin {
                if look::button(ui, p, "Delete recipe", Kind::Plain, true, "").clicked() {
                    actions.push(UiAction::TransformDeleteCustom(recipe.id.clone()));
                    leave = true;
                }
            } else if recipe.is_definition_edited() && look::button(ui, p, "Reset wording", Kind::Plain, true, "Back to Draftr's own wording").clicked() {
                actions.push(UiAction::TransformResetBuiltin(recipe.id.clone()));
                leave = true;
            }
        }
    });
    ui.add_space(20.0);
    if leave {
        state.close_recipe_form();
    }
}
