//! Silent pure-Rust stdio JSON-RPC 2.0 Model Context Protocol (MCP) server (`Draftr.exe mcp`).
//!
//! Designed to run cleanly under `SUBSYSTEM:WINDOWS` with piped stdin/stdout so MCP clients
//! (Claude Desktop, Cursor, Antigravity, VS Code) spawn `Draftr.exe mcp` with zero console window
//! flash. Never writes diagnostic noise to stdout — every line emitted to stdout is a strict
//! UTF-8 JSON-RPC 2.0 response object.

use crate::automation::{self, AutomationContext, ToolError};
use serde_json::{json, Value};
use std::io::{self, BufRead, BufReader, BufWriter, Write};

/// Maximum accepted single-line JSON-RPC payload size (4 MiB).
pub const MAX_MCP_LINE_BYTES: usize = 4 * 1024 * 1024;
/// Maximum serialized UTF-8 byte length of a single MCP tool response text payload (512 KiB).
pub const MAX_MCP_RESPONSE_TEXT_BYTES: usize = 512 * 1024;
/// Default MCP protocol version advertised during `initialize`.
pub const DEFAULT_PROTOCOL_VERSION: &str = "2024-11-05";

const JSONRPC_PARSE_ERROR: i64 = -32700;
const JSONRPC_INVALID_REQUEST: i64 = -32600;
const JSONRPC_METHOD_NOT_FOUND: i64 = -32601;
const JSONRPC_INVALID_PARAMS: i64 = -32602;
const JSONRPC_INTERNAL_ERROR: i64 = -32603;

#[derive(Debug)]
enum LineReadError {
    TooLarge,
    InvalidUtf8,
    Io(io::Error),
}

/// Read one `\n`-terminated UTF-8 line bounded strictly by `max_bytes` so oversized lines never
/// cause unbounded memory allocation. When a line exceeds `max_bytes`, drains the remainder of
/// that line cleanly up to the next `\n` (or EOF) and returns `Err(LineReadError::TooLarge)`.
fn read_bounded_line<R: BufRead>(
    reader: &mut R,
    max_bytes: usize,
) -> Result<Option<String>, LineReadError> {
    let mut buf: Vec<u8> = Vec::new();
    let mut overflowed = false;

    loop {
        let available = reader.fill_buf().map_err(LineReadError::Io)?;
        if available.is_empty() {
            if buf.is_empty() && !overflowed {
                return Ok(None);
            }
            break;
        }
        if let Some(nl) = available.iter().position(|&b| b == b'\n') {
            if !overflowed {
                let chunk = &available[..nl];
                if buf.len().saturating_add(chunk.len()) > max_bytes {
                    overflowed = true;
                    buf.clear();
                } else {
                    buf.extend_from_slice(chunk);
                }
            }
            reader.consume(nl + 1);
            break;
        } else {
            let len = available.len();
            if !overflowed {
                if buf.len().saturating_add(len) > max_bytes {
                    overflowed = true;
                    buf.clear();
                } else {
                    buf.extend_from_slice(available);
                }
            }
            reader.consume(len);
        }
    }

    if overflowed {
        return Err(LineReadError::TooLarge);
    }
    if buf.ends_with(b"\r") {
        buf.pop();
    }
    String::from_utf8(buf).map(Some).map_err(|_| LineReadError::InvalidUtf8)
}

fn jsonrpc_result(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    })
}

fn jsonrpc_error(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message.into(),
        }
    })
}

