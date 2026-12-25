//! The default article uses the bundled Latin Modern faces and black ink.
//! Keep the original private-preview template selectable without changing
//! any of its metrics, spacing or colours.
use super::article_v1::{self, TextStyle};

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub(super) enum Theme {
    #[default]
    Default,
    ArticleV1,
}

const BLACK: &str = "#000000";

impl Theme {
    pub fn from_template(template: &str) -> Self {
        if template == "default" {
            Self::Default
        } else {
            Self::ArticleV1
        }
    }

    pub fn ink(self) -> &'static str {
        match self {
            Self::Default => BLACK,
            Self::ArticleV1 => article_v1::INK,
        }
    }

    pub fn accent(self) -> &'static str {
        match self {
            Self::Default => BLACK,
            Self::ArticleV1 => article_v1::TEAL,
        }
    }

    pub fn style(self, kind: &str) -> TextStyle {
        if self == Self::ArticleV1 {
            return article_v1::style(kind);
        }
        let (font, sz, leading) = match kind {
            "title" => (0, 17.28, 22.),
            "byline" => (0, 12., 15.),
            "abstract" | "caption" | "entry" => (0, 9., 11.),
            "chapter" | "appendix" | "index" => (1, 17.28, 22.),
            "section" | "bibliography" => (1, 14.4, 18.),
            "subsection" => (1, 12., 15.),
            "subsubsection" => (1, 10., 12.),
            "table-head" => (1, 8.5, 11.),
            "cell" => (0, 8.5, 11.),
            "margin" | "note" | "footnote" => (0, 8., 10.),
            _ => (0, 10., 12.),
        };
        TextStyle {
            font,
            sz,
            leading,
            color: BLACK,
        }
    }

    pub fn space_after(self, kind: &str) -> f64 {
        match kind {
            "theorem" | "proof" => 5.,
            "ordered-item" | "unordered-item" | "entry" => 3.,
            "abstract" => 12.,
            "p" if self == Self::ArticleV1 => 5.,
            _ if self == Self::ArticleV1 => 0.,
            "title" => 10.,
            "byline" | "chapter" | "appendix" | "index" => 12.,
            "section" | "bibliography" => 8.,
            "subsection" | "subsubsection" => 6.,
            "caption" => 4.,
            _ => 0.,
        }
    }
}
