//! Unified My Tasks aggregator & standalone task persistence.
//!
//! Merges standalone tasks (`%APPDATA%\Draftr\tasks.json`), Scratchpad Markdown
//! checklist items (`- [ ]` / `- [x]`), and Meeting action items (`MeetingNote.action_items`)
//! into one sortable, filterable view with bidirectional completion toggles.

use crate::meeting::MeetingNote;
use crate::scratchpad::{extract_checklist_lines, toggle_checklist_line, ScratchNote, ScratchpadStore};
use crate::storage::{self, CURRENT_SCHEMA_VERSION};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

const TASKS_FILENAME: &str = "tasks.json";
/// Maximum standalone manual tasks allowed on creation (existing over-cap files load intact).
pub const MAX_MANUAL_TASKS: usize = 2_000;
/// Maximum task text length in Unicode scalar characters.
pub const MAX_TASK_TEXT_CHARS: usize = 1_000;
/// Maximum due-date label length in Unicode scalar characters.
pub const MAX_TASK_DUE_CHARS: usize = 40;

/// Due-date urgency classification for an open task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DueStatus {
    None,
    Overdue,
    DueToday,
    UpcomingIso,
    Freeform,
}

/// Parse an exact strict `YYYY-MM-DD` calendar date, validating month and leap-year day bounds.
pub fn parse_iso_date(raw: &str) -> Option<(i32, u32, u32)> {
    let s = raw.trim();
    if s.len() != 10 {
        return None;
    }
    let bytes = s.as_bytes();
    if bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    if !bytes[..4].iter().all(u8::is_ascii_digit)
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
        || !bytes[8..10].iter().all(u8::is_ascii_digit)
    {
        return None;
    }
    let y: i32 = s[0..4].parse().ok()?;
    let m: u32 = s[5..7].parse().ok()?;
    let d: u32 = s[8..10].parse().ok()?;
    if !(1..=9999).contains(&y) || !(1..=12).contains(&m) {
        return None;
    }
    let max_day = crate::insights::days_in_month(y, m);
    if d < 1 || d > max_day {
        return None;
    }
    Some((y, m, d))
}

fn looks_like_iso_attempt(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b[..4].iter().all(u8::is_ascii_digit)
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[8..10].iter().all(u8::is_ascii_digit)
}

/// Parse and normalize an optional due-date string against `today_ymd`:
/// - empty -> `Ok(None)`
/// - `"today"` -> `Ok(Some("YYYY-MM-DD"))`
/// - `"tomorrow"` -> `Ok(Some("YYYY-MM-DD"))` (civil next day)
/// - `"YYYY-MM-DD"` -> validated calendar date (rejects invalid dates like `2026-02-29` / `2026-13-01`)
/// - short freeform label (`<= MAX_TASK_DUE_CHARS`, no control chars) -> `Ok(Some(trimmed))`
pub fn parse_and_normalize_due_date(
    raw: &str,
    today_ymd: (i32, u32, u32),
) -> Result<Option<String>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().any(char::is_control) {
        return Err("Due date cannot contain control characters.".into());
    }
    if trimmed.chars().count() > MAX_TASK_DUE_CHARS {
        return Err(format!(
            "Due date must be at most {MAX_TASK_DUE_CHARS} characters."
        ));
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower == "today" {
        return Ok(Some(format!(
            "{:04}-{:02}-{:02}",
            today_ymd.0, today_ymd.1, today_ymd.2
        )));
    }
    if lower == "tomorrow" {
        let next_days = crate::insights::days_from_civil(today_ymd.0, today_ymd.1, today_ymd.2) + 1;
        let (y, m, d) = crate::insights::civil_from_days(next_days);
        return Ok(Some(format!("{y:04}-{m:02}-{d:02}")));
    }
    if looks_like_iso_attempt(trimmed) {
        if let Some((y, m, d)) = parse_iso_date(trimmed) {
            return Ok(Some(format!("{y:04}-{m:02}-{d:02}")));
        }
        return Err(format!(
            "\"{trimmed}\" is not a valid calendar date. Use YYYY-MM-DD, \"today\", or \"tomorrow\"."
        ));
    }
    Ok(Some(trimmed.to_owned()))
}

/// Classify a task's due date against local `today_ymd`. Completed tasks always return `DueStatus::None`.
pub fn classify_due_date(
    due: Option<&str>,
    done: bool,
    today_ymd: (i32, u32, u32),
) -> DueStatus {
    if done {
        return DueStatus::None;
    }
    let Some(raw) = due.map(str::trim).filter(|s| !s.is_empty()) else {
        return DueStatus::None;
    };
    if let Some((y, m, d)) = parse_iso_date(raw) {
        match (y, m, d).cmp(&today_ymd) {
            std::cmp::Ordering::Less => DueStatus::Overdue,
            std::cmp::Ordering::Equal => DueStatus::DueToday,
            std::cmp::Ordering::Greater => DueStatus::UpcomingIso,
        }
    } else {
        DueStatus::Freeform
    }
}

