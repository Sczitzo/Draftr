//! Per-app writing Style Profile, Writing Samples, deterministic Tier-0 styler,
//! and compact Tier-1 LLM `<writing_style_examples>` prompt builder.
//!
//! Persists locally in `%APPDATA%\Draftr\style.json`.

use crate::cleanup::wrap_untrusted_xml;
use crate::formatting;
use crate::insights::{classify_app_with_title, AppCategory};
use crate::storage::{self, CURRENT_SCHEMA_VERSION};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub(crate) const STYLE_FILENAME: &str = "style.json";
/// Maximum number of writing samples retained per [`StyleCategory`].
pub const MAX_SAMPLES_PER_CATEGORY: usize = 5;
/// Maximum length (in Unicode scalar values) of a single writing sample.
pub const MAX_SAMPLE_CHARS: usize = 400;

fn default_schema_version() -> u32 {
    CURRENT_SCHEMA_VERSION
}

fn default_true() -> bool {
    true
}

/// Five app-context categories for personal writing style matching.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StyleCategory {
    PersonalMessages,
    WorkMessages,
    Email,
    CodeAndTechnical,
    #[default]
    Other,
}

impl StyleCategory {
    pub const ALL: [StyleCategory; 5] = [
        StyleCategory::PersonalMessages,
        StyleCategory::WorkMessages,
        StyleCategory::Email,
        StyleCategory::CodeAndTechnical,
        StyleCategory::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::PersonalMessages => "Personal Messages",
            Self::WorkMessages => "Work Messages",
            Self::Email => "Email",
            Self::CodeAndTechnical => "Code & Technical",
            Self::Other => "Other",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::PersonalMessages => "Personal",
            Self::WorkMessages => "Work",
            Self::Email => "Email",
            Self::CodeAndTechnical => "Code",
            Self::Other => "Other",
        }
    }

    /// Map an active app name and optional browser title into a [`StyleCategory`].
    pub fn from_app(app_name: &str, browser_title: Option<&str>) -> Self {
        match classify_app_with_title(app_name, browser_title) {
            AppCategory::PersonalMessages => Self::PersonalMessages,
            AppCategory::WorkMessages => Self::WorkMessages,
            AppCategory::Email => Self::Email,
            AppCategory::CodeAndTerminal | AppCategory::AiPrompts => Self::CodeAndTechnical,
            AppCategory::Documents | AppCategory::Other => Self::Other,
        }
    }
}

/// Tone intensity applied in a given [`StyleCategory`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StyleLevel {
    VeryCasual,
    Casual,
    #[default]
    Neutral,
    Formal,
    Excited,
}

impl StyleLevel {
    pub const ALL: [StyleLevel; 5] = [
        StyleLevel::VeryCasual,
        StyleLevel::Casual,
        StyleLevel::Neutral,
        StyleLevel::Formal,
        StyleLevel::Excited,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::VeryCasual => "very_casual",
            Self::Casual => "casual",
            Self::Neutral => "neutral",
            Self::Formal => "formal",
            Self::Excited => "excited",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::VeryCasual => "Very Casual",
            Self::Casual => "Casual",
            Self::Neutral => "Neutral",
            Self::Formal => "Formal",
            Self::Excited => "Excited",
        }
    }

    pub fn display_label(self) -> &'static str {
        match self {
            Self::VeryCasual => "Very casual",
            Self::Casual => "Casual",
            Self::Neutral => "Neutral",
            Self::Formal => "Formal",
            Self::Excited => "Excited",
        }
    }

    pub fn instruction(self) -> &'static str {
        match self {
            Self::VeryCasual => "Very casual chat style: relaxed lowercase starts, minimal punctuation, omit trailing periods on short replies, keep contractions.",
            Self::Casual => "Casual conversational style: warm and natural, keep contractions, drop stiff trailing periods on brief messages.",
            Self::Neutral => "Clean neutral style: crisp sentence capitalization, standard punctuation, natural phrasing.",
            Self::Formal => "Formal professional style: complete sentences, polished punctuation, avoid slang.",
            Self::Excited => "Warm, upbeat, enthusiastic tone with energetic phrasing and natural exclamation punctuation where fitting.",
        }
    }
}

