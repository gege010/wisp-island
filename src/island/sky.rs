//! The idle island: a small window to the sky over your city. The sun or the
//! moon stands where it really is, the light follows the hour, and clouds or
//! rain show when the weather is known. Everything is still between minutes,
//! so resting costs no work.

use std::f32::consts::PI;

use crate::day::{Sun, hhmm, weather_word};
use crate::gfx::{Color, mix, with_alpha};
use crate::icons::{self, Icon};
use crate::island::model::{DayView, Island, l};
use crate::island::widgets::Ui;
use crate::text::{Align, Weight};
use crate::theme::*;

const NIGHT: Color = (66, 72, 158, 255);
const DAY: Color = (62, 138, 232, 255);
const LOW_SUN: Color = (244, 124, 78, 255);
const GREY: Color = (112, 124, 142, 255);
const SUN: Color = (255, 214, 122, 255);
const MOON: Color = (232, 230, 255, 255);

/// The light of one moment.
struct Light {
    sky: Color,
    /// The sun is up; otherwise the moon shows.
    day: bool,
    /// How far the sun or the moon is on its way, 0 to 1.
    way: f32,
}

fn light(d: &DayView) -> Light {
    let now = d.now_min as f32;
    let (day, way, edge) = match d.sun {
        Sun::AlwaysUp => (true, now / 1440.0, 999.0),
        Sun::AlwaysDown => (false, now / 1440.0, 999.0),
        Sun::Day { rise, set } => {
            let (r, s) = (rise as f32, set as f32);
            let edge = (now - r).abs().min((now - s).abs());
            if now >= r && now < s {
                (true, (now - r) / (s - r).max(1.0), edge)
            } else {
                let night = (1440.0 - (s - r)).max(1.0);
                (false, (now - s).rem_euclid(1440.0) / night, edge)
            }
        }
    };
    // An hour around sunrise and sunset the light turns warm.
    let warm = (1.0 - edge / if day { 80.0 } else { 40.0 }).clamp(0.0, 1.0);
    let mut sky = mix(if day { DAY } else { NIGHT }, LOW_SUN, warm.sqrt() * 0.92);
    if d.weather.as_ref().is_some_and(|w| w.code >= 3) {
        sky = mix(sky, GREY, if day { 0.55 } else { 0.35 });
    }
    Light { sky, day, way: way.clamp(0.0, 1.0) }
}