fn default_schema_version() -> u32 {
    CURRENT_SCHEMA_VERSION
}

/// Origin of a [`UnifiedTask`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TaskSource {
    #[default]
    Manual,
    Meeting {
        meeting_id: u64,
        item_index: usize,
    },
    Scratchpad {
        note_id: u64,
        line_index: usize,
    },
}

/// Priority level for standalone and aggregated tasks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskPriority {
    Low = 0,
    #[default]
    Normal = 1,
    High = 2,
}

impl TaskPriority {
    pub const ALL: [TaskPriority; 3] = [
        TaskPriority::Low,
        TaskPriority::Normal,
        TaskPriority::High,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Normal => "Normal",
            Self::High => "High",
        }
    }
}

/// Filter presets for the Tasks screen and CLI/MCP queries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskFilter {
    #[default]
    Open,
    Done,
    All,
    Manual,
    Meetings,
    Scratchpad,
}

/// Standalone user task persisted in `%APPDATA%\Draftr\tasks.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StandaloneTask {
    pub id: u64,
    pub text: String,
    pub done: bool,
    pub priority: TaskPriority,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_date: Option<String>,
    pub created_unix: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_unix: Option<u64>,
}

/// Persisted standalone tasks plus optional local completion states for meeting action items
/// (`"{meeting_id}:{item_index}" -> bool`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TaskStore {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub next_id: u64,
    pub tasks: Vec<StandaloneTask>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub meeting_completions: HashMap<String, bool>,
    #[serde(flatten)]
    pub extra_fields: serde_json::Map<String, serde_json::Value>,
}

impl Default for TaskStore {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            next_id: 1,
            tasks: Vec::new(),
            meeting_completions: HashMap::new(),
            extra_fields: serde_json::Map::new(),
        }
    }
}

fn meeting_completion_key(meeting_id: u64, item_index: usize) -> String {
    format!("{meeting_id}:{item_index}")
}

impl TaskStore {
    /// Add a new standalone manual task using current local calendar date for `"today"`/`"tomorrow"`.
    pub fn add_task(
        &mut self,
        text: &str,
        priority: TaskPriority,
        due_date: Option<String>,
        now_unix: u64,
    ) -> Result<&StandaloneTask, String> {
        self.add_task_at(text, priority, due_date, now_unix, storage::local_today_ymd())
    }

    /// Add a new standalone manual task with explicit `today_ymd` for deterministic date parsing.
    pub fn add_task_at(
        &mut self,
        text: &str,
        priority: TaskPriority,
        due_date: Option<String>,
        now_unix: u64,
        today_ymd: (i32, u32, u32),
    ) -> Result<&StandaloneTask, String> {
        if self.tasks.len() >= MAX_MANUAL_TASKS {
            return Err(format!(
                "You can keep up to {MAX_MANUAL_TASKS} manual tasks. Clear completed tasks to add more."
            ));
        }
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err("Task text cannot be empty.".into());
        }
        if trimmed.chars().count() > MAX_TASK_TEXT_CHARS {
            return Err(format!(
                "Task text must be at most {MAX_TASK_TEXT_CHARS} characters."
            ));
        }
        let clean_due = match due_date {
            Some(d) => parse_and_normalize_due_date(&d, today_ymd)?,
            None => None,
        };
        let max_id = self.tasks.iter().map(|t| t.id).max().unwrap_or(0);
        let id = self.next_id.max(max_id.saturating_add(1));
        self.next_id = id.saturating_add(1);

