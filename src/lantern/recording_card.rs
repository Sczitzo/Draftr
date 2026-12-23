use super::{
    egui, pos2, vec2, Align2, Avoidance, Card, Color32, FontId, LanternPalette, Pos2, Rect, State,
    Stroke, Vec2,
};

const WIDTH: f32 = 252.0;
const HEADER: f32 = 64.0;
const CARD_HEIGHT: f32 = 112.0;
const RICH_SETTINGS_HEADER: f32 = 108.0;
const RICH_CARD_HEIGHT: f32 = 156.0;
pub const RECORDING_CARD_WIDTH: f32 = WIDTH;
pub const RECORDING_CARD_HEIGHT: f32 = CARD_HEIGHT;
const ACTION_SIZE: Vec2 = vec2(72.0, 34.0);

fn finish_rect(card: Rect) -> Rect {
    Rect::from_center_size(card.right_top() + vec2(-47.0, HEADER / 2.0), ACTION_SIZE)
}

#[derive(Default)]
pub(super) struct RecordingCard {
    monitor: Option<(Rect, f32)>,
    motion: Avoidance,
    pub(super) settings_open: bool,
    pub(super) motion_enabled: bool,
    pub(super) start_drag: Option<Vec2>,
    drag_offset: Option<Vec2>,
    /// Where a redesign's bar holds still for the mouse. `None` uses Original's own buttons.
    pub(super) still_zones: Option<[Rect; 2]>,
}

impl RecordingCard {
    #[allow(dead_code)]
    pub(super) fn size(&self, work: Vec2) -> Vec2 {
        self.size_for(work, false)
    }

    pub(super) fn size_for(&self, work: Vec2, rich_gear: bool) -> Vec2 {
        let h = if rich_gear && self.settings_open {
            RICH_CARD_HEIGHT
        } else {
            CARD_HEIGHT
        };
        vec2(WIDTH.min(work.x.max(1.0)), h.min(work.y.max(1.0)))
    }

    fn pin(&mut self, at: Pos2) {
        self.motion = Avoidance {
            pos: Some(at),
            custom_home: Some(at),
            ..Default::default()
        };
    }

    pub(super) fn set_dodge(&mut self, enabled: bool) {
        if self.motion_enabled != enabled {
            self.motion_enabled = enabled;
            if let Some(pos) = self.motion.pos {
                self.pin(pos);
            }
        }
    }

    pub(super) fn place(
        &mut self,
        work: Rect,
        size: Vec2,
        scale: f32,
        cursor: Option<Pos2>,
        t: f64,
        animated: bool,
        pointer_down: bool,
    ) -> Pos2 {
        if self.monitor != Some((work, scale)) {
            self.monitor = Some((work, scale));
            self.motion = Avoidance::default();
            self.drag_offset = None;
            self.start_drag = None;
        }
        let max = pos2(
            (work.right() - size.x).max(work.left()),
            (work.bottom() - size.y).max(work.top()),
        );
        let clamp = |p: Pos2| p.clamp(work.min, max);
        let origin = clamp(self.motion.pos.unwrap_or_else(|| {
            if self.motion_enabled {
                super::dock_origin(super::DockSlot::Home, work, size)
            } else {
                pos2(max.x - 112.0, max.y - 112.0)
            }
        }));
        if !pointer_down {
            self.drag_offset = None;
        }
        if let Some(offset) = self.start_drag.take().filter(|_| pointer_down) {
            self.drag_offset = Some(offset);
        }
        if let Some(offset) = self.drag_offset {
            let dragged = cursor.map_or(origin, |p| clamp(p - offset));
            self.pin(dragged);
            return dragged;
        }
        // Keep the header action and footer targets still while aiming.
        let zones = self.still_zones.unwrap_or_else(|| {
            [
                Rect::from_min_size(pos2(0.0, HEADER), vec2(size.x, size.y - HEADER)),
                finish_rect(Rect::from_min_size(Pos2::ZERO, size)),
            ]
        });
        if !self.motion_enabled
            || !animated
            || self.settings_open
            || cursor.is_some_and(|p| zones.iter().any(|z| z.expand(6.0).contains(p - origin.to_vec2())))
        {
            self.motion.pos = Some(origin);
            self.motion.pressure = 0.0;
            self.motion.last_cursor = cursor;
            self.motion.last_t = Some(t);
            self.motion.dent_depth = 0.0;
            self.motion.dent_vel = 0.0;
            return origin;
        }
        self.motion.step_interactive(
            work,
            size,
            scale,
            cursor,
            true,
            false,
            t,
            animated,
            pointer_down,
        )
    }
}

