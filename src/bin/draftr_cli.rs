//! Native pure-Rust console CLI (`draftr-cli.exe`) sharing Draftr's headless automation core.
//!
//! Designed for PowerShell pipelines, shell scripts, Stream Deck / AutoHotkey triggers, and
//! token-efficient terminal agents (`--json`), without linking GUI (`eframe`/`egui`) or audio
//! capture (`cpal`) dependencies.

// Tiny headless shims so `draftr-cli.exe` shares `src/automation.rs` and Draftr's exact data
// modules without pulling `eframe`, `egui`, `cpal`, `arboard`, `tray-icon`, or `rustls`.
mod theme {
    use serde::{Deserialize, Serialize};
    use std::borrow::Cow;

    /// Lossless transparent wrapper preserving any `ThemeId` string saved in `settings.json`.
    #[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
    #[serde(transparent)]
    pub struct ThemeId(pub Cow<'static, str>);

    impl ThemeId {
        #[allow(non_upper_case_globals, dead_code)]
        pub const AtelierObsidian: Self = Self(Cow::Borrowed("AtelierObsidian"));
        #[allow(non_upper_case_globals)]
        pub const MidnightBeacon: Self = Self(Cow::Borrowed("MidnightBeacon"));
        #[allow(non_upper_case_globals)]
        pub const HighContrast: Self = Self(Cow::Borrowed("HighContrast"));
    }

    /// Lossless transparent wrapper preserving any `LayoutId` string saved in `settings.json`.
    #[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
    #[serde(transparent)]
    pub struct LayoutId(pub Cow<'static, str>);

    impl LayoutId {
        #[allow(non_upper_case_globals, dead_code)]
        pub const Desk: Self = Self(Cow::Borrowed("Desk"));
        #[allow(non_upper_case_globals)]
        pub const Sidebar: Self = Self(Cow::Borrowed("Sidebar"));
    }
}

#[allow(dead_code)]
#[path = "../lantern_style.rs"]
mod lantern_style;

#[path = "../look_style.rs"]
mod look_style;

mod diagnostics {
    #[allow(dead_code)]
    pub(crate) const FLIGHT_RECORDER_FILE: &str = "flight-recorder.jsonl";
    pub fn error(_msg: &str) {}
}

mod speech {
    pub const SAMPLE_RATE: usize = 16_000;
}

mod audio {
    pub const NORMAL_SILENCE_RMS: f32 = 0.004;
}

#[path = "../xml_guard.rs"]
mod xml_guard;

mod cleanup {
    pub use crate::xml_guard::wrap_untrusted_xml;
    use serde_json::Value;
    use std::sync::atomic::AtomicBool;
    use std::sync::Arc;
    use std::time::Duration;

    pub enum ResolvedLocalEndpoint {
        DeterministicFallback { reason: String },
    }

    pub fn resolve_local_endpoint_for_settings(
        _s: &crate::storage::Settings,
        _override_ollama_model: Option<&str>,
    ) -> ResolvedLocalEndpoint {
        ResolvedLocalEndpoint::DeterministicFallback {
            reason: "CLI runs in instant offline Tier-0 mode.".into(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn run_resolved_local_chat(
        resolved: &ResolvedLocalEndpoint,
        _system: &str,
        _prompt: &str,
        _timeout: Duration,
        _max_tokens: u32,
        _json_schema: Option<(&str, Value)>,
        _stream: bool,
        _cancel: Option<&Arc<AtomicBool>>,
        _on_chunk: Option<&mut dyn FnMut(&str)>,
    ) -> Result<String, String> {
        let ResolvedLocalEndpoint::DeterministicFallback { reason } = resolved;
        Err(reason.clone())
    }
}

#[allow(dead_code, clippy::all)]
#[path = "../app_tone.rs"]
mod app_tone;
#[allow(dead_code, clippy::all)]
#[path = "../dictionary.rs"]
mod dictionary;
#[allow(dead_code, clippy::all)]
#[path = "../formatting.rs"]
mod formatting;
#[allow(dead_code, clippy::all)]
#[path = "../insights.rs"]
mod insights;
#[allow(dead_code, clippy::all)]
#[path = "../meeting.rs"]
mod meeting;
#[allow(dead_code, clippy::all)]
#[path = "../meeting_qa.rs"]
mod meeting_qa;
#[allow(dead_code, clippy::all)]
#[path = "../scratchpad.rs"]
mod scratchpad;
#[allow(dead_code, clippy::all)]
#[path = "../snippets.rs"]
mod snippets;
#[allow(dead_code, clippy::all)]
#[path = "../storage.rs"]
mod storage;
#[allow(dead_code, clippy::all)]
#[path = "../tasks.rs"]
mod tasks;
#[allow(dead_code, clippy::all)]
#[path = "../transforms.rs"]
mod transforms;
#[allow(dead_code, clippy::all)]
#[path = "../voice_profile.rs"]
mod voice_profile;

#[allow(dead_code)]
#[path = "../automation.rs"]
mod automation;

use automation::{AutomationContext, ToolError};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const USAGE: &str = "\
draftr-cli — Pure-Rust headless CLI for Draftr local data

USAGE:
  draftr-cli [GLOBAL FLAGS] <command> [args...]

GLOBAL FLAGS:
  --json                 Emit machine-readable JSON output
  --allow-writes         Allow mutating commands even if mcp_allow_writes is off
  --data-dir <path>      Override %APPDATA%\\Draftr data directory
  -h, --help             Show this help text
  -V, --version          Show CLI version

COMMANDS:
  dictations search [query] [--app <name>] [--days <n>] [--limit <n>]
  dictations last [--raw]
  meetings list [--folder <id|name>] [--query <text>] [--limit <n>]
  meetings get <id> [--include-transcript]
  meetings ask <question> [--id <meeting_id>]
  tasks list [--status open|done|all] [--source all|manual|meeting|scratch] [--query <text>]
  tasks add <text> [--priority low|normal|high] [--due <YYYY-MM-DD>]
  tasks toggle <task_key>  (manual or Scratchpad)
  tasks set_done|set_open <meeting_task_key>  (stages a request for Draftr approval)
  notes list [--folder <id|name>] [--query <text>]
  notes get <id>
  notes add [--title <title>] [--body <body>] [--folder <id|name>]
  insights [--days <n>] [--profile]
  dict list
  dict add [--wrong <spoken>] --right <replacement> [--case-sensitive]
  snippets list
  snippets add --trigger <phrase> --expansion <text> [--category <cat>] [--format plain|markdown]
  transforms list
  transforms run <recipe_id> --text <text>
  mcp-config <claude|cursor|antigravity|vscode> [--exe <path/to/Draftr.exe>]";

#[derive(Clone, Debug, PartialEq, Eq)]
struct GlobalOpts {
    json: bool,
    allow_writes: bool,
    data_dir: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq)]
enum ParsedAction {
    Help,
    Version,
    Tool {
        name: &'static str,
        args: Value,
    },
    McpConfig {
        client: String,
        exe_path: PathBuf,
    },
}

#[derive(Clone, Debug, PartialEq)]
struct ParsedCommand {
    global: GlobalOpts,
    action: ParsedAction,
}

fn default_draftr_exe_path() -> PathBuf {
    if let Ok(cur) = std::env::current_exe() {
        if let Some(dir) = cur.parent() {
            for candidate in ["Draftr.exe", "draftr.exe", "draftr"] {
                let p = dir.join(candidate);
                if p.is_file() {
                    return p;
                }
            }
            return dir.join(if cfg!(windows) { "Draftr.exe" } else { "draftr" });
        }
    }
    PathBuf::from(if cfg!(windows) { "Draftr.exe" } else { "draftr" })
}

fn next_flag_value(args: &[String], idx: &mut usize, flag: &str) -> Result<String, String> {
    *idx += 1;
    args.get(*idx)
        .cloned()
        .ok_or_else(|| format!("Flag '{flag}' requires a value."))
}

fn parse_u64_flag(args: &[String], idx: &mut usize, flag: &str) -> Result<u64, String> {
    let raw = next_flag_value(args, idx, flag)?;
    raw.parse::<u64>()
        .map_err(|_| format!("Flag '{flag}' expects a non-negative integer, got '{raw}'."))
}

fn flag_takes_subcommand_value(flag: &str) -> bool {
    matches!(
        flag,
        "--query"
            | "--app"
            | "--days"
            | "--limit"
            | "--folder"
            | "--folder-id"
            | "--id"
            | "--status"
            | "--source"
            | "--priority"
            | "--due"
            | "--due-date"
            | "--key"
            | "--task-key"
            | "--title"
            | "--body"
            | "--wrong"
            | "--right"
            | "--trigger"
            | "--expansion"
            | "--category"
            | "--format"
            | "--recipe"
            | "--text"
            | "--exe"
    )
}

fn parse_cli(raw_args: &[String]) -> Result<ParsedCommand, String> {
    let mut global = GlobalOpts {
        json: false,
        allow_writes: false,
        data_dir: None,
    };
    let mut rest: Vec<String> = Vec::with_capacity(raw_args.len());
    let mut i = 0usize;
    while i < raw_args.len() {
        let arg = raw_args[i].as_str();
        if flag_takes_subcommand_value(arg) {
            rest.push(raw_args[i].clone());
            if let Some(val) = raw_args.get(i + 1) {
                rest.push(val.clone());
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        match arg {
            "-h" | "--help" => {
                return Ok(ParsedCommand {
                    global,
                    action: ParsedAction::Help,
                });
            }
            "-V" | "--version" => {
                return Ok(ParsedCommand {
                    global,
                    action: ParsedAction::Version,
                });
            }
            "--json" => global.json = true,
            "--allow-writes" => global.allow_writes = true,
            "--data-dir" => {
                let val = next_flag_value(raw_args, &mut i, "--data-dir")?;
                if val.trim().is_empty() {
                    return Err("Flag '--data-dir' cannot be empty.".into());
                }
                global.data_dir = Some(PathBuf::from(val));
            }
            other => rest.push(other.to_owned()),
        }
        i += 1;
    }

    let Some(cmd) = rest.first().map(String::as_str) else {
        return Ok(ParsedCommand {
            global,
            action: ParsedAction::Help,
        });
    };

    if cmd == "help" {
        return Ok(ParsedCommand {
            global,
            action: ParsedAction::Help,
        });
    }

    let tail = &rest[1..];
    let action = match cmd {
        "dictations" => parse_dictations(tail)?,
        "meetings" => parse_meetings(tail)?,
        "tasks" => parse_tasks(tail)?,
        "notes" | "scratchpad" => parse_notes(tail)?,
        "insights" => parse_insights(tail)?,
        "dict" | "dictionary" => parse_dict(tail)?,
        "snippets" => parse_snippets(tail)?,
        "transforms" | "transform" => parse_transforms(tail)?,
        "mcp-config" => parse_mcp_config(tail)?,
        other => {
            return Err(format!(
                "Unknown command '{other}'. Run 'draftr-cli --help' for usage."
            ));
        }
    };

    Ok(ParsedCommand { global, action })
}

fn parse_dictations(args: &[String]) -> Result<ParsedAction, String> {
    let Some(sub) = args.first().map(String::as_str) else {
        return Err("Usage: draftr-cli dictations <search|last> ...".into());
    };
    let tail = &args[1..];
    match sub {
        "search" => {
            let mut query_parts: Vec<String> = Vec::new();
            let mut app: Option<String> = None;
            let mut days: Option<u64> = None;
            let mut limit: Option<u64> = None;
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--app" => app = Some(next_flag_value(tail, &mut i, "--app")?),
                    "--days" => days = Some(parse_u64_flag(tail, &mut i, "--days")?),
                    "--limit" => limit = Some(parse_u64_flag(tail, &mut i, "--limit")?),
                    "--query" => query_parts.push(next_flag_value(tail, &mut i, "--query")?),
                    f if f.starts_with('-') => return Err(format!("Unknown flag '{f}' for dictations search.")),
                    pos => query_parts.push(pos.to_owned()),
                }
                i += 1;
            }
            let mut map = serde_json::Map::new();
            if !query_parts.is_empty() {
                map.insert("query".into(), Value::String(query_parts.join(" ")));
            }
            if let Some(a) = app {
                map.insert("app".into(), Value::String(a));
            }
            if let Some(d) = days {
                map.insert("days".into(), json!(d));
            }
            if let Some(l) = limit {
                map.insert("limit".into(), json!(l));
            }
            Ok(ParsedAction::Tool {
                name: "search_dictations",
                args: Value::Object(map),
            })
        }
        "last" => {
            let mut raw = false;
            for flag in tail {
                match flag.as_str() {
                    "--raw" => raw = true,
                    other => return Err(format!("Unknown argument '{other}' for dictations last.")),
                }
            }
            Ok(ParsedAction::Tool {
                name: "get_last_dictation",
                args: json!({ "raw": raw }),
            })
        }
        other => Err(format!(
            "Unknown dictations subcommand '{other}' (expected search or last)."
        )),
    }
}

fn parse_meetings(args: &[String]) -> Result<ParsedAction, String> {
    let Some(sub) = args.first().map(String::as_str) else {
        return Err("Usage: draftr-cli meetings <list|get|ask> ...".into());
    };
    let tail = &args[1..];
    match sub {
        "list" => {
            let mut folder: Option<String> = None;
            let mut query: Option<String> = None;
            let mut limit: Option<u64> = None;
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--folder" => folder = Some(next_flag_value(tail, &mut i, "--folder")?),
                    "--query" => query = Some(next_flag_value(tail, &mut i, "--query")?),
                    "--limit" => limit = Some(parse_u64_flag(tail, &mut i, "--limit")?),
                    other => return Err(format!("Unknown argument '{other}' for meetings list.")),
                }
                i += 1;
            }
            let mut map = serde_json::Map::new();
            if let Some(f) = folder {
                map.insert("folder".into(), Value::String(f));
            }
            if let Some(q) = query {
                map.insert("query".into(), Value::String(q));
            }
            if let Some(l) = limit {
                map.insert("limit".into(), json!(l));
            }
            Ok(ParsedAction::Tool {
                name: "list_meetings",
                args: Value::Object(map),
            })
        }
        "get" => {
            let mut id: Option<u64> = None;
            let mut include_transcript = false;
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--include-transcript" | "--transcript" => include_transcript = true,
                    "--id" => id = Some(parse_u64_flag(tail, &mut i, "--id")?),
                    f if f.starts_with('-') => return Err(format!("Unknown flag '{f}' for meetings get.")),
                    pos if id.is_none() => {
                        id = Some(
                            pos.parse::<u64>()
                                .map_err(|_| format!("Invalid meeting id '{pos}' (expected integer)."))?,
                        );
                    }
                    other => return Err(format!("Unexpected argument '{other}' for meetings get.")),
                }
                i += 1;
            }
            let id = id.ok_or_else(|| "Usage: draftr-cli meetings get <id> [--include-transcript]".to_owned())?;
            Ok(ParsedAction::Tool {
                name: "get_meeting",
                args: json!({
                    "id": id,
                    "include_transcript": include_transcript,
                }),
            })
        }
        "ask" => {
            let mut question_parts: Vec<String> = Vec::new();
            let mut id: Option<u64> = None;
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--id" => id = Some(parse_u64_flag(tail, &mut i, "--id")?),
                    f if f.starts_with('-') => return Err(format!("Unknown flag '{f}' for meetings ask.")),
                    pos => question_parts.push(pos.to_owned()),
                }
                i += 1;
            }
            let question = question_parts.join(" ").trim().to_owned();
            if question.is_empty() {
                return Err("Usage: draftr-cli meetings ask \"<question>\" [--id <meeting_id>]".into());
            }
            let mut map = serde_json::Map::new();
            map.insert("question".into(), Value::String(question));
            if let Some(mid) = id {
                map.insert("id".into(), json!(mid));
            }
            Ok(ParsedAction::Tool {
                name: "ask_meetings",
                args: Value::Object(map),
            })
        }
        other => Err(format!(
            "Unknown meetings subcommand '{other}' (expected list, get, or ask)."
        )),
    }
}

