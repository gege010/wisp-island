//! `--render-preview DIR`: draws every island state with made-up data, so the
//! look can be checked without running the overlay.

use std::path::Path;

use crate::config::Settings;
use crate::gfx::Picture;
use crate::island::model::*;
use crate::island::render;
use crate::lyrics::Candidate;
use crate::pulse::{Snapshot, Window};
use crate::text::Text;

fn cover() -> Picture {
    let n = 96u32;
    let mut px = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let (u, v) = (x as f32 / n as f32, y as f32 / n as f32);
            let r = (40.0 + 180.0 * u * (1.0 - v)) as u8;
            let g = (60.0 + 90.0 * v) as u8;
            let b = (150.0 + 90.0 * (1.0 - u)) as u8;
            let sun = ((u - 0.66).powi(2) + (v - 0.34).powi(2)).sqrt() < 0.16;
            if sun { px.extend_from_slice(&[255, 214, 160, 255]) } else { px.extend_from_slice(&[r, g, b, 255]) }
        }
    }
    Picture::from_rgba(n, n, &px).unwrap()
}

fn settle(m: &mut Island) {
    let (w, h, r) = m.target_size();
    m.shape.w.snap(w);
    m.shape.h.snap(h);
    m.shape.r.snap(r);
    m.shape.content.snap(1.0);
    m.lyric_anim.snap(1.0);
    // Let the bubbles come out, without moving the clock.
    let now = m.now;
    m.settle_bubbles();
    m.now = now;
}

fn shot(m: &mut Island, text: &mut Text, dir: &Path, name: &str) -> std::io::Result<()> {
    settle(m);
    let (pm, _) = render::render(m, text, 2.0);
    // Put the island on a soft desktop-like backdrop.
    let (w, h) = (pm.width() + 48, pm.height() + 24);
    let mut bg = tiny_skia::Pixmap::new(w, h).unwrap();
    bg.fill(tiny_skia::Color::from_rgba8(242, 238, 236, 255));
    crate::gfx::composite(&mut bg, &pm, 24, 0);
    std::fs::write(dir.join(name), crate::png::encode_pixmap(&bg))
}

