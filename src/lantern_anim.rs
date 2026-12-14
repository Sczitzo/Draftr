//! Pure-Rust voice indicator animations for the floating Lantern card and Settings live preview.

use eframe::egui::{self, pos2, vec2, Color32, Pos2, Rect, Stroke, StrokeKind};
use crate::lantern_style::LanternStyle;
use std::collections::VecDeque;
use std::f32::consts::{PI, TAU};

/// Color tokens used to render a voice indicator inside either the dark Lantern card or Settings.
#[derive(Clone, Copy, Debug)]
pub struct VoicePalette {
    pub tile_bg: Color32,
    pub well_bg: Color32,
    pub grid: Color32,
    pub border: Color32,
    pub accent: Color32,
    pub secondary: Color32,
}

impl VoicePalette {
    /// Harmonized dark palette matching `src/lantern.rs`'s warm-charcoal floating card.
    pub fn for_lantern() -> Self {
        Self {
            tile_bg: Color32::from_rgb(32, 29, 26),
            well_bg: Color32::from_rgb(22, 20, 18),
            grid: Color32::from_rgba_unmultiplied(164, 147, 128, 34),
            border: Color32::from_rgb(164, 147, 128),
            accent: Color32::from_rgb(220, 192, 154),
            secondary: Color32::from_rgb(241, 233, 221),
        }
    }

    /// Theme-adaptive palette for the Settings preview tile across all 18 light/dark themes.
    pub fn from_theme(p: &crate::theme::Palette) -> Self {
        let (tile_bg, well_bg) = if p.dark {
            (
                crate::theme::blend(p.bg, p.surface, 0.35),
                crate::theme::blend(p.nav, p.bg, 0.5),
            )
        } else {
            (
                crate::theme::blend(p.bg, p.surface2, 0.45),
                crate::theme::blend(p.surface2, p.bg, 0.35),
            )
        };
        let grid_alpha = if p.dark { 28 } else { 32 };
        Self {
            tile_bg,
            well_bg,
            grid: Color32::from_rgba_unmultiplied(p.line.r(), p.line.g(), p.line.b(), grid_alpha),
            border: p.line,
            accent: p.accent,
            secondary: p.fg,
        }
    }
}

#[derive(Clone, Debug)]
struct ChladniGrain {
    x: f32,
    y: f32,
    home_x: f32,
    home_y: f32,
}

/// Persistent animation state shared across Lantern frames or Settings preview.
#[derive(Clone, Debug)]
pub struct VoiceAnimState {
    prev_energy: f32,
    onset: f32,
    time_accum: f32,

    // Math/Science states
    lissa_phase: f32,
    lissa_mode_idx: usize,
    lissa_blend: f32,

    chladni_mode_idx: usize,
    chladni_grains: Vec<ChladniGrain>,

    spiro_d: f32,
    spiro_d_vel: f32,
    spiro_spin: f32,

    lorenz_x: f32,
    lorenz_y: f32,
    lorenz_z: f32,
    lorenz_spin: f32,
    lorenz_trail: VecDeque<[f32; 3]>,

    phyllo_pulse: f32,
    phyllo_vel: f32,
    phyllo_wave_phase: f32,

    fourier_phase: f32,
    fourier_trail: VecDeque<[f32; 2]>,

    prism_phase: f32,
    prism_bloom: f32,
    prism_vel: f32,
}

impl Default for VoiceAnimState {
    fn default() -> Self {
        let mut grains = Vec::with_capacity(144);
        for i in 0..144 {
            let a = i as f32 * 2.3999632;
            let r = ((i as f32 + 0.5) / 144.0).sqrt() * 0.88;
            let x = a.cos() * r;
            let y = a.sin() * r;
            grains.push(ChladniGrain {
                x,
                y,
                home_x: x,
                home_y: y,
            });
        }
        Self {
            prev_energy: 0.0,
            onset: 0.0,
            time_accum: 0.0,
            lissa_phase: 0.0,
            lissa_mode_idx: 0,
            lissa_blend: 0.0,
            chladni_mode_idx: 0,
            chladni_grains: grains,
            spiro_d: 6.5,
            spiro_d_vel: 0.0,
            spiro_spin: 0.0,
            lorenz_x: 0.1,
            lorenz_y: 0.0,
            lorenz_z: 20.0,
            lorenz_spin: 0.0,
            lorenz_trail: VecDeque::with_capacity(160),
            phyllo_pulse: 0.0,
            phyllo_vel: 0.0,
            phyllo_wave_phase: 0.0,
            fourier_phase: 0.0,
            fourier_trail: VecDeque::with_capacity(120),
            prism_phase: 0.0,
            prism_bloom: 0.25,
            prism_vel: 0.0,
        }
    }
}

