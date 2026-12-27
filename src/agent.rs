//! Messages from AI agents and scripts to the running island.
//!
//! The CLI and the MCP server never talk to the island directly. They drop a
//! small JSON file into `inbox/` and ping the island, which drains the folder
//! in order. That keeps both paths working even when the island starts later.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Command {
    /// Put a file on the phone transfer shelf.
    DropFile { path: String, message: Option<String>, open: bool },
    /// Add a text note to the transfer shelf.
    Note { text: String, title: Option<String> },
    /// Show a live activity with optional progress (0 to 100).
    Activity { title: String, detail: Option<String>, progress: Option<u8> },
    /// End the live activity, optionally with a final message.
    ClearActivity { message: Option<String> },
    /// Short banner on the island.
    Toast { title: String, body: String },
    /// Add an item to the Today to-do list; `at` is minutes after midnight.
    Todo { title: String, daily: bool, at: Option<i32> },
}

/// A command with the name of the agent that sent it, when it is known.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Message {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(flatten)]
    pub cmd: Command,
}

/// The agent talking to this MCP server; it introduces itself once.
static CLIENT: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

fn client() -> Option<String> {
    CLIENT.lock().ok().and_then(|c| c.clone())
}

/// A readable name for what an agent calls itself, such as "claude-code".
fn client_name(raw: &str) -> String {
    let r = raw.to_lowercase();
    for (key, name) in [("claude-code", "Claude Code"), ("claude", "Claude"), ("codex", "Codex"), ("gemini", "Gemini CLI"), ("cursor", "Cursor")] {
        if r.contains(key) {
            return name.into();
        }
    }
    clip(raw, 40)
}

fn inbox(dir: &Path) -> PathBuf {
    dir.join("inbox")
}

pub fn enqueue(dir: &Path, cmd: &Command) -> Result<(), String> {
    let folder = inbox(dir);
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let name = format!("{stamp:032}-{}.json", std::process::id());
    let tmp = folder.join(format!("{name}.part"));
    let msg = Message { from: client(), cmd: cmd.clone() };
    std::fs::write(&tmp, serde_json::to_vec(&msg).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, folder.join(name)).map_err(|e| e.to_string())
}

/// Reads and removes queued commands, oldest first. Broken files are dropped.
pub fn drain(dir: &Path) -> Vec<Message> {
    let Ok(rd) = std::fs::read_dir(inbox(dir)) else { return Vec::new() };
    let mut files: Vec<PathBuf> = rd
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    let mut out = Vec::new();
    for f in files.into_iter().take(64) {
        if let Ok(bytes) = std::fs::read(&f) {
            if bytes.len() <= 64 * 1024 {
                if let Ok(c) = serde_json::from_slice(&bytes) {
                    out.push(c);
                }
            }
        }
        let _ = std::fs::remove_file(&f);
    }
    out
}

fn clip(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

fn text_arg(args: &Value, key: &str) -> Option<String> {
    args.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(|s| clip(s, 2000))
}

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({ "name": name, "description": description, "inputSchema": { "type": "object", "properties": properties, "required": required } })
}

fn usage_window() -> Value {
    json!({ "type": "object", "properties": {
        "usedPercent": { "type": "number", "minimum": 0, "maximum": 100 },
        "windowDurationMins": { "type": "integer", "minimum": 1 },
        "resetsAt": { "type": "integer", "description": "Unix time in seconds" }
    }, "required": ["usedPercent"] })
}

