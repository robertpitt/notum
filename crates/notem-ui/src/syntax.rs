//! Presentation of Notum tokens in GPUI and native text views.
use gpui::{FontStyle, FontWeight, HighlightStyle, rgb};
use notum_syntax::highlight::Ink;

/// Style information usable by both GPUI and a platform text input.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SyntaxStyle {
    /// Packed opaque sRGB (0xRRGGBB).
    pub rgb: u32,
    /// Use a heavier weight for structural tokens.
    pub bold: bool,
    /// Use an italic face for commentary.
    pub italic: bool,
}

/// Match Notum's printed syntax colours and give structural tokens extra weight.
#[must_use]
pub fn syntax_style(ink: Ink) -> SyntaxStyle {
    SyntaxStyle {
        rgb: ink.rgb(),
        bold: matches!(ink, Ink::Command | Ink::Keyword | Ink::Heading),
        italic: ink == Ink::Comment,
    }
}

/// Convert a syntax token to its GPUI highlight style.
#[must_use]
pub fn highlight_style(ink: Ink) -> HighlightStyle {
    let style = syntax_style(ink);
    HighlightStyle {
        color: Some(rgb(style.rgb).into()),
        font_weight: style.bold.then_some(FontWeight::SEMIBOLD),
        font_style: style.italic.then_some(FontStyle::Italic),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_and_gpui_styles_agree() {
        for ink in [Ink::Command, Ink::Heading, Ink::Comment, Ink::String] {
            let native = syntax_style(ink);
            let gpui = highlight_style(ink);
            assert_eq!(gpui.color, Some(rgb(native.rgb).into()));
            assert_eq!(gpui.font_weight.is_some(), native.bold);
            assert_eq!(gpui.font_style.is_some(), native.italic);
        }
        assert!(syntax_style(Ink::Heading).bold);
        assert!(syntax_style(Ink::Comment).italic);
        assert!(!syntax_style(Ink::String).bold);
    }
}
