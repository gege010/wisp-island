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
    pub can_seek: bool,
    /// When playback stopped; a paused song leaves the closed island after a while.
    pub paused_at: f64,
    /// Until then a position just chosen by the person beats what the player
    /// reports, because players answer a jump with a delay.
    pub hold_until: f64,
}

/// How long a paused song stays in the closed island, in seconds.
pub const PAUSED_FOR: f64 = 30.0;
/// How long the mouse rests before the idle island shows more.
const GLANCE_AFTER: f64 = 0.28;
/// An activity without news for this long is over.
const ACTIVITY_FOR: f64 = 20.0 * 60.0;

impl Media {
    pub fn position_now(&self, now: f64) -> f64 {
        let p = if self.playing { self.position + (now - self.read_at) } else { self.position };
        if self.duration > 0.0 { p.clamp(0.0, self.duration) } else { p.max(0.0) }
    }
    /// Takes a position the player reported. Small differences come from the
    /// player's coarse clock and would make the bar and lyrics jump, so they
    /// are ignored.
    pub fn sync_position(&mut self, reported: f64, now: f64, force: bool) {
        let off = (self.position_now(now) - reported).abs();
        if !force && (off < 0.4 || now < self.hold_until) {
            return;
        }
        self.position = reported;
        self.read_at = now;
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

#[derive(Clone, Debug)]
pub struct Toast {
    pub kind: ToastKind,
    pub title: String,
    pub body: String,
    pub until: f64,
    /// The section a click leads to.
    pub go: Option<Tab>,
    /// The file a click shows in its folder.
    pub file: Option<std::path::PathBuf>,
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

#[derive(Clone, Debug)]
pub struct Notice {
    pub at: u64,
    pub kind: ToastKind,
    pub title: String,
    pub body: String,
    /// The section a click leads to.
    pub go: Option<Tab>,
    /// The file a click shows in its folder.
    pub file: Option<std::path::PathBuf>,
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
    Monitor,
    Weather,
    SysPill,
    CodexAuto,
    ClaudeAuto,
    AgentDone,
    OnlineCovers,
    Clock24,
    UpdateCheck,
    ReduceMotion,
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
    FocusStartPause,
    FocusReset,
    FocusMinutes(u32),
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
    CityNext,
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
    SaveSettings,
    SaveLyricOffset(f64),
    Translate,
    PulseSync(usize),
    Transfer(bool),
    OpenShelfItem(String),
    RemoveShelfItem(String),
    CopyText(String),
    Reveal(std::path::PathBuf),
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
}

pub fn l<'a>(en: bool, english: &'a str, indonesian: &'a str) -> &'a str {
    if en { english } else { indonesian }
}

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

    /// The single thing the compact island shows right now.
    pub fn compact(&self) -> Compact {
        if matches!(self.voice, Voice::Listening { .. } | Voice::Transcribing | Voice::Preparing(_)) {
            return Compact::Voice;
        }
        if self.tour.is_some() {
            return Compact::Tour;
        }
        if let Some(t) = &self.toast {
            if t.until > self.now {
                return Compact::Toast;
            }
        }
        if let Some((_, until)) = &self.hud {
            if *until > self.now {
                return Compact::Hud;
            }
        }
        if self.activity.is_some() || self.activity_done.as_ref().is_some_and(|(_, u)| *u > self.now) {
            return Compact::Activity;
        }
        if self.cfg.downloads && !self.downloads.is_empty() {
            return Compact::Download;
        }
        if self.focus.running {
            return Compact::Focus;
        }
        if self.peek {
            return Compact::Peek;
        }
        let m = &self.media;
        if m.available && (m.playing || !m.title.is_empty() && self.now - m.paused_at < PAUSED_FOR) {
            return Compact::Media;
        }
        if let Some(w) = self.cfg.pulse_watch {
            if !self.pulse[w].is_empty() {
                return Compact::Watch;
            }
        }
        Compact::Idle
    }

    pub fn current_lyric(&self) -> Option<usize> {
        if !self.cfg.lyrics || self.lyrics.lines.is_empty() {
            return None;
        }
        crate::lyrics::line_at(&self.lyrics.lines, self.media.position_now(self.now) + self.lyrics.offset)
    }

    /// The line for the closed island. In an instrumental part there is none,
    /// and the song's name says more than a lone note.
    pub fn sung_line(&self) -> Option<usize> {
        self.current_lyric().filter(|&i| self.lyrics.lines[i].text.chars().any(char::is_alphanumeric))
    }

    pub fn target_size(&self) -> (f32, f32, f32) {
        if self.expanded {
            let h = match self.tab {
                Tab::Music => 304.0,
                Tab::Today => 414.0,
                Tab::Inbox => 330.0,
                Tab::Transfer => 352.0,
                Tab::Focus => 304.0,
                Tab::Agent => 396.0,
                Tab::Controls => 340.0,
                Tab::Settings => 486.0,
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
            Compact::Tour => (440.0, 168.0),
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
        !(self.shape.w.settled() && self.shape.h.settled() && self.shape.r.settled() && self.shape.content.settled() && self.lyric_anim.settled())
    }

    /// Something small keeps moving: music dots, a spinner, the voice level.
    fn ambient(&self) -> bool {
        if self.expanded {
            return self.tab == Tab::Music && self.media.available && self.media.playing;
        }
        match self.compact() {
            Compact::Media => self.media.playing,
            Compact::Activity => self.activity.as_ref().is_some_and(|a| a.progress.is_none()),
            Compact::Voice | Compact::Download => true,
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

    /// The outcome of something the person just did. It shows even when
    /// banners are off, or the button would seem to do nothing. The inbox
    /// stays free of it.
    pub fn answer(&mut self, kind: ToastKind, title: &str, body: &str) {
        self.banner(kind, title, body, None);
    }

    /// Keeps a message in the inbox without a banner or an unread dot.
    pub fn keep(&mut self, kind: ToastKind, title: &str, body: &str) {
        self.inbox.insert(0, Notice { at: crate::pulse::now(), kind, title: title.into(), body: body.into(), go: None, file: None });
        self.inbox.truncate(60);
    }

    fn banner(&mut self, kind: ToastKind, title: &str, body: &str, go: Option<Tab>) {
        let mut t = Toast { kind, title: title.into(), body: body.into(), until: 0.0, go, file: None };
        t.until = self.now + t.shown_for();
        if self.toast.as_ref().is_some_and(|t| t.until > self.now) {
            if self.toasts.len() < 5 {
                self.toasts.push_back(t);
            }
        } else {
            self.toast = Some(t);
        }
    }

    pub fn show_hud(&mut self, hud: Hud) {
        if self.cfg.hud {
            self.hud = Some((hud, self.now + 1.8));
        }
    }

    pub fn set_focus_minutes(&mut self, m: u32) {
        self.cfg.focus_minutes = m;
        if !self.focus.running {
            self.focus.phase = Phase::Work;
            self.focus.left = m as f64 * 60.0;
            self.focus.total = self.focus.left;
        }
    }

    fn finish_focus_phase(&mut self) {
        let en = self.en();
        let (next, mins, title, body) = match self.focus.phase {
            Phase::Work => {
                self.focus.rounds += 1;
                (Phase::Break, self.cfg.break_minutes, l(en, "Focus done", "Fokus selesai"), l(en, "Time for a short break", "Waktunya istirahat sebentar"))
            }
            Phase::Break => (Phase::Work, self.cfg.focus_minutes, l(en, "Break over", "Istirahat selesai"), l(en, "Ready for the next round", "Siap untuk ronde berikutnya")),
        };
        let (title, body) = (title.to_string(), body.to_string());
        self.focus.phase = next;
        self.focus.total = mins as f64 * 60.0;
        self.focus.left = self.focus.total;
        self.focus.running = false;
        self.push_toast_to(ToastKind::Done, &title, &body, Some(Tab::Focus));
    }

    /// The person pressed this a moment ago and is asked to confirm.
    pub fn is_sure(&self, a: &Action) -> bool {
        self.sure.as_ref().is_some_and(|(b, until)| a == b && *until > self.now)
    }

    /// Rows of the open list and how many fit, for the mouse wheel.
    pub fn list_len(&self) -> (usize, usize) {
        match self.tab {
            Tab::Inbox => (self.inbox.len(), 4 - if self.cfg.downloads { self.downloads.len().min(2) } else { 0 }),
            Tab::Transfer if self.transfer.running => (self.transfer.items.len(), 3),
            Tab::Today => (self.day.todos.len(), 3),
            _ => (0, 0),
        }
    }

    pub fn wheel(&mut self, up: bool) {
        let (n, fit) = self.list_len();
        self.scroll = if up { self.scroll.saturating_sub(1) } else { (self.scroll + 1).min(n.saturating_sub(fit)) };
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
                if self.compact() == Compact::Toast {
                    // A click on a message opens what it is about.
                    let t = self.toast.take();
                    if let Some(f) = t.as_ref().and_then(|t| t.file.clone()) {
                        self.unread = self.unread.saturating_sub(1);
                        fx.push(Effect::Reveal(f));
                        return fx;
                    }
                    self.tab = t.and_then(|t| t.go).unwrap_or(Tab::Inbox);
                    self.scroll = 0;
                } else if self.compact() == Compact::Download {
                    self.tab = Tab::Inbox;
                    self.scroll = 0;
                }
                self.expanded = true;
                if self.tab == Tab::Inbox {
                    self.unread = 0;
                }
            }
            Action::Collapse => self.expanded = false,
            Action::Tab(t) => {
                self.tab = t;
                self.scroll = 0;
                self.expanded = true;
                if t == Tab::Inbox {
                    self.unread = 0;
                }
            }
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
                    if self.cfg.translate {
                        fx.push(Effect::Translate);
                    }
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
                    Setting::Autostart => {
                        c.autostart = !c.autostart;
                        fx.push(Effect::ApplyAutostart(c.autostart));
                    }
                    Setting::Monitor => {
                        let n = self.monitors.max(1);
                        c.monitor = match c.monitor.as_str() {
                            "primary" => "cursor".into(),
                            "cursor" if n > 1 => "1".into(),
                            "cursor" => "primary".into(),
                            m => match m.parse::<usize>() {
                                Ok(i) if i < n => (i + 1).to_string(),
                                _ => "primary".into(),
                            },
                        };
                        fx.push(Effect::Reposition);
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
            Action::CityNext => {
                let i = crate::day::CITIES.iter().position(|c| c.key == self.cfg.city).unwrap_or(0);
                self.cfg.city = crate::day::CITIES[(i + 1) % crate::day::CITIES.len()].key.into();
                self.day.weather = None;
                fx.push(Effect::SaveSettings);
                fx.push(Effect::Weather);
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
    Tour,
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
        assert_eq!(i.compact(), Compact::Activity);
        i.push_toast(ToastKind::Info, "Hi", "there");
        assert_eq!(i.compact(), Compact::Toast);
        assert_eq!(i.unread, 1);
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
        i.monitors = 2;
        let mons: Vec<String> = (0..4).map(|_| { i.handle(Action::Toggle(Setting::Monitor)); i.cfg.monitor.clone() }).collect();
        assert_eq!(mons, ["cursor", "1", "2", "primary"]);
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
        i.inbox = (0..6).map(|_| Notice { at: 0, kind: ToastKind::Info, title: String::new(), body: String::new(), go: None, file: None }).collect();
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
        assert_eq!(m.position_now(15.0), 5.0);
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
