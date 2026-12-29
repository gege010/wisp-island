//! What the coding agents on this PC are doing right now, read from the small
//! status files they keep themselves. Nothing has to be installed or
//! connected: Claude Code writes one file per open session with "busy" or
//! "idle", and Codex appends to a session log that also holds its quota.
//!
//! Only the state, the session's name or folder, and the quota numbers are
//! used. Conversations are never kept, and sign-in files are never opened.

use std::io::{BufRead, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::agents::Home;
use crate::pulse::Snapshot;

/// Agent Pulse slots (see `pulse::SOURCES`).
pub const CODEX: usize = 0;
pub const CLAUDE: usize = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub slot: usize,
    pub id: String,
    /// The session's title, or its folder.
    pub name: String,
    pub busy: bool,
    /// It asked something and cannot go on without the person.
    pub waiting: bool,
    /// Its process, or 0 when only a log tells about it.
    pub pid: u32,
    /// Unix seconds when the state last changed.
    pub since: u64,
}

fn secs(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn folder_name(cwd: &str) -> String {
    cwd.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or("").chars().take(60).collect()
}

/// Open Claude Code sessions, in the terminal, an IDE or the desktop app.
fn claude(h: &Home, alive: &dyn Fn(u32) -> bool) -> Vec<Session> {
    let Ok(rd) = std::fs::read_dir(h.home.join(".claude").join("sessions")) else { return Vec::new() };
    rd.flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| {
            if e.metadata().ok()?.len() > 64 * 1024 {
                return None;
            }
            claude_session(&serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok()?, alive)
        })
        .collect()
}

fn claude_session(v: &Value, alive: &dyn Fn(u32) -> bool) -> Option<Session> {
    let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("");
    if s("kind") != "interactive" || !alive(v.get("pid")?.as_u64()? as u32) {
        return None;
    }
    let name = if s("name").is_empty() { folder_name(s("cwd")) } else { s("name").chars().take(60).collect() };
    let at = ["statusUpdatedAt", "updatedAt", "startedAt"].iter().find_map(|k| v.get(*k).and_then(Value::as_u64)).unwrap_or(0);
    Some(Session { slot: CLAUDE, id: s("sessionId").to_string(), name, busy: s("status") == "busy", waiting: s("status") == "waiting", pid: v.get("pid")?.as_u64()? as u32, since: at / 1000 })
}

/// One Codex session log, parsed again only when it has grown.
struct Log {
    path: PathBuf,
    len: u64,
    session: Option<Session>,
    quota: Option<Snapshot>,
}

/// How long a Codex log may be silent before its session counts as closed.
const CODEX_QUIET: Duration = Duration::from_secs(20 * 60);
/// The end of a log holds the newest events. A little is read first, and more
/// only when long tool output pushed them further up.
const TAILS: [u64; 2] = [48 * 1024, 512 * 1024];

#[derive(Default)]
pub struct Watcher {
    logs: Vec<Log>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub sessions: Vec<Session>,
    /// The newest quota in Codex's own logs.
    pub codex_quota: Option<Snapshot>,
}

impl Watcher {
    pub fn scan(&mut self, h: &Home, alive: &dyn Fn(u32) -> bool) -> Report {
        let mut sessions = claude(h, alive);
        let codex_quota = self.codex(h, &mut sessions);
        // Working sessions first, then the most recent.
        sessions.sort_by_key(|s| (!s.waiting, !s.busy, std::cmp::Reverse(s.since)));
        Report { sessions, codex_quota }
    }

    fn codex(&mut self, h: &Home, out: &mut Vec<Session>) -> Option<Snapshot> {
        let now = SystemTime::now();
        let mut files: Vec<(SystemTime, u64, PathBuf)> = newest_days(&h.home.join(".codex").join("sessions"), 2)
            .iter()
            .filter_map(|d| std::fs::read_dir(d).ok())
            .flat_map(|rd| rd.flatten())
            .filter(|e| e.path().extension().is_some_and(|x| x == "jsonl"))
            .filter_map(|e| {
                let m = e.metadata().ok()?;
                Some((m.modified().ok()?, m.len(), e.path()))
            })
            .collect();
        files.sort_by(|a, b| b.0.cmp(&a.0));
        files.truncate(8);
        let mut logs = Vec::with_capacity(files.len());
        for (at, len, path) in files {
            let old = self.logs.iter().position(|l| l.path == path && l.len == len).map(|i| self.logs.swap_remove(i));
            let log = old.unwrap_or_else(|| {
                let (session, quota) = codex_log(&path, len, secs(at)).unwrap_or_default();
                Log { path, len, session, quota }
            });
            if now.duration_since(at).unwrap_or_default() < CODEX_QUIET {
                out.extend(log.session.clone());
            }
            logs.push(log);
        }
        self.logs = logs;
        self.logs.iter().filter_map(|l| l.quota.clone()).max_by_key(|q| q.updated_at)
    }
}

