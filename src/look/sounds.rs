//! The two redesigns' own sounds: short recordings of glass, wood and clay (credits in `NOTICE.md`).
//!
//! `audio.rs` plays them. Original keeps its four sound packs and never uses these.
use super::Room;
use crate::{audio::Cue, look_style::Look};
use std::{
    f32::consts::TAU,
    sync::atomic::{AtomicUsize, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sound {
    Start,
    Stop,
    Cancel,
    Error,
    Done,
    Missed,
    Tap,
    Room(Room),
    /// A new style was picked.
    Yes,
}

impl From<Cue> for Sound {
    fn from(cue: Cue) -> Self {
        match cue {
            Cue::Start => Self::Start,
            Cue::Stop => Self::Stop,
            Cue::Cancel => Self::Cancel,
            Cue::Error => Self::Error,
            Cue::Copied => Self::Done,
            Cue::DeliveryMissed => Self::Missed,
        }
    }
}

/// Every take of one sound: Command deck's first, then the Line's.
macro_rules! takes {
    ($($name:literal),+) => {{
        const DECK: &[&[u8]] = &[$(include_bytes!(concat!("../../assets/sounds/deck-", $name, ".wav"))),+];
        const LINE: &[&[u8]] = &[$(include_bytes!(concat!("../../assets/sounds/line-", $name, ".wav"))),+];
        [DECK, LINE]
    }};
}

fn takes(look: Look, sound: Sound) -> &'static [&'static [u8]] {
    let both = match sound {
        Sound::Start => takes!("on"),
        Sound::Stop => takes!("mic"),
        Sound::Cancel => takes!("drop"),
        Sound::Error => takes!("close"),
        Sound::Done => takes!("done", "done-2"),
        Sound::Missed => takes!("oops"),
        Sound::Tap => takes!("tap", "tap-2", "tap-3", "tap-4"),
        Sound::Room(_) => takes!("room", "room-2", "room-3"),
        Sound::Yes => takes!("yes"),
    };
    both[usize::from(look == Look::Line)]
}

/// The microphone is open by now, so the start sound is as short as Original's.
const START_SECS: f32 = 0.18;

/// Each room has its own note. All five belong to one scale.
fn speed(sound: Sound) -> f32 {
    match sound {
        Sound::Room(Room::Talk | Room::Meet) => 0.8,
        Sound::Room(Room::Keep) => 0.889,
        Sound::Room(Room::Teach) => 1.185,
        // A click is never exactly the same twice, so it doesn't nag.
        Sound::Tap => {
            let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.subsec_micros());
            0.985 + (now % 1000) as f32 * 0.00003
        }
        _ => 1.0,
    }
}

