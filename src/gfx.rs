//! Drawing in logical units. A `Canvas` wraps a tiny-skia pixmap, a DPI scale
//! and the text engine, so UI code reads like a layout and never multiplies by
//! the scale by hand.

use tiny_skia::{
    FillRule, FilterQuality, GradientStop, IntSize, LineCap, LineJoin, LinearGradient, Paint, PathBuilder,
    Pattern, Pixmap, Point, SpreadMode, Stroke, Transform,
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

fn paint(c: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c.0, c.1, c.2, c.3);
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
                (p[0] as u32 * a / 255) as u8,
                (p[1] as u32 * a / 255) as u8,
                (p[2] as u32 * a / 255) as u8,
                p[3],
            ]);
        }
        Pixmap::from_vec(data, IntSize::from_wh(w, h)?).map(|pm| Self { pm })
    }

    /// Average colour, nudged toward a lively accent for UI tinting.
    pub fn accent(&self) -> Color {
        let (mut r, mut g, mut b, mut n) = (0u64, 0u64, 0u64, 0u64);
        for p in self.pm.pixels().iter().step_by(7) {
            let c = p.demultiply();
            let (cr, cg, cb) = (c.red() as i32, c.green() as i32, c.blue() as i32);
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
    pub pm: &'a mut Pixmap,
    pub s: f32,
    pub text: &'a mut Text,
    pub ox: f32,
    pub oy: f32,
}

impl<'a> Canvas<'a> {
    pub fn new(pm: &'a mut Pixmap, s: f32, text: &'a mut Text) -> Self {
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

    pub fn stroke_rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, width: f32, c: Color) {
        if let Some(p) = rrect_path(x + width / 2.0, y + width / 2.0, w - width, h - width, r) {
            let st = Stroke { width, ..Stroke::default() };
            self.pm.stroke_path(&p, &paint(c), &st, self.t(), None);
        }
    }

    pub fn vgradient(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, top: Color, bottom: Color) {
        let Some(p) = rrect_path(x, y, w, h, r) else { return };
        let stops = vec![
            GradientStop::new(0.0, tiny_skia::Color::from_rgba8(top.0, top.1, top.2, top.3)),
            GradientStop::new(1.0, tiny_skia::Color::from_rgba8(bottom.0, bottom.1, bottom.2, bottom.3)),
        ];
        if let Some(shader) =
            LinearGradient::new(Point::from_xy(0.0, y), Point::from_xy(0.0, y + h), stops, SpreadMode::Pad, Transform::identity())
        {
            let mut pt = Paint::default();
            pt.shader = shader;
            pt.anti_alias = true;
            self.pm.fill_path(&p, &pt, FillRule::Winding, self.t(), None);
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

    /// Soft drop shadow made of stacked translucent rounded rectangles.
    /// Soft drop shadow: stacked translucent layers, each filled only where it
    /// sticks out from under the shape (even-odd with the shape as a hole).
    /// The island body is opaque, so the result looks the same as full layers
    /// at a fraction of the fill cost.
    pub fn shadow(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, spread: f32, strength: f32) {
        let layers = 7;
        for i in (1..=layers).rev() {
            let t = i as f32 / layers as f32;
            let grow = spread * t;
            let a = (strength * (1.0 - t).powf(1.6) * 60.0 / layers as f32 * 2.2).min(255.0) as u8;
            if a == 0 {
                continue;
            }
            let mut pb = PathBuilder::new();
            push_rrect(&mut pb, x - grow, y - grow * 0.55 + spread * 0.35, w + grow * 2.0, h + grow * 2.0, r + grow);
            // The hole stays inside the (squircle) body, so no wedge shows at corners.
            push_rrect(&mut pb, x + 1.5, y + 1.5, w - 3.0, h - 3.0, r * 1.45);
            if let Some(p) = pb.finish() {
                self.pm.fill_path(&p, &paint((0, 0, 0, a)), FillRule::EvenOdd, self.t(), None);
            }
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
            self.pm,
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

/// Copies `src` onto `dst` at device offset (dx, dy) with source-over.
pub fn composite(dst: &mut Pixmap, src: &Pixmap, dx: i32, dy: i32) {
    dst.draw_pixmap(dx, dy, src.as_ref(), &tiny_skia::PixmapPaint::default(), Transform::identity(), None);
}

pub fn rect_contains(x: f32, y: f32, w: f32, h: f32, p: (f32, f32)) -> bool {
    p.0 >= x && p.0 <= x + w && p.1 >= y && p.1 <= y + h
}

