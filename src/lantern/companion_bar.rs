//! The floating bar of the two redesigns.
//!
//! It lives in the same no-focus window as Original's recording card and shares its drag, dodge
//! and settings. It can show on a shared screen, so it never shows what you said: only "done".
use super::{
    clicked_cancel_for_recording, egui, pos2, recording_card, vec2, Action, Card, Color32, FontId, Pos2, Rect,
    State, Stroke, Vec2,
};
use crate::{
    engine::{PASTE_CONFIRMED, TEXT_SENT},
    look::{
        self,
        ink::{self, Ink},
        lens::{self, Lens, Mode, Motion},
        Room,
    },
    look_style::Look,
    theme::Palette,
    ui::widgets::{draw_icon, Icon},
};
use eframe::egui::epaint::{PathShape, PathStroke};

pub(super) const DECK_CUT: f32 = 14.0;
pub(super) const LINE_RADIUS: f32 = 18.0;

/// The Line is long and low, so its bar is wider.
pub fn companion_bar_size(look: Look) -> Vec2 {
    vec2(if look == Look::Line { 360.0 } else { 300.0 }, 56.0)
}

/// Which redesign the bar wears. `None` in [`State`] means Original's card.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct BarLook {
    pub look: Look,
    pub night: bool,
}

/// The bar's own character.
pub(super) struct Companion {
    pub(super) lens: Lens,
    ink: Ink,
    last: Option<f64>,
    gaze: Vec2,
}

impl Companion {
    fn new() -> Self {
        Self { lens: Lens::new(), ink: Ink::new(true), last: None, gaze: Vec2::ZERO }
    }
}

/// The words are on your clipboard, waiting for you to paste them.
pub fn is_copied(outcome: &str) -> bool {
    outcome.starts_with("Copied · Press ")
}

/// How the character takes the message a finished recording leaves behind.
pub fn feeling(outcome: &str) -> Mode {
    match outcome {
        PASTE_CONFIRMED | TEXT_SENT | "Added to Voice test" | "Review in Draftr" => Mode::Happy,
        _ if is_copied(outcome) || crate::app::is_missed_delivery_outcome(outcome) => Mode::Stuck,
        _ => Mode::Idle,
    }
}

fn mode_of(card: &Card<'_>) -> Mode {
    if card.recording {
        Mode::Listening
    } else if card.status.ends_with('…') || card.status.ends_with("...") {
        Mode::Thinking
    } else {
        feeling(card.status)
    }
}

fn words<'a>(card: &Card<'a>, polishing: bool) -> (&'a str, &'a str) {
    match mode_of(card) {
        Mode::Listening => match card.status {
            "Command Mode" | "Screen Assistant" => (card.status, "I'm listening"),
            _ if card.caption == "Tap hotkey to finish" => ("I'm listening", "Tap again to finish"),
            _ => ("I'm listening", "Release to finish"),
        },
        Mode::Thinking if polishing || card.status == "Working…" => ("Tidying that up", "Your words are safe"),
        _ => match card.status {
            PASTE_CONFIRMED => ("Done", "It's where your cursor was"),
            TEXT_SENT => ("Done", "Sent to your app"),
            other => (other, ""),
        },
    }
}

impl State {
    /// Puts the bar in a redesign, or back in Original with `None`.
    pub fn set_look(&mut self, look: Option<BarLook>) {
        if self.bar_look != look {
            self.bar_look = look;
            self.companion = None;
        }
    }

    pub(super) fn companion_size(&self, work: Vec2) -> Option<Vec2> {
        let size = companion_bar_size(self.bar_look?.look);
        Some(vec2(size.x.min(work.x.max(1.0)), size.y.min(work.y.max(1.0))))
    }

    pub(super) fn tick_companion(&mut self, card: &Card<'_>, t: f64, level: f32, animated: bool) {
        if self.bar_look.is_none() || card.recovery {
            return;
        }
        let c = self.companion.get_or_insert_with(Companion::new);
        let mode = match mode_of(card) {
            Mode::Stuck if self.copied_on_purpose && is_copied(card.status) => Mode::Idle,
            mode => mode,
        };
        let (mode, motion) = (mode, if animated { Motion::Lively } else { Motion::Still });
        let dt = c.last.replace(t).map_or(0.0, |last| (t - last) as f32);
        c.lens.voice = (mode == Mode::Listening).then(|| lens::loudness(level));
        c.lens.set_mode(mode, motion);
        c.lens.update(dt, motion, c.gaze, false);
        c.ink.update(&c.lens, dt, motion);
    }

