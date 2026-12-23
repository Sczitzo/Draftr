//! Pure-Rust native egui renderers for the Local Meeting Notetaker and History screens.

use crate::meeting::{MeetingNote, Speaker, TranscriptTurn};
use crate::meeting_qa::{self, RetrievedPassage};
use crate::scratchpad::FolderScope;
use crate::storage::HistoryEntry;
use crate::theme::{blend, Palette};
use crate::ui::widgets::{self, Icon};
use crate::ui::{
    HistoryGrouping, HistoryUiState, MeetingUiState, SettingsSection, UiAction, UiView,
    MEETING_ASK_INPUT_ID, MEETING_LIVE_NOTES_ID, MEETING_TEMPLATE_INSTR_ID,
};
use eframe::egui::{
    self, pos2, vec2, Align, Color32, ComboBox, CornerRadius, FontFamily, FontId, Frame,
    Id, Label, Layout, Margin, Rect, Response, RichText, ScrollArea, Sense, Stroke,
    StrokeKind, TextEdit, Ui,
};
use std::time::Duration;

mod page;
mod said;

const HISTORY_PAGE_SIZE: usize = 100;
const LONG_ENTRY_CHAR_LIMIT: usize = 420;
const LONG_ENTRY_PREVIEW_CHARS: usize = 380;
pub const HISTORY_SEARCH_ID: &str = "history_search_input";
pub const MEETINGS_SEARCH_ID: &str = "meetings_search_input";

const MEETINGS_SPLIT_MIN_W: f32 = 720.0;
const MEETINGS_LIST_PANE_W: f32 = 248.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum MeetingDetailTab {
    Summary,
    MyNotes,
    Transcript,
}

impl MeetingDetailTab {
    const ALL: [Self; 3] = [Self::Summary, Self::MyNotes, Self::Transcript];
}

pub(crate) fn meetings_uses_split_view(avail_w: f32, hide_list: bool) -> bool {
    avail_w >= MEETINGS_SPLIT_MIN_W && !hide_list
}

/// Find the transcript turn index best matching a cited timestamp (in seconds):
/// picks the latest turn starting at or before `target_secs`, or the nearest turn
/// if `target_secs` precedes the first turn.
pub(crate) fn find_best_turn_for_timestamp(
    turns: &[TranscriptTurn],
    target_secs: u64,
) -> Option<usize> {
    if turns.is_empty() {
        return None;
    }
    let mut best_le: Option<(usize, u64)> = None;
    let mut closest: (usize, u64) = (0, u64::MAX);
    for (idx, turn) in turns.iter().enumerate() {
        let secs = turn.start_ms / 1000;
        if secs <= target_secs {
            match best_le {
                None => best_le = Some((idx, secs)),
                Some((_, prev_s)) if secs >= prev_s => best_le = Some((idx, secs)),
                _ => {}
            }
        }
        let dist = secs.abs_diff(target_secs);
        if dist < closest.1 {
            closest = (idx, dist);
        }
    }
    Some(best_le.map_or(closest.0, |(idx, _)| idx))
}

/// Resolve which `(meeting_id, timestamp_secs)` a clicked `[MM:SS]` citation pill
/// should jump to, matching single-meeting Q&A, cross-meeting BM25 passages, or fallback note.
pub(crate) fn resolve_citation_jump(
    citation_secs: u64,
    qa_meeting_id: Option<u64>,
    passages: &[RetrievedPassage],
    notes: &[MeetingNote],
    selected_meeting_id: Option<u64>,
) -> Option<(u64, u64)> {
    if let Some(mid) = qa_meeting_id {
        if notes.iter().any(|n| n.id == mid) {
            return Some((mid, citation_secs));
        }
    }
    if let Some(best_p) = passages
        .iter()
        .filter(|p| notes.iter().any(|n| n.id == p.meeting_id))
        .min_by_key(|p| p.timestamp_secs.abs_diff(citation_secs))
    {
        return Some((best_p.meeting_id, citation_secs));
    }
    if let Some(sel) = selected_meeting_id {
        if notes.iter().any(|n| n.id == sel) {
            return Some((sel, citation_secs));
        }
    }
    notes.first().map(|n| (n.id, citation_secs))
}

/// Apply a citation jump directly to `MeetingUiState` and egui per-card tab memory so
/// the target meeting opens its `Transcript` tab and highlights/scrolls to `target_secs`.
fn trigger_citation_jump(
    ctx: &egui::Context,
    state: &mut MeetingUiState,
    meeting_id: u64,
    target_secs: u64,
) {
    state.selected_meeting_id = Some(meeting_id);
    state.compact_detail_open = true;
    state.jump_to_timestamp_secs = Some(target_secs);
    state.expanded_transcripts.insert(meeting_id.to_string());
    // Clear folder filter if the target meeting belongs to a different folder so it is visible.
    if let Some(ref active_folder) = state.selected_folder_id {
        if let Some(note) = state.notes.iter().find(|n| n.id == meeting_id) {
            if note.folder_id.as_deref() != Some(active_folder.as_str()) {
                state.selected_folder_id = None;
            }
        }
    }
    ctx.data_mut(|d| {
        d.insert_temp(Id::new(("meeting_card_tab", meeting_id)), MeetingDetailTab::Transcript);
        d.insert_temp(Id::new(("meeting_jump_scrolled", meeting_id)), Option::<u64>::None);
    });
}

pub(crate) fn matches_all_tokens(haystack: &str, query: &str) -> bool {
    let tokens = crate::ui::query_tokens(query);
    if tokens.is_empty() {
        return true;
    }
    let hay = haystack.to_lowercase();
    tokens.iter().all(|tok| hay.contains(tok))
}

fn paint_timer_pill(ui: &mut Ui, p: &Palette, timer_text: &str, active: bool) {
    let fill = if active {
        blend(p.surface, p.rec, 0.16)
    } else {
        p.bg
    };
    let stroke = if active {
        p.rec.gamma_multiply(0.55)
    } else {
        p.line_soft()
    };
    let fg = if active { p.rec } else { p.fg };
    let galley = ui.fonts(|f| {
        f.layout_no_wrap(timer_text.to_owned(), FontId::monospace(13.0), fg)
    });
    let size = vec2(galley.size().x + 18.0, 28.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
    ui.painter()
        .rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.0_f32, stroke), StrokeKind::Inside);
    ui.painter().galley(
        pos2(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        fg,
    );
}

fn paint_back_arrow(painter: &egui::Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let s = Stroke::new(1.6_f32, color);
    painter.line_segment([pos2(c.x - 4.0, c.y), pos2(c.x + 4.5, c.y)], s);
    painter.line_segment([pos2(c.x - 4.0, c.y), pos2(c.x - 0.5, c.y - 3.5)], s);
    painter.line_segment([pos2(c.x - 4.0, c.y), pos2(c.x - 0.5, c.y + 3.5)], s);
}

fn paint_sidebar_pane_icon(painter: &egui::Painter, rect: Rect, color: Color32, list_visible: bool) {
    let r = Rect::from_center_size(rect.center(), vec2(13.0, 11.0));
    let s = Stroke::new(1.3_f32, color);
    painter.rect_stroke(r, CornerRadius::same(2), s, StrokeKind::Inside);
    let split_x = r.left() + 4.5;
    painter.line_segment([pos2(split_x, r.top() + 1.0), pos2(split_x, r.bottom() - 1.0)], s);
    if list_visible {
        let left_fill = Rect::from_min_max(pos2(r.left() + 1.5, r.top() + 1.5), pos2(split_x - 0.5, r.bottom() - 1.5));
        painter.rect_filled(left_fill, CornerRadius::same(1), color.gamma_multiply(0.45));
    }
}

fn paint_chevron(painter: &egui::Painter, rect: Rect, color: Color32, expanded: bool) {
    let c = rect.center();
    let s = Stroke::new(1.5_f32, color);
    if expanded {
        painter.line_segment([pos2(c.x - 3.5, c.y - 1.5), pos2(c.x, c.y + 2.0)], s);
        painter.line_segment([pos2(c.x, c.y + 2.0), pos2(c.x + 3.5, c.y - 1.5)], s);
    } else {
        painter.line_segment([pos2(c.x - 1.5, c.y - 3.5), pos2(c.x + 2.0, c.y)], s);
        painter.line_segment([pos2(c.x + 2.0, c.y), pos2(c.x - 1.5, c.y + 3.5)], s);
    }
}

fn paint_three_dots(painter: &egui::Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    for dx in [-4.5_f32, 0.0, 4.5] {
        painter.circle_filled(pos2(c.x + dx, c.y), 1.4, color);
    }
}

fn icon_text_ghost_btn(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    paint_lead: impl FnOnce(&egui::Painter, Rect, Color32),
) -> Response {
    let font = FontId::new(12.5, FontFamily::Name("semibold".into()));
    let galley = ui.fonts(|f| f.layout_no_wrap(label.to_owned(), font, p.muted));
    let w = 22.0 + galley.size().x + 14.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let fg = if resp.hovered() { p.fg } else { p.muted };
    let fill = if resp.hovered() {
        p.surface2
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(7),
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Inside,
        );
    }
    let icon_rect = Rect::from_min_size(pos2(rect.left() + 6.0, rect.center().y - 7.0), vec2(14.0, 14.0));
    paint_lead(ui.painter(), icon_rect, fg);
    ui.painter().galley(
        pos2(rect.left() + 24.0, rect.center().y - galley.size().y * 0.5),
        galley,
        fg,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn render_level_meter_bar(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    level: f32,
    active_col: Color32,
    muted_badge: Option<&str>,
) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(RichText::new(label).size(11.8).strong().color(p.muted));
            if let Some(badge_txt) = muted_badge {
                widgets::badge(ui, p, badge_txt, Some(p.amber));
            }
        });
        let bar_w = ui.available_width().max(90.0);
        let (rect, _) = ui.allocate_exact_size(vec2(bar_w, 8.0), Sense::hover());
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), p.surface2);
        let norm = (level * 4.2).clamp(0.0, 1.0);
        if norm > 0.01 {
            let fill_rect = Rect::from_min_size(rect.min, vec2(rect.width() * norm, rect.height()));
            ui.painter()
                .rect_filled(fill_rect, CornerRadius::same(4), active_col);
        }
    });
}

/// Render the local-first Meeting Notetaker screen (Adaptive Option 2A: Precision Capture Bar,
/// Full-Canvas Live Notepad Studio during recording, and 2-pane Split / 1-pane Drill-Down Reader).
pub fn render_meetings(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut MeetingUiState,
    actions: &mut Vec<UiAction>,
) {
    if state.active || state.summarizing || state.skill_running || view.meeting_qa.running {
        ui.ctx().request_repaint_after(Duration::from_millis(80));
    }

    if state.selected_template_id.trim().is_empty() {
        state.selected_template_id = "general-sync".to_owned();
    }

    if view.settings.new_pages() {
        page::render(ui, p, view, state, actions);
        return;
    }

    let is_live = state.active || state.summarizing;
    let avail_w = ui.available_width().max(260.0);
    if is_live {
        view.tour_registry.register("meetings.busy", ui.available_rect_before_wrap());
    }

    // 1. Top Precision Capture Bar (idle) or Live Studio return strip
    if !is_live || state.browse_archive_during_live {
        render_meetings_top_bar(ui, p, view, state, is_live, actions);
    }

    // 2. Inline status banners: Ready banner + 1-step Delete Undo banner
    if let Some(ready_id) = state.ready_banner_note_id {
        if state.notes.iter().any(|n| n.id == ready_id) {
            ui.add_space(6.0);
            Frame::default()
                .fill(p.info_banner_fill())
                .stroke(Stroke::new(1.0_f32, blend(p.line_soft(), p.green, 0.55)))
                .corner_radius(CornerRadius::same(9))
                .inner_margin(Margin::symmetric(12, 7))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                        ui.label(
                            RichText::new("New meeting summary ready")
                                .size(12.6)
                                .strong()
                                .color(p.fg),
                        );
                        if widgets::primary_btn(ui, p, "View", true).clicked() {
                            state.selected_meeting_id = Some(ready_id);
                            state.compact_detail_open = true;
                            state.ready_banner_note_id = None;
                        }
                        if widgets::ghost_btn(ui, p, "Dismiss", true).clicked() {
                            state.ready_banner_note_id = None;
                        }
                    });
                });
        } else {
            state.ready_banner_note_id = None;
        }
    }

    if let Some(ref deleted) = state.last_deleted_note {
        let deleted_title = if deleted.title.trim().is_empty() {
            "Untitled meeting".to_owned()
        } else {
            deleted.title.trim().to_owned()
        };
        ui.add_space(6.0);
        let mut dismiss_undo = false;
        Frame::default()
            .fill(blend(p.surface, p.amber, if p.dark { 0.14 } else { 0.10 }))
            .stroke(Stroke::new(1.0_f32, blend(p.line_soft(), p.amber, 0.55)))
            .corner_radius(CornerRadius::same(9))
            .inner_margin(Margin::symmetric(12, 7))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                    ui.label(
                        RichText::new(format!("Deleted \"{deleted_title}\""))
                            .size(12.6)
                            .strong()
                            .color(p.fg),
                    );
                    if widgets::secondary_btn(ui, p, "Undo", true).clicked() {
                        actions.push(UiAction::MeetingUndoDelete);
                    }
                    if widgets::ghost_btn(ui, p, "Dismiss", true).clicked() {
                        dismiss_undo = true;
                    }
                });
            });
        if dismiss_undo {
            state.last_deleted_note = None;
        }
    }

    // 3. Full-Canvas Live Notepad Studio when actively recording/summarizing
    if is_live && !state.browse_archive_during_live {
        render_live_notepad_studio(ui, p, view, state, actions);
        return;
    }

    // 4. Optional Ask-a-Meeting drawer (when opened or active)
    let show_ask = state.ask_drawer_open
        || view.meeting_qa.running
        || !view.meeting_qa.answer.is_empty()
        || view.meeting_qa.error.is_some();
    if show_ask && !state.notes.is_empty() {
        ui.add_space(8.0);
        render_ask_meeting_drawer(ui, p, view, state, actions);
    }

    ui.add_space(8.0);

    // 5. Empty archive onboarding state
    if state.notes.is_empty() {
        let empty_left = ui.cursor().min.x;
        let empty_top = ui.cursor().min.y;
        let empty_w = ui.available_width();
        widgets::elevated_card(ui, p, false, Margin::symmetric(20, 22), |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(10.0);
                let (icon_rect, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
                widgets::draw_icon(ui.painter(), icon_rect, Icon::Meetings, p.accent);
                ui.add_space(10.0);
                ui.label(
                    RichText::new("Bot-free local meeting notes")
                        .size(16.0)
                        .strong()
                        .color(p.fg),
                );
                ui.add_space(6.0);
                ui.add(
                    Label::new(
                        RichText::new(
                            "Capture your microphone and system audio with zero meeting bots. Jot notes live while talking, and Draftr turns them into a private local summary, action checklist, and searchable transcript.",
                        )
                        .size(13.0)
                        .line_height(Some(19.5))
                        .color(p.muted),
                    )
                    .wrap(),
                );
                ui.add_space(12.0);
                let start = widgets::primary_btn(ui, p, "Start first meeting", !is_live);
                view.tour_registry.track("meetings.list", &start);
                if start.clicked() {
                    actions.push(UiAction::MeetingStart);
                }
                ui.add_space(8.0);
            });
        });
        let empty_rect = Rect::from_min_size(
            pos2(empty_left, empty_top),
            vec2(empty_w, (ui.cursor().min.y - empty_top).max(160.0)),
        );
        view.tour_registry.register("meetings.empty", empty_rect);
        view.tour_registry.track_rect("meetings.reader", ui, empty_rect);
        return;
    }

    // 6. Compute filtered meeting indices & keep selection valid
    let filter = state.filter.trim().to_owned();
    let folder_filter = state.selected_folder_id.clone();
    let (matched_indices, selected_idx) = matched_meetings(state);

    if selected_idx.is_none() {
        view.tour_registry.register("meetings.filtered", ui.available_rect_before_wrap());
    }
    let use_split = meetings_uses_split_view(avail_w, state.hide_list);
    let can_resummarize = !state.active && !state.summarizing;
    let body_h = (ui.available_height() - 10.0).max(240.0);

    if use_split {
        let gap = 12.0_f32;
        let list_w = MEETINGS_LIST_PANE_W.min((avail_w * 0.34).max(210.0));
        let reader_w = (avail_w - list_w - gap).max(360.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.allocate_ui_with_layout(vec2(list_w, body_h), Layout::top_down(Align::Min), |ui| {
                ui.set_width(list_w);
                ui.set_max_width(list_w);
                render_meetings_list_pane(
                    ui,
                    p,
                    view,
                    state,
                    &matched_indices,
                    body_h,
                    is_live,
                    actions,
                );
            });
            ui.allocate_ui_with_layout(vec2(reader_w, body_h), Layout::top_down(Align::Min), |ui| {
                ui.set_width(reader_w);
                ui.set_max_width(reader_w);
                if let Some(sel_i) = selected_idx {
                    render_meeting_detail_reader(
                        ui,
                        p,
                        view,
                        state,
                        sel_i,
                        can_resummarize,
                        true,
                        matched_indices.len(),
                        body_h,
                        actions,
                    );
                } else {
                    let r = ui.scope(|ui| {
                        render_meetings_no_match_card(ui, p, state, &filter, folder_filter.is_some());
                    });
                    view.tour_registry.track("meetings.reader", &r.response);
                }
            });
        });
    } else {
        // Narrow (< 720 px) or focused Reader (`hide_list` on wide view): clean 1-pane Drill-Down
        let show_reader = (state.hide_list && avail_w >= MEETINGS_SPLIT_MIN_W)
            || state.compact_detail_open
            || state.jump_to_timestamp_secs.is_some();
        if show_reader {
            if let Some(sel_i) = selected_idx {
                render_meeting_detail_reader(
                    ui,
                    p,
                    view,
                    state,
                    sel_i,
                    can_resummarize,
                    avail_w >= MEETINGS_SPLIT_MIN_W,
                    matched_indices.len(),
                    body_h,
                    actions,
                );
            } else {
                state.compact_detail_open = false;
                let r = ui.scope(|ui| {
                    render_meetings_list_pane(
                        ui,
                        p,
                        view,
                        state,
                        &matched_indices,
                        body_h,
                        is_live,
                        actions,
                    );
                });
                view.tour_registry.track("meetings.reader", &r.response);
            }
        } else {
            render_meetings_list_pane(
                ui,
                p,
                view,
                state,
                &matched_indices,
                body_h,
                is_live,
                actions,
            );
        }
    }
}

/// The meetings that match the search and folder, and the open one. Keeps the open one among them.
fn matched_meetings(state: &mut MeetingUiState) -> (Vec<usize>, Option<usize>) {
    let filter = state.filter.trim();
    let folder = state.selected_folder_id.as_deref();
    let matched: Vec<usize> = state
        .notes
        .iter()
        .enumerate()
        .filter(|(_, note)| folder.is_none_or(|id| note.folder_id.as_deref() == Some(id)) && meeting_matches_query(note, filter))
        .map(|(i, _)| i)
        .collect();
    let selected = state
        .selected_meeting_id
        .and_then(|id| matched.iter().copied().find(|&i| state.notes[i].id == id))
        .or_else(|| matched.first().copied());
    if let Some(i) = selected {
        state.selected_meeting_id = Some(state.notes[i].id);
    }
    (matched, selected)
}

fn render_meetings_top_bar(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut MeetingUiState,
    is_live: bool,
    actions: &mut Vec<UiAction>,
) {
    let deck_rect = widgets::machined_bezel_frame(
        ui,
        p,
        state.active,
        true,
        Margin::symmetric(12, 10),
        |ui| {
            if is_live {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                    let dot_col = if state.active { p.rec } else { p.amber };
                    let (dot_r, _) = ui.allocate_exact_size(vec2(12.0, 28.0), Sense::hover());
                    ui.painter().circle_filled(dot_r.center(), 4.2, dot_col);
                    let lbl = if state.active {
                        "Recording in progress"
                    } else {
                        "Summarizing meeting..."
                    };
                    ui.label(RichText::new(lbl).size(13.2).strong().color(p.fg));
                    paint_timer_pill(ui, p, &format_timer(state.elapsed_secs), state.active);
                    if widgets::primary_btn(ui, p, "Return to Live Studio", true).clicked() {
                        state.browse_archive_during_live = false;
                    }
                    if state.active && widgets::secondary_btn(ui, p, "Stop & summarize", true).clicked() {
                        state.browse_archive_during_live = false;
                        actions.push(UiAction::MeetingStopAndSummarize);
                    }
                });
                return;
            }

            let timer_text = format_timer(state.elapsed_secs);
            let source_label = if state.include_system_audio {
                "System audio: On"
            } else {
                "System audio: Off"
            };
            let current_tmpl_name = view
                .meeting_templates
                .iter()
                .find(|t| t.id == state.selected_template_id)
                .map(|t| t.name.as_str())
                .unwrap_or("General Sync");
            let tmpl_text = format!("Template: {current_tmpl_name}");
            let combo_w = (ui.available_width() - 24.0).clamp(180.0, 224.0);

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                if widgets::primary_btn(ui, p, "Start meeting", true).clicked() {
                    state.browsed_other_during_live = false;
                    actions.push(UiAction::MeetingStart);
                }

                paint_timer_pill(ui, p, &timer_text, false);

                crate::ui::feature_options::render_feature_options_trigger(
                    ui,
                    p,
                    view,
                    crate::ui::FeatureWindow::Meetings,
                    false,
                    actions,
                );
                // Separate archive questions without taking another row from the saved meeting.
                if !state.notes.is_empty() {
                    ui.separator();
                    let ask_label = if state.ask_drawer_open { "Hide Ask" } else { "Ask all meetings" };
                    if widgets::secondary_btn(ui, p, ask_label, true).clicked() {
                        state.ask_drawer_open = !state.ask_drawer_open;
                        if state.ask_drawer_open {
                            state.ask_all_meetings = true;
                        }
                    }
                }
            });

            // Give setup its own lane. In Compact, place the engine chips on
            // a full-width continuation rather than squeezing their labels.
            ui.add_space(6.0);
            let compact_setup = ui.available_width() < 590.0;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
                widgets::bounded_combo(
                    ui,
                    "meeting_capture_template",
                    &tmpl_text,
                    Some(&tmpl_text),
                    combo_w,
                    |ui| {
                        for tmpl in view.meeting_templates {
                            let selected = state.selected_template_id == tmpl.id;
                            ui.horizontal(|ui| {
                                let resp = ui
                                    .selectable_label(selected, &tmpl.name)
                                    .on_hover_text(&tmpl.description);
                                if resp.clicked() {
                                    state.selected_template_id = tmpl.id.clone();
                                }
                                if !tmpl.builtin {
                                    let (xr, xresp) =
                                        ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                                    widgets::draw_close_x(
                                        ui.painter(),
                                        xr,
                                        if xresp.hovered() { p.rec } else { p.muted },
                                    );
                                    if xresp
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .on_hover_text("Delete custom template")
                                        .clicked()
                                    {
                                        actions.push(UiAction::MeetingDeleteCustomTemplate(
                                            tmpl.id.clone(),
                                        ));
                                    }
                                }
                            });
                        }
                        ui.separator();
                        if ui.button("+ Custom template...").clicked() {
                            state.custom_template_open = true;
                        }
                    },
                );

                let pill_resp =
                    audio_source_pill(ui, p, source_label, state.include_system_audio, true);
                if pill_resp.clicked() {
                    let next = !state.include_system_audio;
                    state.include_system_audio = next;
                    actions.push(UiAction::MeetingToggleSystemAudio(next));
                }

                if !compact_setup {
                    crate::ui::feature_options::render_engine_quick_chips(
                        ui, p, view, crate::ui::FeatureWindow::Meetings, true, true, actions,
                    );
                }
            });
            if compact_setup {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
                    crate::ui::feature_options::render_engine_quick_chips(
                        ui, p, view, crate::ui::FeatureWindow::Meetings, true, true, actions,
                    );
                });
            }

            let status = state.status_text.trim();
            if !status.is_empty() {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(status).size(12.2).color(p.muted));
                    let lower = status.to_ascii_lowercase();
                    if lower.contains("local ai") || lower.contains("ollama") {
                        if widgets::ghost_btn(ui, p, "Open Voice & AI Settings", true).clicked() {
                            actions.push(UiAction::GoSettingsSection(SettingsSection::VoiceAi));
                        }
                    }
                });
            }

            if state.custom_template_open {
                ui.add_space(10.0);
                render_custom_template_creator(ui, p, state, actions);
            }
        },
    );
    view.tour_registry.register("meetings.record", deck_rect);
    if view.tour_registry.requested_reveal() == Some("meetings.record") {
        view.tour_registry.clear_reveal();
        ui.scroll_to_rect(deck_rect, Some(Align::Center));
    }
}

