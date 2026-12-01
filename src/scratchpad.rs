#![allow(dead_code)]
//! Scratchpad notes, shared Folders, version history snapshots, Markdown export,
//! and Markdown checklist extraction/toggling.
//!
//! Persists locally in `%APPDATA%\Draftr\folders.json` and
//! `%APPDATA%\Draftr\scratchpad.json` via `storage::atomic_write`.

use crate::storage::{self, CURRENT_SCHEMA_VERSION};
use serde::{Deserialize, Serialize};
use std::path::Path;

const FOLDERS_FILENAME: &str = "folders.json";
const SCRATCHPAD_FILENAME: &str = "scratchpad.json";
/// Maximum version history snapshots kept per note.
pub const MAX_NOTE_VERSIONS: usize = 20;
/// Number of WCAG-AA theme palette slots available for folder color dots (`0..4`).
pub const FOLDER_COLOR_SLOTS: u8 = 4;

fn default_schema_version() -> u32 {
    CURRENT_SCHEMA_VERSION
}

/// Where a [`Folder`] appears in the Draftr workspace.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FolderScope {
    Meetings,
    Scratchpad,
    #[default]
    Shared,
}

impl FolderScope {
    pub const ALL: [FolderScope; 3] = [
        FolderScope::Meetings,
        FolderScope::Scratchpad,
        FolderScope::Shared,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Meetings => "Meetings",
            Self::Scratchpad => "Scratchpad",
            Self::Shared => "Shared",
        }
    }

    pub fn matches(self, target: FolderScope) -> bool {
        self == FolderScope::Shared || target == FolderScope::Shared || self == target
    }
}

/// Organizational folder shared across Meetings and/or Scratchpad.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Folder {
    pub id: String,
    pub name: String,
    pub scope: FolderScope,
    /// `0..4` mapped via `theme::Palette::folder_dot` for WCAG-AA across all themes.
    pub color_slot: u8,
}

/// Persisted collection of folders (`%APPDATA%\Draftr\folders.json`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FolderStore {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub next_seq: u64,
    pub folders: Vec<Folder>,
}

impl Default for FolderStore {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            next_seq: 1,
            folders: Vec::new(),
        }
    }
}

impl FolderStore {
    /// Create a new folder with a unique slug ID and validated name.
    pub fn create_folder(
        &mut self,
        name: &str,
        scope: FolderScope,
        color_slot: u8,
    ) -> Result<&Folder, String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("Folder name cannot be empty.".into());
        }
        if trimmed.chars().count() > 64 {
            return Err("Folder name must be at most 64 characters.".into());
        }
        if self
            .folders
            .iter()
            .any(|f| f.name.eq_ignore_ascii_case(trimmed) && f.scope.matches(scope))
        {
            return Err(format!("A folder named \"{trimmed}\" already exists."));
        }

        let seq = self.next_seq.max(self.folders.len() as u64 + 1);
        self.next_seq = seq.saturating_add(1);
        let slug = make_slug(trimmed);
        let mut id = if slug.is_empty() {
            format!("folder-{seq}")
        } else {
            format!("{slug}-{seq}")
        };
        while self.folders.iter().any(|f| f.id == id) {
            let n = self.next_seq;
            self.next_seq = self.next_seq.saturating_add(1);
            id = format!("folder-{n}");
        }

        self.folders.push(Folder {
            id,
            name: trimmed.to_owned(),
            scope,
            color_slot: color_slot % FOLDER_COLOR_SLOTS,
        });
        Ok(self.folders.last().expect("just pushed"))
    }

    pub fn rename_folder(&mut self, id: &str, new_name: &str) -> Result<(), String> {
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return Err("Folder name cannot be empty.".into());
        }
        if trimmed.chars().count() > 64 {
            return Err("Folder name must be at most 64 characters.".into());
        }
        let Some(folder) = self.folders.iter_mut().find(|f| f.id == id) else {
            return Err("Folder not found.".into());
        };
        folder.name = trimmed.to_owned();
        Ok(())
    }

    pub fn delete_folder(&mut self, id: &str) -> bool {
        let before = self.folders.len();
        self.folders.retain(|f| f.id != id);
        self.folders.len() != before
    }

    pub fn find(&self, id: &str) -> Option<&Folder> {
        self.folders.iter().find(|f| f.id == id)
    }

    pub fn folders_for_scope(&self, scope: FolderScope) -> Vec<&Folder> {
        self.folders
            .iter()
            .filter(|f| f.scope.matches(scope))
            .collect()
    }
}

