use super::{
    chase::Chase, egui, pos2, vec2, Align2, Card, Color32, FontId, LanternPalette, Pos2, Rect,
    State, Stroke, Vec2,
};

const WIDTH: f32 = 252.0;
const HEADER: f32 = 64.0;
const CARD_HEIGHT: f32 = 112.0;
const TRANSCRIPT_HEIGHT: f32 = 72.0;

pub(super) struct RecordingCard {
    position: Option<Pos2>,
    monitor: Option<(Rect, f32)>,
    motion: Chase,
    settings_open: bool,
    motion_enabled: bool,
    pub(super) show_transcript: bool,
    start_drag: Option<Vec2>,
    drag_offset: Option<Vec2>,
}

impl Default for RecordingCard {
    fn default() -> Self {
        Self {
            position: None,
            monitor: None,
            motion: Chase::default(),
            settings_open: false,
            motion_enabled: true,
            show_transcript: false,
            start_drag: None,
            drag_offset: None,
        }
    }
}

impl RecordingCard {
    pub(super) fn size(&self, work: Vec2) -> Vec2 {
        // Keep the hit area steady when new words arrive so motion and drag stay continuous.
        let transcript_height = if self.show_transcript {
            TRANSCRIPT_HEIGHT
        } else {
            0.0
        };
        vec2(
            WIDTH.min(work.x.max(1.0)),
            (CARD_HEIGHT + transcript_height).min(work.y.max(1.0)),
        )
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
            self.position = None;
            self.motion = Chase::default();
            self.drag_offset = None;
            self.start_drag = None;
        }
        let max = pos2(
            (work.right() - size.x).max(work.left()),
            (work.bottom() - size.y).max(work.top()),
        );
        let clamp = |p: Pos2| p.clamp(work.min, max);
        // Leave room for a deliberate approach from any side.
        let origin = clamp(
            self.position
                .unwrap_or_else(|| pos2(max.x - 112.0, max.y - 112.0)),
        );
        if let Some(offset) = self.start_drag.take().filter(|_| pointer_down) {
            self.drag_offset = Some(offset);
        }
        let position = if let (Some(offset), Some(cursor)) =
            (self.drag_offset, cursor.filter(|_| pointer_down))
        {
            clamp(cursor - offset)
        } else {
            if self.drag_offset.take().is_some() {
                self.motion = Chase::default();
            }
            let pressed_on_lantern = pointer_down
                && cursor.is_some_and(|p| Rect::from_min_size(origin, size).contains(p));
            self.motion.step(
                work,
                size,
                origin,
                cursor,
                t,
                pressed_on_lantern || self.settings_open,
                animated && self.motion_enabled,
            )
        };
        self.position = Some(position);
        position
    }
}

