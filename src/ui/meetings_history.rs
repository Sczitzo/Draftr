//! Pure-Rust native egui renderers for the Local Meeting Notetaker and History screens.

use crate::meeting::{MeetingNote, Speaker};
use crate::storage::HistoryEntry;
use crate::theme::{blend, Palette};
use crate::ui::widgets::{self, Icon};
use crate::ui::{HistoryGrouping, HistoryUiState, MeetingUiState, UiAction, UiView};
use eframe::egui::{
    self, pos2, vec2, Align, Color32, ComboBox, CornerRadius, FontFamily, FontId, Frame,
    Id, Label, Layout, Margin, Rect, Response, RichText, ScrollArea, Sense, Stroke,
    TextEdit, Ui,
};
use std::time::Duration;

const HISTORY_PAGE_SIZE: usize = 100;
const LONG_ENTRY_CHAR_LIMIT: usize = 420;
const LONG_ENTRY_PREVIEW_CHARS: usize = 380;
pub const HISTORY_SEARCH_ID: &str = "history_search_input";
pub const MEETINGS_SEARCH_ID: &str = "meetings_search_input";

pub(crate) fn matches_all_tokens(haystack: &str, query: &str) -> bool {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return true;
    }
    let hay = haystack.to_ascii_lowercase();
    trimmed
        .split_whitespace()
        .all(|tok| hay.contains(&tok.to_ascii_lowercase()))
}

