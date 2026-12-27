//! Presentation of Notum tokens in GPUI and native text views.
use gpui::{FontStyle, FontWeight, HighlightStyle, rgb};
use notum_syntax::highlight::Ink;

pub use notum_syntax::highlight::{SyntaxStyle, syntax_style};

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
