//! Pure-Rust egui screens for Draftr's Dictate and Prompt Lab views.

#[allow(unused_imports)]
use crate::app::Page;
use crate::engine::{EngineState, Phase};
use crate::storage::{PromptProvider, PromptTarget};
use crate::theme::{blend, Palette};
use crate::ui::{
    widgets, DictateUiState, FloatingAnnotationState, LabAssessmentView, LabUiState, SettingsSection,
    UiAction, UiView,
};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, ComboBox, CornerRadius, FontFamily, FontId, Frame,
    Key, Layout, Margin, Modifiers, Pos2, Rect, Response, RichText, ScrollArea, Sense, Shape,
    Stroke, StrokeKind, TextEdit, Ui, Vec2,
};

const DEMO_LIVE_TEXT: &str = "Okay so for the release notes I want three short sections, what changed, what got faster, and what people should try first. Keep it friendly and";
pub const LAB_DRAFT_ID: &str = "lab_draft_editor";
pub const LAB_ANNOTATION_DRAFT_ID: &str = "lab_annotation_draft";
pub const LAB_FLOATING_ANNOTATION_ID: &str = "lab_floating_annotation_note";
pub const DICTATE_SANDBOX_ID: &str = "dictate_sandbox_editor";
pub const DICTATE_VOCAB_ID: &str = "dictate_vocab_editor";

fn render_ask_screen_btn(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    can_start: bool,
    recording: bool,
    actions: &mut Vec<UiAction>,
) {
    if can_start && !recording && !view.demo_recording && !view.meeting_active && !view.file_import.active {
        if widgets::secondary_btn(ui, p, "Ask screen", true)
            .on_hover_text("Capture the screen once, ask a question out loud, and hear the reply")
            .clicked()
        {
            actions.push(UiAction::StartScreenAssistant);
        }
    }
}

fn render_assistant_reply_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    reply: &crate::engine::AssistantReply,
    actions: &mut Vec<UiAction>,
) {
    let has_err = reply.error.as_deref().is_some_and(|s| !s.trim().is_empty());
    let border_accent = if has_err { p.rec } else { p.accent };
    Frame::default()
        .fill(p.card_fill())
        .stroke(Stroke::new(1.0_f32, blend(p.surface, border_accent, 0.48)))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut meta_parts: Vec<String> = Vec::new();
            if !reply.scope_label.trim().is_empty() {
                meta_parts.push(reply.scope_label.trim().to_owned());
            }
            if let Some(app) = reply.app_name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                let short_app: String = app.chars().take(32).collect();
                meta_parts.push(short_app);
            }
            if !reply.provider_label.trim().is_empty() {
                meta_parts.push(reply.provider_label.trim().to_owned());
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                ui.label(RichText::new("Screen Assistant").size(14.0).strong().color(p.fg));
                for part in &meta_parts {
                    widgets::badge(ui, p, part, Some(border_accent));
                }
            });

            if !reply.question.trim().is_empty() {
                ui.add_space(4.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("You asked: {}", reply.question.trim()))
                            .size(12.5)
                            .color(p.muted),
                    )
                    .wrap(),
                );
            }

            ui.add_space(6.0);
            if let Some(err) = reply.error.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                ui.add(egui::Label::new(RichText::new(err).size(13.0).color(p.rec)).wrap());
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                    if widgets::secondary_btn(ui, p, "Open Screen Assistant settings", true).clicked() {
                        actions.push(UiAction::OpenSettingsSection(SettingsSection::General));
                    }
                    if widgets::ghost_btn(ui, p, "Dismiss", true).clicked() {
                        actions.push(UiAction::DismissAssistantReply);
                    }
                });
            } else {
                ui.add(
                    egui::Label::new(RichText::new(&reply.answer).size(14.0).color(p.fg))
                        .wrap()
                        .selectable(true),
                );
                if let Some(note) = reply.tts_note.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    ui.add_space(4.0);
                    ui.add(egui::Label::new(RichText::new(note).size(12.0).color(p.amber)).wrap());
                }
                ui.add_space(8.0);
                let has_answer = !reply.answer.trim().is_empty();
                let ready = has_answer && !reply.streaming;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                    if view.assistant_speaking {
                        if widgets::secondary_btn(ui, p, "Stop speaking", true).clicked() {
                            actions.push(UiAction::StopAssistantSpeech);
                        }
                    } else if widgets::secondary_btn(ui, p, "Speak", ready).clicked() {
                        actions.push(UiAction::ReplayAssistantSpeech);
                    }
                    if widgets::secondary_btn(ui, p, "Copy", ready).clicked() {
                        actions.push(UiAction::CopyText(reply.answer.clone(), "Copied answer"));
                    }
                    if widgets::secondary_btn(ui, p, "To Prompt Lab", ready).clicked() {
                        actions.push(UiAction::SendAssistantToLab);
                    }
                    if widgets::ghost_btn(ui, p, "Dismiss", true).clicked() {
                        actions.push(UiAction::DismissAssistantReply);
                    }
                });
            }
        });
}

/// Render the Dictate landing page.
#[allow(clippy::too_many_arguments)]
pub fn render_dictate(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    dictate_ui: &mut DictateUiState,
    vocab_buf: &mut String,
    show_how: &mut bool,
    recent_open: &mut bool,
    actions: &mut Vec<UiAction>,
) {
    render_recovery_banners(ui, p, view, actions);

    let rec_err = view.snap.recording_error.trim();
    if !rec_err.is_empty() {
        Frame::default()
            .fill(blend(p.surface, p.rec, if p.dark { 0.14 } else { 0.09 }))
            .stroke(Stroke::new(1.0_f32, blend(p.surface, p.rec, 0.55)))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(
                    egui::Label::new(
                        RichText::new(rec_err).size(13.0).strong().color(p.rec),
                    )
                    .wrap(),
                );
            });
        ui.add_space(10.0);
    }

    let recording = view.snap.phase == Phase::Recording || view.demo_recording;
    let working = !recording && view.snap.phase == Phase::Working;
    let loading = !recording && !working && matches!(view.snap.engine, EngineState::Loading);
    let unavailable = !recording && !working && matches!(view.snap.engine, EngineState::Unavailable(_));

    // Top tactile voice instrument deck (double-bezel housing + drafting grid, no border-inline legend)
    widgets::machined_bezel_frame_motif(
        ui,
        p,
        recording,
        true,
        widgets::BlueprintMotif::Dictate,
        Margin::symmetric(16, 14),
        |ui| {
        let can_start = !working && !loading && !unavailable;
        render_hero_details(
            ui, p, view, recording, working, loading, unavailable, can_start, show_how, actions,
        );
    });

    // Live provisional transcript box (shown while recording or in demo mode).
    if recording {
        ui.add_space(14.0);
        render_live_transcript(ui, p, view);
    }

    if let Some(reply) = view.assistant_reply {
        ui.add_space(14.0);
        render_assistant_reply_card(ui, p, view, reply, actions);
    }

    // Below the top portion: keep border-inline titles starting with Voice test monitor.
    ui.add_space(14.0);
    render_dictate_sandbox_card(ui, p, dictate_ui, actions);

    ui.add_space(14.0);
    render_file_import_card(ui, p, view, actions);

    ui.add_space(14.0);
    let avail_w = ui.available_width();
    if avail_w >= 620.0 {
        let gap = 12.0_f32;
        let col_w = ((avail_w - gap) * 0.5).max(240.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.allocate_ui_with_layout(vec2(col_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(col_w);
                render_vocabulary_card(ui, p, view, dictate_ui, vocab_buf, actions);
            });
            ui.allocate_ui_with_layout(vec2(col_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(col_w);
                render_recent_card(ui, p, view, recent_open, actions);
            });
        });
    } else {
        render_vocabulary_card(ui, p, view, dictate_ui, vocab_buf, actions);
        ui.add_space(14.0);
        render_recent_card(ui, p, view, recent_open, actions);
    }
}

fn render_clipboard_recovery_banner(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    actions: &mut Vec<UiAction>,
) {
    if view.clipboard_recovery {
        Frame::default()
            .fill(blend(p.surface, p.amber, 0.12))
            .stroke(Stroke::new(1.0_f32, blend(p.surface, p.amber, 0.55)))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::symmetric(14, 12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("Previous clipboard available")
                        .size(13.5)
                        .strong()
                        .color(p.amber),
                );
                ui.add_space(2.0);
                ui.label(
                    RichText::new("Draftr saved your earlier clipboard before pasting a dictation.")
                        .size(12.5)
                        .color(p.muted),
                );
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if widgets::secondary_btn(ui, p, "Restore previous clipboard", true).clicked() {
                        actions.push(UiAction::RestoreClipboard);
                    }
                    if widgets::ghost_btn(ui, p, "Keep current clipboard", true).clicked() {
                        actions.push(UiAction::DiscardClipboard);
                    }
                });
            });
        ui.add_space(12.0);
    }
}

fn render_recovery_banners(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    actions: &mut Vec<UiAction>,
) {
    render_clipboard_recovery_banner(ui, p, view, actions);

    for (idx, (text, reason)) in view.retained.iter().enumerate() {
        Frame::default()
            .fill(blend(p.surface, p.amber, 0.10))
            .stroke(Stroke::new(1.0_f32, blend(p.surface, p.amber, 0.55)))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::symmetric(14, 12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let heading = if reason.trim().is_empty() {
                    "Kept here — could not paste".to_owned()
                } else {
                    format!("Kept here — {reason}")
                };
                ui.label(RichText::new(heading).size(13.5).strong().color(p.amber));
                ui.add_space(4.0);
                ui.label(RichText::new(text).size(14.0).color(p.fg));
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if widgets::secondary_btn(ui, p, "Copy", true).clicked() {
                        actions.push(UiAction::CopyText(text.clone(), "Copied"));
                    }
                    if widgets::ghost_btn(ui, p, "Dismiss", true).clicked() {
                        actions.push(UiAction::DismissRetained(idx));
                    }
                });
            });
        ui.add_space(10.0);
    }
}

#[allow(clippy::too_many_arguments)]
fn render_hero_details(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    recording: bool,
    working: bool,
    loading: bool,
    unavailable: bool,
    can_start: bool,
    show_how: &mut bool,
    actions: &mut Vec<UiAction>,
) {
    let humanist = FontFamily::Name("humanist".into());
    let headline = if recording {
        "Listening"
    } else if working {
        "Working…"
    } else if loading {
        "Getting ready…"
    } else {
        "Ready when you are"
    };

    let (status_text, status_color, pulse, status_hint) = if recording {
        ("listening", p.rec, true, None)
    } else if working {
        ("working", p.amber, false, None)
    } else if loading {
        ("loading", p.amber, false, None)
    } else if unavailable {
        ("speech offline", p.rec, false, None)
    } else if view.settings.cleanup && !view.ollama_available {
        (
            "ready, AI off",
            p.muted,
            false,
            Some("Ollama is not running. Local speech and basic formatting still work; start Ollama or adjust Settings → Voice & AI for AI cleanup."),
        )
    } else {
        ("ready, local speech", p.green, false, None)
    };

    let subtitle = if recording {
        "Release the hotkey to finish. Esc cancels.".to_owned()
    } else if working {
        if view.snap.status.trim().is_empty() {
            "Turning your speech into tidy text.".to_owned()
        } else {
            view.snap.status.clone()
        }
    } else if loading {
        "Loading local speech engine…".to_owned()
    } else if let EngineState::Unavailable(reason) = &view.snap.engine {
        if reason.trim().is_empty() {
            "Speech engine unavailable. Check Settings → Voice & AI.".to_owned()
        } else {
            format!("Speech engine unavailable ({reason}). Check Settings → Voice & AI.")
        }
    } else {
        "Hold or tap your hotkey anywhere, or press the mic puck to test here.".to_owned()
    };

    let hotkey_text = if view.hotkey_display.is_empty() {
        "Right Ctrl"
    } else {
        view.hotkey_display
    };

    let wide_stage = ui.available_width() >= 560.0;
    if wide_stage {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            let puck_tip = if recording {
                "Finish recording test"
            } else {
                "Start a quick mic test in Voice test monitor below"
            };
            let puck = widgets::puck_record_btn(ui, p, recording, recording || can_start)
                .on_hover_text(puck_tip);
            if puck.clicked() {
                if recording {
                    actions.push(UiAction::FinishDictation);
                } else if can_start {
                    actions.push(UiAction::StartDictation);
                }
            }

            let right_reserve = if recording { 222.0 } else { 172.0 };
            let center_w = (ui.available_width() - right_reserve).max(180.0);
            ui.allocate_ui_with_layout(vec2(center_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(center_w);
                ui.label(
                    RichText::new(headline)
                        .font(FontId::new(22.0, humanist.clone()))
                        .color(p.fg),
                );
                ui.add_space(3.0);
                ui.add(
                    egui::Label::new(RichText::new(&subtitle).size(13.0).color(p.muted)).wrap(),
                );
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                    let hk_btn = egui::Button::new(
                        RichText::new(hotkey_text)
                            .font(FontId::monospace(12.0))
                            .strong()
                            .color(p.fg),
                    )
                    .fill(p.bg)
                    .stroke(Stroke::new(1.0_f32, p.line_soft()))
                    .corner_radius(CornerRadius::same(6))
                    .min_size(vec2(0.0, 28.0));
                    if ui
                        .add(hk_btn)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Click to change dictation hotkey")
                        .clicked()
                    {
                        actions.push(UiAction::OpenHotkeyPicker);
                    }
                    if recording && widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                        actions.push(UiAction::CancelDictation);
                    }
                    render_ask_screen_btn(ui, p, view, can_start, recording, actions);
                    if widgets::disclosure_btn(ui, p, "How it works", *show_how, 12.5, false, p.accent).clicked() {
                        *show_how = !*show_how;
                    }
                });
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let status_lbl = ui.label(RichText::new(status_text).size(12.0).color(p.muted));
                if let Some(tip) = status_hint {
                    status_lbl.on_hover_text(tip);
                }
                draw_status_dot(ui, status_color, pulse, view.time_secs);
                if recording {
                    if let Some(started) = view.snap.started {
                        let secs = started.elapsed().as_secs();
                        ui.label(
                            RichText::new(format!("{}:{:02}", secs / 60, secs % 60))
                                .font(FontId::monospace(12.5))
                                .color(p.rec),
                        );
                    }
                    widgets::hero_bars(ui, p, view.levels, true, view.time_secs);
                } else {
                    widgets::quiet_instrument(ui, p, false, view.time_secs);
                }
            });
        });
    } else {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let puck = widgets::puck_record_btn(ui, p, recording, recording || can_start);
            if puck.clicked() {
                if recording {
                    actions.push(UiAction::FinishDictation);
                } else if can_start {
                    actions.push(UiAction::StartDictation);
                }
            }
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(headline)
                        .font(FontId::new(20.0, humanist))
                        .color(p.fg),
                );
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    draw_status_dot(ui, status_color, pulse, view.time_secs);
                    let status_lbl = ui.label(RichText::new(status_text).size(12.0).color(p.muted));
                    if let Some(tip) = status_hint {
                        status_lbl.on_hover_text(tip);
                    }
                    if recording {
                        if let Some(started) = view.snap.started {
                            let secs = started.elapsed().as_secs();
                            ui.label(
                                RichText::new(format!("{}:{:02}", secs / 60, secs % 60))
                                    .font(FontId::monospace(12.0))
                                    .color(p.rec),
                            );
                        }
                    }
                });
            });
        });
        ui.add_space(6.0);
        ui.add(egui::Label::new(RichText::new(&subtitle).size(12.5).color(p.muted)).wrap());
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            let hk_btn = egui::Button::new(
                RichText::new(hotkey_text)
                    .font(FontId::monospace(12.0))
                    .strong()
                    .color(p.fg),
            )
            .fill(p.bg)
            .stroke(Stroke::new(1.0_f32, p.line_soft()))
            .corner_radius(CornerRadius::same(6))
            .min_size(vec2(0.0, 28.0));
            if ui
                .add(hk_btn)
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                actions.push(UiAction::OpenHotkeyPicker);
            }
            if recording && widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                actions.push(UiAction::CancelDictation);
            }
            render_ask_screen_btn(ui, p, view, can_start, recording, actions);
            if widgets::disclosure_btn(ui, p, "How it works", *show_how, 12.5, false, p.accent).clicked() {
                *show_how = !*show_how;
            }
            if recording {
                widgets::hero_bars(ui, p, view.levels, true, view.time_secs);
            }
        });
    }

    if *show_how {
        ui.add_space(10.0);
        Frame::default()
            .fill(p.bg)
            .stroke(Stroke::new(1.0_f32, p.line_faint()))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(12, 9))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let hk = view.hotkey_display;
                ui.label(
                    RichText::new(format!(
                        "Hold {hk} to dictate and release to finish, or tap {hk} once for hands-free recording and tap again when done. Press Esc at any time to cancel and discard. Say \"scratch that\" to undo the last phrase, \"new paragraph\" for a paragraph break, or set up Voice Snippets in Settings to expand spoken shortcuts."
                    ))
                    .size(12.5)
                    .line_height(Some(19.0))
                    .color(p.muted),
                );
            });
    }
}

fn render_live_transcript(ui: &mut Ui, p: &Palette, view: &UiView<'_>) {
    widgets::frame_titled(
        ui,
        p,
        "Recording transcript · provisional",
        None,
        true,
        |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Provisional. Final text is generated when you finish.")
                        .size(12.0)
                        .color(p.faint),
                );
                if !view.snap.live_note.trim().is_empty() {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(&view.snap.live_note).size(12.0).color(p.muted));
                    });
                }
            });
            ui.add_space(8.0);
            Frame::default()
                .fill(p.surface2)
                .stroke(Stroke::new(1.0_f32, p.line_faint()))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ScrollArea::vertical()
                        .id_salt("dictate_live_transcript")
                        .min_scrolled_height(76.0)
                        .max_height(180.0)
                        .stick_to_bottom(true)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let live_text = if !view.snap.live_text.is_empty() {
                                Some(view.snap.live_text.as_str())
                            } else if view.demo_recording {
                                Some(DEMO_LIVE_TEXT)
                            } else {
                                None
                            };

                            if let Some(text) = live_text {
                                ui.label(
                                    RichText::new(text)
                                        .size(16.0)
                                        .line_height(Some(23.0))
                                        .color(p.fg),
                                );
                            } else {
                                let placeholder = if !view.settings.live_preview {
                                    "Live preview is off. Turn it on in Settings → General."
                                } else {
                                    "Words appear here a couple of seconds after you start speaking…"
                                };
                                ui.label(
                                    RichText::new(placeholder)
                                        .italics()
                                        .size(15.0)
                                        .color(p.faint),
                                );
                            }
                        });
                });
        },
    );
}

fn render_dictate_sandbox_card(
    ui: &mut Ui,
    p: &Palette,
    dictate_ui: &mut DictateUiState,
    actions: &mut Vec<UiAction>,
) {
    let sandbox_id = egui::Id::new(DICTATE_SANDBOX_ID);
    let focused = ui.ctx().memory(|m| m.has_focus(sandbox_id));
    widgets::frame_titled(ui, p, "Voice test monitor", None, focused, |ui| {
        let resp = ui.add(
            TextEdit::multiline(&mut dictate_ui.sandbox_text)
                .id(sandbox_id)
                .desired_rows(2)
                .desired_width(f32::INFINITY)
                .margin(Margin::symmetric(10, 8))
                .hint_text("Speak here to test your mic. Your words stay right here."),
        );
        let has_text = !dictate_ui.sandbox_text.trim().is_empty();
        if has_text || resp.has_focus() {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Dictating on Dictate lands here cleanly without altering Prompt Lab.")
                        .size(11.5)
                        .color(p.faint),
                );
                if has_text {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if widgets::ghost_btn(ui, p, "Clear", true).clicked() {
                            actions.push(UiAction::ClearDictateSandbox);
                        }
                        if widgets::secondary_btn(ui, p, "Copy", true).clicked() {
                            actions.push(UiAction::CopyText(
                                dictate_ui.sandbox_text.clone(),
                                "Copied test text",
                            ));
                        }
                    });
                }
            });
        }
    });
}

fn render_file_import_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    actions: &mut Vec<UiAction>,
) {
    let fi = view.file_import;
    widgets::frame_titled(ui, p, "Transcribe audio file", None, fi.active, |ui| {
        if fi.active {
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::Spinner::new().size(14.0).color(p.accent));
                let status = if fi.status.trim().is_empty() {
                    format!("Transcribing {}…", fi.file_name)
                } else {
                    fi.status.clone()
                };
                ui.add(egui::Label::new(RichText::new(status).size(13.0).color(p.fg)).wrap());
            });
            ui.add_space(6.0);
            let frac = fi.progress.clamp(0.0, 1.0);
            let (bar_rect, _) =
                ui.allocate_exact_size(vec2(ui.available_width().max(60.0), 6.0), Sense::hover());
            let painter = ui.painter();
            painter.rect_filled(bar_rect, CornerRadius::same(3), p.surface2);
            if frac > 0.0 {
                let fill = Rect::from_min_size(
                    bar_rect.min,
                    vec2((bar_rect.width() * frac).max(6.0), bar_rect.height()),
                );
                painter.rect_filled(fill, CornerRadius::same(3), p.accent);
            }
            ui.add_space(8.0);
            if widgets::danger_btn(ui, p, "Cancel", true).clicked() {
                actions.push(UiAction::CancelAudioFileImport);
            }
            if !fi.transcript.trim().is_empty() {
                ui.add_space(8.0);
                Frame::default()
                    .fill(p.surface2)
                    .stroke(Stroke::new(1.0_f32, p.line_faint()))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ScrollArea::vertical()
                            .id_salt("dictate_file_import_live")
                            .max_height(110.0)
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&fi.transcript).size(13.0).color(p.fg),
                                    )
                                    .wrap(),
                                );
                            });
                    });
            }
            return;
        }

        let busy = view.snap.phase != Phase::Idle
            || view.meeting_active
            || matches!(
                view.snap.engine,
                EngineState::Loading | EngineState::Unavailable(_)
            )
            || view.model_status.benchmark_active;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            if widgets::secondary_btn(ui, p, "Open audio file…", !busy).clicked() {
                actions.push(UiAction::OpenAudioFilePicker);
            }
            ui.add(
                egui::Label::new(
                    RichText::new("or drop .wav, .mp3, .m4a, .mp4, .flac, .wma, .aac here")
                        .size(12.0)
                        .color(p.faint),
                )
                .wrap(),
            );
        });

        if let Some(err) = &fi.error {
            ui.add_space(6.0);
            ui.add(egui::Label::new(RichText::new(err).size(12.5).color(p.rec)).wrap());
        } else if !fi.status.trim().is_empty() {
            ui.add_space(6.0);
            let meta = if fi.file_name.trim().is_empty() {
                fi.status.clone()
            } else {
                format!("{} — {}", fi.file_name, fi.status)
            };
            ui.add(egui::Label::new(RichText::new(meta).size(12.5).color(p.muted)).wrap());
        }

        if !fi.transcript.trim().is_empty() {
            ui.add_space(8.0);
            Frame::default()
                .fill(p.surface2)
                .stroke(Stroke::new(1.0_f32, p.line_faint()))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ScrollArea::vertical()
                        .id_salt("dictate_file_import_result")
                        .max_height(150.0)
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&fi.transcript).size(13.5).color(p.fg),
                                )
                                .wrap(),
                            );
                        });
                });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                if widgets::primary_btn(ui, p, "Copy", true).clicked() {
                    actions.push(UiAction::CopyAudioImport);
                }
                if widgets::secondary_btn(ui, p, "Send to Lab", true).clicked() {
                    actions.push(UiAction::SendAudioImportToLab);
                }
                if widgets::secondary_btn(ui, p, "Save to Meetings", true).clicked() {
                    actions.push(UiAction::SaveAudioImportToMeetings);
                }
                if widgets::ghost_btn(ui, p, "Clear", true).clicked() {
                    actions.push(UiAction::ClearAudioFileImport);
                }
            });
        } else if fi.error.is_some() || !fi.status.trim().is_empty() {
            ui.add_space(6.0);
            if widgets::ghost_btn(ui, p, "Clear", true).clicked() {
                actions.push(UiAction::ClearAudioFileImport);
            }
        }
    });
}

