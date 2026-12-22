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
    Menu(Option<T>),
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
        let (count, since, first_target) = match previous {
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
            Self::Ready if edge => (0, now, target),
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
                    (count, since, first)
                } else if count == 1
                    && matches!(session, Idle(_))
                    && edge
                    && now.duration_since(since) >= WINDOW
                {
                    (0, now, target)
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
                    (count, now, first)
                } else {
                    *self = Self::Counting {
                        session,
                        target: first,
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
                    *self = if first_target.is_some() {
                        Self::Holding(generation + 1)
                    } else {
                        Self::WaitRelease
                    };
                    return first_target.map(|t| Start(t, false));
                }
            }
            *self = Self::Counting {
                session,
                target: first_target,
                count,
                pressed: true,
                since,
            };
            return None;
        }
        match (session, count + 1) {
            (Idle(_), 3) => Some(Menu(first_target)),
            (Recording(generation), 2) => Some(Finish(generation, true)),
            (_, count) => {
                *self = Self::Counting {
                    session,
                    target: first_target,
                    count,
                    pressed: false,
                    since: now,
                };
                None
            }
        }
    }
}

// Only the active recording's configured finish key and its timing are retained.
#[derive(Default, Clone, Copy)]
pub(crate) struct FinishTiming {
    binding: Option<(u64, u32)>,
    state: TapTiming,
}

#[derive(Default, Clone, Copy)]
enum TapTiming {
    #[default]
    Idle,
    Down,
    Accepted,
    Released(u32),
    SecondDown(u32),
    Complete(u32),
    Closed,
}

impl FinishTiming {
    pub(crate) fn arm(&mut self, binding: Option<(u64, u32)>) {
        if self.binding != binding {
            *self = Self { binding, ..Self::default() };
        }
    }

    pub(crate) fn observe(&mut self, key: u32, down: bool, tick: u32) {
        use TapTiming::*;
        let Some((_, trigger)) = self.binding else { return };
        if key != trigger {
            if down && !matches!(self.state, Idle | Complete(_)) {
                self.state = Closed;
            }
            return;
        }
        self.state = match (self.state, down) {
            (Idle, true) => Down,
            (Down, false) => Idle,
            (Accepted, false) => Released(tick),
            (Released(up), true) if tick.wrapping_sub(up) < WINDOW.as_millis() as u32 => SecondDown(tick),
            (Released(_), true) => Closed,
            (SecondDown(tick), false) => Complete(tick),
            (state, _) => state,
        };
    }

    // Only a first press accepted by normal polling can acquire a timestamped second tap.
    pub(crate) fn accept_first(&mut self) {
        self.state = if matches!(self.state, TapTiming::Down) {
            TapTiming::Accepted
        } else {
            TapTiming::Closed
        };
    }