impl State {
    #[allow(dead_code)]
    pub fn reset_preview_position(&mut self) {
        if let Some(preview) = &mut self.recording_card {
            preview.motion = Avoidance::default();
            preview.start_drag = None;
            preview.drag_offset = None;
        } else {
            self.clear();
        }
    }

    pub fn card_settings_open(&self) -> bool {
        self.recording_card
            .as_ref()
            .is_some_and(|preview| preview.settings_open)
    }

    pub fn toggle_card_settings(&mut self) {
        if let Some(preview) = &mut self.recording_card {
            preview.settings_open = !preview.settings_open;
        }
    }

    pub(super) fn draw_recording_card(
        &mut self,
        ctx: &egui::Context,
        card: &Card<'_>,
        t: f64,
    ) -> super::Action {
        self.draw_recording_card_inner(ctx, card, t, false)
    }

    pub fn draw_recording_card_demo(
        &mut self,
        ctx: &egui::Context,
        card: &Card<'_>,
        t: f64,
    ) -> super::Action {
        self.draw_recording_card_inner(ctx, card, t, true)
    }

    #[cfg(test)]
    pub fn draw_recording_card_embedded(
        &mut self,
        ui: &mut egui::Ui,
        card: &Card<'_>,
        t: f64,
    ) -> super::Action {
        self.set_recording_card(true);
        let h = if self.rich_gear && self.card_settings_open() {
            RICH_CARD_HEIGHT
        } else {
            CARD_HEIGHT
        };
        let (rect, _) = ui.allocate_exact_size(vec2(WIDTH, h), egui::Sense::hover());
        let ctx = ui.ctx().clone();
        self.draw_recording_card_in_rect(&ctx, ui, rect, card, t, true)
    }

