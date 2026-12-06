//! Deterministic voice snippet validation and spoken-trigger expansion.

use regex::Regex;
use serde::{Deserialize, Serialize};

/// Maximum allowed length (in Unicode scalar values) for a snippet trigger or expansion.
pub const MAX_SNIPPET_LEN: usize = 4000;
/// Maximum allowed length (in Unicode scalar values) for a snippet category label.
pub const MAX_SNIPPET_CATEGORY_LEN: usize = 64;
/// Maximum number of saved voice snippets allowed in `Settings.snippets`.
pub const MAX_SNIPPETS: usize = 200;

/// Output formatting mode for a voice snippet expansion.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SnippetFormat {
    #[default]
    Plain,
    Markdown,
    RichHtml,
}

impl SnippetFormat {
    fn is_plain(&self) -> bool {
        matches!(self, Self::Plain)
    }
}

fn default_true() -> bool {
    true
}

fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

fn is_zero_u64(v: &u64) -> bool {
    *v == 0
}

fn is_true(v: &bool) -> bool {
    *v
}

/// A spoken trigger phrase and the text it expands into.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Snippet {
    pub trigger: String,
    pub expansion: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub category: String,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub use_count: u32,
    #[serde(default, skip_serializing_if = "SnippetFormat::is_plain")]
    pub format: SnippetFormat,
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub created_unix: u64,
}

impl Default for Snippet {
    fn default() -> Self {
        Self {
            trigger: String::new(),
            expansion: String::new(),
            category: String::new(),
            use_count: 0,
            format: SnippetFormat::Plain,
            enabled: true,
            created_unix: 0,
        }
    }
}

/// Runtime context supplied when expanding dynamic snippet variables (`{{date}}`, `{{clipboard}}`, etc.).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SnippetContext {
    pub clipboard: Option<String>,
    pub app_name: Option<String>,
    /// Local wall-clock time as `(year, month 1..=12, day 1..=31, hour 0..=23, minute 0..=59, second 0..=59)`.
    pub now_local: Option<(i32, u32, u32, u32, u32, u32)>,
}

/// Detailed result of expanding spoken snippets in an utterance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnippetResult {
    pub text: String,
    pub matched: bool,
    pub standalone: bool,
}

/// Extended snippet expansion result including match statistics and optional safe HTML for `CF_HTML` pasting.
#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnippetExpandResult {
    pub text: String,
    pub html: Option<String>,
    pub matched: bool,
    pub standalone: bool,
    pub count: u32,
    pub matched_indices: Vec<usize>,
}

/// Returns `true` if two snippet triggers are equivalent after collapsing whitespace
/// and Unicode case-folding to lowercase.
pub fn triggers_equal(a: &str, b: &str) -> bool {
    let mut ia = a.split_whitespace();
    let mut ib = b.split_whitespace();
    loop {
        match (ia.next(), ib.next()) {
            (Some(wa), Some(wb)) => {
                if wa.to_lowercase() != wb.to_lowercase() {
                    return false;
                }
            }
            (None, None) => return true,
            _ => return false,
        }
    }
}

/// Validates and normalizes a voice snippet definition.
///
/// Trims and collapses internal whitespace in `trigger` and rejects empty triggers,
/// empty/whitespace-only expansions, NUL bytes, or values longer than [`MAX_SNIPPET_LEN`] chars.
pub fn validate_snippet(trigger: &str, expansion: &str) -> Result<Snippet, String> {
    if trigger.contains('\0') || expansion.contains('\0') {
        return Err("Snippets cannot contain NUL bytes.".into());
    }
    let trigger = trigger.split_whitespace().collect::<Vec<_>>().join(" ");
    if trigger.is_empty() {
        return Err("Snippet trigger cannot be empty.".into());
    }
    if expansion.trim().is_empty() {
        return Err("Snippet expansion cannot be empty.".into());
    }
    if trigger.chars().count() > MAX_SNIPPET_LEN {
        return Err(format!(
            "Snippet trigger is too long (maximum {MAX_SNIPPET_LEN} characters)."
        ));
    }
    if expansion.chars().count() > MAX_SNIPPET_LEN {
        return Err(format!(
            "Snippet expansion is too long (maximum {MAX_SNIPPET_LEN} characters)."
        ));
    }
    Ok(Snippet {
        trigger,
        expansion: expansion.to_owned(),
        ..Default::default()
    })
}

/// Validates and normalizes a snippet category label (trims, rejects NUL/control chars,
/// and enforces [`MAX_SNIPPET_CATEGORY_LEN`]).
pub fn validate_snippet_category(category: &str) -> Result<String, String> {
    if category.contains('\0') {
        return Err("Snippet category cannot contain NUL bytes.".into());
    }
    if category.chars().any(char::is_control) {
        return Err("Snippet category cannot contain control characters.".into());
    }
    let trimmed = category.trim();
    if trimmed.chars().count() > MAX_SNIPPET_CATEGORY_LEN {
        return Err(format!(
            "Snippet category is too long (maximum {MAX_SNIPPET_CATEGORY_LEN} characters)."
        ));
    }
    Ok(trimmed.to_owned())
}