fn render_live_notepad_studio(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut MeetingUiState,
    actions: &mut Vec<UiAction>,
) {
    let dot_color = if state.active { p.rec } else { p.amber };
    let dot_pulse = ((view.time_secs * 3.6).sin() as f32 * 0.5 + 0.5).clamp(0.0, 1.0);
    let deck_rect = widgets::machined_bezel_frame(
        ui,
        p,
        state.active,
        true,
        Margin::symmetric(14, 12),
        |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                if state.summarizing {
                    ui.add(egui::Spinner::new().size(15.0).color(p.amber));
                } else {
                    let (dot_r, _) = ui.allocate_exact_size(vec2(14.0, 28.0), Sense::hover());
                    ui.painter().circle_filled(
                        dot_r.center(),
                        4.5 + dot_pulse * 2.0,
                        dot_color.gamma_multiply(0.28),
                    );
                    ui.painter().circle_filled(dot_r.center(), 4.0, dot_color);
                }
                let heading = if state.active {
                    "Live Meeting Studio"
                } else {
                    "Finalizing & Summarizing..."
                };
                ui.label(RichText::new(heading).size(15.0).strong().color(p.fg));
                paint_timer_pill(ui, p, &format_timer(state.elapsed_secs), state.active);

                if state.active {
                    if widgets::primary_btn(ui, p, "Stop & summarize", true).clicked() {
                        actions.push(UiAction::MeetingStopAndSummarize);
                    }
                }
                if widgets::danger_btn(ui, p, "Cancel", true).clicked() {
                    actions.push(UiAction::MeetingCancel);
                }
                if !state.notes.is_empty() {
                    let browse_lbl = format!("Browse past meetings ({})", state.notes.len());
                    if widgets::ghost_btn(ui, p, &browse_lbl, true).clicked() {
                        state.browse_archive_during_live = true;
                        state.browsed_other_during_live = true;
                    }
                }
            });

            let status = state.status_text.trim();
            if !status.is_empty() {
                ui.add_space(6.0);
                ui.label(RichText::new(status).size(12.3).color(p.muted));
            }

            if state.active {
                ui.add_space(10.0);
                let meters_w = ui.available_width();
                let mic_muted_badge = state
                    .mic_muted_for_dictation
                    .then_some("Muted in meeting while dictating");
                if meters_w >= 460.0 {
                    let half = (meters_w - 14.0) * 0.5;
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 14.0;
                        ui.allocate_ui_with_layout(
                            vec2(half, 34.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                render_level_meter_bar(
                                    ui,
                                    p,
                                    "Microphone",
                                    state.mic_level,
                                    p.green,
                                    mic_muted_badge,
                                );
                            },
                        );
                        ui.allocate_ui_with_layout(
                            vec2(half, 34.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                let sys_badge = (!state.include_system_audio).then_some("Off");
                                render_level_meter_bar(
                                    ui,
                                    p,
                                    "System audio",
                                    if state.include_system_audio {
                                        state.system_level
                                    } else {
                                        0.0
                                    },
                                    p.accent,
                                    sys_badge,
                                );
                            },
                        );
                    });
                } else {
                    render_level_meter_bar(
                        ui,
                        p,
                        "Microphone",
                        state.mic_level,
                        p.green,
                        mic_muted_badge,
                    );
                    ui.add_space(6.0);
                    let sys_badge = (!state.include_system_audio).then_some("Off");
                    render_level_meter_bar(
                        ui,
                        p,
                        "System audio",
                        if state.include_system_audio {
                            state.system_level
                        } else {
                            0.0
                        },
                        p.accent,
                        sys_badge,
                    );
                }
            }
        },
    );
    view.tour_registry.register("meetings.record", deck_rect);

    ui.add_space(10.0);

    // Granola-style Live Notepad filling the canvas
    let transcript_reserve = if state.live_transcript_open { 176.0 } else { 44.0 };
    let pad_h = (ui.available_height() - transcript_reserve - 16.0).clamp(140.0, 520.0);
    widgets::elevated_card(ui, p, false, Margin::symmetric(14, 12), |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Live Notepad").size(13.8).strong().color(p.fg));
            ui.label(
                RichText::new("Woven into your AI summary when you stop")
                    .size(11.8)
                    .color(p.faint),
            );
        });
        ui.add_space(6.0);
        let rows = ((pad_h - 46.0) / 20.0).floor().clamp(5.0, 22.0) as usize;
        let resp = ui.add(
            TextEdit::multiline(&mut state.live_notes)
                .id(Id::new(MEETING_LIVE_NOTES_ID))
                .interactive(state.active)
                .desired_rows(rows)
                .desired_width(ui.available_width())
                .hint_text("Jot key decisions, names, or follow-ups while the meeting runs..."),
        );
        if resp.changed() {
            actions.push(UiAction::MeetingSetLiveNotes(state.live_notes.clone()));
        }
    });

    ui.add_space(8.0);

    // Collapsible Live Transcript peek
    Frame::default()
        .fill(p.card_fill())
        .stroke(Stroke::new(1.0_f32, p.line_soft()))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let chunks = state.live_segments.len();
            let lbl = if chunks == 0 {
                "Live transcript (chunks appear every ~25s)".to_owned()
            } else if chunks == 1 {
                "Live transcript (1 segment captured)".to_owned()
            } else {
                format!("Live transcript ({chunks} segments captured)")
            };
            let expanded = state.live_transcript_open;
            if icon_text_ghost_btn(ui, p, &lbl, |painter, rect, col| {
                paint_chevron(painter, rect, col, expanded);
            })
            .clicked()
            {
                state.live_transcript_open = !state.live_transcript_open;
            }
            if state.live_transcript_open {
                ui.add_space(6.0);
                ScrollArea::vertical()
                    .id_salt("meeting_live_transcript_scroll")
                    .max_height(120.0)
                    .auto_shrink([false, false])
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        if state.live_segments.is_empty() {
                            ui.label(
                                RichText::new(
                                    "Listening... First live transcript chunk appears after ~25 seconds of speech.",
                                )
                                .size(12.2)
                                .italics()
                                .color(p.muted),
                            );
                        } else {
                            for seg in &state.live_segments {
                                let who = match (seg.speaker, seg.speaker_id) {
                                    (Speaker::Microphone, _) => "You".to_owned(),
                                    (Speaker::SystemAudio, None) => "System".to_owned(),
                                    (Speaker::SystemAudio, Some(n)) => format!("Speaker {n}"),
                                };
                                let ts = format_segment_ts(seg.start_ms);
                                ui.add(
                                    Label::new(
                                        RichText::new(format!("[{ts}] {who}: {}", seg.text.trim()))
                                            .size(12.4)
                                            .color(p.fg),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(3.0);
                            }
                        }
                    });
            }
        });
}

fn render_meetings_no_match_card(
    ui: &mut Ui,
    p: &Palette,
    state: &mut MeetingUiState,
    filter: &str,
    has_folder: bool,
) {
    widgets::elevated_card(ui, p, false, Margin::symmetric(16, 16), |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(8.0);
            let msg = if !filter.is_empty() {
                format!("No meetings match \"{filter}\"")
            } else {
                "No meetings in this folder yet".to_owned()
            };
            ui.label(RichText::new(msg).size(14.0).strong().color(p.fg));
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if !filter.is_empty() && widgets::secondary_btn(ui, p, "Clear search", true).clicked() {
                    state.filter.clear();
                }
                if has_folder && widgets::secondary_btn(ui, p, "Show all meetings", true).clicked() {
                    state.selected_folder_id = None;
                }
            });
            ui.add_space(8.0);
        });
    });
}

#[allow(clippy::too_many_arguments)]
fn render_meetings_list_pane(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut MeetingUiState,
    matched_indices: &[usize],
    pane_h: f32,
    is_live: bool,
    actions: &mut Vec<UiAction>,
) {
    let pane_top_y = ui.cursor().min.y;
    // Search box (Ctrl+F focuses)
    let search_frame = Frame::default()
        .fill(p.card_fill())
        .stroke(Stroke::new(1.0_f32, p.line_soft()))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 5))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (icon_rect, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                widgets::draw_icon(ui.painter(), icon_rect, Icon::Search, p.faint);

                let clear_reserve = if state.filter.is_empty() { 4.0 } else { 26.0 };
                let input_w = (ui.available_width() - clear_reserve).max(80.0);
                ui.add(
                    TextEdit::singleline(&mut state.filter)
                        .id(Id::new(MEETINGS_SEARCH_ID))
                        .hint_text("Search meetings... (Ctrl+F)")
                        .frame(false)
                        .desired_width(input_w),
                );
                if !state.filter.is_empty() {
                    let (xr, xresp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                    widgets::draw_close_x(
                        ui.painter(),
                        xr,
                        if xresp.hovered() { p.fg } else { p.muted },
                    );
                    if xresp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Clear search")
                        .clicked()
                    {
                        state.filter.clear();
                    }
                }
            });
        });
    let list_anchor = search_frame.response.rect;
    view.tour_registry.register("meetings.list", list_anchor);
    if view.tour_registry.requested_reveal() == Some("meetings.list") {
        view.tour_registry.clear_reveal();
        ui.scroll_to_rect(list_anchor, Some(Align::Center));
    }

    ui.add_space(6.0);
    render_meetings_folders_bar(ui, p, view, state, actions);
    ui.add_space(6.0);

    let total = state.notes.len();
    let shown = matched_indices.len();
    let count_lbl = if shown == total {
        if total == 1 {
            "1 meeting".to_owned()
        } else {
            format!("{total} meetings")
        }
    } else {
        format!("{shown} of {total} meetings")
    };
    ui.label(RichText::new(count_lbl).size(11.6).color(p.faint));
    ui.add_space(4.0);

    if matched_indices.is_empty() {
        let filter = state.filter.trim().to_owned();
        let has_folder = state.selected_folder_id.is_some();
        render_meetings_no_match_card(ui, p, state, &filter, has_folder);
        return;
    }

    let used_above = (ui.cursor().min.y - pane_top_y).max(0.0);
    let list_scroll_h = (pane_h - used_above - 6.0).max(120.0);
    let meeting_folders = view.folders.folders_for_scope(FolderScope::Meetings);
    ScrollArea::vertical()
        .id_salt("meetings_list_scroll")
        .max_height(list_scroll_h)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let row_w = ui.available_width().max(160.0);
            for &idx in matched_indices {
                let note = &state.notes[idx];
                let note_id = note.id;
                let selected = state.selected_meeting_id == Some(note_id);
                let title = if note.title.trim().is_empty() {
                    "Untitled meeting"
                } else {
                    note.title.trim()
                };
                let dur = format_duration_secs(note.duration_secs);
                let when = format_meeting_ts(&note.ts);
                let open_tasks = note
                    .action_items
                    .iter()
                    .enumerate()
                    .filter(|(i, s)| !s.trim().is_empty() && !note.is_action_item_completed(*i))
                    .count();
                let folder_dot = note
                    .folder_id
                    .as_deref()
                    .and_then(|fid| meeting_folders.iter().find(|f| f.id == fid))
                    .map(|f| p.folder_dot(f.color_slot));

                let mut meta = if when.is_empty() {
                    dur
                } else {
                    format!("{when} · {dur}")
                };
                if open_tasks > 0 {
                    meta.push_str(&format!(" · {open_tasks} open"));
                }

                let (rect, resp) = ui.allocate_exact_size(vec2(row_w, 56.0), Sense::click());
                let accessible_title = if note.incomplete {
                    format!("{title}, Incomplete")
                } else {
                    title.to_owned()
                };
                resp.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::SelectableLabel,
                        true,
                        selected,
                        accessible_title.clone(),
                    )
                });
                let fill = if selected {
                    blend(p.surface, p.accent, if p.dark { 0.18 } else { 0.11 })
                } else if resp.hovered() {
                    p.surface2
                } else {
                    p.card_fill()
                };
                let stroke = if resp.has_focus() {
                    Stroke::new(2.0_f32, p.accent)
                } else if selected {
                    Stroke::new(1.0_f32, blend(p.line_soft(), p.accent, 0.55))
                } else {
                    Stroke::new(1.0_f32, p.line_soft())
                };
                let painter = ui.painter();
                painter.rect_filled(rect, CornerRadius::same(9), fill);
                painter.rect_stroke(rect, CornerRadius::same(9), stroke, StrokeKind::Inside);
                if selected {
                    let bar = Rect::from_min_size(
                        pos2(rect.left() + 1.0, rect.top() + 8.0),
                        vec2(3.0, rect.height() - 16.0),
                    );
                    painter.rect_filled(bar, CornerRadius::same(2), p.accent);
                }

                let incomplete_badge = if note.incomplete {
                    let (badge_fg, badge_fill, badge_stroke) =
                        widgets::badge_colors(p, Some(p.amber), false);
                    let badge_galley = ui.fonts(|f| {
                        f.layout_no_wrap(
                            "Incomplete".to_owned(),
                            FontId::new(10.4, FontFamily::Name("semibold".into())),
                            badge_fg,
                        )
                    });
                    let bw = badge_galley.size().x + 12.0;
                    let bh = (badge_galley.size().y + 4.0).max(17.0);
                    Some((badge_galley, badge_fg, badge_fill, badge_stroke, bw, bh))
                } else {
                    None
                };

                let text_left = rect.left() + 12.0;
                let badge_reserve = incomplete_badge
                    .as_ref()
                    .map_or(0.0, |(_, _, _, _, bw, _)| bw + 8.0);
                let text_w = (rect.width() - 22.0 - badge_reserve).max(60.0);
                let title_galley = ui.fonts(|f| {
                    let mut job = egui::text::LayoutJob::single_section(
                        title.to_owned(),
                        egui::TextFormat {
                            font_id: FontId::new(13.2, FontFamily::Name("semibold".into())),
                            color: p.fg,
                            ..Default::default()
                        },
                    );
                    job.wrap = egui::text::TextWrapping {
                        max_width: text_w,
                        max_rows: 1,
                        break_anywhere: false,
                        overflow_character: Some('…'),
                    };
                    f.layout_job(job)
                });
                painter.galley(pos2(text_left, rect.top() + 9.0), title_galley, p.fg);

                if let Some((badge_galley, badge_fg, badge_fill, badge_stroke, bw, bh)) =
                    incomplete_badge
                {
                    let badge_rect = Rect::from_min_size(
                        pos2(rect.right() - 10.0 - bw, rect.top() + 8.0),
                        vec2(bw, bh),
                    );
                    painter.rect_filled(badge_rect, CornerRadius::same(99), badge_fill);
                    painter.rect_stroke(
                        badge_rect,
                        CornerRadius::same(99),
                        badge_stroke,
                        StrokeKind::Inside,
                    );
                    painter.galley(
                        pos2(
                            badge_rect.left() + 6.0,
                            badge_rect.center().y - badge_galley.size().y * 0.5,
                        ),
                        badge_galley,
                        badge_fg,
                    );
                }

                let mut meta_x = text_left;
                if let Some(dot_col) = folder_dot {
                    painter.circle_filled(pos2(meta_x + 3.5, rect.bottom() - 16.5), 3.3, dot_col);
                    meta_x += 11.0;
                }
                let meta_galley = ui.fonts(|f| {
                    let mut job = egui::text::LayoutJob::single_section(
                        meta,
                        egui::TextFormat {
                            font_id: FontId::proportional(11.4),
                            color: if selected { p.muted } else { p.faint },
                            ..Default::default()
                        },
                    );
                    job.wrap = egui::text::TextWrapping {
                        max_width: (rect.right() - meta_x - 10.0).max(60.0),
                        max_rows: 1,
                        break_anywhere: false,
                        overflow_character: Some('…'),
                    };
                    f.layout_job(job)
                });
                painter.galley(
                    pos2(meta_x, rect.bottom() - 23.0),
                    meta_galley,
                    if selected { p.muted } else { p.faint },
                );

                let hover_tip = if note.incomplete {
                    format!("{title} — Incomplete transcript")
                } else {
                    title.to_owned()
                };
                if resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(hover_tip)
                    .clicked()
                {
                    state.selected_meeting_id = Some(note_id);
                    state.compact_detail_open = true;
                    state.jump_to_timestamp_secs = None;
                    if is_live {
                        state.browsed_other_during_live = true;
                    }
                }
                ui.add_space(5.0);
            }
        });
}

fn render_custom_template_creator(
    ui: &mut Ui,
    p: &Palette,
    state: &mut MeetingUiState,
    actions: &mut Vec<UiAction>,
) {
    Frame::default()
        .fill(p.bg)
        .stroke(Stroke::new(1.0_f32, blend(p.line_soft(), p.accent, 0.4)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("New custom summary template")
                        .size(13.0)
                        .strong()
                        .color(p.fg),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (xr, xresp) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
                    widgets::draw_close_x(
                        ui.painter(),
                        xr,
                        if xresp.hovered() { p.fg } else { p.muted },
                    );
                    if xresp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        state.custom_template_open = false;
                    }
                });
            });
            ui.add_space(6.0);
            ui.add(
                TextEdit::singleline(&mut state.custom_template_name)
                    .hint_text("Template name (e.g. Sprint Retro)")
                    .desired_width(ui.available_width()),
            );
            ui.add_space(6.0);
            ui.add(
                TextEdit::singleline(&mut state.custom_template_sections)
                    .hint_text("Sections separated by commas (e.g. Wins, Friction, Next Steps)")
                    .desired_width(ui.available_width()),
            );
            ui.add_space(6.0);
            ui.add(
                TextEdit::multiline(&mut state.custom_template_instructions)
                    .id(Id::new(MEETING_TEMPLATE_INSTR_ID))
                    .desired_rows(2)
                    .hint_text("Optional instructions for the summary model...")
                    .desired_width(ui.available_width()),
            );
            let instr_chars = state.custom_template_instructions.chars().count();
            let over_limit = instr_chars > meeting_qa::MAX_TEMPLATE_INSTRUCTIONS_CHARS
                || state.custom_template_name.trim().chars().count()
                    > meeting_qa::MAX_TEMPLATE_NAME_CHARS;
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!(
                    "{instr_chars} / {} characters",
                    meeting_qa::MAX_TEMPLATE_INSTRUCTIONS_CHARS
                ))
                .size(11.4)
                .color(if over_limit { p.rec } else { p.faint }),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let can_save = !state.custom_template_name.trim().is_empty() && !over_limit;
                if widgets::primary_btn(ui, p, "Save template", can_save).clicked() {
                    let sections: Vec<String> = state
                        .custom_template_sections
                        .split(',')
                        .map(|s| s.trim().to_owned())
                        .filter(|s| !s.is_empty())
                        .collect();
                    actions.push(UiAction::MeetingAddCustomTemplate {
                        name: state.custom_template_name.trim().to_owned(),
                        sections,
                        instructions: state.custom_template_instructions.trim().to_owned(),
                    });
                }
                if widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                    state.custom_template_open = false;
                }
            });
        });
}

fn render_meetings_folders_bar(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut MeetingUiState,
    actions: &mut Vec<UiAction>,
) {
    let folders = view.folders.folders_for_scope(FolderScope::Meetings);
    let pop_open_id = Id::new("meetings_new_folder_open");
    let pop_name_id = Id::new("meetings_new_folder_name");
    let pop_color_id = Id::new("meetings_new_folder_color");
    let mut show_creator = ui.ctx().data(|d| d.get_temp::<bool>(pop_open_id).unwrap_or(false));

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 5.0);

        let all_active = state.selected_folder_id.is_none();
        if folder_filter_chip(ui, p, "All Meetings", None, all_active).clicked() {
            state.selected_folder_id = None;
        }

        for folder in &folders {
            let active = state.selected_folder_id.as_deref() == Some(folder.id.as_str());
            let count = state
                .notes
                .iter()
                .filter(|n| n.folder_id.as_deref() == Some(folder.id.as_str()))
                .count();
            let lbl = if count > 0 {
                format!("{} ({count})", folder.name)
            } else {
                folder.name.clone()
            };
            if folder_filter_chip(ui, p, &lbl, Some(p.folder_dot(folder.color_slot)), active)
                .clicked()
            {
                state.selected_folder_id = Some(folder.id.clone());
            }
        }

        if folder_filter_chip(ui, p, "+ New Folder", None, show_creator).clicked() {
            show_creator = !show_creator;
            ui.ctx().data_mut(|d| d.insert_temp(pop_open_id, show_creator));
        }
    });

    if show_creator {
        let mut name = ui
            .ctx()
            .data(|d| d.get_temp::<String>(pop_name_id).unwrap_or_default());
        let mut color_slot = ui
            .ctx()
            .data(|d| d.get_temp::<u8>(pop_color_id).unwrap_or(0));

        ui.add_space(6.0);
        Frame::default()
            .fill(p.card_fill())
            .stroke(Stroke::new(1.0_f32, blend(p.line_soft(), p.accent, 0.45)))
            .corner_radius(CornerRadius::same(9))
            .inner_margin(Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                    let edit_resp = ui.add(
                        TextEdit::singleline(&mut name)
                            .hint_text("Folder name (e.g. Engineering, Clients)")
                            .desired_width(210.0),
                    );
                    // 5 WCAG-AA folder color dot pickers
                    for slot in 0u8..5 {
                        let (dr, dresp) =
                            ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                        let col = p.folder_dot(slot);
                        ui.painter().circle_filled(dr.center(), 5.5, col);
                        if color_slot == slot {
                            ui.painter()
                                .circle_stroke(dr.center(), 8.0, Stroke::new(1.5_f32, p.fg));
                        }
                        if dresp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            color_slot = slot;
                        }
                    }

                    let submit = (edit_resp.lost_focus()
                        && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                        || widgets::primary_btn(ui, p, "Create", !name.trim().is_empty()).clicked();
                    if submit && !name.trim().is_empty() {
                        actions.push(UiAction::FolderCreate {
                            name: name.trim().to_owned(),
                            scope: FolderScope::Meetings,
                            color_slot,
                        });
                        name.clear();
                        show_creator = false;
                    }
                    if widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                        show_creator = false;
                    }
                });
            });

        ui.ctx().data_mut(|d| {
            d.insert_temp(pop_open_id, show_creator);
            d.insert_temp(pop_name_id, name);
            d.insert_temp(pop_color_id, color_slot);
        });
    }
}

fn folder_filter_chip(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    dot_color: Option<Color32>,
    active: bool,
) -> Response {
    let font = FontId::new(12.0, FontFamily::Name("semibold".into()));
    let text_col = if active { p.fg } else { p.muted };
    let galley = ui.fonts(|f| f.layout_no_wrap(label.to_owned(), font, text_col));
    let dot_space = if dot_color.is_some() { 14.0 } else { 0.0 };
    let w = galley.size().x + dot_space + 18.0;
    let h = 28.0_f32;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, active, label)
    });
    let fill = if active {
        blend(p.surface, p.accent, if p.dark { 0.20 } else { 0.12 })
    } else if resp.hovered() {
        p.surface2
    } else {
        p.surface
    };
    let border = if resp.has_focus() {
        Stroke::new(2.0_f32, p.accent)
    } else if active {
        Stroke::new(1.2_f32, p.accent)
    } else {
        Stroke::new(1.0_f32, p.line_soft())
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(99), fill);
    painter.rect_stroke(rect, CornerRadius::same(99), border, StrokeKind::Inside);
    let mut tx = rect.left() + 9.0;
    if let Some(dc) = dot_color {
        painter.circle_filled(pos2(tx + 4.0, rect.center().y), 3.8, dc);
        tx += 14.0;
    }
    painter.galley(
        pos2(tx, rect.center().y - galley.size().y * 0.5),
        galley,
        text_col,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn render_ask_meeting_drawer(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut MeetingUiState,
    actions: &mut Vec<UiAction>,
) {
    let qa = view.meeting_qa;
    let active_note_id = state
        .selected_meeting_id
        .filter(|id| state.notes.iter().any(|n| n.id == *id))
        .or_else(|| state.notes.first().map(|n| n.id));
    let active_note_title = active_note_id
        .and_then(|id| state.notes.iter().find(|n| n.id == id))
        .map(|n| {
            let t = n.title.trim();
            if t.is_empty() {
                "Untitled meeting".to_owned()
            } else {
                t.to_owned()
            }
        })
        .unwrap_or_else(|| "Current meeting".to_owned());

    widgets::elevated_card(ui, p, true, Margin::symmetric(14, 12), |ui| {
        ui.horizontal_wrapped(|ui| {
            let (ir, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
            widgets::draw_icon(ui.painter(), ir, Icon::Sparkle, p.accent);
            ui.label(
                RichText::new("Ask a meeting")
                    .size(14.0)
                    .strong()
                    .color(p.fg),
            );
            ui.add_space(6.0);
            if segment_btn(ui, p, "This meeting", !state.ask_all_meetings).clicked() {
                state.ask_all_meetings = false;
            }
            if segment_btn(ui, p, "All meetings", state.ask_all_meetings).clicked() {
                state.ask_all_meetings = true;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (xr, xresp) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
                widgets::draw_close_x(
                    ui.painter(),
                    xr,
                    if xresp.hovered() { p.fg } else { p.muted },
                );
                if xresp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Collapse Ask drawer")
                    .clicked()
                {
                    state.ask_drawer_open = false;
                }
            });
        });

        ui.add_space(4.0);
        let scope_hint = if state.ask_all_meetings {
            format!("Searching across all {} meetings", state.notes.len())
        } else {
            format!("Scope: {active_note_title}")
        };
        ui.label(RichText::new(scope_hint).size(11.8).color(p.faint));
        ui.add_space(8.0);

        let mut submit_ask = false;
        ui.horizontal(|ui| {
            let btn_reserve = 78.0;
            let input_w = (ui.available_width() - btn_reserve).max(120.0);
            let resp = ui.add(
                TextEdit::singleline(&mut state.ask_input)
                    .id(Id::new(MEETING_ASK_INPUT_ID))
                    .hint_text("Ask about decisions, owners, timelines…")
                    .desired_width(input_w),
            );
            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                submit_ask = true;
            }
            let can_ask = !qa.running && !state.ask_input.trim().is_empty();
            if widgets::primary_btn(ui, p, "Ask", can_ask).clicked() {
                submit_ask = true;
            }
        });

        if submit_ask && !qa.running && !state.ask_input.trim().is_empty() {
            let target_mid = if state.ask_all_meetings {
                None
            } else {
                active_note_id
            };
            actions.push(UiAction::MeetingAsk {
                meeting_id: target_mid,
                question: state.ask_input.trim().to_owned(),
            });
        }

        if qa.running {
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::Spinner::new().size(14.0).color(p.accent));
                ui.label(
                    RichText::new("Retrieving passages and answering locally...")
                        .size(12.4)
                        .color(p.muted),
                );
                if widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                    actions.push(UiAction::MeetingCancelAsk);
                }
            });
        }

        if let Some(err) = qa.error.as_deref() {
            ui.add_space(8.0);
            ui.add(Label::new(RichText::new(err).size(12.4).color(p.rec)).wrap());
        }

        if !qa.answer.trim().is_empty() {
            let qa_notice = resolve_qa_review_notice(qa, &state.notes);
            ui.add_space(10.0);
            Frame::default()
                .fill(p.bg)
                .stroke(Stroke::new(1.0_f32, p.line_soft()))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        let mode_lbl = if qa.used_llm {
                            "Local AI answer"
                        } else {
                            "Keyword matches (offline)"
                        };
                        widgets::badge(ui, p, mode_lbl, Some(p.accent));
                        if widgets::ghost_btn(ui, p, "Copy answer", true).clicked() {
                            let payload =
                                format_qa_answer_copy(&qa.answer, qa_notice.as_deref());
                            actions.push(UiAction::CopyText(payload, "Copied answer"));
                        }
                        if !qa.question.trim().is_empty() {
                            ui.label(
                                RichText::new(format!("Q: {}", qa.question.trim()))
                                    .size(11.8)
                                    .italics()
                                    .color(p.muted),
                            );
                        }
                    });
                    if let Some(notice) = qa_notice.as_deref() {
                        ui.add_space(6.0);
                        render_amber_notice_strip(ui, p, notice);
                    }
                    ui.add_space(6.0);
                    let display_answer = answer_without_notice(&qa.answer, qa_notice.as_deref());
                    ui.add(
                        Label::new(
                            RichText::new(display_answer)
                                .size(13.0)
                                .line_height(Some(19.5))
                                .color(p.fg),
                        )
                        .wrap()
                        .selectable(true),
                    );

                    // Clickable [MM:SS] citation pills jumping straight to the Transcript turn
                    let cited_secs = meeting_qa::unique_cited_seconds(&qa.answer);
                    if !cited_secs.is_empty() {
                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                            ui.label(
                                RichText::new("Jump to moment:")
                                    .size(11.6)
                                    .strong()
                                    .color(p.muted),
                            );
                            for secs in cited_secs {
                                let ts_lbl = format!("[{}]", meeting_qa::format_timestamp(secs));
                                if citation_pill_btn(ui, p, &ts_lbl).clicked() {
                                    if let Some((mid, t_secs)) = resolve_citation_jump(
                                        secs,
                                        qa.meeting_id,
                                        &qa.passages,
                                        &state.notes,
                                        state.selected_meeting_id,
                                    ) {
                                        trigger_citation_jump(ui.ctx(), state, mid, t_secs);
                                    }
                                }
                            }
                        });
                    }
                });
        }
    });
}

