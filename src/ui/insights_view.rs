//! Pure-Rust native egui renderer for the Insights & Voice Profile dashboard.
//!
//! Three clean sub-tabs:
//! - `Overview` ("Your usage"): WPM semicircular arc gauge, Fixes Made by Draftr,
//!   Total Words & Time Saved, Desktop Usage app-category bars, Daily Streak &
//!   16-week Painter activity heatmap, and Across your Meetings summary.
//! - `Voice Profile` ("Your voice"): Word milestone progress + AI narrative trigger,
//!   Voice Archetype hero card with custom geometric Blueprint Painter emblem,
//!   catchphrases / top words / most-corrected words, and 24-hour speaking rhythm histogram.
//! - `History`: Delegates cleanly to `crate::ui::meetings_history::render_history`.

use crate::insights::{AppCategory, HeatmapCell, InsightsSnapshot};
use crate::theme::{blend, Palette};
use crate::ui::widgets::{self, Icon};
use crate::ui::{HistoryUiState, InsightsTab, InsightsUiState, UiAction, UiView};
use crate::voice_profile::{VoiceArchetype, VoiceProfile, VOICE_MILESTONES};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, FontFamily, FontId, Frame, Label,
    Layout, Margin, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind, Ui,
};
use std::collections::HashMap;
use std::f32::consts::PI;

const COMPACT_BREAKPOINT: f32 = 560.0;
const MAX_GAUGE_WPM: f32 = 220.0;

/// Computed pixel geometry for the 7-row × N-column activity heatmap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeatmapLayout {
    pub cols: usize,
    pub rows: usize,
    pub label_w: f32,
    pub top_header_h: f32,
    pub cell_size: f32,
    pub gap: f32,
    pub total_w: f32,
    pub total_h: f32,
}

/// Normalize a speaking WPM value onto `[0.0, 1.0]` for the semicircular arc gauge.
/// Safely clamps negative, `NaN`, and infinite inputs.
pub fn wpm_arc_fraction(wpm: f32) -> f32 {
    if !wpm.is_finite() || wpm <= 0.0 {
        return 0.0;
    }
    (wpm / MAX_GAUGE_WPM).clamp(0.0, 1.0)
}

/// Compute responsive, non-overflowing pixel geometry for the 7×N activity heatmap
/// inside `avail_w` logical pixels.
pub fn compute_heatmap_layout(avail_w: f32, cols: usize, rows: usize) -> HeatmapLayout {
    let cols = cols.max(1);
    let rows = rows.max(1);
    let safe_w = avail_w.max(140.0);
    let label_w = if safe_w < 300.0 { 22.0 } else { 28.0 };
    let top_header_h = 16.0;
    let gap = if safe_w < 320.0 { 2.0 } else { 3.0 };
    let grid_budget = (safe_w - label_w - 4.0).max(cols as f32 * 4.0);
    let raw_cell = (grid_budget - gap * cols.saturating_sub(1) as f32) / cols as f32;
    let cell_size = raw_cell.floor().clamp(4.0, 15.0);
    let grid_w = cols as f32 * cell_size + cols.saturating_sub(1) as f32 * gap;
    let grid_h = rows as f32 * cell_size + rows.saturating_sub(1) as f32 * gap;
    HeatmapLayout {
        cols,
        rows,
        label_w,
        top_header_h,
        cell_size,
        gap,
        total_w: label_w + grid_w,
        total_h: top_header_h + grid_h,
    }
}

/// Render the top-level Insights screen (`Overview` | `Voice Profile` | `History`).
pub fn render_insights(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    insights_ui: &mut InsightsUiState,
    history_ui: &mut HistoryUiState,
    actions: &mut Vec<UiAction>,
) {
    let avail_w = ui.available_width();
    let compact = avail_w < COMPACT_BREAKPOINT;

    // Header: Unified editorial page title + 3 tabs + right-aligned Export PNG card button
    if !compact {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            widgets::page_title(ui, p, "Insights");
            ui.add_space(4.0);
            render_tab_strip(ui, p, insights_ui, actions);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if export_png_button(ui, p).clicked() {
                    actions.push(UiAction::InsightsExportCardPng);
                }
            });
        });
    } else {
        ui.horizontal(|ui| {
            widgets::page_title(ui, p, "Insights");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if export_png_button(ui, p).clicked() {
                    actions.push(UiAction::InsightsExportCardPng);
                }
            });
        });
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            render_tab_strip(ui, p, insights_ui, actions);
        });
    }

    if let Some(status) = insights_ui.export_status.clone() {
        ui.add_space(8.0);
        let mut dismiss = false;
        Frame::default()
            .fill(p.info_banner_fill())
            .stroke(Stroke::new(1.0_f32, blend(p.line_soft(), p.accent, 0.35)))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&status).size(12.2).color(p.fg));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (xr, xresp) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
                        widgets::draw_close_x(
                            ui.painter(),
                            xr,
                            if xresp.hovered() { p.fg } else { p.muted },
                        );
                        if xresp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Dismiss")
                            .clicked()
                        {
                            dismiss = true;
                        }
                    });
                });
            });
        if dismiss {
            insights_ui.export_status = None;
        }
    }

    ui.add_space(12.0);

    match insights_ui.tab {
        InsightsTab::Overview => render_overview_tab(ui, p, view, insights_ui),
        InsightsTab::VoiceProfile => render_voice_profile_tab(ui, p, view, insights_ui, actions),
        InsightsTab::History => {
            crate::ui::meetings_history::render_history(ui, p, view, history_ui, actions);
        }
    }
}

fn render_tab_strip(
    ui: &mut Ui,
    p: &Palette,
    insights_ui: &mut InsightsUiState,
    actions: &mut Vec<UiAction>,
) {
    Frame::default()
        .fill(p.surface2)
        .stroke(Stroke::new(1.0_f32, p.line_soft()))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                for tab in InsightsTab::ALL {
                    let active = insights_ui.tab == tab;
                    let fill = if active { p.surface } else { Color32::TRANSPARENT };
                    let stroke = if active {
                        Stroke::new(1.0_f32, blend(p.line, p.accent, 0.55))
                    } else {
                        Stroke::NONE
                    };
                    let txt = if active {
                        RichText::new(tab.label()).size(12.5).strong().color(p.fg)
                    } else {
                        RichText::new(tab.label()).size(12.5).color(p.muted)
                    };
                    let btn = egui::Button::new(txt)
                        .fill(fill)
                        .stroke(stroke)
                        .corner_radius(CornerRadius::same(6))
                        .min_size(vec2(64.0, 26.0));
                    if ui
                        .add(btn)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        insights_ui.tab = tab;
                        actions.push(UiAction::GoInsightsTab(tab));
                    }
                }
            });
        });
}

fn export_png_button(ui: &mut Ui, p: &Palette) -> Response {
    widgets::secondary_btn(ui, p, "Export PNG card", true)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Save a local 800x450 Classic Blueprint share card PNG")
}

// ---------------------------------------------------------------------------
// Overview ("Your usage") Tab
// ---------------------------------------------------------------------------

fn render_overview_tab(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    insights_ui: &mut InsightsUiState,
) {
    let rep = view.insights_report;
    let avail_w = ui.available_width();
    let compact = avail_w < COMPACT_BREAKPOINT;

    // 1. Top KPI Card Row (3 columns wide, stacked vertically when < 560px)
    let kpi_start_top = ui.cursor().min;
    if !compact {
        let gap = 10.0_f32;
        let col_w = ((avail_w - gap * 2.0) / 3.0).max(160.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.allocate_ui_with_layout(vec2(col_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(col_w);
                ui.set_max_width(col_w);
                render_wpm_gauge_card(ui, p, rep, true);
            });
            ui.allocate_ui_with_layout(vec2(col_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(col_w);
                ui.set_max_width(col_w);
                render_fixes_card(ui, p, rep, true);
            });
            ui.allocate_ui_with_layout(vec2(col_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(col_w);
                ui.set_max_width(col_w);
                render_total_words_card(ui, p, rep, true);
            });
        });
    } else {
        render_wpm_gauge_card(ui, p, rep, false);
        ui.add_space(10.0);
        render_fixes_card(ui, p, rep, false);
        ui.add_space(10.0);
        render_total_words_card(ui, p, rep, false);
    }
    let kpi_bottom = ui.cursor().min.y;
    let overview_rect = Rect::from_min_max(
        kpi_start_top,
        pos2(kpi_start_top.x + avail_w, kpi_bottom.max(kpi_start_top.y + 40.0)),
    );
    register_tour_anchor_rect(ui, view, "insights.overview", overview_rect);

    ui.add_space(12.0);

    // 2. Lower 2-column row: Desktop Usage (left) + Daily Streak & 16-Week Heatmap (right)
    if !compact {
        let gap = 12.0_f32;
        let left_w = ((avail_w - gap) * 0.45).max(210.0);
        let right_w = (avail_w - gap - left_w).max(240.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.allocate_ui_with_layout(vec2(left_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(left_w);
                ui.set_max_width(left_w);
                render_desktop_usage_card(ui, p, rep);
            });
            ui.allocate_ui_with_layout(vec2(right_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(right_w);
                ui.set_max_width(right_w);
                render_streak_heatmap_card(ui, p, rep, insights_ui);
            });
        });
    } else {
        render_desktop_usage_card(ui, p, rep);
        ui.add_space(10.0);
        render_streak_heatmap_card(ui, p, rep, insights_ui);
    }

    ui.add_space(12.0);

    // 3. Across your Meetings summary card
    render_meetings_summary_card(ui, p, rep, compact);
}