/// Validates, deduplicates, and appends a new snippet to `snippets`, enforcing [`MAX_SNIPPETS`].
pub fn add_snippet(
    snippets: &mut Vec<Snippet>,
    trigger: &str,
    expansion: &str,
    category: &str,
    format: SnippetFormat,
) -> Result<(), String> {
    let mut snippet = validate_snippet(trigger, expansion)?;
    let cat = validate_snippet_category(category)?;
    if snippets
        .iter()
        .any(|existing| triggers_equal(&existing.trigger, &snippet.trigger))
    {
        return Err(format!(
            "A snippet for “{}” already exists.",
            snippet.trigger
        ));
    }
    if snippets.len() >= MAX_SNIPPETS {
        return Err(format!("You can save up to {MAX_SNIPPETS} snippets."));
    }
    snippet.category = cat;
    snippet.format = format;
    snippet.enabled = true;
    snippet.created_unix = crate::storage::now_stamp().1;
    snippets.push(snippet);
    Ok(())
}

fn current_local_tuple() -> (i32, u32, u32, u32, u32, u32) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::GetLocalTime;
        let mut t = unsafe { std::mem::zeroed() };
        unsafe { GetLocalTime(&mut t) };
        (
            i32::from(t.wYear),
            u32::from(t.wMonth),
            u32::from(t.wDay),
            u32::from(t.wHour),
            u32::from(t.wMinute),
            u32::from(t.wSecond),
        )
    }
    #[cfg(not(windows))]
    {
        (1970, 1, 1, 0, 0, 0)
    }
}

fn month_short_name(month: u32) -> &'static str {
    match month {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        12 => "Dec",
        _ => "",
    }
}

fn weekday_name(year: i32, month: u32, day: u32) -> &'static str {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    const NAMES: [&str; 7] = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return "";
    }
    let y = if month < 3 { year - 1 } else { year };
    let idx = (y
        + y.div_euclid(4)
        - y.div_euclid(100)
        + y.div_euclid(400)
        + T[(month - 1) as usize]
        + day as i32)
        .rem_euclid(7) as usize;
    NAMES[idx]
}

/// Deterministically resolves dynamic snippet variables (`{{date}}`, `{{date_long}}`, `{{time}}`,
/// `{{weekday}}`, `{{clipboard}}`, `{{app}}`) in a single non-recursive pass.
///
/// Unknown `{{...}}` placeholders are preserved verbatim, and substituted values (such as
/// clipboard content) are never re-parsed for template variables.
pub fn expand_template(template: &str, ctx: &SnippetContext) -> String {
    if !template.contains("{{") {
        return template.to_owned();
    }

    let mut cached_now: Option<(i32, u32, u32, u32, u32, u32)> = ctx.now_local;
    let mut get_now = || -> (i32, u32, u32, u32, u32, u32) {
        *cached_now.get_or_insert_with(current_local_tuple)
    };

    let mut out = String::with_capacity(template.len() + 32);
    let mut cursor = 0usize;
    while let Some(rel_open) = template[cursor..].find("{{") {
        let open = cursor + rel_open;
        out.push_str(&template[cursor..open]);
        let after_open = open + 2;
        let Some(rel_close) = template[after_open..].find("}}") else {
            out.push_str(&template[open..]);
            return out;
        };
        let close = after_open + rel_close;
        let key = template[after_open..close].trim();
        match key {
            "date" => {
                let (y, m, d, _, _, _) = get_now();
                out.push_str(&format!("{y:04}-{m:02}-{d:02}"));
            }
            "date_long" => {
                let (y, m, d, _, _, _) = get_now();
                let mon = month_short_name(m);
                if mon.is_empty() {
                    out.push_str(&format!("{y:04}-{m:02}-{d:02}"));
                } else {
                    out.push_str(&format!("{mon} {d}, {y:04}"));
                }
            }
            "time" => {
                let (_, _, _, h, min, _) = get_now();
                out.push_str(&format!("{h:02}:{min:02}"));
            }
            "weekday" => {
                let (y, m, d, _, _, _) = get_now();
                out.push_str(weekday_name(y, m, d));
            }
            "clipboard" => {
                if let Some(clip) = ctx.clipboard.as_deref() {
                    out.push_str(clip);
                }
            }
            "app" => {
                if let Some(app) = ctx.app_name.as_deref() {
                    out.push_str(app);
                }
            }
            _ => {
                out.push_str(&template[open..close + 2]);
            }
        }
        cursor = close + 2;
    }
    out.push_str(&template[cursor..]);
    out
}

fn push_escaped_html_char(out: &mut String, ch: char) {
    match ch {
        '&' => out.push_str("&amp;"),
        '<' => out.push_str("&lt;"),
        '>' => out.push_str("&gt;"),
        '"' => out.push_str("&quot;"),
        '\'' => out.push_str("&#39;"),
        _ => out.push(ch),
    }
}

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        push_escaped_html_char(&mut out, ch);
    }
    out
}

fn is_allowed_href(url: &str) -> bool {
    if url.is_empty()
        || url
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>' | '"' | '\''))
    {
        return false;
    }
    let lower = url.to_ascii_lowercase();
    if let Some(rest) = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
    {
        !rest.is_empty()
    } else if let Some(rest) = lower.strip_prefix("mailto:") {
        !rest.is_empty()
    } else {
        false
    }
}

