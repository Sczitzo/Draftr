use eframe::egui::{pos2, vec2, Pos2, Rect, Vec2};

use super::{rounded_rect_sdf, EdgeDent, CARD_RADIUS};

const DEFORM_REACH: f32 = 52.0;
const PRESS_REACH: f32 = 10.0;
const REARM_REACH: f32 = 35.0;
const CATCH_REACH: f32 = 12.0;
const CATCH_SPEED: f32 = 620.0;
const SQUEEZE_TIME: f32 = 0.064;
const INWARD_SAMPLE_GRACE: f64 = 0.070;
const FLIGHT_TIME: f64 = 0.14;
const EDGE_TRAVEL_LIMIT: f32 = 115.0;

#[derive(Default)]
pub(super) struct EdgeBounce {
    geometry: Option<(Rect, Vec2)>,
    previous: Option<(f64, Option<Pos2>)>,
    state: State,
    squeeze_time: f32,
    last_inward: Option<f64>,
    squash: Option<Squash>,
}

#[derive(Default)]
enum State {
    #[default]
    Ready,
    Caught,
    Flying(Flight),
    Resting,
}

#[derive(Clone, Copy)]
struct Squash {
    center: Pos2,
    normal: Vec2,
    amount: f32,
}

struct Flight {
    started: f64,
    from: Pos2,
    impact: Option<(Pos2, Vec2)>,
    to: Pos2,
    initial_squash: Squash,
}

impl EdgeBounce {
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
        let bounds = Rect::from_min_max(
            work.min,
            pos2(
                (work.right() - size.x).max(work.left()),
                (work.bottom() - size.y).max(work.top()),
            ),
        );
        let current = clamp_to(current, bounds);
        if self.geometry != Some((bounds, size)) || !animated {
            *self = Self {
                geometry: Some((bounds, size)),
                ..Self::default()
            };
        }
        if !animated {
            return current;
        }

        let elapsed = self
            .previous
            .map_or(0.016, |(last, _)| (time - last).max(0.0) as f32);
        let old_cursor = self.previous.and_then(|(_, position)| position);
        if elapsed > 0.0 {
            self.previous = Some((time, cursor));
        }
        let dt = elapsed.min(0.034);
        let local = Rect::from_min_size(Pos2::ZERO, size).shrink(1.0);
        if interactive {
            self.state = State::Caught;
            self.reset_pressure();
            self.relax(dt);
            return current;
        }
        let Some(cursor) = cursor else {
            self.state = State::Ready;
            self.reset_pressure();
            self.relax(dt);
            return current;
        };
        if elapsed == 0.0 || !local.is_positive() {
            return current;
        }

        let (distance, center, normal) =
            rounded_rect_sdf(local, CARD_RADIUS, Pos2::ZERO + (cursor - current));
        let inward = old_cursor.map_or(0.0, |old| {
            rounded_rect_sdf(local, CARD_RADIUS, Pos2::ZERO + (old - current)).0 - distance
        });
        let fast_entry = distance <= CATCH_REACH
            && inward >= 3.0
            && old_cursor.is_some_and(|old| cursor.distance(old) / elapsed >= CATCH_SPEED);
        if fast_entry {
            if matches!(self.state, State::Ready) {
                self.squash = None;
            }
            self.state = State::Caught;
        }

        match &self.state {
            State::Caught | State::Resting => {
                self.relax(dt);
                self.reset_pressure();
                if distance > REARM_REACH {
                    self.state = State::Ready;
                }
                return current;
            }
            State::Flying(flight) => {
                if elapsed > 0.105 {
                    self.state = State::Resting;
                    self.relax(dt);
                    return current;
                }
                let (next, squash, finished) = flight.sample(time, local);
                self.squash = squash;
                if finished {
                    self.state = State::Resting;
                }
                return next;
            }
            State::Ready => {}
        }

        let target = smoothstep((DEFORM_REACH - distance) / (DEFORM_REACH - 3.0));
        let old_amount = self.squash.map_or(0.0, |squash| squash.amount);
        let amount = follow(old_amount, target, dt);
        if target <= 0.0 {
            self.relax(dt);
        } else {
            self.squash = Some(Squash {
                center,
                normal,
                amount,
            });
        }