    fn draw_recording_card_inner(
        &mut self,
        ctx: &egui::Context,
        card: &Card<'_>,
        t: f64,
        demo: bool,
    ) -> super::Action {
        let mut action = super::Action::None;
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let full = ui.max_rect();
                let painter = ui.painter().clone();
                let rect = if demo && self.bar_look.is_none() {
                    if let Some(tp) = self.theme_palette.filter(|p| p.textured && !self.high_contrast) {
                        painter.rect_filled(full, 0.0, tp.bg);
                        crate::ui::widgets::paint_canvas_grid(&painter, full, &tp);
                        let card_rect = full.shrink2(vec2(32.0, 32.0));
                        painter.extend(crate::ui::widgets::dual_card_shadows(
                            &tp,
                            card_rect,
                            egui::CornerRadius::same(super::CARD_RADIUS as u8),
                        ));
                        card_rect
                    } else {
                        full.shrink(1.0)
                    }
                } else {
                    full.shrink(1.0)
                };
                action = self.draw_recording_card_in_rect(ctx, ui, rect, card, t, demo);
            });
        action
    }

    fn draw_recording_card_in_rect(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        rect: Rect,
        card: &Card<'_>,
        t: f64,
        demo: bool,
    ) -> super::Action {
        if self.bar_look.is_some() {
            return self.draw_companion_bar(ctx, ui, rect, card, demo);
        }
        let preview = self.recording_card.as_mut().expect("recording card state");
        let pal = LanternPalette::resolve(self.theme_palette, self.high_contrast);
        let mut voice = pal.voice_palette(self.theme_palette, self.high_contrast);
        if !self.high_contrast {
            voice.accent = self
                .theme_palette
                .map_or(Color32::from_rgb(252, 127, 126), |theme| theme.rec);
        }
        let mut action = super::Action::None;
        let painter = ui.painter().clone();
        let dent = if demo { None } else { preview.motion.active_dent(rect) };
        super::draw_card_surface(&painter, rect, dent, &pal);
        if dent.is_none() && !self.high_contrast {
            if let Some(tp) = self.theme_palette {
                if tp.motif == crate::theme::CanvasMotif::LiquidLightShow {
                    crate::ui::widgets::paint_prism_lantern_accent(&painter, rect);
                } else if tp.tactile_3d {
                    crate::ui::widgets::paint_tactile_lantern_craft(&painter, rect, &tp);
                }
            }
        }
        let rich_open = self.rich_gear && preview.settings_open;
        let header_h = if rich_open { RICH_SETTINGS_HEADER } else { HEADER };
        let header_center = rect.left_top() + vec2(rect.width() * 0.5, HEADER / 2.0);
        let footer_center = rect.left_top() + vec2(rect.width() * 0.5, header_h + 24.0);
        let dictation = (demo || !self.demo_mode)
            && !matches!(card.status, "Screen Assistant" | "Command Mode");
        if preview.settings_open {
            painter.text(
                pos2(rect.left() + 16.0, rect.top() + 16.0),
                Align2::LEFT_CENTER,
                "Lantern settings",
                FontId::proportional(13.5),
                pal.text,
            );
            if rich_open {
                let mut dodge = preview.motion_enabled;
                let mut quiet = self.quiet_mode;
                let mut sounds = self.sounds;
                let pad_x = 14.0;
                let gap = 6.0;
                let pill_w = ((rect.width() - pad_x * 2.0 - gap * 2.0) / 3.0).floor();
                let pill_y = rect.top() + 30.0;
                let pills = [
                    ("Dodge", dodge, 0u8),
                    ("Quiet", quiet, 1u8),
                    ("Sounds", sounds, 2u8),
                ];
                for (idx, (lbl, on, kind)) in pills.into_iter().enumerate() {
                    let r = Rect::from_min_size(
                        pos2(rect.left() + pad_x + idx as f32 * (pill_w + gap), pill_y),
                        vec2(pill_w, 28.0),
                    );
                    let resp = ui
                        .interact(r, ui.id().with(("lantern-rich-pill", kind)), egui::Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    resp.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::Checkbox,
                            true,
                            format!("{lbl}: {}", if on { "On" } else { "Off" }),
                        )
                    });
                    let bg = if on { pal.accent } else { pal.chip_bg };
                    let fg = if on { pal.accent_fg } else { pal.text };
                    painter.rect_filled(r, 7, bg);
                    painter.rect_stroke(
                        r,
                        7,
                        Stroke::new(1.0_f32, if resp.hovered() || resp.has_focus() { pal.text } else { pal.border }),
                        egui::StrokeKind::Inside,
                    );
                    painter.text(r.center(), Align2::CENTER_CENTER, lbl, FontId::proportional(12.0), fg);
                    if resp.clicked() {
                        match kind {
                            0 => {
                                dodge = !dodge;
                                preview.set_dodge(dodge);
                                action = super::Action::SetLanternDodge(dodge);
                            }
                            1 => {
                                quiet = !quiet;
                                self.quiet_mode = quiet;
                                action = super::Action::SetQuietMode(quiet);
                            }
                            _ => {
                                sounds = !sounds;
                                self.sounds = sounds;
                                action = super::Action::SetSounds(sounds);
                            }
                        }
                    }
                }
                // Row 2: Voice animation style stepper
                let row_y = rect.top() + 66.0;
                let step_w = 28.0;
                let prev_r = Rect::from_min_size(pos2(rect.left() + pad_x, row_y), vec2(step_w, 28.0));
                let next_r = Rect::from_min_size(pos2(rect.right() - pad_x - step_w, row_y), vec2(step_w, 28.0));
                let mid_r = Rect::from_min_max(pos2(prev_r.right() + 6.0, row_y), pos2(next_r.left() - 6.0, row_y + 28.0));
                painter.rect_filled(mid_r, 7, pal.chip_bg);
                painter.text(
                    mid_r.center(),
                    Align2::CENTER_CENTER,
                    self.style.label(),
                    FontId::proportional(11.8),
                    pal.text,
                );
                for (r, dir, lbl) in [
                    (prev_r, -1isize, "Previous animation style"),
                    (next_r, 1isize, "Next animation style"),
                ] {
                    let resp = ui
                        .interact(r, ui.id().with(("lantern-style-step", dir)), egui::Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(lbl);
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, lbl));
                    painter.rect_filled(r, 7, pal.chip_bg);
                    painter.rect_stroke(
                        r,
                        7,
                        Stroke::new(1.0_f32, if resp.hovered() || resp.has_focus() { pal.accent } else { pal.border }),
                        egui::StrokeKind::Inside,
                    );
                    let c = r.center();
                    let s = Stroke::new(1.6_f32, pal.text);
                    if dir < 0 {
                        painter.line_segment([pos2(c.x + 2.0, c.y - 4.0), pos2(c.x - 2.5, c.y)], s);
                        painter.line_segment([pos2(c.x - 2.5, c.y), pos2(c.x + 2.0, c.y + 4.0)], s);
                    } else {
                        painter.line_segment([pos2(c.x - 2.0, c.y - 4.0), pos2(c.x + 2.5, c.y)], s);
                        painter.line_segment([pos2(c.x + 2.5, c.y), pos2(c.x - 2.0, c.y + 4.0)], s);
                    }
                    if resp.clicked() {
                        action = super::Action::StepLanternStyle(dir);
                    }
                }
            } else {
                let settings_rect = Rect::from_min_size(
                    pos2(rect.left() + 16.0, rect.top() + 30.0),
                    vec2(rect.width() - 32.0, 25.0),
                );
                let mut dodge = preview.motion_enabled;
                if ui
                    .put(
                        settings_rect,
                        egui::Checkbox::new(
                            &mut dodge,
                            egui::RichText::new("Classic dodge").color(pal.text),
                        ),
                    )
                    .on_hover_text(
                        "Move aside and return like Draftr 1.18. Turn off for drag only.",
                    )
                    .changed()
                {
                    preview.set_dodge(dodge);
                    action = super::Action::SetLanternDodge(dodge);
                }
            }
        } else {
            self.anim.draw(
                &painter,
                header_center - vec2(if dictation { 96.0 } else { 54.0 }, 0.0),
                38.0,
                self.style,
                self.energy,
                t as f32,
                self.animated,
                &voice,
            );
            let label = header_center - vec2(if dictation { 71.0 } else { 21.0 }, 0.0);
            painter.text(
                label - vec2(0.0, if dictation { 9.0 } else { 0.0 }),
                Align2::LEFT_CENTER,
                card.status,
                FontId::proportional(16.0),
                pal.text,
            );
            if dictation {
                let hint = if card.caption == "Tap hotkey to finish" {
                    "Tap again to finish"
                } else {
                    "Release to finish"
                };
                painter.text(
                    label + vec2(0.0, 11.0),
                    Align2::LEFT_CENTER,
                    hint,
                    FontId::proportional(12.0),
                    pal.muted,
                );
                if recording_button(ui, finish_rect(rect), "Finish", card.generation, &pal) {
                    action = super::Action::Finish;
                }
            }
        }
        painter.hline(
            rect.left() + 14.0..=rect.right() - 14.0,
            rect.top() + header_h,
            Stroke::new(1.0_f32, pal.border),
        );
        let grip_center = footer_center - vec2(rect.width() * 0.31, 0.0);
        let gear_center = footer_center;
        let stop_center = footer_center + vec2(rect.width() * 0.31, 0.0);
        let grip = icon_button(ui, grip_center, "Drag Lantern", egui::Sense::drag());
        if grip.drag_started_by(egui::PointerButton::Primary) {
            preview.start_drag = press_point(ui, grip.rect);
        }
        for y in [-5.0, 0.0, 5.0] {
            for x in [-3.0, 3.0] {
                painter.circle_filled(grip_center + vec2(x, y), 1.5, pal.text);
            }
        }
        let gear = icon_button(ui, gear_center, "Lantern settings", egui::Sense::click());
        if gear.clicked() {
            preview.settings_open = !preview.settings_open;
        }
        if gear.hovered() || gear.has_focus() || preview.settings_open {
            painter.circle_filled(gear_center, 15.0, pal.chip_bg);
        }
        draw_gear(&painter, gear_center, &pal);

        if dictation {
            let discard = Rect::from_center_size(stop_center, ACTION_SIZE);
            if recording_button(ui, discard, "Discard", card.generation, &pal) {
                action = super::Action::Cancel;
            }
            return action;
        }
        let stop_label = if self.demo_mode {
            "Stop sample"
        } else {
            "Cancel recording"
        };
        let stop = icon_button(ui, stop_center, stop_label, egui::Sense::click());
        if stop.hovered() || stop.has_focus() {
            painter.circle_filled(stop_center, 15.0, pal.chip_bg);
        }
        painter.rect_stroke(
            Rect::from_center_size(stop_center, Vec2::splat(11.0)),
            2,
            Stroke::new(1.6_f32, voice.accent),
            egui::StrokeKind::Inside,
        );
        if (self.demo_mode && stop.clicked())
            || super::clicked_cancel_for_recording(ctx, ui, &stop, card.generation)
        {
            action = super::Action::Cancel;
        }
        action
    }
}

