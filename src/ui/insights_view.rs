//! Pure-Rust native egui renderer for the Insights & Voice Profile dashboard.
//!
//! Three clean sub-tabs:
//! - `Overview`: App-context filter pills, `7d | 30d | All` window selector, 2-tier KPI
//!   cockpit (4 primary KPIs + slim `System & Activity` strip + expandable 4 secondary KPIs)
//!   with clickable drill-down histograms, half-width 1-at-a-time Vocabulary Triage card
//!   paired beside the 16-week activity heatmap, Desktop Usage, and Meetings summary.
//! - `Voice Profile`: Word milestone progress + AI narrative trigger, Voice Archetype hero
//!   card with custom geometric Blueprint Painter emblem, catchphrases / top words /
//!   most-corrected words, and 24-hour speaking rhythm histogram.
//! - `History`: Delegates cleanly to `crate::ui::meetings_history::render_history`.

use crate::insights::{AppCategory, HeatmapCell, InsightsSnapshot};
use crate::models::ModelStorageSummary;
use crate::theme::{blend, Palette};
use crate::ui::widgets::{self, Icon};
use crate::ui::{
    DictionaryTab, HistoryUiState, InsightsTab, InsightsUiState, SettingsSection, UiAction, UiView,
};
use crate::voice_profile::{VoiceArchetype, VoiceProfile, VOICE_MILESTONES};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, FontFamily, FontId, Frame, Label,
    Layout, Margin, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind, Ui,
};
use std::collections::HashMap;
use std::f32::consts::PI;

mod page;

const COMPACT_BREAKPOINT: f32 = 560.0;
const WIDE_KPI_BREAKPOINT: f32 = 670.0;
const TWO_COL_KPI_BREAKPOINT: f32 = 400.0;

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

/// Compute responsive, non-overflowing pixel geometry for the 7×N activity heatmap
/// inside `avail_w` logical pixels.
pub fn compute_heatmap_layout(avail_w: f32, cols: usize, rows: usize) -> HeatmapLayout {
    heatmap_layout_up_to(avail_w, cols, rows, 15.0)
}

/// `most` is how large a day may get.
fn heatmap_layout_up_to(avail_w: f32, cols: usize, rows: usize, most: f32) -> HeatmapLayout {
    let cols = cols.max(1);
    let rows = rows.max(1);
    let safe_w = avail_w.max(140.0);
    let label_w = if safe_w < 300.0 { 22.0 } else { 28.0 };
    let top_header_h = 16.0;
    let gap = if safe_w < 320.0 { 2.0 } else { 3.0 };
    let grid_budget = (safe_w - label_w - 4.0).max(cols as f32 * 4.0);
    let raw_cell = (grid_budget - gap * cols.saturating_sub(1) as f32) / cols as f32;
    let cell_size = raw_cell.floor().clamp(4.0, most);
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
    if view.settings.new_pages() {
        if insights_ui.tab == InsightsTab::History {
            insights_ui.sharing = None;
            return crate::ui::meetings_history::render_history(ui, p, view, history_ui, actions);
        }
        return page::render(ui, p, view, insights_ui, actions);
    }
    let avail_w = ui.available_width();
    let compact = avail_w < COMPACT_BREAKPOINT;

    // Header: Unified editorial page title + segmented 3 tabs + Export PNG (hidden on History)
    let show_export = insights_ui.tab != InsightsTab::History;
    if !compact {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            widgets::page_title(ui, p, "Insights");
            ui.add_space(4.0);
            render_tab_strip(ui, p, insights_ui, actions, false);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                crate::ui::feature_options::render_feature_options_trigger(
                    ui,
                    p,
                    view,
                    crate::ui::FeatureWindow::Insights,
                    false,
                    actions,
                );
                if show_export && export_png_button(ui, p).clicked() {
                    actions.push(UiAction::InsightsExportCardPng);
                }
            });
        });
    } else {
        ui.horizontal(|ui| {
            widgets::page_title(ui, p, "Insights");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                crate::ui::feature_options::render_feature_options_trigger(
                    ui,
                    p,
                    view,
                    crate::ui::FeatureWindow::Insights,
                    true,
                    actions,
                );
                if show_export && export_png_button(ui, p).clicked() {
                    actions.push(UiAction::InsightsExportCardPng);
                }
            });
        });
        ui.add_space(8.0);
        render_tab_strip(ui, p, insights_ui, actions, true);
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
        InsightsTab::Overview => render_overview_tab(ui, p, view, insights_ui, actions),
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
    full_width: bool,
) {
    let selected = InsightsTab::ALL
        .iter()
        .position(|&t| t == insights_ui.tab)
        .unwrap_or(0);
    let labels = [
        InsightsTab::Overview.label(),
        InsightsTab::VoiceProfile.label(),
        InsightsTab::History.label(),
    ];
    let tips = [
        "Overview analytics & vocabulary (Alt+1)",
        "Speaking archetype & rhythm (Alt+2)",
        "Searchable dictation history (Alt+3)",
    ];
    let resp = widgets::segmented(
        ui,
        p,
        "insights_tab_strip",
        &labels,
        Some(&tips),
        selected,
        full_width,
        true,
    );
    if let Some(idx) = resp.clicked {
        if let Some(&tab) = InsightsTab::ALL.get(idx) {
            if insights_ui.tab != tab {
                insights_ui.tab = tab;
                actions.push(UiAction::GoInsightsTab(tab));
            }
        }
    }
}

fn export_png_button(ui: &mut Ui, p: &Palette) -> Response {
    widgets::secondary_btn(ui, p, "Export PNG card", true)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Save a local 800x450 Classic Blueprint share card PNG")
}

// ---------------------------------------------------------------------------
// Overview ("Your usage") Tab
// ---------------------------------------------------------------------------

fn window_phrase(days: u32) -> &'static str {
    match days {
        7 => "in the last 7 days",
        30 => "in the last 30 days",
        _ => "across all time",
    }
}

fn render_overview_tab(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    insights_ui: &mut InsightsUiState,
    actions: &mut Vec<UiAction>,
) {
    let rep = view.insights_report;
    let avail_w = ui.available_width();
    let compact = avail_w < COMPACT_BREAKPOINT;

    // Subtitle (desktop/wide) + orthogonal filter axes (App pills left, 7d | 30d | All segmented right)
    if !compact {
        let win_note = window_phrase(insights_ui.range_days);
        let subtitle = if let Some(cat) = rep.active_filter {
            format!(
                "Filtered to {} ({win_note}) - {} words across {} dictations.",
                cat.label(),
                format_u64_commas(rep.total_words),
                format_u64_commas(rep.total_dictations)
            )
        } else {
            format!(
                "View local writing and dictation analytics {win_note} across {} words transcribed.",
                format_u64_commas(rep.total_words)
            )
        };
        ui.add(Label::new(RichText::new(subtitle).size(12.2).color(p.muted)).wrap());
        ui.add_space(8.0);
    } else {
        ui.add_space(4.0);
    }
    render_filter_bar(ui, p, rep, insights_ui, actions, compact);
    ui.add_space(if compact { 6.0 } else { 10.0 });

    // 1. 2-Tier KPI Cockpit: 4 primary KPIs + slim System & Activity strip + optional 4 secondary KPIs
    let kpi_start_top = ui.cursor().min;
    render_kpi_group(ui, p, rep, insights_ui, actions, avail_w, &PRIMARY_KPI_CARDS);
    ui.add_space(8.0);
    render_system_activity_strip(ui, p, rep, insights_ui, actions, compact);
    if insights_ui.show_all_kpis {
        ui.add_space(8.0);
        render_kpi_group(ui, p, rep, insights_ui, actions, avail_w, &SECONDARY_KPI_CARDS);
    }
    let kpi_bottom = ui.cursor().min.y;
    let overview_rect = Rect::from_min_max(
        kpi_start_top,
        pos2(kpi_start_top.x + avail_w, kpi_bottom.max(kpi_start_top.y + 40.0)),
    );
    register_tour_anchor_rect(ui, view, "insights.overview", overview_rect);

    ui.add_space(12.0);

    // 2. 2x2 Lower Bento Grid:
    //    Row 1: Half-Width Vocabulary Triage (left) + 16-Week Streak Heatmap (right)
    //    Row 2: Desktop Usage (left) + Across Your Meetings (right)
        if !compact {
            let gap = 12.0_f32;
            let col_w = ((avail_w - gap) * 0.5).max(220.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                ui.allocate_ui_with_layout(vec2(col_w, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(col_w);
                    ui.set_max_width(col_w);
                    render_vocabulary_triage_card(ui, p, view, rep, insights_ui, actions);
                    ui.add_space(12.0);
                    render_desktop_usage_card(ui, p, rep, insights_ui, actions);
                });
                ui.allocate_ui_with_layout(vec2(col_w, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(col_w);
                    ui.set_max_width(col_w);
                    render_streak_heatmap_card(ui, p, rep, insights_ui, actions);
                    ui.add_space(12.0);
                    render_meetings_summary_card(ui, p, rep, actions);
                });
            });
        } else {
        render_vocabulary_triage_card(ui, p, view, rep, insights_ui, actions);
        ui.add_space(10.0);
        render_streak_heatmap_card(ui, p, rep, insights_ui, actions);
        ui.add_space(10.0);
        render_desktop_usage_card(ui, p, rep, insights_ui, actions);
        ui.add_space(10.0);
        render_meetings_summary_card(ui, p, rep, actions);
    }
}

fn render_filter_bar(
    ui: &mut Ui,
    p: &Palette,
    rep: &InsightsSnapshot,
    insights_ui: &mut InsightsUiState,
    actions: &mut Vec<UiAction>,
    compact: bool,
) {
    let source_cats = if !rep.all_app_categories.is_empty() {
        &rep.all_app_categories
    } else {
        &rep.app_categories
    };
    let active_cat_count = source_cats
        .iter()
        .filter(|c| c.words > 0 || c.dictations > 0)
        .count();
    if !compact && ui.available_width() >= 680.0 && active_cat_count <= 4 {
        ui.horizontal(|ui| {
            render_category_filter_pills(ui, p, rep, insights_ui, actions);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                render_window_segmented(ui, p, insights_ui, actions);
            });
        });
    } else {
        render_category_filter_pills(ui, p, rep, insights_ui, actions);
        ui.add_space(6.0);
        render_window_segmented(ui, p, insights_ui, actions);
    }
}

fn render_window_segmented(
    ui: &mut Ui,
    p: &Palette,
    insights_ui: &mut InsightsUiState,
    actions: &mut Vec<UiAction>,
) {
    let options = [(7u32, "7d"), (30u32, "30d"), (0u32, "All")];
    let selected = options
        .iter()
        .position(|&(d, _)| d == insights_ui.range_days)
        .unwrap_or(1);
    let labels = ["7d", "30d", "All"];
    let tips = [
        "Show last 7 days",
        "Show last 30 days",
        "Show all recorded history",
    ];
    let resp = widgets::segmented(
        ui,
        p,
        "insights_window_seg",
        &labels,
        Some(&tips),
        selected,
        false,
        true,
    );
    if let Some(idx) = resp.clicked {
        if let Some(&(days, _)) = options.get(idx) {
            if insights_ui.range_days != days {
                actions.push(UiAction::InsightsSetWindowDays(days));
            }
        }
    }
}

