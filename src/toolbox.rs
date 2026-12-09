//! Bounded, privacy-safe Toolbox cheat-sheet parser, Prompt Lab context builder,
//! and deterministic spoken-command postpass (`apply_commands`, 0 MB VRAM).

use crate::formatting;
use crate::project_context;
use crate::vibe_code;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

pub const MAX_TOOLBOX_FILE_BYTES: u64 = 32 * 1024;
pub const MAX_TOOLBOX_PROMPT_CHARS: usize = 3_200;
pub const MAX_TOOLBOX_COMMANDS: usize = 256;
pub const MAX_TRIGGER_WORDS: usize = 6;

const STARTER_TOOLBOX_MD: &str = r#"# My Tools, Plugins & Commands

## Antigravity Slash Commands
- `/plan` - Build a step-by-step plan before editing code
- `/grill-me` - Run an interactive Q&A interview to resolve design decisions
- `/goal` - Thorough long-running mode that keeps going until verified done
- `/boost` - Deep thinking, multi-perspective planning, and rigorous checks
- `/compact` - Summarize and free up conversation context window
- `/learn` - Save a correction or tricky setup as a permanent rule or skill
- `/teamwork` - Run a coordinated team of autonomous agents on a large project
- `/swarm` - Spawn a shared-board swarm of parallel workers
- `/schedule` - Set up a recurring cron job or one-shot timer
- `/browser` - Browse, test, or interact with live web apps in the browser pane
- `/storm` (say: "run storm") - Multi-perspective evidence-based deep research
- `/plugin` - Install, enable, or manage plugins
- `/ux-upgrade` - Audit app UX with 3 personas and build an interactive preview
- `/ponytail-review` - Hunt over-engineering and bloat in the current diff
- `/ponytail-audit` - Whole-repo scan for code to simplify or delete
- `/ponytail-debt` - List all `ponytail:` shortcuts/deferrals in the codebase
- `/ponytail-help` - Quick reference for ponytail commands

## Key Skills by Purpose
- **Planning & Delivery:** `feature-workflow` (auto Before/During/After flow), `brainstorming`, `writing-plans`, `executing-plans`, `subagent-driven-development`, `dispatching-parallel-agents`, `using-git-worktrees`, `verification-before-completion`
- **UI, Design & Motion:** `impeccable`, `apple-design`, `ui-ux-pro-max`, `considered-interface`, `design-taste-frontend`, `better-ui`, `animate`, `chalk-talk` (animated code/architecture walkthrough), `stageshow` (faux UI product demos), `openfilm` (web-based motion graphics)
- **Review & Minimalism:** `ponytail`, `requesting-code-review`, `receiving-code-review`, `project-review`
- **Debugging & Architecture:** `systematic-debugging`, `diagnosing-bugs`, `security-audit`, `graphify` (codebase knowledge graph), `repository-intelligence`
- **Research & Docs:** `last30days`, `dream-all` (cross-agent session reflection), `context7-mcp`, `retrieving-developer-knowledge`, `gemini-api-dev`, `gemini-live-api-dev`
- **Game Modding & Media:** `mod-any-game`, `game-recon`, `game-automation`, `reverse-engineering`, `asset-pipeline`, `fal-assets`, `watch`

## Connected MCP Servers
- `draftr` - Search dictations/meetings, manage tasks, scratchpad, insights, dictionary, snippets, and transforms
- `context7` - Fetch up-to-date official library and framework docs (`resolve-library-id`, `query-docs`)
- `anvil-ui` - Browse and install UI assets and theme tokens (`list_assets`, `get_asset`, `get_theme_tokens`)
- `gemini-api-docs` - Search official Gemini API & SDK docs (`gemini_search_docs`, `gemini_get_doc`)
"#;

