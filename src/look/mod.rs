//! The two redesigns, Command deck and the Line, as looks that sit on top of Draftr.
//!
//! A look only changes how things are drawn: colors, fonts, shapes, the side menu, the character
//! and the floating bar. Home, Rewrite and Prompt Lab are also arranged differently
//! (`ui::dictate_lab::home`, `ui::transform_editor::page`, `ui::dictate_lab::page`). They reuse what
//! Original's pages do, and `app::look_home_tests`, `look_write_tests` and `look_lab_tests` check
//! that no feature went missing. Every other page is the same one in every look.
mod hand;
pub mod ink;
pub mod lens;
mod letters;
pub mod sounds;

pub use ink::Room;

use crate::{
    app::Page,
    look_style::Look,
    storage::Settings,
    theme::{blend, CanvasMotif, MaterialTexture, Palette},
    ui::InsightsTab,
};
use eframe::egui::{
    self,
    epaint::{PathShape, PathStroke},
    pos2, vec2, Color32, CornerRadius, Pos2, Rect, Shape, Stroke,
};
use lens::{hex, mix};

impl Room {
    pub fn name(self) -> &'static str {
        match self {
            Self::Talk => "Talk",
            Self::Write => "Write",
            Self::Meet => "Meet",
            Self::Keep => "Keep",
            Self::Teach => "Teach",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            Self::Talk => "Voice typing, audio files, Ask Screen",
            Self::Write => "Rewrite text, Prompt Lab",
            Self::Meet => "Record and search calls",
            Self::Keep => "Notes, tasks, history",
            Self::Teach => "Words, snippets, style, insights",
        }
    }

    /// The room a page lives in. Settings and Help live outside the rooms and keep the last one.
    pub fn of(page: Page, tab: InsightsTab) -> Option<Self> {
        match page {
            Page::Dictate => Some(Self::Talk),
            Page::Lab | Page::Transforms => Some(Self::Write),
            Page::Meetings => Some(Self::Meet),
            Page::Scratchpad | Page::Tasks => Some(Self::Keep),
            Page::Insights if tab == InsightsTab::History => Some(Self::Keep),
            Page::Insights | Page::Dictionary | Page::Style => Some(Self::Teach),
            Page::Settings | Page::Help => None,
        }
    }
}

fn rgb(c: [f32; 3]) -> Color32 {
    Color32::from_rgb(c[0].round() as u8, c[1].round() as u8, c[2].round() as u8)
}
fn h(v: u32) -> Color32 {
    ink::rgb(v)
}
fn between(a: u32, b: u32, t: f32) -> Color32 {
    rgb(mix(hex(a), hex(b), t))
}

/// The Line's own color set for a room.
pub fn skin(night: bool, room: Room) -> ink::Skin {
    ink::room_skin(room, night)
}

fn deck(night: bool) -> Palette {
    let base = Palette {
        dark: night,
        bg: h(0x04121B),
        surface: h(0x0A222F),
        surface2: h(0x113646),
        nav: h(0x04121B),
        line: h(0x3F7F98),
        fg: h(0xE2F8FF),
        muted: h(0x9BD0E0),
        faint: h(0x93CADB),
        accent: h(0x67E4FF),
        accent_fg: h(0x02161F),
        rec: h(0xFF8FA3),
        amber: h(0xFFB454),
        green: h(0x7CE7B4),
        blue: h(0x67E4FF),
        grid: None,
        textured: false,
        tactile_3d: false,
        motif: CanvasMotif::DeckArcs,
        material: MaterialTexture::None,
    };
    if night {
        return base;
    }
    Palette {
        bg: h(0xE9F3F7),
        surface: h(0xF6FBFD),
        surface2: h(0xD3E5EC),
        nav: h(0xE9F3F7),
        line: h(0x55869A),
        fg: h(0x04222E),
        muted: h(0x2B5162),
        faint: h(0x2B5162),
        accent: h(0x005D79),
        accent_fg: h(0xFFFFFF),
        rec: h(0xB01E45),
        amber: h(0x8F4600),
        green: h(0x0A6847),
        blue: h(0x005D79),
        ..base
    }
}

