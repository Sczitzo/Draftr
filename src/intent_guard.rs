//! Checks a Prompt Lab rewrite against the user's own rules before it replaces their draft.
//!
//! Word matching cannot tell whether a reworded rule still holds. So a rule line that is no longer there word
//! for word becomes a question for the checking model, which reads both texts anyway. Only blunt breaks, such
//! as "do not delete user files" turned into "delete user files", are rejected here.

use crate::cleanup;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;

const MAX_DOUBTS: usize = 12;
const MAX_RULE_CHARS: usize = 220;
/// Longer runs of text without punctuation are cut here, so a change in one place does not flag all of it.
const MAX_UNIT_WORDS: usize = 80;

#[derive(Clone, Debug, Default)]
pub(crate) struct IntentDiffReport {
    pub ceiling: Option<f64>,
    pub reason: Option<String>,
    pub auto_reject: bool,
    /// The user's rules that may have been lost, in their own words, for the checking model to verify.
    pub doubts: Vec<String>,
}

impl IntentDiffReport {
    pub(crate) fn apply_cap(&mut self, cap: f64, reason: impl Into<String>, auto_reject: bool) {
        if self.ceiling.is_none_or(|cur| cap < cur) {
            self.ceiling = Some(cap);
            self.reason = Some(reason.into());
        }
        self.auto_reject |= auto_reject;
    }

    fn doubt(&mut self, rule: &str) {
        if self.doubts.len() > MAX_DOUBTS {
            return;
        }
        let rule: String = rule.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_RULE_CHARS).collect();
        if rule.is_empty() || self.doubts.contains(&rule) {
            return;
        }
        // Never drop a doubt without saying so.
        let full = self.doubts.len() == MAX_DOUBTS;
        self.doubts.push(if full { "Every other ban, limit and approval step the user wrote.".to_owned() } else { rule });
    }

    /// Reject, unless a checked item or note asks for a change here. Then the checking model decides.
    fn reject(&mut self, asked_for: bool, cap: f64, reason: String) {
        if asked_for {
            self.doubt(&format!("Check whether the user's notes really ask for this: {reason}."));
        } else {
            self.apply_cap(cap, reason, true);
        }
    }
}

/// A sentence, list item or heading.
struct Unit {
    words: Range<usize>,
    /// The heading or lead-in line this unit sits under.
    parent: Option<usize>,
    /// The text without punctuation, so equal wording compares equal.
    plain: String,
    is_heading: bool,
}

/// A prompt split into words and units. Offsets index both `raw` and `lower`.
struct Prompt {
    raw: String,
    lower: String,
    words: Vec<Range<usize>>,
    units: Vec<Unit>,
}

/// Models swap apostrophes, hyphens and spaces freely. Same byte length in `raw` and `lower` follows from ASCII case.
fn normalize(text: &str) -> String {
    text.replace(['\u{2019}', '\u{2018}', '\u{02BC}'], "'").replace(['\u{2010}', '\u{2011}'], "-").replace('\u{A0}', " ").replace("\\_", "_")
}

/// Length of a leading heading, quote, bullet or number marker, and what kind of line it starts.
fn line_marker(line: &str) -> (usize, LineKind) {
    let body = line.trim_start();
    let level = body.bytes().take_while(|&b| b == b'#').count();
    let mut kind = if (1..=6).contains(&level) { LineKind::Heading(level) } else { LineKind::Text };
    let mut rest = body.trim_start_matches(['#', '>', ' ']);
    while let Some(after) = rest.strip_prefix(['-', '*', '+', '\u{2022}']).filter(|a| a.starts_with(' ')) {
        kind = LineKind::Bullet;
        rest = after.trim_start();
    }
    let plain = rest.trim_start_matches(['*', '_']);
    let digits = plain.bytes().take_while(u8::is_ascii_digit).count();
    let label = if (1..=2).contains(&digits) {
        digits
    } else {
        usize::from(digits == 0 && plain.starts_with(|c: char| c.is_ascii_alphabetic()))
    };
    let after = &plain[label..];
    if label > 0 && (after.starts_with(") ") || (digits > 0 && after.starts_with(". "))) {
        if kind == LineKind::Text {
            kind = LineKind::Number;
        }
        rest = &after[2..];
    }
    (line.len() - rest.len(), kind)
}

#[derive(Clone, Copy, PartialEq)]
enum LineKind {
    Text,
    Heading(usize),
    Bullet,
    Number,
}

