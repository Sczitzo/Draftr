//! Settings > Appearance > Style: Original, Command deck or The Line.
use super::{widgets, UiAction};
use crate::{
    look::{
        self,
        ink::{self, Ink},
        lens::{self, Lens},
        Room,
    },
    look_style::{Look, LookPages, LookShade},
    storage::Settings,
    theme::Palette,
};
use eframe::egui::{
    self, pos2, vec2, Align2, CornerRadius, FontFamily, FontId, Painter, Rect, Sense, Stroke, StrokeKind, Ui,
};

/// Still pictures of both characters, made once.
struct Poses {
    lens: Lens,
    ink: Ink,
}

thread_local! {
    static POSES: Poses = {
        let mut lens = Lens::new();
        lens.settle();
        let mut ink = Ink::new(false);
        ink.pose(&lens);
        Poses { lens, ink }
    };
}

pub(crate) fn render(ui: &mut Ui, p: &Palette, settings: &Settings, actions: &mut Vec<UiAction>) {
    let current = settings.effective_look();
    widgets::frame_titled_help(
        ui,
        p,
        "Style",
        Some(current.label()),
        Some("How Draftr looks and moves. Every feature works in all three, and Original is always here to come back to."),
        false,
        |ui| {
            cards(ui, p, settings, actions);
            if settings.is_high_contrast() {
                ui.label(
                    egui::RichText::new("High contrast is on, so Draftr shows Original. Picking Command deck or The Line turns it off.")
                        .size(12.5)
                        .color(p.muted),
                );
            }
            if current == Look::Original {
                return;
            }
            ui.add_space(2.0);
            super::settings::setting_row(ui, p, "Day or night", Some("Ctrl+T switches between them."), |ui| {
                let night = look::is_night(settings);
                let picked = widgets::segmented(ui, p, "look-shade", &["Day", "Night"], None, usize::from(night), false, true);
                if let Some(i) = picked.clicked {
                    actions.push(UiAction::SetLookShade(if i == 1 { LookShade::Night } else { LookShade::Day }));
                }
            });
            super::settings::setting_row(ui, p, "Pages", Some("New is drawn for this style. Classic is Original's pages in these colors."), |ui| {
                let on = LookPages::ALL.iter().position(|pages| *pages == settings.look_pages).unwrap_or(0);
                let picked = widgets::segmented(ui, p, "look-pages", &LookPages::ALL.map(LookPages::label), None, on, false, true);
                if let Some(pages) = picked.clicked.and_then(|i| LookPages::ALL.get(i)) {
                    actions.push(UiAction::SetLookPages(*pages));
                }
            });
        },
    );
}

/// The three styles to pick from.
pub(crate) fn cards(ui: &mut Ui, p: &Palette, settings: &Settings, actions: &mut Vec<UiAction>) {
    let gap = 10.0;
    let avail = ui.available_width();
    let across = if avail >= 480.0 { 3 } else { 1 };
    let w = ((avail - gap * (across as f32 - 1.0)) / across as f32).floor();
    let tall = if across == 3 { 172.0 } else { 104.0 };
    ui.spacing_mut().item_spacing = vec2(gap, gap);
    for row in Look::ALL.chunks(across) {
        ui.horizontal(|ui| {
            for &look in row {
                card(ui, p, settings, look, look == settings.effective_look(), vec2(w, tall), actions);
            }
        });
    }
}