/// Render the local-first Meeting Notetaker screen.
pub fn render_meetings(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut MeetingUiState,
    actions: &mut Vec<UiAction>,
) {
    if state.active || state.summarizing {
        ui.ctx().request_repaint_after(Duration::from_millis(80));
    }

    // Meeting archive header + drafting-grid double-bezel capture deck
    ui.label(
        RichText::new("Meeting archive")
            .font(widgets::serif_font(ui, 24.0))
            .color(p.fg),
    );
    ui.add_space(10.0);

    let dot_color = if state.active {
        p.rec
    } else if state.summarizing {
        p.amber
    } else {
        p.green
    };
    let dot_pulse = if state.active || state.summarizing {
        Some(((view.time_secs * 3.6).sin() as f32 * 0.5 + 0.5).clamp(0.0, 1.0))
    } else {
        None
    };

    widgets::machined_bezel_frame_motif(
        ui,
        p,
        state.active,
        true,
        widgets::BlueprintMotif::Meetings,
        Margin::symmetric(16, 14),
        |ui| {
        let timer_text = format_timer(state.elapsed_secs);
        let timer_fill = if state.active {
            blend(p.surface, p.rec, 0.16)
        } else {
            p.bg
        };
        let timer_stroke = if state.active {
            p.rec.gamma_multiply(0.55)
        } else {
            p.line_soft()
        };
        let timer_fg = if state.active { p.rec } else { p.fg };
        let can_toggle = !state.active && !state.summarizing;
        let source_label = if state.include_system_audio {
            "Mic + System audio"
        } else {
            "Mic only"
        };
        let desc = "Capture your mic and system audio locally, then generate a summary and action items.";

        let wide_header = ui.available_width() >= 520.0;
        let mut render_capture_meta = |ui: &mut Ui| {
            Frame::default()
                .fill(timer_fill)
                .stroke(Stroke::new(1.0_f32, timer_stroke))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(10, 4))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(&timer_text)
                            .font(FontId::monospace(13.5))
                            .strong()
                            .color(timer_fg),
                    );
                });

            let pill_resp = audio_source_pill(ui, p, source_label, state.include_system_audio, can_toggle);
            if pill_resp.clicked() && can_toggle {
                let next = !state.include_system_audio;
                state.include_system_audio = next;
                actions.push(UiAction::MeetingToggleSystemAudio(next));
            }
        };

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let (dot_r, _) = ui.allocate_exact_size(vec2(12.0, 14.0), Sense::hover());
            let center = dot_r.center();
            if let Some(pulse) = dot_pulse {
                ui.painter().circle_filled(center, 4.5 + pulse * 2.0, dot_color.gamma_multiply(0.28));
            }
            ui.painter().circle_filled(center, 4.0, dot_color);
            ui.label(RichText::new("Local meeting capture").size(15.0).strong().color(p.fg));

            if wide_header {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    render_capture_meta(ui);
                });
            }
        });

        if !wide_header {
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                render_capture_meta(ui);
            });
        }

        ui.add_space(6.0);
        ui.add(Label::new(RichText::new(desc).size(13.5).color(p.muted)).wrap());

        ui.add_space(12.0);
        ui.horizontal_wrapped(|ui| {
            if state.summarizing {
                ui.add(egui::Spinner::new().size(15.0).color(p.amber));
                widgets::secondary_btn(ui, p, "Transcribing & summarizing locally…", false);
                if widgets::danger_btn(ui, p, "Cancel", true).clicked() {
                    actions.push(UiAction::MeetingCancel);
                }
            } else if state.active {
                if widgets::primary_btn(ui, p, "Stop & summarize", true).clicked() {
                    actions.push(UiAction::MeetingStopAndSummarize);
                }
                if widgets::danger_btn(ui, p, "Cancel", true).clicked() {
                    actions.push(UiAction::MeetingCancel);
                }
            } else if widgets::primary_btn(ui, p, "Start meeting", true).clicked() {
                actions.push(UiAction::MeetingStart);
            }

            let status = state.status_text.trim();
            if !status.is_empty() {
                ui.add_space(4.0);
                ui.label(RichText::new(status).size(12.5).color(p.muted));
            }
        });
    });

    ui.add_space(12.0);
    let count = state.notes.len();
    let count_lbl = if count == 1 {
        "1 note".to_owned()
    } else {
        format!("{count} notes")
    };

    // Empty state or saved notes archive
    if state.notes.is_empty() {
        widgets::elevated_card(ui, p, false, Margin::symmetric(16, 16), |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(10.0);
                let (icon_rect, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
                widgets::draw_icon(ui.painter(), icon_rect, Icon::Meetings, p.faint);
                ui.add_space(8.0);
                ui.label(RichText::new("No saved meeting notes yet").size(15.0).strong().color(p.fg));
                ui.add_space(4.0);
                ui.add(
                    Label::new(
                        RichText::new(
                            "Completed meetings appear here with private local summaries, action items, and transcripts.",
                        )
                        .size(13.0)
                        .color(p.muted),
                    )
                    .wrap(),
                );
                ui.add_space(10.0);
            });
        });
        return;
    }

    // Search bar for saved meeting notes (Ctrl+F focuses)
    Frame::default()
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
                        .hint_text("Search meetings… (Ctrl+F)")
                        .frame(false)
                        .desired_width(input_w),
                );
                if !state.filter.is_empty() {
                    let clear_btn = egui::Button::new(
                        RichText::new("×").size(15.0).strong().color(p.muted),
                    )
                    .fill(Color32::TRANSPARENT)
                    .stroke(Stroke::NONE)
                    .min_size(vec2(20.0, 20.0));
                    if ui
                        .add(clear_btn)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Clear search")
                        .clicked()
                    {
                        state.filter.clear();
                    }
                }
            });
        });
    ui.add_space(10.0);

    let filter = state.filter.trim().to_owned();
    let matched_indices: Vec<usize> = state
        .notes
        .iter()
        .enumerate()
        .filter(|(_, note)| meeting_matches_query(note, &filter))
        .map(|(i, _)| i)
        .collect();
    let matched_count = matched_indices.len();
    let list_lbl = if filter.is_empty() {
        count_lbl
    } else if matched_count == 1 {
        format!("1 of {count} notes")
    } else {
        format!("{matched_count} of {count} notes")
    };

    ui.horizontal(|ui| {
        ui.label(RichText::new("Saved notes").size(13.0).strong().color(p.muted));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(&list_lbl).size(12.0).color(p.faint));
        });
    });
    ui.add_space(6.0);

    if matched_indices.is_empty() {
        widgets::elevated_card(ui, p, false, Margin::symmetric(16, 14), |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(8.0);
                ui.label(
                    RichText::new(format!("No meetings match \"{filter}\""))
                        .size(14.0)
                        .strong()
                        .color(p.fg),
                );
                ui.add_space(6.0);
                if widgets::secondary_btn(ui, p, "Clear search", true).clicked() {
                    state.filter.clear();
                }
                ui.add_space(8.0);
            });
        });
        return;
    }

    let can_resummarize = !state.active && !state.summarizing;
    for idx in matched_indices {
        let note = &state.notes[idx];
        ui.push_id(note.id, |ui| {
            render_meeting_note_card(
                ui,
                p,
                note,
                can_resummarize,
                &mut state.expanded_transcripts,
                actions,
            );
        });
        ui.add_space(6.0);
    }
}

