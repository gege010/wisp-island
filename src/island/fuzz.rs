//! Random clicks, sizes, screens and texts. Whatever happens, drawing a frame
//! must never end the program.

use super::model::*;
use super::render;
use crate::config::{Settings, Shape};
use crate::text::Text;

struct Dice(u64);

impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % n.max(1)
    }
    fn unit(&mut self) -> f32 {
        self.roll(10_000) as f32 / 10_000.0
    }
    fn coin(&mut self) -> bool {
        self.roll(2) == 0
    }
    fn word(&mut self) -> String {
        ["", "a", "Low Tide", "東京 🎵", "a very long name that never ends and goes on and on and on for ever.mp3", "\u{202e}x\n\ty", "éé"][self.roll(7)].into()
    }
}

/// A person opens the island with the mouse already on a symbol: the hint is
/// wider than the island still is. This ended the program before 0.5.
#[test]
fn hint_while_opening() {
    let mut text = Text::new();
    let mut m = Island::new(Settings { tour_done: true, ..Settings::default() });
    m.tick(1.0);
    m.expanded = true;
    m.tab = Tab::Agent;
    m.answer(ToastKind::Info, "Saved", "a long line about what was just saved");
    for w in (20..540).step_by(7) {
        m.shape.w.snap(w as f32);
        m.shape.h.snap(300.0);
        let (_, f) = render::render(&m, &mut text, 1.25);
        for (h, _) in f.hits {
            m.hover = Some((h.x + h.w / 2.0, h.y + h.h / 2.0));
            render::render(&m, &mut text, 1.0);
        }
        m.hover = None;
    }
}

#[test]
fn random_life() {
    let mut text = Text::new();
    for seed in 1..=60u64 {
        let mut d = Dice(seed * 7919);
        let mut m = Island::new(Settings { tour_done: d.coin(), language: if d.coin() { "en" } else { "id" }.into(), ..Settings::default() });
        let mut t = 100.0;
        for _ in 0..60 {
            t += [0.004, 0.016, 0.2, 5.0, 4000.0][d.roll(5)];
            m.tick(t);
            shake(&mut m, &mut d);
            let scale = [0.5, 1.0, 1.25, 1.75, 3.0][d.roll(5)];
            let (_, f) = render::render(&m, &mut text, scale);
            if d.roll(3) > 0 && !f.hits.is_empty() {
                let (h, a) = f.hits[d.roll(f.hits.len())].clone();
                m.hover = Some((h.x + h.w * d.unit(), h.y + h.h * d.unit()));
                if d.coin() {
                    m.handle(a);
                }
            }
        }
    }
}