fn citation_pill_btn(ui: &mut Ui, p: &Palette, label: &str) -> Response {
    let fill = blend(p.surface, p.accent, if p.dark { 0.18 } else { 0.12 });
    let btn = egui::Button::new(
        RichText::new(label)
            .font(FontId::monospace(11.5))
            .strong()
            .color(p.accent),
    )
    .fill(fill)
    .stroke(Stroke::new(1.0_f32, blend(p.line, p.accent, 0.6)))
    .corner_radius(CornerRadius::same(99))
    .min_size(vec2(48.0, 22.0));
    ui.add(btn)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Jump to this timestamp in the meeting transcript")
}

#[allow(clippy::too_many_arguments)]
fn render_meeting_detail_reader(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut MeetingUiState,
    idx: usize,
    can_resummarize: bool,
    wide_layout: bool,
    matched_count: usize,
    pane_h: f32,
    actions: &mut Vec<UiAction>,
) {
    let note_id = state.notes[idx].id;
    let key = note_id.to_string();
    let title = {
        let t = state.notes[idx].title.trim();
        if t.is_empty() {
            "Untitled meeting".to_owned()
        } else {
            t.to_owned()
        }
    };
    let dur_lbl = format_duration_secs(state.notes[idx].duration_secs);
    let (src_lbl, src_tint) = if state.notes[idx].loopback_used {
        ("Mic + System", Some(p.accent))
    } else {
        ("Mic only", None)
    };
    let formatted_ts = format_meeting_ts(&state.notes[idx].ts);
    let current_folder_id = state.notes[idx].folder_id.clone();
    let current_template_id = state.notes[idx]
        .template_id
        .clone()
        .unwrap_or_else(|| "general-sync".to_owned());

    // Determine active sub-tab per note (3 non-redundant tabs: Summary & Tasks, My Notes, Transcript)
    let tab_mem_id = Id::new(("meeting_card_tab", note_id));
    let mut active_tab = ui
        .ctx()
        .data(|d| d.get_temp::<MeetingDetailTab>(tab_mem_id))
        .unwrap_or_else(|| {
            if state.expanded_transcripts.contains(&key) {
                MeetingDetailTab::Transcript
            } else {
                MeetingDetailTab::Summary
            }
        });
    if state.selected_meeting_id == Some(note_id) && state.jump_to_timestamp_secs.is_some() {
        active_tab = MeetingDetailTab::Transcript;
        state.expanded_transcripts.insert(key.clone());
        ui.ctx().data_mut(|d| d.insert_temp(tab_mem_id, active_tab));
    }

    let meeting_folders = view.folders.folders_for_scope(FolderScope::Meetings);
    let cur_folder = current_folder_id
        .as_deref()
        .and_then(|fid| meeting_folders.iter().find(|f| f.id == fid))
        .cloned();

    let card_top_y = ui.cursor().min.y;
    widgets::elevated_card(ui, p, false, Margin::symmetric(16, 12), |ui| {
        ui.set_width(ui.available_width());

        // Top reader navigation & metadata row
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
            if !wide_layout {
                let back_lbl = format!("All meetings ({matched_count})");
                if icon_text_ghost_btn(ui, p, &back_lbl, paint_back_arrow).clicked() {
                    state.compact_detail_open = false;
                    state.jump_to_timestamp_secs = None;
                }
            } else {
                let list_visible = !state.hide_list;
                let toggle_lbl = if list_visible { "Hide list" } else { "Show list" };
                if icon_text_ghost_btn(ui, p, toggle_lbl, |painter, rect, col| {
                    paint_sidebar_pane_icon(painter, rect, col, list_visible);
                })
                .clicked()
                {
                    state.hide_list = !state.hide_list;
                }
            }

            widgets::badge(ui, p, &dur_lbl, None);
            widgets::badge(ui, p, src_lbl, src_tint);
            if let Some(ref f) = cur_folder {
                widgets::badge(ui, p, &f.name, Some(p.folder_dot(f.color_slot)));
            }
            if !formatted_ts.is_empty() {
                ui.label(RichText::new(&formatted_ts).size(12.0).color(p.faint));
            }
        });

        ui.add_space(6.0);

        // Click-to-rename meeting title
        if state.renaming_title_id == Some(note_id) {
            let mut commit = false;
            let mut cancel = false;
            ui.horizontal(|ui| {
                let edit_w = (ui.available_width() - 126.0).max(140.0);
                let resp = ui.add(
                    TextEdit::singleline(&mut state.rename_title_buf)
                        .id(Id::new(("meeting_rename_title", note_id)))
                        .desired_width(edit_w)
                        .hint_text("Meeting title"),
                );
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    commit = true;
                }
                if widgets::primary_btn(ui, p, "Save", !state.rename_title_buf.trim().is_empty())
                    .clicked()
                {
                    commit = true;
                }
                if widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                    cancel = true;
                }
            });
            if commit && !state.rename_title_buf.trim().is_empty() {
                let clean = state.rename_title_buf.trim().to_owned();
                state.notes[idx].title = clean.clone();
                state.renaming_title_id = None;
                actions.push(UiAction::MeetingRenameTitle {
                    note_id,
                    title: clean,
                });
            } else if cancel {
                state.renaming_title_id = None;
            }
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 2.0);
                let title_resp = ui
                    .add(
                        Label::new(
                            RichText::new(&title)
                                .font(widgets::serif_font(ui, 18.5))
                                .color(p.fg),
                        )
                        .wrap()
                        .sense(Sense::click()),
                    )
                    .on_hover_cursor(egui::CursorIcon::Text)
                    .on_hover_text("Click to rename meeting title");
                let (er, eresp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
                eresp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Rename meeting title")
                });
                if eresp.hovered() {
                    ui.painter()
                        .rect_filled(er, CornerRadius::same(6), p.surface2);
                }
                if eresp.has_focus() {
                    ui.painter().rect_stroke(
                        er,
                        CornerRadius::same(6),
                        Stroke::new(2.0_f32, p.accent),
                        StrokeKind::Inside,
                    );
                }
                widgets::draw_icon(
                    ui.painter(),
                    er.shrink(7.0),
                    Icon::Edit,
                    if eresp.hovered() { p.fg } else { p.faint },
                );
                if title_resp.clicked()
                    || eresp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Rename meeting title")
                        .clicked()
                {
                    state.renaming_title_id = Some(note_id);
                    state.rename_title_buf = title.clone();
                }
            });
        }

        // Subtle template-changed prompt so changing template is never a silent no-op
        if state.template_changed_note_id == Some(note_id) {
            ui.add_space(6.0);
            let tmpl_name = view
                .meeting_templates
                .iter()
                .find(|t| t.id == current_template_id)
                .map(|t| t.name.as_str())
                .unwrap_or("selected template");
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                ui.label(
                    RichText::new(format!("Template set to {tmpl_name}."))
                        .size(12.0)
                        .color(p.muted),
                );
                if widgets::secondary_btn(
                    ui,
                    p,
                    "Re-summarize to apply",
                    can_resummarize && !state.notes[idx].effective_transcript().trim().is_empty(),
                )
                .clicked()
                {
                    state.template_changed_note_id = None;
                    actions.push(UiAction::MeetingResummarize(note_id));
                }
                if widgets::ghost_btn(ui, p, "Dismiss", true).clicked() {
                    state.template_changed_note_id = None;
                }
            });
        }

        ui.add_space(8.0);

        if state.notes[idx].incomplete {
            ui.label(RichText::new(crate::file_import::INCOMPLETE_WARNING).strong().color(p.fg));
        }
        if needs_speaker_review(&state.notes[idx]) {
            ui.label(RichText::new(SPEAKER_REVIEW).size(12.0).color(p.muted));
        }
        // 3 Non-Redundant Sub-Tabs: Summary & Tasks | My Notes | Transcript
        let tasks_total = state.notes[idx]
            .action_items
            .iter()
            .filter(|s| !s.trim().is_empty())
            .count();
        let tasks_done = (0..state.notes[idx].action_items.len())
            .filter(|&i| {
                !state.notes[idx].action_items[i].trim().is_empty()
                    && state.notes[idx].is_action_item_completed(i)
            })
            .count();
        let word_count = state.notes[idx].transcript.split_whitespace().count();

        let tabs = ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
            for tab in MeetingDetailTab::ALL {
                let lbl = match tab {
                    MeetingDetailTab::Summary => {
                        if tasks_total > 0 {
                            format!("Summary & Tasks ({tasks_done}/{tasks_total})")
                        } else {
                            "Summary & Tasks".to_owned()
                        }
                    }
                    MeetingDetailTab::MyNotes => {
                        if state.notes[idx].my_notes.trim().is_empty() {
                            "My Notes".to_owned()
                        } else {
                            "My Notes *".to_owned()
                        }
                    }
                    MeetingDetailTab::Transcript => {
                        if word_count > 0 {
                            format!("Transcript ({word_count}w)")
                        } else {
                            "Transcript".to_owned()
                        }
                    }
                };
                if segment_btn(ui, p, &lbl, active_tab == tab).clicked() {
                    active_tab = tab;
                    state.selected_meeting_id = Some(note_id);
                    if tab == MeetingDetailTab::Transcript {
                        state.expanded_transcripts.insert(key.clone());
                    } else {
                        state.expanded_transcripts.remove(&key);
                    }
                    ui.ctx().data_mut(|d| d.insert_temp(tab_mem_id, active_tab));
                }
            }
        });
        view.tour_registry.track("meetings.reader", &tabs.response);

        ui.add_space(6.0);
        widgets::hline_soft(ui, p);
        ui.add_space(8.0);

        // Keep speaker undo controls pinned above the Transcript scroll region so users
        // editing lower turns never have to scroll back to the top to undo.
        if active_tab == MeetingDetailTab::Transcript {
            let undo_turn = state
                .undo_speaker
                .as_ref()
                .filter(|e| e.note_id == note_id)
                .cloned();
            let has_undo_rename = state
                .undo_speaker_rename
                .as_ref()
                .is_some_and(|(nid, _, _)| *nid == note_id);
            if undo_turn.is_some() || has_undo_rename {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                    if let Some(edit) = undo_turn {
                        if widgets::secondary_btn(ui, p, "Undo speaker change", true).clicked() {
                            actions.push(UiAction::MeetingChangeSpeaker(edit));
                        }
                    }
                    if has_undo_rename
                        && widgets::secondary_btn(ui, p, "Undo speaker rename", true).clicked()
                    {
                        actions.push(UiAction::MeetingUndoSpeakerRename);
                    }
                });
                ui.add_space(6.0);
            }
        }

        // Independent scrollable Reader body (dynamically sized so the footer + bottom border never clip)
        let used_above = (ui.cursor().min.y - card_top_y).max(0.0);
        let footer_reserve = if ui.available_width() < 370.0 { 108.0 } else { 74.0 };
        let reader_scroll_h = (pane_h - used_above - footer_reserve).max(110.0);
        ScrollArea::vertical()
            .id_salt(("meetings_reader_scroll", note_id))
            .max_height(reader_scroll_h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                match active_tab {
                    MeetingDetailTab::Summary => {
                        let note = &state.notes[idx];
                        if note.summary.trim().is_empty() {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new("No summary generated yet.")
                                        .size(13.5)
                                        .italics()
                                        .color(p.muted),
                                );
                                if !note.effective_transcript().trim().is_empty()
                                    && widgets::secondary_btn(
                                        ui,
                                        p,
                                        "Generate summary",
                                        can_resummarize,
                                    )
                                    .clicked()
                                {
                                    actions.push(UiAction::MeetingResummarize(note_id));
                                }
                            });
                        } else {
                            ui.add(
                                Label::new(
                                    RichText::new(note.summary.trim())
                                        .size(14.0)
                                        .line_height(Some(21.5))
                                        .color(p.fg),
                                )
                                .wrap()
                                .selectable(true),
                            );
                        }

                        if tasks_total > 0 {
                            ui.add_space(12.0);
                            ui.label(
                                RichText::new(format!("Action items ({tasks_done}/{tasks_total})"))
                                    .size(12.5)
                                    .strong()
                                    .color(p.muted),
                            );
                            ui.add_space(6.0);
                            render_meeting_tasks_list(ui, p, note, actions);
                        }
                    }
                    MeetingDetailTab::MyNotes => {
                        ui.label(
                            RichText::new(
                                "Personal notes for this meeting (included in summaries and Ask search)",
                            )
                            .size(11.8)
                            .color(p.faint),
                        );
                        ui.add_space(6.0);
                        let notes_resp = ui.add(
                            TextEdit::multiline(&mut state.notes[idx].my_notes)
                                .id(Id::new(("meeting_my_notes", note_id)))
                                .desired_rows(8)
                                .desired_width(ui.available_width())
                                .hint_text("Jot down takeaways, private follow-ups, or questions..."),
                        );
                        if notes_resp.changed() {
                            state.dirty_my_notes = Some((
                                note_id,
                                state.notes[idx].my_notes.clone(),
                                std::time::Instant::now(),
                            ));
                        }
                        ui.add_space(6.0);
                        let is_dirty = state
                            .dirty_my_notes
                            .as_ref()
                            .is_some_and(|(id, _, _)| *id == note_id);
                        let mut save_notes = notes_resp.lost_focus() && is_dirty;
                        ui.horizontal(|ui| {
                            if widgets::secondary_btn(ui, p, "Save notes", true).clicked() {
                                save_notes = true;
                            }
                            let status_lbl = if is_dirty {
                                "Unsaved changes · autosaving…"
                            } else {
                                "Saved locally in meetings.json"
                            };
                            ui.label(
                                RichText::new(status_lbl)
                                    .size(11.5)
                                    .color(if is_dirty { p.amber } else { p.faint }),
                            );
                        });
                        if save_notes {
                            if is_dirty {
                                state.dirty_my_notes = None;
                            }
                            actions.push(UiAction::MeetingSetMyNotes {
                                note_id,
                                my_notes: state.notes[idx].my_notes.clone(),
                            });
                        }
                    }
                    MeetingDetailTab::Transcript => {
                        render_meeting_transcript_panel(ui, p, state, idx, actions);
                    }
                }

                // Inline Skill status / error / output card inside the Reader
                render_meeting_skill_result_card(ui, p, state, note_id, actions);
            });

        ui.add_space(5.0);
        widgets::hline_soft(ui, p);
        ui.add_space(6.0);

        // 4-Control Progressive-Disclosure Footer Bar
        let (summary_copy, action_items_copy, effective_transcript, resummarize_lbl) = {
            let note = &state.notes[idx];
            (
                format_meeting_summary_copy(note),
                format_meeting_action_items_copy(note),
                crate::file_import::label_copy(note.incomplete, note.effective_transcript()),
                resummarize_label(&note.summary),
            )
        };
        let has_transcript = !effective_transcript.trim().is_empty();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);

            // 1. Copy summary
            if widgets::secondary_btn(ui, p, "Copy summary", true).clicked() {
                actions.push(UiAction::CopyText(summary_copy.clone(), "Copied summary"));
            }

            // 2. Run skill popup menu (all 12 skills)
            let skill_menu_id = ui.make_persistent_id(Id::new(("meeting_skill_menu", note_id)));
            let skill_btn = icon_text_ghost_btn(ui, p, "Run skill", |painter, rect, col| {
                widgets::draw_icon(painter, rect, Icon::Sparkle, if state.skill_running { p.faint } else { col });
            })
            .on_hover_text("Run any of the 12 post-meeting AI skills");
            if skill_btn.clicked() && !state.skill_running {
                ui.memory_mut(|m| m.toggle_popup(skill_menu_id));
            }
            egui::popup_above_or_below_widget(
                ui,
                skill_menu_id,
                &skill_btn,
                egui::AboveOrBelow::Above,
                egui::PopupCloseBehavior::CloseOnClickOutside,
                |ui| {
                    ui.set_min_width(240.0);
                    ScrollArea::vertical()
                        .max_height(300.0)
                        .show(ui, |ui| {
                            for skill in view.meeting_skills {
                                let label = if skill.multi_meeting {
                                    format!("{} (recent meetings)", skill.name)
                                } else {
                                    skill.name.clone()
                                };
                                if ui
                                    .button(RichText::new(label).size(12.6).color(p.fg))
                                    .on_hover_text(&skill.description)
                                    .clicked()
                                {
                                    state.selected_meeting_id = Some(note_id);
                                    actions.push(UiAction::MeetingRunSkill {
                                        note_id,
                                        skill_id: skill.id.clone(),
                                    });
                                    ui.memory_mut(|m| m.close_popup());
                                }
                            }
                        });
                },
            );

            // 3. Ask...
            if widgets::ghost_btn(ui, p, "Ask...", true).clicked() {
                state.selected_meeting_id = Some(note_id);
                state.ask_all_meetings = false;
                state.ask_drawer_open = true;
            }

            // 4. More menu (Folder, Template, Copy action items, Copy transcript, Re-summarize, Delete)
            let more_menu_id = ui.make_persistent_id(Id::new(("meeting_more_menu", note_id)));
            let more_btn = icon_text_ghost_btn(ui, p, "More", paint_three_dots)
                .on_hover_text("Folder, template, export, re-summarize, or delete");
            if more_btn.clicked() {
                ui.memory_mut(|m| m.toggle_popup(more_menu_id));
            }
            egui::popup_above_or_below_widget(
                ui,
                more_menu_id,
                &more_btn,
                egui::AboveOrBelow::Above,
                egui::PopupCloseBehavior::CloseOnClickOutside,
                |ui| {
                    ui.set_min_width(210.0);
                    ui.menu_button("Folder", |ui| {
                        if ui
                            .selectable_label(current_folder_id.is_none(), "No folder")
                            .clicked()
                        {
                            state.notes[idx].folder_id = None;
                            actions.push(UiAction::MeetingSetFolder {
                                note_id,
                                folder_id: None,
                            });
                            ui.close_menu();
                        }
                        for folder in &meeting_folders {
                            let is_cur = current_folder_id.as_deref() == Some(folder.id.as_str());
                            ui.horizontal(|ui| {
                                let (dr, _) =
                                    ui.allocate_exact_size(vec2(10.0, 14.0), Sense::hover());
                                ui.painter().circle_filled(
                                    dr.center(),
                                    3.5,
                                    p.folder_dot(folder.color_slot),
                                );
                                if ui.selectable_label(is_cur, &folder.name).clicked() {
                                    state.notes[idx].folder_id = Some(folder.id.clone());
                                    actions.push(UiAction::MeetingSetFolder {
                                        note_id,
                                        folder_id: Some(folder.id.clone()),
                                    });
                                    ui.close_menu();
                                }
                            });
                        }
                    });
                    ui.menu_button("Summary template", |ui| {
                        for tmpl in view.meeting_templates {
                            let is_cur = current_template_id == tmpl.id;
                            if ui.selectable_label(is_cur, &tmpl.name).clicked() {
                                state.notes[idx].template_id = Some(tmpl.id.clone());
                                state.template_changed_note_id = Some(note_id);
                                actions.push(UiAction::MeetingSetTemplate {
                                    note_id,
                                    template_id: tmpl.id.clone(),
                                });
                                ui.close_menu();
                            }
                        }
                    });
                    ui.separator();
                    if !action_items_copy.is_empty() && ui.button("Copy action items").clicked() {
                        actions.push(UiAction::CopyText(
                            action_items_copy.clone(),
                            "Copied action items",
                        ));
                        ui.memory_mut(|m| m.close_popup());
                    }
                    if ui
                        .add_enabled(has_transcript, egui::Button::new("Copy transcript"))
                        .clicked()
                    {
                        actions.push(UiAction::CopyText(
                            effective_transcript.clone(),
                            "Copied transcript",
                        ));
                        ui.memory_mut(|m| m.close_popup());
                    }
                    if ui
                        .add_enabled(
                            can_resummarize && has_transcript,
                            egui::Button::new(resummarize_lbl),
                        )
                        .clicked()
                    {
                        state.template_changed_note_id = None;
                        actions.push(UiAction::MeetingResummarize(note_id));
                        ui.memory_mut(|m| m.close_popup());
                    }
                    ui.separator();
                    if ui
                        .button(RichText::new("Delete meeting").color(p.rec))
                        .clicked()
                    {
                        actions.push(UiAction::MeetingDelete(key.clone()));
                        ui.memory_mut(|m| m.close_popup());
                    }
                },
            );
        });
    });
}

fn render_meeting_tasks_list(
    ui: &mut Ui,
    p: &Palette,
    note: &MeetingNote,
    actions: &mut Vec<UiAction>,
) {
    for (item_idx, item) in note.action_items.iter().enumerate() {
        let clean = item.trim();
        if clean.is_empty() {
            continue;
        }
        let done = note.is_action_item_completed(item_idx);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let (cb_rect, cb_resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
            cb_resp.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, done, clean)
            });
            let box_r = Rect::from_center_size(cb_rect.center(), vec2(16.0, 16.0));
            let fill = if done {
                p.accent
            } else if cb_resp.hovered() {
                p.surface2
            } else {
                p.surface
            };
            let stroke = if cb_resp.has_focus() {
                Stroke::new(2.0_f32, p.accent)
            } else if done {
                Stroke::new(1.2_f32, p.accent)
            } else {
                Stroke::new(1.2_f32, p.line)
            };
            ui.painter()
                .rect_filled(box_r, CornerRadius::same(4), fill);
            ui.painter()
                .rect_stroke(box_r, CornerRadius::same(4), stroke, StrokeKind::Inside);
            if done {
                widgets::draw_icon(ui.painter(), box_r.shrink(2.0), Icon::Check, p.accent_fg);
            }
            if cb_resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(if done { "Mark incomplete" } else { "Mark complete" })
                .clicked()
            {
                actions.push(UiAction::MeetingToggleActionItem {
                    note_id: note.id,
                    item_index: item_idx,
                });
            }

            let mut txt = RichText::new(clean)
                .size(13.5)
                .color(if done { p.muted } else { p.fg });
            if done {
                txt = txt.strikethrough();
            }
            ui.add(Label::new(txt).wrap().selectable(true));
        });
        ui.add_space(4.0);
    }
}

