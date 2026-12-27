//! The open island: a rail of sections on the left, the chosen panel on the right.

use crate::gfx::{Color, mix, with_alpha};
use crate::icons::{self, Icon};
use crate::island::model::*;
use crate::island::render::{format_size, mmss, wisp_dots, wrap};
use crate::island::widgets::{Style, Ui};
use crate::text::{Align, Weight};
use crate::theme::*;

const RAIL: f32 = 58.0;

pub fn draw(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
    let en = m.en();
    // Album-tinted aura behind the music panel.
    if m.tab == Tab::Music && m.media.available {
        let acc = m.media.accent();
        ui.c.vgradient(x, y, w, h * 0.8, 34.0, with_alpha(acc, 0.16 * alpha), with_alpha(acc, 0.0));
    }
    // Rail
    ui.c.rect(x + RAIL - 0.5, y + 18.0, 1.0, h - 36.0, 0.5, with_alpha(HAIRLINE, alpha));
    let items: [(Tab, Icon, &str); 8] = [
        (Tab::Music, Icon::Music, l(en, "Music", "Musik")),
        (Tab::Today, Icon::Calendar, l(en, "Today", "Hari ini")),
        (Tab::Inbox, Icon::Bell, l(en, "Inbox", "Kotak")),
        (Tab::Transfer, Icon::Transfer, l(en, "Phone", "HP")),
        (Tab::Focus, Icon::Timer, l(en, "Focus", "Fokus")),
        (Tab::Agent, Icon::Pulse, "Agent"),
        (Tab::Controls, Icon::Sliders, l(en, "System", "Sistem")),
        (Tab::Settings, Icon::Gear, l(en, "Settings", "Atur")),
    ];
    let step = ((h - 32.0) / 8.0).min(46.0);
    let top = y + 16.0 + ((h - 32.0) - step * 8.0) / 2.0;
    for (i, (tab, icon, name)) in items.iter().enumerate() {
        let iy = top + step * i as f32;
        let on = m.tab == *tab;
        let hov = ui.hovered(x + 8.0, iy, RAIL - 16.0, step - 4.0);
        if on {
            ui.c.rect(x + 9.0, iy + 2.0, RAIL - 18.0, step - 6.0, 13.0, with_alpha(with_alpha(MINT, 0.16), alpha));
        } else if hov {
            ui.c.rect(x + 9.0, iy + 2.0, RAIL - 18.0, step - 6.0, 13.0, with_alpha(SURFACE, alpha));
        }
        let col = if on { MINT } else if hov { TEXT } else { TEXT_3 };
        let tall = false;
        let icy = if tall { iy + step / 2.0 - 7.0 } else { iy + step / 2.0 - 1.0 };
        icons::draw(ui.c, *icon, x + RAIL / 2.0, icy, 15.0, with_alpha(col, alpha));
        if tall {
            ui.c.text(name, x + 4.0, iy + step / 2.0 + 11.0, RAIL - 8.0, 9.0, Weight::Semibold, with_alpha(col, alpha), Align::Center);
        }
        if *tab == Tab::Inbox && m.unread > 0 {
            ui.c.circle(x + RAIL / 2.0 + 9.0, icy - 7.0, 3.5, with_alpha(MINT, alpha));
        }
        ui.hit(x + 8.0, iy, RAIL - 16.0, step - 4.0, Action::Tab(*tab));
    }
    // Close
    ui.icon_button(x + w - 44.0, y + 14.0, 28.0, Icon::Close, Style::Ghost, Action::Collapse);
    let cx = x + RAIL + 20.0;
    let cw = w - RAIL - 38.0;
    match m.tab {
        Tab::Music => music(ui, m, cx, y, cw, h, alpha),
        Tab::Today => today(ui, m, cx, y, cw, h, alpha),
        Tab::Inbox => inbox(ui, m, cx, y, cw, h, alpha),
        Tab::Transfer => transfer(ui, m, cx, y, cw, h, alpha),
        Tab::Focus => focus(ui, m, cx, y, cw, h, alpha),
        Tab::Agent => agent(ui, m, cx, y, cw, h, alpha),
        Tab::Controls => controls(ui, m, cx, y, cw, h, alpha),
        Tab::Settings => settings(ui, m, cx, y, cw, h, alpha),
    }
}

fn title(ui: &mut Ui, s: &str, x: f32, y: f32, alpha: f32) {
    ui.c.text_ex(s, x, y + 32.0, 300.0, 19.0, Weight::Heavy, -0.02, with_alpha(TEXT, alpha), Align::Left, None);
}