/// Draws the sky in the left part of a body and lets it sink into the ink.
/// `span` is the width the sun crosses, `u` the size of things in it.
#[allow(clippy::too_many_arguments)]
fn window(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, h: f32, r: f32, span: f32, u: f32, alpha: f32) {
    let a = |c: Color| with_alpha(c, alpha);
    let li = light(&m.day);
    // A hair inside the edge, so the island keeps its rim.
    let (bx, by, bw, bh, br) = (x + 1.0, y + 1.0, w - 2.0, h - 2.0, (r - 1.0).min((h - 2.0) / 2.0));
    let reach = x + span * 2.3;
    ui.c.fade_rect(bx, by, bw, bh, br, x, reach, &[
        (0.0, a(with_alpha(li.sky, 0.95))),
        (0.42, a(with_alpha(li.sky, 0.55))),
        (0.74, a(with_alpha(li.sky, 0.15))),
        (1.0, a(with_alpha(li.sky, 0.0))),
    ]);
    let arc = |t: f32| (x + 0.3 * h + (span - 0.3 * h) * t, y + h * 0.70 - h * 0.40 * (PI * t).sin());
    let (sx, sy) = arc(li.way);
    let code = m.day.weather.as_ref().filter(|_| m.cfg.weather).map_or(0, |w| w.code);
    // Rain hides the sun and the moon behind its cloud.
    if code < 51 && li.day {
        ui.c.glow_rect(bx, by, bw, bh, br, sx, sy, 26.0 * u, a(with_alpha(SUN, 0.62)));
        ui.c.circle(sx, sy, 5.0 * u, a(SUN));
    } else if code < 51 {
        if code < 3 {
            // Stars keep clear of the moon.
            for (fx, fy, s) in [(0.10, 0.44, 0.8), (0.34, 0.20, 0.6), (0.62, 0.62, 0.7), (0.80, 0.24, 0.9), (1.12, 0.46, 0.6), (1.34, 0.22, 0.5), (0.44, 0.80, 0.5)] {
                let (px, py) = (x + 0.22 * h + span * fx, y + h * fy);
                if (px - sx).hypot(py - sy) > 8.0 * u {
                    ui.c.circle(px, py, s * u.sqrt(), a((255, 255, 255, 190)));
                }
            }
        }
        ui.c.glow_rect(bx, by, bw, bh, br, sx, sy, 20.0 * u, a(with_alpha(MOON, 0.26)));
        icons::draw(ui.c, Icon::Moon, sx, sy, 13.0 * u, a(MOON));
    }
    if code >= 2 {
        // The cloud drifts in from the side the sun is not on.
        let cx = x + 0.3 * h + (span - 0.3 * h) * if code >= 51 { 0.5 } else if li.way < 0.5 { 0.78 } else { 0.24 };
        let cy = y + h * if code >= 51 { 0.42 } else { 0.62 };
        let col = a(mix((246, 248, 252, 235), GREY, if code >= 51 { 0.2 } else if li.day { 0.0 } else { 0.35 }));
        cloud(ui, cx, cy, u, col);
        if code >= 51 {
            let snow = matches!(code, 71..=77 | 85 | 86);
            for i in 0..3 {
                let dx = cx + (i as f32 - 1.0) * 4.6 * u;
                let dy = cy + 6.6 * u + (i % 2) as f32 * 1.6 * u;
                if snow {
                    ui.c.circle(dx, dy + 1.0 * u, 1.0 * u, a(WHITE));
                } else {
                    ui.c.line(&[(dx + 0.8 * u, dy), (dx - 0.6 * u, dy + 3.6 * u)], 1.2 * u, a((168, 206, 255, 255)));
                }
            }
        }
    }
}

fn cloud(ui: &mut Ui, cx: f32, cy: f32, u: f32, col: Color) {
    ui.c.path_fill(|pb| {
        // One outline, so a see-through cloud shows no seams.
        let p = |x: f32, y: f32| (cx + x * u, cy + y * u);
        let q = [p(-6.0, 4.0), p(-9.6, 4.0), p(-9.6, -0.6), p(-5.8, -0.6), p(-5.2, -5.6), p(1.4, -6.2), p(2.8, -1.8), p(8.6, -2.6), p(9.2, 4.0), p(5.4, 4.0)];
        pb.move_to(q[0].0, q[0].1);
        pb.cubic_to(q[1].0, q[1].1, q[2].0, q[2].1, q[3].0, q[3].1);
        pb.cubic_to(q[4].0, q[4].1, q[5].0, q[5].1, q[6].0, q[6].1);
        pb.cubic_to(q[7].0, q[7].1, q[8].0, q[8].1, q[9].0, q[9].1);
        pb.close();
    }, col);
}