fn render_meeting_transcript_panel(
    ui: &mut Ui,
    p: &Palette,
    state: &mut MeetingUiState,
    idx: usize,
    actions: &mut Vec<UiAction>,
) {
    let note_id = state.notes[idx].id;
    let turns = if !state.notes[idx].segments.is_empty() {
        crate::meeting::coalesce_transcript_turns(&state.notes[idx].segments)
    } else {
        Vec::new()
    };

    // Determine if a citation jump targets a specific turn in this note
    let jump_secs = if state.selected_meeting_id == Some(note_id) {
        state.jump_to_timestamp_secs
    } else {
        None
    };
    let highlighted_turn_idx =
        jump_secs.and_then(|secs| find_best_turn_for_timestamp(&turns, secs));
    let scroll_mem_id = Id::new(("meeting_jump_scrolled", note_id));
    let already_scrolled_secs = ui
        .ctx()
        .data(|d| d.get_temp::<Option<u64>>(scroll_mem_id).flatten());
    let needs_scroll = jump_secs.is_some() && jump_secs != already_scrolled_secs;

    // Collect unique default speaker labels so users can assign real names cleanly
    let mut unique_speakers: Vec<String> = Vec::new();
    for turn in &turns {
        let base = turn.display_label();
        if !unique_speakers.contains(&base) {
            unique_speakers.push(base);
        }
    }

    Frame::default()
        .fill(p.bg)
        .stroke(Stroke::new(1.0_f32, p.line_soft()))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());

            // Speaker rename bar (compact inline chips when segmented turns exist)
            if !unique_speakers.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                    ui.label(
                        RichText::new("Rename throughout this meeting")
                            .size(11.4)
                            .strong()
                            .color(p.faint),
                    );
                    for base in &unique_speakers {
                        let resolved = state.notes[idx].resolve_speaker_name(base);
                        let chip_lbl = if resolved != *base {
                            format!("{resolved} ({base})")
                        } else {
                            format!("Rename {base}")
                        };
                        let is_editing = state.renaming_speaker.as_ref().is_some_and(|(nid, lbl, _)| {
                            *nid == note_id && lbl == base
                        });
                        if segment_btn(ui, p, &chip_lbl, is_editing)
                            .on_hover_text("Change this name on every turn in this meeting")
                            .clicked()
                        {
                            if is_editing {
                                state.renaming_speaker = None;
                            } else {
                                let initial = if resolved != *base {
                                    resolved
                                } else {
                                    String::new()
                                };
                                state.renaming_speaker = Some((note_id, base.clone(), initial));
                            }
                        }
                    }
                    if let Some(secs) = jump_secs {
                        let ts_lbl = format!("Jumped to [{}]", meeting_qa::format_timestamp(secs));
                        widgets::badge(ui, p, &ts_lbl, Some(p.accent));
                        if widgets::ghost_btn(ui, p, "Clear", true).clicked() {
                            state.jump_to_timestamp_secs = None;
                        }
                    }
                });

                // Inline speaker rename input row when active for this meeting
                let mut rename_commit: Option<(String, String)> = None;
                let mut rename_cancel = false;
                if let Some((nid, ref default_lbl, ref mut draft_name)) = state.renaming_speaker {
                    if nid == note_id {
                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(format!("Name for {default_lbl}:"))
                                    .size(12.0)
                                    .color(p.muted),
                            );
                            let resp = ui.add(
                                TextEdit::singleline(draft_name)
                                    .hint_text("e.g. Alex (blank resets)")
                                    .desired_width(150.0),
                            );
                            if (resp.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                                || widgets::primary_btn(ui, p, "Save", true).clicked()
                            {
                                rename_commit = Some((default_lbl.clone(), draft_name.clone()));
                            }
                            if widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                                rename_cancel = true;
                            }
                        });
                    }
                }
                if let Some((default_label, display_name)) = rename_commit {
                    let clean = display_name.trim().to_owned();
                    state.renaming_speaker = None;
                    actions.push(UiAction::MeetingRenameSpeaker {
                        note_id,
                        default_label,
                        display_name: clean,
                    });
                } else if rename_cancel {
                    state.renaming_speaker = None;
                }
                ui.add_space(8.0);
            }

            if !turns.is_empty() {
                let clip_w = (ui.clip_rect().width() - 28.0).max(180.0);
                let avail_w = ui.available_width().min(clip_w).max(180.0);
                let max_card_w =
                    (avail_w * if avail_w < 460.0 { 0.90 } else { 0.84 }).max(180.0);
                let note = &state.notes[idx];
                for (turn_idx, turn) in turns.iter().enumerate() {
                    if turn_idx > 0 {
                        ui.add_space(7.0);
                    }
                    let is_you = turn.speaker == Speaker::Microphone;
                    let is_highlighted = highlighted_turn_idx == Some(turn_idx);
                    let style = p.speaker_thread_colors(is_you, turn.color_slot());
                    let who_lbl = turn.display_label_with_names(&note.speaker_names);
                    let ts_lbl = format_segment_ts(turn.start_ms);

                    let header_w = ui.fonts(|f| {
                        let who_w = f
                            .layout_no_wrap(
                                who_lbl.clone(),
                                FontId::new(11.5, FontFamily::Name("semibold".into())),
                                style.label_fg,
                            )
                            .size()
                            .x;
                        let ts_w = f
                            .layout_no_wrap(
                                ts_lbl.clone(),
                                FontId::monospace(11.0),
                                style.ts_fg,
                            )
                            .size()
                            .x;
                        18.0 + who_w + 6.0 + ts_w
                    });
                    let body_unwrapped_w = ui.fonts(|f| {
                        f.layout_no_wrap(turn.text.clone(), FontId::proportional(13.0), p.fg)
                            .size()
                            .x
                    });
                    let card_w = (header_w.max(body_unwrapped_w) + 28.0).clamp(110.0, max_card_w);
                    let pad_left = if is_you {
                        (avail_w - card_w).max(0.0)
                    } else {
                        0.0
                    };

                    let bubble_fill = if is_highlighted {
                        blend(style.fill, p.accent, if p.dark { 0.18 } else { 0.13 })
                    } else {
                        style.fill
                    };
                    let bubble_stroke = if is_highlighted {
                        Stroke::new(2.0_f32, p.accent)
                    } else {
                        Stroke::new(1.0_f32, style.stroke)
                    };

                    let row_resp = ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        if pad_left > 0.5 {
                            ui.add_space(pad_left);
                        }
                        Frame::default()
                            .fill(bubble_fill)
                            .stroke(bubble_stroke)
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::symmetric(11, 8))
                            .show(ui, |ui| {
                                let inner_w = (card_w - 22.0).max(88.0);
                                ui.set_min_width(inner_w);
                                ui.set_max_width(inner_w);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 3.0;
                                    ui.scope(|ui| {
                                        ui.spacing_mut().interact_size.y = 18.0;
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 6.0;
                                            if is_you {
                                                let (dot_r, _) = ui.allocate_exact_size(
                                                    vec2(8.0, 14.0),
                                                    Sense::hover(),
                                                );
                                                ui.painter().circle_filled(
                                                    dot_r.center(),
                                                    3.0,
                                                    style.dot,
                                                );
                                                ui.label(
                                                    RichText::new(&who_lbl)
                                                        .font(FontId::new(
                                                            11.5,
                                                            FontFamily::Name("semibold".into()),
                                                        ))
                                                        .color(style.label_fg),
                                                );
                                            } else {
                                                let who_galley = ui.fonts(|f| {
                                                    f.layout_no_wrap(
                                                        who_lbl.clone(),
                                                        FontId::new(
                                                            11.5,
                                                            FontFamily::Name("semibold".into()),
                                                        ),
                                                        style.label_fg,
                                                    )
                                                });
                                                let tag_w =
                                                    10.0 + 4.0 + who_galley.size().x + 4.0;
                                                let tag_h = who_galley.size().y.max(22.0);
                                                let (tag_rect, tag_resp) = ui.allocate_exact_size(
                                                    vec2(tag_w, tag_h),
                                                    Sense::click(),
                                                );
                                                let dot_center = pos2(
                                                    tag_rect.left() + 5.0,
                                                    tag_rect.center().y,
                                                );
                                                ui.painter().circle_filled(
                                                    dot_center,
                                                    3.0,
                                                    style.dot,
                                                );
                                                let text_col = if tag_resp.hovered() {
                                                    p.fg
                                                } else {
                                                    style.label_fg
                                                };
                                                ui.painter().galley(
                                                    pos2(
                                                        tag_rect.left() + 14.0,
                                                        tag_rect.center().y
                                                            - who_galley.size().y * 0.5,
                                                    ),
                                                    who_galley,
                                                    text_col,
                                                );
                                                if tag_resp.has_focus() {
                                                    ui.painter().rect_stroke(
                                                        tag_rect.expand(2.0),
                                                        CornerRadius::same(4),
                                                        Stroke::new(1.5_f32, style.label_fg),
                                                        StrokeKind::Outside,
                                                    );
                                                }
                                                tag_resp.widget_info(|| egui::WidgetInfo::labeled(
                                                    egui::WidgetType::Button, true, format!("Change speaker for this turn, {who_lbl}"),
                                                ));
                                                if tag_resp.on_hover_cursor(egui::CursorIcon::PointingHand)
                                                    .on_hover_text("Change speaker for this turn").clicked()
                                                {
                                                    let key = (note.id, turn_idx);
                                                    state.speaker_picker = (state.speaker_picker != Some(key)).then_some(key);
                                                }
                                            }
                                            ui.label(
                                                RichText::new(&ts_lbl)
                                                    .font(FontId::monospace(11.0))
                                                    .color(if is_highlighted {
                                                        p.accent
                                                    } else {
                                                        style.ts_fg
                                                    }),
                                            );
                                        });
                                    });
                                    ui.add(
                                        Label::new(
                                            RichText::new(&turn.text)
                                                .size(13.0)
                                                .line_height(Some(19.0))
                                                .color(p.fg),
                                        )
                                        .wrap()
                                        .selectable(true),
                                    );
                                });
                            });
                    });
                    if !is_you && state.speaker_picker == Some((note.id, turn_idx)) {
                        ui.add_space(4.0);
                        Frame::default()
                            .fill(p.surface)
                            .stroke(Stroke::new(1.0_f32, blend(p.line_soft(), style.dot, 0.45)))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                let picker_inner_w = (avail_w - 20.0).max(160.0);
                                ui.set_min_width(picker_inner_w);
                                ui.set_max_width(picker_inner_w);
                                ui.label(
                                    RichText::new(format!("Change {who_lbl} for this turn only"))
                                        .size(12.0)
                                        .strong()
                                        .color(p.muted),
                                );
                                ui.add_space(4.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
                                    for target in [None, Some(1), Some(2), Some(3), Some(4)] {
                                        if target == turn.speaker_id {
                                            continue;
                                        }
                                        let base = target.map_or_else(
                                            || "System".to_owned(),
                                            |id| format!("Speaker {id}"),
                                        );
                                        let name = note.resolve_speaker_name(&base);
                                        let label = if name == base {
                                            base
                                        } else {
                                            format!("{name} ({base})")
                                        };
                                        if widgets::secondary_btn(ui, p, &label, true).clicked() {
                                            let original = turn
                                                .seg_indices
                                                .iter()
                                                .map(|&i| (i, note.segments[i].clone()))
                                                .collect();
                                            actions.push(UiAction::MeetingChangeSpeaker(
                                                crate::meeting::SpeakerChange {
                                                    note_id: note.id,
                                                    original,
                                                    names: note.speaker_names.clone(),
                                                    target,
                                                },
                                            ));
                                        }
                                    }
                                    if widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                                        state.speaker_picker = None;
                                    }
                                });
                            });
                    }
                    if is_highlighted && needs_scroll {
                        row_resp.response.scroll_to_me(Some(Align::Center));
                        ui.ctx().data_mut(|d| d.insert_temp(scroll_mem_id, jump_secs));
                    }
                }
            } else if state.notes[idx].transcript.trim().is_empty() {
                ui.label(
                    RichText::new("No transcript recorded.")
                        .size(12.8)
                        .italics()
                        .color(p.muted),
                );
            } else {
                ui.add(
                    Label::new(
                        RichText::new(state.notes[idx].transcript.trim())
                            .size(13.0)
                            .color(p.muted),
                    )
                    .wrap()
                    .selectable(true),
                );
            }
        });
}

fn skill_running_label(progress: Option<(usize, usize)>) -> String {
    match progress {
        Some((0, _)) => "Writing the result...".to_owned(),
        Some((part, parts)) if parts > 1 => {
            format!("Reading the full transcript: part {part} of {parts}...")
        }
        _ => "Running meeting skill locally...".to_owned(),
    }
}

fn render_meeting_skill_result_card(
    ui: &mut Ui,
    p: &Palette,
    state: &mut MeetingUiState,
    note_id: u64,
    actions: &mut Vec<UiAction>,
) {
    let is_owner = state.skill_note_id.is_none_or(|id| id == note_id);
    if !is_owner {
        return;
    }
    let Some(owner_idx) = state.notes.iter().position(|note| note.id == note_id) else { return };

    if state.skill_running {
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::Spinner::new().size(14.0).color(p.accent));
            ui.label(
                RichText::new(skill_running_label(state.skill_progress))
                    .size(12.2)
                    .color(p.muted),
            );
            if widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                actions.push(UiAction::MeetingCancelSkill);
            }
        });
    }

    if let Some(err) = state.skill_error.clone() {
        ui.add_space(10.0);
        let mut dismiss_err = false;
        Frame::default()
            .fill(blend(p.surface, p.rec, if p.dark { 0.14 } else { 0.09 }))
            .stroke(Stroke::new(1.0_f32, blend(p.line_soft(), p.rec, 0.55)))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(12, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(Label::new(RichText::new(&err).size(12.6).color(p.fg)).wrap());
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if widgets::secondary_btn(ui, p, "Open Voice & AI Settings", true).clicked() {
                        actions.push(UiAction::GoSettingsSection(SettingsSection::VoiceAi));
                    }
                    if widgets::ghost_btn(ui, p, "Dismiss", true).clicked() {
                        dismiss_err = true;
                    }
                });
            });
        if dismiss_err {
            state.skill_error = None;
        }
    }

    if let Some((skill_name, output)) = state.skill_output.clone() {
        let skill_incomplete = state.skill_source_incomplete || state.notes[owner_idx].incomplete;
        let skill_unreviewed_speakers = state.skill_source_unreviewed_speakers
            || meeting_qa::note_has_unreviewed_remote_speakers(&state.notes[owner_idx]);
        let skill_notice =
            meeting_qa::review_notice_for_flags(skill_incomplete, skill_unreviewed_speakers);
        ui.add_space(10.0);
        let mut clear_output = false;
        Frame::default()
            .fill(p.info_banner_fill())
            .stroke(Stroke::new(1.0_f32, blend(p.line_soft(), p.accent, 0.45)))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let skill_copy = reviewed_copy_for_flags(
                    skill_incomplete,
                    skill_unreviewed_speakers,
                    output.clone(),
                );
                ui.horizontal(|ui| {
                    widgets::badge(ui, p, &skill_name, Some(p.accent));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (xr, xresp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                        xresp.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::WidgetType::Button,
                                true,
                                "Dismiss skill output",
                            )
                        });
                        if xresp.has_focus() {
                            ui.painter().rect_stroke(
                                xr.expand(1.5),
                                CornerRadius::same(6),
                                Stroke::new(2.0_f32, p.accent),
                                egui::StrokeKind::Outside,
                            );
                        }
                        widgets::draw_close_x(
                            ui.painter(),
                            xr,
                            if xresp.hovered() || xresp.has_focus() { p.fg } else { p.muted },
                        );
                        if xresp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Dismiss skill output")
                            .clicked()
                        {
                            clear_output = true;
                        }
                    });
                });
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                    if widgets::secondary_btn(ui, p, "Copy", true).clicked() {
                        actions.push(UiAction::CopyText(skill_copy.clone(), "Copied skill output"));
                    }
                    if widgets::ghost_btn(ui, p, "Send to Lab", true).clicked() {
                        actions.push(UiAction::TransformSendToLab(skill_copy));
                    }
                });
                if let Some(notice) = skill_notice.as_deref() {
                    ui.add_space(5.0);
                    render_amber_notice_strip(ui, p, notice);
                }
                ui.add_space(5.0);
                ui.add(
                    Label::new(
                        RichText::new(&output)
                            .size(13.0)
                            .line_height(Some(19.0))
                            .color(p.fg),
                    )
                    .wrap()
                    .selectable(true),
                );
                let cited = meeting_qa::unique_cited_seconds(&output);
                if !cited.is_empty() {
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                        for secs in cited {
                            let ts_lbl = format!("[{}]", meeting_qa::format_timestamp(secs));
                            if citation_pill_btn(ui, p, &ts_lbl).clicked() {
                                trigger_citation_jump(ui.ctx(), state, note_id, secs);
                            }
                        }
                    });
                }
            });
        if clear_output {
            state.skill_output = None;
            state.skill_source_incomplete = false;
            state.skill_source_unreviewed_speakers = false;
        }
    }
}

/// Your dictations newest first, less what the filters hide, each with its place in the store.
fn matched_history<'a>(history: &'a [HistoryEntry], state: &HistoryUiState, app: Option<&str>) -> Vec<(usize, &'a HistoryEntry)> {
    let query = state.filter.trim().to_lowercase();
    history
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, entry)| {
            let exclude_non_dict =
                state.day_filter.is_some() || state.category_filter.is_some() || state.fixes_only;
            (!exclude_non_dict || !entry.is_non_dictation())
                && entry_matches_query_lowered(entry, &query)
                && state.day_filter.as_deref().is_none_or(|d| {
                    crate::insights::entry_local_date(entry)
                        .as_deref()
                        .map_or_else(|| entry.when.starts_with(d), |ld| ld == d)
                })
                && state
                    .category_filter
                    .is_none_or(|cat| crate::insights::classify_app(&entry.app_name) == cat)
                && (!state.fixes_only || crate::insights::entry_has_quality_fix(entry))
                && app.is_none_or(|app| entry.app_name.trim().eq_ignore_ascii_case(app))
        })
        .collect()
}

/// Scrolls to a day or an app, opened and with enough of it loaded.
fn jump_to(ui: &Ui, state: &mut HistoryUiState, key: &str, start: usize, count: usize) {
    state.display_limit = state.display_limit.max(start + count.min(HISTORY_PAGE_SIZE));
    state.collapsed_groups.remove(key);
    state.selected_group = Some(key.to_owned());
    state.jump_target = Some(key.to_owned());
    state.jump_frames = 2;
    ui.ctx().request_repaint();
}

/// The picture of every app you talked in, kept until your history or the pictures change.
fn history_icons(view: &UiView<'_>, state: &mut HistoryUiState) -> std::sync::Arc<std::collections::HashMap<String, String>> {
    let stored_icons = crate::storage::cached_app_icons();
    let icon_sig = (
        view.history.len(),
        view.history.last().map_or(0, |e| e.unix),
        crate::storage::app_icons_revision() as usize,
    );
    if state.cached_icon_sig != icon_sig {
        let built = widgets::build_app_icon_map(view.history, &stored_icons);
        let owned: std::collections::HashMap<String, String> =
            built.into_iter().map(|(k, v)| (k, v.to_owned())).collect();
        state.cached_icon_map = std::sync::Arc::new(owned);
        state.cached_icon_sig = icon_sig;
    }
    std::sync::Arc::clone(&state.cached_icon_map)
}

/// Render the History & 4-week stats screen with an interactive Jump-to timeline rail.
pub fn render_history(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut HistoryUiState,
    actions: &mut Vec<UiAction>,
) {
    if view.settings.new_pages() {
        return said::render(ui, p, view, state, actions);
    }
    // Top compact KPI summary strip inside machined bezel frame
    render_kpi_strip(ui, p, view);

    // Active drill-down filter banner (from Overview histogram bars, heatmap cells, Clean Rate, or Vocabulary)
    if state.has_drill() {
        ui.add_space(10.0);
        let mut parts: Vec<String> = Vec::new();
        if let Some(day) = state.day_filter.as_deref() {
            parts.push(format!("Day: {day}"));
        }
        if let Some(cat) = state.category_filter {
            parts.push(format!("App: {}", cat.short_label()));
        }
        if state.fixes_only {
            parts.push("Auto-fixes only".to_owned());
        }
        if state.drill_query && !state.filter.trim().is_empty() {
            parts.push(format!("Query: \"{}\"", state.filter.trim()));
        }
        let summary = format!("Filtered from Insights ({})", parts.join(" · "));
        Frame::default()
            .fill(p.info_banner_fill())
            .stroke(Stroke::new(1.0_f32, blend(p.line_soft(), p.accent, 0.35)))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(12, 7))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if ui.available_width() >= 540.0 {
                    ui.horizontal(|ui| {
                        let text_w = (ui.available_width() - 104.0).max(160.0);
                        ui.allocate_ui_with_layout(
                            vec2(text_w, 0.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.add(Label::new(RichText::new(&summary).size(12.2).color(p.fg)).wrap());
                            },
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::secondary_btn(ui, p, "Clear filter", true)
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                state.clear_drill();
                            }
                        });
                    });
                } else {
                    ui.add(Label::new(RichText::new(&summary).size(12.2).color(p.fg)).wrap());
                    ui.add_space(6.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::secondary_btn(ui, p, "Clear filter", true)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            state.clear_drill();
                        }
                    });
                }
            });
    }

    // Tools row: search box on left, Group by segmented control on right
    ui.add_space(12.0);
    let prev_grouping = state.grouping;
    let tools = ui.scope(|ui| render_history_tools_row(ui, p, state));
    view.tour_registry.track("insights.history", &tools.response);
    if state.display_limit == 0 || state.filter != state.last_filter || state.grouping != prev_grouping {
        state.display_limit = HISTORY_PAGE_SIZE;
        state.last_filter = state.filter.clone();
        if state.grouping != prev_grouping {
            state.selected_group = None;
            state.jump_target = None;
        }
    }

    let matched = matched_history(view.history, state, None);
    let total_matches = matched.len();

    ui.add_space(12.0);

    // Empty states
    if view.history.is_empty() {
        widgets::elevated_card(ui, p, false, Margin::symmetric(16, 16), |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(10.0);
                let (icon_rect, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
                widgets::draw_icon(ui.painter(), icon_rect, Icon::History, p.faint);
                ui.add_space(8.0);
                ui.label(RichText::new("No dictation history yet").size(15.0).strong().color(p.fg));
                ui.add_space(4.0);
                ui.add(
                    Label::new(
                        RichText::new(
                            "Completed dictations appear here with private local search, transcripts, and usage trends.",
                        )
                        .size(13.0)
                        .color(p.muted),
                    )
                    .wrap(),
                );
                ui.add_space(10.0);
            });
        });
    } else if matched.is_empty() {
        widgets::elevated_card(ui, p, false, Margin::symmetric(16, 14), |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(8.0);
                let empty_title = if !state.filter.trim().is_empty() {
                    format!("No matches for \"{}\"", state.filter.trim())
                } else {
                    "No dictations match the active Insights filter".to_owned()
                };
                ui.label(
                    RichText::new(empty_title)
                        .size(14.5)
                        .strong()
                        .color(p.fg),
                );
                ui.add_space(6.0);
                let clear_lbl = if state.has_drill() { "Clear filters" } else { "Clear search" };
                if widgets::secondary_btn(ui, p, clear_lbl, true).clicked() {
                    state.filter.clear();
                    state.clear_drill();
                    state.display_limit = HISTORY_PAGE_SIZE;
                }
                ui.add_space(8.0);
            });
        });
    } else {
        // Group ALL matched entries first so the Jump-to timeline covers every single day/app.
        // Cache the app-icon lookup map across frames until history or stored icons change.
        let icon_map = history_icons(view, state);
        let groups = group_entries(&matched, state.grouping);
        let mut group_starts: Vec<usize> = Vec::with_capacity(groups.len());
        let mut running = 0usize;
        for (_, entries) in &groups {
            group_starts.push(running);
            running += entries.len();
        }
        if state
            .selected_group
            .as_deref()
            .is_none_or(|sel| !groups.iter().any(|(k, _)| k.as_str() == sel))
        {
            state.selected_group = groups.first().map(|(k, _)| k.clone());
        }

        let avail_w = ui.available_width();
        let show_side_rail = avail_w >= 660.0 && groups.len() > 1;
        let rail_w = 152.0_f32;
        let gap = 14.0_f32;

        if show_side_rail {
            let list_w = (avail_w - rail_w - gap).max(320.0);
            let rail_scroll_h = jump_rail_scroll_height(groups.len(), ui.ctx().screen_rect().height());
            let rail_alloc_h = rail_scroll_h + 64.0;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                // Left "Jump to" timeline rail — pass explicit vertical room so the inner
                // ScrollArea does not collapse to egui's 64px minimum height.
                ui.allocate_ui_with_layout(vec2(rail_w, rail_alloc_h), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(rail_w);
                    ui.set_max_width(rail_w);
                    render_jump_rail(ui, p, &groups, &group_starts, &icon_map, state, rail_w, rail_scroll_h);
                });
                // Right history entries column
                ui.allocate_ui_with_layout(vec2(list_w, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(list_w);
                    ui.set_max_width(list_w);
                    render_history_groups_column(
                        ui,
                        p,
                        view,
                        &groups,
                        &group_starts,
                        &icon_map,
                        total_matches,
                        state,
                        actions,
                    );
                });
            });
        } else {
            if groups.len() > 1 {
                render_compact_jump_bar(ui, p, &groups, &group_starts, state);
                ui.add_space(10.0);
            }
            render_history_groups_column(
                ui,
                p,
                view,
                &groups,
                &group_starts,
                &icon_map,
                total_matches,
                state,
                actions,
            );
        }
    }

    // Footer bar with two-step clear history confirmation
    ui.add_space(12.0);
    widgets::hline(ui, p);
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        let total = view.history.len();
        let can_clear = view.snap.phase == crate::engine::Phase::Idle
            && view.stacked_in_flight == 0 && !view.file_import.active;
        if !can_clear {
            state.confirm_clear = false;
        }
        let footer_note = if total == 0 {
            "History stays private on your device.".to_owned()
        } else if total == 1 {
            "1 dictation stored locally.".to_owned()
        } else {
            format!("{} dictations stored locally.", format_count(total))
        };
        ui.label(RichText::new(footer_note).size(12.0).color(p.faint));

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if state.confirm_clear {
                if widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                    state.confirm_clear = false;
                }
                if widgets::danger_btn(ui, p, "Confirm clear", true).clicked() {
                    state.confirm_clear = false;
                    actions.push(UiAction::ClearHistory);
                }
            } else if danger_ghost_btn(ui, p, "Clear history", can_clear).clicked() {
                state.confirm_clear = true;
            }
        });
    });
}