static BACKTICK_SPAN_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"`([^`\r\n]{2,120})`").unwrap());
static SLASH_CMD_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^/[A-Za-z][A-Za-z0-9_-]{1,48}$").unwrap());
static SAY_HINT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\((?:say|triggers?)\s*:\s*([^)\r\n]+)\)").unwrap());
static SLASH_TOKEN_IN_TEXT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|[^A-Za-z0-9_/\\])(/[A-Za-z][A-Za-z0-9_-]{1,48})\b").unwrap());

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToolboxStats {
    pub commands_count: usize,
    pub chars_count: usize,
    pub truncated: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
struct ToolboxEntryLine {
    section: Option<String>,
    text: String,
    tokens: HashSet<String>,
}

#[derive(Clone, Debug, Default)]
pub struct ToolboxIndex {
    raw_scrubbed: String,
    trigger_map: HashMap<String, Option<String>>,
    max_trigger_words: usize,
    entries: Vec<ToolboxEntryLine>,
    stats: ToolboxStats,
}

pub fn starter_toolbox_path() -> PathBuf {
    crate::storage::data_dir().join("toolbox.md")
}

/// Atomically writes the starter `toolbox.md` file only when `path` does not already exist.
/// Returns `Ok(true)` if created, `Ok(false)` if an entry already existed.
pub fn write_starter_toolbox_if_missing(path: &Path) -> Result<bool, String> {
    if fs::symlink_metadata(path).is_ok() {
        return Ok(false);
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Could not create toolbox folder: {e}"))?;
        }
    }
    crate::storage::atomic_write(path, STARTER_TOOLBOX_MD.as_bytes())
        .map_err(|e| format!("Could not write starter toolbox file: {e}"))?;
    Ok(true)
}

fn error_index(msg: impl Into<String>) -> ToolboxIndex {
    ToolboxIndex {
        stats: ToolboxStats {
            error: Some(msg.into()),
            ..Default::default()
        },
        ..Default::default()
    }
}

fn normalize_trigger_phrase(raw: &str) -> Option<String> {
    let stripped = raw
        .trim()
        .trim_matches(|c: char| matches!(c, '"' | '\'' | '`' | '.' | ';'))
        .trim();
    if stripped.is_empty() {
        return None;
    }
    let words: Vec<String> = stripped
        .split(|c: char| c.is_whitespace() || c == '-' || c == '_')
        .filter(|s| !s.is_empty())
        .map(|w| w.to_ascii_lowercase())
        .collect();
    if words.is_empty() || words.len() > MAX_TRIGGER_WORDS {
        return None;
    }
    let joined = words.join(" ");
    if joined.chars().count() < 3 || vibe_code::is_all_function_stopwords(&words) {
        return None;
    }
    Some(joined)
}

fn parse_say_triggers(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    for caps in SAY_HINT_RE.captures_iter(line) {
        let Some(inner) = caps.get(1) else {
            continue;
        };
        for part in inner.as_str().split([',', ';']) {
            if let Some(norm) = normalize_trigger_phrase(part) {
                if !out.contains(&norm) {
                    out.push(norm);
                }
            }
        }
    }
    out
}

fn slash_command_triggers(cmd: &str) -> Vec<String> {
    let bare = cmd.trim_start_matches('/');
    let words: Vec<String> = bare
        .split(['-', '_'])
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase())
        .collect();
    // Prepending "slash " adds 1 word; allow up to MAX_TRIGGER_WORDS total.
    if words.is_empty() || words.len() + 1 > MAX_TRIGGER_WORDS {
        return Vec::new();
    }
    vec![format!("slash {}", words.join(" "))]
}

