//! Drawing the island: the ink body, the breath line, and the compact states.
//! Expanded panels live in `panels.rs`.

use tiny_skia::{Pixmap, PixmapMut};

use crate::config::Shape;
use crate::gfx::{Body, Canvas, Color, draw_body, mix, with_alpha};
use crate::icons::{self, Icon};
use crate::island::model::*;
use crate::island::{panels, sky};
use crate::island::widgets::{Style, Ui};
use crate::text::{Align, Text, Weight};
use crate::theme::*;

/// What a drawn frame leaves behind for the mouse.
pub struct Frame {
    /// Hit areas in logical units relative to the frame.
    pub hits: Vec<(Hit, Action)>,
    /// Island body in logical units relative to the frame.
    pub body: Hit,
}

/// Draws one frame into a buffer of its own (previews and timings).
pub fn render(m: &Island, text: &mut Text, scale: f32) -> (Pixmap, Frame) {
    let (w, h) = buffer_size(m, scale, (0.0, 0.0));
    let mut pm = Pixmap::new(w, h).unwrap();
    let f = draw(m, text, scale, (0.0, 0.0), pm.as_mut());
    (pm, f)
}

/// The frame size (logical) a given island size needs.
pub fn frame_size(m: &Island, w: f32, h: f32) -> (f32, f32) {
    let top = if m.cfg.shape == Shape::Notch { 0.0 } else { 8.0 };
    let pad = SHADOW_PAD.max(if m.expanded { 0.0 } else { m.side_room() + 12.0 });
    (w + pad * 2.0, top + h + SHADOW_PAD + 6.0)
}

fn frame_box(m: &Island, min: (f32, f32)) -> (f32, f32) {
    let (w, h) = frame_size(m, m.shape.w.value.max(20.0), m.shape.h.value.max(8.0));
    (w.max(min.0), h.max(min.1))
}

/// Pixels the next frame needs when it must be at least `min` (logical).
pub fn buffer_size(m: &Island, scale: f32, min: (f32, f32)) -> (u32, u32) {
    let (w, h) = frame_box(m, min);
    (((w * scale).ceil() as u32).max(1), ((h * scale).ceil() as u32).max(1))
}

/// Draws the island centred in `pm`, an empty buffer of `buffer_size`. While
/// the shape moves the host passes one fixed `min`, which spares the window
/// from being resized on every frame.
pub fn draw(m: &Island, text: &mut Text, scale: f32, min: (f32, f32), mut pm: PixmapMut) -> Frame {
    let w = m.shape.w.value.max(20.0);
    let h = m.shape.h.value.max(8.0);
    let notch = m.cfg.shape == Shape::Notch;
    let top = if notch { 0.0 } else { 8.0 };
    let (fw0, _) = frame_size(m, w, h);
    let (fw, _) = frame_box(m, min);
    let mut hits = Vec::new();
    let x = (fw0 - w) / 2.0 + ((fw - fw0) / 2.0 * scale).round() / scale;
    let body = Hit { x, y: top, w, h };
    let alpha = m.shape.content.value.clamp(0.0, 1.0);
    // Tall bodies fade from lit ink to near-black; the small pill stays flat.
    let tall = ((h - 50.0) / 90.0).clamp(0.0, 1.0);
    let ink = ink_of(&m.cfg.ink);
    let mut lit = mix(ink.pill, ink.top, tall);
    if !m.expanded && m.hover.is_some() {
        // The closed island answers the mouse: it can be opened.
        lit = mix(lit, (120, 128, 142, 255), if m.compact() == Compact::Idle { 0.05 } else { 0.16 });
    }
    let mut lit_right = lit;
    let mut lift = (h * 0.6).clamp(12.0, 170.0);
    if m.expanded {
        // Every section has its own light from above; music brings the album's.
        let (left, right, much) = match m.tab {
            Tab::Music if m.media.available => {
                let (a, b) = m.media.wash.unwrap_or((m.media.accent(), m.media.accent()));
                (a, b, 0.40)
            }
            Tab::Today => {
                let sky = super::sky::light_of(m);
                (sky, mix(sky, (120, 90, 200, 255), 0.35), 0.26)
            }
            Tab::Focus if m.focus.phase == Phase::Break => (MINT, (90, 170, 230, 255), 0.13),
            Tab::Focus => ((255, 150, 84, 255), (240, 110, 130, 255), 0.17),
            _ => (WHITE, WHITE, 0.0),
        };
        lit_right = mix(lit, right, much * alpha);
        lit = mix(lit, left, much * alpha);
        lift += (h * 0.8 - lift) * alpha;
    }
    draw_body(&mut pm, scale, &Body {
        x,
        y: top,
        w,
        h,
        r: m.shape.r.value,
        notch,
        top: lit,
        top_right: lit_right,
        bottom: mix(ink.pill, ink.bottom, tall),
        lift,
        shadow: if m.expanded { 1.25 } else { 0.9 },
        spread: 20.0,
    });
    let mut c = Canvas::new(pm, scale, text);
    let mut ui = Ui { c: &mut c, hits: &mut hits, hover: m.hover, pressed: m.pressed };
    if alpha > 0.02 {
        if m.expanded {
            panels::draw(&mut ui, m, x, top, w, h, alpha);
        } else {
            draw_compact(&mut ui, m, x, top, w, h, alpha);
        }
    }
    draw_breath(ui.c, m, x, top, w, h);
    if !m.expanded {
        for (i, b) in m.bubbles.iter().enumerate() {
            if b.grow.value > 0.02 {
                bubble(&mut ui, m, b, i == 0, x, top, w, h, notch);
            }
        }
        // Compact content hits must win over the generic expand hit.
        ui.hits.insert(0, (body, Action::Expand));
    } else if let Some((h, _)) = m.focus_at.and_then(|i| hits.get(i)) {
        // Keyboard focus.
        c.stroke_rect(h.x - 2.0, h.y - 2.0, h.w + 4.0, h.h + 4.0, 12.0_f32.min(h.h / 2.0 + 2.0), 2.0, MINT);
    }
    Frame { hits, body }
}