fn negotiate_protocol_version(params: Option<&Value>) -> String {
    let requested = params
        .and_then(|p| p.get("protocolVersion"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    match requested {
        "2024-11-05" | "2025-03-26" | "2025-06-18" => requested.to_owned(),
        _ => DEFAULT_PROTOCOL_VERSION.to_owned(),
    }
}

fn detect_mcp_version_skew_notice() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let name = exe.file_name()?.to_string_lossy().to_ascii_lowercase();
    if name.contains(".old") {
        return Some(
            "This Draftr MCP server is running an older executable image after a Draftr update. Restart your MCP client / IDE to pick up the newest Draftr version.".into(),
        );
    }
    None
}

fn cap_mcp_response_text(text: String) -> String {
    if text.len() <= MAX_MCP_RESPONSE_TEXT_BYTES {
        return text;
    }
    let mut cut = MAX_MCP_RESPONSE_TEXT_BYTES.saturating_sub(256);
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    json!({
        "truncated": true,
        "original_bytes": text.len(),
        "max_bytes": MAX_MCP_RESPONSE_TEXT_BYTES,
        "note": "MCP response exceeded 512 KiB safety cap; narrow your query or limit.",
        "preview": &text[..cut],
    })
    .to_string()
}

/// Process a single UTF-8 JSON-RPC 2.0 message line against `ctx`.
/// Returns `Some(response)` for requests and parse/protocol errors, or `None` for notifications
/// and blank keepalive lines.
pub fn handle_message(line: &str, ctx: &AutomationContext) -> Option<Value> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }

    let msg: Value = match serde_json::from_str(trimmed) {
        Ok(v) => v,
        Err(err) => {
            return Some(jsonrpc_error(
                Value::Null,
                JSONRPC_PARSE_ERROR,
                format!("Parse error: {err}"),
            ));
        }
    };

    let Some(obj) = msg.as_object() else {
        return Some(jsonrpc_error(
            Value::Null,
            JSONRPC_INVALID_REQUEST,
            "Invalid Request: expected JSON object.",
        ));
    };

    let id = obj.get("id").cloned();
    let is_notification = id.is_none();

    // JSON-RPC 2.0: notifications (no `id`) must NEVER emit any response, even if malformed.
    if is_notification {
        return None;
    }

    if obj.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Some(jsonrpc_error(
            id.unwrap_or(Value::Null),
            JSONRPC_INVALID_REQUEST,
            "Invalid Request: 'jsonrpc' must be \"2.0\".",
        ));
    }

    let Some(method) = obj.get("method").and_then(Value::as_str) else {
        return Some(jsonrpc_error(
            id.unwrap_or(Value::Null),
            JSONRPC_INVALID_REQUEST,
            "Invalid Request: missing string 'method'.",
        ));
    };

    let req_id = id.unwrap_or(Value::Null);
    let params = obj.get("params");

    match method {
        "initialize" => {
            let version = negotiate_protocol_version(params);
            let mut result = json!({
                "protocolVersion": version,
                "capabilities": {
                    "tools": {
                        "listChanged": false
                    }
                },
                "serverInfo": {
                    "name": "draftr",
                    "version": env!("CARGO_PKG_VERSION"),
                }
            });
            if let (Some(notice), Some(map)) =
                (detect_mcp_version_skew_notice(), result.as_object_mut())
            {
                map.insert("instructions".into(), Value::String(notice));
            }
            Some(jsonrpc_result(req_id, result))
        }
        "ping" => Some(jsonrpc_result(req_id, json!({}))),
        "tools/list" => Some(jsonrpc_result(
            req_id,
            json!({
                "tools": automation::mcp_tools_list(),
            }),
        )),
        "tools/call" => {
            let Some(p) = params.and_then(Value::as_object) else {
                return Some(jsonrpc_error(
                    req_id,
                    JSONRPC_INVALID_PARAMS,
                    "Invalid params: tools/call requires an object with 'name'.",
                ));
            };
            let Some(tool_name) = p.get("name").and_then(Value::as_str) else {
                return Some(jsonrpc_error(
                    req_id,
                    JSONRPC_INVALID_PARAMS,
                    "Invalid params: missing string 'name'.",
                ));
            };
            let arguments = match p.get("arguments") {
                None | Some(Value::Null) => json!({}),
                Some(v) if v.is_object() => v.clone(),
                Some(_) => {
                    return Some(jsonrpc_error(
                        req_id,
                        JSONRPC_INVALID_PARAMS,
                        "Invalid params: 'arguments' must be a JSON object.",
                    ));
                }
            };

            match automation::execute_tool(ctx, tool_name, &arguments) {
                Ok(payload) => {
                    let text = match serde_json::to_string_pretty(&payload) {
                        Ok(s) => s,
                        Err(err) => {
                            return Some(jsonrpc_error(
                                req_id,
                                JSONRPC_INTERNAL_ERROR,
                                format!("Internal serialization error: {err}"),
                            ));
                        }
                    };
                    let text = cap_mcp_response_text(text);
                    Some(jsonrpc_result(
                        req_id,
                        json!({
                            "content": [{
                                "type": "text",
                                "text": text,
                            }],
                            "isError": false,
                        }),
                    ))
                }
                Err(ToolError::UnknownTool(msg)) | Err(ToolError::InvalidParams(msg)) => {
                    Some(jsonrpc_error(req_id, JSONRPC_INVALID_PARAMS, msg))
                }
                Err(ToolError::Execution(msg)) => Some(jsonrpc_result(
                    req_id,
                    json!({
                        "content": [{
                            "type": "text",
                            "text": msg,
                        }],
                        "isError": true,
                    }),
                )),
            }
        }
        other => Some(jsonrpc_error(
            req_id,
            JSONRPC_METHOD_NOT_FOUND,
            format!("Method not found: {other}"),
        )),
    }
}

