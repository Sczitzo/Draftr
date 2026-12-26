//! Home while you talk, in the new pages: your words, large.
//!
//! They stay five seconds after you finish, then the dashboard returns. Pointing at them keeps them,
//! and so does a failed paste.
use super::*;
use crate::storage::HistoryEntry;
use crate::ui::look_pages::{self as look, Kind};
use eframe::egui::{style::ScrollAnimation, Id};
use std::time::{Duration, Instant};

pub(crate) const STAY: Duration = Duration::from_secs(5);
/// Room for three lines, so the buttons don't move with every line you say.
const LOW: f32 = 106.0;

/// The words you just said.
#[derive(Clone, Debug)]
pub(crate) struct Landed {
    pub(crate) text: String,
    /// Where they went, in a few words.
    went: String,
    /// The title and what to do, when they didn't land. Then they stay until you put them away.
    trouble: Option<(&'static str, String)>,
    /// Their copy in Kept. When that is gone, so are they.
    kept: Option<u64>,
    voice_test: bool,
    pub(crate) until: Instant,
    area: Rect,
    /// Where the mouse was when they appeared. One that was already there isn't pointing at them.
    mouse: Option<Option<Pos2>>,
    focused: bool,
}

impl Landed {
    /// `kept` is the copy in Kept and why it is there.
    pub(crate) fn new(entry: &HistoryEntry, kept: Option<(u64, &str)>) -> Option<Self> {
        let (text, app, voice_test) = (entry.text().trim(), entry.app_name.trim(), entry.kind == "voice_test");
        if text.is_empty() || entry.kind == "file_import" {
            return None;
        }
        let why = |or: &str| kept.map_or(or, |k| k.1.split_once(" · ").map_or(k.1, |w| w.1)).to_owned();
        let trouble = match entry.outcome.as_str() {
            "kept in Draftr" => Some(("Your text is safe", why("I couldn't type it there."))),
            "copied to clipboard" => Some(("Press Ctrl+V", "I couldn't type it there, so I copied it for you.".to_owned())),
            "sent to Windows · paste not confirmed" | "saved · delivery not confirmed" => {
                Some(("Did it arrive?", format!("I sent your words, but I couldn't see them land. {}", widgets::CHECK_THE_APP)))
            }
            _ => None,
        };
        let went = match entry.outcome.as_str() {
            _ if voice_test => "Voice test".to_owned(),
            "added to Prompt Lab" => "Saved in Draftr".to_owned(),
            "paste confirmed" if !app.is_empty() => format!("Typed in {app}"),
            // Nothing proves these arrived, so don't say they did.
            _ if !app.is_empty() => format!("Sent to {app}"),
            _ => String::new(),
        };
        Some(Self::with(text, went, trouble, kept.map(|k| k.0), voice_test))
    }

    /// History couldn't be saved, so this may be the only copy.
    pub(crate) fn unsaved(text: &str, why: &str, kept: Option<u64>) -> Self {
        Self::with(text.trim(), String::new(), Some(("Copy this first", why.to_owned())), kept, false)
    }

    fn with(text: &str, went: String, trouble: Option<(&'static str, String)>, kept: Option<u64>, voice_test: bool) -> Self {
        Self {
            text: text.to_owned(),
            went,
            trouble,
            kept,
            voice_test,
            until: Instant::now() + STAY,
            area: Rect::NOTHING,
            mouse: None,
            focused: false,
        }
    }

    #[cfg(test)]
    pub(crate) fn focused(&self) -> bool {
        self.focused
    }

    fn stays(&mut self, ui: &Ui, now: Instant, kept: &[u64]) -> bool {
        if self.trouble.is_some() {
            return self.kept.is_none_or(|id| kept.contains(&id));
        }
        let mouse = ui.input(|i| i.pointer.hover_pos());
        let moved = *self.mouse.get_or_insert(mouse) != mouse;
        if self.focused || moved && ui.rect_contains_pointer(self.area) {
            self.until = now + STAY;
        }
        now < self.until
    }
}

/// Draws your words in place of the dashboard, if there are any to show now.
pub(super) fn render(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    dictate_ui: &mut DictateUiState,
    now: &home::Now,
    actions: &mut Vec<UiAction>,
) -> bool {
    let time = Instant::now();
    let typing = ui.memory(|m| m.has_focus(Id::new(DICTATE_SANDBOX_ID)));
    let kept = &dictate_ui.kept.ids;
    let gone = now.recording
        || view.file_import.active
        || dictate_ui.landed.as_mut().is_some_and(|l| !l.stays(ui, time, kept) || l.voice_test && typing);
    if gone {
        dictate_ui.landed = None;
    }
    let busy = now.recording || now.working;
    let shown = busy || dictate_ui.landed.is_some();
    if !std::mem::replace(&mut dictate_ui.talking, shown) && shown {
        // You may have scrolled down to your last words.
        ui.scroll_to_rect_animation(Rect::from_min_size(ui.cursor().min, Vec2::ZERO), Some(Align::Min), ScrollAnimation::none());
    }
    if !shown {
        return false;
    }

    let landed = if busy { None } else { dictate_ui.landed.as_mut() };
    let (title, small) = title(view, dictate_ui.recording_mode, dictate_ui.voice_test, dictate_ui.hands_free, now, landed.as_deref());
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let w = ui.available_width() - 38.0;
        ui.allocate_ui_with_layout(vec2(w, 0.0), Layout::top_down(Align::Min), |ui| {
            ui.set_width(w);
            look::head(ui, p, title, &small, &[]);
        });
        home::options_symbol(ui, p, view, actions);
    });
    ui.add_space(8.0);
    if now.recording {
        sound(ui, p, view);
    } else if let Some((_, why)) = landed.as_ref().and_then(|l| l.trouble.as_ref()) {
        let ink = Palette::ensure_text_aa(p.amber, p.bg, p.fg);
        ui.add(egui::Label::new(RichText::new(why).size(14.0).color(ink)).wrap());
    }
    ui.add_space(12.0);