/// A small round companion of the closed island. It swells beside it and
/// keeps one thing in sight: how much time is left, how far a build is.
#[allow(clippy::too_many_arguments)]
fn bubble(ui: &mut Ui, m: &Island, b: &Bubble, right: bool, x: f32, y: f32, w: f32, h: f32, notch: bool) {
    let grow = b.grow.value.clamp(0.0, 1.15);
    // It swells in its own place, so it never covers the island.
    let d = BUBBLE * grow;
    let r = d / 2.0;
    let out = BUBBLE_GAP + BUBBLE / 2.0;
    let cx = if right { x + w + out } else { x - out };
    let cy = y + h.min(48.0) / 2.0 + if notch { 3.0 } else { 0.0 };
    let show = ((grow - 0.45) / 0.55).clamp(0.0, 1.0);
    let ink = ink_of(&m.cfg.ink);
    let hot = ui.hovered(cx - r, cy - r, d, d);
    ui.c.shadow(cx, cy + 3.0, r * 0.9, 10.0, 0.20 * show);
    ui.c.circle(cx, cy, r, if hot { mix(ink.pill, (120, 128, 142, 255), 0.2) } else { ink.pill });
    ui.c.ring(cx, cy, r - 0.4, 0.8, (255, 255, 255, 22));
    let a = |c: Color| with_alpha(c, show);
    let ring = |ui: &mut Ui, frac: f32, col: Color| {
        ui.c.ring(cx, cy, r - 4.6, 2.2, a((255, 255, 255, 30)));
        ui.c.arc(cx, cy, r - 4.6, 0.0, std::f32::consts::TAU * frac.clamp(0.0, 1.0), 2.4, a(col));
    };
    match b.what {
        Compact::Focus => {
            let left = m.focus.remaining(m.now);
            ring(ui, (left / m.focus.total.max(1.0)) as f32, if m.focus.phase == Phase::Work { AMBER } else { MINT });
            let n = if left > 60.0 { (left / 60.0).ceil() } else { left.ceil() };
            ui.c.text_ex(&format!("{n:.0}"), cx - r, cy, d, if n >= 100.0 { 9.5 } else { 11.5 }, Weight::Bold, -0.01, a(TEXT), Align::Center, None);
        }
        Compact::Media => {
            let ar = r - 4.0;
            match &m.media.art {
                Some(p) => ui.c.picture(p, cx - ar, cy - ar, ar * 2.0, ar * 2.0, ar, show),
                None => icons::draw(ui.c, Icon::Music, cx, cy, 13.0, a(m.media.accent())),
            }
        }
        Compact::Activity => match m.activity.as_ref().and_then(|x| x.progress) {
            Some(p) => {
                ring(ui, p as f32 / 100.0, MINT);
                ui.c.text_ex(&p.min(100).to_string(), cx - r, cy, d, if p >= 100 { 9.5 } else { 11.5 }, Weight::Bold, -0.01, a(TEXT), Align::Center, None);
            }
            None if m.activity.is_some() => {
                ring(ui, 0.28, MINT);
                icons::draw(ui.c, Icon::Pulse, cx, cy, 11.0, a(MINT));
            }
            None => icons::draw(ui.c, Icon::Check, cx, cy, 14.0, a(MINT)),
        },
        Compact::Download => {
            icons::draw(ui.c, Icon::Download, cx, cy, 14.0, a(BLUE));
            if m.downloads.len() > 1 {
                ui.c.circle(cx + r * 0.62, cy - r * 0.62, 6.5, a(BLUE));
                ui.c.text(&m.downloads.len().min(9).to_string(), cx + r * 0.62 - 7.0, cy - r * 0.62, 14.0, 9.0, Weight::Bold, a((10, 16, 30, 255)), Align::Center);
            }
        }
        Compact::Watch => {
            let i = m.cfg.pulse_watch.unwrap_or(0).min(2);
            let low = m.pulse[i].lowest(crate::pulse::now()).map_or(100, |w| w.left);
            ring(ui, low as f32 / 100.0, if low <= m.cfg.pulse_alert { AMBER } else { MINT });
            let (icon, col) = look([ToastKind::Codex, ToastKind::Claude, ToastKind::Agent][i]);
            icons::draw(ui.c, icon, cx, cy, 12.0, a(col));
        }
        Compact::Agent => {
            // The most urgent session stands for all of them.
            let rows = m.agent_rows();
            let (slot, state) = rows.first().map_or((crate::live::CLAUDE, AgentState::Idle), |(s, st)| (s.slot, *st));
            let (icon, col) = look(if slot == crate::live::CODEX { ToastKind::Codex } else { ToastKind::Claude });
            icons::draw(ui.c, icon, cx, cy, 16.0, a(col));
            let (bx, by) = (cx + r * 0.62, cy + r * 0.62);
            match state {
                AgentState::Waiting => {
                    ui.c.circle(bx, by, 7.6, a(ink.pill));
                    ui.c.circle(bx, by, 6.0, a(AMBER));
                    ui.c.text("?", bx - 6.0, by, 12.0, 9.5, Weight::Heavy, a((24, 18, 6, 255)), Align::Center);
                }
                AgentState::Done(_) => {
                    let n = rows.iter().filter(|(_, st)| matches!(st, AgentState::Done(_))).count();
                    ui.c.circle(bx, by, 7.6, a(ink.pill));
                    ui.c.circle(bx, by, 6.0, a(MINT));
                    if n > 1 {
                        ui.c.text(&n.min(9).to_string(), bx - 6.0, by, 12.0, 9.0, Weight::Heavy, a((8, 28, 20, 255)), Align::Center);
                    } else {
                        icons::draw(ui.c, Icon::Check, bx, by, 7.5, a((8, 28, 20, 255)));
                    }
                }
                _ => {
                    ui.c.circle(bx, by, 4.6, a(ink.pill));
                    ui.c.circle(bx, by, 3.0, a(BLUE));
                }
            }
        }
        _ => icons::draw(ui.c, Icon::Copy, cx, cy, 14.0, a(MINT)),
    }
    if let Some(t) = b.what.tab().filter(|_| b.grow.target > 0.0) {
        let act = match b.what {
            Compact::Agent => m.agent_click(),
            Compact::Watch => Action::AgentPage(1),
            _ => Action::Tab(t),
        };
        ui.hit(cx - r - 2.0, cy - r - 2.0, d + 4.0, d + 4.0, act);
    }
}

