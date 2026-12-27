//! Shared pure-Rust headless automation core for Draftr (`Draftr.exe mcp` and `draftr-cli.exe`).
//!
//! Reads and writes `%APPDATA%\Draftr` directly so every tool works even when the Draftr GUI is
//! closed. Mutating operations are gated by `settings.mcp_allow_writes` (default `false`),
//! serialized across processes via the named Win32 mutex `Local\DraftrDataWriteLock` (3 s timeout),
//! persisted via atomic temp+rename writes, and announced to any running Draftr GUI window via
//! `RegisterWindowMessageW("DraftrDataChanged")`.
//!
//! Safety invariants:
//! - Read-only by default; write actions return an actionable error until opted in.
//! - Meeting task requests only stage a local proposal; only the GUI can apply it.
//! - Zero destructive delete-all, microphone capture, or screen capture tools.


#[path = "meeting_task_approval.rs"]
mod meeting_task_approval;
pub(crate) use meeting_task_approval::discard_removed_meeting_request;
pub(crate) use meeting_task_approval::{
    pending_meeting_task_proposal, resolve_meeting_task_proposal, MeetingTaskProposal,
};

use crate::cleanup;
use crate::dictionary::{self, DictSource};
use crate::insights::{
    self, measure_local_model_storage_in_dirs, FixesOverride, InsightsComputeOptions, MeetingStats,
};
use crate::meeting::{self, MeetingNote};
use crate::meeting_qa;
use crate::scratchpad::{self, FolderStore, ScratchpadStore};
use crate::snippets::{self, SnippetFormat};
use crate::storage::{self, HistoryEntry, LocalAiBackend, Settings};
use crate::tasks::{self, TaskPriority, TaskSource, TaskStore};
use crate::transforms::{self, TransformTier};
use crate::voice_profile;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// Shared cross-process write lock guarding all mutating writes to `%APPDATA%\Draftr`.
pub use crate::storage::DataWriteLock;
/// Registered Win32 window message name broadcast to running Draftr windows after any write.
pub const DATA_CHANGED_MESSAGE_NAME: &str = "DraftrDataChanged";

const DEFAULT_LIST_LIMIT: usize = 20;
const MAX_LIST_LIMIT: usize = 100;
const LOCAL_AI_AUTOMATION_TIMEOUT: Duration = Duration::from_secs(30);
const LOCAL_AI_MAX_TOKENS: u32 = 600;
const LOCAL_AI_TRANSFORM_MAX_TOKENS: u32 = 2048;
const MAX_TRANSFORM_INPUT_BYTES: usize = 64_000;
const MAX_MEETING_TRANSCRIPT_CHARS: usize = 256_000;

static PENDING_DEEPLINK: OnceLock<Mutex<Option<String>>> = OnceLock::new();

fn pending_deeplink_cell() -> &'static Mutex<Option<String>> {
    PENDING_DEEPLINK.get_or_init(|| Mutex::new(None))
}

/// Store a validated raw `draftr://` URI captured at process startup for the UI shell to consume.
pub fn set_pending_deeplink(uri: Option<String>) {
    *pending_deeplink_cell()
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = uri;
}

/// Take any pending startup `draftr://` URI once.
pub fn take_pending_deeplink() -> Option<String> {
    pending_deeplink_cell()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
}

/// Execution context controlling data directory, write policy, local AI access, and GUI reload
/// broadcasts.
#[derive(Clone, Debug)]
pub struct AutomationContext {
    pub data_dir: PathBuf,
    /// `Some(true)` explicitly enables writes (e.g. CLI `--allow-writes`); `Some(false)` forces
    /// read-only; `None` honors `settings.mcp_allow_writes` from `<data_dir>/settings.json`.
    pub allow_writes_override: Option<bool>,
    /// Allow calling Tier-1 local AI (`llama-server.exe` or local Ollama) when installed.
    pub allow_local_llm: bool,
    /// Broadcast `DraftrDataChanged` to running Draftr windows after mutating writes.
    pub notify_gui: bool,
    /// Origin label written to newly created Scratchpad notes (`"mcp"` or `"cli"`).
    pub caller_source: String,
}

impl AutomationContext {
    /// Default context for `Draftr.exe mcp` (honors `settings.mcp_allow_writes`).
    pub fn default_mcp() -> Self {
        Self {
            data_dir: storage::data_dir(),
            allow_writes_override: None,
            allow_local_llm: true,
            notify_gui: true,
            caller_source: "mcp".into(),
        }
    }

    /// Isolated headless context targeting a custom directory (deterministic offline mode, no GUI
    /// broadcasts).
    pub fn for_dir(data_dir: PathBuf, allow_writes_override: Option<bool>) -> Self {
        Self {
            data_dir,
            allow_writes_override,
            allow_local_llm: false,
            notify_gui: false,
            caller_source: "cli".into(),
        }
    }
}

/// Structured error classification separating protocol parameter validation from runtime errors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolError {
    UnknownTool(String),
    InvalidParams(String),
    Execution(String),
}

impl ToolError {
    pub fn message(&self) -> &str {
        match self {
            Self::UnknownTool(m) | Self::InvalidParams(m) | Self::Execution(m) => m,
        }
    }
}

impl std::fmt::Display for ToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

// ---------------------------------------------------------------------------
// Cross-process Win32 Write Lock & GUI Reload Notification
// ---------------------------------------------------------------------------

#[cfg(windows)]
fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Returns the registered Win32 message ID for `"DraftrDataChanged"` (`0` on non-Windows).
pub fn data_changed_window_message() -> u32 {
    #[cfg(windows)]
    {
        static MSG_ID: OnceLock<u32> = OnceLock::new();
        *MSG_ID.get_or_init(|| {
            let wide = to_wide_null(DATA_CHANGED_MESSAGE_NAME);
            unsafe { windows_sys::Win32::UI::WindowsAndMessaging::RegisterWindowMessageW(wide.as_ptr()) }
        })
    }
    #[cfg(not(windows))]
    {
        0
    }
}

/// Posts `DraftrDataChanged` (non-blocking `PostMessageW`) to any running top-level `Draftr`
/// window so the GUI refreshes its in-memory state after an external MCP/CLI write.
pub fn notify_draftr_data_changed() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

        let msg = data_changed_window_message();
        if msg == 0 {
            return;
        }
        crate::storage::for_each_verified_draftr_gui_window(|hwnd| {
            unsafe {
                let _ = PostMessageW(hwnd as HWND, msg, 0, 0);
            }
            true
        });
    }
}

// ---------------------------------------------------------------------------
// Headless Storage Helpers (Explicit `data_dir` Path Support)
// ---------------------------------------------------------------------------

fn ensure_dir(dir: &Path) -> Result<(), ToolError> {
    std::fs::create_dir_all(dir)
        .map_err(|e| ToolError::Execution(format!("Could not create Draftr data directory: {e}")))
}

fn load_settings_in(dir: &Path) -> Result<Settings, ToolError> {
    storage::load_settings_from_strict(&dir.join("settings.json")).map_err(ToolError::Execution)
}

fn save_settings_in(dir: &Path, settings: &Settings) -> Result<(), ToolError> {
    ensure_dir(dir)?;
    let bytes = serde_json::to_vec_pretty(settings)
        .map_err(|e| ToolError::Execution(format!("Failed to serialize settings: {e}")))?;
    storage::atomic_write(&dir.join("settings.json"), &bytes)
        .map_err(|e| ToolError::Execution(format!("Failed to save settings.json: {e}")))
}

fn load_history_in(dir: &Path) -> Result<Vec<HistoryEntry>, ToolError> {
    let _lock = DataWriteLock::acquire().map_err(ToolError::Execution)?;
    Ok(storage::load_history_from(dir))
}

fn load_meetings_in(dir: &Path) -> Result<Vec<MeetingNote>, ToolError> {
    meeting::load_meetings_from_strict(&dir.join("meetings.json")).map_err(ToolError::Execution)
}

#[cfg(test)]
fn save_meetings_in(dir: &Path, notes: &[MeetingNote]) -> Result<(), ToolError> {
    ensure_dir(dir)?;
    meeting::save_meetings_to(&dir.join("meetings.json"), notes)
        .map_err(|e| ToolError::Execution(format!("Failed to save meetings.json: {e}")))
}

fn load_folders_in(dir: &Path) -> Result<FolderStore, ToolError> {
    scratchpad::load_folders_from_strict(&dir.join("folders.json")).map_err(ToolError::Execution)
}

fn load_scratchpad_in(dir: &Path) -> Result<ScratchpadStore, ToolError> {
    scratchpad::load_scratchpad_from_strict(&dir.join("scratchpad.json"))
        .map_err(ToolError::Execution)
}

fn save_scratchpad_in(dir: &Path, store: &ScratchpadStore) -> Result<(), ToolError> {
    ensure_dir(dir)?;
    scratchpad::save_scratchpad_to(&dir.join("scratchpad.json"), store)
        .map_err(|e| ToolError::Execution(format!("Failed to save scratchpad.json: {e}")))
}

fn load_tasks_in(dir: &Path) -> Result<TaskStore, ToolError> {
    tasks::load_tasks_from_strict(&dir.join("tasks.json")).map_err(ToolError::Execution)
}

fn save_tasks_in(dir: &Path, store: &TaskStore) -> Result<(), ToolError> {
    ensure_dir(dir)?;
    tasks::save_tasks_to(&dir.join("tasks.json"), store)
        .map_err(|e| ToolError::Execution(format!("Failed to save tasks.json: {e}")))
}

fn load_dictionary_in(dir: &Path) -> Result<dictionary::DictionaryStore, ToolError> {
    dictionary::load_from_strict(&dir.join("dictionary.json")).map_err(ToolError::Execution)
}

fn save_dictionary_in(dir: &Path, store: &dictionary::DictionaryStore) -> Result<(), ToolError> {
    ensure_dir(dir)?;
    dictionary::save_to(&dir.join("dictionary.json"), store)
        .map_err(|e| ToolError::Execution(format!("Failed to save dictionary.json: {e}")))
}

fn load_transforms_in(dir: &Path) -> Result<transforms::TransformStore, ToolError> {
    transforms::load_transforms_from_strict(&dir.join("transforms.json"))
        .map_err(ToolError::Execution)
}

// Do not authorize a queued write against a permission that may have been
// revoked by the time its turn arrives. Hold the same lock through the edit.
fn authorized_write_lock(ctx: &AutomationContext) -> Result<DataWriteLock, ToolError> {
    let lock = DataWriteLock::acquire().map_err(ToolError::Execution)?;
    let allowed = match ctx.allow_writes_override {
        Some(v) => v,
        None => load_settings_in(&ctx.data_dir)?.mcp_allow_writes,
    };
    if allowed {
        Ok(lock)
    } else {
        Err(ToolError::Execution(
            "Writes are disabled (read-only mode). Enable \"Allow MCP/CLI writes\" in Draftr Settings -> Integrations, or pass --allow-writes in draftr-cli.".into(),
        ))
    }
}

fn maybe_notify_gui(ctx: &AutomationContext) {
    if ctx.notify_gui {
        notify_draftr_data_changed();
    }
}

fn try_local_ai_chat_with_limit(
    ctx: &AutomationContext,
    settings: &Settings,
    system: &str,
    user: &str,
    max_tokens: u32,
) -> Result<Option<String>, String> {
    // Protect the 8 GB GPU: when the Draftr GUI is already running, never spawn a duplicate
    // Built-in `llama-server.exe` from the separate `Draftr.exe mcp` process.
    let mut effective_settings = settings.clone();
    if ctx.caller_source == "mcp" && storage::is_gui_single_instance_running() {
        match effective_settings.local_ai_backend {
            LocalAiBackend::BuiltIn => {
                return Err(
                    "Built-in local AI is reserved for the running Draftr window to protect GPU VRAM — using instant offline mode.".into(),
                );
            }
            LocalAiBackend::Auto => {
                effective_settings.local_ai_backend = LocalAiBackend::Ollama;
            }
            LocalAiBackend::Ollama => {}
        }
    }
    let resolved = cleanup::resolve_local_endpoint_for_settings(&effective_settings, None);
    match resolved {
        cleanup::ResolvedLocalEndpoint::DeterministicFallback { reason } => Err(reason),
        #[allow(unreachable_patterns)]
        _ => {
            let raw = cleanup::run_resolved_local_chat(
                &resolved,
                system,
                user,
                LOCAL_AI_AUTOMATION_TIMEOUT,
                max_tokens,
                None,
                true,
                None,
                None,
            )?;
            let cleaned = raw.trim().to_owned();
            if cleaned.is_empty() {
                Err("the model returned an empty response".into())
            } else {
                Ok(Some(cleaned))
            }
        }
    }
}

fn try_local_ai_chat(
    ctx: &AutomationContext,
    settings: &Settings,
    system: &str,
    user: &str,
) -> Option<String> {
    try_local_ai_chat_with_limit(ctx, settings, system, user, LOCAL_AI_MAX_TOKENS)
        .ok()
        .flatten()
}

fn merge_automation_vocab(base_vocab: &str, entries: &[dictionary::DictionaryEntry]) -> String {
    let mut words = storage::vocab_words(base_vocab);
    let mut seen: std::collections::HashSet<String> =
        words.iter().map(|w| w.to_lowercase()).collect();
    for e in entries {
        let right = e.right.trim();
        if !right.is_empty() && seen.insert(right.to_lowercase()) {
            words.push(right.to_owned());
        }
    }
    words.join(", ")
}