fn line(night: bool, room: Room) -> Palette {
    let s = ink::room_skin(room, night);
    Palette {
        dark: night,
        bg: h(s.ground),
        surface: h(s.ground2),
        surface2: if night {
            between(s.ground2, s.ink, 0.08)
        } else {
            between(s.ground2, s.ground, 0.72)
        },
        nav: h(s.ground),
        line: between(s.ground, s.soft, if night { 0.62 } else { 0.78 }),
        fg: h(s.ink),
        muted: h(s.soft),
        faint: h(s.soft),
        accent: h(s.hot),
        accent_fg: h(s.on),
        rec: h(if night { 0xFFA0B4 } else { 0xA8123F }),
        amber: h(if night { 0xFFC267 } else { 0x7F4100 }),
        green: h(if night { 0x7FE8BA } else { 0x07593D }),
        blue: h(s.hot),
        grid: None,
        textured: false,
        tactile_3d: false,
        motif: CanvasMotif::Plain,
        material: MaterialTexture::None,
    }
}

/// Colors for a redesign. `None` means Original, which keeps its own color schemes.
pub fn palette(look: Look, night: bool, room: Room) -> Option<Palette> {
    match look {
        Look::Original => None,
        Look::CommandDeck => Some(deck(night)),
        Look::Line => Some(line(night, room)),
    }
}

pub fn is_night(s: &Settings) -> bool {
    s.look_shade.is_night(s.effective_look())
}

/// The one place that decides which colors are on screen.
pub fn active_palette(s: &Settings, room: Room) -> Palette {
    palette(s.effective_look(), is_night(s), room).unwrap_or_else(|| s.effective_theme().palette())
}

/// Colors for the floating bar. Plain Original themes keep its classic warm finish.
///
/// Talking belongs to the Talk room, so the bar keeps those colors whichever page is open.
pub fn bar_palette(s: &Settings) -> Option<Palette> {
    let theme = s.effective_theme();
    palette(s.effective_look(), is_night(s), Room::Talk).or_else(|| theme.is_textured().then(|| theme.palette()))
}

/// The look and shade whose own recordings play, or `None` for the chosen sound pack.
pub fn own_sounds(s: &Settings) -> Option<(Look, bool)> {
    let look = s.effective_look();
    (look != Look::Original && s.look_sounds).then(|| (look, is_night(s)))
}

/// The redesign the floating bar should wear, if one is on.
pub fn bar_look(s: &Settings) -> Option<crate::lantern::BarLook> {
    let look = s.effective_look();
    (look != Look::Original).then(|| crate::lantern::BarLook { look, night: is_night(s) })
}

/// Tint for the window, taskbar and tray icon. It stays put when you change rooms.
pub fn icon_accent(s: &Settings) -> [u8; 3] {
    let [r, g, b, _] = active_palette(s, Room::Talk).accent.to_srgba_unmultiplied();
    [r, g, b]
}

/// The band around the window.
pub fn wall(look: Look, night: bool, room: Room) -> Color32 {
    const DAY: [u32; 5] = [0xFFB9CC, 0xA9CAFF, 0x94E2C2, 0xFFD070, 0xC9B0FF];
    const NIGHT: [u32; 5] = [0x180815, 0x070F26, 0x021B18, 0x1E1302, 0x130828];
    match (look, night) {
        (Look::Line, false) => h(DAY[room as usize]),
        (Look::Line, true) => h(NIGHT[room as usize]),
        (_, false) => h(0xAFCBD7),
        (_, true) => h(0x02080D),
    }
}

/// The edge line around the window.
pub fn edge(look: Look, night: bool, room: Room) -> Color32 {
    match look {
        Look::Line => h(ink::room_skin(room, night).ink),
        _ => h(if night { 0x2C9DC4 } else { 0x4E9DB8 }),
    }
}

/// True when the strip above the page already shows this room's tabs.
pub fn has_room_tabs(s: &Settings) -> bool {
    s.effective_look() != Look::Original && s.layout == crate::theme::LayoutId::Sidebar && !s.dictation_only
}

