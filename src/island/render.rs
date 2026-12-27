//! Drawing the island: the ink body, the breath line, and the compact states.
//! Expanded panels live in `panels.rs`.

use tiny_skia::{PathBuilder, Pixmap};

use crate::config::Shape;
use crate::gfx::{Canvas, Color, mix, with_alpha};
use crate::icons::{self, Icon};
use crate::island::model::*;
use crate::island::panels;
use crate::island::widgets::{Style, Ui};
use crate::text::{Align, Text, Weight};
use crate::theme::*;

pub struct Frame {
    pub pm: Pixmap,
    /// Hit areas in logical units relative to the frame.
    pub hits: Vec<(Hit, Action)>,
    /// Island body in logical units relative to the frame.
    pub body: Hit,
    #[allow(dead_code)]
    pub scale: f32,
}

/// Continuous-curvature rectangle ("squircle") used for the island body.
pub fn squircle(pb: &mut PathBuilder, x: f32, y: f32, w: f32, h: f32, r: f32, square_top: bool) {
    let r = r.min(w / 2.0).min(h / 2.0);
    // Smoothed corner: the curve starts 1.28r from the corner instead of r.
    let e = (r * 1.28).min(w / 2.0).min(h / 2.0);
    let k1 = e * 0.36;
    let k2 = r * 0.18;
    if square_top {
        pb.move_to(x, y);
        pb.line_to(x + w, y);
    } else {
        pb.move_to(x + e, y);
        pb.line_to(x + w - e, y);
        pb.cubic_to(x + w - e + k1 + k2 * 2.0, y, x + w, y + e - k1 - k2 * 2.0, x + w, y + e);
    }
    pb.line_to(x + w, y + h - e);
    pb.cubic_to(x + w, y + h - e + k1 + k2 * 2.0, x + w - e + k1 + k2 * 2.0, y + h, x + w - e, y + h);
    pb.line_to(x + e, y + h);
    pb.cubic_to(x + e - k1 - k2 * 2.0, y + h, x, y + h - e + k1 + k2 * 2.0, x, y + h - e);
    if square_top {
        pb.line_to(x, y);
    } else {
        pb.line_to(x, y + e);
        pb.cubic_to(x, y + e - k1 - k2 * 2.0, x + e - k1 - k2 * 2.0, y, x + e, y);
    }
    pb.close();
}

/// Ink: near-black with a faint cool lift at the top.
const INK_TOP: Color = (26, 28, 33, 255);
const INK_BOTTOM: Color = (6, 7, 9, 255);

pub fn render(m: &Island, text: &mut Text, scale: f32) -> Frame {
    render_into(m, text, scale, (0.0, 0.0), None)
}

/// The frame size (logical) a given island size needs.
pub fn frame_size(m: &Island, w: f32, h: f32) -> (f32, f32) {
    let top = if m.cfg.shape == Shape::Notch { 0.0 } else { 8.0 };
    (w + SHADOW_PAD * 2.0, top + h + SHADOW_PAD + 6.0)
}

/// Draws into a frame at least `min` (logical) in size, with the island
/// centred, reusing `recycled`'s memory. A fixed frame during a morph spares
/// the window from being resized on every frame.
pub fn render_into(m: &Island, text: &mut Text, scale: f32, min: (f32, f32), recycled: Option<Pixmap>) -> Frame {
    let w = m.shape.w.value.max(20.0);
    let h = m.shape.h.value.max(8.0);
    let notch = m.cfg.shape == Shape::Notch;
    let top = if notch { 0.0 } else { 8.0 };
    let (fw0, fh0) = frame_size(m, w, h);
    let (fw, fh) = (fw0.max(min.0), fh0.max(min.1));
    let pw = ((fw * scale).ceil() as u32).max(1);
    let ph = ((fh * scale).ceil() as u32).max(1);
    let mut pm = match recycled {
        Some(old) => {
            let mut data = old.take();
            data.clear();
            data.resize((pw * ph * 4) as usize, 0);
            Pixmap::from_vec(data, tiny_skia::IntSize::from_wh(pw, ph).unwrap()).unwrap()
        }
        None => Pixmap::new(pw, ph).unwrap(),
    };
    let mut hits = Vec::new();
    let x = SHADOW_PAD + ((fw - fw0) / 2.0 * scale).round() / scale;
    let body = Hit { x, y: top, w, h };
    {
        let mut c = Canvas::new(&mut pm, scale, text);
        let r = m.shape.r.value;
        c.shadow(x, top, w, h, r.min(h / 2.0), 18.0, if m.expanded { 1.2 } else { 0.8 });
        draw_body(&mut c, x, top, w, h, r, notch);
        let alpha = m.shape.content.value.clamp(0.0, 1.0);
        let mut ui = Ui { c: &mut c, hits: &mut hits, hover: m.hover };
        if alpha > 0.02 {
            if m.expanded {
                panels::draw(&mut ui, m, x, top, w, h, alpha);
            } else {
                draw_compact(&mut ui, m, x, top, w, h, alpha);
            }
        }
        draw_breath(ui.c, m, x, top, w, h);
        if !m.expanded {
            ui.hit(x, top, w, h, Action::Expand);
            // Compact content hits must win over the generic expand hit.
            let expand = ui.hits.pop().unwrap();
            ui.hits.insert(0, expand);
        }
    }
    Frame { pm, hits, body, scale }
}