        self.tasks.push(StandaloneTask {
            id,
            text: trimmed.to_owned(),
            done: false,
            priority,
            due_date: clean_due,
            created_unix: now_unix,
            completed_unix: None,
        });
        Ok(self.tasks.last().expect("just pushed"))
    }

    #[cfg(test)]
    pub fn get(&self, id: u64) -> Option<&StandaloneTask> {
        self.tasks.iter().find(|t| t.id == id)
    }

    pub fn update_task(
        &mut self,
        id: u64,
        text: &str,
        due_date: Option<String>,
        today_ymd: (i32, u32, u32),
    ) -> Result<(), String> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err("Task text cannot be empty.".into());
        }
        let existing_len = self
            .tasks
            .iter()
            .find(|t| t.id == id)
            .map(|t| t.text.chars().count())
            .ok_or_else(|| "Task not found.".to_owned())?;
        let next_len = trimmed.chars().count();
        if next_len > MAX_TASK_TEXT_CHARS && next_len > existing_len {
            return Err(format!(
                "Task text must be at most {MAX_TASK_TEXT_CHARS} characters."
            ));
        }
        let clean_due = match due_date {
            Some(d) => parse_and_normalize_due_date(&d, today_ymd)?,
            None => None,
        };
        let task = self.tasks.iter_mut().find(|t| t.id == id).expect("checked above");
        task.text = trimmed.to_owned();
        task.due_date = clean_due;
        Ok(())
    }

    /// Remove all completed manual tasks and return them for 1-step Undo.
    pub fn take_completed_manual(&mut self) -> Vec<StandaloneTask> {
        let mut removed = Vec::new();
        let mut kept = Vec::with_capacity(self.tasks.len());
        for task in self.tasks.drain(..) {
            if task.done {
                removed.push(task);
            } else {
                kept.push(task);
            }
        }
        self.tasks = kept;
        removed
    }

    /// Restore a previously deleted standalone task (bumping ID only if claimed externally).
    pub fn restore_task(&mut self, mut task: StandaloneTask) -> u64 {
        if task.id == 0 || self.tasks.iter().any(|t| t.id == task.id) {
            let max_id = self.tasks.iter().map(|t| t.id).max().unwrap_or(0);
            let id = self.next_id.max(max_id.saturating_add(1));
            self.next_id = id.saturating_add(1);
            task.id = id;
        } else {
            self.next_id = self.next_id.max(task.id.saturating_add(1));
        }
        let id = task.id;
        self.tasks.push(task);
        id
    }

    /// Restore multiple previously cleared manual tasks (for 1-step Undo).
    pub fn restore_tasks(&mut self, tasks: Vec<StandaloneTask>) {
        for task in tasks {
            let _ = self.restore_task(task);
        }
    }

    pub fn toggle_standalone(&mut self, id: u64, now_unix: u64) -> Option<bool> {
        let task = self.tasks.iter_mut().find(|t| t.id == id)?;
        task.done = !task.done;
        task.completed_unix = if task.done { Some(now_unix) } else { None };
        Some(task.done)
    }

    pub fn set_priority(&mut self, id: u64, priority: TaskPriority) -> bool {
        let Some(task) = self.tasks.iter_mut().find(|t| t.id == id) else {
            return false;
        };
        task.priority = priority;
        true
    }

    pub fn set_due_date(&mut self, id: u64, due_date: Option<String>) -> Result<bool, String> {
        let normalized = parse_and_normalize_due_date(
            due_date.as_deref().unwrap_or(""),
            storage::local_today_ymd(),
        )?;
        let Some(task) = self.tasks.iter_mut().find(|t| t.id == id) else {
            return Ok(false);
        };
        task.due_date = normalized;
        Ok(true)
    }

    pub fn delete_standalone(&mut self, id: u64) -> bool {
        let before = self.tasks.len();
        self.tasks.retain(|t| t.id != id);
        self.tasks.len() != before
    }

    pub fn is_meeting_item_done(&self, meeting_id: u64, item_index: usize) -> bool {
        self.meeting_completions
            .get(&meeting_completion_key(meeting_id, item_index))
            .copied()
            .unwrap_or(false)
    }

    pub fn set_meeting_item_done(&mut self, meeting_id: u64, item_index: usize, done: bool) {
        let key = meeting_completion_key(meeting_id, item_index);
        if done {
            self.meeting_completions.insert(key, true);
        } else {
            self.meeting_completions.remove(&key);
        }
    }
}

/// Aggregated view of any task regardless of source (Manual, Scratchpad, or Meeting).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnifiedTask {
    /// Opaque key. Scratchpad keys expire whenever their source note changes.
    pub key: String,
    pub standalone_id: Option<u64>,
    pub text: String,
    pub done: bool,
    pub priority: TaskPriority,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_date: Option<String>,
    pub source: TaskSource,
    pub source_label: String,
    pub created_unix: u64,
}

/// Aggregate standalone tasks, scratchpad Markdown checklists, and meeting action items
/// into a single sorted list (open first, high priority first, due urgency, newest first).
pub fn aggregate_tasks(
    store: &TaskStore,
    notes: &[ScratchNote],
    meetings: &[MeetingNote],
) -> Vec<UnifiedTask> {
    aggregate_tasks_at(store, notes, meetings, storage::local_today_ymd())
}

/// Like [`aggregate_tasks`], using an explicit local `today_ymd` for due-date sorting.
pub fn aggregate_tasks_at(
    store: &TaskStore,
    notes: &[ScratchNote],
    meetings: &[MeetingNote],
    today_ymd: (i32, u32, u32),
) -> Vec<UnifiedTask> {
    aggregate_tasks_with_meeting_states_at(store, notes, meetings, None, today_ymd)
}

/// Like [`aggregate_tasks`], accepting optional external meeting completion vectors
/// (`meeting_id -> Vec<bool>`) when stored alongside `MeetingNote`.
#[allow(dead_code)]
pub fn aggregate_tasks_with_meeting_states(
    store: &TaskStore,
    notes: &[ScratchNote],
    meetings: &[MeetingNote],
    meeting_done_map: Option<&HashMap<u64, Vec<bool>>>,
) -> Vec<UnifiedTask> {
    aggregate_tasks_with_meeting_states_at(
        store,
        notes,
        meetings,
        meeting_done_map,
        storage::local_today_ymd(),
    )
}