        // Slow physical motion may only change the desktop pixel every few redraws.
        // Keep charging between those samples, but launch only on fresh inward motion.
        let can_press =
            distance <= PRESS_REACH && amount >= 0.74 && inward >= -0.20 && elapsed <= 0.105;
        let progressing = can_press && inward > 0.20;
        let recent = self
            .last_inward
            .is_some_and(|last| time - last <= INWARD_SAMPLE_GRACE);
        if !can_press || !recent {
            self.reset_pressure();
        }
        if progressing {
            self.last_inward = Some(time);
        }
        if self.last_inward.is_some() {
            self.squeeze_time += dt;
        }
        if progressing && self.squeeze_time >= SQUEEZE_TIME {
            if let Some(squash) = self.squash {
                self.state = Flight::new(current, -normal, bounds, time, squash)
                    .map_or(State::Resting, State::Flying);
            }
            self.reset_pressure();
        }
        current
    }

    pub(super) fn dent(&self, local_rect: Rect) -> Option<EdgeDent> {
        let squash = self.squash?;
        let depth = local_rect.width().min(local_rect.height()) / 3.0 * squash.amount;
        (depth >= 0.15).then_some(EdgeDent {
            center: squash.center,
            normal: squash.normal,
            depth,
        })
    }

    fn reset_pressure(&mut self) {
        self.squeeze_time = 0.0;
        self.last_inward = None;
    }

    fn relax(&mut self, dt: f32) {
        if let Some(squash) = &mut self.squash {
            squash.amount = follow(squash.amount, 0.0, dt);
            if squash.amount < 0.004 {
                self.squash = None;
            }
        }
    }
}

impl Flight {
    fn new(
        from: Pos2,
        away: Vec2,
        bounds: Rect,
        started: f64,
        initial_squash: Squash,
    ) -> Option<Self> {
        let contact = [-Vec2::X, Vec2::X, -Vec2::Y, Vec2::Y]
            .into_iter()
            .filter_map(|wall| {
                let ray = (away + wall * 0.82).normalized();
                let (distance, hit_wall) = first_wall(from, ray, bounds)?;
                (hit_wall == wall && (4.0..=EDGE_TRAVEL_LIMIT).contains(&distance))
                    .then_some((distance, ray, wall))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));

        let (impact, to) = if let Some((distance, ray, wall)) = contact {
            let hit = clamp_to(from + ray * distance, bounds);
            let reflected = ray - 2.0 * ray.dot(wall) * wall;
            let tangent = vec2(-wall.y, wall.x);
            let along = if (bounds.center() - hit).dot(tangent) < 0.0 {
                -tangent
            } else {
                tangent
            };
            let rebound =
                (reflected + along * 0.40).normalized() * (17.0 + distance * 0.34).min(53.0);
            (Some((hit, wall)), clamp_to(hit + rebound, bounds))
        } else {
            // An edge several hundred pixels away would make a brief motion look like a jump.
            (None, clamp_to(from + away * 104.0, bounds))
        };
        (impact.is_some() || from.distance(to) >= 1.0).then_some(Self {
            started,
            from,
            impact,
            to,
            initial_squash,
        })
    }

    fn sample(&self, time: f64, rect: Rect) -> (Pos2, Option<Squash>, bool) {
        const IMPACT: f32 = 0.61;
        let progress = ((time - self.started) / FLIGHT_TIME).clamp(0.0, 1.0) as f32;
        if progress >= 1.0 {
            return (self.to, None, true);
        }

        let starting_squash = Squash {
            amount: self.initial_squash.amount * (1.0 - smoothstep(progress / 0.44)),
            ..self.initial_squash
        };
        let Some((hit, wall)) = self.impact else {
            return (
                self.from.lerp(self.to, smoothstep(progress)),
                Some(starting_squash),
                false,
            );
        };
        let position = if progress < IMPACT {
            self.from.lerp(hit, (progress / IMPACT).powi(2))
        } else {
            let rebound = (progress - IMPACT) / (1.0 - IMPACT);
            hit.lerp(self.to, 1.0 - (1.0 - rebound).powi(2))
        };
        let squash = if progress > 0.44 {
            let strength = 1.0 - smoothstep((progress - IMPACT).abs() / 0.205);
            let (_, center, normal) =
                rounded_rect_sdf(rect, CARD_RADIUS, rect.center() + wall * 1000.0);
            Squash {
                center,
                normal,
                amount: 0.62 * strength,
            }
        } else {
            starting_squash
        };
        (position, Some(squash), false)
    }
}