fn music(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
    let en = m.en();
    let a = |c: Color| with_alpha(c, alpha);
    let acc = m.media.accent();
    if !m.media.available {
        icons::draw(ui.c, Icon::Music, x + w / 2.0, y + 92.0, 30.0, a(TEXT_3));
        ui.c.text(l(en, "Nothing is playing", "Tidak ada yang diputar"), x, y + 136.0, w, 15.0, Weight::Bold, a(TEXT), Align::Center);
        ui.c.text(l(en, "Play something in Spotify, YouTube or any player.", "Putar sesuatu di Spotify, YouTube, atau pemutar apa saja."), x, y + 160.0, w, 12.0, Weight::Medium, a(TEXT_2), Align::Center);
        return;
    }
    let art = 84.0;
    let ay = y + 22.0;
    match &m.media.art {
        Some(p) => ui.c.picture(p, x, ay, art, art, 22.0, alpha),
        None => {
            ui.c.rect(x, ay, art, art, 22.0, a(with_alpha(acc, 0.25)));
            icons::draw(ui.c, Icon::Music, x + art / 2.0, ay + art / 2.0, 30.0, a(acc));
        }
    }
    let tx = x + art + 16.0;
    let tw = w - art - 56.0;
    ui.c.text(&m.media.title, tx, ay + 22.0, tw, 17.0, Weight::Bold, a(TEXT), Align::Left);
    ui.c.text(&m.media.artist, tx, ay + 44.0, tw, 13.0, Weight::Medium, a(TEXT_2), Align::Left);
    if !m.media.app.is_empty() {
        let app = m.media.app.trim_end_matches(".exe").to_string();
        ui.chip(tx, ay + 60.0, &app, mix(acc, WHITE, 0.3));
    }
    wisp_dots(ui.c, tx + tw - 10.0, ay + 70.0, m.eq_phase, m.media.playing, a(acc), 1.0);

    // Lyrics: previous, current and next line.
    let ly = y + 128.0;
    let cur = m.current_lyric();
    if m.cfg.lyrics && !m.lyrics.lines.is_empty() {
        let lines = &m.lyrics.lines;
        let idx = cur.unwrap_or(0);
        let t = m.lyric_anim.value.clamp(0.0, 1.0);
        let main = cur.map(|i| lines[i].text.clone()).unwrap_or_else(|| "…".into());
        let main = if crate::lyrics::is_instrumental(&main) { "♪".into() } else { main };
        let tr = if m.cfg.translate { cur.and_then(|i| m.lyrics.translated.get(i)).filter(|s| !s.is_empty()) } else { None };
        ui.c.text(&main, x, ly + (1.0 - t) * 6.0, w - 8.0, 16.0, Weight::Bold, a(with_alpha(TEXT, 0.4 + 0.6 * t)), Align::Left);
        let next_y = if let Some(tr) = tr {
            ui.c.text(tr, x, ly + 21.0, w - 8.0, 12.0, Weight::Medium, a(mix(acc, WHITE, 0.45)), Align::Left);
            ly + 40.0
        } else {
            ly + 24.0
        };
        let next = if cur.is_some() { lines.get(idx + 1) } else { lines.first() };
        if let Some(n) = next {
            ui.c.text(&n.text, x, next_y, w - 8.0, 13.0, Weight::Medium, a(TEXT_3), Align::Left);
        }
    } else {
        let msg = if !m.cfg.lyrics {
            l(en, "Lyrics are off in Settings", "Lirik dimatikan di Pengaturan")
        } else if m.lyrics.loading {
            l(en, "Looking for synced lyrics…", "Mencari lirik sinkron…")
        } else {
            l(en, "No synced lyrics for this song", "Belum ada lirik sinkron untuk lagu ini")
        };
        ui.c.text(msg, x, ly + 8.0, w, 13.0, Weight::Medium, a(TEXT_3), Align::Left);
    }

    // Scrubber
    let sy = y + h - 64.0;
    let pos = m.media.position_now(m.now);
    let dur = m.media.duration;
    let frac = if dur > 0.0 { (pos / dur) as f32 } else { 0.0 };
    ui.c.text(&mmss(pos), x, sy, 40.0, 10.5, Weight::Semibold, a(TEXT_2), Align::Left);
    ui.c.text(&if dur > 0.0 { format!("-{}", mmss(dur - pos)) } else { String::new() }, x + w - 44.0, sy, 44.0, 10.5, Weight::Semibold, a(TEXT_2), Align::Right);
    let bx = x + 44.0;
    let bw = w - 92.0;
    ui.bar(bx, sy - 2.5, bw, 5.0, frac, a(WHITE), None);
    if m.media.can_seek && dur > 0.0 {
        for k in 0..20 {
            let f = (k as f32 + 0.5) / 20.0;
            ui.hit(bx + bw * k as f32 / 20.0, sy - 9.0, bw / 20.0, 18.0, Action::Seek(f));
        }
    }
    // Transport and lyric tools
    let by = y + h - 42.0;
    let mid = x + w / 2.0 - 60.0;
    ui.icon_button(mid, by - 4.0, 34.0, Icon::Prev, Style::Ghost, Action::Prev);
    ui.icon_button(mid + 42.0, by - 8.0, 42.0, if m.media.playing { Icon::Pause } else { Icon::Play }, Style::Primary, Action::PlayPause);
    ui.icon_button(mid + 92.0, by - 4.0, 34.0, Icon::Next, Style::Ghost, Action::Next);
    if m.cfg.lyrics && !m.lyrics.lines.is_empty() {
        ui.icon_button(x, by - 2.0, 28.0, Icon::Minus, Style::Ghost, Action::OffsetLyrics(-0.3));
        let off = if m.lyrics.offset == 0.0 { "0.0s".to_string() } else { format!("{:+.1}s", m.lyrics.offset) };
        ui.c.text(&off, x + 28.0, by + 12.0, 40.0, 10.5, Weight::Semibold, a(TEXT_2), Align::Center);
        ui.icon_button(x + 68.0, by - 2.0, 28.0, Icon::Plus, Style::Ghost, Action::OffsetLyrics(0.3));
        let tr_style = if m.cfg.translate { Style::Accent } else { Style::Ghost };
        ui.icon_button(x + w - 62.0, by - 2.0, 28.0, Icon::Translate, tr_style, Action::ToggleTranslate);
        if m.lyrics.candidates.len() > 1 {
            ui.icon_button(x + w - 30.0, by - 2.0, 28.0, Icon::Refresh, Style::Ghost, Action::NextCandidate);
        }
    }
}

fn ago(at: u64, en: bool) -> String {
    let d = crate::pulse::now().saturating_sub(at);
    match d {
        0..=59 => l(en, "now", "baru").into(),
        60..=3599 => format!("{}m", d / 60),
        3600..=86_399 => format!("{}h", d / 3600),
        _ => format!("{}d", d / 86_400),
    }
}

