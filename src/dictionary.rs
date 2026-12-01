//! Local misspelling -> replacement dictionary, vocab migration, and bounded post-paste edit learning.

#![allow(dead_code)]

use crate::storage::{atomic_write, data_dir, load_json_with_quarantine, now_stamp, vocab_words, CURRENT_SCHEMA_VERSION};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Maximum length (in Unicode scalar values) for a dictionary term.
pub const MAX_DICT_TERM_LEN: usize = 200;

/// Maximum number of edit candidates extracted from a single post-paste edit.
pub const MAX_EDIT_CANDIDATES: usize = 4;

/// Maximum number of pending auto-learn suggestions retained in the inbox.
const MAX_PENDING_SUGGESTIONS: usize = 200;

/// Origin of a dictionary entry.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum DictSource {
    #[default]
    Manual,
    AutoLearned,
    VibeCode,
}

/// A single local dictionary rule or vocabulary hint.
///
/// When `wrong` is empty, the entry acts as a vocabulary hint only (matching legacy `settings.vocab`).
/// When `wrong` is non-empty, [`apply_replacements`] deterministically replaces whole-word occurrences
/// of `wrong` with `right`.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug, Default)]
#[serde(default)]
pub struct DictionaryEntry {
    pub id: u64,
    pub wrong: String,
    pub right: String,
    pub case_sensitive: bool,
    pub starred: bool,
    pub source: DictSource,
    pub hits: u32,
    pub created_unix: u64,
}

/// A pending auto-learned correction awaiting user review in the Dictionary inbox.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug, Default)]
#[serde(default)]
pub struct AutoLearnSuggestion {
    pub id: u64,
    pub wrong: String,
    pub right: String,
    pub app_name: String,
    pub count: u32,
    pub last_unix: u64,
}

fn default_schema_version() -> u32 {
    CURRENT_SCHEMA_VERSION
}

fn default_next_id() -> u64 {
    1
}

/// Persistent container stored at `%APPDATA%\Draftr\dictionary.json`.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
#[serde(default)]
pub struct DictionaryStore {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default = "default_next_id")]
    pub next_id: u64,
    pub entries: Vec<DictionaryEntry>,
    pub suggestions: Vec<AutoLearnSuggestion>,
    pub migrated_vocab: bool,
}

impl Default for DictionaryStore {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            next_id: 1,
            entries: Vec::new(),
            suggestions: Vec::new(),
            migrated_vocab: false,
        }
    }
}

impl DictionaryStore {
    /// Allocates a monotonically increasing ID strictly larger than all existing entry/suggestion IDs.
    pub fn allocate_id(&mut self) -> u64 {
        let max_existing = self
            .entries
            .iter()
            .map(|e| e.id)
            .chain(self.suggestions.iter().map(|s| s.id))
            .max()
            .unwrap_or(0);
        let id = self.next_id.max(max_existing.saturating_add(1)).max(1);
        self.next_id = id.saturating_add(1);
        id
    }

    /// Adds a validated dictionary entry, rejecting empty `right`, NUL bytes, overlong terms,
    /// or duplicate rules.
    pub fn add_entry(
        &mut self,
        wrong: &str,
        right: &str,
        case_sensitive: bool,
        source: DictSource,
    ) -> Result<u64, String> {
        if wrong.contains('\0') || right.contains('\0') {
            return Err("Dictionary terms cannot contain NUL bytes.".into());
        }
        let wrong_norm = normalize_spaces(wrong);
        let right_norm = normalize_spaces(right);
        if right_norm.is_empty() {
            return Err("Replacement word cannot be empty.".into());
        }
        if wrong_norm.chars().count() > MAX_DICT_TERM_LEN
            || right_norm.chars().count() > MAX_DICT_TERM_LEN
        {
            return Err(format!(
                "Dictionary term is too long (maximum {MAX_DICT_TERM_LEN} characters)."
            ));
        }

        let duplicate = self.entries.iter().any(|existing| {
            if wrong_norm.is_empty() {
                existing.wrong.trim().is_empty()
                    && existing.right.to_lowercase() == right_norm.to_lowercase()
            } else if case_sensitive || existing.case_sensitive {
                existing.wrong == wrong_norm
            } else {
                existing.wrong.to_lowercase() == wrong_norm.to_lowercase()
            }
        });
        if duplicate {
            return Err(if wrong_norm.is_empty() {
                format!("“{right_norm}” is already in your dictionary.")
            } else {
                format!("A replacement rule for “{wrong_norm}” already exists.")
            });
        }

        let id = self.allocate_id();
        let (_, unix) = now_stamp();
        self.entries.push(DictionaryEntry {
            id,
            wrong: wrong_norm,
            right: right_norm,
            case_sensitive,
            starred: false,
            source,
            hits: 0,
            created_unix: unix,
        });
        Ok(id)
    }

