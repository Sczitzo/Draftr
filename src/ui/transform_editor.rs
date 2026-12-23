//! One-block Transforms editor. A rewrite can only replace the draft range it was started for.

use std::ops::Range;
use std::time::Duration;

use eframe::egui::{
    self, pos2, text::CCursor, text::CCursorRange, vec2, FontId, Id, Key, Margin, Modifiers, Pos2,
    Rect, RichText, Stroke, TextEdit, Ui, ViewportCommand,
};

mod page;
pub(crate) use page::render_page;

use super::look_pages::BoxStyle;
use crate::engine::TransformRunState;
use crate::theme::{blend, Palette};
use crate::transforms::{TransformRecipe, TransformTier};
use crate::ui::{
    personalize::diff_highlight_fills, widgets, widgets::Icon, TransformsUiState, UiAction, UiView,
    TRANSFORMS_INPUT_ID as EDITOR,
};

pub(crate) const INSTRUCTION: &str = "draftr-transform-instruction";
pub(crate) const RECIPE_PROMPT: &str = "draftr-transform-recipe-prompt";
pub(crate) const SAMPLE: &str = include_str!("transform-sample.txt");
const FADE: f64 = 0.55;
const TOOLTIP_DELAY: f64 = 0.10;

#[derive(Clone, Debug)]
pub(crate) enum Rewrite {
    Recipe(String),
    Instruction(String),
}

#[derive(Clone, Debug)]
struct Pending {
    target: EditTarget,
    completion: u64,
}

#[derive(Clone, Debug)]
struct Applied {
    target: EditTarget,
    after: String,
    output: String,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct TransformEditor {
    toolbar_menu: Option<SelectionToolbar>,
    instruction: Option<EditTarget>,
    pub instruction_text: String,
    instruction_version: u64,
    draft_version: u64,
    pending: Option<Pending>,
    applied: Option<Applied>,
    highlight: Option<(Range<usize>, f64)>,
    status: String,
    pub manage_recipes: bool,
    sample_loaded: bool,
    /// The redesigns keep the instruction box on the page, for the whole draft or the highlighted words.
    always_ask: bool,
    /// The instruction being carried out, so its box empties once it worked.
    asked: Option<String>,
}


#[derive(Clone, Debug)]
pub(crate) struct EditTarget {
    pub draft: String,
    pub range: Range<usize>,
}

impl EditTarget {
    fn matches(&self, ctx: &egui::Context, draft: &str) -> bool {
        self.draft == draft && selection(ctx, draft) == Some(self.range.clone())
    }
}

#[derive(Clone, Debug)]
struct SelectionToolbar {
    anchor: Pos2,
    target: EditTarget,
    recipes: bool,
    focus_first: bool,
    recipe_focus: usize,
    hover_started: Option<(Id, f64)>,
}

impl SelectionToolbar {
    fn new(anchor: Pos2, target: EditTarget, recipes: bool) -> Self {
        Self {
            anchor,
            target,
            recipes,
            focus_first: true,
            recipe_focus: 0,
            hover_started: None,
        }
    }

