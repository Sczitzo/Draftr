//! Pure-Rust local Insights analytics engine & PNG blueprint share-card renderer.
//!
//! Computes single-pass KPIs, typing time saved (vs. 40 WPM baseline), streaks,
//! 16-week (112-day) quantile activity heatmaps, per-category app usage, local
//! personal WPM percentile, and raw-vs-cleaned correction counts directly from
//! `HistoryEntry` and `MeetingNote` records with 0 MB VRAM and zero network calls.

use crate::dictionary::{AutoLearnSuggestion, DictSource, DictionaryEntry};
use crate::formatting;
use crate::meeting::MeetingNote;
use crate::snippets::Snippet;
use crate::storage::HistoryEntry;
use crate::voice_profile::{is_content_token, VoiceProfile};
use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Standard average typing baseline used to estimate time saved by voice dictation.
pub const TYPING_BASELINE_WPM: f64 = 40.0;
/// Number of calendar weeks in the Insights activity heatmap (`Sun..Sat` aligned).
pub const HEATMAP_WEEKS: usize = 16;
/// Maximum number of days displayed in the 16-week activity heatmap (`16 * 7`).
pub const HEATMAP_DAYS_16W: usize = HEATMAP_WEEKS * 7;
/// Number of calendar days included in the 30-day KPI mini histograms.
pub const SERIES_DAYS_30: usize = 30;

/// High-level application usage bucket for Insights breakdowns.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppCategory {
    AiPrompts,
    CodeAndTerminal,
    Email,
    WorkMessages,
    PersonalMessages,
    Documents,
    #[default]
    Other,
}

impl AppCategory {
    pub const ALL: [AppCategory; 7] = [
        AppCategory::AiPrompts,
        AppCategory::CodeAndTerminal,
        AppCategory::Email,
        AppCategory::WorkMessages,
        AppCategory::PersonalMessages,
        AppCategory::Documents,
        AppCategory::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::AiPrompts => "AI Prompts",
            Self::CodeAndTerminal => "Code & Terminal",
            Self::Email => "Email",
            Self::WorkMessages => "Work Messages",
            Self::PersonalMessages => "Personal Messages",
            Self::Documents => "Documents",
            Self::Other => "Other",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::AiPrompts => "AI Prompts",
            Self::CodeAndTerminal => "Code",
            Self::Email => "Email",
            Self::WorkMessages => "Work",
            Self::PersonalMessages => "Personal",
            Self::Documents => "Docs",
            Self::Other => "Other",
        }
    }
}

fn normalize_app_key(raw: &str) -> String {
    let lower = raw.replace('\u{200b}', "").trim().to_ascii_lowercase();
    lower
        .strip_suffix(".exe")
        .unwrap_or(&lower)
        .trim()
        .to_owned()
}

use crate::app_tone::ascii_tokens;

fn contains_word_phrase(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    let bytes = haystack.as_bytes();
    let mut offset = 0;
    while let Some(pos) = haystack[offset..].find(needle) {
        let start = offset + pos;
        let end = start + needle.len();
        let left_ok = start == 0 || !(bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_');
        let right_ok = end == bytes.len() || !(bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_');
        if left_ok && right_ok {
            return true;
        }
        offset = start + 1;
    }
    false
}

fn token_base_or_digits(token: &str, base: &str) -> bool {
    token
        .strip_prefix(base)
        .is_some_and(|rest| rest.is_empty() || rest.bytes().all(|b| b.is_ascii_digit()))
}

/// Deterministically classify an application name (or browser tab title) into an [`AppCategory`].
pub fn classify_app(app_name: &str) -> AppCategory {
    let norm = normalize_app_key(app_name);
    if norm.is_empty() {
        return AppCategory::Other;
    }

    // 1. AI Prompt & Assistant surfaces
    if contains_word_phrase(&norm, "claude")
        || contains_word_phrase(&norm, "chatgpt")
        || contains_word_phrase(&norm, "perplexity")
        || contains_word_phrase(&norm, "gemini")
        || contains_word_phrase(&norm, "copilot")
        || contains_word_phrase(&norm, "deepseek")
        || contains_word_phrase(&norm, "grok")
        || contains_word_phrase(&norm, "lm studio")
        || contains_word_phrase(&norm, "open webui")
        || contains_word_phrase(&norm, "prompt lab")
        || contains_word_phrase(&norm, "poe")
        || norm.contains("chat.openai")
        || norm.contains("claude.ai")
        || norm.contains("aistudio")
    {
        return AppCategory::AiPrompts;
    }

    // 2. Code editors, IDEs, and terminals
    const CODE_SUBSTR: &[&str] = &[
        "cursor",
        "antigravity",
        "windsurf",
        "terminal",
        "powershell",
        "pycharm",
        "webstorm",
        "rustrover",
        "clion",
        "goland",
        "datagrip",
        "sublime",
        "notepad++",
        "neovim",
        "visual studio",
        "github",
        "gitlab",
        "bitbucket",
        "stackoverflow",
        "stack overflow",
        "replit",
        "codepen",
        "codesandbox",
        "stackblitz",
    ];
    if CODE_SUBSTR.iter().any(|k| norm.contains(k))
        || norm == "wt"
        || ascii_tokens(&norm).any(|tok| {
            matches!(tok, "vscode" | "cmd" | "pwsh" | "zed" | "nvim" | "vim" | "xcode" | "wezterm" | "alacritty" | "kitty" | "warp")
                || token_base_or_digits(tok, "code")
                || token_base_or_digits(tok, "iterm")
                || token_base_or_digits(tok, "idea")
                || token_base_or_digits(tok, "rider")
        })
    {
        return AppCategory::CodeAndTerminal;
    }

    // 3. Email clients & webmail
    const EMAIL_SUBSTR: &[&str] = &[
        "outlook",
        "gmail",
        "thunderbird",
        "protonmail",
        "proton mail",
        "fastmail",
        "superhuman",
        "yahoo mail",
        "icloud mail",
        "mail.google.com",
        "mail.proton.me",
        "apple mail",
        "hey mail",
    ];
    if EMAIL_SUBSTR.iter().any(|k| norm.contains(k))
        || ascii_tokens(&norm).any(|tok| {
            matches!(tok, "olk" | "mail" | "sparkmail" | "mailspring" | "postbox" | "emclient")
                || tok.ends_with("mail")
        })
    {
        return AppCategory::Email;
    }

    // 4. Work messaging & collaboration chat
    const WORK_CHAT_SUBSTR: &[&str] = &[
        "slack",
        "microsoft teams",
        "teams.microsoft.com",
        "teams.live.com",
        "ms-teams",
        "google chat",
        "mattermost",
        "zulip",
        "webex",
        "zoom",
        "linear.app",
    ];
    if WORK_CHAT_SUBSTR.iter().any(|k| norm.contains(k))
        || ascii_tokens(&norm).any(|tok| {
            matches!(tok, "teams" | "msteams" | "jira" | "linear")
                || tok.ends_with("teams")
        })
    {
        return AppCategory::WorkMessages;
    }

    // 5. Personal messaging
    const PERSONAL_CHAT_SUBSTR: &[&str] = &[
        "discord",
        "whatsapp",
        "telegram",
        "facebook messenger",
        "messenger.com",
        "phone link",
        "imessage",
    ];
    if PERSONAL_CHAT_SUBSTR.iter().any(|k| norm.contains(k))
        || ascii_tokens(&norm).any(|tok| {
            matches!(tok, "signal" | "signaldesktop" | "messages" | "imessages" | "messenger" | "viber" | "sms")
        })
    {
        return AppCategory::PersonalMessages;
    }

    // 6. Documents, wikis & note-taking apps
    const DOC_SUBSTR: &[&str] = &[
        "google docs",
        "googledocs",
        "docs.google.com",
        "microsoft word",
        "notion",
        "obsidian",
        "confluence",
        "onenote",
        "libreoffice",
        "scrivener",
        "typora",
        "logseq",
        "roam",
        "coda",
        "scratchpad",
        "wordpad",
        "notepad",
        "craft docs",
    ];
    if DOC_SUBSTR.iter().any(|k| norm.contains(k))
        || ascii_tokens(&norm).any(|tok| matches!(tok, "word" | "winword" | "pages" | "bear" | "ulysses" | "writer"))
    {
        return AppCategory::Documents;
    }

    AppCategory::Other
}

/// Classify an application name with an optional transient browser window title,
/// walking browser title segments right-to-left so trailing web app names (e.g. `Gmail`)
/// win over page-title content (e.g. `Re: GitHub issue - Inbox - Gmail - Google Chrome`).
pub fn classify_app_with_title(app_name: &str, browser_title: Option<&str>) -> AppCategory {
    if crate::app_tone::is_browser_app(app_name) {
        if let Some(title) = browser_title {
            for seg in crate::app_tone::split_title_segments(title).into_iter().rev() {
                if crate::app_tone::is_browser_app(seg) {
                    continue;
                }
                let cat = classify_app(seg);
                if cat != AppCategory::Other {
                    return cat;
                }
            }
            let cat = classify_app(title);
            if cat != AppCategory::Other {
                return cat;
            }
        }
    }
    classify_app(app_name)
}

/// Honest local pace tier based on speaking words-per-minute.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WpmTier {
    #[default]
    Steady,
    Brisk,
    FlowState,
    RapidFire,
}

impl WpmTier {
    pub fn from_wpm(wpm: f64) -> Self {
        if wpm >= 170.0 {
            Self::RapidFire
        } else if wpm >= 135.0 {
            Self::FlowState
        } else if wpm >= 100.0 {
            Self::Brisk
        } else {
            Self::Steady
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Steady => "Steady",
            Self::Brisk => "Brisk",
            Self::FlowState => "Flow State",
            Self::RapidFire => "Rapid Fire",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Steady => "Clear, deliberate pacing under 100 WPM.",
            Self::Brisk => "Comfortable conversational speed (100-134 WPM).",
            Self::FlowState => "Fast, fluid dictation rhythm (135-169 WPM).",
            Self::RapidFire => "High-velocity voice capture (170+ WPM).",
        }
    }
}

/// Per-category word & WPM breakdown.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CategoryUsage {
    pub category: AppCategory,
    pub words: u64,
    pub dictations: u64,
    pub share_pct: f32,
    pub avg_wpm: f32,
}

/// Single day cell in the 16-week (112-day) GitHub-style activity heatmap.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeatmapCell {
    pub date: String,
    pub words: u64,
    pub dictations: u32,
    /// Quantile intensity bucket `0..=4` (0 = inactive, 1..=4 = active quartiles).
    pub level: u8,
}

/// Optional fix telemetry overrides supplied when callers have `HistoryEntry.fixes`
/// or `DictionaryEntry.hits` loaded from another module.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixesOverride {
    /// Optional per-entry `(corrections_and_fillers, dictionary_fixes)` aligned by entry index.
    pub per_entry: Vec<(u32, u32)>,
    /// Optional aggregate dictionary fix hits (used when per-entry dictionary counts are zero).
    pub total_dictionary_hits: u64,
}

/// Lightweight meeting summary stats fed into [`compute_insights`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MeetingStats {
    pub meeting_count: u64,
    pub meeting_minutes: f64,
}

impl MeetingStats {
    pub fn from_notes(notes: &[MeetingNote]) -> Self {
        let total_secs: u64 = notes.iter().map(|n| n.duration_secs).sum();
        Self {
            meeting_count: notes.len() as u64,
            meeting_minutes: total_secs as f64 / 60.0,
        }
    }

    pub fn from_notes_in_window(
        notes: &[MeetingNote],
        today_days: i64,
        window_days: Option<u32>,
    ) -> Self {
        let Some(days) = window_days.filter(|&d| d > 0) else {
            return Self::from_notes(notes);
        };
        let min_day = today_days - (i64::from(days) - 1);
        let mut count = 0u64;
        let mut total_secs = 0u64;
        for note in notes {
            let Some(st) = parse_local_stamp(&note.ts, 0) else {
                continue;
            };
            if st.days_since_epoch >= min_day && st.days_since_epoch <= today_days {
                count = count.saturating_add(1);
                total_secs = total_secs.saturating_add(note.duration_secs);
            }
        }
        Self {
            meeting_count: count,
            meeting_minutes: total_secs as f64 / 60.0,
        }
    }

    pub fn from_notes_now_in_window(
        notes: &[MeetingNote],
        now_when: &str,
        now_unix: u64,
        window_days: Option<u32>,
    ) -> Self {
        let today_days = parse_local_stamp(now_when, now_unix)
            .map(|s| s.days_since_epoch)
            .unwrap_or_else(|| (now_unix / 86_400) as i64);
        Self::from_notes_in_window(notes, today_days, window_days)
    }
}

/// Single calendar day point inside the 30-day KPI mini histograms.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DailyMetricPoint {
    pub date: String,
    pub words: u64,
    pub dictations: u32,
    pub avg_wpm: f32,
    pub time_saved_minutes: f64,
    pub snippet_uses: u32,
    pub avg_processing_secs: f32,
    pub clean_rate_pct: Option<f32>,
}

/// Period-over-period comparison deltas and window summaries for KPI badges.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PeriodDeltas {
    pub window_days: u32,
    pub words_pct: Option<f32>,
    pub wpm_delta: Option<f32>,
    pub wpm_baseline: Option<f32>,
    pub window_snippet_uses: u32,
    pub snippet_uses_30d: u32,
    pub snippet_uses_delta: i32,
    pub snippets_added_7d: u32,
    pub window_time_saved_hours: f64,
    pub time_saved_hours_30d: f64,
    pub time_saved_hours_delta: Option<f64>,
    pub avg_processing_secs: Option<f32>,
    pub processing_secs_delta: Option<f32>,
    pub clean_rate_pct: Option<f32>,
    pub clean_rate_delta_pct: Option<f32>,
    pub active_days_delta: i32,
}

/// Origin of a row in the unified Insights vocabulary table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VocabOrigin {
    #[default]
    Spoken,
    Dictionary,
    AutoLearned,
    VibeCode,
}

/// Unified vocabulary term row combining saved Dictionary entries and recurring spoken phrases.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VocabTermRow {
    pub term: String,
    pub category: Option<AppCategory>,
    pub frequency: u32,
    pub first_used: String,
    pub first_used_days: i64,
    pub origin: VocabOrigin,
}

/// High-signal candidate surfaced one at a time in the Overview Vocabulary Triage card.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VocabTriageCandidate {
    pub term: String,
    pub wrong: Option<String>,
    pub suggestion_id: Option<u64>,
    pub category: Option<AppCategory>,
    pub frequency: u32,
    pub first_used: String,
    pub is_correction: bool,
}

/// Cached disk footprint across Draftr's local speech, Local AI, and runtime directories.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelStorageSummary {
    pub speech_bytes: u64,
    pub local_ai_bytes: u64,
    pub runtime_bytes: u64,
    pub total_bytes: u64,
    pub active_speech_label: String,
    pub active_local_ai_label: Option<String>,
}