fn inbox(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
    let en = m.en();
    let a = |c: Color| with_alpha(c, alpha);
    title(ui, l(en, "Inbox", "Kotak masuk"), x, y, alpha);
    if m.inbox.is_empty() {
        icons::draw(ui.c, Icon::Bell, x + w / 2.0, y + h / 2.0 - 10.0, 28.0, a(TEXT_3));
        ui.c.text(l(en, "You're all caught up", "Semua sudah terbaca"), x, y + h / 2.0 + 26.0, w, 14.0, Weight::Bold, a(TEXT), Align::Center);
        ui.c.text(l(en, "Files, notes, agent messages and alerts land here.", "File, catatan, pesan agent, dan peringatan muncul di sini."), x, y + h / 2.0 + 48.0, w, 12.0, Weight::Medium, a(TEXT_2), Align::Center);
        return;
    }
    ui.button(x + w - 140.0, y + 18.0, 86.0, 28.0, l(en, "Clear", "Bersihkan"), Style::Quiet, Action::InboxClear);
    let row = 52.0;
    let rows = ((h - 76.0) / row).floor() as usize;
    for (i, n) in m.inbox.iter().take(rows).enumerate() {
        let ry = y + 62.0 + row * i as f32;
        let (icon, col) = match n.kind {
            ToastKind::Info => (Icon::Bell, BLUE),
            ToastKind::File => (Icon::Phone, MINT),
            ToastKind::Agent => (Icon::Sparkle, LILAC),
            ToastKind::Warn => (Icon::Bolt, AMBER),
            ToastKind::Done => (Icon::Check, MINT),
        };
        ui.c.rect(x, ry + 6.0, 36.0, 36.0, 12.0, a(with_alpha(col, 0.16)));
        icons::draw(ui.c, icon, x + 18.0, ry + 24.0, 15.0, a(col));
        ui.c.text(&n.title, x + 48.0, ry + 16.0, w - 96.0, 13.0, Weight::Semibold, a(TEXT), Align::Left);
        ui.c.text(&n.body, x + 48.0, ry + 33.0, w - 60.0, 11.5, Weight::Medium, a(TEXT_2), Align::Left);
        ui.c.text(&ago(n.at, en), x + w - 44.0, ry + 16.0, 44.0, 10.5, Weight::Medium, a(TEXT_3), Align::Right);
    }
}

fn transfer(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
    let en = m.en();
    let a = |c: Color| with_alpha(c, alpha);
    let t = &m.transfer;
    title(ui, l(en, "Phone transfer", "Transfer HP"), x, y, alpha);
    if !t.running {
        icons::draw(ui.c, Icon::Phone, x + 42.0, y + 118.0, 44.0, a(MINT));
        ui.c.text(l(en, "Send files and notes both ways", "Kirim file dan catatan dua arah"), x + 96.0, y + 98.0, w - 96.0, 15.0, Weight::Bold, a(TEXT), Align::Left);
        wrap(ui.c, l(en, "Your phone opens a private page over your Wi-Fi. No app, no cloud, up to 4 GB per file.", "HP-mu membuka halaman privat lewat Wi-Fi. Tanpa aplikasi, tanpa cloud, sampai 4 GB per file."), x + 96.0, y + 124.0, w - 96.0, 12.0, 17.0, 3, a(TEXT_2));
        ui.button(x + 96.0, y + 190.0, 150.0, 34.0, l(en, "Turn on", "Aktifkan"), Style::Accent, Action::TransferToggle);
        ui.c.text(l(en, "Use only on networks you trust.", "Pakai hanya di jaringan yang kamu percaya."), x + 96.0, y + 244.0, w - 96.0, 11.0, Weight::Medium, a(TEXT_3), Align::Left);
        return;
    }
    // QR card
    let qs = 124.0;
    let qy = y + 56.0;
    ui.c.rect(x, qy, qs, qs, 18.0, a(WHITE));
    let n = t.qr.len();
    if n > 0 {
        let cell = (qs - 20.0) / n as f32;
        for (r, rowv) in t.qr.iter().enumerate() {
            for (cidx, on) in rowv.iter().enumerate() {
                if *on {
                    ui.c.rect(x + 10.0 + cidx as f32 * cell, qy + 10.0 + r as f32 * cell, cell + 0.3, cell + 0.3, 0.0, a((12, 14, 16, 255)));
                }
            }
        }
    }
    let rx = x + qs + 18.0;
    let rw = w - qs - 18.0;
    ui.c.text(l(en, "Scan with your phone camera", "Pindai dengan kamera HP"), rx, qy + 12.0, rw, 13.5, Weight::Bold, a(TEXT), Align::Left);
    ui.c.text(&t.url, rx, qy + 32.0, rw, 11.0, Weight::Medium, a(MINT), Align::Left);
    let phones = if t.phones > 0 { format!("{} {}", t.phones, l(en, "phone connected", "HP terhubung")) } else { l(en, "Waiting for a phone", "Menunggu HP").into() };
    ui.c.text(&phones, rx, qy + 50.0, rw, 11.0, Weight::Medium, a(TEXT_2), Align::Left);
    if let Some((ssid, key)) = &t.hotspot {
        ui.c.text(&format!("Wi-Fi: {ssid} · {key}"), rx, qy + 68.0, rw, 11.0, Weight::Medium, a(AMBER), Align::Left);
    }
    let bw = (rw - 16.0) / 3.0;
    ui.button(rx, qy + 88.0, bw, 30.0, l(en, "Copy link", "Salin"), Style::Quiet, Action::TransferCopyLink);
    ui.button(rx + bw + 8.0, qy + 88.0, bw, 30.0, l(en, "Add file", "Tambah"), Style::Quiet, Action::TransferAddFile);
    ui.button(rx + (bw + 8.0) * 2.0, qy + 88.0, bw, 30.0, l(en, "Offline", "Offline"), Style::Quiet, Action::TransferHotspot);
    // Shelf
    let ly = qy + qs + 16.0;
    let rows = ((y + h - 50.0 - ly) / 34.0).floor().max(0.0) as usize;
    if t.items.is_empty() {
        ui.c.text(l(en, "Shelf is empty. Drop a file or send one from the phone.", "Rak kosong. Tambahkan file atau kirim dari HP."), x, ly + 16.0, w, 12.0, Weight::Medium, a(TEXT_3), Align::Left);
    }
    for (i, it) in t.items.iter().take(rows).enumerate() {
        let ry = ly + i as f32 * 34.0;
        let icon = if it.note { Icon::Note } else if it.from_phone { Icon::Phone } else { Icon::Folder };
        icons::draw(ui.c, icon, x + 10.0, ry + 15.0, 13.0, a(TEXT_2));
        ui.c.text(&it.name, x + 28.0, ry + 15.0, w - 160.0, 12.5, Weight::Semibold, a(TEXT), Align::Left);
        if !it.note {
            ui.c.text(&format_size(it.size), x + w - 132.0, ry + 15.0, 64.0, 11.0, Weight::Medium, a(TEXT_3), Align::Right);
        }
        ui.icon_button(x + w - 62.0, ry + 2.0, 26.0, Icon::Folder, Style::Ghost, Action::TransferOpenFile(it.id.clone()));
        ui.icon_button(x + w - 32.0, ry + 2.0, 26.0, Icon::Trash, Style::Ghost, Action::TransferRemove(it.id.clone()));
    }
    ui.button(x + w - 110.0, y + h - 44.0, 110.0, 30.0, l(en, "Turn off", "Matikan"), Style::Danger, Action::TransferToggle);
}