    fn tooltip(&mut self, ctx: &egui::Context, hovered: Option<(egui::Response, String)>) {
        let Some((response, text)) = hovered else {
            self.hover_started = None;
            return;
        };
        let now = ctx.input(|input| input.time);
        let start = self
            .hover_started
            .filter(|(id, _)| *id == response.id)
            .map_or(now, |(_, time)| time);
        self.hover_started = Some((response.id, start));
        let remaining = TOOLTIP_DELAY - (now - start);
        if remaining > 0.0 {
            ctx.request_repaint_after_secs(remaining as f32);
            return;
        }
        egui::show_tooltip_for(ctx, response.layer_id, response.id, &response.rect, |ui| {
            ui.set_max_width(ui.spacing().tooltip_width);
            ui.label(text);
        });
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Edit {
    Recipe(usize),
    Voice,
    SelectAll,
    Copy,
    Cut,
    Paste,
    Recipes,
    Back,
}

const TOOLBAR_ITEMS: [(&str, Edit, Icon, f32, bool); 5] = [
    ("Edit…", Edit::Recipes, Icon::Edit, 70.0, true),
    ("Dictate edit", Edit::Voice, Icon::Mic, 103.0, true),
    ("Copy", Edit::Copy, Icon::Copy, 32.0, false),
    ("Paste", Edit::Paste, Icon::Paste, 32.0, false),
    ("Cut", Edit::Cut, Icon::Cut, 32.0, false),
];

fn toolbar_bounds(anchor: Pos2, available: Rect) -> Rect {
    let size = vec2(
        304.0_f32.min(available.width()),
        46.0_f32.min(available.height()),
    );
    let below = anchor.y + 8.0;
    let y = if below + size.y <= available.bottom() {
        below
    } else {
        anchor.y - size.y - 8.0
    };
    Rect::from_min_size(
        pos2(anchor.x + 8.0, y).clamp(available.min, available.max - size),
        size,
    )
}

fn recipe_bounds(anchor: Pos2, available: Rect, selection: Option<Rect>, height: f32) -> Rect {
    let width = 236.0_f32.min(available.width());
    let x = (anchor.x + 8.0).clamp(available.left(), available.right() - width);
    let height = height.min(available.height());
    let Some(selection) = selection
        .map(|rect| rect.intersect(available))
        .filter(Rect::is_positive)
    else {
        let y = (anchor.y + 8.0).clamp(available.top(), available.bottom() - height);
        return Rect::from_min_size(pos2(x, y), vec2(width, height));
    };
    let above = (selection.top() - available.top() - 8.0).max(0.0);
    let below = (available.bottom() - selection.bottom() - 8.0).max(0.0);
    if below.max(above) < height {
        for side in [selection.right() + 8.0, selection.left() - width - 8.0] {
            if side >= available.left() && side + width <= available.right() {
                let y = anchor.y.clamp(available.top(), available.bottom() - height);
                return Rect::from_min_size(pos2(side, y), vec2(width, height));
            }
        }
    }
    // A long selection can fill the viewport. Keep a scrollable menu at one edge and leave the other edge visible.
    let min_height = (available.height() * 0.5).min(126.0);
    let height = height.min(below.max(above).max(min_height));
    let y = if below >= above {
        (selection.bottom() + 8.0).min(available.bottom() - height)
    } else {
        (selection.top() - 8.0 - height).max(available.top())
    };
    Rect::from_min_size(pos2(x, y), vec2(width, height))
}

fn recipe_order(recipes: &[TransformRecipe]) -> (Vec<usize>, Option<usize>, Vec<usize>) {
    let mut ordered: Vec<_> = (0..recipes.len()).collect();
    ordered.sort_by_cached_key(|&i| (recipes[i].name.to_lowercase(), &recipes[i].id));
    let pinned: Vec<_> = ordered
        .iter()
        .copied()
        .filter(|&i| recipes[i].favorite)
        .collect();
    let most_used = ordered
        .iter()
        .copied()
        .filter(|&i| recipes[i].use_count > 0)
        .reduce(|best, next| {
            if recipes[next].use_count > recipes[best].use_count {
                next
            } else {
                best
            }
        });
    (pinned, most_used, ordered)
}

fn compact_use_count(count: u32) -> String {
    for (unit, suffix) in [(1_000_000_000, "B"), (1_000_000, "M"), (1_000, "K")] {
        if count >= unit {
            let whole = count / unit;
            let decimal = (count % unit) / (unit / 10);
            return if whole < 100 && decimal > 0 {
                format!("{whole}.{decimal}{suffix}")
            } else {
                format!("{whole}{suffix}")
            };
        }
    }
    count.to_string()
}

fn recipe_heading(ui: &mut Ui, p: &Palette, title: &str) {
    let width = ui.available_width();
    let heading = ui.allocate_ui_with_layout(
        vec2(width, 19.0),
        egui::Layout::top_down(egui::Align::Center),
        |ui| {
            ui.add_space(3.0);
            ui.label(RichText::new(title).size(11.0).strong().color(p.muted))
        },
    );
    let label = heading.inner.rect;
    let outer = heading.response.rect;
    let y = egui::emath::GuiRounding::round_to_pixel_center(
        label.center().y,
        ui.ctx().pixels_per_point(),
    );
    let stroke = Stroke::new(1.0_f32, p.line_soft());
    if outer.left() + 5.0 < label.left() - 8.0 {
        ui.painter()
            .hline((outer.left() + 5.0)..=(label.left() - 8.0), y, stroke);
    }
    if label.right() + 8.0 < outer.right() - 5.0 {
        ui.painter()
            .hline((label.right() + 8.0)..=(outer.right() - 5.0), y, stroke);
    }
}

fn recipe_row(
    ui: &mut Ui,
    p: &Palette,
    recipe: &TransformRecipe,
    show_count: bool,
) -> egui::Response {
    let mut text = egui::text::LayoutJob::default();
    text.append(
        &recipe.name,
        0.0,
        egui::TextFormat::simple(FontId::proportional(13.0), p.fg),
    );
    if show_count {
        text.append(
            &compact_use_count(recipe.use_count),
            4.0,
            egui::TextFormat {
                valign: egui::Align::TOP,
                ..egui::TextFormat::simple(FontId::proportional(10.0), p.muted)
            },
        );
    }
    let width = ui.available_width();
    ui.add(
        egui::Button::new(text)
            .min_size(vec2(width, 27.0))
            .wrap_mode(egui::TextWrapMode::Truncate),
    )
}

fn toolbar_button(
    ui: &mut Ui,
    p: &Palette,
    rect: Rect,
    label: &str,
    command: Edit,
    icon: Icon,
    show_label: bool,
) -> egui::Response {
    let response = ui
        .interact(rect, ui.id().with(label), egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let primary = command == Edit::Recipes;
    let background = if primary {
        p.accent
    } else if response.hovered() || response.has_focus() {
        p.surface2
    } else {
        p.surface
    };
    let foreground = if primary { p.accent_fg } else { p.fg };
    let outline = if response.has_focus() {
        Stroke::new(2.0_f32, p.accent)
    } else {
        Stroke::NONE
    };
    let painter = ui.painter();
    painter.rect(rect, 6.0, background, outline, egui::StrokeKind::Outside);
    let icon_center = if show_label {
        pos2(rect.left() + 16.0, rect.center().y)
    } else {
        rect.center()
    };
    widgets::draw_icon(
        painter,
        Rect::from_center_size(icon_center, vec2(18.0, 18.0)),
        icon,
        foreground,
    );
    if show_label {
        painter.text(
            pos2(rect.left() + 29.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.0),
            foreground,
        );
    }
    response
}

fn draw_selection_toolbar(
    ctx: &egui::Context,
    p: &Palette,
    available: Rect,
    selection_rect: Option<Rect>,
    menu: &mut SelectionToolbar,
    recipes: &[TransformRecipe],
) -> (Option<Edit>, bool) {
    let (pinned, most_used, ordered) = if menu.recipes {
        recipe_order(recipes)
    } else {
        (Vec::new(), None, Vec::new())
    };
    let total_rows = pinned.len() + usize::from(most_used.is_some()) + ordered.len();
    let bounds = if menu.recipes {
        recipe_bounds(
            menu.anchor,
            available,
            selection_rect,
            126.0 + 30.0 * total_rows.min(9) as f32,
        )
    } else {
        toolbar_bounds(menu.anchor, available)
    };
    let mut requested = None;
    let mut hovered = None;
    let response = egui::Area::new(Id::new("transforms-selection-toolbar"))
        .order(egui::Order::Foreground)
        .constrain(false)
        .fixed_pos(bounds.min)
        .movable(false)
        .show(ctx, |ui| {
            let (_, rect) = ui.allocate_space(bounds.size());
            ui.painter().rect(
                rect.shrink(1.0),
                8.0,
                p.surface,
                Stroke::new(1.0_f32, p.line),
                egui::StrokeKind::Inside,
            );
            if menu.recipes {
                let rows = total_rows;
                let movement = ctx.input_mut(|input| {
                    if input.consume_key(Modifiers::NONE, Key::ArrowDown)
                        || input.consume_key(Modifiers::NONE, Key::Tab)
                    {
                        1
                    } else if input.consume_key(Modifiers::NONE, Key::ArrowUp)
                        || input.consume_key(Modifiers::SHIFT, Key::Tab)
                    {
                        -1
                    } else {
                        0
                    }
                });
                if movement != 0 {
                    menu.recipe_focus = (menu.recipe_focus as isize + movement)
                        .rem_euclid((rows + 1) as isize)
                        as usize;
                }
                let focus = menu.focus_first || movement != 0;
                let set_focus = |item: &egui::Response, row: usize, clip: Rect| {
                    if focus && menu.recipe_focus == row && item.enabled() {
                        item.request_focus();
                        if !clip.contains_rect(item.rect) {
                            item.scroll_to_me(None);
                        }
                        ctx.memory_mut(|memory| {
                            memory.set_focus_lock_filter(
                                item.id,
                                egui::EventFilter {
                                    tab: true,
                                    vertical_arrows: true,
                                    ..Default::default()
                                },
                            )
                        });
                    }
                };
                let body =
                    Rect::from_min_max(rect.min + vec2(6.0, 6.0), rect.max - vec2(6.0, 35.0));
                if body.is_positive() {
                    ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
                        ui.set_clip_rect(body);
                        ui.set_max_width(body.width());
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.spacing_mut().scroll = egui::style::ScrollStyle {
                            bar_width: 8.0,
                            floating_width: 3.0,
                            floating_allocated_width: 8.0,
                            bar_inner_margin: 2.0,
                            dormant_handle_opacity: 0.66,
                            active_handle_opacity: 0.78,
                            interact_handle_opacity: 1.0,
                            active_background_opacity: 0.0,
                            interact_background_opacity: 0.0,
                            ..egui::style::ScrollStyle::floating()
                        };
                        ui.visuals_mut().widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
                        ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::NONE;
                        ui.visuals_mut().widgets.hovered.weak_bg_fill = p.surface2;
                        ui.visuals_mut().widgets.hovered.bg_stroke = Stroke::NONE;
                        egui::ScrollArea::vertical()
                            .id_salt("selection-recipes")
                            .max_height(body.height())
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let mut row =
                                    |ui: &mut Ui,
                                     group_tag: &str,
                                     index: usize,
                                     position: usize,
                                     show_count: bool| {
                                        let recipe = &recipes[index];
                                        let button = ui
                                            .push_id((group_tag, position), |ui| {
                                                recipe_row(ui, p, recipe, show_count)
                                            })
                                            .inner;
                                        if button.hovered() {
                                            let usage = if show_count {
                                                format!("\nUsed {} times", recipe.use_count)
                                            } else {
                                                String::new()
                                            };
                                            hovered = Some((
                                                button.clone(),
                                                format!(
                                                    "{}\n{}{usage}",
                                                    recipe.name, recipe.description
                                                ),
                                            ));
                                        }
                                        set_focus(&button, position, ui.clip_rect());
                                        if button.clicked() {
                                            requested = Some(Edit::Recipe(index));
                                        }
                                    };
                                let mut pos = 0usize;
                                if !pinned.is_empty() {
                                    recipe_heading(ui, p, "Pinned");
                                    for index in pinned.iter().copied() {
                                        row(ui, "pinned", index, pos, false);
                                        pos += 1;
                                    }
                                }
                                if let Some(index) = most_used {
                                    recipe_heading(ui, p, "Most used");
                                    row(ui, "most-used", index, pos, true);
                                    pos += 1;
                                }
                                recipe_heading(ui, p, "All recipes");
                                for index in ordered.iter().copied() {
                                    row(ui, "all", index, pos, false);
                                    pos += 1;
                                }
                            });
                    });
                }
                ui.painter().hline(
                    (rect.left() + 6.0)..=(rect.right() - 6.0),
                    rect.bottom() - 34.0,
                    Stroke::new(1.0_f32, p.line_soft()),
                );
                let back = Rect::from_min_size(
                    pos2(rect.left() + 6.0, rect.bottom() - 32.0),
                    vec2(68.0, 27.0),
                );
                let back = ui.put(back, egui::Button::new("Back").frame(false));
                set_focus(&back, rows, rect);
                if back.clicked() {
                    requested = Some(Edit::Back);
                }
            } else {
                let mut left = rect.left() + 6.0;
                for (index, (label, command, icon, width, show_label)) in
                    TOOLBAR_ITEMS.into_iter().enumerate()
                {
                    if index == 2 {
                        ui.painter().vline(
                            left + 1.0,
                            (rect.top() + 11.0)..=(rect.bottom() - 11.0),
                            Stroke::new(1.0_f32, p.line_soft()),
                        );
                        left += 6.0;
                    }
                    let chip = Rect::from_min_size(pos2(left, rect.top() + 6.0), vec2(width, 34.0));
                    let button = toolbar_button(ui, p, chip, label, command, icon, show_label);
                    if button.hovered() {
                        let tip = match command {
                            Edit::Copy => "Copy (Ctrl+C)",
                            Edit::Paste => "Paste (Ctrl+V)",
                            Edit::Cut => "Cut (Ctrl+X)",
                            Edit::Recipes => "Choose a recipe",
                            _ => label,
                        };
                        hovered = Some((button.clone(), tip.to_owned()));
                    }
                    if menu.focus_first && index == 0 && button.enabled() {
                        button.request_focus();
                    }
                    if button.clicked() {
                        requested = Some(command);
                    }
                    left += width + 4.0;
                }
            }
            if !ui.is_sizing_pass() {
                menu.focus_first = false;
            }
        })
        .response;
    menu.tooltip(ctx, hovered);
    let leave = ctx.input(|i| {
        i.pointer.primary_pressed()
            && i.pointer
                .interact_pos()
                .is_some_and(|pos| !response.rect.contains(pos))
    });
    (requested, leave)
}