fn render_category_filter_pills(
    ui: &mut Ui,
    p: &Palette,
    rep: &InsightsSnapshot,
    insights_ui: &mut InsightsUiState,
    actions: &mut Vec<UiAction>,
) {
    let source_cats = if !rep.all_app_categories.is_empty() {
        &rep.all_app_categories
    } else {
        &rep.app_categories
    };
    let mut cats: Vec<AppCategory> = source_cats
        .iter()
        .filter(|c| c.words > 0 || c.dictations > 0)
        .map(|c| c.category)
        .collect();
    if let Some(active) = insights_ui.category_filter {
        if !cats.contains(&active) {
            cats.push(active);
        }
    }

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        if paint_filter_pill(ui, p, "All Apps", insights_ui.category_filter.is_none()).clicked()
            && insights_ui.category_filter.is_some()
        {
            actions.push(UiAction::InsightsSetCategoryFilter(None));
        }
        for cat in cats {
            let active = insights_ui.category_filter == Some(cat);
            if paint_filter_pill(ui, p, cat.short_label(), active).clicked() {
                push_category_filter(actions, active, cat);
            }
        }
    });
}

fn push_category_filter(actions: &mut Vec<UiAction>, currently_active: bool, cat: AppCategory) {
    let next = if currently_active { None } else { Some(cat) };
    actions.push(UiAction::InsightsSetCategoryFilter(next));
}

fn paint_filter_pill(ui: &mut Ui, p: &Palette, label: &str, active: bool) -> Response {
    let font = FontId::new(11.8, FontFamily::Name("semibold".into()));
    let text_col = if active { p.fg } else { p.muted };
    let galley = ui.fonts(|f| f.layout_no_wrap(label.to_owned(), font, text_col));
    let check_w = if active { 14.0 } else { 0.0 };
    let desired = vec2(galley.size().x + check_w + 20.0, 26.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let hovered = resp.hovered();

    let fill = if active {
        p.info_banner_fill()
    } else if hovered {
        blend(p.surface, p.surface2, 0.7)
    } else {
        p.surface
    };
    let stroke_col = if active {
        blend(p.line, p.accent, 0.75)
    } else if hovered {
        p.line
    } else {
        p.line_soft()
    };

    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(7), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(7),
        Stroke::new(1.0_f32, stroke_col),
        StrokeKind::Inside,
    );

    let mut text_x = rect.left() + 10.0;
    if active {
        let check_rect =
            Rect::from_min_size(pos2(rect.left() + 8.0, rect.center().y - 5.0), vec2(10.0, 10.0));
        paint_checkmark(painter, check_rect.center(), 4.2, p.accent);
        text_x += 14.0;
    }
    painter.galley(
        pos2(text_x, rect.center().y - galley.size().y * 0.5),
        galley,
        if active || hovered { p.fg } else { p.muted },
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn kpi_grid_cols(avail_w: f32) -> usize {
    if avail_w >= WIDE_KPI_BREAKPOINT {
        4
    } else if avail_w >= TWO_COL_KPI_BREAKPOINT {
        2
    } else {
        1
    }
}

const PRIMARY_KPI_CARDS: [usize; 4] = [0, 1, 6, 4];
const SECONDARY_KPI_CARDS: [usize; 4] = [2, 3, 5, 7];

fn render_kpi_group(
    ui: &mut Ui,
    p: &Palette,
    rep: &InsightsSnapshot,
    insights_ui: &InsightsUiState,
    actions: &mut Vec<UiAction>,
    avail_w: f32,
    card_indices: &[usize; 4],
) {
    let cols = kpi_grid_cols(avail_w);
    let gap = 10.0_f32;
    let col_w = if cols == 1 {
        avail_w.max(160.0)
    } else {
        ((avail_w - gap * (cols - 1) as f32) / cols as f32).max(145.0)
    };
    let card_min_h = if cols == 1 {
        0.0
    } else if avail_w < COMPACT_BREAKPOINT {
        114.0
    } else {
        128.0
    };
    let filtered = rep.active_filter.is_some();
    let series = if rep.window_series.is_empty() {
        &rep.daily_30d
    } else {
        &rep.window_series
    };
    let dates: Vec<&str> = series.iter().map(|d| d.date.as_str()).collect();

    for (row_idx, chunk) in card_indices.chunks(cols).enumerate() {
        if row_idx > 0 {
            ui.add_space(gap);
        }
        if cols == 1 {
            render_kpi_card_by_index(
                ui,
                p,
                rep,
                insights_ui,
                series,
                &dates,
                chunk[0],
                0.0,
                filtered,
                actions,
            );
        } else {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for &card_idx in chunk {
                    ui.allocate_ui_with_layout(
                        vec2(col_w, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(col_w);
                            ui.set_max_width(col_w);
                            render_kpi_card_by_index(
                                ui,
                                p,
                                rep,
                                insights_ui,
                                series,
                                &dates,
                                card_idx,
                                card_min_h,
                                filtered,
                                actions,
                            );
                        },
                    );
                }
            });
        }
    }
}

fn paint_ribbon_metric(
    ui: &mut Ui,
    p: &Palette,
    dot_col: Color32,
    value_bold: &str,
    unit_muted: &str,
    tooltip: Option<&str>,
) {
    let resp = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            let (dr, _) = ui.allocate_exact_size(vec2(8.0, 16.0), Sense::hover());
            ui.painter().circle_filled(dr.center(), 3.5, dot_col);
            ui.label(
                RichText::new(value_bold)
                    .font(FontId::new(12.2, FontFamily::Name("semibold".into())))
                    .color(p.fg),
            );
            if !unit_muted.is_empty() {
                ui.label(RichText::new(unit_muted).size(11.6).color(p.muted));
            }
        })
        .response;
    if let Some(tip) = tooltip {
        resp.on_hover_text(tip);
    }
}

fn paint_ribbon_sep(ui: &mut Ui, p: &Palette) {
    let (r, _) = ui.allocate_exact_size(vec2(5.0, 16.0), Sense::hover());
    let x = r.center().x;
    ui.painter().line_segment(
        [pos2(x, r.top() + 2.0), pos2(x, r.bottom() - 2.0)],
        Stroke::new(1.0_f32, p.line_soft()),
    );
}

fn render_system_activity_strip(
    ui: &mut Ui,
    p: &Palette,
    rep: &InsightsSnapshot,
    insights_ui: &mut InsightsUiState,
    actions: &mut Vec<UiAction>,
    compact: bool,
) {
    let st = &rep.model_storage;
    let storage_val = format_bytes_human(st.total_bytes);
    let storage_tip = format!(
        "Model Storage ({storage_val})\nSpeech: {} ({})\nLocal AI: {}\nRuntimes: {}",
        format_bytes_human(st.speech_bytes),
        st.active_speech_label,
        format_bytes_human(st.local_ai_bytes),
        format_bytes_human(st.runtime_bytes),
    );
    let proc_val = match rep.deltas.avg_processing_secs {
        Some(s) if s.is_finite() && s > 0.0 => format!("{s:.1}s"),
        _ => "--".to_owned(),
    };
    let runs_val = format_u64_commas(rep.total_dictations);
    let active_val = format!("{}d", rep.active_days_in_window);
    let streak_unit = format!("({}d streak)", rep.current_streak_days);
    let snippets_txt = format!("Snippets: {}", rep.enabled_snippets_count);

    widgets::elevated_card(ui, p, false, Margin::symmetric(12, 8), |ui| {
        ui.set_width(ui.available_width());
        let render_ribbon_items = |ui: &mut Ui| {
            ui.label(
                RichText::new("SYSTEM")
                    .font(FontId::new(10.4, FontFamily::Name("semibold".into())))
                    .color(p.faint),
            );
            paint_ribbon_metric(ui, p, p.blue, &storage_val, "", Some(&storage_tip));
            paint_ribbon_sep(ui, p);
            paint_ribbon_metric(
                ui,
                p,
                p.green,
                &proc_val,
                "avg",
                Some("Average local transcription + cleanup turnaround per dictation"),
            );
            paint_ribbon_sep(ui, p);
            paint_ribbon_metric(ui, p, p.amber, &runs_val, "runs", None);
            paint_ribbon_sep(ui, p);
            paint_ribbon_metric(
                ui,
                p,
                p.accent,
                &active_val,
                &streak_unit,
                Some(&format!("Longest streak: {} days", rep.longest_streak_days)),
            );
        };
        let render_snippets = |ui: &mut Ui, actions: &mut Vec<UiAction>| {
            if widgets::clickable_badge(ui, p, &snippets_txt, None)
                .on_hover_text("Open Dictionary & Snippets")
                .clicked()
            {
                actions.push(UiAction::GoDictionaryTab(DictionaryTab::Snippets));
            }
        };
        let render_models = |ui: &mut Ui, actions: &mut Vec<UiAction>| {
            if widgets::clickable_badge(ui, p, "Models", None)
                .on_hover_text("Open Settings › Voice & AI Models")
                .clicked()
            {
                actions.push(UiAction::GoSettingsSection(SettingsSection::VoiceAi));
            }
        };
        let render_toggle = |ui: &mut Ui, insights_ui: &mut InsightsUiState| {
            let toggle_resp = if insights_ui.show_all_kpis {
                widgets::primary_btn(ui, p, "Hide 4 charts", true)
            } else {
                widgets::secondary_btn(ui, p, "All 8 charts", true)
            };
            if toggle_resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Show or hide Snippets, Model Storage, Processing Speed, and Active Days")
                .clicked()
            {
                insights_ui.show_all_kpis = !insights_ui.show_all_kpis;
            }
        };

        let (toggle_text, toggle_size) = if insights_ui.show_all_kpis {
            ("Hide 4 charts", 13.5_f32)
        } else {
            ("All 8 charts", 13.0_f32)
        };
        let (left_w, right_w) = ui.fonts(|f| {
            let measure = |text: &str, font: FontId| {
                f.layout_no_wrap(text.to_owned(), font, p.fg).size().x
            };
            let title_f = FontId::new(10.4, FontFamily::Name("semibold".into()));
            let bold_f = FontId::new(12.2, FontFamily::Name("semibold".into()));
            let unit_f = FontId::proportional(11.6);
            let badge_f = FontId::new(11.5, FontFamily::Name("semibold".into()));
            let btn_f = FontId::proportional(toggle_size);

            // 8 left children separated by 7 gaps (7.0 px) + internal metric dot/gaps + 3 seps (5.0 px).
            let left = measure("SYSTEM", title_f)
                + (8.0 + 5.0 + measure(&storage_val, bold_f.clone()))
                + 5.0
                + (8.0 + 5.0 + measure(&proc_val, bold_f.clone()) + 5.0 + measure("avg", unit_f.clone()))
                + 5.0
                + (8.0 + 5.0 + measure(&runs_val, bold_f.clone()) + 5.0 + measure("runs", unit_f.clone()))
                + 5.0
                + (8.0 + 5.0 + measure(&active_val, bold_f) + 5.0 + measure(&streak_unit, unit_f))
                + 7.0 * 7.0;

            let btn_pad_x = ui.spacing().button_padding.x * 2.0 + 2.0;
            // 3 right controls separated by 2 gaps (6.0 px) + badges padding (18.0 px each).
            let right = (measure(&snippets_txt, badge_f.clone()) + 18.0)
                + (measure("Models", badge_f) + 18.0)
                + (measure(toggle_text, btn_f) + btn_pad_x)
                + 2.0 * 6.0;
            (left, right)
        });

        if !compact && system_strip_fits_single_row(ui.available_width(), left_w, right_w) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 7.0;
                render_ribbon_items(ui);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    render_toggle(ui, insights_ui);
                    render_models(ui, actions);
                    render_snippets(ui, actions);
                });
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                render_ribbon_items(ui);
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                render_snippets(ui, actions);
                render_models(ui, actions);
                render_toggle(ui, insights_ui);
            });
        }
    });
}

