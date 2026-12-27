//! The settings window: a light, calm counterpart to the dark island.

use std::path::Path;

use tiny_skia::Pixmap;

use crate::config::{Settings, Shape};
use crate::gfx::{Canvas, Color, rect_contains, with_alpha};
use crate::icons::{self, Icon};
use crate::island::model::{Hit, Setting, l};
use crate::text::{Align, Text, Weight};
use crate::theme::*;

pub const W: f32 = 860.0;
pub const H: f32 = 600.0;
const SIDE: f32 = 220.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    General,
    Island,
    Today,
    Todo,
    Phone,
    Agent,
    Voice,
    About,
}

pub const PAGES: [Page; 8] = [Page::General, Page::Island, Page::Today, Page::Todo, Page::Phone, Page::Agent, Page::Voice, Page::About];

#[derive(Clone, Debug, PartialEq)]
pub enum WinAction {
    Page(Page),
    Toggle(Setting),
    Focus(u32),
    Alert(u8),
    VoiceModel(String),
    VoiceLanguage(String),
    TranslateTo(String),
    CopyMcp,
    PickCodex,
    Import,
    Export,
    OpenRepo,
    OpenData,
    CheckUpdate,
    ShowIsland,
    ReplayTour,
    TransferToggle,
    City(&'static str),
    CityMode(bool),
    Water(u32),
    Eye(u32),
    TodoAdd,
    TodoDaily,
    TodoToggle(u64),
    TodoDelete(u64),
    InstallUpdate,
    AgentConnect(crate::agents::Kind),
    AgentDisconnect(crate::agents::Kind),
}

pub struct WinState {
    pub page: Page,
    pub hover: Option<(f32, f32)>,
    pub transfer_on: bool,
    pub transfer_url: String,
    pub voice_ready: bool,
    pub update: Option<String>,
    pub note: String,
    /// The to-do being typed on the Tasks page.
    pub input: String,
    pub input_daily: bool,
    /// The Today page edits the world clock instead of your city.
    pub world_mode: bool,
    pub todos: Vec<crate::day::Todo>,
    pub agents: Vec<crate::agents::Agent>,
    /// The codex.exe used for automatic quota reads.
    pub codex: Option<String>,
}

impl Default for WinState {
    fn default() -> Self {
        Self { page: Page::General, hover: None, transfer_on: false, transfer_url: String::new(), voice_ready: false, update: None, note: String::new(), input: String::new(), input_daily: false, world_mode: false, todos: Vec::new(), agents: Vec::new(), codex: None }
    }
}

struct Ui<'a, 'b> {
    c: &'a mut Canvas<'b>,
    hits: &'a mut Vec<(Hit, WinAction)>,
    hover: Option<(f32, f32)>,
}

impl Ui<'_, '_> {
    fn hit(&mut self, x: f32, y: f32, w: f32, h: f32, a: WinAction) {
        self.hits.push((Hit { x, y, w, h }, a));
    }
    fn hov(&self, x: f32, y: f32, w: f32, h: f32) -> bool {
        self.hover.is_some_and(|p| rect_contains(x, y, w, h, p))
    }
    fn button(&mut self, x: f32, y: f32, w: f32, h: f32, label: &str, primary: bool, a: WinAction) {
        let hov = self.hov(x, y, w, h);
        if primary {
            self.c.rect(x, y, w, h, 10.0, if hov { (40, 40, 38, 255) } else { L_INK });
            self.c.text(label, x, y + h / 2.0, w, 13.0, Weight::Semibold, WHITE, Align::Center);
        } else {
            self.c.rect(x, y, w, h, 10.0, if hov { L_HOVER } else { L_CARD });
            self.c.stroke_rect(x, y, w, h, 10.0, 1.0, L_BORDER);
            self.c.text(label, x, y + h / 2.0, w, 13.0, Weight::Semibold, L_INK, Align::Center);
        }
        self.hit(x, y, w, h, a);
    }
    fn switch(&mut self, x: f32, y: f32, on: bool) {
        self.c.rect(x, y, 40.0, 23.0, 11.5, if on { MINT_DEEP } else { (214, 214, 207, 255) });
        let kx = if on { x + 28.5 } else { x + 11.5 };
        self.c.circle(kx, y + 12.1, 9.2, (0, 0, 0, 28));
        self.c.circle(kx, y + 11.5, 9.0, WHITE);
    }
    fn card(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.c.rect(x, y, w, h, 16.0, L_CARD);
        self.c.stroke_rect(x, y, w, h, 16.0, 1.0, L_BORDER);
    }
    /// A titled row with a switch; the whole row is clickable.
    fn toggle_row(&mut self, x: f32, y: f32, w: f32, title: &str, sub: &str, on: bool, s: Setting, first: bool) {
        let h = 54.0;
        if self.hov(x, y, w, h) {
            self.c.rect(x + 4.0, y + 3.0, w - 8.0, h - 6.0, 12.0, L_HOVER);
        }
        if !first {
            self.c.rect(x + 18.0, y, w - 36.0, 1.0, 0.0, L_DIVIDER);
        }
        self.c.text(title, x + 18.0, y + 20.0, w - 100.0, 13.5, Weight::Semibold, L_INK, Align::Left);
        self.c.text(sub, x + 18.0, y + 37.0, w - 100.0, 11.5, Weight::Regular, L_MUTED, Align::Left);
        self.switch(x + w - 58.0, y + 15.5, on);
        self.hit(x, y, w, h, WinAction::Toggle(s));
    }
    fn segmented(&mut self, x: f32, y: f32, w: f32, items: &[(&str, bool, WinAction)]) {
        let h = 32.0;
        self.c.rect(x, y, w, h, 10.0, L_TROUGH);
        let sw = (w - 6.0) / items.len() as f32;
        for (i, (label, on, a)) in items.iter().enumerate() {
            let sx = x + 3.0 + sw * i as f32;
            if *on {
                self.c.rect(sx, y + 3.0, sw, h - 6.0, 8.0, L_CARD);
            }
            self.c.text(label, sx, y + h / 2.0, sw, 12.5, if *on { Weight::Semibold } else { Weight::Medium }, if *on { L_INK } else { L_MUTED }, Align::Center);
            self.hit(sx, y, sw, h, a.clone());
        }
    }
    fn heading(&mut self, s: &str, sub: &str, x: f32, y: f32) {
        self.c.text_ex(s, x, y + 30.0, 500.0, 24.0, Weight::Heavy, -0.02, L_INK, Align::Left, None);
        self.c.text(sub, x, y + 58.0, 560.0, 13.0, Weight::Regular, L_MUTED, Align::Left);
    }
}

pub fn render(cfg: &Settings, st: &WinState, text: &mut Text, scale: f32) -> (Pixmap, Vec<(Hit, WinAction)>) {
    let mut pm = Pixmap::new((W * scale) as u32, (H * scale) as u32).unwrap();
    let mut hits = Vec::new();
    {
        let mut c = Canvas::new(&mut pm, scale, text);
        c.rect(0.0, 0.0, W, H, 0.0, L_BG);
        c.rect(0.0, 0.0, SIDE, H, 0.0, L_SIDEBAR);
        let mut ui = Ui { c: &mut c, hits: &mut hits, hover: st.hover };
        sidebar(&mut ui, cfg, st);
        let x = SIDE + 36.0;
        let w = W - SIDE - 72.0;
        match st.page {
            Page::General => general(&mut ui, cfg, x, w),
            Page::Island => island(&mut ui, cfg, x, w),
            Page::Today => today(&mut ui, cfg, st, x, w),
            Page::Todo => todo(&mut ui, cfg, st, x, w),
            Page::Phone => phone(&mut ui, cfg, st, x, w),
            Page::Agent => agent(&mut ui, cfg, st, x, w),
            Page::Voice => voice(&mut ui, cfg, st, x, w),
            Page::About => about(&mut ui, cfg, st, x, w),
        }
        if !st.note.is_empty() {
            let nw = ui.c.measure(&st.note, 12.5, Weight::Semibold) + 32.0;
            ui.c.rect(SIDE + (W - SIDE - nw) / 2.0, H - 54.0, nw, 34.0, 12.0, L_INK);
            ui.c.text(&st.note, SIDE + (W - SIDE - nw) / 2.0, H - 37.0, nw, 12.5, Weight::Semibold, WHITE, Align::Center);
        }
    }
    (pm, hits)
}

fn sidebar(ui: &mut Ui, cfg: &Settings, st: &WinState) {
    let en = cfg.en();
    // Brand: the island itself, small.
    ui.c.rect(22.0, 26.0, 46.0, 22.0, 11.0, (14, 15, 18, 255));
    icons::mark(ui.c, 36.0, 37.0, 10.0, MINT);
    ui.c.text_ex("Wisp", 78.0, 33.0, 120.0, 17.0, Weight::Heavy, -0.02, L_INK, Align::Left, None);
    ui.c.text(&format!("v{}", env!("CARGO_PKG_VERSION")), 78.0, 49.0, 120.0, 11.0, Weight::Medium, L_FAINT, Align::Left);
    let items: [(Page, Icon, &str); 8] = [
        (Page::General, Icon::Gear, l(en, "General", "Umum")),
        (Page::Island, Icon::Expand, "Island"),
        (Page::Today, Icon::Calendar, l(en, "Today", "Hari ini")),
        (Page::Todo, Icon::Check, l(en, "To-do", "Tugas")),
        (Page::Phone, Icon::Phone, l(en, "Phone transfer", "Transfer HP")),
        (Page::Agent, Icon::Pulse, "AI Agent"),
        (Page::Voice, Icon::Mic, l(en, "Voice typing", "Ketik suara")),
        (Page::About, Icon::Sparkle, l(en, "About", "Tentang")),
    ];
    for (i, (p, icon, name)) in items.iter().enumerate() {
        let y = 80.0 + i as f32 * 42.0;
        let on = st.page == *p;
        let hov = ui.hov(14.0, y, SIDE - 28.0, 38.0);
        if on {
            ui.c.rect(14.0, y, SIDE - 28.0, 38.0, 11.0, L_CARD);
            ui.c.rect(14.0, y + 11.0, 3.0, 16.0, 1.5, MINT_DEEP);
        } else if hov {
            ui.c.rect(14.0, y, SIDE - 28.0, 38.0, 11.0, (231, 231, 225, 255));
        }
        icons::draw(ui.c, *icon, 38.0, y + 19.0, 15.0, if on { MINT_DEEP } else { L_MUTED });
        ui.c.text(name, 58.0, y + 19.0, SIDE - 80.0, 13.5, if on { Weight::Semibold } else { Weight::Medium }, if on { L_INK } else { L_MUTED }, Align::Left);
        ui.hit(14.0, y, SIDE - 28.0, 38.0, WinAction::Page(*p));
    }
    ui.segmented(18.0, H - 104.0, SIDE - 36.0, &[
        ("Indonesia", !en, WinAction::Toggle(Setting::Language)),
        ("English", en, WinAction::Toggle(Setting::Language)),
    ]);
    ui.button(18.0, H - 60.0, SIDE - 36.0, 40.0, l(en, "Show island", "Tampilkan island"), true, WinAction::ShowIsland);
}

fn general(ui: &mut Ui, c: &Settings, x: f32, w: f32) {
    let en = c.en();
    ui.heading(l(en, "General", "Umum"), l(en, "How Wisp starts and talks to you.", "Cara Wisp mulai dan memberi kabar."), x, 24.0);
    let y = 112.0;
    ui.card(x, y, w, 54.0 * 5.0);
    ui.toggle_row(x, y, w, l(en, "Start with Windows", "Mulai bersama Windows"), l(en, "Starts quietly in the background after you sign in", "Mulai diam-diam di latar setelah kamu masuk"), c.autostart, Setting::Autostart, true);
    ui.toggle_row(x, y + 54.0, w, l(en, "Banners", "Banner notifikasi"), l(en, "Short messages for files, agents, timers and low quota", "Pesan singkat untuk file, agent, timer, dan kuota menipis"), c.notifications, Setting::Notifications, false);
    ui.toggle_row(x, y + 108.0, w, l(en, "Hide in fullscreen", "Sembunyi di layar penuh"), l(en, "Steps aside for games and videos; timers keep running", "Minggir saat game dan video; timer tetap jalan"), c.hide_in_fullscreen, Setting::HideFullscreen, false);
    ui.toggle_row(x, y + 162.0, w, l(en, "Volume and battery HUD", "HUD volume dan baterai"), l(en, "Shows volume, brightness, charging and device changes in the island", "Tampilkan volume, kecerahan, pengisian, dan ganti perangkat di island"), c.hud, Setting::Hud, false);
    ui.toggle_row(x, y + 216.0, w, l(en, "CPU and RAM next to the clock", "CPU dan RAM di samping jam"), l(en, "Live load in the idle island, read every 2 seconds", "Beban langsung di island saat diam, dibaca tiap 2 detik"), c.sys_pill, Setting::SysPill, false);
    let fy = y + 54.0 * 5.0 + 16.0;
    ui.card(x, fy, w, 70.0);
    ui.c.text(l(en, "Focus length", "Durasi fokus"), x + 18.0, fy + 26.0, 200.0, 13.5, Weight::Semibold, L_INK, Align::Left);
    ui.c.text(l(en, "Break is 5 minutes", "Istirahat 5 menit"), x + 18.0, fy + 44.0, 200.0, 11.5, Weight::Regular, L_MUTED, Align::Left);
    let items: Vec<(String, bool, WinAction)> = [15u32, 25, 45, 50].iter().map(|m| (format!("{m}m"), c.focus_minutes == *m, WinAction::Focus(*m))).collect();
    let refs: Vec<(&str, bool, WinAction)> = items.iter().map(|(a, b, c)| (a.as_str(), *b, c.clone())).collect();
    ui.segmented(x + w - 260.0, fy + 19.0, 242.0, &refs);
    let by = fy + 90.0;
    ui.button(x, by, 140.0, 36.0, l(en, "Import settings", "Impor pengaturan"), false, WinAction::Import);
    ui.button(x + 150.0, by, 140.0, 36.0, l(en, "Export settings", "Ekspor pengaturan"), false, WinAction::Export);
    ui.button(x + 300.0, by, 120.0, 36.0, l(en, "Data folder", "Folder data"), false, WinAction::OpenData);
}

fn island(ui: &mut Ui, c: &Settings, x: f32, w: f32) {
    let en = c.en();
    ui.heading("Island", l(en, "Shape, place and what shows up.", "Bentuk, posisi, dan apa yang tampil."), x, 24.0);
    // Shape choice as two little previews.
    let y = 112.0;
    let cw = (w - 14.0) / 2.0;
    for (i, (shape, name, sub)) in [(Shape::Pill, "Pill", l(en, "Floats below the top edge", "Melayang di bawah tepi atas")), (Shape::Notch, "Notch", l(en, "Attached to the top edge", "Menempel di tepi atas"))].iter().enumerate() {
        let cx = x + i as f32 * (cw + 14.0);
        let on = c.shape == *shape;
        ui.card(cx, y, cw, 104.0);
        if on {
            ui.c.stroke_rect(cx, y, cw, 104.0, 16.0, 2.0, MINT_DEEP);
        }
        ui.c.rect(cx + 14.0, y + 14.0, cw - 28.0, 40.0, 10.0, (236, 238, 242, 255));
        let pw = 84.0;
        if *shape == Shape::Pill {
            ui.c.rect(cx + (cw - pw) / 2.0, y + 22.0, pw, 18.0, 9.0, (14, 15, 18, 255));
        } else {
            ui.c.rect(cx + (cw - pw) / 2.0, y + 14.0, pw, 20.0, 9.0, (14, 15, 18, 255));
            ui.c.rect(cx + (cw - pw) / 2.0, y + 14.0, pw, 8.0, 0.0, (14, 15, 18, 255));
        }
        ui.c.text(name, cx + 16.0, y + 72.0, cw - 60.0, 13.5, Weight::Semibold, L_INK, Align::Left);
        ui.c.text(sub, cx + 16.0, y + 89.0, cw - 60.0, 11.5, Weight::Regular, L_MUTED, Align::Left);
        if on {
            ui.c.circle(cx + cw - 26.0, y + 80.0, 9.0, MINT_DEEP);
            icons::draw(ui.c, Icon::Check, cx + cw - 26.0, y + 80.0, 10.0, WHITE);
        } else {
            ui.hit(cx, y, cw, 104.0, WinAction::Toggle(Setting::Shape));
        }
    }
    let ry = y + 120.0;
    ui.card(x, ry, w, 54.0 * 6.0);
    let rows: [(&str, &str, bool, Setting); 6] = [
        (l(en, "Synced lyrics", "Lirik sinkron"), l(en, "Finds time-synced lyrics and remembers your timing fix per song", "Mencari lirik sinkron dan mengingat koreksi waktu tiap lagu"), c.lyrics, Setting::Lyrics),
        (l(en, "Translate lyrics", "Terjemahkan lirik"), l(en, "A soft second line in your language, cached after the first play", "Baris kedua dalam bahasamu, disimpan setelah diputar sekali"), c.translate, Setting::Translate),
        (l(en, "Date next to the clock", "Tanggal di samping jam"), l(en, "Short day and date in the idle island", "Hari dan tanggal singkat saat island diam"), c.clock_date, Setting::ClockDate),
        (l(en, "Show downloads", "Tampilkan unduhan"), l(en, "Live browser downloads with speed", "Unduhan browser yang berjalan, dengan kecepatannya"), c.downloads, Setting::Downloads),
        (l(en, "Mic and camera dots", "Titik mikrofon dan kamera"), l(en, "A small dot while an app uses the microphone or camera", "Titik kecil saat aplikasi memakai mikrofon atau kamera"), c.privacy_dots, Setting::PrivacyDots),
        (l(en, "Slim when a window is maximized", "Ramping saat jendela penuh"), l(en, "Shrinks to a thin line; double-click the island any time", "Mengecil jadi garis tipis; klik dua kali island kapan saja"), c.compact_when_maximized, Setting::Compact),
    ];
    for (i, (t, s, on, set)) in rows.iter().enumerate() {
        ui.toggle_row(x, ry + i as f32 * 54.0, w, t, s, *on, *set, i == 0);
    }
    let mon = match c.monitor.as_str() {
        "primary" => l(en, "Main screen", "Layar utama").to_string(),
        "cursor" => l(en, "Screen with the cursor", "Layar yang ada kursornya").to_string(),
        n => format!("{} {n}", l(en, "Screen", "Layar")),
    };
    ui.button(x + w - 210.0, 36.0, 210.0, 34.0, &mon, false, WinAction::Toggle(Setting::Monitor));
}

fn phone(ui: &mut Ui, c: &Settings, st: &WinState, x: f32, w: f32) {
    let en = c.en();
    ui.heading(l(en, "Phone transfer", "Transfer HP"), l(en, "Files and notes between this PC and your phone, without cloud.", "File dan catatan antara PC dan HP, tanpa cloud."), x, 24.0);
    let y = 112.0;
    ui.card(x, y, w, 120.0);
    icons::draw(ui.c, Icon::Phone, x + 40.0, y + 60.0, 34.0, MINT_DEEP);
    let state = if st.transfer_on { l(en, "On", "Aktif") } else { l(en, "Off", "Mati") };
    ui.c.text(&format!("{} · {state}", l(en, "Transfer", "Transfer")), x + 76.0, y + 34.0, w - 260.0, 15.0, Weight::Bold, L_INK, Align::Left);
    let sub = if st.transfer_on { st.transfer_url.as_str() } else { l(en, "Turn it on, then scan the code in the island with your phone.", "Nyalakan, lalu pindai kode di island dengan HP.") };
    ui.c.text(sub, x + 76.0, y + 56.0, w - 260.0, 12.0, Weight::Regular, L_MUTED, Align::Left);
    ui.button(x + w - 160.0, y + 40.0, 140.0, 38.0, if st.transfer_on { l(en, "Turn off", "Matikan") } else { l(en, "Turn on", "Aktifkan") }, !st.transfer_on, WinAction::TransferToggle);
    let ty = y + 140.0;
    let tips = [
        l(en, "Both devices must be on the same Wi-Fi, or use Offline in the island to start a hotspot from this PC.", "Kedua perangkat harus di Wi-Fi yang sama, atau pakai Offline di island untuk membuat hotspot dari PC ini."),
        l(en, "Each time you turn transfer on, the link changes. Old links stop working.", "Setiap transfer dinyalakan, tautannya berubah. Tautan lama tidak berlaku lagi."),
        l(en, "Files from the phone are saved in the Wisp data folder under transfer/received.", "File dari HP disimpan di folder data Wisp, di transfer/received."),
        l(en, "Agents can put builds on the shelf: wisp send ./app.apk --open", "Agent bisa menaruh hasil build di rak: wisp send ./app.apk --open"),
    ];
    for (i, t) in tips.iter().enumerate() {
        let ry = ty + i as f32 * 30.0;
        ui.c.circle(x + 6.0, ry, 3.0, MINT_DEEP);
        ui.c.text(t, x + 20.0, ry, w - 20.0, 12.5, Weight::Regular, L_INK, Align::Left);
    }
}

fn agent(ui: &mut Ui, c: &Settings, st: &WinState, x: f32, w: f32) {
    use crate::agents::Kind;
    let en = c.en();
    ui.heading("AI Agent", l(en, "Wisp finds the coding agents on this PC. Connect one to give it Wisp's tools.", "Wisp mencari agent coding di PC ini. Sambungkan agar agent bisa memakai alat Wisp."), x, 24.0);
    let y = 104.0;
    let rows = st.agents.len().max(1) as f32;
    ui.card(x, y, w, rows * 54.0);
    for (i, a) in st.agents.iter().enumerate() {
        let ry = y + i as f32 * 54.0;
        if i > 0 {
            ui.c.rect(x + 18.0, ry, w - 36.0, 1.0, 0.0, L_DIVIDER);
        }
        let dot = if !a.found { L_FAINT } else if a.mcp { MINT_DEEP } else { (214, 160, 60, 255) };
        ui.c.circle(x + 24.0, ry + 27.0, 4.0, dot);
        ui.c.text(a.kind.name(), x + 38.0, ry + 20.0, 220.0, 13.5, Weight::Semibold, if a.found { L_INK } else { L_FAINT }, Align::Left);
        let sub = if !a.found {
            l(en, "Not found on this PC", "Tidak ditemukan di PC ini").to_string()
        } else {
            let mut parts = vec![if a.mcp { l(en, "Wisp tools on", "Alat Wisp aktif") } else { l(en, "Not connected", "Belum tersambung") }];
            if a.kind == Kind::ClaudeCode {
                parts.push(match (a.status_line, a.foreign_status) {
                    (Some(true), _) => l(en, "quota in Agent Pulse", "kuota tampil di Agent Pulse"),
                    (_, true) => l(en, "has its own status line", "punya status line sendiri"),
                    _ => l(en, "quota not shared yet", "kuota belum dibagikan"),
                });
            }
            if a.kind == Kind::Codex {
                parts.push(if st.codex.is_some() && c.codex_auto { l(en, "quota read automatically", "kuota dibaca otomatis") } else { l(en, "quota not read", "kuota tidak dibaca") });
            }
            parts.join(" · ")
        };
        ui.c.text(&sub, x + 38.0, ry + 37.0, w - 200.0, 11.5, Weight::Regular, L_MUTED, Align::Left);
        if a.found {
            let full = a.mcp && (a.kind != Kind::ClaudeCode || a.status_line == Some(true) || a.foreign_status);
            if full {
                ui.button(x + w - 118.0, ry + 11.0, 100.0, 32.0, l(en, "Disconnect", "Lepas"), false, WinAction::AgentDisconnect(a.kind));
            } else {
                ui.button(x + w - 118.0, ry + 11.0, 100.0, 32.0, l(en, "Connect", "Sambungkan"), true, WinAction::AgentConnect(a.kind));
            }
        }
    }
    let y2 = y + rows * 54.0 + 14.0;
    ui.card(x, y2, w, 108.0);
    ui.toggle_row(x, y2, w, l(en, "Read Codex quota automatically", "Baca kuota Codex otomatis"), &match &st.codex {
        Some(p) => format!("{} {}", l(en, "Every 15 minutes, with", "Tiap 15 menit, dengan"), p),
        None => l(en, "codex.exe was not found; choose it below", "codex.exe tidak ditemukan; pilih di bawah").to_string(),
    }, c.codex_auto, Setting::CodexAuto, true);
    ui.c.rect(x + 18.0, y2 + 54.0, w - 36.0, 1.0, 0.0, L_DIVIDER);
    ui.c.text(l(en, "Warn me below", "Ingatkan di bawah"), x + 18.0, y2 + 74.0, 200.0, 13.5, Weight::Semibold, L_INK, Align::Left);
    ui.c.text(l(en, "Banner when a window drops this low", "Banner saat sisa kuota serendah ini"), x + 18.0, y2 + 91.0, 260.0, 11.5, Weight::Regular, L_MUTED, Align::Left);
    let opts: Vec<(String, bool, WinAction)> = [10u8, 15, 25].iter().map(|p| (format!("{p}%"), c.pulse_alert == *p, WinAction::Alert(*p))).collect();
    let refs: Vec<(&str, bool, WinAction)> = opts.iter().map(|(a, b, c)| (a.as_str(), *b, c.clone())).collect();
    ui.segmented(x + w - 200.0, y2 + 65.0, 182.0, &refs);
    let by = y2 + 122.0;
    ui.button(x, by, 170.0, 34.0, l(en, "Choose codex.exe…", "Pilih codex.exe…"), false, WinAction::PickCodex);
    ui.button(x + 180.0, by, 190.0, 34.0, l(en, "Copy MCP config", "Salin konfigurasi MCP"), false, WinAction::CopyMcp);
}

fn voice(ui: &mut Ui, c: &Settings, st: &WinState, x: f32, w: f32) {
    let en = c.en();
    ui.heading(l(en, "Voice typing", "Ketik suara"), l(en, "Dictate into any app. Speech never leaves this PC.", "Dikte ke aplikasi apa saja. Suara tidak pernah keluar dari PC ini."), x, 24.0);
    let y = 112.0;
    ui.card(x, y, w, 54.0);
    ui.toggle_row(x, y, w, l(en, "Alt+Shift+Space to dictate", "Alt+Shift+Space untuk dikte"), l(en, "Press once to listen, again to type what you said", "Tekan sekali untuk mendengar, sekali lagi untuk mengetik"), c.voice, Setting::Voice, true);
    let my = y + 74.0;
    ui.c.text(l(en, "Model", "Model"), x, my + 16.0, 140.0, 13.5, Weight::Semibold, L_INK, Align::Left);
    ui.segmented(x + 150.0, my, 300.0, &[
        (l(en, "Base · faster", "Base · cepat"), c.voice_model == "base", WinAction::VoiceModel("base".into())),
        (l(en, "Small · better", "Small · akurat"), c.voice_model == "small", WinAction::VoiceModel("small".into())),
    ]);
    let ly = my + 48.0;
    ui.c.text(l(en, "Language", "Bahasa"), x, ly + 16.0, 140.0, 13.5, Weight::Semibold, L_INK, Align::Left);
    ui.segmented(x + 150.0, ly, 300.0, &[
        ("Auto", c.voice_language == "auto", WinAction::VoiceLanguage("auto".into())),
        ("Indonesia", c.voice_language == "id", WinAction::VoiceLanguage("id".into())),
        ("English", c.voice_language == "en", WinAction::VoiceLanguage("en".into())),
    ]);
    let ty = ly + 70.0;
    let status = if st.voice_ready { l(en, "Model downloaded and ready.", "Model sudah diunduh dan siap.") } else { l(en, "The first use downloads whisper.cpp and the model (about 60 to 190 MB) from GitHub and Hugging Face.", "Pemakaian pertama mengunduh whisper.cpp dan model (sekitar 60 sampai 190 MB) dari GitHub dan Hugging Face.") };
    ui.c.text(status, x, ty, w, 12.5, Weight::Regular, L_MUTED, Align::Left);
    ui.c.text(l(en, "Translate lyrics into", "Terjemahkan lirik ke"), x, ty + 46.0, 200.0, 13.5, Weight::Semibold, L_INK, Align::Left);
    ui.segmented(x + 200.0, ty + 30.0, 250.0, &[
        ("Indonesia", c.translate_to == "id", WinAction::TranslateTo("id".into())),
        ("English", c.translate_to == "en", WinAction::TranslateTo("en".into())),
    ]);
}

fn about(ui: &mut Ui, c: &Settings, st: &WinState, x: f32, w: f32) {
    let en = c.en();
    ui.heading(l(en, "About Wisp", "Tentang Wisp"), l(en, "A light Dynamic Island for Windows, written from scratch in Rust.", "Dynamic Island ringan untuk Windows, ditulis dari nol dengan Rust."), x, 24.0);
    let y = 112.0;
    ui.card(x, y, w, 132.0);
    ui.c.rect(x + 20.0, y + 22.0, 88.0, 34.0, 17.0, (14, 15, 18, 255));
    icons::mark(ui.c, x + 44.0, y + 39.0, 14.0, MINT);
    ui.c.text("13:40", x + 52.0, y + 39.0, 48.0, 12.0, Weight::Heavy, WHITE, Align::Right);
    ui.c.text(&format!("Wisp {}", env!("CARGO_PKG_VERSION")), x + 124.0, y + 32.0, 300.0, 15.0, Weight::Bold, L_INK, Align::Left);
    ui.c.text(l(en, "MIT license · Inter font under SIL OFL 1.1", "Lisensi MIT · Font Inter dengan SIL OFL 1.1"), x + 124.0, y + 52.0, w - 140.0, 12.0, Weight::Regular, L_MUTED, Align::Left);
    let upd = match &st.update {
        Some(v) => format!("{} v{v}", l(en, "New version:", "Versi baru:")),
        None => l(en, "Checks GitHub releases. Updates install only when you press Update.", "Mengecek rilis GitHub. Update dipasang hanya saat kamu menekan Update.").to_string(),
    };
    ui.c.text(&upd, x + 20.0, y + 92.0, w - 200.0, 12.0, Weight::Regular, if st.update.is_some() { MINT_DEEP } else { L_MUTED }, Align::Left);
    if st.update.is_some() {
        ui.button(x + w - 160.0, y + 76.0, 140.0, 34.0, l(en, "Update", "Update"), true, WinAction::InstallUpdate);
    } else {
        ui.button(x + w - 160.0, y + 76.0, 140.0, 34.0, l(en, "Check now", "Cek sekarang"), false, WinAction::CheckUpdate);
    }
    let by = y + 152.0;
    ui.button(x, by, 120.0, 36.0, "GitHub", false, WinAction::OpenRepo);
    ui.button(x + 130.0, by, 150.0, 36.0, l(en, "Replay the tour", "Ulangi tur"), false, WinAction::ReplayTour);
    let _: Color = with_alpha(L_INK, 1.0);
}

fn today(ui: &mut Ui, c: &Settings, st: &WinState, x: f32, w: f32) {
    let en = c.en();
    ui.heading(l(en, "Today", "Hari ini"), l(en, "Sunrise and sunset, a world clock, weather and gentle breaks.", "Matahari terbit dan terbenam, jam dunia, cuaca, dan pengingat istirahat."), x, 24.0);
    let y = 104.0;
    ui.card(x, y, w, 54.0);
    ui.toggle_row(x, y, w, l(en, "Weather", "Cuaca"), l(en, "Temperature for your city from Open-Meteo, every 30 minutes", "Suhu kotamu dari Open-Meteo, tiap 30 menit"), c.weather, Setting::Weather, true);
    let cy = y + 68.0;
    ui.segmented(x, cy, 300.0, &[
        (l(en, "Your city", "Kotamu"), !st.world_mode, WinAction::CityMode(false)),
        (l(en, "World clock (up to 3)", "Jam dunia (maks. 3)"), st.world_mode, WinAction::CityMode(true)),
    ]);
    let cols = 4;
    let cw = (w - 8.0 * (cols as f32 - 1.0)) / cols as f32;
    for (i, city) in crate::day::CITIES.iter().enumerate() {
        let bx = x + (i % cols) as f32 * (cw + 8.0);
        let by = cy + 42.0 + (i / cols) as f32 * 36.0;
        let on = if st.world_mode { c.world_clocks.iter().any(|k| k == city.key) } else { c.city == city.key };
        let hov = ui.hov(bx, by, cw, 30.0);
        ui.c.rect(bx, by, cw, 30.0, 10.0, if on { L_INK } else if hov { L_HOVER } else { L_CARD });
        if !on {
            ui.c.stroke_rect(bx, by, cw, 30.0, 10.0, 1.0, L_BORDER);
        }
        ui.c.text(city.name, bx, by + 15.0, cw, 12.0, Weight::Semibold, if on { WHITE } else { L_INK }, Align::Center);
        ui.hit(bx, by, cw, 30.0, WinAction::City(city.key));
    }
    let ry = cy + 42.0 + 6.0 * 36.0 + 6.0;
    ui.card(x, ry, w, 108.0);
    let rows: [(&str, &str, &[u32], u32, fn(u32) -> WinAction); 2] = [
        (l(en, "Drink water", "Minum air"), l(en, "Reminder until you reach your glasses", "Pengingat sampai target gelas tercapai"), &[0, 30, 60, 90], c.water_minutes, WinAction::Water),
        (l(en, "Eye break", "Istirahat mata"), l(en, "Look 6 metres away for 20 seconds", "Lihat sejauh 6 meter selama 20 detik"), &[0, 20, 30, 45], c.eye_minutes, WinAction::Eye),
    ];
    for (i, (title, sub, opts, cur, act)) in rows.iter().enumerate() {
        let yy = ry + i as f32 * 54.0;
        if i > 0 {
            ui.c.rect(x + 18.0, yy, w - 36.0, 1.0, 0.0, L_DIVIDER);
        }
        ui.c.text(title, x + 18.0, yy + 20.0, 240.0, 13.5, Weight::Semibold, L_INK, Align::Left);
        ui.c.text(sub, x + 18.0, yy + 37.0, 260.0, 11.5, Weight::Regular, L_MUTED, Align::Left);
        let labels: Vec<String> = opts.iter().map(|m| if *m == 0 { l(en, "Off", "Mati").to_string() } else { format!("{m}m") }).collect();
        let items: Vec<(&str, bool, WinAction)> = opts.iter().zip(&labels).map(|(m, lab)| (lab.as_str(), *cur == *m, act(*m))).collect();
        ui.segmented(x + w - 258.0, yy + 11.0, 240.0, &items);
    }
}

fn todo(ui: &mut Ui, c: &Settings, st: &WinState, x: f32, w: f32) {
    let en = c.en();
    ui.heading(l(en, "To-do", "Tugas"), l(en, "Type and press Enter. Start with a time like 09:30 for a reminder.", "Ketik lalu tekan Enter. Awali dengan jam seperti 09:30 untuk pengingat."), x, 24.0);
    let y = 112.0;
    let iw = w - 236.0;
    ui.c.rect(x, y, iw, 40.0, 12.0, L_CARD);
    ui.c.stroke_rect(x, y, iw, 40.0, 12.0, 1.5, MINT_DEEP);
    if st.input.is_empty() {
        ui.c.text(l(en, "09:30 Call the clinic", "09:30 Telepon klinik"), x + 16.0, y + 20.0, iw - 32.0, 13.5, Weight::Regular, L_FAINT, Align::Left);
        ui.c.rect(x + 15.0, y + 11.0, 1.5, 18.0, 0.0, L_INK);
    } else {
        // Keep the end of long text visible.
        let mut shown: &str = &st.input;
        while ui.c.measure(shown, 13.5, Weight::Medium) > iw - 40.0 {
            let mut it = shown.chars();
            it.next();
            shown = it.as_str();
        }
        ui.c.text(shown, x + 16.0, y + 20.0, iw - 32.0, 13.5, Weight::Medium, L_INK, Align::Left);
        let cw = ui.c.measure(shown, 13.5, Weight::Medium);
        ui.c.rect(x + 17.0 + cw, y + 11.0, 1.5, 18.0, 0.0, L_INK);
    }
    let dx = x + iw + 10.0;
    let hov = ui.hov(dx, y, 120.0, 40.0);
    ui.c.rect(dx, y, 120.0, 40.0, 12.0, if st.input_daily { (224, 244, 236, 255) } else if hov { L_HOVER } else { L_CARD });
    ui.c.stroke_rect(dx, y, 120.0, 40.0, 12.0, 1.0, if st.input_daily { MINT_DEEP } else { L_BORDER });
    icons::draw(ui.c, Icon::Refresh, dx + 22.0, y + 20.0, 13.0, if st.input_daily { MINT_DEEP } else { L_MUTED });
    ui.c.text(l(en, "Every day", "Tiap hari"), dx + 36.0, y + 20.0, 80.0, 12.5, Weight::Semibold, if st.input_daily { MINT_DEEP } else { L_INK }, Align::Left);
    ui.hit(dx, y, 120.0, 40.0, WinAction::TodoDaily);
    ui.button(dx + 130.0, y, 96.0, 40.0, l(en, "Add", "Tambah"), true, WinAction::TodoAdd);

    let ly = y + 56.0;
    if st.todos.is_empty() {
        ui.c.text(l(en, "No items yet.", "Belum ada tugas."), x, ly + 20.0, w, 13.0, Weight::Medium, L_MUTED, Align::Left);
    }
    let rows = st.todos.len().min(8);
    if rows > 0 {
        ui.card(x, ly, w, rows as f32 * 46.0);
    }
    for (i, t) in st.todos.iter().take(8).enumerate() {
        let ry = ly + i as f32 * 46.0;
        if i > 0 {
            ui.c.rect(x + 18.0, ry, w - 36.0, 1.0, 0.0, L_DIVIDER);
        }
        let hov = ui.hov(x, ry, w - 50.0, 46.0);
        if hov {
            ui.c.rect(x + 4.0, ry + 3.0, w - 54.0, 40.0, 10.0, L_HOVER);
        }
        let bx = x + 30.0;
        if t.done {
            ui.c.circle(bx, ry + 23.0, 9.0, MINT_DEEP);
            icons::draw(ui.c, Icon::Check, bx, ry + 23.0, 10.0, WHITE);
        } else {
            ui.c.ring(bx, ry + 23.0, 8.5, 1.5, L_FAINT);
        }
        let tag = match (t.at, t.daily) {
            (Some(at), true) => format!("{} · {}", crate::day::hhmm(at), l(en, "every day", "tiap hari")),
            (Some(at), false) => crate::day::hhmm(at),
            (None, true) => l(en, "every day", "tiap hari").to_string(),
            (None, false) => String::new(),
        };
        ui.c.text(&t.title, x + 52.0, ry + 23.0, w - 220.0, 13.5, Weight::Medium, if t.done { L_FAINT } else { L_INK }, Align::Left);
        ui.c.text(&tag, x + w - 200.0, ry + 23.0, 140.0, 11.5, Weight::Medium, L_MUTED, Align::Right);
        ui.hit(x, ry, w - 50.0, 46.0, WinAction::TodoToggle(t.id));
        let del = x + w - 44.0;
        let dh = ui.hov(del, ry + 9.0, 28.0, 28.0);
        if dh {
            ui.c.rect(del, ry + 9.0, 28.0, 28.0, 8.0, (250, 232, 230, 255));
        }
        icons::draw(ui.c, Icon::Trash, del + 14.0, ry + 23.0, 13.0, if dh { (200, 60, 50, 255) } else { L_FAINT });
        ui.hit(del, ry + 9.0, 28.0, 28.0, WinAction::TodoDelete(t.id));
    }
    if st.todos.len() > 8 {
        ui.c.text(&format!("+{} {}", st.todos.len() - 8, l(en, "more", "lagi")), x, ly + 8.0 * 46.0 + 18.0, 200.0, 12.0, Weight::Medium, L_MUTED, Align::Left);
    }
}

pub fn preview(dir: &Path, text: &mut Text) -> std::io::Result<()> {
    let mut cfg = Settings { language: "en".into(), autostart: true, ..Settings::default() };
    let mut st = WinState::default();
    for (i, page) in PAGES.iter().enumerate() {
        st.page = *page;
        if *page == Page::Todo {
            let t = |id, title: &str, done, daily, at| crate::day::Todo { id, title: title.into(), done, daily, at };
            st.input = "17:00 Pick up the".into();
            st.todos = vec![t(2, "Send the slides to Rani", false, false, Some(900)), t(1, "Stretch and refill water", false, true, None), t(3, "Morning walk", true, true, Some(360))];
        }
        if *page == Page::Agent {
            use crate::agents::{Agent, Kind};
            let a = |kind, found, mcp, status_line| Agent { kind, found, mcp, status_line, foreign_status: false };
            st.agents = vec![a(Kind::ClaudeCode, true, true, Some(true)), a(Kind::Codex, true, false, None), a(Kind::Gemini, false, false, None), a(Kind::Cursor, true, true, None), a(Kind::ClaudeDesktop, false, false, None)];
            st.codex = Some("C:\\Users\\you\\AppData\\Roaming\\npm\\codex.exe".into());
        }
        if *page == Page::Phone {
            st.transfer_on = true;
            st.transfer_url = "http://192.168.1.20:47120/p/8f3a…".into();
        }
        let (pm, _) = render(&cfg, &st, text, 1.5);
        std::fs::write(dir.join(format!("3{i}-window-{:?}.png", page).to_lowercase()), crate::png::encode_pixmap(&pm))?;
        cfg.language = if i % 2 == 0 { "id".into() } else { "en".into() };
    }
    Ok(())
}
