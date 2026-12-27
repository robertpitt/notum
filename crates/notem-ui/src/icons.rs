//! Font-independent line icons on the same 24px grid on all hosts.
use gpui::{PathBuilder, canvas, point, prelude::*, px, rgb};

#[path = "icon_paths.rs"]
mod paths;
pub use paths::Icon;

impl Icon {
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