/// The breath line: a soft glow along the bottom edge. It shows progress for
/// activities, the album colour while music plays, and red while listening.
fn draw_breath(c: &mut Canvas, m: &Island, x: f32, y: f32, w: f32, h: f32) {
    if m.expanded || h < 26.0 {
        return;
    }
    let (frac, color, pulse) = match m.compact() {
        Compact::Activity => match &m.activity {
            Some(a) => (a.progress.map(|p| p as f32 / 100.0), MINT, a.progress.is_none()),
            None => (Some(1.0), MINT, false),
        },
        Compact::Download => (None, BLUE, m.downloads.iter().any(|d| !d.paused)),
        Compact::Focus => {
            let f = m.focus.remaining(m.now) / m.focus.total.max(1.0);
            (Some(1.0 - f as f32), if m.focus.phase == Phase::Work { AMBER } else { MINT }, false)
        }
        Compact::Media if m.media.playing => (None, m.media.accent(), true),
        _ => return,
    };
    let inset = (h / 2.0).min(18.0);
    let lx = x + inset;
    let lw = w - inset * 2.0;
    let ly = y + h - 2.6;
    match frac {
        Some(f) => {
            c.rect(lx, ly, lw, 1.6, 0.8, (255, 255, 255, 20));
            let fw = (lw * f.clamp(0.0, 1.0)).max(2.0);
            for (grow, a) in [(3.0, 0.10), (1.6, 0.22), (0.0, 1.0)] {
                c.rect(lx - grow * 0.3, ly - grow, fw + grow * 0.6, 1.6 + grow * 2.0, 0.8 + grow, with_alpha(color, a));
            }
        }
        None => {
            let breathe = if pulse { 0.55 + 0.45 * (m.eq_phase * 0.9).sin().abs() } else { 1.0 };
            let gw = lw * (0.28 + 0.12 * breathe);
            let gx = x + (w - gw) / 2.0;
            for (grow, a) in [(3.0, 0.08), (1.5, 0.18), (0.0, 0.85)] {
                c.rect(gx - grow, ly - grow, gw + grow * 2.0, 1.6 + grow * 2.0, 0.8 + grow, with_alpha(color, a * breathe));
            }
        }
    }
}

/// Four soft dots that rise and fall with the music: Wisp's signature
/// "breathing" level indicator.
pub fn wisp_dots(c: &mut Canvas, cx: f32, cy: f32, phase: f32, active: bool, color: Color, scale: f32) {
    for i in 0..4 {
        let t = phase * (1.0 + i as f32 * 0.17) + i as f32 * 1.3;
        let lift = if active { (t.sin() * 0.5 + 0.5) * 7.0 * scale } else { 0.0 };
        let x = cx + (i as f32 - 1.5) * 5.2 * scale;
        let r = (1.9 + if active { (t * 1.3).cos().abs() * 0.5 } else { 0.0 }) * scale;
        c.circle(x, cy + 3.5 * scale - lift, r, with_alpha(color, if active { 0.55 + lift / (14.0 * scale) } else { 0.4 }));
    }
}