pub(crate) fn file_or_dir_size_bounded(root: &Path, max_depth: usize) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(root) else {
        return 0;
    };
    if meta.file_type().is_symlink() {
        return 0;
    }
    if meta.is_file() {
        return meta.len();
    }
    if !meta.is_dir() || max_depth == 0 {
        return 0;
    }
    let Ok(entries) = std::fs::read_dir(root) else {
        return 0;
    };
    let mut total: u64 = 0;
    for entry in entries.flatten() {
        total = total.saturating_add(file_or_dir_size_bounded(&entry.path(), max_depth - 1));
    }
    total
}

fn sum_unique_paths_bounded(paths: &[&Path], max_depth: usize) -> u64 {
    let mut seen: Vec<PathBuf> = Vec::with_capacity(paths.len());
    let mut total: u64 = 0;
    for &p in paths {
        if p.as_os_str().is_empty() {
            continue;
        }
        let canon = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        if seen.iter().any(|prev| *prev == canon || canon.starts_with(prev)) {
            continue;
        }
        seen.push(canon);
        total = total.saturating_add(file_or_dir_size_bounded(p, max_depth));
    }
    total
}

/// Pure, unit-testable local model storage breakdown over explicit directories/files.
pub fn measure_local_model_storage_in_dirs(
    speech_paths: &[&Path],
    local_ai_dirs: &[&Path],
    runtime_dirs: &[&Path],
    active_speech_label: String,
    active_local_ai_label: Option<String>,
) -> ModelStorageSummary {
    let speech_bytes = sum_unique_paths_bounded(speech_paths, 3);
    let local_ai_bytes = sum_unique_paths_bounded(local_ai_dirs, 3);
    let runtime_bytes = sum_unique_paths_bounded(runtime_dirs, 3);
    let total_bytes = speech_bytes
        .saturating_add(local_ai_bytes)
        .saturating_add(runtime_bytes);
    ModelStorageSummary {
        speech_bytes,
        local_ai_bytes,
        runtime_bytes,
        total_bytes,
        active_speech_label,
        active_local_ai_label,
    }
}

/// Optional extra inputs and category scoping for [`compute_insights_with_options`].
#[derive(Clone, Debug, Default)]
pub struct InsightsComputeOptions<'a> {
    pub category_filter: Option<AppCategory>,
    pub window_days: Option<u32>,
    pub dictionary: &'a [DictionaryEntry],
    pub snippets: &'a [Snippet],
    pub dismissed_vocab: &'a [String],
    pub known_vocab: &'a str,
    pub suggestions: &'a [AutoLearnSuggestion],
    pub model_storage: ModelStorageSummary,
    /// When `true`, populate [`InsightsSnapshot::vocabulary`] (used by MCP/CLI; skipped by the UI).
    pub include_vocabulary: bool,
}

/// Complete single-pass Insights analytics snapshot.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InsightsSnapshot {
    pub total_words: u64,
    pub total_dictations: u64,
    pub avg_wpm: f32,
    pub speaking_minutes: f64,
    pub time_saved_minutes: f64,
    pub wpm_tier: WpmTier,
    /// Honest local percentile (`0..=100`) comparing the user's recent 7-day pace
    /// against their own historical dictation sessions (`None` with < 2 sessions).
    pub personal_wpm_percentile: Option<u8>,
    pub current_streak_days: u32,
    pub longest_streak_days: u32,
    pub active_days_last_30: u32,
    pub active_days_in_window: u32,
    pub total_apps_used: u32,
    pub all_total_apps_used: u32,
    pub app_categories: Vec<CategoryUsage>,
    pub heatmap_16w: Vec<HeatmapCell>,
    pub words_corrected: u64,
    pub dictionary_fixes: u64,
    pub total_quality_fixes: u64,
    pub meeting_count: u64,
    pub meeting_minutes: f64,
    pub active_filter: Option<AppCategory>,
    pub active_window_days: Option<u32>,
    pub all_app_categories: Vec<CategoryUsage>,
    pub enabled_snippets_count: u32,
    pub model_storage: ModelStorageSummary,
    pub daily_30d: Vec<DailyMetricPoint>,
    pub window_series: Vec<DailyMetricPoint>,
    pub deltas: PeriodDeltas,
    pub vocabulary: Vec<VocabTermRow>,
    pub triage_candidates: Vec<VocabTriageCandidate>,
    pub triage_total_count: usize,
}

/// Parsed local calendar timestamp from `HistoryEntry.when` (`"YYYY-MM-DD HH:MM"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LocalStamp {
    pub days_since_epoch: i64,
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u8,
    pub minute: u8,
    /// `0 = Sunday .. 6 = Saturday`.
    pub weekday: u8,
}

pub(crate) fn is_leap_year(year: i32) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

pub(crate) fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// Howard Hinnant's civil-from-days algorithm: days since 1970-01-01.
pub(crate) fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year } as i64;
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m_adj = if month > 2 { month - 3 } else { month + 9 } as u64;
    let doy = (153 * m_adj + 2) / 5 + day as u64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

/// Inverse of [`days_from_civil`]: returns `(year, month, day)`.
pub(crate) fn civil_from_days(days_since_epoch: i64) -> (i32, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y as i32, m as u32, d as u32)
}

/// `0 = Sunday .. 6 = Saturday` (1970-01-01 was Thursday = 4).
pub(crate) fn weekday_from_days(days_since_epoch: i64) -> u8 {
    (days_since_epoch + 4).rem_euclid(7) as u8
}

pub(crate) fn format_civil_date(days_since_epoch: i64) -> String {
    let (y, m, d) = civil_from_days(days_since_epoch);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Returns the local calendar `"YYYY-MM-DD"` date for a history entry (matching Overview buckets).
pub fn entry_local_date(entry: &HistoryEntry) -> Option<String> {
    parse_local_stamp(&entry.when, entry.unix).map(|st| format_civil_date(st.days_since_epoch))
}

/// Parse `"YYYY-MM-DD HH:MM"` (or fall back to UTC date from `unix` when `when` is missing/malformed).
pub(crate) fn parse_local_stamp(when: &str, unix: u64) -> Option<LocalStamp> {
    if let Some((date, time)) = when.trim().split_once(' ') {
        let mut date_parts = date.split('-');
        let year = date_parts.next().and_then(|s| s.parse::<i32>().ok());
        let month = date_parts.next().and_then(|s| s.parse::<u32>().ok());
        let day = date_parts.next().and_then(|s| s.parse::<u32>().ok());
        let mut time_parts = time.split(':');
        let hour = time_parts.next().and_then(|s| s.parse::<u8>().ok());
        let minute = time_parts.next().and_then(|s| s.parse::<u8>().ok());

        if let (Some(y), Some(m), Some(d), Some(h), Some(min)) = (year, month, day, hour, minute) {
            if (1..=9999).contains(&y)
                && (1..=12).contains(&m)
                && d >= 1
                && d <= days_in_month(y, m)
                && h < 24
                && min < 60
            {
                let days = days_from_civil(y, m, d);
                return Some(LocalStamp {
                    days_since_epoch: days,
                    year: y,
                    month: m,
                    day: d,
                    hour: h,
                    minute: min,
                    weekday: weekday_from_days(days),
                });
            }
        }
    }

    if unix > 0 {
        let days = (unix / 86_400) as i64;
        let rem = unix % 86_400;
        let hour = (rem / 3_600) as u8;
        let minute = ((rem % 3_600) / 60) as u8;
        let (year, month, day) = civil_from_days(days);
        return Some(LocalStamp {
            days_since_epoch: days,
            year,
            month,
            day,
            hour,
            minute,
            weekday: weekday_from_days(days),
        });
    }

    None
}

/// Tokenize text into lowercase alphanumeric/apostrophe word tokens for diffing.
pub(crate) fn normalized_words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in text.chars() {
        if c.is_alphanumeric() || (matches!(c, '\'' | '’') && !cur.is_empty()) {
            let norm = if c == '’' { '\'' } else { c };
            for lc in norm.to_lowercase() {
                cur.push(lc);
            }
        } else if !cur.is_empty() {
            let trimmed = cur.trim_end_matches('\'');
            if !trimmed.is_empty() {
                out.push(trimmed.to_owned());
            }
            cur.clear();
        }
    }
    if !cur.is_empty() {
        let trimmed = cur.trim_end_matches('\'');
        if !trimmed.is_empty() {
            out.push(trimmed.to_owned());
        }
    }
    out
}

fn estimate_raw_clean_counts(raw: &str, cleaned: &str) -> (u32, u32) {
    if raw.trim().is_empty() || cleaned.trim().is_empty() || raw.trim() == cleaned.trim() {
        return (0, 0);
    }
    let raw_words = normalized_words(raw);
    let clean_words = normalized_words(cleaned);
    if raw_words.is_empty() {
        return (0, 0);
    }

    // Count vocal fillers present in raw that disappeared in cleaned.
    let mut raw_fillers = 0u32;
    let mut raw_non_fillers: HashMap<&str, i32> = HashMap::new();
    for w in &raw_words {
        if formatting::is_vocal_filler_word(w) {
            raw_fillers += 1;
        } else {
            *raw_non_fillers.entry(w.as_str()).or_insert(0) += 1;
        }
    }
    let mut clean_fillers = 0u32;
    let mut clean_non_fillers: HashMap<&str, i32> = HashMap::new();
    for w in &clean_words {
        if formatting::is_vocal_filler_word(w) {
            clean_fillers += 1;
        } else {
            *clean_non_fillers.entry(w.as_str()).or_insert(0) += 1;
        }
    }

    let fillers_removed = raw_fillers.saturating_sub(clean_fillers);

    // Count non-filler token additions/removals (symmetric delta approximates substitutions + edits).
    let mut removed_tokens = 0u32;
    let mut added_tokens = 0u32;
    for (w, &rc) in &raw_non_fillers {
        let cc = clean_non_fillers.get(w).copied().unwrap_or(0);
        if rc > cc {
            removed_tokens += (rc - cc) as u32;
        }
    }
    for (w, &cc) in &clean_non_fillers {
        let rc = raw_non_fillers.get(w).copied().unwrap_or(0);
        if cc > rc {
            added_tokens += (cc - rc) as u32;
        }
    }
    let word_edits = removed_tokens.max(added_tokens);

    (fillers_removed, word_edits)
}

/// Deterministically estimate how many word-level corrections/fillers occurred between
/// `raw` and `cleaned` when explicit `HistoryEntry.fixes` telemetry is unavailable.
pub fn estimate_entry_corrections(raw: &str, cleaned: &str) -> u32 {
    let (fillers, edits) = estimate_raw_clean_counts(raw, cleaned);
    fillers.saturating_add(edits)
}

fn estimate_non_filler_corrections(raw: &str, cleaned: &str) -> u32 {
    estimate_raw_clean_counts(raw, cleaned).1
}

/// Shared quality-fix count (corrections + dictionary fixes, excluding fillers and snippets)
/// used identically by Insights Clean Rate and History's `Auto-fixes only` drill-down filter.
pub fn entry_quality_fix_count(entry: &HistoryEntry) -> u64 {
    if !entry.fixes.is_zero() {
        u64::from(entry.fixes.corrections.saturating_add(entry.fixes.dictionary))
    } else {
        u64::from(estimate_non_filler_corrections(&entry.raw, &entry.cleaned))
    }
}

/// Returns `true` when `entry` received at least one non-filler, non-snippet quality fix.
pub fn entry_has_quality_fix(entry: &HistoryEntry) -> bool {
    !entry.is_non_dictation() && entry_quality_fix_count(entry) > 0
}

/// Compute Insights using the current system wall-clock timestamp and extra options.
pub fn compute_insights_now_with_options(
    entries: &[HistoryEntry],
    meetings: &[MeetingNote],
    fixes_override: Option<&FixesOverride>,
    opts: InsightsComputeOptions<'_>,
) -> InsightsSnapshot {
    let (when, unix) = crate::storage::now_stamp();
    let today_days = parse_local_stamp(&when, unix)
        .map(|s| s.days_since_epoch)
        .unwrap_or_else(|| (unix / 86_400) as i64);
    let meeting_stats = MeetingStats::from_notes_in_window(meetings, today_days, opts.window_days);
    compute_insights_with_options(
        entries,
        meeting_stats,
        fixes_override,
        &when,
        unix,
        opts,
    )
}

/// Compute a complete [`InsightsSnapshot`] in a single pass over `entries` anchored at `(now_when, now_unix)`.
#[allow(dead_code)]
pub fn compute_insights(
    entries: &[HistoryEntry],
    meeting_stats: MeetingStats,
    fixes_override: Option<&FixesOverride>,
    now_when: &str,
    now_unix: u64,
) -> InsightsSnapshot {
    compute_insights_with_options(
        entries,
        meeting_stats,
        fixes_override,
        now_when,
        now_unix,
        InsightsComputeOptions::default(),
    )
}

#[derive(Clone, Default)]
struct WindowAcc {
    words: u64,
    dictations: u32,
    seconds: f64,
    snippet_uses: u32,
    proc_secs: f64,
    proc_count: u32,
    quality_fixes: u64,
}

impl WindowAcc {
    fn add_entry(
        &mut self,
        words: u64,
        secs: f64,
        snippet_uses: u32,
        proc_secs: Option<f64>,
        quality_fixes: u64,
    ) {
        self.words = self.words.saturating_add(words);
        self.dictations = self.dictations.saturating_add(1);
        self.seconds += secs;
        self.snippet_uses = self.snippet_uses.saturating_add(snippet_uses);
        if let Some(p) = proc_secs {
            self.proc_secs += p;
            self.proc_count = self.proc_count.saturating_add(1);
        }
        self.quality_fixes = self.quality_fixes.saturating_add(quality_fixes);
    }

    fn time_saved_minutes(&self) -> f64 {
        ((self.words as f64 / TYPING_BASELINE_WPM) - (self.seconds / 60.0)).max(0.0)
    }

    fn avg_wpm(&self) -> Option<f64> {
        if self.seconds >= 1.0 && self.words > 0 {
            Some((self.words as f64 * 60.0 / self.seconds).min(450.0))
        } else {
            None
        }
    }

    fn avg_proc_secs(&self) -> Option<f32> {
        if self.proc_count > 0 {
            Some((self.proc_secs / f64::from(self.proc_count)) as f32)
        } else {
            None
        }
    }
}

fn compute_clean_rate_pct(words: u64, quality_fixes: u64) -> Option<f32> {
    if words == 0 {
        return None;
    }
    let ratio = (quality_fixes as f64 / words as f64).clamp(0.0, 1.0);
    Some(((1.0 - ratio) * 100.0) as f32)
}

pub(crate) fn month_short(m: u32) -> Option<&'static str> {
    match m {
        1 => Some("Jan"),
        2 => Some("Feb"),
        3 => Some("Mar"),
        4 => Some("Apr"),
        5 => Some("May"),
        6 => Some("Jun"),
        7 => Some("Jul"),
        8 => Some("Aug"),
        9 => Some("Sep"),
        10 => Some("Oct"),
        11 => Some("Nov"),
        12 => Some("Dec"),
        _ => None,
    }
}