fn first_wall(origin: Pos2, ray: Vec2, bounds: Rect) -> Option<(f32, Vec2)> {
    let horizontal = if ray.x > 0.0 {
        (bounds.right(), Vec2::X)
    } else {
        (bounds.left(), -Vec2::X)
    };
    let vertical = if ray.y > 0.0 {
        (bounds.bottom(), Vec2::Y)
    } else {
        (bounds.top(), -Vec2::Y)
    };
    [
        (ray.x.abs() > 0.001).then(|| ((horizontal.0 - origin.x) / ray.x, horizontal.1)),
        (ray.y.abs() > 0.001).then(|| ((vertical.0 - origin.y) / ray.y, vertical.1)),
    ]
    .into_iter()
    .flatten()
    .min_by(|a, b| a.0.total_cmp(&b.0))
}

fn smoothstep(progress: f32) -> f32 {
    let progress = progress.clamp(0.0, 1.0);
    progress * progress * (3.0 - 2.0 * progress)
}

fn follow(current: f32, target: f32, dt: f32) -> f32 {
    target + (current - target) * (-dt / 0.022).exp()
}

fn clamp_to(pos: Pos2, bounds: Rect) -> Pos2 {
    pos2(
        pos.x.clamp(bounds.left(), bounds.right()),
        pos.y.clamp(bounds.top(), bounds.bottom()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lantern::{rounded_rect_sdf, CARD_RADIUS};
    use eframe::egui::{pos2, vec2};

    const SIZE: Vec2 = vec2(236.0, 108.0);
    const HOME: Pos2 = pos2(350.0, 300.0);

    fn room() -> Rect {
        Rect::from_min_max(Pos2::ZERO, pos2(980.0, 720.0))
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

    fn local_rect() -> Rect {
        Rect::from_min_size(Pos2::ZERO, SIZE).shrink(1.0)
    }

    #[test]
    fn slow_approaches_show_a_deep_dent_before_moving_from_each_side_and_corner() {
        for outward in directions() {
            let mut motion = EdgeBounce::default();
            let mut pos = HOME;
            let contact = spot(pos, outward);
            let mut deep_stationary_frames = 0;
            let mut moved = false;
            for frame in 0..26 {
                let gap = 50.0 - frame as f32 * 4.0;
                let cursor = contact + outward * gap;
                pos = motion.step(
                    room(),
                    SIZE,
                    pos,
                    Some(cursor),
                    frame as f64 * 0.016,
                    false,
                    true,
                );
                if pos.distance(HOME) > 0.1 {
                    moved = true;
                    break;
                }
                if motion.dent(local_rect()).is_some_and(|dent| {
                    dent.depth >= SIZE.y * 0.24 && dent.normal.dot(outward) > 0.6
                }) {
                    deep_stationary_frames += 1;
                }
            }
            assert!(moved, "no motion for {outward:?}");
            assert!(
                deep_stationary_frames >= 3,
                "only {deep_stationary_frames} visible frames at {outward:?}"
            );
        }
    }

    #[test]
    fn a_quantized_slow_approach_squishes_then_flies() {
        let contact = spot(HOME, -Vec2::X);
        for scale in [1.0, 2.25] {
            let mut motion = EdgeBounce::default();
            let mut pos = HOME;
            let mut clearly_squished_frames = 0;
            for frame in 0..200 {
                // Desktop cursor positions are integer physical pixels. Like the
                // native viewport, sample them once per frame and divide by DPI.
                let pixels_inward = (frame as f32 * 25.0 / 60.0).floor();
                let x = ((contact.x - 23.0) * scale).round() + pixels_inward;
                let cursor = pos2(x / scale, (contact.y * scale).round() / scale);
                pos = motion.step(
                    room(),
                    SIZE,
                    pos,
                    Some(cursor),
                    frame as f64 / 60.0,
                    false,
                    true,
                );
                if pos.distance(HOME) > 0.1 {
                    break;
                }
                if motion
                    .dent(local_rect())
                    .is_some_and(|dent| dent.depth >= SIZE.y * 0.24)
                {
                    clearly_squished_frames += 1;
                }
            }
            assert!(
                pos.x > HOME.x + 0.1,
                "quantized movement stalls at scale {scale}"
            );
            assert!(
                clearly_squished_frames >= 3,
                "squish skipped at scale {scale}"
            );
        }
    }

    #[test]
    fn pressure_expires_after_a_real_pause() {
        let contact = spot(HOME, -Vec2::X);
        let mut motion = EdgeBounce::default();
        let mut pos = HOME;
        for frame in 0..60 {
            let pixels_inward = (frame as f32 * 25.0 / 60.0).floor().min(14.0);
            let cursor = contact + Vec2::X * (pixels_inward - 23.0);
            pos = motion.step(
                room(),
                SIZE,
                pos,
                Some(cursor),
                frame as f64 / 60.0,
                false,
                true,
            );
            assert_eq!(pos, HOME);
        }
        assert!(motion.dent(local_rect()).is_some());
        for frame in 60..66 {
            let cursor = contact - Vec2::X * 8.0;
            pos = motion.step(
                room(),
                SIZE,
                pos,
                Some(cursor),
                frame as f64 / 60.0,
                false,
                true,
            );
            assert_eq!(pos, HOME, "old pressure survived a pause");
        }
    }

    #[test]
    fn fast_approaches_catch_from_each_side_and_corner() {
        for outward in directions() {
            let mut motion = EdgeBounce::default();
            let contact = spot(HOME, outward);
            motion.step(
                room(),
                SIZE,
                HOME,
                Some(contact + outward * 44.0),
                0.0,
                false,
                true,
            );
            let mut pos = HOME;
            for frame in 1..18 {
                let gap = -(frame as f32).min(15.0) * 2.5;
                pos = motion.step(
                    room(),
                    SIZE,
                    pos,
                    Some(contact + outward * gap),
                    frame as f64 * 0.016,
                    false,
                    true,
                );
                assert_eq!(pos, HOME, "fast catch failed for {outward:?}");
                assert!(
                    motion.dent(local_rect()).is_none(),
                    "caught card deformed at {outward:?}"
                );
            }
        }
    }

    #[test]
    fn a_fast_pass_rearms_once_the_pointer_leaves() {
        let mut motion = EdgeBounce::default();
        let left = spot(HOME, -Vec2::X);
        let right = spot(HOME, Vec2::X);
        motion.step(
            room(),
            SIZE,
            HOME,
            Some(left - Vec2::X * 45.0),
            0.0,
            false,
            true,
        );
        motion.step(
            room(),
            SIZE,
            HOME,
            Some(left + Vec2::X * 3.0),
            0.016,
            false,
            true,
        );
        motion.step(
            room(),
            SIZE,
            HOME,
            Some(right + Vec2::X * 80.0),
            0.032,
            false,
            true,
        );
        let mut pos = HOME;
        for frame in 0..24 {
            let cursor = right + Vec2::X * (50.0 - frame as f32 * 4.0);
            pos = motion.step(
                room(),
                SIZE,
                pos,
                Some(cursor),
                0.09 + frame as f64 * 0.016,
                false,
                true,
            );
        }
        assert!(pos.x < HOME.x - 5.0);
    }

    #[test]
    fn a_reachable_desktop_edge_rebounds_once_and_settles() {
        let work = Rect::from_min_max(Pos2::ZERO, pos2(640.0, 720.0));
        let edge = work.right() - SIZE.x;
        let left = spot(HOME, -Vec2::X);
        let mut motion = EdgeBounce::default();
        let mut pos = HOME;
        let mut samples = Vec::new();
        for frame in 0..80 {
            let clock = frame as f64 * 0.008;
            let gap = (60.0 - frame as f32 * 2.0).max(-44.0);
            pos = motion.step(
                work,
                SIZE,
                pos,
                Some(left - Vec2::X * gap),
                clock,
                false,
                true,
            );
            samples.push(pos);
        }
        assert!(samples.windows(2).any(|p| p[1].x - p[0].x > 1.0));
        let max_x = samples.iter().map(|p| p.x).fold(HOME.x, f32::max);
        assert!((max_x - edge).abs() < 4.0, "max_x={max_x}");
        assert!(
            pos.x < max_x - 8.0,
            "position {pos:?} never rebounded from {max_x}"
        );
        assert!(
            samples.windows(2).all(|p| p[0].distance(p[1]) < 22.0),
            "flight jumped between frames"
        );
        assert!(samples.iter().all(|p| p.x <= edge && p.x >= 0.0));
        assert!(samples[samples.len() - 10..]
            .iter()
            .all(|p| p.distance(pos) < 0.01));
    }

    #[test]
    fn stationary_pointer_does_not_build_escape_pressure() {
        let mut motion = EdgeBounce::default();
        let contact = spot(HOME, -Vec2::X);
        let mut pos = HOME;
        for frame in 0..80 {
            let gap = (42.0 - frame as f32 * 4.0).max(4.0);
            pos = motion.step(
                room(),
                SIZE,
                pos,
                Some(contact - Vec2::X * gap),
                frame as f64 * 0.016,
                false,
                true,
            );
            assert_eq!(pos, HOME);
        }
        assert!(motion.dent(local_rect()).is_some());
    }

    #[test]
    fn intentional_click_while_compressing_holds_position_on_release() {
        let mut motion = EdgeBounce::default();
        let contact = spot(HOME, -Vec2::X);
        let mut pos = HOME;
        for frame in 0..11 {
            let cursor = contact - Vec2::X * (44.0 - frame as f32 * 4.0);
            pos = motion.step(
                room(),
                SIZE,
                pos,
                Some(cursor),
                frame as f64 * 0.016,
                false,
                true,
            );
        }
        assert_eq!(pos, HOME);
        assert!(motion
            .dent(local_rect())
            .is_some_and(|dent| dent.depth > 30.0));
        for frame in 11..30 {
            let cursor = contact + Vec2::X * (frame as f32 - 9.0);
            pos = motion.step(
                room(),
                SIZE,
                pos,
                Some(cursor),
                frame as f64 * 0.016,
                frame < 14,
                true,
            );
            assert_eq!(pos, HOME);
        }
        assert!(motion.dent(local_rect()).is_none());
    }

    #[test]
    fn quick_arrival_catches_an_already_flying_lantern_in_place() {
        let mut motion = EdgeBounce::default();
        let left = spot(HOME, -Vec2::X);
        let mut pos = HOME;
        let mut time = 0.0;
        for frame in 0..30 {
            time = frame as f64 * 0.016;
            let cursor = left - Vec2::X * (50.0 - frame as f32 * 4.0);
            pos = motion.step(room(), SIZE, pos, Some(cursor), time, false, true);
            if pos.distance(HOME) > 1.0 {
                break;
            }
        }
        assert!(pos.distance(HOME) > 1.0);
        let from_right = spot(pos, Vec2::X) + Vec2::X * 76.0;
        pos = motion.step(
            room(),
            SIZE,
            pos,
            Some(from_right),
            time + 0.016,
            false,
            true,
        );
        let caught_at = pos;
        let into_card = spot(pos, Vec2::X) - Vec2::X * 3.0;
        pos = motion.step(
            room(),
            SIZE,
            pos,
            Some(into_card),
            time + 0.032,
            false,
            true,
        );
        assert_eq!(pos, caught_at);
        pos = motion.step(
            room(),
            SIZE,
            pos,
            Some(into_card),
            time + 0.170,
            false,
            true,
        );
        assert_eq!(pos, caught_at);
    }

    #[test]
    fn interaction_and_disabled_motion_hold_position_inside_new_bounds() {
        let mut motion = EdgeBounce::default();
        let compact = Rect::from_min_max(pos2(20.0, 10.0), pos2(240.0, 118.0));
        let anchor = compact.min;
        assert_eq!(
            motion.step(compact, SIZE, HOME, Some(HOME), 0.0, true, true),
            anchor
        );
        assert!(motion.dent(local_rect()).is_none());
        assert_eq!(
            motion.step(compact, SIZE, HOME, Some(HOME), 0.02, false, false),
            anchor
        );
        assert!(motion.dent(local_rect()).is_none());
    }
}
