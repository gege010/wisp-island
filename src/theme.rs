//! Colours shared by the island (dark) and the settings window (light).

use crate::gfx::Color;

pub const WHITE: Color = (255, 255, 255, 255);
pub const TEXT: Color = (255, 255, 255, 242);
pub const TEXT_2: Color = (255, 255, 255, 150);
pub const TEXT_3: Color = (255, 255, 255, 92);
pub const SURFACE: Color = (255, 255, 255, 18);
pub const SURFACE_HI: Color = (255, 255, 255, 30);
pub const HAIRLINE: Color = (255, 255, 255, 20);
pub const TRACK: Color = (255, 255, 255, 26);

/// Wisp mint: the brand accent on the dark island.
pub const MINT: Color = (110, 236, 196, 255);
/// Switch "on" on dark backgrounds.
pub const MINT_SWITCH: Color = (52, 199, 154, 255);
/// Mint deep enough for white text and knobs on the light window.
pub const MINT_DEEP: Color = (22, 156, 118, 255);
pub const AMBER: Color = (255, 186, 92, 255);
pub const RED: Color = (255, 92, 82, 255);
pub const BLUE: Color = (128, 170, 255, 255);
pub const LILAC: Color = (176, 160, 255, 255);

// Light window
pub const L_BG: Color = (247, 247, 244, 255);
pub const L_SIDEBAR: Color = (239, 239, 234, 255);
pub const L_CARD: Color = (255, 255, 255, 255);
pub const L_INK: Color = (22, 22, 20, 255);
pub const L_MUTED: Color = (102, 102, 96, 255);
pub const L_FAINT: Color = (150, 150, 143, 255);
pub const L_BORDER: Color = (228, 228, 221, 255);
pub const L_DIVIDER: Color = (239, 239, 233, 255);
pub const L_TROUGH: Color = (234, 234, 228, 255);
pub const L_HOVER: Color = (250, 250, 247, 255);
pub const L_CODE: Color = (26, 26, 25, 255);
