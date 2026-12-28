#![cfg_attr(windows, windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code))] // the Linux build only renders previews and runs tests

mod agent;
mod agents;
mod anim;
mod bench;
mod cli;
mod clip;
mod config;
mod cover;
mod day;
mod gfx;
mod icons;
mod island;
mod live;
mod logos;
mod lyrics;
mod net;
mod platform;
mod png;
mod preview;
mod pulse;
mod sound;
mod text;
mod theme;
mod transfer;
mod ui;

use std::io::Write;

fn main() {
    let args = match cli::parse(std::env::args_os()) {
        Ok(cli::Parsed::Run(a)) => a,
        Ok(cli::Parsed::Print(s)) => {
            platform::attach_console();
            print!("{s}");
            return;
        }
        Err(e) => {
            platform::attach_console();
            eprintln!("error: {e}\n\nRun 'wisp --help' to see every option.");
            std::process::exit(2);
        }
    };
    if let Err(e) = run(args) {
        platform::attach_console();
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn run(args: cli::Args) -> Result<(), String> {
    let dir = config::data_dir(args.data_dir.clone());
    // Keep a note of crashes: the island has no console to print them to.
    let crash = dir.join("crash.log");
    std::panic::set_hook(Box::new(move |info| {
        let _ = std::fs::create_dir_all(crash.parent().unwrap_or(std::path::Path::new(".")));
        // The newest problems, with what the island showed; no personal data.
        let old = std::fs::read_to_string(&crash).unwrap_or_default();
        let keep = old.lines().rev().take(40).collect::<Vec<_>>().into_iter().rev().fold(String::new(), |s, l| s + l + "\n");
        let _ = std::fs::write(&crash, format!("{keep}[{}] Wisp {}: {info}\n", pulse::now(), env!("CARGO_PKG_VERSION")));
        eprintln!("{info}");
    }));
    if let Some(scale) = args.bench_render {
        bench::run(scale);
        return Ok(());
    }
    if let Some(out) = &args.render_preview {
        return preview::run(out).map_err(|e| e.to_string());
    }
    if let Some(source) = &args.usage {
        let slot = pulse::source_index(source).ok_or("Use --usage claude, codex or custom")?;
        let input = pulse::read_limited(std::io::stdin().lock())?;
        // Claude Code shows whatever the status line command prints. Before the
        // first answer of a session there are no numbers yet, which is fine.
        match pulse::store(&dir, slot, &input) {
            Ok(snap) => {
                platform::notify_running(&dir);
                println!("{}", pulse::status_line(&snap));
            }
            Err(_) if slot == 1 => println!("◔ Wisp"),
            Err(e) => return Err(e),
        }
        return Ok(());
    }
    if args.pulse {
        let alert = config::Settings::load(&dir).pulse_alert;
        platform::attach_console();
        if args.json {
            println!("{}", pulse::describe_json(&dir, pulse::now(), alert));
        } else {
            let lines = pulse::describe_all(&dir, pulse::now(), alert);
            if lines.is_empty() {
                println!("No Agent Pulse data yet. Feed it with --usage or --sync-codex.");
            }
            for l in lines {
                println!("{l}");
            }
        }
        return Ok(());
    }
    if let Some(path) = &args.sync_codex {
        let exe = path.clone().or_else(|| std::env::var_os("WISP_CODEX_EXE").map(Into::into)).ok_or("Pass the path to codex.exe or set WISP_CODEX_EXE")?;
        let snap = pulse::sync_codex(&dir, &exe)?;
        platform::notify_running(&dir);
        platform::attach_console();
        println!("{}", pulse::status_line(&snap));
        return Ok(());
    }
    if args.mcp {
        let d = dir.clone();
        return agent::serve_stdio(&dir, move || platform::notify_running(&d)).map_err(|e| e.to_string());
    }
    if let Some(cmd) = args.command {
        let c = match cmd {
            cli::Command::Send { path, message, open } => {
                if !path.is_file() {
                    return Err(format!("File not found: {}", path.display()));
                }
                let abs = std::fs::canonicalize(&path).unwrap_or(path);
                agent::Command::DropFile { path: abs.to_string_lossy().into_owned(), message, open }
            }
            cli::Command::Note { text, title } => agent::Command::Note { text, title },
            cli::Command::Status { clear: true, message, .. } => agent::Command::ClearActivity { message },
            cli::Command::Status { title, detail, progress, .. } => agent::Command::Activity { title: title.unwrap_or_default(), detail, progress },
            cli::Command::Toast { title, body } => agent::Command::Toast { title: title.unwrap_or_else(|| "Agent".into()), body },
            cli::Command::Todo { list: true, .. } => {
                let store = day::DayStore::load(&dir);
                for t in store.sorted() {
                    let when = t.at.map(day::hhmm).unwrap_or_default();
                    println!("[{}] {:5} {}{}", if t.done { "x" } else { " " }, when, t.title, if t.daily { "  (daily)" } else { "" });
                }
                return Ok(());
            }
            cli::Command::Todo { text, daily, at, .. } => {
                let (lead, title) = day::split_time(&text.unwrap_or_default());
                let at = match at {
                    Some(t) => Some(day::parse_hhmm(&t).ok_or_else(|| format!("--at must be HH:MM, got '{t}'"))?),
                    None => lead,
                };
                if title.trim().is_empty() {
                    return Err("'todo' needs text".into());
                }
                agent::Command::Todo { title, daily, at }
            }
        };
        agent::enqueue(&dir, &c)?;
        platform::notify_running(&dir);
        let _ = std::io::stdout().flush();
        return Ok(());
    }
    if args.toggle {
        return platform::signal_running(platform::Signal::Toggle).then_some(()).ok_or_else(|| "Wisp is not running".into());
    }
    if args.settings {
        if platform::signal_running(platform::Signal::Settings) {
            return Ok(());
        }
    }
    if args.uninstall {
        return platform::uninstall(args.quiet);
    }
    #[cfg(windows)]
    if let Some(url) = std::env::var_os("WISP_UPDATE_TEST") {
        // Test hook for the build: the same download and swap that the
        // Update button runs.
        return platform::update_test(&url.to_string_lossy());
    }
    if args.install || platform::is_setup_exe() {
        return platform::install(args.quiet, args.autostart, args.launch);
    }
    platform::run_app(dir, !args.background || args.settings, args.relaunch)
}
