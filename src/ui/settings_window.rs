//! The settings window: a calm counterpart to the island, light or dark like
//! Windows. Pages are lists of rows, each with a title, a short explanation
//! and one control, so everything is set in the same way.

use std::path::Path;

use tiny_skia::Pixmap;

use crate::config::{Settings, Shape};
use crate::gfx::{Canvas, Color, rect_contains};
use crate::icons::{self, Icon};
use crate::island::model::{Action, Hit, Setting, l, Voice};
use crate::text::{Align, Text, Weight};
use crate::day::Place;
use crate::theme::WHITE;

pub const W: f32 = 900.0;
pub const H: f32 = 640.0;
const SIDE: f32 = 208.0;
/// Height of a row whose explanation fits on one line.
const ROW: f32 = 50.0;
/// Where a page's content starts, under its heading.
const TOP: f32 = 94.0;
/// To-dos shown at once; the wheel scrolls to the others.
pub const TODO_ROWS: usize = 9;
/// Cities shown at once on the Today page.
pub const PLACE_ROWS: usize = 4;

pub struct Palette {
    pub side: Color,
    pub ink: Color,
    bg: Color,
    card: Color,
    muted: Color,
    faint: Color,
    border: Color,
    divider: Color,
    trough: Color,
    /// The chosen segment.
    thumb: Color,
    hover: Color,
    side_hover: Color,
    off: Color,
    accent: Color,
    tint: Color,
    /// Text on `tint`.
    tint_ink: Color,
    danger: Color,
    danger_bg: Color,
    /// Text on `ink`.
    on_ink: Color,
}

static LIGHT: Palette = Palette {
    side: (238, 239, 236, 255),
    ink: (22, 24, 23, 255),
    bg: (248, 249, 247, 255),
    card: (255, 255, 255, 255),
    muted: (96, 100, 98, 255),
    faint: (112, 117, 114, 255),
    border: (225, 228, 224, 255),
    divider: (237, 239, 236, 255),
    trough: (235, 237, 234, 255),
    thumb: (255, 255, 255, 255),
    hover: (246, 248, 246, 255),
    side_hover: (228, 230, 226, 255),
    off: (207, 211, 208, 255),
    accent: (18, 146, 110, 255),
    tint: (224, 243, 235, 255),
    tint_ink: (10, 96, 71, 255),
    danger: (194, 56, 46, 255),
    danger_bg: (251, 233, 230, 255),
    on_ink: (255, 255, 255, 255),
};

static DARK: Palette = Palette {
    side: (21, 23, 26, 255),
    ink: (238, 240, 241, 255),
    bg: (28, 30, 34, 255),
    card: (37, 40, 45, 255),
    muted: (166, 171, 177, 255),
    faint: (142, 148, 156, 255),
    border: (51, 55, 61, 255),
    divider: (47, 51, 57, 255),
    trough: (26, 28, 32, 255),
    thumb: (62, 67, 75, 255),
    hover: (44, 47, 53, 255),
    side_hover: (32, 35, 39, 255),
    off: (78, 83, 91, 255),
    accent: (74, 208, 164, 255),
    tint: (31, 60, 52, 255),
    tint_ink: (126, 232, 196, 255),
    danger: (255, 138, 128, 255),
    danger_bg: (66, 38, 38, 255),
    on_ink: (22, 24, 27, 255),
};

/// Whether a point is in the To-do page's text field.
pub fn in_input(page: Page, p: (f32, f32)) -> bool {
    match page {
        Page::Todo => rect_contains(SIDE + 32.0, TOP, W - SIDE - 64.0 - 230.0, 40.0, p),
        Page::Today => rect_contains(SIDE + 32.0, TOP + 2.0 * ROW + 56.0, W - SIDE - 64.0 - 200.0, 40.0, p),
        _ => false,
    }
}

pub fn palette(dark: bool) -> &'static Palette {
    if dark { &DARK } else { &LIGHT }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    General,
    Look,
    Island,
    Music,
    Clipboard,
    Focus,
    Today,
    Todo,
    Phone,
    Agent,
    Voice,
    About,
}

pub const PAGES: [Page; 12] = [Page::General, Page::Look, Page::Island, Page::Music, Page::Clipboard, Page::Focus, Page::Today, Page::Todo, Page::Phone, Page::Agent, Page::Voice, Page::About];

