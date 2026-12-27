//! Command line. Kept small and dependency-free.

use std::ffi::OsString;
use std::path::PathBuf;

pub const HELP: &str = "\
Wisp: a light Dynamic Island for Windows

Usage: wisp [OPTIONS] [COMMAND]

Commands (they reach the running island, or wait for it):
  send <FILE> [-m <TEXT>] [--open]      Put a file on the phone transfer shelf
  note <TEXT> [-t <TITLE>]              Send a text note to the transfer shelf
  status -t <TITLE> [-d <DETAIL>] [-p <0-100>]
                                        Show a live activity on the island
  status --clear [-m <TEXT>]            End the live activity
  toast [-t <TITLE>] <TEXT>             Show a short banner
  todo <TEXT> [--at HH:MM] [--daily]    Add a to-do (or start the text with 09:30)
  todo --list                           Print the to-do list

Agent Pulse:
  --usage <claude|codex|custom>         Read usage JSON from stdin, print a status line
  --pulse [--json]                      Print the cached quota of every agent
  --sync-codex [PATH]                   Ask a local codex.exe for its limits once

Other:
  --mcp                                 Run the MCP server on stdio
  --toggle                              Show or hide the running island
  --settings                            Open the settings window of the running island
  --background                          Start without opening settings
  --install [--quiet] [--autostart|--no-autostart] [--launch]
                                        Install for this user (also: run wisp-setup.exe)
  --uninstall [--quiet]                 Remove the installed copy; settings stay
  --data-dir <DIR>                      Use another data folder
  --render-preview <DIR>                Write preview PNGs and exit
  -h, --help                            Print help
  -V, --version                         Print version
";

#[derive(Debug, PartialEq)]
pub enum Command {
    Send { path: PathBuf, message: Option<String>, open: bool },
    Note { text: String, title: Option<String> },
    Status { title: Option<String>, detail: Option<String>, progress: Option<u8>, clear: bool, message: Option<String> },
    Toast { title: Option<String>, body: String },
    Todo { text: Option<String>, daily: bool, at: Option<String>, list: bool },
}

#[derive(Debug, Default, PartialEq)]
pub struct Args {
    pub command: Option<Command>,
    pub usage: Option<String>,
    pub pulse: bool,
    pub json: bool,
    pub sync_codex: Option<Option<PathBuf>>,
    pub mcp: bool,
    pub toggle: bool,
    pub settings: bool,
    pub background: bool,
    pub relaunch: bool,
    pub data_dir: Option<PathBuf>,
    pub render_preview: Option<PathBuf>,
    pub bench_render: Option<f32>,
    pub install: bool,
    pub uninstall: bool,
    pub quiet: bool,
    pub autostart: Option<bool>,
    pub launch: bool,
}

pub enum Parsed {
    Run(Args),
    Print(String),
}

struct Input {
    items: std::vec::IntoIter<String>,
    peeked: Option<String>,
}

impl Input {
    fn next(&mut self) -> Option<String> {
        self.peeked.take().or_else(|| self.items.next())
    }
    fn peek(&mut self) -> Option<&String> {
        if self.peeked.is_none() {
            self.peeked = self.items.next();
        }
        self.peeked.as_ref()
    }
    fn value(&mut self, flag: &str, inline: Option<String>) -> Result<String, String> {
        inline.or_else(|| self.next()).ok_or_else(|| format!("'{flag}' needs a value"))
    }
}

fn split(arg: String) -> (String, Option<String>) {
    if arg.starts_with("--") {
        if let Some((k, v)) = arg.split_once('=') {
            return (k.to_string(), Some(v.to_string()));
        }
    }
    (arg, None)
}

pub fn parse(raw: impl IntoIterator<Item = OsString>) -> Result<Parsed, String> {
    let mut list = Vec::new();
    for (i, a) in raw.into_iter().enumerate() {
        if i == 0 {
            continue;
        }
        list.push(a.into_string().map_err(|a| format!("argument is not valid text: {}", a.to_string_lossy()))?);
    }
    let mut inp = Input { items: list.into_iter(), peeked: None };
    let mut args = Args::default();
    while let Some(arg) = inp.next() {
        let (flag, inline) = split(arg);
        let flag_only = |v: &Option<String>| if v.is_some() { Err(format!("'{flag}' takes no value")) } else { Ok(true) };
        match flag.as_str() {
            "-h" | "--help" | "help" => return Ok(Parsed::Print(HELP.into())),
            "-V" | "--version" => return Ok(Parsed::Print(format!("wisp {}\n", env!("CARGO_PKG_VERSION")))),
            "--usage" => args.usage = Some(inp.value(&flag, inline)?),
            "--pulse" => args.pulse = flag_only(&inline)?,
            "--json" => args.json = flag_only(&inline)?,
            "--mcp" => args.mcp = flag_only(&inline)?,
            "--toggle" => args.toggle = flag_only(&inline)?,
            "--settings" => args.settings = flag_only(&inline)?,
            "--background" => args.background = flag_only(&inline)?,
            "--relaunch" => args.relaunch = flag_only(&inline)?,
            "--bench-render" => {
                let v = match inline {
                    Some(v) => Some(v),
                    None if inp.peek().is_some_and(|n| !n.starts_with('-')) => inp.next(),
                    None => None,
                };
                args.bench_render = Some(v.and_then(|v| v.parse().ok()).unwrap_or(1.0));
            }
            "--install" => args.install = flag_only(&inline)?,
            "--uninstall" => args.uninstall = flag_only(&inline)?,
            "--quiet" => args.quiet = flag_only(&inline)?,
            "--autostart" => args.autostart = Some(flag_only(&inline)?),
            "--no-autostart" => args.autostart = Some(!flag_only(&inline)?),
            "--launch" => args.launch = flag_only(&inline)?,
            "--data-dir" => args.data_dir = Some(inp.value(&flag, inline)?.into()),
            "--render-preview" => args.render_preview = Some(inp.value(&flag, inline)?.into()),
            "--sync-codex" => {
                let path = match inline {
                    Some(v) => Some(PathBuf::from(v)),
                    None if inp.peek().is_some_and(|n| !n.starts_with('-')) => inp.next().map(PathBuf::from),
                    None => None,
                };
                args.sync_codex = Some(path);
            }
            "send" | "note" | "status" | "toast" | "todo" => {
                args.command = Some(command(&flag, &mut inp)?);
                return Ok(Parsed::Run(args));
            }
            other => return Err(format!("unknown argument '{other}'")),
        }
    }
    Ok(Parsed::Run(args))
}