/// Emit stopword-bounded 2-gram and 3-gram content phrases from normalized tokens.
pub(crate) fn for_each_content_ngram(
    tokens: &[String],
    mut on_bigram: impl FnMut(String),
    mut on_trigram: impl FnMut(String),
) {
    for win in tokens.windows(2) {
        if is_content_token(&win[0]) && is_content_token(&win[1]) && win[0] != win[1] {
            on_bigram(format!("{} {}", win[0], win[1]));
        }
    }
    for win in tokens.windows(3) {
        if is_content_token(&win[0])
            && is_content_token(&win[2])
            && win[1].chars().any(char::is_alphabetic)
            && !(win[0] == win[1] && win[1] == win[2])
        {
            on_trigram(format!("{} {} {}", win[0], win[1], win[2]));
        }
    }
}

fn format_short_date(days_since_epoch: i64) -> String {
    let (y, m, d) = civil_from_days(days_since_epoch);
    let mon = month_short(m).unwrap_or("---");
    format!("{mon} {d}, {y:04}")
}

#[derive(Default)]
struct VocabAcc {
    display: String,
    count: u32,
    earliest_day: Option<i64>,
    per_cat: HashMap<AppCategory, u32>,
}

fn record_vocab_term(
    map: &mut HashMap<String, VocabAcc>,
    key: String,
    display: String,
    cat: AppCategory,
    day: Option<i64>,
) {
    let slot = map.entry(key).or_insert_with(|| VocabAcc {
        display,
        ..Default::default()
    });
    slot.count = slot.count.saturating_add(1);
    *slot.per_cat.entry(cat).or_insert(0) += 1;
    if let Some(d) = day {
        slot.earliest_day = Some(match slot.earliest_day {
            Some(prev) => prev.min(d),
            None => d,
        });
    }
}

fn dominant_category(per_cat: &HashMap<AppCategory, u32>) -> Option<AppCategory> {
    per_cat
        .iter()
        .max_by(|(ca, a), (cb, b)| a.cmp(b).then_with(|| cb.cmp(ca)))
        .map(|(&cat, _)| cat)
}

fn build_category_usage(
    cat_acc: HashMap<AppCategory, (u64, u64, f64)>,
    total_words: u64,
    total_dictations: u64,
) -> Vec<CategoryUsage> {
    let mut out: Vec<CategoryUsage> = cat_acc
        .into_iter()
        .map(|(category, (words, dictations, secs))| {
            let share_pct = if total_words > 0 {
                (words as f64 * 100.0 / total_words as f64) as f32
            } else if total_dictations > 0 {
                (dictations as f64 * 100.0 / total_dictations as f64) as f32
            } else {
                0.0
            };
            let avg_wpm = if secs >= 1.0 && words > 0 {
                (words as f64 * 60.0 / secs).min(450.0) as f32
            } else {
                0.0
            };
            CategoryUsage {
                category,
                words,
                dictations,
                share_pct,
                avg_wpm,
            }
        })
        .collect();
    out.sort_by(|a, b| {
        b.words
            .cmp(&a.words)
            .then_with(|| b.dictations.cmp(&a.dictations))
            .then_with(|| a.category.cmp(&b.category))
    });
    out
}

fn vocab_row_from_acc(acc: VocabAcc) -> VocabTermRow {
    let day = acc.earliest_day.unwrap_or(0);
    VocabTermRow {
        term: acc.display,
        category: dominant_category(&acc.per_cat),
        frequency: acc.count,
        first_used: if acc.earliest_day.is_some() {
            format_short_date(day)
        } else {
            "--".into()
        },
        first_used_days: day,
        origin: VocabOrigin::Spoken,
    }
}

pub(crate) fn local_offset_secs_from(now_when: &str, now_unix: u64) -> i64 {
    if now_unix == 0 {
        return 0;
    }
    let Some(st) = parse_local_stamp(now_when, 0) else {
        return 0;
    };
    let local_wall_secs = st.days_since_epoch * 86_400
        + i64::from(st.hour) * 3_600
        + i64::from(st.minute) * 60;
    let utc_min_secs = ((now_unix / 60) * 60) as i64;
    let raw = local_wall_secs - utc_min_secs;
    if raw.abs() > 14 * 3_600 + 900 {
        return 0;
    }
    let rounded = if raw >= 0 {
        ((raw + 450) / 900) * 900
    } else {
        ((raw - 450) / 900) * 900
    };
    rounded.clamp(-12 * 3_600, 14 * 3_600)
}

fn unix_to_local_day(unix: u64, local_offset_secs: i64) -> Option<i64> {
    (unix > 0).then(|| (unix as i64 + local_offset_secs).div_euclid(86_400))
}

fn build_unified_vocabulary(
    word_acc: HashMap<String, VocabAcc>,
    bigram_acc: HashMap<String, VocabAcc>,
    trigram_acc: HashMap<String, VocabAcc>,
    dictionary: &[DictionaryEntry],
    category_filter: Option<AppCategory>,
    local_offset_secs: i64,
) -> Vec<VocabTermRow> {
    let mut combined: HashMap<String, VocabTermRow> = HashMap::new();

    // 1. Recurring 3-gram phrases (min count >= 2) + index constituent bigrams in O(T)
    let mut top_trigrams: Vec<(String, VocabAcc)> = trigram_acc
        .into_iter()
        .filter(|(_, acc)| acc.count >= 2)
        .collect();
    top_trigrams.sort_by(|a, b| b.1.count.cmp(&a.1.count).then_with(|| a.0.cmp(&b.0)));

    let mut trigram_bigram_max: HashMap<(String, String), u32> = HashMap::new();
    for (tg_key, tg_acc) in &top_trigrams {
        let mut t = tg_key.split_whitespace();
        if let (Some(t0), Some(t1), Some(t2), None) = (t.next(), t.next(), t.next(), t.next()) {
            trigram_bigram_max
                .entry((t0.to_owned(), t1.to_owned()))
                .and_modify(|c| *c = (*c).max(tg_acc.count))
                .or_insert(tg_acc.count);
            trigram_bigram_max
                .entry((t1.to_owned(), t2.to_owned()))
                .and_modify(|c| *c = (*c).max(tg_acc.count))
                .or_insert(tg_acc.count);
        }
    }

    for (key, acc) in top_trigrams.into_iter() {
        combined.insert(key, vocab_row_from_acc(acc));
    }

    // 2. Recurring 2-gram phrases (min count >= 2, suppress subsumed on token boundaries by >= count 3-gram)
    for (key, acc) in bigram_acc.into_iter().filter(|(_, acc)| acc.count >= 2) {
        let mut b = key.split_whitespace();
        let subsumed = match (b.next(), b.next(), b.next()) {
            (Some(b0), Some(b1), None) => trigram_bigram_max
                .get(&(b0.to_owned(), b1.to_owned()))
                .is_some_and(|&tg_cnt| tg_cnt >= acc.count),
            _ => false,
        };
        if subsumed {
            continue;
        }
        combined.insert(key, vocab_row_from_acc(acc));
    }

    // 3. Single recurring content words (chars >= 3, min count >= 2)
    for (key, acc) in word_acc.into_iter().filter(|(_, acc)| acc.count >= 2) {
        combined.entry(key).or_insert_with(|| vocab_row_from_acc(acc));
    }

    // 4. Merge saved Dictionary entries (preserving case, origin, hits, and earliest date)
    for entry in dictionary {
        let trimmed = entry.right.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = trimmed.to_lowercase();
        let origin = match entry.source {
            DictSource::Manual => VocabOrigin::Dictionary,
            DictSource::AutoLearned => VocabOrigin::AutoLearned,
            DictSource::VibeCode => VocabOrigin::VibeCode,
        };
        let created_day = unix_to_local_day(entry.created_unix, local_offset_secs);

        if let Some(existing) = combined.get_mut(&key) {
            existing.term = trimmed.to_owned();
            existing.frequency = existing.frequency.max(entry.hits);
            existing.origin = origin;
            if let Some(cd) = created_day {
                if existing.first_used_days == 0 || cd < existing.first_used_days {
                    existing.first_used_days = cd;
                    existing.first_used = format_short_date(cd);
                }
            }
        } else {
            let day = created_day.unwrap_or(0);
            combined.insert(
                key,
                VocabTermRow {
                    term: trimmed.to_owned(),
                    category: None,
                    frequency: entry.hits,
                    first_used: if created_day.is_some() {
                        format_short_date(day)
                    } else {
                        "--".into()
                    },
                    first_used_days: day,
                    origin,
                },
            );
        }
    }

    let mut rows: Vec<VocabTermRow> = combined
        .into_values()
        .filter(|row| category_filter.is_none_or(|cat| row.category == Some(cat)))
        .collect();
    rows.sort_by(|a, b| {
        b.frequency
            .cmp(&a.frequency)
            .then_with(|| a.term.to_ascii_lowercase().cmp(&b.term.to_ascii_lowercase()))
            .then_with(|| a.term.cmp(&b.term))
    });
    rows.truncate(100);
    rows
}

fn is_triage_noise_word(lower: &str) -> bool {
    if !is_content_token(lower) || crate::storage::is_suggest_stop(lower) {
        return true;
    }
    matches!(
        lower,
        "ok" | "okay" | "am" | "pm" | "hi" | "hey" | "hello" | "thanks" | "thank" | "please"
            | "actually" | "additionally" | "already" | "also" | "always" | "another"
            | "anything" | "anyway" | "around" | "away" | "back" | "basically" | "because"
            | "before" | "being" | "better" | "button" | "check" | "come" | "could"
            | "definitely" | "different" | "does" | "done" | "even" | "everybody"
            | "everyone" | "everything" | "find" | "first" | "furthermore" | "going"
            | "good" | "great" | "guess" | "have" | "here" | "honestly" | "hopefully"
            | "however" | "instead" | "just" | "keep" | "know" | "last" | "like"
            | "little" | "look" | "make" | "maybe" | "mean" | "meanwhile" | "more"
            | "morning" | "most" | "much" | "need" | "never" | "next" | "nice"
            | "nothing" | "obviously" | "only" | "other" | "otherwise" | "people"
            | "pretty" | "probably" | "project" | "quick" | "quite" | "really"
            | "right" | "said" | "same" | "screen" | "send" | "should" | "some"
            | "somebody" | "someone" | "something" | "sorry" | "still" | "stuff"
            | "sure" | "take" | "that" | "there" | "these" | "they" | "thing" | "things"
            | "think" | "this" | "those" | "time" | "today" | "tomorrow"
            | "unfortunately" | "update" | "very" | "want" | "well" | "what" | "when"
            | "where" | "which" | "while" | "will" | "with" | "work" | "would"
            | "yeah" | "yesterday"
            | "monday" | "tuesday" | "wednesday" | "thursday" | "friday" | "saturday" | "sunday"
            | "january" | "february" | "march" | "april" | "may" | "june" | "july"
            | "august" | "september" | "october" | "november" | "december"
    )
}

fn has_url_or_domain_tld(lower: &str) -> bool {
    if lower.contains("://")
        || lower.contains('@')
        || lower.starts_with("www.")
        || lower.contains('/')
        || lower.contains('\\')
    {
        return true;
    }
    if let Some((_, tld)) = lower.rsplit_once('.') {
        return matches!(
            tld,
            "com" | "org" | "net" | "io" | "gov" | "edu" | "dev" | "app" | "ai" | "co" | "uk"
                | "us" | "ca" | "de" | "fr"
        );
    }
    false
}

fn is_version_or_latin_abbr(lower: &str) -> bool {
    if matches!(lower, "e.g" | "i.e" | "etc" | "vs") {
        return true;
    }
    if let Some(rest) = lower.strip_prefix('v') {
        if rest.starts_with(|c: char| c.is_ascii_digit())
            && rest.chars().all(|c| c.is_ascii_digit() || c == '.')
        {
            return true;
        }
    }
    false
}

fn normalize_triage_candidate(raw: &str) -> Option<String> {
    let norm = raw.replace('’', "'");
    let trimmed = norm.trim_matches(|c: char| matches!(c, '\'' | '-' | '.' | '/' | '\\' | ','));
    let stripped = trimmed
        .strip_suffix("'s")
        .or_else(|| trimmed.strip_suffix("'S"))
        .filter(|stem| stem.chars().filter(|c| c.is_alphabetic()).count() >= 2)
        .unwrap_or(trimmed);
    if stripped.is_empty()
        || stripped.len() > 100
        || stripped
            .chars()
            .any(|c| matches!(c, ',' | ';' | '\n' | '\r' | '\0' | '/' | '\\'))
    {
        return None;
    }
    Some(stripped.to_owned())
}

fn is_high_signal_triage_token(tok: &str, start_of_sentence: bool) -> bool {
    let char_len = tok.chars().count();
    if !(2..=48).contains(&char_len) || tok.len() > 100 {
        return false;
    }
    let mut chars = tok.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if first.is_ascii_digit() {
        return false;
    }
    let alpha_count = tok.chars().filter(|c| c.is_alphabetic()).count();
    if alpha_count == 0 {
        return false;
    }
    let lower = tok.to_lowercase();
    if has_url_or_domain_tld(&lower) || is_version_or_latin_abbr(&lower) || is_triage_noise_word(&lower) {
        return false;
    }
    let first_upper = first.is_uppercase();
    let all_alpha_upper = tok.chars().filter(|c| c.is_alphabetic()).all(char::is_uppercase);
    let has_upper_inner = tok.chars().skip(1).any(char::is_uppercase);

    let is_snake_case = tok.split('_').filter(|seg| !seg.is_empty()).count() >= 2
        && tok.contains('_')
        && tok.chars().all(|c| c.is_alphanumeric() || c == '_');
    let is_dotted_ident = if let Some((left, right)) = tok.split_once('.') {
        !right.contains('.')
            && left.chars().filter(|c| c.is_alphabetic()).count() >= 2
            && right.chars().filter(|c| c.is_alphabetic()).count() >= 2
            && tok.chars().all(|c| c.is_alphanumeric() || c == '.' || c == '_' || c == '-')
    } else {
        false
    };

    let is_mid_proper = !start_of_sentence && first_upper && (!all_alpha_upper || alpha_count >= 3);
    let is_acronym = all_alpha_upper && alpha_count >= 3;
    let is_camel_or_pascal = has_upper_inner && tok.chars().any(char::is_lowercase);
    let is_tech_ident = is_snake_case || is_dotted_ident;

    is_mid_proper || is_acronym || is_camel_or_pascal || is_tech_ident
}

