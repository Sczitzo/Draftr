//! Shared untrusted XML boundary neutralization used by both `draftr` (`src/cleanup.rs`)
//! and headless `draftr-cli` (`src/bin/draftr_cli.rs`), keeping `draftr-cli.exe` completely
//! free of GUI (`eframe`/`egui`) and audio (`cpal`) dependencies.

use regex::Regex;
use std::sync::LazyLock;

fn sanitize_xml_tag(tag: &str) -> String {
    let clean: String = tag
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if clean.is_empty() {
        "input".to_owned()
    } else {
        clean
    }
}

const BOUNDARY_TAG_LIST: &[&str] = &[
    "draft",
    "edit_request",
    "annotations_to_apply",
    "resolved_annotations",
    "project_context",
    "toolbox_context",
    "transcript",
    "feedback",
    "segment_summaries",
    "question",
    "writing_style_examples",
    "my_notes",
    "selected_text",
    "voice_command",
    "user_text",
    "meeting_context",
    "skill_instructions",
    "user_question",
];

fn neutralize_with_regex(re: &Regex, content: &str) -> String {
    re.replace_all(content, |caps: &regex::Captures| {
        let inner = &caps[1];
        if &caps[2] == ">" {
            format!("[{inner}]")
        } else {
            format!("[{inner}")
        }
    })
    .into_owned()
}

/// Neutralize XML boundary tags inside untrusted content using bracket notation (without HTML-entity
/// mangling) and wrap in `<tag>\n...\n</tag>` so user/dictation text cannot break out of its delimiter.
pub fn wrap_untrusted_xml(tag: &str, content: &str) -> String {
    static BOUNDARY_TAGS: LazyLock<Regex> = LazyLock::new(|| {
        let joined = BOUNDARY_TAG_LIST.join("|");
        Regex::new(&format!(r"(?i)<\s*(/?\s*(?:{joined})\b[^>\n]*)(>?)")).unwrap()
    });
    let tag = sanitize_xml_tag(tag);
    let mut neutralized = neutralize_with_regex(&BOUNDARY_TAGS, content);
    let lower = tag.to_ascii_lowercase();
    if !BOUNDARY_TAG_LIST.contains(&lower.as_str()) {
        let pattern = format!(r"(?i)<\s*(/?\s*{}\b[^>\n]*)(>?)", regex::escape(&tag));
        if let Ok(re) = Regex::new(&pattern) {
            neutralized = neutralize_with_regex(&re, &neutralized);
        }
    }
    format!("<{tag}>\n{neutralized}\n</{tag}>")
}
