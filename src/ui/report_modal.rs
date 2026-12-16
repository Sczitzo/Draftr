//! Compact zero-scroll "Report a problem" modal for Tray, History, and Crash reports.
//!
//! Sends scrubbed technical receipts (zero dictated words) to Draftr's zero-login private inbox,
//! while keeping public GitHub issue drafting and clipboard receipt copy one click away.

use crate::diagnostics::{DeliveryFlightReceipt, ReportKind, MAX_FEEDBACK_COMMENT_CHARS, MAX_FEEDBACK_CONTACT_CHARS};
use crate::theme::{blend, Palette};
use crate::ui::widgets::{self, Icon};
use crate::ui::{UiAction, REPORT_PROBLEM_CONTACT_ID, REPORT_PROBLEM_NOTE_ID};
use eframe::egui::{
    self, vec2, Align, Align2, Color32, CornerRadius, Event, FontId, Frame, Id, Key, Margin,
    Order, RichText, Sense, Stroke,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IssueQuickTag {
    NothingPasted,
    WrongWindow,
    PartialOrGarbled,
    ClipboardIssue,
    Other,
}

impl IssueQuickTag {
    pub const ALL: [Self; 5] = [
        Self::NothingPasted,
        Self::WrongWindow,
        Self::PartialOrGarbled,
        Self::ClipboardIssue,
        Self::Other,
    ];

    pub const fn code(self) -> &'static str {
        match self {
            Self::NothingPasted => "nothing_pasted",
            Self::WrongWindow => "wrong_window",
            Self::PartialOrGarbled => "partial_or_garbled",
            Self::ClipboardIssue => "clipboard_issue",
            Self::Other => "other",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::NothingPasted => "Nothing pasted",
            Self::WrongWindow => "Wrong box / app",
            Self::PartialOrGarbled => "Missing or garbled",
            Self::ClipboardIssue => "Clipboard not restored",
            Self::Other => "Other",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ReportModalState {
    pub open: bool,
    pub kind: ReportKind,
    pub context_badge: String,
    pub selected_tag: Option<IssueQuickTag>,
    pub note: String,
    pub contact: String,
    pub receipt: Option<DeliveryFlightReceipt>,
    pub crash_stamp: Option<String>,
    pub fingerprint: String,
    pub diagnostics_preview: String,
    pub preview_open: bool,
    pub sending: bool,
    pub status: Option<Result<String, String>>,
    pub focus_note_requested: bool,
    pub opener_id: Option<Id>,
}

impl ReportModalState {
    pub fn can_submit(&self) -> bool {
        if self.sending {
            return false;
        }
        let note_chars = self.note.trim().chars().count();
        let tag_prefix_chars = if self.kind == ReportKind::DeliveryIssue && note_chars > 0 {
            self.selected_tag
                .map_or(0, |t| t.label().chars().count() + 3)
        } else {
            0
        };
        let contact_chars = self.contact.trim().chars().count();
        if note_chars + tag_prefix_chars > MAX_FEEDBACK_COMMENT_CHARS
            || contact_chars > MAX_FEEDBACK_CONTACT_CHARS
        {
            return false;
        }
        let has_delivery_tag = self.kind == ReportKind::DeliveryIssue && self.selected_tag.is_some();
        note_chars > 0 || has_delivery_tag || self.kind == ReportKind::Crash
    }
}

/// Render the centered "Report a problem" modal. Always call so closing restores focus cleanly.
pub fn render_report_problem_modal(
    ctx: &egui::Context,
    p: &Palette,
    state: &mut ReportModalState,
    actions: &mut Vec<UiAction>,
) {
    let was_open_key = Id::new("report_problem_modal_was_open");
    if !state.open {
        let was_open = ctx.data(|d| d.get_temp::<bool>(was_open_key).unwrap_or(false));
        if was_open {
            ctx.data_mut(|d| d.insert_temp(was_open_key, false));
            if let Some(id) = state.opener_id.take() {
                ctx.memory_mut(|m| m.request_focus(id));
            }
        }
        return;
    }
    ctx.data_mut(|d| d.insert_temp(was_open_key, true));

    let note_id = Id::new(REPORT_PROBLEM_NOTE_ID);
    let contact_id = Id::new(REPORT_PROBLEM_CONTACT_ID);
    let can_send = state.can_submit();

    let mut esc_pressed = false;
    let mut ctrl_enter_pressed = false;
    let note_focused = ctx.memory(|m| m.has_focus(note_id) || m.has_focus(contact_id));
    ctx.input(|i| {
        for ev in &i.events {
            if let Event::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } = *ev
            {
                if key == Key::Escape && modifiers.is_none() {
                    esc_pressed = true;
                    break;
                }
                if key == Key::Enter && modifiers.command && note_focused && can_send {
                    ctrl_enter_pressed = true;
                    break;
                }
            }
        }
    });

    if esc_pressed {
        if state.sending {
            actions.push(UiAction::CancelProblemReport);
        } else {
            actions.push(UiAction::CloseProblemReport);
            return;
        }
    }
    if ctrl_enter_pressed {
        actions.push(UiAction::SubmitProblemReport);
    }

    // Translucent backdrop scrim strictly on Order::Middle (below Order::Foreground modal).
    let screen = ctx.screen_rect();
    egui::Area::new(Id::new("report_problem_modal_scrim"))
        .order(Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(135));
            if resp.clicked() && !state.sending {
                actions.push(UiAction::CloseProblemReport);
            }
        });

    let modal_w = (screen.width() - 48.0).clamp(260.0, 448.0);
    let modal_max_h = (screen.height() - 24.0).max(240.0);
    let modal_h = (screen.height() - 48.0).clamp(260.0, 520.0).min(modal_max_h);
    let card_bg = p.surface;

    egui::Window::new("Report a problem")
        .id(Id::new("report_problem_modal"))
        .title_bar(false)
        .order(Order::Foreground)
        .collapsible(false)
        .resizable(false)
        .default_width(modal_w)
        .default_height(modal_h)
        .max_height(modal_h)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .frame(
            Frame::default()
                .fill(p.surface)
                .stroke(Stroke::new(1.0_f32, p.line))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(Margin::symmetric(16, 14)),
        )
        .show(ctx, |ui| {
            ui.ctx().memory_mut(|m| m.set_modal_layer(ui.layer_id()));
            ui.set_width(modal_w);

            // Header row (pinned above scrollable body)
            ui.horizontal(|ui| {
                let (ic_r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                let icon_col = Palette::ensure_text_aa(p.amber, card_bg, p.fg);
                widgets::draw_icon(ui.painter(), ic_r, Icon::ReportIssue, icon_col);
                ui.label(RichText::new("Report a problem").size(15.5).strong().color(p.fg));
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    ui.add_enabled_ui(!state.sending, |ui| {
                        if crate::ui::scratchpad_tasks::close_icon_btn(
                            ui,
                            p,
                            None,
                            24.0,
                            "Close report dialog",
                        )
                        .clicked()
                            && !state.sending
                        {
                            actions.push(UiAction::CloseProblemReport);
                        }
                    });
                });
            });

            // Bounded scroll area keeps the header and bottom action buttons pinned inside Compact 480x560.
            let body_max_h = (modal_h - 128.0).max(110.0);
            egui::ScrollArea::vertical()
                .id_salt("report_modal_body_scroll")
                .max_height(body_max_h)
                .show(ui, |ui| {
                    if !state.context_badge.is_empty() {
                        ui.add_space(6.0);
                        let tint = if state.kind == ReportKind::Crash {
                            p.rec
                        } else {
                            p.amber
                        };
                        let bg = blend(p.surface, tint, if p.dark { 0.16 } else { 0.12 });
                        let fg = Palette::ensure_text_aa(tint, bg, p.fg);
                        Frame::default()
                            .fill(bg)
                            .stroke(Stroke::new(1.0_f32, blend(p.line, tint, 0.32)))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(10, 5))
                            .show(ui, |ui| {
                                ui.set_max_width(ui.available_width());
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&state.context_badge)
                                            .font(FontId::proportional(11.5))
                                            .color(fg),
                                    )
                                    .wrap(),
                                );
                            });
                    }

                    // Quick issue tags for false-positive paste / delivery reports
                    if state.kind == ReportKind::DeliveryIssue {
                        ui.add_space(8.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                            for tag in IssueQuickTag::ALL {
                                let selected = state.selected_tag == Some(tag);
                                let fill = if selected {
                                    blend(p.surface2, p.amber, if p.dark { 0.24 } else { 0.16 })
                                } else {
                                    p.surface2
                                };
                                let fg = if selected {
                                    Palette::ensure_text_aa(p.amber, fill, p.fg)
                                } else {
                                    p.fg
                                };
                                let stroke = if selected {
                                    Stroke::new(1.25_f32, blend(p.line, p.amber, 0.8))
                                } else {
                                    Stroke::new(1.0_f32, p.line_soft())
                                };
                                let resp = ui
                                    .add_enabled(
                                        !state.sending,
                                        egui::Button::new(
                                            RichText::new(tag.label()).size(11.5).color(fg),
                                        )
                                        .fill(fill)
                                        .stroke(stroke)
                                        .corner_radius(CornerRadius::same(7))
                                        .min_size(vec2(0.0, 24.0)),
                                    )
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                if resp.clicked() {
                                    state.selected_tag = if selected { None } else { Some(tag) };
                                    if matches!(state.status, Some(Ok(_))) {
                                        state.status = None;
                                    }
                                }
                            }
                        });
                    }

                    ui.add_space(8.0);
                    let note_hint = if state.kind == ReportKind::DeliveryIssue {
                        "Brief note on what happened (optional if you picked a tag — dictate or type)"
                    } else {
                        "Briefly describe what went wrong (dictate or type)"
                    };
                    let note_resp = ui.add(
                        egui::TextEdit::multiline(&mut state.note)
                            .id(note_id)
                            .desired_width(f32::INFINITY)
                            .desired_rows(3)
                            .interactive(!state.sending)
                            .hint_text(note_hint),
                    );
                    if note_resp.changed() && matches!(state.status, Some(Ok(_))) {
                        state.status = None;
                    }
                    if state.focus_note_requested {
                        if !state.sending {
                            ui.memory_mut(|m| m.request_focus(note_id));
                        }
                        state.focus_note_requested = false;
                    }

                    ui.add_space(6.0);
                    let contact_resp = ui.add(
                        egui::TextEdit::singleline(&mut state.contact)
                            .id(contact_id)
                            .desired_width(f32::INFINITY)
                            .interactive(!state.sending)
                            .hint_text(
                                "Reply email or handle (optional — leave blank to stay anonymous)",
                            ),
                    );
                    if contact_resp.changed() && matches!(state.status, Some(Ok(_))) {
                        state.status = None;
                    }

                    ui.add_space(6.0);
                    if widgets::disclosure_btn(
                        ui,
                        p,
                        "Included technical details (no dictated words)",
                        state.preview_open,
                        12.0,
                        false,
                        p.muted,
                    )
                    .clicked()
                    {
                        state.preview_open = !state.preview_open;
                    }
                    if state.preview_open {
                        ui.add_space(4.0);
                        Frame::default()
                            .fill(p.bg)
                            .stroke(Stroke::new(1.0_f32, p.line_soft()))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(8, 6))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&state.diagnostics_preview)
                                            .font(FontId::monospace(11.0))
                                            .color(p.muted),
                                    )
                                    .wrap()
                                    .selectable(true),
                                );
                            });
                    }

                    if let Some(status) = &state.status {
                        ui.add_space(6.0);
                        match status {
                            Ok(msg) => {
                                let ok_col = Palette::ensure_text_aa(p.green, card_bg, p.fg);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let (ck_r, _) =
                                        ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                    widgets::draw_icon(ui.painter(), ck_r, Icon::Check, ok_col);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(msg).size(12.0).color(ok_col),
                                        )
                                        .wrap(),
                                    );
                                });
                            }
                            Err(err) => {
                                let err_col = Palette::ensure_text_aa(p.rec, card_bg, p.fg);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(err).size(12.0).color(err_col),
                                    )
                                    .wrap(),
                                );
                            }
                        }
                    }
                });

            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                if state.sending {
                    let _ = widgets::primary_btn(ui, p, "Sending…", false);
                    if widgets::secondary_btn(ui, p, "Cancel", true).clicked() {
                        actions.push(UiAction::CancelProblemReport);
                    }
                } else {
                    let can_send_now = state.can_submit();
                    if widgets::primary_btn(ui, p, "Send report", can_send_now).clicked() {
                        actions.push(UiAction::SubmitProblemReport);
                    }
                    let gh_action = if state.kind == ReportKind::Crash {
                        UiAction::OpenCrashReport
                    } else {
                        UiAction::OpenBugReport
                    };
                    if widgets::secondary_btn(ui, p, "Open on GitHub", true)
                        .on_hover_text("Open a pre-filled public GitHub issue draft in your browser")
                        .clicked()
                    {
                        actions.push(gh_action);
                    }
                    if widgets::ghost_btn(ui, p, "Copy details", true)
                        .on_hover_text("Copy the scrubbed technical receipt to your clipboard")
                        .clicked()
                    {
                        actions.push(UiAction::CopyProblemReceipt);
                    }
                }
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemeId;
    use eframe::egui::{pos2, Modifiers, Rect};

    fn test_ctx() -> egui::Context {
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
        ctx.enable_accesskit();
        ctx
    }

    fn collect_texts(shape: &egui::epaint::Shape, out: &mut Vec<(String, Rect)>) {
        match shape {
            egui::epaint::Shape::Text(t) => out.push((
                t.galley.text().to_owned(),
                Rect::from_min_size(t.pos, t.galley.size()),
            )),
            egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| collect_texts(s, out)),
            _ => {}
        }
    }

    #[test]
    fn report_problem_modal_fits_compact_480x760_and_480x560_passes_accesskit_and_submits() {
        let ctx = test_ctx();
        let p = ThemeId::AtelierObsidian.palette();
        crate::theme::apply(&ctx, &p, 1.0);

        for (w, h) in [(1080.0_f32, 780.0_f32), (480.0, 760.0), (480.0, 560.0)] {
            let mut state = ReportModalState {
                open: true,
                kind: ReportKind::DeliveryIssue,
                context_badge: "Slack · Reported \"paste confirmed\" · 11:04".into(),
                diagnostics_preview: "Target: Slack\nClasses: Chrome_WidgetWin_1".into(),
                focus_note_requested: true,
                ..Default::default()
            };
            let mut actions = Vec::new();
            let mut out = egui::FullOutput::default();
            // 2-frame settle loop for constrained modal layout + AccessKitFocusGuard verification.
            for _ in 0..2 {
                actions.clear();
                out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h))),
                        ..Default::default()
                    },
                    |ctx| {
                        let _ak = crate::ui::AccessKitFocusGuard::new(ctx);
                        egui::CentralPanel::default().show(ctx, |_| {});
                        render_report_problem_modal(ctx, &p, &mut state, &mut actions);
                    },
                );
                if let Some(upd) = out.platform_output.accesskit_update.as_ref() {
                    assert!(
                        upd.nodes.iter().any(|(id, _)| *id == upd.focus),
                        "{w}x{h}: AccessKit focus {:?} must exist in emitted nodes",
                        upd.focus
                    );
                }
            }

            let mut texts = Vec::new();
            for clipped in &out.shapes {
                collect_texts(&clipped.shape, &mut texts);
            }
            // Verify scrim rect paints before modal text shapes.
            let first_text_idx = out
                .shapes
                .iter()
                .position(|cs| {
                    let mut tmp = Vec::new();
                    collect_texts(&cs.shape, &mut tmp);
                    tmp.iter().any(|(t, _)| t == "Report a problem")
                })
                .expect("modal heading must paint");
            assert!(first_text_idx > 0, "{w}x{h}: scrim must paint before modal");

            let send_rect = texts
                .iter()
                .find(|(t, _)| t == "Send report")
                .map(|(_, r)| *r)
                .expect("Send report button must render");
            let tag_rect = texts
                .iter()
                .find(|(t, _)| t == "Nothing pasted")
                .map(|(_, r)| *r)
                .expect("Nothing pasted tag must render");
            assert!(
                send_rect.max.x <= w && send_rect.max.y <= h && send_rect.min.x >= 0.0,
                "{w}x{h}: Send report button {send_rect:?} clipped outside viewport"
            );
            assert!(
                tag_rect.max.x <= w && tag_rect.max.y <= h,
                "{w}x{h}: tag button {tag_rect:?} clipped outside viewport"
            );

            // Click "Nothing pasted" tag, then re-read "Send report" rect and click it.
            assert!(!state.can_submit());
            for pressed in [true, false] {
                out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h))),
                        events: vec![
                            Event::PointerMoved(tag_rect.center()),
                            Event::PointerButton {
                                pos: tag_rect.center(),
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: Modifiers::NONE,
                            },
                        ],
                        ..Default::default()
                    },
                    |ctx| {
                        let _ak = crate::ui::AccessKitFocusGuard::new(ctx);
                        egui::CentralPanel::default().show(ctx, |_| {});
                        render_report_problem_modal(ctx, &p, &mut state, &mut actions);
                    },
                );
            }
            assert_eq!(state.selected_tag, Some(IssueQuickTag::NothingPasted));
            let mut texts_after_tag = Vec::new();
            for clipped in &out.shapes {
                collect_texts(&clipped.shape, &mut texts_after_tag);
            }
            let send_rect_enabled = texts_after_tag
                .iter()
                .find(|(t, _)| t == "Send report")
                .map(|(_, r)| *r)
                .expect("Send report button must remain visible after tag selection");
            for pressed in [true, false] {
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h))),
                        events: vec![
                            Event::PointerMoved(send_rect_enabled.center()),
                            Event::PointerButton {
                                pos: send_rect_enabled.center(),
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: Modifiers::NONE,
                            },
                        ],
                        ..Default::default()
                    },
                    |ctx| {
                        let _ak = crate::ui::AccessKitFocusGuard::new(ctx);
                        egui::CentralPanel::default().show(ctx, |_| {});
                        render_report_problem_modal(ctx, &p, &mut state, &mut actions);
                    },
                );
            }
            assert!(
                actions.iter().any(|a| matches!(a, UiAction::SubmitProblemReport)),
                "{w}x{h}: clicking Nothing pasted -> Send report must emit SubmitProblemReport, got {actions:?}"
            );
        }

        // Compact 480x560 populated overflow test: expanded preview + 6-line note + error banner
        // must keep Send report / Open on GitHub / Copy details pinned inside the viewport.
        let mut full_state = ReportModalState {
            open: true,
            kind: ReportKind::DeliveryIssue,
            context_badge: "Microsoft Edge · Reported \"sent to Windows · paste not confirmed\" · 11:04".into(),
            selected_tag: Some(IssueQuickTag::ClipboardIssue),
            note: "Line 1\nLine 2\nLine 3\nLine 4\nLine 5\nLine 6".into(),
            diagnostics_preview: "Target: Slack\nClasses: Chrome_WidgetWin_1\n".repeat(12),
            preview_open: true,
            status: Some(Err("Could not reach the report service. Please check your connection.".into())),
            ..Default::default()
        };
        // Downgrading to ReportKind::Bug must not allow empty submission via stale selected_tag.
        let downgraded = ReportModalState {
            open: true,
            kind: ReportKind::Bug,
            selected_tag: Some(IssueQuickTag::NothingPasted),
            ..Default::default()
        };
        assert!(!downgraded.can_submit());
        let mut full_actions = Vec::new();
        let mut full_out = egui::FullOutput::default();
        for _ in 0..2 {
            full_out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(480.0, 560.0))),
                    ..Default::default()
                },
                |ctx| {
                    let _ak = crate::ui::AccessKitFocusGuard::new(ctx);
                    egui::CentralPanel::default().show(ctx, |_| {});
                    render_report_problem_modal(ctx, &p, &mut full_state, &mut full_actions);
                },
            );
        }
        let mut full_texts = Vec::new();
        for clipped in &full_out.shapes {
            collect_texts(&clipped.shape, &mut full_texts);
        }
        for label in ["Send report", "Open on GitHub", "Copy details"] {
            let r = full_texts
                .iter()
                .find(|(t, _)| t == label)
                .map(|(_, r)| *r)
                .unwrap_or_else(|| panic!("480x560 populated: missing pinned button {label}"));
            assert!(
                r.max.y <= 560.0 && r.max.x <= 480.0 && r.min.x >= 0.0,
                "480x560 populated: button {label} rect {r:?} clipped outside viewport"
            );
        }
    }
}