fn selection(ctx: &egui::Context, text: &str) -> Option<Range<usize>> {
    let state = TextEdit::load_state(ctx, Id::new(EDITOR))?;
    let [start, end] = state.cursor.char_range()?.sorted();
    let range = start.index..end.index;
    if range.is_empty() {
        return None;
    }
    let byte_index = |index| {
        text.char_indices()
            .nth(index)
            .map_or(text.len(), |(at, _)| at)
    };
    let range = byte_index(range.start)..byte_index(range.end);
    (!text[range.clone()].trim().is_empty()).then_some(range)
}

fn select(ctx: &egui::Context, text: &str, range: Range<usize>) {
    set_cursor(ctx, text, range);
    ctx.memory_mut(|mem| mem.request_focus(Id::new(EDITOR)));
}

fn set_cursor(ctx: &egui::Context, text: &str, range: Range<usize>) {
    let id = Id::new(EDITOR);
    let mut state = TextEdit::load_state(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(CCursorRange::two(
        CCursor::new(text[..range.start].chars().count()),
        CCursor::new(text[..range.end].chars().count()),
    )));
    state.store(ctx, id);
}

fn empty_selection_menu(ui: &mut Ui, edit: &mut Option<Edit>) {
    ui.add_enabled(false, egui::Button::new("Cut"));
    ui.add_enabled(false, egui::Button::new("Copy"));
    if ui.button("Paste").clicked() {
        ui.ctx()
            .memory_mut(|mem| mem.request_focus(Id::new(EDITOR)));
        ui.ctx().send_viewport_cmd(ViewportCommand::RequestPaste);
        ui.close_menu();
    }
    if ui.button("Select all").clicked() {
        *edit = Some(Edit::SelectAll);
        ui.close_menu();
    }
}