fn parse_tasks(args: &[String]) -> Result<ParsedAction, String> {
    let Some(sub) = args.first().map(String::as_str) else {
        return Err("Usage: draftr-cli tasks <list|add|toggle|set_done|set_open> ...".into());
    };
    let tail = &args[1..];
    match sub {
        "list" => {
            let mut status: Option<String> = None;
            let mut source: Option<String> = None;
            let mut query: Option<String> = None;
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--status" => status = Some(next_flag_value(tail, &mut i, "--status")?),
                    "--source" => source = Some(next_flag_value(tail, &mut i, "--source")?),
                    "--query" => query = Some(next_flag_value(tail, &mut i, "--query")?),
                    other => return Err(format!("Unknown argument '{other}' for tasks list.")),
                }
                i += 1;
            }
            let mut map = serde_json::Map::new();
            if let Some(s) = status {
                map.insert("status".into(), Value::String(s));
            }
            if let Some(src) = source {
                map.insert("source".into(), Value::String(src));
            }
            if let Some(q) = query {
                map.insert("query".into(), Value::String(q));
            }
            Ok(ParsedAction::Tool {
                name: "list_tasks",
                args: Value::Object(map),
            })
        }
        "add" => {
            let mut text_parts: Vec<String> = Vec::new();
            let mut priority: Option<String> = None;
            let mut due_date: Option<String> = None;
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--priority" => priority = Some(next_flag_value(tail, &mut i, "--priority")?),
                    "--due" | "--due-date" => {
                        due_date = Some(next_flag_value(tail, &mut i, "--due")?)
                    }
                    "--text" => text_parts.push(next_flag_value(tail, &mut i, "--text")?),
                    f if f.starts_with('-') => return Err(format!("Unknown flag '{f}' for tasks add.")),
                    pos => text_parts.push(pos.to_owned()),
                }
                i += 1;
            }
            let text = text_parts.join(" ").trim().to_owned();
            if text.is_empty() {
                return Err("Usage: draftr-cli tasks add \"<text>\" [--priority low|normal|high] [--due YYYY-MM-DD]".into());
            }
            let mut map = serde_json::Map::new();
            map.insert("action".into(), Value::String("add".into()));
            map.insert("text".into(), Value::String(text));
            if let Some(p) = priority {
                map.insert("priority".into(), Value::String(p));
            }
            if let Some(d) = due_date {
                map.insert("due_date".into(), Value::String(d));
            }
            Ok(ParsedAction::Tool {
                name: "manage_task",
                args: Value::Object(map),
            })
        }
        "toggle" | "set_done" | "set_open" => {
            let mut key: Option<String> = None;
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--key" | "--task-key" => {
                        key = Some(next_flag_value(tail, &mut i, "--task-key")?)
                    }
                    f if f.starts_with('-') => return Err(format!("Unknown flag '{f}' for tasks {sub}.")),
                    pos if key.is_none() => key = Some(pos.to_owned()),
                    other => return Err(format!("Unexpected argument '{other}' for tasks {sub}.")),
                }
                i += 1;
            }
            let key = key.ok_or_else(|| format!("Usage: draftr-cli tasks {sub} <task_key>"))?;
            Ok(ParsedAction::Tool {
                name: "manage_task",
                args: json!({
                    "action": sub,
                    "task_key": key,
                }),
            })
        }
        other => Err(format!(
            "Unknown tasks subcommand '{other}' (expected list, add, toggle, set_done, or set_open)."
        )),
    }
}