/// Run the line-delimited JSON-RPC 2.0 MCP loop on arbitrary `BufRead` / `Write` streams.
pub fn run_loop<R: BufRead, W: Write>(
    mut reader: R,
    mut writer: W,
    ctx: &AutomationContext,
) -> io::Result<()> {
    run_loop_with_limit(&mut reader, &mut writer, ctx, MAX_MCP_LINE_BYTES)
}

fn run_loop_with_limit<R: BufRead, W: Write>(
    reader: &mut R,
    writer: &mut W,
    ctx: &AutomationContext,
    max_line_bytes: usize,
) -> io::Result<()> {
    loop {
        let response = match read_bounded_line(reader, max_line_bytes) {
            Ok(None) => break,
            Ok(Some(line)) => handle_message(&line, ctx),
            Err(LineReadError::TooLarge) => Some(jsonrpc_error(
                Value::Null,
                JSONRPC_PARSE_ERROR,
                format!("Request exceeds maximum line size ({max_line_bytes} bytes)."),
            )),
            Err(LineReadError::InvalidUtf8) => Some(jsonrpc_error(
                Value::Null,
                JSONRPC_PARSE_ERROR,
                "Invalid UTF-8 byte sequence in JSON-RPC request.",
            )),
            Err(LineReadError::Io(err)) => return Err(err),
        };

        if let Some(resp) = response {
            serde_json::to_writer(&mut *writer, &resp)
                .map_err(|e| io::Error::other(format!("serialize MCP response: {e}")))?;
            writer.write_all(b"\n")?;
            writer.flush()?;
        }
    }
    Ok(())
}

struct McpLlmShutdownGuard;

impl Drop for McpLlmShutdownGuard {
    fn drop(&mut self) {
        crate::local_llm::supervisor().shutdown_blocking();
    }
}

