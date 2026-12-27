//! Finding the coding agents installed on this PC and connecting them to Wisp
//! in one click. Every change to another app's config is described first,
//! backed up once (`<file>.wisp-backup`), and can be undone. Sign-in files
//! are never read.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    ClaudeCode,
    Codex,
    Gemini,
    Cursor,
    ClaudeDesktop,
}

pub const KINDS: [Kind; 5] = [Kind::ClaudeCode, Kind::Codex, Kind::Gemini, Kind::Cursor, Kind::ClaudeDesktop];

/// Where the per-user folders are; injected so tests can use a temp folder.
#[derive(Clone, Debug)]
pub struct Home {
    pub home: PathBuf,
    /// %APPDATA% (Roaming).
    pub appdata: PathBuf,
}

impl Home {
    pub fn from_env() -> Option<Self> {
        let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
        let home = PathBuf::from(home);
        let appdata = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| home.join("AppData").join("Roaming"));
        Some(Self { home, appdata })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Agent {
    pub kind: Kind,
    pub found: bool,
    /// Wisp's MCP server is in this agent's config.
    pub mcp: bool,
    /// Claude Code only: Some(true) when its status line feeds Agent Pulse.
    /// Some(false) otherwise.
    pub status_line: Option<bool>,
    /// Claude Code has a status line of its own, which Wisp leaves alone.
    pub foreign_status: bool,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::ClaudeCode => "Claude Code",
            Kind::Codex => "Codex",
            Kind::Gemini => "Gemini CLI",
            Kind::Cursor => "Cursor",
            Kind::ClaudeDesktop => "Claude Desktop",
        }
    }

    /// The folder whose presence means the agent is installed.
    fn marker(self, h: &Home) -> PathBuf {
        match self {
            Kind::ClaudeCode => h.home.join(".claude"),
            Kind::Codex => h.home.join(".codex"),
            Kind::Gemini => h.home.join(".gemini"),
            Kind::Cursor => h.home.join(".cursor"),
            Kind::ClaudeDesktop => h.appdata.join("Claude"),
        }
    }

    /// The config file that holds MCP servers.
    pub fn mcp_file(self, h: &Home) -> PathBuf {
        match self {
            Kind::ClaudeCode => h.home.join(".claude.json"),
            Kind::Codex => h.home.join(".codex").join("config.toml"),
            Kind::Gemini => h.home.join(".gemini").join("settings.json"),
            Kind::Cursor => h.home.join(".cursor").join("mcp.json"),
            Kind::ClaudeDesktop => h.appdata.join("Claude").join("claude_desktop_config.json"),
        }
    }
}

pub fn claude_settings(h: &Home) -> PathBuf {
    h.home.join(".claude").join("settings.json")
}

fn read_json(path: &Path) -> Option<Value> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn has_wisp_server(v: &Value) -> bool {
    v.get("mcpServers").and_then(|m| m.get("wisp")).is_some()
}

pub fn status_line_command(exe: &str) -> String {
    format!("\"{}\" --usage claude", exe.replace('\\', "/"))
}

fn is_ours(cmd: &str) -> bool {
    cmd.contains("--usage claude") && cmd.to_ascii_lowercase().contains("wisp")
}

pub fn detect(h: &Home) -> Vec<Agent> {
    KINDS
        .iter()
        .map(|&kind| {
            let found = kind.marker(h).is_dir();
            let file = kind.mcp_file(h);
            let mcp = match kind {
                Kind::Codex => std::fs::read_to_string(&file).map(|s| s.contains("[mcp_servers.wisp]")).unwrap_or(false),
                _ => read_json(&file).is_some_and(|v| has_wisp_server(&v)),
            };
            let status_line = (kind == Kind::ClaudeCode && found).then(|| claude_status_is_ours(h));
            let foreign_status = kind == Kind::ClaudeCode && claude_has_foreign_status_line(h);
            Agent { kind, found, mcp, status_line, foreign_status }
        })
        .collect()
}

fn claude_status_is_ours(h: &Home) -> bool {
    read_json(&claude_settings(h)).and_then(|v| v.pointer("/statusLine/command").and_then(Value::as_str).map(is_ours)).unwrap_or(false)
}

/// Claude Code already has a status line that is not Wisp's.
pub fn claude_has_foreign_status_line(h: &Home) -> bool {
    read_json(&claude_settings(h)).and_then(|v| v.pointer("/statusLine/command").and_then(Value::as_str).map(|c| !is_ours(c))).unwrap_or(false)
}

/// Copies the file once, before Wisp first changes it.
fn backup(path: &Path) -> Result<Option<PathBuf>, String> {
    if !path.is_file() {
        return Ok(None);
    }
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".wisp-backup");
    let b = path.with_file_name(name);
    if !b.exists() {
        std::fs::copy(path, &b).map_err(|e| format!("Could not back up {}: {e}", path.display()))?;
    }
    Ok(Some(b))
}