// ---------------------------------------------------------------------------
// Compact MCP Tool Schema Catalog (< 1,000 tokens total across all 10 tools)
// ---------------------------------------------------------------------------

/// Returns the 10 compact MCP tool definitions (`name`, `description`, `inputSchema`).
pub fn mcp_tools_list() -> Vec<Value> {
    vec![
        json!({
            "name": "search_dictations",
            "description": "Search local Draftr dictation history.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {"type": "string"},
                    "app": {"type": "string"},
                    "days": {"type": "integer", "minimum": 1},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 100}
                }
            }
        }),
        json!({
            "name": "get_last_dictation",
            "description": "Get the most recent local dictation.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "raw": {"type": "boolean"}
                }
            }
        }),
        json!({
            "name": "list_meetings",
            "description": "List saved local meeting notes.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "folder": {"type": "string"},
                    "query": {"type": "string"},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 100}
                }
            }
        }),
        json!({
            "name": "get_meeting",
            "description": "Get meeting summary, action items, and optional transcript.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": {"type": "integer", "minimum": 0},
                    "include_transcript": {"type": "boolean"}
                },
                "required": ["id"]
            }
        }),
        json!({
            "name": "ask_meetings",
            "description": "Ask a question across meetings with [MM:SS] citations.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "question": {"type": "string"},
                    "id": {"type": "integer", "minimum": 0}
                },
                "required": ["question"]
            }
        }),
        json!({
            "name": "list_tasks",
            "description": "List unified tasks from manual, scratchpad, and meetings.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "status": {"type": "string", "enum": ["open", "done", "all"]},
                    "source": {"type": "string", "enum": ["all", "manual", "meeting", "meetings", "scratch", "scratchpad"]},
                    "query": {"type": "string"}
                }
            }
        }),
        json!({
            "name": "manage_task",
            "description": "Add a manual task, toggle a manual or Scratchpad task, or request set_done/set_open for a meeting task. Use batch with 2–20 distinct meeting task edits for one review. Meeting edits require explicit approval in Draftr each time. All actions require write access.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": {"type": "string", "enum": ["add", "toggle", "set_done", "set_open", "batch"]},
                    "changes": {
                        "description": "Required only for batch. Send only action and changes.",
                        "type": "array", "minItems": 2, "maxItems": 20,
                        "items": {
                            "type": "object", "additionalProperties": false,
                            "properties": {
                                "action": {"type":"string", "enum":["set_done","set_open"]},
                                "task_key": {"type":"string", "description":"Meeting task key from list_tasks or get_meeting"}
                            },
                            "required": ["task_key","action"]
                        }
                    },
                    "text": {"type": "string"},
                    "task_key": {"type": "string"},
                    "priority": {"type": "string", "enum": ["low", "normal", "high"]},
                    "due_date": {"type": "string"}
                },
                "required": ["action"]
            }
        }),
        json!({
            "name": "scratchpad",
            "description": "List, read, or add local Scratchpad notes (add is write-gated).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": {"type": "string", "enum": ["list", "get", "add"]},
                    "id": {"type": "integer", "minimum": 1},
                    "title": {"type": "string"},
                    "body": {"type": "string"},
                    "folder_id": {"type": "string"},
                    "query": {"type": "string"}
                },
                "required": ["action"]
            }
        }),
        json!({
            "name": "get_insights",
            "description": "Get local dictation Insights KPIs, streaks, and optional Voice Profile.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "days": {"type": "integer", "minimum": 1},
                    "include_profile": {"type": "boolean"}
                }
            }
        }),
        json!({
            "name": "manage_personalization",
            "description": "List/add dictionary or snippets, or list/run transforms (adds write-gated).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": [
                            "list_dict",
                            "add_dict",
                            "list_snippets",
                            "add_snippet",
                            "list_transforms",
                            "run_transform"
                        ]
                    },
                    "wrong": {"type": "string"},
                    "right": {"type": "string"},
                    "case_sensitive": {"type": "boolean"},
                    "trigger": {"type": "string"},
                    "expansion": {"type": "string"},
                    "category": {"type": "string"},
                    "format": {"type": "string", "enum": ["plain", "markdown"]},
                    "recipe_id": {"type": "string"},
                    "text": {"type": "string"}
                },
                "required": ["action"]
            }
        }),
    ]
}

/// Dispatch any of the 10 automation tools by name with a JSON object of arguments.
pub fn execute_tool(
    ctx: &AutomationContext,
    name: &str,
    args: &Value,
) -> Result<Value, ToolError> {
    if !args.is_object() && !args.is_null() {
        return Err(ToolError::InvalidParams(
            "Tool arguments must be a JSON object.".into(),
        ));
    }
    match name {
        "search_dictations" => tool_search_dictations(ctx, args),
        "get_last_dictation" => tool_get_last_dictation(ctx, args),
        "list_meetings" => tool_list_meetings(ctx, args),
        "get_meeting" => tool_get_meeting(ctx, args),
        "ask_meetings" => tool_ask_meetings(ctx, args),
        "list_tasks" => tool_list_tasks(ctx, args),
        "manage_task" => tool_manage_task(ctx, args),
        "scratchpad" => tool_scratchpad(ctx, args),
        "get_insights" => tool_get_insights(ctx, args),
        "manage_personalization" => tool_manage_personalization(ctx, args),
        other => Err(ToolError::UnknownTool(format!("Unknown tool: {other}"))),
    }
}

// ---------------------------------------------------------------------------
// Argument Parsing Helpers
// ---------------------------------------------------------------------------

fn opt_str<'a>(args: &'a Value, key: &str) -> Result<Option<&'a str>, ToolError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.as_str())),
        Some(_) => Err(ToolError::InvalidParams(format!(
            "Parameter '{key}' must be a string."
        ))),
    }
}

fn req_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, ToolError> {
    let val = opt_str(args, key)?.ok_or_else(|| {
        ToolError::InvalidParams(format!("Missing required string parameter '{key}'."))
    })?;
    if val.trim().is_empty() {
        return Err(ToolError::InvalidParams(format!(
            "Parameter '{key}' cannot be empty."
        )));
    }
    Ok(val)
}

fn opt_bool(args: &Value, key: &str, default: bool) -> Result<bool, ToolError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(ToolError::InvalidParams(format!(
            "Parameter '{key}' must be a boolean."
        ))),
    }
}

fn opt_u64(args: &Value, key: &str) -> Result<Option<u64>, ToolError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_u64()
            .ok_or_else(|| {
                ToolError::InvalidParams(format!("Parameter '{key}' must be a non-negative integer."))
            })
            .map(Some),
        Some(_) => Err(ToolError::InvalidParams(format!(
            "Parameter '{key}' must be an integer."
        ))),
    }
}

fn req_u64(args: &Value, key: &str) -> Result<u64, ToolError> {
    opt_u64(args, key)?.ok_or_else(|| {
        ToolError::InvalidParams(format!("Missing required integer parameter '{key}'."))
    })
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_owned();
    }
    let prefix: String = trimmed.chars().take(max_chars).collect();
    format!("{}...", prefix.trim_end())
}

fn resolve_folder_id(folders: &FolderStore, folder_query: &str) -> String {
    let q = folder_query.trim();
    let q_lower = q.to_lowercase();
    if let Some(f) = folders
        .folders
        .iter()
        .find(|f| f.id.eq_ignore_ascii_case(q) || f.name.trim().to_lowercase() == q_lower)
    {
        f.id.clone()
    } else {
        q.to_owned()
    }
}

fn resolve_folder_id_for_scope(
    folders: &FolderStore,
    folder_query: &str,
    scope: scratchpad::FolderScope,
) -> Result<String, ToolError> {
    let q = folder_query.trim();
    if q.is_empty() || q == scratchpad::PINNED_FOLDER_SENTINEL {
        return Err(ToolError::InvalidParams(format!(
            "Invalid folder_id '{q}'."
        )));
    }
    let q_lower = q.to_lowercase();
    if let Some(f) = folders
        .folders
        .iter()
        .find(|f| {
            f.scope.matches(scope)
                && (f.id.eq_ignore_ascii_case(q) || f.name.trim().to_lowercase() == q_lower)
        })
    {
        return Ok(f.id.clone());
    }
    if folders
        .folders
        .iter()
        .any(|f| f.id.eq_ignore_ascii_case(q) || f.name.trim().to_lowercase() == q_lower)
    {
        return Err(ToolError::InvalidParams(format!(
            "Folder '{q}' is not available in Scratchpad."
        )));
    }
    Err(ToolError::InvalidParams(format!(
        "Folder '{q}' not found."
    )))
}

// ---------------------------------------------------------------------------
// Tool 1: search_dictations
// ---------------------------------------------------------------------------

fn tool_search_dictations(ctx: &AutomationContext, args: &Value) -> Result<Value, ToolError> {
    let query = opt_str(args, "query")?.unwrap_or("").trim();
    let app_filter = opt_str(args, "app")?.map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty());
    let days = opt_u64(args, "days")?;
    if days == Some(0) {
        return Err(ToolError::InvalidParams(
            "Parameter 'days' must be at least 1.".into(),
        ));
    }
    let raw_limit = opt_u64(args, "limit")?;
    if raw_limit == Some(0) {
        return Err(ToolError::InvalidParams(
            "Parameter 'limit' must be at least 1.".into(),
        ));
    }
    let limit = raw_limit
        .map(|n| (n as usize).clamp(1, MAX_LIST_LIMIT))
        .unwrap_or(DEFAULT_LIST_LIMIT);

    let tokens = storage::query_tokens(query);

    let now_unix = storage::now_unix();
    let cutoff_unix = days.map(|d| now_unix.saturating_sub(d.saturating_mul(86_400)));

    let history = load_history_in(&ctx.data_dir)?;
    let mut matches: Vec<&HistoryEntry> = history
        .iter()
        .rev()
        .filter(|entry| {
            if entry.is_non_dictation() {
                return false;
            }
            if let Some(cutoff) = cutoff_unix {
                if entry.unix == 0 || entry.unix < cutoff {
                    return false;
                }
            }
            if let Some(ref app_q) = app_filter {
                if !entry.app_name.to_lowercase().contains(app_q) {
                    return false;
                }
            }
            if !tokens.is_empty() {
                let text_l = entry.text().to_lowercase();
                let raw_l = entry.raw.to_lowercase();
                if !tokens
                    .iter()
                    .all(|tok| text_l.contains(tok) || raw_l.contains(tok))
                {
                    return false;
                }
            }
            true
        })
        .collect();

    let total_matches = matches.len();
    matches.truncate(limit);

    let rows: Vec<Value> = matches
        .into_iter()
        .map(|e| {
            json!({
                "when": e.when,
                "unix": e.unix,
                "text": e.text(),
                "raw": e.raw,
                "app": e.app_name,
                "kind": if e.kind.is_empty() { "dictation" } else { e.kind.as_str() },
                "seconds": e.seconds,
                "outcome": e.outcome,
                "fixes": {
                    "fillers": e.fixes.fillers,
                    "corrections": e.fixes.corrections,
                    "dictionary": e.fixes.dictionary,
                    "snippets": e.fixes.snippets,
                    "total": e.fixes.total(),
                }
            })
        })
        .collect();

    Ok(json!({
        "total_matches": total_matches,
        "returned": rows.len(),
        "entries": rows,
    }))
}

// ---------------------------------------------------------------------------
// Tool 2: get_last_dictation
// ---------------------------------------------------------------------------

fn tool_get_last_dictation(ctx: &AutomationContext, args: &Value) -> Result<Value, ToolError> {
    let want_raw = opt_bool(args, "raw", false)?;
    let history = load_history_in(&ctx.data_dir)?;
    let Some(last) = history.iter().rev().find(|e| !e.is_non_dictation()) else {
        return Ok(json!({
            "found": false,
            "entry": Value::Null,
        }));
    };

    let primary_text = if want_raw {
        last.raw.as_str()
    } else {
        last.text()
    };

    Ok(json!({
        "found": true,
        "when": last.when,
        "unix": last.unix,
        "text": primary_text,
        "raw": last.raw,
        "cleaned": last.cleaned,
        "app": last.app_name,
        "kind": if last.kind.is_empty() { "dictation" } else { last.kind.as_str() },
        "seconds": last.seconds,
        "outcome": last.outcome,
        "fixes": {
            "fillers": last.fixes.fillers,
            "corrections": last.fixes.corrections,
            "dictionary": last.fixes.dictionary,
            "snippets": last.fixes.snippets,
            "total": last.fixes.total(),
        }
    }))
}

// ---------------------------------------------------------------------------
// Tool 3: list_meetings
// ---------------------------------------------------------------------------