impl VoiceAnimState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Advance the active animation by `dt` seconds.
    pub fn step(&mut self, style: LanternStyle, energy: f32, dt: f32, animated: bool) {
        let dt = if dt.is_finite() { dt.clamp(0.0, 0.05) } else { 0.0 };
        let energy = if energy.is_finite() { energy.clamp(0.0, 1.0) } else { 0.0 };
        self.time_accum += dt;

        let delta = energy - self.prev_energy;
        let is_onset = if delta > 0.032 && self.onset < 0.25 {
            self.onset = (delta * 14.0).min(1.0);
            true
        } else {
            self.onset = (self.onset - dt * 3.2).max(0.0);
            false
        };
        self.prev_energy = energy;

        if !animated {
            return;
        }

        match style {
            LanternStyle::Lissajous => {
                if energy > 0.04 {
                    self.lissa_phase += dt * (1.2 + energy * 3.0);
                    self.lissa_blend += dt * 0.25;
                    if self.lissa_blend >= 1.0 {
                        self.lissa_blend -= 1.0;
                        self.lissa_mode_idx = (self.lissa_mode_idx + 1) % 4;
                    }
                }
            }
            LanternStyle::Chladni => self.step_chladni(energy, dt, is_onset),
            LanternStyle::Spirograph => {
                let target_d = if energy > 0.04 { 7.5 + energy * 11.5 } else { 5.5 };
                step_spring(&mut self.spiro_d, &mut self.spiro_d_vel, target_d, 16.0, 0.72, dt);
                if energy > 0.04 {
                    self.spiro_spin += dt * (0.35 + energy * 1.15);
                }
            }
            LanternStyle::Lorenz => self.step_lorenz(energy, dt),
            LanternStyle::Phyllotaxis => {
                step_spring(&mut self.phyllo_pulse, &mut self.phyllo_vel, energy, 18.0, 0.72, dt);
                if energy > 0.04 {
                    self.phyllo_wave_phase += dt * (4.0 + energy * 7.5);
                }
            }
            LanternStyle::Fourier => self.step_fourier(energy, dt),
            LanternStyle::LiquidPrism => {
                let target_bloom = 0.22 + energy * 0.78;
                step_spring(&mut self.prism_bloom, &mut self.prism_vel, target_bloom, 15.0, 0.70, dt);
                self.prism_phase = (self.prism_phase + dt * (0.55 + energy * 2.15)) % TAU;
                if !self.prism_phase.is_finite() {
                    self.prism_phase = 0.0;
                }
                if !self.prism_bloom.is_finite() {
                    self.prism_bloom = 0.25;
                }
            }
            LanternStyle::ClassicRing => {}
        }
    }

    fn step_chladni(&mut self, energy: f32, dt: f32, is_onset: bool) {
        const MODES: [(f32, f32); 4] = [(2.0, 3.0), (3.0, 5.0), (2.0, 5.0), (3.0, 4.0)];
        if is_onset && energy > 0.45 {
            self.chladni_mode_idx = (self.chladni_mode_idx + 1) % MODES.len();
        }
        let (n, m) = MODES[self.chladni_mode_idx];
        let active = energy > 0.04;
        let relax = 1.0 - (-dt / 0.6).exp();
        for (i, g) in self.chladni_grains.iter_mut().enumerate() {
            if active {
                let eps = 0.025;
                let eval_f = |x: f32, y: f32| -> f32 {
                    ((n * PI * x).cos() * (m * PI * y).cos()
                        - (m * PI * x).cos() * (n * PI * y).cos())
                        .abs()
                };
                let f0 = eval_f(g.x, g.y);
                let gx = (eval_f(g.x + eps, g.y) - f0) / eps;
                let gy = (eval_f(g.x, g.y + eps) - f0) / eps;
                let step = dt * (0.45 + energy * 0.9);
                let jitter = self.onset * 0.04;
                g.x -= gx * step * 0.14 + (self.time_accum * 23.0 + i as f32).sin() * jitter * dt * 10.0;
                g.y -= gy * step * 0.14 + (self.time_accum * 27.0 + i as f32).cos() * jitter * dt * 10.0;
            } else {
                g.x += (g.home_x - g.x) * relax;
                g.y += (g.home_y - g.y) * relax;
            }
            if !g.x.is_finite() || !g.y.is_finite() {
                g.x = g.home_x;
                g.y = g.home_y;
            } else {
                let mag = g.x.hypot(g.y);
                if mag > 0.94 {
                    g.x = (g.x / mag) * 0.94;
                    g.y = (g.y / mag) * 0.94;
                }
            }
        }
    }

    fn step_lorenz(&mut self, energy: f32, dt: f32) {
        let rho = 24.0 + energy * 7.5;
        let sigma = 10.0_f32;
        let beta = 8.0 / 3.0_f32;
        let l_step = dt * (0.28 + energy * 0.95);
        let deriv = |x: f32, y: f32, z: f32| -> (f32, f32, f32) {
            (sigma * (y - x), x * (rho - z) - y, x * y - beta * z)
        };
        let (k1x, k1y, k1z) = deriv(self.lorenz_x, self.lorenz_y, self.lorenz_z);
        let mx = self.lorenz_x + k1x * l_step * 0.5;
        let my = self.lorenz_y + k1y * l_step * 0.5;
        let mz = self.lorenz_z + k1z * l_step * 0.5;
        let (k2x, k2y, k2z) = deriv(mx, my, mz);
        self.lorenz_x += k2x * l_step;
        self.lorenz_y += k2y * l_step;
        self.lorenz_z += k2z * l_step;

        if !self.lorenz_x.is_finite()
            || !self.lorenz_y.is_finite()
            || !self.lorenz_z.is_finite()
            || self.lorenz_x.abs() + self.lorenz_y.abs() + self.lorenz_z.abs() > 200.0
        {
            self.lorenz_x = 0.1;
            self.lorenz_y = 0.0;
            self.lorenz_z = 20.0;
            self.lorenz_trail.clear();
        } else {
            if self.lorenz_trail.len() >= 160 {
                self.lorenz_trail.pop_front();
            }
            self.lorenz_trail.push_back([self.lorenz_x, self.lorenz_y, self.lorenz_z]);
        }
        self.lorenz_spin += dt * (0.18 + energy * 0.45);
    }

    fn step_fourier(&mut self, energy: f32, dt: f32) {
        self.fourier_phase += dt * (1.1 + energy * 2.4);
        let harmonics = [
            (1.0_f32, 12.0 + energy * 4.5),
            (-2.0, 5.5 + energy * 4.2),
            (3.0, 3.5 + energy * 3.8),
            (-5.0, 2.0 + energy * 3.0),
            (7.0, 1.2 + self.onset * 2.4),
        ];
        let mut x = 0.0_f32;
        let mut y = 0.0_f32;
        for (freq, rad) in harmonics {
            x += (self.fourier_phase * freq).cos() * rad;
            y += (self.fourier_phase * freq).sin() * rad;
        }
        if x.is_finite() && y.is_finite() {
            if self.fourier_trail.len() >= 120 {
                self.fourier_trail.pop_front();
            }
            self.fourier_trail.push_back([x, y]);
        }
    }

    /// Paint the active voice indicator inside an `size × size` square centered at `center`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        painter: &egui::Painter,
        center: Pos2,
        size: f32,
        style: LanternStyle,
        energy: f32,
        t: f32,
        animated: bool,
        pal: &VoicePalette,
    ) {
        let energy = if energy.is_finite() { energy.clamp(0.0, 1.0) } else { 0.0 };
        let t = if t.is_finite() { t } else { 0.0 };
        let scale = (size / 84.0).max(0.25);
        match style {
            LanternStyle::Lissajous => {
                draw_lissajous(painter, center, scale, self, energy, t, animated, pal);
            }
            LanternStyle::Chladni => {
                draw_chladni(painter, center, scale, self, energy, animated, pal);
            }
            LanternStyle::Spirograph => {
                draw_spirograph(painter, center, scale, self, energy, t, animated, pal);
            }
            LanternStyle::Lorenz => {
                draw_lorenz(painter, center, scale, self, energy, animated, pal);
            }
            LanternStyle::Phyllotaxis => {
                draw_phyllotaxis(painter, center, scale, self, energy, t, animated, pal);
            }
            LanternStyle::Fourier => {
                draw_fourier(painter, center, scale, self, energy, animated, pal);
            }
            LanternStyle::LiquidPrism => {
                draw_liquid_prism(painter, center, scale, self, energy, t, animated, pal);
            }
            LanternStyle::ClassicRing => {
                draw_classic_ring(painter, center, scale, energy, t, animated, pal);
            }
        }
    }
}

