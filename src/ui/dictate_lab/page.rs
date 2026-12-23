//! Prompt Lab as drawn for Command deck and the Line: your prompt in one large box, how good it is
//! right under it, and what would help as a list you can tick.
//!
//! Only the arrangement lives here. The box, its notes, versions, scoring and what is sent are the
//! same code Original uses.
use super::*;
use crate::ui::{
    look_pages::{self as look, BoxStyle, Kind, GAP},
    personalize::render_inline_error,
    widgets::Icon,
    FeatureWindow,
};
use eframe::egui::Id;

const TITLE: &str = "Make a prompt clearer";
const PLAIN: &str = "Prompt Lab";
/// Room under the main buttons before they count as off the screen.
const FOLD: f32 = 16.0;

/// What the page and the bar under it have to agree on, measured while drawing.
#[derive(Clone, Copy, Default)]
struct Fold {
    /// The main buttons would be off the screen, so they sit in the bar under the page.
    pinned: bool,
    /// How tall that bar is, and how much of it is above the end of the main buttons.
    bar: f32,
    above: f32,
}

fn fold(ctx: &egui::Context) -> Fold {
    ctx.data(|d| d.get_temp(Id::new("look-lab-fold"))).unwrap_or_default()
}

fn set_fold(ctx: &egui::Context, to: Fold) {
    ctx.data_mut(|d| d.insert_temp(Id::new("look-lab-fold"), to));
}

/// The main buttons have to be drawn in a bar under the page this time.
pub fn page_needs_bar(ctx: &egui::Context, state: &LabUiState) -> bool {
    let pinned = fold(ctx).pinned && !state.panel_open();
    if !pinned {
        set_fold(ctx, Fold::default());
    }
    pinned
}

/// The bar under the page. `over` is how much room it takes outside its own content.
pub fn render_page_bar(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut LabUiState, over: f32, actions: &mut Vec<UiAction>) {
    let top = ui.cursor().top();
    ui.spacing_mut().item_spacing.y = 0.0;
    let above = main_buttons(ui, p, view, state, false, actions) - top;
    let bar = ui.min_rect().bottom() - top + over;
    set_fold(ui.ctx(), Fold { pinned: true, bar, above });
    // The floating note keeps clear of it.
    let covered = ui.ctx().screen_rect().bottom() - top + over;
    ui.ctx().data_mut(|d| d.insert_temp(Id::new("lab_compact_bottom_total_h"), covered));
}

pub fn render_page(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut LabUiState, actions: &mut Vec<UiAction>) {
    if view.retained.is_empty() {
        state.show_recovery = false;
    }
    ui.spacing_mut().item_spacing.y = 0.0;
    let pinned = fold(ui.ctx()).pinned && !state.panel_open();
    if state.show_project_popover {
        project(ui, p, view, state, actions);
    } else if state.panel_open() {
        library(ui, p, view, state, actions);
    } else {
        prompt(ui, p, view, state, actions);
    }

    let notes = state.custom_annotations.len();
    let busy = !state.busy_label.is_empty();
    // After the page, so pressing Improve still sees a note you were typing. Over a panel too,
    // because what you say goes into it for as long as it is open.
    render_floating_annotation_box(ui, p, view, state, busy, pinned);
    if state.custom_annotations.len() != notes {
        actions.push(UiAction::LabPreviewInputsChanged);
    }
}

fn prompt(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut LabUiState, actions: &mut Vec<UiAction>) {
    let ctx = ui.ctx().clone();
    // Not the cursor: a warning above the page takes room on the screen as well.
    let start = ui.min_rect().top();
    let bar = fold(&ctx);
    let room = ui.clip_rect().height() + bar.bar;
    let busy = !state.busy_label.is_empty();
    let empty = state.draft.trim().is_empty();
    // The app can replace the prompt, so a highlight counts only while its words are still there.
    if state.draft_selection.as_ref().is_some_and(|(a, b, words)| extract_char_slice(&state.draft, *a, *b) != *words) {
        state.draft_selection = None;
    }

    render_clipboard_recovery_banner(ui, p, view, actions);
    undo(ui, p, state, actions);
    title(ui, p, view, state, busy, actions);
    ui.add_space(12.0);
    look::write_tabs(ui, p, view, Page::Lab, actions);
    ui.add_enabled_ui(!busy, |ui| versions(ui, p, state, actions));
    ui.add_space(14.0);

    let most = look::pad_room(ui, room);
    let compare = if state.show_diff { state.prev_draft.clone() } else { None };
    if let Some(before) = compare {
        let shown = before_and_after(ui, p, &before, &state.draft, most);
        view.tour_registry.track("lab.draft", &shown);
        view.tour_registry.track("lab.editor", &shown);
    } else {
        let id = Id::new(LAB_DRAFT_ID);
        let style = BoxStyle::large(most, "What do you want the AI to do?".into());
        look::pad(ui, p, id, most, |ui| render_lab_draft_editor(ui, p, state, id, style, busy, Some(view.tour_registry), actions));
        look::name_it(ui, id, "Your prompt");
    }
    under_the_box(ui, p, state, busy, actions);

    if !empty {
        score(ui, p, view, state);
        what_would_help(ui, p, state, busy, actions);
    }

    // The main buttons stay where they are as long as they fit on the screen.
    ui.add_space(14.0);
    let here = ui.cursor().top();
    let end = if bar.pinned { here + bar.above } else { main_buttons(ui, p, view, state, true, actions) };
    let pinned = end - start + FOLD > room;
    if pinned != bar.pinned {
        set_fold(&ctx, Fold { pinned, ..Fold::default() });
        ctx.request_repaint();
    }
    if bar.pinned {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(GAP, GAP);
            other_buttons(ui, p, state, busy, actions);
        });
    }

    ui.add_space(20.0);
    around_it(ui, p, view, state, busy, actions);
}