const JUMP_RAIL_ROW_STEP: f32 = 28.0;

fn jump_rail_scroll_height(group_count: usize, screen_height: f32) -> f32 {
    let content_h = (group_count as f32) * JUMP_RAIL_ROW_STEP + 4.0;
    let max_h = (screen_height * 0.56).clamp(320.0, 480.0);
    content_h.min(max_h).max(JUMP_RAIL_ROW_STEP)
}

#[allow(clippy::too_many_arguments)]
fn render_jump_rail(
    ui: &mut Ui,
    p: &Palette,
    groups: &[(String, Vec<(usize, &HistoryEntry)>)],
    group_starts: &[usize],
    icon_map: &std::collections::HashMap<String, String>,
    state: &mut HistoryUiState,
    rail_w: f32,
    scroll_h: f32,
) {
    let content_h = (groups.len() as f32) * JUMP_RAIL_ROW_STEP + 4.0;
    let scrollable = content_h > scroll_h + 1.0;
    let title = match state.grouping {
        HistoryGrouping::Day => format!("Jump to date ({})", groups.len()),
        HistoryGrouping::App => format!("Jump to app ({})", groups.len()),
    };
    ui.allocate_ui_with_layout(vec2(rail_w, scroll_h + 44.0), Layout::top_down(Align::Min), |ui| {
        ui.set_width(rail_w);
        widgets::elevated_card(ui, p, false, Margin::symmetric(10, 10), |ui| {
            ui.label(RichText::new(&title).size(12.5).strong().color(p.muted));
            ui.add_space(6.0);
            ScrollArea::vertical()
                .id_salt("history_jump_rail_scroll")
                .min_scrolled_height(scroll_h)
                .max_height(scroll_h)
                .auto_shrink([false, false])
                .scroll_bar_visibility(if scrollable {
                    egui::scroll_area::ScrollBarVisibility::AlwaysVisible
                } else {
                    egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded
                })
                .show(ui, |ui| {
                    let sb_gutter = if scrollable { 12.0 } else { 2.0 };
                    let row_w = (ui.available_width() - sb_gutter).max(80.0);
                    for (idx, (key, entries)) in groups.iter().enumerate() {
                        let key_str = key.as_str();
                        let active = state.selected_group.as_deref() == Some(key_str);
                        let short_lbl = match state.grouping {
                            HistoryGrouping::Day => format_day_short(key_str),
                            HistoryGrouping::App => key.clone(),
                        };
                        let count_str = format_count(entries.len());
                        let (rect, resp) = ui.allocate_exact_size(vec2(row_w, 26.0), Sense::click());
                        let (base_count_col, active_fill) = p.jump_rail_count_colors(active);
                        let row_bg = if active {
                            active_fill
                        } else if resp.hovered() {
                            p.surface2
                        } else {
                            p.surface
                        };
                        let count_col = if !active && resp.hovered() {
                            Palette::ensure_text_aa(p.faint, row_bg, p.fg)
                        } else {
                            base_count_col
                        };
                        {
                            let painter = ui.painter();
                            let fill = if active {
                                active_fill
                            } else if resp.hovered() {
                                p.surface2
                            } else {
                                Color32::TRANSPARENT
                            };
                            if fill != Color32::TRANSPARENT {
                                painter.rect_filled(rect, CornerRadius::same(7), fill);
                            }
                            if active {
                                painter.rect_filled(
                                    Rect::from_min_size(pos2(rect.left() + 2.0, rect.top() + 5.0), vec2(2.5, rect.height() - 10.0)),
                                    CornerRadius::same(2),
                                    p.accent,
                                );
                            }
                        }
                        let mut text_left = rect.left() + 9.0;
                        if state.grouping == HistoryGrouping::App && key_str != "Unknown app" {
                            let icon_b64 = icon_map.get(&key_str.to_ascii_lowercase()).map(String::as_str);
                            let icon_rect = Rect::from_min_size(
                                pos2(rect.left() + 8.0, rect.center().y - 7.5),
                                vec2(15.0, 15.0),
                            );
                            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(icon_rect), |ui| {
                                widgets::app_icon(ui, p, key_str, icon_b64, 15.0);
                            });
                            text_left = rect.left() + 28.0;
                        }
                        let painter = ui.painter();
                        let lbl_col = if active || resp.hovered() { p.fg } else { p.muted };
                        let count_gal = painter.layout_no_wrap(count_str, FontId::proportional(11.0), count_col);
                        let max_chars = if state.grouping == HistoryGrouping::App { 11 } else { 15 };
                        let truncated = truncate_label(&short_lbl, max_chars);
                        let lbl_gal = painter.layout_no_wrap(truncated, FontId::proportional(12.0), lbl_col);
                        painter.galley(
                            pos2(text_left, rect.center().y - lbl_gal.size().y * 0.5),
                            lbl_gal,
                            lbl_col,
                        );
                        painter.galley(
                            pos2(rect.right() - count_gal.size().x - 6.0, rect.center().y - count_gal.size().y * 0.5),
                            count_gal,
                            count_col,
                        );
                        if resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(match state.grouping {
                                HistoryGrouping::Day => format!("{} ({} dictations)", format_day_heading(key_str), entries.len()),
                                HistoryGrouping::App => format!("{key_str} ({} dictations)", entries.len()),
                            })
                            .clicked()
                        {
                            jump_to(ui, state, key, group_starts[idx], entries.len());
                        }
                        ui.add_space(2.0);
                    }
                });
        });
    });
}

fn render_compact_jump_bar(
    ui: &mut Ui,
    p: &Palette,
    groups: &[(String, Vec<(usize, &HistoryEntry)>)],
    group_starts: &[usize],
    state: &mut HistoryUiState,
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Jump to:").size(12.5).color(p.muted));
        let selected_text = state
            .selected_group
            .as_deref()
            .map(|k| match state.grouping {
                HistoryGrouping::Day => format_day_heading(k),
                HistoryGrouping::App => k.to_owned(),
            })
            .unwrap_or_else(|| "Select…".into());
        let jump_combo_w = (ui.available_width() - 70.0).clamp(150.0, 280.0);
        widgets::bounded_combo(
            ui,
            "history_compact_jump",
            &selected_text,
            Some(&selected_text),
            jump_combo_w,
            |ui| {
                for (idx, (key, entries)) in groups.iter().enumerate() {
                    let key_str = key.as_str();
                    let lbl = match state.grouping {
                        HistoryGrouping::Day => format!("{} ({})", format_day_heading(key_str), entries.len()),
                        HistoryGrouping::App => format!("{key_str} ({})", entries.len()),
                    };
                    let selected = state.selected_group.as_deref() == Some(key_str);
                    if ui.selectable_label(selected, lbl).clicked() {
                        jump_to(ui, state, key, group_starts[idx], entries.len());
                    }
                }
            },
        );
    });
}

#[allow(clippy::too_many_arguments)]
fn render_history_groups_column(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    groups: &[(String, Vec<(usize, &HistoryEntry)>)],
    group_starts: &[usize],
    icon_map: &std::collections::HashMap<String, String>,
    total_matches: usize,
    state: &mut HistoryUiState,
    actions: &mut Vec<UiAction>,
) {
    let mut rendered_count = 0usize;
    for (group_idx, (_, entries)) in groups.iter().enumerate() {
        let start = group_starts[group_idx];
        if start >= state.display_limit {
            break;
        }
        rendered_count += entries.len().min(state.display_limit - start);
    }
    let total_stored = view.history.len();
    let is_filtered = state.has_drill() || !state.filter.trim().is_empty() || total_matches != total_stored;
    let summary = if rendered_count < total_matches {
        format!(
            "Showing {} of {} dictations",
            format_count(rendered_count),
            format_count(total_matches)
        )
    } else if is_filtered {
        format!(
            "{} of {} dictations",
            format_count(total_matches),
            format_count(total_stored)
        )
    } else if total_matches == 1 {
        "1 dictation".to_owned()
    } else {
        format!("{} dictations", format_count(total_matches))
    };
    ui.label(RichText::new(summary).size(12.0).color(p.faint));
    ui.add_space(6.0);

    let by_app = state.grouping == HistoryGrouping::App;
    for (group_idx, (key, entries)) in groups.iter().enumerate() {
        let start = group_starts[group_idx];
        if start >= state.display_limit {
            break;
        }
        let take = entries.len().min(state.display_limit - start);
        let slice = &entries[..take];
        if slice.is_empty() {
            continue;
        }
        if group_idx > 0 {
            ui.add_space(10.0);
        }

        let key_str = key.as_str();
        let heading = if by_app {
            key.clone()
        } else {
            format_day_heading(key_str)
        };
        let is_open = !state.collapsed_groups.contains(key_str);
        let header_resp = ui.horizontal(|ui| {
            let toggle = if by_app && key_str != "Unknown app" {
                let icon_b64 = icon_map.get(&key_str.to_ascii_lowercase()).map(String::as_str);
                let tri = widgets::disclosure_btn(ui, p, "", is_open, 13.5, true, p.fg);
                widgets::app_icon(ui, p, key_str, icon_b64, 20.0);
                let lbl = ui
                    .add(
                        egui::Label::new(
                            RichText::new(&heading)
                                .font(FontId::new(13.5, FontFamily::Name("semibold".into())))
                                .color(p.fg),
                        )
                        .sense(Sense::click()),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                tri.union(lbl)
            } else {
                widgets::disclosure_btn(ui, p, &heading, is_open, 13.5, true, p.fg)
            };
            if toggle.clicked() {
                if is_open {
                    state.collapsed_groups.insert(key.clone());
                } else {
                    state.collapsed_groups.remove(key_str);
                }
                state.selected_group = Some(key.clone());
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let n = entries.len();
                let count_str = if n == 1 {
                    "1 dictation".to_owned()
                } else {
                    format!("{} dictations", format_count(n))
                };
                ui.label(RichText::new(count_str).size(11.5).color(p.faint));
            });
            toggle
        });
        if state.jump_target.as_deref() == Some(key_str) {
            header_resp.response.scroll_to_me(Some(Align::TOP));
            if state.jump_frames > 1 {
                state.jump_frames -= 1;
                ui.ctx().request_repaint();
            } else {
                state.jump_frames = 0;
                state.jump_target = None;
            }
        }

        if is_open {
            ui.add_space(6.0);
            let rail_x = ui.cursor().left() + 7.0;
            let track_top = ui.cursor().top() + 18.0;
            let mut dot_positions: Vec<(f32, Color32)> = Vec::with_capacity(slice.len());

            for &(orig_idx, entry) in slice {
                let card_top = ui.cursor().top();
                let dot_color = outcome_tint(p, &entry.outcome).unwrap_or(p.accent);
                dot_positions.push((card_top + 22.0, dot_color));
                ui.horizontal_top(|ui| {
                    ui.add_space(18.0);
                    let card_w = ui.available_width().max(180.0);
                    ui.allocate_ui_with_layout(vec2(card_w, 0.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(card_w);
                        ui.set_max_width(card_w);
                        ui.push_id(orig_idx, |ui| {
                            render_history_entry_card(
                                ui,
                                p,
                                view,
                                entry,
                                orig_idx,
                                icon_map,
                                !by_app,
                                by_app,
                                &mut state.open_ids,
                                actions,
                            );
                        });
                    });
                });
                ui.add_space(8.0);
            }

            // Paint the vertical timeline rail and colored node dots
            if let Some(&(last_y, _)) = dot_positions.last() {
                let painter = ui.painter();
                if dot_positions.len() > 1 {
                    painter.line_segment(
                        [pos2(rail_x, track_top), pos2(rail_x, last_y)],
                        Stroke::new(1.5_f32, p.line),
                    );
                }
                for (cy, col) in dot_positions {
                    painter.circle_filled(pos2(rail_x, cy), 5.5, p.bg);
                    painter.circle_filled(pos2(rail_x, cy), 3.6, col);
                }
            }
        }
    }

    if rendered_count < total_matches {
        let remaining = total_matches - rendered_count;
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if widgets::secondary_btn(
                ui,
                p,
                &format!("Show more ({} remaining)", format_count(remaining)),
                true,
            )
            .clicked()
            {
                state.display_limit = rendered_count + HISTORY_PAGE_SIZE;
            }
            if remaining > HISTORY_PAGE_SIZE
                && widgets::ghost_btn(ui, p, "Load +500", true).clicked()
            {
                state.display_limit = rendered_count + HISTORY_PAGE_SIZE * 5;
            }
        });
    }
}

fn render_kpi_strip(ui: &mut Ui, p: &Palette, view: &UiView<'_>) {
    let stats = view.history_stats;

    let today_value = format_count(stats.today);
    let today_sub = if stats.today == 1 {
        "1 dictation today".to_owned()
    } else {
        format!("{} dictations today", format_count(stats.today))
    };

    let week_value = format_count(stats.words_week);
    let week_sub = if stats.week_count == 1 {
        format!("words, 1 take ({:.1} min)", stats.minutes_week)
    } else {
        format!("words, {} takes ({:.1} min)", format_count(stats.week_count), stats.minutes_week)
    };

    let pace_value = if stats.wpm > 0 {
        format!("{} WPM", stats.wpm)
    } else {
        "—".to_owned()
    };

    let speed_value = if stats.latency > 0.0 {
        format!("{:.1}s", stats.latency)
    } else {
        "—".to_owned()
    };

    let items: [(&str, String, &str); 4] = [
        ("Today", today_value, &today_sub),
        ("This week", week_value, &week_sub),
        ("Pace", pace_value, "speaking pace"),
        ("Avg speed", speed_value, "avg turnaround"),
    ];

    widgets::machined_bezel_frame(
        ui,
        p,
        false,
        true,
        Margin::symmetric(14, 9),
        |ui| {
            let avail_w = ui.available_width();
            let gap = 12.0;
            let cols = if avail_w >= 540.0 { 4 } else { 2 };
            let col_w = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).max(100.0);

            for (row_idx, row) in items.chunks(cols).enumerate() {
                if row_idx > 0 {
                    ui.add_space(6.0);
                }
                let row_resp = ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for (label, value, tooltip) in row {
                        ui.allocate_ui_with_layout(
                            vec2(col_w, 0.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.set_width(col_w);
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.label(RichText::new(*label).size(11.8).color(p.muted))
                                    .on_hover_text(*tooltip);
                                ui.add(
                                    Label::new(
                                        RichText::new(value)
                                            .size(13.5)
                                            .strong()
                                            .color(p.fg),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(*tooltip);
                            },
                        );
                    }
                });
                if cols == 4 {
                    let row_rect = row_resp.response.rect;
                    let top = row_rect.top() + 2.0;
                    let bot = row_rect.bottom() - 2.0;
                    if bot > top {
                        for div_idx in 1..cols {
                            let x = row_rect.left() + (div_idx as f32) * (col_w + gap) - gap * 0.5;
                            ui.painter().line_segment(
                                [pos2(x, top), pos2(x, bot)],
                                Stroke::new(1.0_f32, p.line_faint()),
                            );
                        }
                    }
                }
            }
        },
    );
}

fn render_history_tools_row(ui: &mut Ui, p: &Palette, state: &mut HistoryUiState) {
    let avail_w = ui.available_width().max(260.0);
    let mut render_group_by = |ui: &mut Ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(RichText::new("Group by:").size(12.5).color(p.muted));
            let selected = usize::from(state.grouping == HistoryGrouping::App);
            let resp = widgets::segmented(
                ui,
                p,
                "history_group_by_seg",
                &["Day", "App"],
                Some(&["Group dictations by date", "Group dictations by app"]),
                selected,
                false,
                true,
            );
            if let Some(idx) = resp.clicked {
                state.grouping = if idx == 1 {
                    HistoryGrouping::App
                } else {
                    HistoryGrouping::Day
                };
            }
        });
    };

    if avail_w < 520.0 {
        widgets::search_box(
            ui,
            p,
            &mut state.filter,
            "Search history… (Ctrl+F)",
            Some(HISTORY_SEARCH_ID),
            "Clear search",
            Some(avail_w),
        );
        ui.add_space(6.0);
        render_group_by(ui);
    } else {
        let group_controls_w = 186.0_f32;
        let gap = 12.0_f32;
        let search_w = (avail_w - group_controls_w - gap).max(160.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            widgets::search_box(
                ui,
                p,
                &mut state.filter,
                "Find words or an app… (Ctrl+F)",
                Some(HISTORY_SEARCH_ID),
                "Clear search",
                Some(search_w),
            );
            render_group_by(ui);
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn render_history_entry_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    entry: &HistoryEntry,
    orig_idx: usize,
    icon_map: &std::collections::HashMap<String, String>,
    show_app: bool,
    show_short_date: bool,
    open_ids: &mut std::collections::HashSet<usize>,
    actions: &mut Vec<UiAction>,
) {
    let app = entry.app_name.trim();
    let time_str = if show_short_date {
        let day = entry.when.get(..10).map(format_day_short).unwrap_or_default();
        let hhmm = extract_time_hhmm(&entry.when);
        if day.is_empty() {
            hhmm.to_owned()
        } else {
            format!("{day} {hhmm}")
        }
    } else {
        extract_time_hhmm(&entry.when).to_owned()
    };
    let dur_str = if entry.seconds > 0.0 {
        format!("{:.1}s", entry.seconds)
    } else {
        String::new()
    };
    let outcome = entry.outcome.trim();
    let meta_str = match (time_str.is_empty(), dur_str.is_empty()) {
        (false, false) => format!("{time_str}, {dur_str}"),
        (false, true) => time_str.clone(),
        (true, false) => dur_str.clone(),
        (true, true) => String::new(),
    };

    widgets::elevated_card(ui, p, false, Margin::symmetric(14, 12), |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
            if show_app && !app.is_empty() {
                let k = app.to_ascii_lowercase();
                let app_icon = icon_map
                    .get(&k)
                    .map(String::as_str)
                    .or_else(|| entry.app_icon.as_deref().filter(|s| !s.is_empty()));
                widgets::app_icon(ui, p, app, app_icon, 20.0);
                ui.label(RichText::new(app).size(13.5).strong().color(p.fg));
            } else {
                let fallback_title = if time_str.is_empty() { "Dictation" } else { time_str.as_str() };
                ui.label(RichText::new(fallback_title).size(13.5).strong().color(p.fg));
            }
            if !meta_str.is_empty() && (show_app && !app.is_empty() || !dur_str.is_empty()) {
                let shown_meta = if show_app && !app.is_empty() {
                    meta_str.as_str()
                } else {
                    dur_str.as_str()
                };
                if !shown_meta.is_empty() {
                    ui.label(RichText::new(shown_meta).size(12.0).color(p.muted));
                }
            }
            if !outcome.is_empty() {
                let label = if widgets::needs_delivery_check(outcome) && !outcome.eq_ignore_ascii_case("text sent") {
                    "Delivery not confirmed"
                } else {
                    outcome
                };
                widgets::badge(ui, p, label, outcome_tint(p, outcome));
            }
        });
        widgets::delivery_hint(ui, p, outcome);
        ui.add_space(6.0);
        // Main cleaned text (readable wrapped Label, expandable when long)
            let main_text = entry.text();
            let expand_id = ui.make_persistent_id(Id::new("hist_expand_text"));
            let char_count = main_text.chars().count();
            if char_count > LONG_ENTRY_CHAR_LIMIT {
                let expanded = ui
                    .ctx()
                    .data(|d| d.get_temp::<bool>(expand_id))
                    .unwrap_or(false);
                if expanded {
                    ui.add(
                        Label::new(RichText::new(main_text).size(14.0).color(p.fg))
                            .wrap()
                            .selectable(true),
                    );
                    if disclosure_btn(ui, p, "Show less").clicked() {
                        ui.ctx().data_mut(|d| d.insert_temp(expand_id, false));
                    }
                } else {
                    let preview: String = main_text
                        .chars()
                        .take(LONG_ENTRY_PREVIEW_CHARS)
                        .collect();
                    ui.add(
                        Label::new(RichText::new(format!("{preview}…")).size(14.0).color(p.fg))
                            .wrap()
                            .selectable(true),
                    );
                    if disclosure_btn(ui, p, "Show full text").clicked() {
                        ui.ctx().data_mut(|d| d.insert_temp(expand_id, true));
                    }
                }
            } else {
                ui.add(
                    Label::new(RichText::new(main_text).size(14.0).color(p.fg))
                        .wrap()
                        .selectable(true),
                );
            }

            // Optional collapsible "Original transcript" when raw differs from cleaned text
            let has_distinct_raw = !entry.raw.trim().is_empty() && entry.raw != main_text;
            if has_distinct_raw {
                ui.add_space(6.0);
                let is_open = open_ids.contains(&orig_idx);
                if widgets::disclosure_btn(ui, p, "Original transcript", is_open, 12.0, false, p.muted).clicked() {
                    if is_open {
                        open_ids.remove(&orig_idx);
                    } else {
                        open_ids.insert(orig_idx);
                    }
                }
                if is_open {
                    ui.add_space(4.0);
                    Frame::default()
                        .fill(p.bg)
                        .stroke(Stroke::new(1.0_f32, p.line.gamma_multiply(0.45)))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.add(
                                Label::new(RichText::new(&entry.raw).size(12.8).color(p.muted))
                                    .wrap()
                                    .selectable(true),
                            );
                        });
                }
            }

            // Action buttons row
            ui.add_space(8.0);
            let copy_enabled = !main_text.is_empty();
            let to_writing_enabled = copy_enabled && !view.transform_run.running;
            ui.horizontal_wrapped(|ui| {
                let copy_resp = widgets::secondary_btn(ui, p, "Copy", copy_enabled);
                copy_resp.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Button,
                        copy_enabled,
                        history_button_a11y_label("Copy", main_text),
                    )
                });
                if copy_resp.clicked() {
                    actions.push(UiAction::CopyText(crate::file_import::history_copy(entry, main_text), "Copied"));
                }
                if has_distinct_raw {
                    let orig_resp = widgets::ghost_btn(ui, p, "Copy original", true);
                    orig_resp.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::Button,
                            true,
                            history_button_a11y_label("Copy original", &entry.raw),
                        )
                    });
                    if orig_resp.clicked() {
                        actions.push(UiAction::CopyText(crate::file_import::history_copy(entry, &entry.raw), "Copied original"));
                    }
                }
                if !view.settings.dictation_only {
                    let writing_resp = widgets::secondary_btn(
                        ui, p, "To Writing", to_writing_enabled,
                    )
                    .on_hover_text("Edit a copy in Rewrite. Your previous draft stays in Kept.");
                    writing_resp.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::Button,
                            to_writing_enabled,
                            history_button_a11y_label("To Writing", main_text),
                        )
                    });
                    if writing_resp.clicked() {
                        actions.push(UiAction::SendRecentToWriting(crate::file_import::history_copy(entry, main_text)));
                    }
                }
                let report_a11y = history_button_a11y_label("Report a problem", main_text);
                let report_resp =
                    widgets::report_icon_btn(ui, p, p.card_composite_bg(), &report_a11y);
                if report_resp.clicked() {
                    actions.push(UiAction::OpenProblemReportForHistory(orig_idx));
                }
            });
            if !app.is_empty() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Future tone").size(11.5).color(p.muted));
                    let rule_idx = view
                        .settings
                        .app_tone_rules
                        .iter()
                        .position(|r| crate::app_tone::same_app_rule(&r.app, app));
                    let explicit_tone = rule_idx.map(|i| view.settings.app_tone_rules[i].tone);
                    let current_label = match explicit_tone {
                        Some(t) => t.ui_label(),
                        None => "Auto",
                    };
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.scope(|ui| {
                            ui.spacing_mut().interact_size.y = 18.0;
                            ui.spacing_mut().button_padding = vec2(5.0, 1.5);
                            ui.spacing_mut().icon_width = 10.0;
                            ui.spacing_mut().icon_spacing = 3.0;
                            ComboBox::from_id_salt(("hist_tone", orig_idx))
                                .width(72.0_f32.min(ui.available_width().max(64.0)))
                                .height(260.0)
                                .truncate()
                                .selected_text(
                                    RichText::new(current_label).size(10.5).color(p.muted),
                                )
                                .show_ui(ui, |ui| {
                                    ui.label(
                                        RichText::new(format!("Tone for {app}"))
                                            .size(11.0)
                                            .color(p.faint),
                                    );
                                    if crate::app_tone::is_browser_app(app) {
                                        ui.label(
                                            RichText::new(format!("Overrides all sites in {app}"))
                                                .size(11.0)
                                                .color(p.amber),
                                        );
                                    }
                                    ui.separator();
                                    if ui
                                        .selectable_label(explicit_tone.is_none(), "Auto (built-in)")
                                        .clicked()
                                    {
                                        if let Some(i) = rule_idx {
                                            actions.push(UiAction::DeleteAppToneRule(i));
                                        }
                                    }
                                    for preset in [
                                        crate::app_tone::TonePreset::Casual,
                                        crate::app_tone::TonePreset::Polished,
                                        crate::app_tone::TonePreset::Technical,
                                        crate::app_tone::TonePreset::Default,
                                    ] {
                                        let lbl = preset.ui_label();
                                        let active = explicit_tone == Some(preset);
                                        if ui.selectable_label(active, lbl).clicked() && !active {
                                            actions.push(UiAction::AddAppToneRule {
                                                app: app.to_owned(),
                                                tone: preset,
                                                source: super::ToneRuleSource::History,
                                            });
                                        }
                                    }
                                    if !view.settings.dictation_only {
                                        ui.separator();
                                        if ui
                                            .selectable_label(false, "Manage app tones in Insights...")
                                            .clicked()
                                        {
                                            actions.push(UiAction::OpenFeatureOptions {
                                                window: crate::ui::FeatureWindow::Insights,
                                                home_tab: None,
                                                highlight: Some("insights.history"),
                                            });
                                        }
                                    }
                                })
                                .response
                                .on_hover_text(format!(
                                    "Applies to future dictation in {app} with AI cleanup on. This entry stays unchanged."
                                ));
                        });
                    });
                });
            }
        });
}