fn focus(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
    let en = m.en();
    let a = |c: Color| with_alpha(c, alpha);
    let f = &m.focus;
    let left = f.remaining(m.now);
    let frac = 1.0 - (left / f.total.max(1.0)) as f32;
    let col = if f.phase == Phase::Work { AMBER } else { MINT };
    let (cx, cy, r) = (x + 74.0, y + h / 2.0, 62.0);
    ui.c.ring(cx, cy, r, 8.0, a((255, 255, 255, 20)));
    ui.c.arc(cx, cy, r, 0.0, std::f32::consts::TAU * frac.max(0.001), 8.0, a(col));
    ui.c.text_ex(&mmss(left), cx - r, cy - 4.0, r * 2.0, 26.0, Weight::Heavy, -0.02, a(TEXT), Align::Center, None);
    let phase = if f.phase == Phase::Work { l(en, "Focus", "Fokus") } else { l(en, "Break", "Istirahat") };
    ui.c.text(phase, cx - r, cy + 22.0, r * 2.0, 11.5, Weight::Semibold, a(col), Align::Center);
    let rx = x + 168.0;
    let rw = w - 168.0;
    ui.c.text_ex(l(en, "Focus timer", "Timer fokus"), rx, y + 46.0, rw, 19.0, Weight::Heavy, -0.02, a(TEXT), Align::Left, None);
    let rounds = format!("{} {}", f.rounds, l(en, "rounds done today", "ronde selesai hari ini"));
    ui.c.text(&rounds, rx, y + 70.0, rw, 12.0, Weight::Medium, a(TEXT_2), Align::Left);
    let chips = [15u32, 25, 45, 50];
    let cw = (rw - 18.0) / 4.0;
    for (i, mins) in chips.iter().enumerate() {
        let on = m.cfg.focus_minutes == *mins;
        let bx = rx + i as f32 * (cw + 6.0);
        let style = if on { Style::Accent } else { Style::Quiet };
        ui.button(bx, y + 98.0, cw, 30.0, &format!("{mins}m"), style, Action::FocusMinutes(*mins));
    }
    let label = if f.running { l(en, "Pause", "Jeda") } else if f.active() { l(en, "Resume", "Lanjut") } else { l(en, "Start", "Mulai") };
    ui.button(rx, y + 146.0, rw - 98.0, 38.0, label, Style::Primary, Action::FocusStartPause);
    ui.button(rx + rw - 90.0, y + 146.0, 90.0, 38.0, l(en, "Reset", "Ulang"), Style::Quiet, Action::FocusReset);
    ui.c.text(l(en, "Keeps running when the island hides in fullscreen.", "Tetap berjalan saat island sembunyi di layar penuh."), rx, y + 206.0, rw, 11.0, Weight::Medium, a(TEXT_3), Align::Left);
}