fn render_wpm_gauge_card(ui: &mut Ui, p: &Palette, rep: &InsightsSnapshot, row_mode: bool) {
    widgets::elevated_card(ui, p, false, Margin::symmetric(14, 12), |ui| {
        if row_mode {
            ui.set_min_height(126.0);
        }
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("SPEAKING PACE")
                    .font(FontId::new(10.8, FontFamily::Name("semibold".into())))
                    .color(p.muted),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                widgets::badge(ui, p, rep.wpm_tier.label(), Some(p.accent));
            });
        });
        ui.add_space(4.0);

        let gauge_w = ui.available_width().min(190.0).max(120.0);
        let gauge_h = (gauge_w * 0.50).clamp(64.0, 86.0);
        ui.vertical_centered(|ui| {
            let (rect, resp) = ui.allocate_exact_size(vec2(gauge_w, gauge_h), Sense::hover());
            paint_wpm_arc_gauge(ui.painter(), rect, p, rep.avg_wpm);
            resp.on_hover_text(rep.wpm_tier.description());
        });

        ui.add_space(4.0);
        let pct_line = match rep.personal_wpm_percentile {
            _ if rep.total_dictations == 0 => "Dictate to measure speaking pace".to_owned(),
            _ if rep.total_dictations < 5 => {
                format!("{} of 5 sessions to unlock pace rank", rep.total_dictations)
            }
            Some(pct) => format!("Faster than {pct}% of your sessions"),
            None => "5+ sessions unlock personal pace rank".to_owned(),
        };
        ui.vertical_centered(|ui| {
            ui.add(
                Label::new(RichText::new(pct_line).size(11.8).color(p.muted)).wrap(),
            );
        });
    });
}

fn paint_wpm_arc_gauge(painter: &egui::Painter, rect: Rect, p: &Palette, wpm: f32) {
    let frac = wpm_arc_fraction(wpm);
    let stroke_w = 10.0_f32;
    let radius = ((rect.width() * 0.5) - stroke_w).min(rect.height() - stroke_w * 1.4).max(28.0);
    let center = pos2(rect.center().x, rect.bottom() - stroke_w * 0.9);

    let arc_pts = |start_rad: f32, end_rad: f32, steps: usize| -> Vec<Pos2> {
        (0..=steps)
            .map(|i| {
                let t = i as f32 / steps.max(1) as f32;
                let a = start_rad + (end_rad - start_rad) * t;
                pos2(center.x + radius * a.cos(), center.y - radius * a.sin())
            })
            .collect()
    };

    // Background track (full 180 deg semicircle from PI -> 0)
    let track_pts = arc_pts(PI, 0.0, 42);
    let track_col = p.surface2;
    painter.add(Shape::line(track_pts.clone(), Stroke::new(stroke_w, track_col)));
    if let (Some(&s), Some(&e)) = (track_pts.first(), track_pts.last()) {
        painter.circle_filled(s, stroke_w * 0.5, track_col);
        painter.circle_filled(e, stroke_w * 0.5, track_col);
    }

    // Subtle blueprint graduation ticks at 25%, 50%, 75%
    let tick_st = Stroke::new(1.0_f32, p.line_soft());
    for q in [0.25_f32, 0.5, 0.75] {
        let a = PI * (1.0 - q);
        let p0 = pos2(
            center.x + (radius - stroke_w * 0.65) * a.cos(),
            center.y - (radius - stroke_w * 0.65) * a.sin(),
        );
        let p1 = pos2(
            center.x + (radius - stroke_w * 0.65 - 4.0) * a.cos(),
            center.y - (radius - stroke_w * 0.65 - 4.0) * a.sin(),
        );
        painter.line_segment([p0, p1], tick_st);
    }

    // Active filled value arc
    if frac > 0.005 {
        let end_rad = PI * (1.0 - frac);
        let steps = ((frac * 44.0).ceil() as usize).max(6);
        let active_pts = arc_pts(PI, end_rad, steps);
        painter.add(Shape::line(active_pts.clone(), Stroke::new(stroke_w, p.accent)));
        if let (Some(&s), Some(&e)) = (active_pts.first(), active_pts.last()) {
            painter.circle_filled(s, stroke_w * 0.5, p.accent);
            painter.circle_filled(e, stroke_w * 0.5, p.accent);
            // Crisp glowing cap pip at needle tip
            painter.circle_filled(e, 2.5, p.accent_fg);
        }
    }

    // Centered numeric WPM readout inside the arch
    let wpm_str = if wpm.is_finite() && wpm >= 0.5 {
        format!("{}", wpm.round() as u32)
    } else {
        "--".to_owned()
    };
    painter.text(
        pos2(center.x, center.y - radius * 0.36),
        Align2::CENTER_CENTER,
        wpm_str,
        FontId::new(22.0, FontFamily::Name("semibold".into())),
        p.fg,
    );
    painter.text(
        pos2(center.x, center.y - radius * 0.08),
        Align2::CENTER_CENTER,
        "WPM",
        FontId::new(10.5, FontFamily::Name("semibold".into())),
        p.muted,
    );
}

fn render_fixes_card(ui: &mut Ui, p: &Palette, rep: &InsightsSnapshot, row_mode: bool) {
    let total_fixes = rep.words_corrected.max(rep.dictionary_fixes);
    let speech_fixes = total_fixes.saturating_sub(rep.dictionary_fixes);

    widgets::elevated_card(ui, p, false, Margin::symmetric(14, 12), |ui| {
        if row_mode {
            ui.set_min_height(126.0);
        }
        ui.label(
            RichText::new("FIXES MADE BY DRAFTR")
                .font(FontId::new(10.8, FontFamily::Name("semibold".into())))
                .color(p.muted),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new(format_u64_commas(total_fixes))
                .font(FontId::new(widgets::type_scale::DISPLAY, FontFamily::Name("semibold".into())))
                .color(p.fg),
        );
        ui.add_space(5.0);
        widgets::hline_soft(ui, p);
        ui.add_space(5.0);

        render_metric_breakdown_row(
            ui,
            p,
            p.accent,
            "Words corrected",
            "Fillers & self-corrections",
            speech_fixes,
        );
        ui.add_space(5.0);
        render_metric_breakdown_row(
            ui,
            p,
            p.green,
            "Dictionary & snippet fixes",
            "Custom spellings & expansions",
            rep.dictionary_fixes,
        );
    });
}

fn render_metric_breakdown_row(
    ui: &mut Ui,
    p: &Palette,
    dot_col: Color32,
    label: &str,
    hint: &str,
    value: u64,
) {
    ui.horizontal(|ui| {
        let (dot_r, _) = ui.allocate_exact_size(vec2(10.0, 14.0), Sense::hover());
        ui.painter().circle_filled(dot_r.center(), 3.2, dot_col);
        ui.label(RichText::new(label).size(12.4).color(p.fg))
            .on_hover_text(hint);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(format_u64_commas(value))
                    .font(FontId::monospace(12.2))
                    .strong()
                    .color(p.muted),
            );
        });
    });
}

