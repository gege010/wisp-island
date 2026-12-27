//! The Windows host: windows, message loop, and the glue between the island
//! model and the system services.

mod audio;
mod hotspot;
mod media;
mod setup;
mod selftest;
mod shell;
mod surface;
mod system;
mod util;
mod voice;
mod watch;
mod wic;

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::DwmFlush;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Power::*;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::config::Settings;
use crate::gfx::Picture;
use crate::island::model::*;
use crate::island::render;
use crate::text::Text;
use crate::transfer::{Server, Shelf};
use crate::ui::settings_window::{self as sw, WinAction, WinState};
use util::{clock, post, wide};

const CLASS_ISLAND: &str = "WispIslandHost";
const CLASS_SETTINGS: &str = "WispSettings";
const APP_MEDIA: u32 = WM_APP + 1;
const APP_VOLUME: u32 = WM_APP + 2;
const APP_DEVICES: u32 = WM_APP + 3;
const APP_INBOX: u32 = WM_APP + 4;
const APP_TOGGLE: u32 = WM_APP + 5;
const APP_SETTINGS: u32 = WM_APP + 6;
const APP_TRAY: u32 = WM_APP + 7;
const APP_DOWNLOADS: u32 = WM_APP + 8;
const APP_PRIVACY: u32 = WM_APP + 9;
const APP_VOICE: u32 = WM_APP + 10;
const APP_JOBS: u32 = WM_APP + 11;
const APP_TRANSFER: u32 = WM_APP + 12;
const APP_QUIT: u32 = WM_APP + 13;
const WM_MOUSELEAVE: u32 = 0x02A3;
const TIMER_TICK: usize = 1;
const TIMER_SLOW: usize = 2;
const TIMER_SELFTEST: usize = 3;
const HOTKEY_VOICE: i32 = 1;
const HOTKEY_TOGGLE: i32 = 2;
const REPO: &str = "gege010/wisp-island";

/// Startup trace on stderr when WISP_TRACE is set, for diagnosing a window
/// that does not appear.
fn trace(step: &str) {
    if std::env::var_os("WISP_TRACE").is_some() {
        eprintln!("[{:.3}] {step}", clock());
    }
}

pub enum Signal {
    Toggle,
    Settings,
    Quit,
}

pub use setup::{install, is_setup_exe, uninstall};

