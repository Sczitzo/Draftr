//! Native, human-owned review for one request covering one or more meeting tasks.
use crate::automation::{
    pending_meeting_task_proposal, resolve_meeting_task_proposal, MeetingTaskProposal,
};
use crate::theme::Palette;
use eframe::egui::{self, Frame, Margin, RichText, Stroke};
use std::path::Path;
use std::time::{Duration, Instant};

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

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Applied,
    SavedRefreshFailed,
    Rejected,
    Unavailable,
    Expired,
    Failed,
}

struct Feedback {
    request: Option<MeetingTaskProposal>,
    outcome: Outcome,
}

fn compact_label(text: &str, fallback: &str, limit: usize) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() { return fallback.into(); }
    let mut chars = text.chars();
    let mut short: String = chars.by_ref().take(limit).collect();
    if chars.next().is_some() { short.push('…'); }
    short
}

fn batch_summary(request: &MeetingTaskProposal) -> String {
    let mut previous = None;
    let meetings = request.edits().filter(|edit| {
        let id = edit.meeting_number();
        previous.replace(id) != Some(id)
    }).count();
    let noun = if meetings == 1 { "meeting" } else { "meetings" };
    format!("{} changes across {meetings} {noun}", request.edits().len())
}

impl Feedback {
    fn title(&self) -> &'static str {
        match self.outcome {
            Outcome::Applied | Outcome::SavedRefreshFailed if self.request.as_ref().is_some_and(|r| r.edits().len() > 1) => "Task changes applied",
            Outcome::Applied | Outcome::SavedRefreshFailed if self.request.as_ref().is_some_and(|r| r.edits().all(|e| e.desired_done)) => "Task marked done",
            Outcome::Applied | Outcome::SavedRefreshFailed => "Task reopened",
            Outcome::Rejected => "Request declined. No task changed.",
            Outcome::Unavailable => "The task or request changed. No task changed.",
            Outcome::Expired => "Request expired. No task changed.",
            Outcome::Failed => "Could not finish the request.",
        }
    }

    fn guidance(&self) -> Option<&'static str> {
        match self.outcome {
            Outcome::SavedRefreshFailed => Some("Saved. Reopen Meetings to refresh saved tasks."),
            Outcome::Unavailable | Outcome::Expired => Some("Ask your assistant to send a fresh request."),
            Outcome::Failed => Some("Check saved tasks in Meetings before asking again."),
            _ => None,
        }
    }
}

#[derive(Default)]
pub(crate) struct MeetingApprovalUi {
    pending: Option<MeetingTaskProposal>,
    reviewing: Option<MeetingTaskProposal>,
    next_poll: Option<Instant>,
    focus_reject: bool,
    reached_end: bool,
    error: Option<String>,
    feedback: Option<Feedback>,
}

impl MeetingApprovalUi {
    pub(crate) fn is_reviewing(&self) -> bool {
        self.reviewing.is_some()
    }

    pub(crate) fn prune_feedback(&mut self, notes: &[crate::meeting::MeetingNote]) {
        if let Some(request) = self.feedback.as_ref().and_then(|f| f.request.as_ref()) {
            if request.edits().any(|edit| !notes.iter().any(|n| n.id == edit.meeting_number())) {
                self.feedback = None;
            }
        }
    }

    pub(crate) fn forget_meeting(&mut self, id: u64) {
        let affected = |p: &MeetingTaskProposal| p.edits().any(|edit| edit.meeting_number() == id);
        if self.pending.as_ref().is_some_and(affected) {
            self.pending = None;
        }
        if self.reviewing.as_ref().is_some_and(affected) {
            self.reviewing = None;
            self.focus_reject = false;
        }
        if self.feedback.as_ref().and_then(|f| f.request.as_ref()).is_some_and(affected) {
            self.feedback = None;
        }
    }

    fn refresh(&mut self, dir: &Path) {
        match pending_meeting_task_proposal(dir) {
            Ok(pending) => {
                if self.reviewing.is_some() && self.reviewing != pending {
                    self.reviewing = None;
                    self.focus_reject = false;
                }
                if pending.is_some() && self.pending != pending {
                    self.feedback = None;
                }
                self.pending = pending;
                self.error = None;
            }
            Err(_) => {
                self.pending = None;
                self.reviewing = None;
                self.focus_reject = false;
                self.error = Some("Cannot read the request. No task was changed.".into());
            }
        }
    }