fn render_inline_html(line: &str, allow_links: bool) -> String {
    let mut out = String::with_capacity(line.len() + 16);
    let mut i = 0usize;
    while i < line.len() {
        let rest = &line[i..];

        // Markdown link: [label](url)
        if allow_links && rest.starts_with('[') {
            if let Some(close_bracket) = rest[1..].find(']') {
                let label_end = 1 + close_bracket;
                let label = &rest[1..label_end];
                if !label.is_empty() && !label.contains('[') && rest[label_end + 1..].starts_with('(') {
                    let url_start = label_end + 2;
                    if let Some(rel_close_paren) = rest[url_start..].find(')') {
                        let url = &rest[url_start..url_start + rel_close_paren];
                        if is_allowed_href(url) {
                            out.push_str("<a href=\"");
                            out.push_str(&escape_html(url));
                            out.push_str("\">");
                            out.push_str(&render_inline_html(label, false));
                            out.push_str("</a>");
                            i += url_start + rel_close_paren + 1;
                            continue;
                        }
                    }
                }
            }
        }

        // Bold: **text**
        if rest.starts_with("**") {
            if let Some(rel_close) = rest[2..].find("**") {
                if rel_close > 0 {
                    let inner = &rest[2..2 + rel_close];
                    out.push_str("<strong>");
                    out.push_str(&render_inline_html(inner, allow_links));
                    out.push_str("</strong>");
                    i += 2 + rel_close + 2;
                    continue;
                }
            }
        }

        // Italic: *text* (avoid matching ** or space-padded *)
        if rest.starts_with('*') && !rest.starts_with("**") {
            let after_open = &rest[1..];
            if !after_open.starts_with(|c: char| c.is_whitespace()) {
                if let Some(rel_close) = after_open.find('*') {
                    if rel_close > 0 {
                        let inner = &after_open[..rel_close];
                        if !inner.ends_with(|c: char| c.is_whitespace()) {
                            out.push_str("<em>");
                            out.push_str(&render_inline_html(inner, allow_links));
                            out.push_str("</em>");
                            i += 1 + rel_close + 1;
                            continue;
                        }
                    }
                }
            }
        }

        let ch = rest.chars().next().unwrap();
        push_escaped_html_char(&mut out, ch);
        i += ch.len_utf8();
    }
    out
}

