//! Semantic sRGB tokens. Packed values can cross the Android bridge unchanged.
//! Surface, panel and chrome describe successive layers of editor furniture.
pub const SURFACE: u32 = 0xffffff;
pub const INK: u32 = 0x191b24;
pub const SUBTLE: u32 = 0x606879;
pub const MUTED: u32 = 0x9098aa;
pub const ACCENT: u32 = 0x564aca;
pub const SELECTED: u32 = 0xefedff;
pub const PANEL: u32 = 0xf7f8fa;
pub const RULE: u32 = 0xe2e5eb;
pub const CHROME: u32 = 0xffffff;
pub const CANVAS: u32 = 0xedeff3;
pub const ERROR: u32 = 0xa72e42;
pub const WARNING: u32 = 0x855013;
pub const HOVER: u32 = 0xf1f2fa;
pub const TRACK: u32 = 0xe7e9f1;
pub const PRESSED: u32 = 0xe4e2f9;
pub const STRONG: u32 = 0x4037a7;
pub const MARK: u32 = 0x635bdf;
/// Shared translucent source and sheet selection, with alpha in the low byte.
pub const HIGHLIGHT_RGBA: u32 = 0x764ee32b;