fn due_sort_key(task: &UnifiedTask, today_ymd: (i32, u32, u32)) -> (u8, (i32, u32, u32)) {
    if task.done {
        return (3, (9999, 12, 31));
    }
    match classify_due_date(task.due_date.as_deref(), false, today_ymd) {
        DueStatus::Overdue => (
            0,
            task.due_date
                .as_deref()
                .and_then(parse_iso_date)
                .unwrap_or((9999, 12, 31)),
        ),
        DueStatus::DueToday => (1, today_ymd),
        DueStatus::UpcomingIso => (
            2,
            task.due_date
                .as_deref()
                .and_then(parse_iso_date)
                .unwrap_or((9999, 12, 31)),
        ),
        DueStatus::Freeform | DueStatus::None => (3, (9999, 12, 31)),
    }
}

pub fn aggregate_tasks_with_meeting_states_at(
    store: &TaskStore,
    notes: &[ScratchNote],
    meetings: &[MeetingNote],
    meeting_done_map: Option<&HashMap<u64, Vec<bool>>>,
    today_ymd: (i32, u32, u32),
) -> Vec<UnifiedTask> {
    let mut out = Vec::new();

    // 1. Standalone manual tasks
    for t in &store.tasks {
        out.push(UnifiedTask {
            key: format!("manual:{}", t.id),
            standalone_id: Some(t.id),
            text: t.text.clone(),
            done: t.done,
            priority: t.priority,
            due_date: t.due_date.clone(),
            source: TaskSource::Manual,
            source_label: "Manual".to_owned(),
            created_unix: t.created_unix,
        });
    }

    // 2. Scratchpad Markdown checklist lines (`- [ ]` / `- [x]`)
    for note in notes {
        let note_label = if note.title.trim().is_empty() {
            "Scratchpad".to_owned()
        } else {
            format!("Scratchpad: {}", note.title.trim())
        };
        let items = extract_checklist_lines(&note.body);
        if items.is_empty() {
            continue;
        }
        let revision = scratch_revision(note);
        for item in items {
            out.push(UnifiedTask {
                key: scratch_key(note.id, item.line_index, &revision),
                standalone_id: None,
                text: item.text,
                done: item.done,
                priority: TaskPriority::Normal,
                due_date: None,
                source: TaskSource::Scratchpad {
                    note_id: note.id,
                    line_index: item.line_index,
                },
                source_label: note_label.clone(),
                created_unix: note.updated_unix.max(note.created_unix),
            });
        }
    }

    // 3. Meeting action items
    for meeting in meetings {
        let title = if meeting.title.trim().is_empty() {
            "Untitled meeting"
        } else {
            meeting.title.trim()
        };
        let label = format!("Meeting: {title}");
        let ext_done = meeting_done_map.and_then(|m| m.get(&meeting.id));
        for (idx, item) in meeting.action_items.iter().enumerate() {
            let trimmed = item.trim();
            if trimmed.is_empty() {
                continue;
            }
            let done = ext_done
                .and_then(|v| v.get(idx).copied())
                .or_else(|| meeting.completed_action_items.get(idx).copied())
                .unwrap_or_else(|| store.is_meeting_item_done(meeting.id, idx));
            out.push(UnifiedTask {
                key: format!("meeting:{}:{}", meeting.id, idx),
                standalone_id: None,
                text: trimmed.to_owned(),
                done,
                priority: TaskPriority::Normal,
                due_date: None,
                source: TaskSource::Meeting {
                    meeting_id: meeting.id,
                    item_index: idx,
                },
                source_label: label.clone(),
                created_unix: meeting.id,
            });
        }
    }

    out.sort_by(|a, b| {
        a.done
            .cmp(&b.done)
            .then_with(|| b.priority.cmp(&a.priority))
            .then_with(|| due_sort_key(a, today_ymd).cmp(&due_sort_key(b, today_ymd)))
            .then_with(|| b.created_unix.cmp(&a.created_unix))
            .then_with(|| a.key.cmp(&b.key))
    });

    out
}

/// Filter aggregated tasks by [`TaskFilter`] and optional case-insensitive search query.
pub fn filter_tasks<'a>(
    tasks: &'a [UnifiedTask],
    filter: TaskFilter,
    query: &str,
) -> Vec<&'a UnifiedTask> {
    let tokens = storage::query_tokens(query);

    tasks
        .iter()
        .filter(|t| {
            let matches_filter = match filter {
                TaskFilter::All => true,
                TaskFilter::Open => !t.done,
                TaskFilter::Done => t.done,
                TaskFilter::Manual => matches!(t.source, TaskSource::Manual),
                TaskFilter::Meetings => matches!(t.source, TaskSource::Meeting { .. }),
                TaskFilter::Scratchpad => matches!(t.source, TaskSource::Scratchpad { .. }),
            };
            if !matches_filter {
                return false;
            }
            if tokens.is_empty() {
                return true;
            }
            let text_l = t.text.to_lowercase();
            let src_l = t.source_label.to_lowercase();
            tokens
                .iter()
                .all(|tok| text_l.contains(tok) || src_l.contains(tok))
        })
        .collect()
}

