//! Agent Pulse: the remaining quota of coding agents, cached on disk.
//!
//! Three slots: Codex, Claude Code and Custom. Each slot holds the newest
//! snapshot as a tiny JSON file. Only labels, percentages and reset times are
//! stored; everything else in the input (prompts, paths, tokens) is dropped.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const SOURCES: [&str; 3] = ["Codex", "Claude Code", "Custom"];
pub const STALE_AFTER: u64 = 15 * 60;
const MAX_INPUT: usize = 1 << 20;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Window {
    pub label: String,
    pub left: u8,
    pub resets_at: Option<u64>,
    #[serde(default)]
    pub session_only: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Snapshot {
    pub updated_at: u64,
    pub windows: Vec<Window>,
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl Snapshot {
    pub fn is_empty(&self) -> bool {
        self.windows.is_empty()
    }
    pub fn fresh(&self, t: u64) -> bool {
        self.updated_at != 0 && self.updated_at <= t && t - self.updated_at < STALE_AFTER
    }
    /// Lowest quota window that has not reset yet.
    pub fn lowest(&self, t: u64) -> Option<&Window> {
        self.windows
            .iter()
            .filter(|w| !w.session_only && w.resets_at.is_none_or(|r| r > t))
            .min_by_key(|w| w.left)
    }
    pub fn low(&self, t: u64, threshold: u8) -> bool {
        self.fresh(t) && self.lowest(t).is_some_and(|w| w.left <= threshold)
    }
}

pub fn source_index(name: &str) -> Option<usize> {
    match name.to_ascii_lowercase().as_str() {
        "codex" => Some(0),
        "claude" | "claude-code" | "claudecode" => Some(1),
        "custom" => Some(2),
        _ => None,
    }
}

fn used_percent(v: &Value) -> Option<f64> {
    ["usedPercent", "used_percent", "used_percentage", "usedPercentage"]
        .iter()
        .find_map(|k| v.get(*k).and_then(Value::as_f64))
        .filter(|p| (0.0..=100.0).contains(p))
}

fn reset_time(v: &Value) -> Option<u64> {
    ["resetsAt", "resets_at", "resetAt"].iter().find_map(|k| v.get(*k).and_then(Value::as_u64))
}

fn window_label(v: &Value, fallback: &str) -> String {
    let mins = ["windowDurationMins", "window_minutes", "windowMinutes"]
        .iter()
        .find_map(|k| v.get(*k).and_then(Value::as_u64));
    match mins {
        Some(300) => "5h".into(),
        Some(10080) => "7d".into(),
        Some(1440) => "1d".into(),
        Some(m) if m > 0 && m % 1440 == 0 && m <= 99 * 1440 => format!("{}d", m / 1440),
        Some(m) if m > 0 && m % 60 == 0 && m <= 99 * 60 => format!("{}h", m / 60),
        Some(m @ 1..=999) => format!("{m}m"),
        _ => fallback.to_string(),
    }
}

/// Turns an agent's JSON into a snapshot. Returns None when nothing usable is in it.
pub fn parse(slot: usize, input: &Value, at: u64) -> Option<Snapshot> {
    let root = input.get("rateLimits").or_else(|| input.get("rate_limits")).unwrap_or(input);
    let keys: &[(&str, &str)] = if slot == 1 {
        &[("five_hour", "5h"), ("seven_day", "7d"), ("seven_day_opus", "Opus"), ("spend_limit", "Spend")]
    } else {
        &[("primary", "Primary"), ("secondary", "Secondary"), ("budget", "Budget")]
    };
    let mut windows = Vec::new();
    for (key, name) in keys {
        let Some(v) = root.get(*key) else { continue };
        let Some(used) = used_percent(v) else { continue };
        windows.push(Window {
            label: window_label(v, name),
            left: (100.0 - used).floor().clamp(0.0, 100.0) as u8,
            resets_at: reset_time(v),
            session_only: false,
        });
    }
    if let Some(ctx) = input.pointer("/context_window/used_percentage").and_then(Value::as_f64) {
        if (0.0..=100.0).contains(&ctx) {
            windows.push(Window { label: "Context".into(), left: (100.0 - ctx).floor() as u8, resets_at: None, session_only: true });
        }
    }
    (!windows.is_empty()).then_some(Snapshot { updated_at: at, windows })
}

fn slot_path(dir: &Path, slot: usize) -> PathBuf {
    dir.join(format!("pulse-{slot}.json"))
}

pub fn load(dir: &Path, slot: usize) -> Snapshot {
    let read = || -> Option<Snapshot> {
        let bytes = std::fs::read(slot_path(dir, slot)).ok()?;
        if bytes.len() > 4096 {
            return None;
        }
        let s: Snapshot = serde_json::from_slice(&bytes).ok()?;
        let ok = s.windows.len() <= 5
            && s.windows.iter().all(|w| w.left <= 100 && w.label.len() <= 12 && w.label.chars().all(|c| c.is_ascii_alphanumeric()));
        ok.then_some(s)
    };
    read().unwrap_or_default()
}

pub fn load_all(dir: &Path) -> [Snapshot; 3] {
    std::array::from_fn(|i| load(dir, i))
}

pub fn store(dir: &Path, slot: usize, input: &Value) -> Result<Snapshot, String> {
    let snap = parse(slot, input, now()).ok_or("No usage percentages between 0 and 100 were found")?;
    crate::config::write_atomic(&slot_path(dir, slot), &serde_json::to_vec(&snap).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    Ok(snap)
}

pub fn read_limited(r: impl std::io::Read) -> Result<Value, String> {
    let mut buf = Vec::new();
    r.take(MAX_INPUT as u64 + 1).read_to_end(&mut buf).map_err(|e| e.to_string())?;
    if buf.len() > MAX_INPUT {
        return Err("Input larger than 1 MiB".into());
    }
    serde_json::from_slice(&buf).map_err(|_| "Input is not JSON".into())
}

pub fn span(secs: u64) -> String {
    match secs {
        0..=59 => "<1m".into(),
        60..=3599 => format!("{}m", secs / 60),
        3600..=86_399 => format!("{}h {}m", secs / 3600, secs % 3600 / 60),
        _ => format!("{}d {}h", secs / 86_400, secs % 86_400 / 3600),
    }
}

/// Compact one-liner for terminal status lines.
pub fn status_line(s: &Snapshot) -> String {
    let parts: Vec<String> = s
        .windows
        .iter()
        .map(|w| if w.session_only { format!("ctx {}%", w.left) } else { format!("{} {}%", w.label, w.left) })
        .collect();
    format!("◔ {}", parts.join(" · "))
}

pub fn describe_all(dir: &Path, t: u64, threshold: u8) -> Vec<String> {
    let mut out = Vec::new();
    for (i, name) in SOURCES.iter().enumerate() {
        let s = load(dir, i);
        if s.is_empty() {
            continue;
        }
        let rows: Vec<String> = s
            .windows
            .iter()
            .map(|w| match w.resets_at {
                Some(r) if r > t => format!("{} {}% left, resets in {}", w.label, w.left, span(r - t)),
                Some(_) => format!("{} {}% left, reset passed", w.label, w.left),
                None => format!("{} {}% left", w.label, w.left),
            })
            .collect();
        let state = if s.low(t, threshold) {
            "  LOW"
        } else if !s.fresh(t) {
            "  stale"
        } else {
            ""
        };
        out.push(format!("{name:<12} {}  ({} ago){state}", rows.join(" | "), span(t.saturating_sub(s.updated_at))));
    }
    out
}

pub fn describe_json(dir: &Path, t: u64, threshold: u8) -> Value {
    let sources: Vec<Value> = SOURCES
        .iter()
        .enumerate()
        .filter_map(|(i, name)| {
            let s = load(dir, i);
            (!s.is_empty()).then(|| {
                json!({
                    "source": name,
                    "updatedAt": s.updated_at,
                    "fresh": s.fresh(t),
                    "low": s.low(t, threshold),
                    "windows": s.windows.iter().map(|w| json!({
                        "label": w.label, "leftPercent": w.left, "resetsAt": w.resets_at, "sessionOnly": w.session_only
                    })).collect::<Vec<_>>()
                })
            })
        })
        .collect();
    json!({ "now": t, "sources": sources })
}

/// Asks a local Codex CLI for its rate limits once, over its app-server
/// stdio protocol, then stops it. The caller picks the executable.
pub fn sync_codex(dir: &Path, exe: &Path) -> Result<Snapshot, String> {
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};
    if !exe.is_absolute() || !exe.is_file() {
        return Err("Choose the codex executable from your Codex CLI install".into());
    }
    let name = exe.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
    if name != "codex.exe" && name != "codex" {
        return Err("The file must be codex.exe".into());
    }
    let mut cmd = Command::new(exe);
    cmd.arg("app-server").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|_| "Codex could not start".to_string())?;
    let mut stdin = child.stdin.take().ok_or("no stdin")?;
    let stdout = child.stdout.take().ok_or("no stdout")?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let result = (|| -> Option<Value> {
            let send = |w: &mut std::process::ChildStdin, v: Value| writeln!(w, "{v}").ok();
            send(&mut stdin, json!({"id": 1, "method": "initialize", "params": {"clientInfo": {"name": "wisp", "title": "Wisp", "version": env!("CARGO_PKG_VERSION")}}}))?;
            for line in BufReader::new(stdout.take(MAX_INPUT as u64)).lines() {
                let v: Value = serde_json::from_str(&line.ok()?).ok()?;
                match v.get("id").and_then(Value::as_u64) {
                    Some(1) => {
                        send(&mut stdin, json!({"method": "initialized"}))?;
                        send(&mut stdin, json!({"id": 2, "method": "account/rateLimits/read", "params": {}}))?;
                    }
                    Some(2) => return v.get("result").cloned(),
                    _ => {}
                }
            }
            None
        })();
        let _ = tx.send(result);
    });
    let answer = rx.recv_timeout(std::time::Duration::from_secs(12));
    let _ = child.kill();
    let _ = child.wait();
    let value = answer.map_err(|_| "Codex did not answer within 12 seconds".to_string())?
        .ok_or("Codex returned no rate limits. Check that you are signed in.")?;
    store(dir, 0, &value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("wisp-pulse-{}-{}", std::process::id(), now() % 100000 + rand_suffix()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn rand_suffix() -> u64 {
        use std::sync::atomic::{AtomicU64, Ordering};
        static N: AtomicU64 = AtomicU64::new(0);
        N.fetch_add(1, Ordering::Relaxed) * 1_000_000
    }

    #[test]
    fn claude_statusline_shape() {
        let v = json!({"rate_limits": {"five_hour": {"used_percentage": 87.4, "resets_at": 5000}, "seven_day": {"used_percentage": 20}},
            "context_window": {"used_percentage": 40}, "transcript_path": "SECRET", "session_id": "x"});
        let s = parse(1, &v, 1000).unwrap();
        assert_eq!(s.windows.len(), 3);
        assert_eq!((s.windows[0].label.as_str(), s.windows[0].left), ("5h", 12));
        assert_eq!(s.windows[2].label, "Context");
        assert!(s.low(1001, 15));
        assert!(!s.low(6000, 15), "5h reset passed, 7d has 80%");
        assert!(!serde_json::to_string(&s).unwrap().contains("SECRET"));
        assert_eq!(status_line(&s), "◔ 5h 12% · 7d 80% · ctx 60%");
    }

    #[test]
    fn codex_windows_and_bounds() {
        let v = json!({"rateLimits": {"primary": {"usedPercent": 100, "windowDurationMins": 300}, "secondary": {"usedPercent": 3, "windowDurationMins": 10080}}});
        let s = parse(0, &v, 10).unwrap();
        assert_eq!(s.windows[0].label, "5h");
        assert_eq!(s.windows[0].left, 0);
        assert_eq!(s.windows[1].label, "7d");
        for bad in [json!({}), json!({"primary": {"usedPercent": -1}}), json!({"primary": {"usedPercent": 101}})] {
            assert!(parse(2, &bad, 0).is_none());
        }
        assert!(!parse(1, &json!({"context_window": {"used_percentage": 99}}), 5).unwrap().low(6, 15));
    }

    #[test]
    fn store_load_describe() {
        let d = tmp();
        assert!(describe_all(&d, now(), 15).is_empty());
        store(&d, 2, &json!({"primary": {"usedPercent": 90, "windowDurationMins": 60, "resetsAt": now() + 3700}})).unwrap();
        let lines = describe_all(&d, now(), 15);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].starts_with("Custom") && lines[0].contains("1h 10% left, resets in 1h 1m") && lines[0].ends_with("LOW"), "{}", lines[0]);
        assert_eq!(describe_json(&d, now(), 15)["sources"][0]["windows"][0]["leftPercent"], 10);
        std::fs::write(d.join("pulse-1.json"), br#"{"updated_at":1,"windows":[{"label":"../x","left":5,"resets_at":null}]}"#).unwrap();
        assert!(load(&d, 1).is_empty(), "labels are validated on load");
        let _ = std::fs::remove_dir_all(d);
    }
}
