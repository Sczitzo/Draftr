//! Pure-Rust native egui renderers for Transforms & Polish, Dictionary & Rich Snippets,
//! and Style & Writing Samples.

use crate::dictionary::{DictSource, DictionaryEntry};
use crate::snippets::{Snippet, SnippetFormat};
use crate::style_profile::{
    apply_deterministic_style, AutoCleanupLevel, CategoryStyleConfig, StyleCategory, StyleLevel,
    MAX_SAMPLES_PER_CATEGORY, MAX_SAMPLE_CHARS,
};
use crate::theme::{blend, Palette};
use crate::transforms::TransformRecipe;
use crate::ui::scratchpad_tasks::{close_icon_btn, filter_chip, icon_toggle_btn, painter_checkbox};
use crate::ui::widgets::{self, Icon};
use crate::ui::{
    DictionaryTab, DictionaryUiState, StyleUiState, TransformsUiState, UiAction, UiView,
    DICT_SNIPPET_EXPANSION_ID, STYLE_SAMPLE_ID, TRANSFORMS_INPUT_ID,
};
use eframe::egui::{
    self, vec2, Align, Color32, CornerRadius, Frame, Id, Key, Label, Layout,
    Margin, RichText, Sense, Stroke, StrokeKind, TextEdit, Ui,
};

const TRANSFORMS_BANNER_ID: &str = "transforms.intro";
const DICTIONARY_BANNER_ID: &str = "dictionary.intro";
const DICT_SORT_STATE_ID: &str = "draftr_dict_sort_mode";

/// Sort modes for the local Dictionary rules list.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum DictionarySort {
    #[default]
    StarredFirst,
    Newest,
    Alpha,
}

impl DictionarySort {
    pub const ALL: [Self; 3] = [Self::StarredFirst, Self::Newest, Self::Alpha];

    pub fn label(self) -> &'static str {
        match self {
            Self::StarredFirst => "Starred first",
            Self::Newest => "Newest",
            Self::Alpha => "A–Z",
        }
    }
}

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
        format: SnippetFormat::Markdown,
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
        format: SnippetFormat::Markdown,
    },
];

pub const SNIPPET_DYNAMIC_VARS: [&str; 4] = ["{{date}}", "{{time}}", "{{clipboard}}", "{{app}}"];

/// Filter and sort Dictionary entries by search query, starred flag, and sort mode.
pub fn filter_and_sort_dictionary<'a>(
    entries: &'a [DictionaryEntry],
    query: &str,
    only_starred: bool,
    sort: DictionarySort,
) -> Vec<&'a DictionaryEntry> {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(|t| t.to_lowercase())
        .filter(|t| !t.is_empty())
        .collect();

    let mut list: Vec<&DictionaryEntry> = entries
        .iter()
        .filter(|e| {
            if only_starred && !e.starred {
                return false;
            }
            if tokens.is_empty() {
                return true;
            }
            let wrong_l = e.wrong.to_lowercase();
            let right_l = e.right.to_lowercase();
            tokens
                .iter()
                .all(|tok| wrong_l.contains(tok) || right_l.contains(tok))
        })
        .collect();

    match sort {
        DictionarySort::StarredFirst => {
            list.sort_by(|a, b| {
                b.starred
                    .cmp(&a.starred)
                    .then_with(|| b.hits.cmp(&a.hits))
                    .then_with(|| a.right.to_lowercase().cmp(&b.right.to_lowercase()))
                    .then_with(|| a.id.cmp(&b.id))
            });
        }
        DictionarySort::Newest => {
            list.sort_by(|a, b| {
                b.created_unix
                    .cmp(&a.created_unix)
                    .then_with(|| b.id.cmp(&a.id))
            });
        }
        DictionarySort::Alpha => {
            list.sort_by(|a, b| {
                a.right
                    .to_lowercase()
                    .cmp(&b.right.to_lowercase())
                    .then_with(|| a.wrong.to_lowercase().cmp(&b.wrong.to_lowercase()))
                    .then_with(|| a.id.cmp(&b.id))
            });
        }
    }
    list
}

/// Filter voice snippets by tokenized search over trigger, expansion, and category.
pub fn filter_snippets<'a>(snippets: &'a [Snippet], query: &str) -> Vec<(usize, &'a Snippet)> {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(|t| t.to_lowercase())
        .filter(|t| !t.is_empty())
        .collect();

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

/// Illustrative wording for the same message across all levels of a context.
fn style_level_example(category: StyleCategory, level: StyleLevel) -> &'static str {
    let examples = match category {
        StyleCategory::PersonalMessages => [
            "hey, running five minutes late. grab us a table if you get there first",
            "Hey, I'm five minutes late. Can you grab us a table if you're there first?",
            "I'll be five minutes late. Please get us a table if you arrive first.",
            "I expect to arrive five minutes late. Please request a table if you arrive before me.",
            "See you soon! I'm five minutes behind. Grab us a table if you beat me there!",
        ],
        StyleCategory::WorkMessages => [
            "can't make the 3 pm sync. can we do tomorrow instead?",
            "I've got to miss the 3 pm sync. Would tomorrow work for you?",
            "I can't attend the 3 pm sync. Could we move it to tomorrow?",
            "I am unavailable for the 3 pm meeting. Could we reschedule for tomorrow?",
            "I'd love to catch up tomorrow! I can't make the 3 pm sync. Does that work?",
        ],
        StyleCategory::Email => [
            "let's hold off on shipping the update till we've checked it",
            "Can we give the update a once-over before we send it out?",
            "Please verify the update before we release it.",
            "The update should be released only after verification is complete.",
            "Let's get this update out! First, let's make sure it checks out.",
        ],
        StyleCategory::CodeAndTechnical => [
            "hold PR 42 till cargo test passes. then we can merge",
            "Let's wait for cargo test to go green before merging PR 42.",
            "Run cargo test before merging PR 42. Merge only if it passes.",
            "Merge PR 42 only after cargo test completes successfully.",
            "Let's get PR 42 merged! First, make sure cargo test passes.",
        ],
        StyleCategory::Other => [
            "yep, I'll send the notes after lunch. read them whenever",
            "Sounds good. I'll send the notes after lunch. No rush to read them",
            "I'll send the notes after lunch. Review them when you have time.",
            "I will send the notes after lunch. Please review them at your convenience.",
            "Great! I'll send the notes after lunch. Take a look when you get a chance!",
        ],
    };
    match level {
        StyleLevel::VeryCasual => examples[0],
        StyleLevel::Casual => examples[1],
        StyleLevel::Neutral => examples[2],
        StyleLevel::Formal => examples[3],
        StyleLevel::Excited => examples[4],
    }
}