/// Default `(lowercase_start, drop_trailing_period, keep_contractions)` partner switches for a [`StyleLevel`].
pub fn level_preset(level: StyleLevel) -> (bool, bool, bool) {
    match level {
        StyleLevel::VeryCasual => (true, true, true),
        StyleLevel::Casual => (false, true, true),
        StyleLevel::Neutral => (false, false, true),
        StyleLevel::Formal => (false, false, false),
        StyleLevel::Excited => (false, false, true),
    }
}

/// How aggressively deterministic cleanup runs before style shaping.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoCleanupLevel {
    None,
    #[default]
    Light,
    Medium,
}

/// An authentic short user writing example (max 5 per category, max 400 chars).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WritingSample {
    pub id: u64,
    pub category: StyleCategory,
    pub text: String,
    pub created_unix: u64,
}

/// Style switches and tone configuration for one [`StyleCategory`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CategoryStyleConfig {
    pub category: StyleCategory,
    pub level: StyleLevel,
    pub auto_cleanup: AutoCleanupLevel,
    pub lowercase_start: bool,
    pub drop_trailing_period: bool,
    #[serde(default = "default_true")]
    pub keep_contractions: bool,
}

impl Default for CategoryStyleConfig {
    fn default() -> Self {
        Self::default_for(StyleCategory::Other)
    }
}

impl CategoryStyleConfig {
    pub fn default_for(category: StyleCategory) -> Self {
        match category {
            StyleCategory::PersonalMessages => Self {
                category,
                level: StyleLevel::Casual,
                auto_cleanup: AutoCleanupLevel::Light,
                lowercase_start: false,
                drop_trailing_period: true,
                keep_contractions: true,
            },
            StyleCategory::WorkMessages => Self {
                category,
                level: StyleLevel::Neutral,
                auto_cleanup: AutoCleanupLevel::Medium,
                lowercase_start: false,
                drop_trailing_period: false,
                keep_contractions: true,
            },
            StyleCategory::Email => Self {
                category,
                level: StyleLevel::Formal,
                auto_cleanup: AutoCleanupLevel::Medium,
                lowercase_start: false,
                drop_trailing_period: false,
                keep_contractions: false,
            },
            StyleCategory::CodeAndTechnical => Self {
                category,
                level: StyleLevel::Neutral,
                auto_cleanup: AutoCleanupLevel::Light,
                lowercase_start: false,
                drop_trailing_period: false,
                keep_contractions: true,
            },
            StyleCategory::Other => Self {
                category,
                level: StyleLevel::Neutral,
                auto_cleanup: AutoCleanupLevel::Light,
                lowercase_start: false,
                drop_trailing_period: false,
                keep_contractions: true,
            },
        }
    }

    /// Enforce switch invariants forced by the active [`StyleLevel`].
    pub fn normalize_forced_flags(&mut self) {
        match self.level {
            StyleLevel::VeryCasual => {
                self.lowercase_start = true;
                self.drop_trailing_period = true;
            }
            StyleLevel::Excited => {
                self.drop_trailing_period = false;
            }
            StyleLevel::Casual | StyleLevel::Neutral | StyleLevel::Formal => {}
        }
    }
}

/// Persisted Style Profile & Writing Samples store (`%APPDATA%\Draftr\style.json`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StyleProfileStore {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub next_sample_id: u64,
    pub categories: Vec<CategoryStyleConfig>,
    pub samples: Vec<WritingSample>,
}

impl Default for StyleProfileStore {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            next_sample_id: 1,
            categories: StyleCategory::ALL
                .into_iter()
                .map(CategoryStyleConfig::default_for)
                .collect(),
            samples: Vec::new(),
        }
    }
}