fn collect_triage_tokens(text: &str, out: &mut Vec<String>) {
    if crate::storage::is_shouting_entry(text) {
        return;
    }
    let alpha_count = text.chars().filter(|c| c.is_alphabetic()).count();
    if alpha_count >= 4 && text.chars().filter(|c| c.is_alphabetic()).all(char::is_uppercase) {
        return;
    }
    let mut start_of_sentence = true;
    let mut tok = String::new();
    let mut flush = |tok: &mut String, sos: &mut bool| {
        if let Some(cand) = normalize_triage_candidate(tok) {
            if is_high_signal_triage_token(&cand, *sos) {
                out.push(cand);
            }
            *sos = false;
        } else if !tok.is_empty() {
            *sos = false;
        }
        tok.clear();
    };
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let ok = if tok.is_empty() {
            c.is_alphanumeric()
        } else {
            c.is_alphanumeric() || matches!(c, '\'' | '’' | '-' | '_' | '.' | '/' | '\\' | ':' | '@')
        };
        if ok {
            // Stop trailing sentence period/colon from sticking to a token.
            if matches!(c, '.' | ':')
                && !chars
                    .peek()
                    .is_some_and(|n| n.is_alphanumeric() || *n == '/' || *n == '\\')
            {
                flush(&mut tok, &mut start_of_sentence);
                if c == '.' {
                    start_of_sentence = true;
                }
            } else {
                tok.push(c);
            }
        } else {
            flush(&mut tok, &mut start_of_sentence);
            if c.is_numeric() {
                start_of_sentence = false;
            } else if matches!(c, '!' | '?' | '\n')
                || (c == '.' && !chars.peek().is_some_and(|n| n.is_alphanumeric()))
            {
                start_of_sentence = true;
            }
        }
    }
    flush(&mut tok, &mut start_of_sentence);
}

type TriageSpokenAcc = HashMap<String, (HashMap<String, u32>, HashMap<AppCategory, u32>, Option<i64>)>;

fn build_triage_candidates(
    spoken_acc: TriageSpokenAcc,
    dictionary: &[DictionaryEntry],
    dismissed_vocab: &[String],
    known_vocab: &str,
    suggestions: &[AutoLearnSuggestion],
    category_filter: Option<AppCategory>,
    local_offset_secs: i64,
) -> (Vec<VocabTriageCandidate>, usize) {
    let mut known: HashSet<String> = HashSet::new();
    let mut known_wrong: HashSet<String> = HashSet::new();
    for entry in dictionary {
        let r = entry.right.trim();
        if !r.is_empty() {
            known.insert(r.to_lowercase());
        }
        let w = entry.wrong.trim();
        if !w.is_empty() {
            let wl = w.to_lowercase();
            known.insert(wl.clone());
            known_wrong.insert(wl);
        }
    }
    for d in dismissed_vocab {
        let t = d.trim();
        if !t.is_empty() {
            known.insert(t.to_lowercase());
        }
    }
    for w in crate::storage::vocab_words(known_vocab) {
        let t = w.trim();
        if !t.is_empty() {
            known.insert(t.to_lowercase());
        }
    }

    let mut out = Vec::new();
    let mut seen_terms: HashSet<String> = HashSet::new();

    // Priority 1: Pending AutoLearnSuggestions (wrong -> right post-paste edits)
    let mut sorted_suggestions: Vec<&AutoLearnSuggestion> = suggestions.iter().collect();
    sorted_suggestions.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| b.last_unix.cmp(&a.last_unix))
            .then_with(|| a.id.cmp(&b.id))
    });
    for s in sorted_suggestions {
        let right = s.right.trim();
        let wrong = s.wrong.trim();
        if right.is_empty() || wrong.is_empty() {
            continue;
        }
        let cat = if s.app_name.trim().is_empty() {
            None
        } else {
            Some(classify_app(&s.app_name))
        };
        if let Some(filter_cat) = category_filter {
            if cat != Some(filter_cat) {
                continue;
            }
        }
        let r_lower = right.to_lowercase();
        let w_lower = wrong.to_lowercase();
        if known_wrong.contains(&w_lower) {
            continue;
        }
        seen_terms.insert(r_lower);
        let first_used = unix_to_local_day(s.last_unix, local_offset_secs)
            .map(format_short_date)
            .unwrap_or_else(|| "--".into());
        out.push(VocabTriageCandidate {
            term: right.to_owned(),
            wrong: Some(wrong.to_owned()),
            suggestion_id: Some(s.id),
            category: cat,
            frequency: s.count.max(1),
            first_used,
            is_correction: true,
        });
    }

    // Priority 2: Case-preserved high-signal spoken identifiers & proper nouns (count >= 2)
    let mut spoken_candidates: Vec<VocabTriageCandidate> = Vec::new();
    for (lower, (forms, per_cat, earliest)) in spoken_acc {
        if known.contains(&lower) || seen_terms.contains(&lower) {
            continue;
        }
        let total: u32 = forms.values().sum();
        if total < 2 {
            continue;
        }
        let Some((best_form, _)) = forms
            .into_iter()
            .max_by(|(af, ac), (bf, bc)| ac.cmp(bc).then_with(|| bf.cmp(af)))
        else {
            continue;
        };
        let cat = dominant_category(&per_cat);
        if let Some(filter_cat) = category_filter {
            if cat != Some(filter_cat) {
                continue;
            }
        }
        spoken_candidates.push(VocabTriageCandidate {
            term: best_form,
            wrong: None,
            suggestion_id: None,
            category: cat,
            frequency: total,
            first_used: earliest.map(format_short_date).unwrap_or_else(|| "--".into()),
            is_correction: false,
        });
    }
    spoken_candidates.sort_by(|a, b| {
        b.frequency
            .cmp(&a.frequency)
            .then_with(|| a.term.to_lowercase().cmp(&b.term.to_lowercase()))
            .then_with(|| a.term.cmp(&b.term))
    });

    out.extend(spoken_candidates);
    let total_count = out.len();
    out.truncate(25);
    (out, total_count)
}

/// Compute a complete [`InsightsSnapshot`] in a single pass over `entries` with optional
/// category filtering, window scoping, dictionary/snippet telemetry, and cached local model storage.
pub fn compute_insights_with_options(
    entries: &[HistoryEntry],
    meeting_stats: MeetingStats,
    fixes_override: Option<&FixesOverride>,
    now_when: &str,
    now_unix: u64,
    opts: InsightsComputeOptions<'_>,
) -> InsightsSnapshot {
    let local_offset_secs = local_offset_secs_from(now_when, now_unix);
    let today_days = parse_local_stamp(now_when, now_unix)
        .map(|s| s.days_since_epoch)
        .unwrap_or_else(|| (now_unix / 86_400) as i64);
    let win_days_opt = opts.window_days.filter(|&d| d > 0).map(|d| d.min(3650));
    let cur_span: usize = win_days_opt.map_or(SERIES_DAYS_30, |d| d as usize);
    let cur_win_start = today_days - (cur_span as i64 - 1);
    let prev_win_end = cur_win_start - 1;
    let prev_win_start = prev_win_end - (cur_span as i64 - 1);
    let cur30_start = today_days - (SERIES_DAYS_30 as i64 - 1);

    let mut total_words: u64 = 0;
    let mut total_dictations: u64 = 0;
    let mut total_seconds: f64 = 0.0;
    let mut words_corrected: u64 = 0;
    let mut dictionary_fixes_per_entry: u64 = 0;
    let mut total_quality_fixes: u64 = 0;
    let mut total_proc_secs: f64 = 0.0;
    let mut total_proc_count: u64 = 0;

    let mut unique_apps: HashSet<String> = HashSet::new();
    let mut all_unique_apps: HashSet<String> = HashSet::new();
    let mut daily_counts: BTreeMap<i64, (u64, u32)> = BTreeMap::new();
    let mut cat_acc: HashMap<AppCategory, (u64, u64, f64)> = HashMap::new();
    let mut all_cat_acc: HashMap<AppCategory, (u64, u64, f64)> = HashMap::new();
    let mut all_total_words: u64 = 0;
    let mut all_total_dictations: u64 = 0;
    let mut session_wpms: Vec<f64> = Vec::new();
    let mut recent_7d_words: u64 = 0;
    let mut recent_7d_secs: f64 = 0.0;

    let mut cur30_buckets: Vec<WindowAcc> = vec![WindowAcc::default(); SERIES_DAYS_30];
    let mut cur_win_buckets: Option<Vec<WindowAcc>> =
        (cur_span != SERIES_DAYS_30).then(|| vec![WindowAcc::default(); cur_span]);
    let mut cur_win_acc = WindowAcc::default();
    let mut prev_win_acc = WindowAcc::default();
    let mut cur30_acc = WindowAcc::default();

    let mut word_vocab: HashMap<String, VocabAcc> = HashMap::new();
    let mut bigram_vocab: HashMap<String, VocabAcc> = HashMap::new();
    let mut trigram_vocab: HashMap<String, VocabAcc> = HashMap::new();
    let mut triage_spoken_acc: TriageSpokenAcc = HashMap::new();

    for (idx, entry) in entries.iter().enumerate() {
        let is_non_dictation = entry.is_non_dictation();
        let text = entry.text();
        let word_count = text.split_whitespace().count() as u64;

        let stamp = parse_local_stamp(&entry.when, entry.unix);
        if let Some(st) = stamp {
            if st.days_since_epoch > today_days {
                continue;
            }
        }

        let in_window = match win_days_opt {
            Some(days) => {
                let min_day = today_days - (i64::from(days) - 1);
                stamp.is_some_and(|st| st.days_since_epoch >= min_day && st.days_since_epoch <= today_days)
            }
            None => true,
        };

        let cat = classify_app(&entry.app_name);
        let matches_filter = opts.category_filter.is_none_or(|f| f == cat);

        // Fixes / corrections accounting inside the active window.
        if in_window && (opts.category_filter.is_none() || matches_filter) {
            if let Some(ov) = fixes_override.and_then(|f| f.per_entry.get(idx)) {
                words_corrected = words_corrected.saturating_add(u64::from(ov.0));
                dictionary_fixes_per_entry =
                    dictionary_fixes_per_entry.saturating_add(u64::from(ov.1));
            } else if !is_non_dictation {
                if !entry.fixes.is_zero() {
                    words_corrected = words_corrected.saturating_add(u64::from(entry.fixes.total()));
                    dictionary_fixes_per_entry =
                        dictionary_fixes_per_entry.saturating_add(u64::from(entry.fixes.dictionary));
                } else {
                    let est = estimate_entry_corrections(&entry.raw, &entry.cleaned);
                    words_corrected = words_corrected.saturating_add(u64::from(est));
                }
            }
        }

        if is_non_dictation {
            continue;
        }

        let secs = if entry.seconds.is_finite() && entry.seconds > 0.0 {
            f64::from(entry.seconds)
        } else {
            0.0
        };

        let app_key = normalize_app_key(&entry.app_name);
        if in_window {
            all_total_dictations = all_total_dictations.saturating_add(1);
            all_total_words = all_total_words.saturating_add(word_count);
            let all_cat_entry = all_cat_acc.entry(cat).or_insert((0, 0, 0.0));
            all_cat_entry.0 = all_cat_entry.0.saturating_add(word_count);
            all_cat_entry.1 = all_cat_entry.1.saturating_add(1);
            all_cat_entry.2 += secs;
            if !app_key.is_empty() {
                all_unique_apps.insert(app_key.clone());
            }
        }

        let day_opt = stamp.map(|s| s.days_since_epoch);
        if in_window {
            if opts.include_vocabulary {
                let tokens = normalized_words(text);
                for tok in &tokens {
                    if tok.chars().count() >= 3 && is_content_token(tok) {
                        record_vocab_term(&mut word_vocab, tok.clone(), tok.clone(), cat, day_opt);
                    }
                }
                for_each_content_ngram(
                    &tokens,
                    |phrase| record_vocab_term(&mut bigram_vocab, phrase.clone(), phrase, cat, day_opt),
                    |phrase| record_vocab_term(&mut trigram_vocab, phrase.clone(), phrase, cat, day_opt),
                );
            }

            if matches_filter {
                let mut triage_toks = Vec::new();
                collect_triage_tokens(text, &mut triage_toks);
                for tok in triage_toks {
                    let lower = tok.to_lowercase();
                    let slot = triage_spoken_acc.entry(lower).or_default();
                    *slot.0.entry(tok).or_insert(0) += 1;
                    *slot.1.entry(cat).or_insert(0) += 1;
                    if let Some(d) = day_opt {
                        slot.2 = Some(match slot.2 {
                            Some(prev) => prev.min(d),
                            None => d,
                        });
                    }
                }
            }
        }

        if !matches_filter {
            continue;
        }

        let quality_fixes = entry_quality_fix_count(entry);
        let proc_secs = if entry.processing_secs.is_finite() && entry.processing_secs > 0.0 {
            Some(f64::from(entry.processing_secs))
        } else {
            None
        };

        if in_window {
            total_dictations = total_dictations.saturating_add(1);
            total_words = total_words.saturating_add(word_count);
            total_seconds += secs;
            total_quality_fixes = total_quality_fixes.saturating_add(quality_fixes);

            if let Some(p) = proc_secs {
                total_proc_secs += p;
                total_proc_count = total_proc_count.saturating_add(1);
            }

            if word_count >= 3 && secs >= 1.5 {
                let wpm = (word_count as f64) * 60.0 / secs;
                if wpm.is_finite() && wpm > 0.0 && wpm <= 450.0 {
                    session_wpms.push(wpm);
                }
            }

            if !app_key.is_empty() {
                unique_apps.insert(app_key);
            }

            let cat_entry = cat_acc.entry(cat).or_insert((0, 0, 0.0));
            cat_entry.0 = cat_entry.0.saturating_add(word_count);
            cat_entry.1 = cat_entry.1.saturating_add(1);
            cat_entry.2 += secs;
        }

        if let Some(st) = stamp {
            // Keep daily_counts across all history matching category_filter so 16-week heatmap & streaks stay complete.
            let day_row = daily_counts.entry(st.days_since_epoch).or_insert((0, 0));
            day_row.0 = day_row.0.saturating_add(word_count);
            day_row.1 = day_row.1.saturating_add(1);

            if st.days_since_epoch >= today_days - 6 && word_count >= 3 && secs >= 1.5 {
                let wpm = (word_count as f64) * 60.0 / secs;
                if wpm.is_finite() && wpm > 0.0 && wpm <= 450.0 {
                    recent_7d_words = recent_7d_words.saturating_add(word_count);
                    recent_7d_secs += secs;
                }
            }

            if st.days_since_epoch >= cur30_start && st.days_since_epoch <= today_days {
                let offset = (st.days_since_epoch - cur30_start) as usize;
                cur30_buckets[offset].add_entry(
                    word_count,
                    secs,
                    entry.fixes.snippets,
                    proc_secs,
                    quality_fixes,
                );
                cur30_acc.add_entry(
                    word_count,
                    secs,
                    entry.fixes.snippets,
                    proc_secs,
                    quality_fixes,
                );
            }

            if st.days_since_epoch >= cur_win_start && st.days_since_epoch <= today_days {
                if let Some(buckets) = cur_win_buckets.as_mut() {
                    let offset = (st.days_since_epoch - cur_win_start) as usize;
                    buckets[offset].add_entry(
                        word_count,
                        secs,
                        entry.fixes.snippets,
                        proc_secs,
                        quality_fixes,
                    );
                }
                cur_win_acc.add_entry(
                    word_count,
                    secs,
                    entry.fixes.snippets,
                    proc_secs,
                    quality_fixes,
                );
            } else if st.days_since_epoch >= prev_win_start && st.days_since_epoch <= prev_win_end {
                prev_win_acc.add_entry(
                    word_count,
                    secs,
                    entry.fixes.snippets,
                    proc_secs,
                    quality_fixes,
                );
            }
        }
    }

    let dictionary_fixes = if dictionary_fixes_per_entry > 0 {
        dictionary_fixes_per_entry
    } else if opts.category_filter.is_none() && win_days_opt.is_none() {
        fixes_override.map_or(0, |f| f.total_dictionary_hits)
    } else {
        0
    };
    if dictionary_fixes_per_entry == 0 && dictionary_fixes > 0 {
        words_corrected = words_corrected.saturating_add(dictionary_fixes);
    }

    let speaking_minutes = total_seconds / 60.0;
    let avg_wpm_f64 = if total_seconds >= 1.0 && total_words > 0 {
        (total_words as f64 * 60.0 / total_seconds).min(450.0)
    } else {
        0.0
    };
    let time_saved_minutes = ((total_words as f64 / TYPING_BASELINE_WPM) - speaking_minutes).max(0.0);
    let wpm_tier = WpmTier::from_wpm(avg_wpm_f64);

    let personal_wpm_percentile = if session_wpms.len() >= 2 {
        let target_wpm = if recent_7d_secs >= 3.0 && recent_7d_words > 0 {
            (recent_7d_words as f64 * 60.0 / recent_7d_secs).min(450.0)
        } else {
            avg_wpm_f64
        };
        let le_count = session_wpms.iter().filter(|&&w| w <= target_wpm + 1e-6).count();
        let pct = ((le_count as f64 / session_wpms.len() as f64) * 100.0).round();
        Some(pct.clamp(0.0, 100.0) as u8)
    } else {
        None
    };

    let (current_streak_days, longest_streak_days) = compute_streaks(&daily_counts, today_days);
    let active_days_last_30 = daily_counts
        .range(cur30_start..=today_days)
        .filter(|(_, &(words, dicts))| words > 0 || dicts > 0)
        .count() as u32;
    let active_days_in_window = match win_days_opt {
        Some(_) => daily_counts
            .range(cur_win_start..=today_days)
            .filter(|(_, &(words, dicts))| words > 0 || dicts > 0)
            .count() as u32,
        None => daily_counts
            .iter()
            .filter(|(&day, &(words, dicts))| day <= today_days && (words > 0 || dicts > 0))
            .count() as u32,
    };
    let active_days_cur_cmp = daily_counts
        .range(cur_win_start..=today_days)
        .filter(|(_, &(words, dicts))| words > 0 || dicts > 0)
        .count() as u32;
    let active_days_prev_cmp = daily_counts
        .range(prev_win_start..=prev_win_end)
        .filter(|(_, &(words, dicts))| words > 0 || dicts > 0)
        .count() as u32;

    let heatmap_16w = build_heatmap_16w(&daily_counts, today_days);

    let buckets_to_series = |buckets: Vec<WindowAcc>, start_day: i64| -> Vec<DailyMetricPoint> {
        buckets
            .into_iter()
            .enumerate()
            .map(|(offset, b)| {
                let day = start_day + offset as i64;
                DailyMetricPoint {
                    date: format_civil_date(day),
                    words: b.words,
                    dictations: b.dictations,
                    avg_wpm: b.avg_wpm().unwrap_or(0.0) as f32,
                    time_saved_minutes: b.time_saved_minutes(),
                    snippet_uses: b.snippet_uses,
                    avg_processing_secs: b.avg_proc_secs().unwrap_or(0.0),
                    clean_rate_pct: compute_clean_rate_pct(b.words, b.quality_fixes),
                }
            })
            .collect()
    };

    let daily_30d = buckets_to_series(cur30_buckets, cur30_start);
    let window_series = match cur_win_buckets {
        Some(buckets) => buckets_to_series(buckets, cur_win_start),
        None => daily_30d.clone(),
    };

    // Period deltas aligned to active window (7d vs prior 7d, or 30d vs prior 30d)
    let words_pct = if prev_win_acc.words > 0 {
        Some(((cur_win_acc.words as f64 - prev_win_acc.words as f64) / prev_win_acc.words as f64 * 100.0) as f32)
    } else {
        None
    };
    let (wpm_delta, wpm_baseline) = if total_dictations >= 5 {
        if let (Some(cur_wpm), Some(prev_wpm)) = (cur_win_acc.avg_wpm(), prev_win_acc.avg_wpm()) {
            (Some((cur_wpm - prev_wpm) as f32), Some(prev_wpm as f32))
        } else if win_days_opt.is_none() && recent_7d_secs >= 1.0 && recent_7d_words > 0 && avg_wpm_f64 > 0.0 {
            let recent_wpm = (recent_7d_words as f64 * 60.0 / recent_7d_secs).min(450.0);
            (Some((recent_wpm - avg_wpm_f64) as f32), Some(avg_wpm_f64 as f32))
        } else {
            (None, None)
        }
    } else {
        (None, None)
    };
    let snippet_uses_30d = cur30_acc.snippet_uses;
    let window_snippet_uses = cur_win_acc.snippet_uses;
    let snippet_uses_delta = cur_win_acc.snippet_uses as i32 - prev_win_acc.snippet_uses as i32;
    let snippets_added_7d = opts
        .snippets
        .iter()
        .filter(|s| s.created_unix > 0 && now_unix >= s.created_unix && now_unix - s.created_unix <= 7 * 86_400)
        .count() as u32;
    let enabled_snippets_count = opts.snippets.iter().filter(|s| s.enabled).count() as u32;

    let time_saved_hours_30d = cur30_acc.time_saved_minutes() / 60.0;
    let window_time_saved_hours = cur_win_acc.time_saved_minutes() / 60.0;
    let time_saved_hours_delta = if prev_win_acc.words > 0 || prev_win_acc.dictations > 0 {
        Some(window_time_saved_hours - (prev_win_acc.time_saved_minutes() / 60.0))
    } else {
        None
    };

    let avg_processing_secs = if total_proc_count > 0 {
        Some((total_proc_secs / total_proc_count as f64) as f32)
    } else {
        None
    };
    let processing_secs_delta = match (cur_win_acc.avg_proc_secs(), prev_win_acc.avg_proc_secs()) {
        (Some(cur), Some(prev)) => Some(cur - prev),
        _ => None,
    };

    let clean_rate_pct = compute_clean_rate_pct(total_words, total_quality_fixes);
    let clean_rate_delta_pct = match (
        compute_clean_rate_pct(cur_win_acc.words, cur_win_acc.quality_fixes),
        compute_clean_rate_pct(prev_win_acc.words, prev_win_acc.quality_fixes),
    ) {
        (Some(cur), Some(prev)) => Some(cur - prev),
        _ => None,
    };
    let active_days_delta = active_days_cur_cmp as i32 - active_days_prev_cmp as i32;

    let app_categories = build_category_usage(cat_acc, total_words, total_dictations);
    let all_app_categories =
        build_category_usage(all_cat_acc, all_total_words, all_total_dictations);
    let vocabulary = if opts.include_vocabulary {
        build_unified_vocabulary(
            word_vocab,
            bigram_vocab,
            trigram_vocab,
            opts.dictionary,
            opts.category_filter,
            local_offset_secs,
        )
    } else {
        Vec::new()
    };
    let (triage_candidates, triage_total_count) = build_triage_candidates(
        triage_spoken_acc,
        opts.dictionary,
        opts.dismissed_vocab,
        opts.known_vocab,
        opts.suggestions,
        opts.category_filter,
        local_offset_secs,
    );

    InsightsSnapshot {
        total_words,
        total_dictations,
        avg_wpm: avg_wpm_f64 as f32,
        speaking_minutes,
        time_saved_minutes,
        wpm_tier,
        personal_wpm_percentile,
        current_streak_days,
        longest_streak_days,
        active_days_last_30,
        active_days_in_window,
        total_apps_used: unique_apps.len() as u32,
        all_total_apps_used: all_unique_apps.len() as u32,
        app_categories,
        heatmap_16w,
        words_corrected,
        dictionary_fixes,
        total_quality_fixes,
        meeting_count: meeting_stats.meeting_count,
        meeting_minutes: meeting_stats.meeting_minutes,
        active_filter: opts.category_filter,
        active_window_days: win_days_opt,
        all_app_categories,
        enabled_snippets_count,
        model_storage: opts.model_storage,
        daily_30d,
        window_series,
        deltas: PeriodDeltas {
            window_days: cur_span as u32,
            words_pct,
            wpm_delta,
            wpm_baseline,
            window_snippet_uses,
            snippet_uses_30d,
            snippet_uses_delta,
            snippets_added_7d,
            window_time_saved_hours,
            time_saved_hours_30d,
            time_saved_hours_delta,
            avg_processing_secs,
            processing_secs_delta,
            clean_rate_pct,
            clean_rate_delta_pct,
            active_days_delta,
        },
        vocabulary,
        triage_candidates,
        triage_total_count,
    }
}

