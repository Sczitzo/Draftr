//! Cross-App Floating Quick Snippet Launcher (`560×316` focusable overlay).
//!
//! Opened from `3×` primary hotkey → `More` → `Snippets`, tray `Quick Snippets…`,
//! Command Palette (`Ctrl+K`), the Snippets tab's `Quick launcher` button, or in-app `Ctrl+Shift+S`.
//! Briefly borrows keyboard focus to search enabled snippets live, displays an offline
//! `0 ms` preview without touching the OS clipboard until selection, and restores focus
//! to the saved external target on `Enter` (falling back safely to clipboard copy if the
//! target app refuses focus-back).

use crate::snippets::{expand_template, Snippet, SnippetContext};
use crate::theme::{blend, Palette};
use crate::ui::personalize::snippet_format_label;
use crate::ui::widgets::{self, Icon};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Frame, Id, Key, Label, Layout,
    Margin, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit,
};
use std::time::Instant;

pub const SNIPPET_LAUNCHER_WIDTH: f32 = 560.0;
pub const SNIPPET_LAUNCHER_HEIGHT: f32 = 316.0;
pub const QUICK_SNIPPET_SEARCH_ID: &str = "draftr_quick_snippet_search";

#[derive(Clone, Debug, Default)]
pub struct SnippetLauncherState {
    pub open: bool,
    pub query: String,
    pub selected_idx: usize,
    pub target: Option<crate::winput::Target>,
    pub target_label: String,
    pub opened_from_draftr: bool,
    pub popup_hwnd: isize,
    pub applied_exclude: Option<bool>,
    pub just_opened: bool,
    pub had_focus: bool,
    pub opened_at: Option<Instant>,
}

impl SnippetLauncherState {
    pub fn open_for_target(
        &mut self,
        target: Option<crate::winput::Target>,
        opened_from_draftr: bool,
    ) {
        self.open = true;
        self.query.clear();
        self.selected_idx = 0;
        self.target = target;
        self.target_label = target
            .and_then(crate::winput::Target::app_name)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Clipboard".to_owned());
        self.opened_from_draftr = opened_from_draftr;
        self.popup_hwnd = 0;
        self.applied_exclude = None;
        self.just_opened = true;
        self.had_focus = false;
        self.opened_at = Some(Instant::now());
    }

    pub fn close(&mut self) {
        self.open = false;
        self.query.clear();
        self.selected_idx = 0;
        self.target = None;
        self.target_label.clear();
        self.opened_from_draftr = false;
        self.popup_hwnd = 0;
        self.applied_exclude = None;
        self.just_opened = false;
        self.had_focus = false;
        self.opened_at = None;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnippetLauncherAction {
    None,
    PasteSnippet(usize),
    OpenManageSnippets,
    Dismiss,
}

#[derive(Clone, Copy)]
pub(crate) struct SnippetLauncherColors {
    pub surface: Color32,
    pub border: Color32,
    pub line: Color32,
    pub fg: Color32,
    pub muted: Color32,
    pub accent_on_surface: Color32,
    pub row_bg: Color32,
    pub row_fg: Color32,
    pub sel_bg: Color32,
    pub sel_fg: Color32,
    pub sel_border: Color32,
    pub badge_bg: Color32,
    pub badge_fg: Color32,
    pub preview_bg: Color32,
    pub preview_fg: Color32,
    pub cta_bg: Color32,
    pub cta_fg: Color32,
}

impl SnippetLauncherColors {
    pub(crate) fn from_palette(p: &Palette) -> Self {
        let surface = p.surface;
        let fg = Palette::ensure_text_aa(p.fg, surface, p.fg);
        let muted = Palette::ensure_text_aa(p.muted, surface, fg);
        let accent_on_surface = Palette::ensure_text_aa(p.accent, surface, fg);
        let row_bg = surface;
        let row_fg = fg;
        let sel_bg = if p.dark {
            blend(p.surface, p.surface2, 0.85)
        } else {
            blend(p.surface, p.accent, 0.14)
        };
        let sel_fg = Palette::ensure_text_aa(p.fg, sel_bg, p.fg);
        let badge_bg = if p.dark {
            blend(p.bg, p.accent, 0.16)
        } else {
            blend(p.surface, p.accent, 0.16)
        };
        let badge_fg = Palette::ensure_text_aa(p.accent, badge_bg, fg);
        let preview_bg = p.bg;
        let preview_fg = Palette::ensure_text_aa(p.fg, preview_bg, p.fg);
        let cta_bg = p.accent;
        let cta_fg = Palette::ensure_text_aa(p.accent_fg, cta_bg, p.bg);
        Self {
            surface,
            border: p.accent,
            line: p.line,
            fg,
            muted,
            accent_on_surface,
            row_bg,
            row_fg,
            sel_bg,
            sel_fg,
            sel_border: p.accent,
            badge_bg,
            badge_fg,
            preview_bg,
            preview_fg,
            cta_bg,
            cta_fg,
        }
    }
}

fn fold_search_text(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, '-' | '‐' | '‑' | '\'' | '’' | '_'))
        .flat_map(char::to_lowercase)
        .collect()
}