/// The symbol and colour of a message. Agents show their own logo.
pub fn look(kind: ToastKind) -> (Icon, Color) {
    match kind {
        ToastKind::Info => (Icon::Bell, BLUE),
        ToastKind::File => (Icon::Phone, MINT),
        ToastKind::Agent => (Icon::Pulse, LILAC),
        ToastKind::Claude => (Icon::Claude, CLAUDE),
        ToastKind::Codex => (Icon::Codex, TEXT),
        ToastKind::Gemini => (Icon::Gemini, BLUE),
        ToastKind::Cursor => (Icon::Cursor, TEXT),
        ToastKind::Download => (Icon::Download, BLUE),
        ToastKind::Voice => (Icon::Mic, MINT),
        ToastKind::Warn => (Icon::Bolt, AMBER),
        ToastKind::Done => (Icon::Check, MINT),
    }
}

/// The tile with that symbol; a logo gets more room than a line icon.
pub fn badge(ui: &mut Ui, kind: ToastKind, x: f32, y: f32, size: f32, alpha: f32) {
    let (icon, col) = look(kind);
    let logo = matches!(icon, Icon::Claude | Icon::Codex | Icon::Gemini | Icon::Cursor);
    ui.c.rect(x, y, size, size, size / 3.0, with_alpha(with_alpha(col, if col == TEXT { 0.12 } else { 0.17 }), alpha));
    icons::draw(ui.c, icon, x + size / 2.0, y + size / 2.0, size * if logo { 0.56 } else { 0.43 }, with_alpha(col, alpha));
}