fn render_vocabulary_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    dictate_ui: &mut DictateUiState,
    vocab_buf: &mut String,
    actions: &mut Vec<UiAction>,
) {
    let vocab_id = egui::Id::new(DICTATE_VOCAB_ID);
    if dictate_ui.focus_vocab_pending {
        ui.ctx().memory_mut(|m| m.request_focus(vocab_id));
        dictate_ui.focus_vocab_pending = false;
    }
    let focused = ui.ctx().memory(|m| m.has_focus(vocab_id));

    widgets::frame_titled(ui, p, "Vocabulary", None, focused, |ui| {
        ui.label(
            RichText::new("Names and terms to spell accurately, comma or line separated.")
                .size(12.5)
                .color(p.muted),
        );
        ui.add_space(6.0);
        let resp = ui.add(
            TextEdit::multiline(vocab_buf)
                .id(vocab_id)
                .desired_rows(2)
                .desired_width(f32::INFINITY)
                .margin(Margin::symmetric(10, 8))
                .hint_text("e.g. Parakeet, Ollama, Kubernetes"),
        );
        if resp.changed() {
            actions.push(UiAction::UpdateVocab(vocab_buf.clone()));
        }

        let term_count = crate::storage::vocab_words(vocab_buf).len();
        if term_count > 0 {
            ui.add_space(4.0);
            let count_note = match term_count {
                1 => "1 term · saved automatically".to_owned(),
                n => format!("{n} terms · saved automatically"),
            };
            ui.label(RichText::new(count_note).size(12.0).color(p.faint));
        }

        if !view.vocab_suggestions.is_empty() {
            ui.add_space(10.0);
            ui.label(
                RichText::new("Seen often, not in your vocabulary:")
                    .size(12.0)
                    .color(p.muted),
            );
            ui.add_space(6.0);
            render_vocab_chips(ui, p, view.vocab_suggestions, actions);
        }

        if !view.settings.vocab_dismissed.is_empty() {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if widgets::ghost_btn(ui, p, "Reset dismissed", true)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Restore previously dismissed vocabulary suggestions")
                    .clicked()
                {
                    actions.push(UiAction::ClearDismissedVocab);
                }
            });
        }
    });
}

/// Renders atomic, non-breaking suggestion pills wrapped cleanly into explicit horizontal rows.
fn render_vocab_chips(
    ui: &mut Ui,
    p: &Palette,
    words: &[String],
    actions: &mut Vec<UiAction>,
) {
    let avail_w = ui.available_width().max(120.0);
    let gap_x = 6.0_f32;
    let gap_y = 6.0_f32;
    let chip_h = 26.0_f32;
    let font = FontId::proportional(12.5);
    let btn_font = FontId::proportional(13.0);

    // Measure every pill atomically first so no chip ever breaks mid-word or overflows the card
    let measured: Vec<(&String, f32, f32)> = words
        .iter()
        .map(|w| {
            let tw = ui.fonts(|f| f.layout_no_wrap(w.clone(), font.clone(), p.fg).size().x);
            let chip_w = (tw + 52.0).min(avail_w);
            (w, tw, chip_w)
        })
        .collect();

    let mut rows: Vec<Vec<(&String, f32, f32)>> = Vec::new();
    let mut cur_row: Vec<(&String, f32, f32)> = Vec::new();
    let mut cur_w = 0.0_f32;
    for item in measured {
        let needed = if cur_row.is_empty() { item.2 } else { gap_x + item.2 };
        if !cur_row.is_empty() && cur_w + needed > avail_w {
            rows.push(std::mem::take(&mut cur_row));
            cur_w = 0.0;
        }
        cur_w += if cur_row.is_empty() { item.2 } else { gap_x + item.2 };
        cur_row.push(item);
    }
    if !cur_row.is_empty() {
        rows.push(cur_row);
    }

    for (r_idx, row) in rows.into_iter().enumerate() {
        if r_idx > 0 {
            ui.add_space(gap_y);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap_x;
            for (word, tw, chip_w) in row {
                let (rect, _) = ui.allocate_exact_size(vec2(chip_w, chip_h), Sense::hover());
                let add_rect = Rect::from_min_size(
                    egui::pos2(rect.right() - 40.0, rect.top()),
                    vec2(19.0, chip_h),
                );
                let dismiss_rect = Rect::from_min_size(
                    egui::pos2(rect.right() - 21.0, rect.top()),
                    vec2(19.0, chip_h),
                );
                let add_resp = ui
                    .interact(add_rect, ui.make_persistent_id(("vocab_add", word)), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Add to vocabulary");
                let dismiss_resp = ui
                    .interact(dismiss_rect, ui.make_persistent_id(("vocab_no", word)), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Dismiss suggestion");

                let hovered = add_resp.hovered() || dismiss_resp.hovered();
                let painter = ui.painter();
                painter.rect_filled(
                    rect,
                    CornerRadius::same(99),
                    if hovered { blend(p.surface2, p.accent, 0.10) } else { p.surface2 },
                );
                painter.rect_stroke(
                    rect,
                    CornerRadius::same(99),
                    Stroke::new(1.0_f32, if hovered { p.accent.gamma_multiply(0.75) } else { p.line }),
                    StrokeKind::Inside,
                );
                // Word text
                let text_x = rect.left() + 10.0;
                let max_text_w = (chip_w - 50.0).max(20.0);
                let galley = painter.layout_no_wrap(word.clone(), font.clone(), p.fg);
                let _ = (tw, max_text_w);
                painter.galley(
                    egui::pos2(text_x, rect.center().y - galley.size().y * 0.5),
                    galley,
                    p.fg,
                );
                // '+' action
                let plus_col = if add_resp.hovered() { p.fg } else { p.accent };
                painter.text(add_rect.center(), Align2::CENTER_CENTER, "+", btn_font.clone(), plus_col);
                // '×' action
                let x_col = if dismiss_resp.hovered() { p.rec } else { p.muted };
                painter.text(dismiss_rect.center(), Align2::CENTER_CENTER, "×", btn_font.clone(), x_col);

                if add_resp.clicked() {
                    actions.push(UiAction::AcceptVocabSuggestion(word.clone()));
                }
                if dismiss_resp.clicked() {
                    actions.push(UiAction::DismissVocabSuggestion(word.clone()));
                }
            }
        });
    }
}

fn render_recent_card(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    recent_open: &mut bool,
    actions: &mut Vec<UiAction>,
) {
    let count_badge = if view.history.is_empty() {
        None
    } else {
        Some(format!("{} shown", view.history.len().min(6)))
    };
    let mut body_toggled = false;
    let legend_toggled = widgets::frame_titled_disclosure(
        ui,
        p,
        "dictate_recent",
        "Recent",
        count_badge.as_deref(),
        recent_open,
        |ui, open| {
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let all_resp = ui
                        .add(
                            egui::Label::new(RichText::new("All history").size(13.0).color(p.accent))
                                .sense(Sense::click()),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if all_resp.clicked() {
                        actions.push(UiAction::GoInsightsTab(crate::ui::InsightsTab::History));
                    }

                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let summary = if view.history.is_empty() {
                            format!("Nothing yet. Press {} and say something.", view.hotkey_display)
                        } else if open {
                            "Latest dictations".to_owned()
                        } else {
                            "Click to show recent dictations".to_owned()
                        };
                        if !open && !view.history.is_empty() {
                            if ui
                                .add(
                                    egui::Label::new(RichText::new(summary).size(12.5).color(p.muted))
                                        .wrap()
                                        .sense(Sense::click()),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                body_toggled = true;
                            }
                        } else {
                            ui.add(
                                egui::Label::new(RichText::new(summary).size(12.5).color(p.muted))
                                    .wrap(),
                            );
                        }
                    });
                });
            });

            if !open || view.history.is_empty() {
                return;
            }

            ui.add_space(8.0);
            widgets::hline(ui, p);
            ui.add_space(6.0);

        let icon_map = widgets::build_app_icon_map(view.history);
        let wide_rows = ui.available_width() >= 540.0;
        for (idx, entry) in view.history.iter().rev().take(6).enumerate() {
            if idx > 0 {
                ui.add_space(4.0);
                widgets::hline(ui, p);
                ui.add_space(4.0);
            }
            let text = entry.text();
            let clipped = clip_text(text, 180);
            let time = short_time(&entry.when);
            let app_icon = entry.app_icon.as_deref().or_else(|| {
                let key = entry.app_name.trim().to_ascii_lowercase();
                icon_map.get(&key).copied()
            });

            if wide_rows {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    if !entry.app_name.trim().is_empty() {
                        widgets::app_icon(ui, p, &entry.app_name, app_icon, 20.0);
                    }
                    ui.label(
                        RichText::new(time)
                            .font(FontId::monospace(12.0))
                            .color(p.muted),
                    );
                    let text_w = (ui.available_width() - 68.0).max(80.0);
                    ui.allocate_ui(vec2(text_w, 0.0), |ui| {
                        ui.label(RichText::new(&clipped).size(14.0).color(p.fg));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::ghost_btn(ui, p, "Copy", true).clicked() {
                            actions.push(UiAction::CopyText(text.to_owned(), "Copied"));
                        }
                    });
                });
            } else {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if !entry.app_name.trim().is_empty() {
                        widgets::app_icon(ui, p, &entry.app_name, app_icon, 20.0);
                    }
                    ui.label(
                        RichText::new(time)
                            .font(FontId::monospace(12.0))
                            .color(p.muted),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::ghost_btn(ui, p, "Copy", true).clicked() {
                            actions.push(UiAction::CopyText(text.to_owned(), "Copied"));
                        }
                    });
                });
                ui.add_space(2.0);
                ui.label(RichText::new(&clipped).size(14.0).color(p.fg));
            }
        }
    });
    if body_toggled && !legend_toggled {
        *recent_open = !*recent_open;
    }
}

pub(crate) fn is_paste_ready_assessment(assess: Option<&LabAssessmentView>) -> bool {
    let Some(a) = assess else {
        return false;
    };
    let Some(score) = a.score else {
        return false;
    };
    let min_crit = a
        .criteria
        .iter()
        .map(|(_, v)| (*v).clamp(0.0, 5.0))
        .fold(5.0_f32, f32::min);
    score >= 8.5 && min_crit >= 3.5
}

pub(crate) fn has_actionable_refine_input(state: &LabUiState) -> bool {
    !state.selected_gaps.is_empty()
        || !state.custom_annotations.is_empty()
        || !state.annotation_draft.trim().is_empty()
        || state
            .floating_annotation
            .as_ref()
            .is_some_and(|f| !f.note.trim().is_empty())
}

pub(crate) fn collect_lab_engineer_action(state: &LabUiState) -> UiAction {
    let selected_gaps = state
        .assessment
        .as_ref()
        .map(|a| {
            a.gaps
                .iter()
                .enumerate()
                .filter(|(idx, _)| state.selected_gaps.contains(idx))
                .map(|(_, gap)| gap.clone())
                .collect()
        })
        .unwrap_or_default();
    let mut notes = state.custom_annotations.clone();
    let draft_note = state.annotation_draft.trim();
    if !draft_note.is_empty() {
        notes.push(draft_note.to_owned());
    }
    if let Some(floating) = &state.floating_annotation {
        let formatted = format_selection_annotation(&floating.quote, &floating.note);
        if !formatted.is_empty() {
            notes.push(formatted);
        }
    }
    UiAction::LabEngineer {
        selected_gaps,
        note: notes.join("\n"),
    }
}

pub fn use_pinned_lab_footer(layout: crate::theme::LayoutId, screen_w: f32) -> bool {
    layout == crate::theme::LayoutId::Compact || screen_w < 680.0
}

pub fn compact_footer_min_height(state: &LabUiState, view: &UiView<'_>) -> f32 {
    let has_active_callout = !state.busy_label.is_empty()
        || state.error.as_deref().is_some_and(|e| !e.trim().is_empty())
        || !state.status_note.trim().is_empty()
        || !view.retained.is_empty();
    if has_active_callout {
        112.0
    } else {
        56.0
    }
}

/// Render the Prompt Lab screen with a unified Engineer -> Copy + Refine workflow.
#[cfg(test)]
pub fn render_lab(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut LabUiState,
    actions: &mut Vec<UiAction>,
) {
    render_lab_with_footer_mode(ui, p, view, state, false, actions);
}

pub fn render_lab_with_footer_mode(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut LabUiState,
    pinned_footer: bool,
    actions: &mut Vec<UiAction>,
) {
    render_clipboard_recovery_banner(ui, p, view, actions);
    if view.retained.is_empty() {
        state.show_recovery = false;
    }

    let busy = !state.busy_label.is_empty();
    let has_draft = !state.draft.trim().is_empty();
    let has_fresh_grade =
        state.assessment.as_ref().and_then(|a| a.score).is_some() && !state.assessment_stale;
    let is_paste_ready = has_fresh_grade && is_paste_ready_assessment(state.assessment.as_ref());
    let has_actionable_input = has_actionable_refine_input(state);

    // Top bar: quiet right-aligned "Models · {writing}" dropdown toggle + "New draft"
    render_lab_header(ui, p, view, state, busy, actions);

    // Inline Models popover card when opened
    if state.show_models_popover {
        ui.add_space(8.0);
        render_models_popover(ui, p, view, state, busy, actions);
    }

    // Option B split Draft card (readiness pill on border, editor left + inline annotations margin right)
    ui.add_space(10.0);
    render_draft_card(ui, p, state, busy, view.demo_score_tooltip, actions);

    if pinned_footer {
        // On Compact / narrow viewports, the primary CTA row and active status callouts live in
        // `TopBottomPanel::bottom` so `[Copy] [Refine] [···]` never scroll below the fold,
        // while open drawers render in an anchored bottom sheet right above the footer bar.
        ui.add_space(4.0);
        // Render floating annotation box at the end so Compact CTA already ran first.
        render_floating_annotation_box(ui, p, view, state, busy, pinned_footer);
        return;
    }

    // Inline Desk / Sidebar / Focus CTA row + drawers + status bar:
    ui.add_space(10.0);
    render_lab_cta_row(
        ui,
        p,
        state,
        has_draft,
        busy,
        has_fresh_grade,
        is_paste_ready,
        has_actionable_input,
        actions,
    );

    render_lab_drawers(ui, p, view, state, has_draft, busy, true, actions);

    // Semantic pass outcome callout / active progress + Cancel / recovery bar
    render_lab_status_bars(
        ui,
        p,
        view,
        state,
        busy,
        has_fresh_grade,
        is_paste_ready,
        true,
        actions,
    );

    // Render after CTA row so clicking Refine/Engineer directly on Desk/Sidebar reads the note before outside-click closes it.
    render_floating_annotation_box(ui, p, view, state, busy, pinned_footer);
}

pub fn render_lab_compact_footer(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut LabUiState,
    actions: &mut Vec<UiAction>,
) {
    if view.retained.is_empty() {
        state.show_recovery = false;
    }
    let busy = !state.busy_label.is_empty();
    let has_draft = !state.draft.trim().is_empty();
    let has_fresh_grade =
        state.assessment.as_ref().and_then(|a| a.score).is_some() && !state.assessment_stale;
    let is_paste_ready = has_fresh_grade && is_paste_ready_assessment(state.assessment.as_ref());
    let has_actionable_input = has_actionable_refine_input(state);

    let has_open_drawer = state.show_more_menu
        || state.save_fav_open
        || state.show_library
        || (state.show_archived && !state.archived.is_empty())
        || (state.show_recovery && !view.retained.is_empty());

    if has_open_drawer {
        let total_bottom_h = compact_dock_height(view) + compact_footer_min_height(state, view);
        let sheet_id = egui::Id::new("lab_compact_bottom_sheet");
        let screen = ui.ctx().screen_rect();
        let sheet_w = (screen.width() - 24.0).clamp(240.0, 448.0);
        let est_h = ui
            .ctx()
            .data(|d| d.get_temp::<f32>(sheet_id.with("last_h")))
            .unwrap_or(190.0);
        let x = screen.left() + (screen.width() - sheet_w) * 0.5;
        let min_y = screen.top() + 58.0;
        let max_y = (screen.bottom() - total_bottom_h - 90.0).max(min_y);
        let y = (screen.bottom() - total_bottom_h - 6.0 - est_h).clamp(min_y, max_y);
        egui::Area::new(sheet_id)
            .order(egui::Order::Foreground)
            .fixed_pos(pos2(x, y))
            .constrain(true)
            .show(ui.ctx(), |ui| {
                let inner = Frame::default()
                    .fill(p.bg)
                    .stroke(Stroke::new(1.0_f32, blend(p.line, p.accent, 0.35)))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(10, 10))
                    .show(ui, |ui| {
                        ui.set_width(sheet_w);
                        ui.set_max_width(sheet_w);
                        ScrollArea::vertical()
                            .id_salt("lab_compact_sheet_scroll")
                            .max_height(260.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                render_lab_drawers(
                                    ui, p, view, state, has_draft, busy, false, actions,
                                );
                            });
                    });
                ui.ctx()
                    .data_mut(|d| d.insert_temp(sheet_id.with("last_h"), inner.response.rect.height()));
            });
    }

    let has_active_callout = busy
        || state.error.as_deref().is_some_and(|e| !e.trim().is_empty())
        || !state.status_note.trim().is_empty()
        || !view.retained.is_empty();
    if has_active_callout {
        render_lab_status_bars(
            ui,
            p,
            view,
            state,
            busy,
            has_fresh_grade,
            is_paste_ready,
            false,
            actions,
        );
        ui.add_space(6.0);
    }

    render_lab_cta_row(
        ui,
        p,
        state,
        has_draft,
        busy,
        has_fresh_grade,
        is_paste_ready,
        has_actionable_input,
        actions,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_lab_cta_row(
    ui: &mut Ui,
    p: &Palette,
    state: &mut LabUiState,
    has_draft: bool,
    busy: bool,
    has_fresh_grade: bool,
    is_paste_ready: bool,
    has_actionable_input: bool,
    actions: &mut Vec<UiAction>,
) {
    // Primary action row:
    // - Before scoring (or edited/stale): [ Engineer ]  ...  [ ··· ]
    // - Once scored:
    //   - Needs detail / Keep refining with actionable items: [ Copy ] [ Refine (primary) ] ... [ ··· ]
    //   - Paste ready or 0 items selected: [ Copy (primary) ] [ Refine ] ... [ ··· ]
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if has_fresh_grade {
            let refine_is_primary = !is_paste_ready && has_actionable_input;
            let copy_enabled = has_draft && !busy;
            let refine_enabled = has_draft && !busy && has_actionable_input;

            let copy_resp = if refine_is_primary {
                widgets::secondary_btn(ui, p, "Copy", copy_enabled)
            } else {
                widgets::primary_btn(ui, p, "Copy", copy_enabled)
            };
            if copy_resp.on_hover_text("Copy prompt to clipboard").clicked() {
                actions.push(UiAction::CopyText(state.draft.clone(), "Copied draft"));
            }

            let refine_resp = if refine_is_primary {
                widgets::primary_btn(ui, p, "Refine", refine_enabled)
            } else {
                widgets::secondary_btn(ui, p, "Refine", refine_enabled)
            };
            let refine_resp = refine_resp
                .on_hover_text("Ctrl+Enter · Refine draft using checked annotations and notes")
                .on_disabled_hover_text(if !has_actionable_input {
                    "Check an annotation or add a note to refine"
                } else {
                    "Refine draft using checked annotations and notes"
                });
            if refine_resp.clicked() {
                actions.push(collect_lab_engineer_action(state));
            }
        } else if widgets::primary_btn(ui, p, "Engineer", has_draft && !busy)
            .on_hover_text("Ctrl+Enter · Engineer prompt and score readiness")
            .clicked()
        {
            actions.push(collect_lab_engineer_action(state));
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let more_fill = if state.show_more_menu {
                blend(p.surface, p.accent, 0.16)
            } else {
                Color32::TRANSPARENT
            };
            let more_stroke = if state.show_more_menu {
                Stroke::new(1.0_f32, p.accent.gamma_multiply(0.75))
            } else {
                Stroke::new(1.0_f32, p.line)
            };
            let more_btn = egui::Button::new(RichText::new("···").size(15.0).strong().color(p.fg))
                .fill(more_fill)
                .stroke(more_stroke)
                .corner_radius(CornerRadius::same(8))
                .min_size(vec2(38.0, 32.0));
            if ui
                .add(more_btn)
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("More draft actions")
                .clicked()
            {
                state.show_more_menu = !state.show_more_menu;
            }
        });
    });
}

#[allow(clippy::too_many_arguments)]
fn render_lab_drawers(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut LabUiState,
    has_draft: bool,
    busy: bool,
    leading_space: bool,
    actions: &mut Vec<UiAction>,
) {
    let mut first = !leading_space;
    let mut gap = |ui: &mut Ui, px: f32| {
        if first {
            first = false;
        } else {
            ui.add_space(px);
        }
    };
    if state.show_more_menu {
        gap(ui, 8.0);
        render_more_actions_bar(ui, p, view, state, has_draft, busy, actions);
    }
    if state.save_fav_open {
        gap(ui, 10.0);
        render_save_favorite_prompt(ui, p, state, has_draft, actions);
    }
    if state.show_library {
        gap(ui, 10.0);
        render_favorites_panel(ui, p, view, state, actions);
    }
    if state.show_archived && !state.archived.is_empty() {
        gap(ui, 10.0);
        render_archived_panel(ui, p, state, busy, actions);
    }
    if state.show_recovery && !view.retained.is_empty() {
        gap(ui, 10.0);
        render_lab_recovery_panel(ui, p, view, state, actions);
    }
}

