//! Drawing in logical units. A `Canvas` wraps a tiny-skia pixmap, a DPI scale
//! and the text engine, so UI code reads like a layout and never multiplies by
//! the scale by hand.
//!
//! Pixels are kept in Windows' own order (blue, green, red, alpha) from the
//! start, so a frame is drawn straight into the bitmap Windows shows and never
//! has to be converted or copied. `bgra` is the one place that swaps colours.

use tiny_skia::{
    FillRule, FilterQuality, GradientStop, IntSize, LineCap, LineJoin, LinearGradient, Paint, PathBuilder,
    Pattern, Pixmap, PixmapMut, Point, RadialGradient, Shader, SpreadMode, Stroke, Transform,
};

use crate::text::{Align, Clip, Text, Weight};

/// Straight (not premultiplied) RGBA.
pub type Color = (u8, u8, u8, u8);

pub fn with_alpha(c: Color, a: f32) -> Color {
    (c.0, c.1, c.2, (c.3 as f32 * a.clamp(0.0, 1.0)).round() as u8)
}

pub fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    (l(a.0, b.0), l(a.1, b.1), l(a.2, b.2), l(a.3, b.3))
}

/// A tiny-skia colour with red and blue swapped, for the BGRA buffers.
pub fn bgra(c: Color) -> tiny_skia::Color {
    tiny_skia::Color::from_rgba8(c.2, c.1, c.0, c.3)
}

fn paint(c: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(bgra(c));
    p.anti_alias = true;
    p
}

pub fn rrect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    push_rrect(&mut pb, x, y, w, h, r);
    pb.finish()
}

/// Adds a rounded rectangle contour to a path being built.
pub fn push_rrect(pb: &mut PathBuilder, x: f32, y: f32, w: f32, h: f32, r: f32) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let k = 0.5523 * r;
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
}

/// An RGBA picture ready to draw (premultiplied inside a pixmap).
pub struct Picture {
    pub pm: Pixmap,
}

impl Picture {
    pub fn from_rgba(w: u32, h: u32, rgba: &[u8]) -> Option<Self> {
        let mut data = Vec::with_capacity(rgba.len());
        for p in rgba.chunks_exact(4) {
            let a = p[3] as u32;
            data.extend_from_slice(&[
                (p[2] as u32 * a / 255) as u8,
                (p[1] as u32 * a / 255) as u8,
                (p[0] as u32 * a / 255) as u8,
                p[3],
            ]);
        }
        Pixmap::from_vec(data, IntSize::from_wh(w, h)?).map(|pm| Self { pm })
    }

    /// Average colour, nudged toward a lively accent for UI tinting.
    pub fn accent(&self) -> Color {
        self.average(0.0, 1.0)
    }

    /// The colours of the left and the right part, for a wash of light.
    pub fn sides(&self) -> (Color, Color) {
        (self.average(0.0, 0.42), self.average(0.58, 1.0))
    }

    fn average(&self, from: f32, to: f32) -> Color {
        let (mut r, mut g, mut b, mut n) = (0u64, 0u64, 0u64, 0u64);
        let w = self.pm.width() as usize;
        let cols = (w as f32 * from) as usize..=(w as f32 * to) as usize;
        for (_, p) in self.pm.pixels().iter().enumerate().step_by(7).filter(|(i, _)| cols.contains(&(i % w))) {
            let c = p.demultiply();
            let (cr, cg, cb) = (c.blue() as i32, c.green() as i32, c.red() as i32);
            let max = cr.max(cg).max(cb);
            let min = cr.min(cg).min(cb);
            // Weight saturated, mid-bright pixels more than grey ones.
            let wgt = ((max - min) as u64 + 8) * if max > 40 && min < 230 { 2 } else { 1 };
            r += cr as u64 * wgt;
            g += cg as u64 * wgt;
            b += cb as u64 * wgt;
            n += wgt;
        }
        if n == 0 {
            return crate::theme::MINT;
        }
        let (r, g, b) = ((r / n) as f32, (g / n) as f32, (b / n) as f32);
        // Lift toward a readable brightness on black.
        let lum = 0.299 * r + 0.587 * g + 0.114 * b;
        let lift = if lum < 140.0 { (140.0 - lum) / 140.0 } else { 0.0 };
        let f = |c: f32| (c + (255.0 - c) * lift * 0.6).clamp(0.0, 255.0) as u8;
        (f(r), f(g), f(b), 255)
    }
}