fn compute_streaks(daily_counts: &BTreeMap<i64, (u64, u32)>, today_days: i64) -> (u32, u32) {
    let active_days: Vec<i64> = daily_counts
        .iter()
        .filter(|&(&day, &(words, dicts))| day <= today_days && (words > 0 || dicts > 0))
        .map(|(&day, _)| day)
        .collect();
    if active_days.is_empty() {
        return (0, 0);
    }

    let mut longest: u32 = 1;
    let mut run: u32 = 1;
    for pair in active_days.windows(2) {
        if pair[1] == pair[0] + 1 {
            run = run.saturating_add(1);
            longest = longest.max(run);
        } else {
            run = 1;
        }
    }

    // Current streak is alive if the user dictated today OR yesterday.
    let active_set: HashSet<i64> = active_days.into_iter().collect();
    let start_day = if active_set.contains(&today_days) {
        Some(today_days)
    } else if active_set.contains(&(today_days - 1)) {
        Some(today_days - 1)
    } else {
        None
    };

    let mut current: u32 = 0;
    if let Some(mut day) = start_day {
        while active_set.contains(&day) {
            current = current.saturating_add(1);
            day -= 1;
        }
    }

    (current, longest)
}

fn build_heatmap_16w(daily_counts: &BTreeMap<i64, (u64, u32)>, today_days: i64) -> Vec<HeatmapCell> {
    let today_wd = i64::from(weekday_from_days(today_days));
    let start_day = today_days - today_wd - ((HEATMAP_WEEKS as i64 - 1) * 7);
    let num_days = (today_days - start_day + 1) as usize;
    let mut active_words: Vec<u64> = (0..num_days)
        .filter_map(|i| {
            let day = start_day + i as i64;
            let (words, dicts) = daily_counts.get(&day).copied().unwrap_or((0, 0));
            if words > 0 {
                Some(words)
            } else if dicts > 0 {
                Some(1)
            } else {
                None
            }
        })
        .collect();
    active_words.sort_unstable();

    let quantile = |q_num: usize, q_den: usize| -> u64 {
        if active_words.is_empty() {
            return 0;
        }
        let idx = ((active_words.len() - 1) * q_num) / q_den;
        active_words[idx]
    };
    let q1 = quantile(1, 4);
    let q2 = quantile(2, 4);
    let q3 = quantile(3, 4);

    let mut cells = Vec::with_capacity(num_days);
    for i in 0..num_days {
        let day = start_day + i as i64;
        let (words, dictations) = daily_counts.get(&day).copied().unwrap_or((0, 0));
        let score = if words > 0 { words } else if dictations > 0 { 1 } else { 0 };
        let level = if score == 0 {
            0
        } else if active_words.len() == 1 || score > q3 {
            4
        } else if score > q2 {
            3
        } else if score > q1 {
            2
        } else {
            1
        };
        cells.push(HeatmapCell {
            date: format_civil_date(day),
            words,
            dictations,
            level,
        });
    }
    cells
}

// ---------------------------------------------------------------------------
// Pure-Rust PNG Blueprint Share Card Renderer (uses locked `image 0.25`)
// ---------------------------------------------------------------------------