fn shake(m: &mut Island, d: &mut Dice) {
    match d.roll(22) {
        0 => {
            m.media.available = d.coin();
            m.media.playing = d.coin();
            m.media.title = d.word();
            m.media.artist = d.word();
            m.media.duration = [0.0, 1.0, 200.0, 90_000.0][d.roll(4)];
            m.media.position = d.unit() as f64 * 300.0;
            m.media.can_seek = d.coin();
        }
        1 => {
            m.lyrics.lines = crate::lyrics::parse_lrc(["", "[00:01.00]x", "[00:01.00]a\n[00:02.00]\n[05:00.00]東京"][d.roll(3)]);
            m.lyrics.translated = (0..d.roll(5)).map(|_| d.word()).collect();
            m.cfg.translate = d.coin();
        }
        2 => m.show_hud(match d.roll(5) {
            4 => Hud::Brightness { pct: d.roll(256) as u8 },
            0 => Hud::Volume { pct: d.roll(256) as u8, muted: d.coin() },
            1 => Hud::Battery { pct: d.roll(256) as u8, charging: d.coin() },
            2 => Hud::Device { name: d.word(), kind: DeviceKind::Bluetooth, battery: Some(9) },
            _ => Hud::Mic { muted: d.coin() },
        }),
        3 => {
            let (a, b) = (d.word(), d.word());
            m.push_toast_to(ToastKind::Claude, &a, &b, Some(Tab::Agent));
        }
        4 => m.downloads = (0..d.roll(4)).map(|_| Download { name: d.word(), bytes: d.roll(1 << 40) as u64, speed: d.unit() as f64 * 1e9, paused: d.coin() }).collect(),
        5 => m.activity = d.coin().then(|| Activity { title: d.word(), detail: Some(d.word()), progress: Some(d.roll(256) as u8) }),
        6 => m.voice = [Voice::Idle, Voice::Listening { level: d.unit() * 9.0, since: 0.0 }, Voice::Transcribing, Voice::Preparing(200)][d.roll(4)].clone(),
        7 => {
            m.shape.w.snap(d.unit() * 600.0 - 20.0);
            m.shape.h.snap(d.unit() * 500.0 - 20.0);
        }
        8 => m.cfg.shape = if d.coin() { Shape::Pill } else { Shape::Notch },
        9 => {
            m.expanded = d.coin();
            m.tab = super::panels::TABS[d.roll(super::panels::TABS.len())].0;
        }
        10 => m.scroll = d.roll(100),
        11 => {
            m.transfer.running = d.coin();
            m.transfer.qr = crate::transfer::qr_matrix("http://x");
            m.transfer.items = (0..d.roll(9)).map(|i| ShelfItem { id: i.to_string(), name: d.word(), size: d.roll(1 << 40) as u64, from_phone: d.coin(), note: d.coin(), at: 0 }).collect();
        }
        12 => {
            m.day.now_min = d.roll(1440) as i32;
            m.day.sun = [crate::day::Sun::AlwaysUp, crate::day::Sun::AlwaysDown, crate::day::Sun::Day { rise: 300, set: 300 }, crate::day::Sun::Day { rise: 1200, set: 200 }][d.roll(4)];
            m.day.clocks = (0..d.roll(4)).map(|_| (d.word(), "1:00".into(), 90)).collect();
            m.day.todos = (0..d.roll(7) as u64).map(|id| crate::day::Todo { id, title: d.word(), done: d.coin(), daily: d.coin(), at: Some(3) }).collect();
        }
        13 => {
            let now = crate::pulse::now();
            for s in &mut m.pulse {
                s.updated_at = now;
                s.windows = (0..d.roll(5)).map(|_| crate::pulse::Window { label: d.word(), left: d.roll(256) as u8, resets_at: Some(now + d.roll(99999) as u64), session_only: d.coin() }).collect();
            }
            m.cfg.pulse_watch = [None, Some(0), Some(1), Some(2)][d.roll(4)];
        }
        15 => {
            use crate::clip::What;
            for _ in 0..d.roll(9) {
                let what = match d.roll(4) {
                    0 => What::Files(vec!["C:/a/東京.txt".into(), "b".into()]),
                    1 => What::Picture { file: "none.png".into(), w: 1, h: 9000 },
                    2 => What::Text("#1e90ff".into()),
                    _ => What::Text(format!("{}{}", d.word(), d.roll(99))),
                };
                m.clips.add(what, d.word(), None, 0);
            }
            m.clip_query = d.word();
            m.clip_at = d.roll(90);
            m.clip_move(d.coin());
            m.clip_paste = d.coin();
            m.copied_until = m.now + d.unit() as f64 * 4.0;
        }
        16 => {
            m.day_page = d.roll(3) as u8;
            m.month = d.roll(2400) as i32 - 1200;
            m.day.date = (2026, 1 + d.roll(12) as u32, 1 + d.roll(28) as u32);
            m.day.week_start = d.roll(7) as u32;
            m.day.weather = d.coin().then(|| crate::day::Weather { temp: -40.0, code: d.roll(100) as u16, ahead: d.roll(9), air: Some((d.roll(900) as u16, 3.0)), ..Default::default() });
        }
        17 => {
            m.type_minutes(d.roll(10) as u32);
            m.cfg.focus_auto = d.coin();
            for _ in 0..d.roll(5) {
                m.wheel(d.coin());
            }
            m.handle(Action::FocusStartPause);
        }
        18 => {
            m.dropping = d.coin().then(|| d.roll(200));
            m.volume = d.coin().then(|| (d.roll(101) as u8, d.coin()));
            m.media.players = d.roll(5);
            m.cfg.ink = crate::theme::INKS[d.roll(crate::theme::INKS.len())].key.into();
            m.agents = (0..d.roll(3)).map(|i| crate::live::Session { slot: i, id: d.word(), name: d.word(), busy: d.coin(), waiting: d.coin(), pid: 0, since: 0 }).collect();
            m.done = m.agents.iter().filter(|_| d.coin()).map(|s| (s.id.clone(), 90)).collect();
            m.agent_page = d.roll(2) as u8;
            if let Some(s) = m.agents.first().cloned() {
                m.agent_news(&s, d.coin().then_some(500_000));
            }
            m.app_banner(&d.word(), &d.word(), &d.word(), None);
        }
        19 => {
            m.on_alarms = d.coin();
            m.wall = 7 * 1440 + d.roll(20_000) as i64;
            m.alarms = (0..d.roll(9) as u64).map(|id| crate::day::Alarm { id, at: d.roll(1440) as i32, label: d.word(), days: d.roll(128) as u8, on: d.coin() }).collect();
            for _ in 0..d.roll(9) {
                m.type_alarm(['1', '7', '9', 'é', '東', ' ', '\u{8}'][d.roll(7)]);
            }
            let to = m.wall + d.roll(9000) as i64 - 100;
            m.clock_minute(to);
        }
        20 => {
            m.on_alarms = true;
            m.tab = Tab::Focus;
            m.expanded = true;
            m.media.set_rate(0.25 + d.unit() as f64 * 2.0, m.now);
        }
        14 => {
            m.focus_at = Some(d.roll(60));
            m.scrub = d.coin().then(|| d.unit());
        }
        _ => {
            m.peek = d.coin();
            m.privacy = (d.coin(), d.coin());
            m.unread = d.roll(200);
            m.hover = None;
        }
    }
}