/// Filters enabled voice snippets for the Quick Snippet Launcher, folding hyphens/apostrophes
/// and ranking trigger prefix/substring matches ahead of category or body matches.
pub fn filter_enabled_snippets<'a>(
    snippets: &'a [Snippet],
    query: &str,
) -> Vec<(usize, &'a Snippet)> {
    let q_trim = query.trim();
    let q_fold = fold_search_text(q_trim);
    let tokens: Vec<String> = crate::ui::query_tokens(q_trim)
        .into_iter()
        .map(|t| fold_search_text(&t))
        .filter(|t| !t.is_empty())
        .collect();

    let mut ranked: Vec<(u8, u32, usize, &'a Snippet)> = snippets
        .iter()
        .enumerate()
        .filter_map(|(idx, s)| {
            if !s.enabled || s.trigger.trim().is_empty() || s.expansion.trim().is_empty() {
                return None;
            }
            if tokens.is_empty() {
                return Some((0, s.use_count, idx, s));
            }
            let trig_fold = fold_search_text(&s.trigger);
            let cat_fold = fold_search_text(&s.category);
            let exp_fold = fold_search_text(&s.expansion);
            let hay = format!("{trig_fold} {cat_fold} {exp_fold}");
            if !tokens.iter().all(|tok| hay.contains(tok)) {
                return None;
            }
            let tier = if !q_fold.is_empty() && trig_fold.starts_with(&q_fold) {
                0
            } else if !q_fold.is_empty() && trig_fold.contains(&q_fold) {
                1
            } else if tokens.iter().all(|tok| trig_fold.contains(tok)) {
                2
            } else {
                3
            };
            Some((tier, s.use_count, idx, s))
        })
        .collect();

    if !tokens.is_empty() {
        ranked.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| a.2.cmp(&b.2))
        });
    }

    ranked.into_iter().map(|(_, _, idx, s)| (idx, s)).collect()
}

fn preview_snippet_text(snippet: &Snippet, target_label: &str) -> String {
    let app_name = (!target_label.is_empty() && target_label != "Clipboard")
        .then(|| target_label.to_owned());
    let ctx = SnippetContext {
        clipboard: Some("{{clipboard}}".to_owned()),
        app_name,
        now_local: None,
    };
    let expanded = expand_template(&snippet.expansion, &ctx);
    let max_chars = 360;
    if expanded.chars().count() > max_chars {
        format!("{}…", expanded.chars().take(max_chars).collect::<String>())
    } else {
        expanded
    }
}