fn agent(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
    let en = m.en();
    let a = |c: Color| with_alpha(c, alpha);
    let now = crate::pulse::now();
    let snap = &m.pulse[m.pulse_source];
    title(ui, "Agent Pulse", x, y, alpha);
    let fresh = snap.fresh(now);
    let age = now.saturating_sub(snap.updated_at);
    let status = if m.cfg.pulse_masked {
        l(en, "Hidden", "Disembunyikan").to_string()
    } else if snap.is_empty() {
        l(en, "Not connected", "Belum terhubung").to_string()
    } else if !fresh {
        format!("{} · {}", l(en, "Stale", "Usang"), crate::pulse::span(age))
    } else if age < 60 {
        l(en, "Just now", "Baru saja").into()
    } else {
        format!("{} {}", crate::pulse::span(age), l(en, "ago", "lalu"))
    };
    ui.c.text(&status, x + w - 230.0, y + 32.0, 180.0, 11.5, Weight::Semibold, a(if fresh && !m.cfg.pulse_masked { MINT } else { TEXT_3 }), Align::Right);
    let seg: Vec<(&str, bool, Action)> = crate::pulse::SOURCES.iter().enumerate().map(|(i, s)| (*s, m.pulse_source == i, Action::PulseSource(i))).collect();
    ui.segmented(x, y + 54.0, w, 32.0, &seg);
    for (i, s) in m.pulse.iter().enumerate() {
        if !m.cfg.pulse_masked && s.low(now, m.cfg.pulse_alert) {
            let sw = (w - 4.0) / 3.0;
            ui.c.circle(x + 2.0 + sw * (i as f32 + 1.0) - 12.0, y + 70.0, 3.0, a(AMBER));
        }
    }
    if let Some(act) = &m.activity {
        let ay = y + h - 86.0;
        ui.c.rect(x, ay, w, 0.0, 0.0, a(SURFACE));
        let p = act.progress.map(|p| format!(" · {p}%")).unwrap_or_default();
        ui.c.text(&format!("{}{p}", act.title), x, ay - 6.0, w, 11.5, Weight::Semibold, a(LILAC), Align::Left);
    }
    let area_y = y + 98.0;
    let area_h = h - 98.0 - 92.0;
    if m.cfg.pulse_masked || snap.is_empty() {
        let (head, body) = if m.cfg.pulse_masked {
            (l(en, "Values hidden", "Angka disembunyikan"), l(en, "Press Show when you're ready.", "Tekan Tampilkan kalau sudah siap."))
        } else {
            match m.pulse_source {
                0 => (l(en, "Connect Codex", "Hubungkan Codex"), l(en, "Press Sync and pick codex.exe from your Codex CLI.", "Tekan Sinkron lalu pilih codex.exe dari Codex CLI.")),
                1 => (l(en, "Connect Claude Code", "Hubungkan Claude Code"), l(en, "Set your status line to: Wisp.exe --usage claude", "Atur status line ke: Wisp.exe --usage claude")),
                _ => (l(en, "Connect any agent", "Hubungkan agent lain"), l(en, "Pipe JSON to Wisp.exe --usage custom, or use the MCP tool.", "Kirim JSON ke Wisp.exe --usage custom, atau pakai alat MCP.")),
            }
        };
        icons::draw(ui.c, Icon::Pulse, x + w / 2.0, area_y + area_h / 2.0 - 22.0, 26.0, a(if m.cfg.pulse_masked { TEXT_3 } else { MINT }));
        ui.c.text(head, x, area_y + area_h / 2.0 + 10.0, w, 14.0, Weight::Bold, a(TEXT), Align::Center);
        ui.c.text(body, x, area_y + area_h / 2.0 + 30.0, w, 11.5, Weight::Medium, a(TEXT_2), Align::Center);
    } else {
        let n = snap.windows.len() as f32;
        let gap = 8.0;
        let card_h = ((area_h - gap * (n - 1.0)) / n).min(70.0);
        let start = area_y + (area_h - card_h * n - gap * (n - 1.0)) / 2.0;
        for (i, win) in snap.windows.iter().enumerate() {
            let top = start + (card_h + gap) * i as f32;
            let expired = win.resets_at.is_some_and(|r| r <= now);
            let col = if !fresh || expired {
                TEXT_3
            } else if win.session_only {
                BLUE
            } else if win.left <= m.cfg.pulse_alert {
                AMBER
            } else {
                MINT
            };
            ui.c.rect(x, top, w, card_h, 16.0, a(SURFACE));
            let compact = card_h < 56.0;
            let ty = top + if compact { card_h * 0.38 } else { 22.0 };
            let lw = ui.label(&win.label, x + 16.0, ty, 100.0, 14.0, Weight::Bold, a(TEXT));
            let desc = if expired {
                l(en, "Reset passed", "Sudah reset").to_string()
            } else if let Some(r) = win.resets_at {
                format!("{} {}", l(en, "resets in", "reset dalam"), crate::pulse::span(r - now))
            } else if win.session_only {
                l(en, "this session", "sesi ini").into()
            } else {
                String::new()
            };
            ui.label(&desc, x + 26.0 + lw, ty, w - 200.0, 11.5, Weight::Medium, a(TEXT_2));
            let big = if compact { 17.0 } else { 22.0 };
            let unit = l(en, "left", "sisa");
            let uw = ui.c.measure(unit, 11.0, Weight::Medium);
            ui.c.text(unit, x + w - 16.0 - uw, ty + 2.0, uw, 11.0, Weight::Medium, a(TEXT_2), Align::Right);
            ui.c.text_ex(&format!("{}%", win.left), x + w - 140.0 - uw, ty, 120.0, big, Weight::Heavy, -0.03, a(col), Align::Right, None);
            let bh = if compact { 5.0 } else { 7.0 };
            let marker = (!win.session_only && !expired).then_some(m.cfg.pulse_alert as f32 / 100.0);
            ui.bar(x + 16.0, top + card_h - if compact { 11.0 } else { 18.0 }, w - 32.0, bh, if expired { 0.0 } else { win.left as f32 / 100.0 }, a(col), marker);
        }
    }
    let note = if !m.pulse_note.is_empty() {
        m.pulse_note.clone()
    } else if snap.low(now, m.cfg.pulse_alert) {
        format!("{} {}%", l(en, "Low quota: alert below", "Kuota menipis: peringatan di bawah"), m.cfg.pulse_alert)
    } else {
        l(en, "Local cache only. Wisp never reads your tokens.", "Hanya cache lokal. Wisp tidak pernah membaca token.").into()
    };
    ui.c.text(&note, x, y + h - 74.0, w, 11.0, Weight::Medium, a(TEXT_3), Align::Left);
    let by = y + h - 52.0;
    ui.button(x, by, 100.0, 32.0, if m.cfg.pulse_masked { l(en, "Show", "Tampilkan") } else { l(en, "Hide", "Sembunyi") }, Style::Quiet, Action::PulseMask);
    let watching = m.cfg.pulse_watch == Some(m.pulse_source);
    ui.button(x + 108.0, by, 104.0, 32.0, if watching { l(en, "Unpin", "Lepas") } else { l(en, "Pin to idle", "Sematkan") }, if watching { Style::Accent } else { Style::Quiet }, Action::PulseWatch);
    let sync = match m.pulse_source {
        0 if m.pulse_syncing => l(en, "Syncing…", "Sinkron…"),
        0 => l(en, "Sync Codex", "Sinkron Codex"),
        _ => l(en, "Reload", "Muat ulang"),
    };
    ui.button(x + w - 130.0, by, 130.0, 32.0, sync, Style::Primary, Action::PulseSync);
}

fn gauge(ui: &mut Ui, cx: f32, cy: f32, r: f32, frac: f32, label: &str, value: &str, col: Color, alpha: f32) {
    let a = |c: Color| with_alpha(c, alpha);
    let start = -2.35;
    let sweep = 4.7;
    ui.c.arc(cx, cy, r, start, sweep, 7.0, a((255, 255, 255, 22)));
    ui.c.arc(cx, cy, r, start, sweep * frac.clamp(0.002, 1.0), 7.0, a(col));
    ui.c.text_ex(value, cx - r, cy - 2.0, r * 2.0, 17.0, Weight::Heavy, -0.02, a(TEXT), Align::Center, None);
    ui.c.text(label, cx - r, cy + 17.0, r * 2.0, 10.5, Weight::Semibold, a(TEXT_2), Align::Center);
}