fn recording_button(
    ui: &mut egui::Ui,
    rect: Rect,
    label: &'static str,
    generation: u64,
    pal: &LanternPalette,
) -> bool {
    // Scope keyboard focus to this recording, just like pointer presses.
    let id = ui.id().with((label, generation));
    let response = ui
        .interact(rect, id, egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let painter = ui.painter();
    let color = if label == "Finish" {
        painter.rect_filled(rect, 9, pal.accent);
        pal.accent_fg
    } else {
        painter.rect_stroke(
            rect,
            9,
            Stroke::new(1.0_f32, pal.muted),
            egui::StrokeKind::Inside,
        );
        pal.text
    };
    if response.hovered() || response.has_focus() {
        painter.rect_stroke(
            rect.expand(2.0),
            11,
            Stroke::new(2.0_f32, pal.text),
            egui::StrokeKind::Outside,
        );
    }
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(14.0),
        color,
    );
    super::clicked_cancel_for_recording(ui.ctx(), ui, &response, generation)
        || (response.clicked() && !response.clicked_by(egui::PointerButton::Primary))
}

/// The exact spot that was pressed. The mouse may already have moved on by the time a drag starts.
pub(super) fn press_point(ui: &egui::Ui, on: Rect) -> Option<Vec2> {
    ui.input(|i| {
        i.events
            .iter()
            .find_map(|event| match event {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    ..
                } if on.contains(*pos) => Some(pos.to_vec2()),
                _ => None,
            })
            .or_else(|| i.pointer.press_origin().map(Pos2::to_vec2))
    })
}

