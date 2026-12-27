//! Semantic sRGB tokens. Packed values can cross the Android bridge unchanged.
//! Surface, panel and chrome describe successive layers of editor furniture.
pub const SURFACE: u32 = 0xffffff;
pub const INK: u32 = 0x232338;
pub const SUBTLE: u32 = 0x666880;
pub const MUTED: u32 = 0x9293a8;
pub const ACCENT: u32 = 0x5139bd;
pub const SELECTED: u32 = 0xe7e3fc;
pub const PANEL: u32 = 0xf5f5fa;
pub const RULE: u32 = 0xdadbe5;
pub const CHROME: u32 = 0xf2f2f8;
pub const CANVAS: u32 = 0xe3e4ec;
pub const ERROR: u32 = 0xa72e42;
pub const WARNING: u32 = 0x855013;
pub const HOVER: u32 = 0xebebf3;
pub const TRACK: u32 = 0xe2e2ec;
pub const PRESSED: u32 = 0xdedeea;
pub const STRONG: u32 = 0x372a81;
pub const MARK: u32 = 0x7757da;
/// Shared translucent source and sheet selection, with alpha in the low byte.
pub const HIGHLIGHT_RGBA: u32 = 0x764ee32b;