#[derive(Clone, Debug, PartialEq)]
pub enum WinAction {
    Page(Page),
    Toggle(Setting),
    /// Something the island itself knows how to do.
    Do(Action),
    Monitor(String),
    Theme(&'static str),
    Ink(&'static str),
    Size(u32),
    Alert(u8),
    VoiceModel(String),
    VoiceLanguage(String),
    VoiceKeys(String),
    /// Try voice typing here, or finish the try.
    VoiceTry,
    VoiceDownload,
    MicSettings,
    CopyExample,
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
    /// A place of the search result.
    PlacePick(usize),
    PlaceUse(String),
    PlaceDelete(String),
    PlaceClear,
    Locate,
    CityMode(bool),
    Water(u32),
    Eye(u32),
    Tone(&'static str),
    Snooze(u32),
    TodoAdd,
    TodoDaily,
    TodoToggle(u64),
    TodoDelete(u64),
    TodoUndo,
    InstallUpdate,
    AgentConnect(crate::agents::Kind),
    AgentDisconnect(crate::agents::Kind),
}

/// What the city search found.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Found {
    #[default]
    Waiting,
    None,
    Offline,
    Some(Vec<Place>),
}

pub struct WinState {
    pub page: Page,
    pub hover: Option<(f32, f32)>,
    /// The mouse button is down.
    pub pressed: bool,
    /// The control chosen with the Tab key.
    pub focus_at: Option<usize>,
    /// The to-do deleted last, while it can still be brought back.
    pub deleted: Option<crate::day::Todo>,
    pub dark: bool,
    pub monitors: usize,
    pub transfer_on: bool,
    pub transfer_url: String,
    pub voice_ready: bool,
    pub voice: Voice,
    /// What the last try heard.
    pub voice_said: Option<String>,
    /// Another program already owns the voice typing shortcut.
    pub voice_key_taken: bool,
    /// Another program already owns Alt+Shift+V.
    pub clip_key_taken: bool,
    pub mic: String,
    pub update: Option<String>,
    /// The last update check found nothing newer.
    pub checked: bool,
    pub note: String,
    /// The to-do being typed on the Tasks page.
    pub input: String,
    pub input_daily: bool,
    /// First to-do shown, for long lists.
    pub scroll: usize,
    /// The Today page edits the world clock instead of your city.
    pub world_mode: bool,
    /// The city being typed on the Today page, and what was found for it.
    pub query: String,
    pub found: Found,
    /// Windows is asked where this PC is.
    pub locating: bool,
    pub todos: Vec<crate::day::Todo>,
    pub agents: Vec<crate::agents::Agent>,
    /// The agent being connected or disconnected right now.
    pub busy: Option<crate::agents::Kind>,
    /// The codex.exe used for quota reads.
    pub codex: Option<String>,
    /// Claude Code's program was found, so its quota can be read.
    pub claude: bool,
}

impl Default for WinState {
    fn default() -> Self {
        Self {
            page: Page::General,
            hover: None,
            pressed: false,
            focus_at: None,
            deleted: None,
            dark: false,
            monitors: 1,
            transfer_on: false,
            transfer_url: String::new(),
            voice_ready: false,
            voice: Voice::Idle,
            voice_said: None,
            voice_key_taken: false,
            clip_key_taken: false,
            mic: String::new(),
            update: None,
            checked: false,
            note: String::new(),
            input: String::new(),
            input_daily: false,
            scroll: 0,
            world_mode: false,
            query: String::new(),
            found: Found::Waiting,
            locating: false,
            todos: Vec::new(),
            agents: Vec::new(),
            busy: None,
            codex: None,
            claude: false,
        }
    }
}

/// How much a button stands out. A page has at most one `Main`.
#[derive(Clone, Copy)]
enum Rank {
    Main,
    Tinted,
    Quiet,
}

/// The control at the right end of a row.
enum Ctl {
    Switch(bool, Setting),
    /// A switch for something that is not a plain setting.
    Flip(bool, WinAction),
    /// Width, then label, chosen, action.
    Pick(f32, Vec<(String, bool, WinAction)>),
    /// A number with less and more.
    Step(String, WinAction, WinAction),
    /// Label, primary, action.
    Button(String, bool, WinAction),
    /// A state that cannot be pressed.
    Label(String),
}

struct Row {
    title: String,
    sub: String,
    ctl: Ctl,
    /// A status dot before the title.
    dot: Option<Color>,
    /// A logo before the title.
    logo: Option<(Icon, Color)>,
}

fn row(title: &str, sub: &str, ctl: Ctl) -> Row {
    Row { title: title.into(), sub: sub.into(), ctl, dot: None, logo: None }
}

fn toggle(title: &str, sub: &str, on: bool, s: Setting) -> Row {
    row(title, sub, Ctl::Switch(on, s))
}

fn pick<T: Copy + PartialEq>(w: f32, options: &[(T, &str)], current: T, act: impl Fn(T) -> WinAction) -> Ctl {
    Ctl::Pick(w, options.iter().map(|(v, label)| (label.to_string(), *v == current, act(*v))).collect())
}

struct Ui<'a, 'b> {
    c: &'a mut Canvas<'b>,
    hits: &'a mut Vec<(Hit, WinAction)>,
    hover: Option<(f32, f32)>,
    pressed: bool,
    p: &'static Palette,
}

impl Ui<'_, '_> {
    fn hit(&mut self, x: f32, y: f32, w: f32, h: f32, a: WinAction) {
        self.hits.push((Hit { x, y, w, h }, a));
    }

    fn hov(&self, x: f32, y: f32, w: f32, h: f32) -> bool {
        self.hover.is_some_and(|p| rect_contains(x, y, w, h, p))
    }

    /// The end of a long text that is being typed.
    fn tail(&mut self, text: &str, w: f32) -> String {
        let mut it = text.chars();
        while self.c.measure(it.as_str(), 13.5, Weight::Medium) > w && it.next().is_some() {}
        it.as_str().to_string()
    }

    /// Where to draw a control: it gives way a little while it is pressed.
    fn give(&self, x: f32, y: f32, w: f32, h: f32) -> (f32, f32, f32, f32) {
        if self.pressed && self.hov(x, y, w, h) { (x + 1.0, y + 1.0, w - 2.0, h - 2.0) } else { (x, y, w, h) }
    }

    fn button(&mut self, x: f32, y: f32, w: f32, h: f32, label: &str, rank: Rank, a: WinAction) {
        let (p, hov) = (self.p, self.hov(x, y, w, h));
        let (gx, gy, gw, gh) = self.give(x, y, w, h);
        let fg = match rank {
            Rank::Main => {
                self.c.rect(gx, gy, gw, gh, 10.0, if hov { crate::gfx::mix(p.ink, p.bg, 0.14) } else { p.ink });
                p.on_ink
            }
            Rank::Tinted => {
                self.c.rect(gx, gy, gw, gh, 10.0, if hov { crate::gfx::mix(p.tint, p.accent, 0.16) } else { p.tint });
                p.tint_ink
            }
            Rank::Quiet => {
                self.c.rect(gx, gy, gw, gh, 10.0, if hov { p.hover } else { p.card });
                self.c.stroke_rect(gx, gy, gw, gh, 10.0, 1.0, if hov { p.faint } else { p.border });
                p.ink
            }
        };
        self.c.text(label, x + 6.0, y + h / 2.0, w - 12.0, 12.5, Weight::Semibold, fg, Align::Center);
        self.hit(x, y, w, h, a);
    }

    /// A button as wide as its label; returns the width.
    fn text_button(&mut self, x: f32, y: f32, label: &str, a: WinAction) -> f32 {
        let w = self.c.measure(label, 12.5, Weight::Semibold) + 34.0;
        self.button(x, y, w, 34.0, label, Rank::Quiet, a);
        w
    }

    fn switch(&mut self, x: f32, y: f32, on: bool) {
        let p = self.p;
        self.c.rect(x, y, 40.0, 23.0, 11.5, if on { p.accent } else { p.off });
        let kx = if on { x + 28.5 } else { x + 11.5 };
        self.c.circle(kx, y + 12.1, 9.2, (0, 0, 0, 28));
        self.c.circle(kx, y + 11.5, 9.0, WHITE);
    }

    fn card(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.c.rect(x, y, w, h, 14.0, self.p.card);
        self.c.stroke_rect(x, y, w, h, 14.0, 1.0, self.p.border);
    }

    fn segmented(&mut self, x: f32, y: f32, w: f32, items: &[(String, bool, WinAction)]) {
        let (p, h) = (self.p, 32.0);
        self.c.rect(x, y, w, h, 10.0, p.trough);
        let sw = (w - 6.0) / items.len() as f32;
        for (i, (label, on, a)) in items.iter().enumerate() {
            let sx = x + 3.0 + sw * i as f32;
            let hov = self.hov(sx, y, sw, h);
            if *on {
                self.c.rect(sx, y + 3.0, sw, h - 6.0, 8.0, p.thumb);
            }
            let col = if *on || hov { p.ink } else { p.muted };
            self.c.text(label, sx + 3.0, y + h / 2.0, sw - 6.0, 12.0, if *on { Weight::Semibold } else { Weight::Medium }, col, Align::Center);
            self.hit(sx, y, sw, h, a.clone());
        }
    }

    fn heading(&mut self, s: &str, sub: &str, x: f32) {
        self.c.text_ex(s, x, 38.0, 500.0, 24.0, Weight::Heavy, -0.02, self.p.ink, Align::Left, None);
        self.c.text(sub, x, 66.0, W - SIDE - 60.0, 13.0, Weight::Regular, self.p.muted, Align::Left);
    }

    /// Splits text into lines that fit `w`.
    fn lines(&mut self, text: &str, w: f32, size: f32) -> Vec<String> {
        let mut out = Vec::new();
        let mut cur = String::new();
        for word in text.split_whitespace() {
            let next = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
            if !cur.is_empty() && self.c.measure(&next, size, Weight::Regular) > w {
                out.push(std::mem::replace(&mut cur, word.to_string()));
            } else {
                cur = next;
            }
        }
        if !cur.is_empty() {
            out.push(cur);
        }
        out
    }

    /// Wrapped text; returns the y after it.
    fn paragraph(&mut self, text: &str, x: f32, y: f32, w: f32, size: f32, col: Color) -> f32 {
        let lines = self.lines(text, w, size);
        for (i, line) in lines.iter().enumerate() {
            self.c.text(line, x, y + size * 0.75 + i as f32 * size * 1.42, w, size, Weight::Regular, col, Align::Left);
        }
        y + lines.len() as f32 * size * 1.42
    }

    /// A small title above a card; returns where the card starts.
    fn section(&mut self, s: &str, x: f32, y: f32) -> f32 {
        self.c.text(s, x + 4.0, y + 8.0, W - SIDE - 72.0, 12.0, Weight::Semibold, self.p.muted, Align::Left);
        y + 22.0
    }

    /// A card with one row per setting; returns the y below it.
    fn group(&mut self, x: f32, y: f32, w: f32, rows: Vec<Row>) -> f32 {
        let p = self.p;
        let laid: Vec<(Row, f32, Vec<String>, f32)> = rows
            .into_iter()
            .map(|r| {
                let cw = match &r.ctl {
                    Ctl::Switch(..) | Ctl::Flip(..) => 40.0,
                    Ctl::Pick(w, _) => *w,
                    Ctl::Step(..) => 156.0,
                    Ctl::Button(t, ..) => (self.c.measure(t, 12.5, Weight::Semibold) + 32.0).max(96.0),
                    Ctl::Label(t) => self.c.measure(t, 12.0, Weight::Semibold),
                };
                let lines = self.lines(&r.sub, w - cw - 52.0 - if r.logo.is_some() { 38.0 } else { 0.0 }, 11.5);
                let h = ROW + lines.len().saturating_sub(1) as f32 * 15.0;
                (r, cw, lines, h)
            })
            .collect();
        let total: f32 = laid.iter().map(|r| r.3).sum();
        self.card(x, y, w, total);
        let mut ry = y;
        for (i, (r, cw, lines, h)) in laid.into_iter().enumerate() {
            let cx = x + w - 16.0 - cw;
            let cy = ry + h / 2.0;
            if let Ctl::Switch(..) | Ctl::Flip(..) = r.ctl {
                if self.hov(x, ry, w, h) {
                    self.c.rect(x + 4.0, ry + 3.0, w - 8.0, h - 6.0, 11.0, p.hover);
                }
            }
            if i > 0 {
                self.c.rect(x + 16.0, ry, w - 32.0, 1.0, 0.0, p.divider);
            }
            let mut tx = x + 16.0;
            if let Some(col) = r.dot {
                self.c.circle(tx + 4.0, ry + 18.5, 4.0, col);
                tx += 16.0;
            }
            if let Some((icon, col)) = r.logo {
                icons::draw(self.c, icon, tx + 11.0, cy, 21.0, col);
                tx += 38.0;
            }
            let ty = if lines.is_empty() { cy } else { ry + 18.0 };
            self.c.text(&r.title, tx, ty, cx - tx - 12.0, 13.5, Weight::Semibold, p.ink, Align::Left);
            for (k, line) in lines.iter().enumerate() {
                self.c.text(line, tx, ry + 35.0 + k as f32 * 15.0, cx - tx - 4.0, 11.5, Weight::Regular, p.muted, Align::Left);
            }
            match r.ctl {
                Ctl::Switch(on, s) => {
                    self.switch(cx, cy - 11.5, on);
                    self.hit(x, ry, w, h, WinAction::Toggle(s));
                }
                Ctl::Flip(on, a) => {
                    self.switch(cx, cy - 11.5, on);
                    self.hit(x, ry, w, h, a);
                }
                Ctl::Pick(pw, items) => self.segmented(cx, cy - 16.0, pw, &items),
                Ctl::Step(value, less, more) => {
                    self.c.rect(cx, cy - 16.0, cw, 32.0, 10.0, p.trough);
                    for (bx, icon, a) in [(cx, Icon::Minus, less), (cx + cw - 34.0, Icon::Plus, more)] {
                        let hov = self.hov(bx, cy - 16.0, 34.0, 32.0);
                        if hov {
                            self.c.rect(bx + 3.0, cy - 13.0, 28.0, 26.0, 8.0, p.thumb);
                        }
                        icons::draw(self.c, icon, bx + 17.0, cy, 12.0, if hov { p.ink } else { p.muted });
                        self.hit(bx, cy - 16.0, 34.0, 32.0, a);
                    }
                    self.c.text(&value, cx + 34.0, cy, cw - 68.0, 13.0, Weight::Bold, p.ink, Align::Center);
                }
                Ctl::Button(label, primary, a) => self.button(cx, cy - 16.0, cw, 32.0, &label, if primary { Rank::Tinted } else { Rank::Quiet }, a),
                Ctl::Label(t) => {
                    self.c.text(&t, cx, cy, cw + 2.0, 12.0, Weight::Semibold, p.faint, Align::Right);
                }
            }
            ry += h;
        }
        y + total
    }
}

pub fn render(cfg: &Settings, st: &WinState, text: &mut Text, scale: f32) -> (Pixmap, Vec<(Hit, WinAction)>) {
    let mut pm = Pixmap::new((W * scale).ceil() as u32, (H * scale).ceil() as u32).unwrap();
    let mut hits = Vec::new();
    let p = palette(st.dark);
    let mut c = Canvas::new(pm.as_mut(), scale, text);
    c.rect(-2.0, -2.0, W + 4.0, H + 4.0, 0.0, p.side);
    // The page is a sheet lying on the window; its other corners are outside.
    c.rect(SIDE, 0.0, W - SIDE + 20.0, H + 20.0, 14.0, p.bg);
    let mut ui = Ui { c: &mut c, hits: &mut hits, hover: st.hover, pressed: st.pressed, p };
    sidebar(&mut ui, cfg, st);
    let x = SIDE + 32.0;
    let w = W - SIDE - 64.0;
    match st.page {
        Page::General => general(&mut ui, cfg, x, w),
        Page::Look => look(&mut ui, cfg, st, x, w),
        Page::Clipboard => clipboard(&mut ui, cfg, st, x, w),
        Page::Focus => focus(&mut ui, cfg, x, w),
        Page::Island => island(&mut ui, cfg, x, w),
        Page::Music => music(&mut ui, cfg, x, w),
        Page::Today => today(&mut ui, cfg, st, x, w),
        Page::Todo => todo(&mut ui, cfg, st, x, w),
        Page::Phone => phone(&mut ui, cfg, st, x, w),
        Page::Agent => agent(&mut ui, cfg, st, x, w),
        Page::Voice => voice(&mut ui, cfg, st, x, w),
        Page::About => about(&mut ui, cfg, st, x, w),
    }
    if !st.note.is_empty() {
        let undo = st.deleted.is_some().then(|| l(cfg.en(), "Undo", "Urungkan"));
        let uw = undo.map(|u| ui.c.measure(u, 12.5, Weight::Bold) + 28.0).unwrap_or(0.0);
        let lines: Vec<String> = ui.lines(&st.note, w - 80.0 - uw, 12.5).into_iter().take(3).collect();
        let tw = lines.iter().map(|s| ui.c.measure(s, 12.5, Weight::Semibold)).fold(0.0, f32::max) + 36.0;
        let nh = 18.0 + lines.len() as f32 * 17.0;
        let nw = tw + uw;
        let (nx, ny) = (SIDE + (W - SIDE - nw) / 2.0, H - 18.0 - nh);
        ui.c.rect(nx, ny, nw, nh, 12.0, p.ink);
        for (i, s) in lines.iter().enumerate() {
            ui.c.text(s, nx, ny + 17.5 + i as f32 * 17.0, tw, 12.5, Weight::Semibold, p.on_ink, Align::Center);
        }
        if let Some(u) = undo {
            let ux = nx + tw - 8.0;
            if ui.hov(ux, ny, uw, nh) {
                ui.c.rect(ux, ny + 4.0, uw + 4.0, nh - 8.0, 8.0, crate::gfx::mix(p.ink, p.bg, 0.2));
            }
            ui.c.text(u, ux, ny + nh / 2.0, uw + 4.0, 12.5, Weight::Bold, if st.dark { (12, 110, 82, 255) } else { (126, 232, 196, 255) }, Align::Center);
            ui.hit(ux, ny, uw + 4.0, nh, WinAction::TodoUndo);
        }
    }
    if let Some((h, _)) = st.focus_at.and_then(|i| hits.get(i)) {
        c.stroke_rect(h.x - 2.0, h.y - 2.0, h.w + 4.0, h.h + 4.0, 12.0, 2.0, p.accent);
    }
    (pm, hits)
}

fn sidebar(ui: &mut Ui, cfg: &Settings, st: &WinState) {
    let (en, p) = (cfg.en(), ui.p);
    let items: [(Page, Icon, &str); 12] = [
        (Page::General, Icon::Gear, l(en, "General", "Umum")),
        (Page::Look, Icon::Palette, l(en, "Look", "Tampilan")),
        (Page::Island, Icon::Bell, l(en, "What shows", "Yang tampil")),
        (Page::Music, Icon::Music, l(en, "Music", "Musik")),
        (Page::Clipboard, Icon::Clip, "Clipboard"),
        (Page::Focus, Icon::Timer, l(en, "Timer and alarm", "Timer dan alarm")),
        (Page::Today, Icon::Calendar, l(en, "Today", "Hari ini")),
        (Page::Todo, Icon::Check, l(en, "To-do", "Tugas")),
        (Page::Phone, Icon::Phone, l(en, "Shelf and phone", "Rak dan HP")),
        (Page::Agent, Icon::Pulse, "AI Agent"),
        (Page::Voice, Icon::Mic, l(en, "Voice typing", "Ketik suara")),
        (Page::About, Icon::Sparkle, l(en, "About", "Tentang")),
    ];
    for (i, (page, icon, name)) in items.iter().enumerate() {
        let y = 14.0 + i as f32 * 41.0;
        let on = st.page == *page;
        let hov = ui.hov(12.0, y, SIDE - 24.0, 38.0);
        if on {
            ui.c.rect(12.0, y, SIDE - 24.0, 38.0, 11.0, p.card);
        } else if hov {
            ui.c.rect(12.0, y, SIDE - 24.0, 38.0, 11.0, p.side_hover);
        }
        icons::draw(ui.c, *icon, 34.0, y + 19.0, 15.0, if on { p.accent } else { p.muted });
        ui.c.text(name, 54.0, y + 19.0, SIDE - 74.0, 13.5, if on { Weight::Semibold } else { Weight::Medium }, if on { p.ink } else { p.muted }, Align::Left);
        if *page == Page::About && st.update.is_some() {
            ui.c.circle(SIDE - 28.0, y + 19.0, 4.0, p.accent);
        }
        ui.hit(12.0, y, SIDE - 24.0, 38.0, WinAction::Page(*page));
    }
    ui.button(12.0, H - 56.0, SIDE - 24.0, 40.0, l(en, "Show island", "Tampilkan island"), Rank::Quiet, WinAction::ShowIsland);
}

fn general(ui: &mut Ui, c: &Settings, x: f32, w: f32) {
    let en = c.en();
    ui.heading(l(en, "General", "Umum"), l(en, "Language, start and the closed island.", "Bahasa, cara mulai, dan island saat tertutup."), x);
    let theme = match c.theme.as_str() { "light" => "light", "dark" => "dark", _ => "auto" };
    let y = ui.group(x, TOP, w, vec![
        row(l(en, "Language", "Bahasa"), "", pick(200.0, &[(false, "Indonesia"), (true, "English")], en, |e| WinAction::Do(Action::Language(e)))),
        row(l(en, "Theme of this window", "Tema jendela ini"), l(en, "Automatic follows Windows", "Otomatis mengikuti Windows"), pick(240.0, &[("auto", l(en, "Automatic", "Otomatis")), ("light", l(en, "Light", "Terang")), ("dark", l(en, "Dark", "Gelap"))], theme, WinAction::Theme)),
        toggle(l(en, "24-hour clock", "Jam 24 jam"), l(en, "Off shows 1:40 instead of 13:40", "Kalau mati, tampil 1:40 dan bukan 13:40"), c.clock_24h, Setting::Clock24),
        toggle(l(en, "Start with Windows", "Mulai bersama Windows"), l(en, "Starts quietly in the background after you sign in", "Mulai diam-diam di latar setelah kamu masuk"), c.autostart, Setting::Autostart),
    ]);
    ui.group(x, y + 12.0, w, vec![
        toggle(l(en, "Date next to the clock", "Tanggal di samping jam"), l(en, "Short day and date in the idle island", "Hari dan tanggal singkat saat island diam"), c.clock_date, Setting::ClockDate),
        toggle(l(en, "CPU and RAM next to the clock", "CPU dan RAM di samping jam"), l(en, "Live load of this PC, read every 2 seconds", "Beban PC saat ini, dibaca tiap 2 detik"), c.sys_pill, Setting::SysPill),
        toggle(l(en, "Scroll on the island for volume", "Gulir di island untuk volume"), l(en, "While it is closed, the mouse wheel makes the sound louder or softer", "Saat island tertutup, roda mouse membesarkan atau mengecilkan suara"), c.wheel_volume, Setting::WheelVolume),
        toggle(l(en, "Less motion", "Kurangi animasi"), l(en, "The island changes shape almost at once", "Island berubah bentuk hampir seketika"), c.reduce_motion, Setting::ReduceMotion),
    ]);
}

fn clipboard(ui: &mut Ui, c: &Settings, st: &WinState, x: f32, w: f32) {
    let (en, p) = (c.en(), ui.p);
    ui.heading("Clipboard", l(en, "Everything you copied lately, one shortcut away.", "Semua yang baru kamu salin, cukup satu pintasan."), x);
    let keys = if st.clip_key_taken { l(en, "Another program uses this shortcut; open it from the island", "Pintasan ini dipakai program lain; buka dari island") } else { l(en, "Opens the history in any app. Enter or a click pastes", "Membuka riwayat di aplikasi mana pun. Enter atau klik untuk menempel") };
    let y = ui.group(x, TOP, w, vec![
        toggle(l(en, "Keep a history", "Simpan riwayat"), l(en, "The last 40 texts, links, pictures and files", "40 teks, tautan, gambar, dan file terakhir"), c.clipboard, Setting::Clipboard),
        row(l(en, "Shortcut", "Pintasan"), keys, Ctl::Label("Alt+Shift+V".into())),
        toggle(l(en, "Confirm each copy", "Tandai setiap salinan"), l(en, "A small bubble beside the island for a moment", "Gelembung kecil di samping island sebentar"), c.copy_bubble, Setting::CopyBubble),
        row(l(en, "Clear the history", "Bersihkan riwayat"), l(en, "Pinned things stay", "Yang disematkan tetap ada"), Ctl::Button(l(en, "Clear", "Bersihkan").into(), false, WinAction::Do(Action::ClipClear))),
    ]);
    let mut y = y + 20.0;
    for t in [
        l(en, "The history lives in memory, only on this PC, and is gone after a restart. Pinned things stay, encrypted for your Windows account; pinned pictures are plain PNG files in Wisp's data folder.", "Riwayat hanya ada di memori PC ini dan hilang setelah restart. Yang disematkan tetap ada dan dienkripsi untuk akun Windows-mu; gambar yang disematkan berupa file PNG biasa di folder data Wisp."),
        l(en, "Passwords copied from a password manager are left out when it marks them as secret, as most do.", "Kata sandi dari pengelola kata sandi tidak disimpan kalau ditandai rahasia, dan kebanyakan melakukannya."),
        l(en, "Drag a row out of the island to drop it into an app.", "Seret satu baris keluar dari island untuk menaruhnya di aplikasi."),
    ] {
        ui.c.circle(x + 8.0, y + 9.5, 2.5, p.accent);
        y = ui.paragraph(t, x + 22.0, y, w - 26.0, 12.5, p.muted) + 9.0;
    }
}

fn focus(ui: &mut Ui, c: &Settings, x: f32, w: f32) {
    let (en, p) = (c.en(), ui.p);
    ui.heading(l(en, "Timer and alarm", "Timer dan alarm"), l(en, "Work in rounds, and be called at the right time.", "Kerja per ronde, dan diingatkan tepat waktu."), x);
    let unit = l(en, "min", "mnt");
    let set = |m: u32| WinAction::Do(Action::FocusMinutes(m));
    let presets = [(15, "15"), (25, "25"), (45, "45"), (60, "60"), (90, "90")];
    let y = ui.group(x, TOP, w, vec![
        row(l(en, "Focus length", "Lama fokus"), l(en, "Any length from 1 to 180 minutes", "Durasi bebas dari 1 sampai 180 menit"), Ctl::Step(format!("{} {unit}", c.focus_minutes), WinAction::Do(Action::FocusStep(-1)), WinAction::Do(Action::FocusStep(1)))),
        row(l(en, "Common lengths", "Durasi umum"), "", pick(290.0, &presets, c.focus_minutes, set)),
        row(l(en, "Break length", "Lama istirahat"), "", Ctl::Step(format!("{} {unit}", c.break_minutes), WinAction::Do(Action::BreakStep(-1)), WinAction::Do(Action::BreakStep(1)))),
    ]);
    let y = ui.group(x, y + 12.0, w, vec![
        toggle(l(en, "Continue by itself", "Lanjut otomatis"), l(en, "The break starts after the focus, the next round after the break", "Istirahat dimulai setelah fokus, ronde berikutnya setelah istirahat"), c.focus_auto, Setting::FocusAuto),
        toggle(l(en, "Sound when the timer ends", "Bunyi saat timer selesai"), l(en, "An alarm always makes a sound", "Alarm selalu berbunyi"), c.focus_sound, Setting::FocusSound),
    ]);
    let tones = crate::sound::TONES.map(|(k, e, i)| (k, if en { e } else { i }));
    let tone = tones.iter().map(|t| t.0).find(|t| *t == c.tone).unwrap_or("chime");
    let y = ui.group(x, y + 12.0, w, vec![
        row(l(en, "Sound", "Nada"), l(en, "Press one to hear it", "Tekan untuk mendengarnya"), pick(270.0, &tones, tone, WinAction::Tone)),
        row(l(en, "Snooze", "Tunda alarm"), l(en, "How long an alarm waits before it rings again", "Jeda sebelum alarm berbunyi lagi"), pick(230.0, &[(5, "5"), (10, "10"), (15, "15")], c.snooze_minutes, WinAction::Snooze)),
    ]);
    ui.paragraph(l(en, "Set alarms in the island: open the timer and choose Alarm. They ring while this PC is awake, also over a fullscreen app.", "Atur alarm di island: buka timer lalu pilih Alarm. Alarm berbunyi selama PC menyala, juga di atas aplikasi layar penuh."), x + 4.0, y + 18.0, w - 8.0, 12.0, p.muted);
}

fn look(ui: &mut Ui, c: &Settings, st: &WinState, x: f32, w: f32) {
    let (en, p) = (c.en(), ui.p);
    ui.heading(l(en, "Look", "Tampilan"), l(en, "Shape, colour, size and place of the island.", "Bentuk, warna, ukuran, dan posisi island."), x);
    // Shape choice as two little previews.
    let y = TOP - 4.0;
    let cw = (w - 12.0) / 2.0;
    let ch = 84.0;
    let shapes = [
        (Shape::Pill, "Pill", l(en, "Floats below the top edge", "Melayang di bawah tepi atas")),
        (Shape::Notch, "Notch", l(en, "Attached to the top edge", "Menempel di tepi atas")),
    ];
    for (i, (shape, name, sub)) in shapes.iter().enumerate() {
        let cx = x + i as f32 * (cw + 12.0);
        let on = c.shape == *shape;
        ui.card(cx, y, cw, ch);
        if on || ui.hov(cx, y, cw, ch) {
            ui.c.stroke_rect(cx, y, cw, ch, 14.0, if on { 2.0 } else { 1.0 }, if on { p.accent } else { p.faint });
        }
        ui.c.rect(cx + 12.0, y + 12.0, 96.0, ch - 24.0, 9.0, if st.dark { (92, 100, 112, 255) } else { p.trough });
        let ink = crate::theme::ink_of(&c.ink).pill;
        let (px, pw) = (cx + 32.0, 56.0);
        if *shape == Shape::Pill {
            ui.c.rect(px, y + 18.0, pw, 14.0, 7.0, ink);
        } else {
            ui.c.rect(px, y + 12.0, pw, 14.0, 6.0, ink);
            ui.c.rect(px, y + 12.0, pw, 7.0, 0.0, ink);
        }
        ui.c.text(name, cx + 122.0, y + 32.0, cw - 160.0, 13.5, Weight::Semibold, p.ink, Align::Left);
        for (k, line) in ui.lines(sub, cw - 136.0, 11.5).iter().enumerate() {
            ui.c.text(line, cx + 122.0, y + 50.0 + k as f32 * 15.0, cw - 130.0, 11.5, Weight::Regular, p.muted, Align::Left);
        }
        if on {
            ui.c.circle(cx + cw - 22.0, y + 22.0, 8.5, p.accent);
            icons::draw(ui.c, Icon::Check, cx + cw - 22.0, y + 22.0, 9.5, p.card);
        }
        ui.hit(cx, y, cw, ch, WinAction::Do(Action::Shape(*shape)));
    }
    // The colour, each as a small island.
    let cy = ui.section(l(en, "Colour", "Warna"), x, y + ch + 10.0);
    let inks = &crate::theme::INKS;
    let sw = (w - 7.0 * 8.0) / 8.0;
    for (i, ink) in inks.iter().enumerate() {
        let sx = x + i as f32 * (sw + 8.0);
        let on = c.ink == ink.key;
        let hov = ui.hov(sx, cy, sw, 72.0);
        ui.card(sx, cy, sw, 72.0);
        if on || hov {
            ui.c.stroke_rect(sx, cy, sw, 72.0, 14.0, if on { 2.0 } else { 1.0 }, if on { p.accent } else { p.faint });
        }
        ui.c.rect(sx + 10.0, cy + 12.0, sw - 20.0, 26.0, 11.0, ink.top);
        ui.c.fade_rect(sx + 10.0, cy + 12.0, sw - 20.0, 26.0, 11.0, sx + 10.0, sx + sw - 10.0, &[(0.0, ink.top), (1.0, ink.bottom)]);
        ui.c.stroke_rect(sx + 10.0, cy + 12.0, sw - 20.0, 26.0, 11.0, 1.0, (255, 255, 255, 30));
        ui.c.text(if en { ink.en } else { ink.id }, sx + 2.0, cy + 54.0, sw - 4.0, 11.5, if on { Weight::Semibold } else { Weight::Medium }, if on { p.ink } else { p.muted }, Align::Center);
        ui.hit(sx, cy, sw, 72.0, WinAction::Ink(ink.key));
    }
    let mut screens = vec![
        (l(en, "Main", "Utama").to_string(), c.monitor == "primary", WinAction::Monitor("primary".into())),
        (l(en, "Follow cursor", "Ikuti kursor").to_string(), c.monitor == "cursor", WinAction::Monitor("cursor".into())),
    ];
    if st.monitors > 1 {
        for n in 1..=st.monitors.min(4) {
            screens.push((n.to_string(), c.monitor == n.to_string(), WinAction::Monitor(n.to_string())));
        }
    }
    let sw_screens = 200.0 + (screens.len() as f32 - 2.0) * 34.0;
    ui.group(x, cy + 86.0, w, vec![
        row(l(en, "Size", "Ukuran"), l(en, "On top of the scale of the screen", "Di atas skala layar"), pick(280.0, &[(90, "90%"), (100, "100%"), (115, "115%"), (130, "130%")], c.size, WinAction::Size)),
        row(l(en, "Screen", "Layar"), l(en, "Where the island lives", "Tempat island tampil"), Ctl::Pick(sw_screens, screens)),
        toggle(l(en, "Slim when a window is maximized", "Ramping saat jendela penuh"), l(en, "Shrinks to a thin line. Double-click does it any time, touching the line undoes it", "Mengecil jadi garis tipis. Klik dua kali kapan saja, sentuh garisnya untuk kembali"), c.compact_when_maximized, Setting::Compact),
        toggle(l(en, "Hide in fullscreen", "Sembunyi di layar penuh"), l(en, "Steps aside for games and videos; timers keep running", "Minggir saat game dan video; timer tetap jalan"), c.hide_in_fullscreen, Setting::HideFullscreen),
    ]);
}

/// What may appear on the closed island.
fn island(ui: &mut Ui, c: &Settings, x: f32, w: f32) {
    let (en, p) = (c.en(), ui.p);
    ui.heading(l(en, "What shows", "Yang tampil"), l(en, "What the closed island tells you about.", "Apa saja yang dikabarkan island saat tertutup."), x);
    let y = ui.group(x, TOP, w, vec![
        toggle(l(en, "Messages from Wisp", "Pesan dari Wisp"), l(en, "Files, agents, reminders and low quota", "File, agent, pengingat, dan kuota menipis"), c.notifications, Setting::Notifications),
        toggle(l(en, "Banners of other apps", "Notifikasi aplikasi lain"), l(en, "Mirrors Windows notifications in the island and its inbox. Read only on this PC", "Menampilkan notifikasi Windows di island dan kotak masuknya. Hanya dibaca di PC ini"), c.app_banners, Setting::AppBanners),
    ]);
    let y = ui.group(x, y + 12.0, w, vec![
        toggle(l(en, "Volume and battery", "Volume dan baterai"), l(en, "Shows volume, brightness, charging and device changes", "Tampilkan volume, kecerahan, pengisian, dan ganti perangkat"), c.hud, Setting::Hud),
        toggle(l(en, "Downloads", "Unduhan"), l(en, "Size and speed while a browser downloads, then a message to open the file", "Ukuran dan kecepatan saat browser mengunduh, lalu kabar untuk membuka filenya"), c.downloads, Setting::Downloads),
        toggle(l(en, "Mic and camera dots", "Titik mikrofon dan kamera"), l(en, "A small dot while an app uses the microphone or camera", "Titik kecil saat aplikasi memakai mikrofon atau kamera"), c.privacy_dots, Setting::PrivacyDots),
        toggle(l(en, "Working agents", "Agent yang sedang bekerja"), l(en, "A small bubble while Claude Code or Codex works", "Gelembung kecil saat Claude Code atau Codex bekerja"), c.agent_bubble, Setting::AgentBubble),
    ]);
    ui.paragraph(l(en, "When several things go on, one leads and up to two wait in bubbles beside the island. Playing music leads for its lyrics, then the focus timer, progress and downloads. Anything new shows itself first for a few seconds.", "Kalau ada beberapa hal sekaligus, satu memimpin dan paling banyak dua menunggu di gelembung samping. Musik yang diputar memimpin karena liriknya, lalu timer fokus, progres, dan unduhan. Yang baru dimulai tampil dulu beberapa detik."), x + 4.0, y + 18.0, w - 8.0, 12.0, p.muted);
}

fn music(ui: &mut Ui, c: &Settings, x: f32, w: f32) {
    let (en, p) = (c.en(), ui.p);
    ui.heading(l(en, "Music", "Musik"), l(en, "Works with Spotify, YouTube and every player Windows knows.", "Jalan dengan Spotify, YouTube, dan semua pemutar yang dikenal Windows."), x);
    let y = ui.group(x, TOP, w, vec![
        toggle(l(en, "Find missing covers", "Cari gambar sampul yang tidak ada"), l(en, "If the player shares no picture, looks it up in the iTunes catalogue by title and artist", "Kalau pemutar tidak membagikan gambar, dicari di katalog iTunes dengan judul dan artis"), c.online_covers, Setting::OnlineCovers),
    ]);
    let to = if c.translate_to == "en" { "en" } else { "id" };
    let y = ui.group(x, y + 12.0, w, vec![
        toggle(l(en, "Synced lyrics", "Lirik sinkron"), l(en, "Finds lyrics on LRCLIB and remembers your timing fix per song", "Mencari lirik di LRCLIB dan mengingat koreksi waktu tiap lagu"), c.lyrics, Setting::Lyrics),
        toggle(l(en, "Translate lyrics", "Terjemahkan lirik"), l(en, "A soft second line in your language, kept after the first play", "Baris kedua dalam bahasamu, disimpan setelah diputar sekali"), c.translate, Setting::Translate),
        row(l(en, "Translate into", "Terjemahkan ke"), "", pick(200.0, &[("id", "Indonesia"), ("en", "English")], to, |t| WinAction::TranslateTo(t.into()))),
    ]);
    ui.paragraph(l(en, "Lyrics early or late? Open the island during the song and press minus or plus. A paused song leaves the closed island after 30 seconds.", "Lirik terlalu cepat atau lambat? Buka island saat lagu diputar lalu tekan minus atau plus. Lagu yang dijeda hilang dari island setelah 30 detik."), x + 4.0, y + 18.0, w - 8.0, 12.0, p.muted);
}

fn phone(ui: &mut Ui, c: &Settings, st: &WinState, x: f32, w: f32) {
    let (en, p) = (c.en(), ui.p);
    ui.heading(l(en, "Shelf and phone", "Rak dan HP"), l(en, "Drag files onto the island to keep them at hand, or send them to your phone.", "Seret file ke island supaya selalu siap, atau kirim ke HP."), x);
    let sub = if st.transfer_on { st.transfer_url.as_str() } else { l(en, "Turn it on, then scan the code in the island with your phone", "Aktifkan, lalu pindai kode di island dengan HP") };
    let mut r = row(if st.transfer_on { l(en, "Transfer is on", "Transfer aktif") } else { l(en, "Transfer is off", "Transfer mati") }, sub, Ctl::Button(if st.transfer_on { l(en, "Turn off", "Matikan") } else { l(en, "Turn on", "Aktifkan") }.into(), !st.transfer_on, WinAction::TransferToggle));
    r.dot = Some(if st.transfer_on { p.accent } else { p.off });
    let mut rows = vec![r];
    if st.transfer_on {
        rows.push(row(l(en, "Show the code", "Tampilkan kode"), l(en, "Opens the shelf in the island", "Membuka rak di island"), Ctl::Button(l(en, "Open", "Buka").into(), true, WinAction::Do(Action::Tab(crate::island::model::Tab::Transfer)))));
    }
    let mut y = ui.group(x, TOP, w, rows) + 22.0;
    let tips = [
        l(en, "Both devices must be on the same Wi-Fi. Without Wi-Fi, press Hotspot in the island to start a hotspot from this PC.", "Kedua perangkat harus di Wi-Fi yang sama. Kalau tidak ada Wi-Fi, tekan Hotspot di island untuk membuat hotspot dari PC ini."),
        l(en, "The link changes each time you turn transfer on. Old links stop working.", "Tautan berubah setiap transfer diaktifkan. Tautan lama tidak berlaku lagi."),
        l(en, "Files from the phone are saved in the Wisp data folder under transfer/received.", "File dari HP disimpan di folder data Wisp, di transfer/received."),
        l(en, "Agents can put a build on the shelf: wisp send ./app.apk --open", "Agent bisa menaruh hasil build di rak: wisp send ./app.apk --open"),
    ];
    for t in tips {
        ui.c.circle(x + 8.0, y + 9.5, 2.5, p.accent);
        y = ui.paragraph(t, x + 22.0, y, w - 26.0, 12.5, p.muted) + 9.0;
    }
    ui.text_button(x, y + 8.0, l(en, "Open data folder", "Buka folder data"), WinAction::OpenData);
}

fn logo(kind: crate::agents::Kind, p: &Palette, on: bool) -> (Icon, Color) {
    use crate::agents::Kind;
    let (icon, col) = match kind {
        Kind::ClaudeCode | Kind::ClaudeDesktop => (Icon::Claude, (217, 119, 87, 255)),
        Kind::Codex => (Icon::Codex, p.ink),
        Kind::Gemini => (Icon::Gemini, (92, 128, 240, 255)),
        Kind::Cursor => (Icon::Cursor, p.ink),
    };
    (icon, if on { col } else { p.faint })
}

fn agent(ui: &mut Ui, c: &Settings, st: &WinState, x: f32, w: f32) {
    use crate::agents::Kind;
    let (en, p) = (c.en(), ui.p);
    ui.heading("AI Agent", l(en, "What Wisp shows about your agents, and what they may do in Wisp.", "Apa yang Wisp tampilkan dari agent-mu, dan apa yang boleh mereka lakukan di Wisp."), x);
    let found = |k: Kind| st.agents.iter().any(|a| a.kind == k && a.found);
    let y = ui.section(l(en, "Shown on the island", "Tampil di island"), x, TOP - 10.0);
    let mut rows = Vec::new();
    for (kind, on, s) in [(Kind::ClaudeCode, c.claude_auto, Setting::ClaudeAuto), (Kind::Codex, c.codex_auto, Setting::CodexAuto)] {
        let program = if kind == Kind::Codex { st.codex.is_some() } else { st.claude };
        let mut r = if !st.agents.is_empty() && !found(kind) && !program {
            row(kind.name(), l(en, "Not found on this PC", "Tidak ditemukan di PC ini"), Ctl::Label(String::new()))
        } else if !on {
            toggle(kind.name(), l(en, "Off: the island shows nothing about it", "Mati: island tidak menampilkan apa pun tentangnya"), on, s)
        } else if program || st.agents.is_empty() {
            toggle(kind.name(), l(en, "Quota left, work status, and a message when it is done", "Sisa kuota, status kerja, dan pesan saat selesai"), on, s)
        } else if kind == Kind::Codex {
            row(kind.name(), l(en, "codex.exe was not found, so the quota cannot be read", "codex.exe tidak ditemukan, jadi kuotanya tidak terbaca"), Ctl::Button(l(en, "Choose…", "Pilih…").into(), true, WinAction::PickCodex))
        } else {
            toggle(kind.name(), l(en, "Its program was not found, so only the work status shows", "Programnya tidak ditemukan, jadi hanya status kerja yang tampil"), on, s)
        };
        r.logo = Some(logo(kind, p, on));
        rows.push(r);
    }
    rows.push(toggle(l(en, "Tell me when an agent is done", "Kabari saat agent selesai"), l(en, "Unless you are already in its window. A click opens it", "Kecuali jendelanya sedang kamu buka. Klik untuk membukanya"), c.agent_done, Setting::AgentDone));
    rows.push(row(l(en, "Warn me when a quota drops to", "Ingatkan saat sisa kuota"), "", pick(190.0, &[(10, "10%"), (15, "15%"), (25, "25%")], c.pulse_alert, WinAction::Alert)));
    let y = ui.group(x, y, w, rows);

    let y = ui.section(l(en, "May use Wisp: send files to your phone, add to-dos, show progress", "Boleh memakai Wisp: kirim file ke HP, tambah tugas, tampilkan progres"), x, y + 10.0);
    let rows: Vec<Row> = st
        .agents
        .iter()
        .filter(|a| a.found)
        .map(|a| {
            let ctl = if st.busy == Some(a.kind) {
                Ctl::Label(l(en, "One moment…", "Sebentar…").into())
            } else {
                Ctl::Flip(a.mcp, if a.mcp { WinAction::AgentDisconnect(a.kind) } else { WinAction::AgentConnect(a.kind) })
            };
            let mut r = row(a.kind.name(), if a.mcp { l(en, "Allowed. Sessions opened from now on can use it", "Diizinkan. Berlaku untuk sesi yang dibuka mulai sekarang") } else { l(en, "Not allowed", "Tidak diizinkan") }, ctl);
            r.logo = Some(logo(a.kind, p, a.mcp));
            r
        })
        .collect();
    let any = st.agents.iter().any(|a| a.found && a.mcp);
    let y = if rows.is_empty() {
        let t = if st.agents.is_empty() { l(en, "Looking for agents…", "Mencari agent…") } else { l(en, "No agent found on this PC", "Tidak ada agent di PC ini") };
        ui.group(x, y, w, vec![row(t, "", Ctl::Label(String::new()))])
    } else {
        ui.group(x, y, w, rows)
    };
    let mut bx = x;
    if any {
        bx += ui.text_button(bx, y + 8.0, l(en, "Copy a request to try", "Salin contoh permintaan"), WinAction::CopyExample) + 10.0;
    }
    ui.text_button(bx, y + 8.0, l(en, "Copy setup for another agent", "Salin pengaturan untuk agent lain"), WinAction::CopyMcp);
}

fn voice(ui: &mut Ui, c: &Settings, st: &WinState, x: f32, w: f32) {
    let (en, p) = (c.en(), ui.p);
    ui.heading(l(en, "Voice typing", "Ketik suara"), l(en, "Talk, and the text appears where your cursor is. Your voice never leaves this PC.", "Bicara, dan teksnya muncul di tempat kursormu. Suaramu tidak keluar dari PC ini."), x);
    let small = c.voice_model == "small";
    let button = |t: &str, main: bool, a: WinAction| Ctl::Button(t.into(), main, a);
    let (title, sub, ctl): (String, String, Ctl) = match &st.voice {
        Voice::Preparing(pct) => (l(en, "Downloading…", "Mengunduh…").into(), l(en, "You can keep working meanwhile", "Kamu bisa lanjut bekerja sementara ini").into(), Ctl::Label(format!("{pct}%"))),
        Voice::Listening { .. } => (l(en, "Listening…", "Mendengarkan…").into(), l(en, "Say a sentence, then press Done or just pause", "Ucapkan satu kalimat, lalu tekan Selesai atau diam sebentar").into(), button(l(en, "Done", "Selesai"), true, WinAction::VoiceTry)),
        Voice::Transcribing => (l(en, "Writing…", "Menulis…").into(), l(en, "The model works on this PC", "Model bekerja di PC ini").into(), Ctl::Label("…".into())),
        _ if !st.voice_ready => (
            l(en, "One download first", "Unduh sekali dulu").into(),
            format!("{} {} MB {}", l(en, "The speech model,", "Model suara,"), if small { 190 } else { 60 }, l(en, "from Hugging Face and GitHub", "dari Hugging Face dan GitHub")),
            button(l(en, "Download", "Unduh"), true, WinAction::VoiceDownload),
        ),
        _ => (
            l(en, "Try it here", "Coba di sini").into(),
            match &st.voice_said {
                Some(t) => format!("“{t}”"),
                None if st.mic.is_empty() => l(en, "No microphone found", "Mikrofon tidak ditemukan").into(),
                None => format!("{} {}", l(en, "Microphone:", "Mikrofon:"), st.mic),
            },
            button(l(en, "Speak", "Bicara"), true, WinAction::VoiceTry),
        ),
    };
    let mut state = row(&title, &sub, ctl);
    state.dot = Some(match st.voice {
        Voice::Listening { .. } => (226, 74, 66, 255),
        Voice::Preparing(_) | Voice::Transcribing => (224, 164, 60, 255),
        _ if st.voice_ready => p.accent,
        _ => p.off,
    });
    let y = ui.group(x, TOP, w, vec![state]);
    let keys = if st.voice_key_taken && c.voice {
        l(en, "Another program uses this shortcut. Choose a different one", "Pintasan ini dipakai program lain. Pilih yang lain")
    } else {
        l(en, "Hold these with Space. Press to talk, press again when done", "Tahan bersama Spasi. Tekan untuk bicara, tekan lagi kalau selesai")
    };
    let lang = match c.voice_language.as_str() { "id" => "id", "en" => "en", _ => "auto" };
    let y = ui.group(x, y + 12.0, w, vec![
        toggle(l(en, "Voice typing shortcut", "Pintasan ketik suara"), l(en, "Works in every app", "Berlaku di semua aplikasi"), c.voice, Setting::Voice),
        row(l(en, "Shortcut", "Pintasan"), keys, pick(270.0, &[("alt-shift", "Alt+Shift"), ("ctrl-alt", "Ctrl+Alt"), ("ctrl-shift", "Ctrl+Shift")], c.voice_keys.as_str(), |k| WinAction::VoiceKeys(k.into()))),
        toggle(l(en, "Stop after a pause", "Berhenti setelah jeda"), l(en, "Finishes by itself when you are quiet for 2.5 seconds", "Selesai sendiri saat kamu diam 2,5 detik"), c.voice_auto_stop, Setting::VoiceStop),
    ]);
    ui.group(x, y + 12.0, w, vec![
        row(l(en, "Spoken language", "Bahasa bicara"), l(en, "A fixed language is faster and more accurate", "Bahasa yang dipilih lebih cepat dan lebih tepat"), pick(280.0, &[("auto", l(en, "Automatic", "Otomatis")), ("id", "Indonesia"), ("en", "English")], lang, |v| WinAction::VoiceLanguage(v.into()))),
        row(l(en, "Accuracy", "Ketepatan"), l(en, "Accurate makes fewer mistakes and takes about three times longer", "Teliti lebih sedikit salah, tapi sekitar tiga kali lebih lama"), pick(200.0, &[("base", l(en, "Fast", "Cepat")), ("small", l(en, "Accurate", "Teliti"))], if small { "small" } else { "base" }, |m| WinAction::VoiceModel(m.into()))),
        row(l(en, "Microphone", "Mikrofon"), l(en, "Wisp uses the default microphone of Windows", "Wisp memakai mikrofon bawaan Windows"), button(l(en, "Change…", "Ganti…"), false, WinAction::MicSettings)),
    ]);
}

fn about(ui: &mut Ui, c: &Settings, st: &WinState, x: f32, w: f32) {
    let (en, p) = (c.en(), ui.p);
    ui.heading(&format!("Wisp {}", env!("CARGO_PKG_VERSION")), l(en, "A light Dynamic Island for Windows, written from scratch in Rust.", "Dynamic Island ringan untuk Windows, ditulis dari nol dengan Rust."), x);
    let first = match &st.update {
        Some(v) => row(&format!("Wisp {v} {}", l(en, "is available", "tersedia")), l(en, "Downloads from GitHub, then Wisp restarts", "Diunduh dari GitHub, lalu Wisp mulai ulang"), Ctl::Button(l(en, "Update now", "Update sekarang").into(), true, WinAction::InstallUpdate)),
        None => row(if st.checked { l(en, "Wisp is up to date", "Wisp sudah versi terbaru") } else { l(en, "Updates", "Update") }, l(en, "Installed only when you press Update", "Dipasang hanya saat kamu menekan Update"), Ctl::Button(l(en, "Check now", "Cek sekarang").into(), false, WinAction::CheckUpdate)),
    };
    let y = ui.group(x, TOP, w, vec![
        first,
        toggle(l(en, "Look for updates by itself", "Cek update sendiri"), l(en, "Asks GitHub once at every start", "Bertanya ke GitHub sekali setiap mulai"), c.update_check, Setting::UpdateCheck),
    ]);
    let y = ui.group(x, y + 12.0, w, vec![
        row(l(en, "Export settings", "Ekspor pengaturan"), l(en, "Save them to a file, for a new PC", "Simpan ke file, misalnya untuk PC baru"), Ctl::Button(l(en, "Export…", "Ekspor…").into(), false, WinAction::Export)),
        row(l(en, "Import settings", "Impor pengaturan"), l(en, "Replaces the current settings with those in a file", "Mengganti pengaturan sekarang dengan isi file"), Ctl::Button(l(en, "Import…", "Impor…").into(), false, WinAction::Import)),
        row(l(en, "Data folder", "Folder data"), l(en, "Settings, lyrics, to-dos and received files", "Pengaturan, lirik, tugas, dan file yang diterima"), Ctl::Button(l(en, "Open", "Buka").into(), false, WinAction::OpenData)),
    ]);
    let y = ui.group(x, y + 12.0, w, vec![
        row(l(en, "Tour", "Tur"), l(en, "Shows the first steps in the island again", "Menampilkan lagi langkah pertama di island"), Ctl::Button(l(en, "Replay", "Ulangi").into(), false, WinAction::ReplayTour)),
        row("GitHub", l(en, "Source code, releases and issues", "Kode sumber, rilis, dan laporan masalah"), Ctl::Button(l(en, "Open", "Buka").into(), false, WinAction::OpenRepo)),
    ]);
    ui.c.text(l(en, "MIT license · Inter font under SIL OFL 1.1", "Lisensi MIT · Font Inter dengan SIL OFL 1.1"), x + 4.0, y + 24.0, w, 11.5, Weight::Regular, p.faint, Align::Left);
}

fn today(ui: &mut Ui, c: &Settings, st: &WinState, x: f32, w: f32) {
    let (en, p) = (c.en(), ui.p);
    ui.heading(l(en, "Today", "Hari ini"), l(en, "Sunrise and sunset, a world clock, weather and gentle breaks.", "Matahari terbit dan terbenam, jam dunia, cuaca, dan pengingat istirahat."), x);
    let y = ui.group(x, TOP, w, vec![
        toggle(l(en, "Weather", "Cuaca"), l(en, "Forecast for your city from Open-Meteo, every 30 minutes", "Prakiraan kotamu dari Open-Meteo, tiap 30 menit"), c.weather, Setting::Weather),
        toggle(l(en, "Air quality", "Kualitas udara"), l(en, "The US air quality index on the Weather page", "Indeks kualitas udara AS di halaman Cuaca"), c.air_quality, Setting::AirQuality),
    ]);
    let cy = y + 14.0;
    let modes = [(false, l(en, "Your cities", "Kotamu")), (true, l(en, "World clock (up to 3)", "Jam dunia (maks. 3)"))];
    let Ctl::Pick(_, items) = pick(320.0, &modes, st.world_mode, WinAction::CityMode) else { return };
    ui.segmented(x, cy, 320.0, &items);
    let saved = if st.world_mode { &c.clocks } else { &c.places };

    // The search field: typing on this page always goes here.
    let fy = cy + 42.0;
    let lw = if st.world_mode { 0.0 } else { 146.0 };
    let fw = w - if lw > 0.0 { lw + 10.0 } else { 0.0 };
    ui.c.rect(x, fy, fw, 40.0, 12.0, p.card);
    ui.c.stroke_rect(x, fy, fw, 40.0, 12.0, 1.5, p.accent);
    icons::draw(ui.c, Icon::Search, x + 21.0, fy + 20.0, 14.0, p.muted);
    if st.query.is_empty() {
        ui.c.text(l(en, "Type a city or district, for example Malang", "Ketik kota atau kecamatan, misalnya Malang"), x + 41.0, fy + 20.0, fw - 56.0, 13.5, Weight::Regular, p.faint, Align::Left);
        ui.c.rect(x + 38.0, fy + 11.0, 1.5, 18.0, 0.0, p.ink);
    } else {
        let shown = ui.tail(&st.query, fw - 90.0);
        ui.c.text(&shown, x + 39.0, fy + 20.0, fw - 80.0, 13.5, Weight::Medium, p.ink, Align::Left);
        let tw = ui.c.measure(&shown, 13.5, Weight::Medium);
        ui.c.rect(x + 40.0 + tw, fy + 11.0, 1.5, 18.0, 0.0, p.ink);
        let bx = x + fw - 36.0;
        if ui.hov(bx, fy + 6.0, 28.0, 28.0) {
            ui.c.rect(bx, fy + 6.0, 28.0, 28.0, 8.0, p.hover);
        }
        icons::draw(ui.c, Icon::Close, bx + 14.0, fy + 20.0, 11.0, p.muted);
        ui.hit(bx, fy + 6.0, 28.0, 28.0, WinAction::PlaceClear);
    }
    if lw > 0.0 {
        let label = if st.locating { l(en, "Looking…", "Mencari…") } else { l(en, "My location", "Lokasiku") };
        ui.button(x + fw + 10.0, fy, lw, 40.0, label, Rank::Tinted, WinAction::Locate);
    }

    let ly = fy + 50.0;
    let rh = 42.0;
    let searching = !st.query.trim().is_empty();
    let found: &[Place] = if let Found::Some(f) = &st.found { f } else { &[] };
    let list: &[Place] = if searching { found } else { saved };
    if list.is_empty() {
        let (head, sub) = match (&st.found, searching) {
            (Found::Offline, true) => (l(en, "The search did not answer", "Pencarian tidak menjawab"), l(en, "Check the internet, then type again.", "Cek internet, lalu ketik lagi.")),
            (Found::None, true) => (l(en, "No place with this name", "Tidak ada tempat dengan nama ini"), l(en, "Check the spelling, or try the nearest larger town.", "Cek ejaannya, atau coba kota terdekat yang lebih besar.")),
            (_, true) => (l(en, "Searching…", "Mencari…"), ""),
            _ if st.world_mode => (l(en, "No world clock yet", "Belum ada jam dunia"), l(en, "Search for a city above to add its time.", "Cari kota di atas untuk menambahkan jamnya.")),
            _ => (l(en, "Where are you?", "Kamu di kota mana?"), l(en, "Weather, sunrise and sunset follow the city you choose.", "Cuaca, matahari terbit, dan terbenam mengikuti kota yang dipilih.")),
        };
        ui.card(x, ly, w, rh * PLACE_ROWS as f32);
        let my = ly + rh * PLACE_ROWS as f32 / 2.0;
        icons::draw(ui.c, if searching { Icon::Search } else { Icon::Place }, x + w / 2.0, my - 32.0, 22.0, p.accent);
        ui.c.text(head, x, my, w, 14.0, Weight::Semibold, p.ink, Align::Center);
        ui.c.text(sub, x, my + 22.0, w, 12.0, Weight::Regular, p.muted, Align::Center);
    } else {
        let from = st.scroll.min(list.len().saturating_sub(PLACE_ROWS));
        let rows = (list.len() - from).min(PLACE_ROWS);
        // Always the same height, so nothing jumps while typing.
        ui.card(x, ly, w, PLACE_ROWS as f32 * rh);
        for (i, place) in list.iter().enumerate().skip(from).take(rows) {
            let ry = ly + (i - from) as f32 * rh;
            let mid = ry + rh / 2.0;
            let own = !searching;
            let pick = searching || !st.world_mode;
            let side = if own { 50.0 } else { 0.0 };
            if pick && ui.hov(x, ry, w - side, rh) {
                ui.c.rect(x + 4.0, ry + 3.0, w - side - 8.0, rh - 6.0, 10.0, p.hover);
            }
            if i > from {
                ui.c.rect(x + 16.0, ry, w - 32.0, 1.0, 0.0, p.divider);
            }
            let on = own && !st.world_mode && place.key == c.city;
            let mark = if on { Icon::Check } else if own { Icon::Place } else { Icon::Plus };
            icons::draw(ui.c, mark, x + 24.0, mid, 13.0, if on || !own { p.accent } else { p.faint });
            let nw = ui.c.measure(&place.name, 13.5, Weight::Semibold).min(230.0);
            ui.c.text(&place.name, x + 44.0, mid, nw + 2.0, 13.5, Weight::Semibold, if on { p.accent } else { p.ink }, Align::Left);
            ui.c.text(&place.region, x + 56.0 + nw, mid, w - side - nw - 72.0, 12.0, Weight::Regular, p.muted, Align::Left);
            if pick {
                ui.hit(x, ry, w - side, rh, if searching { WinAction::PlacePick(i) } else { WinAction::PlaceUse(place.key.clone()) });
            }
            if own {
                let del = x + w - 42.0;
                let dh = ui.hov(del, mid - 14.0, 28.0, 28.0);
                if dh {
                    ui.c.rect(del, mid - 14.0, 28.0, 28.0, 8.0, p.danger_bg);
                }
                icons::draw(ui.c, Icon::Trash, del + 14.0, mid, 13.0, if dh { p.danger } else { p.faint });
                ui.hit(del, mid - 14.0, 28.0, 28.0, WinAction::PlaceDelete(place.key.clone()));
            }
        }
        if list.len() > PLACE_ROWS {
            let text = format!("{}–{} {} {} · {}", from + 1, from + rows, l(en, "of", "dari"), list.len(), l(en, "scroll for more", "gulir untuk lainnya"));
            ui.c.text(&text, x + 330.0, cy + 16.0, w - 334.0, 12.0, Weight::Medium, p.muted, Align::Right);
        }
    }
    let ry = ly + rh * PLACE_ROWS as f32 + 14.0;
    let off = l(en, "Off", "Mati");
    ui.group(x, ry, w, vec![
        row(l(en, "Drink water", "Minum air"), l(en, "Reminds you until you reach your glasses", "Mengingatkan sampai target gelas tercapai"), pick(240.0, &[(0, off), (30, "30m"), (60, "60m"), (90, "90m")], c.water_minutes, WinAction::Water)),
        row(l(en, "Eye break", "Istirahat mata"), l(en, "Look 6 metres away for 20 seconds", "Lihat sejauh 6 meter selama 20 detik"), pick(240.0, &[(0, off), (20, "20m"), (30, "30m"), (45, "45m")], c.eye_minutes, WinAction::Eye)),
    ]);
}

fn todo(ui: &mut Ui, c: &Settings, st: &WinState, x: f32, w: f32) {
    let (en, p) = (c.en(), ui.p);
    ui.heading(l(en, "To-do", "Tugas"), l(en, "Type and press Enter. Start with a time like 09:30 for a reminder.", "Ketik lalu tekan Enter. Awali dengan jam seperti 09:30 untuk pengingat."), x);
    let y = TOP;
    let iw = w - 230.0;
    ui.c.rect(x, y, iw, 40.0, 12.0, p.card);
    ui.c.stroke_rect(x, y, iw, 40.0, 12.0, 1.5, p.accent);
    if st.input.is_empty() {
        ui.c.text(l(en, "09:30 Call the clinic", "09:30 Telepon klinik"), x + 18.0, y + 20.0, iw - 32.0, 13.5, Weight::Regular, p.faint, Align::Left);
        ui.c.rect(x + 15.0, y + 11.0, 1.5, 18.0, 0.0, p.ink);
    } else {
        let shown = &ui.tail(&st.input, iw - 40.0);
        ui.c.text(shown, x + 16.0, y + 20.0, iw - 32.0, 13.5, Weight::Medium, p.ink, Align::Left);
        let cw = ui.c.measure(shown, 13.5, Weight::Medium);
        ui.c.rect(x + 17.0 + cw, y + 11.0, 1.5, 18.0, 0.0, p.ink);
    }
    let dx = x + iw + 10.0;
    let hov = ui.hov(dx, y, 118.0, 40.0);
    ui.c.rect(dx, y, 118.0, 40.0, 12.0, if st.input_daily { p.tint } else if hov { p.hover } else { p.card });
    ui.c.stroke_rect(dx, y, 118.0, 40.0, 12.0, 1.0, if st.input_daily { p.accent } else { p.border });
    icons::draw(ui.c, Icon::Refresh, dx + 21.0, y + 20.0, 13.0, if st.input_daily { p.accent } else { p.muted });
    ui.c.text(l(en, "Every day", "Tiap hari"), dx + 35.0, y + 20.0, 80.0, 12.5, Weight::Semibold, if st.input_daily { p.accent } else { p.ink }, Align::Left);
    ui.hit(dx, y, 118.0, 40.0, WinAction::TodoDaily);
    ui.button(dx + 128.0, y, 92.0, 40.0, l(en, "Add", "Tambah"), Rank::Main, WinAction::TodoAdd);

    let ly = y + 54.0;
    if st.todos.is_empty() {
        ui.c.text(l(en, "No items yet.", "Belum ada tugas."), x + 4.0, ly + 16.0, w, 13.0, Weight::Medium, p.muted, Align::Left);
        return;
    }
    let rh = 46.0;
    let from = st.scroll.min(st.todos.len().saturating_sub(TODO_ROWS));
    let rows = (st.todos.len() - from).min(TODO_ROWS);
    ui.card(x, ly, w, rows as f32 * rh);
    for (i, t) in st.todos.iter().skip(from).take(rows).enumerate() {
        let ry = ly + i as f32 * rh;
        if ui.hov(x, ry, w - 50.0, rh) {
            ui.c.rect(x + 4.0, ry + 3.0, w - 54.0, rh - 6.0, 10.0, p.hover);
        }
        if i > 0 {
            ui.c.rect(x + 16.0, ry, w - 32.0, 1.0, 0.0, p.divider);
        }
        let (bx, by) = (x + 28.0, ry + rh / 2.0);
        if t.done {
            ui.c.circle(bx, by, 9.0, p.accent);
            icons::draw(ui.c, Icon::Check, bx, by, 10.0, p.card);
        } else {
            ui.c.ring(bx, by, 8.5, 1.5, p.faint);
        }
        let tag = match (t.at, t.daily) {
            (Some(at), true) => format!("{} · {}", crate::day::hhmm(at), l(en, "every day", "tiap hari")),
            (Some(at), false) => crate::day::hhmm(at),
            (None, true) => l(en, "every day", "tiap hari").to_string(),
            (None, false) => String::new(),
        };
        ui.c.text(&t.title, x + 50.0, by, w - 250.0, 13.5, Weight::Medium, if t.done { p.faint } else { p.ink }, Align::Left);
        ui.c.text(&tag, x + w - 200.0, by, 140.0, 11.5, Weight::Medium, p.muted, Align::Right);
        ui.hit(x, ry, w - 50.0, rh, WinAction::TodoToggle(t.id));
        let del = x + w - 44.0;
        let dh = ui.hov(del, by - 14.0, 28.0, 28.0);
        if dh {
            ui.c.rect(del, by - 14.0, 28.0, 28.0, 8.0, p.danger_bg);
        }
        icons::draw(ui.c, Icon::Trash, del + 14.0, by, 13.0, if dh { p.danger } else { p.faint });
        ui.hit(del, by - 14.0, 28.0, 28.0, WinAction::TodoDelete(t.id));
    }
    if st.todos.len() > TODO_ROWS {
        let text = format!("{}–{} {} {} · {}", from + 1, from + rows, l(en, "of", "dari"), st.todos.len(), l(en, "scroll for more", "gulir untuk lainnya"));
        ui.c.text(&text, x + 4.0, ly + rows as f32 * rh + 20.0, w, 12.0, Weight::Medium, p.muted, Align::Left);
    }
}

/// Every page in Indonesian and light, then in English and dark.
pub fn preview(dir: &Path, text: &mut Text) -> std::io::Result<()> {
    use crate::agents::{Agent, Kind};
    let t = |id, title: &str, done, daily, at| crate::day::Todo { id, title: title.into(), done, daily, at };
    let a = |kind, found, mcp, status_line| Agent { kind, found, mcp, status_line, foreign_status: false };
    let mut st = WinState {
        input: "17:00 Pick up the".into(),
        todos: vec![t(2, "Send the slides to Rani", false, false, Some(900)), t(1, "Stretch and refill water", false, true, None), t(3, "Morning walk", true, true, Some(360))],
        agents: vec![a(Kind::ClaudeCode, true, true, Some(true)), a(Kind::Codex, true, false, None), a(Kind::Gemini, false, false, None), a(Kind::Cursor, true, true, None), a(Kind::ClaudeDesktop, false, false, None)],
        codex: Some("codex.exe".into()),
        claude: true,
        transfer_on: true,
        transfer_url: "http://192.168.1.20:47120/p/8f3a".into(),
        ..WinState::default()
    };
    for (lang, dark) in [("id", false), ("en", true)] {
        let cfg = Settings { language: lang.into(), autostart: true, ..Settings::default() };
        st.dark = dark;
        let mut cfg = cfg;
        for (name, region, lat, lon) in [("Jakarta", "Indonesia", -6.2, 106.8), ("Malang", "Kotamadya Malang, Jawa Timur, Indonesia", -7.98, 112.63)] {
            cfg.add_place(Place::new(name.into(), region.into(), lat, lon, String::new()));
        }
        if dark {
            st.query = "Sleman".into();
            st.found = Found::Some(["Yogyakarta", "Kabupaten Indramayu, Jawa Barat", "Kabupaten Pamekasan, Jawa Timur"].iter().map(|r| Place::new("Sleman".into(), format!("{r}, Indonesia"), 1.0, r.len() as f64, String::new())).collect());
        } else {
            st.page = Page::Today;
            let (pm, _) = render(&Settings { language: lang.into(), ..Settings::default() }, &st, text, 1.5);
            std::fs::write(dir.join("3x-window-today-empty.png"), crate::png::encode_pixmap(&pm))?;
        }
        for (i, page) in PAGES.iter().enumerate() {
            st.page = *page;
            let (pm, _) = render(&cfg, &st, text, 1.5);
            let name = format!("3{i}-window-{page:?}-{}.png", if dark { "dark" } else { "light" }).to_lowercase();
            std::fs::write(dir.join(name), crate::png::encode_pixmap(&pm))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every control must lie inside the window, in both languages, also with
    /// the longest texts and the most screens.
    #[test]
    fn everything_fits() {
        use crate::agents::{Agent, KINDS};
        let mut text = Text::new();
        let agents = KINDS.iter().map(|&kind| Agent { kind, found: true, mcp: false, status_line: None, foreign_status: false }).collect();
        let todos = (0..30).map(|id| crate::day::Todo { id, title: "x".into(), done: false, daily: true, at: Some(60) }).collect();
        let mut st = WinState { agents, todos, monitors: 4, transfer_on: true, transfer_url: "http://192.168.100.200:47120/p/8f3a".into(), ..Default::default() };
        for (lang, ready) in [("id", true), ("en", true), ("id", false), ("en", false)] {
            let cfg = Settings { language: lang.into(), voice: true, ..Settings::default() };
            st.voice_ready = ready;
            let mut cfg = cfg;
            for n in 0..9 {
                cfg.add_place(Place::new("A place with a very long name indeed, in a far land".into(), "x".repeat(180), 1.0, n as f64, String::new()));
            }
            st.query = if ready { "W".repeat(80) } else { String::new() };
            st.found = if lang == "id" { Found::Some(cfg.places.clone()) } else { Found::Offline };
            st.voice_key_taken = ready;
            st.voice_said = Some("Besok pagi kita rapat jam sembilan, jangan lupa bawa laptop dan catatan minggu lalu. ".repeat(2));
            for a in &mut st.agents {
                a.mcp = ready;
            }
            for page in PAGES {
                st.page = page;
                let (_, hits) = render(&cfg, &st, &mut text, 1.0);
                for (h, a) in &hits {
                    assert!(h.x >= 0.0 && h.y >= 0.0 && h.x + h.w <= W && h.y + h.h <= H - 8.0, "{lang} {page:?} {a:?} {h:?}");
                }
            }
        }
    }
}
