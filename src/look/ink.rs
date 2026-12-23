//! The Line: one stroke of ink. `Ink::update` moves it, `paint` draws it. How it feels comes from the shared `Lens`.
use super::{hand::{phrase, tick, write, Word, POINTS}, lens::{col, hex, mix, Lens, Mode, Motion}};
use eframe::egui::{epaint::{EllipseShape, Mesh, PathShape, PathStroke}, pos2, vec2, Align2, Color32, FontFamily, FontId, Painter, Pos2, Rect, Shape, Vec2};
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Room { Talk, Write, Meet, Keep, Teach }
pub const ROOMS: [Room; 5] = [Room::Talk, Room::Write, Room::Meet, Room::Keep, Room::Teach];
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Idle, Listening, Thinking, Happy, Stuck, Nap }
impl Kind { fn of(l: &Lens) -> Self { match l.mode { Mode::Idle if l.dozing => Kind::Nap, Mode::Idle => Kind::Idle, Mode::Listening => Kind::Listening, Mode::Thinking => Kind::Thinking, Mode::Happy => Kind::Happy, Mode::Stuck => Kind::Stuck } } }

/// Colors of one room, from `mockup/src/s11.css`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Skin { pub ground: u32, pub ground2: u32, pub ink: u32, pub soft: u32, pub hot: u32, pub on: u32, pub eye: u32, pub line: [u32; 3] }
const fn skin(ground: u32, ground2: u32, ink: u32, soft: u32, hot: u32, on: u32, eye: u32, line: [u32; 3]) -> Skin { Skin { ground, ground2, ink, soft, hot, on, eye, line } }
const DAY: [Skin; 5] = [
    skin(0xFFE1E9, 0xFFF7F9, 0x2A0E26, 0x6B4560, 0xB8135A, 0xFFFFFF, 0x2A0E26, [0xFF5A3C, 0xFF2E7E, 0x7A3BFF]), skin(0xD9E8FF, 0xF5F9FF, 0x0E1F47, 0x42557F, 0x1B4BCB, 0xFFFFFF, 0x2A0E26, [0x00A7D9, 0x2F6BFF, 0x8A3BFF]),
    skin(0xCDF3E2, 0xF1FCF7, 0x06302A, 0x2F5B4F, 0x066650, 0xFFFFFF, 0x2A0E26, [0x5BB318, 0x009E83, 0x2F6BFF]), skin(0xFFE7B0, 0xFFFAEC, 0x372200, 0x69501F, 0x934500, 0xFFFFFF, 0x2A0E26, [0xF08A00, 0xFF4B3E, 0xD81B86]),
    skin(0xE6DAFF, 0xFAF7FF, 0x25104D, 0x59467F, 0x6427CC, 0xFFFFFF, 0x2A0E26, [0xE0389A, 0x8A3BFF, 0x2F6BFF])];
const NIGHT: [Skin; 5] = [
    skin(0x2B1027, 0x43203C, 0xFFF0F6, 0xE6BFD0, 0xFF9EBD, 0x2B1027, 0xFFF6FA, [0xFF8A5C, 0xFF5C9A, 0xB48CFF]), skin(0x0F1D40, 0x1D3163, 0xEEF4FF, 0xB7C9EE, 0x8FB8FF, 0x0F1D40, 0xFFF6FA, [0x4FD6FF, 0x6C9BFF, 0xC08CFF]),
    skin(0x06302B, 0x0F4A41, 0xEBFFF7, 0xA9DCC9, 0x6FE3BD, 0x06302B, 0xFFF6FA, [0xB4E85A, 0x3FDDB0, 0x7FB0FF]), skin(0x352207, 0x50370F, 0xFFF8E8, 0xE8CE9B, 0xFFCB6B, 0x352207, 0xFFF6FA, [0xFFC24D, 0xFF8069, 0xFF7CC0]),
    skin(0x221142, 0x372063, 0xF6F0FF, 0xCDBAF2, 0xC9A6FF, 0x221142, 0xFFF6FA, [0xFF8CCB, 0xB48CFF, 0x82AEFF])];
pub fn room_skin(room: Room, night: bool) -> Skin { if night { NIGHT[room as usize] } else { DAY[room as usize] } }
pub fn rgb(v: u32) -> Color32 { Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8) }

fn hump(u: f32, p: f32) -> f32 { (u * PI).sin().max(0.0).powf(p) }
fn fade(q: f32) -> f32 { let q = q.clamp(0.0, 1.0); q * q * (3.0 - 2.0 * q) }