/// Fast path-only validation for UI saves so the GUI thread never synchronously parses `toolbox.md`.
pub fn validate_toolbox_file_path(raw: &str) -> Result<String, String> {
    let clean = raw.trim();
    if clean.is_empty() {
        return Err("Enter a Toolbox file path (e.g. toolbox.md).".into());
    }
    if project_context::is_disallowed_network_or_device_path(clean)
        || project_context::path_has_reserved_device_segment(clean)
    {
        return Err("Network or device paths are not supported for Toolbox files.".into());
    }
    let path = Path::new(clean);
    let meta = fs::symlink_metadata(path)
        .map_err(|_| "Toolbox file could not be found.".to_owned())?;
    if project_context::is_reparse_or_symlink(&meta) {
        return Err("Refusing symlink toolbox file.".into());
    }
    if !meta.is_file() {
        return Err("Select a file, not a folder.".into());
    }
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if project_context::is_sensitive_path(clean, &file_name) {
        return Err("Refusing sensitive credential or database file.".into());
    }
    let canon = fs::canonicalize(path)
        .map_err(|_| "Could not open toolbox file.".to_owned())?;
    let canon_display = project_context::normalize_display_path(&canon);
    if project_context::is_disallowed_network_or_device_path(&canon_display)
        || project_context::path_has_reserved_device_segment(&canon_display)
    {
        return Err("Network or device paths are not supported for Toolbox files.".into());
    }
    let canon_name = canon
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if project_context::is_sensitive_path(&canon_display, &canon_name) {
        return Err("Refusing sensitive credential or database file.".into());
    }
    Ok(canon_display)
}

fn insert_trigger(
    map: &mut HashMap<String, Option<String>>,
    trigger: &str,
    command: &str,
) {
    map.entry(trigger.to_owned())
        .and_modify(|slot| {
            if slot.as_deref() != Some(command) {
                *slot = None;
            }
        })
        .or_insert_with(|| Some(command.to_owned()));
}