fn command(name: &str, inp: &mut Input) -> Result<Command, String> {
    let mut pos: Vec<String> = Vec::new();
    let (mut title, mut detail, mut message, mut progress) = (None, None, None, None);
    let (mut open, mut clear, mut literal) = (false, false, false);
    let (mut daily, mut list, mut at) = (false, false, None);
    while let Some(arg) = inp.next() {
        if literal || !arg.starts_with('-') || arg == "-" {
            pos.push(arg);
            continue;
        }
        let (flag, inline) = split(arg);
        match (name, flag.as_str()) {
            (_, "--") => literal = true,
            ("note" | "status" | "toast", "-t" | "--title") => title = Some(inp.value(&flag, inline)?),
            ("status", "-d" | "--detail") => detail = Some(inp.value(&flag, inline)?),
            ("send" | "status", "-m" | "--message") => message = Some(inp.value(&flag, inline)?),
            ("status", "-p" | "--progress") => {
                let v = inp.value(&flag, inline)?;
                let n: u8 = v.parse().map_err(|_| format!("progress must be 0-100, got '{v}'"))?;
                if n > 100 {
                    return Err(format!("progress must be 0-100, got '{v}'"));
                }
                progress = Some(n);
            }
            ("send", "--open") if inline.is_none() => open = true,
            ("status", "--clear") if inline.is_none() => clear = true,
            ("todo", "--daily") if inline.is_none() => daily = true,
            ("todo", "--list") if inline.is_none() => list = true,
            ("todo", "--at") => at = Some(inp.value(&flag, inline)?),
            _ => return Err(format!("'{flag}' is not an option of '{name}'")),
        }
    }
    let single = |what: &str, mut p: Vec<String>| match p.len() {
        1 => Ok(p.remove(0)),
        0 => Err(format!("'{name}' needs {what}")),
        _ => Err(format!("'{name}' takes one {what}; quote text with spaces")),
    };
    Ok(match name {
        "send" => Command::Send { path: single("file", pos)?.into(), message, open },
        "note" => Command::Note { text: single("text", pos)?, title },
        "toast" => Command::Toast { title, body: single("text", pos)? },
        "todo" if list => Command::Todo { text: None, daily, at, list },
        "todo" => Command::Todo { text: Some(single("text", pos)?), daily, at, list },
        _ => {
            if !pos.is_empty() {
                return Err(format!("'status' got unexpected text '{}'", pos[0]));
            }
            if !clear && title.is_none() {
                return Err("'status' needs -t <TITLE> or --clear".into());
            }
            Command::Status { title, detail, progress, clear, message }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(v: &[&str]) -> Result<Args, String> {
        let mut all = vec![OsString::from("wisp")];
        all.extend(v.iter().map(OsString::from));
        match parse(all)? {
            Parsed::Run(a) => Ok(a),
            Parsed::Print(_) => Err("printed".into()),
        }
    }

    #[test]
    fn options() {
        let a = run(&["--data-dir", "D", "--usage=claude", "--background"]).unwrap();
        assert_eq!((a.data_dir, a.usage.as_deref(), a.background), (Some("D".into()), Some("claude"), true));
        assert_eq!(run(&["--sync-codex"]).unwrap().sync_codex, Some(None));
        assert_eq!(run(&["--sync-codex", "C:/codex.exe"]).unwrap().sync_codex, Some(Some("C:/codex.exe".into())));
        assert_eq!(run(&["--sync-codex", "--json"]).unwrap().sync_codex, Some(None));
        assert!(run(&["--nope"]).is_err());
        assert!(run(&["--mcp=1"]).is_err());
        assert!(run(&["--usage"]).is_err());
    }

    #[test]
    fn commands() {
        assert_eq!(
            run(&["send", "a.apk", "--open", "-m", "hi"]).unwrap().command,
            Some(Command::Send { path: "a.apk".into(), message: Some("hi".into()), open: true })
        );
        assert_eq!(
            run(&["status", "-t", "Build", "-p", "70"]).unwrap().command,
            Some(Command::Status { title: Some("Build".into()), detail: None, progress: Some(70), clear: false, message: None })
        );
        assert_eq!(run(&["toast", "Done"]).unwrap().command, Some(Command::Toast { title: None, body: "Done".into() }));
        assert_eq!(
            run(&["note", "--title=T", "--", "-dash"]).unwrap().command,
            Some(Command::Note { text: "-dash".into(), title: Some("T".into()) })
        );
        for bad in [&["send"][..], &["send", "a", "b"], &["status"], &["status", "-t", "x", "-p", "101"], &["note", "x", "--open"]] {
            assert!(run(bad).is_err(), "{bad:?}");
        }
    }
}