#[derive(Clone, PartialEq, Debug)]
pub struct Ink {
    /// Where the ink is now. It chases the shape it should be in, so any mood can interrupt any other.
    pub at: Vec<Vec2>, pub eyes: Vec2, pub room: Room, pub small: bool, pub word: Word, pub wrote: Option<String>,
    said: String, was: Mode, eye_speed: Vec2, voice: [f32; 90], head: usize, owed: f32, loud: f32, width: f32, tip: f32, marks: f32, ready: bool,
}
impl Ink {
    /// `small` is the version for the floating bar.
    pub fn new(small: bool) -> Self {
        Self { at: vec![Vec2::ZERO; POINTS], eyes: Vec2::ZERO, room: Room::Talk, small, word: write("done"), wrote: Some("done".into()), said: String::new(), was: Mode::Idle, eye_speed: Vec2::ZERO, voice: [0.0; 90], head: 0, owed: 0.0, loud: 0.0, width: if small { 17.0 } else { 12.5 }, tip: 0.0, marks: 0.0, ready: false }
    }
    /// The words so far. The bar can show on a shared screen, so it never keeps them.
    pub fn hear(&mut self, text: &str) { if !self.small && !text.is_empty() && text != self.said { self.said = text.into(); } }
    fn pick<T>(&self, small: T, large: T) -> T { if self.small { small } else { large } }
    fn scale(&self) -> f32 { self.pick(1.42_f32, 1.9).min(self.pick(384.0, 376.0) / self.word.wide) }
    fn word_y(&self) -> f32 { let s = self.scale(); if self.small { 46.0 - 15.0 * s + self.word.down * s } else { ((self.word.up + self.word.down) / 2.0 - 15.0) * s + 22.0 } }
    /// Where point `i` belongs in each mood. The frame is 420 wide, with 0 in the middle.
    fn shape(&self, k: Kind, i: usize, time: f32, since: f32) -> Vec2 {
        let u = i as f32 / (POINTS - 1) as f32; let c = u - 0.5; let t = time;
        match k {
            Kind::Nap => vec2(c * 290.0, 20.0 + hump(u, 0.8) * (8.0 + (t * 1.3).sin() * 4.0)),
            Kind::Listening => {
                // The middle moves first and the sound travels out to both ends.
                let ago = (c.abs() * 0.95 * 60.0).round() as usize; let v = self.voice[(self.head + 90 - ago % 90) % 90]; let f = self.pick(0.62, 1.0);
                vec2(c * 336.0, self.pick(0.74, 1.0) * hump(u, 1.15) * ((c * 58.0 * f - t * 13.0).sin() * (6.0 + v * 62.0) + (c * 23.0 * f + t * 6.0).sin() * v * 22.0))
            }
            Kind::Thinking => {
                // The loops start out messy and roll themselves even.
                let mess = (-since * 2.1).exp(); let g = hump(u, 0.5); let a = u * TAU * self.pick(4.0, 6.0) - t * 5.2; let r = self.pick(31.0, 27.0) * (1.0 + mess * 0.55 * (u * TAU * 2.3 + 1.0).sin());
                vec2(c * self.pick(232.0, 244.0) + a.sin() * r * g, a.cos() * r * 1.12 * g + mess * (u * 9.0 + t * 3.0).sin() * 9.0)
            }
            // A lasso around your words.
            Kind::Stuck => { let a = c * TAU * 1.045 + PI / 2.0; let b = 1.0 + c * 0.06; vec2(-a.cos() * self.pick(148.0, 158.0) * b, self.pick(5.0, 24.0) + a.sin() * self.pick(43.0, 62.0) * b + (t * 1.7 + u * 7.0).sin() * 1.6) }
            Kind::Happy => { let s = self.scale(); self.word.path[i] * s + vec2(0.0, self.word_y()) }
            Kind::Idle => match self.room {
                Room::Talk => vec2(c * 300.0, (u * 6.2 + t * 1.5).sin() * 9.0 * hump(u, 0.6)),
                Room::Write => {
                    let v = u * 1.34; let q = ((v - 0.72) / 0.34).clamp(0.0, 1.0); let w = if v < 0.72 { v } else if v < 1.06 { 0.72 + q * 0.06 } else { v - 0.28 }; let a = q * TAU; let curl = if q > 0.0 && q < 1.0 { 24.0 } else { 0.0 };
                    vec2((w - 0.53) * 300.0 + a.sin() * curl, (w * 5.0 + t * 1.4).sin() * 6.0 * hump((w / 1.06).clamp(0.0, 1.0), 0.6) - (1.0 - a.cos()) * curl)
                }
                Room::Meet => vec2(c * 300.0, 14.0 - (u * TAU).sin().abs().powf(0.8) * (34.0 + (t * 1.7 + if u > 0.5 { 2.0 } else { 0.0 }).sin() * 5.0)),
                Room::Keep => vec2(c * 270.0, -14.0 + hump(u, 0.75) * (36.0 + (t * 1.5).sin() * 3.0)),
                Room::Teach => vec2(c * 300.0, (u * TAU * 2.5 + t * 1.2).sin() * 15.0 * hump(u, 0.5)),
            },
        }
    }
    /// How much of the word is written. It takes about a second.
    fn written(&self, since: f32) -> f32 { fade((since - 0.04) / self.pick(0.62, 0.95)) }
    /// Like `shape`, but while writing, the ink still to be used waits in a straight line ahead of the pen.
    fn wants(&self, k: Kind, i: usize, time: f32, since: f32) -> Vec2 {
        if k != Kind::Happy { return self.shape(k, i, time, since); }
        let u = i as f32 / (POINTS - 1) as f32; let f = self.written(since); if u <= f { return self.shape(k, i, time, since); }
        let pen = self.shape(k, (f * (POINTS - 1) as f32) as usize, time, since); let end = (pen.x + 6.0).max(190.0);
        vec2(pen.x + (end - pen.x) * (u - f) / (1.0 - f + 0.001), pen.y + (self.word_y() + 14.0 * self.scale() - pen.y) * ((u - f) * 9.0).clamp(0.0, 1.0))
    }
    /// The highest ink near `x`.
    fn top(&self, x: f32, reach: f32) -> f32 { let t = self.at.iter().filter(|v| (v.x - x).abs() < reach).fold(99.0_f32, |t, v| t.min(v.y)); if t == 99.0 { 0.0 } else { t } }
    fn seat(&self, k: Kind, l: &Lens) -> Vec2 {
        let r = self.pick(25.0, 19.0); let g = l.gaze.x;
        match k {
            Kind::Listening => vec2(g * 16.0, -self.pick(34.0, 30.0) - self.loud * self.pick(40.0, 58.0) - r), Kind::Thinking => vec2(l.ponder() * 20.0, -self.pick(38.0, 33.0) - r - 3.0), Kind::Stuck => vec2(g * 14.0, -self.pick(36.0, 40.0) - r),
            Kind::Happy => { let x = self.tip.min(self.pick(118.0, 138.0)).max(-150.0); vec2(x, self.top(x, self.pick(52.0, 44.0)) - r - self.pick(5.0, 8.0)) }
            Kind::Idle | Kind::Nap => vec2(g * 34.0, self.top(g * 34.0, 30.0) - r + if k == Kind::Nap { 6.0 } else { 2.0 }),
        }
    }
    fn width_for(&self, k: Kind) -> f32 { match k { Kind::Happy => self.pick(9.0_f32, 7.0).max(self.pick(6.6, 5.6) * self.scale()), _ if self.small => 17.0, Kind::Thinking => 9.5, _ => 12.5 } }
    /// The finished pose with nothing moving.
    fn settle(&mut self, k: Kind, l: &Lens) {
        self.at = (0..POINTS).map(|i| self.shape(k, i, l.time, l.since)).collect(); self.tip = self.at[POINTS - 1].x - 30.0; self.eyes = self.seat(k, l); self.eye_speed = Vec2::ZERO; self.marks = 1.0; self.width = self.width_for(k); self.ready = true;
    }
    pub fn pose(&mut self, l: &Lens) { self.voice = [0.5; 90]; self.loud = 0.5; self.settle(Kind::of(l), l); }
    /// Call right after `Lens::update`, with the same `dt`.
    pub fn update(&mut self, l: &Lens, dt: f32, motion: Motion) {
        let dt = dt.clamp(0.0, 0.07); let k = Kind::of(l);
        if l.mode != self.was {
            if l.mode == Mode::Happy {
                // In the window it writes your first words. The bar only ever says "done".
                let heard = self.was == Mode::Thinking && !self.said.is_empty() && !self.small;
                self.wrote = if heard { phrase(&self.said) } else { Some("done".into()) }; self.word = self.wrote.as_deref().map_or_else(tick, write);
            }
            if !matches!(l.mode, Mode::Listening | Mode::Thinking) { self.said.clear(); }
            self.was = l.mode; self.marks = 0.0;
        }
        if motion == Motion::Still { self.owed = 0.0; self.pose(l); return; }
        self.owed += dt; while self.owed > 1.0 / 60.0 { self.owed -= 1.0 / 60.0; self.head = (self.head + 1) % 90; self.voice[self.head] = l.amp; }
        self.loud += (l.amp - self.loud) * (dt * 7.0).min(1.0);
        if !self.ready { self.settle(k, l); self.marks = 0.0; }
        let rate = match k { Kind::Listening => 26.0, Kind::Thinking => 15.0, Kind::Happy => 30.0, Kind::Stuck => 12.0, _ => 9.0 }; let q = 1.0 - (-dt * rate as f32).exp();
        for i in 0..POINTS { let step = (self.wants(k, i, l.time, l.since) - self.at[i]) * q; self.at[i] += step; }
        self.width += (self.width_for(k) - self.width) * (1.0 - (-dt * 10.5).exp());
        if k == Kind::Happy { self.tip = self.shape(k, (self.written(l.since) * (POINTS - 1) as f32 * 0.93).round() as usize, 0.0, 0.0).x; self.marks = ((l.since - self.pick(0.66, 1.0)) / 0.22).clamp(0.0, 1.0); }
        // The eyes are carried: they arrive just after the ink does.
        let to = self.seat(k, l); let d = dt / 3.0;
        for _ in 0..3 { self.eye_speed.x += ((to.x - self.eyes.x) * 230.0 - self.eye_speed.x * 24.0) * d; self.eye_speed.y += ((to.y - self.eyes.y) * 250.0 - self.eye_speed.y * 23.0) * d; self.eyes += self.eye_speed * d; }
    }
}
/// Splits the kept words over two short lines.
pub fn fold(text: &str) -> [String; 2] {
    let short = |s: &str| if s.chars().count() > 17 { s.chars().take(16).chain(['…']).collect() } else { s.to_string() };
    let mut out = [String::new(), String::new()]; let mut n = 0;
    for w in text.split_whitespace() {
        let w = short(w);
        if !out[n].is_empty() && out[n].chars().count() + 1 + w.chars().count() > 17 { if n == 1 { out[1] = out[1].chars().take(16).chain(['…']).collect(); break; } n = 1; }
        if !out[n].is_empty() { out[n].push(' '); } out[n].push_str(&w);
    }
    out
}

