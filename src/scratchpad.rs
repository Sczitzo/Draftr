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
/// Sentinel UI filter value for "Pinned" that must never be persisted as a real `folder_id`.
pub const PINNED_FOLDER_SENTINEL: &str = "__pinned__";
/// Maximum version history snapshots kept per note.
pub const MAX_NOTE_VERSIONS: usize = 20;
/// Maximum cumulative bytes across all saved version snapshots on a single note.
pub const MAX_NOTE_VERSIONS_TOTAL_BYTES: usize = 256 * 1024;
/// Maximum Scratchpad notes allowed on creation (existing over-cap files load intact).
pub const MAX_SCRATCHPAD_NOTES: usize = 500;
/// Maximum Scratchpad note title length in Unicode scalar characters.
pub const MAX_NOTE_TITLE_CHARS: usize = 200;
/// Maximum Scratchpad note body length in UTF-8 bytes (`256 KiB`).
pub const MAX_NOTE_BODY_BYTES: usize = 256 * 1024;
/// Maximum folders allowed on creation (existing over-cap files load intact).
pub const MAX_FOLDERS: usize = 100;
/// Number of WCAG-AA theme palette slots available for folder color dots (`0..5`).
pub const FOLDER_COLOR_SLOTS: u8 = 5;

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
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FolderStore {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub next_seq: u64,
    pub folders: Vec<Folder>,
    #[serde(flatten)]
    pub extra_fields: serde_json::Map<String, serde_json::Value>,
}

impl Default for FolderStore {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            next_seq: 1,
            folders: Vec::new(),
            extra_fields: serde_json::Map::new(),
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
        if self.folders.len() >= MAX_FOLDERS {
            return Err(format!("You can create up to {MAX_FOLDERS} folders."));
        }
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err("Folder name cannot be empty.".into());
        }
        if trimmed.chars().count() > 64 {
            return Err("Folder name must be at most 64 characters.".into());
        }
        let lower = trimmed.to_lowercase();
        if self
            .folders
            .iter()
            .any(|f| f.name.trim().to_lowercase() == lower && f.scope.matches(scope))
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
        let Some(scope) = self.folders.iter().find(|f| f.id == id).map(|f| f.scope) else {
            return Err("Folder not found.".into());
        };
        let lower = trimmed.to_lowercase();
        if self
            .folders
            .iter()
            .any(|f| f.id != id && f.name.trim().to_lowercase() == lower && f.scope.matches(scope))
        {
            return Err(format!("A folder named \"{trimmed}\" already exists."));
        }
        let folder = self.folders.iter_mut().find(|f| f.id == id).expect("checked above");
        folder.name = trimmed.to_owned();
        Ok(())
    }

    pub fn set_folder_scope(&mut self, id: &str, new_scope: FolderScope) -> Result<(), String> {
        let Some((name_lower, name_display)) = self
            .folders
            .iter()
            .find(|f| f.id == id)
            .map(|f| (f.name.trim().to_lowercase(), f.name.trim().to_owned()))
        else {
            return Err("Folder not found.".into());
        };
        if self.folders.iter().any(|f| {
            f.id != id
                && f.name.trim().to_lowercase() == name_lower
                && f.scope.matches(new_scope)
        }) {
            return Err(format!(
                "Another folder named \"{name_display}\" already exists in that scope."
            ));
        }
        let folder = self.folders.iter_mut().find(|f| f.id == id).expect("checked above");
        folder.scope = new_scope;
        Ok(())
    }

    /// Restore a previously deleted folder (for 1-step Undo), validating name collisions.
    pub fn restore_folder(&mut self, mut folder: Folder) -> Result<String, String> {
        let trimmed = folder.name.trim().to_owned();
        if trimmed.is_empty() {
            return Err("Folder name cannot be empty.".into());
        }
        let lower = trimmed.to_lowercase();
        if self
            .folders
            .iter()
            .any(|f| f.name.trim().to_lowercase() == lower && f.scope.matches(folder.scope))
        {
            return Err(format!("A folder named \"{trimmed}\" already exists."));
        }
        folder.name = trimmed;
        folder.color_slot %= FOLDER_COLOR_SLOTS;
        if folder.id.trim().is_empty() || self.folders.iter().any(|f| f.id == folder.id) {
            let seq = self.next_seq.max(self.folders.len() as u64 + 1);
            self.next_seq = seq.saturating_add(1);
            folder.id = format!("folder-{seq}");
        }
        let id = folder.id.clone();
        self.folders.push(folder);
        Ok(id)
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

/// Strictly load folders from `path`: missing/empty -> `Ok(Default)`, corrupt/I/O error -> `Err`.
pub fn load_folders_from_strict(path: &Path) -> Result<FolderStore, String> {
    let raw = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(FolderStore::default()),
        Err(e) => return Err(format!("Could not read folders.json: {e}")),
    };
    if raw.trim().is_empty() {
        return Ok(FolderStore::default());
    }
    let mut store = if raw.trim_start().starts_with('[') {
        let folders: Vec<Folder> = serde_json::from_str(&raw)
            .map_err(|e| format!("folders.json is invalid JSON: {e}"))?;
        FolderStore {
            schema_version: CURRENT_SCHEMA_VERSION,
            next_seq: folders.len() as u64 + 1,
            folders,
            extra_fields: serde_json::Map::new(),
        }
    } else {
        serde_json::from_str::<FolderStore>(&raw)
            .map_err(|e| format!("folders.json is invalid JSON: {e}"))?
    };
    for f in &mut store.folders {
        f.color_slot %= FOLDER_COLOR_SLOTS;
    }
    store.next_seq = store.next_seq.max(store.folders.len() as u64 + 1);
    Ok(store)
}

