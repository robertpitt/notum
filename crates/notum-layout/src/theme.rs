//! Base typography underneath the resolved theme roles.
use super::article::{self, TextStyle};

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub(super) enum Theme {
    #[default]
    Article,
    Book,
    Slides,
}

const BLACK: &str = "#000000";

impl Theme {
    pub fn from_paper(paper: &super::Paper) -> Self {
        if paper.template == "slides" {
            Self::Slides
        } else if paper.is_book() {
            Self::Book
        } else {
            Self::Article
        }
    }

    pub fn ink(self) -> &'static str {
        match self {
            Self::Book => BLACK,
            Self::Article | Self::Slides => article::INK,
        }
    }

    pub fn accent(self) -> &'static str {
        match self {
            Self::Book => BLACK,
            Self::Article | Self::Slides => article::TEAL,
        }
    }

    pub fn style(self, kind: &str) -> TextStyle {
        if self != Self::Book {
            let mut style = article::style(kind);
            // List items and captions have no independent manuscript role.
            if self == Self::Slides {
                (style.sz, style.leading) = match kind {
                    "ordered-item" | "unordered-item" => (18., 25.),
                    "caption" => (14., 18.),
                    _ => (style.sz, style.leading),
                };
            }
            return style;
        }
        let (font, leading) = match kind {
            "title" => (0, 22.),
            "byline" => (0, 15.),
            "abstract" | "caption" | "entry" => (0, 11.),
            "chapter" | "appendix" | "index" => (1, 22.),
            "section" | "bibliography" => (1, 18.),
            "subsection" => (1, 15.),
            "subsubsection" => (1, 12.),
            "table-head" => (1, 11.),
            "cell" => (0, 11.),
            "margin" | "note" | "footnote" => (0, 10.),
            _ => (0, 12.),
        };
        TextStyle {
            font,
            sz: notum_parser::text_size_pt(kind, true),
            leading,
            color: BLACK,
        }
    }

    pub fn space_after(self, kind: &str) -> f64 {
        match kind {
            "theorem" | "proof" => 5.,
            "ordered-item" | "unordered-item" | "entry" => 3.,
            "abstract" => 12.,
            "p" if self != Self::Book => 5.,
            _ if self != Self::Book => 0.,
            "title" => 10.,
            "byline" | "chapter" | "appendix" | "index" => 12.,
            "section" | "bibliography" => 8.,
            "subsection" | "subsubsection" => 6.,
            "caption" => 4.,
            _ => 0.,
        }
    }
}
