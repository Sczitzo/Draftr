//! Local misspelling -> replacement dictionary, vocab migration, and bounded post-paste edit learning.


use crate::storage::{atomic_write, data_dir, load_json_with_quarantine, now_stamp, vocab_words, CURRENT_SCHEMA_VERSION};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Maximum length (in Unicode scalar values) for a dictionary term.
pub const MAX_DICT_TERM_LEN: usize = 200;

/// Maximum number of saved entries in `dictionary.json`.
pub const MAX_DICT_ENTRIES: usize = 2_000;

/// Maximum number of dismissed auto-learn suggestion pairs remembered across sessions.
pub const MAX_DISMISSED_SUGGESTIONS: usize = 500;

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
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub preset_pack: String,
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
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct DictionaryStore {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default = "default_next_id")]
    pub next_id: u64,
    pub entries: Vec<DictionaryEntry>,
    pub suggestions: Vec<AutoLearnSuggestion>,
    #[serde(default)]
    pub dismissed_suggestions: Vec<(String, String)>,
    pub migrated_vocab: bool,
    #[serde(flatten)]
    pub extra_fields: serde_json::Map<String, serde_json::Value>,
}

impl Default for DictionaryStore {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            next_id: 1,
            entries: Vec::new(),
            suggestions: Vec::new(),
            dismissed_suggestions: Vec::new(),
            migrated_vocab: false,
            extra_fields: serde_json::Map::new(),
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

    fn validate_terms(wrong: &str, right: &str) -> Result<(String, String), String> {
        if wrong.contains('\0') || right.contains('\0') {
            return Err("Dictionary terms cannot contain NUL bytes.".into());
        }
        if wrong.chars().any(char::is_control) || right.chars().any(char::is_control) {
            return Err("Dictionary terms cannot contain control characters.".into());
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
        if !wrong_norm.is_empty() && wrong_norm == right_norm {
            return Err("Spoken and replacement words must differ.".into());
        }
        Ok((wrong_norm, right_norm))
    }

    fn has_duplicate_conflict(
        &self,
        exclude_id: Option<u64>,
        wrong_norm: &str,
        right_norm: &str,
        case_sensitive: bool,
    ) -> bool {
        self.entries.iter().any(|existing| {
            if exclude_id == Some(existing.id) {
                return false;
            }
            if wrong_norm.is_empty() {
                existing.wrong.trim().is_empty()
                    && existing.right.trim().to_lowercase() == right_norm.to_lowercase()
            } else if case_sensitive || existing.case_sensitive {
                existing.wrong == wrong_norm
            } else {
                existing.wrong.to_lowercase() == wrong_norm.to_lowercase()
            }
        })
    }

    /// Adds a validated dictionary entry, rejecting empty `right`, NUL/control characters,
    /// overlong terms, no-op pairs, duplicate rules, or exceeding [`MAX_DICT_ENTRIES`].
    pub fn add_entry(
        &mut self,
        wrong: &str,
        right: &str,
        case_sensitive: bool,
        source: DictSource,
    ) -> Result<u64, String> {
        let (wrong_norm, right_norm) = Self::validate_terms(wrong, right)?;

        if self.has_duplicate_conflict(None, &wrong_norm, &right_norm, case_sensitive) {
            return Err(if wrong_norm.is_empty() {
                format!("“{right_norm}” is already in your dictionary.")
            } else {
                format!("A replacement rule for “{wrong_norm}” already exists.")
            });
        }

        if self.entries.len() >= MAX_DICT_ENTRIES {
            return Err(format!(
                "You can save up to {MAX_DICT_ENTRIES} dictionary entries."
            ));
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
            preset_pack: String::new(), created_unix: unix,
        });
        Ok(id)
    }

