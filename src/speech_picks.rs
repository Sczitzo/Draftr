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
    /// Whether the public test used the very file Draftr offers. `source` names the others.
    #[cfg_attr(not(test), allow(dead_code))]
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

/// How often a model gets a word wrong in public tests.
pub fn mistakes(id: &str, language: &str) -> Option<String> {
    pick_for(language)?;
    let errors = data().models.get(id)?.errors.get(language)?;
    // These languages don't put spaces between words, so the tests count characters.
    let what = if matches!(language, "ja" | "zh" | "ko") { "characters" } else { "words" };
    Some(format!("About {:.0} mistakes in 100 {what} of {}", errors[0], language_name(language)))
}

pub fn license(id: &str) -> Option<&'static str> {
    data().models.get(id).map(|m| m.license.as_str())
}

/// Where the numbers come from, shown under the advice.
pub fn source() -> String {
    format!(
        "From public tests of recorded reading, checked {}. Qwen3 and Whisper were tested with a similar file. Your voice may differ, so use what works best for you. Nothing is sent.",
        data().checked
    )
}

/// How long a model took in this PC's own test. A test that got the words wrong says nothing.
pub fn tested_speed(id: &str, tested: &SavedBenchmarks) -> Option<f64> {
    let rec = tested.results.get(&models::benchmark_key_speech(id))?;
    rec.rtf.filter(|r| *r > 0.0 && rec.effective_task() == "speech" && rec.effective_score_pct() >= 85)
}

/// How many times as long `a` takes as `b`: on this PC if both were tested here, else in Draftr's test.
fn times_as_long(a: &str, b: &str, tested: &SavedBenchmarks) -> Option<(f64, &'static str)> {
    if let (Some(a), Some(b)) = (tested_speed(a, tested), tested_speed(b, tested)) {
        return Some((a / b, "on this PC"));
    }
    Some((data().models.get(a)?.speed / data().models.get(b)?.speed, "in our test without a graphics card"))
}

/// The same, but only if someone would notice.
fn slower(a: &str, b: &str, tested: &SavedBenchmarks) -> Option<(String, &'static str)> {
    let (times, place) = times_as_long(a, b, tested)?;
    (times >= 1.5).then(|| (format!("about {times:.0} times as"), place))
}

/// "makes about 20% fewer mistakes than X, but takes about 4 times as long in our test"
fn better(a: &str, b: &str, language: &str, tested: &SavedBenchmarks) -> Option<String> {
    let error = |id: &str| Some(data().models.get(id)?.errors.get(language)?[0]);
    // To the nearest ten, because the scores are no finer than that.
    let fewer = ((1.0 - error(a)? / error(b)?) * 10.0).round() * 10.0;
    let speed = match (slower(a, b, tested), slower(b, a, tested)) {
        (Some((times, place)), _) => format!(", but takes {times} long {place}"),
        (_, Some((times, place))) => format!(", and it's {times} fast {place}"),
        _ => String::new(),
    };
    Some(format!("makes about {fewer:.0}% fewer mistakes in {} than {}{speed}", language_name(language), name(b)))
}