pub fn load_folders_from(path: &Path) -> FolderStore {
    load_folders_from_strict(path).unwrap_or_default()
}

pub fn mutate_folders_locked<T>(
    mutate: impl FnOnce(&mut FolderStore) -> Result<T, String>,
) -> Result<(FolderStore, T), String> {
    let _lock = storage::DataWriteLock::acquire()?;
    let path = storage::data_dir().join(FOLDERS_FILENAME);
    let mut store = load_folders_from_strict(&path)?;
    let out = mutate(&mut store)?;
    save_folders_to(&path, &store).map_err(|e| format!("Could not save folders.json: {e}"))?;
    Ok((store, out))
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
    /// Content changes, including two edits within a single clock tick.
    #[serde(default)]
    pub revision: u64,
    pub title: String,
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder_id: Option<String>,
    pub pinned: bool,
    pub created_unix: u64,
    pub updated_unix: u64,
    /// Origin tag: `"voice"`, `"manual"`, `"meeting"`, or `"cli"`.
    pub source: String,
    /// Only part of the imported audio was transcribed. Keep this separate from the text.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub incomplete: bool,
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
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScratchpadStore {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub next_id: u64,
    pub notes: Vec<ScratchNote>,
    #[serde(flatten)]
    pub extra_fields: serde_json::Map<String, serde_json::Value>,
}

impl Default for ScratchpadStore {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            next_id: 1,
            notes: Vec::new(),
            extra_fields: serde_json::Map::new(),
        }
    }
}

impl ScratchNote {
    /// Human-readable display title (`"Untitled note"` when raw `title` is empty).
    pub fn display_title(&self) -> &str {
        let t = self.title.trim();
        if t.is_empty() {
            "Untitled note"
        } else {
            t
        }
    }
}

/// Sanitize a folder ID so the virtual `"__pinned__"` sentinel is never stored as a real folder.
pub fn sanitize_folder_id(folder_id: Option<String>) -> Option<String> {
    folder_id.and_then(|id| {
        let trimmed = id.trim();
        if trimmed.is_empty() || trimmed == PINNED_FOLDER_SENTINEL {
            None
        } else {
            Some(trimmed.to_owned())
        }
    })
}