/// Stylistic display title rendered on each Style Level Blueprint card.
pub fn style_level_card_title(level: StyleLevel) -> &'static str {
    match level {
        StyleLevel::VeryCasual => "very casual",
        StyleLevel::Casual => "Casual",
        StyleLevel::Neutral => "Neutral",
        StyleLevel::Formal => "Formal.",
        StyleLevel::Excited => "Excited!",
    }
}

/// Format live preview text for a specific [`StyleLevel`] card using the deterministic Tier-0 styler.
pub fn format_style_level_preview(
    category: StyleCategory,
    level: StyleLevel,
    base_cfg: &CategoryStyleConfig,
    custom_input: &str,
) -> String {
    let sample = custom_input.trim();
    if sample.is_empty() {
        return style_level_example(category, level).to_owned();
    }
    let mut cfg = base_cfg.clone();
    cfg.category = category;
    cfg.level = level;
    match level {
        StyleLevel::VeryCasual => {
            cfg.lowercase_start = true;
            cfg.drop_trailing_period = true;
            cfg.keep_contractions = true;
        }
        StyleLevel::Casual => {
            cfg.lowercase_start = false;
            cfg.drop_trailing_period = true;
            cfg.keep_contractions = true;
        }
        StyleLevel::Neutral => {
            cfg.lowercase_start = false;
            cfg.drop_trailing_period = false;
            cfg.keep_contractions = true;
        }
        StyleLevel::Formal => {
            cfg.lowercase_start = false;
            cfg.drop_trailing_period = false;
            cfg.keep_contractions = false;
        }
        StyleLevel::Excited => {
            cfg.lowercase_start = false;
            cfg.drop_trailing_period = false;
            cfg.keep_contractions = true;
        }
    }
    apply_deterministic_style(sample, &cfg)
}

/// Format label for `SnippetFormat`.
pub fn snippet_format_label(fmt: SnippetFormat) -> &'static str {
    match fmt {
        SnippetFormat::Plain => "Plain",
        SnippetFormat::Markdown => "Markdown",
        SnippetFormat::RichHtml => "Rich HTML",
    }
}

// ===========================================================================
// 1. Transforms & Polish Screen
// ===========================================================================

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
            ui.label(RichText::new(err).size(12.0).color(p.rec));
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
                state.editing_recipe = Some(recipe.id.clone());
                state.custom_name.clone_from(&recipe.name);
                state.custom_desc.clone_from(&recipe.description);
                state.custom_prompt.clone_from(&recipe.prompt);
                state.error = None;
            }
        }
        if widgets::secondary_btn(ui, p, "+ Create custom", true).clicked() {
            state.close_recipe_form();
            state.creating_custom = true;
            state.error = None;
        }
    });
    if let Some(recipe) = view.transforms.get(&state.selected_recipe_id) {
        render_recipe_settings(ui, p, recipe, state, actions);
    }
    if let Some(err) = &state.error {
        ui.label(RichText::new(err).size(12.0).color(p.rec));
    }
    widgets::hline_soft(ui, p);
}