// ---------------------------------------------------------------------------
// Local micro-widgets
// ---------------------------------------------------------------------------

fn format_segment_ts(ms: u64) -> String {
    let total_secs = ms / 1000;
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins}:{secs:02}")
}

fn audio_source_pill(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    system_on: bool,
    enabled: bool,
) -> Response {
    let fill = if system_on {
        blend(p.surface, p.accent, 0.14)
    } else {
        p.surface2
    };
    let fg = if !enabled {
        p.faint
    } else if system_on {
        p.fg
    } else {
        p.muted
    };
    let stroke_col = if system_on && enabled {
        blend(p.line, p.accent, 0.55)
    } else {
        p.line
    };
    let btn = egui::Button::new(RichText::new(label).size(12.0).strong().color(fg))
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, stroke_col))
        .corner_radius(CornerRadius::same(99))
        .min_size(vec2(0.0, 28.0));
    let resp = ui.add_enabled(enabled, btn);
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, system_on, label)
    });
    if resp.has_focus() {
        ui.painter().rect_stroke(
            resp.rect,
            CornerRadius::same(99),
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Inside,
        );
    }
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Click to toggle system audio loopback capture")
    } else {
        resp.on_hover_text("Audio source is locked while a meeting is in progress")
    }
}

fn disclosure_btn(ui: &mut Ui, p: &Palette, label: &str) -> Response {
    let btn = egui::Button::new(RichText::new(label).size(12.5).color(p.muted))
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(6))
        .min_size(vec2(0.0, 24.0));
    ui.add(btn).on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn danger_ghost_btn(ui: &mut Ui, p: &Palette, text: &str, enabled: bool) -> Response {
    if !enabled {
        let b = egui::Button::new(RichText::new(text).size(13.0).color(p.disabled_btn_fg()))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(8))
            .min_size(vec2(0.0, 32.0));
        return widgets::add_disabled_btn(ui, b);
    }
    let id = ui.make_persistent_id(Id::new(("danger_ghost", text)));
    let was_hovered = ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let (fg, fill) = if was_hovered {
        p.danger_btn_colors()
    } else {
        (p.muted, Color32::TRANSPARENT)
    };
    let b = egui::Button::new(RichText::new(text).size(13.0).color(fg))
        .fill(fill)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(8))
        .min_size(vec2(0.0, 32.0));
    let resp = ui.add(b);
    ui.ctx().data_mut(|d| d.insert_temp(id, resp.hovered()));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn segment_btn(ui: &mut Ui, p: &Palette, label: &str, active: bool) -> Response {
    let fill = if active { p.surface } else { Color32::TRANSPARENT };
    let stroke = if active {
        Stroke::new(1.0_f32, blend(p.line, p.accent, 0.55))
    } else {
        Stroke::NONE
    };
    let text = if active {
        RichText::new(label).size(12.5).strong().color(p.fg)
    } else {
        RichText::new(label).size(12.5).color(p.muted)
    };
    let btn = egui::Button::new(text)
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(6))
        .min_size(vec2(48.0, 26.0));
    ui.add(btn).on_hover_cursor(egui::CursorIcon::PointingHand)
}

// ---------------------------------------------------------------------------
// Formatting & grouping helpers
// ---------------------------------------------------------------------------

fn format_timer(elapsed_secs: f32) -> String {
    let total = elapsed_secs.max(0.0).floor() as u64;
    let mins = total / 60;
    let secs = total % 60;
    format!("{mins:02}:{secs:02}")
}

fn format_duration_secs(duration_secs: u64) -> String {
    let mins = duration_secs / 60;
    let secs = duration_secs % 60;
    format!("{mins}m {secs:02}s")
}

fn format_meeting_ts(ts: &str) -> String {
    let trimmed = ts.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    // Convert "YYYY-MM-DDTHH:MM:SS..." or "YYYY-MM-DD HH:MM:SS" to "YYYY-MM-DD HH:MM"
    if trimmed.len() >= 16 && trimmed.is_char_boundary(16) {
        let prefix = &trimmed[..16];
        if prefix.as_bytes().get(4) == Some(&b'-') && prefix.as_bytes().get(7) == Some(&b'-') {
            return prefix.replace('T', " ");
        }
    }
    trimmed.to_owned()
}

fn resummarize_label(summary: &str) -> &'static str {
    let trimmed = summary.trim();
    if trimmed.is_empty()
        || trimmed.starts_with("Summary unavailable")
        || trimmed.starts_with("Summarization")
    {
        "Retry summary"
    } else {
        "Re-summarize"
    }
}

const SPEAKER_REVIEW: &str = "Check speaker names against the transcript. Earlier summaries may use different labels.";

fn amber_notice_strip_colors(p: &Palette) -> (Color32, Color32, Color32, Stroke) {
    let fill = blend(p.surface, p.amber, if p.dark { 0.14 } else { 0.10 });
    let stroke = Stroke::new(1.0_f32, blend(p.line_soft(), p.amber, 0.55));
    let fg = Palette::ensure_text_aa(p.fg, fill, p.fg);
    let accent_fg = Palette::ensure_text_aa(p.amber, fill, p.fg);
    (fill, fg, accent_fg, stroke)
}

fn render_amber_notice_strip(ui: &mut Ui, p: &Palette, message: &str) {
    let (fill, fg, accent_fg, stroke) = amber_notice_strip_colors(p);
    Frame::default()
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(7))
        .inner_margin(Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(5.0, 2.0);
                ui.label(
                    RichText::new("Review:")
                        .size(11.5)
                        .strong()
                        .color(accent_fg),
                );
                ui.add(Label::new(RichText::new(message).size(11.5).color(fg)).wrap());
            });
        });
}

fn resolve_qa_review_notice(
    qa: &crate::engine::MeetingQaState,
    notes: &[MeetingNote],
) -> Option<String> {
    if let Some(notice) = meeting_qa::qa_review_notice(&qa.passages) {
        return Some(notice);
    }
    if qa.passages.is_empty() {
        if let Some(mid) = qa.meeting_id {
            if let Some(note) = notes.iter().find(|n| n.id == mid) {
                return meeting_qa::review_notice_for_flags(
                    note.incomplete,
                    meeting_qa::note_has_unreviewed_remote_speakers(note),
                );
            }
        }
    }
    None
}

/// The answer without the warning at its end, which is shown on its own.
fn answer_without_notice<'a>(answer: &'a str, notice: Option<&str>) -> &'a str {
    let trimmed = answer.trim();
    let Some(notice) = notice else { return trimmed };
    trimmed.strip_suffix(&format!("Note: {notice}")).map_or(trimmed, str::trim_end)
}

fn format_qa_answer_copy(answer: &str, notice: Option<&str>) -> String {
    let trimmed = answer.trim();
    let Some(notice) = notice.map(str::trim).filter(|n| !n.is_empty()) else {
        return trimmed.to_owned();
    };
    if trimmed.is_empty() || trimmed.contains(notice) {
        trimmed.to_owned()
    } else {
        format!("{trimmed}\n\nNote: {notice}")
    }
}

fn history_button_a11y_label(action: &str, text: &str) -> String {
    const MAX_SNIPPET_CHARS: usize = 36;
    let collapsed: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return action.to_owned();
    }
    let mut chars = collapsed.chars();
    let snippet: String = chars.by_ref().take(MAX_SNIPPET_CHARS).collect();
    if chars.next().is_some() {
        format!("{action}: {}...", snippet.trim_end())
    } else {
        format!("{action}: {snippet}")
    }
}

fn needs_speaker_review(note: &MeetingNote) -> bool {
    meeting_qa::note_has_unreviewed_remote_speakers(note)
        && (!note.summary.is_empty() || !note.action_items.is_empty())
}

fn format_meeting_summary_copy(note: &MeetingNote) -> String {
    let mut out = String::new();
    let title = if note.title.trim().is_empty() {
        "Meeting notes"
    } else {
        note.title.trim()
    };
    out.push_str(title);
    if !note.summary.trim().is_empty() {
        out.push_str("\n\nSummary:\n");
        out.push_str(note.summary.trim());
    }
    let items_txt = meeting_action_items(note);
    if !items_txt.is_empty() {
        out.push_str("\n\nAction items:\n");
        out.push_str(&items_txt);
    }
    reviewed_meeting_copy(note, out)
}

fn reviewed_copy_for_flags(incomplete: bool, unreviewed_speakers: bool, mut out: String) -> String {
    if !out.trim().is_empty() && unreviewed_speakers && !out.contains(SPEAKER_REVIEW) {
        out.push_str("\n\n");
        out.push_str(SPEAKER_REVIEW);
    }
    crate::file_import::label_copy(incomplete, out)
}

fn reviewed_meeting_copy(note: &MeetingNote, out: String) -> String {
    reviewed_copy_for_flags(
        note.incomplete,
        meeting_qa::note_has_unreviewed_remote_speakers(note),
        out,
    )
}

pub(crate) fn format_meeting_action_items_copy(note: &MeetingNote) -> String {
    reviewed_meeting_copy(note, meeting_action_items(note))
}

fn meeting_action_items(note: &MeetingNote) -> String {
    note.action_items
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|clean| format!("- {clean}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn meeting_matches_query(note: &MeetingNote, query: &str) -> bool {
    if query.trim().is_empty() {
        return true;
    }
    let hay = format!(
        "{}\n{}\n{}\n{}\n{}\n{}\n{}",
        note.title,
        note.ts,
        note.summary,
        note.my_notes,
        note.action_items.join(" "),
        note.transcript,
        note.effective_transcript()
    );
    matches_all_tokens(&hay, query)
}

fn contains_ascii_case_insensitive(haystack: &str, needle_lower: &str) -> bool {
    let n = needle_lower.as_bytes();
    if n.is_empty() {
        return true;
    }
    if needle_lower.is_ascii() {
        let h = haystack.as_bytes();
        if n.len() > h.len() {
            return false;
        }
        return h
            .windows(n.len())
            .any(|w| w.iter().zip(n).all(|(&hb, &nb)| hb.to_ascii_lowercase() == nb));
    }
    haystack.to_lowercase().contains(needle_lower)
}

fn entry_matches_query_lowered(entry: &HistoryEntry, lowered_query: &str) -> bool {
    if lowered_query.is_empty() {
        return true;
    }
    let fields = [
        entry.text(),
        entry.raw.as_str(),
        entry.app_name.as_str(),
        entry.when.as_str(),
        entry.outcome.as_str(),
        entry.engine.as_str(),
        entry.kind.as_str(),
    ];
    lowered_query.split_whitespace().all(|tok| {
        fields
            .iter()
            .any(|field| contains_ascii_case_insensitive(field, tok))
    })
}

#[cfg(test)]
fn entry_matches_query(entry: &HistoryEntry, query: &str) -> bool {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return true;
    }
    entry_matches_query_lowered(entry, &trimmed.to_lowercase())
}