/// Render a crisp `800×450` Classic Blueprint PNG share card summarizing `snapshot` and `profile`.
/// 100% pure Rust with zero external font files or native dependencies.
pub fn render_insights_card_png(
    snapshot: &InsightsSnapshot,
    profile: &VoiceProfile,
) -> Result<Vec<u8>, String> {
    const W: u32 = 800;
    const H: u32 = 450;

    let mut img = RgbaImage::new(W, H);

    // 1. Deep cobalt blueprint gradient background (#0E1E38 -> #081222)
    for y in 0..H {
        let t = y as f32 / (H - 1) as f32;
        let r = lerp_u8(14, 8, t);
        let g = lerp_u8(30, 18, t);
        let b = lerp_u8(56, 34, t);
        let px = Rgba([r, g, b, 255]);
        for x in 0..W {
            img.put_pixel(x, y, px);
        }
    }

    // 2. Subtle architectural drafting grid (24px minor, 96px major)
    let minor_grid = Rgba([32, 62, 104, 255]);
    let major_grid = Rgba([44, 84, 138, 255]);
    for x in (0..W).step_by(24) {
        let c = if x % 96 == 0 { major_grid } else { minor_grid };
        for y in 0..H {
            blend_pixel(&mut img, x, y, c, 0.35);
        }
    }
    for y in (0..H).step_by(24) {
        let c = if y % 96 == 0 { major_grid } else { minor_grid };
        for x in 0..W {
            blend_pixel(&mut img, x, y, c, 0.35);
        }
    }

    let accent = Rgba([82, 165, 255, 255]); // #52A5FF
    let fg = Rgba([242, 246, 252, 255]);    // #F2F6FC
    let muted = Rgba([160, 188, 222, 255]);
    let card_bg = Rgba([16, 34, 62, 255]);
    let card_border = Rgba([58, 108, 168, 255]);

    // 3. Outer machined blueprint frame + corner registration ticks
    draw_rect_outline(&mut img, 16, 16, W - 32, H - 32, card_border);
    draw_rect_outline(&mut img, 20, 20, W - 40, H - 40, Rgba([34, 68, 114, 255]));
    // Corner ticks
    fill_rect(&mut img, 16, 16, 16, 2, accent);
    fill_rect(&mut img, 16, 16, 2, 16, accent);
    fill_rect(&mut img, W - 32, 16, 16, 2, accent);
    fill_rect(&mut img, W - 18, 16, 2, 16, accent);
    fill_rect(&mut img, 16, H - 18, 16, 2, accent);
    fill_rect(&mut img, 16, H - 32, 2, 16, accent);
    fill_rect(&mut img, W - 32, H - 18, 16, 2, accent);
    fill_rect(&mut img, W - 18, H - 32, 2, 16, accent);

    // 4. Header: Brand + active Insights scope + Archetype pill
    draw_text(&mut img, 40, 38, "DRAFTR", 3, fg);

    let arch_text = profile.archetype.label().to_ascii_uppercase();
    let pill_w = ((arch_text.len() as u32) * 12 + 28).min(340);
    let pill_x = W - 40 - pill_w;
    let win_tag = match snapshot.active_window_days {
        Some(7) => "7D",
        Some(30) => "30D",
        Some(_) | None => "ALL",
    };
    let scope_sub = match snapshot.active_filter {
        Some(cat) => format!(
            "// INSIGHTS | {win_tag} | {}",
            cat.short_label().to_ascii_uppercase()
        ),
        None => format!("// VOICE INSIGHTS | {win_tag}"),
    };
    draw_text_clipped(&mut img, 160, 45, &scope_sub, 2, accent, pill_x.saturating_sub(12));
    fill_rect(&mut img, pill_x, 36, pill_w, 28, Rgba([24, 58, 104, 255]));
    draw_rect_outline(&mut img, pill_x, 36, pill_w, 28, accent);
    draw_text(&mut img, pill_x + 14, 43, &arch_text, 2, fg);

    // 5. Four KPI cards
    let kpis = [
        ("TOTAL WORDS", format_compact_u64(snapshot.total_words)),
        ("AVG PACE", format!("{} WPM", snapshot.avg_wpm.round() as u32)),
        ("TIME SAVED", format_minutes(snapshot.time_saved_minutes)),
        ("STREAK", format!("{} DAYS", snapshot.current_streak_days)),
    ];
    let card_w = 172u32;
    let card_h = 88u32;
    let gap = 10u32;
    let start_x = 40u32;
    let kpi_y = 86u32;
    for (i, (label, value)) in kpis.iter().enumerate() {
        let cx = start_x + (i as u32) * (card_w + gap);
        fill_rect(&mut img, cx, kpi_y, card_w, card_h, card_bg);
        draw_rect_outline(&mut img, cx, kpi_y, card_w, card_h, card_border);
        fill_rect(&mut img, cx, kpi_y, card_w, 3, accent);
        draw_text(&mut img, cx + 14, kpi_y + 16, label, 1, muted);
        draw_text(&mut img, cx + 14, kpi_y + 42, value, 3, fg);
    }

    // 6. Left panel: 16-week activity heatmap
    let heat_x = 40u32;
    let heat_y = 194u32;
    let heat_w = 436u32;
    let heat_h = 186u32;
    fill_rect(&mut img, heat_x, heat_y, heat_w, heat_h, card_bg);
    draw_rect_outline(&mut img, heat_x, heat_y, heat_w, heat_h, card_border);
    draw_text(&mut img, heat_x + 14, heat_y + 14, "16-WEEK ACTIVITY", 2, fg);
    let active_label = match snapshot.active_window_days {
        Some(7) => "ACTIVE 7D",
        Some(30) => "ACTIVE 30D",
        Some(_) | None => "ACTIVE DAYS",
    };
    let pace_line = format!(
        "TIER: {}  |  {}: {}",
        snapshot.wpm_tier.label().to_ascii_uppercase(),
        active_label,
        snapshot.active_days_in_window
    );
    draw_text(&mut img, heat_x + 14, heat_y + 36, &pace_line, 1, muted);

    let cell_size = 18u32;
    let cell_gap = 6u32;
    let grid_x = heat_x + 20;
    let grid_y = heat_y + 54;
    let level_colors = [
        Rgba([22, 46, 80, 255]),
        Rgba([38, 86, 146, 255]),
        Rgba([54, 120, 198, 255]),
        Rgba([68, 145, 232, 255]),
        Rgba([102, 184, 255, 255]),
    ];
    let future_outline = Rgba([28, 56, 94, 255]);
    let drawn_days = snapshot.heatmap_16w.len().min(HEATMAP_DAYS_16W);
    for (idx, cell) in snapshot.heatmap_16w.iter().take(drawn_days).enumerate() {
        let col = (idx / 7) as u32;
        let row = (idx % 7) as u32;
        let px = grid_x + col * (cell_size + cell_gap);
        let py = grid_y + row * (cell_size - 2);
        let cell_h = cell_size - 6;
        let is_today = idx + 1 == drawn_days;
        let color = level_colors[usize::from(cell.level.min(4))];
        if is_today {
            if cell.level >= 2 {
                fill_rect(&mut img, px + 2, py + 2, cell_size - 4, cell_h - 4, color);
            } else {
                fill_rect(&mut img, px, py, cell_size, cell_h, color);
            }
            draw_rect_outline(&mut img, px, py, cell_size, cell_h, fg);
        } else {
            fill_rect(&mut img, px, py, cell_size, cell_h, color);
        }
    }
    for idx in drawn_days..HEATMAP_DAYS_16W {
        let col = (idx / 7) as u32;
        let row = (idx % 7) as u32;
        let px = grid_x + col * (cell_size + cell_gap);
        let py = grid_y + row * (cell_size - 2);
        draw_rect_outline(&mut img, px, py, cell_size, cell_size - 6, future_outline);
    }

    // 7. Right panel: Top Categories & Rhythm
    let right_x = 492u32;
    let right_y = 194u32;
    let right_w = 268u32;
    let right_h = 186u32;
    fill_rect(&mut img, right_x, right_y, right_w, right_h, card_bg);
    draw_rect_outline(&mut img, right_x, right_y, right_w, right_h, card_border);
    draw_text(&mut img, right_x + 14, right_y + 14, "TOP CONTEXTS", 2, fg);

    let mut bar_y = right_y + 44;
    for cat in snapshot.app_categories.iter().take(3) {
        let label = format!("{} {:>3}%", cat.category.label().to_ascii_uppercase(), cat.share_pct.round() as u32);
        draw_text(&mut img, right_x + 14, bar_y, &label, 1, muted);
        let track_w = right_w - 28;
        fill_rect(&mut img, right_x + 14, bar_y + 12, track_w, 8, Rgba([24, 50, 88, 255]));
        let fill_w = ((cat.share_pct.clamp(0.0, 100.0) / 100.0) * track_w as f32).round() as u32;
        if fill_w > 0 {
            fill_rect(&mut img, right_x + 14, bar_y + 12, fill_w.max(4), 8, accent);
        }
        bar_y += 30;
    }
    if snapshot.app_categories.is_empty() {
        draw_text(&mut img, right_x + 14, bar_y + 6, "START DICTATING TO TRACK", 1, muted);
    }

    let peak_str = format!("PEAK: {}", profile.peak_label.to_ascii_uppercase());
    draw_text_clipped(&mut img, right_x + 14, right_y + 144, &peak_str, 1, fg, right_x + right_w - 10);
    let fix_str = format!(
        "FIXES: {}  |  MEETINGS: {}",
        snapshot.words_corrected, snapshot.meeting_count
    );
    draw_text_clipped(&mut img, right_x + 14, right_y + 162, &fix_str, 1, muted, right_x + right_w - 10);

    // 8. Footer bar
    draw_text(
        &mut img,
        40,
        402,
        "100% LOCAL PURE-RUST VOICE ENGINE  |  ZERO CLOUD TELEMETRY",
        1,
        muted,
    );
    let pct_str = match snapshot.personal_wpm_percentile {
        Some(p) => format!("PERSONAL PACE: P{p}"),
        None => format!("DICTATIONS: {}", snapshot.total_dictations),
    };
    draw_text(&mut img, W - 210, 402, &pct_str, 1, accent);

    let mut out = Vec::new();
    let encoder = PngEncoder::new(&mut out);
    encoder
        .write_image(img.as_raw(), W, H, ExtendedColorType::Rgba8)
        .map_err(|e| format!("PNG encode failed: {e}"))?;
    Ok(out)
}

fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    ((a as f32) + ((b as f32) - (a as f32)) * t).round().clamp(0.0, 255.0) as u8
}

fn blend_pixel(img: &mut RgbaImage, x: u32, y: u32, fg: Rgba<u8>, alpha: f32) {
    if x >= img.width() || y >= img.height() {
        return;
    }
    let bg = img.get_pixel(x, y);
    let inv = 1.0 - alpha;
    let r = (bg[0] as f32 * inv + fg[0] as f32 * alpha).round().clamp(0.0, 255.0) as u8;
    let g = (bg[1] as f32 * inv + fg[1] as f32 * alpha).round().clamp(0.0, 255.0) as u8;
    let b = (bg[2] as f32 * inv + fg[2] as f32 * alpha).round().clamp(0.0, 255.0) as u8;
    img.put_pixel(x, y, Rgba([r, g, b, 255]));
}

fn fill_rect(img: &mut RgbaImage, x: u32, y: u32, w: u32, h: u32, color: Rgba<u8>) {
    let x1 = x.saturating_add(w).min(img.width());
    let y1 = y.saturating_add(h).min(img.height());
    for py in y..y1 {
        for px in x..x1 {
            img.put_pixel(px, py, color);
        }
    }
}

fn draw_rect_outline(img: &mut RgbaImage, x: u32, y: u32, w: u32, h: u32, color: Rgba<u8>) {
    if w == 0 || h == 0 {
        return;
    }
    fill_rect(img, x, y, w, 1, color);
    fill_rect(img, x, y + h - 1, w, 1, color);
    fill_rect(img, x, y, 1, h, color);
    fill_rect(img, x + w - 1, y, 1, h, color);
}

