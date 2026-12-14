//! Surgical Matrix-cipher polishing animation & color-coded status icons.
//!
//! Renders strictly with pure-Rust `egui::Painter` primitives and ASCII-safe cipher glyphs so
//! untouched words stay rock-steady while vocal fillers and actively edited spans scramble and
//! lock into place during local AI cleanup (zero artificial paste delay).

use eframe::egui::{self, pos2, Color32, Pos2, Stroke};

const CIPHER_GLYPHS: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789/+#*";
const FILLER_WORDS: &[&str] = &["um", "uh", "er", "ah", "hmm", "erm", "uhh", "umm"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(dead_code)]
pub enum PolishVisualPhase {
    Listening,
    Polishing,
    Settled,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PolishSpan {
    pub text: String,
    pub scrambling: bool,
}

fn clean_word_key(word: &str) -> String {
    word.trim_matches(|c: char| !c.is_alphanumeric())
        .to_ascii_lowercase()
}

fn is_vocal_filler(word: &str) -> bool {
    let key = clean_word_key(word);
    FILLER_WORDS.contains(&key.as_str())
}

fn cipher_for_word(word: &str, seed_idx: usize, tick: u64) -> String {
    let mut out = String::with_capacity(word.len());
    for (ci, ch) in word.chars().enumerate() {
        if ch.is_alphanumeric() {
            let h = tick
                .wrapping_mul(17)
                .wrapping_add((seed_idx as u64).wrapping_mul(31))
                .wrapping_add((ci as u64).wrapping_mul(13))
                .wrapping_add(ch as u64);
            let idx = (h as usize) % CIPHER_GLYPHS.len();
            out.push(CIPHER_GLYPHS[idx] as char);
        } else if ch.is_ascii_graphic() {
            out.push(ch);
        }
    }
    if out.is_empty() {
        out.push('#');
    }
    out
}

/// Build surgical polishing spans from `raw` speech and any `streamed_clean` progress at `t_secs`.
///
/// Untouched words remain rock-steady (`scrambling == false`) while vocal fillers, repeated
/// stutters, and words currently being rewritten by local AI scramble in place through crisp
/// ASCII cipher glyphs (`22 Hz`) until locked in by `streamed_clean`.
pub fn build_surgical_spans(raw: &str, streamed_clean: &str, t_secs: f64) -> Vec<PolishSpan> {
    let raw_trimmed = raw.trim();
    let clean_trimmed = streamed_clean.trim();
    if raw_trimmed.is_empty() && clean_trimmed.is_empty() {
        return Vec::new();
    }

    let raw_words: Vec<&str> = raw_trimmed.split_whitespace().collect();
    let clean_words: Vec<&str> = clean_trimmed.split_whitespace().collect();
    let tick = if t_secs.is_finite() && t_secs >= 0.0 {
        (t_secs * 22.0).floor() as u64
    } else {
        0
    };

    // If streamed output matches the raw transcript verbatim, return steady text immediately.
    if !clean_trimmed.is_empty() && clean_trimmed == raw_trimmed {
        return vec![PolishSpan {
            text: clean_trimmed.to_owned(),
            scrambling: false,
        }];
    }

    let mut spans: Vec<PolishSpan> = Vec::new();
    let push_span = |spans: &mut Vec<PolishSpan>, piece: &str, scrambling: bool| {
        if piece.is_empty() {
            return;
        }
        if let Some(last) = spans.last_mut() {
            if last.scrambling == scrambling {
                if !last.text.is_empty() && !last.text.ends_with(' ') && !piece.starts_with(' ') {
                    last.text.push(' ');
                }
                last.text.push_str(piece);
                return;
            }
            if !last.text.is_empty() && !last.text.ends_with(' ') {
                last.text.push(' ');
            }
        }
        spans.push(PolishSpan {
            text: piece.to_owned(),
            scrambling,
        });
    };

    // Map clean words sequentially against raw words so unchanged words stay anchored even when
    // the AI drops filler/hedge words ("actually", "just", etc.) or inserts punctuation/words.
    let mut clean_cursor = 0usize;
    let mut prev_key = String::new();
    let mut frontier_scrambled = false;
    for (idx, &rw) in raw_words.iter().enumerate() {
        let rkey = clean_word_key(rw);
        let stutter = !rkey.is_empty() && rkey == prev_key;
        prev_key = rkey.clone();

        if is_vocal_filler(rw) || stutter {
            let cipher = cipher_for_word(rw, idx, tick);
            push_span(&mut spans, &cipher, true);
            continue;
        }

        if clean_cursor < clean_words.len() {
            let cw = clean_words[clean_cursor];
            let ckey = clean_word_key(cw);
            if !rkey.is_empty() && rkey == ckey {
                // Unchanged anchor word stays 100% steady (using cleaned capitalization).
                push_span(&mut spans, cw, false);
                clean_cursor += 1;
                continue;
            }
            // If an upcoming raw word (1-2 ahead) matches clean_words[clean_cursor], this raw
            // word was removed by the AI: scramble it in place without desyncing clean_cursor.
            let raw_word_deleted = !ckey.is_empty()
                && (1..=2).any(|look| {
                    raw_words
                        .get(idx + look)
                        .is_some_and(|next_rw| clean_word_key(next_rw) == ckey)
                });
            if raw_word_deleted {
                let cipher = cipher_for_word(rw, idx, tick);
                push_span(&mut spans, &cipher, true);
                continue;
            }
            // Look ahead 1 word in clean_words in case the AI inserted a word before this anchor.
            if clean_cursor + 1 < clean_words.len()
                && !rkey.is_empty()
                && clean_word_key(clean_words[clean_cursor + 1]) == rkey
            {
                let cipher = cipher_for_word(cw, idx, tick);
                push_span(&mut spans, &cipher, true);
                push_span(&mut spans, clean_words[clean_cursor + 1], false);
                clean_cursor += 2;
                continue;
            }
            // Active rewrite span: scramble in place.
            let cipher = cipher_for_word(cw, idx, tick);
            push_span(&mut spans, &cipher, true);
            clean_cursor += 1;
        } else if !clean_words.is_empty() && !frontier_scrambled {
            // Scramble only the active leading-edge word awaiting lock-in; keep the remaining
            // untouched tail readable so the user never sees a wall of gibberish.
            let cipher = cipher_for_word(rw, idx, tick);
            push_span(&mut spans, &cipher, true);
            frontier_scrambled = true;
        } else {
            // Untouched tail (or pre-first-token raw text): keep non-filler words steady.
            push_span(&mut spans, rw, false);
        }
    }

    while clean_cursor < clean_words.len() {
        let cw = clean_words[clean_cursor];
        let cipher = cipher_for_word(cw, raw_words.len() + clean_cursor, tick);
        push_span(&mut spans, &cipher, true);
        clean_cursor += 1;
    }

    spans
}

/// Paint a color-coded vector status jewel strictly with `egui::Painter` primitives
/// (zero missing-glyph Unicode characters).
pub fn paint_polishing_icon(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    phase: PolishVisualPhase,
    t_secs: f64,
    green: Color32,
    amber: Color32,
) {
    let r = radius.clamp(4.0, 20.0);
    let t = if t_secs.is_finite() { t_secs as f32 } else { 0.0 };
    match phase {
        PolishVisualPhase::Listening => {
            let pulse = 0.5 + 0.5 * (t * 4.2).sin();
            let halo = Color32::from_rgba_unmultiplied(
                green.r(),
                green.g(),
                green.b(),
                (45.0 + pulse * 55.0) as u8,
            );
            painter.circle_stroke(center, r * (1.05 + pulse * 0.25), Stroke::new(1.4_f32, halo));
            painter.circle_filled(center, r * 0.62, green);
        }
        PolishVisualPhase::Polishing => {
            let pulse = 0.5 + 0.5 * (t * 7.5).sin();
            let halo = Color32::from_rgba_unmultiplied(
                amber.r(),
                amber.g(),
                amber.b(),
                (55.0 + pulse * 70.0) as u8,
            );
            painter.circle_stroke(center, r * (1.1 + pulse * 0.28), Stroke::new(1.5_f32, halo));
            // 4-point vector diamond spark painted as two convex rhombuses so the concave
            // star stays perfectly symmetrical at all DPI scales (never convex_polygon).
            let outer = r * (0.94 + pulse * 0.12);
            let waist = r * 0.27;
            let vertical = vec![
                pos2(center.x, center.y - outer),
                pos2(center.x + waist, center.y),
                pos2(center.x, center.y + outer),
                pos2(center.x - waist, center.y),
            ];
            let horizontal = vec![
                pos2(center.x - outer, center.y),
                pos2(center.x, center.y - waist),
                pos2(center.x + outer, center.y),
                pos2(center.x, center.y + waist),
            ];
            painter.add(egui::Shape::convex_polygon(vertical, amber, Stroke::NONE));
            painter.add(egui::Shape::convex_polygon(horizontal, amber, Stroke::NONE));
        }
        PolishVisualPhase::Settled => {
            let halo = Color32::from_rgba_unmultiplied(green.r(), green.g(), green.b(), 42);
            painter.circle_filled(center, r, halo);
            painter.circle_stroke(center, r, Stroke::new(1.2_f32, green));
            let p0 = pos2(center.x - r * 0.44, center.y + r * 0.04);
            let p1 = pos2(center.x - r * 0.10, center.y + r * 0.38);
            let p2 = pos2(center.x + r * 0.48, center.y - r * 0.34);
            let st = Stroke::new((r * 0.24).clamp(1.4, 2.4), green);
            painter.line_segment([p0, p1], st);
            painter.line_segment([p1, p2], st);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unchanged_words_stay_steady_while_fillers_and_edits_scramble() {
        let raw = "Um we should clean up the uh theme list";
        let mid = build_surgical_spans(raw, "We should clean up the", 0.35);
        assert!(
            mid.iter().any(|s| !s.scrambling && s.text.contains("should") && s.text.contains("clean")),
            "Untouched words must remain steady: {mid:?}"
        );
        assert!(
            mid.iter().any(|s| s.scrambling),
            "Fillers and diverging spans must scramble during active polishing: {mid:?}"
        );

        // High app uptime (e.g. t_secs = 999.0) must never drop the trailing word of a short utterance.
        let short = build_surgical_spans("hello world", "Hello", 999.0);
        let short_joined: String = short.iter().map(|s| s.text.as_str()).collect();
        assert!(
            short_joined.contains("Hello") && short.len() >= 2,
            "High uptime must not truncate trailing words mid-stream: {short:?}"
        );

        // Non-ASCII words should scramble across their full length rather than collapsing to '#'.
        let intl = build_surgical_spans("café résumé", "Cafe", 0.35);
        assert!(
            intl.iter().any(|s| s.scrambling && s.text.trim().len() >= 4),
            "Non-ASCII words should scramble cleanly across alphanumeric chars: {intl:?}"
        );
    }

    #[test]
    fn dropped_hedge_word_does_not_desync_or_scramble_untouched_tail() {
        let raw = "Um we should actually clean up the uh theme list and paste fast.";
        let spans = build_surgical_spans(raw, "We should clean up the", 0.35);
        let steady: String = spans
            .iter()
            .filter(|s| !s.scrambling)
            .map(|s| s.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            steady.contains("We should") && steady.contains("clean up the") && steady.contains("list and paste fast."),
            "Untouched words before and after dropped hedges must stay steady: {spans:?}"
        );
        assert!(
            spans.iter().any(|s| s.scrambling),
            "Fillers, dropped hedges, and active frontier word must scramble: {spans:?}"
        );
    }

    #[test]
    fn cipher_glyphs_are_ascii_printable_and_advance_with_time() {
        let raw = "Um actually this needs uh cleanup";
        let f1 = build_surgical_spans(raw, "", 0.10);
        let f2 = build_surgical_spans(raw, "", 0.37);
        let s1: String = f1.iter().filter(|s| s.scrambling).map(|s| s.text.as_str()).collect();
        let s2: String = f2.iter().filter(|s| s.scrambling).map(|s| s.text.as_str()).collect();
        assert!(!s1.is_empty() && !s2.is_empty());
        assert!(s1.chars().all(|c| c.is_ascii_graphic() || c == ' '), "non-ASCII cipher: {s1:?}");
        assert!(s2.chars().all(|c| c.is_ascii_graphic() || c == ' '), "non-ASCII cipher: {s2:?}");
        assert_ne!(s1, s2, "cipher glyphs should advance deterministically across time");
    }
}