    /// Polling can miss a release or run after the 220 ms deadline. Only
    /// refine an already active finish. True means both keys were released
    /// before subsequent typing. Never initiate recording or delivery.
    pub(crate) fn reconcile<T>(&mut self, gesture: &mut Gesture<T>, session: Session, now: u32) -> bool {
        let (TapTiming::SecondDown(second) | TapTiming::Complete(second)) = self.state else { return false };
        let complete = matches!(self.state, TapTiming::Complete(_));
        self.state = TapTiming::Closed;
        let Some((generation, _)) = self.binding else { return false };
        if session != Session::Recording(generation) || now.wrapping_sub(second) > 1500 {
            return false;
        }
        if let Gesture::Counting { session: active, pressed, count, .. } = gesture {
            if *active == session {
                // step() still checks cancellation and waits for key-up.
                *count = 1;
                *pressed = true;
                return complete;
            }
        }
        false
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
        assert_eq!(
            tap(&mut m, t + ms(200), Idle(1), 1),
            Some(Menu(Some(1)))
        );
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
    fn triple_tap_preserves_first_tap_target_for_action_pill() {
        let t = Instant::now();
        let mut m = Gesture::default();
        assert_eq!(tap(&mut m, t, Idle(4), 99), None);
        assert_eq!(tap(&mut m, t + ms(90), Idle(4), 99), None);
        assert_eq!(tap(&mut m, t + ms(180), Idle(4), 99), Some(Menu(Some(99))));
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

#[cfg(test)]
mod delayed_finish_tests {
    use super::*;

    #[test]
    fn smart_finish_uses_the_second_press_time_when_polling_stalls() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        for missed_release in [false, true] {
            let mut g = Gesture::<u32>::default();
            let session = Session::Recording(17);
            let mut timing = FinishTiming::default();
            timing.arm(Some((17, 163)));
            timing.observe(163, true, 0);
            timing.accept_first();
            assert_eq!(g.step(at(0), session, None, true, true, false), None);
            timing.observe(163, false, 63);
            if !missed_release {
                assert_eq!(g.step(at(63), session, None, false, false, false), None);
            }
            timing.observe(163, true, 128);
            timing.observe(163, false, 1027);
            timing.observe(65, true, 1030);
            let mut keys = [false; 256];
            keys[65] = true;
            let typing = timing.reconcile(&mut g, session, 1035);
            assert!(typing || !g.shortcut(&keys, &[false; 256], false, 163));
            assert_eq!(g.step(at(1035), session, None, false, false, false), Some(Action::Finish(17, true)));
            assert_eq!(g.step(at(1300), session, None, false, false, false), None);
        }
    }

    #[test]
    fn smart_timing_rejects_stale_chords_repeats_and_session_changes() {
        for reason in ["late", "chord", "repeat", "changed", "expired", "abort", "held"] {
            let mut t = FinishTiming::default();
            let mut g = Gesture::<u32>::default();
            let session = Session::Recording(3);
            let start = Instant::now();
            t.arm(Some((3, 163)));
            t.observe(163, true, u32::MAX - 80);
            t.accept_first();
            g.step(start, session, None, true, true, false);
            if reason != "repeat" {
                t.observe(163, false, u32::MAX - 20);
            }
            g.step(start + Duration::from_millis(60), session, None, false, false, false);
            if reason == "chord" { t.observe(67, true, 5); }
            t.observe(163, true, if reason == "late" { 199 } else { 20 });
            if reason == "changed" { t.arm(Some((4, 163))); }
            t.reconcile(&mut g, session, if reason == "expired" { 2000 } else { 500 });
            let now = start + Duration::from_millis(600);
            let result = g.step(now, session, None, false, reason == "held", reason == "abort");
            match reason {
                "abort" => assert_eq!(result, None),
                "held" => {
                    assert_eq!(result, None);
                    assert_eq!(g.step(now, session, None, false, false, false), Some(Action::Finish(3, true)));
                }
                _ => assert_eq!(result, Some(Action::Finish(3, false)), "{reason}"),
            }
        }
    }

    #[test]
    fn smart_finish_latches_only_the_next_press_and_keeps_it_after_typing() {
        for timely in [true, false] {
            let mut t = FinishTiming::default();
            let mut g = Gesture::<u32>::default();
            let session = Session::Recording(3);
            let start = Instant::now();
            t.arm(Some((3, 163)));
            t.observe(163, true, 0);
            t.accept_first();
            g.step(start, session, None, true, true, false);
            t.observe(163, false, 60);
            g.step(start + Duration::from_millis(60), session, None, false, false, false);
            if timely {
                t.observe(163, true, 120);
                t.observe(163, false, 170);
                t.observe(65, true, 180);
            } else {
                t.observe(163, true, 500);
                t.observe(163, false, 550);
                t.observe(163, true, 600);
            }
            t.reconcile(&mut g, session, 700);
            assert_eq!(g.step(start + Duration::from_millis(700), session, None, false, false, false),
                Some(Action::Finish(3, timely)));
        }
    }
}