pub fn run(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut text = Text::new();
    let mut m = Island::new(Settings { language: "en".into(), tour_done: true, ..Settings::default() });
    m.tick(1000.0);
    m.clock = "13:40".into();
    m.date = "Sun 27".into();
    m.date_long = "Sunday 27 December".into();
    m.day.city = "Jakarta".into();
    m.day.sun = crate::day::Sun::Day { rise: 336, set: 1087 };
    // The same island through one day, with different weather.
    for (i, (min, code)) in [(345, 0), (560, 1), (820, 2), (930, 61), (1075, 0), (1330, 0), (120, 3)].into_iter().enumerate() {
        m.day.now_min = min;
        m.clock = crate::day::hhmm(min);
        m.day.weather = Some(crate::day::Weather { temp: 31.0, rain_mm: 0.0, code, ..Default::default() });
        m.cfg.clock_date = i % 2 == 0;
        m.unread = if i == 2 { 3 } else { 0 };
        shot(&mut m, &mut text, dir, &format!("01-idle-{i}.png"))?;
        (m.hover, m.hover_at) = (Some((60.0, 20.0)), m.now - 1.0);
        shot(&mut m, &mut text, dir, &format!("01-idle-{i}-hover.png"))?;
        (m.hover, m.hover_at) = (None, 0.0);
    }
    m.unread = 0;
    m.clock = "13:40".into();
    m.day.now_min = 820;
    m.day.weather = Some(crate::day::Weather { temp: 31.0, rain_mm: 0.0, code: 1, ..Default::default() });
    m.cfg.clock_date = true;
    m.privacy = (true, false);
    shot(&mut m, &mut text, dir, "02-idle-date-mic.png")?;
    m.cfg.sys_pill = true;
    m.stats.cpu = 23.0;
    m.stats.ram_pct = 61.0;
    shot(&mut m, &mut text, dir, "02b-idle-system.png")?;
    m.cfg.sys_pill = false;
    m.cfg.clock_date = false;
    m.privacy = (false, false);

    let art = cover();
    m.media = Media {
        available: true,
        title: "Low Tide".into(),
        artist: "Harbor Lights".into(),
        album: "Night Ferry".into(),
        app: "Spotify.exe".into(),
        playing: true,
        position: 64.0,
        duration: 212.0,
        read_at: m.now,
        accent: Some(art.accent()),
        wash: Some(art.sides()),
        art: Some(art),
        can_seek: true,
        ..Default::default()
    };
    m.eq_phase = 2.1;
    shot(&mut m, &mut text, dir, "03-media.png")?;
    let lrc = "[00:58.00]Lanterns over quiet water\n[01:02.00]We keep the window open late\n[01:09.00]Morning finds us half awake\n[01:15.00]Soft static on the radio";
    m.lyrics.lines = crate::lyrics::parse_lrc(lrc);
    m.lyrics.candidates = vec![Candidate { lrc: lrc.into(), ..Default::default() }, Candidate { lrc: "[00:01.00]x".into(), ..Default::default() }];
    m.last_lyric = m.current_lyric();
    shot(&mut m, &mut text, dir, "04-lyrics.png")?;
    m.cfg.translate = true;
    m.lyrics.translated = vec!["Lentera di atas air tenang".into(), "Kita biarkan jendela terbuka larut".into(), "Pagi menemukan kita setengah terjaga".into(), "Desis lembut di radio".into()];
    shot(&mut m, &mut text, dir, "05-lyrics-translated.png")?;

    m.show_hud(Hud::Volume { pct: 64, muted: false });
    shot(&mut m, &mut text, dir, "06-hud-volume.png")?;
    m.show_hud(Hud::Battery { pct: 82, charging: true });
    shot(&mut m, &mut text, dir, "07-hud-battery.png")?;
    m.show_hud(Hud::Battery { pct: 99, charging: false });
    shot(&mut m, &mut text, dir, "07b-hud-battery.png")?;
    m.show_hud(Hud::Brightness { pct: 40 });
    shot(&mut m, &mut text, dir, "07c-hud-brightness.png")?;
    m.show_hud(Hud::Device { name: "Buds Pro".into(), kind: DeviceKind::Bluetooth, battery: Some(70) });
    shot(&mut m, &mut text, dir, "08-hud-device.png")?;
    m.hud = None;

    m.activity = Some(Activity { title: "Building release".into(), detail: Some("cargo build · 214 crates".into()), progress: Some(62) });
    shot(&mut m, &mut text, dir, "09-activity.png")?;
    m.activity = None;
    m.downloads = vec![Download { name: "dataset-v2.zip".into(), bytes: 84_000_000, speed: 12_400_000.0, paused: false }, Download { name: String::new(), bytes: 2_000_000, speed: 0.0, paused: true }];
    shot(&mut m, &mut text, dir, "10-download.png")?;
    m.downloads.clear();
    m.push_toast(ToastKind::File, "Photo from phone", "IMG_2041.jpg · 3.2 MB saved to Downloads");
    shot(&mut m, &mut text, dir, "11-toast.png")?;
    m.toast = None;
    m.push_toast_to(ToastKind::Claude, "Claude Code is done", "Release checklist · 4m", Some(Tab::Agent));
    shot(&mut m, &mut text, dir, "11b-toast-claude.png")?;
    m.toast = None;
    m.push_toast_to(ToastKind::Codex, "Codex is done", "api-server · 2m", Some(Tab::Agent));
    shot(&mut m, &mut text, dir, "11c-toast-codex.png")?;
    m.toast = None;
    m.answer(ToastKind::Warn, "Voice typing", "I heard no speech. Press again and talk after the red dot appears.");
    shot(&mut m, &mut text, dir, "11d-toast-long.png")?;
    m.toast = None;
    m.voice = Voice::Transcribing;
    shot(&mut m, &mut text, dir, "12b-voice-writing.png")?;
    m.voice = Voice::Listening { level: 0.6, since: m.now };
    shot(&mut m, &mut text, dir, "12-voice.png")?;
    m.voice = Voice::Idle;

    m.expanded = true;
    m.tab = Tab::Music;
    shot(&mut m, &mut text, dir, "20-music.png")?;
    m.lyrics.candidates[0].duration = 180.0;
    shot(&mut m, &mut text, dir, "20a-music-other-version.png")?;
    m.lyrics.candidates[0].duration = 0.0;
    // The same tab with the mouse on the position bar, and on a symbol.
    let pointed = |m: &mut Island, text: &mut Text, what: fn(&Action) -> bool| {
        let (_, f) = render::render(m, text, 1.0);
        m.hover = f.hits.iter().find(|(_, a)| what(a)).map(|(h, _)| (h.x + h.w * 0.6, h.y + h.h / 2.0));
    };
    pointed(&mut m, &mut text, |a| *a == Action::ToggleTranslate);
    shot(&mut m, &mut text, dir, "20b-music-hint.png")?;
    pointed(&mut m, &mut text, |a| *a == Action::Scrub);
    m.scrub = Some(0.6);
    m.focus_at = Some(2);
    shot(&mut m, &mut text, dir, "20c-music-seek.png")?;
    m.scrub = None;
    m.focus_at = None;
    pointed(&mut m, &mut text, |a| *a == Action::Tab(Tab::Agent));
    shot(&mut m, &mut text, dir, "20d-rail-hint.png")?;
    m.hover = None;
    m.tab = Tab::Agent;
    let t = crate::pulse::now();
    m.pulse[0] = Snapshot { updated_at: t - 30, windows: vec![
        Window { label: "5h".into(), left: 68, resets_at: Some(t + 6300), session_only: false },
        Window { label: "7d".into(), left: 13, resets_at: Some(t + 187_200), session_only: false },
    ] };
    m.pulse[1] = Snapshot { updated_at: t - 10, windows: vec![
        Window { label: "5h".into(), left: 41, resets_at: Some(t + 4000), session_only: false },
        Window { label: "7d".into(), left: 77, resets_at: Some(t + 300_000), session_only: false },
        Window { label: "Context".into(), left: 58, resets_at: None, session_only: true },
    ] };
    m.pulse_source = 1;
    let live = |slot, id: &str, name: &str, busy| crate::live::Session { slot, id: id.into(), name: name.into(), busy, waiting: id == "d", pid: 0, since: t - 740 };
    m.agents = vec![live(1, "a", "Release checklist", true), live(1, "b", "docs", false), live(0, "c", "api-server", true), live(1, "d", "Payment form", false)];
    m.done = vec![("b".into(), 260)];
    shot(&mut m, &mut text, dir, "21a-agent-sessions.png")?;
    m.expanded = false;
    for (name, waiting, done) in [("21c-bubble-waiting.png", true, true), ("21d-bubble-done.png", false, true), ("21e-bubble-working.png", false, false)] {
        m.agents[3].waiting = waiting;
        m.done.truncate(done as usize);
        m.settle_bubbles();
        shot(&mut m, &mut text, dir, name)?;
    }
    m.expanded = true;
    m.agent_page = 1;
    shot(&mut m, &mut text, dir, "21-agent-pulse.png")?;
    m.cfg.claude_auto = false;
    shot(&mut m, &mut text, dir, "21b-agent-off.png")?;
    m.cfg.claude_auto = true;
    m.tab = Tab::Inbox;
    m.inbox = vec![
        Notice { at: t - 40, kind: ToastKind::File, title: "Photo from phone".into(), body: "IMG_2041.jpg saved to Downloads".into(), go: Some(Tab::Transfer), file: None, icon: None },
        Notice { at: t - 600, kind: ToastKind::Info, title: "Reminder".into(), body: "Send the slides to Rani".into(), go: Some(Tab::Today), file: None, icon: None },
        Notice { at: t - 4000, kind: ToastKind::Codex, title: "Codex quota low".into(), body: "7d window has 13% left".into(), go: Some(Tab::Agent), file: None, icon: None },
        Notice { at: t - 9000, kind: ToastKind::Done, title: "Focus done".into(), body: "Time for a short break".into(), go: Some(Tab::Focus), file: None, icon: None },
    ];
    pointed(&mut m, &mut text, |a| *a == Action::Tab(Tab::Agent));
    let (_, f) = render::render(&m, &mut text, 1.0);
    let row = f.hits.iter().rfind(|(_, a)| *a == Action::Tab(Tab::Agent)).map(|(h, _)| (h.x + h.w * 0.6, h.y + h.h / 2.0));
    m.hover = row;
    shot(&mut m, &mut text, dir, "22-inbox.png")?;
    m.hover = None;
    m.tab = Tab::Transfer;
    shot(&mut m, &mut text, dir, "23-transfer-off.png")?;
    m.transfer.running = true;
    m.transfer.url = "http://192.168.1.20:47120/p/8f3a".into();
    m.transfer.qr = crate::transfer::qr_matrix(&m.transfer.url);
    m.transfer.phones = 1;
    m.transfer.items = vec![
        ShelfItem { id: "1".into(), name: "report-final.pdf".into(), size: 2_400_000, from_phone: false, note: false, at: t },
        ShelfItem { id: "2".into(), name: "IMG_2041.jpg".into(), size: 3_200_000, from_phone: true, note: false, at: t },
        ShelfItem { id: "3".into(), name: "Wi-Fi password for guests".into(), size: 0, from_phone: true, note: true, at: t },
    ];
    shot(&mut m, &mut text, dir, "24-transfer.png")?;
    m.tab = Tab::Focus;
    m.focus.running = true;
    m.focus.total = 25.0 * 60.0;
    m.focus.ends_at = m.now + 17.0 * 60.0 + 12.0;
    m.focus.rounds = 2;
    shot(&mut m, &mut text, dir, "25-focus.png")?;
    m.on_alarms = true;
    m.wall = 7 * 1440 + 1300;
    shot(&mut m, &mut text, dir, "25b-alarm-empty.png")?;
    let al = |id, at, label: &str, days, on| crate::day::Alarm { id, at, label: label.into(), days, on };
    m.alarms = vec![al(1, 300, "", 0x7f, true), al(2, 450, "Kuliah pagi", 0x1f, true), al(3, 780, "Minum obat", 0, false), al(4, 1290, "", 0b101, true), al(5, 1380, "x", 0, true)];
    pointed(&mut m, &mut text, |a| *a == Action::AlarmToggle(2));
    m.hover = m.hover.map(|(x, y)| (x - 160.0, y));
    m.handle(Action::AlarmEdit(2));
    shot(&mut m, &mut text, dir, "25c-alarm.png")?;
    m.hover = None;
    m.on_alarms = false;
    m.tab = Tab::Controls;
    m.stats = Stats { cpu: 23.0, ram_pct: 61.0, ram_used_gb: 9.8, ram_total_gb: 16.0, own_mb: 4.1, ping_ms: Some(18), ping_running: false, ping_failed: false, battery: Some((82, true)), uptime_h: 5.0, net_down: 2_400_000.0, net_up: 180_000.0, disk: (182.0, 512.0) };
    m.volume = Some((62, false));
    m.outputs = vec![
        AudioOut { id: "a".into(), name: "Speakers".into(), kind: Some(DeviceKind::Speaker), default: false },
        AudioOut { id: "b".into(), name: "Buds Pro".into(), kind: Some(DeviceKind::Bluetooth), default: true },
        AudioOut { id: "c".into(), name: "Monitor".into(), kind: Some(DeviceKind::Display), default: false },
    ];
    m.mic_muted = Some(false);
    shot(&mut m, &mut text, dir, "26-system.png")?;
    m.tab = Tab::Settings;
    shot(&mut m, &mut text, dir, "27-settings.png")?;
    m.tab = Tab::Today;
    let c = crate::day::city("jakarta");
    m.cfg.add_place(crate::day::Place::new("Malang".into(), String::new(), -7.98, 112.63, String::new()));
    let todo = |id, title: &str, done, daily, at| crate::day::Todo { id, title: title.into(), done, daily, at };
    m.day = DayView {
        city: "Malang".into(),
        sun: crate::day::sun_times(&c.place(), 2026, 12, 27, 420),
        now_min: 13 * 60 + 40,
        clocks: vec![("London".into(), "06:40".into(), -420), ("New York".into(), "01:40".into(), -720), ("Tokyo".into(), "15:40".into(), 120)],
        weather: Some(crate::day::Weather { temp: 31.0, rain_mm: 0.0, code: 2, ..Default::default() }),
        water: 5,
        todos: vec![
            todo(2, "Send the slides to Rani", false, false, Some(15 * 60)),
            todo(1, "Stretch and refill water", false, true, None),
            todo(3, "Review the pull request", false, false, None),
            todo(4, "Morning walk", true, true, Some(6 * 60)),
        ],
        date: (2026, 12, 27),
        week_start: 1,
    };
    shot(&mut m, &mut text, dir, "29-today.png")?;
    m.day.now_min = 21 * 60 + 5;
    shot(&mut m, &mut text, dir, "29a-today-night.png")?;
    m.day.now_min = 13 * 60 + 40;
    m.day_page = 1;
    shot(&mut m, &mut text, dir, "29b-month.png")?;
    m.day_page = 2;
    let hour = |hour, temp, code, rain| crate::day::Hour { hour, temp, code, rain };
    m.day.weather = Some(crate::day::Weather {
        temp: 31.0, rain_mm: 0.0, code: 2, feels: 36.0, humidity: 68, wind: 11.0, high: 32.0, low: 25.0,
        hours: [hour(13, 31.0, 2, 5), hour(14, 32.0, 1, 5), hour(15, 31.0, 61, 45), hour(16, 29.0, 95, 80), hour(17, 28.0, 61, 60), hour(18, 27.0, 3, 20), hour(19, 26.0, 2, 10), hour(20, 26.0, 0, 5)],
        ahead: 8,
        air: Some((112, 40.2)),
    });
    shot(&mut m, &mut text, dir, "29c-weather.png")?;
    m.day_page = 0;
    m.tab = Tab::Clip;
    shot(&mut m, &mut text, dir, "2a-clip-empty.png")?;
    use crate::clip::What;
    let app = |s: &str| s.to_string();
    m.clips.add(What::Files(vec!["C:/work/report-final.pdf".into(), "C:/work/b".into()]), app("Explorer"), None, t - 5000);
    m.clips.add(What::Text("Meeting moved to 15:00, room 4. Bring the printed slides and the adapter for the projector.".into()), app("Teams"), None, t - 900);
    m.clips.add(What::Text("#4ad0a4".into()), app("Figma"), None, t - 700);
    let small = Picture::from_rgba(2, 2, &[90, 70, 220, 255, 240, 160, 90, 255, 60, 120, 230, 255, 250, 210, 150, 255]);
    m.clips.add(What::Picture { file: "x.png".into(), w: 1920, h: 1080 }, app("Snipping Tool"), small, t - 300);
    m.clips.add(What::Text("https://github.com/gege010/wisp-island".into()), app("Edge"), None, t - 120);
    m.clips.add(What::Text("cargo build --release".into()), app("Terminal"), None, t - 20);
    m.clips.pin(5);
    pointed(&mut m, &mut text, |a| *a == Action::ClipUse(3));
    shot(&mut m, &mut text, dir, "2b-clip.png")?;
    m.hover = None;
    m.clip_query = "rep".into();
    shot(&mut m, &mut text, dir, "2c-clip-search.png")?;
    m.expanded = false;
    m.focus.running = false;
    m.media.available = false;
    m.tour = Some(0);
    shot(&mut m, &mut text, dir, "28-tour.png")?;
    m.tour = None;
    m.ringing = Some(Ringing { at: 450, label: "Kuliah pagi".into(), since: m.now - 1.2 });
    shot(&mut m, &mut text, dir, "17-alarm.png")?;
    m.ringing = None;
    m.dropping = Some(3);
    shot(&mut m, &mut text, dir, "14-drop.png")?;
    m.dropping = None;
    // One leads, the others wait in bubbles.
    m.media.available = true;
    m.focus.running = true;
    m.focus.total = 1500.0;
    m.focus.ends_at = m.now + 17.0 * 60.0;
    m.tick(m.now + 5.0);
    shot(&mut m, &mut text, dir, "15-music-timer.png")?;
    m.activity = Some(Activity { title: "Building release".into(), detail: None, progress: Some(62) });
    m.activity_at = m.now;
    m.tick(m.now + 5.0);
    shot(&mut m, &mut text, dir, "15b-music-timer-build.png")?;
    m.media.set_playing(false, m.now);
    shot(&mut m, &mut text, dir, "15c-timer-build.png")?;
    m.activity = None;
    m.focus.running = false;
    m.media.available = false;
    m.copied_until = m.now + 2.0;
    shot(&mut m, &mut text, dir, "15d-copied-agent.png")?;
    m.copied_until = 0.0;
    m.agents.clear();
    for (i, k) in crate::theme::INKS.iter().enumerate() {
        m.cfg.ink = k.key.into();
        shot(&mut m, &mut text, dir, &format!("16{i}-ink.png"))?;
    }
    m.cfg.ink = "obsidian".into();
    m.cfg.pulse_watch = Some(0);
    shot(&mut m, &mut text, dir, "13-pulse-pinned.png")?;
    crate::ui::settings_window::preview(dir, &mut text)?;
    Ok(())
}