pub fn tools() -> Vec<Value> {
    vec![
        tool("wisp_drop_file", "Put a local file on the Wisp phone transfer shelf so the user can download it on their phone.",
            json!({ "path": { "type": "string", "description": "Absolute path of an existing file" },
                    "message": { "type": "string" }, "open_transfer": { "type": "boolean" } }), &["path"]),
        tool("wisp_send_note", "Send a text note to the Wisp transfer shelf (readable on the phone).",
            json!({ "text": { "type": "string" }, "title": { "type": "string" } }), &["text"]),
        tool("wisp_set_activity", "Show a live activity on the island, for example a build with progress.",
            json!({ "title": { "type": "string" }, "detail": { "type": "string" }, "progress": { "type": "integer", "minimum": 0, "maximum": 100 } }), &["title"]),
        tool("wisp_clear_activity", "End the live activity, optionally with a final message.",
            json!({ "message": { "type": "string" } }), &[]),
        tool("wisp_toast", "Show a short banner on the island.",
            json!({ "title": { "type": "string" }, "body": { "type": "string" } }), &["body"]),
        tool("wisp_add_todo", "Add an item to the user's to-do list on the island, optionally with a reminder time (HH:MM, local) or repeating daily.",
            json!({ "title": { "type": "string" }, "at": { "type": "string", "description": "HH:MM" }, "daily": { "type": "boolean" } }), &["title"]),
        tool("wisp_report_usage", "Show this agent's own remaining quota in Agent Pulse (Custom slot). Send the percentage already used per window.",
            json!({ "primary": usage_window(), "secondary": usage_window(), "budget": usage_window() }), &[]),
        tool("wisp_read_usage", "Read the quota Wisp has cached for Codex, Claude Code and Custom, to pace long jobs. Read-only.",
            json!({}), &[]),
    ]
}

fn call(dir: &Path, name: &str, args: &Value) -> Result<String, String> {
    match name {
        "wisp_drop_file" => {
            let raw = text_arg(args, "path").ok_or("path is required")?;
            let p = Path::new(&raw);
            if !p.is_file() {
                return Err(format!("File not found: {raw}"));
            }
            let abs = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
            let shown = abs.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(raw.clone());
            enqueue(dir, &Command::DropFile {
                path: abs.to_string_lossy().into_owned(),
                message: text_arg(args, "message"),
                open: args.get("open_transfer").and_then(Value::as_bool).unwrap_or(false),
            })?;
            Ok(format!("Added '{shown}' to the Wisp transfer shelf."))
        }
        "wisp_send_note" => {
            let text = text_arg(args, "text").ok_or("text is required")?;
            enqueue(dir, &Command::Note { text, title: text_arg(args, "title") })?;
            Ok("Note sent to Wisp.".into())
        }
        "wisp_set_activity" => {
            let title = text_arg(args, "title").ok_or("title is required")?;
            let progress = args.get("progress").and_then(Value::as_u64).map(|p| p.min(100) as u8);
            enqueue(dir, &Command::Activity { title: title.clone(), detail: text_arg(args, "detail"), progress })?;
            Ok(format!("Live activity: {title}"))
        }
        "wisp_clear_activity" => {
            enqueue(dir, &Command::ClearActivity { message: text_arg(args, "message") })?;
            Ok("Live activity cleared.".into())
        }
        "wisp_toast" => {
            let body = text_arg(args, "body").ok_or("body is required")?;
            enqueue(dir, &Command::Toast { title: text_arg(args, "title").or_else(client).unwrap_or_else(|| "Agent".into()), body })?;
            Ok("Banner shown.".into())
        }
        "wisp_add_todo" => {
            let title = text_arg(args, "title").ok_or("title is required")?;
            let at = match text_arg(args, "at") {
                Some(t) => Some(crate::day::parse_hhmm(&t).ok_or("at must be HH:MM")?),
                None => None,
            };
            let daily = args.get("daily").and_then(Value::as_bool).unwrap_or(false);
            enqueue(dir, &Command::Todo { title, daily, at })?;
            Ok("Added to the to-do list.".into())
        }
        "wisp_report_usage" => {
            let mut body = serde_json::Map::new();
            for k in ["primary", "secondary", "budget"] {
                if let Some(v) = args.get(k) {
                    body.insert(k.into(), v.clone());
                }
            }
            let s = crate::pulse::store(dir, 2, &Value::Object(body))?;
            Ok(format!("Agent Pulse updated: {}", crate::pulse::status_line(&s)))
        }
        "wisp_read_usage" => {
            let lines = crate::pulse::describe_all(dir, crate::pulse::now(), crate::config::Settings::load(dir).pulse_alert);
            Ok(if lines.is_empty() { "No Agent Pulse data yet.".into() } else { lines.join("\n") })
        }
        _ => Err(format!("No tool named {name}")),
    }
}

