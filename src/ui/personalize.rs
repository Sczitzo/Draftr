//! Pure-Rust native egui renderers for Transforms & Polish, Dictionary & Rich Snippets,
//! and Style.

use crate::app_tone::{is_browser_app, TonePreset};
use crate::dictionary::{DictSource, DictionaryEntry};
use crate::snippets::{Snippet, SnippetFormat};
use crate::storage::Style;
use crate::style_profile::{
    apply_deterministic_style_with_vocab, level_preset, AutoCleanupLevel, CategoryStyleConfig,
    StyleCategory, StyleLevel, MAX_SAMPLES_PER_CATEGORY, MAX_SAMPLE_CHARS,
};
use crate::theme::{blend, Palette};
use crate::transforms::TransformRecipe;
use crate::ui::scratchpad_tasks::{close_icon_btn, filter_chip, icon_toggle_btn};
use crate::ui::widgets::{self, Icon};
pub use crate::ui::DictionarySort;
use crate::ui::{
    DictionaryTab, DictionaryUiState, DictionaryUndoRecord, StyleUiState,
    ToneRuleSource, TransformsUiState, UiAction, UiView, DICT_SEARCH_ID,
    DICT_SNIPPET_EXPANSION_ID, SNIPPET_SEARCH_ID, STYLE_SAMPLE_ID, TONE_COMPARISON_INPUT_ID,
    TRANSFORMS_INPUT_ID,
};
use eframe::egui::{
    self, vec2, Align, Color32, CornerRadius, FontFamily, FontId, Frame, Id, Key, Label,
    Layout, Margin, RichText, Sense, Stroke, StrokeKind, TextEdit, Ui,
};

mod style;
mod words;
pub(crate) use style::render as render_style;
pub(crate) use words::to_check;

const TRANSFORMS_BANNER_ID: &str = "transforms.intro";

/// Starter snippet templates shown as 1-click chips on the Snippets tab.
#[derive(Clone, Copy, Debug)]
pub struct SnippetTemplate {
    pub label: &'static str,
    pub trigger: &'static str,
    pub expansion: &'static str,
    pub category: &'static str,
    pub format: SnippetFormat,
}

pub const SNIPPET_STARTER_TEMPLATES: [SnippetTemplate; 3] = [
    SnippetTemplate {
        label: "Meeting intro",
        trigger: "meeting intro",
        expansion: "Hi everyone — thanks for joining on {{date}} at {{time}}. Today's agenda:\n- \n- ",
        category: "Meetings",
        format: SnippetFormat::RichHtml,
    },
    SnippetTemplate {
        label: "Email sign-off",
        trigger: "my signoff",
        expansion: "Best regards,\n— Sent from {{app}} on {{date}}",
        category: "Email",
        format: SnippetFormat::Plain,
    },
    SnippetTemplate {
        label: "Prompt scaffold",
        trigger: "prompt scaffold",
        expansion: "Goal: {{clipboard}}\nContext:\nConstraints:\n- Keep changes minimal and well-tested\nExpected output:",
        category: "Prompts",
        format: SnippetFormat::Plain,
    },
];

pub const SNIPPET_DYNAMIC_VARS: [&str; 6] = [
    "{{date}}",
    "{{date_long}}",
    "{{time}}",
    "{{weekday}}",
    "{{clipboard}}",
    "{{app}}",
];

/// Filter and sort Dictionary entries by search query, starred flag, and sort mode.
pub fn filter_and_sort_dictionary<'a>(
    entries: &'a [DictionaryEntry],
    query: &str,
    only_starred: bool,
    sort: DictionarySort,
) -> Vec<&'a DictionaryEntry> {
    let tokens = crate::ui::query_tokens(query);

    let mut keyed: Vec<(&'a DictionaryEntry, String, String)> = entries
        .iter()
        .filter_map(|e| {
            if only_starred && !e.starred {
                return None;
            }
            let right_l = e.right.to_lowercase();
            let wrong_l = e.wrong.to_lowercase();
            if !tokens.is_empty()
                && !tokens
                    .iter()
                    .all(|tok| wrong_l.contains(tok) || right_l.contains(tok))
            {
                return None;
            }
            Some((e, right_l, wrong_l))
        })
        .collect();

    match sort {
        DictionarySort::StarredFirst => {
            keyed.sort_by(|a, b| {
                b.0.starred
                    .cmp(&a.0.starred)
                    .then_with(|| b.0.hits.cmp(&a.0.hits))
                    .then_with(|| a.1.cmp(&b.1))
                    .then_with(|| a.0.id.cmp(&b.0.id))
            });
        }
        DictionarySort::Newest => {
            keyed.sort_by(|a, b| {
                b.0.created_unix
                    .cmp(&a.0.created_unix)
                    .then_with(|| b.0.id.cmp(&a.0.id))
            });
        }
        DictionarySort::Alpha => {
            keyed.sort_by(|a, b| {
                a.1.cmp(&b.1)
                    .then_with(|| a.2.cmp(&b.2))
                    .then_with(|| a.0.id.cmp(&b.0.id))
            });
        }
    }
    keyed.into_iter().map(|(e, _, _)| e).collect()
}

/// Filter voice snippets by tokenized search over trigger, expansion, and category.
pub fn filter_snippets<'a>(snippets: &'a [Snippet], query: &str) -> Vec<(usize, &'a Snippet)> {
    let tokens = crate::ui::query_tokens(query);

    snippets
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            if tokens.is_empty() {
                return true;
            }
            let hay = format!(
                "{} {} {}",
                s.trigger.to_lowercase(),
                s.expansion.to_lowercase(),
                s.category.to_lowercase()
            );
            tokens.iter().all(|tok| hay.contains(tok))
        })
        .collect()
}

/// Default live preview sentence for each [`StyleCategory`] on Style's Proof sheet.
pub fn default_style_preview_input(category: StyleCategory) -> &'static str {
    match category {
        StyleCategory::PersonalMessages => "Hey, we're running um five minutes late, see you soon.",
        StyleCategory::WorkMessages => "Sounds like we can't make the um 3pm sync, let's move it.",
        StyleCategory::Email => "We can't ship the um update until it's verified.",
        StyleCategory::CodeAndTechnical => "We shouldn't merge um PR 42 until cargo test is green.",
        StyleCategory::Other => "Sounds good, I'll follow up um after lunch.",
    }
}

/// Example apps mapped to each [`StyleCategory`] for Style's `"Used in: …"` caption.
pub fn style_category_example_apps(category: StyleCategory) -> &'static [&'static str] {
    match category {
        StyleCategory::PersonalMessages => &["WhatsApp", "Discord", "Signal"],
        StyleCategory::WorkMessages => &["Slack", "Microsoft Teams"],
        StyleCategory::Email => &["Outlook", "Gmail", "Thunderbird"],
        StyleCategory::CodeAndTechnical => &["VS Code", "Cursor", "Windows Terminal"],
        StyleCategory::Other => &["Word", "Notion"],
    }
}

/// Word-level diff between the spoken preview input and its formatted Proof sheet output.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProofDiff {
    pub words: Vec<(String, bool)>,
    pub pairs: Vec<(String, String)>,
    pub extra_count: usize,
}

/// Compare original and formatted words using word-by-word LCS alignment and coalesce
/// adjacent changed runs into up to 3 `(before, after)` pairs plus `extra_count`.
pub fn compute_proof_diff(before: &str, after: &str) -> ProofDiff {
    let before_words: Vec<&str> = before.split_whitespace().collect();
    let after_words: Vec<&str> = after.split_whitespace().collect();
    let m = before_words.len();
    let n = after_words.len();
    let cols = n + 1;
    let mut dp = vec![0u32; (m + 1) * cols];
    for i in (0..m).rev() {
        for j in (0..n).rev() {
            dp[i * cols + j] = if before_words[i] == after_words[j] {
                dp[(i + 1) * cols + (j + 1)] + 1
            } else {
                dp[(i + 1) * cols + j].max(dp[i * cols + (j + 1)])
            };
        }
    }

    let mut words = Vec::with_capacity(n);
    let mut all_pairs: Vec<(String, String)> = Vec::new();
    let mut cur_before: Vec<&str> = Vec::new();
    let mut cur_after: Vec<&str> = Vec::new();

    let flush_run = |cur_before: &mut Vec<&str>,
                     cur_after: &mut Vec<&str>,
                     words: &mut Vec<(String, bool)>,
                     all_pairs: &mut Vec<(String, String)>| {
        if cur_before.is_empty() && cur_after.is_empty() {
            return;
        }
        let b = if cur_before.is_empty() {
            "(added)".to_owned()
        } else {
            cur_before.join(" ")
        };
        let a = if cur_after.is_empty() {
            "(removed)".to_owned()
        } else {
            cur_after.join(" ")
        };
        all_pairs.push((b, a));
        for &w in cur_after.iter() {
            words.push((w.to_owned(), true));
        }
        cur_before.clear();
        cur_after.clear();
    };

    let mut i = 0;
    let mut j = 0;
    while i < m && j < n {
        if before_words[i] == after_words[j] {
            flush_run(&mut cur_before, &mut cur_after, &mut words, &mut all_pairs);
            words.push((after_words[j].to_owned(), false));
            i += 1;
            j += 1;
        } else if dp[(i + 1) * cols + j] >= dp[i * cols + (j + 1)] {
            cur_before.push(before_words[i]);
            i += 1;
        } else {
            cur_after.push(after_words[j]);
            j += 1;
        }
    }
    while i < m {
        cur_before.push(before_words[i]);
        i += 1;
    }
    while j < n {
        cur_after.push(after_words[j]);
        j += 1;
    }
    flush_run(&mut cur_before, &mut cur_after, &mut words, &mut all_pairs);

    let extra_count = all_pairs.len().saturating_sub(3);
    all_pairs.truncate(3);
    ProofDiff {
        words,
        pairs: all_pairs,
        extra_count,
    }
}

/// Format label for `SnippetFormat`.
pub fn snippet_format_label(fmt: SnippetFormat) -> &'static str {
    match fmt {
        SnippetFormat::Plain | SnippetFormat::Markdown => "Plain",
        SnippetFormat::RichHtml => "Rich formatted",
    }
}

// ===========================================================================
// 1. Transforms & Polish Screen
// ===========================================================================

#[cfg_attr(not(test), allow(dead_code))]
pub fn rewrite_model_label(
    settings: &crate::storage::Settings,
    builtin_status: &crate::local_llm::LocalLlmStatus,
    installed_ids: &std::collections::HashSet<String>,
    ollama_models: Option<&[String]>,
) -> String {
    use crate::{local_llm, storage::LocalAiBackend};

    let backend = settings.local_ai_backend;
    let ollama_model = ollama_models.and_then(|models| {
        super::settings::find_installed_ollama_model(models, &settings.local_model)
    });
    let builtin_model = local_llm::active_builtin_model_entry(settings, installed_ids)
        .filter(|_| builtin_status.runtime_installed);
    if let Some(model) = builtin_model {
        if builtin_status.running && builtin_status.model_id.as_deref() == Some(model.id) {
            return format!("On this device · Built-in AI · {} (running)", model.name);
        }
        if builtin_status.last_error.is_none() {
            return format!("On this device · Built-in AI · {} (starts on demand)", model.name);
        }
        if let Some(ollama_model) = ollama_model.filter(|_| backend == LocalAiBackend::Auto) {
            return format!("Built-in AI couldn’t start · Ollama available on this device · {ollama_model}");
        }
        return "Built-in AI couldn’t start · Check Settings → Voice & AI".to_owned();
    }
    if backend == LocalAiBackend::BuiltIn {
        return "Built-in AI unavailable · Check Settings → Voice & AI".to_owned();
    }

    if let Some(model) = ollama_model {
        format!("On this device · Ollama · {model}")
    } else {
        "Ollama model unavailable · Check Settings → Voice & AI".to_owned()
    }
}

/// Render the one-page Transforms editor and its recipe management controls.
pub fn render_transforms(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut TransformsUiState,
    actions: &mut Vec<UiAction>,
) {
    if view.transforms.get(&state.selected_recipe_id).is_none() {
        if let Some(recipe) = view.transforms.recipes.first() {
            state.selected_recipe_id.clone_from(&recipe.id);
        }
    }

    if let Some(id) = state.previous_draft.filter(|_| !view.settings.dictation_only) {
        ui.horizontal_wrapped(|ui| {
            if widgets::secondary_btn(ui, p, "Return to previous draft", !view.transform_run.running).clicked() {
                actions.push(UiAction::ReturnToDraft(id));
            }
            ui.label(RichText::new("Keeps your current text in Kept.").size(12.0).color(p.muted));
        });
        ui.add_space(6.0);
    }
    let mut editor = std::mem::take(&mut state.editor);
    let dismissed = view.settings.dismissed_banners.iter().any(|id| id == TRANSFORMS_BANNER_ID);
    let empty = state.input_text.trim().is_empty();
    let form_visible = editor.manage_recipes && state.recipe_form_open();
    let action = if form_visible { "" } else if empty { "Try sample" } else { "Go to your text" };
    let mut choose_sample = false;
    if !dismissed && !editor.sample_loaded() {
        let mut dismiss = false;
        widgets::info_banner_card(
            ui, p, TRANSFORMS_BANNER_ID,
            "Transform works anywhere you write",
            "Polish dictated drafts with built-in or custom recipes, or apply a recipe automatically in specific apps.",
            action,
            || choose_sample = true,
            || dismiss = true,
        );
        if dismiss {
            actions.push(UiAction::DismissInfoBanner(TRANSFORMS_BANNER_ID.to_owned()));
        }
        ui.add_space(10.0);
    } else if dismissed && empty && !form_visible {
        choose_sample = widgets::secondary_btn(ui, p, "Try sample", true).clicked();
    }
    if choose_sample {
        if empty {
            state.input_text = super::transform_editor::SAMPLE.to_owned();
            editor.open_sample(ui.ctx(), &state.input_text);
        } else {
            ui.ctx().memory_mut(|m| m.request_focus(Id::new(TRANSFORMS_INPUT_ID)));
            ui.scroll_to_cursor(None);
        }
    }

    editor.render(ui, p, view, state, actions);
    state.editor = editor;
}

pub(super) fn render_inline_error(ui: &mut Ui, p: &Palette, err: &str) {
    Frame::default()
        .fill(blend(p.surface, p.rec, if p.dark { 0.16 } else { 0.09 }))
        .stroke(Stroke::new(1.0_f32, blend(p.line, p.rec, 0.50)))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.add(Label::new(RichText::new(err).size(12.0).color(p.fg)).wrap());
        });
}

fn render_transforms_undo_banner(
    ui: &mut Ui,
    p: &Palette,
    state: &TransformsUiState,
    actions: &mut Vec<UiAction>,
) {
    let Some(ref recipe) = state.last_deleted_recipe else {
        return;
    };
    let msg = format!("Deleted custom recipe “{}”", recipe.name);
    widgets::tinted_action_banner(
        ui,
        p,
        p.amber,
        CornerRadius::same(8),
        Margin::symmetric(12, 8),
        &msg,
        false,
        true,
        |ui, rtl| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if rtl {
                if widgets::ghost_btn(ui, p, "Dismiss", true).clicked() {
                    actions.push(UiAction::TransformDismissUndo);
                }
                if widgets::secondary_btn(ui, p, "Undo", true).clicked() {
                    actions.push(UiAction::TransformUndoDelete);
                }
            } else {
                if widgets::secondary_btn(ui, p, "Undo", true).clicked() {
                    actions.push(UiAction::TransformUndoDelete);
                }
                if widgets::ghost_btn(ui, p, "Dismiss", true).clicked() {
                    actions.push(UiAction::TransformDismissUndo);
                }
            }
        },
    );
    ui.add_space(10.0);
}

fn render_recipe_form(
    ui: &mut Ui,
    p: &Palette,
    state: &mut TransformsUiState,
    actions: &mut Vec<UiAction>,
) {
    let title = if state.editing_recipe.is_some() { "Edit recipe" } else { "Create custom transform" };
    widgets::frame_titled(ui, p, title, None, true, |ui| {
        ui.label(RichText::new("Name").size(12.0).color(p.muted));
        ui.add(
            TextEdit::singleline(&mut state.custom_name)
                .desired_width(f32::INFINITY)
                .hint_text("e.g. PR Description, Executive Summary, Bug Report…"),
        );
        ui.add_space(8.0);
        ui.label(RichText::new("Short description (optional)").size(12.0).color(p.muted));
        ui.add(
            TextEdit::singleline(&mut state.custom_desc)
                .desired_width(f32::INFINITY)
                .hint_text("What does this transform do?"),
        );
        ui.add_space(8.0);
        ui.label(RichText::new("Transform prompt instructions").size(12.0).color(p.muted));
        ui.add(
            TextEdit::multiline(&mut state.custom_prompt)
                .id(Id::new(super::transform_editor::RECIPE_PROMPT))
                .desired_width(f32::INFINITY)
                .desired_rows(5)
                .hint_text("Describe how Draftr should rewrite or structure the text…"),
        );
        if let Some(err) = &state.error {
            ui.add_space(6.0);
            render_inline_error(ui, p, err);
        }
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            let can_save =
                !state.custom_name.trim().is_empty() && !state.custom_prompt.trim().is_empty();
            if widgets::primary_btn(ui, p, "Save recipe", can_save).clicked() {
                let name = state.custom_name.clone();
                let description = state.custom_desc.clone();
                let prompt = state.custom_prompt.clone();
                actions.push(if let Some(id) = &state.editing_recipe {
                    UiAction::TransformUpdateRecipe { id: id.clone(), name, description, prompt }
                } else {
                    UiAction::TransformAddCustom { name, description, prompt }
                });
            }
            if widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                state.close_recipe_form();
            }
        });
    });
}

pub(super) fn render_recipe_management(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut TransformsUiState,
    actions: &mut Vec<UiAction>,
) {
    render_transforms_undo_banner(ui, p, state, actions);
    if state.recipe_form_open() {
        render_recipe_form(ui, p, state, actions);
        return;
    }
    ui.horizontal_wrapped(|ui| {
        let selected_name = view.transforms.get(&state.selected_recipe_id)
            .map_or("Select recipe", |recipe| recipe.name.as_str());
        widgets::bounded_combo(ui, "preview-manage-recipe", selected_name, Some(selected_name), 180.0, |ui| {
            for recipe in &view.transforms.recipes {
                if ui.selectable_label(state.selected_recipe_id == recipe.id, &recipe.name).clicked() {
                    state.selected_recipe_id.clone_from(&recipe.id);
                    state.auto_apply_app_input.clear();
                    state.error = None;
                }
            }
        });
        if let Some(recipe) = view.transforms.get(&state.selected_recipe_id) {
            let label = if recipe.favorite { "Unpin" } else { "Pin" };
            if widgets::ghost_btn(ui, p, label, true).clicked() {
                actions.push(UiAction::TransformToggleFavorite(recipe.id.clone()));
            }
            if widgets::secondary_btn(ui, p, "Edit recipe", true).clicked() {
                state.begin_edit_recipe(recipe);
            }
        }
        if widgets::secondary_btn(ui, p, "+ Create custom", true).clicked() {
            state.begin_create_custom();
        }
    });
    if let Some(recipe) = view.transforms.get(&state.selected_recipe_id) {
        let mut meta = vec![if recipe.builtin {
            if recipe.is_definition_edited() {
                "Built-in (edited)".to_owned()
            } else {
                "Built-in".to_owned()
            }
        } else {
            "Custom".to_owned()
        }];
        if recipe.favorite {
            meta.push("Pinned".to_owned());
        }
        if recipe.use_count == 1 {
            meta.push("Used 1 time".to_owned());
        } else if recipe.use_count > 1 {
            meta.push(format!("Used {} times", recipe.use_count));
        }
        let summary = if recipe.description.trim().is_empty() {
            meta.join(" · ")
        } else {
            format!("{} — {}", meta.join(" · "), recipe.description.trim())
        };
        ui.add_space(4.0);
        ui.add(Label::new(RichText::new(summary).size(12.0).color(p.muted)).wrap());
        render_recipe_settings(ui, p, view, recipe, state, actions);
    }
    if let Some(err) = &state.error {
        ui.add_space(4.0);
        render_inline_error(ui, p, err);
    }
    widgets::hline_soft(ui, p);
}

fn render_recipe_settings(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    recipe: &TransformRecipe,
    state: &mut TransformsUiState,
    actions: &mut Vec<UiAction>,
) {
    if recipe.builtin && recipe.is_definition_edited() {
        if widgets::ghost_btn(ui, p, "Reset to default", true).clicked() {
            actions.push(UiAction::TransformResetBuiltin(recipe.id.clone()));
        }
    }
    if !recipe.builtin && widgets::danger_btn(ui, p, "Delete custom", true).clicked() {
        actions.push(UiAction::TransformDeleteCustom(recipe.id.clone()));
    }

    // Auto-Apply apps strip
    ui.add_space(8.0);
    if !view.settings.cleanup {
        ui.add(
            Label::new(
                RichText::new("Applies to Dictate, Clean & Paste (in-app AI cleanup is off).")
                    .size(12.0)
                    .color(p.muted),
            )
            .wrap(),
        );
    } else if !recipe.auto_apply_apps.is_empty()
        && recipe.auto_apply_apps.iter().any(|app| {
            view.settings
                .app_tone_rules
                .iter()
                .any(|rule| crate::app_tone::same_app_rule(&rule.app, app))
        })
    {
        ui.add(
            Label::new(
                RichText::new("Overrides matching App exceptions rules when AI cleanup is on.")
                    .size(12.0)
                    .color(p.amber),
            )
            .wrap(),
        );
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
        ui.label(RichText::new("Auto-Apply apps:").size(12.0).color(p.muted));
        for app in &recipe.auto_apply_apps {
            Frame::default()
                .fill(blend(p.surface, p.green, if p.dark { 0.16 } else { 0.09 }))
                .stroke(Stroke::new(1.0_f32, blend(p.line, p.green, 0.45)))
                .corner_radius(CornerRadius::same(99))
                .inner_margin(Margin::symmetric(8, 2))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.label(RichText::new(app).size(11.5).strong().color(p.fg));
                        if close_icon_btn(ui, p, None, 24.0, "Remove auto-apply app").clicked() {
                            actions.push(UiAction::TransformRemoveAutoApplyApp {
                                recipe_id: recipe.id.clone(),
                                app: app.clone(),
                            });
                        }
                    });
                });
        }
        let app_resp = ui.add(
            TextEdit::singleline(&mut state.auto_apply_app_input)
                .desired_width(148.0)
                .hint_text("App (e.g. Outlook, Slack)"),
        );
        let can_add_app = !state.auto_apply_app_input.trim().is_empty();
        let submit_app = (app_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
            || widgets::secondary_btn(ui, p, "Add app", can_add_app).clicked();
        if submit_app && can_add_app {
            actions.push(UiAction::TransformAddAutoApplyApp {
                recipe_id: recipe.id.clone(),
                app: state.auto_apply_app_input.clone(),
            });
        }
    });
}

/// WCAG-AA tinted Before / After word-level diff panel (`p.green` added / `p.rec` removed).
pub(crate) fn diff_highlight_fills(p: &Palette) -> (Color32, Color32) {
    let added_bg = blend(p.surface, p.green, if p.dark { 0.22 } else { 0.14 });
    let removed_bg = blend(p.surface, p.rec, if p.dark { 0.22 } else { 0.14 });
    (added_bg, removed_bg)
}


// ===========================================================================
// 2. Dictionary & Rich Snippets Screen
// ===========================================================================