/// Applies `edit` to a JSON config; refuses files that are not plain JSON
/// (for example with comments) instead of rewriting them.
fn edit_json(path: &Path, edit: impl FnOnce(&mut Map<String, Value>) -> bool) -> Result<Option<PathBuf>, String> {
    let mut v = if path.is_file() {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        if bytes.iter().all(|b| b.is_ascii_whitespace()) {
            json!({})
        } else {
            serde_json::from_slice::<Value>(&bytes).map_err(|_| format!("{} is not plain JSON, so Wisp left it alone", path.display()))?
        }
    } else {
        json!({})
    };
    let Some(obj) = v.as_object_mut() else { return Err(format!("{} does not hold a JSON object", path.display())) };
    if !edit(obj) {
        return Ok(None);
    }
    let b = backup(path)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let mut out = serde_json::to_vec_pretty(&v).map_err(|e| e.to_string())?;
    out.push(b'\n');
    crate::config::write_atomic(path, &out).map_err(|e| e.to_string())?;
    Ok(b)
}

const TOML_START: &str = "# Added by Wisp: its MCP server. Remove this block to disconnect.";
const TOML_END: &str = "# End of the block added by Wisp.";

fn toml_string(s: &str) -> String {
    // A TOML literal string needs no escaping as long as it has no quote.
    if s.contains('\'') { format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")) } else { format!("'{s}'") }
}

/// What connecting will change, in a sentence, for the confirmation.
pub fn describe(kind: Kind, h: &Home) -> String {
    let file = kind.mcp_file(h);
    match kind {
        Kind::ClaudeCode => "Runs `claude mcp add --scope user wisp` so Claude Code can use Wisp's tools, and adds a status line to ~/.claude/settings.json (backed up first) so Agent Pulse shows Claude Code's quota.".into(),
        Kind::Codex => format!("Adds a [mcp_servers.wisp] block to {} (backed up first).", file.display()),
        _ => format!("Adds a \"wisp\" entry under mcpServers in {} (backed up first).", file.display()),
    }
}

/// Adds Wisp's MCP server by editing the agent's config file. Claude Code is
/// connected with its own CLI instead (see `claude_cli_args`), because its
/// file also holds the app's state.
pub fn connect_file(kind: Kind, h: &Home, exe: &str) -> Result<Option<PathBuf>, String> {
    let file = kind.mcp_file(h);
    match kind {
        Kind::Codex => {
            let text = std::fs::read_to_string(&file).unwrap_or_default();
            if text.contains("[mcp_servers.wisp]") {
                return Ok(None);
            }
            let b = backup(&file)?;
            let mut out = text.clone();
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(&format!("\n{TOML_START}\n[mcp_servers.wisp]\ncommand = {}\nargs = [\"--mcp\"]\n{TOML_END}\n", toml_string(exe)));
            if let Some(dir) = file.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            crate::config::write_atomic(&file, out.as_bytes()).map_err(|e| e.to_string())?;
            Ok(b)
        }
        Kind::ClaudeCode => Err("Claude Code is connected with its own command".into()),
        _ => edit_json(&file, |o| {
            let servers = o.entry("mcpServers").or_insert_with(|| json!({}));
            let Some(s) = servers.as_object_mut() else { return false };
            if s.contains_key("wisp") {
                return false;
            }
            s.insert("wisp".into(), json!({ "command": exe, "args": ["--mcp"] }));
            true
        }),
    }
}

/// Takes out only what Wisp added; the rest of the file stays as it is now.
pub fn disconnect_file(kind: Kind, h: &Home) -> Result<(), String> {
    let file = kind.mcp_file(h);
    match kind {
        Kind::Codex => {
            let Ok(text) = std::fs::read_to_string(&file) else { return Ok(()) };
            let (Some(a), Some(b)) = (text.find(TOML_START), text.find(TOML_END)) else {
                return if text.contains("[mcp_servers.wisp]") { Err(format!("Wisp's server in {} was not added by Wisp; remove it there", file.display())) } else { Ok(()) };
            };
            let mut end = b + TOML_END.len();
            if text[end..].starts_with('\n') {
                end += 1;
            }
            let mut start = a;
            if text[..start].ends_with("\n\n") {
                start -= 1;
            }
            let out = format!("{}{}", &text[..start], &text[end..]);
            crate::config::write_atomic(&file, out.as_bytes()).map_err(|e| e.to_string())
        }
        Kind::ClaudeCode => Err("Claude Code is disconnected with its own command".into()),
        _ => edit_json(&file, |o| o.get_mut("mcpServers").and_then(Value::as_object_mut).is_some_and(|s| s.remove("wisp").is_some())).map(|_| ()),
    }
}

/// Arguments for Claude Code's own CLI (documented `claude mcp add/remove`).
pub fn claude_cli_args(connect: bool, exe: &str) -> Vec<String> {
    if connect {
        ["mcp", "add", "--scope", "user", "wisp", "--", exe, "--mcp"].iter().map(|s| s.to_string()).collect()
    } else {
        ["mcp", "remove", "wisp", "--scope", "user"].iter().map(|s| s.to_string()).collect()
    }
}

/// Points Claude Code's status line at Wisp, unless it already has another one.
pub fn connect_status_line(h: &Home, exe: &str) -> Result<Option<PathBuf>, String> {
    if claude_has_foreign_status_line(h) {
        return Err("Claude Code already has a status line, so Wisp left it as it is".into());
    }
    let cmd = status_line_command(exe);
    edit_json(&claude_settings(h), |o| {
        if o.get("statusLine").and_then(|s| s.get("command")).and_then(Value::as_str).is_some_and(is_ours) {
            return false;
        }
        o.insert("statusLine".into(), json!({ "type": "command", "command": cmd }));
        true
    })
}

pub fn disconnect_status_line(h: &Home) -> Result<(), String> {
    edit_json(&claude_settings(h), |o| {
        if o.get("statusLine").and_then(|s| s.get("command")).and_then(Value::as_str).is_some_and(is_ours) {
            o.remove("statusLine");
            true
        } else {
            false
        }
    })
    .map(|_| ())
}

/// Finds a real codex.exe: on PATH, or inside the npm package's vendor folder.
pub fn find_codex(h: &Home, path_env: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
    if let Some(p) = path_env {
        for dir in std::env::split_paths(p) {
            let exe = dir.join("codex.exe");
            if exe.is_file() {
                return Some(exe);
            }
        }
    }
    let pkg = h.appdata.join("npm").join("node_modules").join("@openai").join("codex");
    find_named(&pkg, "codex.exe", 6)
}

fn find_named(dir: &Path, name: &str, depth: u32) -> Option<PathBuf> {
    if depth == 0 {
        return None;
    }
    let entries = std::fs::read_dir(dir).ok()?;
    let mut dirs = Vec::new();
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            dirs.push(p);
        } else if p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(name)) {
            return Some(p);
        }
    }
    dirs.sort();
    dirs.iter().find_map(|d| find_named(d, name, depth - 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_home() -> Home {
        let d = std::env::temp_dir().join(format!("wisp-agents-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("Roaming")).unwrap();
        Home { home: d.clone(), appdata: d.join("Roaming") }
    }

    #[test]
    fn json_agents_connect_and_undo() {
        let h = temp_home();
        std::fs::create_dir_all(h.home.join(".cursor")).unwrap();
        let file = Kind::Cursor.mcp_file(&h);
        std::fs::write(&file, r#"{"mcpServers":{"other":{"command":"x"}},"zeta":1,"alpha":2}"#).unwrap();
        let a = detect(&h);
        assert!(a.iter().any(|x| x.kind == Kind::Cursor && x.found && !x.mcp));
        assert!(!a.iter().find(|x| x.kind == Kind::Gemini).unwrap().found);
        let b = connect_file(Kind::Cursor, &h, r"C:\Tools\Wisp\wisp.exe").unwrap().unwrap();
        assert!(b.is_file());
        let v: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(v["mcpServers"]["wisp"]["args"][0], "--mcp");
        assert_eq!(v["mcpServers"]["other"]["command"], "x");
        // Key order is kept.
        let keys: Vec<&String> = v.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["mcpServers", "zeta", "alpha"]);
        assert!(detect(&h).iter().any(|x| x.kind == Kind::Cursor && x.mcp));
        disconnect_file(Kind::Cursor, &h).unwrap();
        let v: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert!(v["mcpServers"].get("wisp").is_none() && v["mcpServers"].get("other").is_some());
        // Files with comments are refused, not rewritten.
        std::fs::write(&file, "// note\n{}").unwrap();
        assert!(connect_file(Kind::Cursor, &h, "w").is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "// note\n{}");
        let _ = std::fs::remove_dir_all(&h.home);
    }

    #[test]
    fn codex_block_and_status_line() {
        let h = temp_home();
        std::fs::create_dir_all(h.home.join(".codex")).unwrap();
        let file = Kind::Codex.mcp_file(&h);
        std::fs::write(&file, "model = \"o3\"\n").unwrap();
        connect_file(Kind::Codex, &h, r"C:\Tools\Wisp\wisp.exe").unwrap();
        let t = std::fs::read_to_string(&file).unwrap();
        assert!(t.contains("[mcp_servers.wisp]\ncommand = 'C:\\Tools\\Wisp\\wisp.exe'"));
        disconnect_file(Kind::Codex, &h).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "model = \"o3\"\n");

        std::fs::create_dir_all(h.home.join(".claude")).unwrap();
        connect_status_line(&h, r"C:\Tools\Wisp\wisp.exe").unwrap();
        assert_eq!(detect(&h)[0].status_line, Some(true));
        disconnect_status_line(&h).unwrap();
        std::fs::write(claude_settings(&h), r#"{"statusLine":{"type":"command","command":"my-line.sh"}}"#).unwrap();
        assert!(connect_status_line(&h, "w").is_err());
        assert_eq!(detect(&h)[0].status_line, Some(false));
        let _ = std::fs::remove_dir_all(&h.home);
    }
}