/// A rectangle with its top left and bottom right corners cut off.
pub fn cut(r: Rect, top: f32, bottom: f32) -> Vec<Pos2> {
    let most = r.width().min(r.height()) * 0.5;
    let (t, b) = (top.min(most), bottom.min(most));
    let mut pts = Vec::with_capacity(6);
    if t > 0.0 {
        pts.push(pos2(r.left() + t, r.top()));
    } else {
        pts.push(r.left_top());
    }
    pts.push(r.right_top());
    if b > 0.0 {
        pts.push(pos2(r.right(), r.bottom() - b));
        pts.push(pos2(r.right() - b, r.bottom()));
    } else {
        pts.push(r.right_bottom());
    }
    pts.push(r.left_bottom());
    if t > 0.0 {
        pts.push(pos2(r.left(), r.top() + t));
    }
    pts
}

/// Switch tracks, dots and tiny badges keep their own shape in every look.
fn keeps_shape(r: Rect, radius: f32) -> bool {
    let (w, hi) = (r.width(), r.height());
    w < 20.0 || hi < 15.0 || (radius >= hi * 0.5 - 1.0 && hi <= 26.0 && w <= hi * 2.1)
}

/// Where each piece of text starts, so a corner never runs through its first letter.
fn text_starts(shape: &Shape, out: &mut Vec<Pos2>) {
    match shape {
        Shape::Vec(list) => list.iter().for_each(|s| text_starts(s, out)),
        Shape::Text(t) => out.push(t.pos + t.galley.rect.min.to_vec2()),
        _ => {}
    }
}

fn restyle_shape(shape: &mut Shape, look: Look, texts: &[Pos2]) {
    let rect = match shape {
        Shape::Vec(list) => {
            for s in list {
                restyle_shape(s, look, texts);
            }
            return;
        }
        Shape::Rect(r) => r,
        _ => return,
    };
    let c = rect.corner_radius;
    let radius = f32::from(c.nw.max(c.ne).max(c.sw).max(c.se));
    if radius < 2.0 || rect.brush.is_some() || rect.blur_width > 0.0 || keeps_shape(rect.rect, radius) {
        return;
    }
    let (r, hi) = (rect.rect, rect.rect.height());
    let text_near = |reach: f32| texts.iter().any(|t| r.contains(*t) && t.x - r.left() < reach);
    match look {
        Look::Original => {}
        Look::CommandDeck => {
            let size = if hi > 72.0 { 13.0 } else { (hi * 0.27).clamp(5.0, 9.0) };
            let at = |on: u8| if on > 0 { size } else { 0.0 };
            let crowded = texts.iter().any(|t| {
                let d = *t - r.min;
                d.x >= 0.0 && d.y >= 0.0 && d.x + d.y < size
            });
            *shape = Shape::Path(PathShape {
                points: cut(r, if crowded { 0.0 } else { at(c.nw) }, at(c.se)),
                closed: true,
                fill: rect.fill,
                stroke: PathStroke {
                    width: rect.stroke.width,
                    color: egui::epaint::ColorMode::Solid(rect.stroke.color),
                    kind: rect.stroke_kind,
                },
            });
        }
        Look::Line => {
            let want = if hi > 72.0 { 18.0 } else { (radius * 1.8).clamp(8.0, 15.0) }.min(hi * 0.5);
            if hi <= 72.0 && text_near(want * 0.75) {
                return;
            }
            let grow = |v: u8| if v == 0 { 0 } else { v.max(want as u8) };
            rect.corner_radius = CornerRadius {
                nw: grow(c.nw),
                ne: grow(c.ne),
                sw: grow(c.sw),
                se: grow(c.se),
            };
        }
    }
}

/// Gives everything already drawn this frame the look's corners. Runs once, at the end of a frame,
/// so no page needs its own version of a button.
pub fn restyle(ctx: &egui::Context, look: Look) {
    if look == Look::Original {
        return;
    }
    let mut layers: Vec<egui::LayerId> = ctx.memory(|m| m.layer_ids().collect());
    let ground = egui::LayerId::background();
    if !layers.contains(&ground) {
        layers.push(ground);
    }
    ctx.graphics_mut(|g| {
        for layer in layers {
            if let Some(list) = g.get_mut(layer) {
                let mut texts = Vec::new();
                list.all_entries().for_each(|s| text_starts(&s.shape, &mut texts));
                for i in 0..list.next_idx().0 {
                    list.mutate_shape(egui::layers::ShapeIdx(i), |s| restyle_shape(&mut s.shape, look, &texts));
                }
            }
        }
    });
}

