//! Pure-Rust local Insights analytics engine & PNG blueprint share-card renderer.
//!
//! Computes single-pass KPIs, typing time saved (vs. 40 WPM baseline), streaks,
//! 16-week (112-day) quantile activity heatmaps, per-category app usage, local
//! personal WPM percentile, and raw-vs-cleaned correction counts directly from
//! `HistoryEntry` and `MeetingNote` records with 0 MB VRAM and zero network calls.

use crate::formatting;
use crate::meeting::MeetingNote;
use crate::storage::HistoryEntry;
use crate::voice_profile::VoiceProfile;
use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Standard average typing baseline used to estimate time saved by voice dictation.
pub const TYPING_BASELINE_WPM: f64 = 40.0;
/// Number of calendar weeks in the Insights activity heatmap (`Sun..Sat` aligned).
pub const HEATMAP_WEEKS: usize = 16;
/// Maximum number of days displayed in the 16-week activity heatmap (`16 * 7`).
pub const HEATMAP_DAYS_16W: usize = HEATMAP_WEEKS * 7;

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

/// Classify an application name with an optional transient browser window title.
pub fn classify_app_with_title(app_name: &str, browser_title: Option<&str>) -> AppCategory {
    if crate::app_tone::is_browser_app(app_name) {
        if let Some(title) = browser_title {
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
}

/// Complete single-pass Insights analytics snapshot.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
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
    pub total_apps_used: u32,
    pub app_categories: Vec<CategoryUsage>,
    pub heatmap_16w: Vec<HeatmapCell>,
    pub words_corrected: u64,
    pub dictionary_fixes: u64,
    pub meeting_count: u64,
    pub meeting_minutes: f64,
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

/// Deterministically estimate how many word-level corrections/fillers occurred between
/// `raw` and `cleaned` when explicit `HistoryEntry.fixes` telemetry is unavailable.
pub fn estimate_entry_corrections(raw: &str, cleaned: &str) -> u32 {
    if raw.trim().is_empty() || cleaned.trim().is_empty() || raw.trim() == cleaned.trim() {
        return 0;
    }
    let raw_words = normalized_words(raw);
    let clean_words = normalized_words(cleaned);
    if raw_words.is_empty() {
        return 0;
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

    // Count non-filler token additions/removals (symmetric delta / 2 approximates substitutions + edits).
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

    fillers_removed.saturating_add(word_edits)
}

/// Compute Insights using the current system wall-clock timestamp.
pub fn compute_insights_now(
    entries: &[HistoryEntry],
    meetings: &[MeetingNote],
    fixes_override: Option<&FixesOverride>,
) -> InsightsSnapshot {
    let (when, unix) = crate::storage::now_stamp();
    compute_insights(
        entries,
        MeetingStats::from_notes(meetings),
        fixes_override,
        &when,
        unix,
    )
}

/// Compute a complete [`InsightsSnapshot`] in a single pass over `entries` anchored at `(now_when, now_unix)`.
pub fn compute_insights(
    entries: &[HistoryEntry],
    meeting_stats: MeetingStats,
    fixes_override: Option<&FixesOverride>,
    now_when: &str,
    now_unix: u64,
) -> InsightsSnapshot {
    let today_days = parse_local_stamp(now_when, now_unix)
        .map(|s| s.days_since_epoch)
        .unwrap_or_else(|| (now_unix / 86_400) as i64);

    let mut total_words: u64 = 0;
    let mut total_dictations: u64 = 0;
    let mut total_seconds: f64 = 0.0;
    let mut words_corrected: u64 = 0;
    let mut dictionary_fixes_per_entry: u64 = 0;

    let mut unique_apps: HashSet<String> = HashSet::new();
    let mut daily_counts: BTreeMap<i64, (u64, u32)> = BTreeMap::new();
    let mut cat_acc: HashMap<AppCategory, (u64, u64, f64)> = HashMap::new();
    let mut session_wpms: Vec<f64> = Vec::new();
    let mut recent_7d_words: u64 = 0;
    let mut recent_7d_secs: f64 = 0.0;

    for (idx, entry) in entries.iter().enumerate() {
        let is_command = entry.kind == "command";
        let text = entry.text();
        let word_count = text.split_whitespace().count() as u64;

        let stamp = parse_local_stamp(&entry.when, entry.unix);
        if let Some(st) = stamp {
            if st.days_since_epoch > today_days {
                continue;
            }
        }

        // Fixes / corrections accounting: explicit override > persisted HistoryEntry.fixes > raw/cleaned estimate.
        if let Some(ov) = fixes_override.and_then(|f| f.per_entry.get(idx)) {
            words_corrected = words_corrected.saturating_add(u64::from(ov.0));
            dictionary_fixes_per_entry = dictionary_fixes_per_entry.saturating_add(u64::from(ov.1));
        } else if !is_command {
            if !entry.fixes.is_zero() {
                words_corrected = words_corrected.saturating_add(u64::from(entry.fixes.total()));
                dictionary_fixes_per_entry =
                    dictionary_fixes_per_entry.saturating_add(u64::from(entry.fixes.dictionary));
            } else {
                let est = estimate_entry_corrections(&entry.raw, &entry.cleaned);
                words_corrected = words_corrected.saturating_add(u64::from(est));
            }
        }

        if is_command {
            continue;
        }

        total_dictations = total_dictations.saturating_add(1);
        total_words = total_words.saturating_add(word_count);
        let secs = if entry.seconds.is_finite() && entry.seconds > 0.0 {
            f64::from(entry.seconds)
        } else {
            0.0
        };
        total_seconds += secs;

        // Track per-session WPM for qualifying dictation sessions (>= 3 words, >= 1.5s)
        if word_count >= 3 && secs >= 1.5 {
            let wpm = (word_count as f64) * 60.0 / secs;
            if wpm.is_finite() && wpm > 0.0 && wpm <= 450.0 {
                session_wpms.push(wpm);
            }
        }

        let app_key = normalize_app_key(&entry.app_name);
        if !app_key.is_empty() {
            unique_apps.insert(app_key);
        }

        let cat = classify_app(&entry.app_name);
        let cat_entry = cat_acc.entry(cat).or_insert((0, 0, 0.0));
        cat_entry.0 = cat_entry.0.saturating_add(word_count);
        cat_entry.1 = cat_entry.1.saturating_add(1);
        cat_entry.2 += secs;

        if let Some(st) = stamp {
            let day_row = daily_counts.entry(st.days_since_epoch).or_insert((0, 0));
            day_row.0 = day_row.0.saturating_add(word_count);
            day_row.1 = day_row.1.saturating_add(1);

            if st.days_since_epoch >= today_days - 6 {
                recent_7d_words = recent_7d_words.saturating_add(word_count);
                recent_7d_secs += secs;
            }
        }
    }

    let dictionary_fixes = if dictionary_fixes_per_entry > 0 {
        dictionary_fixes_per_entry
    } else {
        fixes_override.map_or(0, |f| f.total_dictionary_hits)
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

    // Honest local personal WPM percentile: compare recent 7-day pace (or overall avg)
    // against the user's own historical session WPM distribution.
    let personal_wpm_percentile = if session_wpms.len() >= 2 {
        let target_wpm = if recent_7d_secs >= 3.0 && recent_7d_words > 0 {
            recent_7d_words as f64 * 60.0 / recent_7d_secs
        } else {
            avg_wpm_f64
        };
        let le_count = session_wpms.iter().filter(|&&w| w <= target_wpm + 1e-6).count();
        let pct = ((le_count as f64 / session_wpms.len() as f64) * 100.0).round();
        Some(pct.clamp(0.0, 100.0) as u8)
    } else {
        None
    };

    // Streaks and active days in last 30 days
    let (current_streak_days, longest_streak_days) = compute_streaks(&daily_counts, today_days);
    let active_days_last_30 = daily_counts
        .range((today_days - 29)..=today_days)
        .filter(|(_, &(words, dicts))| words > 0 || dicts > 0)
        .count() as u32;

    // 16-week (112-day) heatmap with quantile levels 0..=4
    let heatmap_16w = build_heatmap_16w(&daily_counts, today_days);

    // Category usage sorted by words descending, then enum order
    let mut app_categories: Vec<CategoryUsage> = cat_acc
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
    app_categories.sort_by(|a, b| {
        b.words
            .cmp(&a.words)
            .then_with(|| b.dictations.cmp(&a.dictations))
            .then_with(|| a.category.cmp(&b.category))
    });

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
        total_apps_used: unique_apps.len() as u32,
        app_categories,
        heatmap_16w,
        words_corrected,
        dictionary_fixes,
        meeting_count: meeting_stats.meeting_count,
        meeting_minutes: meeting_stats.meeting_minutes,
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

    // 4. Header: Brand + Archetype pill
    draw_text(&mut img, 40, 38, "DRAFTR", 3, fg);
    draw_text(&mut img, 160, 45, "// VOICE INSIGHTS", 2, accent);

    let arch_text = profile.archetype.label().to_ascii_uppercase();
    let pill_w = ((arch_text.len() as u32) * 12 + 28).min(340);
    let pill_x = W - 40 - pill_w;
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
    let pace_line = format!(
        "TIER: {}  |  ACTIVE 30D: {}",
        snapshot.wpm_tier.label().to_ascii_uppercase(),
        snapshot.active_days_last_30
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
}