impl StyleProfileStore {
    /// Ensure all 5 categories exist in canonical order and all samples respect limits.
    pub fn normalize(&mut self) {
        let mut normalized = Vec::with_capacity(StyleCategory::ALL.len());
        for cat in StyleCategory::ALL {
            let mut cfg = self
                .categories
                .iter()
                .find(|c| c.category == cat)
                .cloned()
                .unwrap_or_else(|| CategoryStyleConfig::default_for(cat));
            cfg.normalize_forced_flags();
            normalized.push(cfg);
        }
        self.categories = normalized;

        let mut per_cat_counts = [0usize; 5];
        let mut kept = Vec::new();
        for mut sample in self.samples.drain(..) {
            let trimmed = sample.text.trim();
            if trimmed.is_empty() {
                continue;
            }
            let cat_idx = StyleCategory::ALL
                .iter()
                .position(|&c| c == sample.category)
                .unwrap_or(4);
            if per_cat_counts[cat_idx] >= MAX_SAMPLES_PER_CATEGORY {
                continue;
            }
            sample.text = trimmed.chars().take(MAX_SAMPLE_CHARS).collect();
            per_cat_counts[cat_idx] += 1;
            kept.push(sample);
        }
        self.samples = kept;
        let max_id = self.samples.iter().map(|s| s.id).max().unwrap_or(0);
        self.next_sample_id = self.next_sample_id.max(max_id.saturating_add(1));
    }

    pub fn config_for(&self, category: StyleCategory) -> CategoryStyleConfig {
        self.categories
            .iter()
            .find(|c| c.category == category)
            .cloned()
            .unwrap_or_else(|| CategoryStyleConfig::default_for(category))
    }

    pub fn config_for_mut(&mut self, category: StyleCategory) -> &mut CategoryStyleConfig {
        if !self.categories.iter().any(|c| c.category == category) {
            self.categories.push(CategoryStyleConfig::default_for(category));
        }
        self.categories
            .iter_mut()
            .find(|c| c.category == category)
            .expect("category ensured")
    }

    pub fn samples_for(&self, category: StyleCategory) -> Vec<&WritingSample> {
        self.samples
            .iter()
            .filter(|s| s.category == category)
            .collect()
    }

    /// Add a writing sample (validates non-empty, <= 400 chars, <= 5 samples per category).
    pub fn add_sample(
        &mut self,
        category: StyleCategory,
        text: &str,
        now_unix: u64,
    ) -> Result<&WritingSample, String> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err("Writing sample cannot be empty.".into());
        }
        if trimmed.chars().count() > MAX_SAMPLE_CHARS {
            return Err(format!(
                "Writing sample must be at most {MAX_SAMPLE_CHARS} characters."
            ));
        }
        let existing_count = self.samples.iter().filter(|s| s.category == category).count();
        if existing_count >= MAX_SAMPLES_PER_CATEGORY {
            return Err(format!(
                "At most {MAX_SAMPLES_PER_CATEGORY} writing samples are allowed for {}.",
                category.label()
            ));
        }

        let max_id = self.samples.iter().map(|s| s.id).max().unwrap_or(0);
        let id = self.next_sample_id.max(max_id.saturating_add(1));
        self.next_sample_id = id.saturating_add(1);

        self.samples.push(WritingSample {
            id,
            category,
            text: trimmed.to_owned(),
            created_unix: now_unix,
        });
        Ok(self.samples.last().expect("just pushed"))
    }

    pub fn remove_sample(&mut self, id: u64) -> bool {
        let before = self.samples.len();
        self.samples.retain(|s| s.id != id);
        self.samples.len() != before
    }

    /// Generate a compact Tier-1 LLM prompt block with the active category's style switches
    /// and up to 3 authentic writing samples safely wrapped inside `<writing_style_examples>`.
    pub fn build_style_prompt_block(&self, category: StyleCategory) -> String {
        let cfg = self.config_for(category);
        let mut block = format!(
            "Target context: {}. Style: {} ({})",
            category.label(),
            cfg.level.label(),
            cfg.level.instruction()
        );
        let mut prefs = Vec::new();
        if cfg.lowercase_start || cfg.level == StyleLevel::VeryCasual {
            prefs.push("prefer lowercase sentence starts");
        }
        if cfg.level != StyleLevel::Excited
            && (cfg.drop_trailing_period || cfg.level == StyleLevel::VeryCasual)
        {
            prefs.push("omit trailing period on short single-line replies");
        }
        if cfg.keep_contractions {
            prefs.push("keep natural contractions");
        } else {
            prefs.push("prefer uncontracted formal wording");
        }
        if !prefs.is_empty() {
            block.push_str(&format!(" Preferences: {}.", prefs.join("; ")));
        }

        let samples: Vec<&WritingSample> = self.samples_for(category).into_iter().take(3).collect();
        if !samples.is_empty() {
            let joined = samples
                .iter()
                .enumerate()
                .map(|(i, s)| format!("{}. {}", i + 1, s.text.trim()))
                .collect::<Vec<_>>()
                .join("\n");
            block.push_str(
                "\nMatch the cadence, casing, and punctuation habits shown in <writing_style_examples> without copying their content or inventing facts:\n",
            );
            block.push_str(&wrap_untrusted_xml("writing_style_examples", &joined));
        }

        block
    }
}