fn system_strip_fits_single_row(avail_w: f32, left_w: f32, right_w: f32) -> bool {
    avail_w >= left_w + right_w + 16.0
}

#[allow(clippy::too_many_arguments)]
fn render_kpi_card_by_index(
    ui: &mut Ui,
    p: &Palette,
    rep: &InsightsSnapshot,
    insights_ui: &InsightsUiState,
    series: &[crate::insights::DailyMetricPoint],
    dates: &[&str],
    idx: usize,
    card_min_h: f32,
    filtered: bool,
    actions: &mut Vec<UiAction>,
) {
    match idx {
        0 => render_total_words_kpi(ui, p, rep, insights_ui, series, dates, card_min_h, actions),
        1 => render_speed_kpi(ui, p, rep, insights_ui, series, dates, card_min_h, actions),
        2 => render_snippets_kpi(ui, p, rep, insights_ui, series, dates, card_min_h, filtered, actions),
        3 => render_storage_kpi(ui, p, rep, card_min_h, filtered, actions),
        4 => render_time_saved_kpi(ui, p, rep, insights_ui, series, dates, card_min_h, actions),
        5 => render_processing_speed_kpi(ui, p, rep, insights_ui, series, dates, card_min_h, actions),
        6 => render_clean_rate_kpi(ui, p, rep, insights_ui, series, dates, card_min_h, actions),
        _ => render_active_days_kpi(ui, p, rep, insights_ui, series, dates, card_min_h, actions),
    }
}

fn render_kpi_header(ui: &mut Ui, p: &Palette, title: &str, tooltip: &str) {
    ui.horizontal(|ui| {
        ui.add(
            Label::new(
                RichText::new(title)
                    .font(FontId::new(10.4, FontFamily::Name("semibold".into())))
                    .color(p.muted),
            )
            .truncate(),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            widgets::help_tip_icon(ui, p, tooltip);
        });
    });
}

fn render_kpi_value(ui: &mut Ui, p: &Palette, value: &str) {
    ui.add(
        Label::new(
            RichText::new(value)
                .font(FontId::new(22.0, FontFamily::Name("semibold".into())))
                .color(p.fg),
        )
        .truncate(),
    );
}

fn render_kpi_delta_line(
    ui: &mut Ui,
    p: &Palette,
    badge_text: &str,
    badge_tint: Option<Color32>,
    context_text: &str,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        widgets::badge(ui, p, badge_text, badge_tint);
        ui.add(Label::new(RichText::new(context_text).size(11.3).color(p.muted)).truncate());
    });
}

fn window_cmp_label(rep: &InsightsSnapshot) -> String {
    format!("vs prior {}d", rep.deltas.window_days.max(1))
}