/// Truncates long snippet expansion text for list row previews (~3 lines / 220 chars).
pub(crate) fn truncate_snippet_preview(text: &str) -> String {
    const MAX_LINES: usize = 3;
    const MAX_CHARS: usize = 220;
    let lines: Vec<&str> = text.lines().collect();
    let has_more_lines = lines.len() > MAX_LINES;
    let joined = lines.into_iter().take(MAX_LINES).collect::<Vec<_>>().join("\n");
    if joined.chars().count() <= MAX_CHARS && !has_more_lines {
        return joined;
    }
    let clipped: String = joined.chars().take(MAX_CHARS).collect();
    format!("{}...", clipped.trim_end())
}

fn undo_text(record: &DictionaryUndoRecord) -> String {
    match record {
        DictionaryUndoRecord::RemovedEntry(entry) => {
            if entry.wrong.trim().is_empty() {
                format!("Removed word “{}”", entry.right)
            } else {
                format!("Removed rule “{}” → “{}”", entry.wrong, entry.right)
            }
        }
        DictionaryUndoRecord::RemovedSnippet { snippet, .. } => {
            format!("Removed snippet “{}”", snippet.trigger)
        }
        DictionaryUndoRecord::DismissedSuggestion(s) => {
            format!("Dismissed suggestion “{}” → “{}”", s.wrong, s.right)
        }
        DictionaryUndoRecord::DismissedPhraseSuggestion { label, .. } => {
            format!("Dismissed phrase suggestion “{label}”")
        }
    }
}

fn render_dictionary_undo_banner(
    ui: &mut Ui,
    p: &Palette,
    state: &DictionaryUiState,
    actions: &mut Vec<UiAction>,
) {
    let Some(ref record) = state.last_removed else {
        return;
    };
    let msg = undo_text(record);
    widgets::tinted_action_banner(
        ui,
        p,
        p.amber,
        CornerRadius::same(8),
        Margin::symmetric(12, 8),
        &msg,
        false,
        true,
        |ui, rtl| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if rtl {
                if widgets::ghost_btn(ui, p, "Dismiss", true).clicked() {
                    actions.push(UiAction::DictionaryDismissUndo);
                }
                if widgets::secondary_btn(ui, p, "Undo", true).clicked() {
                    actions.push(UiAction::DictionaryUndoDelete);
                }
            } else {
                if widgets::secondary_btn(ui, p, "Undo", true).clicked() {
                    actions.push(UiAction::DictionaryUndoDelete);
                }
                if widgets::ghost_btn(ui, p, "Dismiss", true).clicked() {
                    actions.push(UiAction::DictionaryDismissUndo);
                }
            }
        },
    );
    ui.add_space(10.0);
}

fn append_rich_inline_spans(
    line: &str,
    job: &mut egui::text::LayoutJob,
    normal_fmt: &egui::TextFormat,
    bold_fmt: &egui::TextFormat,
    italic_fmt: &egui::TextFormat,
    bold_italic_fmt: &egui::TextFormat,
    link_fmt: &egui::TextFormat,
) {
    let mut i = 0usize;
    let mut plain_start = 0usize;
    let flush_plain = |job: &mut egui::text::LayoutJob, start: usize, end: usize| {
        if end > start {
            job.append(&line[start..end], 0.0, normal_fmt.clone());
        }
    };

    while i < line.len() {
        let rest = &line[i..];
        if let Some(after_open) = rest.strip_prefix('[') {
            if let Some(close_br_rel) = after_open.find(']') {
                let label_end = i + 1 + close_br_rel;
                let label = &after_open[..close_br_rel];
                if !label.is_empty()
                    && !label.contains('[')
                    && line.get(label_end + 1..).is_some_and(|s| s.starts_with('('))
                {
                    let url_start = label_end + 2;
                    let mut depth = 1usize;
                    let mut url_end = None;
                    for (off, ch) in line[url_start..].char_indices() {
                        match ch {
                            '(' => depth += 1,
                            ')' => {
                                depth -= 1;
                                if depth == 0 {
                                    url_end = Some(url_start + off);
                                    break;
                                }
                            }
                            _ => {}
                        }
                    }
                    if let Some(end_idx) = url_end {
                        let url = &line[url_start..end_idx];
                        let scheme_ok = (url.len() > 8
                            && url.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("https://")))
                            || (url.len() > 7
                                && url.get(..7).is_some_and(|p| {
                                    p.eq_ignore_ascii_case("http://")
                                        || p.eq_ignore_ascii_case("mailto:")
                                }));
                        if scheme_ok && !url.chars().any(|c| c.is_whitespace() || c.is_control()) {
                            flush_plain(job, plain_start, i);
                            job.append(label, 0.0, link_fmt.clone());
                            i = end_idx + 1;
                            plain_start = i;
                            continue;
                        }
                    }
                }
            }
        } else if let Some(after_stars) = rest.strip_prefix("***") {
            if let Some(end_rel) = after_stars.find("***") {
                if end_rel > 0 {
                    flush_plain(job, plain_start, i);
                    job.append(&after_stars[..end_rel], 0.0, bold_italic_fmt.clone());
                    i += 3 + end_rel + 3;
                    plain_start = i;
                    continue;
                }
            }
            let run_end = rest.find(|c| c != '*').unwrap_or(rest.len());
            i += run_end;
            continue;
        } else if let Some(after_stars) = rest.strip_prefix("**") {
            if let Some(end_rel) = after_stars.find("**") {
                if end_rel > 0 {
                    flush_plain(job, plain_start, i);
                    job.append(&after_stars[..end_rel], 0.0, bold_fmt.clone());
                    i += 2 + end_rel + 2;
                    plain_start = i;
                    continue;
                }
            }
            let run_end = rest.find(|c| c != '*').unwrap_or(rest.len());
            i += run_end;
            continue;
        } else if let Some(after_star) = rest.strip_prefix('*') {
            if let Some(end_rel) = after_star.find('*') {
                if end_rel > 0 {
                    flush_plain(job, plain_start, i);
                    job.append(&after_star[..end_rel], 0.0, italic_fmt.clone());
                    i += 1 + end_rel + 1;
                    plain_start = i;
                    continue;
                }
            }
            let run_end = rest.find(|c| c != '*').unwrap_or(rest.len());
            i += run_end;
            continue;
        }
        let ch = rest.chars().next().unwrap();
        i += ch.len_utf8();
    }
    flush_plain(job, plain_start, line.len());
}

/// How a snippet will look, with sample blanks filled in. `None` when there is nothing to show.
fn preview(ui: &Ui, p: &Palette, expansion: &str, rich: bool, size: f32) -> Option<egui::text::LayoutJob> {
    let preview_ctx = crate::snippets::SnippetContext {
        clipboard: Some("clipboard text".to_owned()),
        app_name: Some("Outlook".to_owned()),
        now_local: None,
    };
    let expanded = crate::snippets::expand_template(expansion, &preview_ctx);
    let has_semi = ui
        .fonts(|f| f.families().contains(&FontFamily::Name("semibold".into())));
    let base_font = FontId::proportional(size);
    let semi_font = if has_semi {
        FontId::new(size, FontFamily::Name("semibold".into()))
    } else {
        base_font.clone()
    };
    let normal_fmt = egui::TextFormat::simple(base_font.clone(), p.fg);
    let bold_fmt = egui::TextFormat::simple(semi_font.clone(), p.fg);
    let italic_fmt = egui::TextFormat {
        italics: true,
        ..normal_fmt.clone()
    };
    let bold_italic_fmt = egui::TextFormat {
        italics: true,
        ..bold_fmt.clone()
    };
    let link_col = Palette::ensure_text_aa(p.blue, p.bg, p.fg);
    let link_fmt = egui::TextFormat {
        color: link_col,
        underline: Stroke::new(1.0_f32, link_col),
        ..normal_fmt.clone()
    };
    let bullet_fmt = egui::TextFormat::simple(semi_font, p.accent);

    if expanded.trim().is_empty() {
        return None;
    }
    let mut job = egui::text::LayoutJob::default();
    let normalized = expanded.replace("\r\n", "\n").replace('\r', "\n");
    for (idx, line) in normalized.split('\n').enumerate() {
        if idx > 0 {
            job.append("\n", 0.0, normal_fmt.clone());
        }
        if !rich {
            job.append(line, 0.0, normal_fmt.clone());
        } else if let Some(item) = line.trim_start().strip_prefix("- ") {
            job.append("  •  ", 0.0, bullet_fmt.clone());
            append_rich_inline_spans(
                item,
                &mut job,
                &normal_fmt,
                &bold_fmt,
                &italic_fmt,
                &bold_italic_fmt,
                &link_fmt,
            );
        } else {
            append_rich_inline_spans(
                line,
                &mut job,
                &normal_fmt,
                &bold_fmt,
                &italic_fmt,
                &bold_italic_fmt,
                &link_fmt,
            );
        }
    }
    Some(job)
}

fn render_rich_snippet_preview(ui: &mut Ui, p: &Palette, expansion: &str) {
    Frame::default()
        .fill(p.bg)
        .stroke(Stroke::new(1.0_f32, p.line_soft()))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Live preview").size(11.5).color(p.muted));
            ui.add_space(4.0);
            let Some(job) = preview(ui, p, expansion, true, 12.5) else {
                ui.label(
                    RichText::new("Type above to preview rich formatting.")
                        .size(12.2)
                        .color(p.faint),
                );
                return;
            };
            ui.add(Label::new(job).wrap());
        });
}

/// Render the 2-tab Dictionary & Snippets screen.
pub fn render_dictionary_and_snippets(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut DictionaryUiState,
    actions: &mut Vec<UiAction>,
) {
    if state.presets.take_scroll_to_top(ui.ctx()) {
        let top = egui::Rect::from_min_size(ui.cursor().min, vec2(1.0, 1.0));
        ui.scroll_to_rect_animation(top, Some(Align::TOP), egui::style::ScrollAnimation::none());
    }
    if view.settings.new_pages() {
        return words::render(ui, p, view, state, actions);
    }
    let compact = ui.available_width() < 720.0;
    let dict_count = view.dictionary.entries.len();
    let snip_count = view.settings.snippets.len();
    let pending_dot = (!view.dictionary.suggestions.is_empty()).then_some(p.accent);

    // The redesigns show these two, with their counts, in the strip above the page.
    let tabs_above = crate::look::has_room_tabs(view.settings);
    let render_tabs = |ui: &mut Ui, state: &mut DictionaryUiState| {
        if tabs_above {
            return;
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for tab in DictionaryTab::ALL {
                let (count, dot) = match tab {
                    DictionaryTab::Dictionary => (dict_count, pending_dot),
                    DictionaryTab::Snippets => (snip_count, None),
                };
                if filter_chip(ui, p, tab.label(), Some(count), dot, state.tab == tab).clicked() {
                    state.tab = tab;
                }
            }
        });
    };

    if compact {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
            widgets::page_title(ui, p, "Dictionary & snippets");
            crate::ui::feature_options::render_feature_options_trigger(
                ui,
                p,
                view,
                crate::ui::FeatureWindow::Dictionary,
                true,
                actions,
            );
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| { render_tabs(ui, state); super::presets::trigger(ui,p,state); });
    } else {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            widgets::page_title(ui, p, "Dictionary & snippets");
            render_tabs(ui, state);
            super::presets::trigger(ui,p,state);
            ui.add_space(4.0);
            crate::ui::feature_options::render_feature_options_trigger(
                ui,
                p,
                view,
                crate::ui::FeatureWindow::Dictionary,
                false,
                actions,
            );
        });
    }

    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
        ui.label(
            RichText::new("Fix spelling locally before formatting, and expand spoken triggers into text.")
                .size(12.5)
                .color(p.muted),
        );
        let auto_lbl = if view.settings.auto_learn_edits {
            "Auto-learn: ON"
        } else {
            "Auto-learn: OFF"
        };
        let auto_tint = if view.settings.auto_learn_edits {
            Some(p.green)
        } else {
            None
        };
        let auto_resp = widgets::clickable_badge(ui, p, auto_lbl, auto_tint)
            .on_hover_text("Click to toggle Auto-learn dictionary edits in place");
        auto_resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, auto_lbl)
        });
        if auto_resp.clicked() {
            actions.push(UiAction::SetAutoLearnEdits(!view.settings.auto_learn_edits));
        }
    });
    ui.add_space(10.0);

    super::presets::show(ui,p,view,state,actions);
    match state.tab {
        DictionaryTab::Dictionary => render_dictionary_tab(ui, p, view, state, actions),
        DictionaryTab::Snippets => render_snippets_tab(ui, p, view, state, actions),
    }
}

fn render_dictionary_tab(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut DictionaryUiState,
    actions: &mut Vec<UiAction>,
) {
    // Slim Auto-learned suggestions strip (when non-empty)
    if !view.dictionary.suggestions.is_empty() {
        let total_sug = view.dictionary.suggestions.len();
        let visible_limit = if state.show_all_suggestions { total_sug } else { 2 };
        widgets::frame_titled_badge_help(
            ui,
            p,
            "Auto-learned suggestions",
            &format!("{total_sug} pending"),
            Some(p.accent),
            Some("Draftr noticed these post-paste corrections. Accepted rules apply across all apps."),
            false,
            |ui| {
                for (idx, s) in view.dictionary.suggestions.iter().take(visible_limit).enumerate() {
                    if idx > 0 {
                        ui.add_space(4.0);
                        widgets::hline_soft(ui, p);
                        ui.add_space(4.0);
                    }
                    ui.push_id(("dict_sug", s.id), |ui| {
                        let avail_w = ui.available_width();
                        let scope_lbl = if avail_w >= 520.0 {
                            "Applies in all apps"
                        } else {
                            "All apps"
                        };
                        let render_info = |ui: &mut Ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                                ui.label(
                                    RichText::new(format!(
                                        "Heard '{}' → edited to '{}'",
                                        s.wrong, s.right
                                    ))
                                    .size(13.0)
                                    .strong()
                                    .color(p.fg),
                                );
                                if !s.app_name.trim().is_empty() {
                                    widgets::badge(ui, p, s.app_name.trim(), None);
                                }
                                if s.count > 1 {
                                    widgets::badge(ui, p, &format!("{}×", s.count), Some(p.amber));
                                }
                                widgets::badge(ui, p, scope_lbl, Some(p.blue)).on_hover_text(
                                    "Accepted dictionary rules apply across all apps, not only where the edit was noticed.",
                                );
                            });
                        };
                        let render_sug_actions = |ui: &mut Ui, actions: &mut Vec<UiAction>| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                if widgets::primary_btn(ui, p, "Accept", true).clicked() {
                                    actions.push(UiAction::DictAcceptSuggestion(s.id));
                                }
                                if widgets::ghost_btn(ui, p, "Dismiss", true).clicked() {
                                    actions.push(UiAction::DictDismissSuggestion(s.id));
                                }
                            });
                        };
                        if avail_w >= 520.0 {
                            ui.horizontal_top(|ui| {
                                let actions_w = 156.0_f32;
                                let left_w = (avail_w - actions_w - 8.0).max(160.0);
                                ui.allocate_ui_with_layout(
                                    vec2(left_w, 0.0),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        ui.set_width(left_w);
                                        ui.set_max_width(left_w);
                                        render_info(ui);
                                    },
                                );
                                ui.add_space(8.0);
                                render_sug_actions(ui, actions);
                            });
                        } else {
                            render_info(ui);
                            ui.add_space(4.0);
                            render_sug_actions(ui, actions);
                        }
                    });
                }
                if total_sug > 2 {
                    ui.add_space(4.0);
                    let toggle_lbl = if state.show_all_suggestions {
                        "Show fewer".to_owned()
                    } else {
                        format!("Show all {total_sug} pending")
                    };
                    if widgets::ghost_btn(ui, p, &toggle_lbl, true).clicked() {
                        state.show_all_suggestions = !state.show_all_suggestions;
                    }
                }
            },
        );
        ui.add_space(8.0);
    }

    let has_entries = !view.dictionary.entries.is_empty();
    let composer_open = !has_entries || state.dict_composer_open;

    // List-First Search + Filter + Sort + "+ Add word" toolbar (when dictionary is populated)
    if has_entries {
        let avail_w = ui.available_width();
        if avail_w >= 520.0 {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let btn_w = if composer_open { 74.0 } else { 112.0 };
                let search_w = (avail_w - btn_w - 8.0).max(160.0);
                ui.allocate_ui_with_layout(
                    vec2(search_w, 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_width(search_w);
                        ui.set_max_width(search_w);
                        widgets::search_box(
                            ui,
                            p,
                            &mut state.dict_search,
                            "Search dictionary words or rules…",
                            Some(DICT_SEARCH_ID),
                            "Clear search",
                            None,
                        );
                    },
                );
                if composer_open {
                    if widgets::ghost_btn(ui, p, "Close", true).clicked() {
                        state.dict_composer_open = false;
                        state.clear_dict_form();
                    }
                } else {
                    let add_resp = widgets::primary_btn(ui, p, "+ Add word", true);
                    view.tour_registry.track_rect("dictionary.add", ui, add_resp.rect);
                    if add_resp.clicked() {
                        state.dict_composer_open = true;
                        state.focus_dict_wrong = true;
                        state.error = None;
                    }
                }
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
                ui.label(RichText::new("Sort:").size(12.0).color(p.muted));
                for mode in DictionarySort::ALL {
                    if filter_chip(ui, p, mode.label(), None, None, state.sort == mode).clicked() {
                        state.sort = mode;
                    }
                }
                if filter_chip(ui, p, "Starred", None, Some(p.amber), state.only_starred).clicked()
                {
                    state.only_starred = !state.only_starred;
                }
            });
        } else {
            widgets::search_box(
                ui,
                p,
                &mut state.dict_search,
                "Search dictionary words or rules…",
                Some(DICT_SEARCH_ID),
                "Clear search",
                None,
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
                if composer_open {
                    if widgets::ghost_btn(ui, p, "Close", true).clicked() {
                        state.dict_composer_open = false;
                        state.clear_dict_form();
                    }
                } else {
                    let add_resp = widgets::primary_btn(ui, p, "+ Add word", true);
                    view.tour_registry.track_rect("dictionary.add", ui, add_resp.rect);
                    if add_resp.clicked() {
                        state.dict_composer_open = true;
                        state.focus_dict_wrong = true;
                        state.error = None;
                    }
                }
                for mode in DictionarySort::ALL {
                    if filter_chip(ui, p, mode.label(), None, None, state.sort == mode).clicked() {
                        state.sort = mode;
                    }
                }
                if filter_chip(ui, p, "Starred", None, Some(p.amber), state.only_starred).clicked()
                {
                    state.only_starred = !state.only_starred;
                }
            });
        }
        ui.add_space(8.0);
    }

    // + Add word or rule card (auto-open when empty, expandable via "+ Add word" when populated)
    if composer_open {
        let add_rect = widgets::elevated_card(ui, p, false, Margin::symmetric(14, 12), |ui| {
            let hdr_w = ui.available_width();
            ui.horizontal(|ui| {
                let left_w = if has_entries {
                    (hdr_w - 32.0).max(120.0)
                } else {
                    hdr_w
                };
                ui.allocate_ui_with_layout(vec2(left_w, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(left_w);
                    ui.set_max_width(left_w);
                    ui.label(
                        RichText::new("+ Add word or rule")
                            .size(13.5)
                            .strong()
                            .color(p.fg),
                    );
                });
                if has_entries
                    && close_icon_btn(ui, p, None, 24.0, "Close add word form").clicked()
                {
                    state.dict_composer_open = false;
                    state.clear_dict_form();
                }
            });
            ui.add_space(8.0);

            let narrow = ui.available_width() < 520.0;
            let can_add = !state.right_input.trim().is_empty();
            let mut submit = false;
            let right_resp;
            let wrong_resp;

            if narrow {
                ui.label(
                    RichText::new("Word / correct spelling")
                        .size(12.0)
                        .color(p.muted),
                );
                right_resp = ui.add(
                    TextEdit::singleline(&mut state.right_input)
                        .id(Id::new("draftr_dict_right_input"))
                        .desired_width(f32::INFINITY)
                        .hint_text("Correct spelling (required, e.g. Draftr)"),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Misheard as (optional)")
                        .size(12.0)
                        .color(p.muted),
                );
                wrong_resp = ui.add(
                    TextEdit::singleline(&mut state.wrong_input)
                        .id(Id::new("draftr_dict_wrong_input"))
                        .desired_width(f32::INFINITY)
                        .hint_text("Leave blank for a vocabulary hint"),
                );
            } else {
                let gap = 10.0_f32;
                let half = ((ui.available_width() - gap) * 0.5).max(120.0);
                let mut r_opt = None;
                let mut w_opt = None;
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(vec2(half, 0.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(half);
                        ui.set_max_width(half);
                        ui.label(
                            RichText::new("Word / correct spelling")
                                .size(12.0)
                                .color(p.muted),
                        );
                        r_opt = Some(
                            ui.add(
                                TextEdit::singleline(&mut state.right_input)
                                    .id(Id::new("draftr_dict_right_input"))
                                    .desired_width(half)
                                    .hint_text("Correct spelling (required, e.g. Draftr)"),
                            ),
                        );
                    });
                    ui.add_space(gap);
                    ui.allocate_ui_with_layout(vec2(half, 0.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(half);
                        ui.set_max_width(half);
                        ui.label(
                            RichText::new("Misheard as (optional)")
                                .size(12.0)
                                .color(p.muted),
                        );
                        w_opt = Some(
                            ui.add(
                                TextEdit::singleline(&mut state.wrong_input)
                                    .id(Id::new("draftr_dict_wrong_input"))
                                    .desired_width(half)
                                    .hint_text("Leave blank for a vocabulary hint"),
                            ),
                        );
                    });
                });
                right_resp = r_opt.unwrap();
                wrong_resp = w_opt.unwrap();
            }

            if state.focus_dict_wrong {
                state.focus_dict_wrong = false;
                right_resp.request_focus();
            }
            if right_resp.changed() || wrong_resp.changed() {
                state.error = None;
            }
            if (right_resp.lost_focus() || wrong_resp.lost_focus())
                && ui.input(|i| i.key_pressed(Key::Enter))
            {
                submit = true;
            }

            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                if widgets::pill_toggle_labeled(ui, p, &mut state.case_sensitive, "Match case")
                    .on_hover_text("Match exact capitalization")
                    .changed()
                {
                    state.error = None;
                }
                ui.label(RichText::new("Match case").size(12.5).color(p.muted))
                    .on_hover_text("Match exact capitalization");
                if widgets::primary_btn(ui, p, "+ Add rule", can_add).clicked() {
                    submit = true;
                }
                if has_entries && widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                    state.dict_composer_open = false;
                    state.clear_dict_form();
                }
            });

            if submit && can_add {
                actions.push(UiAction::DictAddEntry {
                    wrong: state.wrong_input.clone(),
                    right: state.right_input.clone(),
                    case_sensitive: state.case_sensitive,
                });
            }

            if state.editing_entry_id.is_none() {
                if let Some(err) = &state.error {
                    ui.add_space(6.0);
                    ui.label(RichText::new(err).size(12.0).color(p.rec));
                }
            }
        });
        view.tour_registry.track_rect("dictionary.add", ui, add_rect);
        ui.add_space(8.0);
    }

    if !composer_open && state.editing_entry_id.is_none() {
        if let Some(err) = &state.error {
            render_inline_error(ui, p, err);
            ui.add_space(8.0);
        }
    }

    render_dictionary_undo_banner(ui, p, state, actions);

    // Rules list
    let entries = filter_and_sort_dictionary(
        &view.dictionary.entries,
        &state.dict_search,
        state.only_starred,
        state.sort,
    );
    widgets::elevated_card(ui, p, false, Margin::symmetric(14, 12), |ui| {
        if entries.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(8.0);
                let (ir, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
                widgets::draw_icon(ui.painter(), ir, Icon::Dictionary, p.faint);
                ui.add_space(6.0);
                let msg = if view.dictionary.entries.is_empty() {
                    "Your personal dictionary is empty. Add technical terms, names, or replacement rules above."
                } else {
                    "No dictionary entries match your current filter."
                };
                ui.add(Label::new(RichText::new(msg).size(13.0).color(p.muted)).wrap());
                if !view.dictionary.entries.is_empty() {
                    ui.add_space(8.0);
                    if widgets::secondary_btn(ui, p, "Clear filters", true).clicked() {
                        state.dict_search.clear();
                        state.only_starred = false;
                    }
                }
                ui.add_space(8.0);
            });
            return;
        }

        for (idx, entry) in entries.iter().enumerate() {
            if idx > 0 {
                ui.add_space(6.0);
                widgets::hline_soft(ui, p);
                ui.add_space(6.0);
            }
            ui.push_id(("dict_entry", entry.id), |ui| {
                if state.editing_entry_id == Some(entry.id) {
                    let narrow_edit = ui.available_width() < 520.0;
                    let can_save = !state.edit_right_input.trim().is_empty();
                    let mut submit_edit = false;
                    let mut cancel_edit = false;

                    let er_resp;
                    let ew_resp;
                    if narrow_edit {
                        ui.label(
                            RichText::new("Word / correct spelling")
                                .size(12.0)
                                .color(p.muted),
                        );
                        er_resp = ui.add(
                            TextEdit::singleline(&mut state.edit_right_input)
                                .desired_width(f32::INFINITY)
                                .hint_text("Correct spelling (required)"),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Misheard as (optional)")
                                .size(12.0)
                                .color(p.muted),
                        );
                        ew_resp = ui.add(
                            TextEdit::singleline(&mut state.edit_wrong_input)
                                .desired_width(f32::INFINITY)
                                .hint_text("Misheard as (optional)"),
                        );
                    } else {
                        let gap = 10.0_f32;
                        let half = ((ui.available_width() - gap) * 0.5).max(120.0);
                        let mut r_opt = None;
                        let mut w_opt = None;
                        ui.horizontal_top(|ui| {
                            ui.allocate_ui_with_layout(
                                vec2(half, 0.0),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(half);
                                    ui.set_max_width(half);
                                    ui.label(
                                        RichText::new("Word / correct spelling")
                                            .size(12.0)
                                            .color(p.muted),
                                    );
                                    r_opt = Some(
                                        ui.add(
                                            TextEdit::singleline(&mut state.edit_right_input)
                                                .desired_width(half)
                                                .hint_text("Correct spelling (required)"),
                                        ),
                                    );
                                },
                            );
                            ui.add_space(gap);
                            ui.allocate_ui_with_layout(
                                vec2(half, 0.0),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(half);
                                    ui.set_max_width(half);
                                    ui.label(
                                        RichText::new("Misheard as (optional)")
                                            .size(12.0)
                                            .color(p.muted),
                                    );
                                    w_opt = Some(
                                        ui.add(
                                            TextEdit::singleline(&mut state.edit_wrong_input)
                                                .desired_width(half)
                                                .hint_text("Misheard as (optional)"),
                                        ),
                                    );
                                },
                            );
                        });
                        er_resp = r_opt.unwrap();
                        ew_resp = w_opt.unwrap();
                    }

                    if er_resp.changed() || ew_resp.changed() {
                        state.error = None;
                    }
                    if (er_resp.lost_focus() || ew_resp.lost_focus())
                        && ui.input(|i| i.key_pressed(Key::Enter))
                    {
                        submit_edit = true;
                    }
                    if (er_resp.has_focus() || ew_resp.has_focus())
                        && ui.input(|i| i.key_pressed(Key::Escape))
                    {
                        cancel_edit = true;
                    }

                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                        if widgets::pill_toggle_labeled(
                            ui,
                            p,
                            &mut state.edit_case_sensitive,
                            "Match case",
                        )
                        .changed()
                        {
                            state.error = None;
                        }
                        ui.label(RichText::new("Match case").size(12.5).color(p.muted));
                        if widgets::primary_btn(ui, p, "Save", can_save).clicked() {
                            submit_edit = true;
                        }
                        if widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                            cancel_edit = true;
                        }
                    });

                    if let Some(err) = &state.error {
                        ui.add_space(6.0);
                        ui.label(RichText::new(err).size(12.0).color(p.rec));
                    }

                    if cancel_edit {
                        state.editing_entry_id = None;
                        state.edit_wrong_input.clear();
                        state.edit_right_input.clear();
                        state.edit_case_sensitive = false;
                        state.error = None;
                    } else if submit_edit && can_save {
                        actions.push(UiAction::DictUpdateEntry {
                            id: entry.id,
                            wrong: state.edit_wrong_input.clone(),
                            right: state.edit_right_input.clone(),
                            case_sensitive: state.edit_case_sensitive,
                        });
                    }
                    return;
                }

                let avail_w = ui.available_width();
                let render_entry_info = |ui: &mut Ui, presets: &super::presets::State| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                        if entry.wrong.trim().is_empty() {
                            ui.label(
                                RichText::new(&entry.right)
                                    .size(13.5)
                                    .strong()
                                    .color(p.fg),
                            );
                            widgets::badge(ui, p, "Vocab", None);
                        } else {
                            ui.label(RichText::new(&entry.wrong).size(13.0).color(p.muted));
                            ui.label(RichText::new("→").size(13.0).color(p.accent));
                            ui.label(
                                RichText::new(&entry.right)
                                    .size(13.5)
                                    .strong()
                                    .color(p.fg),
                            );
                        }
                        if entry.case_sensitive {
                            widgets::badge(ui, p, "Match case", Some(p.blue));
                        }
                        match entry.source {
                            DictSource::AutoLearned => {
                                widgets::badge(ui, p, "Auto-learned · All apps", Some(p.green));
                            }
                            DictSource::VibeCode => {
                                widgets::badge(ui, p, "Vibe Code", Some(p.accent));
                            }
                            DictSource::Manual => {}
                        }
                        presets.mark(ui, p, Some(entry), None);
                        let hits_lbl = if entry.hits == 1 {
                            "1 hit".to_owned()
                        } else {
                            format!("{} hits", entry.hits)
                        };
                        widgets::badge(
                            ui,
                            p,
                            &hits_lbl,
                            if entry.hits > 0 { Some(p.accent) } else { None },
                        );
                    });
                };

                let render_entry_actions =
                    |ui: &mut Ui, state: &mut DictionaryUiState, actions: &mut Vec<UiAction>| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if widgets::secondary_btn(ui, p, "Edit", true).clicked() {
                                state.editing_entry_id = Some(entry.id);
                                state.edit_wrong_input = entry.wrong.clone();
                                state.edit_right_input = entry.right.clone();
                                state.edit_case_sensitive = entry.case_sensitive;
                                state.error = None;
                            }
                            if icon_toggle_btn(
                                ui,
                                p,
                                Icon::Star,
                                entry.starred,
                                p.amber,
                                if entry.starred {
                                    "Unstar entry"
                                } else {
                                    "Star entry"
                                },
                            )
                            .clicked()
                            {
                                actions.push(UiAction::DictToggleStar(entry.id));
                            }
                            if close_icon_btn(
                                ui,
                                p,
                                Some(Id::new(("dict_remove", entry.id))),
                                24.0,
                                "Delete rule",
                            )
                            .clicked()
                            {
                                actions.push(UiAction::DictRemoveEntry(entry.id));
                            }
                        });
                    };

                if avail_w >= 520.0 {
                    ui.horizontal_top(|ui| {
                        let actions_w = 132.0_f32;
                        let left_w = (avail_w - actions_w - 8.0).max(160.0);
                        ui.allocate_ui_with_layout(
                            vec2(left_w, 0.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(left_w);
                                ui.set_max_width(left_w);
                                render_entry_info(ui, &state.presets);
                            },
                        );
                        ui.add_space(8.0);
                        render_entry_actions(ui, state, actions);
                    });
                } else {
                    render_entry_info(ui, &state.presets);
                    ui.add_space(6.0);
                    render_entry_actions(ui, state, actions);
                }
            });
        }
    });
}