fn with_alpha(c: Color32, a: f32) -> Color32 {
    let alpha = (a.clamp(0.0, 1.0) * f32::from(c.a())).round() as u8;
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
}

fn mix_color(a: Color32, b: Color32, t: f32) -> Color32 {
    crate::theme::blend(a, b, t.clamp(0.0, 1.0))
}

fn draw_badge_tile(painter: &egui::Painter, center: Pos2, scale: f32, pal: &VoicePalette, with_grid: bool) {
    let rect = Rect::from_center_size(center, vec2(80.0 * scale, 80.0 * scale));
    let rounding = 18.0 * scale;
    painter.rect_filled(rect, rounding, pal.tile_bg);

    if with_grid {
        let clipped = painter.with_clip_rect(rect);
        let step = 10.0 * scale;
        for i in 1..8 {
            let offset = i as f32 * step;
            let x = rect.left() + offset;
            let y = rect.top() + offset;
            clipped.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], Stroke::new(0.8 * scale, pal.grid));
            clipped.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], Stroke::new(0.8 * scale, pal.grid));
        }
    }
    painter.rect_stroke(rect, rounding, Stroke::new(1.0 * scale, with_alpha(pal.border, 0.45)), StrokeKind::Inside);
}

#[allow(clippy::too_many_arguments)]
fn draw_lissajous(
    painter: &egui::Painter,
    center: Pos2,
    scale: f32,
    anim: &VoiceAnimState,
    energy: f32,
    t: f32,
    animated: bool,
    pal: &VoicePalette,
) {
    draw_badge_tile(painter, center, scale, pal, true);
    let cross_stroke = Stroke::new(0.8 * scale, with_alpha(pal.border, 0.28));
    painter.line_segment(
        [pos2(center.x - 34.0 * scale, center.y), pos2(center.x + 34.0 * scale, center.y)],
        cross_stroke,
    );
    painter.line_segment(
        [pos2(center.x, center.y - 34.0 * scale), pos2(center.x, center.y + 34.0 * scale)],
        cross_stroke,
    );

    const RATIOS: [(f32, f32); 4] = [(3.0, 2.0), (4.0, 3.0), (5.0, 4.0), (2.0, 1.0)];
    let (a, b, delta, amp) = if animated {
        let ra = RATIOS[anim.lissa_mode_idx];
        let rb = RATIOS[(anim.lissa_mode_idx + 1) % RATIOS.len()];
        (
            ra.0 + (rb.0 - ra.0) * anim.lissa_blend,
            ra.1 + (rb.1 - ra.1) * anim.lissa_blend,
            anim.lissa_phase,
            (22.0 + energy * 7.5) * scale,
        )
    } else {
        (3.0, 2.0, 0.85, 25.0 * scale)
    };

    let steps = 120;
    let pts: Vec<Pos2> = (0..=steps)
        .map(|i| {
            let u = i as f32 / steps as f32 * TAU;
            pos2(
                center.x + (a * u + delta).sin() * amp,
                center.y + (b * u).sin() * amp,
            )
        })
        .collect();
    painter.add(egui::Shape::line(
        pts,
        Stroke::new(
            1.6 * scale,
            with_alpha(pal.accent, if animated { 0.34 + energy * 0.36 } else { 0.45 + energy * 0.55 }),
        ),
    ));

    if animated {
        let head_u = (t * (1.8 + energy * 2.6)) % TAU;
        let tail_len = 0.85_f32;
        let tail_steps = 24;
        for i in 0..tail_steps {
            let f1 = i as f32 / tail_steps as f32;
            let f2 = (i + 1) as f32 / tail_steps as f32;
            let u1 = head_u - tail_len * (1.0 - f1);
            let u2 = head_u - tail_len * (1.0 - f2);
            let p1 = pos2(center.x + (a * u1 + delta).sin() * amp, center.y + (b * u1).sin() * amp);
            let p2 = pos2(center.x + (a * u2 + delta).sin() * amp, center.y + (b * u2).sin() * amp);
            painter.line_segment(
                [p1, p2],
                Stroke::new((1.2 + f2 * 1.4) * scale, with_alpha(pal.secondary, f2 * (0.45 + energy * 0.55))),
            );
        }
        let head = pos2(
            center.x + (a * head_u + delta).sin() * amp,
            center.y + (b * head_u).sin() * amp,
        );
        painter.circle_filled(head, (2.3 + energy * 1.1) * scale, pal.secondary);
    }
}

