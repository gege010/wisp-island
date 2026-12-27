//! Small building blocks shared by the island panels.

use crate::gfx::{Canvas, Color, rect_contains, with_alpha};
use crate::icons::{self, Icon};
use crate::island::model::{Action, Hit};
use crate::text::{Align, Weight};
use crate::theme::*;

pub struct Ui<'a, 'b> {
    pub c: &'a mut Canvas<'b>,
    pub hits: &'a mut Vec<(Hit, Action)>,
    pub hover: Option<(f32, f32)>,
    pub pressed: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Primary,
    Quiet,
    Ghost,
    Accent,
    Danger,
}

impl Ui<'_, '_> {
    pub fn hit(&mut self, x: f32, y: f32, w: f32, h: f32, a: Action) {
        self.hits.push((Hit { x, y, w, h }, a));
    }

    pub fn hovered(&self, x: f32, y: f32, w: f32, h: f32) -> bool {
        self.hover.is_some_and(|p| rect_contains(x, y, w, h, p))
    }

    /// Where to draw a control: it gives way a little while it is pressed.
    fn give(&self, x: f32, y: f32, w: f32, h: f32) -> (f32, f32, f32, f32) {
        if self.pressed && self.hovered(x, y, w, h) { (x + 1.0, y + 1.0, w - 2.0, h - 2.0) } else { (x, y, w, h) }
    }

    pub fn button(&mut self, x: f32, y: f32, w: f32, h: f32, label: &str, style: Style, a: Action) {
        let hov = self.hovered(x, y, w, h);
        let (bg, fg) = match style {
            Style::Primary => (if hov { (235, 255, 248, 255) } else { WHITE }, (12, 14, 16, 255)),
            Style::Accent => (if hov { (132, 244, 210, 255) } else { MINT }, (8, 34, 26, 255)),
            Style::Quiet => (if hov { SURFACE_HI } else { SURFACE }, TEXT),
            Style::Ghost => (if hov { SURFACE } else { (0, 0, 0, 0) }, TEXT_2),
            Style::Danger => (if hov { (255, 92, 82, 40) } else { (255, 92, 82, 24) }, (255, 140, 130, 255)),
        };
        let (gx, gy, gw, gh) = self.give(x, y, w, h);
        self.c.rect(gx, gy, gw, gh, h * 0.42, bg);
        self.c.text(label, x + 6.0, y + h / 2.0, w - 12.0, 12.5, Weight::Semibold, fg, Align::Center);
        self.hit(x, y, w, h, a);
    }

    pub fn icon_button(&mut self, x: f32, y: f32, d: f32, icon: Icon, style: Style, a: Action) {
        let hov = self.hovered(x, y, d, d);
        let (bg, fg) = match style {
            Style::Primary => (if hov { (235, 255, 248, 255) } else { WHITE }, (12, 14, 16, 255)),
            Style::Accent => (with_alpha(MINT, if hov { 0.3 } else { 0.2 }), MINT),
            Style::Quiet => (if hov { SURFACE_HI } else { SURFACE }, TEXT),
            Style::Ghost => (if hov { SURFACE } else { (0, 0, 0, 0) }, if hov { TEXT } else { TEXT_2 }),
            Style::Danger => ((255, 92, 82, 30), RED),
        };
        let (gx, gy, gw, gh) = self.give(x, y, d, d);
        self.c.rect(gx, gy, gw, gh, d * 0.36, bg);
        icons::draw(self.c, icon, x + d / 2.0, y + d / 2.0, d * 0.46, fg);
        self.hit(x, y, d, d, a);
    }

    /// Switch with the Wisp mint track when on.
    pub fn switch(&mut self, x: f32, y: f32, on: bool, a: Action) {
        let (w, h) = (40.0, 23.0);
        let hov = self.hovered(x - 4.0, y - 4.0, w + 8.0, h + 8.0);
        let track = if on { if hov { (70, 214, 170, 255) } else { MINT_SWITCH } } else if hov { (255, 255, 255, 44) } else { (255, 255, 255, 30) };
        self.c.rect(x, y, w, h, h / 2.0, track);
        let kx = if on { x + w - h / 2.0 } else { x + h / 2.0 };
        self.c.circle(kx, y + h / 2.0 + 0.6, h / 2.0 - 2.4, (0, 0, 0, 50));
        self.c.circle(kx, y + h / 2.0, h / 2.0 - 2.6, WHITE);
        self.hit(x - 4.0, y - 4.0, w + 8.0, h + 8.0, a);
    }