    let top = ui.cursor().min;
    words(ui, p, view, &dictate_ui.live_clean_stream, dictate_ui.lively, now, landed.as_ref().map(|l| l.text.as_str()), actions);
    ui.add_space((LOW - (ui.cursor().top() - top.y)).max(0.0) + 12.0);
    // The tour's first stop is the round button. While you talk, that is here.
    let here = Rect::from_min_max(top, pos2(top.x + ui.available_width(), ui.cursor().top()));
    view.tour_registry.track("dictate.puck", &ui.interact(here, Id::new("home words"), Sense::hover()));

    let mut later = false;
    if now.recording {
        look::buttons(ui, |ui| {
            if look::button(ui, p, "Finish", Kind::Main, true, "").clicked() {
                actions.push(UiAction::FinishDictation);
            }
            if look::button(ui, p, "Discard", Kind::Plain, true, "").clicked() {
                actions.push(UiAction::CancelDictation);
            }
        });
        ui.add_space(8.0);
        look::note(ui, p, &hint(view, dictate_ui.recording_mode, dictate_ui.voice_test, dictate_ui.hands_free));
    } else if let Some(landed) = landed {
        look::buttons(ui, |ui| {
            let can = landed.kept.is_none() || !view.clipboard_recovery;
            let copy = look::button(ui, p, "Copy", Kind::Main, can, "");
            if copy.clicked() {
                actions.push(landed.kept.map_or_else(|| UiAction::CopyText(landed.text.clone(), "Copied"), UiAction::CopyKept));
            }
            landed.focused = copy.has_focus();
            if landed.trouble.is_some() {
                if look::button(ui, p, "Report it", Kind::Plain, true, "").clicked() {
                    actions.push(UiAction::OpenProblemReportLatest);
                }
                let tip = if landed.kept.is_some() { "Back to Home. Your words stay in Kept." } else { "Back to Home. Your words stay in History." };
                later = look::button(ui, p, "Later", Kind::Plain, true, tip).clicked();
            }
        });
        landed.area = Rect::from_min_max(top, pos2(here.right(), ui.cursor().top()));
        if landed.trouble.is_none() {
            ui.ctx().request_repaint_after(landed.until.saturating_duration_since(time));
        }
    } else {
        ui.add_space(look::TALL);
    }
    if later {
        dictate_ui.landed = None;
        ui.ctx().request_repaint();
    }
    if typing {
        // The box you are typing in stays, or it would lose your cursor.
        ui.add_space(12.0);
        home::shared(ui, |ui| render_dictate_sandbox_drawer(ui, p, view, dictate_ui, actions));
    }
    true
}

