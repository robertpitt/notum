//! Font-independent line icons on the same 24px grid on all hosts.
use gpui::{PathBuilder, canvas, point, prelude::*, px, rgb};

#[path = "icon_paths.rs"]
mod paths;
pub use paths::Icon;

impl Icon {
    /// Paint a 22 × 22 logical pixel glyph with a semantic RGB color.
    pub fn paint(self, color: u32) -> impl IntoElement {
        self.sized(color, 22.)
    }

    /// Scale the path and stroke together, independently of the hit area.
    pub fn sized(self, color: u32, size: f32) -> impl IntoElement {
        let scale = size / 24.;
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let mut path = PathBuilder::stroke(px(1.8 * scale));
                for stroke in self.strokes() {
                    for (i, &(x, y)) in stroke.iter().enumerate() {
                        let p = bounds.origin + point(px(x as f32 * scale), px(y as f32 * scale));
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
        .size(px(size))
        .flex_none()
    }
}
