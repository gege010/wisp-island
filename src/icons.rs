//! Line icons drawn as vector paths, so none are stored as images.
//! Every icon fits a box of `size` centred on (cx, cy).

use crate::gfx::{Canvas, Color};

/// Some icons are kept for panels that pick them at runtime or later.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Play,
    Pause,
    Next,
    Prev,
    Music,
    Bell,
    Transfer,
    Timer,
    Pulse,
    Sliders,
    Gear,
    Mic,
    MicOff,
    Volume,
    VolumeOff,
    Sun,
    Bolt,
    Download,
    Check,
    Close,
    Pin,
    Lock,
    Moon,
    Camera,
    Folder,
    Copy,
    Phone,
    Headphones,
    Speaker,
    Bluetooth,
    Plus,
    Minus,
    Refresh,
    Eye,
    EyeOff,
    Translate,
    Screen,
    Power,
    Note,
    Trash,
    Expand,
    Wifi,
    Sparkle,
    Lyrics,
    Calendar,
    Drop,
    Clip,
    Tray,
    Search,
    Place,
    Link,
    Image,
    Wind,
    Skip,
    Palette,
    Leaf,
    Shield,
    Left,
    Right,
    Claude,
    Codex,
    Gemini,
    Cursor,
}

pub fn draw(c: &mut Canvas, icon: Icon, cx: f32, cy: f32, size: f32, col: Color) {
    let u = size / 16.0; // design grid is 16 units
    let p = |x: f32, y: f32| (cx + (x - 8.0) * u, cy + (y - 8.0) * u);
    let w = 1.5 * u;
    match icon {
        Icon::Play => {
            let (a, b, d) = (p(4.5, 2.8), p(4.5, 13.2), p(13.2, 8.0));
            c.path_fill(|pb| {
                pb.move_to(a.0, a.1);
                pb.line_to(d.0, d.1);
                pb.line_to(b.0, b.1);
                pb.close();
            }, col);
        }
        Icon::Clip => {
            let (x, y) = p(3.0, 3.0);
            c.stroke_rect(x - w / 2.0, y - w / 2.0, 10.0 * u + w, 11.4 * u + w, 2.6 * u, w, col);
            let (x, y) = p(5.4, 1.2);
            c.rect(x, y, 5.2 * u, 3.4 * u, 1.3 * u, col);
            c.line(&[p(5.8, 8.0), p(10.2, 8.0)], w, col);
            c.line(&[p(5.8, 11.0), p(8.6, 11.0)], w, col);
        }
        Icon::Tray => {
            c.line(&[p(2.0, 9.0), p(2.0, 13.4), p(14.0, 13.4), p(14.0, 9.0)], w, col);
            c.line(&[p(8.0, 2.0), p(8.0, 9.6)], w, col);
            c.line(&[p(4.8, 6.6), p(8.0, 9.8), p(11.2, 6.6)], w, col);
        }
        Icon::Place => {
            c.path_stroke(|pb| {
                let (t, l, r, b) = (p(8.0, 1.8), p(3.4, 6.4), p(12.6, 6.4), p(8.0, 14.4));
                pb.move_to(b.0, b.1);
                pb.cubic_to(p(5.2, 0.0).0, p(0.0, 11.4).1, l.0, p(0.0, 9.0).1, l.0, l.1);
                pb.cubic_to(l.0, p(0.0, 3.8).1, p(5.4, 0.0).0, t.1, t.0, t.1);
                pb.cubic_to(p(10.6, 0.0).0, t.1, r.0, p(0.0, 3.8).1, r.0, r.1);
                pb.cubic_to(r.0, p(0.0, 9.0).1, p(10.8, 0.0).0, p(0.0, 11.4).1, b.0, b.1);
                pb.close();
            }, w, col);
            let m = p(8.0, 6.4);
            c.circle(m.0, m.1, 1.7 * u, col);
        }
        Icon::Search => {
            let m = p(7.0, 7.0);
            c.ring(m.0, m.1, 4.4 * u, w, col);
            c.line(&[p(10.4, 10.4), p(13.6, 13.6)], w, col);
        }
        Icon::Link => {
            c.line(&[p(6.2, 9.8), p(9.8, 6.2)], w, col);
            c.path_stroke(|pb| {
                let (a, b, d, e) = (p(7.2, 4.6), p(9.0, 2.8), p(13.2, 7.0), p(11.4, 8.8));
                pb.move_to(a.0, a.1);
                pb.line_to(b.0, b.1);
                let q = p(11.4, 0.6);
                let r = p(15.4, 4.6);
                pb.cubic_to(q.0, q.1, r.0, r.1, d.0, d.1);
                pb.line_to(e.0, e.1);
                let (a, b, d, e) = (p(8.8, 11.4), p(7.0, 13.2), p(2.8, 9.0), p(4.6, 7.2));
                pb.move_to(a.0, a.1);
                pb.line_to(b.0, b.1);
                let q = p(4.6, 15.4);
                let r = p(0.6, 11.4);
                pb.cubic_to(q.0, q.1, r.0, r.1, d.0, d.1);
                pb.line_to(e.0, e.1);
            }, w, col);
        }
        Icon::Image => {
            let (x, y) = p(2.0, 3.0);
            c.stroke_rect(x - w / 2.0, y - w / 2.0, 12.0 * u + w, 10.0 * u + w, 2.4 * u, w, col);
            let m = p(5.6, 6.4);
            c.circle(m.0, m.1, 1.2 * u, col);
            c.line(&[p(3.0, 11.6), p(6.4, 8.8), p(8.4, 10.4), p(11.0, 7.4), p(13.4, 10.0)], w, col);
        }
        Icon::Wind => {
            for (y, x1, turn) in [(5.4, 9.0, -1.0), (8.4, 12.0, -1.0), (11.0, 7.4, 1.0)] {
                let (a, b, d, e) = (p(2.0, y), p(x1, y), p(x1 + 2.6, y + 1.2 * turn), p(x1 - 0.6, y + 2.8 * turn));
                c.path_stroke(|pb| {
                    pb.move_to(a.0, a.1);
                    pb.line_to(b.0, b.1);
                    pb.cubic_to(d.0, b.1, d.0, e.1, e.0, e.1);
                }, w, col);
            }
        }
        Icon::Skip => {
            c.line(&[p(4.0, 3.6), p(9.6, 8.0), p(4.0, 12.4)], w, col);
            c.line(&[p(12.2, 3.6), p(12.2, 12.4)], w, col);
        }
        Icon::Palette => {
            let m = p(8.0, 8.0);
            c.ring(m.0, m.1, 5.8 * u, w, col);
            for (x, y) in [(5.6, 7.0), (8.0, 5.2), (10.4, 7.0)] {
                let q = p(x, y);
                c.circle(q.0, q.1, 1.0 * u, col);
            }
        }
        Icon::Leaf => {
            c.path_stroke(|pb| {
                let (t, e) = (p(13.4, 2.6), p(3.4, 11.4));
                let (a, b, d, f) = (p(5.0, 2.4), p(1.4, 6.6), p(5.4, 14.6), p(13.6, 13.4));
                pb.move_to(t.0, t.1);
                pb.cubic_to(a.0, a.1, b.0, b.1, e.0, e.1);
                pb.cubic_to(d.0, d.1, f.0, f.1, t.0, t.1);
                pb.close();
            }, w, col);
            c.line(&[p(2.4, 13.8), p(4.6, 11.0), p(9.4, 7.0)], w, col);
        }
        Icon::Shield => {
            c.path_stroke(|pb| {
                let (t, r, b, l) = (p(8.0, 1.8), p(13.2, 3.8), p(8.0, 14.4), p(2.8, 3.8));
                let (r2, l2) = (p(13.2, 10.6), p(2.8, 10.6));
                pb.move_to(t.0, t.1);
                pb.line_to(r.0, r.1);
                pb.cubic_to(r.0, r2.1, r2.0 - 1.4 * u, r2.1 + 1.6 * u, b.0, b.1);
                pb.cubic_to(l2.0 + 1.4 * u, l2.1 + 1.6 * u, l.0, l2.1, l.0, l.1);
                pb.close();
            }, w, col);
        }
        Icon::Left => c.line(&[p(10.0, 3.4), p(5.4, 8.0), p(10.0, 12.6)], w * 1.15, col),
        Icon::Right => c.line(&[p(6.0, 3.4), p(10.6, 8.0), p(6.0, 12.6)], w * 1.15, col),
        Icon::Pause => {
            let (x1, y1) = p(4.0, 2.8);
            c.rect(x1, y1, 2.8 * u, 10.4 * u, 1.0 * u, col);
            let (x2, _) = p(9.2, 2.8);
            c.rect(x2, y1, 2.8 * u, 10.4 * u, 1.0 * u, col);
        }
        Icon::Next | Icon::Prev => {
            let flip = if icon == Icon::Prev { -1.0 } else { 1.0 };
            let q = |x: f32, y: f32| p(8.0 + (x - 8.0) * flip, y);
            for off in [0.0, 5.5] {
                let (a, b, d) = (q(1.5 + off, 3.5), q(1.5 + off, 12.5), q(7.5 + off, 8.0));
                c.path_fill(|pb| {
                    pb.move_to(a.0, a.1);
                    pb.line_to(d.0, d.1);
                    pb.line_to(b.0, b.1);
                    pb.close();
                }, col);
            }
        }
        Icon::Music => {
            c.line(&[p(6.0, 12.0), p(6.0, 3.0), p(13.0, 1.8), p(13.0, 10.5)], w, col);
            let (a, b) = (p(4.4, 12.3), p(11.4, 10.8));
            c.circle(a.0, a.1, 2.0 * u, col);
            c.circle(b.0, b.1, 2.0 * u, col);
        }
        Icon::Bell => {
            c.path_stroke(|pb| {
                let (a, b, d, e) = (p(3.0, 11.5), p(4.5, 6.5), p(11.5, 6.5), p(13.0, 11.5));
                let top = p(8.0, 2.2);
                pb.move_to(a.0, a.1);
                pb.line_to(b.0, b.1);
                pb.quad_to(b.0, top.1, top.0, top.1);
                pb.quad_to(d.0, top.1, d.0, d.1);
                pb.line_to(e.0, e.1);
                pb.close();
            }, w, col);
            c.line(&[p(6.6, 13.8), p(9.4, 13.8)], w, col);
        }
        Icon::Transfer => {
            c.line(&[p(2.5, 5.0), p(13.0, 5.0)], w, col);
            c.line(&[p(10.5, 2.5), p(13.2, 5.0), p(10.5, 7.5)], w, col);
            c.line(&[p(13.5, 11.0), p(3.0, 11.0)], w, col);
            c.line(&[p(5.5, 8.5), p(2.8, 11.0), p(5.5, 13.5)], w, col);
        }
        Icon::Timer => {
            let m = p(8.0, 9.0);
            c.ring(m.0, m.1, 5.6 * u, w, col);
            c.line(&[p(8.0, 9.0), p(8.0, 6.0)], w, col);
            c.line(&[p(6.5, 1.8), p(9.5, 1.8)], w, col);
        }
        Icon::Pulse => {
            for (i, h) in [3.0f32, 7.0, 11.0, 6.0, 9.0, 4.0].iter().enumerate() {
                let x = 2.6 + i as f32 * 2.15;
                c.line(&[p(x, 8.0 - h / 2.0), p(x, 8.0 + h / 2.0)], w, col);
            }
        }
        Icon::Sliders => {
            for (y, k) in [(4.5, 10.5), (11.5, 5.5)] {
                c.line(&[p(2.0, y), p(14.0, y)], w, col);
                let m = p(k, y);
                c.circle(m.0, m.1, 2.1 * u, col);
            }
        }
        Icon::Gear => {
            let m = p(8.0, 8.0);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::PI / 4.0;
                let (s, co) = a.sin_cos();
                c.line(&[(m.0 + s * 4.2 * u, m.1 - co * 4.2 * u), (m.0 + s * 6.4 * u, m.1 - co * 6.4 * u)], 2.0 * u, col);
            }
            c.ring(m.0, m.1, 4.0 * u, w, col);
            c.ring(m.0, m.1, 1.6 * u, w, col);
        }
        Icon::Mic | Icon::MicOff => {
            let (x, y) = p(5.6, 1.8);
            c.stroke_rect(x, y, 4.8 * u, 8.4 * u, 2.4 * u, w, col);
            c.path_stroke(|pb| {
                let (a, b) = (p(3.2, 7.5), p(12.8, 7.5));
                let bot = p(8.0, 12.2);
                pb.move_to(a.0, a.1);
                pb.quad_to(a.0, bot.1, bot.0, bot.1);
                pb.quad_to(b.0, bot.1, b.0, b.1);
            }, w, col);
            c.line(&[p(8.0, 12.2), p(8.0, 14.4)], w, col);
            if icon == Icon::MicOff {
                c.line(&[p(2.0, 2.0), p(14.0, 14.0)], w, col);
            }
        }
        Icon::Volume | Icon::VolumeOff | Icon::Speaker => {
            c.polygon(&[p(2.0, 6.0), p(5.0, 6.0), p(9.0, 2.5), p(9.0, 13.5), p(5.0, 10.0), p(2.0, 10.0)], col);
            if icon == Icon::VolumeOff {
                c.line(&[p(11.0, 6.0), p(15.0, 10.0)], w, col);
                c.line(&[p(15.0, 6.0), p(11.0, 10.0)], w, col);
            } else {
                let m = p(8.5, 8.0);
                c.arc(m.0, m.1, 3.4 * u, 0.6, 1.9, w, col);
                c.arc(m.0, m.1, 6.0 * u, 0.7, 1.7, w, col);
            }
        }
        Icon::Sun => {
            let m = p(8.0, 8.0);
            c.circle(m.0, m.1, 3.0 * u, col);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::PI / 4.0;
                let (s, co) = a.sin_cos();
                c.line(&[(m.0 + s * 5.0 * u, m.1 - co * 5.0 * u), (m.0 + s * 6.6 * u, m.1 - co * 6.6 * u)], w, col);
            }
        }
        Icon::Bolt => c.polygon(&[p(9.5, 1.5), p(3.5, 9.0), p(7.5, 9.0), p(6.5, 14.5), p(12.5, 7.0), p(8.5, 7.0)], col),
        Icon::Download => {
            c.line(&[p(8.0, 2.0), p(8.0, 10.5)], w, col);
            c.line(&[p(4.5, 7.2), p(8.0, 10.7), p(11.5, 7.2)], w, col);
            c.line(&[p(3.0, 13.8), p(13.0, 13.8)], w, col);
        }
        Icon::Calendar => {
            let (x, y) = p(2.0, 3.0);
            c.stroke_rect(x, y, 12.0 * u, 11.2 * u, 3.0 * u, w, col);
            c.line(&[p(2.4, 6.9), p(13.6, 6.9)], w, col);
            c.line(&[p(5.4, 1.7), p(5.4, 4.0)], w, col);
            c.line(&[p(10.6, 1.7), p(10.6, 4.0)], w, col);
            let (dx, dy) = p(10.4, 10.6);
            c.circle(dx, dy, 1.25 * u, col);
        }
        Icon::Drop => {
            c.path_stroke(|pb| {
                let (t, l, r, b) = (p(8.0, 2.0), p(3.8, 9.8), p(12.2, 9.8), p(8.0, 14.0));
                pb.move_to(t.0, t.1);
                pb.cubic_to(t.0, t.1, l.0, p(0.0, 6.5).1, l.0, l.1);
                pb.cubic_to(l.0, p(0.0, 12.3).1, p(5.7, 0.0).0, b.1, b.0, b.1);
                pb.cubic_to(p(10.3, 0.0).0, b.1, r.0, p(0.0, 12.3).1, r.0, r.1);
                pb.cubic_to(r.0, p(0.0, 6.5).1, t.0, t.1, t.0, t.1);
                pb.close();
            }, w, col);
        }
        Icon::Check => c.line(&[p(3.0, 8.5), p(6.5, 12.0), p(13.0, 4.5)], 1.9 * u, col),
        Icon::Close => {
            c.line(&[p(3.5, 3.5), p(12.5, 12.5)], w, col);
            c.line(&[p(12.5, 3.5), p(3.5, 12.5)], w, col);
        }
        Icon::Pin => {
            c.line(&[p(5.0, 2.0), p(11.0, 2.0)], w, col);
            c.line(&[p(6.0, 2.0), p(5.5, 8.0), p(3.5, 10.0), p(12.5, 10.0), p(10.5, 8.0), p(10.0, 2.0)], w, col);
            c.line(&[p(8.0, 10.0), p(8.0, 14.5)], w, col);
        }
        Icon::Lock => {
            let (x, y) = p(3.0, 7.0);
            c.stroke_rect(x, y, 10.0 * u, 7.5 * u, 1.8 * u, w, col);
            c.path_stroke(|pb| {
                let (a, b) = (p(5.2, 7.0), p(10.8, 7.0));
                pb.move_to(a.0, a.1);
                pb.line_to(a.0, p(0.0, 4.8).1);
                pb.cubic_to(a.0, p(0.0, 1.5).1, b.0, p(0.0, 1.5).1, b.0, p(0.0, 4.8).1);
                pb.line_to(b.0, b.1);
            }, w, col);
        }
        Icon::Moon => {
            // A crescent: the long way round the disc, then back along the bite.
            let mut pts = Vec::with_capacity(60);
            let deg = |a: f32| a.to_radians();
            for i in 0..=36 {
                let a = deg(-45.0 + 56.2 + (360.0 - 112.4) * i as f32 / 36.0);
                pts.push(p(8.0 + 6.0 * a.cos(), 8.0 + 6.0 * a.sin()));
            }
            for i in 0..=20 {
                let a = deg(135.0 + 86.1 - 172.2 * i as f32 / 20.0);
                pts.push(p(10.6 + 5.0 * a.cos(), 5.4 + 5.0 * a.sin()));
            }
            c.polygon(&pts, col);
        }
        Icon::Camera => {
            let (x, y) = p(1.5, 4.5);
            c.stroke_rect(x, y, 9.0 * u, 7.0 * u, 1.6 * u, w, col);
            c.polygon(&[p(11.5, 7.0), p(14.5, 5.0), p(14.5, 11.0), p(11.5, 9.0)], col);
        }
        Icon::Folder => {
            c.line(&[p(2.0, 4.0), p(6.0, 4.0), p(7.5, 5.5), p(14.0, 5.5), p(14.0, 13.0), p(2.0, 13.0), p(2.0, 4.0)], w, col);
        }
        Icon::Copy => {
            let (x, y) = p(5.5, 5.5);
            c.stroke_rect(x, y, 8.5 * u, 8.5 * u, 1.5 * u, w, col);
            c.line(&[p(10.5, 3.5), p(10.5, 2.0), p(2.0, 2.0), p(2.0, 10.5), p(3.5, 10.5)], w, col);
        }
        Icon::Phone => {
            let (x, y) = p(4.5, 1.5);
            c.stroke_rect(x, y, 7.0 * u, 13.0 * u, 1.8 * u, w, col);
            let m = p(8.0, 12.2);
            c.circle(m.0, m.1, 0.8 * u, col);
        }
        Icon::Headphones => {
            let m = p(8.0, 9.0);
            c.arc(m.0, m.1, 5.8 * u, -1.75, 3.5, w, col);
            let (x1, y1) = p(1.6, 8.5);
            c.rect(x1, y1, 3.0 * u, 5.5 * u, 1.2 * u, col);
            let (x2, _) = p(11.4, 8.5);
            c.rect(x2, y1, 3.0 * u, 5.5 * u, 1.2 * u, col);
        }
        Icon::Bluetooth => c.line(&[p(4.0, 5.0), p(11.5, 11.0), p(8.0, 14.0), p(8.0, 2.0), p(11.5, 5.0), p(4.0, 11.0)], w, col),
        Icon::Plus => {
            c.line(&[p(8.0, 3.0), p(8.0, 13.0)], w, col);
            c.line(&[p(3.0, 8.0), p(13.0, 8.0)], w, col);
        }
        Icon::Minus => c.line(&[p(3.0, 8.0), p(13.0, 8.0)], w, col),
        Icon::Refresh => {
            let m = p(8.0, 8.0);
            c.arc(m.0, m.1, 5.2 * u, 0.6, 5.0, w, col);
            c.line(&[p(10.8, 1.8), p(11.3, 4.4), p(8.7, 5.0)], w, col);
        }
        Icon::Eye | Icon::EyeOff => {
            c.path_stroke(|pb| {
                let (a, b) = (p(1.5, 8.0), p(14.5, 8.0));
                pb.move_to(a.0, a.1);
                pb.quad_to(p(8.0, 1.0).0, p(8.0, 1.0).1, b.0, b.1);
                pb.quad_to(p(8.0, 15.0).0, p(8.0, 15.0).1, a.0, a.1);
            }, w, col);
            let m = p(8.0, 8.0);
            c.circle(m.0, m.1, 2.0 * u, col);
            if icon == Icon::EyeOff {
                c.line(&[p(2.5, 2.5), p(13.5, 13.5)], w, col);
            }
        }
        Icon::Translate => {
            c.line(&[p(1.5, 3.5), p(8.5, 3.5)], w, col);
            c.line(&[p(5.0, 2.0), p(5.0, 3.5)], w, col);
            c.line(&[p(7.0, 3.5), p(4.0, 9.5), p(2.0, 11.0)], w, col);
            c.line(&[p(3.5, 6.0), p(8.0, 10.0)], w, col);
            c.line(&[p(8.5, 14.5), p(11.5, 7.0), p(14.5, 14.5)], w, col);
            c.line(&[p(9.6, 12.0), p(13.4, 12.0)], w, col);
        }
        Icon::Screen => {
            let (x, y) = p(1.5, 2.5);
            c.stroke_rect(x, y, 13.0 * u, 9.0 * u, 1.5 * u, w, col);
            c.line(&[p(5.5, 14.0), p(10.5, 14.0)], w, col);
        }
        Icon::Power => {
            let m = p(8.0, 8.8);
            c.arc(m.0, m.1, 5.4 * u, 0.55, 5.18, w, col);
            c.line(&[p(8.0, 1.8), p(8.0, 7.5)], w, col);
        }
        Icon::Note => {
            let (x, y) = p(2.5, 1.8);
            c.stroke_rect(x, y, 11.0 * u, 12.4 * u, 1.8 * u, w, col);
            for yy in [5.5, 8.5, 11.2] {
                c.line(&[p(5.2, yy), p(10.8, yy)], w * 0.9, col);
            }
        }
        Icon::Trash => {
            c.line(&[p(2.5, 4.0), p(13.5, 4.0)], w, col);
            c.line(&[p(6.0, 4.0), p(6.5, 2.0), p(9.5, 2.0), p(10.0, 4.0)], w, col);
            c.line(&[p(4.0, 4.0), p(4.8, 14.0), p(11.2, 14.0), p(12.0, 4.0)], w, col);
        }
        Icon::Expand => {
            c.line(&[p(9.5, 2.5), p(13.5, 2.5), p(13.5, 6.5)], w, col);
            c.line(&[p(13.5, 2.5), p(8.5, 7.5)], w, col);
            c.line(&[p(6.5, 13.5), p(2.5, 13.5), p(2.5, 9.5)], w, col);
            c.line(&[p(2.5, 13.5), p(7.5, 8.5)], w, col);
        }
        Icon::Wifi => {
            let m = p(8.0, 13.0);
            for r in [3.5, 6.8, 10.0] {
                c.arc(m.0, m.1, r * u, -0.8, 1.6, w, col);
            }
            c.circle(m.0, m.1, 1.1 * u, col);
        }
        Icon::Claude | Icon::Codex | Icon::Gemini | Icon::Cursor => {
            let d = match icon {
                Icon::Claude => crate::logos::CLAUDE,
                Icon::Codex => crate::logos::CODEX,
                Icon::Gemini => crate::logos::GEMINI,
                _ => crate::logos::CURSOR,
            };
            outline(c, d, cx, cy, size, col);
        }
        Icon::Sparkle => {
            c.polygon(&[p(8.0, 1.5), p(9.6, 6.4), p(14.5, 8.0), p(9.6, 9.6), p(8.0, 14.5), p(6.4, 9.6), p(1.5, 8.0), p(6.4, 6.4)], col);
        }
        Icon::Lyrics => {
            let (x, y) = p(1.5, 2.5);
            c.stroke_rect(x, y, 13.0 * u, 9.5 * u, 2.2 * u, w, col);
            c.line(&[p(4.5, 12.0), p(4.0, 14.5), p(7.5, 12.0)], w, col);
            c.line(&[p(4.5, 6.0), p(11.5, 6.0)], w * 0.9, col);
            c.line(&[p(4.5, 8.8), p(9.0, 8.8)], w * 0.9, col);
        }
    }
}