/// A stroke that can change width and color along the way. egui has no such stroke, so this builds the triangles itself.
/// `half` is half the width at each point, `soft` is the width of the smoothed edge: one real pixel.
fn ribbon(m: &mut Mesh, pts: &[Pos2], half: impl Fn(usize) -> f32, color: impl Fn(Pos2) -> Color32, soft: f32, round_ends: bool) {
    let disc = |m: &mut Mesh, at: Pos2, r: f32| {
        const N: u32 = 14; let c = color(at); let b = m.vertices.len() as u32; m.colored_vertex(at, c); let (inner, outer) = ((r - soft / 2.0).max(0.0), r + soft / 2.0);
        for i in 0..N { let d = Vec2::angled(i as f32 / N as f32 * TAU); m.colored_vertex(at + d * inner, c); m.colored_vertex(at + d * outer, Color32::TRANSPARENT); }
        for i in 0..N { let (p, q) = (b + 1 + i * 2, b + 1 + (i + 1) % N * 2); m.add_triangle(b, p, q); m.add_triangle(p, p + 1, q); m.add_triangle(q, p + 1, q + 1); }
    };
    // Four points across the stroke: clear, solid, solid, clear.
    let rung = |m: &mut Mesh, at: Pos2, n: Vec2, h: f32| -> u32 {
        let b = m.vertices.len() as u32; let c = color(at); let (inner, outer) = ((h - soft / 2.0).max(0.0), h + soft / 2.0);
        m.colored_vertex(at + n * outer, Color32::TRANSPARENT); m.colored_vertex(at + n * inner, c); m.colored_vertex(at - n * inner, c); m.colored_vertex(at - n * outer, Color32::TRANSPARENT); b
    };
    // Points on top of each other have no direction, so skip them.
    let mut keep: Vec<usize> = Vec::with_capacity(pts.len()); for i in 0..pts.len() { if keep.last().is_none_or(|&j| (pts[i] - pts[j]).length_sq() > 0.01) { keep.push(i); } }
    if keep.len() < 2 { if let Some(&i) = keep.first() { disc(m, pts[i], half(i)); } return; }
    let way = |a: usize| (pts[keep[a + 1]] - pts[keep[a]]).normalized(); let last = keep.len() - 1;
    if round_ends { disc(m, pts[keep[0]], half(keep[0])); }
    let mut before = way(0); let mut from = rung(m, pts[keep[0]], before.rot90(), half(keep[0]));
    for a in 1..=last {
        let i = keep[a]; let next = if a < last { way(a) } else { before }; let bend = before.dot(next); let smooth = bend > 0.8;
        // Gentle bends share one rung. Sharp ones get a round joint, or the ribbon would pinch.
        let n = if smooth { let s = (before + next).normalized(); s.rot90() / s.dot(before) } else { before.rot90() };
        let to = rung(m, pts[i], n, half(i));
        for e in 0..3 { m.add_triangle(from + e, from + e + 1, to + e); m.add_triangle(from + e + 1, to + e + 1, to + e); }
        from = if smooth { to } else { disc(m, pts[i], half(i)); rung(m, pts[i], next.rot90(), half(i)) }; before = next;
    }
    if round_ends { disc(m, pts[keep[last]], half(keep[last])); }
}