    /// Removes an entry by ID. Returns `true` if removed.
    pub fn remove_entry(&mut self, id: u64) -> bool {
        let before = self.entries.len();
        self.entries.retain(|e| e.id != id);
        self.entries.len() < before
    }

    /// Toggles the starred state of an entry by ID. Returns the new starred value if found.
    pub fn toggle_star(&mut self, id: u64) -> Option<bool> {
        let entry = self.entries.iter_mut().find(|e| e.id == id)?;
        entry.starred = !entry.starred;
        Some(entry.starred)
    }

    /// Increments `hits` for every matched entry ID returned by [`apply_replacements`].
    pub fn record_hits(&mut self, matched_ids: &[u64]) {
        for &id in matched_ids {
            if let Some(entry) = self.entries.iter_mut().find(|e| e.id == id) {
                entry.hits = entry.hits.saturating_add(1);
            }
        }
    }

    /// Records or increments a pending auto-learn suggestion in the inbox.
    pub fn record_suggestion(&mut self, wrong: &str, right: &str, app_name: &str, now_unix: u64) {
        let wrong_norm = normalize_spaces(wrong);
        let right_norm = normalize_spaces(right);
        if wrong_norm.is_empty() || right_norm.is_empty() || wrong_norm == right_norm {
            return;
        }
        let w_key = wrong_norm.to_lowercase();
        let r_key = right_norm.to_lowercase();
        if let Some(existing) = self
            .suggestions
            .iter_mut()
            .find(|s| s.wrong.to_lowercase() == w_key && s.right.to_lowercase() == r_key)
        {
            existing.count = existing.count.saturating_add(1);
            existing.right = right_norm;
            if !app_name.is_empty() {
                existing.app_name = app_name.to_owned();
            }
            existing.last_unix = now_unix;
            return;
        }
        let id = self.allocate_id();
        self.suggestions.push(AutoLearnSuggestion {
            id,
            wrong: wrong_norm,
            right: right_norm,
            app_name: app_name.to_owned(),
            count: 1,
            last_unix: now_unix,
        });
        if self.suggestions.len() > MAX_PENDING_SUGGESTIONS {
            self.suggestions.sort_by(|a, b| {
                b.count
                    .cmp(&a.count)
                    .then_with(|| b.last_unix.cmp(&a.last_unix))
            });
            self.suggestions.truncate(MAX_PENDING_SUGGESTIONS);
        }
    }

    /// Promotes a pending suggestion into an active `AutoLearned` dictionary rule.
    pub fn accept_suggestion(&mut self, id: u64) -> Option<u64> {
        let pos = self.suggestions.iter().position(|s| s.id == id)?;
        let suggestion = self.suggestions.remove(pos);
        self.add_entry(
            &suggestion.wrong,
            &suggestion.right,
            false,
            DictSource::AutoLearned,
        )
        .ok()
    }

    /// Dismisses a pending suggestion by ID.
    pub fn dismiss_suggestion(&mut self, id: u64) -> bool {
        let before = self.suggestions.len();
        self.suggestions.retain(|s| s.id != id);
        self.suggestions.len() < before
    }

    /// Exports canonical replacement terms as comma-separated vocabulary hints for backward compatibility.
    pub fn to_vocab_csv(&self) -> String {
        let mut seen = HashSet::new();
        let mut terms = Vec::new();
        for entry in &self.entries {
            let term = entry.right.trim();
            if !term.is_empty() && seen.insert(term.to_lowercase()) {
                terms.push(term);
            }
        }
        terms.join(", ")
    }
}