pub struct Canvas<'a> {
    pub pm: PixmapMut<'a>,
    pub s: f32,
    pub text: &'a mut Text,
    pub ox: f32,
    pub oy: f32,
}

impl<'a> Canvas<'a> {
    pub fn new(pm: PixmapMut<'a>, s: f32, text: &'a mut Text) -> Self {
        Self { pm, s, text, ox: 0.0, oy: 0.0 }
    }

    fn t(&self) -> Transform {
        Transform::from_scale(self.s, self.s).pre_translate(self.ox, self.oy)
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Color) {
        if c.3 == 0 {
            return;
        }
        if let Some(p) = rrect_path(x, y, w, h, r) {
            self.pm.fill_path(&p, &paint(c), FillRule::Winding, self.t(), None);
        }
    }

    /// A rounded box that fades from `from` at x0 to `to` at x1.
    #[allow(clippy::too_many_arguments)]
    pub fn fade_rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, x0: f32, x1: f32, stops: &[(f32, Color)]) {
        let stops = stops.iter().map(|&(at, c)| GradientStop::new(at, bgra(c))).collect();
        let shader = LinearGradient::new(Point::from_xy(x0, y), Point::from_xy(x1, y), stops, SpreadMode::Pad, Transform::identity());
        self.shaded(x, y, w, h, r, shader);
    }

    /// The part of a light around (cx, cy) that falls inside a rounded box.
    #[allow(clippy::too_many_arguments)]
    pub fn glow_rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, cx: f32, cy: f32, radius: f32, c: Color) {
        let at = Point::from_xy(cx, cy);
        let stops = vec![GradientStop::new(0.0, bgra(c)), GradientStop::new(0.4, bgra(with_alpha(c, 0.38))), GradientStop::new(1.0, bgra(with_alpha(c, 0.0)))];
        let shader = RadialGradient::new(at, at, radius, stops, SpreadMode::Pad, Transform::identity());
        // Away from the round corners only the lit part needs drawing.
        let (l, r2) = (x.max(cx - radius), (x + w).min(cx + radius));
        if l >= x + r && r2 <= x + w - r && r2 > l {
            let (t, b) = (y.max(cy - radius), (y + h).min(cy + radius));
            return self.shaded(l, t, r2 - l, b - t, 0.0, shader);
        }
        self.shaded(x, y, w, h, r, shader);
    }

    fn shaded(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, shader: Option<Shader>) {
        if let (Some(p), Some(shader)) = (rrect_path(x, y, w, h, r), shader) {
            let paint = Paint { shader, anti_alias: true, ..Paint::default() };
            self.pm.fill_path(&p, &paint, FillRule::Winding, self.t(), None);
        }
    }

    /// A soft shadow under a round thing.
    pub fn shadow(&mut self, cx: f32, cy: f32, r: f32, spread: f32, strength: f32) {
        let far = r + spread;
        let at = Point::from_xy(cx, cy);
        let edge = (r / far).clamp(0.0, 0.98);
        let c = |a: f32| bgra((0, 0, 0, (a * strength * 255.0).clamp(0.0, 255.0) as u8));
        let stops = vec![
            GradientStop::new(0.0, c(1.0)),
            GradientStop::new(edge, c(1.0)),
            GradientStop::new(edge + (1.0 - edge) * 0.35, c(0.38)),
            GradientStop::new(1.0, c(0.0)),
        ];
        self.shaded(cx - far, cy - far, far * 2.0, far * 2.0, far, RadialGradient::new(at, at, far, stops, SpreadMode::Pad, Transform::identity()));
    }

    pub fn stroke_rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, width: f32, c: Color) {
        if let Some(p) = rrect_path(x + width / 2.0, y + width / 2.0, w - width, h - width, r) {
            let st = Stroke { width, ..Stroke::default() };
            self.pm.stroke_path(&p, &paint(c), &st, self.t(), None);
        }
    }

    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, c: Color) {
        if let Some(p) = PathBuilder::from_circle(cx, cy, r) {
            self.pm.fill_path(&p, &paint(c), FillRule::Winding, self.t(), None);
        }
    }

    pub fn ring(&mut self, cx: f32, cy: f32, r: f32, width: f32, c: Color) {
        if let Some(p) = PathBuilder::from_circle(cx, cy, r) {
            let st = Stroke { width, ..Stroke::default() };
            self.pm.stroke_path(&p, &paint(c), &st, self.t(), None);
        }
    }

    /// Arc from `start` turning `sweep` (radians, clockwise from 12 o'clock).
    pub fn arc(&mut self, cx: f32, cy: f32, r: f32, start: f32, sweep: f32, width: f32, c: Color) {
        if sweep.abs() < 0.001 {
            return;
        }
        let steps = ((sweep.abs() * r).ceil() as usize).clamp(8, 160);
        let mut pb = PathBuilder::new();
        for i in 0..=steps {
            let a = start + sweep * i as f32 / steps as f32;
            let (x, y) = (cx + r * a.sin(), cy - r * a.cos());
            if i == 0 { pb.move_to(x, y) } else { pb.line_to(x, y) }
        }
        if let Some(p) = pb.finish() {
            let st = Stroke { width, line_cap: LineCap::Round, ..Stroke::default() };
            self.pm.stroke_path(&p, &paint(c), &st, self.t(), None);
        }
    }

    pub fn line(&mut self, pts: &[(f32, f32)], width: f32, c: Color) {
        if pts.len() < 2 {
            return;
        }
        let mut pb = PathBuilder::new();
        pb.move_to(pts[0].0, pts[0].1);
        for p in &pts[1..] {
            pb.line_to(p.0, p.1);
        }
        if let Some(p) = pb.finish() {
            let st = Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
            self.pm.stroke_path(&p, &paint(c), &st, self.t(), None);
        }
    }

    pub fn polygon(&mut self, pts: &[(f32, f32)], c: Color) {
        if pts.len() < 3 {
            return;
        }
        let mut pb = PathBuilder::new();
        pb.move_to(pts[0].0, pts[0].1);
        for p in &pts[1..] {
            pb.line_to(p.0, p.1);
        }
        pb.close();
        if let Some(p) = pb.finish() {
            self.pm.fill_path(&p, &paint(c), FillRule::Winding, self.t(), None);
        }
    }

    pub fn path_fill(&mut self, build: impl FnOnce(&mut PathBuilder), c: Color) {
        let mut pb = PathBuilder::new();
        build(&mut pb);
        if let Some(p) = pb.finish() {
            self.pm.fill_path(&p, &paint(c), FillRule::Winding, self.t(), None);
        }
    }

    pub fn path_stroke(&mut self, build: impl FnOnce(&mut PathBuilder), width: f32, c: Color) {
        let mut pb = PathBuilder::new();
        build(&mut pb);
        if let Some(p) = pb.finish() {
            let st = Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
            self.pm.stroke_path(&p, &paint(c), &st, self.t(), None);
        }
    }

    pub fn picture(&mut self, pic: &Picture, x: f32, y: f32, w: f32, h: f32, r: f32, alpha: f32) {
        let Some(p) = rrect_path(x, y, w, h, r) else { return };
        let sx = w / pic.pm.width() as f32;
        let sy = h / pic.pm.height() as f32;
        let pattern = Pattern::new(
            pic.pm.as_ref(),
            SpreadMode::Pad,
            FilterQuality::Bilinear,
            alpha.clamp(0.0, 1.0),
            Transform::from_row(sx, 0.0, 0.0, sy, x, y),
        );
        let mut pt = Paint::default();
        pt.shader = pattern;
        pt.anti_alias = true;
        self.pm.fill_path(&p, &pt, FillRule::Winding, self.t(), None);
    }

    pub fn clip_rect(&self, x: f32, y: f32, w: f32, h: f32) -> Clip {
        let s = self.s;
        Clip { x0: (x + self.ox) * s, y0: (y + self.oy) * s, x1: (x + self.ox + w) * s, y1: (y + self.oy + h) * s }
    }

    /// Draws one line of text; returns its width in logical units.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, s: &str, x: f32, cy: f32, w: f32, size: f32, weight: Weight, c: Color, align: Align) -> f32 {
        self.text_ex(s, x, cy, w, size, weight, 0.0, c, align, None)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn text_ex(
        &mut self,
        s: &str,
        x: f32,
        cy: f32,
        w: f32,
        size: f32,
        weight: Weight,
        tracking: f32,
        c: Color,
        align: Align,
        clip: Option<Clip>,
    ) -> f32 {
        let k = self.s;
        self.text.draw(
            &mut self.pm,
            s,
            (x + self.ox) * k,
            (cy + self.oy) * k,
            w * k,
            size * k,
            weight,
            tracking,
            c,
            align,
            clip,
        ) / k
    }

    pub fn measure(&mut self, s: &str, size: f32, weight: Weight) -> f32 {
        self.text.measure(s, size * self.s, weight, 0.0) / self.s
    }

}