#[allow(clippy::too_many_arguments)]
fn render_total_words_kpi(
    ui: &mut Ui,
    p: &Palette,
    rep: &InsightsSnapshot,
    insights_ui: &InsightsUiState,
    series: &[crate::insights::DailyMetricPoint],
    dates: &[&str],
    card_min_h: f32,
    actions: &mut Vec<UiAction>,
) {
    widgets::elevated_card(ui, p, false, Margin::symmetric(10, 9), |ui| {
        ui.set_width(ui.available_width());
        if card_min_h > 0.0 {
            ui.set_min_height(card_min_h);
        }
        render_kpi_header(
            ui,
            p,
            "TOTAL WORDS",
            "Total non-command dictated words transcribed in the selected window.",
        );
        ui.add_space(2.0);
        render_kpi_value(ui, p, &format_u64_commas(rep.total_words));
        ui.add_space(4.0);
        let (badge_txt, tint, ctx_txt) = match rep.deltas.words_pct {
            Some(pct) if pct.is_finite() => {
                let sign = if pct >= 0.0 { "+" } else { "" };
                let col = if pct >= 0.0 { p.green } else { p.rec };
                (format!("{sign}{:.0}%", pct), Some(col), window_cmp_label(rep))
            }
            _ => (
                if rep.total_dictations == 1 {
                    "1 session".to_owned()
                } else {
                    format!("{} sessions", format_u64_commas(rep.total_dictations))
                },
                None,
                "recorded".to_owned(),
            ),
        };
        render_kpi_delta_line(ui, p, &badge_txt, tint, &ctx_txt);
        ui.add_space(6.0);
        let vals: Vec<Option<f32>> = series
            .iter()
            .map(|d| (d.dictations > 0 || d.words > 0).then_some(d.words as f32))
            .collect();
        if let Some(idx) = paint_mini_histogram(ui, p, &vals, dates, p.accent, 34.0, |v| {
            format!("{} words", format_u64_commas(v.round() as u64))
        }) {
            if let Some(pt) = series.get(idx) {
                actions.push(UiAction::InsightsDrillHistory {
                    day: Some(pt.date.clone()),
                    category: insights_ui.category_filter,
                    fixes_only: false,
                    query: None,
                });
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn render_speed_kpi(
    ui: &mut Ui,
    p: &Palette,
    rep: &InsightsSnapshot,
    insights_ui: &InsightsUiState,
    series: &[crate::insights::DailyMetricPoint],
    dates: &[&str],
    card_min_h: f32,
    actions: &mut Vec<UiAction>,
) {
    widgets::elevated_card(ui, p, false, Margin::symmetric(10, 9), |ui| {
        ui.set_width(ui.available_width());
        if card_min_h > 0.0 {
            ui.set_min_height(card_min_h);
        }
        render_kpi_header(ui, p, "DICTATION SPEED", rep.wpm_tier.description());
        ui.add_space(2.0);
        let headline = if rep.avg_wpm.is_finite() && rep.avg_wpm >= 0.5 {
            format!("{} WPM", rep.avg_wpm.round() as u32)
        } else {
            "--".to_owned()
        };
        render_kpi_value(ui, p, &headline);
        ui.add_space(4.0);

        if rep.total_dictations == 0 {
            render_kpi_delta_line(ui, p, "0 sessions", None, "dictate now");
        } else if rep.total_dictations < 5 {
            render_kpi_delta_line(
                ui,
                p,
                &format!("{} of 5 sessions", rep.total_dictations),
                None,
                "for trend",
            );
        } else if let (Some(delta), Some(base)) = (rep.deltas.wpm_delta, rep.deltas.wpm_baseline) {
            let rounded = delta.round() as i32;
            let sign = if rounded >= 0 { "+" } else { "" };
            let col = if rounded >= 0 { p.green } else { p.rec };
            render_kpi_delta_line(
                ui,
                p,
                &format!("{sign}{rounded} WPM"),
                Some(col),
                &format!("vs {}", base.round() as u32),
            );
        } else {
            render_kpi_delta_line(ui, p, rep.wpm_tier.label(), Some(p.accent), "pace");
        }
        ui.add_space(6.0);
        let vals: Vec<Option<f32>> = series
            .iter()
            .map(|d| (d.dictations > 0 && d.avg_wpm > 0.0).then_some(d.avg_wpm))
            .collect();
        if let Some(idx) = paint_mini_histogram(ui, p, &vals, dates, p.accent, 34.0, |v| {
            format!("{} WPM", v.round() as u32)
        }) {
            if let Some(pt) = series.get(idx) {
                actions.push(UiAction::InsightsDrillHistory {
                    day: Some(pt.date.clone()),
                    category: insights_ui.category_filter,
                    fixes_only: false,
                    query: None,
                });
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn render_snippets_kpi(
    ui: &mut Ui,
    p: &Palette,
    rep: &InsightsSnapshot,
    insights_ui: &InsightsUiState,
    series: &[crate::insights::DailyMetricPoint],
    dates: &[&str],
    card_min_h: f32,
    filtered: bool,
    actions: &mut Vec<UiAction>,
) {
    widgets::elevated_card(ui, p, false, Margin::symmetric(10, 9), |ui| {
        ui.set_width(ui.available_width());
        if card_min_h > 0.0 {
            ui.set_min_height(card_min_h);
        }
        let tip = if rep.deltas.snippets_added_7d > 0 {
            format!(
                "Enabled voice snippets across all apps (+{} added this week). Histogram shows daily snippet expansions.",
                rep.deltas.snippets_added_7d
            )
        } else {
            "Enabled voice snippets across all apps. Histogram shows daily snippet expansions.".to_owned()
        };
        render_kpi_header(ui, p, "ACTIVE SNIPPETS", &tip);
        ui.add_space(2.0);
        render_kpi_value(ui, p, &format_u64_commas(u64::from(rep.enabled_snippets_count)));
        ui.add_space(4.0);
        let win_label = if rep.deltas.window_days == 7 { "last 7d" } else { "last 30d" };
        let (badge_txt, tint, ctx_txt) = if rep.deltas.snippets_added_7d > 0 && !filtered {
            (
                format!("+{} new", rep.deltas.snippets_added_7d),
                Some(p.green),
                format!("{} uses", rep.deltas.window_snippet_uses),
            )
        } else if rep.deltas.snippet_uses_delta != 0 {
            let d = rep.deltas.snippet_uses_delta;
            let sign = if d > 0 { "+" } else { "" };
            let col = if d > 0 { p.green } else { p.rec };
            (
                format!("{sign}{d} uses"),
                Some(col),
                if filtered {
                    "in filter".to_owned()
                } else {
                    window_cmp_label(rep).to_owned()
                },
            )
        } else {
            (
                format!("{} uses", rep.deltas.window_snippet_uses),
                if rep.deltas.window_snippet_uses > 0 {
                    Some(p.accent)
                } else {
                    None
                },
                if filtered {
                    "All apps".to_owned()
                } else {
                    win_label.to_owned()
                },
            )
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if widgets::clickable_badge(ui, p, &badge_txt, tint)
                .on_hover_text("Open Snippets")
                .clicked()
            {
                actions.push(UiAction::GoDictionaryTab(DictionaryTab::Snippets));
            }
            ui.add(Label::new(RichText::new(&ctx_txt).size(11.3).color(p.muted)).truncate());
        });
        ui.add_space(6.0);
        let vals: Vec<Option<f32>> = series
            .iter()
            .map(|d| (d.snippet_uses > 0).then_some(d.snippet_uses as f32))
            .collect();
        if let Some(idx) = paint_mini_histogram(ui, p, &vals, dates, p.accent, 34.0, |v| {
            let n = v.round() as u32;
            if n == 1 {
                "1 snippet use".to_owned()
            } else {
                format!("{n} snippet uses")
            }
        }) {
            if let Some(pt) = series.get(idx) {
                actions.push(UiAction::InsightsDrillHistory {
                    day: Some(pt.date.clone()),
                    category: insights_ui.category_filter,
                    fixes_only: false,
                    query: None,
                });
            }
        }
    });
}

fn render_storage_kpi(
    ui: &mut Ui,
    p: &Palette,
    rep: &InsightsSnapshot,
    card_min_h: f32,
    filtered: bool,
    actions: &mut Vec<UiAction>,
) {
    let st = &rep.model_storage;
    widgets::elevated_card(ui, p, false, Margin::symmetric(10, 9), |ui| {
        ui.set_width(ui.available_width());
        if card_min_h > 0.0 {
            ui.set_min_height(card_min_h);
        }
        render_kpi_header(
            ui,
            p,
            "MODEL STORAGE",
            "Cached local disk footprint for Speech models, Built-in Local AI models, and native runtimes (global across all apps).",
        );
        ui.add_space(2.0);
        render_kpi_value(ui, p, &format_bytes_human(st.total_bytes));
        ui.add_space(4.0);
        let speech_short = shorten_model_name(&st.active_speech_label);
        let scope_badge = if filtered { "All apps" } else { "Local" };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if widgets::clickable_badge(ui, p, scope_badge, Some(p.green))
                .on_hover_text("Open Voice & AI model settings")
                .clicked()
            {
                actions.push(UiAction::GoSettingsSection(SettingsSection::VoiceAi));
            }
            ui.add(Label::new(RichText::new(&speech_short).size(11.3).color(p.muted)).truncate());
        });
        ui.add_space(6.0);
        paint_storage_breakdown_bar(ui, p, st);
    });
}

#[allow(clippy::too_many_arguments)]
fn render_time_saved_kpi(
    ui: &mut Ui,
    p: &Palette,
    rep: &InsightsSnapshot,
    insights_ui: &InsightsUiState,
    series: &[crate::insights::DailyMetricPoint],
    dates: &[&str],
    card_min_h: f32,
    actions: &mut Vec<UiAction>,
) {
    widgets::elevated_card(ui, p, false, Margin::symmetric(10, 9), |ui| {
        ui.set_width(ui.available_width());
        if card_min_h > 0.0 {
            ui.set_min_height(card_min_h);
        }
        render_kpi_header(
            ui,
            p,
            "TIME SAVED",
            "Estimated time saved compared to typing at 40 WPM minus actual speaking duration.",
        );
        ui.add_space(2.0);
        render_kpi_value(ui, p, &format_time_saved_headline(rep.time_saved_minutes));
        ui.add_space(4.0);
        let (badge_txt, tint, ctx_lbl) = match rep.deltas.time_saved_hours_delta {
            Some(dh) if dh.is_finite() => {
                let sign = if dh >= 0.0 { "+" } else { "" };
                let col = if dh >= 0.0 { p.green } else { p.rec };
                (format!("{sign}{dh:.1} hrs"), Some(col), window_cmp_label(rep))
            }
            _ => {
                let (hrs, lbl) = if rep.active_window_days.is_none() {
                    (rep.time_saved_minutes / 60.0, "all time vs typing")
                } else {
                    (rep.deltas.window_time_saved_hours, "vs typing")
                };
                (
                    format!("{hrs:.1} hrs"),
                    if hrs > 0.05 { Some(p.green) } else { None },
                    lbl.to_owned(),
                )
            }
        };
        render_kpi_delta_line(ui, p, &badge_txt, tint, &ctx_lbl);
        ui.add_space(6.0);
        let vals: Vec<Option<f32>> = series
            .iter()
            .map(|d| (d.dictations > 0).then_some(d.time_saved_minutes as f32))
            .collect();
        if let Some(idx) = paint_mini_histogram(ui, p, &vals, dates, p.accent, 34.0, |v| {
            format!("{} saved", format_minutes_human(f64::from(v)))
        }) {
            if let Some(pt) = series.get(idx) {
                actions.push(UiAction::InsightsDrillHistory {
                    day: Some(pt.date.clone()),
                    category: insights_ui.category_filter,
                    fixes_only: false,
                    query: None,
                });
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn render_processing_speed_kpi(
    ui: &mut Ui,
    p: &Palette,
    rep: &InsightsSnapshot,
    insights_ui: &InsightsUiState,
    series: &[crate::insights::DailyMetricPoint],
    dates: &[&str],
    card_min_h: f32,
    actions: &mut Vec<UiAction>,
) {
    widgets::elevated_card(ui, p, false, Margin::symmetric(10, 9), |ui| {
        ui.set_width(ui.available_width());
        if card_min_h > 0.0 {
            ui.set_min_height(card_min_h);
        }
        render_kpi_header(
            ui,
            p,
            "PROCESSING SPEED",
            "Average local transcription + cleanup turnaround time per dictation (lower is faster).",
        );
        ui.add_space(2.0);
        let headline = match rep.deltas.avg_processing_secs {
            Some(s) if s.is_finite() && s > 0.0 => format!("{s:.1}s avg"),
            _ => "--".to_owned(),
        };
        render_kpi_value(ui, p, &headline);
        ui.add_space(4.0);
        let slower = rep.deltas.processing_secs_delta.is_some_and(|d| d > 0.05);
        let (badge_txt, tint) = match rep.deltas.processing_secs_delta {
            Some(d) if d.is_finite() => {
                let sign = if d >= 0.0 { "+" } else { "" };
                let col = if d <= 0.05 { p.green } else { p.rec };
                (format!("{sign}{d:.1}s"), Some(col))
            }
            _ => (format!("{} runs", format_u64_commas(rep.total_dictations)), None),
        };
        render_kpi_delta_line(ui, p, &badge_txt, tint, "turnaround");
        ui.add_space(6.0);
        let vals: Vec<Option<f32>> = series
            .iter()
            .map(|d| (d.dictations > 0 && d.avg_processing_secs > 0.0).then_some(d.avg_processing_secs))
            .collect();
        let bar_col = if slower { p.rec } else { p.accent };
        if let Some(idx) = paint_mini_histogram(ui, p, &vals, dates, bar_col, 34.0, |v| {
            format!("{v:.2}s avg")
        }) {
            if let Some(pt) = series.get(idx) {
                actions.push(UiAction::InsightsDrillHistory {
                    day: Some(pt.date.clone()),
                    category: insights_ui.category_filter,
                    fixes_only: false,
                    query: None,
                });
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn render_clean_rate_kpi(
    ui: &mut Ui,
    p: &Palette,
    rep: &InsightsSnapshot,
    insights_ui: &InsightsUiState,
    series: &[crate::insights::DailyMetricPoint],
    dates: &[&str],
    card_min_h: f32,
    actions: &mut Vec<UiAction>,
) {
    widgets::elevated_card(ui, p, false, Margin::symmetric(10, 9), |ui| {
        ui.set_width(ui.available_width());
        if card_min_h > 0.0 {
            ui.set_min_height(card_min_h);
        }
        render_kpi_header(
            ui,
            p,
            "CLEAN RATE",
            "The chart shows clean rate, 100% minus fixes per dictated word. Draftr counts cleanup and dictionary fixes or estimates them from text changes. Snippet expansions are excluded. A missed word can still score 100%.",
        );
        ui.add_space(2.0);
        let headline = match rep.deltas.clean_rate_pct {
            Some(pct) if pct.is_finite() => format!("{pct:.1}%"),
            _ => "--".to_owned(),
        };
        render_kpi_value(ui, p, &headline);
        ui.add_space(4.0);
        if rep.deltas.clean_rate_pct.is_none() || rep.total_words == 0 {
            render_kpi_delta_line(ui, p, "No dictations yet", None, "");
        } else {
            let badge_txt = match rep.total_quality_fixes {
                0 => "No fixes recorded".to_owned(),
                n => format!("Recorded fixes ({})", format_u64_commas(n)),
            };
            let tint = Some(p.accent);
            let context = match rep.deltas.clean_rate_delta_pct {
                Some(d) if d.is_finite() => format!("{d:+.1} points {}", window_cmp_label(rep)),
                _ => String::new(),
            };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if rep.total_quality_fixes > 0 {
                    if widgets::clickable_badge(ui, p, &badge_txt, tint)
                        .on_hover_text("View dictations with auto-fixes in History")
                        .clicked()
                    {
                        actions.push(UiAction::InsightsDrillHistory {
                            day: None,
                            category: insights_ui.category_filter,
                            fixes_only: true,
                            query: None,
                        });
                    }
                } else {
                    widgets::badge(ui, p, &badge_txt, tint);
                }
                if !context.is_empty() {
                    ui.add(Label::new(RichText::new(context).size(11.3).color(p.muted)).truncate());
                }
            });
        }
        ui.add_space(6.0);
        let vals: Vec<Option<f32>> = series
            .iter()
            .map(|d| (d.dictations > 0).then(|| d.clean_rate_pct.unwrap_or(100.0)))
            .collect();
        if let Some(idx) = paint_mini_histogram(ui, p, &vals, dates, p.accent, 34.0, |v| {
            format!("{v:.1}% clean")
        }) {
            if let Some(pt) = series.get(idx) {
                let fixes_only = pt.clean_rate_pct.is_some_and(|pct| pct < 100.0);
                actions.push(UiAction::InsightsDrillHistory {
                    day: Some(pt.date.clone()),
                    category: insights_ui.category_filter,
                    fixes_only,
                    query: None,
                });
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn render_active_days_kpi(
    ui: &mut Ui,
    p: &Palette,
    rep: &InsightsSnapshot,
    insights_ui: &InsightsUiState,
    series: &[crate::insights::DailyMetricPoint],
    dates: &[&str],
    card_min_h: f32,
    actions: &mut Vec<UiAction>,
) {
    widgets::elevated_card(ui, p, false, Margin::symmetric(10, 9), |ui| {
        ui.set_width(ui.available_width());
        if card_min_h > 0.0 {
            ui.set_min_height(card_min_h);
        }
        let win_desc = match rep.active_window_days {
            Some(7) => "last 7 days",
            Some(30) => "last 30 days",
            _ => "all time",
        };
        render_kpi_header(
            ui,
            p,
            "ACTIVE DAYS",
            &format!(
                "Active dictation days in {win_desc}. Longest streak: {} days.",
                rep.longest_streak_days
            ),
        );
        ui.add_space(2.0);
        let day_unit = if rep.active_days_in_window == 1 {
            "day"
        } else {
            "days"
        };
        render_kpi_value(ui, p, &format!("{} {day_unit}", rep.active_days_in_window));
        ui.add_space(4.0);
        let streak_txt = format!("{}d streak", rep.current_streak_days);
        let streak_tint = if rep.current_streak_days > 0 {
            Some(p.green)
        } else {
            None
        };
        render_kpi_delta_line(ui, p, &streak_txt, streak_tint, win_desc);
        ui.add_space(6.0);
        let vals: Vec<Option<f32>> = series
            .iter()
            .map(|d| (d.dictations > 0).then_some(d.dictations as f32))
            .collect();
        if let Some(idx) = paint_mini_histogram(ui, p, &vals, dates, p.accent, 34.0, |v| {
            let n = v.round() as u32;
            if n == 1 {
                "1 dictation".to_owned()
            } else {
                format!("{n} dictations")
            }
        }) {
            if let Some(pt) = series.get(idx) {
                actions.push(UiAction::InsightsDrillHistory {
                    day: Some(pt.date.clone()),
                    category: insights_ui.category_filter,
                    fixes_only: false,
                    query: None,
                });
            }
        }
    });
}

fn paint_mini_histogram(
    ui: &mut Ui,
    p: &Palette,
    values: &[Option<f32>],
    dates: &[&str],
    bar_col: Color32,
    height: f32,
    fmt_val: impl Fn(f32) -> String,
) -> Option<usize> {
    let avail_w = ui.available_width().max(60.0);
    let (rect, mut resp) = ui.allocate_exact_size(vec2(avail_w, height), Sense::click());
    let painter = ui.painter();

    let baseline_y = rect.bottom() - 1.0;
    painter.line_segment(
        [pos2(rect.left(), baseline_y), pos2(rect.right(), baseline_y)],
        Stroke::new(1.0_f32, p.line_soft()),
    );

    if values.is_empty() {
        return None;
    }

    let n = values.len();
    let gap = if avail_w < 140.0 { 1.0 } else { 1.5 };
    let bar_w = ((rect.width() - gap * (n.saturating_sub(1)) as f32) / n as f32).max(1.5);
    let max_v = values
        .iter()
        .flatten()
        .copied()
        .filter(|v| v.is_finite() && *v > 0.0)
        .fold(0.0_f32, f32::max);
    let max_h = (height - 4.0).max(8.0);
    let zero_tick_col = blend(p.surface2, p.line, 0.45);
    let rest_col = Color32::from_rgba_unmultiplied(bar_col.r(), bar_col.g(), bar_col.b(), 205);

    let bar_at_pos = |pos: Pos2| -> Option<usize> {
        if !rect.contains(pos) {
            return None;
        }
        let step = bar_w + gap;
        let idx = ((pos.x - rect.left()) / step).floor() as isize;
        (idx >= 0 && (idx as usize) < n).then_some(idx as usize)
    };

    let hovered_idx = resp.hover_pos().and_then(bar_at_pos);

    for (i, &val_opt) in values.iter().enumerate() {
        let x0 = rect.left() + i as f32 * (bar_w + gap);
        let x1 = (x0 + bar_w).min(rect.right());
        if x1 <= x0 {
            continue;
        }
        let is_hovered = hovered_idx == Some(i);
        if let Some(val) = val_opt.filter(|v| v.is_finite()) {
            let bh = if val > 0.0 && max_v > 0.0 {
                ((val / max_v) * max_h).clamp(4.0, max_h)
            } else {
                4.0
            };
            let br = Rect::from_min_max(pos2(x0, baseline_y - bh), pos2(x1, baseline_y));
            painter.rect_filled(
                br,
                CornerRadius::same(1),
                if is_hovered { p.fg } else { rest_col },
            );
        } else {
            let br = Rect::from_min_max(pos2(x0, baseline_y - 2.0), pos2(x1, baseline_y));
            painter.rect_filled(
                br,
                CornerRadius::same(1),
                if is_hovered { p.muted } else { zero_tick_col },
            );
        }
    }

    if let Some(idx) = hovered_idx {
        let date = dates.get(idx).copied().unwrap_or("");
        match values.get(idx).copied().flatten().filter(|v| v.is_finite()) {
            Some(v) => {
                resp = resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(format!("{date} - {} (click to view in History)", fmt_val(v)));
            }
            None => {
                resp = resp.on_hover_text(format!("{date} - No activity"));
            }
        }
    }

    if resp.clicked() {
        let idx = resp.interact_pointer_pos().and_then(bar_at_pos).or(hovered_idx);
        idx.filter(|&i| values.get(i).and_then(|v| *v).is_some())
    } else {
        None
    }
}

fn segmented_bar_corner_radius(idx: usize, count: usize, outer: u8, inner: u8) -> CornerRadius {
    let left = if idx == 0 { outer } else { inner };
    let right = if idx + 1 == count { outer } else { inner };
    CornerRadius {
        nw: left,
        ne: right,
        sw: left,
        se: right,
    }
}

fn compute_storage_segment_widths(
    total_w: f32,
    gap: f32,
    min_w: f32,
    values: &[u64],
) -> Vec<f32> {
    let count = values.len();
    if count == 0 || total_w <= 0.0 {
        return Vec::new();
    }
    let sum: u64 = values.iter().copied().sum();
    if sum == 0 {
        return vec![0.0; count];
    }
    let eff_min = min_w.min((total_w - gap * (count.saturating_sub(1)) as f32).max(0.0) / count as f32);
    let usable_w = (total_w - (count.saturating_sub(1)) as f32 * gap).max(0.0);
    let mut widths = Vec::with_capacity(count);
    let mut used = 0.0_f32;
    for (idx, &bytes) in values.iter().enumerate() {
        let rem_avail = (total_w - used).max(0.0);
        if idx + 1 == count {
            widths.push(rem_avail);
            break;
        }
        let rem_segs = count - 1 - idx;
        let reserve = rem_segs as f32 * (eff_min + gap);
        let max_here = (rem_avail - reserve).max(0.0);
        let frac = bytes as f32 / sum as f32;
        let w = (usable_w * frac).max(eff_min).min(max_here);
        widths.push(w);
        used += w + gap;
    }
    widths
}

fn paint_storage_breakdown_bar(ui: &mut Ui, p: &Palette, st: &ModelStorageSummary) {
    let avail_w = ui.available_width().max(60.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(avail_w, 34.0), Sense::hover());
    let painter = ui.painter();

    let bar_rect = Rect::from_min_size(pos2(rect.left(), rect.top() + 4.0), vec2(rect.width(), 8.0));
    painter.rect_filled(bar_rect, CornerRadius::same(4), p.surface2);

    let segments = [
        ("Speech", st.speech_bytes, p.accent),
        ("Local AI", st.local_ai_bytes, p.green),
        ("Runtimes", st.runtime_bytes, p.amber),
    ];

    if st.total_bytes > 0 {
        const SEG_GAP: f32 = 2.0;
        let active_segs: Vec<(&str, u64, Color32)> =
            segments.into_iter().filter(|(_, b, _)| *b > 0).collect();
        let seg_count = active_segs.len();
        let vals: Vec<u64> = active_segs.iter().map(|(_, b, _)| *b).collect();
        let widths = compute_storage_segment_widths(bar_rect.width(), SEG_GAP, 4.0, &vals);
        let mut cur_x = bar_rect.left();
        for (idx, ((_, _, col), w)) in active_segs.into_iter().zip(widths).enumerate() {
            let w = w.min((bar_rect.right() - cur_x).max(0.0));
            if w > 0.5 {
                let seg_r = Rect::from_min_size(pos2(cur_x, bar_rect.top()), vec2(w, bar_rect.height()));
                painter.rect_filled(
                    seg_r,
                    segmented_bar_corner_radius(idx, seg_count, 4, 1),
                    col,
                );
                cur_x += w + SEG_GAP;
            }
        }
    }

    // Compact legend line below the bar
    let legend_y = bar_rect.bottom() + 11.0;
    let mut lx = rect.left();
    for (lbl, bytes, col) in [
        ("Speech", st.speech_bytes, p.accent),
        ("AI", st.local_ai_bytes, p.green),
        ("RT", st.runtime_bytes, p.amber),
    ] {
        let text = format!("{lbl} {}", format_bytes_short(bytes));
        let galley = ui.fonts(|f| f.layout_no_wrap(text, FontId::proportional(10.0), p.muted));
        if lx + 9.0 + galley.size().x > rect.right() + 2.0 {
            break;
        }
        painter.circle_filled(pos2(lx + 3.0, legend_y), 3.0, col);
        let gw = galley.size().x;
        painter.galley(pos2(lx + 8.0, legend_y - galley.size().y * 0.5), galley, p.muted);
        lx += 14.0 + gw;
    }

    let ai_line = st
        .active_local_ai_label
        .as_deref()
        .unwrap_or("None active");
    resp.on_hover_text(format!(
        "Speech: {} ({})\nLocal AI: {} ({})\nRuntimes: {}",
        format_bytes_human(st.speech_bytes),
        st.active_speech_label,
        format_bytes_human(st.local_ai_bytes),
        ai_line,
        format_bytes_human(st.runtime_bytes)
    ));
}

fn render_vocabulary_triage_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    rep: &InsightsSnapshot,
    insights_ui: &InsightsUiState,
    actions: &mut Vec<UiAction>,
) {
    let top = ui.cursor().min;
    let total_rem = rep.triage_total_count.max(rep.triage_candidates.len());
    let saved_count = view.dictionary.entries.len();
    let dismissed_count = view.settings.vocab_dismissed.len();
    let can_undo = insights_ui.vocab_undo.is_some();
    let (badge_txt, badge_tint) = if total_rem > 0 {
        (format!("{total_rem} to review"), Some(p.accent))
    } else {
        ("All caught up".to_owned(), Some(p.green))
    };

    widgets::frame_titled_badge(
        ui,
        p,
        "Vocabulary",
        &badge_txt,
        badge_tint,
        false,
        |ui| {
            ui.set_width(ui.available_width());
            if let Some(cand) = rep.triage_candidates.first() {
                // Row 1: Hero term (or wrong -> right) + category badge + right-aligned N/M
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let tag = if cand.is_correction {
                        "Correction"
                    } else {
                        cand.category.map_or("Spoken", |c| c.short_label())
                    };
                    let session_total = insights_ui.vocab_session_reviewed.saturating_add(total_rem);
                    let current_idx = insights_ui.vocab_session_reviewed.saturating_add(1).min(session_total);
                    let counter_txt = format!("{current_idx}/{session_total}");
                    let tag_font = FontId::new(11.5, FontFamily::Name("semibold".into()));
                    let tag_w = ui
                        .fonts(|f| f.layout_no_wrap(tag.to_owned(), tag_font, p.muted).size().x)
                        + 20.0;
                    let counter_w = ui
                        .fonts(|f| {
                            f.layout_no_wrap(counter_txt.clone(), FontId::monospace(11.5), p.faint)
                                .size()
                                .x
                        })
                        + 10.0;
                    let hero_size = if cand.wrong.is_some() { 16.5_f32 } else { 17.0_f32 };
                    let hero_font = FontId::new(hero_size, FontFamily::Name("semibold".into()));
                    let avail = ui.available_width();
                    let max_hero_w = (avail - tag_w - counter_w - 16.0).max(60.0);
                    if let Some(wrong) = cand.wrong.as_deref() {
                        let wrong_w = ui
                            .fonts(|f| f.layout_no_wrap(wrong.to_owned(), hero_font.clone(), p.muted).size().x)
                            .ceil();
                        let term_w = ui
                            .fonts(|f| f.layout_no_wrap(cand.term.clone(), hero_font.clone(), p.fg).size().x)
                            .ceil();
                        let arrow_w = 18.0_f32;
                        let natural_w = wrong_w + arrow_w + term_w + 8.0;
                        let hero_w = natural_w.min(max_hero_w);
                        let part_max = ((hero_w - arrow_w - 8.0) * 0.5).max(24.0);
                        ui.allocate_ui_with_layout(
                            vec2(hero_w, 22.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                ui.set_max_width(hero_w);
                                ui.allocate_ui_with_layout(
                                    vec2(wrong_w.min(part_max), 22.0),
                                    Layout::left_to_right(Align::Center),
                                    |ui| {
                                        ui.add(
                                            Label::new(
                                                RichText::new(wrong)
                                                    .font(hero_font.clone())
                                                    .color(p.muted),
                                            )
                                            .truncate(),
                                        );
                                    },
                                );
                                let (ar, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                let cy = ar.center().y;
                                let stroke = Stroke::new(1.5_f32, p.muted);
                                ui.painter().line_segment(
                                    [pos2(ar.left() + 1.5, cy), pos2(ar.right() - 2.0, cy)],
                                    stroke,
                                );
                                ui.painter().line_segment(
                                    [pos2(ar.right() - 5.5, cy - 3.5), pos2(ar.right() - 2.0, cy)],
                                    stroke,
                                );
                                ui.painter().line_segment(
                                    [pos2(ar.right() - 5.5, cy + 3.5), pos2(ar.right() - 2.0, cy)],
                                    stroke,
                                );
                                ui.add(
                                    Label::new(
                                        RichText::new(&cand.term)
                                            .font(hero_font.clone())
                                            .color(p.fg),
                                    )
                                    .truncate(),
                                );
                            },
                        );
                    } else {
                        let natural_hero_w = ui
                            .fonts(|f| f.layout_no_wrap(cand.term.clone(), hero_font.clone(), p.fg).size().x)
                            .ceil();
                        let hero_w = natural_hero_w.min(max_hero_w);
                        ui.allocate_ui_with_layout(
                            vec2(hero_w, 22.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.set_max_width(hero_w);
                                ui.add(
                                    Label::new(RichText::new(&cand.term).font(hero_font).color(p.fg))
                                        .truncate(),
                                );
                            },
                        );
                    }
                    widgets::badge(ui, p, tag, if cand.is_correction { Some(p.accent) } else { None });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(counter_txt)
                                .font(FontId::monospace(11.5))
                                .color(p.faint),
                        );
                    });
                });

                ui.add_space(4.0);

                // Row 2: Context caption + clickable See uses
                let freq_word = if cand.is_correction { "Fixed" } else { "Heard" };
                let where_note = cand
                    .category
                    .map(|c| format!(" in {}", c.short_label()))
                    .unwrap_or_default();
                let date_note = if cand.first_used != "--" {
                    format!(" · {}", cand.first_used)
                } else {
                    String::new()
                };
                let ctx_line = format!("{freq_word} {}x{where_note}{date_note}", cand.frequency);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(RichText::new(ctx_line).size(12.0).color(p.muted));
                    let see_resp = ui
                        .add(
                            Label::new(
                                RichText::new("See uses")
                                    .size(12.0)
                                    .underline()
                                    .color(p.fg),
                            )
                            .sense(Sense::click()),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Filter History to dictations containing this term");
                    if see_resp.clicked() {
                        actions.push(UiAction::InsightsDrillHistory {
                            day: None,
                            category: insights_ui.category_filter,
                            fixes_only: false,
                            query: Some(cand.term.clone()),
                        });
                    }
                });

                ui.add_space(10.0);

                // Row 3: Compact Half-Width Action Row (Add, Ignore, Undo, N saved)
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if widgets::primary_btn(ui, p, "Add", true)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Add to Dictionary (Y)")
                        .clicked()
                    {
                        actions.push(UiAction::VocabTriageAccept(cand.clone()));
                    }
                    if widgets::secondary_btn(ui, p, "Ignore", true)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Ignore this suggestion (N)")
                        .clicked()
                    {
                        actions.push(UiAction::VocabTriageDismiss(cand.clone()));
                    }
                    if can_undo
                        && widgets::ghost_btn(ui, p, "Undo", true)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Undo last vocabulary action (Z)")
                            .clicked()
                    {
                        actions.push(UiAction::VocabTriageUndo);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let saved_resp = ui
                            .add(
                                Label::new(
                                    RichText::new(format!("{saved_count} saved"))
                                        .size(11.8)
                                        .underline()
                                        .color(p.muted),
                                )
                                .sense(Sense::click()),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Open Dictionary to browse or edit saved terms");
                        if saved_resp.clicked() {
                            actions.push(UiAction::GoDictionaryTab(DictionaryTab::Dictionary));
                        }
                    });
                });
            } else {
                let empty_msg = match rep.active_filter {
                    Some(cat) => format!(
                        "All caught up in {} - {saved_count} terms active in Dictionary.",
                        cat.short_label()
                    ),
                    None => format!(
                        "All caught up - {saved_count} terms active in Dictionary."
                    ),
                };
                ui.add(Label::new(RichText::new(empty_msg).size(12.2).color(p.muted)).wrap());
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    if widgets::secondary_btn(ui, p, "Open Dictionary", true)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        actions.push(UiAction::GoDictionaryTab(DictionaryTab::Dictionary));
                    }
                    if dismissed_count > 0
                        && widgets::ghost_btn(
                            ui,
                            p,
                            &format!("Reset {dismissed_count} ignored"),
                            true,
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        actions.push(UiAction::ClearDismissedVocab);
                    }
                    if can_undo
                        && widgets::ghost_btn(ui, p, "Undo", true)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                    {
                        actions.push(UiAction::VocabTriageUndo);
                    }
                    if rep.active_filter.is_some()
                        && widgets::ghost_btn(ui, p, "All Apps", true)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                    {
                        actions.push(UiAction::InsightsSetCategoryFilter(None));
                    }
                });
            }
        },
    );
    let rect = Rect::from_min_max(top, pos2(ui.max_rect().right(), ui.cursor().top()));
    view.tour_registry.track_rect("insights.vocabulary", ui, rect);
}

fn paint_checkmark(painter: &egui::Painter, center: Pos2, r: f32, color: Color32) {
    let p0 = pos2(center.x - r * 0.75, center.y + r * 0.05);
    let p1 = pos2(center.x - r * 0.15, center.y + r * 0.65);
    let p2 = pos2(center.x + r * 0.85, center.y - r * 0.6);
    let st = Stroke::new(1.6_f32, color);
    painter.line_segment([p0, p1], st);
    painter.line_segment([p1, p2], st);
}

fn apps_used(rep: &InsightsSnapshot) -> u32 {
    if rep.all_total_apps_used > 0 || rep.active_filter.is_some() {
        rep.all_total_apps_used
    } else {
        rep.total_apps_used
    }
}

/// All 7 kinds of apps with their words, dictations and share, the most words first.
fn usage_rows(rep: &InsightsSnapshot) -> Vec<(AppCategory, u64, u64, f32)> {
    let source_cats = if !rep.all_app_categories.is_empty() {
        &rep.all_app_categories
    } else {
        &rep.app_categories
    };
    let mut by_cat: HashMap<AppCategory, (u64, u64, f32)> = HashMap::new();
    for c in source_cats {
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
    rows
}

fn render_desktop_usage_card(
    ui: &mut Ui,
    p: &Palette,
    rep: &InsightsSnapshot,
    insights_ui: &mut InsightsUiState,
    actions: &mut Vec<UiAction>,
) {
    let apps_count = apps_used(rep);
    widgets::elevated_card(ui, p, false, Margin::symmetric(14, 12), |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Desktop usage").size(14.5).strong().color(p.fg));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                widgets::badge(
                    ui,
                    p,
                    &format!("TOTAL APPS USED  {apps_count}"),
                    None,
                );
            });
        });
        ui.add_space(8.0);

        let rows = usage_rows(rep);

        let max_pct = rows
            .iter()
            .map(|r| r.3)
            .fold(0.0_f32, f32::max)
            .max(1.0);

        for (idx, (cat, words, dicts, share_pct)) in rows.into_iter().enumerate() {
            if idx > 0 {
                ui.add_space(7.0);
            }
            let is_selected = insights_ui.category_filter == Some(cat);
            let pct_rounded = share_pct.clamp(0.0, 100.0).round() as u32;
            let bar_col = p.folder_dot((idx % 5) as u8);
            ui.horizontal(|ui| {
                let lbl_resp = ui
                    .add(
                        Label::new(
                            RichText::new(cat.label())
                                .size(12.5)
                                .strong()
                                .color(if is_selected {
                                    p.accent
                                } else if words > 0 {
                                    p.fg
                                } else {
                                    p.muted
                                }),
                        )
                        .sense(Sense::click()),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Click to filter Insights by this category");
                if lbl_resp.clicked() {
                    push_category_filter(actions, is_selected, cat);
                }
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
            let (bar_rect, bar_resp) = ui.allocate_exact_size(vec2(bar_w, 6.0), Sense::click());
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
            let clicked = bar_resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(format!(
                    "{}: {} words ({:.1}%, {} dictations) - click to filter",
                    cat.label(),
                    format_u64_commas(words),
                    share_pct,
                    dicts
                ))
                .clicked();
            if clicked {
                push_category_filter(actions, is_selected, cat);
            }
        }
    });
}

/// The last 16 weeks, one square a day. `most` is how large a square may get.
fn heatmap_grid(
    ui: &mut Ui,
    p: &Palette,
    rep: &InsightsSnapshot,
    insights_ui: &mut InsightsUiState,
    actions: &mut Vec<UiAction>,
    most: f32,
) {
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
    let layout = heatmap_layout_up_to(ui.available_width(), cols, 7, most);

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
        if most > 15.0 {
            // The new page: the keyboard and a screen reader can pick a day too.
            resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, is_selected, &tip));
            if resp.has_focus() {
                ui.painter().rect_stroke(cell_rect.expand(1.0), CornerRadius::same(cell_radius), Stroke::new(2.0_f32, p.fg), StrokeKind::Outside);
            }
        }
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
            insights_ui.selected_day = Some(date.clone());
        }
        if cells
            .iter()
            .any(|c| c.date == date && (c.words > 0 || c.dictations > 0))
        {
            actions.push(UiAction::InsightsDrillHistory {
                day: Some(date),
                category: insights_ui.category_filter,
                fixes_only: false,
                query: None,
            });
        }
    }
}

fn render_streak_heatmap_card(
    ui: &mut Ui,
    p: &Palette,
    rep: &InsightsSnapshot,
    insights_ui: &mut InsightsUiState,
    actions: &mut Vec<UiAction>,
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

        heatmap_grid(ui, p, rep, insights_ui, actions, 15.0);
        let cells = &rep.heatmap_16w;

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
    actions: &mut Vec<UiAction>,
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
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::clickable_badge(ui, p, "Open Meetings", None)
                    .on_hover_text("Jump to Meetings workspace")
                    .clicked()
                {
                    actions.push(UiAction::GoPage(crate::app::Page::Meetings));
                }
            });
        });
        ui.add_space(10.0);

        let metrics = [
            ("MEETINGS", format_u64_commas(rep.meeting_count)),
            ("DURATION", format_minutes_human(rep.meeting_minutes)),
            ("AVERAGE", format_minutes_human(avg_mins)),
        ];

        let gap = 8.0_f32;
        if ui.available_width() >= 270.0 {
            let col_w = ((ui.available_width() - gap * 2.0) / 3.0).max(74.0);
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
                        if widgets::secondary_btn(ui, p, "Cancel", true).clicked() {
                            actions.push(UiAction::VoiceProfileCancelNarrative);
                        }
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
                if insights_ui.generating_narrative
                    && widgets::secondary_btn(ui, p, "Cancel", true).clicked()
                {
                    actions.push(UiAction::VoiceProfileCancelNarrative);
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
    let has_ai_raw = !cache.narrative.trim().is_empty();
    let archetype_matches =
        cache.archetype_id.is_empty() || cache.archetype_id == profile.archetype.id();
    let has_ai = has_ai_raw && archetype_matches;
    let is_outdated =
        has_ai && cache.generated_unix > 0 && !cache.is_fresh_for(profile, crate::storage::now_unix());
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
    if has_ai {
        let model_part = (!cache.model_used.trim().is_empty())
            .then(|| format!("Generated locally with {}", cache.model_used.trim()));
        let stale_part = is_outdated
            .then_some("Outdated · click Refresh Narrative to include recent dictations");
        let meta = match (model_part, stale_part) {
            (Some(m), Some(s)) => Some(format!("{m}  ·  {s}")),
            (Some(m), None) => Some(m),
            (None, Some(s)) => Some(s.to_owned()),
            (None, None) => None,
        };
        if let Some(caption) = meta {
            ui.add_space(4.0);
            ui.label(RichText::new(caption).size(11.2).color(p.faint));
        }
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
    crate::formatting::format_grouped_u64(n)
}

fn format_milestone_short(words: u64) -> String {
    if words >= 1_000 && words % 1_000 == 0 {
        format!("{}k", words / 1_000)
    } else {
        format_u64_commas(words)
    }
}

fn format_bytes_human(bytes: u64) -> String {
    if bytes == 0 {
        return "0 MB".to_owned();
    }
    const GB: f64 = 1_000_000_000.0;
    const MB: f64 = 1_000_000.0;
    const KB: f64 = 1_000.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        format!("{} MB", (b / MB).round() as u64)
    } else if b >= KB {
        format!("{} KB", (b / KB).round() as u64)
    } else {
        format!("{bytes} B")
    }
}

fn format_bytes_short(bytes: u64) -> String {
    if bytes == 0 {
        return "0".to_owned();
    }
    const GB: f64 = 1_000_000_000.0;
    const MB: f64 = 1_000_000.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.1}G", b / GB)
    } else if b >= MB {
        format!("{}M", (b / MB).round().max(1.0) as u64)
    } else {
        "<1M".to_owned()
    }
}