fn make_slug(input: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in input.chars().take(32) {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_matches('-').to_owned()
}

pub fn load_folders() -> FolderStore {
    load_folders_from(&storage::data_dir().join(FOLDERS_FILENAME))
}

pub fn save_folders(store: &FolderStore) -> std::io::Result<()> {
    save_folders_to(&storage::data_dir().join(FOLDERS_FILENAME), store)
}

pub fn load_folders_from(path: &Path) -> FolderStore {
    let raw = match std::fs::read_to_string(path) {
        Ok(s) if !s.trim().is_empty() => s,
        _ => return FolderStore::default(),
    };
    let mut store = if raw.trim_start().starts_with('[') {
        let folders: Vec<Folder> = serde_json::from_str(&raw).unwrap_or_default();
        FolderStore {
            schema_version: CURRENT_SCHEMA_VERSION,
            next_seq: folders.len() as u64 + 1,
            folders,
        }
    } else {
        serde_json::from_str::<FolderStore>(&raw).unwrap_or_default()
    };
    for f in &mut store.folders {
        f.color_slot %= FOLDER_COLOR_SLOTS;
    }
    store.next_seq = store.next_seq.max(store.folders.len() as u64 + 1);
    store
}

pub fn save_folders_to(path: &Path, store: &FolderStore) -> std::io::Result<()> {
    let json = serde_json::to_vec_pretty(store)?;
    storage::atomic_write(path, &json)
}

/// Historical snapshot of a [`ScratchNote`] captured before major edits or transforms.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NoteVersion {
    pub saved_unix: u64,
    pub reason: String,
    pub title: String,
    pub body: String,
}

/// A local voice or text note in the Scratchpad.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScratchNote {
    pub id: u64,
    pub title: String,
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_id: Option<String>,
    pub pinned: bool,
    pub created_unix: u64,
    pub updated_unix: u64,
    /// Origin tag: `"voice"`, `"manual"`, `"meeting"`, or `"cli"`.
    pub source: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub versions: Vec<NoteVersion>,
}

/// Parsed Markdown checklist line inside a [`ScratchNote::body`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChecklistLine {
    /// Zero-based line index in `ScratchNote.body`.
    pub line_index: usize,
    pub text: String,
    pub done: bool,
}

/// Persisted Scratchpad store (`%APPDATA%\Draftr\scratchpad.json`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScratchpadStore {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub next_id: u64,
    pub notes: Vec<ScratchNote>,
}

impl Default for ScratchpadStore {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            next_id: 1,
            notes: Vec::new(),
        }
    }
}

/// Derive a clean fallback title from the first non-empty line of `body` (UTF-8 safe).
pub fn derive_note_title(title: &str, body: &str) -> String {
    let t = title.trim();
    if !t.is_empty() {
        return t.to_owned();
    }
    if let Some(first_line) = body.lines().map(str::trim).find(|l| !l.is_empty()) {
        let stripped = first_line.trim_start_matches(['#', '-', '*', ' ']);
        let clean = if stripped.is_empty() { first_line } else { stripped };
        let truncated: String = clean.chars().take(60).collect();
        if clean.chars().count() > 60 {
            return format!("{}...", truncated.trim_end());
        }
        return truncated;
    }
    "Untitled note".to_owned()
}

fn is_major_edit(old_body: &str, new_body: &str) -> bool {
    if old_body == new_body || old_body.trim().is_empty() {
        return false;
    }
    let old_chars = old_body.chars().count();
    let new_chars = new_body.chars().count();
    let delta = old_chars.abs_diff(new_chars);
    delta >= 40 || (old_chars >= 20 && delta * 4 >= old_chars)
}