fn format_compact_u64(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 10_000 {
        format!("{:.1}K", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

fn format_minutes(mins: f64) -> String {
    if mins >= 60.0 {
        format!("{:.1} HR", mins / 60.0)
    } else {
        format!("{} MIN", mins.round() as u64)
    }
}

/// Draw crisp 5×7 ASCII bitmap text at `(x, y)` scaled by `scale`.
fn draw_text(img: &mut RgbaImage, x: u32, y: u32, text: &str, scale: u32, color: Rgba<u8>) {
    let max_x = img.width();
    draw_text_clipped(img, x, y, text, scale, color, max_x);
}

/// Draw crisp 5×7 ASCII bitmap text clipped cleanly at `max_x`.
fn draw_text_clipped(
    img: &mut RgbaImage,
    x: u32,
    y: u32,
    text: &str,
    scale: u32,
    color: Rgba<u8>,
    max_x: u32,
) {
    let scale = scale.max(1);
    let limit = max_x.min(img.width());
    let mut cursor_x = x;
    for ch in text.chars() {
        if cursor_x.saturating_add(5 * scale) > limit {
            break;
        }
        let glyph = glyph_5x7(ch.to_ascii_uppercase());
        for (row_idx, &row_bits) in glyph.iter().enumerate() {
            for col in 0..5u32 {
                if (row_bits >> (4 - col)) & 1 != 0 {
                    fill_rect(
                        img,
                        cursor_x + col * scale,
                        y + (row_idx as u32) * scale,
                        scale,
                        scale,
                        color,
                    );
                }
            }
        }
        cursor_x = cursor_x.saturating_add(6 * scale);
    }
}

/// Compact 5×7 bitmap glyph lookup for uppercase ASCII, digits, and card punctuation.
fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch {
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01111],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        ':' => [0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b00000],
        '.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100],
        '/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        '|' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        '%' => [0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011],
        '&' => [0b01100, 0b10010, 0b10100, 0b01000, 0b10101, 0b10010, 0b01101],
        _ => [0; 7],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice_profile::compute_voice_profile;

    fn make_entry(when: &str, app: &str, raw: &str, cleaned: &str, seconds: f32) -> HistoryEntry {
        HistoryEntry {
            when: when.into(),
            unix: 0,
            raw: raw.into(),
            cleaned: cleaned.into(),
            seconds,
            app_name: app.into(),
            ..Default::default()
        }
    }

    #[test]
    fn civil_date_roundtrip_and_weekdays_are_exact() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(weekday_from_days(0), 4); // Thursday

        let leap = days_from_civil(2024, 2, 29);
        assert_eq!(civil_from_days(leap), (2024, 2, 29));
        assert_eq!(weekday_from_days(leap), 4); // Thursday

        let dec1 = days_from_civil(2026, 12, 1);
        assert_eq!(civil_from_days(dec1), (2026, 12, 1));
        assert_eq!(weekday_from_days(dec1), 2); // Tuesday
        assert_eq!(format_civil_date(dec1), "2026-12-01");

        // Invalid leap date rejected cleanly
        assert!(parse_local_stamp("2026-02-29 12:00", 0).is_none());
    }

    #[test]
    fn classify_app_covers_all_categories_without_false_positives() {
        assert_eq!(classify_app("Claude"), AppCategory::AiPrompts);
        assert_eq!(classify_app("ChatGPT - Google Chrome"), AppCategory::AiPrompts);
        assert_eq!(classify_app("Perplexity"), AppCategory::AiPrompts);

        assert_eq!(classify_app("Code.exe"), AppCategory::CodeAndTerminal);
        assert_eq!(classify_app("Cursor"), AppCategory::CodeAndTerminal);
        assert_eq!(classify_app("WindowsTerminal.exe"), AppCategory::CodeAndTerminal);
        assert_eq!(classify_app("pwsh.exe"), AppCategory::CodeAndTerminal);

        assert_eq!(classify_app("OUTLOOK.EXE"), AppCategory::Email);
        assert_eq!(classify_app("Gmail"), AppCategory::Email);
        assert_eq!(classify_app("ProtonMail"), AppCategory::Email);

        assert_eq!(classify_app("Slack"), AppCategory::WorkMessages);
        assert_eq!(classify_app("ms-teams.exe"), AppCategory::WorkMessages);

        assert_eq!(classify_app("Discord.exe"), AppCategory::PersonalMessages);
        assert_eq!(classify_app("WhatsApp"), AppCategory::PersonalMessages);
        assert_eq!(classify_app("Telegram"), AppCategory::PersonalMessages);

        assert_eq!(classify_app("WINWORD.EXE"), AppCategory::Documents);
        assert_eq!(classify_app("Notion"), AppCategory::Documents);
        assert_eq!(classify_app("Obsidian"), AppCategory::Documents);

        assert_eq!(classify_app("Barcode Scanner"), AppCategory::Other);
        assert_eq!(classify_app("Spotify"), AppCategory::Other);
        assert_eq!(classify_app(""), AppCategory::Other);

        // Browser title classification works when app is a browser
        assert_eq!(
            classify_app_with_title("Google Chrome", Some("Inbox - Gmail - Google Chrome")),
            AppCategory::Email
        );
        assert_eq!(
            classify_app_with_title("msedge.exe", Some("Claude - Anthropic")),
            AppCategory::AiPrompts
        );
    }

    #[test]
    fn insights_computes_kpis_streaks_heatmap_and_excludes_commands() {
        let entries = vec![
            // Day -4: 20 words in 10s = 120 WPM
            make_entry(
                "2026-11-27 09:00",
                "Code.exe",
                "um please refactor the parser module and um add unit tests for the new insights engine right now please thanks",
                "Please refactor the parser module and add unit tests for the new insights engine right now please thanks.",
                10.0,
            ),
            // Day -3: 40 words in 15s = 160 WPM
            make_entry(
                "2026-11-28 14:30",
                "Slack",
                &"hello ".repeat(40),
                &"hello ".repeat(40),
                15.0,
            ),
            // Gap on Day -2 (breaks streak)
            // Day -1: 20 words in 8s = 150 WPM
            make_entry(
                "2026-11-30 22:15",
                "Claude",
                &"design ".repeat(20),
                &"design ".repeat(20),
                8.0,
            ),
            // Day 0 (today): 20 words in 7s = ~171 WPM
            make_entry(
                "2026-12-01 10:00",
                "Outlook",
                &"update ".repeat(20),
                &"update ".repeat(20),
                7.0,
            ),
            // Command entry with 500 words in 2s MUST be excluded from dictation words/WPM
            HistoryEntry {
                when: "2026-12-01 10:05".into(),
                raw: "rewrite this".into(),
                cleaned: "word ".repeat(500),
                seconds: 2.0,
                app_name: "Code.exe".into(),
                kind: "command".into(),
                ..Default::default()
            },
        ];

        let meetings = vec![MeetingNote {
            id: 1,
            duration_secs: 1800,
            ..Default::default()
        }];

        let snap = compute_insights(
            &entries,
            MeetingStats::from_notes(&meetings),
            Some(&FixesOverride {
                per_entry: Vec::new(),
                total_dictionary_hits: 5,
            }),
            "2026-12-01 12:00",
            0,
        );

        // Words: 18 + 40 + 20 + 20 = 98 words over 40s => 147 WPM (FlowState)
        assert_eq!(snap.total_dictations, 4);
        assert_eq!(snap.total_words, 98);
        assert!((snap.avg_wpm - 147.0).abs() < 0.5, "avg_wpm={}", snap.avg_wpm);
        assert_eq!(snap.wpm_tier, WpmTier::FlowState);
        // Time saved: 98/40 - 40/60 = 2.45 - 0.6667 = 1.7833 min
        assert!((snap.time_saved_minutes - 1.7833).abs() < 0.02);
        assert!(snap.personal_wpm_percentile.is_some());
        assert_eq!(snap.current_streak_days, 2); // Nov 30 + Dec 1
        assert_eq!(snap.longest_streak_days, 2); // Nov 27-28 and Nov 30-Dec 1
        assert_eq!(snap.active_days_last_30, 4);
        assert_eq!(snap.total_apps_used, 4);
        // "2026-12-01" is Tuesday (weekday 2) -> 15 full weeks + 3 days = 108 cells, starting on Sunday.
        assert_eq!(snap.heatmap_16w.len(), (HEATMAP_WEEKS - 1) * 7 + 3);
        assert_eq!(snap.heatmap_16w.last().unwrap().date, "2026-12-01");
        assert!(snap.heatmap_16w.last().unwrap().level >= 1);
        assert_eq!(snap.meeting_count, 1);
        assert!((snap.meeting_minutes - 30.0).abs() < 1e-6);
        assert_eq!(snap.dictionary_fixes, 5);
        assert!(snap.words_corrected >= 7); // 2 "um" fillers + 5 dictionary hits
    }

    #[test]
    fn png_share_card_renders_valid_800x450_png() {
        let entries = vec![
            make_entry("2026-12-01 23:00", "Code.exe", "cargo test locked", "cargo test --locked", 4.0),
            make_entry("2026-12-01 23:05", "Claude", "build a blueprint card", "Build a blueprint card.", 5.0),
        ];
        let snap = compute_insights(&entries, MeetingStats::default(), None, "2026-12-01 23:10", 0);
        let profile = compute_voice_profile(&entries, &[]);
        let png = render_insights_card_png(&snap, &profile).expect("PNG should encode");

        // Verify PNG magic signature
        assert!(png.len() > 1000, "PNG should contain image payload");
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");

        // Decode back with `image` to confirm exact dimensions
        let decoded = image::load_from_memory(&png).expect("PNG should decode cleanly");
        assert_eq!(decoded.width(), 800);
        assert_eq!(decoded.height(), 450);

        // Empty history snapshot and yesterday-active streak edge cases
        let empty = compute_insights(&[], MeetingStats::default(), None, "2026-12-01 12:00", 0);
        assert_eq!(empty.total_words, 0);
        assert_eq!(empty.current_streak_days, 0);
        assert_eq!(empty.heatmap_16w.len(), (HEATMAP_WEEKS - 1) * 7 + 3);
        assert_eq!(empty.personal_wpm_percentile, None);
        assert!(render_insights_card_png(&empty, &compute_voice_profile(&[], &[])).is_ok());

        let yesterday_only = vec![
            make_entry("2026-11-29 10:00", "Cursor", "one two three", "one two three", 2.0),
            make_entry("2026-11-30 10:00", "Cursor", "four five six", "four five six", 2.0),
        ];
        let y_snap = compute_insights(
            &yesterday_only,
            MeetingStats::default(),
            Some(&FixesOverride {
                per_entry: vec![(3, 1), (2, 4)],
                total_dictionary_hits: 99, // ignored when per_entry already reports dict hits
            }),
            "2026-12-01 08:00",
            0,
        );
        assert_eq!(y_snap.current_streak_days, 2);
        assert_eq!(y_snap.words_corrected, 5);
        assert_eq!(y_snap.dictionary_fixes, 5);
    }

    #[test]
    fn compute_insights_reads_history_entry_fixes_automatically() {
        let mut with_fixes = make_entry(
            "2026-12-01 09:00",
            "Code.exe",
            "um ship cube control",
            "Ship kubectl.",
            4.0,
        );
        with_fixes.fixes = crate::storage::FixCounts {
            fillers: 1,
            corrections: 1,
            dictionary: 2,
            snippets: 1,
        };
        let legacy_no_fixes = make_entry(
            "2026-12-01 09:05",
            "Slack",
            "uh um quick check",
            "Quick check.",
            3.0,
        );
        let entries = vec![with_fixes, legacy_no_fixes];

        let snap = compute_insights(&entries, MeetingStats::default(), None, "2026-12-01 12:00", 0);
        // Entry 0: fixes.total() == 5, fixes.dictionary == 2
        // Entry 1: legacy fallback estimates >= 2 ("uh", "um")
        assert_eq!(snap.dictionary_fixes, 2);
        assert!(snap.words_corrected >= 7, "words_corrected={}", snap.words_corrected);
    }

    #[test]
    fn heatmap_16w_is_sunday_aligned_across_all_weekdays() {
        for (wd, date) in [
            (0usize, "2026-11-29"), // Sunday
            (1, "2026-11-30"),      // Monday
            (2, "2026-12-01"),      // Tuesday
            (3, "2026-12-02"),      // Wednesday
            (4, "2026-12-03"),      // Thursday
            (5, "2026-12-04"),      // Friday
            (6, "2026-12-05"),      // Saturday
        ] {
            let now_when = format!("{date} 12:00");
            let snap = compute_insights(&[], MeetingStats::default(), None, &now_when, 0);
            let expected_len = (HEATMAP_WEEKS - 1) * 7 + (wd + 1);
            assert_eq!(snap.heatmap_16w.len(), expected_len, "date={date}");
            assert_eq!(snap.heatmap_16w.last().unwrap().date, date);
            let first = &snap.heatmap_16w[0].date;
            let parts: Vec<i32> = first.split('-').map(|s| s.parse().unwrap()).collect();
            let first_wd = weekday_from_days(days_from_civil(parts[0], parts[1] as u32, parts[2] as u32));
            assert_eq!(first_wd, 0, "heatmap first day {first} must be Sunday for today={date}");
        }
    }

    #[test]
    fn daily_30d_and_period_deltas_compute_accurately() {
        let mut prev = make_entry(
            "2026-10-20 10:00",
            "Code.exe",
            &"alpha ".repeat(100),
            &"alpha ".repeat(100),
            60.0, // 100 WPM
        );
        prev.processing_secs = 2.0;
        prev.fixes.snippets = 1;

        let mut cur1 = make_entry(
            "2026-11-28 09:00",
            "Code.exe",
            &"beta ".repeat(150),
            &"beta ".repeat(150),
            60.0, // 150 WPM
        );
        cur1.processing_secs = 1.0;
        cur1.fixes.snippets = 3;

        let mut cur2 = make_entry(
            "2026-12-01 11:00",
            "Code.exe",
            &"gamma ".repeat(50),
            &"gamma ".repeat(50),
            30.0, // 100 WPM
        );
        cur2.processing_secs = 1.0;
        cur2.fixes.snippets = 2;

        // Two extra sessions in current window so total_dictations >= 5 unlocks WPM delta.
        let cur3 = make_entry("2026-11-29 10:00", "Code.exe", "one two three four", "one two three four", 2.0);
        let cur4 = make_entry("2026-11-30 10:00", "Code.exe", "five six seven eight", "five six seven eight", 2.0);

        let now_unix = 1_796_126_400; // 2026-12-01
        let snippets = vec![
            Snippet {
                trigger: "s1".into(),
                expansion: "exp1".into(),
                enabled: true,
                created_unix: now_unix - 2 * 86_400,
                ..Default::default()
            },
            Snippet {
                trigger: "s2".into(),
                expansion: "exp2".into(),
                enabled: false,
                created_unix: now_unix - 30 * 86_400,
                ..Default::default()
            },
        ];

        let snap = compute_insights_with_options(
            &[prev, cur1, cur2, cur3, cur4],
            MeetingStats::default(),
            None,
            "2026-12-01 12:00",
            now_unix,
            InsightsComputeOptions {
                snippets: &snippets,
                ..Default::default()
            },
        );

        assert_eq!(snap.daily_30d.len(), SERIES_DAYS_30);
        assert_eq!(snap.daily_30d[0].date, "2026-11-02");
        assert_eq!(snap.daily_30d.last().unwrap().date, "2026-12-01");
        assert_eq!(snap.daily_30d.last().unwrap().words, 50);
        assert_eq!(snap.daily_30d.last().unwrap().snippet_uses, 2);

        // Current 30d words = 208 vs prior 30d = 100 -> +108%
        let wpct = snap.deltas.words_pct.expect("words_pct");
        assert!((wpct - 108.0).abs() < 0.2, "wpct={wpct}");
        assert!(snap.deltas.wpm_delta.is_some());
        assert_eq!(snap.deltas.snippet_uses_30d, 5);
        assert_eq!(snap.deltas.snippet_uses_delta, 4);
        assert_eq!(snap.deltas.snippets_added_7d, 1);
        assert_eq!(snap.enabled_snippets_count, 1);
        // Cur avg proc = 1.0s, prev avg proc = 2.0s => delta = -1.0s
        assert!((snap.deltas.avg_processing_secs.unwrap() - 1.3333).abs() < 0.05);
        assert!((snap.deltas.processing_secs_delta.unwrap() - (-1.0)).abs() < 0.01);
        // Cur active days = 4 vs prev = 1 => delta = +3
        assert_eq!(snap.deltas.active_days_delta, 3);
    }

    #[test]
    fn clean_rate_excludes_snippets_and_handles_empty() {
        let empty = compute_insights_with_options(
            &[],
            MeetingStats::default(),
            None,
            "2026-12-01 12:00",
            0,
            InsightsComputeOptions::default(),
        );
        assert_eq!(empty.deltas.clean_rate_pct, None);
        assert_eq!(empty.daily_30d.len(), SERIES_DAYS_30);

        let mut e = make_entry(
            "2026-12-01 10:00",
            "Code.exe",
            &"word ".repeat(20),
            &"word ".repeat(20),
            8.0,
        );
        // 2 quality fixes (1 correction + 1 dictionary) over 20 words = 90.0%, even with 8 snippets + 3 fillers.
        e.fixes = crate::storage::FixCounts {
            fillers: 3,
            corrections: 1,
            dictionary: 1,
            snippets: 8,
        };
        let snap = compute_insights_with_options(
            &[e],
            MeetingStats::default(),
            None,
            "2026-12-01 12:00",
            0,
            InsightsComputeOptions::default(),
        );
        assert!((snap.deltas.clean_rate_pct.unwrap() - 90.0).abs() < 0.05);
        assert!((snap.daily_30d.last().unwrap().clean_rate_pct.unwrap() - 90.0).abs() < 0.05);
    }

    #[test]
    fn category_filter_scopes_kpis_and_preserves_all_categories() {
        let entries = vec![
            make_entry("2026-12-01 10:00", "Cursor", "build clean rust parser", "Build clean rust parser.", 4.0),
            make_entry("2026-12-01 11:00", "Slack", "quick lunch update team", "Quick lunch update team.", 4.0),
        ];
        let snap = compute_insights_with_options(
            &entries,
            MeetingStats::default(),
            None,
            "2026-12-01 12:00",
            0,
            InsightsComputeOptions {
                category_filter: Some(AppCategory::CodeAndTerminal),
                ..Default::default()
            },
        );
        assert_eq!(snap.active_filter, Some(AppCategory::CodeAndTerminal));
        assert_eq!(snap.total_words, 4);
        assert_eq!(snap.total_dictations, 1);
        assert_eq!(snap.app_categories.len(), 1);
        assert_eq!(snap.all_app_categories.len(), 2);
    }

    #[test]
    fn unified_vocabulary_merges_dictionary_and_history_with_first_used() {
        let entries = vec![
            make_entry(
                "2026-11-14 09:00",
                "Cursor",
                "transformer architecture supports local quantization",
                "Transformer architecture supports local quantization.",
                5.0,
            ),
            make_entry(
                "2026-11-28 15:00",
                "Cursor",
                "transformer architecture scales nicely",
                "Transformer architecture scales nicely.",
                4.0,
            ),
            make_entry(
                "2026-11-29 12:00",
                "Slack",
                "quick lunch break",
                "Quick lunch break.",
                3.0,
            ),
        ];
        let dict = vec![
            DictionaryEntry {
                id: 1,
                wrong: "transformer arch".into(),
                right: "Transformer architecture".into(),
                source: DictSource::Manual,
                hits: 5,
                created_unix: 1_795_000_000, // ~Nov 18, 2026 (later than Nov 14 dictation)
                ..Default::default()
            },
            DictionaryEntry {
                id: 2,
                wrong: String::new(),
                right: "Kubectl".into(),
                source: DictSource::VibeCode,
                hits: 3,
                created_unix: 1_795_500_000,
                ..Default::default()
            },
        ];

        let snap = compute_insights_with_options(
            &entries,
            MeetingStats::default(),
            None,
            "2026-12-01 12:00",
            0,
            InsightsComputeOptions {
                dictionary: &dict,
                include_vocabulary: true,
                ..Default::default()
            },
        );

        let ta = snap
            .vocabulary
            .iter()
            .find(|r| r.term == "Transformer architecture")
            .expect("merged dictionary + spoken phrase");
        assert_eq!(ta.category, Some(AppCategory::CodeAndTerminal));
        assert_eq!(ta.frequency, 5);
        assert_eq!(ta.first_used, "Nov 14, 2026");
        assert_eq!(ta.origin, VocabOrigin::Dictionary);

        let kube = snap
            .vocabulary
            .iter()
            .find(|r| r.term == "Kubectl")
            .expect("dictionary-only term included");
        assert_eq!(kube.category, None);
        assert_eq!(kube.origin, VocabOrigin::VibeCode);

        // Filtered by CodeAndTerminal includes Transformer architecture but omits category=None Kubectl
        let filtered = compute_insights_with_options(
            &entries,
            MeetingStats::default(),
            None,
            "2026-12-01 12:00",
            0,
            InsightsComputeOptions {
                category_filter: Some(AppCategory::CodeAndTerminal),
                dictionary: &dict,
                include_vocabulary: true,
                ..Default::default()
            },
        );
        assert!(filtered.vocabulary.iter().any(|r| r.term == "Transformer architecture"));
        assert!(!filtered.vocabulary.iter().any(|r| r.term == "Kubectl"));
    }

    #[test]
    fn window_days_7d_and_30d_keep_headlines_series_deltas_and_meetings_consistent() {
        let mut entries = vec![
            // Inside 7d (2026-12-01..=2026-12-07)
            make_entry("2026-12-06 10:00", "Cursor", "one two three four five", "One two three four five.", 3.0),
            // Inside 30d, outside 7d
            make_entry("2026-11-20 10:00", "Cursor", "older thirty day words", "Older thirty day words.", 3.0),
            // Older than 30d
            make_entry("2026-10-15 10:00", "Cursor", "ancient words outside thirty", "Ancient words outside thirty.", 3.0),
            // Unparseable timestamp (must be excluded from finite windows)
            make_entry("not-a-date", "Cursor", "bad date words", "Bad date words.", 3.0),
        ];
        entries[0].unix = 1_796_551_200; // 2026-12-06
        let notes = vec![
            MeetingNote {
                id: 1,
                ts: "2026-12-06 09:00".into(),
                duration_secs: 600,
                ..Default::default()
            },
            MeetingNote {
                id: 2,
                ts: "2026-11-20 09:00".into(),
                duration_secs: 1800,
                ..Default::default()
            },
        ];
        let today_days = days_from_civil(2026, 12, 7);
        let fixes = FixesOverride {
            per_entry: Vec::new(),
            total_dictionary_hits: 9,
        };
        let snap_7d = compute_insights_with_options(
            &entries,
            MeetingStats::from_notes_in_window(&notes, today_days, Some(7)),
            Some(&fixes),
            "2026-12-07 12:00",
            0,
            InsightsComputeOptions {
                window_days: Some(7),
                ..Default::default()
            },
        );
        assert_eq!(snap_7d.window_series.len(), 7);
        assert_eq!(snap_7d.deltas.window_days, 7);
        assert_eq!(snap_7d.total_words, 5);
        assert_eq!(snap_7d.meeting_count, 1);
        assert!((snap_7d.meeting_minutes - 10.0).abs() < 0.01);
        assert_eq!(snap_7d.dictionary_fixes, 0);
        assert!(
            (snap_7d.deltas.window_time_saved_hours * 60.0 - snap_7d.time_saved_minutes).abs()
                < 0.01
        );

        let snap_30d = compute_insights_with_options(
            &entries,
            MeetingStats::from_notes_in_window(&notes, today_days, Some(30)),
            Some(&fixes),
            "2026-12-07 12:00",
            0,
            InsightsComputeOptions {
                window_days: Some(30),
                ..Default::default()
            },
        );
        assert_eq!(snap_30d.window_series.len(), 30);
        assert_eq!(snap_30d.deltas.window_days, 30);
        assert_eq!(snap_30d.total_words, 9);
        assert_eq!(snap_30d.meeting_count, 2);
        assert_eq!(snap_30d.dictionary_fixes, 0);
    }

    #[test]
    fn entry_has_quality_fix_matches_clean_rate_and_ignores_fillers_and_snippets() {
        let mut filler_only = make_entry("2026-12-01 10:00", "Cursor", "um hello", "Hello.", 2.0);
        filler_only.fixes = crate::storage::FixCounts {
            fillers: 1,
            corrections: 0,
            dictionary: 0,
            snippets: 2,
        };
        assert!(!entry_has_quality_fix(&filler_only));

        let mut with_dict = filler_only.clone();
        with_dict.fixes.dictionary = 1;
        assert!(entry_has_quality_fix(&with_dict));

        let legacy_edit = make_entry("2026-12-01 10:00", "Cursor", "um recieve file", "Receive file.", 2.0);
        assert!(entry_has_quality_fix(&legacy_edit));

        let legacy_filler = make_entry("2026-12-01 10:00", "Cursor", "um hello world", "Hello world.", 2.0);
        assert!(!entry_has_quality_fix(&legacy_filler));
    }

    #[test]
    fn triage_candidates_prioritize_corrections_and_filter_noise_and_dismissed() {
        let entries = vec![
            make_entry(
                "2026-12-05 10:00",
                "Cursor",
                "test GraphiteDesk and Cargo.toml with CUDA make know update",
                "Test GraphiteDesk and Cargo.toml with CUDA make know update.",
                4.0,
            ),
            make_entry(
                "2026-12-06 10:00",
                "Cursor",
                "update GraphiteDesk and Cargo.toml with CUDA Draftr Parakeet make know",
                "Update GraphiteDesk and Cargo.toml with CUDA Draftr Parakeet make know.",
                4.0,
            ),
            make_entry(
                "2026-12-06 11:00",
                "Cursor",
                "make know update Draftr Parakeet",
                "Make know update Draftr Parakeet.",
                3.0,
            ),
        ];
        let dict = vec![DictionaryEntry {
            id: 10,
            wrong: String::new(),
            right: "Draftr".into(),
            source: DictSource::Manual,
            ..Default::default()
        }];
        let dismissed = vec!["Parakeet".to_owned()];
        let suggestions = vec![AutoLearnSuggestion {
            id: 99,
            wrong: "wisper".into(),
            right: "Whisper".into(),
            app_name: "Cursor".into(),
            count: 3,
            last_unix: 1_796_551_200,
        }];
        let snap = compute_insights_with_options(
            &entries,
            MeetingStats::default(),
            None,
            "2026-12-07 12:00",
            0,
            InsightsComputeOptions {
                window_days: Some(30),
                dictionary: &dict,
                dismissed_vocab: &dismissed,
                suggestions: &suggestions,
                ..Default::default()
            },
        );
        assert_eq!(snap.triage_candidates[0].term, "Whisper");
        assert_eq!(snap.triage_candidates[0].wrong.as_deref(), Some("wisper"));
        assert!(snap.triage_candidates[0].is_correction);
        let terms: Vec<&str> = snap.triage_candidates.iter().map(|c| c.term.as_str()).collect();
        assert!(terms.contains(&"GraphiteDesk"));
        assert!(terms.contains(&"Cargo.toml"));
        assert!(terms.contains(&"CUDA"));
        for excluded in ["make", "know", "update", "Draftr", "Parakeet"] {
            assert!(!terms.contains(&excluded), "unexpected noise/known term {excluded}");
        }
    }

    #[test]
    fn triage_token_extractor_rejects_noise_urls_paths_versions_and_merges_possessives() {
        let entries = vec![
            make_entry(
                "2026-12-05 10:00",
                "Cursor",
                "check follow-up real-time and/or 1st 10pm 100ms v1.11.0 e.g. https://github.com/org/repo C:\\Users\\camer\\file.rs",
                "Check follow-up real-time and/or 1st 10pm 100ms v1.11.0 e.g. https://github.com/org/repo C:\\Users\\camer\\file.rs. I’m on Monday's GraphQL snake_case GitHub's KnownCsv.",
                5.0,
            ),
            make_entry(
                "2026-12-06 10:00",
                "Cursor",
                "repeat",
                &format!(
                    "Check follow-up real-time and/or 1st 10pm 100ms v1.11.0 e.g. https://github.com/org/repo C:\\Users\\camer\\file.rs. I’m on Monday's GraphQL snake_case GitHub KnownCsv {}.",
                    "é".repeat(60)
                ),
                5.0,
            ),
        ];
        // Include duplicate-wrong suggestion (wisper -> Whisper when wisper already exists in dictionary).
        let dict = vec![DictionaryEntry {
            id: 1,
            wrong: "wisper".into(),
            right: "Wisper".into(),
            source: DictSource::Manual,
            ..Default::default()
        }];
        let suggestions = vec![AutoLearnSuggestion {
            id: 7,
            wrong: "wisper".into(),
            right: "Whisper".into(),
            app_name: "Cursor".into(),
            count: 2,
            last_unix: 1_796_551_200,
        }];
        let snap = compute_insights_with_options(
            &entries,
            MeetingStats::default(),
            None,
            "2026-12-07 12:00",
            0,
            InsightsComputeOptions {
                window_days: Some(30),
                dictionary: &dict,
                known_vocab: "KnownCsv",
                suggestions: &suggestions,
                ..Default::default()
            },
        );
        let terms: Vec<&str> = snap.triage_candidates.iter().map(|c| c.term.as_str()).collect();
        for accepted in ["GraphQL", "snake_case", "GitHub"] {
            assert!(terms.contains(&accepted), "expected {accepted} in {terms:?}");
        }
        let gh = snap
            .triage_candidates
            .iter()
            .find(|c| c.term == "GitHub")
            .unwrap();
        assert_eq!(gh.frequency, 2, "GitHub's and GitHub should merge");
        for rejected in [
            "follow-up",
            "real-time",
            "and/or",
            "1st",
            "10pm",
            "100ms",
            "v1.11.0",
            "e.g",
            "e.g.",
            "https://github.com/org/repo",
            "github.com/org/repo",
            "Users",
            "file.rs",
            "I'm",
            "I’m",
            "Monday",
            "Monday's",
            "KnownCsv",
            "Whisper",
        ] {
            assert!(
                !terms.contains(&rejected),
                "unexpected junk/known token {rejected} in {terms:?}"
            );
        }
        assert!(snap.triage_candidates.iter().all(|c| c.term.len() <= 100));

        // Export PNG share card succeeds for scoped 7D Code view.
        let mut scoped_snap = snap.clone();
        scoped_snap.active_window_days = Some(7);
        scoped_snap.active_filter = Some(AppCategory::CodeAndTerminal);
        let vp = compute_voice_profile(&entries, &[]);
        let png = render_insights_card_png(&scoped_snap, &vp).unwrap();
        assert!(png.starts_with(&[0x89, b'P', b'N', b'G']));
    }

    #[test]
    fn triage_total_count_tracks_uncapped_remaining_candidates() {
        let terms: Vec<String> = (1..=30).map(|i| format!("CustomTerm{i:02}")).collect();
        let body = format!("{}.", terms.join(" "));
        let entries = vec![
            make_entry("2026-12-05 10:00", "Cursor", &body, &body, 5.0),
            make_entry("2026-12-06 10:00", "Cursor", &body, &body, 5.0),
        ];
        let snap = compute_insights_with_options(
            &entries,
            MeetingStats::default(),
            None,
            "2026-12-07 12:00",
            0,
            InsightsComputeOptions {
                window_days: Some(30),
                ..Default::default()
            },
        );
        assert_eq!(snap.triage_candidates.len(), 25);
        assert_eq!(snap.triage_total_count, 30);

        let dismissed = vec![snap.triage_candidates[0].term.clone()];
        let after_dismiss = compute_insights_with_options(
            &entries,
            MeetingStats::default(),
            None,
            "2026-12-07 12:00",
            0,
            InsightsComputeOptions {
                window_days: Some(30),
                dismissed_vocab: &dismissed,
                ..Default::default()
            },
        );
        assert_eq!(after_dismiss.triage_candidates.len(), 25);
        assert_eq!(after_dismiss.triage_total_count, 29);
    }

    #[test]
    fn classify_app_with_title_walks_browser_segments_right_to_left() {
        assert_eq!(
            classify_app_with_title(
                "Google Chrome",
                Some("Re: GitHub issue - Inbox - Gmail - Google Chrome")
            ),
            AppCategory::Email
        );
        assert_eq!(
            classify_app_with_title(
                "Mozilla Firefox",
                Some("Pull requests · org/repo · GitHub - Mozilla Firefox")
            ),
            AppCategory::CodeAndTerminal
        );
        assert_eq!(
            classify_app_with_title(
                "Microsoft Edge",
                Some("Outlook thread - #general - Discord - Microsoft Edge")
            ),
            AppCategory::PersonalMessages
        );
    }

    #[test]
    fn voice_test_entries_are_excluded_and_word_counts_match_voice_profile() {
        let real = make_entry(
            "2026-12-06 10:00",
            "Cursor",
            "real-time v1.16.0 — check-in",
            "real-time v1.16.0 — check-in",
            4.0,
        );
        let mut vt_new = make_entry(
            "2026-12-07 10:00",
            "Draftr",
            "voice test sandbox words one two three four five",
            "voice test sandbox words one two three four five",
            5.0,
        );
        vt_new.kind = "voice_test".into();
        vt_new.outcome = "voice test".into();

        let mut vt_legacy = make_entry(
            "2026-12-07 10:05",
            "Draftr",
            "legacy voice test sandbox words six seven eight",
            "legacy voice test sandbox words six seven eight",
            5.0,
        );
        vt_legacy.outcome = "voice test".into();

        let entries = vec![real, vt_new, vt_legacy];
        let snap = compute_insights_with_options(
            &entries,
            MeetingStats::default(),
            None,
            "2026-12-07 12:00",
            0,
            InsightsComputeOptions::default(),
        );
        let vp = compute_voice_profile(&entries, &[]);

        assert_eq!(snap.total_dictations, 1, "voice_test entries must be excluded from Insights");
        assert_eq!(vp.total_dictations, 1, "voice_test entries must be excluded from Voice Profile");
        assert_eq!(snap.total_words, 4);
        assert_eq!(
            vp.total_words, snap.total_words,
            "Overview and Voice Profile must report matching total_words"
        );
    }

    #[test]
    fn arbitrary_window_days_aligns_deltas_and_active_days() {
        // Two entries in current 90-day window (day -50 and day -10), one in prior 90-day window (day -120).
        let cur_early = make_entry(
            "2026-10-18 10:00",
            "Slack",
            "alpha beta gamma delta epsilon",
            "alpha beta gamma delta epsilon",
            5.0,
        );
        let cur_recent = make_entry(
            "2026-11-27 10:00",
            "Slack",
            "zeta eta theta iota kappa",
            "zeta eta theta iota kappa",
            5.0,
        );
        let prev_win = make_entry(
            "2026-08-09 10:00",
            "Slack",
            "one two three four five",
            "one two three four five",
            5.0,
        );
        let snap = compute_insights_with_options(
            &[prev_win, cur_early, cur_recent.clone()],
            MeetingStats::default(),
            None,
            "2026-12-07 12:00",
            0,
            InsightsComputeOptions {
                window_days: Some(90),
                ..Default::default()
            },
        );
        assert_eq!(snap.deltas.window_days, 90);
        assert_eq!(snap.active_days_in_window, 2);
        assert!(
            snap.deltas.words_pct.is_some_and(|p| (p - 100.0).abs() < 1.0),
            "expected +100% words_pct (10 vs 5) for 90d vs prior 90d, got {:?}",
            snap.deltas.words_pct
        );

        // Oversized window_days (> 3650) must clamp consistently across active_window_days,
        // in_window totals, and active_days_in_window.
        let very_old = make_entry(
            "2010-01-01 10:00",
            "Slack",
            "ancient entry beyond ten years",
            "ancient entry beyond ten years",
            5.0,
        );
        let clamped = compute_insights_with_options(
            &[very_old, cur_recent],
            MeetingStats::default(),
            None,
            "2026-12-07 12:00",
            0,
            InsightsComputeOptions {
                window_days: Some(10_000),
                ..Default::default()
            },
        );
        assert_eq!(clamped.active_window_days, Some(3650));
        assert_eq!(clamped.deltas.window_days, 3650);
        assert_eq!(clamped.total_dictations, 1);
        assert_eq!(clamped.active_days_in_window, 1);
    }
}