fn format_time_saved_headline(mins: f64) -> String {
    if !mins.is_finite() || mins <= 0.05 {
        return "0 min".to_owned();
    }
    if mins >= 60.0 {
        format!("{:.1} hrs", mins / 60.0)
    } else {
        format!("{} min", mins.round().max(1.0) as u64)
    }
}

fn shorten_model_name(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return "Default".to_owned();
    }
    if trimmed.contains("Parakeet") {
        return "Parakeet 0.6B".to_owned();
    }
    trimmed
        .split('(')
        .next()
        .unwrap_or(trimmed)
        .trim()
        .to_owned()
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
        let snap_report = crate::insights::compute_insights_with_options(
            &entries,
            MeetingStats {
                meeting_count: 3,
                meeting_minutes: 75.0,
            },
            None,
            "2026-11-30 15:00",
            1_796_050_800,
            crate::insights::InsightsComputeOptions {
                dictionary: &[crate::dictionary::DictionaryEntry {
                    id: 1,
                    wrong: "ship faster".into(),
                    right: "Ship faster".into(),
                    source: crate::dictionary::DictSource::Manual,
                    hits: 4,
                    created_unix: 1_795_900_000,
                    ..Default::default()
                }],
                snippets: &[crate::snippets::Snippet {
                    trigger: "sig".into(),
                    expansion: "Best, Cam".into(),
                    enabled: true,
                    created_unix: 1_796_000_000,
                    ..Default::default()
                }],
                model_storage: ModelStorageSummary {
                    speech_bytes: 640_000_000,
                    local_ai_bytes: 980_000_000,
                    runtime_bytes: 120_000_000,
                    total_bytes: 1_740_000_000,
                    active_speech_label: "Parakeet Unified English 0.6B".into(),
                    active_local_ai_label: Some("Qwen 2.5 1.5B".into()),
                },
                ..Default::default()
            },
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
            meeting_summarizing: false,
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
            feature_options_open: None,
            engine_popover_open: None,
        };

        let mut insights_ui = InsightsUiState::default();
        let mut history_ui = HistoryUiState::default();
        let mut actions = Vec::new();

        for (tab, size, check_bottom) in [
            (InsightsTab::Overview, vec2(900.0, 1800.0), true),
            (InsightsTab::Overview, vec2(680.0, 2200.0), true),
            (InsightsTab::Overview, vec2(480.0, 760.0), false),
            (InsightsTab::Overview, vec2(480.0, 2800.0), true),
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
                    !t.contains('✓') && !t.contains('▾') && !t.contains('▴') && !t.contains('▪'),
                    "Unicode tofu character found in Insights UI: {t:?}"
                );
            }
            match tab {
                InsightsTab::Overview => {
                    assert!(tour_registry.rect_of("insights.overview").is_some());
                    for kpi in [
                        "TOTAL WORDS",
                        "DICTATION SPEED",
                        "CLEAN RATE",
                        "TIME SAVED",
                    ] {
                        assert!(
                            texts.iter().any(|t| t.contains(kpi)),
                            "missing primary KPI heading {kpi} at {size:?}"
                        );
                    }
                    assert!(texts.iter().any(|t| t == "SYSTEM"));
                    if check_bottom {
                        assert!(texts.iter().any(|t| t.contains("Vocabulary")));
                        assert!(
                            texts.iter().any(|t| t.contains("Across your meetings")),
                            "missing 'Across your meetings' at {size:?}; texts tail={:?}",
                            &texts[texts.len().saturating_sub(12)..]
                        );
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
                            render_streak_heatmap_card(ui, &p, &snap, &mut ui_state, &mut Vec::new());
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

    #[test]
    fn insights_vocab_triage_and_light_dark_overview_render_cleanly() {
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

        let entries = vec![
            HistoryEntry {
                when: "2026-11-30 10:00".into(),
                unix: 1_796_032_800,
                raw: "test GraphiteDesk and GraphiteDesk".into(),
                cleaned: "Test GraphiteDesk and GraphiteDesk.".into(),
                seconds: 3.0,
                app_name: "Cursor".into(),
                ..Default::default()
            },
        ];
        let stores = crate::ui::test_stores();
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
        let tour_registry = crate::tour::TourRegistry::new();
        let vp = compute_voice_profile(&entries, &[]);
        let vp_cache = crate::voice_profile::VoiceProfileCache::default();

        for theme in ThemeId::ALL {
            let p = theme.palette();
            crate::theme::apply(&ctx, &p, 1.0);
            let snap_report = crate::insights::compute_insights_with_options(
                &entries,
                MeetingStats::default(),
                None,
                "2026-12-01 12:00",
                1_796_148_000,
                crate::insights::InsightsComputeOptions {
                    window_days: Some(30),
                    ..Default::default()
                },
            );
            assert!(snap_report.triage_candidates.iter().any(|c| c.term == "GraphiteDesk"));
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
                meeting_summarizing: false,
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
                feature_options_open: None,
                engine_popover_open: None,
            };
            let mut ui_state = InsightsUiState {
                show_all_kpis: true,
                ..Default::default()
            };
            let mut actions = Vec::new();
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(920.0, 1200.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_filter_bar(ui, &p, &snap_report, &mut ui_state, &mut actions, false);
                        render_kpi_group(ui, &p, &snap_report, &ui_state, &mut actions, ui.available_width(), &PRIMARY_KPI_CARDS);
                        render_system_activity_strip(ui, &p, &snap_report, &mut ui_state, &mut actions, false);
                        render_kpi_group(ui, &p, &snap_report, &ui_state, &mut actions, ui.available_width(), &SECONDARY_KPI_CARDS);
                        render_vocabulary_triage_card(ui, &p, &view, &snap_report, &ui_state, &mut actions);
                    });
                },
            );
            let mut texts = Vec::new();
            for clipped in &out.shapes {
                collect_texts(&clipped.shape, &mut texts);
            }
            assert!(
                texts.iter().any(|t| t == "GraphiteDesk"),
                "candidate term should render cleanly for {theme:?}"
            );
            assert!(texts.iter().any(|t| t == "ACTIVE SNIPPETS"));
        }
    }

    fn find_text_center(shape: &Shape, needle: &str) -> Option<Pos2> {
        match shape {
            Shape::Text(t) if t.galley.text() == needle => {
                Some(t.pos + t.galley.size() * 0.5)
            }
            Shape::Vec(v) => v.iter().find_map(|s| find_text_center(s, needle)),
            _ => None,
        }
    }

    #[test]
    fn insights_clickable_controls_and_empty_clean_rate_work() {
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

        let stores = crate::ui::test_stores();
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
        let tour_registry = crate::tour::TourRegistry::new();

        // 1. Empty history Clean Rate must show "--" and "No dictations yet", never "0 edits needed".
        let empty_rep = crate::insights::compute_insights_with_options(
            &[],
            MeetingStats::default(),
            None,
            "2026-12-07 12:00",
            0,
            crate::insights::InsightsComputeOptions::default(),
        );
        let vp_empty = compute_voice_profile(&[], &[]);
        let vp_cache = crate::voice_profile::VoiceProfileCache::default();
        let empty_view = UiView {
            page: crate::app::Page::Insights,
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
            meeting_summarizing: false,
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
            insights_report: &empty_rep,
            voice_profile: &vp_empty,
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
            feature_options_open: None,
            engine_popover_open: None,
        };
        let mut ui_state = InsightsUiState::default();
        let mut actions = Vec::new();
        let empty_out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(920.0, 900.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_kpi_group(ui, &p, &empty_rep, &ui_state, &mut actions, ui.available_width(), &PRIMARY_KPI_CARDS);
                });
            },
        );
        let mut empty_texts = Vec::new();
        for c in &empty_out.shapes {
            collect_texts(&c.shape, &mut empty_texts);
        }
        assert!(empty_texts.iter().any(|t| t == "No dictations yet"));
        assert!(!empty_texts.iter().any(|t| t == "0 edits needed"));
        assert!(!empty_texts.iter().any(|t| t == "accuracy"));

        // A misheard name left unchanged counts as zero recorded fixes.
        let unchanged = crate::insights::compute_insights_with_options(
            &[HistoryEntry {
                when: "2026-12-05 10:00".into(),
                unix: 1_796_464_800,
                raw: "Send this to Jon".into(),
                ..Default::default()
            }],
            MeetingStats::default(),
            None,
            "2026-12-07 12:00",
            0,
            crate::insights::InsightsComputeOptions::default(),
        );
        assert_eq!(unchanged.deltas.clean_rate_pct, Some(100.0));
        let out = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                render_kpi_group(ui, &p, &unchanged, &ui_state, &mut actions, ui.available_width(), &PRIMARY_KPI_CARDS);
            });
        });
        let mut labels = Vec::new();
        for shape in &out.shapes {
            collect_texts(&shape.shape, &mut labels);
        }
        assert!(labels.iter().any(|t| t == "No fixes recorded"), "{labels:?}");
        assert!(labels.iter().any(|t| t == "CLEAN RATE"));
        assert!(!labels.iter().any(|t| t == "accuracy" || t == "0 edits needed"));

        // 2. Click-simulation across Snippets, Models, All 8 charts, Open Meetings, Add, Ignore, Undo.
        let entries = vec![
            HistoryEntry {
                when: "2026-12-05 10:00".into(),
                unix: 1_796_464_800,
                raw: "test GraphiteDesk and GraphiteDesk".into(),
                cleaned: "Test GraphiteDesk and GraphiteDesk.".into(),
                seconds: 4.0,
                app_name: "Cursor".into(),
                ..Default::default()
            },
        ];
        let rep = crate::insights::compute_insights_with_options(
            &entries,
            MeetingStats::default(),
            None,
            "2026-12-07 12:00",
            0,
            crate::insights::InsightsComputeOptions {
                window_days: Some(30),
                snippets: &[crate::snippets::Snippet {
                    trigger: "sig".into(),
                    expansion: "Best".into(),
                    enabled: true,
                    ..Default::default()
                }],
                ..Default::default()
            },
        );
        let mut view = empty_view;
        view.insights_report = &rep;
        ui_state.vocab_undo = Some(crate::ui::VocabTriageUndoRecord::DismissedTerm("CUDA".into()));

        let render_frame = |ui_state: &mut InsightsUiState, events: Vec<egui::Event>| {
            let mut frame_actions = Vec::new();
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(920.0, 1400.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_system_activity_strip(ui, &p, &rep, ui_state, &mut frame_actions, false);
                        render_vocabulary_triage_card(ui, &p, &view, &rep, ui_state, &mut frame_actions);
                        render_meetings_summary_card(ui, &p, &rep, &mut frame_actions);
                    });
                },
            );
            (out, frame_actions)
        };

        let click_label = |ui_state: &mut InsightsUiState, label: &str| -> Vec<UiAction> {
            let (out, _) = render_frame(ui_state, Vec::new());
            let center = out
                .shapes
                .iter()
                .find_map(|c| find_text_center(&c.shape, label))
                .unwrap_or_else(|| panic!("missing clickable label {label:?}"));
            let events = vec![
                egui::Event::PointerMoved(center),
                egui::Event::PointerButton {
                    pos: center,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: center,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ];
            let (_, emitted) = render_frame(ui_state, events);
            emitted
        };

        assert!(click_label(&mut ui_state, "Snippets: 1")
            .iter()
            .any(|a| matches!(a, UiAction::GoDictionaryTab(DictionaryTab::Snippets))));
        assert!(click_label(&mut ui_state, "Models")
            .iter()
            .any(|a| matches!(a, UiAction::GoSettingsSection(SettingsSection::VoiceAi))));
        let _ = click_label(&mut ui_state, "All 8 charts");
        assert!(ui_state.show_all_kpis, "All 8 charts click must toggle show_all_kpis");
        assert!(click_label(&mut ui_state, "Open Meetings")
            .iter()
            .any(|a| matches!(a, UiAction::GoPage(crate::app::Page::Meetings))));
        assert!(click_label(&mut ui_state, "Add")
            .iter()
            .any(|a| matches!(a, UiAction::VocabTriageAccept(c) if c.term == "GraphiteDesk")));
        assert!(click_label(&mut ui_state, "Ignore")
            .iter()
            .any(|a| matches!(a, UiAction::VocabTriageDismiss(c) if c.term == "GraphiteDesk")));
        assert!(click_label(&mut ui_state, "Undo")
            .iter()
            .any(|a| matches!(a, UiAction::VocabTriageUndo)));

        // 3. Clicking 7d/All in render_window_segmented must NOT pre-mutate insights_ui.range_days
        // before UiAction::InsightsSetWindowDays is processed.
        let mut win_state = InsightsUiState::default();
        let (out_seg, _) = {
            let mut a = Vec::new();
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(920.0, 200.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_filter_bar(ui, &p, &rep, &mut win_state, &mut a, false);
                    });
                },
            );
            (out, a)
        };
        let seven_d_center = out_seg
            .shapes
            .iter()
            .find_map(|c| find_text_center(&c.shape, "7d"))
            .expect("missing 7d segment");
        let mut win_actions = Vec::new();
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(920.0, 200.0))),
                events: vec![
                    egui::Event::PointerMoved(seven_d_center),
                    egui::Event::PointerButton {
                        pos: seven_d_center,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::PointerButton {
                        pos: seven_d_center,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_filter_bar(ui, &p, &rep, &mut win_state, &mut win_actions, false);
                });
            },
        );
        assert_eq!(win_state.range_days, 30, "render_window_segmented must not pre-mutate range_days");
        assert!(win_actions
            .iter()
            .any(|a| matches!(a, UiAction::InsightsSetWindowDays(7))));
    }

    #[test]
    fn segmented_bar_corner_radius_keeps_outer_round_and_inner_crisp() {
        assert_eq!(
            segmented_bar_corner_radius(0, 1, 4, 1),
            CornerRadius { nw: 4, ne: 4, sw: 4, se: 4 }
        );
        assert_eq!(
            segmented_bar_corner_radius(0, 2, 4, 1),
            CornerRadius { nw: 4, ne: 1, sw: 4, se: 1 }
        );
        assert_eq!(
            segmented_bar_corner_radius(1, 2, 4, 1),
            CornerRadius { nw: 1, ne: 4, sw: 1, se: 4 }
        );
        assert_eq!(
            segmented_bar_corner_radius(0, 3, 4, 1),
            CornerRadius { nw: 4, ne: 1, sw: 4, se: 1 }
        );
        assert_eq!(
            segmented_bar_corner_radius(1, 3, 4, 1),
            CornerRadius { nw: 1, ne: 1, sw: 1, se: 1 }
        );
        assert_eq!(
            segmented_bar_corner_radius(2, 3, 4, 1),
            CornerRadius { nw: 1, ne: 4, sw: 1, se: 4 }
        );
    }

    #[test]
    fn vocab_triage_counter_and_remaining_count_reflect_uncapped_total_and_progress() {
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

        let stores = crate::ui::test_stores();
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
        let tour_registry = crate::tour::TourRegistry::new();
        let vp_empty = compute_voice_profile(&[], &[]);
        let vp_cache = crate::voice_profile::VoiceProfileCache::default();

        let rep = InsightsSnapshot {
            triage_candidates: (1..=25)
                .map(|i| crate::insights::VocabTriageCandidate {
                    term: format!("Term{i:02}"),
                    wrong: None,
                    suggestion_id: None,
                    category: Some(AppCategory::Other),
                    frequency: 3,
                    first_used: "Dec 3, 2026".into(),
                    is_correction: false,
                })
                .collect(),
            triage_total_count: 30,
            ..InsightsSnapshot::default()
        };

        let view = UiView {
            page: crate::app::Page::Insights,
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
            meeting_summarizing: false,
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
            insights_report: &rep,
            voice_profile: &vp_empty,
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
            feature_options_open: None,
            engine_popover_open: None,
        };

        let ui_state = InsightsUiState {
            vocab_session_reviewed: 2,
            ..InsightsUiState::default()
        };
        let mut actions = Vec::new();
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(460.0, 400.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_vocabulary_triage_card(ui, &p, &view, &rep, &ui_state, &mut actions);
                });
            },
        );
        let mut texts = Vec::new();
        for c in &out.shapes {
            collect_texts(&c.shape, &mut texts);
        }
        assert!(texts.iter().any(|t| t == "30 to review"), "got texts: {texts:?}");
        assert!(texts.iter().any(|t| t == "3/32"), "got texts: {texts:?}");
    }

    #[test]
    fn storage_breakdown_segments_never_overflow_bar_width() {
        for (total_w, vals) in [
            (180.0_f32, vec![670_u64 * 1024 * 1024, 2700 * 1024 * 1024, 30 * 1024 * 1024]),
            (200.0_f32, vec![100_u64, 5_000_000_000, 100]),
            (60.0_f32, vec![1_u64, 1_000_000_000, 1]),
        ] {
            let gap = 2.0_f32;
            let widths = compute_storage_segment_widths(total_w, gap, 4.0, &vals);
            assert_eq!(widths.len(), vals.len());
            let mut cur_x = 0.0_f32;
            for (idx, w) in widths.iter().enumerate() {
                assert!(*w >= 0.0, "negative width {w} for {vals:?}");
                assert!(
                    cur_x + *w <= total_w + 0.01,
                    "segment {idx} overflowed bar ({} > {total_w}) for {vals:?}",
                    cur_x + *w
                );
                cur_x += *w + gap;
            }
        }
    }

    #[test]
    fn system_strip_dynamic_width_and_two_column_overview_render_cleanly() {
        // Width gate scales dynamically with content instead of a fixed 820px cutoff.
        assert!(!system_strip_fits_single_row(820.0, 560.0, 260.0));
        assert!(system_strip_fits_single_row(840.0, 560.0, 260.0));
        assert!(system_strip_fits_single_row(700.0, 440.0, 240.0));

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

        let stores = crate::ui::test_stores();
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
        let tour_registry = crate::tour::TourRegistry::new();
        let vp_empty = compute_voice_profile(&[], &[]);
        let vp_cache = crate::voice_profile::VoiceProfileCache::default();
        let rep = InsightsSnapshot::default();

        let view = UiView {
            page: crate::app::Page::Insights,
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
            meeting_summarizing: false,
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
            insights_report: &rep,
            voice_profile: &vp_empty,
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
            feature_options_open: None,
            engine_popover_open: None,
        };

        let mut insights_ui = InsightsUiState::default();
        let mut actions = Vec::new();
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(880.0, 900.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_overview_tab(ui, &p, &view, &mut insights_ui, &mut actions);
                });
            },
        );
        let mut texts = Vec::new();
        for c in &out.shapes {
            collect_texts(&c.shape, &mut texts);
        }
        assert!(texts.iter().any(|t| t == "SYSTEM"));
        assert!(texts.iter().any(|t| t == "Vocabulary"));
        assert!(texts.iter().any(|t| t == "Desktop usage"));
        assert!(texts.iter().any(|t| t == "Across your meetings"));
    }
}
