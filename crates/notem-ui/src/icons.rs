//! Font-independent line icons on the same 24px grid on all hosts.
use gpui::{PathBuilder, canvas, point, prelude::*, px, rgb};

/// Symbols for the editor toolbar and action menus. Pair each icon with an
/// accessible label on the surrounding button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Open,
    Save,
    More,
    Undo,
    Redo,
    Find,
    Previous,
    Next,
    Smaller,
    Larger,
    Fit,
    Menu,
    Close,
    Back,
    Check,
    Add,
    Chevron,
    Insert,
    Outline,
    Export,
    Tools,
    Documents,
}

type Stroke = &'static [(u8, u8)];

impl Icon {
    fn strokes(self) -> &'static [Stroke] {
        match self {
            Self::Open => &[
                &[(2, 19), (2, 5), (9, 5), (11, 8), (20, 8), (20, 11)],
                &[(2, 19), (6, 11), (22, 11), (19, 19), (2, 19)],
            ],
            Self::Save => &[
                &[(4, 4), (16, 4), (20, 8), (20, 20), (4, 20), (4, 4), (5, 4)],
                &[(8, 4), (8, 10), (15, 10), (15, 4)],
                &[(8, 20), (8, 14), (16, 14), (16, 20)],
            ],
            Self::More => &[
                &[(5, 11), (5, 14)],
                &[(12, 11), (12, 14)],
                &[(19, 11), (19, 14)],
            ],
            Self::Undo => &[
                &[(9, 5), (3, 11), (9, 17)],
                &[(4, 11), (15, 11), (18, 12), (20, 15), (20, 19)],
            ],
            Self::Redo => &[
                &[(15, 5), (21, 11), (15, 17)],
                &[(20, 11), (9, 11), (6, 12), (4, 15), (4, 19)],
            ],
            Self::Find => &[
                &[
                    (10, 3),
                    (13, 4),
                    (16, 7),
                    (17, 10),
                    (16, 13),
                    (13, 16),
                    (10, 17),
                    (7, 16),
                    (4, 13),
                    (3, 10),
                    (4, 7),
                    (7, 4),
                    (10, 3),
                    (11, 3),
                ],
                &[(15, 15), (21, 21)],
            ],
            Self::Previous => &[&[(15, 5), (8, 12), (15, 19)]],
            Self::Next | Self::Chevron => &[&[(9, 5), (16, 12), (9, 19)]],
            Self::Smaller => &[&[(4, 12), (20, 12)]],
            Self::Larger | Self::Add => &[&[(4, 12), (20, 12)], &[(12, 4), (12, 20)]],
            Self::Fit => &[
                &[(2, 4), (2, 20)],
                &[(22, 4), (22, 20)],
                &[(5, 12), (19, 12)],
                &[(9, 8), (5, 12), (9, 16)],
                &[(15, 8), (19, 12), (15, 16)],
            ],
            Self::Menu => &[
                &[(3, 6), (21, 6)],
                &[(3, 12), (21, 12)],
                &[(3, 18), (21, 18)],
            ],
            Self::Close => &[&[(5, 5), (19, 19)], &[(5, 19), (19, 5)]],
            Self::Back => &[&[(11, 4), (3, 12), (11, 20)], &[(4, 12), (21, 12)]],
            Self::Check => &[&[(3, 13), (9, 19), (21, 5)]],
            Self::Insert => &[
                &[
                    (9, 4),
                    (7, 4),
                    (6, 6),
                    (6, 10),
                    (4, 12),
                    (6, 14),
                    (6, 18),
                    (7, 20),
                    (9, 20),
                ],
                &[
                    (15, 4),
                    (17, 4),
                    (18, 6),
                    (18, 10),
                    (20, 12),
                    (18, 14),
                    (18, 18),
                    (17, 20),
                    (15, 20),
                ],
            ],
            Self::Outline => &[
                &[(3, 6), (6, 6)],
                &[(3, 12), (6, 12)],
                &[(3, 18), (6, 18)],
                &[(9, 6), (21, 6)],
                &[(9, 12), (21, 12)],
                &[(9, 18), (21, 18)],
            ],
            Self::Export => &[
                &[(12, 3), (12, 16)],
                &[(6, 10), (12, 16), (18, 10)],
                &[(4, 15), (4, 20), (20, 20), (20, 15)],
            ],
            Self::Tools => &[
                &[(3, 7), (21, 7)],
                &[(8, 3), (8, 11)],
                &[(3, 17), (21, 17)],
                &[(16, 13), (16, 21)],
            ],
            Self::Documents => &[
                &[(8, 3), (20, 3), (20, 17), (8, 17), (8, 3), (9, 3)],
                &[(4, 7), (4, 21), (16, 21)],
            ],
        }
    }

    /// Paint a 24 × 24 logical pixel glyph with a semantic RGB color.
    pub fn paint(self, color: u32) -> impl IntoElement {
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let mut path = PathBuilder::stroke(px(1.8));
                for stroke in self.strokes() {
                    for (i, &(x, y)) in stroke.iter().enumerate() {
                        let p = bounds.origin + point(px(x as f32), px(y as f32));
                        if i == 0 {
                            path.move_to(p)
                        } else {
                            path.line_to(p)
                        }
                    }
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, rgb(color));
                }
            },
        )
        .size(px(24.))
        .flex_none()
    }
}
