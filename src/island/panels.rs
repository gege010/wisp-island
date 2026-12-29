//! The open island: a rail of sections on the left, the chosen panel on the right.

use crate::gfx::{Color, mix, with_alpha};
use crate::icons::{self, Icon};
use crate::island::model::*;
use crate::island::render::{format_size, mmss, wisp_dots, wrap};
use crate::island::widgets::{Style, Ui};
use crate::text::{Align, Weight};
use crate::theme::*;

pub const RAIL: f32 = 58.0;

/// The sections in rail order.
pub const TABS: [(Tab, Icon); 9] = [
    (Tab::Music, Icon::Music),
    (Tab::Today, Icon::Calendar),
    (Tab::Inbox, Icon::Bell),
    (Tab::Clip, Icon::Clip),
    (Tab::Transfer, Icon::Tray),
    (Tab::Focus, Icon::Timer),
    (Tab::Agent, Icon::Pulse),
    (Tab::Controls, Icon::Sliders),
    (Tab::Settings, Icon::Gear),
];

pub fn draw(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
    // Rail
    ui.c.rect(x + RAIL - 0.5, y + 18.0, 1.0, h - 36.0, 0.5, with_alpha(HAIRLINE, alpha));

    let n = TABS.len() as f32;
    let step = ((h - 28.0) / n).min(41.0);
    let top = y + 14.0 + ((h - 28.0) - step * n) / 2.0;
    for (i, (tab, icon)) in TABS.iter().enumerate() {
        let iy = top + step * i as f32;
        let on = m.tab == *tab;
        let hov = ui.hovered(x + 8.0, iy, RAIL - 16.0, step - 4.0);
        if on {
            ui.c.rect(x + 9.0, iy + 2.0, RAIL - 18.0, step - 6.0, 13.0, with_alpha(with_alpha(MINT, 0.16), alpha));
        } else if hov {
            ui.c.rect(x + 9.0, iy + 2.0, RAIL - 18.0, step - 6.0, 13.0, with_alpha(SURFACE, alpha));
        }
        let col = if on { MINT } else if hov { TEXT } else { TEXT_3 };
        let icy = iy + step / 2.0 - 1.0;
        icons::draw(ui.c, *icon, x + RAIL / 2.0, icy, 15.0, with_alpha(col, alpha));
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
        Tab::Clip => clip(ui, m, cx, y, cw, h, alpha),
        Tab::Inbox => inbox(ui, m, cx, y, cw, h, alpha),
        Tab::Transfer => transfer(ui, m, cx, y, cw, h, alpha),
        Tab::Focus => focus(ui, m, cx, y, cw, h, alpha),
        Tab::Agent => agent(ui, m, cx, y, cw, h, alpha),
        Tab::Controls => controls(ui, m, cx, y, cw, h, alpha),
        Tab::Settings => settings(ui, m, cx, y, cw, h, alpha),
    }
    // What a button just did ("Link copied"), while the panel is open.
    if let Some(t) = m.toast.as_ref().filter(|t| t.until > m.now && w > 340.0) {
        let (tw, bw) = (ui.c.measure(&t.title, 12.0, Weight::Bold), ui.c.measure(&t.body, 12.0, Weight::Medium));
        let full = (tw + bw + if t.body.is_empty() { 28.0 } else { 38.0 }).max(180.0).min(w - 130.0);
        let (px, py) = (x + RAIL + 12.0, y + 18.0);
        ui.c.rect(px, py, full, 30.0, 12.0, with_alpha((62, 66, 75, 255), alpha));
        ui.c.text(&t.title, px + 14.0, py + 15.0, full - 28.0, 12.0, Weight::Bold, with_alpha(TEXT, alpha), Align::Left);
        if full - tw - 38.0 > 20.0 {
            ui.c.text(&t.body, px + 24.0 + tw, py + 15.0, full - tw - 38.0, 12.0, Weight::Medium, with_alpha(TEXT_2, alpha), Align::Left);
        }
    }
    tooltip(ui, m, x, y, w);
}

/// What a symbol without a caption does.
fn hint(a: &Action, m: &Island) -> Option<&'static str> {
    let en = m.en();
    Some(match a {
        Action::Tab(Tab::Music) => l(en, "Music", "Musik"),
        Action::Tab(Tab::Today) => l(en, "Today", "Hari ini"),
        Action::Tab(Tab::Inbox) => l(en, "Inbox", "Kotak masuk"),
        Action::Tab(Tab::Transfer) => l(en, "Shelf and phone", "Rak dan HP"),
        Action::Tab(Tab::Clip) => l(en, "Clipboard (Alt+Shift+V)", "Clipboard (Alt+Shift+V)"),
        Action::Tab(Tab::Focus) => l(en, "Timer and alarm", "Timer dan alarm"),
        Action::Tab(Tab::Agent) => "Agent",
        Action::Tab(Tab::Controls) => l(en, "System", "Sistem"),
        Action::Tab(Tab::Settings) => l(en, "Settings", "Pengaturan"),
        Action::Collapse => l(en, "Close (Esc)", "Tutup (Esc)"),
        Action::Prev => l(en, "Previous song", "Lagu sebelumnya"),
        Action::Next => l(en, "Next song", "Lagu berikutnya"),
        Action::PlayPause if m.media.playing => l(en, "Pause (Space)", "Jeda (Spasi)"),
        Action::PlayPause => l(en, "Play (Space)", "Putar (Spasi)"),
        Action::OffsetLyrics(d) if *d < 0.0 => l(en, "Lyrics later", "Lirik lebih lambat"),
        Action::OffsetLyrics(_) => l(en, "Lyrics earlier", "Lirik lebih cepat"),
        Action::LyricHere(_) => l(en, "Click while this line is sung", "Klik saat baris ini dinyanyikan"),
        Action::ToggleTranslate if m.cfg.translate => l(en, "Hide translation", "Sembunyikan terjemahan"),
        Action::ToggleTranslate => l(en, "Translate lyrics", "Terjemahkan lirik"),
        Action::NextCandidate => l(en, "Try other lyrics", "Coba lirik lain"),
        Action::WaterAdd => l(en, "Add a glass", "Tambah segelas"),
        Action::CityStep(d) if *d < 0 => l(en, "Previous city", "Kota sebelumnya"),
        Action::CityStep(_) => l(en, "Next city", "Kota berikutnya"),
        Action::CityEdit => l(en, "Choose your city", "Pilih kotamu"),
        Action::AlarmDelete(_) => l(en, "Delete", "Hapus"),
        Action::TransferOpenFile(id) if m.transfer.items.iter().any(|i| i.id == *id && i.note) => l(en, "Copy the note", "Salin catatan"),
        Action::TransferOpenFile(_) => l(en, "Show in folder", "Tampilkan di folder"),
        Action::TransferRemove(id) if m.transfer.items.iter().any(|i| i.id == *id && i.from_phone && !i.note) => l(en, "Move to Recycle Bin", "Pindahkan ke Recycle Bin"),
        Action::TransferRemove(_) => l(en, "Take off the shelf", "Keluarkan dari rak"),
        Action::WaterSet(n) if *n == m.day.water => l(en, "Take one back", "Kurangi satu"),
        Action::PulseMask if m.cfg.pulse_masked => l(en, "Show the numbers", "Tampilkan angkanya"),
        Action::PulseMask => l(en, "Hide the numbers, for example while sharing your screen", "Sembunyikan angka, misalnya saat berbagi layar"),
        Action::PulseWatch if m.cfg.pulse_watch != Some(m.pulse_source) => l(en, "Keep this quota on the closed island", "Tampilkan kuota ini di island yang tertutup"),
        Action::VoiceToggle => l(en, "Dictate into the app you were using", "Dikte ke aplikasi yang tadi kamu pakai"),
        Action::Screenshot => l(en, "Save and copy a picture of the screen", "Simpan dan salin gambar layar"),
        Action::TransferHotspot if m.transfer.hotspot.is_some() => l(en, "Turn the hotspot off", "Matikan hotspot"),
        Action::TransferHotspot => l(en, "No Wi-Fi? This PC makes its own", "Tidak ada Wi-Fi? PC ini membuatnya sendiri"),
        Action::PlayerNext => l(en, "Show another player", "Tampilkan pemutar lain"),
        Action::FocusSkip if m.focus.phase == Phase::Work => l(en, "Go to the break", "Langsung istirahat"),
        Action::FocusSkip => l(en, "Skip the break", "Lewati istirahat"),
        Action::FocusReset => l(en, "Start over", "Ulang dari awal"),
        Action::ClipPin(id) if m.clips.get(*id).is_some_and(|c| c.pinned) => l(en, "Unpin", "Lepas sematan"),
        Action::ClipPin(_) => l(en, "Pin: stays after a restart", "Sematkan: tetap ada setelah restart"),
        Action::ClipDelete(_) => l(en, "Delete", "Hapus"),
        Action::ClipClear => l(en, "Clear; pinned things stay", "Bersihkan; yang disematkan tetap ada"),
        Action::MonthStep(0) => l(en, "Back to today", "Kembali ke hari ini"),
        Action::Ping => l(en, "Test the connection", "Tes koneksi"),
        _ => return None,
    })
}

