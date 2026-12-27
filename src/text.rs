//! Text rendering on top of ab_glyph.
//!
//! Wisp ships one 40 KB subset of Inter as a variable font (weights 400 to
//! 800). Glyphs are outlined lazily, so nothing is parsed up front and the
//! font bytes stay in the read-only image of the executable. Characters Inter
//! does not cover (CJK, Thai, emoji outlines) fall back to system fonts that the
//! platform layer maps from disk on first use.

use std::collections::HashMap;

use ab_glyph::{Font, FontRef, GlyphId, PxScale, ScaleFont, VariableFont};
use tiny_skia::PixmapMut;

use crate::gfx::Color;

static INTER: &[u8] = include_bytes!("../assets/inter-wisp.ttf");

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Weight {
    Regular = 400,
    Medium = 500,
    Semibold = 600,
    Bold = 700,
    Heavy = 800,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug)]
pub struct Clip {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

struct Cached {
    left: i32,
    top: i32,
    w: u32,
    h: u32,
    advance: f32,
    alpha: Vec<u8>,
}

#[derive(Hash, PartialEq, Eq, Clone, Copy)]
struct Key {
    ch: char,
    weight: u16,
    px4: u32,
}

/// A source of glyph outlines: Inter at one weight, or a fallback face.
struct Face {
    font: FontRef<'static>,
    em_to_scale: f32,
}

impl Face {
    fn new(font: FontRef<'static>) -> Self {
        let upm = font.units_per_em().unwrap_or(1000.0);
        let height = font.height_unscaled();
        Self { font, em_to_scale: height / upm }
    }
    fn scale(&self, em_px: f32) -> PxScale {
        PxScale::from(em_px * self.em_to_scale)
    }
}

pub struct Text {
    weights: Vec<(u16, Face)>,
    fallbacks: Vec<Face>,
    fallback_loader: Option<Box<dyn Fn() -> Vec<FontRef<'static>> + Send>>,
    fallbacks_loaded: bool,
    cache: HashMap<Key, Cached>,
}

const CACHE_LIMIT: usize = 900;

impl Text {
    pub fn new() -> Self {
        Self {
            weights: Vec::new(),
            fallbacks: Vec::new(),
            fallback_loader: None,
            fallbacks_loaded: false,
            cache: HashMap::with_capacity(256),
        }
    }

    /// Registers a closure that returns fallback faces. It runs the first
    /// time a character is missing from Inter, never at start-up.
    pub fn set_fallback_loader(&mut self, f: Box<dyn Fn() -> Vec<FontRef<'static>> + Send>) {
        self.fallback_loader = Some(f);
        self.fallbacks_loaded = false;
        self.fallbacks.clear();
    }

    /// Drops the drawn glyphs; the few a closed island needs come back at once.
    pub fn forget(&mut self) {
        self.cache = HashMap::with_capacity(64);
    }

    fn face(&mut self, weight: u16) -> &Face {
        if let Some(i) = self.weights.iter().position(|(w, _)| *w == weight) {
            return &self.weights[i].1;
        }
        let mut font = FontRef::try_from_slice(INTER).expect("bundled Inter is valid");
        font.set_variation(b"wght", weight as f32);
        self.weights.push((weight, Face::new(font)));
        &self.weights.last().unwrap().1
    }

    fn ensure_fallbacks(&mut self) {
        if self.fallbacks_loaded {
            return;
        }
        self.fallbacks_loaded = true;
        if let Some(load) = &self.fallback_loader {
            self.fallbacks = load().into_iter().map(Face::new).collect();
        }
    }

    fn glyph(&mut self, ch: char, px: f32, weight: Weight) -> &Cached {
        let key = Key { ch, weight: weight as u16, px4: (px * 4.0).round() as u32 };
        if !self.cache.contains_key(&key) {
            if self.cache.len() >= CACHE_LIMIT {
                self.cache.clear();
            }
            let built = self.build(ch, px, weight as u16);
            self.cache.insert(key, built);
        }
        &self.cache[&key]
    }

    fn build(&mut self, ch: char, px: f32, weight: u16) -> Cached {
        let has = self.face(weight).font.glyph_id(ch) != GlyphId(0);
        let face: &Face = if has || ch.is_whitespace() || ch.is_control() {
            self.face(weight)
        } else {
            self.ensure_fallbacks();
            match self.fallbacks.iter().position(|f| f.font.glyph_id(ch) != GlyphId(0)) {
                Some(i) => &self.fallbacks[i],
                None => self.face(weight),
            }
        };
        let scale = face.scale(px);
        let scaled = face.font.as_scaled(scale);
        let id = face.font.glyph_id(ch);
        let advance = scaled.h_advance(id);
        let glyph = id.with_scale_and_position(scale, ab_glyph::point(0.0, 0.0));
        match face.font.outline_glyph(glyph) {
            Some(outline) => {
                let b = outline.px_bounds();
                let w = b.width().max(0.0) as u32;
                let h = b.height().max(0.0) as u32;
                let mut alpha = vec![0u8; (w * h) as usize];
                outline.draw(|x, y, c| {
                    if x < w && y < h {
                        alpha[(y * w + x) as usize] = (c.clamp(0.0, 1.0) * 255.0).round() as u8;
                    }
                });
                Cached { left: b.min.x as i32, top: b.min.y as i32, w, h, advance, alpha }
            }
            None => Cached { left: 0, top: 0, w: 0, h: 0, advance, alpha: Vec::new() },
        }
    }

    /// Ascent and descent in pixels for an em size (descent is negative).
    pub fn metrics(&mut self, px: f32) -> (f32, f32) {
        let face = self.face(400);
        let s = face.font.as_scaled(face.scale(px));
        (s.ascent(), s.descent())
    }