/// Returns the default path `%APPDATA%\Draftr\dictionary.json`.
pub fn dictionary_path() -> PathBuf {
    data_dir().join("dictionary.json")
}

/// Loads `dictionary.json` from a specific path, quarantining unreadable JSON safely.
pub fn load_from(path: &Path) -> (DictionaryStore, Option<String>) {
    load_json_with_quarantine(
        path,
        "dictionary",
        |raw| serde_json::from_str::<DictionaryStore>(raw),
        DictionaryStore::default,
    )
}

/// Loads `%APPDATA%\Draftr\dictionary.json` with quarantine-on-corrupt protection.
pub fn load() -> (DictionaryStore, Option<String>) {
    load_from(&dictionary_path())
}

/// Persists `DictionaryStore` atomically to a specific path.
pub fn save_to(path: &Path, store: &DictionaryStore) -> std::io::Result<()> {
    let bytes = serde_json::to_vec_pretty(store).map_err(std::io::Error::other)?;
    atomic_write(path, &bytes)
}

/// Persists `DictionaryStore` atomically to `%APPDATA%\Draftr\dictionary.json`.
pub fn save(store: &DictionaryStore) -> std::io::Result<()> {
    save_to(&dictionary_path(), store)
}

/// Imports existing comma/semicolon/newline-separated `settings.vocab` terms into `store`
/// as vocabulary hint entries (`wrong = ""`) without creating duplicates.
///
/// Returns the number of newly imported entries.
pub fn migrate_from_vocab_csv(store: &mut DictionaryStore, vocab: &str) -> usize {
    let mut existing_keys: HashSet<String> = store
        .entries
        .iter()
        .filter(|e| e.wrong.trim().is_empty())
        .map(|e| e.right.trim().to_lowercase())
        .collect();
    let (_, unix) = now_stamp();
    let mut added = 0usize;
    for term in vocab_words(vocab) {
        let norm = normalize_spaces(&term);
        if norm.is_empty() || norm.contains('\0') || norm.chars().count() > MAX_DICT_TERM_LEN {
            continue;
        }
        let key = norm.to_lowercase();
        if existing_keys.insert(key) {
            let id = store.allocate_id();
            store.entries.push(DictionaryEntry {
                id,
                wrong: String::new(),
                right: norm,
                case_sensitive: false,
                starred: false,
                source: DictSource::Manual,
                hits: 0,
                created_unix: unix,
            });
            added += 1;
        }
    }
    store.migrated_vocab = true;
    added
}

fn normalize_spaces(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn is_apostrophe(c: char) -> bool {
    matches!(c, '\'' | '’')
}

/// Checks Unicode whole-word boundaries and skips apostrophe contractions (`'t`, `'s`, `don't`, `cat's`).
fn has_dict_boundaries(text: &str, start: usize, end: usize) -> bool {
    let before = &text[..start];
    let after = &text[end..];

    if let Some(prev) = before.chars().next_back() {
        if is_word_char(prev) {
            return false;
        }
        if is_apostrophe(prev) {
            let before_apos = &before[..before.len() - prev.len_utf8()];
            if before_apos.chars().next_back().is_some_and(is_word_char) {
                return false;
            }
        }
    }

    if let Some(next) = after.chars().next() {
        if is_word_char(next) {
            return false;
        }
        if is_apostrophe(next) {
            let after_apos = &after[next.len_utf8()..];
            if after_apos.chars().next().is_some_and(is_word_char) {
                return false;
            }
        }
    }

    true
}

fn is_sentence_start(text: &str, start: usize) -> bool {
    let before = &text[..start];
    let trimmed = before.trim_end_matches(|c: char| {
        c == ' ' || c == '\t' || matches!(c, '"' | '“' | '\'' | '‘' | '(' | '[')
    });
    trimmed.is_empty() || trimmed.ends_with(['.', '!', '?', '\n', '\r'])
}

fn capitalize_first_char(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) if first.is_lowercase() => {
            format!("{}{}", first.to_uppercase(), chars.as_str())
        }
        _ => s.to_owned(),
    }
}