fn group_entries<'a>(
    entries: &[(usize, &'a HistoryEntry)],
    grouping: HistoryGrouping,
) -> Vec<(String, Vec<(usize, &'a HistoryEntry)>)> {
    let mut groups: Vec<(String, Vec<(usize, &'a HistoryEntry)>)> = Vec::new();
    let mut index: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for &(orig_idx, entry) in entries {
        let (norm_key, display_label) = match grouping {
            HistoryGrouping::Day => {
                let d = crate::insights::entry_local_date(entry)
                    .unwrap_or_else(|| entry.when.get(..10).unwrap_or("Unknown").to_owned());
                (d.clone(), d)
            }
            HistoryGrouping::App => {
                let app = entry.app_name.trim();
                if app.is_empty() {
                    ("unknown app".to_owned(), "Unknown app".to_owned())
                } else {
                    (app.to_ascii_lowercase(), app.to_owned())
                }
            }
        };
        if let Some(&pos) = index.get(&norm_key) {
            groups[pos].1.push((orig_idx, entry));
        } else {
            let pos = groups.len();
            index.insert(norm_key, pos);
            groups.push((display_label, vec![(orig_idx, entry)]));
        }
    }
    groups
}

fn extract_time_hhmm(when: &str) -> &str {
    let trimmed = when.trim();
    if trimmed.len() >= 16 && trimmed.is_char_boundary(11) && trimmed.is_char_boundary(16) {
        return &trimmed[11..16];
    }
    trimmed
}

fn outcome_tint(p: &Palette, outcome: &str) -> Option<Color32> {
    let lower = outcome.trim().to_ascii_lowercase();
    if lower.contains("fail") || lower.contains("error") || lower.contains("cancel") {
        Some(p.rec)
    } else if widgets::needs_delivery_check(outcome)
        || lower == "kept in draftr"
        || lower.contains("copy")
        || lower.contains("retain")
        || lower.contains("fallback")
        || lower.contains("clip")
        || lower.contains("partial")
        || lower.contains("incomplete")
    {
        Some(p.amber)
    } else if lower == "paste confirmed" {
        Some(p.green)
    } else {
        None
    }
}

pub(crate) use crate::insights::month_short;

pub(crate) fn parse_ymd(key: &str) -> Option<(i32, u32, u32)> {
    let mut parts = key.trim().split('-');
    let y = parts.next()?.parse::<i32>().ok()?;
    let m = parts.next()?.parse::<u32>().ok()?;
    let d = parts.next()?.parse::<u32>().ok()?;
    if (1..=12).contains(&m) && (1..=31).contains(&d) {
        Some((y, m, d))
    } else {
        None
    }
}

fn format_day_heading(key: &str) -> String {
    if let Some((y, m, d)) = parse_ymd(key) {
        if let Some(mon) = month_short(m) {
            return format!("{mon} {d}, {y}");
        }
    }
    key.to_owned()
}

fn format_day_short(key: &str) -> String {
    if let Some((_, m, d)) = parse_ymd(key) {
        if let Some(mon) = month_short(m) {
            return format!("{mon} {d}");
        }
    }
    key.to_owned()
}

fn truncate_label(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_owned()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

fn format_count(n: usize) -> String {
    crate::formatting::format_grouped_u64(n as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_running_skill_says_which_part_of_the_call_it_is_reading() {
        assert_eq!(skill_running_label(None), "Running meeting skill locally...");
        assert_eq!(skill_running_label(Some((1, 1))), "Running meeting skill locally...");
        assert_eq!(
            skill_running_label(Some((3, 12))),
            "Reading the full transcript: part 3 of 12..."
        );
        assert_eq!(skill_running_label(Some((0, 12))), "Writing the result...");
    }

    #[test]
    fn delivery_hint_covers_live_and_reopened_entries_without_flagging_known_failures() {
        for status in ["sent to Windows · paste not confirmed", "saved · delivery not confirmed", "text sent"] {
            assert!(widgets::needs_delivery_check(status), "{status}");
        }
        for status in ["paste confirmed", "kept in Draftr", "copied to clipboard", "voice test", ""] {
            assert!(!widgets::needs_delivery_check(status), "{status}");
        }
    }

    #[test]
    fn history_reserves_green_for_confirmed_pastes() {
        let p = crate::theme::ThemeId::WarmCharcoal.palette();
        assert_eq!(outcome_tint(&p, "paste confirmed"), Some(p.green));
        for status in [
            "sent to Windows · paste not confirmed",
            "saved · delivery not confirmed",
            "text sent",
            "kept in Draftr",
            "copied to clipboard",
        ] {
            assert_eq!(outcome_tint(&p, status), Some(p.amber), "{status}");
        }
        assert_eq!(outcome_tint(&p, "paste failed"), Some(p.rec));
        for unknown in ["", "pasted", "not sent", "token", "insert skipped", "untyped"] {
            assert_ne!(outcome_tint(&p, unknown), Some(p.green), "{unknown}");
        }
    }

    #[test]
    fn formatting_helpers_handle_edge_cases() {
        assert_eq!(format_timer(-3.0), "00:00");
        assert_eq!(format_timer(65.9), "01:05");
        assert_eq!(format_duration_secs(0), "0m 00s");
        assert_eq!(format_duration_secs(125), "2m 05s");
        assert_eq!(format_meeting_ts("2026-11-25T14:32:09Z"), "2026-11-25 14:32");
        assert_eq!(extract_time_hhmm("2026-11-25 09:41:22"), "09:41");
        assert_eq!(format_count(999), "999");
        assert_eq!(format_count(2500), "2,500");
        assert_eq!(format_count(1_234_567), "1,234,567");
        assert_eq!(format_day_heading("2026-11-25"), "Nov 25, 2026");
        assert_eq!(format_day_short("2026-11-25"), "Nov 25");
        assert_eq!(format_day_short("Unknown"), "Unknown");
    }

    #[test]
    fn grouping_preserves_most_recent_order() {
        let e1 = HistoryEntry {
            when: "2026-11-25 14:00:00".into(),
            app_name: "Slack".into(),
            ..Default::default()
        };
        let e2 = HistoryEntry {
            when: "2026-11-25 13:00:00".into(),
            app_name: "VS Code".into(),
            ..Default::default()
        };
        let e3 = HistoryEntry {
            when: "2026-11-24 18:00:00".into(),
            app_name: "Slack".into(),
            ..Default::default()
        };
        let slice = [(0, &e1), (1, &e2), (2, &e3)];
        let by_day = group_entries(&slice, HistoryGrouping::Day);
        assert_eq!(by_day.len(), 2);
        assert_eq!(by_day[0].0, "2026-11-25");
        assert_eq!(by_day[0].1.len(), 2);
        assert_eq!(by_day[1].0, "2026-11-24");

        let by_app = group_entries(&slice, HistoryGrouping::App);
        assert_eq!(by_app.len(), 2);
        assert_eq!(by_app[0].0, "Slack");
        assert_eq!(by_app[0].1.len(), 2);
        assert_eq!(by_app[1].0, "VS Code");
    }

    #[test]
    fn resummarize_label_distinguishes_retry_vs_populated() {
        assert_eq!(resummarize_label(""), "Retry summary");
        assert_eq!(resummarize_label("   \n\t "), "Retry summary");
        assert_eq!(
            resummarize_label("Summary unavailable (Ollama offline)."),
            "Retry summary"
        );
        assert_eq!(
            resummarize_label("  Summary unavailable: request timed out"),
            "Retry summary"
        );
        assert_eq!(
            resummarize_label("Summarization cancelled. Transcript saved."),
            "Retry summary"
        );
        assert_eq!(
            resummarize_label("Summarization failed: HTTP 500"),
            "Retry summary"
        );
        assert_eq!(
            resummarize_label("Discussed Q4 roadmap and assigned release owners."),
            "Re-summarize"
        );
        assert_eq!(
            resummarize_label("Team noted the summary unavailable issue was fixed."),
            "Re-summarize"
        );
    }

    #[test]
    fn jump_rail_height_expands_for_many_days_instead_of_collapsing_to_two_rows() {
        // 64 days on a 720px window must get ~403px (showing ~14 days + scrollbar), never 64px.
        let many = jump_rail_scroll_height(64, 720.0);
        assert!(many >= 380.0 && many <= 480.0, "expected tall rail for 64 days, got {many}");
        // 2 days stays compact without excess blank space.
        let few = jump_rail_scroll_height(2, 720.0);
        assert!((few - 60.0).abs() < 1.0, "expected compact ~60px rail for 2 days, got {few}");
    }

    #[test]
    fn tokenized_search_matches_history_and_meetings_across_fields() {
        let entry = HistoryEntry {
            when: "2026-11-29 14:22:00".into(),
            app_name: "Slack".into(),
            raw: "let us ship rust build on tuesday".into(),
            cleaned: "Let's ship the Rust build on Tuesday.".into(),
            ..Default::default()
        };
        assert!(entry_matches_query(&entry, "tuesday slack rust"));
        assert!(!entry_matches_query(&entry, "tuesday discord"));

        let note = MeetingNote {
            id: 7,
            ts: "2026-11-29 10:00".into(),
            title: "Architecture Sync".into(),
            duration_secs: 90,
            loopback_used: true,
            summary: "Decided to ship v1.2.8 updater patch.".into(),
            action_items: vec!["Verify ed25519 signature".into()],
            transcript: "Let's test Parakeet latency locally.".into(),
            segments: Vec::new(),
            ..Default::default()
        };
        assert!(meeting_matches_query(&note, "architecture ed25519 parakeet"));
        assert!(!meeting_matches_query(&note, "architecture billing"));
    }

    #[test]
    fn saved_record_warnings_travel_with_copies_without_changing_source() {
        let mut note = MeetingNote {
            id: 101, title: "Interview".into(), transcript: "Opening only".into(),
            summary: "Discussion".into(), action_items: vec!["Read notes".into()],
            incomplete: true, ..Default::default()
        };
        let copy = format_meeting_summary_copy(&note);
        assert_eq!(copy.matches("Incomplete transcript").count(), 1);
        assert!(format_meeting_action_items_copy(&note).contains("Incomplete transcript"));
        assert_eq!(note.transcript, "Opening only");
        note.incomplete = false;
        assert!(!format_meeting_summary_copy(&note).contains("Incomplete transcript"));
        note.segments.push(crate::meeting::TranscriptSegment {
            speaker: Speaker::SystemAudio, speaker_id: Some(1), text: "Opening only".into(),
            ..Default::default()
        });
        assert!(format_meeting_summary_copy(&note).contains("Check speaker"));
    }

    #[test]
    fn meetings_ui_renders_speaker_tags_cleanly_at_compact_and_legacy_notes() {
        use crate::meeting::{Speaker, TranscriptSegment};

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
        let p = crate::theme::ThemeId::WarmCharcoal.palette();
        crate::theme::apply(&ctx, &p, 1.0);

        let dual_note = MeetingNote {
            id: 101,
            ts: "2026-11-30 12:00".into(),
            title: "Headset Sync".into(),
            duration_secs: 45,
            loopback_used: true,
            transcript: "Microphone: Let's ship today.\nSystem audio: Agreed, looks clean.\nSpeaker 2: Let me run tests.".into(),
            segments: vec![
                TranscriptSegment {
                    speaker: Speaker::Microphone,
                    speaker_id: None,
                    start_ms: 1_000,
                    end_ms: 3_000,
                    text: "Let's ship today.".into(),
                },
                TranscriptSegment {
                    speaker: Speaker::SystemAudio,
                    speaker_id: None,
                    start_ms: 4_000,
                    end_ms: 6_000,
                    text: "Agreed, looks clean.".into(),
                },
                TranscriptSegment {
                    speaker: Speaker::SystemAudio,
                    speaker_id: Some(2),
                    start_ms: 7_000,
                    end_ms: 9_000,
                    text: "Let me run tests.".into(),
                },
            ],
            summary: "Decided to ship today.".into(),
            action_items: vec!["Run final tests".into()],
            ..Default::default()
        };
        let legacy_note = MeetingNote {
            id: 102,
            ts: "2026-11-29 15:00".into(),
            title: "Legacy Mono Note".into(),
            duration_secs: 30,
            loopback_used: false,
            transcript: "Plain legacy transcript body.".into(),
            segments: Vec::new(),
            summary: "Legacy summary.".into(),
            action_items: Vec::new(),
            ..Default::default()
        };

        let mut state = MeetingUiState {
            include_system_audio: true,
            notes: vec![dual_note],
            compact_detail_open: true,
            expanded_transcripts: ["101".to_string()].into_iter().collect(),
            ..Default::default()
        };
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
        let view = UiView {
            page: crate::app::Page::Meetings,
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
            hotkey_display: "Ctrl+Space",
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
            dictionary: &crate::ui::test_stores().dictionary,
            folders: &crate::ui::test_stores().folders,
            scratchpad: &crate::ui::test_stores().scratchpad,
            tasks_store: &crate::ui::test_stores().tasks_store,
            unified_tasks: &crate::ui::test_stores().unified_tasks,
            transforms: &crate::ui::test_stores().transforms,
            transform_run: &crate::ui::test_stores().transform_run,
            style_profile: &crate::ui::test_stores().style_profile,
            insights_report: &crate::ui::test_stores().insights_report,
            voice_profile: &crate::ui::test_stores().voice_profile,
            voice_profile_cache: &crate::ui::test_stores().voice_profile_cache,
            meeting_templates: &crate::ui::test_stores().meeting_templates,
            meeting_skills: &crate::ui::test_stores().meeting_skills,
            meeting_qa: &crate::ui::test_stores().meeting_qa,
            local_llm_status: &crate::ui::test_stores().local_llm_status,
            installed_local_llm_ids: &crate::ui::test_stores().installed_local_llm_ids,
            vibe_stats: &crate::ui::test_stores().vibe_stats,
            active_call: None,
            tour_registry: &crate::ui::test_stores().tour_registry,
            checklist: &crate::ui::test_stores().checklist,
            mic_quiz: &crate::ui::test_stores().mic_quiz,
            stacked_in_flight: 0,
            deeplink_os_registered: false,
            feature_options_open: None,
            engine_popover_open: None,
        };
        let mut actions = Vec::new();
        let raw_input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 1020.0))),
            ..Default::default()
        };

        let out = ctx.run(raw_input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ScrollArea::vertical().show(ui, |ui| {
                    render_meetings(ui, &p, &view, &mut state, &mut actions);
                });
            });
        });

        let mut rendered_texts = Vec::new();
        fn collect_shape_texts(shape: &egui::epaint::Shape, out: &mut Vec<(String, egui::Pos2)>) {
            match shape {
                egui::epaint::Shape::Text(ts) => {
                    out.push((ts.galley.text().to_owned(), ts.pos));
                }
                egui::epaint::Shape::Vec(v) => {
                    for s in v {
                        collect_shape_texts(s, out);
                    }
                }
                _ => {}
            }
        }
        for clipped in &out.shapes {
            collect_shape_texts(&clipped.shape, &mut rendered_texts);
        }
        let you_pos = rendered_texts
            .iter()
            .find(|(t, _)| t == "You")
            .map(|(_, pos)| *pos)
            .expect("You label must appear for Microphone turns");
        let sys_pos = rendered_texts
            .iter()
            .find(|(t, _)| t == "System")
            .map(|(_, pos)| *pos)
            .expect("System label must appear for default SystemAudio turns");
        assert!(
            rendered_texts.iter().any(|(t, _)| t == "Speaker 2"),
            "Multi-speaker remote turns must show Speaker N labels"
        );
        assert!(
            you_pos.x > sys_pos.x + 80.0,
            "Option C asymmetric thread must right-align You ({}) further right than System ({})",
            you_pos.x,
            sys_pos.x
        );
        assert!(
            rendered_texts.iter().any(|(t, _)| t.contains("Let's ship today.")),
            "Missing You body text in rendered_texts: {rendered_texts:?}"
        );
        assert!(
            rendered_texts.iter().any(|(t, _)| t.contains("Agreed, looks clean.")),
            "Missing System body text in rendered_texts: {rendered_texts:?}"
        );
        assert!(
            rendered_texts.iter().any(|(t, _)| t.contains("Let me run tests.")),
            "Missing Speaker 2 body text in rendered_texts: {rendered_texts:?}"
        );
        assert!(rendered_texts.iter().any(|(t, _)| t == "Copy summary"));
        assert!(rendered_texts.iter().any(|(t, _)| t == "More"));
        for (txt, _) in &rendered_texts {
            assert!(!txt.contains('✓') && !txt.contains('▾'), "missing-glyph char in UI: {txt:?}");
        }
        assert_eq!(
            format_meeting_action_items_copy(&state.notes[0]),
            format!("- Run final tests\n\n{SPEAKER_REVIEW}")
        );
        assert_eq!(
            format_meeting_action_items_copy(&MeetingNote::default()),
            ""
        );

        // A click must let the user choose a person before it changes anything.
        let click_pos = pos2(sys_pos.x + 12.0, sys_pos.y + 6.0);
        let click_at = |click_pos: egui::Pos2, state: &mut MeetingUiState, actions: &mut Vec<UiAction>| {
            for events in [
                vec![
                    egui::Event::PointerMoved(click_pos),
                    egui::Event::PointerButton {
                        pos: click_pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                vec![
                    egui::Event::PointerMoved(click_pos),
                    egui::Event::PointerButton {
                        pos: click_pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            ] {
                actions.clear();
                let pass_in = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 1020.0))),
                    events,
                    ..Default::default()
                };
                let _ = ctx.run(pass_in, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ScrollArea::vertical().show(ui, |ui| {
                            render_meetings(ui, &p, &view, state, actions);
                        });
                    });
                });
            }
        };
        click_at(click_pos, &mut state, &mut actions);
        assert!(actions.is_empty(), "Opening the picker must not change the transcript");
        assert_eq!(state.notes[0].segments[1].speaker_id, None);
        assert_eq!(state.speaker_picker, Some((101, 1)));

        let mut choices = Vec::new();
        let out = ctx.run(egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 1020.0))),
            ..Default::default()
        }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ScrollArea::vertical().show(ui, |ui| {
                    render_meetings(ui, &p, &view, &mut state, &mut actions);
                });
            });
        });
        for clipped in &out.shapes {
            collect_shape_texts(&clipped.shape, &mut choices);
        }
        let (_, pos) = choices.iter().find(|(t, _)| t == "Speaker 3").unwrap();
        let click_pos = *pos + vec2(10.0, 5.0);
        click_at(click_pos, &mut state, &mut actions);
        let [UiAction::MeetingChangeSpeaker(edit)] = actions.as_slice() else { panic!("{actions:?}") };
        assert_eq!(edit.target, Some(3));
        assert_eq!(edit.original, vec![(1, state.notes[0].segments[1].clone())]);
        let undo = edit.apply(&mut state.notes[0]).unwrap();
        assert!(undo.apply(&mut state.notes[0]).is_some());
        assert_eq!(state.notes[0].segments[1].speaker_id, None);

        // Second pass at 480x760 Compact with only the legacy note so it is inside the viewport.
        let mut legacy_state = MeetingUiState {
            include_system_audio: true,
            notes: vec![legacy_note],
            compact_detail_open: true,
            expanded_transcripts: ["102".to_string()].into_iter().collect(),
            ..Default::default()
        };
        let legacy_raw_input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 760.0))),
            ..Default::default()
        };
        let legacy_out = ctx.run(legacy_raw_input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ScrollArea::vertical().show(ui, |ui| {
                    render_meetings(ui, &p, &view, &mut legacy_state, &mut actions);
                });
            });
        });
        let legacy_texts: Vec<String> = legacy_out
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::epaint::Shape::Text(ts) => Some(ts.galley.text().to_owned()),
                _ => None,
            })
            .collect();
        assert!(legacy_texts.iter().any(|t| t.contains("Plain legacy transcript body.")));
        assert!(!legacy_texts.iter().any(|t| t == "Copy action items"));
        for txt in &legacy_texts {
            assert!(!txt.contains('✓') && !txt.contains('▾'), "missing-glyph char in UI: {txt:?}");
        }
    }

    #[test]
    fn history_tone_dropdown_renders_compactly() {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        fonts.families.insert(
            egui::FontFamily::Name("humanist".into()),
            fonts.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default(),
        );
        fonts.families.insert(
            egui::FontFamily::Name("semibold".into()),
            fonts.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default(),
        );
        ctx.set_fonts(fonts);
        let p = crate::theme::ThemeId::WarmCharcoal.palette();
        crate::theme::apply(&ctx, &p, 1.0);

        let entry = HistoryEntry {
            when: "2026-11-30 14:00:00".into(),
            unix: 1_796_076_000,
            raw: "test dictation".into(),
            cleaned: "Test dictation.".into(),
            seconds: 1.0,
            processing_secs: 0.2,
            engine: "Parakeet".into(),
            outcome: "paste confirmed".into(),
            app_name: "Discord".into(),
            app_icon: None,
            kind: String::new(),
            ..Default::default()
        };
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
        let entries = [entry];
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
            dictionary: &crate::ui::test_stores().dictionary,
            folders: &crate::ui::test_stores().folders,
            scratchpad: &crate::ui::test_stores().scratchpad,
            tasks_store: &crate::ui::test_stores().tasks_store,
            unified_tasks: &crate::ui::test_stores().unified_tasks,
            transforms: &crate::ui::test_stores().transforms,
            transform_run: &crate::ui::test_stores().transform_run,
            style_profile: &crate::ui::test_stores().style_profile,
            insights_report: &crate::ui::test_stores().insights_report,
            voice_profile: &crate::ui::test_stores().voice_profile,
            voice_profile_cache: &crate::ui::test_stores().voice_profile_cache,
            meeting_templates: &crate::ui::test_stores().meeting_templates,
            meeting_skills: &crate::ui::test_stores().meeting_skills,
            meeting_qa: &crate::ui::test_stores().meeting_qa,
            local_llm_status: &crate::ui::test_stores().local_llm_status,
            installed_local_llm_ids: &crate::ui::test_stores().installed_local_llm_ids,
            vibe_stats: &crate::ui::test_stores().vibe_stats,
            active_call: None,
            tour_registry: &crate::ui::test_stores().tour_registry,
            checklist: &crate::ui::test_stores().checklist,
            mic_quiz: &crate::ui::test_stores().mic_quiz,
            stacked_in_flight: 0,
            deeplink_os_registered: false,
            feature_options_open: None,
            engine_popover_open: None,
        };
        let mut hstate = HistoryUiState::default();
        let mut actions = Vec::new();
        let mut combo_rect = Rect::NOTHING;
        let raw_input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(720.0, 640.0))),
            ..Default::default()
        };
        let _ = ctx.run(raw_input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ScrollArea::vertical().show(ui, |ui| {
                    render_history(ui, &p, &view, &mut hstate, &mut actions);
                });
                let cid = ui.make_persistent_id(("hist_tone", 1_796_076_000u64, 0usize));
                if let Some(r) = ctx.read_response(cid).map(|r| r.rect) {
                    combo_rect = r;
                }
            });
        });

        let mut text_rect = Rect::NOTHING;
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(720.0, 640.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ScrollArea::vertical().show(ui, |ui| {
                        render_history(ui, &p, &view, &mut hstate, &mut actions);
                    });
                });
            },
        );
        fn find_text(shape: &egui::epaint::Shape, label: &str) -> Option<Rect> {
            match shape {
                egui::epaint::Shape::Text(t) if t.galley.text() == label => {
                    Some(Rect::from_min_size(t.pos, t.galley.size()))
                }
                egui::epaint::Shape::Vec(v) => v.iter().find_map(|s| find_text(s, label)),
                _ => None,
            }
        }
        if let Some(r) = out.shapes.iter().find_map(|c| find_text(&c.shape, "Auto")) {
            text_rect = r;
        }
        assert_ne!(text_rect, Rect::NOTHING, "Compact Tone label 'Auto' must render");
        let writing = out.shapes.iter().find_map(|c| find_text(&c.shape, "To Writing")).unwrap();
        assert!(out.shapes.iter().any(|c| find_text(&c.shape, "Future tone").is_some()));
        if combo_rect != Rect::NOTHING {
            assert!(
                combo_rect.width() <= 84.0 && combo_rect.height() <= 24.0,
                "Expected compact Tone ComboBox <= 84x24, got {:?}",
                combo_rect
            );
        }
        assert!(text_rect.height() <= 16.0);

        // Open the History tone popup and check "Tone for Discord" + conditional "Manage in Voice & AI".
        for (click_pos, writing_click) in [(writing.center(), true), (text_rect.center(), false)] {
            for pressed in [true, false] {
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(720.0, 760.0))),
                        events: vec![
                            egui::Event::PointerMoved(click_pos),
                            egui::Event::PointerButton {
                                pos: click_pos,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: egui::Modifiers::NONE,
                            },
                        ],
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            ScrollArea::vertical().show(ui, |ui| {
                                render_history(ui, &p, &view, &mut hstate, &mut actions);
                            });
                        });
                    },
                );
            }
            if writing_click {
                assert!(actions.iter().any(|a| matches!(a, UiAction::SendRecentToWriting(t) if t == "Test dictation.")));
            }
        }
        let popup_out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(720.0, 760.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ScrollArea::vertical().show(ui, |ui| {
                        render_history(ui, &p, &view, &mut hstate, &mut actions);
                    });
                });
            },
        );
        fn collect_hist_texts(shape: &egui::epaint::Shape, out: &mut Vec<(String, Rect)>) {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    out.push((
                        t.galley.text().to_owned(),
                        Rect::from_min_size(t.pos, t.galley.size()),
                    ));
                }
                egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| collect_hist_texts(s, out)),
                _ => {}
            }
        }
        let mut popup_texts = Vec::new();
        popup_out
            .shapes
            .iter()
            .for_each(|c| collect_hist_texts(&c.shape, &mut popup_texts));
        assert!(
            popup_texts.iter().any(|(t, _)| t == "Tone for Discord"),
            "History tone menu must show 'Tone for Discord'"
        );
        let manage_pos = popup_texts
            .iter()
            .find(|(t, _)| t == "Manage app tones in Insights...")
            .map(|(_, r)| r.center())
            .unwrap_or_else(|| {
                panic!(
                    "History tone menu must show 'Manage app tones in Insights...' when !dictation_only; texts={:?}",
                    popup_texts.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>()
                )
            });
        for pressed in [true, false] {
            actions.clear();
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(720.0, 760.0))),
                    events: vec![
                        egui::Event::PointerMoved(manage_pos),
                        egui::Event::PointerButton {
                            pos: manage_pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ScrollArea::vertical().show(ui, |ui| {
                            render_history(ui, &p, &view, &mut hstate, &mut actions);
                        });
                    });
                },
            );
        }
        assert!(
            actions.iter().any(|a| matches!(
                a,
                UiAction::OpenFeatureOptions {
                    window: crate::ui::FeatureWindow::Insights,
                    ..
                }
            )),
            "Clicking Manage app tones in Insights... must emit OpenFeatureOptions(Insights), got {actions:?}"
        );

        // When dictation_only == true, reopen popup and verify "Manage app tones in Insights..." is hidden.
        let click_pos = text_rect.center();
        let mut dict_only_settings = settings.clone();
        dict_only_settings.dictation_only = true;
        let dict_view = UiView {
            settings: &dict_only_settings,
            ..view
        };
        for pressed in [true, false] {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(720.0, 760.0))),
                    events: vec![
                        egui::Event::PointerMoved(click_pos),
                        egui::Event::PointerButton {
                            pos: click_pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ScrollArea::vertical().show(ui, |ui| {
                            render_history(ui, &p, &dict_view, &mut hstate, &mut actions);
                        });
                    });
                },
            );
        }
        let dict_popup_out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(720.0, 760.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ScrollArea::vertical().show(ui, |ui| {
                        render_history(ui, &p, &dict_view, &mut hstate, &mut actions);
                    });
                });
            },
        );
        let mut dict_popup_texts = Vec::new();
        dict_popup_out
            .shapes
            .iter()
            .for_each(|c| collect_hist_texts(&c.shape, &mut dict_popup_texts));
        assert!(dict_popup_texts.iter().any(|(t, _)| t == "Tone for Discord"));
        assert!(
            !dict_popup_texts
                .iter()
                .any(|(t, _)| t == "Manage app tones in Insights..."),
            "Manage app tones in Insights... must be hidden when dictation_only == true"
        );
    }

    #[test]
    fn citation_jump_logic_picks_best_turn_and_resolves_single_or_cross_meeting_targets() {
        let turns = vec![
            TranscriptTurn {
                speaker: Speaker::Microphone,
                speaker_id: None,
                start_ms: 15_000,
                text: "Opening remarks".into(),
                seg_indices: vec![0],
            },
            TranscriptTurn {
                speaker: Speaker::SystemAudio,
                speaker_id: Some(1),
                start_ms: 125_000,
                text: "Idle VRAM unload discussion".into(),
                seg_indices: vec![1],
            },
            TranscriptTurn {
                speaker: Speaker::SystemAudio,
                speaker_id: Some(2),
                start_ms: 252_000,
                text: "Friday release decision".into(),
                seg_indices: vec![2],
            },
        ];

        assert_eq!(find_best_turn_for_timestamp(&[], 10), None);
        assert_eq!(find_best_turn_for_timestamp(&turns, 5), Some(0));
        assert_eq!(find_best_turn_for_timestamp(&turns, 15), Some(0));
        assert_eq!(find_best_turn_for_timestamp(&turns, 130), Some(1));
        assert_eq!(find_best_turn_for_timestamp(&turns, 252), Some(2));
        assert_eq!(find_best_turn_for_timestamp(&turns, 999), Some(2));

        let n1 = MeetingNote {
            id: 10,
            title: "GPU Sync".into(),
            ..Default::default()
        };
        let n2 = MeetingNote {
            id: 20,
            title: "Release Sync".into(),
            ..Default::default()
        };
        let notes = [n1, n2];
        let passages = vec![
            RetrievedPassage {
                meeting_id: 10,
                meeting_title: "GPU Sync".into(),
                timestamp_secs: 125,
                speaker: "Alex".into(),
                text: "180s idle unload".into(),
                score: 3.2,
                incomplete: false,
                unreviewed_speakers: false,
            },
            RetrievedPassage {
                meeting_id: 20,
                meeting_title: "Release Sync".into(),
                timestamp_secs: 252,
                speaker: "Speaker 2".into(),
                text: "Ship Friday".into(),
                score: 2.9,
                incomplete: false,
                unreviewed_speakers: false,
            },
        ];

        // Single-meeting Q&A targets explicit qa_meeting_id.
        assert_eq!(
            resolve_citation_jump(125, Some(10), &passages, &notes, Some(20)),
            Some((10, 125))
        );
        // Cross-meeting Q&A (qa_meeting_id = None) matches the closest retrieved passage's meeting.
        assert_eq!(
            resolve_citation_jump(252, None, &passages, &notes, Some(10)),
            Some((20, 252))
        );
        // Fallback when passages are empty uses selected_meeting_id, then first note.
        assert_eq!(
            resolve_citation_jump(45, None, &[], &notes, Some(20)),
            Some((20, 45))
        );
        assert_eq!(
            resolve_citation_jump(45, None, &[], &notes, None),
            Some((10, 45))
        );
        assert_eq!(resolve_citation_jump(45, None, &[], &[], None), None);
    }

    #[test]
    fn meetings_wave4_features_render_folders_skills_ask_drawer_and_tour_anchor() {
        use crate::meeting::{Speaker, TranscriptSegment};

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
        let p = crate::theme::ThemeId::ClassicBlueprint.palette();
        crate::theme::apply(&ctx, &p, 1.0);

        let mut folders = crate::scratchpad::FolderStore::default();
        let folder_id = folders
            .create_folder("Engineering", FolderScope::Meetings, 1)
            .unwrap()
            .id
            .clone();

        let mut speaker_names = std::collections::HashMap::new();
        speaker_names.insert("Speaker 1".to_owned(), "Alex".to_owned());

        let note = MeetingNote {
            id: 77,
            ts: "2026-12-01 10:00".into(),
            title: "Vulkan Sync".into(),
            incomplete: false,
            duration_secs: 300,
            loopback_used: true,
            folder_id: Some(folder_id),
            template_id: Some("engineering-design".into()),
            transcript: "You: Let's ship.\nAlex: Zero VRAM idle.".into(),
            segments: vec![
                TranscriptSegment {
                    speaker: Speaker::Microphone,
                    speaker_id: None,
                    start_ms: 10_000,
                    end_ms: 20_000,
                    text: "Let's ship.".into(),
                },
                TranscriptSegment {
                    speaker: Speaker::SystemAudio,
                    speaker_id: Some(1),
                    start_ms: 125_000,
                    end_ms: 140_000,
                    text: "Zero VRAM idle.".into(),
                },
            ],
            summary: "Agreed on 0 MB VRAM idle.".into(),
            action_items: vec!["Verify Vulkan unload".into()],
            completed_action_items: vec![true],
            my_notes: "Check GPU memory graph.".into(),
            speaker_names,
            extra_fields: serde_json::Map::new(),
        };

        let qa = crate::engine::MeetingQaState {
            version: 1,
            running: false,
            meeting_id: Some(77),
            question: "What did Alex decide?".into(),
            answer: "Alex confirmed zero VRAM idle [02:05].".into(),
            citations: meeting_qa::parse_timestamp_citations("Alex confirmed zero VRAM idle [02:05]."),
            passages: vec![RetrievedPassage {
                meeting_id: 77,
                meeting_title: "Vulkan Sync".into(),
                timestamp_secs: 125,
                speaker: "Alex".into(),
                text: "Zero VRAM idle.".into(),
                score: 4.0,
                incomplete: false,
                unreviewed_speakers: true,
            }],
            used_llm: true,
            error: None,
        };

        let tour_registry = crate::tour::TourRegistry::new();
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

        let view = UiView {
            page: crate::app::Page::Meetings,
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
            folders: &folders,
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
            meeting_qa: &qa,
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

        let mut state = MeetingUiState {
            include_system_audio: true,
            notes: vec![note],
            selected_meeting_id: Some(77),
            ask_drawer_open: true,
            jump_to_timestamp_secs: Some(125),
            skill_output: Some(("Decision Log".into(), "Shipped zero VRAM idle [02:05].".into())),
            ..Default::default()
        };
        let mut actions = Vec::new();
        // Verify compact 480x760 renders cleanly above the fold and registers tour anchor.
        let compact = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 760.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ScrollArea::vertical().show(ui, |ui| {
                        render_meetings(ui, &p, &view, &mut state, &mut actions);
                    });
                });
            },
        );
        assert!(
            tour_registry.rect_of("meetings.record").is_some(),
            "meetings.record TourRegistry anchor must be registered"
        );

        let mut toolbar_text = Vec::new();
        for clipped in &compact.shapes {
            collect_text_positions(&clipped.shape, &mut toolbar_text);
        }
        let text_pos = |text: &str| {
            toolbar_text.iter()
                .find(|(label, _)| label == text)
                .map(|(_, pos)| *pos)
                .unwrap_or_else(|| panic!("missing Compact Meetings toolbar text: {text}"))
        };
        let start = text_pos("Start meeting");
        let system = text_pos("System audio: On");
        let ask = text_pos("Hide Ask");
        assert!(start.y < system.y && ask.y < system.y);
        assert!(ask.x < 460.0 && ask.y < 300.0);
        assert!(text_pos("Options").y < system.y);

        // Full-height wide 900x1100 pass verifies Split List + Reader (Folders, Ask drawer, Transcript, Skills output).
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 1100.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_meetings(ui, &p, &view, &mut state, &mut actions);
                });
            },
        );
        let mut texts = Vec::new();
        fn collect(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
            match shape {
                egui::epaint::Shape::Text(t) => out.push(t.galley.text().to_owned()),
                egui::epaint::Shape::Vec(v) => {
                    for s in v {
                        collect(s, out);
                    }
                }
                _ => {}
            }
        }
        for clipped in &out.shapes {
            collect(&clipped.shape, &mut texts);
        }
        for txt in &texts {
            assert!(
                !txt.contains('✓')
                    && !txt.contains('▾')
                    && !txt.contains('▸')
                    && !txt.contains('▪')
                    && !txt.contains('✕')
                    && !txt.contains('◧')
                    && !txt.contains('⋯'),
                "missing-glyph char in Meetings UI: {txt:?}"
            );
        }
        assert!(texts.iter().any(|t| t.contains("Engineering")));
        assert!(texts.iter().any(|t| t == "[02:05]"));
        assert!(texts.iter().any(|t| t == "Alex"));
        assert!(texts.iter().any(|t| t == "Send to Lab"));
        assert!(texts.iter().any(|t| t.contains("Jumped to [02:05]")));
    }

    #[test]
    fn meetings_adaptive_split_breakpoint_and_live_studio_render() {
        assert!(meetings_uses_split_view(720.0, false));
        assert!(!meetings_uses_split_view(719.0, false));
        assert!(!meetings_uses_split_view(960.0, true));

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
        let p = crate::theme::ThemeId::ClassicBlueprint.palette();
        crate::theme::apply(&ctx, &p, 1.0);
        let stores = crate::ui::test_stores();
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
        let view = UiView {
            page: crate::app::Page::Meetings,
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
            meeting_active: true,
            meeting_summarizing: false,
            file_import: &file_import,
            toast: None,
            time_secs: 1.0,
            dictionary: &stores.dictionary,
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
            feature_options_open: None,
            engine_popover_open: None,
        };

        let mut state = MeetingUiState {
            active: true,
            include_system_audio: true,
            elapsed_secs: 65.0,
            mic_level: 0.0,
            system_level: 0.45,
            mic_muted_for_dictation: true,
            live_notes: "Key launch item".into(),
            live_transcript_open: true,
            live_segments: vec![crate::meeting::TranscriptSegment {
                speaker: Speaker::SystemAudio,
                speaker_id: Some(1),
                start_ms: 15_000,
                end_ms: 20_000,
                text: "Let's ship Friday.".into(),
            }],
            ..Default::default()
        };
        let mut actions = Vec::new();
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(860.0, 720.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_meetings(ui, &p, &view, &mut state, &mut actions);
                });
            },
        );
        let mut texts = Vec::new();
        fn collect(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
            match shape {
                egui::epaint::Shape::Text(t) => out.push(t.galley.text().to_owned()),
                egui::epaint::Shape::Vec(v) => {
                    for s in v {
                        collect(s, out);
                    }
                }
                _ => {}
            }
        }
        for clipped in &out.shapes {
            collect(&clipped.shape, &mut texts);
        }
        assert!(texts.iter().any(|t| t == "Live Meeting Studio"));
        assert!(texts.iter().any(|t| t == "Muted in meeting while dictating"));
        assert!(texts.iter().any(|t| t.contains("Live Notepad")));
        assert!(texts.iter().any(|t| t.contains("Let's ship Friday.")));
    }

    #[test]
    fn group_by_app_paginates_merges_case_insensitively_and_isolates_zero_unix_disclosures() {
        let history: Vec<crate::storage::HistoryEntry> = (0..250)
            .map(|i| crate::storage::HistoryEntry {
                when: "2026-12-07 10:00".into(),
                unix: 0,
                raw: format!("raw dictation #{i}"),
                cleaned: format!("Cleaned dictation #{i}."),
                seconds: 3.0,
                app_name: if i % 2 == 0 { "Slack".into() } else { "slack".into() },
                outcome: "paste confirmed".into(),
                ..Default::default()
            })
            .collect();
        // Verify case-insensitive grouping merges "Slack" and "slack" into 1 group.
        let refs: Vec<(usize, &crate::storage::HistoryEntry)> =
            history.iter().enumerate().rev().collect();
        let groups = group_entries(&refs, HistoryGrouping::App);
        assert_eq!(
            groups.len(),
            1,
            "case variants ('Slack' vs 'slack') must merge into one app group"
        );
        assert_eq!(groups[0].1.len(), 250);

        // Render History in Group-by-App mode and verify pagination caps rendered cards to 100 of 250.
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
        let p = crate::theme::ThemeId::ClassicBlueprint.palette();
        crate::theme::apply(&ctx, &p, 1.0);
        let stores = crate::ui::test_stores();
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
        let view = UiView {
            page: crate::app::Page::Insights,
            settings: &settings,
            snap: &snap,
            levels: &levels,
            history: &history,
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
            time_secs: 1.0,
            dictionary: &stores.dictionary,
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
            feature_options_open: None,
            engine_popover_open: None,
        };
        let mut state = HistoryUiState {
            grouping: HistoryGrouping::App,
            ..Default::default()
        };
        let mut actions = Vec::new();
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(860.0, 720.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_history(ui, &p, &view, &mut state, &mut actions);
                });
            },
        );
        let mut texts = Vec::new();
        fn collect(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
            match shape {
                egui::epaint::Shape::Text(t) => out.push(t.galley.text().to_owned()),
                egui::epaint::Shape::Vec(v) => {
                    for s in v {
                        collect(s, out);
                    }
                }
                _ => {}
            }
        }
        for clipped in &out.shapes {
            collect(&clipped.shape, &mut texts);
        }
        assert!(
            texts.iter().any(|t| t.contains("Showing 100 of 250 dictations")),
            "Group-by-App must paginate to display_limit (100 of 250); got summary candidates: {:?}",
            texts.iter().filter(|t| t.contains("250")).collect::<Vec<_>>()
        );

        // Opening entry 249 (newest, unix == 0) must not expand entry 248 (also unix == 0).
        state.open_ids.insert(249);
        let out2 = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(860.0, 720.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_history(ui, &p, &view, &mut state, &mut actions);
                });
            },
        );
        let mut texts2 = Vec::new();
        for clipped in &out2.shapes {
            collect(&clipped.shape, &mut texts2);
        }
        assert!(
            texts2.iter().any(|t| t.contains("raw dictation #249")),
            "entry 249 original transcript must expand when open_ids contains 249"
        );
        assert!(
            !texts2.iter().any(|t| t.contains("raw dictation #248")),
            "entry 248 must stay collapsed even though it shares unix == 0"
        );

        // Unicode uppercase & direct uppercase ASCII queries must match case-insensitively.
        let unicode_entry = crate::storage::HistoryEntry {
            raw: "Meet at the CAFÉ near Über HQ".into(),
            cleaned: "Meet at the café near über HQ.".into(),
            app_name: "Slack".into(),
            ..Default::default()
        };
        assert!(
            entry_matches_query(&unicode_entry, "CAFÉ"),
            "Unicode uppercase query must match case-insensitively"
        );
        assert!(
            entry_matches_query(&unicode_entry, "Slack"),
            "Direct uppercase ASCII query must match case-insensitively"
        );
    }

    fn test_ctx_with_fonts() -> egui::Context {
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
        ctx
    }

    fn collect_text_positions(shape: &egui::epaint::Shape, out: &mut Vec<(String, egui::Pos2)>) {
        match shape {
            egui::epaint::Shape::Text(ts) => {
                out.push((ts.galley.text().to_owned(), ts.pos));
            }
            egui::epaint::Shape::Vec(v) => {
                for s in v {
                    collect_text_positions(s, out);
                }
            }
            _ => {}
        }
    }

    #[test]
    fn ask_drawer_and_skill_card_disclose_incomplete_and_unreviewed_sources_on_ui_and_copy() {
        use crate::meeting::{Speaker, TranscriptSegment};

        let ctx = test_ctx_with_fonts();
        let p = crate::theme::ThemeId::ClassicBlueprint.palette();
        crate::theme::apply(&ctx, &p, 1.0);

        // Clean owner note (complete, mic-only) to prove multi-meeting skill_source_* flags drive disclosure.
        let clean_note = MeetingNote {
            id: 201,
            ts: "2026-12-03 10:00".into(),
            title: "Solo Planning".into(),
            incomplete: false,
            duration_secs: 180,
            segments: vec![TranscriptSegment {
                speaker: Speaker::Microphone,
                speaker_id: None,
                start_ms: 5_000,
                end_ms: 15_000,
                text: "Reviewed launch checklist.".into(),
            }],
            summary: "Launch checklist reviewed.".into(),
            ..Default::default()
        };
        let partial_note = MeetingNote {
            id: 202,
            ts: "2026-12-02 10:00".into(),
            title: "Canceled Call".into(),
            incomplete: true,
            duration_secs: 90,
            segments: vec![TranscriptSegment {
                speaker: Speaker::SystemAudio,
                speaker_id: Some(1),
                start_ms: 10_000,
                end_ms: 20_000,
                text: "Ship Friday.".into(),
            }],
            ..Default::default()
        };

        // Empty-passages single-meeting fallback resolves review notice from the viewed note.
        let empty_qa = crate::engine::MeetingQaState {
            meeting_id: Some(202),
            answer: "No matching transcript passages were found.".into(),
            passages: Vec::new(),
            ..Default::default()
        };
        let fallback_notice = resolve_qa_review_notice(&empty_qa, &[clean_note.clone(), partial_note.clone()])
            .expect("empty-passages fallback must check viewed meeting");
        assert!(fallback_notice.contains("incomplete transcript"));
        assert!(fallback_notice.contains("unreviewed remote speaker"));

        // format_qa_answer_copy appends once and never duplicates when already present.
        let with_notice = format_qa_answer_copy("Ship Friday [00:10].", Some(&fallback_notice));
        assert!(with_notice.contains(&fallback_notice));
        let deduped = format_qa_answer_copy(&with_notice, Some(&fallback_notice));
        assert_eq!(deduped.matches(&fallback_notice).count(), 1);

        let qa = crate::engine::MeetingQaState {
            version: 1,
            running: false,
            meeting_id: Some(202),
            question: "When are we shipping?".into(),
            answer: "Ship Friday [00:10].".into(),
            citations: meeting_qa::parse_timestamp_citations("Ship Friday [00:10]."),
            passages: vec![RetrievedPassage {
                meeting_id: 202,
                meeting_title: "Canceled Call".into(),
                timestamp_secs: 10,
                speaker: "Speaker 1".into(),
                text: "Ship Friday.".into(),
                score: 3.5,
                incomplete: true,
                unreviewed_speakers: true,
            }],
            used_llm: true,
            error: None,
        };

        let stores = crate::ui::test_stores();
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
        let view = UiView {
            page: crate::app::Page::Meetings,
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
            insights_report: &stores.insights_report,
            voice_profile: &stores.voice_profile,
            voice_profile_cache: &stores.voice_profile_cache,
            meeting_templates: &stores.meeting_templates,
            meeting_skills: &stores.meeting_skills,
            meeting_qa: &qa,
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

        let mut state = MeetingUiState {
            notes: vec![clean_note.clone(), partial_note],
            selected_meeting_id: Some(201),
            compact_detail_open: true,
            ask_drawer_open: true,
            skill_note_id: None, // multi-meeting skill (e.g. weekly-recap)
            skill_output: Some(("Weekly Recap".into(), "Key theme: ship Friday [00:10].".into())),
            skill_source_incomplete: true,
            skill_source_unreviewed_speakers: true,
            ..Default::default()
        };
        let mut actions = Vec::new();
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(860.0, 900.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_ask_meeting_drawer(ui, &p, &view, &mut state, &mut actions);
                    render_meeting_skill_result_card(ui, &p, &mut state, 201, &mut actions);
                });
            },
        );

        let mut texts = Vec::new();
        for clipped in &out.shapes {
            collect_text_positions(&clipped.shape, &mut texts);
        }
        assert!(
            texts.iter().any(|(t, _)| t.contains("incomplete transcript")),
            "expected review disclosure in Ask drawer / skill card; got: {texts:?}"
        );

        let click_label = |label: &str, state: &mut MeetingUiState, actions: &mut Vec<UiAction>| {
            let mut pos_list = Vec::new();
            let pass = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(860.0, 900.0))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_ask_meeting_drawer(ui, &p, &view, state, actions);
                        render_meeting_skill_result_card(ui, &p, state, 201, actions);
                    });
                },
            );
            for clipped in &pass.shapes {
                collect_text_positions(&clipped.shape, &mut pos_list);
            }
            let (_, pt) = pos_list
                .iter()
                .find(|(t, _)| t == label)
                .unwrap_or_else(|| panic!("missing button {label:?} in {pos_list:?}"));
            let click_pos = *pt + vec2(8.0, 5.0);
            for events in [
                vec![
                    egui::Event::PointerMoved(click_pos),
                    egui::Event::PointerButton {
                        pos: click_pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                vec![
                    egui::Event::PointerMoved(click_pos),
                    egui::Event::PointerButton {
                        pos: click_pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            ] {
                actions.clear();
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(860.0, 900.0))),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            render_ask_meeting_drawer(ui, &p, &view, state, actions);
                            render_meeting_skill_result_card(ui, &p, state, 201, actions);
                        });
                    },
                );
            }
        };

        // 1. Copy answer appends disclosure.
        click_label("Copy answer", &mut state, &mut actions);
        let Some(UiAction::CopyText(copied_ans, label)) = actions.first() else {
            panic!("expected CopyText from Copy answer, got: {actions:?}");
        };
        assert_eq!(*label, "Copied answer");
        assert!(copied_ans.contains("Ship Friday [00:10]."));
        assert!(copied_ans.contains("incomplete transcript"));

        // 2. Multi-meeting skill Copy includes both incomplete and speaker review warnings.
        click_label("Copy", &mut state, &mut actions);
        let Some(UiAction::CopyText(copied_skill, label)) = actions.first() else {
            panic!("expected CopyText from skill Copy, got: {actions:?}");
        };
        assert_eq!(*label, "Copied skill output");
        assert!(copied_skill.contains(crate::file_import::INCOMPLETE_WARNING));
        assert!(copied_skill.contains(SPEAKER_REVIEW));

        // 3. Multi-meeting skill Send to Lab includes both incomplete and speaker review warnings.
        click_label("Send to Lab", &mut state, &mut actions);
        let Some(UiAction::TransformSendToLab(lab_payload)) = actions.first() else {
            panic!("expected TransformSendToLab from Send to Lab, got: {actions:?}");
        };
        assert!(lab_payload.contains(crate::file_import::INCOMPLETE_WARNING));
        assert!(lab_payload.contains(SPEAKER_REVIEW));

        // 4. Compact 480x760 long skill name never clips Copy / Send to Lab, and offline Ask deduplicates Note text.
        let mut offline_qa = qa.clone();
        offline_qa.used_llm = false;
        offline_qa.answer = format!("Ship Friday [00:10].\n\nNote: {fallback_notice}");
        let compact_view = UiView {
            meeting_qa: &offline_qa,
            ..view
        };
        state.skill_output = Some((
            "Executive 3-Bullet Readout".into(),
            "Key decision: ship Friday [00:10].".into(),
        ));
        let compact_rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 760.0));
        let compact_out = ctx.run(
            egui::RawInput {
                screen_rect: Some(compact_rect),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_ask_meeting_drawer(ui, &p, &compact_view, &mut state, &mut actions);
                    render_meeting_skill_result_card(ui, &p, &mut state, 201, &mut actions);
                });
            },
        );
        let mut compact_texts = Vec::new();
        for c in &compact_out.shapes {
            collect_text_positions(&c.shape, &mut compact_texts);
        }
        assert!(
            compact_texts.iter().any(|(t, pos)| t == "Copy" && pos.x < 460.0),
            "Compact 480x760 skill card must keep Copy button unclipped"
        );
        assert!(
            compact_texts.iter().any(|(t, pos)| t == "Send to Lab" && pos.x < 460.0),
            "Compact 480x760 skill card must keep Send to Lab button unclipped"
        );
        let note_count = compact_texts
            .iter()
            .filter(|(t, _)| t.contains("incomplete transcript"))
            .count();
        assert_eq!(
            note_count, 2,
            "Offline Ask drawer + skill card should each display the incomplete warning once (no duplicate Note: line in Ask body)"
        );
    }

    #[test]
    fn global_speaker_rename_avoids_optimistic_mutation_and_pins_undo_above_scroll() {
        use crate::meeting::{Speaker, SpeakerChange, TranscriptSegment};

        let ctx = test_ctx_with_fonts();
        let p = crate::theme::ThemeId::WarmCharcoal.palette();
        crate::theme::apply(&ctx, &p, 1.0);

        let seg = TranscriptSegment {
            speaker: Speaker::SystemAudio,
            speaker_id: Some(1),
            start_ms: 5_000,
            end_ms: 6_000,
            text: "Yes.".into(),
        };
        let note = MeetingNote {
            id: 88,
            ts: "2026-12-03 14:00".into(),
            title: "Quick Check".into(),
            duration_secs: 60,
            segments: vec![seg.clone()],
            transcript: "Speaker 1: Yes.".into(),
            ..Default::default()
        };

        let mut state = MeetingUiState {
            notes: vec![note],
            selected_meeting_id: Some(88),
            compact_detail_open: true,
            expanded_transcripts: ["88".to_owned()].into_iter().collect(),
            renaming_speaker: Some((88, "Speaker 1".into(), "Maya".into())),
            speaker_picker: Some((88, 0)),
            undo_speaker: Some(SpeakerChange {
                note_id: 88,
                original: vec![(0, seg)],
                names: std::collections::HashMap::new(),
                target: Some(2),
            }),
            undo_speaker_rename: Some((88, "Speaker 1".into(), None)),
            ..Default::default()
        };

        let stores = crate::ui::test_stores();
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
        let view = UiView {
            page: crate::app::Page::Meetings,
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
            feature_options_open: None,
            engine_popover_open: None,
        };

        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 760.0));
        let mut actions = Vec::new();
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_meetings(ui, &p, &view, &mut state, &mut actions);
                });
            },
        );
        let mut texts = Vec::new();
        for clipped in &out.shapes {
            collect_text_positions(&clipped.shape, &mut texts);
        }

        // 1. Both undo buttons are pinned above the Transcript content (above "Rename throughout this meeting").
        let undo_chg_y = texts
            .iter()
            .find(|(t, _)| t == "Undo speaker change")
            .expect("Undo speaker change must render")
            .1
            .y;
        let undo_ren_pos = texts
            .iter()
            .find(|(t, _)| t == "Undo speaker rename")
            .expect("Undo speaker rename must render")
            .1;
        let rename_bar_y = texts
            .iter()
            .find(|(t, _)| t == "Rename throughout this meeting")
            .expect("Rename bar must render")
            .1
            .y;
        assert!(
            undo_chg_y < rename_bar_y && undo_ren_pos.y < rename_bar_y,
            "Undo bar must sit pinned above the Transcript scroll body"
        );

        // 2. Short turn ("Yes.") speaker picker renders un-cramped horizontally across row width.
        let sp2_pos = texts
            .iter()
            .find(|(t, _)| t == "Speaker 2")
            .expect("Speaker 2 choice must render")
            .1;
        let sp3_pos = texts
            .iter()
            .find(|(t, _)| t == "Speaker 3")
            .expect("Speaker 3 choice must render")
            .1;
        assert!(
            (sp2_pos.y - sp3_pos.y).abs() < 2.0 && sp3_pos.x > sp2_pos.x + 40.0,
            "Short turn picker must flow horizontally across full row width, not squeeze into 88px: sp2={sp2_pos:?}, sp3={sp3_pos:?}"
        );

        let click_at = |pt: egui::Pos2, state: &mut MeetingUiState, actions: &mut Vec<UiAction>| {
            for events in [
                vec![
                    egui::Event::PointerMoved(pt),
                    egui::Event::PointerButton {
                        pos: pt,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                vec![
                    egui::Event::PointerMoved(pt),
                    egui::Event::PointerButton {
                        pos: pt,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            ] {
                actions.clear();
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            render_meetings(ui, &p, &view, state, actions);
                        });
                    },
                );
            }
        };

        // 3. Clicking "Save" emits MeetingRenameSpeaker without optimistically mutating state.notes.
        let save_pos = texts
            .iter()
            .find(|(t, _)| t == "Save")
            .expect("Save rename button must render")
            .1;
        click_at(save_pos + vec2(8.0, 5.0), &mut state, &mut actions);
        assert_eq!(state.renaming_speaker, None);
        assert!(
            state.notes[0].speaker_names.is_empty(),
            "UI must not optimistically mutate speaker_names before disk persistence succeeds"
        );
        assert!(matches!(
            actions.as_slice(),
            [UiAction::MeetingRenameSpeaker {
                note_id: 88,
                default_label,
                display_name,
            }] if default_label == "Speaker 1" && display_name == "Maya"
        ));

        // 4. Clicking "Undo speaker rename" emits MeetingUndoSpeakerRename.
        click_at(undo_ren_pos + vec2(12.0, 5.0), &mut state, &mut actions);
        assert!(matches!(
            actions.as_slice(),
            [UiAction::MeetingUndoSpeakerRename]
        ));
    }

    #[test]
    fn meetings_list_incomplete_badge_history_partial_tint_and_contextual_a11y_labels() {
        // 1. All 39 themes pass WCAG AA contrast for amber Incomplete badge and amber notice strip.
        assert_eq!(crate::theme::ThemeId::ALL.len(), 39);
        for theme in crate::theme::ThemeId::ALL {
            let p = theme.palette();
            let (badge_fg, badge_fill, _) = widgets::badge_colors(&p, Some(p.amber), false);
            assert!(
                crate::theme::contrast_ratio(badge_fg, badge_fill) >= 4.5,
                "amber badge contrast failed on {theme:?}"
            );
            let (strip_fill, strip_fg, strip_accent, _) = amber_notice_strip_colors(&p);
            assert!(
                crate::theme::contrast_ratio(strip_fg, strip_fill) >= 4.5,
                "amber notice strip body contrast failed on {theme:?}"
            );
            assert!(
                crate::theme::contrast_ratio(strip_accent, strip_fill) >= 4.5,
                "amber notice strip label contrast failed on {theme:?}"
            );
        }

        // 2. History outcome_tint marks partial/incomplete outcomes amber and complete audio neutral.
        let p = crate::theme::ThemeId::ClassicBlueprint.palette();
        assert_eq!(outcome_tint(&p, "audio file (partial)"), Some(p.amber));
        assert_eq!(outcome_tint(&p, "incomplete"), Some(p.amber));
        assert_eq!(outcome_tint(&p, "audio file transcribed"), None);

        // 3. Meetings archive list shows amber Incomplete badge + accessible label for incomplete notes.
        let history = vec![
            HistoryEntry {
                when: "2026-12-07 09:00".into(),
                raw: "uh ship windows updater today".into(),
                cleaned: "Ship Windows updater today.".into(),
                app_name: "Slack".into(),
                outcome: "paste confirmed".into(),
                ..Default::default()
            },
            HistoryEntry {
                when: "2026-12-07 10:00".into(),
                raw: "Check Friday meeting notes.".into(),
                cleaned: "Check Friday meeting notes.".into(),
                app_name: "Notion".into(),
                outcome: "audio file (partial)".into(),
                ..Default::default()
            },
        ];
        let stores = crate::ui::test_stores();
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
        let view = UiView {
            page: crate::app::Page::Insights,
            settings: &settings,
            snap: &snap,
            levels: &levels,
            history: &history,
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
            feature_options_open: None,
            engine_popover_open: None,
        };

        let ctx = test_ctx_with_fonts();
        ctx.enable_accesskit();
        crate::theme::apply(&ctx, &p, 1.0);

        let mut m_state = MeetingUiState {
            notes: vec![
                MeetingNote {
                    id: 301,
                    ts: "2026-12-03 10:00".into(),
                    title: "Partial Recording".into(),
                    incomplete: true,
                    duration_secs: 45,
                    ..Default::default()
                },
                MeetingNote {
                    id: 302,
                    ts: "2026-12-03 11:00".into(),
                    title: "Full Recording".into(),
                    incomplete: false,
                    duration_secs: 120,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let mut m_actions = Vec::new();
        let m_out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 760.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_meetings_list_pane(
                        ui,
                        &p,
                        &view,
                        &mut m_state,
                        &[0, 1],
                        400.0,
                        false,
                        &mut m_actions,
                    );
                });
            },
        );
        let mut m_texts = Vec::new();
        for clipped in &m_out.shapes {
            collect_text_positions(&clipped.shape, &mut m_texts);
        }
        assert_eq!(
            m_texts.iter().filter(|(t, _)| t == "Incomplete").count(),
            1,
            "exactly one Incomplete badge should render for the partial meeting"
        );
        let m_update = m_out
            .platform_output
            .accesskit_update
            .expect("accesskit update for meetings list");
        assert!(
            m_update.nodes.iter().any(|(_, n)| {
                n.label()
                    .is_some_and(|l| l.contains("Partial Recording") && l.contains("Incomplete"))
            }),
            "incomplete meeting row must expose Incomplete in accessible metadata"
        );
        assert!(
            !m_update.nodes.iter().any(|(_, n)| {
                n.label()
                    .is_some_and(|l| l.contains("Full Recording") && l.contains("Incomplete"))
            }),
            "complete meeting row must not be marked Incomplete"
        );

        // 4. History action buttons expose contextual Narrator/UIA labels distinguishing each row.
        assert_eq!(
            history_button_a11y_label("To Writing", "  Ship the   release  "),
            "To Writing: Ship the release"
        );
        let mut h_state = HistoryUiState::default();
        let mut h_actions = Vec::new();
        let h_ctx = test_ctx_with_fonts();
        h_ctx.enable_accesskit();
        crate::theme::apply(&h_ctx, &p, 1.0);
        let h_out = h_ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(860.0, 900.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_history(ui, &p, &view, &mut h_state, &mut h_actions);
                });
            },
        );
        let h_update = h_out
            .platform_output
            .accesskit_update
            .expect("accesskit update for history");
        let btn_labels: Vec<&str> = h_update
            .nodes
            .iter()
            .filter(|(_, n)| n.role() == egui::accesskit::Role::Button)
            .filter_map(|(_, n)| n.label())
            .collect();
        assert!(
            btn_labels.contains(&"To Writing: Ship Windows updater today."),
            "missing contextual To Writing label for row 1: {btn_labels:?}"
        );
        assert!(
            btn_labels.contains(&"To Writing: Check Friday meeting notes."),
            "missing contextual To Writing label for row 2: {btn_labels:?}"
        );
        assert!(
            btn_labels.contains(&"Copy: Ship Windows updater today."),
            "missing contextual Copy label for row 1: {btn_labels:?}"
        );
        assert!(
            btn_labels.contains(&"Copy original: uh ship windows updater today"),
            "missing contextual Copy original label for row 1: {btn_labels:?}"
        );
        assert!(
            btn_labels.contains(&"Report a problem: Ship Windows updater today."),
            "missing contextual Report a problem label for row 1: {btn_labels:?}"
        );
    }

    #[test]
    fn history_entry_card_renders_accessible_report_icon_and_emits_action_at_desk_and_compact() {
        let p = crate::theme::ThemeId::AtelierObsidian.palette();
        let settings = crate::storage::Settings::default();
        let entry = HistoryEntry {
            when: "2026-12-16 11:04".into(),
            unix: 1_700_000_050,
            raw: "Ship the fix".into(),
            cleaned: "Ship the fix.".into(),
            seconds: 1.8,
            processing_secs: 0.25,
            engine: "Parakeet".into(),
            outcome: "paste confirmed".into(),
            app_name: "Slack".into(),
            ..Default::default()
        };
        let mut view = crate::ui::make_test_view(crate::app::Page::Insights, &settings);
        let entries = vec![entry.clone()];
        view.history = &entries;

        for (w, h) in [(900.0_f32, 600.0_f32), (480.0, 760.0)] {
            let ctx = test_ctx_with_fonts();
            ctx.enable_accesskit();
            crate::theme::apply(&ctx, &p, 1.0);
            let mut open_ids = std::collections::HashSet::new();
            let icon_map = std::collections::HashMap::new();
            let mut actions = Vec::new();
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_history_entry_card(
                            ui,
                            &p,
                            &view,
                            &entry,
                            7,
                            &icon_map,
                            true,
                            false,
                            &mut open_ids,
                            &mut actions,
                        );
                    });
                },
            );
            let upd = out
                .platform_output
                .accesskit_update
                .expect("accesskit update");
            let report_node = upd
                .nodes
                .iter()
                .find(|(_, n)| {
                    n.role() == egui::accesskit::Role::Button
                        && n.label() == Some("Report a problem: Ship the fix.")
                })
                .map(|(_, n)| n.bounds().expect("report button bounds"))
                .expect("Report a problem icon button must exist in AccessKit tree");
            let click_pos = pos2(
                ((report_node.x0 + report_node.x1) * 0.5) as f32,
                ((report_node.y0 + report_node.y1) * 0.5) as f32,
            );
            assert!(
                report_node.x1 <= f64::from(w) && report_node.y1 <= f64::from(h),
                "{w}x{h}: Report icon button bounds {report_node:?} clipped"
            );
            for pressed in [true, false] {
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h))),
                        events: vec![
                            egui::Event::PointerMoved(click_pos),
                            egui::Event::PointerButton {
                                pos: click_pos,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: egui::Modifiers::NONE,
                            },
                        ],
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            render_history_entry_card(
                                ui,
                                &p,
                                &view,
                                &entry,
                                7,
                                &icon_map,
                                true,
                                false,
                                &mut open_ids,
                                &mut actions,
                            );
                        });
                    },
                );
            }
            assert!(
                actions
                    .iter()
                    .any(|a| matches!(a, UiAction::OpenProblemReportForHistory(7))),
                "{w}x{h}: clicking Report icon button must emit OpenProblemReportForHistory(7), got {actions:?}"
            );
        }
    }
}