    pub fn measure(&mut self, text: &str, px: f32, weight: Weight, tracking: f32) -> f32 {
        let mut w = 0.0;
        let mut n = 0;
        for ch in text.chars() {
            w += self.glyph(ch, px, weight).advance;
            n += 1;
        }
        if n > 1 {
            w += tracking * px * (n - 1) as f32;
        }
        w
    }

    /// Shortens `text` with an ellipsis so it fits `max_w` pixels.
    pub fn fit(&mut self, text: &str, px: f32, weight: Weight, tracking: f32, max_w: f32) -> String {
        if self.measure(text, px, weight, tracking) <= max_w {
            return text.to_string();
        }
        let chars: Vec<char> = text.chars().collect();
        let (mut lo, mut hi) = (0usize, chars.len());
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            let candidate: String = chars[..mid].iter().collect::<String>().trim_end().to_string() + "…";
            if self.measure(&candidate, px, weight, tracking) <= max_w {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        if lo == 0 {
            return "…".into();
        }
        chars[..lo].iter().collect::<String>().trim_end().to_string() + "…"
    }

    /// Draws a single line. `x`/`w` give the box for alignment, `cy` is the
    /// vertical centre of the line. Coordinates are in device pixels.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        pm: &mut PixmapMut,
        text: &str,
        x: f32,
        cy: f32,
        w: f32,
        px: f32,
        weight: Weight,
        tracking: f32,
        color: Color,
        align: Align,
        clip: Option<Clip>,
    ) -> f32 {
        if text.is_empty() || color.3 == 0 {
            return 0.0;
        }
        let shown = self.fit(text, px, weight, tracking, w.max(1.0));
        let width = self.measure(&shown, px, weight, tracking);
        let start = match align {
            Align::Left => x,
            Align::Center => x + (w - width) / 2.0,
            Align::Right => x + w - width,
        };
        let (asc, desc) = self.metrics(px);
        let baseline = (cy + (asc + desc) / 2.0).round();
        let mut pen = start;
        let track = tracking * px;
        let clip = clip.unwrap_or(Clip { x0: 0.0, y0: 0.0, x1: pm.width() as f32, y1: pm.height() as f32 });
        for ch in shown.chars() {
            let g = self.glyph(ch, px, weight);
            let gx = (pen.round() as i32) + g.left;
            let gy = baseline as i32 + g.top;
            blit_alpha(pm, &g.alpha, g.w, g.h, gx, gy, color, clip);
            pen += g.advance + track;
        }
        width
    }
}

impl Default for Text {
    fn default() -> Self {
        Self::new()
    }
}

/// Blends an 8-bit coverage mask in `color` onto a premultiplied pixmap.
#[allow(clippy::too_many_arguments)]
pub fn blit_alpha(pm: &mut PixmapMut, alpha: &[u8], w: u32, h: u32, x: i32, y: i32, color: Color, clip: Clip) {
    let pw = pm.width() as i32;
    let ph = pm.height() as i32;
    let cx0 = (clip.x0.floor() as i32).max(0);
    let cy0 = (clip.y0.floor() as i32).max(0);
    let cx1 = (clip.x1.ceil() as i32).min(pw);
    let cy1 = (clip.y1.ceil() as i32).min(ph);
    let data = pm.data_mut();
    // The buffer is BGRA (see gfx.rs).
    let (r, g, b, a) = (color.2 as u32, color.1 as u32, color.0 as u32, color.3 as u32);
    for row in 0..h as i32 {
        let ty = y + row;
        if ty < cy0 || ty >= cy1 {
            continue;
        }
        for col in 0..w as i32 {
            let tx = x + col;
            if tx < cx0 || tx >= cx1 {
                continue;
            }
            let cov = alpha[(row * w as i32 + col) as usize] as u32;
            if cov == 0 {
                continue;
            }
            let sa = cov * a / 255;
            let i = ((ty * pw + tx) * 4) as usize;
            let inv = 255 - sa;
            data[i] = ((r * sa + data[i] as u32 * inv) / 255) as u8;
            data[i + 1] = ((g * sa + data[i + 1] as u32 * inv) / 255) as u8;
            data[i + 2] = ((b * sa + data[i + 2] as u32 * inv) / 255) as u8;
            data[i + 3] = (sa + data[i + 3] as u32 * inv / 255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weights_change_coverage_and_text_fits() {
        let mut t = Text::new();
        let regular = t.measure("Wisp island", 16.0, Weight::Regular, 0.0);
        let bold = t.measure("Wisp island", 16.0, Weight::Bold, 0.0);
        assert!(regular > 50.0 && bold >= regular * 0.98, "{regular} {bold}");
        let mut pm = tiny_skia::Pixmap::new(200, 40).unwrap();
        let wd = t.draw(&mut pm.as_mut(), "Hello", 0.0, 20.0, 200.0, 18.0, Weight::Bold, 0.0, (255, 255, 255, 255), Align::Left, None);
        assert!(wd > 30.0);
        let lit = pm.data().chunks(4).filter(|p| p[3] > 0).count();
        assert!(lit > 100, "{lit}");
        let fitted = t.fit("A very long line that will not fit", 14.0, Weight::Regular, 0.0, 80.0);
        assert!(fitted.ends_with('…'));
        assert!(t.measure(&fitted, 14.0, Weight::Regular, 0.0) <= 80.0);
    }

    #[test]
    fn missing_glyphs_do_not_panic_without_fallback() {
        let mut t = Text::new();
        assert!(t.measure("夜里的灯", 14.0, Weight::Regular, 0.0) >= 0.0);
    }
}