fn render_total_words_card(ui: &mut Ui, p: &Palette, rep: &InsightsSnapshot, row_mode: bool) {
    widgets::elevated_card(ui, p, false, Margin::symmetric(14, 12), |ui| {
        if row_mode {
            ui.set_min_height(126.0);
        }
        ui.label(
            RichText::new("TOTAL WORDS DICTATED")
                .font(FontId::new(10.8, FontFamily::Name("semibold".into())))
                .color(p.muted),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new(format_u64_commas(rep.total_words))
                .font(FontId::new(widgets::type_scale::DISPLAY, FontFamily::Name("semibold".into())))
                .color(p.fg),
        );
        ui.add_space(5.0);
        widgets::hline_soft(ui, p);
        ui.add_space(5.0);

        ui.horizontal_wrapped(|ui| {
            let saved_lbl = format!("{} saved", format_minutes_human(rep.time_saved_minutes));
            widgets::badge(ui, p, &saved_lbl, Some(p.green));
            ui.label(RichText::new("vs. 40 WPM typing").size(11.8).color(p.muted));
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!(
                    "{} dictations",
                    format_u64_commas(rep.total_dictations)
                ))
                .size(12.2)
                .color(p.fg),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!(
                        "{} active {} (30d)",
                        rep.active_days_last_30,
                        if rep.active_days_last_30 == 1 { "day" } else { "days" }
                    ))
                    .size(11.6)
                    .color(p.faint),
                );
            });
        });
    });
}

fn render_desktop_usage_card(ui: &mut Ui, p: &Palette, rep: &InsightsSnapshot) {
    widgets::elevated_card(ui, p, false, Margin::symmetric(14, 12), |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Desktop usage").size(14.5).strong().color(p.fg));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                widgets::badge(
                    ui,
                    p,
                    &format!("TOTAL APPS USED  {}", rep.total_apps_used),
                    None,
                );
            });
        });
        ui.add_space(8.0);

        // Build full 7-category list ordered by word volume descending, keeping all 7 labels visible.
        let mut by_cat: HashMap<AppCategory, (u64, u64, f32)> = HashMap::new();
        for c in &rep.app_categories {
            by_cat.insert(c.category, (c.words, c.dictations, c.share_pct));
        }
        let mut rows: Vec<(AppCategory, u64, u64, f32)> = AppCategory::ALL
            .iter()
            .map(|&cat| {
                let (w, d, pct) = by_cat.get(&cat).copied().unwrap_or((0, 0, 0.0));
                (cat, w, d, pct)
            })
            .collect();
        rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

        let max_pct = rows
            .iter()
            .map(|r| r.3)
            .fold(0.0_f32, f32::max)
            .max(1.0);

        for (idx, (cat, words, dicts, share_pct)) in rows.into_iter().enumerate() {
            if idx > 0 {
                ui.add_space(7.0);
            }
            let pct_rounded = share_pct.clamp(0.0, 100.0).round() as u32;
            let bar_col = p.folder_dot((idx % 5) as u8);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(cat.label())
                        .size(12.5)
                        .color(if words > 0 { p.fg } else { p.muted }),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format_u64_commas(words))
                            .font(FontId::monospace(11.5))
                            .color(p.faint),
                    )
                    .on_hover_text(format!("{dicts} dictations"));
                    widgets::badge(
                        ui,
                        p,
                        &format!("{pct_rounded}%"),
                        if words > 0 { Some(bar_col) } else { None },
                    );
                });
            });
            ui.add_space(3.0);
            let bar_w = ui.available_width().max(40.0);
            let (bar_rect, bar_resp) = ui.allocate_exact_size(vec2(bar_w, 6.0), Sense::hover());
            let painter = ui.painter();
            painter.rect_filled(bar_rect, CornerRadius::same(3), p.surface2);
            if words > 0 {
                let frac = (share_pct / max_pct).clamp(0.03, 1.0);
                let fill_rect = Rect::from_min_size(
                    bar_rect.min,
                    vec2((bar_rect.width() * frac).max(4.0), bar_rect.height()),
                );
                painter.rect_filled(fill_rect, CornerRadius::same(3), bar_col);
            }
            bar_resp.on_hover_text(format!(
                "{}: {} words ({:.1}%, {} dictations)",
                cat.label(),
                format_u64_commas(words),
                share_pct,
                dicts
            ));
        }
    });
}