/// Entrypoint for `Draftr.exe mcp`. Runs headless over stdin/stdout and returns a process exit code.
pub fn run_stdio_server() -> i32 {
    let _llm_guard = McpLlmShutdownGuard;
    let ctx = AutomationContext::default_mcp();
    let stdin = io::stdin();
    let stdout = io::stdout();
    let reader = BufReader::new(stdin.lock());
    let writer = BufWriter::new(stdout.lock());
    match run_loop(reader, writer, &ctx) {
        Ok(()) => 0,
        Err(err) if err.kind() == io::ErrorKind::BrokenPipe => 0,
        Err(_) => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn temp_dir(tag: &str) -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "draftr-mcp-{tag}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn mcp_handshake_tools_list_ping_and_tools_call_succeed() {
        let dir = temp_dir("handshake");
        let ctx = AutomationContext::for_dir(dir.clone(), Some(true));

        let input = concat!(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}"#,
            "\n",
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/list"}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"manage_task","arguments":{"action":"add","text":"Test MCP task"}}}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"list_tasks","arguments":{"status":"open"}}}"#,
            "\n"
        );

        let mut output = Vec::new();
        run_loop(Cursor::new(input.as_bytes()), &mut output, &ctx).unwrap();

        let lines: Vec<Value> = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap())
            .collect();
        // Notification produces zero responses -> 5 responses for ids 1..=5.
        assert_eq!(lines.len(), 5);

        assert_eq!(lines[0]["id"], 1);
        assert_eq!(lines[0]["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(lines[0]["result"]["serverInfo"]["name"], "draftr");

        assert_eq!(lines[1]["id"], 2);
        assert_eq!(lines[1]["result"], json!({}));

        assert_eq!(lines[2]["id"], 3);
        assert_eq!(lines[2]["result"]["tools"].as_array().unwrap().len(), 10);

        assert_eq!(lines[3]["id"], 4);
        assert_eq!(lines[3]["result"]["isError"], false);
        let added_text = lines[3]["result"]["content"][0]["text"].as_str().unwrap();
        let added_json: Value = serde_json::from_str(added_text).unwrap();
        assert_eq!(added_json["key"], "manual:1");

        assert_eq!(lines[4]["id"], 5);
        assert_eq!(lines[4]["result"]["isError"], false);
        let listed_text = lines[4]["result"]["content"][0]["text"].as_str().unwrap();
        let listed_json: Value = serde_json::from_str(listed_text).unwrap();
        assert_eq!(listed_json["open_count"], 1);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mcp_batch_requires_consent_and_only_stages_edits() {
        let dir = temp_dir("batch-review");
        let ctx = AutomationContext::for_dir(dir.clone(), Some(true));
        let meetings = [7, 8].map(|id| json!({
            "id":id,"ts":"2026-12-18 14:00","title":"Review","duration_secs":10,
            "loopback_used":false,"transcript":"","summary":"","action_items":["Check captions"]
        }));
        let raw = serde_json::to_vec(&meetings).unwrap();
        let path = dir.join("meetings.json");
        std::fs::write(&path, &raw).unwrap();
        let call = |args: Value| handle_message(&json!({
            "jsonrpc":"2.0","id":1,"method":"tools/call",
            "params":{"name":"manage_task","arguments":args}
        }).to_string(), &ctx).unwrap();
        let changes = [7, 8].map(|id| json!({
            "task_key":format!("meeting:{id}:0"), "action":"set_done"
        }));
        let args = json!({"action":"batch","changes":changes});
        assert_eq!(call(args.clone())["result"]["isError"], true);
        std::fs::write(dir.join("settings.json"), br#"{"mcp_allow_writes":true}"#).unwrap();
        for bad in [
            json!({"action":"batch","changes":changes,"approve":true}),
            json!({"action":"add","text":"Unexpected","changes":changes}),
            json!({"action":"set_done","task_key":"meeting:7:0","changes":changes}),
            json!({"action":"batch"}),
        ] {
            assert_eq!(call(bad)["error"]["code"], JSONRPC_INVALID_PARAMS);
        }
        assert!(!dir.join("tasks.json").exists());
        assert!(crate::automation::pending_meeting_task_proposal(&dir).unwrap().is_none());
        let response = call(args);
        let result: Value = serde_json::from_str(
            response["result"]["content"][0]["text"].as_str().unwrap(),
        ).unwrap();
        assert_eq!(result["status"], "pending_approval");
        assert_eq!(result["task_changed"], false);
        assert_eq!(result["meeting_count"], 2);
        assert_eq!(std::fs::read(path).unwrap(), raw);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn mcp_checklist_key_expires_on_insertion_and_successful_use() {
        let dir = temp_dir("scratch-key");
        let ctx = AutomationContext::for_dir(dir.clone(), None);
        let path = dir.join("scratchpad.json");
        std::fs::write(&path, r#"[{"id":1,"body":"- [ ] First"}]"#).unwrap();
        std::fs::write(dir.join("settings.json"), br#"{"mcp_allow_writes":true}"#).unwrap();
        let call = |name: &str, args: Value| {
            handle_message(&json!({
                "jsonrpc":"2.0", "id":1, "method":"tools/call",
                "params":{"name":name, "arguments":args}
            }).to_string(), &ctx).unwrap()["result"].clone()
        };
        let list = || {
            let result = call("list_tasks", json!({"source":"scratchpad"}));
            serde_json::from_str::<Value>(result["content"][0]["text"].as_str().unwrap()).unwrap()
        };
        let toggle = |key: &Value| call("manage_task", json!({"action":"toggle", "task_key":key}));
        let initial = list();
        let changed = r#"[{"id":1,"body":"- [ ] Inserted\n- [ ] First"}]"#;
        std::fs::write(&path, changed).unwrap();
        let stale = toggle(&initial["tasks"][0]["key"]);
        assert_eq!(stale["isError"], true);
        assert!(stale["content"][0]["text"].as_str().unwrap().contains("Refresh"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), changed);
        let current = list();
        let key = &current["tasks"][1]["key"];
        assert_eq!(toggle(key)["isError"], false);
        assert_eq!(toggle(key)["isError"], true);
        let remaining = list();
        assert_eq!(remaining["open_count"], 1);
        assert_eq!(remaining["tasks"][0]["text"], "Inserted");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn mcp_meeting_task_requests_do_not_apply_or_list_an_approval_tool() {
        let dir = temp_dir("meeting-review");
        let ctx = AutomationContext::for_dir(dir.clone(), Some(true));
        let fixture = r#"[{"id":7,"ts":"2026-12-18 14:00","title":"Fictional review","duration_secs":10,"loopback_used":false,"transcript":"","summary":"","action_items":["Check captions"]}]"#;
        let path = dir.join("meetings.json");
        std::fs::write(&path, fixture).unwrap();

        let request = |action: &str| {
            handle_message(&json!({
                "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": {"name": "manage_task", "arguments": {
                    "action": action, "task_key": "meeting:7:0"
                }}
            }).to_string(), &ctx).unwrap()
        };
        let tools = handle_message(
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
            &ctx,
        ).unwrap();
        let names = tools["result"]["tools"].as_array().unwrap();
        assert!(!names.iter().any(|tool| tool["name"].as_str().unwrap().contains("approve")));
        let manage = names.iter().find(|tool| tool["name"] == "manage_task").unwrap();
        assert_eq!(
            manage["inputSchema"]["properties"]["action"]["enum"],
            json!(["add", "toggle", "set_done", "set_open", "batch"])
        );

        let disabled = request("set_done");
        assert_eq!(disabled["result"]["isError"], true);
        assert!(crate::automation::pending_meeting_task_proposal(&dir).unwrap().is_none());
        std::fs::write(dir.join("settings.json"), br#"{"mcp_allow_writes":true}"#).unwrap();
        let proposed = request("set_done");
        assert_eq!(proposed["result"]["isError"], false);
        let content: Value = serde_json::from_str(
            proposed["result"]["content"][0]["text"].as_str().unwrap(),
        ).unwrap();
        assert_eq!(content["status"], "pending_approval");
        assert_eq!(content["task_changed"], false);
        assert_eq!(request("toggle")["error"]["code"], JSONRPC_INVALID_PARAMS);
        assert_eq!(request("approve")["error"]["code"], JSONRPC_INVALID_PARAMS);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), fixture);
        assert!(crate::automation::pending_meeting_task_proposal(&dir).unwrap().is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }


    #[test]
    fn mcp_enforces_write_gate_error_codes_utf8_and_line_size_bounds() {
        let dir = temp_dir("errors");
        // Default read-only mode (mcp_allow_writes = false).
        let ctx = AutomationContext::for_dir(dir.clone(), None);

        // Write tool in read-only mode returns MCP tool result with isError: true.
        let write_resp = handle_message(
            r#"{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"manage_task","arguments":{"action":"add","text":"Blocked"}}}"#,
            &ctx,
        )
        .unwrap();
        assert_eq!(write_resp["result"]["isError"], true);
        assert!(write_resp["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Writes are disabled"));

        // Parse error -> -32700
        let parse_err = handle_message("{not valid json", &ctx).unwrap();
        assert_eq!(parse_err["error"]["code"], JSONRPC_PARSE_ERROR);

        // Method not found -> -32601
        let method_err =
            handle_message(r#"{"jsonrpc":"2.0","id":11,"method":"resources/list"}"#, &ctx)
                .unwrap();
        assert_eq!(method_err["error"]["code"], JSONRPC_METHOD_NOT_FOUND);

        // Invalid params (unknown tool / bad args) -> -32602
        let unknown_tool = handle_message(
            r#"{"jsonrpc":"2.0","id":12,"method":"tools/call","params":{"name":"delete_everything","arguments":{}}}"#,
            &ctx,
        )
        .unwrap();
        assert_eq!(unknown_tool["error"]["code"], JSONRPC_INVALID_PARAMS);

        // Oversized line & invalid UTF-8 are rejected safely with -32700 and stream recovers on next line.
        let mut wire = Vec::new();
        wire.extend_from_slice(&vec![b'a'; 256]); // exceeds test limit 128 bytes
        wire.push(b'\n');
        wire.extend_from_slice(&[0xff, 0xfe, b'\n']); // invalid UTF-8
        wire.extend_from_slice(br#"{"jsonrpc":"2.0","id":99,"method":"ping"}"#);
        wire.push(b'\n');

        let mut out = Vec::new();
        let mut reader = Cursor::new(wire);
        run_loop_with_limit(&mut reader, &mut out, &ctx, 128).unwrap();

        let responses: Vec<Value> = String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap())
            .collect();
        assert_eq!(responses.len(), 3);
        assert_eq!(responses[0]["error"]["code"], JSONRPC_PARSE_ERROR);
        assert_eq!(responses[1]["error"]["code"], JSONRPC_PARSE_ERROR);
        assert_eq!(responses[2]["id"], 99);
        assert_eq!(responses[2]["result"], json!({}));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn f13_slice2_notification_bad_jsonrpc_returns_none() {
        let dir = temp_dir("f13_s2_notif");
        let ctx = AutomationContext::for_dir(dir.clone(), Some(false));
        let resp = handle_message(r#"{"jsonrpc":"1.0","method":"notifications/test"}"#, &ctx);
        assert!(
            resp.is_none(),
            "JSON-RPC notifications (no id) must never emit an error response, got: {resp:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