fn parse_notes(args: &[String]) -> Result<ParsedAction, String> {
    let Some(sub) = args.first().map(String::as_str) else {
        return Err("Usage: draftr-cli notes <list|get|add> ...".into());
    };
    let tail = &args[1..];
    match sub {
        "list" => {
            let mut folder: Option<String> = None;
            let mut query: Option<String> = None;
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--folder" | "--folder-id" => {
                        folder = Some(next_flag_value(tail, &mut i, "--folder")?)
                    }
                    "--query" => query = Some(next_flag_value(tail, &mut i, "--query")?),
                    other => return Err(format!("Unknown argument '{other}' for notes list.")),
                }
                i += 1;
            }
            let mut map = serde_json::Map::new();
            map.insert("action".into(), Value::String("list".into()));
            if let Some(f) = folder {
                map.insert("folder_id".into(), Value::String(f));
            }
            if let Some(q) = query {
                map.insert("query".into(), Value::String(q));
            }
            Ok(ParsedAction::Tool {
                name: "scratchpad",
                args: Value::Object(map),
            })
        }
        "get" => {
            let mut id: Option<u64> = None;
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--id" => id = Some(parse_u64_flag(tail, &mut i, "--id")?),
                    f if f.starts_with('-') => return Err(format!("Unknown flag '{f}' for notes get.")),
                    pos if id.is_none() => {
                        id = Some(
                            pos.parse::<u64>()
                                .map_err(|_| format!("Invalid note id '{pos}' (expected integer)."))?,
                        );
                    }
                    other => return Err(format!("Unexpected argument '{other}' for notes get.")),
                }
                i += 1;
            }
            let id = id.ok_or_else(|| "Usage: draftr-cli notes get <id>".to_owned())?;
            Ok(ParsedAction::Tool {
                name: "scratchpad",
                args: json!({
                    "action": "get",
                    "id": id,
                }),
            })
        }
        "add" => {
            let mut title: Option<String> = None;
            let mut body: Option<String> = None;
            let mut folder: Option<String> = None;
            let mut positional: Vec<String> = Vec::new();
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--title" => title = Some(next_flag_value(tail, &mut i, "--title")?),
                    "--body" => body = Some(next_flag_value(tail, &mut i, "--body")?),
                    "--folder" | "--folder-id" => {
                        folder = Some(next_flag_value(tail, &mut i, "--folder")?)
                    }
                    f if f.starts_with('-') => return Err(format!("Unknown flag '{f}' for notes add.")),
                    pos => positional.push(pos.to_owned()),
                }
                i += 1;
            }
            if !positional.is_empty() {
                if body.is_some() {
                    return Err(format!(
                        "Unexpected extra argument '{}' for notes add (already received --body).",
                        positional[0]
                    ));
                }
                body = Some(positional.join(" "));
            }
            if title.as_deref().map(str::trim).unwrap_or("").is_empty()
                && body.as_deref().map(str::trim).unwrap_or("").is_empty()
            {
                return Err("Usage: draftr-cli notes add [--title <title>] [--body <body>] [--folder <id>]".into());
            }
            let mut map = serde_json::Map::new();
            map.insert("action".into(), Value::String("add".into()));
            if let Some(t) = title {
                map.insert("title".into(), Value::String(t));
            }
            if let Some(b) = body {
                map.insert("body".into(), Value::String(b));
            }
            if let Some(f) = folder {
                map.insert("folder_id".into(), Value::String(f));
            }
            Ok(ParsedAction::Tool {
                name: "scratchpad",
                args: Value::Object(map),
            })
        }
        other => Err(format!(
            "Unknown notes subcommand '{other}' (expected list, get, or add)."
        )),
    }
}