fn title(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut LabUiState, busy: bool, actions: &mut Vec<UiAction>) {
    let can_new = !busy
        && (!state.draft.trim().is_empty()
            || !state.custom_annotations.is_empty()
            || !state.annotation_draft.trim().is_empty()
            || state.project_folder.is_some()
            || state.assessment.is_some());
    let head = look::head(ui, p, TITLE, PLAIN, &[
        ("Options", "Prompt Lab options (Ctrl+,)", Kind::Plain, true),
        ("Library", "Library", Kind::Plain, true),
        ("New prompt", "New prompt", Kind::Plain, can_new),
    ]);
    view.tour_registry.track("lab.more", &head[1]);
    if head[0].clicked() {
        actions.push(if view.feature_options_open == Some(FeatureWindow::PromptLab) {
            UiAction::CloseFeatureOptions
        } else {
            UiAction::OpenFeatureOptions { window: FeatureWindow::PromptLab, home_tab: None, highlight: None }
        });
    }
    if head[1].clicked() {
        state.show_library = true;
    }
    if head[2].clicked() {
        (state.show_models_popover, state.score_breakdown_pinned, state.save_fav_open) = (false, false, false);
        actions.push(UiAction::LabNewDraft);
    }
}

fn versions(ui: &mut Ui, p: &Palette, state: &mut LabUiState, actions: &mut Vec<UiAction>) {
    if state.revisions.len() < 2 {
        return;
    }
    // Drop the "v2 · " the app puts in front: the button says which version it is.
    let about = |label: &str| label.split_once(" · ").map_or(label, |(_, rest)| rest).to_owned();
    ui.add_space(10.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(GAP, GAP);
        if state.revisions.len() <= 5 {
            for (i, label) in &state.revisions {
                let on = *i == state.current_rev;
                if look::choice(ui, p, &format!("Version {}", i + 1), on, &about(label)).clicked() && !on {
                    actions.push(UiAction::LabSelectRevision(*i));
                }
            }
        } else {
            let now = format!("Version {} of {}", state.current_rev + 1, state.revisions.len());
            widgets::bounded_combo(ui, "look-lab-versions", now, Some("Go back to an older version"), 170.0, |ui| {
                for (i, label) in state.revisions.iter().rev() {
                    let on = *i == state.current_rev;
                    if ui.selectable_label(on, format!("Version {}: {}", i + 1, about(label))).clicked() && !on {
                        actions.push(UiAction::LabSelectRevision(*i));
                    }
                }
            });
        }
        if state.prev_draft.is_some() {
            let label = if state.show_diff { "Hide the comparison".to_owned() } else { format!("Compare with version {}", state.current_rev.max(1)) };
            if look::button(ui, p, &label, Kind::Plain, true, "").clicked() {
                state.show_diff = !state.show_diff;
            }
        }
    });
}

fn before_and_after(ui: &mut Ui, p: &Palette, before: &str, after: &str, most: f32) -> Response {
    let show = |ui: &mut Ui, name: &str, text: &str| {
        ui.label(RichText::new(name).font(look::semibold(15.0)).color(p.fg));
        ui.add_space(6.0);
        look::reading(ui, p, name, text, 16.0, most);
    };
    ui.scope(|ui| {
        if ui.available_width() >= 560.0 {
            ui.spacing_mut().item_spacing.x = 18.0;
            ui.columns(2, |cols| {
                show(&mut cols[0], "Before", before);
                show(&mut cols[1], "After", after);
            });
        } else {
            show(ui, "Before", before);
            ui.add_space(14.0);
            show(ui, "After", after);
        }
    })
    .response
}