    pub(crate) fn poll(&mut self, ctx: &egui::Context, dir: &Path, writes_enabled: bool) {
        if !writes_enabled && self.next_poll.is_some() && self.error.is_none()
            && self.pending.is_none() && self.reviewing.is_none() {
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
        self.reached_end = false;
        self.focus_reject = self.reviewing.is_some();
        if self.reviewing.is_some() { self.feedback = None; }
    }

    fn decide(&mut self, dir: &Path, approved: bool) -> Result<(), String> {
        if approved && !self.reached_end && self.reviewing.as_ref().is_some_and(|r| r.edits().len() > 1) {
            return Err("Review all proposed changes before applying them.".into());
        }
        let shown = self.reviewing.take().ok_or("Review the meeting task first.")?;
        let result = resolve_meeting_task_proposal(dir, &shown, approved);
        self.refresh(dir);
        let outcome = match &result {
            Ok(()) if approved => Outcome::Applied,
            Ok(()) => Outcome::Rejected,
            Err(_) if shown.has_expired() => Outcome::Expired,
            Err(message) if message.starts_with("The saved meeting changed")
                || message.starts_with("A different meeting")
                || message.contains("no longer pending") => Outcome::Unavailable,
            Err(_) => Outcome::Failed,
        };
        if self.pending.as_ref().is_none_or(|active| active == &shown) {
            let request = matches!(outcome, Outcome::Applied | Outcome::Rejected).then_some(shown);
            self.feedback = Some(Feedback { request, outcome });
        }
        result
    }

    pub(crate) fn note_refresh_failed(&mut self) {
        if let Some(feedback) = &mut self.feedback {
            if feedback.outcome == Outcome::Applied { feedback.outcome = Outcome::SavedRefreshFailed; }
        }
    }

    pub(crate) fn render_notice(&mut self, ctx: &egui::Context, p: &Palette, on_meetings: bool) {
        let show_status = !on_meetings && self.feedback.is_some() && self.reviewing.is_none();
        if self.pending.is_none() && self.error.is_none() && !show_status {
            return;
        }
        egui::TopBottomPanel::top("meeting_task_approval_notice")
            .resizable(false)
            .frame(Frame::default().fill(p.surface).inner_margin(Margin::symmetric(16, 8)))
            .show(ctx, |ui| {
                if let Some(request) = &self.pending {
                    let clicked = ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(8.0, 4.0);
                        let can_review = self.reviewing.is_none();
                        let review = ui.add_enabled_ui(can_review, |ui| {
                            super::widgets::secondary_btn(ui, p, "Review request", can_review)
                        }).inner;
                        if request.edits().len() > 1 {
                            ui.label(RichText::new(batch_summary(request)).strong().color(p.fg));
                        } else if let Some(edit) = request.edits().next() {
                            ui.label(RichText::new("Pending task change").strong().color(p.fg));
                            if on_meetings {
                                ui.label(RichText::new(compact_label(&edit.meeting_title, "Untitled meeting", 46)).color(p.muted));
                            }
                        }
                        review.clicked()
                    }).inner;
                    if clicked { self.open_review(); }
                } else if let Some(error) = &self.error {
                    ui.label(RichText::new(error).color(p.fg));
                } else if show_status {
                    self.render_feedback(ui, p, false);
                }
            });
    }

    pub(crate) fn render_meetings_feedback(&mut self, ui: &mut egui::Ui, p: &Palette) {
        if self.render_feedback(ui, p, true) { ui.add_space(7.0); }
    }

    fn render_feedback(&mut self, ui: &mut egui::Ui, p: &Palette, details: bool) -> bool {
        if self.reviewing.is_some() { return false; }
        let Some(feedback) = &self.feedback else { return false };
        let mut dismiss = false;
        Frame::default().fill(p.surface).stroke(Stroke::new(1.0_f32, p.line))
            .corner_radius(8).inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(9.0, 4.0);
                    ui.label(RichText::new(feedback.title()).strong().color(p.fg));
                    if let Some(request) = feedback.request.as_ref().filter(|_| details) {
                        if request.edits().len() > 1 {
                            ui.label(RichText::new(batch_summary(request)).color(p.muted));
                        } else if let Some(edit) = request.edits().next() {
                            ui.label(RichText::new(compact_label(&edit.meeting_title, "Untitled meeting", 52)).color(p.muted));
                        }
                    }
                    dismiss = super::widgets::secondary_btn(ui, p, "Dismiss", true).clicked();
                });
                if let Some(edit) = feedback.request.as_ref().filter(|r| details && r.edits().len() == 1)
                    .and_then(|r| r.edits().next()) {
                    ui.label(RichText::new(compact_label(&edit.task_text, "Meeting task", 100)).color(p.fg));
                }
                if let Some(guidance) = feedback.guidance() {
                    ui.label(RichText::new(guidance).color(p.muted));
                }
            });
        if dismiss { self.feedback = None; }
        true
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
        let first = shown.edits().next()?;
        let batch = shown.edits().len() > 1;
        let current = !shown.has_expired() && self.pending.as_ref() == Some(shown);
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
                if batch {
                    ui.heading(RichText::new("Review task changes").color(p.fg));
                    ui.label(RichText::new(batch_summary(shown)).strong().color(p.fg));
                    ui.label(RichText::new("One decision applies to every change below.").color(p.fg));
                } else {
                    ui.heading(RichText::new("Review meeting task change").color(p.fg));
                    ui.label(RichText::new("Only you can apply this change. Nothing has changed yet.").color(p.fg));
                }
                ui.add_space(9.0);
                let label = |done| if done { "Done" } else { "Open" };
                let scroll_id = "meeting_task_edits";
                if focus_reject {
                    // A previous review's saved scroll position must never unlock a new request.
                    egui::scroll_area::State::default().store(ctx, ui.make_persistent_id(egui::Id::new(scroll_id)));
                }
                let review = egui::ScrollArea::vertical()
                    .id_salt(scroll_id)
                    .animated(false)
                    .max_height((ctx.screen_rect().height() - 305.0).clamp(75.0, 415.0))
                    .show_viewport(ui, |ui, viewport| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        let mut meeting = None;
                        for edit in shown.edits() {
                            if meeting != Some(edit.meeting_number()) {
                                if meeting.is_some() { ui.separator(); }
                                meeting = Some(edit.meeting_number());
                                ui.label(RichText::new(format!("Meeting #{}", edit.meeting_number())).small().color(p.muted));
                                let title = if edit.meeting_title.trim().is_empty() { "Untitled meeting" } else { &edit.meeting_title };
                                ui.add(egui::Label::new(RichText::new(title).strong().color(p.fg)).wrap());
                                let date = if edit.meeting_date.trim().is_empty() { "No saved date" } else { &edit.meeting_date };
                                ui.add(egui::Label::new(RichText::new(date).color(p.muted)).wrap());
                            }
                            ui.add_space(4.0);
                            ui.label(RichText::new(format!("Task #{}: {} to {}", edit.task_number(),
                                label(edit.current_done), label(edit.desired_done))).strong().color(p.fg));
                            ui.add(egui::Label::new(RichText::new(&edit.task_text).size(16.0).color(p.fg)).wrap());
                        }
                        let page = viewport.height() * 0.85;
                        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::PageDown)) {
                            ui.scroll_with_delta(egui::vec2(0.0, -page));
                        } else if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::PageUp)) {
                            ui.scroll_with_delta(egui::vec2(0.0, page));
                        }
                        viewport.bottom()
                    });
                // Use the painted viewport, not a pending scroll offset.
                if !ui.is_sizing_pass() && ui.is_visible() {
                    self.reached_end |= review.inner + 0.5 >= review.content_size.y;
                }
                ui.add_space(8.0);
                if !current {
                    let message = if shown.has_expired() {
                        "Request expired. Nothing changed. Ask your assistant to send it again."
                    } else {
                        "This request is no longer current. Nothing changed."
                    };
                    ui.label(RichText::new(message).color(p.muted));
                } else if !writes_enabled {
                    ui.label(RichText::new("Assistant changes are off (Settings → Integrations). Nothing will change.").color(p.muted));
                }
                if current {
                    let hint = if !self.reached_end {
                        "Scroll to the end to enable approval. Use Page Up or Page Down."
                    } else if batch {
                        "Cancel keeps this request. Reject all declines every change."
                    } else {
                        "Cancel keeps this request. Reject declines it."
                    };
                    ui.label(RichText::new(hint).small().color(p.muted));
                }
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    let reject = super::widgets::secondary_btn(ui, p, if batch { "Reject all" } else { "Reject" }, current);
                    let cancel = super::widgets::secondary_btn(ui, p, "Cancel", true);
                    if focus_reject {
                        if current { reject.request_focus(); } else { cancel.request_focus(); }
                        ctx.request_repaint();
                    }
                    let apply_label = if batch { "Apply all" } else if first.desired_done { "Apply: mark Done" } else { "Apply: mark Open" };
                    let focused = ctx.input(|i| i.focused && !i.viewport().close_requested());
                    let can_apply = current && writes_enabled && focused && !focus_reject && self.reached_end;
                    // Use a disabled UI scope as well as the themed disabled style:
                    // the scope exposes the disabled state to native accessibility.
                    let apply = ui.add_enabled_ui(can_apply, |ui| {
                        super::widgets::primary_btn(ui, p, apply_label, can_apply)
                    }).inner;
                    for response in [&reject, &cancel, &apply] { paint_focus(ui, response, p); }
                    if reject.clicked() { Some(ReviewAction::Reject) }
                    else if cancel.clicked() { Some(ReviewAction::Cancel) }
                    else if can_apply && apply.clicked() { Some(ReviewAction::Apply) }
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
            let decision = self.decide(dir, approved).map(|()| approved);
            ctx.request_repaint();
            Some(decision)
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
        let shown = ui.reviewing.as_ref().unwrap().edits().next().unwrap();
        assert_eq!(shown.meeting_title, "Teaser production check-in");
        assert!(!shown.current_done && shown.desired_done);
        ui.decide(&fixture, false).unwrap();
        assert_eq!(ui.feedback.as_ref().unwrap().outcome, Outcome::Rejected);
        assert_eq!(std::fs::read(&path).unwrap(), raw);
        request();
        ui.refresh(&fixture);
        ui.open_review();
        assert!(ui.feedback.is_none(), "a new review clears old feedback");
        ui.decide(&fixture, true).unwrap();
        assert_eq!(ui.feedback.as_ref().unwrap().title(), "Task marked done");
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
                state.render_notice(gui, &palette, true);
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
        let check_themes = |ui: &MeetingApprovalUi, labels: &[&str]| {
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
                            state.render_notice(ctx, &palette, true);
                            assert!(state.render_dialog(ctx, &palette, &fixture, true).is_none());
                        },
                    );
                    let _ = render(&mut state);
                    let snapshot = render(&mut state);
                    for label in labels {
                        assert!(find_text(&snapshot, label).is_some(),
                            "{label} missing or clipped in {} at {w}x{h}", theme.label());
                    }
                }
            }
        };
        check_themes(&ui, &["Review meeting task change", "Reject", "Cancel", "Apply: mark Done"]);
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

        ui.forget_meeting(102);
        assert!(ui.feedback.is_some());
        ui.prune_feedback(&crate::meeting::load_meetings_from_strict(&path).unwrap());
        assert!(ui.feedback.is_some());
        ui.prune_feedback(&[]);
        assert!(ui.feedback.is_none());

        // A request that expires during review must leave disk and the dialog.
        std::fs::write(&path, &raw).unwrap();
        request();
        ui.refresh(&fixture);
        ui.open_review();
        let stale = ui.reviewing.clone().unwrap();
        let valid = std::fs::read(fixture.join("meeting-task-approval.json")).unwrap();
        std::fs::write(fixture.join("meeting-task-approval.json"), b"{").unwrap();
        ui.refresh(&fixture);
        assert!(!ui.is_reviewing() && ui.pending.is_none());
        std::fs::write(fixture.join("meeting-task-approval.json"), valid).unwrap();
        ui.refresh(&fixture);
        ui.open_review();
        let mut expired = serde_json::to_value(&stale).unwrap();
        expired["created_unix"] = json!(1);
        let record = fixture.join("meeting-task-approval.json");
        {
            let _lock = crate::storage::DataWriteLock::acquire().unwrap();
            std::fs::write(&record, serde_json::to_vec(&expired).unwrap()).unwrap();
            ui.refresh(&fixture);
        }
        assert!(!record.exists() && !ui.is_reviewing() && ui.pending.is_none());
        assert!(ui.feedback.is_none());
        assert!(resolve_meeting_task_proposal(&fixture, &stale, true).is_err());

        request();
        ui.refresh(&fixture);
        ui.open_review();
        let old = ui.reviewing.clone().unwrap();
        let delete = |id| crate::meeting::mutate_meetings_locked_at(&fixture, |notes| {
            notes.retain(|note| note.id != id);
            true
        }).unwrap();
        delete(102);
        ui.forget_meeting(102);
        assert!(record.exists() && ui.is_reviewing());
        delete(101);
        ui.forget_meeting(101);
        assert!(!record.exists() && ui.pending.is_none() && !ui.is_reviewing());
        // Restoring even the byte-identical record must not restore consent.
        std::fs::write(&path, &raw).unwrap();
        let mut restarted = MeetingApprovalUi::default();
        restarted.refresh(&fixture);
        assert!(restarted.pending.is_none());
        assert!(resolve_meeting_task_proposal(&fixture, &old, true).is_err());
        request();
        assert!(resolve_meeting_task_proposal(&fixture, &old, true).is_err());
        restarted.refresh(&fixture);
        restarted.open_review();
        restarted.decide(&fixture, false).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), raw);

        // Mixed batch. Exercise the actual controls with distinct meetings and directions.
        let mut batch = before.clone();
        batch[0]["action_items"].as_array_mut().unwrap().push(json!("Confirm Thursday release"));
        batch[0]["completed_action_items"] = json!([false, false]);
        batch[1]["completed_action_items"][0] = json!(true);
        batch[1]["action_items"][0] = json!("Review the revised cut");
        let batch_raw = serde_json::to_vec(&batch).unwrap();
        std::fs::write(&path, &batch_raw).unwrap();
        let stage = || {
            let response = execute_tool(&ctx, "manage_task", &json!({
                "action": "batch", "changes": [
                    {"action": "set_open", "task_key": "meeting:102:0"},
                    {"action": "set_done", "task_key": "meeting:101:1"},
                    {"action": "set_done", "task_key": "meeting:101:0"}
                ]
            })).unwrap();
            assert_eq!(response["status"], "pending_approval");
        };
        let key = |key| egui::Event::Key {
            key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE,
        };
        stage();
        ui.refresh(&fixture);
        ui.open_review();
        assert!(ui.decide(&fixture, true).is_err(), "opening alone cannot approve a batch");
        assert_eq!(std::fs::read(&path).unwrap(), batch_raw);
        assert!(ui.is_reviewing());
        let _ = frame(&mut ui, vec![]);
        let _ = frame(&mut ui, vec![]);
        check_themes(&ui, &[
            "3 changes across 2 meetings", "Meeting #101", "Teaser production check-in", "2026-12-15 10:30",
            "Task #1: Open to Done", "Send the first cut by Thursday at 1 p.m.",
            "Task #2: Open to Done", "Confirm Thursday release",
            "Meeting #102", "Teaser production follow-up", "2026-12-17 10:30",
            "Task #1: Done to Open", "Review the revised cut", "Reject all", "Cancel", "Apply all",
        ]);
        let _ = frame(&mut ui, vec![key(egui::Key::Escape)]);
        assert!(!ui.is_reviewing() && ui.pending.is_some());
        click(&mut ui, "Review request");
        let _ = frame(&mut ui, vec![key(egui::Key::Enter)]);
        assert!(!ui.is_reviewing() && ui.pending.is_none(), "default Enter rejects all");
        assert_eq!(std::fs::read(&path).unwrap(), batch_raw);

        stage();
        ui.refresh(&fixture);
        click(&mut ui, "Review request");
        click(&mut ui, "Apply all");
        let changed: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(changed[0]["completed_action_items"], json!([true, true]));
        assert_eq!(changed[1]["completed_action_items"][0], false);
        assert_eq!(ui.feedback.as_ref().unwrap().title(), "Task changes applied");
        ui.forget_meeting(102);
        assert!(ui.feedback.is_none());

        batch[0]["action_items"][0] = json!("A long task. ".repeat(160));
        let long_raw = serde_json::to_vec(&batch).unwrap();
        std::fs::write(&path, &long_raw).unwrap();
        stage();
        ui.refresh(&fixture);
        click(&mut ui, "Review request");
        click(&mut ui, "Apply all");
        assert!(ui.is_reviewing(), "must reach the final edit first");
        assert_eq!(std::fs::read(&path).unwrap(), long_raw);
        for _ in 0..12 {
            let _ = frame(&mut ui, vec![key(egui::Key::PageDown)]);
        }
        let last = frame(&mut ui, vec![]);
        assert!(find_text(&last, "Review the revised cut").is_some());
        assert!(ui.reached_end, "keyboard navigation must unlock approval");
        click(&mut ui, "Cancel");
        click(&mut ui, "Review request");
        click(&mut ui, "Apply all");
        assert!(ui.is_reviewing(), "reopening starts a new review");
        delete(102);
        ui.forget_meeting(102);
        assert!(!record.exists() && ui.pending.is_none() && !ui.is_reviewing());

        std::fs::remove_file(&path).unwrap();
        std::fs::remove_file(fixture.join("settings.json")).unwrap();
        std::fs::remove_dir(&fixture).unwrap();
    }
}