/// Converts simple Markdown (`**bold**`, `*italic*`, `[label](url)`, and `- ` bullet lists)
/// into safe HTML suitable for Windows `CF_HTML` clipboard pasting.
///
/// All raw HTML characters (`&`, `<`, `>`, `"`, `'`) are escaped before formatting, and links
/// are restricted strictly to `http://`, `https://`, and `mailto:` schemes.
pub fn markdown_to_simple_html(md: &str) -> String {
    if md.is_empty() {
        return String::new();
    }
    let normalized = md.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(normalized.len() + 32);
    let mut in_list = false;
    let mut para_lines: Vec<String> = Vec::new();

    let flush_para = |para: &mut Vec<String>, out: &mut String| {
        if !para.is_empty() {
            out.push_str("<p>");
            out.push_str(&para.join("<br>"));
            out.push_str("</p>");
            para.clear();
        }
    };
    let close_list = |in_list: &mut bool, out: &mut String| {
        if *in_list {
            out.push_str("</ul>");
            *in_list = false;
        }
    };

    for line in normalized.split('\n') {
        if line.trim().is_empty() {
            flush_para(&mut para_lines, &mut out);
            close_list(&mut in_list, &mut out);
            continue;
        }
        if let Some(item) = line.trim_start().strip_prefix("- ") {
            flush_para(&mut para_lines, &mut out);
            if !in_list {
                out.push_str("<ul>");
                in_list = true;
            }
            out.push_str("<li>");
            out.push_str(&render_inline_html(item, true));
            out.push_str("</li>");
        } else {
            close_list(&mut in_list, &mut out);
            para_lines.push(render_inline_html(line, true));
        }
    }

    flush_para(&mut para_lines, &mut out);
    close_list(&mut in_list, &mut out);
    out
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn is_apostrophe(c: char) -> bool {
    matches!(c, '\'' | '’')
}

fn is_terminal_punct(c: char) -> bool {
    matches!(c, '.' | '!' | '?' | '…')
}

/// Checks whole-phrase boundaries around `text[start..end]`.
///
/// Prevents matching inside larger words (e.g. `"cat"` inside `"category"` or `"cat's"`,
/// `"my email"` inside `"dummy email"`, or `"/sig"` inside `"foo/sig"`).
fn has_valid_boundaries(text: &str, start: usize, end: usize) -> bool {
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

fn compile_trigger_regex(trigger: &str) -> Option<Regex> {
    let parts: Vec<String> = trigger.split_whitespace().map(regex::escape).collect();
    if parts.is_empty() {
        return None;
    }
    let pattern = format!("(?i){}", parts.join(r"(?:\s+|-)"));
    Regex::new(&pattern).ok()
}

/// Expands spoken snippet triggers inside `text` deterministically, returning both whether
/// any snippet matched and whether the entire utterance was a single standalone trigger.
///
/// - Matches enabled triggers case-insensitively on whole-phrase boundaries (allowing whitespace or
///   hyphens between multi-word trigger tokens).
/// - Resolves overlapping triggers longest-first (tie-breaking by slice order).
/// - Performs a single non-recursive pass so expansions never re-trigger snippets.
/// - Strips automatic ASR trailing periods/commas on standalone triggers
///   (e.g. `"my email."` or `"my email ."` -> `"cam@example.com"`), and preserves inline
///   trailing punctuation unless the expansion is multiline or already ends with terminal
///   punctuation.
pub fn expand_snippets_detailed(text: &str, snippets: &[Snippet]) -> SnippetResult {
    let res = expand_with_stats(text, snippets, None);
    SnippetResult {
        text: res.text,
        matched: res.matched,
        standalone: res.standalone,
    }
}

/// Returns `true` when `text` could match at least one enabled snippet whose body uses `{{clipboard}}`.
pub fn text_may_trigger_clipboard_snippet(text: &str, snippets: &[Snippet]) -> bool {
    if text.is_empty() || snippets.is_empty() {
        return false;
    }
    let lower_text = text.to_lowercase();
    snippets.iter().any(|s| {
        if !s.enabled {
            return false;
        }
        let has_clip = s.expansion.to_ascii_lowercase().contains("{{clipboard}}");
        if !has_clip {
            return false;
        }
        let trigger = s.trigger.trim();
        if trigger.is_empty() {
            return false;
        }
        let tokens: Vec<String> = trigger.split_whitespace().map(|p| p.to_lowercase()).collect();
        tokens.iter().all(|tok| lower_text.contains(tok.as_str()))
    })
}

/// Expands enabled spoken snippet triggers inside `text`, optionally resolving dynamic template
/// variables (`{{date}}`, `{{clipboard}}`, etc.) using `ctx`, returning match counts, matched
/// snippet indices, and safe HTML when any matched snippet uses [`SnippetFormat::RichHtml`].
pub fn expand_with_stats(
    text: &str,
    snippets: &[Snippet],
    ctx: Option<&SnippetContext>,
) -> SnippetExpandResult {
    if text.is_empty() || snippets.is_empty() {
        return SnippetExpandResult {
            text: text.to_owned(),
            html: None,
            matched: false,
            standalone: false,
            count: 0,
            matched_indices: Vec::new(),
        };
    }

    // Collect valid, enabled snippets and sort longest trigger first (stable sort keeps original order on ties).
    let mut ordered: Vec<(usize, usize, &str, &Snippet)> = snippets
        .iter()
        .enumerate()
        .filter_map(|(idx, s)| {
            if !s.enabled {
                return None;
            }
            let trigger = s.trigger.trim();
            if trigger.is_empty() || s.expansion.trim().is_empty() {
                return None;
            }
            let norm_len: usize = trigger
                .split_whitespace()
                .map(|part| part.chars().count())
                .sum::<usize>()
                + trigger.split_whitespace().count().saturating_sub(1);
            Some((norm_len, idx, trigger, s))
        })
        .collect();

    if ordered.is_empty() {
        return SnippetExpandResult {
            text: text.to_owned(),
            html: None,
            matched: false,
            standalone: false,
            count: 0,
            matched_indices: Vec::new(),
        };
    }

    ordered.sort_by(|a, b| b.0.cmp(&a.0));

    // Find all non-overlapping matches against the original text, longest trigger first.
    let mut matches: Vec<(usize, usize, usize, &Snippet)> = Vec::new();
    for &(_, idx, trigger, snippet) in &ordered {
        let Some(re) = compile_trigger_regex(trigger) else {
            continue;
        };
        for m in re.find_iter(text) {
            let (start, end) = (m.start(), m.end());
            if !has_valid_boundaries(text, start, end) {
                continue;
            }
            let overlaps = matches
                .iter()
                .any(|&(ms, me, _, _)| start < me && end > ms);
            if !overlaps {
                matches.push((start, end, idx, snippet));
            }
        }
    }

    if matches.is_empty() {
        return SnippetExpandResult {
            text: text.to_owned(),
            html: None,
            matched: false,
            standalone: false,
            count: 0,
            matched_indices: Vec::new(),
        };
    }

    matches.sort_by_key(|&(start, _, _, _)| start);

    let resolve_expansion = |snippet: &Snippet| -> String {
        match ctx {
            Some(c) => expand_template(&snippet.expansion, c),
            None => snippet.expansion.clone(),
        }
    };

    // Check if the entire utterance is a single standalone trigger (plus optional ASR trailing `.`/`,`).
    if matches.len() == 1 {
        let (start, end, idx, snippet) = matches[0];
        let expansion = resolve_expansion(snippet);
        let before = &text[..start];
        let after = &text[end..];
        let after_trimmed = after.trim();
        let standalone_asr_punct = matches!(after_trimmed, "" | "." | ",");
        let suppress_terminal = expansion.contains('\n')
            || expansion
                .trim_end()
                .chars()
                .next_back()
                .is_some_and(is_terminal_punct);
        if before.trim().is_empty() && standalone_asr_punct {
            let mut out = String::with_capacity(before.len() + expansion.len());
            out.push_str(before);
            out.push_str(&expansion);
            if after_trimmed.is_empty() {
                out.push_str(after);
            } else {
                // Preserve any trailing whitespace after the stripped ASR period/comma.
                let stripped = after.trim_start().trim_start_matches(['.', ',']);
                out.push_str(stripped);
            }
            let html = (snippet.format == SnippetFormat::RichHtml)
                .then(|| markdown_to_simple_html(&out));
            return SnippetExpandResult {
                text: out,
                html,
                matched: true,
                standalone: true,
                count: 1,
                matched_indices: vec![idx],
            };
        }
        if before.trim().is_empty()
            && suppress_terminal
            && !after_trimmed.is_empty()
            && after_trimmed.chars().all(is_terminal_punct)
        {
            let mut out = String::with_capacity(before.len() + expansion.len());
            out.push_str(before);
            out.push_str(&expansion);
            let stripped = after.trim_start().trim_start_matches(is_terminal_punct);
            out.push_str(stripped);
            let html = (snippet.format == SnippetFormat::RichHtml)
                .then(|| markdown_to_simple_html(&out));
            return SnippetExpandResult {
                text: out,
                html,
                matched: true,
                standalone: true,
                count: 1,
                matched_indices: vec![idx],
            };
        }
    }

    let mut out = String::with_capacity(text.len() + 32);
    let mut cursor = 0usize;
    let mut matched_indices = Vec::with_capacity(matches.len());
    let mut any_rich_html = false;
    for (start, end, idx, snippet) in matches {
        if start < cursor {
            continue;
        }
        let expansion = resolve_expansion(snippet);
        if snippet.format == SnippetFormat::RichHtml {
            any_rich_html = true;
        }
        matched_indices.push(idx);
        out.push_str(&text[cursor..start]);
        out.push_str(&expansion);

        let suppress_terminal = expansion.contains('\n')
            || expansion
                .trim_end()
                .chars()
                .next_back()
                .is_some_and(is_terminal_punct);

        let mut next_cursor = end;
        if suppress_terminal {
            let rest = &text[end..];
            let ws_bytes: usize = rest
                .chars()
                .take_while(|&c| matches!(c, ' ' | '\t'))
                .map(char::len_utf8)
                .sum();
            let after_ws = &rest[ws_bytes..];
            let punct_bytes: usize = after_ws
                .chars()
                .take_while(|&c| is_terminal_punct(c))
                .map(char::len_utf8)
                .sum();
            if punct_bytes > 0 {
                next_cursor += ws_bytes + punct_bytes;
            }
        }
        cursor = next_cursor;
    }
    out.push_str(&text[cursor..]);
    let html = any_rich_html.then(|| markdown_to_simple_html(&out));
    let count = matched_indices.len() as u32;
    SnippetExpandResult {
        text: out,
        html,
        matched: true,
        standalone: false,
        count,
        matched_indices,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snippet(trigger: &str, expansion: &str) -> Snippet {
        validate_snippet(trigger, expansion).expect("valid test snippet")
    }

    fn expand_pair(text: &str, snippets: &[Snippet]) -> (String, bool) {
        let res = expand_with_stats(text, snippets, None);
        (res.text, res.matched)
    }

    #[test]
    fn validate_snippet_trims_trigger_and_rejects_invalid_inputs() {
        let s = validate_snippet("  my email  ", "cam@example.com").unwrap();
        assert_eq!(s.trigger, "my email");
        assert_eq!(s.expansion, "cam@example.com");

        // Preserves multiline formatting in expansion.
        let multi = validate_snippet("sig", "Best regards,\n  Cam").unwrap();
        assert_eq!(multi.expansion, "Best regards,\n  Cam");

        // Rejects empty/whitespace trigger or expansion.
        assert!(validate_snippet("", "abc").is_err());
        assert!(validate_snippet("   \t\n ", "abc").is_err());
        assert!(validate_snippet("my email", "").is_err());
        assert!(validate_snippet("my email", "   \n\t ").is_err());

        // Rejects NUL bytes.
        assert!(validate_snippet("my\0email", "cam@example.com").is_err());
        assert!(validate_snippet("my email", "cam\0@example.com").is_err());

        // Length boundary: 4000 ok, 4001 rejected (counted in Unicode chars).
        let exact = "é".repeat(MAX_SNIPPET_LEN);
        assert!(validate_snippet(&exact, &exact).is_ok());
        let too_long = "é".repeat(MAX_SNIPPET_LEN + 1);
        assert!(validate_snippet(&too_long, "ok").is_err());
        assert!(validate_snippet("ok", &too_long).is_err());
    }

    #[test]
    fn expands_standalone_and_inline_case_insensitively() {
        let snippets = vec![snippet("my email", "cam@example.com")];

        assert_eq!(
            expand_pair("my email.", &snippets),
            ("cam@example.com".into(), true)
        );
        assert_eq!(
            expand_pair("My Email.", &snippets),
            ("cam@example.com".into(), true)
        );
        assert_eq!(
            expand_pair("MY EMAIL", &snippets),
            ("cam@example.com".into(), true)
        );
        assert_eq!(
            expand_pair("send it to my email please", &snippets),
            ("send it to cam@example.com please".into(), true)
        );
        assert_eq!(
            expand_pair("Send it to MY   EMAIL, please.", &snippets),
            ("Send it to cam@example.com, please.".into(), true)
        );
        assert_eq!(
            expand_pair("Send it to my email.", &snippets),
            ("Send it to cam@example.com.".into(), true)
        );
        assert_eq!(
            expand_pair("Is that my email?", &snippets),
            ("Is that cam@example.com?".into(), true)
        );
    }

    #[test]
    fn respects_whole_word_boundaries_and_contractions() {
        let snippets = vec![
            snippet("cat", "feline"),
            snippet("my email", "cam@example.com"),
            snippet("i", "myself"),
        ];

        // Must not corrupt partial words or contractions.
        assert_eq!(
            expand_pair("category scatter concatenate cat's", &snippets),
            ("category scatter concatenate cat's".into(), false)
        );
        assert_eq!(
            expand_pair("dummy email and my emailed note", &snippets),
            ("dummy email and my emailed note".into(), false)
        );
        assert_eq!(
            expand_pair("I'm sure I'll go.", &snippets),
            ("I'm sure I'll go.".into(), false)
        );

        // Quoted or parenthesized whole words still expand cleanly.
        assert_eq!(
            expand_pair("The 'cat' (cat) sat.", &snippets),
            ("The 'feline' (feline) sat.".into(), true)
        );
    }

    #[test]
    fn resolves_overlapping_triggers_longest_first_without_recursion() {
        let snippets = vec![
            snippet("my email", "personal@example.com"),
            snippet("my email address", "full@example.com"),
            snippet("email", "my email"),
        ];

        assert_eq!(
            expand_pair("Use my email address or my email.", &snippets),
            ("Use full@example.com or personal@example.com.".into(), true)
        );
        // Single-pass: "email" -> "my email" must NOT re-trigger "my email".
        assert_eq!(
            expand_pair("Check email now.", &snippets),
            ("Check my email now.".into(), true)
        );
    }

    #[test]
    fn handles_trailing_punctuation_for_terminal_and_multiline_expansions() {
        let snippets = vec![
            snippet("my sig", "Best regards,\nCam"),
            snippet("cheers", "Thank you so much!"),
            snippet("zoom link", "https://zoom.us/j/12345"),
        ];

        // Multiline suppresses trailing terminal punctuation.
        assert_eq!(
            expand_pair("Thanks for the update. my sig.", &snippets),
            ("Thanks for the update. Best regards,\nCam".into(), true)
        );
        assert_eq!(
            expand_pair("my sig.", &snippets),
            ("Best regards,\nCam".into(), true)
        );

        // Terminal punctuation in expansion suppresses duplicate terminal punctuation.
        assert_eq!(
            expand_pair("Please tell them cheers.", &snippets),
            ("Please tell them Thank you so much!".into(), true)
        );
        assert_eq!(
            expand_pair("cheers?", &snippets),
            ("Thank you so much!".into(), true)
        );
        // Non-terminal inline punctuation is preserved.
        assert_eq!(
            expand_pair("Send the zoom link, please.", &snippets),
            ("Send the https://zoom.us/j/12345, please.".into(), true)
        );
        // Standalone URL drops ASR period.
        assert_eq!(
            expand_pair("Zoom link.", &snippets),
            ("https://zoom.us/j/12345".into(), true)
        );
    }

    #[test]
    fn handles_empty_inputs_special_regex_chars_and_unicode() {
        let snippets = vec![
            snippet("c++", "C++20"),
            snippet("café", "Blue Bottle Café"),
        ];
        assert_eq!(expand_pair("", &snippets), ("".into(), false));
        assert_eq!(expand_pair("hello", &[]), ("hello".into(), false));
        assert_eq!(
            expand_pair("We write c++ at the CAFÉ.", &snippets),
            ("We write C++20 at the Blue Bottle Café.".into(), true)
        );
        // Does not match inside C++17.
        assert_eq!(
            expand_pair("Use c++17 here.", &snippets),
            ("Use c++17 here.".into(), false)
        );
    }

    #[test]
    fn punctuation_hyphenation_dedup_and_standalone_flag() {
        let snippets = vec![
            snippet("my email", "cam@example.com"),
            snippet("my sig", "Best regards,\nCam"),
            snippet("follow up", "follow-up action item"),
            snippet("greet", "hello"),
            snippet("full greeting", "hello world"),
            snippet("zoom link", "https://zoom.us/j/12345"),
        ];

        // Space before trailing punctuation on standalone triggers strips space + punctuation cleanly.
        let email_res = expand_snippets_detailed("my email .", &snippets);
        assert_eq!(
            email_res,
            SnippetResult {
                text: "cam@example.com".into(),
                matched: true,
                standalone: true,
            }
        );
        let sig_res = expand_snippets_detailed("my sig !", &snippets);
        assert_eq!(
            sig_res,
            SnippetResult {
                text: "Best regards,\nCam".into(),
                matched: true,
                standalone: true,
            }
        );
        // Trailing whitespace after stripped punctuation is still preserved.
        assert_eq!(
            expand_pair("my email . ", &snippets),
            ("cam@example.com ".into(), true)
        );
        assert_eq!(
            expand_pair("my sig ! ", &snippets),
            ("Best regards,\nCam ".into(), true)
        );

        // Hyphenated spoken trigger matches multi-word trigger.
        let follow_res = expand_snippets_detailed("Send a follow-up tomorrow.", &snippets);
        assert_eq!(
            follow_res,
            SnippetResult {
                text: "Send a follow-up action item tomorrow.".into(),
                matched: true,
                standalone: false,
            }
        );

        // Internal whitespace normalized in validate_snippet and triggers_equal handles whitespace + Unicode case.
        let s = validate_snippet("my  \t email", "cam@example.com").unwrap();
        assert_eq!(s.trigger, "my email");
        assert!(triggers_equal("my  email", "my email"));
        assert!(triggers_equal("  my\temail  ", "MY EMAIL"));
        assert!(triggers_equal("CAFÉ", "café"));
        assert!(!triggers_equal("my email", "my other email"));

        // Non-standalone utterance whose expanded text happens to equal another snippet's expansion
        // MUST report standalone == false (avoiding false AI-cleanup skip).
        let collision_res = expand_snippets_detailed("greet world", &snippets);
        assert_eq!(
            collision_res,
            SnippetResult {
                text: "hello world".into(),
                matched: true,
                standalone: false,
            }
        );

        // Inline multiline and URL snippets expand with standalone == false (staying post-Ollama).
        let inline_sig = expand_snippets_detailed("Thanks for the update. my sig !", &snippets);
        assert_eq!(
            inline_sig,
            SnippetResult {
                text: "Thanks for the update. Best regards,\nCam".into(),
                matched: true,
                standalone: false,
            }
        );
        let inline_url = expand_snippets_detailed("Join via zoom link now.", &snippets);
        assert_eq!(
            inline_url,
            SnippetResult {
                text: "Join via https://zoom.us/j/12345 now.".into(),
                matched: true,
                standalone: false,
            }
        );
    }

    #[test]
    fn legacy_snippet_deserialization_and_disabled_skip() {
        let legacy: Snippet =
            serde_json::from_str(r#"{"trigger":"my email","expansion":"cam@example.com"}"#).unwrap();
        assert_eq!(legacy.trigger, "my email");
        assert_eq!(legacy.expansion, "cam@example.com");
        assert!(legacy.category.is_empty());
        assert_eq!(legacy.use_count, 0);
        assert_eq!(legacy.format, SnippetFormat::Plain);
        assert!(legacy.enabled);

        let mut disabled = legacy.clone();
        disabled.enabled = false;
        let res = expand_with_stats("Send to my email.", &[disabled], None);
        assert!(!res.matched);
        assert_eq!(res.count, 0);
        assert_eq!(res.text, "Send to my email.");
    }

    #[test]
    fn dynamic_template_variables_resolve_deterministically_without_recursion() {
        let ctx = SnippetContext {
            clipboard: Some("{{date}} copied <text>".into()),
            app_name: Some("VS Code".into()),
            now_local: Some((2026, 12, 1, 9, 5, 42)),
        };

        let tpl = "On {{weekday}}, {{date_long}} ({{date}}) at {{time}} in {{app}}: {{clipboard}} {{unknown}}";
        let rendered = expand_template(tpl, &ctx);
        assert_eq!(
            rendered,
            "On Tuesday, Dec 1, 2026 (2026-12-01) at 09:05 in VS Code: {{date}} copied <text> {{unknown}}"
        );

        // Leap/millennium weekday sanity check (2000-01-01 was Saturday).
        let y2k = SnippetContext {
            now_local: Some((2000, 1, 1, 0, 0, 0)),
            ..Default::default()
        };
        assert_eq!(expand_template("{{weekday}} {{date_long}}", &y2k), "Saturday Jan 1, 2000");
    }

    #[test]
    fn markdown_to_simple_html_escapes_xss_and_enforces_url_allowlist() {
        // XSS script/tag/attribute injection must be escaped.
        let xss = markdown_to_simple_html(
            r#"<script>alert("xss")</script> & **<img src=x onerror='boom'>** *italic*"#,
        );
        assert!(!xss.contains("<script>"));
        assert!(!xss.contains("<img"));
        assert!(xss.contains("&lt;script&gt;alert(&quot;xss&quot;)&lt;/script&gt;"));
        assert!(xss.contains("<strong>&lt;img src=x onerror=&#39;boom&#39;&gt;</strong>"));
        assert!(xss.contains("<em>italic</em>"));

        // Safe URL schemes become anchors; unsafe schemes remain plain escaped text.
        let links = markdown_to_simple_html(
            "[Docs](https://example.com/a?x=1&y=2) [Mail](mailto:cam@example.com) [Evil](javascript:alert(1)) [Data](data:text/html,hi) [Quote](https://x.com/\"onclick=1)",
        );
        assert!(links.contains(r#"<a href="https://example.com/a?x=1&amp;y=2">Docs</a>"#));
        assert!(links.contains(r#"<a href="mailto:cam@example.com">Mail</a>"#));
        assert!(links.contains("[Evil](javascript:alert(1))"));
        assert!(!links.contains(r#"href="javascript"#));
        assert!(!links.contains(r#"href="data:"#));
        assert!(!links.contains("onclick=1\">"));

        // Bullet lists and paragraphs.
        let md = "Intro **bold** line\n\n- First *item*\n- [Link](http://example.org)\n\nOutro";
        let html = markdown_to_simple_html(md);
        assert_eq!(
            html,
            "<p>Intro <strong>bold</strong> line</p><ul><li>First <em>item</em></li><li><a href=\"http://example.org\">Link</a></li></ul><p>Outro</p>"
        );
    }

    #[test]
    fn expand_with_stats_counts_matches_and_builds_rich_html() {
        let mut rich = validate_snippet("book call", "**Book a call:** [Calendar](https://cal.example.com) ({{date}})").unwrap();
        rich.format = SnippetFormat::RichHtml;
        rich.category = "Scheduling".into();
        let plain = validate_snippet("my sig", "Best,\nCam").unwrap();

        let ctx = SnippetContext {
            now_local: Some((2026, 12, 1, 14, 30, 0)),
            ..Default::default()
        };

        let res = expand_with_stats("Please book call and my sig.", &[rich, plain], Some(&ctx));
        assert!(res.matched);
        assert!(!res.standalone);
        assert_eq!(res.count, 2);
        assert_eq!(res.matched_indices, vec![0, 1]);
        assert!(res.text.contains("2026-12-01"));
        let html = res.html.expect("RichHtml snippet must produce safe HTML");
        assert!(html.contains("<strong>Book a call:</strong>"));
        assert!(html.contains(r#"<a href="https://cal.example.com">Calendar</a>"#));
    }

    #[test]
    fn snippet_created_unix_defaults_and_omits_zero_on_serialize() {
        let legacy: Snippet = serde_json::from_str(
            r#"{"trigger":"sig","expansion":"Best, Cam"}"#,
        )
        .expect("legacy snippet JSON must deserialize");
        assert_eq!(legacy.created_unix, 0);
        let serialized = serde_json::to_string(&legacy).expect("serialize");
        assert!(!serialized.contains("created_unix"));

        let mut stamped = legacy;
        stamped.created_unix = 1_796_050_800;
        let round_trip: Snippet =
            serde_json::from_str(&serde_json::to_string(&stamped).unwrap()).unwrap();
        assert_eq!(round_trip.created_unix, 1_796_050_800);
    }

    #[test]
    fn text_may_trigger_clipboard_snippet_matches_only_active_clipboard_templates() {
        let mut active_clip = validate_snippet("paste review link", "Link: {{clipboard}}").unwrap();
        active_clip.enabled = true;
        let mut disabled_clip = validate_snippet("disabled note", "{{clipboard}}").unwrap();
        disabled_clip.enabled = false;
        let plain = validate_snippet("my sig", "Best, Cam").unwrap();

        let snippets = vec![active_clip, disabled_clip, plain];
        assert!(text_may_trigger_clipboard_snippet("Here is the paste review link please.", &snippets));
        assert!(!text_may_trigger_clipboard_snippet("Run my sig and disabled note.", &snippets));
        assert!(!text_may_trigger_clipboard_snippet("Just normal dictation with no match.", &snippets));
    }

    #[test]
    fn validate_snippet_category_rejects_control_and_overlong() {
        assert_eq!(validate_snippet_category("  Work  ").unwrap(), "Work");
        assert_eq!(validate_snippet_category("   ").unwrap(), "");
        assert_eq!(
            validate_snippet_category(&"é".repeat(MAX_SNIPPET_CATEGORY_LEN)).unwrap(),
            "é".repeat(MAX_SNIPPET_CATEGORY_LEN)
        );
        assert!(validate_snippet_category(&"é".repeat(MAX_SNIPPET_CATEGORY_LEN + 1)).is_err());
        assert!(validate_snippet_category("Work\0").is_err());
        assert!(validate_snippet_category("Work\nLine").is_err());
        assert!(validate_snippet_category("Work\tTab").is_err());
        assert!(validate_snippet_category("Work\x07").is_err());
    }

    #[test]
    fn add_snippet_shared_enforces_dedup_and_limit() {
        let mut snippets = Vec::new();
        add_snippet(
            &mut snippets,
            "my email",
            "cam@example.com",
            "  Contact  ",
            SnippetFormat::RichHtml,
        )
        .expect("first snippet should add");
        assert_eq!(snippets.len(), 1);
        assert_eq!(snippets[0].category, "Contact");
        assert_eq!(snippets[0].format, SnippetFormat::RichHtml);
        assert!(snippets[0].enabled);
        assert!(snippets[0].created_unix > 0);

        // Duplicate trigger (ignoring whitespace/case) is rejected.
        assert!(add_snippet(
            &mut snippets,
            "  MY   EMAIL ",
            "other@example.com",
            "",
            SnippetFormat::Plain
        )
        .is_err());

        // Invalid category is rejected.
        assert!(add_snippet(
            &mut snippets,
            "bad cat",
            "value",
            "bad\ncat",
            SnippetFormat::Plain
        )
        .is_err());

        // Limit MAX_SNIPPETS (200) is enforced.
        for i in 1..MAX_SNIPPETS {
            add_snippet(
                &mut snippets,
                &format!("trig {i}"),
                &format!("exp {i}"),
                "",
                SnippetFormat::Plain,
            )
            .unwrap();
        }
        assert_eq!(snippets.len(), MAX_SNIPPETS);
        assert!(add_snippet(
            &mut snippets,
            "overflow trig",
            "overflow exp",
            "",
            SnippetFormat::Plain
        )
        .is_err());
    }
}
