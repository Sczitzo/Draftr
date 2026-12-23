//! Deterministic voice snippet validation and spoken-trigger expansion.

use regex::Regex;
use serde::{Deserialize, Serialize};

/// Maximum allowed length (in Unicode scalar values) for a snippet trigger or expansion.
pub const MAX_SNIPPET_LEN: usize = 4000;
/// Maximum allowed length (in Unicode scalar values) for a snippet category label.
pub const MAX_SNIPPET_CATEGORY_LEN: usize = 64;
/// Maximum number of saved voice snippets allowed in `Settings.snippets`.
pub const MAX_SNIPPETS: usize = 200;
/// Maximum number of dismissed local phrase-suggestion fingerprints saved in `Settings`.
#[allow(dead_code)]
pub const MAX_DISMISSED_PHRASE_SUGGESTIONS: usize = 200;
/// Maximum byte length of expanded plain text / HTML input before skipping `CF_HTML` generation.
pub const MAX_HTML_INPUT_BYTES: usize = 2 * 1024 * 1024;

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
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub preset_id: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub standalone_only: bool,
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

pub fn eligible_for_pass(items: &[Snippet], original: bool) -> std::borrow::Cow<'_, [Snippet]> {
    if original || !items.iter().any(|s| s.standalone_only) {
        std::borrow::Cow::Borrowed(items)
    } else {
        std::borrow::Cow::Owned(items.iter().filter(|s| !s.standalone_only).cloned().collect())
    }
}