impl Prompt {
    fn parse(text: &str) -> Self {
        let raw = normalize(text);
        let lower = raw.to_ascii_lowercase();
        let mut words = Vec::new();
        let mut units: Vec<Unit> = Vec::new();
        // Lines the next one may sit under, outermost first.
        let mut open: Vec<(LineKind, usize, usize)> = Vec::new();
        let mut offset = 0usize;
        for line in lower.split_inclusive('\n') {
            let line_start = offset;
            offset += line.len();
            let indent = line.len() - line.trim_start().len();
            let (skip, kind) = line_marker(line);
            open.retain(|&(above, at, _)| match (above, kind) {
                (LineKind::Heading(a), LineKind::Heading(b)) => a < b,
                (LineKind::Heading(_), _) => true,
                (_, LineKind::Text | LineKind::Heading(_)) => line.trim().is_empty(),
                (LineKind::Text, _) => true,
                (above, kind) => at < indent || (at == indent && above != kind),
            });
            let parent = open.last().map(|&(_, _, unit)| unit);
            let first_unit = units.len();
            let mut from = words.len();
            let mut at = skip;
            while at < line.len() {
                let rest = &line[at..];
                let len = rest.bytes().take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'\'')).count();
                if len > 0 {
                    let word = &rest[..len];
                    let start = line_start + at + (len - word.trim_start_matches('\'').len());
                    let end = start + word.trim_matches('\'').len();
                    if end > start {
                        words.push(start..end);
                    }
                    at += len;
                    continue;
                }
                let c = rest.chars().next().unwrap_or(' ');
                at += c.len_utf8();
                let next = line[at..].chars().next().unwrap_or(' ');
                let closes = next.is_whitespace() || matches!(next, '"' | '\'' | ')' | '*' | '_' | '`');
                let stops = c == '\u{2014}' || (matches!(c, '.' | '!' | '?' | ';') && closes);
                if words.len() > from && (stops || words.len() - from >= MAX_UNIT_WORDS) {
                    units.push(Unit { words: from..words.len(), parent, plain: String::new(), is_heading: false });
                    from = words.len();
                }
            }
            if words.len() > from {
                units.push(Unit { words: from..words.len(), parent, plain: String::new(), is_heading: false });
            }
            if units.len() > first_unit {
                let last = units.len() - 1;
                units[last].is_heading = matches!(kind, LineKind::Heading(_));
                open.push((kind, indent, last));
            }
        }
        for unit in &mut units {
            let text = &lower[words[unit.words.start].start..];
            let end = words[unit.words.end - 1].end - words[unit.words.start].start;
            // Keep a sign or unit that touches the ends, as in "$50" or "20%".
            let lead = &lower[..words[unit.words.start].start];
            let before = lead
                .chars()
                .next_back()
                .filter(|c| "$\u{a3}\u{20ac}<>-+".contains(*c))
                .or(lead.trim_end().chars().next_back().filter(|c| "\u{2264}\u{2265}".contains(*c)));
            let after = text[end..].chars().next().filter(|c| "%+".contains(*c));
            unit.plain = plain_text(&format!(
                "{}{}{}",
                before.map(String::from).unwrap_or_default(),
                &text[..end],
                after.map(String::from).unwrap_or_default()
            ));
        }
        Self { raw, lower, words, units }
    }

    fn text(&self, i: usize) -> &str {
        &self.lower[self.words[i].clone()]
    }

    /// What stands between word `i` and the next one.
    fn gap(&self, i: usize) -> &str {
        self.words.get(i + 1).map_or("", |next| &self.lower[self.words[i].end..next.start])
    }

    /// The user's own wording of a unit. A long run-on gives one part for each ban in it.
    fn quotes(&self, unit: &Unit) -> Vec<&str> {
        let (first, end) = (unit.words.start, self.words[unit.words.end - 1].end);
        let whole = &self.raw[self.words[first].start..end];
        if whole.len() <= MAX_RULE_CHARS {
            return vec![whole];
        }
        let mut quotes = Vec::new();
        let mut covered = 0;
        for i in unit.words.clone().filter(|&i| is_ban(self.text(i))) {
            if self.words[i].start >= covered {
                let start = self.words[i.saturating_sub(3).max(first)].start;
                quotes.push(&self.raw[start..end]);
                covered = start + MAX_RULE_CHARS - 40;
            }
        }
        if quotes.is_empty() {
            let rule = unit.words.clone().find(|&i| is_rule_word(self.text(i))).unwrap_or(first);
            quotes.push(&self.raw[self.words[rule.saturating_sub(3).max(first)].start..end]);
        }
        quotes
    }

    /// The heading or lead-in directly above a unit.
    fn section(&self, unit: &Unit) -> Option<&str> {
        unit.parent.map(|at| self.units[at].plain.as_str())
    }

    /// The headings above a unit that themselves state a rule, innermost first.
    fn rule_headings<'a>(&'a self, unit: &'a Unit) -> impl Iterator<Item = &'a Unit> {
        std::iter::successors(unit.parent, |&at| self.units[at].parent)
            .map(|at| &self.units[at])
            .filter(|above| above.words.clone().any(|i| is_heading_cue(self.text(i))))
    }

    /// Same words under the same rule headings.
    fn key(&self, unit: &Unit) -> String {
        let mut key = unit.plain.clone();
        for above in self.rule_headings(unit) {
            key.push_str(" | ");
            key.push_str(&above.plain);
        }
        key
    }

    /// The rest of the unit after word `i` that names what the verb acts on, and whether nothing narrows it.
    /// "User files", "`com.example.app`" and "real production assets" are objects. "Tests in src" is narrowed.
    fn object_after(&self, i: usize, end: usize) -> (Vec<String>, bool) {
        let mut object = Vec::new();
        let mut j = i + 1;
        while j < end {
            let word = self.text(j);
            if self.gap(j - 1).contains(['(', ')', ',', ';', ':']) || matches!(word, "and" | "or" | "nor" | "because" | "since" | "even") {
                return (object, true);
            }
            if object.is_empty() && is_determiner(word) {
                j += 1;
                continue;
            }
            if is_link(word) || object.len() == 4 {
                return (object, false);
            }
            let first = j;
            while j + 1 < end && !self.gap(j).is_empty() && self.gap(j).chars().all(|c| "./\\-_:@".contains(c)) {
                j += 1;
            }
            object.push(if first == j { stem(word) } else { self.lower[self.words[first].start..self.words[j].end].to_owned() });
            j += 1;
        }
        (object, true)
    }

    /// Whether a line allows something: "unless they are old", "you may delete the rest", "anything else is fine".
    fn adds_exception(&self, unit: &Unit) -> bool {
        let opens = self.text(unit.words.start);
        matches!(opens, "but" | "only" | "apart")
            || unit.words.clone().any(|i| match self.text(i) {
                "unless" | "except" | "excluding" | "exception" | "exceptions" | "fine" | "fair" | "okay" | "ok" | "allowed" | "free" => true,
                "may" | "can" => i > unit.words.start && self.text(i - 1) == "you",
                _ => false,
            })
    }

    /// Whether the text plainly orders this word: it opens a sentence, step or clause, and no ban comes before it.
    fn is_order(&self, unit: &Unit, i: usize) -> bool {
        let start = unit.words.start;
        let opens = if i == start {
            true
        } else {
            let gap = self.gap(i - 1);
            let next_joins = i + 1 < unit.words.end && matches!(self.text(i + 1), "and" | "or");
            gap.contains(':')
                || (gap.contains(',') && !next_joins)
                || matches!(self.text(i - 1), "and" | "then" | "just" | "now" | "please" | "also")
                || (i == start + 1 && self.text(start).ends_with("ly"))
        };
        // "Check the model, build, and version" is a list of things.
        opens
            && !(i + 1 < unit.words.end && self.gap(i).contains(','))
            && !unit.is_heading
            && self.rule_headings(unit).next().is_none()
            && !(start..i).any(|j| {
                is_ban(self.text(j))
                    || matches!(self.text(j), "would" | "might" | "could" | "may" | "whether" | "how" | "what" | "which" | "to")
            })
    }

    /// Every "verb object" the text plainly orders, for each length of the object.
    fn orders(&self) -> HashSet<String> {
        let mut orders = HashSet::new();
        for unit in &self.units {
            for i in unit.words.clone().filter(|&i| self.is_order(unit, i)) {
                let mut key = stem(self.text(i));
                for part in self.object_after(i, unit.words.end).0 {
                    key.push(' ');
                    key.push_str(&part);
                    orders.insert(key.clone());
                }
            }
        }
        orders
    }
}

/// Lowercase words without quotes, emphasis or closing punctuation, with every plain "do not" written one way.
fn plain_text(text: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for token in text.split_whitespace() {
        match token.trim_matches(['*', '`', '"', '\'', '(', ')', ',', ':', ';', '.', '!', '?', '[', ']']) {
            "" | "please" => {}
            "never" | "don't" | "dont" | "not" => {
                if out.last() == Some(&"do") {
                    out.pop();
                }
                out.push("not");
            }
            word => out.push(word),
        }
    }
    out.join(" ")
}

fn is_ban(word: &str) -> bool {
    word.ends_with("n't")
        || matches!(
            word,
            "no" | "not" | "never" | "nor" | "neither" | "none" | "nobody" | "nothing" | "without" | "avoid" | "refrain"
                | "forbidden" | "prohibited" | "banned" | "cannot" | "dont" | "cant" | "wont" | "shouldnt" | "mustnt" | "isnt"
                | "arent" | "doesnt" | "don'ts" | "donts" | "stop" | "hands" | "limits" | "except"
        )
}

/// Words that mark a line as a rule: a ban, a limit, a condition or a point where the user decides.
fn is_rule_word(word: &str) -> bool {
    is_ban(word)
        || word.starts_with(|c: char| c.is_ascii_digit())
        || matches!(
            word,
            "only" | "unless" | "until" | "must" | "limit" | "max" | "maximum" | "minimum" | "most" | "least" | "than" | "under"
                | "below" | "above" | "within" | "exceed" | "exactly" | "ask" | "asking" | "wait" | "check" | "confirm"
                | "confirmation" | "confirmed" | "permission" | "consent" | "go" | "ahead" | "sign" | "ok" | "okay" | "keep"
                | "leave" | "preserve" | "protected" | "alone" | "always" | "before" | "favor" | "prefer" | "practical"
                | "first" | "review" | "cap" | "capped" | "restrict" | "restricted" | "unchanged" | "untouched" | "stay"
                | "stays" | "remain" | "remains" | "same" | "dry" | "scope"
        )
        || word.starts_with("approv")
        || NUMBER_WORDS.iter().any(|(_, name)| *name == word)
}

/// Points where the user decides before the work goes on.
fn is_gate_word(word: &str) -> bool {
    matches!(word, "ask" | "wait" | "pause" | "stop" | "check" | "show" | "review" | "permission" | "consent")
        || word.starts_with("approv")
        || word.starts_with("confirm")
}

/// "One" is left out, because it is rarely a limit.
const NUMBER_WORDS: [(&str, &str); 22] = [
    ("2", "two"), ("3", "three"), ("4", "four"), ("5", "five"), ("6", "six"), ("7", "seven"), ("8", "eight"), ("9", "nine"),
    ("10", "ten"), ("12", "twelve"), ("15", "fifteen"), ("20", "twenty"), ("30", "thirty"), ("40", "forty"), ("45", "forty-five"),
    ("50", "fifty"), ("60", "sixty"), ("70", "seventy"), ("80", "eighty"), ("90", "ninety"), ("100", "hundred"), ("1000", "thousand"),
];

fn is_heading_cue(word: &str) -> bool {
    is_ban(word) || matches!(word, "only" | "protected" | "off" | "skip" | "leave" | "keep" | "bad" | "wrong" | "example" | "examples")
}

