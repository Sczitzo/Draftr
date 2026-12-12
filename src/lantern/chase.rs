use eframe::egui::{Pos2, Rect, Vec2};

use super::{rounded_rect_sdf, CARD_RADIUS};

// Logical screen points, so the same gesture works on scaled displays.
const REACH: f32 = 90.0;
const CATCH_SPEED: f32 = 310.0;
const CLEARANCE: f32 = 96.0;

#[derive(Default)]
pub(super) struct Chase {
    previous: Option<(f64, Pos2)>,
    caught: bool,
    running: bool,
    speed: f32,
    slide: Option<Vec2>,
}

impl Chase {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn step(
        &mut self,
        work: Rect,
        size: Vec2,
        current: Pos2,
        cursor: Option<Pos2>,
        time: f64,
        interactive: bool,
        animated: bool,
    ) -> Pos2 {
        let bounds = Rect::from_min_max(work.min, (work.max - size).max(work.min));
        let current = bounds.clamp(current);
        let Some(cursor) = cursor.filter(|_| animated && size.x.min(size.y) > 2.0) else {
            *self = Self::default();
            return current;
        };
        let rect = Rect::from_min_size(current, size).shrink(1.0);
        let (distance, _, normal) = rounded_rect_sdf(rect, CARD_RADIUS, cursor);
        let previous = self.previous;
        if previous.is_some_and(|(last, _)| time <= last) {
            return current;
        }
        self.previous = Some((time, cursor));
        if interactive || distance <= 0.0 {
            self.caught = true;
        } else if distance >= CLEARANCE {
            self.caught = false;
            self.running = false;
        }
        let Some((last, old)) = previous else {
            return current;
        };
        let elapsed = (time - last) as f32;
        // Measure only the hand's motion. Movement of the card itself must
        // never be interpreted as the user speeding up to catch it.
        let inward = rounded_rect_sdf(rect, CARD_RADIUS, old).0 - distance;
        if distance < CLEARANCE && inward > 0.0 {
            let dt = elapsed.max(0.008);
            if cursor.distance(old) >= CATCH_SPEED * dt && inward >= 115.0 * dt {
                self.caught = true;
            } else if distance <= REACH {
                self.running = true;
            }
        }
        if self.caught || !self.running {
            self.running = false;
            self.speed = 0.0;
            self.slide = None;
            return current;
        }

        let dt = elapsed.min(0.033);
        let gap = (CLEARANCE - distance).max(0.0);
        let target_speed = (gap * 10.0).clamp(100.0, 560.0);
        self.speed += (target_speed - self.speed) * (1.0 - (-dt * 24.0).exp());
        let stride = (self.speed * dt).min(gap);
        let away = -normal;
        let direct = bounds.clamp(current + away * stride);
        if direct.distance(current) >= stride * 0.5 {
            self.slide = None;
            return direct;
        }

        // A wall blocks the direct route. Slide along it toward open space,
        // keeping that direction until we clear the pointer or reach a corner.
        let tangent = if away.x.abs() >= away.y.abs() {
            Vec2::Y
        } else {
            Vec2::X
        };
        let slide = self
            .slide
            .filter(|d| d.dot(tangent).abs() > 0.5)
            .unwrap_or_else(|| {
                if tangent.dot(bounds.center() - current) >= 0.0 {
                    tangent
                } else {
                    -tangent
                }
            });
        let next = bounds.clamp(current + slide * stride);
        if next == current {
            self.slide = Some(-slide);
            bounds.clamp(current - slide * stride)
        } else {
            self.slide = Some(slide);
            next
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, vec2};

    const SIZE: Vec2 = vec2(236.0, 108.0);
    const HOME: Pos2 = pos2(350.0, 300.0);

    fn room() -> Rect {
        Rect::from_min_max(Pos2::ZERO, pos2(1150.0, 740.0))
    }

    fn directions() -> [Vec2; 8] {
        [
            vec2(-1.0, 0.0),
            vec2(1.0, 0.0),
            vec2(0.0, -1.0),
            vec2(0.0, 1.0),
            vec2(-1.0, -1.0),
            vec2(1.0, -1.0),
            vec2(-1.0, 1.0),
            vec2(1.0, 1.0),
        ]
        .map(Vec2::normalized)
    }

    fn spot(origin: Pos2, outward: Vec2) -> Pos2 {
        let rect = Rect::from_min_size(origin, SIZE).shrink(1.0);
        rounded_rect_sdf(rect, CARD_RADIUS, rect.center() + outward * 400.0).1
    }

    fn left_spot(origin: Pos2) -> Pos2 {
        spot(origin, -Vec2::X)
    }

    fn step(motion: &mut Chase, pos: Pos2, cursor: Pos2, time: f64) -> Pos2 {
        motion.step(room(), SIZE, pos, Some(cursor), time, false, true)
    }

    #[test]
    fn slow_approaches_retreat_before_touching_from_every_direction() {
        for outward in directions() {
            let mut motion = Chase::default();
            let mut pos = HOME;
            let contact = spot(pos, outward);
            let mut retreat_started = None;
            for frame in 0..30 {
                let gap = 80.0 - frame as f32 * 4.0;
                pos = step(
                    &mut motion,
                    pos,
                    contact + outward * gap,
                    frame as f64 * 0.016,
                );
                if pos.distance(HOME) > 0.15 {
                    retreat_started = Some(gap);
                    break;
                }
            }
            let gap = retreat_started.unwrap_or_else(|| panic!("never retreated for {outward:?}"));
            assert!(gap > 40.0, "waited until {gap}px for {outward:?}");
            assert!(
                (pos - HOME).dot(outward) < 0.0,
                "initial movement was not away from {outward:?}"
            );
        }
    }

    #[test]
    fn quantized_slow_approaches_retreat_at_standard_and_high_dpi() {
        let contact = left_spot(HOME);
        for scale in [1.0, 2.25] {
            let mut motion = Chase::default();
            let mut pos = HOME;
            for frame in 0..250 {
                // Like GetCursorPos, advance through integer physical pixels.
                let pixels_inward = (frame as f32 * 25.0 / 60.0).floor();
                let x = ((contact.x - 78.0) * scale).round() + pixels_inward;
                let cursor = pos2(x / scale, (contact.y * scale).round() / scale);
                pos = step(&mut motion, pos, cursor, frame as f64 / 60.0);
                if pos.x > HOME.x + 0.1 {
                    assert!(contact.x - cursor.x > 48.0, "late retreat at scale {scale}");
                    break;
                }
            }
            assert!(pos.x > HOME.x + 0.1, "never retreated at scale {scale}");
        }
    }

    #[test]
    fn continued_slow_pursuit_retriggers_without_cursor_leaving_the_area() {
        let contact = left_spot(HOME);
        let mut motion = Chase::default();
        let mut pos = HOME;
        let mut closest_started = false;
        for frame in 0..160 {
            // Follow behind the retreat, never crossing the card or fleeing.
            let cursor = contact + Vec2::X * (frame as f32 * 4.0 - 78.0).min(pos.x - HOME.x - 25.0);
            pos = step(&mut motion, pos, cursor, frame as f64 * 0.016);
            if pos.x - HOME.x > 125.0 {
                closest_started = true;
                break;
            }
        }
        assert!(
            closest_started,
            "the first retreat never rearmed for continued pursuit: {pos:?}"
        );
    }

    #[test]
    fn fast_arrival_catches_early_and_holds_from_eight_directions() {
        for outward in directions() {
            let mut motion = Chase::default();
            let contact = spot(HOME, outward);
            step(&mut motion, HOME, contact + outward * 110.0, 0.0);
            let mut pos = HOME;
            for frame in 1..24 {
                let gap = 68.0 - (frame - 1) as f32 * 4.0;
                pos = step(
                    &mut motion,
                    pos,
                    contact + outward * gap,
                    frame as f64 * 0.016,
                );
                assert_eq!(pos, HOME, "not caught from {outward:?}, gap {gap}");
            }
        }
    }

    #[test]
    fn fast_arrival_stops_a_chase_before_the_controls_are_reached() {
        let mut motion = Chase::default();
        let left = left_spot(HOME);
        let mut pos = HOME;
        let mut time = 0.0;
        for frame in 0..30 {
            time = frame as f64 * 0.016;
            let cursor = left + Vec2::X * (frame as f32 * 4.0 - 80.0);
            pos = step(&mut motion, pos, cursor, time);
            if pos.distance(HOME) > 1.0 {
                assert!(left.x - cursor.x > 40.0);
                break;
            }
        }
        assert!(pos.distance(HOME) > 1.0);
        let from_right = spot(pos, Vec2::X) + Vec2::X * 120.0;
        pos = step(&mut motion, pos, from_right, time + 0.016);
        let caught_at = pos;
        let near_card = spot(pos, Vec2::X) + Vec2::X * 65.0;
        pos = step(&mut motion, pos, near_card, time + 0.032);
        assert_eq!(pos, caught_at);
        pos = step(&mut motion, pos, near_card, time + 0.170);
        assert_eq!(pos, caught_at);
    }

    #[test]
    fn caught_state_rearms_after_pointer_clears_the_approach_area() {
        let mut motion = Chase::default();
        let left = left_spot(HOME);
        step(&mut motion, HOME, left - Vec2::X * 110.0, 0.0);
        step(&mut motion, HOME, left - Vec2::X * 68.0, 0.016);
        step(&mut motion, HOME, left - Vec2::X * 100.0, 0.032);
        let mut pos = HOME;
        for frame in 0..28 {
            let cursor = left + Vec2::X * (frame as f32 * 4.0 - 85.0);
            pos = step(&mut motion, pos, cursor, 0.10 + frame as f64 * 0.016);
            if pos.x > HOME.x + 0.1 {
                assert!(left.x - cursor.x > 40.0, "rearmed too late");
                break;
            }
        }
        assert!(pos.x > HOME.x + 0.1, "never rearmed");
    }

    #[test]
    fn stationary_and_outbound_movement_do_not_retreat() {
        let mut motion = Chase::default();
        let contact = left_spot(HOME);
        let mut pos = HOME;
        for frame in 0..90 {
            let gap = 24.0 + (frame as f32 - 30.0).max(0.0) * 1.3;
            pos = step(
                &mut motion,
                pos,
                contact - Vec2::X * gap,
                frame as f64 * 0.016,
            );
            assert_eq!(pos, HOME);
        }
    }

    #[test]
    fn slow_head_on_approach_to_a_card_flush_with_a_wall_slides_toward_open_space() {
        let work = room();
        let origin = pos2(work.right() - SIZE.x, 14.0);
        let contact = left_spot(origin);
        let mut motion = Chase::default();
        let mut pos = origin;
        for frame in 0..64 {
            let cursor = contact + Vec2::X * ((frame as f32 * 4.0).min(44.0) - 80.0);
            pos = motion.step(
                work,
                SIZE,
                pos,
                Some(cursor),
                frame as f64 * 0.016,
                false,
                true,
            );
            assert_eq!(pos.x, origin.x);
        }
        assert!(
            pos.y > origin.y + 35.0,
            "no sideways movement along the wall"
        );
    }

    #[test]
    fn slow_pointer_movement_inside_the_card_never_starts_retreat() {
        let mut motion = Chase::default();
        let mut pos = HOME;
        let contact = left_spot(HOME);
        for frame in 0..35 {
            let cursor = contact + Vec2::X * (12.0 + frame as f32 * 2.0);
            pos = step(&mut motion, pos, cursor, frame as f64 * 0.016);
            assert_eq!(pos, HOME, "moving over the card started a retreat");
        }
    }

    #[test]
    fn interaction_and_reduced_motion_keep_the_card_stationary() {
        let mut motion = Chase::default();
        let left = left_spot(HOME);
        let mut pos = HOME;
        for frame in 0..20 {
            let cursor = left + Vec2::X * (frame as f32 * 8.0 - 80.0);
            pos = motion.step(
                room(),
                SIZE,
                pos,
                Some(cursor),
                frame as f64 * 0.016,
                frame < 12,
                true,
            );
            assert_eq!(pos, HOME);
        }
        let compact = Rect::from_min_max(pos2(20.0, 10.0), pos2(240.0, 118.0));
        assert_eq!(
            motion.step(compact, SIZE, HOME, Some(HOME), 0.4, false, false),
            compact.min
        );
    }
    #[test]
    fn medium_speed_catches_before_the_lantern_runs_from_all_sides() {
        for outward in directions() {
            let contact = spot(HOME, outward);
            let mut motion = Chase::default();
            for frame in 0..28 {
                let gap = 114.0 - frame as f32 * 6.0;
                let pos = step(
                    &mut motion,
                    HOME,
                    contact + outward * gap,
                    frame as f64 / 60.0,
                );
                assert_eq!(pos, HOME, "medium approach missed from {outward:?}");
            }
        }
    }

    #[test]
    fn slow_pointer_already_near_the_card_can_start_a_chase_after_a_pause() {
        for outward in directions() {
            let mut motion = Chase::default();
            let near = spot(HOME, outward) + outward * 76.0;
            step(&mut motion, HOME, near, 0.0);
            step(&mut motion, HOME, near, 0.5);
            let pos = step(&mut motion, HOME, near - outward, 0.516);
            assert!(
                (pos - HOME).dot(outward) < -0.1,
                "no response from {outward:?}"
            );
        }
    }

    #[test]
    fn side_step_at_wall_never_rebounds_toward_the_pointer() {
        let work = Rect::from_min_max(Pos2::ZERO, pos2(HOME.x + SIZE.x + 14.0, 740.0));
        let mut motion = Chase::default();
        let mut pos = HOME;
        for frame in 0..80 {
            let pointer = left_spot(HOME) + Vec2::X * (frame as f32 - 85.0);
            let next = motion.step(
                work,
                SIZE,
                pos,
                Some(pointer),
                frame as f64 / 60.0,
                false,
                true,
            );
            assert!(next.x >= pos.x && next.x <= work.right() - SIZE.x);
            assert!(next.distance(pos) < 13.0);
            pos = next;
        }
        assert!((pos.y - HOME.y).abs() > 50.0);
    }

    #[test]
    fn diagonal_pursuit_never_pins_the_lantern_in_a_screen_corner() {
        for toward in directions()
            .into_iter()
            .filter(|d| d.x != 0.0 && d.y != 0.0)
        {
            let work = room();
            let bounds = Rect::from_min_max(work.min, work.max - SIZE);
            let origin = bounds.clamp(bounds.center() + toward * 2000.0);
            let mut pos = origin;
            let mut motion = Chase::default();
            let contact = spot(origin, -toward);
            for frame in 0..120 {
                let cursor = contact - toward * (82.0 - (frame as f32 * 1.5).min(62.0));
                let next = step(&mut motion, pos, cursor, frame as f64 / 60.0);
                assert!(bounds.contains(next));
                assert!(next.distance(pos) < 12.0);
                pos = next;
            }
            assert!(
                pos.distance(origin) > 60.0,
                "pinned in {origin:?}, finished at {pos:?}"
            );
        }
    }
}