fn render_streak_heatmap_card(
    ui: &mut Ui,
    p: &Palette,
    rep: &InsightsSnapshot,
    insights_ui: &mut InsightsUiState,
) {
    widgets::elevated_card(ui, p, false, Margin::symmetric(14, 12), |ui| {
        let streak_lbl = if rep.current_streak_days == 1 {
            "1 day streak".to_owned()
        } else {
            format!("{} day streak", rep.current_streak_days)
        };
        let longest_lbl = format!(
            "LONGEST STREAK: {} {}",
            rep.longest_streak_days,
            if rep.longest_streak_days == 1 { "DAY" } else { "DAYS" }
        );

        if ui.available_width() >= 340.0 {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(&streak_lbl)
                        .size(14.5)
                        .strong()
                        .color(if rep.current_streak_days > 0 { p.accent } else { p.fg }),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(&longest_lbl)
                            .font(FontId::new(10.5, FontFamily::Name("semibold".into())))
                            .color(p.muted),
                    );
                });
            });
        } else {
            ui.label(
                RichText::new(&streak_lbl)
                    .size(14.5)
                    .strong()
                    .color(if rep.current_streak_days > 0 { p.accent } else { p.fg }),
            );
            ui.label(
                RichText::new(&longest_lbl)
                    .font(FontId::new(10.5, FontFamily::Name("semibold".into())))
                    .color(p.muted),
            );
        }

        ui.add_space(10.0);

        let cells = &rep.heatmap_16w;
        let first_weekday = cells
            .first()
            .and_then(|c| weekday_from_ymd(&c.date))
            .unwrap_or(0) as usize;
        let total_slots = if cells.is_empty() {
            16 * 7
        } else {
            first_weekday + cells.len()
        };
        let cols = total_slots.div_ceil(7).max(16);
        let layout = compute_heatmap_layout(ui.available_width(), cols, 7);

        let (grid_rect, _) =
            ui.allocate_exact_size(vec2(layout.total_w, layout.total_h), Sense::hover());

        // Weekday labels on the left (Sun, Tue, Thu, Sat to keep crisp vertical rhythm)
        let day_labels = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        for (row, lbl) in day_labels.iter().enumerate() {
            if row % 2 == 0 {
                let cy = grid_rect.top()
                    + layout.top_header_h
                    + row as f32 * (layout.cell_size + layout.gap)
                    + layout.cell_size * 0.5;
                ui.painter().text(
                    pos2(grid_rect.left(), cy),
                    Align2::LEFT_CENTER,
                    *lbl,
                    FontId::proportional(10.5),
                    p.faint,
                );
            }
        }

        // Month labels along the top
        let mut last_month: Option<u32> = None;
        let mut last_label_x = f32::NEG_INFINITY;
        for col in 0..layout.cols {
            let col_start_slot = col * 7;
            let sample_cell = (0..7).find_map(|r| {
                let slot = col_start_slot + r;
                slot.checked_sub(first_weekday).and_then(|i| cells.get(i))
            });
            if let Some(cell) = sample_cell {
                if let Some((_, m, _)) = parse_ymd(&cell.date) {
                    if last_month != Some(m) {
                        let x = grid_rect.left()
                            + layout.label_w
                            + col as f32 * (layout.cell_size + layout.gap);
                        if x >= last_label_x + 26.0 {
                            if let Some(mon) = month_short(m) {
                                ui.painter().text(
                                    pos2(x, grid_rect.top() + 6.0),
                                    Align2::LEFT_CENTER,
                                    mon,
                                    FontId::proportional(10.5),
                                    p.faint,
                                );
                                last_label_x = x;
                            }
                        }
                        last_month = Some(m);
                    }
                }
            }
        }

        // Paint interactive 7xN rounded heatmap cells
        let cell_radius = (layout.cell_size * 0.25).round().clamp(2.0, 4.0) as u8;
        let mut clicked_date: Option<String> = None;
        for (i, cell) in cells.iter().enumerate() {
            let slot = first_weekday + i;
            let col = slot / 7;
            let row = slot % 7;
            if col >= layout.cols || row >= layout.rows {
                continue;
            }
            let x = grid_rect.left()
                + layout.label_w
                + col as f32 * (layout.cell_size + layout.gap);
            let y = grid_rect.top()
                + layout.top_header_h
                + row as f32 * (layout.cell_size + layout.gap);
            let cell_rect =
                Rect::from_min_size(pos2(x, y), vec2(layout.cell_size, layout.cell_size));
            let cid = ui.make_persistent_id(("heatmap_cell", i));
            let resp = ui.interact(cell_rect, cid, Sense::click());
            let is_selected = insights_ui.selected_day.as_deref() == Some(cell.date.as_str());
            let is_today = i + 1 == cells.len();
            let fill = p.heatmap_color(cell.level);
            if is_today {
                if cell.level > 0 && layout.cell_size >= 10.0 {
                    let inner_r = cell_radius.saturating_sub(1).max(1);
                    ui.painter().rect_filled(
                        cell_rect.shrink(2.5),
                        CornerRadius::same(inner_r),
                        fill,
                    );
                } else {
                    ui.painter()
                        .rect_filled(cell_rect, CornerRadius::same(cell_radius), fill);
                }
                ui.painter().rect_stroke(
                    cell_rect,
                    CornerRadius::same(cell_radius),
                    Stroke::new(1.5_f32, p.heatmap_today_ring()),
                    StrokeKind::Inside,
                );
                if is_selected || resp.hovered() {
                    ui.painter().rect_stroke(
                        cell_rect.expand(0.5),
                        CornerRadius::same(cell_radius),
                        Stroke::new(1.25_f32, p.accent),
                        StrokeKind::Outside,
                    );
                }
            } else {
                ui.painter()
                    .rect_filled(cell_rect, CornerRadius::same(cell_radius), fill);
                if is_selected || resp.hovered() {
                    ui.painter().rect_stroke(
                        cell_rect,
                        CornerRadius::same(cell_radius),
                        Stroke::new(1.5_f32, if is_selected { p.fg } else { p.accent }),
                        StrokeKind::Outside,
                    );
                }
            }
            let tip = format_heatmap_tooltip(cell, is_today);
            let resp = resp
                .on_hover_text(tip)
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if resp.clicked() {
                clicked_date = Some(cell.date.clone());
            }
        }

        // Subtle hollow placeholders for remaining upcoming days of the current week
        // so all 7 rows stay aligned across both left and right edges.
        if !cells.is_empty() {
            if let Some((y, m, d)) = cells.last().and_then(|c| parse_ymd(&c.date)) {
                let today_days = crate::insights::days_from_civil(y, m, d);
                let total_grid_slots = layout.cols * layout.rows;
                let end_slot = first_weekday + cells.len();
                for (offset, slot) in (end_slot..total_grid_slots).enumerate() {
                    let col = slot / 7;
                    let row = slot % 7;
                    let x = grid_rect.left()
                        + layout.label_w
                        + col as f32 * (layout.cell_size + layout.gap);
                    let y_pos = grid_rect.top()
                        + layout.top_header_h
                        + row as f32 * (layout.cell_size + layout.gap);
                    let cell_rect =
                        Rect::from_min_size(pos2(x, y_pos), vec2(layout.cell_size, layout.cell_size));
                    ui.painter().rect_stroke(
                        cell_rect,
                        CornerRadius::same(cell_radius),
                        Stroke::new(1.0_f32, p.heatmap_future_stroke()),
                        StrokeKind::Inside,
                    );
                    let future_date =
                        crate::insights::format_civil_date(today_days + offset as i64 + 1);
                    let fid = ui.make_persistent_id(("heatmap_future_cell", slot));
                    ui.interact(cell_rect, fid, Sense::hover())
                        .on_hover_text(format!("{future_date} - Upcoming"));
                }
            }
        }

        // Empty-cell placeholders if heatmap_16w wasn't populated yet
        if cells.is_empty() {
            for col in 0..layout.cols {
                for row in 0..layout.rows {
                    let x = grid_rect.left()
                        + layout.label_w
                        + col as f32 * (layout.cell_size + layout.gap);
                    let y = grid_rect.top()
                        + layout.top_header_h
                        + row as f32 * (layout.cell_size + layout.gap);
                    let r = Rect::from_min_size(pos2(x, y), vec2(layout.cell_size, layout.cell_size));
                    ui.painter()
                        .rect_filled(r, CornerRadius::same(cell_radius), p.heatmap_color(0));
                }
            }
        }

        if let Some(date) = clicked_date {
            if insights_ui.selected_day.as_deref() == Some(date.as_str()) {
                insights_ui.selected_day = None;
            } else {
                insights_ui.selected_day = Some(date);
            }
        }

        ui.add_space(8.0);
        // Legend row (`Less [5 Painter swatches] More`) + selected day summary
        ui.horizontal_wrapped(|ui| {
            if let Some(sel) = insights_ui.selected_day.as_deref() {
                if let Some(cell) = cells.iter().find(|c| c.date == sel) {
                    let is_today = cells.last().map(|c| c.date.as_str()) == Some(sel);
                    ui.label(
                        RichText::new(format_heatmap_tooltip(cell, is_today))
                            .size(11.5)
                            .color(p.fg),
                    );
                }
            } else {
                ui.label(
                    RichText::new("Last 16 weeks")
                        .size(11.2)
                        .color(p.faint),
                );
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(RichText::new("More").size(10.8).color(p.faint));
                for lvl in (0u8..=4).rev() {
                    let (sw_r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                    ui.painter()
                        .rect_filled(sw_r, CornerRadius::same(2), p.heatmap_color(lvl));
                }
                ui.label(RichText::new("Less").size(10.8).color(p.faint));
            });
        });
    });
}

fn render_meetings_summary_card(
    ui: &mut Ui,
    p: &Palette,
    rep: &InsightsSnapshot,
    compact: bool,
) {
    let avg_mins = if rep.meeting_count > 0 {
        rep.meeting_minutes / rep.meeting_count as f64
    } else {
        0.0
    };

    widgets::elevated_card(ui, p, false, Margin::symmetric(14, 12), |ui| {
        ui.horizontal(|ui| {
            let (ir, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
            widgets::draw_icon(ui.painter(), ir, Icon::Meetings, p.accent);
            ui.label(
                RichText::new("Across your meetings")
                    .size(14.5)
                    .strong()
                    .color(p.fg),
            );
        });
        ui.add_space(10.0);

        let metrics = [
            ("MEETINGS RECORDED", format_u64_commas(rep.meeting_count)),
            ("TOTAL DURATION", format_minutes_human(rep.meeting_minutes)),
            ("AVERAGE LENGTH", format_minutes_human(avg_mins)),
        ];

        if !compact {
            let gap = 10.0_f32;
            let col_w = ((ui.available_width() - gap * 2.0) / 3.0).max(110.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (lbl, val) in &metrics {
                    ui.allocate_ui_with_layout(
                        vec2(col_w, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(col_w);
                            render_meeting_metric_tile(ui, p, lbl, val);
                        },
                    );
                }
            });
        } else {
            for (i, (lbl, val)) in metrics.iter().enumerate() {
                if i > 0 {
                    ui.add_space(6.0);
                }
                render_meeting_metric_tile(ui, p, lbl, val);
            }
        }
    });
}

fn render_meeting_metric_tile(ui: &mut Ui, p: &Palette, label: &str, value: &str) {
    Frame::default()
        .fill(p.bg)
        .stroke(Stroke::new(1.0_f32, p.line_soft()))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(label)
                    .font(FontId::new(10.2, FontFamily::Name("semibold".into())))
                    .color(p.muted),
            );
            ui.add_space(2.0);
            ui.label(
                RichText::new(value)
                    .font(FontId::new(18.5, FontFamily::Name("semibold".into())))
                    .color(p.fg),
            );
        });
}

// ---------------------------------------------------------------------------
// Voice Profile ("Your voice") Tab
// ---------------------------------------------------------------------------