fn tool_list_meetings(ctx: &AutomationContext, args: &Value) -> Result<Value, ToolError> {
    let folder_param = opt_str(args, "folder")?.map(str::trim).filter(|s| !s.is_empty());
    let query = opt_str(args, "query")?.unwrap_or("").trim();
    let raw_limit = opt_u64(args, "limit")?;
    if raw_limit == Some(0) {
        return Err(ToolError::InvalidParams(
            "Parameter 'limit' must be at least 1.".into(),
        ));
    }
    let limit = raw_limit
        .map(|n| (n as usize).clamp(1, MAX_LIST_LIMIT))
        .unwrap_or(DEFAULT_LIST_LIMIT);

    let folders = load_folders_in(&ctx.data_dir)?;
    let resolved_folder = folder_param.map(|f| resolve_folder_id(&folders, f));
    let tokens = storage::query_tokens(query);

    let meetings = load_meetings_in(&ctx.data_dir)?;
    let mut filtered: Vec<&MeetingNote> = meetings
        .iter()
        .filter(|m| {
            if let Some(ref fid) = resolved_folder {
                let matches_id = m
                    .folder_id
                    .as_deref()
                    .is_some_and(|mf| mf.eq_ignore_ascii_case(fid));
                if !matches_id {
                    return false;
                }
            }
            if !tokens.is_empty() {
                let title_l = m.title.to_lowercase();
                let summary_l = m.summary.to_lowercase();
                let transcript_l = m.transcript.to_lowercase();
                let notes_l = m.my_notes.to_lowercase();
                let items_l = m.action_items.join(" ").to_lowercase();
                let all_hit = tokens.iter().all(|tok| {
                    title_l.contains(tok)
                        || summary_l.contains(tok)
                        || transcript_l.contains(tok)
                        || notes_l.contains(tok)
                        || items_l.contains(tok)
                });
                if !all_hit {
                    return false;
                }
            }
            true
        })
        .collect();

    let total_matches = filtered.len();
    filtered.truncate(limit);

    let rows: Vec<Value> = filtered
        .into_iter()
        .map(|m| {
            let folder_name = m
                .folder_id
                .as_deref()
                .and_then(|fid| folders.find(fid))
                .map(|f| f.name.as_str());
            let open_actions = m
                .action_items
                .iter()
                .enumerate()
                .filter(|(idx, item)| !item.trim().is_empty() && !m.is_action_item_completed(*idx))
                .count();
            json!({
                "id": m.id,
                "ts": m.ts,
                "title": m.title,
                "duration_secs": m.duration_secs,
                "folder_id": m.folder_id,
                "folder_name": folder_name,
                "template_id": m.template_id,
                "incomplete": m.incomplete,
                "summary_snippet": truncate_chars(&m.summary, 220),
                "action_items_count": m.action_items.len(),
                "open_action_items_count": open_actions,
            })
        })
        .collect();

    Ok(json!({
        "total_matches": total_matches,
        "returned": rows.len(),
        "meetings": rows,
    }))
}

// ---------------------------------------------------------------------------
// Tool 4: get_meeting
// ---------------------------------------------------------------------------

fn tool_get_meeting(ctx: &AutomationContext, args: &Value) -> Result<Value, ToolError> {
    let id = req_u64(args, "id")?;
    let include_transcript = opt_bool(args, "include_transcript", false)?;

    let meetings = load_meetings_in(&ctx.data_dir)?;
    let folders = load_folders_in(&ctx.data_dir)?;
    let task_store = load_tasks_in(&ctx.data_dir)?;

    let note = meetings
        .iter()
        .find(|m| m.id == id)
        .ok_or_else(|| ToolError::Execution(format!("Meeting #{id} not found.")))?;

    let folder_name = note
        .folder_id
        .as_deref()
        .and_then(|fid| folders.find(fid))
        .map(|f| f.name.as_str());

    let action_items: Vec<Value> = note
        .action_items
        .iter()
        .enumerate()
        .filter(|(_, item)| !item.trim().is_empty())
        .map(|(idx, text)| {
            let done = note
                .completed_action_items
                .get(idx)
                .copied()
                .unwrap_or_else(|| task_store.is_meeting_item_done(note.id, idx));
            json!({
                "index": idx,
                "task_key": format!("meeting:{}:{idx}", note.id),
                "text": text,
                "done": done,
            })
        })
        .collect();

    let mut obj = json!({
        "id": note.id,
        "ts": note.ts,
        "title": note.title,
        "duration_secs": note.duration_secs,
        "folder_id": note.folder_id,
        "folder_name": folder_name,
        "template_id": note.template_id,
        "incomplete": note.incomplete,
        "summary": note.summary,
        "my_notes": note.my_notes,
        "action_items": action_items,
    });

    if include_transcript {
        let formatted_transcript = if !note.segments.is_empty() {
            meeting::coalesce_transcript_turns(&note.segments)
                .into_iter()
                .map(|turn| {
                    let ts = meeting_qa::format_timestamp(turn.start_ms / 1000);
                    let speaker = turn.display_label_with_names(&note.speaker_names);
                    format!("[{ts}] {speaker}: {}", turn.text)
                })
                .collect::<Vec<_>>()
                .join("\n")
        } else {
            note.transcript.clone()
        };
        let total_chars = formatted_transcript.chars().count();
        let (capped_transcript, was_truncated) = if total_chars > MAX_MEETING_TRANSCRIPT_CHARS {
            (
                formatted_transcript
                    .chars()
                    .take(MAX_MEETING_TRANSCRIPT_CHARS)
                    .collect::<String>(),
                true,
            )
        } else {
            (formatted_transcript, false)
        };
        if let Some(map) = obj.as_object_mut() {
            map.insert("transcript".into(), Value::String(capped_transcript));
            if was_truncated {
                map.insert("transcript_truncated".into(), Value::Bool(true));
                map.insert("total_transcript_chars".into(), json!(total_chars));
            }
        }
    }

    Ok(obj)
}

// ---------------------------------------------------------------------------
// Tool 5: ask_meetings
// ---------------------------------------------------------------------------

fn tool_ask_meetings(ctx: &AutomationContext, args: &Value) -> Result<Value, ToolError> {
    let question = req_str(args, "question")?.trim();
    let meeting_id = opt_u64(args, "id")?;

    let meetings = load_meetings_in(&ctx.data_dir)?;
    let scoped: Vec<MeetingNote> = if let Some(id) = meeting_id {
        let note = meetings
            .into_iter()
            .find(|m| m.id == id)
            .ok_or_else(|| ToolError::Execution(format!("Meeting #{id} not found.")))?;
        vec![note]
    } else {
        meetings
    };

    let passages = meeting_qa::retrieve_passages(&scoped, question, 6);
    let (answer, mode) = if passages.is_empty() {
        (
            meeting_qa::extractive_fallback_answer(question, &passages),
            "extractive",
        )
    } else if ctx.allow_local_llm {
        let settings = load_settings_in(&ctx.data_dir)?;
        let qa = meeting_qa::build_qa_prompt(question, &passages);
        if let Some(synth) = try_local_ai_chat(ctx, &settings, &qa.system, &qa.user) {
            (synth, "local_llm")
        } else {
            (
                meeting_qa::extractive_fallback_answer(question, &passages),
                "extractive",
            )
        }
    } else {
        (
            meeting_qa::extractive_fallback_answer(question, &passages),
            "extractive",
        )
    };

    let citations: Vec<Value> = meeting_qa::parse_timestamp_citations(&answer)
        .into_iter()
        .map(|c| {
            json!({
                "raw": c.raw,
                "seconds": c.seconds,
            })
        })
        .collect();

    let review_notice = meeting_qa::qa_review_notice(&passages).or_else(|| {
        if passages.is_empty() && scoped.len() == 1 {
            let note = &scoped[0];
            meeting_qa::review_notice_for_flags(
                note.incomplete,
                meeting_qa::note_has_unreviewed_remote_speakers(note),
            )
        } else {
            None
        }
    });

    let passage_rows: Vec<Value> = passages
        .iter()
        .map(|p| {
            json!({
                "meeting_id": p.meeting_id,
                "meeting_title": p.meeting_title,
                "timestamp": meeting_qa::format_timestamp(p.timestamp_secs),
                "timestamp_secs": p.timestamp_secs,
                "speaker": p.speaker,
                "score": p.score,
                "text": p.text,
                "incomplete": p.incomplete,
                "unreviewed_speakers": p.unreviewed_speakers,
            })
        })
        .collect();

    Ok(json!({
        "question": question,
        "scope_meeting_id": meeting_id,
        "mode": mode,
        "answer": answer,
        "review_notice": review_notice,
        "citations": citations,
        "passages": passage_rows,
    }))
}

// ---------------------------------------------------------------------------
// Tool 6: list_tasks
// ---------------------------------------------------------------------------