/// A note on the highlighted words, with Copy and Save beside it.
fn under_the_box(ui: &mut Ui, p: &Palette, state: &mut LabUiState, busy: bool, actions: &mut Vec<UiAction>) {
    let empty = state.draft.trim().is_empty();
    ui.add_space(6.0);
    let picked = state.draft_selection.clone().filter(|_| !state.show_diff && !busy);
    let keys = if empty { look::row_width(ui, &["Try a sample"]) } else { look::SYMBOL * 2.0 + GAP };
    let (mut note_on, mut save) = (None, false);
    let words = |ui: &mut Ui| {
        if let Some((_, _, words)) = picked {
            let resp = look::button(ui, p, "Note on highlighted words", Kind::Plain, true, "Say what should change there (Ctrl+Shift+A)");
            if resp.clicked() {
                note_on = Some((words, resp.rect.left_bottom()));
            }
        } else if !empty && !state.show_diff {
            ui.add_space(9.0);
            look::note(ui, p, "Highlight words to pin a note on them.");
        }
    };
    look::beside(ui, keys, 150.0, words, |ui| {
        if empty {
            if look::button(ui, p, "Try a sample", Kind::Plain, !busy, "").clicked() {
                LAB_SAMPLE_PROMPT.clone_into(&mut state.draft);
                actions.push(UiAction::LabDraftChanged(LAB_SAMPLE_PROMPT.to_owned()));
            }
            return;
        }
        if look::symbol(ui, p, Icon::Copy, "Copy the prompt", None, true).clicked() {
            actions.push(UiAction::CopyText(state.draft.clone(), "Copied draft"));
        }
        save = look::symbol(ui, p, Icon::Star, "Save to library", None, true).clicked();
    });
    if let Some((words, at)) = note_on {
        state.floating_annotation = Some(FloatingAnnotationState {
            quote: sanitize_annotation_quote(&words),
            note: String::new(),
            anchor_pos: [at.x, at.y],
            opened_frame: ui.ctx().cumulative_pass_nr(),
            needs_focus: true,
        });
    }
    if save {
        state.save_fav_open = !state.save_fav_open;
        if state.save_fav_open {
            ui.memory_mut(|m| m.request_focus(Id::new(LAB_SAVE_FAV_NAME_ID)));
        }
    }
    if state.save_fav_open && !empty {
        ui.add_space(8.0);
        let room = (ui.available_width() - look::row_width(ui, &["Save prompt", "Cancel"]) - GAP * 2.0 - 1.0).max(120.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            let typed = look::field(ui, p, Id::new(LAB_SAVE_FAV_NAME_ID), &mut state.save_fav_name, "Name for this prompt", "Give it a short name", room);
            let enter = typed.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let name = state.save_fav_name.trim();
            if (look::button(ui, p, "Save prompt", Kind::Plain, !name.is_empty(), "").clicked() || enter) && !name.is_empty() {
                actions.push(UiAction::LabSaveFavorite(name.to_owned()));
            }
            if look::button(ui, p, "Cancel", Kind::Plain, true, "").clicked() {
                state.save_fav_open = false;
            }
        });
    }
}

fn score(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut LabUiState) {
    ui.add_space(14.0);
    let Some((a, points)) = state.assessment.as_ref().and_then(|a| Some((a, a.score?))) else {
        look::note(ui, p, "Not scored yet.");
        return;
    };
    let open = state.score_breakdown_pinned || view.demo_score_tooltip;
    let label = if open { "Hide the reasons" } else { "See why" };
    let mut toggle = false;
    let keys = look::row_width(ui, &["Hide the reasons"]);
    let words = |ui: &mut Ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            ui.label(RichText::new(fmt_half(points)).font(FontId::new(44.0, FontFamily::Name("brand".into()))).color(p.fg));
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                let mut line = "out of 10".to_owned();
                if let Some(old) = a.prev_score {
                    line += &match ((points - old) * 2.0).round() {
                        d if d > 0.0 => format!(", up from {}", fmt_half(old)),
                        d if d < 0.0 => format!(", down from {}", fmt_half(old)),
                        _ => ", same as before".to_owned(),
                    };
                }
                if state.assessment_stale {
                    line += ". You changed the prompt since.";
                }
                look::note(ui, p, &line);
                ui.add_space(3.0);
                let verdict = if a.summary.trim().is_empty() && is_paste_ready_assessment(Some(a)) { "Ready to use as it is." } else { a.summary.trim() };
                ui.add(egui::Label::new(RichText::new(verdict).size(15.0).color(p.fg)).wrap());
            });
        });
    };
    look::beside(ui, keys, 240.0, words, |ui| {
        toggle = look::button(ui, p, label, Kind::Plain, true, "").clicked();
    });
    if open {
        ui.add_space(10.0);
        reasons(ui, p, view, a);
    }
    if toggle {
        state.score_breakdown_pinned = !state.score_breakdown_pinned;
    }
}

