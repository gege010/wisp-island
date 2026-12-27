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