/// Handles one JSON-RPC message. Notifications (no id) get no answer.
pub fn handle(dir: &Path, req: &Value) -> Option<Value> {
    let id = req.get("id")?.clone();
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
    let result = match method {
        "initialize" => {
            if let (Some(n), Ok(mut c)) = (req.pointer("/params/clientInfo/name").and_then(Value::as_str), CLIENT.lock()) {
                *c = Some(client_name(n));
            }
            json!({
            "protocolVersion": req.pointer("/params/protocolVersion").and_then(Value::as_str).unwrap_or("2024-11-05"),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "wisp", "version": env!("CARGO_PKG_VERSION") }
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tools() }),
        "tools/call" => {
            let name = req.pointer("/params/name").and_then(Value::as_str).unwrap_or("");
            let args = req.pointer("/params/arguments").cloned().unwrap_or(json!({}));
            match call(dir, name, &args) {
                Ok(text) => json!({ "content": [{ "type": "text", "text": text }] }),
                Err(text) => json!({ "isError": true, "content": [{ "type": "text", "text": text }] }),
            }
        }
        _ => return Some(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": format!("Unknown method: {method}") } })),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

pub fn serve_stdio(dir: &Path, notify: impl Fn()) -> std::io::Result<()> {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.len() > 1 << 20 || line.trim().is_empty() {
            continue;
        }
        let Ok(req) = serde_json::from_str::<Value>(&line) else { continue };
        let is_write = req.pointer("/params/name").and_then(Value::as_str).is_some_and(|n| n != "wisp_read_usage");
        if let Some(resp) = handle(dir, &req) {
            writeln!(out, "{resp}")?;
            out.flush()?;
        }
        if is_write {
            notify();
        }
    }
    Ok(())
}

pub fn mcp_config(exe: &str) -> String {
    serde_json::to_string_pretty(&json!({ "mcpServers": { "wisp": { "command": exe, "args": ["--mcp"] } } })).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_roundtrip() {
        let d = std::env::temp_dir().join(format!("wisp-agent-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("build.zip");
        std::fs::write(&f, b"x").unwrap();
        let rpc = |id: u64, method: &str, params: Value| handle(&d, &json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})).unwrap();
        assert_eq!(rpc(1, "initialize", json!({"clientInfo": {"name": "claude-code"}}))["result"]["serverInfo"]["name"], "wisp");
        assert_eq!(rpc(2, "tools/list", json!({}))["result"]["tools"].as_array().unwrap().len(), 8);
        let call = |id, name: &str, args: Value| rpc(id, "tools/call", json!({"name": name, "arguments": args}));
        assert!(call(3, "wisp_drop_file", json!({"path": f.to_string_lossy(), "open_transfer": true}))["result"]["isError"].is_null());
        assert_eq!(call(4, "wisp_drop_file", json!({"path": "/no/such"}))["result"]["isError"], true);
        assert!(call(5, "wisp_set_activity", json!({"title": "Build", "progress": 250}))["result"]["isError"].is_null());
        assert!(call(6, "wisp_toast", json!({"body": "Done"}))["result"]["isError"].is_null());
        assert_eq!(call(7, "wisp_report_usage", json!({"primary": {"usedPercent": 140}}))["result"]["isError"], true);
        assert!(call(8, "wisp_report_usage", json!({"primary": {"usedPercent": 25, "windowDurationMins": 300}}))["result"]["isError"].is_null());
        let read = call(9, "wisp_read_usage", json!({}));
        assert!(read["result"]["content"][0]["text"].as_str().unwrap().contains("5h 75% left"));
        assert!(handle(&d, &json!({"jsonrpc":"2.0","method":"notifications/initialized"})).is_none());
        let cmds = drain(&d);
        assert_eq!(cmds.len(), 3);
        assert!(matches!(cmds[0].cmd, Command::DropFile { open: true, .. }));
        assert!(matches!(cmds[1].cmd, Command::Activity { progress: Some(100), .. }));
        assert!(matches!(cmds[2].cmd, Command::Toast { .. }));
        assert_eq!(cmds[2].from.as_deref(), Some("Claude Code"));
        assert_eq!(client_name("codex-mcp-client"), "Codex");
        // A message from an older Wisp has no sender.
        assert_eq!(serde_json::from_str::<Message>(r#"{"kind":"toast","title":"a","body":"b"}"#).unwrap().from, None);
        assert!(drain(&d).is_empty());
        let _ = std::fs::remove_dir_all(d);
    }
}
