//! Clipboard history: what was copied lately, newest first, pinned things on
//! top. Everything lives in memory; only pinned things survive a restart.
//! Sizes are bounded, so copying a book does not grow Wisp.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::gfx::{Color, Picture};

/// Things kept besides the pinned ones.
pub const KEEP: usize = 40;
pub const KEEP_PICTURES: usize = 10;
/// Longer texts are not kept; Windows still has them for pasting.
pub const MAX_TEXT: usize = 200_000;
const MAX_ALL_TEXT: usize = 600_000;
const PREVIEW: usize = 140;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum What {
    Text(String),
    /// A picture saved as a PNG in Wisp's data folder.
    Picture { file: PathBuf, w: u32, h: u32 },
    Files(Vec<PathBuf>),
}

#[derive(Serialize, Deserialize)]
pub struct Clip {
    pub id: u64,
    /// Unix seconds.
    pub at: u64,
    pub pinned: bool,
    /// The app it was copied from.
    pub from: String,
    pub what: What,
    /// One short line for the list.
    #[serde(skip)]
    pub line: String,
    #[serde(skip)]
    pub thumb: Option<Picture>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sort {
    Text,
    Link,
    Colour(Color),
    Picture,
    Files,
}

impl Clip {
    pub fn sort(&self) -> Sort {
        match &self.what {
            What::Picture { .. } => Sort::Picture,
            What::Files(_) => Sort::Files,
            What::Text(t) => {
                let t = t.trim();
                if let Some(c) = colour(t) {
                    Sort::Colour(c)
                } else if (t.starts_with("https://") || t.starts_with("http://")) && !t.contains(char::is_whitespace) {
                    Sort::Link
                } else {
                    Sort::Text
                }
            }
        }
    }

    fn describe(&mut self) {
        self.line = match &self.what {
            What::Text(t) => {
                let mut out = String::new();
                for word in t.split_whitespace() {
                    if out.chars().count() >= PREVIEW {
                        break;
                    }
                    if !out.is_empty() {
                        out.push(' ');
                    }
                    out.extend(word.chars().filter(|c| !c.is_control()).take(PREVIEW));
                }
                out.chars().take(PREVIEW).collect()
            }
            What::Picture { w, h, .. } => format!("{w} × {h}"),
            What::Files(f) => {
                let first = f.first().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                if f.len() > 1 { format!("{first} +{}", f.len() - 1) } else { first }
            }
        };
    }
}

/// "#1e90ff" and "#fff" are colours.
fn colour(t: &str) -> Option<Color> {
    let h = t.strip_prefix('#')?;
    if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let v = |s: &str| u8::from_str_radix(s, 16).ok();
    match h.len() {
        3 => {
            let d = |i: usize| v(&h[i..=i]).map(|x| x * 17);
            Some((d(0)?, d(1)?, d(2)?, 255))
        }
        6 => Some((v(&h[..2])?, v(&h[2..4])?, v(&h[4..])?, 255)),
        _ => None,
    }
}

#[derive(Default)]
pub struct Clips {
    pub items: Vec<Clip>,
    next: u64,
}

impl Clips {
    /// Adds what was just copied. Copying the same thing again moves it up.
    /// Returns pictures on disk that are no longer needed.
    pub fn add(&mut self, what: What, from: String, thumb: Option<Picture>, now: u64) -> Vec<PathBuf> {
        if matches!(&what, What::Text(t) if t.trim().is_empty() || t.len() > MAX_TEXT) || matches!(&what, What::Files(f) if f.is_empty()) {
            return Vec::new();
        }
        if let Some(i) = self.items.iter().position(|c| c.what == what) {
            let mut c = self.items.remove(i);
            c.at = now;
            self.items.insert(0, c);
            return Vec::new();
        }
        self.next = self.next.max(self.items.iter().map(|c| c.id).max().unwrap_or(0)) + 1;
        let mut c = Clip { id: self.next, at: now, pinned: false, from, what, line: String::new(), thumb };
        c.describe();
        self.items.insert(0, c);
        self.shrink()
    }

    fn shrink(&mut self) -> Vec<PathBuf> {
        let (mut n, mut pictures, mut text) = (0, 0, 0);
        let mut gone = Vec::new();
        self.items.retain(|c| {
            if c.pinned {
                return true;
            }
            n += 1;
            match &c.what {
                What::Picture { .. } => pictures += 1,
                What::Text(t) => text += t.len(),
                What::Files(_) => {}
            }
            let keep = n <= KEEP && pictures <= KEEP_PICTURES && text <= MAX_ALL_TEXT;
            if let (false, What::Picture { file, .. }) = (keep, &c.what) {
                gone.push(file.clone());
            }
            keep
        });
        gone
    }