impl TransformEditor {
    pub fn sample_loaded(&self) -> bool {
        self.sample_loaded
    }

    pub fn open_sample(&mut self, ctx: &egui::Context, draft: &str) {
        crate::ui::clear_transforms_text_edit_state(ctx);
        self.draft_version = self.draft_version.wrapping_add(1);
        self.sample_loaded = true;
        self.select_passage(ctx, draft);
    }

    pub fn replace_draft(&mut self) {
        *self = Self {
            draft_version: self.draft_version.wrapping_add(1),
            instruction_version: self.instruction_version,
            always_ask: self.always_ask,
            // It belongs to the page there, not to the draft that just left.
            instruction_text: if self.always_ask { std::mem::take(&mut self.instruction_text) } else { String::new() },
            ..Default::default()
        };
    }

    pub fn draft_id(&self) -> u64 {
        self.draft_version
    }

    /// Where words said into the instruction box go.
    pub fn instruction_id(&self) -> Option<u64> {
        (self.always_ask || self.instruction.is_some()).then_some(self.instruction_version)
    }

    /// An instruction is waiting for the passage it was opened on.
    pub fn instruction_open(&self) -> bool {
        self.instruction.is_some()
    }

    pub fn start(&mut self, target: EditTarget, completion: u64, label: impl Into<String>) {
        let label = label.into();
        self.status = if label.trim().is_empty() {
            "Editing selection…".into()
        } else {
            format!("Running {label}…")
        };
        self.pending = Some(Pending { target, completion });
    }

    pub fn cancel_pending(&mut self) {
        self.pending = None;
        self.asked = None;
        self.status = "Edit canceled.".into();
    }

    pub fn reject(&mut self, message: &str) {
        self.asked = None;
        self.status = message.into();
    }

    pub fn complete(
        &mut self,
        ctx: &egui::Context,
        draft: &mut String,
        run: &TransformRunState,
        focus: bool,
    ) {
        let Some(pending) = &self.pending else { return };
        if run.running {
            return;
        }
        let matching = run.version == pending.completion;
        let asked = self.asked.take();
        let Pending { target, .. } = self.pending.take().unwrap();
        if !matching || *draft != target.draft {
            self.status = "Draft changed. Highlight the passage and edit again.".into();
            return;
        }
        let Some(input) = draft
            .get(target.range.clone())
            .filter(|text| *text == run.input && !text.trim().is_empty())
        else {
            self.status = "The original selection is no longer available.".into();
            return;
        };
        let result = match &run.result {
            Some(Ok(result)) => result,
            Some(Err(error)) => {
                self.status.clone_from(error);
                return;
            }
            None => {
                self.status = "The edit did not finish. Try again.".into();
                return;
            }
        };
        let text = result.output.trim();
        if text.is_empty() || text == input.trim() {
            self.status = result
                .note
                .clone()
                .unwrap_or_else(|| "No changes to the selected text.".into());
            return;
        }
        let prefix = &input[..input.len() - input.trim_start().len()];
        let suffix = &input[input.trim_end().len()..];
        let replacement = format!("{prefix}{text}{suffix}");
        let end = target.range.start + replacement.len();
        draft.replace_range(target.range.clone(), &replacement);
        if crate::lantern::animations_enabled() {
            self.highlight = Some((target.range.start..end, ctx.input(|i| i.time) + FADE));
        }
        self.applied = Some(Applied {
            target,
            after: draft.clone(),
            output: text.to_owned(),
        });
        if focus {
            select(ctx, draft, end..end);
        } else if self.always_ask {
            // The old highlight would now cover other words, and the next change would hit those.
            set_cursor(ctx, draft, end..end);
        }
        if self.always_ask && asked.is_some_and(|text| text == self.instruction_text.trim()) {
            self.instruction_text.clear();
        }
        self.status = result.note.clone().unwrap_or_else(|| match result.tier {
            TransformTier::Tier0Fallback => "Edit applied using basic formatting.".into(),
            TransformTier::Tier1Llm => "Edit applied.".into(),
        });
    }

    fn restore(&mut self, ctx: &egui::Context, draft: &mut String) {
        if self
            .applied
            .as_ref()
            .is_some_and(|edit| edit.after == *draft)
        {
            let edit = self.applied.take().unwrap();
            *draft = edit.target.draft;
            self.highlight = None;
            let whole = edit.target.range == (0..draft.len());
            let range = if self.always_ask && whole { draft.len()..draft.len() } else { edit.target.range };
            select(ctx, draft, range);
            self.status = if self.always_ask { "Your words are back." } else { "Original passage restored." }.into();
        }
    }