    /// Updates an existing dictionary entry in place, preserving metadata (`id`, `starred`,
    /// `hits`, `source`, `created_unix`) and enforcing validation & duplicate checks against other entries.
    pub fn update_entry(
        &mut self,
        id: u64,
        wrong: &str,
        right: &str,
        case_sensitive: bool,
    ) -> Result<(), String> {
        let pos = self
            .entries
            .iter()
            .position(|e| e.id == id)
            .ok_or_else(|| "That dictionary entry no longer exists.".to_owned())?;
        let (wrong_norm, right_norm) = Self::validate_terms(wrong, right)?;
        if self.has_duplicate_conflict(Some(id), &wrong_norm, &right_norm, case_sensitive) {
            return Err(if wrong_norm.is_empty() {
                format!("“{right_norm}” is already in your dictionary.")
            } else {
                format!("A replacement rule for “{wrong_norm}” already exists.")
            });
        }
        let entry = &mut self.entries[pos];
        entry.preset_pack.clear();
        entry.wrong = wrong_norm;
        entry.right = right_norm;
        entry.case_sensitive = case_sensitive;
        Ok(())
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
        let w_key = wrong_norm.trim().to_lowercase();
        let r_key = right_norm.trim().to_lowercase();
        if self
            .dismissed_suggestions
            .iter()
            .any(|(dw, dr)| dw.trim().to_lowercase() == w_key && dr.trim().to_lowercase() == r_key)
        {
            return;
        }
        if let Some(existing) = self
            .suggestions
            .iter_mut()
            .find(|s| s.wrong.trim().to_lowercase() == w_key && s.right.trim().to_lowercase() == r_key)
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
    pub fn accept_suggestion(&mut self, id: u64) -> Result<u64, String> {
        let pos = self
            .suggestions
            .iter()
            .position(|s| s.id == id)
            .ok_or_else(|| "That learned suggestion is no longer pending.".to_owned())?;
        let (wrong, right) = {
            let s = &self.suggestions[pos];
            (s.wrong.clone(), s.right.clone())
        };
        let entry_id = self.add_entry(&wrong, &right, false, DictSource::AutoLearned)?;
        self.suggestions.remove(pos);
        let w_key = wrong.trim().to_lowercase();
        let r_key = right.trim().to_lowercase();
        self.dismissed_suggestions.retain(|(dw, dr)| {
            !(dw.trim().to_lowercase() == w_key && dr.trim().to_lowercase() == r_key)
        });
        Ok(entry_id)
    }

    /// Dismisses a pending suggestion by ID and remembers the normalized pair across sessions.
    pub fn dismiss_suggestion(&mut self, id: u64) -> bool {
        let Some(pos) = self.suggestions.iter().position(|s| s.id == id) else {
            return false;
        };
        let removed = self.suggestions.remove(pos);
        let w_key = removed.wrong.trim().to_lowercase();
        let r_key = removed.right.trim().to_lowercase();
        if !w_key.is_empty() && !r_key.is_empty() {
            self.dismissed_suggestions.retain(|(dw, dr)| {
                !(dw.trim().to_lowercase() == w_key && dr.trim().to_lowercase() == r_key)
            });
            self.dismissed_suggestions.push((w_key, r_key));
            if self.dismissed_suggestions.len() > MAX_DISMISSED_SUGGESTIONS {
                let drop_n = self.dismissed_suggestions.len() - MAX_DISMISSED_SUGGESTIONS;
                self.dismissed_suggestions.drain(0..drop_n);
            }
        }
        true
    }

    /// Restores a previously dismissed auto-learn suggestion into `suggestions` and clears it
    /// from `dismissed_suggestions` without creating duplicates.
    pub fn restore_dismissed_suggestion(&mut self, s: AutoLearnSuggestion) {
        let w_key = s.wrong.trim().to_lowercase();
        let r_key = s.right.trim().to_lowercase();
        self.dismissed_suggestions.retain(|(dw, dr)| {
            !(dw.trim().to_lowercase() == w_key && dr.trim().to_lowercase() == r_key)
        });
        let already_pending = self.suggestions.iter().any(|existing| {
            existing.id == s.id
                || (existing.wrong.trim().to_lowercase() == w_key
                    && existing.right.trim().to_lowercase() == r_key)
        });
        if !already_pending {
            self.next_id = self.next_id.max(s.id.saturating_add(1)).max(1);
            self.suggestions.push(s);
        }
    }

    /// Exports canonical replacement terms as comma-separated vocabulary hints, bounded to `max_bytes`.
    pub fn to_vocab_csv_clamped(&self, max_bytes: usize) -> String {
        let mut seen = HashSet::new();
        let mut out = String::new();
        for entry in &self.entries {
            let term = entry.right.trim();
            if term.is_empty() || term.contains([',', ';', '\n', '\r', '\0']) {
                continue;
            }
            if seen.insert(term.to_lowercase()) {
                let sep = if out.is_empty() { "" } else { ", " };
                if out.len() + sep.len() + term.len() > max_bytes {
                    break;
                }
                out.push_str(sep);
                out.push_str(term);
            }
        }
        out
    }

    /// Exports canonical replacement terms as comma-separated vocabulary hints for backward compatibility.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn to_vocab_csv(&self) -> String {
        self.to_vocab_csv_clamped(usize::MAX)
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

/// Strictly loads `dictionary.json` without quarantining or defaulting on I/O or parse errors.
pub fn load_from_strict(path: &Path) -> Result<DictionaryStore, String> {
    let raw = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(DictionaryStore::default());
        }
        Err(e) => return Err(format!("Could not read dictionary: {e}")),
    };
    if raw.trim().is_empty() {
        return Ok(DictionaryStore::default());
    }
    let mut store = serde_json::from_str::<DictionaryStore>(&raw)
        .map_err(|e| format!("Could not parse dictionary.json: {e}"))?;
    let max_existing = store
        .entries
        .iter()
        .map(|e| e.id)
        .chain(store.suggestions.iter().map(|s| s.id))
        .max()
        .unwrap_or(0);
    store.next_id = store.next_id.max(max_existing.saturating_add(1)).max(1);
    Ok(store)
}

