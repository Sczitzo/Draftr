//! Physical edges only. No timers on other threads, no speculative paste or mic start.
use std::time::{Duration, Instant};

const WINDOW: Duration = Duration::from_millis(220);
const HOLD: Duration = Duration::from_millis(150);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Session {
    Idle(u64),
    Recording(u64),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Action<T> {
    Start(T, bool),
    Finish(u64, bool),
    Cancel(u64),
    Menu,
}

#[derive(Default)]
pub(crate) enum Gesture<T> {
    #[default]
    Ready,
    Counting {
        session: Session,
        target: Option<T>,
        count: u8,
        pressed: bool,
        since: Instant,
    },
    Holding(u64),
    WaitRelease,
}

impl<T: Copy + Eq> Gesture<T> {
    pub(crate) fn interrupt(&mut self, pending: &mut Option<u64>) -> Option<u64> {
        let queued = pending.take();
        match std::mem::take(self) {
            Self::Holding(generation) => Some(generation),
            _ => queued,
        }
    }

    pub(crate) fn shortcut(
        &self,
        keys: &[bool; 256],
        before: &[bool; 256],
        edge: bool,
        trigger: i32,
    ) -> bool {
        // Once the user has let go, typing is no longer a chord with the stop key.
        if !edge
            && matches!(
                self,
                Self::Counting {
                    session: Session::Recording(_),
                    pressed: false,
                    ..
                }
            )
        {
            return false;
        }
        keys.iter().enumerate().any(|(key, &held)| {
            // AltGr can synthesize Left Ctrl alongside Right Alt.
            let altgr_ctrl = trigger == 0xa5 && key == 0xa2;
            held && key != 0x1b
                && !altgr_ctrl
                && (!before[key] || matches!(trigger, 0xa1 | 0xa3 | 0xa5))
        })
    }

    pub(crate) fn busy(&self) -> bool {
        !matches!(self, Self::Ready)
    }

    pub(crate) fn step(
        &mut self,
        now: Instant,
        session: Session,
        target: Option<T>,
        edge: bool,
        down: bool,
        abort: bool,
    ) -> Option<Action<T>> {
        use Action::*;
        use Session::*;
        let previous = std::mem::take(self);
        if abort {
            if down {
                *self = Self::WaitRelease;
            }
            return match previous {
                Self::Holding(generation) => Some(Cancel(generation)),
                _ => None,
            };
        }
        let (count, since) = match previous {
            Self::Holding(generation) => {
                if down {
                    *self = Self::Holding(generation);
                    return None;
                }
                // A release can be queued before the engine has started the mic.
                return Some(Finish(generation, false));
            }
            Self::WaitRelease => {
                if down {
                    *self = Self::WaitRelease;
                }
                return None;
            }
            Self::Ready if edge => (0, now),
            Self::Ready => return None,
            Self::Counting {
                session: initial,
                target: first,
                count,
                pressed,
                since,
            } => {
                if initial != session || (matches!(session, Idle(_)) && first != target) {
                    if down {
                        *self = Self::WaitRelease;
                    }
                    return None;
                }
                if pressed {
                    (count, since)
                } else if count == 1
                    && matches!(session, Idle(_))
                    && edge
                    && now.duration_since(since) >= WINDOW
                {
                    (0, now)
                } else if now.duration_since(since) >= WINDOW {
                    if down {
                        *self = Self::WaitRelease;
                    }
                    return match (session, count) {
                        (Idle(_), 2) => first.map(|t| Start(t, true)),
                        (Recording(generation), 1) => Some(Finish(generation, false)),
                        _ => None,
                    };
                } else if edge {
                    (count, now)
                } else {
                    *self = Self::Counting {
                        session,
                        target,
                        count,
                        pressed: false,
                        since,
                    };
                    return None;
                }
            }
        };
        if down {
            if let Idle(generation) = session {
                if count == 0 && now.duration_since(since) >= HOLD {
                    *self = if target.is_some() {
                        Self::Holding(generation + 1)
                    } else {
                        Self::WaitRelease
                    };
                    return target.map(|t| Start(t, false));
                }
            }
            *self = Self::Counting {
                session,
                target,
                count,
                pressed: true,
                since,
            };
            return None;
        }
        match (session, count + 1) {
            (Idle(_), 3) => Some(Menu),
            (Recording(generation), 2) => Some(Finish(generation, true)),
            (_, count) => {
                *self = Self::Counting {
                    session,
                    target,
                    count,
                    pressed: false,
                    since: now,
                };
                None
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;
    use Session::*;

    fn tap(
        m: &mut Gesture<u32>,
        at: Instant,
        session: Session,
        target: u32,
    ) -> Option<Action<u32>> {
        assert_eq!(m.step(at, session, Some(target), true, true, false), None);
        // Auto-repeat must not advance the count.
        assert_eq!(
            m.step(at + ms(10), session, Some(target), true, true, false),
            None
        );
        m.step(at + ms(35), session, Some(target), false, false, false)
    }

    const fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn smart_taps_stress_dispatches_one_choice_per_recording() {
        for i in 0..100_000 {
            let mut m = Gesture::default();
            let start = Instant::now();
            let gap = ms(1 + i % 219);
            let second = start + ms(35) + gap;
            let end = second + ms(35) + WINDOW;
            assert_eq!(tap(&mut m, start, Idle(i), 1), None);
            assert_eq!(tap(&mut m, second, Idle(i), 1), None);
            assert_eq!(
                m.step(end, Idle(i), Some(1), false, false, false),
                Some(Start(1, true))
            );
            let session = Recording(i + 1);
            let finish = end + ms(400);
            assert_eq!(tap(&mut m, finish, session, 1), None);
            let plain = i % 2 == 0;
            let result = if plain {
                tap(&mut m, finish + ms(35) + gap, session, 1)
            } else {
                m.step(
                    finish + ms(35) + WINDOW,
                    session,
                    Some(1),
                    false,
                    false,
                    false,
                )
            };
            assert_eq!(result, Some(Finish(i + 1, plain)));
            assert_eq!(
                m.step(finish + ms(700), session, Some(1), false, false, false),
                None
            );
        }
    }

    #[test]
    fn smart_taps_cancel_on_escape_chords_focus_or_generation_changes() {
        let t = Instant::now();
        for (session, target, abort) in
            [(Idle(7), 2, false), (Idle(8), 1, false), (Idle(7), 1, true)]
        {
            let mut m = Gesture::default();
            tap(&mut m, t, Idle(7), 1);
            tap(&mut m, t + ms(100), Idle(7), 1);
            assert_eq!(
                m.step(t + ms(400), session, Some(target), false, false, abort),
                None
            );
        }
        let mut m = Gesture::default();
        tap(&mut m, t, Recording(4), 1);
        assert_eq!(
            m.step(t + ms(400), Recording(5), Some(1), false, false, false),
            None
        );
        assert_eq!(
            m.step(t + ms(500), Recording(5), Some(1), true, true, false),
            None
        );
        assert_eq!(
            m.step(t + ms(520), Recording(5), Some(1), false, false, true),
            None
        );
        assert_eq!(
            m.step(t + ms(900), Recording(5), Some(1), false, false, false),
            None
        );
    }

    #[test]
    fn smart_taps_idle_triple_opens_only_menu_and_hold_finishes_clean() {
        let t = Instant::now();
        let mut m = Gesture::default();
        tap(&mut m, t, Idle(1), 1);
        tap(&mut m, t + ms(100), Idle(1), 1);
        assert_eq!(tap(&mut m, t + ms(200), Idle(1), 1), Some(Menu));
        assert_eq!(
            m.step(t + ms(500), Idle(1), Some(1), false, false, false),
            None
        );
        assert_eq!(
            m.step(t + ms(600), Idle(1), Some(1), true, true, false),
            None
        );
        assert_eq!(
            m.step(t + ms(760), Idle(1), Some(1), false, true, false),
            Some(Start(1, false))
        );
        assert_eq!(
            m.step(t + ms(800), Recording(2), Some(1), false, false, false),
            Some(Finish(2, false))
        );
    }

    #[test]
    fn smart_taps_hold_cancel_and_unverified_target_never_dispatch_finish() {
        let t = Instant::now();
        let mut m = Gesture::<u32>::default();
        for target in [None, Some(3)] {
            assert_eq!(m.step(t, Idle(10), target, true, true, false), None);
            assert_eq!(
                m.step(t + HOLD, Idle(10), target, false, true, false),
                target.map(|t| Start(t, false))
            );
            assert_eq!(
                m.step(t + ms(200), Idle(10), target, false, true, true),
                target.map(|_| Cancel(11))
            );
            assert_eq!(
                m.step(t + ms(300), Idle(10), target, false, false, false),
                None
            );
            assert!(!m.busy());
        }
    }

    #[test]
    fn smart_taps_single_idle_expires_and_delayed_second_tap_starts_a_new_sequence() {
        let t = Instant::now();
        let mut m = Gesture::default();
        tap(&mut m, t, Idle(1), 1);
        tap(&mut m, t + ms(260), Idle(1), 1);
        tap(&mut m, t + ms(380), Idle(1), 1);
        assert_eq!(
            m.step(t + ms(650), Idle(1), Some(1), false, false, false),
            Some(Start(1, true))
        );
    }

    #[test]
    fn smart_startup_cancellation_targets_only_queued_generation() {
        let mut m = Gesture::<u32>::Holding(9);
        let mut pending = None;
        assert_eq!(m.interrupt(&mut pending), Some(9));
        assert_eq!(m.interrupt(&mut pending), None);
        pending = Some(11);
        assert_eq!(m.interrupt(&mut pending), Some(11));
        assert_eq!(m.interrupt(&mut pending), None);
    }

    #[test]
    fn smart_standalone_modifiers_reject_same_poll_chords() {
        let m = Gesture::<u32>::default();
        for (modifier, key) in [(0xa1, 0x41), (0xa5, 0x09), (0xa3, 0x56)] {
            let mut chord = [false; 256];
            chord[key] = true;
            assert!(m.shortcut(&chord, &chord, true, modifier));
        }
    }

    #[test]
    fn smart_chord_guard_stops_ctrl_c_but_allows_typing_after_stop() {
        let mut keys = [false; 256];
        keys[0x43] = true;
        let mut m = Gesture::default();
        assert!(m.shortcut(&keys, &keys, true, 0xa3));
        for key in [0x56, 0x58, 0x41, 0x5a] {
            let mut chord = [false; 256];
            chord[key] = true;
            assert!(m.shortcut(&chord, &chord, true, 0xa3));
        }
        let t = Instant::now();
        tap(&mut m, t, Recording(7), 1);
        assert!(!m.shortcut(&keys, &[false; 256], false, 0xa3));
        assert_eq!(
            m.step(t + ms(400), Recording(7), None, false, false, false),
            Some(Finish(7, false))
        );
    }
}