fn render_meeting_note_card(
    ui: &mut Ui,
    p: &Palette,
    note: &MeetingNote,
    can_resummarize: bool,
    expanded_transcripts: &mut std::collections::HashSet<String>,
    actions: &mut Vec<UiAction>,
) {
    let title = if note.title.trim().is_empty() {
        "Untitled meeting"
    } else {
        note.title.trim()
    };
    let dur_lbl = format_duration_secs(note.duration_secs);
    let (src_lbl, src_tint) = if note.loopback_used {
        ("Mic + System", Some(p.accent))
    } else {
        ("Mic only", None)
    };
    let formatted_ts = format_meeting_ts(&note.ts);

    widgets::hline_soft(ui, p);
    ui.add_space(12.0);

    let compact_header = ui.available_width() < 560.0;
    if !compact_header {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
            ui.label(
                RichText::new(title)
                    .font(widgets::serif_font(ui, 18.0))
                    .color(p.fg),
            );
            widgets::badge(ui, p, &dur_lbl, None);
            widgets::badge(ui, p, src_lbl, src_tint);
            if !formatted_ts.is_empty() && ui.available_width() >= 110.0 {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(&formatted_ts).size(12.0).color(p.faint));
                });
            }
        });
    } else {
        ui.add(
            Label::new(
                RichText::new(title)
                    .font(widgets::serif_font(ui, 18.0))
                    .color(p.fg),
            )
            .wrap(),
        );
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
            widgets::badge(ui, p, &dur_lbl, None);
            widgets::badge(ui, p, src_lbl, src_tint);
            if !formatted_ts.is_empty() {
                ui.label(RichText::new(&formatted_ts).size(12.0).color(p.faint));
            }
        });
    }

    ui.add_space(6.0);
    if note.summary.trim().is_empty() {
        ui.label(RichText::new("No summary generated.").size(13.5).italics().color(p.muted));
    } else {
        ui.add(
            Label::new(
                RichText::new(note.summary.trim())
                    .size(14.0)
                    .line_height(Some(21.0))
                    .color(p.fg),
            )
            .wrap()
            .selectable(true),
        );
    }

    if !note.action_items.is_empty() {
        ui.add_space(10.0);
        ui.label(RichText::new("Action items").size(12.5).strong().color(p.muted));
        ui.add_space(4.0);
        for item in &note.action_items {
            let clean = item.trim();
            if clean.is_empty() {
                continue;
            }
            ui.horizontal_top(|ui| {
                ui.label(RichText::new("•").size(13.5).strong().color(p.accent));
                ui.add(
                    Label::new(RichText::new(clean).size(13.5).color(p.fg))
                        .wrap()
                        .selectable(true),
                );
            });
        }
    }

    ui.add_space(8.0);

    // Collapsible Transcript toggle
    let key = note.id.to_string();
    let is_open = expanded_transcripts.contains(&key);
    let word_count = note.transcript.split_whitespace().count();
    let toggle_lbl = if word_count > 0 {
        format!("Transcript ({word_count} words)")
    } else {
        "Transcript".to_owned()
    };
    if widgets::disclosure_btn(ui, p, &toggle_lbl, is_open, 12.5, false, p.accent).clicked() {
        if is_open {
            expanded_transcripts.remove(&key);
        } else {
            expanded_transcripts.insert(key.clone());
        }
    }

    if is_open {
        ui.add_space(6.0);
        Frame::default()
            .fill(p.bg)
            .stroke(Stroke::new(1.0_f32, p.line_soft()))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(12, 10))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                let turns = if !note.segments.is_empty() {
                    crate::meeting::coalesce_transcript_turns(&note.segments)
                } else {
                    Vec::new()
                };
                if !turns.is_empty() {
                    let avail_w = ui.available_width().max(180.0);
                    let max_card_w =
                        (avail_w * if avail_w < 460.0 { 0.90 } else { 0.84 }).max(180.0);
                    for (idx, turn) in turns.iter().enumerate() {
                        if idx > 0 {
                            ui.add_space(7.0);
                        }
                        let is_you = turn.speaker == Speaker::Microphone;
                        let style = p.speaker_thread_colors(is_you, turn.color_slot());
                        let who_lbl = turn.display_label();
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
                        let card_w = (header_w.max(body_unwrapped_w) + 28.0)
                            .clamp(110.0, max_card_w);
                        let pad_left = if is_you {
                            (avail_w - card_w).max(0.0)
                        } else {
                            0.0
                        };

                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            if pad_left > 0.5 {
                                ui.add_space(pad_left);
                            }
                            Frame::default()
                                .fill(style.fill)
                                .stroke(Stroke::new(1.0_f32, style.stroke))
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
                                                let tag_h = who_galley.size().y.max(18.0);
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
                                                        egui::StrokeKind::Outside,
                                                    );
                                                }
                                                if tag_resp
                                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                    .on_hover_text(
                                                        "Click to color-code remote speakers (System / Speaker 1-4)",
                                                    )
                                                    .clicked()
                                                {
                                                    actions.push(UiAction::MeetingCycleTurnSpeaker {
                                                        note_id: note.id,
                                                        seg_indices: turn.seg_indices.clone(),
                                                    });
                                                }
                                            }
                                            ui.label(
                                                RichText::new(&ts_lbl)
                                                    .font(FontId::monospace(11.0))
                                                    .color(style.ts_fg),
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
                    }
                } else if note.transcript.trim().is_empty() {
                    ui.label(
                        RichText::new("No transcript recorded.")
                            .size(12.8)
                            .italics()
                            .color(p.muted),
                    );
                } else {
                    ui.add(
                        Label::new(
                            RichText::new(note.transcript.trim())
                                .size(13.0)
                                .color(p.muted),
                        )
                        .wrap()
                        .selectable(true),
                    );
                }
            });
    }

    // Footer actions row
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        if widgets::secondary_btn(ui, p, "Copy summary", true).clicked() {
            actions.push(UiAction::CopyText(
                format_meeting_summary_copy(note),
                "Copied summary",
            ));
        }
        let action_items_copy = format_meeting_action_items_copy(note);
        if !action_items_copy.is_empty()
            && widgets::ghost_btn(ui, p, "Copy action items", true).clicked()
        {
            actions.push(UiAction::CopyText(
                action_items_copy,
                "Copied action items",
            ));
        }
        let has_transcript = !note.transcript.trim().is_empty();
        if widgets::ghost_btn(ui, p, "Copy transcript", has_transcript).clicked() {
            actions.push(UiAction::CopyText(
                note.transcript.clone(),
                "Copied transcript",
            ));
        }
        if widgets::ghost_btn(
            ui,
            p,
            resummarize_label(&note.summary),
            can_resummarize && has_transcript,
        )
        .clicked()
        {
            actions.push(UiAction::MeetingResummarize(note.id));
        }

        if ui.available_width() >= 70.0 {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if danger_ghost_btn(ui, p, "Delete", true).clicked() {
                    actions.push(UiAction::MeetingDelete(key));
                }
            });
        } else if danger_ghost_btn(ui, p, "Delete", true).clicked() {
            actions.push(UiAction::MeetingDelete(key));
        }
    });
    ui.add_space(8.0);
}