impl State {
    pub fn reset_preview_position(&mut self) {
        if let Some(preview) = &mut self.recording_card {
            preview.position = None;
            preview.motion = Chase::default();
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

    pub fn card_motion_enabled(&mut self) -> Option<&mut bool> {
        self.recording_card
            .as_mut()
            .map(|preview| &mut preview.motion_enabled)
    }

    pub(super) fn draw_recording_card(
        &mut self,
        ctx: &egui::Context,
        card: &Card<'_>,
        t: f64,
    ) -> super::Action {
        let preview = self.recording_card.as_mut().expect("recording card state");
        let pal = LanternPalette::resolve(self.theme_palette, self.high_contrast);
        let mut voice = pal.voice_palette(self.theme_palette, self.high_contrast);
        if !self.high_contrast {
            voice.accent = self
                .theme_palette
                .map_or(Color32::from_rgb(252, 127, 126), |theme| theme.rec);
        }
        let mut action = super::Action::None;
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let rect = ui.max_rect().shrink(1.0);
                let painter = ui.painter().clone();
                super::draw_card_surface(&painter, rect, None, &pal);
                let header_center = rect.left_top() + vec2(rect.width() * 0.5, HEADER / 2.0);
                let footer_center = rect.left_top() + vec2(rect.width() * 0.5, HEADER + 24.0);
                let icon = header_center + vec2(-54.0, 0.0);
                if preview.settings_open {
                    painter.text(
                        pos2(rect.left() + 17.0, rect.top() + 16.0),
                        Align2::LEFT_CENTER,
                        "Lantern settings",
                        FontId::proportional(14.0),
                        pal.text,
                    );
                    let settings_rect = Rect::from_min_size(
                        pos2(rect.left() + 16.0, rect.top() + 30.0),
                        vec2(rect.width() - 32.0, 25.0),
                    );
                    ui.put(
                        settings_rect,
                        egui::Checkbox::new(
                            &mut preview.motion_enabled,
                            egui::RichText::new("Dodge slow pointers").color(pal.text),
                        ),
                    )
                    .on_hover_text("Follows the Windows animation preference.");
                } else {
                    self.anim.draw(
                        &painter,
                        icon,
                        38.0,
                        self.style,
                        self.energy,
                        t as f32,
                        self.animated,
                        &voice,
                    );
                    let show_caption = !self.demo_mode
                        && matches!(card.caption, "Preview paused" | "Tap hotkey to finish");
                    painter.text(
                        header_center + vec2(-21.0, if show_caption { -8.0 } else { 0.0 }),
                        Align2::LEFT_CENTER,
                        card.status,
                        FontId::proportional(16.0),
                        pal.text,
                    );
                    if show_caption {
                        painter.text(
                            header_center + vec2(-21.0, 11.0),
                            Align2::LEFT_CENTER,
                            card.caption,
                            FontId::proportional(12.0),
                            pal.muted,
                        );
                    }
                }
                painter.hline(
                    rect.left() + 14.0..=rect.right() - 14.0,
                    rect.top() + HEADER,
                    Stroke::new(1.0_f32, pal.border),
                );
                let grip_center = footer_center - vec2(rect.width() * 0.31, 0.0);
                let gear_center = footer_center;
                let stop_center = footer_center + vec2(rect.width() * 0.31, 0.0);
                let grip = icon_button(ui, grip_center, "Drag Lantern", egui::Sense::drag());
                if grip.drag_started_by(egui::PointerButton::Primary) {
                    preview.start_drag = ui.input(|i| {
                        i.events
                            .iter()
                            .find_map(|event| match event {
                                egui::Event::PointerButton {
                                    pos,
                                    button: egui::PointerButton::Primary,
                                    pressed: true,
                                    ..
                                } if grip.rect.contains(*pos) => Some(pos.to_vec2()),
                                _ => None,
                            })
                            .or_else(|| i.pointer.press_origin().map(Pos2::to_vec2))
                    });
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
                if preview.show_transcript
                    && !card.text.is_empty()
                    && !preview.settings_open
                    && rect.bottom() > rect.top() + CARD_HEIGHT + 9.0
                {
                    let top = rect.top() + CARD_HEIGHT - 2.0;
                    painter.hline(
                        rect.left() + 14.0..=rect.right() - 14.0,
                        top,
                        Stroke::new(1.0_f32, pal.border),
                    );
                    let body = Rect::from_min_max(
                        pos2(rect.left() + 14.0, top + 6.0),
                        pos2(rect.right() - 14.0, rect.bottom() - 6.0),
                    );
                    ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
                        ui.set_clip_rect(body);
                        ui.set_height(body.height());
                        egui::ScrollArea::vertical()
                            .id_salt(("recording-lantern-text", card.generation))
                            .max_height(body.height())
                            .stick_to_bottom(true)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let text = egui::RichText::new(card.text)
                                    .font(super::transcript_font())
                                    .color(pal.text);
                                ui.add(egui::Label::new(text).wrap().selectable(false));
                            });
                    });
                }
            });
        action
    }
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
    let gear_outline = (0..32)
        .map(|i| {
            let angle = i as f32 * std::f32::consts::TAU / 32.0;
            let radius = if matches!(i % 4, 1 | 2) { 9.0 } else { 7.0 };
            gear_center + vec2(angle.cos(), angle.sin()) * radius
        })
        .collect();
    painter.add(egui::Shape::closed_line(
        gear_outline,
        Stroke::new(1.5_f32, pal.text),
    ));
    painter.circle_stroke(gear_center, 3.0, Stroke::new(1.5_f32, pal.text));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaled_recording_card_dodges_slow_and_is_catchable_at_medium_speed() {
        let work = Rect::from_min_max(Pos2::ZERO, pos2(1706.67, 912.0));
        let scale = 2.25;
        for x in [-1.0, 0.0, 1.0] {
            for y in [-1.0, 0.0, 1.0] {
                if x == 0.0 && y == 0.0 {
                    continue;
                }
                let outward = vec2(x, y).normalized();
                for speed in [120.0, 440.0] {
                    let mut card = RecordingCard {
                        show_transcript: true,
                        ..Default::default()
                    };
                    let size = card.size(work.size());
                    let origin = card.place(work, size, scale, None, 0.0, true, false);
                    let edge = origin + size * 0.5 + vec2(x * size.x, y * size.y) * 0.5;
                    let mut pos = origin;
                    for frame in 0..=48 {
                        let gap = 108.0 - speed * frame as f32 / 60.0;
                        if gap < 10.0 {
                            break;
                        }
                        let p = edge + outward * gap;
                        let pixel = pos2((p.x * scale).round(), (p.y * scale).round()) / scale;
                        pos = card.place(work, size, scale, Some(pixel), frame as f64 / 60.0, true, false);
                    }
                    if speed == 120.0 {
                        assert!((origin - pos).dot(outward) > 30.0, "no escape from {outward:?}");
                    } else {
                        assert_eq!(pos, origin, "missed catch from {outward:?}");
                    }
                }
            }
        }
    }
}
