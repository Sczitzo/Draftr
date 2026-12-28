//! Presentation checks for Draftr (MIT, Sczitzo).

use regex::Regex;
use std::collections::BTreeMap;
use std::sync::LazyLock;

static WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\p{L}\p{N}_]+(?:['’][\p{L}\p{N}_]+)?").unwrap());
static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+(?:[.,:]\d+)*").unwrap());
static TECHNICAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?:[A-Za-z]:)?[\\/]*(?:[\w.-]+[\\/]+)+[\w.-]+|-{2,}[A-Za-z0-9][\w-]*|\b[A-Za-z_]\w*_\w+\b|\b[A-Za-z_][\w-]*\.[A-Za-z0-9][\w.-]*"
).unwrap()
});
static ARROW: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<[-=]+>|[-=]+>|<[-=]+|[→←↔↑↓]").unwrap());
static OPERATOR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r":=|[+*/=^%<>|&!~\\()\[\]{}$£€¥−×÷≤≥≠∧∨¬-]+").unwrap());
static BULLET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*[-*+]\s+(\S.*)$").unwrap());
static ORDERED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\s*)([0-9]+|[A-Za-z])([.)])\s+(\S.*)$").unwrap());
static DIVIDER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^:?-{3,}:?$").unwrap());
static BORDER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*\+(?:[-=]+\+)+\s*$").unwrap());
static SPOKEN_FILLER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*(?:you know|i mean|like|basically|actually|literally|sort of|kind of)\s*$")
        .unwrap()
});
static NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b[A-Z][\p{L}\p{N}_]*\b").unwrap());
static NAMED_FILLER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:um+|uh+|erm+|hmm+)$").unwrap());
static VOCAL_FILLER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(?:um+|uh+|erm+|hmm+)\b").unwrap());
static LEADING_CAUSE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(^|[^\p{L}\p{N}_])['’]cause($|[^\p{L}\p{N}_'’])").unwrap());
static PREAMBLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)^(?:sure\b|certainly\b|here(?:'s| is| are)\b|as an ai\b|i (?:can|will|cannot|can't) help\b)"
).unwrap()
});
static BACKTICKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"`+").unwrap());
/// One emoji, with its skin tone and joined parts. Symbols that show as plain text (♪, ☐, ™) are not emoji.
static EMOJI: LazyLock<Regex> = LazyLock::new(|| {
    let first = r"(?:[\p{Emoji_Presentation}❤[\p{Extended_Pictographic}&&[\x{1F000}-\x{1FFFF}]]]|[\p{Extended_Pictographic}--©®™]\x{FE0F})";
    let extra = r"[\x{FE0F}\p{Emoji_Modifier}\x{E0020}-\x{E007F}]*";
    Regex::new(&format!(
        r"\p{{Regional_Indicator}}{{2}}|[0-9#*]\x{{FE0F}}?\x{{20E3}}|{first}{extra}(?:\x{{200D}}\p{{Extended_Pictographic}}{extra})*"
    ))
    .unwrap()
});
static URL_SPAN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)\b(?:https?://|www\.)[^\s<>"'`)\]]+"#).unwrap());
static EMAIL_SPAN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}").unwrap());
static FENCED_CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)```.*?```").unwrap());
static NEWLINE_CMD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?P<pre>[ \t,]*)\b(?P<cmd>new\s+(?:paragraph|line))\b(?P<post>[ \t,.]*)")
        .unwrap()
});
static DANGLING_PAUSE_PHRASE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\.[ \t]+((?:about|at|for|from|in|of|on|to|with|without)[ \t]+(?:here|there|this|that|these|those|it|them|me|us|you|him|her))[ \t]*([.!?])?[ \t]*$").unwrap()
});
static POSSIBLE_PERIOD_PAUSE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\.[ \t]+(?:a|an|and|the|about|at|but|for|from|in|of|on|or|to|with|without|what|that|whether|if|because|before|after|until|unless|while)[ \t]+\S").unwrap()
});
static POSSIBLE_DANGLING_PAUSE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(on|in|to|for|of|with|from|about|into|at|the|an|my|our|your|their|and|or|but)([.?])[ \t]+\S").unwrap()
});
static SCRATCH_CMD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?P<sep>(?:\s*[,;—]\s*|\s+--?\s+|\s*[.!?]+\s+|\s+))(?P<cmd>scratch\s+that|delete\s+that)\b(?P<after>[ \t]*(?:[.!?]+|[,;])?[ \t]*)",
    )
    .unwrap()
});

fn words(text: &str) -> Vec<String> {
    WORD.find_iter(text)
        .map(|word| word.as_str().to_lowercase().replace('’', "'"))
        .collect()
}

/// Join a bare trailing prepositional phrase without guessing where complete sentences end.
pub(crate) fn join_dangling_pause_phrase(text: &str) -> Option<String> {
    let (left, phrase, mark) = trailing_pause_phrase(text)?;
    if matches!(mark, "?" | "!") {
        return None;
    }
    Some(format!("{left} {}{mark}", phrase.to_ascii_lowercase()))
}

fn is_dangling_pause_match(text: &str, word: &str, punct_start: usize, full_end: usize) -> bool {
    let Some(left) = pause_period_body(text, punct_start, full_end) else {
        return false;
    };
    let w = word.to_ascii_lowercase();
    if matches!(
        w.as_str(),
        "of" | "with" | "into" | "the" | "an" | "my" | "our" | "your" | "their" | "and" | "or"
            | "but"
    ) {
        return true;
    }
    if matches!(w.as_str(), "on" | "in") && !text[punct_start..].starts_with('?') {
        return false;
    }
    let left_sentence = &left[find_sentence_start(left, left.len())..];
    let left_words: Vec<&str> = WORD.find_iter(left_sentence).map(|m| m.as_str()).collect();
    if left_words.len() < 3 {
        return false;
    }
    if left_words.iter().take(2).any(|tok| {
        matches!(
            tok.to_ascii_lowercase().replace('’', "'").as_str(),
            "what"
                | "what's"
                | "who"
                | "who's"
                | "whom"
                | "whose"
                | "where"
                | "where's"
                | "which"
                | "how"
                | "how's"
        )
    }) {
        return false;
    }
    if w == "in"
        && left_words[left_words.len() - 2]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit())
    {
        return false;
    }
    true
}

fn has_dangling_pause_before(text: &str, pos: usize) -> bool {
    POSSIBLE_DANGLING_PAUSE.captures_iter(text).any(|caps| {
        let (Some(full), Some(word), Some(punct)) = (caps.get(0), caps.get(1), caps.get(2)) else {
            return false;
        };
        punct.end() <= pos
            && pos < full.end()
            && is_dangling_pause_match(text, word.as_str(), punct.start(), full.end())
    })
}

pub(crate) fn has_possible_period_pause(text: &str) -> bool {
    if text.contains(['\r', '\n']) {
        return false;
    }
    POSSIBLE_PERIOD_PAUSE
        .find_iter(text)
        .any(|split| pause_period_body(text, split.start(), split.end()).is_some())
        || POSSIBLE_DANGLING_PAUSE.captures_iter(text).any(|caps| {
            let (Some(full), Some(word), Some(punct)) = (caps.get(0), caps.get(1), caps.get(2))
            else {
                return false;
            };
            is_dangling_pause_match(text, word.as_str(), punct.start(), full.end())
        })
}

pub(crate) fn keeps_short_followup(input: &str, output: &str) -> bool {
    let Some((_, phrase, mark @ ("?" | "!"))) = trailing_pause_phrase(input) else { return true };
    trailing_pause_phrase(output).is_some_and(|(_, candidate, ending)| {
        phrase.eq_ignore_ascii_case(candidate) && mark == ending
    })
}

fn trailing_pause_phrase(text: &str) -> Option<(&str, &str, &str)> {
    if text.contains(['\r', '\n']) {
        return None;
    }
    let captures = DANGLING_PAUSE_PHRASE.captures(text)?;
    let split = captures.get(0)?;
    let phrase = captures.get(1)?.as_str();
    let left = pause_period_body(text, split.start(), split.end())?;
    if phrase.chars().skip(1).any(char::is_uppercase) {
        return None;
    }
    Some((left, phrase, captures.get(2).map_or("", |mark| mark.as_str())))
}

fn pause_period_body(text: &str, period: usize, following: usize) -> Option<&str> {
    let left = &text[..period];
    let left_sentence = &left[find_sentence_start(left, left.len())..];
    let mut left_words = WORD.find_iter(left_sentence);
    left_words.next()?;
    let last = left_words.last()?;
    let final_word = last.as_str();
    if last.end() != left_sentence.len()
        || final_word.chars().count() < 2
        || !final_word.chars().all(char::is_alphabetic)
        || is_short_abbreviation(final_word)
        || matches!(final_word.to_ascii_lowercase().as_str(), "period" | "stop")
        || is_inside_quotes_or_backticks(text, period, following)
        || URL_SPAN.find_iter(left).any(|span| span.end() == left.len())
        || EMAIL_SPAN.find_iter(left).any(|span| span.end() == left.len())
        || technical_literal_matches(left).iter().any(|(_, end, _)| *end == left.len())
    {
        return None;
    }
    Some(left)
}

fn is_short_abbreviation(word: &str) -> bool {
    matches!(word.to_ascii_lowercase().as_str(),
        "etc" | "vs" | "dr" | "mr" | "mrs" | "ms" | "prof" | "inc"
            | "ltd" | "jr" | "sr" | "st" | "approx" | "dept" | "est" | "fig"
    )
}

fn question_mark_anchors(text: &str) -> Vec<(String, usize)> {
    let mut occurrences = std::collections::HashMap::new();
    let mut questions = Vec::new();
    for word in WORD.find_iter(text) {
        let key = word.as_str().to_lowercase().replace('’', "'");
        let occurrence = occurrences.entry(key.clone()).or_insert(0);
        *occurrence += 1;
        if text[word.end()..].starts_with('?') {
            questions.push((key, *occurrence));
        }
    }
    questions
}

pub(crate) fn may_start_question(word: &str) -> bool {
    matches!(word, "can" | "could" | "should" | "would" | "will" | "is" | "are" | "does" | "did"
        | "do" | "have" | "has" | "had" | "was" | "were" | "may" | "might" | "shall"
        | "what" | "where" | "why" | "how" | "who")
}

// Avoid a second listen for ordinary unpunctuated speech. A direct question
// followed by a new subject is a candidate, never evidence by itself.
pub(crate) fn possible_missing_question(left: &str, next: &str) -> bool {
    if !left.ends_with(char::is_alphabetic)
        || left.contains(['.', '?', '!', ':', ';', '"', '\n', '`'])
        || !next.starts_with(char::is_uppercase)
    {
        return false;
    }
    let mut words = left.split_whitespace();
    let auxiliary = words.next().unwrap_or_default().to_ascii_lowercase();
    let subject = words.next().unwrap_or_default().to_ascii_lowercase();
    let pronoun = |word: &str| matches!(word, "i" | "we" | "you" | "he" | "she" | "they" | "it");
    matches!(auxiliary.as_str(), "do" | "does" | "did" | "can" | "could" | "will" | "would"
        | "should" | "have" | "has" | "is" | "are" | "was" | "were")
        && pronoun(&subject)
        && words.next().is_some()
        && pronoun(&next.split_whitespace().next().unwrap_or_default().to_ascii_lowercase())
}

pub(crate) fn clipped_question_context(left: &str, next: &str, context: &str) -> bool {
    if !left.ends_with('?') || context.contains(['.', '?', '!', ',']) {
        return false;
    }
    let heard = words(context);
    let start = words(left);
    let rest = words(next);
    heard.len() >= start.len() + 2
        && heard.len() < start.len() + rest.len()
        && heard.starts_with(&start)
        && rest.starts_with(&heard[start.len()..])
}

/// Move or restore a question mark only when overlapping speech confirms where it belongs.
pub(crate) fn repair_question_pause(left: &mut String, continuation: &mut [String], context: &str) -> Option<()> {
    let left_body = left.strip_suffix('?').unwrap_or(left);
    let right = continuation.join(" ");
    let left_words: Vec<_> = WORD.find_iter(left_body).collect();
    let right_words: Vec<_> = WORD.find_iter(&right).collect();
    let spoken: Vec<_> = WORD.find_iter(context).collect();
    let anchor = left_words.get(left_words.len().checked_sub(3)?..)?;
    let first = right_words.first()?;
    if anchor.last()?.end() != left_body.len() || first.start() != 0 || right_words.len() < 2
        || URL_SPAN.find_iter(left_body).any(|span| span.end() == left_body.len())
        || technical_literal_matches(left_body).iter().any(|(_, end, _)| *end == left_body.len())
    {
        return None;
    }
    let same_word = |a: &regex::Match<'_>, b: &regex::Match<'_>| {
        a.as_str().to_lowercase() == b.as_str().to_lowercase()
    };
    let mut matches = spoken.windows(anchor.len() + 2).enumerate().filter(|(_, words)| {
        words.iter().zip(anchor.iter().chain(&right_words[..2])).all(|(a, b)| same_word(a, b))
    });
    let (start, words) = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    let first_heard = words[anchor.len()];
    let separator = context[words[anchor.len() - 1].end()..first_heard.start()].trim();
    if !left.ends_with('?') {
        if separator != "?"
            || start + anchor.len() != left_words.len()
            || !spoken.iter().zip(&left_words).all(|(a, b)| same_word(a, b))
            || SENTENCE_END.is_match(&context[..words[anchor.len() - 1].end()])
        {
            return None;
        }
        left.push('?');
        return Some(());
    }
    if !matches!(separator, "" | ",") {
        return None;
    }
    let aligned: Vec<_> = right_words.iter().zip(&spoken[start + anchor.len()..])
        .take_while(|(original, heard)| same_word(original, heard))
        .collect();
    let (end, heard_end) = aligned.iter().copied()
        .find(|(_, heard)| context[heard.end()..].starts_with('?'))?;
    if end.end() == first.end()
        || SENTENCE_END.is_match(&context[first_heard.start()..heard_end.end()])
        || SENTENCE_END.is_match(&right[..end.end()])
    {
        return None;
    }
    let ending = &right[end.end()..];
    let old_mark_len = match ending.strip_prefix(['.', '?']) {
        Some(rest) if rest.is_empty() || rest.starts_with(char::is_whitespace) => 1,
        None if ending.is_empty() => 0,
        _ => return None,
    };
    let mut offset = 0;
    for piece in continuation {
        let next = offset + piece.len() + 1;
        if (offset..next).contains(&end.end()) {
            let at = end.end() - offset;
            piece.replace_range(at..at + old_mark_len, "?");
        }
        if let Some((original, heard)) = aligned.iter().find(|(original, _)| {
            original.start() == offset && offset < end.end()
        }) {
            piece.replace_range(..original.as_str().len(), heard.as_str());
        }
        offset = next;
    }
    left.pop();
    left.push_str(separator);
    Some(())
}

pub(crate) fn keep_repaired_question_marks(input: &str, cleaned: String) -> Result<String, String> {
    if input.matches('?').count() != cleaned.matches('?').count()
        || question_mark_anchors(input) != question_mark_anchors(&cleaned)
    {
        return Err("Cleanup changed the resolved question punctuation".into());
    }
    Ok(cleaned)
}

fn tokens<'a>(pattern: &'static Regex, text: &'a str) -> impl Iterator<Item = &'a str> {
    pattern.find_iter(text).map(|m| m.as_str())
}

fn technical_literal_matches(text: &str) -> Vec<(usize, usize, &str)> {
    TECHNICAL
        .find_iter(text)
        .filter_map(|m| {
            let value = m.as_str();
            let previous = text[..m.start()].chars().next_back();
            let preceded_by_word = previous.is_some_and(|c| c.is_alphanumeric() || c == '_');
            let flag = value.starts_with("--") && !value.contains(['/', '\\']);
            if preceded_by_word || (flag && previous == Some('-')) {
                return None;
            }
            let trimmed = value.trim_end_matches(['.', ',']);
            Some((m.start(), m.start() + trimmed.len(), trimmed))
        })
        .collect()
}

fn technical_literals(text: &str) -> impl Iterator<Item = &str> {
    technical_literal_matches(text)
        .into_iter()
        .map(|(_, _, value)| value)
}

fn inline_code_ranges(text: &str) -> Vec<(usize, usize)> {
    let runs: Vec<_> = BACKTICKS.find_iter(text).collect();
    let mut ranges = Vec::new();
    let mut position = 0;
    while let Some(open) = runs.get(position) {
        if let Some((end, close)) = runs
            .iter()
            .enumerate()
            .skip(position + 1)
            .take_while(|(_, close)| !text[open.end()..close.start()].contains('\n'))
            .find(|(_, close)| close.len() == open.len())
        {
            ranges.push((open.end(), close.start()));
            position = end + 1;
        } else {
            position += 1;
        }
    }
    ranges
}

fn inline_code_full_ranges(text: &str) -> Vec<(usize, usize)> {
    let runs: Vec<_> = BACKTICKS.find_iter(text).collect();
    let mut ranges = Vec::new();
    let mut position = 0;
    while let Some(open) = runs.get(position) {
        if let Some((end, close)) = runs
            .iter()
            .enumerate()
            .skip(position + 1)
            .take_while(|(_, close)| !text[open.end()..close.start()].contains('\n'))
            .find(|(_, close)| close.len() == open.len())
        {
            ranges.push((open.start(), close.end()));
            position = end + 1;
        } else {
            position += 1;
        }
    }
    ranges
}

fn is_standard_dot_abbrev_with_dot(text: &str, end: usize, value: &str) -> bool {
    text[end..].starts_with('.')
        && matches!(
            value.to_ascii_lowercase().as_str(),
            "a.m" | "p.m" | "e.g" | "i.e" | "u.s" | "u.k" | "m.p.h"
        )
}

fn technical_literals_match(raw: &str, formatted: &str) -> bool {
    let raw_lits = technical_literal_matches(raw);
    let fmt_lits = technical_literal_matches(formatted);
    if raw_lits.len() != fmt_lits.len() {
        return false;
    }
    if raw_lits.is_empty() {
        return true;
    }
    let code_ranges = inline_code_ranges(formatted);
    raw_lits.into_iter().zip(fmt_lits).all(|((_, re, r), (fs, fe, f))| {
        r == f
            || (is_standard_dot_abbrev_with_dot(raw, re, r)
                && is_standard_dot_abbrev_with_dot(formatted, fe, f)
                && r.eq_ignore_ascii_case(f))
            || (r.to_lowercase() == f.to_lowercase()
                && code_ranges.iter().any(|&(cs, ce)| fs >= cs && fe <= ce))
    })
}

fn is_negative_word(word: &str) -> bool {
    matches!(
        word,
        "no" | "not" | "never" | "neither" | "nor" | "without" | "cannot"
    ) || word.ends_with("n't")
}

/// Added to an AI instruction when the text is in a language where "um" or "er" is a word, such as
/// German ("er" means "he"). Empty when the AI may treat both as hesitations.
pub(crate) fn keep_words_instruction(text: &str, language: &str) -> String {
    [("um", um_must_stay(text, language)), ("er", er_must_stay(text, language))]
        .into_iter()
        .filter(|(_, stays)| *stays)
        .map(|(word, _)| format!(" In this text, \"{word}\" is a word and not a filler, so keep it."))
        .collect()
}

/// Everyday words of the two languages in Draftr's menu where "um" is a word: German ("um drei Uhr")
/// and Portuguese ("um carro"). Words that English also uses, such as "die" and "as", are left out.
const UM_LANGUAGE_WORDS: &[&str] = &[
    "aber", "amanhã", "auch", "auf", "bitte", "das", "dass", "dem", "der", "ein", "eine", "einem", "einen",
    "einer", "ela", "ele", "em", "está", "eu", "foi", "für", "haben", "heute", "hoje", "ich", "isso", "ist",
    "minha", "morgen", "na", "nicht", "não", "para", "que", "sich", "sie", "sind", "sua", "uhr", "uma", "und",
    "uns", "von", "você", "wie", "wir", "zu", "é",
];

/// Everyday words of German ("er kommt", he comes) and Dutch ("er is", there is), where "er" is a word.
/// Words that English or its names also use, such as "hat", "van" and "von", are left out.
const ER_LANGUAGE_WORDS: &[&str] = &[
    "aan", "aber", "auch", "auf", "bitte", "das", "dass", "dat", "dem", "dit", "een", "ein", "eine", "einem",
    "einen", "einer", "für", "geen", "geht", "heeft", "het", "heute", "hier", "ich", "ik", "ist", "kann", "kommt",
    "maar", "macht", "mit", "morgen", "naar", "nicht", "niet", "nog", "ook", "sagt", "sagte", "sich", "sie",
    "sind", "staat", "und", "voor", "wie", "wir", "wird", "wordt", "zijn", "zu",
];

/// English stopwords that say nothing here, because German or Portuguese has them or borrows them.
const SHARED_WITH_UM_LANGUAGES: &[&str] = &[
    "a", "all", "am", "an", "as", "do", "for", "her", "i", "in", "just", "like", "me", "more", "most", "no",
    "not", "now", "off", "ok", "okay", "over", "same", "so", "still", "uh", "um", "up", "us", "was", "will",
];

/// Whether "um" is a word in this text and not a hesitation. `language` is the chosen speech language.
/// With Auto-detect the model doesn't report what it heard, so the words around "um" decide, and
/// "um" stays when they don't. Someone set to English can still paste or dictate German.
pub(crate) fn um_is_a_word(text: &str, language: &str) -> bool {
    judge(text, language, "um", &["de", "pt"], UM_LANGUAGE_WORDS) != Um::Filler
}

/// Like [`um_is_a_word`], but false when the text gives no hint. Then AI cleanup may decide,
/// because it can tell "Great job um everyone" from "Bleib still um acht".
pub(crate) fn um_must_stay(text: &str, language: &str) -> bool {
    judge(text, language, "um", &["de", "pt"], UM_LANGUAGE_WORDS) == Um::Word
}

/// The same for "er": "he" in German and "there" in Dutch. Only AI cleanup ever takes "er" out.
pub(crate) fn er_must_stay(text: &str, language: &str) -> bool {
    judge(text, language, "er", &["de", "nl", "da", "no", "nb", "sv"], ER_LANGUAGE_WORDS) == Um::Word
}

#[derive(PartialEq)]
enum Um { Filler, Unsure, Word }

fn judge(text: &str, language: &str, target: &str, languages: &[&str], language_words: &[&str]) -> Um {
    if !plain_words(text).any(|word| word == target) {
        return Um::Filler;
    }
    let auto = match language.to_ascii_lowercase().as_str() {
        code if languages.contains(&code) => return Um::Word,
        "auto" => true,
        "en" => false,
        _ => return Um::Filler,
    };
    let (mut english, mut other) = (0, 0);
    for word in text.split_whitespace() {
        let word = word.trim_matches(|c: char| !c.is_alphanumeric());
        // "EU", "NA" and "FOI" are abbreviations.
        if word.chars().count() > 1 && word.chars().all(char::is_uppercase) {
            continue;
        }
        let word = word.to_lowercase().replace('’', "'");
        if language_words.contains(&word.as_str()) {
            other += 1;
        } else if is_english_stopword(&word)
            && !SHARED_WITH_UM_LANGUAGES.contains(&word.as_str())
            // Dutch has these two: "Er is een probleem."
            && !(target == "er" && matches!(word.as_str(), "is" | "we"))
        {
            english += 1;
        }
    }
    let is_word = if auto {
        // "Um, sounds good." starts with a hesitation. ", um," does not tell: "Três, dois, um, zero."
        let hesitates = text.trim_start().to_lowercase().starts_with(&format!("{target},"));
        english + i32::from(hesitates) <= other
    } else {
        // One German name or article in an English sentence is not enough.
        english + 2 <= other
    };
    match (is_word, other) {
        (false, _) => Um::Filler,
        (true, 0) => Um::Unsure,
        (true, _) => Um::Word,
    }
}

fn plain_words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).map(str::to_lowercase)
}

/// Whether `after` lost a `target` ("um" or "er") that `before` had: the word next to it now stands
/// without it more often than before. So it may go together with that word, or when it was said twice.
fn loses_word(before: &str, after: &str, target: &str) -> bool {
    let words = |text: &str| {
        let mut words: Vec<_> = plain_words(text)
            .filter(|word| !matches!(word.as_str(), "uh" | "uhh" | "eh" | "äh" | "ähm" | "öh" | "hm" | "hmm" | "erm"))
            .collect();
        words.dedup();
        words
    };
    let (before, after) = (words(before), words(after));
    let without_before = |words: &[String], next: &str| {
        (0..words.len()).filter(|&at| words[at] == next && (at == 0 || words[at - 1] != target)).count()
    };
    let without_after = |words: &[String], previous: &str| {
        (0..words.len()).filter(|&at| words[at] == previous && words.get(at + 1).is_none_or(|w| w != target)).count()
    };
    before.iter().enumerate().filter(|(_, word)| *word == target).any(|(at, _)| match before.get(at + 1) {
        Some(next) => without_before(&after, next) > without_before(&before, next),
        None => at > 0 && without_after(&after, &before[at - 1]) > without_after(&before, &before[at - 1]),
    })
}

pub(crate) fn is_vocal_filler_word(word: &str) -> bool {
    NAMED_FILLER.is_match(word)
}

fn filler(word: &str) -> bool {
    is_vocal_filler_word(word)
}

fn is_intra_word_english_hyphen(
    text: &str,
    start: usize,
    end: usize,
    tech_ranges: &[(usize, usize)],
) -> bool {
    if &text[start..end] != "-"
        || tech_ranges.iter().any(|&(ts, te)| start < te && end > ts)
    {
        return false;
    }
    let left_alpha = text[..start]
        .chars()
        .rev()
        .take_while(|c| c.is_alphabetic())
        .count();
    let right_alpha = text[end..]
        .chars()
        .take_while(|c| c.is_alphabetic())
        .count();
    if left_alpha == 0 || right_alpha == 0 || (left_alpha < 2 && right_alpha < 2) {
        return false;
    }
    let left_boundary_ok = text[..start]
        .chars()
        .rev()
        .nth(left_alpha)
        .is_none_or(|c| c.is_whitespace() || matches!(c, '(' | '[' | '{' | '"' | '“' | '\'' | '‘'));
    let right_boundary_ok = text[end..]
        .chars()
        .nth(right_alpha)
        .is_none_or(|c| {
            c.is_whitespace()
                || matches!(
                    c,
                    '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '}' | '"' | '”' | '\'' | '’'
                )
        });
    left_boundary_ok && right_boundary_ok
}

fn filtered_operator_matches(text: &str) -> Vec<(usize, usize, &str)> {
    let tech_ranges: Vec<(usize, usize)> = technical_literal_matches(text)
        .into_iter()
        .map(|(s, e, _)| (s, e))
        .collect();
    OPERATOR
        .find_iter(text)
        .filter(|m| !is_intra_word_english_hyphen(text, m.start(), m.end(), &tech_ranges))
        .map(|m| (m.start(), m.end(), m.as_str()))
        .collect()
}

fn ordered_words(words: &[String]) -> Vec<&str> {
    let mut result = Vec::new();
    for word in words
        .iter()
        .map(String::as_str)
        .filter(|word| !filler(word))
    {
        if result.last() != Some(&word) {
            result.push(word);
        }
    }
    result
}

fn without_comma_fillers(raw: &str) -> String {
    let mut parts = raw.split(',').peekable();
    let mut result = parts.next().unwrap_or_default().to_owned();
    while let Some(part) = parts.next() {
        if parts.peek().is_none() || !SPOKEN_FILLER.is_match(part) {
            result.push(',');
            result.push_str(part);
        }
    }
    result
}

/// `raw` without the comma-separated fillers that `cleaned` left out. Each one may stay or go on its own.
fn without_dropped_fillers(raw: &str, cleaned: &str) -> String {
    let after = words(cleaned);
    let after = ordered_words(&after);
    let parts: Vec<&str> = raw.split(',').collect();
    // How many of the cleaned words `part` accounts for, after the first `used` of them.
    let follow = |part: &[String], mut used: usize| {
        for word in part.iter().filter(|word| !filler(word)) {
            if used > 0 && after[used - 1] == word {
                continue;
            }
            if !after.get(used).is_some_and(|next| words_match_loose(next, word)) {
                return None;
            }
            used += 1;
        }
        Some(used)
    };
    // For each part: the counts it can reach, each with the count before it and whether it was kept.
    let mut steps: Vec<BTreeMap<usize, (usize, bool)>> = Vec::with_capacity(parts.len());
    let mut reached = vec![0];
    for (i, part) in parts.iter().enumerate() {
        let may_go = i > 0 && i + 1 < parts.len() && SPOKEN_FILLER.is_match(part);
        let part = words(part);
        let mut step = BTreeMap::new();
        for used in reached {
            if let Some(now) = follow(&part, used) {
                step.insert(now, (used, true));
            }
            if may_go {
                step.entry(used).or_insert((used, false));
            }
        }
        reached = step.keys().copied().collect();
        // A very long run of fillers has too many ways to match. Callers also try all and none.
        if reached.len() > 64 {
            return raw.to_owned();
        }
        steps.push(step);
    }
    let mut used = after.len();
    let mut kept = Vec::with_capacity(parts.len());
    for (part, step) in parts.iter().zip(&steps).rev() {
        let Some(&(before, keep)) = step.get(&used) else {
            return raw.to_owned();
        };
        if keep {
            kept.push(*part);
        }
        used = before;
    }
    kept.reverse();
    kept.join(",")
}

/// The word checks do not see emoji or code fences. The answer may not add, swap or lose one.
/// A spoken "emoji" or "smiley" may become one emoji, and "emojis" several.
fn keeps_emoji_and_fences(raw: &str, formatted: &str) -> bool {
    let fences = |text| tokens(&BACKTICKS, text).filter(|run| run.len() >= 3).count();
    if fences(raw) != fences(formatted) {
        return false;
    }
    let emoji = |text| tokens(&EMOJI, text).map(|e| e.replace('\u{FE0F}', "")).collect::<Vec<_>>();
    let mut missing: BTreeMap<String, isize> = BTreeMap::new();
    for one in emoji(raw) {
        *missing.entry(one).or_default() += 1;
    }
    for one in emoji(formatted) {
        *missing.entry(one).or_default() -= 1;
    }
    if missing.values().any(|&count| count > 0) {
        return false;
    }
    let added = -missing.values().sum::<isize>();
    if added == 0 {
        return true;
    }
    let (before, after) = (words(raw), words(formatted));
    let used_up = |names: &[&str]| {
        let count = |list: &[String]| list.iter().filter(|word| names.contains(&word.as_str())).count() as isize;
        count(&before) - count(&after)
    };
    used_up(&["emojis"]) > 0 || added <= used_up(&["emoji", "emoji's", "emoticon", "smiley", "winky"])
}

fn is_possessive_s_pair(a: &str, b: &str) -> bool {
    let check = |plain: &str, poss: &str| {
        plain.len() >= 3
            && poss.len() == plain.len() + 1
            && plain.ends_with('s')
            && poss.ends_with("'s")
            && &poss[..poss.len() - 2] == &plain[..plain.len() - 1]
            && !matches!(
                plain,
                "its"
                    | "hes"
                    | "shes"
                    | "thats"
                    | "whats"
                    | "whos"
                    | "wheres"
                    | "hows"
                    | "heres"
                    | "theres"
                    | "lets"
                    | "ours"
                    | "yours"
                    | "theirs"
                    | "hers"
            )
    };
    check(a, b) || check(b, a)
}

fn words_match_loose(a: &str, b: &str) -> bool {
    a == b || is_possessive_s_pair(a, b)
}

fn operator_contexts_match(a: &[(Vec<String>, &str)], b: &[(Vec<String>, &str)]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b.iter()).all(|((aw, aop), (bw, bop))| {
            aop == bop
                && aw.len() == bw.len()
                && aw
                    .iter()
                    .zip(bw.iter())
                    .all(|(x, y)| words_match_loose(x, y))
        })
}

/// `sources` are `raw` and the versions of it without some of its fillers. The answer must match one.
fn same_words(raw: &str, sources: &[&str], cleaned: &str, vocabulary: &str) -> bool {
    let before = words(raw);
    let after = words(cleaned);
    if before.is_empty() || after.is_empty() || after.len() > before.len() * 5 / 4 + 2 {
        return false;
    }
    if !tokens(&NUMBER, raw).eq(tokens(&NUMBER, cleaned))
        || !technical_literals_match(raw, cleaned)
        || (PREAMBLE.is_match(cleaned.trim()) && !PREAMBLE.is_match(raw.trim()))
    {
        return false;
    }
    if !before
        .iter()
        .map(String::as_str)
        .filter(|w| is_negative_word(w))
        .eq(after.iter().map(String::as_str).filter(|w| is_negative_word(w)))
    {
        return false;
    }
    let vocab_entries = crate::storage::vocab_words(vocabulary);
    let names = tokens(&NAME, raw).filter(|name| !NAMED_FILLER.is_match(name));
    for term in names.chain(vocab_entries.iter().map(String::as_str)) {
        let terms = words(term);
        let count = |in_words: &[String], word: &str| {
            in_words
                .iter()
                .filter(|v| words_match_loose(v, word))
                .count()
        };
        if terms
            .iter()
            .all(|word| count(&before, word) >= count(&terms, word))
            && terms
                .iter()
                .any(|word| count(&after, word) < count(&terms, word))
        {
            return false;
        }
    }
    let aft_ord = ordered_words(&after);
    sources.iter().any(|source| {
        let source = words(source);
        let src_ord = ordered_words(&source);
        src_ord.len() == aft_ord.len()
            && src_ord
                .iter()
                .zip(aft_ord.iter())
                .all(|(a, b)| words_match_loose(a, b))
            && after
                .iter()
                .all(|word| source.iter().any(|s| words_match_loose(s, word)))
    })
}

fn operator_context(text: &str) -> Vec<(Vec<String>, &str)> {
    let mut context = Vec::new();
    let mut position = 0;
    let content = |part: &str| {
        let mut words = words(part);
        words.retain(|word| !filler(word));
        words.dedup();
        words
    };
    for (start, end, op) in filtered_operator_matches(text) {
        context.push((content(&text[position..start]), op));
        position = end;
    }
    context.push((content(&text[position..]), ""));
    context
}

fn inline_code(text: &str) -> Vec<(&str, &str)> {
    let runs: Vec<_> = BACKTICKS.find_iter(text).collect();
    let mut spans = Vec::new();
    let mut position = 0;
    while let Some(open) = runs.get(position) {
        if let Some((end, close)) = runs
            .iter()
            .enumerate()
            .skip(position + 1)
            .take_while(|(_, close)| !text[open.end()..close.start()].contains('\n'))
            .find(|(_, close)| close.len() == open.len())
        {
            spans.push((open.as_str(), &text[open.end()..close.start()]));
            position = end + 1;
        } else {
            position += 1;
        }
    }
    spans
}

fn cells(line: &str) -> Option<Vec<&str>> {
    if !line.contains('|') {
        return None;
    }
    let mut cells = Vec::new();
    let mut start = 0;
    let mut ticks = 0;
    let mut characters = line.char_indices().peekable();
    while let Some((index, character)) = characters.next() {
        match character {
            '\\' => {
                characters.next();
            }
            '`' => {
                let mut run = 1;
                while characters.next_if(|(_, c)| *c == '`').is_some() {
                    run += 1;
                }
                if ticks == 0 {
                    ticks = run;
                } else if ticks == run {
                    ticks = 0;
                }
            }
            '|' if ticks == 0 => {
                cells.push(line[start..index].trim());
                start = index + 1;
            }
            _ => {}
        }
    }
    if ticks != 0 {
        return None;
    }
    cells.push(line[start..].trim());
    if line.trim_start().starts_with('|') {
        cells.remove(0);
    }
    if line.trim_end().ends_with('|') && cells.last() == Some(&"") {
        cells.pop();
    }
    (cells.len() >= 2).then_some(cells)
}

fn flatten_tables(raw: &str, formatted: &str) -> Option<Vec<String>> {
    let raw_words = words(raw);
    let mut lines = formatted.lines().peekable();
    let mut result = Vec::new();
    while let Some(line) = lines.next() {
        let header = cells(line).filter(|header| {
            lines
                .peek()
                .and_then(|line| cells(line))
                .is_some_and(|divider| {
                    header.len() == divider.len()
                        && divider.iter().all(|cell| DIVIDER.is_match(cell))
                })
        });
        let Some(header) = header else {
            result.push(line.to_owned());
            continue;
        };
        lines.next();
        let neutral = ["item", "detail", "details", "value", "category", "measure"];
        let kept: Vec<_> = header
            .iter()
            .copied()
            .filter(|cell| {
                let lower = cell.to_lowercase();
                !neutral.contains(&lower.as_str()) || raw_words.contains(&lower)
            })
            .collect();
        result.push(kept.join(" "));
        lines.peek().and_then(|line| cells(line))?;
        while let Some(row) = lines.peek().and_then(|line| cells(line)) {
            if row.len() != header.len() || row.contains(&"") {
                return None;
            }
            result.push(row.join(" "));
            lines.next();
        }
    }
    Some(result)
}

fn marker_value(marker: &str, start: &str) -> Option<usize> {
    if start == "1" {
        marker.parse().ok()
    } else if marker.len() == 1 && marker.as_bytes()[0].is_ascii_alphabetic() {
        Some(marker.as_bytes()[0] as usize)
    } else {
        None
    }
}

fn strip_lists(lines: &mut [String]) {
    let mut index = 0;
    while index < lines.len() {
        if let Some(bullet) = BULLET.captures(&lines[index]) {
            lines[index] = bullet[1].to_owned();
        } else if let Some(first) = ORDERED.captures(&lines[index]) {
            let start = &first[2];
            if matches!(start, "1" | "A" | "a") {
                let mut expected = marker_value(start, start).unwrap();
                let mut replacements = Vec::new();
                for (offset, line) in lines[index..].iter().enumerate() {
                    if line.trim().is_empty() {
                        continue;
                    }
                    let Some(item) = ORDERED.captures(line) else {
                        break;
                    };
                    if item[1] != first[1]
                        || item[3] != first[3]
                        || marker_value(&item[2], start) != Some(expected)
                    {
                        break;
                    }
                    replacements.push((index + offset, item[4].to_owned()));
                    expected += 1;
                }
                if replacements.len() >= 2 {
                    index = replacements.last().unwrap().0;
                    for (position, item) in replacements {
                        lines[position] = item;
                    }
                }
            }
        }
        index += 1;
    }
}

pub(crate) fn has_whole_word_boundaries(text: &str, start: usize, end: usize) -> bool {
    let matched = &text[start..end];
    let Some(first) = matched.chars().next() else {
        return false;
    };
    let Some(last) = matched.chars().next_back() else {
        return false;
    };
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    if let Some(prev) = text[..start].chars().next_back() {
        if is_word(first) {
            if is_word(prev) {
                return false;
            }
        } else if is_word(prev) || prev == first {
            return false;
        }
    }
    if let Some(next) = text[end..].chars().next() {
        if is_word(last) {
            if is_word(next) {
                return false;
            }
        } else if is_word(next) || next == last {
            return false;
        }
    }
    true
}

fn split_structured_vocab(term: &str) -> Option<Vec<String>> {
    let alnum_count = term.chars().filter(|c| c.is_alphanumeric()).count();
    if alnum_count < 4 {
        return None;
    }
    let chars: Vec<char> = term.chars().collect();
    let mut has_structure = term.contains(['.', '-', '_']);
    let mut parts = Vec::new();
    let mut cur = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if matches!(c, '.' | '-' | '_') || c.is_whitespace() {
            if !cur.is_empty() {
                parts.push(std::mem::take(&mut cur));
            }
            continue;
        }
        if !cur.is_empty() {
            let prev = chars[i - 1];
            let next = chars.get(i + 1).copied();
            let is_camel = (prev.is_lowercase() && c.is_uppercase())
                || (prev.is_uppercase()
                    && c.is_uppercase()
                    && next.is_some_and(char::is_lowercase));
            if is_camel {
                has_structure = true;
                parts.push(std::mem::take(&mut cur));
            }
        }
        cur.push(c);
    }
    if !cur.is_empty() {
        parts.push(cur);
    }
    (has_structure && parts.len() >= 2).then_some(parts)
}

fn is_common_english_homograph_usage(text: &str, start: usize, end: usize, term: &str) -> bool {
    let matched = &text[start..end];
    if !matched.chars().all(char::is_lowercase) {
        return false;
    }
    let is_word_ch = |c: char| c.is_alphanumeric() || matches!(c, '\'' | '’' | '-');
    // Only read immediate adjacent words separated purely by horizontal spaces/tabs (never cross
    // sentence or clause punctuation like `.`, `?`, `!`, `,`, `;`, `:`, or newlines).
    let before_trim = text[..start].trim_end_matches([' ', '\t']);
    let prev_word = if before_trim.chars().next_back().is_some_and(is_word_ch) {
        let w_start = before_trim
            .char_indices()
            .rev()
            .take_while(|&(_, c)| is_word_ch(c))
            .last()
            .map_or(before_trim.len(), |(i, _)| i);
        Some(before_trim[w_start..].to_ascii_lowercase().replace('’', "'"))
    } else {
        None
    };
    let after_trim = text[end..].trim_start_matches([' ', '\t']);
    let next_word = if after_trim.chars().next().is_some_and(is_word_ch) {
        let w_end = after_trim
            .char_indices()
            .take_while(|&(_, c)| is_word_ch(c))
            .last()
            .map_or(0, |(i, c)| i + c.len_utf8());
        Some(after_trim[..w_end].to_ascii_lowercase().replace('’', "'"))
    } else {
        None
    };
    let prev = prev_word.as_deref().unwrap_or("");
    let next = next_word.as_deref().unwrap_or("");

    match term {
        "Docker" => {
            let tech_next = matches!(
                next,
                "image"
                    | "images"
                    | "container"
                    | "containers"
                    | "compose"
                    | "daemon"
                    | "hub"
                    | "desktop"
                    | "file"
                    | "volume"
                    | "volumes"
                    | "network"
                    | "swarm"
                    | "build"
                    | "run"
                    | "engine"
                    | "registry"
                    | "socket"
                    | "cli"
                    | "pod"
                    | "cluster"
            );
            !tech_next && matches!(prev, "the" | "a" | "an" | "every" | "each" | "that" | "this")
        }
        "Slack" => {
            let brand_next = matches!(
                next,
                "channel"
                    | "channels"
                    | "workspace"
                    | "thread"
                    | "message"
                    | "messages"
                    | "bot"
                    | "app"
                    | "dm"
                    | "huddle"
                    | "notification"
                    | "webhook"
                    | "connect"
            );
            !brand_next
                && (matches!(
                    prev,
                    "some" | "any" | "no" | "little" | "more" | "much" | "the" | "too"
                ) || next == "off")
        }
        "Whisper" => {
            let brand_next = matches!(
                next,
                "model"
                    | "models"
                    | "server"
                    | "cli"
                    | "cpp"
                    | "large"
                    | "medium"
                    | "small"
                    | "tiny"
                    | "base"
            );
            let tech_prev = matches!(
                prev,
                "use"
                    | "using"
                    | "run"
                    | "running"
                    | "with"
                    | "via"
                    | "try"
                    | "install"
                    | "enable"
                    | "configure"
                    | "call"
            );
            !brand_next
                && !tech_prev
                && (matches!(
                    prev,
                    "a"
                        | "an"
                        | "quiet"
                        | "soft"
                        | "low"
                        | "hushed"
                        | "faint"
                        | "stage"
                        | "hoarse"
                        | "to"
                        | "don't"
                        | "dont"
                        | "not"
                        | "can't"
                ) || (matches!(prev, "" | "she" | "he" | "they" | "i" | "we" | "you")
                    && matches!(next, "to" | "in" | "about" | "that")))
        }
        "Outlook" => {
            let brand_next = matches!(
                next,
                "calendar"
                    | "inbox"
                    | "mail"
                    | "email"
                    | "invite"
                    | "meeting"
                    | "account"
                    | "app"
                    | "client"
                    | "pst"
                    | "ost"
            );
            !brand_next
                && matches!(
                    prev,
                    "the"
                        | "a"
                        | "an"
                        | "positive"
                        | "negative"
                        | "bleak"
                        | "bright"
                        | "sunny"
                        | "economic"
                        | "market"
                        | "weather"
                        | "future"
                        | "long-term"
                )
        }
        "Audacity" => {
            let brand_next = matches!(next, "project" | "track" | "audio" | "app" | "plugin" | "export");
            !brand_next && matches!(prev, "the" | "such" | "sheer")
        }
        "Copilot" => {
            let brand_next = matches!(next, "chat" | "cli" | "studio" | "pro" | "workspace" | "extension");
            !brand_next
                && matches!(prev, "my" | "our" | "their" | "the" | "a" | "as")
                && matches!(next, "flew" | "landed" | "took" | "sat" | "checked")
        }
        "Perplexity" => {
            let brand_next = matches!(next, "pro" | "search" | "ai" | "app" | "api");
            !brand_next
                && matches!(
                    prev,
                    "utter" | "complete" | "total" | "sheer" | "growing" | "my" | "their" | "his" | "her"
                )
        }
        _ => false,
    }
}

fn build_exact_vocab_pattern(term: &str) -> String {
    let pieces: Vec<String> = term.split_whitespace().map(regex::escape).collect();
    format!("(?i){}", pieces.join(r"[ \t]+"))
}

fn starts_sentence_at(text: &str, start: usize) -> bool {
    let prefix = text[..start].trim_end_matches(|c: char| {
        matches!(c, ' ' | '\t') || matches!(c, '"' | '“' | '\'' | '‘' | '(' | '[')
    });
    prefix.is_empty() || prefix.ends_with(['.', '!', '?', '\n', '\r'])
}

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn apply_vocab_postpass(text: &str, vocabulary: &str) -> (String, u32) {
    apply_vocab_postpass_with_exclusions(text, vocabulary, &[])
}

pub(crate) fn apply_vocab_postpass_with_exclusions(
    text: &str,
    vocabulary: &str,
    excluded_lowercase_targets: &[String],
) -> (String, u32) {
    if text.is_empty() || text.len() > 2_000_000 || vocabulary.trim().is_empty() {
        return (text.to_owned(), 0);
    }
    let raw_entries = crate::storage::vocab_words(vocabulary);
    if raw_entries.is_empty() {
        return (text.to_owned(), 0);
    }
    let excluded: std::collections::HashSet<String> = excluded_lowercase_targets
        .iter()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    let mut entries: Vec<String> = Vec::with_capacity(raw_entries.len());
    let mut seen = std::collections::HashSet::new();
    for entry in raw_entries {
        let lower = entry.trim().to_lowercase();
        if excluded.contains(&lower) {
            continue;
        }
        if seen.insert(lower) {
            entries.push(entry);
        }
    }
    if entries.is_empty() {
        return (text.to_owned(), 0);
    }

    let mut backtick_ranges = inline_code_full_ranges(text);
    for m in FENCED_CODE.find_iter(text) {
        backtick_ranges.push((m.start(), m.end()));
    }
    let url_ranges: Vec<(usize, usize)> = URL_SPAN
        .find_iter(text)
        .map(|m| (m.start(), m.end()))
        .collect();
    let email_ranges: Vec<(usize, usize)> = EMAIL_SPAN
        .find_iter(text)
        .map(|m| (m.start(), m.end()))
        .collect();
    let tech_ranges: Vec<(usize, usize)> = technical_literal_matches(text)
        .into_iter()
        .map(|(s, e, _)| (s, e))
        .collect();

    let overlaps = |ranges: &[(usize, usize)], s: usize, e: usize| {
        ranges.iter().any(|&(rs, re)| s < re && e > rs)
    };

    // (start, end, replacement, is_exact)
    let mut candidates: Vec<(usize, usize, &str, bool)> = Vec::new();
    for term in &entries {
        let exact_pat = build_exact_vocab_pattern(term);
        if let Ok(re) = Regex::new(&exact_pat) {
            for m in re.find_iter(text) {
                let (s, e) = (m.start(), m.end());
                if !has_whole_word_boundaries(text, s, e)
                    || overlaps(&backtick_ranges, s, e)
                    || overlaps(&email_ranges, s, e)
                    || is_common_english_homograph_usage(text, s, e, term)
                {
                    continue;
                }
                if overlaps(&url_ranges, s, e)
                    && !url_ranges.iter().any(|&(us, ue)| us == s && ue == e)
                {
                    continue;
                }
                if overlaps(&tech_ranges, s, e)
                    && !tech_ranges.iter().any(|&(ts, te)| ts == s && te == e)
                {
                    continue;
                }
                candidates.push((s, e, term.as_str(), true));
            }
        }
        if let Some(parts) = split_structured_vocab(term) {
            let escaped: Vec<String> = parts.iter().map(|p| regex::escape(p)).collect();
            let struct_pat = format!("(?i){}", escaped.join(r"[ \t._-]*"));
            if let Ok(re) = Regex::new(&struct_pat) {
                for m in re.find_iter(text) {
                    let (s, e) = (m.start(), m.end());
                    if !has_whole_word_boundaries(text, s, e)
                        || overlaps(&backtick_ranges, s, e)
                        || overlaps(&url_ranges, s, e)
                        || overlaps(&email_ranges, s, e)
                    {
                        continue;
                    }
                    if overlaps(&tech_ranges, s, e)
                        && !tech_ranges.iter().any(|&(ts, te)| ts == s && te == e)
                    {
                        continue;
                    }
                    candidates.push((s, e, term.as_str(), false));
                }
            }
        }
    }

    if candidates.is_empty() {
        return (text.to_owned(), 0);
    }

    // Longest matched span first, then longest configured term, then exact over collapsed, then earliest.
    candidates.sort_by(|a, b| {
        (b.1 - b.0)
            .cmp(&(a.1 - a.0))
            .then_with(|| b.2.len().cmp(&a.2.len()))
            .then_with(|| b.3.cmp(&a.3))
            .then_with(|| a.0.cmp(&b.0))
    });

    let mut chosen: Vec<(usize, usize, &str)> = Vec::new();
    for (s, e, repl, _) in candidates {
        if chosen.iter().any(|&(cs, ce, _)| s < ce && e > cs) {
            continue;
        }
        chosen.push((s, e, repl));
    }
    chosen.sort_by_key(|&(s, _, _)| s);

    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    let mut count = 0u32;
    for (s, e, repl) in chosen {
        out.push_str(&text[pos..s]);
        let matched = &text[s..e];
        let effective_repl: std::borrow::Cow<'_, str> = if starts_sentence_at(text, s)
            && matched.chars().next().is_some_and(char::is_uppercase)
            && repl.chars().next().is_some_and(char::is_lowercase)
            && !repl.chars().skip(1).any(char::is_uppercase)
        {
            std::borrow::Cow::Owned(capitalize_leading_word(repl))
        } else {
            std::borrow::Cow::Borrowed(repl)
        };
        if matched != effective_repl.as_ref() {
            count = count.saturating_add(1);
        }
        out.push_str(effective_repl.as_ref());
        pos = e;
    }
    out.push_str(&text[pos..]);
    (out, count)
}

pub(crate) fn vocab_norm(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '.' | '-' | '_' | '\'' | '’'))
        .flat_map(char::to_lowercase)
        .collect()
}

pub(crate) fn damerau_levenshtein(a: &str, b: &str) -> usize {
    let ac: Vec<char> = a.chars().collect();
    let bc: Vec<char> = b.chars().collect();
    let n = ac.len();
    let m = bc.len();
    if n == 0 {
        return m;
    }
    if m == 0 {
        return n;
    }
    let mut d = vec![vec![0usize; m + 1]; n + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=n {
        for j in 1..=m {
            let cost = usize::from(ac[i - 1] != bc[j - 1]);
            let mut best = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && ac[i - 1] == bc[j - 2] && ac[i - 2] == bc[j - 1] {
                best = best.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = best;
        }
    }
    d[n][m]
}

fn consonant_skeleton(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        for lc in c.to_lowercase() {
            if lc.is_alphabetic() && !matches!(lc, 'a' | 'e' | 'i' | 'o' | 'u' | 'y' | 'h') {
                if out.chars().last() != Some(lc) {
                    out.push(lc);
                }
            }
        }
    }
    out
}

fn is_vocab_stop_or_modal(w: &str) -> bool {
    matches!(
        w,
        "a" | "an"
            | "the"
            | "and"
            | "or"
            | "but"
            | "nor"
            | "for"
            | "yet"
            | "so"
            | "in"
            | "on"
            | "at"
            | "to"
            | "of"
            | "by"
            | "as"
            | "is"
            | "am"
            | "are"
            | "was"
            | "were"
            | "be"
            | "been"
            | "being"
            | "have"
            | "has"
            | "had"
            | "do"
            | "does"
            | "did"
            | "done"
            | "can"
            | "could"
            | "will"
            | "would"
            | "shall"
            | "should"
            | "may"
            | "might"
            | "must"
            | "just"
            | "only"
            | "also"
            | "very"
            | "even"
            | "still"
            | "then"
            | "than"
            | "that"
            | "this"
            | "these"
            | "those"
            | "with"
            | "from"
            | "into"
            | "onto"
            | "over"
            | "under"
            | "about"
            | "after"
            | "before"
            | "between"
            | "through"
            | "during"
            | "without"
            | "because"
            | "while"
            | "where"
            | "when"
            | "what"
            | "which"
            | "who"
            | "whom"
            | "whose"
            | "how"
            | "why"
            | "there"
            | "their"
            | "they"
            | "them"
            | "here"
            | "your"
            | "yours"
            | "our"
            | "ours"
            | "mine"
            | "his"
            | "her"
            | "hers"
            | "him"
            | "she"
            | "he"
            | "it"
            | "its"
            | "we"
            | "us"
            | "you"
            | "me"
            | "my"
            | "i"
            | "some"
            | "any"
            | "all"
            | "both"
            | "each"
            | "every"
            | "many"
            | "much"
            | "more"
            | "most"
            | "other"
            | "such"
            | "same"
            | "well"
            | "really"
            | "actually"
            | "basically"
            | "literally"
            | "never"
            | "ever"
            | "not"
            | "no"
            | "yes"
            | "yeah"
            | "okay"
            | "ok"
            | "sure"
            | "please"
            | "sorry"
            | "get"
            | "got"
            | "put"
            | "let"
            | "set"
            | "run"
            | "use"
            | "try"
            | "see"
            | "saw"
            | "say"
            | "said"
            | "make"
            | "made"
            | "take"
            | "took"
            | "give"
            | "gave"
            | "come"
            | "came"
            | "want"
            | "need"
            | "know"
            | "like"
            | "good"
            | "best"
            | "next"
            | "last"
            | "first"
            | "back"
            | "down"
            | "out"
            | "off"
            | "now"
            | "too"
    )
}

fn can_reconcile_vocab(raw_span: &str, vocab_term: &str) -> Option<(bool, usize)> {
    if raw_span.contains(['\n', '\r']) {
        return None;
    }
    let rn = vocab_norm(raw_span);
    let vn = vocab_norm(vocab_term);
    if rn.is_empty() || vn.is_empty() {
        return None;
    }
    if technical_literals(raw_span).next().is_some()
        && technical_literals(vocab_term).next().is_none()
    {
        return None;
    }
    if rn == vn {
        let vocab_has_leading_dash = vocab_term.split_whitespace().any(|t| t.starts_with('-'));
        let vocab_has_trailing_dash = vocab_term.split_whitespace().any(|t| t.ends_with('-'));
        if raw_span.split_whitespace().any(|t| {
            (t.starts_with('-') && !vocab_has_leading_dash)
                || (t.ends_with('-') && !vocab_has_trailing_dash)
        }) || ARROW.is_match(raw_span)
            || (raw_span.contains("--") && !vocab_term.contains("--"))
            || OPERATOR.find_iter(raw_span).any(|m| {
                m.as_str().chars().any(|c| !matches!(c, '.' | '-' | '_'))
            })
        {
            return None;
        }
        return Some((true, 0));
    }
    let vlen = vn.chars().count();
    if vlen < 4 {
        return None;
    }
    if ARROW.is_match(raw_span) || OPERATOR.is_match(raw_span) {
        return None;
    }
    let r_digits: String = raw_span.chars().filter(|c| c.is_ascii_digit()).collect();
    let v_digits: String = vocab_term.chars().filter(|c| c.is_ascii_digit()).collect();
    if (!r_digits.is_empty() || !v_digits.is_empty()) && r_digits != v_digits {
        return None;
    }
    let rw = words(raw_span);
    if rw.is_empty() {
        return None;
    }
    if rw.iter().any(|w| is_negative_word(w)) {
        return None;
    }
    if (rw.len() == 1 && is_vocab_stop_or_modal(&rw[0]))
        || (rw.len() > 1 && rw.iter().all(|w| is_vocab_stop_or_modal(w)))
    {
        return None;
    }
    let max_dist = match vlen {
        4..=5 => 1,
        6..=9 => 2,
        _ => 3,
    };
    let dist = damerau_levenshtein(&rn, &vn);
    if dist > max_dist {
        return None;
    }
    let max_len = vlen.max(rn.chars().count()) as f64;
    let sim = 1.0 - (dist as f64 / max_len);
    let is_multi_word = rw.len() >= 2;
    let first_match = rn.chars().next() == vn.chars().next();
    let skel_r = consonant_skeleton(&rn);
    let skel_v = consonant_skeleton(&vn);
    let skeleton_match =
        is_multi_word && first_match && skel_v.len() >= 2 && skel_r == skel_v;
    (sim >= 0.65 || skeleton_match).then_some((false, dist))
}

#[derive(Clone, Copy, Debug)]
struct RawTok<'a> {
    start: usize,
    end: usize,
    text: &'a str,
}

fn tokenize_raw_spans(text: &str) -> Vec<RawTok<'_>> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && text[i..].chars().next().is_some_and(char::is_whitespace) {
            i += text[i..].chars().next().unwrap().len_utf8();
        }
        if i >= bytes.len() {
            break;
        }
        let chunk_start = i;
        while i < bytes.len() && !text[i..].chars().next().is_some_and(char::is_whitespace) {
            i += text[i..].chars().next().unwrap().len_utf8();
        }
        let mut s = chunk_start;
        let mut e = i;
        while s < e {
            let ch = text[s..e].chars().next().unwrap();
            if matches!(ch, '(' | '[' | '{' | '"' | '“' | '‘' | '\'' | '`') {
                s += ch.len_utf8();
            } else {
                break;
            }
        }
        while s < e {
            let ch = text[s..e].chars().next_back().unwrap();
            if matches!(
                ch,
                ',' | ';' | ':' | '!' | '?' | ')' | ']' | '}' | '"' | '”' | '’' | '\'' | '`' | '.'
            ) {
                e -= ch.len_utf8();
            } else {
                break;
            }
        }
        if s < e {
            out.push(RawTok {
                start: s,
                end: e,
                text: &text[s..e],
            });
        }
    }
    out
}

enum FmtItem {
    Word(String),
    Vocab(String),
}

fn reconcile_raw_with_vocab(raw: &str, formatted: &str, vocabulary: &str) -> String {
    if vocabulary.trim().is_empty() || raw.is_empty() || formatted.is_empty() {
        return raw.to_owned();
    }
    let entries = crate::storage::vocab_words(vocabulary);
    if entries.is_empty() {
        return raw.to_owned();
    }

    // Locate exact configured vocab occurrences in `formatted` (longest-first, non-overlapping).
    let mut hits: Vec<(usize, usize, &str)> = Vec::new();
    for term in &entries {
        if term.is_empty() {
            continue;
        }
        let mut search_from = 0;
        while let Some(rel) = formatted[search_from..].find(term.as_str()) {
            let s = search_from + rel;
            let e = s + term.len();
            if has_whole_word_boundaries(formatted, s, e) {
                hits.push((s, e, term.as_str()));
            }
            let step = formatted[s..].chars().next().map_or(1, char::len_utf8);
            search_from = s + step;
        }
    }
    if hits.is_empty() {
        return raw.to_owned();
    }
    hits.sort_by(|a, b| (b.1 - b.0).cmp(&(a.1 - a.0)).then_with(|| a.0.cmp(&b.0)));
    let mut chosen_hits: Vec<(usize, usize, &str)> = Vec::new();
    for (s, e, term) in hits {
        if chosen_hits.iter().any(|&(cs, ce, _)| s < ce && e > cs) {
            continue;
        }
        chosen_hits.push((s, e, term));
    }
    chosen_hits.sort_by_key(|&(s, _, _)| s);

    // Build ordered item stream of words and exact vocab hits from `formatted`.
    let mut fmt_items: Vec<FmtItem> = Vec::new();
    let mut pos = 0;
    for &(s, e, term) in &chosen_hits {
        for w in words(&formatted[pos..s]) {
            if !filler(&w) {
                fmt_items.push(FmtItem::Word(w));
            }
        }
        fmt_items.push(FmtItem::Vocab(term.to_owned()));
        pos = e;
    }
    for w in words(&formatted[pos..]) {
        if !filler(&w) {
            fmt_items.push(FmtItem::Word(w));
        }
    }

    let raw_tokens = tokenize_raw_spans(raw);
    if raw_tokens.is_empty() {
        return raw.to_owned();
    }

    let tok_matches_word = |tok: &RawTok<'_>, w: &str| {
        tok.text.to_lowercase().replace('’', "'") == w || words(tok.text).iter().any(|tw| tw == w)
    };

    let mut replacements: Vec<(usize, usize, String)> = Vec::new();
    let mut raw_cursor = 0usize;

    for (idx, item) in fmt_items.iter().enumerate() {
        match item {
            FmtItem::Word(w) => {
                let search_end = (raw_cursor + 12).min(raw_tokens.len());
                if let Some(rel) = raw_tokens[raw_cursor..search_end]
                    .iter()
                    .position(|tok| tok_matches_word(tok, w))
                {
                    raw_cursor += rel + 1;
                }
            }
            FmtItem::Vocab(term) => {
                let next_anchor = fmt_items[idx + 1..].iter().find_map(|it| match it {
                    FmtItem::Word(w) => Some(w.as_str()),
                    FmtItem::Vocab(_) => None,
                });
                let max_span = (words(term).len() + 2).max(3).min(5);
                let start_limit = (raw_cursor + 12).min(raw_tokens.len());

                // Best candidate: (anchor_preserved, is_exact_norm, neg_dist, neg_start, span_len, s, e)
                let mut best: Option<(bool, bool, usize, usize, usize, usize, usize)> = None;
                for s in raw_cursor..start_limit {
                    let e_limit = (s + max_span).min(raw_tokens.len());
                    for e in (s + 1)..=e_limit {
                        let span_start = raw_tokens[s].start;
                        let span_end = raw_tokens[e - 1].end;
                        let raw_span = &raw[span_start..span_end];
                        let Some((is_exact, dist)) = can_reconcile_vocab(raw_span, term) else {
                            continue;
                        };
                        let anchor_ok = next_anchor.is_none_or(|anc| {
                            let anc_end = (e + 12).min(raw_tokens.len());
                            raw_tokens[e..anc_end]
                                .iter()
                                .any(|tok| tok_matches_word(tok, anc))
                        });
                        let key = (
                            anchor_ok,
                            is_exact,
                            usize::MAX - dist,
                            usize::MAX - s,
                            e - s,
                        );
                        let better = best.is_none_or(|b| {
                            let bk = (b.0, b.1, b.2, b.3, b.4);
                            key > bk
                        });
                        if better {
                            best = Some((key.0, key.1, key.2, key.3, key.4, s, e));
                        }
                    }
                }
                if let Some((_, _, _, _, _, s, e)) = best {
                    let span_start = raw_tokens[s].start;
                    let span_end = raw_tokens[e - 1].end;
                    if &raw[span_start..span_end] != term.as_str() {
                        replacements.push((span_start, span_end, term.clone()));
                    }
                    raw_cursor = e;
                }
            }
        }
    }

    if replacements.is_empty() {
        return raw.to_owned();
    }
    replacements.sort_by_key(|&(s, _, _)| s);
    let mut out = String::with_capacity(raw.len() + 16);
    let mut cur = 0;
    for (s, e, repl) in replacements {
        if s < cur {
            continue;
        }
        out.push_str(&raw[cur..s]);
        out.push_str(&repl);
        cur = e;
    }
    out.push_str(&raw[cur..]);
    out
}

fn is_safe_strict(raw: &str, formatted: &str, vocabulary: &str) -> bool {
    if !tokens(&ARROW, raw).eq(tokens(&ARROW, formatted))
        || !technical_literals_match(raw, formatted)
        || !keeps_emoji_and_fences(raw, formatted)
    {
        return false;
    }
    let Some(mut lines) = flatten_tables(raw, formatted) else {
        return false;
    };
    strip_lists(&mut lines);
    let content = lines
        .iter()
        .filter(|line| !BORDER.is_match(line))
        .map(|line| {
            let line = line.trim();
            line.strip_prefix('|')
                .and_then(|inner| inner.strip_suffix('|'))
                .filter(|inner| !inner.is_empty() && !inner.contains('|'))
                .map_or(line, str::trim)
        })
        .collect::<Vec<_>>()
        .join("\n");
    let no_fillers = without_comma_fillers(raw);
    let some_fillers = without_dropped_fillers(raw, &content);
    let sources = [raw, no_fillers.as_str(), some_fillers.as_str()];
    let context = operator_context(&content);
    if !sources.iter().any(|source| operator_contexts_match(&operator_context(source), &context)) {
        return false;
    }
    if ARROW.is_match(raw) {
        let raw_segs: Vec<Vec<String>> = ARROW.split(raw).map(words).collect();
        let cnt_segs: Vec<Vec<String>> = ARROW.split(&content).map(words).collect();
        if raw_segs.len() != cnt_segs.len()
            || !raw_segs.iter().zip(cnt_segs.iter()).all(|(r, c)| {
                r.len() == c.len()
                    && r.iter().zip(c.iter()).all(|(a, b)| words_match_loose(a, b))
            })
        {
            return false;
        }
    }
    let final_code = inline_code(formatted);
    inline_code(raw)
        .iter()
        .all(|span| final_code.contains(span))
        && final_code
            .iter()
            .all(|(_, value)| raw.to_lowercase().contains(&value.to_lowercase()))
        && same_words(raw, &sources, &content, vocabulary)
}

pub(crate) fn is_safe(raw: &str, formatted: &str, vocabulary: &str) -> bool {
    if vocabulary.trim().is_empty() {
        return is_safe_strict(raw, formatted, "");
    }
    let reconciled = reconcile_raw_with_vocab(raw, formatted, vocabulary);
    is_safe_strict(&reconciled, formatted, vocabulary)
}

fn expand_contractions_with_origin(input: &[String]) -> (Vec<String>, Vec<bool>) {
    let mut out = Vec::with_capacity(input.len() + 4);
    let mut from_contraction = Vec::with_capacity(input.len() + 4);
    for w in input {
        let pair = match w.as_str() {
            "don't" => Some(("do", "not")),
            "doesn't" => Some(("does", "not")),
            "didn't" => Some(("did", "not")),
            "can't" | "cannot" => Some(("can", "not")),
            "won't" => Some(("will", "not")),
            "wouldn't" => Some(("would", "not")),
            "couldn't" => Some(("could", "not")),
            "shouldn't" => Some(("should", "not")),
            "isn't" => Some(("is", "not")),
            "aren't" => Some(("are", "not")),
            "wasn't" => Some(("was", "not")),
            "weren't" => Some(("were", "not")),
            "hasn't" => Some(("has", "not")),
            "haven't" => Some(("have", "not")),
            "hadn't" => Some(("had", "not")),
            "mustn't" => Some(("must", "not")),
            "needn't" => Some(("need", "not")),
            "shan't" => Some(("shall", "not")),
            "i'm" => Some(("i", "am")),
            "i'll" => Some(("i", "will")),
            "i've" => Some(("i", "have")),
            "you're" => Some(("you", "are")),
            "you'll" => Some(("you", "will")),
            "you've" => Some(("you", "have")),
            "we're" => Some(("we", "are")),
            "we'll" => Some(("we", "will")),
            "we've" => Some(("we", "have")),
            "they're" => Some(("they", "are")),
            "they'll" => Some(("they", "will")),
            "they've" => Some(("they", "have")),
            "let's" => Some(("let", "us")),
            "it's" => Some(("it", "is")),
            "that's" => Some(("that", "is")),
            "there's" => Some(("there", "is")),
            "here's" => Some(("here", "is")),
            "what's" => Some(("what", "is")),
            "who's" => Some(("who", "is")),
            "where's" => Some(("where", "is")),
            "how's" => Some(("how", "is")),
            "he's" => Some(("he", "is")),
            "she's" => Some(("she", "is")),
            "it'd" => Some(("it", "would")),
            "it'll" => Some(("it", "will")),
            "that'll" => Some(("that", "will")),
            "he'll" => Some(("he", "will")),
            "she'll" => Some(("she", "will")),
            "gonna" => Some(("going", "to")),
            "wanna" => Some(("want", "to")),
            "gotta" => Some(("got", "to")),
            "kinda" => Some(("kind", "of")),
            "sorta" => Some(("sort", "of")),
            _ => None,
        };
        if let Some((aux, neg)) = pair {
            out.push(aux.into());
            from_contraction.push(false);
            out.push(neg.into());
            from_contraction.push(neg == "not");
        } else {
            out.push(w.clone());
            from_contraction.push(false);
        }
    }
    (out, from_contraction)
}

fn expand_contractions(input: &[String]) -> Vec<String> {
    expand_contractions_with_origin(input).0
}

fn words_for_tighten(text: &str) -> Vec<String> {
    if !text.contains('\'') && !text.contains('’') {
        return words(text);
    }
    let normalized = LEADING_CAUSE.replace_all(text, "${1}because${2}");
    words(&normalized)
}

fn matches_compound_pair(merged: &str, a: &str, b: &str) -> bool {
    const SAFE_COMPOUNDS: &[(&str, &str)] = &[
        ("any", "more"),
        ("any", "one"),
        ("auto", "update"),
        ("back", "end"),
        ("back", "ground"),
        ("check", "box"),
        ("clean", "up"),
        ("code", "base"),
        ("data", "base"),
        ("drop", "down"),
        ("every", "day"),
        ("every", "one"),
        ("file", "name"),
        ("front", "end"),
        ("hot", "key"),
        ("in", "line"),
        ("key", "board"),
        ("log", "in"),
        ("off", "line"),
        ("on", "line"),
        ("open", "source"),
        ("pop", "up"),
        ("pop", "ups"),
        ("re", "scripted"),
        ("read", "me"),
        ("screen", "shot"),
        ("scroll", "bar"),
        ("self", "hosted"),
        ("set", "up"),
        ("side", "bar"),
        ("sign", "up"),
        ("some", "one"),
        ("sub", "folder"),
        ("time", "out"),
        ("tool", "tip"),
        ("user", "name"),
        ("voice", "over"),
        ("web", "site"),
        ("work", "space"),
    ];
    merged.len() == a.len() + b.len()
        && merged.starts_with(a)
        && merged.ends_with(b)
        && SAFE_COMPOUNDS.contains(&(a, b))
}

fn is_ordered_subsequence(needle: &[String], haystack: &[String]) -> bool {
    let mut ai = 0usize;
    let mut bi = 0usize;
    while ai < needle.len() && bi < haystack.len() {
        if words_match_loose(&needle[ai], &haystack[bi]) {
            ai += 1;
            bi += 1;
            continue;
        }
        if bi + 1 < haystack.len()
            && matches_compound_pair(&needle[ai], &haystack[bi], &haystack[bi + 1])
        {
            ai += 1;
            bi += 2;
            continue;
        }
        if ai + 1 < needle.len()
            && matches_compound_pair(&haystack[bi], &needle[ai], &needle[ai + 1])
        {
            ai += 2;
            bi += 1;
            continue;
        }
        bi += 1;
    }
    ai == needle.len()
}

fn count_contiguous_subseq(haystack: &[String], needle: &[String]) -> usize {
    if needle.is_empty() || haystack.len() < needle.len() {
        return 0;
    }
    let mut count = 0;
    let mut i = 0;
    while i + needle.len() <= haystack.len() {
        if haystack[i..i + needle.len()] == *needle {
            count += 1;
            i += needle.len();
        } else {
            i += 1;
        }
    }
    count
}

fn preserves_triggers(raw: &str, formatted: &str, preserved_triggers: &[&str]) -> bool {
    if preserved_triggers.is_empty() {
        return true;
    }
    let before = words(raw);
    let after = words(formatted);
    for trigger in preserved_triggers {
        let tw = words(trigger);
        if tw.is_empty() {
            continue;
        }
        let raw_count = count_contiguous_subseq(&before, &tw);
        if raw_count > 0 && count_contiguous_subseq(&after, &tw) < raw_count {
            return false;
        }
    }
    true
}

fn is_sentence_exclamation_at(text: &str, start: usize, end: usize, op: &str) -> bool {
    if op != "!" {
        return false;
    }
    let prev = text[..start].chars().next_back();
    let next = text[end..].chars().next();
    let prev_ok = prev.is_some_and(|c| {
        c.is_alphanumeric() || matches!(c, ')' | ']' | '"' | '\'' | '”' | '’')
    });
    let next_ok = next.is_none_or(char::is_whitespace);
    prev_ok && next_ok
}

fn operator_segments_match_tighten(source: &str, content: &str) -> bool {
    let src_ops = filtered_operator_matches(source);
    let cnt_ops = filtered_operator_matches(content);
    if src_ops.len() != cnt_ops.len()
        || !src_ops
            .iter()
            .zip(cnt_ops.iter())
            .all(|(a, b)| a.2 == b.2)
    {
        return false;
    }
    let seg_words = |seg: &str| -> Vec<String> {
        let mut w = expand_contractions(&words_for_tighten(seg));
        w.retain(|tok| !filler(tok));
        w
    };
    let split_segs = |text: &str, ops: &[(usize, usize, &str)]| -> Vec<Vec<String>> {
        let mut out = Vec::with_capacity(ops.len() + 1);
        let mut pos = 0;
        for &(start, end, _) in ops {
            out.push(seg_words(&text[pos..start]));
            pos = end;
        }
        out.push(seg_words(&text[pos..]));
        out
    };
    let src_segs = split_segs(source, &src_ops);
    let cnt_segs = split_segs(content, &cnt_ops);
    for (i, (s, c)) in src_segs.iter().zip(cnt_segs.iter()).enumerate() {
        if !is_ordered_subsequence(c, s) {
            return false;
        }
        if !s.is_empty() && c.is_empty() {
            return false;
        }
        if i < src_ops.len()
            && !s.is_empty()
            && !(is_sentence_exclamation_at(source, src_ops[i].0, src_ops[i].1, src_ops[i].2)
                && is_sentence_exclamation_at(content, cnt_ops[i].0, cnt_ops[i].1, cnt_ops[i].2))
        {
            if c.last() != s.last()
                && !c
                    .last()
                    .zip(s.last())
                    .is_some_and(|(cl, sl)| words_match_loose(cl, sl))
            {
                return false;
            }
        }
        if i > 0 && !s.is_empty() {
            if is_sentence_exclamation_at(
                source,
                src_ops[i - 1].0,
                src_ops[i - 1].1,
                src_ops[i - 1].2,
            ) && is_sentence_exclamation_at(
                content,
                cnt_ops[i - 1].0,
                cnt_ops[i - 1].1,
                cnt_ops[i - 1].2,
            ) {
                let s_trimmed_empty = s.iter().all(|w| is_tighten_filler(w));
                if !s_trimmed_empty && c.is_empty() {
                    return false;
                }
            } else if c.first() != s.first()
                && !c
                    .first()
                    .zip(s.first())
                    .is_some_and(|(cf, sf)| words_match_loose(cf, sf))
            {
                return false;
            }
        }
    }
    true
}

pub(crate) fn is_tighten_filler(w: &str) -> bool {
    is_vocal_filler_word(w)
        || matches!(
            w,
            "er" | "ah"
                | "like"
                | "basically"
                | "actually"
                | "literally"
                | "just"
                | "so"
                | "well"
                | "honestly"
                | "seriously"
                | "obviously"
                | "anyway"
                | "okay"
                | "ok"
                | "really"
                | "very"
        )
}

fn strip_tighten_fillers(input: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        if i + 1 < input.len() {
            let pair = (input[i].as_str(), input[i + 1].as_str());
            if matches!(
                pair,
                ("you", "know") | ("i", "mean") | ("sort", "of") | ("kind", "of")
            ) {
                i += 2;
                continue;
            }
        }
        if !is_tighten_filler(&input[i]) {
            out.push(input[i].clone());
        }
        i += 1;
    }
    out
}

fn dedup_stutters(input: &[String]) -> Vec<String> {
    let mut out = input.to_vec();
    let mut changed = true;
    while changed {
        changed = false;
        let mut i = 0;
        let mut next = Vec::with_capacity(out.len());
        while i < out.len() {
            let max_k = ((out.len() - i) / 2).min(6);
            let mut matched = 0;
            for k in (1..=max_k).rev() {
                if out[i..i + k] == out[i + k..i + 2 * k] {
                    matched = k;
                    break;
                }
            }
            if matched > 0 {
                let phrase = &out[i..i + matched];
                next.extend_from_slice(phrase);
                i += matched;
                while i + matched <= out.len() && &out[i..i + matched] == phrase {
                    i += matched;
                }
                changed = true;
            } else {
                next.push(out[i].clone());
                i += 1;
            }
        }
        out = next;
    }
    out
}

fn is_tighten_content_word(w: &str) -> bool {
    !is_tighten_filler(w) && !is_non_content_word(w)
}

fn is_negation_scaffold_word(w: &str) -> bool {
    matches!(
        w,
        "i" | "me"
            | "my"
            | "mine"
            | "myself"
            | "you"
            | "your"
            | "yours"
            | "yourself"
            | "he"
            | "him"
            | "his"
            | "himself"
            | "she"
            | "her"
            | "hers"
            | "herself"
            | "it"
            | "its"
            | "itself"
            | "we"
            | "us"
            | "our"
            | "ours"
            | "ourselves"
            | "they"
            | "them"
            | "their"
            | "theirs"
            | "themselves"
            | "this"
            | "that"
            | "these"
            | "those"
            | "the"
            | "a"
            | "an"
            | "who"
            | "whom"
            | "whose"
            | "what"
            | "which"
            | "where"
            | "when"
            | "why"
            | "how"
            | "and"
            | "or"
            | "but"
            | "if"
            | "then"
            | "than"
            | "as"
            | "while"
            | "although"
            | "though"
            | "because"
            | "since"
            | "until"
            | "unless"
            | "whether"
            | "for"
            | "of"
            | "to"
            | "even"
            | "still"
            | "also"
            | "too"
            | "please"
            | "ever"
            | "ve"
            | "re"
            | "ll"
            | "d"
            | "m"
            | "s"
            | "do"
            | "does"
            | "did"
            | "am"
            | "is"
            | "are"
            | "was"
            | "were"
            | "be"
            | "been"
            | "being"
            | "have"
            | "has"
            | "had"
            | "can"
            | "could"
            | "will"
            | "would"
            | "shall"
            | "should"
            | "may"
            | "might"
            | "must"
            | "need"
    )
}

fn align_subsequence_with_positions(
    needle: &[String],
    haystack: &[String],
    reverse: bool,
) -> Option<Vec<Option<usize>>> {
    let mut mapped = vec![None; haystack.len()];
    if !reverse {
        let (mut ai, mut bi) = (0usize, 0usize);
        while ai < needle.len() && bi < haystack.len() {
            if words_match_loose(&needle[ai], &haystack[bi]) {
                mapped[bi] = Some(ai);
                ai += 1;
                bi += 1;
            } else if bi + 1 < haystack.len()
                && matches_compound_pair(&needle[ai], &haystack[bi], &haystack[bi + 1])
            {
                mapped[bi] = Some(ai);
                mapped[bi + 1] = Some(ai);
                ai += 1;
                bi += 2;
            } else if ai + 1 < needle.len()
                && matches_compound_pair(&haystack[bi], &needle[ai], &needle[ai + 1])
            {
                mapped[bi] = Some(ai);
                ai += 2;
                bi += 1;
            } else {
                bi += 1;
            }
        }
        return (ai == needle.len()).then_some(mapped);
    }

    let (mut ai, mut bi) = (needle.len(), haystack.len());
    while ai > 0 && bi > 0 {
        if words_match_loose(&needle[ai - 1], &haystack[bi - 1]) {
            mapped[bi - 1] = Some(ai - 1);
            ai -= 1;
            bi -= 1;
        } else if bi >= 2
            && matches_compound_pair(&needle[ai - 1], &haystack[bi - 2], &haystack[bi - 1])
        {
            mapped[bi - 2] = Some(ai - 1);
            mapped[bi - 1] = Some(ai - 1);
            ai -= 1;
            bi -= 2;
        } else if ai >= 2
            && matches_compound_pair(&haystack[bi - 1], &needle[ai - 2], &needle[ai - 1])
        {
            mapped[bi - 1] = Some(ai - 2);
            ai -= 2;
            bi -= 1;
        } else {
            bi -= 1;
        }
    }
    (ai == 0).then_some(mapped)
}

fn is_adjacent_negative_stutter(
    before_exp: &[String],
    mapped: &[Option<usize>],
    from_contraction: &[bool],
    neg_idx: usize,
) -> bool {
    let n = before_exp.len();
    for unit_len in 1..=3usize {
        let min_s = neg_idx.saturating_sub(unit_len - 1);
        let max_s = neg_idx.min(n.saturating_sub(unit_len));
        for s in min_s..=max_s {
            let e = s + unit_len;
            if (s..e).any(|i| mapped[i].is_some()) {
                continue;
            }
            let unit = &before_exp[s..e];
            if !unit
                .iter()
                .all(|w| is_negative_word(w) || is_negation_scaffold_word(w))
            {
                continue;
            }
            // Reject dropping a standalone "not" next to a contraction-expanded "not"
            // (e.g. "You can't not go." -> "You can't go.").
            let origin_mismatch = |neighbor_start: usize| {
                unit_len == 1 && unit[0] == "not" && from_contraction[s] != from_contraction[neighbor_start]
            };

            let mut pos = s;
            while pos > 0 {
                while pos > 0 && mapped[pos - 1].is_none() && is_vocal_filler_word(&before_exp[pos - 1]) {
                    pos -= 1;
                }
                if pos < unit_len || &before_exp[pos - unit_len..pos] != unit {
                    break;
                }
                if (pos - unit_len..pos).all(|i| mapped[i].is_some()) {
                    if !origin_mismatch(pos - unit_len) {
                        return true;
                    }
                    break;
                }
                if (pos - unit_len..pos).any(|i| mapped[i].is_some()) {
                    break;
                }
                pos -= unit_len;
            }

            let mut pos = e;
            while pos < n {
                while pos < n && mapped[pos].is_none() && is_vocal_filler_word(&before_exp[pos]) {
                    pos += 1;
                }
                if pos + unit_len > n || &before_exp[pos..pos + unit_len] != unit {
                    break;
                }
                if (pos..pos + unit_len).all(|i| mapped[i].is_some()) {
                    if !origin_mismatch(pos) {
                        return true;
                    }
                    break;
                }
                if (pos..pos + unit_len).any(|i| mapped[i].is_some()) {
                    break;
                }
                pos += unit_len;
            }
        }
    }
    false
}

#[derive(Clone, Copy, Debug, Default)]
struct WordBoundaryBreak {
    sentence: bool,
    comma: bool,
}

fn tighten_word_breaks(src: &str, expected_len: usize) -> Vec<WordBoundaryBreak> {
    let normalized;
    let text = if !src.contains('\'') && !src.contains('’') {
        src
    } else {
        normalized = LEADING_CAUSE.replace_all(src, "${1}because${2}");
        normalized.as_ref()
    };
    let mut out = Vec::with_capacity(expected_len);
    let mut prev_end = 0usize;
    for m in WORD.find_iter(text) {
        let token = m.as_str().to_lowercase().replace('’', "'");
        let between = &text[prev_end..m.start()];
        prev_end = m.end();
        let brk = WordBoundaryBreak {
            sentence: between.contains(['.', '!', '?', ';', ':', '\n']),
            comma: between.contains(','),
        };
        let single = [token];
        let expanded = expand_contractions(&single);
        for idx in 0..expanded.len() {
            out.push(if idx == 0 { brk } else { WordBoundaryBreak::default() });
        }
    }
    if out.len() != expected_len {
        return vec![WordBoundaryBreak::default(); expected_len];
    }
    out
}

fn is_in_repeated_negative_phrase(
    before_exp: &[String],
    before_breaks: &[WordBoundaryBreak],
    after_non_vocal: &[&str],
    after_nv_map: &[Option<usize>],
    mapped: &[Option<usize>],
    neg_idx: usize,
) -> bool {
    let mut gap_start = neg_idx;
    while gap_start > 0 && mapped[gap_start - 1].is_none() {
        gap_start -= 1;
    }
    let mut gap_end = neg_idx + 1;
    while gap_end < before_exp.len() && mapped[gap_end].is_none() {
        gap_end += 1;
    }

    // Trim only leading/trailing fillers (never skip interior non-filler words like "if").
    let mut s = gap_start;
    while s < neg_idx && is_tighten_filler(&before_exp[s]) {
        s += 1;
    }
    let mut e = gap_end;
    while e > neg_idx + 1 && is_tighten_filler(&before_exp[e - 1]) {
        e -= 1;
    }

    let mut phrase = Vec::with_capacity(e - s);
    let mut neg_pos = 0usize;
    for (idx, w) in before_exp[s..e].iter().enumerate() {
        if s + idx == neg_idx {
            neg_pos = phrase.len();
            phrase.push(w.as_str());
        } else if !is_vocal_filler_word(w) {
            phrase.push(w.as_str());
        }
    }
    if phrase.len() < 2 {
        return false;
    }
    if gap_end < before_exp.len()
        && phrase
            .last()
            .is_some_and(|w| matches!(*w, "to" | "a" | "an" | "the" | "of"))
    {
        return false;
    }

    let has_predicate_after_neg = phrase[neg_pos + 1..]
        .iter()
        .enumerate()
        .any(|(offset, &w)| {
            if !is_negative_word(w) && !is_tighten_filler(w) && !is_negation_scaffold_word(w) {
                return true;
            }
            let j = neg_pos + 1 + offset;
            matches!(w, "do" | "does" | "did" | "have" | "has" | "had")
                && j + 1 < phrase.len()
                && !matches!(phrase[j + 1], "to" | "a" | "an" | "the" | "not")
        });
    if !has_predicate_after_neg {
        return false;
    }

    if !after_non_vocal.windows(phrase.len()).any(|w| w == phrase.as_slice()) {
        return false;
    }

    if gap_end == before_exp.len() {
        return true;
    }

    // When surviving words follow the dropped gap, require either an adjacent copy of the exact
    // phrase immediately before `gap_end` in `after_non_vocal`, a sentence boundary, or a comma
    // immediately followed (ignoring dropped/filler words) by a surviving copy in the same sentence.
    let has_adjacent_copy = mapped[gap_end]
        .and_then(|ai| after_nv_map.get(ai).copied().flatten())
        .is_some_and(|nv_idx| {
            nv_idx >= phrase.len()
                && &after_non_vocal[nv_idx - phrase.len()..nv_idx] == phrase.as_slice()
        });
    if has_adjacent_copy {
        return true;
    }

    if (e..=gap_end).any(|idx| before_breaks[idx].sentence) {
        return true;
    }
    let comma_break = (e..=gap_end).any(|idx| before_breaks[idx].comma);
    if !comma_break {
        return false;
    }
    let mut cursor = gap_end;
    while cursor < before_exp.len()
        && !(cursor > gap_end && before_breaks[cursor].sentence)
        && (mapped[cursor].is_none() || is_tighten_filler(&before_exp[cursor]))
    {
        cursor += 1;
    }
    if cursor >= before_exp.len() || (cursor > gap_end && before_breaks[cursor].sentence) {
        return false;
    }
    let mut next_words: Vec<&str> = Vec::with_capacity(phrase.len());
    for idx in cursor..before_exp.len() {
        if idx > cursor && before_breaks[idx].sentence {
            break;
        }
        if mapped[idx].is_some() && !is_vocal_filler_word(&before_exp[idx]) {
            next_words.push(before_exp[idx].as_str());
            if next_words.len() == phrase.len() {
                break;
            }
        }
    }
    next_words == phrase
}

fn all_dropped_negs_safe(
    before_exp: &[String],
    before_breaks: &[WordBoundaryBreak],
    after_non_vocal: &[&str],
    after_nv_map: &[Option<usize>],
    mapped: &[Option<usize>],
    from_contraction: &[bool],
) -> bool {
    (0..before_exp.len())
        .filter(|&i| mapped[i].is_none() && is_negative_word(&before_exp[i]))
        .all(|neg_idx| {
            is_adjacent_negative_stutter(before_exp, mapped, from_contraction, neg_idx)
                || is_in_repeated_negative_phrase(
                    before_exp,
                    before_breaks,
                    after_non_vocal,
                    after_nv_map,
                    mapped,
                    neg_idx,
                )
        })
}

/// Returns true when Tighten keeps all negations intact or only drops duplicate
/// negative stutters / whole repeated negative phrases while preserving polarity.
fn tighten_preserves_negations(
    src: &str,
    before_exp: &[String],
    after_exp: &[String],
    from_contraction: &[bool],
) -> bool {
    let before_negs: Vec<&str> = before_exp
        .iter()
        .map(String::as_str)
        .filter(|w| is_negative_word(w))
        .collect();
    let after_negs: Vec<&str> = after_exp
        .iter()
        .map(String::as_str)
        .filter(|w| is_negative_word(w))
        .collect();
    if before_negs == after_negs {
        // An unchanged "not" can still switch to a different action.
        fn targets(words: &[String]) -> impl Iterator<Item = Option<&str>> {
            words.iter().enumerate().filter(|(_, w)| is_negative_word(w)).map(|(i, _)| {
                words[i + 1..].iter().map(String::as_str).find(|w| !is_tighten_filler(w))
            })
        }
        return before_negs.is_empty() || targets(before_exp).eq(targets(after_exp));
    }
    if after_negs.is_empty() || after_negs.len() > before_negs.len() {
        return false;
    }
    let mut ai = 0usize;
    for &b in &before_negs {
        if ai < after_negs.len() && after_negs[ai] == b {
            ai += 1;
        }
    }
    if ai != after_negs.len() {
        return false;
    }

    let before_breaks = tighten_word_breaks(src, before_exp.len());
    let mut after_non_vocal: Vec<&str> = Vec::with_capacity(after_exp.len());
    let mut after_nv_map: Vec<Option<usize>> = Vec::with_capacity(after_exp.len());
    for w in after_exp {
        if is_vocal_filler_word(w) {
            after_nv_map.push(None);
        } else {
            after_nv_map.push(Some(after_non_vocal.len()));
            after_non_vocal.push(w.as_str());
        }
    }

    [false, true].into_iter().any(|rev| {
        align_subsequence_with_positions(after_exp, before_exp, rev).is_some_and(|mapped| {
            all_dropped_negs_safe(
                before_exp,
                &before_breaks,
                &after_non_vocal,
                &after_nv_map,
                &mapped,
                from_contraction,
            )
        })
    })
}

fn is_tighten_grammar_glue(w: &str, allow_repositioned_any: bool) -> bool {
    match w {
        "a" | "an" | "the" | "of" | "which" => true,
        "any" => allow_repositioned_any,
        _ => false,
    }
}

fn align_tighten_with_glue(
    before_exp: &[String],
    after_exp: &[String],
    max_glue: usize,
) -> Option<Vec<bool>> {
    #[derive(Clone, Copy)]
    enum Step {
        Unset,
        Match {
            prev_ai: usize,
            prev_g: usize,
            b_start: usize,
            b_len: usize,
        },
        Glue {
            prev_ai: usize,
            prev_g: usize,
        },
    }

    let n = after_exp.len();
    let m = before_exp.len();
    if n == 0 || m == 0 {
        return None;
    }

    let allow_repositioned_any = before_exp.iter().filter(|b| b.as_str() == "any").count()
        >= after_exp.iter().filter(|a| a.as_str() == "any").count();

    let cols = max_glue + 1;
    let mut dp = vec![usize::MAX; (n + 1) * cols];
    let mut prev = vec![Step::Unset; (n + 1) * cols];
    dp[0] = 0;

    for ai in 0..n {
        for g in 0..=max_glue {
            let bi = dp[ai * cols + g];
            if bi == usize::MAX {
                continue;
            }
            if let Some(rel) = before_exp[bi..]
                .iter()
                .position(|b| words_match_loose(b, &after_exp[ai]))
            {
                let j = bi + rel;
                let idx = (ai + 1) * cols + g;
                if j + 1 < dp[idx] {
                    dp[idx] = j + 1;
                    prev[idx] = Step::Match {
                        prev_ai: ai,
                        prev_g: g,
                        b_start: j,
                        b_len: 1,
                    };
                }
            }
            if bi + 1 < m {
                if let Some(rel) = before_exp[bi..]
                    .windows(2)
                    .position(|pair| matches_compound_pair(&after_exp[ai], &pair[0], &pair[1]))
                {
                    let j = bi + rel;
                    let idx = (ai + 1) * cols + g;
                    if j + 2 < dp[idx] {
                        dp[idx] = j + 2;
                        prev[idx] = Step::Match {
                            prev_ai: ai,
                            prev_g: g,
                            b_start: j,
                            b_len: 2,
                        };
                    }
                }
            }
            if ai + 1 < n {
                if let Some(rel) = before_exp[bi..]
                    .iter()
                    .position(|b| matches_compound_pair(b, &after_exp[ai], &after_exp[ai + 1]))
                {
                    let j = bi + rel;
                    let idx = (ai + 2) * cols + g;
                    if j + 1 < dp[idx] {
                        dp[idx] = j + 1;
                        prev[idx] = Step::Match {
                            prev_ai: ai,
                            prev_g: g,
                            b_start: j,
                            b_len: 1,
                        };
                    }
                }
            }
            if g < max_glue
                && !before_exp
                    .get(bi)
                    .is_some_and(|b| words_match_loose(b, &after_exp[ai]))
                && is_tighten_grammar_glue(&after_exp[ai], allow_repositioned_any)
            {
                let idx = (ai + 1) * cols + (g + 1);
                if bi < dp[idx] {
                    dp[idx] = bi;
                    prev[idx] = Step::Glue {
                        prev_ai: ai,
                        prev_g: g,
                    };
                }
            }
        }
    }

    for start_g in 0..=max_glue {
        if dp[n * cols + start_g] > m {
            continue;
        }
        let mut kept = vec![false; m];
        let mut glue_steps: Vec<(usize, usize)> = Vec::new();
        let (mut cur_ai, mut cur_g) = (n, start_g);
        let mut next_match_start: Option<usize> = None;
        let mut valid = true;
        while cur_ai > 0 {
            match prev[cur_ai * cols + cur_g] {
                Step::Match {
                    prev_ai,
                    prev_g,
                    b_start,
                    b_len,
                } => {
                    for offset in 0..b_len {
                        kept[b_start + offset] = true;
                    }
                    next_match_start = Some(b_start);
                    cur_ai = prev_ai;
                    cur_g = prev_g;
                }
                Step::Glue { prev_ai, prev_g } => {
                    let seam_bi = dp[prev_ai * cols + prev_g];
                    let Some(next_b) = next_match_start else {
                        valid = false;
                        break;
                    };
                    if seam_bi != next_b {
                        valid = false;
                        break;
                    }
                    glue_steps.push((prev_ai, seam_bi));
                    cur_ai = prev_ai;
                    cur_g = prev_g;
                }
                Step::Unset => {
                    valid = false;
                    break;
                }
            }
        }
        if !valid || !kept.iter().any(|&k| k) {
            continue;
        }
        let any_ok = glue_steps.into_iter().all(|(glue_ai, seam_bi)| {
            if after_exp[glue_ai] != "any" {
                return true;
            }
            seam_bi > 0
                && (0..seam_bi).rev().any(|j| {
                    !kept[j]
                        && before_exp[j] == "any"
                        && seam_bi - j <= 12
                        && !before_exp[j + 1..seam_bi]
                            .iter()
                            .any(|w| is_negative_word(w))
                })
        });
        if any_ok {
            return Some(kept);
        }
    }
    None
}

fn dropped_span_bounds(before_kept: &[bool], idx: usize) -> (usize, usize) {
    let mut start = idx;
    while start > 0 && !before_kept[start - 1] {
        start -= 1;
    }
    let mut end = idx + 1;
    while end < before_kept.len() && !before_kept[end] {
        end += 1;
    }
    (start, end)
}

fn count_distinct_words(
    word_starts: &[usize],
    before_exp: &[String],
    start: usize,
    end: usize,
    skip_fillers: bool,
) -> usize {
    let mut count = 0usize;
    let mut last_pos = None;
    for i in start..end {
        if skip_fillers && is_tighten_filler(&before_exp[i]) {
            continue;
        }
        let pos = word_starts[i];
        if last_pos != Some(pos) {
            count += 1;
            last_pos = Some(pos);
        }
    }
    count
}

fn is_roman_numeral_prefix(word: &str) -> bool {
    matches!(
        word,
        "part"
            | "chapter"
            | "section"
            | "phase"
            | "step"
            | "tier"
            | "stage"
            | "type"
            | "grade"
            | "level"
            | "version"
            | "act"
            | "book"
            | "volume"
            | "figure"
            | "appendix"
    )
}

fn has_declarative_sentence_end(slice: &str) -> bool {
    let bytes = slice.as_bytes();
    for (idx, ch) in slice.char_indices() {
        if ch == '.' || ch == '!' {
            if ch == '.' {
                let prev_is_dot = idx > 0 && bytes[idx - 1] == b'.';
                let next_is_dot = bytes.get(idx + 1) == Some(&b'.');
                if prev_is_dot || next_is_dot {
                    continue;
                }
            }
            let after = slice[idx + 1..].trim_start_matches(['"', '\'', '”', '’', ')', ']']);
            if after.is_empty() || after.as_bytes().first().is_some_and(u8::is_ascii_whitespace) {
                if ch == '!' {
                    return true;
                }
                let before_dot = slice[..idx]
                    .rsplit(|c: char| c.is_whitespace())
                    .next()
                    .unwrap_or("");
                let is_abbrev = matches!(
                    before_dot.to_ascii_lowercase().as_str(),
                    "dr" | "mr" | "ms" | "mrs" | "a.m" | "p.m"
                );
                if !is_abbrev {
                    return true;
                }
            }
        }
    }
    false
}

fn allows_stumble_retention_floor(
    src: &str,
    before_exp: &[String],
    before_kept: &[bool],
    word_starts: &[usize],
) -> bool {
    if word_starts.len() != before_exp.len() || before_kept.len() != before_exp.len() {
        return false;
    }
    let mut has_stumble_signal = false;
    let mut i = 0usize;
    while i < before_kept.len() {
        if before_kept[i] {
            i += 1;
            continue;
        }
        let gap_start = i;
        while i < before_kept.len() && !before_kept[i] {
            if is_vocal_filler_word(&before_exp[i])
                || matches!(before_exp[i].as_str(), "oh" | "wait" | "hold")
            {
                has_stumble_signal = true;
            }
            i += 1;
        }
        let start_byte = word_starts[gap_start];
        let end_byte = if i < word_starts.len() {
            word_starts[i]
        } else {
            src.len()
        };
        let span = &src[start_byte..end_byte];
        if has_declarative_sentence_end(span) {
            return false;
        }
        if span.contains('—')
            || span.contains('–')
            || span.contains("--")
            || span.contains("...")
            || span.contains('…')
            || span.contains('?')
            || has_dangling_pause_before(src, start_byte)
        {
            has_stumble_signal = true;
        }
    }
    has_stumble_signal
}

fn before_word_starts(src: &str, expected_len: usize) -> Vec<usize> {
    let mut out = Vec::with_capacity(expected_len);
    for m in WORD.find_iter(src) {
        let token = m.as_str().to_lowercase().replace('’', "'");
        let expanded = expand_contractions(&[token]);
        for _ in 0..expanded.len() {
            out.push(m.start());
        }
    }
    if out.len() != expected_len {
        return Vec::new();
    }
    out
}

fn content_ending_preserved(
    before_content_words: &[&String],
    after_content_words: &[&String],
) -> bool {
    let (Some(b_last), Some(a_last)) = (before_content_words.last(), after_content_words.last())
    else {
        return false;
    };
    if *b_last == *a_last {
        return true;
    }
    if let Some((b1, b2)) = before_content_words
        .len()
        .checked_sub(2)
        .map(|i| (before_content_words[i], before_content_words[i + 1]))
    {
        if matches_compound_pair(a_last, b1, b2) {
            return true;
        }
    }
    if let Some((a1, a2)) = after_content_words
        .len()
        .checked_sub(2)
        .map(|i| (after_content_words[i], after_content_words[i + 1]))
    {
        if matches_compound_pair(b_last, a1, a2) {
            return true;
        }
    }
    false
}

// Keep question endings in order, while allowing an abandoned opener
// ("Did you? Did you ...?") to be folded into the finished question.
fn preserves_question_endings(src: &str, content: &str) -> bool {
    if !src.contains('?') {
        return true;
    }
    let mut endings = question_mark_anchors(content).into_iter();
    let mut rest = src;
    while let Some((part, tail)) = rest.split_once('?') {
        rest = tail.trim_start_matches('?').trim_start();
        let offset = src.len() - tail.len() - 1 - part.len();
        let part = part.trim_end();
        if part.is_empty()
            || (part.get(..9).is_some_and(|s| s.eq_ignore_ascii_case("hold on, "))
                && rest.get(..8).is_some_and(|s| s.eq_ignore_ascii_case("oh yeah,")))
            || (rest.get(..part.len()).is_some_and(|s| s.eq_ignore_ascii_case(part))
                && rest[part.len()..].starts_with(char::is_whitespace))
        {
            continue;
        }
        // A pause can split one question into two. Do not consume the
        // real ending while checking a dangling preposition.
        let next_start = src.len() - rest.len();
        let next_word_end = next_start + rest.split_whitespace().next().map_or(0, str::len);
        if rest.contains('?')
            && has_dangling_pause_before(&src[offset..next_word_end], next_start - offset)
        {
            continue;
        }
        let Some(last) = WORD.find_iter(part).last() else { return false };
        let word = last.as_str().to_lowercase().replace('’', "'");
        if !endings.any(|(w, _)| w == word) {
            return false;
        }
    }
    true
}

// A deletion can be a perfectly ordered subsequence yet change a request
// into an order, or a suggestion into a statement. Speech may omit the '?'.
fn preserves_requests(before: &[String], after: &[String]) -> bool {
    fn cues(words: &[String]) -> Vec<(&str, &str)> {
        let mut result = Vec::new();
        for pair in words.windows(2) {
            let cue = (pair[0].as_str(), pair[1].as_str());
            if matches!(cue, ("can" | "could" | "would" | "will" | "should", "you" | "we")
                | ("what", "if" | "about") | ("how", "about"))
            {
                result.push(cue);
            }
        }
        result
    }
    cues(before) == cues(after)
}

/// True when the answer cut a "like" that is a real word, as in "I like it", "looks like rain" or
/// "apps like Slack", out of words it kept. It counts as real unless a pause or the words beside it
/// mark a filler.
fn loses_real_like(src: &str, before: &[String], kept: &[bool]) -> bool {
    if !before.iter().zip(kept).any(|(word, kept)| word == "like" && !kept) {
        return false;
    }
    let starts = before_word_starts(src, before.len());
    if starts.is_empty() {
        return false;
    }
    let len = before.len();
    // The nearest words that are not fillers, and how many "like" were kept so far.
    let (mut prevs, mut nexts, mut likes) = (vec![None; len], vec![None; len], vec![0; len + 1]);
    let is_filler: Vec<bool> = before.iter().map(|word| is_tighten_filler(word)).collect();
    let mut near = None;
    for i in 0..len {
        prevs[i] = near;
        if !is_filler[i] {
            near = Some(i);
        }
        likes[i + 1] = likes[i] + usize::from(before[i] == "like" && kept[i]);
    }
    near = None;
    for i in (0..len).rev() {
        nexts[i] = near;
        // The answer may cut an article together with the "like".
        if !is_filler[i] && (kept[i] || !matches!(before[i].as_str(), "a" | "an" | "the")) {
            near = Some(i);
        }
    }
    (0..len).filter(|&i| before[i] == "like" && !kept[i]).any(|i| {
        let left = src[..starts[i]].trim_end();
        let right = src[starts[i]..].trim_start_matches(char::is_alphanumeric);
        // The word "like" in quotes, and "like-minded".
        let quoted = left.ends_with(['"', '“', '\'', '‘', '`']) && right.starts_with(['"', '”', '\'', '’', '`']);
        if quoted || right.starts_with('-') {
            return true;
        }
        let right = right.trim_start();
        // A pause before it marks a filler. In "I, uh, like it" the pause belongs to the "uh".
        let pause = left.chars().next_back().is_none_or(|c| !c.is_alphanumeric());
        if pause && (right.starts_with(',') || i == 0 || !is_vocal_filler_word(&before[i - 1])) {
            return false;
        }
        let Some(prev) = prevs[i] else {
            return false;
        };
        // In "I think I like it" the second "I" may be cut together with the "like".
        let from = if !kept[prev] && matches!(before[prev].as_str(), "i" | "you" | "we" | "they") {
            prevs[prev]
        } else {
            Some(prev)
        };
        let Some(from) = from.filter(|&from| kept[from]) else {
            return false;
        };
        // Another "like" beside it stayed.
        if likes[nexts[i].unwrap_or(len)] > likes[from] {
            return false;
        }
        // At the end of a sentence, or "like to" cut as a pair.
        let cut_to = before.get(i + 1).is_some_and(|word| word == "to") && !kept[i + 1];
        if cut_to || right.is_empty() || right.starts_with(['.', '?', '!']) {
            return true;
        }
        let Some(next) = nexts[i].filter(|&next| kept[next]) else {
            return false;
        };
        // "Kind of like how it looks" is no "of like ten".
        let kind_of = before[prev] == "of" && prev > 0 && matches!(before[prev - 1].as_str(), "kind" | "sort");
        !like_is_filler_between(if kind_of { "" } else { &before[prev] }, &before[next])
    })
}

/// "Like" with no pause around it: is it a filler after `prev` and before `next`?
fn like_is_filler_between(prev: &str, next: &str) -> bool {
    // "We like went home", "I like never know". These rarely follow a real "like".
    if matches!(
        next,
        "never" | "always" | "probably" | "totally" | "completely" | "want" | "wanted" | "went"
            | "go" | "get" | "got" | "need" | "needed" | "know" | "knew" | "think" | "thought" | "forgot"
            | "tried" | "started" | "finished" | "make" | "tell" | "ask" | "send"
    ) {
        return true;
    }
    if matches!(next, "him" | "them" | "me" | "us") {
        return false;
    }
    if matches!(prev, "and" | "but" | "or" | "because" | "if" | "when" | "then" | "that" | "know" | "mean") {
        return true;
    }
    // "It costs like ten dollars", but "paid like a king".
    if matches!(prev, "cost" | "costs" | "paid" | "spent") {
        return is_number_like(next);
    }
    // "It was like chaos", "we need like a plan", "on like Monday". But "it is like this".
    matches!(
        prev,
        "is" | "are" | "am" | "was" | "were" | "be" | "been" | "there" | "need" | "needs" | "needed"
            | "want" | "wants" | "wanted" | "have" | "has" | "had" | "got" | "get" | "take" | "takes" | "took"
            | "make" | "makes" | "made" | "for" | "in" | "at" | "by" | "with" | "of" | "after" | "before"
            | "about" | "on" | "until" | "since" | "from" | "around" | "every"
    ) && !matches!(next, "it" | "this" | "that" | "these" | "those" | "her" | "you")
}

fn is_safe_tighten(
    raw: &str,
    formatted: &str,
    vocabulary: &str,
    preserved_triggers: &[&str],
) -> bool {
    let reconciled_buf;
    let src = if vocabulary.trim().is_empty() {
        raw
    } else {
        reconciled_buf = reconcile_raw_with_vocab(raw, formatted, vocabulary);
        reconciled_buf.as_str()
    };

    if !tokens(&ARROW, src).eq(tokens(&ARROW, formatted))
        || !technical_literals_match(src, formatted)
        || !keeps_emoji_and_fences(src, formatted)
    {
        return false;
    }
    let Some(mut lines) = flatten_tables(src, formatted) else {
        return false;
    };
    strip_lists(&mut lines);
    let content = lines
        .iter()
        .filter(|line| !BORDER.is_match(line))
        .map(|line| {
            let line = line.trim();
            line.strip_prefix('|')
                .and_then(|inner| inner.strip_suffix('|'))
                .filter(|inner| !inner.is_empty() && !inner.contains('|'))
                .map_or(line, str::trim)
        })
        .collect::<Vec<_>>()
        .join("\n");

    let src_ops = filtered_operator_matches(src);
    let cnt_ops = filtered_operator_matches(&content);
    if !src_ops.iter().map(|op| op.2).eq(cnt_ops.iter().map(|op| op.2)) {
        return false;
    }
    if !src_ops.is_empty() {
        let clean_src = without_comma_fillers(src);
        if !operator_segments_match_tighten(src, &content)
            && !operator_segments_match_tighten(&clean_src, &content)
            && !operator_segments_match_tighten(&without_dropped_fillers(src, &content), &content)
        {
            return false;
        }
    }
    if ARROW.is_match(src) {
        let src_segs: Vec<Vec<String>> = ARROW
            .split(src)
            .map(|seg| expand_contractions(&words_for_tighten(seg)))
            .collect();
        let cnt_segs: Vec<Vec<String>> = ARROW
            .split(&content)
            .map(|seg| expand_contractions(&words_for_tighten(seg)))
            .collect();
        if src_segs.len() != cnt_segs.len()
            || !src_segs.iter().zip(cnt_segs.iter()).all(|(s, c)| {
                is_ordered_subsequence(c, s) && (s.is_empty() || !c.is_empty())
            })
        {
            return false;
        }
    }

    let final_code = inline_code(formatted);
    if !inline_code(src)
        .iter()
        .all(|span| final_code.contains(span))
        || !final_code
            .iter()
            .all(|(_, value)| src.to_lowercase().contains(&value.to_lowercase()))
    {
        return false;
    }

    let before = words_for_tighten(src);
    let after = words_for_tighten(&content);
    if before.is_empty() || after.is_empty() || after.len() > before.len() + 2 {
        return false;
    }
    if !tokens(&NUMBER, src).eq(tokens(&NUMBER, &content))
        || !technical_literals_match(src, &content)
        || (PREAMBLE.is_match(content.trim()) && !PREAMBLE.is_match(src.trim()))
    {
        return false;
    }

    if !preserves_triggers(src, &content, preserved_triggers) {
        return false;
    }

    let (before_exp, from_contraction) = expand_contractions_with_origin(&before);
    let after_exp = expand_contractions(&after);

    if (src.contains('?') && before == after && question_mark_anchors(src) != question_mark_anchors(&content))
        || !preserves_question_endings(src, &content)
        || !preserves_requests(&before_exp, &after_exp)
        || !tighten_preserves_negations(src, &before_exp, &after_exp, &from_contraction)
    {
        return false;
    }

    // Align after_exp against before_exp early (strict subsequence, or up to 2 structural glue
    // words when tightened by >= 2 words) so sentence-start false-start checks can inspect kept tokens.
    let tightened_by_two_plus = after_exp.len() + 2 <= before_exp.len();
    let before_kept: Vec<bool> =
        if let Some(mapped) = align_subsequence_with_positions(&after_exp, &before_exp, false) {
            mapped.into_iter().map(|slot| slot.is_some()).collect()
        } else if tightened_by_two_plus {
            let Some(kept) = align_tighten_with_glue(&before_exp, &after_exp, 2) else {
                return false;
            };
            kept
        } else {
            return false;
        };

    if loses_real_like(src, &before_exp, &before_kept) {
        return false;
    }

    let word_starts = if tightened_by_two_plus {
        before_word_starts(src, before_exp.len())
    } else {
        Vec::new()
    };

    // Preserve proper names (skipping fillers, non-content words, and multi-word sentence-start
    // false starts; mid-sentence "Will"/"May" stay protected) and configured vocab.
    let vocab_entries = crate::storage::vocab_words(vocabulary);
    let count = |in_words: &[String], word: &str| {
        in_words
            .iter()
            .filter(|v| words_match_loose(v, word))
            .count()
    };
    for m in NAME.find_iter(src) {
        let name = m.as_str();
        let lower = name.to_lowercase();
        let has_lowercase = name.chars().skip(1).any(char::is_lowercase);
        if NAMED_FILLER.is_match(name) || (is_tighten_filler(&lower) && has_lowercase) {
            continue;
        }
        let at_sent_start = m.start() == find_sentence_start(src, m.start())
            || src[find_sentence_start(src, m.start())..m.start()]
                .trim()
                .is_empty();
        if is_non_content_word(name)
            && lower != "i"
            && (at_sent_start || (has_lowercase && !matches!(lower.as_str(), "will" | "may")))
        {
            continue;
        }
        if lower == "i" && tightened_by_two_plus {
            if let Some(idx) = word_starts.iter().position(|&pos| pos == m.start()) {
                if !before_kept[idx]
                    && (idx == 0 || !is_roman_numeral_prefix(&before_exp[idx - 1]))
                {
                    let (gap_start, gap_end) = dropped_span_bounds(&before_kept, idx);
                    let is_subordinate_opener = matches!(
                        before_exp[gap_start].as_str(),
                        "if" | "when"
                            | "unless"
                            | "until"
                            | "before"
                            | "after"
                            | "while"
                            | "because"
                            | "since"
                            | "although"
                            | "though"
                    );
                    let next_kept_byte = if gap_end < word_starts.len() {
                        word_starts[gap_end]
                    } else {
                        src.len()
                    };
                    let gap_slice = &src[word_starts[gap_start]..next_kept_byte];
                    if !is_subordinate_opener
                        && !has_declarative_sentence_end(gap_slice)
                        && count_distinct_words(&word_starts, &before_exp, gap_start, gap_end, true)
                            >= 3
                    {
                        continue;
                    }
                }
            }
        }
        if at_sent_start
            && has_lowercase
            && tightened_by_two_plus
            && !vocab_entries.iter().any(|v| v.eq_ignore_ascii_case(name))
        {
            if let Some(idx) = word_starts.iter().position(|&pos| pos == m.start()) {
                if !before_kept[idx] {
                    let (_, gap_end) = dropped_span_bounds(&before_kept, idx);
                    let non_filler_dropped =
                        count_distinct_words(&word_starts, &before_exp, idx, gap_end, true);
                    if non_filler_dropped >= 2 {
                        let next_kept_byte = if gap_end < word_starts.len() {
                            word_starts[gap_end]
                        } else {
                            src.len()
                        };
                        let span_text = &src[m.start()..next_kept_byte];
                        let no_sentence_end = !has_declarative_sentence_end(span_text);
                        let has_interrupted_dash_or_ellipsis = no_sentence_end
                            && (span_text.contains('—')
                                || span_text.contains('–')
                                || span_text.contains("--")
                                || span_text.contains("...")
                                || span_text.contains('…'));
                        let has_rhetorical_q_opener = no_sentence_end
                            && non_filler_dropped >= 4
                            && span_text.contains('?')
                            && matches!(
                                lower.as_str(),
                                "hold" | "hang" | "guess" | "wonder" | "check" | "look"
                            );
                        let has_dangling_q_or_long_restart = no_sentence_end
                            && has_dangling_pause_before(src, m.start())
                            && (non_filler_dropped >= 3
                                || src[..m.start()].trim_end().ends_with('?'));
                        if has_interrupted_dash_or_ellipsis
                            || has_dangling_q_or_long_restart
                            || has_rhetorical_q_opener
                        {
                            continue;
                        }
                    }
                }
            }
        }
        let terms = expand_contractions(&words(name));
        if terms
            .iter()
            .all(|word| count(&before_exp, word) >= count(&terms, word))
            && terms
                .iter()
                .any(|word| count(&after_exp, word) < count(&terms, word))
        {
            return false;
        }
    }
    for term in &vocab_entries {
        let terms = expand_contractions(&words(term));
        if terms
            .iter()
            .all(|word| count(&before_exp, word) >= count(&terms, word))
            && terms
                .iter()
                .any(|word| count(&after_exp, word) < count(&terms, word))
        {
            return false;
        }
    }

    // Compute >= 55% content-word retention (or >= 40% when >= 6 content words and the ending
    // content thought survives) after removing fillers/hedges and multi-word stutters.
    let before_base = dedup_stutters(&strip_tighten_fillers(&before_exp));
    let before_content_words: Vec<&String> = before_base
        .iter()
        .filter(|w| is_tighten_content_word(w))
        .collect();
    let before_content = before_content_words.len();
    if before_content > 0 {
        let after_content_words: Vec<&String> = after_exp
            .iter()
            .filter(|w| is_tighten_content_word(w))
            .collect();
        let after_content = after_content_words.len();
        let min_retention_pct = if before_content >= 6
            && content_ending_preserved(&before_content_words, &after_content_words)
            && allows_stumble_retention_floor(src, &before_exp, &before_kept, &word_starts)
        {
            40
        } else {
            55
        };
        if after_content * 100 < before_content * min_retention_pct {
            return false;
        }
    } else if !before_base.is_empty() {
        let after_non_filler = after_exp.iter().filter(|w| !is_tighten_filler(w)).count();
        if after_non_filler * 100 < before_base.len() * 55 {
            return false;
        }
    }

    // If `src` itself contains list lines, forbid list-line regrouping.
    if src.lines().any(|line| list_item(line).is_some())
        && !keeps_list_lines_for_style(
            src,
            formatted,
            vocabulary,
            crate::storage::Style::Tighten,
            preserved_triggers,
        )
    {
        return false;
    }

    true
}

fn is_safe_for_style(
    raw: &str,
    formatted: &str,
    vocabulary: &str,
    style: crate::storage::Style,
    preserved_triggers: &[&str],
) -> bool {
    // Repeated spoken digits can be significant even when the identifier
    // cannot be compacted. Neither style may treat them as ordinary stutters.
    static DIGIT_RUN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?i)\b(?:zero|one|two|three|four|five|six|seven|eight|nine)",
            r"(?:,?[ \t]+(?:zero|one|two|three|four|five|six|seven|eight|nine))+\b"
        )).unwrap()
    });
    let digits = |m: regex::Match<'_>| parse_spoken_frac_digits(&m.as_str().replace(',', ""));
    if !DIGIT_RUN.find_iter(raw).map(digits).eq(DIGIT_RUN.find_iter(formatted).map(digits)) {
        return false;
    }
    match style {
        crate::storage::Style::Clean => {
            is_safe(raw, formatted, vocabulary)
                && preserves_triggers(raw, formatted, preserved_triggers)
        }
        crate::storage::Style::Tighten => {
            is_safe_tighten(raw, formatted, vocabulary, preserved_triggers)
        }
    }
}

const COUNTS: [&str; 20] = [
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
    "twenty",
];
const ORDINALS: [&str; 20] = [
    "first",
    "second",
    "third",
    "fourth",
    "fifth",
    "sixth",
    "seventh",
    "eighth",
    "ninth",
    "tenth",
    "eleventh",
    "twelfth",
    "thirteenth",
    "fourteenth",
    "fifteenth",
    "sixteenth",
    "seventeenth",
    "eighteenth",
    "nineteenth",
    "twentieth",
];

static LIST_REQUEST: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)\b(?:I\s+(?:need|want|would\s+like)\s+(?:to\s+)?(?:(?:make|create|write)\s+)?",
        r"(?:a\s+|my\s+|the\s+)?|(?:please\s+)?(?:make|create|write)\s+(?:me\s+)?",
        r"(?:a\s+|my\s+|the\s+)?)(?P<kind>(?:shopping|grocery|number(?:ed)?|letter(?:ed)?|",
        r"bullet(?:ed)?)\s+list\b|list\s+for\s+(?:the\s+)?groceries\b)"
    ))
    .unwrap()
});
static LIST_COUNT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s+(?:with|of)\s+([a-z]+|[0-9]{1,2})\s+(items|options)\b").unwrap()
});
static LIST_SEPARATOR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*([,.:!?])?\s*").unwrap());
static LIST_QUALIFIER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^\s+or\s+so\b").unwrap());
static LIST_INTRO: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)\b(?:it['’]s\s+going\s+to\s+be|it\s+is\s+going\s+to\s+be|",
        r"the\s+items\s+are|they\s+are|here\s+are\s+the\s+items)\b"
    ))
    .unwrap()
});
static INCOMPLETE_INTRO: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:it['’]s|it\s+is|the\s+items|they|here)\b").unwrap());
static SENTENCE_END: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[.!?](?:\s|$)").unwrap());
static ORDINAL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"(?i)\b({})\s*,\s*", ORDINALS.join("|"))).unwrap());
static CONJUNCTION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\s+(?:and|or)\s+").unwrap());
static LIST_AMBIGUITY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)["“”\x60]|(?:^|[^\w])['‘’]|['‘’](?:[^\w]|$)|\bscratch\s+that\b"#).unwrap()
});
static FOLLOWUP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\boh\s*,\s*and\s+").unwrap());
static LIST_PREFIX_REFUSAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)\b(?:not|never|no|without|don['’]t|doesn['’]t|cannot|can['’]t|explain|example|",
        r"quoted|quote|said|says?|reads?|mentioned|mentions?|wrote|written|whether|how|if|why|",
        r"word|phrase|label|called|named)\b"
    ))
    .unwrap()
});
static ITEM_START_REFUSAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:or|and|between|about|approximately|roughly|at\s+least|at\s+most|maybe)\b")
        .unwrap()
});
static ORDINAL_REFERENCE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)\b(?:word|term|phrase|label|called|named|says?|reads?|marked|printed|means?|",
        r"mentions?|mentioned)\s*[:,]?\s*$"
    ))
    .unwrap()
});

fn valid_item(text: &str) -> bool {
    WORD.is_match(text)
        && !matches!(
            text.trim_end_matches(|c: char| !c.is_alphanumeric())
                .to_ascii_lowercase()
                .as_str(),
            "and" | "or"
        )
}

fn comma_items(body: &str, count: Option<usize>) -> Option<Vec<&str>> {
    let mut items: Vec<_> = body.split(',').map(str::trim).collect();
    if count == Some(items.len() + 1) {
        let last = items.pop()?;
        let mut boundaries = CONJUNCTION.find_iter(last);
        let split = boundaries.next()?.start();
        if boundaries.next().is_some() {
            return None;
        }
        items.extend([last[..split].trim_end(), last[split..].trim_start()]);
    }
    ((2..=20).contains(&items.len())
        && count.is_none_or(|count| count == items.len())
        && items.iter().all(|item| valid_item(item)))
    .then_some(items)
}

fn ordinal_items(body: &str, count: Option<usize>) -> Option<Vec<&str>> {
    let markers: Vec<_> = ORDINAL.captures_iter(body).collect();
    if !(2..=ORDINALS.len()).contains(&markers.len())
        || count.is_some_and(|count| count != markers.len())
        || markers.first()?.get(0)?.start() != 0
    {
        return None;
    }
    markers
        .iter()
        .enumerate()
        .map(|(index, marker)| {
            let range = marker.get(0)?;
            let start = range.start();
            let end = markers
                .get(index + 1)
                .and_then(|next| next.get(0))
                .map_or(body.len(), |next| next.start());
            let content = body[range.end()..end]
                .trim()
                .trim_end_matches(',')
                .trim_end();
            (marker[1].eq_ignore_ascii_case(ORDINALS[index])
                && !ORDINAL_REFERENCE.is_match(&body[..start])
                && valid_item(content))
            .then_some(body[start..end].trim().trim_end_matches(',').trim_end())
        })
        .collect()
}

fn split_list_body(body: &str, numbered: bool) -> (&str, &str, &str) {
    let mut markers = ORDINAL.captures_iter(body).peekable();
    let mut seen = 0;
    for stop in SENTENCE_END.find_iter(body) {
        let end = stop.start() + 1;
        if numbered {
            while markers
                .peek()
                .is_some_and(|marker| marker.get(0).unwrap().start() < end)
            {
                markers.next();
                seen += 1;
            }
            let rest = body[end..].trim_start();
            if let (Some(expected), Some(marker)) = (ORDINALS.get(seen), markers.peek()) {
                if marker.get(0).unwrap().start() == body.len() - rest.len()
                    && marker[1].eq_ignore_ascii_case(expected)
                {
                    continue;
                }
            }
        }
        return (&body[..end - 1], &body[end - 1..end], &body[end..]);
    }
    (body, "", "")
}

pub(crate) fn spoken_list(raw: &str, vocabulary: &str) -> Option<String> {
    // shortcut: handles explicit lists without corrections, until original-source span handling is ported.
    if raw.len() > 2_000_000
        || LIST_AMBIGUITY.is_match(raw)
        || raw.lines().any(|line| list_item(line).is_some())
    {
        return None;
    }
    let mut requests = LIST_REQUEST.captures_iter(raw);
    let request = requests.next()?;
    if requests.next().is_some() {
        return None;
    }
    let kind = request["kind"].to_ascii_lowercase();
    let numbered = kind.starts_with("number");
    let lettered = kind.starts_with("letter");
    let bulleted = kind.starts_with("bullet");
    let after_request = &raw[request.get(0)?.end()..];
    let (count, tail) = if let Some(declared) = LIST_COUNT.captures(after_request) {
        if !numbered && !lettered && !declared[2].eq_ignore_ascii_case("items") {
            return None;
        }
        let word = &declared[1];
        let count = word.parse::<usize>().ok().or_else(|| {
            COUNTS
                .iter()
                .position(|count| word.eq_ignore_ascii_case(count))
                .map(|n| n + 1)
        })?;
        if !(2..=20).contains(&count) {
            return None;
        }
        let tail = &after_request[declared.get(0)?.end()..];
        let qualifier_end = if !numbered && !lettered {
            LIST_QUALIFIER
                .find(tail)
                .map_or(0, |qualifier| qualifier.end())
        } else {
            0
        };
        (Some(count), &tail[qualifier_end..])
    } else {
        (None, after_request)
    };
    let separator = LIST_SEPARATOR.captures(tail)?;
    if count.is_none() {
        match separator.get(1).map(|stop| stop.as_str()) {
            _ if lettered => return None,
            Some(",") => return None,
            None if !numbered && !bulleted => return None,
            _ => {}
        }
    }
    let mut rest = &tail[separator.get(0)?.end()..];
    let heading = raw[..raw.len() - rest.len()].trim_end();
    let mut formatted = heading.to_owned();
    if count.is_some() && !numbered && !lettered {
        if let Some(intro) = LIST_INTRO.find(rest).filter(|intro| intro.start() == 0) {
            let intro_tail = &rest[intro.end()..];
            let end = intro.end() + LIST_SEPARATOR.find(intro_tail)?.end();
            formatted.push('\n');
            formatted.push_str(rest[..end].trim_end());
            rest = &rest[end..];
            if LIST_INTRO.is_match(rest) {
                return None;
            }
        } else if INCOMPLETE_INTRO.is_match(rest) {
            return None;
        }
    }
    if LIST_PREFIX_REFUSAL.is_match(&formatted) || ITEM_START_REFUSAL.is_match(rest) {
        return None;
    }
    let (body, stop, suffix, followup) = if count.is_some() && !numbered && !lettered {
        let mut cues = FOLLOWUP.find_iter(rest);
        if let Some(cue) = cues.next() {
            let (body, stop, between) = split_list_body(&rest[..cue.start()], false);
            let (added, ending, suffix) = split_list_body(&rest[cue.start()..], false);
            let content = added.get(cue.len()..)?.trim();
            if cues.next().is_some()
                || !between.trim().is_empty()
                || !valid_item(content)
                || content.contains(',')
                || OPERATOR.is_match(added)
                || technical_literals(added).next().is_some()
            {
                return None;
            }
            (body, stop, suffix, Some((added.trim_end(), ending)))
        } else {
            let (body, stop, suffix) = split_list_body(rest, false);
            (body, stop, suffix, None)
        }
    } else {
        let (body, stop, suffix) = split_list_body(rest, numbered);
        (body, stop, suffix, None)
    };
    if stop.is_empty() && count.is_none() && !numbered && !bulleted {
        return None;
    }
    if OPERATOR.is_match(body) || technical_literals(body).next().is_some() {
        return None;
    }
    let items = if numbered {
        ordinal_items(body.trim(), count)?
    } else {
        comma_items(body, count)?
    };
    for (index, item) in items.iter().enumerate() {
        formatted.push('\n');
        if numbered {
            formatted.push_str(&format!("{}. ", index + 1));
        } else if lettered {
            formatted.push(char::from(b'A' + index as u8));
            formatted.push_str(". ");
        } else {
            formatted.push_str("- ");
        }
        formatted.push_str(item);
    }
    formatted.push_str(stop);
    if let Some((added, ending)) = followup {
        formatted.push_str("\n- ");
        formatted.push_str(added);
        formatted.push_str(ending);
    }
    if !suffix.trim().is_empty() {
        formatted.push_str("\n\n");
        formatted.push_str(suffix);
    }
    is_safe(raw, &formatted, vocabulary).then_some(formatted)
}

fn list_item(line: &str) -> Option<&str> {
    if let Some(bullet) = BULLET.captures(line) {
        return bullet.get(1).map(|item| item.as_str());
    }
    ORDERED.captures(line)?.get(4).map(|item| item.as_str())
}

#[cfg(test)]
fn keeps_list_lines(local: &str, candidate: &str, vocabulary: &str) -> bool {
    keeps_list_lines_for_style(
        local,
        candidate,
        vocabulary,
        crate::storage::Style::Clean,
        &[],
    )
}

pub(crate) fn keeps_list_lines_for_style(
    local: &str,
    candidate: &str,
    vocabulary: &str,
    style: crate::storage::Style,
    preserved_triggers: &[&str],
) -> bool {
    let lines = |text: &str| text.lines().filter(|line| !line.trim().is_empty()).count();
    lines(local) == lines(candidate)
        && local
            .lines()
            .filter(|line| !line.trim().is_empty())
            .zip(candidate.lines().filter(|line| !line.trim().is_empty()))
            .all(
                |(before, after)| match (list_item(before), list_item(after)) {
                    (Some(item), Some(edited)) => {
                        is_safe_for_style(item, edited, vocabulary, style, preserved_triggers)
                    }
                    (None, None) => true,
                    _ => false,
                },
            )
}

/// Result of deterministic pre-formatting applied to a raw transcript before optional AI cleanup.
///
/// Callers (such as `engine.rs`) should feed [`Self::model_input`] to AI cleanup and validate
/// any model output with [`Self::is_safe_output`] (which validates against the self-corrected
/// source rather than the uncorrected raw transcript).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PreparedDictation {
    /// Transcript after deterministic spoken self-corrections (equal to `raw` when none applied).
    pub(crate) corrected: String,
    /// Optional locally formatted spoken list derived from [`Self::corrected`].
    pub(crate) local_list: Option<String>,
    /// A spoken correction or identifier requires the full utterance, even when chunks were precleaned.
    pub(crate) self_corrected: bool,
    pub(crate) only_clock_correction: bool,
    /// True when any deterministic local transform (self-correction, spoken command, or vocab post-pass) modified the transcript.
    pub(crate) locally_edited: bool,
    /// True when a spoken scratch/delete command discarded the entire utterance.
    pub(crate) discarded: bool,
    /// True when [`spoken_list`] formatted an explicit spoken list.
    pub(crate) list_formatted: bool,
    /// Telemetry counts of deterministic fixes applied during preparation.
    pub(crate) fixes: crate::storage::FixCounts,
    vocabulary: String,
    /// "um" may be a word here, so it isn't deleted as a filler.
    pub keep_um: bool,
    /// Cleanup that loses an "um" is refused. The caller sets all three with [`Self::set_language`].
    pub um_must_stay: bool,
    /// Cleanup that loses an "er" is refused.
    pub er_must_stay: bool,
}

impl PreparedDictation {
    /// Decides what "um" and "er" are in `text`, for the chosen speech language.
    pub(crate) fn set_language(&mut self, text: &str, language: &str) {
        self.keep_um = um_is_a_word(text, language);
        self.um_must_stay = um_must_stay(text, language);
        self.er_must_stay = er_must_stay(text, language);
    }

    /// Text to pass into the AI cleanup model.
    pub fn model_input(&self) -> &str {
        self.local_list.as_deref().unwrap_or(&self.corrected)
    }

    /// Validates a model-cleaned candidate against the self-corrected source and any local list.
    #[cfg(test)]
    pub fn is_safe_output(&self, candidate: &str, vocabulary: &str) -> bool {
        if self.discarded {
            return false;
        }
        is_safe(&self.corrected, candidate, vocabulary)
            && self
                .local_list
                .as_deref()
                .is_none_or(|list| keeps_list_lines(list, candidate, vocabulary))
    }

    /// Validates a model-cleaned candidate under the requested cleanup style while preserving
    /// any raw snippet trigger words matched before cleanup.
    pub fn is_safe_output_for_style(
        &self,
        formatted: &str,
        style: crate::storage::Style,
        preserved_triggers: &[&str],
    ) -> bool {
        if self.discarded
            || self.um_must_stay && loses_word(&self.corrected, formatted, "um")
            || self.er_must_stay && loses_word(&self.corrected, formatted, "er")
        {
            return false;
        }
        is_safe_for_style(
            &self.corrected,
            formatted,
            &self.vocabulary,
            style,
            preserved_triggers,
        ) && self.local_list.as_deref().is_none_or(|list| {
            keeps_list_lines_for_style(
                list,
                formatted,
                &self.vocabulary,
                style,
                preserved_triggers,
            )
        })
    }

    /// Local fallback text when AI cleanup is disabled, fails, or is rejected by `is_safe`.
    pub fn local_fallback(&self) -> Option<&str> {
        if self.discarded {
            return None;
        }
        self.local_list
            .as_deref()
            .or_else(|| self.locally_edited.then_some(self.corrected.as_str()))
    }

    /// Computes combined [`crate::storage::FixCounts`] after cleanup or deterministic filler stripping
    /// produced `final_text`, counting vocal fillers removed relative to [`Self::corrected`].
    #[allow(dead_code)]
    pub fn fixes_after_cleanup(&self, final_text: &str) -> crate::storage::FixCounts {
        let mut out = self.fixes;
        let (_, before_fillers) = strip_vocal_fillers_counted(&self.corrected, &self.vocabulary, self.keep_um);
        let (_, after_fillers) = strip_vocal_fillers_counted(final_text, &self.vocabulary, self.keep_um);
        out.fillers = out
            .fillers
            .saturating_add(before_fillers.saturating_sub(after_fillers));
        out
    }
}

fn strip_after_filler_punct(s: &str) -> &str {
    if let Some(rest) = s.strip_prefix(',').or_else(|| s.strip_prefix(';')) {
        rest.trim_start_matches([' ', '\t'])
    } else if s.starts_with('.') && !s.starts_with("..") {
        s[1..].trim_start_matches([' ', '\t'])
    } else {
        s
    }
}

/// Strictly ASCII-sorted English stopwords shared across Voice Profile, Meeting Q&A BM25,
/// and Dictionary edit-suggestion filtering.
pub(crate) const ENGLISH_STOPWORDS: &[&str] = &[
    "a", "about", "above", "after", "again", "against", "all", "am", "an", "and", "any", "are",
    "aren't", "as", "at", "be", "because", "been", "before", "being", "below", "between", "both",
    "but", "by", "can", "can't", "cannot", "could", "couldn't", "did", "didn't", "do", "does",
    "doesn't", "doing", "don't", "down", "during", "each", "few", "for", "from", "further", "get",
    "got", "had", "hadn't", "has", "hasn't", "have", "haven't", "having", "he", "he'd", "he'll",
    "he's", "her", "here", "hers", "herself", "him", "himself", "his", "how", "i", "i'd", "i'll",
    "i'm", "i've", "if", "in", "into", "is", "isn't", "it", "it's", "its", "itself", "just",
    "let", "let's", "like", "me", "more", "most", "must", "my", "myself", "no", "nor", "not",
    "now", "of", "off", "ok", "okay", "on", "once", "one", "only", "or", "other", "our", "ours",
    "out", "over", "own", "really", "right", "same", "she", "she'd", "she'll", "she's", "should",
    "shouldn't", "so", "some", "still", "such", "than", "that", "that's", "the", "their", "theirs",
    "them", "themselves", "then", "there", "there's", "these", "they", "they'd", "they'll",
    "they're", "they've", "this", "those", "through", "to", "too", "uh", "um", "under", "until",
    "up", "us", "very", "want", "was", "wasn't", "we", "we'd", "we'll", "we're", "we've", "well",
    "were", "weren't", "what", "when", "where", "which", "while", "who", "whom", "why", "will",
    "with", "won't", "would", "wouldn't", "yeah", "yes", "yet", "you", "you'd", "you'll",
    "you're", "you've", "your", "yours", "yourself",
];

/// Returns `true` if lowercase `word` is in [`ENGLISH_STOPWORDS`].
pub(crate) fn is_english_stopword(word: &str) -> bool {
    ENGLISH_STOPWORDS.binary_search(&word).is_ok()
}

/// Deterministically removes spoken vocal hesitation fillers (`um`, `umm`, `uh`, `uhh`,
/// `erm`, `hmm`, etc.) outside quotes, backticks, URLs, emails, technical literals, and
/// configured vocabulary entries, repairing surrounding punctuation, whitespace, and sentence
/// capitalization. `keep_um` comes from [`um_is_a_word`]. Returns `(text, changed)`.
pub(crate) fn strip_vocal_fillers(text: &str, vocabulary: &str, keep_um: bool) -> (String, bool) {
    let (out, count) = strip_vocal_fillers_counted(text, vocabulary, keep_um);
    (out, count > 0)
}

/// Same as [`strip_vocal_fillers`], returning `(text, removed_filler_count)` for fix telemetry.
fn strip_vocal_fillers_counted(text: &str, vocabulary: &str, keep_um: bool) -> (String, u32) {
    if text.is_empty() || text.len() > 2_000_000 || !VOCAL_FILLER.is_match(text) {
        return (text.to_owned(), 0);
    }

    let vocab_entries = crate::storage::vocab_words(vocabulary);
    let overlaps = |ranges: &[(usize, usize)], s: usize, e: usize| {
        ranges.iter().any(|&(rs, re)| s < re && e > rs)
    };

    let mut current = text.to_owned();
    let mut removed = 0u32;

    for _ in 0..1024 {
        let mut backtick_ranges = inline_code_full_ranges(&current);
        for m in FENCED_CODE.find_iter(&current) {
            backtick_ranges.push((m.start(), m.end()));
        }
        let url_ranges: Vec<(usize, usize)> = URL_SPAN
            .find_iter(&current)
            .map(|m| (m.start(), m.end()))
            .collect();
        let email_ranges: Vec<(usize, usize)> = EMAIL_SPAN
            .find_iter(&current)
            .map(|m| (m.start(), m.end()))
            .collect();
        let tech_ranges: Vec<(usize, usize)> = technical_literal_matches(&current)
            .into_iter()
            .map(|(s, e, _)| (s, e))
            .collect();
        let vocab_ranges = collect_vocab_ranges_from_entries(&current, &vocab_entries);

        let target = VOCAL_FILLER.find_iter(&current).find_map(|m| {
            let (s, e) = (m.start(), m.end());
            let matched = &current[s..e];
            if matched.chars().all(|c| c.is_ascii_uppercase()) || keep_um && matched.eq_ignore_ascii_case("um") {
                return None;
            }
            if current[..s].ends_with('-')
                || current[e..].starts_with(['-', '\'', '’'])
            {
                return None;
            }
            if !has_whole_word_boundaries(&current, s, e)
                || is_inside_quotes_or_backticks(&current, s, e)
                || overlaps(&backtick_ranges, s, e)
                || overlaps(&url_ranges, s, e)
                || overlaps(&email_ranges, s, e)
                || overlaps(&tech_ranges, s, e)
                || overlaps(&vocab_ranges, s, e)
            {
                return None;
            }
            Some((s, e))
        });

        let Some((s, e)) = target else {
            break;
        };

        let filler_was_upper = current[s..e]
            .chars()
            .next()
            .is_some_and(char::is_uppercase);
        let before = &current[..s];
        let after = &current[e..];
        let before_trim = before.trim_end_matches([' ', '\t']);
        let after_trim = after.trim_start_matches([' ', '\t']);

        let mut next = String::with_capacity(current.len());

        if before_trim.is_empty() || before_trim.ends_with(['\n', '\r']) {
            next.push_str(before_trim);
            let rest = strip_after_filler_punct(after_trim);
            if filler_was_upper {
                next.push_str(&capitalize_leading_word(rest));
            } else {
                next.push_str(rest);
            }
        } else if before_trim.ends_with(['.', '!', '?']) {
            let is_pause_period = before_trim.ends_with('.')
                && !before_trim.ends_with("..")
                && !filler_was_upper
                && {
                    let period_idx = before_trim.len() - 1;
                    let in_tech = tech_ranges
                        .iter()
                        .any(|&(ts, te)| period_idx >= ts && period_idx <= te);
                    let word_before_dot: String = before_trim[..period_idx]
                        .chars()
                        .rev()
                        .take_while(|c| c.is_alphabetic())
                        .collect::<String>()
                        .chars()
                        .rev()
                        .collect();
                    let rest = strip_after_filler_punct(after_trim);
                    !in_tech
                        && !is_short_abbreviation(&word_before_dot)
                        && word_before_dot.chars().count() >= 2
                        && rest.chars().next().is_some_and(char::is_lowercase)
                };
            if is_pause_period {
                let without_period = before_trim[..before_trim.len() - 1].trim_end_matches([' ', '\t']);
                let rest = strip_after_filler_punct(after_trim);
                next.push_str(without_period);
                if !rest.is_empty() {
                    if !rest.starts_with(['\n', '\r', ')', ']', '"', '”']) {
                        next.push(' ');
                    }
                    next.push_str(rest);
                }
            } else {
                let rest = strip_after_filler_punct(after_trim);
                next.push_str(before_trim);
                if !rest.is_empty() {
                    if !rest.starts_with(['\n', '\r', ')', ']', '"', '”']) {
                        next.push(' ');
                    }
                    if filler_was_upper {
                        next.push_str(&capitalize_leading_word(rest));
                    } else {
                        next.push_str(rest);
                    }
                }
            }
        } else if before_trim.ends_with([',', ';']) {
            let sep_len = before_trim.chars().next_back().unwrap().len_utf8();
            let before_no_sep = before_trim[..before_trim.len() - sep_len].trim_end_matches([' ', '\t']);
            if after_trim.is_empty()
                || after_trim.starts_with(['.', '!', '?', ';', ':', ')', ']', '”', '\n', '\r'])
            {
                next.push_str(before_no_sep);
                next.push_str(after_trim);
            } else if let Some(after_comma) = after_trim.strip_prefix(',') {
                let rest = after_comma.trim_start_matches([' ', '\t']);
                next.push_str(before_no_sep);
                if !rest.is_empty() {
                    if !before_no_sep.is_empty()
                        && !rest.starts_with(['\n', '\r', '.', '!', '?', ';', ':', ')', ']', '”'])
                    {
                        next.push(' ');
                    }
                    next.push_str(rest);
                }
            } else {
                next.push_str(before_trim);
                if !after_trim.starts_with(['\n', '\r']) {
                    next.push(' ');
                }
                next.push_str(after_trim);
            }
        } else if before_trim.ends_with(['(', '[', '“']) {
            let rest = strip_after_filler_punct(after_trim);
            next.push_str(before_trim);
            next.push_str(rest);
        } else if let Some(after_comma) = after_trim.strip_prefix(',') {
            let rest = after_comma.trim_start_matches([' ', '\t']);
            next.push_str(before_trim);
            if !rest.is_empty() {
                if !rest.starts_with(['.', '!', '?', ';', ':', ')', ']', '”', '\n', '\r']) {
                    next.push(' ');
                }
                next.push_str(rest);
            }
        } else if after_trim.is_empty()
            || after_trim.starts_with(['.', '!', '?', ';', ':', ',', ')', ']', '”', '\n', '\r'])
        {
            next.push_str(before_trim);
            next.push_str(after_trim);
        } else {
            next.push_str(before_trim);
            next.push(' ');
            next.push_str(after_trim);
        }

        if next == current {
            break;
        }
        current = next;
        removed = removed.saturating_add(1);
    }

    if removed == 0 || !current.chars().any(char::is_alphanumeric) {
        return (text.to_owned(), 0);
    }
    (current, removed)
}

// Only compact a complete, explicitly labelled sequence. Do not guess
// unknown digits, letter sounds, missing separators or a numeric value.
static SPOKEN_ID: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i:\b(?:(?:invoice|ticket|reference|report|order)[ \t]+number|garage[ \t]+code)",
        r"(?:[ \t]+is)?[ \t]+)",
        r"(?:(?P<prefix>[A-Z]{2})[ \t]+(?P<dash>(?i:dash)[ \t]+)?)??",
        r"(?P<digits>(?i:(?:(?:zero|one|two|three|four|five|six|seven|eight|nine)[ \t]+){3,11}",
        r"(?:zero|one|two|three|four|five|six|seven|eight|nine)))\b",
    )).unwrap()
});

fn compact_spoken_ids(text: &str, vocabulary: &str) -> Option<String> {
    if text.len() > 16_384 || !SPOKEN_ID.is_match(text) {
        return None;
    }
    let protected = collect_protected_ranges(text);
    let saved = collect_vocab_ranges(text, vocabulary);
    let mut out = String::new();
    let mut cursor = 0;
    for caps in SPOKEN_ID.captures_iter(text) {
        let whole = caps.get(0).unwrap();
        let end = whole.end();
        let rest = &text[end..];
        if !(rest.trim().is_empty() || rest == "." || rest.starts_with(". ") || rest.starts_with(", but "))
            || is_protected_span(text, &protected, whole.start(), end)
            || range_overlaps_protected(&saved, whole.start(), end)
        {
            continue;
        }
        let digits = caps.name("digits").unwrap();
        let prefix = caps.name("prefix");
        if prefix.is_some_and(|p| matches!(p.as_str(), "OH" | "IS" | "IN" | "NO" | "OR" | "TO" | "AT" | "ON")) {
            continue;
        }
        out.push_str(&text[cursor..prefix.unwrap_or(digits).start()]);
        if let Some(code) = prefix {
            out.push_str(code.as_str());
            if caps.name("dash").is_some() {
                out.push('-');
            }
        }
        out.push_str(&parse_spoken_frac_digits(digits.as_str())?);
        cursor = end;
    }
    if cursor == 0 {
        return None;
    }
    out.push_str(&text[cursor..]);
    Some(out)
}

/// Runs deterministic spoken self-corrections, spoken commands, vocab post-pass, and explicit spoken-list formatting on `raw`.
pub(crate) fn prepare_dictation(raw: &str, vocabulary: &str) -> PreparedDictation {
    prepare_dictation_with_exclusions(raw, vocabulary, &[])
}

/// Same as [`prepare_dictation`], skipping any vocab entries whose trimmed lowercase form is in `excluded_lowercase_targets`.
pub(crate) fn prepare_dictation_with_exclusions(
    raw: &str,
    vocabulary: &str,
    excluded_lowercase_targets: &[String],
) -> PreparedDictation {
    prepare_dictation_for_delivery(raw, vocabulary, excluded_lowercase_targets, false)
}

// Restore the missing colon while resolving a spoken time correction.
// A bare "at 415" may be an address, price or identifier. Require an
// explicit previous clock and a complete replacement at the end.
fn corrected_clock(raw: &str) -> Option<String> {
    static CLOCK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?i)\bat (?:(?:[01]?[0-9]|2[0-3])[:.][0-5][0-9]|",
            r"(?:one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve) ",
            r"(?:ten|eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|twenty|thirty|forty|fifty))",
            r"[,.]? (?:actually,? )?make that (1[0-2]|[1-9])[:.]?([0-5][0-9])([.!]?)$",
        )).unwrap()
    });
    let caps = CLOCK.captures(raw)?;
    let start = caps.get(0)?.start();
    let before = raw[..start].rsplit(['.', '!', '?', '\n']).next()?;
    static SCHEDULE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?i)(?:^| )(?:meet(?: me| us)?(?: at the (?:[a-z]+ ){0,3}(?:entrance|gate|station|office|park|cafe))?",
            r"|(?:meeting|appointment|train|flight|class|event) (?:starts|begins|leaves|arrives|is scheduled)) $",
        )).unwrap()
    });
    if !SCHEDULE.is_match(before) {
        return None;
    }
    Some(format!("{}{}:{}{}", &raw[..start + 3], &caps[1], &caps[2], &caps[3]))
}

pub(crate) fn prepare_dictation_for_delivery(
    raw: &str,
    vocabulary: &str,
    excluded_lowercase_targets: &[String],
    resolve_restarted_schedules: bool,
) -> PreparedDictation {
    let vocab_protects_hesitation = !vocabulary.is_empty()
        && crate::storage::vocab_words(vocabulary)
            .iter()
            .any(|w| VOCAL_FILLER.is_match(w));
    let allow_hesitation = resolve_restarted_schedules && !vocab_protects_hesitation;
    let clock = if resolve_restarted_schedules && raw.len() <= 2_000_000 && raw.bytes().any(|b| b.is_ascii_digit()) {
        corrected_clock(raw)
    } else {
        None
    };
    let (after_self, self_count) = apply_self_corrections_counted_with_opts(
        clock.as_deref().unwrap_or(raw), resolve_restarted_schedules, allow_hesitation,
    );
    let self_count = self_count.saturating_add(u32::from(clock.is_some()));
    let self_corrected = self_count > 0;
    let (after_cmds, cmds_changed, discarded, cmd_count) = apply_spoken_commands(&after_self);
    if discarded {
        return PreparedDictation {
            corrected: String::new(),
            local_list: None,
            self_corrected,
            only_clock_correction: false,
            locally_edited: true,
            discarded: true,
            list_formatted: false,
            fixes: crate::storage::FixCounts {
                fillers: 0,
                corrections: self_count.saturating_add(cmd_count),
                dictionary: 0,
                snippets: 0,
            },
            vocabulary: vocabulary.to_owned(),
            keep_um: false,
            um_must_stay: false,
            er_must_stay: false,
        };
    }
    let ids = if resolve_restarted_schedules {
        compact_spoken_ids(&after_cmds, vocabulary)
    } else {
        None
    };
    let self_corrected = self_corrected || ids.is_some();
    let (after_nums, nums_changed) =
        normalize_spoken_numbers_and_currency(ids.as_deref().unwrap_or(&after_cmds));
    let (corrected, vocab_fixes) =
        apply_vocab_postpass_with_exclusions(&after_nums, vocabulary, excluded_lowercase_targets);
    let locally_edited = self_corrected || cmds_changed || nums_changed || vocab_fixes > 0;
    let local_list = spoken_list(&corrected, vocabulary);
    let list_formatted = local_list.is_some();
    let fixes = crate::storage::FixCounts {
        fillers: 0,
        corrections: self_count
            .saturating_add(cmd_count)
            .saturating_add(u32::from(ids.is_some()))
            .saturating_add(u32::from(nums_changed))
            .saturating_add(u32::from(list_formatted)),
        dictionary: vocab_fixes,
        snippets: 0,
    };
    PreparedDictation {
        only_clock_correction: clock.as_ref() == Some(&corrected) && self_count == 1 && vocab_fixes == 0,
        corrected,
        local_list,
        self_corrected,
        locally_edited,
        discarded: false,
        list_formatted,
        fixes,
        vocabulary: vocabulary.to_owned(),
        keep_um: false,
        um_must_stay: false,
        er_must_stay: false,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PivotStrength {
    /// Unambiguous multi-word correction cues (`actually make that`, `make that`, `no wait`, `wait no`).
    Explicit,
    /// Contextual cues (`sorry,`, `I mean`, `actually`) requiring stricter boundary and span verification.
    Contextual,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PivotKind {
    ActuallyMakeThat,
    MakeThat,
    NoWait,
    WaitNo,
    Sorry,
    IMean,
    Actually,
}

impl PivotKind {
    fn strength(self) -> PivotStrength {
        match self {
            Self::ActuallyMakeThat | Self::MakeThat | Self::NoWait | Self::WaitNo => {
                PivotStrength::Explicit
            }
            Self::Sorry | Self::IMean | Self::Actually => PivotStrength::Contextual,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct PivotMatch {
    kind: PivotKind,
    /// Start of the separator + pivot region (where target must end).
    sep_start: usize,
    /// End of the pivot phrase + any immediately following comma/whitespace.
    repl_start: usize,
    /// Whether a clause/sentence separator preceded the pivot.
    has_comma_sep: bool,
    /// Whether a sentence-ending period preceded the pivot.
    has_period_sep: bool,
}

#[derive(Clone, Copy, Debug)]
struct SpanToken<'a> {
    start: usize,
    end: usize,
    text: &'a str,
}

static SELF_CORRECTION_PIVOT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)",
        r"(?P<sep>(?:\s*[,;—]\s*|\s+--?\s+|\s*\.\s+|\s+))",
        r"(?:",
        r"(?P<amt>(?:actually(?:\s*,\s*|\s+)|sorry\s*,\s*|i\s+mean(?:\s*,\s*|\s+)|no\s*,?\s*wait(?:\s*,\s*|\s+)|wait\s*,?\s*no(?:\s*,\s*|\s+))make\s+that)\b|",
        r"(?P<mt>make\s+that)\b|",
        r"(?P<nw>no\s*,?\s*wait)\b|",
        r"(?P<wn>wait\s*,?\s*no)\b|",
        r"(?P<sr>sorry\s*,)|",
        r"(?P<im>i\s+mean)\b|",
        r"(?P<ac>actually)\b",
        r")",
        r"(?P<after_sep>\s*,?\s*)"
    ))
    .unwrap()
});

static SELF_CORRECTION_PIVOT_CLEANUP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)",
        r"(?:",
        r"(?P<sep_punct>\s*[,;—]\s*|\s+--?\s+|\s*\.\s+)",
        r"(?P<hes_punct>(?:(?-i:(?:[Uu]h+|[Uu]m+|[Ee]rm+|[Hh]mm+))\b(?:\s*[,;—]\s*|\s+--?\s+|\s*\.\s+|\s+)){1,2})?",
        r"|",
        r"(?P<sep_ws>\s+)",
        r"(?P<hes_ws>(?:(?-i:(?:uh+|um+|erm+|hmm+))\b(?:\s*[,;—]\s*|\s+--?\s+|\s*\.\s+|\s+)){1,2})?",
        r")",
        r"(?:",
        r"(?P<amt>(?:actually(?:\s*[,.]\s*|\s+)|sorry\s*[,.]\s*|i\s+mean(?:\s*[,.]\s*|\s+)|no\s*,?\s*wait(?:\s*[,.]\s*|\s+)|wait\s*,?\s*no(?:\s*[,.]\s*|\s+))make\s+that)\b|",
        r"(?P<mt>make\s+that)\b|",
        r"(?P<nw>no\s*,?\s*wait)\b|",
        r"(?P<wn>wait\s*,?\s*no)\b|",
        r"(?P<sr>sorry\s*[,.])|",
        r"(?P<im>i\s+mean)\b|",
        r"(?P<ac>actually)\b",
        r")",
        r"(?P<after_sep>\s*[,.]?\s*)",
        r"(?P<after_hes>(?:(?-i:(?:[Uu]h+|[Uu]m+|[Ee]rm+|[Hh]mm+))\b(?:\s*[,.]\s*|\s+)){1,2})?"
    ))
    .unwrap()
});

static FAST_PIVOT_HINT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:actually|make\s+that|wait|sorry|i\s+mean)\b").unwrap()
});

static TIME_COMPACT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:[01]?\d|2[0-3]):[0-5]\d(?:\s*(?:a\.?m\.?|p\.?m\.?))?$|^(?:1[0-2]|0?[1-9])(?:a\.?m\.?|p\.?m\.?)$")
        .unwrap()
});

static NUMBER_TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^[$£€¥]?\d+(?:[,._]\d+)*(?:%|st|nd|rd|th)?$").unwrap()
});

static DATE_NUMERIC: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\d{1,4}[/-]\d{1,2}(?:[/-]\d{1,4})?$").unwrap()
});

static TECHNICAL_TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:[^\s@]+@[^\s@]+\.[^\s@]+|https?://\S+|--[A-Za-z0-9][\w-]*|[A-Za-z0-9_-]+\.[A-Za-z0-9]{1,8}|[A-Za-z_]\w*_\w+)$")
        .unwrap()
});

fn tokenize_slice<'a>(text: &'a str, base_offset: usize) -> Vec<SpanToken<'a>> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && text[i..].chars().next().is_some_and(char::is_whitespace) {
            i += text[i..].chars().next().unwrap().len_utf8();
        }
        if i >= bytes.len() {
            break;
        }
        let chunk_start = i;
        while i < bytes.len() && !text[i..].chars().next().is_some_and(char::is_whitespace) {
            i += text[i..].chars().next().unwrap().len_utf8();
        }
        let mut s = chunk_start;
        let mut e = i;
        // Trim leading opening punctuation.
        while s < e {
            let ch = text[s..e].chars().next().unwrap();
            if matches!(ch, '(' | '[' | '{' | '"' | '“' | '‘' | '\'') {
                s += ch.len_utf8();
            } else {
                break;
            }
        }
        // Trim trailing punctuation (keep trailing '.' for a.m./p.m. or Dr./Mr./Ms./Mrs.).
        while s < e {
            let ch = text[s..e].chars().next_back().unwrap();
            if matches!(ch, ',' | ';' | ':' | '!' | '?' | ')' | ']' | '}' | '"' | '”' | '’' | '\'') {
                e -= ch.len_utf8();
            } else if ch == '.' {
                let candidate = &text[s..e];
                let keep_dot = candidate.eq_ignore_ascii_case("a.m.")
                    || candidate.eq_ignore_ascii_case("p.m.")
                    || candidate.eq_ignore_ascii_case("dr.")
                    || candidate.eq_ignore_ascii_case("mr.")
                    || candidate.eq_ignore_ascii_case("ms.")
                    || candidate.eq_ignore_ascii_case("mrs.");
                if keep_dot {
                    break;
                }
                e -= 1;
            } else {
                break;
            }
        }
        if s < e {
            out.push(SpanToken {
                start: base_offset + s,
                end: base_offset + e,
                text: &text[s..e],
            });
        }
    }
    out
}

fn is_meridiem(w: &str) -> bool {
    matches!(
        w.to_ascii_lowercase().as_str(),
        "am" | "pm" | "a.m." | "p.m." | "a.m" | "p.m" | "o'clock" | "o’clock"
    )
}

fn is_number_word(w: &str) -> bool {
    let lower = w.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "zero"
            | "one"
            | "two"
            | "three"
            | "four"
            | "five"
            | "six"
            | "seven"
            | "eight"
            | "nine"
            | "ten"
            | "eleven"
            | "twelve"
            | "thirteen"
            | "fourteen"
            | "fifteen"
            | "sixteen"
            | "seventeen"
            | "eighteen"
            | "nineteen"
            | "twenty"
            | "thirty"
            | "forty"
            | "fifty"
            | "sixty"
            | "seventy"
            | "eighty"
            | "ninety"
            | "hundred"
            | "thousand"
            | "million"
            | "billion"
            | "dozen"
            | "half"
            | "quarter"
            | "couple"
            | "first"
            | "second"
            | "third"
            | "fourth"
            | "fifth"
            | "sixth"
            | "seventh"
            | "eighth"
            | "ninth"
            | "tenth"
    )
}

fn is_number_like(w: &str) -> bool {
    NUMBER_TOKEN.is_match(w) || is_number_word(w)
}

fn is_hour_like(w: &str) -> bool {
    if let Ok(n) = w.parse::<u32>() {
        return (1..=12).contains(&n);
    }
    matches!(
        w.to_ascii_lowercase().as_str(),
        "one"
            | "two"
            | "three"
            | "four"
            | "five"
            | "six"
            | "seven"
            | "eight"
            | "nine"
            | "ten"
            | "eleven"
            | "twelve"
    )
}

fn is_day_word(w: &str) -> bool {
    matches!(
        w.to_ascii_lowercase().as_str(),
        "monday"
            | "tuesday"
            | "wednesday"
            | "thursday"
            | "friday"
            | "saturday"
            | "sunday"
            | "mon"
            | "tue"
            | "tues"
            | "wed"
            | "thu"
            | "thur"
            | "thurs"
            | "fri"
            | "sat"
            | "sun"
            | "today"
            | "tomorrow"
            | "yesterday"
            | "tonight"
    )
}

fn is_part_of_day(w: &str) -> bool {
    matches!(
        w.to_ascii_lowercase().as_str(),
        "morning" | "afternoon" | "evening" | "night"
    )
}

fn is_day_with_part_base(w: &str) -> bool {
    is_day_word(w) && !w.eq_ignore_ascii_case("tonight")
}

fn is_month_word(w: &str) -> bool {
    matches!(
        w.to_ascii_lowercase().as_str(),
        "january"
            | "february"
            | "march"
            | "april"
            | "may"
            | "june"
            | "july"
            | "august"
            | "september"
            | "october"
            | "november"
            | "december"
            | "jan"
            | "feb"
            | "mar"
            | "apr"
            | "jun"
            | "jul"
            | "aug"
            | "sep"
            | "sept"
            | "oct"
            | "nov"
            | "dec"
    )
}

fn is_time_modifier(w: &str) -> bool {
    matches!(w.to_ascii_lowercase().as_str(), "this" | "next" | "last")
}

fn is_anchor_word(w: &str) -> bool {
    matches!(
        w.to_ascii_lowercase().as_str(),
        "at" | "on"
            | "in"
            | "to"
            | "for"
            | "from"
            | "with"
            | "by"
            | "of"
            | "into"
            | "about"
            | "over"
            | "under"
            | "after"
            | "before"
            | "between"
            | "through"
            | "the"
            | "a"
            | "an"
            | "my"
            | "your"
            | "our"
            | "his"
            | "her"
            | "their"
            | "this"
            | "that"
            | "these"
            | "those"
    )
}

fn is_non_content_word(w: &str) -> bool {
    let lower = w.to_ascii_lowercase().replace('’', "'");
    matches!(
        lower.as_str(),
        "i" | "i'm"
            | "i'll"
            | "i've"
            | "i'd"
            | "we"
            | "we're"
            | "we'll"
            | "we've"
            | "we'd"
            | "you"
            | "you're"
            | "you'll"
            | "you've"
            | "you'd"
            | "he"
            | "he's"
            | "she"
            | "she's"
            | "it"
            | "it's"
            | "they"
            | "they're"
            | "that"
            | "that's"
            | "this"
            | "these"
            | "those"
            | "there"
            | "there's"
            | "here"
            | "here's"
            | "the"
            | "a"
            | "an"
            | "and"
            | "or"
            | "but"
            | "so"
            | "if"
            | "when"
            | "while"
            | "because"
            | "though"
            | "although"
            | "however"
            | "then"
            | "than"
            | "as"
            | "at"
            | "on"
            | "in"
            | "to"
            | "for"
            | "from"
            | "with"
            | "by"
            | "of"
            | "about"
            | "into"
            | "is"
            | "are"
            | "was"
            | "were"
            | "be"
            | "been"
            | "being"
            | "am"
            | "have"
            | "has"
            | "had"
            | "do"
            | "does"
            | "did"
            | "don't"
            | "doesn't"
            | "didn't"
            | "can"
            | "can't"
            | "cannot"
            | "could"
            | "will"
            | "won't"
            | "would"
            | "should"
            | "may"
            | "might"
            | "must"
            | "let's"
            | "just"
            | "only"
            | "any"
            | "also"
            | "too"
            | "very"
            | "really"
            | "actually"
            | "basically"
            | "literally"
            | "honestly"
            | "seriously"
            | "obviously"
            | "probably"
            | "maybe"
            | "perhaps"
            | "anyway"
            | "well"
            | "okay"
            | "ok"
            | "sure"
            | "please"
            | "thanks"
            | "thank"
            | "sorry"
            | "wait"
            | "mean"
            | "know"
            | "think"
            | "said"
            | "say"
            | "says"
            | "told"
            | "tell"
            | "asked"
            | "ask"
            | "right"
            | "yes"
            | "yeah"
            | "oh"
            | "no"
            | "not"
            | "never"
            | "fine"
            | "good"
            | "great"
            | "what"
            | "who"
            | "where"
            | "why"
            | "how"
            | "which"
            | "my"
            | "your"
            | "our"
            | "his"
            | "her"
            | "their"
            | "me"
            | "us"
            | "him"
            | "them"
    )
}

fn is_proper_name_token(w: &str) -> bool {
    let Some(first) = w.chars().next() else {
        return false;
    };
    if !first.is_uppercase() {
        return false;
    }
    if is_non_content_word(w) || is_day_word(w) || is_month_word(w) || is_meridiem(w) {
        return false;
    }
    // Require at least two letters or a title like "Dr." so lone "A"/"I" don't qualify.
    w.chars().filter(|c| c.is_alphabetic()).count() >= 2
}

fn is_proper_name_span(tokens: &[SpanToken<'_>]) -> bool {
    (1..=3).contains(&tokens.len()) && tokens.iter().all(|t| is_proper_name_token(t.text))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SpanKind {
    Time,
    Day,
    MonthOrDate,
    Number,
    Technical,
    ProperName,
}

fn classify_span(tokens: &[SpanToken<'_>]) -> Option<SpanKind> {
    match tokens.len() {
        1 => {
            let t = tokens[0].text;
            let lower = t.to_ascii_lowercase();
            if TIME_COMPACT.is_match(t) || matches!(lower.as_str(), "noon" | "midnight") {
                return Some(SpanKind::Time);
            }
            if is_day_word(t) {
                return Some(SpanKind::Day);
            }
            if is_month_word(t) || DATE_NUMERIC.is_match(t) {
                return Some(SpanKind::MonthOrDate);
            }
            if is_number_like(t) {
                return Some(SpanKind::Number);
            }
            if TECHNICAL_TOKEN.is_match(t) {
                return Some(SpanKind::Technical);
            }
            if is_proper_name_token(t) {
                return Some(SpanKind::ProperName);
            }
            None
        }
        2 => {
            let (a, b) = (tokens[0].text, tokens[1].text);
            if (is_hour_like(a) || TIME_COMPACT.is_match(a)) && is_meridiem(b) {
                return Some(SpanKind::Time);
            }
            if (is_time_modifier(a) && is_day_word(b))
                || (is_day_with_part_base(a) && is_part_of_day(b))
            {
                return Some(SpanKind::Day);
            }
            if (is_month_word(a) && is_number_like(b))
                || (is_time_modifier(a) && is_month_word(b))
            {
                return Some(SpanKind::MonthOrDate);
            }
            if is_number_word(a) && is_number_word(b) {
                return Some(SpanKind::Number);
            }
            if is_proper_name_span(tokens) {
                return Some(SpanKind::ProperName);
            }
            None
        }
        3 => {
            let (a, b, c) = (tokens[0].text, tokens[1].text, tokens[2].text);
            if matches!(a.to_ascii_lowercase().as_str(), "half" | "quarter")
                && matches!(b.to_ascii_lowercase().as_str(), "past" | "to" | "after")
                && is_hour_like(c)
            {
                return Some(SpanKind::Time);
            }
            if is_time_modifier(a) && is_day_with_part_base(b) && is_part_of_day(c) {
                return Some(SpanKind::Day);
            }
            if is_number_like(a) && b.eq_ignore_ascii_case("of") && is_month_word(c) {
                return Some(SpanKind::MonthOrDate);
            }
            if is_proper_name_span(tokens) {
                return Some(SpanKind::ProperName);
            }
            None
        }
        _ => None,
    }
}

fn is_contrast_pair(a: &str, b: &str) -> bool {
    let a = a.to_ascii_lowercase();
    let b = b.to_ascii_lowercase();
    if a == b {
        return false;
    }
    const PAIRS: &[(&str, &str)] = &[
        ("left", "right"),
        ("up", "down"),
        ("top", "bottom"),
        ("north", "south"),
        ("east", "west"),
        ("before", "after"),
        ("start", "end"),
        ("open", "close"),
        ("on", "off"),
        ("in", "out"),
        ("yes", "no"),
        ("true", "false"),
        ("more", "less"),
        ("bigger", "smaller"),
        ("earlier", "later"),
        ("higher", "lower"),
        ("faster", "slower"),
        ("plus", "minus"),
        ("add", "remove"),
        ("enable", "disable"),
        ("dark", "light"),
        ("black", "white"),
        ("morning", "afternoon"),
        ("morning", "evening"),
        ("afternoon", "evening"),
        ("am", "pm"),
    ];
    if PAIRS
        .iter()
        .any(|&(x, y)| (a == x && b == y) || (a == y && b == x))
    {
        return true;
    }
    const COLORS: &[&str] = &[
        "red", "blue", "green", "yellow", "orange", "purple", "pink", "black", "white", "gray",
        "grey", "brown",
    ];
    COLORS.contains(&a.as_str()) && COLORS.contains(&b.as_str())
}

fn same_head_noun(a: &str, b: &str) -> bool {
    let a = a.to_ascii_lowercase();
    let b = b.to_ascii_lowercase();
    if a == b {
        return true;
    }
    let singular_plural = |short: &str, long: &str| {
        long.strip_prefix(short)
            .is_some_and(|suffix| matches!(suffix, "s" | "es"))
    };
    (a.len() >= 2 && singular_plural(&a, &b)) || (b.len() >= 2 && singular_plural(&b, &a))
}

fn is_valid_modifier_token(w: &str) -> bool {
    is_number_like(w) || is_proper_name_token(w) || !is_non_content_word(w)
}

fn spans_match(
    target: &[SpanToken<'_>],
    repl: &[SpanToken<'_>],
    pivot: PivotMatch,
    before_total_tokens: usize,
    repl_is_full_clause: bool,
) -> bool {
    if target.is_empty() || repl.is_empty() {
        return false;
    }
    // Reject if the target starts at sentence position 0 and is a generic non-content sentence starter.
    let target_at_sentence_start = target.len() == before_total_tokens;
    if target_at_sentence_start && is_non_content_word(target[0].text) {
        return false;
    }

    // 1. Direct typed value match (Time, Day, MonthOrDate, Number, Technical, ProperName).
    if let (Some(tk), Some(rk)) = (classify_span(target), classify_span(repl)) {
        if tk == rk {
            // ProperName without a separator is too risky unless explicit pivot.
            if tk == SpanKind::ProperName
                && !pivot.has_comma_sep
                && !pivot.has_period_sep
                && pivot.kind.strength() != PivotStrength::Explicit
            {
                return false;
            }
            // Never treat a sentence-initial capitalized verb/word as part of a ProperName target
            // (e.g. in "Call Alex, I mean Jordan Lee", "Call" is the verb, not part of "Alex").
            if tk == SpanKind::ProperName && target_at_sentence_start {
                if target.len() >= 2 || !repl_is_full_clause {
                    return false;
                }
            }
            return true;
        }
    }

    // 2. Shared leading anchor (e.g. "at 4 PM" <-> "at 3 PM", "to Alex" <-> "to Jordan", "the red car" <-> "the blue car").
    if target.len() >= 2
        && repl.len() >= 2
        && is_anchor_word(target[0].text)
        && target[0].text.eq_ignore_ascii_case(repl[0].text)
    {
        let inner_target = &target[1..];
        let inner_repl = &repl[1..];
        if spans_match(
            inner_target,
            inner_repl,
            pivot,
            before_total_tokens.saturating_sub(1),
            repl_is_full_clause,
        ) {
            return true;
        }
        // Allow short single-word content replacement inside identical anchor ("in the kitchen" <-> "in the garage").
        if (pivot.has_comma_sep || pivot.kind.strength() == PivotStrength::Explicit)
            && inner_target.len() == 1
            && inner_repl.len() == 1
            && !is_non_content_word(inner_target[0].text)
            && !is_non_content_word(inner_repl[0].text)
        {
            return true;
        }
    }

    // 3. Shared trailing head word(s) with compatible leading modifier(s):
    //    e.g. "5 boxes" <-> "8 boxes", "1 box" <-> "3 boxes", "red apples" <-> "green apples".
    if target.len() >= 2
        && repl.len() >= 2
        && (pivot.has_comma_sep || pivot.has_period_sep || pivot.kind.strength() == PivotStrength::Explicit)
    {
        let mut shared = 0usize;
        while shared < target.len() - 1 && shared < repl.len() - 1 {
            let tw = target[target.len() - 1 - shared].text;
            let rw = repl[repl.len() - 1 - shared].text;
            let eq = if shared == 0 {
                same_head_noun(tw, rw) && !is_non_content_word(tw)
            } else {
                tw.eq_ignore_ascii_case(rw)
            };
            if eq {
                shared += 1;
            } else {
                break;
            }
        }
        if shared > 0 {
            let t_mod = &target[..target.len() - shared];
            let r_mod = &repl[..repl.len() - shared];
            let t_is_num = classify_span(t_mod) == Some(SpanKind::Number);
            let r_is_num = classify_span(r_mod) == Some(SpanKind::Number);
            let same_number_kind = t_is_num && r_is_num;
            let same_len_modifiers = t_mod.len() == r_mod.len()
                && t_mod.len() <= 2
                && t_mod
                    .iter()
                    .map(|t| is_number_like(t.text))
                    .eq(r_mod.iter().map(|t| is_number_like(t.text)))
                && t_mod.iter().all(|t| is_valid_modifier_token(t.text))
                && r_mod.iter().all(|t| is_valid_modifier_token(t.text));
            // Do not swallow an unrelated sentence-initial verb when modifiers differ in length.
            if same_number_kind || (same_len_modifiers && (!target_at_sentence_start || t_mod.len() == 1)) {
                return true;
            }
        }
    }

    // 4. Explicit contrast/antonym pair ("left" <-> "right", "red" <-> "blue", etc.).
    if target.len() == 1
        && repl.len() == 1
        && (pivot.has_comma_sep || pivot.kind.strength() == PivotStrength::Explicit)
        && is_contrast_pair(target[0].text, repl[0].text)
    {
        return true;
    }

    // 5. Explicit-pivot single content-word replacement when the replacement is the entire clause:
    //    e.g. "Pick up apples, sorry, oranges." or "Buy coffee, no wait tea."
    //    Require a comma separator and reject "make that <idiom>" complements (clear/official/happen/work)
    //    as well as typed-entity <-> untyped-word mismatches (e.g. "Tuesday, sorry, make that official").
    let is_make_that_pivot = matches!(pivot.kind, PivotKind::MakeThat | PivotKind::ActuallyMakeThat);
    let rule5_sep_ok = if is_make_that_pivot {
        pivot.has_comma_sep
    } else {
        pivot.has_comma_sep || pivot.has_period_sep
    };
    let is_make_that_idiom = is_make_that_pivot
        && matches!(
            repl[0].text.to_ascii_lowercase().as_str(),
            "clear"
                | "official"
                | "public"
                | "known"
                | "plain"
                | "simple"
                | "easy"
                | "fast"
                | "quick"
                | "short"
                | "happen"
                | "work"
                | "count"
                | "possible"
                | "impossible"
                | "worse"
                | "better"
                | "true"
                | "real"
                | "right"
                | "sure"
                | "certain"
                | "explicit"
                | "obvious"
                | "optional"
                | "mandatory"
                | "required"
                | "permanent"
                | "temporary"
        );
    if target.len() == 1
        && repl.len() == 1
        && repl_is_full_clause
        && (pivot.kind.strength() == PivotStrength::Explicit || pivot.kind == PivotKind::Sorry)
        && rule5_sep_ok
        && !is_make_that_idiom
        && classify_span(target).is_none()
        && classify_span(repl).is_none()
        && !target[0].text.eq_ignore_ascii_case(repl[0].text)
        && !is_non_content_word(target[0].text)
        && !is_non_content_word(repl[0].text)
    {
        return true;
    }

    false
}

fn is_cardinal_quantity_span(tokens: &[SpanToken<'_>]) -> bool {
    if classify_span(tokens) != Some(SpanKind::Number) {
        return false;
    }
    !tokens.iter().any(|t| {
        matches!(
            t.text.to_ascii_lowercase().as_str(),
            "dozen" | "couple" | "half" | "quarter" | "first" | "second" | "third" | "fourth"
                | "fifth" | "sixth" | "seventh" | "eighth" | "ninth" | "tenth"
        )
    })
}

fn is_preserved_noun_modifier(w: &str) -> bool {
    let lower = w.to_ascii_lowercase();
    let looks_plural_noun_or_3sg = lower.ends_with('s')
        && !matches!(
            lower.as_str(),
            s if s.ends_with("less")
                || s.ends_with("ous")
                || s.ends_with("ss")
                || s.ends_with("us")
                || s.ends_with("is")
        );
    let is_common_subject_or_verb = matches!(
        lower.as_str(),
        "people"
            | "men"
            | "women"
            | "children"
            | "folks"
            | "staff"
            | "need"
            | "needed"
            | "want"
            | "wanted"
            | "bought"
            | "reported"
            | "ordered"
            | "requested"
            | "received"
            | "delivered"
            | "shipped"
            | "sent"
            | "made"
            | "took"
            | "gave"
            | "got"
            | "kept"
            | "found"
            | "built"
            | "used"
            | "keep"
            | "take"
            | "give"
            | "get"
            | "make"
            | "find"
            | "receive"
            | "deliver"
            | "ship"
    );
    !is_non_content_word(w)
        && !is_number_like(w)
        && !is_day_word(w)
        && !is_month_word(w)
        && !is_meridiem(w)
        && !is_part_of_day(w)
        && !is_imperative_starter_verb(w)
        && !looks_plural_noun_or_3sg
        && !is_common_subject_or_verb
        && w.chars().filter(|c| c.is_alphabetic()).count() >= 2
        && w.chars().all(|c| c.is_alphabetic() || c == '-')
}

fn match_span_replacement(
    text: &str,
    sent_start: usize,
    before_tokens: &[SpanToken<'_>],
    target: &[SpanToken<'_>],
    repl: &[SpanToken<'_>],
    pivot: PivotMatch,
    repl_is_full_clause: bool,
) -> Option<String> {
    if spans_match(target, repl, pivot, before_tokens.len(), repl_is_full_clause) {
        return Some(text[repl[0].start..repl.last().unwrap().end].to_owned());
    }

    // Quantity-only update on an adjective-modified object noun phrase:
    // e.g. "Order twelve wireless headsets, actually make that sixteen headsets" ->
    //      "Order sixteen wireless headsets" (keeps descriptive spec + adopts repl's plural/singular noun).
    // Never fire on sentence-initial Subject+Verb+Object clauses (target_start_idx == 0)
    // or unit nouns preceded by "a"/"an" (e.g. "a hundred wireless headsets").
    let target_start_idx = before_tokens.len().saturating_sub(target.len());
    if target_start_idx == 0
        || !(pivot.has_comma_sep || pivot.has_period_sep || pivot.kind.strength() == PivotStrength::Explicit)
        || target.len() < 3
        || repl.len() < 2
        || has_local_clause_negation(text, sent_start, target[0].start)
    {
        return None;
    }
    let prev_is_indef_article = matches!(
        before_tokens[target_start_idx - 1].text.to_ascii_lowercase().as_str(),
        "a" | "an"
    );
    if prev_is_indef_article {
        return None;
    }
    let target_slice = &text[target[0].start..target.last().unwrap().end];
    let repl_slice = &text[repl[0].start..repl.last().unwrap().end];
    if target_slice.contains([',', ';', ':', '.', '!', '?', '—', '\r', '\n'])
        || repl_slice.contains([',', ';', ':', '.', '!', '?', '—', '\r', '\n'])
        || contains_quote_or_bracket(target_slice)
        || contains_quote_or_bracket(repl_slice)
    {
        return None;
    }

    let mut shared = 0usize;
    while shared < target.len() - 2 && shared < repl.len() - 1 {
        let tw = target[target.len() - 1 - shared].text;
        let rw = repl[repl.len() - 1 - shared].text;
        let eq = if shared == 0 {
            same_head_noun(tw, rw) && !is_non_content_word(tw)
        } else {
            tw.eq_ignore_ascii_case(rw)
        };
        if eq {
            shared += 1;
        } else {
            break;
        }
    }
    if shared == 0 {
        return None;
    }

    let r_num = &repl[..repl.len() - shared];
    if !is_cardinal_quantity_span(r_num) {
        return None;
    }
    let t_prefix = &target[..target.len() - shared];
    for num_len in 1..=2.min(t_prefix.len().saturating_sub(1)) {
        let t_num = &t_prefix[..num_len];
        let t_adj = &t_prefix[num_len..];
        if is_cardinal_quantity_span(t_num)
            && (1..=2).contains(&t_adj.len())
            && t_adj.iter().all(|t| is_preserved_noun_modifier(t.text))
        {
            let new_num = &text[r_num[0].start..r_num.last().unwrap().end];
            let kept_adj = &text[t_adj[0].start..t_adj.last().unwrap().end];
            let new_head = &text[repl[repl.len() - shared].start..repl.last().unwrap().end];
            return Some(format!("{new_num} {kept_adj} {new_head}"));
        }
    }
    None
}

fn find_sentence_start(text: &str, before_pos: usize) -> usize {
    let slice = &text[..before_pos];
    let mut last_boundary = 0usize;
    let bytes = slice.as_bytes();
    for (idx, ch) in slice.char_indices() {
        if matches!(ch, '\n' | '!' | '?') {
            last_boundary = idx + ch.len_utf8();
        } else if ch == '.' {
            // Only treat '.' as a sentence boundary if followed by whitespace (not in "4.5", "a.m.", "foo.rs", "Dr.").
            let next_is_ws = bytes
                .get(idx + 1)
                .is_some_and(|b| b.is_ascii_whitespace());
            if next_is_ws {
                let before_dot = slice[..idx].rsplit(|c: char| c.is_whitespace()).next().unwrap_or("");
                let before_lower = before_dot.to_ascii_lowercase();
                let next_word = slice[idx + 1..]
                    .trim_start()
                    .split(|c: char| !c.is_alphanumeric())
                    .next()
                    .unwrap_or("");
                let keep_meridiem_in_sentence = !next_word.is_empty()
                    && (next_word.chars().next().is_some_and(|c| !c.is_uppercase())
                        || is_day_word(next_word)
                        || is_month_word(next_word));
                let is_abbrev = matches!(before_lower.as_str(), "dr" | "mr" | "ms" | "mrs")
                    || (matches!(before_lower.as_str(), "a.m" | "p.m") && keep_meridiem_in_sentence);
                if !is_abbrev {
                    last_boundary = idx + 1;
                }
            }
        }
    }
    last_boundary
}

fn find_after_clause_end(text: &str, from: usize) -> usize {
    find_after_clause_end_opts(text, from, false)
}

fn find_after_clause_end_opts(text: &str, from: usize, allow_hesitation: bool) -> usize {
    let slice = &text[from..];
    let mut end = slice.len();

    // Stop at any clause/sentence terminator or newline.
    for (idx, ch) in slice.char_indices() {
        if matches!(ch, ',' | ';' | '!' | '?' | '\n' | '—') {
            end = idx;
            break;
        }
        if ch == '.' {
            let next_byte = slice.as_bytes().get(idx + 1).copied();
            let at_end_or_ws = next_byte.is_none_or(|b| b.is_ascii_whitespace());
            if at_end_or_ws {
                let word = slice[..idx]
                    .rsplit(|c: char| c.is_whitespace())
                    .next()
                    .unwrap_or("");
                let word_lower = word.to_ascii_lowercase();
                let next_word = slice[idx + 1..]
                    .trim_start()
                    .split(|c: char| !c.is_alphanumeric())
                    .next()
                    .unwrap_or("");
                let keep_meridiem_in_clause = !next_word.is_empty()
                    && (next_word.chars().next().is_some_and(|c| !c.is_uppercase())
                        || is_day_word(next_word)
                        || is_month_word(next_word));
                let is_abbrev = matches!(word_lower.as_str(), "dr" | "mr" | "ms" | "mrs")
                    || (matches!(word_lower.as_str(), "a.m" | "p.m") && keep_meridiem_in_clause);
                if !is_abbrev {
                    end = idx;
                    break;
                }
            }
        }
    }

    // Also stop before a subsequent self-correction pivot in the same clause.
    let pivot_re = if allow_hesitation {
        &*SELF_CORRECTION_PIVOT_CLEANUP
    } else {
        &*SELF_CORRECTION_PIVOT
    };
    if let Some(next_pivot) = pivot_re.find(&slice[..end]) {
        end = next_pivot.start();
    }

    from + end
}

fn starts_with_correction_lead_in(slice: &str) -> bool {
    let clause_end = find_after_clause_end(slice, 0);
    let tokens = tokenize_slice(&slice[..clause_end], 0);
    strip_correction_lead_in(&tokens, true).is_some()
}

fn starts_with_non_name_typed_replacement(slice: &str) -> bool {
    let clause_end = find_after_clause_end(slice, 0);
    let tokens = tokenize_slice(&slice[..clause_end], 0);
    if tokens.is_empty() {
        return false;
    }
    for k in 1..=tokens.len().min(7) {
        if k < tokens.len() && !is_continuation_starter(tokens[k].text) {
            continue;
        }
        let prefix = &tokens[..k];
        if classify_schedule_span(prefix).is_some()
            || is_time_span(prefix, true)
            || matches!(
                classify_span(prefix),
                Some(
                    SpanKind::Time
                        | SpanKind::Day
                        | SpanKind::MonthOrDate
                        | SpanKind::Number
                        | SpanKind::Technical
                )
            )
        {
            return true;
        }
    }
    false
}

fn lowercase_mid_sentence_starter(target_in_text: &str, replacement: &mut String) {
    if !target_in_text.chars().next().is_some_and(char::is_lowercase) {
        return;
    }
    let first_word = replacement
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim_matches(|c: char| !c.is_alphabetic());
    if first_word.is_empty() {
        return;
    }
    let lower = first_word.to_ascii_lowercase();
    let should_lower = is_anchor_word(&lower)
        || is_number_word(&lower)
        || matches!(
            lower.as_str(),
            "today" | "tomorrow" | "yesterday" | "tonight" | "noon" | "midnight"
        );
    if should_lower && replacement.chars().next().is_some_and(char::is_uppercase) {
        let mut chars = replacement.chars();
        if let Some(first) = chars.next() {
            *replacement = format!("{}{}", first.to_lowercase(), chars.as_str());
        }
    }
}

fn pivot_from_capture(text: &str, caps: &regex::Captures<'_>) -> Option<PivotMatch> {
    let sep = caps
        .name("sep")
        .or_else(|| caps.name("sep_punct"))
        .or_else(|| caps.name("sep_ws"))?;
    let sep_str = sep.as_str();
    let hes_str = caps
        .name("hes_punct")
        .or_else(|| caps.name("hes_ws"))
        .map_or("", |m| m.as_str());
    let has_period_sep = sep_str.contains('.') || hes_str.contains('.');
    let has_comma_sep = !has_period_sep
        && (sep_str.contains([',', ';', '—'])
            || sep_str.contains('-')
            || hes_str.contains([',', ';', '—'])
            || hes_str.contains('-'));
    let (kind, pivot_m) = if let Some(m) = caps.name("amt") {
        (PivotKind::ActuallyMakeThat, m)
    } else if let Some(m) = caps.name("mt") {
        (PivotKind::MakeThat, m)
    } else if let Some(m) = caps.name("nw") {
        (PivotKind::NoWait, m)
    } else if let Some(m) = caps.name("wn") {
        (PivotKind::WaitNo, m)
    } else if let Some(m) = caps.name("sr") {
        (PivotKind::Sorry, m)
    } else if let Some(m) = caps.name("im") {
        (PivotKind::IMean, m)
    } else if let Some(m) = caps.name("ac") {
        (PivotKind::Actually, m)
    } else {
        return None;
    };

    let full = caps.get(0)?;
    let repl_start = full.end();

    let pivot_lower = pivot_m.as_str().to_ascii_lowercase();

    // Guard 1: "make that" without a separator can be normal grammar ("5 boxes make that heavy").
    if kind == PivotKind::MakeThat && !has_comma_sep && !has_period_sep {
        return None;
    }

    // Guard 2: exclude apologies. A missing separator before "sorry,"
    // is handled below only for a complete repeated recipient command.
    if kind == PivotKind::Sorry || pivot_lower.starts_with("sorry") {
        let prev_word = text[..sep.start()]
            .rsplit(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’')
            .find(|w| !w.is_empty())
            .unwrap_or("")
            .to_ascii_lowercase()
            .replace('’', "'");
        if matches!(
            prev_word.as_str(),
            "i'm"
                | "im"
                | "am"
                | "is"
                | "are"
                | "was"
                | "were"
                | "be"
                | "feel"
                | "felt"
                | "so"
                | "very"
                | "really"
                | "truly"
                | "deeply"
                | "we're"
                | "you're"
        ) {
            return None;
        }
    }

    // Guard 3: "I mean" (including "I mean, make that") requires a separator (not "what I mean" or "I mean well").
    if kind == PivotKind::IMean || pivot_lower.starts_with("i ") || pivot_lower.starts_with("i\t") {
        if !has_comma_sep && !has_period_sep {
            return None;
        }
        let prev_word = text[..sep.start()]
            .rsplit(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’')
            .find(|w| !w.is_empty())
            .unwrap_or("")
            .to_ascii_lowercase();
        if matches!(prev_word.as_str(), "what" | "you" | "do" | "does" | "did") {
            return None;
        }
    }

    // Guard 4: "no wait" must not be the verb "wait for/until/here/a second".
    if kind == PivotKind::NoWait {
        let after_sep = caps.name("after_sep").map_or("", |m| m.as_str());
        if !after_sep.contains(',') {
            let next_word = text[repl_start..]
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_matches(|c: char| !c.is_alphanumeric())
                .to_ascii_lowercase();
            if matches!(next_word.as_str(), "for" | "until" | "here" | "there" | "up") {
                return None;
            }
        }
    }

    // Guard 5: "wait no" must not match idioms like "wait, no problem / no one / no worries".
    if kind == PivotKind::WaitNo {
        let after_sep = caps.name("after_sep").map_or("", |m| m.as_str());
        if !after_sep.contains(',') {
            let next_word = text[repl_start..]
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_matches(|c: char| !c.is_alphanumeric())
                .to_ascii_lowercase();
            if matches!(
                next_word.as_str(),
                "problem"
                    | "worries"
                    | "rush"
                    | "hurry"
                    | "need"
                    | "one"
                    | "way"
                    | "thanks"
                    | "idea"
                    | "chance"
                    | "doubt"
                    | "longer"
                    | "more"
                    | "matter"
            ) {
                return None;
            }
        }
    }

    // Guard 5b: When STT puts a period right after a contextual pivot (`actually.`, `I mean.`, `sorry.`),
    // require strict structural proof that the period was an STT pause rather than a real sentence boundary:
    // - `sorry.` must be followed by an explicit correction lead-in or repeated imperative (`call`/`email`/`text`).
    // - `actually.` / `I mean.` must NOT be a bare sentence-final `, actually.` (require either a hesitation filler
    //   around the pivot or a genuine preceding sentence period where the pivot itself starts uppercase, excluding
    //   `3 p.m. actually.`), AND must be followed by an explicit correction lead-in (`That's ...`, `It's ...`,
    //   `Make it ...`) or a non-ProperName typed schedule/time/day/date/number (never guessing a single capitalized
    //   word after `.` like `Cancelled.` / `Best` / `Wild.` as a ProperName).
    let after_sep_str = caps.name("after_sep").map_or("", |m| m.as_str());
    let after_hes_str = caps.name("after_hes").map_or("", |m| m.as_str());
    let pivot_has_trailing_period = pivot_m.as_str().ends_with('.')
        || after_sep_str.contains('.')
        || after_hes_str.contains('.');
    if pivot_has_trailing_period && kind.strength() == PivotStrength::Contextual {
        let tail = &text[repl_start..];
        let has_lead_in = starts_with_correction_lead_in(tail);
        match kind {
            PivotKind::Sorry => {
                let repeated_imperative = tail
                    .split_whitespace()
                    .next()
                    .map(|w| w.trim_matches(|c: char| !c.is_alphabetic()).to_ascii_lowercase())
                    .is_some_and(|w| matches!(w.as_str(), "call" | "email" | "text"));
                if !has_lead_in && !repeated_imperative {
                    return None;
                }
            }
            PivotKind::Actually | PivotKind::IMean => {
                let has_hesitation = !hes_str.is_empty() || !after_hes_str.is_empty();
                let pivot_starts_upper = pivot_m
                    .as_str()
                    .chars()
                    .next()
                    .is_some_and(char::is_uppercase);
                let isolated_after_period = has_period_sep && pivot_starts_upper;
                if !has_hesitation && !isolated_after_period {
                    return None;
                }
                if !has_lead_in && !starts_with_non_name_typed_replacement(tail) {
                    return None;
                }
            }
            _ => {}
        }
    }

    // Guard 6: Skip pivots inside quotes, inline code backticks, or spanning quotes/brackets.
    if contains_quote_or_bracket(&text[sep.start()..full.end()]) {
        return None;
    }
    let prefix = &text[..pivot_m.start()];
    if prefix.chars().filter(|&c| c == '`').count() % 2 == 1
        || prefix.chars().filter(|&c| c == '"').count() % 2 == 1
    {
        return None;
    }

    Some(PivotMatch {
        kind,
        sep_start: sep.start(),
        repl_start,
        has_comma_sep,
        has_period_sep,
    })
}

fn is_continuation_starter(w: &str) -> bool {
    matches!(
        w.to_ascii_lowercase().as_str(),
        "at" | "on"
            | "in"
            | "by"
            | "before"
            | "after"
            | "until"
            | "to"
            | "for"
            | "from"
            | "with"
            | "around"
            | "about"
            | "near"
            | "through"
            | "during"
            | "today"
            | "tomorrow"
            | "tonight"
            | "now"
            | "soon"
            | "early"
            | "late"
            | "please"
            | "instead"
            | "right"
            | "and"
            | "or"
            | "but"
            | "if"
            | "when"
            | "because"
            | "so"
            | "then"
    )
}

fn restarted_schedule<'a>(
    text: &'a str,
    sentence_start: usize,
    pivot: PivotMatch,
    after_end: usize,
    before: &[SpanToken<'_>],
    after: &[SpanToken<'_>],
) -> Option<(&'a str, &'a str)> {
    let (old_day, old_opening) = before.split_last()?;
    let new_day = after.get(old_opening.len())?;
    let opening_start = old_opening.first()?.start;
    let new_opening = &text[pivot.repl_start..new_day.start];
    let old_opening_text = &text[opening_start..old_day.start];
    if pivot.kind != PivotKind::Actually
        || !pivot.has_period_sep
        || !is_day_word(old_day.text)
        || !is_day_word(new_day.text)
        || old_day.text.eq_ignore_ascii_case(new_day.text)
        || !old_opening_text.trim_end().eq_ignore_ascii_case(new_opening.trim_end())
        || !old_opening_text.chars().all(|c| c.is_alphabetic() || c.is_whitespace() || matches!(c, '\'' | '’'))
        || !text[sentence_start..opening_start].trim().is_empty()
        || text[after_end..].starts_with([',', ';', '—'])
        || after.get(old_opening.len() + 1).is_some_and(|token| {
            !["at", "after", "before", "around"].iter().any(|word| token.text.eq_ignore_ascii_case(word))
        })
    {
        return None;
    }
    let ambiguous = ["not", "never", "both", "either", "neither", "without", "also", "too", "well", "and", "or"];
    if before.iter().chain(after).any(|token| {
        let word = token.text.to_ascii_lowercase().replace('’', "'");
        ambiguous.contains(&word.as_str()) || word.ends_with("n't")
    }) {
        return None;
    }
    // Reuse the opening from the original sentence so its capitalization survives.
    Some((&text[..old_day.start], &text[new_day.start..]))
}

static UNCERTAIN_REPLACEMENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:or|not|never|no|without|neither|either|both|also|too|unless|if|but|instead|rather|maybe|unsupported|impossible|required|is|are|was|were|will|would|could|should|cannot|can|does|did|won't|fails|failed|conflicts)\b|n['’]t\b").unwrap()
});

static UNCERTAIN_CONTINUATION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:or|not|never|no|without|neither|either|both|also|too|unless|if|but|instead|rather|maybe|probably|cannot)\b|n['’]t\b").unwrap()
});

fn is_safe_standalone_correction_tail(rem: &[SpanToken<'_>]) -> bool {
    matches!(
        rem,
        [one] if matches!(one.text.to_ascii_lowercase().as_str(), "instead" | "please")
    ) || matches!(
        rem,
        [a, b] if a.text.eq_ignore_ascii_case("instead") && b.text.eq_ignore_ascii_case("please")
    )
}

fn is_safe_trailing_continuation(text: &str, rem: &[SpanToken<'_>], after_end: usize) -> bool {
    if rem.is_empty() || is_safe_standalone_correction_tail(rem) {
        return true;
    }
    let starter = rem[0].text.to_ascii_lowercase();
    let min_len = if matches!(starter.as_str(), "so" | "because" | "since") {
        3
    } else if matches!(
        starter.as_str(),
        "for" | "with" | "to" | "before" | "after" | "until"
    ) {
        2
    } else {
        return false;
    };
    rem.len() >= min_len && !UNCERTAIN_CONTINUATION.is_match(&text[rem[0].start..after_end])
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ScheduleKind {
    AtTime,
    OnDay,
    DayAndTime,
}

fn is_spoken_minute_token(w: &str) -> bool {
    let lower = w.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "ten" | "fifteen" | "twenty" | "thirty" | "forty" | "fifty"
    ) {
        return true;
    }
    w.len() == 2
        && w.bytes().all(|b| b.is_ascii_digit())
        && w.parse::<u32>().is_ok_and(|n| n < 60)
}

fn is_single_digit_word(w: &str) -> bool {
    matches!(
        w.to_ascii_lowercase().as_str(),
        "one" | "two" | "three" | "four" | "five" | "six" | "seven" | "eight" | "nine"
    )
}

fn is_time_span(tokens: &[SpanToken<'_>], after_at: bool) -> bool {
    if classify_span(tokens) == Some(SpanKind::Time) {
        return true;
    }
    if tokens.len() == 3
        && is_hour_like(tokens[0].text)
        && is_spoken_minute_token(tokens[1].text)
        && is_meridiem(tokens[2].text)
    {
        return true;
    }
    if tokens.len() == 4
        && is_hour_like(tokens[0].text)
        && matches!(tokens[1].text.to_ascii_lowercase().as_str(), "oh" | "zero")
        && is_single_digit_word(tokens[2].text)
        && is_meridiem(tokens[3].text)
    {
        return true;
    }
    if after_at && tokens.len() == 1 && is_hour_like(tokens[0].text) {
        return true;
    }
    if after_at
        && tokens.len() == 2
        && is_hour_like(tokens[0].text)
        && is_spoken_minute_token(tokens[1].text)
    {
        return true;
    }
    false
}

fn is_day_ordinal_token(w: &str) -> bool {
    let lower = w.to_ascii_lowercase();
    ["st", "nd", "rd", "th"]
        .iter()
        .find_map(|suffix| lower.strip_suffix(*suffix))
        .and_then(|day| day.parse::<u8>().ok())
        .is_some_and(|day| (1..=31).contains(&day))
}

fn is_day_or_date_span(tokens: &[SpanToken<'_>]) -> bool {
    if matches!(
        classify_span(tokens),
        Some(SpanKind::Day | SpanKind::MonthOrDate)
    ) {
        return true;
    }
    tokens.len() == 3
        && is_day_word(tokens[0].text)
        && tokens[1].text.eq_ignore_ascii_case("the")
        && is_day_ordinal_token(tokens[2].text)
}

fn classify_schedule_span(tokens: &[SpanToken<'_>]) -> Option<ScheduleKind> {
    if tokens.is_empty() || tokens.len() > 7 {
        return None;
    }
    if tokens.len() >= 2 && tokens[0].text.eq_ignore_ascii_case("at") {
        if is_time_span(&tokens[1..], true) {
            return Some(ScheduleKind::AtTime);
        }
        for split in 1..tokens.len() {
            if is_time_span(&tokens[1..=split], true) {
                let rem = &tokens[split + 1..];
                let day_part = if rem.first().is_some_and(|t| t.text.eq_ignore_ascii_case("on")) {
                    &rem[1..]
                } else {
                    rem
                };
                if !day_part.is_empty() && is_day_or_date_span(day_part) {
                    return Some(ScheduleKind::DayAndTime);
                }
            }
        }
    }
    if tokens.len() >= 2
        && tokens[0].text.eq_ignore_ascii_case("on")
        && is_day_or_date_span(&tokens[1..])
    {
        return Some(ScheduleKind::OnDay);
    }
    let body = if tokens.first().is_some_and(|t| t.text.eq_ignore_ascii_case("on")) {
        &tokens[1..]
    } else {
        tokens
    };
    for (idx, tok) in body.iter().enumerate() {
        if idx >= 1
            && idx + 1 < body.len()
            && tok.text.eq_ignore_ascii_case("at")
            && is_day_or_date_span(&body[..idx])
            && is_time_span(&body[idx + 1..], true)
        {
            return Some(ScheduleKind::DayAndTime);
        }
    }
    None
}

fn schedules_compatible(target: ScheduleKind, repl: ScheduleKind) -> bool {
    matches!(
        (target, repl),
        (
            ScheduleKind::AtTime,
            ScheduleKind::AtTime | ScheduleKind::DayAndTime
        ) | (
            ScheduleKind::OnDay,
            ScheduleKind::OnDay | ScheduleKind::DayAndTime
        ) | (ScheduleKind::DayAndTime, ScheduleKind::DayAndTime)
    )
}

fn strip_correction_lead_in<'a>(
    tokens: &'a [SpanToken<'a>],
    allow_make_that: bool,
) -> Option<&'a [SpanToken<'a>]> {
    if tokens.len() >= 2 {
        let first = tokens[0].text.to_ascii_lowercase().replace('’', "'");
        if matches!(first.as_str(), "that's" | "it's") {
            return Some(&tokens[1..]);
        }
    }
    if tokens.len() >= 3 {
        let a = tokens[0].text.to_ascii_lowercase();
        let b = tokens[1].text.to_ascii_lowercase();
        if matches!(
            (a.as_str(), b.as_str()),
            ("that", "is") | ("it", "is") | ("make", "it")
        ) || (allow_make_that && a == "make" && b == "that")
        {
            return Some(&tokens[2..]);
        }
    }
    None
}

fn is_excluded_name_word(w: &str) -> bool {
    let lower = w.to_ascii_lowercase().replace('’', "'");
    if matches!(
        lower.as_str(),
        "later"
            | "back"
            | "again"
            | "now"
            | "soon"
            | "instead"
            | "tomorrow"
            | "today"
            | "tonight"
            | "please"
            | "first"
            | "next"
    ) {
        return true;
    }
    let stem = lower.strip_suffix("'s").unwrap_or(&lower);
    is_day_word(stem) || is_month_word(stem) || is_non_content_word(stem)
}

fn is_imperative_starter_verb(w: &str) -> bool {
    matches!(
        w.to_ascii_lowercase().as_str(),
        "call"
            | "text"
            | "email"
            | "test"
            | "meet"
            | "send"
            | "book"
            | "schedule"
            | "ask"
            | "ping"
            | "message"
            | "use"
            | "order"
            | "pay"
            | "buy"
            | "pick"
            | "turn"
            | "check"
            | "try"
    )
}

fn is_valid_name_span(tokens: &[SpanToken<'_>], at_sentence_start: bool) -> bool {
    if at_sentence_start
        || !is_proper_name_span(tokens)
        || tokens
            .iter()
            .any(|t| is_excluded_name_word(t.text) || is_imperative_starter_verb(t.text))
    {
        return false;
    }
    true
}

fn contains_quote_or_bracket(s: &str) -> bool {
    s.contains(['"', '“', '”', '`', '(', ')', '[', ']', '{', '}'])
}

fn join_kept_schedule_and_tail(kept_sched: &str, tail: &str) -> String {
    let trimmed = kept_sched.trim_end();
    let lower = trimmed.to_ascii_lowercase();
    let missing_meridiem_dot = lower.ends_with("a.m") || lower.ends_with("p.m");
    if missing_meridiem_dot && !tail.starts_with('.') {
        format!("{kept_sched}.{tail}")
    } else if trimmed.ends_with('.') && tail.starts_with('.') {
        format!("{kept_sched}{}", &tail[1..])
    } else {
        format!("{kept_sched}{tail}")
    }
}

fn has_local_clause_negation(text: &str, sent_start: usize, target_start: usize) -> bool {
    let prefix = &text[sent_start..target_start];
    let local = prefix.rsplit([',', ';', '—']).next().unwrap_or(prefix);
    local.split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’').any(|raw_word| {
        if raw_word.is_empty() {
            return false;
        }
        let w = raw_word.to_ascii_lowercase().replace('’', "'");
        matches!(
            w.as_str(),
            "not" | "no" | "never" | "without" | "neither" | "nor"
        ) || w.ends_with("n't")
    })
}

fn has_uncertain_trailing_clause(text: &str, after_end: usize) -> bool {
    let tail = &text[after_end..];
    if tail.starts_with('?') {
        return true;
    }
    if let Some(rest) = tail.strip_prefix([',', ';', '—']) {
        let clause_end = find_after_clause_end(rest, 0);
        let clause = &rest[..clause_end];
        let first_word = clause
            .trim_start()
            .split(|c: char| !c.is_alphabetic())
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        if rest[clause_end..].starts_with('?')
            || matches!(
                first_word.as_str(),
                "or" | "not" | "also" | "too" | "either" | "unless"
            )
            || UNCERTAIN_REPLACEMENT.is_match(clause)
        {
            return true;
        }
        // Walk any remaining comma/semicolon-separated clauses in the same sentence so a
        // filler clause like `, uh, or 5 PM` or `, um, maybe 5 PM` never hides trailing uncertainty.
        let mut cursor = clause_end;
        for _ in 0..8 {
            let Some(next_rest) = rest[cursor..].strip_prefix([',', ';', '—']) else {
                break;
            };
            let step = find_after_clause_end(next_rest, 0);
            let next_clause = &next_rest[..step];
            let next_first = next_clause
                .trim_start()
                .split(|c: char| !c.is_alphabetic())
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase();
            if next_rest[step..].starts_with('?')
                || matches!(
                    next_first.as_str(),
                    "or" | "not" | "also" | "too" | "either" | "unless"
                )
                || UNCERTAIN_REPLACEMENT.is_match(next_clause)
            {
                return true;
            }
            let prefix_len = rest[cursor..].len() - next_rest.len();
            cursor += prefix_len + step;
        }
    }
    false
}

/// A restarted label supplies context that a bare number lacks. Only accept
/// complete, typed replacements, never a loose similarity between phrases.
fn repeated_value(
    text: &str,
    pivot: PivotMatch,
    after_end: usize,
    before: &[SpanToken<'_>],
    after: &[SpanToken<'_>],
) -> Option<String> {
    if !(pivot.kind.strength() == PivotStrength::Explicit || pivot.kind == PivotKind::Sorry)
        || is_inside_quotes_or_backticks(text, pivot.sep_start, pivot.repl_start)
        || !text[pivot.repl_start..after_end].split_whitespace().eq(after.iter().map(|t| t.text))
    {
        return None;
    }
    // Only allow a complete replacement. A qualifying clause can explain why
    // the second option is *wrong* or ask the listener to choose between them.
    if text[pivot.repl_start..after_end].contains(['\r', '\n', '\u{2028}', '\u{2029}']) {
        return None;
    }
    if let Some(rest) = text[after_end..].strip_prefix([',', ';', '—']) {
        let clause = &rest[..find_after_clause_end(rest, 0)];
        if !clause.trim_start().to_ascii_lowercase().starts_with("and ")
            || rest[clause.len()..].starts_with([',', ';', '—', '?'])
            || UNCERTAIN_REPLACEMENT.is_match(clause)
        {
            return None;
        }
    }
    if UNCERTAIN_REPLACEMENT.is_match(&text[pivot.repl_start..after_end]) {
        return None;
    }
    let is_version = |s: &str| {
        s.split('.').all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
    };
    let is_day_number = |s: &str| {
        ["st", "nd", "rd", "th"].iter().find_map(|suffix| s.strip_suffix(*suffix))
            .and_then(|day| day.parse::<u8>().ok())
            .is_some_and(|day| (1..=31).contains(&day))
    };

    // Restrict recipient changes to a complete repeated imperative (with optional trailing
    // schedule such as "Text Ben, sorry, text Priya at 3." or "Text Ben at 2, sorry, text Priya at 3.").
    if matches!(text[after_end..].trim(), "" | ".") && before.len() >= 2 && after.len() >= 2 {
        let (lead_end, verb_idx) = if before[0].text.eq_ignore_ascii_case("please") && before.len() >= 3 {
            (1usize, 1usize)
        } else {
            (0usize, 0usize)
        };
        let verb = before[verb_idx];
        let old = before[verb_idx + 1];
        let old_sched = &before[verb_idx + 2..];
        let repeat = after[0];
        let new = after[1];
        let new_sched = &after[2..];
        let old_sk = if old_sched.is_empty() {
            None
        } else {
            classify_schedule_span(old_sched)
        };
        let new_sk = if new_sched.is_empty() {
            None
        } else {
            classify_schedule_span(new_sched)
        };
        let scheds_ok = (old_sched.is_empty() || old_sk.is_some())
            && (new_sched.is_empty() || new_sk.is_some())
            && match (old_sk, new_sk) {
                (Some(o), Some(n)) => schedules_compatible(o, n),
                _ => true,
            };
        if scheds_ok
            && text[..verb.start]
                .trim()
                .eq_ignore_ascii_case(if lead_end == 0 { "" } else { "please" })
            && matches!(
                verb.text.to_ascii_lowercase().as_str(),
                "call" | "email" | "text"
            )
            && verb.text.eq_ignore_ascii_case(repeat.text)
            && [old, new].iter().all(|name| {
                is_proper_name_token(name.text)
                    && name.text.chars().all(char::is_alphabetic)
                    && !matches!(
                        name.text.to_ascii_lowercase().as_str(),
                        "later"
                            | "back"
                            | "again"
                            | "now"
                            | "soon"
                            | "instead"
                            | "tomorrow"
                            | "today"
                            | "tonight"
                            | "please"
                            | "first"
                            | "next"
                    )
            })
            && !text[verb.start..pivot.sep_start]
                .contains(['\r', '\n', '\u{2028}', '\u{2029}'])
            && text[verb.start..pivot.sep_start]
                .split_whitespace()
                .eq(before[verb_idx..].iter().map(|t| t.text))
        {
            if !old_sched.is_empty() && new_sched.is_empty() {
                let kept_tail = join_kept_schedule_and_tail(
                    &text[old.end..pivot.sep_start],
                    &text[after_end..],
                );
                return Some(format!(
                    "{}{}{}",
                    &text[..old.start],
                    &text[new.start..new.end],
                    kept_tail,
                ));
            }
            return Some([&text[..old.start], &text[new.start..]].concat());
        }
    }

    if !pivot.has_comma_sep && !pivot.has_period_sep {
        return None;
    }

    let (first, old, new) = match (before, after) {
        ([.., label, old], [repeat, new])
            if text[..label.start].trim().eq_ignore_ascii_case("use")
                && matches!(text[after_end..].trim(), "" | ".")
                && matches!(label.text.to_ascii_lowercase().as_str(), "ticket" | "invoice" | "order")
                && label.text.eq_ignore_ascii_case(repeat.text)
                && [old, new].iter().all(|n|
                    (3..=12).contains(&n.text.len()) && n.text.bytes().all(|b| b.is_ascii_digit()))
                => (label, old, new),
        ([.., label, old], [repeat, new])
            if label.text.eq_ignore_ascii_case(repeat.text)
                && !matches!(label.text.to_ascii_lowercase().as_str(), "ticket" | "invoice" | "order")
                && (is_proper_name_token(label.text)
                    || matches!(label.text.to_ascii_lowercase().as_str(), "version" | "build" | "release"))
                && is_version(old.text) && is_version(new.text) => (label, old, new),
        ([.., verb, at, old], [repeat, at2, new, rest @ ..])
            if matches!(verb.text.to_ascii_lowercase().as_str(), "starting" | "ending")
                && verb.text.eq_ignore_ascii_case(repeat.text)
                && at.text.eq_ignore_ascii_case("at") && at2.text.eq_ignore_ascii_case("at")
                && is_hour_like(old.text) && is_hour_like(new.text)
                && rest.first().is_none_or(|t| t.text.eq_ignore_ascii_case("at")) => (verb, old, new),
        ([.., day, the, old], [new_day, the2, new, rest @ ..])
            if is_day_word(day.text) && is_day_word(new_day.text)
                && the.text.eq_ignore_ascii_case("the") && the2.text.eq_ignore_ascii_case("the")
                && is_day_number(old.text) && is_day_number(new.text)
                && rest.first().is_none_or(|t| {
                    t.text.eq_ignore_ascii_case("to") || t.text.eq_ignore_ascii_case("at")
                }) => (day, day, new_day),
        _ => return None,
    };
    if text[first.start..pivot.sep_start].contains(['\r', '\n', '\u{2028}', '\u{2029}'])
        || !text[first.start..pivot.sep_start].split_whitespace()
        .eq(before.iter().filter(|t| t.start >= first.start).map(|t| t.text))
    {
        return None;
    }
    Some([&text[..old.start], &text[new.start..]].concat())
}

fn try_structured_cleanup_self_correction(
    text: &str,
    sent_start: usize,
    pivot: PivotMatch,
    after_end: usize,
    before_tokens: &[SpanToken<'_>],
    after_tokens: &[SpanToken<'_>],
    allow_hesitation: bool,
) -> Option<String> {
    if text[pivot.repl_start..after_end].contains(['\r', '\n', '\u{2028}', '\u{2029}'])
        || contains_quote_or_bracket(&text[pivot.repl_start..after_end])
    {
        return None;
    }
    if after_tokens
        .last()
        .is_some_and(|last| !text[last.end..after_end].trim().is_empty())
    {
        return None;
    }

    // Part 1: Compound [ProperName] + [ScheduleSpan] right before the pivot.
    let mut name_sched_match: Option<(usize, &[SpanToken<'_>], ScheduleKind)> = None;
    'find_ns: for sched_len in (2..=before_tokens.len().min(7)).rev() {
        let sched_start_idx = before_tokens.len() - sched_len;
        let old_sched = &before_tokens[sched_start_idx..];
        let Some(old_sk) = classify_schedule_span(old_sched) else {
            continue;
        };
        for name_len in (1..=sched_start_idx.min(3)).rev() {
            let name_start_idx = sched_start_idx - name_len;
            let old_name = &before_tokens[name_start_idx..sched_start_idx];
            if is_valid_name_span(old_name, name_start_idx == 0)
                && !contains_quote_or_bracket(&text[old_name[0].start..pivot.sep_start])
                && !text[sent_start..old_name[0].start]
                    .chars()
                    .next_back()
                    .is_some_and(|c| matches!(c, '"' | '“' | '`' | '(' | '[' | '{'))
                && !has_local_clause_negation(text, sent_start, old_name[0].start)
            {
                name_sched_match = Some((name_start_idx, old_name, old_sk));
                break 'find_ns;
            }
        }
    }

    if let Some((_name_start_idx, old_name, old_sk)) = name_sched_match {
        // Form A: Single-clause [lead_in?] + [new_name] + [new_sched] + [safe continuation?]
        if !has_uncertain_trailing_clause(text, after_end) {
            let candidates: [Option<&[SpanToken<'_>]>; 2] = [
                Some(after_tokens),
                strip_correction_lead_in(after_tokens, false),
            ];
            for cand_after in candidates.into_iter().flatten() {
                if cand_after.len() < 3 || cand_after.len() > 16 {
                    continue;
                }
                for repl_end in (3..=cand_after.len().min(10)).rev() {
                    let rem = &cand_after[repl_end..];
                    if !is_safe_trailing_continuation(text, rem, after_end) {
                        continue;
                    }
                    let prefix = &cand_after[..repl_end];
                    let prefix_end_byte = prefix.last().unwrap().end;
                    if UNCERTAIN_REPLACEMENT.is_match(&text[prefix[0].start..prefix_end_byte]) {
                        continue;
                    }
                    for split in (1..prefix.len().min(4)).rev() {
                        let new_name = &prefix[..split];
                        let new_sched = &prefix[split..];
                        if is_valid_name_span(new_name, false)
                            && classify_schedule_span(new_sched)
                                .is_some_and(|new_sk| schedules_compatible(old_sk, new_sk))
                        {
                            let tail_start = if rem.is_empty() {
                                after_end
                            } else {
                                prefix_end_byte
                            };
                            return Some(format!(
                                "{}{}{}",
                                &text[..old_name[0].start],
                                &text[new_name[0].start..prefix_end_byte],
                                &text[tail_start..],
                            ));
                        }
                    }
                }
            }

            // Form B1: Single-clause coordinated [lead_in?] + [new_name] + "and" + [lead_in?] + [new_sched]
            let cand_after = strip_correction_lead_in(after_tokens, false).unwrap_or(after_tokens);
            for and_idx in 1..cand_after.len().min(4) {
                if !cand_after[and_idx].text.eq_ignore_ascii_case("and")
                    || and_idx + 1 >= cand_after.len()
                {
                    continue;
                }
                let new_name = &cand_after[..and_idx];
                let rhs_raw = &cand_after[and_idx + 1..];
                let new_sched = strip_correction_lead_in(rhs_raw, true).unwrap_or(rhs_raw);
                if !new_sched.is_empty()
                    && is_valid_name_span(new_name, false)
                    && classify_schedule_span(new_sched)
                        .is_some_and(|new_sk| schedules_compatible(old_sk, new_sk))
                    && !UNCERTAIN_REPLACEMENT
                        .is_match(&text[new_name[0].start..cand_after[and_idx].start])
                    && !UNCERTAIN_REPLACEMENT.is_match(&text[new_sched[0].start..after_end])
                {
                    return Some(format!(
                        "{}{} {}{}",
                        &text[..old_name[0].start],
                        &text[new_name[0].start..new_name.last().unwrap().end],
                        &text[new_sched[0].start..new_sched.last().unwrap().end],
                        &text[after_end..],
                    ));
                }
            }
        }

        // Form B2: Comma-coordinated [lead_in?] + [new_name] + ", and" + [lead_in?] + [new_sched]
        let cand_name = strip_correction_lead_in(after_tokens, false).unwrap_or(after_tokens);
        if is_valid_name_span(cand_name, false)
            && !UNCERTAIN_REPLACEMENT.is_match(&text[cand_name[0].start..after_end])
            && text[after_end..].starts_with(',')
        {
            let clause2_start = after_end + 1;
            let clause2_end = find_after_clause_end_opts(text, clause2_start, allow_hesitation);
            if !text[clause2_start..clause2_end].contains(['\r', '\n', '\u{2028}', '\u{2029}'])
                && !contains_quote_or_bracket(&text[clause2_start..clause2_end])
                && !text[clause2_end..].starts_with(['\r', '\n', '\u{2028}', '\u{2029}'])
                && !has_uncertain_trailing_clause(text, clause2_end)
            {
                let c2_tokens = tokenize_slice(&text[clause2_start..clause2_end], clause2_start);
                if c2_tokens
                    .first()
                    .is_some_and(|t| t.text.eq_ignore_ascii_case("and"))
                    && c2_tokens.len() >= 2
                    && c2_tokens
                        .last()
                        .is_some_and(|last| text[last.end..clause2_end].trim().is_empty())
                {
                    let rhs_raw = &c2_tokens[1..];
                    let new_sched = strip_correction_lead_in(rhs_raw, true).unwrap_or(rhs_raw);
                    if !new_sched.is_empty()
                        && classify_schedule_span(new_sched)
                            .is_some_and(|new_sk| schedules_compatible(old_sk, new_sk))
                        && !UNCERTAIN_REPLACEMENT.is_match(&text[new_sched[0].start..clause2_end])
                    {
                        return Some(format!(
                            "{}{} {}{}",
                            &text[..old_name[0].start],
                            &text[cand_name[0].start..cand_name.last().unwrap().end],
                            &text[new_sched[0].start..new_sched.last().unwrap().end],
                            &text[clause2_end..],
                        ));
                    }
                }
            }
        }

        // Form C: Name-only replacement before kept schedule ("Text Jose at 3 PM. Actually, that's Sarah.")
        // Require sentence-ending boundary (never a vocative/appositive comma clause like ", bring the laptop").
        let form_c_ends_sentence = text[after_end..].trim().is_empty()
            || text[after_end..].starts_with(['.', '!']);
        if form_c_ends_sentence
            && !has_uncertain_trailing_clause(text, after_end)
            && is_valid_name_span(cand_name, false)
            && !UNCERTAIN_REPLACEMENT.is_match(&text[cand_name[0].start..after_end])
        {
            let kept_tail = join_kept_schedule_and_tail(
                &text[old_name.last().unwrap().end..pivot.sep_start],
                &text[after_end..],
            );
            return Some(format!(
                "{}{}{}",
                &text[..old_name[0].start],
                &text[cand_name[0].start..cand_name.last().unwrap().end],
                kept_tail,
            ));
        }
    }

    // Part 2 (Form D): Single-span ScheduleSpan, bare hour after "at", or lead-in strict typed match.
    if has_uncertain_trailing_clause(text, after_end) {
        return None;
    }
    let candidates: [Option<(&[SpanToken<'_>], bool)>; 2] = [
        Some((after_tokens, false)),
        strip_correction_lead_in(after_tokens, false).map(|s| (s, true)),
    ];
    for (cand_after, used_lead_in) in candidates.into_iter().flatten() {
        if cand_after.is_empty() || cand_after.len() > 16 {
            continue;
        }
        let max_target = before_tokens.len().min(7);
        for repl_end in (1..=cand_after.len().min(7)).rev() {
            let rem = &cand_after[repl_end..];
            if !is_safe_trailing_continuation(text, rem, after_end) {
                continue;
            }
            let prefix = &cand_after[..repl_end];
            let prefix_end_byte = prefix.last().unwrap().end;
            if UNCERTAIN_REPLACEMENT.is_match(&text[prefix[0].start..prefix_end_byte]) {
                continue;
            }
            for target_len in (1..=max_target).rev() {
                let target_start_idx = before_tokens.len() - target_len;
                let target = &before_tokens[target_start_idx..];
                if contains_quote_or_bracket(&text[target[0].start..pivot.sep_start])
                    || text[sent_start..target[0].start]
                        .chars()
                        .next_back()
                        .is_some_and(|c| matches!(c, '"' | '“' | '`' | '(' | '[' | '{'))
                    || has_local_clause_negation(text, sent_start, target[0].start)
                {
                    continue;
                }
                let sched_match = match (classify_schedule_span(target), classify_schedule_span(prefix)) {
                    (Some(tsk), Some(rsk)) => schedules_compatible(tsk, rsk),
                    _ => false,
                };
                let bare_time_after_at = target_start_idx > 0
                    && before_tokens[target_start_idx - 1].text.eq_ignore_ascii_case("at")
                    && is_time_span(target, true)
                    && is_time_span(prefix, true);
                let lead_in_typed_match = used_lead_in && rem.is_empty() && {
                    let direct_typed = match (classify_span(target), classify_span(prefix)) {
                        (Some(SpanKind::ProperName), Some(SpanKind::ProperName)) => {
                            is_valid_name_span(target, target_start_idx == 0)
                                && is_valid_name_span(prefix, false)
                        }
                        (Some(tk), Some(rk)) => tk == rk,
                        _ => false,
                    };
                    let anchored_typed = target.len() >= 2
                        && prefix.len() >= 2
                        && target[0].text.eq_ignore_ascii_case(prefix[0].text)
                        && matches!(
                            target[0].text.to_ascii_lowercase().as_str(),
                            "at" | "on" | "in" | "to" | "for" | "from" | "with" | "by"
                        )
                        && match (classify_span(&target[1..]), classify_span(&prefix[1..])) {
                            (Some(SpanKind::ProperName), Some(SpanKind::ProperName)) => {
                                is_valid_name_span(&target[1..], false)
                                    && is_valid_name_span(&prefix[1..], false)
                            }
                            (Some(tk), Some(rk)) => tk == rk,
                            _ => false,
                        };
                    direct_typed || anchored_typed
                };
                if sched_match || bare_time_after_at || lead_in_typed_match {
                    let target_start = target[0].start;
                    let mut replacement = text[prefix[0].start..prefix_end_byte].to_owned();
                    if target_start_idx == 0
                        && text[target_start..]
                            .chars()
                            .next()
                            .is_some_and(char::is_uppercase)
                        && replacement
                            .chars()
                            .next()
                            .is_some_and(char::is_lowercase)
                    {
                        let mut chars = replacement.chars();
                        if let Some(first) = chars.next() {
                            replacement = format!("{}{}", first.to_uppercase(), chars.as_str());
                        }
                    }
                    if target_start_idx > 0 {
                        lowercase_mid_sentence_starter(&text[target_start..], &mut replacement);
                    }
                    let tail_start = if rem.is_empty() {
                        after_end
                    } else {
                        prefix_end_byte
                    };
                    return Some(format!(
                        "{}{}{}",
                        &text[..target_start],
                        replacement,
                        &text[tail_start..],
                    ));
                }
            }
        }
    }
    None
}

fn is_mixed_case_hesitation_token(w: &str) -> bool {
    NAMED_FILLER.is_match(w) && w.chars().skip(1).all(char::is_lowercase)
}

fn try_match_pivot_with_before(
    text: &str,
    sent_start: usize,
    pivot: PivotMatch,
    before_tokens: &[SpanToken<'_>],
    resolve_restarted_schedules: bool,
    allow_hesitation: bool,
) -> Option<String> {
    if before_tokens.is_empty() {
        return None;
    }

    let after_end = find_after_clause_end_opts(text, pivot.repl_start, allow_hesitation);
    // Guard both the typed corrections and the single-word fallback.
    // A question or an alternative can leave the original value in play.
    let tail = &text[after_end..];
    if tail.starts_with('?') {
        return None;
    }
    if let Some(rest) = tail.strip_prefix([',', ';', '—']) {
        let rest = rest.trim_start();
        let next = rest.split(|c: char| !c.is_alphabetic()).next().unwrap_or_default();
        let mut next_uncertain = matches!(
            next.to_ascii_lowercase().as_str(),
            "or" | "not" | "also" | "too" | "either"
        );
        if !next_uncertain && VOCAL_FILLER.is_match(next) {
            if let Some(after_hes_clause) = rest[next.len()..]
                .trim_start()
                .strip_prefix([',', ';', '—'])
            {
                let second = after_hes_clause
                    .trim_start()
                    .split(|c: char| !c.is_alphabetic())
                    .next()
                    .unwrap_or_default();
                next_uncertain = matches!(
                    second.to_ascii_lowercase().as_str(),
                    "or" | "not" | "also" | "too" | "either"
                );
            }
        }
        if next_uncertain
            || rest.split(['.', '!', '\n', '\r']).next().is_some_and(|clause| clause.contains('?'))
        {
            return None;
        }
    }
    let after_slice = &text[pivot.repl_start..after_end];
    // A partial restart on another line cannot safely replace a name.
    // Nor can a lone corrected digit tell us where a whole ID should change.
    if text[after_end..].starts_with(['\r', '\n', '\u{2028}', '\u{2029}'])
        || before_tokens.iter().rev().take(2).filter(|token| {
            parse_spoken_unit_word(&token.text.to_ascii_lowercase()).is_some_and(|n| n < 10)
        }).count() == 2
    {
        return None;
    }
    let after_tokens = tokenize_slice(after_slice, pivot.repl_start);
    if after_tokens.is_empty() {
        return None;
    }

    // Do not let the ordinary one-word correction turn "version 2, sorry,
    // version" into "version version", even with AI cleanup turned off.
    if matches!((before_tokens, &after_tokens[..]), ([.., label, old], [repeat])
        if is_number_like(old.text) && label.text.eq_ignore_ascii_case(repeat.text))
    {
        return None;
    }
    let separated = pivot.has_comma_sep || pivot.has_period_sep;
    if resolve_restarted_schedules && (separated || pivot.kind == PivotKind::Sorry) {
        if let Some(rewritten) =
            repeated_value(text, pivot, after_end, before_tokens, &after_tokens)
        {
            return Some(rewritten);
        }
    }
    if pivot.kind == PivotKind::Sorry && !separated {
        return None;
    }
    if resolve_restarted_schedules {
        if let Some((prefix, suffix)) =
            restarted_schedule(text, sent_start, pivot, after_end, before_tokens, &after_tokens)
        {
            return Some([prefix, suffix].concat());
        }
    }

    // A failed recipient or ID restart must not be reinterpreted as
    // a generic proper name just because the repeated verb was capitalized.
    if matches!(after_tokens[0].text.to_ascii_lowercase().as_str(),
        "call" | "text" | "email" | "ticket" | "invoice" | "order")
    {
        return None;
    }

    if resolve_restarted_schedules
        && separated
        && !is_inside_quotes_or_backticks(text, pivot.sep_start, pivot.repl_start)
    {
        if let Some(rewritten) = try_structured_cleanup_self_correction(
            text,
            sent_start,
            pivot,
            after_end,
            before_tokens,
            &after_tokens,
            allow_hesitation,
        ) {
            return Some(rewritten);
        }
    }

    // For contextual pivots (`actually`, `I mean`, `sorry,`) preceded by a period,
    // require the replacement to be a compact value fragment (<= 3 tokens) matching the full clause.
    if pivot.has_period_sep
        && pivot.kind.strength() == PivotStrength::Contextual
        && after_tokens.len() > 3
    {
        return None;
    }

    let max_repl = after_tokens.len().min(5);
    let max_target = before_tokens.len().min(5);

    // Search longest replacement span first, then longest target suffix.
    let mut best: Option<(usize, usize, String)> = None;
    'search: for repl_len in (1..=max_repl).rev() {
        let repl = &after_tokens[..repl_len];
        let repl_is_full_clause = repl_len == after_tokens.len();
        // If more words remain in the same clause after the replacement, only allow clean
        // adverbial/prepositional/conjunction continuations so we never splice a subject verb
        // clause (e.g. "4 PM, actually 3 PM works better" or "Alex, I mean Jordan knows").
        let rem = &after_tokens[repl_len..];
        if !repl_is_full_clause
            && !is_safe_standalone_correction_tail(rem)
            && (!is_continuation_starter(rem[0].text)
                || UNCERTAIN_CONTINUATION.is_match(&text[rem[0].start..after_end]))
        {
            continue;
        }
        for target_len in (1..=max_target).rev() {
            let target = &before_tokens[before_tokens.len() - target_len..];
            if has_local_clause_negation(text, sent_start, target[0].start) {
                continue;
            }
            if let Some(matched_repl) = match_span_replacement(
                text,
                sent_start,
                before_tokens,
                target,
                repl,
                pivot,
                repl_is_full_clause,
            ) {
                // For separator-less `actually`, require strict non-name typed value match (Time/Day/Month/Number).
                if pivot.kind == PivotKind::Actually && !pivot.has_comma_sep && !pivot.has_period_sep {
                    let strict_typed = matches!(
                        (classify_span(target), classify_span(repl)),
                        (
                            Some(SpanKind::Time | SpanKind::Day | SpanKind::MonthOrDate | SpanKind::Number),
                            Some(SpanKind::Time | SpanKind::Day | SpanKind::MonthOrDate | SpanKind::Number)
                        )
                    );
                    if !strict_typed {
                        continue;
                    }
                }
                best = Some((target_len, repl_len, matched_repl));
                break 'search;
            }
        }
    }

    let (target_len, repl_len, mut replacement) = best?;

    let target_start = before_tokens[before_tokens.len() - target_len].start;
    let repl_span_end = after_tokens[repl_len - 1].end;

    // Preserve sentence-start capitalization when replacing the very first word of a sentence.
    if target_len == before_tokens.len()
        && text[target_start..].chars().next().is_some_and(char::is_uppercase)
        && replacement.chars().next().is_some_and(char::is_lowercase)
    {
        let mut chars = replacement.chars();
        if let Some(first) = chars.next() {
            replacement = format!("{}{}", first.to_uppercase(), chars.as_str());
        }
    }
    if target_len < before_tokens.len() {
        lowercase_mid_sentence_starter(&text[target_start..], &mut replacement);
    }

    let mut out = String::with_capacity(text.len());
    out.push_str(&text[..target_start]);
    out.push_str(&replacement);
    out.push_str(&text[repl_span_end..]);
    Some(out)
}

fn try_apply_one_self_correction(
    text: &str,
    resolve_restarted_schedules: bool,
    allow_hesitation: bool,
) -> Option<String> {
    let pivot_re = if allow_hesitation {
        &*SELF_CORRECTION_PIVOT_CLEANUP
    } else {
        &*SELF_CORRECTION_PIVOT
    };
    for caps in pivot_re.captures_iter(text) {
        let Some(pivot) = pivot_from_capture(text, &caps) else {
            continue;
        };
        // The pivot pattern allows whitespace, including line breaks. Separate
        // lines can be separate speakers or notes and must never be spliced.
        if text[pivot.sep_start..pivot.repl_start].contains(['\r', '\n', '\u{2028}', '\u{2029}']) {
            continue;
        }

        let sent_start = find_sentence_start(text, pivot.sep_start);
        let before_slice = &text[sent_start..pivot.sep_start];
        let before_tokens = tokenize_slice(before_slice, sent_start);
        if before_tokens.is_empty() {
            continue;
        }

        // Ensure the last token in `before` ends cleanly at the separator (no closing paren/quote/bracket in between).
        let last_before = *before_tokens.last().unwrap();
        if !text[last_before.end..pivot.sep_start].trim().is_empty() {
            continue;
        }

        // When cleanup hesitation handling is enabled and the preceding tokens end with 1-2 mixed-case
        // hesitation fillers ("Uh", "Um", never all-caps "UH"), try peeling them FIRST (using `prev_end`
        // as `sep_start` so kept schedules have no stray trailing space) so "Text Jose at 3 PM Uh, actually,
        // that's Sarah." replaces "Jose" instead of treating "Uh" as a ProperName. If peeling finds no match
        // AND the hesitation was followed by punctuation (e.g. "We visited Um, actually, make that Rice."),
        // fall back to direct matching.
        let mut peeled_hesitation = false;
        if allow_hesitation && !pivot.has_period_sep && before_tokens.len() >= 2 {
            let mut peel = 0usize;
            while peel < 2 && peel + 1 < before_tokens.len() {
                let tok = before_tokens[before_tokens.len() - 1 - peel];
                if !is_mixed_case_hesitation_token(tok.text) {
                    break;
                }
                peel += 1;
            }
            if peel > 0 {
                peeled_hesitation = true;
                let trimmed_before = &before_tokens[..before_tokens.len() - peel];
                let first_hes = before_tokens[before_tokens.len() - peel];
                let prev_end = trimmed_before.last().unwrap().end;
                let gap_before_hes = &text[prev_end..first_hes.start];
                let hes_span = &text[first_hes.start..pivot.sep_start];
                if !gap_before_hes.contains(['\r', '\n', '\u{2028}', '\u{2029}'])
                    && gap_before_hes.trim().is_empty()
                    && !hes_span.contains(['\r', '\n', '\u{2028}', '\u{2029}'])
                    && !contains_quote_or_bracket(hes_span)
                {
                    let adjusted = PivotMatch {
                        sep_start: prev_end,
                        ..pivot
                    };
                    if let Some(rewritten) = try_match_pivot_with_before(
                        text,
                        sent_start,
                        adjusted,
                        trimmed_before,
                        resolve_restarted_schedules,
                        allow_hesitation,
                    ) {
                        return Some(rewritten);
                    }
                }
            }
        }

        if !peeled_hesitation || pivot.has_comma_sep {
            if let Some(rewritten) = try_match_pivot_with_before(
                text,
                sent_start,
                pivot,
                &before_tokens,
                resolve_restarted_schedules,
                allow_hesitation,
            ) {
                return Some(rewritten);
            }
        }
    }
    None
}

// An abandoned "let's" has no action before the explicit restart. Keep
// complete negative instructions, quoted speech and questions untouched.
static LETS_RESTART: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^yes,[ \t]+let['’]s,?[ \t]+no,?[ \t]+(let['’]s[ \t]+\p{L}[^?!\r\n]*)$").unwrap()
});

fn apply_self_corrections_counted(raw: &str, resolve_restarted_schedules: bool) -> (String, u32) {
    apply_self_corrections_counted_with_opts(
        raw,
        resolve_restarted_schedules,
        resolve_restarted_schedules,
    )
}

fn apply_self_corrections_counted_with_opts(
    raw: &str,
    resolve_restarted_schedules: bool,
    allow_hesitation: bool,
) -> (String, u32) {
    if raw.is_empty() || raw.len() > 2_000_000 {
        return (raw.to_owned(), 0);
    }
    let mut current = raw.to_owned();
    let mut count = 0u32;
    if resolve_restarted_schedules {
        if let Some(caps) = LETS_RESTART.captures(raw) {
            current = format!("L{}", &caps[1][1..]);
            count = 1;
        }
    }
    if !FAST_PIVOT_HINT.is_match(&current) {
        return (current, count);
    }
    for _ in 0..16 {
        let Some(next) = try_apply_one_self_correction(
            &current,
            resolve_restarted_schedules,
            allow_hesitation,
        ) else {
            break;
        };
        if next == current {
            break;
        }
        current = next;
        count = count.saturating_add(1);
    }
    (current, count)
}

/// Resolves natural mid-sentence spoken self-corrections deterministically using verified span matching.
///
/// Handles pivots such as `"actually make that"`, `"make that"`, `"no wait"`, `"no, wait"`,
/// `"wait no"`, `"sorry,"`, `"I mean"`, and `"actually"` only when preceded by a matching target
/// value/clause and followed by a clear replacement. Leaves sentence-initial pivots, normal adverb
/// uses, apologies, and incomplete pivots untouched.
#[allow(dead_code)]
pub(crate) fn apply_self_corrections(raw: &str) -> String {
    apply_self_corrections_counted(raw, false).0
}

fn is_open_quote_boundary(prev: Option<char>, next: Option<char>) -> bool {
    prev.is_none_or(|c| {
        c.is_whitespace()
            || matches!(
                c,
                '(' | '[' | '{' | '<' | ':' | ',' | ';' | '—' | '–' | '-' | '"' | '\'' | '“' | '‘'
            )
    }) && next.is_some_and(|c| !c.is_whitespace())
}

fn is_close_quote_boundary(prev: Option<char>, next: Option<char>) -> bool {
    prev.is_some_and(|c| !c.is_whitespace())
        && next.is_none_or(|c| {
            c.is_whitespace()
                || matches!(
                    c,
                    '.' | ','
                        | ';'
                        | ':'
                        | '!'
                        | '?'
                        | ')'
                        | ']'
                        | '}'
                        | '>'
                        | '"'
                        | '\''
                        | '”'
                        | '’'
                        | '—'
                        | '–'
                        | '-'
                )
        })
}

pub(crate) fn is_inside_quotes_or_backticks(text: &str, cmd_start: usize, cmd_end: usize) -> bool {
    let prefix = &text[..cmd_start];
    if prefix.chars().filter(|&c| c == '`').count() % 2 == 1
        || prefix.chars().filter(|&c| c == '"').count() % 2 == 1
    {
        return true;
    }
    let open_curly = prefix.chars().filter(|&c| c == '“').count();
    let close_curly = prefix.chars().filter(|&c| c == '”').count();
    if open_curly > close_curly {
        return true;
    }
    let left = prefix.trim_end().chars().next_back();
    let right = text[cmd_end..].trim_start().chars().next();
    if matches!(left, Some('\'' | '‘')) && matches!(right, Some('\'' | '’')) {
        return true;
    }

    let mut double_depth = 0usize;
    let mut single_depth = 0usize;
    let mut curly_single_depth = 0usize;

    let step_quote_depths = |idx: usize,
                             ch: char,
                             dbl: &mut usize,
                             sgl: &mut usize,
                             csgl: &mut usize| {
        let prev = text[..idx].chars().next_back();
        let next = text[idx + ch.len_utf8()..].chars().next();
        match ch {
            '"' => {
                if *dbl > 0 && is_close_quote_boundary(prev, next) {
                    *dbl -= 1;
                } else if is_open_quote_boundary(prev, next) {
                    *dbl += 1;
                }
            }
            '\'' => {
                let is_contraction =
                    prev.is_some_and(char::is_alphanumeric) && next.is_some_and(char::is_alphanumeric);
                if !is_contraction {
                    if *sgl > 0 && is_close_quote_boundary(prev, next) {
                        *sgl -= 1;
                    } else if is_open_quote_boundary(prev, next) {
                        *sgl += 1;
                    }
                }
            }
            '‘' => {
                if is_open_quote_boundary(prev, next) {
                    *csgl += 1;
                }
            }
            '’' => {
                let is_contraction =
                    prev.is_some_and(char::is_alphanumeric) && next.is_some_and(char::is_alphanumeric);
                if !is_contraction && *csgl > 0 && is_close_quote_boundary(prev, next) {
                    *csgl -= 1;
                }
            }
            _ => {}
        }
    };

    for (idx, ch) in prefix.char_indices() {
        step_quote_depths(
            idx,
            ch,
            &mut double_depth,
            &mut single_depth,
            &mut curly_single_depth,
        );
    }

    if double_depth == 0 && single_depth == 0 && curly_single_depth == 0 {
        return false;
    }

    let (mut dbl_after, mut sgl_after, mut csgl_after) =
        (double_depth, single_depth, curly_single_depth);
    for (rel_idx, ch) in text[cmd_end..].char_indices() {
        step_quote_depths(
            cmd_end + rel_idx,
            ch,
            &mut dbl_after,
            &mut sgl_after,
            &mut csgl_after,
        );
        if (double_depth > 0 && dbl_after < double_depth)
            || (single_depth > 0 && sgl_after < single_depth)
            || (curly_single_depth > 0 && csgl_after < curly_single_depth)
        {
            return true;
        }
    }
    false
}

fn capitalize_leading_word(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) if first.is_lowercase() => {
            format!("{}{}", first.to_uppercase(), chars.as_str())
        }
        _ => s.to_owned(),
    }
}

fn prev_word_in_clause(before: &str) -> Option<String> {
    let trimmed = before.trim_end_matches(|c: char| c == ' ' || c == '\t' || c == ',');
    if trimmed.ends_with(['.', '!', '?', ';', '—', '\n', '\r']) {
        return None;
    }
    trimmed
        .rsplit(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’')
        .find(|w| !w.is_empty())
        .map(|w| w.to_lowercase().replace('’', "'"))
}

fn next_immediate_word(after: &str) -> Option<String> {
    let trimmed = after.trim_start_matches([' ', '\t']);
    let first_ch = trimmed.chars().next()?;
    if !first_ch.is_alphanumeric() {
        return None;
    }
    trimmed
        .split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’')
        .next()
        .filter(|w| !w.is_empty())
        .map(|w| w.to_lowercase().replace('’', "'"))
}

/// The last word directly before `before` ends, and the text left of it (no punctuation between).
fn split_last_plain_word(before: &str) -> Option<(&str, String)> {
    let trimmed = before.trim_end_matches([' ', '\t']);
    let start = trimmed
        .char_indices()
        .rev()
        .take_while(|(_, c)| c.is_alphanumeric() || matches!(c, '\'' | '’'))
        .last()?
        .0;
    Some((&trimmed[..start], trimmed[start..].to_lowercase().replace('’', "'")))
}

/// Words whose `'s` is short for "is" or "has" rather than ownership.
pub(crate) fn takes_contracted_s(word: &str) -> bool {
    matches!(
        word,
        "it" | "that" | "this" | "one" | "he" | "she" | "what" | "there" | "here" | "let" | "who" | "where"
            | "how" | "when" | "why"
    )
}

/// "a whole new line", "the company's new line", "two new line items": a thing, not a command.
fn new_line_is_a_noun(before: &str, next: Option<&str>) -> bool {
    let Some((left, prev)) = split_last_plain_word(before) else {
        return false;
    };
    // "I love my mom's new line she cooks well" is a command, so ownership alone proves nothing.
    if prev.strip_suffix("'s").is_some_and(|owner| !owner.is_empty() && !takes_contracted_s(owner)) {
        return matches!(
            next,
            Some(
                "manager" | "managers" | "leader" | "leaders" | "up" | "item" | "items" | "features"
                    | "feature" | "looks" | "looked" | "sells" | "sold" | "launches" | "launched"
                    | "ships" | "shipped" | "includes" | "has" | "will"
            )
        );
    }
    matches!(prev.as_str(), "brand" | "their" | "its" | "whose")
        || (matches!(
            prev.as_str(),
            "whole" | "entire" | "entirely" | "completely" | "exciting"
        ) && split_last_plain_word(left).is_some_and(|(_, word)| {
            matches!(word.as_str(), "a" | "an" | "the" | "this" | "our" | "another")
        }))
        || matches!(
            next,
            Some("characters" | "delimiter" | "delimited" | "separator" | "separated")
        )
        || (next == Some("items")
            && (is_spoken_number_word(&prev)
                || prev.bytes().all(|b| b.is_ascii_digit())
                || matches!(prev.as_str(), "some" | "few" | "more" | "several" | "these")))
}

fn apply_newline_commands(text: &str) -> (String, bool) {
    if !NEWLINE_CMD.is_match(text) {
        return (text.to_owned(), false);
    }
    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    let mut changed = false;
    for caps in NEWLINE_CMD.captures_iter(text) {
        let full = caps.get(0).unwrap();
        if full.start() < pos {
            continue;
        }
        let cmd = caps.name("cmd").unwrap();
        let pre = caps.name("pre").unwrap();
        let post = caps.name("post").unwrap();
        let is_paragraph = cmd.as_str().to_ascii_lowercase().contains("paragraph");

        if is_inside_quotes_or_backticks(text, cmd.start(), cmd.end()) {
            continue;
        }

        let before = &text[..pre.start()];
        // A comma is a clear pause, so whatever came before it is finished.
        if !pre.as_str().contains(',')
            && new_line_is_a_noun(before, next_immediate_word(&text[cmd.end()..]).as_deref())
        {
            continue;
        }

        // Reject when preceded by determiners/quantifiers, except a counted label ("item one").
        let counted_label = split_last_plain_word(before).is_some_and(|(left, prev)| {
            prev == "one"
                && split_last_plain_word(left).is_some_and(|(_, label)| {
                    matches!(
                        label.as_str(),
                        "item" | "step" | "number" | "option" | "part" | "chapter" | "phase"
                            | "point" | "section" | "question" | "task" | "level" | "version"
                    )
                })
        });
        if let Some(prev) = prev_word_in_clause(before).filter(|_| !counted_label) {
            if matches!(
                prev.as_str(),
                "a" | "an"
                    | "the"
                    | "this"
                    | "that"
                    | "my"
                    | "your"
                    | "our"
                    | "one"
                    | "each"
                    | "every"
                    | "another"
                    | "next"
                    | "last"
                    | "same"
            ) {
                continue;
            }
        }

        // Reject when immediately followed by noun-complements.
        if let Some(next) = next_immediate_word(&text[cmd.end()..]) {
            if matches!(
                next.as_str(),
                "of" | "in"
                    | "for"
                    | "about"
                    | "character"
                    | "break"
                    | "is"
                    | "was"
                    | "are"
                    | "starts"
                    | "begins"
                    | "here"
                    | "there"
                    | "at"
                    | "to"
                    | "with"
                    | "from"
                    | "after"
                    | "before"
            ) {
                continue;
            }
        }

        let after_rest = &text[post.end()..];
        let trailing_period = after_rest.trim().is_empty() && post.as_str().contains('.');
        let consume_end = post.end();

        let left_slice = &text[pos..pre.start()];
        out.push_str(left_slice);
        if trailing_period {
            let left_trimmed = left_slice.trim_end();
            if !left_trimmed.is_empty() && !left_trimmed.ends_with(['.', '!', '?']) {
                out.push('.');
            }
        }
        if is_paragraph {
            out.push_str("\n\n");
        } else {
            out.push('\n');
        }
        changed = true;
        pos = consume_end;

        if is_paragraph {
            let rem = &text[pos..];
            if let Some(first_ch) = rem.chars().next() {
                if first_ch.is_lowercase() {
                    for uc in first_ch.to_uppercase() {
                        out.push(uc);
                    }
                    pos += first_ch.len_utf8();
                }
            }
        }
    }
    if !changed {
        return (text.to_owned(), false);
    }
    out.push_str(&text[pos..]);
    (out, true)
}

fn try_targeted_scratch_replacement(
    text: &str,
    sep_start: usize,
    repl_start: usize,
    has_comma_sep: bool,
    has_period_sep: bool,
) -> Option<String> {
    let pivot = PivotMatch {
        kind: PivotKind::ActuallyMakeThat,
        sep_start,
        repl_start,
        has_comma_sep,
        has_period_sep,
    };
    let sent_start = find_sentence_start(text, sep_start);
    let before_slice = &text[sent_start..sep_start];
    let before_tokens = tokenize_slice(before_slice, sent_start);
    if before_tokens.is_empty() {
        return None;
    }
    let last_before = *before_tokens.last().unwrap();
    if !text[last_before.end..sep_start].trim().is_empty() {
        return None;
    }
    let after_end = find_after_clause_end(text, repl_start);
    let after_slice = &text[repl_start..after_end];
    let after_tokens = tokenize_slice(after_slice, repl_start);
    if after_tokens.is_empty() {
        return None;
    }

    let max_repl = after_tokens.len().min(5);
    let max_target = before_tokens.len().min(5);
    let mut best: Option<(usize, usize)> = None;
    'search: for repl_len in (1..=max_repl).rev() {
        let repl = &after_tokens[..repl_len];
        let repl_is_full_clause = repl_len == after_tokens.len();
        if !repl_is_full_clause && !is_continuation_starter(after_tokens[repl_len].text) {
            continue;
        }
        for target_len in (1..=max_target).rev() {
            let target = &before_tokens[before_tokens.len() - target_len..];
            if spans_match(target, repl, pivot, before_tokens.len(), repl_is_full_clause) {
                best = Some((target_len, repl_len));
                break 'search;
            }
        }
    }
    let (target_len, repl_len) = best?;
    let target_start = before_tokens[before_tokens.len() - target_len].start;
    let repl_span_start = after_tokens[0].start;
    let repl_span_end = after_tokens[repl_len - 1].end;
    let mut replacement = text[repl_span_start..repl_span_end].to_owned();
    if target_len == before_tokens.len()
        && text[target_start..].chars().next().is_some_and(char::is_uppercase)
        && replacement.chars().next().is_some_and(char::is_lowercase)
    {
        replacement = capitalize_leading_word(&replacement);
    }
    let mut out = String::with_capacity(text.len());
    out.push_str(&text[..target_start]);
    out.push_str(&replacement);
    out.push_str(&text[repl_span_end..]);
    Some(out)
}

// Match the command across a pause, without merging ordinary sentences that start with "Delete".
pub(crate) fn starts_spoken_deletion(parts: &[String]) -> bool {
    let mut words = parts.iter().flat_map(|part| part.split_whitespace());
    let Some(verb) = words.next() else { return false };
    if !verb.eq_ignore_ascii_case("delete") && !verb.eq_ignore_ascii_case("scratch") {
        return false;
    }
    let Some(object) = words.next() else { return false };
    if !object.trim_end_matches(['.', '?', '!', ',', ';']).eq_ignore_ascii_case("that") {
        return false;
    }
    object.ends_with(['.', '?', '!', ',', ';']) || words.next().is_none()
}

// A speculative sentence break must not turn a protected phrase into a delete command.
pub(crate) fn blocks_spoken_deletion(before: &str) -> bool {
    matches!(prev_word_in_clause(before).as_deref(), Some(
        "to" | "don't" | "not" | "never" | "can" | "can't" | "cannot" | "could" | "should"
        | "would" | "will" | "won't" | "must" | "please" | "want" | "need" | "let's"
        | "you" | "we" | "i" | "they"
    ))
}

/// "I'll delete that", "let me scratch that", "will automatically delete that": the words are part
/// of the sentence. Only for speech without a pause; "I'll, scratch that, we'll" is a correction.
fn describes_a_deletion(before: &str, next: Option<&str>) -> bool {
    let Some((mut left, mut prev)) = split_last_plain_word(before) else {
        return false;
    };
    if matches!(
        prev.as_str(),
        "automatically" | "probably" | "definitely" | "certainly" | "actually" | "really"
            | "simply" | "usually" | "normally" | "eventually" | "finally" | "accidentally"
            | "permanently" | "manually" | "immediately" | "quickly" | "possibly" | "likely"
    ) {
        if blocks_spoken_deletion(left) {
            return true;
        }
        let Some(earlier) = split_last_plain_word(left) else {
            return false;
        };
        (left, prev) = earlier;
    }
    // "I'll scratch that I'm going to walk" starts over; "the cat might scratch that chair" does not.
    if prev.ends_with("'ll")
        || matches!(prev.as_str(), "might" | "gonna" | "wanna" | "gotta" | "lemme")
    {
        return !next.is_some_and(|word| {
            let pronoun = word.split('\'').next().unwrap_or_default();
            matches!(pronoun, "i" | "we" | "you" | "he" | "she" | "it" | "they" | "let" | "the")
                || is_imperative_starter_verb(word)
        });
    }
    // "I didn't scratch that I did send it" restarts the sentence; "I didn't scratch that." is one.
    if next.is_some_and(|word| word != "and") {
        return false;
    }
    let earlier = split_last_plain_word(left).map(|(_, word)| word).unwrap_or_default();
    match prev.as_str() {
        "rather" => true,
        // "Let me delete that" is prose, but "send it to me" can end right before a command.
        "me" | "him" | "her" | "them" | "us" => matches!(
            earlier.as_str(),
            "let" | "help" | "helps" | "helped" | "make" | "made" | "have" | "had"
                | "watch" | "watched" | "saw"
        ),
        "better" => {
            earlier.ends_with("'d") || matches!(earlier.as_str(), "had" | "you" | "we" | "i" | "they")
        }
        word => word.ends_with("'d") || word.ends_with("n't"),
    }
}

/// "from scratch that week", "a scratch that goes across", "scratch that itch": ordinary wording.
fn scratch_is_ordinary_wording(before: &str, after: &str) -> bool {
    let next = next_immediate_word(after);
    let next = next.as_deref().unwrap_or_default();
    if next == "itch" {
        return true;
    }
    // "Scratch that part out" and "scratch that idea." name a thing; "scratch that part two is on
    // Tuesday" starts over.
    if matches!(next, "part" | "surface" | "spot" | "idea" | "off" | "out") {
        let rest = &after.trim_start_matches([' ', '\t'])[next.len()..];
        if !rest.starts_with([' ', '\t'])
            || matches!(
                next_immediate_word(rest).as_deref(),
                Some("out" | "off" | "and" | "the" | "my" | "your" | "our" | "with" | "for" | "again")
            )
        {
            return true;
        }
    }
    let Some((left, prev)) = split_last_plain_word(before) else {
        return false;
    };
    if prev == "from" {
        return true;
    }
    // A mark on something: "a scratch that goes across", "a big scratch that runs along".
    let describes_a_mark = matches!(
        next,
        "goes" | "went" | "runs" | "ran" | "won't" | "looks" | "looked" | "needs" | "covers"
            | "came" | "happened" | "hurts" | "itches" | "bleeds" | "shows" | "keeps" | "stretches"
            | "extends" | "appeared" | "doesn't" | "didn't" | "wasn't" | "isn't"
    );
    let article = |word: &str| matches!(word, "a" | "an" | "the" | "this" | "one" | "another");
    if article(&prev) {
        return describes_a_mark || matches!(next, "is" | "was" | "has" | "had");
    }
    describes_a_mark && split_last_plain_word(left).is_some_and(|(_, word)| article(&word))
}

fn try_apply_one_scratch_command(text: &str) -> Option<String> {
    for caps in SCRATCH_CMD.captures_iter(text) {
        let sep = caps.name("sep")?;
        let cmd = caps.name("cmd")?;
        let after = caps.name("after")?;
        let is_delete = cmd.as_str().to_ascii_lowercase().starts_with("delete");

        if is_inside_quotes_or_backticks(text, cmd.start(), cmd.end()) {
            continue;
        }

        // Must have some spoken content before the command to scratch/delete.
        if !WORD.is_match(&text[..sep.start()]) {
            continue;
        }

        if blocks_spoken_deletion(&text[..cmd.start()]) {
            continue;
        }

        let sep_str = sep.as_str();
        let has_period_sep = sep_str.contains(['.', '!', '?']);
        let has_comma_sep = sep_str.contains([',', ';', '—']) || sep_str.contains('-');
        let remainder = &text[after.end()..];
        let at_end = remainder.trim().is_empty();
        let after_has_punct = after
            .as_str()
            .contains([',', '.', ';', '!', '?']);

        if !has_comma_sep && !has_period_sep {
            let before = &text[..cmd.start()];
            let next = next_immediate_word(remainder)
                .filter(|_| !after.as_str().contains(['.', '!', '?']));
            if describes_a_deletion(before, next.as_deref()) {
                continue;
            }
        }
        if !is_delete
            && scratch_is_ordinary_wording(&text[..cmd.start()], &text[cmd.end()..])
        {
            continue;
        }

        // Extra guard for `delete that`: reject demonstrative objects like "delete that file",
        // questions like "Did Bob delete that?", and mid-clause prose like "clicks delete that, it breaks."
        if is_delete {
            // A pause in a negative request can sound like a full stop.
            // Preserve explicit “Scratch that” after a completed sentence.
            let before = text[..sep.start()].trim_end();
            // "Go ahead and delete that" asks someone else to delete something.
            if !has_comma_sep
                && !has_period_sep
                && split_last_plain_word(before).is_some_and(|(left, word)| match word.as_str() {
                    "and" | "then" | "just" | "also" => true,
                    // "Okay now delete that", but not "send it now delete that".
                    "now" => split_last_plain_word(left).is_none_or(|(_, word)| {
                        matches!(word.as_str(), "okay" | "ok" | "so" | "and" | "alright")
                    }),
                    _ => false,
                })
            {
                continue;
            }
            // The same question may be decoded with a missing or misplaced "?".
            // An ambiguous final "delete that" must not erase the question.
            if at_end {
                let start = find_sentence_start(before, before.len());
                let mut clause = before[start..].split_whitespace();
                let lead = clause.next().unwrap_or_default().to_ascii_lowercase();
                if let Some(subject) = clause.next() {
                    let question = match lead.as_str() {
                        "when" | "which" | "whose" | "whom" => true,
                        // Will and May can be names in a completed statement.
                        "will" | "may" if has_period_sep => subject.starts_with(char::is_uppercase)
                            || matches!(subject, "you" | "he" | "she" | "it" | "they" | "we"
                                | "the" | "a" | "an" | "my" | "your" | "our" | "their" | "someone" | "anyone"),
                        _ => may_start_question(&lead),
                    };
                    if question {
                        continue;
                    }
                }
            }
            if after.as_str().contains('?') || prev_word_in_clause(before).is_some_and(|word| {
                matches!(word.as_str(), "not" | "never" | "cannot") || word.ends_with("n't")
            }) {
                continue;
            }
            if !at_end && !after_has_punct {
                let next = next_immediate_word(&text[cmd.end()..]).unwrap_or_default();
                let is_clause_restarter = matches!(
                    next.as_str(),
                    "i" | "i'm"
                        | "i'll"
                        | "i've"
                        | "i'd"
                        | "we"
                        | "we're"
                        | "we'll"
                        | "let's"
                        | "set"
                        | "send"
                        | "call"
                        | "make"
                        | "meet"
                        | "order"
                        | "book"
                        | "email"
                        | "put"
                        | "run"
                        | "check"
                        | "use"
                        | "add"
                        | "write"
                        | "tell"
                        | "ask"
                        | "try"
                        | "actually"
                );
                if !is_clause_restarter {
                    continue;
                }
            } else if !at_end && !has_comma_sep && !has_period_sep {
                continue;
            }
        }

        // 1. Try targeted self-correction span replacement first.
        if let Some(targeted) = try_targeted_scratch_replacement(
            text,
            sep.start(),
            after.end(),
            has_comma_sep,
            has_period_sep,
        ) {
            return Some(targeted);
        }

        // 2. Otherwise drop back to the last sentence boundary (. ! ? \n).
        let sent_start = find_sentence_start(text, sep.start());
        let dropped_segment = text[sent_start..sep.start()].trim_start();
        let was_capitalized = dropped_segment
            .chars()
            .next()
            .is_some_and(char::is_uppercase);
        let prefix = &text[..sent_start];
        let mut rest = remainder.trim_start().to_owned();
        if !rest.is_empty() && was_capitalized {
            rest = capitalize_leading_word(&rest);
        }

        let out = if prefix.trim().is_empty() {
            rest
        } else if rest.is_empty() {
            prefix.trim_end().to_owned()
        } else if prefix.ends_with('\n') {
            format!("{prefix}{rest}")
        } else {
            format!("{} {rest}", prefix.trim_end())
        };
        return Some(out);
    }
    None
}

pub(crate) fn apply_spoken_commands(raw: &str) -> (String, bool, bool, u32) {
    if raw.is_empty() || raw.len() > 2_000_000 {
        return (raw.to_owned(), false, false, 0);
    }
    let (mut current, mut changed) = apply_newline_commands(raw);
    let mut count = u32::from(changed);
    let mut scratch_applied = false;
    for _ in 0..16 {
        let Some(next) = try_apply_one_scratch_command(&current) else {
            break;
        };
        if next == current {
            break;
        }
        current = next;
        changed = true;
        scratch_applied = true;
        count = count.saturating_add(1);
        if current.trim().is_empty() {
            return (String::new(), true, true, count);
        }
    }
    let discarded = scratch_applied && current.trim().is_empty();
    (current, changed, discarded, count)
}

// Numbers on two lines are two numbers, so no spoken amount or time may cross a line break.
const SAME_LINE_SPACE: &str = r"[\s&&[^\r\n]]";

static SPOKEN_CURRENCY_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&concat!(
        r"(?i)\b(?P<num>(?:\d+(?:,\d{3})*(?:\.\d{2}|\s+(?:hundred|thousand))?|",
        r"(?:zero|one|two|three|four|five|six|seven|eight|nine|ten|",
        r"eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|",
        r"twenty|thirty|forty|fifty|sixty|seventy|eighty|ninety|hundred|thousand)(?:[\s-]+(?:and[\s-]+)?",
        r"(?:zero|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|thirteen|fourteen|",
        r"fifteen|sixteen|seventeen|eighteen|nineteen|twenty|thirty|forty|fifty|sixty|seventy|",
        r"eighty|ninety|hundred|thousand)){0,11}))",
        r"\s+(?P<unit>dollars?|euros?)",
        r"(?:\s+(?:and\s+)?(?P<cents>\d{1,2}|(?:one|two|three|four|five|six|seven|eight|nine|ten|",
        r"eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|",
        r"twenty|thirty|forty|fifty|sixty|seventy|eighty|ninety)(?:[\s-]+(?:one|two|three|four|",
        r"five|six|seven|eight|nine))?)\s+cents?)?\b"
    ).replace(r"\s", SAME_LINE_SPACE))
    .unwrap()
});

static SPOKEN_CENTS_ONLY_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&concat!(
        r"(?i)\b(?P<cents>\d{1,2}|(?:one|two|three|four|five|six|seven|eight|nine|ten|",
        r"eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|",
        r"twenty|thirty|forty|fifty|sixty|seventy|eighty|ninety)(?:[\s-]+(?:one|two|three|four|",
        r"five|six|seven|eight|nine))?)\s+cents?\b"
    ).replace(r"\s", SAME_LINE_SPACE))
    .unwrap()
});

static SPOKEN_TIME_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&concat!(
        r"(?i)\b(?P<hour>1[0-2]|0?[1-9]|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve)",
        r"(?:\s+(?P<min>(?:oh|o)[\s-]+(?:one|two|three|four|five|six|seven|eight|nine|[1-9])|",
        r"(?:ten|eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|",
        r"twenty|thirty|forty|fifty)(?:[\s-]+(?:one|two|three|four|five|six|seven|eight|nine))?|[0-5]\d))?",
        r"\s+(?P<meridiem>a\.m\.|p\.m\.|(?:am|pm)\b)"
    ).replace(r"\s", SAME_LINE_SPACE))
    .unwrap()
});

// A day or a scheduled event directly before "at", so "at three thirty" can only be a time.
static SCHEDULED_TIME_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&concat!(
        r"(?i)\b(?:(?:mon|tues|wednes|thurs|fri|satur|sun)day|today|tomorrow|tonight|morning|afternoon|evening",
        r"|meet(?:\s+(?:me|us))?|(?:meeting|appointment|train|flight|class|event)",
        r"(?:\s+(?:is|starts|begins|leaves|arrives|is\s+scheduled))?)\s+at\s+",
        r"(?P<time>(?P<hour>1[0-2]|0?[1-9]|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve)",
        r"\s+(?P<min>(?:oh|o)[\s-]+(?:one|two|three|four|five|six|seven|eight|nine|[1-9])|",
        r"(?:ten|eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|",
        r"twenty|thirty|forty|fifty)(?:[\s-]+(?:one|two|three|four|five|six|seven|eight|nine))?|[0-5]\d))\b"
    ).replace(r"\s", SAME_LINE_SPACE))
    .unwrap()
});

/// The time must end the clause or be followed by a word that cannot be counted or named by it.
/// "at three twenty people", "at 3 45 Main Street" and "at 3 45-8791" are not times.
fn ends_a_spoken_time(after: &str) -> bool {
    let mut chars = after.chars();
    match chars.next() {
        None | Some('\r' | '\n') => true,
        Some('.' | ',' | ';' | '!' | '?') => chars.next().is_none_or(char::is_whitespace),
        Some(' ' | '\t') => next_immediate_word(after).is_some_and(|word| {
            matches!(
                word.as_str(),
                "and" | "or" | "but" | "so" | "to" | "for" | "with" | "in" | "on" | "if" | "when" | "then"
                    | "because" | "instead" | "please" | "sharp" | "works" | "is" | "today" | "tomorrow" | "tonight"
            )
        }),
        _ => false,
    }
}

static SPOKEN_PERCENT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&concat!(
        r"(?i)\b(?P<num>(?:\d+(?:,\d{3})*(?:\.\d+)?|(?:zero|one|two|three|four|five|six|seven|eight|nine|ten|",
        r"eleven|twelve|thirteen|fourteen|fifteen|sixteen|seventeen|eighteen|nineteen|",
        r"twenty|thirty|forty|fifty|sixty|seventy|eighty|ninety|hundred)(?:[\s-]+(?:and[\s-]+)?",
        r"(?:zero|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|thirteen|fourteen|",
        r"fifteen|sixteen|seventeen|eighteen|nineteen|twenty|thirty|forty|fifty|sixty|seventy|",
        r"eighty|ninety|hundred)){0,4}))",
        r"(?:\s+point\s+(?P<frac>\d+|(?:zero|oh|one|two|three|four|five|six|seven|eight|nine)(?:\s+(?:zero|oh|one|two|three|four|five|six|seven|eight|nine)){0,3}))?",
        r"\s+(?:percent|per\s+cent)\b"
    ).replace(r"\s", SAME_LINE_SPACE))
    .unwrap()
});

fn parse_spoken_unit_word(w: &str) -> Option<u64> {
    match w {
        "zero" | "oh" | "o" => Some(0),
        "one" => Some(1),
        "two" => Some(2),
        "three" => Some(3),
        "four" => Some(4),
        "five" => Some(5),
        "six" => Some(6),
        "seven" => Some(7),
        "eight" => Some(8),
        "nine" => Some(9),
        "ten" => Some(10),
        "eleven" => Some(11),
        "twelve" => Some(12),
        "thirteen" => Some(13),
        "fourteen" => Some(14),
        "fifteen" => Some(15),
        "sixteen" => Some(16),
        "seventeen" => Some(17),
        "eighteen" => Some(18),
        "nineteen" => Some(19),
        "twenty" => Some(20),
        "thirty" => Some(30),
        "forty" => Some(40),
        "fifty" => Some(50),
        "sixty" => Some(60),
        "seventy" => Some(70),
        "eighty" => Some(80),
        "ninety" => Some(90),
        _ => None,
    }
}

fn is_spoken_number_word(word: &str) -> bool {
    parse_spoken_unit_word(word).is_some_and(|_| !matches!(word, "o" | "oh"))
        || matches!(word, "hundred" | "thousand" | "million" | "billion" | "trillion")
}

/// Reads one well-formed number ("two thousand five hundred", "a hundred and twenty" without the
/// article). Loose sequences such as "one fifty" or "twenty and thirty" are ambiguous: `None`.
fn parse_spoken_integer(raw: &str) -> Option<u64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let digits_only = trimmed.replace(',', "");
    if digits_only.bytes().all(|b| b.is_ascii_digit()) {
        return digits_only.parse::<u64>().ok();
    }
    let words: Vec<String> = trimmed
        .split(|c: char| c.is_whitespace() || c == '-')
        .filter(|part| !part.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let result = match words.iter().position(|word| word == "thousand") {
        Some(at) => {
            let thousands = if at == 0 { 1 } else { parse_spoken_below_thousand(&words[..at])? };
            let rest = match &words[at + 1..] {
                [] => 0,
                [and, rest @ ..] if and == "and" => parse_spoken_below_thousand(rest)?,
                rest => parse_spoken_below_thousand(rest)?,
            };
            thousands.checked_mul(1000)?.checked_add(rest)?
        }
        None => parse_spoken_below_thousand(&words)?,
    };
    (result <= 999_999).then_some(result)
}

/// "seven", "forty two", "three hundred and five", and "twenty five hundred".
fn parse_spoken_below_thousand(words: &[String]) -> Option<u64> {
    let below_hundred = |words: &[String]| -> Option<u64> {
        match words {
            [digits] if digits.bytes().all(|b| b.is_ascii_digit()) => digits.parse().ok(),
            [one] => parse_spoken_unit_word(one),
            [tens, unit] => {
                let (tens, unit) = (parse_spoken_unit_word(tens)?, parse_spoken_unit_word(unit)?);
                (tens >= 20 && (1..=9).contains(&unit)).then_some(tens + unit)
            }
            _ => None,
        }
    };
    let Some(at) = words.iter().position(|word| word == "hundred") else {
        return below_hundred(words);
    };
    let hundreds = if at == 0 { 1 } else { below_hundred(&words[..at])? };
    let rest = match &words[at + 1..] {
        [] => 0,
        [and, rest @ ..] if and == "and" => below_hundred(rest)?,
        rest => below_hundred(rest)?,
    };
    hundreds.checked_mul(100)?.checked_add(rest)
}

/// True when the text just before `start` belongs to the same number, so converting only the
/// matched tail would change the value ("12.50", "two point five", "five million two hundred").
fn continues_a_number(text: &str, start: usize) -> bool {
    let before = &text[..start];
    let mut chars = before.chars().rev();
    match chars.next() {
        Some('$' | '€' | '£') => return true,
        Some('.' | ',' | ':' | '/') if chars.next().is_some_and(|c| c.is_ascii_digit()) => {
            return true;
        }
        _ => {}
    }
    let has_digits = text[start..].starts_with(|c: char| c.is_ascii_digit());
    split_last_plain_word(before).is_some_and(|(left, word)| {
        if word == "point" {
            return ends_before_a_decimal_point(left);
        }
        // "two 50 dollar gift cards" is a count and a price, "five million 200 thousand" is not.
        if has_digits {
            matches!(word.as_str(), "hundred" | "thousand" | "million" | "billion" | "trillion")
        } else {
            is_spoken_number_word(&word)
        }
    })
}

/// "two point ..." and "was point ..." are decimals. "At one point" and "my main point" are not.
fn ends_before_a_decimal_point(left: &str) -> bool {
    let Some((earlier, word)) = split_last_plain_word(left) else {
        return true;
    };
    if word == "one" {
        return !split_last_plain_word(earlier).is_some_and(|(_, word)| word == "at");
    }
    is_spoken_number_word(&word)
        || word.bytes().all(|b| b.is_ascii_digit())
        || matches!(
            word.as_str(),
            "oh" | "a" | "is" | "was" | "by" | "at" | "of" | "to" | "only" | "just" | "about"
                | "around" | "than" | "and"
        )
}

/// "ten to fifteen thousand dollars", "five or ten dollars", "5-10 dollars".
fn ends_a_spoken_range(text: &str, start: usize) -> bool {
    let is_number = |word: &str| {
        is_spoken_number_word(word) || word.starts_with(|c: char| c.is_ascii_digit())
    };
    let before = &text[..start];
    if let Some(left) = before.strip_suffix(['-', '–']) {
        return left.ends_with(char::is_alphanumeric);
    }
    split_last_plain_word(before).is_some_and(|(left, link)| {
        // "$5 or ten dollars" already names the first amount in full.
        matches!(link.as_str(), "to" | "or" | "and" | "through")
            && split_last_plain_word(left).is_some_and(|(earlier, word)| {
                is_number(&word) && !earlier.ends_with(['$', '€', '£'])
            })
    })
}

/// "few hundred", "couple thousand", "half a thousand": a bare magnitude with an unspoken count.
fn has_vague_count(before: &str) -> bool {
    let vague = |word: &str| {
        matches!(
            word,
            "few" | "several" | "couple" | "of" | "many" | "some" | "half" | "quarter" | "dozen"
        ) || word.ends_with(|c: char| c.is_ascii_digit())
    };
    split_last_plain_word(before).is_some_and(|(left, word)| {
        vague(&word)
            || (word == "a" && split_last_plain_word(left).is_some_and(|(_, word)| vague(&word)))
    })
}

fn parse_spoken_minute(raw: &str) -> Option<u32> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.bytes().all(|b| b.is_ascii_digit()) {
        let m = trimmed.parse::<u32>().ok()?;
        return (m < 60).then_some(m);
    }
    let parts: Vec<String> = trimmed
        .split(|c: char| c.is_whitespace() || c == '-')
        .filter(|p| !p.is_empty())
        .map(|p| p.to_ascii_lowercase())
        .collect();
    if parts.len() == 2 && matches!(parts[0].as_str(), "oh" | "o") {
        let d = parts[1]
            .parse::<u64>()
            .ok()
            .or_else(|| parse_spoken_unit_word(&parts[1]))?;
        return (1..=9).contains(&d).then_some(d as u32);
    }
    let v = parse_spoken_integer(trimmed)?;
    (v < 60).then_some(v as u32)
}

fn parse_spoken_frac_digits(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return (!trimmed.is_empty()).then(|| trimmed.to_owned());
    }
    let mut out = String::new();
    for part in trimmed.split_whitespace() {
        let lower = part.to_ascii_lowercase();
        let d = parse_spoken_unit_word(&lower)?;
        if d > 9 {
            return None;
        }
        out.push(char::from(b'0' + d as u8));
    }
    (!out.is_empty()).then_some(out)
}

pub(crate) fn format_grouped_u64(n: u64) -> String {
    let s = n.to_string();
    if s.len() <= 3 {
        return s;
    }
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (idx, ch) in s.chars().enumerate() {
        if idx > 0 && (s.len() - idx) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn collect_vocab_ranges_from_entries(text: &str, vocab_entries: &[String]) -> Vec<(usize, usize)> {
    let mut vocab_ranges = Vec::new();
    for term in vocab_entries {
        if term.is_empty() {
            continue;
        }
        let pat = build_exact_vocab_pattern(term);
        if let Ok(re) = Regex::new(&pat) {
            for m in re.find_iter(text) {
                if has_whole_word_boundaries(text, m.start(), m.end()) {
                    vocab_ranges.push((m.start(), m.end()));
                }
            }
        }
    }
    vocab_ranges
}

pub(crate) fn collect_vocab_ranges(text: &str, vocabulary: &str) -> Vec<(usize, usize)> {
    if text.is_empty() || vocabulary.trim().is_empty() {
        return Vec::new();
    }
    let vocab_entries = crate::storage::vocab_words(vocabulary);
    collect_vocab_ranges_from_entries(text, &vocab_entries)
}

/// Collects byte spans for inline/fenced code, URLs, and emails (without `TECHNICAL` identifiers
/// like `main.rs` or `snake_case`, which Vibe Coding intentionally resolves).
pub(crate) fn collect_code_url_email_ranges(text: &str) -> Vec<(usize, usize)> {
    let mut ranges = inline_code_full_ranges(text);
    for m in FENCED_CODE.find_iter(text) {
        ranges.push((m.start(), m.end()));
    }
    for m in URL_SPAN.find_iter(text) {
        ranges.push((m.start(), m.end()));
    }
    for m in EMAIL_SPAN.find_iter(text) {
        ranges.push((m.start(), m.end()));
    }
    ranges
}

pub(crate) fn collect_protected_ranges(text: &str) -> Vec<(usize, usize)> {
    let mut ranges = collect_code_url_email_ranges(text);
    for (s, e, val) in technical_literal_matches(text) {
        if !is_standard_dot_abbrev_with_dot(text, e, val) {
            ranges.push((s, e));
        }
    }
    ranges.retain(|&(s, e)| s < e);
    ranges.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let mut merged: Vec<(usize, usize)> = Vec::with_capacity(ranges.len());
    for (s, e) in ranges {
        if let Some(last) = merged.last_mut() {
            if s <= last.1 {
                last.1 = last.1.max(e);
                continue;
            }
        }
        merged.push((s, e));
    }
    merged
}

pub(crate) fn range_overlaps_protected(ranges: &[(usize, usize)], start: usize, end: usize) -> bool {
    start < end && ranges.iter().any(|&(rs, re)| start < re && end > rs)
}

pub(crate) fn is_protected_span(text: &str, protected: &[(usize, usize)], s: usize, e: usize) -> bool {
    is_inside_quotes_or_backticks(text, s, e) || range_overlaps_protected(protected, s, e)
}

/// Deterministically normalizes spoken currency (`"twenty five dollars"` -> `"$25"`,
/// `"twelve dollars and fifty cents"` -> `"$12.50"`), spoken times (`"three thirty pm"` ->
/// `"3:30 PM"`, `"three oh five am"` -> `"3:05 AM"`), and spoken percentages
/// (`"fifty percent"` -> `"50%"`, `"two point five percent"` -> `"2.5%"`).
///
/// Strictly skips matches inside quotes, inline/fenced code, URLs, emails, and technical literals.
/// Returns `(normalized_text, changed)`.
fn normalize_spoken_numbers_and_currency(text: &str) -> (String, bool) {
    if text.is_empty() || text.len() > 2_000_000 {
        return (text.to_owned(), false);
    }

    let protected = collect_protected_ranges(text);
    let mut replacements: Vec<(usize, usize, String)> = Vec::new();
    let overlaps_existing = |reps: &[(usize, usize, String)], s: usize, e: usize| {
        reps.iter().any(|(rs, re, _)| s < *re && e > *rs)
    };

    // 1. Spoken currency ("twenty five dollars", "twelve dollars and fifty cents", "fifty euros").
    for caps in SPOKEN_CURRENCY_RE.captures_iter(text) {
        let Some(full) = caps.get(0) else { continue };
        let (mut s, e) = (full.start(), full.end());
        if is_protected_span(text, &protected, s, e) || overlaps_existing(&replacements, s, e) {
            continue;
        }
        let mut num = caps.name("num").map_or("", |m| m.as_str());
        let plural = caps.name("unit").is_some_and(|m| m.as_str().to_ascii_lowercase().ends_with('s'));
        // "two hundred 50 dollar tickets" is a count of $50 tickets.
        let counted_price = !plural
            && num.starts_with(|c: char| c.is_ascii_digit())
            && split_last_plain_word(&text[..s])
                .is_some_and(|(_, word)| matches!(word.as_str(), "hundred" | "thousand"));
        if (continues_a_number(text, s) && !counted_price)
            || ends_a_spoken_range(text, s)
            || text[e..].starts_with(['\'', '’'])
        {
            continue;
        }
        // "5 hundred dollar bills" counts $100 bills; "a 5 thousand dollar laptop" is one price.
        if let Some((_, magnitude)) = num.rsplit_once(char::is_whitespace).filter(|(count, _)| {
            !plural && count.starts_with(|c: char| c.is_ascii_digit())
        }) {
            let one_item = split_last_plain_word(&text[..s]).is_some_and(|(_, word)| {
                matches!(word.as_str(), "a" | "an" | "another")
                    || (matches!(word.as_str(), "the" | "this" | "that" | "my")
                        && !next_immediate_word(&text[e..]).is_some_and(|item| item.ends_with('s')))
            });
            if !one_item {
                s += num.len() - magnitude.len();
                num = magnitude;
            }
        }
        let (whole, decimals) = num.split_once('.').map_or((num, None), |(w, d)| (w, Some(d)));
        let Some(amount) = parse_spoken_integer(whole) else {
            continue;
        };
        let unit = caps
            .name("unit")
            .map_or("", |m| m.as_str())
            .to_ascii_lowercase();
        let sym = if unit.starts_with("euro") { "€" } else { "$" };
        let starts_with_magnitude = num
            .split(|c: char| c.is_whitespace() || c == '-')
            .next()
            .is_some_and(|w| w.eq_ignore_ascii_case("hundred") || w.eq_ignore_ascii_case("thousand"));
        if starts_with_magnitude {
            // "some hundred dollars" is vague, "some hundred dollar bills" are $100 bills.
            if plural && has_vague_count(&text[..s]) {
                continue;
            }
            // "a hundred dollars" is "$100", but "a hundred dollar bill" is "a $100 bill".
            if plural {
                // The "A" in "Plan A hundred dollars" is a name.
                if let Some((left, _)) = split_last_plain_word(&text[..s]).filter(|(left, word)| {
                    word == "a"
                        && (text[left.len()..].starts_with('a') || prev_word_in_clause(left).is_none())
                }) {
                    s = left.len();
                }
            }
        }
        if let Some(cents) = caps.name("cents") {
            // An unreadable cents part must not be dropped from the amount.
            let Some(c) = parse_spoken_integer(cents.as_str())
                .filter(|&c| c < 100 && decimals.is_none())
            else {
                continue;
            };
            replacements.push((s, e, format!("{sym}{}.{c:02}", format_grouped_u64(amount))));
        } else if let Some(decimals) = decimals {
            replacements.push((s, e, format!("{sym}{}.{decimals}", format_grouped_u64(amount))));
        } else {
            replacements.push((s, e, format!("{sym}{}", format_grouped_u64(amount))));
        }
    }

    // 2. Standalone spoken cents ("fifty cents" -> "$0.50").
    for caps in SPOKEN_CENTS_ONLY_RE.captures_iter(text) {
        let Some(full) = caps.get(0) else { continue };
        let (s, e) = (full.start(), full.end());
        if is_protected_span(text, &protected, s, e) || overlaps_existing(&replacements, s, e) {
            continue;
        }
        let Some(c) = caps
            .name("cents")
            .and_then(|m| parse_spoken_integer(m.as_str()))
        else {
            continue;
        };
        // "my two cents" is an opinion and "50 Cent" is a name.
        let owned = split_last_plain_word(&text[..s]).is_some_and(|(_, word)| {
            matches!(word.as_str(), "my" | "your" | "his" | "her" | "our" | "their")
                || word.ends_with("'s")
        });
        if !(1..=99).contains(&c)
            || continues_a_number(text, s)
            || ends_a_spoken_range(text, s)
            || (c == 2 && owned)
            || full.as_str().ends_with("Cent")
            || text[e..].starts_with(['\'', '’'])
        {
            continue;
        }
        replacements.push((s, e, format!("$0.{c:02}")));
    }

    // 3. Spoken times ("three thirty pm" -> "3:30 PM", "three oh five am" -> "3:05 AM").
    for caps in SPOKEN_TIME_RE.captures_iter(text) {
        let Some(full) = caps.get(0) else { continue };
        let (s, e) = (full.start(), full.end());
        if text[e..].chars().next().is_some_and(char::is_alphanumeric) {
            continue;
        }
        if is_protected_span(text, &protected, s, e) || overlaps_existing(&replacements, s, e) {
            continue;
        }
        let hour_raw = caps.name("hour").map_or("", |m| m.as_str());
        let Some(hour) = parse_spoken_integer(hour_raw)
            .filter(|&h| (1..=12).contains(&h))
        else {
            continue;
        };
        let meridiem_raw = caps.name("meridiem").map_or("", |m| m.as_str());
        let prev = split_last_plain_word(&text[..s]).map(|(_, word)| word);
        let prev = prev.as_deref().unwrap_or_default();
        // The "10 pm" in "1:10 pm" is a minute, so only the letters change.
        if text[..s].strip_suffix(':').is_some_and(|hour| hour.ends_with(|c: char| c.is_ascii_digit()))
            && hour_raw.len() == 2
            && hour_raw.bytes().all(|b| b.is_ascii_digit())
            && caps.name("min").is_none()
            && matches!(meridiem_raw, "am" | "pm")
        {
            replacements.push((s, e, format!("{hour_raw} {}", meridiem_raw.to_uppercase())));
            continue;
        }
        // "twenty three pm" is not "twenty 3 PM".
        if text[..s].ends_with([':', '.'])
            || matches!(prev, "twenty" | "thirty" | "forty" | "fifty" | "sixty" | "seventy" | "eighty" | "ninety")
        {
            continue;
        }
        // "Which one am I supposed to use?" is a question, not one o'clock.
        if meridiem_raw.eq_ignore_ascii_case("am")
            && hour_raw.eq_ignore_ascii_case("one")
            && caps.name("min").is_none()
            && next_immediate_word(&text[e..]).as_deref() == Some("i")
            && matches!(prev, "which" | "no" | "the" | "only" | "that" | "this")
        {
            continue;
        }
        let meridiem = if meridiem_raw.to_ascii_lowercase().starts_with('a') {
            "AM"
        } else {
            "PM"
        };
        // If original ended with `a.m.` / `p.m.` at the end of a sentence, keep one trailing period.
        let keep_sentence_dot = meridiem_raw.ends_with('.') && {
            let rest = text[e..].trim_start();
            rest.is_empty() || rest.chars().next().is_some_and(char::is_uppercase)
        };
        let suffix = if keep_sentence_dot { "." } else { "" };
        let formatted = if let Some(min_m) = caps.name("min") {
            let Some(min) = parse_spoken_minute(min_m.as_str()) else {
                continue;
            };
            format!("{hour}:{min:02} {meridiem}{suffix}")
        } else {
            format!("{hour} {meridiem}{suffix}")
        };
        if formatted != &text[s..e] {
            replacements.push((s, e, formatted));
        }
    }

    // 3b. Scheduled times without AM or PM ("Thursday at three forty-five" -> "Thursday at 3:45").
    for caps in SCHEDULED_TIME_RE.captures_iter(text) {
        let (Some(time), Some(hour), Some(min)) = (caps.name("time"), caps.name("hour"), caps.name("min")) else {
            continue;
        };
        let (s, e) = (time.start(), time.end());
        // "Closed Thursday at three forty" and "weighed in this morning at one fifty-five" are amounts.
        let clause = text[..s].rsplit(['.', '!', '?', '\n']).next().unwrap_or_default().to_lowercase();
        let amount = clause.split(|c: char| !c.is_alphanumeric()).any(|word| {
            matches!(
                word,
                "price" | "prices" | "priced" | "stock" | "stocks" | "shares" | "traded" | "trading"
                    | "closed" | "gas" | "sold" | "bought" | "cost" | "costs" | "paid" | "bid" | "benched"
                    | "weigh" | "weighed" | "weight" | "measured" | "tested" | "scored" | "score"
                    | "temperature" | "fever" | "pressure" | "sugar" | "ratio" | "budget" | "valued"
                    | "glucose" | "cholesterol" | "pulse" | "bpm" | "oxygen" | "rates" | "bitcoin" | "peaked"
                    | "deadlifted" | "squatted" | "weighs" | "weighing"
            )
        }) || clause.contains("heart rate");
        if amount
            || !ends_a_spoken_time(&text[e..])
            || is_protected_span(text, &protected, s, e)
            || overlaps_existing(&replacements, s, e)
        {
            continue;
        }
        if let (Some(hour), Some(min)) = (parse_spoken_integer(hour.as_str()), parse_spoken_minute(min.as_str())) {
            replacements.push((s, e, format!("{hour}:{min:02}")));
        }
    }

    // 4. Spoken percentages ("fifty percent" -> "50%", "two point five percent" -> "2.5%").
    for caps in SPOKEN_PERCENT_RE.captures_iter(text) {
        let Some(full) = caps.get(0) else { continue };
        let (s, e) = (full.start(), full.end());
        if is_protected_span(text, &protected, s, e) || overlaps_existing(&replacements, s, e) {
            continue;
        }
        let Some(num_str) = caps.name("num").map(|m| m.as_str()) else {
            continue;
        };
        // "At one point 50 percent" is half, not 1.50%.
        if let Some(frac) = caps.name("frac").filter(|frac| {
            frac.as_str().len() >= 2
                && frac.as_str().bytes().all(|b| b.is_ascii_digit())
                && num_str.eq_ignore_ascii_case("one")
                // "The rate is at one point 75 percent" is a rate, so "at" must open the clause.
                && split_last_plain_word(&text[..s]).is_some_and(|(left, word)| {
                    word == "at"
                        && split_last_plain_word(left).is_none_or(|(_, word)| {
                            matches!(word.as_str(), "and" | "but" | "so" | "because" | "that" | "then")
                        })
                })
        }) {
            replacements.push((frac.start(), e, format!("{}%", frac.as_str())));
            continue;
        }
        let has_digits = num_str.starts_with(|c: char| c.is_ascii_digit());
        let starts_with_hundred = num_str
            .get(..7)
            .is_some_and(|word| word.eq_ignore_ascii_case("hundred"));
        // "a hundred percent" reads correctly in words both before a noun and on its own.
        let counted = split_last_plain_word(&text[..s])
            .is_some_and(|(_, word)| word == "a" || has_vague_count(&text[..s]));
        if continues_a_number(text, s)
            || (!has_digits && ends_a_spoken_range(text, s))
            || (starts_with_hundred && counted)
        {
            continue;
        }
        let formatted = if has_digits && caps.name("frac").is_none() {
            format!("{num_str}%")
        } else {
            let Some(whole) = parse_spoken_integer(num_str) else {
                continue;
            };
            if let Some(frac_m) = caps.name("frac") {
                let Some(frac) = parse_spoken_frac_digits(frac_m.as_str()) else {
                    continue;
                };
                format!("{whole}.{frac}%")
            } else {
                format!("{whole}%")
            }
        };
        if formatted != &text[s..e] {
            replacements.push((s, e, formatted));
        }
    }

    if replacements.is_empty() {
        return (text.to_owned(), false);
    }

    replacements.sort_by_key(|&(s, _, _)| s);
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0usize;
    let mut changed = false;
    for (s, e, repl) in replacements {
        if s < cursor {
            continue;
        }
        out.push_str(&text[cursor..s]);
        if &text[s..e] != repl.as_str() {
            changed = true;
        }
        out.push_str(&repl);
        cursor = e;
    }
    out.push_str(&text[cursor..]);
    (out, changed)
}

#[cfg(test)]
mod list_tests {
    use super::*;

    #[test]
    fn explicit_lists_match_the_current_reference() {
        for (spoken, expected) in [
            (
                "I need a shopping list with 4 items, 2 apples, 3 bananas, 1 carton of milk, and 6 eggs",
                "I need a shopping list with 4 items,\n- 2 apples\n- 3 bananas\n- 1 carton of milk\n- and 6 eggs",
            ),
            (
                "Make a grocery list: apples, pears, mac and cheese.",
                "Make a grocery list:\n- apples\n- pears\n- mac and cheese.",
            ),
            (
                "Make a numbered list First, wash. Second, dry. Third, put everything away. Keep this sentence.",
                "Make a numbered list\n1. First, wash.\n2. Second, dry.\n3. Third, put everything away.\n\n Keep this sentence.",
            ),
            (
                "Make a letter list of three options. Take the bus, ride a bicycle, or walk.",
                "Make a letter list of three options.\nA. Take the bus\nB. ride a bicycle\nC. or walk.",
            ),
            (
                "I need a shopping list with three items or so. It’s going to be café apples, pears, and milk.",
                "I need a shopping list with three items or so.\nIt’s going to be\n- café apples\n- pears\n- and milk.",
            ),
            (
                "I need a shopping list with three items: apples, bananas, and milk. Oh, and some ice cream. Keep the receipt.",
                "I need a shopping list with three items:\n- apples\n- bananas\n- and milk.\n- Oh, and some ice cream.\n\n Keep the receipt.",
            ),
        ] {
            assert_eq!(spoken_list(spoken, "").as_deref(), Some(expected), "{spoken}");
            assert_eq!(spoken_list(expected, ""), None, "{expected}");
        }
    }

    #[test]
    fn explicit_lists_leave_ambiguous_or_technical_dictation_alone() {
        for raw in [
            "She said make a shopping list: apples, bananas, milk.",
            "I don’t want to make a shopping list: apples, bananas, milk.",
            "I need a shopping list with three items or four apples, bananas, milk.",
            "Make a shopping list with four items apples, bananas, pears and",
            "I need a shopping list with three items. The items were apples, bananas, milk.",
            "Make a numbered list First, wash Third, dry",
            "Make a numbered list First, wash Second, discuss the term third, before leaving.",
            "Make a shopping list with three items: apples, bananas, scratch that pears, and milk.",
            "Make a shopping list with three items: apples, bananas. Oh, and bread.",
            r"Make a shopping list: apples, C:\work\cart.txt, milk.",
        ] {
            assert_eq!(spoken_list(raw, ""), None, "{raw}");
        }
    }

    #[test]
    fn self_corrections_resolve_natural_spoken_pivots() {
        for (raw, expected) in [
            // Required core examples
            ("Let's meet at 4 PM, actually 3 PM", "Let's meet at 3 PM"),
            (
                "Let's meet at 4 PM, actually make that 3 PM",
                "Let's meet at 3 PM",
            ),
            (
                "Send it on Tuesday, no wait Wednesday",
                "Send it on Wednesday",
            ),
            ("Order 5 boxes, make that 8 boxes", "Order 8 boxes"),
            ("Call Alex, I mean Jordan", "Call Jordan"),
            // Additional pivot variants & punctuation
            (
                "Send it on Tuesday, no, wait, Wednesday.",
                "Send it on Wednesday.",
            ),
            (
                "Send it on Tuesday, wait no, Wednesday.",
                "Send it on Wednesday.",
            ),
            ("Call Alex, sorry, Jordan!", "Call Jordan!"),
            (
                "Let's meet at 4 PM. Actually make that 3 PM.",
                "Let's meet at 3 PM.",
            ),
            (
                "Let's meet at 4 PM, actually at 3 PM, in room 2.",
                "Let's meet at 3 PM, in room 2.",
            ),
            (
                "Send it on Tuesday, no wait Wednesday at noon.",
                "Send it on Wednesday at noon.",
            ),
            (
                "Order 1 box, make that 3 boxes, please.",
                "Order 3 boxes, please.",
            ),
            (
                "Order 5 big boxes, make that 8 big boxes.",
                "Order 8 big boxes.",
            ),
            ("Five boxes, make that eight boxes.", "Eight boxes."),
            ("Call Alex, I mean Jordan Lee.", "Call Jordan Lee."),
            ("Call Alex Smith, I mean Jordan Lee.", "Call Jordan Lee."),
            (
                "Meet at 2 PM, no wait 3 PM, actually make that 4 PM.",
                "Meet at 4 PM.",
            ),
            (
                "Book it for March 5, actually April 8.",
                "Book it for April 8.",
            ),
            ("Pay $50, make that $75.", "Pay $75."),
            ("Turn left, wait no, right.", "Turn right."),
            ("Pick up apples, sorry, oranges.", "Pick up oranges."),
            (
                "Email alice@example.com, sorry, bob@example.com.",
                "Email bob@example.com.",
            ),
            (
                "Buy the red shirt, no wait, the blue shirt.",
                "Buy the blue shirt.",
            ),
            (
                "Meet at 4 PM, actually 3 PM. Call Alex, I mean Jordan.",
                "Meet at 3 PM. Call Jordan.",
            ),
        ] {
            assert_eq!(apply_self_corrections(raw), expected, "{raw}");
        }
    }

    #[test]
    fn repeated_spoken_digits_are_not_stutters() {
        use crate::storage::Style;
        for style in [Style::Clean, Style::Tighten] {
            for (raw, bad) in [
                ("Ticket number one.", "Ticket number one one."),
                ("Ticket number zero, zero, one.", "Ticket number zero, one."),
                ("Ticket number zero zero one.", "Ticket number zero one."),
                ("Ticket number seven seven seven seven or eight.", "Ticket number seven or eight."),
                ("The code is nine nine one.", "The code is nine one."),
            ] {
                let p = prepare_dictation_for_delivery(raw, "", &[], true);
                assert!(!p.is_safe_output_for_style(bad, style, &[]), "{raw} {style:?}");
                assert!(p.is_safe_output_for_style(raw, style, &[]), "{raw} {style:?}");
            }
        }
    }

    #[test]
    fn spoken_identifiers_require_the_label_and_the_whole_digit_sequence() {
        for (raw, expected) in [
            ("Garage code is four eight one nine. Love you.", "Garage code is 4819. Love you."),
            ("We got invoice number eight eight four one, but it's late.", "We got invoice number 8841, but it's late."),
            ("The reference number is AB seven seven three nine", "The reference number is AB7739"),
            ("Use report number ER dash three three one two.", "Use report number ER-3312."),
            ("Ticket number zero zero one nine.", "Ticket number 0019."),
            ("Ticket number ZERO one two three four.", "Ticket number 01234."),
        ] {
            let prep = prepare_dictation_for_delivery(raw, "", &[], true);
            assert_eq!(prep.corrected, expected, "{raw}");
            assert!(prep.locally_edited);
            assert_eq!(prepare_dictation_for_delivery(raw, "", &[], false).corrected, raw);
        }
        for raw in [
            "She said \"garage code is one two three four. Love you.\"",
            "Garage code is OH one two three four.", "Ticket number DASH one two three four.",
            "Send four eight one nine.", "Ticket number one two three.",
            "Garage code is one two three four five hundred.", "Invoice number one two three four point five.",
            "Ticket number AB three three 1, 2.", "Ticket number seven seven seven seven or eight.",
            "Ticket number one two three four, five.", "Ticket number one two three four three 7.",
            "Garage code is one two three four\nfive", "Ticket number one two three four five six seven eight nine zero one two three.",
            "Ticket number one two three four?", "Do not edit `ticket number one two three four`.",
            "She said \"garage code is one two three four.\"", "Ticket number one two three four-inch labels.",
            "Ticket number one two three four, sorry, five.", "Ticket number one two three four / five.",
        ] {
            assert_eq!(prepare_dictation_for_delivery(raw, "", &[], true).corrected, raw, "{raw}");
        }
    }

    #[test]
    fn repeated_recipient_or_ticket_requires_a_complete_self_correction() {
        for (raw, expected) in [
            ("Call Ben, sorry, call Priya.", "Call Priya."),
            ("Call Ben Sorry, call Priya.", "Call Priya."),
            ("Please text Maya sorry, text Clara.", "Please text Clara."),
            ("Please email Mira, no wait, email Lena.", "Please email Lena."),
            ("Text Maya. Sorry, text Clara.", "Text Clara."),
            ("Use ticket 0019, sorry, ticket 0082.", "Use ticket 0082."),
            ("Yes, let's no let's wait on that", "Let's wait on that"),
        ] {
            assert_eq!(apply_self_corrections_counted(raw, true), (expected.into(), 1), "{raw}");
            assert_eq!(apply_self_corrections_counted(raw, false), (raw.into(), 0), "{raw}");
        }
        for raw in [
            "Don't call Ben. Sorry, Call Priya.", "Call Ben, sorry, Call Priya or Max.",
            "Don't use Ticket 0019, sorry, Ticket 0082.",
            "Call Ben sorry, call Later.", "Call Ben sorry, call Back.", "Text Lea sorry, text Again.",
            "Call Ben Sorry, call Priya?", "Call Ben sorry, text Priya.",
            "Don't call Ben sorry, call Priya.", "Call Ben sorry, call Priya too.",
            "I am sorry, call Priya.", "Use version 2 sorry, version 3.",
            "Call Ben sorry, call Priya or Max.", "Call Ben\nsorry, call Priya.",
            "Call Ben, sorry, call Priya?", "Don't call Ben, sorry, call Priya.",
            "Call Ben, sorry, call Priya too.", "Call Ben, sorry, call Priya, then Ben.",
            "Call Ben, sorry, call Priya instead of Mia.", "Call Ben, sorry, call Priya or Max.",
            "Call Ben, sorry, Text Priya.", "Call Ben Smith, sorry, Call Priya or Max.",
            "Call Ben, sorry, text Priya.", "Call Ben, sorry, call\nPriya.",
            "I can call Ben, sorry, call Priya.", "Call Ben, sorry, call Priya's office.",
            "Use ticket 0019, sorry, ticket 0082 or 0090.", "Use ticket 1795, sorry, ticket 1800?",
            "Yes, let's no let's wait?", "Yes, let's not go, let's wait.",
        ] {
            assert_eq!(apply_self_corrections_counted(raw, true), (raw.into(), 0), "{raw}");
        }
    }

    #[test]
    fn self_corrections_repeated_numeric_labels_require_cleanup() {
        for (raw, expected) in [
            (
                "Upgrade the project to Node 20, sorry, Node 22, and update the config.",
                "Upgrade the project to Node 22, and update the config.",
            ),
            (
                "Use version 1.4, make that version 1.5.",
                "Use version 1.5.",
            ),
            (
                "It's this Saturday, starting at 9, sorry, starting at 10 at the garden.",
                "It's this Saturday, starting at 10 at the garden.",
            ),
            (
                "He's coming Tuesday the 14th. No wait, Wednesday the 15th to finish up.",
                "He's coming Wednesday the 15th to finish up.",
            ),
        ] {
            let on = prepare_dictation_for_delivery(raw, "", &[], true);
            assert_eq!(on.corrected, expected, "{raw}");
            assert_eq!(on.fixes.corrections, 1);
            assert!(on.self_corrected);
            let off = prepare_dictation_for_delivery(raw, "", &[], false);
            assert_eq!(off.corrected, raw, "{raw}");
            assert!(!off.self_corrected);
        }
    }

    #[test]
    fn self_corrections_do_not_consume_clarifying_questions() {
        for raw in [
            "Use Node 20. Sorry, Node 22?",
            "Use Node 20. Sorry, Node 22, right?",
            "The meeting is starting at 9. Sorry, starting at 10?",
            "He's coming Tuesday the 14th. No wait, Wednesday the 15th?",
            "The deadline is May 3. Sorry, June 4?",
            "The deadline is Monday. Sorry, Tuesday?",
            "We meet Thursday. Actually, we meet Friday?",
            "Call Alex. Sorry, Jordan?",
        ] {
            for cleanup in [true, false] {
                let (corrected, count) = apply_self_corrections_counted(raw, cleanup);
                assert_eq!(corrected, raw, "{raw}");
                assert_eq!(count, 0, "{raw}");
            }
        }
        let (corrected, count) = apply_self_corrections_counted(
            "Use Node 20. Sorry, Node 22. Can you help?", true,
        );
        assert_eq!(corrected, "Use Node 22. Can you help?");
        assert_eq!(count, 1);
    }

    #[test]
    fn self_corrections_do_not_merge_separate_lines() {
        for raw in [
            "Use Node 20.\n\nSorry, Node 22.",
            "Use version 4.1.\r\nSorry, version 4.2.",
            "He's coming Tuesday the 14th.\nNo wait, Wednesday the 15th.",
            "The deadline is May 3. Sorry,\nJune 4.",
            "Meet Thursday.\nActually, meet Friday.",
            "Call Alex,\nI mean Jordan.",
        ] {
            for cleanup in [true, false] {
                let (corrected, count) = apply_self_corrections_counted(raw, cleanup);
                assert_eq!(corrected, raw, "{raw}");
                assert_eq!(count, 0, "{raw}");
            }
        }
    }

    #[test]
    fn self_corrections_keep_alternatives_after_clause_separators() {
        for raw in [
            "Use Node 20, sorry, Node 22 — or 23.",
            "Use Node 20, sorry, Node 22; or 23.",
            "Use Node 20, sorry, Node 22, or 23.",
            "It starts at 4 PM, sorry, 5 PM — or 6 PM.",
            "Meet Monday, sorry, Tuesday; or Wednesday.",
            "He's coming Tuesday the 14th. No wait, Wednesday the 15th — or Thursday.",
        ] {
            let (corrected, count) = apply_self_corrections_counted(raw, true);
            assert_eq!(corrected, raw, "{raw}");
            assert_eq!(count, 0, "{raw}");
        }
    }

    #[test]
    fn self_corrections_repeated_numeric_labels_preserve_ambiguous_cases() {
        for raw in [
            "Use Node 20, sorry, Python 22.",
            "Use Node 20, sorry, Node 22 is not supported.",
            "Use Node 20, sorry, Node 22 or 23.",
            "Use Node 20, sorry, Node (22).",
            "Use Node 20, sorry, Node 22, too.",
            "Keep 'Node 20, sorry, Node 22' in the quote.",
            "Use Node 20, sorry, Node 22, not 20.",
            "Use Node 20, actually Node 22 is faster.",
            "Use Node 20, sorry, Node 22%",
            "Use Node 20, sorry, Node.",
            "Use Node 20. Sorry, Node 22 failed.",
            "Use `Node 20, sorry, Node 22` in the example.",
            "It's starting at 9, sorry, starting at 10 dollars.",
            "He's coming Tuesday the 14th. No wait, Wednesday the 15th is busy.",
        ] {
            // Currency normalization runs separately and still converts "10 dollars" to "$10".
            let (corrected, count) = apply_self_corrections_counted(raw, true);
            assert_eq!(corrected, raw, "{raw}");
            assert_eq!(count, 0, "{raw}");
        }
    }

    #[test]
    fn corrections_keep_uncertain_values_and_late_qualifiers() {
        for raw in [
            "Use Node 20. Sorry, Node 22, as I understand it, is unsupported.",
            "Use Node 20. Sorry, Node 22, I think, right?",
            "Starting at 9, sorry, starting at 10 at home or at 11 in town.",
            "Use version 2, sorry, version.",
            "Use version 1.4, make that version 1.5, unless the patch fails.",
            "Use Node 20, sorry, Node 22, and not 23.",
            "Use version 2, sorry, version\n3.",
            "Call Alex. Sorry, Jordan, is that right?",
            "Call Alex. Sorry, Jordan, I think, right?",
            "We are starting at 9. Sorry, starting at 10 at home is impossible.",
            "Book Tuesday the 14th. Sorry, Wednesday the 15th at noon is booked.",
            "Schedule Tuesday the 14th. Sorry, Wednesday the 15th at noon won't work.",
            "Use Node 20. Sorry, Node 22, and the old one is required.",
            "Use version 2, sorry, version 3, and then 4 instead.",
        ] {
            for cleanup in [true, false] {
                assert_eq!(apply_self_corrections_counted(raw, cleanup), (raw.into(), 0), "{raw}");
            }
        }
    }

    #[test]
    fn tighten_keeps_requests_and_the_speakers_final_question() {
        use crate::storage::Style;
        for (raw, wrong) in [
            ("Before closing, can you restock the paper and lock the door? Thanks.",
             "Before closing, restock the paper and lock the door. Thanks."),
            ("Can you summarize the meeting notes below into three takeaways?",
             "Summarize the meeting notes below into three takeaways."),
            ("I was going to what if we split a dinner and some flowers for the anniversary?",
             "I was going to split a dinner and some flowers for the anniversary."),
            ("Could you please check the report for me this afternoon",
             "Please check the report for me this afternoon."),
            ("Are we ready to start the meeting?", "Are we ready to start the meeting."),
            ("Are we ready? Is the report final?", "Are we ready. Is the report final?"),
            ("Are you ready? We are ready.", "Are you ready. We are ready?"),
            ("We should not approve the report and send the draft.",
             "We should not send the draft."),
            ("Do not send the report to Alex. Send the copy to Kim.",
             "Do not send the copy to Kim."),
            ("Check with Priya about the 12.50 charge.", "Check with Priya about the 1250 charge."),
            ("Ask Priya about the schedule for tomorrow.", "Ask about the schedule for tomorrow."),
        ] {
            assert!(!is_safe_for_style(raw, wrong, "", Style::Tighten, &[]), "{raw}");
        }
        for (raw, good) in [
            ("Um, can you check the report?", "Can you check the report?"),
            ("Did you? Did you take the trash out already?", "Did you take the trash out already?"),
            ("I was going to what if we split a dinner and some flowers for the anniversary?",
             "What if we split a dinner and some flowers for the anniversary?"),
        ] {
            assert!(is_safe_for_style(raw, good, "", Style::Tighten, &[]), "{raw}");
        }
    }

    #[test]
    fn explicit_lets_restart_keeps_the_final_choice_only_with_cleanup() {
        assert_eq!(apply_self_corrections_counted("Yes, let's no, let's meet Monday, sorry, Tuesday.", true),
                   ("Let's meet Tuesday.".into(), 2));
        for raw in ["Yes, let's no, let's wait on that", "Yes, let's, no, let's wait on that"] {
            assert_eq!(apply_self_corrections_counted(raw, true), ("Let's wait on that".into(), 1));
            assert_eq!(apply_self_corrections_counted(raw, false), (raw.into(), 0));
        }
        for raw in ["Yes, let's say no, let's wait on that", "Yes, let's no, let's wait?",
                    "Yes, let's no, let's", "He said “Yes, let's no, let's go.”"] {
            assert_eq!(apply_self_corrections_counted(raw, true), (raw.into(), 0));
        }
    }

    #[test]
    fn self_corrections_preserve_normal_prose_and_safety_invariants() {
        for untouched in [
            // Sentence-initial pivots
            "Actually, let's meet tomorrow.",
            "Actually let's meet tomorrow",
            "I mean, it's fine.",
            "I mean it's fine",
            "No, wait, don't go.",
            "No wait, let me check.",
            "Wait no, that's wrong.",
            "Sorry, I missed your call.",
            "Make that a double.",
            // Normal adverb / verb uses
            "It actually works well.",
            "I actually like this.",
            "I mean well.",
            "Do you know what I mean?",
            "You know what I mean, right?",
            "We should make that happen.",
            "5 boxes make that heavy.",
            // Apologies & idioms
            "I'm sorry, Alex, I can't make it.",
            "I am sorry, 3 PM doesn't work.",
            "We are sorry, this happened.",
            "She said no, wait for me.",
            "We can wait, no problem.",
            "Please wait, no one is here.",
            // Missing or non-matching replacement
            "Let's meet at 4 PM, actually.",
            "Let's meet at 4 PM, actually",
            "Let's meet at 4 PM, no wait.",
            "Let's meet at 4 PM, make that",
            "Call Alex, I mean.",
            "Let's meet at 4 PM, actually, never mind.",
            "Let's meet at 4 PM, actually 3 PM works better.",
            "Call Alex, I mean, he knows the code.",
            "Call Alex, I mean, Jordan knows the code.",
            "We finished the sprint. Actually, let's meet tomorrow.",
            "We met Alex. Actually, Jordan called me.",
            // Quoted / code spans
            "Use `4 PM, actually 3 PM` verbatim.",
            "She wrote \"Order 5 boxes, make that 8 boxes\" in the doc.",
        ] {
            assert_eq!(apply_self_corrections(untouched), untouched, "{untouched}");
        }
    }

    #[test]
    fn self_corrections_resolve_natural_lead_ins_and_compound_schedules() {
        use crate::storage::Style;
        for (raw, expected) in [
            (
                "Alright, now I'm gonna test whether or not it can correct names. I'm supposed to be texting Ben's at three. Actually, that's Sarah And that's Thursday at five",
                "Alright, now I'm gonna test whether or not it can correct names. I'm supposed to be texting Sarah Thursday at five",
            ),
            (
                "That did not work I'm gonna test it again, maybe it's just under load. I need to test Jose at three P.M. Actually, that's Sarah at 4 p.m.",
                "That did not work I'm gonna test it again, maybe it's just under load. I need to test Sarah at 4 p.m.",
            ),
            ("Text Ben, sorry, text Priya at 3.", "Text Priya at 3."),
            ("Text Ben at 2, sorry, text Priya at 3.", "Text Priya at 3."),
            (
                "I need to text Jose at 3 PM. Actually, that's Sarah.",
                "I need to text Sarah at 3 PM.",
            ),
            (
                "I need to text Jose at three P.M. Actually, that's 4 p.m. Can you remind me?",
                "I need to text Jose at 4 p.m. Can you remind me?",
            ),
            (
                "I'm supposed to be texting Ben at three. Actually, that's Sarah, and that's Thursday at 5 PM.",
                "I'm supposed to be texting Sarah Thursday at 5 PM.",
            ),
            (
                "Let's meet at three. Actually, it's Thursday at five.",
                "Let's meet Thursday at five.",
            ),
            (
                "Meet Thursday at three. Actually, that's at five.",
                "Meet Thursday at five.",
            ),
            (
                "Meet at 4 p.m., actually at 3 p.m. tomorrow.",
                "Meet at 3 p.m. tomorrow.",
            ),
            // Meridiem period hygiene when keeping an existing schedule
            (
                "I need to text Jose at 3 p.m., actually, that's Sarah.",
                "I need to text Sarah at 3 p.m.",
            ),
            (
                "Text Ben at 2 p.m., sorry, text Priya.",
                "Text Priya at 2 p.m.",
            ),
            (
                "I need to text Jose at 3 p.m. Actually, that's Sarah",
                "I need to text Sarah at 3 p.m.",
            ),
            (
                "I need to text Jose at 3 p.m. Actually, that's Sarah!",
                "I need to text Sarah at 3 p.m.!",
            ),
        ] {
            let (corrected, count) = apply_self_corrections_counted(raw, true);
            assert_eq!(corrected, expected, "raw={raw}");
            assert!(count >= 1, "expected count >= 1 for raw={raw}");
        }

        for untouched in [
            "Let's meet at 4 PM. Actually, that's too late.",
            "Call Alex. Actually, that's fine.",
            "Don't text Jose at 3 PM. Actually, that's Sarah at 4 PM.",
            "I need to text Jose at 3 PM. Actually, that's Sarah?",
            "I need to text Jose at 3 PM. Actually, that's Sarah, or maybe Priya.",
            "Text Jose at 3 PM. Actually, that's Sarah is busy.",
            // Adversarial review regression guards (verbs, vocatives, p.m.+weekday, ?, delimiters, sentence-start, newlines)
            "I need to text Ben at 3 PM. Sorry, Text Priya at 4 PM.",
            "Text Ben at 3 PM. Actually, Call Priya.",
            "Text Ben at 3 PM. Actually, Call at 4 PM.",
            "We met Jose at 3 PM. Actually, Sarah, bring the laptop.",
            "I met Jose at 3 PM. Actually, that's Sarah, my manager.",
            "Don't meet at 3 p.m. Thursday. Actually, that's Friday.",
            "Text Jose at 4 p.m. Actually, that's Sarah at 3 p.m. Friday?",
            "I'm texting Ben at three. Actually, that's Sarah, and Thursday at 5 p.m., right?",
            "I need to text Jose at 3 p.m. Actually, that's Sarah, Dr. Lee?",
            "(Text Jose at 3 PM. Actually, that's Sarah at 4 PM.)",
            "Text Jose at 3 PM. Actually, that's \"Sarah\" at 4 PM.",
            "Text \"Jose\" at 3 PM. Actually, that's Sarah at 4 PM.",
            "Meet at 3 PM. Actually, that's at (4 PM).",
            "Dinner at 7 PM. Actually, that's Sarah.",
            "Leave at 3 PM. Actually, that's Sarah.",
            "Perfect. Actually, that's Sarah.",
            "Text Ben at three. Actually, that's Sarah, and Thursday at 5 PM\nor Friday?",
        ] {
            let (corrected, count) = apply_self_corrections_counted(untouched, true);
            assert_eq!(corrected, untouched, "untouched={untouched}");
            assert_eq!(count, 0, "expected count == 0 for untouched={untouched}");
        }

        // End-to-end check: once resolved by prepare_dictation_for_delivery, punctuated LLM output
        // passes is_safe_output_for_style(Style::Tighten).
        let prep_a = prepare_dictation_for_delivery(
            "Alright, now I'm gonna test whether or not it can correct names. I'm supposed to be texting Ben's at three. Actually, that's Sarah And that's Thursday at five",
            "",
            &[],
            true,
        );
        assert!(prep_a.self_corrected);
        assert!(prep_a.is_safe_output_for_style(
            "Alright, now I'm gonna test whether or not it can correct names. I'm supposed to be texting Sarah Thursday at five.",
            Style::Tighten,
            &[],
        ));

        let prep_b = prepare_dictation_for_delivery(
            "That did not work I'm gonna test it again, maybe it's just under load. I need to test Jose at three P.M. Actually, that's Sarah at 4 p.m.",
            "",
            &[],
            true,
        );
        assert!(prep_b.self_corrected);
        assert!(prep_b.is_safe_output_for_style(
            "That did not work. I'm gonna test it again, maybe it's just under load. I need to test Sarah at 4 PM.",
            Style::Tighten,
            &[],
        ));
    }

    #[test]
    fn hesitation_fillers_and_trailing_purpose_clauses_in_self_corrections() {
        for (raw, expected) in [
            (
                "Um, let's text Jose at 3 PM. Uh, actually, that's Sarah at 4 PM. So everyone has the notes.",
                "Um, let's text Sarah at 4 PM. So everyone has the notes.",
            ),
            (
                "Um, let's text Jose at 3 PM — uh, actually, that's Sarah at 4 PM so everyone has the notes.",
                "Um, let's text Sarah at 4 PM so everyone has the notes.",
            ),
            (
                "Let's text Jose at 3 PM, uh, actually, uh, that's Sarah at 4 PM.",
                "Let's text Sarah at 4 PM.",
            ),
            (
                "Let's text Jose at 3 PM uh, actually, that's Sarah at 4 PM.",
                "Let's text Sarah at 4 PM.",
            ),
            (
                "I need to text Jose at 3 p.m. Uh, actually, that's Sarah at 4 p.m. So everyone is ready.",
                "I need to text Sarah at 4 p.m. So everyone is ready.",
            ),
            (
                "I need to text Jose at 3 p.m., uh, actually, that's Sarah at 4 p.m. so everyone is ready.",
                "I need to text Sarah at 4 p.m. so everyone is ready.",
            ),
            (
                "Let's meet Tuesday at 10 AM, um, make that Wednesday at 11 AM so we can prepare.",
                "Let's meet Wednesday at 11 AM so we can prepare.",
            ),
            ("Call Ben. Um, sorry, call Priya.", "Call Priya."),
            (
                "Meet Tuesday, sorry, Wednesday, uh, actually Thursday.",
                "Meet Thursday.",
            ),
            ("We visited UH, actually, make that Rice.", "We visited Rice."),
            ("We visited Um, actually, make that Rice.", "We visited Rice."),
            (
                "Um, let's text Jose at 3 p.m. Uh, actually. That's Sarah at 4 PM so everyone has the notes.",
                "Um, let's text Sarah at 4 PM so everyone has the notes.",
            ),
            (
                "Um, let's text Jose at 3 PM, uh, actually. That's Sarah at 4 PM so everyone has the notes.",
                "Um, let's text Sarah at 4 PM so everyone has the notes.",
            ),
            (
                "Let's text Jose at 3 p.m. Uh, actually, uh. That's Sarah at 4 PM.",
                "Let's text Sarah at 4 PM.",
            ),
            (
                "Let's meet at 3 p.m. Uh, actually. 4 p.m.",
                "Let's meet at 4 p.m.",
            ),
            ("Call Ben. Um, sorry. Call Priya.", "Call Priya."),
            ("Let's meet at 3 PM, actually. Make that 4 PM.", "Let's meet at 4 PM."),
            (
                "Um, let's text Jose at 3 PM, uh, actually. Make that Sarah at 4 PM.",
                "Um, let's text Sarah at 4 PM.",
            ),
            (
                "Let's text Jose at 3 PM. Actually. That's Sarah at 4 PM.",
                "Let's text Sarah at 4 PM.",
            ),
            (
                "Let's meet at 3 p.m. Uh, actually. At 4 p.m.",
                "Let's meet at 4 p.m.",
            ),
            (
                "Let's meet today. Uh, actually. Tomorrow.",
                "Let's meet tomorrow.",
            ),
        ] {
            let (corrected, count) = apply_self_corrections_counted(raw, true);
            assert_eq!(corrected, expected, "raw={raw}");
            assert!(count >= 1, "expected count >= 1 for raw={raw}");
        }

        // End-to-end prepare_dictation_for_delivery + filler strip + Tighten safety check.
        let prep = prepare_dictation_for_delivery(
            "Um, let's text Jose at 3 PM. Uh, actually, that's Sarah at 4 PM. So everyone has the notes.",
            "",
            &[],
            true,
        );
        assert!(prep.self_corrected);
        assert_eq!(
            strip_vocal_fillers(&prep.corrected, "", false).0,
            "Let's text Sarah at 4 PM. So everyone has the notes."
        );
        assert!(prep.is_safe_output_for_style(
            "Let's text Sarah at 4 PM so everyone has the notes.",
            crate::storage::Style::Tighten,
            &[],
        ));

        let prep_period = prepare_dictation_for_delivery(
            "Um, let's text Jose at 3 p.m. Uh, actually. That's Sarah at 4 PM so everyone has the notes.",
            "",
            &[],
            true,
        );
        assert!(prep_period.self_corrected);
        assert_eq!(
            strip_vocal_fillers(&prep_period.corrected, "", false).0,
            "Let's text Sarah at 4 PM so everyone has the notes."
        );
        assert!(prep_period.is_safe_output_for_style(
            "Let's text Sarah at 4 PM so everyone has the notes.",
            crate::storage::Style::Tighten,
            &[],
        ));

        // Plain Dictation (cleanup == false) must preserve vocal fillers and avoid cleanup-only resolution.
        let plain_raw = "Let's text Jose at 3 PM. Uh, actually, that's Sarah at 4 PM.";
        assert_eq!(
            apply_self_corrections_counted(plain_raw, false),
            (plain_raw.to_owned(), 0)
        );

        // Custom vocabulary explicitly protecting a hesitation (including elongated / multi-word forms) disables hesitation swallowing.
        let vocab_prep = prepare_dictation_for_delivery(plain_raw, "uh", &[], true);
        assert!(!vocab_prep.self_corrected);
        let vocab_long = prepare_dictation_for_delivery(
            "Let's text Jose at 3 PM. Uhhhh, actually, that's Sarah at 4 PM.",
            "uhhhh",
            &[],
            true,
        );
        assert!(!vocab_long.self_corrected);

        // Negative safety guards (hyphenated interjections, subject clauses, questions, alternatives, negation, newlines, parens, adversarial review counterexamples).
        for untouched in [
            "Uh-huh, actually, that's fine.",
            "Actually, uh-huh, let's wait.",
            "Text Jose at 3 PM. Uh, actually, that's Sarah is busy.",
            "Text Jose at 3 PM. Uh, actually, that's Sarah at 4 PM so maybe wait?",
            "Text Jose at 3 PM. Uh, actually, that's Sarah at 4 PM or 5 PM.",
            "Text Jose at 3 PM. Uh, actually, that's Sarah at 4 PM, uh, or 5 PM.",
            "Text Jose at 3 PM. Uh, actually, that's Sarah at 4 PM, um, not 3 PM.",
            "Text Jose at 3 PM. Uh, actually, that's Sarah at 4 PM, uh, maybe 5 PM.",
            "Let's meet at 3 PM, actually, 4 PM to check with Jose but keep 3 PM open.",
            "Let's meet Tuesday at 10 AM, um, make that Wednesday at 11 AM because if Sarah replies we keep Tuesday.",
            "Text Jose at 3 PM. Uh, actually, that's Sarah at 4 PM because Sarah cannot make 4 PM.",
            "Text Jose at 3 PM. Uh, actually, that's Sarah at 4 PM so no change to 3 PM.",
            "We saw Jose. Actually, that's Sarah for you.",
            "Ask Jose. Uh, actually, that's Sarah for sure.",
            "Put it in the kitchen. Uh, actually, in the garage.",
            "Turn left. Uh, actually, right.",
            "Don't text Jose at 3 PM. Uh, actually, that's Sarah at 4 PM.",
            "Text Jose at 3 PM.\nUh, actually, that's Sarah at 4 PM.",
            "Text Jose (uh, actually, that's Sarah) at 4 PM.",
            "Let's meet Monday, actually. Tuesday.",
            "We met Monday. Actually. Tuesday worked better.",
            "We finished the sprint. Actually. Let's meet tomorrow.",
            "Let's meet at 4 PM, actually.",
            "I'm sorry. Call Priya.",
            "I missed the call. Sorry. Driving.",
            "Call Ben at 2 PM. Sorry. Busy.",
            "Meet Jose at 3 PM. Actually. Cancelled.",
            "I tried Claude. Actually. Best for coding.",
            "I spoke with Sarah. I mean. Wild.",
            "I'm free on Monday, actually. That's tomorrow.",
            "I prefer Monday, actually. It is Friday.",
            "We can meet at 3 PM, actually. It's 4 PM for Sarah.",
            "I emailed Jose, actually. That's Sarah.",
            "The flight lands at 3 p.m. actually. 4 p.m.",
        ] {
            let (corrected, count) = apply_self_corrections_counted(untouched, true);
            assert_eq!(corrected, untouched, "untouched={untouched}");
            assert_eq!(count, 0, "expected count == 0 for untouched={untouched}");
        }
    }

    #[test]
    fn self_corrections_resolve_day_parts_compound_make_that_and_modified_quantities() {
        for (raw, expected) in [
            (
                "Uh Book the flight for Tuesday morning. Sorry, make that Wednesday afternoon instead.",
                "Uh Book the flight for Wednesday afternoon instead.",
            ),
            (
                "Order twelve wireless headsets Uh actually make that sixteen headsets for the new team.",
                "Order sixteen wireless headsets for the new team.",
            ),
            (
                "Book Tuesday morning, sorry, make that Wednesday afternoon.",
                "Book Wednesday afternoon.",
            ),
            (
                "Let's meet Tuesday morning. Sorry. Make that Wednesday afternoon.",
                "Let's meet Wednesday afternoon.",
            ),
            (
                "Let's meet next Tuesday morning, I mean, make that this Wednesday evening.",
                "Let's meet this Wednesday evening.",
            ),
            (
                "Schedule Monday night, no wait, make that Friday evening please.",
                "Schedule Friday evening please.",
            ),
            (
                "Let's meet today morning. Sorry, make that tomorrow afternoon instead.",
                "Let's meet tomorrow afternoon instead.",
            ),
            (
                "Meet on Tuesday morning. Actually, that's on Wednesday afternoon.",
                "Meet on Wednesday afternoon.",
            ),
            (
                "Buy one wireless headset, sorry, make that two headsets.",
                "Buy two wireless headsets.",
            ),
            (
                "Buy two wireless headsets, make that one headset.",
                "Buy one wireless headset.",
            ),
            (
                "Order 5 large USB-C cables, actually, make that 8 cables.",
                "Order 8 large USB-C cables.",
            ),
            (
                "Order 12 blue shirts, make that 16 red shirts.",
                "Order 16 red shirts.",
            ),
            (
                "Text Ben at 2 PM Uh, sorry, text Priya.",
                "Text Priya at 2 PM.",
            ),
            (
                "Text Jose at 3 PM Uh, actually, that's Sarah.",
                "Text Sarah at 3 PM.",
            ),
        ] {
            let (corrected, count) = apply_self_corrections_counted(raw, true);
            assert_eq!(corrected, expected, "raw={raw}");
            assert!(count >= 1, "expected count >= 1 for raw={raw}");
        }

        // End-to-end prepare_dictation_for_delivery + strip_vocal_fillers + Tighten safety check
        // on the exact Parakeet transcripts captured during the 10-take warm benchmark.
        let prep_day = prepare_dictation_for_delivery(
            "Uh Book the flight for Tuesday morning. Sorry, make that Wednesday afternoon instead.",
            "",
            &[],
            true,
        );
        assert!(prep_day.self_corrected);
        assert_eq!(
            strip_vocal_fillers(&prep_day.corrected, "", false).0,
            "Book the flight for Wednesday afternoon instead."
        );
        assert!(prep_day.is_safe_output_for_style(
            "Book the flight for Wednesday afternoon instead.",
            crate::storage::Style::Tighten,
            &[],
        ));

        let prep_qty = prepare_dictation_for_delivery(
            "Order twelve wireless headsets Uh actually make that sixteen headsets for the new team.",
            "",
            &[],
            true,
        );
        assert!(prep_qty.self_corrected);
        assert_eq!(
            strip_vocal_fillers(&prep_qty.corrected, "", false).0,
            "Order sixteen wireless headsets for the new team."
        );
        assert!(prep_qty.is_safe_output_for_style(
            "Order sixteen wireless headsets for the new team.",
            crate::storage::Style::Tighten,
            &[],
        ));

        // Strict negative safety guards: idioms, apologies, comparisons, compound lists, negations, all-caps acronyms, clauses.
        for untouched in [
            "We failed. Make that clear.",
            "We failed. Sorry, make that clear.",
            "It broke. Make that official.",
            "I'm sorry, make that happen.",
            "Do you know what I mean, make that work?",
            "Meet at 3 PM, actually 4 PM instead of 5 PM.",
            "Order 12 apples and bananas, make that 16 bananas.",
            "Don't order 12 wireless headsets, actually, make that 16 headsets.",
            "We visited UH, actually, make that sixteen headsets.",
            "Book Tuesday morning. Sorry, Wednesday afternoon is full.",
            "Book Tuesday morning. Sorry, make that Wednesday afternoon, or Thursday?",
            // Adversarial reviewer counterexamples (SVO clauses, article-stranding, comma idioms, fused pivot, unpunctuated Uh name, Rule 3 2-adj vs num+adj)
            "One user reported bugs, actually, make that three bugs.",
            "Two people need laptops, make that four laptops.",
            "One customer bought headsets, sorry, make that two headsets.",
            "Give two employees extra headsets, make that three headsets.",
            "Order a dozen wireless headsets, actually make that sixteen headsets.",
            "We failed, sorry, make that clear.",
            "He tried, sorry, make that happen.",
            "We shipped Tuesday, sorry, make that official.",
            "Text Jose at 3 PM Uh actually make that Sarah.",
            "Order 12 large blue shirts, make that 16 red shirts.",
            "Meet at 3 PM actuallymake that 4 PM.",
        ] {
            let (corrected, count) = apply_self_corrections_counted(untouched, true);
            assert_eq!(corrected, untouched, "untouched={untouched}");
            assert_eq!(count, 0, "expected count == 0 for untouched={untouched}");
        }
    }

    #[test]
    fn prepare_dictation_integrates_self_corrections_with_is_safe_and_lists() {
        let prepared = prepare_dictation("Let's meet at 4 PM, actually make that 3 PM", "");
        assert!(prepared.self_corrected);
        assert_eq!(prepared.corrected, "Let's meet at 3 PM");
        assert_eq!(prepared.model_input(), "Let's meet at 3 PM");
        assert_eq!(prepared.local_fallback(), Some("Let's meet at 3 PM"));
        // AI cleanup adding punctuation validates safely against the self-corrected source.
        assert!(prepared.is_safe_output("Let's meet at 3 PM.", ""));
        // AI cleanup hallucinating a different hour is still rejected by is_safe.
        assert!(!prepared.is_safe_output("Let's meet at 2 PM.", ""));

        // Unchanged dictation reports self_corrected = false and no local fallback.
        let plain = prepare_dictation("It actually works well.", "");
        assert!(!plain.self_corrected);
        assert_eq!(plain.corrected, "It actually works well.");
        assert_eq!(plain.local_fallback(), None);

        // Self-correction before spoken list formatting works cleanly together.
        let list_prepared = prepare_dictation(
            "Make a grocery list: apples, pears, sorry, peaches.",
            "",
        );
        assert!(list_prepared.self_corrected);
        assert_eq!(
            list_prepared.local_list.as_deref(),
            Some("Make a grocery list:\n- apples\n- peaches.")
        );
        assert!(list_prepared.is_safe_output(
            "Make a grocery list:\n- apples\n- peaches.",
            ""
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Style;

    #[test]
    fn vocab_deterministic_postpass_and_reconciled_is_safe() {
        let vocab = "Ollama, CLAUDE.md, OpenCode, draftr-rs, Next.js, Rust, Git, Claude";

        // Deterministic post-pass fixes exact case-insensitive and structured separator-collapsed matches.
        let cases = [
            ("run ollama locally", "run Ollama locally"),
            ("update claude md first", "update CLAUDE.md first"),
            ("launch open code now", "launch OpenCode now"),
            ("build draftr rs", "build draftr-rs"),
            ("deploy next.js app", "deploy Next.js app"),
            // Exact casing inside backticks or URLs is skipped.
            ("Run `ollama` and check ollama", "Run `ollama` and check Ollama"),
            (
                "Visit https://ollama.com for ollama",
                "Visit https://ollama.com for Ollama",
            ),
        ];
        for (raw, expected) in cases {
            let prep = prepare_dictation(raw, vocab);
            assert_eq!(prep.corrected, expected, "raw={raw}");
            assert!(prep.locally_edited, "expected locally_edited for {raw}");
            assert!(!prep.discarded);
        }

        // Deterministic pass NEVER fuzzy-matches common words like must -> Rust, get -> Git, olama -> Ollama.
        for untouched in ["must fix this", "get it done", "check olama logs"] {
            let prep = prepare_dictation(untouched, vocab);
            assert_eq!(prep.corrected, untouched, "must not touch {untouched}");
            assert!(!prep.locally_edited);
        }

        // Reconciled-Raw is_safe accepts verified vocab corrections (fuzzy >=4 chars & exact norm).
        for (raw, formatted) in [
            ("check olama logs", "Check Ollama logs."),
            ("check Olama logs", "Check Ollama logs."),
            ("check oh lama logs", "Check Ollama logs."),
            ("update claude md", "Update CLAUDE.md."),
            ("launch open code", "Launch OpenCode."),
            ("build draftr rs", "Build draftr-rs."),
        ] {
            assert!(
                is_safe(raw, formatted, vocab),
                "expected is_safe to accept {raw:?} -> {formatted:?}"
            );
        }

        // Anti-hallucination rejections remain strictly enforced.
        for (raw, formatted) in [
            ("I like dogs", "I like Ollama"),
            ("send the mail", "send the Claude"),
            ("get it", "Git it"),
            ("must fix", "Rust fix"),
            ("just fix", "Rust fix"),
            (r"check olama in C:\a\b.py", "check Ollama in C:/a/b.py"),
        ] {
            assert!(
                !is_safe(raw, formatted, vocab),
                "expected is_safe to reject {raw:?} -> {formatted:?}"
            );
        }

        // Empty vocabulary preserves 100% strict behavior.
        assert!(!is_safe("check olama logs", "Check Ollama logs.", ""));
    }

    #[test]
    fn spoken_commands_apply_safely_and_preserve_prose() {
        // Accepted spoken commands.
        let p1 = prepare_dictation("the build passed new paragraph now let's test the UI", "");
        assert!(p1.locally_edited);
        assert!(!p1.discarded);
        assert_eq!(p1.corrected, "the build passed\n\nNow let's test the UI");
        assert!(p1.is_safe_output("The build passed.\n\nNow let's test the UI.", ""));

        let p2 = prepare_dictation("set the port to 8080 scratch that set the port to 3000", "");
        assert!(p2.locally_edited);
        assert!(!p2.discarded);
        assert_eq!(p2.corrected, "set the port to 3000");
        assert!(p2.is_safe_output("Set the port to 3000.", ""));

        let p3 = prepare_dictation("Hello new line world.", "");
        assert!(p3.locally_edited);
        assert!(!p3.discarded);
        assert_eq!(p3.corrected, "Hello\nworld.");

        let p4 = prepare_dictation("Hi Alice. Send at 4 PM, scratch that, send at 5 PM.", "");
        assert!(p4.locally_edited);
        assert!(!p4.discarded);
        assert_eq!(p4.corrected, "Hi Alice. Send at 5 PM.");

        // Prose guards: all of these MUST remain untouched.
        for prose in [
            "Add a new line of code.",
            "Write a new paragraph about testing.",
            "The new line is faster.",
            "Don't scratch that.",
            "Please delete that file.",
            "We should not delete that.",
            "Use `new line` here.",
        ] {
            let p = prepare_dictation(prose, "");
            assert_eq!(p.corrected, prose, "prose must stay untouched: {prose}");
            assert!(!p.locally_edited, "locally_edited must be false for: {prose}");
            assert!(!p.discarded, "discarded must be false for: {prose}");
        }

        // Full-utterance scratch sets discarded = true and never falls back to raw.
        let discarded = prepare_dictation("Send at 4 PM scratch that", "");
        assert!(discarded.discarded);
        assert!(discarded.locally_edited);
        assert!(discarded.corrected.is_empty());
        assert_eq!(discarded.local_fallback(), None);
        assert!(!discarded.is_safe_output("Send at 4 PM scratch that", ""));

        // Preserve formatting.rs:1936 contract: spoken_list returns None on ambiguous scratch that.
        assert_eq!(
            spoken_list(
                "Make a shopping list with three items: apples, bananas, scratch that pears, and milk.",
                ""
            ),
            None
        );
    }

    #[test]
    fn style_tighten_condenses_fillers_but_enforces_hard_invariants() {
        // Accepts filler/hedge removal and multi-word stutter dedup.
        assert!(is_safe_for_style(
            "Um so I basically just want to ship it",
            "I want to ship it.",
            "",
            Style::Tighten,
            &[]
        ));
        assert!(is_safe_for_style(
            "I want to I want to ship",
            "I want to ship.",
            "",
            Style::Tighten,
            &[]
        ));
        // Safe contraction mapping preserving negation count.
        assert!(is_safe_for_style(
            "Do not delete the file",
            "Don't delete the file.",
            "",
            Style::Tighten,
            &[]
        ));

        // Hard invariants remain strictly rejected under Style::Tighten.
        assert!(!is_safe_for_style("3 PM", "2 PM", "", Style::Tighten, &[]));
        assert!(!is_safe_for_style(
            "Do not delete",
            "Delete",
            "",
            Style::Tighten,
            &[]
        ));
        assert!(!is_safe_for_style(
            "I like it",
            "I like this.",
            "",
            Style::Tighten,
            &[]
        ));

        // Rejects list line regrouping (`- apples mac`).
        let list_prep = prepare_dictation("Make a grocery list: apples, pears, mac and cheese.", "");
        assert!(!list_prep.is_safe_output_for_style(
            "Make a grocery list:\n- apples mac\n- pears and cheese.",
            Style::Tighten,
            &[]
        ));
        assert!(!is_safe_for_style(
            "- apples\n- pears\n- mac and cheese",
            "- apples mac\n- pears and cheese",
            "",
            Style::Tighten,
            &[]
        ));

        // Rejects dropping preserved snippet trigger words.
        assert!(!is_safe_for_style(
            "Please send it to my email soon",
            "Send it to email soon.",
            "",
            Style::Tighten,
            &["my email"]
        ));
        assert!(is_safe_for_style(
            "Um basically send it to my email soon",
            "Send it to my email soon.",
            "",
            Style::Tighten,
            &["my email"]
        ));

        // Style::Clean stays strict.
        assert!(!is_safe_for_style(
            "Um so I basically just want to ship it",
            "I want to ship it.",
            "",
            Style::Clean,
            &[]
        ));
    }

    #[test]
    fn technical_tone_backtick_casing_passes_is_safe() {
        assert!(is_safe("Run Cargo Test", "Run `cargo test`", ""));
        assert!(is_safe("Edit readme.md", "Edit `README.md`", ""));

        // Unbackticked path/literal corruption or case change outside vocab is still rejected.
        assert!(!is_safe("Edit readme.md", "Edit README.md", ""));
        assert!(!is_safe(r"open C:\work\app.py", "open C:/work/app.py", ""));
        assert!(!is_safe(
            r"open C:\work\app.py",
            "open `C:/work/app.py`",
            ""
        ));
        assert!(!is_safe("run --dry-run", "run --dry_run", ""));
        // Already-backticked spans in raw still require exact case preservation.
        assert!(!is_safe("Edit `readme.md`", "Edit `README.md`", ""));
    }

    #[test]
    fn vocab_postpass_preserves_flags_paths_filenames_and_emails() {
        let vocab = "Ollama, Config, CLAUDE.md, draftr-rs";

        // CLI flags, file paths, dotted filenames, and emails must NOT be partially rewritten.
        for untouched in [
            "Pass --ollama-host to the CLI",
            r"Open C:\work\ollama\app.py now",
            "Edit config.json before restarting",
            "Email alice@ollama.com about it",
        ] {
            let prep = prepare_dictation(untouched, vocab);
            assert_eq!(prep.corrected, untouched, "must preserve: {untouched}");
            assert!(!prep.locally_edited, "must not mark edited: {untouched}");
        }

        // Standalone vocab words and full-literal vocab entries still rewrite cleanly.
        let standalone = prepare_dictation("check ollama and --ollama-host", vocab);
        assert_eq!(standalone.corrected, "check Ollama and --ollama-host");
        assert!(standalone.locally_edited);

        let full_lit = prepare_dictation("update claude.md and draftr-rs", vocab);
        assert_eq!(full_lit.corrected, "update CLAUDE.md and draftr-rs");
        assert!(full_lit.locally_edited);

        let full_lit_hyphen = prepare_dictation("build Draftr-RS now", vocab);
        assert_eq!(full_lit_hyphen.corrected, "build draftr-rs now");
        assert!(full_lit_hyphen.locally_edited);
    }

    #[test]
    fn scratch_command_handles_question_and_exclamation_boundaries() {
        let q = prepare_dictation("Are you coming? Scratch that.", "");
        assert!(q.discarded, "expected discarded for question scratch");
        assert_eq!(q.corrected, "");

        let ex = prepare_dictation("Wait for me! Scratch that.", "");
        assert!(ex.discarded, "expected discarded for exclamation scratch");
        assert_eq!(ex.corrected, "");

        let keep_prev = prepare_dictation("Hi Alice. Are you coming? Scratch that.", "");
        assert!(!keep_prev.discarded);
        assert!(keep_prev.locally_edited);
        assert_eq!(keep_prev.corrected, "Hi Alice.");

        let replace_q = prepare_dictation("What time is it? Scratch that, what day is it?", "");
        assert!(!replace_q.discarded);
        assert!(replace_q.locally_edited);
        assert_eq!(replace_q.corrected, "What day is it?");
    }

    #[test]
    fn style_tighten_preserves_operator_operands() {
        // Dropping operands bordering operators must be rejected under Style::Tighten.
        assert!(!is_safe_for_style(
            "Check the value of x + y",
            "Check the value of x +",
            "",
            Style::Tighten,
            &[]
        ));
        assert!(!is_safe_for_style(
            "Compute a = b + c and print result",
            "Compute a = + c and print result",
            "",
            Style::Tighten,
            &[]
        ));
        assert!(!is_safe_for_style(
            "Check if x <= y before shipping",
            "Check if x <= before shipping",
            "",
            Style::Tighten,
            &[]
        ));

        // Valid filler tightening around operators remains accepted.
        assert!(is_safe_for_style(
            "um basically check the value of x + y",
            "Check the value of x + y",
            "",
            Style::Tighten,
            &[]
        ));
    }

    #[test]
    fn newline_commands_at_end_do_not_emit_orphan_period() {
        let para = prepare_dictation("The build passed new paragraph.", "");
        assert!(para.locally_edited);
        assert!(!para.discarded);
        assert_eq!(para.corrected, "The build passed.\n\n");
        assert!(!para.corrected.ends_with('.'));

        let line = prepare_dictation("Hello new line.", "");
        assert!(line.locally_edited);
        assert!(!line.discarded);
        assert_eq!(line.corrected, "Hello.\n");
        assert!(!line.corrected.ends_with('.'));

        // Already punctuated sentence before trailing newline command must not double-dot.
        let already = prepare_dictation("The build passed. New paragraph.", "");
        assert_eq!(already.corrected, "The build passed.\n\n");
    }

    #[test]
    fn delete_that_prose_and_question_guards() {
        for prose in [
            "If someone clicks delete that, it breaks.",
            "Did Bob delete that?",
        ] {
            let p = prepare_dictation(prose, "");
            assert_eq!(p.corrected, prose, "prose must remain untouched: {prose}");
            assert!(!p.locally_edited);
            assert!(!p.discarded);
        }

        let exec_end = prepare_dictation("Send it to Bob. Delete that.", "");
        assert!(exec_end.discarded);
        assert_eq!(exec_end.corrected, "");

        let exec_mid = prepare_dictation("Send it to Bob, delete that, send it to Alice.", "");
        assert!(!exec_mid.discarded);
        assert!(exec_mid.locally_edited);
        assert_eq!(exec_mid.corrected, "Send it to Alice.");
    }

    #[test]
    fn style_tighten_allows_filler_removal_next_to_operators_and_exclamations() {
        assert!(is_safe_for_style(
            "Great! Um, let's ship it",
            "Great! Let's ship it.",
            "",
            Style::Tighten,
            &[]
        ));
        assert!(is_safe_for_style(
            "It costs, um, $50",
            "It costs $50.",
            "",
            Style::Tighten,
            &[]
        ));
        assert!(is_safe_for_style(
            "It costs, you know, $50",
            "It costs $50.",
            "",
            Style::Tighten,
            &[]
        ));
        assert!(is_safe_for_style(
            "Check (um, the logs)",
            "Check (the logs)",
            "",
            Style::Tighten,
            &[]
        ));
        assert!(is_safe_for_style(
            "Check if x <= uh y",
            "Check if x <= y",
            "",
            Style::Tighten,
            &[]
        ));
        assert!(is_safe_for_style(
            "We shipped it! So I basically want to celebrate",
            "We shipped it! I want to celebrate.",
            "",
            Style::Tighten,
            &[]
        ));
        // Unary !ident and != still pin their adjacent operands.
        assert!(!is_safe_for_style(
            "Check !flag before exit",
            "Check ! before exit",
            "",
            Style::Tighten,
            &[]
        ));
        assert!(!is_safe_for_style(
            "Check if x != y before exit",
            "Check if x != before exit",
            "",
            Style::Tighten,
            &[]
        ));
    }

    #[test]
    fn vocab_reconciliation_never_bypasses_flags_operators_or_technical_literals() {
        assert!(!is_safe("pass --config", "pass Config", "Config"));
        assert!(!is_safe("compute x - y", "compute xy", "xy"));
        assert!(!is_safe("open config.json", "open ConfigJSON", "ConfigJSON"));
        assert!(!is_safe("use -v5", "use v5", "v5"));
        // Legitimate vocab normalization remains accepted.
        assert!(is_safe("open claude.md", "open CLAUDE.md", "CLAUDE.md"));
        assert!(is_safe("open claude md", "open CLAUDE.md", "CLAUDE.md"));
        assert!(is_safe("use open code", "use OpenCode", "OpenCode"));
    }

    #[test]
    fn scratch_command_handles_repeated_terminal_punctuation() {
        let exclam = prepare_dictation("No way!! Scratch that.", "");
        assert!(exclam.discarded);
        assert_eq!(exclam.corrected, "");

        let interrobang = prepare_dictation("Are you sure?! Scratch that.", "");
        assert!(interrobang.discarded);
        assert_eq!(interrobang.corrected, "");

        let second = prepare_dictation("Hi Alice. Wait?! Scratch that.", "");
        assert!(!second.discarded);
        assert!(second.locally_edited);
        assert_eq!(second.corrected, "Hi Alice.");

        // Sentences ending in guarded prose words before sentence punctuation must still scratch.
        for discarded_case in [
            "Where are you? Scratch that.",
            "I can't. Scratch that.",
            "Yes, please! Scratch that.",
            "No, I don't. Scratch that.",
            "No way!! Scratch that!!",
            "Send at 4 PM. Scratch that...",
        ] {
            let p = prepare_dictation(discarded_case, "");
            assert!(p.discarded, "expected discard for: {discarded_case}");
            assert_eq!(p.corrected, "", "expected empty for: {discarded_case}");
        }

        let after_guarded_prev = prepare_dictation("Hi Alice. What do you want? Scratch that.", "");
        assert!(!after_guarded_prev.discarded);
        assert_eq!(after_guarded_prev.corrected, "Hi Alice.");

        // Multi-token flags, negative numbers, and fuzzy technical literals must not reconcile.
        assert!(!is_safe("run git -c", "run GitC", "GitC"));
        assert!(!is_safe("set offset -5", "set Offset5", "Offset5"));
        assert!(!is_safe("open config.js", "open ConfigJSON", "ConfigJSON"));
        assert!(!is_safe("edit user_name", "edit Usernames", "Usernames"));

        // Sentence exclamation check must hold on BOTH source and content (no factorial/unary repurpose).
        assert!(!is_safe_for_style(
            "Compute n! for k",
            "Compute ! for k",
            "",
            Style::Tighten,
            &[]
        ));
        assert!(!is_safe_for_style(
            "We want it! Check flag",
            "We want !Check flag",
            "",
            Style::Tighten,
            &[]
        ));
    }

    #[test]
    fn um_stays_where_it_is_a_word_and_goes_in_english() {
        let strip = |text: &str, language| strip_vocal_fillers(text, "", um_is_a_word(text, language)).0;
        for (language, text) in [
            ("de", "Wir treffen uns um drei Uhr."), ("de", "Um drei Uhr."), ("de", "Es geht um the budget."),
            ("pt", "Eu tenho um carro."), ("pt", "Um café, por favor."), ("auto", "Wir treffen uns um drei Uhr."),
            ("auto", "Ela comprou um carro novo."), ("auto", "Um acht?"), ("en", "Wir treffen uns um drei Uhr."),
            ("auto", "Se for um problema, me avisa."), ("auto", "Bleib still um acht."),
        ] {
            assert_eq!(strip(text, language), text, "{language}");
        }
        assert_eq!(strip("Wir uh treffen uns um drei Uhr, hmm, morgen.", "de"), "Wir treffen uns um drei Uhr morgen.");
        for (language, text, expected) in [
            ("en", "Um, let's meet at three.", "Let's meet at three."), ("en", "Um, ship now.", "Ship now."),
            ("en", "Um, EU tariffs.", "EU tariffs."), ("en", "Um, call von Braun.", "Call von Braun."),
            ("es", "Um, necesito el informe.", "Necesito el informe."), ("auto", "Um, sounds good.", "Sounds good."),
            ("en", "Um das Auto and um the van are with them.", "Das Auto and the van are with them."),
            ("auto", "I think um we should go.", "I think we should go."),
            ("auto", "Um, can you send it to the team?", "Can you send it to the team?"),
        ] {
            assert_eq!(strip(text, language), expected, "{language}");
        }
        // Without a hint, "um" stays, but AI cleanup may take it out.
        for (text, stays) in [("Great job um everyone.", false), ("Três, dois, um, zero.", false), ("Bleib still um acht.", false), ("Um drei Uhr.", true)] {
            assert!(um_is_a_word(text, "auto"));
            assert_eq!(um_must_stay(text, "auto"), stays, "{text}");
        }
        assert!(um_must_stay("Um acht?", "de"));
        assert!(UM_LANGUAGE_WORDS.iter().all(|word| !is_english_stopword(word)));
        assert!(SHARED_WITH_UM_LANGUAGES.iter().all(|word| *word == "okay" || is_english_stopword(word)));
    }

    #[test]
    fn er_stays_where_it_is_a_word() {
        for (language, text, stays) in [
            ("de", "Er kommt um drei.", true), ("nl", "Er is een probleem.", true), ("auto", "Er kommt morgen.", true),
            ("auto", "Ich glaube, er hat das Auto.", true), ("en", "Er hat das Auto und wir warten.", true),
            ("en", "Er, let's meet at three.", false), ("auto", "Er, sounds good.", false),
            ("auto", "I think er we should go.", false), ("en", "I er like das Auto.", false),
            ("pt", "Er, eu tenho um carro.", false), ("de", "Wir warten.", false),
            ("auto", "Er is iemand aan de deur.", true), ("auto", "Ik denk dat er iets mis is.", true),
            ("en", "I er lost a hat in a van.", false), ("auto", "Buy er a hat.", false), ("auto", "I er bought a van.", false),
            ("en", "Call Vincent van der Berg er tomorrow.", false), ("auto", "Call Vincent van der Berg er tomorrow.", false),
        ] {
            assert_eq!(er_must_stay(text, language), stays, "{language}: {text}");
            assert_eq!(keep_words_instruction(text, language).contains("\"er\""), stays, "{language}: {text}");
        }
        assert_eq!(keep_words_instruction("Um, er, let's go.", "en"), "");
        assert!(ER_LANGUAGE_WORDS.iter().all(|word| !is_english_stopword(word)));
        for (before, after, lost) in [
            ("Ich glaube er äh kommt morgen", "Ich glaube, kommt morgen.", true),
            ("Ich glaube er äh kommt morgen", "Ich glaube, er kommt morgen.", false),
            ("er kommt kommt morgen", "Kommt morgen.", true), ("er er kommt", "Er kommt.", false),
            ("er kommt und er kommt nicht", "Er kommt und kommt nicht.", true),
            ("wann kommt er", "Wann kommt?", true), ("wann kommt er", "Wann kommt er?", false),
            ("Er ist krank, nein, sie ist krank heute", "Sie ist krank heute.", false),
            ("Er also er kommt morgen mit dem Auto also", "Er kommt morgen mit dem Auto also.", false),
            ("Ich glaube er kommt also kommt er morgen", "Ich glaube, also kommt er morgen.", false),
        ] {
            assert_eq!(loses_word(before, after, "er"), lost, "{before} -> {after}");
        }
        for style in [crate::storage::Style::Clean, crate::storage::Style::Tighten] {
            let mut prepared = prepare_dictation("ich glaube er kommt morgen", "");
            prepared.set_language("ich glaube er kommt morgen", "de");
            assert!(!prepared.is_safe_output_for_style("Ich glaube, kommt morgen.", style, &[]));
            assert!(prepared.is_safe_output_for_style("Ich glaube, er kommt morgen.", style, &[]));
            let mut english = prepare_dictation("I think er we should go", "");
            english.set_language("I think er we should go", "en");
            assert!(style == crate::storage::Style::Clean || english.is_safe_output_for_style("I think we should go.", style, &[]));
        }
    }

    #[test]
    fn cleanup_that_loses_a_real_um_is_refused() {
        for style in [crate::storage::Style::Clean, crate::storage::Style::Tighten] {
            let mut prepared = prepare_dictation("wir treffen uns um drei Uhr", "");
            assert!(prepared.is_safe_output_for_style("Wir treffen uns drei Uhr.", style, &[]));
            prepared.set_language("wir treffen uns um drei Uhr", "de");
            assert!(!prepared.is_safe_output_for_style("Wir treffen uns drei Uhr.", style, &[]));
            assert!(prepared.is_safe_output_for_style("Wir treffen uns um drei Uhr.", style, &[]));
        }
        assert!(!loses_word("eu tenho um um carro", "Eu tenho um carro.", "um"));
        assert!(!loses_word("um carro, um carro novo", "Um carro novo.", "um"));
        assert!(!loses_word("um drei, nein, um vier", "Um vier.", "um"));
        assert!(loses_word("ich drehe mich um", "Ich drehe mich.", "um"));
        assert!(!loses_word("ich drehe mich um", "Ich drehe mich um.", "um"));
    }

    #[test]
    fn strip_vocal_fillers_cleans_hesitations_and_preserves_protected_spans() {
        for (raw, expected) in [
            (
                "I need you to check the back end. uh logic for the cleanup function.",
                "I need you to check the back end logic for the cleanup function.",
            ),
            ("Um, ship it today.", "Ship it today."),
            ("Um, uh, like, we need to test it.", "Like, we need to test it."),
            ("It is, uh, really fast.", "It is really fast."),
            ("It costs, um, $50.", "It costs $50."),
            ("That worked great. Um, is there a way?", "That worked great. Is there a way?"),
            ("Check (um, the logs).", "Check (the logs)."),
            ("I don't know, um.", "I don't know."),
            ("1. um apples\n2. uh pears", "1. apples\n2. pears"),
            ("Wait uhhh, let's ermm check hmmm this.", "Wait let's check this."),
        ] {
            let (out, changed) = strip_vocal_fillers(raw, "", false);
            assert!(changed, "expected filler removal for: {raw}");
            assert_eq!(out, expected, "raw={raw}");
        }

        // Protected spans and non-fillers must remain untouched.
        for untouched in [
            "Getting rid of my ums and uhs.",
            "Uh-huh, I agree.",
            "Use \"um\" as the test string.",
            "Run `um` locally.",
            "Visit https://um.example.com for details.",
            "Check UM campus alerts.",
            "Um.",
        ] {
            let (out, changed) = strip_vocal_fillers(untouched, "", false);
            assert!(!changed, "must not modify: {untouched}");
            assert_eq!(out, untouched);
        }
    }

    #[test]
    fn tighten_accepts_compounds_hyphens_contractions_abbrevs_and_glitched_caps() {
        // Compound merges/splits and intra-word hyphens pass without weakening operators.
        assert!(is_safe_for_style(
            "I need you to check the back end logic for the cleanup function.",
            "I need you to check the backend logic for the cleanup function.",
            "",
            Style::Tighten,
            &[]
        ));
        assert!(is_safe_for_style(
            "Help me out with a well formatted layout and self hosted apps.",
            "Help me out with a well-formatted layout and self-hosted apps.",
            "",
            Style::Tighten,
            &[]
        ));
        // Arithmetic `-` and CLI flags remain strictly guarded.
        assert!(!is_safe_for_style(
            "compute x - y",
            "compute xy",
            "",
            Style::Tighten,
            &[]
        ));
        assert!(!is_safe_for_style(
            "run --dry-run",
            "run --dry_run",
            "",
            Style::Tighten,
            &[]
        ));

        // Standard time/Latin dot abbreviations normalize case safely, while file extensions do not.
        assert!(is_safe_for_style(
            "I said 3 p.m. and it asked a.m. or P.M.",
            "I said 3 p.m. and it asked a.m. or p.m.",
            "",
            Style::Tighten,
            &[]
        ));
        assert!(!is_safe_for_style(
            "Edit readme.md",
            "Edit README.md",
            "",
            Style::Tighten,
            &[]
        ));

        // Spoken reductions and contractions normalize cleanly.
        assert!(is_safe_for_style(
            "It'd be cool 'Cause I kinda like it.",
            "It would be cool because I kind of like it.",
            "",
            Style::Tighten,
            &[]
        ));
        assert!(is_safe_for_style(
            "And That Is fine.",
            "That is fine.",
            "",
            Style::Tighten,
            &[]
        ));
        // Real mid-sentence proper names (including Will/May) and all-caps acronyms stay protected.
        for (raw, dropped) in [
            ("Ask Will about it.", "Ask about it."),
            ("Ask WHO about it.", "Ask about it."),
            ("Call IT for help.", "Call for help."),
            ("Ship to US today.", "Ship to today."),
            ("Go to ER now.", "Go to now."),
            ("Fly to OK today.", "Fly to today."),
        ] {
            assert!(
                !is_safe_for_style(raw, dropped, "", Style::Tighten, &[]),
                "must protect proper name/acronym: {raw} -> {dropped}"
            );
        }

        // Polarity-inverting merges/splits, operator-adjacent hyphens, non-dotted files, and quoted 'cause' stay rejected.
        for (raw, bad) in [
            ("This is in valid mode.", "This is invalid mode."),
            ("It is non toxic.", "It is nontoxic."),
            ("The therapist arrived.", "The the rapist arrived."),
            ("run foo-v2", "run foo v2"),
            ("a*foo-bar", "a*foo bar"),
            ("foo=bar-baz", "foo=bar baz"),
            ("Edit a.m", "Edit A.M"),
            ("root 'cause' analysis", "root because analysis"),
        ] {
            assert!(
                !is_safe_for_style(raw, bad, "", Style::Tighten, &[]),
                "must reject unsafe transform: {raw} -> {bad}"
            );
        }

        // Stripper preserves closing-quote spacing, abbreviations, possessive suffixes, and punctuation-only utterances.
        assert_eq!(
            strip_vocal_fillers(r#"He said "hello" um world."#, "", false),
            (r#"He said "hello" world."#.into(), true)
        );
        assert_eq!(
            strip_vocal_fillers("apples, etc. uh and pears.", "", false),
            ("apples, etc. and pears.".into(), true)
        );
        assert_eq!(strip_vocal_fillers("Um!", "", false), ("Um!".into(), false));
        assert_eq!(strip_vocal_fillers("um's", "", false), ("um's".into(), false));
    }

    #[test]
    fn fix_counts_telemetry_tracks_fillers_corrections_dictionary_and_lists() {
        let (stripped, filler_count) =
            strip_vocal_fillers_counted("Um, let's uh check erm the logs.", "", false);
        assert_eq!(stripped, "Let's check the logs.");
        assert_eq!(filler_count, 3);

        // Self-correction + vocab + list formatting telemetry.
        let prep = prepare_dictation(
            "Make a grocery list: apples, pears, sorry, peaches.",
            "",
        );
        assert!(prep.self_corrected);
        assert!(prep.list_formatted);
        assert_eq!(prep.fixes.corrections, 2); // 1 self-correction + 1 list format
        assert_eq!(prep.fixes.dictionary, 0);

        let vocab_prep = prepare_dictation("um run ollama and open code locally", "Ollama, OpenCode");
        assert_eq!(vocab_prep.corrected, "um run Ollama and OpenCode locally");
        assert_eq!(vocab_prep.fixes.dictionary, 2);
        assert!(!vocab_prep.list_formatted);

        // fixes_after_cleanup counts vocal fillers removed by cleanup or strip_vocal_fillers.
        let after_fixes = vocab_prep.fixes_after_cleanup("Run Ollama and OpenCode locally.");
        assert_eq!(after_fixes.fillers, 1);
        assert_eq!(after_fixes.dictionary, 2);
        assert_eq!(after_fixes.total(), 3);
    }

    #[test]
    fn corrected_clocks_reject_ambiguous_numbers() {
        for raw in [
            "The price starts at 3.30. Actually, make that 415.",
            "Prices start at three thirty, make that 415", "Call me at three thirty, make that 415",
            "The meeting budget is at three thirty, make that 415", "Meet at 3:30. Make that 415?",
            "Meet at 415", "Meet at 4:00, make that 0047", "Meet at 4:00, make that 460",
            "Meet at 4:00, make that 415 Main Street", "Meet at 4:00, make that 415 dollars.",
            "The price is at three thirty, make that 415", "Meet at 3:00, make that 415-8791.",
            "Meet at 3:30, make that 415 or 430", "Change the ratio at 3:30, make that 415",
        ] {
            assert_eq!(corrected_clock(raw), None, "{raw}");
            let text = prepare_dictation_for_delivery(raw, "", &[], true).corrected;
            assert!(!text.contains("4:15"), "{raw} -> {text}");
        }
    }

    #[test]
    fn scheduled_times_without_am_or_pm_get_a_colon() {
        for (raw, expected) in [
            ("Please move the dentist appointment to Thursday at three forty-five. And remind me to bring $20.",
             "Please move the dentist appointment to Thursday at 3:45. And remind me to bring $20."),
            ("Please move the dentist appointment to Thursday at 3 45 and remind me to bring $20.",
             "Please move the dentist appointment to Thursday at 3:45 and remind me to bring $20."),
            ("Call Sam tomorrow at ten oh five.", "Call Sam tomorrow at 10:05."),
            ("The meeting starts at two fifteen, so hurry.", "The meeting starts at 2:15, so hurry."),
            ("Dinner is tonight at seven thirty", "Dinner is tonight at 7:30"),
            ("Please share the deck Thursday at three forty-five.", "Please share the deck Thursday at 3:45."),
            ("Thursday at three thirty works for me.", "Thursday at 3:30 works for me."),
            ("At any rate, let's meet Thursday at three thirty.", "At any rate, let's meet Thursday at 3:30."),
            ("The reading group meets Thursday at seven thirty.", "The reading group meets Thursday at 7:30."),
            ("Let's meet Thursday at three thirty on Main Street.", "Let's meet Thursday at 3:30 on Main Street."),
            ("The store opens Monday at nine thirty.", "The store opens Monday at 9:30."),
            ("Tomorrow at nine fifteen is fine.", "Tomorrow at 9:15 is fine."),
            ("Thursday at three thirty pm works.", "Thursday at 3:30 PM works."),
        ] {
            assert_eq!(prepare_dictation(raw, "").corrected, expected, "{raw}");
        }
        for untouched in [
            "Section three thirty has details.", "Prices start at three thirty.", "Look at three forty five.",
            "It sold on Thursday at three forty five dollars.", "Meet on Thursday at 3 45 Main Street.",
            "On Thursday at three twenty people arrived.", "Thursday at three forty five hundred units shipped.",
            "On Thursday at 3 45 units shipped.", "The price on Thursday is at three thirty.",
            "He wrote \"Thursday at three thirty\" there.", "Thursday at 3 45-8791.", "Thursday at three 45.5",
            "The stock closed Thursday at three forty.", "I weighed in this morning at one fifty-five.",
            "Gas is today at three forty.", "I benched this morning at two twenty-five.",
            "My glucose this morning at one forty is better.", "Her pulse this morning at one ten, so we called.",
            "My heart rate was up this morning at one twenty.", "Mortgage rates are today at six forty-five.",
            "Shares traded on Monday at two ten, up from one fifty.", "The fever was high tonight at one oh two.",
            "Meet Thursday at three.", "Meet Thursday\nat three\nthirty.",
        ] {
            let text = prepare_dictation(untouched, "").corrected;
            assert!(!text.contains(':'), "{untouched} -> {text}");
        }
    }

    #[test]
    fn normalize_spoken_numbers_and_currency_formats_safely() {
        for (raw, expected) in [
            ("It costs twenty five dollars.", "It costs $25."),
            ("Total is twelve dollars and fifty cents today.", "Total is $12.50 today."),
            ("Budget is two thousand five hundred dollars.", "Budget is $2,500."),
            ("Only fifty cents left.", "Only $0.50 left."),
            ("Pay twenty euros please.", "Pay €20 please."),
            ("Meet at three thirty pm tomorrow.", "Meet at 3:30 PM tomorrow."),
            ("Wake up at three oh five am.", "Wake up at 3:05 AM."),
            ("Call at three thirty p.m.", "Call at 3:30 PM."),
            ("Call at three thirty p.m. tomorrow.", "Call at 3:30 PM tomorrow."),
            ("Save fifty percent right now.", "Save 50% right now."),
            ("Rate rose two point five percent.", "Rate rose 2.5%."),
            ("Give one hundred percent effort.", "Give 100% effort."),
        ] {
            let (out, changed) = normalize_spoken_numbers_and_currency(raw);
            assert!(changed, "expected change for: {raw}");
            assert_eq!(out, expected, "raw={raw}");
        }

        // Protected spans and ambiguous phrases must stay untouched.
        for untouched in [
            r#"She wrote "twenty five dollars" in quotes."#,
            "Run `fifty percent` in code.",
            "It weighs fifty pounds.",
            "Bet a dollar on it.",
            "Section three thirty has details.",
            "Already $25 and 3:30 PM and 50%.",
        ] {
            let (out, changed) = normalize_spoken_numbers_and_currency(untouched);
            assert!(!changed, "must not modify: {untouched} -> {out}");
            assert_eq!(out, untouched);
        }

        // Verify prepare_dictation wires spoken number/currency normalization safely.
        let prep = prepare_dictation(
            "Meet at three thirty pm to review the twenty five dollars budget and fifty percent goal.",
            "",
        );
        assert_eq!(
            prep.corrected,
            "Meet at 3:30 PM to review the $25 budget and 50% goal."
        );
        assert!(prep.locally_edited);
        assert!(prep.fixes.corrections >= 1);
    }

    #[test]
    fn spoken_numbers_never_change_the_value_that_was_said() {
        // Ambiguous or ranged amounts stay exactly as spoken instead of being summed.
        for untouched in [
            "It is between twenty and thirty dollars.",
            "Growth was between twenty and thirty percent.",
            "Budget between one hundred and two hundred dollars.",
            "It costs ten to fifteen thousand dollars.",
            "It costs five or ten dollars.",
            "It costs 5-10 dollars.",
            "It was one fifty dollars.",
            "It was nineteen ninety nine dollars.",
            "It was one two three dollars.",
            "Rates rose twenty twenty five percent.",
            "Maybe five ten percent.",
            "It cost two point five dollars.",
            "Only point five percent changed.",
            "It rose two point twenty five percent.",
            "It is 99.5 cents each.",
            "Pay 12,50 euros.",
            "It costs a few hundred dollars.",
            "It costs several thousand dollars.",
            "It costs a couple hundred dollars.",
            "It costs half a thousand dollars.",
            "It costs 3.5 thousand dollars.",
            "It costs two point five thousand dollars.",
            "It costs five million two hundred thousand dollars.",
            "It is one hundred fifty cents.",
            "It costs $5 dollars.",
            "Five dollars and ten five cents.",
            "I am a hundred percent sure.",
            "That is my two cents.",
            "Play some Fifty Cent.",
            "Play some 50 Cent.",
            "Get fifty dollars' worth of parts.",
            "Meet at three ten five pm.",
            "Meet at twenty three pm.",
            "Meet at 10:05 AM.",
            "Which one am I supposed to use?",
            "No one am I aware of.",
            "The one am I missing?",
        ] {
            let (out, changed) = normalize_spoken_numbers_and_currency(untouched);
            assert_eq!(out, untouched);
            assert!(!changed, "{untouched}");
        }

        for (raw, expected) in [
            ("It costs 12.50 dollars.", "It costs $12.50."),
            ("It costs 1500.75 dollars.", "It costs $1,500.75."),
            ("It costs a hundred dollars.", "It costs $100."),
            ("It costs a hundred and twenty dollars.", "It costs $120."),
            ("It costs a hundred thousand dollars.", "It costs $100,000."),
            ("I found a hundred dollar bill.", "I found a $100 bill."),
            ("Add another hundred dollars.", "Add another $100."),
            ("A hundred dollars is fine. A thousand dollars is not.", "$100 is fine. $1,000 is not."),
            ("Plan A hundred dollars a month.", "Plan A $100 a month."),
            ("It costs 5 thousand dollars.", "It costs $5,000."),
            ("It costs 200 thousand dollars.", "It costs $200,000."),
            (
                "It costs one hundred twenty three thousand four hundred fifty six dollars.",
                "It costs $123,456.",
            ),
            ("It costs twenty five hundred dollars.", "It costs $2,500."),
            ("Between twenty dollars and thirty dollars.", "Between $20 and $30."),
            ("Get that one, twenty dollars.", "Get that one, $20."),
            ("At this point fifty dollars is fine.", "At this point $50 is fine."),
            ("In 2026 fifty dollars was a lot.", "In 2026 $50 was a lot."),
            ("Growth was 5-10 percent and 1,500 percent.", "Growth was 5-10% and 1,500%."),
            ("Between 5 and 10 percent.", "Between 5 and 10%."),
            ("It rose one hundred and ten percent.", "It rose 110%."),
            ("At one am I woke up.", "At 1 AM I woke up."),
            ("The call is one am tomorrow.", "The call is 1 AM tomorrow."),
            ("Meet at twelve thirty five pm.", "Meet at 12:35 PM."),
            ("Meet at 1:05 pm.", "Meet at 1:05 PM."),
            // A count in front of a price is not part of the price.
            ("I have 5 hundred dollar bills.", "I have 5 $100 bills."),
            ("I need 3 thousand dollar laptops.", "I need 3 $1,000 laptops."),
            ("I bought a 3 thousand dollar laptop.", "I bought a $3,000 laptop."),
            ("Return the 3 thousand dollar laptop.", "Return the $3,000 laptop."),
            ("Hand me the 3 hundred dollar bills.", "Hand me the 3 $100 bills."),
            ("We sold two hundred 50 dollar tickets.", "We sold two hundred $50 tickets."),
            ("I found some hundred dollar bills.", "I found some $100 bills."),
            ("I need two 50 dollar gift cards.", "I need two $50 gift cards."),
            ("Send me two 10 percent coupons.", "Send me two 10% coupons."),
            ("Phase one 50 percent done.", "Phase one 50% done."),
            ("Take $5 or ten dollars.", "Take $5 or $10."),
            // "At one point" is a moment, not the start of a decimal.
            ("At one point 500 dollars was a lot.", "At one point $500 was a lot."),
            ("At one point fifty percent left.", "At one point 50% left."),
            ("At one point 50 percent left.", "At one point 50% left."),
            ("My main point fifty dollars is a lot.", "My main point $50 is a lot."),
            ("The rate is at one point five percent.", "The rate is at 1.5%."),
            ("The rate is at one point 75 percent now.", "The rate is at 1.75% now."),
            ("It grew, but at one point 50 percent left.", "It grew, but at one point 50% left."),
            ("Take the six am flight and the 6 pm flight.", "Take the 6 AM flight and the 6 PM flight."),
            ("The 8 am, 9 am, and 10 am slots.", "The 8 AM, 9 AM, and 10 AM slots."),
            ("Take the one am bus.", "Take the 1 AM bus."),
            ("It was five am I think.", "It was 5 AM I think."),
            // Numbers on two lines are two numbers.
            ("Quantity twenty\nfive dollars each.", "Quantity twenty\n$5 each."),
            ("Room five\nten am start.", "Room five\n10 AM start."),
        ] {
            let (out, changed) = normalize_spoken_numbers_and_currency(raw);
            assert_eq!(out, expected);
            assert!(changed, "{raw}");
        }
    }

    #[test]
    fn cleanup_keeps_its_result_when_it_formats_a_counted_price_or_time() {
        for (raw, cleaned) in [
            ("um I need two 50 dollar gift cards for the team", "I need two $50 gift cards for the team."),
            ("um I missed the six am flight today", "I missed the 6 AM flight today."),
            ("um at one point 500 dollars was a lot", "At one point, $500 was a lot."),
        ] {
            let prep = prepare_dictation_for_delivery(raw, "", &[], true);
            for style in [crate::storage::Style::Clean, crate::storage::Style::Tighten] {
                assert!(prep.is_safe_output_for_style(cleaned, style, &[]), "{raw}");
            }
        }
    }

    #[test]
    fn everyday_scratch_and_delete_wording_is_never_erased() {
        for prose in [
            "I'll delete that.",
            "I’ll delete that.",
            "Okay, that file is old. I'll delete that.",
            "Let me delete that.",
            "Go ahead and delete that.",
            "Find the old config and delete that.",
            "I'm gonna delete that.",
            "We'd better delete that.",
            "I'd rather delete that.",
            "Then just delete that.",
            "You might delete that.",
            "Okay now delete that.",
            "Let me scratch that.",
            "It helped me scratch that itch.",
            "I built an app from scratch that tracks orders.",
            "We wrote the engine from scratch that week.",
            "There is a scratch that goes across the door.",
            "Just scratch that part out.",
            "Dogs often scratch that spot.",
            "Okay, scratch that idea. Let's go with blue.",
            "Please cross it out and scratch that off the list.",
            "The app will automatically delete that.",
            "There is a big scratch that runs along the door.",
            "The cat might scratch that chair.",
        ] {
            let prep = prepare_dictation(prose, "");
            assert!(!prep.discarded, "{prose}");
            assert_eq!(prep.corrected, prose);
        }

        // Real corrections keep working, with or without punctuation around them.
        for (raw, expected) in [
            ("Send it to Bob scratch that send it to Alice.", "Send it to Alice."),
            ("Send it to me scratch that send it to Bob.", "Send it to Bob."),
            ("Let's meet Tuesday scratch that Wednesday works better.", "Wednesday works better."),
            ("Put it on the scratch that put it in the box.", "Put it in the box."),
            ("Make it better scratch that make it faster.", "Make it faster."),
            ("Send the report on Friday. Scratch that, send it Monday.", "Send it Monday."),
            ("I went to the store. Delete that. I went to the bank.", "I went to the bank."),
            // A cut-off sentence is the usual reason to say it.
            ("I'll, scratch that, we'll send it tomorrow.", "We'll send it tomorrow."),
            ("The report isn't, scratch that, the report is ready.", "The report is ready."),
            ("Tell her I'd, delete that, tell her I will come.", "Tell her I will come."),
            ("I might, scratch that, I will be there.", "I will be there."),
            ("I didn't scratch that I did send it.", "I did send it."),
            ("Ask Bob to help me scratch that ask Alice to help me.", "Ask Alice to help me."),
            ("Open the scratch that close the window.", "Close the window."),
            ("Send the draft to Emily scratch that send the draft to Oscar.", "Send the draft to Oscar."),
            ("Change it to weekly scratch that change it to daily.", "Change it to daily."),
            ("I'll scratch that I'm going to walk.", "I'm going to walk."),
            ("I want a scratch that I want two coffees.", "I want two coffees."),
            ("Meet on Monday scratch that part two is on Tuesday.", "Part two is on Tuesday."),
            ("We are open Monday scratch that out of office Monday.", "Out of office Monday."),
        ] {
            assert_eq!(prepare_dictation(raw, "").corrected, expected, "{raw}");
        }
        for raw in [
            "Hello world. Scratch that.", "Send at 4 PM, delete that", "my email scratch that",
            "Send it now delete that", "Please reply delete that", "Send it to Kelly delete that",
        ] {
            assert!(prepare_dictation(raw, "").discarded, "{raw}");
        }
        // Live pieces share this check, so ordinary endings must still get their full stop.
        for ending in ["No, she didn't", "Send it over and help me", "I know I should have, but I'd"] {
            assert!(!blocks_spoken_deletion(ending), "{ending}");
        }
    }

    #[test]
    fn new_line_as_a_product_or_text_noun_is_not_a_command() {
        for prose in [
            "They launched a whole new line of shoes.",
            "They launched a whole new line yesterday.",
            "We saw their new line yesterday.",
            "It is a brand new line leader.",
            "The company's new line looks great.",
            "This is an exciting new line today.",
            "Add two new line items to the invoice.",
            "Strip any new line characters.",
        ] {
            assert_eq!(prepare_dictation(prose, "").corrected, prose);
        }
        for (raw, expected) in [
            ("Hello team new line see you Monday.", "Hello team
see you Monday."),
            ("First item new line second item.", "First item
second item."),
            ("Chapter two new line it was dark.", "Chapter two
it was dark."),
            (
                "Groceries new line item one new line item two.",
                "Groceries
item one
item two.",
            ),
            ("I'll be at the doctor's, new line, call me later.", "I'll be at the doctor's\ncall me later."),
            ("Meet me at Bob's new line bring cash.", "Meet me at Bob's\nbring cash."),
            ("What are you waiting for, new line, let me know.", "What are you waiting for\nlet me know."),
            ("That sounds exciting new line let me know.", "That sounds exciting\nlet me know."),
            ("I agree completely new line see you Monday.", "I agree completely\nsee you Monday."),
            ("The report is Monday's new line the slides are Friday's.", "The report is Monday's\nthe slides are Friday's."),
            ("I love my mom's new line she cooks well.", "I love my mom's\nshe cooks well."),
            ("We leave on the first new line see you then.", "We leave on the first\nsee you then."),
            ("That is what I asked for new line thanks.", "That is what I asked for\nthanks."),
            ("The bike is theirs, new line, the car is its, new line, done.", "The bike is theirs\nthe car is its\ndone."),
            ("I think it's new line see you Monday.", "I think it's
see you Monday."),
        ] {
            assert_eq!(prepare_dictation(raw, "").corrected, expected, "{raw}");
        }
    }

    #[test]
    fn tighten_allows_duplicate_negation_drops_but_rejects_polarity_flips() {
        // 1. Repeated clause dropped: accepted.
        assert!(is_safe_for_style(
            "I don't know what's going on. Troubleshoot maybe my system was overloaded. I don't know.",
            "I don't know what's going on. Troubleshoot, maybe my system was overloaded.",
            "",
            Style::Tighten,
            &[]
        ));
        assert!(is_safe_for_style(
            "I don't know what's going on Troubleshoot maybe my system was overloaded. I don't know.",
            "I don't know what's going on. Troubleshoot, maybe my system was overloaded.",
            "",
            Style::Tighten,
            &[]
        ));

        // 2. Repeated negative stutter dropped: accepted.
        assert!(is_safe_for_style(
            "No, no, don't do that.",
            "No, don't do that.",
            "",
            Style::Tighten,
            &[]
        ));

        // 3. Partial drop leaving negated verb behind: strictly rejected.
        assert!(!is_safe_for_style(
            "I don't know, don't worry.",
            "I don't know, worry.",
            "",
            Style::Tighten,
            &[]
        ));

        // 4. Single negation drop: strictly rejected.
        assert!(!is_safe_for_style(
            "I don't want that.",
            "I want that.",
            "",
            Style::Tighten,
            &[]
        ));

        // Edge cases: contraction stutters, case-insensitivity, curly apostrophes,
        // filler-wrapped repeated phrases, and RTL alignment.
        for (raw, ok) in [
            ("Don't, don't do that.", "Don't do that."),
            ("Not, not now.", "Not now."),
            ("I can't, cannot do this.", "I can't do this."),
            (
                "I DON'T KNOW what happened. I don’t know.",
                "I don't know what happened.",
            ),
            (
                "I don't know. I know I don't know what happened.",
                "I know I don't know what happened.",
            ),
            (
                "I don't think, I don't think we should.",
                "I don't think we should.",
            ),
            (
                "I don't know, honestly, I don't know what happened.",
                "Honestly, I don't know what happened.",
            ),
            (
                "I wouldn't've done that. Honestly, I wouldn't've done that.",
                "I wouldn't've done that.",
            ),
            (
                "I didn't do it. My system crashed. I didn't do it.",
                "I didn't do it. My system crashed.",
            ),
        ] {
            assert!(
                is_safe_for_style(raw, ok, "", Style::Tighten, &[]),
                "expected Tighten to accept safe duplicate negation drop: {raw} -> {ok}"
            );
        }

        // Unsafe polarity flips with repeated negations/contractions stay rejected.
        for (raw, bad) in [
            ("I don't know, I don't worry.", "I don't know, worry."),
            (
                "I don't really know, don't really care.",
                "I don't really know, care.",
            ),
            (
                "I want no trouble, I want no problem.",
                "I want no trouble, problem.",
            ),
            (
                "I wouldn't've done that, I wouldn't've stayed.",
                "I wouldn't've done that, stayed.",
            ),
            (
                "I don't want to go, I don't want to stay.",
                "I don't want to go, stay.",
            ),
            ("I don't know, I don't worry.", "I don't know, I worry."),
            ("I don't, I don't worry.", "I don't, I worry."),
            (
                "I didn't say that. I didn't say he stole it.",
                "I didn't say that. He stole it.",
            ),
            (
                "I don't think it's broken. I don't think we should ship.",
                "I don't think it's broken. We should ship.",
            ),
            (
                "I didn't hit Bob. I didn't hit Alice.",
                "I didn't hit Bob. Alice.",
            ),
            (
                "I don't know what happened. I don't know if I passed or failed.",
                "I don't know what happened. I passed or failed.",
            ),
            ("I didn't say, he stole it. I didn't say that.", "He stole it. I didn't say that."),
            ("I didn't know, he stole it. I didn't know that.", "He stole it. I didn't know that."),
            ("I didn't delete, the database. I didn't delete the logs.", "The database. I didn't delete the logs."),
            (
                "I didn't say, he stole it, and I didn't say she did either.",
                "He stole it, and I didn't say she did either.",
            ),
            (
                "I didn't delete, the database, and I didn't delete the logs.",
                "The database, and I didn't delete the logs.",
            ),
            ("I didn't know, he lied I didn't know why.", "He lied I didn't know why."),
            ("You can't not go.", "You can't go."),
            ("I don't not want that.", "I don't want that."),
            ("I didn't not like it.", "I didn't like it."),
        ] {
            assert!(
                !is_safe_for_style(raw, bad, "", Style::Tighten, &[]),
                "expected Tighten to reject polarity flip: {raw} -> {bad}"
            );
        }
    }

    #[test]
    fn collect_protected_and_vocab_ranges_cover_code_urls_emails_paths_quotes_and_vocab() {
        let sample = "Check `don't` and https://example.com and src/main.rs or a@b.com plus Draftr and um.";
        let protected = collect_protected_ranges(sample);
        let code_start = sample.find("`don't`").unwrap();
        assert!(is_protected_span(sample, &protected, code_start + 1, code_start + 6));
        let url_start = sample.find("https://example.com").unwrap();
        assert!(is_protected_span(
            sample,
            &protected,
            url_start,
            url_start + "https://example.com".len()
        ));
        let path_start = sample.find("src/main.rs").unwrap();
        assert!(is_protected_span(
            sample,
            &protected,
            path_start,
            path_start + "src/main.rs".len()
        ));
        let email_start = sample.find("a@b.com").unwrap();
        assert!(is_protected_span(
            sample,
            &protected,
            email_start,
            email_start + "a@b.com".len()
        ));

        let quoted = "\"don't\"";
        assert!(is_protected_span(quoted, &collect_protected_ranges(quoted), 1, 6));

        let vocab_ranges = collect_vocab_ranges(sample, "Draftr, um");
        assert_eq!(vocab_ranges.len(), 2);
        assert!(vocab_ranges.iter().any(|&(s, e)| &sample[s..e] == "Draftr"));
        assert!(vocab_ranges.iter().any(|&(s, e)| &sample[s..e] == "um"));

        for quoted_case in [
            "'we don't know'",
            "‘we don’t know’",
            "\"He said \"why don't we go\"\"",
        ] {
            let needle = if quoted_case.contains("don’t") {
                "don’t"
            } else {
                "don't"
            };
            let s = quoted_case.find(needle).unwrap();
            let e = s + needle.len();
            assert!(
                is_protected_span(quoted_case, &collect_protected_ranges(quoted_case), s, e),
                "expected quote-protected span in {quoted_case}"
            );
        }
        for unquoted_case in [
            "\"He said\" don't \"go\"",
            "'unclosed single quote don't match",
            "‘unclosed curly single don’t match",
            "I think James' book don't fit here",
        ] {
            let needle = if unquoted_case.contains("don’t") {
                "don’t"
            } else {
                "don't"
            };
            let s = unquoted_case.find(needle).unwrap();
            let e = s + needle.len();
            assert!(
                !is_protected_span(unquoted_case, &collect_protected_ranges(unquoted_case), s, e),
                "expected unquoted contraction in {unquoted_case}"
            );
        }
    }

    #[test]
    fn collect_protected_ranges_merges_code_urls_emails_tech_literals() {
        let sample = "See ```\nhttps://example.com\n``` and `foo_bar` plus https://docs.rs/path and user@example.com and src/main.rs today.";
        let ranges = collect_protected_ranges(sample);
        assert!(
            ranges.windows(2).all(|w| w[0].1 < w[1].0),
            "expected strictly sorted non-overlapping ranges, got {ranges:?}"
        );
        assert_eq!(ranges.len(), 5, "expected 5 merged ranges, got {ranges:?}");
        for (needle, expect_protected) in [
            ("https://example.com", true),
            ("foo_bar", true),
            ("https://docs.rs/path", true),
            ("user@example.com", true),
            ("src/main.rs", true),
            ("today", false),
        ] {
            let s = sample.find(needle).unwrap();
            let e = s + needle.len();
            assert_eq!(
                range_overlaps_protected(&ranges, s, e),
                expect_protected,
                "protected check mismatch for {needle:?} in {ranges:?}"
            );
        }
        assert!(!range_overlaps_protected(&ranges, 0, 0));
    }

    #[test]
    fn apply_vocab_postpass_preserves_sentence_initial_cap_and_respects_case_sensitive_exclusions() {
        // Sentence-initial capitalization preserved for lowercase vocab terms across sentence boundaries.
        let prep = prepare_dictation(
            "Acme is ready. I use Acme daily!\n\"Acme\" works? (Acme) and [Acme] after.",
            "acme",
        );
        assert_eq!(
            prep.corrected,
            "Acme is ready. I use acme daily!\n\"Acme\" works? (Acme) and [acme] after."
        );
        assert_eq!(prep.fixes.dictionary, 2);

        // Sentence-initial collapsed hyphenated term still capitalizes first char when matched upper.
        let (hyphen_out, hyphen_count) =
            apply_vocab_postpass("Draftr rs works. Use Draftr rs here.", "draftr-rs");
        assert_eq!(hyphen_out, "Draftr-rs works. Use draftr-rs here.");
        assert_eq!(hyphen_count, 2);

        // Mixed-case vocab starting uppercase (GitHub) still applies cleanly at sentence start.
        let (gh_out, gh_count) =
            apply_vocab_postpass("Github is great. Afterwards. github works.", "GitHub");
        assert_eq!(gh_out, "GitHub is great. Afterwards. GitHub works.");
        assert_eq!(gh_count, 2);

        // Case-sensitive dictionary exclusions prevent case-insensitive vocab post-pass overrides.
        let exclusions = vec!["api".to_owned(), "draftr-rs".to_owned()];
        let (excluded_out, excluded_count) = apply_vocab_postpass_with_exclusions(
            "Call the api and github using draftr rs.",
            "API, GitHub, draftr-rs",
            &exclusions,
        );
        assert_eq!(excluded_out, "Call the api and GitHub using draftr rs.");
        assert_eq!(excluded_count, 1);

        let prep_excl = prepare_dictation_with_exclusions(
            "Acme uses api and github.",
            "acme, API, GitHub",
            &["api".to_owned()],
        );
        assert_eq!(prep_excl.corrected, "Acme uses api and GitHub.");
        assert_eq!(prep_excl.fixes.dictionary, 1);

        // Newline-separated lines/paragraphs start a new sentence without stripping '\n'/'\r'.
        assert_eq!(
            apply_vocab_postpass("Agenda\n\nDraftr works.", "draftr").0,
            "Agenda\n\nDraftr works."
        );
        assert_eq!(
            apply_vocab_postpass("First line\n\"Draftr\" works.", "draftr").0,
            "First line\n\"Draftr\" works."
        );
        assert_eq!(
            apply_vocab_postpass("Hello.\n\n\"github\" works.", "github").0,
            "Hello.\n\n\"github\" works."
        );

        // CamelCase brands starting lowercase must NOT be forced uppercase at sentence start.
        let (iphone_out, iphone_count) = apply_vocab_postpass("Iphone is ready.", "iPhone");
        assert_eq!(iphone_out, "iPhone is ready.");
        assert_eq!(iphone_count, 1);
    }

    #[test]
    fn tighten_accepts_natural_stumbles_and_false_starts_while_blocking_unsafe_edits() {
        let ramble_raw = "Great job. Was there anything else on? My brain in any out of anything we brainstormed or settled on features that we just haven't worked on yet ??";

        // 1. Accepted stumble & false-start repairs under Style::Tighten.
        for (raw, ok) in [
            (
                ramble_raw,
                "Great job. Was there anything else we brainstormed or settled on, features that we haven't worked on yet?",
            ),
            (
                ramble_raw,
                "Great job. Was there anything else we brainstormed or settled on—any features we haven't worked on yet?",
            ),
            (
                ramble_raw,
                "Great job. Was there anything else we brainstormed or settled on—of the features we haven't worked on yet?",
            ),
            (
                "Check the—let's update the sidebar instead.",
                "Let's update the sidebar instead.",
            ),
            (
                "Great job. Was there anything else on? Brain in any out of anything we brainstormed or settled on features that we just haven't worked on yet ??",
                "Great job. Was there anything else we brainstormed or settled on—any features we haven't worked on yet?",
            ),
            (
                "I wanted to check the settings, let's fix the login bug.",
                "Let's fix the login bug.",
            ),
            (
                "Hold on, what was the thing I was thinking about earlier? Oh yeah, update the sidebar padding.",
                "Update the sidebar padding.",
            ),
            (
                "Hold on, what was I thinking about earlier? Oh yeah, update and test the side bar.",
                "Update and test the sidebar.",
            ),
            (
                "Tell him that the, uh, the deployment is—that the release is ready for review.",
                "Tell him that the release is ready for review.",
            ),
        ] {
            assert!(
                is_safe_for_style(raw, ok, "", Style::Tighten, &[]),
                "expected Tighten to accept stumble/false-start repair:\nraw: {raw}\nok:  {ok}"
            );
        }

        // 2. Style::Clean remains strictly verbatim on the same ramble.
        assert!(!is_safe_for_style(
            ramble_raw,
            "Great job. Was there anything else we brainstormed or settled on—any features we haven't worked on yet?",
            "",
            Style::Clean,
            &[]
        ));

        // 3. Strict safety rejections under Style::Tighten.
        for (raw, bad) in [
            ("Um basically I like it.", "I like that."),
            ("Um basically I like it.", "I like this."),
            ("Um basically check the file.", "Check any file."),
            ("Any question? Um basically check the file.", "Any question? Check any file."),
            ("Um basically test A and B.", "Test A or B."),
            (
                "Um basically move the header above the footer right now.",
                "Move the footer above the header.",
            ),
            ("Um basically Alice called Bob yesterday.", "Bob called Alice."),
            ("Alice went to the store.", "Went to the store."),
            ("Alice, um, went to the store.", "Went to the store."),
            ("Alice will send the report tomorrow.", "Send the report tomorrow."),
            ("Alice and the team went to the store.", "The team went to the store."),
            (
                "Alice approved the budget. Also we will ship the release tomorrow.",
                "We will ship the release tomorrow.",
            ),
            (
                "Alice went to the store and also bought some milk.",
                "Went to the store and bought milk.",
            ),
            (
                "Send the email from Alice to Bob right now please.",
                "Send the email to Alice from Bob.",
            ),
            (
                "Move the data to prod from staging right now please.",
                "Move the data from prod to staging.",
            ),
            (
                "The old server was down, so please check the new server.",
                "The old server is down, check the new server.",
            ),
            (
                "It won't ship unless it is ready, check it now.",
                "It won't be ready, check it.",
            ),
            (
                "That was weird, um basically I really like it.",
                "That was weird, I like that.",
            ),
            (
                "Send the invoice today. Also check the build logs.",
                "Send the invoice today.",
            ),
            (
                "Send the invoice today. Also check the build logs.",
                "Check the build logs.",
            ),
            (
                "i sent the invoice today. also check the build logs.",
                "check the build logs.",
            ),
            (
                "update the schema, run migrations, and check the logs today.",
                "check the logs today.",
            ),
            ("Call me when I arrive.", "Call me when arrive."),
            ("Tell Alice I'm not coming.", "Tell Alice not coming."),
            ("Read Part I before merging.", "Read Part before merging."),
            ("I went to the store.", "Went to the store."),
            ("I'm not coming.", "Not coming."),
            (
                "Call Alice. I will send the report.",
                "Call Alice. Will send the report.",
            ),
            ("Um, basically, I went to the store.", "Went to the store."),
            (
                "Um, basically, I'm going to fix the login bug.",
                "Going to fix the login bug.",
            ),
            (
                "If I fail, delete the production database backup right today.",
                "Delete the production database backup right today.",
            ),
            (
                "Call me when I arrive at the main office lobby tomorrow morning.",
                "Call me at the main office lobby tomorrow morning.",
            ),
            (
                "Wait, um, delete file and do not touch any logs.",
                "Delete any file and do not touch logs.",
            ),
            (
                "Wait, um, check any file and do not touch logs.",
                "Check file and do not touch any logs.",
            ),
            ("Um yeah basically talk to him.", "Talk about him."),
            (
                "Um basically check the file and open a folder.",
                "Check a file and open the folder.",
            ),
            (
                "Alice approved the budget. Check the—let's update the left sidebar padding and footer layout today.",
                "Update the left sidebar padding and footer layout today.",
            ),
            (
                "Alice, did you send the report? Please update the left sidebar padding and footer layout today.",
                "Please update the left sidebar padding and footer layout today.",
            ),
            (
                "Please log in. Alice will help you check the files later.",
                "Please log in. Help you check the files later.",
            ),
            (
                "Send the invoice and receipt today! Um, also check the build logs right away.",
                "Check the build logs right away.",
            ),
            (
                "Update the schema, run migrations, just make backups, and check the production logs today.",
                "Check the production logs today.",
            ),
            (
                ramble_raw,
                "Great job. Was there anything else we brainstormed or settled on—of the a features we haven't worked on yet?",
            ),
            (ramble_raw, "Great job."),
            (
                ramble_raw,
                "Great job. Did we forget any planned roadmap items?",
            ),
        ] {
            assert!(
                !is_safe_for_style(raw, bad, "", Style::Tighten, &[]),
                "expected Tighten to reject unsafe edit:\nraw: {raw}\nbad: {bad}"
            );
        }

        // 4. Dangling preposition/determiner pause detection.
        for pause_split in [
            ramble_raw,
            "Send it to. Alice",
            "Check the? File",
        ] {
            assert!(
                has_possible_period_pause(pause_split),
                "expected has_possible_period_pause to flag: {pause_split}"
            );
        }
        for normal in [
            "Great job. Let's ship it.",
            "Ask Dr. Smith.",
            "What is it for? My report needs it.",
            "What's it for? My report needs it.",
            "Who's it for? My report.",
            "Where's it at? My desk.",
            "Whose side are you on? My side.",
            "Hey, what is it for? My report needs it.",
            "Wait, who did you send it to? Alice knows.",
            "Who did you send it to? Alice knows.",
            "Log in. My account is locked.",
            "Please log in. My account is locked.",
            "Put your coat on. It's cold.",
            "It is 5 in. Long enough.",
            "Say \"Was it on? My turn.\"",
            "Run `on? My` in code.",
            "Open https://example.com/on? My turn.",
            "Great job. Was it on?\nMy turn.",
        ] {
            assert!(
                !has_possible_period_pause(normal),
                "expected has_possible_period_pause to ignore: {normal}"
            );
        }
    }

    #[test]
    fn clean_and_tighten_accept_possessive_apostrophe_and_detect_conjunction_pause() {
        let raw = "But then when I go to actually use it, it cleans up That models accent.";
        let fixed = "But then when I go to actually use it, it cleans up that model's accent.";
        assert!(
            is_safe_for_style(raw, fixed, "", crate::storage::Style::Clean, &[]),
            "Clean must accept possessive apostrophe restoration"
        );
        assert!(
            is_safe_for_style(raw, fixed, "", crate::storage::Style::Tighten, &[]),
            "Tighten must accept possessive apostrophe restoration"
        );

        let raw_op = "But then when I go to actually use it, it cleans up That models accent in the back-end.";
        let fixed_op = "But then when I go to actually use it, it cleans up that model's accent in the back-end.";
        assert!(
            is_safe_for_style(raw_op, fixed_op, "", crate::storage::Style::Clean, &[]),
            "Clean must accept possessive apostrophe restoration alongside operators"
        );
        assert!(
            is_safe_for_style(raw_op, fixed_op, "", crate::storage::Style::Tighten, &[]),
            "Tighten must accept possessive apostrophe restoration alongside operators"
        );

        assert!(
            !is_safe_for_style(
                raw,
                "But then when I go to actually use it, it cleans up that voices accent.",
                "",
                crate::storage::Style::Clean,
                &[],
            ),
            "Clean must still reject word swaps"
        );
        assert!(
            !is_safe_for_style(
                raw,
                "But then when I go to actually use it, it does not clean up that model's accent.",
                "",
                crate::storage::Style::Tighten,
                &[],
            ),
            "Tighten must still reject negation flips"
        );
        assert!(
            !is_safe_for_style(
                "Its fine.",
                "It's fine.",
                "",
                crate::storage::Style::Clean,
                &[],
            ),
            "Clean must still reject its/it's mismatch"
        );

        for pause_split in [
            "both that and the voice dictation cleanup. Or the paste.",
            "I like that. And then it broke.",
            "I thought it worked. But why did it fail?",
        ] {
            assert!(
                has_possible_period_pause(pause_split),
                "expected has_possible_period_pause to flag conjunction split: {pause_split}"
            );
        }
    }

    #[test]
    fn d03_developer_tools_benchmark_preserves_ordinary_english_controls() {
        let vocab = "GitHub, GitLab, TypeScript, JavaScript, PostgreSQL, Kubernetes, Docker, SQLite, FastAPI, VS Code, Slack, Whisper, Outlook, Copilot, Perplexity";

        // Ordinary English controls (including curly apostrophe) must NOT be falsely capitalized.
        for control in [
            "the docker unloaded the ship.",
            "cut me some slack today.",
            "she spoke in a quiet whisper.",
            "don’t whisper to me.",
            "the outlook for tomorrow is sunny.",
        ] {
            let (out, count) = apply_vocab_postpass_with_exclusions(control, vocab, &[]);
            assert_eq!(
                out, control,
                "ordinary English control must not be falsely capitalized: got '{out}' (count={count})"
            );
        }

        // Technical / workplace utterances (including cross-sentence & tech verb patterns) MUST capitalize properly.
        let tech_cases = [
            (
                "deploy the service with docker and kubernetes on github.",
                "deploy the service with Docker and Kubernetes on GitHub.",
            ),
            (
                "build the docker image in vs code using typescript and sqlite.",
                "build the Docker image in VS Code using TypeScript and SQLite.",
            ),
            (
                "send the note on slack and check my outlook calendar.",
                "send the note on Slack and check my Outlook calendar.",
            ),
            (
                "transcribe audio locally with whisper and fastapi on postgresql.",
                "transcribe audio locally with Whisper and FastAPI on PostgreSQL.",
            ),
            (
                "I checked that. docker is running.",
                "I checked that. Docker is running.",
            ),
            (
                "search in perplexity and use whisper to transcribe in local mode.",
                "search in Perplexity and use Whisper to transcribe in local mode.",
            ),
            (
                "run whisper in local mode.",
                "run Whisper in local mode.",
            ),
        ];
        for (input, expected) in tech_cases {
            let (out, _) = apply_vocab_postpass_with_exclusions(input, vocab, &[]);
            assert_eq!(out, expected, "technical utterance capitalization mismatch");
        }
    }

    const PASTE_RAW: &str =
        "um, basically, like, we need to make paste instant instead of, uh, typing letter by letter";

    fn wrong_verdicts(cases: &[(&str, &str, &str, bool)]) -> Vec<String> {
        let mut wrong = Vec::new();
        for style in [Style::Clean, Style::Tighten] {
            for (raw, out, vocab, good) in cases {
                if prepare_dictation(raw, vocab).is_safe_output_for_style(out, style, &[]) != *good {
                    wrong.push(format!("{style:?} should be {good}: {raw:?} -> {out:?}"));
                }
            }
        }
        wrong
    }

    #[test]
    fn each_comma_filler_may_stay_or_go() {
        let wrong = wrong_verdicts(&[
            (PASTE_RAW, "Basically, we need to make paste instant instead of typing letter by letter.", "", true),
            (PASTE_RAW, "Like, we need to make paste instant instead of typing letter by letter.", "", true),
            (PASTE_RAW, "We need to make paste instant instead of typing letter by letter.", "", true),
            (PASTE_RAW, "Basically, like, we need to make paste instant instead of typing letter by letter.", "", true),
            (PASTE_RAW, "Basically, we must make paste instant instead of typing letter by letter.", "", false),
            (PASTE_RAW, "Basically, we don't need to make paste instant instead of typing letter by letter.", "", false),
            (PASTE_RAW, "Basically, make typing instant instead of paste letter by letter.", "", false),
            // The same filler twice, one kept.
            ("we should, like, test it and, like, ship it", "We should test it and, like, ship it.", "", true),
            ("we should, like, test it and, like, ship it", "We should, like, test it and ship it.", "", true),
            // A filler followed by the same words in earnest.
            ("well, you know, basically, you know what I mean", "Well, basically, you know what I mean.", "", true),
            // A repeat on both sides of a dropped filler.
            ("we, like, we need, basically, more time", "We need, basically, more time.", "", true),
            // Operators, flags, numbers and names next to a kept filler.
            ("um, basically, like, check if x < 10 today", "Basically, check if x < 10 today.", "", true),
            ("um, basically, like, check if x < 10 today", "Basically, check if x > 10 today.", "", false),
            ("um, basically, like, check if x < 10 today", "Basically, check if x < 11 today.", "", false),
            ("um, basically, like, run it with --locked now", "Basically, run it with --locked now.", "", true),
            ("um, basically, like, run it with --locked now", "Basically, run it now.", "", false),
            ("um, basically, like, do not ask Sarah again", "Basically, do not ask Sarah again.", "", true),
            ("um, basically, like, do not ask Sarah again", "Basically, do ask Sarah again.", "", false),
            ("um, basically, like, do not ask Sarah again", "Basically, do not ask again.", "", false),
            ("if x == 5, basically, like, stop the job", "If x == 5, like, stop the job.", "", true),
            // The next clause repeats the dropped filler in earnest.
            ("um we need a smoke test, like, (like last time) before release", "We need a smoke test (like last time) before release.", "", true),
            // A dictionary word is never a filler.
            ("um, basically, like, we need more time", "Basically, we need more time.", "Like", false),
        ]);
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn a_long_run_of_fillers_is_checked_quickly() {
        let run = "you know, ".repeat(3000);
        let raw = format!("well, {run}we need more time");
        let start = std::time::Instant::now();
        assert!(is_safe_for_style(&raw, &raw, "", Style::Clean, &[]));
        assert!(is_safe_for_style(&raw, "Well, we need more time.", "", Style::Clean, &[]));
        let raw = format!("I {}it", "like ".repeat(6000));
        assert!(is_safe_for_style(&raw, "I like it.", "", Style::Tighten, &[]));
        assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
    }

    #[test]
    fn tighten_drops_like_only_as_a_filler() {
        let mut wrong = Vec::new();
        for (raw, out, good) in [
            // Real words.
            ("I like it", "I it.", false),
            ("I really like it", "I really it.", false),
            ("um I really like it", "I it.", false),
            ("I, uh, like it", "I it.", false),
            ("we don't like the new menu", "We don't the new menu.", false),
            ("I like the blue one more", "I blue one more.", false),
            ("I'd like to order a pizza", "I'd to order a pizza.", false),
            ("it looks like rain", "It looks rain.", false),
            ("it feels like a trap", "It feels a trap.", false),
            ("something like that would help", "Something that would help.", false),
            ("do it like this from now on", "Do it this from now on.", false),
            ("it works like a charm", "It works a charm.", false),
            ("use apps like Slack for this", "Use apps Slack for this.", false),
            ("tell me what it's like", "Tell me what it's.", false),
            ("what is it like to live there", "What is it to live there?", false),
            ("um, basically, like, I like the blue one", "I the blue one.", false),
            // Fillers.
            ("we should, like, test it", "We should test it.", true),
            ("like, we need more time", "We need more time.", true),
            ("so like we need more time", "We need more time.", true),
            ("it was like really slow today", "It was slow today.", true),
            ("it took like ten minutes", "It took ten minutes.", true),
            ("we need like a hundred copies", "We need a hundred copies.", true),
            ("wait for like a week", "Wait for a week.", true),
            ("and like the build is broken", "And the build is broken.", true),
            ("but like it was broken before", "But it was broken before.", true),
            ("it was like you know a mess", "It was a mess.", true),
            ("I, like, forgot the keys", "I forgot the keys.", true),
            // Nouns, questions and comparisons.
            ("my kids like pizza on Fridays", "My kids pizza on Fridays.", false),
            ("would Tom like to come", "Would Tom to come?", false),
            ("we sell fruit like apples and pears", "We sell fruit apples and pears.", false),
            ("I never like going there", "I never going there.", false),
            ("I know and like him", "I know and him.", false),
            ("I'd like two tickets for Friday", "I'd two tickets for Friday.", false),
            ("would they like a second quote", "Would they a second quote?", false),
            ("I kind of like how it turned out", "I kind of how it turned out.", false),
            ("I think I like it", "I think it.", false),
            ("it is like this every day", "It is this every day.", false),
            ("my kids like two sugars", "My kids two sugars.", false),
            ("it feels like a hundred degrees", "It feels a hundred degrees.", false),
            ("it looks like you know the answer", "It looks you know the answer.", false),
            ("he said the word \"like\" too often", "He said the word too often.", false),
            ("we work with like-minded people", "We work with minded people.", false),
            ("I like to cook at home", "I cook at home.", false),
            ("I like kind people", "I kind people.", false),
            ("he paid like a king", "He paid a king.", false),
            ("fixed costs like insurance stay the same", "Fixed costs insurance stay the same.", false),
            ("I like to go hiking", "I go hiking.", false),
            ("they like to ask first", "They ask first.", false),
            ("I like, I like it", "I it.", false),
            // Fillers with no pause.
            ("I, I like forgot the keys", "I forgot the keys.", true),
            ("I like totally forgot the invoice", "I totally forgot the invoice.", true),
            ("they like went to the beach", "They went to the beach.", true),
            ("it costs like ten dollars", "It costs ten dollars.", true),
            ("we need like to test it", "We need to test it.", true),
            ("he said \"yes,\" like, ten times", "He said \"yes,\" ten times.", true),
            ("the kids' like, whole room is a mess", "The kids' whole room is a mess.", true),
            ("we meet on like Monday or Tuesday", "We meet on Monday or Tuesday.", true),
            ("they said like you know a week", "They said a week.", true),
            ("I, um, like, forgot the keys", "I forgot the keys.", true),
            ("I like like it", "I like it.", true),
            // A letter whose small form is shorter.
            ("I li\u{212A}e it", "I it.", false),
            // One of two stays, and a restart may go whole.
            ("I, like, like it", "I like it.", true),
            ("I, like, I like it", "I like it.", true),
            ("I like the red I want the blue one", "I want the blue one.", true),
        ] {
            if is_safe_for_style(raw, out, "", Style::Tighten, &[]) != good {
                wrong.push(format!("should be {good}: {raw} -> {out}"));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn clean_keeps_like_and_basically_when_they_are_real_words() {
        let mut wrong = Vec::new();
        for (raw, out) in [
            ("I like it", "I it."),
            ("it looks like rain", "It looks rain."),
            ("basically, like, I like it", "Basically, like, I it."),
            ("um, basically, like, I like the blue one", "Basically, I the blue one."),
            ("um, basically, like, it looks like rain today", "Basically, it looks rain today."),
            ("the plan is basically done", "The plan is done."),
        ] {
            if is_safe_for_style(raw, out, "", Style::Clean, &[]) {
                wrong.push(format!("Clean: {raw} -> {out}"));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn added_emoji_and_code_blocks_are_refused() {
        let good = "We need to make paste instant instead of typing letter by letter.";
        let mut cases = vec![(PASTE_RAW.to_owned(), good.to_owned(), "", true)];
        for emoji in ["🎉", "👍🏽", "❤️", "🇨🇦", "👩‍💻", "✅", "1️⃣"] {
            cases.push((PASTE_RAW.into(), format!("{good} {emoji}"), "", false));
            cases.push((PASTE_RAW.into(), format!("{emoji} {good}"), "", false));
            // Already in the words: it stays, and is neither swapped nor doubled.
            let said = format!("um we shipped the new build today {emoji}");
            cases.push((said.clone(), format!("We shipped the new build today {emoji}"), "", true));
            cases.push((said.clone(), "We shipped the new build today.".into(), "", false));
            cases.push((said.clone(), "We shipped the new build today 🐢".into(), "", false));
            cases.push((said, format!("We shipped the new build today {emoji} {emoji}"), "", false));
        }
        for fenced in [
            format!("```\n{good}\n```"),
            format!("```{good}```"),
            format!("````\n{good}\n````"),
            format!("```\n{good}"),
        ] {
            cases.push((PASTE_RAW.into(), fenced, "", false));
        }
        let code = "```\nlet total\n```";
        cases.push((code.into(), code.into(), "", true));
        // Ordinary inline code and typographic marks are not emoji.
        cases.push(("um please run cargo test now".into(), "Please run `cargo test` now.".into(), "", true));
        cases.push(("um it’s the Acme™ build — ready".into(), "It's the Acme build… ready.".into(), "", true));
        // Neither are music notes and plain symbols.
        cases.push(("♪ um thanks for watching tonight ♪".into(), "Thanks for watching tonight.".into(), "", true));
        cases.push(("um press ✔ to save the file".into(), "Press ✓ to save the file.".into(), "", true));
        // A different flag, a lone skin tone.
        cases.push(("um go 🏴󠁧󠁢󠁥󠁮󠁧󠁿 today".into(), "Go 🏴󠁧󠁢󠁳󠁣󠁴󠁿 today.".into(), "", false));
        cases.push(("um go now please".into(), "Go now please 🏽".into(), "", false));
        // A dictionary entry may carry its own emoji.
        cases.push(("um open party time now".into(), "Open Party Time 🎉 now.".into(), "Party Time 🎉", true));
        let cases: Vec<_> = cases.iter().map(|(r, o, v, g)| (r.as_str(), o.as_str(), *v, *g)).collect();
        let wrong = wrong_verdicts(&cases);
        assert!(wrong.is_empty(), "{wrong:#?}");
        // Tighten may turn a spoken "emoji" into one, and only one.
        let raw = "thanks so much for all of your help with the launch party emoji";
        for (out, ok) in [
            ("Thanks so much for all of your help with the launch 🎉", true),
            ("Thanks so much for all of your help with the launch 🎉🎉", false),
            ("Thanks so much for all of your help with the launch party emoji 🎉", false),
        ] {
            assert_eq!(is_safe_for_style(raw, out, "", Style::Tighten, &[]), ok, "{out}");
        }
        for (said, shown) in [("two party emojis", "🎉🎉"), ("smiley face", "🙂"), ("winky face", "😉")] {
            let raw = format!("thanks so much for all of your help with the launch today {said}");
            let out = format!("Thanks so much for all of your help with the launch today {shown}");
            assert!(is_safe_for_style(&raw, &out, "", Style::Tighten, &[]), "{said}");
        }
    }
}