/// Fills an outline from `logos`: absolute M, L, Q, C and Z in a 24 unit box.
fn outline(c: &mut Canvas, d: &str, cx: f32, cy: f32, size: f32, col: Color) {
    let u = size / 24.0;
    c.path_fill(|pb| {
        let cmd = |ch: char| ch.is_ascii_uppercase();
        let mut rest = d;
        while let Some(op) = rest.chars().next() {
            let body = &rest[1..];
            let end = body.find(cmd).unwrap_or(body.len());
            let mut n = [0f32; 6];
            for (slot, v) in n.iter_mut().zip(body[..end].split(' ')) {
                *slot = v.parse().unwrap_or(0.0);
            }
            let p = |i: usize| (cx + (n[i] - 12.0) * u, cy + (n[i + 1] - 12.0) * u);
            let (a, b, e) = (p(0), p(2), p(4));
            match op {
                'M' => pb.move_to(a.0, a.1),
                'L' => pb.line_to(a.0, a.1),
                'Q' => pb.quad_to(a.0, a.1, b.0, b.1),
                'C' => pb.cubic_to(a.0, a.1, b.0, b.1, e.0, e.1),
                _ => pb.close(),
            }
            rest = &body[end..];
        }
    }, col);
}

/// The Wisp mark: three rising strokes like a wisp of air.
pub fn mark(c: &mut Canvas, cx: f32, cy: f32, size: f32, col: Color) {
    let u = size / 16.0;
    for (i, (h, dy)) in [(6.0f32, 1.5f32), (11.0, 0.0), (8.0, -1.0)].iter().enumerate() {
        let x = cx + (i as f32 - 1.0) * 4.2 * u;
        c.line(&[(x, cy - h / 2.0 * u + dy * u), (x, cy + h / 2.0 * u + dy * u)], 2.2 * u, col);
    }
}
