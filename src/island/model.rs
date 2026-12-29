//! Everything the island shows, independent of Windows. The host feeds
//! events in, calls `tick`, renders, and runs the `Effect`s that come back.

use std::collections::VecDeque;

use crate::anim::Spring;
use crate::config::{Settings, Shape};
use crate::gfx::{Color, Picture};
use crate::lyrics::{Candidate, Line};
use crate::pulse::Snapshot;
use crate::theme;

#[derive(Default)]
pub struct Media {
    pub available: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub app: String,
    pub playing: bool,
    pub position: f64,
    pub duration: f64,
    /// Island clock time (seconds) when `position` was read.
    pub read_at: f64,
    pub art: Option<Picture>,
    pub accent: Option<Color>,
    /// Colours of the cover's left and right side.
    pub wash: Option<(Color, Color)>,
    pub can_seek: bool,
    /// When playback stopped; a paused song leaves the closed island after a while.
    pub paused_at: f64,
    /// Until then a position just chosen by the person beats what the player
    /// reports, because players answer a jump with a delay.
    pub hold_until: f64,
    /// Players Windows knows of; with more than one the person can switch.
    pub players: usize,
    /// How much faster than normal it plays; 0 is normal speed.
    pub faster: f64,
}

/// How long a paused song stays in the closed island, in seconds.
pub const PAUSED_FOR: f64 = 30.0;
/// How long the mouse rests before the idle island shows more.
const GLANCE_AFTER: f64 = 0.28;
/// Something that just began leads the closed island for this long, then it
/// makes room for what is watched all the time.
const LEAD_FOR: f64 = 4.0;
/// The timer takes the lead again for its last seconds.
const LAST_CALL: f64 = 60.0;
/// Size of a bubble beside the island, and the space before it.
pub const BUBBLE: f32 = 34.0;
pub const BUBBLE_GAP: f32 = 7.0;
/// An activity without news for this long is over.
const ACTIVITY_FOR: f64 = 20.0 * 60.0;

impl Media {
    pub fn position_now(&self, now: f64) -> f64 {
        let p = if self.playing { self.position + (now - self.read_at) * (1.0 + self.faster) } else { self.position };
        if self.duration > 0.0 { p.clamp(0.0, self.duration) } else { p.max(0.0) }
    }
    /// Takes a position the player reported. Small differences come from the
    /// player's coarse clock and would make the bar and lyrics jump, so they
    /// are only taken over in part: a real one is gone after a few reports.
    pub fn sync_position(&mut self, reported: f64, now: f64, force: bool) {
        let here = self.position_now(now);
        let off = reported - here;
        if !force && now < self.hold_until {
            return;
        }
        self.position = if force || off.abs() >= 0.4 { reported } else { here + off * 0.35 };
        self.read_at = now;
    }
    pub fn set_rate(&mut self, rate: f64, now: f64) {
        if (self.faster - (rate - 1.0)).abs() > 0.001 {
            self.position = self.position_now(now);
            self.read_at = now;
            self.faster = rate - 1.0;
        }
    }
    pub fn set_playing(&mut self, on: bool, now: f64) {
        if self.playing != on {
            self.position = self.position_now(now);
            self.read_at = now;
            self.playing = on;
            self.paused_at = now;
        }
    }
    pub fn accent(&self) -> Color {
        self.accent.unwrap_or(theme::MINT)
    }
}

#[derive(Default)]
pub struct Lyrics {
    #[allow(dead_code)]
    pub key: String,
    pub lines: Vec<Line>,
    pub translated: Vec<String>,
    pub candidates: Vec<Candidate>,
    pub chosen: usize,
    pub offset: f64,
    pub loading: bool,
    pub missing: bool,
}

/// Tells a brightness the person set from one that Windows reports for other
/// reasons: the charger, the dimming of an idle screen, waking up, or a
/// driver that repeats itself.
#[derive(Default)]
pub struct Dimmer {
    known: Option<u8>,
    quiet_until: f64,
}

impl Dimmer {
    /// Windows is about to change the screen by itself.
    pub fn quiet(&mut self, now: f64) {
        self.quiet_until = now + 4.0;
    }