/// Looks again only when something it depends on has changed.
fn find_repeated_phrases(view: &UiView<'_>, state: &mut DictionaryUiState) {
    let phrase_key = (
        view.history.len(),
        view.history.last().map_or(0, |h| h.unix),
        view.settings.snippets.len(),
        view.dictionary.entries.len(),
        view.settings.dismissed_snippet_phrases.len(),
    );
    if state.cached_phrase_key != phrase_key {
        state.cached_phrase_suggestions = crate::snippets::suggest_local_repeated_phrases(
            view.history,
            &view.settings.snippets,
            view.dictionary,
            &view.settings.dismissed_snippet_phrases,
        );
        state.cached_phrase_key = phrase_key;
    }
}

fn render_snippets_tab(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut DictionaryUiState,
    actions: &mut Vec<UiAction>,
) {
    find_repeated_phrases(view, state);

    let editing_idx = state
        .editing_snippet_idx
        .filter(|&i| i < view.settings.snippets.len());
    let has_snippets = !view.settings.snippets.is_empty();
    let composer_open = !has_snippets || editing_idx.is_some() || state.snippet_composer_open;

    // List-First Top Toolbar (when snippets exist): Search + "+ New snippet" + "Quick launcher"
    if has_snippets {
        let avail_w = ui.available_width();
        if avail_w >= 560.0 {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let right_w = if composer_open { 126.0 } else { 256.0 };
                let search_w = (avail_w - right_w - 8.0).max(160.0);
                ui.allocate_ui_with_layout(
                    vec2(search_w, 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_width(search_w);
                        ui.set_max_width(search_w);
                        widgets::search_box(
                            ui,
                            p,
                            &mut state.snippet_search,
                            "Search snippets by trigger, category, or text…",
                            Some(SNIPPET_SEARCH_ID),
                            "Clear search",
                            None,
                        );
                    },
                );
                if !composer_open {
                    let add_resp = widgets::primary_btn(ui, p, "+ New snippet", true);
                    view.tour_registry
                        .track_rect("dictionary.add", ui, add_resp.rect);
                    if add_resp.clicked() {
                        state.snippet_composer_open = true;
                        state.focus_snippet_trigger = true;
                        state.snippet_error = None;
                    }
                }
                if widgets::secondary_btn(ui, p, "Quick launcher", true)
                    .on_hover_text(
                        "Open floating Quick Snippet Launcher (3× hotkey → More → Snippets, or in-app Ctrl+Shift+S)",
                    )
                    .clicked()
                {
                    actions.push(UiAction::OpenSnippetLauncher);
                }
            });
        } else {
            widgets::search_box(
                ui,
                p,
                &mut state.snippet_search,
                "Search snippets by trigger, category, or text…",
                Some(SNIPPET_SEARCH_ID),
                "Clear search",
                None,
            );
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
                if !composer_open {
                    let add_resp = widgets::primary_btn(ui, p, "+ New snippet", true);
                    view.tour_registry
                        .track_rect("dictionary.add", ui, add_resp.rect);
                    if add_resp.clicked() {
                        state.snippet_composer_open = true;
                        state.focus_snippet_trigger = true;
                        state.snippet_error = None;
                    }
                }
                if widgets::secondary_btn(ui, p, "Quick launcher", true)
                    .on_hover_text(
                        "Open floating Quick Snippet Launcher (3× hotkey → More → Snippets, or in-app Ctrl+Shift+S)",
                    )
                    .clicked()
                {
                    actions.push(UiAction::OpenSnippetLauncher);
                }
            });
        }
        ui.add_space(8.0);
    }

    if composer_open {
        let form_title = if editing_idx.is_some() {
            "Edit voice snippet"
        } else {
            "New voice snippet"
        };
        let expansion_focused = ui
            .ctx()
            .memory(|m| m.has_focus(Id::new(DICT_SNIPPET_EXPANSION_ID)));

        let form_rect =
            widgets::elevated_card(ui, p, expansion_focused, Margin::symmetric(14, 12), |ui| {
                let hdr_w = ui.available_width();
                ui.horizontal(|ui| {
                    let can_close = !view.settings.snippets.is_empty() && editing_idx.is_none();
                    let left_w = if can_close {
                        (hdr_w - 32.0).max(120.0)
                    } else {
                        hdr_w
                    };
                    ui.allocate_ui_with_layout(
                        vec2(left_w, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(left_w);
                            ui.set_max_width(left_w);
                            ui.label(RichText::new(form_title).size(13.5).strong().color(p.fg));
                        },
                    );
                    if can_close
                        && close_icon_btn(ui, p, None, 24.0, "Close snippet composer").clicked()
                    {
                        state.snippet_composer_open = false;
                        state.clear_snippet_form();
                    }
                });
                ui.add_space(8.0);

                // Starter templates inside the composer
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    ui.label(
                        RichText::new("Starter templates:")
                            .size(12.0)
                            .color(p.muted),
                    );
                    for tmpl in &SNIPPET_STARTER_TEMPLATES {
                        if filter_chip(ui, p, tmpl.label, None, Some(p.accent), false)
                            .on_hover_text(format!("Pre-fill “{}” template", tmpl.label))
                            .clicked()
                        {
                            apply_snippet_template(state, tmpl);
                        }
                    }
                });

                ui.add_space(8.0);

                let narrow = ui.available_width() < 500.0;
                let trigger_resp;
                let category_resp;
                if narrow {
                    ui.label(RichText::new("Trigger phrase").size(12.0).color(p.muted));
                    trigger_resp = ui.add(
                        TextEdit::singleline(&mut state.snippet_trigger)
                            .id(Id::new("draftr_snippet_trigger"))
                            .desired_width(f32::INFINITY)
                            .hint_text("e.g. my email, meeting intro"),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Category (optional)")
                            .size(12.0)
                            .color(p.muted),
                    );
                    category_resp = ui.add(
                        TextEdit::singleline(&mut state.snippet_category)
                            .desired_width(f32::INFINITY)
                            .hint_text("e.g. Email, Meetings, Prompts"),
                    );
                } else {
                    let gap = 10.0_f32;
                    let half = ((ui.available_width() - gap) * 0.5).max(120.0);
                    let mut trig_opt = None;
                    let mut cat_opt = None;
                    ui.horizontal_top(|ui| {
                        ui.allocate_ui_with_layout(
                            vec2(half, 0.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(half);
                                ui.set_max_width(half);
                                ui.label(
                                    RichText::new("Trigger phrase").size(12.0).color(p.muted),
                                );
                                trig_opt = Some(
                                    ui.add(
                                        TextEdit::singleline(&mut state.snippet_trigger)
                                            .id(Id::new("draftr_snippet_trigger"))
                                            .desired_width(half)
                                            .hint_text("e.g. my email, meeting intro"),
                                    ),
                                );
                            },
                        );
                        ui.add_space(gap);
                        ui.allocate_ui_with_layout(
                            vec2(half, 0.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(half);
                                ui.set_max_width(half);
                                ui.label(
                                    RichText::new("Category (optional)")
                                        .size(12.0)
                                        .color(p.muted),
                                );
                                cat_opt = Some(
                                    ui.add(
                                        TextEdit::singleline(&mut state.snippet_category)
                                            .desired_width(half)
                                            .hint_text("e.g. Email, Meetings, Prompts"),
                                    ),
                                );
                            },
                        );
                    });
                    trigger_resp = trig_opt.unwrap();
                    category_resp = cat_opt.unwrap();
                }

                if state.focus_snippet_trigger {
                    state.focus_snippet_trigger = false;
                    trigger_resp.request_focus();
                }
                if trigger_resp.changed() || category_resp.changed() {
                    state.snippet_error = None;
                }

                ui.add_space(8.0);

                // 2 honest format modes: Plain text | Rich formatted
                let is_rich = state.snippet_format == SnippetFormat::RichHtml;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
                    ui.label(RichText::new("Format:").size(12.0).color(p.muted));
                    if filter_chip(ui, p, "Plain text", None, None, !is_rich).clicked() {
                        state.snippet_format = SnippetFormat::Plain;
                    }
                    if filter_chip(ui, p, "Rich formatted", None, None, is_rich).clicked() {
                        state.snippet_format = SnippetFormat::RichHtml;
                    }
                });
                if is_rich {
                    ui.add_space(4.0);
                    ui.add(
                        Label::new(
                            RichText::new(
                                "Supports **bold**, *italic*, [label](url), and - bullet lists.",
                            )
                            .size(11.8)
                            .color(p.muted),
                        )
                        .wrap(),
                    );
                }

                ui.add_space(8.0);

                // All 6 clickable dynamic variable chips
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
                    ui.label(RichText::new("Insert variable:").size(12.0).color(p.muted));
                    for var in SNIPPET_DYNAMIC_VARS {
                        if filter_chip(ui, p, var, None, Some(p.blue), false)
                            .on_hover_text(format!("Append {var} into expansion text"))
                            .clicked()
                        {
                            append_snippet_variable(&mut state.snippet_expansion, var);
                            state.snippet_error = None;
                        }
                    }
                });

                ui.add_space(6.0);
                let exp_resp = ui.add(
                    TextEdit::multiline(&mut state.snippet_expansion)
                        .id(Id::new(DICT_SNIPPET_EXPANSION_ID))
                        .desired_width(f32::INFINITY)
                        .desired_rows(4)
                        .hint_text(
                            "Expansion text… supports {{date}}, {{date_long}}, {{time}}, {{weekday}}, {{clipboard}}, {{app}}",
                        ),
                );
                if exp_resp.changed() {
                    state.snippet_error = None;
                }

                if is_rich {
                    ui.add_space(8.0);
                    render_rich_snippet_preview(ui, p, &state.snippet_expansion);
                }

                if let Some(err) = &state.snippet_error {
                    ui.add_space(6.0);
                    ui.label(RichText::new(err).size(12.0).color(p.rec));
                }

                ui.add_space(8.0);
                let can_save = !state.snippet_trigger.trim().is_empty()
                    && !state.snippet_expansion.trim().is_empty();
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                    let save_lbl = if editing_idx.is_some() {
                        "Save changes"
                    } else {
                        "Save snippet"
                    };
                    if widgets::primary_btn(ui, p, save_lbl, can_save).clicked() {
                        if let Some(idx) = editing_idx {
                            let cur_enabled = view
                                .settings
                                .snippets
                                .get(idx)
                                .map(|s| s.enabled)
                                .unwrap_or(true);
                            actions.push(UiAction::UpdateRichSnippet {
                                index: idx,
                                trigger: state.snippet_trigger.clone(),
                                expansion: state.snippet_expansion.clone(),
                                category: state.snippet_category.clone(),
                                format: state.snippet_format,
                                enabled: cur_enabled,
                            });
                        } else {
                            actions.push(UiAction::AddRichSnippet {
                                trigger: state.snippet_trigger.clone(),
                                expansion: state.snippet_expansion.clone(),
                                category: state.snippet_category.clone(),
                                format: state.snippet_format,
                            });
                        }
                    }
                    if (editing_idx.is_some()
                        || state.snippet_composer_open
                        || !state.snippet_trigger.is_empty()
                        || !state.snippet_expansion.is_empty())
                        && widgets::ghost_btn(ui, p, "Cancel", true).clicked()
                    {
                        state.snippet_composer_open = false;
                        state.clear_snippet_form();
                    }
                });
            });
        view.tour_registry.track_rect("dictionary.add", ui, form_rect);
        if state.scroll_to_snippet_form {
            state.scroll_to_snippet_form = false;
            ui.scroll_to_rect(form_rect, Some(Align::TOP));
        }
        ui.add_space(8.0);
    }

    // Local 0-cloud repeated-phrase snippet suggestions strip
    if !state.cached_phrase_suggestions.is_empty() {
        let suggestions = state.cached_phrase_suggestions.clone();
        Frame::default()
            .fill(blend(p.surface, p.accent, if p.dark { 0.08 } else { 0.05 }))
            .stroke(Stroke::new(1.0_f32, blend(p.line, p.accent, 0.42)))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(12, 9))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                for (idx, sug) in suggestions.iter().enumerate() {
                    if idx > 0 {
                        ui.add_space(6.0);
                        widgets::hline_soft(ui, p);
                        ui.add_space(6.0);
                    }
                    ui.push_id(("local_phrase_sug", &sug.fingerprint), |ui| {
                        let avail_w = ui.available_width();
                        let render_meta = |ui: &mut Ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                                widgets::badge(
                                    ui,
                                    p,
                                    &format!("Spoken {}× locally", sug.count),
                                    Some(p.amber),
                                );
                                widgets::badge(ui, p, "0 cloud", None);
                                ui.label(
                                    RichText::new(format!("Say “{}”", sug.suggested_trigger))
                                        .size(12.0)
                                        .color(p.muted),
                                );
                            });
                            ui.add_space(3.0);
                            ui.add(
                                Label::new(
                                    RichText::new(format!(
                                        "“{}”",
                                        truncate_snippet_preview(&sug.phrase)
                                    ))
                                    .size(12.8)
                                    .strong()
                                    .color(p.fg),
                                )
                                .wrap(),
                            );
                        };
                        let render_btns =
                            |ui: &mut Ui, state: &mut DictionaryUiState, actions: &mut Vec<UiAction>| {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                                    if widgets::primary_btn(ui, p, "Save snippet", true).clicked() {
                                        actions.push(UiAction::AcceptLocalPhraseSuggestion {
                                            trigger: sug.suggested_trigger.clone(),
                                            expansion: sug.phrase.clone(),
                                        });
                                    }
                                    if widgets::secondary_btn(ui, p, "Customize", true).clicked() {
                                        state.snippet_composer_open = true;
                                        state.editing_snippet_idx = None;
                                        state.snippet_trigger = sug.suggested_trigger.clone();
                                        state.snippet_expansion = sug.phrase.clone();
                                        state.snippet_category = "Replies".to_owned();
                                        state.snippet_format = SnippetFormat::Plain;
                                        state.snippet_error = None;
                                        state.focus_snippet_trigger = true;
                                        state.scroll_to_snippet_form = true;
                                    }
                                    if widgets::ghost_btn(ui, p, "Dismiss", true).clicked() {
                                        actions.push(UiAction::DismissLocalPhraseSuggestion {
                                            fingerprint: sug.fingerprint.clone(),
                                            preview: sug.phrase.clone(),
                                        });
                                    }
                                });
                            };
                        if avail_w >= 580.0 {
                            ui.horizontal_top(|ui| {
                                let actions_w = 258.0_f32;
                                let left_w = (avail_w - actions_w - 8.0).max(160.0);
                                ui.allocate_ui_with_layout(
                                    vec2(left_w, 0.0),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        ui.set_width(left_w);
                                        ui.set_max_width(left_w);
                                        render_meta(ui);
                                    },
                                );
                                ui.add_space(8.0);
                                render_btns(ui, state, actions);
                            });
                        } else {
                            render_meta(ui);
                            ui.add_space(6.0);
                            render_btns(ui, state, actions);
                        }
                    });
                }
            });
        ui.add_space(8.0);
    }

    render_dictionary_undo_banner(ui, p, state, actions);

    let filtered = filter_snippets(&view.settings.snippets, &state.snippet_search);
    widgets::elevated_card(ui, p, false, Margin::symmetric(14, 12), |ui| {
        if filtered.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(8.0);
                let msg = if view.settings.snippets.is_empty() {
                    "No voice snippets yet. Create one above or start from a template."
                } else {
                    "No snippets match your search."
                };
                ui.add(Label::new(RichText::new(msg).size(13.0).color(p.muted)).wrap());
                if !view.settings.snippets.is_empty() {
                    ui.add_space(8.0);
                    if widgets::secondary_btn(ui, p, "Clear filters", true).clicked() {
                        state.snippet_search.clear();
                    }
                }
                ui.add_space(8.0);
            });
            return;
        }

        for (row_i, (orig_idx, snip)) in filtered.iter().enumerate() {
            if row_i > 0 {
                ui.add_space(8.0);
                widgets::hline_soft(ui, p);
                ui.add_space(8.0);
            }
            ui.push_id(("rich_snippet_row", orig_idx), |ui| {
                let avail_w = ui.available_width();
                let render_snip_meta = |ui: &mut Ui, presets: &super::presets::State| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                        ui.label(
                            RichText::new(&snip.trigger)
                                .size(13.5)
                                .strong()
                                .color(if snip.enabled { p.fg } else { p.muted }),
                        );
                        let fmt_tint = match snip.format {
                            SnippetFormat::Plain | SnippetFormat::Markdown => None,
                            SnippetFormat::RichHtml => Some(p.accent),
                        };
                        widgets::badge(ui, p, snippet_format_label(snip.format), fmt_tint);
                        if !snip.category.trim().is_empty() {
                            widgets::badge(ui, p, snip.category.trim(), None);
                        }
                        presets.mark(ui, p, None, Some(snip));
                        let uses_lbl = if snip.use_count == 1 {
                            "1 use".to_owned()
                        } else {
                            format!("{} uses", snip.use_count)
                        };
                        widgets::badge(ui, p, &uses_lbl, None);
                    });
                };

                let render_snip_actions =
                    |ui: &mut Ui, state: &mut DictionaryUiState, actions: &mut Vec<UiAction>| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let mut enabled = snip.enabled;
                            if widgets::pill_toggle_labeled(
                                ui,
                                p,
                                &mut enabled,
                                &format!("Enable snippet {}", snip.trigger),
                            )
                            .on_hover_text(if enabled {
                                "Snippet enabled"
                            } else {
                                "Snippet disabled"
                            })
                            .changed()
                            {
                                actions.push(UiAction::SetSnippetEnabled {
                                    index: *orig_idx,
                                    enabled,
                                });
                            }
                            if widgets::secondary_btn(ui, p, "Edit", true).clicked() {
                                state.snippet_composer_open = true;
                                state.editing_snippet_idx = Some(*orig_idx);
                                state.snippet_trigger = snip.trigger.clone();
                                state.snippet_expansion = snip.expansion.clone();
                                state.snippet_category = snip.category.clone();
                                state.snippet_format = snip.format;
                                state.snippet_error = None;
                                state.focus_snippet_trigger = true;
                                state.scroll_to_snippet_form = true;
                            }
                            if close_icon_btn(
                                ui,
                                p,
                                Some(Id::new(("snippet_remove", *orig_idx))),
                                24.0,
                                "Delete snippet",
                            )
                            .clicked()
                            {
                                actions.push(UiAction::DeleteSnippet(*orig_idx));
                            }
                        });
                    };

                if avail_w >= 520.0 {
                    ui.horizontal_top(|ui| {
                        let actions_w = 144.0_f32;
                        let left_w = (avail_w - actions_w - 8.0).max(160.0);
                        ui.allocate_ui_with_layout(
                            vec2(left_w, 0.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(left_w);
                                ui.set_max_width(left_w);
                                render_snip_meta(ui, &state.presets);
                            },
                        );
                        ui.add_space(8.0);
                        render_snip_actions(ui, state, actions);
                    });
                } else {
                    render_snip_meta(ui, &state.presets);
                    ui.add_space(6.0);
                    render_snip_actions(ui, state, actions);
                }

                ui.add_space(4.0);
                let preview = truncate_snippet_preview(&snip.expansion);
                ui.add(
                    Label::new(
                        RichText::new(preview)
                            .size(12.2)
                            .color(if snip.enabled { p.muted } else { p.faint }),
                    )
                    .wrap(),
                );
            });
        }
    });
}