fn controls(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
    let en = m.en();
    let a = |c: Color| with_alpha(c, alpha);
    let s = &m.stats;
    title(ui, l(en, "System", "Sistem"), x, y, alpha);
    gauge(ui, x + 44.0, y + 104.0, 36.0, s.cpu / 100.0, "CPU", &format!("{:.0}%", s.cpu), if s.cpu > 80.0 { AMBER } else { MINT }, alpha);
    gauge(ui, x + 136.0, y + 104.0, 36.0, s.ram_pct / 100.0, "RAM", &format!("{:.0}%", s.ram_pct), if s.ram_pct > 85.0 { AMBER } else { BLUE }, alpha);
    let ix = x + 196.0;
    let iw = w - 196.0;
    let info = [
        (l(en, "Memory", "Memori"), format!("{:.1} / {:.1} GB", s.ram_used_gb, s.ram_total_gb)),
        (l(en, "Wisp uses", "Wisp memakai"), format!("{:.1} MB", s.own_mb)),
        ("Ping", match (s.ping_running, s.ping_ms) {
            (true, _) => "…".into(),
            (_, Some(ms)) => format!("{ms} ms"),
            _ => l(en, "tap to test", "ketuk untuk tes").into(),
        }),
        (l(en, "Battery", "Baterai"), match s.battery {
            Some((p, c)) => format!("{p}%{}", if c { l(en, " charging", " mengisi") } else { "" }),
            None => l(en, "plugged in", "listrik").into(),
        }),
    ];
    for (i, (k, v)) in info.iter().enumerate() {
        let ry = y + 66.0 + i as f32 * 22.0;
        ui.c.text(k, ix, ry, iw / 2.0, 11.5, Weight::Medium, a(TEXT_2), Align::Left);
        ui.c.text(v, ix + iw / 2.0 - 20.0, ry, iw / 2.0 + 20.0, 11.5, Weight::Semibold, a(TEXT), Align::Right);
    }
    ui.hit(ix, y + 66.0 + 2.0 * 22.0 - 10.0, iw, 20.0, Action::Ping);
    // Audio output
    let oy = y + 168.0;
    ui.caption(l(en, "Sound output", "Output suara"), x, oy);
    let mut ox = x;
    for o in m.outputs.iter().take(4) {
        let label = o.name.clone();
        let bw = (ui.c.measure(&label, 12.0, Weight::Semibold) + 34.0).min(w / 2.0);
        if ox + bw > x + w {
            break;
        }
        let hov = ui.hovered(ox, oy + 12.0, bw, 30.0);
        ui.c.rect(ox, oy + 12.0, bw, 30.0, 12.0, a(if o.default { with_alpha(MINT, 0.18) } else if hov { SURFACE_HI } else { SURFACE }));
        let icon = match o.kind {
            Some(DeviceKind::Headphones) => Icon::Headphones,
            Some(DeviceKind::Bluetooth) => Icon::Bluetooth,
            Some(DeviceKind::Display) => Icon::Screen,
            _ => Icon::Speaker,
        };
        icons::draw(ui.c, icon, ox + 15.0, oy + 27.0, 12.0, a(if o.default { MINT } else { TEXT_2 }));
        ui.c.text(&label, ox + 26.0, oy + 27.0, bw - 32.0, 12.0, Weight::Semibold, a(if o.default { MINT } else { TEXT }), Align::Left);
        ui.hit(ox, oy + 12.0, bw, 30.0, Action::AudioOut(o.id.clone()));
        ox += bw + 8.0;
    }
    if m.outputs.is_empty() {
        ui.c.text(l(en, "No sound devices found", "Tidak ada perangkat suara"), x, oy + 27.0, w, 12.0, Weight::Medium, a(TEXT_3), Align::Left);
    }
    // Quick actions
    let qy = y + h - 76.0;
    let tiles: [(Icon, &str, Action, bool); 5] = [
        (if m.mic_muted == Some(true) { Icon::MicOff } else { Icon::Mic }, l(en, "Mic", "Mik"), Action::MicToggle, m.mic_muted == Some(true)),
        (Icon::Sparkle, l(en, "Voice", "Suara"), Action::VoiceToggle, false),
        (Icon::Screen, l(en, "Capture", "Tangkap"), Action::Screenshot, false),
        (Icon::Lock, l(en, "Lock", "Kunci"), Action::Lock, false),
        (Icon::Moon, l(en, "Sleep", "Tidur"), Action::Sleep, false),
    ];
    let tw = (w - 8.0 * 4.0) / 5.0;
    for (i, (icon, label, act, warn)) in tiles.iter().enumerate() {
        let tx = x + i as f32 * (tw + 8.0);
        let hov = ui.hovered(tx, qy, tw, 58.0);
        ui.c.rect(tx, qy, tw, 58.0, 16.0, a(if *warn { (255, 92, 82, 34) } else if hov { SURFACE_HI } else { SURFACE }));
        icons::draw(ui.c, *icon, tx + tw / 2.0, qy + 22.0, 16.0, a(if *warn { RED } else { TEXT }));
        ui.c.text(label, tx, qy + 44.0, tw, 10.5, Weight::Semibold, a(TEXT_2), Align::Center);
        ui.hit(tx, qy, tw, 58.0, act.clone());
    }
}

