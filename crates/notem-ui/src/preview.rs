//! Paper, overlays and format labels. The host controls navigation and raster scheduling.
use crate::color::*;
use gpui::{Div, Pixels, Stateful, div, prelude::*, px, relative, rgb, rgba};
use std::ops::Range;

/// The application's renderer determines which formats it advertises.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PreviewFormat {
    #[default]
    Svg,
    Png,
    Pdf,
    Html,
}

impl PreviewFormat {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Svg => "SVG",
            Self::Png => "PNG",
            Self::Pdf => "PDF",
            Self::Html => "HTML",
        }
    }
}

/// Background for the full paper view or the narrower source minimap.
pub fn preview_canvas(miniature: bool) -> Div {
    div()
        .relative()
        .size_full()
        .bg(rgb(if miniature { CHROME } else { CANVAS }))
        .overflow_hidden()
        .flex()
        .justify_center()
}

/// A paper surface; a native viewport may position it absolutely.
pub fn sheet() -> Div {
    div().bg(rgb(SURFACE)).shadow_sm().overflow_hidden()
}

/// A page in a continuous document list. The unpainted sheet reserves its
/// final dimensions before an image arrives.
pub fn paper(index: usize, scale: f32, aspect: f32, border: Pixels) -> Stateful<Div> {
    sheet()
        .id(("paper", index))
        .relative()
        .w(relative(scale))
        .min_w(border * 2. + px(1.))
        .min_h(border * 2. + px(1.))
        .aspect_ratio(aspect)
        .border(border)
        .border_color(rgb(RULE))
}

/// Highlight the portion of a miniature covered by the editor's viewport.
pub fn minimap_band(band: Range<f32>) -> Div {
    div()
        .absolute()
        .left_0()
        .right_0()
        .top(relative(band.start))
        .h(relative(band.end - band.start))
        .bg(rgba(0x7954da24))
        .border_l_2()
        .border_color(rgb(MARK))
}

/// Highlight a source-mapped element in normalized sheet coordinates.
pub fn page_highlight(x: f32, y: f32, width: f32, height: f32) -> Div {
    div()
        .absolute()
        .left(relative(x))
        .top(relative(y))
        .w(relative(width))
        .h(relative(height))
        .rounded_sm()
        .border_1()
        .border_color(rgba(0x7045d690))
        .bg(rgba(HIGHLIGHT_RGBA))
}
