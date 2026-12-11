use eframe::egui::{pos2, vec2, Pos2, Rect, Vec2};

use super::{rounded_rect_sdf, CARD_RADIUS};

const RETREAT_REACH: f32 = 60.0;
const CATCH_REACH: f32 = 82.0;
const REARM_REACH: f32 = 96.0;
const CATCH_SPEED: f32 = 560.0;
const CATCH_INWARD_SPEED: f32 = 300.0;
const INWARD_STEP: f32 = 0.15;
const FLIGHT_TIME: f64 = 0.14;
const SETTLE_TIME: f64 = 0.045;
const EDGE_TRAVEL_LIMIT: f32 = 100.0;
const GLIDE_DISTANCE: f32 = 82.0;

#[derive(Default)]
pub(super) struct EdgeBounce {
    geometry: Option<(Rect, Vec2)>,
    previous: Option<(f64, Option<Pos2>)>,
    state: State,
}

#[derive(Default)]
enum State {
    #[default]
    Ready,
    Caught,
    Flying(Flight),
    Settling {
        until: f64,
    },
}

struct Flight {
    started: f64,
    from: Pos2,
    impact: Option<Pos2>,
    to: Pos2,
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
        if interactive {
            self.state = State::Caught;
            return current;
        }
        let Some(cursor) = cursor else {
            self.state = State::Ready;
            return current;
        };
        let local = Rect::from_min_size(Pos2::ZERO, size).shrink(1.0);
        if elapsed == 0.0 || !local.is_positive() {
            return current;
        }

        let (distance, _, normal) =
            rounded_rect_sdf(local, CARD_RADIUS, Pos2::ZERO + (cursor - current));
        let (inward, speed) = old_cursor.map_or((0.0, 0.0), |old| {
            let delta = cursor - old;
            let old_distance = rounded_rect_sdf(local, CARD_RADIUS, Pos2::ZERO + (old - current)).0;
            let closing = old_distance - distance;
            let arrived_inside = old_distance > 0.0 && distance <= 0.0;
            let directed_inward = -normal.dot(delta) > INWARD_STEP;
            (
                if directed_inward || arrived_inside {
                    closing
                } else {
                    0.0
                },
                delta.length() / elapsed,
            )
        });
        if distance <= CATCH_REACH && speed >= CATCH_SPEED && inward / elapsed >= CATCH_INWARD_SPEED
        {
            self.state = State::Caught;
        }

        match &self.state {
            State::Caught => {
                if distance > REARM_REACH {
                    self.state = State::Ready;
                }
                return current;
            }
            State::Flying(flight) => {
                if elapsed > 0.105 {
                    self.state = State::Settling {
                        until: time + SETTLE_TIME,
                    };
                    return current;
                }
                let (next, finished) = flight.sample(time);
                if finished {
                    self.state = State::Settling {
                        until: time + SETTLE_TIME,
                    };
                }
                return next;
            }
            State::Settling { until } if time < *until => return current,
            State::Settling { .. } | State::Ready => {}
        }

        // Repeated integer cursor positions and a pause have the same effect:
        // do not initiate another flight. A fresh inward sample alone is enough.
        if distance > 0.0 && distance <= RETREAT_REACH && inward > INWARD_STEP && elapsed <= 0.105 {
            if let Some(flight) = Flight::new(current, -normal, bounds, time) {
                self.state = State::Flying(flight);
            }
        }
        current
    }
}

impl Flight {
    fn new(from: Pos2, away: Vec2, bounds: Rect, started: f64) -> Option<Self> {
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
                (reflected + along * 0.40).normalized() * (14.0 + distance * 0.30).min(44.0);
            let target = clamp_to(hit + rebound, bounds);
            // Keep clearance along the approach normal even on a very short
            // trip to a wall; the rebound must not lunge back toward the mouse.
            let hit_clearance = (hit - from).dot(away);
            let target_clearance = (target - from).dot(away);
            let min_clearance = 0.20 * hit_clearance;
            let to = if target_clearance < min_clearance {
                hit.lerp(
                    target,
                    (hit_clearance - min_clearance) / (hit_clearance - target_clearance),
                )
            } else {
                target
            };
            (Some(hit), to)
        } else {
            (None, glide_target(from, away, bounds))
        };
        (impact.is_some() || from.distance(to) >= 1.0).then_some(Self {
            started,
            from,
            impact,
            to,
        })
    }

    fn sample(&self, time: f64) -> (Pos2, bool) {
        const IMPACT: f32 = 0.61;
        let progress = ((time - self.started) / FLIGHT_TIME).clamp(0.0, 1.0) as f32;
        let position = match self.impact {
            Some(hit) if progress < IMPACT => self.from.lerp(hit, (progress / IMPACT).powi(2)),
            Some(hit) => {
                let rebound = (progress - IMPACT) / (1.0 - IMPACT);
                hit.lerp(self.to, 1.0 - (1.0 - rebound).powi(2))
            }
            None => self
                .from
                .lerp(self.to, progress * progress * (3.0 - 2.0 * progress)),
        };
        (position, progress >= 1.0)
    }
}