fn card(
    ui: &mut Ui,
    p: &Palette,
    settings: &Settings,
    look: Look,
    on: bool,
    size: egui::Vec2,
    actions: &mut Vec<UiAction>,
) {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter().with_clip_rect(rect.expand(2.0).intersect(ui.clip_rect()));
        let radius = CornerRadius::same(10);
        painter.rect_filled(rect, radius, if resp.hovered() || on { p.surface2 } else { p.bg });
        let edge = if on { Stroke::new(2.0_f32, p.accent) } else { Stroke::new(1.0_f32, p.line) };
        painter.rect_stroke(rect, radius, edge, StrokeKind::Inside);
        let wide = size.x > size.y * 2.2;
        let (picture, words) = if wide {
            let r = Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(148.0, size.y - 16.0));
            (r, pos2(r.right() + 14.0, rect.top() + 18.0))
        } else {
            let r = Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(size.x - 16.0, size.y - 74.0));
            (r, pos2(rect.left() + 12.0, r.bottom() + 9.0))
        };
        miniature(&painter, picture, settings, look);
        let name = FontId::new(14.5, FontFamily::Name("semibold".into()));
        painter.text(words, Align2::LEFT_TOP, look.label(), name, p.fg);
        let room = (rect.right() - words.x - 10.0).max(40.0);
        let blurb = painter.layout(look.blurb().to_owned(), FontId::proportional(12.0), if on { p.fg } else { p.muted }, room);
        painter.galley(words + vec2(0.0, 20.0), blurb, p.fg);
        if on {
            let tick = Rect::from_center_size(pos2(rect.right() - 17.0, words.y + 9.0), vec2(13.0, 13.0));
            widgets::draw_icon(&painter, tick, widgets::Icon::Check, p.accent);
        }
        if resp.has_focus() {
            painter.rect_stroke(rect.shrink(3.0), radius, Stroke::new(2.0_f32, p.fg), StrokeKind::Inside);
        }
    }
    let resp = resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(format!("Use the {} style", look.label().trim_start_matches("The ")));
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, on, format!("{} style", look.label())));
    if resp.clicked() && !on {
        actions.push(UiAction::SetLook(look));
    }
}

/// The three styles side by side with their names, for the What's New card.
pub(crate) fn three_up(painter: &Painter, p: &Palette, area: Rect, settings: &Settings) {
    let gap = 10.0;
    let n = Look::ALL.len() as f32;
    let w = ((area.width() - gap * (n - 1.0)) / n).min(150.0);
    let mut x = area.center().x - (w * n + gap * (n - 1.0)) / 2.0;
    for look in Look::ALL {
        let r = Rect::from_min_size(pos2(x, area.top()), vec2(w, area.height() - 22.0));
        miniature(painter, r, settings, look);
        painter.rect_stroke(r, CornerRadius::ZERO, Stroke::new(1.0_f32, p.line), StrokeKind::Outside);
        let name = FontId::new(12.0, FontFamily::Name("semibold".into()));
        painter.text(pos2(r.center().x, area.bottom()), Align2::CENTER_BOTTOM, look.label(), name, p.fg);
        x += w + gap;
    }
}

/// The two redesigns with the switch between their pages, for the What's New card.
pub(crate) fn new_pages(painter: &Painter, p: &Palette, area: Rect, settings: &Settings, new: bool) {
    let gap = 12.0;
    let w = ((area.width() - gap) / 2.0).min(170.0);
    let left = area.center().x - w - gap / 2.0;
    for (i, look) in [Look::CommandDeck, Look::Line].into_iter().enumerate() {
        let r = Rect::from_min_size(pos2(left + i as f32 * (w + gap), area.top()), vec2(w, area.height() - 30.0));
        miniature(painter, r, settings, look);
        painter.rect_stroke(r, CornerRadius::ZERO, Stroke::new(1.0_f32, p.line), StrokeKind::Outside);
    }
    let name = FontId::new(12.0, FontFamily::Name("semibold".into()));
    let switch = Rect::from_center_size(pos2(area.center().x, area.bottom() - 11.0), vec2(150.0, 22.0));
    painter.rect_filled(switch, CornerRadius::same(6), p.surface2);
    for (i, pages) in LookPages::ALL.into_iter().enumerate() {
        let half = Rect::from_min_size(switch.min + vec2(i as f32 * 75.0, 0.0), vec2(75.0, 22.0));
        let on = new == (pages == LookPages::New);
        if on {
            painter.rect_filled(half, CornerRadius::same(6), p.accent);
        }
        painter.text(half.center(), Align2::CENTER_CENTER, pages.label(), name.clone(), if on { p.accent_fg } else { p.fg });
    }
}