/// How well the prompt does on each thing that is checked.
fn reasons(ui: &mut Ui, p: &Palette, view: &UiView<'_>, a: &LabAssessmentView) {
    let ink = |ui: &Ui, text: &str, color| ui.fonts(|f| f.layout_no_wrap(text.to_owned(), FontId::proportional(15.0), color));
    let names: Vec<_> = a.criteria.iter().map(|(name, _)| ink(ui, &criterion_display_label(name), p.fg)).collect();
    let left = names.iter().map(|n| n.size().x).fold(0.0_f32, f32::max);
    let w = ui.available_width().min(560.0);
    for ((name, value), words) in a.criteria.iter().zip(names) {
        let value = value.clamp(0.0, 5.0);
        let says = ink(ui, &format!("{} of 5", fmt_half(value)), p.muted);
        let (row, resp) = ui.allocate_exact_size(vec2(w, 27.0), Sense::hover());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, format!("{}: {} of 5", criterion_display_label(name), fmt_half(value))));
        let bar = Rect::from_min_max(pos2(row.left() + left + 14.0, row.center().y - 7.0), pos2(row.right() - 62.0, row.center().y + 7.0));
        let done = bar.left() + bar.width() * value / 5.0;
        // Command deck counts in blocks, the Line in one stroke.
        let blocks = if view.settings.look == crate::look_style::Look::CommandDeck { 10 } else { 1 };
        let round = CornerRadius::same(if blocks == 1 { 7 } else { 0 });
        let step = (bar.width() + 3.0) / blocks as f32;
        for i in 0..blocks {
            let x = bar.left() + step * i as f32;
            let block = Rect::from_min_max(pos2(x, bar.top()), pos2(x + step - 3.0, bar.bottom()));
            ui.painter().rect_filled(block, round, p.surface2);
            let full = Rect::from_min_max(block.min, pos2(done.min(block.right()), block.bottom()));
            if full.width() > 1.0 {
                ui.painter().rect_filled(full, round, p.accent);
            }
        }
        ui.painter().galley(pos2(row.left(), row.center().y - words.size().y * 0.5), words, p.fg);
        ui.painter().galley(pos2(row.right() - says.size().x, row.center().y - says.size().y * 0.5), says, p.muted);
    }
    ui.add_space(4.0);
    if let Some(cap) = a.ceiling_reason.as_deref().filter(|c| !c.trim().is_empty()) {
        look::note(ui, p, &format!("What holds the score down: {cap}"));
        ui.add_space(4.0);
    }
    if !a.by.trim().is_empty() {
        look::note(ui, p, &format!("Checked by {}", a.by.trim()));
    }
}

fn what_would_help(ui: &mut Ui, p: &Palette, state: &mut LabUiState, busy: bool, actions: &mut Vec<UiAction>) {
    let gaps = state.assessment.as_ref().map(|a| a.gaps.clone()).unwrap_or_default();
    let mut changed = false;
    if !gaps.is_empty() {
        let ready = !state.assessment_stale && is_paste_ready_assessment(state.assessment.as_ref());
        look::part(ui, p, if ready { "Ready to use. These are extras" } else { "What would help" });
        for (i, gap) in gaps.iter().enumerate() {
            let on = state.selected_gaps.contains(&i);
            if look::tick(ui, p, on, gap) {
                changed = true;
                if on {
                    state.selected_gaps.remove(&i);
                } else {
                    state.selected_gaps.insert(i);
                }
            }
        }
    }
    let mut drop = None;
    if !state.custom_annotations.is_empty() {
        look::part(ui, p, "Your notes");
    }
    for (i, note) in state.custom_annotations.iter().enumerate() {
        let words = |ui: &mut Ui| {
            ui.add_space(8.0);
            ui.add(egui::Label::new(RichText::new(note).size(15.0).color(p.fg)).wrap());
        };
        look::beside(ui, look::SYMBOL, 100.0, words, |ui| {
            if look::symbol(ui, p, Icon::Close, &format!("Remove note {}", i + 1), None, true).clicked() {
                drop = Some(i);
            }
        });
    }
    if let Some(i) = drop {
        state.custom_annotations.remove(i);
        state.expanded_annotations.clear();
        changed = true;
    }

    ui.add_space(12.0);
    let id = Id::new(LAB_ANNOTATION_DRAFT_ID);
    let key = ui.memory(|m| m.has_focus(id)) && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter) || i.consume_key(Modifiers::CTRL, Key::Enter));
    let room = ui.available_width() - look::row_width(ui, &["Add note"]) - GAP - 1.0;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        ui.allocate_ui_with_layout(vec2(room, 0.0), Layout::top_down(Align::Min), |ui| {
            look::lines(ui, p, id, &mut state.annotation_draft, "Your own note", "Add your own note, like: keep it short", 1);
        });
        let note = state.annotation_draft.trim().to_owned();
        let ready = !note.is_empty() && !busy;
        if (look::button(ui, p, "Add note", Kind::Plain, ready, "Improve uses your notes too (Ctrl+Enter)").clicked() || key) && ready {
            state.custom_annotations.push(note);
            state.annotation_draft.clear();
            changed = true;
        }
    });
    if changed {
        actions.push(UiAction::LabPreviewInputsChanged);
    }
}