/// Loads `%APPDATA%\Draftr\dictionary.json` with quarantine-on-corrupt protection.
pub fn load() -> (DictionaryStore, Option<String>) {
    load_from(&dictionary_path())
}

/// For dictation. A damaged file is left alone here, because only the app can tell the user.
pub fn load_read_only() -> DictionaryStore {
    let path = dictionary_path();
    crate::storage::read_with_retry(|| load_from_strict(&path)).unwrap_or_default()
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
    if store.migrated_vocab {
        return 0;
    }
    let mut existing_keys: HashSet<String> = store
        .entries
        .iter()
        .map(|e| e.right.trim().to_lowercase())
        .filter(|k| !k.is_empty())
        .collect();
    let (_, unix) = now_stamp();
    let mut added = 0usize;
    for term in vocab_words(vocab) {
        if store.entries.len() >= MAX_DICT_ENTRIES {
            break;
        }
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
                preset_pack: String::new(), created_unix: unix,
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

/// Returns `true` when `text[start..end]` sits adjacent to an intra-word apostrophe contraction
/// (e.g. `'t`, `'s`, `don't`, `don’t`). A trailing possessive such as `cat's` is not one.
fn is_apostrophe_contraction_boundary(text: &str, start: usize, end: usize) -> bool {
    let before = &text[..start];
    let after = &text[end..];

    if let Some(prev) = before.chars().next_back() {
        if is_apostrophe(prev) {
            let before_apos = &before[..before.len() - prev.len_utf8()];
            if before_apos.chars().next_back().is_some_and(is_word_char) {
                return true;
            }
        }
    }

    if let Some(next) = after.chars().next() {
        if is_apostrophe(next) {
            // `drafter's` still names the drafter, so only the word itself is replaced.
            // "he's" is short for "he is", so a rule for "he" must leave it alone.
            let after_apos = &after[next.len_utf8()..];
            let owner = text[start..end].rsplit(|c: char| !is_word_char(c)).next().unwrap_or_default();
            let unowned = after_apos
                .strip_prefix(['s', 'S'])
                .filter(|_| !crate::formatting::takes_contracted_s(&owner.to_lowercase()))
                .unwrap_or(after_apos);
            if unowned.chars().next().is_some_and(is_word_char) {
                return true;
            }
        }
    }

    false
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

// Only vary typography inside a word. Never drop punctuation or turn a space into a hyphen.
fn alias_part(part: &str, flexible: bool) -> String {
    if !flexible {
        return regex::escape(part);
    }
    let mut pattern = String::new();
    let mut from = 0;
    for (at, punct) in part.match_indices(['\'', '’', '-', '‐', '‑']) {
        let end = at + punct.len();
        if part[..at].chars().next_back().is_some_and(char::is_alphanumeric)
            && part[end..].chars().next().is_some_and(char::is_alphanumeric)
        {
            pattern.push_str(&regex::escape(&part[from..at]));
            pattern.push_str(if matches!(punct, "'" | "’") { "['’]" } else { "[-‐‑]" });
            from = end;
        }
    }
    pattern.push_str(&regex::escape(&part[from..]));
    pattern
}

// A necessary condition only. The regex still checks spacing, case and punctuation.
fn contains_parts_in_order(mut text: &str, phrase: &str) -> bool {
    for part in phrase.split_whitespace() {
        let Some((_, rest)) = text.split_once(part) else {
            return false;
        };
        text = rest;
    }
    true
}

#[cfg(test)]
thread_local! {
    static ALIAS_COMPILATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn compile_wrong_regex(wrong: &str, case_sensitive: bool, flexible: bool) -> Option<Regex> {
    #[cfg(test)]
    ALIAS_COMPILATIONS.with(|count| count.set(count.get() + 1));
    let parts: Vec<String> = wrong.split_whitespace().map(|p| alias_part(p, flexible)).collect();
    if parts.is_empty() {
        return None;
    }
    let body = parts.join(r"[\t\p{Zs}]+");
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
/// - Keeps phrases on one line. Unambiguous, case-insensitive manual aliases also accept
///   typographic variants of apostrophes and hyphens inside words.
/// - Uses [`crate::formatting::has_whole_word_boundaries`] and skips apostrophe contractions
///   (e.g. `'t`, `'s`, `don't`), while a corrected name keeps its possessive `'s`.
/// - Skips protected spans (code blocks/inline code, URLs, emails, and technical literals).
/// - Preserves sentence-initial capitalization when `!case_sensitive` and `right` is lowercase
///   except for protected literals and internal camelCase styling such as `iPhone` or `macOS`.
/// - Performs a single non-recursive pass, reserving already-canonical longer spans so shorter
///   overlapping rules cannot rewrite them, while ignoring no-op matches for hit counting.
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

    let protected = crate::formatting::collect_protected_ranges(text);
    // (start, end, replacement, entry_id)
    let mut chosen: Vec<(usize, usize, String, u64)> = Vec::new();
    let mut reserved_spans: Vec<(usize, usize)> = Vec::new();
    // Every literal part must occur in the original text. Limit repeated scans to
    // short ASCII dictations so Unicode folding and punctuation variants stay exact.
    let folded = (text.len() <= 16_384 && text.is_ascii()).then(|| text.to_ascii_lowercase());
    for &(norm_len, entry) in &active {
        if let Some(lower) = folded.as_ref().filter(|_| entry.wrong.is_ascii()) {
            let possible = if entry.case_sensitive {
                contains_parts_in_order(text, &entry.wrong)
            } else {
                contains_parts_in_order(lower, &entry.wrong.to_ascii_lowercase())
            };
            if !possible {
                continue;
            }
        }
        let flexible = entry.source == DictSource::Manual
            && !entry.case_sensitive
            && entry.wrong.contains(['\'', '’', '-', '‐', '‑']);
        let Some(mut re) = compile_wrong_regex(&entry.wrong, entry.case_sensitive, flexible) else {
            continue;
        };
        // A second saved spelling must keep its literal punctuation. Check with
        // the matcher itself: Unicode case folding can equate letters (ſ/s)
        // that lowercasing keeps distinct. Only scan peers for an actual hit.
        if flexible && re.is_match(text) && active.iter().any(|&(len, other)| {
            len == norm_len && !std::ptr::eq(entry, other) && re.is_match(&other.wrong)
        }) {
            let Some(literal) = compile_wrong_regex(&entry.wrong, false, false) else {
                continue;
            };
            re = literal;
        }
        let right = entry.right.trim();
        let right_has_internal_upper = right.chars().skip(1).any(char::is_uppercase);
        let right_owns = right.to_lowercase().ends_with("'s") || right.to_lowercase().ends_with("’s");
        for m in re.find_iter(text) {
            let (start, end) = (m.start(), m.end());
            if !crate::formatting::has_whole_word_boundaries(text, start, end)
                || is_apostrophe_contraction_boundary(text, start, end)
                // "McDonald" -> "McDonald's" is already done in "McDonald's".
                || (right_owns && text[end..].starts_with(is_apostrophe))
            {
                continue;
            }
            if crate::formatting::range_overlaps_protected(&protected, start, end) {
                continue;
            }
            if reserved_spans.iter().any(|&(rs, re)| start < re && end > rs) {
                continue;
            }
            let matched = &text[start..end];
            let replacement = if !entry.case_sensitive
                && !right_has_internal_upper
                && right.chars().next().is_some_and(char::is_lowercase)
                && matched.chars().next().is_some_and(char::is_uppercase)
                && is_sentence_start(text, start)
                && crate::formatting::collect_protected_ranges(right).first().is_none_or(|r| r.0 != 0)
            {
                capitalize_first_char(right)
            } else {
                right.to_owned()
            };
            reserved_spans.push((start, end));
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

/// Additional conversational/greeting words excluded from auto-learned dictionary suggestions
/// on top of [`crate::formatting::is_english_stopword`].
const DICT_EXTRA_STOPWORDS: &[&str] = &[
    "actually", "also", "basically", "best", "done", "every", "good", "hello", "hey", "hi",
    "literally", "may", "might", "mine", "onto", "please", "shall", "sure", "thank", "thanks",
    "whose", "without",
];

fn is_edit_stopword(w: &str) -> bool {
    crate::formatting::is_english_stopword(w) || DICT_EXTRA_STOPWORDS.contains(&w)
}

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
    if is_edit_stopword(lower.as_str()) {
        return true;
    }
    let parts: Vec<&str> = lower.split_whitespace().collect();
    !parts.is_empty() && parts.iter().all(|p| is_edit_stopword(p))
}

fn norm_edit_key(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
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
                if !out.ends_with(mapped) {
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
            e.right.trim().to_lowercase() == edit_lower && orig_lower == edit_lower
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
    let dist = crate::formatting::damerau_levenshtein(&an, &bn);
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
            preset_pack: String::new(), created_unix: 1_700_000_000,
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

        // Strictly one-time: subsequent call is a no-op once migrated_vocab is true.
        let second = migrate_from_vocab_csv(&mut store, "parakeet, Draftr, CLAUDE.md");
        assert_eq!(second, 0);
        assert_eq!(store.entries.len(), 3);
        assert_eq!(store.to_vocab_csv(), "Parakeet, Ollama, CLAUDE.md");
    }

    #[test]
    fn skip_absent_aliases_without_changing_matches_or_counts() {
        let mut entries: Vec<_> = (1..=500)
            .map(|id| entry(id, &format!("project number {id}"), "wrong", false))
            .collect();
        entries.push(entry(501, "project number seven", "Project7", false));
        entries.push(entry(502, "PROJECT NUMBER", "wrong", true));
        entries.push(entry(503, "project", "wrong", false));
        entries.push(entry(504, "seven seven seven", "wrong", false));
        entries.push(entry(505, "seven number project", "wrong", false));
        ALIAS_COMPILATIONS.with(|count| count.set(0));
        let result = apply_replacements("Project\t NUMBER seven, project number seven.", &entries);
        assert_eq!(result, ("Project7, Project7.".into(), vec![501, 501], 2));
        assert_eq!(ALIAS_COMPILATIONS.with(|count| count.get()), 2);
    }

    #[test]
    fn alias_filter_preserves_unicode_and_long_transcripts() {
        let entries = [
            entry(1, "kilo", "K", false),
            entry(2, "sue's", "Sue", false),
            entry(3, "co‑op", "Coop", false),
            entry(4, "Kate", "Kate", false),
        ];
        assert_eq!(apply_replacements("Kilo sue’s co-op", &entries).0, "K Sue Coop");
        assert_eq!(apply_replacements("meet kate", &entries).0, "meet Kate");
        let long = format!("{}kilo", "keep ".repeat(4_000));
        assert_eq!(apply_replacements(&long, &entries).1, vec![1]);
    }

    #[test]
    fn spoken_aliases_preserve_literal_contact_details_at_sentence_start() {
        let mut store = DictionaryStore::default();
        for (wrong, right) in [
            ("work email", "pat+orders@example.org"),
            ("order page", "https://example.org/orders"),
            ("project site", "example.org"),
        ] {
            store.add_entry(wrong, right, false, DictSource::Manual).unwrap();
        }
        let (out, ids, count) = apply_replacements(
            "Work email, please. Order page! Project site?",
            &store.entries,
        );
        assert_eq!(out, "pat+orders@example.org, please. https://example.org/orders! example.org?");
        assert_eq!(ids, [1, 2, 3]);
        assert_eq!(count, 3);
        let prepared = crate::formatting::prepare_dictation_for_delivery(
            &out, &store.to_vocab_csv(), &[], false,
        );
        assert_eq!(prepared.corrected, out);
    }

    #[test]
    fn spoken_aliases_accept_only_equivalent_in_word_typography() {
        let entries = [
            entry(1, "sean o'neal", "Shawn O’Neill", false),
            entry(2, "twenty-one elm", "21 Elm Street, Unit 4", false),
            entry(3, "Pat O'Neil", "Pat O’Neill", true),
        ];
        let (out, ids, count) = apply_replacements(
            "Invite Sean O’Neal to twenty‑one Elm. Also sean  o'neal.", &entries,
        );
        assert_eq!(out, "Invite Shawn O’Neill to 21 Elm Street, Unit 4. Also Shawn O’Neill.");
        assert_eq!(ids, [1, 2, 1]);
        assert_eq!(count, 3);

        for input in [
            "Sean Oneal", "Sean O’Nealy",
            "Pat O’Neil", "pat o'neil", "twenty one Elm", "twenty—one Elm",
            "unsean O’Neal", "see `sean o’neal`.",
        ] {
            assert_eq!(apply_replacements(input, &entries), (input.to_owned(), vec![], 0));
        }
        assert_eq!(
            apply_replacements("Sean O’Neal’s", &entries),
            ("Shawn O’Neill’s".to_owned(), vec![1], 1)
        );
    }

    #[test]
    fn spoken_aliases_do_not_combine_separate_lines() {
        let entries = [entry(1, "office address", "21 Elm Street, Unit 4", false)];
        for input in ["office\naddress", "office\r\naddress", "office\u{2029}address"] {
            assert_eq!(apply_replacements(input, &entries), (input.to_owned(), vec![], 0));
        }
        assert_eq!(apply_replacements("office\u{a0}address", &entries).0, "21 Elm Street, Unit 4");
    }

    #[test]
    fn spoken_aliases_respect_explicit_punctuation_when_saved_rules_differ() {
        let entries = [
            entry(1, "marie-claire", "Marie-Claire", false),
            entry(2, "marie‑claire", "Marie Claire", false),
        ];
        let (out, ids, count) =
            apply_replacements("Use marie-claire, marie‑claire and marie‐claire.", &entries);
        assert_eq!(out, "Use Marie-Claire, Marie Claire and marie‐claire.");
        assert_eq!(ids, [1, 2]);
        assert_eq!(count, 2);
    }

    #[test]
    fn spoken_aliases_respect_distinct_spelling_with_unicode_case_folding() {
        // Rust's Unicode regex matches long s with s, and final sigma with sigma.
        // A lowercase-only collision check lets the earlier rule steal the later one.
        for (first, second) in [("sue's", "ſue’s"), ("ος-co", "οσ‑co")] {
            for (a, b) in [(first, second), (second, first)] {
                let entries = [entry(1, a, "First", false), entry(2, b, "Second", false)];
                let text = format!("Use {a} then {b}.");
                assert_eq!(
                    apply_replacements(&text, &entries),
                    ("Use First then Second.".into(), vec![1, 2], 2)
                );
            }
        }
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

        // A corrected name keeps its correction when it owns something.
        for (said, expected) in [
            ("I read drafter's notes.", "I read draftr's notes."),
            ("Drafter’s notes are here.", "Draftr’s notes are here."),
            ("The whisper flow's price.", "The Wispr Flow's price."),
            ("Don't use don's bag.", "Don't use Donald's bag."),
            ("Drafter'll and drafter'd stay.", "Drafter'll and drafter'd stay."),
            ("My drafter'small typo.", "My drafter'small typo."),
        ] {
            assert_eq!(apply_replacements(said, &entries).0, expected);
        }

        // "he's" is a contraction, and a brand that already owns its 's never gains a second one.
        let owned = [
            entry(1, "mcdonald", "McDonald's", false),
            entry(2, "levi", "Levi’s", false),
            entry(3, "he", "they", false),
            entry(4, "what", "which", false),
            entry(5, "one", "1", false),
        ];
        for same in ["McDonald's is open.", "Levi’s are blue.", "Levi's are blue.", "I think he's here.", "So what's new?", "To each one's own."] {
            assert_eq!(apply_replacements(same, &owned), (same.to_owned(), vec![], 0));
        }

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
    fn apply_replacements_skips_protected_spans_and_reserves_longer_rule_span() {
        let entries = vec![
            entry(1, "teh", "the", false),
            entry(2, "new york city", "New York City", false),
            entry(3, "new york", "NYC", false),
            entry(4, "c++", "C++", false),
        ];

        // 1. Protected spans (inline code, fenced code, URLs, emails, technical literals) are untouched,
        // while ordinary prose occurrences are still replaced.
        let input = "Fix teh bug in `teh` and https://teh.com/teh or teh@example.com plus src/teh.rs --teh-flag foo_teh_bar.\n```\nteh\n```";
        let (out, ids, count) = apply_replacements(input, &entries);
        assert_eq!(
            out,
            "Fix the bug in `teh` and https://teh.com/teh or teh@example.com plus src/teh.rs --teh-flag foo_teh_bar.\n```\nteh\n```"
        );
        assert_eq!(ids, vec![1]);
        assert_eq!(count, 1);

        // 2. Already-canonical longer phrase reserves its span (blocking shorter overlapping rules)
        // without emitting a hit or adding to matched_ids / count.
        let (out_city, ids_city, count_city) =
            apply_replacements("I love New York City and new york.", &entries);
        assert_eq!(out_city, "I love New York City and NYC.");
        assert_eq!(ids_city, vec![3]);
        assert_eq!(count_city, 1);

        // 3. Symbol boundaries from formatting::has_whole_word_boundaries prevent matching inside `c+++` or `ac++`.
        let (out_cpp, ids_cpp, count_cpp) =
            apply_replacements("Use c++ here, not c+++ or ac++.", &entries);
        assert_eq!(out_cpp, "Use C++ here, not c+++ or ac++.");
        assert_eq!(ids_cpp, vec![4]);
        assert_eq!(count_cpp, 1);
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

    #[test]
    fn load_from_strict_errors_on_corrupt_json() {
        let dir = std::env::temp_dir().join(format!(
            "draftr-dict-strict-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("dictionary.json");

        // Missing file returns default store.
        let missing = load_from_strict(&path).expect("missing file should default");
        assert!(missing.entries.is_empty());
        assert_eq!(missing.next_id, 1);

        // An empty file is a fresh dictionary, as it is for every other Draftr store.
        std::fs::write(&path, "\n").unwrap();
        assert!(load_from_strict(&path).expect("empty file should default").entries.is_empty());

        // Stale next_id is normalized in memory without touching disk.
        let raw_valid = serde_json::json!({
            "schema_version": CURRENT_SCHEMA_VERSION,
            "next_id": 2,
            "entries": [entry(7, "teh", "the", false)],
            "suggestions": []
        });
        let valid_str = serde_json::to_string_pretty(&raw_valid).unwrap();
        std::fs::write(&path, &valid_str).unwrap();
        let loaded = load_from_strict(&path).expect("valid dictionary should load");
        assert_eq!(loaded.entries.len(), 1);
        assert!(loaded.next_id >= 8);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), valid_str);

        // Corrupt JSON errors without quarantining or mutating disk.
        std::fs::write(&path, "{corrupt dict").unwrap();
        assert!(load_from_strict(&path).is_err());
        assert!(path.exists());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{corrupt dict");
        let quarantined: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().contains(".corrupt."))
            .collect();
        assert!(quarantined.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn add_entry_and_update_entry_enforce_max_entries_and_reject_noop() {
        let mut store = DictionaryStore::default();

        // Reject empty replacement, NUL/control characters, overlong terms, and no-op rules.
        assert!(store.add_entry("teh", "   ", false, DictSource::Manual).is_err());
        assert!(store.add_entry("teh\0", "the", false, DictSource::Manual).is_err());
        assert!(store.add_entry("teh\n", "the", false, DictSource::Manual).is_err());
        assert!(store.add_entry("teh", "the\t", false, DictSource::Manual).is_err());
        assert!(store
            .add_entry(&"é".repeat(MAX_DICT_TERM_LEN + 1), "ok", false, DictSource::Manual)
            .is_err());
        assert!(store
            .add_entry("wispr", "wispr", false, DictSource::Manual)
            .is_err());
        assert!(store
            .add_entry("  wispr ", "wispr", true, DictSource::Manual)
            .is_err());

        // Case-only normalization and vocabulary hints remain allowed.
        let id_gh = store
            .add_entry("github", "GitHub", false, DictSource::Manual)
            .unwrap();
        store.toggle_star(id_gh);
        store.record_hits(&[id_gh, id_gh]);
        let id_hint = store
            .add_entry("", "GraphQL", false, DictSource::Manual)
            .unwrap();
        assert!(id_hint > id_gh);

        // Fill up to MAX_DICT_ENTRIES.
        while store.entries.len() < MAX_DICT_ENTRIES {
            let n = store.entries.len();
            store
                .add_entry(&format!("w{n}"), &format!("r{n}"), false, DictSource::Manual)
                .unwrap();
        }
        assert_eq!(store.entries.len(), MAX_DICT_ENTRIES);

        // Adding another entry fails at MAX_DICT_ENTRIES.
        let cap_err = store
            .add_entry("overflow", "Overflow", false, DictSource::Manual)
            .unwrap_err();
        assert!(cap_err.contains(&MAX_DICT_ENTRIES.to_string()));

        // In-place update still succeeds at MAX_DICT_ENTRIES and preserves metadata.
        store
            .update_entry(id_gh, "git hub", "GitHub", true)
            .expect("update_entry should work at capacity");
        let updated = store.entries.iter().find(|e| e.id == id_gh).unwrap();
        assert_eq!(updated.wrong, "git hub");
        assert_eq!(updated.right, "GitHub");
        assert!(updated.case_sensitive);
        assert!(updated.starred);
        assert_eq!(updated.hits, 2);
        assert_eq!(updated.source, DictSource::Manual);

        // update_entry rejects missing ID, no-op, control chars, and duplicate conflicts.
        assert!(store.update_entry(999_999, "a", "b", false).is_err());
        assert!(store.update_entry(id_gh, "same", "same", false).is_err());
        assert!(store.update_entry(id_gh, "bad\n", "ok", false).is_err());
        assert!(store.update_entry(id_gh, "", "GraphQL", false).is_err());
    }

    #[test]
    fn accept_suggestion_returns_result_and_preserves_suggestion_on_error() {
        let mut store = DictionaryStore::default();
        assert!(store.accept_suggestion(42).is_err());

        // Duplicate conflict preserves the suggestion.
        store
            .add_entry("teh", "the", false, DictSource::Manual)
            .unwrap();
        store.record_suggestion("teh", "the!", "Notepad", 100);
        let dup_sugg_id = store.suggestions[0].id;
        assert!(store.accept_suggestion(dup_sugg_id).is_err());
        assert_eq!(store.suggestions.len(), 1);
        assert_eq!(store.suggestions[0].id, dup_sugg_id);

        // Capacity error preserves the suggestion.
        let mut full = DictionaryStore::default();
        full.record_suggestion("wisper", "Wispr", "Cursor", 100);
        let full_sugg_id = full.suggestions[0].id;
        for i in 0..MAX_DICT_ENTRIES {
            full.add_entry(&format!("w{i}"), &format!("r{i}"), false, DictSource::Manual)
                .unwrap();
        }
        assert!(full.accept_suggestion(full_sugg_id).is_err());
        assert_eq!(full.suggestions.len(), 1);
        assert_eq!(full.suggestions[0].id, full_sugg_id);

        // Happy path accepts and cleans matching dismissed pair if present.
        let mut ok_store = DictionaryStore::default();
        ok_store.record_suggestion("draftrr", "Draftr", "Code", 100);
        let s = ok_store.suggestions[0].clone();
        ok_store.dismissed_suggestions.push(("draftrr".into(), "draftr".into()));
        let entry_id = ok_store.accept_suggestion(s.id).expect("should accept");
        assert!(ok_store.suggestions.is_empty());
        assert!(ok_store.dismissed_suggestions.is_empty());
        assert!(ok_store.entries.iter().any(|e| e.id == entry_id && e.source == DictSource::AutoLearned));
    }

    #[test]
    fn dismissed_suggestions_persist_cap_500_and_block_resurrection() {
        let mut store = DictionaryStore::default();
        store.record_suggestion("kuber netes", "Kubernetes", "VS Code", 100);
        let sug_id = store.suggestions[0].id;
        let saved_sug = store.suggestions[0].clone();
        assert!(store.dismiss_suggestion(sug_id));
        assert!(store.suggestions.is_empty());
        assert_eq!(
            store.dismissed_suggestions,
            vec![("kuber netes".to_string(), "kubernetes".to_string())]
        );

        // Case/whitespace variations are blocked from resurrecting.
        store.record_suggestion("  Kuber   Netes ", "KUBERNETES", "Slack", 200);
        assert!(store.suggestions.is_empty());

        // Serialization preserves dismissed_suggestions.
        let json = serde_json::to_string(&store).unwrap();
        let mut roundtrip: DictionaryStore = serde_json::from_str(&json).unwrap();
        roundtrip.record_suggestion("KUBER NETES", "Kubernetes", "Slack", 300);
        assert!(roundtrip.suggestions.is_empty());

        // restore_dismissed_suggestion removes from dismissed_suggestions and re-inserts cleanly.
        roundtrip.restore_dismissed_suggestion(saved_sug.clone());
        assert!(roundtrip.dismissed_suggestions.is_empty());
        assert_eq!(roundtrip.suggestions.len(), 1);
        // Calling restore again avoids duplicating the pending suggestion.
        roundtrip.restore_dismissed_suggestion(saved_sug);
        assert_eq!(roundtrip.suggestions.len(), 1);

        // FIFO cap at MAX_DISMISSED_SUGGESTIONS (500).
        let mut cap_store = DictionaryStore::default();
        for i in 0..(MAX_DISMISSED_SUGGESTIONS + 5) {
            cap_store.record_suggestion(&format!("wrong{i}"), &format!("right{i}"), "App", i as u64);
            let id = cap_store.suggestions.last().unwrap().id;
            assert!(cap_store.dismiss_suggestion(id));
        }
        assert_eq!(cap_store.dismissed_suggestions.len(), MAX_DISMISSED_SUGGESTIONS);
        // Oldest 5 were evicted so wrong0->right0 can be recorded again; newest 500 stay blocked.
        cap_store.record_suggestion("wrong0", "right0", "App", 999);
        assert_eq!(cap_store.suggestions.len(), 1);
        cap_store.record_suggestion(
            &format!("wrong{}", MAX_DISMISSED_SUGGESTIONS + 4),
            &format!("right{}", MAX_DISMISSED_SUGGESTIONS + 4),
            "App",
            999,
        );
        assert_eq!(cap_store.suggestions.len(), 1);
    }

    #[test]
    fn is_candidate_pair_valid_uses_unicode_lowercase() {
        let existing = vec![entry(1, "", "Café", false)];
        assert!(
            !is_candidate_pair_valid("CAFÉ", "café", &existing),
            "Unicode case-folding should recognize Café == café"
        );
        assert!(
            is_candidate_pair_valid("Cafe", "Café", &existing),
            "accent correction Cafe -> Café remains valid"
        );
    }

    #[test]
    fn migrate_from_vocab_csv_is_strictly_one_time_when_flag_true() {
        let mut store = DictionaryStore::default();
        assert_eq!(migrate_from_vocab_csv(&mut store, "Parakeet, Ollama"), 2);
        assert!(store.migrated_vocab);
        let ollama_id = store
            .entries
            .iter()
            .find(|e| e.right == "Ollama")
            .unwrap()
            .id;
        assert!(store.remove_entry(ollama_id));

        // Even with non-empty vocab, migration must not run again once migrated_vocab == true.
        assert_eq!(
            migrate_from_vocab_csv(&mut store, "Parakeet, Ollama, BrandNewTerm"),
            0
        );
        assert_eq!(store.entries.len(), 1);
        assert_eq!(store.entries[0].right, "Parakeet");

        // Migration enforces MAX_DICT_ENTRIES (2_000) uniformly.
        let mut near_cap = DictionaryStore::default();
        for i in 0..(MAX_DICT_ENTRIES - 1) {
            near_cap
                .add_entry("", &format!("Term{i}"), false, DictSource::Manual)
                .unwrap();
        }
        assert_eq!(migrate_from_vocab_csv(&mut near_cap, "OneMore, OverflowOne, OverflowTwo"), 1);
        assert_eq!(near_cap.entries.len(), MAX_DICT_ENTRIES);
        assert!(near_cap.migrated_vocab);
        assert!(near_cap.entries.iter().any(|e| e.right == "OneMore"));
        assert!(!near_cap.entries.iter().any(|e| e.right == "OverflowOne"));
    }

    #[test]
    fn to_vocab_csv_clamped_skips_comma_and_semicolon_entries() {
        let mut store = DictionaryStore::default();
        store.add_entry("", "Alpha", false, DictSource::Manual).unwrap();
        store
            .add_entry("acme", "Acme, Inc.", false, DictSource::Manual)
            .unwrap();
        store
            .add_entry("semi", "Foo; Bar", false, DictSource::Manual)
            .unwrap();
        store.add_entry("", "Beta", false, DictSource::Manual).unwrap();

        assert_eq!(store.to_vocab_csv_clamped(1000), "Alpha, Beta");
    }
}