fn toggle_meeting_action(
    store: &mut TaskStore,
    meetings: &mut [MeetingNote],
    meeting_id: u64,
    item_index: usize,
) -> Option<bool> {
    let meeting = meetings.iter_mut().find(|m| m.id == meeting_id)?;
    if item_index >= meeting.action_items.len() {
        return None;
    }
    if meeting.completed_action_items.get(item_index).is_none()
        && store.is_meeting_item_done(meeting_id, item_index)
    {
        meeting.set_action_item_completed(item_index, true);
    }
    let next = meeting.toggle_action_item(item_index);
    store
        .meeting_completions
        .remove(&meeting_completion_key(meeting_id, item_index));
    Some(next)
}

// Hash the note once per list. Include exact text for edits made outside Draftr,
// even if the timestamp and revision were left unchanged.
fn scratch_revision(note: &ScratchNote) -> ring::digest::Context {
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    for field in [note.id, note.created_unix, note.updated_unix, note.revision, note.title.len() as u64] {
        hash.update(&field.to_le_bytes());
    }
    hash.update(note.title.as_bytes());
    hash.update(note.body.as_bytes());
    hash
}

fn scratch_key(id: u64, index: usize, revision: &ring::digest::Context) -> String {
    use base64::Engine;
    let mut hash = revision.clone();
    hash.update(&(index as u64).to_le_bytes());
    let token = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(hash.finish().as_ref());
    format!("scratch:{id}:{index}:{token}")
}

/// Check and apply against the freshly loaded note under the caller's write lock.
/// A successful write consumes the key, even after two toggles in one second.
pub fn toggle_scratch_task(
    key: &str,
    scratchpad: &mut ScratchpadStore,
    now_unix: u64,
) -> Result<bool, String> {
    const STALE: &str = "This checklist changed or its key expired. Refresh Tasks and select the item again.";
    let mut parts = key.strip_prefix("scratch:").ok_or(STALE)?.split(':');
    let id = parts.next().and_then(|v| v.parse::<u64>().ok()).ok_or(STALE)?;
    let index = parts.next().and_then(|v| v.parse::<usize>().ok()).ok_or(STALE)?;
    let mut matches = scratchpad.notes.iter_mut().filter(|n| n.id == id);
    let note = matches.next().ok_or(STALE)?;
    if matches.next().is_some() {
        return Err("Multiple notes share this ID. Review the source notes in Scratchpad.".into());
    }
    if key != scratch_key(id, index, &scratch_revision(note)) {
        return Err(STALE.into());
    }
    // Equal labels can represent different tasks. Never search or relocate by text.
    if !extract_checklist_lines(&note.body).iter().any(|item| item.line_index == index) {
        return Err(STALE.into());
    }
    let (body, done) = toggle_checklist_line(&note.body, index).ok_or(STALE)?;
    note.revision = note.revision.checked_add(1).ok_or("Scratchpad revision limit reached.")?;
    note.body = body;
    note.updated_unix = now_unix;
    Ok(done)
}

/// Toggle a unified task by its listed key.
pub fn toggle_task_by_key(
    key: &str,
    store: &mut TaskStore,
    scratchpad: &mut ScratchpadStore,
    meetings: &mut [MeetingNote],
    now_unix: u64,
) -> Option<bool> {
    let mut parts = key.trim().split(':');
    match parts.next()? {
        "manual" => {
            let id = parts.next()?.parse::<u64>().ok()?;
            store.toggle_standalone(id, now_unix)
        }
        "scratch" => toggle_scratch_task(key.trim(), scratchpad, now_unix).ok(),
        "meeting" => {
            let meeting_id = parts.next()?.parse::<u64>().ok()?;
            let item_index = parts.next()?.parse::<usize>().ok()?;
            toggle_meeting_action(store, meetings, meeting_id, item_index)
        }
        _ => None,
    }
}

pub fn count_open_tasks(tasks: &[UnifiedTask]) -> usize {
    tasks.iter().filter(|t| !t.done).count()
}

pub fn load_tasks() -> TaskStore {
    load_tasks_from(&storage::data_dir().join(TASKS_FILENAME))
}

