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

/// Neutralize XML boundary tags inside untrusted content using bracket notation (without HTML-entity
/// mangling) and wrap in `<tag>\n...\n</tag>` so user/dictation text cannot break out of its delimiter.
pub fn wrap_untrusted_xml(tag: &str, content: &str) -> String {
    static BOUNDARY_TAGS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)<\s*(/?\s*(?:draft|edit_request|annotations_to_apply|resolved_annotations|project_context|toolbox_context|transcript|feedback|segment_summaries|question|writing_style_examples|my_notes|selected_text|voice_command|user_text)\b[^>\n]*)(>?)")
            .unwrap()
    });
    let tag = sanitize_xml_tag(tag);
    let mut neutralized = BOUNDARY_TAGS
        .replace_all(content, |caps: &regex::Captures| {
            let inner = &caps[1];
            if &caps[2] == ">" {
                format!("[{inner}]")
            } else {
                format!("[{inner}")
            }
        })
        .into_owned();
    if !matches!(
        tag.to_ascii_lowercase().as_str(),
        "draft"
            | "edit_request"
            | "annotations_to_apply"
            | "resolved_annotations"
            | "project_context"
            | "toolbox_context"
            | "transcript"
            | "feedback"
            | "segment_summaries"
            | "question"
            | "writing_style_examples"
            | "my_notes"
            | "selected_text"
            | "voice_command"
            | "user_text"
    ) {
        let pattern = format!(r"(?i)<\s*(/?\s*{}\b[^>\n]*)(>?)", regex::escape(&tag));
        if let Ok(re) = Regex::new(&pattern) {
            neutralized = re
                .replace_all(&neutralized, |caps: &regex::Captures| {
                    let inner = &caps[1];
                    if &caps[2] == ">" {
                        format!("[{inner}]")
                    } else {
                        format!("[{inner}")
                    }
                })
                .into_owned();
        }
    }
    format!("<{tag}>\n{neutralized}\n</{tag}>")
}
