//! First-launch privacy notice.
//!
//! Draftr sends nothing until the reader chooses Continue, and the launch update check can be
//! turned off here first. Keep this text in step with `PRIVACY.md`.

use super::{settings::setting_toggle_row, widgets};
use crate::theme::Palette;
use eframe::egui::{
    self, vec2, Align2, CornerRadius, Frame, Margin, Modifiers, RichText, Sense, Stroke, Ui,
};

pub(crate) const POLICY_URL: &str = "https://github.com/Sczitzo/draftr/blob/main/PRIVACY.md";
pub(crate) const TITLE: &str = "What Draftr sends, and when";
pub(crate) const UPDATE_TOGGLE: &str = "Check for updates on launch";

const POINTS: [(&str, &str); 5] = [
    (
        "Updates",
        "When it starts, Draftr can ask GitHub whether there is a newer version. Choose below.",
    ),
    (
        "Downloads",
        "Speech and AI models come from GitHub, Hugging Face, Ollama or Apple when you need them. After an update, Draftr may fetch a matching speech engine by itself.",
    ),
    (
        "Paid AI",
        "Off until you turn it on. Then your text, audio or a screenshot goes to the company you pick.",
    ),
    (
        "AI assistants",
        "An assistant that you connect can read your dictations, meetings, notes, tasks, words and insights.",
    ),
    (
        "Comments and reports",
        "These go to Draftr's maker only when you send one.",
    ),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Choice {
    Continue,
    ReadPolicy,
}

/// Draws the notice. `auto_check` is the live setting behind the update switch.
pub(crate) fn render(ctx: &egui::Context, p: &Palette, auto_check: &mut bool) -> Option<Choice> {
    // Escape must not count as a choice here.
    ctx.input_mut(|i| i.consume_key(Modifiers::NONE, egui::Key::Escape));
    let screen = ctx.screen_rect();
    egui::Area::new(egui::Id::new("draftr_privacy_backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .interactable(true)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(rect, CornerRadius::ZERO, p.spotlight_scrim());
        });

    let mut choice = None;
    let inner_w = (screen.width() - 64.0).clamp(240.0, 520.0);
    // The buttons stay below the scrolling text, so they show at 480×760 too.
    let text_max_h = (screen.height() - 200.0).clamp(140.0, 440.0);
    egui::Window::new(TITLE)
        .id(egui::Id::new("draftr_privacy_modal"))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .default_width(inner_w)
        .default_height(420.0)
        .max_height(640.0)
        .frame(
            Frame::default()
                .fill(p.surface)
                .stroke(Stroke::new(1.5_f32, p.accent))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(Margin::same(16)),
        )
        .show(ctx, |ui| {
            ui.ctx().memory_mut(|m| m.set_modal_layer(ui.layer_id()));
            ui.set_width(inner_w);
            ui.set_max_width(inner_w);
            egui::ScrollArea::vertical()
                .max_height(text_max_h)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.set_width(inner_w);
                    widgets::page_title(ui, p, TITLE);
                    ui.add_space(4.0);
                    paragraph(
                        ui,
                        p,
                        "Your recordings, transcripts, notes and settings stay on this computer unless you use one of these:",
                    );
                    ui.add_space(6.0);
                    for (name, text) in POINTS {
                        ui.label(RichText::new(name).size(13.5).strong().color(p.fg));
                        paragraph(ui, p, text);
                        ui.add_space(5.0);
                    }
                });
            ui.add_space(6.0);
            setting_toggle_row(ui, p, UPDATE_TOGGLE, None, auto_check);
            ui.add_space(4.0);
            paragraph(ui, p, "Nothing is sent before you choose Continue.");
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if widgets::primary_btn(ui, p, "Continue", true).clicked() {
                    choice = Some(Choice::Continue);
                }
                if widgets::ghost_btn(ui, p, "Read the privacy policy", true).clicked() {
                    choice = Some(Choice::ReadPolicy);
                }
            });
        });
    choice
}

fn paragraph(ui: &mut Ui, p: &Palette, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).size(12.5).color(p.muted)).wrap());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_link_is_one_draftr_may_open_and_the_policy_covers_every_point() {
        assert!(crate::diagnostics::validate_approved_github_url(POLICY_URL).is_ok());
        let policy = include_str!("../../PRIVACY.md");
        for heading in [
            "Update check",
            "Downloads",
            "Paid cloud AI",
            "AI assistants",
            "Comments and problem reports",
        ] {
            assert!(
                policy.contains(heading),
                "PRIVACY.md does not cover {heading}"
            );
        }
        assert!(policy.contains(UPDATE_TOGGLE));
    }
}