impl ScratchpadStore {
    /// Create a new note with monotonic ID and return a reference to it.
    pub fn create_note(
        &mut self,
        title: &str,
        body: &str,
        folder_id: Option<String>,
        source: &str,
        now_unix: u64,
    ) -> &ScratchNote {
        let max_existing = self.notes.iter().map(|n| n.id).max().unwrap_or(0);
        let id = self.next_id.max(max_existing.saturating_add(1));
        self.next_id = id.saturating_add(1);

        let note = ScratchNote {
            id,
            title: derive_note_title(title, body),
            body: body.to_owned(),
            folder_id,
            pinned: false,
            created_unix: now_unix,
            updated_unix: now_unix,
            source: if source.trim().is_empty() {
                "manual".to_owned()
            } else {
                source.trim().to_owned()
            },
            versions: Vec::new(),
        };
        self.notes.push(note);
        self.notes.last().expect("just pushed")
    }

    pub fn get(&self, id: u64) -> Option<&ScratchNote> {
        self.notes.iter().find(|n| n.id == id)
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut ScratchNote> {
        self.notes.iter_mut().find(|n| n.id == id)
    }

    /// Update a note's title/body, automatically capturing a [`NoteVersion`] snapshot
    /// whenever `snapshot_reason` is supplied (e.g. a Transform) or the body undergoes
    /// a major edit.
    pub fn update_note(
        &mut self,
        id: u64,
        new_title: &str,
        new_body: &str,
        snapshot_reason: Option<&str>,
        now_unix: u64,
    ) -> bool {
        let Some(note) = self.notes.iter_mut().find(|n| n.id == id) else {
            return false;
        };
        let resolved_title = derive_note_title(new_title, new_body);
        if note.title == resolved_title && note.body == new_body {
            return true;
        }
        let should_snapshot = snapshot_reason.is_some() || is_major_edit(&note.body, new_body);
        if should_snapshot && (!note.body.trim().is_empty() || !note.title.trim().is_empty()) {
            let reason = snapshot_reason.unwrap_or("major edit").to_owned();
            let prev_saved = note.updated_unix.max(note.created_unix);
            note.versions.push(NoteVersion {
                saved_unix: prev_saved,
                reason,
                title: note.title.clone(),
                body: note.body.clone(),
            });
            if note.versions.len() > MAX_NOTE_VERSIONS {
                let excess = note.versions.len() - MAX_NOTE_VERSIONS;
                note.versions.drain(0..excess);
            }
        }
        note.title = resolved_title;
        note.body = new_body.to_owned();
        note.updated_unix = now_unix;
        true
    }

    /// Restore a saved version snapshot (saving the current content first so nothing is lost).
    pub fn restore_version(&mut self, id: u64, version_index: usize, now_unix: u64) -> bool {
        let Some(note) = self.notes.iter_mut().find(|n| n.id == id) else {
            return false;
        };
        let Some(target) = note.versions.get(version_index).cloned() else {
            return false;
        };
        note.versions.push(NoteVersion {
            saved_unix: note.updated_unix.max(note.created_unix),
            reason: "before restore".to_owned(),
            title: note.title.clone(),
            body: note.body.clone(),
        });
        if note.versions.len() > MAX_NOTE_VERSIONS {
            let excess = note.versions.len() - MAX_NOTE_VERSIONS;
            note.versions.drain(0..excess);
        }
        note.title = target.title;
        note.body = target.body;
        note.updated_unix = now_unix;
        true
    }

    pub fn delete_note(&mut self, id: u64) -> bool {
        let before = self.notes.len();
        self.notes.retain(|n| n.id != id);
        self.notes.len() != before
    }

    pub fn toggle_pin(&mut self, id: u64) -> Option<bool> {
        let note = self.notes.iter_mut().find(|n| n.id == id)?;
        note.pinned = !note.pinned;
        Some(note.pinned)
    }

    pub fn move_to_folder(&mut self, id: u64, folder_id: Option<String>) -> bool {
        let Some(note) = self.notes.iter_mut().find(|n| n.id == id) else {
            return false;
        };
        note.folder_id = folder_id;
        true
    }

    /// Clear `folder_id` on all notes assigned to `deleted_folder_id`.
    pub fn unassign_folder(&mut self, deleted_folder_id: &str) {
        for note in &mut self.notes {
            if note.folder_id.as_deref() == Some(deleted_folder_id) {
                note.folder_id = None;
            }
        }
    }

    /// Return notes filtered by optional `folder_id` and tokenized case-insensitive `query`,
    /// sorted pinned-first, then newest `updated_unix` descending, then `id` descending.
    pub fn sorted_notes(&self, folder_filter: Option<&str>, query: &str) -> Vec<&ScratchNote> {
        let tokens: Vec<String> = query
            .split_whitespace()
            .map(|t| t.to_lowercase())
            .filter(|t| !t.is_empty())
            .collect();

        let mut list: Vec<&ScratchNote> = self
            .notes
            .iter()
            .filter(|n| {
                if let Some(fid) = folder_filter {
                    if n.folder_id.as_deref() != Some(fid) {
                        return false;
                    }
                }
                if tokens.is_empty() {
                    return true;
                }
                let title_l = n.title.to_lowercase();
                let body_l = n.body.to_lowercase();
                tokens
                    .iter()
                    .all(|tok| title_l.contains(tok) || body_l.contains(tok))
            })
            .collect();

        list.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then_with(|| b.updated_unix.cmp(&a.updated_unix))
                .then_with(|| b.id.cmp(&a.id))
        });
        list
    }
}