/// What just happened and the buttons for what's next. Returns where Improve ends.
fn main_buttons(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut LabUiState, all: bool, actions: &mut Vec<UiAction>) -> f32 {
    let busy = !state.busy_label.is_empty();
    if busy {
        let mut says = state.busy_label.trim_end_matches('…').to_owned();
        if state.stream_chars > 0 {
            says += &format!(" ({} letters so far)", state.stream_chars);
        }
        let top = ui.cursor().top();
        if look::working(ui, p, &says) {
            actions.push(UiAction::LabCancel);
        }
        let row = Rect::from_min_max(pos2(ui.min_rect().left(), top), pos2(ui.min_rect().right(), top + look::TALL));
        view.tour_registry.track_rect("lab.engineer", ui, row);
        return top + look::TALL;
    }
    messages(ui, p, view, state);
    let mut end = 0.0;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(GAP, GAP);
        let has_draft = !state.draft.trim().is_empty();
        let nothing_to_do = scored(state) && !has_actionable_refine_input(state);
        let next = paste_is_next(state);
        let label = if state.selected_gaps.is_empty() { "Improve" } else { "Improve with checked" };
        let tip = if !has_draft {
            "Write or say a prompt first"
        } else if nothing_to_do {
            "Tick something that would help, or add a note"
        } else {
            "Makes it clearer and keeps what you meant (Ctrl+Enter)"
        };
        let improve = look::button(ui, p, label, if next { Kind::Plain } else { Kind::Main }, has_draft && !nothing_to_do, tip);
        view.tour_registry.track("lab.engineer", &improve);
        end = improve.rect.bottom();
        if improve.clicked() {
            actions.push(collect_lab_engineer_action(state));
        }
        if look::button(ui, p, "Check score", Kind::Plain, has_draft, "Scores it out of 10 and says what would help").clicked() {
            actions.push(UiAction::LabScoreDraft);
        }
        if all {
            other_buttons(ui, p, state, busy, actions);
        }
    });
    end
}

fn scored(state: &LabUiState) -> bool {
    state.assessment.as_ref().and_then(|a| a.score).is_some() && !state.assessment_stale
}

/// Pasting is the next thing to do once there is nothing left to improve.
fn paste_is_next(state: &LabUiState) -> bool {
    scored(state) && (is_paste_ready_assessment(state.assessment.as_ref()) || !has_actionable_refine_input(state))
}

fn other_buttons(ui: &mut Ui, p: &Palette, state: &LabUiState, busy: bool, actions: &mut Vec<UiAction>) {
    let can = !busy && !state.draft.trim().is_empty();
    let kind = if paste_is_next(state) { Kind::Main } else { Kind::Plain };
    if look::button(ui, p, "Paste into last app", kind, can, "").clicked() {
        actions.push(UiAction::LabPasteDraft);
    }
    if look::button(ui, p, "Rewrite from scratch", Kind::Plain, can, "Writes a new prompt for the same goal").clicked() {
        actions.push(UiAction::LabRewriteScratch);
    }
}

/// Trouble, what the last change did, and words that were kept back.
fn messages(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut LabUiState) {
    let kept = !view.retained.is_empty();
    let status = state.status_note.trim().to_owned();
    if let Some(err) = state.error.as_deref().filter(|e| !e.trim().is_empty()) {
        render_inline_error(ui, p, err);
        ui.add_space(8.0);
    } else if !status.is_empty() {
        let see = kept && (state.status_retained || state.status_kind != "applied");
        let keys = if see { look::row_width(ui, &["See what was kept"]) } else { 0.0 };
        let words = |ui: &mut Ui| {
            ui.add_space(if see { 9.0 } else { 0.0 });
            look::note(ui, p, &status);
        };
        if see {
            look::beside(ui, keys, 200.0, words, |ui| {
                if look::button(ui, p, "See what was kept", Kind::Plain, true, "").clicked() {
                    state.show_recovery = true;
                }
            });
        } else {
            words(ui);
        }
        ui.add_space(8.0);
    }
    if kept && state.unsaved_recovery {
        look::note(ui, p, UNSAVED);
        ui.add_space(8.0);
    }
}

const UNSAVED: &str = "Some recovered words could not be saved to disk. Copy before closing Draftr: Library, then Recovered.";