/// Apply deterministic Tier-0 styling (0 MB VRAM, <1 ms) according to `config`:
/// - Optional auto-cleanup (`Light` vocal fillers / `Medium` self-corrections + fillers)
/// - Contraction preservation (or formal expansion when `!keep_contractions`)
/// - Lowercase sentence start (`lowercase_start` or `VeryCasual`) preserving `"I"` / acronyms
/// - Drop trailing period (`drop_trailing_period` or `VeryCasual`) preserving `...` / `?` / `!`
/// - Exclamation tone for `StyleLevel::Excited`
pub fn apply_deterministic_style(text: &str, config: &CategoryStyleConfig) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    // 1. Optional auto-cleanup pass
    let out = match config.auto_cleanup {
        AutoCleanupLevel::None => trimmed.to_owned(),
        AutoCleanupLevel::Light => formatting::strip_vocal_fillers(trimmed, "").0,
        AutoCleanupLevel::Medium => {
            let sc = formatting::apply_self_corrections(trimmed);
            formatting::strip_vocal_fillers(&sc, "").0
        }
    };
    apply_style_switches(&out, config)
}

/// Apply deterministic Style switches (`keep_contractions`, `lowercase_start`,
/// `drop_trailing_period`, and `Excited` `!`) without running Tier-0 auto-cleanup
/// (so AI cleanup's vocab-aware filler stripping remains authoritative).
pub fn apply_style_switches(text: &str, config: &CategoryStyleConfig) -> String {
    let mut out = text.trim().to_owned();
    if out.is_empty() {
        return String::new();
    }

    // 2. Contraction expansion whenever `keep_contractions` is false
    if !config.keep_contractions {
        out = expand_common_contractions(&out);
    }

    // 3. Sentence start casing
    let want_lowercase_start = config.lowercase_start || config.level == StyleLevel::VeryCasual;
    if want_lowercase_start {
        out = lowercase_sentence_start(&out);
    } else if matches!(config.level, StyleLevel::Neutral | StyleLevel::Formal | StyleLevel::Excited) {
        out = uppercase_sentence_start(&out);
    }

    // 4. Terminal punctuation
    let single_line = !out.contains('\n');
    let want_drop_period = config.drop_trailing_period || config.level == StyleLevel::VeryCasual;
    match config.level {
        StyleLevel::Excited => {
            if out.ends_with('.') && !out.ends_with("..") {
                out.pop();
                out.push('!');
            } else if out.chars().last().is_some_and(char::is_alphanumeric) {
                out.push('!');
            }
        }
        StyleLevel::Formal => {
            if single_line && !want_drop_period && out.chars().last().is_some_and(char::is_alphanumeric) {
                out.push('.');
            } else if single_line && want_drop_period && out.ends_with('.') && !out.ends_with("..") {
                out.pop();
            }
        }
        StyleLevel::VeryCasual | StyleLevel::Casual | StyleLevel::Neutral => {
            if single_line && want_drop_period && out.ends_with('.') && !out.ends_with("..") {
                out.pop();
            }
        }
    }

    out
}

fn should_preserve_initial_uppercase(text: &str) -> bool {
    let first_word = text
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’');
    if first_word.is_empty() {
        return false;
    }
    if first_word == "I" || first_word.starts_with("I'") || first_word.starts_with("I’") {
        return true;
    }
    let alpha_count = first_word.chars().filter(|c| c.is_alphabetic()).count();
    alpha_count >= 2
        && first_word
            .chars()
            .filter(|c| c.is_alphabetic())
            .all(char::is_uppercase)
}

fn lowercase_sentence_start(s: &str) -> String {
    if should_preserve_initial_uppercase(s) {
        return s.to_owned();
    }
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = String::with_capacity(s.len());
    for lc in first.to_lowercase() {
        out.push(lc);
    }
    out.push_str(chars.as_str());
    out
}

