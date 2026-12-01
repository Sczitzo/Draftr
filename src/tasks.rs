#![allow(dead_code)]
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TaskStore {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub next_id: u64,
    pub tasks: Vec<StandaloneTask>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub meeting_completions: HashMap<String, bool>,
}

impl Default for TaskStore {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            next_id: 1,
            tasks: Vec::new(),
            meeting_completions: HashMap::new(),
        }
    }
}

fn meeting_completion_key(meeting_id: u64, item_index: usize) -> String {
    format!("{meeting_id}:{item_index}")
}

impl TaskStore {
    /// Add a new standalone manual task.
    pub fn add_task(
        &mut self,
        text: &str,
        priority: TaskPriority,
        due_date: Option<String>,
        now_unix: u64,
    ) -> Result<&StandaloneTask, String> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err("Task text cannot be empty.".into());
        }
        let max_id = self.tasks.iter().map(|t| t.id).max().unwrap_or(0);
        let id = self.next_id.max(max_id.saturating_add(1));
        self.next_id = id.saturating_add(1);

        let clean_due = due_date
            .map(|d| d.trim().to_owned())
            .filter(|d| !d.is_empty());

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

    pub fn get(&self, id: u64) -> Option<&StandaloneTask> {
        self.tasks.iter().find(|t| t.id == id)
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

    pub fn set_due_date(&mut self, id: u64, due_date: Option<String>) -> bool {
        let Some(task) = self.tasks.iter_mut().find(|t| t.id == id) else {
            return false;
        };
        task.due_date = due_date
            .map(|d| d.trim().to_owned())
            .filter(|d| !d.is_empty());
        true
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

    pub fn toggle_meeting_item(&mut self, meeting_id: u64, item_index: usize) -> bool {
        let key = meeting_completion_key(meeting_id, item_index);
        let next = !self.meeting_completions.get(&key).copied().unwrap_or(false);
        if next {
            self.meeting_completions.insert(key, true);
        } else {
            self.meeting_completions.remove(&key);
        }
        next
    }
}

/// Aggregated view of any task regardless of source (Manual, Scratchpad, or Meeting).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnifiedTask {
    /// Stable identifier such as `"manual:1"`, `"scratch:4:2"`, or `"meeting:12:0"`.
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
/// into a single sorted list (open first, high priority first, newest first).
pub fn aggregate_tasks(
    store: &TaskStore,
    notes: &[ScratchNote],
    meetings: &[MeetingNote],
) -> Vec<UnifiedTask> {
    aggregate_tasks_with_meeting_states(store, notes, meetings, None)
}

/// Like [`aggregate_tasks`], accepting optional external meeting completion vectors
/// (`meeting_id -> Vec<bool>`) when stored alongside `MeetingNote`.
pub fn aggregate_tasks_with_meeting_states(
    store: &TaskStore,
    notes: &[ScratchNote],
    meetings: &[MeetingNote],
    meeting_done_map: Option<&HashMap<u64, Vec<bool>>>,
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
        for item in extract_checklist_lines(&note.body) {
            out.push(UnifiedTask {
                key: format!("scratch:{}:{}", note.id, item.line_index),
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
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(|t| t.to_lowercase())
        .filter(|t| !t.is_empty())
        .collect();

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

/// Toggle completion for a [`UnifiedTask`] directly in its authoritative store:
/// - `Manual`: toggles `StandaloneTask.done` in `store`
/// - `Scratchpad`: toggles `- [ ]` <-> `- [x]` right inside `ScratchNote.body`
/// - `Meeting`: toggles `MeetingNote.completed_action_items[item_index]` via `toggle_action_item`
///
/// Returns `Some(new_done_state)` if the toggle succeeded.
pub fn toggle_unified_task(
    task: &UnifiedTask,
    store: &mut TaskStore,
    scratchpad: &mut ScratchpadStore,
    meetings: &mut [MeetingNote],
    now_unix: u64,
) -> Option<bool> {
    match task.source {
        TaskSource::Manual => {
            let id = task.standalone_id?;
            store.toggle_standalone(id, now_unix)
        }
        TaskSource::Scratchpad {
            note_id,
            line_index,
        } => {
            let note = scratchpad.get_mut(note_id)?;
            let (updated_body, new_done) = toggle_checklist_line(&note.body, line_index)?;
            note.body = updated_body;
            note.updated_unix = now_unix;
            Some(new_done)
        }
        TaskSource::Meeting {
            meeting_id,
            item_index,
        } => toggle_meeting_action(store, meetings, meeting_id, item_index),
    }
}

/// Toggle a unified task by its stable key (`"manual:<id>"`, `"scratch:<note_id>:<line>"`,
/// or `"meeting:<meeting_id>:<item_index>"`) for CLI/MCP convenience.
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
        "scratch" => {
            let note_id = parts.next()?.parse::<u64>().ok()?;
            let line_index = parts.next()?.parse::<usize>().ok()?;
            let note = scratchpad.get_mut(note_id)?;
            let (updated_body, new_done) = toggle_checklist_line(&note.body, line_index)?;
            note.body = updated_body;
            note.updated_unix = now_unix;
            Some(new_done)
        }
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

pub fn save_tasks(store: &TaskStore) -> std::io::Result<()> {
    save_tasks_to(&storage::data_dir().join(TASKS_FILENAME), store)
}

pub fn load_tasks_from(path: &Path) -> TaskStore {
    let raw = match std::fs::read_to_string(path) {
        Ok(s) if !s.trim().is_empty() => s,
        _ => return TaskStore::default(),
    };
    let mut store = if raw.trim_start().starts_with('[') {
        let tasks: Vec<StandaloneTask> = serde_json::from_str(&raw).unwrap_or_default();
        let next_id = tasks.iter().map(|t| t.id).max().unwrap_or(0).saturating_add(1);
        TaskStore {
            schema_version: CURRENT_SCHEMA_VERSION,
            next_id,
            tasks,
            meeting_completions: HashMap::new(),
        }
    } else {
        serde_json::from_str::<TaskStore>(&raw).unwrap_or_default()
    };
    let max_id = store.tasks.iter().map(|t| t.id).max().unwrap_or(0);
    store.next_id = store.next_id.max(max_id.saturating_add(1));
    store
}

pub fn save_tasks_to(path: &Path, store: &TaskStore) -> std::io::Result<()> {
    let json = serde_json::to_vec_pretty(store)?;
    storage::atomic_write(path, &json)
}

#[cfg(test)]
mod tests {
    use super::*;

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
            toggle_unified_task(&scratch_task, &mut task_store, &mut scratch, &mut meetings, 600),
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
            toggle_unified_task(&unified[0], &mut task_store, &mut scratch, &mut meetings, 620),
            Some(true)
        );
        assert!(task_store.get(manual_id).unwrap().done);
        assert_eq!(task_store.get(manual_id).unwrap().completed_unix, Some(620));

        // Re-aggregating now shows 0 open tasks
        let refreshed = aggregate_tasks(&task_store, &scratch.notes, &meetings);
        assert_eq!(count_open_tasks(&refreshed), 0);

        // Toggling meeting task back off via toggle_unified_task updates MeetingNote directly
        let meeting_task = refreshed
            .iter()
            .find(|t| matches!(t.source, TaskSource::Meeting { meeting_id: 900, item_index: 0 }))
            .unwrap()
            .clone();
        assert_eq!(
            toggle_unified_task(&meeting_task, &mut task_store, &mut scratch, &mut meetings, 625),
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
}