/// The wavy line under the room you are in.
pub fn underline(p: &Painter, from: Pos2, wide: f32, skin: &Skin) {
    let c = skin.line.map(hex); let pts: Vec<Pos2> = (0..=60).map(|i| { let u = i as f32 / 60.0; from + vec2(u * wide, -(u * TAU * 2.6).sin() * 2.1) }).collect();
    let mut m = Mesh::default(); let paint_at = |at: Pos2| { let q = ((at.x - from.x) / wide).clamp(0.0, 1.0) * 2.0; col(if q < 1.0 { mix(c[0], c[1], q) } else { mix(c[1], c[2], q - 1.0) }, 1.0) };
    ribbon(&mut m, &pts, |_| 1.35, paint_at, 1.0 / p.ctx().pixels_per_point(), true); p.add(Shape::mesh(m));
}

/// A line through your own numbers, in the room's three colors.
pub fn thread(p: &Painter, pts: &[Pos2], half: f32, skin: &Skin) {
    let (Some(a), Some(b)) = (pts.first(), pts.last()) else { return }; let c = skin.line.map(hex); let wide = (b.x - a.x).max(1.0);
    let paint_at = |at: Pos2| { let q = ((at.x - a.x) / wide).clamp(0.0, 1.0) * 2.0; col(if q < 1.0 { mix(c[0], c[1], q) } else { mix(c[1], c[2], q - 1.0) }, 1.0) };
    let mut m = Mesh::default(); ribbon(&mut m, pts, |_| half, paint_at, 1.0 / p.ctx().pixels_per_point(), true); p.add(Shape::mesh(m));
}