fn arcs_id() -> egui::Id {
    egui::Id::new("draftr-deck-arcs")
}

/// Command deck's rings spread out from wherever its character is sitting.
pub fn set_arcs_center(ctx: &egui::Context, at: Pos2) {
    ctx.data_mut(|d| d.insert_temp(arcs_id(), at));
}

pub fn paint_arcs(painter: &egui::Painter, rect: Rect, p: &Palette) {
    if !rect.is_positive() || !rect.is_finite() {
        return;
    }
    let c = painter.ctx().data(|d| d.get_temp::<Pos2>(arcs_id())).unwrap_or(pos2(60.0, 24.0));
    let near = (rect.clamp(c) - c).length();
    let far = [rect.left_top(), rect.right_top(), rect.left_bottom(), rect.right_bottom()]
        .into_iter()
        .map(|q| (q - c).length())
        .fold(0.0_f32, f32::max);
    let stroke = Stroke::new(1.0_f32, blend(p.bg, p.accent, 0.10));
    let painter = painter.with_clip_rect(painter.clip_rect().intersect(rect));
    let mut r = 92.0_f32;
    while r < far {
        if r > near {
            painter.circle_stroke(c, r, stroke);
        }
        r += 46.0;
    }
}

/// The band, edge and shaped corners around the whole window.
pub const WALL: f32 = 7.0;