fn title(
    view: &UiView<'_>,
    mode: crate::engine::RecordingMode,
    voice_test: bool,
    hands_free: bool,
    now: &home::Now,
    landed: Option<&Landed>,
) -> (&'static str, String) {
    use crate::engine::RecordingMode as Mode;
    if let Some(landed) = landed {
        return landed.trouble.as_ref().map_or(("Done", landed.went.clone()), |t| (t.0, String::new()));
    }
    if !now.recording {
        return ("One moment", view.snap.status.trim().to_owned());
    }
    match mode {
        Mode::Command => ("What should I change?", "Command Mode".into()),
        Mode::Assistant => ("What's your question?", "Ask Screen".into()),
        Mode::Dictation if voice_test => ("Keep going", "Voice test".into()),
        Mode::Dictation if hands_free => ("Keep going", "Hands-free".into()),
        Mode::Dictation => ("Keep going", "Listening".into()),
    }
}

/// How long you have talked, and that I hear you.
fn sound(ui: &mut Ui, p: &Palette, view: &UiView<'_>) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(10.0, 4.0);
        draw_status_dot(ui, p.rec, true, view.time_secs);
        let secs = view.snap.started.map_or(0, |s| s.elapsed().as_secs());
        ui.label(RichText::new(format!("{}:{:02}", secs / 60, secs % 60)).size(15.0).color(p.fg));
        widgets::hero_bars(ui, p, view.levels, true, view.time_secs);
        let note = view.snap.live_note.trim();
        if !note.is_empty() {
            ui.label(RichText::new(note).size(14.0).color(p.muted));
        }
    });
}

fn hint(view: &UiView<'_>, mode: crate::engine::RecordingMode, voice_test: bool, hands_free: bool) -> String {
    let dictation = mode == crate::engine::RecordingMode::Dictation;
    let end = match (voice_test && dictation, hands_free) {
        (true, _) if view.settings.dictation_only => "Finish saves it to Recent, below.",
        (true, _) => "Finish saves it to History.",
        (_, true) => "Tap your key again to finish.",
        _ => "Let go of your key to finish.",
    };
    let draft = if dictation && view.settings.live_preview { " This is a rough draft. The final text comes when you finish." } else { "" };
    format!("{end} Esc throws it away.{draft}")
}

#[allow(clippy::too_many_arguments)]
fn words(
    ui: &mut Ui,
    p: &Palette,
    view: &UiView<'_>,
    clean: &str,
    lively: bool,
    now: &home::Now,
    landed: Option<&str>,
    actions: &mut Vec<UiAction>,
) {
    let size = if ui.available_width() < 520.0 { 20.0 } else { 25.0 };
    let live = view.snap.live_text.trim();
    let live = if live.is_empty() && view.demo_recording { DEMO_LIVE_TEXT } else { live };
    let mut job = egui::text::LayoutJob::default();
    let mut add = |text: &str, font: FontId, color: Color32| {
        job.append(text, 0.0, egui::TextFormat { font_id: font, color, line_height: Some(size * 1.4), ..Default::default() });
    };
    let plain = FontId::proportional(size);
    let ghost = match landed {
        Some(text) => {
            add(text, plain, p.fg);
            None
        }
        None if live.is_empty() => Some(if now.working {
            "Turning your speech into text."
        } else if view.settings.live_preview && !crate::models::shows_live_words(&view.model_status.active_speech_id) {
            "Your words appear when you finish, or in parts if you talk for longer."
        } else if view.settings.live_preview {
            "Your words appear here a couple of seconds after you start."
        } else {
            "Live words are off. Your text appears when you finish."
        }),
        None if now.working && lively && view.snap.live_note == "Formatting" => {
            let changing = Palette::ensure_text_aa(p.accent, p.bg, p.fg);
            for span in crate::matrix_polish::build_surgical_spans(live, clean, view.time_secs) {
                let (font, color) = if span.scrambling { (FontId::monospace(size - 1.0), changing) } else { (plain.clone(), p.fg) };
                add(&span.text, font, color);
            }
            None
        }
        None => {
            add(live, plain, p.fg);
            None
        }
    };
    if let Some(ghost) = ghost {
        ui.add(egui::Label::new(RichText::new(ghost).size(size).line_height(Some(size * 1.4)).color(p.muted)).wrap());
        if now.recording && !view.settings.live_preview {
            ui.add_space(8.0);
            if look::button(ui, p, "Turn them on", Kind::Plain, true, "").clicked() {
                actions.push(UiAction::ShowSetting("live-words"));
            }
        }
        return;
    }
    let tall = (ui.ctx().screen_rect().height() * 0.4).clamp(120.0, 460.0);
    ScrollArea::vertical()
        .id_salt(("home words", landed.is_some()))
        .max_height(tall)
        .min_scrolled_height(tall)
        .stick_to_bottom(landed.is_none())
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.set_max_width((ui.available_width() - 14.0).min(size * 32.0));
            ui.add(egui::Label::new(job).wrap().selectable(true));
        });
}