fn render_voice_profile_tab(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    insights_ui: &mut InsightsUiState,
    actions: &mut Vec<UiAction>,
) {
    let profile = view.voice_profile;
    let cache = view.voice_profile_cache;
    let avail_w = ui.available_width();
    let compact = avail_w < COMPACT_BREAKPOINT;

    // 1. Milestone Progress Bar + Generate / Refresh Narrative Button
    let milestone_rect = widgets::elevated_card(ui, p, false, Margin::symmetric(14, 12), |ui| {
        let m = &profile.milestone;
        let progress_txt = if m.completed_all {
            format!(
                "{} words — All milestones unlocked",
                format_u64_commas(m.current_words)
            )
        } else {
            format!(
                "{} / {} words toward next milestone",
                format_u64_commas(m.current_words),
                format_u64_commas(m.next_milestone)
            )
        };
        let btn_lbl = if insights_ui.generating_narrative {
            "Generating narrative…"
        } else if cache.narrative.trim().is_empty() {
            "Generate Narrative"
        } else {
            "Refresh Narrative"
        };

        if !compact {
            ui.horizontal(|ui| {
                widgets::badge(ui, p, &m.tier_label, Some(p.accent));
                ui.label(RichText::new(&progress_txt).size(12.8).color(p.fg));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if insights_ui.generating_narrative {
                        ui.add(egui::Spinner::new().size(14.0).color(p.accent));
                    }
                    if widgets::secondary_btn(ui, p, btn_lbl, !insights_ui.generating_narrative)
                        .clicked()
                    {
                        actions.push(UiAction::VoiceProfileGenerateNarrative);
                    }
                });
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                widgets::badge(ui, p, &m.tier_label, Some(p.accent));
                ui.label(RichText::new(&progress_txt).size(12.5).color(p.fg));
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if insights_ui.generating_narrative {
                    ui.add(egui::Spinner::new().size(14.0).color(p.accent));
                }
                if widgets::secondary_btn(ui, p, btn_lbl, !insights_ui.generating_narrative).clicked()
                {
                    actions.push(UiAction::VoiceProfileGenerateNarrative);
                }
            });
        }

        ui.add_space(10.0);
        paint_milestone_bar(ui, p, m.current_words, m.progress);

        if let Some(err) = insights_ui.narrative_error.as_deref() {
            ui.add_space(6.0);
            ui.add(Label::new(RichText::new(err).size(12.0).color(p.rec)).wrap());
        }
    });
    register_tour_anchor_rect(ui, view, "insights.voice", milestone_rect);

    ui.add_space(12.0);

    // 2. Voice Archetype Hero Card
    widgets::machined_bezel_frame(
        ui,
        p,
        false,
        true,
        Margin::symmetric(16, 14),
        |ui| {
            let show_side_badge = ui.available_width() >= 420.0;
            if show_side_badge {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    let (badge_rect, _) = ui.allocate_exact_size(vec2(64.0, 64.0), Sense::hover());
                    paint_archetype_emblem(ui.painter(), badge_rect, p, profile.archetype);

                    let text_w = ui.available_width().max(180.0);
                    ui.allocate_ui_with_layout(
                        vec2(text_w, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(text_w);
                            render_archetype_body(ui, p, profile, cache);
                        },
                    );
                });
            } else {
                ui.horizontal(|ui| {
                    let (badge_rect, _) = ui.allocate_exact_size(vec2(48.0, 48.0), Sense::hover());
                    paint_archetype_emblem(ui.painter(), badge_rect, p, profile.archetype);
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("VOICE ARCHETYPE")
                                .font(FontId::new(10.5, FontFamily::Name("semibold".into())))
                                .color(p.muted),
                        );
                        ui.label(
                            RichText::new(profile.archetype.label())
                                .font(widgets::serif_font(ui, 21.0))
                                .color(p.fg),
                        );
                    });
                });
                ui.add_space(8.0);
                render_archetype_narrative_and_evidence(ui, p, profile, cache);
            }
        },
    );

    ui.add_space(12.0);

    // 3. 2-Column Detail Grid (Left: Catchphrase / Most used / Most corrected; Right: Peak time & place + 24h histogram)
    if !compact {
        let gap = 12.0_f32;
        let left_w = ((avail_w - gap) * 0.48).max(200.0);
        let right_w = (avail_w - gap - left_w).max(220.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.allocate_ui_with_layout(vec2(left_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(left_w);
                ui.set_max_width(left_w);
                render_voice_words_column(ui, p, profile);
            });
            ui.allocate_ui_with_layout(vec2(right_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(right_w);
                ui.set_max_width(right_w);
                render_peak_rhythm_card(ui, p, profile);
            });
        });
    } else {
        render_voice_words_column(ui, p, profile);
        ui.add_space(10.0);
        render_peak_rhythm_card(ui, p, profile);
    }
}

fn render_archetype_body(
    ui: &mut Ui,
    p: &Palette,
    profile: &VoiceProfile,
    cache: &crate::voice_profile::VoiceProfileCache,
) {
    ui.label(
        RichText::new("VOICE ARCHETYPE")
            .font(FontId::new(10.5, FontFamily::Name("semibold".into())))
            .color(p.muted),
    );
    ui.add_space(2.0);
    ui.label(
        RichText::new(profile.archetype.label())
            .font(widgets::serif_font(ui, 24.0))
            .color(p.fg),
    );
    ui.add_space(6.0);
    render_archetype_narrative_and_evidence(ui, p, profile, cache);
}

fn render_archetype_narrative_and_evidence(
    ui: &mut Ui,
    p: &Palette,
    profile: &VoiceProfile,
    cache: &crate::voice_profile::VoiceProfileCache,
) {
    let has_ai = !cache.narrative.trim().is_empty();
    let narrative_text = if has_ai {
        cache.narrative.trim()
    } else {
        profile.archetype.tagline()
    };
    ui.add(
        Label::new(
            RichText::new(narrative_text)
                .size(13.8)
                .line_height(Some(20.5))
                .color(p.fg),
        )
        .wrap()
        .selectable(true),
    );
    if has_ai && !cache.model_used.trim().is_empty() {
        ui.add_space(4.0);
        ui.label(
            RichText::new(format!("Generated locally with {}", cache.model_used.trim()))
                .size(11.2)
                .color(p.faint),
        );
    }
    if !profile.evidence.is_empty() {
        ui.add_space(10.0);
        for bullet in &profile.evidence {
            ui.horizontal_top(|ui| {
                let (dot_r, _) = ui.allocate_exact_size(vec2(10.0, 16.0), Sense::hover());
                ui.painter().circle_filled(dot_r.center(), 2.8, p.accent);
                ui.add(
                    Label::new(RichText::new(bullet).size(12.6).color(p.muted)).wrap(),
                );
            });
        }
    }
}

fn paint_milestone_bar(ui: &mut Ui, p: &Palette, current_words: u64, progress: f32) {
    let bar_w = ui.available_width().max(80.0);
    let (rect, _) = ui.allocate_exact_size(vec2(bar_w, 8.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(4), p.surface2);
    let clamped = progress.clamp(0.0, 1.0);
    if clamped > 0.0 {
        let fill_r = Rect::from_min_size(
            rect.min,
            vec2((rect.width() * clamped).max(6.0), rect.height()),
        );
        painter.rect_filled(fill_r, CornerRadius::same(4), p.accent);
    }

    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
        for &target in &VOICE_MILESTONES {
            let reached = current_words >= target;
            let lbl = format_milestone_short(target);
            widgets::badge(
                ui,
                p,
                &lbl,
                if reached { Some(p.green) } else { None },
            );
        }
    });
}