/// Which project and which AI it works with.
fn around_it(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut LabUiState, busy: bool, actions: &mut Vec<UiAction>) {
    let (local, _, _) = resolved_local_stage_summary(view, &view.settings.engine_local_model);
    let writing = provider_model_summary(view.settings.prompt_engine, &local, view.settings);
    let place = if view.settings.prompt_engine == PromptProvider::Local { "on this PC" } else { "cloud" };
    let label = format!("Models: {writing}, {place}");
    let mut opened = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(GAP, 6.0);
        let count = state.project_preview.as_ref().map_or(String::new(), |pr| format!(", {} files", pr.files_count));
        let name = state.project_folder.as_deref().map_or("Add project folder".to_owned(), |f| format!("Project: {}{count}", folder_display_name(f)));
        let folder = look::button(ui, p, &name, Kind::Plain, true, "Lets the prompt mention your real files. You see what is shared first.");
        view.tour_registry.track("lab.project", &folder);
        if folder.clicked() {
            (state.show_project_popover, state.show_models_popover) = (true, false);
            ui.memory_mut(|m| m.request_focus(Id::new(LAB_PROJECT_PATH_ID)));
            actions.push(UiAction::LabPreviewInputsChanged);
        }
        let models = look::button(ui, p, &label, Kind::Plain, true, "Pick which AI writes and which one checks");
        view.tour_registry.track("lab.models", &models);
        if models.clicked() {
            state.show_models_popover = !state.show_models_popover;
            opened = state.show_models_popover;
        }
        render_lab_toolbox_badges(ui, p, state, actions);
    });
    if state.project_scanning {
        ui.add_space(8.0);
        reading_folder(ui, p);
    } else if let Some(err) = &state.project_error {
        ui.add_space(8.0);
        render_inline_error(ui, p, err);
    }
    if state.show_models_popover {
        ui.add_space(8.0);
        let card = ui.scope(|ui| render_models_popover(ui, p, view, state, busy, actions)).response;
        if opened {
            card.scroll_to_me(Some(Align::Max));
        }
    }
    let mut quiet = state.saved_note.trim().to_owned();
    match view.retained.len() {
        0 => {}
        1 => quiet += ". 1 recovered rewrite is in your library.",
        n => quiet += &format!(". {n} recovered rewrites are in your library."),
    }
    let quiet = quiet.trim_start_matches(". ");
    if !quiet.is_empty() {
        ui.add_space(10.0);
        look::note(ui, p, quiet);
    }
}

fn reading_folder(ui: &mut Ui, p: &Palette) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        ui.add(egui::Spinner::new().size(18.0).color(p.accent));
        look::note(ui, p, "Reading the folder");
    });
}

fn undo(ui: &mut Ui, p: &Palette, state: &LabUiState, actions: &mut Vec<UiAction>) {
    if let Some(record) = &state.last_undo {
        match look::undo_bar(ui, p, &lab_undo_message(record)) {
            Some(true) => actions.push(UiAction::LabUndo),
            Some(false) => actions.push(UiAction::LabDismissUndo),
            None => {}
        }
    }
}

/// The title of a panel that covers the page. True when it was closed.
fn panel_title(ui: &mut Ui, p: &Palette, view: &UiView<'_>, title: &str) -> bool {
    let head = look::head(ui, p, title, PLAIN, &[("Back to your prompt", "Back to your prompt", Kind::Plain, true)]);
    // The guided tour still finds its stops while a panel is open.
    for stop in ["writing.tabs", "lab.engineer", "lab.more", "lab.models", "lab.project", "lab.draft", "lab.editor"] {
        view.tour_registry.track(stop, &head[0]);
    }
    head[0].clicked()
}

/// The rest of words that an item only shows the start of.
fn read_all(ui: &mut Ui, p: &Palette, name: &str, text: &str, shown: usize) {
    if text.split_whitespace().map(|w| w.chars().count() + 1).sum::<usize>() <= shown + 1 {
        return;
    }
    let id = Id::new(("look-lab-read-all", name));
    let mut open = ui.data(|d| d.get_temp(id)).unwrap_or(false);
    let label = if open { "Show less" } else { "Read all" };
    if look::named_button(ui, p, label, &format!("{label} of {name}"), Kind::Plain, true, "").clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    if open {
        ui.add_space(GAP);
        look::reading(ui, p, name, text, 15.0, 260.0);
    }
    ui.add_space(11.0);
}