/// The island's body: a smooth-cornered dark shape with a vertical gradient,
/// a hairline rim and a soft shadow.
pub struct Body {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub r: f32,
    /// Square top corners, attached to the screen edge.
    pub notch: bool,
    pub top: Color,
    /// The top colour at the right end; the light runs from one to the other.
    pub top_right: Color,
    pub bottom: Color,
    /// How far down the top colour reaches.
    pub lift: f32,
    pub shadow: f32,
    pub spread: f32,
}

/// Draws the body on an empty buffer, straight from the distance to the
/// shape's edge. This is the only thing that touches every pixel of a frame:
/// the middle of each row is one solid run, and only the corners need maths,
/// which makes it many times faster than filling paths and gives a shadow
/// without steps.
pub fn draw_body(pm: &mut PixmapMut, s: f32, b: &Body) {
    let (pw, ph) = (pm.width() as usize, pm.height() as usize);
    let (x, w) = (b.x * s, b.w * s);
    let (mut y, mut h) = (b.y * s, b.h * s);
    let half = w.min(h) / 2.0;
    let r = (b.r * s).min(half);
    // A pill gets true round ends; larger bodies ease into a squircle.
    let k = ((half - r) / r.max(1.0)).clamp(0.0, 1.0);
    let e = (r * (1.0 + 0.28 * k)).min(half).max(0.5);
    let k = k * 0.55;
    let (body_top, body_h) = (y, h);
    if b.notch {
        y -= 2.0 * e;
        h += 2.0 * e;
    }
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let (ix, iy) = (w / 2.0 - e, h / 2.0 - e);
    let spread = b.spread * s;
    let drop = spread * 0.28;
    let corner = |qx: f32, qy: f32| -> f32 {
        if qx <= 0.0 || qy <= 0.0 {
            return qx.max(qy) - e;
        }
        let (a, c) = (qx * qx, qy * qy);
        let n2 = (a + c).sqrt();
        let n4 = (a * a + c * c).sqrt().sqrt();
        n2 + (n4 - n2) * k - e
    };
    let shade = |d: f32| -> f32 {
        // Full strength only right under the body, fading from there on.
        let t = (1.0 - (d + drop) / (spread + drop)).clamp(0.0, 1.0);
        t * t * t * b.shadow * 92.0
    };
    let pixel = |qx: f32, qy: f32, sy: f32, base: [f32; 3], rim: f32| -> u32 {
        let d = corner(qx, qy);
        let cov = (0.5 - d).clamp(0.0, 1.0);
        let light = if d > -1.6 { rim * (1.0 - (d + 0.7).abs()).clamp(0.0, 1.0) } else { 0.0 };
        let sh = if cov < 1.0 { shade(corner(qx, sy)) } else { 0.0 };
        let c = |v: f32| ((v + light) * cov + 0.5) as u32;
        let a = (255.0 * cov + sh * (1.0 - cov) + 0.5) as u32;
        c(base[2]) | c(base[1]) << 8 | c(base[0]) << 16 | a << 24
    };
    // Little-endian pixels: blue is the lowest byte.
    let (_, px, _) = unsafe { pm.data_mut().align_to_mut::<u32>() };
    if px.len() < pw * ph {
        return;
    }
    let left = ((x + e).ceil().max(0.0) as usize).min(pw);
    let right = ((x + w - e).floor().max(0.0) as usize).clamp(left, pw);
    let first = ((x - spread).floor().max(0.0)) as usize;
    let last = ((x + w + spread).ceil().max(0.0) as usize).clamp(right, pw);
    let lift = (b.lift * s).max(1.0);
    for row in 0..ph {
        let fy = row as f32 + 0.5;
        let qy = (fy - cy).abs() - iy;
        let sy = (fy - drop - cy).abs() - iy;
        if qy - e > spread + drop {
            continue;
        }
        let t = ((fy - body_top) / lift).clamp(0.0, 1.0);
        let t = t * t * (3.0 - 2.0 * t);
        let m = |a: u8, c: u8| a as f32 + (c as f32 - a as f32) * t;
        let base = [m(b.top.0, b.bottom.0), m(b.top.1, b.bottom.1), m(b.top.2, b.bottom.2)];
        let far = [m(b.top_right.0, b.bottom.0), m(b.top_right.1, b.bottom.1), m(b.top_right.2, b.bottom.2)];
        // The rim catches more light near the top.
        let rim = 30.0 - 16.0 * ((fy - body_top) / body_h).clamp(0.0, 1.0);
        let line = &mut px[row * pw..(row + 1) * pw];
        let mid = pixel(-1.0e4, qy, sy, base, rim);
        let even = (0..3).all(|i| (base[i] - far[i]).abs() < 0.5);
        if even || right <= left {
            line[left..right].fill(mid);
        } else {
            // Colours run sideways in 16.16 steps; the last bits are spread
            // over the pixels, so the wash shows no stripes.
            let end = pixel(-1.0e4, qy, sy, far, rim);
            let part = |p: u32, i: u32| ((p >> (i * 8)) & 255) as i32;
            let n = (right - left) as i32;
            let mut v = [0u32, 1, 2].map(|i| part(mid, i) << 16);
            let step = [0u32, 1, 2].map(|i| ((part(end, i) - part(mid, i)) << 16) / n);
            let alpha = mid & 0xFF00_0000;
            for (i, p) in line[left..right].iter_mut().enumerate() {
                let grain = ((i.wrapping_mul(40503) ^ row.wrapping_mul(30011)) & 0xFFFF) as i32;
                let c = |v: i32| ((v + grain) >> 16).clamp(0, 255) as u32;
                *p = c(v[0]) | c(v[1]) << 8 | c(v[2]) << 16 | alpha;
                for (v, s) in v.iter_mut().zip(step) {
                    *v += s;
                }
            }
        }
        for (i, p) in line[first.min(left)..left].iter_mut().enumerate() {
            *p = pixel((((first + i) as f32 + 0.5) - cx).abs() - ix, qy, sy, base, rim);
        }
        for (i, p) in line[right..last].iter_mut().enumerate() {
            *p = pixel((((right + i) as f32 + 0.5) - cx).abs() - ix, qy, sy, far, rim);
        }
    }
}

/// Copies `src` onto `dst` at device offset (dx, dy) with source-over.
pub fn composite(dst: &mut Pixmap, src: &Pixmap, dx: i32, dy: i32) {
    dst.draw_pixmap(dx, dy, src.as_ref(), &tiny_skia::PixmapPaint::default(), Transform::identity(), None);
}

pub fn rect_contains(x: f32, y: f32, w: f32, h: f32, p: (f32, f32)) -> bool {
    p.0 >= x && p.0 <= x + w && p.1 >= y && p.1 <= y + h
}