/// Strictly load tasks from `path`: missing/empty -> `Ok(Default)`, corrupt/I/O error -> `Err`.
/// Never truncates over-cap stores on load.
pub fn load_tasks_from_strict(path: &Path) -> Result<TaskStore, String> {
    let raw = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(TaskStore::default()),
        Err(e) => return Err(format!("Could not read tasks.json: {e}")),
    };
    if raw.trim().is_empty() {
        return Ok(TaskStore::default());
    }
    let mut store = if raw.trim_start().starts_with('[') {
        let tasks: Vec<StandaloneTask> = serde_json::from_str(&raw)
            .map_err(|e| format!("tasks.json is invalid JSON: {e}"))?;
        let next_id = tasks.iter().map(|t| t.id).max().unwrap_or(0).saturating_add(1);
        TaskStore {
            schema_version: CURRENT_SCHEMA_VERSION,
            next_id,
            tasks,
            meeting_completions: HashMap::new(),
            extra_fields: serde_json::Map::new(),
        }
    } else {
        serde_json::from_str::<TaskStore>(&raw)
            .map_err(|e| format!("tasks.json is invalid JSON: {e}"))?
    };
    let max_id = store.tasks.iter().map(|t| t.id).max().unwrap_or(0);
    store.next_id = store.next_id.max(max_id.saturating_add(1));
    Ok(store)
}

pub fn load_tasks_from(path: &Path) -> TaskStore {
    load_tasks_from_strict(path).unwrap_or_default()
}

pub fn mutate_tasks_locked<T>(
    mutate: impl FnOnce(&mut TaskStore) -> Result<T, String>,
) -> Result<(TaskStore, T), String> {
    let _lock = storage::DataWriteLock::acquire()?;
    let path = storage::data_dir().join(TASKS_FILENAME);
    let mut store = load_tasks_from_strict(&path)?;
    let out = mutate(&mut store)?;
    save_tasks_to(&path, &store).map_err(|e| format!("Could not save tasks.json: {e}"))?;
    Ok((store, out))
}