fn tool_list_tasks(ctx: &AutomationContext, args: &Value) -> Result<Value, ToolError> {
    let status = opt_str(args, "status")?.unwrap_or("open").trim().to_ascii_lowercase();
    let source = opt_str(args, "source")?.unwrap_or("all").trim().to_ascii_lowercase();
    let query = opt_str(args, "query")?.unwrap_or("").trim();

    if !matches!(status.as_str(), "open" | "done" | "all") {
        return Err(ToolError::InvalidParams(format!(
            "Invalid status '{status}' (expected open, done, or all)."
        )));
    }
    if !matches!(
        source.as_str(),
        "all" | "manual" | "meeting" | "meetings" | "scratch" | "scratchpad"
    ) {
        return Err(ToolError::InvalidParams(format!(
            "Invalid source '{source}' (expected all, manual, meeting, or scratch)."
        )));
    }

    let task_store = load_tasks_in(&ctx.data_dir)?;
    let scratch = load_scratchpad_in(&ctx.data_dir)?;
    let meetings = load_meetings_in(&ctx.data_dir)?;

    let all_tasks = tasks::aggregate_tasks(&task_store, &scratch.notes, &meetings);
    let open_count = tasks::count_open_tasks(&all_tasks);
    let total_count = all_tasks.len();

    let tokens = storage::query_tokens(query);

    let filtered: Vec<&tasks::UnifiedTask> = all_tasks
        .iter()
        .filter(|t| {
            let status_ok = match status.as_str() {
                "open" => !t.done,
                "done" => t.done,
                _ => true,
            };
            let source_ok = match source.as_str() {
                "manual" => matches!(t.source, TaskSource::Manual),
                "meeting" | "meetings" => matches!(t.source, TaskSource::Meeting { .. }),
                "scratch" | "scratchpad" => matches!(t.source, TaskSource::Scratchpad { .. }),
                _ => true,
            };
            if !status_ok || !source_ok {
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
        .collect();

    let rows: Vec<Value> = filtered
        .into_iter()
        .map(|t| {
            json!({
                "key": t.key,
                "text": t.text,
                "done": t.done,
                "priority": t.priority,
                "due_date": t.due_date,
                "source": t.source,
                "source_label": t.source_label,
                "created_unix": t.created_unix,
            })
        })
        .collect();

    Ok(json!({
        "open_count": open_count,
        "total_count": total_count,
        "returned": rows.len(),
        "tasks": rows,
    }))
}

// ---------------------------------------------------------------------------
// Tool 7: manage_task (Write-gated)
// ---------------------------------------------------------------------------

fn parse_priority(raw: Option<&str>) -> Result<TaskPriority, ToolError> {
    match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        None | Some("") | Some("normal") => Ok(TaskPriority::Normal),
        Some("low") => Ok(TaskPriority::Low),
        Some("high") => Ok(TaskPriority::High),
        Some(other) => Err(ToolError::InvalidParams(format!(
            "Invalid priority '{other}' (expected low, normal, or high)."
        ))),
    }
}

fn tool_manage_task(ctx: &AutomationContext, args: &Value) -> Result<Value, ToolError> {
    let action = req_str(args, "action")?.trim().to_ascii_lowercase();
    if action == "batch" {
        let _lock = authorized_write_lock(ctx)?;
        let changes = args.get("changes").filter(|_| args.as_object().is_some_and(|o| o.len() == 2))
            .ok_or_else(|| ToolError::InvalidParams("A batch requires only action and changes.".into()))?;
        return meeting_task_approval::propose_batch(ctx, changes);
    }
    if args.get("changes").is_some() {
        return Err(ToolError::InvalidParams("Use action batch for changes.".into()));
    }
    if !matches!(action.as_str(), "add" | "toggle" | "set_done" | "set_open") {
        return Err(ToolError::InvalidParams(format!(
            "Unsupported manage_task action '{action}' (expected add, toggle, set_done, set_open, or batch)."
        )));
    }
    let _lock = authorized_write_lock(ctx)?;

    let now_unix = storage::now_unix();

    match action.as_str() {
        "add" => {
            let text = req_str(args, "text")?;
            let priority = parse_priority(opt_str(args, "priority")?)?;
            let due_date = opt_str(args, "due_date")?.map(ToOwned::to_owned);

            let mut store = tasks::load_tasks_from_strict(&ctx.data_dir.join("tasks.json"))
                .map_err(ToolError::Execution)?;
            let added = store
                .add_task(text, priority, due_date, now_unix)
                .map_err(ToolError::InvalidParams)?
                .clone();
            save_tasks_in(&ctx.data_dir, &store)?;
            maybe_notify_gui(ctx);

            Ok(json!({
                "action": "add",
                "key": format!("manual:{}", added.id),
                "task": added,
            }))
        }
        "set_done" | "set_open" => {
            let task_key = req_str(args, "task_key")?.trim();
            meeting_task_approval::propose(ctx, task_key, action == "set_done")
        }
        "toggle" => {
            let task_key = req_str(args, "task_key")?.trim();
            let normalized_key = if task_key.bytes().all(|b| b.is_ascii_digit()) {
                format!("manual:{task_key}")
            } else {
                task_key.to_owned()
            };

            if normalized_key.starts_with("meeting:") {
                return Err(ToolError::InvalidParams(
                    "Meeting tasks require set_done or set_open and approval in Draftr.".into(),
                ));
            }
            let new_done = if normalized_key.starts_with("scratch:") {
                let mut scratch = load_scratchpad_in(&ctx.data_dir)?;
                let done = tasks::toggle_scratch_task(&normalized_key, &mut scratch, now_unix)
                    .map_err(ToolError::Execution)?;
                save_scratchpad_in(&ctx.data_dir, &scratch)?;
                done
            } else {
                let mut store = load_tasks_in(&ctx.data_dir)?;
                let done = tasks::toggle_task_by_key(
                    &normalized_key,
                    &mut store,
                    &mut ScratchpadStore::default(),
                    &mut [],
                    now_unix,
                )
                .ok_or_else(|| ToolError::Execution(format!(
                    "Task '{normalized_key}' not found. Use a current task key from list_tasks."
                )))?;
                save_tasks_in(&ctx.data_dir, &store)?;
                done
            };
            maybe_notify_gui(ctx);

            Ok(json!({
                "action": "toggle",
                "task_key": normalized_key,
                "done": new_done,
            }))
        }
        _ => unreachable!(),
    }
}

// ---------------------------------------------------------------------------
// Tool 8: scratchpad (Read: list|get, Write-gated: add)
// ---------------------------------------------------------------------------

fn tool_scratchpad(ctx: &AutomationContext, args: &Value) -> Result<Value, ToolError> {
    let action = req_str(args, "action")?.trim().to_ascii_lowercase();
    match action.as_str() {
        "list" => {
            let folder_param = opt_str(args, "folder_id")?
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let query = opt_str(args, "query")?.unwrap_or("").trim();

            let folders = load_folders_in(&ctx.data_dir)?;
            let resolved_folder = folder_param.map(|f| resolve_folder_id(&folders, f));
            let store = load_scratchpad_in(&ctx.data_dir)?;
            let notes = store.sorted_notes(resolved_folder.as_deref(), query);

            let rows: Vec<Value> = notes
                .into_iter()
                .map(|n| {
                    let folder_name = n
                        .folder_id
                        .as_deref()
                        .and_then(|fid| folders.find(fid))
                        .map(|f| f.name.as_str());
                    let checklist = scratchpad::extract_checklist_lines(&n.body);
                    json!({
                        "id": n.id,
                        "title": n.title,
                        "folder_id": n.folder_id,
                        "folder_name": folder_name,
                        "pinned": n.pinned,
                        "source": n.source,
                        "created_unix": n.created_unix,
                        "updated_unix": n.updated_unix,
                        "incomplete": n.incomplete,
                        "preview": truncate_chars(&n.body, 180),
                        "checklist_count": checklist.len(),
                    })
                })
                .collect();

            Ok(json!({
                "action": "list",
                "count": rows.len(),
                "notes": rows,
            }))
        }
        "get" => {
            let id = req_u64(args, "id")?;
            let store = load_scratchpad_in(&ctx.data_dir)?;
            let folders = load_folders_in(&ctx.data_dir)?;
            let note = store
                .get(id)
                .ok_or_else(|| ToolError::Execution(format!("Scratchpad note #{id} not found.")))?;
            let folder_name = note
                .folder_id
                .as_deref()
                .and_then(|fid| folders.find(fid))
                .map(|f| f.name.as_str());
            let checklist = scratchpad::extract_checklist_lines(&note.body);
            Ok(json!({
                "action": "get",
                "id": note.id,
                "title": note.title,
                "incomplete": note.incomplete,
                "body": note.body,
                "folder_id": note.folder_id,
                "folder_name": folder_name,
                "pinned": note.pinned,
                "source": note.source,
                "created_unix": note.created_unix,
                "updated_unix": note.updated_unix,
                "checklist": checklist,
            }))
        }
        "add" => {
            let _lock = authorized_write_lock(ctx)?;
            let title = opt_str(args, "title")?.unwrap_or("").trim();
            let body = opt_str(args, "body")?.unwrap_or("");
            if title.is_empty() && body.trim().is_empty() {
                return Err(ToolError::InvalidParams(
                    "Provide a non-empty 'title' or 'body' when adding a Scratchpad note.".into(),
                ));
            }
            let folder_param = opt_str(args, "folder_id")?
                .map(str::trim)
                .filter(|s| !s.is_empty());

            let folders = scratchpad::load_folders_from_strict(&ctx.data_dir.join("folders.json"))
                .map_err(ToolError::Execution)?;
            let folder_id = match folder_param {
                Some(f) => Some(resolve_folder_id_for_scope(
                    &folders,
                    f,
                    scratchpad::FolderScope::Scratchpad,
                )?),
                None => None,
            };
            let now_unix = storage::now_unix();

            let mut store =
                scratchpad::load_scratchpad_from_strict(&ctx.data_dir.join("scratchpad.json"))
                    .map_err(ToolError::Execution)?;
            let note = store
                .try_create_note(title, body, folder_id, &ctx.caller_source, now_unix)
                .map_err(ToolError::InvalidParams)?
                .clone();
            save_scratchpad_in(&ctx.data_dir, &store)?;
            maybe_notify_gui(ctx);

            Ok(json!({
                "action": "add",
                "id": note.id,
                "note": note,
            }))
        }
        other => Err(ToolError::InvalidParams(format!(
            "Unsupported scratchpad action '{other}' (expected list, get, or add)."
        ))),
    }
}

// ---------------------------------------------------------------------------
// Tool 9: get_insights
// ---------------------------------------------------------------------------

fn tool_get_insights(ctx: &AutomationContext, args: &Value) -> Result<Value, ToolError> {
    let days = opt_u64(args, "days")?;
    if days == Some(0) {
        return Err(ToolError::InvalidParams(
            "Parameter 'days' must be at least 1.".into(),
        ));
    }
    let include_profile = opt_bool(args, "include_profile", false)?;

    let (now_when, now_unix) = storage::now_stamp();
    let all_history = load_history_in(&ctx.data_dir)?;
    let window_days = days.map(|d| d.min(u64::from(u32::MAX)) as u32);

    let settings = load_settings_in(&ctx.data_dir)?;
    let meetings = load_meetings_in(&ctx.data_dir)?;
    let dict = load_dictionary_in(&ctx.data_dir)?;
    let total_dict_hits: u64 = dict.entries.iter().map(|e| u64::from(e.hits)).sum();
    let fixes_override = FixesOverride {
        per_entry: Vec::new(),
        total_dictionary_hits: total_dict_hits,
    };

    let is_live_data_dir = storage::normalized_paths_equal(&ctx.data_dir, &storage::data_dir());
    let local_root = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Draftr");
    let speech_dir = ctx.data_dir.join("models").join("speech");
    let llm_dir = if is_live_data_dir && !cfg!(target_os = "macos") {
        local_root.join("models").join("llm")
    } else {
        ctx.data_dir.join("models").join("llm")
    };
    let whisper_rt = ctx.data_dir.join("runtimes").join("whisper-cpp");
    let llama_rt = if is_live_data_dir && !cfg!(target_os = "macos") {
        local_root.join("runtimes").join("llama-cpp")
    } else {
        ctx.data_dir.join("runtimes").join("llama-cpp")
    };
    // Name the model that really loads, which can differ from a saved path that is gone.
    let loaded_model = Some(storage::effective_speech_model(&settings.speech_model))
        .filter(|file| is_live_data_dir && file.is_file())
        .unwrap_or_else(|| PathBuf::from(settings.speech_model.trim()));
    let active_speech_label = match settings.speech_engine {
        storage::SpeechChoice::WhisperCli => {
            let file = Path::new(&settings.whisper_model)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("");
            if file.is_empty() {
                "Whisper".into()
            } else {
                file.to_owned()
            }
        }
        storage::SpeechChoice::Transcribe => {
            let file = loaded_model
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("");
            if file.eq_ignore_ascii_case("parakeet-ultra-Q8_0.gguf") {
                "Parakeet Ultra 0.6B (Q8_0)".into()
            } else if file.eq_ignore_ascii_case("cohere-transcribe-2.0-nano-Q8_0.gguf") {
                "Cohere Transcribe 2.0 Nano (Q8_0)".into()
            } else if file.eq_ignore_ascii_case("Qwen3-ASR-1.7B-Q5_K_M.gguf") {
                "Qwen3-ASR 1.7B (Q5_K_M)".into()
            } else {
                "Parakeet Unified English 0.6B".into()
            }
        }
        storage::SpeechChoice::AppleSpeech => "Apple SpeechAnalyzer".into(),
        storage::SpeechChoice::Qwen3Asr => "Qwen3-ASR 0.6B".into(),
        storage::SpeechChoice::Auto => {
            if !settings.whisper_model.trim().is_empty()
                && Path::new(settings.whisper_model.trim()).is_file()
            {
                Path::new(settings.whisper_model.trim())
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("Whisper")
                    .to_owned()
            } else if cfg!(target_os = "macos") {
                "Apple SpeechAnalyzer".into()
            } else {
                let file = loaded_model
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("");
                if file.eq_ignore_ascii_case("parakeet-ultra-Q8_0.gguf") {
                    "Parakeet Ultra 0.6B (Q8_0)".into()
                } else if file.eq_ignore_ascii_case("cohere-transcribe-2.0-nano-Q8_0.gguf") {
                    "Cohere Transcribe 2.0 Nano (Q8_0)".into()
                } else if file.eq_ignore_ascii_case("Qwen3-ASR-1.7B-Q5_K_M.gguf") {
                    "Qwen3-ASR 1.7B (Q5_K_M)".into()
                } else {
                    "Parakeet Unified English 0.6B".into()
                }
            }
        }
    };
    let active_local_ai_label = match settings.local_ai_backend {
        LocalAiBackend::Ollama => {
            let m = settings.local_model.trim();
            (!m.is_empty()).then(|| m.to_owned())
        }
        LocalAiBackend::BuiltIn | LocalAiBackend::Auto => {
            let id = settings.local_ai_model_id.trim();
            (!id.is_empty()).then(|| id.to_owned())
        }
    };
    // Files outside the download folder: packaged with the app, or the person's own.
    let mut other_files = Vec::new();
    if is_live_data_dir {
        other_files.push(loaded_model.clone());
        other_files.extend(storage::packaged_models_dir().into_iter().flat_map(|dir| {
            [storage::PARAKEET_FILE, storage::COHERE_FILE].map(|name| dir.join(name))
        }));
        other_files.retain(|file| file.is_file() && !file.starts_with(&speech_dir));
        other_files.sort();
        other_files.dedup();
    }
    let mut speech_paths: Vec<&Path> = vec![speech_dir.as_path()];
    speech_paths.extend(other_files.iter().map(PathBuf::as_path));
    let mut model_storage = measure_local_model_storage_in_dirs(
        &speech_paths,
        &[llm_dir.as_path()],
        &[whisper_rt.as_path(), llama_rt.as_path()],
        active_speech_label,
        active_local_ai_label,
    );
    if is_live_data_dir {
        let transcribe_dir = storage::effective_transcribe_dir(&settings.transcribe_dir);
        let managed_transcribe_dir = storage::managed_transcribe_runtime_dir();
        let mut extra_rt = 0u64;
        for candidate in [&transcribe_dir, &managed_transcribe_dir] {
            if candidate == &whisper_rt || candidate == &llama_rt {
                continue;
            }
            if std::ptr::eq(candidate, &managed_transcribe_dir)
                && managed_transcribe_dir == transcribe_dir
            {
                continue;
            }
            if let Ok(entries) = std::fs::read_dir(candidate) {
                for entry in entries.flatten() {
                    let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
                    if name == "transcribe.dll"
                        || name == "contract.json"
                        || (name.starts_with("ggml") && name.ends_with(".dll"))
                    {
                        if let Ok(meta) = entry.metadata() {
                            if meta.is_file() {
                                extra_rt = extra_rt.saturating_add(meta.len());
                            }
                        }
                    }
                }
            }
        }
        if extra_rt > 0 {
            model_storage.runtime_bytes = model_storage.runtime_bytes.saturating_add(extra_rt);
            model_storage.total_bytes = model_storage
                .speech_bytes
                .saturating_add(model_storage.local_ai_bytes)
                .saturating_add(model_storage.runtime_bytes);
        }
    }

    let snap = insights::compute_insights_with_options(
        &all_history,
        MeetingStats::from_notes_now_in_window(&meetings, &now_when, now_unix, window_days),
        Some(&fixes_override),
        &now_when,
        now_unix,
        InsightsComputeOptions {
            category_filter: None,
            window_days,
            dictionary: &dict.entries,
            snippets: &settings.snippets,
            dismissed_vocab: &settings.vocab_dismissed,
            known_vocab: &settings.vocab,
            suggestions: &dict.suggestions,
            model_storage,
            include_vocabulary: true,
        },
    );

    let active_heatmap_days: Vec<Value> = snap
        .heatmap_16w
        .iter()
        .filter(|c| c.words > 0 || c.dictations > 0)
        .map(|c| {
            json!({
                "date": c.date,
                "words": c.words,
                "dictations": c.dictations,
                "level": c.level,
            })
        })
        .collect();

    let mut out = json!({
        "days_window": days,
        "total_words": snap.total_words,
        "total_dictations": snap.total_dictations,
        "avg_wpm": (snap.avg_wpm * 10.0).round() / 10.0,
        "speaking_minutes": (snap.speaking_minutes * 10.0).round() / 10.0,
        "time_saved_minutes": (snap.time_saved_minutes * 10.0).round() / 10.0,
        "wpm_tier": snap.wpm_tier.label(),
        "personal_wpm_percentile": snap.personal_wpm_percentile,
        "current_streak_days": snap.current_streak_days,
        "longest_streak_days": snap.longest_streak_days,
        "active_days_last_30": snap.active_days_last_30,
        "active_days_in_window": snap.active_days_in_window,
        "total_apps_used": snap.total_apps_used,
        "words_corrected": snap.words_corrected,
        "dictionary_fixes": snap.dictionary_fixes,
        "meeting_count": snap.meeting_count,
        "meeting_minutes": (snap.meeting_minutes * 10.0).round() / 10.0,
        "app_categories": snap.app_categories,
        "active_heatmap_days": active_heatmap_days,
        "avg_processing_secs": snap.deltas.avg_processing_secs,
        "clean_rate_pct": snap.deltas.clean_rate_pct,
        "enabled_snippets_count": snap.enabled_snippets_count,
        "model_storage": snap.model_storage,
        "daily_30d": snap.daily_30d,
        "deltas": snap.deltas,
        "vocabulary": snap.vocabulary,
    });

    if include_profile {
        let dict_pairs: Vec<(String, String, u32)> = dict
            .entries
            .iter()
            .map(|e| (e.wrong.clone(), e.right.clone(), e.hits))
            .collect();
        let profile =
            voice_profile::compute_voice_profile_at(&all_history, &dict_pairs, &now_when, now_unix);
        let cache =
            voice_profile::load_cache_from(&ctx.data_dir.join("voice-profile-cache.json"));
        let archetype_matches =
            cache.archetype_id.is_empty() || cache.archetype_id == profile.archetype.id();
        let cached_narrative = if all_history.is_empty() || cache.narrative.trim().is_empty() || !archetype_matches {
            Value::Null
        } else {
            Value::String(cache.narrative)
        };
        if let Some(map) = out.as_object_mut() {
            map.insert(
                "voice_profile".into(),
                json!({
                    "archetype": profile.archetype.label(),
                    "archetype_id": profile.archetype.id(),
                    "tagline": profile.archetype.tagline(),
                    "peak_label": profile.peak_label,
                    "peak_app": profile.peak_app,
                    "avg_words_per_dictation": (profile.avg_words_per_dictation * 10.0).round() / 10.0,
                    "catchphrases": profile.catchphrases,
                    "most_used_words": profile.most_used_words,
                    "most_corrected_words": profile.most_corrected_words,
                    "evidence": profile.evidence,
                    "milestone": profile.milestone,
                    "cached_narrative": cached_narrative,
                }),
            );
        }
    }

    Ok(out)
}

// ---------------------------------------------------------------------------
// Tool 10: manage_personalization
// ---------------------------------------------------------------------------

fn parse_snippet_format(raw: Option<&str>) -> Result<SnippetFormat, ToolError> {
    match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        None | Some("") | Some("plain") => Ok(SnippetFormat::Plain),
        Some("markdown") | Some("md") => Ok(SnippetFormat::Markdown),
        Some("rich_html") | Some("rich-html") | Some("html") => Ok(SnippetFormat::RichHtml),
        Some(other) => Err(ToolError::InvalidParams(format!(
            "Invalid snippet format '{other}' (expected plain or markdown)."
        ))),
    }
}

fn tool_manage_personalization(ctx: &AutomationContext, args: &Value) -> Result<Value, ToolError> {
    let action = req_str(args, "action")?.trim().to_ascii_lowercase();
    match action.as_str() {
        "list_dict" => {
            let store = load_dictionary_in(&ctx.data_dir)?;
            Ok(json!({
                "action": "list_dict",
                "count": store.entries.len(),
                "pending_suggestions_count": store.suggestions.len(),
                "entries": store.entries,
            }))
        }
        "add_dict" => {
            let _lock = authorized_write_lock(ctx)?;
            let wrong = opt_str(args, "wrong")?.unwrap_or("");
            let right = req_str(args, "right")?;
            let case_sensitive = opt_bool(args, "case_sensitive", false)?;

            let settings_path = ctx.data_dir.join("settings.json");
            let settings_existed = settings_path.exists();
            let mut store = dictionary::load_from_strict(&ctx.data_dir.join("dictionary.json"))
                .map_err(ToolError::Execution)?;
            let mut settings = storage::load_settings_from_strict(&settings_path)
                .map_err(ToolError::Execution)?;
            if !settings_existed {
                settings.pending_first_gui_launch = true;
            }
            if !store.migrated_vocab {
                dictionary::migrate_from_vocab_csv(&mut store, &settings.vocab);
            }
            if let Some(conflict) = snippets::snippet_conflict_for_dict_rule(
                wrong,
                right,
                case_sensitive,
                &settings.snippets,
            ) {
                return Err(ToolError::Execution(conflict));
            }
            let id = store
                .add_entry(wrong, right, case_sensitive, DictSource::Manual)
                .map_err(ToolError::InvalidParams)?;
            let entry = store.entries.iter().find(|e| e.id == id).cloned();
            save_dictionary_in(&ctx.data_dir, &store)?;
            settings.vocab = store.to_vocab_csv_clamped(crate::storage::MAX_VOCAB_BYTES);
            if !settings
                .checklist_completed
                .iter()
                .any(|item| item == "dict_or_snippet")
            {
                settings.checklist_completed.push("dict_or_snippet".into());
            }
            save_settings_in(&ctx.data_dir, &settings)?;
            maybe_notify_gui(ctx);

            Ok(json!({
                "action": "add_dict",
                "id": id,
                "entry": entry,
            }))
        }
        "list_snippets" => {
            let settings = load_settings_in(&ctx.data_dir)?;
            Ok(json!({
                "action": "list_snippets",
                "count": settings.snippets.len(),
                "snippets": settings.snippets,
            }))
        }
        "add_snippet" => {
            let _lock = authorized_write_lock(ctx)?;
            let trigger = req_str(args, "trigger")?;
            let expansion = req_str(args, "expansion")?;
            let category = opt_str(args, "category")?.unwrap_or("");
            let format = parse_snippet_format(opt_str(args, "format")?)?;

            let _ = snippets::validate_snippet(trigger, expansion)
                .map_err(ToolError::InvalidParams)?;
            let _ = snippets::validate_snippet_category(category)
                .map_err(ToolError::InvalidParams)?;

            let settings_path = ctx.data_dir.join("settings.json");
            let settings_existed = settings_path.exists();
            let mut settings = storage::load_settings_from_strict(&settings_path)
                .map_err(ToolError::Execution)?;
            if !settings_existed {
                settings.pending_first_gui_launch = true;
            }
            let dict = dictionary::load_from_strict(&ctx.data_dir.join("dictionary.json"))
                .map_err(ToolError::Execution)?;
            if let Some(conflict) =
                snippets::dict_conflict_for_snippet_trigger(trigger, &dict.entries)
            {
                return Err(ToolError::Execution(conflict));
            }
            snippets::add_snippet(
                &mut settings.snippets,
                trigger,
                expansion,
                category,
                format,
            )
            .map_err(ToolError::Execution)?;
            let snippet = settings.snippets.last().cloned();
            if !settings
                .checklist_completed
                .iter()
                .any(|item| item == "dict_or_snippet")
            {
                settings.checklist_completed.push("dict_or_snippet".into());
            }
            save_settings_in(&ctx.data_dir, &settings)?;
            maybe_notify_gui(ctx);

            Ok(json!({
                "action": "add_snippet",
                "snippet": snippet,
            }))
        }
        "list_transforms" => {
            let store = load_transforms_in(&ctx.data_dir)?;
            let rows: Vec<Value> = store
                .recipes
                .iter()
                .map(|r| {
                    json!({
                        "id": r.id,
                        "name": r.name,
                        "description": r.description,
                        "builtin": r.builtin,
                        "favorite": r.favorite,
                        "auto_apply_apps": r.auto_apply_apps,
                        "hotkey_slot": r.hotkey_slot,
                        "use_count": r.use_count,
                    })
                })
                .collect();
            Ok(json!({
                "action": "list_transforms",
                "count": rows.len(),
                "recipes": rows,
            }))
        }
        "run_transform" => {
            let recipe_ref = opt_str(args, "recipe_id")?
                .or(opt_str(args, "id")?)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    ToolError::InvalidParams(
                        "Missing required string parameter 'recipe_id'.".into(),
                    )
                })?;
            let text = req_str(args, "text")?;
            if text.len() > MAX_TRANSFORM_INPUT_BYTES {
                return Err(ToolError::InvalidParams(format!(
                    "Parameter 'text' exceeds the {MAX_TRANSFORM_INPUT_BYTES}-byte limit."
                )));
            }

            let store = load_transforms_in(&ctx.data_dir)?;
            let recipe = store
                .recipes
                .iter()
                .find(|r| {
                    r.id.eq_ignore_ascii_case(recipe_ref) || r.name.eq_ignore_ascii_case(recipe_ref)
                })
                .ok_or_else(|| {
                    ToolError::Execution(format!("Transform recipe '{recipe_ref}' not found."))
                })?;

            let settings = load_settings_in(&ctx.data_dir)?;
            let dict = load_dictionary_in(&ctx.data_dir)?;
            let effective_vocab = merge_automation_vocab(&settings.vocab, &dict.entries);
            let result = if ctx.allow_local_llm {
                let (mut sys, usr) = transforms::build_transform_prompt(recipe, text);
                if crate::formatting::um_must_stay(text, &settings.speech_language) {
                    sys.push_str(crate::formatting::KEEP_UM);
                }
                match try_local_ai_chat_with_limit(
                    ctx,
                    &settings,
                    &sys,
                    &usr,
                    LOCAL_AI_TRANSFORM_MAX_TOKENS,
                ) {
                    Ok(Some(output)) => transforms::TransformResult {
                        output,
                        tier: TransformTier::Tier1Llm,
                        note: None,
                    },
                    Ok(None) => transforms::run_tier0_fallback_in(recipe, text, &effective_vocab, &settings.speech_language),
                    Err(reason) => {
                        let mut fallback =
                            transforms::run_tier0_fallback_in(recipe, text, &effective_vocab, &settings.speech_language);
                        let outcome = if fallback.output == text {
                            "left text unchanged."
                        } else {
                            "fell back to basic formatting."
                        };
                        fallback.note = Some(format!("Local AI failed ({reason}) — {outcome}"));
                        fallback
                    }
                }
            } else {
                transforms::run_tier0_fallback_in(recipe, text, &effective_vocab, &settings.speech_language)
            };

            Ok(json!({
                "action": "run_transform",
                "recipe_id": recipe.id,
                "recipe_name": recipe.name,
                "output": result.output,
                "tier": result.tier,
                "note": result.note,
            }))
        }
        other => Err(ToolError::InvalidParams(format!(
            "Unsupported manage_personalization action '{other}' (expected list_dict, add_dict, list_snippets, add_snippet, list_transforms, or run_transform)."
        ))),
    }
}

