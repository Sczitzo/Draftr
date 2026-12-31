//! What is missing before Draftr can listen, notice the talk key and paste on a Mac.
//! The words come from `crate::permissions`. Nothing here shows on Windows.
use super::{widgets, UiAction};
use crate::permissions::{self, Mic, Need, State};
use crate::theme::{blend, Palette};
use eframe::egui::{self, vec2, Color32, CornerRadius, FontFamily, FontId, Frame, Margin, RichText, Stroke, Ui};

/// The numbered steps, one under the other.
pub(crate) fn steps(ui: &mut Ui, steps: &[String], size: f32, color: Color32) {
    for (i, step) in steps.iter().enumerate() {
        ui.add_space(3.0);
        ui.add(egui::Label::new(RichText::new(format!("{}. {step}", i + 1)).size(size).color(color)).wrap());
    }
}

pub(crate) fn fill(p: &Palette) -> Color32 {
    blend(p.surface, p.amber, if p.dark { 0.12 } else { 0.10 })
}

/// The card above everything else on the Talk page. True when it drew something.
/// "Not now" shrinks it to one line, so a missing permission is never invisible.
/// `key_trouble` is why the talk key is off although macOS allows it. It can come with "Pasting is off".
pub(crate) fn card(ui: &mut Ui, p: &Palette, state: &State, key_trouble: &str, actions: &mut Vec<UiAction>) -> bool {
    let notice = permissions::notice(state);
    if notice.is_none() && key_trouble.trim().is_empty() {
        return false;
    }
    let fill = fill(p);
    Frame::default()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, blend(p.surface, p.amber, 0.55)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(14, 11))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let words = Palette::ensure_text_aa(p.fg, fill, p.fg);
            let line = |ui: &mut Ui, text: &str| {
                ui.add(egui::Label::new(RichText::new(text).size(13.0).color(words)).wrap());
            };
            let Some(notice) = notice else {
                line(ui, key_trouble.trim());
                return;
            };
            if state.hidden {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(10.0, 4.0);
                    ui.label(RichText::new(notice.title).size(13.0).color(words));
                    if widgets::secondary_btn(ui, p, "Fix it", true).clicked() {
                        actions.push(UiAction::ShowPermissionSteps);
                    }
                });
                return;
            }
            ui.add(egui::Label::new(RichText::new(notice.title).font(FontId::new(15.0, FontFamily::Name("semibold".into()))).color(words)).wrap());
            ui.add_space(2.0);
            line(ui, &notice.says);
            if state.access.hear && !state.mic_off() && !key_trouble.trim().is_empty() {
                ui.add_space(3.0);
                line(ui, key_trouble.trim());
            }
            let has_steps = !notice.steps.is_empty();
            let open_steps = state.steps == Some(notice.need);
            if has_steps && open_steps {
                steps(ui, &notice.steps, 13.0, words);
            }
            if let Some(also) = permissions::also_keys(state) {
                ui.add_space(3.0);
                line(ui, also);
            }
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                if let Some(label) = notice.open {
                    if widgets::primary_btn(ui, p, label, true).clicked() {
                        actions.push(UiAction::OpenPermissionSettings(notice.need));
                    }
                }
                if let Some(label) = notice.ask {
                    let main = notice.open.is_none();
                    let resp = if main { widgets::primary_btn(ui, p, label, true) } else { widgets::secondary_btn(ui, p, label, true) };
                    if resp.clicked() {
                        actions.push(UiAction::AskPermission(notice.need));
                    }
                }
                if has_steps && !open_steps && widgets::ghost_btn(ui, p, "Steps", true).clicked() {
                    actions.push(UiAction::ShowPermissionSteps);
                }
                if widgets::ghost_btn(ui, p, "Not now", true).clicked() {
                    actions.push(UiAction::HidePermissionNotice);
                }
            });
        });
    ui.add_space(10.0);
    true
}

/// One permission in Settings, with what macOS says about it now.
pub(crate) struct Row {
    pub need: Need,
    pub name: &'static str,
    pub now: String,
    pub ask: Option<&'static str>,
    pub open: bool,
}

/// Every permission Draftr can use. Dictation Only has no meetings.
pub(crate) fn rows(state: &State, dictation_only: bool) -> Vec<Row> {
    let mic = state.access.mic;
    let mut rows = vec![
        Row {
            need: Need::Mic,
            name: "Microphone",
            now: match mic {
                Mic::Allowed => "Allowed".to_owned(),
                Mic::NotAsked => "macOS hasn't asked you yet".to_owned(),
                Mic::Denied => "Off. macOS asks only once, so turn it on in System Settings".to_owned(),
                Mic::Restricted => "Blocked by a work, school or Screen Time setting".to_owned(),
            },
            ask: (mic == Mic::NotAsked).then_some("Allow"),
            open: matches!(mic, Mic::Allowed | Mic::Denied),
        },
    ];
    let mut key_row = |need, name, on| {
        rows.push(Row {
            need,
            name,
            now: format!("{}. macOS calls this {}", if on { "Allowed" } else { "Off" }, permissions::page(need, state.macos)),
            ask: (!on).then_some("Ask again"),
            open: true,
        });
    };
    let access = state.access;
    if access.hear == access.press {
        key_row(Need::Keys, "Talk key and pasting", access.press);
    } else {
        // Two pages in System Settings decide this, and only one of them is right.
        key_row(Need::Keys, "Pasting", access.press);
        key_row(Need::Hearing, "Talk key", access.hear);
    }
    if !dictation_only {
        let words = permissions::about(Need::MeetingSound, state);
        rows.push(Row { need: Need::MeetingSound, name: words.title, now: words.says, ask: None, open: true });
    }
    rows
}

/// Under the rows: what to do next for the row whose button was pressed.
pub(crate) fn next_steps(state: &State) -> Option<permissions::Notice> {
    let need = state.steps?;
    let missing = match need {
        Need::Mic => state.mic_off(),
        Need::Keys | Need::Hearing => state.access.keys_missing() == Some(need),
        Need::MeetingSound => false,
    };
    missing.then(|| permissions::about(need, state))
}

/// The buttons of one row, in the look of Original's Settings.
pub(crate) fn row_buttons(ui: &mut Ui, p: &Palette, row: &Row, actions: &mut Vec<UiAction>) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if row.open && widgets::secondary_btn(ui, p, OPEN, true).on_hover_text(format!("{}: open its page in System Settings", row.name)).clicked() {
            actions.push(UiAction::OpenPermissionSettings(row.need));
        }
        if let Some(label) = row.ask {
            if widgets::secondary_btn(ui, p, label, true).clicked() {
                actions.push(UiAction::AskPermission(row.need));
            }
        }
    });
}

pub(crate) const OPEN: &str = "Open settings";