fn parse_insights(args: &[String]) -> Result<ParsedAction, String> {
    let mut days: Option<u64> = None;
    let mut include_profile = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--days" => days = Some(parse_u64_flag(args, &mut i, "--days")?),
            "--profile" | "--include-profile" => include_profile = true,
            other => return Err(format!("Unknown argument '{other}' for insights.")),
        }
        i += 1;
    }
    let mut map = serde_json::Map::new();
    if let Some(d) = days {
        map.insert("days".into(), json!(d));
    }
    map.insert("include_profile".into(), Value::Bool(include_profile));
    Ok(ParsedAction::Tool {
        name: "get_insights",
        args: Value::Object(map),
    })
}

fn parse_dict(args: &[String]) -> Result<ParsedAction, String> {
    let Some(sub) = args.first().map(String::as_str) else {
        return Err("Usage: draftr-cli dict <list|add> ...".into());
    };
    let tail = &args[1..];
    match sub {
        "list" => {
            if !tail.is_empty() {
                return Err(format!("Unexpected argument '{}' for dict list.", tail[0]));
            }
            Ok(ParsedAction::Tool {
                name: "manage_personalization",
                args: json!({ "action": "list_dict" }),
            })
        }
        "add" => {
            let mut wrong: Option<String> = None;
            let mut right: Option<String> = None;
            let mut case_sensitive = false;
            let mut positional: Vec<String> = Vec::new();
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--wrong" => wrong = Some(next_flag_value(tail, &mut i, "--wrong")?),
                    "--right" => right = Some(next_flag_value(tail, &mut i, "--right")?),
                    "--case-sensitive" => case_sensitive = true,
                    f if f.starts_with('-') => return Err(format!("Unknown flag '{f}' for dict add.")),
                    pos => positional.push(pos.to_owned()),
                }
                i += 1;
            }
            if !positional.is_empty() {
                if right.is_some() {
                    return Err(format!(
                        "Unexpected extra argument '{}' for dict add.",
                        positional[0]
                    ));
                }
                match positional.as_slice() {
                    [only] => right = Some(only.clone()),
                    [w, r] if wrong.is_none() => {
                        wrong = Some(w.clone());
                        right = Some(r.clone());
                    }
                    _ => {
                        return Err(format!(
                            "Unexpected extra arguments for dict add: '{}'.",
                            positional.join(" ")
                        ));
                    }
                }
            }
            let right = right.ok_or_else(|| {
                "Usage: draftr-cli dict add [--wrong <spoken>] --right <replacement> [--case-sensitive]".to_owned()
            })?;
            Ok(ParsedAction::Tool {
                name: "manage_personalization",
                args: json!({
                    "action": "add_dict",
                    "wrong": wrong.unwrap_or_default(),
                    "right": right,
                    "case_sensitive": case_sensitive,
                }),
            })
        }
        other => Err(format!(
            "Unknown dict subcommand '{other}' (expected list or add)."
        )),
    }
}

fn parse_snippets(args: &[String]) -> Result<ParsedAction, String> {
    let Some(sub) = args.first().map(String::as_str) else {
        return Err("Usage: draftr-cli snippets <list|add> ...".into());
    };
    let tail = &args[1..];
    match sub {
        "list" => {
            if !tail.is_empty() {
                return Err(format!("Unexpected argument '{}' for snippets list.", tail[0]));
            }
            Ok(ParsedAction::Tool {
                name: "manage_personalization",
                args: json!({ "action": "list_snippets" }),
            })
        }
        "add" => {
            let mut trigger: Option<String> = None;
            let mut expansion: Option<String> = None;
            let mut category: Option<String> = None;
            let mut format: Option<String> = None;
            let mut positional: Vec<String> = Vec::new();
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--trigger" => trigger = Some(next_flag_value(tail, &mut i, "--trigger")?),
                    "--expansion" => expansion = Some(next_flag_value(tail, &mut i, "--expansion")?),
                    "--category" => category = Some(next_flag_value(tail, &mut i, "--category")?),
                    "--format" => format = Some(next_flag_value(tail, &mut i, "--format")?),
                    f if f.starts_with('-') => return Err(format!("Unknown flag '{f}' for snippets add.")),
                    pos => positional.push(pos.to_owned()),
                }
                i += 1;
            }
            if !positional.is_empty() {
                if trigger.is_none() && expansion.is_none() && positional.len() == 2 {
                    trigger = Some(positional[0].clone());
                    expansion = Some(positional[1].clone());
                } else {
                    return Err(format!(
                        "Unexpected extra argument '{}' for snippets add.",
                        positional[0]
                    ));
                }
            }
            let (Some(trigger), Some(expansion)) = (trigger, expansion) else {
                return Err("Usage: draftr-cli snippets add --trigger <phrase> --expansion <text> [--category <cat>] [--format plain|markdown]".into());
            };
            let mut map = serde_json::Map::new();
            map.insert("action".into(), Value::String("add_snippet".into()));
            map.insert("trigger".into(), Value::String(trigger));
            map.insert("expansion".into(), Value::String(expansion));
            if let Some(c) = category {
                map.insert("category".into(), Value::String(c));
            }
            if let Some(f) = format {
                map.insert("format".into(), Value::String(f));
            }
            Ok(ParsedAction::Tool {
                name: "manage_personalization",
                args: Value::Object(map),
            })
        }
        other => Err(format!(
            "Unknown snippets subcommand '{other}' (expected list or add)."
        )),
    }
}

fn parse_transforms(args: &[String]) -> Result<ParsedAction, String> {
    let Some(sub) = args.first().map(String::as_str) else {
        return Err("Usage: draftr-cli transforms <list|run> ...".into());
    };
    let tail = &args[1..];
    match sub {
        "list" => {
            if !tail.is_empty() {
                return Err(format!("Unexpected argument '{}' for transforms list.", tail[0]));
            }
            Ok(ParsedAction::Tool {
                name: "manage_personalization",
                args: json!({ "action": "list_transforms" }),
            })
        }
        "run" => {
            let mut recipe_id: Option<String> = None;
            let mut text: Option<String> = None;
            let mut extra_text: Vec<String> = Vec::new();
            let mut i = 0;
            while i < tail.len() {
                match tail[i].as_str() {
                    "--id" | "--recipe" => recipe_id = Some(next_flag_value(tail, &mut i, "--recipe")?),
                    "--text" => text = Some(next_flag_value(tail, &mut i, "--text")?),
                    f if f.starts_with('-') => return Err(format!("Unknown flag '{f}' for transforms run.")),
                    pos if recipe_id.is_none() => recipe_id = Some(pos.to_owned()),
                    pos => extra_text.push(pos.to_owned()),
                }
                i += 1;
            }
            if !extra_text.is_empty() {
                if text.is_some() {
                    return Err(format!(
                        "Unexpected extra argument '{}' for transforms run (already received --text).",
                        extra_text[0]
                    ));
                }
                text = Some(extra_text.join(" "));
            }
            let (Some(recipe_id), Some(text)) = (recipe_id, text) else {
                return Err("Usage: draftr-cli transforms run <recipe_id> --text <text>".into());
            };
            Ok(ParsedAction::Tool {
                name: "manage_personalization",
                args: json!({
                    "action": "run_transform",
                    "recipe_id": recipe_id,
                    "text": text,
                }),
            })
        }
        other => Err(format!(
            "Unknown transforms subcommand '{other}' (expected list or run)."
        )),
    }
}