fn draw_compact(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
    let en = m.en();
    let a = |col: Color| with_alpha(col, alpha);
    let cy = y + h / 2.0;
    match m.compact() {
        Compact::Idle if m.glance() => sky::glance(ui, m, x, y, w, h, alpha),
        Compact::Idle => sky::idle(ui, m, x, y, w, h, alpha),
        Compact::Peek => {
            let col = if m.media.playing { m.media.accent() } else { (255, 255, 255, 60) };
            ui.c.rect(x + w / 2.0 - 14.0, cy - 1.0, 28.0, 2.0, 1.0, a(col));
        }
        Compact::Media => draw_media_compact(ui, m, x, y, w, h, alpha),
        Compact::Hud => {
            if let Some((hud, _)) = &m.hud {
                draw_hud(ui, m, hud, x, y, w, h, alpha);
            }
        }
        Compact::Activity => {
            let (title, detail, progress) = match &m.activity {
                Some(act) => (act.title.clone(), act.detail.clone(), act.progress),
                None => (m.activity_done.as_ref().map(|d| d.0.clone()).unwrap_or_default(), None, Some(100)),
            };
            let done = m.activity.is_none();
            if done {
                ui.c.circle(x + 22.0, cy, 9.0, a(with_alpha(MINT, 0.2)));
                icons::draw(ui.c, Icon::Check, x + 22.0, cy, 11.0, a(MINT));
            } else {
                let spin = m.now as f32 * 5.0;
                ui.c.ring(x + 22.0, cy, 8.0, 2.0, a((255, 255, 255, 30)));
                match progress {
                    Some(p) => ui.c.arc(x + 22.0, cy, 8.0, 0.0, std::f32::consts::TAU * p as f32 / 100.0, 2.2, a(MINT)),
                    None => ui.c.arc(x + 22.0, cy, 8.0, spin, 1.8, 2.2, a(MINT)),
                }
            }
            let right = progress.filter(|_| !done).map(|p| format!("{p}%")).unwrap_or_default();
            let rw = if right.is_empty() { 0.0 } else { 44.0 };
            match detail {
                Some(d) if h > 30.0 => {
                    ui.c.text(&title, x + 40.0, cy - 6.5, w - 56.0 - rw, 12.5, Weight::Semibold, a(TEXT), Align::Left);
                    ui.c.text(&d, x + 40.0, cy + 7.5, w - 56.0 - rw, 10.5, Weight::Medium, a(TEXT_2), Align::Left);
                }
                _ => {
                    ui.c.text(&title, x + 40.0, cy, w - 56.0 - rw, 13.0, Weight::Semibold, a(TEXT), Align::Left);
                }
            }
            if rw > 0.0 {
                ui.c.text(&right, x + w - 16.0 - rw, cy, rw, 13.0, Weight::Bold, a(MINT), Align::Right);
            }
        }
        Compact::Download => {
            let Some(d) = m.downloads.first() else { return };
            let (name, state) = download_text(d, en);
            ui.c.circle(x + 26.0, cy, 14.0, a(with_alpha(BLUE, 0.18)));
            icons::draw(ui.c, Icon::Download, x + 26.0, cy, 14.0, a(BLUE));
            ui.c.text(&name, x + 50.0, cy - 8.0, w - 66.0, 13.0, Weight::Semibold, a(TEXT), Align::Left);
            ui.c.text(&state, x + 50.0, cy + 9.0, w - 130.0, 11.5, Weight::Medium, a(TEXT_2), Align::Left);
            if m.downloads.len() > 1 {
                ui.c.text(&format!("+{} {}", m.downloads.len() - 1, l(en, "more", "lagi")), x + w - 80.0, cy + 9.0, 62.0, 11.5, Weight::Semibold, a(BLUE), Align::Right);
            }
        }
        Compact::Focus => {
            let left = m.focus.remaining(m.now);
            let frac = 1.0 - (left / m.focus.total.max(1.0)) as f32;
            let col = if m.focus.phase == Phase::Work { AMBER } else { MINT };
            ui.c.ring(x + 22.0, cy, 8.5, 2.2, a((255, 255, 255, 26)));
            ui.c.arc(x + 22.0, cy, 8.5, 0.0, std::f32::consts::TAU * frac, 2.4, a(col));
            let label = if m.focus.phase == Phase::Work { l(en, "Focus", "Fokus") } else { l(en, "Break", "Istirahat") };
            ui.c.text(label, x + 40.0, cy, 90.0, 12.5, Weight::Semibold, a(TEXT_2), Align::Left);
            ui.c.text_ex(&mmss(left), x, cy, w - 16.0, 15.0, Weight::Heavy, 0.0, a(TEXT), Align::Right, None);
        }
        Compact::Watch => {
            let i = m.cfg.pulse_watch.unwrap_or(0).min(2);
            let s = &m.pulse[i];
            let low = s.lowest(crate::pulse::now());
            let col = match low {
                Some(w) if w.left <= m.cfg.pulse_alert => AMBER,
                _ => MINT,
            };
            let frac = low.map(|w| w.left as f32 / 100.0).unwrap_or(0.0);
            if i < 2 {
                let (icon, ink) = look(if i == 0 { ToastKind::Codex } else { ToastKind::Claude });
                icons::draw(ui.c, icon, x + 21.0, cy, 16.0, a(ink));
            } else {
                ui.c.ring(x + 21.0, cy, 8.0, 2.2, a((255, 255, 255, 26)));
                ui.c.arc(x + 21.0, cy, 8.0, 0.0, std::f32::consts::TAU * frac, 2.4, a(col));
            }
            let short = ["Codex", "Claude", "Custom"][i];
            ui.c.text(short, x + 38.0, cy, 70.0, 12.0, Weight::Semibold, a(TEXT_2), Align::Left);
            let label = match (m.cfg.pulse_masked, low) {
                (true, _) => "••".to_string(),
                (_, Some(w)) => format!("{} {}%", crate::pulse::window_name(&w.label, en), w.left),
                _ => "—".into(),
            };
            ui.c.text(&label, x, cy, w - 16.0, 14.0, Weight::Heavy, a(col), Align::Right);
        }
        Compact::Drop => {
            let n = m.dropping.unwrap_or(1);
            ui.c.rect(x + 10.0, y + 10.0, w - 20.0, h - 20.0, 20.0, a(with_alpha(MINT, 0.10)));
            ui.c.stroke_rect(x + 10.0, y + 10.0, w - 20.0, h - 20.0, 20.0, 1.4, a(with_alpha(MINT, 0.55)));
            icons::draw(ui.c, Icon::Tray, x + 48.0, cy, 26.0, a(MINT));
            let head = if n > 1 { format!("{} {n} {}", l(en, "Drop", "Lepas"), l(en, "files", "file")) } else { l(en, "Drop it here", "Lepas di sini").into() };
            ui.c.text(&head, x + 80.0, cy - 9.0, w - 104.0, 15.0, Weight::Bold, a(TEXT), Align::Left);
            ui.c.text(l(en, "Kept on the shelf, for any app or phone", "Disimpan di rak, untuk aplikasi atau HP"), x + 80.0, cy + 11.0, w - 100.0, 11.0, Weight::Medium, a(TEXT_2), Align::Left);
        }
        Compact::Agent | Compact::Copied => {}
        Compact::Toast => {
            if let Some(t) = &m.toast {
                match &t.icon {
                    Some(p) => {
                        ui.c.rect(x + 16.0, cy - 21.0, 42.0, 42.0, 14.0, a(SURFACE));
                        ui.c.picture(p, x + 23.0, cy - 14.0, 28.0, 28.0, 6.0, alpha);
                    }
                    None => badge(ui, t.kind, x + 16.0, cy - 21.0, 42.0, alpha),
                }
                if t.long() {
                    ui.c.text(&t.title, x + 70.0, cy - 21.0, w - 92.0, 14.0, Weight::Bold, a(TEXT), Align::Left);
                    wrap(ui.c, &t.body, x + 70.0, cy + 1.0, w - 92.0, 12.0, 17.0, 2, a(TEXT_2));
                } else {
                    ui.c.text(&t.title, x + 70.0, cy - 10.0, w - 92.0, 14.0, Weight::Bold, a(TEXT), Align::Left);
                    ui.c.text(&t.body, x + 70.0, cy + 10.0, w - 92.0, 12.0, Weight::Medium, a(TEXT_2), Align::Left);
                }
            }
        }
        Compact::Voice => draw_voice(ui, m, x, y, w, h, alpha),
        Compact::Alarm => draw_alarm(ui, m, x, y, w, h, alpha),
        Compact::Tour => draw_tour(ui, m, x, y, w, h, alpha),
    }
}