fn settings(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
    let en = m.en();
    let a = |c: Color| with_alpha(c, alpha);
    let c = &m.cfg;
    title(ui, l(en, "Settings", "Pengaturan"), x, y, alpha);
    ui.segmented(x + w - 196.0, y + 18.0, 150.0, 28.0, &[
        ("ID", !c.en(), Action::Toggle(Setting::Language)),
        ("EN", c.en(), Action::Toggle(Setting::Language)),
    ]);
    let rows: [(&str, bool, Setting); 11] = [
        (l(en, "Synced lyrics", "Lirik sinkron"), c.lyrics, Setting::Lyrics),
        (l(en, "Translate lyrics", "Terjemahkan lirik"), c.translate, Setting::Translate),
        (l(en, "Volume and battery HUD", "HUD volume dan baterai"), c.hud, Setting::Hud),
        (l(en, "Date next to the clock", "Tanggal di samping jam"), c.clock_date, Setting::ClockDate),
        (l(en, "Show downloads", "Tampilkan unduhan"), c.downloads, Setting::Downloads),
        (l(en, "Mic and camera dots", "Titik mikrofon dan kamera"), c.privacy_dots, Setting::PrivacyDots),
        (l(en, "Slim when a window is maximized", "Ramping saat jendela penuh"), c.compact_when_maximized, Setting::Compact),
        (l(en, "Hide in fullscreen", "Sembunyi di layar penuh"), c.hide_in_fullscreen, Setting::HideFullscreen),
        (l(en, "Banners", "Banner notifikasi"), c.notifications, Setting::Notifications),
        (l(en, "Voice typing (Alt+Shift+Space)", "Ketik suara (Alt+Shift+Space)"), c.voice, Setting::Voice),
        (l(en, "Start with Windows", "Mulai bersama Windows"), c.autostart, Setting::Autostart),
    ];
    let top = y + 58.0;
    let row = 30.0;
    for (i, (label, on, s)) in rows.iter().enumerate() {
        let ry = top + i as f32 * row;
        if ui.hovered(x - 8.0, ry, w + 16.0, row) {
            ui.c.rect(x - 8.0, ry + 1.0, w + 16.0, row - 2.0, 10.0, a((255, 255, 255, 8)));
        }
        ui.c.text(label, x, ry + row / 2.0, w - 60.0, 13.0, Weight::Medium, a(TEXT), Align::Left);
        ui.switch(x + w - 40.0, ry + (row - 23.0) / 2.0, *on, Action::Toggle(*s));
        ui.hit(x - 8.0, ry, w - 40.0, row, Action::Toggle(*s));
    }
    let fy = top + rows.len() as f32 * row + 8.0;
    ui.c.text(l(en, "Shape", "Bentuk"), x, fy + 14.0, 80.0, 13.0, Weight::Medium, a(TEXT), Align::Left);
    let pill = c.shape == crate::config::Shape::Pill;
    ui.segmented(x + 70.0, fy, 150.0, 28.0, &[
        ("Pill", pill, Action::Toggle(Setting::Shape)),
        ("Notch", !pill, Action::Toggle(Setting::Shape)),
    ]);
    let mon = match c.monitor.as_str() {
        "primary" => l(en, "Main screen", "Layar utama").to_string(),
        "cursor" => l(en, "Follow cursor", "Ikuti kursor").to_string(),
        n => format!("{} {n}", l(en, "Screen", "Layar")),
    };
    ui.button(x + w - 150.0, fy, 150.0, 28.0, &mon, Style::Quiet, Action::Toggle(Setting::Monitor));
    let by = y + h - 46.0;
    ui.button(x, by, 120.0, 30.0, l(en, "More settings", "Lainnya"), Style::Quiet, Action::OpenSettings);
    ui.button(x + 128.0, by, 100.0, 30.0, l(en, "Data folder", "Folder data"), Style::Ghost, Action::OpenFolder);
    if let Some((ver, _)) = &m.update {
        ui.chip(x + 240.0, by + 6.0, &format!("v{ver} {}", l(en, "available", "tersedia")), MINT);
    }
    ui.button(x + w - 80.0, by, 80.0, 30.0, l(en, "Quit", "Keluar"), Style::Danger, Action::Quit);
}

