//! Colours are resolved for the visible lines only. All parsing (including
//! literal examples) happens alongside folding on the background executor.
use gpui_kit::{FontStyle, FontWeight, HighlightStyle, rgb};
pub(super) use notum_syntax::highlight::{Ink, collect};

pub(super) fn style(ink: Ink) -> HighlightStyle {
    HighlightStyle {
        color: Some(rgb(ink.rgb()).into()),
        font_weight: matches!(ink, Ink::Command | Ink::Keyword | Ink::Heading)
            .then_some(FontWeight::SEMIBOLD),
        font_style: (ink == Ink::Comment).then_some(FontStyle::Italic),
        ..Default::default()
    }
}