fn render_lab_header(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut LabUiState,
    busy: bool,
    actions: &mut Vec<UiAction>,
) {
    let engine_local = if view.settings.engine_local_model.trim().is_empty() {
        view.settings.local_model.as_str()
    } else {
        view.settings.engine_local_model.as_str()
    };
    let writing = provider_model_summary(
        view.settings.prompt_engine,
        engine_local,
        &view.settings.claude_model,
    );
    let models_btn_label = format!("Models · {writing}");

    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if widgets::secondary_btn(ui, p, "New draft", !busy).clicked() {
                state.show_more_menu = false;
                state.show_models_popover = false;
                state.score_breakdown_pinned = false;
                state.show_recovery = false;
                actions.push(UiAction::LabNewDraft);
            }
            let toggle = models_dropdown_btn(ui, p, &models_btn_label, state.show_models_popover);
            if toggle.on_hover_text("View active Prompt Lab target and models").clicked() {
                state.show_models_popover = !state.show_models_popover;
            }
        });
    });
}

fn models_dropdown_btn(
    ui: &mut Ui,
    p: &Palette,
    label: &str,
    expanded: bool,
) -> egui::Response {
    let font_id = FontId::proportional(13.0);
    let text_col = if expanded { p.fg } else { p.muted };
    let galley = ui.fonts(|f| f.layout_no_wrap(label.to_owned(), font_id, text_col));
    let pad_l = 12.0_f32;
    let gap_chev = 7.0_f32;
    let chev_w = 8.0_f32;
    let pad_r = 10.0_f32;
    let btn_w = pad_l + galley.size().x + gap_chev + chev_w + pad_r;
    let (rect, resp) = ui.allocate_exact_size(vec2(btn_w, 32.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let hovered = resp.hovered();
    let fill = if expanded {
        p.surface2
    } else if hovered {
        blend(p.surface, p.accent, if p.dark { 0.08 } else { 0.05 })
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if expanded {
        Stroke::new(1.0_f32, blend(p.line, p.accent, 0.45))
    } else if hovered {
        Stroke::new(1.0_f32, p.line_soft())
    } else {
        Stroke::NONE
    };
    ui.painter()
        .rect(rect, CornerRadius::same(8), fill, stroke, StrokeKind::Inside);
    let draw_col = if expanded || hovered { p.fg } else { p.muted };
    let text_pos = pos2(
        rect.left() + pad_l,
        rect.center().y - galley.size().y * 0.5,
    );
    ui.painter().galley(text_pos, galley, draw_col);
    let chev_center = pos2(rect.right() - pad_r - chev_w * 0.5, rect.center().y);
    paint_card_chevron(ui.painter(), chev_center, expanded, draw_col);
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.0),
            CornerRadius::same(9),
            Stroke::new(2.0_f32, p.accent),
            StrokeKind::Outside,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn render_models_popover(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut LabUiState,
    busy: bool,
    actions: &mut Vec<UiAction>,
) {
    let engine_local = if view.settings.engine_local_model.trim().is_empty() {
        view.settings.local_model.as_str()
    } else {
        view.settings.engine_local_model.as_str()
    };
    let judge_local = if view.settings.judge_local_model.trim().is_empty() {
        view.settings.local_model.as_str()
    } else {
        view.settings.judge_local_model.as_str()
    };
    let writing = provider_model_summary(
        view.settings.prompt_engine,
        engine_local,
        &view.settings.claude_model,
    );
    let checking = provider_model_summary(
        view.settings.prompt_judge,
        judge_local,
        &view.settings.claude_model,
    );
    widgets::frame_titled(ui, p, "Active models", None, false, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            widgets::badge(ui, p, view.settings.prompt_target.label(), Some(p.accent));
            widgets::badge(ui, p, &format!("Writing: {writing}"), None);
            if let Some((warn, is_missing_key)) = crate::ui::provider_warning(
                view.settings.prompt_engine,
                view.settings.cloud_enabled,
                view.api_keys_present,
            ) {
                widgets::badge(
                    ui,
                    p,
                    &format!("Writing: {warn}"),
                    Some(if is_missing_key { p.rec } else { p.amber }),
                );
            }
            widgets::badge(ui, p, &format!("Checking: {checking}"), None);
            if let Some((warn, is_missing_key)) = crate::ui::provider_warning(
                view.settings.prompt_judge,
                view.settings.cloud_enabled,
                view.api_keys_present,
            ) {
                widgets::badge(
                    ui,
                    p,
                    &format!("Checking: {warn}"),
                    Some(if is_missing_key { p.rec } else { p.amber }),
                );
            }
            if !view.ollama_available
                && (view.settings.prompt_engine == PromptProvider::Local
                    || view.settings.prompt_judge == PromptProvider::Local)
            {
                widgets::badge(ui, p, "Ollama offline", Some(p.amber));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if widgets::ghost_btn(ui, p, "Close", true).clicked() {
                    state.show_models_popover = false;
                }
                if widgets::secondary_btn(ui, p, "Configure in Settings →", true).clicked() {
                    state.show_models_popover = false;
                    actions.push(UiAction::OpenSettingsSection(SettingsSection::PromptLab));
                }
            });
        });

        ui.add_space(8.0);
        widgets::hline(ui, p);
        ui.add_space(8.0);

        ui.add_enabled_ui(!busy, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                ui.label(RichText::new("Target:").size(12.0).color(p.muted));
                for (tgt, lbl) in [
                    (PromptTarget::Auto, "Auto"),
                    (PromptTarget::ClaudeCode, "Coding"),
                    (PromptTarget::General, "General"),
                ] {
                    let selected = view.settings.prompt_target == tgt;
                    let resp = ui
                        .selectable_label(
                            selected,
                            RichText::new(lbl).size(12.0).color(if selected { p.fg } else { p.muted }),
                        )
                        .on_hover_text(tgt.label());
                    if resp.clicked() && !selected {
                        actions.push(UiAction::SetPromptTarget(tgt));
                    }
                }
            });

            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                ui.label(RichText::new("Writing:").size(12.0).color(p.muted));
                ComboBox::from_id_salt("lab_pop_writing_provider")
                    .width(120.0)
                    .selected_text(view.settings.prompt_engine.label())
                    .show_ui(ui, |ui| {
                        for prov in PromptProvider::ALL {
                            if ui
                                .selectable_label(view.settings.prompt_engine == prov, prov.label())
                                .clicked()
                                && view.settings.prompt_engine != prov
                            {
                                actions.push(UiAction::SetPromptEngine(prov));
                            }
                        }
                    });
                if view.settings.prompt_engine == PromptProvider::Local && !view.models.is_empty() {
                    ComboBox::from_id_salt("lab_pop_writing_model")
                        .width(145.0)
                        .selected_text(engine_local)
                        .show_ui(ui, |ui| {
                            for m in view.models {
                                if ui.selectable_label(engine_local == m, m).clicked() && engine_local != m {
                                    actions.push(UiAction::SetEngineLocalModel(m.clone()));
                                }
                            }
                        });
                }

                ui.add_space(6.0);
                ui.label(RichText::new("Checking:").size(12.0).color(p.muted));
                ComboBox::from_id_salt("lab_pop_checking_provider")
                    .width(120.0)
                    .selected_text(view.settings.prompt_judge.label())
                    .show_ui(ui, |ui| {
                        for prov in PromptProvider::ALL {
                            if ui
                                .selectable_label(view.settings.prompt_judge == prov, prov.label())
                                .clicked()
                                && view.settings.prompt_judge != prov
                            {
                                actions.push(UiAction::SetPromptJudge(prov));
                            }
                        }
                    });
                if view.settings.prompt_judge == PromptProvider::Local && !view.models.is_empty() {
                    ComboBox::from_id_salt("lab_pop_checking_model")
                        .width(145.0)
                        .selected_text(judge_local)
                        .show_ui(ui, |ui| {
                            for m in view.models {
                                if ui.selectable_label(judge_local == m, m).clicked() && judge_local != m {
                                    actions.push(UiAction::SetJudgeLocalModel(m.clone()));
                                }
                            }
                        });
                }
            });
        });
    });
}

fn render_more_actions_bar(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut LabUiState,
    has_draft: bool,
    busy: bool,
    actions: &mut Vec<UiAction>,
) {
    let lib_label = if view.favorites.is_empty() {
        "Library".to_owned()
    } else {
        format!("Library ({})", view.favorites.len())
    };
    Frame::default()
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, p.line))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                if widgets::secondary_btn(ui, p, "Rewrite from scratch", has_draft && !busy)
                    .clicked()
                {
                    state.show_more_menu = false;
                    actions.push(UiAction::LabRewriteScratch);
                }
                if widgets::secondary_btn(ui, p, "Paste", has_draft && !busy)
                    .on_hover_text("Ctrl+Shift+Enter · pastes into the window you came from")
                    .clicked()
                {
                    state.show_more_menu = false;
                    actions.push(UiAction::LabPasteDraft);
                }
                if widgets::secondary_btn(ui, p, "Save favorite", has_draft).clicked() {
                    state.show_more_menu = false;
                    state.save_fav_open = !state.save_fav_open;
                }
                if widgets::secondary_btn(ui, p, &lib_label, true).clicked() {
                    state.show_more_menu = false;
                    state.show_library = !state.show_library;
                }
                if !state.archived.is_empty() {
                    let arch_label = format!("Archived ({})", state.archived.len());
                    if widgets::secondary_btn(ui, p, &arch_label, true).clicked() {
                        state.show_more_menu = false;
                        state.show_archived = !state.show_archived;
                    }
                }
                if !view.retained.is_empty() {
                    let rec_label = format!("Recovery ({})", view.retained.len());
                    if widgets::secondary_btn(ui, p, &rec_label, true).clicked() {
                        state.show_more_menu = false;
                        state.show_recovery = !state.show_recovery;
                    }
                }
            });
        });
}

fn render_favorites_panel(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut LabUiState,
    actions: &mut Vec<UiAction>,
) {
    let count_badge = format!("{} saved", view.favorites.len());
    widgets::frame_titled(ui, p, "Library", Some(&count_badge), false, |ui| {
        let mut clear_undo = false;
        if let Some((_, ref removed)) = state.last_removed_favorite {
            Frame::default()
                .fill(blend(p.surface, p.amber, if p.dark { 0.12 } else { 0.08 }))
                .stroke(Stroke::new(1.0_f32, blend(p.surface, p.amber, 0.55)))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(10, 7))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.label(
                            RichText::new(format!("Removed “{}”", removed.name))
                                .size(12.5)
                                .color(p.amber),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::ghost_btn(ui, p, "Dismiss", true).clicked() {
                                clear_undo = true;
                            }
                            if widgets::secondary_btn(ui, p, "Undo", true).clicked() {
                                actions.push(UiAction::LabUndoDeleteFavorite);
                            }
                        });
                    });
                });
            ui.add_space(8.0);
        }
        if clear_undo {
            state.last_removed_favorite = None;
        }

        if view.favorites.is_empty() {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(
                        "No saved favorites yet. Use Save favorite below your draft to store reusable prompts.",
                    )
                    .size(13.0)
                    .color(p.muted),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::ghost_btn(ui, p, "Close", true).clicked() {
                        state.show_library = false;
                    }
                });
            });
            return;
        }

        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Reusable prompts saved on this machine")
                    .size(12.0)
                    .color(p.muted),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::ghost_btn(ui, p, "Close", true).clicked() {
                    state.show_library = false;
                }
            });
        });
        ui.add_space(6.0);
        widgets::hline(ui, p);
        ui.add_space(6.0);

        ScrollArea::vertical()
            .id_salt("lab_favorites_scroll")
            .max_height(240.0)
            .show(ui, |ui| {
                for (idx, fav) in view.favorites.iter().enumerate() {
                    if idx > 0 {
                        ui.add_space(6.0);
                        widgets::hline(ui, p);
                        ui.add_space(6.0);
                    }
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&fav.name).size(14.0).strong().color(p.fg));
                        if fav.uses > 0 {
                            widgets::badge(ui, p, &format!("{} uses", fav.uses), None);
                        }
                        if !fav.when.is_empty() {
                            ui.label(RichText::new(&fav.when).size(11.5).color(p.faint));
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::danger_btn(ui, p, "Delete", true).clicked() {
                                actions.push(UiAction::LabDeleteFavorite(idx));
                            }
                            if widgets::secondary_btn(ui, p, "Copy", true).clicked() {
                                actions.push(UiAction::CopyText(
                                    fav.text.clone(),
                                    "Copied favorite",
                                ));
                            }
                            if widgets::secondary_btn(ui, p, "Load", true).clicked() {
                                actions.push(UiAction::LabLoadFavorite(idx));
                                state.show_library = false;
                            }
                        });
                    });
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(clip_text(&fav.text, 160))
                            .size(12.5)
                            .color(p.muted),
                    );
                }
            });
    });
}

fn render_draft_card(
    ui: &mut Ui,
    p: &Palette,
    state: &mut LabUiState,
    busy: bool,
    force_tooltip_open: bool,
    actions: &mut Vec<UiAction>,
) {
    let (readiness_label, readiness_tint) =
        readiness_badge(p, state.assessment.as_ref(), state.assessment_stale);
    let draft_id = egui::Id::new(LAB_DRAFT_ID);
    let focused = ui.ctx().memory(|m| m.has_focus(draft_id));
    let has_draft = !state.draft.trim().is_empty();
    let has_diff = state
        .prev_draft
        .as_deref()
        .is_some_and(|prev| prev != state.draft);
    if !has_diff {
        state.show_diff = false;
    }

    let avail_w = ui.available_width();
    let split_side_by_side = avail_w >= 640.0;
    let mut score_resp_opt: Option<Response> = None;

    if split_side_by_side {
        let gap = 12.0_f32;
        let margin_w = (avail_w * 0.37).clamp(235.0, 325.0);
        let left_w = (avail_w - margin_w - gap).max(280.0);

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;

            // Left deck: double-bezel machined housing for Draft editor
            ui.allocate_ui_with_layout(vec2(left_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(left_w);
                widgets::machined_bezel_frame(
                    ui,
                    p,
                    focused,
                    false,
                    Margin::symmetric(14, 12),
                    |ui| {
                        score_resp_opt = Some(render_draft_deck_body(
                            ui,
                            p,
                            state,
                            draft_id,
                            12,
                            busy,
                            has_diff,
                            &readiness_label,
                            readiness_tint,
                            actions,
                        ));
                    },
                );
            });

            // Right deck: elevated matte card for Annotations
            ui.allocate_ui_with_layout(vec2(margin_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(margin_w);
                widgets::elevated_card(ui, p, false, Margin::symmetric(12, 12), |ui| {
                    let inner_w = ui.available_width().max(160.0);
                    render_annotations_margin(
                        ui, p, state, has_draft, busy, inner_w, actions,
                    );
                });
            });
        });
    } else {
        let has_items = state.assessment.as_ref().is_some_and(|a| !a.gaps.is_empty())
            || !state.custom_annotations.is_empty();
        let compact_h = ui.ctx().screen_rect().height() <= 820.0;
        let stacked_rows = if compact_h && has_items {
            5
        } else if compact_h {
            6
        } else {
            8
        };

        widgets::machined_bezel_frame(ui, p, focused, false, Margin::symmetric(12, 10), |ui| {
            score_resp_opt = Some(render_draft_deck_body(
                ui,
                p,
                state,
                draft_id,
                stacked_rows,
                busy,
                has_diff,
                &readiness_label,
                readiness_tint,
                actions,
            ));
        });
        ui.add_space(10.0);
        widgets::elevated_card(ui, p, false, Margin::symmetric(12, 10), |ui| {
            let inner_w = ui.available_width().max(160.0);
            render_annotations_margin(ui, p, state, has_draft, busy, inner_w, actions);
        });
    }

    if let Some(score_resp) = score_resp_opt {
        let toggled_this_frame = score_resp.clicked();
        if toggled_this_frame {
            state.score_breakdown_pinned = !state.score_breakdown_pinned;
        }
        let assess_ref = state.assessment.as_ref();
        let stale = state.assessment_stale;
        show_instant_score_tooltip(
            ui,
            &score_resp,
            p,
            assess_ref,
            stale,
            &mut state.score_breakdown_pinned,
            toggled_this_frame,
            force_tooltip_open,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn render_draft_deck_body(
    ui: &mut Ui,
    p: &Palette,
    state: &mut LabUiState,
    draft_id: egui::Id,
    editor_rows: usize,
    busy: bool,
    has_diff: bool,
    readiness_label: &str,
    readiness_tint: Option<Color32>,
    actions: &mut Vec<UiAction>,
) -> Response {
    let mut score_resp_out: Option<Response> = None;
    let narrow_header = ui.available_width() < 520.0;
    let has_version_controls =
        state.revisions.len() > 1 || has_diff || !state.version_label.trim().is_empty();

    let render_version_controls = |ui: &mut Ui, state: &mut LabUiState, actions: &mut Vec<UiAction>| {
        if state.revisions.len() > 1 {
            let selected_label = state
                .revisions
                .iter()
                .find(|(idx, _)| *idx == state.current_rev)
                .map(|(_, lbl)| lbl.as_str())
                .or_else(|| {
                    if state.version_label.is_empty() {
                        None
                    } else {
                        Some(state.version_label.as_str())
                    }
                })
                .unwrap_or("Current draft");

            ui.add_enabled_ui(!busy, |ui| {
                let combo_w = if narrow_header { 150.0 } else { 160.0 };
                ComboBox::from_id_salt("lab_revisions_combo")
                    .width(combo_w)
                    .selected_text(selected_label)
                    .show_ui(ui, |ui| {
                        for (rev_idx, rev_label) in &state.revisions {
                            let is_cur = state.current_rev == *rev_idx;
                            if ui.selectable_label(is_cur, rev_label).clicked() && !is_cur {
                                actions.push(UiAction::LabSelectRevision(*rev_idx));
                            }
                        }
                    });
            });
        } else if !state.version_label.trim().is_empty() {
            ui.label(
                RichText::new(&state.version_label)
                    .size(12.0)
                    .color(p.faint),
            );
        }
        if has_diff {
            let diff_fill = if state.show_diff {
                blend(p.surface, p.accent, 0.16)
            } else {
                Color32::TRANSPARENT
            };
            let diff_stroke = if state.show_diff {
                Stroke::new(1.0_f32, p.accent.gamma_multiply(0.65))
            } else {
                Stroke::new(1.0_f32, p.line_soft())
            };
            let diff_btn = egui::Button::new(
                RichText::new("Changes")
                    .size(11.5)
                    .color(if state.show_diff { p.fg } else { p.muted }),
            )
            .fill(diff_fill)
            .stroke(diff_stroke)
            .corner_radius(CornerRadius::same(6))
            .min_size(vec2(0.0, 22.0));
            if ui
                .add(diff_btn)
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Compare current revision against previous revision")
                .clicked()
            {
                state.show_diff = !state.show_diff;
            }
        }
    };

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.label(
            RichText::new("Draft")
                .font(FontId::new(15.5, FontFamily::Name("humanist".into())))
                .color(p.fg),
        );
        let badge_resp = widgets::hoverable_badge(ui, p, readiness_label, readiness_tint);
        let hit = badge_resp.interact(egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        if hit.has_focus() {
            ui.painter().rect_stroke(
                hit.rect.expand(2.5),
                CornerRadius::same(99),
                Stroke::new(2.0_f32, p.accent),
                StrokeKind::Outside,
            );
        }
        score_resp_out = Some(hit);

        let saved_text = if state.saved_note.trim().is_empty() {
            "Saved locally"
        } else {
            state.saved_note.as_str()
        };
        let saved_color = if saved_text == "Saved locally" {
            p.green
        } else {
            p.muted
        };
        ui.label(RichText::new(saved_text).size(12.0).color(saved_color));

        let words = state.draft.split_whitespace().count();
        ui.label(RichText::new(format!("{words} words")).size(12.0).color(p.faint));

        if !narrow_header {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                render_version_controls(ui, state, actions);
            });
        }
    });

    if narrow_header && has_version_controls {
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
            render_version_controls(ui, state, actions);
        });
    }

    if state.show_diff {
        if let Some(prev) = state.prev_draft.as_deref() {
            ui.add_space(6.0);
            render_revision_diff_box(ui, p, prev, &state.draft);
        }
    }

    ui.add_space(8.0);
    render_lab_draft_editor(ui, p, state, draft_id, editor_rows, busy, actions);

    score_resp_out.expect("badge response created")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DiffLine {
    Removed(String),
    Added(String),
}

pub(crate) fn compute_line_diff(prev: &str, curr: &str) -> Vec<DiffLine> {
    let a: Vec<&str> = prev.lines().take(200).collect();
    let b: Vec<&str> = curr.lines().take(200).collect();
    let m = a.len();
    let n = b.len();
    let mut dp = vec![vec![0usize; n + 1]; m + 1];
    for i in (0..m).rev() {
        for j in (0..n).rev() {
            dp[i][j] = if a[i] == b[j] {
                1 + dp[i + 1][j + 1]
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }
    let mut out = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    while i < m && j < n {
        if a[i] == b[j] {
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            if !a[i].trim().is_empty() {
                out.push(DiffLine::Removed(a[i].to_owned()));
            }
            i += 1;
        } else {
            if !b[j].trim().is_empty() {
                out.push(DiffLine::Added(b[j].to_owned()));
            }
            j += 1;
        }
    }
    while i < m {
        if !a[i].trim().is_empty() {
            out.push(DiffLine::Removed(a[i].to_owned()));
        }
        i += 1;
    }
    while j < n {
        if !b[j].trim().is_empty() {
            out.push(DiffLine::Added(b[j].to_owned()));
        }
        j += 1;
    }
    out.truncate(40);
    out
}

fn render_revision_diff_box(ui: &mut Ui, p: &Palette, prev: &str, curr: &str) {
    let diff = compute_line_diff(prev, curr);
    Frame::default()
        .fill(p.surface2)
        .stroke(Stroke::new(1.0_f32, p.line_soft()))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ScrollArea::vertical()
                .id_salt("lab_diff_scroll")
                .max_height(130.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    if diff.is_empty() {
                        ui.label(
                            RichText::new("Line order or whitespace updated")
                                .size(12.0)
                                .color(p.muted),
                        );
                    } else {
                        for line in &diff {
                            let (prefix, text, col) = match line {
                                DiffLine::Removed(s) => ("- ", s.as_str(), p.rec),
                                DiffLine::Added(s) => ("+ ", s.as_str(), p.green),
                            };
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!("{prefix}{text}"))
                                        .size(12.0)
                                        .color(col),
                                )
                                .wrap(),
                            );
                        }
                    }
                });
        });
}

pub(crate) fn extract_char_slice(text: &str, start_char: usize, end_char: usize) -> String {
    let (lo, hi) = if start_char <= end_char {
        (start_char, end_char)
    } else {
        (end_char, start_char)
    };
    text.chars().skip(lo).take(hi.saturating_sub(lo)).collect()
}