fn draw_chladni(
    painter: &egui::Painter,
    center: Pos2,
    scale: f32,
    anim: &VoiceAnimState,
    energy: f32,
    animated: bool,
    pal: &VoicePalette,
) {
    let plate_r = 36.5 * scale;
    painter.circle_filled(center, plate_r, pal.well_bg);
    painter.circle_stroke(center, plate_r, Stroke::new(1.3 * scale, with_alpha(pal.border, 0.55)));

    const MODES: [(f32, f32); 4] = [(2.0, 3.0), (3.0, 5.0), (2.0, 5.0), (3.0, 4.0)];
    let (n, m) = MODES[anim.chladni_mode_idx];
    for g in &anim.chladni_grains {
        let (gx, gy) = if animated { (g.x, g.y) } else { (g.home_x, g.home_y) };
        let val = ((n * PI * gx).cos() * (m * PI * gy).cos()
            - (m * PI * gx).cos() * (n * PI * gy).cos())
            .abs();
        let on_node = (1.0 - val * 2.5).max(0.0);
        let alpha = if animated {
            0.28 + on_node * 0.72
        } else {
            0.25 + on_node * 0.55 * (0.4 + energy * 0.6)
        };
        let col = if on_node > 0.68 {
            mix_color(pal.accent, pal.secondary, (on_node - 0.68) / 0.32)
        } else {
            pal.accent
        };
        painter.circle_filled(
            pos2(center.x + gx * 31.0 * scale, center.y + gy * 31.0 * scale),
            (1.05 + on_node * 0.75) * scale,
            with_alpha(col, alpha),
        );
    }
}

fn draw_spirograph(
    painter: &egui::Painter,
    center: Pos2,
    scale: f32,
    anim: &VoiceAnimState,
    energy: f32,
    t: f32,
    animated: bool,
    pal: &VoicePalette,
) {
    draw_badge_tile(painter, center, scale, pal, true);
    let r_big = 21.0 * scale;
    let r_small = 6.0 * scale;
    let d = (if animated { anim.spiro_d } else { 11.5 }) * scale;
    let rot = if animated { anim.spiro_spin } else { 0.0 };
    let max_theta = PI * 4.0;
    let steps = 150;
    let ratio = (r_big - r_small) / r_small;

    let pts1: Vec<Pos2> = (0..=steps)
        .map(|i| {
            let th = i as f32 / steps as f32 * max_theta;
            let x = (r_big - r_small) * (th + rot).cos() + d * (ratio * th - rot).cos();
            let y = (r_big - r_small) * (th + rot).sin() - d * (ratio * th - rot).sin();
            pos2(center.x + x, center.y + y)
        })
        .collect();
    painter.add(egui::Shape::line(
        pts1,
        Stroke::new(
            1.5 * scale,
            with_alpha(pal.accent, if animated { 0.8 } else { 0.45 + energy * 0.55 }),
        ),
    ));

    if animated {
        let d2 = d * 0.72;
        let pts2: Vec<Pos2> = (0..=steps)
            .map(|i| {
                let th = i as f32 / steps as f32 * max_theta;
                let x = (r_big - r_small) * (th - rot * 0.6).cos() + d2 * (ratio * th + rot).cos();
                let y = (r_big - r_small) * (th - rot * 0.6).sin() - d2 * (ratio * th + rot).sin();
                pos2(center.x + x, center.y + y)
            })
            .collect();
        painter.add(egui::Shape::line(
            pts2,
            Stroke::new(1.1 * scale, with_alpha(pal.secondary, 0.25 + energy * 0.55)),
        ));

        let head_t = t * (2.6 + energy * 3.8);
        let hx = (r_big - r_small) * (head_t + rot).cos() + d * (ratio * head_t - rot).cos();
        let hy = (r_big - r_small) * (head_t + rot).sin() - d * (ratio * head_t - rot).sin();
        painter.circle_filled(
            pos2(center.x + hx, center.y + hy),
            (2.2 + energy * 0.9) * scale,
            pal.secondary,
        );
    }
}

