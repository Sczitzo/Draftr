//! Which speech model suits someone, from published test scores that come with Draftr.
//!
//! `speech_picks.json` is made by `tools/update_speech_picks.py`, and the maintainer approves every
//! change to it. Nothing here goes online, downloads a model or switches to one.

use crate::models::{self, SavedBenchmarks};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::OnceLock;

#[derive(Deserialize)]
struct Picks {
    checked: String,
    models: BTreeMap<String, Scores>,
    picks: BTreeMap<String, Pick>,
}

#[derive(Deserialize)]
struct Scores {
    license: String,
    /// Seconds of work for a second of speech, in Draftr's own test on one PC.
    speed: f64,
    /// Whether the public test used the very file Draftr offers.
    same_file: bool,
    /// Language -> mistakes in 100 words, then the lowest and highest likely number.
    errors: BTreeMap<String, [f64; 3]>,
}

#[derive(Deserialize)]
struct Pick {
    everyday: String,
    /// Just as good, and shows words while someone is still speaking.
    live: Option<String>,
    /// Clearly fewer mistakes, but slower.
    accurate: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Everyday,
    Live,
    Accurate,
}

/// What to tell someone about the model they use now.
#[derive(Debug, PartialEq)]
pub struct Advice {
    pub title: String,
    pub lines: Vec<String>,
    /// Another model would suit them better than the one in use.
    pub switch: bool,
}

fn data() -> &'static Picks {
    static DATA: OnceLock<Picks> = OnceLock::new();
    DATA.get_or_init(|| serde_json::from_str(include_str!("speech_picks.json")).expect("speech_picks.json is checked by a test"))
}

/// The Mac app offers other models, so these picks don't fit there.
fn pick_for(language: &str) -> Option<&'static Pick> {
    if cfg!(target_os = "macos") { None } else { data().picks.get(language) }
}

fn name(id: &str) -> &str {
    models::find_speech_entry(id).map_or(id, |e| e.name.split(" (").next().unwrap_or(e.name))
}

fn language_name(code: &str) -> &str {
    crate::storage::SPEECH_LANGUAGE_OPTIONS.iter().find(|o| o.0 == code).map_or(code, |o| o.1.split(" (").next().unwrap_or(o.1))
}

pub fn role(id: &str, language: &str) -> Option<Role> {
    let pick = pick_for(language)?;
    if pick.everyday == id {
        Some(Role::Everyday)
    } else if pick.live.as_deref() == Some(id) {
        Some(Role::Live)
    } else if pick.accurate.as_deref() == Some(id) {
        Some(Role::Accurate)
    } else {
        None
    }
}

/// How often a model gets a word wrong in public tests, for its place in the list.
pub fn mistakes(id: &str, language: &str) -> Option<String> {
    pick_for(language)?;
    let scores = data().models.get(id)?;
    let errors = scores.errors.get(language)?;
    // These languages don't put spaces between words, so the tests count characters.
    let what = if matches!(language, "ja" | "zh" | "ko") { "characters" } else { "words" };
    let near = if scores.same_file { "" } else { ", with a similar file" };
    Some(format!("About {:.0} mistakes in 100 {what} of {} in public tests{near}", errors[0], language_name(language)))
}

pub fn license(id: &str) -> Option<&'static str> {
    data().models.get(id).map(|m| m.license.as_str())
}

/// Where the numbers come from, shown under the advice.
pub fn source() -> String {
    format!(
        "From public tests of recorded reading, checked {}. Your voice and PC may differ, so use what works best for you. These picks come with Draftr. Nothing is sent.",
        data().checked
    )
}