pub(crate) fn sanitize_annotation_quote(raw: &str) -> String {
    let single_line = raw
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace('"', "'");
    let count = single_line.chars().count();
    if count <= 180 {
        single_line
    } else {
        let mut clipped: String = single_line.chars().take(179).collect();
        clipped.push('…');
        clipped
    }
}

pub(crate) fn format_selection_annotation(quote: &str, note: &str) -> String {
    let clean_note = note.trim();
    if clean_note.is_empty() {
        return String::new();
    }
    let clean_quote = sanitize_annotation_quote(quote);
    if clean_quote.is_empty() {
        clean_note.to_owned()
    } else {
        format!("On \"{clean_quote}\": {clean_note}")
    }
}

pub(crate) fn clamp_floating_box_pos(
    anchor: Pos2,
    box_size: Vec2,
    screen: Rect,
    bottom_inset: f32,
) -> Pos2 {
    let min_x = screen.left() + 8.0;
    let max_x = (screen.right() - box_size.x - 8.0).max(min_x);
    let min_y = screen.top() + 60.0;
    let max_y = (screen.bottom() - bottom_inset - box_size.y - 8.0).max(min_y);
    pos2(anchor.x.clamp(min_x, max_x), anchor.y.clamp(min_y, max_y))
}

fn paint_draft_selection_highlight(
    painter: &egui::Painter,
    galley: &egui::Galley,
    galley_pos: Pos2,
    clip_rect: Rect,
    lo: usize,
    hi: usize,
    fill: Color32,
) {
    if lo >= hi || galley.rows.is_empty() {
        return;
    }
    let start_c = galley.from_ccursor(egui::text::CCursor::new(lo));
    let end_c = galley.from_ccursor(egui::text::CCursor::new(hi));
    let start_row = start_c.rcursor.row.min(galley.rows.len() - 1);
    let end_row = end_c.rcursor.row.min(galley.rows.len() - 1);
    let start_rect = galley.pos_from_cursor(&start_c);
    let end_rect = galley.pos_from_cursor(&end_c);
    let row_painter = painter.with_clip_rect(clip_rect);
    for row_idx in start_row..=end_row {
        let placed = &galley.rows[row_idx];
        let row_rect = placed.rect;
        let left_local = if row_idx == start_row {
            start_rect.left()
        } else {
            row_rect.left()
        };
        let right_local = if row_idx == end_row {
            end_rect.right().max(end_rect.left())
        } else {
            row_rect.right().max(row_rect.left() + 6.0)
        };
        if right_local > left_local {
            let highlight = Rect::from_min_max(
                pos2(galley_pos.x + left_local, galley_pos.y + row_rect.top()),
                pos2(galley_pos.x + right_local, galley_pos.y + row_rect.bottom()),
            );
            row_painter.rect_filled(highlight, CornerRadius::same(2), fill);
        }
    }
}

fn render_lab_draft_editor(
    ui: &mut Ui,
    p: &Palette,
    state: &mut LabUiState,
    draft_id: egui::Id,
    rows: usize,
    busy: bool,
    actions: &mut Vec<UiAction>,
) {
    let output = TextEdit::multiline(&mut state.draft)
        .id(draft_id)
        .desired_rows(rows)
        .desired_width(f32::INFINITY)
        .margin(Margin::same(12))
        .hint_text("Write a prompt or describe what you want it to do.")
        .show(ui);

    let (secondary_pressed, secondary_down, secondary_released, pointer_pos) = ui.input(|i| {
        (
            i.pointer.secondary_pressed(),
            i.pointer.secondary_down(),
            i.pointer.secondary_released(),
            i.pointer.interact_pos().or_else(|| i.pointer.latest_pos()),
        )
    });
    let secondary_held = secondary_down || secondary_pressed || secondary_released;
    let menu_open = output.response.context_menu_opened();
    let floating_box_rect = state.floating_annotation.as_ref().and_then(|_| {
        ui.ctx()
            .data(|d| d.get_temp::<Rect>(egui::Id::new("lab_floating_annotation_box_rect")))
    });

    // Right-click drag-to-highlight: press starts an anchor, dragging highlights live, release pops Annotate.
    let mut right_drag_opened_annotation = false;
    if !state.draft.is_empty() {
        if secondary_pressed {
            let over_floating = pointer_pos
                .zip(floating_box_rect)
                .is_some_and(|(p_pos, r)| r.contains(p_pos));
            if !over_floating && output.response.hovered() {
                if let Some(pos) = pointer_pos.filter(|p_pos| output.response.rect.contains(*p_pos)) {
                    let idx = output
                        .galley
                        .cursor_from_pos(pos - output.galley_pos)
                        .ccursor
                        .index;
                    state.right_drag_selection = Some((idx, idx, false));
                } else {
                    state.right_drag_selection = None;
                }
            } else {
                state.right_drag_selection = None;
            }
        } else if secondary_down {
            if let (Some((anchor, ref mut cur, ref mut did_drag)), Some(pos)) =
                (state.right_drag_selection, pointer_pos)
            {
                let idx = output
                    .galley
                    .cursor_from_pos(pos - output.galley_pos)
                    .ccursor
                    .index;
                *cur = idx;
                if idx != anchor {
                    *did_drag = true;
                }
                if *did_drag {
                    let (lo, hi) = if anchor <= idx {
                        (anchor, idx)
                    } else {
                        (idx, anchor)
                    };
                    let slice = extract_char_slice(&state.draft, lo, hi);
                    if !slice.trim().is_empty() {
                        state.draft_selection = Some((lo, hi, slice));
                    } else {
                        state.draft_selection = None;
                    }
                }
            }
        } else if secondary_released {
            if let Some((anchor, mut cur, mut did_drag)) = state.right_drag_selection.take() {
                if let Some(pos) = pointer_pos {
                    cur = output
                        .galley
                        .cursor_from_pos(pos - output.galley_pos)
                        .ccursor
                        .index;
                }
                if cur != anchor {
                    did_drag = true;
                }
                if anchor != cur {
                    let (lo, hi) = if anchor <= cur {
                        (anchor, cur)
                    } else {
                        (cur, anchor)
                    };
                    let slice = extract_char_slice(&state.draft, lo, hi);
                    if !slice.trim().is_empty() {
                        state.draft_selection = Some((lo, hi, slice.clone()));
                        if !busy {
                            let anchor_pos = pointer_pos.unwrap_or_else(|| {
                                let cur_cursor =
                                    output.galley.from_ccursor(egui::text::CCursor::new(hi));
                                let off = output.galley.pos_from_cursor(&cur_cursor).left_bottom();
                                pos2(output.galley_pos.x + off.x, output.galley_pos.y + off.y)
                            });
                            state.floating_annotation = Some(FloatingAnnotationState {
                                quote: sanitize_annotation_quote(&slice),
                                note: String::new(),
                                anchor_pos: [anchor_pos.x, anchor_pos.y],
                                opened_frame: ui.ctx().cumulative_pass_nr(),
                                needs_focus: true,
                            });
                            right_drag_opened_annotation = true;
                            ui.memory_mut(|m| m.close_popup());
                        }
                    } else {
                        state.draft_selection = None;
                    }
                } else if did_drag {
                    state.draft_selection = None;
                }
            }
        } else {
            state.right_drag_selection = None;
        }
    } else {
        state.right_drag_selection = None;
    }

    if let Some(range) = output.cursor_range {
        let [a, b] = range.sorted_cursors();
        if a.ccursor.index < b.ccursor.index && state.right_drag_selection.is_none() {
            let slice = extract_char_slice(&state.draft, a.ccursor.index, b.ccursor.index);
            if !slice.trim().is_empty() {
                state.draft_selection = Some((a.ccursor.index, b.ccursor.index, slice));
            } else if !menu_open
                && !secondary_held
                && state.right_drag_selection.is_none()
                && state.floating_annotation.is_none()
            {
                state.draft_selection = None;
            }
        } else if !menu_open
            && !secondary_held
            && state.right_drag_selection.is_none()
            && state.floating_annotation.is_none()
        {
            state.draft_selection = None;
        }
    } else if !menu_open
        && !secondary_held
        && state.right_drag_selection.is_none()
        && state.floating_annotation.is_none()
    {
        state.draft_selection = None;
    }

    // Draw accent highlight whenever our preserved selection is active and TextEdit isn't drawing its own range.
    let cursor_has_range = output
        .cursor_range
        .is_some_and(|r| r.primary.ccursor.index != r.secondary.ccursor.index);
    if let Some((lo, hi, _)) = state.draft_selection {
        if !cursor_has_range {
            let fill = p.accent.gamma_multiply(if p.dark { 0.30 } else { 0.24 });
            paint_draft_selection_highlight(
                ui.painter(),
                &output.galley,
                output.galley_pos,
                output.response.rect.shrink(4.0),
                lo,
                hi,
                fill,
            );
        }
    }

    if output.response.has_focus()
        && !busy
        && state.draft_selection.is_some()
        && ui.input_mut(|i| {
            i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::A)
                || i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::A)
        })
    {
        if let Some((_, _, ref sel)) = state.draft_selection {
            let cursor_anchor = output
                .cursor_range
                .map(|r| output.galley.pos_from_cursor(&r.primary).left_bottom())
                .map_or_else(
                    || output.response.rect.center(),
                    |off| pos2(output.galley_pos.x + off.x, output.galley_pos.y + off.y),
                );
            state.floating_annotation = Some(FloatingAnnotationState {
                quote: sanitize_annotation_quote(sel),
                note: String::new(),
                anchor_pos: [cursor_anchor.x, cursor_anchor.y],
                opened_frame: ui.ctx().cumulative_pass_nr(),
                needs_focus: true,
            });
        }
    }

    if !right_drag_opened_annotation {
        output.response.context_menu(|ui| {
            let click_pos = ui
                .input(|i| i.pointer.interact_pos())
                .unwrap_or_else(|| output.response.rect.center());
            if let Some((_, _, ref sel)) = state.draft_selection {
                let annotate_btn = egui::Button::new("Annotate selection…");
                if ui.add_enabled(!busy, annotate_btn).clicked() {
                    state.floating_annotation = Some(FloatingAnnotationState {
                        quote: sanitize_annotation_quote(sel),
                        note: String::new(),
                        anchor_pos: [click_pos.x, click_pos.y],
                        opened_frame: ui.ctx().cumulative_pass_nr(),
                        needs_focus: true,
                    });
                    ui.close_menu();
                }
                if ui.button("Copy selection").clicked() {
                    actions.push(UiAction::CopyText(sel.clone(), "Copied selection"));
                    ui.close_menu();
                }
            } else {
                ui.add_enabled(
                    false,
                    egui::Button::new("Annotate selection… (highlight text first)"),
                );
                if !busy && ui.button("Add quick note…").clicked() {
                    state.floating_annotation = Some(FloatingAnnotationState {
                        quote: String::new(),
                        note: String::new(),
                        anchor_pos: [click_pos.x, click_pos.y],
                        opened_frame: ui.ctx().cumulative_pass_nr(),
                        needs_focus: true,
                    });
                    ui.close_menu();
                }
            }
        });
    }

    if output.response.changed() {
        state.draft_selection = None;
        state.right_drag_selection = None;
        actions.push(UiAction::LabDraftChanged(state.draft.clone()));
    }
    if output.response.lost_focus() {
        actions.push(UiAction::LabDraftBlurred);
    }
}

fn compact_dock_height(view: &UiView<'_>) -> f32 {
    if view.settings.layout == crate::theme::LayoutId::Compact {
        56.0
    } else {
        0.0
    }
}

fn render_floating_annotation_box(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut LabUiState,
    busy: bool,
    pinned_footer: bool,
) {
    let Some(ref floating) = state.floating_annotation else {
        return;
    };
    let anchor = pos2(floating.anchor_pos[0] + 8.0, floating.anchor_pos[1] + 10.0);
    let opened_frame = floating.opened_frame;
    let dock_h = compact_dock_height(view);
    let bottom_inset = if pinned_footer {
        dock_h + compact_footer_min_height(state, view)
    } else {
        dock_h + 12.0
    };
    let box_w = 320.0_f32.min((ui.ctx().screen_rect().width() - 16.0).max(220.0));
    let height_key = egui::Id::new("lab_floating_annotation_h");
    let cached_h = ui
        .ctx()
        .data(|d| d.get_temp::<f32>(height_key))
        .unwrap_or(186.0)
        .clamp(120.0, 320.0);
    let pos = clamp_floating_box_pos(anchor, vec2(box_w, cached_h), ui.ctx().screen_rect(), bottom_inset);

    let mut close_box = false;
    let mut pin_box = false;
    let mut area_rect = Rect::NOTHING;

    if let Some(ref mut floating) = state.floating_annotation {
        let area_resp = egui::Area::new(egui::Id::new("lab_floating_annotation_box"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .movable(false)
            .interactable(true)
            .show(ui.ctx(), |ui| {
                Frame::default()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.5_f32, p.accent.gamma_multiply(0.85)))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(12))
                    .shadow(egui::Shadow {
                        offset: [0, 6],
                        blur: 18,
                        spread: 0,
                        color: Color32::from_black_alpha(if p.dark { 110 } else { 42 }),
                    })
                    .show(ui, |ui| {
                        let inner_w = (box_w - 24.0).max(180.0);
                        ui.set_min_width(inner_w);
                        ui.set_max_width(inner_w);

                        ui.horizontal(|ui| {
                            let heading = if floating.quote.is_empty() {
                                "Add note"
                            } else {
                                "Annotate selection"
                            };
                            ui.label(RichText::new(heading).size(12.5).strong().color(p.fg));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if widgets::ghost_btn(ui, p, "×", true)
                                    .on_hover_text("Close (Esc)")
                                    .clicked()
                                {
                                    close_box = true;
                                }
                            });
                        });

                        if !floating.quote.is_empty() {
                            ui.add_space(6.0);
                            Frame::default()
                                .fill(p.surface2)
                                .stroke(Stroke::new(1.0_f32, blend(p.line_soft(), p.accent, 0.45)))
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(Margin::symmetric(8, 6))
                                .show(ui, |ui| {
                                    ui.set_width((inner_w - 16.0).max(120.0));
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(format!("“{}”", floating.quote))
                                                .size(11.5)
                                                .color(p.muted),
                                        )
                                        .wrap(),
                                    );
                                });
                        }

                        ui.add_space(6.0);
                        let note_id = egui::Id::new(LAB_FLOATING_ANNOTATION_ID);
                        let pin_hotkey = ui.memory(|m| m.has_focus(note_id))
                            && ui.input_mut(|i| {
                                i.consume_key(Modifiers::COMMAND, Key::Enter)
                                    || i.consume_key(Modifiers::CTRL, Key::Enter)
                            });
                        let resp = ui.add(
                            TextEdit::multiline(&mut floating.note)
                                .id(note_id)
                                .desired_rows(2)
                                .desired_width(f32::INFINITY)
                                .margin(Margin::symmetric(8, 6))
                                .hint_text("What should change here? (or speak with hotkey)"),
                        );
                        if floating.needs_focus {
                            resp.request_focus();
                            floating.needs_focus = false;
                        }

                        ui.add_space(8.0);
                        let can_pin = !floating.note.trim().is_empty() && !busy;
                        ui.horizontal(|ui| {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                if widgets::primary_btn(ui, p, "Pin note", can_pin)
                                    .on_hover_text("Pin annotation (Ctrl+Enter)")
                                    .clicked()
                                    || (pin_hotkey && can_pin)
                                {
                                    pin_box = true;
                                }
                                if widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                                    close_box = true;
                                }
                            });
                        });
                    });
            });
        area_rect = area_resp.response.rect;
        ui.ctx().data_mut(|d| {
            d.insert_temp(height_key, area_rect.height());
            d.insert_temp(egui::Id::new("lab_floating_annotation_box_rect"), area_rect);
        });
    }

    if pin_box {
        if let Some(floating) = state.floating_annotation.take() {
            let formatted = format_selection_annotation(&floating.quote, &floating.note);
            if !formatted.is_empty() {
                state.custom_annotations.push(formatted);
            }
            state.draft_selection = None;
        }
    } else if close_box
        || (ui.ctx().cumulative_pass_nr() > opened_frame.saturating_add(1)
            && view.snap.phase != Phase::Recording
            && ui.ctx().input(|i| {
                i.pointer.primary_clicked()
                    && i.pointer
                        .interact_pos()
                        .is_some_and(|pos| !area_rect.contains(pos))
            }))
    {
        state.floating_annotation = None;
        state.draft_selection = None;
    }
}

fn render_save_favorite_prompt(
    ui: &mut Ui,
    p: &Palette,
    state: &mut LabUiState,
    has_draft: bool,
    actions: &mut Vec<UiAction>,
) {
    widgets::frame_titled(ui, p, "Save draft to Library", None, true, |ui| {
        ui.horizontal(|ui| {
            let input_w = (ui.available_width() - 165.0).max(140.0);
            let resp = ui.add(
                TextEdit::singleline(&mut state.save_fav_name)
                    .desired_width(input_w)
                    .margin(Margin::symmetric(10, 7))
                    .hint_text("Give this prompt a short name…"),
            );
            let can_save = has_draft && !state.save_fav_name.trim().is_empty();
            let submitted = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if (widgets::primary_btn(ui, p, "Save", can_save).clicked() || submitted) && can_save {
                actions.push(UiAction::LabSaveFavorite(
                    state.save_fav_name.trim().to_owned(),
                ));
            }
            if widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                state.save_fav_open = false;
            }
        });
    });
}

#[allow(clippy::too_many_arguments)]
fn render_lab_status_bars(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut LabUiState,
    busy: bool,
    has_fresh_grade: bool,
    is_paste_ready: bool,
    top_space: bool,
    actions: &mut Vec<UiAction>,
) {
    if busy {
        let base = if state.busy_label.trim().is_empty() {
            "Working on your draft…".to_owned()
        } else {
            state.busy_label.clone()
        };
        let msg = if state.stream_chars > 0 {
            format!("{base} ({} chars)", state.stream_chars)
        } else {
            base
        };
        if top_space {
            ui.add_space(8.0);
        }
        Frame::default()
            .fill(blend(p.surface, p.accent, if p.dark { 0.10 } else { 0.06 }))
            .stroke(Stroke::new(1.0_f32, blend(p.line_soft(), p.accent, 0.50)))
            .corner_radius(CornerRadius::same(9))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.add(egui::Spinner::new().size(14.0).color(p.accent));
                    let max_w = (ui.available_width() - 80.0).max(120.0);
                    ui.allocate_ui_with_layout(
                        vec2(max_w, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_max_width(max_w);
                            ui.add(
                                egui::Label::new(RichText::new(msg).size(12.5).color(p.fg)).wrap(),
                            );
                        },
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::ghost_btn(ui, p, "Cancel", true).clicked() {
                            actions.push(UiAction::LabCancel);
                        }
                    });
                });
            });
        return;
    }

    if let Some(err) = state.error.as_deref().filter(|e| !e.trim().is_empty()) {
        if top_space {
            ui.add_space(8.0);
        }
        Frame::default()
            .fill(blend(p.surface, p.rec, if p.dark { 0.12 } else { 0.08 }))
            .stroke(Stroke::new(1.0_f32, blend(p.surface, p.rec, 0.55)))
            .corner_radius(CornerRadius::same(9))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(RichText::new(err).size(12.5).color(p.rec)).wrap());
            });
        return;
    }

    if !state.status_note.trim().is_empty() {
        let kind = if state.status_kind.trim().is_empty() {
            "applied"
        } else {
            state.status_kind.trim()
        };
        let is_applied = kind == "applied";
        let tone = if is_applied { p.green } else { p.amber };
        let show_view_recovery =
            !view.retained.is_empty() && (state.status_retained || !is_applied);
        if top_space {
            ui.add_space(8.0);
        }
        Frame::default()
            .fill(blend(p.surface, tone, if p.dark { 0.12 } else { 0.08 }))
            .stroke(Stroke::new(1.0_f32, blend(p.surface, tone, 0.55)))
            .corner_radius(CornerRadius::same(9))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                    ui.label(
                        RichText::new(&state.status_note)
                            .size(12.5)
                            .strong()
                            .color(tone),
                    );
                    if show_view_recovery {
                        let toggle_lbl = if state.show_recovery {
                            "Hide recovery"
                        } else {
                            "View recovery"
                        };
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::secondary_btn(ui, p, toggle_lbl, true).clicked() {
                                state.show_recovery = !state.show_recovery;
                            }
                        });
                    }
                });
            });
        return;
    }

    if !view.retained.is_empty() {
        let n = view.retained.len();
        let rec_msg = if n == 1 {
            "1 saved rewrite or recovery item available.".to_owned()
        } else {
            format!("{n} saved rewrites and recovery items available.")
        };
        let toggle_lbl = if state.show_recovery {
            "Hide recovery"
        } else {
            "View recovery"
        };
        if top_space {
            ui.add_space(8.0);
        }
        Frame::default()
            .fill(blend(p.surface, p.amber, if p.dark { 0.12 } else { 0.08 }))
            .stroke(Stroke::new(1.0_f32, blend(p.surface, p.amber, 0.55)))
            .corner_radius(CornerRadius::same(9))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                    ui.label(
                        RichText::new(rec_msg)
                            .size(12.5)
                            .strong()
                            .color(p.amber),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::secondary_btn(ui, p, toggle_lbl, true).clicked() {
                            state.show_recovery = !state.show_recovery;
                        }
                    });
                });
            });
        return;
    }

    if top_space && has_fresh_grade {
        render_resting_gap_summary(ui, p, state, is_paste_ready);
    }
}

fn render_resting_gap_summary(
    ui: &mut Ui,
    p: &Palette,
    state: &LabUiState,
    is_paste_ready: bool,
) {
    let gap_n = state.assessment.as_ref().map_or(0, |a| a.gaps.len());
    let gap_txt = if is_paste_ready {
        match gap_n {
            0 => "Ready to copy · no gaps found".to_owned(),
            1 => "Ready to copy · 1 optional polish suggestion".to_owned(),
            n => format!("Ready to copy · {n} optional polish suggestions"),
        }
    } else {
        match gap_n {
            0 => "Feedback ready · no gaps found".to_owned(),
            1 => "Feedback ready · 1 gap".to_owned(),
            n => format!("Feedback ready · {n} gaps"),
        }
    };
    ui.add_space(8.0);
    ui.label(RichText::new(gap_txt).size(12.5).color(p.muted));
}