fn draw_body(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, r: f32, notch: bool) {
    let s = c.s;
    let mut pb = PathBuilder::new();
    squircle(&mut pb, x, y, w, h, r, notch);
    let Some(path) = pb.finish() else { return };
    // Opaque ink fill (fast), then a soft lift of light at the top made of a
    // few stacked translucent bands, instead of a full-height gradient shader.
    let mut paint = tiny_skia::Paint::default();
    paint.anti_alias = true;
    paint.set_color_rgba8(INK_BOTTOM.0 + 5, INK_BOTTOM.1 + 5, INK_BOTTOM.2 + 6, 255);
    let t = tiny_skia::Transform::from_scale(s, s);
    c.pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, t, None);
    // Light lifts the top of the ink: the top corner zone is filled flat with
    // the top colour (its own corners match the body), and the rows below it,
    // which are full width, get a gradient as a plain rectangle. Both are
    // opaque and cover a small part of the body, so this stays cheap.
    let lift = (h * 0.6).clamp(12.0, 130.0);
    let zone = (2.6 * r).min(lift);
    let mut pb = PathBuilder::new();
    squircle(&mut pb, x, y, w, zone.max(2.0 * r.min(h / 2.0)).min(h), r, notch);
    if let Some(top) = pb.finish() {
        let mut p = tiny_skia::Paint::default();
        p.anti_alias = true;
        p.set_color_rgba8(INK_TOP.0, INK_TOP.1, INK_TOP.2, 255);
        c.pm.fill_path(&top, &p, tiny_skia::FillRule::Winding, t, None);
    }
    let gy = y + (1.3 * r).min(h / 2.0);
    if lift > gy - y + 2.0 {
        let stops = vec![
            tiny_skia::GradientStop::new(0.0, tiny_skia::Color::from_rgba8(INK_TOP.0, INK_TOP.1, INK_TOP.2, 255)),
            tiny_skia::GradientStop::new(1.0, tiny_skia::Color::from_rgba8(INK_BOTTOM.0 + 5, INK_BOTTOM.1 + 5, INK_BOTTOM.2 + 6, 255)),
        ];
        if let (Some(sh), Some(rect)) = (
            tiny_skia::LinearGradient::new(tiny_skia::Point::from_xy(0.0, gy.max(y + zone * 0.5)), tiny_skia::Point::from_xy(0.0, y + lift), stops, tiny_skia::SpreadMode::Pad, tiny_skia::Transform::identity()),
            tiny_skia::Rect::from_xywh(x, gy, w, y + lift - gy),
        ) {
            let mut p = tiny_skia::Paint::default();
            p.shader = sh;
            c.pm.fill_rect(rect, &p, t, None);
        }
    }
    // Hairline rim: brighter at the top edge, like light catching glass.
    let mut rim = tiny_skia::Paint::default();
    rim.anti_alias = true;
    rim.set_color_rgba8(255, 255, 255, 16);
    let st = tiny_skia::Stroke { width: 1.0 / s.max(1.0), ..Default::default() };
    c.pm.stroke_path(&path, &rim, &st, t, None);
    if !notch && h > 20.0 {
        c.line(&[(x + r * 0.9, y + 0.8), (x + w - r * 0.9, y + 0.8)], 0.9, (255, 255, 255, 22));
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
        Compact::Download => (None, BLUE, true),
        Compact::Focus => {
            let f = m.focus.remaining(m.now) / m.focus.total.max(1.0);
            (Some(1.0 - f as f32), if m.focus.phase == Phase::Work { AMBER } else { MINT }, false)
        }
        Compact::Media if m.media.playing => (None, m.media.accent(), true),
        Compact::Voice => (None, RED, true),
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

fn clock_text(m: &Island) -> &str {
    &m.clock
}

fn draw_compact(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
    let en = m.en();
    let a = |col: Color| with_alpha(col, alpha);
    let cy = y + h / 2.0;
    match m.compact() {
        Compact::Idle => {
            icons::mark(ui.c, x + 22.0, cy, 15.0, a(MINT));
            let mut dx = x + 34.0;
            if m.cfg.privacy_dots {
                for (on, col) in [(m.privacy.1, (88, 214, 120, 255)), (m.privacy.0, AMBER)] {
                    if on {
                        ui.c.circle(dx + 2.0, cy, 3.0, a(col));
                        dx += 9.0;
                    }
                }
            }
            if m.cfg.sys_pill {
                let cpu = format!("{:.0}%", m.stats.cpu);
                let ram = format!("{:.0}%", m.stats.ram_pct);
                ui.c.text("CPU", dx + 6.0, cy, 30.0, 10.0, Weight::Bold, a(TEXT_3), Align::Left);
                ui.c.text(&cpu, dx + 32.0, cy, 34.0, 12.5, Weight::Semibold, a(MINT), Align::Left);
                ui.c.text("RAM", dx + 66.0, cy, 30.0, 10.0, Weight::Bold, a(TEXT_3), Align::Left);
                ui.c.text(&ram, dx + 93.0, cy, 34.0, 12.5, Weight::Semibold, a(BLUE), Align::Left);
                dx += 118.0;
            }
            if m.cfg.clock_date && !m.date.is_empty() {
                ui.c.text(&m.date, dx + 4.0, cy, w - (dx - x) - 70.0, 12.5, Weight::Medium, a(TEXT_2), Align::Right);
            }
            ui.c.text_ex(clock_text(m), x, cy, w - 16.0, 15.0, Weight::Heavy, -0.01, a(TEXT), Align::Right, None);
            if m.unread > 0 {
                ui.c.circle(x + w - 7.0, y + 7.0, 3.0, a(MINT));
            }
        }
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
            let d = &m.downloads[0];
            ui.c.circle(x + 22.0, cy, 10.0, a(with_alpha(BLUE, 0.18)));
            icons::draw(ui.c, Icon::Download, x + 22.0, cy, 11.0, a(BLUE));
            let more = if m.downloads.len() > 1 { format!(" +{}", m.downloads.len() - 1) } else { String::new() };
            ui.c.text(&format!("{}{more}", d.name), x + 40.0, cy, w - 130.0, 12.5, Weight::Semibold, a(TEXT), Align::Left);
            ui.c.text(&format_speed(d.speed), x + w - 100.0, cy, 84.0, 12.0, Weight::Semibold, a(BLUE), Align::Right);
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
            let i = m.cfg.pulse_watch.unwrap_or(0);
            let s = &m.pulse[i];
            let low = s.lowest(crate::pulse::now());
            let col = match low {
                Some(w) if w.left <= m.cfg.pulse_alert => AMBER,
                _ => MINT,
            };
            let frac = low.map(|w| w.left as f32 / 100.0).unwrap_or(0.0);
            ui.c.ring(x + 21.0, cy, 8.0, 2.2, a((255, 255, 255, 26)));
            ui.c.arc(x + 21.0, cy, 8.0, 0.0, std::f32::consts::TAU * frac, 2.4, a(col));
            let short = ["Codex", "Claude", "Custom"][i];
            ui.c.text(short, x + 38.0, cy, 70.0, 12.0, Weight::Semibold, a(TEXT_2), Align::Left);
            let label = match (m.cfg.pulse_masked, low) {
                (true, _) => "••".to_string(),
                (_, Some(w)) => format!("{} {}%", w.label, w.left),
                _ => "—".into(),
            };
            ui.c.text(&label, x, cy, w - 16.0, 14.0, Weight::Heavy, a(col), Align::Right);
        }
        Compact::Toast => {
            if let Some(t) = &m.toast {
                let (icon, col) = match t.kind {
                    ToastKind::Info => (Icon::Bell, BLUE),
                    ToastKind::File => (Icon::Phone, MINT),
                    ToastKind::Agent => (Icon::Sparkle, LILAC),
                    ToastKind::Warn => (Icon::Bolt, AMBER),
                    ToastKind::Done => (Icon::Check, MINT),
                };
                ui.c.rect(x + 16.0, cy - 21.0, 42.0, 42.0, 14.0, a(with_alpha(col, 0.18)));
                icons::draw(ui.c, icon, x + 37.0, cy, 18.0, a(col));
                ui.c.text(&t.title, x + 70.0, cy - 10.0, w - 92.0, 14.0, Weight::Bold, a(TEXT), Align::Left);
                ui.c.text(&t.body, x + 70.0, cy + 10.0, w - 92.0, 12.0, Weight::Medium, a(TEXT_2), Align::Left);
            }
        }
        Compact::Voice => {
            let (label, col) = match &m.voice {
                Voice::Listening { .. } => (l(en, "Listening… press again to type", "Mendengarkan… tekan lagi untuk mengetik"), RED),
                Voice::Transcribing => (l(en, "Writing what you said…", "Menulis ucapanmu…"), MINT),
                Voice::Preparing(_) => (l(en, "Preparing voice model…", "Menyiapkan model suara…"), AMBER),
                _ => ("", MINT),
            };
            let pulse = 0.6 + 0.4 * (m.eq_phase * 1.4).sin().abs();
            ui.c.circle(x + 22.0, cy, 9.0 * pulse, a(with_alpha(col, 0.25)));
            ui.c.circle(x + 22.0, cy, 4.5, a(col));
            let text = match &m.voice {
                Voice::Preparing(p) => format!("{label} {p}%"),
                _ => label.to_string(),
            };
            ui.c.text(&text, x + 40.0, cy, w - 90.0, 12.5, Weight::Semibold, a(TEXT), Align::Left);
            let level = if let Voice::Listening { level, .. } = m.voice { level } else { 0.0 };
            for i in 0..5 {
                let t = m.eq_phase * 2.0 + i as f32;
                let hh = 4.0 + (level * 14.0 + 3.0) * (0.5 + 0.5 * t.sin());
                ui.c.rect(x + w - 50.0 + i as f32 * 6.0, cy - hh / 2.0, 3.0, hh, 1.5, a(with_alpha(col, 0.9)));
            }
        }
        Compact::Tour => draw_tour(ui, m, x, y, w, h, alpha),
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
    let lyric = m.current_lyric();
    if let Some(i) = lyric {
        let line = &m.lyrics.lines[i].text;
        let shown = if crate::lyrics::is_instrumental(line) { "♪".to_string() } else { line.clone() };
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
    let (icon, col, frac, label): (Icon, Color, Option<f32>, String) = match hud {
        Hud::Volume { pct, muted } => (
            if *muted || *pct == 0 { Icon::VolumeOff } else { Icon::Volume },
            if *muted { TEXT_3 } else { WHITE },
            Some(if *muted { 0.0 } else { *pct as f32 / 100.0 }),
            if *muted { l(en, "Muted", "Bisu").into() } else { format!("{pct}") },
        ),
        Hud::Brightness { pct } => (Icon::Sun, AMBER, Some(*pct as f32 / 100.0), format!("{pct}")),
        Hud::Battery { pct, charging } => (
            if *charging { Icon::Bolt } else { Icon::Power },
            if *pct <= 20 && !charging { RED } else { (110, 226, 140, 255) },
            Some(*pct as f32 / 100.0),
            format!("{pct}%"),
        ),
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
        (l(en, "Agent Pulse", "Agent Pulse"), l(en, "Connect Claude Code or Codex to see how much quota is left before you hit a limit.", "Hubungkan Claude Code atau Codex untuk melihat sisa kuota sebelum habis."), Icon::Pulse),
        (l(en, "Voice typing", "Ketik suara"), l(en, "Press Alt+Shift+Space anywhere to dictate. Turn it on in Settings first.", "Tekan Alt+Shift+Space di mana saja untuk mendikte. Nyalakan dulu di Pengaturan."), Icon::Mic),
    ];
    let (title, body, icon) = pages[step.min(3)];
    ui.c.rect(x + 22.0, y + 24.0, 46.0, 46.0, 16.0, a(with_alpha(MINT, 0.16)));
    icons::draw(ui.c, icon, x + 45.0, y + 47.0, 22.0, a(MINT));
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