pub fn paint_frame(painter: &egui::Painter, full: Rect, look: Look, night: bool, room: Room) {
    let r = full.shrink(WALL);
    let (wall, edge) = (wall(look, night, room), edge(look, night, room));
    match look {
        Look::Original => {}
        Look::CommandDeck => {
            const C: f32 = 22.0;
            for (at, d) in [(r.left_top(), 1.0_f32), (r.right_bottom(), -1.0)] {
                let q = |x: f32, y: f32| at + vec2(x * d, y * d);
                painter.add(PathShape::convex_polygon(vec![q(-1.0, -1.0), q(C, -1.0), q(-1.0, C)], wall, PathStroke::NONE));
                painter.add(PathShape::convex_polygon(vec![q(C, 0.0), q(C + 9.0, 0.0), q(0.0, C + 9.0), q(0.0, C)], edge, PathStroke::NONE));
            }
            painter.add(PathShape::closed_line(cut(r, C, C), PathStroke::new(1.3_f32, edge)));
        }
        Look::Line => {
            const R: f32 = 20.0;
            for (at, dx, dy) in [
                (r.left_top(), 1.0_f32, 1.0_f32),
                (r.right_top(), -1.0, 1.0),
                (r.right_bottom(), -1.0, -1.0),
                (r.left_bottom(), 1.0, -1.0),
            ] {
                let mid = at + vec2(R * dx, R * dy);
                let mut m = egui::Mesh::default();
                m.colored_vertex(at - vec2(dx, dy), wall);
                for i in 0..=14 {
                    let a = i as f32 / 14.0 * std::f32::consts::FRAC_PI_2;
                    m.colored_vertex(mid - vec2(a.cos() * R * dx, a.sin() * R * dy), wall);
                }
                for i in 1..=14 {
                    m.add_triangle(0, i, i + 1);
                }
                painter.add(Shape::mesh(m));
            }
            painter.rect_stroke(r, CornerRadius::same(R as u8), Stroke::new(2.0_f32, edge), egui::StrokeKind::Middle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look_style::LookShade;

    #[test]
    fn every_page_has_a_room_or_keeps_the_last_one() {
        for page in Page::ALL.into_iter().chain([Page::Style]) {
            let room = Room::of(page, InsightsTab::Overview);
            assert_eq!(room.is_none(), matches!(page, Page::Settings | Page::Help), "{page:?}");
        }
        assert_eq!(Room::of(Page::Insights, InsightsTab::History), Some(Room::Keep));
        assert_eq!(Room::of(Page::Insights, InsightsTab::Overview), Some(Room::Teach));
        assert_eq!(Room::of(Page::Insights, InsightsTab::VoiceProfile), Some(Room::Teach));
    }

    #[test]
    fn high_contrast_and_original_use_draftrs_own_colors() {
        let mut s = Settings::default();
        let same = |a: Palette, b: Palette| format!("{a:?}") == format!("{b:?}");
        assert!(same(active_palette(&s, Room::Meet), s.effective_theme().palette()));
        s.look = Look::Line;
        assert!(!same(active_palette(&s, Room::Meet), s.effective_theme().palette()));
        s.high_contrast = true;
        assert!(same(active_palette(&s, Room::Meet), crate::theme::ThemeId::HighContrast.palette()));
    }

    #[test]
    fn the_line_changes_color_by_room_and_command_deck_does_not() {
        for night in [false, true] {
            let bg = |look, room| palette(look, night, room).unwrap().bg;
            for (i, a) in ink::ROOMS.into_iter().enumerate() {
                assert_eq!(bg(Look::CommandDeck, a), bg(Look::CommandDeck, Room::Talk));
                for b in ink::ROOMS.into_iter().skip(i + 1) {
                    assert_ne!(bg(Look::Line, a), bg(Look::Line, b), "{a:?} and {b:?}");
                }
            }
        }
        let mut s = Settings { look: Look::Line, look_shade: LookShade::Night, ..Default::default() };
        let tint = icon_accent(&s);
        s.look_shade = LookShade::Day;
        assert_ne!(tint, icon_accent(&s));
    }

    #[test]
    fn shapes_change_only_where_a_corner_was_round() {
        let rect = |w: f32, hi: f32, r: u8| {
            Shape::rect_filled(Rect::from_min_size(pos2(10.0, 10.0), vec2(w, hi)), CornerRadius::same(r), Color32::RED)
        };
        let run = |mut s: Shape, look| {
            restyle_shape(&mut s, look, &[]);
            s
        };
        for look in [Look::Original, Look::CommandDeck, Look::Line] {
            // Square panels, dots and switches are left alone.
            for s in [rect(300.0, 200.0, 0), rect(8.0, 8.0, 4), rect(40.0, 22.0, 11)] {
                assert_eq!(run(s.clone(), look), s, "{look:?}");
            }
        }
        let button = rect(120.0, 34.0, 8);
        assert_eq!(run(button.clone(), Look::Original), button);
        let Shape::Path(path) = run(button.clone(), Look::CommandDeck) else { panic!("cut corners") };
        assert_eq!(path.points.len(), 6);
        assert_eq!(path.fill, Color32::RED);
        let Shape::Rect(round) = run(button.clone(), Look::Line) else { panic!("round corners") };
        assert!(round.corner_radius.nw > 8);
        let Shape::Vec(nested) = run(Shape::Vec(vec![button]), Look::CommandDeck) else { panic!() };
        assert!(matches!(nested[0], Shape::Path(_)));
        // A letter sitting in the corner keeps that corner square.
        let mut busy = rect(300.0, 200.0, 8);
        restyle_shape(&mut busy, Look::CommandDeck, &[pos2(14.0, 12.0)]);
        let Shape::Path(path) = busy else { panic!() };
        assert!(path.points.contains(&pos2(10.0, 10.0)) && path.points.len() == 5);
        // A text box, whose words start right at the edge, keeps the corners it was drawn with.
        let mut field = rect(300.0, 32.0, 6);
        restyle_shape(&mut field, Look::Line, &[pos2(14.0, 18.0)]);
        assert_eq!(field, rect(300.0, 32.0, 6));
        // Half of a joined pair keeps its flat side.
        let mut half = rect(80.0, 34.0, 8);
        if let Shape::Rect(r) = &mut half {
            r.corner_radius = CornerRadius { nw: 8, ne: 0, sw: 8, se: 0 };
        }
        let Shape::Path(path) = run(half, Look::CommandDeck) else { panic!() };
        assert_eq!(path.points.len(), 5);
        assert!(path.points.contains(&pos2(90.0, 44.0)));
    }

    #[test]
    fn cut_corners_never_cross_on_tiny_shapes() {
        for (w, hi) in [(10.0, 6.0), (1.0, 40.0), (300.0, 200.0)] {
            let r = Rect::from_min_size(Pos2::ZERO, vec2(w, hi));
            for q in cut(r, 40.0, 40.0) {
                assert!(r.expand(0.01).contains(q), "{q:?} outside {r:?}");
            }
        }
    }
}