/// One sound, ready for a speaker that runs at `rate`. Night plays a little softer and rounder.
pub fn render(look: Look, night: bool, sound: Sound, rate: f32) -> Vec<[f32; 2]> {
    static TURN: AtomicUsize = AtomicUsize::new(0);
    let takes = takes(look, sound);
    let Some((from, clip)) = read(takes[TURN.fetch_add(1, Ordering::Relaxed) % takes.len()]) else {
        return Vec::new();
    };
    let step = from / rate * speed(sound);
    let mut out: Vec<[f32; 2]> = (0..(clip.len() as f32 / step) as usize)
        .map(|i| {
            let at = i as f32 * step;
            let (a, t) = (at as usize, at.fract());
            let b = clip[(a + 1).min(clip.len() - 1)];
            let a = clip[a.min(clip.len() - 1)];
            [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
        })
        .collect();
    if night {
        soften(&mut out, rate);
    }
    if sound == Sound::Start {
        out.truncate((START_SECS * rate) as usize);
        let fade = (0.05 * rate) as usize;
        let len = out.len();
        for (i, s) in out.iter_mut().skip(len.saturating_sub(fade)).enumerate() {
            let left = 1.0 - (i + 1) as f32 / fade as f32;
            s[0] *= left;
            s[1] *= left;
        }
    }
    out
}

/// A gentle low-pass at 2,200 Hz, a fifth quieter.
fn soften(out: &mut [[f32; 2]], rate: f32) {
    let w = TAU * 2200.0 / rate;
    let alpha = w.sin() / (2.0 * 1.047);
    let a0 = 1.0 + alpha;
    let (b1, a1, a2) = ((1.0 - w.cos()) / a0, -2.0 * w.cos() / a0, (1.0 - alpha) / a0);
    for side in 0..2 {
        let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
        for s in out.iter_mut() {
            let x = s[side] * 0.8;
            let y = b1 * 0.5 * (x + x2) + b1 * x1 - a1 * y1 - a2 * y2;
            (x2, x1, y2, y1) = (x1, x, y1, y);
            s[side] = y;
        }
    }
}

/// Reads a 16-bit stereo WAV: its sample rate and its samples.
fn read(wav: &[u8]) -> Option<(f32, Vec<[f32; 2]>)> {
    let u32_at = |i: usize| wav.get(i..i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    if wav.get(..4)? != b"RIFF" || wav.get(8..12)? != b"WAVE" {
        return None;
    }
    let (mut at, mut rate) = (12, None);
    loop {
        let (name, size) = (wav.get(at..at + 4)?, u32_at(at + 4)? as usize);
        let body = wav.get(at + 8..(at + 8).checked_add(size)?)?;
        match name {
            b"fmt " => {
                // Plain samples, two channels, 16 bits each.
                if body.get(..4)? != [1, 0, 2, 0] || body.get(14..16)? != [16, 0] {
                    return None;
                }
                rate = u32_at(at + 12);
            }
            b"data" => {
                let side = |b: &[u8]| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0;
                let clip: Vec<_> = body.chunks_exact(4).map(|f| [side(&f[..2]), side(&f[2..])]).collect();
                return (!clip.is_empty()).then_some((rate? as f32, clip));
            }
            _ => {}
        }
        at += 8 + size + size % 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOOKS: [Look; 2] = [Look::CommandDeck, Look::Line];

    fn all() -> Vec<Sound> {
        let rooms = [Room::Talk, Room::Write, Room::Meet, Room::Keep, Room::Teach].map(Sound::Room);
        let rest = [Sound::Start, Sound::Stop, Sound::Cancel, Sound::Error, Sound::Done, Sound::Missed, Sound::Tap, Sound::Yes];
        rooms.into_iter().chain(rest).collect()
    }

    fn loudest(s: &[[f32; 2]]) -> f32 {
        s.iter().flatten().fold(0.0, |m, v| m.max(v.abs()))
    }

    #[test]
    fn every_recording_plays_softly_and_ends_in_silence() {
        for look in LOOKS {
            for sound in all() {
                for take in takes(look, sound) {
                    assert_eq!(read(take).expect("a 16-bit stereo WAV").0, 48_000.0, "{look:?} {sound:?}");
                }
                for (night, rate) in [(false, 48_000.0), (true, 48_000.0), (false, 44_100.0), (true, 96_000.0)] {
                    let s = render(look, night, sound, rate);
                    let peak = loudest(&s);
                    assert!((0.03..0.4).contains(&peak), "{look:?} {sound:?} night={night}: {peak}");
                    assert!(loudest(&s[s.len() - 40..]) < 0.004, "{look:?} {sound:?} ends with a click");
                    assert!(s.len() as f32 / rate < 2.3);
                }
            }
        }
    }

    #[test]
    fn the_start_sound_is_no_longer_than_originals_because_the_microphone_is_open() {
        for rate in [44_100.0, 48_000.0, 96_000.0] {
            let original = crate::audio::cue_samples_for_pack(Cue::Start, "default", rate).0;
            for look in LOOKS {
                assert!(render(look, false, Sound::Start, rate).len() <= original, "{look:?} at {rate}");
            }
        }
    }

    #[test]
    fn night_is_softer_and_every_room_has_a_note() {
        for look in LOOKS {
            let power = |night| render(look, night, Sound::Missed, 48_000.0).iter().flatten().map(|v| v * v).sum::<f32>();
            assert!(power(true) < power(false) * 0.7 && power(true) > power(false) * 0.2, "{look:?}");
        }
        assert!(speed(Sound::Room(Room::Meet)) < speed(Sound::Room(Room::Keep)));
        assert!(speed(Sound::Room(Room::Keep)) < speed(Sound::Room(Room::Write)));
        assert!(speed(Sound::Room(Room::Write)) < speed(Sound::Room(Room::Teach)));
    }

    #[test]
    fn a_damaged_file_is_silent_instead_of_crashing() {
        let good = takes(Look::Line, Sound::Tap)[0];
        for cut in [0, 3, 11, 20, 40, 60, 90] {
            assert!(read(&good[..cut]).is_none(), "{cut}");
        }
        let mut huge = good.to_vec();
        huge[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(read(&huge).is_none());
        let mut mono = good.to_vec();
        mono[22] = 1;
        assert!(read(&mono).is_none());
    }
}