/// Lets CLI output reach the terminal that started Wisp (it is a GUI app).
pub fn attach_console() {
    unsafe {
        let h = GetStdHandle(STD_OUTPUT_HANDLE);
        if h.is_null() || h == INVALID_HANDLE_VALUE {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

pub(super) fn running_window() -> HWND {
    let c = wide(CLASS_ISLAND);
    unsafe { FindWindowW(c.as_ptr(), std::ptr::null()) }
}

pub fn notify_running(_dir: &std::path::Path) {
    post(running_window(), APP_INBOX, 0, 0);
}

pub fn signal_running(s: Signal) -> bool {
    let h = running_window();
    if h.is_null() {
        return false;
    }
    post(h, match s { Signal::Toggle => APP_TOGGLE, Signal::Settings => APP_SETTINGS, Signal::Quit => APP_QUIT }, 0, 0);
    true
}

enum Job {
    Lyrics { key: String, cands: Vec<crate::lyrics::Candidate> },
    Translation { key: String, lines: Vec<String> },
    Ping(Option<u32>),
    Codex(Result<crate::pulse::Snapshot, String>),
    Update(Option<(String, String, Option<String>)>),
    Installed(Result<PathBuf, String>),
    Note(String),
    Weather(Option<crate::day::Weather>),
}

/// Something that must run after the app borrow is released, because it
/// starts a nested message loop (menus and file dialogs).
enum Deferred {
    AgentConnect(crate::agents::Kind),
    TrayMenu,
    PickShelfFile,
    PickCodex,
    Import,
    Export,
}

struct App {
    dir: PathBuf,
    island: Island,
    text: Text,
    surface: surface::Layered,
    hwnd: HWND,
    settings: HWND,
    win: WinState,
    win_hits: Vec<(Hit, WinAction)>,
    win_scale: f32,
    hits: Vec<(Hit, Action)>,
    body: Hit,
    /// Something changed; the loop draws one frame for all of it.
    dirty: bool,
    mon: RECT,
    work: RECT,
    frame_pos: (i32, i32),
    scale: f32,
    visible: bool,
    tracking: bool,
    manual_peek: bool,
    media: media::Media,
    audio: audio::Audio,
    voice: voice::Voice,
    cpu: system::CpuMeter,
    lyric_store: crate::lyrics::Store,
    shelf: Arc<Mutex<Shelf>>,
    server: Option<Server>,
    hotspot: Option<hotspot::Hotspot>,
    downloads: Arc<Mutex<Vec<Download>>>,
    privacy: Arc<Mutex<(bool, bool)>>,
    jobs: Arc<Mutex<Vec<Job>>>,
    track_key: String,
    was_low: [bool; 3],
    brightness_seen: bool,
    last_stats: f64,
    selftest: Option<selftest::SelfTest>,
    morph_box: (f32, f32),
    codex_synced: f64,
    started: f64,
    spare: Option<tiny_skia::Pixmap>,
    day: crate::day::DayStore,
    last_minute: i32,
    water_at: f64,
    eye_at: f64,
    weather_at: f64,
    update_asset: Option<String>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

pub fn run_app(dir: PathBuf, open_settings: bool, relaunch: bool) -> Result<(), String> {
    if relaunch {
        std::thread::sleep(std::time::Duration::from_millis(800));
    }
    trace("run_app");
    let Some(_instance) = shell::Instance::claim() else {
        trace("another instance is running");
        signal_running(if open_settings { Signal::Settings } else { Signal::Toggle });
        return Ok(());
    };
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
    }
    trace("dpi and com ready");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    if let Some(d) = util::exe_path().parent() {
        let _ = std::fs::remove_file(d.join("wisp.old.exe"));
    }
    setup::refresh_entry();
    let mut cfg = Settings::load(&dir);
    cfg.autostart = shell::autostart_enabled();
    let hinst = unsafe { GetModuleHandleW(std::ptr::null()) };
    register_class(CLASS_ISLAND, Some(island_proc), true);
    register_class(CLASS_SETTINGS, Some(settings_proc), false);
    let cname = wide(CLASS_ISLAND);
    let title = wide("Wisp");
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            cname.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            10,
            10,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        )
    };
    if hwnd.is_null() {
        return Err("Could not create the island window".into());
    }
    trace("window created");
    let h = hwnd as usize;
    let mut text = Text::new();
    text.set_fallback_loader(Box::new(shell::fallback_fonts));
    let shelf = Arc::new(Mutex::new(Shelf::load(&dir)));
    let downloads = Arc::new(Mutex::new(Vec::new()));
    let privacy = Arc::new(Mutex::new((false, false)));
    watch::watch_downloads(h, APP_DOWNLOADS, downloads.clone());
    watch::watch_privacy(h, APP_PRIVACY, privacy.clone());
    let mut island = Island::new(cfg);
    island.monitors = surface::monitor_rects().len();
    island.autostart = island.cfg.autostart;
    island.pulse = crate::pulse::load_all(&dir);
    let app = App {
        lyric_store: crate::lyrics::Store::new(&dir),
        voice: voice::Voice::new(&dir, h, APP_VOICE),
        media: media::Media::start(hwnd, APP_MEDIA),
        audio: audio::Audio::start(h, APP_VOLUME, APP_DEVICES),
        dir: dir.clone(),
        island,
        text,
        surface: surface::Layered::new(),
        hwnd,
        settings: std::ptr::null_mut(),
        win: WinState::default(),
        win_hits: Vec::new(),
        win_scale: 1.0,
        hits: Vec::new(),
        body: Hit { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
        dirty: true,
        mon: RECT { left: 0, top: 0, right: 1920, bottom: 1080 },
        work: RECT { left: 0, top: 0, right: 1920, bottom: 1040 },
        frame_pos: (0, 0),
        scale: 1.0,
        visible: false,
        tracking: false,
        manual_peek: false,
        cpu: system::CpuMeter::default(),
        shelf,
        server: None,
        hotspot: None,
        downloads,
        privacy,
        jobs: Arc::new(Mutex::new(Vec::new())),
        track_key: String::new(),
        was_low: [false; 3],
        brightness_seen: false,
        last_stats: -10.0,
        selftest: selftest::SelfTest::from_env(),
        morph_box: (0.0, 0.0),
        codex_synced: -10_000.0,
        started: clock(),
        spare: None,
        day: crate::day::DayStore::load(&dir),
        last_minute: -1,
        water_at: 0.0,
        eye_at: 0.0,
        weather_at: -10_000.0,
        update_asset: None,
    };
    trace("services started");
    APP.with(|a| *a.borrow_mut() = Some(app));
    unsafe {
        // Brightness changes arrive as a power setting notification.
        const GUID_BRIGHTNESS: windows_sys::core::GUID = windows_sys::core::GUID::from_u128(0x8ffee2c6_2d01_46be_adb9_398addc5b4ff);
        RegisterPowerSettingNotification(hwnd as HANDLE, &GUID_BRIGHTNESS, DEVICE_NOTIFY_WINDOW_HANDLE);
        RegisterHotKey(hwnd, HOTKEY_TOGGLE, MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, 0x57 /* W */);
        SetTimer(hwnd, TIMER_SLOW, 2000, None);
        if std::env::var_os("WISP_SELFTEST").is_some() {
            SetTimer(hwnd, TIMER_SELFTEST, 100, None);
        }
    }
    shell::tray_add(hwnd, APP_TRAY, "Wisp");
    with_app(|a| {
        a.update_monitor();
        a.apply_hotkeys();
        a.refresh_outputs();
        a.island.mic_muted = a.audio.mic_muted();
        a.island.stats.battery = system::battery();
        a.update_clock();
        a.refresh_day();
        a.water_at = clock();
        a.eye_at = clock();
        a.show(true);
        trace("shown");
        a.frame();
        trace("first frame");
        if a.island.cfg.update_check {
            a.check_update(false);
        }
    });
    if open_settings && with_app(|a| a.island.cfg.tour_done).unwrap_or(true) {
        open_settings_window();
    }
    trace("message loop");
    message_loop();
    trace("message loop ended");
    with_app(|a| {
        shell::tray_remove(a.hwnd);
        if let Some(s) = a.server.take() {
            s.stop();
        }
    });
    APP.with(|a| *a.borrow_mut() = None);
    Ok(())
}

fn register_class(name: &str, proc_: WNDPROC, dblclk: bool) {
    let n = wide(name);
    unsafe {
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: if dblclk { CS_DBLCLKS } else { CS_HREDRAW | CS_VREDRAW },
            lpfnWndProc: proc_,
            hInstance: GetModuleHandleW(std::ptr::null()),
            hIcon: LoadIconW(GetModuleHandleW(std::ptr::null()), 1 as _),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            lpszClassName: n.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassExW(&wc);
    }
}

/// Fallbacks taken because DwmFlush did not wait for the display.
pub(crate) static PACE_FALLBACKS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Keeps shape changes in step with the display. DwmFlush waits for the
/// next refresh (60 to 240 Hz). When it fails or returns at once (no
/// composition, remote sessions), a high resolution timer holds the frame
/// to 60 a second, because a plain sleep rounds up to 16 or 31 ms.
struct Pacer {
    timer: HANDLE,
}

impl Pacer {
    fn new() -> Self {
        use windows_sys::Win32::System::Threading::{CreateWaitableTimerExW, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS};
        let timer = unsafe { CreateWaitableTimerExW(std::ptr::null(), std::ptr::null(), CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS) };
        Pacer { timer }
    }

    fn wait(&mut self, start: f64) {
        use windows_sys::Win32::System::Threading::{SetWaitableTimer, WaitForSingleObject};
        let t0 = clock();
        let ok = unsafe { DwmFlush() } >= 0;
        if ok && clock() - t0 > 0.002 {
            return;
        }
        PACE_FALLBACKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let left = start + 1.0 / 60.0 - clock();
        if left <= 0.0005 {
            return;
        }
        if self.timer.is_null() {
            std::thread::sleep(std::time::Duration::from_secs_f64(left));
            return;
        }
        let due: i64 = -((left * 1e7) as i64);
        unsafe {
            if SetWaitableTimer(self.timer, &due, 0, None, std::ptr::null(), 0) != 0 {
                WaitForSingleObject(self.timer, 50);
            } else {
                std::thread::sleep(std::time::Duration::from_secs_f64(left));
            }
        }
    }
}

fn message_loop() {
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        let mut pacer = Pacer::new();
        loop {
            let (anim, morph, dirty) = with_app(|a| (a.visible && a.island.animating(), a.island.morphing(), a.dirty)).unwrap_or((false, false, false));
            if anim || dirty {
                // Handle everything that is waiting, then draw once.
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    if msg.message == WM_QUIT {
                        return;
                    }
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                let start = clock();
                with_app(|a| {
                    a.dirty = false;
                    a.frame();
                });
                if anim && morph {
                    pacer.wait(start);
                } else if anim {
                    // Ambient motion (music dots, voice level) needs about 30
                    // frames a second; wake early for any input.
                    MsgWaitForMultipleObjects(0, std::ptr::null(), 0, 33, QS_ALLINPUT);
                }
            } else {
                with_app(|a| a.schedule());
                let r = GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0);
                if r == 0 || r == -1 {
                    return;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

impl App {
    fn monitor(&self) -> (RECT, RECT) {
        (self.mon, self.work)
    }

    /// Finds the screen the island lives on; called on start, on display or
    /// setting changes and every 2 seconds, not on every frame.
    fn update_monitor(&mut self) {
        let (m, w) = self.find_monitor();
        if m.left != self.mon.left || m.top != self.mon.top || m.right != self.mon.right || m.bottom != self.mon.bottom {
            self.dirty = true;
        }
        self.mon = m;
        self.work = w;
        self.scale = surface::dpi_for_rect(&m);
    }

    fn find_monitor(&self) -> (RECT, RECT) {
        let list = surface::monitor_rects();
        let pick = match self.island.cfg.monitor.as_str() {
            "cursor" => {
                let r = surface::cursor_monitor();
                return list.iter().find(|(m, _, _)| m.left == r.left && m.top == r.top).map(|(m, w, _)| (*m, *w)).unwrap_or((r, r));
            }
            "primary" => 0,
            n => n.parse::<usize>().unwrap_or(1).saturating_sub(1),
        };
        list.get(pick).or(list.first()).map(|(m, w, _)| (*m, *w)).unwrap_or((RECT { left: 0, top: 0, right: 1920, bottom: 1080 }, RECT { left: 0, top: 0, right: 1920, bottom: 1080 }))
    }

    fn schedule(&mut self) {
        let wait = (self.island.next_wake() * 1000.0).clamp(16.0, 60_000.0) as u32;
        unsafe {
            SetTimer(self.hwnd, TIMER_TICK, wait, None);
        }
    }

    fn show(&mut self, on: bool) -> bool {
        if on == self.visible {
            return false;
        }
        self.visible = on;
        unsafe {
            ShowWindow(self.hwnd, if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
        true
    }

    fn update_clock(&mut self) {
        let t = util::local_time();
        let en = self.island.en();
        self.island.clock = if self.island.cfg.clock_24h {
            format!("{:02}:{:02}", t.wHour, t.wMinute)
        } else {
            let h = if t.wHour % 12 == 0 { 12 } else { t.wHour % 12 };
            format!("{h}:{:02}", t.wMinute)
        };
        let days_en = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        let days_id = ["Min", "Sen", "Sel", "Rab", "Kam", "Jum", "Sab"];
        let d = (t.wDayOfWeek as usize).min(6);
        self.island.date = format!("{} {}", if en { days_en[d] } else { days_id[d] }, t.wDay);
    }

    fn frame(&mut self) {
        let now = clock();
        self.island.tick(now);
        if let Voice::Listening { since, .. } = self.island.voice {
            self.island.voice = Voice::Listening { level: self.voice.level(), since };
        }
        let mon = self.mon;
        // While the shape moves, draw into one fixed frame that fits every
        // step of the move, so the window is not resized on each frame.
        let morph = self.island.morphing();
        if morph {
            let (tw, th, _) = self.island.target_size();
            let cur = render::frame_size(&self.island, self.island.shape.w.value, self.island.shape.h.value);
            let tgt = render::frame_size(&self.island, tw, th);
            self.morph_box = (self.morph_box.0.max(cur.0).max(tgt.0), self.morph_box.1.max(cur.1).max(tgt.1));
        } else {
            self.morph_box = (0.0, 0.0);
        }
        let t0 = clock();
        let f = render::render_into(&self.island, &mut self.text, self.scale, self.morph_box, self.spare.take());
        let t1 = clock();
        let w = f.pm.width() as i32;
        let x = mon.left + ((mon.right - mon.left) - w) / 2;
        let y = mon.top;
        self.frame_pos = (x, y);
        self.hits = f.hits;
        self.body = f.body;
        self.surface.present(self.hwnd, &f.pm, x, y, !morph);
        if let Some(st) = &mut self.selftest {
            st.frame((t1 - t0) * 1000.0, (clock() - t1) * 1000.0, t0);
        }
        // Keep the buffer for the next frame, except once the island has
        // settled small again, so a closed island holds no large buffer.
        if morph || self.island.expanded {
            self.spare = Some(f.pm);
        }
    }

    fn apply_hotkeys(&mut self) {
        unsafe {
            UnregisterHotKey(self.hwnd, HOTKEY_VOICE);
            if self.island.cfg.voice {
                RegisterHotKey(self.hwnd, HOTKEY_VOICE, MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, VK_SPACE as u32);
            }
        }
    }

    fn save(&mut self) {
        let _ = self.island.cfg.save(&self.dir);
    }

    fn refresh_outputs(&mut self) {
        self.island.outputs = self.audio.outputs();
    }

    fn spawn(&self, work: impl FnOnce() -> Job + Send + 'static) {
        let (jobs, h) = (self.jobs.clone(), self.hwnd as usize);
        let _ = std::thread::Builder::new().stack_size(512 * 1024).spawn(move || {
            let j = work();
            if let Ok(mut q) = jobs.lock() {
                q.push(j);
            }
            post(h as HWND, APP_JOBS, 0, 0);
        });
    }

    fn check_update(&self, manual: bool) {
        self.spawn(move || {
            if !manual {
                std::thread::sleep(std::time::Duration::from_secs(15));
            }
            let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
            let found = crate::net::get(&url, &[("User-Agent", "Wisp"), ("Accept", "application/vnd.github+json")])
                .ok()
                .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
                .and_then(|v| {
                    let tag = v.get("tag_name")?.as_str()?.trim_start_matches('v').to_string();
                    let page = v.get("html_url")?.as_str()?.to_string();
                    let asset = v.get("assets").and_then(|a| a.as_array()).and_then(|list| {
                        list.iter().filter_map(|a| a.get("browser_download_url")?.as_str()).find(|u| {
                            u.starts_with(&format!("https://github.com/{REPO}/releases/download/")) && u.ends_with("/wisp.exe")
                        })
                    });
                    newer(&tag, env!("CARGO_PKG_VERSION")).then(|| (tag, page, asset.map(str::to_string)))
                });
            Job::Update(found)
        });
    }

    fn on_media(&mut self) {
        let Some(s) = self.media.take() else { return };
        let now = clock();
        let m = &mut self.island.media;
        m.available = s.available;
        m.title = s.title.clone();
        m.artist = s.artist.clone();
        m.album = s.album.clone();
        m.app = s.app.clone();
        m.playing = s.playing;
        m.position = s.position;
        m.duration = s.duration;
        m.read_at = now;
        m.can_seek = s.can_seek;
        if s.track_changed {
            m.art = s.art.as_ref().and_then(|(w, h, px)| Picture::from_rgba(*w, *h, px));
            m.accent = m.art.as_ref().map(|p| p.accent());
            self.load_lyrics();
        }
    }

    fn load_lyrics(&mut self) {
        let (title, artist, album, dur) = (self.island.media.title.clone(), self.island.media.artist.clone(), self.island.media.album.clone(), self.island.media.duration);
        let key = format!("{title}\u{1}{artist}");
        self.track_key = key.clone();
        self.island.lyrics = Lyrics { key: key.clone(), offset: self.lyric_store.offset(&title, &artist), ..Default::default() };
        if !self.island.cfg.lyrics || title.is_empty() {
            return;
        }
        if let Some(c) = self.lyric_store.cached(&title, &artist) {
            self.apply_lyrics(&key, c);
            return;
        }
        self.island.lyrics.loading = true;
        self.spawn(move || {
            let cands = crate::lyrics::search(&title, &artist, &album, dur);
            Job::Lyrics { key, cands }
        });
    }

    fn apply_lyrics(&mut self, key: &str, cands: Vec<crate::lyrics::Candidate>) {
        if key != self.track_key {
            return;
        }
        let l = &mut self.island.lyrics;
        l.loading = false;
        l.missing = cands.is_empty();
        l.lines = cands.first().map(|c| crate::lyrics::parse_lrc(&c.lrc)).unwrap_or_default();
        l.candidates = cands;
        l.chosen = 0;
        if self.island.cfg.translate && !self.island.lyrics.lines.is_empty() {
            self.request_translation();
        }
    }

    fn request_translation(&mut self) {
        let lines = self.island.lyrics.lines.clone();
        let lang = self.island.cfg.translate_to.clone();
        let lrc = self.island.lyrics.candidates.get(self.island.lyrics.chosen).map(|c| c.lrc.clone()).unwrap_or_default();
        if let Some(t) = self.lyric_store.translation(&lrc, &lang) {
            self.island.lyrics.translated = t;
            return;
        }
        let key = self.track_key.clone();
        self.spawn(move || match crate::lyrics::translate(&lines, &lang) {
            Ok(t) => Job::Translation { key, lines: t },
            Err(_) => Job::Translation { key, lines: Vec::new() },
        });
    }

    fn on_jobs(&mut self) {
        let jobs: Vec<Job> = self.jobs.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
        let en = self.island.en();
        for j in jobs {
            match j {
                Job::Lyrics { key, cands } => {
                    let (t, a) = (self.island.media.title.clone(), self.island.media.artist.clone());
                    if key == self.track_key {
                        self.lyric_store.save(&t, &a, &cands);
                    }
                    self.apply_lyrics(&key, cands);
                }
                Job::Translation { key, lines } => {
                    if key == self.track_key && !lines.is_empty() {
                        let lrc = self.island.lyrics.candidates.get(self.island.lyrics.chosen).map(|c| c.lrc.clone()).unwrap_or_default();
                        self.lyric_store.save_translation(&lrc, &self.island.cfg.translate_to, &lines);
                        self.island.lyrics.translated = lines;
                    }
                }
                Job::Ping(ms) => {
                    self.island.stats.ping_running = false;
                    self.island.stats.ping_ms = ms;
                }
                Job::Codex(r) => {
                    self.island.pulse_syncing = false;
                    match r {
                        Ok(_) => {
                            self.island.pulse_note.clear();
                            self.island.pulse = crate::pulse::load_all(&self.dir);
                        }
                        Err(e) => self.island.pulse_note = e,
                    }
                }
                Job::Installed(r) => match r {
                    Ok(exe) => {
                        let _ = std::process::Command::new(&exe).arg("--relaunch").arg("--background").spawn();
                        unsafe { PostQuitMessage(0) };
                    }
                    Err(e) => {
                        self.win.note = e.clone();
                        self.island.push_toast(ToastKind::Warn, "Update", &e);
                    }
                },
                Job::Update(u) => {
                    if let Some((v, url, asset)) = &u {
                        self.update_asset = asset.clone();
                        self.win.update = Some(v.clone());
                        if self.island.update.is_none() {
                            self.island.push_toast(ToastKind::Info, &format!("Wisp {v}"), l(en, "A new version is on GitHub", "Versi baru tersedia di GitHub"));
                        }
                        self.island.update = Some((v.clone(), url.clone()));
                    }
                }
                Job::Note(n) => self.island.push_toast(ToastKind::Info, "Wisp", &n),
                Job::Weather(w) => {
                    if w.is_some() {
                        self.island.day.weather = w;
                    }
                }
            }
        }
    }

    fn on_inbox(&mut self) {
        let en = self.island.en();
        for cmd in crate::agent::drain(&self.dir) {
            if let crate::agent::Command::DropFile { path, message, open } = &cmd {
                let p = PathBuf::from(path);
                if let Some(item) = self.shelf.lock().unwrap().add_file(&p, false) {
                    let body = message.clone().unwrap_or_else(|| item.name.clone());
                    self.island.push_toast(ToastKind::File, l(en, "Ready for your phone", "Siap untuk HP-mu"), &body);
                }
                if *open {
                    if self.server.is_none() {
                        self.set_transfer(true);
                    }
                    self.island.tab = Tab::Transfer;
                    self.island.expanded = true;
                }
                self.sync_shelf();
            } else if let crate::agent::Command::Todo { title, daily, at } = &cmd {
                if self.day.add(title, *daily, *at).is_some() {
                    let body = match at {
                        Some(t) => format!("{} · {}", crate::day::hhmm(*t), title),
                        None => title.clone(),
                    };
                    self.island.push_toast(ToastKind::Agent, l(en, "Added to to-do", "Masuk ke daftar tugas"), &body);
                    self.day_changed();
                }
            } else if let crate::agent::Command::Note { text, .. } = &cmd {
                self.shelf.lock().unwrap().add_note(text, false);
                self.sync_shelf();
                self.island.apply_agent(cmd);
            } else {
                self.island.apply_agent(cmd);
            }
        }
        // Agent Pulse changes also arrive through this ping.
        self.island.pulse = crate::pulse::load_all(&self.dir);
        let t = crate::pulse::now();
        for i in 0..3 {
            let low = self.island.pulse[i].low(t, self.island.cfg.pulse_alert);
            if low && !self.was_low[i] {
                let w = self.island.pulse[i].lowest(t).map(|w| format!("{} {}% {}", w.label, w.left, l(en, "left", "tersisa"))).unwrap_or_default();
                self.island.push_toast(ToastKind::Warn, &format!("{} {}", crate::pulse::SOURCES[i], l(en, "quota low", "kuota menipis")), &w);
            }
            self.was_low[i] = low;
        }
    }

    fn sync_shelf(&mut self) {
        let items = self.shelf.lock().unwrap().items.clone();
        self.island.transfer.items = items
            .into_iter()
            .map(|i| ShelfItem { id: i.id, name: i.name, size: i.size, from_phone: i.from_phone, note: i.note.is_some(), at: i.at })
            .collect();
    }

    fn set_transfer(&mut self, on: bool) {
        if on {
            let (h, en) = (self.hwnd as usize, self.island.en());
            let jobs = self.jobs.clone();
            let ev: Arc<dyn Fn(crate::transfer::Event) + Send + Sync> = Arc::new(move |e| {
                let note = match e {
                    crate::transfer::Event::Received { name, size, .. } => format!("{} {name} ({})", l(en, "Received", "Diterima"), render::format_size(size)),
                    crate::transfer::Event::Note { text } => format!("{} {}", l(en, "Note:", "Catatan:"), text.chars().take(80).collect::<String>()),
                    crate::transfer::Event::PhoneSeen => String::new(),
                    crate::transfer::Event::Changed => String::new(),
                };
                if let Ok(mut q) = jobs.lock() {
                    if !note.is_empty() {
                        q.push(Job::Note(note));
                    }
                }
                post(h as HWND, APP_TRANSFER, 0, 0);
            });
            match Server::start(self.shelf.clone(), ev) {
                Ok(mut s) => {
                    if self.hotspot.is_some() {
                        s.ip = hotspot::HOST_IP;
                    }
                    self.island.transfer.url = s.url();
                    self.island.transfer.qr = crate::transfer::qr_matrix(&s.url());
                    self.island.transfer.running = true;
                    self.win.transfer_on = true;
                    self.win.transfer_url = s.url();
                    self.server = Some(s);
                }
                Err(e) => self.island.push_toast(ToastKind::Warn, "Transfer", &e.to_string()),
            }
        } else {
            if let Some(s) = self.server.take() {
                s.stop();
            }
            self.hotspot = None;
            self.island.transfer.running = false;
            self.island.transfer.hotspot = None;
            self.island.transfer.phones = 0;
            self.win.transfer_on = false;
        }
        self.sync_shelf();
    }

    fn run(&mut self, fx: Vec<Effect>) -> Option<Deferred> {
        let mut deferred = None;
        let en = self.island.en();
        for e in fx {
            match e {
                Effect::MediaPlayPause => self.media.send(media::Cmd::PlayPause),
                Effect::MediaNext => self.media.send(media::Cmd::Next),
                Effect::MediaPrev => self.media.send(media::Cmd::Prev),
                Effect::MediaSeek(p) => self.media.send(media::Cmd::Seek(p)),
                Effect::SaveSettings => {
                    self.save();
                    self.apply_hotkeys();
                    self.refresh_day();
                    if self.island.cfg.weather && self.island.day.weather.is_none() && clock() - self.weather_at > 20.0 {
                        self.fetch_weather();
                    }
                    if self.island.cfg.lyrics && self.island.lyrics.lines.is_empty() && !self.island.lyrics.loading && self.island.media.available {
                        self.load_lyrics();
                    }
                }
                Effect::SaveLyricOffset(o) => {
                    let (t, a) = (self.island.media.title.clone(), self.island.media.artist.clone());
                    self.lyric_store.set_offset(&t, &a, o);
                }
                Effect::Translate => self.request_translation(),
                Effect::PulseSync(i) => {
                    if i == 0 {
                        match std::env::var_os("WISP_CODEX_EXE").map(PathBuf::from).or_else(|| self.codex_path()) {
                            Some(exe) => self.sync_codex(exe),
                            None => deferred = Some(Deferred::PickCodex),
                        }
                    } else {
                        self.island.pulse = crate::pulse::load_all(&self.dir);
                    }
                }
                Effect::Transfer(on) => self.set_transfer(on),
                Effect::OpenShelfItem(id) => {
                    let item = self.shelf.lock().unwrap().items.iter().find(|i| i.id == id).cloned();
                    if let Some(it) = item {
                        match (&it.path, &it.note) {
                            (Some(p), _) => util::reveal(p),
                            (None, Some(n)) => {
                                util::set_clipboard_text(self.hwnd, n);
                                self.island.push_toast(ToastKind::Info, l(en, "Note copied", "Catatan disalin"), &it.name);
                            }
                            _ => {}
                        }
                    }
                }
                Effect::RemoveShelfItem(id) => {
                    self.shelf.lock().unwrap().remove(&id);
                    self.sync_shelf();
                }
                Effect::CopyText(t) => {
                    util::set_clipboard_text(self.hwnd, &t);
                }
                Effect::PickFileForShelf => deferred = Some(Deferred::PickShelfFile),
                Effect::Hotspot => {
                    if self.hotspot.is_none() {
                        match hotspot::Hotspot::start() {
                            Ok(h) => {
                                self.island.transfer.hotspot = Some((h.ssid.clone(), h.pass.clone()));
                                self.hotspot = Some(h);
                                // Restart the server so the link uses the hotspot address.
                                self.set_transfer(false);
                                let hs = self.island.transfer.hotspot.clone();
                                self.set_transfer(true);
                                self.island.transfer.hotspot = hs;
                            }
                            Err(e) => self.island.push_toast(ToastKind::Warn, l(en, "Offline mode", "Mode offline"), &e),
                        }
                    }
                }
                Effect::SetAudioOut(id) => {
                    if !audio::set_default_output(&id) {
                        self.island.push_toast(ToastKind::Warn, l(en, "Sound output", "Output suara"), l(en, "Windows did not switch the device", "Windows tidak mengganti perangkat"));
                    }
                }
                Effect::ToggleMic => {
                    if let Some(m) = self.audio.toggle_mic() {
                        self.island.mic_muted = Some(m);
                        self.island.show_hud(Hud::Mic { muted: m });
                    }
                }
                Effect::Ping => self.spawn(|| Job::Ping(system::ping())),
                Effect::Screenshot => {
                    let (mon, _) = self.monitor();
                    self.island.expanded = false;
                    self.frame();
                    self.show(false);
                    std::thread::sleep(std::time::Duration::from_millis(120));
                    let r = system::screenshot(&mon, self.hwnd);
                    self.show(true);
                    match r {
                        Ok(p) => self.island.push_toast(ToastKind::Done, l(en, "Screenshot saved and copied", "Tangkapan disimpan dan disalin"), &p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()),
                        Err(e) => self.island.push_toast(ToastKind::Warn, l(en, "Screenshot", "Tangkapan layar"), &e),
                    }
                }
                Effect::Lock => system::lock(),
                Effect::Sleep => system::sleep(),
                Effect::Voice => {
                    if !self.island.cfg.voice {
                        self.island.cfg.voice = true;
                        self.save();
                        self.apply_hotkeys();
                    }
                    let (m, lang) = (self.island.cfg.voice_model.clone(), self.island.cfg.voice_language.clone());
                    self.voice.toggle(&m, &lang, clock());
                }
                Effect::OpenSettings => {
                    let h = self.hwnd;
                    post(h, APP_SETTINGS, 0, 0);
                }
                Effect::OpenDataFolder => util::shell_open(&self.dir.display().to_string()),
                Effect::ApplyAutostart(on) => {
                    if !shell::set_autostart(on, &util::exe_path()) {
                        self.island.cfg.autostart = !on;
                    }
                    self.island.autostart = self.island.cfg.autostart;
                }
                Effect::Reposition => {
                    self.island.monitors = surface::monitor_rects().len();
                    self.update_monitor();
                }
                Effect::Quit => unsafe {
                    PostQuitMessage(0);
                },
                Effect::Notify(t, b) => self.island.push_toast(ToastKind::Info, &t, &b),
                Effect::Water => {
                    self.day.water = self.island.day.water;
                    self.water_at = clock();
                    self.day_changed();
                }
                Effect::TodoToggle(id) => {
                    self.day.toggle(id);
                    self.day_changed();
                }
                Effect::TodoEdit => {
                    self.win.page = sw::Page::Todo;
                    self.island.expanded = false;
                    post(self.hwnd, APP_SETTINGS, 0, 0);
                }
                Effect::Weather => self.fetch_weather(),
            }
        }
        deferred
    }

    fn refresh_day(&mut self) {
        let t = util::local_time();
        let today = format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay);
        if self.day.roll(&today) {
            self.day.save();
        }
        let utc = util::utc_minutes();
        let mine = util::local_offset();
        let c = crate::day::city(&self.island.cfg.city);
        let off = util::zone_offset(c.tz).unwrap_or(c.std_offset);
        let ct = util::minutes_to_st(utc + off as i64);
        let h24 = self.island.cfg.clock_24h;
        let fmt = |st: &windows_sys::Win32::Foundation::SYSTEMTIME| {
            if h24 {
                format!("{:02}:{:02}", st.wHour, st.wMinute)
            } else {
                format!("{}:{:02} {}", if st.wHour % 12 == 0 { 12 } else { st.wHour % 12 }, st.wMinute, if st.wHour < 12 { "AM" } else { "PM" })
            }
        };
        let clocks = self
            .island
            .cfg
            .world_clocks
            .iter()
            .map(|k| {
                let w = crate::day::city(k);
                let o = util::zone_offset(w.tz).unwrap_or(w.std_offset);
                (w.name.to_string(), fmt(&util::minutes_to_st(utc + o as i64)), o - mine)
            })
            .collect();
        let d = &mut self.island.day;
        d.city = c.name.to_string();
        d.sun = crate::day::sun_times(c, ct.wYear as i32, ct.wMonth as u32, ct.wDay as u32, off);
        d.now_min = ct.wHour as i32 * 60 + ct.wMinute as i32;
        d.clocks = clocks;
        d.water = self.day.water;
        d.todos = self.day.sorted();
        self.win.todos = d.todos.clone();
    }

    /// Runs once per wall-clock minute: reminders and the weather refresh.
    /// Returns true when the minute changed (the clock needs a redraw).
    fn minute_tick(&mut self) -> bool {
        let t = util::local_time();
        let now_min = t.wHour as i32 * 60 + t.wMinute as i32;
        if now_min == self.last_minute {
            return false;
        }
        let first = self.last_minute < 0;
        self.last_minute = now_min;
        self.update_clock();
        self.refresh_day();
        if first {
            return true;
        }
        let en = self.island.en();
        let now = clock();
        let due: Vec<String> = self.day.todos.iter().filter(|x| !x.done && x.at == Some(now_min)).map(|x| x.title.clone()).collect();
        for title in due {
            self.island.push_toast(ToastKind::Info, l(en, "Reminder", "Pengingat"), &title);
        }
        let quiet = self.island.hidden_fullscreen;
        let wm = self.island.cfg.water_minutes as f64 * 60.0;
        if wm > 0.0 && now - self.water_at >= wm && !quiet {
            self.water_at = now;
            if self.day.water < self.island.cfg.water_goal {
                let body = format!("{} {}/{}", l(en, "Glasses today", "Gelas hari ini"), self.day.water, self.island.cfg.water_goal);
                self.island.push_toast(ToastKind::Info, l(en, "Time for some water", "Waktunya minum air"), &body);
            }
        }
        let em = self.island.cfg.eye_minutes as f64 * 60.0;
        if em > 0.0 && now - self.eye_at >= em && !quiet {
            self.eye_at = now;
            self.island.push_toast(ToastKind::Info, l(en, "Rest your eyes", "Istirahatkan mata"), l(en, "Look at something 6 metres away for 20 seconds", "Lihat benda sejauh 6 meter selama 20 detik"));
        }
        if self.island.cfg.weather && now - self.weather_at > 30.0 * 60.0 {
            self.fetch_weather();
        }
        true
    }

    fn fetch_weather(&mut self) {
        if !self.island.cfg.weather {
            return;
        }
        self.weather_at = clock();
        let url = crate::day::weather_url(crate::day::city(&self.island.cfg.city));
        self.spawn(move || {
            let w = crate::net::get(&url, &[("User-Agent", "Wisp")])
                .ok()
                .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
                .and_then(|v| crate::day::parse_weather(&v));
            Job::Weather(w)
        });
    }

    fn day_changed(&mut self) {
        self.day.save();
        self.refresh_day();
        self.refresh_window();
    }

    /// One step of the WISP_SELFTEST run. Returns 1 to open the settings
    /// window, 2 to close it and 3 to quit, which must happen outside the
    /// app borrow.
    fn selftest_tick(&mut self) -> u8 {
        let now = clock();
        let morphing = self.island.morphing();
        let Some(st) = self.selftest.as_mut() else { return 0 };
        if st.started < 0.0 {
            st.started = now;
            st.step_at = now;
        }
        let since = now - st.step_at;
        let settled = !morphing && since > 0.4;
        let mut action: Option<Action> = None;
        let mut code = 0;
        let advance = match st.step {
            0 if now - st.started >= 2.0 => {
                st.memory("just started");
                true
            }
            1 if since >= 5.0 => {
                st.memory("idle 5 s");
                st.begin("music compact");
                true
            }
            2 if since >= 3.0 => {
                st.report();
                st.memory("music, cover, lyrics");
                st.begin("open");
                action = Some(Action::Expand);
                true
            }
            3 | 4 | 5 | 6 if settled => {
                st.report();
                let tab = [Tab::Today, Tab::Agent, Tab::Controls, Tab::Music][st.step - 3];
                st.begin(&format!("tab {tab:?}"));
                action = Some(Action::Tab(tab));
                true
            }
            7 if settled => {
                st.report();
                true
            }
            8 if since >= 1.0 => {
                st.memory("panel open");
                st.begin("close");
                action = Some(Action::Collapse);
                true
            }
            9 if settled => {
                st.report();
                true
            }
            10 if since >= 2.0 => {
                st.memory("after closing");
                code = 1;
                true
            }
            11 if since >= 1.5 => {
                st.memory("settings window open");
                code = 2;
                true
            }
            12 if since >= 1.5 => {
                st.memory("settings window closed");
                true
            }
            13 if since >= 10.0 => {
                st.memory("idle again 10 s");
                code = 3;
                true
            }
            _ => false,
        };
        if advance {
            st.step += 1;
            st.step_at = now;
        }
        if advance && self.selftest.as_ref().is_some_and(|s| s.step == 2) {
            self.fake_music();
        }
        if let Some(a) = action {
            let fx = self.island.handle(a);
            self.run(fx);
        }
        self.dirty = true;
        code
    }

    /// Made-up music with a cover and lyrics for the self test.
    fn fake_music(&mut self) {
        let n = 256u32;
        let mut px = Vec::with_capacity((n * n * 4) as usize);
        for y in 0..n {
            for x in 0..n {
                px.extend_from_slice(&[(40 + x * 180 / n) as u8, (60 + y * 90 / n) as u8, (240 - x * 90 / n) as u8, 255]);
            }
        }
        let now = clock();
        let m = &mut self.island.media;
        m.available = true;
        m.playing = true;
        m.title = "Low Tide".into();
        m.artist = "Harbor Lights".into();
        m.app = "Spotify".into();
        m.duration = 214.0;
        m.position = 60.0;
        m.read_at = now;
        m.art = Picture::from_rgba(n, n, &px);
        m.accent = m.art.as_ref().map(|p| p.accent());
        let lrc = "[00:58.00]Lanterns over quiet water\n[01:02.00]We keep the window open late\n[01:09.00]Morning finds us half awake\n[01:15.00]Soft static on the radio";
        self.island.lyrics.lines = crate::lyrics::parse_lrc(lrc);
        self.island.lyrics.loading = false;
    }

    fn refresh_agents(&mut self) {
        if let Some(h) = crate::agents::Home::from_env() {
            self.win.agents = crate::agents::detect(&h);
        }
        self.win.codex = self.codex_path().map(|p| p.display().to_string());
    }

    /// Connects an agent after the person agreed to the described change.
    fn agent_connect(&mut self, k: crate::agents::Kind) -> Result<String, String> {
        use crate::agents::{self as ag, Kind};
        let h = ag::Home::from_env().ok_or("No user folder")?;
        let exe = util::exe_path().display().to_string();
        let en = self.island.en();
        let mut notes = Vec::new();
        if k == Kind::ClaudeCode {
            let agent = ag::detect(&h).into_iter().find(|a| a.kind == k);
            if !agent.as_ref().is_some_and(|a| a.mcp) {
                run_hidden("claude", &ag::claude_cli_args(true, &exe))
                    .map_err(|e| format!("{} {e}", l(en, "Claude Code's command did not run:", "Perintah Claude Code gagal:")))?;
            }
            match ag::connect_status_line(&h, &exe) {
                Ok(_) => {}
                Err(e) => notes.push(e),
            }
        } else if let Some(b) = ag::connect_file(k, &h, &exe)? {
            notes.push(format!("{} {}", l(en, "Backup:", "Cadangan:"), b.display()));
        }
        Ok(notes.join("\n"))
    }

    fn agent_disconnect(&mut self, k: crate::agents::Kind) -> Result<(), String> {
        use crate::agents::{self as ag, Kind};
        let h = ag::Home::from_env().ok_or("No user folder")?;
        if k == Kind::ClaudeCode {
            let _ = ag::disconnect_status_line(&h);
            run_hidden("claude", &ag::claude_cli_args(false, ""))
        } else {
            ag::disconnect_file(k, &h)
        }
    }

    /// The codex.exe the person chose, or else one found on this PC.
    fn codex_path(&self) -> Option<PathBuf> {
        std::fs::read_to_string(self.dir.join("codex-path.txt"))
            .ok()
            .map(|s| PathBuf::from(s.trim()))
            .filter(|p| p.is_file())
            .or_else(|| crate::agents::Home::from_env().and_then(|h| crate::agents::find_codex(&h, std::env::var_os("PATH").as_deref())))
    }

    fn sync_codex(&mut self, exe: PathBuf) {
        self.island.pulse_syncing = true;
        let dir = self.dir.clone();
        self.spawn(move || Job::Codex(crate::pulse::sync_codex(&dir, &exe)));
    }

    fn click(&mut self, x: f32, y: f32) -> Option<Deferred> {
        let hit = self.hits.iter().rev().find(|(h, _)| x >= h.x && x <= h.x + h.w && y >= h.y && y <= h.y + h.h).map(|(_, a)| a.clone());
        let action = hit?;
        if action == Action::Expand {
            self.activate();
        }
        if let Action::Toggle(Setting::Voice) = action {
            // handled through SaveSettings
        }
        let fx = self.island.handle(action);
        let d = self.run(fx);
        self.refresh_window();
        d
    }

    fn activate(&mut self) {
        unsafe {
            SetForegroundWindow(self.hwnd);
        }
    }

    fn refresh_window(&mut self) {
        if !self.settings.is_null() {
            unsafe {
                InvalidateRect(self.settings, std::ptr::null(), 0);
            }
        }
    }

    /// Light checks every 2 seconds; returns true when the island must redraw.
    fn slow_tick(&mut self) -> bool {
        let mut dirty = self.minute_tick();
        self.update_monitor();
        let now = clock();
        let (mon, _) = self.monitor();
        let front = system::front_state(&[self.hwnd, self.settings], &mon);
        let hide = front == system::Front::Fullscreen && self.island.cfg.hide_in_fullscreen && !self.island.expanded;
        self.island.hidden_fullscreen = hide;
        let important = matches!(self.island.compact(), Compact::Voice | Compact::Toast);
        dirty |= self.show(!hide || important);
        let peek = self.manual_peek || (front == system::Front::Maximized && self.island.cfg.compact_when_maximized);
        if peek != self.island.peek {
            self.island.peek = peek;
            dirty = true;
        }
        let agent_tab = self.island.expanded && self.island.tab == Tab::Agent;
        let due = if agent_tab { 120.0 } else { 900.0 };
        if self.island.cfg.codex_auto && !self.island.pulse_syncing && now - self.codex_synced > due && now - self.started > 20.0 {
            self.codex_synced = now;
            if let Some(exe) = self.codex_path() {
                self.sync_codex(exe);
            }
        }
        let pill = self.island.cfg.sys_pill && self.visible && self.island.compact() == Compact::Idle;
        if (pill || self.island.expanded && self.island.tab == Tab::Controls) && now - self.last_stats > 1.5 {
            self.read_stats();
            dirty = true;
        }
        dirty
    }

    fn read_stats(&mut self) {
        self.last_stats = clock();
        let m = system::memory();
        let s = &mut self.island.stats;
        s.cpu = self.cpu.sample();
        s.ram_pct = m.pct;
        s.ram_used_gb = m.used_gb;
        s.ram_total_gb = m.total_gb;
        s.own_mb = system::own_mb();
        s.battery = system::battery();
        s.uptime_h = system::uptime_h();
    }

    fn win_action(&mut self, a: WinAction) -> Option<Deferred> {
        let en = self.island.en();
        let mut d = None;
        match a {
            WinAction::Page(p) => {
                self.win.page = p;
                if p == sw::Page::Agent {
                    self.refresh_agents();
                }
            }
            WinAction::Toggle(s) => {
                let fx = self.island.handle(Action::Toggle(s));
                d = self.run(fx);
            }
            WinAction::Focus(m) => {
                let fx = self.island.handle(Action::FocusMinutes(m));
                d = self.run(fx);
            }
            WinAction::Alert(p) => {
                self.island.cfg.pulse_alert = p;
                self.save();
            }
            WinAction::VoiceModel(m) => {
                self.island.cfg.voice_model = m;
                self.save();
            }
            WinAction::VoiceLanguage(l) => {
                self.island.cfg.voice_language = l;
                self.save();
            }
            WinAction::TranslateTo(t) => {
                self.island.cfg.translate_to = t;
                self.island.lyrics.translated.clear();
                self.save();
                if self.island.cfg.translate {
                    self.request_translation();
                }
            }
            WinAction::CopyMcp => {
                util::set_clipboard_text(self.settings, &crate::agent::mcp_config(&util::exe_path().display().to_string()));
                self.flash(l(en, "MCP config copied", "Konfigurasi MCP disalin"));
            }
            WinAction::PickCodex => d = Some(Deferred::PickCodex),
            WinAction::Import => d = Some(Deferred::Import),
            WinAction::Export => d = Some(Deferred::Export),
            WinAction::OpenRepo => util::shell_open(&format!("https://github.com/{REPO}")),
            WinAction::OpenData => util::shell_open(&self.dir.display().to_string()),
            WinAction::CheckUpdate => {
                self.check_update(true);
                self.flash(l(en, "Checking…", "Mengecek…"));
            }
            WinAction::ShowIsland => {
                self.show(true);
                self.island.expanded = true;
                self.activate();
            }
            WinAction::ReplayTour => {
                self.island.tour = Some(0);
                self.show(true);
            }
            WinAction::TransferToggle => {
                let on = self.server.is_none();
                self.set_transfer(on);
            }
            WinAction::CityMode(world) => self.win.world_mode = world,
            WinAction::City(k) => {
                if self.win.world_mode {
                    let list = &mut self.island.cfg.world_clocks;
                    if let Some(i) = list.iter().position(|x| x == k) {
                        list.remove(i);
                    } else if list.len() < 3 {
                        list.push(k.to_string());
                    } else {
                        self.flash(l(en, "Up to 3 cities; tap one to remove it", "Maksimal 3 kota; ketuk salah satu untuk menghapus"));
                    }
                    self.save();
                    self.refresh_day();
                } else {
                    self.island.cfg.city = k.to_string();
                    self.island.day.weather = None;
                    self.save();
                    self.refresh_day();
                    self.fetch_weather();
                }
            }
            WinAction::Water(m) => {
                self.island.cfg.water_minutes = m;
                self.water_at = clock();
                self.save();
            }
            WinAction::Eye(m) => {
                self.island.cfg.eye_minutes = m;
                self.eye_at = clock();
                self.save();
            }
            WinAction::AgentConnect(k) => d = Some(Deferred::AgentConnect(k)),
            WinAction::AgentDisconnect(k) => {
                let msg = match self.agent_disconnect(k) {
                    Ok(()) => format!("{} {}", k.name(), l(en, "disconnected", "dilepas")),
                    Err(e) => e,
                };
                self.refresh_agents();
                self.flash(&msg);
            }
            WinAction::InstallUpdate => match self.update_asset.clone() {
                Some(url) => {
                    self.flash(l(en, "Downloading the update…", "Mengunduh update…"));
                    self.spawn(move || Job::Installed(install_update(&url)));
                }
                None => {
                    if let Some((_, page)) = &self.island.update {
                        util::shell_open(page);
                    }
                }
            },
            WinAction::TodoDaily => self.win.input_daily = !self.win.input_daily,
            WinAction::TodoAdd => self.add_typed_todo(),
            WinAction::TodoToggle(id) => {
                self.day.toggle(id);
                self.day_changed();
            }
            WinAction::TodoDelete(id) => {
                self.day.remove(id);
                self.day_changed();
            }
        }
        self.win.voice_ready = self.voice.ready(&self.island.cfg.voice_model);
        d
    }

    fn add_typed_todo(&mut self) {
        let (at, title) = crate::day::split_time(&self.win.input);
        if title.is_empty() {
            return;
        }
        let en = self.island.en();
        if self.day.add(&title, self.win.input_daily, at).is_some() {
            self.win.input.clear();
            self.day_changed();
        } else {
            self.flash(l(en, "The list is full", "Daftar sudah penuh"));
        }
    }

    fn flash(&mut self, note: &str) {
        self.win.note = note.to_string();
        unsafe {
            SetTimer(self.settings, 9, 1800, None);
        }
    }
}

/// Downloads a release exe next to the running one and swaps them. Windows
/// lets a running exe be renamed, so the old file is moved aside and removed
/// on the next start.
/// Runs the Update button's download and swap once (for the build's test).
pub fn update_test(url: &str) -> Result<(), String> {
    if !url.starts_with(&format!("https://github.com/{REPO}/releases/download/")) || !url.ends_with("/wisp.exe") {
        return Err("Not a Wisp release download".into());
    }
    let exe = install_update(url)?;
    println!("updated {}", exe.display());
    Ok(())
}

fn install_update(url: &str) -> Result<PathBuf, String> {
    let exe = util::exe_path();
    let dir = exe.parent().ok_or("No folder for wisp.exe")?.to_path_buf();
    let new = dir.join("wisp.new.exe");
    crate::net::download_to(url, &new, &|_| {}).map_err(|e| format!("Download failed: {e}"))?;
    let head = std::fs::read(&new).map_err(|e| e.to_string())?;
    if head.len() < 200_000 || !head.starts_with(b"MZ") {
        let _ = std::fs::remove_file(&new);
        return Err("The downloaded file is not a Windows program".into());
    }
    let old = dir.join("wisp.old.exe");
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old).map_err(|e| format!("Could not replace wisp.exe: {e}"))?;
    if let Err(e) = std::fs::rename(&new, &exe) {
        let _ = std::fs::rename(&old, &exe);
        return Err(format!("Could not replace wisp.exe: {e}"));
    }
    Ok(exe)
}

/// Runs an agent's own command line tool without a console window.
fn run_hidden(tool: &str, args: &[String]) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let mut line = String::from(tool);
    for a in args {
        if a.contains(' ') || a.is_empty() {
            line.push_str(&format!(" \"{a}\""));
        } else {
            line.push(' ');
            line.push_str(a);
        }
    }
    let out = std::process::Command::new("cmd.exe")
        .args(["/d", "/c"])
        .raw_arg(&line)
        .creation_flags(0x0800_0000)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        let msg = String::from_utf8_lossy(&out.stderr).lines().chain(String::from_utf8_lossy(&out.stdout).lines()).next().unwrap_or("").to_string();
        Err(if msg.is_empty() { format!("{tool} exited with {}", out.status) } else { msg })
    }
}

/// True when version `a` is newer than `b` (numeric dotted compare).
fn newer(a: &str, b: &str) -> bool {
    let p = |s: &str| s.split(['.', '-']).take(3).map(|x| x.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    p(a) > p(b)
}

fn run_deferred(d: Deferred) {
    let (hwnd, en) = with_app(|a| (if a.settings.is_null() { a.hwnd } else { a.settings }, a.island.en())).unwrap_or((std::ptr::null_mut(), false));
    match d {
        Deferred::TrayMenu => {
            let (expanded, transfer) = with_app(|a| (a.visible, a.server.is_some())).unwrap_or((true, false));
            let items = [
                (1u32, l(en, "Show island", "Tampilkan island"), expanded),
                (2, l(en, "Settings…", "Pengaturan…"), false),
                (3, l(en, "Phone transfer", "Transfer HP"), transfer),
                (0, "", false),
                (4, l(en, "Quit Wisp", "Keluar"), false),
            ];
            let id = shell::popup(with_app(|a| a.hwnd).unwrap_or(hwnd), &items);
            match id {
                1 => {
                    with_app(|a| {
                        let v = !a.visible;
                        a.show(v);
                    });
                }
                2 => open_settings_window(),
                3 => {
                    with_app(|a| {
                        let on = a.server.is_none();
                        a.set_transfer(on);
                    });
                }
                4 => unsafe { PostQuitMessage(0) },
                _ => {}
            }
        }
        Deferred::AgentConnect(k) => {
            let (h, what) = (crate::agents::Home::from_env(), k.name());
            let desc = h.as_ref().map(|h| crate::agents::describe(k, h)).unwrap_or_default();
            let text = if en {
                format!("Connect {what} to Wisp?\n\n{desc}\n\nYou can undo this any time with Disconnect. Wisp never reads sign-in files.")
            } else {
                format!("Sambungkan {what} ke Wisp?\n\n{desc}\n\nBisa dibatalkan kapan saja dengan Lepas. Wisp tidak pernah membaca file login.")
            };
            let (t, title) = (wide(&text), wide("Wisp"));
            let yes = unsafe { MessageBoxW(hwnd, t.as_ptr(), title.as_ptr(), MB_YESNO | MB_ICONQUESTION) } == IDYES;
            if yes {
                with_app(|a| {
                    let en = a.island.en();
                    let r = a.agent_connect(k);
                    a.refresh_agents();
                    match r {
                        Ok(note) if note.is_empty() => a.flash(&format!("{what} {}", l(en, "connected", "tersambung"))),
                        Ok(note) => {
                            a.flash(&format!("{what} {}", l(en, "connected", "tersambung")));
                            a.win.note = format!("{what} {}. {}", l(en, "connected", "tersambung"), note.lines().next().unwrap_or(""));
                        }
                        Err(e) => a.flash(&e),
                    }
                });
            }
        }
        Deferred::PickShelfFile => {
            if let Some(p) = shell::open_file(hwnd, l(en, "Choose a file for your phone", "Pilih file untuk HP"), &[("All files", "*.*")]) {
                with_app(|a| {
                    a.shelf.lock().unwrap().add_file(&p, false);
                    a.sync_shelf();
                });
            }
        }
        Deferred::PickCodex => {
            if let Some(p) = shell::open_file(hwnd, l(en, "Choose codex.exe", "Pilih codex.exe"), &[("codex.exe", "codex.exe"), ("Programs", "*.exe")]) {
                with_app(|a| {
                    let _ = std::fs::write(a.dir.join("codex-path.txt"), p.display().to_string());
                    a.sync_codex(p);
                });
            }
        }
        Deferred::Import => {
            if let Some(p) = shell::open_file(hwnd, l(en, "Import settings", "Impor pengaturan"), &[("Wisp settings", "*.json")]) {
                with_app(|a| match Settings::import(&p) {
                    Ok(s) => {
                        a.island.cfg = s;
                        a.save();
                        a.apply_hotkeys();
                        a.flash(l(a.island.en(), "Settings imported", "Pengaturan diimpor"));
                    }
                    Err(e) => a.flash(&e),
                });
            }
        }
        Deferred::Export => {
            if let Some(p) = shell::save_file(hwnd, l(en, "Export settings", "Ekspor pengaturan"), "wisp-settings.json", &[("Wisp settings", "*.json")]) {
                with_app(|a| {
                    let ok = a.island.cfg.save_to(&p).is_ok();
                    a.flash(if ok { l(a.island.en(), "Settings exported", "Pengaturan diekspor") } else { "Error" });
                });
            }
        }
    }
    with_app(|a| a.refresh_window());
}

fn open_settings_window() {
    let existing = with_app(|a| a.settings).unwrap_or(std::ptr::null_mut());
    unsafe {
        if !existing.is_null() {
            ShowWindow(existing, SW_SHOWNORMAL);
            SetForegroundWindow(existing);
            InvalidateRect(existing, std::ptr::null(), 0);
            return;
        }
        let (mon, work) = with_app(|a| a.monitor()).unwrap_or_default();
        let s = surface::dpi_for_rect(&mon);
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let mut r = RECT { left: 0, top: 0, right: (sw::W * s) as i32, bottom: (sw::H * s) as i32 };
        AdjustWindowRectExForDpi(&mut r, style, 0, 0, (s * 96.0) as u32);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let x = work.left + ((work.right - work.left) - w) / 2;
        let y = work.top + ((work.bottom - work.top) - h) / 2;
        let c = wide(CLASS_SETTINGS);
        let t = wide("Wisp");
        let hwnd = CreateWindowExW(0, c.as_ptr(), t.as_ptr(), style, x, y, w, h, std::ptr::null_mut(), std::ptr::null_mut(), GetModuleHandleW(std::ptr::null()), std::ptr::null());
        with_app(|a| {
            a.settings = hwnd;
            a.win_scale = s;
            a.win.voice_ready = a.voice.ready(&a.island.cfg.voice_model);
        });
        ShowWindow(hwnd, SW_SHOWNORMAL);
    }
}

fn lp_xy(l: LPARAM) -> (i32, i32) {
    ((l & 0xFFFF) as i16 as i32, ((l >> 16) & 0xFFFF) as i16 as i32)
}

unsafe extern "system" fn island_proc(hwnd: HWND, msg: u32, w: WPARAM, lp: LPARAM) -> LRESULT {
    let mut deferred = None;
    let handled = match msg {
        WM_MOUSEMOVE => with_app(|a| {
            if !a.tracking {
                let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                unsafe { TrackMouseEvent(&mut t) };
                a.tracking = true;
            }
            let (x, y) = lp_xy(lp);
            a.island.hover = Some((x as f32 / a.scale, y as f32 / a.scale));
            a.dirty = true;
        }),
        WM_MOUSELEAVE => with_app(|a| {
            a.tracking = false;
            a.island.hover = None;
            a.dirty = true;
        }),
        WM_LBUTTONUP => with_app(|a| {
            let (x, y) = lp_xy(lp);
            deferred = a.click(x as f32 / a.scale, y as f32 / a.scale);
            a.dirty = true;
        }),
        WM_LBUTTONDBLCLK => with_app(|a| {
            if !a.island.expanded {
                a.manual_peek = !a.manual_peek;
                a.island.peek = a.manual_peek;
                a.dirty = true;
            }
        }),
        WM_RBUTTONUP => {
            deferred = Some(Deferred::TrayMenu);
            Some(())
        }
        WM_MOUSEACTIVATE => {
            let expanded = with_app(|a| a.island.expanded).unwrap_or(false);
            return if expanded { MA_ACTIVATE as LRESULT } else { MA_NOACTIVATE as LRESULT };
        }
        WM_ACTIVATE => with_app(|a| {
            if (w & 0xFFFF) as u32 == WA_INACTIVE && a.island.expanded {
                a.island.expanded = false;
                a.dirty = true;
            }
        }),
        WM_TIMER if w == TIMER_SELFTEST => {
            match with_app(|a| a.selftest_tick()).unwrap_or(0) {
                1 => open_settings_window(),
                2 => {
                    let h = with_app(|a| a.settings).unwrap_or(std::ptr::null_mut());
                    if !h.is_null() {
                        unsafe { DestroyWindow(h) };
                    }
                }
                3 => unsafe { PostQuitMessage(0) },
                _ => {}
            }
            Some(())
        }
        WM_TIMER => with_app(|a| {
            // The 2 second check redraws only when something changed; the
            // scheduled tick always does.
            let redraw = if w == TIMER_SLOW { a.slow_tick() } else { true };
            if redraw && a.visible {
                a.update_clock();
                a.dirty = true;
            }
        }),
        WM_HOTKEY => with_app(|a| {
            if w as i32 == HOTKEY_VOICE {
                let (m, lang) = (a.island.cfg.voice_model.clone(), a.island.cfg.voice_language.clone());
                a.voice.toggle(&m, &lang, clock());
            } else if w as i32 == HOTKEY_TOGGLE {
                let v = !a.visible;
                a.show(v);
            }
        }),
        APP_MEDIA => with_app(|a| {
            a.on_media();
            a.dirty = true;
        }),
        APP_VOLUME => with_app(|a| {
            if let Some(v) = a.audio.take_volume() {
                a.island.show_hud(Hud::Volume { pct: v.pct, muted: v.muted });
                if a.island.cfg.hide_windows_osd && a.island.cfg.hud {
                    hide_native_osd();
                }
                a.dirty = true;
            }
        }),
        APP_DEVICES => with_app(|a| {
            if w == 1 {
                a.audio.bind_default();
                if let Some((name, kind)) = a.audio.default_output() {
                    a.island.show_hud(Hud::Device { name, kind, battery: None });
                }
            }
            a.refresh_outputs();
            a.dirty = true;
        }),
        APP_INBOX => with_app(|a| {
            a.on_inbox();
            a.dirty = true;
        }),
        APP_TOGGLE => with_app(|a| {
            let v = !a.visible;
            a.show(v);
            if v {
                a.dirty = true;
            }
        }),
        APP_QUIT => {
            unsafe { PostQuitMessage(0) };
            Some(())
        }
        APP_SETTINGS => {
            open_settings_window();
            Some(())
        }
        APP_TRAY => {
            let event = (lp & 0xFFFF) as u32;
            if event == WM_RBUTTONUP || event == WM_CONTEXTMENU {
                deferred = Some(Deferred::TrayMenu);
            } else if event == WM_LBUTTONUP {
                with_app(|a| {
                    a.show(true);
                    a.island.expanded = !a.island.expanded;
                    if a.island.expanded {
                        a.activate();
                    }
                    a.dirty = true;
                });
            }
            Some(())
        }
        APP_DOWNLOADS => with_app(|a| {
            a.island.downloads = a.downloads.lock().map(|d| d.clone()).unwrap_or_default();
            a.dirty = true;
        }),
        APP_PRIVACY => with_app(|a| {
            a.island.privacy = a.privacy.lock().map(|p| *p).unwrap_or_default();
            a.dirty = true;
        }),
        APP_VOICE => with_app(|a| {
            let st = a.voice.state.lock().map(|s| s.clone()).unwrap_or_default();
            let en = a.island.en();
            match &st {
                Voice::Done(t) => {
                    a.island.voice = Voice::Idle;
                    a.island.push_toast(ToastKind::Done, l(en, "Typed", "Diketik"), t);
                }
                Voice::Failed(e) => {
                    a.island.voice = Voice::Idle;
                    a.island.push_toast(ToastKind::Warn, l(en, "Voice typing", "Ketik suara"), e);
                }
                Voice::Listening { since, .. } => {
                    a.island.voice = Voice::Listening { level: a.voice.level(), since: *since };
                }
                other => a.island.voice = other.clone(),
            }
            a.dirty = true;
        }),
        APP_JOBS => with_app(|a| {
            a.on_jobs();
            a.dirty = true;
        }),
        APP_TRANSFER => with_app(|a| {
            a.sync_shelf();
            a.island.transfer.phones = a.island.transfer.phones.max(1);
            a.on_jobs();
            a.dirty = true;
        }),
        WM_POWERBROADCAST => with_app(|a| {
            if w as u32 == PBT_APMPOWERSTATUSCHANGE {
                let before = a.island.stats.battery;
                let now = system::battery();
                a.island.stats.battery = now;
                if let (Some((p, c)), Some((_, was))) = (now, before) {
                    if c != was {
                        a.island.show_hud(Hud::Battery { pct: p, charging: c });
                        a.dirty = true;
                    }
                }
            } else if w as u32 == PBT_POWERSETTINGCHANGE {
                let data = unsafe { &*(lp as *const POWERBROADCAST_SETTING) };
                if data.DataLength >= 4 {
                    let pct = unsafe { *(data.Data.as_ptr() as *const u32) }.min(100) as u8;
                    if a.brightness_seen {
                        a.island.show_hud(Hud::Brightness { pct });
                        a.dirty = true;
                    }
                    a.brightness_seen = true;
                }
            }
        }),
        WM_DISPLAYCHANGE | WM_DPICHANGED => with_app(|a| {
            a.island.monitors = surface::monitor_rects().len();
            a.update_monitor();
            a.dirty = true;
        }),
        WM_NCHITTEST => {
            // Clicks on the shadow fall through to whatever is underneath.
            let (sx, sy) = lp_xy(lp);
            let inside = with_app(|a| {
                let (x, y) = ((sx - a.frame_pos.0) as f32 / a.scale, (sy - a.frame_pos.1) as f32 / a.scale);
                let b = a.body;
                x >= b.x - 2.0 && x <= b.x + b.w + 2.0 && y >= b.y - 2.0 && y <= b.y + b.h + 2.0
            })
            .unwrap_or(true);
            return if inside { HTCLIENT as LRESULT } else { HTTRANSPARENT as LRESULT };
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            Some(())
        }
        _ => None,
    };
    if let Some(d) = deferred {
        run_deferred(d);
        return 0;
    }
    if handled.is_some() {
        return 0;
    }
    unsafe { DefWindowProcW(hwnd, msg, w, lp) }
}


/// Windows 10 draws its own volume flyout; hide it while Wisp shows the HUD.
fn hide_native_osd() {
    let class = wide("NativeHWNDHost");
    unsafe {
        let h = FindWindowW(class.as_ptr(), std::ptr::null());
        if !h.is_null() {
            ShowWindow(h, SW_HIDE);
        }
    }
}

unsafe extern "system" fn settings_proc(hwnd: HWND, msg: u32, w: WPARAM, lp: LPARAM) -> LRESULT {
    let mut deferred = None;
    match msg {
        WM_PAINT => {
            unsafe {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let dc = BeginPaint(hwnd, &mut ps);
                with_app(|a| {
                    let (pm, hits) = sw::render(&a.island.cfg, &a.win, &mut a.text, a.win_scale);
                    a.win_hits = hits;
                    surface::blit(dc, pm);
                });
                EndPaint(hwnd, &ps);
            }
            return 0;
        }
        WM_ERASEBKGND => return 1,
        WM_MOUSEMOVE => {
            with_app(|a| {
                let (x, y) = lp_xy(lp);
                let p = (x as f32 / a.win_scale, y as f32 / a.win_scale);
                let before = a.win_hits.iter().position(|(h, _)| a.win.hover.is_some_and(|q| q.0 >= h.x && q.0 <= h.x + h.w && q.1 >= h.y && q.1 <= h.y + h.h));
                let after = a.win_hits.iter().position(|(h, _)| p.0 >= h.x && p.0 <= h.x + h.w && p.1 >= h.y && p.1 <= h.y + h.h);
                a.win.hover = Some(p);
                if before != after {
                    unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
                }
                let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                unsafe { TrackMouseEvent(&mut t) };
            });
            return 0;
        }
        WM_MOUSELEAVE => {
            with_app(|a| a.win.hover = None);
            unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
            return 0;
        }
        WM_LBUTTONUP => {
            with_app(|a| {
                let (x, y) = lp_xy(lp);
                let p = (x as f32 / a.win_scale, y as f32 / a.win_scale);
                let act = a.win_hits.iter().rev().find(|(h, _)| p.0 >= h.x && p.0 <= h.x + h.w && p.1 >= h.y && p.1 <= h.y + h.h).map(|(_, a)| a.clone());
                if let Some(act) = act {
                    deferred = a.win_action(act);
                    a.dirty = true;
                }
            });
            unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
        }
        WM_CHAR => {
            let typed = with_app(|a| {
                if a.win.page != sw::Page::Todo {
                    return false;
                }
                match w as u32 {
                    8 => {
                        a.win.input.pop();
                    }
                    13 => a.add_typed_todo(),
                    27 => a.win.input.clear(),
                    c if c >= 32 => {
                        if let Some(ch) = char::from_u32(c) {
                            if a.win.input.chars().count() < 120 {
                                a.win.input.push(ch);
                            }
                        }
                    }
                    _ => {}
                }
                true
            })
            .unwrap_or(false);
            if typed {
                unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
                return 0;
            }
        }
        WM_TIMER if w == 9 => {
            with_app(|a| a.win.note.clear());
            unsafe {
                KillTimer(hwnd, 9);
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            return 0;
        }
        WM_DPICHANGED => {
            let s = ((w >> 16) & 0xFFFF) as f32 / 96.0;
            with_app(|a| a.win_scale = s);
            let r = unsafe { &*(lp as *const RECT) };
            unsafe {
                SetWindowPos(hwnd, std::ptr::null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            return 0;
        }
        WM_DESTROY => {
            with_app(|a| {
                a.settings = std::ptr::null_mut();
                a.win_hits.clear();
            });
            return 0;
        }
        _ => {}
    }
    if let Some(d) = deferred {
        run_deferred(d);
        return 0;
    }
    unsafe { DefWindowProcW(hwnd, msg, w, lp) }
}