fn parse_mcp_config(args: &[String]) -> Result<ParsedAction, String> {
    let mut client: Option<String> = None;
    let mut exe_path: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--exe" => exe_path = Some(PathBuf::from(next_flag_value(args, &mut i, "--exe")?)),
            f if f.starts_with('-') => return Err(format!("Unknown flag '{f}' for mcp-config.")),
            pos if client.is_none() => client = Some(pos.to_owned()),
            other => return Err(format!("Unexpected argument '{other}' for mcp-config.")),
        }
        i += 1;
    }
    let raw_client = client
        .ok_or_else(|| "Usage: draftr-cli mcp-config <claude|cursor|antigravity|vscode> [--exe <path>]".to_owned())?;
    let canonical = automation::normalize_mcp_client(&raw_client).ok_or_else(|| {
        format!("Unknown MCP client '{raw_client}' (expected claude, cursor, antigravity, or vscode).")
    })?;
    Ok(ParsedAction::McpConfig {
        client: canonical.to_owned(),
        exe_path: exe_path.unwrap_or_else(default_draftr_exe_path),
    })
}

// ---------------------------------------------------------------------------
// Human-Readable Formatters
// ---------------------------------------------------------------------------

fn format_human(tool_name: &str, val: &Value) -> String {
    match tool_name {
        "search_dictations" => {
            let entries = val["entries"].as_array().map(Vec::as_slice).unwrap_or(&[]);
            if entries.is_empty() {
                return "No matching dictations found.".into();
            }
            let mut out = String::new();
            for e in entries {
                let when = e["when"].as_str().unwrap_or("");
                let app = e["app"].as_str().unwrap_or("");
                let text = e["text"].as_str().unwrap_or("");
                if app.is_empty() {
                    out.push_str(&format!("[{when}] {text}\n"));
                } else {
                    out.push_str(&format!("[{when}] ({app}) {text}\n"));
                }
            }
            out.trim_end().to_owned()
        }
        "get_last_dictation" => {
            if !val["found"].as_bool().unwrap_or(false) {
                return "No dictations recorded yet.".into();
            }
            val["text"].as_str().unwrap_or("").to_owned()
        }
        "list_meetings" => {
            let rows = val["meetings"].as_array().map(Vec::as_slice).unwrap_or(&[]);
            if rows.is_empty() {
                return "No meetings found.".into();
            }
            let mut out = String::new();
            for m in rows {
                let id = m["id"].as_u64().unwrap_or(0);
                let ts = m["ts"].as_str().unwrap_or("");
                let title = m["title"].as_str().unwrap_or("Untitled");
                let open = m["open_action_items_count"].as_u64().unwrap_or(0);
                let incomplete_tag = if m["incomplete"].as_bool().unwrap_or(false) {
                    " [Incomplete]"
                } else {
                    ""
                };
                out.push_str(&format!("#{id}  [{ts}]  {title}{incomplete_tag}  ({open} open actions)\n"));
            }
            out.trim_end().to_owned()
        }
        "get_meeting" => {
            let incomplete_tag = if val["incomplete"].as_bool().unwrap_or(false) {
                " [Incomplete]"
            } else {
                ""
            };
            let mut out = format!(
                "#{} {} ({}){incomplete_tag}\n",
                val["id"].as_u64().unwrap_or(0),
                val["title"].as_str().unwrap_or("Untitled"),
                val["ts"].as_str().unwrap_or("")
            );
            if let Some(sum) = val["summary"].as_str().filter(|s| !s.trim().is_empty()) {
                out.push_str(&format!("\nSummary:\n{sum}\n"));
            }
            if let Some(items) = val["action_items"].as_array() {
                if !items.is_empty() {
                    out.push_str("\nAction Items:\n");
                    for it in items {
                        let mark = if it["done"].as_bool().unwrap_or(false) { "x" } else { " " };
                        let key = it["task_key"].as_str().unwrap_or("");
                        let text = it["text"].as_str().unwrap_or("");
                        out.push_str(&format!("- [{mark}] ({key}) {text}\n"));
                    }
                }
            }
            if let Some(tr) = val["transcript"].as_str().filter(|s| !s.trim().is_empty()) {
                out.push_str(&format!("\nTranscript:\n{tr}\n"));
            }
            out.trim_end().to_owned()
        }
        "ask_meetings" => {
            let answer = val["answer"].as_str().unwrap_or("").trim_end();
            let notice = val["review_notice"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            match notice {
                Some(n) if !answer.contains(n) => {
                    if answer.is_empty() {
                        format!("Note: {n}")
                    } else {
                        format!("{answer}\n\nNote: {n}")
                    }
                }
                _ => answer.to_owned(),
            }
        }
        "list_tasks" => {
            let rows = val["tasks"].as_array().map(Vec::as_slice).unwrap_or(&[]);
            if rows.is_empty() {
                return "No matching tasks.".into();
            }
            let mut out = String::new();
            for t in rows {
                let mark = if t["done"].as_bool().unwrap_or(false) { "x" } else { " " };
                let key = t["key"].as_str().unwrap_or("");
                let text = t["text"].as_str().unwrap_or("");
                let src = t["source_label"].as_str().unwrap_or("");
                let prio_tag = match t["priority"].as_str() {
                    Some("high") => " [HIGH]",
                    Some("low") => " [LOW]",
                    _ => "",
                };
                let due_tag = t["due_date"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|d| format!(" [due: {d}]"))
                    .unwrap_or_default();
                out.push_str(&format!("- [{mark}] {key}{prio_tag}  {text}{due_tag}  ({src})\n"));
            }
            out.trim_end().to_owned()
        }
        "manage_task" => match val["action"].as_str() {
            Some("add") => format!(
                "Added task {} — {}",
                val["key"].as_str().unwrap_or(""),
                val["task"]["text"].as_str().unwrap_or("")
            ),
            _ if val["status"] == "pending_approval" => format!(
                "No task changed. Review the request in Draftr.\nMeeting: {} ({})\nTask: {}\nRequested: {} → {}",
                val["meeting_title"].as_str().unwrap_or(""),
                val["meeting_date"].as_str().unwrap_or(""),
                val["task_text"].as_str().unwrap_or(""),
                if val["current_done"].as_bool() == Some(true) { "Done" } else { "Open" },
                if val["desired_done"].as_bool() == Some(true) { "Done" } else { "Open" },
            ),
            _ if val["status"] == "already_in_requested_state" =>
                "No task changed. It is already in the requested state.".into(),
            Some("toggle") => format!(
                "Task {} is now {}",
                val["task_key"].as_str().unwrap_or(""),
                if val["done"].as_bool().unwrap_or(false) { "done" } else { "open" }
            ),
            _ => serde_json::to_string_pretty(val).unwrap_or_default(),
        },
        "scratchpad" => match val["action"].as_str() {
            Some("list") => {
                let rows = val["notes"].as_array().map(Vec::as_slice).unwrap_or(&[]);
                if rows.is_empty() {
                    return "No Scratchpad notes found.".into();
                }
                let mut out = String::new();
                for n in rows {
                    let id = n["id"].as_u64().unwrap_or(0);
                    let pin = if n["pinned"].as_bool().unwrap_or(false) { "*" } else { " " };
                    let title = n["title"].as_str().unwrap_or("Untitled");
                    let incomplete_tag = if n["incomplete"].as_bool().unwrap_or(false) {
                        " [Incomplete]"
                    } else {
                        ""
                    };
                    out.push_str(&format!("{pin}#{id}  {title}{incomplete_tag}\n"));
                }
                out.trim_end().to_owned()
            }
            Some("get") => {
                let incomplete_tag = if val["incomplete"].as_bool().unwrap_or(false) {
                    " [Incomplete]"
                } else {
                    ""
                };
                format!(
                    "# {}{incomplete_tag}\n\n{}",
                    val["title"].as_str().unwrap_or("Untitled"),
                    val["body"].as_str().unwrap_or("")
                )
                .trim_end()
                .to_owned()
            }
            Some("add") => format!(
                "Added Scratchpad note #{} — {}",
                val["id"].as_u64().unwrap_or(0),
                val["note"]["title"].as_str().unwrap_or("")
            ),
            _ => serde_json::to_string_pretty(val).unwrap_or_default(),
        },
        "get_insights" => {
            let mut out = format!(
                "Dictations: {} | Words: {} | Avg WPM: {} ({}) | Time saved: {} min | Streak: {}d (best {}d) | Fixes: {} | Meetings: {}",
                val["total_dictations"].as_u64().unwrap_or(0),
                val["total_words"].as_u64().unwrap_or(0),
                val["avg_wpm"],
                val["wpm_tier"].as_str().unwrap_or(""),
                val["time_saved_minutes"],
                val["current_streak_days"].as_u64().unwrap_or(0),
                val["longest_streak_days"].as_u64().unwrap_or(0),
                val["words_corrected"].as_u64().unwrap_or(0),
                val["meeting_count"].as_u64().unwrap_or(0),
            );
            if let Some(vp) = val.get("voice_profile") {
                out.push_str(&format!(
                    "\nVoice Archetype: {} — {} (Peak: {})",
                    vp["archetype"].as_str().unwrap_or(""),
                    vp["tagline"].as_str().unwrap_or(""),
                    vp["peak_label"].as_str().unwrap_or(""),
                ));
            }
            out
        }
        "manage_personalization" => match val["action"].as_str() {
            Some("list_dict") => {
                let rows = val["entries"].as_array().map(Vec::as_slice).unwrap_or(&[]);
                if rows.is_empty() {
                    return "Dictionary is empty.".into();
                }
                let mut out = String::new();
                for e in rows {
                    let wrong = e["wrong"].as_str().unwrap_or("");
                    let right = e["right"].as_str().unwrap_or("");
                    let hits = e["hits"].as_u64().unwrap_or(0);
                    if wrong.is_empty() {
                        out.push_str(&format!("- {right} (vocab)\n"));
                    } else {
                        out.push_str(&format!("- {wrong} -> {right} ({hits} hits)\n"));
                    }
                }
                out.trim_end().to_owned()
            }
            Some("add_dict") => format!(
                "Added dictionary entry #{}: '{}' -> '{}'",
                val["id"].as_u64().unwrap_or(0),
                val["entry"]["wrong"].as_str().unwrap_or(""),
                val["entry"]["right"].as_str().unwrap_or("")
            ),
            Some("list_snippets") => {
                let rows = val["snippets"].as_array().map(Vec::as_slice).unwrap_or(&[]);
                if rows.is_empty() {
                    return "No snippets configured.".into();
                }
                let mut out = String::new();
                for s in rows {
                    let trig = s["trigger"].as_str().unwrap_or("");
                    let exp = s["expansion"].as_str().unwrap_or("");
                    out.push_str(&format!("- {trig} => {exp}\n"));
                }
                out.trim_end().to_owned()
            }
            Some("add_snippet") => format!(
                "Added snippet '{}'",
                val["snippet"]["trigger"].as_str().unwrap_or("")
            ),
            Some("list_transforms") => {
                let rows = val["recipes"].as_array().map(Vec::as_slice).unwrap_or(&[]);
                let mut out = String::new();
                for r in rows {
                    let id = r["id"].as_str().unwrap_or("");
                    let name = r["name"].as_str().unwrap_or("");
                    let desc = r["description"].as_str().unwrap_or("");
                    out.push_str(&format!("- {id}  ({name}): {desc}\n"));
                }
                out.trim_end().to_owned()
            }
            Some("run_transform") => val["output"].as_str().unwrap_or("").to_owned(),
            _ => serde_json::to_string_pretty(val).unwrap_or_default(),
        },
        _ => serde_json::to_string_pretty(val).unwrap_or_default(),
    }
}

/// Execute parsed CLI arguments and return `(exit_code, stdout, stderr)`.
fn execute_cli(raw_args: &[String]) -> (i32, String, String) {
    let parsed = match parse_cli(raw_args) {
        Ok(p) => p,
        Err(err) => return (2, String::new(), format!("draftr-cli error: {err}\n")),
    };

    match parsed.action {
        ParsedAction::Help => (0, format!("{USAGE}\n"), String::new()),
        ParsedAction::Version => (
            0,
            format!("draftr-cli {}\n", env!("CARGO_PKG_VERSION")),
            String::new(),
        ),
        ParsedAction::McpConfig { client, exe_path } => {
            let raw_json = automation::mcp_client_config_json(&client, Path::new(&exe_path));
            (0, format!("{raw_json}\n"), String::new())
        }
        ParsedAction::Tool { name, args } => {
            let data_dir = parsed.global.data_dir.unwrap_or_else(storage::data_dir);
            let notify_gui = storage::normalized_paths_equal(&data_dir, &storage::data_dir());
            let ctx = AutomationContext {
                data_dir,
                allow_writes_override: parsed.global.allow_writes.then_some(true),
                allow_local_llm: false,
                notify_gui,
                caller_source: "cli".into(),
            };
            match automation::execute_tool(&ctx, name, &args) {
                Ok(val) => {
                    let out = if parsed.global.json {
                        serde_json::to_string_pretty(&val).unwrap_or_else(|_| "{}".into())
                    } else {
                        format_human(name, &val)
                    };
                    let stderr_note = if !parsed.global.json {
                        val.get("note")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(|n| format!("Note: {n}\n"))
                            .unwrap_or_default()
                    } else {
                        String::new()
                    };
                    (0, format!("{out}\n"), stderr_note)
                }
                Err(ToolError::InvalidParams(msg)) | Err(ToolError::UnknownTool(msg)) => {
                    (2, String::new(), format!("draftr-cli error: {msg}\n"))
                }
                Err(ToolError::Execution(msg)) => {
                    if parsed.global.json {
                        let err_json = serde_json::to_string_pretty(&json!({ "error": msg }))
                            .unwrap_or_else(|_| format!("{{\"error\":\"{msg}\"}}"));
                        (1, String::new(), format!("{err_json}\n"))
                    } else {
                        (1, String::new(), format!("draftr-cli error: {msg}\n"))
                    }
                }
            }
        }
    }
}

fn main() {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let (code, out, err) = execute_cli(&raw_args);
    if !out.is_empty() {
        print!("{out}");
    }
    if !err.is_empty() {
        eprint!("{err}");
    }
    if code != 0 {
        std::process::exit(code);
    }
}

#[cfg(test)]
mod cli_tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn sv(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    fn temp_dir(tag: &str) -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "draftr-cli-{tag}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn cli_arg_parser_handles_all_subcommands_global_flags_and_errors() {
        // Help & version
        let (code, out, _) = execute_cli(&sv(&["--help"]));
        assert_eq!(code, 0);
        assert!(out.contains("dictations search"));
        assert!(out.contains("mcp-config"));

        let (code, out, _) = execute_cli(&sv(&["--version"]));
        assert_eq!(code, 0);
        assert!(out.starts_with("draftr-cli "));

        // Global flags accepted anywhere
        let parsed = parse_cli(&sv(&[
            "dictations",
            "search",
            "vulkan",
            "budget",
            "--app",
            "Cursor",
            "--days",
            "7",
            "--limit",
            "5",
            "--json",
        ]))
        .unwrap();
        assert!(parsed.global.json);
        assert_eq!(
            parsed.action,
            ParsedAction::Tool {
                name: "search_dictations",
                args: json!({
                    "query": "vulkan budget",
                    "app": "Cursor",
                    "days": 7,
                    "limit": 5,
                }),
            }
        );

        let ask = parse_cli(&sv(&["meetings", "ask", "when", "do", "we", "ship?", "--id", "42"]))
            .unwrap();
        assert_eq!(
            ask.action,
            ParsedAction::Tool {
                name: "ask_meetings",
                args: json!({"question": "when do we ship?", "id": 42}),
            }
        );

        let tr = parse_cli(&sv(&[
            "transforms",
            "run",
            "make-concise",
            "--text",
            "um basically ship it",
        ]))
        .unwrap();
        assert_eq!(
            tr.action,
            ParsedAction::Tool {
                name: "manage_personalization",
                args: json!({
                    "action": "run_transform",
                    "recipe_id": "make-concise",
                    "text": "um basically ship it",
                }),
            }
        );

        // Unknown command / invalid flag -> exit code 2
        let (code, _, err) = execute_cli(&sv(&["bogus-cmd"]));
        assert_eq!(code, 2);
        assert!(err.contains("Unknown command"));

        let (code, _, err) = execute_cli(&sv(&["meetings", "get", "not-a-number"]));
        assert_eq!(code, 2);
        assert!(err.contains("Invalid meeting id"));
    }

    #[test]
    fn cli_rejects_reordered_legacy_and_replayed_checklist_keys_without_writing() {
        let dir = temp_dir("scratch-key");
        let profile = dir.to_string_lossy();
        let path = dir.join("scratchpad.json");
        std::fs::write(&path, r#"[{"id":1,"body":"- [ ] Alpha\n- [ ] Beta"}]"#).unwrap();
        let list = || {
            let (code, out, err) = execute_cli(&sv(&[
                "--data-dir", profile.as_ref(), "--json", "tasks", "list",
            ]));
            assert_eq!(code, 0, "{err}");
            serde_json::from_str::<Value>(&out).unwrap()["tasks"].clone()
        };
        let toggle = |key: &str| execute_cli(&sv(&[
            "--data-dir", profile.as_ref(), "--allow-writes", "--json", "tasks", "toggle", key,
        ]));
        let listed = list();
        assert_eq!(listed[0]["text"], "Alpha");
        let key = listed[0]["key"].as_str().unwrap();
        let moved = r#"[{"id":1,"body":"- [ ] Beta\n- [ ] Alpha"}]"#;
        std::fs::write(&path, moved).unwrap();
        for stale in [key, "scratch:1:0"] {
            let (code, _, err) = toggle(stale);
            assert_eq!(code, 1, "{err}");
            assert!(err.contains("Refresh"), "{err}");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), moved);
        }
        let fresh = list();
        assert_eq!(fresh[1]["text"], "Alpha");
        let new_key = fresh[1]["key"].as_str().unwrap();
        assert_eq!(toggle(new_key).0, 0);
        let saved = std::fs::read(&path).unwrap();
        assert_eq!(toggle(new_key).0, 1);
        assert_eq!(std::fs::read(&path).unwrap(), saved);
        let remaining = list();
        assert_eq!(remaining.as_array().unwrap().len(), 1);
        assert_eq!(remaining[0]["text"], "Beta");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn cli_meeting_task_requests_only_stage_reviews() {
        let dir = temp_dir("meeting-review");
        let profile = dir.to_string_lossy();
        let fixture = r#"[{"id":7,"ts":"2026-12-18 14:00","title":"Fictional review","duration_secs":10,"loopback_used":false,"transcript":"","summary":"","action_items":["Check captions"]}]"#;
        let path = dir.join("meetings.json");
        std::fs::write(&path, fixture).unwrap();
        let run = |action| execute_cli(&sv(&[
            "--data-dir", profile.as_ref(), "--allow-writes",
            "tasks", action, "meeting:7:0",
        ]));
        let (code, _, _) = run("set_done");
        assert_ne!(code, 0, "CLI override must not queue a meeting request while writes are off");
        assert!(automation::pending_meeting_task_proposal(&dir).unwrap().is_none());
        std::fs::write(dir.join("settings.json"), br#"{"mcp_allow_writes":true}"#).unwrap();
        let (code, out, err) = run("set_done");
        assert_eq!(code, 0, "{err}");
        assert!(out.contains("No task changed"));
        assert_ne!(run("toggle").0, 0);
        assert_ne!(run("approve").0, 0);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), fixture);
        assert!(automation::pending_meeting_task_proposal(&dir).unwrap().is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }


    #[test]
    fn cli_end_to_end_json_write_gate_and_mcp_config() {
        let dir = temp_dir("e2e");
        let dir_s = dir.to_string_lossy().into_owned();

        // Write command without --allow-writes fails with exit code 1 (read-only by default).
        let (code, _, err) = execute_cli(&sv(&[
            "--data-dir",
            &dir_s,
            "tasks",
            "add",
            "Blocked task",
            "--json",
        ]));
        assert_eq!(code, 1);
        assert!(err.contains("Writes are disabled"));

        // With --allow-writes, tasks add + list + toggle work cleanly in JSON mode.
        let (code, out, err) = execute_cli(&sv(&[
            "--data-dir",
            &dir_s,
            "--allow-writes",
            "--json",
            "tasks",
            "add",
            "Ship draftr-cli",
            "--priority",
            "high",
        ]));
        assert_eq!(code, 0, "stderr: {err}");
        let added: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(added["key"], "manual:1");

        let (code, out, _) = execute_cli(&sv(&[
            "--data-dir",
            &dir_s,
            "--json",
            "tasks",
            "list",
            "--status",
            "open",
        ]));
        assert_eq!(code, 0);
        let listed: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(listed["open_count"], 1);

        let (code, out, _) = execute_cli(&sv(&[
            "--data-dir",
            &dir_s,
            "--allow-writes",
            "tasks",
            "toggle",
            "manual:1",
        ]));
        assert_eq!(code, 0);
        assert!(out.contains("now done"));

        // Notes add + get + dict add + snippets add + transforms run
        let (code, out, _) = execute_cli(&sv(&[
            "--data-dir",
            &dir_s,
            "--allow-writes",
            "--json",
            "notes",
            "add",
            "--title",
            "CLI Note",
            "--body",
            "- [ ] Check output",
        ]));
        assert_eq!(code, 0);
        let note: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(note["id"], 1);

        let (code, out, _) = execute_cli(&sv(&[
            "--data-dir",
            &dir_s,
            "--allow-writes",
            "dict",
            "add",
            "--wrong",
            "draftrr",
            "--right",
            "Draftr",
        ]));
        assert_eq!(code, 0);
        assert!(out.contains("draftrr"));

        let (code, out, _) = execute_cli(&sv(&[
            "--data-dir",
            &dir_s,
            "--allow-writes",
            "snippets",
            "add",
            "--trigger",
            "my mail",
            "--expansion",
            "cam@example.com",
        ]));
        assert_eq!(code, 0);
        assert!(out.contains("my mail"));

        let (code, out, _) = execute_cli(&sv(&[
            "--data-dir",
            &dir_s,
            "transforms",
            "run",
            "make-concise",
            "--text",
            "Um, we might ship this today if QA signs off.",
        ]));
        assert_eq!(code, 0);
        assert_eq!(out.trim(), "We might ship this today if QA signs off.");

        // mcp-config works for all 4 clients and rejects unknown client with exit code 2.
        for client in ["claude", "cursor", "antigravity", "vscode"] {
            let (code, out, err) = execute_cli(&sv(&[
                "mcp-config",
                client,
                "--exe",
                r"C:\Tools\Draftr.exe",
            ]));
            assert_eq!(code, 0, "client {client}: {err}");
            let parsed: Value = serde_json::from_str(&out).unwrap();
            assert!(parsed.is_object());
        }
        let (code, _, _) = execute_cli(&sv(&["mcp-config", "unknown-client"]));
        assert_eq!(code, 2);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tasks_list_plain_text_shows_priority_and_due_date() {
        let dir = temp_dir("tasks-plain");
        let dir_s = dir.to_string_lossy().into_owned();
        let (code, _, err) = execute_cli(&sv(&[
            "--data-dir",
            &dir_s,
            "--allow-writes",
            "tasks",
            "add",
            "Ship v1.17",
            "--priority",
            "high",
            "--due",
            "2026-12-20",
        ]));
        assert_eq!(code, 0, "err: {err}");
        let (code, out, err) = execute_cli(&sv(&["--data-dir", &dir_s, "tasks", "list"]));
        assert_eq!(code, 0, "err: {err}");
        assert!(out.contains("[HIGH]"), "expected [HIGH] in: {out}");
        assert!(out.contains("[due: 2026-12-20]"), "expected [due: 2026-12-20] in: {out}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn f13_slice3_cli_parser_hardening_and_tier0_honesty() {
        let dir = temp_dir("f13-s3-cli");
        let dir_s = dir.to_string_lossy().into_owned();

        // 1. Empty --data-dir must fail with exit code 2 (never write to CWD).
        let (code, _, _) = execute_cli(&sv(&["--data-dir", "", "tasks", "list"]));
        assert_eq!(code, 2, "empty --data-dir must exit 2");

        // 2. --help inside --body value must be treated as the body value, not global --help.
        let (code, out, err) = execute_cli(&sv(&[
            "--data-dir",
            &dir_s,
            "--allow-writes",
            "notes",
            "add",
            "--title",
            "HelpFlagTest",
            "--body",
            "--help",
        ]));
        assert_eq!(code, 0, "notes add with --body --help must succeed: {err}");
        assert!(
            !out.contains("USAGE:"),
            "--body --help was hijacked as global --help: {out}"
        );

        // 3. Extra trailing positional args must fail with exit code 2.
        let (code, _, _) = execute_cli(&sv(&[
            "--data-dir",
            &dir_s,
            "--allow-writes",
            "dict",
            "add",
            "--right",
            "Draftr",
            "stray_extra",
        ]));
        assert_eq!(code, 2, "dict add must reject stray extra positional args");

        // 4. transforms run must run honest offline Tier-0 (no fake "Local AI failed" error, note on stderr).
        let (code, out, err) = execute_cli(&sv(&[
            "--data-dir",
            &dir_s,
            "transforms",
            "run",
            "prompt-engineer",
            "--text",
            "Draft text",
        ]));
        assert_eq!(code, 0);
        assert_eq!(out.trim(), "Draft text");
        assert!(
            !err.contains("Local AI failed"),
            "must not emit fake Local AI failed error: {err}"
        );
        assert!(
            !err.trim().is_empty(),
            "human mode must surface Tier-0 note to stderr when text is unchanged"
        );

        // 5. USAGE must not advertise removed rich_html format.
        assert!(!USAGE.contains("rich_html"));

        // 6. Alias value flags (--due-date, --key, --task-key) must not hijack their values as global flags.
        let (code, out, err) = execute_cli(&sv(&[
            "--data-dir",
            &dir_s,
            "--allow-writes",
            "tasks",
            "toggle",
            "--task-key",
            "--help",
        ]));
        assert_eq!(code, 1, "unknown task-key '--help' should reach tasks toggle NotFound (exit 1), not print USAGE: out={out} err={err}");
        assert!(err.contains("Task '--help' not found"), "expected task-not-found error, got: {err}");
        assert!(!out.contains("USAGE:"), "--task-key --help was hijacked as global --help");

        let (code, out, err) = execute_cli(&sv(&[
            "--data-dir",
            &dir_s,
            "--allow-writes",
            "tasks",
            "add",
            "Review",
            "--due-date",
            "--json",
        ]));
        assert_eq!(code, 0, "tasks add with --due-date --json must succeed as human output: out={out} err={err}");
        assert!(out.contains("Added task manual:"), "expected human add confirmation, got: {out}");
        assert!(!out.trim_start().starts_with('{'), "--due-date --json was hijacked as global --json");
        let (list_code, list_out, _) = execute_cli(&sv(&["--data-dir", &dir_s, "--json", "tasks", "list"]));
        assert_eq!(list_code, 0);
        assert!(list_out.contains(r#""due_date": "--json""#) || list_out.contains(r#""due_date":"--json""#), "due_date value '--json' should be stored literally: {list_out}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cli_human_output_surfaces_incomplete_tags_and_ask_review_notice() {
        let meetings_list = format_human(
            "list_meetings",
            &json!({
                "meetings": [
                    {"id": 1, "ts": "2026-12-01 10:00", "title": "Partial Sync", "open_action_items_count": 2, "incomplete": true},
                    {"id": 2, "ts": "2026-12-01 11:00", "title": "Full Sync", "open_action_items_count": 0, "incomplete": false}
                ]
            }),
        );
        assert!(meetings_list.contains("Partial Sync [Incomplete]"));
        assert!(!meetings_list.contains("Full Sync [Incomplete]"));

        let meeting_get = format_human(
            "get_meeting",
            &json!({"id": 1, "ts": "2026-12-01 10:00", "title": "Partial Sync", "incomplete": true, "summary": "Early summary"}),
        );
        assert!(meeting_get.starts_with("#1 Partial Sync (2026-12-01 10:00) [Incomplete]"));

        let ask_llm = format_human(
            "ask_meetings",
            &json!({
                "answer": "Ship Friday [02:05].",
                "review_notice": "Includes an incomplete transcript canceled before finishing. Review before sharing."
            }),
        );
        assert!(ask_llm.contains("Ship Friday [02:05]."));
        assert!(ask_llm.contains("Note: Includes an incomplete transcript canceled before finishing. Review before sharing."));

        // Extractive answer that already includes the review_notice must not duplicate it.
        let notice = "Includes an incomplete transcript canceled before finishing. Review before sharing.";
        let ask_extractive = format_human(
            "ask_meetings",
            &json!({
                "answer": format!("Top matching moments:\n- [02:05] Ship Friday\n\nNote: {notice}"),
                "review_notice": notice
            }),
        );
        assert_eq!(ask_extractive.matches(notice).count(), 1);

        let notes_list = format_human(
            "scratchpad",
            &json!({
                "action": "list",
                "notes": [
                    {"id": 10, "pinned": false, "title": "Partial Import", "incomplete": true},
                    {"id": 11, "pinned": true, "title": "Clean Note", "incomplete": false}
                ]
            }),
        );
        assert!(notes_list.contains("#10  Partial Import [Incomplete]"));
        assert!(!notes_list.contains("Clean Note [Incomplete]"));

        let note_get = format_human(
            "scratchpad",
            &json!({"action": "get", "id": 10, "title": "Partial Import", "incomplete": true, "body": "Opening lines"}),
        );
        assert!(note_get.starts_with("# Partial Import [Incomplete]"));
    }
}