fn render_annotations_margin(
    ui: &mut Ui,
    p: &Palette,
    state: &mut LabUiState,
    has_draft: bool,
    busy: bool,
    panel_w: f32,
    actions: &mut Vec<UiAction>,
) {
    let has_fresh_grade =
        state.assessment.as_ref().and_then(|a| a.score).is_some() && !state.assessment_stale;
    let is_paste_ready = is_paste_ready_assessment(state.assessment.as_ref());
    let is_optional_polish = is_paste_ready && !state.assessment_stale;
    let gaps: Vec<String> = state
        .assessment
        .as_ref()
        .map(|a| a.gaps.clone())
        .unwrap_or_default();
    let total_count = gaps.len() + state.custom_annotations.len();
    let show_stale_tag = state.assessment_stale && state.assessment.is_some();

    let inner_w = panel_w.max(160.0);
    ui.vertical(|ui| {
        ui.set_min_width(inner_w);
        ui.set_max_width(inner_w);

            let section_title = if is_optional_polish {
                "Optional polish"
            } else {
                "Annotations"
            };
            let count_tint = if is_optional_polish && state.selected_gaps.is_empty() && state.custom_annotations.is_empty() {
                None
            } else {
                Some(p.accent)
            };

            // Header: "Annotations" / "Optional polish" + count + stale tag + "Check" / "Re-check"
            let inline_stale_tag = show_stale_tag && inner_w >= 275.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(RichText::new(section_title).size(12.5).strong().color(p.fg));
                if total_count > 0 {
                    widgets::hoverable_badge(ui, p, &total_count.to_string(), count_tint)
                        .on_hover_text("Review annotations and pinned notes");
                }
                if inline_stale_tag {
                    widgets::badge(ui, p, "Outdated · edited", Some(p.amber));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let check_label = if state.assessment.is_some() {
                        "Re-check"
                    } else {
                        "Check"
                    };
                    if widgets::ghost_btn(ui, p, check_label, has_draft && !busy)
                        .on_hover_text("Check readiness and refresh review annotations")
                        .clicked()
                    {
                        actions.push(UiAction::LabScoreDraft);
                    }
                });
            });
            if show_stale_tag && !inline_stale_tag {
                ui.add_space(3.0);
                widgets::badge(ui, p, "Outdated · edited", Some(p.amber));
            }

            ui.add_space(6.0);
            let mut remove_custom: Option<usize> = None;

            if total_count == 0 {
                let empty_msg = if !has_draft {
                    "Write or dictate a draft to engineer or check readiness."
                } else if state.assessment.is_some() && !state.assessment_stale {
                    "No gaps flagged — ready to copy, or add a note below for Refine."
                } else {
                    "Click Check for review annotations, or add a note below for Engineer."
                };
                Frame::default()
                    .fill(p.bg)
                    .stroke(Stroke::new(1.0_f32, p.line_soft()))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(10, 9))
                    .show(ui, |ui| {
                        ui.set_width((inner_w - 20.0).max(120.0));
                        ui.add(
                            egui::Label::new(
                                RichText::new(empty_msg)
                                    .size(12.0)
                                    .line_height(Some(17.0))
                                    .color(p.muted),
                            )
                            .wrap(),
                        );
                    });
            } else {
                // Let annotation/optional-polish cards expand vertically with content inside the page's outer ScrollArea.
                render_annotation_cards_list(
                    ui,
                    p,
                    state,
                    &gaps,
                    inner_w,
                    is_optional_polish,
                    &mut remove_custom,
                );
            }

            if let Some(idx) = remove_custom {
                if idx < state.custom_annotations.len() {
                    state.custom_annotations.remove(idx);
                    state.expanded_annotations.clear();
                }
            }

            ui.add_space(8.0);
            let note_id = egui::Id::new(LAB_ANNOTATION_DRAFT_ID);
            let add_pressed = ui.memory(|m| m.has_focus(note_id))
                && ui.input_mut(|i| {
                    i.consume_key(egui::Modifiers::COMMAND, Key::Enter)
                        || i.consume_key(egui::Modifiers::CTRL, Key::Enter)
                });
            let _note_resp = ui.add(
                TextEdit::multiline(&mut state.annotation_draft)
                    .id(note_id)
                    .desired_rows(2)
                    .desired_width(f32::INFINITY)
                    .margin(Margin::symmetric(8, 6))
                    .hint_text("+ Add inline note or edit request…"),
            );

            ui.add_space(6.0);
            let draft_note = state.annotation_draft.trim().to_owned();
            if widgets::secondary_btn(ui, p, "+ Pin note", !draft_note.is_empty() && !busy)
                .on_hover_text("Add as a review note above (Ctrl+Enter)")
                .clicked()
                || (add_pressed && !draft_note.is_empty() && !busy)
            {
                state.custom_annotations.push(draft_note);
                state.annotation_draft.clear();
            }
            ui.add_space(4.0);
            let target_btn = if has_fresh_grade { "Refine" } else { "Engineer" };
            ui.label(
                RichText::new(format!("Checked items & typed notes apply on {target_btn}"))
                    .size(11.5)
                    .color(p.faint),
            );
    });
}

fn paint_card_chevron(painter: &egui::Painter, center: Pos2, expanded: bool, color: Color32) {
    let pts = if expanded {
        vec![
            pos2(center.x - 4.0, center.y - 2.0),
            pos2(center.x + 4.0, center.y - 2.0),
            pos2(center.x, center.y + 3.0),
        ]
    } else {
        vec![
            pos2(center.x - 2.5, center.y - 4.0),
            pos2(center.x + 3.0, center.y),
            pos2(center.x - 2.5, center.y + 4.0),
        ]
    };
    painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
}

pub(crate) fn unchecked_checkbox_border_color(p: &Palette) -> Color32 {
    blend(p.line, p.fg, 0.38)
}

fn render_annotation_cards_list(
    ui: &mut Ui,
    p: &Palette,
    state: &mut LabUiState,
    gaps: &[String],
    inner_w: f32,
    is_optional_polish: bool,
    remove_custom: &mut Option<usize>,
) {
    ui.spacing_mut().item_spacing.y = 6.0;
    let active_col = if is_optional_polish { p.accent } else { p.amber };
    let unchecked_cb_stroke = unchecked_checkbox_border_color(p);

    for (idx, gap) in gaps.iter().enumerate() {
        let included = state.selected_gaps.contains(&idx);
        let expanded = state.expanded_annotations.contains(&idx);
        let card_tint = if included {
            blend(p.surface, active_col, if p.dark { 0.10 } else { 0.06 })
        } else {
            p.bg
        };
        let border_col = if included {
            blend(p.line_soft(), active_col, 0.55)
        } else {
            p.line_soft()
        };

        let mut toggle_expand = false;
        let mut cb_hit_out = Rect::NOTHING;
        let mut body_hit_out = Rect::NOTHING;

        let card = Frame::default()
            .fill(card_tint)
            .stroke(Stroke::new(1.0_f32, border_col))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(8, 6))
            .show(ui, |ui| {
                let cw = (inner_w - 18.0).max(120.0);
                ui.set_min_width(cw);
                ui.set_max_width(cw);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;

                    // >= 28x28px interactive checkbox hit target with 16x16px visual box centered inside
                    let (cb_hit_rect, cb_resp) =
                        ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
                    cb_hit_out = cb_hit_rect;
                    cb_resp.widget_info(|| {
                        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, included, gap)
                    });
                    let box_rect = Rect::from_center_size(cb_hit_rect.center(), vec2(16.0, 16.0));
                    let cb_fill = if included {
                        active_col
                    } else if cb_resp.hovered() {
                        blend(p.surface2, p.accent, 0.14)
                    } else {
                        p.surface2
                    };
                    let cb_stroke = if included {
                        active_col
                    } else if cb_resp.hovered() {
                        p.accent
                    } else {
                        unchecked_cb_stroke
                    };
                    ui.painter()
                        .rect_filled(box_rect, CornerRadius::same(4), cb_fill);
                    ui.painter().rect_stroke(
                        box_rect,
                        CornerRadius::same(4),
                        Stroke::new(1.25_f32, cb_stroke),
                        StrokeKind::Inside,
                    );
                    if cb_resp.has_focus() {
                        ui.painter().rect_stroke(
                            box_rect.expand(3.0),
                            CornerRadius::same(6),
                            Stroke::new(2.0_f32, p.accent),
                            StrokeKind::Outside,
                        );
                    }
                    if included {
                        ui.painter().line_segment(
                            [
                                pos2(box_rect.left() + 3.8, box_rect.center().y + 0.4),
                                pos2(box_rect.center().x - 0.5, box_rect.bottom() - 3.8),
                            ],
                            Stroke::new(1.8_f32, p.accent_fg),
                        );
                        ui.painter().line_segment(
                            [
                                pos2(box_rect.center().x - 0.5, box_rect.bottom() - 3.8),
                                pos2(box_rect.right() - 3.2, box_rect.top() + 3.8),
                            ],
                            Stroke::new(1.8_f32, p.accent_fg),
                        );
                    }
                    if cb_resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(if included {
                            "Included in Engineer / Refine (click to exclude)"
                        } else {
                            "Excluded from Engineer / Refine (click to include)"
                        })
                        .clicked()
                    {
                        if included {
                            state.selected_gaps.remove(&idx);
                        } else {
                            state.selected_gaps.insert(idx);
                        }
                    }

                    // Full-width 2-line wrapped body + right-aligned chevron when expandable
                    let body_total_w = (cw - 28.0 - 6.0).max(72.0);
                    let clean_gap = gap.split_whitespace().collect::<Vec<_>>().join(" ");
                    let text_col = if included { p.fg } else { p.muted };
                    let text_fmt = egui::TextFormat {
                        font_id: FontId::proportional(12.0),
                        line_height: Some(17.0),
                        color: text_col,
                        ..Default::default()
                    };

                    let probe_w = (body_total_w - 14.0).max(56.0);
                    let is_expandable = ui.fonts(|f| {
                        let mut probe_job =
                            egui::text::LayoutJob::single_section(clean_gap.clone(), text_fmt.clone());
                        probe_job.wrap = egui::text::TextWrapping {
                            max_width: probe_w,
                            max_rows: usize::MAX,
                            break_anywhere: false,
                            overflow_character: None,
                        };
                        f.layout_job(probe_job).rows.len() > 2
                    });

                    let text_w = if is_expandable { probe_w } else { body_total_w };
                    let galley = ui.fonts(|f| {
                        let mut job = egui::text::LayoutJob::single_section(clean_gap.clone(), text_fmt);
                        job.wrap = egui::text::TextWrapping {
                            max_width: text_w,
                            max_rows: if expanded { usize::MAX } else { 2 },
                            break_anywhere: false,
                            overflow_character: Some('…'),
                        };
                        f.layout_job(job)
                    });

                    let body_h = (galley.size().y + 4.0).max(28.0);
                    let (body_rect, body_resp) =
                        ui.allocate_exact_size(vec2(body_total_w, body_h), Sense::click());
                    body_hit_out = body_rect;
                    body_resp.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &clean_gap)
                    });
                    let text_y = if galley.rows.len() <= 1 {
                        body_rect.center().y - galley.size().y * 0.5
                    } else {
                        body_rect.top() + 2.0
                    };
                    ui.painter()
                        .galley(pos2(body_rect.left(), text_y), galley, text_col);

                    if is_expandable {
                        let chev_col = if body_resp.hovered() || body_resp.has_focus() {
                            p.accent
                        } else {
                            p.muted
                        };
                        paint_card_chevron(
                            ui.painter(),
                            pos2(body_rect.right() - 5.0, body_rect.top() + 14.0),
                            expanded,
                            chev_col,
                        );
                    }
                    if body_resp.has_focus() {
                        ui.painter().rect_stroke(
                            body_rect.expand(2.0),
                            CornerRadius::same(5),
                            Stroke::new(2.0_f32, p.accent),
                            StrokeKind::Outside,
                        );
                    }

                    let body_resp = if is_expandable || expanded {
                        body_resp.on_hover_cursor(egui::CursorIcon::PointingHand)
                    } else {
                        body_resp
                    };
                    if is_expandable && !expanded {
                        body_resp.clone().on_hover_ui(|ui| {
                            ui.set_max_width(320.0);
                            ui.label(
                                RichText::new(if is_optional_polish {
                                    "Optional polish (click card to expand)"
                                } else {
                                    "Review annotation (click card to expand)"
                                })
                                .size(11.0)
                                .strong()
                                .color(active_col),
                            );
                            ui.add_space(3.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(gap)
                                        .size(12.5)
                                        .line_height(Some(17.5))
                                        .color(p.fg),
                                )
                                .wrap(),
                            );
                        });
                    }
                    if body_resp.clicked() && (is_expandable || expanded) {
                        toggle_expand = true;
                    }
                });
            });

        // Clicking anywhere on the outer card padding (outside the checkbox) also toggles expand.
        let card_rect = card.response.rect;
        let pad_clicked = ui.input(|i| {
            i.pointer.primary_clicked()
                && i.pointer.interact_pos().is_some_and(|pos| {
                    card_rect.contains(pos)
                        && !cb_hit_out.contains(pos)
                        && !body_hit_out.contains(pos)
                })
        });
        if toggle_expand || pad_clicked {
            if expanded {
                state.expanded_annotations.remove(&idx);
            } else {
                state.expanded_annotations.insert(idx);
            }
        }
    }

    for (c_idx, note) in state.custom_annotations.iter().enumerate() {
        let key = 10_000 + c_idx;
        let expanded = state.expanded_annotations.contains(&key);
        let mut toggle_expand = false;
        let mut del_hit_out = Rect::NOTHING;
        let mut body_hit_out = Rect::NOTHING;

        let card = Frame::default()
            .fill(blend(p.surface, p.accent, if p.dark { 0.12 } else { 0.08 }))
            .stroke(Stroke::new(1.0_f32, blend(p.line_soft(), p.accent, 0.55)))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(8, 6))
            .show(ui, |ui| {
                let cw = (inner_w - 18.0).max(120.0);
                ui.set_min_width(cw);
                ui.set_max_width(cw);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let body_total_w = (cw - 26.0 - 6.0).max(72.0);
                    let clean_note = format!(
                        "Note: {}",
                        note.split_whitespace().collect::<Vec<_>>().join(" ")
                    );
                    let text_fmt = egui::TextFormat {
                        font_id: FontId::proportional(12.0),
                        line_height: Some(17.0),
                        color: p.fg,
                        ..Default::default()
                    };
                    let probe_w = (body_total_w - 14.0).max(56.0);
                    let is_expandable = ui.fonts(|f| {
                        let mut probe_job = egui::text::LayoutJob::single_section(
                            clean_note.clone(),
                            text_fmt.clone(),
                        );
                        probe_job.wrap = egui::text::TextWrapping {
                            max_width: probe_w,
                            max_rows: usize::MAX,
                            break_anywhere: false,
                            overflow_character: None,
                        };
                        f.layout_job(probe_job).rows.len() > 2
                    });
                    let text_w = if is_expandable { probe_w } else { body_total_w };
                    let galley = ui.fonts(|f| {
                        let mut job =
                            egui::text::LayoutJob::single_section(clean_note.clone(), text_fmt);
                        job.wrap = egui::text::TextWrapping {
                            max_width: text_w,
                            max_rows: if expanded { usize::MAX } else { 2 },
                            break_anywhere: false,
                            overflow_character: Some('…'),
                        };
                        f.layout_job(job)
                    });

                    let body_h = (galley.size().y + 4.0).max(26.0);
                    let (body_rect, body_resp) =
                        ui.allocate_exact_size(vec2(body_total_w, body_h), Sense::click());
                    body_hit_out = body_rect;
                    body_resp.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &clean_note)
                    });
                    let text_y = if galley.rows.len() <= 1 {
                        body_rect.center().y - galley.size().y * 0.5
                    } else {
                        body_rect.top() + 2.0
                    };
                    ui.painter()
                        .galley(pos2(body_rect.left(), text_y), galley, p.fg);
                    if is_expandable {
                        let chev_col = if body_resp.hovered() || body_resp.has_focus() {
                            p.accent
                        } else {
                            p.muted
                        };
                        paint_card_chevron(
                            ui.painter(),
                            pos2(body_rect.right() - 5.0, body_rect.top() + 13.0),
                            expanded,
                            chev_col,
                        );
                    }
                    if body_resp.has_focus() {
                        ui.painter().rect_stroke(
                            body_rect.expand(2.0),
                            CornerRadius::same(5),
                            Stroke::new(2.0_f32, p.accent),
                            StrokeKind::Outside,
                        );
                    }
                    if body_resp.clicked() && (is_expandable || expanded) {
                        toggle_expand = true;
                    }

                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        let del_btn = egui::Button::new(
                            RichText::new("×").size(14.0).color(p.muted),
                        )
                        .fill(Color32::TRANSPARENT)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(6))
                        .min_size(vec2(26.0, 26.0));
                        let del_resp = ui
                            .add(del_btn)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Remove note");
                        del_hit_out = del_resp.rect;
                        if del_resp.clicked() {
                            *remove_custom = Some(c_idx);
                        }
                    });
                });
            });

        let card_rect = card.response.rect;
        let pad_clicked = ui.input(|i| {
            i.pointer.primary_clicked()
                && i.pointer.interact_pos().is_some_and(|pos| {
                    card_rect.contains(pos)
                        && !del_hit_out.contains(pos)
                        && !body_hit_out.contains(pos)
                })
        });
        if toggle_expand || pad_clicked {
            if expanded {
                state.expanded_annotations.remove(&key);
            } else {
                state.expanded_annotations.insert(key);
            }
        }
    }
}

fn render_archived_panel(
    ui: &mut Ui,
    p: &Palette,
    state: &mut LabUiState,
    busy: bool,
    actions: &mut Vec<UiAction>,
) {
    if !state
        .archived
        .iter()
        .any(|item| item.id == state.selected_archived)
    {
        state.selected_archived = state
            .archived
            .first()
            .map(|item| item.id.clone())
            .unwrap_or_default();
    }
    let count_badge = format!("{} saved", state.archived.len());
    widgets::frame_titled(ui, p, "Archived drafts", Some(&count_badge), true, |ui| {
        let selected_item = state
            .archived
            .iter()
            .find(|item| item.id == state.selected_archived)
            .cloned();
        let selected_label = selected_item
            .as_ref()
            .map(|item| item.label.as_str())
            .unwrap_or("Select archived draft");
        let selected_text = selected_item
            .as_ref()
            .map(|item| item.text.trim())
            .unwrap_or("");

        ui.horizontal_wrapped(|ui| {
            let combo_w = if ui.available_width() < 460.0 {
                ui.available_width().clamp(150.0, 420.0)
            } else {
                (ui.available_width() - 265.0).clamp(150.0, 340.0)
            };
            ComboBox::from_id_salt("lab_archived_drafts")
                .width(combo_w)
                .truncate()
                .selected_text(selected_label)
                .show_ui(ui, |ui| {
                    for item in &state.archived {
                        ui.selectable_value(
                            &mut state.selected_archived,
                            item.id.clone(),
                            &item.label,
                        );
                    }
                });

            let has_sel = !state.selected_archived.is_empty();
            if widgets::ghost_btn(ui, p, "Copy", has_sel && !selected_text.is_empty()).clicked() {
                actions.push(UiAction::CopyText(
                    selected_item.as_ref().map(|i| i.text.clone()).unwrap_or_default(),
                    "Copied archived draft",
                ));
            }
            if widgets::secondary_btn(ui, p, "Restore", has_sel && !busy).clicked() {
                state.show_archived = false;
                actions.push(UiAction::LabRestoreArchived(
                    state.selected_archived.clone(),
                ));
            }
            if widgets::danger_btn(ui, p, "Delete", has_sel && !busy).clicked() {
                actions.push(UiAction::LabDeleteArchived(
                    state.selected_archived.clone(),
                ));
            }
            if ui.available_width() >= 70.0 {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if widgets::ghost_btn(ui, p, "Close", true).clicked() {
                        state.show_archived = false;
                    }
                });
            } else if widgets::ghost_btn(ui, p, "Close", true).clicked() {
                state.show_archived = false;
            }
        });

        if !selected_text.is_empty() {
            ui.add_space(8.0);
            Frame::default()
                .fill(p.bg)
                .stroke(Stroke::new(1.0_f32, p.line_soft()))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(10, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ScrollArea::vertical()
                        .id_salt("lab_archived_preview_scroll")
                        .max_height(130.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(selected_text)
                                        .size(12.5)
                                        .line_height(Some(18.0))
                                        .color(p.muted),
                                )
                                .wrap()
                                .selectable(true),
                            );
                        });
                });
        }
    });
}

fn render_lab_recovery_panel(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    state: &mut LabUiState,
    actions: &mut Vec<UiAction>,
) {
    let count_badge = format!("{} saved", view.retained.len());
    widgets::frame_titled(ui, p, "Recovery", Some(&count_badge), false, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Saved rewrites and unapplied text you can copy or dismiss.")
                    .size(12.0)
                    .color(p.muted),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::ghost_btn(ui, p, "Close", true).clicked() {
                    state.show_recovery = false;
                }
            });
        });
        ui.add_space(8.0);
        ui.spacing_mut().item_spacing.y = 8.0;
        for (idx, (text, reason)) in view.retained.iter().enumerate() {
            Frame::default()
                .fill(blend(p.surface, p.amber, if p.dark { 0.09 } else { 0.06 }))
                .stroke(Stroke::new(1.0_f32, blend(p.line_soft(), p.amber, 0.50)))
                .corner_radius(CornerRadius::same(9))
                .inner_margin(Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let heading = if reason.trim().is_empty() {
                        "Saved recovery text".to_owned()
                    } else {
                        reason.trim().to_owned()
                    };
                    ui.add(
                        egui::Label::new(
                            RichText::new(heading).size(12.5).strong().color(p.amber),
                        )
                        .wrap(),
                    );
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(RichText::new(text).size(13.0).color(p.fg)).wrap(),
                    );
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if widgets::secondary_btn(ui, p, "Copy", true).clicked() {
                            actions.push(UiAction::CopyText(
                                text.clone(),
                                "Copied recovery draft",
                            ));
                        }
                        if widgets::ghost_btn(ui, p, "Dismiss", true).clicked() {
                            actions.push(UiAction::DismissRetained(idx));
                        }
                    });
                });
        }
    });
}

pub(crate) fn fmt_half(v: f32) -> String {
    let snapped = (v * 2.0).round() / 2.0;
    if (snapped - snapped.round()).abs() < 0.05 {
        format!("{:.0}", snapped.round())
    } else {
        format!("{snapped:.1}")
    }
}

fn readiness_badge(
    p: &Palette,
    assess: Option<&LabAssessmentView>,
    stale: bool,
) -> (String, Option<Color32>) {
    if stale {
        if let Some(last) = assess
            .and_then(|a| a.score)
            .or_else(|| assess.and_then(|a| a.prev_score))
        {
            return (format!("Edited · last {}/10", fmt_half(last)), None);
        }
        return ("Not checked".to_owned(), None);
    }
    let Some(a) = assess else {
        return ("Not checked".to_owned(), None);
    };
    let Some(score) = a.score else {
        return ("Not checked".to_owned(), None);
    };
    let s = fmt_half(score);
    if is_paste_ready_assessment(Some(a)) {
        (format!("Paste ready · {s}/10"), Some(p.green))
    } else if score >= 6.0 {
        (format!("Keep refining · {s}/10"), Some(p.amber))
    } else {
        (format!("Needs detail · {s}/10"), Some(p.rec))
    }
}