/// How many times as long `a` takes as `b`: on this PC if both were tested here, else in Draftr's test.
fn times_as_long(a: &str, b: &str, tested: &SavedBenchmarks) -> Option<(f64, bool)> {
    let here = |id: &str| tested.results.get(&models::benchmark_key_speech(id)).and_then(|r| r.rtf).filter(|r| *r > 0.0);
    if let (Some(a), Some(b)) = (here(a), here(b)) {
        return Some((a / b, true));
    }
    Some((data().models.get(a)?.speed / data().models.get(b)?.speed, false))
}

/// How much slower `a` is than `b`, if someone would notice, and where that was measured.
fn slower(a: &str, b: &str, tested: &SavedBenchmarks) -> Option<(String, &'static str)> {
    let (times, here) = times_as_long(a, b, tested)?;
    (times >= 1.5).then(|| (format!("about {times:.0} times as"), if here { "on this PC" } else { "in our test" }))
}

/// To the nearest ten, because the scores are no finer than that.
fn fewer(a: f64, b: f64) -> f64 {
    ((1.0 - a / b) * 10.0).round() * 10.0
}

/// Compares the model in use with the picks for `language`.
pub fn advice(active: &str, language: &str, installed: &dyn Fn(&str) -> bool, tested: &SavedBenchmarks) -> Option<Advice> {
    if language == "auto" && !cfg!(target_os = "macos") {
        return Some(Advice {
            title: "Which one suits you?".into(),
            lines: vec!["That depends on the language. Choose the one you speak to compare them.".into()],
            switch: false,
        });
    }
    let pick = pick_for(language)?;
    let spoken = language_name(language);
    let error = |id: &str| data().models.get(id).and_then(|m| m.errors.get(language));
    let get = |id: &str| match models::find_speech_entry(id) {
        Some(e) if !installed(id) => format!(" It's a {} MB download.", e.size_mb),
        _ => " You have it already.".into(),
    };
    let best = pick.everyday.as_str();
    let best_error = error(best)?;
    let now = error(active);
    let in_role = role(active, language);
    let tied = now.is_some_and(|n| n[0] <= best_error[2]);
    // Something as good and nearly as quick isn't worth changing.
    let quick = times_as_long(active, best, tested).is_some_and(|(times, _)| times < 1.5);
    let keep = in_role.is_some() || (tied && quick);

    let mut lines = Vec::new();
    let title = if keep {
        lines.push(match in_role {
            Some(Role::Accurate) => format!("It makes the fewest mistakes in {spoken} of the models here."),
            Some(Role::Live) => format!("It's as good in {spoken} as {}, and it shows words while you speak.", name(best)),
            _ => format!("No other quick model here is clearly better in {spoken}."),
        });
        format!("Keep {}", name(active))
    } else {
        let faster = slower(active, best, tested).map_or(String::new(), |(times, place)| format!(", and it's {times} fast {place}"));
        lines.push(match now {
            Some(_) if tied => format!("It's about as accurate in {spoken} as {}{faster}.{}", name(active), get(best)),
            Some(n) => format!("It makes about {:.0}% fewer mistakes in {spoken} than {}{faster}.{}", fewer(best_error[0], n[0]), name(active), get(best)),
            // The one in use has no score here, usually because it doesn't know the language.
            None => format!("{}.{}", mistakes(best, language)?, get(best)),
        });
        format!("For {spoken}, try {}", name(best))
    };
    if let Some(live) = pick.live.as_deref().filter(|id| *id != active) {
        lines.push(if in_role == Some(Role::Accurate) {
            format!("{} makes a few more mistakes, but it's quicker and shows words while you speak.{}", name(live), get(live))
        } else {
            format!("{} is just as accurate and shows words while you speak.{}", name(live), get(live))
        });
    }
    match pick.accurate.as_deref() {
        Some(id) if id == active => {
            if let Some((times, place)) = slower(id, best, tested) {
                lines.push(format!("If it feels slow, {} is {times} fast {place}.{}", name(best), get(best)));
            }
        }
        Some(id) => {
            let base = if keep && now.is_some() { active } else { best };
            let less = fewer(error(id)?[0], error(base)?[0]);
            let but = slower(id, base, tested).map_or(String::new(), |(times, place)| format!(", but takes {times} long {place}"));
            lines.push(format!("{} makes about {less:.0}% fewer mistakes{but}.{}", name(id), get(id)));
        }
        None => {}
    }
    Some(Advice { title, lines, switch: !keep })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{BenchmarkRecord, COHERE_NANO_ID, PARAKEET_ID, PARAKEET_ULTRA_ID, QWEN3_ASR_1_7B_ID};

    const TURBO: &str = "whisper:ggml-large-v3-turbo-q5_0.bin";
    const SMALL: &str = "whisper:ggml-small.en-q5_1.bin";

    fn ask(active: &str, language: &str, have: &[&str]) -> Option<Advice> {
        advice(active, language, &|id| have.contains(&id), &SavedBenchmarks::default())
    }

    #[test]
    fn the_file_that_ships_is_sound() {
        let d = data();
        assert!(!d.checked.is_empty());
        for m in d.models.values() {
            assert!(!m.license.is_empty() && m.speed > 0.0);
            assert!(m.errors.values().all(|e| e[1] <= e[0] && e[0] <= e[2] && e[0] > 0.0));
        }
        for (language, pick) in &d.picks {
            assert_ne!(language_name(language), language, "Draftr's language list must have {language}");
            for id in [Some(&pick.everyday), pick.live.as_ref(), pick.accurate.as_ref()].into_iter().flatten() {
                assert!(d.models[id].errors.contains_key(language), "{id} has no score for {language}");
                #[cfg(not(target_os = "macos"))]
                {
                    let entry = models::find_speech_entry(id).unwrap_or_else(|| panic!("Draftr doesn't offer {id}"));
                    assert!(!entry.download_url.is_empty() && !entry.sha256.is_empty());
                    assert!(models::knows_language(id, language), "{id} can't use {language}");
                }
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            for entry in models::SPEECH_CATALOG {
                assert!(d.models.contains_key(entry.id), "no scores for {}", entry.id);
            }
            for (code, _) in crate::storage::SPEECH_LANGUAGE_OPTIONS {
                assert!(*code == "auto" || d.picks.contains_key(*code), "no pick for {code}");
            }
            for pick in d.picks.values() {
                assert!(pick.live.as_deref().is_none_or(models::shows_live_words));
            }
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_mac_has_other_models_and_gets_no_picks() {
        assert_eq!(ask(models::APPLE_SPEECH_ID, "en", &[]), None);
        assert_eq!(ask(models::APPLE_SPEECH_ID, "auto", &[]), None);
        assert_eq!(role(TURBO, "en"), None);
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn english_has_two_equal_picks_and_a_slower_accurate_one() {
        let cohere = ask(COHERE_NANO_ID, "en", &[COHERE_NANO_ID]).unwrap();
        assert_eq!(cohere.title, "Keep Cohere Transcribe 2.0 Nano");
        assert!(!cohere.switch);
        let text = cohere.lines.join("\n");
        assert!(text.contains("Parakeet Unified English 0.6B is just as accurate and shows words while you speak. It's a 698 MB download."), "{text}");
        assert!(text.contains("Qwen3-ASR 1.7B makes about 20% fewer mistakes, but takes about 4 times as long in our test."), "{text}");

        let parakeet = ask(PARAKEET_ID, "en", &[PARAKEET_ID, QWEN3_ASR_1_7B_ID]).unwrap();
        assert_eq!(parakeet.title, "Keep Parakeet Unified English 0.6B");
        assert!(!parakeet.switch);
        assert!(parakeet.lines[0].contains("shows words while you speak"));
        assert!(parakeet.lines.last().unwrap().ends_with("You have it already."));

        // Close enough in both ways to leave alone, though it isn't a pick.
        assert!(!ask(PARAKEET_ULTRA_ID, "en", &[]).unwrap().switch);
        let qwen = ask(QWEN3_ASR_1_7B_ID, "en", &[QWEN3_ASR_1_7B_ID]).unwrap();
        assert!(!qwen.switch && qwen.lines[0].contains("fewest mistakes") && qwen.lines.last().unwrap().contains("If it feels slow"));
        assert!(qwen.lines[1].contains("a few more mistakes"), "nothing may claim to match the most accurate one: {:?}", qwen.lines);
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn a_weaker_or_slower_model_gets_a_better_one() {
        let small = ask(SMALL, "en", &[SMALL]).unwrap();
        assert!(small.switch);
        assert_eq!(small.title, "For English, try Cohere Transcribe 2.0 Nano");
        assert!(small.lines[0].contains("30% fewer mistakes in English than Whisper Small English"), "{:?}", small.lines);
        let turbo = ask(TURBO, "en", &[TURBO, COHERE_NANO_ID]).unwrap();
        assert!(turbo.switch && turbo.lines[0].contains("about as accurate") && turbo.lines[0].contains("11 times as fast in our test"));
        assert!(turbo.lines[0].ends_with("You have it already."));
        // It can't speak German at all, so there is nothing to compare.
        let german = ask(PARAKEET_ID, "de", &[PARAKEET_ID]).unwrap();
        assert!(german.switch && german.title.starts_with("For German, try Cohere"));
        assert!(german.lines[0].starts_with("About 4 mistakes in 100 words of German"));
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn odd_cases_say_nothing_false() {
        // Someone's own model file, or nothing installed.
        let own = ask("whisper-cpp", "en", &[]).unwrap();
        assert!(own.switch && own.lines[0].contains("100 words of English"));
        assert!(ask("", "en", &[]).is_some());
        // A language outside the list, or none chosen.
        assert_eq!(ask(COHERE_NANO_ID, "sv", &[]), None);
        assert_eq!(mistakes(COHERE_NANO_ID, "sv"), None);
        assert!(!ask(COHERE_NANO_ID, "auto", &[]).unwrap().switch);
        assert_eq!(role(COHERE_NANO_ID, "auto"), None);
        assert!(mistakes(COHERE_NANO_ID, "ja").unwrap().contains("characters"));
        assert!(mistakes(PARAKEET_ID, "de").is_none());
        // Every model and language can be asked about without a crash.
        for entry in models::SPEECH_CATALOG {
            for (code, _) in crate::storage::SPEECH_LANGUAGE_OPTIONS {
                let said = ask(entry.id, code, &[entry.id]).unwrap();
                let all = format!("{} {}", said.title, said.lines.join(" "));
                assert!(!all.contains(" 0%") && !all.contains("-10%") && !all.contains(" 0 times"), "{} {code}: {all}", entry.id);
                assert!(!all.contains("NaN") && !all.contains("inf "), "{all}");
            }
        }
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn speed_comes_from_this_pc_when_both_were_tested() {
        let mut tested = SavedBenchmarks::default();
        for (id, rtf) in [(COHERE_NANO_ID, 0.2), (QWEN3_ASR_1_7B_ID, 2.0)] {
            tested.results.insert(models::benchmark_key_speech(id), BenchmarkRecord { task: "speech".into(), rtf: Some(rtf), ..Default::default() });
        }
        let said = advice(COHERE_NANO_ID, "en", &|_| true, &tested).unwrap();
        assert!(said.lines.last().unwrap().contains("takes about 10 times as long on this PC"), "{:?}", said.lines);
        // One test alone can't be compared, and a broken one counts as none.
        tested.results.get_mut(&models::benchmark_key_speech(COHERE_NANO_ID)).unwrap().rtf = Some(0.0);
        let said = advice(COHERE_NANO_ID, "en", &|_| true, &tested).unwrap();
        assert!(said.lines.last().unwrap().contains("in our test"));
    }
}