fn render_recipe_settings(
    ui: &mut Ui,
    p: &Palette,
    recipe: &TransformRecipe,
    state: &mut TransformsUiState,
    actions: &mut Vec<UiAction>,
) {
    if !recipe.builtin && widgets::danger_btn(ui, p, "Delete custom", true).clicked() {
        actions.push(UiAction::TransformDeleteCustom(recipe.id.clone()));
    }

    // Auto-Apply apps strip
    ui.add_space(8.0);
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
                        if close_icon_btn(ui, p, "Remove auto-apply app").clicked() {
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

/// Render the 2-tab Dictionary & Snippets screen.
pub fn render_dictionary_and_snippets(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut DictionaryUiState,
    actions: &mut Vec<UiAction>,
) {
    // Header + 2-tab bar
    ui.horizontal_wrapped(|ui| {
        widgets::page_title(ui, p, "Dictionary & snippets");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for tab in [DictionaryTab::Snippets, DictionaryTab::Dictionary] {
                let count = match tab {
                    DictionaryTab::Dictionary => view.dictionary.entries.len(),
                    DictionaryTab::Snippets => view.settings.snippets.len(),
                };
                if filter_chip(ui, p, tab.label(), Some(count), None, state.tab == tab).clicked() {
                    state.tab = tab;
                }
            }
        });
    });
    ui.add_space(10.0);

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
    // Top info card
    let banner_dismissed = view
        .settings
        .dismissed_banners
        .iter()
        .any(|id| id == DICTIONARY_BANNER_ID);
    if !banner_dismissed {
        let mut focus_add = false;
        let mut dismiss = false;
        widgets::info_banner_card(
            ui,
            p,
            DICTIONARY_BANNER_ID,
            "Teach Draftr your names, jargon, and spelling",
            "Add vocabulary hints or deterministic wrong → right replacement rules that run locally before formatting.",
            "Add word",
            || focus_add = true,
            || dismiss = true,
        );
        if focus_add {
            ui.ctx()
                .memory_mut(|m| m.request_focus(Id::new("draftr_dict_right_input")));
        }
        if dismiss {
            actions.push(UiAction::DismissInfoBanner(DICTIONARY_BANNER_ID.to_owned()));
        }
        ui.add_space(10.0);
    }

    // Auto-Learned Suggestions Inbox (when non-empty)
    if !view.dictionary.suggestions.is_empty() {
        widgets::frame_titled_badge_help(
            ui,
            p,
            "Auto-Learned Suggestions",
            &format!("{} pending", view.dictionary.suggestions.len()),
            Some(p.accent),
            Some("Draftr noticed these post-paste corrections. Accept any to make it a permanent local rule."),
            false,
            |ui| {
                for (idx, s) in view.dictionary.suggestions.iter().enumerate() {
                    if idx > 0 {
                        ui.add_space(6.0);
                        widgets::hline_soft(ui, p);
                        ui.add_space(6.0);
                    }
                    ui.push_id(("dict_sug", s.id), |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                            ui.label(
                                RichText::new(format!(
                                    "heard '{}' → edited to '{}'",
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
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if widgets::ghost_btn(ui, p, "Dismiss", true).clicked() {
                                    actions.push(UiAction::DictDismissSuggestion(s.id));
                                }
                                if widgets::primary_btn(ui, p, "Accept", true).clicked() {
                                    actions.push(UiAction::DictAcceptSuggestion(s.id));
                                }
                            });
                        });
                    });
                }
            },
        );
        ui.add_space(10.0);
    }

    // + Add Word or Replacement Rule card (registered as TourRegistry anchor "dictionary.add")
    let add_rect = widgets::elevated_card(ui, p, false, Margin::symmetric(14, 12), |ui| {
        ui.label(
            RichText::new("+ Add Word or Replacement Rule")
                .size(13.5)
                .strong()
                .color(p.fg),
        );
        ui.add_space(8.0);

        let narrow = ui.available_width() < 520.0;
        let can_add = !state.right_input.trim().is_empty();
        let mut submit = false;

        if narrow {
            ui.add(
                TextEdit::singleline(&mut state.wrong_input)
                    .desired_width(f32::INFINITY)
                    .hint_text("Misheard / wrong (optional)"),
            );
            ui.add_space(6.0);
            let right_resp = ui.add(
                TextEdit::singleline(&mut state.right_input)
                    .id(Id::new("draftr_dict_right_input"))
                    .desired_width(f32::INFINITY)
                    .hint_text("Correct spelling (required)"),
            );
            if right_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                submit = true;
            }
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if painter_checkbox(ui, p, state.case_sensitive, "Case-sensitive").clicked() {
                    state.case_sensitive = !state.case_sensitive;
                }
                ui.label(RichText::new("Case-sensitive").size(12.5).color(p.muted));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::primary_btn(ui, p, "Add", can_add).clicked() {
                        submit = true;
                    }
                });
            });
        } else {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let field_w = ((ui.available_width() - 230.0) * 0.5).clamp(115.0, 220.0);
                ui.add(
                    TextEdit::singleline(&mut state.wrong_input)
                        .desired_width(field_w)
                        .hint_text("Misheard / wrong (optional)"),
                );
                ui.label(RichText::new("→").size(14.0).color(p.muted));
                let right_resp = ui.add(
                    TextEdit::singleline(&mut state.right_input)
                        .id(Id::new("draftr_dict_right_input"))
                        .desired_width(field_w)
                        .hint_text("Correct spelling"),
                );
                if right_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    submit = true;
                }
                if painter_checkbox(ui, p, state.case_sensitive, "Case-sensitive").clicked() {
                    state.case_sensitive = !state.case_sensitive;
                }
                ui.label(RichText::new("Case").size(12.0).color(p.muted))
                    .on_hover_text("Match exact capitalization");
                if widgets::primary_btn(ui, p, "Add", can_add).clicked() {
                    submit = true;
                }
            });
        }

        if submit && can_add {
            actions.push(UiAction::DictAddEntry {
                wrong: state.wrong_input.clone(),
                right: state.right_input.clone(),
                case_sensitive: state.case_sensitive,
            });
        }

        if let Some(err) = &state.error {
            ui.add_space(6.0);
            ui.label(RichText::new(err).size(12.0).color(p.rec));
        }
    });
    view.tour_registry.register("dictionary.add", add_rect);

    ui.add_space(10.0);

    // Search + Sort bar
    let sort_id = Id::new(DICT_SORT_STATE_ID);
    let mut sort_mode = ui
        .ctx()
        .data(|d| d.get_temp::<DictionarySort>(sort_id).unwrap_or_default());

    widgets::search_box(
        ui,
        p,
        &mut state.search,
        "Search dictionary words or rules…",
        None,
        "Clear search",
        None,
    );
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
        ui.label(RichText::new("Sort:").size(12.0).color(p.muted));
        for mode in DictionarySort::ALL {
            if filter_chip(ui, p, mode.label(), None, None, sort_mode == mode).clicked() {
                sort_mode = mode;
            }
        }
        if filter_chip(ui, p, "Starred only", None, Some(p.amber), state.only_starred).clicked() {
            state.only_starred = !state.only_starred;
        }
    });
    ui.ctx().data_mut(|d| d.insert_temp(sort_id, sort_mode));

    ui.add_space(10.0);

    // Rules list
    let entries = filter_and_sort_dictionary(
        &view.dictionary.entries,
        &state.search,
        state.only_starred,
        sort_mode,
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
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                    if entry.wrong.trim().is_empty() {
                        ui.label(RichText::new(&entry.right).size(13.5).strong().color(p.fg));
                        widgets::badge(ui, p, "Vocab", None);
                    } else {
                        ui.label(RichText::new(&entry.wrong).size(13.0).color(p.muted));
                        ui.label(RichText::new("→").size(13.0).color(p.accent));
                        ui.label(RichText::new(&entry.right).size(13.5).strong().color(p.fg));
                    }
                    if entry.case_sensitive {
                        widgets::badge(ui, p, "Case", Some(p.blue));
                    }
                    match entry.source {
                        DictSource::AutoLearned => {
                            widgets::badge(ui, p, "Auto-learned", Some(p.green));
                        }
                        DictSource::VibeCode => {
                            widgets::badge(ui, p, "Vibe Code", Some(p.accent));
                        }
                        DictSource::Manual => {}
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if close_icon_btn(ui, p, "Delete rule").clicked() {
                            actions.push(UiAction::DictRemoveEntry(entry.id));
                        }
                        if icon_toggle_btn(
                            ui,
                            p,
                            Icon::Star,
                            entry.starred,
                            p.amber,
                            if entry.starred { "Unstar entry" } else { "Star entry" },
                        )
                        .clicked()
                        {
                            actions.push(UiAction::DictToggleStar(entry.id));
                        }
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
                });
            });
        }
    });
}