fn score_tier_color(p: &Palette, score: f32) -> Color32 {
    if score >= 8.5 {
        p.green
    } else if score >= 6.0 {
        p.amber
    } else {
        p.rec
    }
}

fn criterion_tier_color(p: &Palette, value: f32) -> Color32 {
    if value >= 4.0 {
        p.green
    } else if value >= 3.0 {
        p.amber
    } else {
        p.rec
    }
}

fn score_delta_display(p: &Palette, score: f32, prev: f32, compact: bool) -> (String, Color32) {
    let delta = ((score - prev) * 2.0).round() / 2.0;
    let noun = if compact { "prev" } else { "previous" };
    let prev_s = fmt_half(prev);
    if delta > 0.05 {
        (format!("+{} vs {noun} ({prev_s}/10)", fmt_half(delta)), p.green)
    } else if delta < -0.05 {
        (format!("{} vs {noun} ({prev_s}/10)", fmt_half(delta)), p.rec)
    } else {
        (format!("unchanged ({prev_s}/10)"), p.muted)
    }
}

const DEFAULT_CRITERIA_LABELS: [&str; 6] = [
    "Clarity",
    "Constraints",
    "Context",
    "Format",
    "Success criteria",
    "Task",
];

fn criterion_display_label(raw: &str) -> String {
    let normalized = raw.trim().replace('_', " ");
    let mut chars = normalized.chars();
    match chars.next() {
        Some(first) => {
            let mut out = String::with_capacity(normalized.len());
            out.extend(first.to_uppercase());
            for ch in chars {
                out.extend(ch.to_lowercase());
            }
            out
        }
        None => String::new(),
    }
}

fn tooltip_border(p: &Palette) -> Color32 {
    blend(p.surface2, p.line, if p.dark { 0.38 } else { 0.55 })
}

fn tooltip_border_outer(p: &Palette) -> Color32 {
    blend(p.surface2, p.line, if p.dark { 0.85 } else { 0.90 })
}

fn compute_tooltip_pos(anchor: Rect, est_size: Vec2, bounds: Rect) -> Pos2 {
    let mut pos = pos2(anchor.left(), anchor.bottom() + 6.0);
    if pos.x + est_size.x > bounds.right() {
        pos.x = (bounds.right() - est_size.x).max(bounds.left());
    }
    if pos.x < bounds.left() {
        pos.x = bounds.left();
    }
    if pos.y + est_size.y > bounds.bottom() {
        let above_y = anchor.top() - 6.0 - est_size.y;
        if above_y >= bounds.top() {
            pos.y = above_y;
        } else {
            pos.y = (bounds.bottom() - est_size.y).max(bounds.top());
        }
    }
    if pos.y < bounds.top() {
        pos.y = bounds.top();
    }
    pos
}

#[allow(clippy::too_many_arguments)]
fn show_instant_score_tooltip(
    ui: &Ui,
    resp: &Response,
    p: &Palette,
    assess: Option<&LabAssessmentView>,
    stale: bool,
    pinned: &mut bool,
    toggled_this_frame: bool,
    force_open: bool,
) {
    let visible = resp.hovered() || resp.has_focus() || *pinned || force_open;
    if !visible || resp.rect.width() <= 0.0 || resp.rect.height() <= 0.0 {
        return;
    }
    let ctx = ui.ctx();
    let area_id = resp.id.with("score_tooltip_area");
    let size_id = area_id.with("last_size");
    let screen = ctx.screen_rect();
    let bounds = screen.shrink(12.0);
    let max_tooltip_w = 344.0_f32.min((screen.width() - 32.0).max(240.0));
    let est_size = ctx
        .data(|d| d.get_temp::<Vec2>(size_id))
        .unwrap_or_else(|| vec2(max_tooltip_w + 26.0, 260.0));
    let pos = compute_tooltip_pos(resp.rect, est_size, bounds);

    let area_resp = egui::Area::new(area_id)
        .order(egui::Order::Tooltip)
        .interactable(*pinned)
        .fixed_pos(pos)
        .constrain_to(bounds)
        .show(ctx, |ui| {
            Frame::default()
                .fill(p.surface2)
                .stroke(Stroke::new(1.0_f32, tooltip_border_outer(p)))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(12))
                .shadow(egui::epaint::Shadow {
                    offset: [0, 10],
                    blur: 28,
                    spread: 0,
                    color: Color32::from_black_alpha(if p.dark { 145 } else { 48 }),
                })
                .show(ui, |ui| {
                    render_score_breakdown_tooltip(ui, p, assess, stale);
                });
        });

    let actual_size = area_resp.response.rect.size();
    if actual_size.x > 0.0 && actual_size.y > 0.0 {
        let prev = ctx.data(|d| d.get_temp::<Vec2>(size_id));
        if prev.is_none_or(|p_sz| (p_sz - actual_size).length_sq() > 1.0) {
            ctx.data_mut(|d| d.insert_temp(size_id, actual_size));
            ctx.request_repaint();
        }
    }

    if *pinned && !toggled_this_frame {
        let clicked_outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer.interact_pos().is_some_and(|click_pos| {
                    !area_resp.response.rect.contains(click_pos)
                        && !resp.rect.expand(4.0).contains(click_pos)
                })
        });
        if clicked_outside {
            *pinned = false;
        }
    }
}

fn render_tooltip_divider(ui: &mut Ui, p: &Palette, width: f32) -> Rect {
    let (r, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
    ui.painter()
        .line_segment([r.left_center(), r.right_center()], Stroke::new(1.0_f32, tooltip_border(p)));
    r
}

fn render_tooltip_banner(
    ui: &mut Ui,
    p: &Palette,
    outer_w: f32,
    add_contents: impl FnOnce(&mut Ui),
) -> Rect {
    // egui Frame layout width = inner_w + margin (20px) + stroke (2px for 1px stroke).
    let inner_w = (outer_w - 22.0).max(160.0);
    let row_h = 20.0_f32;
    Frame::default()
        .fill(p.bg)
        .stroke(Stroke::new(1.0_f32, tooltip_border(p)))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_min_width(inner_w);
            ui.set_max_width(inner_w);
            ui.allocate_ui_with_layout(
                vec2(inner_w, row_h),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_min_height(row_h);
                    ui.set_max_height(row_h);
                    ui.spacing_mut().item_spacing.x = 5.0;
                    add_contents(ui);
                },
            );
        })
        .response
        .rect
}

struct PipTileGeometry {
    tile_rect: Rect,
    label_rect: Rect,
    name_rect: Rect,
    val_rect: Rect,
    pip_rect: Rect,
}

fn render_pip_tile(
    ui: &mut Ui,
    p: &Palette,
    outer_w: f32,
    name: &str,
    value: Option<f32>,
    highlight_weak: bool,
) -> PipTileGeometry {
    let (val_text, val_color, tier_opt, is_weak) = match value {
        Some(v) => {
            let clamped = v.clamp(0.0, 5.0);
            let tier = criterion_tier_color(p, clamped);
            (
                format!("{}/5", fmt_half(clamped)),
                tier,
                Some(tier),
                highlight_weak && clamped < 4.0,
            )
        }
        None => ("--/5".to_owned(), p.muted, None, false),
    };
    let base_border = tooltip_border(p);
    let fill = match (is_weak, tier_opt) {
        (true, Some(tier)) => blend(p.surface, tier, if p.dark { 0.14 } else { 0.09 }),
        _ => p.surface,
    };
    let stroke_col = match (is_weak, tier_opt) {
        (true, Some(tier)) => blend(base_border, tier, if p.dark { 0.55 } else { 0.65 }),
        _ => base_border,
    };
    let empty_pip_stroke = blend(p.surface2, p.line, if p.dark { 0.30 } else { 0.45 });
    // egui Frame layout width = inner_w + margin (16px) + stroke (2px for 1px stroke).
    let inner_w = (outer_w - 18.0).max(80.0);
    let display_name = criterion_display_label(name);

    let frame_resp = Frame::default()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, stroke_col))
        .corner_radius(CornerRadius::same(7))
        .inner_margin(Margin::symmetric(8, 7))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_min_width(inner_w);
                ui.set_max_width(inner_w);
                ui.spacing_mut().item_spacing.y = 0.0;

                let label_font = FontId::proportional(11.5);
                let val_font = FontId::monospace(11.5);
                let label_col = if value.is_some() { p.fg } else { p.muted };

                let val_galley =
                    ui.painter()
                        .layout_no_wrap(val_text.clone(), val_font.clone(), val_color);
                let label_h = ui.fonts(|f| f.row_height(&label_font));
                let row_h = label_h.max(val_galley.size().y).max(16.0);
                let (header_rect, _) =
                    ui.allocate_exact_size(vec2(inner_w, row_h), Sense::hover());

                let name_max_w = (inner_w - val_galley.size().x - 6.0).max(24.0);
                let name_galley = widgets::layout_clipped_legend(
                    ui.painter(),
                    &display_name,
                    label_font,
                    label_col,
                    name_max_w,
                );
                let name_pos = pos2(
                    header_rect.left(),
                    header_rect.center().y - name_galley.size().y * 0.5,
                );
                let val_pos = pos2(
                    header_rect.right() - val_galley.size().x,
                    header_rect.center().y - val_galley.size().y * 0.5,
                );
                let name_rect = Rect::from_min_size(name_pos, name_galley.size());
                let val_rect = Rect::from_min_size(val_pos, val_galley.size());

                let painter = ui.painter();
                painter.galley(name_pos, name_galley, label_col);
                painter.galley(val_pos, val_galley, val_color);

                ui.add_space(5.0);
                let pip_area_w = inner_w;
                let pip_h = 6.0_f32;
                let (pips_rect, _) =
                    ui.allocate_exact_size(vec2(pip_area_w, pip_h), Sense::hover());
                let painter = ui.painter();
                let pip_gap = 3.5_f32;
                let pip_w = ((pip_area_w - pip_gap * 4.0) / 5.0).max(4.0);
                let filled_val = value.map_or(0.0, |v| v.clamp(0.0, 5.0));
                for i in 0..5u32 {
                    let r = Rect::from_min_size(
                        pos2(
                            pips_rect.left() + i as f32 * (pip_w + pip_gap),
                            pips_rect.top(),
                        ),
                        vec2(pip_w, pip_h),
                    );
                    let threshold = i as f32;
                    if filled_val >= threshold + 0.75 {
                        painter.rect_filled(r, CornerRadius::same(2), val_color);
                    } else if filled_val >= threshold + 0.25 {
                        painter.rect_filled(r, CornerRadius::same(2), p.surface2);
                        let half_r = Rect::from_min_size(r.min, vec2(r.width() * 0.5, r.height()));
                        painter.rect_filled(half_r, CornerRadius::same(2), val_color);
                        painter.rect_stroke(
                            r,
                            CornerRadius::same(2),
                            Stroke::new(1.0_f32, empty_pip_stroke),
                            StrokeKind::Inside,
                        );
                    } else {
                        painter.rect_filled(r, CornerRadius::same(2), p.surface2);
                        painter.rect_stroke(
                            r,
                            CornerRadius::same(2),
                            Stroke::new(1.0_f32, empty_pip_stroke),
                            StrokeKind::Inside,
                        );
                    }
                }
                (header_rect, name_rect, val_rect, pips_rect)
            })
            .inner
        });
    let (label_rect, name_rect, val_rect, pip_rect) = frame_resp.inner;
    PipTileGeometry {
        tile_rect: frame_resp.response.rect,
        label_rect,
        name_rect,
        val_rect,
        pip_rect,
    }
}

fn render_tooltip_callout(
    ui: &mut Ui,
    p: &Palette,
    outer_w: f32,
    prefix: Option<&str>,
    text: &str,
    glyph: &str,
) -> Rect {
    // egui Frame layout width = inner_w + margin (16px) + stroke (2px for 1px stroke).
    let inner_w = (outer_w - 18.0).max(120.0);
    Frame::default()
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, tooltip_border(p)))
        .corner_radius(CornerRadius::same(7))
        .inner_margin(Margin::symmetric(8, 7))
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_min_width(inner_w);
                ui.set_max_width(inner_w);
                ui.horizontal_top(|ui| {
                    ui.set_min_width(inner_w);
                    ui.set_max_width(inner_w);
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(RichText::new(glyph).size(12.0).strong().color(p.accent));
                    let body_w = ui.available_width().max(80.0);
                    ui.allocate_ui_with_layout(
                        vec2(body_w, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_max_width(body_w);
                            let mut job = egui::text::LayoutJob::default();
                            if let Some(lbl) = prefix {
                                job.append(
                                    lbl,
                                    0.0,
                                    egui::TextFormat {
                                        font_id: FontId::new(11.5, FontFamily::Name("semibold".into())),
                                        color: p.muted,
                                        ..Default::default()
                                    },
                                );
                            }
                            job.append(
                                text,
                                0.0,
                                egui::TextFormat {
                                    font_id: FontId::proportional(11.5),
                                    color: p.fg,
                                    ..Default::default()
                                },
                            );
                            ui.add(egui::Label::new(job).wrap());
                        },
                    );
                });
            });
        })
        .response
        .rect
}

#[cfg_attr(not(test), allow(dead_code))]
#[derive(Debug)]
struct TooltipGeometry {
    equation_rect: Rect,
    tile_rects: Vec<Rect>,
    label_rects: Vec<Rect>,
    name_rects: Vec<Rect>,
    val_rects: Vec<Rect>,
    pip_rects: Vec<Rect>,
    callout_rect: Option<Rect>,
    divider_rect: Rect,
    footer_rect: Rect,
}

/// Concept 01 hover breakdown: Equation banner (`avg X.X/5 × 2 = Y/10`) + 2×3 discrete
/// pip matrix + top gap + check footer, with clean stale / unscored fallbacks.
fn render_score_breakdown_tooltip(
    ui: &mut Ui,
    p: &Palette,
    assess: Option<&LabAssessmentView>,
    stale: bool,
) {
    let _ = render_score_breakdown_tooltip_inner(ui, p, assess, stale);
}

fn render_score_breakdown_tooltip_inner(
    ui: &mut Ui,
    p: &Palette,
    assess: Option<&LabAssessmentView>,
    stale: bool,
) -> TooltipGeometry {
    let max_tooltip_w = 344.0_f32.min((ui.ctx().screen_rect().width() - 32.0).max(240.0));
    let cols = if max_tooltip_w >= 290.0 { 2 } else { 1 };
    let gap_x = 6.0_f32;
    let tile_w = ((max_tooltip_w - gap_x * (cols - 1) as f32) / cols as f32).floor();
    let tooltip_w = tile_w * cols as f32 + gap_x * (cols - 1) as f32;

    ui.set_min_width(tooltip_w);
    ui.set_max_width(tooltip_w);
    ui.spacing_mut().item_spacing.y = 7.0;
    ui.spacing_mut().interact_size.y = 0.0;

    let mut tile_rects = Vec::new();
    let mut label_rects = Vec::new();
    let mut name_rects = Vec::new();
    let mut val_rects = Vec::new();
    let mut pip_rects = Vec::new();

    let scored_with_criteria = if !stale {
        assess.and_then(|a| a.score.filter(|_| !a.criteria.is_empty()).map(|s| (a, s)))
    } else {
        None
    };

    if let Some((a, score)) = scored_with_criteria {
        let sum: f32 = a.criteria.iter().map(|(_, v)| (*v).clamp(0.0, 5.0)).sum();
        let avg = sum / a.criteria.len() as f32;
        let op = if (avg * 2.0 - score).abs() <= 0.25 {
            "="
        } else {
            "≈"
        };
        let score_col = score_tier_color(p, score);

        let equation_rect = render_tooltip_banner(ui, p, tooltip_w, |ui| {
            ui.label(
                RichText::new(format!("avg {avg:.1}/5"))
                    .font(FontId::monospace(11.5))
                    .strong()
                    .color(p.fg),
            );
            ui.label(
                RichText::new(format!("× 2 {op}"))
                    .font(FontId::monospace(11.5))
                    .color(p.faint),
            );
            widgets::badge(ui, p, &format!("{}/10", fmt_half(score)), Some(score_col));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.set_min_height(20.0);
                if let Some(prev) = a.prev_score {
                    let (delta_str, delta_col) = score_delta_display(p, score, prev, true);
                    ui.label(RichText::new(delta_str).size(11.0).strong().color(delta_col));
                } else {
                    ui.label(
                        RichText::new(format!("{} criteria · 1–5", a.criteria.len()))
                            .size(11.0)
                            .color(p.faint),
                    );
                }
            });
        });

        let min_val = a
            .criteria
            .iter()
            .map(|(_, v)| (*v).clamp(0.0, 5.0))
            .fold(5.0_f32, f32::min);
        for chunk in a.criteria.chunks(cols) {
            ui.horizontal_top(|ui| {
                ui.set_min_width(tooltip_w);
                ui.set_max_width(tooltip_w);
                ui.spacing_mut().item_spacing.x = gap_x;
                for (name, val) in chunk {
                    let clamped = (*val).clamp(0.0, 5.0);
                    let geom = render_pip_tile(
                        ui,
                        p,
                        tile_w,
                        name,
                        Some(clamped),
                        (clamped - min_val).abs() < 0.05 && clamped < 4.5,
                    );
                    tile_rects.push(geom.tile_rect);
                    label_rects.push(geom.label_rect);
                    name_rects.push(geom.name_rect);
                    val_rects.push(geom.val_rect);
                    pip_rects.push(geom.pip_rect);
                }
            });
        }

        let callout_rect = a
            .gaps
            .first()
            .map(|first_gap| render_tooltip_callout(ui, p, tooltip_w, Some("Top gap: "), first_gap, "•"));

        let divider_rect = render_tooltip_divider(ui, p, tooltip_w);
        let footer_rect = ui
            .horizontal(|ui| {
                ui.set_min_width(tooltip_w);
                ui.set_max_width(tooltip_w);
                let left = if !a.by.trim().is_empty() {
                    format!("Checked by {}", a.by.trim())
                } else {
                    format!("{} criteria (1–5) × 2", a.criteria.len())
                };
                ui.label(RichText::new(left).size(11.0).color(p.faint));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (right, right_col) = match a.gaps.len() {
                        0 => ("No gaps flagged".to_owned(), p.green),
                        1 => ("1 gap".to_owned(), p.faint),
                        n => (format!("{n} gaps total"), p.faint),
                    };
                    ui.label(RichText::new(right).size(11.0).color(right_col));
                });
            })
            .response
            .rect;

        return TooltipGeometry {
            equation_rect,
            tile_rects,
            label_rects,
            name_rects,
            val_rects,
            pip_rects,
            callout_rect,
            divider_rect,
            footer_rect,
        };
    }

    // Scored without per-criterion breakdown (legacy/partial assessment)
    if !stale {
        if let Some(a) = assess {
            if let Some(score) = a.score {
                let score_col = score_tier_color(p, score);
                let equation_rect = render_tooltip_banner(ui, p, tooltip_w, |ui| {
                    widgets::badge(ui, p, &format!("Score {}/10", fmt_half(score)), Some(score_col));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.set_min_height(20.0);
                        if let Some(prev) = a.prev_score {
                            let (delta_str, delta_col) =
                                score_delta_display(p, score, prev, true);
                            ui.label(
                                RichText::new(delta_str)
                                    .size(11.0)
                                    .strong()
                                    .color(delta_col),
                            );
                        } else {
                            ui.label(RichText::new("Overall · 1–10").size(11.0).color(p.faint));
                        }
                    });
                });
                let summary_fallback = a.summary.trim();
                let callout_rect = Some(render_tooltip_callout(
                    ui,
                    p,
                    tooltip_w,
                    None,
                    a.gaps
                        .first()
                        .map(String::as_str)
                        .or_else(|| (!summary_fallback.is_empty()).then_some(summary_fallback))
                        .unwrap_or("6-criteria breakdown unavailable for this check."),
                    "•",
                ));
                let divider_rect = render_tooltip_divider(ui, p, tooltip_w);
                let footer_rect = ui
                    .horizontal(|ui| {
                        ui.set_min_width(tooltip_w);
                        ui.set_max_width(tooltip_w);
                        let left = if !a.by.trim().is_empty() {
                            format!("Checked by {}", a.by.trim())
                        } else {
                            "6 criteria (1–5) × 2".to_owned()
                        };
                        ui.label(RichText::new(left).size(11.0).color(p.faint));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new("Summary check").size(11.0).color(p.faint));
                        });
                    })
                    .response
                    .rect;
                return TooltipGeometry {
                    equation_rect,
                    tile_rects,
                    label_rects,
                    name_rects,
                    val_rects,
                    pip_rects,
                    callout_rect,
                    divider_rect,
                    footer_rect,
                };
            }
        }
    }

    // Stale or Not scored yet
    let prior_score = assess.and_then(|a| a.score).or_else(|| assess.and_then(|a| a.prev_score));
    let equation_rect = render_tooltip_banner(ui, p, tooltip_w, |ui| {
        ui.label(
            RichText::new("avg --/5")
                .font(FontId::monospace(11.5))
                .strong()
                .color(p.muted),
        );
        ui.label(
            RichText::new("× 2 =")
                .font(FontId::monospace(11.5))
                .color(p.faint),
        );
        widgets::badge(ui, p, "Not scored", None);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.set_min_height(20.0);
            if stale {
                let stale_text = match prior_score {
                    Some(prev) => format!("Stale (was {}/10)", fmt_half(prev)),
                    None => "Stale".to_owned(),
                };
                ui.label(
                    RichText::new(stale_text)
                        .size(11.0)
                        .strong()
                        .color(p.amber),
                );
            } else {
                ui.label(RichText::new("6 criteria · 1–5").size(11.0).color(p.faint));
            }
        });
    });

    let labels: Vec<&str> = match assess {
        Some(a) if !a.criteria.is_empty() => a.criteria.iter().map(|(n, _)| n.as_str()).collect(),
        _ => DEFAULT_CRITERIA_LABELS.to_vec(),
    };
    for chunk in labels.chunks(cols) {
        ui.horizontal_top(|ui| {
            ui.set_min_width(tooltip_w);
            ui.set_max_width(tooltip_w);
            ui.spacing_mut().item_spacing.x = gap_x;
            for name in chunk {
                let geom = render_pip_tile(ui, p, tile_w, name, None, false);
                tile_rects.push(geom.tile_rect);
                label_rects.push(geom.label_rect);
                name_rects.push(geom.name_rect);
                val_rects.push(geom.val_rect);
                pip_rects.push(geom.pip_rect);
            }
        });
    }

    let callout_msg = if stale {
        "Edit made after last check — click Check to refresh"
    } else {
        "Click Check to verify readiness across 6 criteria"
    };
    let callout_rect = Some(render_tooltip_callout(
        ui,
        p,
        tooltip_w,
        None,
        callout_msg,
        "•",
    ));

    let divider_rect = render_tooltip_divider(ui, p, tooltip_w);
    let footer_rect = ui
        .horizontal(|ui| {
            ui.set_min_width(tooltip_w);
            ui.set_max_width(tooltip_w);
            let left = match assess.map(|a| a.by.trim()).filter(|s| !s.is_empty()) {
                Some(by) if stale => format!("Last checked by {by}"),
                _ => "6 criteria (1–5) × 2".to_owned(),
            };
            let right = if stale {
                "Run Check to refresh"
            } else {
                "Not checked yet"
            };
            ui.label(RichText::new(left).size(11.0).color(p.faint));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(right).size(11.0).color(p.faint));
            });
        })
        .response
        .rect;

    TooltipGeometry {
        equation_rect,
        tile_rects,
        label_rects,
        name_rects,
        val_rects,
        pip_rects,
        callout_rect,
        divider_rect,
        footer_rect,
    }
}