/// Compares the model in use with the picks for `language`. An `active` that Draftr doesn't know is
/// someone's own file, and an empty one means that no model is ready to use.
pub fn advice(active: &str, language: &str, installed: &dyn Fn(&str) -> bool, tested: &SavedBenchmarks) -> Option<Advice> {
    if cfg!(target_os = "macos") {
        return None;
    }
    if language == "auto" {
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
    let now = error(active);
    let in_role = role(active, language);
    let accurate = pick.accurate.as_deref();
    // Someone whose model already beats the everyday pick shouldn't be sent back to it.
    let beats = |id: &str| Some(now?[2] < error(id)?[0]);
    let best = match accurate {
        Some(id) if beats(&pick.everyday) == Some(true) => id,
        _ => pick.everyday.as_str(),
    };
    let tied = now.zip(error(best)).is_some_and(|(n, b)| n[0] <= b[2]);
    // Something as good and nearly as quick isn't worth changing.
    let quick = times_as_long(active, best, tested).is_some_and(|(times, _)| times < 1.5);
    let keep = in_role.is_some() || beats(best) == Some(true) || (tied && quick);

    let mut lines = Vec::new();
    let mut title = if keep { format!("Keep {}", name(active)) } else { format!("For {spoken}, try {}", name(best)) };
    let mut switch = !keep;
    if keep {
        lines.push(match in_role {
            Some(Role::Accurate) => format!("It makes the fewest mistakes in {spoken} of the models here."),
            Some(Role::Live) => format!("It's as good in {spoken} as {}, and it shows words while you speak.", name(best)),
            _ => format!("Nothing here is clearly better in {spoken} without being slower."),
        });
    } else if tied {
        let faster = slower(active, best, tested).map_or(String::new(), |(times, place)| format!(", and it's {times} fast {place}"));
        lines.push(format!("It's about as accurate in {spoken} as {}{faster}.{}", name(active), get(best)));
    } else if now.is_some() {
        lines.push(format!("It {}.{}", better(best, active, language, tested)?, get(best)));
    } else {
        if !active.is_empty() && models::find_speech_entry(active).is_none() {
            title = "You use your own model file".into();
            lines.push(format!("There's no public score for it, so it can't be compared here. For {spoken}, {} is a good choice.", name(best)));
            switch = false;
        }
        lines.push(format!("{}.{}", mistakes(best, language)?, get(best)));
    }
    if let Some(live) = pick.live.as_deref().filter(|id| *id != active) {
        lines.push(if in_role == Some(Role::Accurate) || best != pick.everyday {
            format!("{} makes a few more mistakes, but it's quicker and shows words while you speak.{}", name(live), get(live))
        } else {
            format!("{} is just as accurate and shows words while you speak.{}", name(live), get(live))
        });
    }
    if let Some(id) = accurate {
        if id == active {
            if let Some((times, place)) = slower(id, &pick.everyday, tested) {
                lines.push(format!("If it feels slow, {} is {times} fast {place}.{}", name(&pick.everyday), get(&pick.everyday)));
            }
        } else if id != best {
            let base = if keep { active } else { best };
            lines.push(format!("{} {}.{}", name(id), better(id, base, language, tested)?, get(id)));
        }
    }
    Some(Advice { title, lines, switch })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(not(target_os = "macos"))]
    use crate::models::{BenchmarkRecord, COHERE_NANO_ID, PARAKEET_ID, PARAKEET_ULTRA_ID, QWEN3_ASR_1_7B_ID};

    const TURBO: &str = "whisper:ggml-large-v3-turbo-q5_0.bin";
    #[cfg(not(target_os = "macos"))]
    const SMALL: &str = "whisper:ggml-small.en-q5_1.bin";

    fn ask(active: &str, language: &str, have: &[&str]) -> Option<Advice> {
        advice(active, language, &|id| have.contains(&id), &SavedBenchmarks::default())
    }

    #[test]
    fn the_file_that_ships_is_sound() {
        let d = data();
        assert!(!d.checked.is_empty());
        for (id, m) in &d.models {
            assert!(!m.license.is_empty() && m.speed > 0.0);
            assert!(m.same_file || ["Qwen3", "Whisper"].iter().any(|n| name(id).starts_with(n)) || cfg!(target_os = "macos"));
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
    fn english_has_two_equal_picks() {
        let cohere = ask(COHERE_NANO_ID, "en", &[COHERE_NANO_ID]).unwrap();
        assert_eq!((cohere.title.as_str(), cohere.switch), ("Keep Cohere Transcribe 2.0 Nano", false));
        assert_eq!(cohere.lines[1], "Parakeet Unified English 0.6B is just as accurate and shows words while you speak. It's a 698 MB download.");
        let parakeet = ask(PARAKEET_ID, "en", &[PARAKEET_ID]).unwrap();
        assert_eq!((parakeet.title.as_str(), parakeet.switch), ("Keep Parakeet Unified English 0.6B", false));
        assert!(parakeet.lines[0].contains("shows words while you speak"));
        // Close enough in both ways to leave alone, though it isn't a pick.
        assert!(!ask(PARAKEET_ULTRA_ID, "en", &[]).unwrap().switch);
        // One public test puts Qwen ahead in English and the other doesn't, so Draftr claims nothing.
        assert!(!cohere.lines.join(" ").contains("Qwen"));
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
    fn nobody_is_sent_to_a_worse_model() {
        // Whisper beats the quick pick in Chinese, and Qwen beats Whisper.
        let whisper = ask(TURBO, "zh", &[TURBO]).unwrap();
        assert_eq!(whisper.title, "For Chinese, try Qwen3-ASR 1.7B");
        assert!(whisper.lines[0].contains("20% fewer mistakes in Chinese than Whisper Large v3 Turbo, and it's about 3 times as fast"), "{:?}", whisper.lines);
        let qwen = ask(QWEN3_ASR_1_7B_ID, "zh", &[QWEN3_ASR_1_7B_ID]).unwrap();
        assert!(!qwen.switch && qwen.lines[0].contains("fewest mistakes") && qwen.lines.last().unwrap().contains("If it feels slow, Cohere"));
        let cohere = ask(COHERE_NANO_ID, "zh", &[COHERE_NANO_ID]).unwrap();
        assert!(cohere.lines.last().unwrap().contains("Qwen3-ASR 1.7B makes about 30% fewer mistakes in Chinese than Cohere Transcribe 2.0 Nano, but takes about 4 times as long"));
        // Better, but slower: say both.
        let turkish = ask(QWEN3_ASR_1_7B_ID, "tr", &[]).unwrap();
        assert!(turkish.switch && turkish.lines[0].contains("30% fewer mistakes in Turkish than Qwen3-ASR 1.7B, but takes about 3 times as long"), "{:?}", turkish.lines);
        // In every language, a model that is clearly better than the pick is never talked down.
        for (language, _) in crate::storage::SPEECH_LANGUAGE_OPTIONS.iter().filter(|l| l.0 != "auto") {
            for entry in models::SPEECH_CATALOG {
                let said = ask(entry.id, language, &[]).unwrap();
                let Some(now) = data().models[entry.id].errors.get(*language) else { continue };
                if let Some(to) = data().models.iter().find(|m| said.switch && said.title.ends_with(name(m.0))) {
                    assert!(to.1.errors[*language][0] <= now[2], "{} {language}: {said:?}", entry.id);
                }
            }
        }
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn odd_cases_say_nothing_false() {
        // Someone's own model file can't be compared, so nothing is said against it.
        for own in ["whisper-cpp", "custom"] {
            let said = ask(own, "en", &[]).unwrap();
            assert!(!said.switch && said.title == "You use your own model file" && said.lines[0].contains("no public score"));
        }
        let none = ask("", "en", &[]).unwrap();
        assert!(none.switch && none.lines[0].starts_with("About 4 mistakes in 100 words of English"));
        // A language outside the list, or none chosen.
        assert_eq!(ask(COHERE_NANO_ID, "sv", &[]), None);
        assert_eq!(mistakes(COHERE_NANO_ID, "sv"), None);
        assert!(!ask(COHERE_NANO_ID, "auto", &[]).unwrap().switch);
        assert_eq!(role(COHERE_NANO_ID, "auto"), None);
        assert!(mistakes(COHERE_NANO_ID, "ja").unwrap().contains("characters"));
        assert!(mistakes(PARAKEET_ID, "de").is_none());
        // Every model and language can be asked about, and no sentence has an empty or broken number.
        for entry in models::SPEECH_CATALOG {
            for (code, _) in crate::storage::SPEECH_LANGUAGE_OPTIONS {
                let said = ask(entry.id, code, &[entry.id]).unwrap();
                let all = format!("{} {}", said.title, said.lines.join(" "));
                for bad in [" 0%", "-10%", " 0 times", " 1 times", "NaN", "inf "] {
                    assert!(!all.contains(bad), "{} {code}: {all}", entry.id);
                }
            }
        }
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn speed_comes_from_this_pc_when_both_were_tested() {
        let mut tested = SavedBenchmarks::default();
        for (id, rtf) in [(COHERE_NANO_ID, 0.2), (QWEN3_ASR_1_7B_ID, 2.0)] {
            let rec = BenchmarkRecord { task: "speech".into(), rtf: Some(rtf), score_pct: Some(100), ..Default::default() };
            tested.results.insert(models::benchmark_key_speech(id), rec);
        }
        let last = |tested: &SavedBenchmarks| advice(COHERE_NANO_ID, "zh", &|_| true, tested).unwrap().lines.pop().unwrap();
        assert!(last(&tested).contains("takes about 10 times as long on this PC"));
        // One good test can't be compared with a broken one.
        tested.results.get_mut(&models::benchmark_key_speech(COHERE_NANO_ID)).unwrap().score_pct = Some(10);
        assert!(last(&tested).contains("in our test"));
    }
}