fn compile_wrong_regex(wrong: &str, case_sensitive: bool) -> Option<Regex> {
    let parts: Vec<String> = wrong.split_whitespace().map(regex::escape).collect();
    if parts.is_empty() {
        return None;
    }
    let body = parts.join(r"\s+");
    let pattern = if case_sensitive {
        body
    } else {
        format!("(?i){body}")
    };
    Regex::new(&pattern).ok()
}

/// Applies deterministic longest-match-first Unicode word-boundary dictionary replacements.
///
/// - Skips vocabulary-hint entries where `wrong` is empty.
/// - Skips apostrophe contractions (e.g. `'t`, `'s`, `don't`, `cat's`).
/// - Preserves sentence-initial capitalization when `!case_sensitive` and `right` is lowercase
///   (without internal camelCase brand styling such as `iPhone` or `macOS`).
/// - Performs a single non-recursive pass and ignores no-op matches where the text already equals
///   the replacement.
///
/// Returns `(replaced_text, matched_entry_ids, replacement_count)`.
pub fn apply_replacements(text: &str, entries: &[DictionaryEntry]) -> (String, Vec<u64>, u32) {
    if text.is_empty() || text.len() > 2_000_000 || entries.is_empty() {
        return (text.to_owned(), Vec::new(), 0);
    }

    // Collect active replacement rules sorted longest `wrong` first.
    let mut active: Vec<(usize, &DictionaryEntry)> = entries
        .iter()
        .filter_map(|e| {
            let wrong = e.wrong.trim();
            let right = e.right.trim();
            if wrong.is_empty() || right.is_empty() {
                return None;
            }
            let norm_len = wrong
                .split_whitespace()
                .map(|part| part.chars().count())
                .sum::<usize>()
                + wrong.split_whitespace().count().saturating_sub(1);
            Some((norm_len, e))
        })
        .collect();

    if active.is_empty() {
        return (text.to_owned(), Vec::new(), 0);
    }

    active.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.case_sensitive.cmp(&a.1.case_sensitive))
            .then_with(|| a.1.id.cmp(&b.1.id))
    });

    // (start, end, replacement, entry_id)
    let mut chosen: Vec<(usize, usize, String, u64)> = Vec::new();
    for &(_, entry) in &active {
        let Some(re) = compile_wrong_regex(&entry.wrong, entry.case_sensitive) else {
            continue;
        };
        let right = entry.right.trim();
        let right_has_internal_upper = right.chars().skip(1).any(char::is_uppercase);
        for m in re.find_iter(text) {
            let (start, end) = (m.start(), m.end());
            if !has_dict_boundaries(text, start, end) {
                continue;
            }
            if chosen.iter().any(|&(cs, ce, _, _)| start < ce && end > cs) {
                continue;
            }
            let matched = &text[start..end];
            let replacement = if !entry.case_sensitive
                && !right_has_internal_upper
                && right.chars().next().is_some_and(char::is_lowercase)
                && matched.chars().next().is_some_and(char::is_uppercase)
                && is_sentence_start(text, start)
            {
                capitalize_first_char(right)
            } else {
                right.to_owned()
            };
            if replacement == matched {
                continue;
            }
            chosen.push((start, end, replacement, entry.id));
        }
    }

    if chosen.is_empty() {
        return (text.to_owned(), Vec::new(), 0);
    }

    chosen.sort_by_key(|&(start, _, _, _)| start);

    let mut out = String::with_capacity(text.len() + 16);
    let mut matched_ids = Vec::with_capacity(chosen.len());
    let mut cursor = 0usize;
    for (start, end, replacement, id) in chosen {
        if start < cursor {
            continue;
        }
        out.push_str(&text[cursor..start]);
        out.push_str(&replacement);
        matched_ids.push(id);
        cursor = end;
    }
    out.push_str(&text[cursor..]);
    let count = matched_ids.len() as u32;
    (out, matched_ids, count)
}