/// Render the History & 4-week stats screen with an interactive Jump-to timeline rail.
pub fn render_history(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut HistoryUiState,
    actions: &mut Vec<UiAction>,
) {
    // Top 4-card KPI stats strip (4-column on >= 640px, 2x2 on narrow)
    render_kpi_strip(ui, p, view);

    // Tools row: search box on left, Group by segmented control on right
    ui.add_space(14.0);
    let prev_grouping = state.grouping;
    render_history_tools_row(ui, p, state);
    if state.display_limit == 0 || state.filter != state.last_filter || state.grouping != prev_grouping {
        state.display_limit = HISTORY_PAGE_SIZE;
        state.last_filter = state.filter.clone();
        if state.grouping != prev_grouping {
            state.selected_group = None;
            state.jump_target = None;
        }
    }

    // Filter history entries newest-first across ALL stored entries
    let query = state.filter.trim().to_ascii_lowercase();
    let matched: Vec<&HistoryEntry> = view
        .history
        .iter()
        .rev()
        .filter(|entry| entry_matches_query(entry, &query))
        .collect();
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
                ui.label(
                    RichText::new(format!("No matches for \"{}\"", state.filter.trim()))
                        .size(14.5)
                        .strong()
                        .color(p.fg),
                );
                ui.add_space(6.0);
                if widgets::secondary_btn(ui, p, "Clear search", true).clicked() {
                    state.filter.clear();
                    state.display_limit = HISTORY_PAGE_SIZE;
                }
                ui.add_space(8.0);
            });
        });
    } else {
        // Group ALL matched entries first so the Jump-to timeline covers every single day/app
        let icon_map = widgets::build_app_icon_map(view.history);
        let groups = group_entries(&matched, state.grouping);
        let mut group_starts: Vec<usize> = Vec::with_capacity(groups.len());
        let mut running = 0usize;
        for (_, entries) in &groups {
            group_starts.push(running);
            running += entries.len();
        }
        if state.selected_group.as_deref().is_none_or(|sel| !groups.iter().any(|(k, _)| *k == sel)) {
            state.selected_group = groups.first().map(|(k, _)| (*k).to_owned());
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
            } else if danger_ghost_btn(ui, p, "Clear history", total > 0).clicked() {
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
    groups: &[(&str, Vec<&HistoryEntry>)],
    group_starts: &[usize],
    icon_map: &std::collections::HashMap<String, &str>,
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
                        let active = state.selected_group.as_deref() == Some(*key);
                        let short_lbl = match state.grouping {
                            HistoryGrouping::Day => format_day_short(key),
                            HistoryGrouping::App => (*key).to_owned(),
                        };
                        let count_str = format_count(entries.len());
                        let (rect, resp) = ui.allocate_exact_size(vec2(row_w, 26.0), Sense::click());
                        {
                            let painter = ui.painter();
                            let fill = if active {
                                blend(p.surface, p.accent, 0.16)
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
                        if state.grouping == HistoryGrouping::App && *key != "Unknown app" {
                            let icon_b64 = icon_map.get(&key.to_ascii_lowercase()).copied();
                            let icon_rect = Rect::from_min_size(
                                pos2(rect.left() + 8.0, rect.center().y - 7.5),
                                vec2(15.0, 15.0),
                            );
                            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(icon_rect), |ui| {
                                widgets::app_icon(ui, p, key, icon_b64, 15.0);
                            });
                            text_left = rect.left() + 28.0;
                        }
                        let painter = ui.painter();
                        let lbl_col = if active || resp.hovered() { p.fg } else { p.muted };
                        let count_gal = painter.layout_no_wrap(count_str, FontId::proportional(11.0), p.faint);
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
                            p.faint,
                        );
                        if resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(match state.grouping {
                                HistoryGrouping::Day => format!("{} ({} dictations)", format_day_heading(key), entries.len()),
                                HistoryGrouping::App => format!("{key} ({} dictations)", entries.len()),
                            })
                            .clicked()
                        {
                            let end = group_starts[idx] + entries.len();
                            if end > state.display_limit {
                                state.display_limit = end;
                            }
                            state.collapsed_groups.remove(*key);
                            state.selected_group = Some((*key).to_owned());
                            state.jump_target = Some((*key).to_owned());
                            state.jump_frames = 2;
                            ui.ctx().request_repaint();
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
    groups: &[(&str, Vec<&HistoryEntry>)],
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
        ComboBox::from_id_salt("history_compact_jump")
            .width((ui.available_width() - 70.0).clamp(150.0, 280.0))
            .selected_text(selected_text)
            .show_ui(ui, |ui| {
                for (idx, (key, entries)) in groups.iter().enumerate() {
                    let lbl = match state.grouping {
                        HistoryGrouping::Day => format!("{} ({})", format_day_heading(key), entries.len()),
                        HistoryGrouping::App => format!("{key} ({})", entries.len()),
                    };
                    let selected = state.selected_group.as_deref() == Some(*key);
                    if ui.selectable_label(selected, lbl).clicked() {
                        let end = group_starts[idx] + entries.len();
                        if end > state.display_limit {
                            state.display_limit = end;
                        }
                        state.collapsed_groups.remove(*key);
                        state.selected_group = Some((*key).to_owned());
                        state.jump_target = Some((*key).to_owned());
                        state.jump_frames = 2;
                        ui.ctx().request_repaint();
                    }
                }
            });
    });
}