fn draw_status_dot(ui: &mut Ui, color: Color32, pulse: bool, time_secs: f64) {
    let (rect, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
    let alpha = if pulse {
        0.55 + 0.45 * (time_secs * 3.0).sin().abs() as f32
    } else {
        1.0
    };
    ui.painter()
        .circle_filled(rect.center(), 4.0, color.gamma_multiply(alpha));
}

fn provider_model_summary(
    provider: PromptProvider,
    local_model: &str,
    claude_model: &str,
) -> String {
    let model = provider.model(local_model, claude_model).trim();
    match provider {
        PromptProvider::Local => {
            if model.is_empty() {
                "Local".to_owned()
            } else {
                model.to_owned()
            }
        }
        _ => {
            if model.is_empty() {
                provider.label().to_owned()
            } else {
                format!("{} ({model})", provider.label())
            }
        }
    }
}

fn short_time(when: &str) -> &str {
    let trimmed = when.trim();
    trimmed.rsplit_once(' ').map_or(trimmed, |(_, time)| time)
}

fn clip_text(text: &str, max_chars: usize) -> String {
    let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    for (idx, ch) in normalized.chars().enumerate() {
        if idx >= max_chars {
            out.push('…');
            return out;
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{self, ThemeId};

    fn test_egui_ctx(theme: ThemeId) -> (egui::Context, Palette) {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        let prop = fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        fonts.families.insert(FontFamily::Name("semibold".into()), prop.clone());
        fonts.families.insert(FontFamily::Name("humanist".into()), prop);
        ctx.set_fonts(fonts);
        let p = theme.palette();
        theme::apply(&ctx, &p, 1.0);
        (ctx, p)
    }

    fn run_tooltip_geometry(
        theme: ThemeId,
        assess: Option<&LabAssessmentView>,
        stale: bool,
    ) -> TooltipGeometry {
        let (ctx, p) = test_egui_ctx(theme);
        let mut out: Option<TooltipGeometry> = None;
        let raw_input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 800.0))),
            ..Default::default()
        };
        let _ = ctx.run(raw_input, |ctx| {
            egui::Area::new(egui::Id::new("tooltip_test_area"))
                .fixed_pos(pos2(40.0, 40.0))
                .show(ctx, |ui| {
                    Frame::default()
                        .fill(p.surface2)
                        .stroke(Stroke::new(1.0_f32, tooltip_border_outer(&p)))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::same(12))
                        .show(ui, |ui| {
                            out = Some(render_score_breakdown_tooltip_inner(ui, &p, assess, stale));
                        });
                });
        });
        out.expect("tooltip geometry should be captured")
    }

    fn sample_assessment(prev_score: Option<f32>) -> LabAssessmentView {
        LabAssessmentView {
            score: Some(8.5),
            prev_score,
            by: "gemma4:e2b".into(),
            summary: "Clear prompt with a couple of missing edge-case constraints.".into(),
            criteria: vec![
                ("clarity".into(), 5.0),
                ("constraints".into(), 3.5),
                ("context".into(), 4.0),
                ("format".into(), 4.5),
                ("success criteria".into(), 4.0),
                ("task".into(), 4.5),
            ],
            gaps: vec![
                "Add explicit max length or target audience constraints.".into(),
                "Specify fallback behavior when no files match.".into(),
            ],
        }
    }

    #[test]
    fn criterion_display_label_formats_sentence_case() {
        assert_eq!(criterion_display_label("clarity"), "Clarity");
        assert_eq!(criterion_display_label("success criteria"), "Success criteria");
        assert_eq!(criterion_display_label("success_criteria"), "Success criteria");
        assert_eq!(criterion_display_label("TASK"), "Task");
    }

    #[test]
    fn readiness_badge_maps_color_tiers_and_half_point_formatting() {
        let p = ThemeId::Obsidian.palette();
        assert_eq!(fmt_half(8.0), "8");
        assert_eq!(fmt_half(8.5), "8.5");

        let mut a = sample_assessment(None);
        assert_eq!(
            readiness_badge(&p, Some(&a), false),
            ("Paste ready · 8.5/10".to_owned(), Some(p.green))
        );
        assert_eq!(
            readiness_badge(&p, Some(&a), true),
            ("Edited · last 8.5/10".to_owned(), None)
        );

        // Even at 8.5 overall, a weak criterion (< 3.5) keeps the user refining.
        a.criteria[1].1 = 3.0;
        assert_eq!(
            readiness_badge(&p, Some(&a), false),
            ("Keep refining · 8.5/10".to_owned(), Some(p.amber))
        );

        a.score = Some(5.5);
        assert_eq!(
            readiness_badge(&p, Some(&a), false),
            ("Needs detail · 5.5/10".to_owned(), Some(p.rec))
        );
        assert_eq!(
            readiness_badge(&p, None, false),
            ("Not checked".to_owned(), None)
        );
        assert_eq!(
            readiness_badge(&p, None, true),
            ("Not checked".to_owned(), None)
        );
    }

    #[test]
    fn tooltip_layout_geometry_aligns_columns_and_pip_strips() {
        for (theme, prev_score, stale) in [
            (ThemeId::Obsidian, None, false),
            (ThemeId::Obsidian, Some(6.5), false),
            (ThemeId::WarmCharcoal, None, false),
            (ThemeId::Paper, None, false),
            (ThemeId::Obsidian, Some(8.0), true),
        ] {
            let assess = sample_assessment(prev_score);
            let geom = run_tooltip_geometry(theme, Some(&assess), stale);
            let eq_w = geom.equation_rect.width();

            assert!(
                (eq_w - 344.0).abs() <= 0.5,
                "{theme:?} prev={prev_score:?} stale={stale}: equation width {eq_w} != 344.0"
            );
            assert_eq!(geom.tile_rects.len(), 6);
            assert_eq!(geom.label_rects.len(), 6);
            assert_eq!(geom.name_rects.len(), 6);
            assert_eq!(geom.val_rects.len(), 6);
            assert_eq!(geom.pip_rects.len(), 6);

            let eq_left = geom.equation_rect.left();
            let eq_right = geom.equation_rect.right();

            // Each 2-column row matches equation banner left/right/width and has equal row heights
            // (specifically catching "Success criteria" vs "Task" on row 2).
            for row in 0..3 {
                let left = geom.tile_rects[row * 2];
                let right = geom.tile_rects[row * 2 + 1];
                let grid_row_w = right.right() - left.left();
                assert!(
                    (left.left() - eq_left).abs() <= 0.5
                        && (right.right() - eq_right).abs() <= 0.5,
                    "{theme:?} row {row}: edges ({}..{}) != eq ({eq_left}..{eq_right})",
                    left.left(),
                    right.right()
                );
                assert!(
                    (grid_row_w - 344.0).abs() <= 0.5,
                    "{theme:?} row {row}: grid_row_w {grid_row_w} != 344.0"
                );
                assert!(
                    (left.height() - right.height()).abs() <= 0.5,
                    "{theme:?} row {row}: mismatched heights {} vs {}",
                    left.height(),
                    right.height()
                );
                assert!(
                    left.height() < 55.0,
                    "{theme:?} row {row}: tile height {} inflated by interact_size.y",
                    left.height()
                );
            }

            // Callout, divider, and footer align flush (344.0px) with the equation banner and grid.
            let callout = geom.callout_rect.expect("callout should render");
            assert!(
                (callout.width() - 344.0).abs() <= 0.5
                    && (callout.left() - eq_left).abs() <= 0.5
                    && (callout.right() - eq_right).abs() <= 0.5,
                "{theme:?}: callout rect {:?} != eq ({eq_left}..{eq_right})",
                callout
            );
            assert!(
                (geom.divider_rect.width() - 344.0).abs() <= 0.5
                    && (geom.divider_rect.left() - eq_left).abs() <= 0.5
                    && (geom.divider_rect.right() - eq_right).abs() <= 0.5,
                "{theme:?}: divider rect {:?} != eq ({eq_left}..{eq_right})",
                geom.divider_rect
            );
            assert!(
                (geom.footer_rect.width() - 344.0).abs() <= 0.5
                    && (geom.footer_rect.left() - eq_left).abs() <= 0.5
                    && (geom.footer_rect.right() - eq_right).abs() <= 0.5,
                "{theme:?}: footer rect {:?} != eq ({eq_left}..{eq_right})",
                geom.footer_rect
            );

            // Tile header has name flush-left, val flush-right (gap >= 30px on "Clarity"),
            // and pip strip strictly below spanning full inner width (>= 100px).
            for idx in 0..6 {
                let tile = geom.tile_rects[idx];
                let lbl = geom.label_rects[idx];
                let name_r = geom.name_rects[idx];
                let val_r = geom.val_rects[idx];
                let pip = geom.pip_rects[idx];
                assert!(
                    (name_r.left() - lbl.left()).abs() <= 0.5
                        && (lbl.left() - (tile.left() + 9.0)).abs() <= 0.5,
                    "{theme:?} tile {idx}: name left {} / lbl left {} != tile inner left {}",
                    name_r.left(),
                    lbl.left(),
                    tile.left() + 9.0
                );
                assert!(
                    (val_r.right() - lbl.right()).abs() <= 0.5
                        && (lbl.right() - (tile.right() - 9.0)).abs() <= 0.5,
                    "{theme:?} tile {idx}: val right {} / lbl right {} != tile inner right {}",
                    val_r.right(),
                    lbl.right(),
                    tile.right() - 9.0
                );
                assert!(
                    (name_r.center().y - val_r.center().y).abs() <= 1.0,
                    "{theme:?} tile {idx}: vertical centers differ ({} vs {})",
                    name_r.center().y,
                    val_r.center().y
                );
                if idx == 0 {
                    let gap = val_r.left() - name_r.right();
                    assert!(
                        gap >= 30.0,
                        "{theme:?} Clarity tile gap {gap} < 30.0 (name={:?}, val={:?})",
                        name_r,
                        val_r
                    );
                }
                assert!(
                    lbl.height() < 24.0,
                    "{theme:?} tile {idx}: label height {} not single-line",
                    lbl.height()
                );
                assert!(
                    pip.top() > lbl.bottom(),
                    "{theme:?} tile {idx}: pip top {} is not below label bottom {}",
                    pip.top(),
                    lbl.bottom()
                );
                assert!(
                    pip.width() >= 100.0,
                    "{theme:?} tile {idx}: pip strip collapsed to width {}",
                    pip.width()
                );
            }
        }

        // Unscored draft & legacy score-without-criteria fallback also align flush to 344.0.
        let unscored = run_tooltip_geometry(ThemeId::Obsidian, None, false);
        assert!((unscored.equation_rect.width() - 344.0).abs() <= 0.5);
        assert_eq!(unscored.tile_rects.len(), 6);
        assert!((unscored.divider_rect.width() - 344.0).abs() <= 0.5);
        assert!((unscored.footer_rect.width() - 344.0).abs() <= 0.5);

        let legacy = LabAssessmentView {
            score: Some(7.0),
            prev_score: None,
            by: "claude".into(),
            summary: String::new(),
            criteria: Vec::new(),
            gaps: Vec::new(),
        };
        let legacy_geom = run_tooltip_geometry(ThemeId::Paper, Some(&legacy), false);
        assert!((legacy_geom.equation_rect.width() - 344.0).abs() <= 0.5);
        assert!(
            (legacy_geom.callout_rect.expect("legacy callout").width() - 344.0).abs() <= 0.5
        );
        assert!((legacy_geom.divider_rect.width() - 344.0).abs() <= 0.5);
        assert!((legacy_geom.footer_rect.width() - 344.0).abs() <= 0.5);
    }

    #[test]
    fn instant_score_tooltip_anchors_below_and_flips_above_when_near_bottom() {
        let bounds = Rect::from_min_max(pos2(12.0, 12.0), pos2(908.0, 748.0));
        let est = vec2(368.0, 240.0);

        // Normal anchor near top-left of Draft card: opens directly below pill.
        let normal_pill = Rect::from_min_size(pos2(120.0, 120.0), vec2(74.0, 20.0));
        let p_normal = compute_tooltip_pos(normal_pill, est, bounds);
        assert_eq!(p_normal, pos2(120.0, 146.0));

        // Near bottom edge: flips cleanly above pill.
        let bottom_pill = Rect::from_min_size(pos2(120.0, 680.0), vec2(74.0, 20.0));
        let p_above = compute_tooltip_pos(bottom_pill, est, bounds);
        assert_eq!(p_above, pos2(120.0, 680.0 - 6.0 - 240.0));

        // Near right edge: clamps inside bounds.right().
        let right_pill = Rect::from_min_size(pos2(820.0, 120.0), vec2(74.0, 20.0));
        let p_right = compute_tooltip_pos(right_pill, est, bounds);
        assert_eq!(p_right, pos2(908.0 - 368.0, 146.0));

        // Frame 0 render with force_open = true opens the tooltip area immediately with 0ms delay.
        let (ctx, p) = test_egui_ctx(ThemeId::WarmCharcoal);
        let assess = sample_assessment(Some(6.0));
        let raw_input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(920.0, 760.0))),
            ..Default::default()
        };
        let mut pill_resp_id: Option<egui::Id> = None;
        let mut pinned = false;
        let _ = ctx.run(raw_input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let resp = widgets::hoverable_badge(ui, &p, "Paste ready · 8.5/10", Some(p.green));
                pill_resp_id = Some(resp.id);
                show_instant_score_tooltip(
                    ui,
                    &resp,
                    &p,
                    Some(&assess),
                    false,
                    &mut pinned,
                    false,
                    true,
                );
            });
        });
        let area_id = pill_resp_id.expect("pill id").with("score_tooltip_area");
        let last_size = ctx.data(|d| d.get_temp::<Vec2>(area_id.with("last_size")));
        let sz = last_size.expect("instant tooltip should render on frame 0 with force_open");
        assert!((sz.x - 370.0).abs() <= 1.0, "outer tooltip width {} != 370.0", sz.x);
    }

    #[test]
    fn draft_card_renders_option_b_split_and_stacks_on_compact() {
        for width in [920.0_f32, 480.0_f32] {
            let (ctx, p) = test_egui_ctx(ThemeId::Obsidian);
            let mut state = LabUiState {
                draft: "Review src/workspace.rs and fix the stale lock.".into(),
                assessment: Some(sample_assessment(Some(7.5))),
                selected_gaps: [0usize, 1usize].into_iter().collect(),
                custom_annotations: vec!["Keep existing tests green.".into()],
                ..Default::default()
            };
            let mut actions = Vec::new();
            let raw_input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 760.0))),
                ..Default::default()
            };
            let _ = ctx.run(raw_input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_draft_card(ui, &p, &mut state, false, false, &mut actions);
                });
            });
        }
    }

    #[test]
    fn unified_lab_engineer_collects_checked_gaps_and_notes_without_modals() {
        let mut state = LabUiState {
            draft: "Explain how retry backoff works in src/cleanup.rs.".into(),
            assessment: Some(sample_assessment(Some(7.0))),
            assessment_stale: false,
            selected_gaps: [1usize].into_iter().collect(),
            custom_annotations: vec!["Keep examples in Rust.".into()],
            annotation_draft: "  Mention 429 Retry-After headers.  ".into(),
            show_more_menu: true,
            archived: vec![crate::ui::ArchivedDraftItem {
                id: "1".into(),
                label: "Archived draft".into(),
                ..Default::default()
            }],
            ..Default::default()
        };

        // Fresh assessment: collects only checked gap (#1) + pinned & unpinned notes joined by '\n'.
        match collect_lab_engineer_action(&state) {
            UiAction::LabEngineer { selected_gaps, note } => {
                assert_eq!(
                    selected_gaps,
                    vec!["Specify fallback behavior when no files match.".to_owned()]
                );
                assert_eq!(
                    note,
                    "Keep examples in Rust.\nMention 429 Retry-After headers."
                );
            }
            other => panic!("expected LabEngineer, got {other:?}"),
        }

        // Stale assessment: preserves checked review annotations alongside user notes so minor draft edits never drop selected items.
        state.assessment_stale = true;
        match collect_lab_engineer_action(&state) {
            UiAction::LabEngineer { selected_gaps, note } => {
                assert_eq!(
                    selected_gaps,
                    vec!["Specify fallback behavior when no files match.".to_owned()]
                );
                assert_eq!(
                    note,
                    "Keep examples in Rust.\nMention 429 Retry-After headers."
                );
            }
            other => panic!("expected LabEngineer, got {other:?}"),
        }

        // Full render_lab smoke pass across wide (920x760) and compact (480x760) viewports,
        // including outer ScrollArea, semantic pass callout, Library undo/close, and Models popover.
        let settings = crate::storage::Settings::default();
        let snap = crate::app::Snap {
            phase: Phase::Idle,
            started: None,
            generation: 0,
            anchor: 0,
            engine: EngineState::Ready("Parakeet".into()),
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
        let favs = vec![crate::storage::Favorite {
            name: "Bug triage".into(),
            text: "Investigate root cause and write regression test.".into(),
            when: "12:00".into(),
            uses: 2,
        }];
        let view = UiView {
            page: Page::Lab,
            settings: &settings,
            snap: &snap,
            levels: &levels,
            history: &[],
            history_stats: &history_stats,
            favorites: &favs,
            vocab_suggestions: &[],
            models: &[],
            ollama_available: true,
            mics: &[],
            model_status: &model_status,
            update_status: &update_status,
            api_keys_present: (false, false, false),
            elevenlabs_key_present: false,
            hotkey_display: "Ctrl + Space",
            hotkey_parts: &[],
            demo_recording: false,
            demo_score_tooltip: false,
            retained: &[],
            clipboard_recovery: false,
            assistant_reply: None,
            assistant_speaking: false,
            meeting_active: false,
            file_import: &crate::engine::FileImportSnapshot::default(),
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

        state.status_note = "Pass kept v2 — rewrite scored lower (7.5 vs 8/10).".into();
        state.status_kind = "dropped".into();
        state.status_retained = true;
        state.show_library = true;
        state.show_models_popover = true;

        for (fresh, width) in [(false, 920.0), (true, 920.0), (true, 480.0)] {
            state.assessment_stale = !fresh;
            let (ctx, p) = test_egui_ctx(ThemeId::WarmCharcoal);
            let mut actions = Vec::new();
            let raw_input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 760.0))),
                ..Default::default()
            };
            let out = ctx.run(raw_input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ScrollArea::vertical().show(ui, |ui| {
                        render_lab(ui, &p, &view, &mut state, &mut actions);
                    });
                });
            });
            assert!(
                !out.shapes.is_empty(),
                "Prompt Lab should render shapes cleanly at width {width}"
            );
        }
    }

    #[test]
    fn wcag_non_text_border_contrast_meets_three_to_one_across_all_twelve_themes() {
        fn rel_lum(c: Color32) -> f64 {
            let ch = |v: u8| {
                let s = v as f64 / 255.0;
                if s <= 0.04045 {
                    s / 12.92
                } else {
                    ((s + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
        }
        fn contrast(a: Color32, b: Color32) -> f64 {
            let (l1, l2) = (rel_lum(a), rel_lum(b));
            let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
            (hi + 0.05) / (lo + 0.05)
        }

        for theme in ThemeId::ALL {
            let p = theme.palette();
            let cb_border = unchecked_checkbox_border_color(&p);
            let cr_surf2 = contrast(cb_border, p.surface2);
            let cr_bg = contrast(cb_border, p.bg);
            assert!(
                cr_surf2 >= 3.0 && cr_bg >= 3.0,
                "{theme:?}: unchecked checkbox border contrast ({cr_surf2:.2}:1 vs surface2, {cr_bg:.2}:1 vs bg) < 3.0:1"
            );
        }
    }

    #[test]
    fn compact_footer_keeps_cta_above_fold_wires_retained_recovery_and_omits_tofu_glyphs() {
        let mut settings = crate::storage::Settings::default();
        settings.layout = crate::theme::LayoutId::Compact;
        let snap = crate::app::Snap {
            phase: Phase::Idle,
            started: None,
            generation: 0,
            anchor: 0,
            engine: EngineState::Ready("Parakeet".into()),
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
        let retained_items = vec![(
            "Saved Step 1 rewrite text".to_owned(),
            "Canceled during readiness check; completed rewrite saved in recovery.".to_owned(),
        )];
        let view = UiView {
            page: Page::Lab,
            settings: &settings,
            snap: &snap,
            levels: &levels,
            history: &[],
            history_stats: &history_stats,
            favorites: &[],
            vocab_suggestions: &[],
            models: &[],
            ollama_available: true,
            mics: &[],
            model_status: &model_status,
            update_status: &update_status,
            api_keys_present: (false, false, false),
            elevenlabs_key_present: false,
            hotkey_display: "Right Ctrl",
            hotkey_parts: &[],
            demo_recording: false,
            demo_score_tooltip: false,
            retained: &retained_items,
            clipboard_recovery: false,
            assistant_reply: None,
            assistant_speaking: false,
            meeting_active: false,
            file_import: &crate::engine::FileImportSnapshot::default(),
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
        let long_draft = (1..=18)
            .map(|i| format!("Line {i}: keep this detailed coding requirement intact in the draft."))
            .collect::<Vec<_>>()
            .join("\n");
        let mut state = LabUiState {
            draft: long_draft,
            assessment: Some(sample_assessment(Some(7.5))),
            selected_gaps: [0usize, 1usize].into_iter().collect(),
            show_recovery: true,
            archived: vec![crate::ui::ArchivedDraftItem {
                id: "99".into(),
                label: "Old unrelated archive".into(),
                ..Default::default()
            }],
            ..Default::default()
        };

        assert!(use_pinned_lab_footer(settings.layout, 480.0));
        assert!(!use_pinned_lab_footer(crate::theme::LayoutId::Desk, 920.0));

        let (ctx, p) = test_egui_ctx(ThemeId::Obsidian);
        let mut actions = Vec::new();
        let mut footer_rect = Rect::NOTHING;
        let mut out = egui::FullOutput::default();
        for _ in 0..2 {
            actions.clear();
            let pass_input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 760.0))),
                ..Default::default()
            };
            out = ctx.run(pass_input, |ctx| {
                egui::TopBottomPanel::top("compact-rail")
                    .exact_height(54.0)
                    .show(ctx, |_ui| {});
                let footer_h = compact_footer_min_height(&state, &view);
                let f_resp = egui::TopBottomPanel::bottom("lab-compact-footer")
                    .resizable(false)
                    .min_height(footer_h)
                    .show(ctx, |ui| {
                        render_lab_compact_footer(ui, &p, &view, &mut state, &mut actions);
                    });
                footer_rect = f_resp.response.rect;
                egui::CentralPanel::default().show(ctx, |ui| {
                    ScrollArea::vertical().show(ui, |ui| {
                        render_lab_with_footer_mode(ui, &p, &view, &mut state, true, &mut actions);
                    });
                });
            });
        }

        assert!(
            footer_rect.top() >= 400.0 && footer_rect.bottom() <= 760.0,
            "Compact pinned footer {:?} must stay strictly within 480x760 viewport",
            footer_rect
        );

        let mut all_texts = Vec::new();
        fn collect_texts(shape: &egui::epaint::Shape, out: &mut Vec<(String, Pos2)>) {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    out.push((t.galley.job.text.clone(), t.pos));
                }
                egui::epaint::Shape::Vec(v) => {
                    for s in v {
                        collect_texts(s, out);
                    }
                }
                _ => {}
            }
        }
        for clipped in &out.shapes {
            collect_texts(&clipped.shape, &mut all_texts);
        }
        assert!(
            !all_texts.iter().any(|(txt, _)| txt.contains('\u{25BE}') || txt.contains('\u{21BB}')),
            "No missing-glyph tofu characters (▾ / ↻) may appear in rendered shapes"
        );
        assert!(
            !all_texts.iter().any(|(txt, _)| txt.contains("View in Archived")),
            "Must never wire retained recovery to View in Archived"
        );
        assert!(
            all_texts.iter().any(|(txt, _)| txt.contains("Saved Step 1 rewrite text")),
            "Recovery panel must display view.retained text"
        );
        let refine_pos = all_texts
            .iter()
            .find(|(txt, _)| txt == "Refine")
            .map(|(_, pos)| *pos)
            .expect("Refine button must render");
        assert!(
            refine_pos.y > 680.0 && refine_pos.y < 760.0,
            "Refine CTA y={} must remain visible above the fold inside 480x760",
            refine_pos.y
        );
    }

    #[test]
    fn floating_annotation_helpers_handle_utf8_capping_clamping_and_refine() {
        let sample = "Say “hello”—then 🚀 launch!";
        assert_eq!(extract_char_slice(sample, 4, 15), "“hello”—the");
        assert_eq!(extract_char_slice(sample, 15, 4), "“hello”—the");

        let long_raw = format!("{}\n{}", "word ".repeat(30), "tail".repeat(30));
        let sanitized = sanitize_annotation_quote(&long_raw);
        assert!(!sanitized.contains('\n'));
        assert!(sanitized.chars().count() <= 180);
        assert!(sanitized.ends_with('…'));

        assert_eq!(
            format_selection_annotation("Keep \"strict\" boundaries\nhere", " Make concise "),
            "On \"Keep 'strict' boundaries here\": Make concise"
        );
        assert_eq!(format_selection_annotation("x", "   "), "");

        // Clamps above compact footer bottom inset inside 480x760.
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 760.0));
        let clamped = clamp_floating_box_pos(pos2(450.0, 740.0), vec2(320.0, 186.0), screen, 112.0);
        assert!(clamped.x >= 8.0 && clamped.x + 320.0 <= 472.0);
        assert!(clamped.y >= 60.0 && clamped.y + 186.0 <= 760.0 - 112.0 - 8.0);

        let mut state = LabUiState {
            draft: "Prompt draft".into(),
            custom_annotations: vec!["Existing note".into()],
            floating_annotation: Some(FloatingAnnotationState {
                quote: "Prompt".into(),
                note: "Clarify constraints".into(),
                anchor_pos: [120.0, 220.0],
                opened_frame: 1,
                needs_focus: false,
            }),
            ..Default::default()
        };
        assert!(has_actionable_refine_input(&state));
        match collect_lab_engineer_action(&state) {
            UiAction::LabEngineer { note, .. } => {
                assert_eq!(note, "Existing note\nOn \"Prompt\": Clarify constraints");
            }
            other => panic!("expected LabEngineer, got {other:?}"),
        }

        state.custom_annotations.clear();
        assert!(has_actionable_refine_input(&state));
        state.floating_annotation.as_mut().unwrap().note = "   ".into();
        assert!(!has_actionable_refine_input(&state));
    }

    #[test]
    fn compute_line_diff_captures_edits_and_skips_identical_lines() {
        let diff = compute_line_diff("line 1\nold line\nline 3", "line 1\nnew line\nline 3");
        assert_eq!(
            diff,
            vec![
                DiffLine::Removed("old line".into()),
                DiffLine::Added("new line".into()),
            ]
        );
        assert!(compute_line_diff("same\n", "same\n").is_empty());
    }

    #[test]
    fn desk_refine_click_collects_unpinned_floating_note_before_outside_dismissal() {
        let settings = crate::storage::Settings::default();
        let snap = crate::app::Snap {
            phase: Phase::Idle,
            started: None,
            generation: 0,
            anchor: 0,
            engine: EngineState::Ready("Parakeet".into()),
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
        let view = UiView {
            page: Page::Lab,
            settings: &settings,
            snap: &snap,
            levels: &levels,
            history: &[],
            history_stats: &history_stats,
            favorites: &[],
            vocab_suggestions: &[],
            models: &[],
            ollama_available: true,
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
            file_import: &crate::engine::FileImportSnapshot::default(),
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

        let mut state = LabUiState {
            draft: "Write concise documentation.".into(),
            assessment: Some(sample_assessment(Some(7.0))),
            floating_annotation: Some(FloatingAnnotationState {
                quote: "concise documentation".into(),
                note: "Keep under 4 bullets".into(),
                anchor_pos: [60.0, 90.0],
                opened_frame: 0,
                needs_focus: false,
            }),
            ..Default::default()
        };

        let (ctx, p) = test_egui_ctx(ThemeId::WarmCharcoal);
        let mut actions = Vec::new();
        let mut out = egui::FullOutput::default();
        // Run two warmup passes so Refine coordinates are known and cumulative_pass_nr() > opened_frame + 1.
        for _ in 0..3 {
            actions.clear();
            let pass = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(920.0, 760.0))),
                ..Default::default()
            };
            out = ctx.run(pass, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ScrollArea::vertical().show(ui, |ui| {
                        render_lab_with_footer_mode(ui, &p, &view, &mut state, false, &mut actions);
                    });
                });
            });
        }

        // Locate rendered "Refine" text center.
        fn find_refine(shape: &egui::epaint::Shape) -> Option<Rect> {
            match shape {
                egui::epaint::Shape::Text(t) if t.galley.job.text == "Refine" => {
                    Some(Rect::from_min_size(t.pos, t.galley.size()))
                }
                egui::epaint::Shape::Vec(v) => v.iter().find_map(find_refine),
                _ => None,
            }
        }
        let refine_rect = out
            .shapes
            .iter()
            .find_map(|c| find_refine(&c.shape))
            .expect("Refine button text must appear in Desk view");
        let click_pos = refine_rect.center();

        for events in [
            vec![egui::Event::PointerMoved(click_pos)],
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
            let pass = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(920.0, 760.0))),
                events,
                ..Default::default()
            };
            let _ = ctx.run(pass, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ScrollArea::vertical().show(ui, |ui| {
                        render_lab_with_footer_mode(ui, &p, &view, &mut state, false, &mut actions);
                    });
                });
            });
        }

        let refined = actions.into_iter().find_map(|a| match a {
            UiAction::LabEngineer { note, .. } => Some(note),
            _ => None,
        });
        assert_eq!(
            refined.as_deref(),
            Some("On \"concise documentation\": Keep under 4 bullets"),
            "Clicking Refine in Desk mode must include open unpinned floating annotation before outside-click dismissal"
        );
    }

    #[test]
    fn right_click_preserves_selection_and_right_drag_opens_floating_annotation() {
        let settings = crate::storage::Settings::default();
        let snap = crate::app::Snap {
            phase: Phase::Idle,
            started: None,
            generation: 0,
            anchor: 0,
            engine: EngineState::Ready("Parakeet".into()),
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
        let view = UiView {
            page: Page::Lab,
            settings: &settings,
            snap: &snap,
            levels: &levels,
            history: &[],
            history_stats: &history_stats,
            favorites: &[],
            vocab_suggestions: &[],
            models: &[],
            ollama_available: true,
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
            file_import: &crate::engine::FileImportSnapshot::default(),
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

        // 1. Right-click drag across the draft text highlights and opens floating_annotation on release.
        let mut state = LabUiState {
            draft: "Write concise documentation for this API endpoint.".into(),
            ..Default::default()
        };
        let (ctx, p) = test_egui_ctx(ThemeId::WarmCharcoal);
        let mut actions = Vec::new();
        let mut out = egui::FullOutput::default();
        for _ in 0..2 {
            actions.clear();
            let pass = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(920.0, 760.0))),
                ..Default::default()
            };
            out = ctx.run(pass, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_lab_with_footer_mode(ui, &p, &view, &mut state, false, &mut actions);
                });
            });
        }
        fn find_draft_line(shape: &egui::epaint::Shape) -> Option<Rect> {
            match shape {
                egui::epaint::Shape::Text(t)
                    if t.galley.job.text.contains("Write concise documentation") =>
                {
                    Some(Rect::from_min_size(t.pos, t.galley.size()))
                }
                egui::epaint::Shape::Vec(v) => v.iter().find_map(find_draft_line),
                _ => None,
            }
        }
        let text_rect = out
            .shapes
            .iter()
            .find_map(|c| find_draft_line(&c.shape))
            .expect("Draft text galley must render");
        let drag_start = pos2(text_rect.left() + 8.0, text_rect.center().y);
        let drag_end = pos2((text_rect.left() + 140.0).min(text_rect.right() - 4.0), text_rect.center().y);

        for events in [
            vec![
                egui::Event::PointerMoved(drag_start),
                egui::Event::PointerButton {
                    pos: drag_start,
                    button: egui::PointerButton::Secondary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            vec![egui::Event::PointerMoved(drag_end)],
            vec![
                egui::Event::PointerMoved(drag_end),
                egui::Event::PointerButton {
                    pos: drag_end,
                    button: egui::PointerButton::Secondary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        ] {
            actions.clear();
            let pass = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(920.0, 760.0))),
                events,
                ..Default::default()
            };
            let _ = ctx.run(pass, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_lab_with_footer_mode(ui, &p, &view, &mut state, false, &mut actions);
                });
            });
        }

        let floating = state
            .floating_annotation
            .as_ref()
            .expect("Right-click drag + release must open floating annotation box");
        assert!(!floating.quote.is_empty());
        assert!(
            ctx.memory(|m| m.has_focus(egui::Id::new(LAB_FLOATING_ANNOTATION_ID))),
            "Floating annotation note input must receive keyboard focus on right-drag release"
        );
        assert!(state.draft_selection.is_some());

        // 2. Classic left-drag selection + plain right-click preserves draft_selection and opens enabled "Annotate selection…" menu item.
        let (ctx2, p2) = test_egui_ctx(ThemeId::Paper);
        let mut state2 = LabUiState {
            draft: "Write concise documentation for this API endpoint.".into(),
            ..Default::default()
        };
        let mut out2 = egui::FullOutput::default();
        for _ in 0..2 {
            let pass = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(920.0, 760.0))),
                ..Default::default()
            };
            out2 = ctx2.run(pass, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_lab_with_footer_mode(ui, &p2, &view, &mut state2, false, &mut actions);
                });
            });
        }
        let text_rect2 = out2
            .shapes
            .iter()
            .find_map(|c| find_draft_line(&c.shape))
            .expect("Draft text galley must render in pass 2");
        let left_start = pos2(text_rect2.left() + 8.0, text_rect2.center().y);
        let left_end = pos2((text_rect2.left() + 140.0).min(text_rect2.right() - 4.0), text_rect2.center().y);
        // Perform real left-drag highlight first.
        for events in [
            vec![
                egui::Event::PointerMoved(left_start),
                egui::Event::PointerButton {
                    pos: left_start,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            vec![egui::Event::PointerMoved(left_end)],
            vec![
                egui::Event::PointerMoved(left_end),
                egui::Event::PointerButton {
                    pos: left_end,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        ] {
            let pass = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(920.0, 760.0))),
                events,
                ..Default::default()
            };
            let _ = ctx2.run(pass, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_lab_with_footer_mode(ui, &p2, &view, &mut state2, false, &mut actions);
                });
            });
        }
        let selected_before = state2
            .draft_selection
            .as_ref()
            .map(|(_, _, s)| s.clone())
            .expect("Left-drag across draft must populate draft_selection");
        assert!(!selected_before.trim().is_empty());

        // Plain right-click (press + release at same point) inside selection/editor.
        for events in [
            vec![
                egui::Event::PointerMoved(left_end),
                egui::Event::PointerButton {
                    pos: left_end,
                    button: egui::PointerButton::Secondary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            vec![
                egui::Event::PointerMoved(left_end),
                egui::Event::PointerButton {
                    pos: left_end,
                    button: egui::PointerButton::Secondary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            vec![],
        ] {
            let pass = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(920.0, 760.0))),
                events,
                ..Default::default()
            };
            out2 = ctx2.run(pass, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_lab_with_footer_mode(ui, &p2, &view, &mut state2, false, &mut actions);
                });
            });
        }
        assert_eq!(
            state2.draft_selection.as_ref().map(|(_, _, s)| s.as_str()),
            Some(selected_before.as_str()),
            "Plain right-click must keep previously highlighted draft_selection intact"
        );
        fn has_text(shape: &egui::epaint::Shape, needle: &str) -> bool {
            match shape {
                egui::epaint::Shape::Text(t) => t.galley.job.text == needle,
                egui::epaint::Shape::Vec(v) => v.iter().any(|s| has_text(s, needle)),
                _ => false,
            }
        }
        assert!(
            out2.shapes.iter().any(|c| has_text(&c.shape, "Annotate selection…")),
            "Right-click menu must offer enabled Annotate selection… with preserved highlight"
        );
    }

    #[test]
    fn optional_polish_panel_expands_vertically_to_show_all_items_without_clipping() {
        let settings = crate::storage::Settings::default();
        let snap = crate::app::Snap {
            phase: Phase::Idle,
            started: None,
            generation: 0,
            anchor: 0,
            engine: EngineState::Ready("Parakeet".into()),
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
        let view = UiView {
            page: Page::Lab,
            settings: &settings,
            snap: &snap,
            levels: &levels,
            history: &[],
            history_stats: &history_stats,
            favorites: &[],
            vocab_suggestions: &[],
            models: &[],
            ollama_available: true,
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
            file_import: &crate::engine::FileImportSnapshot::default(),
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
        let mut assessment = sample_assessment(Some(8.5));
        assessment.gaps = vec![
            "First polish item unique alpha".into(),
            "Second polish item unique beta".into(),
            "Third polish item unique gamma".into(),
        ];
        let mut state = LabUiState {
            draft: "Test prompt draft".into(),
            assessment: Some(assessment),
            ..Default::default()
        };

        let (ctx, p) = test_egui_ctx(ThemeId::WarmCharcoal);
        let mut actions = Vec::new();
        let mut out = egui::FullOutput::default();
        for _ in 0..2 {
            actions.clear();
            let pass = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 760.0))),
                ..Default::default()
            };
            out = ctx.run(pass, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ScrollArea::vertical().show(ui, |ui| {
                        render_lab_with_footer_mode(ui, &p, &view, &mut state, false, &mut actions);
                    });
                });
            });
        }

        let mut texts = Vec::new();
        fn collect(shape: &egui::epaint::Shape, out: &mut Vec<(String, Rect)>) {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    out.push((t.galley.job.text.clone(), Rect::from_min_size(t.pos, t.galley.size())));
                }
                egui::epaint::Shape::Vec(v) => {
                    for s in v {
                        collect(s, out);
                    }
                }
                _ => {}
            }
        }
        for c in &out.shapes {
            collect(&c.shape, &mut texts);
        }

        let r1 = texts
            .iter()
            .find(|(t, _)| t.contains("First polish item unique alpha"))
            .map(|(_, r)| *r)
            .expect("First optional polish item must be visible");
        let r2 = texts
            .iter()
            .find(|(t, _)| t.contains("Second polish item unique beta"))
            .map(|(_, r)| *r)
            .expect("Second optional polish item must be visible");
        let r3 = texts
            .iter()
            .find(|(t, _)| t.contains("Third polish item unique gamma"))
            .map(|(_, r)| *r)
            .expect("Third optional polish item must be visible");
        assert!(r3.bottom() > r2.bottom() && r2.bottom() > r1.bottom());
        assert!(
            r3.bottom() - r1.top() > 90.0,
            "Three optional polish cards must expand vertically instead of clipping to a single row"
        );
    }

    #[test]
    fn archived_panel_previews_full_text_without_overwriting_active_draft_and_copies() {
        let mut state = LabUiState {
            draft: "Current active prompt draft".into(),
            show_archived: true,
            archived: vec![crate::ui::ArchivedDraftItem {
                id: "42".into(),
                label: "Old archived title".into(),
                text: "Full archived body line 1.\nFull archived body line 2 with details.".into(),
            }],
            ..Default::default()
        };
        let (ctx, p) = test_egui_ctx(ThemeId::WarmCharcoal);
        let mut actions = Vec::new();
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(760.0, 500.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_archived_panel(ui, &p, &mut state, false, &mut actions);
                });
            },
        );
        fn collect(shape: &egui::epaint::Shape, out: &mut Vec<(String, Rect)>) {
            match shape {
                egui::epaint::Shape::Text(t) => {
                    out.push((t.galley.job.text.clone(), Rect::from_min_size(t.pos, t.galley.size())));
                }
                egui::epaint::Shape::Vec(v) => {
                    for s in v {
                        collect(s, out);
                    }
                }
                _ => {}
            }
        }
        let mut texts = Vec::new();
        for c in &out.shapes {
            collect(&c.shape, &mut texts);
        }
        assert!(
            texts.iter().any(|(t, _)| t.contains("Full archived body line 2 with details.")),
            "Archived panel must display full read-only preview"
        );
        assert_eq!(state.draft, "Current active prompt draft");

        let copy_rect = texts
            .iter()
            .find(|(t, _)| t == "Copy")
            .map(|(_, r)| *r)
            .expect("Copy button must appear in archived panel");
        let click_pos = copy_rect.center();
        for events in [
            vec![
                egui::Event::PointerMoved(click_pos),
                egui::Event::PointerButton {
                    pos: click_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            vec![
                egui::Event::PointerMoved(click_pos),
                egui::Event::PointerButton {
                    pos: click_pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ],
        ] {
            actions.clear();
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(760.0, 500.0))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        render_archived_panel(ui, &p, &mut state, false, &mut actions);
                    });
                },
            );
        }
        assert!(actions.iter().any(|a| matches!(
            a,
            UiAction::CopyText(txt, "Copied archived draft") if txt.contains("Full archived body line 2 with details.")
        )));

        // Compact 448px bottom sheet width with an 80-char draft title must keep Delete and Close non-overlapping.
        let mut long_state = LabUiState {
            draft: "Current".into(),
            show_archived: true,
            archived: vec![crate::ui::ArchivedDraftItem {
                id: "99".into(),
                label: "Long archived draft title that runs up to eighty characters without stretching buttons".into(),
                text: "Preview body".into(),
            }],
            ..Default::default()
        };
        let compact_out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(448.0, 400.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render_archived_panel(ui, &p, &mut long_state, false, &mut actions);
                });
            },
        );
        let mut compact_texts = Vec::new();
        for c in &compact_out.shapes {
            collect(&c.shape, &mut compact_texts);
        }
        let del_rect = compact_texts
            .iter()
            .find(|(t, _)| t == "Delete")
            .map(|(_, r)| *r)
            .expect("Delete must render in Compact archived panel");
        let close_rect = compact_texts
            .iter()
            .find(|(t, _)| t == "Close")
            .map(|(_, r)| *r)
            .expect("Close must render in Compact archived panel");
        assert!(
            !del_rect.intersects(close_rect),
            "Delete {:?} and Close {:?} must not overlap at 448px Compact width",
            del_rect,
            close_rect
        );
    }

    #[test]
    fn screen_assistant_reply_card_renders_and_emits_actions() {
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
        let p = crate::theme::ThemeId::WarmCharcoal.palette();
        let settings = crate::storage::Settings::default();
        let snap = crate::app::Snap {
            phase: crate::engine::Phase::Idle,
            started: None,
            generation: 1,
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
        let reply = crate::engine::AssistantReply {
            question: "What does this error mean?".into(),
            answer: "The build failed because the port is already in use.".into(),
            app_name: Some("VS Code".into()),
            scope_label: "Active window".into(),
            provider_label: "Gemini (gemini-3.5-flash-lite)".into(),
            tts_note: Some("Set ELEVENLABS_API_KEY to use ElevenLabs — spoke with Windows voice.".into()),
            error: None,
            streaming: false,
        };
        let view = UiView {
            page: Page::Dictate,
            settings: &settings,
            snap: &snap,
            levels: &levels,
            history: &[],
            history_stats: &history_stats,
            favorites: &[],
            vocab_suggestions: &[],
            models: &[],
            ollama_available: true,
            mics: &[],
            model_status: &model_status,
            update_status: &update_status,
            api_keys_present: (false, false, true),
            elevenlabs_key_present: false,
            hotkey_display: "Right Ctrl",
            hotkey_parts: &[],
            demo_recording: false,
            demo_score_tooltip: false,
            retained: &[],
            clipboard_recovery: false,
            assistant_reply: Some(&reply),
            assistant_speaking: true,
            meeting_active: false,
            file_import: &crate::engine::FileImportSnapshot::default(),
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
        let mut dictate_ui = DictateUiState::default();
        let mut vocab_buf = String::new();
        let mut show_how = false;
        let mut recent_open = false;
        let mut actions = Vec::new();
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(460.0, 760.0))),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        render_dictate(
                            ui,
                            &p,
                            &view,
                            &mut dictate_ui,
                            &mut vocab_buf,
                            &mut show_how,
                            &mut recent_open,
                            &mut actions,
                        );
                    });
                });
            },
        );
        fn collect(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
            match shape {
                egui::epaint::Shape::Text(t) => out.push(t.galley.text().to_owned()),
                egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| collect(s, out)),
                _ => {}
            }
        }
        let mut texts = Vec::new();
        for c in &out.shapes {
            collect(&c.shape, &mut texts);
        }
        let joined = texts.join("\n");
        assert!(joined.contains("Screen Assistant"), "expected Screen Assistant heading");
        assert!(joined.contains("Stop speaking"), "expected Stop speaking button while speaking");
        assert!(joined.contains("To Prompt Lab"), "expected To Prompt Lab button");
        assert!(joined.contains("Ask screen"), "expected Ask screen button on Dictate hero");
    }
}