impl ToolboxIndex {
    pub fn load_from_path(path: &Path) -> Self {
        let raw_str = path.to_string_lossy();
        if project_context::is_disallowed_network_or_device_path(&raw_str)
            || project_context::path_has_reserved_device_segment(&raw_str)
        {
            return error_index("Network or device paths are not supported for Toolbox files.");
        }
        let Ok(meta) = fs::symlink_metadata(path) else {
            return error_index("Toolbox file could not be found.");
        };
        if project_context::is_reparse_or_symlink(&meta) {
            return error_index("Refusing symlink toolbox file.");
        }
        if !meta.is_file() {
            return error_index("Select a file, not a folder.");
        }
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if project_context::is_sensitive_path(&raw_str, &file_name) {
            return error_index("Refusing sensitive credential or database file.");
        }
        let Ok(canon) = fs::canonicalize(path) else {
            return error_index("Could not open toolbox file.");
        };
        let canon_display = project_context::normalize_display_path(&canon);
        if project_context::is_disallowed_network_or_device_path(&canon_display)
            || project_context::path_has_reserved_device_segment(&canon_display)
        {
            return error_index("Network or device paths are not supported for Toolbox files.");
        }
        let canon_name = canon
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if project_context::is_sensitive_path(&canon_display, &canon_name) {
            return error_index("Refusing sensitive credential or database file.");
        }

        let Ok(mut file) = File::open(&canon) else {
            return error_index("Could not open toolbox file.");
        };
        // Read a 4 KiB lookahead beyond MAX_TOOLBOX_FILE_BYTES and scrub secrets BEFORE truncating
        // so API keys / PEM blocks straddling the 32 KiB cap are never sliced in half.
        const SCRUB_LOOKAHEAD_BYTES: u64 = 4 * 1024;
        let mut buf = Vec::with_capacity((MAX_TOOLBOX_FILE_BYTES as usize).min(8192));
        if file
            .by_ref()
            .take(MAX_TOOLBOX_FILE_BYTES + SCRUB_LOOKAHEAD_BYTES + 1)
            .read_to_end(&mut buf)
            .is_err()
        {
            return error_index("Could not read toolbox file.");
        }
        let probe_len = buf.len().min(512);
        if buf[..probe_len].contains(&0) {
            return error_index("Toolbox file appears to be binary.");
        }

        let truncated = buf.len() as u64 > MAX_TOOLBOX_FILE_BYTES;
        let raw = String::from_utf8_lossy(&buf).into_owned();
        let mut raw_scrubbed = project_context::scrub_root_paths(
            &project_context::scrub_inline_secrets(&raw),
            "",
            "",
        )
        .replace("\r\n", "\n")
        .replace('\r', "\n");
        if raw_scrubbed.len() > MAX_TOOLBOX_FILE_BYTES as usize {
            let mut cap = MAX_TOOLBOX_FILE_BYTES as usize;
            while cap > 0 && !raw_scrubbed.is_char_boundary(cap) {
                cap -= 1;
            }
            raw_scrubbed.truncate(cap);
        }

        let mut commands_count = 0usize;
        let mut trigger_map: HashMap<String, Option<String>> = HashMap::new();
        let mut max_trigger_words = 0usize;
        let mut entries = Vec::new();
        let mut current_section: Option<String> = None;
        let mut in_fence = false;

        for raw_line in raw_scrubbed.lines() {
            let trimmed = raw_line.trim();
            if trimmed.starts_with("```") {
                in_fence = !in_fence;
                continue;
            }
            if in_fence || trimmed.is_empty() {
                continue;
            }
            if trimmed.starts_with('#') {
                current_section = Some(trimmed.to_owned());
                continue;
            }

            let tokens: HashSet<String> = project_context::extract_query_tokens(trimmed)
                .into_iter()
                .collect();
            entries.push(ToolboxEntryLine {
                section: current_section.clone(),
                text: trimmed.to_owned(),
                tokens,
            });

            if commands_count >= MAX_TOOLBOX_COMMANDS {
                continue;
            }

            let first_span = BACKTICK_SPAN_RE
                .captures(trimmed)
                .and_then(|c| c.get(1))
                .map(|m| m.as_str().trim());
            let say_triggers = parse_say_triggers(trimmed);

            if let Some(cmd) = first_span {
                let is_slash = SLASH_CMD_RE.is_match(cmd);
                if is_slash || !say_triggers.is_empty() {
                    let mut triggers = if is_slash {
                        slash_command_triggers(cmd)
                    } else {
                        Vec::new()
                    };
                    for t in say_triggers {
                        if !triggers.contains(&t) {
                            triggers.push(t);
                        }
                    }
                    if !triggers.is_empty() {
                        for t in &triggers {
                            max_trigger_words =
                                max_trigger_words.max(t.split_whitespace().count());
                            insert_trigger(&mut trigger_map, t, cmd);
                        }
                        commands_count += 1;
                    }
                }
            }
        }

        let chars_count = raw_scrubbed.chars().count();
        let stats = ToolboxStats {
            commands_count,
            chars_count,
            truncated,
            error: None,
        };

        Self {
            raw_scrubbed,
            trigger_map,
            max_trigger_words,
            entries,
            stats,
        }
    }

    pub fn load_from_str_path(path: &str) -> Self {
        let trimmed = path.trim();
        if trimmed.is_empty() {
            return Self::default();
        }
        Self::load_from_path(Path::new(trimmed))
    }

    pub fn is_empty(&self) -> bool {
        self.raw_scrubbed.trim().is_empty()
    }

    pub fn stats(&self) -> ToolboxStats {
        self.stats.clone()
    }