#[allow(clippy::too_many_arguments)]
fn render_history_groups_column(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    groups: &[(&str, Vec<&HistoryEntry>)],
    group_starts: &[usize],
    icon_map: &std::collections::HashMap<String, &str>,
    total_matches: usize,
    state: &mut HistoryUiState,
    actions: &mut Vec<UiAction>,
) {
    let mut rendered_count = 0usize;
    for (group_idx, (_, entries)) in groups.iter().enumerate() {
        if group_starts[group_idx] >= state.display_limit {
            break;
        }
        rendered_count += entries.len();
    }
    let summary = if rendered_count < total_matches {
        format!(
            "Showing {} of {} dictations",
            format_count(rendered_count),
            format_count(total_matches)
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
        // Always render every entry in a started group so no day/app is ever sliced in half
        let slice = entries.as_slice();
        if slice.is_empty() {
            continue;
        }
        if group_idx > 0 {
            ui.add_space(10.0);
        }

        let heading = if by_app {
            (*key).to_owned()
        } else {
            format_day_heading(key)
        };
        let is_open = !state.collapsed_groups.contains(*key);
        let header_resp = ui.horizontal(|ui| {
            let toggle = if by_app && *key != "Unknown app" {
                let icon_b64 = icon_map.get(&key.to_ascii_lowercase()).copied();
                let tri = widgets::disclosure_btn(ui, p, "", is_open, 13.5, true, p.fg);
                widgets::app_icon(ui, p, key, icon_b64, 20.0);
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
                    state.collapsed_groups.insert((*key).to_owned());
                } else {
                    state.collapsed_groups.remove(*key);
                }
                state.selected_group = Some((*key).to_owned());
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
        if state.jump_target.as_deref() == Some(*key) {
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

            for (entry_idx, entry) in slice.iter().enumerate() {
                let card_top = ui.cursor().top();
                let dot_color = outcome_tint(p, &entry.outcome).unwrap_or(p.accent);
                dot_positions.push((card_top + 22.0, dot_color));
                ui.horizontal_top(|ui| {
                    ui.add_space(18.0);
                    let card_w = ui.available_width().max(180.0);
                    ui.allocate_ui_with_layout(vec2(card_w, 0.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(card_w);
                        ui.set_max_width(card_w);
                        ui.push_id((group_idx, entry.unix, entry_idx), |ui| {
                            render_history_entry_card(
                                ui,
                                p,
                                view,
                                entry,
                                (group_idx, entry_idx),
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
    let trend_today: Vec<Option<f64>> = stats.trend_today.iter().map(|v| v.map(|n| n as f64)).collect();
    let trend_words: Vec<Option<f64>> = stats.trend_words.iter().map(|v| v.map(|n| n as f64)).collect();
    let trend_wpm: Vec<Option<f64>> = stats.trend_wpm.iter().map(|v| v.map(|n| n as f64)).collect();

    let today_value = format_count(stats.today);
    let today_sub = if stats.today == 1 {
        "dictation".to_owned()
    } else {
        "dictations".to_owned()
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
    let pace_sub = if stats.wpm > 0 {
        "speaking pace"
    } else {
        "no recent baseline"
    };

    let speed_value = if stats.latency > 0.0 {
        format!("{:.1}s", stats.latency)
    } else {
        "—".to_owned()
    };
    let speed_sub = if stats.latency > 0.0 {
        "avg turnaround"
    } else {
        "no recent data"
    };

    let cards: [(&str, String, &str, &[Option<f64>]); 4] = [
        ("Today", today_value, &today_sub, &trend_today),
        ("This week", week_value, &week_sub, &trend_words),
        ("Pace", pace_value, pace_sub, &trend_wpm),
        ("Avg speed", speed_value, speed_sub, &stats.trend_latency),
    ];

    widgets::machined_bezel_frame_motif(
        ui,
        p,
        false,
        true,
        widgets::BlueprintMotif::History,
        Margin::symmetric(16, 14),
        |ui| {
        let avail_w = ui.available_width();
        let gap = 12.0;
        let cols = if avail_w >= 540.0 { 4 } else { 2 };
        let col_w = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).max(100.0);

        for (row_idx, row) in cards.chunks(cols).enumerate() {
            if row_idx > 0 {
                ui.add_space(10.0);
            }
            let row_resp = ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (label, value, subtitle, trend) in row {
                    render_kpi_card(ui, p, col_w, label, value, subtitle, trend);
                }
            });
            if cols == 4 {
                let row_rect = row_resp.response.rect;
                let top = row_rect.top() + 8.0;
                let bot = row_rect.bottom() - 8.0;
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
    });
}

fn render_kpi_card(
    ui: &mut Ui,
    p: &Palette,
    width: f32,
    label: &str,
    value: &str,
    subtitle: &str,
    trend: &[Option<f64>],
) {
    ui.allocate_ui_with_layout(vec2(width, 0.0), Layout::top_down(Align::Center), |ui| {
        ui.set_width(width);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(label).size(12.5).strong().color(p.muted));
            ui.add_space(2.0);
            ui.label(
                RichText::new(value)
                    .font(widgets::serif_font(ui, 26.0))
                    .color(p.fg),
            );
            ui.add_space(2.0);
            ui.add(Label::new(RichText::new(subtitle).size(11.5).color(p.faint)).wrap());
            ui.add_space(6.0);
            let spark_w = (width - 24.0).clamp(64.0, 148.0);
            widgets::sparkline(ui, p, trend, vec2(spark_w, 22.0));
        });
    });
}

fn render_history_tools_row(ui: &mut Ui, p: &Palette, state: &mut HistoryUiState) {
    let avail_w = ui.available_width().max(260.0);
    let mut render_search = |ui: &mut Ui, width: f32, hint: &str| {
        Frame::default()
            .fill(p.card_fill())
            .stroke(Stroke::new(1.0_f32, p.line_soft()))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(10, 5))
            .show(ui, |ui| {
                let inner_w = (width - 20.0).max(100.0);
                ui.set_width(inner_w);
                ui.set_max_width(inner_w);
                ui.horizontal(|ui| {
                    let (icon_rect, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                    widgets::draw_icon(ui.painter(), icon_rect, Icon::Search, p.faint);

                    let clear_reserve = if state.filter.is_empty() { 4.0 } else { 26.0 };
                    let input_w = (ui.available_width() - clear_reserve).max(60.0);
                    ui.add(
                        TextEdit::singleline(&mut state.filter)
                            .id(Id::new(HISTORY_SEARCH_ID))
                            .hint_text(hint)
                            .frame(false)
                            .desired_width(input_w),
                    );

                    if !state.filter.is_empty() {
                        let clear_btn = egui::Button::new(
                            RichText::new("×").size(15.0).strong().color(p.muted),
                        )
                        .fill(Color32::TRANSPARENT)
                        .stroke(Stroke::NONE)
                        .min_size(vec2(20.0, 20.0));
                        if ui
                            .add(clear_btn)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Clear search")
                            .clicked()
                        {
                            state.filter.clear();
                        }
                    }
                });
            });
    };
    let mut render_group_by = |ui: &mut Ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(RichText::new("Group by:").size(12.5).color(p.muted));
            Frame::default()
                .fill(p.surface2)
                .stroke(Stroke::new(1.0_f32, p.line_soft()))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(2))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if segment_btn(ui, p, "Day", state.grouping == HistoryGrouping::Day).clicked() {
                            state.grouping = HistoryGrouping::Day;
                        }
                        if segment_btn(ui, p, "App", state.grouping == HistoryGrouping::App).clicked() {
                            state.grouping = HistoryGrouping::App;
                        }
                    });
                });
        });
    };

    if avail_w < 520.0 {
        render_search(ui, avail_w, "Search history… (Ctrl+F)");
        ui.add_space(6.0);
        render_group_by(ui);
    } else {
        let group_controls_w = 186.0_f32;
        let gap = 12.0_f32;
        let search_w = (avail_w - group_controls_w - gap).max(160.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            render_search(ui, search_w, "Find words or an app… (Ctrl+F)");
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
    id_key: (usize, usize),
    icon_map: &std::collections::HashMap<String, &str>,
    show_app: bool,
    show_short_date: bool,
    open_ids: &mut std::collections::HashSet<u64>,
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
                let app_icon = entry.app_icon.as_deref().or_else(|| {
                    let k = app.to_ascii_lowercase();
                    icon_map.get(&k).copied()
                });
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
                widgets::badge(ui, p, outcome, outcome_tint(p, outcome));
            }
        });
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
                let is_open = open_ids.contains(&entry.unix);
                if widgets::disclosure_btn(ui, p, "Original transcript", is_open, 12.0, false, p.muted).clicked() {
                    if is_open {
                        open_ids.remove(&entry.unix);
                    } else {
                        open_ids.insert(entry.unix);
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
            ui.horizontal(|ui| {
                if widgets::secondary_btn(ui, p, "Copy", !main_text.is_empty()).clicked() {
                    actions.push(UiAction::CopyText(main_text.to_owned(), "Copied"));
                }
                if has_distinct_raw
                    && widgets::ghost_btn(ui, p, "Copy original", true).clicked()
                {
                    actions.push(UiAction::CopyText(entry.raw.clone(), "Copied original"));
                }
                if !app.is_empty() {
                    let rule_idx = view
                        .settings
                        .app_tone_rules
                        .iter()
                        .position(|r| crate::app_tone::same_app_rule(&r.app, app));
                    let explicit_tone = rule_idx.map(|i| view.settings.app_tone_rules[i].tone);
                    let current_label = match explicit_tone {
                        Some(crate::app_tone::TonePreset::Default) => "Neutral",
                        Some(t) => t.label(),
                        None => "Auto",
                    };
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.scope(|ui| {
                            ui.spacing_mut().interact_size.y = 18.0;
                            ui.spacing_mut().button_padding = vec2(5.0, 1.5);
                            ui.spacing_mut().icon_width = 10.0;
                            ui.spacing_mut().icon_spacing = 3.0;
                            ComboBox::from_id_salt(("hist_tone", entry.unix, id_key))
                                .width(72.0)
                                .selected_text(
                                    RichText::new(current_label).size(10.5).color(p.muted),
                                )
                                .show_ui(ui, |ui| {
                                    ui.label(
                                        RichText::new(format!("Future AI tone · {app}"))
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
                                        let lbl = match preset {
                                            crate::app_tone::TonePreset::Default => "Neutral",
                                            other => other.label(),
                                        };
                                        let active = explicit_tone == Some(preset);
                                        if ui.selectable_label(active, lbl).clicked() && !active {
                                            actions.push(UiAction::AddAppToneRule {
                                                app: app.to_owned(),
                                                tone: preset,
                                            });
                                        }
                                    }
                                })
                                .response
                                .on_hover_text(format!(
                                    "Future AI tone for {app} (applies when AI Cleanup is on)"
                                ));
                        });
                    });
                }
            });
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
        .min_size(vec2(0.0, 26.0));
    let resp = ui.add_enabled(enabled, btn);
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
    let id = ui.make_persistent_id(Id::new(("danger_ghost", text)));
    let was_hovered = ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let fg = if !enabled {
        p.faint.gamma_multiply(0.6)
    } else if was_hovered {
        p.rec
    } else {
        p.muted
    };
    let fill = if enabled && was_hovered {
        blend(p.surface, p.rec, 0.14)
    } else {
        Color32::TRANSPARENT
    };
    let b = egui::Button::new(RichText::new(text).size(13.0).color(fg))
        .fill(fill)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(8))
        .min_size(vec2(0.0, 32.0));
    let resp = ui.add_enabled(enabled, b);
    ui.ctx().data_mut(|d| d.insert_temp(id, resp.hovered()));
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    }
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
    let items_txt = format_meeting_action_items_copy(note);
    if !items_txt.is_empty() {
        out.push_str("\n\nAction items:\n");
        out.push_str(&items_txt);
    }
    out
}