/// Pre-fill snippet editor state from a clickable starter template chip.
/// Preserves unsaved non-template user drafts rather than silently overwriting them.
pub fn apply_snippet_template(state: &mut DictionaryUiState, tmpl: &SnippetTemplate) {
    let trig_t = state.snippet_trigger.trim();
    let exp_t = state.snippet_expansion.trim();
    let cat_t = state.snippet_category.trim();
    let matches_existing_template = state.editing_snippet_idx.is_none()
        && SNIPPET_STARTER_TEMPLATES
            .iter()
            .any(|t| t.trigger == trig_t && t.expansion == exp_t && t.category == cat_t);
    let has_dirty_input = state.editing_snippet_idx.is_some()
        || !trig_t.is_empty()
        || !exp_t.is_empty()
        || !cat_t.is_empty();
    if has_dirty_input && !matches_existing_template {
        state.snippet_error =
            Some("Clear or save your current draft before loading a starter template.".into());
        return;
    }
    state.snippet_composer_open = true;
    state.editing_snippet_idx = None;
    state.snippet_trigger = tmpl.trigger.to_owned();
    state.snippet_expansion = tmpl.expansion.to_owned();
    state.snippet_category = tmpl.category.to_owned();
    state.snippet_format = tmpl.format;
    state.snippet_error = None;
}

/// Append a dynamic variable token (`{{date}}`, etc.) cleanly to a snippet expansion string.
pub fn append_snippet_variable(expansion: &mut String, variable: &str) {
    if !expansion.is_empty() && !expansion.ends_with(char::is_whitespace) {
        expansion.push(' ');
    }
    expansion.push_str(variable);
}

// ===========================================================================
// 3. Style & Writing Preferences
// ===========================================================================

pub(crate) fn app_tone_conflicts_with_level(tone: TonePreset, level: StyleLevel) -> bool {
    matches!(
        (tone, level),
        (TonePreset::Casual, StyleLevel::Formal)
            | (
                TonePreset::Polished,
                StyleLevel::VeryCasual | StyleLevel::Casual | StyleLevel::Excited
            )
            | (
                TonePreset::Technical,
                StyleLevel::VeryCasual | StyleLevel::Excited
            )
    )
}

fn recent_apps_without_rule(view: &UiView<'_>) -> Vec<String> {
    let mut out = Vec::new();
    for entry in view.history.iter().rev() {
        let app = entry.app_name.trim();
        if app.is_empty() {
            continue;
        }
        let has_rule = view
            .settings
            .app_tone_rules
            .iter()
            .any(|r| crate::app_tone::same_app_rule(&r.app, app));
        let already = out
            .iter()
            .any(|s: &String| crate::app_tone::same_app_rule(s, app));
        if !has_rule && !already {
            out.push(app.to_owned());
            if out.len() >= 4 {
                break;
            }
        }
    }
    out
}

pub(super) fn render_ai_rewording_row(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    seg_id: &str,
    actions: &mut Vec<UiAction>,
) {
    let sub = if view.settings.cleanup {
        "Keep words preserves your phrasing; Tighten trims rambling words without inventing meaning."
    } else {
        "Keep words preserves your phrasing; Tighten trims rambling words. Applies to Dictate, Clean & Paste."
    };
    widgets::grouped_pref_row(
        ui,
        p,
        "AI rewording",
        Some(sub),
        None,
        p.muted,
        |ui| {
            let sel = usize::from(view.settings.style == Style::Tighten);
            let res = widgets::segmented(
                ui,
                p,
                seg_id,
                &["Keep words", "Tighten"],
                None,
                sel,
                false,
                true,
            );
            if let Some(idx) = res.clicked.filter(|&i| i != sel) {
                actions.push(UiAction::SetStyle(if idx == 1 {
                    Style::Tighten
                } else {
                    Style::Clean
                }));
            }
        },
    );
}

/// Render Context selector, live Proof sheet + AI compare drawer, Level selector,
/// Fine-tune disclosure, and Writing samples card inside Settings › Voice & AI.
pub(super) fn render_style_tone_and_preferences(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut StyleUiState,
    actions: &mut Vec<UiAction>,
) {
    // 1. Context segmented control + "Used in: ..." caption (D2)
    let ctx_labels = StyleCategory::ALL.map(StyleCategory::short_label);
    let selected_cat_idx = StyleCategory::ALL
        .iter()
        .position(|&c| c == state.selected_category)
        .unwrap_or(4);
    let ctx_res = widgets::segmented(
        ui,
        p,
        "style_context_seg",
        &ctx_labels,
        None,
        selected_cat_idx,
        true,
        true,
    );
    if let Some(idx) = ctx_res.clicked {
        let next_cat = StyleCategory::ALL[idx];
        if state.select_category(next_cat) {
            actions.push(UiAction::CancelToneComparison);
        }
    }
    ui.add_space(6.0);

    let category = state.selected_category;
    let used_in = if category == StyleCategory::Other {
        "Used in: Word, Notion, and any app not listed elsewhere".to_owned()
    } else {
        format!(
            "Used in: {}, and other apps",
            style_category_example_apps(category).join(", ")
        )
    };
    ui.add(Label::new(RichText::new(used_in).size(12.5).color(p.muted)).wrap());
    ui.add_space(10.0);

    let cfg = view.style_profile.config_for(category);
    let switches_custom = (
        cfg.lowercase_start,
        cfg.drop_trailing_period,
        cfg.keep_contractions,
    ) != level_preset(cfg.level);

    // 2. Proof sheet + Level control wrapped in tour anchors "style.cards" and "settings.dictation_tone"
    let cards_scope = ui.scope(|ui| {
        let hover_id = ui.make_persistent_id("style_level_hovered");
        let prev_hovered = ui.ctx().data(|d| d.get_temp::<Option<StyleLevel>>(hover_id).flatten());
        let preview_hover_level = prev_hovered.filter(|&hl| hl != cfg.level);
        let active_level = preview_hover_level.unwrap_or(cfg.level);

        let mut cfg_preview = cfg.clone();
        if let Some(hl) = preview_hover_level {
            let (low, drop, keep) = level_preset(hl);
            cfg_preview.level = hl;
            cfg_preview.lowercase_start = low;
            cfg_preview.drop_trailing_period = drop;
            cfg_preview.keep_contractions = keep;
        }
        if view.settings.cleanup {
            cfg_preview.auto_cleanup = AutoCleanupLevel::Light;
        }

        let input = {
            let t = state.preview_input.trim();
            if t.is_empty() {
                default_style_preview_input(category)
            } else {
                t
            }
        };
        let original_line = format!("Original: {input}");
        let output =
            apply_deterministic_style_with_vocab(input, &cfg_preview, &view.settings.vocab, true, crate::formatting::um_is_a_word(input, &view.settings.speech_language));
        let diff = compute_proof_diff(input, &output);
        let compact = ui.available_width() < 540.0;

        widgets::elevated_card(ui, p, false, Margin::symmetric(14, 12), |ui| {
            // Row 1: Eyebrow + Edit sentence toggle
            let level_upper = active_level.label().to_ascii_uppercase();
            let eyebrow = if preview_hover_level.is_some() {
                format!("PREVIEWING · {level_upper} (CLICK TO APPLY)")
            } else {
                format!("PREVIEW · {level_upper}")
            };
            ui.horizontal(|ui| {
                let left_w = (ui.available_width() - 110.0).max(120.0);
                ui.allocate_ui_with_layout(
                    vec2(left_w, 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_width(left_w);
                        ui.set_max_width(left_w);
                        ui.add(Label::new(RichText::new(eyebrow).size(12.0).color(p.faint)).wrap());
                    },
                );
                if widgets::ghost_btn(ui, p, "Edit sentence", true).clicked() {
                    state.preview_edit_open = !state.preview_edit_open;
                }
            });

            if state.preview_edit_open {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let has_custom = !state.preview_input.trim().is_empty();
                    let edit_w = if has_custom {
                        (ui.available_width() - 68.0).max(120.0)
                    } else {
                        ui.available_width()
                    };
                    ui.add(
                        TextEdit::singleline(&mut state.preview_input)
                            .char_limit(240)
                            .desired_width(edit_w)
                            .hint_text("Type a sentence to preview"),
                    );
                    if has_custom && widgets::ghost_btn(ui, p, "Reset", true).clicked() {
                        state.preview_input.clear();
                    }
                });
            }

            ui.add_space(8.0);

            // Row 2: Styled sentence with accent highlight on changed words
            let font_id = widgets::brand_font(ui, if compact { 16.0 } else { 19.0 });
            let normal_fmt = egui::TextFormat::simple(font_id, p.fg);
            let highlight_fmt = egui::TextFormat {
                background: p.proof_highlight_fill(),
                ..normal_fmt.clone()
            };
            let mut job = egui::text::LayoutJob::default();
            if diff.words.is_empty() {
                job.append(&output, 0.0, normal_fmt);
            } else {
                for (idx, (word, changed)) in diff.words.iter().enumerate() {
                    if idx > 0 {
                        job.append(" ", 0.0, normal_fmt.clone());
                    }
                    job.append(
                        word,
                        0.0,
                        if *changed {
                            highlight_fmt.clone()
                        } else {
                            normal_fmt.clone()
                        },
                    );
                }
            }
            ui.add(Label::new(job).wrap());

            ui.add_space(6.0);
            ui.add(
                Label::new(
                    RichText::new(original_line)
                        .size(12.0)
                        .color(p.faint),
                )
                .wrap(),
            );

            ui.add_space(6.0);

            // Row 3: Coalesced diff summary
            let diff_summary = if diff.pairs.is_empty() {
                "No changes at this level.".to_owned()
            } else {
                let joined = diff
                    .pairs
                    .iter()
                    .map(|(before, after)| format!("{before} → {after}"))
                    .collect::<Vec<_>>()
                    .join(" · ");
                if diff.extra_count > 0 {
                    format!(
                        "Changed from what you said: {joined} (+{} more)",
                        diff.extra_count
                    )
                } else {
                    format!("Changed from what you said: {joined}")
                }
            };
            ui.add(Label::new(RichText::new(diff_summary).size(12.5).color(p.muted)).wrap());

            // Row 4: AI cleanup ON scope footnote
            if view.settings.cleanup {
                ui.add_space(4.0);
                ui.add(
                    Label::new(
                        RichText::new(
                            "Previews instant local formatting; AI rewording also applies when dictating.",
                        )
                        .size(12.0)
                        .color(p.faint),
                    )
                    .wrap(),
                );
            }

            // Row 5: Collapsed on-demand live AI comparison drawer (D11)
            ui.add_space(8.0);
            widgets::hline_soft(ui, p);
            ui.add_space(4.0);

            let toggle_w = ui.available_width().max(120.0);
            let (toggle_rect, toggle_resp) =
                ui.allocate_exact_size(vec2(toggle_w, 28.0), Sense::click());
            let toggle_resp = toggle_resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            toggle_resp.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Button,
                    true,
                    "Explore five AI rewrites",
                )
            });
            let toggle_hovered = toggle_resp.hovered();
            {
                let painter = ui.painter();
                let cx = toggle_rect.left() + 6.5;
                let cy = toggle_rect.center().y;
                let tri_col = if toggle_hovered { p.accent } else { p.muted };
                let pts = if state.tone_comparison.open {
                    vec![
                        egui::pos2(cx - 4.0, cy - 2.0),
                        egui::pos2(cx + 4.0, cy - 2.0),
                        egui::pos2(cx, cy + 3.0),
                    ]
                } else {
                    vec![
                        egui::pos2(cx - 2.5, cy - 4.0),
                        egui::pos2(cx + 3.0, cy),
                        egui::pos2(cx - 2.5, cy + 4.0),
                    ]
                };
                painter.add(egui::Shape::convex_polygon(pts, tri_col, Stroke::NONE));
                let text_col = if toggle_hovered { p.accent } else { p.fg };
                let galley = ui.fonts(|f| {
                    f.layout_no_wrap(
                        "Explore five AI rewrites".to_owned(),
                        egui::FontId::proportional(13.0),
                        text_col,
                    )
                });
                painter.galley(
                    egui::pos2(toggle_rect.left() + 18.0, cy - galley.size().y * 0.5),
                    galley,
                    text_col,
                );
                if toggle_resp.has_focus() {
                    painter.rect_stroke(
                        toggle_rect,
                        CornerRadius::same(6),
                        Stroke::new(2.0_f32, p.accent),
                        StrokeKind::Inside,
                    );
                }
            }
            if toggle_resp.clicked() {
                state.tone_comparison.open = !state.tone_comparison.open;
                if state.tone_comparison.open {
                    if state.tone_comparison.source.trim().is_empty()
                        && !state.preview_input.trim().is_empty()
                    {
                        state.tone_comparison.source = state.preview_input.trim().to_owned();
                    }
                    actions.push(UiAction::RefreshStyleAiStatus);
                } else {
                    actions.push(UiAction::CancelToneComparison);
                }
            }

            if state.tone_comparison.open {
                ui.add_space(6.0);
                ui.add(
                    Label::new(
                        RichText::new(
                            "Compare live AI rewrites across all five tone levels for any sample sentence.",
                        )
                        .size(12.0)
                        .color(p.muted),
                    )
                    .wrap(),
                );
                ui.add_space(4.0);
                let edit = ui.add(
                    TextEdit::multiline(&mut state.tone_comparison.source)
                        .id(Id::new(TONE_COMPARISON_INPUT_ID))
                        .desired_width(f32::INFINITY)
                        .desired_rows(2)
                        .hint_text("Paste a short message to compare all five tones"),
                );
                if edit.changed() {
                    state.tone_comparison.clear_results();
                    actions.push(UiAction::CancelToneComparison);
                }

                if !view.settings.cleanup {
                    ui.add_space(4.0);
                    ui.add(
                        Label::new(
                            RichText::new(
                                "In-app AI cleanup is off — previews show how Dictate, Clean & Paste (or AI cleanup) will rewrite.",
                            )
                            .size(12.0)
                            .color(p.muted),
                        )
                        .wrap(),
                    );
                }

                ui.add_space(6.0);
                let limit = crate::engine::TONE_COMPARISON_MAX_CHARS;
                let trimmed_owned = state.tone_comparison.source.trim().to_owned();
                let over_limit = trimmed_owned.chars().count() > limit;
                let can_generate =
                    !state.tone_comparison.running && !trimmed_owned.is_empty() && !over_limit;
                let has_results = state.tone_comparison.rows.iter().any(Option::is_some);
                let mut use_sample = false;
                let mut reset_compare = false;

                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                    use_sample =
                        widgets::ghost_btn(ui, p, "Use test sample", trimmed_owned.is_empty())
                            .clicked();
                    if widgets::primary_btn(ui, p, "Generate all five", can_generate).clicked() {
                        actions.push(UiAction::StartToneComparison {
                            source: trimmed_owned.clone(),
                        });
                    }
                    if state.tone_comparison.running {
                        if widgets::secondary_btn(ui, p, "Cancel", true).clicked() {
                            reset_compare = true;
                        }
                    } else if has_results
                        && widgets::ghost_btn(ui, p, "Restore examples", true).clicked()
                    {
                        reset_compare = true;
                    }
                });

                if use_sample || reset_compare {
                    state.tone_comparison.clear_results();
                    actions.push(UiAction::CancelToneComparison);
                    if use_sample {
                        state.tone_comparison.source =
                            "I'll send the notes after lunch. Please take a look when you have time."
                                .into();
                        edit.request_focus();
                    }
                }

                ui.add_space(4.0);
                let hint = if over_limit {
                    format!("Keep your sample to {limit} characters or fewer.")
                } else if let Some(status) = &state.tone_comparison.status {
                    status.clone()
                } else {
                    let ai = super::settings::resolve_active_ai_summary(view);
                    format!("{} · {} · {}", ai.model_label, ai.backend_tag, ai.status_label)
                };
                ui.add(Label::new(RichText::new(hint).size(12.0).color(p.muted)).wrap());

                ui.add_space(6.0);
                let drawer_source = {
                    let t = state.tone_comparison.source.trim();
                    if t.is_empty() {
                        default_style_preview_input(category)
                    } else {
                        t
                    }
                };

                for (idx, level) in StyleLevel::ALL.into_iter().enumerate() {
                    widgets::hline_soft(ui, p);
                    let selected = cfg.level == level;
                    let level_lbl = level.label();
                    let (low, drop, keep) = level_preset(level);
                    let preset_cfg = CategoryStyleConfig {
                        category,
                        level,
                        auto_cleanup: if view.settings.cleanup {
                            AutoCleanupLevel::Light
                        } else {
                            cfg.auto_cleanup
                        },
                        lowercase_start: low,
                        drop_trailing_period: drop,
                        keep_contractions: keep,
                    };
                    let det_preview = apply_deterministic_style_with_vocab(
                        drawer_source,
                        &preset_cfg,
                        &view.settings.vocab,
                        true,
                        crate::formatting::um_is_a_word(drawer_source, &view.settings.speech_language),
                    );

                    Frame::default()
                        .fill(if selected {
                            blend(p.surface, p.accent, if p.dark { 0.14 } else { 0.10 })
                        } else {
                            p.surface
                        })
                        .inner_margin(Margin::symmetric(6, 5))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.allocate_ui_with_layout(
                                    vec2(88.0, 0.0),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        ui.set_min_width(88.0);
                                        ui.label(
                                            RichText::new(level_lbl)
                                                .size(12.5)
                                                .strong()
                                                .color(p.fg),
                                        );
                                    },
                                );
                                let sample_width = ui.available_width().max(0.0);
                                ui.allocate_ui_with_layout(
                                    vec2(sample_width, 0.0),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        ui.set_width(sample_width);
                                        ui.set_max_width(sample_width);
                                        let (text, warning, color): (&str, Option<&str>, Color32) =
                                            match &state.tone_comparison.rows[idx] {
                                                Some(Ok(result)) => (
                                                    result.text.as_str(),
                                                    result.warning.as_deref(),
                                                    p.fg,
                                                ),
                                                Some(Err(err)) => (err.as_str(), None, p.muted),
                                                None if state.tone_comparison.running => {
                                                    ("Waiting for result…", None, p.muted)
                                                }
                                                None => (det_preview.as_str(), None, p.fg),
                                            };
                                        ui.add(
                                            Label::new(RichText::new(text).size(12.5).color(color))
                                                .wrap(),
                                        );
                                        if let Some(warning) = warning {
                                            ui.add(
                                                Label::new(
                                                    RichText::new(warning)
                                                        .size(12.0)
                                                        .color(p.amber),
                                                )
                                                .wrap(),
                                            );
                                        }
                                    },
                                );
                            });
                        });
                }
            }
        });

        ui.add_space(10.0);

        // Level segmented bar (D3, D9)
        let level_labels = StyleLevel::ALL.map(StyleLevel::label);
        let level_tips_owned = StyleLevel::ALL.map(|lvl| {
            if lvl == cfg.level && switches_custom {
                format!(
                    "{} · Click again to reset Fine-tune switches",
                    lvl.instruction()
                )
            } else {
                lvl.instruction().to_owned()
            }
        });
        let level_tips = level_tips_owned.each_ref().map(String::as_str);
        let sel_level_idx = StyleLevel::ALL
            .iter()
            .position(|&l| l == cfg.level)
            .unwrap_or(2);
        let level_res = widgets::segmented(
            ui,
            p,
            "style_level_seg",
            &level_labels,
            Some(&level_tips),
            sel_level_idx,
            true,
            true,
        );
        #[cfg(test)]
        ui.ctx().data_mut(|d| {
            d.insert_temp(Id::new("style_level_seg_id"), level_res.response.id);
        });
        let next_hovered = level_res.hovered.map(|i| StyleLevel::ALL[i]);
        if next_hovered != prev_hovered {
            ui.ctx().data_mut(|d| d.insert_temp(hover_id, next_hovered));
            ui.ctx().request_repaint();
        }
        if let Some(idx) = level_res.clicked {
            let level = StyleLevel::ALL[idx];
            if level != cfg.level || switches_custom {
                actions.push(UiAction::StyleSetLevel { category, level });
            }
        }
    });
    view.tour_registry
        .register("style.cards", cards_scope.response.rect);
    view.tour_registry
        .register("settings.dictation_tone", cards_scope.response.rect);

    ui.add_space(12.0);

    // 3. Fine-tune disclosure (D4, D5)
    let mut fine_tune_body_toggled = false;
    let ft_sc = ui.scope(|ui| {
        widgets::frame_titled_disclosure(
            ui,
            p,
            "style_fine_tune",
            "Fine-tune",
            (!state.fine_tune_open && switches_custom).then_some("Customized"),
            &mut state.fine_tune_open,
            |ui, open| {
            if !open {
                let summary_resp = ui
                    .add(
                        Label::new(
                            RichText::new("Casing, punctuation, contractions, and filler words")
                                .size(12.0)
                                .color(p.muted),
                        )
                        .wrap()
                        .sense(Sense::hover()),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if summary_resp.hovered() && ui.input(|i| i.pointer.primary_clicked()) {
                    fine_tune_body_toggled = true;
                }
                return;
            }

            let lower_locked = cfg.level == StyleLevel::VeryCasual;
            let drop_locked_ex = cfg.level == StyleLevel::Excited;
            let drop_locked = lower_locked || drop_locked_ex;

            let mut lower = if lower_locked { true } else { cfg.lowercase_start };
            let mut drop_dot = if lower_locked {
                true
            } else if drop_locked_ex {
                false
            } else {
                cfg.drop_trailing_period
            };
            let mut keep_c = cfg.keep_contractions;
            let mut flags_changed = false;

            widgets::grouped_pref_row(
                ui,
                p,
                "Lowercase first letter",
                Some(if lower_locked {
                    "Set by Very casual"
                } else {
                    "\"sounds good\" instead of \"Sounds good\""
                }),
                None,
                if lower_locked { p.amber } else { p.muted },
                |ui| {
                    let resp = ui
                        .add_enabled_ui(!lower_locked, |ui| widgets::pill_toggle(ui, p, &mut lower))
                        .inner;
                    if !lower_locked && resp.changed() {
                        flags_changed = true;
                    }
                },
            );

            widgets::hline_soft(ui, p);

            widgets::grouped_pref_row(
                ui,
                p,
                "Drop final period",
                Some(if lower_locked {
                    "Set by Very casual"
                } else if drop_locked_ex {
                    "Replaced with ! by Excited"
                } else {
                    "On short one-line messages"
                }),
                None,
                if drop_locked { p.amber } else { p.muted },
                |ui| {
                    let resp = ui
                        .add_enabled_ui(!drop_locked, |ui| {
                            widgets::pill_toggle(ui, p, &mut drop_dot)
                        })
                        .inner;
                    if !drop_locked && resp.changed() {
                        flags_changed = true;
                    }
                },
            );

            widgets::hline_soft(ui, p);

            widgets::grouped_pref_row(
                ui,
                p,
                "Keep contractions",
                Some("I'll, can't, we're"),
                None,
                p.muted,
                |ui| {
                    if widgets::pill_toggle(ui, p, &mut keep_c).changed() {
                        flags_changed = true;
                    }
                },
            );

            if flags_changed {
                actions.push(UiAction::StyleSetFlags {
                    category,
                    lowercase_start: lower,
                    drop_trailing_period: drop_dot,
                    keep_contractions: keep_c,
                });
            }

            widgets::hline_soft(ui, p);

            let (filler_sub, filler_col, filler_sel, filler_enabled) = if view.settings.cleanup {
                ("Handled by AI cleanup", p.amber, 1usize, false)
            } else {
                (
                    "Only applies when AI cleanup is off",
                    p.muted,
                    usize::from(cfg.auto_cleanup != AutoCleanupLevel::None),
                    true,
                )
            };
            widgets::grouped_pref_row(
                ui,
                p,
                "Filler words (um, uh)",
                Some(filler_sub),
                None,
                filler_col,
                |ui| {
                    let res = widgets::segmented(
                        ui,
                        p,
                        "style_filler_words",
                        &["Keep", "Remove"],
                        None,
                        filler_sel,
                        false,
                        filler_enabled,
                    );
                    if let Some(idx) = res.clicked.filter(|&i| filler_enabled && i != filler_sel) {
                        actions.push(UiAction::StyleSetAutoCleanup {
                            category,
                            level: if idx == 0 {
                                AutoCleanupLevel::None
                            } else {
                                AutoCleanupLevel::Light
                            },
                        });
                    }
                },
            );
        },
        );
    });
    ui.ctx().data_mut(|d| d.insert_temp(Id::new("style_fine_tune_rect"), ft_sc.response.rect));
    if fine_tune_body_toggled {
        state.fine_tune_open = !state.fine_tune_open;
    }

    ui.add_space(12.0);

    // 4. Writing samples (D6, collapsed behind disclosure for 480x760 Compact fit)
    let samples = view.style_profile.samples_for(category);
    let samples_badge = format!("{} of {}", samples.len(), MAX_SAMPLES_PER_CATEGORY);
    let mut samples_body_toggled = false;

    let ws_sc = ui.scope(|ui| {
        widgets::frame_titled_disclosure(
            ui,
            p,
            "style_writing_samples",
            "Writing samples",
            Some(&samples_badge),
            &mut state.samples_open,
            |ui, open| {
            if !open {
                let summary = match samples.len() {
                    0 => "Add short examples of how you write in this context".to_owned(),
                    1 => "1 saved sample".to_owned(),
                    n => format!("{n} saved samples"),
                };
                let summary_resp = ui
                    .add(
                        Label::new(RichText::new(summary).size(12.0).color(p.muted))
                            .wrap()
                            .sense(Sense::hover()),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if summary_resp.hovered() && ui.input(|i| i.pointer.primary_clicked()) {
                    samples_body_toggled = true;
                }
                return;
            }

            if samples.is_empty() {
                ui.add(
                    Label::new(
                        RichText::new(
                            "Add a few messages you wrote yourself. Draftr matches their casing and punctuation, never their content.",
                        )
                        .size(12.5)
                        .color(p.muted),
                    )
                    .wrap(),
                );
                ui.add_space(8.0);
            } else {
                for (idx, sample) in samples.iter().enumerate() {
                    if idx > 0 {
                        ui.add_space(6.0);
                    }
                    Frame::default()
                        .fill(p.bg)
                        .stroke(Stroke::new(1.0_f32, p.line_soft()))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_top(|ui| {
                                let text_w = (ui.available_width() - 30.0).max(100.0);
                                ui.allocate_ui_with_layout(
                                    vec2(text_w, 0.0),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        ui.set_width(text_w);
                                        ui.add(
                                            Label::new(
                                                RichText::new(&sample.text)
                                                    .size(12.8)
                                                    .color(p.fg),
                                            )
                                            .wrap(),
                                        );
                                        ui.label(
                                            RichText::new(format!(
                                                "{} chars",
                                                sample.text.chars().count()
                                            ))
                                            .size(12.0)
                                            .color(p.faint),
                                        );
                                    },
                                );
                                if close_icon_btn(ui, p, None, 24.0, "Delete writing sample")
                                    .clicked()
                                {
                                    actions.push(UiAction::StyleRemoveSample(sample.id));
                                }
                            });
                        });
                }
                ui.add_space(10.0);
            }

            if samples.len() < MAX_SAMPLES_PER_CATEGORY {
                let recent_sample = find_importable_history_sample(view, category, &samples);
                if let Some(recent_text) = recent_sample.as_deref() {
                    let snippet: String = if recent_text.chars().count() > 140 {
                        let head: String = recent_text.chars().take(139).collect();
                        format!("{head}…")
                    } else {
                        recent_text.to_owned()
                    };
                    Frame::default()
                        .fill(p.bg)
                        .stroke(Stroke::new(1.0_f32, p.line_soft()))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(10, 7))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.add(
                                Label::new(
                                    RichText::new(format!("Recent dictation: \"{snippet}\""))
                                        .size(12.0)
                                        .color(p.muted),
                                )
                                .wrap(),
                            );
                        });
                    ui.add_space(6.0);
                }
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                    let import_btn = widgets::primary_btn(
                        ui,
                        p,
                        "Use a recent dictation",
                        recent_sample.is_some(),
                    )
                    .on_disabled_hover_text("No recent dictation from this kind of app yet");
                    if let Some(recent_text) = recent_sample {
                        if import_btn.clicked() {
                            actions.push(UiAction::StyleImportSampleFromHistory {
                                category,
                                text: recent_text,
                            });
                        }
                    }
                    if widgets::secondary_btn(ui, p, "Paste your own", true).clicked() {
                        state.paste_open = !state.paste_open;
                    }
                });

                if state.paste_open {
                    ui.add_space(8.0);
                    let char_count = state.new_sample_text.chars().count();
                    let over_limit = char_count > MAX_SAMPLE_CHARS;
                    let counter_col = if over_limit {
                        p.rec
                    } else if char_count > 360 {
                        p.amber
                    } else {
                        p.muted
                    };

                    ui.add(
                        TextEdit::multiline(&mut state.new_sample_text)
                            .id(Id::new(STYLE_SAMPLE_ID))
                            .desired_width(f32::INFINITY)
                            .desired_rows(3)
                            .hint_text(
                                "Paste a short message, email, or reply you wrote (<= 400 chars)…",
                            ),
                    );
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                        let can_add = !state.new_sample_text.trim().is_empty() && !over_limit;
                        if widgets::primary_btn(ui, p, "Add sample", can_add).clicked() {
                            actions.push(UiAction::StyleAddSample {
                                category,
                                text: state.new_sample_text.clone(),
                            });
                        }
                        ui.label(
                            RichText::new(format!("{char_count}/{MAX_SAMPLE_CHARS} chars"))
                                .size(12.0)
                                .color(counter_col),
                        );
                    });
                }
            } else {
                ui.add(
                    Label::new(
                        RichText::new("5 of 5. Remove one to add another.")
                            .size(12.2)
                            .color(p.muted),
                    )
                    .wrap(),
                );
            }
        },
        );
    });
    ui.ctx().data_mut(|d| d.insert_temp(Id::new("style_writing_samples_rect"), ws_sc.response.rect));
    if samples_body_toggled {
        state.samples_open = !state.samples_open;
    }
    if let Some(err) = &state.error {
        ui.add_space(6.0);
        ui.add(Label::new(RichText::new(err).size(12.0).color(p.rec)).wrap());
    }
}

