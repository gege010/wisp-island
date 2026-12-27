//! Colours of the island. The settings window has its own light and dark
//! palettes in `ui/settings_window.rs`.

use crate::gfx::Color;

pub const WHITE: Color = (255, 255, 255, 255);
pub const TEXT: Color = (255, 255, 255, 242);
pub const TEXT_2: Color = (255, 255, 255, 172);
pub const TEXT_3: Color = (255, 255, 255, 126);
pub const SURFACE: Color = (255, 255, 255, 18);
pub const SURFACE_HI: Color = (255, 255, 255, 30);
pub const HAIRLINE: Color = (255, 255, 255, 20);
pub const TRACK: Color = (255, 255, 255, 26);

/// Wisp mint: the brand accent on the dark island.
pub const MINT: Color = (110, 236, 196, 255);
/// Switch "on" on dark backgrounds.
pub const MINT_SWITCH: Color = (52, 199, 154, 255);
pub const AMBER: Color = (255, 186, 92, 255);
pub const RED: Color = (255, 92, 82, 255);
pub const BLUE: Color = (128, 170, 255, 255);
pub const LILAC: Color = (176, 160, 255, 255);
/// The coral of Claude's own logo, a little lighter for the dark island.
pub const CLAUDE: Color = (226, 132, 100, 255);

/// What the island is made of: the lit top, the deep bottom and the closed pill.
pub struct Ink {
    pub key: &'static str,
    pub en: &'static str,
    pub id: &'static str,
    pub top: Color,
    pub bottom: Color,
    pub pill: Color,
}

const fn ink(key: &'static str, en: &'static str, id: &'static str, top: (u8, u8, u8), bottom: (u8, u8, u8), pill: (u8, u8, u8)) -> Ink {
    Ink { key, en, id, top: (top.0, top.1, top.2, 255), bottom: (bottom.0, bottom.1, bottom.2, 255), pill: (pill.0, pill.1, pill.2, 255) }
}

pub static INKS: [Ink; 8] = [
    ink("obsidian", "Obsidian", "Obsidian", (29, 31, 37), (11, 12, 15), (14, 15, 18)),
    ink("black", "Black", "Hitam", (12, 12, 13), (0, 0, 0), (0, 0, 0)),
    ink("graphite", "Graphite", "Grafit", (52, 53, 56), (29, 30, 32), (34, 35, 37)),
    ink("midnight", "Midnight", "Malam", (31, 40, 66), (12, 16, 30), (16, 21, 38)),
    ink("nord", "Nord", "Nord", (62, 71, 87), (38, 44, 56), (43, 50, 63)),
    ink("evergreen", "Evergreen", "Hutan", (27, 50, 42), (10, 22, 18), (14, 28, 23)),
    ink("espresso", "Espresso", "Espreso", (54, 41, 35), (24, 17, 14), (30, 22, 18)),
    ink("plum", "Plum", "Prem", (51, 35, 58), (22, 14, 27), (28, 18, 34)),
];

pub fn ink_of(key: &str) -> &'static Ink {
    INKS.iter().find(|i| i.key == key).unwrap_or(&INKS[0])
}