    pub fn select_passage(&mut self, ctx: &egui::Context, draft: &str) {
        if draft.trim().is_empty() {
            ctx.memory_mut(|m| m.request_focus(Id::new(EDITOR)));
            return;
        }
        let caret_char = TextEdit::load_state(ctx, Id::new(EDITOR))
            .and_then(|s| s.cursor.char_range())
            .map_or(0, |cr| cr.primary.index);
        let caret_byte = draft
            .char_indices()
            .nth(caret_char)
            .map_or(draft.len(), |(at, _)| at);
        let mut selected_range = None;
        let mut first_non_empty = None;
        let mut offset = 0usize;
        for seg in draft.split("\n\n") {
            let seg_end = offset + seg.len();
            if !seg.trim().is_empty() {
                if first_non_empty.is_none() {
                    first_non_empty = Some(offset..seg_end);
                }
                if caret_byte >= offset && caret_byte <= seg_end {
                    selected_range = Some(offset..seg_end);
                    break;
                }
            }
            offset = seg_end + 2;
        }
        let range = selected_range.or(first_non_empty).unwrap_or(0..draft.len());
        select(ctx, draft, range);
        self.status = "Right-click the highlight or press Shift+F10.".into();
    }

    fn command(
        &mut self,
        ctx: &egui::Context,
        draft: &str,
        command: Edit,
        target: Option<EditTarget>,
        recipes: &[TransformRecipe],
        actions: &mut Vec<UiAction>,
    ) {
        if matches!(command, Edit::Recipe(_) | Edit::Voice) && self.pending.is_some() {
            return;
        }
        if command == Edit::SelectAll {
            select(ctx, draft, 0..draft.len());
            return;
        }
        let Some(target) = target.filter(|target| target.matches(ctx, draft)) else {
            self.status = "The selection changed. Highlight the passage again.".into();
            return;
        };
        match command {
            Edit::Recipe(index) => {
                if let Some(recipe) = recipes.get(index) {
                    actions.push(UiAction::TransformRewrite {
                        target,
                        rewrite: Rewrite::Recipe(recipe.id.clone()),
                    });
                }
            }
            Edit::Voice => {
                if self.always_ask || self.instruction.is_some() {
                    ctx.memory_mut(|memory| memory.request_focus(Id::new(INSTRUCTION)));
                    return;
                }
                self.instruction_version = self.instruction_version.wrapping_add(1);
                self.instruction = Some(target);
                self.instruction_text.clear();
                ctx.memory_mut(|memory| memory.request_focus(Id::new(INSTRUCTION)));
            }
            Edit::Copy | Edit::Cut | Edit::Paste => {
                select(ctx, draft, target.range);
                ctx.send_viewport_cmd(match command {
                    Edit::Copy => ViewportCommand::RequestCopy,
                    Edit::Cut => ViewportCommand::RequestCut,
                    _ => ViewportCommand::RequestPaste,
                });
            }
            Edit::Recipes | Edit::Back | Edit::SelectAll => {}
        }
    }

    pub fn render_controls(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        view: &UiView<'_>,
        draft: &mut String,
        actions: &mut Vec<UiAction>,
    ) {
        let ctx = ui.ctx().clone();
        let current_selection = selection(&ctx, draft);
        let not_pending = self.pending.is_none();
        let has_draft = !draft.trim().is_empty();
        let disabled_tip = if !not_pending {
            "Wait for the current edit to finish or click Cancel."
        } else {
            "Highlight text first or click Select passage."
        };
        let controls = ui.horizontal_wrapped(|ui| {
            if has_draft && widgets::secondary_btn(ui, p, "Select passage", true).clicked() {
                self.toolbar_menu = None;
                self.select_passage(&ctx, draft);
            }
            let edit = widgets::primary_btn(
                ui,
                p,
                "Edit selection",
                current_selection.is_some() && not_pending,
            )
            .on_disabled_hover_text(disabled_tip);
            if let Some(range) = current_selection.clone().filter(|_| edit.clicked()) {
                let target = EditTarget {
                    draft: draft.clone(),
                    range,
                };
                self.toolbar_menu =
                    Some(SelectionToolbar::new(edit.rect.left_bottom(), target, true));
            }
            let dictate = widgets::secondary_btn(
                ui,
                p,
                "Dictate edit",
                current_selection.is_some() && not_pending,
            )
            .on_disabled_hover_text(disabled_tip);
            if let Some(range) = current_selection.filter(|_| dictate.clicked()) {
                self.toolbar_menu = None;
                let target = EditTarget {
                    draft: draft.clone(),
                    range,
                };
                self.command(
                    &ctx,
                    draft,
                    Edit::Voice,
                    Some(target),
                    &view.transforms.recipes,
                    actions,
                );
            }
            let label = if self.manage_recipes {
                "Done managing"
            } else {
                "Manage recipes"
            };
            if widgets::ghost_btn(ui, p, label, true).clicked() {
                self.manage_recipes = !self.manage_recipes;
                self.toolbar_menu = None;
            }
            if has_draft && not_pending {
                if widgets::ghost_btn(ui, p, "Copy full draft", true).clicked() {
                    actions.push(UiAction::CopyText(
                        draft.clone(),
                        "Copied full draft",
                    ));
                }
                if widgets::ghost_btn(ui, p, "Clear", true).clicked() {
                    crate::ui::clear_transforms_text_edit_state(&ctx);
                    draft.clear();
                    self.replace_draft();
                }
            }
        });
        view.tour_registry.track("transforms.grid", &controls.response);
    }