/// Draws into `rect`. `kept` are the words it holds after a failed paste.
pub fn paint(p: &Painter, rect: Rect, k: &Ink, l: &Lens, skin: &Skin, kept: &str) {
    let z = rect.width() / 420.0; let small = k.small; let kind = Kind::of(l); let one = 1.0 / p.ctx().pixels_per_point(); let since = l.since;
    let on = |v: f32| v.clamp(0.0, 1.0); let (sad, nap, happy, think, listen) = (on(l.sad.at), on(l.nap.at), on(l.happy.at), on(l.think.at), on(l.listen.at));
    let done_at = if small { 0.62 } else { 1.0 }; let lift = if kind == Kind::Happy && since > 1.05 && since < 1.35 { ((since - 1.05) / 0.3 * PI).sin() * if small { 6.0 } else { 12.0 } } else { 0.0 };
    let shake = if kind == Kind::Stuck { (since * 30.0).sin() * (-since * 6.5).exp() * 13.0 } else { 0.0 };
    let middle = pos2(rect.center().x + shake * z, rect.top() + rect.height() * if small { 0.66 } else { 0.57 } - lift * z); let tf = |v: Vec2| middle + v * z;
    let colors = skin.line.map(hex); let blend = |x: f32| { let q = ((x + 160.0) / 320.0).clamp(0.0, 1.0) * 2.0; if q < 1.0 { mix(colors[0], colors[1], q) } else { mix(colors[1], colors[2], q - 1.0) } };
    let paint_at = |at: Pos2| col(blend((at.x - middle.x) / z), 1.0); let ground = hex(skin.ground); let eye = hex(skin.eye); let eye_color = col(eye, 1.0); let spark = if skin.on == 0xFFFFFF { Color32::WHITE } else { rgb(0x1A0A18) };

    // Pull it and it bends like a string.
    let pts: Vec<Pos2> = k.at.iter().map(|v| { let w = (1.0 - (v.x - l.pull.x * 120.0).abs() / 210.0).max(0.0); tf(vec2(v.x + l.pull.x * 46.0 * w, v.y + l.pull.y * if small { 70.0 } else { 150.0 } * w)) }).collect();
    // A broad nib: strokes swell and thin with their direction.
    let half = |i: usize| { let j = i.max(1); let d = pts[j] - pts[j - 1]; let ends = (i as f32 / 8.0).min((POINTS - i) as f32 / 8.0).min(1.0); k.width * z * 0.5 * (0.74 + 0.42 * (d.y.atan2(d.x) + 0.65).sin().abs()) * (0.45 + 0.55 * ends) };
    let mut m = Mesh::default();
    if kind == Kind::Thinking && think > 0.6 {
        // Loops pass over themselves with a small gap.
        let mut i = 1; while i < POINTS { let n = (i + 8).min(POINTS - 1); if i > 8 { ribbon(&mut m, &pts[i..=n], |_| k.width * z * 0.85, |_| col(ground, 1.0), one, false); } let from = i.saturating_sub(4); ribbon(&mut m, &pts[from..=n], |j| half(from + j), paint_at, one, true); i += 8; }
    } else { ribbon(&mut m, &pts, half, paint_at, one, true); }
    if kind == Kind::Happy && k.marks > 0.0 { let s = k.scale(); let y = k.word_y(); for q in &k.word.marks {
        let n = ((q.len() as f32 * k.marks).ceil() as usize).clamp(2, q.len()); let line: Vec<Pos2> = q[..n].iter().map(|v| tf(*v * s + vec2(0.0, y))).collect(); ribbon(&mut m, &line, |_| k.width * z * 0.475, paint_at, one, true);
    } }
    p.add(Shape::mesh(m));
    // Wet ink catches a little light.
    if !small && skin.line[0] != skin.line[2] && !matches!(kind, Kind::Happy | Kind::Thinking) && listen < 0.3 {
        let off = vec2(-0.05, -0.2) * k.width * z; p.add(PathShape::line(pts[14..POINTS - 14].iter().map(|v| *v + off).collect(), PathStroke::new(k.width * 0.16 * z, col([255.0; 3], 0.38))));
    }
    // Your words, safe inside.
    let show = on((sad - 0.55) / 0.4);
    if show > 0.0 { if small { for (i, wide) in [120.0, 76.0].into_iter().enumerate() { let r = Rect::from_min_size(tf(vec2(-wide / 2.0, -14.0 + i as f32 * 25.0)), vec2(wide, 12.0) * z); p.rect_filled(r, 6.0 * z, col(eye, show)); } }
        else { let lines = fold(kept); let first = if lines[1].is_empty() { 34.0 } else { 18.0 }; for (i, t) in lines.iter().enumerate() { p.text(tf(vec2(0.0, first + i as f32 * 33.0 - 11.3)), Align2::CENTER_CENTER, t, FontId::new(27.0 * z, FontFamily::Name("semibold".into())), col(eye, show)); } } }
    // The eyes watch the pen while it writes and smile when the last letter lands.
    let grin = if kind == Kind::Happy { happy * on((since - if small { 0.6 } else { 0.92 }) / 0.14) } else { happy }; let watch = on(happy - grin); let r = if small { 16.0 } else { 11.5 }; let gap = if small { 25.0 } else { 19.0 };
    let at = k.eyes + vec2(l.pull.x * 46.0, l.pull.y * if small { 60.0 } else { 120.0 } * (1.0 - k.eyes.x.abs() / 210.0).max(0.0)); let mut m = Mesh::default();
    for side in [-1.0_f32, 1.0] {
        let open = 0.5 + 0.5 * side * l.ponder(); let shut = l.blink * (1.0 - grin) * (1.0 - nap); let curl = grin - nap;
        let rx = r * (1.0 - 0.04 * listen); let ry = r * 1.42 * (1.0 + 0.14 * listen + l.amp * 0.1 * listen) * (1.0 - think * (0.62 - 0.5 * open)) * (1.0 - sad * 0.16) * (1.0 - on(shut.max(curl.abs() * 1.5)));
        let c = at + vec2(side * gap + l.gaze.x * r * 0.5 * (1.0 - think), l.gaze.y * r * 0.4 - think * r * 0.35);
        if ry < r * 0.3 {
            let deep = curl * r * 1.15; let line: Vec<Pos2> = (0..=16).map(|i| { let q = i as f32 / 16.0 * PI; tf(c + vec2(-q.cos() * r * 1.02, deep * 0.45 - q.sin() * deep)) }).collect(); ribbon(&mut m, &line, |_| r * 0.31 * z, |_| eye_color, one, true);
        } else {
            p.add(EllipseShape::filled(tf(c), vec2(rx, ry) * z, eye_color));
            if ry > r * 0.6 { let look = watch * r * 0.34; p.circle_filled(tf(c + vec2(-rx * 0.28 + l.gaze.x * rx * 0.2 + look * 0.5, -ry * 0.36 + look * 2.1)), r * 0.3 * z, spark); }
        }
        if sad > 0.1 { let c2 = col(mix(ground, eye, sad), 1.0); ribbon(&mut m, &[tf(c + vec2(-side * r * 0.95, -r * 2.15)), tf(c + vec2(side * r * 0.95, -r * 1.6))], |_| r * 0.22 * z, |_| c2, one, true); }
    }
    p.add(Shape::mesh(m));
    // A flick of the pen when the last letter lands.
    let q = (since - done_at) / 0.7;
    if kind == Kind::Happy && happy > 0.5 && q > 0.0 && q < 1.0 { let far = 1.0 - (1.0 - q).powi(3); for i in 0..9 {
        let d = Vec2::angled(-PI * 0.92 + i as f32 / 8.0 * PI * 0.84); let odd = i % 2 == 1; let reach = if small { 34.0 + far * if odd { 22.0 } else { 34.0 } } else { 40.0 + far * if odd { 48.0 } else { 74.0 } };
        p.circle_filled(tf(vec2(at.x + d.x * reach * 1.25, at.y.min(-10.0) + d.y * reach * 0.8 + q * q * 26.0)), if small { 6.0 } else { 5.0 } * (1.0 - q) * if odd { 1.0 } else { 0.7 } * z, col(colors[i % 3], 1.0));
    } }
    if nap > 0.05 { for i in 0..if small { 1 } else { 2 } {
        let q = (l.time * 0.28 + i as f32 * 0.5).fract(); let w = if small { 30.0 } else { 22.0 } + q * 12.0;
        p.add(PathShape::line([(0.05, -0.5), (0.45, -0.5), (0.05, -0.05), (0.47, -0.05)].map(|(x, y)| tf(vec2(at.x + 44.0 + q * 24.0 + x * w, at.y - 8.0 - q * 40.0 + y * w))).to_vec(), PathStroke::new(w * 0.15 * z, col(colors[2], (q * PI).sin() * nap))));
    } }
}
#[cfg(test)]
mod tests {
    use super::*;
    const ALL: [Mode; 5] = [Mode::Idle, Mode::Listening, Mode::Thinking, Mode::Happy, Mode::Stuck];
    fn run(l: &mut Lens, k: &mut Ink, secs: f32, fps: f32) { for _ in 0..(secs * fps).round() as usize { l.update(1.0 / fps, Motion::Lively, Vec2::ZERO, false); k.update(l, 1.0 / fps, Motion::Lively); } }
    fn talk(l: &mut Lens, k: &mut Ink, words: &str, end: Mode, fps: f32) {
        l.set_mode(Mode::Listening, Motion::Lively); k.hear(words); run(l, k, 1.0, fps); l.set_mode(Mode::Thinking, Motion::Lively); run(l, k, 1.0, fps); l.set_mode(end, Motion::Lively);
    }
    #[test] fn matches_the_mockup() {
        let mut seen = 0;
        for line in include_str!("ink_key.txt").lines().filter(|l| l.starts_with("shape ")) {
            let q: Vec<&str> = line.split(' ').collect(); let n: Vec<f32> = q[3..].iter().map(|v| v.parse().unwrap()).collect(); let mut k = Ink::new(n[0] == 1.0);
            let kind = match q[1] { "nap" => Kind::Nap, "listening" => Kind::Listening, "thinking" => Kind::Thinking, "stuck" => Kind::Stuck, "happy" => Kind::Happy, _ => Kind::Idle };
            k.room = match q[2] { "write" => Room::Write, "meet" => Room::Meet, "keep" => Room::Keep, "teach" => Room::Teach, _ => Room::Talk };
            k.word = write("lunch on"); k.voice = std::array::from_fn(|i| 0.5 + 0.4 * (i as f32 * 0.3).sin()); k.head = 31;
            for (j, i) in [0, 55, 160, 238, 319].into_iter().enumerate() {
                for (what, got, o) in [("shape", k.shape(kind, i, n[1], n[2]), 3), ("wants", k.wants(kind, i, n[1], n[2]), 5)] {
                    let want = vec2(n[o + j * 4], n[o + 1 + j * 4]); assert!((got - want).length() < 0.06, "{line}\n{what} {i}: {got:?} not {want:?}");
                }
            }
            seen += 1;
        }
        assert_eq!(seen, 40);
    }
    #[test] fn finishes_the_word_before_it_leaves() { for fps in [15.0, 30.0, 60.0] { for small in [false, true] {
        let (mut l, mut k) = (Lens::new(), Ink::new(small)); talk(&mut l, &mut k, "Lunch on Thursday works.", Mode::Happy, fps); run(&mut l, &mut k, 1.5, fps);
        assert_eq!(k.wrote.as_deref(), Some(if small { "done" } else { "lunch on" }));
        let off = (0..POINTS).map(|i| (k.at[i] - k.shape(Kind::Happy, i, 0.0, 9.0)).length()).fold(0.0, f32::max); assert!(off < 3.0 && k.marks == 1.0, "{off} away at {fps}");
    } } }
    #[test] fn the_bar_never_writes_your_words_and_nothing_is_kept() {
        let (mut l, mut k) = (Lens::new(), Ink::new(true)); talk(&mut l, &mut k, "secret plan", Mode::Happy, 30.0); run(&mut l, &mut k, 0.2, 30.0);
        assert_eq!(k.wrote.as_deref(), Some("done")); assert!(!format!("{k:?}").contains("secret"));
        let mut k = Ink::new(false); talk(&mut l, &mut k, "secret plan", Mode::Happy, 30.0); run(&mut l, &mut k, 0.2, 30.0); assert_eq!(k.said, "");
    }
    #[test] fn discarded_words_are_not_written_later() {
        let (mut l, mut k) = (Lens::new(), Ink::new(false)); l.set_mode(Mode::Listening, Motion::Lively); k.hear("old words"); run(&mut l, &mut k, 0.5, 30.0); l.set_mode(Mode::Idle, Motion::Lively); run(&mut l, &mut k, 0.5, 30.0);
        l.set_mode(Mode::Thinking, Motion::Lively); run(&mut l, &mut k, 0.5, 30.0); l.set_mode(Mode::Happy, Motion::Lively); run(&mut l, &mut k, 0.2, 30.0); assert_eq!(k.wrote.as_deref(), Some("done"));
    }
    #[test] fn a_failed_paste_circles_the_words() {
        let (mut l, mut k) = (Lens::new(), Ink::new(false)); talk(&mut l, &mut k, "Move the launch", Mode::Stuck, 30.0); run(&mut l, &mut k, 1.5, 30.0);
        let left = k.at.iter().fold(0.0_f32, |a, v| a.min(v.x)); let low = k.at.iter().fold(0.0_f32, |a, v| a.max(v.y)); let (a, b) = (k.at[0], k.at[POINTS - 1]);
        assert!(left < -140.0 && low > 70.0, "left {left}, low {low}"); assert!(a.x > b.x && (a.y - b.y).abs() < 15.0, "the loop must cross itself so nothing falls out: {a:?} {b:?}");
    }
    #[test] fn moves_with_the_voice_within_a_tenth_of_a_second() {
        let (mut l, mut k) = (Lens::new(), Ink::new(false)); run(&mut l, &mut k, 1.0, 60.0); l.set_mode(Mode::Listening, Motion::Lively); run(&mut l, &mut k, 0.1, 60.0);
        assert!(k.at.iter().any(|v| v.y.abs() > 12.0));
    }
    #[test] fn still_shows_every_mood_without_moving() { for m in ALL { for small in [false, true] {
        let (mut l, mut k) = (Lens::new(), Ink::new(small)); l.set_mode(m, Motion::Still); let mut go = |l: &mut Lens| { l.update(0.016, Motion::Still, vec2(1.0, 1.0), false); k.update(l, 0.016, Motion::Still); k.clone() };
        let a = go(&mut l); for _ in 0..200 { assert_eq!(a, go(&mut l), "{m:?}"); }
    } } }
    #[test] fn stays_in_its_frame_even_when_interrupted() { for small in [false, true] { for fps in [15.0, 60.0] {
        let (mut l, mut k) = (Lens::new(), Ink::new(small)); let (top, bottom) = if small { (-125.0, 64.0) } else { (-215.0, 160.0) };
        for i in 0..3000 { if i % 5 == 0 { k.room = ROOMS[i / 50 % 5]; l.set_mode(ALL[(i / 5 * 3) % 5], Motion::Lively); k.hear("jumping quickly"); } l.dozing = i % 400 > 380 && l.mode == Mode::Idle; run(&mut l, &mut k, 1.0 / fps, fps);
            assert!(k.at.iter().all(|v| v.is_finite() && v.x.abs() <= 205.0 && v.y > top && v.y < bottom), "{:?} at {fps}, small {small}: {:?}", l.mode, k.at.iter().fold(vec2(0.0, 0.0), |a, v| a.max(v.abs())));
            assert!(k.eyes.is_finite() && k.eyes.x.abs() < 190.0 && k.eyes.y < 60.0 && k.eyes.y > if small { -150.0 } else { -190.0 }, "eyes {:?}", k.eyes); }
    } } }
    #[test] fn kept_words_fit_two_lines() {
        assert_eq!(fold("Move the launch to Friday."), ["Move the launch", "to Friday."].map(String::from)); assert_eq!(fold("Hello"), ["Hello", ""].map(String::from));
        for t in ["", "One two three four five six seven eight nine ten", "Donaudampfschifffahrtsgesellschaft is long", "日本語のとても長い文章がここに入りますよね、たぶん"] { assert!(fold(t).iter().all(|l| l.chars().count() <= 18), "{:?}", fold(t)); }
    }
}