/// Names the symbol under the mouse, on top of everything.
fn tooltip(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32) {
    let Some(p) = ui.hover.filter(|_| m.scrub.is_none()) else { return };
    let Some((h, a)) = ui.hits.iter().rev().find(|(h, _)| crate::gfx::rect_contains(h.x, h.y, h.w, h.h, p)) else { return };
    // The rows of the inbox lead to a section too, but they already say what
    // they are; only the rail on the left needs names.
    let rail = h.x < x + RAIL;
    if matches!(a, Action::Tab(_)) && !rail {
        return;
    }
    let (h, Some(text)) = (*h, hint(a, m)) else { return };
    let tw = ui.c.measure(text, 11.5, Weight::Semibold) + 20.0;
    // While the island still opens or closes it can be narrower than a hint.
    if tw + 22.0 > w {
        return;
    }
    let (tx, ty) = if rail && matches!(a, Action::Tab(_)) {
        (h.x + h.w + 4.0, h.y + h.h / 2.0 - 13.0)
    } else {
        // Above the symbol, or below it near the top edge.
        let above = h.y - 31.0;
        ((h.x + h.w / 2.0 - tw / 2.0).min(x + w - tw - 14.0).max(x + 8.0), if above > y + 4.0 { above } else { h.y + h.h + 5.0 })
    };
    ui.c.rect(tx, ty, tw, 26.0, 9.0, (62, 66, 75, 255));
    ui.c.text(text, tx, ty + 13.0, tw, 11.5, Weight::Semibold, TEXT, Align::Center);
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
    let art = 108.0;
    let ay = y + 20.0;
    match &m.media.art {
        Some(p) => ui.c.picture(p, x, ay, art, art, 22.0, alpha),
        None => {
            ui.c.rect(x, ay, art, art, 22.0, a(with_alpha(acc, 0.25)));
            icons::draw(ui.c, Icon::Music, x + art / 2.0, ay + art / 2.0, 34.0, a(acc));
        }
    }
    ui.c.stroke_rect(x, ay, art, art, 22.0, 1.0, a((255, 255, 255, 26)));
    let tx = x + art + 18.0;
    let tw = w - art - 58.0;
    ui.c.text_ex(&m.media.title, tx, ay + 24.0, tw, 19.0, Weight::Heavy, -0.015, a(TEXT), Align::Left, None);
    ui.c.text(&m.media.artist, tx, ay + 48.0, tw, 13.5, Weight::Medium, a(mix(TEXT_2, acc, 0.25)), Align::Left);
    if !m.media.app.is_empty() {
        let app = m.media.app.trim_end_matches(".exe").to_string();
        let col = mix(acc, WHITE, 0.45);
        let cw = ui.chip(tx, ay + 76.0, &app, col);
        if m.media.players > 1 {
            let bx = tx + cw + 6.0;
            let hov = ui.hovered(bx, ay + 72.0, 42.0, 26.0);
            ui.c.rect(bx, ay + 76.0, 42.0, 18.0, 9.0, a(if hov { SURFACE_HI } else { SURFACE }));
            ui.c.text(&format!("1/{}", m.media.players), bx + 7.0, ay + 85.0, 20.0, 10.5, Weight::Semibold, a(TEXT_2), Align::Left);
            icons::draw(ui.c, Icon::Right, bx + 32.0, ay + 85.0, 9.0, a(TEXT_2));
            ui.hit(bx, ay + 72.0, 42.0, 26.0, Action::PlayerNext);
        }
    }
    wisp_dots(ui.c, tx + tw + 20.0, ay + 85.0, m.eq_phase, m.media.playing, a(acc), 1.0);

    // Lyrics: previous, current and next line.
    let apart = !m.lyrics.lines.is_empty() && m.cfg.lyrics && !m.lyrics_fit();
    let ly = y + if apart { 165.0 } else { 158.0 };
    let cur = m.current_lyric();
    if m.cfg.lyrics && !m.lyrics.lines.is_empty() {
        let lines = &m.lyrics.lines;
        let idx = cur.unwrap_or(0);
        let t = m.lyric_anim.value.clamp(0.0, 1.0);
        let main = cur.and_then(|i| lines.get(i)).map(|l| l.text.clone()).unwrap_or_else(|| "…".into());
        let main = if crate::lyrics::is_instrumental(&main) { "♪".into() } else { main };
        let tr = if m.cfg.translate { cur.and_then(|i| m.lyrics.translated.get(i)).filter(|s| !s.is_empty()) } else { None };
        ui.c.text(&main, x, ly + (1.0 - t) * 6.0, w - 8.0, 18.0, Weight::Bold, a(with_alpha(TEXT, 0.4 + 0.6 * t)), Align::Left);
        if apart {
            ui.c.text(l(en, "Another version of this song. Click the line you hear now.", "Lirik dari versi lain lagu ini. Klik baris yang sedang kamu dengar."), x, y + 142.0, w - 8.0, 11.5, Weight::Semibold, a(AMBER), Align::Left);
        }
        if let Some(i) = cur {
            ui.hit(x - 6.0, ly - 12.0, w, 24.0, Action::LyricHere(i));
        }
        let next_y = if let Some(tr) = tr {
            ui.c.text(tr, x, ly + 21.0, w - 8.0, 12.0, Weight::Medium, a(mix(acc, WHITE, 0.45)), Align::Left);
            ly + 46.0
        } else {
            ly + 28.0
        };
        // What comes next fades out line by line.
        let next = if cur.is_some() { idx + 1 } else { 0 };
        let room = ((y + h - 96.0 - next_y) / 22.0).max(0.0) as usize + 1;
        for (i, n) in lines.iter().skip(next).take(room.min(3)).enumerate() {
            let ny = next_y + 22.0 * i as f32;
            let hov = ui.hovered(x - 6.0, ny - 11.0, w, 22.0);
            ui.c.text(&n.text, x, ny + (1.0 - t) * 8.0, w - 8.0, 13.5, Weight::Medium, a(with_alpha(WHITE, if hov { 0.85 } else { 0.50 - 0.15 * i as f32 })), Align::Left);
            ui.hit(x - 6.0, ny - 11.0, w, 22.0, Action::LyricHere(next + i));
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
    let sy = y + h - 78.0;
    let dur = m.media.duration;
    let pos = m.scrub.map(|f| f as f64 * dur).unwrap_or_else(|| m.media.position_now(m.now));
    let frac = if dur > 0.0 { (pos / dur) as f32 } else { 0.0 };
    ui.c.text(&mmss(pos), x, sy, 44.0, 11.0, Weight::Semibold, a(TEXT_2), Align::Left);
    ui.c.text(&if dur > 0.0 { format!("-{}", mmss(dur - pos)) } else { String::new() }, x + w - 48.0, sy, 48.0, 11.0, Weight::Semibold, a(TEXT_2), Align::Right);
    let (bx, bw) = (x + 48.0, w - 100.0);
    let live = m.media.can_seek && dur > 0.0;
    let hot = live && (m.scrub.is_some() || ui.hovered(bx, sy - 11.0, bw, 22.0));
    let bh = if hot { 7.0 } else { 5.0 };
    ui.bar(bx, sy - bh / 2.0, bw, bh, frac, a(WHITE), None);
    if hot {
        ui.c.circle(bx + bw * frac.clamp(0.0, 1.0), sy, 7.0, a(WHITE));
    }
    if live {
        ui.hit(bx, sy - 11.0, bw, 22.0, Action::Scrub);
    }
    // Transport and lyric tools
    let by = y + h - 50.0;
    let mid = x + w / 2.0;
    ui.icon_button(mid - 70.0, by - 5.0, 38.0, Icon::Prev, Style::Ghost, Action::Prev);
    ui.icon_button(mid - 23.0, by - 9.0, 46.0, if m.media.playing { Icon::Pause } else { Icon::Play }, Style::Primary, Action::PlayPause);
    ui.icon_button(mid + 32.0, by - 5.0, 38.0, Icon::Next, Style::Ghost, Action::Next);
    if m.cfg.lyrics && !m.lyrics.lines.is_empty() {
        ui.icon_button(x, by - 3.0, 30.0, Icon::Minus, Style::Ghost, Action::OffsetLyrics(-0.3));
        let off = if m.lyrics.offset == 0.0 { "0.0s".to_string() } else { format!("{:+.1}s", m.lyrics.offset) };
        ui.c.text(&off, x + 28.0, by + 12.0, 40.0, 10.5, Weight::Semibold, a(TEXT_2), Align::Center);
        ui.icon_button(x + 68.0, by - 3.0, 30.0, Icon::Plus, Style::Ghost, Action::OffsetLyrics(0.3));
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

/// A thin position mark beside a list that has more rows than fit.
#[allow(clippy::too_many_arguments)]
fn scrollbar(ui: &mut Ui, x: f32, y: f32, h: f32, len: usize, fit: usize, from: usize, alpha: f32) {
    if len > fit && fit > 0 {
        let th = (h * fit as f32 / len as f32).max(18.0);
        let ty = y + (h - th) * from as f32 / (len - fit) as f32;
        ui.c.rect(x, ty, 3.0, th, 1.5, with_alpha(TEXT_3, alpha));
    }
}

fn inbox(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
    let en = m.en();
    let a = |c: Color| with_alpha(c, alpha);
    title(ui, l(en, "Inbox", "Kotak masuk"), x, y, alpha);
    // What is coming in right now stands above the messages.
    let live = if m.cfg.downloads { m.downloads.len().min(2) } else { 0 };
    for (i, d) in m.downloads.iter().take(live).enumerate() {
        let ry = y + 62.0 + 52.0 * i as f32;
        ui.c.rect(x - 8.0, ry, w + 10.0, 48.0, 14.0, a(with_alpha(BLUE, if ui.hovered(x - 8.0, ry, w + 10.0, 48.0) { 0.16 } else { 0.10 })));
        ui.hit(x - 8.0, ry, w + 10.0, 48.0, Action::OpenDownloads);
        super::render::badge(ui, super::model::ToastKind::Download, x, ry + 6.0, 36.0, alpha);
        let (name, state) = super::render::download_text(d, en);
        ui.c.text(&name, x + 48.0, ry + 16.0, w - 64.0, 13.0, Weight::Semibold, a(TEXT), Align::Left);
        ui.c.text(&state, x + 48.0, ry + 33.0, w - 64.0, 11.5, Weight::Medium, a(BLUE), Align::Left);
    }
    let y = y + 52.0 * live as f32;
    let h = h - 52.0 * live as f32;
    if m.inbox.is_empty() && live > 0 {
        return;
    }
    if m.inbox.is_empty() {
        icons::draw(ui.c, Icon::Bell, x + w / 2.0, y + h / 2.0 - 10.0, 28.0, a(TEXT_3));
        ui.c.text(l(en, "You're all caught up", "Semua sudah terbaca"), x, y + h / 2.0 + 26.0, w, 14.0, Weight::Bold, a(TEXT), Align::Center);
        ui.c.text(l(en, "Files, notes, reminders and alerts land here.", "File, catatan, pengingat, dan peringatan muncul di sini."), x, y + h / 2.0 + 48.0, w, 12.0, Weight::Medium, a(TEXT_2), Align::Center);
        return;
    }
    ui.button(x + w - 140.0, y - 52.0 * live as f32 + 18.0, 86.0, 28.0, l(en, "Clear", "Bersihkan"), Style::Quiet, Action::InboxClear);
    let row = 52.0;
    let rows = ((h - 76.0) / row).floor() as usize;
    let from = m.first_row(m.inbox.len(), rows);
    scrollbar(ui, x + w + 7.0, y + 66.0, row * rows as f32 - 8.0, m.inbox.len(), rows, from, alpha);
    let mut long: Option<(f32, &str)> = None;
    for (i, n) in m.inbox.iter().skip(from).take(rows).enumerate() {
        let ry = y + 62.0 + row * i as f32;
        let act = match n.go {
            _ if n.file.is_some() => Action::RevealNotice(from + i),
            Some(Tab::Agent) => Action::AgentPage(1),
            Some(t) => Action::Tab(t),
            None => Action::CopyNotice(from + i),
        };
        {
            if ui.hovered(x - 8.0, ry, w + 10.0, 48.0) {
                ui.c.rect(x - 8.0, ry, w + 10.0, 48.0, 14.0, a(SURFACE));
            }
            ui.hit(x - 8.0, ry, w + 10.0, 48.0, act);
        }
        match &n.icon {
            Some(p) => {
                ui.c.rect(x, ry + 6.0, 36.0, 36.0, 12.0, a(SURFACE));
                ui.c.picture(p, x + 6.0, ry + 12.0, 24.0, 24.0, 5.0, alpha);
            }
            None => super::render::badge(ui, n.kind, x, ry + 6.0, 36.0, alpha),
        }
        ui.c.text(&n.title, x + 48.0, ry + 16.0, w - 104.0, 13.0, Weight::Semibold, a(TEXT), Align::Left);
        ui.c.text(&n.body, x + 48.0, ry + 33.0, w - 60.0, 11.5, Weight::Medium, a(TEXT_2), Align::Left);
        // A message longer than its line is shown whole under the mouse.
        if ui.hovered(x - 8.0, ry, w + 10.0, 48.0) && ui.c.measure(&n.body, 11.5, Weight::Medium) > w - 60.0 {
            long = Some((ry, &n.body));
        }
        ui.c.text(&ago(n.at, en), x + w - 52.0, ry + 16.0, 44.0, 10.5, Weight::Medium, a(TEXT_3), Align::Right);
    }
    if let Some((ry, body)) = long {
        let bw = w - 40.0;
        let lines = (ui.c.measure(body, 12.0, Weight::Medium) / (bw - 44.0)).ceil().clamp(2.0, 9.0);
        let bh = lines * 17.0 + 22.0;
        let by = (ry + 46.0).min(y + h - bh - 6.0);
        ui.c.rect(x + 40.0, by, bw, bh, 12.0, (62, 66, 75, 255));
        wrap(ui.c, body, x + 54.0, by + 19.5, bw - 28.0, 12.0, 17.0, lines as usize, TEXT);
    }
}

fn transfer(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
    let en = m.en();
    let a = |c: Color| with_alpha(c, alpha);
    let t = &m.transfer;
    title(ui, l(en, "Shelf", "Rak"), x, y, alpha);
    ui.button(x + w - 146.0, y + 17.0, 94.0, 30.0, l(en, "Add file", "Tambah file"), Style::Quiet, Action::TransferAddFile);
    if !t.running {
        ui.c.rect(x, y + 60.0, w, 62.0, 18.0, a(SURFACE));
        ui.c.rect(x + 12.0, y + 73.0, 36.0, 36.0, 12.0, a(with_alpha(MINT, 0.16)));
        icons::draw(ui.c, Icon::Phone, x + 30.0, y + 91.0, 18.0, a(MINT));
        ui.c.text(l(en, "Share with your phone", "Bagikan dengan HP"), x + 60.0, y + 82.0, w - 170.0, 13.5, Weight::Bold, a(TEXT), Align::Left);
        ui.c.text(l(en, "Over your own Wi-Fi: no app, no cloud", "Lewat Wi-Fi sendiri: tanpa aplikasi, tanpa cloud"), x + 60.0, y + 101.0, w - 166.0, 11.5, Weight::Medium, a(TEXT_2), Align::Left);
        ui.button(x + w - 100.0, y + 75.0, 88.0, 32.0, l(en, "Turn on", "Aktifkan"), Style::Accent, Action::TransferToggle);
        if t.items.is_empty() {
            let (bx, by, bh) = (x, y + 134.0, h - 134.0 - 20.0);
            ui.c.stroke_rect(bx, by, w, bh, 18.0, 1.4, a((255, 255, 255, 26)));
            icons::draw(ui.c, Icon::Tray, x + w / 2.0, by + bh / 2.0 - 30.0, 30.0, a(TEXT_2));
            ui.c.text(l(en, "Drag files here", "Seret file ke sini"), x, by + bh / 2.0 + 8.0, w, 15.0, Weight::Bold, a(TEXT), Align::Center);
            ui.c.text(l(en, "They wait on the shelf until you drag them into another app.", "File menunggu di rak sampai kamu seret ke aplikasi lain."), x, by + bh / 2.0 + 31.0, w, 12.0, Weight::Medium, a(TEXT_2), Align::Center);
            return;
        }
        shelf(ui, m, x, y + 134.0, w, SHELF_ROWS, alpha);
        ui.c.text(l(en, "Drag a file out to use it in another app.", "Seret file keluar untuk dipakai di aplikasi lain."), x, y + h - 30.0, w, 11.0, Weight::Medium, a(TEXT_3), Align::Left);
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
    let bw = (rw - 8.0) / 2.0;
    ui.button(rx, qy + 88.0, bw, 30.0, l(en, "Copy link", "Salin tautan"), Style::Quiet, Action::TransferCopyLink);
    ui.button(rx + bw + 8.0, qy + 88.0, bw, 30.0, if t.hotspot_busy { l(en, "Starting…", "Memulai…") } else { "Hotspot" }, if t.hotspot.is_some() { Style::Accent } else { Style::Quiet }, Action::TransferHotspot);
    shelf(ui, m, x, qy + qs + 14.0, w, 3, alpha);
    ui.button(x + w - 110.0, y + h - 44.0, 110.0, 30.0, l(en, "Turn off", "Matikan"), Style::Danger, Action::TransferToggle);
    ui.c.text(l(en, "Use only on networks you trust.", "Pakai hanya di jaringan yang kamu percaya."), x, y + h - 29.0, w - 120.0, 11.0, Weight::Medium, a(TEXT_3), Align::Left);
}

/// The files and notes on the shelf.
fn shelf(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, rows: usize, alpha: f32) {
    let en = m.en();
    let a = |c: Color| with_alpha(c, alpha);
    let t = &m.transfer;
    if t.items.is_empty() {
        ui.c.text(l(en, "Shelf is empty. Drag a file here or send one from the phone.", "Rak kosong. Seret file ke sini atau kirim dari HP."), x, y + 18.0, w, 12.0, Weight::Medium, a(TEXT_3), Align::Left);
    }
    let from = m.first_row(t.items.len(), rows);
    scrollbar(ui, x + w + 7.0, y + 2.0, rows as f32 * 36.0 - 6.0, t.items.len(), rows, from, alpha);
    for (i, it) in t.items.iter().skip(from).take(rows).enumerate() {
        let ry = y + i as f32 * 36.0;
        if ui.hovered(x - 6.0, ry, w + 6.0, 34.0) {
            ui.c.rect(x - 6.0, ry, w + 6.0, 34.0, 11.0, a(SURFACE));
        }
        ui.hit(x - 6.0, ry, w + 6.0, 34.0, Action::TransferOpenFile(it.id.clone()));
        let (icon, col) = if it.note { (Icon::Note, AMBER) } else if it.from_phone { (Icon::Phone, MINT) } else { (Icon::Folder, BLUE) };
        icons::draw(ui.c, icon, x + 12.0, ry + 17.0, 14.0, a(col));
        ui.c.text(&it.name, x + 32.0, ry + 17.0, w - 146.0, 12.5, Weight::Semibold, a(TEXT), Align::Left);
        if !it.note {
            ui.c.text(&format_size(it.size), x + w - 110.0, ry + 17.0, 70.0, 11.0, Weight::Medium, a(TEXT_3), Align::Right);
        }
        ui.icon_button(x + w - 32.0, ry + 4.0, 26.0, Icon::Trash, Style::Ghost, Action::TransferRemove(it.id.clone()));
    }
}

/// Clipboard history: what was copied, ready to use again.
fn clip(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
    use crate::clip::{Sort, What};
    let en = m.en();
    let a = |c: Color| with_alpha(c, alpha);
    title(ui, "Clipboard", x, y, alpha);
    if !m.cfg.clipboard && m.clips.items.is_empty() {
        icons::draw(ui.c, Icon::Clip, x + w / 2.0, y + h / 2.0 - 52.0, 30.0, a(TEXT_3));
        ui.c.text(l(en, "The history is off", "Riwayat dimatikan"), x, y + h / 2.0 - 10.0, w, 15.0, Weight::Bold, a(TEXT), Align::Center);
        ui.c.text(l(en, "Turned on, Wisp keeps what you copy in memory, only on this PC.", "Kalau dinyalakan, Wisp menyimpan yang kamu salin di memori, hanya di PC ini."), x, y + h / 2.0 + 14.0, w, 12.0, Weight::Medium, a(TEXT_2), Align::Center);
        ui.button(x + w / 2.0 - 65.0, y + h / 2.0 + 38.0, 130.0, 34.0, l(en, "Turn on", "Nyalakan"), Style::Accent, Action::Toggle(Setting::Clipboard));
        return;
    }
    if m.clips.items.iter().any(|c| !c.pinned) {
        ui.button(x + w - 146.0, y + 17.0, 94.0, 30.0, l(en, "Clear", "Bersihkan"), Style::Quiet, Action::ClipClear);
    }
    // Search: typing goes straight into it.
    let sy = y + 58.0;
    ui.c.rect(x, sy, w, 34.0, 13.0, a(SURFACE));
    icons::draw(ui.c, Icon::Search, x + 18.0, sy + 17.0, 13.0, a(TEXT_2));
    let typed = !m.clip_query.is_empty();
    let qw = if typed { ui.c.text(&m.clip_query, x + 34.0, sy + 17.0, w - 80.0, 13.0, Weight::Semibold, a(TEXT), Align::Left) } else { 0.0 };
    ui.c.rect(x + 35.0 + qw.min(w - 80.0), sy + 9.0, 1.4, 16.0, 0.7, a(MINT));
    if typed {
        ui.icon_button(x + w - 30.0, sy + 4.0, 26.0, Icon::Close, Style::Ghost, Action::ClipFind);
    } else {
        ui.c.text(l(en, "Type to search", "Ketik untuk mencari"), x + 42.0, sy + 17.0, w - 90.0, 13.0, Weight::Medium, a(TEXT_3), Align::Left);
    }
    let found = m.clips.found(&m.clip_query);
    let top = sy + 42.0;
    let row = 44.0;
    if found.is_empty() {
        let (head, body) = if typed {
            (l(en, "Nothing matches", "Tidak ada yang cocok"), l(en, "Try another word.", "Coba kata lain."))
        } else {
            (l(en, "Copy something", "Salin sesuatu"), l(en, "Texts, links, pictures and files you copy wait here.", "Teks, tautan, gambar, dan file yang kamu salin menunggu di sini."))
        };
        icons::draw(ui.c, Icon::Clip, x + w / 2.0, top + 84.0, 28.0, a(TEXT_3));
        ui.c.text(head, x, top + 122.0, w, 15.0, Weight::Bold, a(TEXT), Align::Center);
        ui.c.text(body, x, top + 145.0, w, 12.0, Weight::Medium, a(TEXT_2), Align::Center);
        return;
    }
    let from = m.first_row(found.len(), CLIP_ROWS);
    scrollbar(ui, x + w + 7.0, top + 2.0, row * CLIP_ROWS as f32 - 6.0, found.len(), CLIP_ROWS, from, alpha);
    for (i, c) in found.iter().enumerate().skip(from).take(CLIP_ROWS) {
        let ry = top + row * (i - from) as f32;
        let hov = ui.hovered(x - 6.0, ry, w + 6.0, row - 2.0);
        if hov || i == m.clip_at {
            ui.c.rect(x - 6.0, ry, w + 6.0, row - 2.0, 13.0, a(if hov { SURFACE_HI } else { SURFACE }));
        }
        ui.hit(x - 6.0, ry, w + 6.0, row - 2.0, Action::ClipUse(c.id));
        let (tx, ty) = (x + 2.0, ry + 5.0);
        let sort = c.sort();
        let (icon, col) = match sort {
            Sort::Text => (Icon::Note, TEXT_2),
            Sort::Link => (Icon::Link, BLUE),
            Sort::Picture => (Icon::Image, LILAC),
            Sort::Files => (Icon::Folder, AMBER),
            Sort::Colour(c) => (Icon::Drop, c),
        };
        match (&c.thumb, sort) {
            (Some(p), _) => ui.c.picture(p, tx, ty, 32.0, 32.0, 9.0, alpha),
            (None, Sort::Colour(col)) => {
                ui.c.rect(tx, ty, 32.0, 32.0, 10.0, a(col));
                ui.c.stroke_rect(tx, ty, 32.0, 32.0, 10.0, 1.0, a((255, 255, 255, 40)));
            }
            _ => {
                ui.c.rect(tx, ty, 32.0, 32.0, 10.0, a(with_alpha(col, 0.14)));
                icons::draw(ui.c, icon, tx + 16.0, ty + 16.0, 14.0, a(col));
            }
        }
        let kind = match (&c.what, sort) {
            (What::Picture { .. }, _) => l(en, "Picture", "Gambar"),
            (What::Files(_), _) => "File",
            (_, Sort::Link) => l(en, "Link", "Tautan"),
            (_, Sort::Colour(_)) => l(en, "Colour", "Warna"),
            _ => l(en, "Text", "Teks"),
        };
        let line = if matches!(c.what, What::Picture { .. }) { format!("{kind}  {}", c.line) } else { c.line.clone() };
        let tools = if hov || c.pinned { 72.0 } else { 10.0 };
        ui.c.text(&line, tx + 42.0, ry + 14.5, w - 50.0 - tools, 13.0, Weight::Semibold, a(TEXT), Align::Left);
        let when = match crate::pulse::now().saturating_sub(c.at) {
            0..=59 => l(en, "just now", "baru saja").to_string(),
            _ => ago(c.at, en),
        };
        let from = if c.from.is_empty() { format!("{kind} · {when}") } else { format!("{kind} · {} · {when}", c.from) };
        ui.c.text(&from, tx + 42.0, ry + 30.5, w - 50.0 - tools, 11.0, Weight::Medium, a(TEXT_3), Align::Left);
        if hov || c.pinned {
            ui.icon_button(x + w - 62.0, ry + 7.0, 28.0, Icon::Pin, if c.pinned { Style::Accent } else { Style::Ghost }, Action::ClipPin(c.id));
        }
        if hov {
            ui.icon_button(x + w - 32.0, ry + 7.0, 28.0, Icon::Trash, Style::Ghost, Action::ClipDelete(c.id));
        }
    }
    let foot = if m.clip_paste { l(en, "Enter or click pastes into your app", "Enter atau klik untuk menempel ke aplikasimu") } else { l(en, "Click copies again  ·  Alt+Shift+V pastes right away", "Klik untuk menyalin lagi  ·  Alt+Shift+V langsung menempel") };
    ui.c.text(foot, x, y + h - 22.0, w, 11.0, Weight::Medium, a(TEXT_3), Align::Left);
}

/// A time to set on the left, the alarms there are on the right.
fn alarms(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
    let en = m.en();
    let a = |c: Color| with_alpha(c, alpha);
    let d = &m.draft;
    let lw = 190.0;
    ui.c.rect(x, y + 20.0, lw, h - 38.0, 22.0, a(SURFACE));
    // Hours and minutes, each with more above and less below.
    let half = lw / 2.0;
    let ty = y + 84.0;
    for (i, (v, by)) in [(d.at / 60, 60), (d.at % 60, 5)].into_iter().enumerate() {
        let cx = x + 8.0 + i as f32 * (half - 8.0);
        for (up, icon, cy) in [(1, Icon::Plus, ty - 42.0), (-1, Icon::Minus, ty + 42.0)] {
            let (bx, bw) = (cx + half / 2.0 - 34.0, 60.0);
            let hov = ui.hovered(bx, cy - 13.0, bw, 26.0);
            if hov {
                ui.c.rect(bx, cy - 13.0, bw, 26.0, 11.0, a(SURFACE_HI));
            }
            icons::draw(ui.c, icon, bx + bw / 2.0, cy, 13.0, a(if hov { TEXT } else { TEXT_2 }));
            ui.hit(bx, cy - 13.0, bw, 26.0, Action::AlarmStep(by * up));
        }
        ui.c.text_ex(&format!("{v:02}"), cx - 4.0, ty, half, 42.0, Weight::Heavy, -0.03, a(TEXT), Align::Center, None);
    }
    ui.c.text(":", x, ty - 3.0, lw, 34.0, Weight::Bold, a(AMBER), Align::Center);
    // The days; none of them means once.
    let names = if en { ["M", "T", "W", "T", "F", "S", "S"] } else { ["S", "S", "R", "K", "J", "S", "M"] };
    let step = (lw - 20.0) / 7.0;
    let dy = y + 162.0;
    for (i, n) in names.iter().enumerate() {
        let cx = x + 10.0 + step * (i as f32 + 0.5);
        let on = d.days >> i & 1 == 1;
        let hov = ui.hovered(cx - step / 2.0, dy - 14.0, step, 28.0);
        ui.c.circle(cx, dy, 10.8, a(if on { AMBER } else if hov { SURFACE_HI } else { SURFACE }));
        ui.c.text(n, cx - 12.0, dy, 24.0, 11.0, Weight::Bold, a(if on { (40, 24, 4, 255) } else { TEXT_2 }), Align::Center);
        ui.hit(cx - step / 2.0, dy - 14.0, step, 28.0, Action::AlarmDay(i as u8));
    }
    // The usual choices in one press.
    let all = crate::day::EVERY_DAY;
    let week = crate::day::WORKDAYS;
    for (i, (name, days, bw)) in [(l(en, "Once", "Sekali"), 0, 50.0), (l(en, "Mon–Fri", "Sen–Jum"), week, 58.0), (l(en, "Daily", "Harian"), all, 50.0)].into_iter().enumerate() {
        let bx = x + 12.0 + [0.0, 54.0, 116.0][i];
        let (on, hov) = (d.days == days, ui.hovered(bx, y + 183.0, bw, 24.0));
        if on || hov {
            ui.c.rect(bx, y + 184.0, bw, 22.0, 9.0, a(if on { with_alpha(AMBER, 0.16) } else { SURFACE }));
        }
        ui.c.text(name, bx, y + 195.0, bw, 11.0, Weight::Semibold, a(if on { AMBER } else { TEXT_2 }), Align::Center);
        ui.hit(bx, y + 183.0, bw, 24.0, Action::AlarmDays(days));
    }
    let ny = y + 228.0;
    ui.c.rect(x + 12.0, ny - 15.0, lw - 24.0, 30.0, 11.0, a((0, 0, 0, 60)));
    let caret = |ui: &mut Ui, at: f32| ui.c.rect(at, ny - 7.0, 1.4, 14.0, 0.7, a(AMBER));
    if d.label.is_empty() {
        ui.c.text(l(en, "Type a name", "Ketik nama"), x + 26.0, ny, lw - 50.0, 12.0, Weight::Medium, a(TEXT_3), Align::Left);
        caret(ui, x + 22.0);
    } else {
        // A long name shows its end, where one types.
        let mut s = d.label.as_str();
        while ui.c.measure(s, 12.0, Weight::Semibold) > lw - 56.0 {
            let Some(c) = s.chars().next() else { break };
            s = &s[c.len_utf8()..];
        }
        let tw = ui.c.text(s, x + 24.0, ny, lw - 44.0, 12.0, Weight::Semibold, a(TEXT), Align::Left);
        caret(ui, x + 26.0 + tw);
    }
    let by = y + h - 72.0 - 32.0;
    let label = if d.id.is_some() { l(en, "Save", "Simpan") } else { l(en, "Add alarm", "Pasang alarm") };
    let bw = if d.id.is_some() { lw - 24.0 - 46.0 } else { lw - 24.0 };
    ui.button(x + 12.0, by, bw, 40.0, label, Style::Primary, Action::AlarmAdd);
    if d.id.is_some() {
        ui.icon_button(x + lw - 52.0, by, 40.0, Icon::Close, Style::Quiet, Action::AlarmCancel);
    }
    let when = crate::day::Alarm { at: d.at, days: d.days, ..Default::default() }.next(m.wall) - m.wall;
    ui.c.text(&format!("{} {}", l(en, "Rings in", "Berbunyi dalam"), crate::day::span(when, en)), x, y + h - 42.0, lw, 11.0, Weight::Medium, a(TEXT_3), Align::Center);

    let rx = x + lw + 18.0;
    let rw = w - lw - 18.0;
    let top = y + 62.0;
    if let Some(s) = &m.snoozed {
        let left = ((s.since - m.now) / 60.0).ceil().max(1.0) as i64;
        ui.c.text(&format!("{} {}", l(en, "Rings again in", "Berbunyi lagi dalam"), crate::day::span(left, en)), rx, y + h - 34.0, rw - 80.0, 11.5, Weight::Semibold, a(AMBER), Align::Left);
        ui.button(rx + rw - 72.0, y + h - 48.0, 72.0, 28.0, l(en, "Stop", "Matikan"), Style::Quiet, Action::AlarmStop);
    } else {
        ui.c.text(l(en, "Rings while this PC is awake.", "Berbunyi selama PC ini menyala."), rx, y + h - 34.0, rw, 11.0, Weight::Medium, a(TEXT_3), Align::Left);
    }
    if m.alarms.is_empty() {
        icons::draw(ui.c, Icon::Bell, rx + rw / 2.0, y + 142.0, 28.0, a(AMBER));
        ui.c.text(l(en, "No alarms yet", "Belum ada alarm"), rx, y + 178.0, rw, 14.0, Weight::Bold, a(TEXT), Align::Center);
        ui.c.text(l(en, "Set a time and press Add alarm.", "Atur jam, lalu tekan Pasang alarm."), rx, y + 199.0, rw, 11.5, Weight::Medium, a(TEXT_2), Align::Center);
        return;
    }
    let from = m.first_row(m.alarms.len(), ALARM_ROWS);
    scrollbar(ui, rx + rw + 5.0, top, 58.0 * ALARM_ROWS as f32 - 8.0, m.alarms.len(), ALARM_ROWS, from, alpha);
    let next = m.next_alarm().map(|(al, min)| (al.id, min));
    for (i, al) in m.alarms.iter().skip(from).take(ALARM_ROWS).enumerate() {
        let ry = top + 58.0 * i as f32;
        let cy = ry + 25.0;
        let hov = ui.hovered(rx, ry, rw, 50.0);
        let open = d.id == Some(al.id);
        ui.c.rect(rx, ry, rw, 50.0, 15.0, a(if hov { SURFACE_HI } else { SURFACE }));
        if open {
            ui.c.stroke_rect(rx, ry, rw, 50.0, 15.0, 1.4, a(AMBER));
        }
        ui.hit(rx, ry, rw, 50.0, Action::AlarmEdit(al.id));
        ui.c.text_ex(&crate::day::hhmm(al.at), rx + 14.0, cy, 70.0, 21.0, Weight::Heavy, -0.02, a(if al.on { TEXT } else { TEXT_3 }), Align::Left, None);
        let tw = rw - 84.0 - if hov { 88.0 } else { 62.0 };
        let days = crate::day::days_text(al.days, en);
        // The next one says how long it still takes.
        let (sub, col) = match next.filter(|n| n.0 == al.id) {
            Some((_, min)) => (format!("{} {}", l(en, "in", "dalam"), crate::day::span(min, en)), AMBER),
            None => (days.clone(), TEXT_3),
        };
        if al.label.is_empty() && sub == days {
            ui.c.text(&days, rx + 84.0, cy, tw, 12.0, Weight::Medium, a(TEXT_2), Align::Left);
        } else {
            ui.c.text(if al.label.is_empty() { &days } else { &al.label }, rx + 84.0, cy - 8.0, tw, 12.5, Weight::Semibold, a(if al.on { TEXT } else { TEXT_2 }), Align::Left);
            ui.c.text(&sub, rx + 84.0, cy + 9.0, tw, 11.0, Weight::Medium, a(col), Align::Left);
        }
        if hov {
            ui.icon_button(rx + rw - 82.0, cy - 13.0, 26.0, Icon::Trash, Style::Ghost, Action::AlarmDelete(al.id));
        }
        ui.switch(rx + rw - 52.0, cy - 11.5, al.on, Action::AlarmToggle(al.id));
    }
}

fn focus(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
    let en = m.en();
    // Two tools for time: how long, and at what hour.
    ui.segmented(x + 208.0, y + 17.0, w - 208.0 - 52.0, 30.0, &[("Timer", !m.on_alarms, Action::AlarmPage(false)), ("Alarm", m.on_alarms, Action::AlarmPage(true))]);
    if m.on_alarms {
        return alarms(ui, m, x, y, w, h, alpha);
    }
    let a = |c: Color| with_alpha(c, alpha);
    let f = &m.focus;
    let left = f.remaining(m.now);
    let frac = 1.0 - (left / f.total.max(1.0)) as f32;
    let col = if f.phase == Phase::Work { AMBER } else { MINT };
    // A dial with a mark for every minute of the hour; the lit ones are left.
    let (cx, cy, r) = (x + 92.0, y + h / 2.0, 88.0);
    let on = (60.0 * (1.0 - frac)).ceil() as usize;
    for i in 0..60 {
        let t = std::f32::consts::TAU * i as f32 / 60.0;
        let (dx, dy) = (t.sin(), -t.cos());
        let long = if i % 5 == 0 { 11.0 } else { 7.5 };
        let lit = i < on;
        let c = if lit { mix(col, (255, 120, 96, 255), if f.phase == Phase::Work { i as f32 / 60.0 * 0.6 } else { 0.0 }) } else { (255, 255, 255, 34) };
        ui.c.line(&[(cx + dx * (r - long), cy + dy * (r - long)), (cx + dx * r, cy + dy * r)], if i % 5 == 0 { 2.6 } else { 1.9 }, a(c));
    }
    ui.c.glow_rect(cx - 70.0, cy - 70.0, 140.0, 140.0, 70.0, cx, cy + 10.0, 66.0, a(with_alpha(col, if f.running { 0.16 } else { 0.07 })));
    let big = if left >= 6000.0 { 30.0 } else { 34.0 };
    ui.c.text_ex(&mmss(left), cx - r, cy - 5.0, r * 2.0, big, Weight::Heavy, -0.03, a(TEXT), Align::Center, None);
    let phase = match (f.phase, f.running || !f.active()) {
        (Phase::Work, true) => l(en, "Focus", "Fokus"),
        (Phase::Break, true) => l(en, "Break", "Istirahat"),
        _ => l(en, "Paused", "Dijeda"),
    };
    ui.c.text(phase, cx - r, cy + 22.0, r * 2.0, 12.0, Weight::Semibold, a(col), Align::Center);

    let rx = x + 208.0;
    let rw = w - 208.0;
    // One dot for each round of a set of four.
    for i in 0..4u32 {
        let done = f.rounds > 0 && i <= (f.rounds - 1) % 4;
        ui.c.circle(rx + 4.0 + i as f32 * 13.0, y + 64.0, 3.6, a(if done { AMBER } else { (255, 255, 255, 40) }));
    }
    ui.c.text(&format!("{} {}", f.rounds, l(en, "rounds today", "ronde hari ini")), rx + 60.0, y + 64.0, rw - 60.0, 11.5, Weight::Medium, a(TEXT_2), Align::Left);

    let label = |ui: &mut Ui, s: &str, cy: f32| {
        ui.c.text(s, rx, cy, 76.0, 12.5, Weight::Medium, a(TEXT_2), Align::Left);
    };
    let unit = l(en, "min", "mnt");
    label(ui, l(en, "Focus", "Fokus"), y + 99.0);
    ui.stepper(rx + 76.0, y + 82.0, rw - 76.0, 34.0, &format!("{} {unit}", m.cfg.focus_minutes), Action::FocusStep(-5), Action::FocusStep(5), alpha);
    let presets = [15u32, 25, 45, 60, 90];
    let gap = 5.0;
    let cw = (rw - gap * 4.0) / 5.0;
    for (i, mins) in presets.iter().enumerate() {
        let style = if m.cfg.focus_minutes == *mins { Style::Accent } else { Style::Quiet };
        ui.button(rx + i as f32 * (cw + gap), y + 124.0, cw, 28.0, &mins.to_string(), style, Action::FocusMinutes(*mins));
    }
    label(ui, l(en, "Break", "Istirahat"), y + 179.0);
    ui.stepper(rx + 76.0, y + 162.0, rw - 76.0, 34.0, &format!("{} {unit}", m.cfg.break_minutes), Action::BreakStep(-1), Action::BreakStep(1), alpha);
    ui.c.text(l(en, "Continue by itself", "Lanjut otomatis"), rx, y + 217.0, rw - 50.0, 12.5, Weight::Medium, a(TEXT_2), Align::Left);
    ui.switch(rx + rw - 40.0, y + 205.5, m.cfg.focus_auto, Action::Toggle(Setting::FocusAuto));

    let go = if f.running { l(en, "Pause", "Jeda") } else if f.active() { l(en, "Resume", "Lanjut") } else { l(en, "Start", "Mulai") };
    let by = y + h - 104.0;
    ui.button(rx, by, rw - 96.0, 42.0, go, Style::Primary, Action::FocusStartPause);
    ui.icon_button(rx + rw - 88.0, by, 42.0, Icon::Refresh, Style::Quiet, Action::FocusReset);
    ui.icon_button(rx + rw - 42.0, by, 42.0, Icon::Skip, Style::Quiet, Action::FocusSkip);
    wrap(ui.c, l(en, "Scroll or type a number for any length from 1 to 180 minutes.", "Gulir atau ketik angka untuk durasi bebas, 1 sampai 180 menit."), rx, y + h - 42.0, rw, 11.0, 15.0, 2, a(TEXT_3));
}

fn agent(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
    let en = m.en();
    title(ui, "Agent", x, y, alpha);
    let page = m.agent_page;
    ui.segmented(x + w - 230.0, y + 17.0, 178.0, 30.0, &[(l(en, "Sessions", "Sesi"), page == 0, Action::AgentPage(0)), (l(en, "Quota", "Kuota"), page != 0, Action::AgentPage(1))]);
    if page == 0 { sessions(ui, m, x, y, w, h, alpha) } else { quota(ui, m, x, y, w, h, alpha) }
}

/// Every open agent session. A click goes to its window.
fn sessions(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
    let en = m.en();
    let a = |c: Color| with_alpha(c, alpha);
    let rows = m.agent_rows();
    if rows.is_empty() {
        icons::draw(ui.c, Icon::Pulse, x + w / 2.0, y + h / 2.0 - 10.0, 28.0, a(TEXT_3));
        ui.c.text(l(en, "No agent is open", "Tidak ada agent yang terbuka"), x, y + h / 2.0 + 26.0, w, 14.0, Weight::Bold, a(TEXT), Align::Center);
        ui.c.text(l(en, "Claude Code and Codex sessions appear here by themselves.", "Sesi Claude Code dan Codex muncul di sini dengan sendirinya."), x, y + h / 2.0 + 48.0, w, 12.0, Weight::Medium, a(TEXT_2), Align::Center);
        return;
    }
    const ROW: f32 = 60.0;
    let fit = super::model::AGENT_ROWS;
    let from = m.first_row(rows.len(), fit);
    scrollbar(ui, x + w + 7.0, y + 66.0, ROW * fit as f32 - 8.0, rows.len(), fit, from, alpha);
    let now = crate::pulse::now();
    let when = |s: u64| crate::pulse::span_in(s.max(60), en);
    for (i, (s, state)) in rows.iter().skip(from).take(fit).enumerate() {
        let ry = y + 62.0 + ROW * i as f32;
        let (rx, rw, rh) = (x - 8.0, w + 10.0, ROW - 6.0);
        let hov = ui.hovered(rx, ry, rw, rh);
        let since = now.saturating_sub(s.since);
        let (col, text) = match state {
            AgentState::Waiting => (AMBER, l(en, "Needs your answer", "Butuh jawabanmu").to_string()),
            AgentState::Done(took) => (MINT, format!("{} {}", l(en, "Done in", "Selesai dalam"), when(*took))),
            AgentState::Working => (BLUE, format!("{} · {}", l(en, "Working", "Bekerja"), when(since))),
            AgentState::Idle => (TEXT_3, format!("{} · {}", l(en, "Idle", "Diam"), when(since))),
        };
        let news = matches!(state, AgentState::Waiting | AgentState::Done(_));
        // What has news stands out; the rest stays quiet.
        if news {
            ui.c.rect(rx, ry, rw, rh, 16.0, a(with_alpha(col, if hov { 0.20 } else { 0.12 })));
        } else if hov {
            ui.c.rect(rx, ry, rw, rh, 16.0, a(SURFACE));
        }
        let kind = if s.slot == crate::live::CODEX { ToastKind::Codex } else { ToastKind::Claude };
        let dim = if *state == AgentState::Idle && !hov { alpha * 0.55 } else { alpha };
        super::render::badge(ui, kind, x, ry + 9.0, 36.0, dim);
        let strong = news || hov;
        let room = w - 60.0 - if strong { 74.0 } else { 0.0 };
        ui.c.text(&s.name, x + 48.0, ry + 18.0, room, 13.5, Weight::Semibold, with_alpha(TEXT, dim), Align::Left);
        ui.c.circle(x + 51.5, ry + 37.0, 3.0, a(col));
        ui.c.text(&text, x + 61.0, ry + 37.0, room - 13.0, 11.5, Weight::Semibold, a(if *state == AgentState::Idle { TEXT_3 } else { col }), Align::Left);
        if strong {
            let (bw, bx) = (66.0, x + w - 74.0);
            ui.c.rect(bx, ry + 13.0, bw, 28.0, 14.0, a(if news { col } else { (255, 255, 255, 34) }));
            ui.c.text(l(en, "Open", "Buka"), bx, ry + 27.0, bw, 12.0, Weight::Bold, a(if news { (10, 20, 18, 255) } else { TEXT }), Align::Center);
        }
        ui.hit(rx, ry, rw, rh, Action::AgentOpen(s.id.clone()));
    }
}

/// How much of each agent's quota is left.
fn quota(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
    let en = m.en();
    let a = |c: Color| with_alpha(c, alpha);
    let now = crate::pulse::now();
    let snap = &m.pulse[m.pulse_source];
    let fresh = snap.fresh(now);
    let age = now.saturating_sub(snap.updated_at);
    let src = m.pulse_source;
    let on = m.cfg.follows(src);
    let status = if !on {
        l(en, "Off", "Mati").to_string()
    } else if m.pulse_syncing[src] {
        l(en, "Reading…", "Membaca…").to_string()
    } else if m.cfg.pulse_masked {
        l(en, "Hidden", "Disembunyikan").to_string()
    } else if snap.is_empty() {
        l(en, "No data yet", "Belum ada data").to_string()
    } else if !fresh {
        format!("{} · {}", l(en, "Stale", "Usang"), crate::pulse::span_in(age, en))
    } else if age < 60 {
        l(en, "Just now", "Baru saja").into()
    } else {
        format!("{} {}", crate::pulse::span_in(age, en), l(en, "ago", "lalu"))
    };
    let seg: Vec<(&str, bool, Action)> = crate::pulse::SOURCES.iter().enumerate().map(|(i, s)| (*s, m.pulse_source == i, Action::PulseSource(i))).collect();
    ui.segmented(x, y + 57.0, w, 32.0, &seg);
    for (i, kind) in [ToastKind::Codex, ToastKind::Claude].into_iter().enumerate() {
        let (icon, col) = super::render::look(kind);
        let sw = (w - 4.0) / 3.0;
        let tw = ui.c.measure(crate::pulse::SOURCES[i], 12.5, Weight::Semibold);
        icons::draw(ui.c, icon, x + 2.0 + sw * (i as f32 + 0.5) - tw / 2.0 - 14.0, y + 73.0, 13.0, a(with_alpha(col, if i == src { 1.0 } else { 0.6 })));
    }
    for (i, s) in m.pulse.iter().enumerate() {
        if !m.cfg.pulse_masked && s.low(now, m.cfg.pulse_alert) {
            let sw = (w - 4.0) / 3.0;
            ui.c.circle(x + 2.0 + sw * (i as f32 + 1.0) - 12.0, y + 73.0, 3.0, a(AMBER));
        }
    }
    let area_y = y + 100.0;
    let area_h = h - 98.0 - 98.0;
    if !on || m.cfg.pulse_masked || snap.is_empty() {
        let (head, body) = if !on {
            (l(en, "Turned off", "Dimatikan"), l(en, "Wisp shows no quota, work status or message for this agent.", "Wisp tidak menampilkan kuota, status kerja, atau pesan dari agent ini."))
        } else if m.cfg.pulse_masked {
            (l(en, "Values hidden", "Angka disembunyikan"), l(en, "Press Show when you're ready.", "Tekan Tampilkan kalau sudah siap."))
        } else {
            match src {
                2 => (l(en, "Any other agent", "Agent lain"), l(en, "Pipe JSON to Wisp.exe --usage custom, or use the MCP tool.", "Kirim JSON ke Wisp.exe --usage custom, atau pakai alat MCP.")),
                _ if m.pulse_syncing[src] => (l(en, "Reading the quota…", "Membaca kuota…"), l(en, "This takes a few seconds.", "Butuh beberapa detik.")),
                _ => (l(en, "No quota yet", "Kuota belum terbaca"), l(en, "Press Refresh. Wisp asks the agent on this PC; nothing to set up.", "Tekan Segarkan. Wisp bertanya ke agent di PC ini, tanpa pengaturan apa pun.")),
            }
        };
        icons::draw(ui.c, Icon::Pulse, x + w / 2.0, area_y + area_h / 2.0 - 22.0, 26.0, a(if m.cfg.pulse_masked || !on { TEXT_3 } else { MINT }));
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
            let lw = ui.label(&crate::pulse::window_name(&win.label, en), x + 16.0, ty, 100.0, 14.0, Weight::Bold, a(TEXT));
            let desc = if expired {
                l(en, "Reset passed", "Sudah reset").to_string()
            } else if let Some(r) = win.resets_at {
                format!("{} {}", l(en, "resets in", "reset dalam"), crate::pulse::span_in(r - now, en))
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
    // How old the numbers are, or why they could not be read.
    let ny = y + h - 78.0;
    if on && !m.pulse_note[src].is_empty() {
        ui.c.text(&m.pulse_note[src], x, ny, w, 11.5, Weight::Medium, a(AMBER), Align::Left);
    } else {
        ui.c.text(&status, x, ny, w, 11.5, Weight::Semibold, a(if on && fresh && !m.cfg.pulse_masked { MINT } else { TEXT_3 }), Align::Left);
    }
    let by = y + h - 54.0;
    if !on {
        let which = if src == crate::live::CODEX { Setting::CodexAuto } else { Setting::ClaudeAuto };
        ui.button(x + w - 116.0, by, 116.0, 34.0, l(en, "Turn on", "Nyalakan"), Style::Primary, Action::Toggle(which));
        ui.button(x, by, 82.0, 34.0, l(en, "Set up", "Atur"), Style::Quiet, Action::AgentSettings);
        return;
    }
    ui.button(x, by, 88.0, 34.0, if m.cfg.pulse_masked { l(en, "Show", "Tampilkan") } else { l(en, "Hide", "Sembunyi") }, Style::Quiet, Action::PulseMask);
    let watching = m.cfg.pulse_watch == Some(src);
    ui.button(x + 96.0, by, 96.0, 34.0, if watching { l(en, "Unpin", "Lepas") } else { l(en, "Pin", "Sematkan") }, if watching { Style::Accent } else { Style::Quiet }, Action::PulseWatch);
    ui.button(x + 200.0, by, 82.0, 34.0, l(en, "Set up", "Atur"), Style::Quiet, Action::AgentSettings);
    let sync = if m.pulse_syncing[src] { l(en, "Reading…", "Membaca…") } else { l(en, "Refresh", "Segarkan") };
    ui.button(x + w - 116.0, by, 116.0, 34.0, sync, Style::Primary, Action::PulseSync);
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
    gauge(ui, x + 46.0, y + 112.0, 42.0, s.cpu / 100.0, "CPU", &format!("{:.0}%", s.cpu), if s.cpu > 80.0 { AMBER } else { MINT }, alpha);
    gauge(ui, x + 148.0, y + 112.0, 42.0, s.ram_pct / 100.0, "RAM", &format!("{:.0}%", s.ram_pct), if s.ram_pct > 85.0 { AMBER } else { BLUE }, alpha);
    let ix = x + 212.0;
    let iw = w - 212.0;
    let info = [
        (l(en, "Memory", "Memori"), format!("{:.1} / {:.1} GB", s.ram_used_gb, s.ram_total_gb)),
        (l(en, "Wisp uses", "Wisp memakai"), format!("{:.1} MB", s.own_mb)),
        ("Ping", match (s.ping_running, s.ping_ms) {
            (true, _) => "…".into(),
            (_, Some(ms)) => format!("{ms} ms"),
            _ if s.ping_failed => l(en, "no answer", "tidak ada balasan").into(),
            _ => l(en, "tap to test", "ketuk untuk tes").into(),
        }),
        (l(en, "Battery", "Baterai"), match s.battery {
            Some((p, c)) => format!("{p}%{}", if c { l(en, " charging", " mengisi") } else { "" }),
            None => l(en, "plugged in", "listrik").into(),
        }),
        (l(en, "Free disk", "Disk kosong"), format!("{:.0} / {:.0} GB", s.disk.0, s.disk.1)),
        (l(en, "Network", "Jaringan"), format!("↓ {}  ↑ {}", rate(s.net_down), rate(s.net_up))),
    ];
    for (i, (k, v)) in info.iter().enumerate() {
        let ry = y + 64.0 + i as f32 * 20.0;
        ui.c.text(k, ix, ry, 84.0, 11.5, Weight::Medium, a(TEXT_2), Align::Left);
        ui.c.text(v, ix + 84.0, ry, iw - 84.0, 11.5, Weight::Semibold, a(TEXT), Align::Right);
    }
    ui.hit(ix, y + 64.0 + 2.0 * 20.0 - 10.0, iw, 20.0, Action::Ping);
    // Volume, then where the sound goes.
    if let Some((pct, muted)) = m.volume {
        let vy = y + 194.0;
        icons::draw(ui.c, if muted || pct == 0 { Icon::VolumeOff } else { Icon::Speaker }, x + 9.0, vy, 16.0, a(TEXT_2));
        ui.slider(x + 30.0, vy, w - 80.0, pct as f32 / 100.0, a(if muted { TEXT_3 } else { WHITE }), Action::VolumeBar);
        ui.c.text(&format!("{pct}%"), x + w - 44.0, vy, 44.0, 12.5, Weight::Bold, a(TEXT), Align::Right);
    }
    let oy = y + 224.0;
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
        (Icon::Lyrics, l(en, "Dictate", "Dikte"), Action::VoiceToggle, false),
        (Icon::Screen, l(en, "Capture", "Tangkap"), Action::Screenshot, false),
        (Icon::Lock, l(en, "Lock", "Kunci"), Action::Lock, false),
        (Icon::Moon, l(en, "Sleep", "Tidur"), Action::Sleep, false),
    ];
    let tw = (w - 8.0 * 4.0) / 5.0;
    for (i, (icon, label, act, warn)) in tiles.iter().enumerate() {
        let sure = m.is_sure(act);
        let (warn, label) = (*warn || sure, if sure { l(en, "Sure?", "Yakin?") } else { label });
        let tx = x + i as f32 * (tw + 8.0);
        let hov = ui.hovered(tx, qy, tw, 58.0);
        ui.c.rect(tx, qy, tw, 58.0, 16.0, a(if warn { (255, 92, 82, 34) } else if hov { SURFACE_HI } else { SURFACE }));
        icons::draw(ui.c, *icon, tx + tw / 2.0, qy + 22.0, 16.0, a(if warn { RED } else { TEXT }));
        ui.c.text(label, tx, qy + 44.0, tw, 10.5, Weight::Semibold, a(TEXT_2), Align::Center);
        ui.hit(tx, qy, tw, 58.0, act.clone());
    }
}

/// "1.2 MB/s"
fn rate(bytes: f32) -> String {
    let k = bytes / 1024.0;
    if k < 1000.0 { format!("{k:.0} KB") } else { format!("{:.1} MB", k / 1024.0) }
}

fn settings(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
    let en = m.en();
    let a = |c: Color| with_alpha(c, alpha);
    let c = &m.cfg;
    title(ui, l(en, "Settings", "Pengaturan"), x, y, alpha);
    ui.segmented(x + w - 196.0, y + 18.0, 150.0, 28.0, &[
        ("ID", !c.en(), Action::Language(false)),
        ("EN", c.en(), Action::Language(true)),
    ]);
    let voice = format!("{}  {}", l(en, "Dictate", "Dikte"), c.voice_shortcut());
    let tiles: [(Icon, &str, bool, Setting); 12] = [
        (Icon::Lyrics, l(en, "Synced lyrics", "Lirik sinkron"), c.lyrics, Setting::Lyrics),
        (Icon::Translate, l(en, "Translate lyrics", "Terjemahkan lirik"), c.translate, Setting::Translate),
        (Icon::Clip, l(en, "Clipboard history", "Riwayat clipboard"), c.clipboard, Setting::Clipboard),
        (Icon::Mic, &voice, c.voice, Setting::Voice),
        (Icon::Speaker, l(en, "Volume and battery", "Volume dan baterai"), c.hud, Setting::Hud),
        (Icon::Sliders, l(en, "Scroll for volume", "Gulir untuk volume"), c.wheel_volume, Setting::WheelVolume),
        (Icon::Bell, l(en, "Wisp's messages", "Pesan dari Wisp"), c.notifications, Setting::Notifications),
        (Icon::Note, l(en, "Windows banners", "Notifikasi Windows"), c.app_banners, Setting::AppBanners),
        (Icon::Download, l(en, "Downloads", "Unduhan"), c.downloads, Setting::Downloads),
        (Icon::Shield, l(en, "Mic and camera dots", "Titik mik dan kamera"), c.privacy_dots, Setting::PrivacyDots),
        (Icon::Screen, l(en, "Hide in fullscreen", "Sembunyi layar penuh"), c.hide_in_fullscreen, Setting::HideFullscreen),
        (Icon::Play, l(en, "Start with Windows", "Mulai bersama Windows"), c.autostart, Setting::Autostart),
    ];
    let gap = 8.0;
    let tw = (w - gap) / 2.0;
    let th = (h - 60.0 - 60.0) / 6.0 - gap;
    for (i, (icon, label, on, s)) in tiles.iter().enumerate() {
        let (tx, ty) = (x + (i % 2) as f32 * (tw + gap), y + 58.0 + (i / 2) as f32 * (th + gap));
        let hov = ui.hovered(tx, ty, tw, th);
        ui.c.rect(tx, ty, tw, th, 14.0, a(if hov { SURFACE_HI } else { SURFACE }));
        ui.c.rect(tx + 7.0, ty + th / 2.0 - 14.0, 28.0, 28.0, 10.0, a(if *on { MINT } else { (255, 255, 255, 18) }));
        icons::draw(ui.c, *icon, tx + 21.0, ty + th / 2.0, 14.0, a(if *on { (8, 34, 26, 255) } else { TEXT_2 }));
        ui.c.text(label, tx + 44.0, ty + th / 2.0, tw - 52.0, 12.5, Weight::Semibold, a(if *on { TEXT } else { TEXT_2 }), Align::Left);
        ui.hit(tx, ty, tw, th, Action::Toggle(*s));
    }
    let by = y + h - 46.0;
    ui.button(x, by, 120.0, 30.0, l(en, "All settings", "Semua setelan"), Style::Primary, Action::OpenSettings);
    ui.button(x + 128.0, by, 100.0, 30.0, l(en, "Data folder", "Folder data"), Style::Ghost, Action::OpenFolder);
    if let Some((ver, _)) = &m.update {
        ui.button(x + 236.0, by, 120.0, 30.0, &format!("Update {ver}"), Style::Accent, Action::About);
    }
    ui.button(x + w - 80.0, by, 80.0, 30.0, if m.is_sure(&Action::Quit) { l(en, "Sure?", "Yakin?") } else { l(en, "Quit", "Keluar") }, Style::Danger, Action::Quit);
}

fn today(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
    let en = m.en();
    title(ui, l(en, "Today", "Hari ini"), x, y, alpha);
    let page = m.day_page;
    ui.segmented(x + w - 270.0, y + 17.0, 218.0, 30.0, &[
        (l(en, "Day", "Hari"), page == 0, Action::DayPage(0)),
        (l(en, "Month", "Bulan"), page == 1, Action::DayPage(1)),
        (l(en, "Weather", "Cuaca"), page >= 2, Action::DayPage(2)),
    ]);
    match page {
        0 => day(ui, m, x, y, w, alpha),
        1 => month(ui, m, x, y, w, h, alpha),
        _ => weather(ui, m, x, y, w, h, alpha),
    }
}

fn no_weather(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, alpha: f32) {
    let en = m.en();
    let a = |c: Color| with_alpha(c, alpha);
    super::sky::weather_icon(ui, 2, true, x + w / 2.0, y + 160.0, 2.4, alpha);
    let (head, body) = if m.cfg.weather {
        (l(en, "No forecast yet", "Prakiraan belum ada"), l(en, "It comes as soon as the internet answers.", "Muncul begitu internet menjawab."))
    } else {
        (l(en, "Weather is off", "Cuaca dimatikan"), l(en, "Turn it on in Settings, Today.", "Nyalakan di Pengaturan, Hari ini."))
    };
    ui.c.text(head, x, y + 206.0, w, 15.0, Weight::Bold, a(TEXT), Align::Center);
    ui.c.text(body, x, y + 230.0, w, 12.0, Weight::Medium, a(TEXT_2), Align::Center);
}

/// "‹ Jakarta ›": both ways through the cities, always in the same place.
#[allow(clippy::too_many_arguments)]
fn city_name(ui: &mut Ui, m: &Island, x: f32, cy: f32, w: f32, alpha: f32) {
    const D: f32 = 28.0;
    let (en, name) = (m.en(), m.day.city.as_str());
    let own = !m.cfg.places.is_empty();
    if m.cfg.places.len() < 2 {
        // Nothing to step through: the whole pill leads to the choice.
        let label = if own { name } else { l(en, "Choose city", "Pilih kota") };
        let full = w + D * 2.0;
        let tw = ui.c.measure(label, 12.5, Weight::Bold).min(full - 38.0);
        let pw = tw + 40.0;
        let hov = ui.hovered(x, cy - D / 2.0, pw, D);
        let bg = if own { (10, 14, 24, if hov { 150 } else { 90 }) } else { (255, 255, 255, if hov { 255 } else { 232 }) };
        let ink = if own { TEXT } else { (18, 22, 34, 255) };
        ui.c.rect(x, cy - D / 2.0, pw, D, D / 2.0, with_alpha(bg, alpha));
        icons::draw(ui.c, Icon::Place, x + 16.0, cy, 13.0, with_alpha(ink, alpha));
        ui.c.text(label, x + 27.0, cy, tw + 2.0, 12.5, Weight::Bold, with_alpha(ink, alpha), Align::Left);
        ui.hit(x, cy - D / 2.0, pw, D, Action::CityEdit);
        return;
    }
    ui.c.rect(x, cy - D / 2.0, w + D * 2.0, D, D / 2.0, with_alpha((10, 14, 24, 90), alpha));
    for (bx, icon, by) in [(x, Icon::Left, -1), (x + D + w, Icon::Right, 1)] {
        if ui.hovered(bx, cy - D / 2.0, D, D) {
            ui.c.circle(bx + D / 2.0, cy, D / 2.0 - 2.0, with_alpha((255, 255, 255, 46), alpha));
        }
        icons::draw(ui.c, icon, bx + D / 2.0, cy, 11.0, with_alpha(TEXT, alpha));
        ui.hit(bx, cy - D / 2.0, D, D, Action::CityStep(by));
    }
    ui.c.text(name, x + D, cy, w, 12.5, Weight::Bold, with_alpha(TEXT, alpha), Align::Center);
    ui.hit(x + D, cy - D / 2.0, w, D, Action::CityEdit);
}

/// Now, the next hours, and what it feels like outside.
fn weather(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
    let en = m.en();
    let a = |c: Color| with_alpha(c, alpha);
    let Some(wx) = m.day.weather.filter(|_| m.cfg.weather) else { return no_weather(ui, m, x, y, w, alpha) };
    let is_day = |hour: u8| match m.day.sun {
        crate::day::Sun::Day { rise, set } => (rise..set).contains(&(hour as i32 * 60 + 30)),
        crate::day::Sun::AlwaysUp => true,
        crate::day::Sun::AlwaysDown => false,
    };
    let top = y + 62.0;
    super::sky::card(ui, m, x, top, w, 118.0, alpha, false);
    ui.c.rect(x, top, w, 118.0, 20.0, a((8, 10, 18, 84)));
    city_name(ui, m, x + 10.0, top + 24.0, 100.0, alpha);
    ui.c.text_ex(&format!("{:.0}°", wx.temp), x + 18.0, top + 66.0, 130.0, 48.0, Weight::Heavy, -0.04, a(WHITE), Align::Left, None);
    super::sky::weather_icon(ui, wx.code, is_day((m.day.now_min / 60) as u8), x + w - 52.0, top + 44.0, 2.4, alpha);
    ui.c.text(crate::day::weather_word(wx.code, en), x + w - 200.0, top + 80.0, 180.0, 13.0, Weight::Semibold, a(TEXT), Align::Right);
    ui.c.text(&format!("{:.0}° / {:.0}°", wx.high, wx.low), x + w - 200.0, top + 99.0, 180.0, 12.0, Weight::Medium, a((235, 240, 248, 200)), Align::Right);

    let hy = top + 128.0;
    ui.c.rect(x, hy, w, 100.0, 18.0, a(SURFACE));
    let n = wx.ahead.min(8).max(1) as f32;
    let cw = (w - 16.0) / n;
    for (i, o) in wx.hours.iter().take(wx.ahead).enumerate() {
        let hx = x + 8.0 + cw * i as f32;
        let name = if i == 0 { l(en, "Now", "Kini").to_string() } else { format!("{:02}", o.hour) };
        ui.c.text(&name, hx, hy + 17.0, cw, 11.0, Weight::Semibold, a(if i == 0 { MINT } else { TEXT_2 }), Align::Center);
        super::sky::weather_icon(ui, o.code, is_day(o.hour), hx + cw / 2.0, hy + 40.0, 1.15, alpha);
        ui.c.text(&format!("{:.0}°", o.temp), hx, hy + 65.0, cw, 13.0, Weight::Bold, a(TEXT), Align::Center);
        if o.rain >= 10 {
            ui.c.text(&format!("{}%", o.rain), hx, hy + 83.0, cw, 10.5, Weight::Semibold, a(BLUE), Align::Center);
        }
    }

    let ty = hy + 110.0;
    let th = (y + h - 18.0 - ty).max(40.0);
    let air = match wx.air {
        Some((aqi, _)) => (format!("AQI {aqi}"), crate::day::air_word(aqi, en).0.to_string(), [MINT, AMBER, (255, 150, 84, 255), RED, RED][crate::day::air_word(aqi, en).1]),
        None => ("–".into(), l(en, "Air", "Udara").into(), TEXT_2),
    };
    let tiles: [(Icon, String, String, Color); 4] = [
        (Icon::Drop, format!("{}%", wx.humidity), l(en, "Humidity", "Kelembapan").into(), BLUE),
        (Icon::Wind, format!("{:.0} km/h", wx.wind), l(en, "Wind", "Angin").into(), TEXT),
        (Icon::Sun, format!("{:.0}°", wx.feels), l(en, "Feels like", "Terasa").into(), AMBER),
        (Icon::Leaf, air.0, air.1, air.2),
    ];
    let tw = (w - 24.0) / 4.0;
    for (i, (icon, value, label, col)) in tiles.iter().enumerate() {
        let tx = x + (tw + 8.0) * i as f32;
        ui.c.rect(tx, ty, tw, th, 16.0, a(SURFACE));
        icons::draw(ui.c, *icon, tx + 20.0, ty + 20.0, 14.0, a(*col));
        ui.c.text(value, tx + 12.0, ty + th - 34.0, tw - 18.0, 15.0, Weight::Bold, a(TEXT), Align::Left);
        ui.c.text(label, tx + 12.0, ty + th - 15.0, tw - 16.0, 10.5, Weight::Medium, a(TEXT_2), Align::Left);
    }
}

/// A month at a glance, and the moon of the day.
fn month(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, _h: f32, alpha: f32) {
    use crate::day;
    let en = m.en();
    let a = |c: Color| with_alpha(c, alpha);
    let (ty, tm, td) = m.day.date;
    if ty == 0 {
        return;
    }
    let (yy, mm) = day::month_after(ty, tm, m.month);
    let gw = 296.0;
    let top = y + 62.0;
    ui.c.text(&format!("{} {yy}", day::month_name(mm, en)), x + 6.0, top + 14.0, 180.0, 15.0, Weight::Bold, a(TEXT), Align::Left);
    if m.month != 0 {
        ui.button(x + gw - 142.0, top, 74.0, 28.0, l(en, "Today", "Hari ini"), Style::Ghost, Action::MonthStep(0));
    }
    ui.icon_button(x + gw - 60.0, top, 28.0, Icon::Left, Style::Ghost, Action::MonthStep(-1));
    ui.icon_button(x + gw - 30.0, top, 28.0, Icon::Right, Style::Ghost, Action::MonthStep(1));
    let cell = gw / 7.0;
    let names = if en { ["S", "M", "T", "W", "T", "F", "S"] } else { ["M", "S", "S", "R", "K", "J", "S"] };
    let start = m.day.week_start % 7;
    for i in 0..7u32 {
        let d = (i + start) % 7;
        ui.c.text(names[d as usize], x + cell * i as f32, top + 48.0, cell, 11.0, Weight::Bold, a(if d == 0 { (255, 140, 130, 255) } else { TEXT_3 }), Align::Center);
    }
    let lead = (day::weekday(yy, mm, 1) + 7 - start) % 7;
    let days = day::days_in_month(yy, mm);
    let rows = (lead + days).div_ceil(7);
    let rh = 264.0 / rows as f32;
    for d in 1..=days {
        let i = lead + d - 1;
        let (cx, cy) = (x + cell * ((i % 7) as f32 + 0.5), top + 64.0 + rh * ((i / 7) as f32 + 0.5));
        let is_today = m.month == 0 && d == td;
        if is_today {
            ui.c.circle(cx, cy, 16.0, a(MINT));
        }
        let col = if is_today { (8, 34, 26, 255) } else if (i % 7 + start) % 7 == 0 { (255, 150, 140, 255) } else { TEXT };
        ui.c.text(&d.to_string(), cx - cell / 2.0, cy, cell, 13.5, if is_today { Weight::Bold } else { Weight::Medium }, a(col), Align::Center);
    }
    // The day itself, large, with its moon.
    let sx = x + gw + 16.0;
    let sw = w - gw - 16.0;
    ui.c.rect(sx, top, sw, 328.0, 20.0, a(SURFACE));
    let date = m.date_long.split(' ').next().unwrap_or_default();
    ui.c.text(date, sx, top + 30.0, sw, 13.0, Weight::Semibold, a(MINT), Align::Center);
    ui.c.text_ex(&td.to_string(), sx, top + 70.0, sw, 50.0, Weight::Heavy, -0.04, a(TEXT), Align::Center, None);
    ui.c.text(day::month_name(tm, en), sx, top + 108.0, sw, 13.0, Weight::Medium, a(TEXT_2), Align::Center);
    ui.c.rect(sx + 18.0, top + 134.0, sw - 36.0, 1.0, 0.5, a(HAIRLINE));
    let age = day::moon(ty, tm, td);
    super::sky::moon(ui, sx + sw / 2.0, top + 196.0, 36.0, age, alpha);
    ui.c.text(day::moon_word(age, en), sx + 4.0, top + 256.0, sw - 8.0, 12.5, Weight::Semibold, a(TEXT), Align::Center);
    let full = ((0.5 - age).rem_euclid(1.0) * 29.53).round() as i32;
    let next = if full == 0 { l(en, "full tonight", "purnama malam ini").into() } else { format!("{} {full} {}", l(en, "full in", "purnama"), l(en, "days", "hari lagi")) };
    ui.c.text(&next, sx + 4.0, top + 275.0, sw - 8.0, 11.0, Weight::Medium, a(TEXT_3), Align::Center);
    if let Some(n) = m.day.todos.iter().filter(|t| !t.done).count().checked_sub(1) {
        ui.c.text(&format!("{} {}", n + 1, l(en, "to do", "tugas")), sx, top + 306.0, sw, 11.5, Weight::Semibold, a(AMBER), Align::Center);
        ui.hit(sx, top + 292.0, sw, 28.0, Action::DayPage(0));
    }
}

fn day(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, alpha: f32) {
    let en = m.en();
    let a = |c: Color| with_alpha(c, alpha);
    let d = &m.day;
    // The sky of today, with the sun or the moon where it is now.
    let py = y + 60.0;
    super::sky::card(ui, m, x, py, w, 104.0, alpha, true);
    let now = d.now_min;
    let fmt = |m: i32| if m >= 60 { format!("{}{} {}m", m / 60, l(en, "h", "j"), m % 60) } else { format!("{m}m") };
    let line = match d.sun {
        crate::day::Sun::Day { rise, set } => {
            // At night the arc runs from sunset to sunrise.
            let day = (rise..set).contains(&now);
            let (from, to) = if day { (rise, set) } else { (set, rise) };
            for (at, tx, al) in [(from, x + 18.0, Align::Left), (to, x + w - 78.0, Align::Right)] {
                ui.c.text(&crate::day::hhmm(at), tx, py + 86.0, 60.0, 12.0, Weight::Semibold, a(TEXT), al);
                ui.c.text(if at == rise { l(en, "sunrise", "terbit") } else { l(en, "sunset", "terbenam") }, tx, py + 70.0, 60.0, 10.5, Weight::Medium, a((235, 240, 248, 170)), al);
            }
            if day {
                format!("{} {}", fmt(set - now), l(en, "of daylight left", "lagi sebelum matahari terbenam"))
            } else {
                format!("{} {}", l(en, "Sunrise in", "Matahari terbit dalam"), fmt((rise - now).rem_euclid(1440)))
            }
        }
        crate::day::Sun::AlwaysUp => l(en, "The sun stays up all day", "Matahari tidak terbenam hari ini").to_string(),
        crate::day::Sun::AlwaysDown => l(en, "The sun stays down all day", "Matahari tidak terbit hari ini").to_string(),
    };
    ui.c.text(&line, x + 80.0, py + 86.0, w - 160.0, 12.5, Weight::Semibold, a(TEXT), Align::Center);
    city_name(ui, m, x + 8.0, py + 21.0, 82.0, alpha);
    if let Some(wx) = d.weather.filter(|_| m.cfg.weather) {
        ui.c.text(&format!("{:.0}°  {}", wx.temp, crate::day::weather_word(wx.code, en)), x + w - 218.0, py + 20.0, 200.0, 12.5, Weight::Semibold, a(TEXT), Align::Right);
        ui.hit(x + w - 180.0, py + 4.0, 176.0, 32.0, Action::DayPage(2));
    }

    // World clock.
    let cy0 = py + 114.0;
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
            ui.c.ring(dx, wy, 4.0, 1.4, a(if ui.hovered(dx - gap / 2.0, wy - 12.0, gap, 24.0) { BLUE } else { TRACK }));
        }
        ui.hit(dx - gap / 2.0, wy - 12.0, gap, 24.0, Action::WaterSet(i + 1));
    }
    ui.icon_button(x + w - 28.0, wy - 14.0, 28.0, Icon::Drop, Style::Ghost, Action::WaterAdd);

    // To-do list.
    let ty = wy + 22.0;
    ui.c.text(l(en, "TO-DO", "TUGAS"), x, ty + 8.0, 100.0, 10.5, Weight::Bold, a(TEXT_3), Align::Left);
    ui.button(x + w - 76.0, ty - 4.0, 76.0, 26.0, if d.todos.is_empty() { l(en, "Add", "Tambah") } else { l(en, "Edit", "Ubah") }, Style::Quiet, Action::TodoEdit);
    let open = d.todos.iter().filter(|t| !t.done).count();
    if d.todos.is_empty() {
        ui.c.text(l(en, "Nothing yet. Press Add to write the first one.", "Belum ada. Tekan Tambah untuk menulis yang pertama."), x, ty + 44.0, w, 12.5, Weight::Medium, a(TEXT_3), Align::Left);
        return;
    }
    if open == 0 {
        ui.c.text(l(en, "All done", "Semua beres"), x + 60.0, ty + 8.0, 140.0, 10.5, Weight::Bold, a(MINT), Align::Left);
    }
    let from = m.first_row(d.todos.len(), 3);
    scrollbar(ui, x + w + 7.0, ty + 24.0, 98.0, d.todos.len(), 3, from, alpha);
    for (i, t) in d.todos.iter().skip(from).take(3).enumerate() {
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
}