    pub fn render(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        view: &UiView<'_>,
        state: &mut TransformsUiState,
        actions: &mut Vec<UiAction>,
    ) {
        let ctx = ui.ctx().clone();
        self.always_ask = false;
        let has_undo = self.keys(&ctx, state, actions);
        let draft = &mut state.input_text;

        ui.label(
            RichText::new("Select a passage to polish it, shorten it, or dictate an edit.")
                .color(p.muted),
        );
        ui.add_space(8.0);
        if !self.status.is_empty() || has_undo || self.pending.is_some() {
            ui.horizontal_wrapped(|ui| {
                if self.pending.is_some() {
                    ui.spinner();
                }
                ui.label(RichText::new(&self.status).size(12.0).color(p.muted));
                if self.pending.is_some() && widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                    actions.push(UiAction::TransformCancel);
                }
                if has_undo && widgets::ghost_btn(ui, p, "Undo edit", true).clicked() {
                    self.restore(&ctx, draft);
                }
            });
        }
        if let Some(edit) = self
            .applied
            .as_ref()
            .filter(|edit| edit.after == *draft && self.pending.is_none())
        {
            ui.horizontal_wrapped(|ui| {
                if widgets::ghost_btn(ui, p, "Copy edit", true).clicked() {
                    actions.push(UiAction::CopyText(
                        edit.output.clone(),
                        "Copied transformed output",
                    ));
                }
                if widgets::ghost_btn(ui, p, "Paste into last app", true).clicked() {
                    actions.push(UiAction::TransformPasteOutput(edit.output.clone()));
                }
                if widgets::ghost_btn(ui, p, "Send to Prompt Lab", true).clicked() {
                    actions.push(UiAction::TransformSendToLab(edit.output.clone()));
                }
            });
        }
        if self.manage_recipes {
            super::personalize::render_recipe_management(ui, p, view, state, actions);
        }
        let draft = &mut state.input_text;
        if let Some(target) = self.instruction.clone() {
            ui.label(
                RichText::new(format!(
                    "Type an instruction or dictate it with {}.",
                    view.hotkey_display
                ))
                .color(p.muted),
            );
            let instr_resp = ui.add(
                TextEdit::singleline(&mut self.instruction_text)
                    .id(Id::new(INSTRUCTION))
                    .desired_width(f32::INFINITY)
                    .hint_text("e.g. Make this more concise"),
            );
            ui.horizontal_wrapped(|ui| {
                let valid = !self.instruction_text.trim().is_empty() && self.pending.is_none();
                let submitted_enter =
                    instr_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if (widgets::primary_btn(ui, p, "Apply instruction", valid).clicked()
                    || submitted_enter)
                    && valid
                {
                    if target.matches(&ctx, draft) {
                        actions.push(UiAction::TransformRewrite {
                            target: target.clone(),
                            rewrite: Rewrite::Instruction(self.instruction_text.trim().to_owned()),
                        });
                        self.instruction = None;
                    } else {
                        self.status = "The selection changed. Highlight the original passage or cancel this instruction.".into();
                    }
                }
                if widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                    if target.draft == *draft {
                        select(&ctx, draft, target.range);
                    }
                    self.instruction = None;
                }
            });
        }
        ui.add_space(8.0);
        let canvas = ui.clip_rect();
        let style = BoxStyle {
            size: 15.0,
            line: None,
            rows: 9,
            margin: Margin::same(10),
            frame: true,
            hint: "Paste text here or try the sample.".into(),
        };
        self.draft_box(ui, p, view, &mut state.input_text, style, canvas, actions);
    }

    /// Esc steps back one thing at a time, and Ctrl+Z undoes a rewrite. True when there is one to undo.
    fn keys(&mut self, ctx: &egui::Context, state: &mut TransformsUiState, actions: &mut Vec<UiAction>) -> bool {
        let id = Id::new(EDITOR);
        let handles_esc = !ctx.memory(|m| m.any_popup_open())
            && (self.toolbar_menu.is_some()
                || self.instruction.is_some()
                || self.pending.is_some()
                || (self.manage_recipes && (self.always_ask || state.recipe_form_open())));
        if handles_esc && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
            if let Some(menu) = self.toolbar_menu.take() {
                if menu.target.matches(ctx, &state.input_text) {
                    select(ctx, &state.input_text, menu.target.range);
                }
            } else if let Some(target) = self.instruction.take() {
                if target.draft == state.input_text {
                    select(ctx, &state.input_text, target.range);
                }
            } else if self.pending.is_some() {
                actions.push(UiAction::TransformCancel);
            } else if self.manage_recipes && state.recipe_form_open() {
                state.close_recipe_form();
            } else if self.manage_recipes {
                self.manage_recipes = false;
            }
        }
        let draft = &mut state.input_text;
        let has_undo = self.pending.is_none()
            && self
                .applied
                .as_ref()
                .is_some_and(|edit| edit.after == *draft);
        if has_undo
            && ctx.memory(|m| m.has_focus(id))
            && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Z))
        {
            self.restore(ctx, draft);
        }
        has_undo
    }

    /// The text box, with its right-click tools. `canvas` is how far those tools may reach.
    #[allow(clippy::too_many_arguments)]
    fn draft_box(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        view: &UiView<'_>,
        draft: &mut String,
        style: BoxStyle,
        canvas: Rect,
        actions: &mut Vec<UiAction>,
    ) {
        let ctx = ui.ctx().clone();
        let id = Id::new(EDITOR);
        let now = ctx.input(|i| i.time);
        let highlight = self.highlight.clone().filter(|(_, end)| *end > now);
        let selected_before_pointer = selection(&ctx, draft);
        let secondary_active = ctx.input(|input| {
            input.pointer.button_down(egui::PointerButton::Secondary)
                || input
                    .pointer
                    .button_released(egui::PointerButton::Secondary)
        });
        let held_selection = self
            .toolbar_menu
            .as_ref()
            .map(|menu| &menu.target)
            .or(self
                .instruction
                .as_ref()
                .filter(|target| target.matches(&ctx, draft)))
            .or(self.pending.as_ref().map(|pending| &pending.target))
            .filter(|target| target.draft == *draft)
            .filter(|target| !self.always_ask || target.range != (0..draft.len()))
            .cloned()
            .or_else(|| {
                selected_before_pointer
                    .clone()
                    .filter(|_| secondary_active || (self.always_ask && !ctx.memory(|m| m.has_focus(id))))
                    .map(|range| EditTarget {
                        draft: draft.clone(),
                        range,
                    })
            });
        if highlight.is_some()
            && !crate::winput::is_parked()
            && !ctx.input(|i| i.viewport().minimized.unwrap_or(false))
        {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        let draft_empty = draft.is_empty();
        let mut layouter = |ui: &Ui, text: &str, width| {
            let mut job = egui::text::LayoutJob::default();
            job.wrap.max_width = width;
            let format = egui::TextFormat {
                font_id: FontId::proportional(style.size),
                line_height: style.line,
                color: if draft_empty { p.muted } else { p.fg },
                ..Default::default()
            };
            let active = held_selection
                .as_ref()
                .filter(|target| target.draft == text)
                .map(|target| (&target.range, ui.visuals().selection.bg_fill))
                .or_else(|| {
                    highlight
                        .as_ref()
                        .filter(|(range, _)| text.get(range.clone()).is_some())
                        .map(|(range, end)| {
                            let (added, _) = diff_highlight_fills(p);
                            (
                                range,
                                blend(p.bg, added, ((end - now) / FADE).clamp(0.0, 1.0) as f32),
                            )
                        })
                });
            if let Some((range, background)) = active {
                let highlighted = egui::TextFormat {
                    background,
                    ..format.clone()
                };
                job.append(&text[..range.start], 0.0, format.clone());
                job.append(&text[range.clone()], 0.0, highlighted);
                job.append(&text[range.end..], 0.0, format);
            } else {
                job.append(text, 0.0, format);
            }
            ui.fonts(|fonts| fonts.layout_job(job))
        };
        let mut edit = None;
        let mut open_toolbar = None;
        let mut selection_rect = None;
        {
            let mut editor = TextEdit::multiline(draft)
                .id(id)
                .desired_width(f32::INFINITY)
                .desired_rows(style.rows)
                .margin(style.margin)
                .frame(style.frame)
                .hint_text(
                    RichText::new(style.hint)
                        .size(style.size)
                        .color(p.muted),
                )
                .layouter(&mut layouter);
            if !style.frame {
                editor = editor.font(FontId::proportional(style.size));
            }
            let editor = editor.show(ui);
            if editor.response.changed() {
                self.highlight = None;
                if self.always_ask {
                    self.status.clear();
                }
            }
            let editor_bounds = editor.response.rect.intersect(ui.clip_rect());
            let target_range = held_selection
                .as_ref()
                .filter(|target| target.draft == *draft)
                .map(|target| target.range.clone())
                .or_else(|| selection(&ctx, draft));
            if let Some(range) = target_range {
                let start = draft[..range.start].chars().count();
                let end = start + draft[range].chars().count();
                let from = editor
                    .galley
                    .pos_from_cursor(&editor.galley.from_ccursor(CCursor::new(start)))
                    .translate(editor.galley_pos.to_vec2());
                let to = editor
                    .galley
                    .pos_from_cursor(&editor.galley.from_ccursor(CCursor::new(end)))
                    .translate(editor.galley_pos.to_vec2());
                let span = from.union(to);
                selection_rect = Some(if from.top() != to.top() {
                    Rect::from_min_max(
                        pos2(editor_bounds.left(), span.top()),
                        pos2(editor_bounds.right(), span.bottom()),
                    )
                } else {
                    span
                });
            }
            let selection_click = ctx.input(|input| {
                let pointer = &input.pointer;
                (pointer.button_pressed(egui::PointerButton::Secondary)
                    || pointer.button_released(egui::PointerButton::Secondary))
                    && pointer
                        .interact_pos()
                        .is_some_and(|pos| editor_bounds.contains(pos))
            });
            if let Some(range) = selected_before_pointer
                .clone()
                .filter(|range| selection_click && draft.get(range.clone()).is_some())
            {
                // TextEdit moves the caret on a secondary press. Keep the user's target instead.
                select(&ctx, draft, range);
            }
            if self.pending.is_some() {
                self.toolbar_menu = None;
            } else if let Some(range) = selection(&ctx, draft) {
                if editor.response.secondary_clicked() {
                    open_toolbar = editor
                        .response
                        .interact_pointer_pos()
                        .map(|anchor| (anchor, range, false));
                } else if editor.response.has_focus()
                    && ctx.input_mut(|input| input.consume_key(Modifiers::SHIFT, Key::F10))
                {
                    open_toolbar = Some((
                        editor.response.rect.intersect(ui.clip_rect()).center(),
                        range,
                        false,
                    ));
                }
            } else {
                editor
                    .response
                    .context_menu(|ui| empty_selection_menu(ui, &mut edit));
            }
        }
        if let Some((anchor, range, recipes)) = open_toolbar {
            let target = EditTarget {
                draft: draft.clone(),
                range,
            };
            self.toolbar_menu = Some(SelectionToolbar::new(anchor, target, recipes));
        }
        if self
            .toolbar_menu
            .as_ref()
            .is_some_and(|menu| !menu.target.matches(&ctx, draft))
        {
            self.toolbar_menu = None;
        }
        if let Some(menu) = &mut self.toolbar_menu {
            let (command, dismiss) = draw_selection_toolbar(
                &ctx,
                p,
                canvas.shrink(6.0),
                selection_rect,
                menu,
                &view.transforms.recipes,
            );
            match command {
                Some(Edit::Recipes | Edit::Back) => {
                    menu.recipes = command == Some(Edit::Recipes);
                    menu.focus_first = true;
                    menu.recipe_focus = 0;
                    menu.hover_started = None;
                }
                Some(command) => {
                    let target = self.toolbar_menu.take().map(|menu| menu.target);
                    self.command(
                        &ctx,
                        draft,
                        command,
                        target,
                        &view.transforms.recipes,
                        actions,
                    );
                }
                None if dismiss => {
                    self.toolbar_menu = None;
                }
                None => {}
            }
        }
        if let Some(edit) = edit {
            let target = selection(&ctx, draft).map(|range| EditTarget {
                draft: draft.clone(),
                range,
            });
            self.command(&ctx, draft, edit, target, &view.transforms.recipes, actions);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transforms::TransformResult;

    #[test]
    fn matching_run_changes_only_its_unicode_selection_and_undo_restores_it() {
        let ctx = egui::Context::default();
        let mut draft = "Début | Keep this. | fin".to_owned();
        let original = draft.clone();
        let start = draft.find(" Keep").unwrap();
        let end = draft.find("| fin").unwrap();
        let range = start..end;
        let mut editor = TransformEditor::default();
        editor.start(
            EditTarget {
                draft: draft.clone(),
                range: range.clone(),
            },
            4,
            "Polish",
        );
        editor.complete(
            &ctx,
            &mut draft,
            &TransformRunState {
                version: 4,
                input: original[range.clone()].into(),
                result: Some(Ok(TransformResult {
                    output: "Retain this.".into(),
                    tier: TransformTier::Tier1Llm,
                    note: None,
                })),
                ..Default::default()
            },
            false,
        );
        assert_eq!(draft, "Début | Retain this. | fin");
        editor.restore(&ctx, &mut draft);
        assert_eq!(draft, original);
        assert_eq!(selection(&ctx, &draft), Some(range));
    }

    #[test]
    fn old_results_and_draft_changes_cannot_replace_text() {
        let ctx = egui::Context::default();
        let mut editor = TransformEditor::default();
        let result = TransformRunState {
            version: 2,
            input: "first".into(),
            result: Some(Ok(TransformResult {
                output: "rewrite".into(),
                tier: TransformTier::Tier1Llm,
                note: None,
            })),
            ..Default::default()
        };
        for (completion, current) in [(4, "first paragraph"), (2, "first paragraph changed")] {
            let mut draft = current.to_owned();
            editor.start(
                EditTarget {
                    draft: "first paragraph".into(),
                    range: 0..5,
                },
                completion,
                "Polish",
            );
            editor.complete(&ctx, &mut draft, &result, false);
            assert_eq!(draft, current);
            assert!(editor.applied.is_none());
        }
    }

    #[test]
    fn compact_recipe_popup_leaves_room_for_the_highlight() {
        let canvas = Rect::from_min_max(pos2(14.0, 86.0), pos2(462.0, 686.0));
        let sample = Rect::from_min_max(pos2(25.0, 250.0), pos2(440.0, 390.0));
        let popup = recipe_bounds(pos2(440.0, 675.0), canvas, Some(sample), 332.0);
        assert!(canvas.contains_rect(popup));
        assert!(!popup.intersects(sample));
    }

    #[test]
    fn pinned_menu_appears_and_most_used_hides_when_unused() {
        let mut store = crate::transforms::TransformStore::default();
        for recipe in &mut store.recipes {
            recipe.favorite = false;
        }
        store.toggle_favorite("professional-email");
        let (pinned, most_used, ordered) = recipe_order(&store.recipes);
        assert_eq!(pinned.len(), 1);
        assert_eq!(store.recipes[pinned[0]].id, "professional-email");
        assert!(most_used.is_none());
        assert_eq!(ordered.len(), store.recipes.len());

        let ctx = egui::Context::default();
        let mut menu = SelectionToolbar::new(
            pos2(40.0, 40.0),
            EditTarget {
                draft: "Hello world".into(),
                range: 0..5,
            },
            true,
        );
        let p = crate::theme::ThemeId::ClassicBlueprint.palette();
        let canvas = Rect::from_min_size(pos2(0.0, 0.0), vec2(500.0, 500.0));
        let run_menu = |menu: &mut SelectionToolbar, recipes: &[TransformRecipe]| {
            let input = || egui::RawInput {
                screen_rect: Some(canvas),
                ..Default::default()
            };
            let _ = ctx.run(input(), |ctx| {
                let _ = draw_selection_toolbar(ctx, &p, canvas, None, menu, recipes);
            });
            ctx.run(input(), |ctx| {
                let _ = draw_selection_toolbar(ctx, &p, canvas, None, menu, recipes);
            })
        };
        fn gather_texts(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
            match shape {
                egui::epaint::Shape::Text(t) => out.push(t.galley.text().to_owned()),
                egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| gather_texts(s, out)),
                _ => {}
            }
        }
        let collect = |out: &egui::FullOutput| {
            let mut texts = Vec::new();
            for clipped in &out.shapes {
                gather_texts(&clipped.shape, &mut texts);
            }
            texts
        };
        let out_unused = run_menu(&mut menu, &store.recipes);
        let texts_unused = collect(&out_unused);
        assert!(texts_unused.iter().any(|t| t == "Pinned"));
        assert!(texts_unused.iter().any(|t| t == "All recipes"));
        assert!(!texts_unused.iter().any(|t| t == "Most used"));
        assert!(!texts_unused.iter().any(|t| t == "No recipes used yet"));

        store.record_use("make-concise");
        let (_, some_used, _) = recipe_order(&store.recipes);
        assert_eq!(
            some_used.map(|i| store.recipes[i].id.as_str()),
            Some("make-concise")
        );
        let out_used = run_menu(&mut menu, &store.recipes);
        assert!(collect(&out_used).iter().any(|t| t == "Most used"));
    }

    #[test]
    fn cursor_aware_select_passage_and_pending_cancel_work() {
        let ctx = egui::Context::default();
        let draft = "First paragraph.\n\nSecond paragraph.\n\nThird paragraph.";
        let p2_start = draft.find("Second").unwrap();
        let p2_end = draft.find("\n\nThird").unwrap();
        select(&ctx, draft, (p2_start + 3)..(p2_start + 3));

        let mut editor = TransformEditor::default();
        editor.select_passage(&ctx, draft);
        assert_eq!(selection(&ctx, draft), Some(p2_start..p2_end));

        let target = EditTarget {
            draft: draft.to_owned(),
            range: p2_start..p2_end,
        };
        editor.start(target, 9, "Polish");
        assert!(editor.pending.is_some());
        assert_eq!(editor.status, "Running Polish…");
        editor.cancel_pending();
        assert!(editor.pending.is_none());
        assert_eq!(editor.status, "Edit canceled.");
    }
}