/// A ringing alarm: what it is for, and the two answers.
fn draw_alarm(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
    let Some(r) = &m.ringing else { return };
    let en = m.en();
    let a = |col: Color| with_alpha(col, alpha);
    let cy = y + h / 2.0;
    let t = (m.now - r.since) as f32;
    // Rings spread from the bell, which swings with them.
    let bx = x + 46.0;
    if !m.cfg.reduce_motion {
        for k in 0..2 {
            let p = (t * 0.7 + k as f32 * 0.5).fract();
            ui.c.ring(bx, cy, 17.0 + p * 17.0, 1.6, a(with_alpha(AMBER, 0.5 * (1.0 - p))));
        }
    }
    ui.c.circle(bx, cy, 20.0, a(with_alpha(AMBER, 0.2)));
    let swing = if m.cfg.reduce_motion { 0.0 } else { (t * 16.0).sin() * 1.8 };
    icons::draw(ui.c, Icon::Bell, bx + swing, cy, 20.0, a(AMBER));
    ui.c.text_ex(&crate::day::hhmm(r.at), x + 88.0, cy - 9.0, 110.0, 27.0, Weight::Heavy, -0.02, a(TEXT), Align::Left, None);
    // An alarm nobody can hear should say so.
    let silent = m.volume.is_some_and(|(p, muted)| muted || p == 0);
    let sub = if silent { l(en, "The sound is off", "Suara PC mati") } else if r.label.is_empty() { "Alarm" } else { &r.label };
    ui.c.text(sub, x + 88.0, cy + 15.0, w - 310.0, 12.5, Weight::Semibold, a(if silent { RED } else { TEXT_2 }), Align::Left);
    let snooze = format!("{} {} {}", l(en, "Snooze", "Tunda"), m.cfg.snooze_minutes, l(en, "min", "mnt"));
    ui.button(x + w - 218.0, cy - 20.0, 106.0, 40.0, &snooze, Style::Quiet, Action::AlarmSnooze);
    ui.button(x + w - 104.0, cy - 20.0, 86.0, 40.0, l(en, "Stop", "Matikan"), Style::Primary, Action::AlarmStop);
}

fn draw_voice(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
    let en = m.en();
    let a = |col: Color| with_alpha(col, alpha);
    let cy = y + h / 2.0;
    let spinner = |ui: &mut Ui, frac: Option<f32>, col: Color| {
        ui.c.ring(x + 24.0, cy, 9.0, 2.0, a((255, 255, 255, 30)));
        match frac {
            Some(f) => ui.c.arc(x + 24.0, cy, 9.0, 0.0, std::f32::consts::TAU * f, 2.4, a(col)),
            None => ui.c.arc(x + 24.0, cy, 9.0, m.now as f32 * 5.0, 1.8, 2.4, a(col)),
        }
    };
    let two = |ui: &mut Ui, head: &str, sub: &str, tw: f32| {
        ui.c.text(head, x + 46.0, cy - 7.5, tw, 13.0, Weight::Bold, a(TEXT), Align::Left);
        ui.c.text(sub, x + 46.0, cy + 8.5, tw, 11.0, Weight::Medium, a(TEXT_2), Align::Left);
    };
    match &m.voice {
        Voice::Listening { level, since } => {
            let pulse = 0.55 + 0.45 * (m.eq_phase * 1.4).sin().abs();
            ui.c.circle(x + 24.0, cy, 7.0 + 5.0 * level.max(0.3 * pulse), a(with_alpha(RED, 0.26)));
            ui.c.circle(x + 24.0, cy, 5.0, a(RED));
            let head = format!("{} {}", l(en, "Listening", "Mendengarkan"), mmss(m.now - since));
            two(ui, &head, l(en, "Click when done, Esc cancels", "Klik kalau selesai, Esc batal"), w - 184.0);
            // The voice itself moves the bars, so it is clear the mic hears it.
            for i in 0..7 {
                let wave = 0.45 + 0.55 * (m.eq_phase * 2.2 + i as f32 * 0.9).sin().abs();
                let hh = 3.0 + level * 24.0 * wave;
                ui.c.rect(x + w - 130.0 + i as f32 * 6.0, cy - hh / 2.0, 3.0, hh, 1.5, a(with_alpha(RED, 0.9)));
            }
            ui.hit(x, y, w, h, Action::VoiceToggle);
            ui.icon_button(x + w - 80.0, cy - 15.0, 30.0, Icon::Check, Style::Primary, Action::VoiceToggle);
            ui.icon_button(x + w - 44.0, cy - 15.0, 30.0, Icon::Close, Style::Quiet, Action::VoiceCancel);
        }
        Voice::Preparing(p) => {
            spinner(ui, Some(*p as f32 / 100.0), AMBER);
            two(ui, l(en, "Getting voice typing ready", "Menyiapkan ketik suara"), &format!("{} {p}%", l(en, "One-time download", "Unduhan sekali saja")), w - 62.0);
        }
        _ => {
            spinner(ui, None, MINT);
            two(ui, l(en, "Writing what you said", "Menulis ucapanmu"), l(en, "On this PC, takes a few seconds", "Di PC ini, butuh beberapa detik"), w - 62.0);
        }
    }
}