    /// Rewrites unambiguous spoken command phrases (e.g. `"slash plan"` -> `"/plan"`,
    /// `"grill me"` -> `"/grill-me"`, `"run locked tests"` -> `"cargo test --locked"`).
    pub fn apply_commands(&self, text: &str) -> (String, u32) {
        if text.is_empty()
            || text.len() > 2_000_000
            || self.max_trigger_words == 0
            || self.trigger_map.is_empty()
        {
            return (text.to_owned(), 0);
        }

        let mut protected = formatting::collect_protected_ranges(text);
        for caps in SLASH_TOKEN_IN_TEXT_RE.captures_iter(text) {
            if let Some(m) = caps.get(1) {
                protected.push((m.start(), m.end()));
            }
        }
        protected.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

        let tokens = tokenize_words(text);
        if tokens.is_empty() {
            return (text.to_owned(), 0);
        }

        let mut out = String::with_capacity(text.len() + 16);
        let mut cursor = 0usize;
        let mut i = 0usize;
        let mut replacements = 0u32;

        while i < tokens.len() {
            let start = tokens[i].start;
            let mut matched: Option<(usize, usize, &str)> = None;
            let max_end_idx = (i + self.max_trigger_words).min(tokens.len());

            for end_idx in ((i + 1)..=max_end_idx).rev() {
                let end = tokens[end_idx - 1].end;
                let mut gaps_ok = true;
                for k in i..(end_idx - 1) {
                    let gap = &text[tokens[k].end..tokens[k + 1].start];
                    if gap.is_empty()
                        || gap.contains(['\n', '\r'])
                        || !gap.chars().all(|c| c == ' ' || c == '\t' || c == '-')
                    {
                        gaps_ok = false;
                        break;
                    }
                }
                if !gaps_ok {
                    continue;
                }
                if formatting::is_protected_span(text, &protected, start, end)
                    || !formatting::has_whole_word_boundaries(text, start, end)
                {
                    continue;
                }
                if text[..start]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c == '-' || c == '@')
                    || text[end..].starts_with('-')
                {
                    continue;
                }
                let phrase = tokens[i..end_idx]
                    .iter()
                    .map(|t| t.lower.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                if let Some(Some(cmd)) = self.trigger_map.get(&phrase) {
                    if &text[start..end] == cmd {
                        continue;
                    }
                    matched = Some((end_idx, end, cmd.as_str()));
                    break;
                }
            }

            if let Some((next_i, span_end, cmd)) = matched {
                out.push_str(&text[cursor..start]);
                out.push_str(cmd);
                cursor = span_end;
                replacements = replacements.saturating_add(1);
                i = next_i;
            } else {
                i += 1;
            }
        }
        out.push_str(&text[cursor..]);
        (out, replacements)
    }

    /// Selects and formats toolbox lines relevant to `draft`, `gaps`, and `note` within `max_chars`.
    pub fn build_for_draft(
        &self,
        draft: &str,
        gaps: &[String],
        note: &str,
        max_chars: usize,
    ) -> String {
        if max_chars < 180 || self.stats.error.is_some() || self.is_empty() {
            return String::new();
        }
        let budget = max_chars.min(MAX_TOOLBOX_PROMPT_CHARS);
        let trimmed_raw = self.raw_scrubbed.trim();
        if trimmed_raw.chars().count() <= budget {
            return trimmed_raw.to_owned();
        }

        let mut query = String::new();
        query.push_str(draft);
        if !gaps.is_empty() {
            query.push('\n');
            query.push_str(&gaps.join("\n"));
        }
        if !note.trim().is_empty() {
            query.push('\n');
            query.push_str(note);
        }
        let query_lower = query.to_ascii_lowercase();
        let query_tokens: HashSet<String> = project_context::extract_query_tokens(&query)
            .into_iter()
            .collect();

        let mut scored: Vec<(usize, u32)> = self
            .entries
            .iter()
            .enumerate()
            .map(|(idx, entry)| {
                let mut score = 0u32;
                for qt in &query_tokens {
                    if entry.tokens.contains(qt) {
                        score = score.saturating_add(3);
                    }
                }
                let entry_lower = entry.text.to_ascii_lowercase();
                if query_tokens.iter().any(|qt| entry_lower.contains(qt)) {
                    score = score.saturating_add(1);
                }
                if let Some(span) = BACKTICK_SPAN_RE
                    .captures(&entry_lower)
                    .and_then(|c| c.get(1))
                    .map(|m| m.as_str())
                {
                    if query_lower.contains(span) {
                        score = score.saturating_add(8);
                    }
                }
                (idx, score)
            })
            .collect();

        scored.sort_by(|(ia, sa), (ib, sb)| sb.cmp(sa).then_with(|| ia.cmp(ib)));

        let mut chosen_indices: Vec<usize> = Vec::new();
        let mut used_chars = 0usize;
        let mut seen_sections: HashSet<&str> = HashSet::new();

        for (idx, _) in scored {
            let entry = &self.entries[idx];
            let sec_chars = entry
                .section
                .as_deref()
                .filter(|s| !seen_sections.contains(*s))
                .map_or(0, |s| s.chars().count() + 1);
            let line_chars = entry.text.chars().count() + 1;
            if !chosen_indices.is_empty() && used_chars + sec_chars + line_chars > budget {
                continue;
            }
            if let Some(sec) = entry.section.as_deref() {
                seen_sections.insert(sec);
            }
            used_chars += sec_chars + line_chars;
            chosen_indices.push(idx);
            if used_chars >= budget.saturating_sub(40) {
                break;
            }
        }

        chosen_indices.sort_unstable();
        let mut out_lines = Vec::new();
        let mut last_section: Option<&str> = None;
        for idx in chosen_indices {
            let entry = &self.entries[idx];
            if let Some(sec) = entry.section.as_deref() {
                if last_section != Some(sec) {
                    if !out_lines.is_empty() {
                        out_lines.push(String::new());
                    }
                    out_lines.push(sec.to_owned());
                    last_section = Some(sec);
                }
            }
            out_lines.push(entry.text.clone());
        }

        project_context::truncate_chars_clean(&out_lines.join("\n"), budget)
    }
}