/// A tiny window in the look's own colors.
fn miniature(painter: &Painter, r: Rect, settings: &Settings, look: Look) {
    let night = match look {
        Look::Original => false,
        look => settings.look_shade.is_night(look),
    };
    let own = if settings.is_high_contrast() { crate::theme::ThemeId::CURATED[0].palette() } else { settings.effective_theme().palette() };
    let p = look::palette(look, night, Room::Talk).unwrap_or(own);
    let painter = painter.with_clip_rect(r.intersect(painter.clip_rect()));
    painter.rect_filled(r, CornerRadius::ZERO, p.bg);
    let side = Rect::from_min_max(r.min, pos2(r.left() + r.width() * 0.4, r.bottom()));
    painter.rect_filled(side, CornerRadius::ZERO, p.nav);
    match look {
        Look::Original => {
            painter.vline(side.right(), side.y_range(), Stroke::new(1.0_f32, p.line_soft()));
            painter.rect_filled(Rect::from_min_size(side.min + vec2(9.0, 9.0), vec2(10.0, 10.0)), CornerRadius::same(3), p.accent);
            painter.rect_filled(Rect::from_min_size(side.min + vec2(24.0, 12.0), vec2(24.0, 4.0)), CornerRadius::ZERO, p.fg);
        }
        Look::CommandDeck => {
            let arcs = Stroke::new(1.0_f32, crate::theme::blend(p.bg, p.accent, 0.2));
            for i in 2..9 {
                painter.circle_stroke(pos2(side.center().x, r.top() + 22.0), i as f32 * 15.0, arcs);
            }
            let sheet = Rect::from_center_size(pos2(side.center().x, r.top() + 24.0), vec2(48.0, 43.5));
            POSES.with(|k| lens::paint(&painter, sheet, &k.lens, night, false));
        }
        Look::Line => {
            let sheet = Rect::from_center_size(pos2(side.center().x, r.top() + 22.0), vec2(104.0, 94.1));
            POSES.with(|k| ink::paint(&painter, sheet, &k.ink, &k.lens, &look::skin(night, Room::Talk), ""));
        }
    }
    let first = r.top() + if look == Look::Original { 28.0 } else { 49.0 };
    for i in 0..4 {
        let y = first + i as f32 * 10.0;
        let row = Rect::from_min_size(pos2(side.left() + 7.0, y), vec2(side.width() - 14.0, 7.0));
        if i == 0 && look != Look::Line {
            painter.rect_filled(row, CornerRadius::ZERO, p.accent);
        } else {
            painter.rect_filled(Rect::from_min_size(row.min + vec2(3.0, 2.0), vec2(row.width() * 0.6, 3.0)), CornerRadius::ZERO, p.muted);
            if i == 0 {
                ink::underline(&painter, row.left_bottom() + vec2(3.0, 1.0), row.width() * 0.8, &look::skin(night, Room::Talk));
            }
        }
    }
    let page = Rect::from_min_max(pos2(side.right() + 9.0, r.top() + 10.0), r.max - vec2(9.0, 9.0));
    painter.rect_filled(Rect::from_min_size(page.min, vec2(page.width() * 0.62, 6.0)), CornerRadius::ZERO, p.fg);
    let sheet = Rect::from_min_max(page.min + vec2(0.0, 14.0), page.max);
    match look {
        Look::CommandDeck => {
            painter.add(egui::epaint::PathShape::convex_polygon(
                look::cut(sheet, 7.0, 7.0),
                p.surface,
                egui::epaint::PathStroke::new(1.0_f32, p.line),
            ));
        }
        _ => {
            painter.rect_filled(sheet, CornerRadius::same(if look == Look::Line { 9 } else { 4 }), p.surface);
        }
    }
    for (i, share) in [0.8_f32, 0.6].into_iter().enumerate() {
        let at = sheet.min + vec2(9.0, 10.0 + i as f32 * 9.0);
        painter.rect_filled(Rect::from_min_size(at, vec2((sheet.width() - 18.0) * share, 3.0)), CornerRadius::ZERO, p.muted);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_redesign_adds_its_own_sounds_to_the_list_and_original_keeps_its_four() {
        use super::super::settings::{pick_sounds, sound_choices};
        let mut s = Settings { sound_pack: "Crisp".into(), ..Default::default() };
        let (packs, now) = sound_choices(&s);
        assert_eq!((packs.len(), now), (4, "crisp"));
        s.look = Look::Line;
        let (choices, now) = sound_choices(&s);
        assert_eq!((choices.len(), choices[0], now), (5, ("look", "The Line"), "look"));
        s.look_sounds = false;
        assert_eq!(sound_choices(&s).1, "crisp", "the pack you had is still there");
        assert!(matches!(pick_sounds("look"), UiAction::SetLookSounds(true)));
        assert!(matches!(pick_sounds("soft"), UiAction::SetSoundPack(p) if p == "soft"));
    }

    fn press(settings: &Settings, find: &str) -> Vec<UiAction> {
        let ctx = egui::Context::default();
        crate::app::install_fonts(&ctx);
        let mut actions = Vec::new();
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(760.0, 600.0));
        let run = |events: Vec<egui::Event>, actions: &mut Vec<UiAction>| {
            ctx.run(egui::RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    render(ui, &look::active_palette(settings, Room::Talk), settings, actions);
                });
            })
        };
        let _ = run(vec![], &mut actions);
        let shapes = run(vec![], &mut actions).shapes;
        fn seek(s: &egui::Shape, find: &str) -> Option<egui::Pos2> {
            match s {
                egui::Shape::Text(t) if t.galley.text() == find => Some(t.visual_bounding_rect().center()),
                egui::Shape::Vec(v) => v.iter().find_map(|s| seek(s, find)),
                _ => None,
            }
        }
        // The style's name is also the badge in the card's title, so take the last match.
        let at = shapes.iter().rev().find_map(|s| seek(&s.shape, find)).unwrap_or_else(|| panic!("{find} is on screen"));
        for pressed in [true, false] {
            let button = egui::PointerButton::Primary;
            let events = vec![
                egui::Event::PointerMoved(at),
                egui::Event::PointerButton { pos: at, button, pressed, modifiers: Default::default() },
            ];
            let _ = run(events, &mut actions);
        }
        actions
    }

    #[test]
    fn each_style_can_be_picked_and_left_again() {
        let mut s = Settings::default();
        for (from, to) in [(Look::Original, Look::CommandDeck), (Look::CommandDeck, Look::Line), (Look::Line, Look::Original)] {
            s.look = from;
            let got = press(&s, to.label());
            assert!(matches!(got.as_slice(), [UiAction::SetLook(look)] if *look == to), "{from:?} to {to:?}");
        }
    }

    #[test]
    fn day_and_night_show_only_for_the_redesigns() {
        let s = Settings { look: Look::CommandDeck, ..Default::default() };
        assert!(matches!(press(&s, "Day").as_slice(), [UiAction::SetLookShade(LookShade::Day)]));
        let s = Settings { look: Look::Line, ..Default::default() };
        assert!(matches!(press(&s, "Night").as_slice(), [UiAction::SetLookShade(LookShade::Night)]));
    }

    #[test]
    fn a_redesign_can_keep_the_pages_you_had() {
        for look in [Look::CommandDeck, Look::Line] {
            let s = Settings { look, ..Default::default() };
            assert!(matches!(press(&s, "Classic").as_slice(), [UiAction::SetLookPages(LookPages::Classic)]), "{look:?}");
            let s = Settings { look_pages: LookPages::Classic, ..s };
            assert!(matches!(press(&s, "New").as_slice(), [UiAction::SetLookPages(LookPages::New)]), "{look:?}");
        }
    }
}