fn draw_media_compact(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
    let a = |col: Color| with_alpha(col, alpha);
    let art = 24.0;
    let ay = y + (h - art) / 2.0;
    let accent = m.media.accent();
    match &m.media.art {
        Some(p) => ui.c.picture(p, x + 10.0, ay, art, art, 7.5, alpha),
        None => {
            ui.c.rect(x + 10.0, ay, art, art, 7.5, a(with_alpha(accent, 0.22)));
            icons::draw(ui.c, Icon::Music, x + 10.0 + art / 2.0, ay + art / 2.0, 12.0, a(accent));
        }
    }
    let tx = x + 44.0;
    let tw = w - 44.0 - 44.0;
    let lyric = m.sung_line();
    if let Some(i) = lyric {
        let line = m.lyrics.lines.get(i).map_or("", |l| l.text.as_str());
        let shown = if crate::lyrics::is_instrumental(line) { "♪".to_string() } else { line.to_string() };
        let t = m.lyric_anim.value.clamp(0.0, 1.0);
        let slide = (1.0 - t) * 8.0;
        let tr = if m.cfg.translate { m.lyrics.translated.get(i).filter(|s| !s.is_empty()) } else { None };
        let clip = ui.c.clip_rect(tx, y + 3.0, tw, h - 6.0);
        let main_cy = if tr.is_some() { y + h / 2.0 - 7.0 } else { y + h / 2.0 };
        ui.c.text_ex(&shown, tx, main_cy + slide, tw, 13.5, Weight::Semibold, -0.005, a(with_alpha(TEXT, t)), Align::Center, Some(clip));
        if let Some(tr) = tr {
            ui.c.text_ex(tr, tx, main_cy + 15.0 + slide, tw, 11.0, Weight::Medium, 0.0, a(with_alpha(mix(accent, WHITE, 0.45), 0.85 * t)), Align::Center, Some(clip));
        }
    } else {
        let title = if m.media.title.is_empty() { m.media.app.clone() } else { m.media.title.clone() };
        let tw1 = ui.c.measure(&title, 13.0, Weight::Semibold).min(tw);
        ui.c.text(&title, tx, y + h / 2.0, tw, 13.0, Weight::Semibold, a(TEXT), Align::Left);
        if !m.media.artist.is_empty() && tw1 + 30.0 < tw {
            ui.c.text(&format!("· {}", m.media.artist), tx + tw1 + 6.0, y + h / 2.0, tw - tw1 - 6.0, 12.0, Weight::Medium, a(TEXT_2), Align::Left);
        }
    }
    wisp_dots(ui.c, x + w - 24.0, y + h / 2.0, m.eq_phase, m.media.playing, a(accent), 1.0);
}

fn draw_hud(ui: &mut Ui, m: &Island, hud: &Hud, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
    let en = m.en();
    let a = |col: Color| with_alpha(col, alpha);
    let cy = y + h / 2.0;
    // The battery is not a level the person sets: it gets words and its own
    // symbol, so nobody takes it for the brightness.
    if let Hud::Battery { pct, charging } = hud {
        let col = if *pct <= 20 && !charging { RED } else { (110, 226, 140, 255) };
        let (bx, by, bw, bh) = (x + 16.0, cy - 7.0, 26.0, 14.0);
        ui.c.stroke_rect(bx, by, bw, bh, 4.5, 1.4, a((255, 255, 255, 120)));
        ui.c.rect(bx + bw + 1.6, cy - 2.6, 2.2, 5.2, 1.1, a((255, 255, 255, 120)));
        ui.c.rect(bx + 2.6, by + 2.6, ((bw - 5.2) * (*pct).min(100) as f32 / 100.0).max(3.0), bh - 5.2, 2.4, a(col));
        if *charging {
            icons::draw(ui.c, Icon::Bolt, bx + bw / 2.0, cy, 11.0, a((8, 20, 12, 255)));
        }
        let word = if *charging { l(en, "Charger connected", "Charger tersambung") } else { l(en, "On battery", "Memakai baterai") };
        ui.c.text(word, x + 56.0, cy, w - 116.0, 13.0, Weight::Semibold, a(TEXT), Align::Left);
        ui.c.text(&format!("{pct}%"), x + w - 62.0, cy, 48.0, 13.0, Weight::Bold, a(col), Align::Right);
        return;
    }
    let (icon, col, frac, label): (Icon, Color, Option<f32>, String) = match hud {
        Hud::Volume { pct, muted } => (
            if *muted || *pct == 0 { Icon::VolumeOff } else { Icon::Volume },
            if *muted { TEXT_3 } else { WHITE },
            Some(if *muted { 0.0 } else { *pct as f32 / 100.0 }),
            if *muted { l(en, "Muted", "Bisu").into() } else { format!("{pct}") },
        ),
        Hud::Brightness { pct } => (Icon::Sun, AMBER, Some(*pct as f32 / 100.0), format!("{pct}")),
        Hud::Battery { .. } => return,
        Hud::Mic { muted } => (
            if *muted { Icon::MicOff } else { Icon::Mic },
            if *muted { RED } else { MINT },
            None,
            if *muted { l(en, "Microphone off", "Mikrofon mati").into() } else { l(en, "Microphone on", "Mikrofon nyala").into() },
        ),
        Hud::Device { name, kind, battery } => (
            match kind {
                DeviceKind::Headphones => Icon::Headphones,
                DeviceKind::Bluetooth => Icon::Bluetooth,
                DeviceKind::Display => Icon::Screen,
                DeviceKind::Speaker => Icon::Speaker,
            },
            BLUE,
            None,
            match battery {
                Some(b) => format!("{name} · {b}%"),
                None => name.clone(),
            },
        ),
    };
    ui.c.circle(x + 21.0, cy, 11.0, a(with_alpha(col, 0.16)));
    icons::draw(ui.c, icon, x + 21.0, cy, 13.0, a(col));
    match frac {
        Some(f) => {
            let bx = x + 42.0;
            let bw = w - 42.0 - 58.0;
            ui.bar(bx, cy - 3.0, bw, 6.0, f, a(col), None);
            ui.c.text(&label, x + w - 52.0, cy, 38.0, 13.0, Weight::Bold, a(TEXT), Align::Right);
        }
        None => {
            ui.c.text(&label, x + 42.0, cy, w - 58.0, 13.0, Weight::Semibold, a(TEXT), Align::Left);
        }
    }
}