fn library(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut LabUiState, actions: &mut Vec<UiAction>) {
    let busy = !state.busy_label.is_empty();
    undo(ui, p, state, actions);
    if let Some((_, gone)) = &state.last_removed_favorite {
        match look::undo_bar(ui, p, &format!("Deleted {}", clip_text(&gone.name, 48))) {
            Some(true) => actions.push(UiAction::LabUndoDeleteFavorite),
            Some(false) => state.last_removed_favorite = None,
            None => {}
        }
    }
    let mut close = panel_title(ui, p, view, "Prompt library");
    if let Some(err) = state.error.as_deref().filter(|e| !e.trim().is_empty()) {
        ui.add_space(10.0);
        render_inline_error(ui, p, err);
    }
    // Words that were just kept back come first.
    let urgent = state.show_recovery || state.unsaved_recovery;
    if urgent {
        recovered(ui, p, view, state, &mut close, actions);
    }
    let keys = look::row_width(ui, &["Restore"]) + (look::SYMBOL + GAP) * 2.0;

    look::part(ui, p, "Saved");
    if view.favorites.is_empty() {
        look::note(ui, p, "Nothing saved yet. Press the star under a prompt to keep it here.");
    }
    for (i, saved) in view.favorites.iter().enumerate() {
        let mut small = clip_text(&saved.text, 140);
        match saved.uses {
            0 => {}
            1 => small += " Used once.",
            n => small += &format!(" Used {n} times."),
        }
        look::item(ui, p, i == 0, &saved.name, &small, keys, |ui| {
            if look::named_button(ui, p, "Open", &format!("Open {}", saved.name), Kind::Plain, true, "").clicked() {
                close = true;
                actions.push(UiAction::LabLoadFavorite(i));
            }
            if look::symbol(ui, p, Icon::Copy, &format!("Copy {}", saved.name), None, true).clicked() {
                actions.push(UiAction::CopyText(saved.text.clone(), "Copied favorite"));
            }
            if look::symbol(ui, p, Icon::Close, &format!("Delete {}", saved.name), None, true).clicked() {
                actions.push(UiAction::LabDeleteFavorite(i));
            }
        });
        read_all(ui, p, &saved.name, &saved.text, 140);
    }

    look::part(ui, p, "Older drafts");
    if state.archived.is_empty() {
        look::note(ui, p, "Your last prompts wait here when you start a new one.");
    }
    for (i, old) in state.archived.iter().enumerate() {
        look::item(ui, p, i == 0, &old.label, &clip_text(&old.text, 140), keys, |ui| {
            if look::named_button(ui, p, "Restore", &format!("Restore {}", old.label), Kind::Plain, !busy, "").clicked() {
                close = true;
                actions.push(UiAction::LabRestoreArchived(old.id.clone()));
            }
            if look::symbol(ui, p, Icon::Copy, &format!("Copy {}", old.label), None, true).clicked() {
                actions.push(UiAction::CopyText(old.text.clone(), "Copied archived draft"));
            }
            if look::symbol(ui, p, Icon::Close, &format!("Delete {}", old.label), None, !busy).clicked() {
                actions.push(UiAction::LabDeleteArchived(old.id.clone()));
            }
        });
        read_all(ui, p, &old.label, &old.text, 140);
    }
    if !urgent {
        recovered(ui, p, view, state, &mut close, actions);
    }
    if close {
        (state.show_library, state.show_archived, state.show_recovery) = (false, false, false);
    }
}

fn recovered(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &LabUiState, close: &mut bool, actions: &mut Vec<UiAction>) {
    look::part(ui, p, "Recovered");
    look::note(ui, p, "AI rewrites you cancelled or Draftr rejected, so no words are lost.");
    if state.unsaved_recovery {
        ui.add_space(4.0);
        look::note(ui, p, "Some of these could not be saved to disk. Copy before closing Draftr.");
    }
    let keys = look::row_width(ui, &["Open"]) + (look::SYMBOL + GAP) * 2.0;
    for (i, (text, reason)) in view.retained.iter().enumerate() {
        let reason = if reason.trim().is_empty() { "Recovered words" } else { reason.trim() };
        let n = i + 1;
        look::item(ui, p, i == 0, reason, &clip_text(text, 400), keys, |ui| {
            if look::named_button(ui, p, "Open", &format!("Open recovered rewrite {n}"), Kind::Plain, true, "").clicked() {
                *close = true;
                actions.push(UiAction::LabLoadRetained(i));
            }
            if look::symbol(ui, p, Icon::Copy, &format!("Copy recovered rewrite {n}"), None, true).clicked() {
                actions.push(UiAction::CopyText(text.clone(), "Copied recovery draft"));
            }
            if look::symbol(ui, p, Icon::Close, &format!("Remove recovered rewrite {n}"), None, true).clicked() {
                actions.push(UiAction::DismissRetained(i));
            }
        });
        read_all(ui, p, &format!("recovered rewrite {n}"), text, 400);
    }
}