/// The resting island: sky, date and time.
pub fn idle(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
    let a = |c: Color| with_alpha(c, alpha);
    let cy = y + h / 2.0;
    window(ui, m, x, y, w, h, m.shape.r.value, 44.0, 1.0, alpha);
    let mut right = x + w - 15.0;
    if m.unread > 0 {
        let n = if m.unread > 9 { "9+".to_string() } else { m.unread.to_string() };
        ui.c.circle(right - 7.0, cy, 9.0, a(MINT));
        ui.c.text(&n, right - 16.0, cy, 18.0, 11.0, Weight::Bold, a((8, 40, 30, 255)), Align::Center);
        right -= 24.0;
    }
    let tw = ui.c.measure(&m.clock, 15.5, Weight::Bold);
    ui.c.text_ex(&m.clock, right - tw - 4.0, cy, tw + 4.0, 15.5, Weight::Bold, 0.0, a(TEXT), Align::Right, None);
    right -= tw + 9.0;
    if m.cfg.clock_date && !m.date.is_empty() {
        let dw = ui.c.measure(&m.date, 12.5, Weight::Medium);
        ui.c.text(&m.date, right - dw - 4.0, cy, dw + 4.0, 12.5, Weight::Medium, a(TEXT_2), Align::Right);
        right -= dw + 12.0;
    }
    if m.cfg.sys_pill {
        for (name, v) in [("RAM", m.stats.ram_pct), ("CPU", m.stats.cpu)] {
            // Numbers stay quiet until one asks for attention.
            let col = if v >= 90.0 { AMBER } else { TEXT };
            ui.c.text(&format!("{v:.0}%"), right - 32.0, cy, 32.0, 12.5, Weight::Semibold, a(col), Align::Right);
            ui.c.text(name, right - 56.0, cy, 24.0, 10.0, Weight::Bold, a(TEXT_3), Align::Left);
            right -= 60.0;
        }
    }
    if m.cfg.privacy_dots {
        for (on, col) in [(m.privacy.0, AMBER), (m.privacy.1, (88, 214, 120, 255))] {
            if on {
                ui.c.circle(right - 2.0, cy, 3.2, a(col));
                right -= 10.0;
            }
        }
    }
}

/// What comes next: a message, a to-do with a time, or the sun.
fn next(m: &Island) -> String {
    let en = m.en();
    if m.unread > 0 {
        return if m.unread == 1 { l(en, "1 new message", "1 pesan baru").into() } else { format!("{} {}", m.unread, l(en, "new messages", "pesan baru")) };
    }
    let d = &m.day;
    if let Some(t) = d.todos.iter().filter(|t| !t.done && t.at.is_some_and(|at| at >= d.now_min)).min_by_key(|t| t.at) {
        return format!("{} {}", hhmm(t.at.unwrap_or(0)), t.title);
    }
    match d.sun {
        Sun::Day { rise, set } if d.now_min >= rise && d.now_min < set => format!("{} {}", l(en, "Sunset", "Terbenam"), hhmm(set)),
        Sun::Day { rise, .. } => format!("{} {}", l(en, "Sunrise", "Terbit"), hhmm(rise)),
        _ => d.city.clone(),
    }
}

/// The idle island with the mouse resting on it.
pub fn glance(ui: &mut Ui, m: &Island, x: f32, y: f32, w: f32, h: f32, alpha: f32) {
    let en = m.en();
    let a = |c: Color| with_alpha(c, alpha);
    let cy = y + h / 2.0;
    window(ui, m, x, y, w, h, m.shape.r.value, 92.0, 1.55, alpha);
    let tx = x + 116.0;
    ui.c.text_ex(&m.clock, tx, cy - 9.0, 90.0, 25.0, Weight::Bold, -0.01, a(TEXT), Align::Left, None);
    ui.c.text(if m.date_long.is_empty() { &m.date } else { &m.date_long }, tx, cy + 15.0, 140.0, 12.0, Weight::Medium, a(TEXT_2), Align::Left);
    let (rx, rw) = (x + w - 146.0, 128.0);
    let sky = match m.day.weather.as_ref().filter(|_| m.cfg.weather) {
        Some(wx) => format!("{:.0}°  {}", wx.temp, weather_word(wx.code, en)),
        None => m.day.city.clone(),
    };
    ui.c.text(&sky, rx + 14.0, cy - 9.0, rw - 14.0, 13.0, Weight::Semibold, a(TEXT), Align::Right);
    ui.c.text(&next(m), rx + 18.0, cy + 15.0, rw - 18.0, 12.0, Weight::Medium, a(if m.unread > 0 { MINT } else { TEXT_2 }), Align::Right);
}