    /// Segmented control; returns nothing, pushes one hit per segment.
    pub fn segmented(&mut self, x: f32, y: f32, w: f32, h: f32, items: &[(&str, bool, Action)]) {
        self.c.rect(x, y, w, h, h * 0.42, SURFACE);
        let sw = (w - 4.0) / items.len() as f32;
        for (i, (label, on, a)) in items.iter().enumerate() {
            let sx = x + 2.0 + sw * i as f32;
            if *on {
                self.c.rect(sx, y + 2.0, sw, h - 4.0, (h - 4.0) * 0.42, (255, 255, 255, 40));
            }
            let hov = self.hovered(sx, y, sw, h);
            self.c.text(label, sx, y + h / 2.0, sw, 12.0, if *on { Weight::Semibold } else { Weight::Medium }, if *on || hov { TEXT } else { TEXT_2 }, Align::Center);
            self.hit(sx, y, sw, h, a.clone());
        }
    }

    /// A slider with a symbol; the host turns presses on it into a value.
    pub fn slider(&mut self, x: f32, cy: f32, w: f32, frac: f32, color: Color, a: Action) {
        let hot = self.hovered(x, cy - 12.0, w, 24.0);
        let h = if hot { 8.0 } else { 6.0 };
        self.bar(x, cy - h / 2.0, w, h, frac, color, None);
        let kx = x + (w * frac.clamp(0.0, 1.0)).clamp(7.0, (w - 7.0).max(7.0));
        self.c.circle(kx, cy + 1.0, 7.6, (0, 0, 0, 60));
        self.c.circle(kx, cy, 7.0, color);
        self.hit(x, cy - 12.0, w, 24.0, a);
    }

    /// "−  25 min  +"
    #[allow(clippy::too_many_arguments)]
    pub fn stepper(&mut self, x: f32, y: f32, w: f32, h: f32, value: &str, less: Action, more: Action, alpha: f32) {
        self.c.rect(x, y, w, h, h * 0.42, with_alpha(SURFACE, alpha));
        for (bx, icon, a) in [(x, Icon::Minus, less), (x + w - h, Icon::Plus, more)] {
            let hov = self.hovered(bx, y, h, h);
            if hov {
                let (gx, gy, gw, gh) = self.give(bx + 2.0, y + 2.0, h - 4.0, h - 4.0);
                self.c.rect(gx, gy, gw, gh, (h - 4.0) * 0.42, with_alpha(SURFACE_HI, alpha));
            }
            icons::draw(self.c, icon, bx + h / 2.0, y + h / 2.0, h * 0.4, with_alpha(if hov { TEXT } else { TEXT_2 }, alpha));
            self.hit(bx, y, h, h, a);
        }
        self.c.text(value, x + h, y + h / 2.0, w - h * 2.0, 13.5, Weight::Bold, with_alpha(TEXT, alpha), Align::Center);
    }

    pub fn chip(&mut self, x: f32, y: f32, label: &str, color: Color) -> f32 {
        let w = self.c.measure(label, 10.5, Weight::Semibold) + 14.0;
        self.c.rect(x, y, w, 18.0, 9.0, with_alpha(color, 0.16));
        self.c.text(label, x, y + 9.0, w, 10.5, Weight::Semibold, color, Align::Center);
        w
    }

    /// Smooth progress bar with optional marker (0..1).
    pub fn bar(&mut self, x: f32, y: f32, w: f32, h: f32, frac: f32, color: Color, marker: Option<f32>) {
        self.c.rect(x, y, w, h, h / 2.0, TRACK);
        let f = frac.clamp(0.0, 1.0);
        if f > 0.0 {
            self.c.rect(x, y, (w * f).max(h), h, h / 2.0, color);
        }
        if let Some(m) = marker {
            let mx = x + w * m;
            self.c.rect(mx - 0.75, y - 3.0, 1.5, h + 6.0, 0.75, (255, 255, 255, 80));
        }
    }

    pub fn label(&mut self, s: &str, x: f32, cy: f32, w: f32, size: f32, weight: Weight, color: Color) -> f32 {
        self.c.text(s, x, cy, w, size, weight, color, Align::Left)
    }

    /// Section caption in small caps style.
    pub fn caption(&mut self, s: &str, x: f32, cy: f32) {
        self.c.text_ex(&s.to_uppercase(), x, cy, 300.0, 10.0, Weight::Bold, 0.08, TEXT_3, Align::Left, None);
    }
}