    pub(super) fn draw_companion_bar(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        r: Rect,
        card: &Card<'_>,
        demo: bool,
    ) -> Action {
        let bar = self.bar_look.expect("a redesign is on");
        let pal = self.theme_palette.expect("a redesign has its own colors");
        let companion = self.companion.get_or_insert_with(Companion::new);
        let preview = self.recording_card.as_mut().expect("recording card state");
        let (look, mode) = (bar.look, companion.lens.mode);
        let painter = ui.painter().clone();
        let mut action = Action::None;

        let edge = look::edge(look, bar.night, Room::Talk);
        if look == Look::Line {
            painter.rect(r.shrink(0.5), LINE_RADIUS, pal.bg, Stroke::new(2.0_f32, edge), egui::StrokeKind::Inside);
        } else {
            painter.add(PathShape {
                points: look::cut(r, DECK_CUT, DECK_CUT),
                closed: true,
                fill: pal.bg,
                stroke: PathStroke::new(1.5_f32, edge),
            });
            for (at, d) in [(r.min, 1.0_f32), (r.max, -1.0)] {
                let points = [(DECK_CUT, 0.0), (DECK_CUT + 6.0, 0.0), (0.0, DECK_CUT + 6.0), (0.0, DECK_CUT)];
                painter.add(PathShape::convex_polygon(
                    points.map(|(x, y)| at + vec2(x * d, y * d)).to_vec(),
                    edge,
                    PathStroke::NONE,
                ));
            }
        }

        // A pop-up label would cover a bar this small, so its own words name what you point at.
        let mut names: Option<(&str, &str)> = None;
        let lit = |resp: &egui::Response| resp.hovered() || resp.has_focus();

        // Empty space moves the bar as well as the dots. Everything after this sits on top and wins.
        let space = ui.interact(r, ui.id().with("bar-space"), egui::Sense::DRAG);
        let grip_at = pos2(r.left() + 19.0, r.center().y - 12.0);
        let gear_at = pos2(r.left() + 19.0, r.center().y + 13.0);
        let grip = control(ui, grip_at, "Move the floating bar", egui::Sense::drag());
        for drag in [&space, &grip] {
            if drag.drag_started_by(egui::PointerButton::Primary) {
                preview.start_drag = recording_card::press_point(ui, drag.rect);
            }
        }
        for i in 0..6 {
            let dot = vec2((i % 2) as f32 * 5.0 - 2.5, (i / 2) as f32 * 5.0 - 5.0);
            painter.circle_filled(grip_at + dot, 1.4, if lit(&grip) { pal.fg } else { pal.muted });
        }
        let gear = control(ui, gear_at, "Floating bar settings", egui::Sense::click());
        if gear.clicked() {
            preview.settings_open = !preview.settings_open;
        }
        if lit(&gear) || preview.settings_open {
            painter.circle_filled(gear_at, 11.0, pal.surface2);
        }
        symbol(&painter, gear_at, 14.0, Icon::Settings, pal.fg);
        if lit(&grip) {
            names = Some(("Drag to move", ""));
        } else if lit(&gear) {
            names = Some(("Bar settings", ""));
        }

        let who = if look == Look::Line {
            Rect::from_center_size(pos2(r.left() + 84.0, r.center().y), vec2(96.0, 43.0))
        } else {
            Rect::from_center_size(pos2(r.left() + 62.0, r.center().y), vec2(56.0, 52.0))
        };
        // Finishing works like the button beside it. Commands and Ask Screen end with their key.
        let sample = self.demo_mode && !demo;
        let dictation = mode == Mode::Listening && !sample && !matches!(card.status, "Command Mode" | "Screen Assistant");
        const FINISH: (&str, &str) = ("Finish", "Use these words");
        if dictation {
            let id = ui.id().with(("bar-character", card.generation));
            let resp = ui.interact(who, id, egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Finish talking"));
            if lit(&resp) {
                names = Some(FINISH);
            }
            if clicked_cancel_for_recording(ctx, ui, &resp, card.generation) {
                action = Action::Finish;
            }
        }
        if look == Look::Line {
            ink::paint(&painter, who, &companion.ink, &companion.lens, &look::skin(bar.night, Room::Talk), "");
        } else {
            lens::paint(&painter, who, &companion.lens, bar.night, true);
        }

        let x = who.right() + 6.0;
        let mut right = r.right() - 14.0;
        if preview.settings_open {
            let gap = 6.0;
            let wide = ((right - x - gap * 2.0) / 3.0).floor();
            let choices = [("Dodge", preview.motion_enabled), ("Quiet", self.quiet_mode), ("Sounds", self.sounds)];
            for (i, (label, on)) in choices.into_iter().enumerate() {
                let at = Rect::from_min_size(
                    pos2(x + i as f32 * (wide + gap), r.center().y - 19.0),
                    vec2(wide, 38.0),
                );
                let resp = ui
                    .interact(at, ui.id().with(("bar-setting", label)), egui::Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Checkbox,
                        true,
                        format!("{label}: {}", if on { "On" } else { "Off" }),
                    )
                });
                plate(&painter, look, &pal, at, on, lit(&resp));
                let ink = if on { pal.accent_fg } else { pal.fg };
                let text = format!("{label}\n{}", if on { "on" } else { "off" });
                let mut job = egui::text::LayoutJob::simple(text, FontId::proportional(12.0), ink, f32::INFINITY);
                job.halign = egui::Align::Center;
                let text = painter.layout_job(job);
                painter.galley(pos2(at.center().x, at.center().y - text.size().y / 2.0), text, ink);
                if resp.clicked() {
                    action = match label {
                        "Dodge" => {
                            preview.set_dodge(!on);
                            Action::SetLanternDodge(!on)
                        }
                        "Quiet" => {
                            self.quiet_mode = !on;
                            Action::SetQuietMode(!on)
                        }
                        _ => {
                            self.sounds = !on;
                            Action::SetSounds(!on)
                        }
                    };
                }
            }
            right = x;
        } else if mode == Mode::Listening {
            type Button = ((&'static str, &'static str), Icon, Action);
            const DISCARD: (&str, &str) = ("Discard", "Throw them away");
            let buttons: &[Button] = if sample {
                &[(("Stop sample", ""), Icon::Close, Action::Cancel)]
            } else if dictation {
                &[(FINISH, Icon::Check, Action::Finish), (DISCARD, Icon::Close, Action::Cancel)]
            } else {
                &[(("Cancel", "Do nothing"), Icon::Close, Action::Cancel)]
            };
            for &(name, icon, does) in buttons {
                let at = Rect::from_center_size(pos2(right - 14.0, r.center().y), vec2(30.0, 30.0));
                right -= 36.0;
                let resp = ui
                    .interact(at, ui.id().with((name.0, card.generation)), egui::Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name.0));
                let main = icon == Icon::Check;
                plate(&painter, look, &pal, at, main, lit(&resp));
                symbol(&painter, at.center(), 17.0, icon, if main { pal.accent_fg } else { pal.fg });
                if lit(&resp) {
                    names = Some(name);
                }
                if clicked_cancel_for_recording(ctx, ui, &resp, card.generation)
                    || (resp.clicked() && !resp.clicked_by(egui::PointerButton::Primary))
                {
                    action = does;
                }
            }
        }

        if !preview.settings_open {
            let (title, hint) = names.unwrap_or_else(|| words(card, self.polishing));
            let room = (right - x).max(0.0);
            let line = |text: &str, size: f32, color: Color32, rows: usize| {
                let mut job = egui::text::LayoutJob::simple(text.into(), FontId::proportional(size), color, room);
                job.wrap.max_rows = rows;
                painter.layout_job(job)
            };
            // A message on its own may use both lines.
            let alone = hint.is_empty();
            let title = line(title, 14.0, pal.fg, if alone { 2 } else { 1 });
            let hint = line(hint, 12.0, pal.muted, 1);
            let y = if alone { r.center().y - title.size().y / 2.0 } else { r.center().y - title.size().y + 1.0 };
            painter.galley(pos2(x, y), title, pal.fg);
            painter.galley(pos2(x, r.center().y + 1.0), hint, pal.muted);
        }

        // The bar holds still while the mouse is on something you can use, and dodges everywhere else.
        let left = Rect::from_min_max(r.min, pos2(if dictation { who.right() } else { r.left() + 32.0 }, r.bottom()));
        let from = match mode {
            _ if preview.settings_open => x,
            Mode::Listening => right,
            _ => r.right(),
        };
        let rest = Rect::from_min_max(pos2(from, r.top()), r.max);
        preview.still_zones = Some([left, rest].map(|z| z.translate(-ui.max_rect().min.to_vec2())));

        companion.gaze = ctx.input(|i| i.pointer.latest_pos()).map_or(Vec2::ZERO, |m| {
            let d = m - who.center();
            d / d.length().max(1.0) * (d.length() / 160.0).min(1.0)
        });
        action
    }
}