fn glide_target(from: Pos2, away: Vec2, bounds: Rect) -> Pos2 {
    let direct = clamp_to(from + away * GLIDE_DISTANCE, bounds);
    if from.distance(direct) >= 16.0 {
        return direct;
    }
    // A card dragged against the wall can still slip sideways. Try both
    // tangents and favor the open one, while keeping the retreat away from the mouse.
    let tangent = vec2(-away.y, away.x);
    [
        direct,
        clamp_to(direct + tangent * GLIDE_DISTANCE, bounds),
        clamp_to(direct - tangent * GLIDE_DISTANCE, bounds),
    ]
    .into_iter()
    .filter(|candidate| (*candidate - from).dot(away) >= -0.001)
    .max_by(|a, b| from.distance_sq(*a).total_cmp(&from.distance_sq(*b)))
    .unwrap_or(direct)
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

fn clamp_to(pos: Pos2, bounds: Rect) -> Pos2 {
    pos2(
        pos.x.clamp(bounds.left(), bounds.right()),
        pos.y.clamp(bounds.top(), bounds.bottom()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn step(motion: &mut EdgeBounce, pos: Pos2, cursor: Pos2, time: f64) -> Pos2 {
        motion.step(room(), SIZE, pos, Some(cursor), time, false, true)
    }

    #[test]
    fn slow_approaches_retreat_before_touching_from_every_direction() {
        for outward in directions() {
            let mut motion = EdgeBounce::default();
            let mut pos = HOME;
            let contact = spot(pos, outward);
            let mut flight_started = None;
            for frame in 0..30 {
                let gap = 80.0 - frame as f32 * 4.0;
                pos = step(
                    &mut motion,
                    pos,
                    contact + outward * gap,
                    frame as f64 * 0.016,
                );
                if pos.distance(HOME) > 0.15 {
                    flight_started = Some(gap);
                    break;
                }
            }
            let gap = flight_started.unwrap_or_else(|| panic!("never retreated for {outward:?}"));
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
            let mut motion = EdgeBounce::default();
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
        let mut motion = EdgeBounce::default();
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
            "the first flight never rearmed for continued pursuit: {pos:?}"
        );
    }

    #[test]
    fn fast_arrival_catches_early_and_holds_from_eight_directions() {
        for outward in directions() {
            let mut motion = EdgeBounce::default();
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
    fn fast_arrival_stops_a_flight_before_the_controls_are_reached() {
        let mut motion = EdgeBounce::default();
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
        let mut motion = EdgeBounce::default();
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
        let mut motion = EdgeBounce::default();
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
    fn a_reachable_desktop_edge_rebounds_once_and_settles() {
        let work = Rect::from_min_max(Pos2::ZERO, pos2(640.0, 720.0));
        let edge = work.right() - SIZE.x;
        let left = left_spot(HOME);
        let mut motion = EdgeBounce::default();
        let mut pos = HOME;
        let mut samples = Vec::new();
        for frame in 0..70 {
            let clock = frame as f64 * 0.008;
            let gap = 78.0 - (frame as f32 * 2.0).min(36.0);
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
        let max_x = samples.iter().map(|p| p.x).fold(HOME.x, f32::max);
        assert!((max_x - edge).abs() < 4.0, "max_x={max_x}");
        assert!(pos.x < max_x - 8.0 && pos.x > HOME.x);
        assert!(
            samples.windows(2).all(|p| p[0].distance(p[1]) < 22.0),
            "flight jumped between frames"
        );
        assert!(samples.iter().all(|p| p.x <= edge && p.x >= 0.0));
        assert!(samples[samples.len() - 10..]
            .iter()
            .all(|p| p.distance(pos) < 0.01));

        let first = samples
            .iter()
            .position(|p| p.distance(HOME) > 0.01)
            .unwrap();
        let last = samples
            .iter()
            .rposition(|p| p.distance(pos) > 0.01)
            .unwrap();
        assert!((last + 1 - first) as f64 * 0.008 <= 0.15);
    }

    #[test]
    fn slow_head_on_approach_to_a_card_flush_with_a_wall_slides_toward_open_space() {
        let work = room();
        let origin = pos2(work.right() - SIZE.x, 14.0);
        let contact = left_spot(origin);
        let mut motion = EdgeBounce::default();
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
        let mut motion = EdgeBounce::default();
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
        let mut motion = EdgeBounce::default();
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
}