impl Default for Snippet {
    fn default() -> Self {
        Self {
            preset_id: String::new(),
            standalone_only: false,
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

/// Extended snippet expansion result including match statistics and optional safe HTML for `CF_HTML` pasting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnippetExpandResult {
    pub text: String,
    pub html: Option<String>,
    pub matched: bool,
    pub standalone: bool,
    pub count: u32,
    pub matched_triggers: Vec<String>,
}

fn trigger_tokens(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| c.is_whitespace() || c == '-')
        .filter(|part| !part.is_empty())
}

/// Returns `true` if two snippet triggers are equivalent after normalizing hyphens/whitespace
/// and Unicode case-folding to lowercase.
pub fn triggers_equal(a: &str, b: &str) -> bool {
    let mut ia = trigger_tokens(a);
    let mut ib = trigger_tokens(b);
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

/// Explains why a dictionary rule would stop a saved voice snippet from working, if it would.
pub fn snippet_conflict_for_dict_rule(
    wrong: &str,
    right: &str,
    _case_sensitive: bool,
    snippets: &[Snippet],
) -> Option<String> {
    let wrong_t = wrong.trim();
    let right_t = right.trim();
    // Always probe case-insensitively because snippet triggers match case-insensitively and ASR
    // capitalizes sentence starts (so a case-sensitive dict rule can still hijack a snippet).
    let probe = (!wrong_t.is_empty()).then(|| crate::dictionary::DictionaryEntry {
        id: 1,
        wrong: wrong_t.to_owned(),
        right: right_t.to_owned(),
        case_sensitive: false,
        source: crate::dictionary::DictSource::Manual,
        ..Default::default()
    });
    for snip in snippets {
        let exact_match = (!wrong_t.is_empty() && triggers_equal(wrong_t, &snip.trigger))
            || (!right_t.is_empty() && triggers_equal(right_t, &snip.trigger));
        let rewrites_trigger = probe.as_ref().is_some_and(|entry| {
            !crate::dictionary::apply_replacements(&snip.trigger, std::slice::from_ref(entry))
                .1
                .is_empty()
        });
        if exact_match || rewrites_trigger {
            return Some(format!(
                "Conflicts with voice snippet “{}”. Edit or remove that snippet trigger first.",
                snip.trigger
            ));
        }
    }
    None
}

/// Explains why a saved dictionary rule would stop a new snippet trigger from working, if it would.
pub fn dict_conflict_for_snippet_trigger(
    trigger: &str,
    entries: &[crate::dictionary::DictionaryEntry],
) -> Option<String> {
    let trig = trigger.trim();
    if trig.is_empty() {
        return None;
    }
    if entries.iter().any(|e| {
        triggers_equal(&e.right, trig)
            || (!e.wrong.trim().is_empty() && triggers_equal(&e.wrong, trig))
    }) {
        return Some(format!(
            "A dictionary entry already uses “{trig}”. Choose another trigger or remove that entry first."
        ));
    }
    let ci_entries: Vec<crate::dictionary::DictionaryEntry> = entries
        .iter()
        .filter(|e| !e.wrong.trim().is_empty())
        .map(|e| {
            let mut copy = e.clone();
            copy.case_sensitive = false;
            copy
        })
        .collect();
    if !crate::dictionary::apply_replacements(trig, &ci_entries).1.is_empty() {
        return Some(format!(
            "A dictionary replacement rule changes “{trig}”. Update that rule or choose another trigger."
        ));
    }
    None
}

/// Validates and normalizes a voice snippet definition.
///
/// Trims and collapses internal whitespace in `trigger` and rejects empty or hyphen-only triggers,
/// empty/whitespace-only expansions, NUL bytes, or values longer than [`MAX_SNIPPET_LEN`] chars.
pub fn validate_snippet(trigger: &str, expansion: &str) -> Result<Snippet, String> {
    if trigger.contains('\0') || expansion.contains('\0') {
        return Err("Snippets cannot contain NUL bytes.".into());
    }
    let trigger = trigger.split_whitespace().collect::<Vec<_>>().join(" ");
    if trigger.is_empty() || trigger_tokens(&trigger).next().is_none() {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TemplateVar {
    Date,
    DateLong,
    Time,
    Weekday,
    Clipboard,
    App,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TemplateToken<'a> {
    Literal(&'a str),
    Var(TemplateVar),
}

fn parse_template_var(key: &str) -> Option<TemplateVar> {
    if key.eq_ignore_ascii_case("date") {
        Some(TemplateVar::Date)
    } else if key.eq_ignore_ascii_case("date_long") {
        Some(TemplateVar::DateLong)
    } else if key.eq_ignore_ascii_case("time") {
        Some(TemplateVar::Time)
    } else if key.eq_ignore_ascii_case("weekday") {
        Some(TemplateVar::Weekday)
    } else if key.eq_ignore_ascii_case("clipboard") {
        Some(TemplateVar::Clipboard)
    } else if key.eq_ignore_ascii_case("app") {
        Some(TemplateVar::App)
    } else {
        None
    }
}

fn tokenize_template(template: &str) -> Vec<TemplateToken<'_>> {
    if !template.contains("{{") {
        return if template.is_empty() {
            Vec::new()
        } else {
            vec![TemplateToken::Literal(template)]
        };
    }

    let mut tokens = Vec::new();
    let mut cursor = 0usize;
    while let Some(rel_open) = template[cursor..].find("{{") {
        let open = cursor + rel_open;
        if open > cursor {
            tokens.push(TemplateToken::Literal(&template[cursor..open]));
        }
        let after_open = open + 2;
        let Some(rel_close) = template[after_open..].find("}}") else {
            tokens.push(TemplateToken::Literal(&template[open..]));
            return tokens;
        };
        let close = after_open + rel_close;
        if let Some(rel_inner_open) = template[after_open..close].find("{{") {
            let inner_open = after_open + rel_inner_open;
            tokens.push(TemplateToken::Literal(&template[open..inner_open]));
            cursor = inner_open;
            continue;
        }
        let key = template[after_open..close].trim();
        match parse_template_var(key) {
            Some(var) => tokens.push(TemplateToken::Var(var)),
            None => tokens.push(TemplateToken::Literal(&template[open..close + 2])),
        }
        cursor = close + 2;
    }
    if cursor < template.len() {
        tokens.push(TemplateToken::Literal(&template[cursor..]));
    }
    tokens
}

fn resolve_template_var(
    var: TemplateVar,
    ctx: &SnippetContext,
    get_now: &mut impl FnMut() -> (i32, u32, u32, u32, u32, u32),
) -> String {
    match var {
        TemplateVar::Date => {
            let (y, m, d, _, _, _) = get_now();
            format!("{y:04}-{m:02}-{d:02}")
        }
        TemplateVar::DateLong => {
            let (y, m, d, _, _, _) = get_now();
            let mon = month_short_name(m);
            if mon.is_empty() {
                format!("{y:04}-{m:02}-{d:02}")
            } else {
                format!("{mon} {d}, {y:04}")
            }
        }
        TemplateVar::Time => {
            let (_, _, _, h, min, _) = get_now();
            format!("{h:02}:{min:02}")
        }
        TemplateVar::Weekday => {
            let (y, m, d, _, _, _) = get_now();
            weekday_name(y, m, d).to_owned()
        }
        TemplateVar::Clipboard => ctx.clipboard.clone().unwrap_or_default(),
        TemplateVar::App => ctx.app_name.clone().unwrap_or_default(),
    }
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
    for token in tokenize_template(template) {
        match token {
            TemplateToken::Literal(lit) => out.push_str(lit),
            TemplateToken::Var(var) => out.push_str(&resolve_template_var(var, ctx, &mut get_now)),
        }
    }
    out
}

const RICH_MARKER_CHAR: char = '\u{E000}';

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

fn push_escaped_html_with_br(out: &mut String, s: &str) {
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < s.len() {
        if bytes[i] == b'\r' {
            out.push_str("<br>");
            i += if bytes.get(i + 1) == Some(&b'\n') {
                2
            } else {
                1
            };
        } else if bytes[i] == b'\n' {
            out.push_str("<br>");
            i += 1;
        } else {
            let ch = s[i..].chars().next().unwrap();
            push_escaped_html_char(out, ch);
            i += ch.len_utf8();
        }
    }
}

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        push_escaped_html_char(&mut out, ch);
    }
    out
}

fn is_disallowed_href_char(c: char) -> bool {
    c.is_whitespace()
        || c.is_control()
        || matches!(
            c,
            '<' | '>'
                | '"'
                | '\''
                | '\u{202A}'..='\u{202E}'
                | '\u{2066}'..='\u{2069}'
                | '\u{200E}'
                | '\u{200F}'
                | '\u{061C}'
        )
}

fn has_allowed_scheme_prefix(url: &str) -> bool {
    if url.len() > 8 && url.is_char_boundary(8) && url[..8].eq_ignore_ascii_case("https://") {
        return true;
    }
    if url.len() > 7
        && url.is_char_boundary(7)
        && (url[..7].eq_ignore_ascii_case("http://") || url[..7].eq_ignore_ascii_case("mailto:"))
    {
        return true;
    }
    false
}

fn is_allowed_href(url: &str) -> bool {
    has_allowed_scheme_prefix(url) && !url.chars().any(is_disallowed_href_char)
}

enum MarkerKind {
    LiteralMarker,
    Var(usize),
}

fn parse_marker(s: &str, pos: usize) -> Option<(usize, MarkerKind)> {
    if !s[pos..].starts_with(RICH_MARKER_CHAR) {
        return None;
    }
    let after = pos + RICH_MARKER_CHAR.len_utf8();
    let rest = s.get(after..)?;
    if rest.starts_with('L') {
        return Some((after + 1, MarkerKind::LiteralMarker));
    }
    if rest.starts_with('V') {
        let digits_start = after + 1;
        let semi_rel = s[digits_start..].find(';')?;
        let idx = s[digits_start..digits_start + semi_rel]
            .parse::<usize>()
            .ok()?;
        return Some((digits_start + semi_rel + 1, MarkerKind::Var(idx)));
    }
    None
}

fn resolve_raw_markers(s: &str, has_markers: bool, vars: &[String]) -> String {
    if !has_markers || !s.contains(RICH_MARKER_CHAR) {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let mut i = 0usize;
    while i < s.len() {
        if let Some((next_i, kind)) = parse_marker(s, i) {
            match kind {
                MarkerKind::LiteralMarker => out.push(RICH_MARKER_CHAR),
                MarkerKind::Var(idx) => {
                    if let Some(v) = vars.get(idx) {
                        out.push_str(v);
                    }
                }
            }
            i = next_i;
        } else {
            let ch = s[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn has_allowed_scheme_prefix_raw(url_raw: &str, has_markers: bool, vars: &[String]) -> bool {
    if !has_markers || !url_raw.contains(RICH_MARKER_CHAR) {
        return has_allowed_scheme_prefix(url_raw);
    }
    let mut prefix = String::with_capacity(16);
    let mut has_more_after_8 = false;
    let mut i = 0usize;
    while i < url_raw.len() {
        if let Some((next_i, kind)) = parse_marker(url_raw, i) {
            match kind {
                MarkerKind::LiteralMarker => {
                    if prefix.len() >= 8 {
                        has_more_after_8 = true;
                        break;
                    }
                    prefix.push(RICH_MARKER_CHAR);
                }
                MarkerKind::Var(idx) => {
                    if let Some(v) = vars.get(idx) {
                        for ch in v.chars() {
                            if prefix.len() >= 8 {
                                has_more_after_8 = true;
                                break;
                            }
                            prefix.push(ch);
                        }
                        if has_more_after_8 {
                            break;
                        }
                    }
                }
            }
            i = next_i;
        } else {
            let ch = url_raw[i..].chars().next().unwrap();
            if prefix.len() >= 8 {
                has_more_after_8 = true;
                break;
            }
            prefix.push(ch);
            i += ch.len_utf8();
        }
    }
    if (prefix.len() > 8 || (prefix.len() == 8 && has_more_after_8))
        && prefix
            .get(..8)
            .is_some_and(|s| s.eq_ignore_ascii_case("https://"))
    {
        return true;
    }
    if (prefix.len() > 7 || (prefix.len() == 7 && has_more_after_8))
        && prefix
            .get(..7)
            .is_some_and(|s| s.eq_ignore_ascii_case("http://") || s.eq_ignore_ascii_case("mailto:"))
    {
        return true;
    }
    false
}

struct LinkSpan {
    start: usize,
    end: usize,
    label_start: usize,
    label_end: usize,
    href: String,
}

fn find_links(line: &str, has_markers: bool, vars: &[String], var_has_bad: &[bool]) -> Vec<LinkSpan> {
    if !line.contains('[') || !line.contains("](") {
        return Vec::new();
    }

    let bytes = line.as_bytes();
    let mut paren_stack: Vec<(usize, bool)> = Vec::new();
    let mut valid_parens: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
    let mut last_bad: Option<usize> = None;

    let mut p = 0usize;
    while p < line.len() {
        if has_markers {
            if let Some((next_p, kind)) = parse_marker(line, p) {
                if let MarkerKind::Var(idx) = kind {
                    if var_has_bad.get(idx).copied().unwrap_or(false) {
                        last_bad = Some(p);
                    }
                }
                p = next_p;
                continue;
            }
        }
        let b = bytes[p];
        if b == b'(' {
            let after_bracket = p > 0 && bytes[p - 1] == b']';
            paren_stack.push((p, after_bracket));
            p += 1;
        } else if b == b')' {
            if let Some((open_pos, after_bracket)) = paren_stack.pop() {
                if after_bracket && last_bad.is_none_or(|bad| bad <= open_pos) {
                    valid_parens.insert(open_pos, p);
                }
            }
            p += 1;
        } else {
            let ch = line[p..].chars().next().unwrap();
            if is_disallowed_href_char(ch) {
                last_bad = Some(p);
            }
            p += ch.len_utf8();
        }
    }

    if valid_parens.is_empty() {
        return Vec::new();
    }

    let mut links = Vec::new();
    let mut i = 0usize;
    while i < line.len() {
        if has_markers {
            if let Some((next_i, _)) = parse_marker(line, i) {
                i = next_i;
                continue;
            }
        }
        if bytes[i] != b'[' {
            let ch = line[i..].chars().next().unwrap();
            i += ch.len_utf8();
            continue;
        }

        let mut j = i + 1;
        let mut inner_open = None;
        let mut close_bracket = None;
        while j < line.len() {
            if has_markers {
                if let Some((next_j, _)) = parse_marker(line, j) {
                    j = next_j;
                    continue;
                }
            }
            if bytes[j] == b'[' {
                inner_open = Some(j);
                break;
            }
            if bytes[j] == b']' {
                close_bracket = Some(j);
                break;
            }
            let ch = line[j..].chars().next().unwrap();
            j += ch.len_utf8();
        }

        if let Some(next_open) = inner_open {
            i = next_open;
            continue;
        }
        let Some(label_end) = close_bracket else {
            break;
        };

        let label_start = i + 1;
        if label_start < label_end && bytes.get(label_end + 1) == Some(&b'(') {
            let open_paren = label_end + 1;
            if let Some(&close_paren) = valid_parens.get(&open_paren) {
                let url_raw = &line[open_paren + 1..close_paren];
                if has_allowed_scheme_prefix_raw(url_raw, has_markers, vars) {
                    let href = resolve_raw_markers(url_raw, has_markers, vars);
                    if is_allowed_href(&href) {
                        links.push(LinkSpan {
                            start: i,
                            end: close_paren + 1,
                            label_start,
                            label_end,
                            href,
                        });
                        i = close_paren + 1;
                        continue;
                    }
                }
            }
            i = open_paren + 1;
        } else {
            i = label_end + 1;
        }
    }

    links
}

struct DelimRun {
    start: usize,
    end: usize,
    count: usize,
    can_open: bool,
    can_close: bool,
    open_tags: Vec<&'static str>,
    close_tags: Vec<&'static str>,
}

fn render_inline_slice(
    line: &str,
    allow_links: bool,
    has_markers: bool,
    vars: &[String],
    var_has_bad: &[bool],
    out: &mut String,
) {
    if line.is_empty() {
        return;
    }

    let links = if allow_links {
        find_links(line, has_markers, vars, var_has_bad)
    } else {
        Vec::new()
    };

    let bytes = line.as_bytes();
    let mut runs: Vec<DelimRun> = Vec::new();
    let mut link_idx = 0usize;
    let mut prev_is_non_ws = false;
    let mut pos = 0usize;

    while pos < line.len() {
        if let Some(link) = links.get(link_idx) {
            if pos == link.start {
                pos = link.end;
                link_idx += 1;
                prev_is_non_ws = true;
                continue;
            }
        }
        if has_markers {
            if let Some((next_pos, _)) = parse_marker(line, pos) {
                pos = next_pos;
                prev_is_non_ws = true;
                continue;
            }
        }
        if bytes[pos] == b'*' {
            let mut end = pos + 1;
            while end < line.len() && bytes[end] == b'*' {
                end += 1;
            }
            let next_is_non_ws = if end >= line.len() {
                false
            } else if links.get(link_idx).is_some_and(|l| l.start == end) {
                true
            } else if has_markers && parse_marker(line, end).is_some() {
                true
            } else {
                !line[end..].chars().next().unwrap().is_whitespace()
            };
            runs.push(DelimRun {
                start: pos,
                end,
                count: end - pos,
                can_open: next_is_non_ws,
                can_close: prev_is_non_ws,
                open_tags: Vec::new(),
                close_tags: Vec::new(),
            });
            pos = end;
            prev_is_non_ws = true;
        } else {
            let ch = line[pos..].chars().next().unwrap();
            prev_is_non_ws = !ch.is_whitespace();
            pos += ch.len_utf8();
        }
    }

    let mut open_stack: Vec<usize> = Vec::new();
    let mut bottom_ge2: usize = 0;

    for ci in 0..runs.len() {
        while runs[ci].can_close && runs[ci].count > 0 && !open_stack.is_empty() {
            let closer_rem = runs[ci].count;
            let top_oi = *open_stack.last().unwrap();
            let top_count = runs[top_oi].count;

            if closer_rem >= 3 && top_count >= 3 {
                runs[top_oi].open_tags.push("<em>");
                runs[top_oi].open_tags.push("<strong>");
                runs[ci].close_tags.push("</em>");
                runs[ci].close_tags.push("</strong>");
                runs[top_oi].count -= 3;
                runs[ci].count -= 3;
                if runs[top_oi].count == 0 {
                    open_stack.pop();
                    bottom_ge2 = bottom_ge2.min(open_stack.len());
                }
                continue;
            }

            if closer_rem >= 2 && top_count >= 2 {
                runs[top_oi].open_tags.push("<strong>");
                runs[ci].close_tags.push("</strong>");
                runs[top_oi].count -= 2;
                runs[ci].count -= 2;
                if runs[top_oi].count == 0 {
                    open_stack.pop();
                    bottom_ge2 = bottom_ge2.min(open_stack.len());
                }
                continue;
            }

            if closer_rem % 2 == 0 {
                // Even closer (e.g. `**`): prefer matching an opener with `count >= 2`
                // above `bottom_ge2` before falling back to `1`.
                let found_k = (bottom_ge2..open_stack.len())
                    .rev()
                    .find(|&k| runs[open_stack[k]].count >= 2);
                if let Some(k) = found_k {
                    let oi = open_stack[k];
                    open_stack.truncate(k + 1);
                    bottom_ge2 = bottom_ge2.min(open_stack.len());
                    runs[oi].open_tags.push("<strong>");
                    runs[ci].close_tags.push("</strong>");
                    runs[oi].count -= 2;
                    runs[ci].count -= 2;
                    if runs[oi].count == 0 {
                        open_stack.pop();
                        bottom_ge2 = bottom_ge2.min(open_stack.len());
                    }
                    continue;
                }
                bottom_ge2 = open_stack.len();
            }

            // Match 1 star (`*` italic) against top of stack.
            runs[top_oi].open_tags.push("<em>");
            runs[ci].close_tags.push("</em>");
            runs[top_oi].count -= 1;
            runs[ci].count -= 1;
            if runs[top_oi].count == 0 {
                open_stack.pop();
                bottom_ge2 = bottom_ge2.min(open_stack.len());
            }
        }

        if runs[ci].can_open && runs[ci].count > 0 {
            open_stack.push(ci);
        }
    }

    let mut next_link_idx = 0usize;
    let mut next_run_idx = 0usize;
    let mut emit_pos = 0usize;
    while emit_pos < line.len() {
        if let Some(link) = links.get(next_link_idx) {
            if emit_pos == link.start {
                out.push_str("<a href=\"");
                out.push_str(&escape_html(&link.href));
                out.push_str("\">");
                render_inline_slice(
                    &line[link.label_start..link.label_end],
                    false,
                    has_markers,
                    vars,
                    var_has_bad,
                    out,
                );
                out.push_str("</a>");
                emit_pos = link.end;
                next_link_idx += 1;
                continue;
            }
        }
        if let Some(run) = runs.get(next_run_idx) {
            if emit_pos == run.start {
                for tag in &run.close_tags {
                    out.push_str(tag);
                }
                for _ in 0..run.count {
                    out.push('*');
                }
                for tag in run.open_tags.iter().rev() {
                    out.push_str(tag);
                }
                emit_pos = run.end;
                next_run_idx += 1;
                continue;
            }
        }
        if has_markers {
            if let Some((next_pos, kind)) = parse_marker(line, emit_pos) {
                match kind {
                    MarkerKind::LiteralMarker => out.push(RICH_MARKER_CHAR),
                    MarkerKind::Var(idx) => {
                        if let Some(v) = vars.get(idx) {
                            push_escaped_html_with_br(out, v);
                        }
                    }
                }
                emit_pos = next_pos;
                continue;
            }
        }
        let ch = line[emit_pos..].chars().next().unwrap();
        push_escaped_html_char(out, ch);
        emit_pos += ch.len_utf8();
    }
}

#[cfg(test)]
fn render_inline_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 16);
    render_inline_slice(s, true, false, &[], &[], &mut out);
    out
}

fn render_block_markdown_html(
    normalized: &str,
    has_markers: bool,
    vars: &[String],
    var_has_bad: &[bool],
    out: &mut String,
) {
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
            flush_para(&mut para_lines, out);
            close_list(&mut in_list, out);
            continue;
        }
        if let Some(item) = line.trim_start().strip_prefix("- ") {
            flush_para(&mut para_lines, out);
            if !in_list {
                out.push_str("<ul>");
                in_list = true;
            }
            out.push_str("<li>");
            render_inline_slice(item, true, has_markers, vars, var_has_bad, out);
            out.push_str("</li>");
        } else {
            close_list(&mut in_list, out);
            let mut rendered_line = String::with_capacity(line.len() + 16);
            render_inline_slice(line, true, has_markers, vars, var_has_bad, &mut rendered_line);
            para_lines.push(rendered_line);
        }
    }

    flush_para(&mut para_lines, out);
    close_list(&mut in_list, out);
}

fn encode_rich_literal_normalized(lit: &str, encoded: &mut String) {
    let bytes = lit.as_bytes();
    let mut i = 0usize;
    while i < lit.len() {
        if bytes[i] == b'\r' {
            encoded.push('\n');
            i += if bytes.get(i + 1) == Some(&b'\n') {
                2
            } else {
                1
            };
        } else {
            let ch = lit[i..].chars().next().unwrap();
            if ch == RICH_MARKER_CHAR {
                encoded.push(RICH_MARKER_CHAR);
                encoded.push('L');
            } else {
                encoded.push(ch);
            }
            i += ch.len_utf8();
        }
    }
}

fn render_rich_html_snippet(template: &str, ctx: Option<&SnippetContext>, out: &mut String) {
    if template.is_empty() {
        return;
    }

    let (encoded, vars, has_markers) = if let Some(c) = ctx {
        let mut cached_now: Option<(i32, u32, u32, u32, u32, u32)> = c.now_local;
        let mut get_now = || -> (i32, u32, u32, u32, u32, u32) {
            *cached_now.get_or_insert_with(current_local_tuple)
        };
        let mut encoded = String::with_capacity(template.len() + 16);
        let mut vars: Vec<String> = Vec::new();
        for token in tokenize_template(template) {
            match token {
                TemplateToken::Literal(lit) => encode_rich_literal_normalized(lit, &mut encoded),
                TemplateToken::Var(var) => {
                    let idx = vars.len();
                    vars.push(resolve_template_var(var, c, &mut get_now));
                    encoded.push(RICH_MARKER_CHAR);
                    encoded.push('V');
                    encoded.push_str(&idx.to_string());
                    encoded.push(';');
                }
            }
        }
        (encoded, vars, true)
    } else {
        (
            template.replace("\r\n", "\n").replace('\r', "\n"),
            Vec::new(),
            false,
        )
    };

    let var_has_bad: Vec<bool> = vars
        .iter()
        .map(|v| v.chars().any(is_disallowed_href_char))
        .collect();

    if !encoded.contains('\n') && !encoded.trim_start().starts_with("- ") {
        render_inline_slice(&encoded, true, has_markers, &vars, &var_has_bad, out);
    } else {
        render_block_markdown_html(&encoded, has_markers, &vars, &var_has_bad, out);
    }
}

/// Converts simple Markdown (`***bold italic***`, `**bold**`, `*italic*`, `[label](url)`,
/// and `- ` bullet lists) into safe HTML suitable for Windows `CF_HTML` clipboard pasting.
///
/// All raw HTML characters (`&`, `<`, `>`, `"`, `'`) are escaped before formatting, and links
/// are restricted strictly to `http://`, `https://`, and `mailto:` schemes.
#[cfg(test)]
pub fn markdown_to_simple_html(md: &str) -> String {
    if md.is_empty() {
        return String::new();
    }
    let normalized = md.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(normalized.len() + 32);
    render_block_markdown_html(&normalized, false, &[], &[], &mut out);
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

/// Checks whole-phrase boundaries around `text[start..end]`, delegating core word/symbol
/// boundary checks to `formatting::has_whole_word_boundaries` while preserving contraction/possessive
/// guards (`cat's`, `I'm`).
fn has_snippet_boundaries(text: &str, start: usize, end: usize) -> bool {
    if !crate::formatting::has_whole_word_boundaries(text, start, end) {
        return false;
    }
    let before = &text[..start];
    let after = &text[end..];

    if let Some(prev) = before.chars().next_back().filter(|&c| is_apostrophe(c)) {
        let before_apos = &before[..before.len() - prev.len_utf8()];
        if before_apos.chars().next_back().is_some_and(is_word_char) {
            return false;
        }
    }

    if let Some(next) = after.chars().next().filter(|&c| is_apostrophe(c)) {
        let after_apos = &after[next.len_utf8()..];
        if after_apos.chars().next().is_some_and(is_word_char) {
            return false;
        }
    }

    true
}

fn compile_trigger_regex(trigger: &str) -> Option<Regex> {
    let parts: Vec<String> = trigger_tokens(trigger).map(regex::escape).collect();
    if parts.is_empty() {
        return None;
    }
    let pattern = format!("(?i){}", parts.join(r"(?:\s+|-)+"));
    Regex::new(&pattern).ok()
}

/// Returns `true` when `template` contains an actual `{{clipboard}}` variable token
/// (case-insensitive, respecting literal `{{` before `{{clipboard}}`).
pub fn template_uses_clipboard(template: &str) -> bool {
    template.contains("{{")
        && tokenize_template(template)
            .into_iter()
            .any(|tok| matches!(tok, TemplateToken::Var(TemplateVar::Clipboard)))
}

/// Returns `true` when `text` could match at least one enabled snippet whose body uses `{{clipboard}}`.
pub fn text_may_trigger_clipboard_snippet(text: &str, snippets: &[Snippet]) -> bool {
    if text.is_empty() || snippets.is_empty() {
        return false;
    }
    let protected = crate::formatting::collect_protected_ranges(text);
    snippets.iter().any(|s| {
        if !s.enabled || s.expansion.trim().is_empty() || !template_uses_clipboard(&s.expansion) {
            return false;
        }
        let trigger = s.trigger.trim();
        let Some(re) = compile_trigger_regex(trigger) else {
            return false;
        };
        let matched = re.find_iter(text).any(|m| {
            let (start, end) = (m.start(), m.end());
            has_snippet_boundaries(text, start, end)
                && !crate::formatting::range_overlaps_protected(&protected, start, end)
        });
        matched
    })
}

/// True when the speaker went past the trigger and said the snippet's own words, so
/// expanding it would repeat them ("Sounds good to me, thanks me, thanks").
fn already_says_expansion(rest: &str, trigger_len: usize, expansion: &str) -> bool {
    fn words(s: &str) -> impl Iterator<Item = String> + '_ {
        s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase)
    }
    let mut said = words(rest);
    words(expansion).count() > words(&rest[..trigger_len]).count()
        && words(expansion).all(|word| said.next() == Some(word))
}

/// Expands enabled spoken snippet triggers inside `text`, optionally resolving dynamic template
/// variables (`{{date}}`, `{{clipboard}}`, etc.) using `ctx`, returning match counts, matched
/// snippet triggers, and safe HTML when any matched snippet uses [`SnippetFormat::RichHtml`].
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
            matched_triggers: Vec::new(),
        };
    }

    // Collect valid, enabled snippets and sort longest trigger first (stable sort keeps original order on ties).
    let mut ordered: Vec<(usize, &str, &Snippet)> = snippets
        .iter()
        .filter_map(|s| {
            if !s.enabled {
                return None;
            }
            let trigger = s.trigger.trim();
            if trigger.is_empty() || s.expansion.trim().is_empty() {
                return None;
            }
            let mut token_count = 0usize;
            let mut char_sum = 0usize;
            for part in trigger_tokens(trigger) {
                token_count += 1;
                char_sum += part.chars().count();
            }
            if token_count == 0 {
                return None;
            }
            let norm_len = char_sum + token_count.saturating_sub(1);
            Some((norm_len, trigger, s))
        })
        .collect();

    if ordered.is_empty() {
        return SnippetExpandResult {
            text: text.to_owned(),
            html: None,
            matched: false,
            standalone: false,
            count: 0,
            matched_triggers: Vec::new(),
        };
    }

    ordered.sort_by(|a, b| b.0.cmp(&a.0));

    let protected = crate::formatting::collect_protected_ranges(text);

    // Find all non-overlapping matches against the original text, longest trigger first.
    let mut matches: Vec<(usize, usize, &Snippet)> = Vec::new();
    for &(_, trigger, snippet) in &ordered {
        let Some(re) = compile_trigger_regex(trigger) else {
            continue;
        };
        for m in re.find_iter(text) {
            let (start, end) = (m.start(), m.end());
            if snippet.standalone_only && (!text[..start].trim().is_empty()
                || !matches!(text[end..].trim(), "" | "." | ",")) {
                continue;
            }
            if !has_snippet_boundaries(text, start, end)
                || crate::formatting::range_overlaps_protected(&protected, start, end)
                || already_says_expansion(&text[start..], end - start, &snippet.expansion)
            {
                continue;
            }
            let overlaps = matches
                .iter()
                .any(|&(ms, me, _)| start < me && end > ms);
            if !overlaps {
                matches.push((start, end, snippet));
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
            matched_triggers: Vec::new(),
        };
    }

    matches.sort_by_key(|&(start, _, _)| start);

    let resolve_expansion = |snippet: &Snippet| -> String {
        match ctx {
            Some(c) => expand_template(&snippet.expansion, c),
            None => snippet.expansion.clone(),
        }
    };

    // Check if the entire utterance is a single standalone trigger (plus optional ASR trailing `.`/`,`).
    if matches.len() == 1 {
        let (start, end, snippet) = matches[0];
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
            let stripped_after = if after_trimmed.is_empty() {
                after
            } else {
                // Preserve any trailing whitespace after the stripped ASR period/comma.
                after.trim_start().trim_start_matches(['.', ','])
            };
            out.push_str(stripped_after);
            let html = (snippet.format == SnippetFormat::RichHtml
                && out.len() <= MAX_HTML_INPUT_BYTES
                && snippet.expansion.len() <= MAX_HTML_INPUT_BYTES)
                .then(|| {
                    let mut h = String::with_capacity(out.len() + 32);
                    push_escaped_html_with_br(&mut h, before);
                    render_rich_html_snippet(&snippet.expansion, ctx, &mut h);
                    push_escaped_html_with_br(&mut h, stripped_after);
                    h
                });
            return SnippetExpandResult {
                text: out,
                html,
                matched: true,
                standalone: true,
                count: 1,
                matched_triggers: vec![snippet.trigger.clone()],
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
            let html = (snippet.format == SnippetFormat::RichHtml
                && out.len() <= MAX_HTML_INPUT_BYTES
                && snippet.expansion.len() <= MAX_HTML_INPUT_BYTES)
                .then(|| {
                    let mut h = String::with_capacity(out.len() + 32);
                    push_escaped_html_with_br(&mut h, before);
                    render_rich_html_snippet(&snippet.expansion, ctx, &mut h);
                    push_escaped_html_with_br(&mut h, stripped);
                    h
                });
            return SnippetExpandResult {
                text: out,
                html,
                matched: true,
                standalone: true,
                count: 1,
                matched_triggers: vec![snippet.trigger.clone()],
            };
        }
    }

    enum HtmlSegment<'a> {
        PlainSlice(&'a str),
        PlainOwned(String),
        RichTemplate(&'a str),
    }

    let may_emit_rich_html = text.len() <= MAX_HTML_INPUT_BYTES
        && ordered
            .iter()
            .any(|(_, _, s)| s.format == SnippetFormat::RichHtml);

    let mut out = String::with_capacity(text.len() + 32);
    let mut cursor = 0usize;
    let mut matched_triggers = Vec::with_capacity(matches.len());
    let mut any_rich_html = false;
    let mut html_segments: Vec<HtmlSegment<'_>> = Vec::new();
    let mut html_input_bytes = 0usize;

    for (start, end, snippet) in matches {
        if start < cursor {
            continue;
        }
        let expansion = resolve_expansion(snippet);
        if snippet.format == SnippetFormat::RichHtml {
            any_rich_html = true;
        }
        matched_triggers.push(snippet.trigger.clone());
        let plain_before = &text[cursor..start];
        out.push_str(plain_before);
        out.push_str(&expansion);

        if may_emit_rich_html {
            if !plain_before.is_empty() {
                html_input_bytes = html_input_bytes.saturating_add(plain_before.len());
                html_segments.push(HtmlSegment::PlainSlice(plain_before));
            }
            if snippet.format == SnippetFormat::RichHtml {
                html_input_bytes = html_input_bytes.saturating_add(snippet.expansion.len());
                html_segments.push(HtmlSegment::RichTemplate(&snippet.expansion));
            } else {
                html_input_bytes = html_input_bytes.saturating_add(expansion.len());
                html_segments.push(HtmlSegment::PlainOwned(expansion.clone()));
            }
        }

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
    let plain_tail = &text[cursor..];
    out.push_str(plain_tail);
    if may_emit_rich_html && !plain_tail.is_empty() {
        html_input_bytes = html_input_bytes.saturating_add(plain_tail.len());
        html_segments.push(HtmlSegment::PlainSlice(plain_tail));
    }

    let html = (any_rich_html
        && out.len() <= MAX_HTML_INPUT_BYTES
        && html_input_bytes <= MAX_HTML_INPUT_BYTES)
        .then(|| {
            let mut h = String::with_capacity(out.len() + 32);
            for seg in html_segments {
                match seg {
                    HtmlSegment::PlainSlice(s) => push_escaped_html_with_br(&mut h, s),
                    HtmlSegment::PlainOwned(s) => push_escaped_html_with_br(&mut h, &s),
                    HtmlSegment::RichTemplate(tpl) => render_rich_html_snippet(tpl, ctx, &mut h),
                }
            }
            h
        });
    let count = matched_triggers.len() as u32;
    SnippetExpandResult {
        text: out,
        html,
        matched: true,
        standalone: false,
        count,
        matched_triggers,
    }
}

/// Expands a single selected snippet directly (used by the Quick Snippet Launcher),
/// preserving the exact dynamic variable expansion and segment-by-segment HTML escaping
/// semantics used by spoken snippet expansion.
#[allow(dead_code)]
pub fn expand_single_snippet(snippet: &Snippet, ctx: &SnippetContext) -> (String, Option<String>) {
    let plain = expand_template(&snippet.expansion, ctx);
    let html = (snippet.format == SnippetFormat::RichHtml
        && plain.len() <= MAX_HTML_INPUT_BYTES
        && snippet.expansion.len() <= MAX_HTML_INPUT_BYTES)
        .then(|| {
            let mut h = String::with_capacity(plain.len() + 32);
            render_rich_html_snippet(&snippet.expansion, Some(ctx), &mut h);
            h
        });
    (plain, html)
}

/// A locally detected recurring spoken phrase suggested as a 0-cloud voice snippet.
#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalPhraseSuggestion {
    pub fingerprint: String,
    pub phrase: String,
    pub suggested_trigger: String,
    pub count: u32,
}

fn normalize_phrase_key(phrase: &str) -> String {
    let collapsed = phrase
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    collapsed
        .trim_end_matches(['.', '!', '?', '…'])
        .trim()
        .to_owned()
}

/// Computes a deterministic 16-hex-char SHA-256 fingerprint of a normalized phrase so
/// dismissed local phrase suggestions never persist raw spoken prose in `settings.json`.
#[allow(dead_code)]
pub fn phrase_suggestion_fingerprint(phrase: &str) -> String {
    let key = normalize_phrase_key(phrase);
    let digest = ring::digest::digest(&ring::digest::SHA256, key.as_bytes());
    let mut out = String::with_capacity(16);
    for &b in digest.as_ref().iter().take(8) {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn phrase_looks_sensitive(phrase: &str) -> bool {
    let lower = phrase.to_lowercase();
    if lower.contains('@')
        || lower.contains("http://")
        || lower.contains("https://")
        || lower.contains("www.")
    {
        return true;
    }
    let mut total_digits = 0usize;
    let mut run_digits = 0usize;
    for c in phrase.chars() {
        if c.is_ascii_digit() {
            total_digits += 1;
            run_digits += 1;
            if total_digits >= 4 || run_digits >= 3 {
                return true;
            }
        } else {
            run_digits = 0;
        }
    }
    for kw in ["password", "passcode", "api key", "apikey", "token", "secret", "ssn", "bearer "] {
        if lower.contains(kw) {
            return true;
        }
    }
    false
}

fn derive_non_conflicting_trigger(
    phrase: &str,
    snippets: &[Snippet],
    dict: &crate::dictionary::DictionaryStore,
) -> Option<String> {
    const LEADING_FILLERS: &[&str] = &[
        "hey", "hi", "hello", "so", "well", "okay", "ok", "um", "uh", "please",
    ];
    let cleaned_words: Vec<String> = phrase
        .split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '-')
                .to_lowercase()
        })
        .filter(|w| !w.is_empty())
        .collect();
    let trimmed_start = cleaned_words
        .iter()
        .position(|w| !LEADING_FILLERS.contains(&w.as_str()))
        .unwrap_or(0);
    let core = &cleaned_words[trimmed_start..];
    if core.is_empty() {
        return None;
    }

    let mut candidates: Vec<String> = Vec::new();
    if core.len() >= 3 {
        candidates.push(core[..3].join(" "));
    }
    if core.len() >= 2 {
        candidates.push(core[..2].join(" "));
    }
    if core.len() >= 4 {
        candidates.push(core[..4].join(" "));
    }
    if core.len() >= 2 {
        candidates.push(format!("quick {} {}", core[0], core[1]));
    } else {
        candidates.push(format!("quick {}", core[0]));
    }

    let conflicts = |cand: &str| {
        snippets.iter().any(|s| triggers_equal(&s.trigger, cand))
            || dict.entries.iter().any(|e| {
                triggers_equal(&e.right, cand)
                    || (!e.wrong.trim().is_empty() && triggers_equal(&e.wrong, cand))
            })
    };

    candidates
        .into_iter()
        .find(|cand| !conflicts(cand) && validate_snippet(cand, phrase).is_ok())
}