fn plate(painter: &egui::Painter, look: Look, pal: &Palette, at: Rect, main: bool, lit: bool) {
    let fill = if main { pal.accent } else { pal.surface2 };
    let edge = match (lit, main) {
        (true, _) => pal.fg,
        (_, true) => pal.accent,
        _ => pal.line,
    };
    if look == Look::Line {
        painter.rect(at, 9.0, fill, Stroke::new(1.5_f32, edge), egui::StrokeKind::Inside);
    } else {
        painter.add(PathShape { points: look::cut(at, 7.0, 7.0), closed: true, fill, stroke: PathStroke::new(1.5_f32, edge) });
    }
}

fn control(ui: &mut egui::Ui, at: Pos2, label: &'static str, sense: egui::Sense) -> egui::Response {
    let resp = ui.interact(Rect::from_center_size(at, vec2(26.0, 25.0)), ui.id().with(label), sense);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let cursor = if sense.senses_drag() { egui::CursorIcon::Grab } else { egui::CursorIcon::PointingHand };
    resp.on_hover_cursor(cursor)
}

fn symbol(painter: &egui::Painter, at: Pos2, size: f32, icon: Icon, color: Color32) {
    draw_icon(painter, Rect::from_center_size(at, vec2(size, size)), icon, color);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look_style::Look::{CommandDeck, Line};

    const SAID: &str = "sentinel transcript";

    fn listening(status: &'static str) -> Card<'static> {
        Card {
            generation: 1,
            recording: true,
            recovery: false,
            show_lab_action: false,
            speaking: false,
            caption: "Recording",
            text: SAID,
            status,
        }
    }

    fn bar(look: Look, night: bool, card: &Card<'_>) -> State {
        let mut s = State::default();
        s.set_look(Some(BarLook { look, night }));
        s.set_theme_palette(look::palette(look, night, Room::Talk));
        s.update(card, 0.0, 0.1, true);
        s.use_regular_recording_design(card, false);
        s
    }

    /// Runs one frame and returns what it did plus every piece of text it drew, with its place.
    fn frame(ctx: &egui::Context, s: &mut State, card: &Card<'_>, events: Vec<egui::Event>) -> (Action, Vec<(String, Rect)>) {
        let size = s.companion_size(vec2(1600.0, 900.0)).expect("a redesign is on");
        let mut action = Action::None;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            events,
            ..Default::default()
        };
        let out = ctx.run(input, |ctx| action = s.draw_recording_card(ctx, card, 0.0));
        let texts = out.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Text(t) => {
                let at = Rect::from_min_size(t.pos, t.galley.size());
                assert!(t.galley.text().is_empty() || s.clip_rect.contains_rect(at), "cut off: {}", t.galley.text());
                Some((t.galley.text().to_owned(), at))
            }
            _ => None,
        });
        (action, texts.collect())
    }

    fn mouse(pos: Pos2, pressed: bool) -> Vec<egui::Event> {
        let button = egui::PointerButton::Primary;
        let modifiers = egui::Modifiers::NONE;
        vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton { pos, button, pressed, modifiers }]
    }

    fn at(texts: &[(String, Rect)], label: &str) -> Pos2 {
        texts.iter().find(|t| t.0.starts_with(label)).unwrap_or_else(|| panic!("no {label} in {texts:?}")).1.center()
    }

    /// The nth symbol button from the right.
    fn button(look: Look, n: usize) -> Pos2 {
        let size = companion_bar_size(look);
        pos2(size.x - 28.0 - n as f32 * 36.0, size.y / 2.0)
    }

    fn character(look: Look) -> Pos2 {
        pos2(if look == Line { 84.0 } else { 62.0 }, companion_bar_size(look).y / 2.0)
    }

    fn gear(look: Look) -> Pos2 {
        pos2(19.0, companion_bar_size(look).y / 2.0 + 13.0)
    }

    /// The name a screen reader hears for whatever is under this point when it is clicked.
    fn clicked_name(ctx: &egui::Context, s: &mut State, card: &Card<'_>, pos: Pos2) -> Option<String> {
        let mut name = None;
        for pressed in [true, false] {
            let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, companion_bar_size(s.bar_look.unwrap().look)));
            let input = egui::RawInput { screen_rect, events: mouse(pos, pressed), ..Default::default() };
            let out = ctx.run(input, |ctx| {
                s.draw_recording_card(ctx, card, 0.0);
            });
            name = out.platform_output.events.into_iter().find_map(|e| match e {
                egui::output::OutputEvent::Clicked(info) => info.label,
                _ => name.clone(),
            });
        }
        name
    }

    #[test]
    fn the_bar_is_about_sixty_percent_of_its_first_size() {
        for (look, first) in [(CommandDeck, vec2(490.0, 90.0)), (Line, vec2(590.0, 90.0))] {
            let now = companion_bar_size(look) / first;
            for share in [now.x, now.y] {
                assert!((0.55..=0.65).contains(&share), "{look:?}: {now:?}");
            }
        }
    }

    #[test]
    fn symbols_have_names_and_pointing_at_one_says_what_it_does() {
        for look in [CommandDeck, Line] {
            for (status, n, name, says) in [
                ("Listening", 0, "Finish", "Use these words"),
                ("Listening", 1, "Discard", "Throw them away"),
                ("Command Mode", 0, "Cancel", "Do nothing"),
            ] {
                let ctx = egui::Context::default();
                let card = listening(status);
                let mut s = bar(look, true, &card);
                let texts = frame(&ctx, &mut s, &card, vec![]).1;
                assert!(!texts.iter().any(|t| t.0 == name), "{look:?} {name} is a symbol until you point at it");
                frame(&ctx, &mut s, &card, vec![egui::Event::PointerMoved(button(look, n))]);
                let texts = frame(&ctx, &mut s, &card, vec![]).1;
                for word in [name, says] {
                    assert!(texts.iter().any(|t| t.0 == word), "{look:?} {name}: {texts:?}");
                }
                assert_eq!(clicked_name(&ctx, &mut s, &card, button(look, n)).as_deref(), Some(name), "{look:?}");
            }
        }
    }

    #[test]
    fn every_message_fits_without_being_shortened() {
        for look in [CommandDeck, Line] {
            for (recording, status) in [
                (true, "Listening"),
                (true, "Hands-free"),
                (true, "Command Mode"),
                (true, "Screen Assistant"),
                (false, "Working…"),
                (false, PASTE_CONFIRMED),
                (false, TEXT_SENT),
                (false, "No speech heard"),
                (false, "Added to Voice test"),
                (false, "Review in Draftr"),
                (false, "Copied · Press Ctrl+V"),
                (false, "Open Draftr to recover text"),
                (false, "Check the original app first"),
                (false, "Audio file transcription active"),
                (false, "Meeting recording active"),
                (false, "Assistant API key missing"),
                (false, "Command Mode unavailable"),
                (false, "Another window is on top"),
            ] {
                let ctx = egui::Context::default();
                crate::app::install_fonts(&ctx);
                let mut card = listening(status);
                card.recording = recording;
                if status == "Hands-free" {
                    card.caption = "Tap hotkey to finish";
                }
                let mut s = bar(look, true, &card);
                let size = companion_bar_size(look);
                let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), ..Default::default() };
                let out = ctx.run(input, |ctx| {
                    s.draw_recording_card(ctx, &card, 0.0);
                });
                for shape in &out.shapes {
                    if let egui::Shape::Text(t) = &shape.shape {
                        assert!(!t.galley.elided, "{look:?} shortened {:?}", t.galley.text());
                        let at = Rect::from_min_size(t.pos, t.galley.size());
                        assert!(Rect::from_min_size(Pos2::ZERO, size).shrink(3.0).contains_rect(at), "{look:?} {status}: {at:?}");
                        if t.galley.text() == "Open Draftr to recover text" {
                            assert!((at.center().y - size.y / 2.0).abs() < 2.0, "{look:?} a lone message sits in the middle: {at:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn finish_and_discard_need_the_same_button_and_the_same_recording() {
        for look in [CommandDeck, Line] {
            let ctx = egui::Context::default();
            let mut card = listening("Listening");
            let mut s = bar(look, false, &card);
            frame(&ctx, &mut s, &card, vec![]);
            let (finish, discard, character) = (button(look, 0), button(look, 1), character(look));
            for (button, other, does) in [
                (finish, discard, Action::Finish),
                (discard, finish, Action::Cancel),
                (character, discard, Action::Finish),
            ] {
                assert_eq!(frame(&ctx, &mut s, &card, mouse(button, true)).0, Action::None);
                assert_eq!(frame(&ctx, &mut s, &card, mouse(button, false)).0, does, "{look:?}");
                frame(&ctx, &mut s, &card, mouse(button, true));
                assert_eq!(frame(&ctx, &mut s, &card, mouse(other, false)).0, Action::None, "{look:?} slid off");
                frame(&ctx, &mut s, &card, mouse(button, true));
                card.generation += 1;
                assert_eq!(frame(&ctx, &mut s, &card, mouse(button, false)).0, Action::None, "{look:?} next recording");
            }
        }
    }

    #[test]
    fn commands_and_ask_screen_only_offer_cancel() {
        for look in [CommandDeck, Line] {
            for status in ["Command Mode", "Screen Assistant"] {
                let ctx = egui::Context::default();
                let card = listening(status);
                let mut s = bar(look, true, &card);
                let texts = frame(&ctx, &mut s, &card, vec![]).1;
                assert!(texts.iter().any(|t| t.0 == status));
                for (spot, does) in [(character(look), Action::None), (button(look, 1), Action::None), (button(look, 0), Action::Cancel)] {
                    frame(&ctx, &mut s, &card, mouse(spot, true));
                    assert_eq!(frame(&ctx, &mut s, &card, mouse(spot, false)).0, does, "{look:?} {status}");
                }
            }
        }
    }

    #[test]
    fn copying_on_purpose_does_not_look_like_a_failed_paste() {
        let mut card = listening("Copied · Press Ctrl+V");
        card.recording = false;
        for (on_purpose, mode) in [(false, Mode::Stuck), (true, Mode::Idle)] {
            let mut s = bar(CommandDeck, true, &card);
            s.copied_on_purpose = on_purpose;
            s.tick_companion(&card, 1.0, 0.0, true);
            assert_eq!(s.companion.unwrap().lens.mode, mode);
        }
        card.status = "Open Draftr to recover text";
        let mut s = bar(Line, true, &card);
        s.copied_on_purpose = true;
        s.tick_companion(&card, 1.0, 0.0, true);
        assert_eq!(s.companion.unwrap().lens.mode, Mode::Stuck, "a real failure still shows");
    }

    #[test]
    fn never_shows_what_you_said_and_stays_in_place_until_done() {
        for look in [CommandDeck, Line] {
            for night in [false, true] {
                let ctx = egui::Context::default();
                let mut card = listening("Listening");
                let mut s = bar(look, night, &card);
                let work = Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0));
                let size = s.companion_size(work.size()).unwrap();
                let mut home = None;
                for (i, (recording, status, title)) in
                    [(true, "Listening", "I'm listening"), (false, "Working…", "Tidying that up"), (false, PASTE_CONFIRMED, "Done"), (false, TEXT_SENT, "Done"), (false, "No speech heard", "No speech heard")]
                        .into_iter()
                        .enumerate()
                {
                    (card.recording, card.status) = (recording, status);
                    s.set_polishing(status == "Working…", SAID);
                    s.update(&card, i as f64, 0.1, true);
                    s.use_regular_recording_design(&card, false);
                    let texts = frame(&ctx, &mut s, &card, vec![]).1;
                    assert!(texts.iter().any(|t| t.0 == title), "{look:?} {status}: {texts:?}");
                    assert!(!texts.iter().any(|t| t.0.contains("sentinel")), "{look:?} {status}");
                    let place = s.recording_card.as_mut().expect("the bar stays up").place(work, size, 1.0, None, i as f64, true, false);
                    assert_eq!(*home.get_or_insert(place), place, "{look:?} moved at {status}");
                }
            }
        }
    }

    #[test]
    fn the_gear_switches_dodge_quiet_and_sounds() {
        for look in [CommandDeck, Line] {
            let ctx = egui::Context::default();
            let card = listening("Listening");
            let mut s = bar(look, false, &card);
            frame(&ctx, &mut s, &card, vec![]);
            frame(&ctx, &mut s, &card, mouse(gear(look), true));
            frame(&ctx, &mut s, &card, mouse(gear(look), false));
            for (name, does) in [
                ("Dodge", Action::SetLanternDodge as fn(bool) -> Action),
                ("Quiet", Action::SetQuietMode),
                ("Sounds", Action::SetSounds),
            ] {
                for _ in 0..2 {
                    let texts = frame(&ctx, &mut s, &card, vec![]).1;
                    let label = texts.iter().find(|t| t.0.starts_with(name)).expect(name).0.clone();
                    let was_on = label.ends_with("on");
                    frame(&ctx, &mut s, &card, mouse(at(&texts, &label), true));
                    assert_eq!(frame(&ctx, &mut s, &card, mouse(at(&texts, &label), false)).0, does(!was_on), "{look:?}");
                }
            }
        }
    }

    #[test]
    fn dodges_the_mouse_but_holds_still_under_its_own_buttons() {
        for look in [CommandDeck, Line] {
            let ctx = egui::Context::default();
            let card = listening("Listening");
            let mut s = bar(look, false, &card);
            s.use_regular_recording_design(&card, true);
            s.recording_card.as_mut().unwrap().set_dodge(true);
            frame(&ctx, &mut s, &card, vec![]);
            let work = Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0));
            let size = s.companion_size(work.size()).unwrap();
            let edge = s.recording_card.as_mut().unwrap();
            let home = edge.place(work, size, 1.0, None, 0.0, true, false);
            let mut t = 0.0;
            for on in [button(look, 0), button(look, 1), gear(look), character(look)] {
                for _ in 0..40 {
                    t += 1.0 / 60.0;
                    assert_eq!(edge.place(work, size, 1.0, Some(home + on.to_vec2()), t, true, false), home, "{look:?} {on:?}");
                }
            }
            let words = home + vec2(button(look, 1).x - 60.0, size.y / 2.0);
            let mut now = home;
            for _ in 0..60 {
                t += 1.0 / 60.0;
                now = edge.place(work, size, 1.0, Some(words), t, true, false);
            }
            assert!(now.distance(home) > 60.0, "{look:?} did not move aside: {now:?}");
        }
    }

    #[test]
    fn original_keeps_its_own_card() {
        let card = listening("Listening");
        let mut s = bar(CommandDeck, true, &card);
        s.set_look(None);
        s.set_theme_palette(None);
        s.use_regular_recording_design(&card, false);
        assert!(s.companion_size(vec2(1600.0, 900.0)).is_none() && s.companion.is_none());
        let mut done = card;
        (done.recording, done.status) = (false, "Ready");
        s.use_regular_recording_design(&done, false);
        assert!(s.recording_card.is_none(), "Original's card still leaves when the recording ends");
    }

    #[test]
    fn a_still_bar_costs_fewer_redraws_than_original() {
        let card = listening("Listening");
        let mut s = bar(Line, true, &card);
        assert_eq!(s.repaint_delay(true).as_millis(), 33);
        s.update(&card, 1.0, 0.1, false);
        assert_eq!(s.repaint_delay(true).as_millis(), 50);
    }
}