/// Export a [`ScratchNote`] as clean Markdown (`# Title\n\nBody\n`).
pub fn export_markdown(note: &ScratchNote, folder_name: Option<&str>) -> String {
    let mut out = String::new();
    out.push_str("# ");
    out.push_str(note.title.trim());
    out.push('\n');
    if let Some(folder) = folder_name.map(str::trim).filter(|s| !s.is_empty()) {
        out.push_str(&format!("\n_Folder: {folder}_\n"));
    }
    if !note.body.trim().is_empty() {
        out.push('\n');
        out.push_str(note.body.trim_end());
        out.push('\n');
    }
    out
}

/// Parse a single line for a Markdown checklist prefix (`- [ ] `, `- [x] `, `- [X] `, `* [ ] `, `* [x] `).
/// Returns `(bullet_char, done, checkbox_char_byte_offset, item_text)` if matched.
fn parse_checklist_line(line: &str) -> Option<(char, bool, usize, &str)> {
    let line_no_cr = line.strip_suffix('\r').unwrap_or(line);
    let trimmed = line_no_cr.trim_start_matches([' ', '\t']);
    let indent_len = line_no_cr.len() - trimmed.len();
    let mut chars = trimmed.chars();
    let bullet = chars.next()?;
    if !matches!(bullet, '-' | '*') {
        return None;
    }
    let after_bullet = &trimmed[bullet.len_utf8()..];
    let after_space = after_bullet.strip_prefix(' ')?;
    let (done, rest) = if let Some(r) = after_space.strip_prefix("[ ] ") {
        (false, r)
    } else if let Some(r) = after_space.strip_prefix("[x] ") {
        (true, r)
    } else if let Some(r) = after_space.strip_prefix("[X] ") {
        (true, r)
    } else if after_space == "[ ]" {
        (false, "")
    } else if after_space == "[x]" || after_space == "[X]" {
        (true, "")
    } else {
        return None;
    };
    // Byte offset of the status character inside `[ ]` / `[x]` relative to `line`
    // indent + bullet (1) + space (1) + '[' (1) = indent + 3
    let mark_offset = indent_len + 3;
    Some((bullet, done, mark_offset, rest.trim()))
}

/// Extract all Markdown checklist lines (`- [ ]` / `- [x]`) from `body`.
pub fn extract_checklist_lines(body: &str) -> Vec<ChecklistLine> {
    body.lines()
        .enumerate()
        .filter_map(|(idx, line)| {
            let (_, done, _, text) = parse_checklist_line(line)?;
            if text.is_empty() {
                return None;
            }
            Some(ChecklistLine {
                line_index: idx,
                text: text.to_owned(),
                done,
            })
        })
        .collect()
}