/// Derive a clean fallback title from the first non-empty line of `body` (UTF-8 safe).
/// Returns `""` when both `title` and `body` are empty so empty notes auto-title once body text is typed.
pub fn derive_note_title(title: &str, body: &str) -> String {
    let t = title.trim();
    if !t.is_empty() && !(t.eq_ignore_ascii_case("Untitled note") && !body.trim().is_empty()) {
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
    String::new()
}

/// Returns `true` iff `title` is a user-authored custom title distinct from the auto-derived first line.
pub fn is_distinct_custom_title(title: &str, body: &str) -> bool {
    let trimmed = title.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("Untitled note") {
        return false;
    }
    trimmed != derive_note_title("", body)
}

fn trim_note_versions(versions: &mut Vec<NoteVersion>) {
    if versions.len() > MAX_NOTE_VERSIONS {
        let excess = versions.len() - MAX_NOTE_VERSIONS;
        versions.drain(0..excess);
    }
    let mut total_bytes: usize = versions.iter().map(|v| v.title.len() + v.body.len()).sum();
    while total_bytes > MAX_NOTE_VERSIONS_TOTAL_BYTES && !versions.is_empty() {
        let removed = versions.remove(0);
        total_bytes = total_bytes.saturating_sub(removed.title.len() + removed.body.len());
    }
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
    /// Create a new note with monotonic ID and validated caps (enforced on creation).
    pub fn try_create_note(
        &mut self,
        title: &str,
        body: &str,
        folder_id: Option<String>,
        source: &str,
        now_unix: u64,
    ) -> Result<&ScratchNote, String> {
        self.validate_new_note(title, body)?;
        Ok(self.create_note(title, body, folder_id, source, now_unix))
    }

    fn validate_new_note(&self, title: &str, body: &str) -> Result<(), String> {
        if self.notes.len() >= MAX_SCRATCHPAD_NOTES {
            return Err(format!(
                "You can keep up to {MAX_SCRATCHPAD_NOTES} Scratchpad notes. Delete an older note to add more."
            ));
        }
        if title.trim().chars().count() > MAX_NOTE_TITLE_CHARS {
            return Err(format!(
                "Note title must be at most {MAX_NOTE_TITLE_CHARS} characters."
            ));
        }
        if body.len() > MAX_NOTE_BODY_BYTES {
            return Err(format!(
                "Note body exceeds the {} KB limit.",
                MAX_NOTE_BODY_BYTES / 1024
            ));
        }
        Ok(())
    }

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
            revision: 0,
            title: derive_note_title(title, body),
            body: body.to_owned(),
            folder_id: sanitize_folder_id(folder_id),
            pinned: false,
            created_unix: now_unix,
            updated_unix: now_unix,
            source: if source.trim().is_empty() {
                "manual".to_owned()
            } else {
                source.trim().to_owned()
            },
            incomplete: false,
            versions: Vec::new(),
        };
        self.notes.push(note);
        self.notes.last().expect("just pushed")
    }

    /// Restore a previously deleted note (for 1-step Undo), bumping ID only on collision.
    pub fn restore_note(&mut self, mut note: ScratchNote) -> u64 {
        note.folder_id = sanitize_folder_id(note.folder_id);
        note.revision = note.revision.saturating_add(1);
        if note.id == 0 || self.notes.iter().any(|n| n.id == note.id) {
            let max_existing = self.notes.iter().map(|n| n.id).max().unwrap_or(0);
            let id = self.next_id.max(max_existing.saturating_add(1));
            self.next_id = id.saturating_add(1);
            note.id = id;
        } else {
            self.next_id = self.next_id.max(note.id.saturating_add(1));
        }
        trim_note_versions(&mut note.versions);
        let id = note.id;
        self.notes.push(note);
        id
    }

    pub fn get(&self, id: u64) -> Option<&ScratchNote> {
        self.notes.iter().find(|n| n.id == id)
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut ScratchNote> {
        self.notes.iter_mut().find(|n| n.id == id)
    }

    /// Apply an editor draft to the latest store under the caller's write lock.
    /// A different returned ID means another writer changed or deleted the source.
    /// Keep their version intact and give the draft its own identity. Errors leave
    /// the store untouched so the editor can retain and retry the entire draft.
    pub fn try_save_draft(
        &mut self,
        baseline: &ScratchNote,
        title: &str,
        body: &str,
        now_unix: u64,
    ) -> Result<u64, String> {
        let id = baseline.id;
        let mut matches = self.notes.iter().filter(|n| n.id == id);
        if let Some(current) = matches.next() {
            if matches.next().is_some() {
                return Err("Duplicate Scratchpad note IDs. Copy your draft before reloading.".into());
            }
            // Exact text also protects legacy files and edits outside Draftr.
            if current.created_unix == baseline.created_unix {
                if current.body == body && current.title == derive_note_title(title, body) {
                    return Ok(id);
                }
                if current.revision == baseline.revision
                    && current.title == baseline.title
                    && current.body == baseline.body
                {
                    self.try_update_note(id, title, body, None, Some(&baseline.body), now_unix)?;
                    return Ok(id);
                }
            }
        }

        // Validate before changing next_id. Even an empty replacement store
        // must not redirect late dictation or old checklist keys to this copy.
        self.validate_new_note(title, body)?;
        let highest = self.notes.iter().map(|n| n.id).max().unwrap_or(0).max(id);
        let fresh = highest.checked_add(1).ok_or("No free Scratchpad note ID.")?;
        self.next_id = self.next_id.max(fresh);
        self.create_note(title, body, None, "recovered", now_unix);
        let copy = self.notes.last_mut().expect("just created a recovery note");
        copy.incomplete = baseline.incomplete;
        Ok(copy.id)
    }

    /// Validated note update supporting session-baseline snapshotting and non-truncating cap guards
    /// (rejects net growth beyond `MAX_NOTE_BODY_BYTES`, while always allowing shrinking over-cap notes).
    pub fn try_update_note(
        &mut self,
        id: u64,
        new_title: &str,
        new_body: &str,
        snapshot_reason: Option<&str>,
        baseline_body: Option<&str>,
        now_unix: u64,
    ) -> Result<bool, String> {
        let Some(note) = self.notes.iter_mut().find(|n| n.id == id) else {
            return Ok(false);
        };
        let title_chars = new_title.trim().chars().count();
        if title_chars > MAX_NOTE_TITLE_CHARS && title_chars > note.title.chars().count() {
            return Err(format!(
                "Note title must be at most {MAX_NOTE_TITLE_CHARS} characters."
            ));
        }
        if new_body.len() > MAX_NOTE_BODY_BYTES && new_body.len() > note.body.len() {
            return Err(format!(
                "Note body exceeds the {} KB limit.",
                MAX_NOTE_BODY_BYTES / 1024
            ));
        }
        let resolved_title = derive_note_title(new_title, new_body);
        if note.title == resolved_title && note.body == new_body {
            return Ok(true);
        }
        let compare_body = baseline_body.unwrap_or(note.body.as_str());
        let should_snapshot = snapshot_reason.is_some() || is_major_edit(compare_body, new_body);
        if should_snapshot && (!compare_body.trim().is_empty() || !note.title.trim().is_empty()) {
            let reason = snapshot_reason.unwrap_or("major edit").to_owned();
            let prev_saved = note.updated_unix.max(note.created_unix);
            note.versions.push(NoteVersion {
                saved_unix: prev_saved,
                reason,
                title: note.title.clone(),
                body: compare_body.to_owned(),
            });
            trim_note_versions(&mut note.versions);
        }
        note.title = resolved_title;
        note.body = new_body.to_owned();
        note.revision = note.revision.saturating_add(1);
        note.updated_unix = now_unix;
        Ok(true)
    }

    /// Update a note's title/body, automatically capturing a [`NoteVersion`] snapshot
    /// whenever `snapshot_reason` is supplied (e.g. a Transform) or the body undergoes
    /// a major edit.
    #[cfg(test)]
    pub fn update_note(
        &mut self,
        id: u64,
        new_title: &str,
        new_body: &str,
        snapshot_reason: Option<&str>,
        now_unix: u64,
    ) -> bool {
        self.try_update_note(id, new_title, new_body, snapshot_reason, None, now_unix)
            .unwrap_or(false)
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
        trim_note_versions(&mut note.versions);
        note.title = target.title;
        note.body = target.body;
        note.revision = note.revision.saturating_add(1);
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
        note.folder_id = sanitize_folder_id(folder_id);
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
        let tokens = storage::query_tokens(query);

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
    out.push_str(note.display_title());
    out.push('\n');
    if let Some(folder) = folder_name.map(str::trim).filter(|s| !s.is_empty()) {
        out.push_str(&format!("\n_Folder: {folder}_\n"));
    }
    if note.incomplete {
        out.push_str("\n> ");
        out.push_str(crate::meeting::INCOMPLETE_WARNING);
        out.push('\n');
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

/// Strictly load scratchpad from `path`: missing/empty -> `Ok(Default)`, corrupt/I/O error -> `Err`.
/// Heals legacy poisoned `"__pinned__"` folder IDs into `folder_id = None, pinned = true`.
/// Never truncates over-cap stores on load.
pub fn load_scratchpad_from_strict(path: &Path) -> Result<ScratchpadStore, String> {
    let raw = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(ScratchpadStore::default()),
        Err(e) => return Err(format!("Could not read scratchpad.json: {e}")),
    };
    if raw.trim().is_empty() {
        return Ok(ScratchpadStore::default());
    }
    let mut store = if raw.trim_start().starts_with('[') {
        let notes: Vec<ScratchNote> = serde_json::from_str(&raw)
            .map_err(|e| format!("scratchpad.json is invalid JSON: {e}"))?;
        let next_id = notes.iter().map(|n| n.id).max().unwrap_or(0).saturating_add(1);
        ScratchpadStore {
            schema_version: CURRENT_SCHEMA_VERSION,
            next_id,
            notes,
            extra_fields: serde_json::Map::new(),
        }
    } else {
        serde_json::from_str::<ScratchpadStore>(&raw)
            .map_err(|e| format!("scratchpad.json is invalid JSON: {e}"))?
    };
    for note in &mut store.notes {
        if note.folder_id.as_deref() == Some(PINNED_FOLDER_SENTINEL) {
            note.folder_id = None;
            note.pinned = true;
        } else {
            note.folder_id = sanitize_folder_id(note.folder_id.take());
        }
    }
    let max_id = store.notes.iter().map(|n| n.id).max().unwrap_or(0);
    store.next_id = store.next_id.max(max_id.saturating_add(1));
    Ok(store)
}

pub fn load_scratchpad_from(path: &Path) -> ScratchpadStore {
    load_scratchpad_from_strict(path).unwrap_or_default()
}

pub fn mutate_scratchpad_locked<T>(
    mutate: impl FnOnce(&mut ScratchpadStore) -> Result<T, String>,
) -> Result<(ScratchpadStore, T), String> {
    let _lock = storage::DataWriteLock::acquire()?;
    let path = storage::data_dir().join(SCRATCHPAD_FILENAME);
    let mut store = load_scratchpad_from_strict(&path)?;
    let out = mutate(&mut store)?;
    save_scratchpad_to(&path, &store).map_err(|e| format!("Could not save scratchpad.json: {e}"))?;
    Ok((store, out))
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

        // Color slot wraps into 0..5 (7 % 5 == 2)
        assert_eq!(store.find(&f3).unwrap().color_slot, 2);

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
    fn file_import_incomplete_scratchpad_export_protects_text_after_edits() {
        let mut store = ScratchpadStore::default();
        let id = store.create_note("clip.wav", "Part one.", None, "file_import", 100).id;
        store.get_mut(id).unwrap().incomplete = true;
        assert!(store.update_note(id, "New title", "Part one with edits.", None, 200));
        let note = store.get(id).unwrap();
        assert!(note.incomplete);
        let md = export_markdown(note, Some("Work"));
        assert_eq!(md.matches(crate::meeting::INCOMPLETE_WARNING).count(), 1);
        assert_eq!(note.body, "Part one with edits.");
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
        assert!(!legacy.notes[0].incomplete);
        assert!(serde_json::to_value(&legacy.notes[0]).unwrap().get("incomplete").is_none());
        assert_eq!(extract_checklist_lines(&legacy.notes[0].body).len(), 1);

        // CRLF line endings preserved on toggle
        let crlf = "Header\r\n- [ ] first\r\n- [x] second\r\n";
        let (crlf_toggled, done) = toggle_checklist_line(crlf, 1).unwrap();
        assert!(done);
        assert_eq!(crlf_toggled, "Header\r\n- [x] first\r\n- [x] second\r\n");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn strict_loaders_fail_closed_on_corrupt_json_and_heal_pinned_sentinel() {
        let dir = std::env::temp_dir().join(format!("draftr-scratch-strict-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let folders_path = dir.join(FOLDERS_FILENAME);
        let scratch_path = dir.join(SCRATCHPAD_FILENAME);

        // Missing files return Ok(Default)
        assert!(load_folders_from_strict(&folders_path).unwrap().folders.is_empty());
        assert!(load_scratchpad_from_strict(&scratch_path).unwrap().notes.is_empty());

        // Corrupt files return Err without wiping
        std::fs::write(&folders_path, "{broken folders").unwrap();
        std::fs::write(&scratch_path, "{broken scratchpad").unwrap();
        assert!(load_folders_from_strict(&folders_path).is_err());
        assert!(load_scratchpad_from_strict(&scratch_path).is_err());

        // Poisoned "__pinned__" folder_id on disk heals into folder_id: None, pinned: true
        std::fs::write(
            &scratch_path,
            r#"{"schema_version":1,"next_id":2,"notes":[{"id":1,"title":"Poisoned","body":"hi","folder_id":"__pinned__","pinned":false}]}"#,
        )
        .unwrap();
        let healed = load_scratchpad_from_strict(&scratch_path).unwrap();
        assert_eq!(healed.notes.len(), 1);
        assert_eq!(healed.notes[0].folder_id, None);
        assert!(healed.notes[0].pinned);

        // create_note and move_to_folder strip "__pinned__" sentinel
        let mut store = ScratchpadStore::default();
        let id = store
            .create_note("Test", "Body", Some(PINNED_FOLDER_SENTINEL.into()), "manual", 10)
            .id;
        assert_eq!(store.get(id).unwrap().folder_id, None);
        assert!(store.move_to_folder(id, Some(PINNED_FOLDER_SENTINEL.into())));
        assert_eq!(store.get(id).unwrap().folder_id, None);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn folder_color_slots_5_unicode_duplicates_and_scope_checks() {
        assert_eq!(FOLDER_COLOR_SLOTS, 5);
        let mut store = FolderStore::default();
        let f_red = store.create_folder("Urgent", FolderScope::Scratchpad, 4).unwrap().id.clone();
        assert_eq!(store.find(&f_red).unwrap().color_slot, 4);

        let f_cafe = store.create_folder("Café", FolderScope::Scratchpad, 0).unwrap().id.clone();
        // Unicode case-insensitive duplicate rejected on create
        assert!(store.create_folder("CAFÉ", FolderScope::Scratchpad, 1).is_err());
        // Distinct non-overlapping scope allowed
        let f_meet = store.create_folder("CAFÉ", FolderScope::Meetings, 2).unwrap().id.clone();
        // Promoting Scratchpad "Café" to Shared conflicts with Meetings "CAFÉ"
        assert!(store.set_folder_scope(&f_cafe, FolderScope::Shared).is_err());
        // Renaming own casing succeeds
        assert!(store.rename_folder(&f_cafe, "café").is_ok());
        // Renaming to another overlapping folder's name rejected
        assert!(store.rename_folder(&f_cafe, "URGENT").is_err());
        let _ = f_meet;

        // Cap creation at MAX_FOLDERS (100) while preserving >100 loaded from disk
        for i in 0..MAX_FOLDERS {
            let _ = store.create_folder(&format!("Folder {i}"), FolderScope::Shared, 0);
        }
        assert_eq!(store.folders.len(), MAX_FOLDERS);
        assert!(store.create_folder("Overflow Folder", FolderScope::Shared, 0).is_err());
    }

    #[test]
    fn scratchpad_draft_byte_limit_is_atomic_and_retryable() {
        let mut store = ScratchpadStore::default();
        let original = store.create_note("A", "old", None, "manual", 1).clone();
        let before = store.clone();
        let at_limit = "é".repeat(MAX_NOTE_BODY_BYTES / 2);
        let over = format!("{at_limit}x");
        assert!(store.try_save_draft(&original, "A", &over, 1).is_err());
        assert_eq!(store, before);
        let id = store.try_save_draft(&original, "A", &at_limit, 1).unwrap();
        assert_eq!(id, original.id);
        let saved = store.get(id).unwrap();
        assert_eq!(saved.body, at_limit);
        assert_eq!(saved.versions[0].body, "old");
        assert_eq!(saved.revision, 1);
        let saved = store.clone();
        assert_eq!(store.try_save_draft(&original, "A", &at_limit, 1), Ok(id));
        assert_eq!(store, saved);
    }

    #[test]
    fn scratchpad_draft_preserves_concurrent_edits_after_two_reloads() {
        let mut store = ScratchpadStore::default();
        let id = store.create_note("A", "- [ ] call", None, "file_import", 10).id;
        store.get_mut(id).unwrap().incomplete = true;
        let original = store.get(id).unwrap().clone();
        let other = store.create_note("B", "other", None, "manual", 10).clone();
        // Simulate an external checklist editor with no revision or time update.
        store.get_mut(id).unwrap().body = "- [x] call".into();
        let external = store.get(id).unwrap().clone();
        let local = "- [ ] call\nMy notes";
        let copy_id = store.try_save_draft(&original, "A", local, 10).unwrap();
        assert_ne!(copy_id, id);
        let path = std::env::temp_dir().join(format!("draftr-draft-{}.json", std::process::id()));
        save_scratchpad_to(&path, &store).unwrap();
        for _ in 0..2 {
            store = load_scratchpad_from_strict(&path).unwrap();
            assert_eq!(store.notes.len(), 3);
            assert_eq!(store.get(id), Some(&external));
            assert_eq!(store.get(other.id), Some(&other));
            let copy = store.get(copy_id).unwrap();
            assert_eq!(copy.body, local);
            assert_eq!(copy.title, "A");
            assert!(copy.incomplete);
            assert_eq!(copy.source, "recovered");
        }
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn scratchpad_draft_checks_titles_deletion_and_capacity() {
        let mut store = ScratchpadStore::default();
        let original = store.create_note("A", "old", None, "manual", 1).clone();
        store.get_mut(original.id).unwrap().title = "outside".into();
        let recovered = store.try_save_draft(&original, "local", "old", 2).unwrap();
        assert_eq!(store.get(original.id).unwrap().title, "outside");
        assert_eq!(store.get(recovered).unwrap().title, "local");

        let mut replaced = ScratchpadStore::default();
        let retry = replaced.try_save_draft(&original, "A", "draft", 2).unwrap();
        assert!(retry > original.id);
        assert!(replaced.get(original.id).is_none());
        assert_eq!(replaced.get(retry).unwrap().body, "draft");
        while replaced.notes.len() < MAX_SCRATCHPAD_NOTES {
            replaced.create_note("Other", "", None, "manual", 3);
        }
        let before = replaced.clone();
        assert!(replaced.try_save_draft(&original, "A", "more", 3).is_err());
        assert_eq!(replaced, before);
    }

    #[test]
    fn scratchpad_draft_merges_metadata_and_detects_same_second_restore() {
        let mut store: ScratchpadStore = serde_json::from_str(
            r#"{"notes":[{"id":1,"title":"Plan","body":"draft"}]}"#,
        ).unwrap();
        let original = store.get(1).unwrap().clone();
        assert_eq!(original.revision, 0);
        store.toggle_pin(1);
        assert_eq!(store.try_save_draft(&original, "Plan", "local", 1), Ok(1));
        assert!(store.get(1).unwrap().pinned);
        let before = store.get(1).unwrap().clone();
        assert!(store.update_note(1, "Plan", "second", Some("edit"), 1));
        assert!(store.restore_version(1, 0, 1));
        let restored = store.get(1).unwrap();
        assert_eq!(restored.body, before.body);
        assert!(restored.revision > before.revision);
        assert_ne!(store.try_save_draft(&before, "Plan", "late", 1).unwrap(), 1);
    }

    #[test]
    fn scratchpad_bounds_version_byte_cap_and_untitled_auto_derivation() {
        let mut store = ScratchpadStore::default();
        // Creating an empty note keeps raw title empty so editor shows placeholder and auto-derives from body
        let id = store.try_create_note("", "", None, "manual", 100).unwrap().id;
        assert_eq!(store.get(id).unwrap().title, "");
        assert_eq!(store.get(id).unwrap().display_title(), "Untitled note");
        assert!(!is_distinct_custom_title("", "First line"));
        assert!(!is_distinct_custom_title("First line", "First line\nSecond"));
        assert!(!is_distinct_custom_title("Untitled note", "First line"));
        assert!(is_distinct_custom_title("My Custom Title", "First line"));

        // Typing into an untitled note auto-derives title from line 1
        assert!(store.try_update_note(id, "", "# Release Checklist\n- [ ] Test", None, None, 110).is_ok());
        assert_eq!(store.get(id).unwrap().title, "Release Checklist");

        // Session-baseline snapshotting avoids spamming snapshots on small edits vs baseline
        let id2 = store.try_create_note("Session", "Initial twenty chars!!", None, "manual", 100).unwrap().id;
        store.try_update_note(id2, "Session", "Initial twenty chars!! +5", None, Some("Initial twenty chars!!"), 101).unwrap();
        assert_eq!(store.get(id2).unwrap().versions.len(), 0, "small 3-char delta vs baseline should not snapshot");

        // Body byte cap enforced on net growth; cumulative version bytes bounded
        let huge = "a".repeat(MAX_NOTE_BODY_BYTES + 1);
        assert!(store.try_create_note("Huge", &huge, None, "manual", 200).is_err());

        let big_chunk = "x".repeat(100_000);
        let id3 = store.try_create_note("Big", &big_chunk, None, "manual", 200).unwrap().id;
        for step in 0..6u64 {
            let next = format!("{}{}", "y".repeat(90_000), step);
            store
                .try_update_note(id3, "Big", &next, Some("edit"), None, 201 + step)
                .unwrap();
        }
        let ver_bytes: usize = store
            .get(id3)
            .unwrap()
            .versions
            .iter()
            .map(|v| v.title.len() + v.body.len())
            .sum();
        assert!(
            ver_bytes <= MAX_NOTE_VERSIONS_TOTAL_BYTES,
            "cumulative version bytes {ver_bytes} exceeded {MAX_NOTE_VERSIONS_TOTAL_BYTES}"
        );

        // Existing over-cap file loads in full without truncating newest notes
        let dir = std::env::temp_dir().join(format!("draftr-scratch-overcap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(SCRATCHPAD_FILENAME);
        let mut big_store = ScratchpadStore::default();
        for i in 1..=(MAX_SCRATCHPAD_NOTES as u64 + 5) {
            big_store.notes.push(ScratchNote {
                id: i,
                title: format!("Note {i}"),
                body: "b".into(),
                ..Default::default()
            });
        }
        big_store.next_id = MAX_SCRATCHPAD_NOTES as u64 + 6;
        save_scratchpad_to(&path, &big_store).unwrap();
        let loaded = load_scratchpad_from_strict(&path).unwrap();
        assert_eq!(loaded.notes.len(), MAX_SCRATCHPAD_NOTES + 5);
        assert_eq!(loaded.notes.last().unwrap().id, MAX_SCRATCHPAD_NOTES as u64 + 5);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