const EDIT_STOPWORDS: &[&str] = &[
    "a", "an", "the", "and", "or", "but", "nor", "for", "yet", "so", "in", "on", "at", "to",
    "of", "by", "as", "is", "am", "are", "was", "were", "be", "been", "being", "have", "has",
    "had", "do", "does", "did", "done", "can", "could", "will", "would", "shall", "should",
    "may", "might", "must", "this", "that", "these", "those", "with", "from", "into", "onto",
    "over", "under", "about", "after", "before", "between", "through", "during", "without",
    "because", "while", "where", "when", "what", "which", "who", "whom", "whose", "how", "why",
    "there", "their", "they", "them", "here", "your", "yours", "our", "ours", "mine", "his",
    "her", "hers", "him", "she", "he", "it", "its", "we", "us", "you", "me", "my", "i", "not",
    "no", "yes", "yeah", "just", "only", "also", "very", "really", "actually", "basically",
    "literally", "then", "than", "now", "too", "all", "some", "any", "each", "every", "more",
    "most", "other", "such", "same", "good", "best", "well", "ok", "okay", "sure", "please",
    "thanks", "thank", "hello", "hey", "hi",
];

fn tokenize_edit_words(text: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    for raw in text.split_whitespace() {
        let trimmed = raw.trim_matches(|c: char| !c.is_alphanumeric() && c != '_' && c != '\'' && c != '’');
        let trimmed = trimmed.trim_matches(['\'', '’']);
        if !trimmed.is_empty() {
            tokens.push(trimmed);
        }
    }
    tokens
}

fn contains_contraction(s: &str) -> bool {
    let bytes = s.as_bytes();
    for (idx, ch) in s.char_indices() {
        if is_apostrophe(ch) {
            let has_left = s[..idx].chars().next_back().is_some_and(char::is_alphabetic);
            let after_idx = idx + ch.len_utf8();
            let has_right = after_idx < bytes.len()
                && s[after_idx..].chars().next().is_some_and(char::is_alphabetic);
            if has_left && has_right {
                return true;
            }
        }
    }
    false
}

fn is_stopword_phrase(s: &str) -> bool {
    let lower = s.to_lowercase();
    if EDIT_STOPWORDS.contains(&lower.as_str()) {
        return true;
    }
    let parts: Vec<&str> = lower.split_whitespace().collect();
    !parts.is_empty() && parts.iter().all(|p| EDIT_STOPWORDS.contains(p))
}

fn norm_edit_key(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn damerau_levenshtein(a: &str, b: &str) -> usize {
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
                let mapped = match lc {
                    'c' | 'q' => 'k',
                    'z' => 's',
                    _ => lc,
                };
                if out.chars().last() != Some(mapped) {
                    out.push(mapped);
                }
            }
        }
    }
    out
}

fn lcs_anchors(a: &[String], b: &[String]) -> Vec<(usize, usize)> {
    let n = a.len();
    let m = b.len();
    let mut dp = vec![vec![0u16; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            if a[i] == b[j] {
                dp[i][j] = dp[i + 1][j + 1].saturating_add(1);
            } else {
                dp[i][j] = dp[i + 1][j].max(dp[i][j + 1]);
            }
        }
    }
    let mut anchors = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if a[i] == b[j] {
            anchors.push((i, j));
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    anchors
}

fn is_candidate_pair_valid(orig: &str, edit: &str, existing: &[DictionaryEntry]) -> bool {
    if orig == edit {
        return false;
    }
    let orig_chars = orig.chars().count();
    let edit_chars = edit.chars().count();
    if orig_chars < 2 || edit_chars < 2 || orig_chars > 48 || edit_chars > 48 {
        return false;
    }
    if orig.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ',')
        || edit.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ',')
    {
        return false;
    }
    if contains_contraction(orig) || contains_contraction(edit) {
        return false;
    }
    if is_stopword_phrase(orig) || is_stopword_phrase(edit) {
        return false;
    }

    let orig_lower = orig.to_lowercase();
    let edit_lower = edit.to_lowercase();
    let already_exists = existing.iter().any(|e| {
        if e.wrong.trim().is_empty() {
            e.right.eq_ignore_ascii_case(edit) && orig_lower == edit_lower
        } else {
            e.wrong.trim().to_lowercase() == orig_lower
                && e.right.trim().to_lowercase() == edit_lower
        }
    });
    if already_exists {
        return false;
    }

    let an = norm_edit_key(orig);
    let bn = norm_edit_key(edit);
    if an.is_empty() || bn.is_empty() {
        return false;
    }
    if an == bn {
        return true;
    }

    let max_len = an.chars().count().max(bn.chars().count());
    let dist = damerau_levenshtein(&an, &bn);
    let dl_ok = dist <= 3 && dist < max_len && (max_len >= 4 || dist <= 1);
    if dl_ok {
        return true;
    }

    let skel_a = consonant_skeleton(&an);
    let skel_b = consonant_skeleton(&bn);
    skel_b.chars().count() >= 2 && skel_a == skel_b
}

