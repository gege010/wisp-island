//! The Windows host: windows, message loop, and the glue between the island
//! model and the system services.

mod audio;
mod clipboard;
mod dragdrop;
mod hotspot;
mod locate;
mod media;
mod notify;
mod setup;
mod selftest;
mod shell;
mod sound;
mod surface;
mod system;
pub(crate) mod util;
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
/// Another start of Wisp: the island must be seen, never hidden.
const APP_SHOW: u32 = WM_APP + 60;
const APP_SETTINGS: u32 = WM_APP + 6;
const APP_TRAY: u32 = WM_APP + 7;
const APP_DOWNLOADS: u32 = WM_APP + 8;
const APP_PRIVACY: u32 = WM_APP + 9;
const APP_VOICE: u32 = WM_APP + 10;
const APP_JOBS: u32 = WM_APP + 11;
const APP_TRANSFER: u32 = WM_APP + 12;
const APP_QUIT: u32 = WM_APP + 13;
const APP_AGENTS: u32 = WM_APP + 14;
const APP_BANNERS: u32 = WM_APP + 15;
const WM_MOUSELEAVE: u32 = 0x02A3;
/// Power settings Windows reports to the window.
const GUID_BRIGHTNESS: windows_sys::core::GUID = windows_sys::core::GUID::from_u128(0x8ffee2c6_2d01_46be_adb9_398addc5b4ff);
const GUID_DISPLAY_STATE: windows_sys::core::GUID = windows_sys::core::GUID::from_u128(0x6fe69556_704a_47a0_8f24_c28d936fda47);
const TIMER_TICK: usize = 1;
const TIMER_SLOW: usize = 2;
const TIMER_SELFTEST: usize = 3;
/// Reads the clipboard a moment after it changed, when the app is done with it.
const TIMER_CLIP: usize = 4;
/// Searches the typed city once the person stops typing.
const TIMER_CITY: usize = 5;
/// Small motions (music dots, spinners) run at this many frames a second.
const AMBIENT_FPS: f64 = 30.0;
/// An agent that worked at least this long gets a banner when it is done.
const AGENT_DONE_AFTER: u64 = 15;
const HOTKEY_VOICE: i32 = 1;
const HOTKEY_TOGGLE: i32 = 2;
/// Escape, taken only while voice typing listens.
const HOTKEY_CANCEL: i32 = 3;
const HOTKEY_CLIP: i32 = 4;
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
    Show,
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

/// WISP_INSTANCE runs a second, separate island (own mutex and window class),
/// so a build can be tested next to the installed one.
fn instance_suffix() -> String {
    std::env::var("WISP_INSTANCE").map(|s| format!(".{s}")).unwrap_or_default()
}

fn taskbar_made() -> u32 {
    static ID: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *ID.get_or_init(|| unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) })
}

fn island_class() -> Vec<u16> {
    wide(&format!("{CLASS_ISLAND}{}", instance_suffix()))
}

pub(super) fn running_window() -> HWND {
    let c = island_class();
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
    post(h, match s { Signal::Toggle => APP_TOGGLE, Signal::Show => APP_SHOW, Signal::Settings => APP_SETTINGS, Signal::Quit => APP_QUIT }, 0, 0);
    true
}

enum Job {
    Lyrics { key: String, cands: Vec<crate::lyrics::Candidate> },
    Translation { key: String, lines: Vec<String> },
    Ping(Option<u32>),
    /// A quota read finished: source, result.
    Quota(usize, Result<(), String>),
    /// Online cover search: song, picture (width, height, RGBA).
    Cover(String, Option<(u32, u32, Vec<u8>)>),
    Agents(Vec<crate::agents::Agent>, Option<PathBuf>, Option<PathBuf>),
    /// Connecting or disconnecting an agent finished.
    AgentChanged { kind: crate::agents::Kind, on: bool, result: Result<String, String> },
    /// The newest release if it is newer than this one, or no answer.
    Update(Result<Option<(String, String, Option<String>)>, String>),
    Hotspot(Result<hotspot::Hotspot, String>),
    /// A phone opened the transfer page.
    Phone,
    /// Something arrived from the phone: a file or a note.
    Received(bool, String),
    Installed(Result<PathBuf, String>),
    /// A copied picture was saved: where, its preview, the app it came from.
    Clip(Option<(crate::clip::What, (u32, u32, Vec<u8>))>, String),
    /// The previous app did not take what was picked from the history.
    NotPasted,
    Weather(String, Option<crate::day::Weather>),
    /// The city search answered: what was typed, what was found.
    Places(String, sw::Found),
    /// Where this PC is, or what is in the way.
    Located(Result<crate::day::Place, locate::Fault>),
}

/// Something that must run after the app borrow is released, because it
/// starts a nested message loop (menus and file dialogs).
enum Deferred {
    AgentConnect(crate::agents::Kind),
    TrayMenu,
    PickShelfFile,
    DragOut(dragdrop::Dropped),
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
    /// Sessions that were already waiting at the last look.
    sessions_waiting: Vec<String>,
    /// The windows of the sessions in `island.done`.
    done_windows: Vec<(String, usize)>,
    manual_peek: bool,
    /// The window in front at the last slow check.
    seen_front: usize,
    /// The person was told once how to bring a hidden island back.
    told_hidden: bool,
    media: media::Media,
    audio: audio::Audio,
    voice: voice::Voice,
    /// The running voice typing is a try from the settings window.
    voice_try: bool,
    /// The person hid the island; only they bring it back.
    away: bool,
    /// Every open agent session, also of agents that are turned off.
    sessions: Vec<crate::live::Session>,
    /// The last window that was in front and is not Wisp's own.
    last_front: usize,
    cpu: system::CpuMeter,
    lyric_store: crate::lyrics::Store,
    shelf: Arc<Mutex<Shelf>>,
    server: Option<Server>,
    hotspot: Option<hotspot::Hotspot>,
    downloads: Arc<Mutex<watch::Feed>>,
    privacy: Arc<Mutex<(bool, bool)>>,
    jobs: Arc<Mutex<Vec<Job>>>,
    track_key: String,
    was_low: [bool; 3],
    dimmer: Dimmer,
    sound: sound::Player,
    /// The charger is connected, as last shown.
    plugged: Option<bool>,
    /// The song and length lyrics were last looked up for.
    lyrics_asked: (String, f64),
    last_stats: f64,
    selftest: Option<selftest::SelfTest>,
    morph_box: (f32, f32),
    /// When the last quota read started, per source.
    synced: [f64; 2],
    started: f64,
    /// What the agent watcher saw last.
    live: Arc<Mutex<Option<crate::live::Report>>>,
    /// Working sessions and when they started (Unix seconds).
    working: Vec<(String, u64)>,
    /// The hit area under the mouse, to redraw only when it changes.
    hot: Option<usize>,
    /// What the mouse button went down on; a click counts only if it also
    /// goes up there.
    down: Option<Action>,
    win_down: Option<WinAction>,
    /// Something large was closed; give its memory back at the next quiet moment.
    trim: bool,
    day: crate::day::DayStore,
    water_at: f64,
    eye_at: f64,
    weather_at: f64,
    weather_missed: u32,
    weather_seen: Vec<(String, crate::day::Weather, f64)>,
    update_asset: Option<String>,
    /// Tries left to read a clipboard that another program still holds.
    clip_tries: u8,
    banners: Arc<Mutex<notify::Out>>,
    listener: Option<notify::Listener>,
    /// Where the mouse button went down, until a drag begins.
    down_at: Option<(f32, f32)>,
    /// The volume slider is held.
    turning: bool,
    net: Option<(u64, u64, f64)>,
    /// When something went wrong lately; see `App::recover`.
    faults: Vec<f64>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Runs something on the app. A panic inside ends that one event, not Wisp:
/// the island closes, forgets what it was doing and goes on.
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| {
        a.try_borrow_mut().ok().and_then(|mut g| {
            g.as_mut().and_then(|app| {
                // Events must see the real time even if nothing was drawn for a
                // while; otherwise a new banner would already be over.
                app.island.now = clock();
                match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(app))) {
                    Ok(r) => Some(r),
                    Err(_) => {
                        app.recover();
                        None
                    }
                }
            })
        })
    })
}

/// Tells the island that files are held over it (or no longer are).
fn on_drag(n: Option<usize>) {
    with_app(|a| {
        a.island.dropping = n;
        a.dirty = true;
    });
}

fn dragging() -> bool {
    with_app(|a| a.island.dropping.is_some()).unwrap_or(false)
}

fn on_drop(d: dragdrop::Dropped) {
    with_app(|a| {
        let en = a.island.en();
        let mut shelf = a.shelf.lock().unwrap_or_else(|e| e.into_inner());
        let (n, name) = match d {
            // The first one ends up on top, as it was selected.
            dragdrop::Dropped::Files(f) => {
                let names: Vec<String> = f.iter().rev().filter_map(|p| shelf.add_file(p, false)).map(|i| i.name).collect();
                (names.len(), names.last().cloned().unwrap_or_default())
            }
            dragdrop::Dropped::Text(t) => (1, shelf.add_note(&t, false).name),
        };
        drop(shelf);
        a.sync_shelf();
        match n {
            0 => a.island.answer(ToastKind::Warn, l(en, "Not put on the shelf", "Tidak masuk rak"), l(en, "The shelf takes files, not folders", "Rak menerima file, bukan folder")),
            1 => a.island.answer(ToastKind::File, l(en, "On the shelf", "Masuk ke rak"), &name),
            _ => a.island.answer(ToastKind::File, l(en, "On the shelf", "Masuk ke rak"), &format!("{name} +{}", n - 1)),
        }
        if let Some(t) = a.island.toast.as_mut().filter(|t| t.kind == ToastKind::File) {
            t.go = Some(Tab::Transfer);
        }
        a.dirty = true;
    });
}

/// If Windows itself ends Wisp because of a fault in a driver or system part,
/// it starts it again.
fn restart_after_fault() {
    use windows_sys::Win32::System::Recovery::{RESTART_NO_PATCH, RESTART_NO_REBOOT, RegisterApplicationRestart};
    unsafe { RegisterApplicationRestart(wide("--background").as_ptr(), RESTART_NO_PATCH | RESTART_NO_REBOOT) };
}