/// Toggle the Markdown checkbox on `line_index` inside `body`, preserving indentation,
/// bullet character, CRLF/LF endings, and all surrounding lines.
/// Returns `Some((updated_body, new_done_state))` if `line_index` was a valid checklist line.
pub fn toggle_checklist_line(body: &str, line_index: usize) -> Option<(String, bool)> {
    let mut out = String::with_capacity(body.len());
    let mut toggled_state: Option<bool> = None;

    for (idx, segment) in body.split_inclusive('\n').enumerate() {
        if idx == line_index {
            let (_, was_done, mark_offset, _) = parse_checklist_line(segment)?;
            let new_done = !was_done;
            let new_mark = if new_done { 'x' } else { ' ' };
            // `mark_offset` points directly at ASCII `' '`, `'x'`, or `'X'`.
            if mark_offset < segment.len()
                && segment.is_char_boundary(mark_offset)
                && segment.is_char_boundary(mark_offset + 1)
            {
                out.push_str(&segment[..mark_offset]);
                out.push(new_mark);
                out.push_str(&segment[mark_offset + 1..]);
                toggled_state = Some(new_done);
            } else {
                return None;
            }
        } else {
            out.push_str(segment);
        }
    }

    toggled_state.map(|state| (out, state))
}

pub fn load_scratchpad() -> ScratchpadStore {
    load_scratchpad_from(&storage::data_dir().join(SCRATCHPAD_FILENAME))
}

pub fn save_scratchpad(store: &ScratchpadStore) -> std::io::Result<()> {
    save_scratchpad_to(&storage::data_dir().join(SCRATCHPAD_FILENAME), store)
}

pub fn load_scratchpad_from(path: &Path) -> ScratchpadStore {
    let raw = match std::fs::read_to_string(path) {
        Ok(s) if !s.trim().is_empty() => s,
        _ => return ScratchpadStore::default(),
    };
    let mut store = if raw.trim_start().starts_with('[') {
        let notes: Vec<ScratchNote> = serde_json::from_str(&raw).unwrap_or_default();
        let next_id = notes.iter().map(|n| n.id).max().unwrap_or(0).saturating_add(1);
        ScratchpadStore {
            schema_version: CURRENT_SCHEMA_VERSION,
            next_id,
            notes,
        }
    } else {
        serde_json::from_str::<ScratchpadStore>(&raw).unwrap_or_default()
    };
    let max_id = store.notes.iter().map(|n| n.id).max().unwrap_or(0);
    store.next_id = store.next_id.max(max_id.saturating_add(1));
    store
}