fn project(ui: &mut Ui, p: &Palette, view: &UiView<'_>, state: &mut LabUiState, actions: &mut Vec<UiAction>) {
    let busy = !state.busy_label.is_empty();
    if panel_title(ui, p, view, "Project folder") {
        state.show_project_popover = false;
    }
    ui.add_space(8.0);
    look::note(ui, p, "Pick a folder so the prompt can mention your real project. You see what would be shared before anything is sent.");

    if let Some(folder) = state.project_folder.clone() {
        ui.add_space(8.0);
        let count = state.project_preview.as_ref().map_or(String::new(), |pr| format!(" · {} files", pr.files_count));
        let keys = look::row_width(ui, &["Refresh", "Stop using it"]);
        look::item(ui, p, true, folder_display_name(&folder), &format!("{folder}{count}"), keys, |ui| {
            if look::button(ui, p, "Refresh", Kind::Plain, !busy && !state.project_scanning, "Read the folder again").clicked() {
                actions.push(UiAction::LabRefreshProjectFolder);
            }
            if look::button(ui, p, "Stop using it", Kind::Plain, !busy, "").clicked() {
                actions.push(UiAction::LabSetProjectFolder(None));
            }
        });
        if state.project_scanning {
            reading_folder(ui, p);
        } else if let Some(preview) = &state.project_preview {
            shared(ui, p, preview, state.show_project_context_preview, actions);
        }
    }

    ui.add_space(14.0);
    let pick = if state.project_folder.is_some() { "Choose another folder" } else { "Choose a folder" };
    if look::button(ui, p, pick, Kind::Main, !busy, "You can also drop a folder onto this page").clicked() {
        actions.push(UiAction::LabBrowseProjectFolder);
    }
    ui.add_space(10.0);
    let room = ui.available_width() - look::row_width(ui, &["Use this path"]) - GAP - 1.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        let typed = look::field(ui, p, Id::new(LAB_PROJECT_PATH_ID), &mut state.project_path_input, "Folder path", "Or paste a folder path", room);
        let enter = typed.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let ready = !busy && !state.project_path_input.trim().is_empty();
        if (look::button(ui, p, "Use this path", Kind::Plain, ready, "").clicked() || enter) && ready {
            actions.push(UiAction::LabSetProjectFolder(Some(state.project_path_input.clone())));
        }
    });
    if let Some(err) = &state.project_error {
        ui.add_space(8.0);
        render_inline_error(ui, p, err);
    }

    let attached = state.project_folder.as_deref();
    let recent = other_folders(&view.settings.lab_recent_folders, attached, &[]);
    let known = other_folders(&view.settings.vibe_coding_roots, attached, &view.settings.lab_recent_folders);
    let keys = look::row_width(ui, &["Use"]);
    for (title, folders) in [("Recent folders", &recent), ("Folders from Settings", &known)] {
        if folders.is_empty() {
            continue;
        }
        look::part(ui, p, title);
        for (i, path) in folders.iter().enumerate() {
            let name = folder_display_name(path);
            look::item(ui, p, i == 0, name, path, keys, |ui| {
                if look::named_button(ui, p, "Use", &format!("Use {name}"), Kind::Plain, !busy, "").clicked() {
                    actions.push(UiAction::LabSetProjectFolder(Some(path.clone())));
                }
            });
        }
    }
    if !view.settings.lab_recent_folders.is_empty() {
        ui.add_space(14.0);
        if look::button(ui, p, "Clear recent folders", Kind::Plain, !busy, "Folders from Settings stay").clicked() {
            actions.push(UiAction::LabClearRecentFolders);
        }
    }
    ui.add_space(14.0);
    look::note(ui, p, "Files stay on this PC until you press Improve or Check score.");
}

/// Exactly what goes along with your prompt, and to whom.
fn shared(ui: &mut Ui, p: &Palette, preview: &crate::project_context::ProjectContextPreview, open: bool, actions: &mut Vec<UiAction>) {
    ui.spacing_mut().item_spacing.y = 4.0;
    look::note(ui, p, &format!("Sent to {} · .env/key files skipped; common secret patterns redacted (best effort)", preview.budget_label));
    if !preview.stack_tags.is_empty() {
        look::note(ui, p, &format!("Made with: {}", preview.stack_tags.join(", ")));
    }
    if !preview.commands.is_empty() {
        look::note(ui, p, &format!("Commands: {}", preview.commands.join(" | ")));
    }
    look::note(ui, p, &project_match_line(preview));
    ui.spacing_mut().item_spacing.y = 0.0;
    if preview.preview_body.trim().is_empty() {
        return;
    }
    ui.add_space(8.0);
    if look::button(ui, p, if open { "Hide what is shared" } else { "Show what is shared" }, Kind::Plain, true, "").clicked() {
        actions.push(UiAction::LabToggleProjectContextPreview);
    }
    if open {
        ui.add_space(8.0);
        look::reading(ui, p, "look-lab-shared", &preview.preview_body, 13.0, 260.0);
    }
}
