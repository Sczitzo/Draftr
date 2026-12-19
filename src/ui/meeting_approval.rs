//! Native, human-owned review for a single meeting task request.
use crate::automation::{
    pending_meeting_task_proposal, resolve_meeting_task_proposal, MeetingTaskProposal,
};
use crate::theme::Palette;
use eframe::egui::{self, Frame, Margin, RichText, Stroke};
use std::path::Path;

#[derive(PartialEq, Eq)]
enum ReviewAction {
    Reject,
    Cancel,
    Apply,
}

fn paint_focus(ui: &egui::Ui, response: &egui::Response, p: &Palette) {
    if response.has_focus() {
        ui.painter().rect_stroke(
            response.rect.expand(2.0),
            8.0,
            Stroke::new(2.0_f32, p.fg),
            egui::StrokeKind::Outside,
        );
    }
}
use std::time::{Duration, Instant};

#[derive(Default)]
pub(crate) struct MeetingApprovalUi {
    pending: Option<MeetingTaskProposal>,
    reviewing: Option<MeetingTaskProposal>,
    next_poll: Option<Instant>,
    focus_reject: bool,
    error: Option<String>,
}

impl MeetingApprovalUi {
    pub(crate) fn is_reviewing(&self) -> bool {
        self.reviewing.is_some()
    }

    fn refresh(&mut self, dir: &Path) {
        match pending_meeting_task_proposal(dir) {
            Ok(pending) => {
                self.pending = pending;
                self.error = None;
            }
            Err(_) => {
                self.pending = None;
                self.error = Some("Cannot read the request. No task was changed.".into());
            }
        }
    }

    pub(crate) fn poll(&mut self, ctx: &egui::Context, dir: &Path, writes_enabled: bool) {
        if !writes_enabled && self.pending.is_none() && self.reviewing.is_none() {
            return;
        }
        let now = Instant::now();
        if self.next_poll.is_none_or(|next| now >= next) {
            self.refresh(dir);
            self.next_poll = Some(now + Duration::from_millis(900));
        }
        ctx.request_repaint_after(Duration::from_millis(900));
    }

    fn open_review(&mut self) {
        self.reviewing = self.pending.clone();
        self.focus_reject = self.reviewing.is_some();
    }

    fn decide(&mut self, dir: &Path, approved: bool) -> Result<(), String> {
        let shown = self.reviewing.take().ok_or("Review the meeting task first.")?;
        let result = resolve_meeting_task_proposal(dir, &shown, approved);
        self.refresh(dir);
        result
    }