pub fn save_tasks_to(path: &Path, store: &TaskStore) -> std::io::Result<()> {
    let json = serde_json::to_vec_pretty(store)?;
    storage::atomic_write(path, &json)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first_scratch_key(store: &ScratchpadStore) -> String {
        aggregate_tasks(&TaskStore::default(), &store.notes, &[])[0].key.clone()
    }

    #[test]
    fn scratch_keys_bind_exact_note_and_line_even_when_time_is_unchanged() {
        let mut store = ScratchpadStore::default();
        let original = "- [ ] Alpha\n- [ ] Beta";
        let id = store.create_note("List", original, None, "manual", 10).id;
        let key = first_scratch_key(&store);
        assert!(key.starts_with(&format!("scratch:{id}:0:")));
        for invalid in [
            format!("scratch:{id}:0"),
            key.replace(":0:", ":1:"),
            format!("{key}:extra"),
        ] {
            assert!(toggle_scratch_task(&invalid, &mut store, 10).is_err());
            assert_eq!(store.get(id).unwrap().body, original);
        }
        for body in [
            "- [ ] Beta\n- [ ] Alpha",
            "- [ ] New\n- [ ] Alpha\n- [ ] Beta",
            "- [ ] Beta",
            "- [ ] Alpha\r\n- [ ] Beta",
            "- [ ] Edited\n- [ ] Beta",
            "- [x] Alpha\n- [ ] Beta",
        ] {
            store.get_mut(id).unwrap().body = body.into();
            let before = store.notes.clone();
            assert!(toggle_scratch_task(&key, &mut store, 10).is_err());
            assert_eq!(store.notes, before);
        }
        store.delete_note(id);
        assert!(toggle_scratch_task(&key, &mut store, 10).is_err());
    }

    #[test]
    fn scratch_distinguishes_duplicate_labels_and_rejects_ambiguous_note_ids() {
        let mut store = ScratchpadStore::default();
        let id = store.create_note("List", "- [ ] Same\n* [ ] Same", None, "manual", 10).id;
        let tasks = aggregate_tasks(&TaskStore::default(), &store.notes, &[]);
        assert_ne!(tasks[0].key, tasks[1].key);
        assert!(toggle_scratch_task(&tasks[1].key, &mut store, 10).unwrap());
        assert_eq!(store.get(id).unwrap().body, "- [ ] Same\n* [x] Same");
        assert!(toggle_scratch_task(&tasks[0].key, &mut store, 10).is_err());
        let key = first_scratch_key(&store);
        store.notes.push(store.notes[0].clone());
        let before = store.notes.clone();
        assert!(toggle_scratch_task(&key, &mut store, 10).is_err());
        assert_eq!(store.notes, before);
    }

    #[test]
    fn scratch_consumes_key_even_if_two_toggles_restore_original_body_in_one_second() {
        let mut store = ScratchpadStore::default();
        let body = "Heading\r\n  * [ ] Alpha\r\n";
        let id = store.create_note("List", body, None, "manual", 10).id;
        let key = first_scratch_key(&store);
        assert!(toggle_scratch_task(&key, &mut store, 10).unwrap());
        assert_eq!(store.get(id).unwrap().body, "Heading\r\n  * [x] Alpha\r\n");
        assert!(toggle_scratch_task(&key, &mut store, 10).is_err());
        let fresh = first_scratch_key(&store);
        assert!(!toggle_scratch_task(&fresh, &mut store, 10).unwrap());
        assert_eq!(store.get(id).unwrap().body, body);
        assert!(toggle_scratch_task(&key, &mut store, 10).is_err());
    }

    #[test]
    fn unified_tasks_aggregates_filters_and_toggles_all_three_sources() {
        let dir = std::env::temp_dir().join(format!("draftr-tasks-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(TASKS_FILENAME);

        let mut task_store = TaskStore::default();
        let manual_id = task_store
            .add_task("Prepare release notes", TaskPriority::High, Some("2026-12-05".into()), 500)
            .unwrap()
            .id;
        assert!(task_store.add_task("   ", TaskPriority::Low, None, 500).is_err());

        let mut scratch = ScratchpadStore::default();
        let note_id = scratch
            .create_note(
                "Wave 1",
                "Plan:\n- [ ] Write transforms module\n- [x] Read architecture doc",
                None,
                "manual",
                400,
            )
            .id;

        let mut meetings = vec![MeetingNote {
            id: 900,
            title: "Design Review".into(),
            action_items: vec![
                "Verify PNG card dimensions".into(),
                "   ".into(), // blank ignored
            ],
            ..Default::default()
        }];

        let unified = aggregate_tasks(&task_store, &scratch.notes, &meetings);
        assert_eq!(unified.len(), 4);
        // Open High-priority manual task sorts first
        assert_eq!(unified[0].key, format!("manual:{manual_id}"));
        assert_eq!(unified[0].priority, TaskPriority::High);
        assert_eq!(count_open_tasks(&unified), 3);

        // Filters work cleanly
        assert_eq!(filter_tasks(&unified, TaskFilter::Open, "").len(), 3);
        assert_eq!(filter_tasks(&unified, TaskFilter::Done, "").len(), 1);
        assert_eq!(filter_tasks(&unified, TaskFilter::Meetings, "png").len(), 1);
        assert_eq!(filter_tasks(&unified, TaskFilter::Scratchpad, "transforms").len(), 1);

        // Toggle scratchpad checkbox writes straight back into ScratchNote.body
        let scratch_task = unified
            .iter()
            .find(|t| matches!(t.source, TaskSource::Scratchpad { line_index: 1, .. }))
            .unwrap()
            .clone();
        assert_eq!(
            toggle_task_by_key(&scratch_task.key, &mut task_store, &mut scratch, &mut meetings, 600),
            Some(true)
        );
        assert!(scratch.get(note_id).unwrap().body.contains("- [x] Write transforms module"));

        // Toggle meeting task via stable key writes directly into MeetingNote.completed_action_items
        assert_eq!(
            toggle_task_by_key("meeting:900:0", &mut task_store, &mut scratch, &mut meetings, 610),
            Some(true)
        );
        assert!(meetings[0].is_action_item_completed(0));
        assert_eq!(meetings[0].completed_action_items, vec![true, false]);
        // Out-of-bounds or missing meeting IDs fail safely
        assert_eq!(
            toggle_task_by_key("meeting:900:9", &mut task_store, &mut scratch, &mut meetings, 611),
            None
        );
        assert_eq!(
            toggle_task_by_key("meeting:999:0", &mut task_store, &mut scratch, &mut meetings, 612),
            None
        );

        // Toggle manual task
        assert_eq!(
            toggle_task_by_key(&unified[0].key, &mut task_store, &mut scratch, &mut meetings, 620),
            Some(true)
        );
        assert!(task_store.get(manual_id).unwrap().done);
        assert_eq!(task_store.get(manual_id).unwrap().completed_unix, Some(620));

        // Re-aggregating now shows 0 open tasks
        let refreshed = aggregate_tasks(&task_store, &scratch.notes, &meetings);
        assert_eq!(count_open_tasks(&refreshed), 0);

        // Toggling meeting task back off updates MeetingNote directly
        let meeting_task = refreshed
            .iter()
            .find(|t| matches!(t.source, TaskSource::Meeting { meeting_id: 900, item_index: 0 }))
            .unwrap()
            .clone();
        assert_eq!(
            toggle_task_by_key(&meeting_task.key, &mut task_store, &mut scratch, &mut meetings, 625),
            Some(false)
        );
        assert!(!meetings[0].is_action_item_completed(0));
        let reopened = aggregate_tasks(&task_store, &scratch.notes, &meetings);
        assert_eq!(count_open_tasks(&reopened), 1);

        // Persistence roundtrip
        save_tasks_to(&path, &task_store).unwrap();
        let loaded = load_tasks_from(&path);
        assert_eq!(loaded.tasks.len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tasks_caps_edit_clear_completed_and_local_due_date_classification() {
        let dir = std::env::temp_dir().join(format!("draftr-tasks-strict-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(TASKS_FILENAME);

        // Strict loader: missing -> Ok(default), corrupt -> Err
        assert!(load_tasks_from_strict(&path).unwrap().tasks.is_empty());
        std::fs::write(&path, "{broken tasks").unwrap();
        assert!(load_tasks_from_strict(&path).is_err());

        // Due date parsing & normalization (including leap year & year rollover)
        assert_eq!(
            parse_and_normalize_due_date("today", (2026, 2, 28)).unwrap(),
            Some("2026-02-28".into())
        );
        assert_eq!(
            parse_and_normalize_due_date("Tomorrow", (2026, 2, 28)).unwrap(),
            Some("2026-03-01".into())
        );
        assert_eq!(
            parse_and_normalize_due_date("tomorrow", (2028, 2, 28)).unwrap(),
            Some("2028-02-29".into())
        );
        assert_eq!(
            parse_and_normalize_due_date("tomorrow", (2026, 12, 31)).unwrap(),
            Some("2027-01-01".into())
        );
        assert!(parse_and_normalize_due_date("2026-02-29", (2026, 2, 1)).is_err());
        assert!(parse_and_normalize_due_date("2026-02-31", (2026, 2, 1)).is_err());
        assert!(parse_and_normalize_due_date("2026-13-01", (2026, 2, 1)).is_err());
        assert_eq!(
            parse_and_normalize_due_date("Friday", (2026, 2, 1)).unwrap(),
            Some("Friday".into())
        );
        assert!(parse_and_normalize_due_date(&"d".repeat(MAX_TASK_DUE_CHARS + 1), (2026, 2, 1)).is_err());

        let today = (2026, 12, 8);
        assert_eq!(classify_due_date(Some("2026-12-07"), false, today), DueStatus::Overdue);
        assert_eq!(classify_due_date(Some("2026-12-08"), false, today), DueStatus::DueToday);
        assert_eq!(classify_due_date(Some("2026-12-10"), false, today), DueStatus::UpcomingIso);
        assert_eq!(classify_due_date(Some("Friday"), false, today), DueStatus::Freeform);
        // Completed tasks must NEVER show Overdue/DueToday alarms
        assert_eq!(classify_due_date(Some("2026-12-07"), true, today), DueStatus::None);
        assert_eq!(classify_due_date(Some("2026-12-08"), true, today), DueStatus::None);

        // Sorting within same priority: Overdue -> DueToday -> UpcomingIso (asc) -> undated
        let mut store = TaskStore::default();
        let id_undated = store.add_task_at("Undated", TaskPriority::Normal, None, 900, today).unwrap().id;
        let id_upcoming = store
            .add_task_at("Upcoming", TaskPriority::Normal, Some("2026-12-12".into()), 800, today)
            .unwrap()
            .id;
        let id_today = store
            .add_task_at("Today", TaskPriority::Normal, Some("today".into()), 700, today)
            .unwrap()
            .id;
        let id_overdue = store
            .add_task_at("Overdue", TaskPriority::Normal, Some("2026-12-01".into()), 600, today)
            .unwrap()
            .id;

        let sorted = aggregate_tasks_at(&store, &[], &[], today);
        let keys: Vec<&str> = sorted.iter().map(|t| t.key.as_str()).collect();
        assert_eq!(
            keys,
            vec![
                format!("manual:{id_overdue}"),
                format!("manual:{id_today}"),
                format!("manual:{id_upcoming}"),
                format!("manual:{id_undated}"),
            ]
        );

        // Edit task & reject > MAX_TASK_TEXT_CHARS
        store
            .update_task(id_undated, "Edited text", Some("tomorrow".into()), today)
            .unwrap();
        assert_eq!(store.get(id_undated).unwrap().text, "Edited text");
        assert_eq!(store.get(id_undated).unwrap().due_date.as_deref(), Some("2026-12-09"));
        assert!(store
            .update_task(id_undated, &"z".repeat(MAX_TASK_TEXT_CHARS + 1), None, today)
            .is_err());

        // Clear completed manual tasks & Undo restore
        store.toggle_standalone(id_overdue, 1000);
        let cleared = store.take_completed_manual();
        assert_eq!(cleared.len(), 1);
        assert_eq!(cleared[0].id, id_overdue);
        assert!(store.get(id_overdue).is_none());
        store.restore_tasks(cleared);
        assert!(store.get(id_overdue).is_some());

        // Non-truncating load for > MAX_MANUAL_TASKS on disk
        let mut huge = TaskStore::default();
        for i in 1..=(MAX_MANUAL_TASKS as u64 + 3) {
            huge.tasks.push(StandaloneTask {
                id: i,
                text: format!("Task {i}"),
                ..Default::default()
            });
        }
        huge.next_id = MAX_MANUAL_TASKS as u64 + 4;
        save_tasks_to(&path, &huge).unwrap();
        let reloaded = load_tasks_from_strict(&path).unwrap();
        assert_eq!(reloaded.tasks.len(), MAX_MANUAL_TASKS + 3);
        assert_eq!(reloaded.tasks.last().unwrap().id, MAX_MANUAL_TASKS as u64 + 3);
        assert!(reloaded
            .clone()
            .add_task_at("One more", TaskPriority::Normal, None, 2000, today)
            .is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