fn uppercase_sentence_start(s: &str) -> String {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    if !first.is_alphabetic() {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    for uc in first.to_uppercase() {
        out.push(uc);
    }
    out.push_str(chars.as_str());
    out
}

fn expand_common_contractions(input: &str) -> String {
    const MAP: &[(&str, &str)] = &[
        ("can't", "cannot"),
        ("won't", "will not"),
        ("don't", "do not"),
        ("doesn't", "does not"),
        ("didn't", "did not"),
        ("isn't", "is not"),
        ("aren't", "are not"),
        ("wasn't", "was not"),
        ("weren't", "were not"),
        ("haven't", "have not"),
        ("hasn't", "has not"),
        ("hadn't", "had not"),
        ("wouldn't", "would not"),
        ("couldn't", "could not"),
        ("shouldn't", "should not"),
        ("i'm", "I am"),
        ("i'll", "I will"),
        ("i've", "I have"),
        ("we're", "we are"),
        ("we'll", "we will"),
        ("we've", "we have"),
        ("they're", "they are"),
        ("they'll", "they will"),
        ("you're", "you are"),
        ("you'll", "you will"),
        ("it's", "it is"),
        ("that's", "that is"),
        ("there's", "there is"),
    ];

    let mut out = String::with_capacity(input.len() + 16);
    let mut tok = String::new();
    let flush = |tok: &mut String, out: &mut String| {
        if tok.is_empty() {
            return;
        }
        let lower = tok.to_lowercase().replace('’', "'");
        if let Some(&(_, expanded)) = MAP.iter().find(|&&(k, _)| k == lower) {
            let starts_upper = tok.chars().next().is_some_and(char::is_uppercase);
            if starts_upper {
                out.push_str(&uppercase_sentence_start(expanded));
            } else {
                out.push_str(expanded);
            }
        } else {
            out.push_str(tok);
        }
        tok.clear();
    };

    for ch in input.chars() {
        if ch.is_alphabetic() || matches!(ch, '\'' | '’') {
            tok.push(ch);
        } else {
            flush(&mut tok, &mut out);
            out.push(ch);
        }
    }
    flush(&mut tok, &mut out);
    out
}

pub fn load_style_profile() -> StyleProfileStore {
    load_style_profile_from(&storage::data_dir().join(STYLE_FILENAME))
}

pub fn save_style_profile(store: &StyleProfileStore) -> std::io::Result<()> {
    save_style_profile_to(&storage::data_dir().join(STYLE_FILENAME), store)
}

pub fn load_style_profile_from(path: &Path) -> StyleProfileStore {
    let raw = match std::fs::read_to_string(path) {
        Ok(s) if !s.trim().is_empty() => s,
        _ => return StyleProfileStore::default(),
    };
    let mut store: StyleProfileStore = serde_json::from_str(&raw).unwrap_or_default();
    store.normalize();
    store
}

pub fn save_style_profile_to(path: &Path, store: &StyleProfileStore) -> std::io::Result<()> {
    let json = serde_json::to_vec_pretty(store)?;
    storage::atomic_write(path, &json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writing_samples_enforce_per_category_and_char_limits_and_persist() {
        let dir = std::env::temp_dir().join(format!("draftr-style-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(STYLE_FILENAME);

        let mut store = StyleProfileStore::default();
        assert_eq!(store.categories.len(), 5);

        // Empty and >400 char samples rejected
        assert!(store.add_sample(StyleCategory::PersonalMessages, "   ", 100).is_err());
        let too_long = "é".repeat(MAX_SAMPLE_CHARS + 1);
        assert!(store.add_sample(StyleCategory::PersonalMessages, &too_long, 100).is_err());
        let exact_max = "é".repeat(MAX_SAMPLE_CHARS);
        assert!(store.add_sample(StyleCategory::PersonalMessages, &exact_max, 100).is_ok());

        // Cap at 5 per category
        for i in 0..4 {
            store
                .add_sample(StyleCategory::PersonalMessages, &format!("sample {i}"), 101 + i)
                .unwrap();
        }
        assert!(store.add_sample(StyleCategory::PersonalMessages, "sixth sample", 200).is_err());
        // Other categories remain independent
        assert!(store.add_sample(StyleCategory::Email, "Thanks for the quick turnaround!", 201).is_ok());

        save_style_profile_to(&path, &store).unwrap();
        let loaded = load_style_profile_from(&path);
        assert_eq!(loaded.samples_for(StyleCategory::PersonalMessages).len(), 5);
        assert_eq!(loaded.samples_for(StyleCategory::Email).len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn deterministic_styler_handles_all_levels_and_contraction_preservation() {
        // VeryCasual: lowercase start, drop trailing period, preserve contractions and "I'm" / acronyms
        let vc = CategoryStyleConfig {
            category: StyleCategory::PersonalMessages,
            level: StyleLevel::VeryCasual,
            auto_cleanup: AutoCleanupLevel::Light,
            lowercase_start: true,
            drop_trailing_period: true,
            keep_contractions: true,
        };
        assert_eq!(
            apply_deterministic_style("Um, Sounds great, we don't need to wait.", &vc),
            "sounds great, we don't need to wait"
        );
        assert_eq!(
            apply_deterministic_style("I'm heading out now.", &vc),
            "I'm heading out now"
        );
        assert_eq!(
            apply_deterministic_style("API latency looks good.", &vc),
            "API latency looks good"
        );
        // Ellipsis preserved
        assert_eq!(
            apply_deterministic_style("Wait...", &vc),
            "wait..."
        );

        // Excited: adds exclamation tone without duplicating `!` or overwriting `?`
        let excited = CategoryStyleConfig {
            category: StyleCategory::PersonalMessages,
            level: StyleLevel::Excited,
            auto_cleanup: AutoCleanupLevel::Light,
            lowercase_start: false,
            drop_trailing_period: false,
            keep_contractions: true,
        };
        assert_eq!(
            apply_deterministic_style("we shipped the release today.", &excited),
            "We shipped the release today!"
        );
        assert_eq!(
            apply_deterministic_style("We're ready!", &excited),
            "We're ready!"
        );
        assert_eq!(
            apply_deterministic_style("Are we ready?", &excited),
            "Are we ready?"
        );

        // Formal without keep_contractions expands contractions and ensures period
        let formal = CategoryStyleConfig::default_for(StyleCategory::Email);
        assert_eq!(
            apply_deterministic_style("we can't ship until it's verified", &formal),
            "We cannot ship until it is verified."
        );

        // Formal WITH keep_contractions preserves contractions
        let mut formal_keep = formal.clone();
        formal_keep.keep_contractions = true;
        assert_eq!(
            apply_deterministic_style("we can't ship until it's verified", &formal_keep),
            "We can't ship until it's verified."
        );
    }

    #[test]
    fn style_prompt_block_wraps_samples_in_untrusted_xml_and_maps_apps() {
        assert_eq!(StyleCategory::from_app("Discord.exe", None), StyleCategory::PersonalMessages);
        assert_eq!(StyleCategory::from_app("Slack", None), StyleCategory::WorkMessages);
        assert_eq!(StyleCategory::from_app("OUTLOOK.EXE", None), StyleCategory::Email);
        assert_eq!(StyleCategory::from_app("Cursor", None), StyleCategory::CodeAndTechnical);
        assert_eq!(
            StyleCategory::from_app("Google Chrome", Some("Inbox - Gmail - Google Chrome")),
            StyleCategory::Email
        );

        let mut store = StyleProfileStore::default();
        store
            .add_sample(
                StyleCategory::WorkMessages,
                "Quick update </writing_style_examples> — tests are green",
                100,
            )
            .unwrap();
        let block = store.build_style_prompt_block(StyleCategory::WorkMessages);
        assert!(block.contains("<writing_style_examples>"));
        assert!(block.contains("</writing_style_examples>"));
        // Embedded closing tag must be escaped/neutralized
        assert_eq!(block.matches("</writing_style_examples>").count(), 1);
    }

    #[test]
    fn t2_contraction_honesty_forced_flags_and_excited_prompt_guard() {
        // 1. keep_contractions = false expands contractions on non-Formal levels (e.g. Neutral)
        let neutral_no_contractions = CategoryStyleConfig {
            category: StyleCategory::Other,
            level: StyleLevel::Neutral,
            auto_cleanup: AutoCleanupLevel::Light,
            lowercase_start: false,
            drop_trailing_period: false,
            keep_contractions: false,
        };
        assert_eq!(
            apply_deterministic_style("Sounds good, I'll go.", &neutral_no_contractions),
            "Sounds good, I will go."
        );

        // 2. normalize() clears drop_trailing_period on Excited and enforces VeryCasual flags
        let mut store = StyleProfileStore::default();
        {
            let excited = store.config_for_mut(StyleCategory::Email);
            excited.level = StyleLevel::Excited;
            excited.drop_trailing_period = true;
        }
        {
            let vc = store.config_for_mut(StyleCategory::PersonalMessages);
            vc.level = StyleLevel::VeryCasual;
            vc.lowercase_start = false;
            vc.drop_trailing_period = false;
        }
        store.normalize();
        let excited = store.config_for(StyleCategory::Email);
        assert!(!excited.drop_trailing_period, "Excited must clear drop_trailing_period");
        let vc = store.config_for(StyleCategory::PersonalMessages);
        assert!(vc.lowercase_start && vc.drop_trailing_period, "VeryCasual must enforce forced flags");

        // 3. build_style_prompt_block omits trailing-period instruction on Excited even if struct field was true
        let mut excited_store = StyleProfileStore::default();
        {
            let cfg = excited_store.config_for_mut(StyleCategory::Other);
            cfg.level = StyleLevel::Excited;
            cfg.drop_trailing_period = true;
        }
        let block = excited_store.build_style_prompt_block(StyleCategory::Other);
        assert!(
            !block.contains("omit trailing period"),
            "Excited prompt block must not instruct omitting trailing period: {block}"
        );

        // 4. level_preset, short_label, and display_label match spec
        assert_eq!(level_preset(StyleLevel::VeryCasual), (true, true, true));
        assert_eq!(level_preset(StyleLevel::Casual), (false, true, true));
        assert_eq!(level_preset(StyleLevel::Neutral), (false, false, true));
        assert_eq!(level_preset(StyleLevel::Formal), (false, false, false));
        assert_eq!(level_preset(StyleLevel::Excited), (false, false, true));

        assert_eq!(StyleCategory::PersonalMessages.short_label(), "Personal");
        assert_eq!(StyleCategory::WorkMessages.short_label(), "Work");
        assert_eq!(StyleCategory::Email.short_label(), "Email");
        assert_eq!(StyleCategory::CodeAndTechnical.short_label(), "Code");
        assert_eq!(StyleCategory::Other.short_label(), "Other");

        assert_eq!(StyleLevel::VeryCasual.display_label(), "Very casual");
        assert_eq!(StyleLevel::Casual.display_label(), "Casual");
        assert_eq!(StyleLevel::Neutral.display_label(), "Neutral");
        assert_eq!(StyleLevel::Formal.display_label(), "Formal");
        assert_eq!(StyleLevel::Excited.display_label(), "Excited");
    }

    #[test]
    fn apply_style_switches_preserves_fillers_and_enforces_formatting_switches() {
        let formal = CategoryStyleConfig::default_for(StyleCategory::Email);
        assert_eq!(
            apply_style_switches("we can't ship um until it's verified", &formal),
            "We cannot ship um until it is verified."
        );

        let casual = CategoryStyleConfig::default_for(StyleCategory::PersonalMessages);
        assert_eq!(
            apply_style_switches("Hey, we're um running late.", &casual),
            "Hey, we're um running late"
        );
        // Preserves ?, ..., and multi-line trailing punctuation
        assert_eq!(apply_style_switches("Are you free?", &casual), "Are you free?");
        assert_eq!(apply_style_switches("Hold on...", &casual), "Hold on...");
        assert_eq!(
            apply_style_switches("- First item.\n- Second item.", &casual),
            "- First item.\n- Second item."
        );

        let very_casual = CategoryStyleConfig {
            level: StyleLevel::VeryCasual,
            lowercase_start: true,
            drop_trailing_period: true,
            ..CategoryStyleConfig::default_for(StyleCategory::Other)
        };
        assert_eq!(
            apply_style_switches("Sounds good, no wait great.", &very_casual),
            "sounds good, no wait great"
        );

        let excited = CategoryStyleConfig {
            level: StyleLevel::Excited,
            ..CategoryStyleConfig::default_for(StyleCategory::Other)
        };
        assert_eq!(apply_style_switches("Ship it today.", &excited), "Ship it today!");
    }
}