fn draw_lorenz(
    painter: &egui::Painter,
    center: Pos2,
    scale: f32,
    anim: &VoiceAnimState,
    energy: f32,
    animated: bool,
    pal: &VoicePalette,
) {
    let plate_r = 36.5 * scale;
    painter.circle_filled(center, plate_r, pal.well_bg);
    painter.circle_stroke(center, plate_r, Stroke::new(1.2 * scale, with_alpha(pal.border, 0.48)));
    let clipped = painter.with_clip_rect(Rect::from_center_size(center, vec2(72.0 * scale, 72.0 * scale)));

    if !animated {
        let pts: Vec<Pos2> = (0..=80)
            .map(|i| {
                let u = i as f32 / 80.0 * TAU;
                pos2(center.x + 24.0 * scale * u.sin(), center.y + 14.0 * scale * (2.0 * u).sin())
            })
            .collect();
        clipped.add(egui::Shape::line(
            pts,
            Stroke::new(1.8 * scale, with_alpha(pal.accent, 0.4 + energy * 0.6)),
        ));
        return;
    }

    let c_spin = anim.lorenz_spin.cos();
    let s_spin = anim.lorenz_spin.sin();
    let len = anim.lorenz_trail.len();
    if len < 2 {
        return;
    }
    let proj = |p: [f32; 3]| -> Pos2 {
        let x = (p[0] * c_spin - p[1] * s_spin) * 1.12 * scale;
        let y = -(p[2] - 25.0) * 1.12 * scale;
        pos2(center.x + x, center.y + y)
    };
    for i in 1..len {
        let f = i as f32 / len as f32;
        let col = if f > 0.8 {
            mix_color(pal.accent, pal.secondary, (f - 0.8) / 0.2)
        } else {
            pal.accent
        };
        clipped.line_segment(
            [proj(anim.lorenz_trail[i - 1]), proj(anim.lorenz_trail[i])],
            Stroke::new((0.8 + f * 1.4) * scale, with_alpha(col, f * (0.4 + energy * 0.55))),
        );
    }
    if let Some(&last) = anim.lorenz_trail.back() {
        clipped.circle_filled(proj(last), (2.2 + energy * 1.1) * scale, pal.secondary);
    }
}

fn draw_phyllotaxis(
    painter: &egui::Painter,
    center: Pos2,
    scale: f32,
    anim: &VoiceAnimState,
    energy: f32,
    t: f32,
    animated: bool,
    pal: &VoicePalette,
) {
    draw_badge_tile(painter, center, scale, pal, true);
    let n = 108_usize;
    let golden_angle = 2.3999632 + if animated { (t * 1.6).sin() * energy * 0.008 } else { 0.0 };
    let max_r = (if animated { 23.5 + anim.phyllo_pulse * 8.0 } else { 27.5 }) * scale;

    for i in 0..n {
        let frac = i as f32 / n as f32;
        let theta = i as f32 * golden_angle;
        let base_r = frac.sqrt() * max_r;
        let wave = if animated {
            (frac * 9.0 - anim.phyllo_wave_phase).sin().max(0.0) * energy
        } else {
            0.0
        };
        let r = base_r + wave * 2.2 * scale;
        let dot_pos = pos2(center.x + theta.cos() * r, center.y + theta.sin() * r);
        let dot_r = (0.95 + (1.0 - frac * 0.45) * 0.85 + wave * 0.85) * scale;
        let col = if wave > 0.35 {
            mix_color(pal.accent, pal.secondary, (wave - 0.35) / 0.65)
        } else {
            pal.accent
        };
        let alpha = if animated {
            0.35 + (1.0 - frac) * 0.35 + wave * 0.3
        } else {
            0.35 + (1.0 - frac) * 0.4 + energy * 0.25
        };
        painter.circle_filled(dot_pos, dot_r, with_alpha(col, alpha));
    }
}

