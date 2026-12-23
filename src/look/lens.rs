//! The two-eyed character: how he feels (`Lens::update`) and how he is drawn (`paint`).
use eframe::egui::{epaint::{Mesh, PathShape, PathStroke}, vec2, Color32, Painter, Pos2, Rect, Shape, Vec2};
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode { Idle, Listening, Thinking, Happy, Stuck }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Motion { Lively, Still }
pub const DOZE_AFTER: f32 = 45.0;

/// A value that moves toward its goal like a spring, so it can overshoot a little and settle.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Spring { pub at: f32, speed: f32 }
impl Spring {
    fn step(&mut self, to: f32, stiff: f32, damp: f32, dt: f32) {
        // Small steps keep a stiff spring steady when redraws are slow.
        for _ in 0..4 { let d = dt / 4.0; self.speed += ((to - self.at) * stiff - self.speed * damp) * d; self.at += self.speed * d; }
    }
    fn hold(&mut self, at: f32) { *self = Self { at, speed: 0.0 }; }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Lens {
    pub mode: Mode, /// The real voice, 0 to 1. `None` pretends, for pictures and previews.
    pub voice: Option<f32>, pub dozing: bool, pub quiet: f32, pub pull: Vec2,
    /// How much of each mood is showing, 0 to 1. Moods melt into each other through these.
    pub(crate) listen: Spring, pub(crate) think: Spring, pub(crate) happy: Spring, pub(crate) sad: Spring, pub(crate) nap: Spring,
    /// The ears follow `listen`, the right one a moment later than the left.
    ears: [Spring; 2],
    squash: Spring, pub(crate) gaze: Vec2, pub(crate) amp: f32, pub(crate) blink: f32, pub(crate) time: f32, pub(crate) since: f32,
    pull_speed: Vec2, blink_in: f32, blink_left: f32, blink_again: bool, glance: Vec2, glance_in: f32, seed: u32,
}
impl Lens {
    pub fn new() -> Self {
        let o = Spring::default();
        Self { mode: Mode::Idle, voice: None, dozing: false, quiet: 0.0, pull: Vec2::ZERO, listen: o, think: o, happy: o, sad: o, nap: o, ears: [o; 2], squash: o, gaze: Vec2::ZERO,
            amp: 0.0, blink: 0.0, time: 1.2, since: 9.0, pull_speed: Vec2::ZERO, blink_in: 3.2, blink_left: 0.0, blink_again: false, glance: Vec2::ZERO, glance_in: 0.0, seed: 0x9E37_79B9 }
    }
    /// The finished expression with nothing moving. Used for reduced motion and for pictures.
    pub fn settle(&mut self) {
        let on = |b: bool| b as u8 as f32; let m = self.mode; let nap = self.dozing && m == Mode::Idle;
        self.listen.hold(on(m == Mode::Listening)); self.think.hold(on(m == Mode::Thinking)); self.happy.hold(on(m == Mode::Happy)); self.sad.hold(on(m == Mode::Stuck)); self.nap.hold(on(nap));
        for e in &mut self.ears { e.hold(on(m == Mode::Listening)); }
        self.squash.hold(0.0); self.gaze = Vec2::ZERO; self.blink = 0.0; self.amp = if m == Mode::Listening { 0.45 } else { 0.0 };
        self.time = 1.2; self.since = 9.0; self.pull = Vec2::ZERO; self.pull_speed = Vec2::ZERO;
    }
    pub fn set_mode(&mut self, mode: Mode, motion: Motion) {
        if mode == self.mode { return; }
        self.mode = mode; self.wake();
        if motion == Motion::Lively {
            self.since = 0.0;
            // A quick blink hides the change of shape. Listening opens straight away, so he never looks late.
            if mode != Mode::Listening { self.blink_left = 0.08; }
            self.squash.speed += match mode { Mode::Listening => -1.9, Mode::Thinking => 0.8, Mode::Stuck => 1.7, _ => 0.0 };
        }
    }
    pub fn wake(&mut self) {
        if self.dozing { self.dozing = false; self.squash.speed -= 1.8; self.blink_left = 0.1; }
        self.quiet = 0.0;
    }
    fn random(&mut self) -> f32 {
        self.seed ^= self.seed << 13; self.seed ^= self.seed >> 17; self.seed ^= self.seed << 5;
        self.seed as f32 / u32::MAX as f32
    }
    /// `look` is where the mouse or typing box is, from -1 to 1. `held` means he is being pulled.
    pub fn update(&mut self, dt: f32, motion: Motion, look: Vec2, held: bool) {
        let dt = dt.clamp(0.0, 0.07);
        if motion == Motion::Still { self.quiet = 0.0; self.dozing = false; self.settle(); return; }
        if self.mode == Mode::Idle { self.quiet += dt } else { self.quiet = 0.0; self.dozing = false; }
        if self.quiet > DOZE_AFTER { self.dozing = true; }
        self.time += dt; self.since += dt;
        let on = |b: bool| b as u8 as f32; let (m, nap) = (self.mode, self.dozing);
        self.listen.step(on(m == Mode::Listening), 420.0, 30.0, dt); self.think.step(on(m == Mode::Thinking), 260.0, 26.0, dt);
        self.happy.step(on(m == Mode::Happy), 420.0, 36.0, dt); self.sad.step(on(m == Mode::Stuck), 220.0, 25.0, dt); self.nap.step(on(nap), 30.0, 10.0, dt);
        let ear = self.listen.at; self.ears[0].step(ear, 520.0, 21.0, dt); self.ears[1].step(self.ears[0].at, 620.0, 23.0, dt);
        self.squash.step(0.0, 260.0, 14.0, dt); self.squash.at = self.squash.at.clamp(-0.22, 0.22);
        if !held { for _ in 0..4 { let d = dt / 4.0; self.pull_speed += (-self.pull * 190.0 - self.pull_speed * 9.0) * d; self.pull += self.pull_speed * d; } }
        let want = if let (Mode::Listening, Some(v)) = (m, self.voice) { v } else if m == Mode::Listening { 0.3 + 0.7 * ((self.time * 5.88).sin() * (self.time * 2.44).sin()).abs() } else { 0.0 };
        self.amp += (want - self.amp) * (dt * 17.0).min(1.0);
        // Blinks come at uneven times, and now and then in pairs.
        self.blink_in -= dt;
        if self.blink_in <= 0.0 {
            if matches!(m, Mode::Idle | Mode::Listening | Mode::Stuck) && !nap { self.blink_left = 0.09; }
            self.blink_again = !self.blink_again && self.random() < 0.22; self.blink_in = if self.blink_again { 0.24 } else { 2.6 + self.random() * 3.4 };
        }
        self.blink_left -= dt;
        // Eyes close faster than they open.
        let shut = on(self.blink_left > 0.0); self.blink += (shut - self.blink) * (dt * if shut > 0.5 { 48.0 } else { 22.0 }).min(1.0);
        let mut to = look;
        if m == Mode::Idle && !nap && self.quiet > 3.5 {
            self.glance_in -= dt;
            if self.glance_in <= 0.0 { self.glance_in = 1.3 + self.random() * 2.6; self.glance = if self.random() < 0.45 { Vec2::ZERO } else { vec2(self.random() * 1.5 - 0.75, self.random() * 0.9 - 0.45) }; }
            to = self.glance;
        }
        if matches!(m, Mode::Thinking | Mode::Stuck | Mode::Happy) || nap { to *= 0.2; }
        self.gaze += (vec2(to.x.clamp(-1.0, 1.0), to.y.clamp(-1.0, 1.0)) - self.gaze) * (dt * 13.0).min(1.0);
    }
    /// Which way he looks while he wonders, -1 to 1. He holds each side, then switches.
    pub(crate) fn ponder(&self) -> f32 { ((self.time * 1.9).sin() * 5.0).tanh() }
}

/// Microphone level to how much the character moves. Quiet speech still shows.
pub fn loudness(level: f32) -> f32 { if level.is_finite() { (level.max(0.0) * 9.0).sqrt().clamp(0.06, 1.0) } else { 0.06 } }
pub(crate) fn hex(v: u32) -> [f32; 3] { [(v >> 16 & 255) as f32, (v >> 8 & 255) as f32, (v & 255) as f32] }
pub(crate) fn mix(a: [f32; 3], b: [f32; 3], p: f32) -> [f32; 3] { let p = p.clamp(0.0, 1.0); std::array::from_fn(|i| a[i] + (b[i] - a[i]) * p) }
/// egui's own see-through colors blend in linear light and come out brighter than the design, so fade them the way a web page does.
pub(crate) fn col(c: [f32; 3], a: f32) -> Color32 { let a = a.clamp(0.0, 1.0); let q = |v: f32| (v * a).round() as u8; Color32::from_rgba_premultiplied(q(c[0]), q(c[1]), q(c[2]), (a * 255.0).round() as u8) }

/// One eye. Distances are shares of the face, so 1.0 is its edge.
#[derive(Clone, Copy, Debug)]
pub struct Eye { pub at: Vec2, pub w: f32, pub h: f32, /// How far the outer top corner is lowered, 0 to 1.
    pub droop: f32, /// 1 is a smiling curve, -1 a sleeping one, 0 an open eye.
    pub curl: f32 }
impl Eye {
    fn blend(&mut self, o: Eye, p: f32) {
        let l = |a: f32, b: f32| a + (b - a) * p;
        *self = Eye { at: self.at + (o.at - self.at) * p, w: l(self.w, o.w), h: l(self.h, o.h), droop: l(self.droop, o.droop), curl: l(self.curl, o.curl) };
    }
}
/// The design sheet: every mood's eye. `side` is -1 for the left eye and 1 for the right.
pub fn eye(l: &Lens, side: f32) -> Eye {
    let c = |x: f32, y: f32| vec2(side * x, y); let d = l.ponder(); let open = 0.5 + 0.5 * side * d;
    let mut e = Eye { at: c(0.36, 0.0) + vec2(l.gaze.x * 0.2, l.gaze.y * 0.17), w: 0.17, h: 0.31, droop: 0.0, curl: 0.0 };
    e.blend(Eye { at: c(0.37, -0.02) + l.gaze * 0.12, w: 0.18, h: 0.34 + l.amp * 0.04, droop: 0.0, curl: 0.0 }, l.listen.at);
    e.blend(Eye { at: c(0.35, -0.2) + vec2(d * 0.14, -0.05 * open), w: 0.165 + 0.01 * open, h: 0.125 + 0.13 * open, droop: 0.0, curl: 0.0 }, l.think.at);
    e.blend(Eye { at: c(0.37, -0.03), w: 0.2, h: 0.31, droop: 0.0, curl: 1.0 }, l.happy.at);
    e.blend(Eye { at: c(0.35, 0.1) + l.gaze * 0.06, w: 0.185, h: 0.25, droop: 1.0, curl: 0.0 }, l.sad.at);
    e.blend(Eye { at: c(0.36, 0.1), w: 0.2, h: 0.31, droop: 0.0, curl: -1.0 }, l.nap.at);
    e
}
/// A shape with soft corners: the outline around four circles, given as centre and size.
pub fn soft_shape(corners: [(Vec2, f32); 4]) -> Vec<Vec2> {
    (0..72).map(|i| { let d = Vec2::angled(i as f32 / 72.0 * TAU); let (c, r) = corners.into_iter().max_by(|a, b| (a.0.dot(d) + a.1).total_cmp(&(b.0.dot(d) + b.1))).unwrap(); c + d * r }).collect()
}

/// Draws into `rect`, which is about 420 wide for every 380 of height. `small` is the version for the floating bar.
pub fn paint(p: &Painter, rect: Rect, l: &Lens, night: bool, small: bool) {
    let s = rect.height() / 380.0; let r = 165.0; let face = r * if small { 0.79 } else { 0.76 }; let (t, a) = (l.time, l.amp);
    let (nap, sad, happy) = (l.nap.at.clamp(0.0, 1.0), l.sad.at.clamp(0.0, 1.0), l.happy.at.clamp(0.0, 1.0));
    let think = l.think.at.clamp(0.0, 1.1); let listen = l.listen.at.clamp(0.0, 1.0);
    // The hop when a job is done: dip, jump, land, and one small bounce.
    let (mut lift, mut press) = (0.0, l.squash.at);
    if l.mode == Mode::Happy {
        let q = l.since; let arch = |from: f32, long: f32| if q > from && q < from + long { ((q - from) / long * PI).sin() } else { 0.0 };
        lift = arch(0.07, 0.36) * 25.0 + arch(0.45, 0.2) * 7.0; press += arch(0.0, 0.1) * 0.1 - arch(0.08, 0.2) * 0.07 + arch(0.4, 0.15) * 0.09;
    }
    let breathe = (t * if nap > 0.5 { 1.3 } else { 1.9 }).sin() * (0.006 + nap * 0.012);
    let shake = if l.mode == Mode::Stuck { (l.since * 30.0).sin() * (-l.since * 6.5).exp() * 13.0 } else { 0.0 };
    let (sx, sy) = (1.0 + press - breathe * 0.5, 1.0 - press + breathe);
    let turn = Vec2::angled(l.gaze.x * 0.05 * (1.0 - listen) + l.ponder() * 0.07 * think - 0.05 * sad + 0.09 * nap + listen * (t * 2.1).sin() * 0.03 + happy * (l.since * 14.0).sin() * (-l.since * 3.0).exp() * 0.09);
    let off = vec2(l.pull.x * 20.0 + shake, l.pull.y * 20.0 - lift + sad * 5.0 + nap * 5.0);
    let tf = |v: Vec2| -> Pos2 { let q = vec2(v.x * sx + v.y * l.pull.x * 0.16, v.y * sy + v.x * l.pull.y * 0.12); rect.center() + (vec2(q.x * turn.x - q.y * turn.y, q.x * turn.y + q.y * turn.x) + off) * s };
    let dot = |v: Vec2, rad: f32, c: Color32| { p.circle_filled(tf(v), rad * s, c); };
    let shape = |pts: Vec<Vec2>, c: Color32| { p.add(PathShape::convex_polygon(pts.into_iter().map(tf).collect(), c, PathStroke::NONE)); };
    // A soft patch of light that fades to nothing at its edge.
    let light = |at: Vec2, size: Vec2, c: [f32; 3], alpha: f32| {
        if alpha < 0.01 { return; }
        let mut m = Mesh::default(); m.colored_vertex(tf(at), col(c, alpha)); const N: u32 = 40; const FADE: [(f32, f32); 4] = [(0.3, 0.8), (0.55, 0.42), (0.8, 0.12), (1.0, 0.0)];
        for (j, (far, left)) in FADE.into_iter().enumerate() { for i in 0..N {
            m.colored_vertex(tf(at + Vec2::angled(i as f32 / N as f32 * TAU) * size * far), col(c, alpha * left)); let n = (i + 1) % N; let base = 1 + j as u32 * N;
            if j == 0 { m.add_triangle(0, 1 + i, 1 + n); } else { let b = base - N; m.add_triangle(b + i, b + n, base + i); m.add_triangle(b + n, base + n, base + i); }
        } }
        p.add(Shape::mesh(m));
    };
    let amber = (sad - 0.35) / 0.3; let warm = hex(if night { 0xFFB454 } else { 0xB25A00 }); let ring_color = mix(hex(if night { 0x67E4FF } else { 0x007A9E }), warm, amber);
    let glow = mix(hex(0x8DECFF), hex(0xFFBE69), amber); let skin = hex(if night { 0x0F394C } else { 0x0B3A4C });

    // Head: a ring, a small gap, then the glass face.
    let ring = r * 0.91; let pulse = if l.mode == Mode::Happy { (1.0 - l.since / 0.6).clamp(0.0, 1.0) } else { 0.0 };
    let width = if small { 13.5 } else { 7.5 } + pulse * 5.0; let strong = 0.78 + 0.22 * listen.max(happy) - 0.18 * think.min(1.0) - 0.36 * nap;
    let around = |rad: f32| (0..128).map(|i| Vec2::angled(i as f32 / 128.0 * TAU) * rad).collect::<Vec<_>>();
    p.add(PathShape::closed_line(around(ring).into_iter().map(tf).collect(), PathStroke::new(width * s, col(ring_color, strong))));
    for (ear, side) in l.ears.iter().zip([-1.0_f32, 1.0]) {
        let out = ear.at.clamp(0.0, 1.25); if out < 0.04 { continue; }
        // Ears pop out from behind the ring and swell with the voice.
        let thick = r * (if small { 0.105 } else { 0.075 } + a * 0.075) * out.min(1.0); let span = 0.27 + a * 0.13; let rad = ring + width * 0.5 + r * if small { 0.02 } else { 0.03 } * out + thick * (out - 0.5);
        let spot = |q: f32| Vec2::angled(if side > 0.0 { q } else { PI - q }) * rad; let c = col(ring_color, 1.0);
        p.add(PathShape::line((0..=16).map(|i| tf(spot((i as f32 / 8.0 - 1.0) * span))).collect(), PathStroke::new(thick * s, c)));
        for q in [-span, span] { dot(spot(q), thick * 0.5, c); }
    }
    shape(around(face), col(skin, 1.0));
    light(vec2(-face * 0.1, -face * 0.2), Vec2::splat(face * 0.88), hex(if night { 0x2A7C9A } else { 0x237A98 }), 0.6 * (1.0 - nap * 0.6));

    let shine = (1.0 - nap * 0.65) * if small { 0.0 } else { 0.42 }; let grow = if small { 1.13 } else { 1.0 };
    let paint_col = col(mix(glow, skin, nap * 0.3), 1.0);
    if !small { for side in [-1.0, 1.0] { light(vec2(side * 0.62, 0.24) * face, vec2(0.24, 0.17) * face, hex(0xFF8FA8), happy * 0.75); } }
    for side in [-1.0_f32, 1.0] {
        let e = eye(l, side); let at = e.at;
        // The face is a ball, so an eye near the edge turns away and gets narrower.
        let (round_x, round_y) = ((1.0 - (at.x * at.x).min(0.8)).powf(0.45), (1.0 - (at.y * at.y).min(0.8)).powf(0.45));
        let (c, k) = (at * face, face * grow); let curl = e.curl.clamp(-1.0, 1.0); let bend = curl.abs() * 2.0;
        let closed = 0.052 * k; let w = e.w * round_x * k * (1.0 + 0.25 * l.blink); let h = (e.h * round_y * k * (1.0 - l.blink) * (1.0 - bend).max(0.0)).max(closed);
        light(c, vec2(w + 0.2 * k, h + 0.2 * k), glow, shine);
        if bend < 1.0 {
            // An open eye is a pill. When sad, the outer top corner sinks and the bottom stays round.
            let round = w.min(h); let droop = e.droop.clamp(0.0, 1.0) * (1.0 - l.blink); let top = round * (1.0 - 0.45 * droop);
            let spot = |x: f32, y: f32, r: f32| (c + vec2(x * (w - r), y * (h - r)), r); let mut q = [spot(-1.0, -1.0, top), spot(1.0, -1.0, top), spot(1.0, 1.0, round), spot(-1.0, 1.0, round)];
            q[if side < 0.0 { 0 } else { 1 }].0.y += droop * h * 0.62;
            shape(soft_shape(q), paint_col);
        } else {
            // From a closed line, the eye bends up into a smile or down into sleep.
            let deep = (bend - 1.0) * curl.signum() * if curl > 0.0 { 0.23 } else { 0.13 } * k; let thick = closed * if curl > 0.0 { 1.15 } else { 0.95 };
            let pts: Vec<Vec2> = (0..=24).map(|i| { let q = i as f32 / 24.0 * PI; c + vec2(-q.cos() * w, deep * 0.42 - q.sin() * deep) }).collect();
            for v in [pts[0], pts[24]] { dot(v, thick, paint_col); }
            p.add(PathShape::line(pts.into_iter().map(tf).collect(), PathStroke::new(thick * 2.0 * s, paint_col)));
        }
    }
    // Three thinking dots, popping in one after another, then hopping in turn.
    if think > 0.05 { for i in 0..3 {
        let n = i as f32; let size = (think * 1.7 - n * 0.35 - happy.max(sad) * 1.6).clamp(0.0, 1.0); let up = (t * 5.2 - n * 0.95).sin().max(0.0);
        let v = vec2((n - 1.0) * if small { 0.32 } else { 0.27 } + l.ponder() * 0.05, 0.43 - up * 0.12) * face;
        dot(v, face * if small { 0.125 } else { 0.085 } * size * (0.86 + 0.14 * up), col(mix(mix(skin, glow, 0.74), glow, up), 1.0));
    } }
    // A little burst of round sparks when a job is done.
    if l.mode == Mode::Happy && l.since > 0.12 && l.since < 0.8 {
        let q = (l.since - 0.12) / 0.68; let far = 1.0 - (1.0 - q).powi(3);
        for i in 0..10 { let d = Vec2::angled((i as f32 + 0.5) / 10.0 * TAU); let v = d * r * (0.98 + far * if i % 2 == 0 { 0.3 } else { 0.2 });
            dot(v, if small { 11.0 } else { 7.5 } * (1.0 - q), col(if i % 2 == 0 { ring_color } else { hex(if night { 0xE9FBFF } else { 0x4E9DB8 }) }, 1.0)); }
    }
    for i in 0..if small { 1 } else { 2 } {
        let q = (t * 0.28 + i as f32 * 0.5).fract(); let at = rect.min + vec2(if small { 330.0 } else { 335.0 } + q * 26.0, if small { 74.0 } else { 78.0 } - q * 44.0) * s;
        let e = (if small { 46.0 } else { 24.0 } + q * 13.0) * s; let c = col(ring_color, (q * PI).sin() * nap); if nap < 0.05 { continue; }
        p.add(PathShape::line([(0.05, -0.5), (0.45, -0.5), (0.05, -0.05), (0.47, -0.05)].map(|(x, y)| at + vec2(x, y) * e).to_vec(), PathStroke::new(e * 0.13, c)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(l: &mut Lens, secs: f32, look: Vec2) { for _ in 0..(secs * 60.0) as usize { l.update(1.0 / 60.0, Motion::Lively, look, false); } }
    const ALL: [Mode; 5] = [Mode::Idle, Mode::Listening, Mode::Thinking, Mode::Happy, Mode::Stuck];
    #[test] fn dozes_when_quiet_and_wakes() { let mut l = Lens::new(); run(&mut l, 44.0, Vec2::ZERO); assert!(!l.dozing); run(&mut l, 3.0, Vec2::ZERO); assert!(l.dozing && l.nap.at > 0.9); l.wake(); run(&mut l, 1.5, Vec2::ZERO); assert!(!l.dozing && l.nap.at < 0.05); }
    #[test] fn never_dozes_while_listening() { let mut l = Lens::new(); l.set_mode(Mode::Listening, Motion::Lively); run(&mut l, 120.0, Vec2::ZERO); assert!(!l.dozing && l.nap.at < 0.01); }
    #[test] fn shows_he_is_listening_within_a_tenth_of_a_second() { let mut l = Lens::new(); l.set_mode(Mode::Listening, Motion::Lively); run(&mut l, 0.1, Vec2::ZERO); assert!(l.listen.at > 0.6 && l.ears[0].at > 0.3, "{l:?}"); }
    #[test] fn looks_where_asked() { let mut l = Lens::new(); run(&mut l, 1.0, vec2(0.9, 0.2)); assert!(l.gaze.x > 0.8 && eye(&l, 1.0).at.x > 0.5); }
    #[test] fn still_shows_every_mood_without_moving() { for m in ALL {
        let mut l = Lens::new(); l.set_mode(m, Motion::Still); l.update(0.016, Motion::Still, vec2(1.0, 1.0), false); let a = l.clone();
        for _ in 0..600 { l.update(0.016, Motion::Still, vec2(-1.0, 0.0), false); } assert_eq!(a, l);
    } }
    #[test] fn moods_settle_at_every_redraw_speed() { for fps in [15.0, 30.0, 60.0] { for m in ALL {
        let mut l = Lens::new(); l.pull = vec2(0.5, 0.5); l.set_mode(m, Motion::Lively); for _ in 0..(3.0 * fps) as usize { l.update(1.0 / fps, Motion::Lively, Vec2::ZERO, false); }
        let mut want = Lens::new(); want.mode = m; want.settle();
        for (a, b) in [(l.listen, want.listen), (l.think, want.think), (l.happy, want.happy), (l.sad, want.sad), (l.ears[1], want.ears[1])] { assert!((a.at - b.at).abs() < 0.02, "{m:?} at {fps}"); }
        assert!(l.pull.length() < 0.02 && l.squash.at.abs() < 0.01);
    } } }
    #[test] fn eyes_stay_on_the_face_even_when_interrupted() {
        let mut l = Lens::new(); for i in 0..4000 { if i % 7 == 0 { l.set_mode(ALL[(i / 7 * 3) % 5], Motion::Lively); } l.update(1.0 / 30.0, Motion::Lively, vec2(if i % 90 < 45 { 1.0 } else { -1.0 }, 1.0), false);
            for side in [-1.0, 1.0] { let e = eye(&l, side); assert!(e.at.x.abs() + e.w * 0.8 < 0.92 && e.at.y.abs() + e.h.min(0.4) < 0.75, "{e:?}"); assert!(e.w > 0.1 && e.h > 0.08); } }
    }
    #[test] fn faded_colors_match_the_design() { assert_eq!(col([100.0, 200.0, 40.0], 0.5).to_array(), [50, 100, 20, 128]); }
    #[test] fn soft_corners_stay_soft() { let q = soft_shape([vec2(-1.0, -2.0), vec2(1.0, -2.0), vec2(1.0, 2.0), vec2(-1.0, 2.0)].map(|v| (v, 0.5))); assert!(q.iter().all(|v| v.x.abs() <= 1.501 && v.y.abs() <= 2.501)); assert!(q.iter().all(|v| (v.x.abs() - 1.0).max(0.0).hypot((v.y.abs() - 2.0).max(0.0)) < 0.501)); }
}