fn paint_archetype_emblem(
    painter: &egui::Painter,
    rect: Rect,
    p: &Palette,
    archetype: VoiceArchetype,
) {
    let bg = blend(p.surface, p.accent, if p.dark { 0.14 } else { 0.10 });
    let border = blend(p.line_soft(), p.accent, 0.55);
    painter.rect_filled(rect, CornerRadius::same(12), bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(12),
        Stroke::new(1.2_f32, border),
        StrokeKind::Inside,
    );

    // Delicate inner blueprint crosshair lines
    let guide = Stroke::new(0.75_f32, blend(bg, p.accent, 0.25));
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.34;
    painter.line_segment([pos2(rect.left() + 6.0, c.y), pos2(rect.right() - 6.0, c.y)], guide);
    painter.line_segment([pos2(c.x, rect.top() + 6.0), pos2(c.x, rect.bottom() - 6.0)], guide);

    let st = Stroke::new(1.7_f32, p.accent);
    let accent2 = Stroke::new(1.3_f32, p.fg);
    match archetype {
        VoiceArchetype::BlueprintArchitect => {
            // Compass / drafted square + diagonal
            let sq = Rect::from_center_size(c, vec2(r * 1.5, r * 1.5));
            painter.rect_stroke(sq, CornerRadius::same(2), st, StrokeKind::Middle);
            painter.circle_stroke(c, r * 0.55, accent2);
            painter.line_segment([sq.left_bottom(), sq.right_top()], accent2);
        }
        VoiceArchetype::ClarificationSeeker => {
            // Reticle lens + beam
            painter.circle_stroke(pos2(c.x - 2.0, c.y - 2.0), r * 0.65, st);
            painter.circle_filled(pos2(c.x - 2.0, c.y - 2.0), 2.5, p.accent);
            painter.line_segment(
                [pos2(c.x + r * 0.32, c.y + r * 0.32), pos2(c.x + r * 0.92, c.y + r * 0.92)],
                accent2,
            );
        }
        VoiceArchetype::RapidSprinter => {
            // Crisp triple velocity chevrons
            for dx in [-r * 0.45, 0.0, r * 0.45] {
                painter.add(Shape::line(
                    vec![
                        pos2(c.x + dx - 3.5, c.y - r * 0.55),
                        pos2(c.x + dx + 3.5, c.y),
                        pos2(c.x + dx - 3.5, c.y + r * 0.55),
                    ],
                    if dx == 0.0 { accent2 } else { st },
                ));
            }
        }
        VoiceArchetype::DeepThinker => {
            // Concentric resonance circles
            painter.circle_stroke(c, r * 0.9, st);
            painter.circle_stroke(c, r * 0.55, accent2);
            painter.circle_filled(c, 3.0, p.accent);
        }
        VoiceArchetype::NightOwl => {
            // Geometric crescent arc + 4-point star
            let pts: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let a = -0.7 + (i as f32 / 16.0) * (PI * 1.35);
                    pos2(c.x - 2.0 + r * 0.72 * a.cos(), c.y + r * 0.72 * a.sin())
                })
                .collect();
            painter.add(Shape::line(pts, st));
            let sp = pos2(c.x + r * 0.45, c.y - r * 0.4);
            painter.line_segment([pos2(sp.x - 4.0, sp.y), pos2(sp.x + 4.0, sp.y)], accent2);
            painter.line_segment([pos2(sp.x, sp.y - 4.0), pos2(sp.x, sp.y + 4.0)], accent2);
        }
        VoiceArchetype::PrecisionEditor => {
            // Calibrated diamond + target ticks
            let pts = vec![
                pos2(c.x, c.y - r * 0.85),
                pos2(c.x + r * 0.85, c.y),
                pos2(c.x, c.y + r * 0.85),
                pos2(c.x - r * 0.85, c.y),
                pos2(c.x, c.y - r * 0.85),
            ];
            painter.add(Shape::line(pts, st));
            painter.circle_filled(c, 3.0, p.fg);
        }
        VoiceArchetype::CodeWhisperer => {
            // Angle brackets `< / >`
            painter.add(Shape::line(
                vec![
                    pos2(c.x - r * 0.35, c.y - r * 0.55),
                    pos2(c.x - r * 0.85, c.y),
                    pos2(c.x - r * 0.35, c.y + r * 0.55),
                ],
                st,
            ));
            painter.add(Shape::line(
                vec![
                    pos2(c.x + r * 0.35, c.y - r * 0.55),
                    pos2(c.x + r * 0.85, c.y),
                    pos2(c.x + r * 0.35, c.y + r * 0.55),
                ],
                st,
            ));
            painter.line_segment(
                [pos2(c.x + r * 0.14, c.y - r * 0.6), pos2(c.x - r * 0.14, c.y + r * 0.6)],
                accent2,
            );
        }
        VoiceArchetype::ExecutiveBrief => {
            // Three crisp structured horizontal bars with leading dots
            for (idx, dy) in [-r * 0.55, 0.0, r * 0.55].iter().enumerate() {
                let y = c.y + dy;
                painter.circle_filled(pos2(c.x - r * 0.72, y), 2.2, p.accent);
                let end_x = c.x + if idx == 1 { r * 0.8 } else { r * 0.55 };
                painter.line_segment(
                    [pos2(c.x - r * 0.35, y), pos2(end_x, y)],
                    if idx == 0 { st } else { accent2 },
                );
            }
        }
        VoiceArchetype::Storyteller => {
            // Open acoustic arcs radiating from center spine
            painter.line_segment([pos2(c.x, c.y - r * 0.7), pos2(c.x, c.y + r * 0.7)], accent2);
            for side in [-1.0_f32, 1.0] {
                let pts: Vec<Pos2> = (0..=10)
                    .map(|i| {
                        let t = i as f32 / 10.0;
                        let a = -1.0 + t * 2.0;
                        pos2(c.x + side * r * 0.75 * a.cos(), c.y + r * 0.75 * a.sin())
                    })
                    .collect();
                painter.add(Shape::line(pts, st));
            }
        }
        VoiceArchetype::Conversationalist => {
            // Balanced 5-bar voice waveform
            let heights = [0.4_f32, 0.75, 1.0, 0.68, 0.38];
            for (i, &h) in heights.iter().enumerate() {
                let x = c.x + (i as f32 - 2.0) * (r * 0.38);
                let hh = r * 0.8 * h;
                painter.line_segment(
                    [pos2(x, c.y - hh), pos2(x, c.y + hh)],
                    if i == 2 { accent2 } else { st },
                );
            }
        }
    }
}

fn render_voice_words_column(ui: &mut Ui, p: &Palette, profile: &VoiceProfile) {
    // 1. Catchphrase (serif italic display)
    widgets::elevated_card(ui, p, false, Margin::symmetric(14, 12), |ui| {
        ui.label(
            RichText::new("CATCHPHRASE")
                .font(FontId::new(10.5, FontFamily::Name("semibold".into())))
                .color(p.muted),
        );
        ui.add_space(6.0);
        if let Some((phrase, count)) = profile.catchphrases.first() {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!("\"{phrase}\""))
                        .font(widgets::serif_font(ui, 20.0))
                        .italics()
                        .color(p.fg),
                );
                widgets::badge(ui, p, &format!("{count}x"), Some(p.accent));
            });
            if profile.catchphrases.len() > 1 {
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                    for (ph, cnt) in profile.catchphrases.iter().skip(1).take(3) {
                        widgets::badge(ui, p, &format!("{ph} ({cnt}x)"), None);
                    }
                });
            }
        } else {
            ui.label(
                RichText::new("Dictate a few more times to surface recurring phrases.")
                    .size(12.5)
                    .italics()
                    .color(p.muted),
            );
        }
    });

    ui.add_space(10.0);

    // 2. Most used word
    widgets::elevated_card(ui, p, false, Margin::symmetric(14, 12), |ui| {
        ui.label(
            RichText::new("MOST USED WORD")
                .font(FontId::new(10.5, FontFamily::Name("semibold".into())))
                .color(p.muted),
        );
        ui.add_space(6.0);
        if let Some((word, count)) = profile.most_used_words.first() {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(word)
                        .font(FontId::new(21.0, FontFamily::Name("semibold".into())))
                        .color(p.fg),
                );
                widgets::badge(ui, p, &format!("{count} times"), Some(p.green));
            });
            if profile.most_used_words.len() > 1 {
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                    for (w, cnt) in profile.most_used_words.iter().skip(1).take(5) {
                        widgets::badge(ui, p, &format!("{w} ({cnt})"), None);
                    }
                });
            }
        } else {
            ui.label(
                RichText::new("No word frequency data yet.")
                    .size(12.5)
                    .italics()
                    .color(p.muted),
            );
        }
    });

    ui.add_space(10.0);

    // 3. Most corrected word
    widgets::elevated_card(ui, p, false, Margin::symmetric(14, 12), |ui| {
        ui.label(
            RichText::new("MOST CORRECTED WORD")
                .font(FontId::new(10.5, FontFamily::Name("semibold".into())))
                .color(p.muted),
        );
        ui.add_space(6.0);
        if let Some((pair, count)) = profile.most_corrected_words.first() {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(pair)
                        .font(FontId::new(17.5, FontFamily::Name("semibold".into())))
                        .color(p.fg),
                );
                widgets::badge(ui, p, &format!("{count}x"), Some(p.amber));
            });
            if profile.most_corrected_words.len() > 1 {
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                    for (item, cnt) in profile.most_corrected_words.iter().skip(1).take(4) {
                        widgets::badge(ui, p, &format!("{item} ({cnt}x)"), None);
                    }
                });
            }
        } else {
            ui.label(
                RichText::new("No cleanup or dictionary corrections recorded yet.")
                    .size(12.5)
                    .italics()
                    .color(p.muted),
            );
        }
    });
}