pub fn run_app(dir: PathBuf, open_settings: bool, relaunch: bool) -> Result<(), String> {
    if relaunch {
        std::thread::sleep(std::time::Duration::from_millis(800));
    }
    trace("run_app");
    let Some(_instance) = shell::Instance::claim() else {
        trace("another instance is running");
        signal_running(if open_settings { Signal::Settings } else { Signal::Show });
        return Ok(());
    };
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
    }
    trace("dpi and com ready");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    if let Some(d) = util::exe_path().parent() {
        setup::clean_old(d);
    }
    setup::refresh_entry();
    let mut cfg = Settings::load(&dir);
    cfg.autostart = shell::autostart_enabled();
    let hinst = unsafe { GetModuleHandleW(std::ptr::null()) };
    if instance_suffix().is_empty() {
        restart_after_fault();
    }
    register_class(&island_class(), Some(island_proc), true);
    register_class(&wide(CLASS_SETTINGS), Some(settings_proc), false);
    let cname = island_class();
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
    let downloads = Arc::new(Mutex::new(watch::Feed::default()));
    let privacy = Arc::new(Mutex::new((false, false)));
    watch::watch_downloads(h, APP_DOWNLOADS, downloads.clone());
    watch::watch_privacy(h, APP_PRIVACY, privacy.clone());
    let live = Arc::new(Mutex::new(None));
    watch_agents(h, live.clone());
    let mut island = Island::new(cfg);
    island.pulse = crate::pulse::load_all(&dir);
    for i in 0..3 {
        if !island.cfg.follows(i) {
            island.pulse[i] = Default::default();
        }
    }
    island.choose_source();
    island.monitors = surface::monitor_rects().len();
    island.autostart = island.cfg.autostart;
    island.clips = clipboard::load(&dir);
    let app = App {
        lyric_store: crate::lyrics::Store::new(&dir),
        voice: voice::Voice::new(&dir, h, APP_VOICE),
        voice_try: false,
        away: false,
        sessions: Vec::new(),
        last_front: 0,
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
        sessions_waiting: Vec::new(),
        done_windows: Vec::new(),
        manual_peek: false,
        seen_front: 0,
        told_hidden: false,
        cpu: system::CpuMeter::default(),
        shelf,
        server: None,
        hotspot: None,
        downloads,
        privacy,
        jobs: Arc::new(Mutex::new(Vec::new())),
        track_key: String::new(),
        was_low: [false; 3],
        dimmer: Default::default(),
        sound: Default::default(),
        plugged: system::battery().map(|b| b.1),
        lyrics_asked: Default::default(),
        last_stats: -10.0,
        selftest: selftest::SelfTest::from_env(),
        morph_box: (0.0, 0.0),
        synced: [-10_000.0; 2],
        started: clock(),
        live,
        working: Vec::new(),
        hot: None,
        trim: true,
        down: None,
        win_down: None,
        day: crate::day::DayStore::load(&dir),
        water_at: 0.0,
        eye_at: 0.0,
        weather_at: -10_000.0,
        weather_missed: 0,
        weather_seen: Vec::new(),
        update_asset: None,
        clip_tries: 0,
        banners: Default::default(),
        listener: None,
        down_at: None,
        turning: false,
        net: None,
        faults: Vec::new(),
    };
    trace("services started");
    APP.with(|a| *a.borrow_mut() = Some(app));
    unsafe {
        // Brightness changes arrive as a power setting notification.
        RegisterPowerSettingNotification(hwnd as HANDLE, &GUID_BRIGHTNESS, DEVICE_NOTIFY_WINDOW_HANDLE);
        RegisterPowerSettingNotification(hwnd as HANDLE, &GUID_DISPLAY_STATE, DEVICE_NOTIFY_WINDOW_HANDLE);
        RegisterHotKey(hwnd, HOTKEY_TOGGLE, MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, 0x57 /* W */);
        SetTimer(hwnd, TIMER_SLOW, 2000, None);
        if std::env::var_os("WISP_SELFTEST").is_some() {
            SetTimer(hwnd, TIMER_SELFTEST, 100, None);
        }
    }
    shell::tray_add(hwnd, APP_TRAY, "Wisp");
    dragdrop::register(hwnd as usize);
    with_app(|a| {
        a.island.volume = a.audio.volume();
        a.sync_shelf();
        a.watch_clipboard();
        a.watch_banners();
        a.update_monitor();
        a.apply_hotkeys();
        a.refresh_outputs();
        a.island.mic_muted = a.audio.mic_muted();
        a.island.stats.battery = system::battery();
        a.cpu.sample();
        a.update_clock();
        a.island.alarms = a.day.alarms.clone();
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
    dragdrop::unregister(hwnd as usize);
    with_app(|a| {
        clipboard::tidy(&a.dir, &a.island.clips, true);
        shell::tray_remove(a.hwnd);
        if let Some(s) = a.server.take() {
            s.stop();
        }
    });
    APP.with(|a| *a.borrow_mut() = None);
    Ok(())
}

fn register_class(n: &[u16], proc_: WNDPROC, dblclk: bool) {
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

/// Keeps motion even. Shape changes follow the display: DwmFlush waits for
/// the next refresh (60 to 240 Hz). When it fails or returns at once (no
/// composition, remote sessions), a high resolution timer holds the frame to
/// 60 a second, because a plain sleep rounds up to 16 or 31 ms. The same timer
/// paces the small motions, so music dots move without jitter.
struct Pacer {
    timer: HANDLE,
}

impl Pacer {
    fn new() -> Self {
        use windows_sys::Win32::System::Threading::{CreateWaitableTimerExW, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS};
        let timer = unsafe { CreateWaitableTimerExW(std::ptr::null(), std::ptr::null(), CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS) };
        Pacer { timer }
    }

    fn arm(&self, secs: f64) -> bool {
        use windows_sys::Win32::System::Threading::SetWaitableTimer;
        let due: i64 = -((secs * 1e7) as i64).max(1);
        !self.timer.is_null() && unsafe { SetWaitableTimer(self.timer, &due, 0, None, std::ptr::null(), 0) != 0 }
    }

    /// Waits for the display's next refresh.
    fn wait_refresh(&self, start: f64) {
        let t0 = clock();
        let ok = unsafe { DwmFlush() } >= 0;
        if ok && clock() - t0 > 0.0005 {
            return;
        }
        PACE_FALLBACKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let left = start + 1.0 / 60.0 - clock();
        if left <= 0.0005 {
            return;
        }
        if self.arm(left) {
            unsafe { windows_sys::Win32::System::Threading::WaitForSingleObject(self.timer, 50) };
        } else {
            std::thread::sleep(std::time::Duration::from_secs_f64(left));
        }
    }

    /// Waits until `secs` have passed or a message arrives.
    fn wait_or_input(&self, secs: f64) {
        unsafe {
            if self.arm(secs) {
                MsgWaitForMultipleObjects(1, &self.timer, 0, 100, QS_ALLINPUT);
            } else {
                MsgWaitForMultipleObjects(0, std::ptr::null(), 0, (secs * 1000.0).ceil() as u32, QS_ALLINPUT);
            }
        }
    }
}

fn message_loop() {
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        let pacer = Pacer::new();
        // When the next frame of a small motion is due.
        let mut due = 0.0f64;
        loop {
            // Handle everything that is waiting, then draw at most once.
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    return;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let start = clock();
            let (anim, morph, dirty) = with_app(|a| (a.visible && a.island.animating(), a.visible && a.island.morphing(), a.dirty)).unwrap_or((false, false, false));
            if dirty || morph || anim && start >= due {
                if start >= due {
                    due = (due + 1.0 / AMBIENT_FPS).max(start);
                }
                let moving = with_app(|a| {
                    a.dirty = false;
                    a.frame();
                    a.visible && a.island.morphing()
                });
                if moving == Some(true) {
                    pacer.wait_refresh(start);
                }
            } else if anim {
                pacer.wait_or_input(due - start);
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

/// Follows the coding agents on this PC in the background.
fn watch_agents(hwnd: usize, out: Arc<Mutex<Option<crate::live::Report>>>) {
    let Some(home) = crate::agents::Home::from_env() else { return };
    let _ = std::thread::Builder::new().name("wisp-agents".into()).stack_size(256 * 1024).spawn(move || {
        let mut watcher = crate::live::Watcher::default();
        let mut last = None;
        loop {
            let r = watcher.scan(&home, &system::agent_alive);
            // Nobody at work: look less often.
            let wait = if r.sessions.iter().any(|s| s.busy) { 3 } else if r.sessions.is_empty() { 10 } else { 5 };
            if last.as_ref() != Some(&r) {
                if let Ok(mut o) = out.lock() {
                    *o = Some(r.clone());
                }
                last = Some(r);
                post(hwnd as HWND, APP_AGENTS, 0, 0);
            }
            std::thread::sleep(std::time::Duration::from_secs(wait));
        }
    });
}

impl App {
    /// After a panic: back to a plain closed island. If it keeps happening,
    /// one fresh start.
    fn recover(&mut self) {
        let now = clock();
        let i = &mut self.island;
        let what = format!("  while showing {:?}, tab {:?}, open {}, width {:.0}, page {:?}\n", i.compact(), i.tab, i.expanded, i.shape.w.value, self.win.page);
        if let Ok(mut f) = std::fs::OpenOptions::new().append(true).open(self.dir.join("crash.log")) {
            use std::io::Write;
            let _ = f.write_all(what.as_bytes());
        }
        i.expanded = false;
        i.hover = None;
        i.scrub = None;
        i.focus_at = None;
        i.toast = None;
        i.toasts.clear();
        i.hud = None;
        i.dropping = None;
        i.scroll = 0;
        self.down = None;
        self.turning = false;
        self.hits.clear();
        self.hot = None;
        self.dirty = true;
        self.faults.retain(|t| now - t < 10.0);
        self.faults.push(now);
        if self.faults.len() > 5 {
            shell::tray_remove(self.hwnd);
            // A start that fails at once is not tried again and again.
            if now - self.started > 30.0 {
                let _ = std::process::Command::new(util::exe_path()).args(["--relaunch", "--background"]).spawn();
            }
            std::process::exit(3);
        }
    }

    /// Follows the clipboard if the person wants a history.
    fn watch_clipboard(&mut self) {
        use windows_sys::Win32::System::DataExchange::{AddClipboardFormatListener, RemoveClipboardFormatListener};
        unsafe {
            RemoveClipboardFormatListener(self.hwnd);
            UnregisterHotKey(self.hwnd, HOTKEY_CLIP);
            self.win.clip_key_taken = false;
            if self.island.cfg.clipboard && self.selftest.is_none() {
                AddClipboardFormatListener(self.hwnd);
                self.win.clip_key_taken = RegisterHotKey(self.hwnd, HOTKEY_CLIP, MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, VK_V as u32) == 0;
            }
        }
        if !self.island.cfg.clipboard {
            let gone = self.island.clips.clear();
            forget_files(&gone);
        }
    }

    fn read_clipboard(&mut self) {
        match clipboard::read(self.hwnd) {
            clipboard::Found::Busy if self.clip_tries > 0 => {
                self.clip_tries -= 1;
                unsafe { SetTimer(self.hwnd, TIMER_CLIP, 80, None) };
            }
            clipboard::Found::Busy | clipboard::Found::Nothing => {}
            clipboard::Found::What(w, from) => self.keep_clip(w, from, None),
            clipboard::Found::Picture(raw, from) => {
                let dir = self.dir.clone();
                self.spawn(move || {
                    unsafe {
                        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
                    }
                    Job::Clip(clipboard::keep_picture(&dir, &raw), from)
                });
            }
        }
    }

    fn keep_clip(&mut self, what: crate::clip::What, from: String, thumb: Option<Picture>) {
        if !self.island.cfg.clipboard {
            if let crate::clip::What::Picture { file, .. } = what {
                forget_files(&[file]);
            }
            return;
        }
        let before = self.island.clips.items.first().map(|c| (c.id, c.at));
        let gone = self.island.clips.add(what, from, thumb, crate::pulse::now());
        forget_files(&gone);
        let new = self.island.clips.items.first().map(|c| (c.id, c.at)) != before;
        if new && self.island.cfg.copy_bubble {
            self.island.copied_until = clock() + 1.8;
        }
        self.dirty = true;
    }

    /// Puts something from the history on the clipboard, and into the app the
    /// person came from when they opened it with the shortcut.
    fn use_clip(&mut self, id: u64) {
        let en = self.island.en();
        let Some(c) = self.island.clips.get(id) else { return };
        if !clipboard::write(self.hwnd, &c.what) {
            let gone = matches!(c.what, crate::clip::What::Files(_) | crate::clip::What::Picture { .. });
            let why = if gone { l(en, "The file is no longer there", "File-nya sudah tidak ada") } else { l(en, "Another app is using the clipboard. Try again.", "Clipboard sedang dipakai aplikasi lain. Coba lagi.") };
            self.island.answer(ToastKind::Warn, "Clipboard", why);
            return;
        }
        let line = c.line.clone();
        if self.island.clip_paste && self.last_front != 0 {
            let to = self.last_front;
            self.island.expanded = false;
            self.island.clip_paste = false;
            unsafe { SetForegroundWindow(to as HWND) };
            let (jobs, h) = (self.jobs.clone(), self.hwnd as usize);
            let _ = std::thread::Builder::new().stack_size(256 * 1024).spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(60));
                if !voice::paste_into(to) {
                    if let Ok(mut q) = jobs.lock() {
                        q.push(Job::NotPasted);
                    }
                    post(h as HWND, APP_JOBS, 0, 0);
                }
            });
        } else {
            self.island.answer(ToastKind::Done, l(en, "Copied", "Disalin"), &line);
        }
    }

    /// Follows the banners of other apps if the person asked for them.
    fn watch_banners(&mut self) {
        let on = self.island.cfg.app_banners && self.selftest.is_none();
        if on && self.listener.is_none() {
            self.listener = Some(notify::Listener::start(self.hwnd as usize, APP_BANNERS, self.banners.clone()));
        } else if !on {
            self.listener = None;
        }
    }

    fn on_banners(&mut self) {
        let en = self.island.en();
        let got = self.banners.lock().map(|mut o| std::mem::take(&mut *o)).unwrap_or_default();
        if got.refused {
            self.island.cfg.app_banners = false;
            self.listener = None;
            self.save();
            self.island.answer(ToastKind::Warn, l(en, "Windows banners", "Notifikasi Windows"), l(en, "Allow Wisp under Privacy, Notifications in Windows Settings", "Izinkan Wisp di Setelan Windows, Privasi, Notifikasi"));
            util::shell_open("ms-settings:privacy-notifications");
        }
        for b in got.banners {
            let icon = b.icon.and_then(|(w, h, px)| Picture::from_rgba(w, h, &px)).map(std::sync::Arc::new);
            self.island.app_banner(&b.app, &b.title, &b.body, icon);
        }
        self.dirty = true;
    }

    /// The chosen size counts on top of the screen's own scale.
    fn island_scale(&self) -> f32 {
        surface::dpi_for_rect(&self.mon) * self.island.cfg.size as f32 / 100.0
    }

    fn open_clips(&mut self) {
        if self.island.expanded && self.island.tab == Tab::Clip {
            self.island.expanded = false;
        } else {
            self.bring_back();
            self.activate();
            self.island.open(Tab::Clip);
            self.island.clip_paste = self.last_front != 0;
        }
        self.dirty = true;
    }

    fn turn_volume(&mut self, x: f32) {
        let Some((h, _)) = self.hits.iter().find(|(_, a)| *a == Action::VolumeBar) else { return };
        let to = ((x - h.x) / h.w).clamp(0.0, 1.0);
        self.audio.set_volume(to);
        self.island.volume = Some(((to * 100.0).round() as u8, false));
        self.dirty = true;
    }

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
        let scale = self.island_scale();
        self.dirty |= scale != self.scale;
        self.scale = scale;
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
        let wait = (self.island.next_wake(self.visible) * 1000.0).clamp(16.0, 60_000.0) as u32;
        unsafe {
            SetTimer(self.hwnd, TIMER_TICK, wait, None);
        }
    }

    fn show(&mut self, on: bool) -> bool {
        if on == self.visible {
            return false;
        }
        self.visible = on;
        self.dirty = true;
        unsafe {
            ShowWindow(self.hwnd, if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
        true
    }

    /// Hides the island until it is asked for again, or brings it back.
    fn toggle_island(&mut self) {
        if self.visible && !self.manual_peek { self.hide_away() } else { self.bring_back() }
    }

    fn hide_away(&mut self) {
        self.away = true;
        self.island.expanded = false;
        self.show(false);
        self.note("hidden by the person");
        let en = self.island.en();
        shell::tray_tip(self.hwnd, l(en, "Wisp (hidden, click to show)", "Wisp (disembunyikan, klik untuk menampilkan)"));
        // Said once: a press of the shortcut by accident looks like a fault.
        if !std::mem::replace(&mut self.told_hidden, true) {
            shell::tray_balloon(self.hwnd, l(en, "The island is hidden", "Island disembunyikan"), l(en, "Click this icon or press Alt+Shift+W to bring it back.", "Klik ikon ini atau tekan Alt+Shift+W untuk menampilkannya lagi."));
        }
    }

    /// The whole island where it belongs, whatever happened to it.
    fn bring_back(&mut self) {
        if std::mem::take(&mut self.away) {
            shell::tray_tip(self.hwnd, "Wisp");
        }
        self.manual_peek = false;
        self.island.peek = false;
        self.update_monitor();
        self.show(true);
        self.guard();
        self.raise();
        self.dirty = true;
    }

    /// Puts the island above the other windows without taking the keyboard.
    fn raise(&self) {
        unsafe { SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER) };
    }

    /// Windows, a driver or another program can hide the window, take it out
    /// of the topmost ones, move it or refuse a frame, all without a word.
    /// Returns true when the island must be drawn again.
    fn guard(&mut self) -> bool {
        if !self.visible {
            return false;
        }
        let mut why = Vec::new();
        unsafe {
            if IsWindowVisible(self.hwnd) == 0 || IsIconic(self.hwnd) != 0 {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                why.push("hidden");
            }
            if GetWindowLongW(self.hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST == 0 {
                self.raise();
                why.push("not on top");
            }
            let mut r: RECT = std::mem::zeroed();
            GetWindowRect(self.hwnd, &mut r);
            if (r.left, r.top) != self.frame_pos {
                why.push("moved");
            }
        }
        if self.surface.failed.take() {
            why.push("not drawn");
        }
        if why.is_empty() {
            return false;
        }
        self.note(&format!("repaired: {}", why.join(", ")));
        true
    }

    /// One line in island.log, so a missing island can be explained later.
    fn note(&self, what: &str) {
        use std::io::Write;
        let path = self.dir.join("island.log");
        let fresh = std::fs::metadata(&path).is_ok_and(|m| m.len() > 16 * 1024);
        let t = util::local_time();
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).write(true).append(!fresh).truncate(fresh).open(path) {
            let _ = writeln!(f, "{:04}-{:02}-{:02} {:02}:{:02}:{:02} {what}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
        }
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
        self.island.date_long = crate::day::long_date(d, t.wDay as u32, t.wMonth as u32, en);
    }

    fn frame(&mut self) {
        let now = clock();
        self.island.tick(now);
        self.chime();
        if !self.visible {
            return;
        }
        if let Voice::Listening { since, .. } = self.island.voice {
            self.island.voice = Voice::Listening { level: self.voice.level(), since };
        }
        let mon = self.mon;
        // While the shape moves, draw into one fixed frame that fits every
        // step of the move, so the window is not resized on each frame.
        if self.island.morphing() {
            let (tw, th, _) = self.island.target_size();
            let cur = render::frame_size(&self.island, self.island.shape.w.value, self.island.shape.h.value);
            let tgt = render::frame_size(&self.island, tw, th);
            self.morph_box = (self.morph_box.0.max(cur.0).max(tgt.0), self.morph_box.1.max(cur.1).max(tgt.1));
        } else {
            self.morph_box = (0.0, 0.0);
        }
        let t0 = clock();
        let (w, h) = render::buffer_size(&self.island, self.scale, self.morph_box);
        let Some(pm) = self.surface.frame(w, h) else { return };
        let f = render::draw(&self.island, &mut self.text, self.scale, self.morph_box, pm);
        let t1 = clock();
        let x = mon.left + ((mon.right - mon.left) - w as i32) / 2;
        let y = mon.top;
        self.frame_pos = (x, y);
        self.hits = f.hits;
        self.trim |= self.island.expanded;
        self.body = f.body;
        self.surface.present(self.hwnd, x, y);
        if let Some(st) = &mut self.selftest {
            st.frame((t1 - t0) * 1000.0, (clock() - t1) * 1000.0, t0);
        }
    }

    /// Starts and stops the sounds of the timer and the alarm.
    fn chime(&mut self) {
        let tone = &self.island.cfg.tone;
        self.sound.alarm(self.island.ringing.is_some(), tone);
        if std::mem::take(&mut self.island.chime) {
            self.sound.once(tone);
        }
        self.sound.tidy();
    }

    /// The topmost hit area at a point.
    fn hit_at(&self, p: Option<(f32, f32)>) -> Option<usize> {
        let (x, y) = p?;
        self.hits.iter().rposition(|(h, _)| x >= h.x && x <= h.x + h.w && y >= h.y && y <= h.y + h.h)
    }

    fn apply_hotkeys(&mut self) {
        unsafe {
            UnregisterHotKey(self.hwnd, HOTKEY_VOICE);
            self.win.voice_key_taken = false;
            if self.island.cfg.voice {
                let mods = match self.island.cfg.voice_keys.as_str() {
                    "ctrl-alt" => MOD_CONTROL | MOD_ALT,
                    "ctrl-shift" => MOD_CONTROL | MOD_SHIFT,
                    _ => MOD_ALT | MOD_SHIFT,
                };
                self.win.voice_key_taken = RegisterHotKey(self.hwnd, HOTKEY_VOICE, mods | MOD_NOREPEAT, VK_SPACE as u32) == 0;
            }
        }
    }

    /// Remembers where the person was working before Wisp comes to the front.
    fn note_front(&mut self) {
        let h = voice::front_window();
        if h != 0 {
            self.last_front = h;
        }
    }

    /// The shortcut, the Dictate button and the Try button all end up here:
    /// the first press listens, the second one writes.
    fn voice_press(&mut self, trying: bool) {
        let en = self.island.en();
        match self.island.voice {
            Voice::Listening { .. } => return self.voice.finish(),
            Voice::Idle => {}
            _ => return,
        }
        let model = self.island.cfg.voice_model.clone();
        if !self.voice.ready(&model) {
            self.voice.download(&model, en);
            return self.on_voice();
        }
        self.note_front();
        self.voice_try = trying;
        self.win.voice_said = None;
        if !trying && self.island.expanded {
            // Back to the app, so its cursor is visible while talking.
            self.island.expanded = false;
            if self.last_front != 0 {
                unsafe { SetForegroundWindow(self.last_front as HWND) };
            }
        }
        let cfg = &self.island.cfg;
        let order = voice::Order {
            model,
            language: cfg.voice_language.clone(),
            target: (!trying).then_some(self.last_front),
            auto_stop: cfg.voice_auto_stop,
            en,
        };
        self.voice.start(order, clock());
        unsafe { RegisterHotKey(self.hwnd, HOTKEY_CANCEL, MOD_NOREPEAT, VK_ESCAPE as u32) };
        self.on_voice();
        self.show(true);
    }

    /// Follows the voice thread: what it does now, and how it ended.
    fn on_voice(&mut self) {
        let en = self.island.en();
        let mut now = self.voice.state.lock().map(|s| s.clone()).unwrap_or_default();
        if let Voice::Listening { level, .. } = &mut now {
            *level = self.voice.level();
        } else {
            unsafe { UnregisterHotKey(self.hwnd, HOTKEY_CANCEL) };
        }
        let end = match now {
            Voice::Done { .. } | Voice::Failed(_) | Voice::Ready => {
                if let Ok(mut s) = self.voice.state.lock() {
                    *s = Voice::Idle;
                }
                self.win.voice_ready = self.voice.ready(&self.island.cfg.voice_model);
                Some(std::mem::take(&mut now))
            }
            _ => None,
        };
        if self.island.voice != now {
            self.win.voice = now.clone();
            self.island.voice = now;
            self.refresh_window();
        }
        self.dirty = true;
        let name = l(en, "Voice typing", "Ketik suara");
        match end {
            Some(Voice::Done { text, .. }) if self.voice_try => self.win.voice_said = Some(text),
            Some(Voice::Done { text, typed: true }) => {
                self.island.keep(ToastKind::Voice, l(en, "Typed", "Diketik"), &text);
                self.island.activity_done = Some((l(en, "Typed", "Sudah diketik").into(), clock() + 1.6));
            }
            Some(Voice::Done { text, .. }) => {
                self.island.keep(ToastKind::Voice, l(en, "Dictated", "Didikte"), &text);
                if util::set_clipboard_text(self.hwnd, &text) {
                    self.island.answer(ToastKind::Voice, l(en, "Copied: press Ctrl+V to paste", "Disalin: tekan Ctrl+V untuk menempel"), &text);
                }
            }
            Some(Voice::Ready) => {
                let how = if self.island.cfg.voice {
                    format!("{} {}", l(en, "Press", "Tekan"), self.island.cfg.voice_shortcut())
                } else {
                    l(en, "Press Dictate in the island", "Tekan Dikte di island").into()
                };
                self.island.answer(ToastKind::Voice, l(en, "Voice typing is ready", "Ketik suara sudah siap"), &format!("{how} {}", l(en, "and start talking", "lalu mulai bicara")));
            }
            Some(Voice::Failed(e)) => {
                if self.voice_try && !self.settings.is_null() {
                    self.flash(&e);
                } else {
                    self.island.answer(ToastKind::Warn, name, &e);
                }
            }
            _ => {}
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
                .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).map_err(|e| e.to_string()))
                .map(|v| (|| {
                    let tag = v.get("tag_name")?.as_str()?.trim_start_matches('v').to_string();
                    let page = v.get("html_url")?.as_str()?.to_string();
                    let asset = v.get("assets").and_then(|a| a.as_array()).and_then(|list| {
                        list.iter().filter_map(|a| a.get("browser_download_url")?.as_str()).find(|u| {
                            u.starts_with(&format!("https://github.com/{REPO}/releases/download/")) && u.ends_with("/wisp.exe")
                        })
                    });
                    newer(&tag, env!("CARGO_PKG_VERSION")).then(|| (tag, page, asset.map(str::to_string)))
                })());
            Job::Update(found)
        });
    }

    /// Windows is changing the brightness by itself: do not show that.
    fn screen_changes_itself(&mut self) {
        self.dimmer.quiet(clock());
        if matches!(self.island.hud, Some((Hud::Brightness { .. }, _))) {
            self.island.hud = None;
            self.dirty = true;
        }
    }

    fn on_media(&mut self) {
        let (snap, cover) = self.media.take();
        let now = clock();
        if let Some(s) = snap {
            let m = &mut self.island.media;
            let fresh = s.track_changed || !m.available;
            if !m.available && !s.playing {
                // Found paused at the start: nothing to show in the closed island.
                m.paused_at = now - PAUSED_FOR;
            }
            m.available = s.available;
            m.players = s.players;
            m.title = s.title;
            m.artist = s.artist;
            m.album = s.album;
            m.app = s.app;
            m.duration = s.duration;
            m.can_seek = s.can_seek;
            m.set_playing(s.playing, now);
            m.set_rate(s.rate, now);
            m.sync_position(s.position, now, fresh);
            if s.track_changed {
                m.hold_until = 0.0;
                self.load_lyrics();
            } else {
                self.refit_lyrics();
            }
        }
        // The last song's cover stays until this one's arrives or is known to
        // be missing, so the picture never flickers.
        match cover {
            Some(media::Cover::Set(w, h, px)) => self.set_cover(Some((w, h, px))),
            Some(media::Cover::Missing) => {
                self.set_cover(None);
                let (t, a) = (self.island.media.title.clone(), self.island.media.artist.clone());
                if self.island.cfg.online_covers && !t.is_empty() && !a.is_empty() {
                    let key = self.track_key.clone();
                    self.spawn(move || {
                        unsafe {
                            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
                        }
                        let px = crate::cover::fetch(&t, &a).and_then(|b| wic::decode_square(&b, media::COVER_PX));
                        Job::Cover(key, px)
                    });
                }
            }
            None => {}
        }
    }

    fn set_cover(&mut self, px: Option<(u32, u32, Vec<u8>)>) {
        let m = &mut self.island.media;
        m.art = px.and_then(|(w, h, px)| Picture::from_rgba(w, h, &px));
        m.accent = m.art.as_ref().map(|p| p.accent());
        m.wash = m.art.as_ref().map(|p| p.sides());
    }

    fn load_lyrics(&mut self) {
        let (title, artist) = (self.island.media.title.clone(), self.island.media.artist.clone());
        let key = format!("{title}\u{1}{artist}");
        self.track_key = key.clone();
        self.island.lyrics = Lyrics { key: key.clone(), offset: self.lyric_store.offset(&title, &artist), ..Default::default() };
        if !self.island.cfg.lyrics || title.is_empty() {
            return;
        }
        self.lyrics_asked = (key.clone(), 0.0);
        if let Some(c) = self.lyric_store.cached(&title, &artist) {
            if c.is_empty() {
                // Looked for a short while ago.
                self.lyrics_asked.1 = self.island.media.duration;
            }
            self.apply_lyrics(&key, c);
            return;
        }
        self.island.lyrics.loading = true;
        self.find_lyrics();
    }

    /// Looks the song up online, once per song and length.
    fn find_lyrics(&mut self) {
        let m = &self.island.media;
        let (title, artist, album, dur) = (m.title.clone(), m.artist.clone(), m.album.clone(), m.duration);
        let key = self.track_key.clone();
        self.lyrics_asked = (key.clone(), dur);
        self.spawn(move || {
            let cands = crate::lyrics::search(&title, &artist, &album, dur);
            Job::Lyrics { key, cands }
        });
    }

    /// Browsers tell the length of a video after its title, and until then
    /// the length of the last one. Lyrics chosen by the wrong length belong to
    /// another version, so the choice is made again.
    fn refit_lyrics(&mut self) {
        let dur = self.island.media.duration;
        let l = &self.island.lyrics;
        if l.loading || dur <= 0.0 || !self.island.cfg.lyrics || self.island.media.title.is_empty() || l.candidates.get(l.chosen).is_some_and(|c| c.fits(dur)) {
            return;
        }
        let best = crate::lyrics::rank(l.candidates.clone(), &self.island.media.title, &self.island.media.artist, dur);
        if best.first().is_some_and(|c| c.fits(dur)) {
            return self.apply_lyrics(&self.track_key.clone(), best);
        }
        // An advertisement is not the song: too short to ask for.
        if dur >= 45.0 && (self.lyrics_asked.0 != self.track_key || (self.lyrics_asked.1 - dur).abs() > 2.0) {
            self.find_lyrics();
        }
    }

    fn apply_lyrics(&mut self, key: &str, cands: Vec<crate::lyrics::Candidate>) {
        if key != self.track_key {
            return;
        }
        let m = &self.island.media;
        let cands = crate::lyrics::rank(cands, &m.title, &m.artist, m.duration);
        let l = &mut self.island.lyrics;
        l.loading = false;
        l.missing = cands.is_empty();
        let same = !l.lines.is_empty() && l.candidates.get(l.chosen).map(|c| &c.lrc) == cands.first().map(|c| &c.lrc);
        l.candidates = cands;
        l.chosen = 0;
        if !same {
            l.lines = l.candidates.first().map(|c| crate::lyrics::parse_lrc(&c.lrc)).unwrap_or_default();
            l.translated.clear();
            if self.island.cfg.translate && !self.island.lyrics.lines.is_empty() {
                self.request_translation();
            }
        }
        self.refit_lyrics();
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
                    // A second look that failed must not lose what is there.
                    let cands = if cands.is_empty() && key == self.track_key { std::mem::take(&mut self.island.lyrics.candidates) } else { cands };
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
                    } else if key == self.track_key && self.island.expanded && self.island.tab == Tab::Music {
                        self.island.answer(ToastKind::Warn, l(en, "Translation", "Terjemahan"), l(en, "The translation service did not answer", "Layanan terjemahan tidak menjawab"));
                    }
                }
                Job::Ping(ms) => {
                    self.island.stats.ping_running = false;
                    self.island.stats.ping_ms = ms;
                    self.island.stats.ping_failed = ms.is_none();
                }
                Job::Quota(i, r) => {
                    self.island.pulse_syncing[i] = false;
                    self.island.pulse_note[i] = r.err().map(|e| crate::pulse::explain(&e, en)).unwrap_or_default();
                    self.pulse_changed();
                }
                Job::Cover(key, px) => {
                    // The player's own picture wins if it came after all.
                    if px.is_some() && key == self.track_key && self.island.media.art.is_none() {
                        self.set_cover(px);
                    }
                }
                Job::Agents(list, codex, claude) => {
                    self.win.agents = list;
                    self.win.codex = codex.map(|p| p.display().to_string());
                    self.win.claude = claude.is_some();
                    self.refresh_window();
                }
                Job::AgentChanged { kind, on, result } => {
                    self.win.busy = None;
                    let what = match (on, &result) {
                        (_, Err(e)) => e.clone(),
                        (true, Ok(n)) if !n.is_empty() => format!("{} {}. {n}", kind.name(), l(en, "may use Wisp", "boleh memakai Wisp")),
                        (true, _) => format!("{} {}", kind.name(), l(en, "may use Wisp", "boleh memakai Wisp")),
                        (false, _) => format!("{} {}", kind.name(), l(en, "can no longer use Wisp", "tidak lagi bisa memakai Wisp")),
                    };
                    self.flash(&what);
                    self.refresh_agents();
                }
                Job::Installed(r) => match r {
                    Ok(exe) => {
                        let _ = std::process::Command::new(&exe).arg("--relaunch").arg("--background").spawn();
                        unsafe { PostQuitMessage(0) };
                    }
                    Err(e) => {
                        self.flash(&e);
                        self.island.push_toast(ToastKind::Warn, "Update", &e);
                    }
                },
                Job::Update(u) => {
                    self.win.checked = matches!(u, Ok(None));
                    self.win.note.clear();
                    if u.is_err() && !self.settings.is_null() && self.win.page == sw::Page::About {
                        self.flash(l(en, "GitHub did not answer. Check the internet and try again", "GitHub tidak menjawab. Cek internet lalu coba lagi"));
                    }
                    self.refresh_window();
                    if let Ok(Some((v, url, asset))) = &u {
                        self.update_asset = asset.clone();
                        self.win.update = Some(v.clone());
                        if self.island.update.is_none() {
                            self.island.push_toast_to(ToastKind::Info, &format!("Wisp {v}"), l(en, "A new version is ready to install", "Versi baru siap dipasang"), Some(Tab::Settings));
                        }
                        self.island.update = Some((v.clone(), url.clone()));
                    }
                }
                Job::Clip(Some((what, (w, h, px))), from) => {
                    self.keep_clip(what, from, Picture::from_rgba(w, h, &px));
                    self.trim = true;
                }
                Job::Clip(None, _) => {}
                Job::NotPasted => self.island.answer(ToastKind::Info, l(en, "Copied: press Ctrl+V to paste", "Disalin: tekan Ctrl+V untuk menempel"), ""),
                Job::Phone => self.island.transfer.phones = 1,
                Job::Received(file, what) => {
                    self.island.transfer.phones = 1;
                    let title = if file { l(en, "File from your phone", "File dari HP") } else { l(en, "Note from your phone", "Catatan dari HP") };
                    self.island.push_toast_to(ToastKind::File, title, &what, Some(Tab::Transfer));
                }
                Job::Hotspot(r) => {
                    self.island.transfer.hotspot_busy = false;
                    match r {
                        // Transfer was turned off while it started.
                        Ok(_) if self.server.is_none() => {}
                        Ok(h) => {
                            // The link must use the hotspot's own address.
                            self.set_transfer(false);
                            let hs = Some((h.ssid.clone(), h.pass.clone()));
                            self.hotspot = Some(h);
                            self.set_transfer(true);
                            self.island.transfer.hotspot = hs;
                        }
                        Err(e) => self.island.answer(ToastKind::Warn, "Hotspot", &e),
                    }
                }
                Job::Places(q, found) => {
                    if q == self.win.query.trim() {
                        self.win.found = found;
                        self.win.scroll = 0;
                        self.refresh_window();
                    }
                }
                Job::Located(r) => {
                    self.win.locating = false;
                    match r {
                        Ok(p) => self.choose_place(p),
                        Err(locate::Fault::Denied) => {
                            util::shell_open("ms-settings:privacy-location");
                            self.flash(l(en, "Location is off in Windows. Turn it on, or type your city", "Lokasi di Windows mati. Nyalakan, atau ketik kotamu"));
                        }
                        Err(locate::Fault::Unknown) => self.flash(l(en, "Windows could not tell where you are. Type your city", "Windows tidak tahu lokasimu. Ketik saja kotamu")),
                    }
                }
                Job::Weather(city, w) => {
                    if let Some(w) = w {
                        self.weather_seen.retain(|(k, _, _)| *k != city);
                        self.weather_seen.push((city.clone(), w, clock()));
                        // The cities in use, and no more.
                        if self.weather_seen.len() > crate::day::MAX_PLACES {
                            self.weather_seen.remove(0);
                        }
                    }
                    // The person went on to another city meanwhile.
                    if city != self.place().key {
                        continue;
                    }
                    if w.is_some() {
                        self.island.day.weather = w;
                    } else {
                        // Offline: try again soon, and drop what is hours old.
                        self.weather_missed += 1;
                        self.weather_at = clock() - 28.0 * 60.0;
                        if self.weather_missed > 60 {
                            self.island.day.weather = None;
                        }
                        continue;
                    }
                    self.weather_missed = 0;
                }
            }
        }
    }

    fn on_inbox(&mut self) {
        let en = self.island.en();
        for msg in crate::agent::drain(&self.dir) {
            let cmd = &msg.cmd;
            if let crate::agent::Command::DropFile { path, message, open } = cmd {
                let p = PathBuf::from(path);
                if let Some(item) = self.shelf.lock().unwrap_or_else(|e| e.into_inner()).add_file(&p, false) {
                    let body = message.clone().unwrap_or_else(|| item.name.clone());
                    self.island.push_toast(ToastKind::File, l(en, "Ready for your phone", "Siap untuk HP-mu"), &body);
                }
                if *open {
                    if self.server.is_none() {
                        self.set_transfer(true);
                    }
                    self.island.open(Tab::Transfer);
                }
                self.sync_shelf();
            } else if let crate::agent::Command::Todo { title, daily, at } = cmd {
                if self.day.add(title, *daily, *at).is_some() {
                    let body = match at {
                        Some(t) => format!("{} · {}", crate::day::hhmm(*t), title),
                        None => title.clone(),
                    };
                    self.island.push_toast_to(ToastKind::of(msg.from.as_deref().unwrap_or("")), l(en, "Added to to-do", "Masuk ke daftar tugas"), &body, Some(Tab::Today));
                    self.day_changed();
                }
            } else if let crate::agent::Command::Note { text, .. } = cmd {
                self.shelf.lock().unwrap_or_else(|e| e.into_inner()).add_note(text, false);
                self.sync_shelf();
                self.island.apply_agent(msg);
            } else {
                self.island.apply_agent(msg);
            }
        }
        // Agent Pulse changes also arrive through this ping.
        self.pulse_changed();
    }

    /// Shows the stored quotas and warns once when one runs low.
    fn pulse_changed(&mut self) {
        let en = self.island.en();
        self.island.pulse = crate::pulse::load_all(&self.dir);
        for i in 0..3 {
            if !self.island.cfg.follows(i) {
                self.island.pulse[i] = Default::default();
            }
        }
        self.island.choose_source();
        let t = crate::pulse::now();
        for i in 0..3 {
            let low = self.island.pulse[i].low(t, self.island.cfg.pulse_alert);
            if low && !self.was_low[i] {
                let w = self.island.pulse[i].lowest(t).map(|w| format!("{} {}% {}", crate::pulse::window_name(&w.label, en), w.left, l(en, "left", "tersisa"))).unwrap_or_default();
                let kind = if i < 2 { ToastKind::of(crate::pulse::SOURCES[i]) } else { ToastKind::Warn };
                self.island.push_toast_to(kind, &format!("{} {}", crate::pulse::SOURCES[i], l(en, "quota low", "kuota menipis")), &w, Some(Tab::Agent));
            }
            self.was_low[i] = low;
        }
    }

    /// New state from the agent watcher: who works, who just finished.
    fn on_agents(&mut self) {
        let Some(mut r) = self.live.lock().ok().and_then(|mut o| o.take()) else { return };
        self.sessions = r.sessions.clone();
        r.sessions.retain(|s| self.island.cfg.follows(s.slot));
        let now = crate::pulse::now();
        if let Some(q) = &r.codex_quota {
            if crate::pulse::store_newer(&self.dir, crate::live::CODEX, q) {
                self.island.pulse_note[crate::live::CODEX].clear();
                self.pulse_changed();
            }
        }
        for s in &r.sessions {
            let was = self.working.iter().position(|(id, _)| *id == s.id);
            match (s.busy, was) {
                (true, None) => self.working.push((s.id.clone(), if s.slot == crate::live::CLAUDE { s.since.min(now) } else { now })),
                (false, Some(i)) => {
                    let (_, since) = self.working.swap_remove(i);
                    let took = now.saturating_sub(since);
                    if self.island.cfg.agent_done && !s.waiting && took >= AGENT_DONE_AFTER {
                        let win = system::agent_window(s.pid).map_or(0, |h| h as usize);
                        if !looking_at(win) {
                            self.done_windows.retain(|(id, _)| *id != s.id);
                            self.done_windows.push((s.id.clone(), win));
                            self.island.agent_news(s, Some(took));
                        }
                    }
                }
                _ => {}
            }
        }
        for s in r.sessions.iter().filter(|s| s.waiting) {
            let before = self.sessions_waiting.contains(&s.id);
            if self.island.cfg.agent_done && !before && !looking_at(system::agent_window(s.pid).map_or(0, |h| h as usize)) {
                self.island.agent_news(s, None);
            }
        }
        self.sessions_waiting = r.sessions.iter().filter(|s| s.waiting).map(|s| s.id.clone()).collect();
        // News is over once the agent works again or its session is closed.
        self.island.done.retain(|(id, _)| r.sessions.iter().any(|s| s.id == *id && !s.busy && !s.waiting));
        // Forget sessions that were closed while working.
        self.working.retain(|(id, _)| r.sessions.iter().any(|s| s.id == *id));
        self.island.agents = r.sessions;
    }

    /// Reads a source's quota in the background, with the agent's own program.
    fn sync_quota(&mut self, slot: usize) {
        if slot > 1 || self.island.pulse_syncing[slot] {
            return;
        }
        self.island.pulse_syncing[slot] = true;
        self.synced[slot] = clock();
        let dir = self.dir.clone();
        self.spawn(move || {
            let r = if slot == crate::live::CODEX {
                codex_path(&dir).ok_or("codex.exe was not found. Choose it in Settings > AI Agent.".to_string()).and_then(|exe| crate::pulse::sync_codex(&dir, &exe))
            } else {
                claude_path().ok_or("Claude Code was not found on this PC".to_string()).and_then(|exe| crate::pulse::sync_claude(&dir, &exe, util::local_offset() as i64))
            };
            Job::Quota(slot, r.map(|_| ()))
        });
    }

    /// Keeps quotas current: often while Agent Pulse is open or an agent
    /// works, otherwise just enough to never look out of date.
    fn auto_quota(&mut self) {
        let now = clock();
        if now - self.started < 6.0 || self.selftest.is_some() {
            return;
        }
        let tab = self.island.expanded && self.island.tab == Tab::Agent;
        let unix = crate::pulse::now();
        for slot in [crate::live::CODEX, crate::live::CLAUDE] {
            let on = if slot == crate::live::CODEX { self.island.cfg.codex_auto } else { self.island.cfg.claude_auto };
            let working = self.island.agents.iter().any(|s| s.slot == slot && s.busy);
            let every = if tab { 120.0 } else if working { 600.0 } else { 1500.0 };
            let age = unix.saturating_sub(self.island.pulse[slot].updated_at) as f64;
            // A failed read waits as long as a good one before the next try.
            if on && age > every && now - self.synced[slot] > every {
                self.sync_quota(slot);
            }
        }
    }

    fn sync_shelf(&mut self) {
        let items = self.shelf.lock().unwrap_or_else(|e| e.into_inner()).items.clone();
        self.island.transfer.items = items
            .into_iter()
            .map(|i| ShelfItem { id: i.id, name: i.name, size: i.size, from_phone: i.from_phone, note: i.note.is_some(), at: i.at })
            .collect();
    }

    fn set_transfer(&mut self, on: bool) {
        if on {
            let h = self.hwnd as usize;
            let jobs = self.jobs.clone();
            let ev: Arc<dyn Fn(crate::transfer::Event) + Send + Sync> = Arc::new(move |e| {
                let job = match e {
                    crate::transfer::Event::Received { name, size, .. } => Some(Job::Received(true, format!("{name} · {}", render::format_size(size)))),
                    crate::transfer::Event::Note { text } => Some(Job::Received(false, text)),
                    crate::transfer::Event::PhoneSeen => Some(Job::Phone),
                    crate::transfer::Event::Changed => None,
                };
                if let (Some(j), Ok(mut q)) = (job, jobs.lock()) {
                    q.push(j);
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
                Effect::MediaPlayer => self.media.send(media::Cmd::Player),
                Effect::ClipUse(id) => self.use_clip(id),
                Effect::ClipSave => clipboard::save(&self.dir, &self.island.clips),
                Effect::ClipForget(files) => forget_files(&files),
                Effect::ClipWatch => self.watch_clipboard(),
                Effect::AppBanners => self.watch_banners(),
                Effect::SaveSettings => {
                    self.save();
                    self.apply_hotkeys();
                    self.update_clock();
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
                Effect::City => self.city_changed(),
                Effect::AlarmSave => self.save_alarms(),
                Effect::SaveLyricChoice => {
                    let m = &self.island.media;
                    self.lyric_store.save(&m.title, &m.artist, &self.island.lyrics.candidates);
                }
                Effect::Translate => self.request_translation(),
                Effect::PulseSync(i) => {
                    if i == crate::live::CLAUDE {
                        crate::pulse::retry_claude(&self.dir);
                    }
                    self.island.pulse_note[i.min(2)].clear();
                    if i > 1 {
                        self.pulse_changed();
                    } else {
                        self.sync_quota(i);
                    }
                }
                Effect::Transfer(on) => self.set_transfer(on),
                Effect::OpenShelfItem(id) => {
                    let item = self.shelf.lock().unwrap_or_else(|e| e.into_inner()).items.iter().find(|i| i.id == id).cloned();
                    if let Some(it) = item {
                        match (&it.path, &it.note) {
                            (Some(p), _) => util::reveal(p),
                            (None, Some(n)) => {
                                util::set_clipboard_text(self.hwnd, n);
                                self.island.answer(ToastKind::Info, l(en, "Note copied", "Catatan disalin"), &it.name);
                            }
                            _ => {}
                        }
                    }
                }
                Effect::OpenDownloads => {
                    if let Some(d) = watch::downloads_dir() {
                        util::shell_open(&d.display().to_string());
                    }
                }
                Effect::Reveal(p) => util::reveal(&p),
                Effect::AgentOpen(id) => {
                    let pid = self.island.agents.iter().find(|s| s.id == id).map(|s| s.pid);
                    match pid.and_then(system::agent_window) {
                        Some(h) => system::bring_forward(h),
                        None => self.island.answer(ToastKind::Warn, l(en, "Its window was not found", "Jendelanya tidak ditemukan"), l(en, "It may be closed or in the system tray", "Mungkin sudah ditutup atau ada di system tray")),
                    }
                }
                Effect::RemoveShelfItem(id) => {
                    self.shelf.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
                    self.sync_shelf();
                }
                Effect::CopyText(t) => {
                    util::set_clipboard_text(self.hwnd, &t);
                }
                Effect::PickFileForShelf => deferred = Some(Deferred::PickShelfFile),
                Effect::Hotspot => {
                    if self.hotspot.is_some() {
                        // Back to the Wi-Fi this PC is on.
                        self.set_transfer(false);
                        self.set_transfer(true);
                    } else if !self.island.transfer.hotspot_busy {
                        self.island.transfer.hotspot_busy = true;
                        self.spawn(move || Job::Hotspot(hotspot::Hotspot::start(en)));
                    }
                }
                Effect::SetAudioOut(id) => {
                    if !audio::set_default_output(&id) {
                        self.island.answer(ToastKind::Warn, l(en, "Sound output", "Output suara"), l(en, "Windows did not switch the device", "Windows tidak mengganti perangkat"));
                    }
                }
                Effect::ToggleMic => {
                    if let Some(m) = self.audio.toggle_mic() {
                        self.island.mic_muted = Some(m);
                        self.island.show_hud(Hud::Mic { muted: m });
                    } else {
                        self.island.answer(ToastKind::Warn, l(en, "Microphone", "Mikrofon"), l(en, "No microphone found", "Mikrofon tidak ditemukan"));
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
                        Ok(p) => self.island.answer(ToastKind::Done, l(en, "Screenshot saved and copied", "Tangkapan disimpan dan disalin"), &p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()),
                        Err(e) => self.island.answer(ToastKind::Warn, l(en, "Screenshot", "Tangkapan layar"), &e),
                    }
                }
                Effect::Lock => system::lock(),
                Effect::Sleep => system::sleep(),
                Effect::Voice => {
                    self.voice_press(false);
                }
                Effect::VoiceCancel => self.voice.cancel(),
                Effect::Follow(slot) => {
                    self.pulse_changed();
                    self.island.agents = self.sessions.iter().filter(|s| self.island.cfg.follows(s.slot)).cloned().collect();
                    self.working.clear();
                    if self.island.cfg.follows(slot) {
                        self.sync_quota(slot);
                    }
                }
                Effect::OpenSettings => {
                    let h = self.hwnd;
                    post(h, APP_SETTINGS, 0, 0);
                }
                Effect::About => {
                    self.win.page = sw::Page::About;
                    self.island.expanded = false;
                    post(self.hwnd, APP_SETTINGS, 0, 0);
                }
                Effect::AgentSettings => {
                    self.win.page = sw::Page::Agent;
                    self.island.expanded = false;
                    post(self.hwnd, APP_SETTINGS, 0, 0);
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
                Effect::CityEdit => {
                    self.win.page = sw::Page::Today;
                    self.win.world_mode = false;
                    self.win.scroll = 0;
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
            self.island.focus.rounds = 0;
        }
        let utc = util::utc_minutes();
        let mine = util::local_offset();
        let c = self.place();
        let off = util::zone_offset(&c.tz).unwrap_or(c.std_offset);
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
            .clocks
            .iter()
            .map(|w| {
                let o = util::zone_offset(&w.tz).unwrap_or(w.std_offset);
                (w.name.clone(), fmt(&util::minutes_to_st(utc + o as i64)), o - mine)
            })
            .collect();
        let d = &mut self.island.day;
        d.city = c.name.clone();
        d.date = (ct.wYear as i32, ct.wMonth as u32, ct.wDay as u32);
        d.week_start = util::week_start();
        d.sun = crate::day::sun_times(&c, ct.wYear as i32, ct.wMonth as u32, ct.wDay as u32, off);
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
        let wall = util::st_minutes(&t);
        let last = self.island.wall;
        if wall == last {
            return false;
        }
        let first = last == 0;
        // After sleep several minutes have passed; none of their reminders
        // may be lost. A clock set back must not repeat them.
        let since = if wall < last { i32::MAX } else { (now_min as i64 + 1 - (wall - last)).max(0) as i32 };
        if self.island.clock_minute(wall) {
            self.save_alarms();
        }
        self.update_clock();
        self.refresh_day();
        if first {
            return true;
        }
        let en = self.island.en();
        let now = clock();
        let due: Vec<String> = self.day.todos.iter().filter(|x| !x.done && x.at.is_some_and(|at| (since..=now_min).contains(&at))).map(|x| x.title.clone()).collect();
        for title in due {
            self.island.push_toast_to(ToastKind::Info, l(en, "Reminder", "Pengingat"), &title, Some(Tab::Today));
        }
        let quiet = self.island.hidden_fullscreen;
        let wm = self.island.cfg.water_minutes as f64 * 60.0;
        if wm > 0.0 && now - self.water_at >= wm && !quiet {
            self.water_at = now;
            if self.day.water < self.island.cfg.water_goal {
                let body = format!("{} {}/{}", l(en, "Glasses today", "Gelas hari ini"), self.day.water, self.island.cfg.water_goal);
                self.island.push_toast_to(ToastKind::Info, l(en, "Time for some water", "Waktunya minum air"), &body, Some(Tab::Today));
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

    fn save_alarms(&mut self) {
        self.day.alarms = self.island.alarms.clone();
        self.day.save();
        self.refresh_window();
    }

    /// Another city: what was fetched for it a moment ago is still good, so
    /// going back and forth is instant.
    fn city_changed(&mut self) {
        self.refresh_day();
        self.island.day.weather = None;
        match self.weather_seen.iter().find(|(k, _, at)| *k == self.place().key && clock() - at < 30.0 * 60.0) {
            Some((_, w, at)) => {
                self.island.day.weather = Some(*w);
                self.weather_at = *at;
            }
            None => self.fetch_weather(),
        }
    }

    /// The chosen city. Until there is one, a big city in this PC's time
    /// zone, so that the sky is at least roughly right.
    fn place(&self) -> crate::day::Place {
        if let Some(p) = self.island.cfg.place() {
            return p.clone();
        }
        let zone = util::local_zone();
        let here = util::local_offset();
        let all = &crate::day::CITIES;
        all.iter().find(|c| c.tz == zone).or_else(|| all.iter().find(|c| c.std_offset == here)).unwrap_or(&all[0]).place()
    }

    /// A place from the search or from Windows, for the open list.
    fn choose_place(&mut self, p: crate::day::Place) {
        let en = self.island.en();
        let name = p.name.clone();
        if self.win.world_mode {
            let list = &mut self.island.cfg.clocks;
            if list.iter().any(|q| q.key == p.key) {
            } else if list.len() < 3 {
                list.push(p);
            } else {
                return self.flash(l(en, "Up to 3 cities; delete one first", "Maksimal 3 kota; hapus salah satu dulu"));
            }
            self.flash(&format!("{name} {}", l(en, "added to the world clock", "masuk ke jam dunia")));
        } else {
            self.island.cfg.add_place(p);
            self.flash(&format!("{} {name}", l(en, "Weather and sun now follow", "Cuaca dan matahari kini mengikuti")));
        }
        self.win.query.clear();
        self.win.found = sw::Found::Waiting;
        self.win.scroll = 0;
        self.places_changed();
    }

    fn places_changed(&mut self) {
        self.save();
        if self.win.world_mode { self.refresh_day() } else { self.city_changed() }
        self.dirty = true;
        self.refresh_window();
    }

    /// The typed name changed: search a moment later, not on every key.
    fn query_changed(&mut self) {
        self.win.found = sw::Found::Waiting;
        self.win.scroll = 0;
        unsafe { SetTimer(self.hwnd, TIMER_CITY, 350, None) };
    }

    fn search_places(&mut self) {
        let q = self.win.query.trim().to_string();
        if q.is_empty() {
            return;
        }
        let en = self.island.en();
        self.spawn(move || {
            let found = match crate::net::get_json(&crate::day::search_url(&q, en)) {
                Ok(v) => {
                    let mut list = crate::day::parse_places(&v);
                    list.iter_mut().for_each(locate::set_zone);
                    if list.is_empty() { sw::Found::None } else { sw::Found::Some(list) }
                }
                Err(_) => sw::Found::Offline,
            };
            Job::Places(q, found)
        });
    }

    fn fetch_weather(&mut self) {
        if !self.island.cfg.weather {
            return;
        }
        self.weather_at = clock();
        let city = self.place();
        let url = crate::day::weather_url(&city);
        let air = self.island.cfg.air_quality.then(|| crate::day::air_url(&city));
        self.spawn(move || {
            let get = |url: &str| crate::net::get(url, &[("User-Agent", "Wisp")]).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok());
            let mut w = get(&url).and_then(|v| crate::day::parse_weather(&v));
            if let (Some(w), Some(air)) = (&mut w, air) {
                w.air = get(&air).and_then(|v| crate::day::parse_air(&v));
            }
            Job::Weather(city.key, w)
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
        m.wash = m.art.as_ref().map(|p| p.sides());
        let lrc = "[00:58.00]Lanterns over quiet water\n[01:02.00]We keep the window open late\n[01:09.00]Morning finds us half awake\n[01:15.00]Soft static on the radio";
        self.island.lyrics.lines = crate::lyrics::parse_lrc(lrc);
        self.island.lyrics.loading = false;
    }

    /// Looks for the agents in the background; the answer is a `Job::Agents`.
    fn refresh_agents(&mut self) {
        let dir = self.dir.clone();
        self.spawn(move || {
            let list = crate::agents::Home::from_env().map(|h| crate::agents::detect(&h)).unwrap_or_default();
            Job::Agents(list, codex_path(&dir), claude_path())
        });
    }

    /// Connects or disconnects an agent in the background, after the person
    /// agreed to the described change.
    fn change_agent(&mut self, kind: crate::agents::Kind, on: bool) {
        if self.win.busy.is_some() {
            return;
        }
        self.win.busy = Some(kind);
        let en = self.island.en();
        self.spawn(move || {
            let result = if on { agent_connect(kind, en) } else { agent_disconnect(kind).map(|_| String::new()) };
            Job::AgentChanged { kind, on, result }
        });
    }

    /// The song position under the mouse, 0 to 1.
    fn scrub_at(&self, x: f32) -> Option<f32> {
        let (h, _) = self.hits.iter().find(|(_, a)| *a == Action::Scrub)?;
        Some(((x - h.x) / h.w).clamp(0.0, 1.0))
    }

    fn mouse_down(&mut self, x: f32, y: f32) {
        self.down = self.hit_at(Some((x, y))).map(|i| self.hits[i].1.clone());
        self.down_at = Some((x, y));
        self.island.pressed = true;
        self.island.focus_at = None;
        if self.down == Some(Action::VolumeBar) {
            self.turning = true;
            self.turn_volume(x);
            unsafe { SetCapture(self.hwnd) };
        }
        if self.down == Some(Action::Scrub) {
            self.island.scrub = self.scrub_at(x);
            unsafe { SetCapture(self.hwnd) };
        }
        self.dirty = true;
    }

    fn mouse_up(&mut self, x: f32, y: f32) -> Option<Deferred> {
        self.dirty = true;
        self.island.pressed = false;
        self.down_at = None;
        if std::mem::take(&mut self.turning) {
            unsafe { ReleaseCapture() };
        }
        let down = self.down.take()?;
        if let Some(f) = self.island.scrub.take() {
            unsafe { ReleaseCapture() };
            let fx = self.island.handle(Action::Seek(f));
            return self.run(fx);
        }
        let up = self.hit_at(Some((x, y))).map(|i| self.hits[i].1.clone())?;
        (up == down).then(|| self.press(up)).flatten()
    }

    /// A row pulled away from where it was pressed: what is dragged out.
    fn drag_from(&mut self, x: f32, y: f32) -> Option<Deferred> {
        let (dx, dy) = self.down_at?;
        if (x - dx).hypot(y - dy) < 6.0 {
            return None;
        }
        let what = match self.down.as_ref()? {
            Action::TransferOpenFile(id) => {
                let shelf = self.shelf.lock().unwrap_or_else(|e| e.into_inner());
                let it = shelf.items.iter().find(|i| i.id == *id)?;
                match (&it.path, &it.note) {
                    (Some(p), _) => dragdrop::Dropped::Files(vec![p.clone()]),
                    (None, Some(n)) => dragdrop::Dropped::Text(n.clone()),
                    _ => return None,
                }
            }
            Action::ClipUse(id) => match &self.island.clips.get(*id)?.what {
                crate::clip::What::Text(t) => dragdrop::Dropped::Text(t.clone()),
                crate::clip::What::Files(f) => dragdrop::Dropped::Files(f.clone()),
                crate::clip::What::Picture { file, .. } => dragdrop::Dropped::Files(vec![file.clone()]),
            },
            _ => return None,
        };
        self.down = None;
        self.down_at = None;
        self.island.pressed = false;
        self.dirty = true;
        Some(Deferred::DragOut(what))
    }

    /// Letters typed while the island is open: a search in the clipboard
    /// history, or the minutes of the timer.
    fn typed(&mut self, c: u32) {
        if !self.island.expanded || self.island.focus_at.is_some() {
            return;
        }
        let Some(ch) = char::from_u32(c) else { return };
        match self.island.tab {
            Tab::Clip => {
                match ch {
                    '\u{8}' => {
                        self.island.clip_query.pop();
                    }
                    c if !c.is_control() && self.island.clip_query.chars().count() < 60 => self.island.clip_query.push(c),
                    _ => return,
                }
                self.island.clip_at = 0;
                self.island.scroll = 0;
            }
            Tab::Focus if self.island.alarm_page() => self.island.type_alarm(ch),
            Tab::Focus => match ch.to_digit(10) {
                Some(d) => {
                    self.island.type_minutes(d);
                    self.save();
                }
                None => return,
            },
            _ => return,
        }
        self.dirty = true;
    }

    fn wheel(&mut self, up: bool) {
        self.dirty = true;
        if !self.island.expanded {
            if self.island.cfg.wheel_volume {
                if let Some(v) = self.audio.volume() {
                    let to = (v.0 as i32 + if up { 2 } else { -2 }).clamp(0, 100);
                    self.audio.set_volume(to as f32 / 100.0);
                }
            }
            return;
        }
        // Over the rail the wheel walks through the sections.
        if self.island.hover.is_some_and(|(x, _)| x < self.body.x + crate::island::panels::RAIL) {
            let tabs = crate::island::panels::TABS;
            let i = tabs.iter().position(|(t, _)| *t == self.island.tab).unwrap_or(0);
            let to = if up { i.saturating_sub(1) } else { (i + 1).min(tabs.len() - 1) };
            if to != i {
                self.press(Action::Tab(tabs[to].0));
            }
            return;
        }
        self.island.wheel(up);
        if self.island.tab == Tab::Focus {
            self.save();
        }
    }

    /// Keys while the island is open.
    fn key(&mut self, k: u16) -> Option<Deferred> {
        if !self.island.expanded {
            return None;
        }
        self.dirty = true;
        let shift = unsafe { GetKeyState(VK_SHIFT as i32) } < 0;
        let clip = self.island.tab == Tab::Clip && self.island.focus_at.is_none();
        let chosen = || self.island.clips.found(&self.island.clip_query).get(self.island.clip_at).map(|c| c.id);
        let act = match k {
            VK_ESCAPE if clip && !self.island.clip_query.is_empty() => Action::ClipFind,
            VK_ESCAPE => Action::Collapse,
            VK_UP | VK_DOWN if clip => {
                self.island.clip_move(k == VK_DOWN);
                return None;
            }
            VK_RETURN if clip => Action::ClipUse(chosen()?),
            VK_DELETE if clip => Action::ClipDelete(chosen()?),
            VK_LEFT | VK_RIGHT if self.island.tab == Tab::Today && self.island.day_page == 1 => Action::MonthStep(if k == VK_RIGHT { 1 } else { -1 }),
            VK_LEFT | VK_RIGHT if self.island.tab == Tab::Today => Action::CityStep(if k == VK_RIGHT { 1 } else { -1 }),
            VK_LEFT | VK_RIGHT if self.island.alarm_page() => Action::AlarmStep(if k == VK_RIGHT { 5 } else { -5 }),
            VK_RETURN if self.island.alarm_page() && self.island.focus_at.is_none() => Action::AlarmAdd,
            VK_LEFT | VK_RIGHT if self.island.tab == Tab::Focus => Action::FocusStep(if k == VK_RIGHT { 5 } else { -5 }),
            VK_TAB => {
                self.island.focus_at = next_focus(self.island.focus_at, self.hits.len(), shift);
                return None;
            }
            VK_UP | VK_DOWN => {
                let tabs = crate::island::panels::TABS;
                let i = tabs.iter().position(|(t, _)| *t == self.island.tab).unwrap_or(0);
                let n = tabs.len();
                self.island.focus_at = None;
                Action::Tab(tabs[if k == VK_DOWN { (i + 1) % n } else { (i + n - 1) % n }].0)
            }
            VK_LEFT | VK_RIGHT if self.island.tab == Tab::Music => Action::SeekBy(if k == VK_RIGHT { 5.0 } else { -5.0 }),
            VK_SPACE | VK_RETURN => match self.island.focus_at.and_then(|i| self.hits.get(i)) {
                Some((_, a)) => a.clone(),
                None if k == VK_SPACE && self.island.tab == Tab::Music => Action::PlayPause,
                None if k == VK_SPACE && self.island.tab == Tab::Focus && !self.island.alarm_page() => Action::FocusStartPause,
                None => return None,
            },
            _ => return None,
        };
        self.press(act)
    }

    fn press(&mut self, action: Action) -> Option<Deferred> {
        let closed = !self.island.expanded;
        let fx = self.island.handle(action);
        if closed && self.island.expanded {
            self.activate();
        }
        // Numbers must be there when the page opens, not a moment later.
        if self.island.expanded && self.island.tab == Tab::Controls && clock() - self.last_stats > 1.5 {
            self.read_stats();
        }
        let d = self.run(fx);
        self.refresh_window();
        d
    }

    fn activate(&mut self) {
        self.note_front();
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
        if !self.visible {
            // Nothing draws a hidden island, but its banners and timers go on.
            self.island.tick(clock());
        }
        self.chime();
        let mut dirty = self.minute_tick();
        self.update_monitor();
        self.note_front();
        dirty |= self.guard();
        if !self.island.done.is_empty() {
            // Being in the agent's window counts as having seen it.
            let n = self.island.done.len();
            let seen = |id: &String| self.done_windows.iter().any(|(d, w)| d == id && looking_at(*w));
            self.island.done.retain(|d| !seen(&d.0));
            dirty |= self.island.done.len() != n;
            self.done_windows.retain(|(id, _)| self.island.done.iter().any(|d| d.0 == *id));
        }
        // Another app came to the front, maybe with topmost windows of its
        // own: once per change is enough, and never a fight.
        let top = unsafe { GetForegroundWindow() } as usize;
        if self.visible && top != std::mem::replace(&mut self.seen_front, top) {
            self.raise();
        }
        let now = clock();
        if self.trim && !self.island.expanded && !self.island.animating() && self.settings.is_null() {
            self.trim = false;
            self.text.forget();
            system::trim_heap();
        }
        let (mon, _) = self.monitor();
        let front = system::front_state(&[self.hwnd, self.settings], &mon);
        let hide = front == system::Front::Fullscreen && self.island.cfg.hide_in_fullscreen && !self.island.expanded;
        self.island.hidden_fullscreen = hide;
        let important = matches!(self.island.compact(), Compact::Voice | Compact::Toast | Compact::Alarm);
        dirty |= self.show(if self.away { matches!(self.island.compact(), Compact::Voice | Compact::Alarm) } else { !hide || important });
        let peek = self.manual_peek || (front == system::Front::Maximized && self.island.cfg.compact_when_maximized);
        if peek != self.island.peek {
            self.island.peek = peek;
            dirty = true;
        }
        self.auto_quota();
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
        s.disk = system::disk();
        let (down, up) = system::traffic();
        let now = self.last_stats;
        if let Some((d, u, at)) = self.net.replace((down, up, now)) {
            let t = (now - at).max(0.5) as f32;
            // After a while without a look the average says little.
            let live = t < 10.0;
            s.net_down = if live { down.saturating_sub(d) as f32 / t } else { 0.0 };
            s.net_up = if live { up.saturating_sub(u) as f32 / t } else { 0.0 };
        }
    }

    fn win_action(&mut self, a: WinAction) -> Option<Deferred> {
        let en = self.island.en();
        let mut d = None;
        match a {
            WinAction::Page(p) => {
                self.win.page = p;
                self.win.scroll = 0;
                if p == sw::Page::Agent {
                    self.refresh_agents();
                }
                if p == sw::Page::Voice {
                    self.win.mic = self.audio.mic_name();
                }
            }
            WinAction::Do(act) => {
                let fx = self.island.handle(act);
                d = self.run(fx);
            }
            WinAction::Monitor(m) => {
                self.island.cfg.monitor = m;
                self.save();
                d = self.run(vec![Effect::Reposition]);
            }
            WinAction::Theme(t) => {
                self.island.cfg.theme = t.into();
                self.save();
                self.paint_frame();
            }
            WinAction::Ink(k) => {
                self.island.cfg.ink = k.into();
                self.save();
            }
            WinAction::Size(n) => {
                self.island.cfg.size = n;
                self.save();
                d = self.run(vec![Effect::Reposition]);
            }
            WinAction::Toggle(s) => {
                let fx = self.island.handle(Action::Toggle(s));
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
            WinAction::VoiceKeys(k) => {
                self.island.cfg.voice_keys = k;
                self.save();
                self.apply_hotkeys();
            }
            WinAction::VoiceTry => self.voice_press(true),
            WinAction::VoiceDownload => {
                self.voice.download(&self.island.cfg.voice_model, en);
                self.on_voice();
            }
            WinAction::MicSettings => util::shell_open("ms-settings:sound"),
            WinAction::CopyExample => {
                util::set_clipboard_text(self.settings, l(en, "Use Wisp to show a banner that says hello, and add \"drink water\" to my to-do list.", "Pakai Wisp untuk menampilkan banner halo, dan tambahkan \"minum air\" ke daftar tugasku."));
                self.flash(l(en, "Copied. Paste it into a new session of your agent", "Disalin. Tempel di sesi baru agent-mu"));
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
                self.win.checked = false;
                self.flash(l(en, "Checking…", "Mengecek…"));
            }
            WinAction::ShowIsland => {
                self.bring_back();
                self.island.expanded = true;
                self.activate();
            }
            WinAction::ReplayTour => {
                self.island.tour = Some(0);
                self.bring_back();
            }
            WinAction::TransferToggle => {
                let on = self.server.is_none();
                self.set_transfer(on);
            }
            WinAction::CityMode(world) => {
                self.win.world_mode = world;
                self.win.scroll = 0;
            }
            WinAction::PlacePick(i) => {
                if let sw::Found::Some(f) = &self.win.found {
                    if let Some(p) = f.get(i).cloned() {
                        self.choose_place(p);
                    }
                }
            }
            WinAction::PlaceUse(k) => {
                self.island.cfg.city = k;
                self.places_changed();
            }
            WinAction::PlaceDelete(k) => {
                if self.win.world_mode {
                    self.island.cfg.clocks.retain(|p| p.key != k);
                } else {
                    self.island.cfg.remove_place(&k);
                }
                self.win.scroll = 0;
                self.places_changed();
            }
            WinAction::PlaceClear => {
                self.win.query.clear();
                self.query_changed();
            }
            WinAction::Locate => {
                if !std::mem::replace(&mut self.win.locating, true) {
                    self.spawn(move || Job::Located(locate::here(en)));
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
            WinAction::AgentDisconnect(k) => self.change_agent(k, false),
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
            WinAction::Tone(t) => {
                self.island.cfg.tone = t.into();
                self.island.chime = true;
                self.save();
            }
            WinAction::Snooze(m) => {
                self.island.cfg.snooze_minutes = m;
                self.save();
            }
            WinAction::TodoDaily => self.win.input_daily = !self.win.input_daily,
            WinAction::TodoAdd => self.add_typed_todo(),
            WinAction::TodoToggle(id) => {
                self.day.toggle(id);
                self.day_changed();
            }
            WinAction::TodoDelete(id) => {
                self.win.deleted = self.day.todos.iter().find(|t| t.id == id).cloned();
                self.day.remove(id);
                self.day_changed();
                self.flash(l(en, "Item deleted", "Tugas dihapus"));
                // Leave time to change one's mind.
                unsafe { SetTimer(self.settings, 9, 6000, None) };
            }
            WinAction::TodoUndo => {
                if let Some(t) = self.win.deleted.take() {
                    self.day.todos.push(t);
                    self.day_changed();
                }
                self.win.note.clear();
            }
        }
        self.win.voice_ready = self.voice.ready(&self.island.cfg.voice_model);
        d
    }

    /// The text field of the open page.
    fn field(&mut self) -> Option<&mut String> {
        match self.win.page {
            sw::Page::Todo => Some(&mut self.win.input),
            sw::Page::Today => Some(&mut self.win.query),
            _ => None,
        }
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
        if self.win.note != note {
            self.win.deleted = self.win.deleted.take().filter(|_| note.contains("delet") || note.contains("dihapus"));
        }
        self.win.note = note.to_string();
        unsafe {
            // Long enough to read: at least 2 seconds, more for long notes.
            SetTimer(self.settings, 9, (1500 + note.chars().count() as u32 * 55).max(2000), None);
        }
        self.refresh_window();
    }

    fn window_dark(&self) -> bool {
        match self.island.cfg.theme.as_str() {
            "light" => false,
            "dark" => true,
            _ => system::apps_dark(),
        }
    }

    /// Gives the settings window's title bar the colour of its content.
    fn paint_frame(&mut self) {
        use windows_sys::Win32::Graphics::Dwm::{DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
        self.win.dark = self.window_dark();
        if self.settings.is_null() {
            return;
        }
        let p = sw::palette(self.win.dark);
        let rgb = |c: crate::gfx::Color| c.0 as u32 | (c.1 as u32) << 8 | (c.2 as u32) << 16;
        for (attr, v) in [(DWMWA_USE_IMMERSIVE_DARK_MODE, self.win.dark as u32), (DWMWA_CAPTION_COLOR, rgb(p.side)), (DWMWA_TEXT_COLOR, rgb(p.ink))] {
            unsafe { DwmSetWindowAttribute(self.settings, attr as u32, &v as *const u32 as *const _, 4) };
        }
        self.refresh_window();
    }

    fn win_hit(&self, lp: LPARAM) -> Option<WinAction> {
        let (x, y) = lp_xy(lp);
        let (x, y) = (x as f32 / self.win_scale, y as f32 / self.win_scale);
        self.win_hits.iter().rev().find(|(h, _)| x >= h.x && x <= h.x + h.w && y >= h.y && y <= h.y + h.h).map(|(_, a)| a.clone())
    }

    /// The scale at which the settings window fits the screen it opens on.
    fn fit_scale(work: &RECT, dpi: f32) -> f32 {
        let (w, h) = ((work.right - work.left) as f32, (work.bottom - work.top) as f32);
        dpi.min(w / (sw::W + 24.0)).min(h / (sw::H + 44.0)).max(0.6)
    }
}

fn forget_files(files: &[PathBuf]) {
    for f in files {
        let _ = std::fs::remove_file(f);
    }
}

/// The next control for the Tab key, going round.
fn next_focus(at: Option<usize>, n: usize, back: bool) -> Option<usize> {
    if n == 0 {
        return None;
    }
    Some(match (at, back) {
        (None, false) => 0,
        (None, true) => n - 1,
        (Some(i), false) => (i + 1) % n,
        (Some(i), true) => (i + n - 1) % n,
    })
}

fn set_cursor(id: windows_sys::core::PCWSTR) {
    unsafe { SetCursor(LoadCursorW(std::ptr::null_mut(), id)) };
}

/// The codex.exe the person chose, or else one found on this PC.
fn codex_path(dir: &std::path::Path) -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("WISP_CODEX_EXE") {
        return Some(p.into());
    }
    std::fs::read_to_string(dir.join("codex-path.txt"))
        .ok()
        .map(|s| PathBuf::from(s.trim()))
        .filter(|p| p.is_file())
        .or_else(|| crate::agents::Home::from_env().and_then(|h| crate::agents::find_codex(&h, std::env::var_os("PATH").as_deref())))
}

fn claude_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("WISP_CLAUDE_EXE") {
        return Some(p.into());
    }
    crate::agents::Home::from_env().and_then(|h| crate::agents::find_claude(&h, std::env::var_os("PATH").as_deref()))
}

fn agent_connect(k: crate::agents::Kind, en: bool) -> Result<String, String> {
    use crate::agents::{self as ag, Kind};
    let h = ag::Home::from_env().ok_or("No user folder")?;
    let exe = util::exe_path().display().to_string();
    if k != Kind::ClaudeCode {
        ag::connect_file(k, &h, &exe)?;
        return Ok(l(en, "Restart it to load Wisp's tools.", "Buka ulang agar alat Wisp dimuat.").into());
    }
    let agent = ag::detect(&h).into_iter().find(|a| a.kind == k);
    if !agent.is_some_and(|a| a.mcp) {
        run_claude(&ag::claude_cli_args(true, &exe)).map_err(|e| format!("{} {e}", l(en, "Claude Code's command did not run:", "Perintah Claude Code gagal:")))?;
    }
    match ag::connect_status_line(&h, &exe) {
        Ok(_) => Ok(String::new()),
        Err(_) if ag::claude_has_foreign_status_line(&h) => Ok(l(en, "Your own status line was kept.", "Status line milikmu tetap dipakai.").into()),
        Err(e) => Ok(e),
    }
}

fn agent_disconnect(k: crate::agents::Kind) -> Result<(), String> {
    use crate::agents::{self as ag, Kind};
    let h = ag::Home::from_env().ok_or("No user folder")?;
    if k == Kind::ClaudeCode {
        let _ = ag::disconnect_status_line(&h);
        run_claude(&ag::claude_cli_args(false, ""))
    } else {
        ag::disconnect_file(k, &h)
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
    let old = setup::set_aside(&exe).map_err(|e| format!("Could not replace wisp.exe: {e}"))?;
    if let Err(e) = std::fs::rename(&new, &exe) {
        let _ = std::fs::rename(&old, &exe);
        return Err(format!("Could not replace wisp.exe: {e}"));
    }
    Ok(exe)
}

/// Runs Claude Code's own command line tool without a console window.
fn run_claude(args: &[String]) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let done = |out: std::io::Result<std::process::Output>| -> Result<(), String> {
        let out = out.map_err(|e| e.to_string())?;
        if out.status.success() {
            return Ok(());
        }
        let msg = String::from_utf8_lossy(&out.stderr).lines().chain(String::from_utf8_lossy(&out.stdout).lines()).next().unwrap_or("").to_string();
        Err(if msg.is_empty() { format!("claude exited with {}", out.status) } else { msg })
    };
    if let Some(exe) = claude_path() {
        return done(std::process::Command::new(exe).args(args).creation_flags(0x0800_0000).output());
    }
    // Older npm installs only have a claude.cmd on PATH.
    let tool = "claude";
    let mut line = String::from(tool);
    for a in args {
        if a.contains(' ') || a.is_empty() {
            line.push_str(&format!(" \"{a}\""));
        } else {
            line.push(' ');
            line.push_str(a);
        }
    }
    done(std::process::Command::new("cmd.exe").args(["/d", "/c"]).raw_arg(&line).creation_flags(0x0800_0000).output())
}

/// The person is in this window and at the PC.
fn looking_at(window: usize) -> bool {
    window != 0 && unsafe { GetForegroundWindow() } as usize == window && system::idle_for() < 60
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
            let (shown, transfer) = with_app(|a| (a.visible && !a.manual_peek, a.server.is_some())).unwrap_or((true, false));
            let items = [
                (1u32, if shown { l(en, "Hide island", "Sembunyikan island") } else { l(en, "Show island", "Tampilkan island") }, false),
                (2, l(en, "Settings…", "Pengaturan…"), false),
                (3, l(en, "Phone transfer", "Transfer HP"), transfer),
                (0, "", false),
                (4, l(en, "Quit Wisp", "Keluar"), false),
            ];
            let id = shell::popup(with_app(|a| a.hwnd).unwrap_or(hwnd), &items);
            match id {
                1 => {
                    with_app(|a| if shown { a.hide_away() } else { a.bring_back() });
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
                format!("Let {what} use Wisp?\n\n{desc}\n\nTurn the switch off to undo this. Wisp never reads sign-in files.")
            } else {
                format!("Izinkan {what} memakai Wisp?\n\n{desc}\n\nMatikan sakelarnya untuk membatalkan. Wisp tidak pernah membaca file login.")
            };
            let (t, title) = (wide(&text), wide("Wisp"));
            let yes = unsafe { MessageBoxW(hwnd, t.as_ptr(), title.as_ptr(), MB_YESNO | MB_ICONQUESTION) } == IDYES;
            if yes {
                with_app(|a| a.change_agent(k, true));
            }
        }
        Deferred::DragOut(what) => {
            let h = with_app(|a| a.hwnd as usize).unwrap_or(0);
            dragdrop::drag_out(h, what);
        }
        Deferred::PickShelfFile => {
            if let Some(p) = shell::open_file(hwnd, l(en, "Choose a file for the shelf", "Pilih file untuk rak"), &[("All files", "*.*")]) {
                with_app(|a| {
                    a.shelf.lock().unwrap_or_else(|e| e.into_inner()).add_file(&p, false);
                    a.sync_shelf();
                });
            }
        }
        Deferred::PickCodex => {
            if let Some(p) = shell::open_file(hwnd, l(en, "Choose codex.exe", "Pilih codex.exe"), &[("codex.exe", "codex.exe"), ("Programs", "*.exe")]) {
                with_app(|a| {
                    let _ = std::fs::write(a.dir.join("codex-path.txt"), p.display().to_string());
                    a.sync_quota(crate::live::CODEX);
                    a.refresh_agents();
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
                        a.watch_clipboard();
                        a.watch_banners();
                        a.update_monitor();
                        a.update_clock();
                        a.refresh_day();
                        a.pulse_changed();
                        shell::set_autostart(a.island.cfg.autostart, &util::exe_path());
                        a.island.autostart = a.island.cfg.autostart;
                        a.paint_frame();
                        a.dirty = true;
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
                    a.flash(if ok { l(a.island.en(), "Settings exported", "Pengaturan diekspor") } else { l(a.island.en(), "The file could not be written there", "File tidak bisa ditulis di sana") });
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
        let dpi = surface::dpi_for_rect(&mon);
        let s = App::fit_scale(&work, dpi);
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let mut r = RECT { left: 0, top: 0, right: (sw::W * s) as i32, bottom: (sw::H * s) as i32 };
        AdjustWindowRectExForDpi(&mut r, style, 0, 0, (dpi * 96.0) as u32);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let x = work.left + ((work.right - work.left) - w) / 2;
        let y = work.top + ((work.bottom - work.top) - h) / 2;
        let c = wide(CLASS_SETTINGS);
        let t = wide(with_app(|a| l(a.island.en(), "Wisp Settings", "Pengaturan Wisp")).unwrap_or("Wisp"));
        let hwnd = CreateWindowExW(0, c.as_ptr(), t.as_ptr(), style, x, y, w, h, std::ptr::null_mut(), std::ptr::null_mut(), GetModuleHandleW(std::ptr::null()), std::ptr::null());
        with_app(|a| {
            a.settings = hwnd;
            a.win_scale = s;
            a.win.voice_ready = a.voice.ready(&a.island.cfg.voice_model);
            a.win.monitors = a.island.monitors;
            a.paint_frame();
            a.refresh_agents();
        });
        ShowWindow(hwnd, SW_SHOWNORMAL);
        SetForegroundWindow(hwnd);
    }
}

fn lp_xy(l: LPARAM) -> (i32, i32) {
    ((l & 0xFFFF) as i16 as i32, ((l >> 16) & 0xFFFF) as i16 as i32)
}

unsafe extern "system" fn island_proc(hwnd: HWND, msg: u32, w: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == taskbar_made() {
        // Explorer started again and forgot every icon.
        shell::tray_add(hwnd, APP_TRAY, "Wisp");
        with_app(|a| a.dirty = true);
        return 0;
    }
    let mut deferred = None;
    let handled = match msg {
        WM_MOUSEMOVE => with_app(|a| {
            if !a.tracking {
                let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                unsafe { TrackMouseEvent(&mut t) };
                a.tracking = true;
                // Touching the thin line brings the whole island back.
                if std::mem::take(&mut a.manual_peek) {
                    a.island.peek = false;
                    a.dirty = true;
                }
            }
            let (x, y) = lp_xy(lp);
            a.island.hover = Some((x as f32 / a.scale, y as f32 / a.scale));
            if a.island.scrub.is_some() {
                a.island.scrub = a.scrub_at(x as f32 / a.scale);
                a.dirty = true;
            }
            if a.turning {
                a.turn_volume(x as f32 / a.scale);
            } else if w & 1 != 0 {
                deferred = a.drag_from(x as f32 / a.scale, y as f32 / a.scale);
            }
            let hot = a.hit_at(a.island.hover);
            a.dirty |= hot != a.hot;
            a.hot = hot;
        }),
        WM_MOUSELEAVE => with_app(|a| {
            a.tracking = false;
            a.island.hover = None;
            a.dirty |= a.hot.take().is_some();
        }),
        WM_LBUTTONDOWN => with_app(|a| {
            let (x, y) = lp_xy(lp);
            a.mouse_down(x as f32 / a.scale, y as f32 / a.scale);
        }),
        WM_LBUTTONUP => with_app(|a| {
            let (x, y) = lp_xy(lp);
            deferred = a.mouse_up(x as f32 / a.scale, y as f32 / a.scale);
        }),
        WM_KEYDOWN => with_app(|a| deferred = a.key(w as u16)),
        WM_CHAR => with_app(|a| a.typed(w as u32)),
        WM_MOUSEWHEEL => with_app(|a| a.wheel(((w >> 16) & 0xFFFF) as i16 > 0)),
        WM_CLIPBOARDUPDATE => with_app(|a| {
            a.clip_tries = 6;
            unsafe { SetTimer(hwnd, TIMER_CLIP, 50, None) };
        }),
        WM_TIMER if w == TIMER_CITY => {
            unsafe { KillTimer(hwnd, TIMER_CITY) };
            with_app(|a| a.search_places())
        }
        WM_TIMER if w == TIMER_CLIP => {
            unsafe { KillTimer(hwnd, TIMER_CLIP) };
            with_app(|a| a.read_clipboard())
        }
        WM_SETCURSOR => {
            let hot = with_app(|a| a.hot.is_some()).unwrap_or(false);
            set_cursor(if hot { IDC_HAND } else { IDC_ARROW });
            return 1;
        }
        WM_LBUTTONDBLCLK => with_app(|a| {
            // The second press of a quick double click counts like the first.
            let (x, y) = lp_xy(lp);
            a.mouse_down(x as f32 / a.scale, y as f32 / a.scale);
            if !a.island.expanded {
                a.down = None;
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
            let expanded = with_app(|a| {
                a.note_front();
                a.island.expanded
            })
            .unwrap_or(false);
            return if expanded { MA_ACTIVATE as LRESULT } else { MA_NOACTIVATE as LRESULT };
        }
        WM_ACTIVATE => with_app(|a| {
            if (w & 0xFFFF) as u32 == WA_INACTIVE && a.island.expanded {
                a.island.expanded = false;
                a.island.focus_at = None;
                a.island.scrub = None;
                a.turning = false;
                a.down = None;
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
            if redraw {
                a.update_clock();
                a.dirty = true;
            }
        }),
        WM_HOTKEY => with_app(|a| {
            if w as i32 == HOTKEY_VOICE {
                voice::mask_alt();
                a.voice_press(false);
            } else if w as i32 == HOTKEY_CANCEL {
                a.voice.cancel();
            } else if w as i32 == HOTKEY_CLIP {
                voice::mask_alt();
                a.open_clips();
            } else if w as i32 == HOTKEY_TOGGLE {
                a.toggle_island();
            }
        }),
        APP_MEDIA => with_app(|a| {
            a.on_media();
            a.dirty = true;
        }),
        APP_VOLUME => with_app(|a| {
            if let Some(v) = a.audio.take_volume() {
                let new = Some((v.pct, v.muted));
                // Windows also reports a level that stayed the same, for
                // example when an app starts to play.
                let key = || [VK_VOLUME_UP, VK_VOLUME_DOWN, VK_VOLUME_MUTE].iter().any(|k| unsafe { GetAsyncKeyState(*k as i32) } < 0);
                if a.island.volume.replace((v.pct, v.muted)) == new && !key() {
                    return;
                }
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
                a.island.volume = a.audio.volume();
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
        APP_TOGGLE => with_app(|a| a.toggle_island()),
        APP_SHOW => with_app(|a| a.bring_back()),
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
                    a.bring_back();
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
            let feed = a.downloads.lock().map(|mut d| watch::Feed { live: d.live.clone(), done: std::mem::take(&mut d.done) }).unwrap_or_default();
            a.island.downloads = feed.live;
            for (path, size) in feed.done {
                a.island.downloaded(path, size);
            }
            a.dirty = true;
        }),
        APP_PRIVACY => with_app(|a| {
            a.island.privacy = a.privacy.lock().map(|p| *p).unwrap_or_default();
            a.dirty = true;
        }),
        APP_BANNERS => with_app(|a| a.on_banners()),
        APP_VOICE => with_app(|a| a.on_voice()),
        APP_AGENTS => with_app(|a| {
            a.on_agents();
            a.dirty = true;
        }),
        APP_JOBS => with_app(|a| {
            a.on_jobs();
            a.dirty = true;
        }),
        APP_TRANSFER => with_app(|a| {
            a.sync_shelf();
            a.on_jobs();
            a.dirty = true;
        }),
        WM_POWERBROADCAST => with_app(|a| {
            match w as u32 {
                PBT_APMPOWERSTATUSCHANGE => {
                    let now = system::battery();
                    a.island.stats.battery = now;
                    if let Some((pct, charging)) = now {
                        // The charge itself changes all the time; only the
                        // charger coming or going is news.
                        if a.plugged.replace(charging).is_some_and(|was| was != charging) {
                            a.screen_changes_itself();
                            a.island.show_hud(Hud::Battery { pct, charging });
                            a.dirty = true;
                        }
                    }
                }
                PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND => {
                    a.screen_changes_itself();
                    a.dirty = true;
                }
                PBT_POWERSETTINGCHANGE => {
                    let data = unsafe { &*(lp as *const POWERBROADCAST_SETTING) };
                    let is = |g: &windows_sys::core::GUID| (g.data1, g.data2, g.data3, g.data4) == (data.PowerSetting.data1, data.PowerSetting.data2, data.PowerSetting.data3, data.PowerSetting.data4);
                    if is(&GUID_DISPLAY_STATE) {
                        // Off, on or dimmed.
                        a.screen_changes_itself();
                        a.dirty = true;
                    } else if is(&GUID_BRIGHTNESS) && data.DataLength >= 4 {
                        let pct = unsafe { std::ptr::read_unaligned(data.Data.as_ptr() as *const u32) }.min(100) as u8;
                        if a.dimmer.news(pct, system::panel_brightness(), clock()) {
                            a.island.show_hud(Hud::Brightness { pct });
                            a.dirty = true;
                        }
                    }
                }
                _ => {}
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
                x >= b.x - 2.0 && x <= b.x + b.w + 2.0 && y >= b.y - 2.0 && y <= b.y + b.h + 2.0 || a.hit_at(Some((x, y))).is_some()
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
                    surface::blit(dc, &pm);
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
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            with_app(|a| {
                a.win_down = a.win_hit(lp);
                a.win.pressed = true;
                a.win.focus_at = None;
            });
            unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
        }
        WM_SETCURSOR if (lp & 0xFFFF) as u32 == HTCLIENT => {
            let kind = with_app(|a| {
                let p = a.win.hover?;
                if sw::in_input(a.win.page, p) {
                    return Some(IDC_IBEAM);
                }
                a.win_hits.iter().any(|(h, _)| p.0 >= h.x && p.0 <= h.x + h.w && p.1 >= h.y && p.1 <= h.y + h.h).then_some(IDC_HAND)
            });
            set_cursor(kind.flatten().unwrap_or(IDC_ARROW));
            return 1;
        }
        WM_LBUTTONUP => {
            with_app(|a| {
                a.win.pressed = false;
                let down = a.win_down.take();
                if let Some(act) = a.win_hit(lp).filter(|x| Some(x) == down.as_ref()) {
                    deferred = a.win_action(act);
                    a.dirty = true;
                }
            });
            unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
        }
        WM_KEYDOWN if w as u16 == VK_TAB => {
            let back = unsafe { GetKeyState(VK_SHIFT as i32) } < 0;
            with_app(|a| {
                a.win.focus_at = next_focus(a.win.focus_at, a.win_hits.len(), back);
                a.refresh_window();
            });
            return 0;
        }
        WM_CHAR if (w == 13 || w == 32) && with_app(|a| a.win.focus_at.is_some()).unwrap_or(false) => {
            with_app(|a| {
                if let Some((_, act)) = a.win.focus_at.and_then(|i| a.win_hits.get(i)).cloned() {
                    deferred = a.win_action(act);
                    a.dirty = true;
                    a.refresh_window();
                }
            });
        }
        WM_KEYDOWN if matches!(w as u16, VK_ESCAPE | VK_UP | VK_DOWN) => {
            let close = with_app(|a| {
                let typing = a.field().is_some_and(|f| !f.is_empty());
                match w as u16 {
                    // The first Esc clears what is being typed.
                    VK_ESCAPE => return !typing,
                    k => {
                        let i = sw::PAGES.iter().position(|p| *p == a.win.page).unwrap_or(0);
                        let n = sw::PAGES.len();
                        let next = if k == VK_DOWN { (i + 1) % n } else { (i + n - 1) % n };
                        a.win_action(WinAction::Page(sw::PAGES[next]));
                        a.win.focus_at = None;
                        a.refresh_window();
                    }
                }
                false
            });
            if close == Some(true) {
                unsafe { DestroyWindow(hwnd) };
                return 0;
            }
        }
        WM_MOUSEWHEEL => {
            with_app(|a| {
                let up = ((w >> 16) & 0xFFFF) as i16 > 0;
                let max = match a.win.page {
                    sw::Page::Todo => a.win.todos.len().saturating_sub(sw::TODO_ROWS),
                    sw::Page::Today => {
                        let n = match &a.win.found {
                            sw::Found::Some(f) if !a.win.query.trim().is_empty() => f.len(),
                            _ if !a.win.query.trim().is_empty() => 0,
                            _ if a.win.world_mode => a.island.cfg.clocks.len(),
                            _ => a.island.cfg.places.len(),
                        };
                        n.saturating_sub(sw::PLACE_ROWS)
                    }
                    _ => 0,
                };
                a.win.scroll = if up { a.win.scroll.saturating_sub(1) } else { (a.win.scroll + 1).min(max) };
                a.refresh_window();
            });
            return 0;
        }
        WM_SETTINGCHANGE => {
            with_app(|a| {
                if a.window_dark() != a.win.dark {
                    a.paint_frame();
                }
            });
        }
        WM_CHAR => {
            let typed = with_app(|a| {
                let page = a.win.page;
                let limit = if page == sw::Page::Todo { 120 } else { 60 };
                let Some(field) = a.field() else { return false };
                let before = field.clone();
                match w as u32 {
                    8 => {
                        field.pop();
                    }
                    13 if page == sw::Page::Todo => a.add_typed_todo(),
                    // Enter takes the first place that was found.
                    13 => deferred = a.win_action(WinAction::PlacePick(0)),
                    22 => {
                        // Ctrl+V, on one line.
                        let t = util::clipboard_text(hwnd).unwrap_or_default();
                        let room = limit - field.chars().count().min(limit);
                        field.extend(t.trim().chars().map(|c| if c.is_control() { ' ' } else { c }).take(room));
                    }
                    27 => field.clear(),
                    c if c >= 32 => {
                        if let Some(ch) = char::from_u32(c).filter(|_| field.chars().count() < limit) {
                            field.push(ch);
                        }
                    }
                    _ => {}
                }
                a.win.focus_at = None;
                if page == sw::Page::Today && a.win.query != before && w != 13 {
                    a.query_changed();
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
            with_app(|a| {
                a.win.note.clear();
                a.win.deleted = None;
            });
            unsafe {
                KillTimer(hwnd, 9);
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            return 0;
        }
        WM_DPICHANGED => {
            let r = unsafe { &*(lp as *const RECT) };
            unsafe {
                SetWindowPos(hwnd, std::ptr::null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                let mut c: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut c);
                with_app(|a| {
                    a.win_scale = ((c.right as f32) / sw::W).min(c.bottom as f32 / sw::H).max(0.5);
                    a.refresh_window();
                });
            }
            return 0;
        }
        WM_DESTROY => {
            with_app(|a| {
                a.settings = std::ptr::null_mut();
                a.win_hits = Vec::new();
                a.trim = true;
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