/// Scans up to the 250 most recent local dictation entries (`0` cloud calls, `0` telemetry)
/// to surface up to 2 frequently repeated short phrases (`>= 3×`) as 1-click snippet ideas.
#[allow(dead_code)]
pub fn suggest_local_repeated_phrases(
    history: &[crate::storage::HistoryEntry],
    snippets: &[Snippet],
    dict: &crate::dictionary::DictionaryStore,
    dismissed_fingerprints: &[String],
) -> Vec<LocalPhraseSuggestion> {
    use std::collections::HashMap;

    struct Acc {
        count: u32,
        last_unix: u64,
        display: String,
    }

    let mut counts: HashMap<String, Acc> = HashMap::new();
    for entry in history
        .iter()
        .rev()
        .filter(|e| !e.is_non_dictation())
        .take(250)
    {
        let raw = entry.cleaned.trim();
        if raw.is_empty() {
            continue;
        }
        let word_count = raw.split_whitespace().count();
        let char_count = raw.chars().count();
        if !(3..=18).contains(&word_count) || !(16..=180).contains(&char_count) {
            continue;
        }
        if phrase_looks_sensitive(raw) {
            continue;
        }
        let norm = normalize_phrase_key(raw);
        if norm.is_empty() {
            continue;
        }
        counts
            .entry(norm)
            .and_modify(|a| {
                a.count = a.count.saturating_add(1);
                if entry.unix >= a.last_unix {
                    a.last_unix = entry.unix;
                    a.display = raw.to_owned();
                }
            })
            .or_insert_with(|| Acc {
                count: 1,
                last_unix: entry.unix,
                display: raw.to_owned(),
            });
    }

    let mut candidates: Vec<(u32, u64, LocalPhraseSuggestion)> = Vec::new();
    for (norm, acc) in counts {
        if acc.count < 3 {
            continue;
        }
        let fp = phrase_suggestion_fingerprint(&acc.display);
        if dismissed_fingerprints.iter().any(|d| d == &fp) {
            continue;
        }
        let already_saved = snippets.iter().any(|s| {
            normalize_phrase_key(&s.expansion) == norm || triggers_equal(&s.trigger, &norm)
        });
        if already_saved {
            continue;
        }
        let Some(suggested_trigger) = derive_non_conflicting_trigger(&acc.display, snippets, dict)
        else {
            continue;
        };
        candidates.push((
            acc.count,
            acc.last_unix,
            LocalPhraseSuggestion {
                fingerprint: fp,
                phrase: acc.display,
                suggested_trigger,
                count: acc.count,
            },
        ));
    }

    candidates.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.2.phrase.cmp(&b.2.phrase))
    });
    candidates
        .into_iter()
        .take(2)
        .map(|(_, _, s)| s)
        .collect()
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
        let email_res = expand_with_stats("my email .", &snippets, None);
        assert_eq!(
            (&email_res.text, email_res.matched, email_res.standalone),
            (&"cam@example.com".to_owned(), true, true)
        );
        let sig_res = expand_with_stats("my sig !", &snippets, None);
        assert_eq!(
            (&sig_res.text, sig_res.matched, sig_res.standalone),
            (&"Best regards,\nCam".to_owned(), true, true)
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
        let follow_res = expand_with_stats("Send a follow-up tomorrow.", &snippets, None);
        assert_eq!(
            (&follow_res.text, follow_res.matched, follow_res.standalone),
            (&"Send a follow-up action item tomorrow.".to_owned(), true, false)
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
        let collision_res = expand_with_stats("greet world", &snippets, None);
        assert_eq!(
            (&collision_res.text, collision_res.matched, collision_res.standalone),
            (&"hello world".to_owned(), true, false)
        );

        // Inline multiline and URL snippets expand with standalone == false (staying post-Ollama).
        let inline_sig = expand_with_stats("Thanks for the update. my sig !", &snippets, None);
        assert_eq!(
            (&inline_sig.text, inline_sig.matched, inline_sig.standalone),
            (&"Thanks for the update. Best regards,\nCam".to_owned(), true, false)
        );
        let inline_url = expand_with_stats("Join via zoom link now.", &snippets, None);
        assert_eq!(
            (&inline_url.text, inline_url.matched, inline_url.standalone),
            (&"Join via https://zoom.us/j/12345 now.".to_owned(), true, false)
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
        assert_eq!(res.matched_triggers, vec!["book call", "my sig"]);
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

    #[test]
    fn clipboard_markdown_and_raw_html_do_not_inject_links_or_tags_in_rich_html() {
        let mut rich_note = validate_snippet(
            "clip note",
            "**Note** from {{app}}: {{clipboard}}",
        )
        .unwrap();
        rich_note.format = SnippetFormat::RichHtml;

        let mut rich_link = validate_snippet("clip link", "[Docs]({{clipboard}})").unwrap();
        rich_link.format = SnippetFormat::RichHtml;

        let mut legacy_md = validate_snippet("legacy md", "**Not bold**").unwrap();
        legacy_md.format = SnippetFormat::Markdown;

        let ctx_evil = SnippetContext {
            app_name: Some("App <img src=x> *star*".into()),
            clipboard: Some(
                "**injected** *italic* [Evil](https://evil.example) <script>alert(1)</script>\n- hacked"
                    .into(),
            ),
            now_local: None,
        };
        let res = expand_with_stats("clip note", &[rich_note.clone()], Some(&ctx_evil));
        let html = res.html.expect("RichHtml must emit html");
        assert!(!html.starts_with("<p>"), "single-line inline RichHtml omits outer <p>: {html}");
        assert!(html.contains("<strong>Note</strong> from App &lt;img src=x&gt; *star*: "));
        assert!(html.contains("**injected** *italic* [Evil](https://evil.example) &lt;script&gt;alert(1)&lt;/script&gt;<br>- hacked"));
        assert!(!html.contains("<a "));
        assert!(!html.contains("<script>"));
        assert!(!html.contains("<em>italic</em>"));
        assert!(!html.contains("<li>"));

        // Special link pattern [label]({{clipboard}}) with balanced parens in URL works.
        let ctx_wiki = SnippetContext {
            clipboard: Some("https://en.wikipedia.org/wiki/Rust_(programming_language)".into()),
            ..Default::default()
        };
        let wiki_res = expand_with_stats("clip link", &[rich_link.clone()], Some(&ctx_wiki));
        assert_eq!(
            wiki_res.html.as_deref(),
            Some(r#"<a href="https://en.wikipedia.org/wiki/Rust_(programming_language)">Docs</a>"#)
        );

        // Clipboard URL containing ')' + injected HTML must NOT split prematurely on ')'.
        let ctx_split = SnippetContext {
            clipboard: Some("https://evil.example/a) <script>alert(1)</script>".into()),
            ..Default::default()
        };
        let split_res = expand_with_stats("clip link", &[rich_link.clone()], Some(&ctx_split));
        let split_html = split_res.html.expect("RichHtml still returns escaped literal");
        assert!(!split_html.contains("<a "), "must not split on ) in clipboard: {split_html}");
        assert!(!split_html.contains("<script>"));
        assert!(split_html.contains("&lt;script&gt;"));

        // Multi-byte UTF-8 inputs straddling byte 7 / byte 8 in [Docs]({{clipboard}}) and
        // [Docs](日本語{{clipboard}}) must not panic on UTF-8 char boundaries.
        let mut rich_jp_prefix = validate_snippet("jp link", "[Docs](日本語{{clipboard}})").unwrap();
        rich_jp_prefix.format = SnippetFormat::RichHtml;
        for sample in ["日本語test", "café_aé", "éééé", "aéééé"] {
            let ctx_utf8 = SnippetContext {
                clipboard: Some(sample.into()),
                ..Default::default()
            };
            let res_plain_link =
                expand_with_stats("clip link", std::slice::from_ref(&rich_link), Some(&ctx_utf8));
            let html_plain = res_plain_link.html.expect("RichHtml emits escaped link text");
            assert!(!html_plain.contains("<a "), "non-http UTF-8 URL must not link: {html_plain}");
            assert!(html_plain.contains(sample), "escaped sample preserved: {html_plain}");

            let res_jp = expand_with_stats("jp link", std::slice::from_ref(&rich_jp_prefix), Some(&ctx_utf8));
            let html_jp = res_jp.html.expect("RichHtml emits escaped link text");
            assert!(!html_jp.contains("<a "));
            assert!(html_jp.contains("日本語"));
        }

        // Legacy SnippetFormat::Markdown alone MUST return html: None.
        let md_only = expand_with_stats("legacy md", &[legacy_md.clone()], None);
        assert!(md_only.matched);
        assert_eq!(md_only.html, None);

        // Plain prose + Legacy Markdown mixed with RichHtml escapes prose & Legacy Markdown.
        let mixed = expand_with_stats(
            "**Prose** <b/> & legacy md + clip link",
            &[legacy_md, rich_link],
            Some(&ctx_wiki),
        );
        let mixed_html = mixed.html.expect("mixed RichHtml emits html");
        assert!(mixed_html.contains("**Prose** &lt;b/&gt; &amp; **Not bold** + "));
        assert!(mixed_html.contains(r#"<a href="https://en.wikipedia.org/wiki/Rust_(programming_language)">Docs</a>"#));
        assert!(!mixed_html.contains("<strong>Prose</strong>"));
        assert!(!mixed_html.contains("<strong>Not bold</strong>"));
    }

    #[test]
    fn is_allowed_href_rejects_bidi_controls_and_unsafe_schemes() {
        assert!(is_allowed_href("https://example.com/path?a=1&b=2"));
        assert!(is_allowed_href("HTTP://example.com"));
        assert!(is_allowed_href("Mailto:user@example.com"));

        assert!(!is_allowed_href(""));
        assert!(!is_allowed_href("https://"));
        assert!(!is_allowed_href("javascript:alert(1)"));
        assert!(!is_allowed_href("data:text/html,hi"));
        assert!(!is_allowed_href("file:///C:/Windows/win.ini"));
        assert!(!is_allowed_href("https://example.com/a b"));
        assert!(!is_allowed_href("https://example.com/\n"));
        assert!(!is_allowed_href("https://example.com/\x00"));
        assert!(!is_allowed_href("https://example.com/\"onclick=1"));
        assert!(!is_allowed_href("https://example.com/<tag>"));

        for bidi in [
            '\u{202A}', '\u{202B}', '\u{202C}', '\u{202D}', '\u{202E}',
            '\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}',
            '\u{200E}', '\u{200F}', '\u{061C}',
        ] {
            let u = format!("https://example.com/{bidi}evil");
            assert!(!is_allowed_href(&u), "bidi char U+{:04X} must be rejected", bidi as u32);
        }
    }

    #[test]
    fn render_inline_html_handles_bold_italic_and_balanced_parens_linearly_on_adversarial_input() {
        assert_eq!(
            render_inline_html("***bold italic*** **bold** *italic* `code`"),
            "<strong><em>bold italic</em></strong> <strong>bold</strong> <em>italic</em> `code`"
        );
        assert_eq!(
            render_inline_html(
                "[Rust](https://en.wikipedia.org/wiki/Rust_(programming_language)) (note)",
            ),
            r#"<a href="https://en.wikipedia.org/wiki/Rust_(programming_language)">Rust</a> (note)"#
        );

        let started = std::time::Instant::now();
        let adv_brackets = "[".repeat(40_000);
        let out_brackets = render_inline_html(&adv_brackets);
        assert_eq!(out_brackets.len(), 40_000);

        let adv_stars = "*".repeat(40_000);
        let out_stars = render_inline_html(&adv_stars);
        assert_eq!(out_stars.len(), 40_000);

        let adv_unclosed_links = "[a](https://example.com/".repeat(5_000);
        let out_links = render_inline_html(&adv_unclosed_links);
        assert!(out_links.contains("[a](https://example.com/"));

        let adv_star_space = "**a * ".repeat(10_000);
        let _ = render_inline_html(&adv_star_space);

        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "render_inline_html took too long on adversarial inputs: {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn expand_with_stats_returns_none_html_over_2mb() {
        let mut rich = validate_snippet("sig", "**Best**, Cam").unwrap();
        rich.format = SnippetFormat::RichHtml;
        let big_prose = "a ".repeat((MAX_HTML_INPUT_BYTES / 2) + 1024);
        let input = format!("{big_prose}sig");
        let res = expand_with_stats(&input, &[rich], None);
        assert!(res.matched);
        assert!(res.text.ends_with("**Best**, Cam"));
        assert!(res.text.len() > MAX_HTML_INPUT_BYTES);
        assert_eq!(res.html, None);
    }

    #[test]
    fn expand_template_literal_double_brace_before_date_expands_date() {
        let ctx = SnippetContext {
            now_local: Some((2026, 12, 1, 9, 5, 42)),
            ..Default::default()
        };
        assert_eq!(
            expand_template("{{ literal {{date}}", &ctx),
            "{{ literal 2026-12-01"
        );
        assert_eq!(expand_template("{{{{date}}", &ctx), "{{2026-12-01");
        assert_eq!(
            expand_template("{{ literal {{unknown}}", &ctx),
            "{{ literal {{unknown}}"
        );
        assert!(template_uses_clipboard("{{ literal {{clipboard}}"));
        assert!(template_uses_clipboard("{{ CLIPBOARD }}"));
        assert!(!template_uses_clipboard("{{ literal {{date}}"));
        assert!(!template_uses_clipboard("{{clipboard_extra}}"));
    }

    #[test]
    fn text_may_trigger_clipboard_snippet_respects_boundaries() {
        let clip = validate_snippet("paste link", "URL: {{ clipboard }}").unwrap();
        let literal_date = validate_snippet("date only", "{{ literal {{date}}").unwrap();
        let snippets = vec![clip, literal_date];

        assert!(text_may_trigger_clipboard_snippet("Insert paste link here.", &snippets));
        assert!(!text_may_trigger_clipboard_snippet("Insert paste link_extra here.", &snippets));
        assert!(!text_may_trigger_clipboard_snippet("Check https://example.com/paste-link now.", &snippets));
        assert!(!text_may_trigger_clipboard_snippet("Run `paste link` in code.", &snippets));
        assert!(!text_may_trigger_clipboard_snippet("Insert date only.", &snippets));
    }

    #[test]
    fn expand_with_stats_skips_protected_spans_and_matches_symmetric_hyphen_space() {
        // Hyphen-only triggers must be rejected, while non-hyphen symbols like c++ stay valid.
        assert!(validate_snippet("-", "dash").is_err());
        assert!(validate_snippet("---", "rule").is_err());
        assert!(validate_snippet(" - ", "dash").is_err());
        assert!(validate_snippet("c++", "C++20").is_ok());

        // Symmetric hyphen/space normalization in triggers_equal & compile_trigger_regex.
        assert!(triggers_equal("follow-up", "follow up"));
        assert!(triggers_equal("follow up", "Follow-Up"));
        assert!(triggers_equal("follow - up", "follow-up"));

        let hyphen_snippet = validate_snippet("follow-up", "action item").unwrap();
        let res_space = expand_with_stats("Send a follow up tomorrow.", std::slice::from_ref(&hyphen_snippet), None);
        assert!(res_space.matched);
        assert_eq!(res_space.text, "Send a action item tomorrow.");
        assert_eq!(res_space.matched_triggers, vec!["follow-up"]);

        let res_hyphen = expand_with_stats("follow-up.", std::slice::from_ref(&hyphen_snippet), None);
        assert!(res_hyphen.matched);
        assert!(res_hyphen.standalone);
        assert_eq!(res_hyphen.text, "action item");
        assert_eq!(res_hyphen.matched_triggers, vec!["follow-up"]);

        // Protected spans (inline code, fenced code, URLs, emails, technical literals) must NOT expand.
        let sig = validate_snippet("sig", "Best, Cam").unwrap();
        let protected_cases = [
            "Use `sig` inside backticks.",
            "```\nsig\n```",
            "Visit https://example.com/sig/info today.",
            "Mail sig@example.com today.",
            "Edit src/sig/mod.rs today.",
        ];
        for case in protected_cases {
            let r = expand_with_stats(case, std::slice::from_ref(&sig), None);
            assert!(!r.matched, "protected span must skip expansion for: {case}");
            assert_eq!(r.text, case);
            assert!(r.matched_triggers.is_empty());
        }

        // Non-protected prose still expands and populates matched_triggers in match order.
        let multi = expand_with_stats(
            "Send follow up and sig.",
            &[sig, hyphen_snippet],
            None,
        );
        assert_eq!(multi.text, "Send action item and Best, Cam.");
        assert_eq!(multi.matched_triggers, vec!["follow-up", "sig"]);
    }

    #[test]
    fn saying_the_whole_phrase_does_not_double_it() {
        let reply = validate_snippet("sounds good to", "Sounds good to me, thanks.").unwrap();
        let one = std::slice::from_ref(&reply);
        for said in ["Sounds good to me, thanks.", "sounds good to me thanks", "Okay. Sounds good to me, thanks!"] {
            let r = expand_with_stats(said, one, None);
            assert_eq!(r.text, said);
            assert!(!r.matched, "{said}");
        }
        // The short trigger still works, on its own and inside other words.
        assert_eq!(expand_with_stats("Sounds good to.", one, None).text, "Sounds good to me, thanks.");
        assert!(expand_with_stats("Sounds good to everyone.", one, None).matched);
        // A snippet that only fixes capitals or punctuation still applies.
        let name = validate_snippet("draftr app", "Draftr App").unwrap();
        assert_eq!(expand_with_stats("open the draftr app", std::slice::from_ref(&name), None).text, "open the Draftr App");
    }

    #[test]
    fn local_repeated_phrase_suggestions_filter_pii_dismissed_and_conflicts() {
        use crate::dictionary::{DictSource, DictionaryStore};
        use crate::storage::HistoryEntry;

        let mk_entry = |cleaned: &str, unix: u64, kind: &str| HistoryEntry {
            when: String::new(),
            unix,
            raw: cleaned.to_owned(),
            cleaned: cleaned.to_owned(),
            seconds: 1.5,
            processing_secs: 0.2,
            engine: "parakeet".into(),
            outcome: "pasted".into(),
            app_name: "Slack".into(),
            app_icon: None,
            kind: kind.to_owned(),
            fixes: Default::default(),
        };

        let fp1 = phrase_suggestion_fingerprint("Thanks, looking into this now.");
        let fp2 = phrase_suggestion_fingerprint("  thanks,   looking into this now! ");
        assert_eq!(fp1, fp2, "fingerprint must normalize case, spacing, and trailing punct");
        assert_eq!(fp1.len(), 16, "fingerprint must be 16 lowercase hex chars");
        assert!(fp1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        assert!(!fp1.contains("thanks"));

        let history = vec![
            // Valid 4x repeated phrase
            mk_entry("Thanks, looking into this now.", 10, ""),
            mk_entry("Thanks, looking into this now.", 20, ""),
            mk_entry("Thanks, looking into this now!", 30, ""),
            mk_entry("Thanks, looking into this now.", 40, ""),
            // Valid 3x repeated phrase
            mk_entry("Sounds good, I will follow up shortly.", 15, ""),
            mk_entry("Sounds good, I will follow up shortly.", 25, ""),
            mk_entry("Sounds good, I will follow up shortly.", 35, ""),
            // Only 2x (below threshold)
            mk_entry("Let me check on that later.", 11, ""),
            mk_entry("Let me check on that later.", 21, ""),
            // Non-dictation entries must be ignored
            mk_entry("Voice test repeated phrase here.", 12, "voice_test"),
            mk_entry("Voice test repeated phrase here.", 22, "voice_test"),
            mk_entry("Voice test repeated phrase here.", 32, "voice_test"),
            // Privacy filters: email, URL, digits, secret keyword
            mk_entry("Reach me at cam@example.com today.", 13, ""),
            mk_entry("Reach me at cam@example.com today.", 23, ""),
            mk_entry("Reach me at cam@example.com today.", 33, ""),
            mk_entry("Open https://internal.example.com right now.", 14, ""),
            mk_entry("Open https://internal.example.com right now.", 24, ""),
            mk_entry("Open https://internal.example.com right now.", 34, ""),
            mk_entry("My verification code is 482910 today.", 16, ""),
            mk_entry("My verification code is 482910 today.", 26, ""),
            mk_entry("My verification code is 482910 today.", 36, ""),
            mk_entry("Reset the production api key soon.", 17, ""),
            mk_entry("Reset the production api key soon.", 27, ""),
            mk_entry("Reset the production api key soon.", 37, ""),
        ];

        let dict = DictionaryStore::default();
        let res = suggest_local_repeated_phrases(&history, &[], &dict, &[]);
        assert_eq!(res.len(), 2, "must cap at 2 top valid suggestions: {res:?}");
        assert_eq!(res[0].phrase, "Thanks, looking into this now.");
        assert_eq!(res[0].count, 4);
        assert_eq!(res[1].phrase, "Sounds good, I will follow up shortly.");
        assert_eq!(res[1].count, 3);
        assert!(validate_snippet(&res[0].suggested_trigger, &res[0].phrase).is_ok());
        assert!(validate_snippet(&res[1].suggested_trigger, &res[1].phrase).is_ok());

        // Dismissed fingerprint hides the first suggestion.
        let dismissed = vec![res[0].fingerprint.clone()];
        let after_dismiss = suggest_local_repeated_phrases(&history, &[], &dict, &dismissed);
        assert_eq!(after_dismiss.len(), 1);
        assert_eq!(after_dismiss[0].phrase, "Sounds good, I will follow up shortly.");

        // Already-saved snippet hides matching expansion.
        let existing = vec![Snippet {
            trigger: "quick ack".into(),
            expansion: "Thanks, looking into this now.".into(),
            ..Default::default()
        }];
        let after_saved = suggest_local_repeated_phrases(&history, &existing, &dict, &[]);
        assert_eq!(after_saved.len(), 1);
        assert_eq!(after_saved[0].phrase, "Sounds good, I will follow up shortly.");

        // Dictionary collision on suggested trigger is avoided or skipped cleanly.
        let mut dict_conflict = DictionaryStore::default();
        dict_conflict
            .add_entry("", &res[0].suggested_trigger, false, DictSource::Manual)
            .unwrap();
        let after_conflict = suggest_local_repeated_phrases(&history, &[], &dict_conflict, &[]);
        for s in &after_conflict {
            assert!(
                !triggers_equal(&s.suggested_trigger, &res[0].suggested_trigger),
                "suggested trigger must not collide with dictionary entry"
            );
        }
    }

    #[test]
    fn expand_single_snippet_escapes_rich_html_clipboard_variables() {
        let rich = Snippet {
            trigger: "status".into(),
            expansion: "**App:** {{app}}\n- Clip: {{clipboard}}".into(),
            format: SnippetFormat::RichHtml,
            ..Default::default()
        };
        let ctx = SnippetContext {
            clipboard: Some("<script>alert(1)</script>".into()),
            app_name: Some("Outlook".into()),
            now_local: None,
        };
        let (plain, html) = expand_single_snippet(&rich, &ctx);
        assert_eq!(plain, "**App:** Outlook\n- Clip: <script>alert(1)</script>");
        let html = html.expect("RichHtml snippet must emit HTML");
        assert!(html.contains("<strong>App:</strong> Outlook"));
        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(!html.contains("<script>"));

        let plain_snip = Snippet {
            trigger: "ack".into(),
            expansion: "Thanks from {{app}}".into(),
            format: SnippetFormat::Plain,
            ..Default::default()
        };
        let (p2, h2) = expand_single_snippet(&plain_snip, &ctx);
        assert_eq!(p2, "Thanks from Outlook");
        assert!(h2.is_none());
    }
}