fn paint_bolt_icon(painter: &egui::Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let pts = [
        pos2(c.x + 1.0, rect.top() + 1.5),
        pos2(c.x - 3.0, c.y + 0.5),
        pos2(c.x + 0.5, c.y + 0.5),
        pos2(c.x - 1.0, rect.bottom() - 1.5),
    ];
    painter.line_segment([pts[0], pts[1]], Stroke::new(1.5_f32, color));
    painter.line_segment([pts[1], pts[2]], Stroke::new(1.5_f32, color));
    painter.line_segment([pts[2], pts[3]], Stroke::new(1.5_f32, color));
}

/// Renders the floating Quick Snippet Launcher inside its dedicated focusable viewport.
pub fn draw_snippet_launcher_viewport(
    ctx: &egui::Context,
    p: &Palette,
    state: &mut SnippetLauncherState,
    snippets: &[Snippet],
) -> SnippetLauncherAction {
    let colors = SnippetLauncherColors::from_palette(p);
    let mut action = SnippetLauncherAction::None;

    let mut filtered = filter_enabled_snippets(snippets, &state.query);
    if filtered.is_empty() {
        state.selected_idx = 0;
    } else if state.selected_idx >= filtered.len() {
        state.selected_idx = filtered.len() - 1;
    }

    let (esc_pressed, down_pressed, up_pressed, enter_pressed) = ctx.input_mut(|i| {
        let cmd_shift = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
        let ctrl_shift = egui::Modifiers::CTRL | egui::Modifiers::SHIFT;
        let esc = i.consume_key(egui::Modifiers::NONE, Key::Escape)
            || i.consume_key(cmd_shift, Key::S)
            || i.consume_key(ctrl_shift, Key::S);
        let down = i.consume_key(egui::Modifiers::NONE, Key::ArrowDown);
        let up = i.consume_key(egui::Modifiers::NONE, Key::ArrowUp);
        let enter = i.consume_key(egui::Modifiers::NONE, Key::Enter);
        (esc, down, up, enter)
    });

    if esc_pressed {
        return SnippetLauncherAction::Dismiss;
    }
    let mut kb_moved = false;
    if down_pressed && !filtered.is_empty() {
        state.selected_idx = (state.selected_idx + 1).min(filtered.len() - 1);
        kb_moved = true;
    }
    if up_pressed && !filtered.is_empty() {
        state.selected_idx = state.selected_idx.saturating_sub(1);
        kb_moved = true;
    }
    if enter_pressed && !filtered.is_empty() {
        return SnippetLauncherAction::PasteSnippet(filtered[state.selected_idx].0);
    }

    let has_external_target = state.target.is_some_and(|t| !t.is_ours());
    let cta_label = if has_external_target {
        "Enter to paste"
    } else {
        "Enter to copy"
    };
    let preview_heading = if has_external_target {
        "Inserts at cursor · 0 ms"
    } else {
        "Copies to clipboard · 0 ms"
    };

    egui::CentralPanel::default()
        .frame(
            Frame::default()
                .fill(colors.surface)
                .stroke(Stroke::new(1.5_f32, colors.border))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::same(0)),
        )
        .show(ctx, |ui| {
            let full_w = ui.available_width();
            let full_h = ui.available_height();
            let search_h = 44.0_f32;
            let foot_h = 38.0_f32;
            let body_h = (full_h - search_h - foot_h - 2.0).max(120.0);

            // Top search bar
            ui.allocate_ui_with_layout(
                vec2(full_w, search_h),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.add_space(12.0);
                    let (icon_rect, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                    widgets::draw_icon(ui.painter(), icon_rect, Icon::Search, colors.accent_on_surface);
                    ui.add_space(4.0);

                    let input_w = (full_w - 86.0).max(120.0);
                    let search_resp = ui.add(
                        TextEdit::singleline(&mut state.query)
                            .id(Id::new(QUICK_SNIPPET_SEARCH_ID))
                            .frame(false)
                            .desired_width(input_w)
                            .font(FontId::proportional(14.0))
                            .text_color(colors.fg)
                            .hint_text(
                                RichText::new("Search snippets…")
                                    .size(14.0)
                                    .color(colors.muted),
                            ),
                    );
                    if state.just_opened {
                        search_resp.request_focus();
                        state.just_opened = false;
                    }
                    if search_resp.changed() {
                        state.selected_idx = 0;
                        filtered = filter_enabled_snippets(snippets, &state.query);
                    }

                    ui.add_space(6.0);
                    let (esc_rect, esc_resp) =
                        ui.allocate_exact_size(vec2(38.0, 22.0), Sense::click());
                    esc_resp.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::Button,
                            true,
                            "Close Quick Snippet Launcher",
                        )
                    });
                    let esc_bg = if esc_resp.hovered() {
                        colors.sel_bg
                    } else {
                        colors.preview_bg
                    };
                    ui.painter()
                        .rect_filled(esc_rect, CornerRadius::same(5), esc_bg);
                    ui.painter().rect_stroke(
                        esc_rect,
                        CornerRadius::same(5),
                        Stroke::new(1.0_f32, colors.line),
                        StrokeKind::Inside,
                    );
                    ui.painter().text(
                        esc_rect.center(),
                        Align2::CENTER_CENTER,
                        "Esc",
                        FontId::proportional(11.0),
                        colors.muted,
                    );
                    if esc_resp.clicked() {
                        action = SnippetLauncherAction::Dismiss;
                    }
                },
            );

            // Hairline divider
            let (div1, _) = ui.allocate_exact_size(vec2(full_w, 1.0), Sense::hover());
            ui.painter().line_segment(
                [div1.left_center(), div1.right_center()],
                Stroke::new(1.0_f32, colors.line),
            );

            // Body: 2-column list + live preview (or empty state)
            let enabled_total = snippets
                .iter()
                .filter(|s| s.enabled && !s.trigger.trim().is_empty() && !s.expansion.trim().is_empty())
                .count();
            ui.allocate_ui_with_layout(
                vec2(full_w, body_h),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_min_height(body_h);
                    ui.set_max_height(body_h);
                    if enabled_total == 0 {
                        ui.vertical_centered(|ui| {
                            ui.add_space((body_h * 0.28).max(20.0));
                            ui.label(
                                RichText::new("No enabled voice snippets yet.")
                                    .size(13.5)
                                    .strong()
                                    .color(colors.fg),
                            );
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new("Create a snippet or pick one from Presets to paste it here in 0 ms.")
                                    .size(12.0)
                                    .color(colors.muted),
                            );
                            ui.add_space(12.0);
                            if widgets::primary_btn(ui, p, "Open Snippets & Presets", true).clicked()
                            {
                                action = SnippetLauncherAction::OpenManageSnippets;
                            }
                        });
                        return;
                    }

                    let left_w = 232.0_f32.min(full_w * 0.45);
                    let right_w = (full_w - left_w - 1.0).max(160.0);

                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;

                        // Left column: filtered snippet rows
                        ui.allocate_ui_with_layout(
                            vec2(left_w, body_h),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(left_w);
                                ui.set_max_width(left_w);
                                Frame::default()
                                    .inner_margin(Margin::symmetric(8, 8))
                                    .show(ui, |ui| {
                                        ScrollArea::vertical()
                                            .id_salt("quick_snip_list")
                                            .max_height((body_h - 16.0).max(60.0))
                                            .show(ui, |ui| {
                                                if filtered.is_empty() {
                                                    ui.add_space(14.0);
                                                    ui.label(
                                                        RichText::new("No matching snippets.")
                                                            .size(12.5)
                                                            .color(colors.muted),
                                                    );
                                                    return;
                                                }
                                                let row_w = ui.available_width();
                                                for (row_i, &(orig_idx, snip)) in
                                                    filtered.iter().enumerate()
                                                {
                                                    let selected = row_i == state.selected_idx;
                                                    let (rect, resp) = ui.allocate_exact_size(
                                                        vec2(row_w, 34.0),
                                                        Sense::click(),
                                                    );
                                                    resp.widget_info(|| {
                                                        egui::WidgetInfo::labeled(
                                                            egui::WidgetType::Button,
                                                            true,
                                                            format!("Insert snippet {}", snip.trigger),
                                                        )
                                                    });
                                                    if kb_moved && selected {
                                                        resp.scroll_to_me(Some(Align::Center));
                                                    }
                                                    let fill = if selected {
                                                        colors.sel_bg
                                                    } else if resp.hovered() {
                                                        blend(colors.row_bg, colors.sel_bg, 0.5)
                                                    } else {
                                                        colors.row_bg
                                                    };
                                                    ui.painter().rect_filled(
                                                        rect,
                                                        CornerRadius::same(7),
                                                        fill,
                                                    );
                                                    if selected {
                                                        ui.painter().rect_stroke(
                                                            rect,
                                                            CornerRadius::same(7),
                                                            Stroke::new(1.0_f32, colors.sel_border),
                                                            StrokeKind::Inside,
                                                        );
                                                    }

                                                    let tag = if snip.standalone_only {
                                                        "Standalone"
                                                    } else if !snip.category.trim().is_empty() {
                                                        snip.category.trim()
                                                    } else {
                                                        snippet_format_label(snip.format)
                                                    };
                                                    let tag_gal = ui.painter().layout_no_wrap(
                                                        tag.to_owned(),
                                                        FontId::proportional(10.5),
                                                        if selected {
                                                            colors.badge_fg
                                                        } else {
                                                            colors.muted
                                                        },
                                                    );
                                                    let tag_w =
                                                        (tag_gal.size().x + 10.0).clamp(38.0, 74.0);
                                                    let tag_rect = Rect::from_min_size(
                                                        pos2(
                                                            rect.right() - 7.0 - tag_w,
                                                            rect.center().y - 9.0,
                                                        ),
                                                        vec2(tag_w, 18.0),
                                                    );
                                                    ui.painter().rect_filled(
                                                        tag_rect,
                                                        CornerRadius::same(4),
                                                        if selected {
                                                            colors.badge_bg
                                                        } else {
                                                            colors.preview_bg
                                                        },
                                                    );
                                                    ui.painter()
                                                        .with_clip_rect(
                                                            tag_rect.shrink2(vec2(3.0, 1.0)),
                                                        )
                                                        .text(
                                                            tag_rect.center(),
                                                            Align2::CENTER_CENTER,
                                                            tag,
                                                            FontId::proportional(10.5),
                                                            if selected {
                                                                colors.badge_fg
                                                            } else {
                                                                colors.muted
                                                            },
                                                        );

                                                    let trig_clip = Rect::from_min_max(
                                                        pos2(rect.left() + 9.0, rect.top() + 2.0),
                                                        pos2(
                                                            (tag_rect.left() - 6.0)
                                                                .max(rect.left() + 24.0),
                                                            rect.bottom() - 2.0,
                                                        ),
                                                    );
                                                    ui.painter()
                                                        .with_clip_rect(trig_clip)
                                                        .text(
                                                            pos2(
                                                                trig_clip.left(),
                                                                rect.center().y,
                                                            ),
                                                            Align2::LEFT_CENTER,
                                                            &snip.trigger,
                                                            FontId::proportional(12.5),
                                                            if selected {
                                                                colors.sel_fg
                                                            } else {
                                                                colors.row_fg
                                                            },
                                                        );

                                                    if resp.hovered() && !kb_moved {
                                                        state.selected_idx = row_i;
                                                    }
                                                    if resp.clicked() {
                                                        action = SnippetLauncherAction::PasteSnippet(
                                                            orig_idx,
                                                        );
                                                    }
                                                    ui.add_space(3.0);
                                                }
                                            });
                                    });
                            },
                        );

                        // Vertical divider
                        let (vdiv, _) = ui.allocate_exact_size(vec2(1.0, body_h), Sense::hover());
                        ui.painter().line_segment(
                            [vdiv.center_top(), vdiv.center_bottom()],
                            Stroke::new(1.0_f32, colors.line),
                        );

                        // Right column: live offline preview
                        ui.allocate_ui_with_layout(
                            vec2(right_w, body_h),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(right_w);
                                ui.set_max_width(right_w);
                                Frame::default()
                                    .fill(colors.preview_bg)
                                    .inner_margin(Margin::symmetric(12, 10))
                                    .show(ui, |ui| {
                                        ui.set_min_height((body_h - 20.0).max(60.0));
                                        ui.horizontal(|ui| {
                                            let (bolt_r, _) = ui.allocate_exact_size(
                                                vec2(14.0, 14.0),
                                                Sense::hover(),
                                            );
                                            paint_bolt_icon(
                                                ui.painter(),
                                                bolt_r,
                                                colors.accent_on_surface,
                                            );
                                            ui.label(
                                                RichText::new(preview_heading)
                                                    .size(11.5)
                                                    .strong()
                                                    .color(colors.accent_on_surface),
                                            );
                                        });
                                        ui.add_space(8.0);
                                        ScrollArea::vertical()
                                            .id_salt("quick_snip_preview")
                                            .max_height((body_h - 52.0).max(40.0))
                                            .show(ui, |ui| {
                                                if let Some(&(_, active)) =
                                                    filtered.get(state.selected_idx)
                                                {
                                                    let preview = preview_snippet_text(
                                                        active,
                                                        &state.target_label,
                                                    );
                                                    ui.add(
                                                        Label::new(
                                                            RichText::new(preview)
                                                                .size(12.8)
                                                                .color(colors.preview_fg),
                                                        )
                                                        .wrap(),
                                                    );
                                                } else {
                                                    ui.label(
                                                        RichText::new(
                                                            "Type a snippet trigger, category, or word to filter.",
                                                        )
                                                        .size(12.2)
                                                        .color(colors.muted),
                                                    );
                                                }
                                            });
                                    });
                            },
                        );
                    });
                },
            );

            // Footer hairline divider
            let (div2, _) = ui.allocate_exact_size(vec2(full_w, 1.0), Sense::hover());
            ui.painter().line_segment(
                [div2.left_center(), div2.right_center()],
                Stroke::new(1.0_f32, colors.line),
            );

            // Footer bar
            ui.allocate_ui_with_layout(
                vec2(full_w, foot_h),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.add_space(12.0);
                    let target_txt = if state.target_label.is_empty() {
                        "Target: Clipboard".to_owned()
                    } else {
                        format!("Target: {}", state.target_label)
                    };
                    let right_controls_w = 198.0_f32;
                    let left_w = (full_w - right_controls_w - 24.0).max(120.0);
                    ui.allocate_ui_with_layout(
                        vec2(left_w, foot_h),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.set_max_width(left_w);
                            ui.add(
                                Label::new(
                                    RichText::new(target_txt).size(11.5).color(colors.muted),
                                )
                                .truncate(),
                            );
                        },
                    );
                    if widgets::ghost_btn(ui, p, "Manage…", true).clicked() {
                        action = SnippetLauncherAction::OpenManageSnippets;
                    }
                    ui.add_space(4.0);
                    let can_insert = !filtered.is_empty();
                    let (cta_rect, cta_resp) =
                        ui.allocate_exact_size(vec2(108.0, 24.0), Sense::click());
                    cta_resp.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, can_insert, cta_label)
                    });
                    let cta_fill = if !can_insert {
                        colors.preview_bg
                    } else if cta_resp.hovered() {
                        blend(colors.cta_bg, colors.fg, 0.12)
                    } else {
                        colors.cta_bg
                    };
                    let cta_text_col = if can_insert { colors.cta_fg } else { colors.muted };
                    ui.painter()
                        .rect_filled(cta_rect, CornerRadius::same(6), cta_fill);
                    ui.painter().text(
                        cta_rect.center(),
                        Align2::CENTER_CENTER,
                        cta_label,
                        FontId::proportional(11.5),
                        cta_text_col,
                    );
                    if can_insert && cta_resp.clicked() {
                        action = SnippetLauncherAction::PasteSnippet(filtered[state.selected_idx].0);
                    }
                },
            );
        });

    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{contrast_ratio, ThemeId};

    #[test]
    fn snippet_launcher_meets_wcag_aa_contrast_across_all_themes() {
        for theme in ThemeId::ALL {
            let pal = theme.palette();
            let c = SnippetLauncherColors::from_palette(&pal);
            let pairs = [
                ("fg/surface", c.fg, c.surface),
                ("muted/surface", c.muted, c.surface),
                ("muted/preview_bg", c.muted, c.preview_bg),
                ("muted/sel_bg", c.muted, c.sel_bg),
                ("accent/surface", c.accent_on_surface, c.surface),
                ("accent/preview_bg", c.accent_on_surface, c.preview_bg),
                ("row_fg/row_bg", c.row_fg, c.row_bg),
                ("sel_fg/sel_bg", c.sel_fg, c.sel_bg),
                ("badge_fg/badge_bg", c.badge_fg, c.badge_bg),
                ("preview_fg/preview_bg", c.preview_fg, c.preview_bg),
                ("cta_fg/cta_bg", c.cta_fg, c.cta_bg),
                ("cta_fg/cta_hover", c.cta_fg, blend(c.cta_bg, c.fg, 0.12)),
            ];
            for (name, fg, bg) in pairs {
                let ratio = contrast_ratio(fg, bg);
                assert!(
                    ratio >= 4.5,
                    "{:?} SnippetLauncher {name} contrast {ratio:.2} < 4.5",
                    theme
                );
            }
        }
    }

    #[test]
    fn filter_enabled_snippets_folds_punctuation_skips_disabled_and_ranks_trigger_prefix_first() {
        let snippets = vec![
            Snippet {
                trigger: "meeting times".into(),
                expansion: "Could we follow up next week?".into(),
                category: "Replies".into(),
                enabled: true,
                ..Default::default()
            },
            Snippet {
                trigger: "follow-up reply".into(),
                expansion: "Just following up on my earlier message.".into(),
                category: "Replies".into(),
                enabled: true,
                standalone_only: true,
                ..Default::default()
            },
            Snippet {
                trigger: "follow disabled".into(),
                expansion: "Should not appear.".into(),
                category: "Replies".into(),
                enabled: false,
                ..Default::default()
            },
        ];

        let r1 = filter_enabled_snippets(&snippets, "fol");
        assert_eq!(r1.len(), 2, "disabled snippet must be excluded");
        assert_eq!(r1[0].0, 1, "trigger prefix match must rank first");
        assert_eq!(r1[1].0, 0, "body substring match ranks after trigger prefix");

        let r2 = filter_enabled_snippets(&snippets, "followup");
        assert_eq!(r2.len(), 1, "hyphen folding must match follow-up");
        assert_eq!(r2[0].0, 1);
    }

    #[test]
    fn snippet_launcher_keyboard_navigation_enter_escape_and_lazy_clipboard_preview() {
        let ctx = egui::Context::default();
        let pal = ThemeId::MidnightBeacon.palette();
        let snippets = vec![
            Snippet {
                trigger: "follow-up reply".into(),
                expansion: "Just following up from {{app}}.".into(),
                category: "Replies".into(),
                enabled: true,
                standalone_only: true,
                ..Default::default()
            },
            Snippet {
                trigger: "paste link".into(),
                expansion: "Link: {{clipboard}}".into(),
                category: "Links".into(),
                enabled: true,
                ..Default::default()
            },
        ];

        let mut state = SnippetLauncherState::default();
        state.open_for_target(None, false);
        state.target_label = "Outlook".into();

        // ArrowDown moves selection from 0 -> 1
        let mut act = SnippetLauncherAction::None;
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    pos2(0.0, 0.0),
                    vec2(SNIPPET_LAUNCHER_WIDTH, SNIPPET_LAUNCHER_HEIGHT),
                )),
                events: vec![egui::Event::Key {
                    key: Key::ArrowDown,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ctx| {
                act = draw_snippet_launcher_viewport(ctx, &pal, &mut state, &snippets);
            },
        );
        assert_eq!(act, SnippetLauncherAction::None);
        assert_eq!(state.selected_idx, 1);

        // Preview on row 1 keeps {{clipboard}} unexpanded (never reads OS clipboard during browse)
        fn collect(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
            match shape {
                egui::epaint::Shape::Text(t) => out.push(t.galley.text().to_owned()),
                egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| collect(s, out)),
                _ => {}
            }
        }
        let mut texts = Vec::new();
        out.shapes.iter().for_each(|c| collect(&c.shape, &mut texts));
        let joined = texts.join("\n");
        assert!(
            joined.contains("Link: {{clipboard}}"),
            "Preview must keep {{clipboard}} literal during browsing, got:\n{joined}"
        );

        // Enter pastes currently selected snippet (index 1)
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    pos2(0.0, 0.0),
                    vec2(SNIPPET_LAUNCHER_WIDTH, SNIPPET_LAUNCHER_HEIGHT),
                )),
                events: vec![egui::Event::Key {
                    key: Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ctx| {
                act = draw_snippet_launcher_viewport(ctx, &pal, &mut state, &snippets);
            },
        );
        assert_eq!(act, SnippetLauncherAction::PasteSnippet(1));

        // Escape dismisses launcher
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    pos2(0.0, 0.0),
                    vec2(SNIPPET_LAUNCHER_WIDTH, SNIPPET_LAUNCHER_HEIGHT),
                )),
                events: vec![egui::Event::Key {
                    key: Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ctx| {
                act = draw_snippet_launcher_viewport(ctx, &pal, &mut state, &snippets);
            },
        );
        assert_eq!(act, SnippetLauncherAction::Dismiss);

        // Ctrl+Shift+S inside the focused launcher viewport also dismisses (toggle-close)
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    pos2(0.0, 0.0),
                    vec2(SNIPPET_LAUNCHER_WIDTH, SNIPPET_LAUNCHER_HEIGHT),
                )),
                events: vec![egui::Event::Key {
                    key: Key::S,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::CTRL | egui::Modifiers::SHIFT,
                }],
                ..Default::default()
            },
            |ctx| {
                act = draw_snippet_launcher_viewport(ctx, &pal, &mut state, &snippets);
            },
        );
        assert_eq!(act, SnippetLauncherAction::Dismiss);

        // close() clears target, target_label, opened_from_draftr, and applied_exclude
        state.target = Some(crate::winput::Target::fixture());
        state.opened_from_draftr = true;
        state.applied_exclude = Some(true);
        state.close();
        assert!(state.target.is_none());
        assert!(state.target_label.is_empty());
        assert!(!state.opened_from_draftr);
        assert!(state.applied_exclude.is_none());

        // Empty enabled snippets renders helpful empty state
        let mut empty_texts = Vec::new();
        let out_empty = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    pos2(0.0, 0.0),
                    vec2(SNIPPET_LAUNCHER_WIDTH, SNIPPET_LAUNCHER_HEIGHT),
                )),
                ..Default::default()
            },
            |ctx| {
                act = draw_snippet_launcher_viewport(ctx, &pal, &mut state, &[]);
            },
        );
        out_empty
            .shapes
            .iter()
            .for_each(|c| collect(&c.shape, &mut empty_texts));
        let empty_joined = empty_texts.join("\n");
        assert!(empty_joined.contains("No enabled voice snippets yet."));
        assert!(empty_joined.contains("Open Snippets & Presets"));
    }
}