fn draw_tour(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, _h: f32, alpha: f32) {
    let en = m.en();
    let a = |col: Color| with_alpha(col, alpha);
    let step = m.tour.unwrap_or(0) as usize;
    let pages: [(&str, &str, Icon); 4] = [
        (l(en, "Hi, I'm Wisp", "Hai, aku Wisp"), l(en, "I live at the top of your screen and stay out of the way until something happens.", "Aku tinggal di atas layar dan diam saja sampai ada yang perlu kamu lihat."), Icon::Sparkle),
        (l(en, "Click to open", "Klik untuk membuka"), l(en, "Music, notifications, phone transfer, focus timer, agent quota and quick controls are one click away.", "Musik, notifikasi, transfer HP, timer fokus, kuota agent, dan kontrol cepat tinggal sekali klik."), Icon::Expand),
        (l(en, "Agent Pulse", "Agent Pulse"), l(en, "Claude Code and Codex show up by themselves: quota left, who is working, and who is done.", "Claude Code dan Codex tampil sendiri: sisa kuota, siapa yang bekerja, dan siapa yang selesai."), Icon::Pulse),
        (l(en, "Voice typing", "Ketik suara"), l(en, "Talk instead of typing, in any app. Try it once in Settings > Voice typing.", "Bicara, tidak perlu mengetik, di aplikasi apa saja. Coba dulu di Pengaturan > Ketik suara."), Icon::Mic),
    ];
    let (title, body, icon) = pages[step.min(3)];
    ui.c.rect(x + 22.0, y + 24.0, 46.0, 46.0, 16.0, a(with_alpha(MINT, 0.16)));
    if step == 0 {
        icons::mark(ui.c, x + 45.0, y + 47.0, 24.0, a(MINT));
    } else {
        icons::draw(ui.c, icon, x + 45.0, y + 47.0, 22.0, a(MINT));
    }
    ui.c.text(title, x + 84.0, y + 36.0, w - 106.0, 17.0, Weight::Bold, a(TEXT), Align::Left);
    wrap(ui.c, body, x + 84.0, y + 60.0, w - 106.0, 12.5, 17.0, 2, a(TEXT_2));
    for i in 0..4 {
        let on = i == step;
        ui.c.rect(x + 22.0 + i as f32 * 14.0, y + 136.0, if on { 18.0 } else { 6.0 }, 6.0, 3.0, a(if on { MINT } else { (255, 255, 255, 50) }));
    }
    ui.button(x + w - 210.0, y + 122.0, 84.0, 32.0, l(en, "Skip", "Lewati"), Style::Ghost, Action::TourSkip);
    let next = if step >= 3 { l(en, "Start", "Mulai") } else { l(en, "Next", "Lanjut") };
    ui.button(x + w - 118.0, y + 122.0, 96.0, 32.0, next, Style::Accent, Action::TourNext);
}

/// Word-wraps a paragraph into at most `max_lines` lines.
#[allow(clippy::too_many_arguments)]
pub fn wrap(c: &mut Canvas, text: &str, x: f32, top_cy: f32, w: f32, size: f32, line_h: f32, max_lines: usize, col: Color) -> usize {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let candidate = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if c.measure(&candidate, size, Weight::Medium) > w && !cur.is_empty() {
            lines.push(std::mem::take(&mut cur));
            cur = word.to_string();
        } else {
            cur = candidate;
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    let n = lines.len().min(max_lines);
    for (i, line) in lines.iter().take(max_lines).enumerate() {
        let s = if i + 1 == max_lines && lines.len() > max_lines { format!("{line}…") } else { line.clone() };
        c.text(&s, x, top_cy + i as f32 * line_h, w, size, Weight::Medium, col, Align::Left);
    }
    n
}

pub fn mmss(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// Name and state of a running download.
pub fn download_text(d: &super::model::Download, en: bool) -> (String, String) {
    let name = if d.name.is_empty() { l(en, "Downloading a file", "Mengunduh file").to_string() } else { d.name.clone() };
    let state = if d.paused {
        format!("{} · {}", format_size(d.bytes), l(en, "waiting for data", "menunggu data"))
    } else if d.speed < 1000.0 {
        format_size(d.bytes)
    } else {
        format!("{} · {}", format_size(d.bytes), format_speed(d.speed))
    };
    (name, state)
}

pub fn format_speed(bps: f64) -> String {
    if bps >= 1_000_000.0 {
        format!("{:.1} MB/s", bps / 1_000_000.0)
    } else if bps >= 1000.0 {
        format!("{:.0} KB/s", bps / 1000.0)
    } else {
        "…".into()
    }
}

pub fn format_size(b: u64) -> String {
    match b {
        0..=999 => format!("{b} B"),
        1000..=999_999 => format!("{:.0} KB", b as f64 / 1e3),
        1_000_000..=999_999_999 => format!("{:.1} MB", b as f64 / 1e6),
        _ => format!("{:.2} GB", b as f64 / 1e9),
    }
}