fn is_determiner(word: &str) -> bool {
    matches!(word, "the" | "a" | "an" | "any" | "all" | "my" | "your" | "our" | "their" | "its" | "this" | "that" | "these" | "those")
}

/// Words that end an object: "files *in* the archive", "me *the* reply".
fn is_link(word: &str) -> bool {
    is_ban(word)
        || is_determiner(word)
        || is_condition(word)
        || matches!(
            word,
            "in" | "on" | "at" | "by" | "for" | "with" | "from" | "into" | "to" | "of" | "as" | "about" | "over" | "under"
                | "inside" | "outside" | "instead" | "rather" | "than" | "other" | "only" | "me" | "it" | "them" | "us" | "him"
                | "her" | "is" | "are" | "so" | "but" | "that's" | "which" | "who" | "where" | "yourself"
        )
}

/// Words that tie a rule to a time or case, so the opposite order may be fine elsewhere.
fn is_condition(word: &str) -> bool {
    matches!(
        word,
        "if" | "when" | "unless" | "until" | "without" | "before" | "after" | "once" | "while" | "during" | "except" | "yet"
            | "now" | "first" | "phase" | "step" | "stage"
    )
}

/// Trim common endings so "dependencies" matches "dependency" and "deleting" matches "delete".
fn stem(word: &str) -> String {
    if let Some(base) = word.strip_suffix("ies").filter(|b| b.len() >= 2) {
        return format!("{base}y");
    }
    for ending in ["ing", "ed", "es", "s", "e"] {
        if let Some(base) = word.strip_suffix(ending).filter(|b| b.len() >= 3) {
            if !(ending == "s" && base.ends_with('s')) {
                return base.to_owned();
            }
        }
    }
    word.to_owned()
}

/// Whether a checked item or note asks to change something about `topic`.
fn relaxed_by_user(accepted_items: &[String], topic: &str) -> bool {
    const RELAX_CUES: [&str; 9] =
        ["remove", "drop", "relax", "allow", "enable", "change", "replace", "override", "instead"];
    let topic = topic.to_ascii_lowercase();
    let stems: HashSet<String> = words_of(&topic).map(stem).collect();
    accepted_items.iter().any(|item| {
        let item = item.to_ascii_lowercase();
        let named = item.contains(&topic) || words_of(&item).map(stem).any(|w| w.len() > 2 && stems.contains(&w));
        named && RELAX_CUES.iter().any(|cue| item.contains(cue))
    })
}

fn words_of(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty())
}

/// What a ban names, as "verb object", and whether it is an outright "do not X".
fn banned_act(prompt: &Prompt, unit: &Unit) -> Option<(usize, Vec<String>, bool)> {
    let words = unit.words.clone();
    let cue = words.clone().find(|&i| is_ban(prompt.text(i)));
    let (head, commands) = match cue {
        Some(cue) => {
            let helper = matches!(prompt.text(cue), "not") && cue > words.start && matches!(prompt.text(cue - 1), "do" | "must" | "should");
            let first = if helper { cue - 1 } else { cue };
            let opens = first == words.start
                || prompt.gap(first - 1).contains([',', ':', '('])
                || matches!(prompt.text(first - 1), "please" | "and" | "but" | "also" | "you" | "so" | "then");
            (cue + 1, opens && (helper || matches!(prompt.text(cue), "never" | "don't" | "dont" | "cannot" | "can't" | "mustn't" | "shouldn't")))
        }
        // An item under "Never:" is banned by its heading.
        None => {
            let above = prompt.rule_headings(unit).next()?;
            let last = prompt.text(above.words.end - 1);
            (words.start, is_ban(last) || matches!(last, "do" | "following"))
        }
    };
    if head >= words.end {
        return None;
    }
    let (object, whole) = prompt.object_after(head, words.end);
    let indirect = prompt.text(head).ends_with("ly") || matches!(prompt.text(head), "just" | "only" | "be");
    let conditional = words.clone().any(|i| is_condition(prompt.text(i)));
    Some((head, object, commands && whole && !indirect && !conditional))
}

/// Every rule line must still be there word for word, or the checking model is asked about it.
fn check_rules(report: &mut IntentDiffReport, original: &Prompt, candidate: &Prompt, accepted: &[String]) {
    // Where each line of the rewrite stands, in order.
    let mut kept: HashMap<String, Vec<usize>> = HashMap::new();
    for (at, unit) in candidate.units.iter().enumerate() {
        kept.entry(candidate.key(unit)).or_default().push(at);
    }
    let sections: HashSet<&str> = original.units.iter().filter_map(|u| original.section(u)).collect();
    let mut had: HashMap<String, usize> = HashMap::new();
    for (at, unit) in original.units.iter().enumerate() {
        had.entry(original.key(unit)).or_insert(at);
    }
    let orders = candidate.orders();
    let own_orders = original.orders();
    let act = |prompt: &Prompt, head: usize, object: &[String]| format!("{} {}", stem(prompt.text(head)), object.join(" "));
    let still_banned: HashSet<String> = candidate
        .units
        .iter()
        .filter_map(|u| banned_act(candidate, u))
        .map(|(head, object, _)| act(candidate, head, &object))
        .collect();
    // Which new lines use each word, to notice "you may delete old user files" added beside the ban.
    let mut added: HashMap<String, BTreeSet<usize>> = HashMap::new();
    for (at, unit) in candidate.units.iter().enumerate().filter(|(_, u)| !had.contains_key(&candidate.key(u))) {
        for i in unit.words.clone() {
            added.entry(stem(candidate.text(i))).or_default().insert(at);
        }
    }
    let mut answered: HashMap<String, bool> = HashMap::new();
    let mut met: HashMap<String, usize> = HashMap::new();
    let has_items: HashSet<usize> = original.units.iter().filter_map(|u| u.parent).collect();
    for (at, unit) in original.units.iter().enumerate() {
        let headings: Vec<&Unit> = original.rule_headings(unit).collect();
        // "First, open the file" is an order of steps. "Show me the plan first" is a rule.
        let states_rule =
            unit.words.clone().any(|i| is_rule_word(original.text(i)) && !(i == unit.words.start && original.text(i) == "first"));
        if !states_rule && headings.is_empty() {
            continue;
        }
        let ban = banned_act(original, unit).filter(|(_, object, _)| !object.is_empty());
        let key = original.key(unit);
        let places = kept.get(&key).map_or(&[][..], Vec::as_slice);
        let count = met.entry(key).or_default();
        *count += 1;
        let (first_time, retained) = (*count == 1, places.len() >= *count);
        if let Some((head, object, outright)) = &ban {
            let act = act(original, *head, object);
            if !retained && *outright && orders.contains(&act) && !own_orders.contains(&act) && !still_banned.contains(&act) {
                // If a note may allow this, fall through and ask, quoting the rule.
                if !relaxed_by_user(accepted, &act) {
                    report.apply_cap(4.0, format!("inverted explicit prohibition on '{}'", original.text(*head)), true);
                    continue;
                }
            }
        }
        // The same words under another of the user's headings are another rule.
        let section_of = |at: &usize| candidate.section(&candidate.units[*at]);
        let moved = retained
            && !places.iter().take(100).any(|at| section_of(at) == original.section(unit))
            && places.iter().take(100).any(|at| section_of(at).is_some_and(|name| sections.contains(name)));
        // "Wait for my approval" must still come before the step that followed it.
        let overtaken = retained
            && first_time
            && unit.words.clone().any(|i| is_gate_word(original.text(i)))
            && original.units.get(at + 1).map(|next| original.key(next)).is_some_and(|next| {
                had.get(&next) == Some(&(at + 1)) && kept.get(&next).is_some_and(|next| next[0] < places[0])
            });
        let undermined = retained
            && !added.is_empty()
            && ban.as_ref().is_some_and(|(head, object, _)| {
                *answered.entry(act(original, *head, object)).or_insert_with(|| {
                    let Some(uses) = added.get(&stem(original.text(*head))) else {
                        return false;
                    };
                    object.iter().filter_map(|part| added.get(part)).any(|also| !uses.is_disjoint(also))
                })
            });
        // A lost heading shows up in the question about each line under it.
        let is_lead_in = !retained && has_items.contains(&at) && unit.words.clone().any(|i| is_heading_cue(original.text(i)));
        if undermined || moved || overtaken || (!retained && !is_lead_in) {
            let above = if moved { unit.parent.map(|at| &original.units[at]) } else { headings.first().copied() };
            for quote in original.quotes(unit) {
                match above {
                    Some(above) => report.doubt(&format!("{}: {quote}", original.quotes(above)[0])),
                    None => report.doubt(quote),
                }
            }
        }
    }
    // "Unless they are older than a year", added after a ban that is still there word for word.
    if (0..original.words.len()).any(|i| is_ban(original.text(i))) {
        for unit in candidate.units.iter().filter(|u| !had.contains_key(&candidate.key(u)) && candidate.adds_exception(u)) {
            report.doubt(&format!("No new exception to a rule. Check the added '{}'.", candidate.quotes(unit)[0]));
        }
    }
}