/// Render App exceptions card inside Settings › Voice & AI Section 2 (D1, D8).
pub(super) fn render_app_exceptions_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut StyleUiState,
    actions: &mut Vec<UiAction>,
) {
    widgets::frame_titled_help(
        ui,
        p,
        "App exceptions",
        None,
        Some("Give one app its own AI tone. Applies to Dictate, Clean & Paste and when in-app AI cleanup is on."),
        false,
        |ui| {
            if !view.settings.cleanup {
                ui.add(
                    Label::new(
                        RichText::new("Applies to Dictate, Clean & Paste (in-app AI cleanup is off).")
                            .size(12.0)
                            .color(p.muted),
                    )
                    .wrap(),
                );
                ui.add_space(4.0);
                widgets::hline_soft(ui, p);
            }

            let mut auto_tone = view.settings.auto_app_tone;
            widgets::grouped_pref_row(
                ui,
                p,
                "Auto-match by app",
                Some("Auto-detect tone for apps without a custom rule below (custom rules always apply)"),
                None,
                p.muted,
                |ui| {
                    if widgets::pill_toggle(ui, p, &mut auto_tone).changed() {
                        actions.push(UiAction::SetAutoAppTone(auto_tone));
                    }
                },
            );

            let rules = &view.settings.app_tone_rules;
            if rules.is_empty() {
                widgets::hline_soft(ui, p);
                ui.add_space(6.0);
                let empty_msg = if view.settings.auto_app_tone {
                    "No custom app rules. Built-in app matching also picks an AI tone for recognized apps (Slack, Outlook, VS Code…); all apps still use their context above."
                } else {
                    "No custom app rules. Every app follows its context above."
                };
                ui.add(Label::new(RichText::new(empty_msg).size(12.2).color(p.muted)).wrap());
                ui.add_space(6.0);
            } else {
                for (idx, rule) in rules.iter().enumerate() {
                    widgets::hline_soft(ui, p);
                    let (sub, sub_col) = match rule_note(view, rule) {
                        RuleNote::Recipe(name) => (
                            format!("Overridden by Auto-Apply recipe “{name}” when AI cleanup is on."),
                            p.amber,
                        ),
                        RuleNote::Browser => (
                            "Browser-wide rule (overrides web apps across contexts)".to_owned(),
                            p.muted,
                        ),
                        RuleNote::Instead(cat, level) => (
                            format!(
                                "{} context · {} — App exception overrides context style when AI cleanup is on.",
                                cat.short_label(),
                                level.label()
                            ),
                            p.amber,
                        ),
                        RuleNote::With(cat, level) => (
                            format!("{} context · {}", cat.short_label(), level.label()),
                            p.muted,
                        ),
                    };
                    let app_name = &rule.app;
                    widgets::grouped_pref_row(
                        ui,
                        p,
                        app_name,
                        Some(&sub),
                        None,
                        sub_col,
                        |ui| {
                            let row_w = 186.0_f32.min(ui.available_width().max(116.0));
                            ui.allocate_ui_with_layout(
                                vec2(row_w, 28.0),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    let combo_w = (row_w - 36.0).max(80.0);
                                    let mut selected_tone = rule.tone;
                                    let cur_lbl = selected_tone.ui_label();
                                    let mut changed = false;
                                    widgets::bounded_combo(
                                        ui,
                                        ("app_tone_row", idx),
                                        cur_lbl,
                                        Some(cur_lbl),
                                        combo_w,
                                        |ui| {
                                            for &preset in &TonePreset::ALL {
                                                if ui
                                                    .selectable_value(
                                                        &mut selected_tone,
                                                        preset,
                                                        preset.ui_label(),
                                                    )
                                                    .changed()
                                                {
                                                    changed = true;
                                                }
                                            }
                                        },
                                    );
                                    if changed && selected_tone != rule.tone {
                                        actions.push(UiAction::UpdateAppToneRule {
                                            index: idx,
                                            tone: selected_tone,
                                        });
                                    }
                                    if close_icon_btn(
                                        ui,
                                        p,
                                        Some(Id::new(("app_tone_remove", idx))),
                                        28.0,
                                        &format!("Remove {app_name}"),
                                    )
                                    .clicked()
                                    {
                                        actions.push(UiAction::DeleteAppToneRule(idx));
                                    }
                                },
                            );
                        },
                    );
                }
            }

            widgets::hline_soft(ui, p);
            ui.add_space(8.0);

            // Inline Add row
            let mut submit_add = false;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                let avail = ui.available_width();
                let input_w = if avail >= 380.0 {
                    (avail - 206.0).clamp(130.0, 260.0)
                } else {
                    avail.max(120.0)
                };
                let app_resp = ui.add(
                    TextEdit::singleline(&mut state.exception_app_input)
                        .desired_width(input_w)
                        .hint_text("App name, e.g. Slack"),
                );
                if app_resp.changed() {
                    state.exception_error = None;
                }
                if app_resp.lost_focus()
                    && ui.input(|i| i.key_pressed(Key::Enter))
                    && !state.exception_app_input.trim().is_empty()
                {
                    submit_add = true;
                }

                let tone_lbl = state.exception_tone.ui_label();
                widgets::bounded_combo(
                    ui,
                    "style_exception_tone_add",
                    tone_lbl,
                    Some(tone_lbl),
                    120.0,
                    |ui| {
                        for &preset in &TonePreset::ALL {
                            ui.selectable_value(
                                &mut state.exception_tone,
                                preset,
                                preset.ui_label(),
                            );
                        }
                    },
                );

                if widgets::primary_btn(
                    ui,
                    p,
                    "Add",
                    !state.exception_app_input.trim().is_empty(),
                )
                .clicked()
                {
                    submit_add = true;
                }
            });

            if submit_add {
                actions.push(UiAction::AddAppToneRule {
                    app: state.exception_app_input.clone(),
                    tone: state.exception_tone,
                    source: ToneRuleSource::Style,
                });
            }

            if is_browser_app(&state.exception_app_input) {
                ui.add_space(4.0);
                ui.add(
                    Label::new(
                        RichText::new("Applies to all websites inside this browser.")
                            .size(12.0)
                            .color(p.amber),
                    )
                    .wrap(),
                );
            }

            let recent = recent_apps_without_rule(view);
            if !recent.is_empty() {
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    ui.label(RichText::new("Recent apps").size(12.0).color(p.muted));
                    for app_name in &recent {
                        let active = state.exception_app_input.eq_ignore_ascii_case(app_name);
                        if filter_chip(ui, p, app_name, None, None, active).clicked() {
                            state.exception_app_input = app_name.clone();
                            state.exception_error = None;
                        }
                    }
                });
            }

            if let Some(err) = state.exception_error.as_deref().filter(|s| !s.is_empty()) {
                ui.add_space(6.0);
                ui.add(Label::new(RichText::new(err).size(12.0).color(p.rec)).wrap());
            }
        },
    );
}

/// What an app rule does to the tone the app would have without it.
enum RuleNote<'a> {
    Recipe(&'a str),
    Browser,
    Instead(StyleCategory, StyleLevel),
    With(StyleCategory, StyleLevel),
}

fn rule_note<'a>(view: &UiView<'a>, rule: &crate::app_tone::AppToneRule) -> RuleNote<'a> {
    let ctx_cat = StyleCategory::from_app(&rule.app, None);
    let ctx_level = view.style_profile.config_for(ctx_cat).level;
    let default_level = CategoryStyleConfig::default_for(ctx_cat).level;
    let overrides_custom_default = rule.tone == TonePreset::Default && ctx_level != default_level;
    let auto_apply_recipe = view.transforms.recipes.iter().find(|r| {
        r.auto_apply_apps
            .iter()
            .any(|app| crate::app_tone::same_app_rule(app, &rule.app))
    });
    if let Some(recipe) = auto_apply_recipe.filter(|_| view.settings.cleanup) {
        RuleNote::Recipe(&recipe.name)
    } else if is_browser_app(&rule.app) {
        RuleNote::Browser
    } else if view.settings.cleanup
        && (app_tone_conflicts_with_level(rule.tone, ctx_level) || overrides_custom_default)
    {
        RuleNote::Instead(ctx_cat, ctx_level)
    } else {
        RuleNote::With(ctx_cat, ctx_level)
    }
}

fn find_importable_history_sample(
    view: &UiView<'_>,
    category: StyleCategory,
    existing: &[&crate::style_profile::WritingSample],
) -> Option<String> {
    importable_history_samples(view, category, existing, 1).pop()
}

