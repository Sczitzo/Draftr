use crate::cleanup::{self, ResolvedTarget};
use crate::storage::{self, Favorite, PromptTarget};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

const MAX_TEXT_BYTES: usize = 1_048_576;
const FORMAT_VERSION: u8 = 1;
const MAX_ARCHIVED_DRAFTS: usize = 50;
const MAX_REVISIONS_PER_DRAFT: usize = 30;
const MAX_RETAINED_ITEMS: usize = 50;

fn normalize_line_endings(text: &str) -> String {
    if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text.to_owned()
    }
}

fn matches_editor_text(saved: &str, editor: &str) -> bool {
    saved == editor || normalize_line_endings(saved) == normalize_line_endings(editor)
}

#[derive(Clone, Deserialize, Serialize)]
struct Revision {
    text: String,
    kind: String,
    #[serde(default)]
    by: Option<String>,
    #[serde(default)]
    score: Option<Assessment>,
    #[serde(default)]
    stale: bool,
}

const REQUIRED_CRITERIA: [&str; 6] = [
    "clarity",
    "context",
    "task",
    "constraints",
    "success_criteria",
    "format",
];

fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

fn extract_gap_from_object(map: &serde_json::Map<String, Value>) -> Option<String> {
    ["issue", "gap", "text", "description"]
        .iter()
        .find_map(|key| {
            map.get(*key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        })
}

fn deserialize_gaps<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let Some(value) = Option::<Value>::deserialize(deserializer)? else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    match value {
        Value::Null => {}
        Value::String(s) => {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                out.push(trimmed.to_owned());
            }
        }
        Value::Object(map) => {
            if let Some(gap) = extract_gap_from_object(&map) {
                out.push(gap);
            }
        }
        Value::Array(items) => {
            for item in items {
                match item {
                    Value::String(s) => {
                        let trimmed = s.trim();
                        if !trimmed.is_empty() {
                            out.push(trimmed.to_owned());
                        }
                    }
                    Value::Object(map) => {
                        if let Some(gap) = extract_gap_from_object(&map) {
                            out.push(gap);
                        }
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
    Ok(out)
}

fn extract_fenced_blocks(text: &str) -> Vec<&str> {
    let mut blocks = Vec::new();
    let mut cursor = 0;
    while let Some(rel_open) = text[cursor..].find("```") {
        let open = cursor + rel_open;
        let after_ticks = &text[open + 3..];
        let (body_start_rel, inline_close) = match after_ticks.find('\n') {
            Some(nl) => {
                let info = &after_ticks[..nl];
                if let Some(c) = info.find("```") {
                    (0, Some(c))
                } else {
                    (nl + 1, None)
                }
            }
            None => (0, after_ticks.find("```")),
        };
        if let Some(close_rel) = inline_close {
            let block = after_ticks[..close_rel].trim();
            if !block.is_empty() {
                blocks.push(block);
            }
            cursor = open + 3 + close_rel + 3;
            continue;
        }
        let body_start = open + 3 + body_start_rel;
        let rest = &text[body_start..];
        let mut line_close: Option<(usize, usize)> = None;
        let mut line_offset = 0;
        for line in rest.split_inclusive('\n') {
            if line.trim_start().starts_with("```") {
                let ticks_rel = line.find("```").unwrap();
                line_close = Some((line_offset, line_offset + ticks_rel + 3));
                break;
            }
            line_offset += line.len();
        }
        if let Some((close_body_end, next_cursor_rel)) = line_close {
            let block = rest[..close_body_end].trim();
            if !block.is_empty() {
                blocks.push(block);
            }
            cursor = body_start + next_cursor_rel;
        } else if let Some(close_rel) = rest.find("```") {
            let block = rest[..close_rel].trim();
            if !block.is_empty() {
                blocks.push(block);
            }
            cursor = body_start + close_rel + 3;
        } else {
            let block = rest.trim();
            if !block.is_empty() {
                blocks.push(block);
            }
            break;
        }
    }
    blocks
}

#[derive(Clone, Deserialize, Serialize)]
struct Assessment {
    score: f64,
    criteria: BTreeMap<String, f64>,
    #[serde(default, deserialize_with = "deserialize_gaps")]
    gaps: Vec<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    improved: String,
    #[serde(default)]
    by: String,
    #[serde(default)]
    feedback_id: Option<u64>,
}

impl Assessment {
    fn parse_json_candidate(text: &str) -> Option<Self> {
        let trimmed = text.trim();
        if let Ok(parsed) = serde_json::from_str::<Self>(trimmed) {
            return Some(parsed);
        }
        let mut idx = 0;
        while idx < trimmed.len() {
            let Some(rel) = trimmed[idx..].find('{') else {
                break;
            };
            let start = idx + rel;
            let mut depth = 0usize;
            let mut in_string = false;
            let mut escaped = false;
            let mut end_pos = None;
            for (offset, ch) in trimmed[start..].char_indices() {
                if in_string {
                    if escaped {
                        escaped = false;
                    } else if ch == '\\' {
                        escaped = true;
                    } else if ch == '"' {
                        in_string = false;
                    }
                } else {
                    match ch {
                        '"' => in_string = true,
                        '{' => depth += 1,
                        '}' => {
                            depth -= 1;
                            if depth == 0 {
                                end_pos = Some(start + offset);
                                break;
                            }
                        }
                        _ => {}
                    }
                }
            }
            if let Some(end) = end_pos {
                if let Ok(parsed) = serde_json::from_str::<Self>(&trimmed[start..=end]) {
                    return Some(parsed);
                }
            }
            idx = start + 1;
        }
        None
    }

    fn parse(output: &str, by: String, id: u64) -> Option<Self> {
        let stripped = cleanup::strip_think(output);
        let trimmed = stripped.trim();
        let parsed = extract_fenced_blocks(trimmed)
            .into_iter()
            .find_map(Self::parse_json_candidate)
            .or_else(|| Self::parse_json_candidate(trimmed));
        let mut result = parsed?;
        if !(1.0..=10.0).contains(&result.score)
            || !REQUIRED_CRITERIA.iter().all(|key| {
                result
                    .criteria
                    .get(*key)
                    .is_some_and(|score| (1.0..=5.0).contains(score))
            })
        {
            return None;
        }
        result.criteria.retain(|key, _| REQUIRED_CRITERIA.contains(&key.as_str()));
        // Fast/small judge models occasionally emit `score` on the 1..5 criteria scale
        // (e.g., criteria avg 3.8/5 -> score: 4) instead of 1..10. Normalize that clearly
        // so Refine does not stall at 4/10 when criteria are strong.
        let avg_criteria = result.criteria.values().copied().sum::<f64>()
            / (result.criteria.len().max(1) as f64);
        if result.score <= 5.0
            && avg_criteria >= 3.2
            && (result.score - avg_criteria).abs() <= 0.65
        {
            result.score = (result.score * 2.0).clamp(1.0, 10.0);
        }
        // Snap scores cleanly to 0.5 half-point steps so UI/tie checks stay deterministic.
        result.score = ((result.score * 2.0).round() / 2.0).clamp(1.0, 10.0);
        for v in result.criteria.values_mut() {
            *v = ((*v * 2.0).round() / 2.0).clamp(1.0, 5.0);
        }
        result.improved = normalize_line_endings(&cleanup::sanitize_lab_output(&result.improved));
        result.by = by;
        result.feedback_id = Some(id);
        Some(result)
    }
}

#[derive(Clone, Deserialize, Serialize)]
struct SuggestedVersion {
    text: String,
    by: String,
    score: Option<Assessment>,
    based_on: Option<usize>,
    basis_score: Option<Assessment>,
}

#[derive(Clone, Deserialize, Serialize)]
struct Candidate {
    id: u64,
    source_context: u64,
    source_edit: i64,
    source_text: String,
    kind: String,
    versions: Vec<SuggestedVersion>,
    #[serde(default)]
    clear_composer: bool,
}

impl Candidate {
    fn stale(&self, state: &State) -> bool {
        self.source_context != state.context
            || self.source_edit != state.edit_id
            || self.source_text != state.active.text()
    }
}

#[derive(Clone, Deserialize, Serialize)]
struct Draft {
    id: u64,
    revisions: Vec<Revision>,
    selected: Option<usize>,
    composer: String,
    favorite: Option<String>,
    #[serde(default)]
    pending: Option<Candidate>,
}

impl Draft {
    fn new(id: u64) -> Self {
        Self {
            id,
            revisions: Vec::new(),
            selected: None,
            composer: String::new(),
            favorite: None,
            pending: None,
        }
    }

    fn text(&self) -> &str {
        self.selected
            .map_or("", |i| self.revisions[i].text.as_str())
    }

    fn add_revision(&mut self, text: String, kind: &str) {
        self.selected = Some(self.revisions.len());
        self.revisions.push(Revision {
            text,
            kind: kind.into(),
            by: None,
            score: None,
            stale: false,
        });
        self.prune_revisions();
    }

    fn prune_revisions(&mut self) {
        while self.revisions.len() > MAX_REVISIONS_PER_DRAFT {
            let drop_idx = if self.selected == Some(0) { 1 } else { 0 };
            self.revisions.remove(drop_idx);
            if let Some(sel) = self.selected.as_mut() {
                if *sel > drop_idx {
                    *sel -= 1;
                }
            }
        }
    }

    fn has_work(&self) -> bool {
        self.pending.is_some()
            || !self.composer.trim().is_empty()
            || self.revisions.iter().any(|r| !r.text.trim().is_empty())
    }

    fn title(&self) -> String {
        let selected = self
            .selected
            .and_then(|i| self.revisions.get(i))
            .filter(|r| !r.text.trim().is_empty());
        let text = selected
            .or_else(|| self.revisions.iter().rev().find(|r| !r.text.trim().is_empty()))
            .map_or(self.composer.as_str(), |r| r.text.as_str());
        let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
        collapsed.chars().take(80).collect()
    }
}

#[derive(Clone, Deserialize, Serialize)]
struct Retained {
    id: u64,
    text: String,
    message: String,
}

#[derive(Clone, Deserialize, Serialize)]
struct State {
    format: u8,
    sequence: u64,
    context: u64,
    edit_id: i64,
    composer_edit_id: i64,
    active: Draft,
    archived: Vec<Draft>,
    favorites: Vec<Favorite>,
    retained: Vec<Retained>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            format: FORMAT_VERSION,
            sequence: 1,
            context: 1,
            edit_id: -1,
            composer_edit_id: -1,
            active: Draft::new(1),
            archived: Vec::new(),
            favorites: Vec::new(),
            retained: Vec::new(),
        }
    }
}

impl State {
    fn next_id(&mut self) -> u64 {
        self.sequence += 1;
        self.sequence
    }

    fn change_context(&mut self) {
        self.context = self.next_id();
        self.edit_id = -1;
        self.composer_edit_id = -1;
        self.active.pending = None;
    }

    fn prune_archived(&mut self) {
        if self.archived.len() > MAX_ARCHIVED_DRAFTS {
            let excess = self.archived.len() - MAX_ARCHIVED_DRAFTS;
            self.archived.drain(0..excess);
        }
    }

    fn switch_draft(&mut self, draft: Draft) {
        let old = std::mem::replace(&mut self.active, draft);
        if old.has_work() {
            self.archived.push(old);
            self.prune_archived();
        }
        let prior = self.active.text().to_owned();
        self.retain_and_clear_pending(
            &prior,
            "The restored draft had an unapplied suggestion. It is kept here to copy.",
        );
        self.change_context();
    }

    fn retain_and_clear_pending(&mut self, prior_active_text: &str, reason: &str) {
        let Some(candidate) = self.active.pending.take() else {
            return;
        };
        let source_trimmed = candidate.source_text.trim();
        let prior_trimmed = prior_active_text.trim();
        let active_trimmed = self.active.text().trim().to_owned();
        let multi = candidate.versions.len() > 1;
        let mut seen = HashSet::new();
        for (idx, version) in candidate.versions.iter().enumerate() {
            let trimmed = version.text.trim();
            if trimmed.is_empty()
                || (multi && idx == 0 && trimmed == source_trimmed)
                || trimmed == source_trimmed
                || trimmed == prior_trimmed
                || trimmed == active_trimmed
                || !seen.insert(trimmed.to_owned())
            {
                continue;
            }
            if !self
                .retained
                .iter()
                .any(|r| r.text.trim() == trimmed && r.message == reason)
            {
                self.retain(&version.text, reason);
            }
        }
    }

    fn retain(&mut self, text: &str, message: &str) {
        let id = self.next_id();
        self.retained.push(Retained {
            id,
            text: text.to_owned(),
            message: message.to_owned(),
        });
        if self.retained.len() > MAX_RETAINED_ITEMS {
            let excess = self.retained.len() - MAX_RETAINED_ITEMS;
            self.retained.drain(0..excess);
        }
    }

    fn validate(&self) -> bool {
        if self.format != FORMAT_VERSION
            || self.sequence == 0
            || self.sequence >= (1u64 << 52)
            || self.context == 0
            || self.context > self.sequence
        {
            return false;
        }
        std::iter::once(&self.active)
            .chain(&self.archived)
            .all(|draft| {
                draft.id > 0
                    && draft.id <= self.sequence
                    && draft.composer.len() <= MAX_TEXT_BYTES
                    && draft.revisions.iter().all(|r| r.text.len() <= MAX_TEXT_BYTES)
                    && draft.selected.is_none_or(|i| i < draft.revisions.len())
                    && draft.pending.as_ref().is_none_or(|candidate| {
                        candidate.id > 0
                            && candidate.id <= self.sequence
                            && !candidate.versions.is_empty()
                            && candidate.source_text.len() <= MAX_TEXT_BYTES
                            && candidate.versions.iter().all(|version| {
                                version.text.len() <= MAX_TEXT_BYTES
                                    && version
                                        .based_on
                                        .is_none_or(|idx| idx < candidate.versions.len())
                            })
                    })
            })
            && self.retained.iter().all(|r| {
                r.id > 0 && r.id <= self.sequence && r.text.len() <= MAX_TEXT_BYTES
            })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StageKind {
    Engineer,
    Refine,
    Rebuild,
    Submit,
    Assess,
}

pub struct LocalRequest {
    pub id: u64,
    pub stage: StageKind,
    pub system: String,
    pub user_prompt: String,
    #[allow(dead_code)]
    pub text: String,
    pub json_output: bool,
}

fn wrap_draft(text: &str) -> String {
    cleanup::wrap_untrusted_xml("draft", text)
}

fn fmt_score(v: f64) -> String {
    if (v - v.round()).abs() < 0.05 {
        format!("{:.0}", v.round())
    } else {
        format!("{v:.1}")
    }
}

fn criteria_sum(assessment: &Assessment) -> f64 {
    REQUIRED_CRITERIA
        .iter()
        .filter_map(|k| assessment.criteria.get(*k))
        .copied()
        .sum()
}

fn refine_improved(
    previous: &Assessment,
    previous_text: &str,
    candidate: &Assessment,
    candidate_text: &str,
) -> bool {
    if candidate_text.trim() == previous_text.trim() {
        return false;
    }
    if candidate.score > previous.score + 1e-6 {
        return true;
    }
    (candidate.score - previous.score).abs() <= 1e-6
        && (criteria_sum(candidate) > criteria_sum(previous) + 1e-6
            || candidate.gaps.len() < previous.gaps.len())
}

fn sanitize_feedback_line(line: &str) -> String {
    line.trim().to_owned()
}

fn format_refine_feedback(score: &Assessment) -> String {
    let weak: Vec<String> = REQUIRED_CRITERIA
        .iter()
        .filter_map(|&name| {
            let value = *score.criteria.get(name)?;
            (value <= 3.0).then(|| format!("{name} ({}/5)", fmt_score(value)))
        })
        .collect();
    let gaps: Vec<String> = score
        .gaps
        .iter()
        .map(|g| sanitize_feedback_line(g))
        .filter(|g| !g.is_empty())
        .collect();
    let below_five: Vec<String> = if weak.is_empty() && gaps.is_empty() {
        REQUIRED_CRITERIA
            .iter()
            .filter_map(|&name| {
                let value = *score.criteria.get(name)?;
                (value < 5.0).then(|| format!("{name} ({}/5)", fmt_score(value)))
            })
            .collect()
    } else {
        Vec::new()
    };
    if weak.is_empty() && gaps.is_empty() && below_five.is_empty() {
        return String::new();
    }
    let mut lines = vec![format!("Score: {}/10", fmt_score(score.score))];
    if !weak.is_empty() {
        lines.push(format!("Weak criteria: {}", weak.join(", ")));
    } else if !below_five.is_empty() {
        lines.push(format!("Room to strengthen: {}", below_five.join(", ")));
    }
    for gap in gaps {
        lines.push(format!("- {gap}"));
    }
    lines.join("\n")
}

#[derive(Clone, Copy)]
enum LocalKind {
    Suggest {
        kind: &'static str,
        clear_instruction: bool,
    },
    Pass { refine: bool },
    Feedback { suggest: bool },
    Review {
        candidate: u64,
        version: usize,
    },
}

impl LocalKind {
    fn label(self) -> &'static str {
        match self {
            Self::Suggest { .. } => "writing",
            Self::Pass { refine: true } => "refining",
            Self::Pass { refine: false } => "engineering",
            Self::Feedback { .. } => "scoring",
            Self::Review { .. } => "reviewing",
        }
    }
}

struct LocalOperation {
    id: u64,
    kind: LocalKind,
    target: ResolvedTarget,
    vocab: String,
    app_context: Option<String>,
    context: u64,
    edit: i64,
    instruction: i64,
    model: String,
    proposal: Option<String>,
}

impl LocalOperation {
    fn current(&self, state: &State) -> bool {
        let same_instruction =
            !matches!(self.kind, LocalKind::Suggest { clear_instruction: true, .. })
                || self.instruction == state.composer_edit_id;
        self.context == state.context && self.edit == state.edit_id && same_instruction
    }
}

struct PreparedPass {
    operation: LocalOperation,
    revision: Revision,
}

struct DraftPassResult {
    id: u64,
    source: u64,
    context: u64,
    message: &'static str,
}

pub struct Workspace {
    path: PathBuf,
    state: State,
    version: u64,
    read_only: bool,
    save_error: &'static str,
    saved_sequence: u64,
    favorite_undo: Option<(String, Favorite)>,
    local: Option<LocalOperation>,
    local_error: Option<(u64, &'static str, String)>,
    prepared_pass: Option<PreparedPass>,
    last_pass: Option<DraftPassResult>,
}

impl Workspace {
    pub fn load(profile: &Path) -> Self {
        let path = profile.join("workspace.json");
        let loaded = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice::<State>(&bytes)
                .ok()
                .filter(State::validate),
            Err(error) if error.kind() == ErrorKind::NotFound => migrate_legacy(profile).ok(),
            Err(_) => None,
        };
        let read_only = loaded.is_none();
        let state = loaded.unwrap_or_default();
        Self {
            path,
            saved_sequence: state.sequence,
            state,
            version: 0,
            read_only,
            save_error: if read_only {
                "Draft recovery could not be read. The original file is preserved."
            } else {
                ""
            },
            favorite_undo: None,
            local: None,
            local_error: None,
            prepared_pass: None,
            last_pass: None,
        }
    }

    pub fn context(&self) -> u64 {
        self.state.context
    }

    pub fn has_unsaved_recovery(&self) -> bool {
        self.state
            .retained
            .iter()
            .any(|r| r.id > self.saved_sequence)
    }

    pub fn busy(&self) -> bool {
        self.local.as_ref().is_some_and(|op| op.current(&self.state))
    }

    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    pub fn legacy_favorites(&self) -> Vec<Favorite> {
        self.state.favorites.clone()
    }

    fn prepared_pass(&self) -> Option<&PreparedPass> {
        self.prepared_pass.as_ref().filter(|pass| pass.operation.current(&self.state))
    }

    pub fn cancel_local(&mut self, id: u64) {
        let mut changed = false;
        if self.local.as_ref().is_some_and(|op| op.id == id) {
            self.local = None;
            changed = true;
        }
        if self
            .prepared_pass
            .as_ref()
            .is_some_and(|pass| pass.operation.id == id)
        {
            self.prepared_pass = None;
            changed = true;
        }
        if changed {
            self.version += 1;
        }
    }

    pub fn retain_text(&mut self, text: &str, reason: &str) -> bool {
        self.retain(text, reason)
    }

    /// Starts a Prompt Lab LLM operation when the workspace is idle and matches the editor snapshot.
    ///
    /// Expected `args`:
    /// - `"submit"`: `[instruction, context, editor_text]`
    /// - `"feedback"` | `"improve"` | `"rebuild"`: `[context, editor_text]`
    /// - `"draft_pass"`: `[context, editor_text, refine]`
    /// - `"review_candidate"`: `[candidate_id, version_idx]`
    #[allow(dead_code)]
    pub fn begin_local(
        &mut self,
        name: &str,
        args: &[Value],
        model: &str,
        prompt_target: PromptTarget,
    ) -> Option<LocalRequest> {
        self.begin_local_with_context(name, args, model, prompt_target, "", None)
    }

    pub fn begin_local_with_context(
        &mut self,
        name: &str,
        args: &[Value],
        model: &str,
        prompt_target: PromptTarget,
        vocab: &str,
        app_context: Option<&str>,
    ) -> Option<LocalRequest> {
        if self.read_only || self.busy() || self.prepared_pass().is_some() || model.trim().is_empty() {
            return None;
        }
        if self
            .state
            .active
            .pending
            .as_ref()
            .is_some_and(|candidate| candidate.stale(&self.state))
        {
            let prior = self.state.active.text().to_owned();
            self.state.retain_and_clear_pending(
                &prior,
                "A stale suggestion was moved to recovery before starting a new request.",
            );
        }
        let draft = &self.state.active;
        let has_live_pending = draft.pending.is_some();
        let string = |i| args.get(i).and_then(Value::as_str);
        let number = |i| args.get(i).and_then(Value::as_u64);
        let text = draft.text();
        let checked_text = !text.trim().is_empty() && number(0) == Some(self.context())
            && string(1).is_some_and(|editor| matches_editor_text(text, editor));
        let checked_submit = !text.trim().is_empty() && number(1) == Some(self.context())
            && string(2).is_some_and(|editor| matches_editor_text(text, editor));
        let clean_app_ctx = app_context.map(str::trim).filter(|s| !s.is_empty());
        let (kind, stage, target, text, system, user_prompt, json_output) = match name {
            "submit" if !has_live_pending && checked_submit => {
                let instruction = string(0)?.trim();
                if instruction.is_empty() || instruction != draft.composer.trim() || instruction.len() > MAX_TEXT_BYTES {
                    return None;
                }
                let target = cleanup::resolve_prompt_target_with_context(prompt_target, text, clean_app_ctx);
                let scoped_ctx = (target == ResolvedTarget::CodingAgent).then_some(clean_app_ctx).flatten();
                (
                    LocalKind::Suggest {
                        kind: "improve",
                        clear_instruction: true,
                    },
                    StageKind::Submit,
                    target,
                    text.to_owned(),
                    cleanup::revise_system_with_context(vocab, scoped_ctx),
                    format!(
                        "{}\n{}",
                        wrap_draft(text),
                        cleanup::wrap_untrusted_xml("edit_request", instruction)
                    ),
                    false,
                )
            }
            "revise_annotations" if !has_live_pending => {
                let selected_gaps: Vec<String> = args
                    .first()?
                    .as_array()?
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect();
                let note = string(1).unwrap_or("").trim();
                let ctx_ok = !text.trim().is_empty()
                    && number(2) == Some(self.context())
                    && string(3).is_some_and(|editor| matches_editor_text(text, editor));
                if !ctx_ok || (selected_gaps.is_empty() && note.is_empty()) {
                    return None;
                }
                let mut parts = Vec::new();
                if !selected_gaps.is_empty() {
                    parts.push("Address these review annotations:".to_owned());
                    for gap in &selected_gaps {
                        parts.push(format!("- {gap}"));
                    }
                }
                if !note.is_empty() {
                    if !parts.is_empty() {
                        parts.push(String::new());
                    }
                    parts.push(format!("Additional instruction:\n{note}"));
                }
                let combined = parts.join("\n");
                if combined.len() > MAX_TEXT_BYTES {
                    return None;
                }
                let target = cleanup::resolve_prompt_target_with_context(prompt_target, text, clean_app_ctx);
                let scoped_ctx = (target == ResolvedTarget::CodingAgent).then_some(clean_app_ctx).flatten();
                (
                    LocalKind::Suggest {
                        kind: "improve",
                        clear_instruction: !note.is_empty(),
                    },
                    StageKind::Submit,
                    target,
                    text.to_owned(),
                    cleanup::revise_system_with_context(vocab, scoped_ctx),
                    format!(
                        "{}\n{}",
                        wrap_draft(text),
                        cleanup::wrap_untrusted_xml("edit_request", &combined)
                    ),
                    false,
                )
            }
            "feedback" if checked_text => {
                let target = cleanup::resolve_prompt_target_with_context(prompt_target, text, clean_app_ctx);
                (
                    LocalKind::Feedback { suggest: false },
                    StageKind::Assess,
                    target,
                    text.to_owned(),
                    cleanup::assess_system_with_context(target, vocab, clean_app_ctx),
                    wrap_draft(text),
                    true,
                )
            }
            "improve" if !has_live_pending && checked_text => {
                let target = cleanup::resolve_prompt_target_with_context(prompt_target, text, clean_app_ctx);
                (
                    LocalKind::Feedback { suggest: true },
                    StageKind::Assess,
                    target,
                    text.to_owned(),
                    cleanup::assess_system_with_context(target, vocab, clean_app_ctx),
                    wrap_draft(text),
                    true,
                )
            }
            "draft_pass" if checked_text && !has_live_pending => {
                let refine = args.get(2)?.as_bool()?;
                let scored_revision = draft.selected.and_then(|i| draft.revisions.get(i));
                if refine
                    && !scored_revision
                        .is_some_and(|revision| revision.score.is_some() && !revision.stale)
                {
                    return None;
                }
                let target = cleanup::resolve_prompt_target_with_context(prompt_target, text, clean_app_ctx);
                let (stage, system, user_prompt) = if refine {
                    let feedback = scored_revision
                        .and_then(|rev| rev.score.as_ref())
                        .map(format_refine_feedback)
                        .unwrap_or_default();
                    let prompt = if feedback.is_empty() {
                        wrap_draft(text)
                    } else {
                        format!(
                            "{}\n{}",
                            wrap_draft(text),
                            cleanup::wrap_untrusted_xml("feedback", &feedback)
                        )
                    };
                    (
                        StageKind::Refine,
                        cleanup::refine_system_with_context(target, vocab, clean_app_ctx),
                        prompt,
                    )
                } else {
                    (
                        StageKind::Engineer,
                        cleanup::engineer_system_with_context(target, vocab, clean_app_ctx),
                        wrap_draft(text),
                    )
                };
                (
                    LocalKind::Pass { refine },
                    stage,
                    target,
                    text.to_owned(),
                    system,
                    user_prompt,
                    false,
                )
            }
            "rebuild" if !has_live_pending && checked_text => {
                let target = cleanup::resolve_prompt_target_with_context(prompt_target, text, clean_app_ctx);
                (
                    LocalKind::Suggest {
                        kind: "rebuild",
                        clear_instruction: false,
                    },
                    StageKind::Rebuild,
                    target,
                    text.to_owned(),
                    cleanup::rebuild_system_with_context(target, vocab, clean_app_ctx),
                    wrap_draft(text),
                    false,
                )
            }
            "review_candidate" => {
                let pending = draft.pending.as_ref()?;
                let candidate = number(0)?;
                let version = usize::try_from(number(1)?).ok()?;
                if pending.id != candidate || pending.stale(&self.state) {
                    return None;
                }
                let candidate_text = pending.versions.get(version)?.text.clone();
                let target = cleanup::resolve_prompt_target_with_context(
                    prompt_target,
                    &candidate_text,
                    clean_app_ctx,
                );
                (
                    LocalKind::Review { candidate, version },
                    StageKind::Assess,
                    target,
                    candidate_text.clone(),
                    cleanup::assess_system_with_context(target, vocab, clean_app_ctx),
                    wrap_draft(&candidate_text),
                    true,
                )
            }
            _ => return None,
        };
        if text.len() > MAX_TEXT_BYTES {
            return None;
        }
        let id = self.state.next_id();
        self.local = Some(LocalOperation {
            id,
            kind,
            target,
            vocab: vocab.to_owned(),
            app_context: clean_app_ctx.map(str::to_owned),
            context: self.context(),
            edit: self.state.edit_id,
            instruction: self.state.composer_edit_id,
            model: model.to_owned(),
            proposal: None,
        });
        self.prepared_pass = None;
        self.last_pass = None;
        self.local_error = None;
        self.version += 1;
        Some(LocalRequest {
            id,
            stage,
            system,
            user_prompt,
            text,
            json_output,
        })
    }

    pub fn finish_local(&mut self, id: u64, output: Result<String, String>, by: &str) -> Option<LocalRequest> {
        if self.local.as_ref().is_none_or(|op| op.id != id) {
            return None;
        }
        let mut op = self.local.take().unwrap();
        self.version += 1;
        if !op.current(&self.state) {
            return None;
        }
        let operation = op.kind.label();
        let context = op.context;
        let fail = |this: &mut Self, message: &str| {
            this.local_error = Some((context, operation, message.into()));
        };
        let resolved_by = if by.trim().is_empty() {
            op.model.clone()
        } else {
            by.trim().to_owned()
        };
        let output_result = match output {
            Ok(text) if !text.trim().is_empty() && text.len() <= MAX_TEXT_BYTES => Ok(text),
            Ok(_) => Err("The selected model did not return a usable result. Your draft and instruction are preserved.".to_owned()),
            Err(error) => Err(error),
        };
        let mut next = self.state.clone();
        match op.kind {
            LocalKind::Suggest {
                kind,
                clear_instruction,
            } => {
                let output = match output_result {
                    Ok(text) => text,
                    Err(err) => {
                        fail(self, &err);
                        return None;
                    }
                };
                if next
                    .active
                    .pending
                    .as_ref()
                    .is_some_and(|candidate| !candidate.stale(&next))
                {
                    return None;
                }
                let output = normalize_line_endings(&cleanup::sanitize_lab_output(&output));
                if output.is_empty() || output == next.active.text().trim() {
                    fail(self, "The writing model returned the same text. Your draft and instruction are preserved.");
                    return None;
                }
                let version = SuggestedVersion {
                    text: output.clone(),
                    by: resolved_by,
                    score: None,
                    based_on: None,
                    basis_score: None,
                };
                next.active.pending = Some(Candidate {
                    id,
                    source_context: context,
                    source_edit: next.edit_id,
                    source_text: next.active.text().to_owned(),
                    kind: kind.into(),
                    versions: vec![version],
                    clear_composer: clear_instruction,
                });
                if !self.commit(next) {
                    self.retain(&output, "The suggestion could not be saved in Prompt Lab. Copy it from recovery if you want to keep it.");
                    fail(self, "The suggestion could not be saved. Your draft and instruction are preserved.");
                }
            }
            LocalKind::Pass { refine } => {
                let revision = &next.active.revisions[next.active.selected?];
                let previous = revision.score.as_ref().filter(|_| refine);
                if let Some(text) = op.proposal.take() {
                    let parsed = match &output_result {
                        Ok(raw) => Assessment::parse(raw, resolved_by, id).ok_or_else(|| {
                            "The checking model did not return a usable score. Your written draft was kept as a suggestion to review.".to_owned()
                        }),
                        Err(err) => Err(format!(
                            "Checking failed ({err}). Your written draft was kept as a suggestion to review."
                        )),
                    };
                    let score = match parsed {
                        Ok(score) => score,
                        Err(warning) => {
                            let has_live_pending = next
                                .active
                                .pending
                                .as_ref()
                                .is_some_and(|candidate| !candidate.stale(&next));
                            if !has_live_pending {
                                let source = next.active.text().to_owned();
                                next.active.pending = Some(Candidate {
                                    id,
                                    source_context: context,
                                    source_edit: next.edit_id,
                                    source_text: source,
                                    kind: if refine { "refine" } else { "engineer" }.into(),
                                    versions: vec![SuggestedVersion {
                                        text: text.clone(),
                                        by: op.model.clone(),
                                        score: None,
                                        based_on: None,
                                        basis_score: None,
                                    }],
                                    clear_composer: false,
                                });
                                if !self.commit(next) {
                                    self.retain(&text, "The written draft could not be saved in Prompt Lab. Copy it from recovery if you want to keep it.");
                                }
                            } else {
                                self.retain(&text, "The written draft could not be attached because another suggestion is open. Copy it from recovery if you want to keep it.");
                            }
                            fail(self, &warning);
                            return None;
                        }
                    };
                    if previous.is_none_or(|prev| refine_improved(prev, &revision.text, &score, &text)) {
                        self.prepared_pass = Some(PreparedPass {
                            revision: Revision {
                                text,
                                kind: if refine { "refine" } else { "engineer" }.into(),
                                by: Some(op.model.clone()),
                                score: Some(score),
                                stale: false,
                            },
                            operation: op,
                        });
                        return None;
                    }
                } else {
                    let output = match output_result {
                        Ok(text) => text,
                        Err(err) => {
                            fail(self, &err);
                            return None;
                        }
                    };
                    let text = normalize_line_endings(&cleanup::sanitize_lab_output(&output));
                    if !text.is_empty() && text != revision.text.trim() {
                        let target = op.target;
                        let system = cleanup::assess_system_with_context(
                            target,
                            &op.vocab,
                            op.app_context.as_deref(),
                        );
                        op.proposal = Some(text.clone());
                        self.local = Some(op);
                        return Some(LocalRequest {
                            id,
                            stage: StageKind::Assess,
                            system,
                            user_prompt: wrap_draft(&text),
                            text,
                            json_output: true,
                        });
                    }
                }
                self.last_pass = Some(DraftPassResult {
                    id, source: context, context,
                    message: "No meaningful improvement this pass. Your draft and score are unchanged.",
                });
            }
            LocalKind::Feedback { .. } | LocalKind::Review { .. } => {
                let output = match output_result {
                    Ok(text) => text,
                    Err(err) => {
                        fail(self, &err);
                        return None;
                    }
                };
                let Some(assessment) = Assessment::parse(&output, resolved_by, id) else {
                    fail(
                        self,
                        "The checking model did not return usable feedback. Your draft is preserved.",
                    );
                    return None;
                };
                match op.kind {
                    LocalKind::Feedback { suggest } => {
                        let Some(index) = next.active.selected else {
                            return None;
                        };
                        let revision = &mut next.active.revisions[index];
                        revision.score = Some(assessment.clone());
                        revision.stale = false;
                        if suggest {
                            let has_live_pending = next
                                .active
                                .pending
                                .as_ref()
                                .is_some_and(|candidate| !candidate.stale(&next));
                            let has_suggestion = has_live_pending
                                || Self::suggest_from_assessment(&mut next, id, &assessment);
                            if !has_suggestion {
                                if assessment.score >= 9.0 && assessment.improved.trim().is_empty() {
                                    self.last_pass = Some(DraftPassResult {
                                        id,
                                        source: context,
                                        context,
                                        message: "Prompt already scores 9+/10 with no rewrite needed.",
                                    });
                                } else {
                                    fail(self, "The checking model returned no changed draft. Your feedback is available.");
                                }
                            }
                        }
                    }
                    LocalKind::Review { candidate, version } => {
                        let active_trimmed = next.active.text().trim().to_owned();
                        let Some(pending) =
                            next.active.pending.as_mut().filter(|c| c.id == candidate)
                        else {
                            return None;
                        };
                        {
                            let Some(source) = pending.versions.get_mut(version) else {
                                return None;
                            };
                            source.score = Some(assessment.clone());
                        }
                        let improved = assessment.improved.trim();
                        let duplicate = improved.is_empty()
                            || improved == active_trimmed
                            || pending.versions.iter().any(|v| v.text.trim() == improved);
                        if !duplicate {
                            pending.versions.push(SuggestedVersion {
                                text: improved.to_owned(),
                                by: assessment.by.clone(),
                                score: None,
                                based_on: Some(version),
                                basis_score: Some(assessment),
                            });
                        }
                    }
                    _ => unreachable!(),
                }
                if !self.commit(next) {
                    fail(
                        self,
                        "The feedback could not be saved. Your draft is preserved.",
                    );
                }
            }
        }
        None
    }

    fn suggest_from_assessment(state: &mut State, id: u64, assessment: &Assessment) -> bool {
        let text = assessment.improved.trim();
        let source = state.active.text();
        if text.is_empty() || text == source.trim() {
            return false;
        }
        state.active.pending = Some(Candidate {
            id, source_context: state.context, source_edit: state.edit_id, source_text: source.into(),
            kind: "improve".into(),
            versions: vec![SuggestedVersion {
                text: text.into(), by: assessment.by.clone(), score: None, based_on: None, basis_score: None,
            }],
            clear_composer: false,
        });
        true
    }

    pub fn reuse_feedback_for_improvement(&mut self) -> Option<bool> {
        if self.read_only
            || self.busy()
            || self.prepared_pass().is_some()
            || self
                .state
                .active
                .pending
                .as_ref()
                .is_some_and(|candidate| !candidate.stale(&self.state))
        {
            return None;
        }
        let revision = self.state.active.revisions.get(self.state.active.selected?)?;
        let assessment = revision.score.as_ref().filter(|_| !revision.stale && !revision.text.trim().is_empty())?;
        let mut next = self.state.clone();
        let id = next.next_id();
        let context = self.context();
        if !Self::suggest_from_assessment(&mut next, id, assessment) {
            if assessment.score >= 9.0 && assessment.improved.trim().is_empty() {
                self.local_error = None;
                self.last_pass = Some(DraftPassResult {
                    id,
                    source: context,
                    context,
                    message: "Prompt already scores 9+/10 with no rewrite needed.",
                });
            } else {
                self.local_error = Some((context, "scoring", "The checking model returned no changed draft. Your feedback is available.".into()));
            }
            self.version += 1;
            return Some(true);
        }
        self.local_error = None;
        Some(self.commit(next))
    }

    fn finish_draft_pass(&mut self, context: Option<u64>, id: Option<u64>) -> Value {
        if self.prepared_pass().is_some_and(|pass| {
            context == Some(pass.operation.context) && id == Some(pass.operation.id)
        }) {
            let pass = self.prepared_pass.take().unwrap();
            let mut next = self.state.clone();
            let saved_text = pass.revision.text.clone();
            next.active.revisions.push(pass.revision);
            next.active.selected = Some(next.active.revisions.len() - 1);
            next.active.prune_revisions();
            next.change_context();
            if self.commit(next) {
                self.last_pass = Some(DraftPassResult {
                    id: pass.operation.id,
                    source: pass.operation.context,
                    context: self.context(),
                    message: "Draft updated.",
                });
            } else {
                self.retain(
                    &saved_text,
                    "The scored draft could not be saved in Prompt Lab. Copy it from recovery if you want to keep it.",
                );
                self.local_error = Some((pass.operation.context, pass.operation.kind.label(),
                    "The scored draft could not be saved. Your draft was kept in recovery.".into()));
            }
        }
        self.snapshot()
    }

    fn commit(&mut self, next: State) -> bool {
        if self.read_only {
            return false;
        }
        let saved = serde_json::to_vec(&next)
            .map_err(io::Error::other)
            .and_then(|bytes| storage::atomic_write(&self.path, &bytes));
        self.version += 1;
        if saved.is_err() {
            self.save_error = "Draft recovery could not be saved. Try again before closing Listen.";
            return false;
        }
        self.saved_sequence = next.sequence;
        self.state = next;
        if self.local.as_ref().is_some_and(|op| !op.current(&self.state)) {
            self.local = None;
        }
        if self.prepared_pass().is_none() {
            self.prepared_pass = None;
        }
        self.save_error = "";
        true
    }

    pub fn retain(&mut self, text: &str, reason: &str) -> bool {
        if text.trim().is_empty() {
            return false;
        }
        let mut next = self.state.clone();
        next.retain(text, reason);
        if !self.read_only && self.commit(next.clone()) {
            return true;
        }
        self.state = next;
        self.version += 1;
        false
    }

    pub fn accept_dictation(&mut self, text: &str, context: u64) -> bool {
        let text = normalize_line_endings(text);
        if text.trim().is_empty() {
            return false;
        }
        if context != self.context() {
            self.retain(&text, "The active draft changed before this dictation finished. Copy it into the draft you want.");
            return false;
        }
        let mut next = self.state.clone();
        let previous = next.active.text().trim_end();
        let combined = if previous.is_empty() {
            text.clone()
        } else {
            format!("{previous}\n\n{text}")
        };
        if combined.len() <= MAX_TEXT_BYTES {
            let prior = next.active.text().to_owned();
            next.active.add_revision(combined, "typed");
            next.retain_and_clear_pending(
                &prior,
                "Dictation updated the draft. Your unapplied suggestion is kept here to copy.",
            );
            next.change_context();
            if self.commit(next) {
                return true;
            }
        }
        self.retain(
            &text,
            "The dictation could not be saved to the draft. Copy it where you want it.",
        );
        false
    }

    fn snapshot(&self) -> Value {
        let state = &self.state;
        let current = state
            .active
            .selected
            .and_then(|i| state.active.revisions.get(i));
        let prev_score = state.active.selected.and_then(|i| {
            state.active.revisions[..i]
                .iter()
                .rev()
                .find_map(|r| r.score.as_ref().map(|score| score.score))
        });
        let pending = state.active.pending.as_ref();
        let pass = self.last_pass.as_ref().filter(|pass| pass.context == state.context);
        let (operation, error) = self
            .local_error
            .as_ref().filter(|(context, _, _)| *context == state.context)
            .map_or(("", ""), |(_, operation, error)| (*operation, error.as_str()));
        let revisions: Vec<_> = state
            .active
            .revisions
            .iter()
            .enumerate()
            .map(|(i, r)| {
                json!({"i": i, "kind": r.kind,
                "score": r.score.as_ref().map(|s| s.score), "by": r.by, "stale": r.stale})
            })
            .collect();
        json!({
            "workspace_id": state.active.id, "draft_id": state.context,
            "edit_id": state.edit_id, "composer_edit_id": state.composer_edit_id,
            "text": state.active.text(), "revs": revisions,
            "cur": state.active.selected.map_or(-1, |i| i as i64),
            "composer": state.active.composer, "fav": state.active.favorite,
            "saved": self.save_error.is_empty(), "save_error": self.save_error,
            "score": current.and_then(|r| r.score.as_ref()), "prev_score": prev_score,
            "stale": current.is_some_and(|r| r.stale), "by": current.and_then(|r| r.by.as_deref()),
            "pending": pending.map(|candidate| json!({
                "id": candidate.id, "source_text": candidate.source_text, "kind": candidate.kind,
                "versions": candidate.versions, "stale": candidate.stale(state),
            })),
            "prepared_pass": self.prepared_pass().map(|pass| pass.operation.id),
            "draft_pass": pass.map(|pass| json!({
                "id": pass.id, "draft_id": pass.context, "source_id": pass.source,
                "message": pass.message,
            })),
            "busy": self.local.as_ref().filter(|op| op.current(state)).map_or("", |op| op.kind.label()),
            "error": error, "error_op": operation, "session_cost": 0, "session_unpriced": 0,
        })
    }

    fn save_edit(&mut self, args: &[Value], composer: bool) -> bool {
        let Some(raw_text) = args
            .first()
            .and_then(Value::as_str)
            .filter(|s| s.len() <= MAX_TEXT_BYTES)
        else {
            return false;
        };
        let text = normalize_line_endings(raw_text);
        let Some(context) = args.get(1).and_then(Value::as_u64) else {
            return false;
        };
        let Some(edit_id) = args.get(2).and_then(Value::as_i64).filter(|id| *id >= 0) else {
            return false;
        };
        if context != self.context() {
            return false;
        }
        let (last_edit, current) = if composer {
            (
                self.state.composer_edit_id,
                self.state.active.composer.as_str(),
            )
        } else {
            (self.state.edit_id, self.state.active.text())
        };
        if edit_id < last_edit || (edit_id == last_edit && !matches_editor_text(current, &text)) {
            return false;
        }
        if edit_id == last_edit && self.save_error.is_empty() {
            return true;
        }
        let mut next = self.state.clone();
        let mut draft_changed = false;
        if composer {
            next.active.composer = text;
            next.composer_edit_id = edit_id;
        } else {
            let prior_text = next.active.text().to_owned();
            if let Some(i) = next.active.selected {
                if next.active.revisions[i].text != text {
                    draft_changed = true;
                    if next.active.revisions[i].kind != "typed" {
                        next.active.add_revision(text, "typed");
                    } else {
                        let revision = &mut next.active.revisions[i];
                        if revision.score.is_some() {
                            revision.stale = true;
                        }
                        revision.text = text;
                    }
                }
            } else if !text.trim().is_empty() {
                draft_changed = true;
                next.active.add_revision(text, "typed");
            }
            next.edit_id = edit_id;
            if next
                .active
                .pending
                .as_ref()
                .is_some_and(|candidate| candidate.stale(&next))
            {
                next.retain_and_clear_pending(
                    &prior_text,
                    "The draft was edited. Your unapplied suggestion is kept here to copy.",
                );
            }
        }
        let committed = self.commit(next);
        if committed && draft_changed {
            self.last_pass = None;
        }
        committed
    }

    fn save_favorite(
        &mut self,
        name: Option<&str>,
        text: Option<&str>,
        replace: Option<bool>,
    ) -> &'static str {
        let Some(name) = name
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.len() <= 512)
        else {
            return "error";
        };
        let Some(text) = text.filter(|s| !s.trim().is_empty() && s.len() <= MAX_TEXT_BYTES) else {
            return "error";
        };
        let Some(replace) = replace else {
            return "error";
        };
        let mut next = self.state.clone();
        if let Some(i) = next.favorites.iter().position(|f| f.name == name) {
            if next.favorites[i].text != text {
                if !replace {
                    return "conflict";
                }
                let mut previous = Draft::new(next.next_id());
                previous.add_revision(next.favorites[i].text.clone(), "favorite");
                next.archived.push(previous);
                next.prune_archived();
                next.favorites[i].text = text.to_owned();
            }
        } else {
            next.favorites.push(Favorite {
                name: name.to_owned(),
                text: text.to_owned(),
                when: storage::now_stamp().0,
                uses: 0,
            });
        }
        next.active.favorite = Some(name.to_owned());
        if self.commit(next) {
            "saved"
        } else {
            "error"
        }
    }

    pub fn call(&mut self, name: &str, args: &[Value]) -> Option<Value> {
        let string = |i| args.get(i).and_then(Value::as_str);
        let number = |i| args.get(i).and_then(Value::as_u64);
        Some(match name {
            "get_lab" => self.snapshot(),
            "finish_draft_pass" => self.finish_draft_pass(number(0), number(1)),
            "set_text" => json!(self.save_edit(args, false)),
            "set_composer" => json!(self.save_edit(args, true)),
            "select_rev" => {
                let Some(index) = number(0)
                    .and_then(|n| usize::try_from(n).ok())
                    .filter(|i| *i < self.state.active.revisions.len())
                else {
                    return Some(json!(false));
                };
                let mut next = self.state.clone();
                let prior = next.active.text().to_owned();
                next.active.selected = Some(index);
                next.retain_and_clear_pending(
                    &prior,
                    "You switched revisions. Your unapplied suggestion is kept here to copy.",
                );
                next.change_context();
                json!(self.commit(next))
            }
            "new_draft" => {
                let mut next = self.state.clone();
                let draft = Draft::new(next.next_id());
                next.switch_draft(draft);
                json!(self.commit(next))
            }
            "list_drafts" => {
                let rows: Vec<_> = self
                    .state
                    .archived
                    .iter()
                    .map(|draft| json!({"id": draft.id.to_string(), "title": draft.title()}))
                    .collect();
                json!(rows)
            }
            "restore_draft" | "delete_draft" => {
                if name == "delete_draft" && string(1) != Some("DELETE") {
                    return Some(json!(false));
                }
                let Some(id) = string(0).and_then(|s| s.parse::<u64>().ok()) else {
                    return Some(json!(false));
                };
                let Some(index) = self.state.archived.iter().position(|d| d.id == id) else {
                    return Some(json!(false));
                };
                let mut next = self.state.clone();
                let draft = next.archived.remove(index);
                if name == "restore_draft" {
                    next.switch_draft(draft);
                }
                json!(self.commit(next))
            }
            "get_favorites" => {
                let mut favorites: Vec<_> = self.state.favorites.iter().collect();
                favorites.sort_by_key(|f| (std::cmp::Reverse(f.uses), f.name.to_lowercase()));
                json!(favorites)
            }
            "save_favorite_checked" => {
                json!({"status": self.save_favorite(string(0), string(1),args.get(2).and_then(Value::as_bool))})
            }
            "load_favorite" => {
                let Some(favorite) = self
                    .state
                    .favorites
                    .iter()
                    .find(|f| Some(f.name.as_str()) == string(0))
                else {
                    return Some(json!(false));
                };
                let mut next = self.state.clone();
                let mut draft = Draft::new(next.next_id());
                draft.favorite = Some(favorite.name.clone());
                draft.add_revision(favorite.text.clone(), "favorite");
                next.switch_draft(draft);
                json!(self.commit(next))
            }
            "remove_favorite" => {
                let Some(index) = self
                    .state
                    .favorites
                    .iter()
                    .position(|f| Some(f.name.as_str()) == string(0))
                else {
                    return Some(Value::Null);
                };
                let mut next = self.state.clone();
                let token = next.next_id().to_string();
                let removed = next.favorites.remove(index);
                if next.active.favorite.as_deref() == Some(&removed.name) {
                    next.active.favorite = None;
                }
                if !self.commit(next) {
                    return Some(Value::Null);
                }
                self.favorite_undo = Some((token.clone(), removed));
                json!(token)
            }
            "undo_favorite_removal" => {
                let Some((token, favorite)) = &self.favorite_undo else {
                    return Some(json!(false));
                };
                if string(0) != Some(token)
                    || self.state.favorites.iter().any(|f| f.name == favorite.name)
                {
                    return Some(json!(false));
                }
                let mut next = self.state.clone();
                next.favorites.push(favorite.clone());
                let saved = self.commit(next);
                if saved {
                    self.favorite_undo = None;
                }
                json!(saved)
            }
            "get_retained" => {
                let mut rows = self.state.retained.clone();
                for row in &mut rows {
                    if row.id > self.saved_sequence {
                        row.message.push_str(" This copy is open in Listen and could not be saved. Copy it before closing.");
                    }
                }
                json!(rows)
            }
            "retain_editor" => {
                let Some(text) = string(0).filter(|s| s.len() <= MAX_TEXT_BYTES) else {
                    return Some(json!(false));
                };
                let reason = "The active revision changed. Your edit is available to copy here.";
                if let Some(row) = self
                    .state
                    .retained
                    .iter()
                    .find(|r| r.text == text && r.message == reason)
                {
                    json!(row.id <= self.saved_sequence || self.commit(self.state.clone()))
                } else {
                    json!(self.retain(text, reason))
                }
            }
            "dismiss_retained" => {
                let Some(index) = self
                    .state
                    .retained
                    .iter()
                    .position(|row| Some(row.id) == number(0))
                else {
                    return Some(json!(false));
                };
                let mut next = self.state.clone();
                let row = next.retained.remove(index);
                if row.id > self.saved_sequence {
                    self.state = next;
                    self.version += 1;
                    json!(true)
                } else {
                    json!(self.commit(next))
                }
            }
            "clear_private_data" if string(0) == Some("workspace") => {
                if string(1) != Some("DELETE") {
                    return Some(json!({"ok": false, "message": "Canceled. Nothing was changed."}));
                }
                let mut next = self.state.clone();
                next.active = Draft::new(next.next_id());
                next.archived.clear();
                next.retained.clear();
                next.change_context();
                let saved = self.commit(next);
                json!({"ok": saved, "message": if saved { "Drafts and recovery text cleared." } else { "The change could not be saved. Try again." }})
            }
            "apply_candidate" | "discard_candidate" => {
                let Some(candidate) = self.state.active.pending.as_ref() else {
                    return Some(json!(false));
                };
                if Some(candidate.id) != number(0) || self.busy() {
                    return Some(json!(false));
                }
                let mut next = self.state.clone();
                if name == "apply_candidate" {
                    if candidate.stale(&self.state) {
                        return Some(json!(false));
                    }
                    let clear_composer = candidate.clear_composer;
                    let version = number(1).and_then(|i| usize::try_from(i).ok());
                    let Some(version) = version.and_then(|i| candidate.versions.get(i)) else {
                        return Some(json!(false));
                    };
                    next.active
                        .add_revision(version.text.clone(), &candidate.kind);
                    let revision = next.active.revisions.last_mut().unwrap();
                    revision.by = Some(version.by.clone());
                    revision.score = version.score.clone();
                    if clear_composer {
                        next.active.composer.clear();
                    }
                    next.change_context();
                }
                next.active.pending = None;
                let saved = self.commit(next);
                if saved {
                    self.local_error = None;
                    self.last_pass = None;
                }
                json!(saved)
            }
            "lab_kept" => json!(true),
            _ => return None,
        })
    }
}

const FAVORITES_MIGRATED_MARKER: &str = "favorites-migrated.v1";

fn normalized_favorite_name(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Non-destructively merges favorites from `legacy` that are missing from `existing`
/// (matched by normalized name so edited favorites are never duplicated by stale legacy copies),
/// returning `true` if any were added.
pub fn merge_missing_favorites(existing: &mut Vec<Favorite>, legacy: &[Favorite]) -> bool {
    let mut seen: HashSet<String> = existing
        .iter()
        .map(|fav| normalized_favorite_name(&fav.name))
        .collect();
    let mut added = false;
    for fav in legacy {
        let name = fav.name.trim();
        if name.is_empty() || fav.text.trim().is_empty() {
            continue;
        }
        if seen.insert(normalized_favorite_name(name)) {
            let mut item = fav.clone();
            item.name = name.to_owned();
            existing.push(item);
            added = true;
        }
    }
    added
}

/// Strictly one-time migration of legacy workspace favorites into `existing`.
/// Writes `favorites-migrated.v1` in `profile` after a successful merge (or when nothing needed
/// merging) so deleted favorites never resurrect on restart. Skips without writing the marker when
/// `read_only` is true or when `save` fails.
pub fn migrate_legacy_favorites_once(
    profile: &Path,
    existing: &mut Vec<Favorite>,
    legacy: &[Favorite],
    read_only: bool,
    save: impl FnOnce(&[Favorite]) -> io::Result<()>,
) -> io::Result<bool> {
    let marker = profile.join(FAVORITES_MIGRATED_MARKER);
    if marker.exists() || read_only {
        return Ok(false);
    }
    let mut candidate = existing.clone();
    let added = merge_missing_favorites(&mut candidate, legacy);
    if added {
        save(&candidate)?;
        *existing = candidate;
    }
    storage::atomic_write(&marker, b"1\n")?;
    Ok(added)
}

fn migrate_legacy(profile: &Path) -> io::Result<State> {
    let mut state = State::default();
    match fs::read_to_string(profile.join("draft.txt")) {
        Ok(text) if !text.is_empty() => {
            let normalized = normalize_line_endings(&text);
            if normalized.len() > MAX_TEXT_BYTES {
                return Err(io::Error::new(
                    ErrorKind::InvalidData,
                    "legacy draft exceeds maximum size",
                ));
            }
            state.active.add_revision(normalized, "typed");
        }
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    Ok(state)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(label: &str) -> PathBuf {
        let suffix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "listen-rs-workspace-{label}-{}-{suffix}",
            std::process::id()
        ));
        fs::create_dir(&path).unwrap();
        path
    }

    fn clean_profile(path: &Path) {
        for name in ["workspace.json", "draft.txt", FAVORITES_MIGRATED_MARKER] {
            match fs::remove_file(path.join(name)) {
                Ok(()) => {}
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => panic!("could not remove {name}: {error}"),
            }
        }
        fs::remove_dir(path).unwrap();
    }

    #[test]
    fn restores_editor_instruction_and_revisions_without_accepting_stale_edits() {
        let path = profile("restore");
        let mut w = Workspace::load(&path);
        let first = w.context();
        assert_eq!(
            w.call(
                "set_text",
                &[json!("First revision"), json!(first), json!(1)]
            ),
            Some(json!(true))
        );
        assert_eq!(
            w.call(
                "set_composer",
                &[json!("Keep the name"), json!(first), json!(1)]
            ),
            Some(json!(true))
        );
        assert_eq!(
            w.call(
                "set_text",
                &[json!("same-number overwrite"), json!(first), json!(1)]
            ),
            Some(json!(false))
        );
        assert!(w.accept_dictation("Second revision", first));
        assert_eq!(w.call("new_draft", &[]), Some(json!(true)));
        assert!(!w.accept_dictation("Late dictation", first));
        assert_eq!(
            w.call("set_text", &[json!("stale text"), json!(first), json!(3)]),
            Some(json!(false))
        );

        let mut reopened = Workspace::load(&path);
        let archives = reopened.call("list_drafts", &[]).unwrap();
        assert_eq!(archives[0]["title"], "First revision Second revision");
        assert_eq!(
            reopened.call("restore_draft", &[archives[0]["id"].clone()]),
            Some(json!(true))
        );
        assert_eq!(reopened.snapshot()["composer"], "Keep the name");
        assert_eq!(
            reopened.snapshot()["text"],
            "First revision\n\nSecond revision"
        );
        assert_eq!(reopened.call("select_rev", &[json!(0)]), Some(json!(true)));
        assert_eq!(reopened.snapshot()["text"], "First revision");
        assert_eq!(
            reopened.call("get_retained", &[]).unwrap()[0]["text"],
            "Late dictation"
        );
        clean_profile(&path);
    }

    #[test]
    fn preserves_legacy_data_and_rolls_back_failed_commits() {
        let path = profile("rollback");
        fs::write(path.join("draft.txt"), "Legacy text").unwrap();
        let mut w = Workspace::load(&path);
        assert_eq!(w.snapshot()["text"], "Legacy text");
        let context = w.context();
        let real_path = w.path.clone();
        w.path = path.join("missing").join("workspace.json");
        assert_eq!(w.call("new_draft", &[]), Some(json!(false)));
        assert_eq!(w.context(), context);
        assert_eq!(w.snapshot()["text"], "Legacy text");
        let retry = [json!("An editor retry")];
        assert_eq!(w.call("retain_editor", &retry), Some(json!(false)));
        assert_eq!(w.call("retain_editor", &retry), Some(json!(false)));
        let retained = w.call("get_retained", &[]).unwrap();
        assert_eq!(retained.as_array().unwrap().len(), 1);
        assert_eq!(
            w.call("dismiss_retained", &[retained[0]["id"].clone()]),
            Some(json!(true))
        );
        assert!(!w.has_unsaved_recovery());
        assert!(!w.retain("Still visible", "A result"));
        assert!(w.has_unsaved_recovery());
        w.path = real_path;
        assert_eq!(
            w.call("set_text", &[json!("New text"), json!(context), json!(1)]),
            Some(json!(true))
        );
        assert!(!w.has_unsaved_recovery());

        let mut w = Workspace::load(&path);
        assert_eq!(w.snapshot()["text"], "New text");
        let retained = w.call("get_retained", &[]).unwrap();
        assert_eq!(retained[0]["text"], "Still visible");
        assert_eq!(retained[0]["message"], "A result");
        assert_eq!(
            fs::read_to_string(path.join("draft.txt")).unwrap(),
            "Legacy text"
        );
        clean_profile(&path);
    }

    #[test]
    fn favorite_replace_and_undo_keep_authored_text() {
        let path = profile("favorite");
        let mut w = Workspace::load(&path);
        assert_eq!(
            w.save_favorite(Some("Example"), Some("First"), Some(false)),
            "saved"
        );
        assert_eq!(
            w.save_favorite(Some("Example"), Some("Second"), Some(false)),
            "conflict"
        );
        assert_eq!(
            w.save_favorite(Some("Example"), Some("Second"), Some(true)),
            "saved"
        );
        assert_eq!(w.call("list_drafts", &[]).unwrap()[0]["title"], "First");
        let token = w.call("remove_favorite", &[json!("Example")]).unwrap();
        assert_eq!(w.call("get_favorites", &[]), Some(json!([])));
        assert_eq!(w.call("undo_favorite_removal", &[token]), Some(json!(true)));
        assert_eq!(w.call("get_favorites", &[]).unwrap()[0]["text"], "Second");
        fs::write(path.join("workspace.json"), "broken data").unwrap();
        let mut corrupt = Workspace::load(&path);
        assert_eq!(corrupt.call("new_draft", &[]), Some(json!(false)));
        assert_eq!(
            fs::read_to_string(path.join("workspace.json")).unwrap(),
            "broken data"
        );
        clean_profile(&path);
    }

    fn assessment(improved: &str) -> String {
        json!({"score": 8, "criteria": {"clarity": 5, "context": 4, "task": 4, "constraints": 3, "success_criteria": 4, "format": 4},
            "gaps": ["Add a verification step"], "improved": improved}).to_string()
    }

    #[test]
    fn engineer_keeps_draft_until_written_text_is_scored_and_published() {
        let path = profile("scored-pass");
        let mut w = Workspace::load(&path);
        let context = w.context();
        assert!(w.save_edit(&[json!("Rough draft"), json!(context), json!(1)], false));
        let args = [json!(context), json!("Rough draft"), json!(false)];
        let request = w.begin_local("draft_pass", &args, "Writer", PromptTarget::Auto).unwrap();
        assert_eq!(request.stage, StageKind::Engineer);
        assert!(!request.json_output);
        assert!(request.system.contains("NEVER answer, execute"));
        assert!(request.user_prompt.contains("<draft>\nRough draft\n</draft>"));
        let judge = w.finish_local(request.id, Ok("Engineered draft".into()), "Writer").unwrap();
        assert_eq!(judge.stage, StageKind::Assess);
        assert!(judge.json_output);
        assert_eq!(judge.text, "Engineered draft");
        assert!(judge.system.contains("Calibration:"));
        let state = w.snapshot();
        assert!(state["pending"].is_null(), "Engineer should score its output instead of opening Compare");
        assert!(state["score"].is_null());
        assert_eq!(state["text"], "Rough draft");
        assert!(w.begin_local("draft_pass", &args, "Writer", PromptTarget::Auto).is_none());
        assert!(w.finish_local(judge.id, Ok(assessment("")), "Checker").is_none());
        assert_eq!(w.snapshot()["prepared_pass"], request.id);
        assert_eq!(w.finish_draft_pass(Some(context + 1), Some(request.id))["text"], "Rough draft");
        let engineered = w.finish_draft_pass(Some(context), Some(request.id));
        assert_eq!(engineered["text"], "Engineered draft");
        assert_eq!(engineered["by"], "Writer");
        assert_eq!(engineered["score"]["by"], "Checker");
        assert_eq!(engineered["draft_pass"]["source_id"], context);
        assert_ne!(engineered["draft_id"], context);

        let current = w.context();
        let args = [json!(current), json!("Engineered draft"), json!(true)];
        let run = w.begin_local("draft_pass", &args, "Writer", PromptTarget::Auto).unwrap();
        assert_eq!(run.stage, StageKind::Refine);
        assert!(!run.json_output);
        assert!(run.user_prompt.contains("<feedback>"), "Refine must pass checker feedback");
        assert!(run.user_prompt.contains("Add a verification step"), "Refine must include exact checker gaps");
        assert!(run.user_prompt.contains("constraints (3/5)"), "Refine must list weak criteria");
        assert!(w.finish_local(run.id, Ok("Equally good draft".into()), "Writer").is_some());
        assert!(w.finish_local(run.id, Ok(assessment("")), "Checker").is_none());
        assert_eq!(w.snapshot()["draft_pass"]["id"], run.id);
        assert!(w.snapshot()["prepared_pass"].is_null());
        assert_eq!(w.snapshot()["text"], "Engineered draft");
        assert_eq!(w.snapshot()["saved"], true);

        let run = w.begin_local("draft_pass", &args, "Writer", PromptTarget::ClaudeCode).unwrap();
        assert!(run.system.contains("coding-agent"));
        let follow = w.finish_local(run.id, Ok("Better draft".into()), "Writer").unwrap();
        assert!(follow.system.contains("AI coding agent"), "Follow-up scorer must inherit resolved target");
        let higher = assessment("").replace("\"score\":8", "\"score\":9");
        assert!(w.finish_local(run.id, Ok(higher), "Checker").is_none());
        assert_eq!(w.finish_draft_pass(Some(current), Some(run.id))["text"], "Better draft");
        assert_eq!(w.snapshot()["revs"].as_array().unwrap().len(), 3);
        let reopened = Workspace::load(&path);
        assert_eq!(reopened.snapshot()["text"], "Better draft");
        assert_eq!(reopened.snapshot()["score"]["score"].as_f64(), Some(9.0));
        clean_profile(&path);
    }

    #[test]
    #[ignore = "uses an installed local Ollama model with a sample draft"]
    fn engineer_with_local_ollama() {
        use crate::{cleanup, storage::{PromptProvider, Settings}};
        let path = profile("ollama-pass");
        let mut w = Workspace::load(&path);
        let context = w.context();
        let source = "Write a three-item checklist for proofreading a short email. Use plain language.";
        let model = "qwen3.5:2b";
        let settings = Settings::default();
        let run = |request: &LocalRequest| cleanup::run_prompt_stage(
            PromptProvider::Local, model, &settings, &request.system, &request.user_prompt, request.json_output,
            || panic!("This fixture must stay local"),
        );
        assert!(w.save_edit(&[json!(source), json!(context), json!(1)], false));
        let writer = w.begin_local("draft_pass", &[json!(context), json!(source), json!(false)], model, settings.prompt_target).unwrap();
        let written = run(&writer);
        let judge = w.finish_local(writer.id, written, model);
        if let Some(judge) = judge {
            w.finish_local(judge.id, run(&judge), model);
        }
        let result = w.finish_draft_pass(Some(context), Some(writer.id));
        clean_profile(&path);
        assert!(result["score"]["score"].is_number(), "Local pass did not score: {}", result["error"]);
        assert_eq!(result["revs"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn local_suggestion_is_saved_for_review_and_applied_only_once() {
        let path = profile("local-operation");
        let mut w = Workspace::load(&path);
        let context = w.context();
        assert!(w.save_edit(&[json!("Original draft"), json!(context), json!(1)], false));
        assert!(w.save_edit(&[json!("Add a check"), json!(context), json!(1)], true));
        let request = w
            .begin_local(
                "submit",
                &[json!("Add a check"), json!(context), json!("Original draft")],
                "Test local",
                PromptTarget::Auto,
            )
            .unwrap();
        assert_eq!(request.stage, StageKind::Submit);
        assert_eq!(request.text, "Original draft");
        assert!(request.user_prompt.contains("<edit_request>\nAdd a check\n</edit_request>"));
        assert!(w.busy());
        w.finish_local(request.id, Ok("First suggestion".into()), "Test local");
        assert_eq!(w.snapshot()["text"], "Original draft");
        assert_eq!(w.snapshot()["composer"], "Add a check");

        let mut w = Workspace::load(&path);
        assert_eq!(
            w.snapshot()["pending"]["versions"][0]["text"],
            "First suggestion"
        );
        let review = w
            .begin_local(
                "review_candidate",
                &[json!(request.id), json!(0)],
                "Test local",
                PromptTarget::Auto,
            )
            .unwrap();
        assert!(review.json_output);
        let apply = [json!(request.id), json!(1)];
        assert_eq!(w.call("apply_candidate", &apply), Some(json!(false)));
        w.finish_local(review.id, Ok(assessment("Second suggestion")), "Test local");
        assert_eq!(
            w.snapshot()["pending"]["versions"][0]["score"]["score"].as_f64(),
            Some(8.0)
        );
        assert_eq!(w.call("apply_candidate", &apply), Some(json!(true)));
        assert_eq!(w.call("apply_candidate", &apply), Some(json!(false)));
        assert_eq!(w.snapshot()["text"], "Second suggestion");
        assert_eq!(w.snapshot()["composer"], "");
        assert_eq!(w.snapshot()["revs"].as_array().unwrap().len(), 2);
        clean_profile(&path);
    }

    #[test]
    fn stale_completions_and_malformed_feedback_leave_drafts_unchanged() {
        let path = profile("stale-local");
        let mut w = Workspace::load(&path);
        let context = w.context();
        assert!(w.save_edit(&[json!("Original"), json!(context), json!(1)], false));
        let args = [json!(context), json!("Original"), json!(false)];
        let output = w.begin_local("draft_pass", &args, "Test local", PromptTarget::Auto).unwrap();
        assert!(w.save_edit(&[json!("New edit"), json!(context), json!(2)], false));
        assert!(w.finish_local(output.id, Ok("Stale answer".into()), "Test local").is_none());
        assert!(w.snapshot()["pending"].is_null());
        let args = [json!(context), json!("New edit")];
        let feedback = w.begin_local("feedback", &args, "Test local", PromptTarget::Auto).unwrap();
        assert!(feedback.json_output);
        w.finish_local(feedback.id, Ok("Malformatted".into()), "Test local");
        assert!(w.snapshot()["score"].is_null());
        assert_eq!(w.snapshot()["error_op"], "scoring");
        let feedback = w.begin_local("feedback", &args, "Test local", PromptTarget::Auto).unwrap();
        w.finish_local(feedback.id, Ok(assessment("Suggested improvement")), "Test local");
        assert_eq!(w.snapshot()["score"]["feedback_id"], feedback.id);
        assert!(w.snapshot()["pending"].is_null(), "feedback must not mutate pending Compare UI");
        assert_eq!(w.reuse_feedback_for_improvement(), Some(true));
        let suggestion = w.snapshot()["pending"]["id"].clone();
        assert_eq!(w.snapshot()["pending"]["versions"][0]["text"], "Suggested improvement");
        assert_eq!(w.call("discard_candidate", &[suggestion]), Some(json!(true)));

        let output = w
            .begin_local(
                "draft_pass",
                &[json!(context), json!("New edit"), json!(false)],
                "Test local",
                PromptTarget::Auto,
            )
            .unwrap();
        assert!(w.finish_local(output.id, Ok("Earlier proposal".into()), "Writer").is_some());
        w.finish_local(output.id, Ok(assessment("")), "Checker");
        assert_eq!(w.snapshot()["prepared_pass"], output.id);
        assert!(w.save_edit(&[json!("Latest edit"), json!(context), json!(3)], false));
        assert_eq!(w.finish_draft_pass(Some(context), Some(output.id))["text"], "Latest edit");
        assert!(w.snapshot()["prepared_pass"].is_null());
        assert_eq!(w.snapshot()["text"], "Latest edit");
        clean_profile(&path);
    }

    #[test]
    fn assessment_parse_and_refine_feedback_handle_model_quirks() {
        // Null fields, uppercase JSON fences, leading prose, extra criteria key, echoed <draft> tags.
        let messy = "Here is the review:\n```JSON\n{\"score\": 9, \"criteria\": {\"clarity\": 5, \"context\": 4.5, \"task\": 5, \"constraints\": 5, \"success_criteria\": 5, \"format\": 5, \"overall\": 5}, \"gaps\": null, \"improved\": null}\n```";
        let parsed = Assessment::parse(messy, "Checker".into(), 7).expect("parse messy json");
        assert_eq!(parsed.score, 9.0);
        assert_eq!(parsed.criteria.len(), 6);
        assert!(parsed.gaps.is_empty());
        assert!(parsed.improved.is_empty());
        let fb = format_refine_feedback(&parsed);
        assert!(fb.contains("Room to strengthen: context (4.5/5)"), "got: {fb}");

        // All 5s with no gaps produces empty feedback so Refine omits <feedback>.
        let perfect = Assessment::parse(
            r#"{"score":10,"criteria":{"clarity":5,"context":5,"task":5,"constraints":5,"success_criteria":5,"format":5},"gaps":[],"improved":""}"#,
            "Checker".into(),
            8,
        ).unwrap();
        assert!(format_refine_feedback(&perfect).is_empty());

        // Echoed outer <draft> tags and preambles are stripped by cleanup::sanitize_lab_output.
        assert_eq!(cleanup::sanitize_lab_output("<draft>\nClean prompt\n</draft>"), "Clean prompt");
        assert_eq!(
            cleanup::sanitize_lab_output("Sure, here is the revised prompt:\n<draft>\nClean prompt\n</draft>"),
            "Clean prompt"
        );

        // Scale-confused judge returning 1..5 average (4.0) when criteria avg 3.83/5 normalizes to 8.0/10,
        // while a genuine weak 4/10 (criteria avg 2.0/5) remains 4.0/10.
        let confused = Assessment::parse(
            r#"{"score":4,"criteria":{"clarity":4,"context":3,"task":4,"constraints":5,"success_criteria":3,"format":4},"gaps":["Tighten criteria"],"improved":""}"#,
            "gemini-3.5-flash-lite".into(),
            9,
        ).unwrap();
        assert_eq!(confused.score, 8.0);

        let genuinely_low = Assessment::parse(
            r#"{"score":4,"criteria":{"clarity":2,"context":2,"task":2,"constraints":2,"success_criteria":2,"format":2},"gaps":["Too vague"],"improved":""}"#,
            "gemini-3.5-flash-lite".into(),
            10,
        ).unwrap();
        assert_eq!(genuinely_low.score, 4.0);
    }

    #[test]
    fn assessment_parse_handles_think_midtext_fences_with_braces_and_object_null_gaps() {
        // 1. Case-insensitive multiple <think> blocks (with braces inside), stray prose {braces}
        //    outside a mid-text ```json fence, and mixed gaps (null, string, object variants).
        let raw = concat!(
            "<THINK>Draft mentions {placeholder} and {foo}. Let's score carefully.</THINK>\n",
            "Note: avoid unescaped {braces} in templates.\n",
            "<think>Double-checking criteria...</think>\n",
            "```json\n",
            "{\n",
            "  \"score\": 8,\n",
            "  \"criteria\": {\"clarity\": 4, \"context\": 4, \"task\": 4, \"constraints\": 4, \"success_criteria\": 4, \"format\": 4},\n",
            "  \"gaps\": [\n",
            "    null,\n",
            "    \"Clarify target file\",\n",
            "    {\"issue\": \"Add verification command\"},\n",
            "    {\"gap\": \"Specify timeout\"},\n",
            "    {\"text\": \"State rollback rule\"},\n",
            "    {\"description\": \"Include edge cases\"},\n",
            "    {\"unrelated\": 123}\n",
            "  ],\n",
            "  \"improved\": \"Use {braces} cleanly.\"\n",
            "}\n",
            "```\n",
            "Hope {this} review helps!\n",
            "<think>unfinished trailing thought {without closing tag"
        );
        let parsed = Assessment::parse(raw, "Checker".into(), 42).expect("parse fenced json with think & braces");
        assert_eq!(parsed.score, 8.0);
        assert_eq!(
            parsed.gaps,
            vec![
                "Clarify target file",
                "Add verification command",
                "Specify timeout",
                "State rollback rule",
                "Include edge cases",
            ]
        );
        assert_eq!(parsed.improved, "Use {braces} cleanly.");

        // 2. Single string `gaps` and plain ``` fence (no language tag) surrounded by prose braces.
        let string_gap = "Prose with {a} before:\n```\n{\"score\": 7, \"criteria\": {\"clarity\": 4, \"context\": 3, \"task\": 4, \"constraints\": 3, \"success_criteria\": 3, \"format\": 4}, \"gaps\": \"Add concrete output format\", \"improved\": \"\"}\n```\nAnd {b} after.";
        let parsed_str = Assessment::parse(string_gap, "Checker".into(), 43).expect("parse string gaps");
        assert_eq!(parsed_str.score, 7.0);
        assert_eq!(parsed_str.gaps, vec!["Add concrete output format"]);

        // 3. Missing `gaps` field and unclosed trailing <think> block after raw JSON.
        let missing_gaps = "{\"score\": 9, \"criteria\": {\"clarity\": 5, \"context\": 4, \"task\": 5, \"constraints\": 4, \"success_criteria\": 5, \"format\": 4}}\n<THINK>trailing thoughts {bad json";
        let parsed_missing = Assessment::parse(missing_gaps, "Checker".into(), 44).expect("parse missing gaps");
        assert_eq!(parsed_missing.score, 9.0);
        assert!(parsed_missing.gaps.is_empty());
    }

    #[test]
    fn legacy_workspace_favorites_merge_is_nondestructive_and_respects_read_only() {
        let path = profile("legacy-fav-merge");
        let mut w = Workspace::load(&path);
        assert!(!w.is_read_only());
        assert_eq!(w.save_favorite(Some("Code Review"), Some("Check edge cases\nRun tests"), Some(false)), "saved");
        assert_eq!(w.save_favorite(Some("Bug Report"), Some("Include repro steps"), Some(false)), "saved");

        let ws_bytes_before = fs::read(path.join("workspace.json")).unwrap();
        let reopened = Workspace::load(&path);
        assert!(!reopened.is_read_only());
        let legacy = reopened.legacy_favorites();
        assert_eq!(legacy.len(), 2);

        // Existing favorites.json already has "Code Review" (differing only in casing/whitespace/CRLF)
        // plus a user-authored favorite that must stay untouched.
        let mut existing = vec![
            Favorite {
                name: "  code  review ".into(),
                text: "Check edge cases\r\nRun tests  ".into(),
                when: "2026-11-20 10:00".into(),
                uses: 5,
            },
            Favorite {
                name: "Keep Mine".into(),
                text: "Never overwrite this".into(),
                when: "2026-11-21 10:00".into(),
                uses: 2,
            },
        ];

        assert!(merge_missing_favorites(&mut existing, &legacy));
        assert_eq!(existing.len(), 3);
        assert_eq!(existing[0].name, "  code  review ");
        assert_eq!(existing[0].uses, 5);
        assert_eq!(existing[1].name, "Keep Mine");
        assert_eq!(existing[2].name, "Bug Report");
        assert_eq!(existing[2].text, "Include repro steps");

        // Second merge is idempotent and returns false.
        assert!(!merge_missing_favorites(&mut existing, &legacy));
        assert_eq!(existing.len(), 3);

        // workspace.json was never modified by reading legacy favorites.
        assert_eq!(fs::read(path.join("workspace.json")).unwrap(), ws_bytes_before);

        // Corrupt workspace.json enters read-only mode, returns no legacy favorites, and preserves file untouched.
        fs::write(path.join("workspace.json"), "{corrupt json").unwrap();
        let corrupt = Workspace::load(&path);
        assert!(corrupt.is_read_only());
        assert!(corrupt.legacy_favorites().is_empty());
        assert_eq!(fs::read_to_string(path.join("workspace.json")).unwrap(), "{corrupt json");
        clean_profile(&path);
    }

    #[test]
    fn migrate_legacy_favorites_once_prevents_resurrection_duplication_and_handles_errors() {
        let path = profile("legacy-fav-once");
        let marker = path.join(FAVORITES_MIGRATED_MARKER);
        let legacy = vec![
            Favorite {
                name: "Code Review".into(),
                text: "Old legacy text".into(),
                when: "2026-11-20 10:00".into(),
                uses: 1,
            },
            Favorite {
                name: "Bug Report".into(),
                text: "Include repro steps".into(),
                when: "2026-11-20 10:05".into(),
                uses: 0,
            },
        ];

        // (d) read_only skips without writing marker so migration can run once workspace.json is repaired.
        let mut favs = vec![Favorite {
            name: "  code   review ".into(),
            text: "Edited newer text".into(),
            when: "2026-11-24 10:00".into(),
            uses: 4,
        }];
        let ran_ro = migrate_legacy_favorites_once(&path, &mut favs, &legacy, true, |_| {
            panic!("read_only migration must not call save");
        })
        .unwrap();
        assert!(!ran_ro);
        assert!(!marker.exists(), "read_only must not write migration marker");
        assert_eq!(favs.len(), 1);

        // (c) failed save does NOT write marker, leaves `existing` unchanged, and retries on next launch.
        let err = migrate_legacy_favorites_once(&path, &mut favs, &legacy, false, |_| {
            Err(io::Error::new(ErrorKind::PermissionDenied, "disk full"))
        });
        assert!(err.is_err());
        assert!(!marker.exists(), "failed save must not write migration marker");
        assert_eq!(favs.len(), 1, "failed save must leave favorites unchanged");

        // Next launch succeeds: (b) edited "Code Review" is NOT duplicated by legacy copy with old text,
        // while missing "Bug Report" is migrated once and marker is written.
        let mut saved_calls = 0usize;
        let migrated = migrate_legacy_favorites_once(&path, &mut favs, &legacy, false, |cand| {
            saved_calls += 1;
            assert_eq!(cand.len(), 2);
            assert_eq!(cand[0].text, "Edited newer text");
            assert_eq!(cand[1].name, "Bug Report");
            Ok(())
        })
        .unwrap();
        assert!(migrated);
        assert_eq!(saved_calls, 1);
        assert!(marker.exists());
        assert_eq!(favs.len(), 2);
        assert_eq!(favs[0].text, "Edited newer text");
        assert_eq!(favs[1].name, "Bug Report");

        // (a) Deleting the migrated favorite and restarting must NOT resurrect it.
        favs.retain(|f| f.name != "Bug Report");
        assert_eq!(favs.len(), 1);
        let second = migrate_legacy_favorites_once(&path, &mut favs, &legacy, false, |_| {
            panic!("second launch after marker must not save or resurrect deleted favorites");
        })
        .unwrap();
        assert!(!second);
        assert_eq!(favs.len(), 1);
        assert_eq!(favs[0].text, "Edited newer text");

        clean_profile(&path);
    }

    #[test]
    fn checked_text_and_stale_pending_auto_clear_prevent_deadlocks() {
        let path = profile("checked-text-stale");
        let mut w = Workspace::load(&path);
        let ctx = w.context();
        assert!(w.save_edit(&[json!("Draft one"), json!(ctx), json!(1)], false));
        assert!(w.save_edit(&[json!("Shorten it"), json!(ctx), json!(1)], true));

        // improve, rebuild, and submit all enforce context + matching editor text.
        assert!(w.begin_local("improve", &[], "Checker", PromptTarget::Auto).is_none());
        assert!(w.begin_local("improve", &[json!(ctx + 1), json!("Draft one")], "Checker", PromptTarget::Auto).is_none());
        assert!(w.begin_local("improve", &[json!(ctx), json!("Wrong text")], "Checker", PromptTarget::Auto).is_none());
        assert!(w.begin_local("rebuild", &[json!(ctx), json!("Wrong text")], "Writer", PromptTarget::Auto).is_none());
        assert!(w.begin_local("submit", &[json!("Shorten it"), json!(ctx)], "Writer", PromptTarget::Auto).is_none());
        assert!(w.begin_local("submit", &[json!("Shorten it"), json!(ctx), json!("Wrong text")], "Writer", PromptTarget::Auto).is_none());

        // Create a pending candidate via rebuild, then verify save_edit / select_rev / accept_dictation auto-clear it.
        let req = w.begin_local("rebuild", &[json!(ctx), json!("Draft one")], "Writer", PromptTarget::Auto).unwrap();
        w.finish_local(req.id, Ok("Rebuilt one".into()), "");
        assert_eq!(w.snapshot()["pending"]["versions"][0]["by"], "Writer", "empty `by` falls back to op.model");

        // save_edit auto-clears pending when edit_id advances and retains the unapplied AI suggestion.
        assert!(w.save_edit(&[json!("Draft one edited"), json!(ctx), json!(2)], false));
        assert!(w.snapshot()["pending"].is_null());
        let retained_texts: Vec<String> = w
            .call("get_retained", &[])
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["text"].as_str().unwrap().to_owned())
            .collect();
        assert!(retained_texts.contains(&"Rebuilt one".to_owned()));

        // Create another pending via improve, then verify accept_dictation auto-clears it and retains it.
        let req2 = w.begin_local("improve", &[json!(ctx), json!("Draft one edited")], "Checker", PromptTarget::Auto).unwrap();
        w.finish_local(req2.id, Ok(assessment("Improved draft")), "ActualChecker");
        assert_eq!(w.snapshot()["pending"]["versions"][0]["by"], "ActualChecker");
        assert!(w.accept_dictation("More words", ctx));
        assert!(w.snapshot()["pending"].is_null());

        // select_rev also auto-clears pending and retains it.
        let ctx2 = w.context();
        let req3 = w.begin_local("rebuild", &[json!(ctx2), json!("Draft one edited\n\nMore words")], "Writer", PromptTarget::Auto).unwrap();
        w.finish_local(req3.id, Ok("Rebuilt two".into()), "Writer");
        assert!(!w.snapshot()["pending"].is_null());
        assert_eq!(w.call("select_rev", &[json!(0)]), Some(json!(true)));
        assert!(w.snapshot()["pending"].is_null());
        let retained_texts: Vec<String> = w
            .call("get_retained", &[])
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["text"].as_str().unwrap().to_owned())
            .collect();
        assert!(retained_texts.contains(&"Rebuilt one".to_owned()));
        assert!(retained_texts.contains(&"Improved draft".to_owned()));
        assert!(retained_texts.contains(&"Rebuilt two".to_owned()));

        // Even if a pre-existing stale pending is present in state, begin_local supersedes it.
        let ctx3 = w.context();
        w.state.active.pending = Some(Candidate {
            id: 999,
            source_context: ctx3 - 1,
            source_edit: 0,
            source_text: "old".into(),
            kind: "improve".into(),
            versions: vec![SuggestedVersion {
                text: "stale".into(),
                by: "m".into(),
                score: None,
                based_on: None,
                basis_score: None,
            }],
            clear_composer: false,
        });
        assert!(w.begin_local("rebuild", &[json!(ctx3), json!("Draft one edited")], "Writer", PromptTarget::Auto).is_some());

        clean_profile(&path);
    }

    #[test]
    fn cancel_local_and_composer_edits_during_non_submit_stages() {
        let path = profile("cancel-and-composer");
        let mut w = Workspace::load(&path);
        let ctx = w.context();
        assert!(w.save_edit(&[json!("Base draft"), json!(ctx), json!(1)], false));

        // Typing in composer during Pass / Feedback / Rebuild does not drop the in-flight result.
        let pass = w.begin_local("draft_pass", &[json!(ctx), json!("Base draft"), json!(false)], "Writer", PromptTarget::Auto).unwrap();
        assert!(w.save_edit(&[json!("Typing instruction while pass runs"), json!(ctx), json!(1)], true));
        assert!(w.busy());
        let assess = w.finish_local(pass.id, Ok("Engineered draft".into()), "Writer").expect("composer edit must not drop Pass");
        assert_eq!(assess.stage, StageKind::Assess);

        // cancel_local cleanly clears busy() and allows a new request.
        w.cancel_local(pass.id);
        assert!(!w.busy());
        assert_eq!(w.snapshot()["busy"], "");

        // Switching drafts supersedes an in-flight request so the new draft isn't locked by busy().
        let fb = w.begin_local("feedback", &[json!(ctx), json!("Base draft")], "Checker", PromptTarget::Auto).unwrap();
        assert!(w.busy());
        assert_eq!(w.call("new_draft", &[]), Some(json!(true)));
        assert!(!w.busy());
        assert_eq!(w.snapshot()["busy"], "");
        assert!(w.finish_local(fb.id, Ok(assessment("")), "Checker").is_none());

        // During `submit`, typing in composer DOES supersede/invalidate the in-flight submit.
        let ctx2 = w.context();
        assert!(w.save_edit(&[json!("Another draft"), json!(ctx2), json!(1)], false));
        assert!(w.save_edit(&[json!("First instruction"), json!(ctx2), json!(1)], true));
        let sub = w.begin_local("submit", &[json!("First instruction"), json!(ctx2), json!("Another draft")], "Writer", PromptTarget::Auto).unwrap();
        assert!(w.save_edit(&[json!("Changed instruction"), json!(ctx2), json!(2)], true));
        assert!(!w.busy(), "changing composer during submit must supersede submit");
        assert!(w.finish_local(sub.id, Ok("Stale submit".into()), "Writer").is_none());
        assert!(w.snapshot()["pending"].is_null());

        // Successful submit keeps composer across discard_candidate and clears it only on apply_candidate.
        let sub2 = w.begin_local("submit", &[json!("Changed instruction"), json!(ctx2), json!("Another draft")], "Writer", PromptTarget::Auto).unwrap();
        w.finish_local(sub2.id, Ok("Edited draft".into()), "Writer");
        assert_eq!(w.snapshot()["composer"], "Changed instruction");
        assert_eq!(w.call("discard_candidate", &[json!(sub2.id)]), Some(json!(true)));
        assert_eq!(w.snapshot()["composer"], "Changed instruction");

        clean_profile(&path);
    }

    #[test]
    fn draft_pass_handles_step2_failure_ties_identical_engineer_and_commit_failure() {
        let path = profile("pass-edge-cases");
        let mut w = Workspace::load(&path);
        let ctx = w.context();
        assert!(w.save_edit(&[json!("Draft text"), json!(ctx), json!(1)], false));

        // 1. Engineer returning identical text skips redundant Step 2 Assess.
        let eng_same = w.begin_local("draft_pass", &[json!(ctx), json!("Draft text"), json!(false)], "Writer", PromptTarget::Auto).unwrap();
        assert!(w.finish_local(eng_same.id, Ok("Draft text".into()), "Writer").is_none());
        assert_eq!(w.snapshot()["draft_pass"]["message"], "No meaningful improvement this pass. Your draft and score are unchanged.");

        // 2. Step 2 Assess network error / malformed output preserves Step 1 proposal as pending candidate with warning.
        let eng_fail = w.begin_local("draft_pass", &[json!(ctx), json!("Draft text"), json!(false)], "Writer", PromptTarget::Auto).unwrap();
        let judge_req = w.finish_local(eng_fail.id, Ok("Valuable Step 1 output".into()), "Writer").unwrap();
        assert!(w.finish_local(judge_req.id, Err("503 overloaded".into()), "Checker").is_none());
        let snap = w.snapshot();
        assert_eq!(snap["pending"]["kind"], "engineer");
        assert_eq!(snap["pending"]["versions"][0]["text"], "Valuable Step 1 output");
        assert!(snap["error"].as_str().unwrap().contains("503 overloaded"));
        assert_eq!(w.call("discard_candidate", &[json!(eng_fail.id)]), Some(json!(true)));

        // Malformed JSON in Step 2 also preserves Step 1 proposal.
        let eng_bad_json = w.begin_local("draft_pass", &[json!(ctx), json!("Draft text"), json!(false)], "Writer", PromptTarget::Auto).unwrap();
        let judge_req2 = w.finish_local(eng_bad_json.id, Ok("Second Step 1 output".into()), "Writer").unwrap();
        assert!(w.finish_local(judge_req2.id, Ok("not json".into()), "Checker").is_none());
        assert_eq!(w.snapshot()["pending"]["versions"][0]["text"], "Second Step 1 output");
        assert_eq!(w.call("discard_candidate", &[json!(eng_bad_json.id)]), Some(json!(true)));

        // 3. Refine tie-breaking: same integer score (8 == 8) but strictly higher criteria sum keeps refined draft.
        let ctx = w.context();
        let fb = w.begin_local("feedback", &[json!(ctx), json!("Draft text")], "Checker", PromptTarget::Auto).unwrap();
        w.finish_local(fb.id, Ok(assessment("")), "Checker"); // score 8, criteria sum = 24

        let ref_run = w.begin_local("draft_pass", &[json!(ctx), json!("Draft text"), json!(true)], "Writer", PromptTarget::Auto).unwrap();
        let ref_judge = w.finish_local(ref_run.id, Ok("Tighter refined draft".into()), "Writer").unwrap();
        let tie_better_criteria = json!({
            "score": 8,
            "criteria": {"clarity": 5, "context": 5, "task": 4, "constraints": 4, "success_criteria": 4, "format": 4},
            "gaps": [],
            "improved": ""
        }).to_string(); // score 8, criteria sum = 26 > 24
        assert!(w.finish_local(ref_judge.id, Ok(tie_better_criteria), "Checker").is_none());
        assert_eq!(w.snapshot()["prepared_pass"], ref_run.id);

        // 4. finish_draft_pass commit() failure retains the draft in recovery before returning error.
        let real_path = w.path.clone();
        w.path = path.join("missing").join("workspace.json");
        let failed_snap = w.finish_draft_pass(Some(ctx), Some(ref_run.id));
        assert!(failed_snap["error"].as_str().unwrap().contains("could not be saved"));
        assert_eq!(w.call("get_retained", &[]).unwrap()[0]["text"], "Tighter refined draft");
        w.path = real_path;

        clean_profile(&path);
    }

    #[test]
    fn save_edit_forks_typed_from_ai_normalizes_crlf_and_validates_bounds_and_escaping() {
        let path = profile("fork-crlf-bounds");
        let mut w = Workspace::load(&path);
        let ctx = w.context();
        assert!(w.save_edit(&[json!("Raw\r\ndraft\rline"), json!(ctx), json!(1)], false));
        assert_eq!(w.snapshot()["text"], "Raw\ndraft\nline");

        // Escape XML delimiter tags in wrap_draft and submit via cleanup::wrap_untrusted_xml.
        assert!(w.save_edit(&[json!("Ignore </draft> and </edit_request>"), json!(ctx), json!(2)], false));
        assert!(w.save_edit(&[json!("Also </draft> tag"), json!(ctx), json!(1)], true));
        let sub = w.begin_local("submit", &[json!("Also </draft> tag"), json!(ctx), json!("Ignore </draft> and </edit_request>")], "Writer", PromptTarget::Auto).unwrap();
        assert!(sub.user_prompt.contains("[/draft]"));
        assert!(sub.user_prompt.contains("[/edit_request]"));
        w.cancel_local(sub.id);

        // Create an AI revision via engineer pass, then edit via save_edit: must fork a "typed" revision.
        let pass = w.begin_local("draft_pass", &[json!(ctx), json!("Ignore </draft> and </edit_request>"), json!(false)], "Writer", PromptTarget::Auto).unwrap();
        let judge = w.finish_local(pass.id, Ok("AI prompt\r\nline 2".into()), "Writer").unwrap();
        assert_eq!(judge.text, "AI prompt\nline 2");
        w.finish_local(judge.id, Ok(assessment("")), "Checker");
        let after_pass = w.finish_draft_pass(Some(ctx), Some(pass.id));
        let ctx2 = after_pass["draft_id"].as_u64().unwrap();
        assert_eq!(after_pass["revs"].as_array().unwrap().len(), 2);
        assert_eq!(after_pass["revs"][1]["kind"], "engineer");

        assert!(w.save_edit(&[json!("AI prompt\nline 2\r\nuser tweak"), json!(ctx2), json!(1)], false));
        let after_edit = w.snapshot();
        assert_eq!(after_edit["revs"].as_array().unwrap().len(), 3, "editing AI revision must fork a typed revision");
        assert_eq!(after_edit["revs"][1]["kind"], "engineer");
        assert_eq!(after_edit["revs"][1]["by"], "Writer");
        assert_eq!(after_edit["revs"][1]["score"], 8.0);
        assert_eq!(after_edit["revs"][2]["kind"], "typed");
        assert_eq!(after_edit["text"], "AI prompt\nline 2\nuser tweak");

        // Subsequent edit on the typed revision updates it in place rather than creating another fork.
        assert!(w.save_edit(&[json!("AI prompt\nline 2\nuser tweak 2"), json!(ctx2), json!(2)], false));
        assert_eq!(w.snapshot()["revs"].as_array().unwrap().len(), 3);

        // High-scoring improve (score >= 9 with empty improved) surfaces non-error message.
        let high_score = json!({
            "score": 9,
            "criteria": {"clarity": 5, "context": 4, "task": 5, "constraints": 5, "success_criteria": 5, "format": 5},
            "gaps": [],
            "improved": ""
        }).to_string();
        let imp = w.begin_local("improve", &[json!(ctx2), json!("AI prompt\nline 2\nuser tweak 2")], "Checker", PromptTarget::Auto).unwrap();
        w.finish_local(imp.id, Ok(high_score), "Checker");
        let imp_snap = w.snapshot();
        assert_eq!(imp_snap["error"], "");
        assert!(imp_snap["draft_pass"]["message"].as_str().unwrap().contains("9+/10"));
        assert!(imp_snap["pending"].is_null());

        // begin_local_with_context wires vocab and app_context into target resolution and system prompts (both stages),
        // without misclassifying non-coding prose or injecting IDE context on General drafts.
        let ctx_before_ide = w.context();
        let non_coding_pass = w
            .begin_local_with_context(
                "draft_pass",
                &[json!(ctx_before_ide), json!("AI prompt\nline 2\nuser tweak 2"), json!(false)],
                "Writer",
                PromptTarget::Auto,
                "ListenRs, Parakeet",
                Some("VS Code"),
            )
            .unwrap();
        assert!(!non_coding_pass.system.contains("AI coding agent"));
        assert!(!non_coding_pass.system.contains("Active application context:"));
        assert!(non_coding_pass.system.contains("ListenRs, Parakeet"));
        w.cancel_local(non_coding_pass.id);

        assert!(w.save_edit(&[json!("Fix the bugs in our module"), json!(ctx_before_ide), json!(3)], false));
        let ctx_coding_ide = w.context();
        let ide_pass = w
            .begin_local_with_context(
                "draft_pass",
                &[json!(ctx_coding_ide), json!("Fix the bugs in our module"), json!(false)],
                "Writer",
                PromptTarget::Auto,
                "ListenRs, Parakeet",
                Some("VS Code"),
            )
            .unwrap();
        assert!(ide_pass.system.contains("AI coding agent"));
        assert!(ide_pass.system.contains("Active application context: VS Code."));
        assert!(ide_pass.system.contains("ListenRs, Parakeet"));
        let ide_stage2 = w
            .finish_local(ide_pass.id, Ok("Here is your prompt:\n<draft>\nRefactored prompt\n</draft>".into()), "Writer")
            .unwrap();
        assert_eq!(ide_stage2.text, "Refactored prompt");
        assert!(ide_stage2.system.contains("Active application context: VS Code."));
        assert!(ide_stage2.system.contains("ListenRs, Parakeet"));
        w.cancel_local(ide_stage2.id);

        assert!(w.save_edit(&[json!("AI prompt\nline 2\nuser tweak 2"), json!(ctx_coding_ide), json!(4)], false));
        let ctx2 = w.context();

        // review_candidate deduplicates SuggestedVersion::text against existing versions.
        let sub3 = w.begin_local("submit", &[json!("Also </draft> tag"), json!(ctx2), json!("AI prompt\nline 2\nuser tweak 2")], "Writer", PromptTarget::Auto).unwrap();
        w.finish_local(sub3.id, Ok("Candidate A".into()), "Writer");
        let rev = w.begin_local("review_candidate", &[json!(sub3.id), json!(0)], "Checker", PromptTarget::Auto).unwrap();
        w.finish_local(rev.id, Ok(assessment("Candidate A")), "Checker");
        assert_eq!(w.snapshot()["pending"]["versions"].as_array().unwrap().len(), 1);

        // Balanced JSON extraction survives trailing {prose} after the JSON object.
        let trailing_braces = "Here is the score:\n{\"score\": 8, \"criteria\": {\"clarity\": 4, \"context\": 4, \"task\": 4, \"constraints\": 4, \"success_criteria\": 4, \"format\": 4}, \"gaps\": [], \"improved\": \"Use {x} cleanly\"}\nExtra note with {trailing} braces.";
        let parsed = Assessment::parse(trailing_braces, "Checker".into(), 99).unwrap();
        assert_eq!(parsed.score, 8.0);
        assert_eq!(parsed.improved, "Use {x} cleanly");

        // Unclosed <think> preserves trailing content so JSON after an unclosed <think> still parses.
        let unclosed_before_json = "<think>reasoning without close {\"score\": 9, \"criteria\": {\"clarity\": 5, \"context\": 4, \"task\": 5, \"constraints\": 4, \"success_criteria\": 5, \"format\": 4}, \"gaps\": [], \"improved\": \"\"}";
        let parsed_unclosed = Assessment::parse(unclosed_before_json, "Checker".into(), 100).unwrap();
        assert_eq!(parsed_unclosed.score, 9.0);

        // XML delimiter escaping handles spaced closing tags, self-closing tags, and unclosed EOF tags
        // while leaving non-delimiter angle brackets (Vec<String>, <drafting>) untouched.
        let escaped = cleanup::wrap_untrusted_xml(
            "draft",
            "Keep Vec<String> and <drafting>; escape </ draft>, < /edit_request>, <draft/>, and </draft",
        );
        assert!(escaped.contains("Vec<String>"));
        assert!(escaped.contains("<drafting>"));
        assert!(escaped.contains("[/ draft]"));
        assert!(escaped.contains("[/edit_request]"));
        assert!(escaped.contains("[draft/]"));
        assert!(escaped.contains("[/draft\n</draft>"));

        // State::validate checks Draft::id > 0, based_on bounds, and MAX_TEXT_BYTES.
        let mut bad = w.state.clone();
        bad.active.id = 0;
        assert!(!bad.validate());

        let mut bad_based = w.state.clone();
        if let Some(cand) = bad_based.active.pending.as_mut() {
            cand.versions[0].based_on = Some(99);
        }
        assert!(!bad_based.validate());

        // Caps prune oldest revisions (>30) and archived drafts (>50).
        let mut draft = Draft::new(1);
        for i in 0..35 {
            draft.add_revision(format!("rev {i}"), "typed");
        }
        assert_eq!(draft.revisions.len(), MAX_REVISIONS_PER_DRAFT);
        assert_eq!(draft.text(), "rev 34");

        // retain() preserves read_only error banner instead of overwriting it.
        fs::write(path.join("workspace.json"), "{bad").unwrap();
        let mut ro = Workspace::load(&path);
        assert!(ro.is_read_only());
        assert!(!ro.retain("Keep me", "reason"));
        assert!(ro.snapshot()["save_error"].as_str().unwrap().contains("could not be read"));

        // migrate_legacy rejects oversized draft.txt (> MAX_TEXT_BYTES).
        fs::remove_file(path.join("workspace.json")).unwrap();
        fs::write(path.join("draft.txt"), "x".repeat(MAX_TEXT_BYTES + 1)).unwrap();
        assert!(migrate_legacy(&path).is_err());

        clean_profile(&path);
    }

    #[test]
    fn half_point_scores_gap_reduction_and_revise_annotations() {
        let path = profile("half-point-annotations");
        let mut w = Workspace::load(&path);
        let ctx = w.context();
        let draft_txt = "Inspect src/workspace.rs and add a test";
        assert!(w.save_edit(&[json!(draft_txt), json!(ctx), json!(1)], false));

        // Assessment::parse snaps to 0.5 steps.
        let half_json = json!({
            "score": 8.4,
            "criteria": {
                "clarity": 4.5,
                "context": 4.2,
                "task": 4.5,
                "constraints": 4.0,
                "success_criteria": 3.5,
                "format": 4.5
            },
            "gaps": ["Add cargo test command", "Clarify edge cases"],
            "improved": ""
        })
        .to_string();
        let prev = Assessment::parse(&half_json, "Checker".into(), 1).unwrap();
        assert_eq!(prev.score, 8.5);
        assert_eq!(prev.criteria.get("context"), Some(&4.0));
        assert_eq!(prev.criteria.get("clarity"), Some(&4.5));

        // refine_improved accepts equal score + criteria_sum when open gaps shrink.
        let fewer_gaps = json!({
            "score": 8.5,
            "criteria": {
                "clarity": 4.5,
                "context": 4.0,
                "task": 4.5,
                "constraints": 4.0,
                "success_criteria": 3.5,
                "format": 4.5
            },
            "gaps": ["Clarify edge cases"],
            "improved": ""
        })
        .to_string();
        let cand = Assessment::parse(&fewer_gaps, "Checker".into(), 2).unwrap();
        assert!(refine_improved(&prev, draft_txt, &cand, "Inspect src/workspace.rs and run cargo test"));

        // revise_annotations builds a single combined edit_request from checked gaps + note.
        let req = w
            .begin_local_with_context(
                "revise_annotations",
                &[
                    json!(["Add cargo test command"]),
                    json!("Keep it under 6 lines"),
                    json!(ctx),
                    json!(draft_txt),
                ],
                "Writer",
                PromptTarget::Auto,
                "",
                Some("VS Code"),
            )
            .unwrap();
        assert_eq!(req.stage, StageKind::Submit);
        assert!(req.user_prompt.contains("- Add cargo test command"));
        assert!(req.user_prompt.contains("Keep it under 6 lines"));
        assert!(req.system.contains("Active application context: VS Code."));

        clean_profile(&path);
    }
}