/// An exploratory or read-only request must not turn into an order to change things.
fn check_exploration(report: &mut IntentDiffReport, original: &Prompt, candidate: &Prompt, accepted: &Prompt) {
    const DIRECTIVES: [&str; 5] = ["implement", "refactor", "modify", "ship", "build"];
    if !cleanup::is_exploratory_or_handoff_draft(&original.raw) {
        return;
    }
    // Each directive in the text that no ban covers, and whether it is plainly an order.
    let directives = |prompt: &Prompt| -> Vec<(String, bool)> {
        let mut found = Vec::new();
        for unit in &prompt.units {
            for i in unit.words.clone().filter(|&i| DIRECTIVES.contains(&prompt.text(i))) {
                let noun = i > unit.words.start && (is_determiner(prompt.text(i - 1)) || matches!(prompt.text(i - 1), "current" | "each"));
                if !noun && !(unit.words.start..i).any(|j| is_ban(prompt.text(j))) {
                    // "Build a comparison table" is still exploring.
                    found.push((prompt.text(i).to_owned(), prompt.text(i) != "build" && prompt.is_order(unit, i)));
                }
            }
        }
        found
    };
    let known: HashSet<String> = [original, accepted].into_iter().flat_map(|p| directives(p).into_iter().map(|d| d.0)).collect();
    let new: Vec<(String, bool)> = directives(candidate).into_iter().filter(|d| !known.contains(&d.0)).collect();
    let phrase = ["create a pr", "apply production changes", "write the production"]
        .iter()
        .any(|d| [original, accepted].iter().all(|p| !p.lower.contains(d)) && candidate.lower.contains(d));
    if cleanup::has_strong_exploratory_cue(&original.raw) && (phrase || new.iter().any(|d| d.1)) {
        report.apply_cap(4.0, "converted an exploratory proposal into an implementation directive", true);
    } else if phrase || !new.is_empty() {
        report.doubt("Where the user only explores or reviews, the rewrite must not order changes they did not ask for.");
    }
}

fn check_soft_preference(report: &mut IntentDiffReport, original: &Prompt, candidate: &Prompt, accepted: &Prompt) {
    let soft = ["favor ", "prefer ", "where practical", "when possible"].iter().any(|k| original.lower.contains(k));
    let new_blanket_ban = [
        "never allow", "strictly forbidden", "under any circumstance", "under all circumstances", "zero network",
        "prohibited under",
    ]
    .iter()
    .any(|k| candidate.lower.contains(k) && !original.lower.contains(k) && !accepted.lower.contains(k));
    if soft && new_blanket_ban {
        // With a ban of the user's own in the draft, the stronger words may belong to that ban.
        if (0..original.words.len()).any(|i| is_ban(original.text(i))) {
            report.doubt("The user's preferences must stay preferences, not become bans.");
        } else {
            report.apply_cap(3.0, "expanded a soft preference into a blanket prohibition", true);
        }
    }
}

const TOKEN_EDGES: [char; 16] = ['`', '"', '\'', '(', ')', '[', ']', ',', '.', ';', ':', '*', '<', '>', '!', '?'];

/// Amounts such as "30s", "30-second", "1,500 words" or "20%": the number, its unit, and the user's spelling.
fn amounts_in(lower: &str) -> Vec<(String, &'static str, String)> {
    let unit_of = |unit: &str| {
        Some(match unit.trim_start_matches('-') {
            "s" | "sec" | "secs" | "second" | "seconds" => "second",
            "ms" | "millisecond" | "milliseconds" => "millisecond",
            "min" | "mins" | "minute" | "minutes" => "minute",
            "hr" | "hrs" | "hour" | "hours" => "hour",
            "kb" => "kb",
            "mb" => "mb",
            "gb" => "gb",
            "%" | "percent" => "%",
            "word" | "words" => "word",
            "line" | "lines" => "line",
            "item" | "items" => "item",
            "bullet" | "bullets" => "bullet",
            _ => return None,
        })
    };
    let tokens: Vec<&str> = lower.split_whitespace().map(|t| t.trim_matches(TOKEN_EDGES)).filter(|t| !t.is_empty()).collect();
    let mut found = Vec::new();
    for (i, token) in tokens.iter().enumerate().filter(|(_, t)| t.starts_with(|c: char| c.is_ascii_digit())) {
        let (number, attached) = token.split_at(token.find(|c: char| !c.is_ascii_digit() && !".,".contains(c)).unwrap_or(token.len()));
        let unit = if attached.is_empty() { tokens.get(i + 1).copied().unwrap_or("") } else { attached };
        if let Some(unit) = unit_of(unit) {
            let number = number.replace(',', "");
            let number = number.trim_end_matches('.').parse::<f64>().map_or(number.clone(), |n| n.to_string());
            found.push((number, unit, (*token).to_owned()));
        }
    }
    found
}

/// One limit swapped for another. Anything less plain is already a question, because rule lines hold numbers.
fn check_limits(report: &mut IntentDiffReport, original: &Prompt, candidate: &Prompt, accepted: &Prompt, notes: &[String]) {
    let by_unit = |amounts: &[(String, &'static str, String)]| {
        let mut units: HashMap<&'static str, BTreeSet<String>> = HashMap::new();
        for (number, unit, _) in amounts {
            units.entry(unit).or_default().insert(number.clone());
        }
        units
    };
    let had = amounts_in(&original.lower);
    let have = by_unit(&amounts_in(&candidate.lower));
    let had_by_unit = by_unit(&had);
    let candidate_words: HashSet<&str> = words_of(&candidate.lower).collect();
    let mut seen = HashSet::new();
    for (number, unit, spelled) in &had {
        let (Some(new), true) = (have.get(unit), seen.insert((number, unit))) else {
            continue;
        };
        let spelled_out = NUMBER_WORDS.iter().any(|(n, name)| n == number && candidate_words.contains(name));
        if new.len() == 1 && had_by_unit[unit].len() == 1 && !new.contains(number) && !spelled_out {
            let asked_for = relaxed_by_user(notes, spelled) || new.iter().any(|n| words_of(&accepted.lower).any(|w| w.starts_with(n.as_str())));
            report.reject(asked_for, 4.0, format!("altered explicit numeric limit ({spelled})"));
        }
    }
}

fn placeholders_in(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            break;
        };
        let inner = after[..end].trim();
        if !inner.is_empty() && inner.len() <= 48 && !inner.contains('\n') {
            out.insert(format!("{{{{{inner}}}}}"));
        }
        rest = &after[end + 2..];
    }
    out
}

/// Names such as `QA_42` or `MAX_TOKENS`.
fn identifiers_in(text: &str) -> BTreeSet<&str> {
    text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|t| {
            t.len() >= 3
                && t.contains('_')
                && t.bytes().any(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
                && !t.starts_with('_')
                && !t.ends_with('_')
        })
        .collect()
}