fn draw_fourier(
    painter: &egui::Painter,
    center: Pos2,
    scale: f32,
    anim: &VoiceAnimState,
    energy: f32,
    animated: bool,
    pal: &VoicePalette,
) {
    draw_badge_tile(painter, center, scale, pal, true);
    let clipped = painter.with_clip_rect(Rect::from_center_size(center, vec2(78.0 * scale, 78.0 * scale)));
    if !animated {
        for rr in [11.0_f32, 19.0, 27.0] {
            clipped.circle_stroke(
                center,
                rr * scale,
                Stroke::new(1.2 * scale, with_alpha(pal.accent, 0.35 + energy * 0.5)),
            );
        }
        clipped.circle_filled(center, (3.5 + energy * 2.5) * scale, pal.secondary);
        return;
    }

    let len = anim.fourier_trail.len();
    for i in 1..len {
        let f = i as f32 / len as f32;
        let p0 = pos2(
            center.x + anim.fourier_trail[i - 1][0] * scale,
            center.y + anim.fourier_trail[i - 1][1] * scale,
        );
        let p1 = pos2(
            center.x + anim.fourier_trail[i][0] * scale,
            center.y + anim.fourier_trail[i][1] * scale,
        );
        let col = if f > 0.75 { pal.secondary } else { pal.accent };
        clipped.line_segment([p0, p1], Stroke::new((1.0 + f * 1.1) * scale, with_alpha(col, f * 0.85)));
    }

    let harmonics = [
        (1.0_f32, 12.0 + energy * 4.5),
        (-2.0, 5.5 + energy * 4.2),
        (3.0, 3.5 + energy * 3.8),
        (-5.0, 2.0 + energy * 3.0),
        (7.0, 1.2 + anim.onset * 2.4),
    ];
    let mut x = 0.0_f32;
    let mut y = 0.0_f32;
    for (freq, rad) in harmonics {
        let nx = x + (anim.fourier_phase * freq).cos() * rad;
        let ny = y + (anim.fourier_phase * freq).sin() * rad;
        let c_pos = pos2(center.x + x * scale, center.y + y * scale);
        let n_pos = pos2(center.x + nx * scale, center.y + ny * scale);
        clipped.circle_stroke(c_pos, rad * scale, Stroke::new(0.8 * scale, with_alpha(pal.border, 0.38)));
        clipped.line_segment([c_pos, n_pos], Stroke::new(1.1 * scale, with_alpha(pal.accent, 0.75)));
        x = nx;
        y = ny;
    }
    clipped.circle_filled(
        pos2(center.x + x * scale, center.y + y * scale),
        2.3 * scale,
        pal.secondary,
    );
}