fn icon_button(
    ui: &mut egui::Ui,
    at: Pos2,
    label: &'static str,
    sense: egui::Sense,
) -> egui::Response {
    let response = ui.interact(
        Rect::from_center_size(at, Vec2::splat(34.0)),
        ui.id().with(label),
        sense,
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    response
        .on_hover_cursor(if sense.senses_drag() {
            egui::CursorIcon::Grab
        } else {
            egui::CursorIcon::PointingHand
        })
        .on_hover_text(label)
}

pub(super) fn draw_gear(painter: &egui::Painter, gear_center: Pos2, pal: &LanternPalette) {
    paint_gear(painter, gear_center, pal.text);
}

pub(super) fn paint_gear(painter: &egui::Painter, gear_center: Pos2, color: Color32) {
    let gear_outline = (0..32)
        .map(|i| {
            let angle = i as f32 * std::f32::consts::TAU / 32.0;
            let radius = if matches!(i % 4, 1 | 2) { 9.0 } else { 7.0 };
            gear_center + vec2(angle.cos(), angle.sin()) * radius
        })
        .collect();
    painter.add(egui::Shape::closed_line(
        gear_outline,
        Stroke::new(1.5_f32, color),
    ));
    painter.circle_stroke(gear_center, 3.0, Stroke::new(1.5_f32, color));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_only_stays_put_at_any_speed_from_all_sides() {
        let work = Rect::from_min_size(Pos2::ZERO, vec2(1706.67, 912.0));
        for scale in [1.0, 2.25] {
            for x in [-1.0, 0.0, 1.0] {
                for y in [-1.0, 0.0, 1.0] {
                    for pace in [1.0, 9.0] {
                        let mut card = RecordingCard::default();
                        let size = card.size(work.size());
                        let origin = card.place(work, size, scale, None, 0.0, true, false);
                        for frame in 1..=150 {
                            let gap = 110.0 - pace * frame as f32;
                            let p = origin
                                + size * 0.5
                                + vec2(x * (size.x * 0.5 + gap), y * (size.y * 0.5 + gap));
                            assert_eq!(
                                card.place(
                                    work,
                                    size,
                                    scale,
                                    Some(p),
                                    frame as f64 / 60.0,
                                    true,
                                    false
                                ),
                                origin
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn recording_card_is_drag_only_by_default() {
        let mut card = RecordingCard::default();
        let work = Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0));
        let size = card.size(work.size());
        let origin = card.place(work, size, 2.25, None, 0.0, true, false);
        for i in 1..=100 {
            let cursor = origin + vec2(i as f32 - 90.0, 32.0);
            assert_eq!(
                card.place(work, size, 2.25, Some(cursor), i as f64 / 60.0, true, false),
                origin
            );
        }
        let offset = vec2(48.0, 89.0);
        card.start_drag = Some(offset);
        let dest = pos2(430.0, 210.0);
        assert_eq!(
            card.place(work, size, 2.25, Some(dest + offset), 2.0, true, true),
            dest
        );
        assert_eq!(
            card.place(work, size, 2.25, Some(origin), 2.1, true, false),
            dest
        );
    }

    #[test]
    fn classic_dodge_returns_to_the_dragged_position() {
        let mut card = RecordingCard {
            motion_enabled: true,
            ..Default::default()
        };
        let work = Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0));
        let size = card.size(work.size());
        card.place(work, size, 1.0, None, 0.0, true, false);
        let offset = vec2(48.0, 89.0);
        let dest = pos2(540.0, 440.0);
        card.start_drag = Some(offset);
        assert_eq!(
            card.place(work, size, 1.0, Some(dest + offset), 0.05, true, true),
            dest
        );
        let mut pos = dest;
        for i in 1..=90 {
            pos = card.place(
                work,
                size,
                1.0,
                Some(dest + vec2(6.0, 30.0)),
                0.05 + i as f64 / 60.0,
                true,
                false,
            );
        }
        assert!(pos.x > dest.x + 300.0, "no classic dodge: {pos:?}");
        for i in 91..=240 {
            pos = card.place(
                work,
                size,
                1.0,
                Some(pos2(60.0, 60.0)),
                0.05 + i as f64 / 60.0,
                true,
                false,
            );
        }
        assert!(pos.distance(dest) < 0.1, "lost drag position: {pos:?}");
    }

    #[test]
    fn gear_and_drag_targets_stay_put_and_switching_off_cancels_return() {
        let work = Rect::from_min_size(Pos2::ZERO, vec2(1600.0, 900.0));
        let mut card = RecordingCard::default();
        card.set_dodge(true);
        let size = card.size(work.size());
        let home = card.place(work, size, 1.0, None, 0.0, true, false);
        for i in 1..=120 {
            let control = home
                + match i {
                    1..=40 => vec2(48.0, 89.0),
                    41..=80 => vec2(126.0, 89.0),
                    _ => vec2(205.0, 33.0),
                };
            assert_eq!(
                card.place(work, size, 1.0, Some(control), i as f64 / 60.0, true, false),
                home
            );
        }
        let mut pos = home;
        for i in 121..=180 {
            pos = card.place(
                work,
                size,
                1.0,
                Some(home + vec2(4.0, 25.0)),
                i as f64 / 60.0,
                true,
                false,
            );
        }
        assert!(pos.distance(home) > 200.0);
        card.set_dodge(false);
        for i in 181..=310 {
            assert_eq!(
                card.place(work, size, 1.0, None, i as f64 / 60.0, true, false),
                pos
            );
        }
    }

    #[test]
    fn assistant_and_command_keep_their_existing_controls() {
        for status in ["Screen Assistant", "Command Mode"] {
            let ctx = egui::Context::default();
            let mut state = State::default();
            let card = Card {
                generation: 1,
                recording: true,
                recovery: false,
                show_lab_action: false,
                speaking: false,
                caption: status,
                text: "",
                status,
            };
            state.use_regular_recording_design(&card, false);
            let out = ctx.run(egui::RawInput::default(), |ctx| {
                state.draw_recording_card(ctx, &card, 0.0);
            });
            assert!(!out.shapes.iter().any(|s| matches!(
                &s.shape, egui::Shape::Text(t) if matches!(t.galley.text(), "Finish" | "Discard")
            )));
        }
    }

    #[test]
    fn finish_and_discard_require_the_same_control_and_recording() {
        use super::super::Action;
        let ctx = egui::Context::default();
        let mut state = State::default();
        let mut card = Card {
            generation: 1,
            recording: true,
            recovery: false,
            show_lab_action: false,
            speaking: false,
            caption: "Tap hotkey to finish",
            text: "sentinel transcript",
            status: "Hands-free",
        };
        state.use_regular_recording_design(&card, false);
        let mut frame = |generation, events| {
            card.generation = generation;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(WIDTH, CARD_HEIGHT))),
                events,
                ..Default::default()
            };
            let mut action = Action::None;
            let out = ctx.run(input, |ctx| {
                action = state.draw_recording_card(ctx, &card, 0.0);
            });
            assert!(out.shapes.iter().any(|shape| matches!(
                &shape.shape,
                egui::Shape::Text(t)
                    if t.galley.text() == "Tap again to finish" && t.pos.x + t.galley.size().x < 168.0
            )));
            action
        };
        let pointer = |pos, pressed| {
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        };
        let finish = pos2(205.0, 33.0);
        let discard = pos2(203.5, 89.0);
        frame(1, vec![]);
        for (generation, at, other, expected) in [
            (1, finish, discard, Action::Finish),
            (2, discard, finish, Action::Cancel),
        ] {
            assert_eq!(frame(generation, pointer(at, true)), Action::None);
            assert_eq!(frame(generation, pointer(at, false)), expected);
            assert_eq!(frame(generation, pointer(at, true)), Action::None);
            assert_eq!(frame(generation, pointer(other, false)), Action::None);
            assert_eq!(frame(generation, pointer(at, true)), Action::None);
            assert_eq!(frame(generation + 1, pointer(at, false)), Action::None);
        }
        let key = |key| {
            vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }]
        };
        assert_eq!(frame(3, key(egui::Key::Tab)), Action::None);
        assert_eq!(frame(3, key(egui::Key::Enter)), Action::Finish);
        assert_eq!(frame(4, key(egui::Key::Space)), Action::None);
    }

    #[test]
    fn gear_switches_classic_dodge_both_ways_without_showing_dictation() {
        use super::super::Action;
        for theme in crate::theme::ThemeId::ALL {
            let ctx = egui::Context::default();
            let mut state = State::default();
            state.set_high_contrast(theme == crate::theme::ThemeId::HighContrast);
            state.set_theme_palette(theme.is_textured().then(|| theme.palette()));
            let card = Card {
                generation: 1,
                recording: true,
                recovery: false,
                show_lab_action: false,
                speaking: false,
                caption: "Recording",
                text: "sentinel transcript",
                status: "Listening",
            };
            state.use_regular_recording_design(&card, false);
            let mut frame = |click: Option<(Pos2, bool)>| {
                let mut action = Action::None;
                let mut input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(WIDTH, CARD_HEIGHT))),
                    ..Default::default()
                };
                if let Some((pos, pressed)) = click {
                    input.events.push(egui::Event::PointerMoved(pos));
                    input.events.push(egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                let out = ctx.run(input, |ctx| {
                    action = state.draw_recording_card(ctx, &card, 0.0);
                });
                let mut check = None;
                let mut seen = Vec::new();
                for shape in out.shapes {
                    if let egui::Shape::Text(t) = shape.shape {
                        assert!(!t.galley.text().contains("sentinel"));
                        let bounds = Rect::from_min_size(t.pos, t.galley.size());
                        if matches!(t.galley.text(), "Finish" | "Discard" | "Release to finish") {
                            assert!(shape.clip_rect.contains_rect(bounds), "{theme:?}");
                            if t.galley.text() == "Release to finish" {
                                assert!(
                                    bounds.right() < 168.0,
                                    "hint overlaps Finish in {theme:?}"
                                );
                            }
                            seen.push(t.galley.text().to_owned());
                        }
                        if t.galley.text() == "Classic dodge" {
                            assert!(shape.clip_rect.contains_rect(bounds), "{theme:?}");
                            check = Some(bounds.center());
                        }
                    }
                }
                (action, check, seen)
            };
            assert_eq!(frame(None).2, ["Release to finish", "Finish", "Discard"]);
            let gear = pos2(126.0, 89.0);
            frame(Some((gear, true)));
            frame(Some((gear, false)));
            let check = frame(None).1.expect("Classic dodge is visible in the gear");
            for enabled in [true, false] {
                frame(Some((check, true)));
                assert_eq!(
                    frame(Some((check, false))).0,
                    Action::SetLanternDodge(enabled)
                );
            }
        }
    }
}