fn render_snippets_tab(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut DictionaryUiState,
    actions: &mut Vec<UiAction>,
) {
    // Top info card with 3 clickable starter template chips
    widgets::elevated_card(ui, p, false, Margin::symmetric(14, 12), |ui| {
        widgets::label_with_help(
            ui,
            p,
            "Starter templates",
            13.5,
            true,
            Some("Expand spoken triggers into dynamic text or rich templates. Click a starter template to pre-fill the editor, then customize the trigger phrase."),
        );
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for tmpl in &SNIPPET_STARTER_TEMPLATES {
                if filter_chip(ui, p, tmpl.label, None, Some(p.accent), false)
                    .on_hover_text(format!("Pre-fill “{}” template", tmpl.label))
                    .clicked()
                {
                    apply_snippet_template(state, tmpl);
                }
            }
        });
    });

    ui.add_space(10.0);

    // + Add / Edit Snippet form (also registers TourRegistry anchor "dictionary.add")
    let editing_idx = state
        .editing_snippet_idx
        .filter(|&i| i < view.settings.snippets.len());
    let form_title = if editing_idx.is_some() {
        "Edit Voice Snippet"
    } else {
        "+ Add Voice Snippet"
    };
    let expansion_focused = ui
        .ctx()
        .memory(|m| m.has_focus(Id::new(DICT_SNIPPET_EXPANSION_ID)));

    let form_rect = widgets::elevated_card(ui, p, expansion_focused, Margin::symmetric(14, 12), |ui| {
        ui.label(RichText::new(form_title).size(13.5).strong().color(p.fg));
        ui.add_space(8.0);

        let narrow = ui.available_width() < 500.0;
        if narrow {
            ui.label(RichText::new("Trigger phrase").size(12.0).color(p.muted));
            ui.add(
                TextEdit::singleline(&mut state.snippet_trigger)
                    .desired_width(f32::INFINITY)
                    .hint_text("e.g. my email, meeting intro"),
            );
            ui.add_space(6.0);
            ui.label(RichText::new("Category (optional)").size(12.0).color(p.muted));
            ui.add(
                TextEdit::singleline(&mut state.snippet_category)
                    .desired_width(f32::INFINITY)
                    .hint_text("e.g. Email, Meetings, Prompts"),
            );
        } else {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let half = ((ui.available_width() - 10.0) * 0.5).max(120.0);
                ui.allocate_ui_with_layout(vec2(half, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.label(RichText::new("Trigger phrase").size(12.0).color(p.muted));
                    ui.add(
                        TextEdit::singleline(&mut state.snippet_trigger)
                            .desired_width(half)
                            .hint_text("e.g. my email, meeting intro"),
                    );
                });
                ui.allocate_ui_with_layout(vec2(half, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.label(RichText::new("Category (optional)").size(12.0).color(p.muted));
                    ui.add(
                        TextEdit::singleline(&mut state.snippet_category)
                            .desired_width(half)
                            .hint_text("e.g. Email, Meetings, Prompts"),
                    );
                });
            });
        }

        ui.add_space(8.0);

        // Format selector: Plain | Markdown | Rich HTML
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
            ui.label(RichText::new("Format:").size(12.0).color(p.muted));
            for fmt in [
                SnippetFormat::Plain,
                SnippetFormat::Markdown,
                SnippetFormat::RichHtml,
            ] {
                if filter_chip(
                    ui,
                    p,
                    snippet_format_label(fmt),
                    None,
                    None,
                    state.snippet_format == fmt,
                )
                .clicked()
                {
                    state.snippet_format = fmt;
                }
            }
        });

        ui.add_space(8.0);

        // Clickable dynamic variable chips that append directly into expansion text
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
            ui.label(RichText::new("Insert variable:").size(12.0).color(p.muted));
            for var in SNIPPET_DYNAMIC_VARS {
                if filter_chip(ui, p, var, None, Some(p.blue), false)
                    .on_hover_text(format!("Append {var} into expansion text"))
                    .clicked()
                {
                    append_snippet_variable(&mut state.snippet_expansion, var);
                }
            }
        });

        ui.add_space(6.0);
        ui.add(
            TextEdit::multiline(&mut state.snippet_expansion)
                .id(Id::new(DICT_SNIPPET_EXPANSION_ID))
                .desired_width(f32::INFINITY)
                .desired_rows(4)
                .hint_text("Expansion text… supports {{date}}, {{time}}, {{clipboard}}, {{app}}"),
        );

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
                "Save Changes"
            } else {
                "Save Snippet"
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
                || !state.snippet_trigger.is_empty()
                || !state.snippet_expansion.is_empty())
                && widgets::ghost_btn(ui, p, "Cancel", true).clicked()
            {
                state.editing_snippet_idx = None;
                state.snippet_trigger.clear();
                state.snippet_expansion.clear();
                state.snippet_category.clear();
                state.snippet_format = SnippetFormat::Plain;
                state.snippet_error = None;
            }
        });
    });
    view.tour_registry.register("dictionary.add", form_rect);

    ui.add_space(10.0);

    // Searchable snippets list
    widgets::search_box(
        ui,
        p,
        &mut state.search,
        "Search snippets by trigger, category, or text…",
        None,
        "Clear search",
        None,
    );
    ui.add_space(8.0);

    let filtered = filter_snippets(&view.settings.snippets, &state.search);
    widgets::elevated_card(ui, p, false, Margin::symmetric(14, 12), |ui| {
        if filtered.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(8.0);
                let msg = if view.settings.snippets.is_empty() {
                    "No voice snippets yet. Try one of the starter templates above."
                } else {
                    "No snippets match your search."
                };
                ui.add(Label::new(RichText::new(msg).size(13.0).color(p.muted)).wrap());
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
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                    ui.label(
                        RichText::new(&snip.trigger)
                            .size(13.5)
                            .strong()
                            .color(if snip.enabled { p.fg } else { p.muted }),
                    );
                    let fmt_tint = match snip.format {
                        SnippetFormat::Plain => None,
                        SnippetFormat::Markdown => Some(p.blue),
                        SnippetFormat::RichHtml => Some(p.accent),
                    };
                    widgets::badge(ui, p, snippet_format_label(snip.format), fmt_tint);
                    if !snip.category.trim().is_empty() {
                        widgets::badge(ui, p, snip.category.trim(), None);
                    }
                    let uses_lbl = if snip.use_count == 1 {
                        "1 use".to_owned()
                    } else {
                        format!("{} uses", snip.use_count)
                    };
                    widgets::badge(ui, p, &uses_lbl, None);

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if close_icon_btn(ui, p, "Delete snippet").clicked() {
                            actions.push(UiAction::DeleteSnippet(*orig_idx));
                        }
                        if widgets::secondary_btn(ui, p, "Edit", true).clicked() {
                            state.editing_snippet_idx = Some(*orig_idx);
                            state.snippet_trigger = snip.trigger.clone();
                            state.snippet_expansion = snip.expansion.clone();
                            state.snippet_category = snip.category.clone();
                            state.snippet_format = snip.format;
                            state.snippet_error = None;
                        }
                        let mut enabled = snip.enabled;
                        if widgets::pill_toggle(ui, p, &mut enabled)
                            .on_hover_text(if enabled {
                                "Snippet enabled"
                            } else {
                                "Snippet disabled"
                            })
                            .changed()
                        {
                            actions.push(UiAction::UpdateRichSnippet {
                                index: *orig_idx,
                                trigger: snip.trigger.clone(),
                                expansion: snip.expansion.clone(),
                                category: snip.category.clone(),
                                format: snip.format,
                                enabled,
                            });
                        }
                    });
                });
                ui.add_space(4.0);
                ui.add(
                    Label::new(
                        RichText::new(&snip.expansion)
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
pub fn apply_snippet_template(state: &mut DictionaryUiState, tmpl: &SnippetTemplate) {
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
// 3. Style & Writing Samples Screen
// ===========================================================================

/// Render the per-app Style Profile, Auto Cleanup, and Writing Samples screen.
pub fn render_style(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut StyleUiState,
    actions: &mut Vec<UiAction>,
) {
    // Header
    widgets::page_title_with_help(
        ui,
        p,
        "Style & writing samples",
        Some("Tune how Draftr shapes tone, casing, and punctuation for each app context — locally on your device."),
    );
    ui.add_space(10.0);

    // 5 App Category tabs
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for cat in StyleCategory::ALL {
            let count = view.style_profile.samples_for(cat).len();
            let count_opt = (count > 0).then_some(count);
            if filter_chip(ui, p, cat.label(), count_opt, None, state.selected_category == cat)
                .clicked()
            {
                state.selected_category = cat;
                state.error = None;
            }
        }
    });
    ui.add_space(12.0);

    let category = state.selected_category;
    let cfg = view.style_profile.config_for(category);

    // Visual Style Level Cards (registered as TourRegistry anchor "style.cards")
    let style_cards_rect = widgets::elevated_card(ui, p, false, Margin::symmetric(14, 12), |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!("{} · Style Level", category.label()))
                    .size(14.5)
                    .strong()
                    .color(p.fg),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add(
                    TextEdit::singleline(&mut state.preview_input)
                        .desired_width((ui.available_width() - 8.0).clamp(150.0, 260.0))
                        .hint_text("Type to preview formatting…"),
                );
            });
        });
        ui.label(
            RichText::new("Examples show possible AI wording. Your text previews formatting.")
                .size(12.0)
                .color(p.muted),
        );
        ui.add_space(10.0);

        let avail = ui.available_width();
        let cols = if avail >= 760.0 {
            5
        } else if avail >= 480.0 {
            3
        } else if avail >= 320.0 {
            2
        } else {
            1
        };
        let gap = 8.0_f32;
        let card_w = ((avail - gap * (cols as f32 - 1.0)) / cols as f32).max(120.0);

        for row in StyleLevel::ALL.chunks(cols) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for &lvl in row {
                    let selected = cfg.level == lvl;
                    let preview_text =
                        format_style_level_preview(category, lvl, &cfg, &state.preview_input);
                    let card = render_style_level_card(
                        ui,
                        p,
                        lvl,
                        &preview_text,
                        selected,
                        card_w,
                    );
                    if card.clicked() && !selected {
                        actions.push(UiAction::StyleSetLevel {
                            category,
                            level: lvl,
                        });
                    }
                }
            });
            ui.add_space(gap);
        }

        // Fine-tuning switches for deterministic Tier-0 shaping
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(14.0, 6.0);
            let mut lower = cfg.lowercase_start;
            let mut drop_dot = cfg.drop_trailing_period;
            let mut keep_c = cfg.keep_contractions;
            let mut changed = false;

            ui.horizontal(|ui| {
                if widgets::pill_toggle(ui, p, &mut lower).changed() {
                    changed = true;
                }
                ui.label(RichText::new("Lowercase start").size(12.2).color(p.muted));
            });
            ui.horizontal(|ui| {
                if widgets::pill_toggle(ui, p, &mut drop_dot).changed() {
                    changed = true;
                }
                ui.label(
                    RichText::new("Drop trailing period")
                        .size(12.2)
                        .color(p.muted),
                );
            });
            ui.horizontal(|ui| {
                if widgets::pill_toggle(ui, p, &mut keep_c).changed() {
                    changed = true;
                }
                ui.label(RichText::new("Keep contractions").size(12.2).color(p.muted));
            });

            if changed {
                actions.push(UiAction::StyleSetFlags {
                    category,
                    lowercase_start: lower,
                    drop_trailing_period: drop_dot,
                    keep_contractions: keep_c,
                });
            }
        });
    });
    view.tour_registry.register("style.cards", style_cards_rect);

    ui.add_space(12.0);

    // Auto Cleanup Level 3-card strip (None / Light / Medium)
    widgets::frame_titled(ui, p, "Auto Cleanup Level", None, false, |ui| {
        let avail = ui.available_width();
        let cols = if avail >= 480.0 { 3 } else { 1 };
        let gap = 8.0_f32;
        let card_w = ((avail - gap * (cols as f32 - 1.0)) / cols as f32).max(130.0);

        let cards: [(AutoCleanupLevel, &str, &str); 3] = [
            (
                AutoCleanupLevel::None,
                "None",
                "Keep raw transcription verbatim with no automatic filler cleanup.",
            ),
            (
                AutoCleanupLevel::Light,
                "Light",
                "Strip vocal fillers (um, uh) while preserving your exact wording.",
            ),
            (
                AutoCleanupLevel::Medium,
                "Medium",
                "Remove fillers and apply spoken self-corrections automatically.",
            ),
        ];

        for row in cards.chunks(cols) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for &(lvl, title, desc) in row {
                    let selected = cfg.auto_cleanup == lvl;
                    if render_selectable_blueprint_card(ui, p, title, desc, selected, card_w)
                        .clicked()
                        && !selected
                    {
                        actions.push(UiAction::StyleSetAutoCleanup {
                            category,
                            level: lvl,
                        });
                    }
                }
            });
            if cols == 1 {
                ui.add_space(6.0);
            }
        }
    });

    ui.add_space(12.0);

    // Writing Samples panel
    let samples = view.style_profile.samples_for(category);
    let sample_focused = ui.ctx().memory(|m| m.has_focus(Id::new(STYLE_SAMPLE_ID)));

    widgets::frame_titled_badge_help(
        ui,
        p,
        "Writing Samples",
        &format!("{}/{}", samples.len(), MAX_SAMPLES_PER_CATEGORY),
        Some(p.accent),
        Some("Add up to 5 short, authentic examples of how you write in this category. Draftr uses them locally to match your cadence, casing, and punctuation — never copying their content."),
        sample_focused,
        |ui| {
            if !samples.is_empty() {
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
                                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                                    if close_icon_btn(ui, p, "Delete writing sample").clicked() {
                                        actions.push(UiAction::StyleRemoveSample(sample.id));
                                    }
                                    let text_w = (ui.available_width() - 6.0).max(100.0);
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
                                                .size(11.0)
                                                .color(p.faint),
                                            );
                                        },
                                    );
                                });
                            });
                        });
                }
                ui.add_space(10.0);
            }

            if samples.len() < MAX_SAMPLES_PER_CATEGORY {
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
                        .hint_text("Paste a short message, email, or reply you wrote (<= 400 chars)…"),
                );
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    let can_add = !state.new_sample_text.trim().is_empty() && !over_limit;
                    if widgets::primary_btn(ui, p, "Add Sample", can_add).clicked() {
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

                // Optional 1-click import from recent matching History dictation
                if let Some(recent_text) = find_importable_history_sample(view, category, &samples) {
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new("From recent history:")
                                .size(11.5)
                                .color(p.faint),
                        );
                        let preview = if recent_text.chars().count() > 48 {
                            format!(
                                "“{}…”",
                                recent_text.chars().take(47).collect::<String>()
                            )
                        } else {
                            format!("“{recent_text}”")
                        };
                        if widgets::ghost_btn(ui, p, &format!("Use {preview}"), true).clicked() {
                            actions.push(UiAction::StyleImportSampleFromHistory {
                                category,
                                text: recent_text,
                            });
                        }
                    });
                }
            } else {
                ui.label(
                    RichText::new(
                        "You have reached the 5-sample limit for this category. Remove one above to add another.",
                    )
                    .size(12.2)
                    .color(p.muted),
                );
            }

            if let Some(err) = &state.error {
                ui.add_space(6.0);
                ui.label(RichText::new(err).size(12.0).color(p.rec));
            }
        },
    );
}