pub(crate) fn format_meeting_action_items_copy(note: &MeetingNote) -> String {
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
        "{}\n{}\n{}\n{}\n{}",
        note.title,
        note.ts,
        note.summary,
        note.action_items.join(" "),
        note.transcript
    );
    matches_all_tokens(&hay, query)
}

fn entry_matches_query(entry: &HistoryEntry, query: &str) -> bool {
    if query.trim().is_empty() {
        return true;
    }
    let hay = format!(
        "{}\n{}\n{}\n{}",
        entry.text(),
        entry.raw,
        entry.app_name,
        entry.when
    );
    matches_all_tokens(&hay, query)
}

fn group_entries<'a>(
    entries: &[&'a HistoryEntry],
    grouping: HistoryGrouping,
) -> Vec<(&'a str, Vec<&'a HistoryEntry>)> {
    let mut groups: Vec<(&'a str, Vec<&'a HistoryEntry>)> = Vec::new();
    for &entry in entries {
        let key = match grouping {
            HistoryGrouping::Day => entry.when.get(..10).unwrap_or("Unknown"),
            HistoryGrouping::App => {
                let app = entry.app_name.trim();
                if app.is_empty() {
                    "Unknown app"
                } else {
                    app
                }
            }
        };
        if let Some((_, list)) = groups.iter_mut().find(|(k, _)| *k == key) {
            list.push(entry);
        } else {
            groups.push((key, vec![entry]));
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
    let lower = outcome.to_ascii_lowercase();
    if lower.contains("fail") || lower.contains("error") || lower.contains("cancel") {
        Some(p.rec)
    } else if lower.contains("copy")
        || lower.contains("retain")
        || lower.contains("fallback")
        || lower.contains("clip")
    {
        Some(p.amber)
    } else if lower.contains("paste")
        || lower.contains("typed")
        || lower.contains("insert")
        || lower.contains("ok")
        || lower.contains("sent")
    {
        Some(p.green)
    } else {
        None
    }
}

fn month_short(m: u32) -> Option<&'static str> {
    match m {
        1 => Some("Jan"),
        2 => Some("Feb"),
        3 => Some("Mar"),
        4 => Some("Apr"),
        5 => Some("May"),
        6 => Some("Jun"),
        7 => Some("Jul"),
        8 => Some("Aug"),
        9 => Some("Sep"),
        10 => Some("Oct"),
        11 => Some("Nov"),
        12 => Some("Dec"),
        _ => None,
    }
}

fn parse_ymd(key: &str) -> Option<(u32, u32, u32)> {
    let mut parts = key.split('-');
    let y = parts.next()?.parse::<u32>().ok()?;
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

#[cfg(test)]
mod tests {
    use super::*;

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
        let slice = [&e1, &e2, &e3];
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
        assert!(rendered_texts.iter().any(|(t, _)| t == "Copy action items"));
        for (txt, _) in &rendered_texts {
            assert!(!txt.contains('✓') && !txt.contains('▾'), "missing-glyph char in UI: {txt:?}");
        }
        assert_eq!(
            format_meeting_action_items_copy(&state.notes[0]),
            "- Run final tests"
        );
        assert_eq!(
            format_meeting_action_items_copy(&MeetingNote::default()),
            ""
        );

        // Clicking remote speaker label ("System") emits MeetingCycleTurnSpeaker for note 101.
        let click_pos = pos2(sys_pos.x + 12.0, sys_pos.y + 6.0);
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
                        render_meetings(ui, &p, &view, &mut state, &mut actions);
                    });
                });
            });
        }
        assert!(
            actions.iter().any(|a| matches!(
                a,
                UiAction::MeetingCycleTurnSpeaker { note_id: 101, seg_indices } if seg_indices == &[1]
            )),
            "Clicking remote speaker tag must emit MeetingCycleTurnSpeaker, got {actions:?}"
        );

        // Second pass at 480x760 Compact with only the legacy note so it is inside the viewport.
        let mut legacy_state = MeetingUiState {
            include_system_audio: true,
            notes: vec![legacy_note],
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
        fn find_auto(shape: &egui::epaint::Shape) -> Option<Rect> {
            match shape {
                egui::epaint::Shape::Text(t) if t.galley.text() == "Auto" => {
                    Some(Rect::from_min_size(t.pos, t.galley.size()))
                }
                egui::epaint::Shape::Vec(v) => v.iter().find_map(find_auto),
                _ => None,
            }
        }
        if let Some(r) = out.shapes.iter().find_map(|c| find_auto(&c.shape)) {
            text_rect = r;
        }
        assert_ne!(text_rect, Rect::NOTHING, "Compact Tone label 'Auto' must render");
        if combo_rect != Rect::NOTHING {
            assert!(
                combo_rect.width() <= 84.0 && combo_rect.height() <= 24.0,
                "Expected compact Tone ComboBox <= 84x24, got {:?}",
                combo_rect
            );
        }
        assert!(text_rect.height() <= 16.0);
    }
}
