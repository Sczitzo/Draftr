//! Turns words into one continuous pen stroke.
use super::letters::{gap, marks, LETTERS};
use eframe::egui::{vec2, Vec2};
/// Every shape has this many points, so any shape can become any other.
pub const POINTS: usize = 320;

/// Centred left to right. Down is positive, like the screen. `up` and `down` are how far the ink reaches from the writing line.
#[derive(Clone, PartialEq, Debug)]
pub struct Word { pub path: Vec<Vec2>, pub marks: Vec<Vec<Vec2>>, pub wide: f32, pub up: f32, pub down: f32 }

/// A smooth curve through every point (Catmull-Rom), `n` steps between each pair.
fn curve(p: &[Vec2], n: usize) -> Vec<Vec2> {
    let last = p.len() - 1; let mut out = Vec::with_capacity(last * n + 1);
    for i in 0..last {
        let (a, b, c, d) = (p[i.saturating_sub(1)], p[i], p[i + 1], p[(i + 2).min(last)]);
        for k in 0..n { let t = k as f32 / n as f32; out.push(0.5 * (2.0 * b + (c - a) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t + (3.0 * b - a - 3.0 * c + d) * t * t * t)); }
    }
    out.push(p[last]); out
}
/// `POINTS` points spread evenly along the stroke.
fn even(q: &[Vec2]) -> Vec<Vec2> {
    let mut long = vec![0.0_f32]; for w in q.windows(2) { long.push(long[long.len() - 1] + (w[1] - w[0]).length()); }
    let total = long[long.len() - 1]; let mut j = 0;
    (0..POINTS).map(|i| {
        let want = total * i as f32 / (POINTS - 1) as f32; while j + 2 < q.len() && long[j + 1] < want { j += 1; }
        let step = long[j + 1] - long[j]; q[j] + (q[j + 1] - q[j]) * if step > 0.0 { ((want - long[j]) / step).min(1.0) } else { 0.0 }
    }).collect()
}
fn finish(q: Vec<Vec2>, marks: Vec<Vec<Vec2>>) -> Word {
    let (mut lo, mut hi) = (q[0], q[0]); for v in &q { lo = lo.min(*v); hi = hi.max(*v); }
    let middle = (lo.x + hi.x) / 2.0; let turn = |v: Vec2| vec2(v.x - middle, 15.0 - v.y);
    Word { path: even(&q).into_iter().map(turn).collect(), marks: marks.into_iter().map(|m| m.into_iter().map(turn).collect()).collect(), wide: hi.x - lo.x, up: hi.y, down: lo.y }
}
pub fn write(word: &str) -> Word {
    let mut x = 0.0; let mut p = vec![vec2(-34.0, 7.0), vec2(-16.0, 1.0), vec2(-2.0, 2.0)]; let mut extra = Vec::new();
    for c in word.chars() {
        for m in marks(c) { extra.push(curve(&m.iter().map(|&(a, b)| vec2(a + x, b)).collect::<Vec<_>>(), 8)); }
        if c.is_ascii_lowercase() { let l = LETTERS[(c as u8 - b'a') as usize]; p.extend(l.iter().map(|&(a, b)| vec2(a + x, b))); x += l[l.len() - 1].0; }
        else if let Some(g) = gap(c) { if c == ' ' { p.push(vec2(x + g * 0.5, 0.0)); } x += g; }
    }
    p.extend([vec2(x + 16.0, 9.0), vec2(x + 40.0, 20.0)]); finish(curve(&p, 12), extra)
}
/// A tick with a flourish, for numbers and for alphabets the hand cannot write.
pub fn tick() -> Word {
    const P: [(f32, f32); 10] = [(-120.0, 6.0), (-84.0, 0.0), (-60.0, -22.0), (-30.0, -34.0), (10.0, 20.0), (60.0, 74.0), (74.0, 58.0), (60.0, 44.0), (90.0, 46.0), (130.0, 52.0)];
    let q: Vec<Vec2> = curve(&P.map(|(x, y)| vec2(x, y)), 16); let path = even(&q).into_iter().map(|v| vec2(v.x, 15.0 - v.y)).collect();
    Word { path, marks: Vec::new(), wide: 250.0, up: 74.0, down: -34.0 }
}
/// The plain letter under a common Latin accent. Rust has no built-in for this, and the test adds no library for it.
fn plain(c: char) -> char {
    match c {
        '\u{2018}' | '\u{2019}' => '\'', 'à'..='å' | 'ā' | 'ă' | 'ą' | 'ǎ' => 'a', 'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => 'c', 'ď' => 'd', 'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => 'e',
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => 'g', 'ĥ' => 'h', 'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' => 'i', 'ĵ' => 'j', 'ķ' => 'k', 'ĺ' | 'ļ' | 'ľ' => 'l', 'ñ' | 'ń' | 'ņ' | 'ň' => 'n', 'ò'..='ö' | 'ō' | 'ŏ' | 'ő' => 'o',
        'ŕ' | 'ŗ' | 'ř' => 'r', 'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => 's', 'ţ' | 'ť' | 'ț' => 't', 'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => 'u', 'ŵ' => 'w', 'ý' | 'ÿ' | 'ŷ' => 'y', 'ź' | 'ż' | 'ž' => 'z', c => c,
    }
}
/// The first few whole words, ready to write. `None` when any letter is outside a to z.
pub fn phrase(said: &str) -> Option<String> {
    let text: String = said.to_lowercase().chars().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).map(plain).collect();
    if !text.chars().any(|c| c.is_ascii_lowercase()) || text.chars().any(|c| c.is_alphabetic() && !c.is_ascii_lowercase()) { return None; }
    let text: String = text.chars().map(|c| if c.is_ascii_lowercase() || "'.,!?".contains(c) { c } else { ' ' }).collect();
    let mut words = text.split_whitespace().filter(|w| w.contains(|c: char| c.is_ascii_lowercase()));
    let mut out: String = words.next()?.chars().take(12).collect();
    for w in words { if out.len() + 1 + w.len() > 9 { break; } out.push(' '); out.push_str(w); }
    if out.ends_with([',', '\'']) { out.pop(); }
    Some(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn matches_the_mockup() {
        let mut seen = 0;
        for line in include_str!("ink_key.txt").lines().filter(|l| l.starts_with("pen ")) {
            let q: Vec<&str> = line.split(' ').collect(); let n: Vec<f32> = q[2..].iter().map(|v| v.parse().unwrap()).collect();
            let w = if q[1] == "TICK" { tick() } else { write(&q[1].replace('_', " ")) };
            for (name, a, b) in [("wide", w.wide, n[0]), ("up", w.up, n[1]), ("down", w.down, n[2]), ("marks", w.marks.len() as f32, n[3])] { assert!((a - b).abs() < 0.03, "{} {name}: {a} not {b}", q[1]); }
            for (i, at) in [0, 40, 111, 200, 277, 319].into_iter().enumerate() { let want = vec2(n[4 + i * 2], n[5 + i * 2]); assert!((w.path[at] - want).length() < 0.05, "{} point {at}: {:?} not {want:?}", q[1], w.path[at]); }
            seen += 1;
        }
        assert_eq!(seen, 9);
    }
    #[test] fn joins_every_pair_of_letters() { for a in 'a'..='z' { for b in 'a'..='z' {
        let p = write(&format!("{a}{b}")).path; assert_eq!(p.len(), POINTS); assert!(p.windows(2).all(|q| q[0].is_finite() && (q[1] - q[0]).length() < 4.0), "{a}{b}");
    } } }
    #[test] fn picks_whole_words() {
        for (said, want) in [("Lunch on Thursday works.", "lunch on"), ("Thanks, see you", "thanks"), ("Café", "cafe"), ("Cafe\u{301}", "cafe"), ("I\u{2019}m on my way", "i'm on my"), ("incomprehensibilities", "incomprehens"), ("Meet at 3 PM", "meet at"), ("Let\u{2019}s", "let's")] { assert_eq!(phrase(said).as_deref(), Some(want), "{said}"); }
    }
    #[test] fn gives_a_tick_for_words_it_cannot_write() { for said in ["42", "こんにちは", "Привет", "", "...", "Привет ok", "straße", "🙂"] { assert_eq!(phrase(said), None, "{said}"); } }
    #[test] fn never_breaks_on_odd_text() { for said in ["'", "a'", "  ", "a\n\tb", "?!", "-", "e\u{301}\u{301}\u{301}", "a,,,,"] { if let Some(w) = phrase(said) { assert_eq!(write(&w).path.len(), POINTS); } } }
}