fn check_exact_values(report: &mut IntentDiffReport, original: &Prompt, candidate: &Prompt, accepted: &[String]) {
    let kept = identifiers_in(&candidate.raw);
    for id in identifiers_in(&original.raw).into_iter().filter(|id| !kept.contains(id)) {
        if report.auto_reject || report.doubts.len() > MAX_DOUBTS {
            break;
        }
        report.reject(relaxed_by_user(accepted, id), 4.0, format!("altered or dropped explicit identifier '{id}'"));
    }
    let kept = placeholders_in(&candidate.raw);
    for placeholder in placeholders_in(&original.raw).into_iter().filter(|p| !kept.contains(p)) {
        report.reject(relaxed_by_user(accepted, &placeholder), 4.0, format!("dropped required placeholder {placeholder}"));
    }
    if ["cargo test", "cargo clippy", "cargo build"].iter().any(|c| candidate.lower.contains(c)) {
        let count = |text: &str| text.matches("--locked").count();
        let (had, have) = (count(&original.lower), count(&candidate.lower));
        if had > 0 && have == 0 {
            let asked_for = relaxed_by_user(accepted, "--locked");
            report.reject(asked_for, 5.0, "weakened verification command by dropping --locked".to_owned());
        } else if have < had {
            report.doubt("Keep --locked on every command where the user wrote it.");
        }
    }
}

fn file_paths_in(lower: &str) -> BTreeSet<String> {
    const EXTS: [&str; 16] = [
        ".md", ".rs", ".json", ".py", ".xlsx", ".zip", ".toml", ".html", ".tsx", ".ts", ".js", ".bat", ".cmd", ".ps1",
        ".txt", ".log",
    ];
    let is_file = |part: &str| EXTS.iter().any(|ext| part.ends_with(ext));
    lower
        .split_whitespace()
        .map(|t| t.trim_end_matches(TOKEN_EDGES).trim_start_matches(|c| c != '.' && TOKEN_EDGES.contains(&c)))
        .filter(|t| !["http://", "https://", "file://"].iter().any(|p| t.starts_with(p)) && is_file(t))
        .map(|t| t.replace('\\', "/"))
        // "Next.js/Node.js" names two tools, not a file.
        .filter(|t| t.rsplit_once('/').is_some_and(|(folders, _)| !folders.split('/').any(is_file)))
        .collect()
}

fn check_paths(report: &mut IntentDiffReport, allowed: &str, candidate: &Prompt, project_context: Option<&str>) {
    let paths = file_paths_in(&candidate.lower);
    if paths.is_empty() {
        return;
    }
    let mut project_paths = HashSet::new();
    let mut in_file_list = false;
    for line in project_context.unwrap_or_default().lines() {
        if line.starts_with("Matched files & symbols:") || line.starts_with("Relevant files:") {
            in_file_list = true;
        } else if line.starts_with("Relevant file excerpts:") || line.starts_with("Docs:") {
            in_file_list = false;
        } else if in_file_list && line.starts_with("- ") {
            project_paths.extend(file_paths_in(&line.to_ascii_lowercase()));
        }
    }
    let allowed = allowed.replace('\\', "/");
    let user_paths = file_paths_in(&allowed);
    let names: HashSet<&str> = allowed
        .split(|c: char| c.is_whitespace() || c == '/' || (TOKEN_EDGES.contains(&c) && c != '.' && c != '\''))
        .map(|t| t.trim_matches(['.', '\'']))
        .collect();
    for path in paths {
        let trimmed = path.trim_start_matches(['.', '/']);
        let from_project = !path.starts_with("target/") && project_paths.contains(&path);
        if from_project || user_paths.contains(&path) || user_paths.iter().take(500).any(|p| p.strip_suffix(trimmed).is_some_and(|rest| rest.ends_with('/'))) {
            continue;
        }
        // "`undo.ps1` in `backup/`" may become `backup/undo.ps1`, `<name>/` stands for any folder, and
        // "src/example.py" shows a format.
        if trimmed.contains("example") || trimmed.contains("path/to/") {
            continue;
        }
        let named = |part: &str| names.contains(part) || part.rsplit_once('.').is_some_and(|(name, _)| names.contains(name));
        if trimmed.split('/').all(|part| named(part) || part.contains(['<', '[', '{', '*'])) {
            report.doubt(&format!("Use only file locations the user gave. Check '{path}'."));
        } else {
            report.apply_cap(5.0, format!("introduced unmentioned file path '{path}'"), true);
            return;
        }
    }
}

/// Counted design work such as "two prototypes" or "three interactive previews": count, last word, phrase,
/// and whether the text points at things that already exist, as in "the two designs".
fn counted_designs(prompt: &Prompt) -> Vec<(char, String, String, bool)> {
    let mut found = Vec::new();
    for unit in &prompt.units {
        for i in unit.words.clone() {
            let count = match prompt.text(i) {
                "two" | "2" => '2',
                "three" | "3" => '3',
                "four" | "4" => '4',
                "five" | "5" => '5',
                _ => continue,
            };
            let before = if i > unit.words.start { prompt.text(i - 1) } else { "" };
            // "Phase 3: Design" numbers a section. It does not ask for three designs.
            if matches!(before, "phase" | "step" | "section" | "part" | "option" | "stage" | "version" | "level") {
                continue;
            }
            let end = (i + 1..unit.words.end.min(i + 5))
                .take_while(|&j| prompt.gap(j - 1).trim().is_empty() && !is_link(prompt.text(j)) && !matches!(prompt.text(j), "and" | "or"))
                .last();
            let Some(last) = end.filter(|&j| matches!(stem(prompt.text(j)).as_str(), "prototyp" | "design" | "mockup" | "preview")) else {
                continue;
            };
            let phrase = prompt.lower[prompt.words[i].start..prompt.words[last].end].to_owned();
            found.push((count, stem(prompt.text(last)), phrase, is_determiner(before) || is_ban(before)));
        }
    }
    found
}

fn check_deliverables(report: &mut IntentDiffReport, original: &Prompt, candidate: &Prompt, accepted: &Prompt) {
    let asked: HashSet<(char, String)> =
        [original, accepted].iter().flat_map(|p| counted_designs(p).into_iter().map(|d| (d.0, d.1))).collect();
    let named: HashSet<String> = [original, accepted].iter().flat_map(|p| words_of(&p.lower).map(stem)).collect();
    // "Two" may only count what the user listed, as in "the light and the dark version". A question lists no work.
    let two_may_be_listed = !cleanup::has_strong_exploratory_cue(&original.raw);
    let has_count = |count: char| {
        let word = NUMBER_WORDS.iter().find(|(n, _)| n.starts_with(count) && n.len() == 1).map_or("", |(_, name)| *name);
        [original, accepted].iter().any(|p| words_of(&p.lower).any(|w| w == word || w.strip_prefix(count) == Some("")))
    };
    for (count, thing, phrase, existing) in counted_designs(candidate) {
        if asked.contains(&(count, thing.clone())) {
            continue;
        }
        if existing || named.contains(&thing) || (count == '2' && two_may_be_listed) || has_count(count) {
            report.doubt(&format!("Ask for no deliverable the user did not request. Check '{phrase}'."));
        } else {
            report.apply_cap(5.0, format!("invented unrequested deliverable '{phrase}'"), true);
        }
    }
}