fn find_importable_history_sample(
    view: &UiView<'_>,
    category: StyleCategory,
    existing: &[&crate::style_profile::WritingSample],
) -> Option<String> {
    view.history.iter().rev().take(20).find_map(|entry| {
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
        Some(text.to_owned())
    })
}

fn render_style_level_card(
    ui: &mut Ui,
    p: &Palette,
    level: StyleLevel,
    preview_text: &str,
    selected: bool,
    width: f32,
) -> egui::Response {
    let fill = if selected {
        blend(p.surface, p.accent, if p.dark { 0.16 } else { 0.09 })
    } else {
        p.bg
    };
    let stroke = if selected {
        Stroke::new(1.6_f32, p.accent)
    } else {
        Stroke::new(1.0_f32, p.line_soft())
    };
    let title = style_level_card_title(level);
    let inner_w = (width - 20.0).max(96.0);

    let frame_resp = widgets::vframe(
        ui,
        Frame::default()
            .fill(fill)
            .stroke(stroke)
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(10, 10)),
        |ui| {
            ui.set_width(inner_w);
            ui.set_max_width(inner_w);
            ui.set_min_height(96.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(title)
                        .size(14.0)
                        .strong()
                        .color(if selected { p.accent } else { p.fg }),
                );
                if selected {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (cr, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                        widgets::draw_icon(ui.painter(), cr, Icon::Check, p.accent);
                    });
                }
            });
            ui.add_space(6.0);
            ui.add(
                Label::new(
                    RichText::new(format!("“{preview_text}”"))
                        .size(11.8)
                        .color(p.muted),
                )
                .wrap(),
            );
        },
    )
    .response;

    let hit = ui
        .interact(
            frame_resp.rect,
            Id::new(("style_level_card", level.id())),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(level.instruction());
    if hit.has_focus() {
        ui.painter().rect_stroke(
            frame_resp.rect.expand(2.0),
            CornerRadius::same(12),
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Outside,
        );
    }
    hit
}