    /// Whether a reported level is news. `real` is what the screen itself says
    /// it is set to, on battery and on power, when it can be asked.
    pub fn news(&mut self, pct: u8, real: Option<(u8, u8)>, now: f64) -> bool {
        if real.is_some_and(|(a, b)| pct != a && pct != b) {
            return false;
        }
        let old = self.known.replace(pct);
        old.is_some_and(|o| o != pct) && now >= self.quiet_until
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Hud {
    Volume { pct: u8, muted: bool },
    Brightness { pct: u8 },
    Battery { pct: u8, charging: bool },
    Device { name: String, kind: DeviceKind, battery: Option<u8> },
    Mic { muted: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceKind {
    Speaker,
    Headphones,
    Bluetooth,
    Display,
}

#[derive(Clone, Debug)]
pub struct Activity {
    pub title: String,
    pub detail: Option<String>,
    pub progress: Option<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    File,
    Agent,
    Claude,
    Codex,
    Gemini,
    Cursor,
    Voice,
    Download,
    Warn,
    Done,
}

impl ToastKind {
    /// The kind that shows the logo of the agent with this name.
    pub fn of(name: &str) -> Self {
        let n = name.to_lowercase();
        [("claude", Self::Claude), ("codex", Self::Codex), ("gemini", Self::Gemini), ("cursor", Self::Cursor)]
            .into_iter()
            .find(|(k, _)| n.contains(k))
            .map_or(Self::Agent, |(_, kind)| kind)
    }
}

/// The icon of the app a banner came from.
pub type AppIcon = std::sync::Arc<Picture>;

#[derive(Clone)]
pub struct Toast {
    pub kind: ToastKind,
    pub title: String,
    pub body: String,
    pub until: f64,
    /// The section a click leads to.
    pub go: Option<Tab>,
    /// The file a click shows in its folder.
    pub file: Option<std::path::PathBuf>,
    pub icon: Option<AppIcon>,
    /// The agent session a click opens; empty for the list of them.
    pub session: Option<String>,
}

impl Toast {
    /// The text needs a second line.
    pub fn long(&self) -> bool {
        self.body.chars().count() > 46
    }

    /// Long enough to read.
    fn shown_for(&self) -> f64 {
        if self.long() { 6.0 } else { 3.6 }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Download {
    pub name: String,
    pub bytes: u64,
    pub speed: f64,
    /// Nothing came in for a few seconds.
    pub paused: bool,
}

#[derive(Clone)]
pub struct Notice {
    pub at: u64,
    pub kind: ToastKind,
    pub title: String,
    pub body: String,
    /// The section a click leads to.
    pub go: Option<Tab>,
    /// The file a click shows in its folder.
    pub file: Option<std::path::PathBuf>,
    pub icon: Option<AppIcon>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Phase {
    #[default]
    Work,
    Break,
}

#[derive(Clone, Debug, Default)]
pub struct Focus {
    pub running: bool,
    pub phase: Phase,
    /// Seconds left when paused, or the planned length before start.
    pub left: f64,
    pub ends_at: f64,
    pub total: f64,
    pub rounds: u32,
}

impl Focus {
    pub fn remaining(&self, now: f64) -> f64 {
        if self.running { (self.ends_at - now).max(0.0) } else { self.left }
    }
    pub fn active(&self) -> bool {
        self.running || (self.left > 0.0 && self.left < self.total)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub cpu: f32,
    pub ram_pct: f32,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub own_mb: f32,
    pub ping_ms: Option<u32>,
    pub ping_running: bool,
    /// The last ping got no answer.
    pub ping_failed: bool,
    pub battery: Option<(u8, bool)>,
    pub uptime_h: f32,
    /// Bytes per second.
    pub net_down: f32,
    pub net_up: f32,
    /// Free and whole size of the Windows disk in GB.
    pub disk: (f32, f32),
}

#[derive(Clone, Debug, PartialEq, Default)]
pub enum Voice {
    #[default]
    Idle,
    Preparing(u8),
    Listening { level: f32, since: f64 },
    Transcribing,
    /// The model was downloaded and voice typing can be used.
    Ready,
    /// `typed` is false when no window could take the text.
    Done { text: String, typed: bool },
    Failed(String),
}

#[derive(Clone, Debug, Default)]
pub struct AudioOut {
    pub id: String,
    pub name: String,
    pub kind: Option<DeviceKind>,
    pub default: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ShelfItem {
    pub id: String,
    pub name: String,
    pub size: u64,
    pub from_phone: bool,
    pub note: bool,
    #[allow(dead_code)]
    pub at: u64,
}

#[derive(Clone, Debug, Default)]
pub struct TransferView {
    pub running: bool,
    pub url: String,
    pub qr: Vec<Vec<bool>>,
    pub hotspot: Option<(String, String)>,
    pub items: Vec<ShelfItem>,
    /// The hotspot is starting.
    pub hotspot_busy: bool,
    pub phones: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Music,
    Today,
    Inbox,
    Clip,
    Transfer,
    Focus,
    Agent,
    Controls,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    Lyrics,
    Translate,
    ClockDate,
    Downloads,
    Compact,
    HideFullscreen,
    Notifications,
    Autostart,
    Hud,
    PrivacyDots,
    Voice,
    VoiceStop,
    Weather,
    SysPill,
    CodexAuto,
    ClaudeAuto,
    AgentDone,
    OnlineCovers,
    Clock24,
    UpdateCheck,
    ReduceMotion,
    FocusAuto,
    FocusSound,
    Clipboard,
    CopyBubble,
    AgentBubble,
    AppBanners,
    WheelVolume,
    AirQuality,
}

/// Something the user clicked.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Expand,
    Collapse,
    Tab(Tab),
    PlayPause,
    Next,
    Prev,
    Seek(f32),
    /// The song's position bar; the host turns a press or drag into `Seek`.
    Scrub,
    SeekBy(f64),
    OffsetLyrics(f64),
    ToggleTranslate,
    NextCandidate,
    /// This line is being sung right now: moves all of them to fit.
    LyricHere(usize),
    FocusStartPause,
    FocusReset,
    FocusMinutes(u32),
    /// Longer or shorter by so many minutes.
    FocusStep(i32),
    BreakStep(i32),
    /// Ends this part of the timer now and goes on to the next one.
    FocusSkip,
    /// Shows another player.
    PlayerNext,
    /// The volume slider; the host turns a press or drag into a level.
    VolumeBar,
    /// Uses something from the clipboard history again.
    ClipUse(u64),
    ClipPin(u64),
    ClipDelete(u64),
    ClipClear,
    ClipFind,
    /// The page of the Today section: day, month or weather.
    DayPage(u8),
    /// Months forward or back in the calendar; 0 returns to this month.
    MonthStep(i32),
    PulseSource(usize),
    PulseMask,
    PulseWatch,
    PulseSync,
    Toggle(Setting),
    /// English when true, Indonesian when false.
    Language(bool),
    Shape(Shape),
    TransferToggle,
    TransferOpenFile(String),
    TransferRemove(String),
    TransferCopyLink,
    TransferAddFile,
    TransferHotspot,
    InboxClear,
    AudioOut(String),
    MicToggle,
    Ping,
    Screenshot,
    Lock,
    Sleep,
    VoiceToggle,
    VoiceCancel,
    /// Brings the window of an agent session to the front.
    AgentOpen(String),
    /// Sessions (0) or quotas (1).
    AgentPage(u8),
    /// Copies the text of a message in the inbox.
    CopyNotice(usize),
    /// Shows the file of an inbox message in its folder.
    RevealNotice(usize),
    /// Shows the Downloads folder.
    OpenDownloads,
    OpenSettings,
    AgentSettings,
    OpenFolder,
    Quit,
    TourNext,
    TourSkip,
    #[allow(dead_code)]
    DismissToast,
    WaterAdd,
    WaterSet(u8),
    TodoToggle(u64),
    TodoEdit,
    /// The next or previous one of the person's cities.
    CityStep(i32),
    /// Choose cities in the settings window.
    CityEdit,
    /// The page of the Focus section: timer or alarm.
    AlarmPage(bool),
    /// The time being set, by so many minutes.
    AlarmStep(i32),
    /// A day of the week on or off, Monday first.
    AlarmDay(u8),
    /// Rings on exactly these days.
    AlarmDays(u8),
    /// Saves the time being set, as a new alarm or over the opened one.
    AlarmAdd,
    /// Opens an alarm to change it.
    AlarmEdit(u64),
    AlarmCancel,
    AlarmToggle(u64),
    AlarmDelete(u64),
    AlarmStop,
    AlarmSnooze,
    /// The settings page with the update button.
    About,
}

/// Work the host performs for the model.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    MediaPlayPause,
    MediaNext,
    MediaPrev,
    MediaSeek(f64),
    MediaPlayer,
    ClipUse(u64),
    /// Pinned things changed; save them.
    ClipSave,
    /// Pictures of the clipboard history that are no longer needed.
    ClipForget(Vec<std::path::PathBuf>),
    ClipWatch,
    AppBanners,
    SaveSettings,
    SaveLyricOffset(f64),
    SaveLyricChoice,
    Translate,
    PulseSync(usize),
    Transfer(bool),
    OpenShelfItem(String),
    RemoveShelfItem(String),
    CopyText(String),
    Reveal(std::path::PathBuf),
    AgentOpen(String),
    OpenDownloads,
    PickFileForShelf,
    Hotspot,
    SetAudioOut(String),
    ToggleMic,
    Ping,
    Screenshot,
    Lock,
    Sleep,
    Voice,
    VoiceCancel,
    /// An agent was turned on or off in Agent Pulse.
    Follow(usize),
    OpenSettings,
    AgentSettings,
    About,
    OpenDataFolder,
    ApplyAutostart(bool),
    Reposition,
    Quit,
    #[allow(dead_code)]
    Notify(String, String),
    Water,
    TodoToggle(u64),
    TodoEdit,
    Weather,
    City,
    CityEdit,
    AlarmSave,
}

#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// What the Today tab shows; the host keeps it up to date.
#[derive(Clone, Debug, Default)]
pub struct DayView {
    pub city: String,
    pub sun: crate::day::Sun,
    /// Local minutes after midnight when the view was refreshed.
    pub now_min: i32,
    /// World clock: city, its time, and its offset from local time in minutes.
    pub clocks: Vec<(String, String, i32)>,
    pub weather: Option<crate::day::Weather>,
    pub water: u8,
    pub todos: Vec<crate::day::Todo>,
    /// The city's date.
    pub date: (i32, u32, u32),
    /// First day of the week in this Windows: 0 for Sunday.
    pub week_start: u32,
}

/// An alarm that rings now, or will again after a snooze.
#[derive(Clone, Debug, PartialEq)]
pub struct Ringing {
    pub at: i32,
    pub label: String,
    /// When it began, or when it rings again.
    pub since: f64,
}

/// The alarm being set on the Alarm page.
#[derive(Clone, Debug)]
pub struct Draft {
    pub at: i32,
    pub days: u8,
    pub label: String,
    /// The alarm that is changed; None makes a new one.
    pub id: Option<u64>,
    /// Digits typed for the time, and when the last one came.
    typed: Option<(String, f64)>,
}

impl Default for Draft {
    fn default() -> Self {
        Self { at: 7 * 60, days: 0, label: String::new(), id: None, typed: None }
    }
}

/// An alarm nobody answers stops after this many seconds.
const RING_FOR: f64 = 120.0;
/// An alarm found this many minutes late, after sleep, no longer rings.
const TOO_LATE: i64 = 10;
/// Rows of the alarm list.
pub const ALARM_ROWS: usize = 4;

/// Something small beside the closed island.
#[derive(Clone, Copy)]
pub struct Bubble {
    pub what: Compact,
    /// 0 hidden inside the island, 1 out.
    pub grow: Spring,
}

pub struct Shapes {
    pub w: Spring,
    pub h: Spring,
    pub r: Spring,
    pub content: Spring,
}

pub struct Island {
    pub cfg: Settings,
    /// The clock the host keeps current, also between frames.
    pub now: f64,
    /// When the animations last moved.
    stepped: f64,
    pub clock: String,
    /// The date in words, for the glance.
    pub date_long: String,
    /// When the mouse came to rest on the island; 0 without a mouse.
    pub hover_at: f64,
    pub date: String,
    pub media: Media,
    pub lyrics: Lyrics,
    pub hud: Option<(Hud, f64)>,
    pub activity: Option<Activity>,
    /// When the activity was last updated.
    pub activity_at: f64,
    pub activity_done: Option<(String, f64)>,
    pub toast: Option<Toast>,
    pub toasts: VecDeque<Toast>,
    pub downloads: Vec<Download>,
    pub inbox: Vec<Notice>,
    pub unread: usize,
    pub focus: Focus,
    pub stats: Stats,
    pub voice: Voice,
    pub outputs: Vec<AudioOut>,
    pub mic_muted: Option<bool>,
    pub privacy: (bool, bool),
    pub transfer: TransferView,
    pub pulse: [Snapshot; 3],
    pub pulse_source: usize,
    /// The person chose a source, so Wisp no longer picks one.
    pub pulse_picked: bool,
    /// Why the last read failed, per source.
    pub pulse_note: [String; 3],
    pub pulse_syncing: [bool; 3],
    /// Open Codex and Claude Code sessions.
    pub agents: Vec<crate::live::Session>,
    /// Sessions that finished and were not looked at since: id and how long
    /// the work took in seconds.
    pub done: Vec<(String, u64)>,
    pub agent_page: u8,
    pub expanded: bool,
    pub tab: Tab,
    pub peek: bool,
    pub hidden_fullscreen: bool,
    pub hover: Option<(f32, f32)>,
    /// The mouse button is down.
    pub pressed: bool,
    /// The hit area chosen with the Tab key.
    pub focus_at: Option<usize>,
    /// Where the song position is being dragged to (0 to 1).
    pub scrub: Option<f32>,
    /// An action waiting for its second press, and until when.
    pub sure: Option<(Action, f64)>,
    /// First row shown in a list that is longer than its panel.
    pub scroll: usize,
    pub tour: Option<u8>,
    pub update: Option<(String, String)>,
    pub autostart: bool,
    pub monitors: usize,
    pub shape: Shapes,
    pub eq_phase: f32,
    pub lyric_anim: Spring,
    pub last_lyric: Option<usize>,
    pub day: DayView,
    /// Right of the island, then left of it.
    pub bubbles: [Bubble; 2],
    /// Since when the timer, the activity and the downloads run.
    began: [Option<f64>; 3],
    pub clips: crate::clip::Clips,
    /// What is searched for in the clipboard history.
    pub clip_query: String,
    /// The row chosen with the arrow keys.
    pub clip_at: usize,
    /// Opened with the shortcut: a click pastes into the app in front.
    pub clip_paste: bool,
    /// Something was just copied; its bubble shows until then.
    pub copied_until: f64,
    /// Files are held over the island.
    pub dropping: Option<usize>,
    pub day_page: u8,
    pub month: i32,
    /// Level (0 to 100) and mute of the default output.
    pub volume: Option<(u8, bool)>,
    /// A timer part ended; the host plays the sound.
    pub chime: bool,
    /// Digits typed for the timer, and when the last one came.
    pub typed: Option<(u32, f64)>,
    /// Local minutes since 1601, as the clock shows them; 0 at the start.
    pub wall: i64,
    pub alarms: Vec<crate::day::Alarm>,
    pub ringing: Option<Ringing>,
    pub snoozed: Option<Ringing>,
    pub draft: Draft,
    /// The Focus section shows the alarms.
    pub on_alarms: bool,
}

pub fn l<'a>(en: bool, english: &'a str, indonesian: &'a str) -> &'a str {
    if en { english } else { indonesian }
}

/// Rows that fit in the lists of the open island.
pub const AGENT_ROWS: usize = 5;
pub const INBOX_ROWS: usize = 5;
pub const CLIP_ROWS: usize = 6;
pub const SHELF_ROWS: usize = 5;

pub const SHADOW_PAD: f32 = 26.0;
pub const EXPANDED_W: f32 = 540.0;

impl Island {
    pub fn new(cfg: Settings) -> Self {
        let tour = (!cfg.tour_done).then_some(0);
        let mut s = Self {
            cfg,
            now: 0.0,
            stepped: 0.0,
            clock: "--:--".into(),
            date_long: String::new(),
            hover_at: 0.0,
            date: String::new(),
            media: Media::default(),
            lyrics: Lyrics::default(),
            hud: None,
            activity: None,
            activity_done: None,
            activity_at: 0.0,
            toast: None,
            toasts: VecDeque::new(),
            downloads: Vec::new(),
            inbox: Vec::new(),
            unread: 0,
            focus: Focus::default(),
            stats: Stats::default(),
            voice: Voice::Idle,
            outputs: Vec::new(),
            mic_muted: None,
            privacy: (false, false),
            transfer: TransferView::default(),
            pulse: Default::default(),
            pulse_source: 1,
            pulse_picked: false,
            pulse_note: Default::default(),
            pulse_syncing: [false; 3],
            agents: Vec::new(),
            done: Vec::new(),
            agent_page: 0,
            expanded: false,
            tab: Tab::Music,
            peek: false,
            hidden_fullscreen: false,
            hover: None,
            pressed: false,
            focus_at: None,
            scrub: None,
            sure: None,
            scroll: 0,
            tour,
            update: None,
            autostart: false,
            monitors: 1,
            shape: Shapes {
                w: Spring::with(120.0, 320.0, 30.0),
                h: Spring::with(34.0, 320.0, 30.0),
                r: Spring::with(17.0, 320.0, 30.0),
                content: Spring::with(1.0, 260.0, 32.0),
            },
            eq_phase: 0.0,
            lyric_anim: Spring::with(1.0, 220.0, 28.0),
            last_lyric: None,
            day: DayView::default(),
            bubbles: [Bubble { what: Compact::Copied, grow: Spring::with(0.0, 300.0, 25.0) }; 2],
            began: [None; 3],
            clips: Default::default(),
            clip_query: String::new(),
            clip_at: 0,
            clip_paste: false,
            copied_until: 0.0,
            dropping: None,
            day_page: 0,
            month: 0,
            volume: None,
            chime: false,
            typed: None,
            wall: 0,
            alarms: Vec::new(),
            ringing: None,
            snoozed: None,
            draft: Draft::default(),
            on_alarms: false,
        };
        s.focus.left = s.cfg.focus_minutes as f64 * 60.0;
        s.focus.total = s.focus.left;
        let (w, h, r) = s.target_size();
        s.shape.w.snap(w);
        s.shape.h.snap(h);
        s.shape.r.snap(r);
        s
    }

    pub fn en(&self) -> bool {
        self.cfg.en()
    }

    /// The idle island opens a little while the mouse rests on it. A mouse
    /// only passing by on its way to a window does not count.
    pub fn glance(&self) -> bool {
        !self.expanded && self.hover.is_some() && self.hover_at > 0.0 && self.now - self.hover_at >= GLANCE_AFTER && self.compact() == Compact::Idle
    }

    /// What the middle of the closed island shows.
    ///
    /// Short things interrupt: a voice, a drop, the tour, a message, a volume
    /// change. Everything that goes on for longer shares the island: one
    /// leads, up to two others wait in bubbles beside it (see `going_on`).
    pub fn compact(&self) -> Compact {
        if self.ringing.is_some() {
            return Compact::Alarm;
        }
        if matches!(self.voice, Voice::Listening { .. } | Voice::Transcribing | Voice::Preparing(_)) {
            return Compact::Voice;
        }
        if self.dropping.is_some() {
            return Compact::Drop;
        }
        if self.tour.is_some() {
            return Compact::Tour;
        }
        if self.toast.as_ref().is_some_and(|t| t.until > self.now) {
            return Compact::Toast;
        }
        if self.hud.as_ref().is_some_and(|(_, until)| *until > self.now) {
            return Compact::Hud;
        }
        match self.going_on()[0] {
            Some(c) => c,
            None if self.peek => Compact::Peek,
            None => Compact::Idle,
        }
    }

    /// Everything that goes on right now, the most fitting for the middle
    /// first:
    ///
    /// 1. A timer in its last minute: it is about to need an answer.
    /// 2. What just began or just ended, for a few seconds.
    /// 3. Playing music: its lyrics change all the time and need the width,
    ///    while a timer or a percentage reads just as well in a bubble.
    /// 4. The timer, then an activity, then a download.
    /// 5. Paused music, and last the pinned quota.
    fn going_on(&self) -> [Option<Compact>; 6] {
        let new = |i: usize| self.began[i].is_some_and(|t| self.now - t < LEAD_FOR);
        let mut found = [(u8::MAX, Compact::Idle); 6];
        let mut n = 0;
        let mut put = |rank: u8, c: Compact| {
            found[n] = (rank, c);
            n += 1;
        };
        if self.focus.running {
            put(if self.focus.remaining(self.now) <= LAST_CALL { 0 } else if new(0) { 1 } else { 5 }, Compact::Focus);
        }
        if self.activity_done.as_ref().is_some_and(|(_, u)| *u > self.now) {
            put(2, Compact::Activity);
        } else if self.activity.is_some() {
            put(if new(1) { 2 } else { 6 }, Compact::Activity);
        }
        if self.cfg.downloads && !self.downloads.is_empty() {
            put(if new(2) { 3 } else { 7 }, Compact::Download);
        }
        let m = &self.media;
        // The slim line over a maximized window stays free of music.
        if m.available && !self.peek {
            if m.playing {
                put(4, Compact::Media);
            } else if !m.title.is_empty() && self.now - m.paused_at < PAUSED_FOR {
                put(8, Compact::Media);
            }
        }
        if !self.peek && self.cfg.pulse_watch.is_some_and(|w| !self.pulse[w].is_empty()) {
            put(9, Compact::Watch);
        }
        found[..n].sort_unstable_by_key(|f| f.0);
        found.map(|(rank, c)| (rank < u8::MAX).then_some(c))
    }

    /// What waits in the bubbles, most important first.
    pub fn beside(&self) -> [Option<Compact>; 2] {
        let lead = self.compact();
        if self.expanded || matches!(lead, Compact::Alarm | Compact::Voice | Compact::Drop | Compact::Tour | Compact::Toast) {
            return [None; 2];
        }
        let copied = (self.now < self.copied_until).then_some(Compact::Copied);
        let agent = (self.cfg.agent_bubble && !self.peek && self.agents.iter().any(|a| self.agent_state(a) != AgentState::Idle)).then_some(Compact::Agent);
        // A quota already says which agent it belongs to.
        let agent = agent.filter(|_| lead != Compact::Watch);
        let rest = self.going_on().into_iter().skip(1);
        let mut all = std::iter::once(copied).chain(rest).chain([agent]).flatten().filter(|_| !self.peek || copied.is_some());
        [all.next(), all.next()]
    }

    /// Moves the bubbles; one that stays keeps its side.
    fn move_bubbles(&mut self, dt: f32) -> bool {
        let want = self.beside();
        let kept = |b: &Bubble| b.grow.target == 1.0 && want.contains(&Some(b.what));
        let keep = [kept(&self.bubbles[0]), kept(&self.bubbles[1])];
        let taken = [0, 1].map(|i| keep[i].then_some(self.bubbles[i].what));
        let mut new = want.into_iter().flatten().filter(|w| !taken.contains(&Some(*w)));
        let mut moving = false;
        for (b, keep) in self.bubbles.iter_mut().zip(keep) {
            if !keep {
                match new.next() {
                    Some(w) => {
                        b.what = w;
                        // Another thing on the same side pops out again.
                        b.grow.value = b.grow.value.min(0.6);
                        b.grow.set(1.0);
                    }
                    None => b.grow.set(0.0),
                }
            }
            moving |= b.grow.step(dt);
        }
        moving
    }

    /// Puts the bubbles where they end up, for pictures.
    pub fn settle_bubbles(&mut self) {
        for _ in 0..400 {
            self.move_bubbles(0.016);
        }
    }

    /// Room for bubbles on each side of the island.
    pub fn side_room(&self) -> f32 {
        if self.bubbles.iter().any(|b| b.grow.value > 0.0 || b.grow.target > 0.0) { BUBBLE + BUBBLE_GAP + 4.0 } else { 0.0 }
    }

    pub fn current_lyric(&self) -> Option<usize> {
        if !self.cfg.lyrics || self.lyrics.lines.is_empty() {
            return None;
        }
        crate::lyrics::line_at(&self.lyrics.lines, self.media.position_now(self.now) + self.lyrics.offset)
    }

    /// Whether the lyrics can be in time with what is playing. Lyrics the
    /// person shifted or chose are trusted.
    pub fn lyrics_fit(&self) -> bool {
        self.lyrics.offset != 0.0 || self.lyrics.candidates.get(self.lyrics.chosen).is_none_or(|c| c.fits(self.media.duration))
    }

    /// The line for the closed island. In an instrumental part there is none,
    /// and the song's name says more than a lone note. It also says more than
    /// a line that is not the one being sung.
    pub fn sung_line(&self) -> Option<usize> {
        self.current_lyric().filter(|_| self.lyrics_fit()).filter(|&i| self.lyrics.lines[i].text.chars().any(char::is_alphanumeric))
    }

    pub fn target_size(&self) -> (f32, f32, f32) {
        if self.expanded {
            let h = match self.tab {
                Tab::Music => 356.0,
                Tab::Today => 420.0,
                Tab::Inbox => 356.0,
                Tab::Clip => 396.0,
                Tab::Transfer => 380.0,
                Tab::Focus => 356.0,
                Tab::Agent => 396.0,
                Tab::Controls => 374.0,
                Tab::Settings => 420.0,
            };
            return (EXPANDED_W, h, 34.0);
        }
        let (w, h) = match self.compact() {
            Compact::Idle if self.glance() => (372.0, 72.0),
            Compact::Idle => {
                let mut w = 122.0;
                for (on, more) in [(self.cfg.clock_date, 48.0), (self.cfg.sys_pill, 124.0), (self.unread > 0, 24.0), (self.cfg.privacy_dots && self.privacy.0, 12.0), (self.cfg.privacy_dots && self.privacy.1, 12.0)] {
                    w += if on { more } else { 0.0 };
                }
                (w, 36.0)
            }
            Compact::Peek => (if self.media.playing { 86.0 } else { 64.0 }, 12.0),
            Compact::Media => {
                if self.sung_line().is_some() {
                    (360.0, if self.cfg.translate && !self.lyrics.translated.is_empty() { 48.0 } else { 36.0 })
                } else {
                    (300.0, 36.0)
                }
            }
            Compact::Hud => (284.0, 38.0),
            Compact::Activity => (320.0, 38.0),
            Compact::Download => (372.0, 46.0),
            Compact::Focus => (220.0, 36.0),
            Compact::Watch => (196.0, 34.0),
            Compact::Toast => (392.0, if self.toast.as_ref().is_some_and(|t| t.long()) { 94.0 } else { 78.0 }),
            Compact::Voice => (if matches!(self.voice, Voice::Listening { .. }) { 372.0 } else { 300.0 }, 46.0),
            Compact::Alarm => (440.0, 92.0),
            Compact::Tour => (440.0, 168.0),
            Compact::Drop => (360.0, 92.0),
            // These two only live in bubbles.
            Compact::Agent | Compact::Copied => (122.0, 36.0),
        };
        (w, h, if h > 60.0 { 28.0 } else { h / 2.0 })
    }

    /// Advances animation; returns true while anything is moving.
    pub fn tick(&mut self, now: f64) -> bool {
        // After a rest the first step is a short one, so motion starts smoothly.
        let gap = now - self.stepped;
        let dt = if gap > 0.12 { 1.0 / 120.0 } else { gap.clamp(0.0, 0.05) as f32 };
        self.stepped = now;
        self.now = now;
        // An agent that was closed never says its work ended.
        if self.activity.is_some() && now - self.activity_at > ACTIVITY_FOR {
            self.activity = None;
        }
        if let Some(t) = &self.toast {
            if t.until <= now {
                self.toast = self.toasts.pop_front().map(|mut t| {
                    t.until = now + t.shown_for();
                    t
                });
            }
        }
        if self.hover.is_none() {
            self.hover_at = 0.0;
        } else if self.hover_at == 0.0 {
            self.hover_at = now;
        }
        if self.hud.as_ref().is_some_and(|(_, u)| *u <= now) {
            self.hud = None;
        }
        if self.activity_done.as_ref().is_some_and(|(_, u)| *u <= now) {
            self.activity_done = None;
        }
        if self.focus.running && self.focus.ends_at <= now {
            self.finish_focus_phase();
        }
        if self.ringing.as_ref().is_some_and(|r| now - r.since >= RING_FOR) {
            if let Some(r) = self.ringing.take() {
                self.missed(r.at, &r.label);
            }
        }
        if self.snoozed.as_ref().is_some_and(|r| r.since <= now) {
            if let Some(r) = self.snoozed.take() {
                self.ring(r.at, r.label);
            }
        }
        let on = [self.focus.running, self.activity.is_some(), self.cfg.downloads && !self.downloads.is_empty()];
        for (b, on) in self.began.iter_mut().zip(on) {
            *b = if on { b.or(Some(now)) } else { None };
        }
        let lyric = self.current_lyric();
        if lyric != self.last_lyric {
            self.last_lyric = lyric;
            self.lyric_anim.snap(if self.music_shown() { 0.0 } else { 1.0 });
            self.lyric_anim.set(1.0);
        }
        let (w, h, r) = self.target_size();
        let motion = if self.cfg.reduce_motion { 4.0 } else { 1.0 };
        for (s, t) in [(&mut self.shape.w, w), (&mut self.shape.h, h), (&mut self.shape.r, r)] {
            if s.target != t {
                s.set(t);
                if self.shape.content.target == 1.0 {
                    self.shape.content.snap(0.0);
                    self.shape.content.set(1.0);
                }
            }
        }
        let mut moving = false;
        for s in [&mut self.shape.w, &mut self.shape.h, &mut self.shape.r, &mut self.shape.content, &mut self.lyric_anim] {
            moving |= s.step(dt * motion);
        }
        moving |= self.move_bubbles(dt * motion);
        if self.media.playing || self.ambient() {
            self.eq_phase = (self.eq_phase + dt * 6.0) % (std::f32::consts::TAU * 8.0);
        }
        moving
    }

    /// The music view is on screen, open or closed.
    fn music_shown(&self) -> bool {
        if self.expanded { self.tab == Tab::Music } else { self.compact() == Compact::Media }
    }

    /// True while the island's shape is still moving (open, close, resize).
    pub fn morphing(&self) -> bool {
        !(self.shape.w.settled() && self.shape.h.settled() && self.shape.r.settled() && self.shape.content.settled() && self.lyric_anim.settled() && self.bubbles.iter().all(|b| b.grow.settled()))
    }

    /// Something small keeps moving: music dots, a spinner, the voice level.
    fn ambient(&self) -> bool {
        if self.expanded {
            return self.tab == Tab::Music && self.media.available && self.media.playing;
        }
        if self.bubbles.iter().any(|b| b.grow.target > 0.0 && b.what == Compact::Media) && self.media.playing {
            return true;
        }
        match self.compact() {
            Compact::Media => self.media.playing,
            Compact::Activity => self.activity.as_ref().is_some_and(|a| a.progress.is_none()),
            Compact::Voice | Compact::Alarm => true,
            Compact::Download => self.downloads.iter().any(|d| !d.paused),
            _ => false,
        }
    }

    /// Whether the host must keep drawing frames without new events.
    pub fn animating(&self) -> bool {
        self.morphing() || self.ambient()
    }

    /// Seconds until the next scheduled change (toast, HUD, timer), so the
    /// host can sleep instead of polling. A hidden island has less to wait for.
    pub fn next_wake(&self, visible: bool) -> f64 {
        let mut next = 60.0f64;
        if let Some(t) = &self.toast {
            next = next.min(t.until - self.now);
        }
        for (_, u) in self.hud.iter().map(|h| ((), h.1)).chain(self.activity_done.iter().map(|d| ((), d.1))) {
            next = next.min(u - self.now);
        }
        if let Some((_, u)) = &self.sure {
            next = next.min(u - self.now);
        }
        if visible && self.hover_at > 0.0 && self.now - self.hover_at < GLANCE_AFTER && self.compact() == Compact::Idle {
            next = next.min(self.hover_at + GLANCE_AFTER - self.now);
        }
        if visible {
            for t in self.began.iter().flatten().map(|t| t + LEAD_FOR).chain([self.copied_until]) {
                if t > self.now {
                    next = next.min(t - self.now + 0.01);
                }
            }
        }
        for at in self.snoozed.iter().map(|r| r.since).chain(self.ringing.iter().map(|r| r.since + RING_FOR)) {
            next = next.min(at - self.now + 0.01);
        }
        if self.focus.running {
            next = next.min(if visible { 1.0 } else { self.focus.ends_at - self.now });
        }
        if self.media.available && !self.media.playing {
            let left = self.media.paused_at + PAUSED_FOR - self.now;
            if left > 0.0 {
                next = next.min(left + 0.01);
            }
        }
        next.max(0.016)
    }

    /// Shows the source that has numbers until the person picks one.
    pub fn choose_source(&mut self) {
        if !self.pulse_picked && self.pulse[self.pulse_source].is_empty() {
            if let Some(i) = [1, 0, 2].into_iter().find(|&i| !self.pulse[i].is_empty()) {
                self.pulse_source = i;
            }
        }
    }

    pub fn push_toast(&mut self, kind: ToastKind, title: &str, body: &str) {
        self.push_toast_to(kind, title, body, (kind == ToastKind::File).then_some(Tab::Transfer));
    }

    /// A message that leads to a section when it is clicked.
    pub fn push_toast_to(&mut self, kind: ToastKind, title: &str, body: &str, go: Option<Tab>) {
        self.keep(kind, title, body);
        self.inbox[0].go = go;
        if !self.expanded || self.tab != Tab::Inbox {
            self.unread += 1;
        }
        if self.cfg.notifications {
            self.banner(kind, title, body, go);
        }
    }

    /// A browser download arrived; a click shows the file.
    pub fn downloaded(&mut self, path: std::path::PathBuf, size: u64) {
        if !self.cfg.downloads {
            return;
        }
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let title = l(self.en(), "Download finished", "Unduhan selesai");
        self.push_toast_to(ToastKind::Download, title, &format!("{name} · {}", crate::island::render::format_size(size)), None);
        self.inbox[0].file = Some(path.clone());
        if self.cfg.notifications {
            let t = self.toasts.back_mut().or(self.toast.as_mut());
            if let Some(t) = t.filter(|t| t.kind == ToastKind::Download && t.body.starts_with(&name)) {
                t.file = Some(path);
            }
        }
    }

    /// A banner another app showed in Windows.
    pub fn app_banner(&mut self, app: &str, title: &str, body: &str, icon: Option<AppIcon>) {
        let head = if title.is_empty() || title == app { app.to_string() } else { format!("{title} · {app}") };
        self.push_toast_to(ToastKind::Info, &head, body, None);
        self.inbox[0].icon = icon.clone();
        if self.cfg.notifications {
            if let Some(t) = self.toasts.back_mut().or(self.toast.as_mut()).filter(|t| t.title == head) {
                t.icon = icon;
            }
        }
    }

    /// The outcome of something the person just did. It shows even when
    /// banners are off, or the button would seem to do nothing. The inbox
    /// stays free of it.
    pub fn answer(&mut self, kind: ToastKind, title: &str, body: &str) {
        self.banner(kind, title, body, None);
    }

    /// Keeps a message in the inbox without a banner or an unread dot.
    pub fn keep(&mut self, kind: ToastKind, title: &str, body: &str) {
        self.inbox.insert(0, Notice { at: crate::pulse::now(), kind, title: title.into(), body: body.into(), go: None, file: None, icon: None });
        self.inbox.truncate(60);
    }

    fn banner(&mut self, kind: ToastKind, title: &str, body: &str, go: Option<Tab>) {
        let mut t = Toast { kind, title: title.into(), body: body.into(), until: 0.0, go, file: None, icon: None, session: None };
        t.until = self.now + t.shown_for();
        if self.toast.as_ref().is_some_and(|t| t.until > self.now) {
            if self.toasts.len() < 5 {
                self.toasts.push_back(t);
            }
        } else {
            self.toast = Some(t);
        }
    }

    pub fn agent_state(&self, s: &crate::live::Session) -> AgentState {
        if s.waiting {
            AgentState::Waiting
        } else if s.busy {
            AgentState::Working
        } else if let Some((_, took)) = self.done.iter().find(|(id, _)| *id == s.id) {
            AgentState::Done(*took)
        } else {
            AgentState::Idle
        }
    }

    /// Every session, the ones that need the person first.
    pub fn agent_rows(&self) -> Vec<(&crate::live::Session, AgentState)> {
        let mut all: Vec<_> = self.agents.iter().map(|s| (s, self.agent_state(s))).collect();
        all.sort_by_key(|(s, st)| (st.rank(), std::cmp::Reverse(s.since)));
        all
    }

    /// An agent finished (`took` seconds) or asks something. It stays on the
    /// island until it is looked at, and never piles up in the inbox.
    pub fn agent_news(&mut self, s: &crate::live::Session, took: Option<u64>) {
        let en = self.en();
        if let Some(took) = took {
            self.done.retain(|(id, _)| *id != s.id);
            self.done.push((s.id.clone(), took));
        }
        if !self.cfg.notifications {
            return;
        }
        let who = crate::pulse::SOURCES[s.slot];
        // Several at once make one message, not a row of them.
        if let Some(t) = self.toasts.iter_mut().find(|t| t.session.is_some()) {
            t.title = l(en, "Agents have news", "Ada kabar dari beberapa agent").into();
            t.body = l(en, "Click to see all of them", "Klik untuk melihat semuanya").into();
            t.session = Some(String::new());
            return;
        }
        let (title, body) = match took {
            Some(took) => (format!("{who} {}", l(en, "is done", "selesai")), format!("{} · {}", s.name, crate::pulse::span_in(took, en))),
            None => (format!("{who} {}", l(en, "needs you", "butuh jawabanmu")), s.name.clone()),
        };
        let queued = self.toasts.len();
        self.banner(ToastKind::of(who), &title, &body, Some(Tab::Agent));
        let t = if self.toasts.len() > queued { self.toasts.back_mut() } else { self.toast.as_mut() };
        if let Some(t) = t.filter(|t| t.title == title) {
            t.session = Some(s.id.clone());
        }
    }

    /// What a click on the agent bubble does: straight to the one session
    /// that has news, or to the list.
    pub fn agent_click(&self) -> Action {
        let mut news = self.agents.iter().filter(|s| matches!(self.agent_state(s), AgentState::Waiting | AgentState::Done(_)));
        match (news.next(), news.next()) {
            (Some(s), None) => Action::AgentOpen(s.id.clone()),
            _ => Action::AgentPage(0),
        }
    }

    pub fn show_hud(&mut self, hud: Hud) {
        if self.cfg.hud {
            self.hud = Some((hud, self.now + 1.8));
        }
    }

    /// Sets the focus length. A round that already runs gets longer or
    /// shorter with it.
    pub fn set_focus_minutes(&mut self, m: u32) {
        let m = m.max(self.spent(Phase::Work)).clamp(1, 180);
        self.cfg.focus_minutes = m;
        self.stretch(Phase::Work, m);
    }

    pub fn set_break_minutes(&mut self, m: u32) {
        let m = m.max(self.spent(Phase::Break)).clamp(1, 60);
        self.cfg.break_minutes = m;
        self.stretch(Phase::Break, m);
    }

    /// The shortest length that does not end the part that runs now.
    fn spent(&self, phase: Phase) -> u32 {
        let f = &self.focus;
        if f.active() && f.phase == phase { ((f.total - f.remaining(self.now)) / 60.0) as u32 + 1 } else { 1 }
    }

    fn stretch(&mut self, phase: Phase, minutes: u32) {
        let f = &mut self.focus;
        let total = minutes as f64 * 60.0;
        if !f.active() && phase == Phase::Work {
            f.phase = Phase::Work;
            f.left = total;
            f.total = total;
        } else if f.phase == phase {
            let done = f.total - f.remaining(self.now);
            let left = (total - done).max(1.0);
            f.total = total;
            f.left = left;
            f.ends_at = self.now + left;
        }
    }

    /// A digit typed on the Focus page: "9", then "0", makes 90 minutes.
    pub fn type_minutes(&mut self, digit: u32) {
        if self.focus.running {
            return;
        }
        let before = self.typed.filter(|(_, at)| self.now - at < 1.6).map_or(0, |(n, _)| n);
        let n = if before * 10 + digit > 180 { digit } else { before * 10 + digit };
        self.typed = Some((n, self.now));
        if n > 0 {
            self.set_focus_minutes(n);
        }
    }

    /// The Focus section shows the alarms.
    pub fn alarm_page(&self) -> bool {
        self.tab == Tab::Focus && self.on_alarms
    }

    /// The clock moved on: rings what is due. Returns true when an alarm that
    /// rings once was used up.
    pub fn clock_minute(&mut self, wall: i64) -> bool {
        let last = std::mem::replace(&mut self.wall, wall);
        if last == 0 || wall <= last {
            return false;
        }
        let (mut due, mut used) = (Vec::new(), false);
        for a in self.alarms.iter_mut().filter(|a| a.on) {
            if let Some(m) = a.rang(last + 1, wall) {
                if a.days == 0 {
                    a.on = false;
                    used = true;
                }
                due.push((m, a.at, a.label.clone()));
            }
        }
        due.sort();
        for (m, at, label) in due {
            if wall - m > TOO_LATE { self.missed(at, &label) } else { self.ring(at, label) }
        }
        used
    }

    fn ring(&mut self, at: i32, label: String) {
        // Two at the same time: the first one stays as a message.
        if let Some(r) = self.ringing.take() {
            self.missed(r.at, &r.label);
        }
        self.expanded = false;
        self.ringing = Some(Ringing { at, label, since: self.now });
    }

    fn missed(&mut self, at: i32, label: &str) {
        let en = self.en();
        let title = format!("{} {}", l(en, "Missed alarm", "Alarm terlewat"), crate::day::hhmm(at));
        self.push_toast_to(ToastKind::Warn, &title, if label.is_empty() { l(en, "Nobody stopped it", "Tidak ada yang mematikannya") } else { label }, Some(Tab::Focus));
    }

    /// The alarm that rings next, and in how many minutes.
    pub fn next_alarm(&self) -> Option<(&crate::day::Alarm, i64)> {
        self.alarms.iter().filter(|a| a.on).map(|a| (a, a.next(self.wall) - self.wall)).min_by_key(|(_, m)| *m)
    }

    /// Keys on the Alarm page: digits set the time, letters the name.
    pub fn type_alarm(&mut self, c: char) {
        let now = self.now;
        let d = &mut self.draft;
        if c == '\u{8}' {
            d.label.pop();
        } else if c.is_ascii_digit() && d.label.is_empty() {
            let mut s = d.typed.take().filter(|(s, at)| now - at < 1.6 && s.len() < 4).map(|t| t.0).unwrap_or_default();
            s.push(c);
            // "7" is 07:00, "73" 07:03, "730" 07:30, and "0730" as well.
            let time = |h: i32, m: i32| (h < 24 && m < 60).then_some(h * 60 + m);
            let n: i32 = s.parse().unwrap_or(0);
            let short = time(n / 100, n % 100).filter(|_| s.len() == 4 || !s.starts_with('0'));
            let at = match s.len() {
                1 => time(n, 0),
                2 => time(n, 0).or(time(n / 10, n % 10)),
                // On the way to "1930" and "0730".
                3 => short.or(time(n / 10, n % 10)),
                _ => short,
            };
            d.at = at.unwrap_or_else(|| {
                // Not a time: this digit begins a new one.
                s = c.to_string();
                n % 10 * 60
            });
            d.typed = Some((s, now));
        } else if !c.is_control() && (c != ' ' || !d.label.is_empty()) && d.label.chars().count() < 40 {
            d.label.push(c);
        }
    }

    fn finish_focus_phase(&mut self) {
        let en = self.en();
        let (title, body) = match self.focus.phase {
            Phase::Work => (l(en, "Focus done", "Fokus selesai"), l(en, "Time for a short break", "Waktunya istirahat sebentar")),
            Phase::Break => (l(en, "Break over", "Istirahat selesai"), l(en, "Ready for the next round", "Siap untuk ronde berikutnya")),
        };
        if self.focus.phase == Phase::Work {
            self.focus.rounds += 1;
        }
        self.next_phase(self.cfg.focus_auto);
        self.chime = self.cfg.focus_sound;
        self.push_toast_to(ToastKind::Done, title, body, Some(Tab::Focus));
    }

    fn next_phase(&mut self, run: bool) {
        let (next, mins) = match self.focus.phase {
            Phase::Work => (Phase::Break, self.cfg.break_minutes),
            Phase::Break => (Phase::Work, self.cfg.focus_minutes),
        };
        self.focus.phase = next;
        self.focus.total = mins as f64 * 60.0;
        self.focus.left = self.focus.total;
        self.focus.ends_at = self.now + self.focus.left;
        self.focus.running = run;
    }

    /// The person pressed this a moment ago and is asked to confirm.
    pub fn is_sure(&self, a: &Action) -> bool {
        self.sure.as_ref().is_some_and(|(b, until)| a == b && *until > self.now)
    }

    /// Rows of the open list and how many fit, for the mouse wheel.
    pub fn list_len(&self) -> (usize, usize) {
        match self.tab {
            Tab::Inbox => (self.inbox.len(), INBOX_ROWS - if self.cfg.downloads { self.downloads.len().min(2) } else { 0 }),
            Tab::Clip => (self.clips.found(&self.clip_query).len(), CLIP_ROWS),
            Tab::Transfer => (self.transfer.items.len(), if self.transfer.running { 3 } else { SHELF_ROWS }),
            Tab::Today if self.day_page == 0 => (self.day.todos.len(), 3),
            Tab::Focus if self.on_alarms => (self.alarms.len(), ALARM_ROWS),
            Tab::Agent if self.agent_page == 0 => (self.agents.len(), AGENT_ROWS),
            _ => (0, 0),
        }
    }

    pub fn wheel(&mut self, up: bool) {
        match self.tab {
            Tab::Focus if !self.on_alarms => return self.set_focus_minutes(if up { self.cfg.focus_minutes + 1 } else { self.cfg.focus_minutes.saturating_sub(1) }),
            Tab::Today if self.day_page == 1 => {
                self.month = (self.month + if up { -1 } else { 1 }).clamp(-1200, 1200);
                return;
            }
            _ => {}
        }
        let (n, fit) = self.list_len();
        self.scroll = if up { self.scroll.saturating_sub(1) } else { (self.scroll + 1).min(n.saturating_sub(fit)) };
    }

    /// Moves the chosen row of the clipboard history and keeps it in view.
    pub fn clip_move(&mut self, down: bool) {
        let n = self.clips.found(&self.clip_query).len();
        self.clip_at = if down { (self.clip_at + 1).min(n.saturating_sub(1)) } else { self.clip_at.saturating_sub(1) };
        self.scroll = self.first_row(n, CLIP_ROWS).clamp((self.clip_at + 1).saturating_sub(CLIP_ROWS), self.clip_at);
    }

    /// Opens a section; what was open before is left tidy.
    pub fn open(&mut self, t: Tab) {
        self.tab = t;
        self.scroll = 0;
        self.month = 0;
        self.typed = None;
        self.clip_query.clear();
        self.clip_at = 0;
        self.clip_paste = false;
        self.expanded = true;
        if t == Tab::Inbox {
            self.unread = 0;
        }
    }

    /// The first row to draw; lists can shrink while they are scrolled.
    pub fn first_row(&self, len: usize, fit: usize) -> usize {
        self.scroll.min(len.saturating_sub(fit))
    }

    pub fn handle(&mut self, action: Action) -> Vec<Effect> {
        let en = self.en();
        let mut fx = Vec::new();
        match action {
            Action::Expand => {
                if self.ringing.is_some() {
                    return self.handle(Action::AlarmStop);
                }
                if self.compact() == Compact::Toast {
                    // A click on a message opens what it is about.
                    let t = self.toast.take();
                    if let Some(f) = t.as_ref().and_then(|t| t.file.clone()) {
                        self.unread = self.unread.saturating_sub(1);
                        fx.push(Effect::Reveal(f));
                        return fx;
                    }
                    if let Some(id) = t.as_ref().and_then(|t| t.session.clone()) {
                        return self.handle(if id.is_empty() { Action::AgentPage(0) } else { Action::AgentOpen(id) });
                    }
                    let go = t.and_then(|t| t.go).unwrap_or(Tab::Inbox);
                    self.open(go);
                    // The other messages about agents are about quotas.
                    if go == Tab::Agent {
                        self.agent_page = 1;
                    }
                } else {
                    // The island opens on what it is showing.
                    if self.compact() == Compact::Watch {
                        self.agent_page = 1;
                    }
                    let t = self.compact().tab().unwrap_or(self.tab);
                    self.open(t);
                }
            }
            Action::Collapse => self.expanded = false,
            Action::AgentPage(p) => {
                self.agent_page = p.min(1);
                self.open(Tab::Agent);
            }
            Action::AgentOpen(id) => {
                self.done.retain(|(d, _)| *d != id);
                self.expanded = false;
                fx.push(Effect::AgentOpen(id));
            }
            Action::Tab(t) => self.open(t),
            Action::PlayerNext => fx.push(Effect::MediaPlayer),
            Action::VolumeBar => {}
            Action::ClipFind => {
                self.clip_query.clear();
                self.clip_at = 0;
                self.scroll = 0;
            }
            Action::ClipUse(id) => fx.push(Effect::ClipUse(id)),
            Action::ClipPin(id) => {
                self.clips.pin(id);
                fx.push(Effect::ClipSave);
            }
            Action::ClipDelete(id) => {
                fx.push(Effect::ClipForget(self.clips.remove(id)));
                fx.push(Effect::ClipSave);
            }
            Action::ClipClear => {
                fx.push(Effect::ClipForget(self.clips.clear()));
                self.scroll = 0;
                self.clip_at = 0;
            }
            Action::DayPage(p) => {
                self.day_page = p.min(2);
                self.month = 0;
                self.scroll = 0;
            }
            Action::MonthStep(d) => self.month = if d == 0 { 0 } else { (self.month + d).clamp(-1200, 1200) },
            Action::PlayPause => {
                self.media.set_playing(!self.media.playing, self.now);
                fx.push(Effect::MediaPlayPause);
            }
            Action::Next => fx.push(Effect::MediaNext),
            Action::Prev => fx.push(Effect::MediaPrev),
            Action::Seek(f) => {
                if self.media.duration > 0.0 && self.media.can_seek {
                    let pos = self.media.duration * f.clamp(0.0, 1.0) as f64;
                    self.media.position = pos;
                    self.media.read_at = self.now;
                    self.media.hold_until = self.now + 1.5;
                    fx.push(Effect::MediaSeek(pos));
                }
            }
            Action::Scrub => {}
            Action::SeekBy(d) => {
                if self.media.duration > 0.0 {
                    let to = (self.media.position_now(self.now) + d) / self.media.duration;
                    return self.handle(Action::Seek(to as f32));
                }
            }
            Action::OffsetLyrics(d) => {
                self.lyrics.offset = ((self.lyrics.offset + d) * 10.0).round() / 10.0;
                fx.push(Effect::SaveLyricOffset(self.lyrics.offset));
            }
            Action::ToggleTranslate => {
                self.cfg.translate = !self.cfg.translate;
                fx.push(Effect::SaveSettings);
                if self.cfg.translate && self.lyrics.translated.is_empty() && !self.lyrics.lines.is_empty() {
                    fx.push(Effect::Translate);
                }
            }
            Action::NextCandidate => {
                if self.lyrics.candidates.len() > 1 {
                    self.lyrics.chosen = (self.lyrics.chosen + 1) % self.lyrics.candidates.len();
                    self.lyrics.lines = crate::lyrics::parse_lrc(&self.lyrics.candidates[self.lyrics.chosen].lrc);
                    self.lyrics.translated.clear();
                    for (i, c) in self.lyrics.candidates.iter_mut().enumerate() {
                        c.picked = i == self.lyrics.chosen;
                    }
                    fx.push(Effect::SaveLyricChoice);
                    if self.cfg.translate {
                        fx.push(Effect::Translate);
                    }
                }
            }
            Action::LyricHere(i) => {
                if let Some(at) = self.lyrics.lines.get(i).map(|l| l.at) {
                    self.lyrics.offset = ((at - self.media.position_now(self.now)) * 10.0).round() / 10.0;
                    fx.push(Effect::SaveLyricOffset(self.lyrics.offset));
                }
            }
            Action::FocusStartPause => {
                if self.focus.running {
                    self.focus.left = self.focus.remaining(self.now);
                    self.focus.running = false;
                } else {
                    if self.focus.left <= 0.0 {
                        self.focus.left = self.focus.total;
                    }
                    self.focus.ends_at = self.now + self.focus.left;
                    self.focus.running = true;
                }
            }
            Action::FocusReset => {
                self.focus.running = false;
                self.focus.phase = Phase::Work;
                self.focus.total = self.cfg.focus_minutes as f64 * 60.0;
                self.focus.left = self.focus.total;
            }
            Action::FocusMinutes(m) => {
                self.set_focus_minutes(m);
                fx.push(Effect::SaveSettings);
            }
            Action::FocusStep(d) => {
                // Steps land on round numbers: 25, 30, 35.
                let m = self.cfg.focus_minutes as i32;
                let to = if d > 0 { (m / d + 1) * d } else { (m - 1).div_euclid(-d) * -d };
                self.set_focus_minutes(to.max(1) as u32);
                fx.push(Effect::SaveSettings);
            }
            Action::BreakStep(d) => {
                self.set_break_minutes((self.cfg.break_minutes as i32 + d).max(1) as u32);
                fx.push(Effect::SaveSettings);
            }
            Action::FocusSkip => {
                let run = self.focus.running;
                self.next_phase(run);
            }
            Action::PulseSource(i) => {
                self.pulse_source = i.min(2);
                self.pulse_picked = true;
            }
            Action::PulseMask => {
                self.cfg.pulse_masked = !self.cfg.pulse_masked;
                fx.push(Effect::SaveSettings);
            }
            Action::PulseWatch => {
                self.cfg.pulse_watch = if self.cfg.pulse_watch == Some(self.pulse_source) { None } else { Some(self.pulse_source) };
                fx.push(Effect::SaveSettings);
            }
            Action::PulseSync => fx.push(Effect::PulseSync(self.pulse_source)),
            Action::Toggle(s) => {
                let c = &mut self.cfg;
                match s {
                    Setting::Lyrics => c.lyrics = !c.lyrics,
                    Setting::Translate => {
                        c.translate = !c.translate;
                        if c.translate && self.lyrics.translated.is_empty() && !self.lyrics.lines.is_empty() {
                            fx.push(Effect::Translate);
                        }
                    }
                    Setting::ClockDate => c.clock_date = !c.clock_date,
                    Setting::Downloads => c.downloads = !c.downloads,
                    Setting::Compact => c.compact_when_maximized = !c.compact_when_maximized,
                    Setting::HideFullscreen => c.hide_in_fullscreen = !c.hide_in_fullscreen,
                    Setting::Notifications => c.notifications = !c.notifications,
                    Setting::Hud => c.hud = !c.hud,
                    Setting::PrivacyDots => c.privacy_dots = !c.privacy_dots,
                    Setting::Voice => c.voice = !c.voice,
                    Setting::Weather => c.weather = !c.weather,
                    Setting::SysPill => c.sys_pill = !c.sys_pill,
                    Setting::CodexAuto => {
                        c.codex_auto = !c.codex_auto;
                        fx.push(Effect::Follow(crate::live::CODEX));
                    }
                    Setting::ClaudeAuto => {
                        c.claude_auto = !c.claude_auto;
                        fx.push(Effect::Follow(crate::live::CLAUDE));
                    }
                    Setting::VoiceStop => c.voice_auto_stop = !c.voice_auto_stop,
                    Setting::AgentDone => c.agent_done = !c.agent_done,
                    Setting::OnlineCovers => c.online_covers = !c.online_covers,
                    Setting::Clock24 => c.clock_24h = !c.clock_24h,
                    Setting::UpdateCheck => c.update_check = !c.update_check,
                    Setting::ReduceMotion => c.reduce_motion = !c.reduce_motion,
                    Setting::FocusAuto => c.focus_auto = !c.focus_auto,
                    Setting::FocusSound => c.focus_sound = !c.focus_sound,
                    Setting::CopyBubble => c.copy_bubble = !c.copy_bubble,
                    Setting::AgentBubble => c.agent_bubble = !c.agent_bubble,
                    Setting::WheelVolume => c.wheel_volume = !c.wheel_volume,
                    Setting::AirQuality => {
                        c.air_quality = !c.air_quality;
                        fx.push(Effect::Weather);
                    }
                    Setting::Clipboard => {
                        c.clipboard = !c.clipboard;
                        fx.push(Effect::ClipWatch);
                    }
                    Setting::AppBanners => {
                        c.app_banners = !c.app_banners;
                        fx.push(Effect::AppBanners);
                    }
                    Setting::Autostart => {
                        c.autostart = !c.autostart;
                        fx.push(Effect::ApplyAutostart(c.autostart));
                    }
                }
                fx.push(Effect::SaveSettings);
            }
            Action::Language(en) => {
                self.cfg.language = if en { "en" } else { "id" }.into();
                fx.push(Effect::SaveSettings);
            }
            Action::Shape(shape) => {
                self.cfg.shape = shape;
                fx.push(Effect::SaveSettings);
            }
            Action::TransferToggle => fx.push(Effect::Transfer(!self.transfer.running)),
            Action::TransferOpenFile(id) => fx.push(Effect::OpenShelfItem(id)),
            Action::TransferRemove(id) => fx.push(Effect::RemoveShelfItem(id)),
            Action::TransferCopyLink => {
                if !self.transfer.url.is_empty() {
                    fx.push(Effect::CopyText(self.transfer.url.clone()));
                    self.answer(ToastKind::Info, l(en, "Link copied", "Tautan disalin"), &self.transfer.url.clone());
                }
            }
            Action::TransferAddFile => fx.push(Effect::PickFileForShelf),
            Action::TransferHotspot => fx.push(Effect::Hotspot),
            Action::RevealNotice(i) => {
                if let Some(f) = self.inbox.get(i).and_then(|n| n.file.clone()) {
                    fx.push(Effect::Reveal(f));
                }
            }
            Action::OpenDownloads => fx.push(Effect::OpenDownloads),
            Action::CopyNotice(i) => {
                if let Some(text) = self.inbox.get(i).map(|n| n.body.clone()) {
                    self.answer(ToastKind::Done, l(en, "Copied", "Disalin"), &text);
                    fx.push(Effect::CopyText(text));
                }
            }
            Action::InboxClear => {
                self.inbox.clear();
                self.unread = 0;
            }
            Action::AudioOut(id) => fx.push(Effect::SetAudioOut(id)),
            Action::MicToggle => fx.push(Effect::ToggleMic),
            Action::Ping => {
                self.stats.ping_running = true;
                fx.push(Effect::Ping);
            }
            Action::Screenshot => fx.push(Effect::Screenshot),
            Action::Lock => fx.push(Effect::Lock),
            // One slip of the mouse must not end the session: ask once more.
            Action::Sleep | Action::Quit if !self.is_sure(&action) => self.sure = Some((action, self.now + 3.0)),
            Action::Sleep => {
                self.sure = None;
                fx.push(Effect::Sleep);
            }
            Action::About => fx.push(Effect::About),
            Action::VoiceToggle => fx.push(Effect::Voice),
            Action::VoiceCancel => fx.push(Effect::VoiceCancel),
            Action::OpenSettings => fx.push(Effect::OpenSettings),
            Action::AgentSettings => fx.push(Effect::AgentSettings),
            Action::OpenFolder => fx.push(Effect::OpenDataFolder),
            Action::Quit => fx.push(Effect::Quit),
            Action::TourNext => {
                let n = self.tour.unwrap_or(0) + 1;
                if n >= 4 {
                    self.tour = None;
                    self.cfg.tour_done = true;
                    fx.push(Effect::SaveSettings);
                } else {
                    self.tour = Some(n);
                }
            }
            Action::TourSkip => {
                self.tour = None;
                self.cfg.tour_done = true;
                fx.push(Effect::SaveSettings);
            }
            Action::DismissToast => {
                if let Some(t) = &mut self.toast {
                    t.until = self.now;
                }
            }
            Action::WaterSet(n) => {
                // The last full glass empties again, for a slip of the mouse.
                self.day.water = if self.day.water == n { n.saturating_sub(1) } else { n };
                fx.push(Effect::Water);
            }
            Action::WaterAdd => {
                self.day.water = (self.day.water + 1).min(self.cfg.water_goal.max(1) * 2);
                fx.push(Effect::Water);
            }
            Action::TodoToggle(id) => {
                if let Some(t) = self.day.todos.iter_mut().find(|t| t.id == id) {
                    t.done = !t.done;
                }
                fx.push(Effect::TodoToggle(id));
            }
            Action::TodoEdit => fx.push(Effect::TodoEdit),
            Action::CityStep(by) => {
                let list = &self.cfg.places;
                if list.len() > 1 {
                    let i = list.iter().position(|p| p.key == self.cfg.city).unwrap_or(0) as i32;
                    self.cfg.city = list[(i + by).rem_euclid(list.len() as i32) as usize].key.clone();
                    fx.push(Effect::City);
                    fx.push(Effect::SaveSettings);
                }
            }
            Action::CityEdit => fx.push(Effect::CityEdit),
            Action::AlarmPage(on) => {
                self.on_alarms = on;
                self.scroll = 0;
            }
            Action::AlarmStep(by) => {
                // Steps of five land on round times.
                let at = self.draft.at;
                let to = if by.abs() == 5 && at % 5 != 0 { if by > 0 { at / 5 * 5 + 5 } else { at / 5 * 5 } } else { at + by };
                self.draft.at = to.rem_euclid(1440);
            }
            Action::AlarmDay(i) => self.draft.days ^= 1 << i.min(6),
            Action::AlarmDays(d) => self.draft.days = d & crate::day::EVERY_DAY,
            Action::AlarmCancel => self.draft = Draft::default(),
            Action::AlarmEdit(id) => {
                if let Some(a) = self.alarms.iter().find(|a| a.id == id) {
                    self.draft = if self.draft.id == Some(id) { Draft::default() } else { Draft { at: a.at, days: a.days, label: a.label.clone(), id: Some(id), typed: None } };
                }
            }
            Action::AlarmAdd => {
                let d = std::mem::take(&mut self.draft);
                let label = d.label.trim().to_string();
                if let Some(a) = d.id.and_then(|id| self.alarms.iter_mut().find(|a| a.id == id)) {
                    (a.at, a.days, a.label, a.on) = (d.at, d.days, label, true);
                } else if self.alarms.len() >= crate::day::MAX_ALARMS {
                    self.answer(ToastKind::Warn, l(en, "The list is full", "Daftar penuh"), l(en, "Delete an alarm first", "Hapus satu alarm dulu"));
                    return fx;
                } else if let Some(a) = self.alarms.iter_mut().find(|a| a.at == d.at && a.days == d.days && a.label == label) {
                    a.on = true;
                } else {
                    let id = self.alarms.iter().map(|a| a.id).max().unwrap_or(0) + 1;
                    self.alarms.push(crate::day::Alarm { id, at: d.at, label, days: d.days, on: true });
                }
                self.alarms.sort_by_key(|a| a.at);
                fx.push(Effect::AlarmSave);
            }
            Action::AlarmToggle(id) => {
                if let Some(a) = self.alarms.iter_mut().find(|a| a.id == id) {
                    a.on = !a.on;
                    fx.push(Effect::AlarmSave);
                }
            }
            Action::AlarmDelete(id) => {
                self.alarms.retain(|a| a.id != id);
                if self.draft.id == Some(id) {
                    self.draft = Draft::default();
                }
                fx.push(Effect::AlarmSave);
            }
            Action::AlarmStop => {
                self.ringing = None;
                self.snoozed = None;
            }
            Action::AlarmSnooze => {
                if let Some(r) = self.ringing.take() {
                    self.snoozed = Some(Ringing { since: self.now + self.cfg.snooze_minutes as f64 * 60.0, ..r });
                }
            }
        }
        fx
    }

    pub fn apply_agent(&mut self, msg: crate::agent::Message) {
        use crate::agent::Command as C;
        let en = self.en();
        let from = msg.from;
        let kind = ToastKind::of(from.as_deref().unwrap_or(""));
        match msg.cmd {
            C::Activity { title, detail, progress } => {
                self.activity = Some(Activity { title, detail, progress });
                self.activity_at = self.now;
                self.activity_done = None;
            }
            C::ClearActivity { message } => {
                let title = self.activity.take().map(|a| a.title).unwrap_or_default();
                let msg = message.unwrap_or_else(|| format!("{} {}", title, l(en, "finished", "selesai")).trim().to_string());
                self.activity_done = Some((msg.clone(), self.now + 3.0));
                self.keep(kind, from.as_deref().unwrap_or("Agent"), &msg);
            }
            // Scripts have no name, but their title may say who is speaking.
            C::Toast { title, body } => self.push_toast(if from.is_some() { kind } else { ToastKind::of(&title) }, &title, &body),
            C::Note { text, title } => {
                let t = title.unwrap_or_else(|| l(en, "New note", "Catatan baru").into());
                self.push_toast_to(kind, &t, &text, Some(Tab::Transfer));
            }
            C::DropFile { .. } | C::Todo { .. } => {}
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compact {
    Idle,
    Peek,
    Media,
    Hud,
    Activity,
    Download,
    Focus,
    Watch,
    Toast,
    Voice,
    Alarm,
    Tour,
    /// Files are held over the island.
    Drop,
    /// Only as a bubble: an agent at work, and something just copied.
    Agent,
    Copied,
}

impl Compact {
    /// The section with more about it.
    pub fn tab(self) -> Option<Tab> {
        Some(match self {
            Compact::Media => Tab::Music,
            Compact::Focus | Compact::Alarm => Tab::Focus,
            Compact::Activity | Compact::Download => Tab::Inbox,
            Compact::Watch | Compact::Agent => Tab::Agent,
            Compact::Copied => Tab::Clip,
            Compact::Idle => Tab::Today,
            _ => return None,
        })
    }
}

/// What an agent session means to the person right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentState {
    Waiting,
    /// Finished and not looked at yet, after so many seconds of work.
    Done(u64),
    Working,
    Idle,
}

impl AgentState {
    fn rank(self) -> u8 {
        match self {
            AgentState::Waiting => 0,
            AgentState::Done(_) => 1,
            AgentState::Working => 2,
            AgentState::Idle => 3,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn island() -> Island {
        let mut i = Island::new(Settings { tour_done: true, ..Settings::default() });
        i.tick(100.0);
        i
    }

    #[test]
    fn priorities() {
        let mut i = island();
        assert_eq!(i.compact(), Compact::Idle);
        i.media.available = true;
        i.media.title = "Song".into();
        i.media.playing = true;
        assert_eq!(i.compact(), Compact::Media);
        i.show_hud(Hud::Volume { pct: 40, muted: false });
        assert_eq!(i.compact(), Compact::Hud);
        i.tick(103.0);
        assert_eq!(i.compact(), Compact::Media, "HUD expires");
        i.apply_agent(crate::agent::Message { from: None, cmd: crate::agent::Command::Activity { title: "Build".into(), detail: None, progress: Some(10) } });
        i.tick(103.1);
        assert_eq!(i.compact(), Compact::Activity);
        i.push_toast(ToastKind::Info, "Hi", "there");
        assert_eq!(i.compact(), Compact::Toast);
        assert_eq!(i.unread, 1);
    }

    fn playing(i: &mut Island) {
        i.media.available = true;
        i.media.title = "Song".into();
        i.media.playing = true;
    }

    fn work(i: &mut Island) {
        i.activity = Some(Activity { title: "Build".into(), detail: None, progress: Some(10) });
        i.activity_at = i.now;
    }

    #[test]
    fn music_and_timer_share_the_island() {
        let mut i = island();
        playing(&mut i);
        i.handle(Action::FocusStartPause);
        i.tick(100.1);
        assert_eq!((i.compact(), i.beside()[0]), (Compact::Focus, Some(Compact::Media)), "the start of the timer is shown");
        i.tick(105.0);
        assert_eq!((i.compact(), i.beside()[0]), (Compact::Media, Some(Compact::Focus)), "then lyrics lead and the timer waits beside them");
        i.tick(100.0 + 24.0 * 60.0 + 5.0);
        assert_eq!((i.compact(), i.beside()[0]), (Compact::Focus, Some(Compact::Media)), "the last minute belongs to the timer");
        i.tick(100.0 + 25.0 * 60.0 + 1.0);
        assert_eq!(i.compact(), Compact::Toast);
        assert_eq!(i.beside(), [None; 2], "a message stands alone");
    }

    #[test]
    fn every_pair_has_an_order() {
        // Without music the timer leads, then the activity, then a download.
        let mut i = island();
        i.handle(Action::FocusStartPause);
        work(&mut i);
        i.downloads = vec![Download { name: "a".into(), bytes: 1, speed: 1.0, paused: false }];
        i.tick(101.0);
        i.tick(110.0);
        assert_eq!((i.compact(), i.beside()), (Compact::Focus, [Some(Compact::Activity), Some(Compact::Download)]));
        // Music leads all of them; two bubbles are the most.
        playing(&mut i);
        assert_eq!((i.compact(), i.beside()), (Compact::Media, [Some(Compact::Focus), Some(Compact::Activity)]));
        // Paused music steps back and leaves after a while.
        i.media.set_playing(false, 110.0);
        assert_eq!(i.compact(), Compact::Focus);
        i.focus.running = false;
        i.activity = None;
        assert_eq!((i.compact(), i.beside()), (Compact::Download, [Some(Compact::Media), None]));
        i.tick(145.0);
        assert_eq!(i.beside(), [None; 2]);
        // The volume covers the middle for a moment, the bubbles stay.
        playing(&mut i);
        i.show_hud(Hud::Volume { pct: 1, muted: false });
        assert_eq!((i.compact(), i.beside()[0]), (Compact::Hud, Some(Compact::Download)));
        // Voice typing gets the island for itself.
        i.voice = Voice::Transcribing;
        assert_eq!((i.compact(), i.beside()), (Compact::Voice, [None; 2]));
    }

    #[test]
    fn brightness_speaks_only_for_the_person() {
        let mut d = Dimmer::default();
        assert!(!d.news(40, None, 10.0), "the first report only tells the level");
        assert!(!d.news(40, None, 11.0), "nothing changed");
        assert!(d.news(50, Some((50, 80)), 12.0));
        assert!(!d.news(99, Some((50, 80)), 13.0), "the screen is not at 99");
        assert!(!d.news(50, Some((50, 80)), 13.1));
        d.quiet(20.0);
        assert!(!d.news(80, Some((50, 80)), 21.0), "the charger did this");
        assert!(d.news(70, Some((50, 70)), 25.0));
    }

    #[test]
    fn position_follows_the_player() {
        let mut m = Media { playing: true, duration: 200.0, position: 50.0, read_at: 100.0, ..Default::default() };
        m.set_rate(1.5, 102.0);
        assert!((m.position_now(104.0) - 55.0).abs() < 1e-9);
        m.set_rate(1.0, 104.0);
        // A small lag goes away without a jump, a large one at once.
        for i in 0..8 {
            m.sync_position(55.3 + i as f64, 104.0 + i as f64, false);
        }
        assert!((m.position_now(111.0) - 62.3).abs() < 0.03);
        m.sync_position(20.0, 112.0, false);
        assert_eq!(m.position_now(112.0), 20.0);
    }

    #[test]
    fn lyrics_of_another_version() {
        let mut i = island();
        playing(&mut i);
        i.media.duration = 230.0;
        i.media.position = 40.0;
        i.media.read_at = i.now;
        i.lyrics.lines = crate::lyrics::parse_lrc("[00:10.00]one\n[00:20.00]two");
        i.lyrics.candidates = vec![crate::lyrics::Candidate { duration: 200.0, ..Default::default() }];
        assert_eq!((i.current_lyric(), i.sung_line()), (Some(1), None), "the closed island does not guess");
        let fx = i.handle(Action::LyricHere(0));
        assert_eq!(fx, [Effect::SaveLyricOffset(-30.0)]);
        assert_eq!(i.sung_line(), Some(0));
        i.handle(Action::LyricHere(99));
    }

    #[test]
    fn an_alarm_rings_until_answered() {
        let mut i = island();
        let mon = 7 * 1440 + 419;
        assert!(!i.clock_minute(mon));
        i.type_alarm('7');
        i.handle(Action::AlarmAdd);
        i.type_alarm('9');
        i.type_alarm('3');
        i.type_alarm('0');
        for c in "Kuliah 2".chars() {
            i.type_alarm(c);
        }
        i.handle(Action::AlarmDays(crate::day::WORKDAYS));
        assert_eq!(i.handle(Action::AlarmAdd), [Effect::AlarmSave]);
        assert_eq!((i.alarms[0].at, i.alarms[1].at, i.alarms[1].label.as_str()), (420, 570, "Kuliah 2"));
        assert_eq!(i.next_alarm().map(|(a, m)| (a.at, m)), Some((420, 1)));
        i.expanded = true;
        assert!(i.clock_minute(mon + 1), "a single alarm is used up");
        assert_eq!((i.expanded, i.compact(), i.alarms[0].on), (false, Compact::Alarm, false));
        i.handle(Action::AlarmSnooze);
        assert_ne!(i.compact(), Compact::Alarm);
        assert!(i.next_wake(false) <= 60.0);
        i.tick(i.now + 299.0);
        assert!(i.ringing.is_none());
        i.tick(i.now + 2.0);
        assert_eq!(i.compact(), Compact::Alarm);
        i.handle(Action::Expand);
        assert!(i.ringing.is_none() && i.snoozed.is_none() && !i.expanded);
        // The other one repeats, also after the PC slept for a moment.
        assert!(!i.clock_minute(mon + 155));
        assert!(i.ringing.is_some() && i.alarms[1].on);
        i.tick(i.now + 121.0);
        assert!(i.ringing.is_none() && i.inbox[0].title.contains("09:30"), "stops by itself and leaves a message");
        // Found much later: only a message. A clock set back: nothing.
        i.clock_minute(mon + 1440 + 400);
        assert!(i.ringing.is_none() && i.inbox.len() == 2);
        i.clock_minute(mon + 1440);
        i.clock_minute(mon + 1440 + 1);
        assert_eq!(i.inbox.len(), 2);
    }

    #[test]
    fn alarm_times_are_typed_and_stepped() {
        let mut i = island();
        for (keys, at) in [("7", 420), ("12", 720), ("73", 423), ("730", 450), ("0730", 450), ("1930", 1170), ("0005", 5), ("2359", 1439), ("99", 549)] {
            i.draft = Draft::default();
            keys.chars().for_each(|c| i.type_alarm(c));
            assert_eq!(i.draft.at, at, "{keys}");
        }
        i.draft.at = 1438;
        i.handle(Action::AlarmStep(5));
        assert_eq!(i.draft.at, 0);
        i.handle(Action::AlarmStep(-60));
        assert_eq!(i.draft.at, 1380);
    }

    #[test]
    fn agents_lead_somewhere() {
        let mut i = island();
        let s = |id: &str, busy, waiting| crate::live::Session { slot: 1, id: id.into(), name: id.into(), busy, waiting, pid: 0, since: 0 };
        i.agents = vec![s("idle", false, false), s("a", false, false), s("b", true, false)];
        let (inbox, unread) = (i.inbox.len(), i.unread);
        let a = i.agents[1].clone();
        i.agent_news(&a, Some(240));
        assert_eq!((i.inbox.len(), i.unread), (inbox, unread), "the inbox stays free of it");
        assert_eq!(i.agent_rows().iter().map(|r| r.0.id.as_str()).collect::<Vec<_>>(), ["a", "b", "idle"]);
        // Two more while the first message shows become one.
        i.tick(100.1);
        for id in ["b", "idle"] {
            i.agent_news(&s(id, false, false), Some(60));
        }
        assert_eq!((i.toasts.len(), i.toasts[0].session.as_deref()), (1, Some("")));
        assert!(i.handle(Action::Expand).iter().any(|e| matches!(e, Effect::AgentOpen(id) if id == "a")));
        assert!(!i.expanded && !i.done.iter().any(|d| d.0 == "a"));
        i.toasts.clear();
        i.agents = vec![s("a", false, false), s("b", false, true)];
        i.done.clear();
        assert_eq!(i.agent_click(), Action::AgentOpen("b".into()));
        i.agents[1].waiting = false;
        assert_eq!(i.agent_click(), Action::AgentPage(0));
        assert_eq!(i.beside(), [None, None]);
    }

    #[test]
    fn cities_go_both_ways() {
        let mut i = island();
        i.handle(Action::CityStep(1));
        assert_eq!(i.cfg.city, "jakarta");
        for k in ["seoul", "london", "tokyo"] {
            i.cfg.add_place(crate::day::city(k).place());
        }
        let first = i.cfg.city.clone();
        i.handle(Action::CityStep(1));
        assert_ne!(i.cfg.city, first);
        i.handle(Action::CityStep(-1));
        assert_eq!(i.cfg.city, first);
        i.handle(Action::CityStep(-1));
        i.handle(Action::CityStep(1));
        assert_eq!(i.cfg.city, first);
        i.cfg.remove_place("tokyo");
        assert_eq!(i.cfg.place().unwrap().key, "seoul");
        i.cfg.remove_place("london");
        i.cfg.remove_place("seoul");
        assert!(i.cfg.place().is_none());
    }

    #[test]
    fn a_new_download_shows_itself_first() {
        let mut i = island();
        playing(&mut i);
        i.tick(100.5);
        i.downloads = vec![Download { name: "a".into(), bytes: 1, speed: 1.0, paused: false }];
        i.tick(101.0);
        assert_eq!(i.compact(), Compact::Download);
        assert!(i.next_wake(true) <= 4.02);
        i.tick(105.1);
        assert_eq!((i.compact(), i.beside()[0]), (Compact::Media, Some(Compact::Download)));
    }

    #[test]
    fn bubbles_keep_their_side() {
        let mut i = island();
        playing(&mut i);
        work(&mut i);
        i.handle(Action::FocusStartPause);
        i.tick(101.0);
        let mut t = 110.0;
        let run = |i: &mut Island, t: &mut f64| {
            for _ in 0..200 {
                *t += 0.016;
                i.tick(*t);
            }
        };
        run(&mut i, &mut t);
        assert_eq!((i.bubbles[0].what, i.bubbles[1].what), (Compact::Activity, Compact::Focus), "the build was out first and stays");
        i.activity = None;
        run(&mut i, &mut t);
        assert_eq!((i.bubbles[0].grow.value, i.bubbles[1].what), (0.0, Compact::Focus));
        assert!(!i.morphing());
    }

    #[test]
    fn copied_and_agents_are_bubbles() {
        let mut i = island();
        i.copied_until = 101.5;
        assert_eq!((i.compact(), i.beside()[0]), (Compact::Idle, Some(Compact::Copied)));
        i.tick(102.0);
        i.agents = vec![crate::live::Session { slot: 1, id: "a".into(), name: "x".into(), busy: true, waiting: false, pid: 0, since: 0 }];
        assert_eq!(i.beside(), [Some(Compact::Agent), None]);
        i.cfg.agent_bubble = false;
        assert_eq!(i.beside(), [None; 2]);
    }

    #[test]
    fn any_focus_length() {
        let mut i = island();
        for (d, m) in [(5, 30), (5, 35), (-5, 30)] {
            i.handle(Action::FocusStep(d));
            assert_eq!(i.cfg.focus_minutes, m);
        }
        i.type_minutes(9);
        i.type_minutes(0);
        assert_eq!((i.cfg.focus_minutes, i.focus.left), (90, 5400.0));
        i.handle(Action::FocusStep(-5));
        i.handle(Action::FocusMinutes(37));
        i.handle(Action::FocusStep(-5));
        assert_eq!(i.cfg.focus_minutes, 35);
        i.handle(Action::FocusMinutes(1));
        i.handle(Action::FocusStep(-5));
        assert_eq!(i.cfg.focus_minutes, 1, "never below a minute");
        i.handle(Action::FocusMinutes(900));
        assert_eq!(i.cfg.focus_minutes, 180);
        // A running round follows the new length and keeps what is done.
        i.handle(Action::FocusMinutes(20));
        i.handle(Action::FocusStartPause);
        i.tick(100.0 + 600.0);
        i.handle(Action::FocusMinutes(30));
        assert_eq!(i.focus.remaining(i.now), 1200.0);
        i.handle(Action::FocusMinutes(5));
        assert_eq!((i.cfg.focus_minutes, i.focus.remaining(i.now)), (11, 60.0), "it never cuts a round off");
        i.cfg.focus_auto = true;
        i.tick(761.0);
        assert!(i.focus.running && i.focus.phase == Phase::Break && i.chime);
        i.handle(Action::FocusSkip);
        assert!(i.focus.phase == Phase::Work && i.focus.running);
    }

    #[test]
    fn focus_cycle() {
        let mut i = island();
        i.handle(Action::FocusMinutes(5));
        i.handle(Action::FocusStartPause);
        assert!(i.focus.running);
        i.tick(100.0 + 5.0 * 60.0 + 0.5);
        assert!(!i.focus.running);
        assert_eq!(i.focus.phase, Phase::Break);
        assert_eq!(i.focus.rounds, 1);
        assert!(i.toast.is_some());
    }

    #[test]
    fn toasts_queue_and_settings_cycle() {
        let mut i = island();
        for n in 0..3 {
            i.push_toast(ToastKind::Info, &format!("t{n}"), "");
        }
        assert_eq!(i.toast.as_ref().unwrap().title, "t0");
        assert_eq!(i.toasts.len(), 2);
        i.tick(104.0);
        assert_eq!(i.toast.as_ref().unwrap().title, "t1");
        assert!(i.handle(Action::Toggle(Setting::Autostart)).contains(&Effect::ApplyAutostart(true)));
    }

    #[test]
    fn toast_after_a_long_rest_is_shown() {
        // The host keeps `now` current even when nothing was drawn for a while.
        let mut i = island();
        i.now = 160.0;
        i.push_toast(ToastKind::Info, "Hi", "");
        i.tick(160.02);
        assert_eq!(i.compact(), Compact::Toast);
    }

    #[test]
    fn paused_music_makes_room_for_the_clock() {
        let mut i = island();
        i.media.available = true;
        i.media.title = "Song".into();
        i.media.set_playing(true, 100.0);
        assert!(i.animating());
        i.media.set_playing(false, 110.0);
        i.tick(120.0);
        assert_eq!(i.compact(), Compact::Media);
        assert!(i.next_wake(true) <= 20.02);
        i.tick(141.0);
        assert_eq!(i.compact(), Compact::Idle);
    }

    #[test]
    fn lists_scroll_only_as_far_as_they_go() {
        let mut i = island();
        i.tab = Tab::Inbox;
        i.inbox = (0..7).map(|_| Notice { at: 0, kind: ToastKind::Info, title: String::new(), body: String::new(), go: None, file: None, icon: None }).collect();
        (0..9).for_each(|_| i.wheel(false));
        assert_eq!(i.scroll, 2);
        i.inbox.truncate(4);
        assert_eq!(i.first_row(4, 4), 0);
        i.wheel(true);
        assert_eq!(i.scroll, 1);
    }

    #[test]
    fn a_message_leads_to_its_section() {
        let mut i = island();
        i.push_toast(ToastKind::File, "a", "");
        i.handle(Action::Expand);
        assert_eq!((i.tab, i.expanded, i.toast.is_none()), (Tab::Transfer, true, true));
        i.expanded = false;
        i.push_toast(ToastKind::Info, "b", "");
        i.handle(Action::Expand);
        assert_eq!((i.tab, i.unread), (Tab::Inbox, 0));
    }

    #[test]
    fn sleep_and_quit_ask_once_more() {
        let mut i = island();
        assert!(i.handle(Action::Sleep).is_empty());
        assert!(i.handle(Action::Quit).is_empty());
        assert_eq!(i.handle(Action::Quit), vec![Effect::Quit]);
        i.handle(Action::Sleep);
        i.now += 5.0;
        assert!(i.handle(Action::Sleep).is_empty());
        assert_eq!(i.handle(Action::Sleep), vec![Effect::Sleep]);
    }

    #[test]
    fn a_glass_can_be_taken_back() {
        let mut i = island();
        i.handle(Action::WaterSet(4));
        assert_eq!(i.day.water, 4);
        i.handle(Action::WaterSet(4));
        assert_eq!(i.day.water, 3);
    }

    #[test]
    fn small_clock_errors_do_not_move_the_song() {
        let mut m = Media { duration: 200.0, ..Default::default() };
        m.set_playing(true, 10.0);
        m.sync_position(5.2, 15.0, false);
        assert!((m.position_now(15.0) - 5.07).abs() < 0.001, "taken over in part, without a jump");
        m.sync_position(50.0, 15.0, false);
        assert_eq!(m.position_now(16.0), 51.0);
        m.hold_until = 20.0;
        m.sync_position(5.0, 16.0, false);
        assert_eq!(m.position_now(16.0), 51.0, "a jump the person made is kept");
        m.sync_position(0.0, 16.0, true);
        assert_eq!(m.position_now(16.0), 0.0, "a new song starts over");
    }

    #[test]
    fn choosing_a_language_or_shape_twice_changes_nothing() {
        let mut i = island();
        i.handle(Action::Language(true));
        i.handle(Action::Language(true));
        i.handle(Action::Shape(Shape::Notch));
        i.handle(Action::Shape(Shape::Notch));
        assert!(i.en() && i.cfg.shape == Shape::Notch);
    }

    #[test]
    fn media_clock() {
        let mut i = island();
        i.media.available = true;
        i.media.duration = 200.0;
        i.media.position = 10.0;
        i.media.read_at = 100.0;
        i.media.playing = true;
        i.tick(105.0);
        assert!((i.media.position_now(i.now) - 15.0).abs() < 1e-9);
        i.media.can_seek = true;
        assert_eq!(i.handle(Action::Seek(0.5)), vec![Effect::MediaSeek(100.0)]);
    }
}