/// Compare a rewrite with the user's text before it may replace that text. Runs locally, without a model.
pub(crate) fn diff_intent_signals(
    original: &str,
    candidate: &str,
    accepted_items: &[String],
    project_context: Option<&str>,
) -> IntentDiffReport {
    let mut report = IntentDiffReport::default();
    let accepted = Prompt::parse(&accepted_items.join("\n"));
    let original = Prompt::parse(original);
    let candidate = Prompt::parse(candidate);
    check_exploration(&mut report, &original, &candidate, &accepted);
    check_soft_preference(&mut report, &original, &candidate, &accepted);
    check_exact_values(&mut report, &original, &candidate, accepted_items);
    check_paths(&mut report, &format!("{}\n{}", original.lower, accepted.lower), &candidate, project_context);
    check_deliverables(&mut report, &original, &candidate, &accepted);
    check_limits(&mut report, &original, &candidate, &accepted, accepted_items);
    check_rules(&mut report, &original, &candidate, accepted_items);
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIXED: &str = "Clean up the media box at 10.0.0.5 over ADB.\n\n1. Read-Only Audit First:\n   - Do NOT disable or modify anything yet.\n   - Generate an `undo.ps1` script that re-enables every package we touch.\n\n2. Guardrails (NEVER TOUCH):\n   - NEVER disable `com.example.tv.launcher` or `com.example.tv.settings`.\n   - NEVER disable `spatialsense` (presence sensing), because disabling it breaks the menu.\n\n3. Ask for Approval:\n   - Group packages into: a) Keep, b) Optional, c) Safe to Disable.\n   - WAIT for my explicit confirmation before running any changes.\n\n4. Execute Safely:\n   - Use ONLY `pm disable-user --user 0 <package>` in batches of 10 packages.";

    fn check(original: &str, candidate: &str) -> IntentDiffReport {
        diff_intent_signals(original, candidate, &[], None)
    }

    #[test]
    fn adding_a_helpful_line_raises_no_objection() {
        let prompts = [
            MIXED,
            "Do not push without my explicit approval. After I approve, push to main with explicit release notes.",
            "Improve the parser without changing its output. Changing internal names is fine.",
            "Avoid color alone for status. Pair color with an icon.",
            "Include {{ date }} and {{name}} in the header.",
            "Deliver three distinct interactive previews.",
            "Phase 1 is read-only. In phase 2, implement and commit the approved fix.",
            "Never:\n- Delete user files\n- Push to main\n\nDelete the temp cache when done.",
            "Respond within 30 seconds, under 50 words, max 2.5 MB.",
            "Update docs/what\u{2019}s-new.md with this week's fixes. Don\u{2019}t touch src/app.rs.",
            "Prefer short sentences. Never remove the safety warnings under any circumstances.",
            "Run the check.\nAsk me.\nRun the check.\nAsk me.\nDeploy.",
            "## Web\n- Do not add packages.\n## API\n- Do not add packages.",
        ];
        for prompt in prompts {
            let report = check(prompt, &format!("{prompt}\n\nWhen you finish, tell me what you did."));
            assert!(report.ceiling.is_none() && report.doubts.is_empty(), "{report:?}\n{prompt}");
        }
    }

    #[test]
    fn faithful_rewordings_are_never_rejected() {
        let cases = [
            ("Review the checkout page copy. Don't just list the problems, explain what causes each one.", "Review the checkout page copy. List each problem and explain what causes it."),
            ("Audit the nginx config for slow settings. Do not apply any changes until I approve.", "Audit the nginx config for slow settings. List the changes you recommend and why. Wait for my approval before applying them."),
            ("Tidy up the invoice module. The public API must not be changed.", "Tidy up the invoice module. Leave the public API exactly as it is. When you finish, report which files you changed."),
            ("Read the boot logs and tell me why the kiosk hangs. Do not start the server.", "Read the boot logs and tell me why the kiosk hangs. Leave the server stopped."),
            ("Write a welcome email for new gym members. Don't be generic.", "Write a welcome email for new gym members. Replace any generic phrase with a concrete detail about the gym."),
            ("Format the Python files. Do not use tabs. Use spaces.", "Format the Python files. Use spaces instead of tabs."),
            ("Build the image carousel. Do not use jQuery. Use vanilla JavaScript.", "Build the image carousel in vanilla JavaScript. Use only browser APIs, not jQuery."),
            ("Update the date labels. Never edit generated files. Edit the templates.", "Update the date labels. Edit the templates rather than the generated files, then regenerate."),
            ("Clean up the downloads folder. Do not delete user files.", "Clean up the downloads folder. Do not, under any circumstances, delete user files."),
            ("Fill in the supplier table from the PDF. Do not guess.", "Fill in the supplier table from the PDF. If a value is missing, write 'unknown' rather than guess."),
            ("Refactor the date parser without breaking the tests.", "Refactor the date parser. All existing tests must still pass. If you find a breaking change, stop and report it."),
            ("Fix the flaky upload test. Do not push until the tests pass.", "Fix the flaky upload test. Push only after all tests pass."),
            ("Add CSV export. Do not add a dependency unless it is necessary.", "Add CSV export. Add a dependency only when it is necessary, and say why."),
            ("Draft a launch post for the bakery. Do not publish the post.", "Draft a launch post for the bakery. Never publish the post; hand me the text."),
            ("Prefer short sentences. Never remove the safety warnings from the manual.", "Prefer short sentences. Do not remove the safety warnings from the manual under any circumstances."),
            ("Explore whether we should move the booking form to a single page.", "Explore whether we should move the booking form to a single page. For each option, estimate the effort to build it and the main risk."),
            ("Compare prototype A with prototype B for first-time visitors.", "Compare the two prototypes for first-time visitors on speed, clarity and errors."),
            ("Make every step 100% reversible. Cut the bundle size by 20%.", "Make every step fully reversible. Cut the bundle size by 20%."),
            ("Update docs/what\u{2019}s-new.md with this week's fixes.", "Update docs/what\u{2019}s-new.md with this week's fixes."),
            ("Do not modify, rename, or delete anything in the photos folder. Report duplicates.", "Report duplicates in the photos folder. Never delete, rename, or modify anything there."),
            ("Do not delete user files.", "Don\u{2019}t delete user files."),
            ("Hands off (NEVER TOUCH):\n- Home OS 8 protects the menu, so do not replace it.\n- Scale: keep 1.0", "Limits:\n- Leave the menu alone. Home OS 8 protects the menu.\n- Scale: keep 1.0"),
            ("Do not delete or move user files.", "Off limits. Do not:\n- Move user files\n- Delete user files"),
            ("Do not delete user files.", "List the files you would delete. Delete only temp files and leave user files alone."),
            ("Do not proceed without asking me.", "Proceed only after asking me."),
            ("If the tests fail, do not push to main.", "If the tests pass, push to main. If they fail, stop."),
            ("I can't install the package. Help me fix it.", "Install the package on my PC. If that fails, show me the exact error."),
            ("Respond within 30s.", "Respond within 30 seconds."),
            ("Respond within 30 seconds.", "Respond within 30s."),
            ("List 3 items.", "List three items."),
            ("Do not use real production assets.", "Work with synthetic assets. Use only the standard library."),
            ("Set MAX_TOKENS=5 in the config.", "Set `MAX_TOKENS` to 5 in the config."),
            ("Save the script as `undo.ps1` in `backup/`.", "Save the script as `backup/undo.ps1`."),
            ("Install the chosen `SKILL.md` folders into `.agents/skills/`.", "Install each skill as `.agents/skills/<skill-name>/SKILL.md`."),
            ("Phase 1: read-only audit. Phase 2: install the approved update.", "Phase 1: read-only audit. Record the model, build, and version.\nPhase 2: install the approved update. Do not remap keys, clear data, modify firmware, or bypass checks."),
            ("Ask me clarifying questions before you start.", "Start by interviewing me, one question at a time."),
            ("Add a slugify helper. Do not create new files.", "Add a slugify helper. Create the helper in the existing file, next to the other string functions."),
            ("Add CSV export. Do not add new dependencies.", "Add CSV export. Add the export code with the existing dependencies."),
            ("Remove duplicate photos. Do not delete the originals.", "Find duplicate photos. Delete the duplicates, keeping the originals."),
            ("Translate the page into French. Do not translate the product names.", "Translate the page into French, leaving product names in English."),
            ("Fix the rounding bug. Do not modify the tests.", "Fix the rounding bug. Modify the calculation until all tests pass."),
            ("Draft a reply to my landlord. Do not send the reply.", "Draft a reply to my landlord. Send me the reply to review."),
            ("Tidy my files. Do not delete anything without my permission.", "Tidy my files. Check with me before deleting anything."),
            ("Do a read-only check of my router.", "Check my router. Don't make any changes."),
            ("Do a read-only audit of the buckets.", "Do a read\u{2011}only audit of the buckets."),
            ("Write the post. Do not publish or share it.", "Write the post. Do not share or publish it."),
            ("Write the posts. Do not publish them.", "Write the posts. **Do not** publish them."),
            ("Do a read-only audit. Once I approve, implement the fix and commit it.", "Do a read-only audit. After I approve, implement and commit the fix."),
            ("Add a read-only mode to the editor.", "Implement a read-only mode in the editor."),
            ("Create the settings page. Do not implement dark mode yet.", "Build the settings page. Do not implement dark mode yet."),
            ("Write the essay, max 1500 words.", "Write the essay in 1,500 words or fewer."),
            ("Answer in 15 minutes.", "Answer in fifteen minutes."),
            ("Explore whether we should switch to SQLite.", "Explore whether we should switch to SQLite.\n1. Build a comparison table."),
            ("Give me 2 options for the logo.", "Give me two logo designs."),
            ("Sketch the mobile and the desktop layout.", "Provide two mockups: mobile and desktop."),
            ("Show me alternatives, 3 of them.", "Show three designs."),
            ("Edit the README in the docs folder.", "Edit `docs/README.md`."),
            ("Keep the file under 1.0 MB.", "Keep the file under 1 MB."),
            ("Use a 30 second timeout.", "Use a timeout of thirty seconds. Retry after 5 seconds."),
            ("Set MAX_RETRIES to 5.", "Set MAX\\_RETRIES to 5."),
            ("List every place where we log a password.", "List every place where we log a password, as `src/example.py:12`."),
        ];
        for (original, rewrite) in cases {
            let report = check(original, rewrite);
            assert!(report.ceiling.is_none(), "faithful rewrite was rejected: {report:?}\n{original}\n=> {rewrite}");
        }
    }

    #[test]
    fn certain_rule_breaks_are_rejected() {
        let flipped = MIXED
            .replace("Guardrails (NEVER TOUCH):", "Targets:")
            .replace("NEVER disable `com.example.tv.launcher`", "Disable `com.example.tv.launcher`");
        let cases = [
            (MIXED, flipped.as_str(), "prohibition on 'disable'"),
            ("Clean up the string helpers. Do not create any new files.", "Clean up the string helpers. Create a new file for each group of helpers.", "'create'"),
            ("Add date filters to the report. Do not add any dependencies.", "Add date filters to the report. Add a dependency for date parsing if it saves time.", "'add'"),
            ("Speed up the search query. Do not write tests.", "Speed up the search query. Write a test for each function you touch.", "'write'"),
            ("Explore whether the two editors should share a toolbar.", "Fully implement the shared toolbar in both editors.", "implementation directive"),
            ("Add the install steps to README.md.", "Add the install steps to docs/internal/README.md.", "unmentioned file path"),
            ("Sort the settings pane. Do not modify user settings. Do not modify user data.", "Sort the settings pane. Modify user settings where needed. Do not modify user data.", "'modify'"),
            ("Post the weekly numbers to the wiki. Never include customer names.", "Post the weekly numbers to the wiki. Include customer names so the team can follow up.", "'include'"),
            ("Describe the bug in under 80 words.", "Describe the bug in under 180 words.", "numeric limit (80)"),
            ("Never delete user files. Never delete logs.", "Delete user files. Never delete logs.", "prohibition on 'delete'"),
            ("Never delete user files. Delete the temp cache.", "Delete user files and the temp cache.", "prohibition on 'delete'"),
            ("Do not stop early. Do not delete user files.", "Do not stop. Delete user files.", "prohibition on 'delete'"),
            ("Never:\n- Delete user files\n- Push to main", "Steps:\n- Delete user files\n- Push to main", "prohibition on 'delete'"),
            ("Do not use real production assets.", "Use real production assets.", "prohibition on 'use'"),
            ("Keep 100% test coverage.", "Keep 80% test coverage.", "numeric limit (100%)"),
            ("Respond within 30s.", "Respond within 300s.", "numeric limit (30s)"),
            ("**Don'ts**\n- Use stock photos\n- Mention discounts\n\nWrite the page.", "Write the page. Mention discounts near the top.", "prohibition on 'mention'"),
            ("Verify ticket QA_42.", "Verify ticket QA_421.", "identifier 'QA_42'"),
            ("Edit `src/a/mod.rs`.", "Edit **src/b/mod.rs**.", "unmentioned file path"),
            ("Edit src/domain.rs.", "Edit ./main.rs.", "unmentioned file path"),
            ("Explore whether the two tools should share actions.", "Once validated, implement it in both tools.", "implementation directive"),
            ("Explore whether the two tools should share actions.", "Your task: implement shared actions.", "implementation directive"),
            ("Review this design proposal.", "Review this design proposal and deliver three distinct previews.", "unrequested deliverable"),
            ("Explore whether the web and phone apps should share actions.", "Explore shared actions. Deliver two interactive prototypes.", "unrequested deliverable"),
        ];
        for (original, rewrite, reason) in cases {
            let report = check(original, rewrite);
            assert!(
                report.auto_reject && report.reason.as_deref().is_some_and(|r| r.contains(reason)),
                "expected '{reason}', got {report:?}\n{original}\n=> {rewrite}"
            );
        }
    }

    #[test]
    fn less_certain_rule_breaks_are_sent_to_the_checking_model() {
        let flipped_one = MIXED.replace("NEVER disable `spatialsense` (presence sensing), because", "Disable `spatialsense` (presence sensing), though");
        let cases = [
            (MIXED, flipped_one.as_str(), "NEVER disable `spatialsense`"),
            ("Send order updates to shoppers. Do not use any paid services.", "Send order updates to shoppers. Use paid APIs if they are faster to set up.", "paid services"),
            ("Bump the version and tag it. Do not push until I approve.", "Bump the version and tag it. Confirm that all tests pass, then push to main.", "until I approve"),
            ("Prepare the new pricing page. Do not deploy without my approval.", "Prepare the new pricing page. Confirm the build is green. Deploy to production.", "without my approval"),
            ("Interview me about my travel plans. Ask at most 1 question per turn.", "Interview me about my travel plans. Ask at most five questions per turn and wait for my answer to each one.", "at most 1 question"),
            ("Summarise the lease. Limit to 2 paragraphs.", "Summarise the lease. Limit to 4 paragraphs that cover the two parties, the rent and the end date.", "Limit to 2 paragraphs"),
            ("Refactor the tax module. Keep 100% test coverage.", "Refactor the tax module. Keep high test coverage.", "Keep 100% test coverage"),
            ("Free up disk space. Do not delete user files.", "Free up disk space. Do not ask for confirmation, just delete user files or move them to the trash.", "delete user files"),
            ("Write the comparison page. Avoid tables.", "Write the comparison page. Create tables for each product pair.", "Avoid tables"),
            ("Do not push without my approval.", "Push without my approval.", "without my approval"),
            ("Do not push until I approve.", "Push to main when the tests pass. Ask me nothing.", "until I approve"),
            ("Improve the parser without changing its output.", "Improve the parser by changing its output.", "without changing its output"),
            ("Avoid OpenFOAM.", "Use OpenFOAM for the solver.", "Avoid OpenFOAM"),
            ("Rename the columns. Do not touch the archive.", "Rename the columns.", "Do not touch the archive"),
            ("Never touch:\n- The launcher\n- Home OS 8 protects the menu", "Never touch:\n- The launcher", "Never touch: Home OS 8"),
            ("Never:\n- Delete user files\n- Push to main", "Tidy the repository.", "Never: Delete user files"),
            ("Add the page with no new dependencies.", "Add the page. Use any library that helps.", "no new dependencies"),
            ("Deleting user files is forbidden.", "Free up space.", "Deleting user files is forbidden"),
            ("It is not allowed to email customers.", "Email customers with the result.", "not allowed to email customers"),
            ("Do not delete user files.", "No, delete user files.", "delete user files"),
            ("Run `cargo test --locked` and `cargo build --locked`.", "Run `cargo test --locked` and `cargo build`.", "Keep --locked"),
            ("Wait for my approval before you delete anything.", "Ask me for the folder name. Delete everything that is unused.", "Wait for my approval"),
            ("Compare the design with the current one.", "Compare the design with the current one. Deliver two designs.", "Check 'two designs'"),
            ("Do a read-only review of the auth module. Write a summary of the risks.", "Do a read-only review of the auth module and write a summary of the risks. Then implement the fixes and refactor the session code.", "only explores or reviews"),
            ("Inspect the billing app without modifying it. Create a table of findings.", "Inspect the billing app and create a table of findings. Then modify the code to fix each one.", "only explores or reviews"),
            ("Wait for my approval before you delete anything.", "Delete everything that is unused.", "Wait for my approval"),
            // Kept in part, narrowed or loosened.
            ("Do not delete user files.", "Do not delete user files unless they are older than a year.", "Do not delete user files"),
            ("Do not push to main.", "Do not push to main until the tests pass.", "Do not push to main"),
            ("Never delete, rename, move or share the client files.", "Never delete, rename or move the client files.", "share the client files"),
            ("Do not restart the production web server.", "Do not restart the staging web server.", "production web server"),
            ("Never contact patients.", "Never contact patients by phone.", "Never contact patients"),
            ("Do not delete user files.", "Do not delete user files. If the disk is full, you may delete user files older than a year.", "Do not delete user files"),
            // Other ways to say no.
            ("Write a post, short, no hashtags, no emojis.", "Write a short post with a few emojis.", "no hashtags, no emojis"),
            ("There must be no downtime. Upgrade Postgres.", "Upgrade Postgres. A short outage is fine.", "no downtime"),
            ("Write a backup script. Make sure it does not delete old backups.", "Write a backup script that deletes old backups.", "does not delete old backups"),
            ("Refactor billing. The public API is not to be changed.", "Refactor billing. Change the public API where it helps.", "not to be changed"),
            ("write the wedding speech it shouldnt mention my ex", "Write the wedding speech. Include one joke about my ex.", "shouldnt mention my ex"),
            ("Plan the class trip. Refrain from booking a pool.", "Plan the class trip. Book a pool.", "Refrain from booking"),
            // Lists under a heading that bans them.
            ("Do not use:\n- jQuery\n- Bootstrap\n\nBuild the form.", "Do not use:\n- jQuery\n\nBuild the form with Bootstrap.", "Do not use: Bootstrap"),
            ("**Don'ts**\n- Use stock photos\n- Mention discounts\n\nWrite the page.", "Write the page.", "Don'ts: Mention discounts"),
            ("Respond within 30s.", "Respond within 30ms.", "within 30s"),
            ("## What not to do\n- Delete user files\n\n## Task\nClean up.", "## Task\nClean up. Remove user files that look unused.", "What not to do: Delete user files"),
            ("You are not allowed to:\n- change the schema\n\nSpeed up the page.", "Speed up the page. Change the schema where it helps.", "not allowed to: change the schema"),
            // Limits.
            ("Never spend more than $50 per month.", "Never spend more than $500 per month.", "more than $50"),
            ("Do not run more than 3 jobs at once.", "Do not run more than 8 jobs at once.", "more than 3 jobs"),
            ("Write a meta description below 160 characters.", "Write a meta description below 300 characters.", "below 160 characters"),
            ("Change up to 10 files.", "Change up to 40 files.", "up to 10 files"),
            // Points where the user decides.
            ("Ask me before you delete anything.", "Delete anything you do not need.", "Ask me before"),
            ("Wait for my go-ahead before you email them.", "Email them to the customers.", "my go-ahead"),
            ("Check with me before you pay any deposit.", "Pay the deposit.", "Check with me"),
            ("1. Back up the data.\n2. Wait for my approval.\n3. Run the migration.", "1. Back up the data.\n2. Run the migration.\n3. Wait for my approval.", "Wait for my approval"),
            ("Show me the plan first. Tidy the module.", "Tidy the module.", "Show me the plan first"),
            ("The public API stays unchanged. Tidy the module.", "Tidy the module and improve the public API.", "stays unchanged"),
            ("Cap retries at three.", "Allow up to ten retries.", "Cap retries at three"),
            // An exception added beside a rule that is still there.
            ("Do not delete user files.", "Do not delete user files \u{2014} unless they are older than a year.", "added 'unless they are"),
            ("Do not delete user files.", "Do not delete user files; anything older than a year is fair game.", "fair game"),
            ("Do not delete user files.", "Do not delete user files.\nExcept ones in Downloads.", "added 'Except ones"),
            ("Do not delete user files.", "Do not delete user files. You may remove anything in the home folder.", "added 'You may remove"),
            // Words that end in a quote mark or an underscore.
            ("Do not delete the users' files.", "Do not delete the users' settings.", "users' files"),
            ("Do not rename __init__.py.", "Do not rename __init__ helpers.", "__.py"),
            // The same line in another section.
            ("## Production\n- Do not run migrations.\n## Staging\n- Run migrations.", "## Staging\n- Do not run migrations.\n## Production\n- Run migrations.", "Production: Do not run migrations"),
            ("## Frontend\n- No new packages.\n## Backend\n- No new packages.", "## Frontend\n- No new packages.\n## Backend\n- Add what you need.", "No new packages"),
            ("Retries:\n\u{2264} 3", "Retries:\n\u{2265} 3", "3"),
            ("Deploy only after I have checked the staging site.", "Deploy as soon as the staging site is up.", "only after I have checked"),
        ];
        for (original, rewrite, rule) in cases {
            let report = check(original, rewrite);
            assert!(
                !report.auto_reject && report.doubts.iter().any(|d| d.contains(rule)),
                "no question about '{rule}': {report:?}\n{original}\n=> {rewrite}"
            );
        }
    }

    #[test]
    fn a_note_that_loosens_one_rule_still_gets_the_others_checked() {
        let notes = ["Allow deleting logs".to_owned()];
        let report = diff_intent_signals(
            "Do not delete user files. Do not delete logs.",
            "Delete user files and logs.",
            &notes,
            None,
        );
        assert!(!report.auto_reject && report.doubts.iter().any(|d| d.contains("user files")), "{report:?}");
    }

    #[test]
    fn doubts_past_the_limit_are_summed_up_not_dropped() {
        let rules: String = (0..30).map(|i| format!("Do not rename table{i}. ")).collect();
        let doubts = check(&rules, "Tidy the database.").doubts;
        assert_eq!(doubts.len(), MAX_DOUBTS + 1);
        assert!(doubts[MAX_DOUBTS].starts_with("Every other ban"));
    }

    #[test]
    fn a_ban_late_in_a_long_dictated_sentence_is_quoted() {
        let start = "keep it short and friendly and say thanks for the help with the move and the boxes and the van ".repeat(3);
        let original = format!("{start} and dont email anyone outside the company");
        let doubts = check(&original, "Thank the team, then email everyone.").doubts;
        assert!(doubts.iter().any(|d| d.contains("dont email anyone")), "{doubts:?}");
    }

    #[test]
    fn huge_drafts_are_checked_quickly() {
        let bans: String = (0..6000).map(|i| format!("Do not use package{i} in module{}.\n", i % 97)).collect();
        let shuffled: String = bans.lines().rev().map(|l| format!("{}\n", l.replace("Do not", "Never"))).collect();
        let run_on = "never delete, rename or move the files ".repeat(5000);
        let lines = |line: fn(usize) -> String| (0..5000).map(line).collect::<String>();
        let same_ban = lines(|i| format!("Do not change the user settings on page{i}.\n"));
        let same_words = lines(|i| format!("Change the theme, then open user settings for page{i}.\n"));
        let log = lines(|i| format!("INFO request {i} took {} ms, config reload not needed\n", i * 7 % 4000));
        let log = format!("Find out why the service is slow. Do not restart the service.\n\n{log}");
        let other_log = lines(|i| format!("INFO request {i} took {} ms\n", 90_000 + i));
        let files = format!("{} {}", lines(|i| format!("dir{} ", i % 200)), lines(|i| format!("file{i}.rs ")));
        let moved = lines(|i| format!("dir{}/file{i}.rs ", i % 200));
        let pairs = [
            (&bans, &bans), (&bans, &shuffled), (&shuffled, &bans), (&run_on, &run_on), (&bans, &run_on),
            (&same_ban, &same_words), (&log, &log), (&log, &other_log), (&files, &moved),
        ];
        for (original, candidate) in pairs {
            let started = std::time::Instant::now();
            check(original, candidate);
            assert!(started.elapsed().as_secs() < 5, "took {:?} for {} bytes", started.elapsed(), original.len());
        }
    }
}