fn render_peak_rhythm_card(ui: &mut Ui, p: &Palette, profile: &VoiceProfile) {
    widgets::elevated_card(ui, p, false, Margin::symmetric(14, 12), |ui| {
        ui.label(
            RichText::new("YOUR PEAK TIME & PLACE")
                .font(FontId::new(10.5, FontFamily::Name("semibold".into())))
                .color(p.muted),
        );
        ui.add_space(6.0);
        ui.label(
            RichText::new(&profile.peak_label)
                .font(widgets::serif_font(ui, 22.0))
                .color(p.fg),
        );
        if let Some(app) = profile.peak_app.as_deref() {
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Top app:").size(12.2).color(p.muted));
                widgets::badge(ui, p, app, Some(p.accent));
            });
        }

        ui.add_space(12.0);
        ui.label(
            RichText::new("24-hour speaking activity")
                .size(12.2)
                .strong()
                .color(p.muted),
        );
        ui.add_space(6.0);

        let chart_w = ui.available_width().max(120.0);
        let chart_h = 112.0_f32;
        let (rect, _) = ui.allocate_exact_size(vec2(chart_w, chart_h), Sense::hover());
        paint_24h_histogram(ui, rect, p, &profile.hourly_histogram, profile.peak_hour);

        ui.add_space(12.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);
        ui.label(
            RichText::new("Weekly rhythm")
                .size(12.0)
                .strong()
                .color(p.muted),
        );
        ui.add_space(6.0);
        render_weekday_mini_bars(ui, p, &profile.weekday_histogram, profile.peak_weekday);
    });
}

fn paint_24h_histogram(
    ui: &mut Ui,
    rect: Rect,
    p: &Palette,
    hourly: &[u32; 24],
    peak_hour: Option<u8>,
) {
    let max_v = hourly.iter().copied().max().unwrap_or(0).max(1) as f32;
    let axis_h = 18.0_f32;
    let plot_h = (rect.height() - axis_h - 4.0).max(24.0);
    let baseline_y = rect.top() + plot_h + 2.0;

    ui.painter().line_segment(
        [pos2(rect.left(), baseline_y), pos2(rect.right(), baseline_y)],
        Stroke::new(1.0_f32, p.line_soft()),
    );

    let gap = 2.0_f32;
    let bar_w = ((rect.width() - gap * 23.0) / 24.0).max(2.0);
    for (h, &count) in hourly.iter().enumerate() {
        let x = rect.left() + h as f32 * (bar_w + gap);
        let frac = if count == 0 {
            0.0
        } else {
            (count as f32 / max_v).clamp(0.10, 1.0)
        };
        let bh = if count == 0 {
            3.0
        } else {
            (frac * (plot_h - 4.0)).max(5.0)
        };
        let bar_rect = Rect::from_min_max(pos2(x, baseline_y - bh), pos2(x + bar_w, baseline_y));
        let hit_rect = Rect::from_min_max(pos2(x, rect.top()), pos2(x + bar_w, baseline_y));
        let resp = ui.interact(hit_rect, ui.make_persistent_id(("voice_24h_bar", h)), Sense::hover());

        let is_peak = peak_hour == Some(h as u8) && count > 0;
        let fill = if count == 0 {
            p.surface2
        } else if is_peak || resp.hovered() {
            p.accent
        } else {
            p.heatmap_color(2)
        };
        ui.painter().rect_filled(
            bar_rect,
            CornerRadius { nw: 2, ne: 2, sw: 0, se: 0 },
            fill,
        );
        let lbl = crate::voice_profile::format_hour_12h(h as u8);
        let noun = if count == 1 { "dictation" } else { "dictations" };
        resp.on_hover_text(format!("{lbl}: {count} {noun}"));
    }

    // Key hour ticks along the axis
    for (h, lbl) in [(0usize, "12a"), (6, "6a"), (12, "12p"), (18, "6p"), (23, "11p")] {
        let x = rect.left() + h as f32 * (bar_w + gap) + bar_w * 0.5;
        let align = if h == 0 {
            Align2::LEFT_TOP
        } else if h == 23 {
            Align2::RIGHT_TOP
        } else {
            Align2::CENTER_TOP
        };
        let tx = if h == 0 {
            rect.left()
        } else if h == 23 {
            rect.right()
        } else {
            x
        };
        ui.painter().text(
            pos2(tx, baseline_y + 4.0),
            align,
            lbl,
            FontId::proportional(10.5),
            p.faint,
        );
    }
}