/// The newest `n` day folders under `sessions/<year>/<month>/<day>`.
fn newest_days(root: &Path, n: usize) -> Vec<PathBuf> {
    let sub = |p: &Path| -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        v.sort();
        v.reverse();
        v
    };
    let mut out = Vec::new();
    for y in sub(root) {
        for m in sub(&y) {
            for d in sub(&m) {
                out.push(d);
                if out.len() == n {
                    return out;
                }
            }
        }
    }
    out
}

fn codex_log(path: &Path, len: u64, modified: u64) -> Option<(Option<Session>, Option<Snapshot>)> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut first = String::new();
    std::io::BufReader::new((&mut f).take(512 * 1024)).read_line(&mut first).ok()?;
    let mut out = None;
    for size in TAILS {
        f.seek(SeekFrom::Start(len.saturating_sub(size))).ok()?;
        let mut tail = Vec::new();
        (&mut f).take(size).read_to_end(&mut tail).ok()?;
        let (session, quota, sure) = codex_parse(&first, &String::from_utf8_lossy(&tail), modified);
        out = Some((session, quota));
        if sure || len <= size {
            break;
        }
    }
    out
}

/// Reads the state and quota from a log's first line and its end. The last
/// value tells whether both were really found there.
fn codex_parse(first: &str, tail: &str, modified: u64) -> (Option<Session>, Option<Snapshot>, bool) {
    let (mut busy, mut quota) = (None, None);
    for line in tail.lines().rev() {
        // Look before parsing: most lines are long and of no interest.
        let task = line.contains("\"task_started\"") || line.contains("\"task_complete\"") || line.contains("\"turn_aborted\"");
        let limits = quota.is_none() && line.contains("\"rate_limits\"");
        if !(task && busy.is_none() || limits) {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        let Some(p) = v.get("payload") else { continue };
        match p.get("type").and_then(Value::as_str) {
            Some("task_started") => busy = busy.or(Some(true)),
            Some("task_complete" | "turn_aborted") => busy = busy.or(Some(false)),
            Some("token_count") if quota.is_none() => {
                let id = p.pointer("/rate_limits/limit_id").and_then(Value::as_str).unwrap_or("codex");
                if id == "codex" {
                    let at = v.get("timestamp").and_then(Value::as_str).and_then(crate::pulse::iso_time).unwrap_or(modified);
                    quota = crate::pulse::parse(CODEX, p, at);
                }
            }
            _ => {}
        }
        if busy.is_some() && quota.is_some() {
            break;
        }
    }
    let sure = busy.is_some() && quota.is_some();
    let session = serde_json::from_str::<Value>(first).ok().and_then(|v| {
        let p = v.get("payload")?;
        // Helper agents run inside another session; only that one is shown.
        if p.get("parent_thread_id").is_some_and(|x| !x.is_null()) {
            return None;
        }
        let id = p.get("id").and_then(Value::as_str)?.to_string();
        Some(Session { slot: CODEX, id, name: folder_name(p.get("cwd").and_then(Value::as_str).unwrap_or("")), busy: busy.unwrap_or(true), waiting: false, pid: 0, since: modified })
    });
    (session, quota, sure)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn claude_sessions() {
        let v = json!({"pid": 7, "kind": "interactive", "sessionId": "a", "cwd": "C:\\G\\Wisp", "status": "busy", "statusUpdatedAt": 5000});
        let s = claude_session(&v, &|p| p == 7).unwrap();
        assert_eq!((s.name.as_str(), s.busy, s.since), ("Wisp", true, 5));
        assert!(claude_session(&v, &|_| false).is_none(), "the program has ended");
        assert!(claude_session(&json!({"pid": 7, "kind": "print"}), &|_| true).is_none());
    }

    #[test]
    fn codex_state_and_quota() {
        let meta = json!({"type": "session_meta", "payload": {"id": "x", "cwd": "C:\\G\\Hush"}}).to_string();
        let start = json!({"type": "event_msg", "payload": {"type": "task_started"}}).to_string();
        let count = json!({"timestamp": "2026-12-27T10:53:05.711Z", "type": "event_msg", "payload": {"type": "token_count",
            "rate_limits": {"limit_id": "codex", "primary": {"used_percent": 59.0, "window_minutes": 300, "resets_at": 1798382539u64}}}}).to_string();
        let done = json!({"type": "event_msg", "payload": {"type": "task_complete"}}).to_string();
        let (s, q, sure) = codex_parse(&meta, &format!("cut off line\n{start}\n{count}\n"), 9);
        assert!(sure && s.unwrap().busy);
        let q = q.unwrap();
        assert_eq!((q.windows[0].label.as_str(), q.windows[0].left, q.updated_at), ("5h", 41, 1_798_368_785));
        let (s, ..) = codex_parse(&meta, &format!("{start}\n{count}\n{done}\n"), 9);
        let s = s.unwrap();
        assert_eq!((s.name.as_str(), s.busy), ("Hush", false));
        let child = json!({"payload": {"id": "y", "cwd": "z", "parent_thread_id": "x"}}).to_string();
        assert!(codex_parse(&child, &start, 9).0.is_none());
    }
}
