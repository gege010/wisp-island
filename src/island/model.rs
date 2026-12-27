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
}

impl Media {
    pub fn position_now(&self, now: f64) -> f64 {
        let p = if self.playing { self.position + (now - self.read_at) } else { self.position };
        if self.duration > 0.0 { p.clamp(0.0, self.duration) } else { p.max(0.0) }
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
    Warn,
    Done,
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub kind: ToastKind,
    pub title: String,
    pub body: String,
    pub until: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Download {
    pub name: String,
    pub bytes: u64,
    pub speed: f64,
}

#[derive(Clone, Debug)]
pub struct Notice {
    pub at: u64,
    pub kind: ToastKind,
    pub title: String,
    pub body: String,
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
    Done(String),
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
    Shape,
    Language,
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
    Monitor,
    Weather,
    SysPill,
    CodexAuto,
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
    OpenSettings,
    OpenFolder,
    Quit,
    TourNext,
    TourSkip,
    #[allow(dead_code)]
    DismissToast,
    WaterAdd,
    TodoToggle(u64),
    TodoEdit,
    CityNext,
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
    PickFileForShelf,
    Hotspot,
    SetAudioOut(String),
    ToggleMic,
    Ping,
    Screenshot,
    Lock,
    Sleep,
    Voice,
    OpenSettings,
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
    pub now: f64,
    pub clock: String,
    pub date: String,
    pub media: Media,
    pub lyrics: Lyrics,
    pub hud: Option<(Hud, f64)>,
    pub activity: Option<Activity>,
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
    pub pulse_note: String,
    pub pulse_syncing: bool,
    pub expanded: bool,
    pub tab: Tab,
    pub peek: bool,
    pub hidden_fullscreen: bool,
    pub hover: Option<(f32, f32)>,
    #[allow(dead_code)]
    pub pressed: bool,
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
            clock: "--:--".into(),
            date: String::new(),
            media: Media::default(),
            lyrics: Lyrics::default(),
            hud: None,
            activity: None,
            activity_done: None,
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
            pulse_note: String::new(),
            pulse_syncing: false,
            expanded: false,
            tab: Tab::Music,
            peek: false,
            hidden_fullscreen: false,
            hover: None,
            pressed: false,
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
        if self.media.available && (self.media.playing || !self.media.title.is_empty()) {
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

    pub fn target_size(&self) -> (f32, f32, f32) {
        if self.expanded {
            let h = match self.tab {
                Tab::Music => 280.0,
                Tab::Today => 420.0,
                Tab::Inbox => 330.0,
                Tab::Transfer => 352.0,
                Tab::Focus => 280.0,
                Tab::Agent => 372.0,
                Tab::Controls => 340.0,
                Tab::Settings => 486.0,
            };
            return (EXPANDED_W, h, 34.0);
        }
        let (w, h) = match self.compact() {
            Compact::Idle => (if self.cfg.clock_date { 176.0 } else { 124.0 } + if self.cfg.sys_pill { 112.0 } else { 0.0 }, 34.0),
            Compact::Peek => (if self.media.playing { 86.0 } else { 64.0 }, 12.0),
            Compact::Media => {
                if self.current_lyric().is_some() {
                    (360.0, if self.cfg.translate && !self.lyrics.translated.is_empty() { 48.0 } else { 36.0 })
                } else {
                    (300.0, 36.0)
                }
            }
            Compact::Hud => (284.0, 38.0),
            Compact::Activity | Compact::Download => (320.0, 38.0),
            Compact::Focus => (220.0, 36.0),
            Compact::Watch => (196.0, 34.0),
            Compact::Toast => (392.0, 78.0),
            Compact::Voice => (300.0, 40.0),
            Compact::Tour => (440.0, 168.0),
        };
        (w, h, if h > 60.0 { 28.0 } else { h / 2.0 })
    }

    /// Advances animation; returns true while anything is moving.
    pub fn tick(&mut self, now: f64) -> bool {
        let dt = (now - self.now).clamp(0.0, 0.05) as f32;
        self.now = now;
        if let Some(t) = &self.toast {
            if t.until <= now {
                self.toast = self.toasts.pop_front().map(|mut t| {
                    t.until = now + 3.6;
                    t
                });
            }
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
            self.lyric_anim.snap(0.0);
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
        if self.media.playing || matches!(self.voice, Voice::Listening { .. }) {
            self.eq_phase = (self.eq_phase + dt * 6.0) % (std::f32::consts::TAU * 8.0);
        }
        moving
    }

    /// Whether the host must keep drawing frames without new events.
    /// True while the island's shape is still moving (open, close, resize).
    pub fn morphing(&self) -> bool {
        !(self.shape.w.settled() && self.shape.h.settled() && self.shape.r.settled() && self.shape.content.settled() && self.lyric_anim.settled())
    }

    pub fn animating(&self) -> bool {
        !(self.shape.w.settled() && self.shape.h.settled() && self.shape.content.settled() && self.lyric_anim.settled())
            || matches!(self.voice, Voice::Listening { .. } | Voice::Transcribing | Voice::Preparing(_))
            || (self.media.playing && matches!(self.compact(), Compact::Media) && !self.expanded)
    }

    /// Seconds until the next scheduled change (clock, toast, timer), so the
    /// host can sleep instead of polling.
    pub fn next_wake(&self) -> f64 {
        let mut next = 60.0 - (self.now % 60.0);
        if let Some(t) = &self.toast {
            next = next.min(t.until - self.now);
        }
        if let Some((_, u)) = &self.hud {
            next = next.min(u - self.now);
        }
        if self.focus.running {
            next = next.min(1.0);
        }
        if self.media.playing && (self.expanded || self.current_lyric().is_some()) {
            next = next.min(0.25);
        }
        next.max(0.016)
    }

    pub fn push_toast(&mut self, kind: ToastKind, title: &str, body: &str) {
        self.inbox.insert(0, Notice { at: crate::pulse::now(), kind, title: title.into(), body: body.into() });
        self.inbox.truncate(60);
        if !self.expanded || self.tab != Tab::Inbox {
            self.unread += 1;
        }
        if !self.cfg.notifications {
            return;
        }
        let t = Toast { kind, title: title.into(), body: body.into(), until: self.now + 3.6 };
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
        self.push_toast(ToastKind::Done, &title, &body);
    }

    pub fn handle(&mut self, action: Action) -> Vec<Effect> {
        let en = self.en();
        let mut fx = Vec::new();
        match action {
            Action::Expand => {
                self.expanded = true;
                if self.tab == Tab::Inbox {
                    self.unread = 0;
                }
            }
            Action::Collapse => self.expanded = false,
            Action::Tab(t) => {
                self.tab = t;
                self.expanded = true;
                if t == Tab::Inbox {
                    self.unread = 0;
                }
            }
            Action::PlayPause => {
                self.media.position = self.media.position_now(self.now);
                self.media.read_at = self.now;
                self.media.playing = !self.media.playing;
                fx.push(Effect::MediaPlayPause);
            }
            Action::Next => fx.push(Effect::MediaNext),
            Action::Prev => fx.push(Effect::MediaPrev),
            Action::Seek(f) => {
                if self.media.duration > 0.0 && self.media.can_seek {
                    let pos = self.media.duration * f.clamp(0.0, 1.0) as f64;
                    self.media.position = pos;
                    self.media.read_at = self.now;
                    fx.push(Effect::MediaSeek(pos));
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
            Action::PulseSource(i) => self.pulse_source = i.min(2),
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
                    Setting::Shape => c.shape = if c.shape == Shape::Pill { Shape::Notch } else { Shape::Pill },
                    Setting::Language => c.language = if c.language == "en" { "id".into() } else { "en".into() },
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
                    Setting::CodexAuto => c.codex_auto = !c.codex_auto,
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
                if matches!(s, Setting::Shape) {
                    fx.push(Effect::Reposition);
                }
                fx.push(Effect::SaveSettings);
            }
            Action::TransferToggle => fx.push(Effect::Transfer(!self.transfer.running)),
            Action::TransferOpenFile(id) => fx.push(Effect::OpenShelfItem(id)),
            Action::TransferRemove(id) => fx.push(Effect::RemoveShelfItem(id)),
            Action::TransferCopyLink => {
                if !self.transfer.url.is_empty() {
                    fx.push(Effect::CopyText(self.transfer.url.clone()));
                    self.push_toast(ToastKind::Info, l(en, "Link copied", "Tautan disalin"), &self.transfer.url.clone());
                }
            }
            Action::TransferAddFile => fx.push(Effect::PickFileForShelf),
            Action::TransferHotspot => fx.push(Effect::Hotspot),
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
            Action::Sleep => fx.push(Effect::Sleep),
            Action::VoiceToggle => fx.push(Effect::Voice),
            Action::OpenSettings => fx.push(Effect::OpenSettings),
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

    pub fn apply_agent(&mut self, cmd: crate::agent::Command) {
        use crate::agent::Command as C;
        let en = self.en();
        match cmd {
            C::Activity { title, detail, progress } => {
                self.activity = Some(Activity { title, detail, progress });
                self.activity_done = None;
            }
            C::ClearActivity { message } => {
                let title = self.activity.take().map(|a| a.title).unwrap_or_default();
                let msg = message.unwrap_or_else(|| format!("{} {}", title, l(en, "finished", "selesai")).trim().to_string());
                self.activity_done = Some((msg.clone(), self.now + 3.0));
                self.inbox.insert(0, Notice { at: crate::pulse::now(), kind: ToastKind::Agent, title: "Agent".into(), body: msg });
            }
            C::Toast { title, body } => self.push_toast(ToastKind::Agent, &title, &body),
            C::Note { text, title } => {
                let t = title.unwrap_or_else(|| l(en, "New note", "Catatan baru").into());
                self.push_toast(ToastKind::Agent, &t, &text);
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
        i.apply_agent(crate::agent::Command::Activity { title: "Build".into(), detail: None, progress: Some(10) });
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