struct WordTok {
    start: usize,
    end: usize,
    lower: String,
}

fn tokenize_words(text: &str) -> Vec<WordTok> {
    let mut out = Vec::new();
    let mut i = 0usize;
    let bytes = text.as_bytes();
    while i < bytes.len() {
        let ch = text[i..].chars().next().unwrap();
        if ch.is_alphanumeric() || ch == '_' {
            let start = i;
            i += ch.len_utf8();
            while i < bytes.len() {
                let c = text[i..].chars().next().unwrap();
                if c.is_alphanumeric() || c == '_' {
                    i += c.len_utf8();
                } else {
                    break;
                }
            }
            out.push(WordTok {
                start,
                end: i,
                lower: text[start..i].to_ascii_lowercase(),
            });
        } else {
            i += ch.len_utf8();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "draftr-toolbox-test-{label}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn rejects_directory_missing_sensitive_and_binary_files() {
        let dir = make_temp_dir("invalid");

        let dir_idx = ToolboxIndex::load_from_path(&dir);
        assert!(dir_idx.is_empty());
        assert!(dir_idx.stats().error.is_some());

        let missing = ToolboxIndex::load_from_path(&dir.join("missing.md"));
        assert!(missing.is_empty());
        assert!(missing.stats().error.is_some());

        let env_path = dir.join(".env");
        fs::write(&env_path, "OPENAI_API_KEY=sk-proj-1234567890abcdef1234").unwrap();
        let env_idx = ToolboxIndex::load_from_path(&env_path);
        assert!(env_idx.is_empty());
        assert!(env_idx.stats().error.is_some());

        let bin_path = dir.join("toolbox.bin");
        fs::write(&bin_path, b"hello\x00world").unwrap();
        let bin_idx = ToolboxIndex::load_from_path(&bin_path);
        assert!(bin_idx.is_empty());
        assert!(bin_idx.stats().error.is_some());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn scrubs_secrets_and_local_home_paths() {
        let dir = make_temp_dir("scrub");
        let path = dir.join("toolbox.md");
        fs::write(
            &path,
            "# Tools\n- `/plan` - See C:\\Users\\alice\\secret-notes\\plan.md and sk-proj-abcdef1234567890abcdef\n",
        )
        .unwrap();

        let idx = ToolboxIndex::load_from_path(&path);
        assert!(idx.stats().error.is_none());
        let rendered = idx.build_for_draft("help me plan", &[], "", 2_000);
        assert!(!rendered.contains("sk-proj-"));
        assert!(rendered.contains("[REDACTED]"));
        assert!(!rendered.contains(r"C:\Users\alice"));
        assert!(rendered.contains("[HOME]"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rewrites_slash_commands_and_say_triggers_safely() {
        let dir = make_temp_dir("rewrite");
        let path = dir.join("toolbox.md");
        fs::write(
            &path,
            "# Commands\n\
             - `/plan` - Step by step planning\n\
             - `/grill-me` - Interactive interview\n\
             - `/storm` (say: \"deep research\") - Deep research\n\
             - `cargo test --locked` (say: \"run locked tests\") - Verification\n",
        )
        .unwrap();

        let idx = ToolboxIndex::load_from_path(&path);
        assert_eq!(idx.stats().commands_count, 4);

        let (safe_prose, c_safe) = idx.apply_commands("We need a plan for tomorrow.");
        assert_eq!(safe_prose, "We need a plan for tomorrow.");
        assert_eq!(c_safe, 0);

        let (explicit_slash, c_slash) = idx.apply_commands("Run slash plan on this.");
        assert_eq!(explicit_slash, "Run /plan on this.");
        assert_eq!(c_slash, 1);

        let (multi, c_multi) =
            idx.apply_commands("Use slash grill me, deep research, and run locked tests.");
        assert_eq!(
            multi,
            "Use /grill-me, /storm, and cargo test --locked."
        );
        assert_eq!(c_multi, 3);

        let (prot, c_prot) =
            idx.apply_commands("Keep `slash grill me` and \"do not slash grill me\" and /grill-me and ux-upgrade-v2 and @slash grill me and https://example.com/grill-me.");
        assert_eq!(
            prot,
            "Keep `slash grill me` and \"do not slash grill me\" and /grill-me and ux-upgrade-v2 and @slash grill me and https://example.com/grill-me."
        );
        assert_eq!(c_prot, 0);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_network_paths_and_hyphenated_say_triggers_match() {
        let unc = ToolboxIndex::load_from_str_path(r"\\server\share\toolbox.md");
        assert!(unc.stats().error.is_some());

        let dir = make_temp_dir("hyphen-say");
        let path = dir.join("toolbox.md");
        fs::write(&path, "- `/storm` (say: \"deep-dive\") - Research\n").unwrap();
        let idx = ToolboxIndex::load_from_path(&path);
        let (out, c) = idx.apply_commands("Run a deep dive on this.");
        assert_eq!(out, "Run a /storm on this.");
        assert_eq!(c, 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ambiguous_triggers_are_skipped_without_guessing() {
        let dir = make_temp_dir("ambiguous");
        let path = dir.join("toolbox.md");
        fs::write(
            &path,
            "- `/storm` (say: \"check it\") - Research\n\
             - `/ponytail-review` (say: \"check it\") - Review\n",
        )
        .unwrap();

        let idx = ToolboxIndex::load_from_path(&path);
        assert_eq!(idx.stats().commands_count, 2);
        let (out, count) = idx.apply_commands("Please check it now.");
        assert_eq!(out, "Please check it now.");
        assert_eq!(count, 0);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn build_for_draft_ranks_relevant_sections_under_tight_budget() {
        let dir = make_temp_dir("budget");
        let path = dir.join("toolbox.md");
        let filler_lines: String = (0..30)
            .map(|i| format!("- `/extra-{i}` - Unrelated utility number {i} for miscellaneous tasks\n"))
            .collect();
        let body = format!(
            "# Tools\n\
             ## Planning\n\
             - `/grill-me` - Interview to resolve architecture decisions\n\
             ## Miscellaneous\n\
             {filler_lines}\
             ## Testing\n\
             - `cargo test --locked` - Run Rust unit test suite\n"
        );
        fs::write(&path, body).unwrap();

        let idx = ToolboxIndex::load_from_path(&path);
        assert!(idx.build_for_draft("cargo test", &[], "", 100).is_empty());

        let tight = idx.build_for_draft("Run cargo test --locked for Rust", &[], "", 320);
        assert!(tight.chars().count() <= 320);
        assert!(tight.contains("cargo test --locked"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_starter_toolbox_if_missing_creates_once_and_preserves_existing() {
        let dir = make_temp_dir("starter");
        let path = dir.join("toolbox.md");

        assert!(write_starter_toolbox_if_missing(&path).unwrap());
        let first = fs::read_to_string(&path).unwrap();
        assert!(first.contains("/grill-me"));

        fs::write(&path, "custom user toolbox").unwrap();
        assert!(!write_starter_toolbox_if_missing(&path).unwrap());
        assert_eq!(fs::read_to_string(&path).unwrap(), "custom user toolbox");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn truncated_pem_private_key_past_32kib_is_redacted() {
        let dir = make_temp_dir("pem_32k");
        let path = dir.join("toolbox.md");
        let mut body = String::from("# Tools\n- `/deploy` - Deploy service\n");
        while body.len() < 32_500 {
            body.push_str("Notes padding line for toolbox budget testing.\n");
        }
        body.push_str("-----BEGIN PRIVATE KEY-----\n");
        for i in 1..=20 {
            body.push_str(&format!("TRUNCATED_TOOLBOX_SECRET_{i:02}_ABCDEF\n"));
        }
        body.push_str("-----END PRIVATE KEY-----\n");
        fs::write(&path, body).unwrap();

        let idx = ToolboxIndex::load_from_path(&path);
        let ctx = idx.build_for_draft("deploy service", &[], "", 4_000);
        assert!(
            !ctx.contains("TRUNCATED_TOOLBOX_SECRET_"),
            "toolbox context leaked truncated PEM key:\n{ctx}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn f13_slice1_toolbox_dos_boundary_scrub_and_explicit_slash_triggers() {
        let dos_idx = ToolboxIndex::load_from_path(Path::new(r"C:\dev\CON.md"));
        assert!(dos_idx.stats().error.is_some());

        let dir = make_temp_dir("f13_slice1");
        let path = dir.join("toolbox.md");
        let mut body = String::from(
            "# Commands\n\
             - `/grill-me` - Interview\n\
             - `/a-b-c-d-e` - Five word slash command\n",
        );
        while body.len() < (MAX_TOOLBOX_FILE_BYTES as usize - 10) {
            body.push_str("Notes padding line for toolbox boundary test.\n");
        }
        body.truncate(MAX_TOOLBOX_FILE_BYTES as usize - 10);
        body.push(' ');
        let tok = format!("{}{}", "sk-proj-", "K".repeat(24));
        body.push_str(&tok);
        body.push('\n');
        fs::write(&path, &body).unwrap();

        let idx = ToolboxIndex::load_from_path(&path);
        assert!(idx.stats().truncated);
        assert!(
            !idx.raw_scrubbed.contains("sk-proj-"),
            "token straddling 32 KiB cap must be redacted before truncation"
        );

        // Bare prose must NOT trigger `/grill-me`; explicit `slash grill me` and 5-word `slash a b c d e` must.
        let (prose, c_prose) = idx.apply_commands("Please do not grill me today.");
        assert_eq!(prose, "Please do not grill me today.");
        assert_eq!(c_prose, 0);

        let (explicit, c_exp) = idx.apply_commands("Run slash grill me and slash a b c d e.");
        assert_eq!(explicit, "Run /grill-me and /a-b-c-d-e.");
        assert_eq!(c_exp, 2);

        // Starter toolbox must not map ordinary prose "deep research" -> "/storm".
        let starter_path = dir.join("starter.md");
        write_starter_toolbox_if_missing(&starter_path).unwrap();
        let starter_idx = ToolboxIndex::load_from_path(&starter_path);
        let (s_out, s_cnt) = starter_idx.apply_commands("We need deep research on pricing.");
        assert_eq!(s_out, "We need deep research on pricing.");
        assert_eq!(s_cnt, 0);

        let _ = fs::remove_dir_all(&dir);
    }
}
