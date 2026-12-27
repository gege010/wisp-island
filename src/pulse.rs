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
pub const STALE_AFTER: u64 = 30 * 60;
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
    let mut snap = parse(slot, input, now()).ok_or("No usage percentages between 0 and 100 were found")?;
    if snap.windows.iter().all(|w| w.session_only) {
        // A new Claude Code session reports its context before its quota; keep
        // the quota that is already known.
        let old = load(dir, slot);
        if old.fresh(snap.updated_at) {
            let known = old.windows.into_iter().filter(|w| !w.session_only);
            snap.windows.splice(0..0, known);
        }
    }
    save(dir, slot, &snap)?;
    Ok(snap)
}

/// Keeps `snap` unless something newer is already stored.
pub fn store_newer(dir: &Path, slot: usize, snap: &Snapshot) -> bool {
    load(dir, slot).updated_at < snap.updated_at && save(dir, slot, snap).is_ok()
}

fn save(dir: &Path, slot: usize, snap: &Snapshot) -> Result<(), String> {
    crate::config::write_atomic(&slot_path(dir, slot), &serde_json::to_vec(snap).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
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

/// A length of time in the island's language.
pub fn span_in(secs: u64, en: bool) -> String {
    if en {
        return span(secs);
    }
    match secs {
        0..=59 => "<1 mnt".into(),
        60..=3599 => format!("{} mnt", secs / 60),
        3600..=86_399 => format!("{} jam {} mnt", secs / 3600, secs % 3600 / 60),
        _ => format!("{} hari {} jam", secs / 86_400, secs % 86_400 / 3600),
    }
}

/// The name of a quota window: "5h" is "5 jam" in Indonesian, where the
/// letter h would be read as days.
pub fn window_name(label: &str, en: bool) -> String {
    // The last letter can take more than one byte.
    let (n, unit) = label.split_at(label.char_indices().last().map_or(0, |(i, _)| i));
    if en || n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
        return if !en && label == "Context" { "Konteks".into() } else { label.into() };
    }
    match unit {
        "h" => format!("{n} jam"),
        "d" => format!("{n} hari"),
        _ => label.into(),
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

/// Days from 1970-01-01 to a civil date.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// Unix seconds for a UTC time like 2026-12-27T10:53:05.711Z.
pub fn iso_time(s: &str) -> Option<u64> {
    let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let days = days_from_civil(n(0..4)?, n(5..7)?, n(8..10)?);
    u64::try_from(days * 86_400 + n(11..13)? * 3600 + n(14..16)? * 60 + n(17..19)?).ok()
}

/// Reads a reset time as Claude Code prints it, "Dec 28, 12:20am" or
/// "Jan 2, 2027, 4am", in local time (`offset` minutes from UTC).
fn printed_time(s: &str, now: u64, offset: i64) -> Option<u64> {
    const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let s = s.split('(').next()?.to_ascii_lowercase();
    let words: Vec<&str> = s.split([',', ' ']).filter(|w| !w.is_empty() && *w != "at").collect();
    let clock = words.last()?;
    let (hm, pm) = clock.strip_suffix("pm").map(|c| (c, true)).or_else(|| clock.strip_suffix("am").map(|c| (c, false)))?;
    let (h, m) = hm.split_once(':').unwrap_or((hm, "0"));
    let h = h.parse::<i64>().ok()? % 12 + if pm { 12 } else { 0 };
    let minute = h * 60 + m.parse::<i64>().ok()?;
    let local_now = now as i64 + offset * 60;
    let unix = |days: i64| days * 86_400 + minute * 60 - offset * 60;
    let at = if words.len() == 1 {
        // Only a clock time: the next time it comes round.
        let today = unix(local_now.div_euclid(86_400));
        if today <= now as i64 { today + 86_400 } else { today }
    } else {
        let mon = MONTHS.iter().position(|x| words[0].starts_with(x))? as i64 + 1;
        let day = words.get(1)?.parse::<i64>().ok()?;
        match words.get(2).and_then(|w| w.parse::<i64>().ok()).filter(|y| *y > 2000) {
            Some(y) => unix(days_from_civil(y, mon, day)),
            None => {
                // No year is printed for a reset within this year.
                let y = 1970 + local_now.div_euclid(86_400) * 400 / 146_097;
                [y - 1, y, y + 1].iter().map(|y| unix(days_from_civil(*y, mon, day))).min_by_key(|t| (t - now as i64).abs())?
            }
        }
    };
    u64::try_from(at).ok()
}

/// The quota windows in what Claude Code's own `/usage` command prints.
pub fn parse_claude_usage(text: &str, now: u64, offset: i64) -> Option<Snapshot> {
    let mut windows: Vec<Window> = Vec::new();
    for line in text.lines() {
        let Some(rest) = line.trim().strip_prefix("Current ") else { continue };
        let Some((name, rest)) = rest.split_once(':') else { continue };
        let Some(used) = rest.split('%').next().and_then(|n| n.trim().parse::<f64>().ok()).filter(|p| (0.0..=100.0).contains(p)) else { continue };
        let label = if name.starts_with("session") {
            "5h".to_string()
        } else {
            match name.split_once('(').map(|(_, m)| m.trim_end_matches(')')) {
                None | Some("all models") => "7d".into(),
                Some(model) => model.chars().filter(char::is_ascii_alphanumeric).take(12).collect(),
            }
        };
        let resets_at = rest.split_once("resets ").and_then(|(_, t)| printed_time(t, now, offset));
        if !label.is_empty() && windows.len() < 4 {
            windows.push(Window { label, left: (100.0 - used).floor() as u8, resets_at, session_only: false });
        }
    }
    (!windows.is_empty()).then_some(Snapshot { updated_at: now, windows })
}

/// Asks Claude Code for its quota with its own `/usage` command, which runs on
/// this PC and does not start a conversation. Customisations are left out
/// (`--safe-mode`) so it is quick and no hook or MCP server is started.
pub fn sync_claude(dir: &Path, exe: &Path, offset: i64) -> Result<Snapshot, String> {
    use std::process::{Command, Stdio};
    let guard = dir.join("claude-usage-off.txt");
    if guard.exists() {
        return Err("This Claude Code version is too old to report its quota. Update it, then press Refresh.".into());
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut cmd = Command::new(exe);
    cmd.args(["-p", "/usage", "--output-format", "json", "--safe-mode", "--no-session-persistence"])
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|_| "Claude Code could not start".to_string())?;
    let out = child.stdout.take().ok_or("no stdout")?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(read_limited(out));
    });
    let answer = rx.recv_timeout(std::time::Duration::from_secs(30));
    if answer.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
    let v = answer.map_err(|_| "Claude Code did not answer within 30 seconds".to_string())?.map_err(|_| "Claude Code did not report its quota. Check that it is up to date and signed in.".to_string())?;
    if v.get("num_turns").and_then(Value::as_u64).unwrap_or(0) > 0 {
        // An old version took "/usage" for a question. Never ask it again on
        // its own, because that would use up the quota it should report.
        let _ = std::fs::write(&guard, "Claude Code answered /usage as a prompt. Delete this file to try again.\n");
        return Err("This Claude Code version cannot report its quota. Update it, then press Refresh.".into());
    }
    let snap = v
        .get("result")
        .and_then(Value::as_str)
        .and_then(|t| parse_claude_usage(t, now(), offset))
        .ok_or("Claude Code has no quota to report. It needs a Pro, Max or Team plan sign-in.")?;
    save(dir, 1, &snap)?;
    Ok(snap)
}

/// A failed read, in the person's language.
pub fn explain(e: &str, en: bool) -> String {
    if en {
        return e.to_string();
    }
    let known = [
        ("This Claude Code version", "Versi Claude Code ini belum bisa melaporkan kuota. Perbarui dulu, lalu tekan Segarkan."),
        ("Claude Code could not start", "Claude Code tidak bisa dijalankan"),
        ("Claude Code did not answer", "Claude Code tidak menjawab dalam 30 detik"),
        ("Claude Code did not report", "Claude Code tidak melaporkan kuota. Pastikan sudah terbaru dan sudah masuk akun."),
        ("Claude Code has no quota", "Tidak ada kuota untuk dilaporkan. Claude Code perlu masuk dengan akun Pro, Max, atau Team."),
        ("Claude Code was not found", "Claude Code tidak ditemukan di PC ini"),
        ("codex.exe was not found", "codex.exe tidak ditemukan. Pilih di Pengaturan > AI Agent."),
    ];
    known.iter().find(|(k, _)| e.starts_with(k)).map(|(_, v)| v.to_string()).unwrap_or_else(|| e.to_string())
}

/// Lets a pressed Refresh try again after `sync_claude` gave up on a version.
pub fn retry_claude(dir: &Path) {
    let _ = std::fs::remove_file(dir.join("claude-usage-off.txt"));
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
    fn claude_usage_text() {
        // 2026-12-27 15:14:00 UTC, printed in Jakarta (UTC+7).
        let now = iso_time("2026-12-27T15:14:00Z").unwrap();
        let text = "You are using your subscription\n\nCurrent session: 10% used · 2h 6m of 5h · resets Dec 28, 12:20am (Asia/Jakarta)\nCurrent week (all models): 18% used · day 2 of 7 · resets Jan 2, 2027, 4am (Asia/Jakarta)\nCurrent week (Opus): 3% used\n  82%  Start fresh";
        let s = parse_claude_usage(text, now, 420).unwrap();
        let got: Vec<(&str, u8, Option<u64>)> = s.windows.iter().map(|w| (w.label.as_str(), w.left, w.resets_at)).collect();
        assert_eq!(got, [("5h", 90, iso_time("2026-12-27T17:20:00Z")), ("7d", 82, iso_time("2027-01-01T21:00:00Z")), ("Opus", 97, None)]);
        assert_eq!(printed_time("Jan 1, 9:05pm", now, 420), iso_time("2027-01-01T14:05:00Z"), "the year rolls over");
        assert_eq!(printed_time("3:30pm (Asia/Jakarta)", now, 420), iso_time("2026-12-28T08:30:00Z"));
        assert!(parse_claude_usage("Unknown command", now, 0).is_none());
    }

    #[test]
    fn context_alone_keeps_the_known_quota() {
        let d = tmp();
        store(&d, 1, &json!({"rate_limits": {"five_hour": {"used_percentage": 40}}})).unwrap();
        let s = store(&d, 1, &json!({"context_window": {"used_percentage": 5}})).unwrap();
        assert_eq!(status_line(&s), "◔ 5h 60% · ctx 95%");
        assert!(!store_newer(&d, 1, &Snapshot { updated_at: 5, windows: Vec::new() }));
        let _ = std::fs::remove_dir_all(d);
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

    #[test]
    fn windows_are_named_in_indonesian() {
        assert_eq!(["5h", "7d", "Context", "Opus"].map(|w| window_name(w, false)), ["5 jam", "7 hari", "Konteks", "Opus"]);
        assert_eq!(window_name("5h", true), "5h");
        assert_eq!(span_in(3 * 86_400 + 7200, false), "3 hari 2 jam");
    }
}