fn render_weekday_mini_bars(
    ui: &mut Ui,
    p: &Palette,
    weekdays: &[u32; 7],
    peak_weekday: Option<u8>,
) {
    let names = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    let max_v = weekdays.iter().copied().max().unwrap_or(0).max(1) as f32;
    let avail_w = ui.available_width().max(120.0);
    let gap = 6.0_f32;
    let col_w = ((avail_w - gap * 6.0) / 7.0).max(14.0);
    let (rect, _) = ui.allocate_exact_size(vec2(avail_w, 42.0), Sense::hover());
    let bar_base_y = rect.top() + 26.0;

    for (d, (&count, &name)) in weekdays.iter().zip(names.iter()).enumerate() {
        let x = rect.left() + d as f32 * (col_w + gap);
        let bh = if count == 0 {
            3.0
        } else {
            ((count as f32 / max_v) * 22.0).max(5.0)
        };
        let br = Rect::from_min_max(pos2(x, bar_base_y - bh), pos2(x + col_w, bar_base_y));
        let is_peak = peak_weekday == Some(d as u8) && count > 0;
        let col = if count == 0 {
            p.surface2
        } else if is_peak {
            p.accent
        } else {
            p.heatmap_color(2)
        };
        ui.painter().rect_filled(br, CornerRadius::same(2), col);
        ui.painter().text(
            pos2(x + col_w * 0.5, bar_base_y + 9.0),
            Align2::CENTER_CENTER,
            name,
            FontId::proportional(10.5),
            if is_peak { p.fg } else { p.faint },
        );
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn register_tour_anchor_rect(ui: &mut Ui, view: &UiView<'_>, anchor_id: &'static str, rect: Rect) {
    view.tour_registry.register(anchor_id, rect);
    if view.tour_registry.requested_reveal() == Some(anchor_id) {
        view.tour_registry.clear_reveal();
        ui.scroll_to_rect(rect, Some(Align::Center));
    }
}

fn format_heatmap_tooltip(cell: &HeatmapCell, is_today: bool) -> String {
    let w = format_u64_commas(cell.words);
    let d_lbl = if cell.dictations == 1 {
        "1 dictation".to_owned()
    } else {
        format!("{} dictations", cell.dictations)
    };
    let today_tag = if is_today { " (Today)" } else { "" };
    format!("{}{} - {w} words ({d_lbl})", cell.date, today_tag)
}

fn format_u64_commas(n: u64) -> String {
    let s = n.to_string();
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(b as char);
    }
    out
}

fn format_milestone_short(words: u64) -> String {
    if words >= 1_000 && words % 1_000 == 0 {
        format!("{}k", words / 1_000)
    } else {
        format_u64_commas(words)
    }
}

fn format_minutes_human(mins: f64) -> String {
    if !mins.is_finite() || mins <= 0.05 {
        return "0m".to_owned();
    }
    let total_mins = mins.round() as u64;
    if total_mins == 0 {
        let secs = (mins * 60.0).round().max(1.0) as u64;
        return format!("{secs}s");
    }
    if total_mins >= 60 {
        let h = total_mins / 60;
        let m = total_mins % 60;
        if m == 0 {
            format!("{h}h")
        } else {
            format!("{h}h {m}m")
        }
    } else {
        format!("{total_mins}m")
    }
}

use super::meetings_history::{month_short, parse_ymd};

fn weekday_from_ymd(date: &str) -> Option<u8> {
    let (y, m, d) = parse_ymd(date)?;
    let days = crate::insights::days_from_civil(y, m, d);
    Some(crate::insights::weekday_from_days(days))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::insights::{compute_insights, MeetingStats};
    use crate::storage::HistoryEntry;
    use crate::theme::ThemeId;
    use crate::voice_profile::compute_voice_profile;

    fn collect_texts(shape: &Shape, out: &mut Vec<String>) {
        match shape {
            Shape::Text(t) => out.push(t.galley.text().to_owned()),
            Shape::Vec(v) => {
                for s in v {
                    collect_texts(s, out);
                }
            }
            _ => {}
        }
    }

    #[test]
    fn wpm_arc_fraction_clamps_bounds_and_non_finite_values() {
        assert_eq!(wpm_arc_fraction(0.0), 0.0);
        assert_eq!(wpm_arc_fraction(-42.0), 0.0);
        assert_eq!(wpm_arc_fraction(f32::NAN), 0.0);
        assert_eq!(wpm_arc_fraction(f32::INFINITY), 0.0);
        assert_eq!(wpm_arc_fraction(f32::NEG_INFINITY), 0.0);
        assert!((wpm_arc_fraction(110.0) - 0.5).abs() < 1e-4);
        assert_eq!(wpm_arc_fraction(220.0), 1.0);
        assert_eq!(wpm_arc_fraction(450.0), 1.0);
    }

    #[test]
    fn heatmap_layout_stays_within_bounds_across_wide_and_compact_widths() {
        for avail_w in [260.0_f32, 360.0, 440.0, 560.0, 820.0] {
            for cols in [16usize, 17] {
                let l = compute_heatmap_layout(avail_w, cols, 7);
                assert_eq!(l.cols, cols);
                assert_eq!(l.rows, 7);
                assert!(l.cell_size >= 4.0 && l.cell_size <= 15.0);
                assert!(
                    l.total_w <= avail_w + 1.0,
                    "heatmap total_w {} exceeded avail_w {} for cols={}",
                    l.total_w,
                    avail_w,
                    cols
                );
                assert!(l.total_h > l.top_header_h);
            }
        }
    }

    #[test]
    fn insights_tabs_render_cleanly_at_wide_and_compact_and_register_tour_anchors() {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist", "serif"] {
            fonts
                .families
                .insert(FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts);
        let p = ThemeId::ClassicBlueprint.palette();
        crate::theme::apply(&ctx, &p, 1.0);

        let entries = vec![
            HistoryEntry {
                when: "2026-11-29 23:05".into(),
                unix: 1_795_993_500,
                raw: "um ship faster today with clean architecture and ship faster today".into(),
                cleaned: "Ship faster today with clean architecture and ship faster today.".into(),
                seconds: 6.0,
                app_name: "Cursor".into(),
                ..Default::default()
            },
            HistoryEntry {
                when: "2026-11-30 14:15".into(),
                unix: 1_796_048_100,
                raw: "how should we deploy the local model".into(),
                cleaned: "How should we deploy the local model?".into(),
                seconds: 3.5,
                app_name: "Claude".into(),
                ..Default::default()
            },
        ];
        let snap_report = compute_insights(
            &entries,
            MeetingStats {
                meeting_count: 3,
                meeting_minutes: 75.0,
            },
            None,
            "2026-11-30 15:00",
            1_796_050_800,
        );
        let vp = compute_voice_profile(&entries, &[]);
        let vp_cache = crate::voice_profile::VoiceProfileCache::default();
        let tour_registry = crate::tour::TourRegistry::new();

        let settings = crate::storage::Settings::default();
        let snap = crate::app::Snap {
            phase: crate::engine::Phase::Idle,
            started: None,
            generation: 0,
            anchor: 0,
            engine: crate::engine::EngineState::Ready("Parakeet".into()),
            status: String::new(),
            live_text: String::new(),
            live_note: String::new(),
            recording_error: String::new(),
            outcome: None,
        };
        let levels = std::collections::VecDeque::new();
        let history_stats = crate::ui::HistoryStatsView::default();
        let model_status = crate::ui::ModelStatusSnapshot::default();
        let update_status = crate::updater::UpdateSnapshot::default();
        let file_import = crate::engine::FileImportSnapshot::default();
        let stores = crate::ui::test_stores();

        let view = UiView {
            page: crate::app::Page::Insights,
            settings: &settings,
            snap: &snap,
            levels: &levels,
            history: &entries,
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
            time_secs: 0.0,
            dictionary: &stores.dictionary,
            folders: &stores.folders,
            scratchpad: &stores.scratchpad,
            tasks_store: &stores.tasks_store,
            unified_tasks: &stores.unified_tasks,
            transforms: &stores.transforms,
            transform_run: &stores.transform_run,
            style_profile: &stores.style_profile,
            insights_report: &snap_report,
            voice_profile: &vp,
            voice_profile_cache: &vp_cache,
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

        let mut insights_ui = InsightsUiState::default();
        let mut history_ui = HistoryUiState::default();
        let mut actions = Vec::new();

        for (tab, size, check_bottom) in [
            (InsightsTab::Overview, vec2(900.0, 1200.0), true),
            (InsightsTab::Overview, vec2(480.0, 760.0), false),
            (InsightsTab::Overview, vec2(480.0, 2000.0), true),
            (InsightsTab::VoiceProfile, vec2(900.0, 1200.0), true),
            (InsightsTab::VoiceProfile, vec2(480.0, 760.0), false),
            (InsightsTab::VoiceProfile, vec2(480.0, 2000.0), true),
            (InsightsTab::History, vec2(480.0, 760.0), false),
            (InsightsTab::History, vec2(480.0, 1400.0), true),
        ] {
            insights_ui.tab = tab;
            tour_registry.begin_frame();
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            render_insights(ui, &p, &view, &mut insights_ui, &mut history_ui, &mut actions);
                        });
                    });
                },
            );
            let mut texts = Vec::new();
            for clipped in &out.shapes {
                collect_texts(&clipped.shape, &mut texts);
            }
            for t in &texts {
                assert!(
                    !t.contains('✓') && !t.contains('▾') && !t.contains('▪'),
                    "Unicode tofu character found in Insights UI: {t:?}"
                );
            }
            match tab {
                InsightsTab::Overview => {
                    assert!(tour_registry.rect_of("insights.overview").is_some());
                    assert!(texts.iter().any(|t| t.contains("FIXES MADE BY DRAFTR")));
                    if check_bottom {
                        assert!(texts.iter().any(|t| t.contains("Across your meetings")));
                    }
                }
                InsightsTab::VoiceProfile => {
                    assert!(tour_registry.rect_of("insights.voice").is_some());
                    assert!(texts.iter().any(|t| t.contains("VOICE ARCHETYPE")));
                    if check_bottom {
                        assert!(texts.iter().any(|t| t.contains("YOUR PEAK TIME & PLACE")));
                    }
                }
                InsightsTab::History => {
                    assert!(texts.iter().any(|t| t.eq_ignore_ascii_case("Today")));
                    if check_bottom {
                        assert!(texts.iter().any(|t| t.contains("Ship faster today")));
                    }
                }
            }
        }
    }

    #[test]
    fn heatmap_tooltip_marks_today_and_past_days() {
        let cell = crate::insights::HeatmapCell {
            date: "2026-12-01".into(),
            words: 1_250,
            dictations: 3,
            level: 4,
        };
        let past = format_heatmap_tooltip(&cell, false);
        assert_eq!(past, "2026-12-01 - 1,250 words (3 dictations)");
        let today = format_heatmap_tooltip(&cell, true);
        assert_eq!(today, "2026-12-01 (Today) - 1,250 words (3 dictations)");
    }

    #[test]
    fn streak_heatmap_card_aligns_columns_and_renders_today_ring() {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        for fam in ["semibold", "humanist", "serif"] {
            fonts
                .families
                .insert(FontFamily::Name(fam.into()), prop.clone());
        }
        ctx.set_fonts(fonts);

        for theme in [ThemeId::CadPaper, ThemeId::ClassicBlueprint] {
            let p = theme.palette();
            crate::theme::apply(&ctx, &p, 1.0);
            for (entries, width) in [
                (Vec::new(), 360.0_f32), // today level == 0 at compact width
                (
                    vec![HistoryEntry {
                        when: "2026-12-01 10:00".into(),
                        unix: 1_796_148_000,
                        raw: "test alignment and today ring".into(),
                        cleaned: "Test alignment and today ring.".into(),
                        seconds: 4.0,
                        app_name: "Code.exe".into(),
                        ..Default::default()
                    }],
                    820.0_f32, // today level == 4 at wide width
                ),
            ] {
                let snap = compute_insights(&entries, MeetingStats::default(), None, "2026-12-01 12:00", 0);
                // Sunday-aligned start means 2026-12-01 (Tue) starts 15 weeks prior on Sunday -> 108 cells.
                assert_eq!(snap.heatmap_16w.len(), 108);
                let mut ui_state = InsightsUiState {
                    selected_day: Some("2026-12-01".into()),
                    ..Default::default()
                };
                let out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 600.0))),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            render_streak_heatmap_card(ui, &p, &snap, &mut ui_state);
                        });
                    },
                );
                let mut texts = Vec::new();
                for clipped in &out.shapes {
                    collect_texts(&clipped.shape, &mut texts);
                }
                assert!(
                    texts.iter().any(|t| t.contains("2026-12-01 (Today)")),
                    "expected Today label for width={width} theme={:?}",
                    theme
                );
            }
        }
    }
}