    pub fn get(&self, id: u64) -> Option<&Clip> {
        self.items.iter().find(|c| c.id == id)
    }

    pub fn pin(&mut self, id: u64) {
        if let Some(c) = self.items.iter_mut().find(|c| c.id == id) {
            c.pinned = !c.pinned;
        }
    }

    pub fn remove(&mut self, id: u64) -> Vec<PathBuf> {
        self.drop_where(|c| c.id == id)
    }

    /// Empties the history; pinned things stay.
    pub fn clear(&mut self) -> Vec<PathBuf> {
        self.drop_where(|c| !c.pinned)
    }

    fn drop_where(&mut self, out: impl Fn(&Clip) -> bool) -> Vec<PathBuf> {
        let mut gone = Vec::new();
        self.items.retain(|c| {
            let drop = out(c);
            if let (true, What::Picture { file, .. }) = (drop, &c.what) {
                gone.push(file.clone());
            }
            !drop
        });
        gone
    }

    /// What the list shows for a search: pinned first, then newest first.
    pub fn found(&self, query: &str) -> Vec<&Clip> {
        let q = query.trim().to_lowercase();
        let hit = |c: &&Clip| {
            q.is_empty()
                || c.line.to_lowercase().contains(&q)
                || c.from.to_lowercase().contains(&q)
                || matches!(&c.what, What::Text(t) if t.to_lowercase().contains(&q))
        };
        let (mut a, b): (Vec<_>, Vec<_>) = self.items.iter().filter(hit).partition(|c| c.pinned);
        a.extend(b);
        a
    }

    pub fn to_json(&self) -> Vec<u8> {
        let pinned: Vec<&Clip> = self.items.iter().filter(|c| c.pinned).collect();
        serde_json::to_vec(&pinned).unwrap_or_default()
    }

    pub fn from_json(bytes: &[u8]) -> Self {
        let mut items: Vec<Clip> = serde_json::from_slice(bytes).unwrap_or_default();
        items.retain(|c| !matches!(&c.what, What::Picture { file, .. } if !file.is_file()));
        items.iter_mut().for_each(Clip::describe);
        Self { items, next: 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> What {
        What::Text(s.into())
    }

    #[test]
    fn keeps_the_newest_and_the_pinned() {
        let mut c = Clips::default();
        c.add(text("first"), "App".into(), None, 1);
        let id = c.items[0].id;
        c.pin(id);
        for i in 0..100 {
            c.add(text(&format!("n{i}")), String::new(), None, 2);
        }
        assert_eq!(c.items.len(), KEEP + 1);
        assert_eq!(c.found("")[0].line, "first", "pinned things stand on top");
        assert_eq!(c.found("")[1].line, "n99");
        c.add(text("n80"), String::new(), None, 3);
        assert_eq!(c.found("")[1].line, "n80");
        assert_eq!(c.items.len(), KEEP + 1, "the same text is kept once");
        assert_eq!(c.found("FIR").len(), 1);
        c.clear();
        assert_eq!(c.items.len(), 1);
        let back = Clips::from_json(&c.to_json());
        assert_eq!(back.items[0].line, "first");
    }

    #[test]
    fn memory_is_bounded() {
        let mut c = Clips::default();
        for i in 0..20 {
            c.add(text(&format!("{i}{}", "x".repeat(MAX_TEXT - 10))), String::new(), None, 1);
        }
        assert!(c.items.len() <= 3);
        c.add(text(&"y".repeat(MAX_TEXT + 1)), String::new(), None, 1);
        assert!(!c.items[0].line.starts_with('y'));
        c.add(text("   \n"), String::new(), None, 1);
        assert!(!c.items[0].line.is_empty());
        let mut gone = 0;
        for i in 0..15 {
            gone += c.add(What::Picture { file: format!("{i}.png").into(), w: 1, h: 1 }, String::new(), None, 1).len();
        }
        assert_eq!(gone, 15 - KEEP_PICTURES);
    }

    #[test]
    fn sorts() {
        let sort = |s: &str| {
            let mut c = Clips::default();
            c.add(text(s), String::new(), None, 1);
            c.items[0].sort()
        };
        assert_eq!(sort("https://a.b/c"), Sort::Link);
        assert_eq!(sort("https://a.b and more"), Sort::Text);
        assert_eq!(sort(" #1e90ff "), Sort::Colour((30, 144, 255, 255)));
        assert_eq!(sort("#fff"), Sort::Colour((255, 255, 255, 255)));
        assert_eq!(sort("#éé"), Sort::Text);
    }
}