/// Up to `most` things you said lately in this kind of app, the newest first.
fn importable_history_samples(
    view: &UiView<'_>,
    category: StyleCategory,
    existing: &[&crate::style_profile::WritingSample],
    most: usize,
) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let texts = view.history.iter().rev().take(20).filter_map(|entry| {
        let text = entry.text().trim();
        let chars = text.chars().count();
        if !(16..=MAX_SAMPLE_CHARS).contains(&chars) {
            return None;
        }
        if StyleCategory::from_app(&entry.app_name, None) != category {
            return None;
        }
        if existing.iter().any(|s| s.text.eq_ignore_ascii_case(text)) {
            return None;
        }
        Some(text)
    });
    for text in texts {
        if found.len() == most {
            break;
        }
        if !found.iter().any(|t| t.eq_ignore_ascii_case(text)) {
            found.push(text.to_owned());
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Page;
    use crate::dictionary::{AutoLearnSuggestion, DictSource, DictionaryEntry, DictionaryStore};
    use crate::storage::Settings;
    use crate::style_profile::{StyleCategory, StyleLevel};
    use crate::theme::ThemeId;
    use crate::ui::{make_test_view, test_stores};

    fn linearize_channel(c: u8) -> f64 {
        let s = f64::from(c) / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    }

    #[test]
    fn rewrite_model_label_distinguishes_start_failure_from_running_and_idle() {
        use crate::{local_llm::LOCAL_LLM_CATALOG, storage::LocalAiBackend};

        let model = &LOCAL_LLM_CATALOG[0];
        let installed = [model.id.to_owned()].into_iter().collect();
        let ollama = ["qwen:test".to_owned()];
        let mut settings = Settings {
            local_ai_backend: LocalAiBackend::Auto,
            local_ai_model_id: model.id.to_owned(),
            local_model: ollama[0].clone(),
            ..Default::default()
        };
        let mut status = test_stores().local_llm_status.clone();
        status.runtime_installed = true;
        status.last_error = Some("internal runtime error details".into());

        let label = rewrite_model_label(&settings, &status, &installed, Some(&ollama));
        assert!(label.contains("couldn’t start"), "{label}");
        assert!(label.contains("Ollama available") && label.contains(&ollama[0]), "{label}");
        assert!(!label.contains("internal runtime error details"), "{label}");
        let label = rewrite_model_label(&settings, &status, &installed, None);
        assert!(label.contains("couldn’t start") && !label.contains("Ollama available"), "{label}");

        settings.local_ai_backend = LocalAiBackend::BuiltIn;
        let label = rewrite_model_label(&settings, &status, &installed, Some(&ollama));
        assert!(label.contains("couldn’t start") && !label.contains("Ollama"), "{label}");

        status.last_error = None;
        let label = rewrite_model_label(&settings, &status, &installed, None);
        assert!(label.contains("starts on demand") && label.contains(model.name), "{label}");
        status.running = true;
        status.model_id = Some(model.id.to_owned());
        let label = rewrite_model_label(&settings, &status, &installed, None);
        assert!(label.contains("running") && label.contains(model.name), "{label}");
    }

    fn contrast(a: Color32, b: Color32) -> f64 {
        let lum = |c: Color32| {
            0.2126 * linearize_channel(c.r())
                + 0.7152 * linearize_channel(c.g())
                + 0.0722 * linearize_channel(c.b())
        };
        let (hi, lo) = if lum(a) >= lum(b) {
            (lum(a), lum(b))
        } else {
            (lum(b), lum(a))
        };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn dictionary_sort_and_filter_logic_handles_all_modes() {
        let entries = vec![
            DictionaryEntry {
                id: 1,
                wrong: "drafter".into(),
                right: "Draftr".into(),
                case_sensitive: false,
                starred: false,
                source: DictSource::Manual,
                hits: 12,
                preset_pack: String::new(), created_unix: 100,
            },
            DictionaryEntry {
                id: 2,
                wrong: "parakeet".into(),
                right: "Parakeet".into(),
                case_sensitive: false,
                starred: true,
                source: DictSource::AutoLearned,
                hits: 3,
                preset_pack: String::new(), created_unix: 300,
            },
            DictionaryEntry {
                id: 3,
                wrong: "".into(),
                right: "antigravity".into(),
                case_sensitive: false,
                starred: false,
                source: DictSource::Manual,
                hits: 0,
                preset_pack: String::new(), created_unix: 200,
            },
        ];

        // StarredFirst places starred id=2 first, then higher hits id=1, then id=3
        let starred_first: Vec<u64> =
            filter_and_sort_dictionary(&entries, "", false, DictionarySort::StarredFirst)
                .into_iter()
                .map(|e| e.id)
                .collect();
        assert_eq!(starred_first, vec![2, 1, 3]);

        // Newest orders by created_unix desc
        let newest: Vec<u64> =
            filter_and_sort_dictionary(&entries, "", false, DictionarySort::Newest)
                .into_iter()
                .map(|e| e.id)
                .collect();
        assert_eq!(newest, vec![2, 3, 1]);

        // Alpha orders by case-insensitive `right`
        let alpha: Vec<u64> =
            filter_and_sort_dictionary(&entries, "", false, DictionarySort::Alpha)
                .into_iter()
                .map(|e| e.id)
                .collect();
        assert_eq!(alpha, vec![3, 1, 2]);

        // Query matches wrong or right, and only_starred filters cleanly
        assert_eq!(
            filter_and_sort_dictionary(&entries, "drafter", false, DictionarySort::Alpha).len(),
            1
        );
        assert_eq!(
            filter_and_sort_dictionary(&entries, "", true, DictionarySort::Alpha)
                .into_iter()
                .map(|e| e.id)
                .collect::<Vec<_>>(),
            vec![2]
        );
    }

    #[test]
    fn style_preview_inputs_proof_diff_and_example_apps_are_honest() {
        use crate::style_profile::{apply_deterministic_style, level_preset, AutoCleanupLevel, CategoryStyleConfig};

        // 1. All 13 example apps map back to their own StyleCategory via StyleCategory::from_app.
        let mut total_apps = 0usize;
        for category in StyleCategory::ALL {
            let apps = style_category_example_apps(category);
            assert!(!apps.is_empty(), "{} must list example apps", category.label());
            total_apps += apps.len();
            for &app in apps {
                assert_eq!(
                    StyleCategory::from_app(app, None),
                    category,
                    "example app {app:?} did not map back to {:?}",
                    category
                );
            }
        }
        assert_eq!(total_apps, 13, "expected 13 total example apps across 5 categories");

        // 2. All 5 default_style_preview_input strings strip " um " cleanly without mangling commas
        //    and change visibly across levels and switches.
        for category in StyleCategory::ALL {
            let input = default_style_preview_input(category);
            assert!(input.contains(" um "), "{:?} input must contain bare ' um ': {input}", category);

            let make_cfg = |level: StyleLevel, auto_cleanup: AutoCleanupLevel| {
                let (lowercase_start, drop_trailing_period, keep_contractions) = level_preset(level);
                CategoryStyleConfig {
                    category,
                    level,
                    auto_cleanup,
                    lowercase_start,
                    drop_trailing_period,
                    keep_contractions,
                }
            };

            let neutral_keep_um = apply_deterministic_style(input, &make_cfg(StyleLevel::Neutral, AutoCleanupLevel::None));
            let neutral_strip_um = apply_deterministic_style(input, &make_cfg(StyleLevel::Neutral, AutoCleanupLevel::Light));
            assert!(neutral_keep_um.contains("um"), "{:?} None must keep 'um'", category);
            assert!(!neutral_strip_um.to_ascii_lowercase().contains(" um "), "{:?} Light must strip ' um '", category);
            assert!(!neutral_strip_um.contains(",,"), "{:?} must not mangle commas: {neutral_strip_um}", category);
            assert!(!neutral_strip_um.contains(" ,"), "{:?} must not leave stray comma spacing: {neutral_strip_um}", category);

            let vc = apply_deterministic_style(input, &make_cfg(StyleLevel::VeryCasual, AutoCleanupLevel::Light));
            let casual = apply_deterministic_style(input, &make_cfg(StyleLevel::Casual, AutoCleanupLevel::Light));
            let formal = apply_deterministic_style(input, &make_cfg(StyleLevel::Formal, AutoCleanupLevel::Light));
            let excited = apply_deterministic_style(input, &make_cfg(StyleLevel::Excited, AutoCleanupLevel::Light));

            assert_ne!(vc, casual, "{:?}: VeryCasual vs Casual must differ", category);
            assert_ne!(casual, neutral_strip_um, "{:?}: Casual vs Neutral must differ", category);
            assert_ne!(neutral_strip_um, formal, "{:?}: Neutral vs Formal must differ", category);
            assert_ne!(neutral_strip_um, excited, "{:?}: Neutral vs Excited must differ", category);
            assert!(excited.ends_with('!'), "{:?}: Excited must end with '!': {excited}", category);

            // lowercase_start = true at Neutral produces lowercase preview.
            let mut neutral_lower = make_cfg(StyleLevel::Neutral, AutoCleanupLevel::Light);
            neutral_lower.lowercase_start = true;
            let lower_out = apply_deterministic_style(input, &neutral_lower);
            assert!(
                lower_out.chars().next().is_some_and(char::is_lowercase),
                "{:?}: lowercase_start at Neutral must lowercase start: {lower_out}",
                category
            );
        }

        // 3. compute_proof_diff coalesces "I'll" -> "I will", detects bare "um" -> "(removed)",
        //    casing and period changes, and populates extra_count past 3 pairs.
        let other_input = default_style_preview_input(StyleCategory::Other);
        let formal_other = apply_deterministic_style(
            other_input,
            &CategoryStyleConfig {
                category: StyleCategory::Other,
                level: StyleLevel::Formal,
                auto_cleanup: AutoCleanupLevel::Light,
                lowercase_start: false,
                drop_trailing_period: false,
                keep_contractions: false,
            },
        );
        let diff = compute_proof_diff(other_input, &formal_other);
        assert_eq!(
            diff.pairs,
            vec![
                ("I'll".to_owned(), "I will".to_owned()),
                ("um".to_owned(), "(removed)".to_owned()),
            ]
        );
        assert_eq!(diff.extra_count, 0);
        assert!(diff.words.iter().any(|(w, c)| w == "I" && *c));
        assert!(diff.words.iter().any(|(w, c)| w == "will" && *c));
        assert!(diff.words.iter().any(|(w, c)| w == "Sounds" && !*c));

        // Four distinct changes: casing ("Sounds"->"sounds"), contraction ("I'll"->"I will"),
        // filler ("um"->"(removed)"), and period drop ("lunch."->"lunch") -> 3 pairs + extra_count == 1.
        let four_changes = apply_deterministic_style(
            other_input,
            &CategoryStyleConfig {
                category: StyleCategory::Other,
                level: StyleLevel::VeryCasual,
                auto_cleanup: AutoCleanupLevel::Light,
                lowercase_start: true,
                drop_trailing_period: true,
                keep_contractions: false,
            },
        );
        let diff4 = compute_proof_diff(other_input, &four_changes);
        assert_eq!(diff4.pairs.len(), 3);
        assert_eq!(diff4.extra_count, 1);
        assert_eq!(diff4.pairs[0], ("Sounds".to_owned(), "sounds".to_owned()));
        assert_eq!(diff4.pairs[1], ("I'll".to_owned(), "I will".to_owned()));
        assert_eq!(diff4.pairs[2], ("um".to_owned(), "(removed)".to_owned()));
        assert!(diff4.words.iter().any(|(w, c)| w == "lunch" && *c));

        // Unchanged text yields zero pairs and zero highlighted words.
        let unchanged = compute_proof_diff("Hello world.", "Hello world.");
        assert!(unchanged.pairs.is_empty());
        assert_eq!(unchanged.extra_count, 0);
        assert!(unchanged.words.iter().all(|(_, c)| !*c));
    }

    #[test]
    fn inline_highlight_meets_wcag_aa_across_all_18_themes() {
        for theme in ThemeId::ALL {
            let p = theme.palette();
            let tone_selected_fill = blend(p.surface, p.accent, 0.12);
            assert!(
                contrast(p.fg, tone_selected_fill) >= 4.5,
                "{}: selected dictation tone text must stay readable",
                theme.label(),
            );
            let (added_bg, removed_bg) = diff_highlight_fills(&p);
            let cr_add = contrast(p.fg, added_bg);
            let cr_rem = contrast(p.fg, removed_bg);
            assert!(
                cr_add >= 4.5,
                "{}: diff added fg vs fill = {cr_add:.2} (< 4.5)",
                theme.label()
            );
            assert!(
                cr_rem >= 4.5,
                "{}: diff removed fg vs fill = {cr_rem:.2} (< 4.5)",
                theme.label()
            );
            for (bg_name, bg) in [
                ("bg", p.bg),
                ("surface", p.surface),
                ("card_composite_bg", p.card_composite_bg()),
            ] {
                let cr_amber = contrast(p.amber, bg);
                assert!(
                    cr_amber >= 4.5,
                    "{}: p.amber on {bg_name} = {cr_amber:.2} (< 4.5)",
                    theme.label()
                );
            }
        }
    }

    #[test]
    fn snippet_templates_and_dynamic_variable_append_work() {
        let mut st = DictionaryUiState::default();
        apply_snippet_template(&mut st, &SNIPPET_STARTER_TEMPLATES[0]);
        assert!(st.snippet_composer_open);
        assert_eq!(st.snippet_trigger, "meeting intro");
        assert!(st.snippet_expansion.contains("{{date}}"));
        assert_eq!(st.snippet_format, SnippetFormat::RichHtml);
        assert_eq!(SNIPPET_DYNAMIC_VARS.len(), 6);

        let mut body = "Signed on".to_owned();
        append_snippet_variable(&mut body, "{{date}}");
        assert_eq!(body, "Signed on {{date}}");
    }

    #[test]
    fn personalize_screens_render_cleanly_at_wide_and_compact_and_register_tour_anchors() {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&egui::FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist", "serif"] {
            fonts
                .families
                .insert(egui::FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts);
        let p = ThemeId::BlueprintPaper.palette();
        let settings = Settings::default();
        let tour_registry = crate::tour::TourRegistry::new();

        let mut dict_store = DictionaryStore::default();
        let _ = dict_store.add_entry("drafter", "Draftr", false, DictSource::Manual);
        dict_store.suggestions.push(AutoLearnSuggestion {
            id: 99,
            wrong: "paraket".into(),
            right: "Parakeet".into(),
            app_name: "Slack".into(),
            count: 2,
            last_unix: 100,
        });

        let mut tf_ui = TransformsUiState {
            selected_recipe_id: "polish-clarify".into(),
            input_text: "um hello world".into(),
            ..Default::default()
        };
        let mut dict_ui = DictionaryUiState::default();
        let mut style_ui = StyleUiState::default();

        for width in [900.0_f32, 480.0_f32] {
            tour_registry.begin_frame();
            let mut actions = Vec::new();
            let view = UiView {
                time_secs: 1.0,
                dictionary: &dict_store,
                tour_registry: &tour_registry,
                ..make_test_view(Page::Transforms, &settings)
            };

            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        vec2(width, 760.0),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        tf_ui.editor.render_controls(ui, &p, &view, &mut tf_ui.input_text, &mut actions);
                        render_transforms(ui, &p, &view, &mut tf_ui, &mut actions);
                        render_dictionary_and_snippets(ui, &p, &view, &mut dict_ui, &mut actions);
                        render_style_tone_and_preferences(ui, &p, &view, &mut style_ui, &mut actions);
                        render_app_exceptions_card(ui, &p, &view, &mut style_ui, &mut actions);
                    });
                },
            );

            assert!(
                tour_registry.rect_of("transforms.grid").is_some(),
                "transforms.grid tour anchor missing at width={width}"
            );
            assert!(
                tour_registry.rect_of("dictionary.add").is_some(),
                "dictionary.add tour anchor missing at width={width}"
            );
            assert!(
                tour_registry.rect_of("style.cards").is_some(),
                "style.cards tour anchor missing at width={width}"
            );
            assert!(
                tour_registry.rect_of("settings.dictation_tone").is_some(),
                "settings.dictation_tone tour anchor missing at width={width}"
            );
        }

        // Also exercise Custom Transform creator + Snippets tab at compact width (480x760)
        tf_ui.editor.manage_recipes = true;
        tf_ui.creating_custom = true;
        dict_ui.tab = DictionaryTab::Snippets;
        apply_snippet_template(&mut dict_ui, &SNIPPET_STARTER_TEMPLATES[0]);
        tour_registry.begin_frame();
        let mut actions = Vec::new();
        let view = UiView {
            time_secs: 2.0,
            dictionary: &dict_store,
            tour_registry: &tour_registry,
            ..make_test_view(Page::Dictionary, &settings)
        };
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(480.0, 760.0),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    tf_ui.editor.render_controls(ui, &p, &view, &mut tf_ui.input_text, &mut actions);
                    render_transforms(ui, &p, &view, &mut tf_ui, &mut actions);
                    render_dictionary_and_snippets(ui, &p, &view, &mut dict_ui, &mut actions);
                });
            },
        );
        assert!(tour_registry.rect_of("transforms.grid").is_some());
        assert!(tour_registry.rect_of("dictionary.add").is_some());
    }

    fn render_style_for_test(
        ui: &mut Ui,
        p: &Palette,
        view: &UiView<'_>,
        state: &mut StyleUiState,
        actions: &mut Vec<UiAction>,
    ) {
        widgets::frame_titled(ui, p, "AI rewording", None, false, |ui| {
            render_ai_rewording_row(ui, p, view, "style_ai_rewording", actions);
        });
        ui.add_space(12.0);
        render_style_tone_and_preferences(ui, p, view, state, actions);
        ui.add_space(12.0);
        render_app_exceptions_card(ui, p, view, state, actions);
    }

    #[test]
    fn style_screen_honesty_locks_compare_drawer_and_app_exceptions_work_across_widths() {
        use crate::app_tone::AppToneRule;
        use crate::style_profile::StyleProfileStore;
        use eframe::egui::{pos2, Event, Modifiers};

        fn collect_texts(shape: &egui::epaint::Shape, out: &mut Vec<(String, egui::Rect)>) {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    out.push((
                        t.galley.text().to_owned(),
                        egui::Rect::from_min_size(t.pos, t.galley.size()),
                    ));
                }
                egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| collect_texts(s, out)),
                _ => {}
            }
        }

        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&egui::FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist", "brand", "serif"] {
            fonts
                .families
                .insert(egui::FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts);
        let p = ThemeId::ClassicBlueprint.palette();
        let tour_registry = crate::tour::TourRegistry::new();

        // Test helper to run render_style_for_test and collect texts + actions.
        let run_style = |settings: &Settings,
                         style_profile: &StyleProfileStore,
                         state: &mut StyleUiState,
                         width: f32,
                         events: Vec<Event>| {
            tour_registry.begin_frame();
            let mut actions = Vec::new();
            let view = UiView {
                time_secs: 1.0,
                style_profile,
                tour_registry: &tour_registry,
                ..make_test_view(Page::Settings, settings)
            };
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        pos2(0.0, 0.0),
                        vec2(width, 1600.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            render_style_for_test(ui, &p, &view, state, &mut actions);
                        });
                    });
                },
            );
            let mut texts = Vec::new();
            out.shapes
                .iter()
                .for_each(|c| collect_texts(&c.shape, &mut texts));
            (texts, actions)
        };

        let click_at = |settings: &Settings,
                        style_profile: &StyleProfileStore,
                        state: &mut StyleUiState,
                        width: f32,
                        pos: egui::Pos2| {
            let _ = run_style(
                settings,
                style_profile,
                state,
                width,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
            run_style(
                settings,
                style_profile,
                state,
                width,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: Modifiers::NONE,
                    },
                ],
            )
            .1
        };

        // 1. Wide & Compact layout checks, missing-glyph guard, AI-cleanup-ON footnote, and [Tone ▾] [×] order.
        let mut settings_on = Settings {
            cleanup: true,
            app_tone_rules: vec![AppToneRule {
                app: "Slack".into(),
                tone: TonePreset::Polished,
            }],
            ..Settings::default()
        };
        let mut profile = StyleProfileStore::default();
        profile.config_for_mut(StyleCategory::WorkMessages).level = StyleLevel::Casual;
        let mut state = StyleUiState {
            fine_tune_open: true,
            ..Default::default()
        };

        for width in [900.0_f32, 480.0_f32] {
            let (texts, _) = run_style(&settings_on, &profile, &mut state, width, Vec::new());
            let joined: String = texts
                .iter()
                .map(|(t, _)| t.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            assert!(tour_registry.rect_of("style.cards").is_some());
            assert!(tour_registry.rect_of("settings.dictation_tone").is_some());
            assert!(!joined.contains("Auto Cleanup Level"));
            assert!(joined.contains("Fine-tune"));
            assert!(joined.contains("Previews instant local formatting; AI rewording also applies when dictating."));
            assert!(joined.contains("Handled by AI cleanup"));
            assert!(joined.contains("App exception overrides context style when AI cleanup is on."));
            assert!(!joined.contains("the AI gets both"));
            for (t, _) in &texts {
                assert!(
                    !t.contains('\u{25b8}') && !t.contains('\u{25be}') && !t.contains('\u{2713}'),
                    "Unexpected missing-glyph unicode at width={width}: {t:?}"
                );
            }

            // App exception row keeps [Tone ▾] [×] left-to-right order (combo left of remove button).
            let tone_rect = texts
                .iter()
                .find(|(t, _)| t == "Polished")
                .map(|(_, r)| *r)
                .expect("App exception tone combo must render");
            let remove_rect = ctx
                .read_response(Id::new(("app_tone_remove", 0usize)))
                .map(|r| r.rect)
                .expect("App exception remove button response must exist");
            assert!(
                tone_rect.right() < remove_rect.left(),
                "App exception row must keep [Tone ▾] left of [×] at width={width}: tone={tone_rect:?}, remove={remove_rect:?}"
            );
        }

        // Explicit `Default` rule with customized Email level also surfaces the override explanation.
        {
            let default_override_settings = Settings {
                app_tone_rules: vec![AppToneRule {
                    app: "Outlook".into(),
                    tone: TonePreset::Default,
                }],
                ..settings_on.clone()
            };
            let mut email_custom_profile = profile.clone();
            email_custom_profile.config_for_mut(StyleCategory::Email).level = StyleLevel::Casual;
            let (ov_texts, _) = run_style(
                &default_override_settings,
                &email_custom_profile,
                &mut state,
                900.0,
                Vec::new(),
            );
            let ov_joined: String = ov_texts
                .iter()
                .map(|(t, _)| t.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            assert!(
                ov_joined.contains("Email context · Casual — App exception overrides context style when AI cleanup is on."),
                "Expected explicit Default override copy in: {ov_joined}"
            );
        }

        // 2. Explore five AI rewrites drawer open/close lifecycle, deterministic preview, preview seeding, and running disable.
        let (texts, _) = run_style(&settings_on, &profile, &mut state, 900.0, Vec::new());
        let joined_closed: String = texts
            .iter()
            .map(|(t, _)| t.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(joined_closed.contains("Original: "));
        state.preview_input = "Please check the draft before 4pm.".into();
        let drawer_pos = texts
            .iter()
            .find(|(t, _)| t == "Explore five AI rewrites")
            .map(|(_, r)| r.center())
            .expect("Drawer header must render");
        let open_actions = click_at(&settings_on, &profile, &mut state, 900.0, drawer_pos);
        assert!(state.tone_comparison.open);
        assert_eq!(state.tone_comparison.source, "Please check the draft before 4pm.");
        assert!(open_actions
            .iter()
            .any(|a| matches!(a, UiAction::RefreshStyleAiStatus)));
        state.preview_input.clear();
        state.tone_comparison.source.clear();

        // Deterministic preview appears before AI runs, and row text is non-selectable (no duplicate radios).
        let (open_texts, _) = run_style(&settings_on, &profile, &mut state, 900.0, Vec::new());
        let open_joined: String = open_texts
            .iter()
            .map(|(t, _)| t.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(open_joined.contains("Compare live AI rewrites across all five tone levels for any sample sentence."));
        assert!(open_joined.contains("sounds good, I'll follow up after lunch"));
        assert!(open_joined.contains("Sounds good, I will follow up after lunch."));
        let formal_pos = open_texts
            .iter()
            .find(|(t, _)| t == "Formal")
            .map(|(_, r)| r.center())
            .expect("Formal drawer row must render");
        let pick_actions = click_at(&settings_on, &profile, &mut state, 900.0, formal_pos);
        assert!(
            !pick_actions.iter().any(|a| matches!(a, UiAction::StyleSetLevel { .. })),
            "Drawer rows must not duplicate StyleLevel radio selection"
        );

        // Collapsed Fine-tune displays a "Customized" hint when switches diverge from the preset,
        // and omits it when switches match the active level preset.
        state.fine_tune_open = false;
        let (default_collapsed_texts, _) = run_style(&settings_on, &profile, &mut state, 900.0, Vec::new());
        assert!(
            !default_collapsed_texts.iter().any(|(t, _)| t == "Customized"),
            "Collapsed Fine-tune must not show Customized when switches match the preset"
        );
        let mut custom_profile = profile.clone();
        custom_profile.config_for_mut(StyleCategory::Other).keep_contractions =
            !super::level_preset(StyleLevel::Neutral).2;
        let (custom_texts, _) = run_style(&settings_on, &custom_profile, &mut state, 900.0, Vec::new());
        assert!(
            custom_texts.iter().any(|(t, _)| t == "Customized"),
            "Collapsed Fine-tune should show Customized hint when switches diverge"
        );
        state.fine_tune_open = true;

        // While running, Generate all five is disabled.
        state.tone_comparison.source = "Please check this update.".into();
        state.tone_comparison.running = true;
        let (running_texts, _) = run_style(&settings_on, &profile, &mut state, 900.0, Vec::new());
        let gen_pos = running_texts
            .iter()
            .find(|(t, _)| t == "Generate all five")
            .map(|(_, r)| r.center())
            .expect("Generate all five must render while running");
        let gen_actions = click_at(&settings_on, &profile, &mut state, 900.0, gen_pos);
        assert!(
            !gen_actions
                .iter()
                .any(|a| matches!(a, UiAction::StartToneComparison { .. })),
            "Generate all five must be disabled while running"
        );
        state.tone_comparison.running = false;

        // Closing drawer emits CancelToneComparison.
        let (open_texts2, _) = run_style(&settings_on, &profile, &mut state, 900.0, Vec::new());
        let drawer_pos2 = open_texts2
            .iter()
            .find(|(t, _)| t == "Explore five AI rewrites")
            .map(|(_, r)| r.center())
            .unwrap();
        let close_actions = click_at(&settings_on, &profile, &mut state, 900.0, drawer_pos2);
        assert!(!state.tone_comparison.open);
        assert!(close_actions
            .iter()
            .any(|a| matches!(a, UiAction::CancelToneComparison)));

        // 3. Forced locks at VeryCasual and Excited suppress StyleSetFlags on toggle click.
        state.tone_comparison.open = false;
        for forced_level in [StyleLevel::VeryCasual, StyleLevel::Excited] {
            profile.config_for_mut(StyleCategory::Other).level = forced_level;
            profile.config_for_mut(StyleCategory::Other).normalize_forced_flags();
            let (l_texts, _) = run_style(&settings_on, &profile, &mut state, 900.0, Vec::new());
            let lock_lbl = if forced_level == StyleLevel::VeryCasual {
                "Set by Very casual"
            } else {
                "Replaced with ! by Excited"
            };
            let lock_y = l_texts
                .iter()
                .find(|(t, _)| t == lock_lbl)
                .map(|(_, r)| r.center().y)
                .expect("Forced switch lock subtitle must render");
            let toggle_pos = pos2(850.0, lock_y);
            let lock_actions = click_at(&settings_on, &profile, &mut state, 900.0, toggle_pos);
            assert!(
                !lock_actions
                    .iter()
                    .any(|a| matches!(a, UiAction::StyleSetFlags { .. })),
                "Locked switch at {forced_level:?} must not emit StyleSetFlags"
            );
        }

        // 4. AI cleanup OFF pauses App exceptions, suppresses conflicts, and preserves saved Medium until toggled.
        settings_on.cleanup = false;
        profile.config_for_mut(StyleCategory::Other).level = StyleLevel::Neutral;
        profile.config_for_mut(StyleCategory::Other).auto_cleanup = AutoCleanupLevel::Medium;
        let (off_texts, off_actions) = run_style(&settings_on, &profile, &mut state, 900.0, Vec::new());
        let off_joined: String = off_texts
            .iter()
            .map(|(t, _)| t.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(off_joined.contains("Applies to Dictate, Clean & Paste (in-app AI cleanup is off)."));
        assert!(!off_joined.contains("AI tone and context level disagree"));
        assert!(
            !off_actions
                .iter()
                .any(|a| matches!(a, UiAction::StyleSetAutoCleanup { .. })),
            "Rendering saved Medium must not mutate or emit StyleSetAutoCleanup"
        );

        // 5. All 6 conflict pairs trigger conflict detection, non-conflicting pairs do not.
        let conflicts = [
            (TonePreset::Casual, StyleLevel::Formal),
            (TonePreset::Polished, StyleLevel::VeryCasual),
            (TonePreset::Polished, StyleLevel::Casual),
            (TonePreset::Polished, StyleLevel::Excited),
            (TonePreset::Technical, StyleLevel::VeryCasual),
            (TonePreset::Technical, StyleLevel::Excited),
        ];
        for tone in TonePreset::ALL {
            for level in StyleLevel::ALL {
                let expected = conflicts.contains(&(tone, level));
                assert_eq!(
                    app_tone_conflicts_with_level(tone, level),
                    expected,
                    "Mismatch for ({tone:?}, {level:?})"
                );
            }
        }

        // 6. Writing samples disclosure + save-rollback error visibility while collapsed,
        //    empty state, disabled/enabled import, Paste your own toggle, and 5-of-5 cap.
        state.error = Some("Could not save writing preferences. Try again.".into());
        let (collapsed_texts, _) = run_style(&settings_on, &profile, &mut state, 900.0, Vec::new());
        assert!(!state.samples_open);
        assert!(
            collapsed_texts.iter().any(|(t, _)| t == "Could not save writing preferences. Try again."),
            "Save-rollback error must stay visible even while Writing samples is collapsed"
        );
        state.error = None;
        let samples_pos = collapsed_texts
            .iter()
            .find(|(t, _)| t == "Writing samples")
            .map(|(_, r)| r.center())
            .expect("Writing samples disclosure header must render");
        let _ = click_at(&settings_on, &profile, &mut state, 900.0, samples_pos);
        assert!(state.samples_open, "Clicking Writing samples must expand disclosure");

        let (ws_texts, _) = run_style(&settings_on, &profile, &mut state, 900.0, Vec::new());
        let ws_joined: String = ws_texts
            .iter()
            .map(|(t, _)| t.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(ws_joined.contains("Add a few messages you wrote yourself. Draftr matches their casing and punctuation, never their content."));
        let use_recent_pos = ws_texts
            .iter()
            .find(|(t, _)| t == "Use a recent dictation")
            .map(|(_, r)| r.center())
            .expect("Use a recent dictation button must render");
        let disabled_import_actions = click_at(&settings_on, &profile, &mut state, 900.0, use_recent_pos);
        assert!(
            !disabled_import_actions
                .iter()
                .any(|a| matches!(a, UiAction::StyleImportSampleFromHistory { .. })),
            "Use a recent dictation must be disabled with no matching history"
        );
        let paste_pos = ws_texts
            .iter()
            .find(|(t, _)| t == "Paste your own")
            .map(|(_, r)| r.center())
            .expect("Paste your own button must render");
        let _ = click_at(&settings_on, &profile, &mut state, 900.0, paste_pos);
        assert!(state.paste_open, "Clicking Paste your own must open paste composer");
        let (paste_texts, _) = run_style(&settings_on, &profile, &mut state, 900.0, Vec::new());
        assert!(paste_texts.iter().any(|(t, _)| t == "Add sample"));

        // 5-of-5 limit hides composer and displays cap message.
        for n in 1..=5 {
            profile
                .add_sample(
                    StyleCategory::Other,
                    &format!("Sample writing note number {n} for testing."),
                    100 + n,
                )
                .unwrap();
        }
        let (full_texts, _) = run_style(&settings_on, &profile, &mut state, 900.0, Vec::new());
        let full_joined: String = full_texts
            .iter()
            .map(|(t, _)| t.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(full_joined.contains("5 of 5"));
        assert!(full_joined.contains("5 of 5. Remove one to add another."));

        // 7. Proof preview & drawer preview preserve saved `view.settings.vocab` ("Draftr, GitHub, um")
        //    under VeryCasual (lowercase_start=true) while stripping unsaved filler "Uh".
        state.tone_comparison.open = true;
        state.preview_input = "Uh, Draftr and GitHub keep um.".into();
        state.tone_comparison.source = "Uh, Draftr and GitHub keep um.".into();
        let mut vocab_settings = settings_on.clone();
        vocab_settings.vocab = "Draftr, GitHub, um".into();
        let mut vocab_profile = StyleProfileStore::default();
        {
            let cfg = vocab_profile.config_for_mut(StyleCategory::Other);
            cfg.level = StyleLevel::VeryCasual;
            cfg.lowercase_start = true;
            cfg.drop_trailing_period = true;
        }
        let (vocab_texts, _) = run_style(&vocab_settings, &vocab_profile, &mut state, 900.0, Vec::new());
        let vocab_joined: String = vocab_texts
            .iter()
            .map(|(t, _)| t.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            vocab_joined.contains("Draftr and GitHub keep um"),
            "Proof preview must preserve saved vocab Draftr/GitHub/um: {vocab_joined}"
        );

        // 8. Recent dictation snippet preview before import + Keep words vs Tighten explanation.
        let clean_settings_hist = Settings {
            cleanup: true,
            ..Settings::default()
        };
        let empty_profile = StyleProfileStore::default();
        let sample_history = vec![crate::storage::HistoryEntry {
            cleaned: "Please send the updated timeline before Friday.".into(),
            app_name: "Notepad.exe".into(),
            ..Default::default()
        }];
        let mut hist_state = StyleUiState {
            samples_open: true,
            ..Default::default()
        };
        let mut hist_actions = Vec::new();
        let hist_view = UiView {
            history: &sample_history,
            time_secs: 1.0,
            style_profile: &empty_profile,
            tour_registry: &tour_registry,
            ..make_test_view(Page::Settings, &clean_settings_hist)
        };
        let hist_out = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(760.0, 1400.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_ai_rewording_row(ui, &p, &hist_view, "test_reword_seg", &mut hist_actions);
                    render_style_for_test(ui, &p, &hist_view, &mut hist_state, &mut hist_actions);
                });
            },
        );
        let mut hist_texts = Vec::new();
        hist_out
            .shapes
            .iter()
            .for_each(|c| collect_texts(&c.shape, &mut hist_texts));
        let hist_joined: String = hist_texts
            .iter()
            .map(|(t, _)| t.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            hist_joined.contains("Keep words preserves your phrasing; Tighten trims rambling words without inventing meaning."),
            "Expected Keep words vs Tighten explanation in: {hist_joined}"
        );
        assert!(
            hist_joined.contains("Recent dictation: \"Please send the updated timeline before Friday.\""),
            "Expected recent dictation snippet preview before import in: {hist_joined}"
        );
    }

    #[test]
    fn dictionary_ui_renders_word_first_empty_state_edit_undo_and_filters_desk_and_compact() {
        use eframe::egui::{pos2, Event, Modifiers};

        fn collect_texts(shape: &egui::epaint::Shape, out: &mut Vec<(String, egui::Rect)>) {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    out.push((
                        t.galley.text().to_owned(),
                        egui::Rect::from_min_size(t.pos, t.galley.size()),
                    ));
                }
                egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| collect_texts(s, out)),
                _ => {}
            }
        }

        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        if let Some(prop) = fonts.families.get(&egui::FontFamily::Proportional).cloned() {
            for fam in ["semibold", "humanist", "brand", "serif"] {
                fonts
                    .families
                    .insert(egui::FontFamily::Name(fam.into()), prop.clone());
            }
        }
        ctx.set_fonts(fonts);
        let p = ThemeId::ClassicBlueprint.palette();
        let tour_registry = crate::tour::TourRegistry::new();

        let run_dict = |settings: &Settings,
                        dict_store: &DictionaryStore,
                        state: &mut DictionaryUiState,
                        width: f32,
                        events: Vec<Event>| {
            tour_registry.begin_frame();
            let mut actions = Vec::new();
            let view = UiView {
                time_secs: 1.0,
                dictionary: dict_store,
                tour_registry: &tour_registry,
                ..make_test_view(Page::Dictionary, settings)
            };
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        pos2(0.0, 0.0),
                        vec2(width, 1200.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            render_dictionary_and_snippets(ui, &p, &view, state, &mut actions);
                        });
                    });
                },
            );
            let mut texts = Vec::new();
            out.shapes
                .iter()
                .for_each(|c| collect_texts(&c.shape, &mut texts));
            (texts, actions)
        };

        let click_at = |settings: &Settings,
                        dict_store: &DictionaryStore,
                        state: &mut DictionaryUiState,
                        width: f32,
                        pos: egui::Pos2| {
            let _ = run_dict(
                settings,
                dict_store,
                state,
                width,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
            run_dict(
                settings,
                dict_store,
                state,
                width,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: Modifiers::NONE,
                    },
                ],
            )
            .1
        };

        // 1. Empty state at Desk (900) and Compact (480): intro banner removed, search/sort hidden, word-first order.
        let settings = Settings {
            auto_learn_edits: true,
            ..Default::default()
        };
        let empty_dict = DictionaryStore::default();
        let mut state = DictionaryUiState::default();
        for width in [900.0_f32, 480.0_f32] {
            let (texts, _) = run_dict(&settings, &empty_dict, &mut state, width, vec![]);
            let joined: String = texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join("\n");
            assert!(!joined.contains("Teach Draftr your names"), "Redundant intro banner must be removed");
            assert!(joined.contains("Auto-learn: ON"), "Expected Auto-learn: ON status badge");
            assert!(!joined.contains("Starred"), "Search/Filter/Sort toolbar must hide when empty");
            assert!(!joined.contains("Clear filters"), "Clear filters must not show when store is empty");
            assert!(tour_registry.rect_of("dictionary.add").is_some(), "Tour anchor missing at width={width}");

            let right_lbl = texts
                .iter()
                .find(|(t, _)| t == "Word / correct spelling")
                .map(|(_, r)| *r)
                .expect("Word / correct spelling label missing");
            let wrong_lbl = texts
                .iter()
                .find(|(t, _)| t == "Misheard as (optional)")
                .map(|(_, r)| *r)
                .expect("Misheard as label missing");
            if width >= 520.0 {
                assert!(right_lbl.left() < wrong_lbl.left(), "Word-first must be left of Misheard on Desk");
            } else {
                assert!(right_lbl.top() < wrong_lbl.top(), "Word-first must be above Misheard on Compact");
            }
        }

        // Clicking Auto-learn: ON toggles Auto-learn edits directly in place.
        let (texts_auto, _) = run_dict(&settings, &empty_dict, &mut state, 900.0, vec![]);
        let auto_pos = texts_auto
            .iter()
            .find(|(t, _)| t == "Auto-learn: ON")
            .map(|(_, r)| r.center())
            .unwrap();
        let auto_actions = click_at(&settings, &empty_dict, &mut state, 900.0, auto_pos);
        assert!(
            auto_actions
                .iter()
                .any(|a| matches!(a, UiAction::SetAutoLearnEdits(false))),
            "Expected SetAutoLearnEdits(false), got {auto_actions:?}"
        );

        // 2. Populated dictionary + pending suggestion + inline undo banner + inline edit + zero-match Clear filters.
        let mut dict_store = DictionaryStore::default();
        let id1 = dict_store
            .add_entry("drafter", "Draftr", true, DictSource::Manual)
            .unwrap();
        dict_store.suggestions.push(AutoLearnSuggestion {
            id: 77,
            wrong: "paraket".into(),
            right: "Parakeet".into(),
            app_name: "Slack".into(),
            count: 2,
            last_unix: 100,
        });
        state.last_removed = Some(DictionaryUndoRecord::RemovedEntry(DictionaryEntry {
            id: 999,
            wrong: "old".into(),
            right: "New".into(),
            ..Default::default()
        }));

        for width in [900.0_f32, 480.0_f32] {
            let (texts, _) = run_dict(&settings, &dict_store, &mut state, width, vec![]);
            let joined: String = texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join("\n");
            assert!(joined.contains("Auto-learned suggestions"));
            assert!(joined.contains("Removed rule"));
            assert!(joined.contains("Match case"));
            assert!(joined.contains("Starred"));

            let accept_rect = texts.iter().find(|(t, _)| t == "Accept").unwrap().1;
            let dismiss_rect = texts.iter().find(|(t, _)| t == "Dismiss").unwrap().1;
            assert!(
                accept_rect.right() < dismiss_rect.left(),
                "Suggestion actions must be L->R [Accept] [Dismiss] at width={width}"
            );

            let undo_rect = texts.iter().find(|(t, _)| t == "Undo").unwrap().1;
            let undo_dismiss_rect = texts.iter().rfind(|(t, _)| t == "Dismiss").unwrap().1;
            assert!(
                undo_rect.right() < undo_dismiss_rect.left(),
                "Undo banner actions must be L->R [Undo] [Dismiss] at width={width}"
            );

            let edit_rect = texts.iter().find(|(t, _)| t == "Edit").unwrap().1;
            let del_rect = ctx
                .read_response(Id::new(("dict_remove", id1)))
                .map(|r| r.rect)
                .expect("Delete rule response must exist");
            assert!(
                edit_rect.right() < del_rect.left(),
                "Dictionary row actions must be L->R [Edit] [Star] [×] at width={width}"
            );
        }

        // Click Undo and Dismiss on the banner.
        let (texts_banner, _) = run_dict(&settings, &dict_store, &mut state, 900.0, vec![]);
        let undo_pos = texts_banner.iter().find(|(t, _)| t == "Undo").unwrap().1.center();
        let undo_actions = click_at(&settings, &dict_store, &mut state, 900.0, undo_pos);
        assert!(undo_actions.iter().any(|a| matches!(a, UiAction::DictionaryUndoDelete)));

        let dismiss_pos = texts_banner.iter().rfind(|(t, _)| t == "Dismiss").unwrap().1.center();
        let dismiss_actions = click_at(&settings, &dict_store, &mut state, 900.0, dismiss_pos);
        assert!(dismiss_actions.iter().any(|a| matches!(a, UiAction::DictionaryDismissUndo)));

        // Click Edit on rule -> inline edit row opens -> Save emits DictUpdateEntry.
        let edit_pos = texts_banner.iter().find(|(t, _)| t == "Edit").unwrap().1.center();
        let _ = click_at(&settings, &dict_store, &mut state, 900.0, edit_pos);
        assert_eq!(state.editing_entry_id, Some(id1));
        assert_eq!(state.edit_right_input, "Draftr");
        assert_eq!(state.edit_wrong_input, "drafter");
        assert!(state.edit_case_sensitive);

        let (edit_texts, _) = run_dict(&settings, &dict_store, &mut state, 900.0, vec![]);
        let save_pos = edit_texts.iter().find(|(t, _)| t == "Save").unwrap().1.center();
        let save_actions = click_at(&settings, &dict_store, &mut state, 900.0, save_pos);
        assert!(save_actions.iter().any(|a| matches!(a, UiAction::DictUpdateEntry { id, .. } if *id == id1)));

        // Zero-match filter shows Clear filters button and clicking it clears filters.
        state.clear_dict_form();
        state.dict_search = "zzznomatch".into();
        state.only_starred = true;
        let (empty_filter_texts, _) = run_dict(&settings, &dict_store, &mut state, 900.0, vec![]);
        let clear_pos = empty_filter_texts
            .iter()
            .find(|(t, _)| t == "Clear filters")
            .map(|(_, r)| r.center())
            .expect("Clear filters button must render on 0 matches");
        let _ = click_at(&settings, &dict_store, &mut state, 900.0, clear_pos);
        assert!(state.dict_search.is_empty());
        assert!(!state.only_starred);
    }

    #[test]
    fn snippets_ui_renders_2_formats_6_vars_starter_templates_truncation_and_shift_safe_undo() {
        use crate::snippets::Snippet;
        use eframe::egui::{pos2, Event, Modifiers};

        fn collect_texts(shape: &egui::epaint::Shape, out: &mut Vec<(String, egui::Rect)>) {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    out.push((
                        t.galley.text().to_owned(),
                        egui::Rect::from_min_size(t.pos, t.galley.size()),
                    ));
                }
                egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| collect_texts(s, out)),
                _ => {}
            }
        }

        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        if let Some(prop) = fonts.families.get(&egui::FontFamily::Proportional).cloned() {
            for fam in ["semibold", "humanist", "brand", "serif"] {
                fonts
                    .families
                    .insert(egui::FontFamily::Name(fam.into()), prop.clone());
            }
        }
        ctx.set_fonts(fonts);
        let p = ThemeId::BlueprintPaper.palette();
        let tour_registry = crate::tour::TourRegistry::new();

        let run_snip = |settings: &Settings,
                        state: &mut DictionaryUiState,
                        width: f32,
                        events: Vec<Event>| {
            tour_registry.begin_frame();
            let mut actions = Vec::new();
            let view = UiView {
                time_secs: 1.0,
                tour_registry: &tour_registry,
                ..make_test_view(Page::Dictionary, settings)
            };
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        pos2(0.0, 0.0),
                        vec2(width, 1200.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            render_dictionary_and_snippets(ui, &p, &view, state, &mut actions);
                        });
                    });
                },
            );
            let mut texts = Vec::new();
            out.shapes
                .iter()
                .for_each(|c| collect_texts(&c.shape, &mut texts));
            (texts, actions)
        };

        let click_at = |settings: &Settings,
                        state: &mut DictionaryUiState,
                        width: f32,
                        pos: egui::Pos2| {
            let _ = run_snip(
                settings,
                state,
                width,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
            run_snip(
                settings,
                state,
                width,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: Modifiers::NONE,
                    },
                ],
            )
            .1
        };

        // 1. Empty snippets auto-opens composer with 2 formats, 6 vars, starter templates inside, and no search bar.
        let empty_settings = Settings::default();
        let mut state = DictionaryUiState {
            tab: DictionaryTab::Snippets,
            snippet_format: SnippetFormat::RichHtml,
            snippet_expansion: "**Hello** from {{app}}".into(),
            ..Default::default()
        };
        let (texts_empty, _) = run_snip(&empty_settings, &mut state, 900.0, vec![]);
        let joined_empty: String = texts_empty.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join("\n");
        assert!(joined_empty.contains("Starter templates:"));
        assert!(joined_empty.contains("Plain text"));
        assert!(joined_empty.contains("Rich formatted"));
        assert!(!joined_empty.contains("Markdown"), "Legacy Markdown pill must not be exposed");
        assert!(joined_empty.contains("Live preview"));
        assert!(joined_empty.contains("Supports **bold**"));
        for var in SNIPPET_DYNAMIC_VARS {
            assert!(joined_empty.contains(var), "Missing variable chip {var}");
        }
        assert!(tour_registry.rect_of("dictionary.add").is_some());

        // 2. Populated snippets (legacy Markdown + >220-char long text):
        //    composer collapses to '+ New snippet' AND still registers dictionary.add tour anchor;
        //    row displays 'Plain' for legacy Markdown, truncates preview, and uses L->R [Enable] [Edit] [×].
        let long_tail = "TAIL_MARKER_SHOULD_TRUNCATE";
        let long_body = format!(
            "{}\nLine two\nLine three\nLine four {long_tail}",
            "a".repeat(210)
        );
        let pop_settings = Settings {
            snippets: vec![
                Snippet {
                    trigger: "legacy md".into(),
                    expansion: long_body,
                    category: "Work".into(),
                    format: SnippetFormat::Markdown,
                    enabled: true,
                    ..Default::default()
                },
                Snippet {
                    trigger: "rich sig".into(),
                    expansion: "**Cam**".into(),
                    category: String::new(),
                    format: SnippetFormat::RichHtml,
                    enabled: false,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        state.clear_snippet_form();
        state.snippet_composer_open = false;
        state.last_removed = Some(DictionaryUndoRecord::RemovedSnippet {
            index: 1,
            snippet: pop_settings.snippets[1].clone(),
        });

        for width in [900.0_f32, 480.0_f32] {
            let (texts, _) = run_snip(&pop_settings, &mut state, width, vec![]);
            let joined: String = texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join("\n");
            assert!(joined.contains("+ New snippet"), "Collapsed composer button missing at width={width}");
            assert!(tour_registry.rect_of("dictionary.add").is_some(), "Tour anchor missing when collapsed at width={width}");
            assert!(joined.contains("Plain"), "Legacy Markdown snippet must display Plain badge");
            assert!(joined.contains("Rich formatted"));
            assert!(!joined.contains(long_tail), "Long snippet expansion must be truncated");
            assert!(joined.contains("..."));
            assert!(joined.contains("Removed snippet"));
        }

        // Toggle [Enable] emits SetSnippetEnabled without opening edit form.
        let (texts_list, _) = run_snip(&pop_settings, &mut state, 900.0, vec![]);
        let edit_rect = texts_list.iter().find(|(t, _)| t == "Edit").unwrap().1;
        let edit_pos = edit_rect.center();
        let toggle_pos = pos2(edit_rect.left() - 27.0, edit_rect.center().y);
        let toggle_actions = click_at(&pop_settings, &mut state, 900.0, toggle_pos);
        assert!(
            toggle_actions.iter().any(|a| matches!(
                a,
                UiAction::SetSnippetEnabled {
                    index: 0,
                    enabled: false
                }
            )),
            "Expected SetSnippetEnabled {{ index: 0, enabled: false }}, got {toggle_actions:?}"
        );
        assert_eq!(state.editing_snippet_idx, None);
        assert!(!state.snippet_composer_open);

        let del_rect = ctx.read_response(Id::new(("snippet_remove", 0usize))).unwrap().rect;
        assert!(edit_pos.x < del_rect.left());
        // Click Edit -> opens composer and sets Save changes
        let _ = click_at(&pop_settings, &mut state, 900.0, edit_pos);
        assert_eq!(state.editing_snippet_idx, Some(0));
        assert!(state.snippet_composer_open);
        let (texts_edit, _) = run_snip(&pop_settings, &mut state, 900.0, vec![]);
        assert!(texts_edit.iter().any(|(t, _)| t == "Save changes"));

        // Verify clear_dict_form and clear_snippet_form helpers reset all form/edit fields.
        state.clear_snippet_form();
        assert_eq!(state.editing_snippet_idx, None);
        assert!(state.snippet_trigger.is_empty());
        assert!(state.snippet_expansion.is_empty());
        assert!(state.snippet_category.is_empty());
        assert_eq!(state.snippet_format, SnippetFormat::Plain);
        assert!(state.snippet_error.is_none());
        assert!(!state.scroll_to_snippet_form);

        state.editing_entry_id = Some(42);
        state.edit_wrong_input = "w".into();
        state.edit_right_input = "r".into();
        state.edit_case_sensitive = true;
        state.wrong_input = "w2".into();
        state.right_input = "r2".into();
        state.case_sensitive = true;
        state.error = Some("err".into());
        state.clear_dict_form();
        assert_eq!(state.editing_entry_id, None);
        assert!(state.edit_wrong_input.is_empty());
        assert!(state.edit_right_input.is_empty());
        assert!(!state.edit_case_sensitive);
        assert!(state.wrong_input.is_empty());
        assert!(state.right_input.is_empty());
        assert!(!state.case_sensitive);
        assert!(state.error.is_none());
    }

    #[test]
    fn ui_has_zero_frame_in_rtl_and_zero_missing_glyph_unicode() {
        let src = include_str!("personalize.rs");
        let non_test_src = src.split("#[cfg(test)]").next().unwrap_or(src);
        assert!(
            !non_test_src.contains("right_to_left"),
            "personalize.rs non-test UI must not use Layout::right_to_left"
        );
        assert!(
            !non_test_src.contains('\u{2713}')
                && !non_test_src.contains('\u{25be}')
                && !non_test_src.contains('\u{25b8}'),
            "personalize.rs non-test UI must not contain missing-glyph Unicode (U+2713, U+25BE, U+25B8)"
        );

        // Runtime verification across both tabs at Desk (900) and Compact (480).
        fn collect_texts(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
            match shape {
                egui::epaint::Shape::Text(t) => out.push(t.galley.text().to_owned()),
                egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| collect_texts(s, out)),
                _ => {}
            }
        }
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        if let Some(prop) = fonts.families.get(&egui::FontFamily::Proportional).cloned() {
            for fam in ["semibold", "humanist", "brand", "serif"] {
                fonts
                    .families
                    .insert(egui::FontFamily::Name(fam.into()), prop.clone());
            }
        }
        ctx.set_fonts(fonts);
        let p = ThemeId::ClassicBlueprint.palette();
        let settings = Settings::default();
        let tour_registry = crate::tour::TourRegistry::new();
        let view = UiView {
            time_secs: 1.0,
            tour_registry: &tour_registry,
            ..make_test_view(Page::Dictionary, &settings)
        };

        for tab in [DictionaryTab::Dictionary, DictionaryTab::Snippets] {
            let mut st = DictionaryUiState {
                tab,
                ..Default::default()
            };
            for width in [900.0_f32, 480.0_f32] {
                let mut actions = Vec::new();
                let out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(width, 760.0),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            render_dictionary_and_snippets(ui, &p, &view, &mut st, &mut actions);
                        });
                    },
                );
                let mut texts = Vec::new();
                out.shapes.iter().for_each(|c| collect_texts(&c.shape, &mut texts));
                for t in texts {
                    assert!(
                        !t.contains('\u{2713}') && !t.contains('\u{25be}') && !t.contains('\u{25b8}'),
                        "Found missing-glyph Unicode in {tab:?} at width={width}: {t:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn rich_snippet_preview_handles_multibyte_utf8_urls_without_panicking() {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        if let Some(prop) = fonts.families.get(&egui::FontFamily::Proportional).cloned() {
            for fam in ["semibold", "humanist", "brand", "serif"] {
                fonts
                    .families
                    .insert(egui::FontFamily::Name(fam.into()), prop.clone());
            }
        }
        ctx.set_fonts(fonts);
        let p = ThemeId::ClassicBlueprint.palette();

        let cases = [
            "[label](日本語foo)",
            "[label](éééé)",
            "[label](https://日本語)",
            "[ok](https://example.com/path)",
        ];
        for sample in cases {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        vec2(600.0, 400.0),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_rich_snippet_preview(ui, &p, sample);
                    });
                },
            );
        }

        let mut job = egui::text::LayoutJob::default();
        let fmt = egui::TextFormat::simple(egui::FontId::proportional(12.5), p.fg);
        append_rich_inline_spans("[label](日本語foo) and [label](éééé)", &mut job, &fmt, &fmt, &fmt, &fmt, &fmt);
        assert!(job.text.contains("[label](日本語foo)"));
        assert!(job.text.contains("[label](éééé)"));
    }

    #[test]
    fn transforms_manage_shows_undo_reset_paused_and_app_override_notices() {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        if let Some(prop) = fonts.families.get(&egui::FontFamily::Proportional).cloned() {
            for fam in ["semibold", "humanist", "brand", "serif"] {
                fonts
                    .families
                    .insert(egui::FontFamily::Name(fam.into()), prop.clone());
            }
        }
        ctx.set_fonts(fonts);
        let p = ThemeId::ClassicBlueprint.palette();
        let tour_registry = crate::tour::TourRegistry::new();

        let mut transforms = crate::transforms::TransformStore::default();
        transforms.edit_recipe("make-concise", "Make Concise", "Desc", "Custom concise prompt").unwrap();
        transforms.add_auto_apply_app("make-concise", "Slack").unwrap();
        let deleted = transforms.add_custom("Temp", "Desc", "Prompt").unwrap().clone();
        transforms.delete_custom(&deleted.id);

        let mut settings = Settings {
            cleanup: false,
            ..Settings::default()
        };
        settings.app_tone_rules.push(crate::app_tone::AppToneRule {
            app: "Slack".into(),
            tone: TonePreset::Casual,
        });

        fn gather_texts(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
            match shape {
                egui::epaint::Shape::Text(t) => out.push(t.galley.text().to_owned()),
                egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| gather_texts(s, out)),
                _ => {}
            }
        }

        let render_texts = |ctx: &egui::Context, settings: &Settings, tf_ui: &mut TransformsUiState| {
            let mut style_ui = StyleUiState::default();
            let view = UiView {
                time_secs: 1.0,
                transforms: &transforms,
                tour_registry: &tour_registry,
                ..make_test_view(Page::Transforms, settings)
            };
            let mut actions = Vec::new();
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 760.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_recipe_management(ui, &p, &view, tf_ui, &mut actions);
                        render_app_exceptions_card(ui, &p, &view, &mut style_ui, &mut actions);
                    });
                },
            );
            let mut texts = Vec::new();
            out.shapes.iter().for_each(|c| gather_texts(&c.shape, &mut texts));
            texts
        };

        let mut tf_ui = TransformsUiState {
            selected_recipe_id: "make-concise".into(),
            last_deleted_recipe: Some(deleted),
            error: Some("Sample validation error".into()),
            ..Default::default()
        };
        let texts_off = render_texts(&ctx, &settings, &mut tf_ui);
        let joined_off = texts_off.join("\n");
        assert!(joined_off.contains("Deleted custom recipe"));
        assert!(joined_off.contains("Reset to default"));
        assert!(joined_off.contains("Built-in (edited)"));
        assert!(joined_off.contains("Applies to Dictate, Clean & Paste (in-app AI cleanup is off)."));
        assert!(joined_off.contains("Sample validation error"));
        assert!(!joined_off.contains("Overridden by Auto-Apply recipe"));

        settings.cleanup = true;
        let texts_on = render_texts(&ctx, &settings, &mut tf_ui);
        let joined_on = texts_on.join("\n");
        assert!(joined_on.contains("Overrides matching App exceptions rules when AI cleanup is on."));
        assert!(joined_on.contains("Overridden by Auto-Apply recipe “Make Concise” when AI cleanup is on."));
    }

    #[test]
    fn option_a_compact_480x760_keeps_saved_words_above_fold_with_pending_suggestion_and_5b_all_apps() {
        use crate::dictionary::{AutoLearnSuggestion, DictSource, DictionaryStore};
        use eframe::egui::{pos2, Event, Modifiers};

        fn collect_texts(shape: &egui::epaint::Shape, out: &mut Vec<(String, egui::Rect)>) {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    out.push((
                        t.galley.text().to_owned(),
                        egui::Rect::from_min_size(t.pos, t.galley.size()),
                    ));
                }
                egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| collect_texts(s, out)),
                _ => {}
            }
        }

        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        if let Some(prop) = fonts.families.get(&egui::FontFamily::Proportional).cloned() {
            for fam in ["semibold", "humanist", "brand", "serif"] {
                fonts
                    .families
                    .insert(egui::FontFamily::Name(fam.into()), prop.clone());
            }
        }
        ctx.set_fonts(fonts);
        let p = ThemeId::MidnightBeacon.palette();
        let tour_registry = crate::tour::TourRegistry::new();
        let settings = Settings {
            auto_learn_edits: true,
            ..Default::default()
        };
        let mut dict_store = DictionaryStore::default();
        dict_store.add_entry("draftor", "Draftr", false, DictSource::AutoLearned).unwrap();
        dict_store.add_entry("", "PostgreSQL", false, DictSource::Manual).unwrap();
        dict_store.add_entry("", "Qwen3-4B", false, DictSource::Manual).unwrap();
        dict_store.suggestions.push(AutoLearnSuggestion {
            id: 11,
            wrong: "paraket".into(),
            right: "Parakeet".into(),
            app_name: "Slack".into(),
            count: 2,
            last_unix: 200,
        });

        let mut state = DictionaryUiState::default();
        let run_frame = |state: &mut DictionaryUiState, events: Vec<Event>| {
            tour_registry.begin_frame();
            let mut actions = Vec::new();
            let view = UiView {
                time_secs: 1.0,
                dictionary: &dict_store,
                tour_registry: &tour_registry,
                ..make_test_view(Page::Dictionary, &settings)
            };
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 760.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            render_dictionary_and_snippets(ui, &p, &view, state, &mut actions);
                        });
                    });
                },
            );
            let mut texts = Vec::new();
            out.shapes.iter().for_each(|c| collect_texts(&c.shape, &mut texts));
            (texts, actions)
        };

        let (texts, _) = run_frame(&mut state, vec![]);
        let joined: String = texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join("\n");
        assert!(
            joined.contains("All apps") || joined.contains("Applies in all apps"),
            "5B: Auto-Learn card must explicitly indicate global All apps scope, got:\n{joined}"
        );
        assert!(joined.contains("+ Add word"), "List-first toolbar must show + Add word button");
        assert!(
            !joined.contains("Word / correct spelling"),
            "Populated dictionary must collapse add composer by default"
        );
        assert!(
            tour_registry.rect_of("dictionary.add").is_some(),
            "dictionary.add tour anchor must remain registered when collapsed"
        );
        let draftr_rect = texts
            .iter()
            .find(|(t, _)| t == "Draftr")
            .map(|(_, r)| *r)
            .expect("First saved dictionary entry Draftr must render");
        assert!(
            draftr_rect.bottom() <= 740.0,
            "At 480x760 Compact with 1 pending suggestion, saved word Draftr must stay above fold (bottom={})",
            draftr_rect.bottom()
        );

        // Clicking + Add word opens the composer inline.
        let add_pos = texts
            .iter()
            .find(|(t, _)| t == "+ Add word")
            .unwrap()
            .1
            .center();
        let _ = run_frame(
            &mut state,
            vec![
                Event::PointerMoved(add_pos),
                Event::PointerButton {
                    pos: add_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        let _ = run_frame(
            &mut state,
            vec![
                Event::PointerMoved(add_pos),
                Event::PointerButton {
                    pos: add_pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        assert!(state.dict_composer_open, "Clicking + Add word must open dict composer");
        let (texts_open, _) = run_frame(&mut state, vec![]);
        let joined_open: String = texts_open.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join("\n");
        assert!(joined_open.contains("Word / correct spelling"));
        assert!(joined_open.contains("Cancel"));
    }

    #[test]
    fn option_a_snippets_tab_renders_local_phrase_suggestion_strip_and_quick_launcher_button() {
        use crate::snippets::Snippet;
        use crate::storage::HistoryEntry;
        use eframe::egui::{pos2, Event, Modifiers};

        fn collect_texts(shape: &egui::epaint::Shape, out: &mut Vec<(String, egui::Rect)>) {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    out.push((
                        t.galley.text().to_owned(),
                        egui::Rect::from_min_size(t.pos, t.galley.size()),
                    ));
                }
                egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| collect_texts(s, out)),
                _ => {}
            }
        }

        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        if let Some(prop) = fonts.families.get(&egui::FontFamily::Proportional).cloned() {
            for fam in ["semibold", "humanist", "brand", "serif"] {
                fonts
                    .families
                    .insert(egui::FontFamily::Name(fam.into()), prop.clone());
            }
        }
        ctx.set_fonts(fonts);
        let p = ThemeId::MidnightBeacon.palette();
        let tour_registry = crate::tour::TourRegistry::new();
        let settings = Settings {
            snippets: vec![Snippet {
                trigger: "follow-up reply".into(),
                expansion: "Just following up on my earlier message.".into(),
                category: "Replies".into(),
                enabled: true,
                standalone_only: true,
                ..Default::default()
            }],
            ..Default::default()
        };
        let mk = |unix: u64| HistoryEntry {
            when: String::new(),
            unix,
            raw: "Thanks, looking into this now.".into(),
            cleaned: "Thanks, looking into this now.".into(),
            seconds: 1.2,
            processing_secs: 0.1,
            engine: "parakeet".into(),
            outcome: "pasted".into(),
            app_name: "Slack".into(),
            app_icon: None,
            kind: String::new(),
            fixes: Default::default(),
        };
        let history = vec![mk(10), mk(20), mk(30)];
        let mut state = DictionaryUiState {
            tab: DictionaryTab::Snippets,
            ..Default::default()
        };

        let run_snip = |state: &mut DictionaryUiState, width: f32, events: Vec<Event>| {
            tour_registry.begin_frame();
            let mut actions = Vec::new();
            let view = UiView {
                time_secs: 1.0,
                history: &history,
                tour_registry: &tour_registry,
                ..make_test_view(Page::Dictionary, &settings)
            };
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 760.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            render_dictionary_and_snippets(ui, &p, &view, state, &mut actions);
                        });
                    });
                },
            );
            let mut texts = Vec::new();
            out.shapes.iter().for_each(|c| collect_texts(&c.shape, &mut texts));
            (texts, actions)
        };

        for width in [900.0_f32, 480.0_f32] {
            let (texts, _) = run_snip(&mut state, width, vec![]);
            let joined: String = texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>().join("\n");
            assert!(joined.contains("Spoken 3× locally"), "Missing local phrase badge at width={width}");
            assert!(joined.contains("0 cloud"), "Missing 0 cloud badge at width={width}");
            assert!(joined.contains("Save snippet"), "Missing Save snippet CTA at width={width}");
            assert!(joined.contains("Customize"), "Missing Customize CTA at width={width}");
            assert!(joined.contains("Quick launcher"), "Missing Quick launcher CTA at width={width}");
            assert!(joined.contains("+ New snippet"), "Missing + New snippet CTA at width={width}");
            assert!(tour_registry.rect_of("dictionary.add").is_some());
        }

        let (texts, _) = run_snip(&mut state, 900.0, vec![]);
        let ql_pos = texts.iter().find(|(t, _)| t == "Quick launcher").unwrap().1.center();
        let _ = run_snip(
            &mut state,
            900.0,
            vec![
                Event::PointerMoved(ql_pos),
                Event::PointerButton {
                    pos: ql_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        let (_, acts) = run_snip(
            &mut state,
            900.0,
            vec![
                Event::PointerMoved(ql_pos),
                Event::PointerButton {
                    pos: ql_pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ],
        );
        assert!(
            acts.iter().any(|a| matches!(a, UiAction::OpenSnippetLauncher)),
            "Clicking Quick launcher must emit OpenSnippetLauncher, got {acts:?}"
        );
    }

    #[test]
    fn preset_pack_add_keeps_header_and_undo_banner_above_fold_and_renders_from_presets_inline() {
        use crate::dictionary::{DictSource, DictionaryStore};
        use eframe::egui::pos2;

        fn collect_texts(shape: &egui::epaint::Shape, out: &mut Vec<(String, egui::Rect)>) {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    out.push((
                        t.galley.text().to_owned(),
                        egui::Rect::from_min_size(t.pos, t.galley.size()),
                    ));
                }
                egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| collect_texts(s, out)),
                _ => {}
            }
        }

        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        if let Some(prop) = fonts.families.get(&egui::FontFamily::Proportional).cloned() {
            for fam in ["semibold", "humanist", "brand", "serif"] {
                fonts
                    .families
                    .insert(egui::FontFamily::Name(fam.into()), prop.clone());
            }
        }
        ctx.set_fonts(fonts);
        let p = ThemeId::MidnightBeacon.palette();
        let tour_registry = crate::tour::TourRegistry::new();

        let mut settings = Settings::default();
        settings.snippets.push(Snippet {
            trigger: "follow-up reply".into(),
            expansion: "Just following up on my earlier message.".into(),
            enabled: true,
            category: "Replies".into(),
            preset_id: "S06".into(),
            ..Default::default()
        });

        let mut dict_store = DictionaryStore::default();
        for w in [
            "Aardvark", "Albatross", "Anvil UI", "Bramble", "Cactus", "Canvas", "Chronicle",
            "Compass", "Dandelion", "Docker", "Draftr", "EGM", "Eli5", "European", "Figma",
            "Fortnite", "Gemini", "GitHub", "Horizon", "JavaScript", "Lantern", "Obsidian",
            "TypeScript", "Vortex", "Zebra",
        ] {
            dict_store.add_entry("", w, false, DictSource::Manual).unwrap();
        }

        let run_frame = |state: &mut DictionaryUiState,
                         dict_store: &DictionaryStore,
                         width: f32,
                         initial_scroll_y: Option<f32>,
                         events: Vec<egui::Event>|
         -> Vec<(String, egui::Rect)> {
            let mut actions = Vec::new();
            let view = UiView {
                time_secs: 1.0,
                dictionary: dict_store,
                tour_registry: &tour_registry,
                ..make_test_view(Page::Dictionary, &settings)
            };
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 760.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let mut area = egui::ScrollArea::vertical().id_salt("dict_preset_test_scroll");
                        if let Some(y) = initial_scroll_y {
                            area = area.vertical_scroll_offset(y);
                        }
                        area.show(ui, |ui| {
                            render_dictionary_and_snippets(ui, &p, &view, state, &mut actions);
                        });
                    });
                },
            );
            let mut texts = Vec::new();
            out.shapes.iter().for_each(|c| collect_texts(&c.shape, &mut texts));
            texts
        };

        // Pre-scroll down so the header is off-screen before adding the preset pack, proving
        // take_scroll_to_top() genuinely snaps back to the top header + Undo/Dismiss banner.
        let mut state = DictionaryUiState {
            tab: DictionaryTab::Dictionary,
            sort: DictionarySort::Alpha,
            ..Default::default()
        };
        let _ = run_frame(&mut state, &dict_store, 720.0, None, vec![]);
        let pre_scrolled = run_frame(&mut state, &dict_store, 720.0, Some(420.0), vec![]);
        assert!(
            pre_scrolled
                .iter()
                .find(|(t, _)| t == "Dictionary & snippets")
                .is_none_or(|(_, r)| r.top() < 0.0),
            "Pre-scrolled setup must push header off-screen"
        );

        // Also seed a snippet preset undo banner to prove Dismiss clears only the active tab.
        let mut snip_copy = settings.snippets.clone();
        state
            .presets
            .change_snippet(
                &mut snip_copy,
                &dict_store,
                crate::ui::presets::Change::Save {
                    value: Snippet {
                        trigger: "plain language prompt".into(),
                        expansion: "Rewrite plainly.".into(),
                        enabled: true,
                        category: "Chat prompts".into(),
                        preset_id: "S04".into(),
                        ..Default::default()
                    },
                    expected: None,
                },
            )
            .unwrap();

        state
            .presets
            .change_words(
                &mut dict_store,
                &settings.snippets,
                crate::ui::presets::Change::Words {
                    pack: "D03".into(),
                    terms: vec![
                        "FastAPI".into(),
                        "GitLab".into(),
                        "Kubernetes".into(),
                        "PostgreSQL".into(),
                        "SQLite".into(),
                        "VS Code".into(),
                    ],
                },
            )
            .unwrap();
        state.presets.error("Simulated failed undo notice".into());

        // Frame 1 schedules instant scroll-to-top; Frame 2 arrives at offset 0 & requests repaint;
        // Frame 3 renders content_ui at offset 0 with the header and Undo/Dismiss banner in view.
        let _ = run_frame(&mut state, &dict_store, 720.0, None, vec![]);
        let _ = run_frame(&mut state, &dict_store, 720.0, None, vec![]);
        let texts_frame2 = run_frame(&mut state, &dict_store, 720.0, None, vec![]);

        let header = texts_frame2
            .iter()
            .find(|(t, _)| t == "Dictionary & snippets")
            .expect("Dictionary & snippets header must remain visible");
        assert!(
            header.1.top() >= 0.0 && header.1.bottom() <= 140.0,
            "Header scrolled off top after preset pack add: {:?}",
            header.1
        );
        let added_msg = texts_frame2
            .iter()
            .find(|(t, _)| t == "Added 6 words")
            .expect("Added 6 words banner must remain visible");
        assert!(
            added_msg.1.top() >= 0.0 && added_msg.1.bottom() <= 260.0,
            "Added 6 words banner scrolled off top after preset pack add: {:?}",
            added_msg.1
        );
        let undo_btn = texts_frame2
            .iter()
            .find(|(t, _)| t == "Undo")
            .expect("Undo button must remain visible");
        assert!(
            undo_btn.1.top() >= 0.0 && undo_btn.1.bottom() <= 260.0,
            "Undo button scrolled off top after preset pack add: {:?}",
            undo_btn.1
        );
        let dismiss_btn = texts_frame2
            .iter()
            .find(|(t, _)| t == "Dismiss")
            .expect("Dismiss button must render on preset undo banner");
        assert!(
            texts_frame2.iter().any(|(t, _)| t == "Simulated failed undo notice"),
            "Failed-undo notice should render before Dismiss"
        );

        // Clicking Dismiss clears the active Dictionary banner + notice while keeping Snippets undo intact.
        let dismiss_pos = dismiss_btn.1.center();
        let _ = run_frame(
            &mut state,
            &dict_store,
            720.0,
            None,
            vec![
                egui::Event::PointerMoved(dismiss_pos),
                egui::Event::PointerButton {
                    pos: dismiss_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        let _ = run_frame(
            &mut state,
            &dict_store,
            720.0,
            None,
            vec![
                egui::Event::PointerMoved(dismiss_pos),
                egui::Event::PointerButton {
                    pos: dismiss_pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        let after_dismiss = run_frame(&mut state, &dict_store, 720.0, None, vec![]);
        assert!(
            !after_dismiss.iter().any(|(t, _)| t == "Added 6 words"),
            "Dismiss must clear Dictionary preset undo banner"
        );
        assert!(
            !after_dismiss.iter().any(|(t, _)| t == "Simulated failed undo notice"),
            "Dismiss must also clear orphaned preset error notice"
        );

        // Check both Desk (720px) and Compact (480px) widths for inline "From presets" badge on
        // Dictionary rows and Snippets rows (and confirm Snippets undo banner survived Dictionary Dismiss).
        for width in [720.0_f32, 480.0_f32] {
            state.tab = DictionaryTab::Dictionary;
            state.dict_search = "fast".into();
            let dict_texts = run_frame(&mut state, &dict_store, width, None, vec![]);
            let fastapi = dict_texts
                .iter()
                .find(|(t, _)| t == "FastAPI")
                .expect("FastAPI row must render when filtered");
            let dict_badge = dict_texts
                .iter()
                .find(|(t, _)| t == "From presets")
                .expect("From presets badge must render on FastAPI row");
            assert!(
                (dict_badge.1.center().y - fastapi.1.center().y).abs() <= 6.0,
                "From presets badge must sit inline with FastAPI at width={width}, got badge={:?} vs word={:?}",
                dict_badge.1,
                fastapi.1
            );

            state.tab = DictionaryTab::Snippets;
            let snip_texts = run_frame(&mut state, &dict_store, width, None, vec![]);
            assert!(
                snip_texts.iter().any(|(t, _)| t == "Added Plain language"),
                "Snippets preset undo banner must survive Dictionary Dismiss at width={width}"
            );
            let trig = snip_texts
                .iter()
                .find(|(t, _)| t == "follow-up reply")
                .expect("Preset snippet trigger must render");
            let snip_badge = snip_texts
                .iter()
                .find(|(t, _)| t == "From presets")
                .expect("From presets badge must render on preset snippet row");
            assert!(
                (snip_badge.1.center().y - trig.1.center().y).abs() <= 6.0,
                "From presets badge must sit inline with snippet trigger at width={width}, got badge={:?} vs trigger={:?}",
                snip_badge.1,
                trig.1
            );
        }
    }
}