fn draw_classic_ring(
    painter: &egui::Painter,
    center: Pos2,
    scale: f32,
    energy: f32,
    t: f32,
    animated: bool,
    pal: &VoicePalette,
) {
    if !animated {
        painter.circle_stroke(
            center,
            31.0 * scale,
            Stroke::new(1.8 * scale, with_alpha(pal.accent, 0.45 + energy * 0.55)),
        );
        for (i, size) in [6.0_f32, 11.0, 15.0, 11.0, 6.0].into_iter().enumerate() {
            let x = center.x + (-14.0 + i as f32 * 7.0) * scale;
            let h = (8.0 + energy * size * 0.4) * scale;
            painter.rect_filled(
                Rect::from_center_size(pos2(x, center.y), vec2(4.0 * scale, h)),
                2.0 * scale,
                with_alpha(pal.accent, 0.55 + energy * 0.45),
            );
        }
        return;
    }

    let points: Vec<Pos2> = (0..=48)
        .map(|step| {
            let angle = step as f32 / 48.0 * TAU;
            let wobble = energy
                * 0.75
                * (2.3 * (3.0 * angle + t * 4.4).sin() + 1.1 * (5.0 * angle - t * 3.2).sin());
            let radius = (31.0 + energy * 1.3 + wobble) * scale;
            center + vec2(angle.cos(), angle.sin()) * radius
        })
        .collect();
    painter.add(egui::Shape::line(points, Stroke::new(1.8 * scale, pal.accent)));
    for (i, size) in [6.0_f32, 11.0, 15.0, 11.0, 6.0].into_iter().enumerate() {
        let x = center.x + (-14.0 + i as f32 * 7.0) * scale;
        let half = 2.0 + energy * size * (0.85 + 0.15 * (t * 12.0 - i as f32 * 0.8).sin());
        painter.rect_filled(
            Rect::from_center_size(pos2(x, center.y), vec2(4.0 * scale, (2.0 * half + 4.0) * scale)),
            2.0 * scale,
            pal.accent,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_liquid_prism(
    painter: &egui::Painter,
    center: Pos2,
    scale: f32,
    state: &VoiceAnimState,
    energy: f32,
    t: f32,
    animated: bool,
    pal: &VoicePalette,
) {
    draw_badge_tile(painter, center, scale, pal, false);
    let well_r = 35.0 * scale;
    let is_hc = pal.tile_bg.r() <= 12
        && pal.tile_bg.g() <= 12
        && pal.tile_bg.b() <= 16
        && pal.secondary == Color32::WHITE;
    let well_fill = if is_hc {
        pal.well_bg
    } else {
        Color32::from_rgb(10, 6, 24)
    };
    painter.circle_filled(center, well_r, well_fill);

    let phase = if animated { state.prism_phase + t * 0.35 } else { 0.65 };
    let bloom = if animated {
        state.prism_bloom.clamp(0.15, 1.0)
    } else {
        0.55 + energy * 0.35
    };

    // Subtle botanical-psychedelic spore-gold, lichen, coral & twilight spectrum (or monochrome HC)
    let spectrum = if is_hc {
        [pal.accent, pal.secondary, pal.accent, pal.secondary]
    } else {
        [
            Color32::from_rgb(226, 164, 76), // Warm spore gold
            Color32::from_rgb(91, 217, 164), // Bioluminescent lichen
            Color32::from_rgb(240, 125, 120), // Amanita coral
            Color32::from_rgb(168, 148, 224), // Twilight iris
        ]
    };

    // Soft concentric botanical-aura rings inside the well
    for (idx, &frac) in [0.92_f32, 0.68, 0.44].iter().enumerate() {
        let col = spectrum[(idx + 3) % spectrum.len()];
        painter.circle_filled(
            center,
            well_r * frac * (0.86 + bloom * 0.14),
            with_alpha(col, if is_hc { 0.10 } else { 0.08 + idx as f32 * 0.025 }),
        );
    }

    // Three counter-rotating 6-fold sacred-geometry fractal mandalas
    const STEPS: usize = 96;
    for layer in 0..3 {
        let dir = if layer % 2 == 0 { 1.0_f32 } else { -1.0_f32 };
        let l_phase = phase * (0.8 + layer as f32 * 0.35) * dir + layer as f32 * 0.52;
        let base_r = well_r * (0.86 - layer as f32 * 0.18) * (0.76 + bloom * 0.24);
        let petals = if layer == 1 { 6.0_f32 } else { 3.0_f32 * (layer as f32 + 1.0) };
        let col_a = spectrum[layer % spectrum.len()];
        let col_b = spectrum[(layer + 1) % spectrum.len()];
        let stroke_col = mix_color(col_a, col_b, 0.5 + 0.5 * (phase + layer as f32).sin());

        let mut pts = Vec::with_capacity(STEPS + 1);
        for i in 0..=STEPS {
            let theta = (i as f32 / STEPS as f32) * TAU;
            let wave = 0.66
                + 0.24 * (petals * theta + l_phase).cos()
                + 0.10 * (12.0 * theta - l_phase * 1.4).sin() * (0.5 + energy * 0.5);
            let r = (base_r * wave).clamp(2.0 * scale, well_r - 1.5 * scale);
            pts.push(center + vec2(theta.cos(), theta.sin()) * r);
        }
        // Subtle glow under-stroke + crisp luminous filament
        painter.add(egui::Shape::line(
            pts.clone(),
            Stroke::new(2.8 * scale, with_alpha(stroke_col, 0.20)),
        ));
        painter.add(egui::Shape::line(
            pts,
            Stroke::new(1.35 * scale, with_alpha(stroke_col, 0.90)),
        ));
    }

    // 12 orbiting spore-light motes expanding on speech peaks
    for i in 0..12 {
        let a = (i as f32 / 12.0) * TAU + phase * 0.65;
        let orbit = well_r * (0.48 + 0.34 * ((a * 3.0 - phase * 1.7).sin() * 0.5 + 0.5)) * (0.78 + bloom * 0.22);
        let p = center + vec2(a.cos(), a.sin()) * orbit.min(well_r - 3.0 * scale);
        let col = spectrum[i % spectrum.len()];
        let dot_r = (1.45 + energy * 1.25 + (i % 2) as f32 * 0.4) * scale;
        painter.circle_filled(p, dot_r * 1.85, with_alpha(col, 0.20));
        painter.circle_filled(p, dot_r, col);
    }

    // Radiant mind's-eye core jewel (vesica arc + iris ring + luminous pupil)
    let core_col = mix_color(spectrum[0], spectrum[1], 0.5 + 0.5 * (phase * 1.5).sin());
    let core_center = if is_hc { pal.secondary } else { Color32::from_rgb(245, 240, 228) };
    let eye_r = (5.8 + energy * 2.2) * scale;
    painter.circle_filled(center, eye_r, with_alpha(core_col, 0.30));
    painter.circle_stroke(center, eye_r * 0.85, Stroke::new(1.0 * scale, with_alpha(core_col, 0.85)));
    painter.circle_filled(center, (2.7 + energy * 1.1) * scale, core_center);
    painter.circle_stroke(center, well_r, Stroke::new(1.15 * scale, with_alpha(spectrum[0], 0.58)));
}

/// Analytical damped harmonic oscillator (Ryan Juckett's formulation).
/// Unconditionally stable for any frame delta.
pub(crate) fn step_spring_with_snap(
    pos: &mut f32,
    vel: &mut f32,
    target: f32,
    omega: f32,
    zeta: f32,
    dt: f32,
    pos_eps: f32,
    vel_eps: f32,
) {
    let dt = dt.clamp(0.0, 0.05);
    if dt <= 0.0 {
        return;
    }
    let zeta = zeta.clamp(0.2, 1.0);
    let x0 = *pos - target;
    let v0 = *vel;
    let decay = (-zeta * omega * dt).exp();
    if zeta < 1.0 {
        let wd = omega * (1.0 - zeta * zeta).sqrt();
        let sin = (wd * dt).sin();
        let cos = (wd * dt).cos();
        let c2 = (v0 + zeta * omega * x0) / wd;
        let x = decay * (x0 * cos + c2 * sin);
        let v = decay * ((c2 * wd - zeta * omega * x0) * cos - (x0 * wd + zeta * omega * c2) * sin);
        *pos = target + x;
        *vel = v;
    } else {
        let c2 = v0 + omega * x0;
        let x = decay * (x0 + c2 * dt);
        let v = decay * (v0 - omega * c2 * dt);
        *pos = target + x;
        *vel = v;
    }
    if (*pos - target).abs() < pos_eps && vel.abs() < vel_eps {
        *pos = target;
        *vel = 0.0;
    }
}

fn step_spring(pos: &mut f32, vel: &mut f32, target: f32, omega: f32, zeta: f32, dt: f32) {
    step_spring_with_snap(pos, vel, target, omega, zeta, dt, 0.0005, 0.005);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemeId;

    fn relative_luminance(c: Color32) -> f64 {
        fn lin(v: u8) -> f64 {
            let s = f64::from(v) / 255.0;
            if s <= 0.03928 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
        }
        0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
    }

    fn contrast_ratio(a: Color32, b: Color32) -> f64 {
        let l1 = relative_luminance(a);
        let l2 = relative_luminance(b);
        let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn classic_ring_is_default_and_saved_styles_round_trip() {
        assert_eq!(LanternStyle::default(), LanternStyle::ClassicRing);
        assert_eq!(LanternStyle::ALL[0], LanternStyle::ClassicRing);
        for style in LanternStyle::ALL {
            assert_eq!(LanternStyle::from_id(style.id()), Some(style));
            assert_eq!(LanternStyle::from_id(style.label()), Some(style));
            assert!(!style.label().is_empty());
            assert!(!style.description().is_empty());
            assert!(style.label().is_ascii());
        }
        for old in ["word_plotter", "letter_plotter", "cad_plotter"] {
            assert_eq!(LanternStyle::from_id(old), None);
            let migrated = serde_json::from_value::<LanternStyle>(serde_json::json!(old)).unwrap();
            assert_eq!(migrated, LanternStyle::ClassicRing);
            assert_eq!(serde_json::to_value(migrated).unwrap(), "classic_ring");
        }
        assert_eq!(LanternStyle::from_id("unknown"), None);
    }

    #[test]
    fn lorenz_and_chladni_stay_finite_under_extreme_inputs() {
        let mut anim = VoiceAnimState::default();
        for i in 0..500 {
            let energy = if i % 50 == 0 {
                f32::NAN
            } else if i % 37 == 0 {
                9.0
            } else {
                0.75
            };
            anim.step(LanternStyle::Lorenz, energy, 0.03, true);
            anim.step(LanternStyle::Chladni, energy, 0.03, true);
            assert!(anim.lorenz_x.is_finite() && anim.lorenz_y.is_finite() && anim.lorenz_z.is_finite());
            for g in &anim.chladni_grains {
                assert!(g.x.is_finite() && g.y.is_finite() && g.x.hypot(g.y) <= 0.95);
            }
        }
    }

    #[test]
    fn liquid_prism_round_trips_and_stays_finite_under_extreme_inputs() {
        assert_eq!(LanternStyle::from_id("liquid_prism"), Some(LanternStyle::LiquidPrism));
        let mut anim = VoiceAnimState::default();
        for i in 0..500 {
            let energy = match i % 40 {
                0 => f32::NAN,
                1 => f32::INFINITY,
                2 => 9.0,
                3 => 0.0,
                _ => 0.75,
            };
            anim.step(LanternStyle::LiquidPrism, energy, 0.03, true);
            assert!(anim.prism_phase.is_finite() && anim.prism_bloom.is_finite() && anim.prism_vel.is_finite());
        }
    }

    #[test]
    fn offscreen_render_all_styles_and_theme_contrast() {
        for theme in ThemeId::ALL {
            let p = theme.palette();
            let vp = VoicePalette::from_theme(&p);
            let name = theme.label();
            let sec_tile = contrast_ratio(vp.secondary, vp.tile_bg);
            let sec_well = contrast_ratio(vp.secondary, vp.well_bg);
            let acc_tile = contrast_ratio(vp.accent, vp.tile_bg);
            assert!(sec_tile >= 4.5, "{name}: secondary vs tile_bg = {sec_tile:.2}");
            assert!(sec_well >= 4.5, "{name}: secondary vs well_bg = {sec_well:.2}");
            assert!(acc_tile >= 3.0, "{name}: accent vs tile_bg = {acc_tile:.2}");
        }

        let ctx = egui::Context::default();
        for style in LanternStyle::ALL {
            for animated in [true, false] {
                let mut anim = VoiceAnimState::default();
                for step in 0..8 {
                    anim.step(style, 0.65, 0.04, animated);
                    let _ = ctx.run(
                        egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(120.0, 120.0))),
                            ..Default::default()
                        },
                        |ctx| {
                            egui::CentralPanel::default().show(ctx, |ui| {
                                anim.draw(
                                    ui.painter(),
                                    pos2(60.0, 60.0),
                                    84.0,
                                    style,
                                    0.65,
                                    step as f32 * 0.04,
                                    animated,
                                    &VoicePalette::for_lantern(),
                                );
                            });
                        },
                    );
                }
            }
        }
    }
}