// ---------------------------------------------------------------------------
// One-Click MCP Client Configuration JSON Generator
// ---------------------------------------------------------------------------

/// Normalize a client alias into one of the 4 canonical client keys:
/// `"claude-desktop"`, `"cursor"`, `"antigravity"`, or `"vscode"`.
pub fn normalize_mcp_client(client: &str) -> Option<&'static str> {
    match client.trim().to_ascii_lowercase().as_str() {
        "claude" | "claude-desktop" | "claudedesktop" => Some("claude-desktop"),
        "cursor" => Some("cursor"),
        "antigravity" | "agy" => Some("antigravity"),
        "vscode" | "vs-code" | "code" => Some("vscode"),
        _ => None,
    }
}

/// Generate ready-to-paste MCP client configuration JSON pointing at `exe_path` (`Draftr.exe mcp`)
/// for `claude-desktop`, `cursor`, `antigravity`, and `vscode`.
pub fn mcp_client_config_json(client: &str, exe_path: &Path) -> String {
    let exe_str = exe_path.to_string_lossy().into_owned();
    let canonical = normalize_mcp_client(client).unwrap_or("claude-desktop");
    let config = match canonical {
        "vscode" => json!({
            "servers": {
                "draftr": {
                    "type": "stdio",
                    "command": exe_str,
                    "args": ["mcp"]
                }
            }
        }),
        // claude-desktop, cursor, and antigravity all use the standard `mcpServers` map.
        _ => json!({
            "mcpServers": {
                "draftr": {
                    "command": exe_str,
                    "args": ["mcp"]
                }
            }
        }),
    };
    serde_json::to_string_pretty(&config).unwrap_or_else(|_| "{}".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meeting::{Speaker, TranscriptSegment};
    use crate::storage::FixCounts;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn temp_data_dir(tag: &str) -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "draftr-automation-{tag}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_jsonl(path: &Path, entries: &[HistoryEntry]) {
        let mut buf = Vec::new();
        for e in entries {
            serde_json::to_writer(&mut buf, e).unwrap();
            buf.push(b'\n');
        }
        std::fs::write(path, buf).unwrap();
    }

    #[test]
    fn mcp_tool_schemas_are_compact_and_cover_all_ten_tools() {
        let tools = mcp_tools_list();
        assert_eq!(tools.len(), 10);
        let names: Vec<&str> = tools
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            names,
            vec![
                "search_dictations",
                "get_last_dictation",
                "list_meetings",
                "get_meeting",
                "ask_meetings",
                "list_tasks",
                "manage_task",
                "scratchpad",
                "get_insights",
                "manage_personalization",
            ]
        );
        // Compact schema budget: < 1,000 tokens (~4 chars/token -> keep well under 4,000 chars).
        let serialized = serde_json::to_string(&tools).unwrap();
        assert!(
            serialized.len() < 3_800,
            "MCP tool schemas too large ({} bytes)",
            serialized.len()
        );
    }

    #[test]
    fn insights_does_not_return_an_orphaned_voice_narrative() {
        let dir = temp_data_dir("empty-history-profile");
        let ctx = AutomationContext::for_dir(dir.clone(), None);
        let path = dir.join(voice_profile::CACHE_FILENAME);
        let cache = voice_profile::VoiceProfileCache {
            narrative: "old private narrative".into(), ..Default::default()
        };
        voice_profile::save_cache_to(&path, &cache).unwrap();
        let insights = execute_tool(&ctx, "get_insights", &json!({"include_profile": true})).unwrap();
        assert!(insights["voice_profile"]["archetype"].is_string());
        assert!(insights["voice_profile"]["cached_narrative"].is_null());
        assert!(!insights.to_string().contains(&cache.narrative));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn concurrent_checklist_requests_consume_one_key_only_once() {
        let dir = temp_data_dir("scratch-race");
        let path = dir.join("scratchpad.json");
        std::fs::write(&path, r#"[{"id":1,"body":"- [ ] Alpha\n- [ ] Beta"}]"#).unwrap();
        let cli = AutomationContext::for_dir(dir.clone(), Some(true));
        let mut mcp = AutomationContext::for_dir(dir.clone(), None);
        mcp.caller_source = "mcp".into();
        let listed = execute_tool(&cli, "list_tasks", &json!({})).unwrap();
        let args = json!({"action":"toggle", "task_key":listed["tasks"][0]["key"]});
        let blocked = execute_tool(&mcp, "manage_task", &args).unwrap_err();
        assert!(matches!(blocked, ToolError::Execution(msg) if msg.contains("Writes are disabled")));
        std::fs::write(dir.join("settings.json"), br#"{"mcp_allow_writes":true}"#).unwrap();
        let barrier = std::sync::Barrier::new(2);
        let toggle = |ctx: &AutomationContext| {
            barrier.wait();
            execute_tool(ctx, "manage_task", &args)
        };
        let results = std::thread::scope(|s| {
            let other = s.spawn(|| toggle(&mcp));
            [toggle(&cli), other.join().unwrap()]
        });
        assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1, "{results:?}");
        assert!(results.iter().any(|r| matches!(r, Err(ToolError::Execution(msg)) if msg.contains("Refresh"))));
        let store = load_scratchpad_in(&dir).unwrap();
        assert_eq!(store.notes[0].body, "- [x] Alpha\n- [ ] Beta");
        assert_eq!(store.notes[0].revision, 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn queued_write_rechecks_revocation_and_long_running_client_stays_read_only() {
        let dir = temp_data_dir("queued-revocation");
        save_settings_in(&dir, &Settings { mcp_allow_writes: true, ..Settings::default() }).unwrap();
        let ctx = AutomationContext::for_dir(dir.clone(), None);
        let args = json!({"action":"add", "text":"Before revocation"});
        execute_tool(&ctx, "manage_task", &args).unwrap();
        let path = dir.join("tasks.json");
        let before = std::fs::read(&path).unwrap();

        let lock = DataWriteLock::acquire().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = std::thread::scope(|scope| {
            let client = &ctx;
            let queued = scope.spawn(move || {
                tx.send(()).unwrap();
                execute_tool(client, "manage_task", &json!({"action":"add", "text":"Queued"}))
            });
            rx.recv().unwrap();
            save_settings_in(&dir, &Settings::default()).unwrap();
            drop(lock);
            queued.join().unwrap()
        });
        for result in [worker, execute_tool(&ctx, "manage_task", &args)] {
            assert!(matches!(result, Err(ToolError::Execution(msg)) if msg.contains("Writes are disabled")));
        }
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn read_only_by_default_blocks_all_write_actions_and_allows_reads() {
        let dir = temp_data_dir("readonly");
        // Default settings.json has mcp_allow_writes = false.
        let ctx = AutomationContext::for_dir(dir.clone(), None);

        // Read operations succeed even on empty dir.
        assert!(execute_tool(&ctx, "search_dictations", &json!({})).is_ok());
        assert!(execute_tool(&ctx, "get_last_dictation", &json!({})).is_ok());
        assert!(execute_tool(&ctx, "list_meetings", &json!({})).is_ok());
        assert!(execute_tool(&ctx, "list_tasks", &json!({})).is_ok());
        assert!(execute_tool(&ctx, "scratchpad", &json!({"action": "list"})).is_ok());
        assert!(execute_tool(&ctx, "get_insights", &json!({})).is_ok());
        assert!(execute_tool(&ctx, "manage_personalization", &json!({"action": "list_dict"})).is_ok());
        assert!(execute_tool(&ctx, "manage_personalization", &json!({"action": "list_snippets"})).is_ok());
        assert!(execute_tool(&ctx, "manage_personalization", &json!({"action": "list_transforms"})).is_ok());
        assert!(execute_tool(
            &ctx,
            "manage_personalization",
            &json!({"action": "run_transform", "recipe_id": "make-concise", "text": "um basically ship it"})
        )
        .is_ok());

        // Write operations must be rejected cleanly with actionable guidance.
        for (tool, args) in [
            ("manage_task", json!({"action": "add", "text": "Ship release"})),
            ("manage_task", json!({"action": "toggle", "task_key": "manual:1"})),
            ("scratchpad", json!({"action": "add", "title": "Note", "body": "Body"})),
            ("manage_personalization", json!({"action": "add_dict", "wrong": "wispr", "right": "Wispr"})),
            ("manage_personalization", json!({"action": "add_snippet", "trigger": "sig", "expansion": "Best, Cam"})),
        ] {
            let err = execute_tool(&ctx, tool, &args).unwrap_err();
            assert!(
                matches!(err, ToolError::Execution(ref m) if m.contains("Writes are disabled")),
                "expected read-only error for {tool}/{args}, got {err:?}"
            );
        }

        // Enabling settings.mcp_allow_writes = true unlocks writes without override.
        let settings = Settings {
            mcp_allow_writes: true,
            ..Default::default()
        };
        save_settings_in(&dir, &settings).unwrap();
        let added = execute_tool(&ctx, "manage_task", &json!({"action": "add", "text": "Allowed task"}))
            .unwrap();
        assert_eq!(added["key"], "manual:1");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn headless_dictations_meetings_ask_tasks_scratchpad_insights_and_personalization_roundtrip() {
        let dir = temp_data_dir("full");
        save_settings_in(&dir, &Settings { mcp_allow_writes: true, ..Settings::default() }).unwrap();
        let now_unix = storage::now_unix();

        // Seed rotated history.1.jsonl + active history.jsonl
        write_jsonl(
            &dir.join("history.1.jsonl"),
            &[HistoryEntry {
                when: "2026-11-20 09:00".into(),
                unix: now_unix.saturating_sub(10 * 86_400),
                raw: "um deploy vulkan backend to cursor".into(),
                cleaned: "Deploy Vulkan backend to Cursor.".into(),
                seconds: 4.0,
                app_name: "Cursor".into(),
                fixes: FixCounts { fillers: 1, corrections: 0, dictionary: 1, snippets: 0 },
                ..Default::default()
            }],
        );
        write_jsonl(
            &dir.join("history.jsonl"),
            &[HistoryEntry {
                when: "2026-12-01 10:00".into(),
                unix: now_unix.saturating_sub(60),
                raw: "uh finalize ed25519 release checklist".into(),
                cleaned: "Finalize Ed25519 release checklist.".into(),
                seconds: 3.0,
                app_name: "Slack".into(),
                outcome: "paste confirmed".into(),
                fixes: FixCounts { fillers: 1, corrections: 1, dictionary: 0, snippets: 0 },
                ..Default::default()
            }],
        );

        // Seed folders + meetings
        let mut folders = FolderStore::default();
        let eng_id = folders
            .create_folder("Engineering", scratchpad::FolderScope::Shared, 1)
            .unwrap()
            .id
            .clone();
        scratchpad::save_folders_to(&dir.join("folders.json"), &folders).unwrap();

        let meeting_note = MeetingNote {
            id: 42,
            ts: "2026-12-01 09:30".into(),
            title: "GPU Architecture Sync".into(),
            incomplete: true,
            duration_secs: 600,
            folder_id: Some(eng_id.clone()),
            summary: "Agreed on 180s idle GPU unload and Friday release.".into(),
            action_items: vec!["Run Ed25519 signature checks".into()],
            segments: vec![
                TranscriptSegment {
                    speaker: Speaker::Microphone,
                    speaker_id: None,
                    start_ms: 125_000,
                    end_ms: 150_000,
                    text: "Unloading llama-server after 180 seconds frees 100 percent of VRAM.".into(),
                },
                TranscriptSegment {
                    speaker: Speaker::SystemAudio,
                    speaker_id: Some(1),
                    start_ms: 252_000,
                    end_ms: 270_000,
                    text: "We will run Ed25519 signature checks before shipping Friday.".into(),
                },
            ],
            ..Default::default()
        };
        save_meetings_in(&dir, &[meeting_note]).unwrap();

        let ctx = AutomationContext::for_dir(dir.clone(), Some(true));

        // 1. search_dictations reads both rotated + active JSONL and filters by app/days/query
        let all_search = execute_tool(&ctx, "search_dictations", &json!({})).unwrap();
        assert_eq!(all_search["total_matches"], 2);
        let cursor_hits = execute_tool(
            &ctx,
            "search_dictations",
            &json!({"query": "vulkan", "app": "cursor"}),
        )
        .unwrap();
        assert_eq!(cursor_hits["total_matches"], 1);
        let recent_hits = execute_tool(&ctx, "search_dictations", &json!({"days": 2})).unwrap();
        assert_eq!(recent_hits["total_matches"], 1);

        // 2. get_last_dictation respects `raw` flag
        let last_clean = execute_tool(&ctx, "get_last_dictation", &json!({"raw": false})).unwrap();
        assert_eq!(last_clean["text"], "Finalize Ed25519 release checklist.");
        let last_raw = execute_tool(&ctx, "get_last_dictation", &json!({"raw": true})).unwrap();
        assert_eq!(last_raw["text"], "uh finalize ed25519 release checklist");

        // 3. list_meetings filters by folder name or id + query
        let m_list = execute_tool(
            &ctx,
            "list_meetings",
            &json!({"folder": "Engineering", "query": "GPU"}),
        )
        .unwrap();
        assert_eq!(m_list["total_matches"], 1);
        assert_eq!(m_list["meetings"][0]["id"], 42);
        assert_eq!(m_list["meetings"][0]["folder_name"], "Engineering");

        // 4. get_meeting with and without transcript
        let m_short = execute_tool(&ctx, "get_meeting", &json!({"id": 42})).unwrap();
        assert_eq!(m_list["meetings"][0]["incomplete"], true);
        assert_eq!(m_short["incomplete"], true);
        assert!(m_short.get("transcript").is_none());
        assert_eq!(m_short["action_items"][0]["task_key"], "meeting:42:0");
        let m_full = execute_tool(
            &ctx,
            "get_meeting",
            &json!({"id": 42, "include_transcript": true}),
        )
        .unwrap();
        assert!(m_full["transcript"].as_str().unwrap().contains("[02:05] You:"));

        // 5. ask_meetings returns BM25 extractive fallback with [MM:SS] citations and review disclosure
        let qa = execute_tool(
            &ctx,
            "ask_meetings",
            &json!({"question": "How long until llama-server unloads VRAM?", "id": 42}),
        )
        .unwrap();
        assert_eq!(qa["mode"], "extractive");
        assert!(qa["answer"].as_str().unwrap().contains("[02:05]"));
        assert!(!qa["citations"].as_array().unwrap().is_empty());
        assert_eq!(qa["passages"][0]["incomplete"], true);
        assert_eq!(qa["passages"][0]["unreviewed_speakers"], true);
        let notice = qa["review_notice"].as_str().expect("review_notice present");
        assert!(notice.contains("incomplete transcript"));
        assert!(notice.contains("unreviewed remote speaker"));
        assert!(qa["answer"].as_str().unwrap().contains(notice));

        // 6 & 7 & 8. scratchpad add + list + get, tasks add + list + toggle across all 3 sources
        let added_note = execute_tool(
            &ctx,
            "scratchpad",
            &json!({
                "action": "add",
                "title": "Release Plan",
                "body": "- [ ] Verify CLI exit codes\n- [x] Build MCP server",
                "folder_id": "Engineering"
            }),
        )
        .unwrap();
        let note_id = added_note["id"].as_u64().unwrap();
        let got_note = execute_tool(&ctx, "scratchpad", &json!({"action": "get", "id": note_id})).unwrap();
        assert_eq!(got_note["folder_id"], eng_id);
        assert_eq!(got_note["checklist"].as_array().unwrap().len(), 2);

        let added_task = execute_tool(
            &ctx,
            "manage_task",
            &json!({"action": "add", "text": "Tag v1.5.0", "priority": "high"}),
        )
        .unwrap();
        let manual_key = added_task["key"].as_str().unwrap().to_owned();

        let open_tasks = execute_tool(&ctx, "list_tasks", &json!({"status": "open"})).unwrap();
        assert_eq!(open_tasks["open_count"], 3); // 1 manual + 1 scratchpad + 1 meeting

        let scratch_key = open_tasks["tasks"].as_array().unwrap().iter()
            .find(|row| row["text"] == "Verify CLI exit codes").unwrap()["key"].clone();
        // Manual and scratchpad toggle directly; meeting tasks require local approval.
        assert_eq!(
            execute_tool(&ctx, "manage_task", &json!({"action": "toggle", "task_key": manual_key}))
                .unwrap()["done"],
            true
        );
        assert_eq!(
            execute_tool(
                &ctx,
                "manage_task",
                &json!({"action": "toggle", "task_key": scratch_key})
            )
            .unwrap()["done"],
            true
        );
        let approval_args = json!({"action": "set_done", "task_key": "meeting:42:0"});
        let proposal_result = execute_tool(&ctx, "manage_task", &approval_args).unwrap();
        assert_eq!(proposal_result["status"], "pending_approval");
        assert_eq!(proposal_result["task_changed"], false);
        let pending = pending_meeting_task_proposal(&dir).unwrap().unwrap();
        let edit = pending.edits().next().unwrap();
        assert!(!edit.current_done);
        assert!(edit.desired_done);
        assert_eq!(
            execute_tool(&ctx, "list_tasks", &json!({"status": "open"})).unwrap()["open_count"],
            1
        );
        resolve_meeting_task_proposal(&dir, &pending, true).unwrap();
        assert!(resolve_meeting_task_proposal(&dir, &pending, true).is_err());

        let open_after = execute_tool(&ctx, "list_tasks", &json!({"status": "open"})).unwrap();
        assert_eq!(open_after["open_count"], 0);

        // 9. get_insights with include_profile
        let ins = execute_tool(&ctx, "get_insights", &json!({"include_profile": true})).unwrap();
        assert_eq!(ins["total_dictations"], 2);
        assert_eq!(ins["meeting_count"], 1);
        assert!(ins["voice_profile"]["archetype"].is_string());

        // 10. manage_personalization (dict, snippets, transforms)
        let dict_add = execute_tool(
            &ctx,
            "manage_personalization",
            &json!({"action": "add_dict", "wrong": "draftrr", "right": "Draftr"}),
        )
        .unwrap();
        assert_eq!(dict_add["id"], 1);
        let dict_list = execute_tool(&ctx, "manage_personalization", &json!({"action": "list_dict"})).unwrap();
        assert_eq!(dict_list["count"], 1);

        let snip_add = execute_tool(
            &ctx,
            "manage_personalization",
            &json!({"action": "add_snippet", "trigger": "my sig", "expansion": "Best, Cam", "format": "plain"}),
        )
        .unwrap();
        assert_eq!(snip_add["snippet"]["trigger"], "my sig");
        let snip_list =
            execute_tool(&ctx, "manage_personalization", &json!({"action": "list_snippets"})).unwrap();
        assert_eq!(snip_list["count"], 1);

        let t_list =
            execute_tool(&ctx, "manage_personalization", &json!({"action": "list_transforms"})).unwrap();
        assert_eq!(t_list["count"], 8);

        let t_run = execute_tool(
            &ctx,
            "manage_personalization",
            &json!({
                "action": "run_transform",
                "recipe_id": "make-concise",
                "text": "Um, we might ship this today if QA signs off."
            }),
        )
        .unwrap();
        assert_eq!(t_run["output"], "We might ship this today if QA signs off.");
        assert_eq!(t_run["tier"], "tier0_fallback");

        // Oversized input must be rejected cleanly.
        let huge = "a".repeat(MAX_TRANSFORM_INPUT_BYTES + 1);
        let too_big = execute_tool(
            &ctx,
            "manage_personalization",
            &json!({
                "action": "run_transform",
                "recipe_id": "make-concise",
                "text": huge
            }),
        )
        .unwrap_err();
        assert!(matches!(too_big, ToolError::InvalidParams(_)));

        // When allow_local_llm is enabled and the local model fails, surface an honest error note.
        let mut llm_settings = Settings::default();
        llm_settings.local_ai_backend = crate::storage::LocalAiBackend::Ollama;
        llm_settings.ollama_url = "http://127.0.0.1:1".into();
        llm_settings.local_model = "qwen2.5:7b".into();
        save_settings_in(&dir, &llm_settings).unwrap();
        let llm_ctx = AutomationContext {
            allow_local_llm: true,
            ..ctx.clone()
        };
        let failed_llm = execute_tool(
            &llm_ctx,
            "manage_personalization",
            &json!({
                "action": "run_transform",
                "recipe_id": "make-concise",
                "text": "Um, ship it today."
            }),
        )
        .unwrap();
        assert_eq!(failed_llm["tier"], "tier0_fallback");
        assert!(failed_llm["note"]
            .as_str()
            .is_some_and(|n| n.contains("Local AI failed") && n.contains("fell back to basic formatting")));

        let unchanged_llm = execute_tool(
            &llm_ctx,
            "manage_personalization",
            &json!({
                "action": "run_transform",
                "recipe_id": "fix-grammar",
                "text": "Keep this text identical."
            }),
        )
        .unwrap();
        assert_eq!(unchanged_llm["output"], "Keep this text identical.");
        assert!(unchanged_llm["note"]
            .as_str()
            .is_some_and(|n| n.contains("Local AI failed") && n.contains("left text unchanged.")));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mcp_client_config_generator_produces_valid_json_for_all_clients() {
        let exe = Path::new(r"C:\Program Files\Draftr\Draftr.exe");
        for client in ["claude-desktop", "claude", "cursor", "antigravity"] {
            let raw = mcp_client_config_json(client, exe);
            let parsed: Value = serde_json::from_str(&raw).expect("valid JSON");
            assert_eq!(
                parsed["mcpServers"]["draftr"]["command"],
                r"C:\Program Files\Draftr\Draftr.exe"
            );
            assert_eq!(parsed["mcpServers"]["draftr"]["args"], json!(["mcp"]));
        }

        let vscode_raw = mcp_client_config_json("vscode", exe);
        let vscode: Value = serde_json::from_str(&vscode_raw).expect("valid JSON");
        assert_eq!(vscode["servers"]["draftr"]["type"], "stdio");
        assert_eq!(
            vscode["servers"]["draftr"]["command"],
            r"C:\Program Files\Draftr\Draftr.exe"
        );
        assert_eq!(vscode["servers"]["draftr"]["args"], json!(["mcp"]));
    }

    #[test]
    fn add_snippet_enforces_cap() {
        let dir = temp_data_dir("snippet-cap");
        let seeded = Settings {
            snippets: (0..snippets::MAX_SNIPPETS)
                .map(|i| snippets::validate_snippet(&format!("trig{i}"), "body").unwrap())
                .collect(),
            ..Default::default()
        };
        save_settings_in(&dir, &seeded).unwrap();

        let ctx = AutomationContext::for_dir(dir.clone(), Some(true));
        let err = execute_tool(
            &ctx,
            "manage_personalization",
            &json!({"action": "add_snippet", "trigger": "overflow", "expansion": "too many"}),
        )
        .unwrap_err();
        assert!(
            matches!(err, ToolError::Execution(ref m) if m.contains("up to 200 snippets")),
            "expected MAX_SNIPPETS cap error, got {err:?}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn data_write_lock_acquires_and_releases_cleanly() {
        let lock = DataWriteLock::acquire().expect("first lock acquire");
        drop(lock);
        let lock2 = DataWriteLock::acquire().expect("second lock acquire after drop");
        drop(lock2);
    }

    #[test]
    fn get_insights_days_window_uses_windowed_meetings_deltas_and_intact_streak() {
        let dir = temp_data_dir("insights-window-parity");
        let (now_when, now_unix) = storage::now_stamp();
        let today_days = now_unix / 86_400;
        let fmt_day = |offset_days: u64| -> (String, u64) {
            let ux = now_unix.saturating_sub(offset_days * 86_400);
            let st_date = insights::entry_local_date(&HistoryEntry {
                when: String::new(),
                unix: ux,
                ..Default::default()
            })
            .unwrap_or_else(|| now_when.split(' ').next().unwrap().to_owned());
            (format!("{st_date} 10:00"), ux)
        };

        let mut entries = Vec::new();
        // 10 consecutive days so streak == 10, spanning 7d and prior 7d for valid delta
        for d in 0..10u64 {
            let (when, ux) = fmt_day(d);
            entries.push(HistoryEntry {
                when,
                unix: ux,
                raw: "one two three".into(),
                cleaned: "One two three.".into(),
                seconds: 2.0,
                app_name: "Cursor".into(),
                ..Default::default()
            });
        }
        let history_path = dir.join("history.1.jsonl");
        let mut raw_hist = String::new();
        for e in &entries {
            raw_hist.push_str(&serde_json::to_string(e).unwrap());
            raw_hist.push('\n');
        }
        std::fs::write(&history_path, raw_hist).unwrap();

        let (m_recent_when, _) = fmt_day(1);
        let (m_old_when, _) = fmt_day(12);
        let meetings = vec![
            MeetingNote {
                id: 1,
                ts: m_recent_when,
                duration_secs: 600,
                ..Default::default()
            },
            MeetingNote {
                id: 2,
                ts: m_old_when,
                duration_secs: 1800,
                ..Default::default()
            },
        ];
        std::fs::write(dir.join("meetings.json"), serde_json::to_vec(&meetings).unwrap()).unwrap();

        let ctx = AutomationContext::for_dir(dir.clone(), Some(false));
        let ins = execute_tool(&ctx, "get_insights", &json!({"days": 7})).unwrap();
        assert_eq!(ins["meeting_count"], 1, "expected only 7d meeting count");
        assert_eq!(ins["deltas"]["window_days"], 7);
        assert!(ins["deltas"]["words_pct"].is_number(), "expected prior-7d delta");
        assert!(
            ins["current_streak_days"].as_u64().unwrap_or(0) >= 9,
            "expected full streak preserved across 7d window, got {}",
            ins["current_streak_days"]
        );
        let _ = today_days;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn manage_personalization_corrupt_json_fails_closed_without_wipe() {
        let dir = temp_data_dir("corrupt-fail-closed");
        let ctx = AutomationContext::for_dir(dir.clone(), Some(true));

        // 1. Corrupt settings.json fails add_snippet without wiping or quarantining.
        let settings_path = dir.join("settings.json");
        std::fs::write(&settings_path, "{broken settings").unwrap();
        let err = execute_tool(
            &ctx,
            "manage_personalization",
            &json!({"action": "add_snippet", "trigger": "sig", "expansion": "Best, Cam"}),
        )
        .unwrap_err();
        assert!(
            matches!(err, ToolError::Execution(_)),
            "expected Execution error on corrupt settings.json, got {err:?}"
        );
        assert_eq!(
            std::fs::read_to_string(&settings_path).unwrap(),
            "{broken settings"
        );

        // 2. Corrupt settings.json with valid dictionary.json fails add_dict without mutating either file.
        let mut dict_store = dictionary::DictionaryStore::default();
        dict_store
            .add_entry("teh", "the", false, DictSource::Manual)
            .unwrap();
        save_dictionary_in(&dir, &dict_store).unwrap();
        let err_dict_settings = execute_tool(
            &ctx,
            "manage_personalization",
            &json!({"action": "add_dict", "wrong": "wisper", "right": "Whisper"}),
        )
        .unwrap_err();
        assert!(
            matches!(err_dict_settings, ToolError::Execution(_)),
            "expected Execution error on corrupt settings.json in add_dict, got {err_dict_settings:?}"
        );
        assert_eq!(
            std::fs::read_to_string(&settings_path).unwrap(),
            "{broken settings"
        );
        let intact_dict = dictionary::load_from_strict(&dir.join("dictionary.json")).unwrap();
        assert_eq!(intact_dict.entries.len(), 1);
        assert_eq!(intact_dict.entries[0].right, "the");

        // 3. Corrupt dictionary.json with valid settings.json fails add_dict without wiping or quarantining.
        let mut valid_settings = Settings::default();
        valid_settings.snippets.push(
            snippets::validate_snippet("keep", "Keep this snippet").unwrap(),
        );
        save_settings_in(&dir, &valid_settings).unwrap();
        let dict_path = dir.join("dictionary.json");
        std::fs::write(&dict_path, "{broken dictionary").unwrap();
        let err_dict = execute_tool(
            &ctx,
            "manage_personalization",
            &json!({"action": "add_dict", "wrong": "wisper", "right": "Whisper"}),
        )
        .unwrap_err();
        assert!(
            matches!(err_dict, ToolError::Execution(_)),
            "expected Execution error on corrupt dictionary.json, got {err_dict:?}"
        );
        assert_eq!(
            std::fs::read_to_string(&dict_path).unwrap(),
            "{broken dictionary"
        );
        let reloaded_settings = storage::load_settings_from_strict(&settings_path).unwrap();
        assert_eq!(reloaded_settings.snippets.len(), 1);
        assert_eq!(reloaded_settings.snippets[0].trigger, "keep");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn manage_personalization_add_dict_and_add_snippet_mark_checklist_dict_or_snippet() {
        let dir_dict = temp_data_dir("checklist-dict");
        let ctx_dict = AutomationContext::for_dir(dir_dict.clone(), Some(true));
        execute_tool(
            &ctx_dict,
            "manage_personalization",
            &json!({"action": "add_dict", "wrong": "draftrr", "right": "Draftr"}),
        )
        .unwrap();
        execute_tool(
            &ctx_dict,
            "manage_personalization",
            &json!({"action": "add_dict", "wrong": "githb", "right": "GitHub"}),
        )
        .unwrap();
        let s_dict = storage::load_settings_from_strict(&dir_dict.join("settings.json")).unwrap();
        assert_eq!(
            s_dict
                .checklist_completed
                .iter()
                .filter(|k| k.as_str() == "dict_or_snippet")
                .count(),
            1
        );

        let dir_snip = temp_data_dir("checklist-snip");
        let ctx_snip = AutomationContext::for_dir(dir_snip.clone(), Some(true));
        // Invalid snippet category with control char or > 64 chars must be rejected.
        let bad_cat = execute_tool(
            &ctx_snip,
            "manage_personalization",
            &json!({
                "action": "add_snippet",
                "trigger": "badcat",
                "expansion": "body",
                "category": "Bad\nCat"
            }),
        )
        .unwrap_err();
        assert!(matches!(bad_cat, ToolError::InvalidParams(_)));

        execute_tool(
            &ctx_snip,
            "manage_personalization",
            &json!({
                "action": "add_snippet",
                "trigger": "my sig",
                "expansion": "Best, Cam",
                "category": "  Email  ",
                "format": "rich_html"
            }),
        )
        .unwrap();
        let s_snip = storage::load_settings_from_strict(&dir_snip.join("settings.json")).unwrap();
        assert_eq!(
            s_snip
                .checklist_completed
                .iter()
                .filter(|k| k.as_str() == "dict_or_snippet")
                .count(),
            1
        );
        assert_eq!(s_snip.snippets.len(), 1);
        assert_eq!(s_snip.snippets[0].category, "Email");
        assert_eq!(s_snip.snippets[0].format, SnippetFormat::RichHtml);

        let _ = std::fs::remove_dir_all(&dir_dict);
        let _ = std::fs::remove_dir_all(&dir_snip);
    }

    #[test]
    fn outside_tools_cannot_add_words_and_snippets_that_break_each_other() {
        let dir = temp_data_dir("word-snippet-clash");
        let ctx = AutomationContext::for_dir(dir.clone(), Some(true));
        let call = |args: Value| execute_tool(&ctx, "manage_personalization", &args);

        call(json!({"action": "add_snippet", "trigger": "my email", "expansion": "me@example.com"}))
            .unwrap();
        let err = call(json!({"action": "add_dict", "wrong": "email", "right": "e-mail"}))
            .expect_err("this rule would stop the snippet from working");
        assert!(matches!(&err, ToolError::Execution(m) if m.contains("my email")), "{err:?}");
        assert!(!dir.join("dictionary.json").exists());

        call(json!({"action": "add_dict", "wrong": "zoom", "right": "Zoom Pro"})).unwrap();
        let err = call(json!({"action": "add_snippet", "trigger": "zoom link", "expansion": "x"}))
            .expect_err("the saved rule would change this trigger");
        assert!(matches!(&err, ToolError::Execution(m) if m.contains("zoom link")), "{err:?}");
        let saved = storage::load_settings_from_strict(&dir.join("settings.json")).unwrap();
        assert_eq!(saved.snippets.len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn manage_personalization_add_dict_respects_migrated_vocab() {
        let dir = temp_data_dir("respect-migrated-vocab");
        let ctx = AutomationContext::for_dir(dir.clone(), Some(true));

        // Seed already-migrated empty dictionary + stale settings.vocab: deleted legacy terms must NOT return.
        let seeded_dict = dictionary::DictionaryStore {
            migrated_vocab: true,
            ..Default::default()
        };
        save_dictionary_in(&dir, &seeded_dict).unwrap();
        let seeded_settings = Settings {
            vocab: "DeletedLegacyWord, AnotherDeleted".into(),
            ..Default::default()
        };
        save_settings_in(&dir, &seeded_settings).unwrap();

        execute_tool(
            &ctx,
            "manage_personalization",
            &json!({"action": "add_dict", "right": "FreshTerm"}),
        )
        .unwrap();

        let reloaded_dict = dictionary::load_from_strict(&dir.join("dictionary.json")).unwrap();
        assert_eq!(reloaded_dict.entries.len(), 1);
        assert_eq!(reloaded_dict.entries[0].right, "FreshTerm");
        assert!(reloaded_dict.migrated_vocab);
        let reloaded_settings = storage::load_settings_from_strict(&dir.join("settings.json")).unwrap();
        assert_eq!(reloaded_settings.vocab, "FreshTerm");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn automation_strict_writes_and_folder_scope_validation_for_scratchpad_and_tasks() {
        let dir = temp_data_dir("strict-scratch-tasks");
        let ctx = AutomationContext::for_dir(dir.clone(), Some(true));

        // 1. Corrupt tasks.json fails closed without overwriting file
        let tasks_path = dir.join("tasks.json");
        std::fs::write(&tasks_path, "{corrupt tasks").unwrap();
        let err = execute_tool(
            &ctx,
            "manage_task",
            &json!({"action": "add", "text": "Should fail"}),
        )
        .unwrap_err();
        assert!(matches!(err, ToolError::Execution(_)));
        assert_eq!(std::fs::read_to_string(&tasks_path).unwrap(), "{corrupt tasks");
        let _ = std::fs::remove_file(&tasks_path);

        // 2. Corrupt scratchpad.json fails closed without overwriting file
        let scratch_path = dir.join("scratchpad.json");
        std::fs::write(&scratch_path, "{corrupt scratchpad").unwrap();
        let err_s = execute_tool(
            &ctx,
            "scratchpad",
            &json!({"action": "add", "title": "Hi", "body": "Body"}),
        )
        .unwrap_err();
        assert!(matches!(err_s, ToolError::Execution(_)));
        assert_eq!(
            std::fs::read_to_string(&scratch_path).unwrap(),
            "{corrupt scratchpad"
        );
        let _ = std::fs::remove_file(&scratch_path);

        // 3. Scratchpad add rejects "__pinned__", nonexistent folder, and Meetings-only folder
        let mut folders = FolderStore::default();
        let m_only = folders
            .create_folder("Standups", scratchpad::FolderScope::Meetings, 0)
            .unwrap()
            .id
            .clone();
        let s_only = folders
            .create_folder("Ideas", scratchpad::FolderScope::Scratchpad, 1)
            .unwrap()
            .id
            .clone();
        scratchpad::save_folders_to(&dir.join("folders.json"), &folders).unwrap();

        for bad_folder in ["__pinned__", "nonexistent-folder", m_only.as_str()] {
            let err_f = execute_tool(
                &ctx,
                "scratchpad",
                &json!({"action": "add", "title": "Note", "body": "Text", "folder_id": bad_folder}),
            )
            .unwrap_err();
            assert!(
                matches!(err_f, ToolError::InvalidParams(_)),
                "expected InvalidParams for folder '{bad_folder}', got {err_f:?}"
            );
        }

        // Valid Scratchpad-scoped folder succeeds by name or ID
        let ok = execute_tool(
            &ctx,
            "scratchpad",
            &json!({"action": "add", "title": "Note", "body": "Text", "folder_id": "Ideas"}),
        )
        .unwrap();
        assert_eq!(ok["note"]["folder_id"], s_only);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn f13_slice2_corrupt_json_fails_closed_and_outbound_meeting_cap() {
        let dir = std::env::temp_dir().join(format!("draftr-f13-s2-corrupt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let ctx = AutomationContext::for_dir(dir.clone(), Some(true));

        // 1. Corrupt non-empty JSON stores must return ToolError::Execution instead of empty lists.
        std::fs::write(dir.join("tasks.json"), "{not valid json").unwrap();
        assert!(
            matches!(
                execute_tool(&ctx, "list_tasks", &json!({})),
                Err(ToolError::Execution(_))
            ),
            "corrupt tasks.json must fail closed"
        );
        std::fs::remove_file(dir.join("tasks.json")).unwrap();

        std::fs::write(dir.join("scratchpad.json"), "{broken").unwrap();
        assert!(
            matches!(
                execute_tool(&ctx, "scratchpad", &json!({"action": "list"})),
                Err(ToolError::Execution(_))
            ),
            "corrupt scratchpad.json must fail closed"
        );
        std::fs::remove_file(dir.join("scratchpad.json")).unwrap();

        std::fs::write(dir.join("meetings.json"), "{broken").unwrap();
        assert!(
            matches!(
                execute_tool(&ctx, "list_meetings", &json!({})),
                Err(ToolError::Execution(_))
            ),
            "corrupt meetings.json must fail closed"
        );

        // 2. Oversized meeting transcript must be capped with truncation metadata.
        let huge = "word ".repeat(70_000); // 350_000 chars > 256_000 cap
        let note = MeetingNote {
            id: 77,
            ts: "2026-12-09 10:00".into(),
            title: "Huge Meeting".into(),
            transcript: huge.clone(),
            ..Default::default()
        };
        meeting::save_meetings_to(&dir.join("meetings.json"), &[note]).unwrap();
        let res = execute_tool(
            &ctx,
            "get_meeting",
            &json!({"id": 77, "include_transcript": true}),
        )
        .unwrap();
        assert_eq!(res["transcript_truncated"], json!(true));
        assert!(
            res["transcript"].as_str().unwrap().chars().count() <= 256_000,
            "get_meeting transcript must be capped at 256_000 chars"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn f13_slice3_non_dictation_filtering_zero_params_and_fresh_mode_picker() {
        let dir = std::env::temp_dir().join(format!("draftr-f13-s3-auto-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let ctx = AutomationContext::for_dir(dir.clone(), Some(true));

        let now = storage::now_unix();
        let rows = [
            HistoryEntry {
                when: "2026-12-09 08:59".into(),
                unix: 0,
                raw: "legacy undated".into(),
                cleaned: "Legacy undated.".into(),
                kind: String::new(),
                ..Default::default()
            },
            HistoryEntry {
                when: "2026-12-09 09:00".into(),
                unix: now,
                raw: "real dictation".into(),
                cleaned: "Real dictation.".into(),
                kind: String::new(),
                ..Default::default()
            },
            HistoryEntry {
                when: "2026-12-09 09:02".into(),
                unix: now + 1,
                raw: "command".into(),
                cleaned: "Command output".into(),
                kind: "command".into(),
                ..Default::default()
            },
            HistoryEntry {
                when: "2026-12-09 09:03".into(),
                unix: now + 2,
                raw: "file import".into(),
                cleaned: "File transcript".into(),
                kind: "file_import".into(),
                ..Default::default()
            },
            HistoryEntry {
                when: "2026-12-09 09:04".into(),
                unix: now + 3,
                raw: "mic test".into(),
                cleaned: "Mic test".into(),
                kind: "voice_test".into(),
                ..Default::default()
            },
        ];
        let jsonl: String = rows
            .iter()
            .map(|r| serde_json::to_string(r).unwrap())
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(dir.join("history.jsonl"), format!("{jsonl}\n")).unwrap();

        // 1. search_dictations excludes command/file_import/voice_test and excludes unix==0 when days is set.
        let search = execute_tool(&ctx, "search_dictations", &json!({"days": 7})).unwrap();
        assert_eq!(search["total_matches"], json!(1));
        assert_eq!(search["entries"][0]["text"], json!("Real dictation."));

        // 2. get_last_dictation skips non-dictation rows (never returns voice_test).
        let last = execute_tool(&ctx, "get_last_dictation", &json!({})).unwrap();
        assert_eq!(last["text"], json!("Real dictation."));

        // 3. days == 0 and limit == 0 fail with ToolError::InvalidParams.
        assert!(matches!(
            execute_tool(&ctx, "search_dictations", &json!({"days": 0})),
            Err(ToolError::InvalidParams(_))
        ));
        assert!(matches!(
            execute_tool(&ctx, "search_dictations", &json!({"limit": 0})),
            Err(ToolError::InvalidParams(_))
        ));

        // 4. mcp_tools_list() must not advertise removed rich_html.
        let schema_str = serde_json::to_string(&mcp_tools_list()).unwrap();
        assert!(!schema_str.contains("rich_html"));

        // 5. add_dict on fresh profile (no settings.json) must preserve is_fresh_install == true for first GUI launch.
        execute_tool(
            &ctx,
            "manage_personalization",
            &json!({"action": "add_dict", "wrong": "draftr", "right": "Draftr"}),
        )
        .unwrap();
        let outcome = storage::load_settings_with_outcome_from(&dir.join("settings.json"));
        assert!(
            outcome.is_fresh_install,
            "fresh CLI/MCP add_dict must not suppress first-run Mode Picker on initial GUI launch"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