pub fn save_scratchpad_to(path: &Path, store: &ScratchpadStore) -> std::io::Result<()> {
    let json = serde_json::to_vec_pretty(store)?;
    storage::atomic_write(path, &json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_crud_scope_filter_and_persistence() {
        let dir = std::env::temp_dir().join(format!("draftr-folders-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FOLDERS_FILENAME);

        let mut store = FolderStore::default();
        let f1 = store.create_folder("Engineering", FolderScope::Shared, 1).unwrap().id.clone();
        let f2 = store.create_folder("Standups", FolderScope::Meetings, 2).unwrap().id.clone();
        let f3 = store.create_folder("Ideas", FolderScope::Scratchpad, 7).unwrap().id.clone();

        // Duplicate name in overlapping scope rejected
        assert!(store.create_folder("engineering", FolderScope::Meetings, 0).is_err());
        assert!(store.create_folder("   ", FolderScope::Shared, 0).is_err());

        // Color slot wraps into 0..4
        assert_eq!(store.find(&f3).unwrap().color_slot, 3);

        // Scope filtering includes Shared + matching scope
        assert_eq!(store.folders_for_scope(FolderScope::Meetings).len(), 2);
        assert_eq!(store.folders_for_scope(FolderScope::Scratchpad).len(), 2);

        store.rename_folder(&f2, "Weekly Standups").unwrap();
        assert_eq!(store.find(&f2).unwrap().name, "Weekly Standups");

        save_folders_to(&path, &store).unwrap();
        let loaded = load_folders_from(&path);
        assert_eq!(loaded.folders.len(), 3);
        assert_eq!(loaded.find(&f1).unwrap().name, "Engineering");

        assert!(store.delete_folder(&f1));
        assert!(!store.delete_folder("nonexistent"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scratchpad_versions_sorting_search_markdown_and_checklists() {
        let dir = std::env::temp_dir().join(format!("draftr-scratchpad-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(SCRATCHPAD_FILENAME);

        let mut store = ScratchpadStore::default();
        let id1 = store
            .create_note(
                "",
                "Sprint Checklist\n- [ ] Ship Wave 1 modules\n- [x] Read architecture blueprint\n  * [ ] Add UTF-8 café test",
                Some("eng-1".into()),
                "voice",
                100,
            )
            .id;
        let id2 = store
            .create_note("Launch Notes", "Draft announcement copy", None, "manual", 200)
            .id;

        // Fallback title derived from first line
        assert_eq!(store.get(id1).unwrap().title, "Sprint Checklist");

        // Pinning moves note 1 ahead of newer note 2
        assert_eq!(store.toggle_pin(id1), Some(true));
        let sorted = store.sorted_notes(None, "");
        assert_eq!(sorted[0].id, id1);
        assert_eq!(sorted[1].id, id2);

        // Tokenized search & folder filter
        assert_eq!(store.sorted_notes(Some("eng-1"), "café wave").len(), 1);
        assert_eq!(store.sorted_notes(Some("eng-1"), "announcement").len(), 0);

        // Major edit / transform captures version snapshot and restore works without losing current
        assert!(store.update_note(
            id2,
            "Launch Notes",
            "Updated launch announcement copy after transform",
            Some("transform: Polish & Clarify"),
            250
        ));
        assert_eq!(store.get(id2).unwrap().versions.len(), 1);
        assert_eq!(store.get(id2).unwrap().versions[0].body, "Draft announcement copy");
        assert!(store.restore_version(id2, 0, 300));
        assert_eq!(store.get(id2).unwrap().body, "Draft announcement copy");
        assert_eq!(store.get(id2).unwrap().versions.len(), 2);

        // Checklist extraction & UTF-8 safe in-place toggle
        let items = extract_checklist_lines(&store.get(id1).unwrap().body);
        assert_eq!(items.len(), 3);
        assert_eq!(items[0], ChecklistLine { line_index: 1, text: "Ship Wave 1 modules".into(), done: false });
        assert_eq!(items[1], ChecklistLine { line_index: 2, text: "Read architecture blueprint".into(), done: true });
        assert_eq!(items[2], ChecklistLine { line_index: 3, text: "Add UTF-8 café test".into(), done: false });

        let (toggled_body, now_done) = toggle_checklist_line(&store.get(id1).unwrap().body, 1).unwrap();
        assert!(now_done);
        assert!(toggled_body.contains("- [x] Ship Wave 1 modules"));
        let (toggled_back, now_done2) = toggle_checklist_line(&toggled_body, 1).unwrap();
        assert!(!now_done2);
        assert!(toggled_back.contains("- [ ] Ship Wave 1 modules"));

        // Markdown export
        let md = export_markdown(store.get(id1).unwrap(), Some("Engineering"));
        assert!(md.starts_with("# Sprint Checklist\n"));
        assert!(md.contains("_Folder: Engineering_"));

        // Persistence roundtrip
        save_scratchpad_to(&path, &store).unwrap();
        let loaded = load_scratchpad_from(&path);
        assert_eq!(loaded.notes.len(), 2);
        assert!(loaded.get(id1).unwrap().pinned);

        // Legacy partial JSON deserializes cleanly with defaults
        std::fs::write(&path, r#"[{"id":7,"title":"Legacy","body":"- [ ] old item"}]"#).unwrap();
        let legacy = load_scratchpad_from(&path);
        assert_eq!(legacy.notes.len(), 1);
        assert_eq!(legacy.next_id, 8);
        assert_eq!(extract_checklist_lines(&legacy.notes[0].body).len(), 1);

        // CRLF line endings preserved on toggle
        let crlf = "Header\r\n- [ ] first\r\n- [x] second\r\n";
        let (crlf_toggled, done) = toggle_checklist_line(crlf, 1).unwrap();
        assert!(done);
        assert_eq!(crlf_toggled, "Header\r\n- [x] first\r\n- [x] second\r\n");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
