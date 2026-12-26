//! Named sheet sizes, before any explicit orientation. Dimensions follow
//! PWG 5101.1-2023, with the conventional wide Ledger and tall Tabloid.

/// Physical sheet dimensions in millimetres, in the order used by `@page`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaperSize {
    pub name: &'static str,
    pub width_mm: f64,
    pub height_mm: f64,
}

const fn size(name: &'static str, width_mm: f64, height_mm: f64) -> PaperSize {
    PaperSize {
        name,
        width_mm,
        height_mm,
    }
}

/// The sheet used for a bare document or an omitted paper argument.
pub const DEFAULT_PAPER: PaperSize = size("A4", 210., 297.);

// Use the published, rounded dimensions. Repeatedly halving a sheet or
// deriving its short edge from the aspect ratio loses millimetres.
const SIZES: &[PaperSize] = &[
    // Also the initial suggestion when inserting a paper field at a break.
    DEFAULT_PAPER,
    size("A0", 841., 1189.),
    size("A1", 594., 841.),
    size("A2", 420., 594.),
    size("A3", 297., 420.),
    size("A5", 148., 210.),
    size("A6", 105., 148.),
    size("A7", 74., 105.),
    size("A8", 52., 74.),
    size("A9", 37., 52.),
    size("A10", 26., 37.),
    size("B0", 1000., 1414.),
    size("B1", 707., 1000.),
    size("B2", 500., 707.),
    size("B3", 353., 500.),
    size("B4", 250., 353.),
    size("B5", 176., 250.),
    size("B6", 125., 176.),
    size("B7", 88., 125.),
    size("B8", 62., 88.),
    size("B9", 44., 62.),
    size("B10", 31., 44.),
    size("C0", 917., 1297.),
    size("C1", 648., 917.),
    size("C2", 458., 648.),
    size("C3", 324., 458.),
    size("C4", 229., 324.),
    size("C5", 162., 229.),
    size("C6", 114., 162.),
    size("C7", 81., 114.),
    size("C8", 57., 81.),
    size("C9", 40., 57.),
    size("C10", 28., 40.),
    size("JIS-B0", 1030., 1456.),
    size("JIS-B1", 728., 1030.),
    size("JIS-B2", 515., 728.),
    size("JIS-B3", 364., 515.),
    size("JIS-B4", 257., 364.),
    size("JIS-B5", 182., 257.),
    size("JIS-B6", 128., 182.),
    size("JIS-B7", 91., 128.),
    size("JIS-B8", 64., 91.),
    size("JIS-B9", 45., 64.),
    size("JIS-B10", 32., 45.),
    size("DL", 110., 220.),
    size("Letter", 215.9, 279.4),
    size("Legal", 215.9, 355.6),
    size("Tabloid", 279.4, 431.8),
    size("Ledger", 431.8, 279.4),
    size("Executive", 184.15, 266.7),
    size("Statement", 139.7, 215.9),
];

/// Look up a case-sensitive paper name. Custom dimensions have no preset.
pub fn paper_size(name: &str) -> Option<PaperSize> {
    SIZES.iter().find(|s| s.name == name).copied()
}

// Keep enum validation, quoted values, styles and completions in sync.
pub(super) const CHOICES: &[&str] = &{
    let mut names = ["custom"; SIZES.len() + 1];
    let mut i = 0;
    while i < SIZES.len() {
        names[i] = SIZES[i].name;
        i += 1;
    }
    names
};