fn today(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, _h: f32, alpha: f32) {
    let en = m.en();
    let a = |c: Color| with_alpha(c, alpha);
    let d = &m.day;
    title(ui, l(en, "Today", "Hari ini"), x, y, alpha);
    ui.c.text(&m.date, x + 104.0, y + 33.0, 120.0, 12.5, Weight::Medium, a(TEXT_3), Align::Left);
    // Weather chip; a click moves to the next city.
    let chip = match (&d.weather, m.cfg.weather) {
        (Some(wx), true) => format!("{}  {:.0}°  {}", d.city, wx.temp, crate::day::weather_word(wx.code, en)),
        _ => d.city.clone(),
    };
    let cwid = ui.c.measure(&chip, 12.0, Weight::Semibold) + 26.0;
    let cxp = x + w - 46.0 - cwid;
    let hov = ui.hovered(cxp, y + 19.0, cwid, 28.0);
    ui.c.rect(cxp, y + 19.0, cwid, 28.0, 14.0, a(if hov { SURFACE_HI } else { SURFACE }));
    ui.c.text(&chip, cxp, y + 33.0, cwid, 12.0, Weight::Semibold, a(TEXT_2), Align::Center);
    ui.hit(cxp, y + 19.0, cwid, 28.0, Action::CityNext);

    // The sun's path for today, with where it is now.
    let py = y + 62.0;
    ui.c.rect(x, py, w, 100.0, 18.0, a(SURFACE));
    let (bx0, bx1, base, peak) = (x + 70.0, x + w - 70.0, py + 70.0, 50.0);
    let arc = |t: f32| (bx0 + (bx1 - bx0) * t, base - peak * (std::f32::consts::PI * t).sin());
    let pts: Vec<(f32, f32)> = (0..=40).map(|i| arc(i as f32 / 40.0)).collect();
    ui.c.line(&[(x + 18.0, base), (x + w - 18.0, base)], 1.0, a(HAIRLINE));
    ui.c.line(&pts, 2.0, a(TRACK));
    let now = d.now_min as f32;
    let line = match d.sun {
        crate::day::Sun::Day { rise, set } => {
            let (r, st) = (rise as f32, set as f32);
            ui.c.text(&crate::day::hhmm(rise), x + 18.0, base + 14.0, 60.0, 12.0, Weight::Semibold, a(TEXT_2), Align::Left);
            ui.c.text(&crate::day::hhmm(set), x + w - 78.0, base + 14.0, 60.0, 12.0, Weight::Semibold, a(TEXT_2), Align::Right);
            ui.c.text(l(en, "sunrise", "terbit"), x + 18.0, base - 12.0, 60.0, 10.5, Weight::Medium, a(TEXT_3), Align::Left);
            ui.c.text(l(en, "sunset", "terbenam"), x + w - 78.0, base - 12.0, 60.0, 10.5, Weight::Medium, a(TEXT_3), Align::Right);
            let fmt = |m: i32| if m >= 60 { format!("{}{} {}m", m / 60, l(en, "h", "j"), m % 60) } else { format!("{m}m") };
            if now >= r && now < st {
                let t = (now - r) / (st - r).max(1.0);
                let n = (t * 40.0).round() as usize;
                ui.c.line(&pts[..=n.min(40)], 2.4, a(AMBER));
                let (sx, sy) = arc(t);
                ui.c.circle(sx, sy, 11.0, a(with_alpha(AMBER, 0.18)));
                ui.c.circle(sx, sy, 5.5, a(AMBER));
                format!("{} {}", fmt(set - d.now_min), l(en, "of daylight left", "lagi sebelum matahari terbenam"))
            } else {
                let until = if now < r { rise - d.now_min } else { rise + 1440 - d.now_min };
                let (mx, my) = (x + w / 2.0, base + 2.0);
                ui.c.circle(mx, my, 5.0, a(LILAC));
                ui.c.circle(mx + 2.4, my - 1.6, 4.2, a((20, 22, 27, 255)));
                format!("{} {}", l(en, "Sunrise in", "Matahari terbit dalam"), fmt(until))
            }
        }
        crate::day::Sun::AlwaysUp => l(en, "The sun stays up all day", "Matahari tidak terbenam hari ini").to_string(),
        crate::day::Sun::AlwaysDown => l(en, "The sun stays down all day", "Matahari tidak terbit hari ini").to_string(),
    };
    ui.c.text(&line, x + 80.0, base + 14.0, w - 160.0, 12.5, Weight::Semibold, a(TEXT), Align::Center);

    // World clock.
    let cy0 = py + 112.0;
    let n = d.clocks.len().max(1) as f32;
    let cw = (w - 8.0 * (n - 1.0)) / n;
    for (i, (name, time, diff)) in d.clocks.iter().enumerate() {
        let cx0 = x + i as f32 * (cw + 8.0);
        ui.c.rect(cx0, cy0, cw, 54.0, 14.0, a(SURFACE));
        ui.c.text(name, cx0 + 14.0, cy0 + 17.0, cw - 60.0, 11.0, Weight::Semibold, a(TEXT_3), Align::Left);
        ui.c.text(&crate::day::offset_label(*diff), cx0 + cw - 64.0, cy0 + 17.0, 50.0, 11.0, Weight::Medium, a(TEXT_3), Align::Right);
        ui.c.text(time, cx0 + 14.0, cy0 + 37.0, cw - 28.0, 16.0, Weight::Bold, a(TEXT), Align::Left);
    }

    // Water: one drop per glass, tap to add.
    let goal = m.cfg.water_goal.max(1);
    let wy = cy0 + 76.0;
    ui.c.text(l(en, "WATER", "AIR MINUM"), x, wy, 100.0, 10.5, Weight::Bold, a(TEXT_3), Align::Left);
    let gap = 15.0;
    let wx0 = x + w - 34.0 - goal as f32 * gap;
    for i in 0..goal {
        let dx = wx0 + i as f32 * gap;
        if i < d.water {
            ui.c.circle(dx, wy, 4.5, a(BLUE));
        } else {
            ui.c.ring(dx, wy, 4.0, 1.4, a(TRACK));
        }
    }
    ui.icon_button(x + w - 28.0, wy - 14.0, 28.0, Icon::Drop, Style::Ghost, Action::WaterAdd);

    // To-do list.
    let ty = wy + 22.0;
    ui.c.text(l(en, "TO-DO", "TUGAS"), x, ty + 8.0, 100.0, 10.5, Weight::Bold, a(TEXT_3), Align::Left);
    ui.button(x + w - 76.0, ty - 4.0, 76.0, 26.0, l(en, "Edit", "Ubah"), Style::Quiet, Action::TodoEdit);
    let open = d.todos.iter().filter(|t| !t.done).count();
    if d.todos.is_empty() {
        ui.c.text(l(en, "Nothing yet. Add items from Edit or with wisp todo.", "Belum ada. Tambah lewat Ubah atau perintah wisp todo."), x, ty + 44.0, w, 12.5, Weight::Medium, a(TEXT_3), Align::Left);
        return;
    }
    if open == 0 {
        ui.c.text(l(en, "All done", "Semua beres"), x + 60.0, ty + 8.0, 140.0, 10.5, Weight::Bold, a(MINT), Align::Left);
    }
    for (i, t) in d.todos.iter().take(3).enumerate() {
        let ry = ty + 22.0 + i as f32 * 34.0;
        let hov = ui.hovered(x - 6.0, ry, w + 6.0, 32.0);
        if hov {
            ui.c.rect(x - 6.0, ry, w + 6.0, 32.0, 10.0, a(SURFACE));
        }
        let bx = x + 9.0;
        let by = ry + 16.0;
        if t.done {
            ui.c.circle(bx, by, 8.0, a(MINT));
            icons::draw(ui.c, Icon::Check, bx, by, 10.0, a((8, 9, 11, 255)));
        } else {
            ui.c.ring(bx, by, 7.5, 1.5, a(TEXT_3));
        }
        let col = if t.done { TEXT_3 } else { TEXT };
        let tag = match (t.at, t.daily) {
            (Some(at), true) => format!("{} · {}", crate::day::hhmm(at), l(en, "daily", "harian")),
            (Some(at), false) => crate::day::hhmm(at),
            (None, true) => l(en, "daily", "harian").to_string(),
            (None, false) => String::new(),
        };
        let tagw = if tag.is_empty() { 0.0 } else { ui.c.measure(&tag, 11.0, Weight::Medium) + 8.0 };
        ui.c.text(&t.title, x + 28.0, by, w - 36.0 - tagw, 13.0, Weight::Medium, a(col), Align::Left);
        if t.done {
            let tw = ui.c.measure(&t.title, 13.0, Weight::Medium).min(w - 36.0 - tagw);
            ui.c.rect(x + 28.0, by - 0.5, tw, 1.2, 0.6, a(TEXT_3));
        }
        if !tag.is_empty() {
            ui.c.text(&tag, x + w - tagw, by, tagw, 11.0, Weight::Medium, a(TEXT_3), Align::Right);
        }
        ui.hit(x - 6.0, ry, w + 6.0, 32.0, Action::TodoToggle(t.id));
    }
    if d.todos.len() > 3 {
        ui.c.text(&format!("+{} {}", d.todos.len() - 3, l(en, "more", "lagi")), x + 28.0, ty + 22.0 + 3.0 * 34.0 + 8.0, 200.0, 11.5, Weight::Medium, a(TEXT_3), Align::Left);
    }
}