    pub(crate) fn render_notice(&mut self, ctx: &egui::Context, p: &Palette) {
        if self.pending.is_none() && self.error.is_none() {
            return;
        }
        egui::TopBottomPanel::top("meeting_task_approval_notice")
            .resizable(false)
            .frame(Frame::default().fill(p.surface).inner_margin(Margin::symmetric(16, 8)))
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if self.pending.is_some() {
                        ui.label(
                            RichText::new("Meeting task change requested")
                                .strong()
                                .color(p.fg),
                        );
                        if super::widgets::secondary_btn(ui, p, "Review request", self.reviewing.is_none()).clicked() {
                            self.open_review();
                        }
                    } else if let Some(error) = &self.error {
                        ui.label(RichText::new(error).color(p.fg));
                    }
                });
            });
    }

    /// Returns a user decision only after an explicit control in the native dialog fires.
    pub(crate) fn render_dialog(
        &mut self,
        ctx: &egui::Context,
        p: &Palette,
        dir: &Path,
        writes_enabled: bool,
    ) -> Option<Result<bool, String>> {
        let shown = self.reviewing.as_ref()?;
        let current = self.pending.as_ref() == Some(shown);
        let focus_reject = std::mem::take(&mut self.focus_reject);
        let result = egui::Modal::new(egui::Id::new("meeting_task_approval_modal"))
            .frame(
                Frame::default()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0_f32, p.line))
                    .corner_radius(10)
                    .inner_margin(Margin::same(16)),
            )
            .show(ctx, |ui| {
                let width = (ctx.screen_rect().width() - 56.0).clamp(185.0, 420.0);
                ui.set_width(width);
                ui.set_max_width(width);
                ui.label(RichText::new("DRAFTR  /  ASSISTANT REQUEST").small().color(p.muted));
                ui.heading(RichText::new("Review meeting task change").color(p.fg));
                ui.label(RichText::new("Only you can apply this change. Nothing has changed yet.").color(p.fg));
                ui.add_space(9.0);
                egui::ScrollArea::vertical()
                    .max_height((ctx.screen_rect().height() - 280.0).clamp(75.0, 325.0))
                    .show(ui, |ui| {
                        ui.label(RichText::new(format!("Meeting #{}", shown.meeting_number())).small().color(p.muted));
                        let meeting = if shown.meeting_title.trim().is_empty() { "Untitled meeting" } else { &shown.meeting_title };
                        ui.label(RichText::new(meeting).strong().color(p.fg));
                        let date = if shown.meeting_date.trim().is_empty() { "No saved date" } else { &shown.meeting_date };
                        ui.label(RichText::new(date).color(p.muted));
                        ui.add_space(7.0);
                        ui.label(RichText::new(format!("Exact task #{}", shown.task_number())).small().color(p.muted));
                        ui.label(RichText::new(&shown.task_text).strong().color(p.fg));
                    });
                ui.add_space(8.0);
                let label = |done| if done { "Done" } else { "Open" };
                ui.label(RichText::new(format!(
                    "{}  →  {}", label(shown.current_done), label(shown.desired_done)
                )).strong().color(p.fg));
                if !current {
                    ui.label(RichText::new("This request is no longer current. Cancel and review the latest request.").color(p.muted));
                } else if !writes_enabled {
                    ui.label(RichText::new("MCP writes are off. Nothing will change.").color(p.muted));
                }
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    let reject = super::widgets::secondary_btn(ui, p, "Reject", current);
                    let cancel = super::widgets::secondary_btn(ui, p, "Cancel", true);
                    if focus_reject {
                        if current { reject.request_focus(); } else { cancel.request_focus(); }
                        ctx.request_repaint();
                    }
                    let apply_label = if shown.desired_done { "Apply: mark Done" } else { "Apply: mark Open" };
                    let focused = ctx.input(|i| i.focused && !i.viewport().close_requested());
                    let can_apply = current && writes_enabled && focused && !focus_reject;
                    // Use a disabled UI scope as well as the themed disabled style:
                    // the scope exposes the disabled state to native accessibility.
                    let apply = ui.add_enabled_ui(can_apply, |ui| {
                        super::widgets::primary_btn(ui, p, apply_label, can_apply)
                    }).inner;
                    for response in [&reject, &cancel, &apply] { paint_focus(ui, response, p); }
                    if reject.clicked() { Some(ReviewAction::Reject) }
                    else if cancel.clicked() { Some(ReviewAction::Cancel) }
                    else if apply.clicked() { Some(ReviewAction::Apply) }
                    else { None }
                }).inner
            });

        if !result.is_top_modal {
            return None;
        }
        if result.should_close() || result.inner == Some(ReviewAction::Cancel) {
            self.reviewing = None;
            None
        } else if let Some(action) = result.inner {
            let approved = action == ReviewAction::Apply;
            Some(self.decide(dir, approved).map(|()| approved))
        } else {
            None
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::automation::{execute_tool, AutomationContext};
    use serde_json::json;

    #[test]
    fn focused_dialog_requires_review_and_approval() {
        let dir = std::env::temp_dir().join(format!(
            "draftr-review-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos(),
        ));
        std::fs::create_dir(&dir).unwrap();
        let fixture = std::fs::canonicalize(&dir).unwrap();
        assert_ne!(fixture, crate::storage::data_dir());
        let meeting = |id, name, date| json!({
            "id": id, "ts": date, "title": name, "duration_secs": 40,
            "loopback_used": false, "transcript": "Fictional sample",
            "action_items": ["Send the first cut by Thursday at 1 p.m."],
            "completed_action_items": [false]
        });
        let before = json!([
            meeting(101, "Teaser production check-in", "2026-12-15 10:30"),
            meeting(102, "Teaser production follow-up", "2026-12-17 10:30")
        ]);
        std::fs::write(fixture.join("settings.json"), br#"{"mcp_allow_writes":true}"#).unwrap();
        let path = fixture.join("meetings.json");
        std::fs::write(&path, serde_json::to_vec(&before).unwrap()).unwrap();
        let raw = std::fs::read(&path).unwrap();
        let ctx = AutomationContext::for_dir(fixture.clone(), Some(true));
        let request = || {
            let response = execute_tool(&ctx, "manage_task", &json!({
                "action": "set_done", "task_key": "meeting:101:0"
            })).unwrap();
            assert_eq!(response["status"], "pending_approval");
        };
        let mut ui = MeetingApprovalUi::default();
        request();
        ui.refresh(&fixture);
        assert!(ui.pending.is_some());
        assert!(ui.reviewing.is_none(), "request must not pop up the dialog");
        assert!(ui.decide(&fixture, true).is_err(), "approval requires the review to be opened first");
        assert_eq!(std::fs::read(&path).unwrap(), raw);
        ui.open_review();
        let shown = ui.reviewing.as_ref().unwrap();
        assert_eq!(shown.meeting_title, "Teaser production check-in");
        assert!(!shown.current_done && shown.desired_done);
        ui.decide(&fixture, false).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), raw);
        request();
        ui.refresh(&fixture);
        ui.open_review();
        ui.decide(&fixture, true).unwrap();
        let actual: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(actual[0]["completed_action_items"][0], true);
        assert_eq!(actual[1], before[1]);
        assert!(ui.decide(&fixture, true).is_err());
        std::fs::write(&path, &raw).unwrap();
        request();
        ui.refresh(&fixture);

        // Exercise the actual production widgets at Compact size as well as the
        // controller: enqueueing cannot pop open the approval or save the task.
        let palette = crate::theme::ThemeId::AtelierObsidian.palette();
        let gui = egui::Context::default();
        crate::app::install_fonts(&gui);
        crate::theme::apply(&gui, &palette, 1.0);
        let frame = |state: &mut MeetingApprovalUi, events| gui.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(480.0, 760.0))),
                events,
                ..Default::default()
            },
            |gui| {
                state.render_notice(gui, &palette);
                let _ = state.render_dialog(gui, &palette, &fixture, true);
            }
        );
        let find_text = |out: &egui::FullOutput, name: &str| out.shapes.iter().find_map(|shape| {
            let egui::Shape::Text(text) = &shape.shape else { return None };
            let rect = egui::Rect::from_min_size(text.pos, text.galley.size());
            (text.galley.text() == name && shape.clip_rect.contains_rect(rect)).then(|| rect.center())
        });
        // Exercise the actual dialog renderer in every installed palette,
        // including legacy saved palettes, at the supported compact and desk sizes.
        for theme in crate::theme::ThemeId::ALL {
            let palette = theme.palette();
            for (w, h) in [(480.0, 760.0), (920.0, 720.0)] {
                let theme_ctx = egui::Context::default();
                crate::app::install_fonts(&theme_ctx);
                crate::theme::apply(&theme_ctx, &palette, 1.0);
                let mut state = MeetingApprovalUi {
                    pending: ui.pending.clone(),
                    ..Default::default()
                };
                state.open_review();
                let render = |state: &mut MeetingApprovalUi| theme_ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO, egui::vec2(w, h),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        state.render_notice(ctx, &palette);
                        assert!(state.render_dialog(ctx, &palette, &fixture, true).is_none());
                    },
                );
                let _ = render(&mut state);
                let snapshot = render(&mut state);
                for label in ["Review meeting task change", "Reject", "Cancel", "Apply: mark Done"] {
                    assert!(find_text(&snapshot, label).is_some(),
                        "{label} missing or clipped in {} at {w}x{h}", theme.label());
                }
            }
        }
        let click = |state: &mut MeetingApprovalUi, name: &str| {
            let _ = frame(state, vec![]);
            let out = frame(state, vec![]);
            let pos = find_text(&out, name).unwrap_or_else(|| panic!("{name} is not visible in Compact"));
            for pressed in [true, false] {
                let _ = frame(state, vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE,
                    },
                ]);
            }
        };
        click(&mut ui, "Review request");
        let after_review = frame(&mut ui, vec![]);
        assert!(find_text(&after_review, "Review meeting task change").is_some());
        assert!(find_text(&after_review, "Apply: mark Done").is_some());
        assert!(find_text(&after_review, "Reject").is_some());
        assert_eq!(std::fs::read(&path).unwrap(), raw);
        assert!(find_text(&after_review, "Cancel").is_some());
        click(&mut ui, "Cancel");
        assert!(ui.reviewing.is_none() && ui.pending.is_some(), "Cancel dismisses; it does not decide");
        assert_eq!(std::fs::read(&path).unwrap(), raw);
        click(&mut ui, "Review request");
        let _ = frame(&mut ui, vec![egui::Event::Key {
            key: egui::Key::Escape, physical_key: None, pressed: true,
            repeat: false, modifiers: egui::Modifiers::NONE,
        }]);
        assert!(!ui.is_reviewing() && ui.pending.is_some(), "Esc dismisses without deciding");
        assert_eq!(std::fs::read(&path).unwrap(), raw);
        click(&mut ui, "Review request");
        click(&mut ui, "Reject");
        assert_eq!(std::fs::read(&path).unwrap(), raw);
        request();
        ui.refresh(&fixture);
        click(&mut ui, "Review request");
        click(&mut ui, "Apply: mark Done");
        let actual_after_click: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(actual_after_click, actual);

        std::fs::remove_file(&path).unwrap();
        std::fs::remove_file(fixture.join("settings.json")).unwrap();
        std::fs::remove_dir(&fixture).unwrap();
    }
}
