//! Notum-native article template, revision 1. Style dimensions are points.
pub(super) const MM: f64 = 72. / 25.4;
pub(super) const TEAL: &str = "#006964";
pub(super) const INK: &str = "#162936";
pub(super) struct TextStyle {
    pub font: usize,
    pub sz: f64,
    pub leading: f64,
    pub color: &'static str,
}
pub(super) fn style(kind: &str) -> TextStyle {
    let (font, leading, color) = match kind {
        "title" => (1, 30., INK),
        "byline" => (0, 20., TEAL),
        "abstract" => (0, 13., INK),
        "chapter" | "appendix" | "index" => (1, 26., TEAL),
        "section" | "bibliography" => (1, 21., TEAL),
        "subsection" => (1, 18., TEAL),
        "subsubsection" => (1, 17., INK),
        "entry" => (0, 10.7, INK),
        "caption" => (0, 11., TEAL),
        "table-head" => (1, 11., TEAL),
        "cell" => (0, 11., INK),
        "margin" => (0, 10., TEAL),
        "note" | "footnote" => (0, 10., INK),
        _ => (0, 12.6, INK),
    };
    TextStyle {
        font,
        sz: notum_parser::text_size_pt(kind, false),
        leading,
        color,
    }
}