fn is_capitalized_term(s: &str) -> bool {
    s.chars().any(char::is_uppercase)
}

/// Extracts up to 4 safe local auto-dictionary `(wrong, right)` candidates by aligning
/// an originally pasted utterance against the user's post-paste edited version.
///
/// Uses bounded LCS token alignment, Damerau-Levenshtein (`<= 3`) or consonant-skeleton
/// similarity, stopword & contraction filtering, existing-entry deduplication, and
/// prioritizes capitalized proper nouns/identifiers first.
pub fn extract_edit_candidates(
    original: &str,
    edited: &str,
    existing: &[DictionaryEntry],
) -> Vec<(String, String)> {
    const MAX_INPUT_CHARS: usize = 4_000;
    const MAX_TOKENS: usize = 160;

    if original.trim().is_empty()
        || edited.trim().is_empty()
        || original == edited
        || original.chars().count() > MAX_INPUT_CHARS
        || edited.chars().count() > MAX_INPUT_CHARS
    {
        return Vec::new();
    }

    let orig_toks = tokenize_edit_words(original);
    let edit_toks = tokenize_edit_words(edited);
    if orig_toks.is_empty()
        || edit_toks.is_empty()
        || orig_toks.len() > MAX_TOKENS
        || edit_toks.len() > MAX_TOKENS
    {
        return Vec::new();
    }

    let orig_lower: Vec<String> = orig_toks.iter().map(|t| t.to_lowercase()).collect();
    let edit_lower: Vec<String> = edit_toks.iter().map(|t| t.to_lowercase()).collect();

    let mut anchors = lcs_anchors(&orig_lower, &edit_lower);
    anchors.push((orig_toks.len(), edit_toks.len()));

    let mut raw_pairs: Vec<(String, String)> = Vec::new();
    let (mut prev_o, mut prev_e) = (0usize, 0usize);

    for (ao, ae) in anchors {
        // Also inspect anchor itself for pure casing changes (e.g., "wispr" -> "Wispr").
        if ao > prev_o && ae > prev_e {
            let o_span = &orig_toks[prev_o..ao];
            let e_span = &edit_toks[prev_e..ae];
            if o_span.len() == e_span.len() && o_span.len() <= 4 {
                for (&o, &e) in o_span.iter().zip(e_span.iter()) {
                    raw_pairs.push((o.to_owned(), e.to_owned()));
                }
            } else if o_span.len() == 2 && e_span.len() == 1 {
                raw_pairs.push((format!("{} {}", o_span[0], o_span[1]), e_span[0].to_owned()));
            } else if o_span.len() == 1 && e_span.len() == 2 {
                raw_pairs.push((o_span[0].to_owned(), format!("{} {}", e_span[0], e_span[1])));
            }
        }
        if ao < orig_toks.len() && ae < edit_toks.len() && orig_toks[ao] != edit_toks[ae] {
            raw_pairs.push((orig_toks[ao].to_owned(), edit_toks[ae].to_owned()));
        }
        prev_o = ao.saturating_add(1);
        prev_e = ae.saturating_add(1);
    }

    let mut seen = HashSet::new();
    let mut filtered: Vec<(String, String)> = Vec::new();
    for (orig, edit) in raw_pairs {
        if !is_candidate_pair_valid(&orig, &edit, existing) {
            continue;
        }
        let dedup_key = (orig.to_lowercase(), edit.to_lowercase());
        if seen.insert(dedup_key) {
            filtered.push((orig, edit));
        }
    }

    // Capitalized proper nouns / CamelCase identifiers first, preserving relative order.
    let mut caps_first: Vec<(String, String)> = Vec::with_capacity(filtered.len());
    let mut lowercase_rest: Vec<(String, String)> = Vec::new();
    for pair in filtered {
        if is_capitalized_term(&pair.1) {
            caps_first.push(pair);
        } else {
            lowercase_rest.push(pair);
        }
    }
    caps_first.extend(lowercase_rest);
    caps_first.truncate(MAX_EDIT_CANDIDATES);
    caps_first
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: u64, wrong: &str, right: &str, case_sensitive: bool) -> DictionaryEntry {
        DictionaryEntry {
            id,
            wrong: wrong.into(),
            right: right.into(),
            case_sensitive,
            starred: false,
            source: DictSource::Manual,
            hits: 0,
            created_unix: 1_700_000_000,
        }
    }

    #[test]
    fn persistence_roundtrip_and_corrupt_quarantine() {
        let dir = std::env::temp_dir().join(format!("draftr-dict-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("dictionary.json");

        let mut store = DictionaryStore::default();
        let id1 = store
            .add_entry("wispr", "Wispr", false, DictSource::Manual)
            .unwrap();
        assert_eq!(id1, 1);
        store.toggle_star(id1);
        store.record_hits(&[id1, id1]);
        store.record_suggestion("kuber netes", "Kubernetes", "VS Code", 1_700_000_123);
        store.record_suggestion("kuber netes", "Kubernetes", "VS Code", 1_700_000_456);
        assert_eq!(store.suggestions.len(), 1);
        assert_eq!(store.suggestions[0].count, 2);

        save_to(&path, &store).unwrap();
        let (loaded, warn) = load_from(&path);
        assert!(warn.is_none());
        assert_eq!(loaded, store);
        assert_eq!(loaded.entries[0].hits, 2);
        assert!(loaded.entries[0].starred);

        // Corrupt JSON is quarantined cleanly with warning.
        std::fs::write(&path, "{broken dict").unwrap();
        let (recovered, warn) = load_from(&path);
        assert!(recovered.entries.is_empty());
        assert!(warn.unwrap_or_default().contains("dictionary.json.corrupt."));

        // Suggestion acceptance/dismissal and entry removal.
        let sug_id = store.suggestions[0].id;
        let accepted_id = store.accept_suggestion(sug_id).expect("suggestion should promote");
        assert!(store.suggestions.is_empty());
        assert!(store
            .entries
            .iter()
            .any(|e| e.id == accepted_id && e.source == DictSource::AutoLearned));
        assert!(store.remove_entry(accepted_id));
        assert!(!store.remove_entry(accepted_id));

        store.record_suggestion("draftrr", "Draftr", "Notepad", 1_700_000_789);
        let dismiss_id = store.suggestions[0].id;
        assert!(store.dismiss_suggestion(dismiss_id));
        assert!(store.suggestions.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrate_from_vocab_csv_deduplicates_safely() {
        let mut store = DictionaryStore::default();
        let first = migrate_from_vocab_csv(&mut store, "Parakeet, Ollama; CLAUDE.md\nollama,  ");
        assert_eq!(first, 3);
        assert!(store.migrated_vocab);
        assert_eq!(store.entries.len(), 3);
        assert!(store.entries.iter().all(|e| e.wrong.is_empty()));

        // Re-migrating overlapping vocab adds only brand-new terms.
        let second = migrate_from_vocab_csv(&mut store, "parakeet, Draftr, CLAUDE.md");
        assert_eq!(second, 1);
        assert_eq!(store.entries.len(), 4);
        assert_eq!(store.to_vocab_csv(), "Parakeet, Ollama, CLAUDE.md, Draftr");
    }

    #[test]
    fn apply_replacements_longest_first_boundaries_contractions_and_sentence_caps() {
        let entries = vec![
            entry(1, "whisper", "Wispr", false),
            entry(2, "whisper flow", "Wispr Flow", false),
            entry(3, "drafter", "draftr", false),
            entry(4, "don", "Donald", false),
            entry(5, "t", "tea", false),
            entry(6, "s", "south", false),
            entry(7, "iphone", "iPhone", false),
            entry(8, "CUDA", "CUDA-12", true),
            entry(9, "", "VocabularyOnly", false),
        ];

        // Longest-match-first chooses "whisper flow" over "whisper".
        let (out, ids, count) = apply_replacements("Try whisper flow and whisper today.", &entries);
        assert_eq!(out, "Try Wispr Flow and Wispr today.");
        assert_eq!(ids, vec![2, 1]);
        assert_eq!(count, 2);

        // Sentence-initial capitalization preserved for lowercase right ("draftr"),
        // while internal brand casing ("iPhone") is preserved verbatim.
        let (out2, ids2, count2) =
            apply_replacements("Drafter is great. Iphone is fine. Use drafter.", &entries);
        assert_eq!(out2, "Draftr is great. iPhone is fine. Use draftr.");
        assert_eq!(ids2, vec![3, 7, 3]);
        assert_eq!(count2, 3);

        // Contractions (`don't`, `cat's`, curly `don’t`) must never be corrupted.
        let (out3, ids3, count3) = apply_replacements("I don't touch cat's bowl, don’t worry.", &entries);
        assert_eq!(out3, "I don't touch cat's bowl, don’t worry.");
        assert!(ids3.is_empty());
        assert_eq!(count3, 0);

        // Case-sensitive rule only replaces exact case; already-matching text is not counted as a hit.
        let (out4, ids4, count4) = apply_replacements("Run cuda vs CUDA and Wispr.", &entries);
        assert_eq!(out4, "Run cuda vs CUDA-12 and Wispr.");
        assert_eq!(ids4, vec![8]);
        assert_eq!(count4, 1);

        // Unicode word boundaries work cleanly.
        let unicode_entries = vec![entry(10, "cafe", "Café", false)];
        let (out5, ids5, count5) = apply_replacements("Meet at the cafe, not caffeine.", &unicode_entries);
        assert_eq!(out5, "Meet at the Café, not caffeine.");
        assert_eq!(ids5, vec![10]);
        assert_eq!(count5, 1);
    }

    #[test]
    fn extract_edit_candidates_aligns_filters_and_prioritizes_capitalized() {
        let existing = vec![entry(1, "olama", "Ollama", false)];

        // Single-word edit + 2-to-1 merge + casing fix, skipping stopwords/contractions/existing.
        let original = "I don't use olama or whisper or kuber netes in the local build for fast desk.";
        let edited = "I didn't use Ollama or Wispr or Kubernetes in a local build for fast draftr.";
        // Note: "fast" unchanged; "desk" vs "draftr" is too far (dist 5); "olama"->"Ollama" exists.
        let cands = extract_edit_candidates(original, edited, &existing);
        assert!(
            cands.contains(&("whisper".into(), "Wispr".into())),
            "expected whisper->Wispr in {cands:?}"
        );
        assert!(
            cands.contains(&("kuber netes".into(), "Kubernetes".into())),
            "expected kuber netes->Kubernetes in {cands:?}"
        );
        assert!(
            !cands.iter().any(|(w, _)| w.eq_ignore_ascii_case("olama")),
            "existing rule must be skipped: {cands:?}"
        );
        assert!(
            !cands.iter().any(|(w, _)| w.contains('\'')),
            "contractions must be filtered: {cands:?}"
        );
        assert!(
            !cands.iter().any(|(w, _)| w == "the" || w == "desk"),
            "stopwords and distant words must be filtered: {cands:?}"
        );

        // Prioritizes capitalized candidates first and caps at 4.
        let orig_many = "check alfa bravo charlie delta echo foxtrot";
        let edit_many = "check alpha Bravo charli Delta Echo Foxtrot";
        let capped = extract_edit_candidates(orig_many, edit_many, &[]);
        assert_eq!(capped.len(), 4, "must cap at 4: {capped:?}");
        // All 4 capitalized candidates should appear ahead of lowercase "alpha"/"charli".
        assert!(
            capped.iter().all(|(_, right)| right.chars().next().is_some_and(char::is_uppercase)),
            "capitalized candidates must come first: {capped:?}"
        );

        // Consonant-skeleton match (e.g. "parakit" -> "Parakeet").
        let phonetic = extract_edit_candidates("run parakit locally", "run Parakeet locally", &[]);
        assert_eq!(phonetic, vec![("parakit".into(), "Parakeet".into())]);
    }
}