fn render_selectable_blueprint_card(
    ui: &mut Ui,
    p: &Palette,
    title: &str,
    desc: &str,
    selected: bool,
    width: f32,
) -> egui::Response {
    let fill = if selected {
        blend(p.surface, p.accent, if p.dark { 0.16 } else { 0.09 })
    } else {
        p.bg
    };
    let stroke = if selected {
        Stroke::new(1.5_f32, p.accent)
    } else {
        Stroke::new(1.0_f32, p.line_soft())
    };
    let inner_w = (width - 22.0).max(100.0);

    let frame_resp = widgets::vframe(
        ui,
        Frame::default()
            .fill(fill)
            .stroke(stroke)
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(11, 9)),
        |ui| {
            ui.set_width(inner_w);
            ui.set_max_width(inner_w);
            ui.set_min_height(66.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(title)
                        .size(13.5)
                        .strong()
                        .color(if selected { p.accent } else { p.fg }),
                );
                if selected {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (cr, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                        widgets::draw_icon(ui.painter(), cr, Icon::Check, p.accent);
                    });
                }
            });
            ui.add_space(4.0);
            ui.add(Label::new(RichText::new(desc).size(11.8).color(p.muted)).wrap());
        },
    )
    .response;

    let hit = ui
        .interact(
            frame_resp.rect,
            Id::new(("cleanup_level_card", title)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if hit.has_focus() {
        ui.painter().rect_stroke(
            frame_resp.rect.expand(2.0),
            CornerRadius::same(12),
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Outside,
        );
    }
    hit
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Page, Snap};
    use crate::dictionary::{AutoLearnSuggestion, DictSource, DictionaryEntry, DictionaryStore};
    use crate::engine::{EngineState, FileImportSnapshot, Phase};
    use crate::storage::Settings;
    use crate::style_profile::{CategoryStyleConfig, StyleCategory, StyleLevel};
    use crate::theme::ThemeId;
    use crate::ui::{test_stores, HistoryStatsView, ModelStatusSnapshot};
    use crate::updater::UpdateSnapshot;
    use std::collections::VecDeque;

    fn linearize_channel(c: u8) -> f64 {
        let s = f64::from(c) / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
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
                created_unix: 100,
            },
            DictionaryEntry {
                id: 2,
                wrong: "parakeet".into(),
                right: "Parakeet".into(),
                case_sensitive: false,
                starred: true,
                source: DictSource::AutoLearned,
                hits: 3,
                created_unix: 300,
            },
            DictionaryEntry {
                id: 3,
                wrong: "".into(),
                right: "antigravity".into(),
                case_sensitive: false,
                starred: false,
                source: DictSource::Manual,
                hits: 0,
                created_unix: 200,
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
    fn style_preview_formatting_reflects_each_level_and_custom_input() {
        let base = CategoryStyleConfig::default_for(StyleCategory::WorkMessages);
        let input = "Um, We can't ship the update until it's verified.";

        assert_eq!(
            format_style_level_preview(StyleCategory::WorkMessages, StyleLevel::VeryCasual, &base, input),
            "we can't ship the update until it's verified"
        );
        assert_eq!(
            format_style_level_preview(StyleCategory::WorkMessages, StyleLevel::Casual, &base, input),
            "We can't ship the update until it's verified"
        );
        assert_eq!(
            format_style_level_preview(StyleCategory::WorkMessages, StyleLevel::Neutral, &base, input),
            "We can't ship the update until it's verified."
        );
        assert_eq!(
            format_style_level_preview(StyleCategory::WorkMessages, StyleLevel::Formal, &base, input),
            "We cannot ship the update until it is verified."
        );
        assert_eq!(
            format_style_level_preview(StyleCategory::WorkMessages, StyleLevel::Excited, &base, input),
            "We can't ship the update until it's verified!"
        );

        // Card display labels match Blueprint design grammar
        assert_eq!(style_level_card_title(StyleLevel::VeryCasual), "very casual");
        assert_eq!(style_level_card_title(StyleLevel::Formal), "Formal.");
        assert_eq!(style_level_card_title(StyleLevel::Excited), "Excited!");

        // Clearing the field shows the wording examples again, for every context.
        for category in StyleCategory::ALL {
            let examples: std::collections::HashSet<_> = StyleLevel::ALL
                .into_iter()
                .map(|level| {
                    format_style_level_preview(category, level, &base, "   ")
                        .to_lowercase()
                        .replace(|c: char| !c.is_alphanumeric(), "")
                })
                .collect();
            assert_eq!(examples.len(), StyleLevel::ALL.len(), "{}", category.label());
        }
    }

    #[test]
    fn inline_highlight_meets_wcag_aa_across_all_18_themes() {
        for theme in ThemeId::ALL {
            let p = theme.palette();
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
        }
    }

    #[test]
    fn snippet_templates_and_dynamic_variable_append_work() {
        let mut st = DictionaryUiState::default();
        apply_snippet_template(&mut st, &SNIPPET_STARTER_TEMPLATES[0]);
        assert_eq!(st.snippet_trigger, "meeting intro");
        assert!(st.snippet_expansion.contains("{{date}}"));
        assert_eq!(st.snippet_format, SnippetFormat::Markdown);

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
        let snap = Snap {
            phase: Phase::Idle,
            started: None,
            generation: 0,
            anchor: 0,
            engine: EngineState::Ready("Parakeet".into()),
            status: "Ready".into(),
            live_text: String::new(),
            live_note: String::new(),
            recording_error: String::new(),
            outcome: None,
        };
        let levels = VecDeque::new();
        let history_stats = HistoryStatsView::default();
        let model_status = ModelStatusSnapshot::default();
        let update_status = UpdateSnapshot::default();
        let file_import = FileImportSnapshot::default();
        let stores = test_stores();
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
                page: Page::Transforms,
                settings: &settings,
                snap: &snap,
                levels: &levels,
                history: &[],
                history_stats: &history_stats,
                favorites: &[],
                vocab_suggestions: &[],
                models: &[],
                ollama_available: false,
                mics: &[],
                model_status: &model_status,
                update_status: &update_status,
                api_keys_present: (false, false, false),
                elevenlabs_key_present: false,
                hotkey_display: "Right Ctrl",
                hotkey_parts: &[],
                demo_recording: false,
                demo_score_tooltip: false,
                retained: &[],
                clipboard_recovery: false,
                assistant_reply: None,
                assistant_speaking: false,
                meeting_active: false,
                file_import: &file_import,
                toast: None,
                time_secs: 1.0,
                dictionary: &dict_store,
                folders: &stores.folders,
                scratchpad: &stores.scratchpad,
                tasks_store: &stores.tasks_store,
                unified_tasks: &stores.unified_tasks,
                transforms: &stores.transforms,
                transform_run: &stores.transform_run,
                style_profile: &stores.style_profile,
                insights_report: &stores.insights_report,
                voice_profile: &stores.voice_profile,
                voice_profile_cache: &stores.voice_profile_cache,
                meeting_templates: &stores.meeting_templates,
                meeting_skills: &stores.meeting_skills,
                meeting_qa: &stores.meeting_qa,
                local_llm_status: &stores.local_llm_status,
                installed_local_llm_ids: &stores.installed_local_llm_ids,
                vibe_stats: &stores.vibe_stats,
                active_call: None,
                tour_registry: &tour_registry,
                checklist: &stores.checklist,
                mic_quiz: &stores.mic_quiz,
                stacked_in_flight: 0,
                deeplink_os_registered: false,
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
                        render_transforms(ui, &p, &view, &mut tf_ui, &mut actions);
                        render_dictionary_and_snippets(ui, &p, &view, &mut dict_ui, &mut actions);
                        render_style(ui, &p, &view, &mut style_ui, &mut actions);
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
        }

        // Also exercise Custom Transform creator + Snippets tab at compact width (480x760)
        tf_ui.editor.manage_recipes = true;
        tf_ui.creating_custom = true;
        dict_ui.tab = DictionaryTab::Snippets;
        apply_snippet_template(&mut dict_ui, &SNIPPET_STARTER_TEMPLATES[0]);
        tour_registry.begin_frame();
        let mut actions = Vec::new();
        let view = UiView {
            page: Page::Dictionary,
            settings: &settings,
            snap: &snap,
            levels: &levels,
            history: &[],
            history_stats: &history_stats,
            favorites: &[],
            vocab_suggestions: &[],
            models: &[],
            ollama_available: false,
            mics: &[],
            model_status: &model_status,
            update_status: &update_status,
            api_keys_present: (false, false, false),
            elevenlabs_key_present: false,
            hotkey_display: "Right Ctrl",
            hotkey_parts: &[],
            demo_recording: false,
            demo_score_tooltip: false,
            retained: &[],
            clipboard_recovery: false,
            assistant_reply: None,
            assistant_speaking: false,
            meeting_active: false,
            file_import: &file_import,
            toast: None,
            time_secs: 2.0,
            dictionary: &dict_store,
            folders: &stores.folders,
            scratchpad: &stores.scratchpad,
            tasks_store: &stores.tasks_store,
            unified_tasks: &stores.unified_tasks,
            transforms: &stores.transforms,
            transform_run: &stores.transform_run,
            style_profile: &stores.style_profile,
            insights_report: &stores.insights_report,
            voice_profile: &stores.voice_profile,
            voice_profile_cache: &stores.voice_profile_cache,
            meeting_templates: &stores.meeting_templates,
            meeting_skills: &stores.meeting_skills,
            meeting_qa: &stores.meeting_qa,
            local_llm_status: &stores.local_llm_status,
            installed_local_llm_ids: &stores.installed_local_llm_ids,
            vibe_stats: &stores.vibe_stats,
            active_call: None,
            tour_registry: &tour_registry,
            checklist: &stores.checklist,
            mic_quiz: &stores.mic_quiz,
            stacked_in_flight: 0,
            deeplink_os_registered: false,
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
                    render_transforms(ui, &p, &view, &mut tf_ui, &mut actions);
                    render_dictionary_and_snippets(ui, &p, &view, &mut dict_ui, &mut actions);
                });
            },
        );
        assert!(tour_registry.rect_of("transforms.grid").is_some());
        assert!(tour_registry.rect_of("dictionary.add").is_some());
    }
}
