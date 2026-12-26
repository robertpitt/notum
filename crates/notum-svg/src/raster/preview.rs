//! One page's geometry, paired with the bitmap already held by the editor.
use super::{Command, draw, paint, prepare, workers};
use resvg::{
    tiny_skia::{IntSize, Pixmap, Transform},
    usvg::roxmltree::{Document, Node},
};
use std::{collections::HashMap, ops::Range, sync::Arc};

struct Layer {
    artwork: bool,
    xml: Range<usize>,
    rows: Range<usize>,
}

/// Describes a generated SVG preview without retaining another bitmap.
pub struct PreviewFrame {
    svg: Arc<String>,
    size: IntSize,
    header: Range<usize>,
    paths: HashMap<String, Range<usize>>,
    layers: Vec<Layer>,
}

impl PreviewFrame {
    fn new(svg: &Arc<String>, size: IntSize, xml: &Document<'_>) -> Option<Self> {
        let metadata = xml.root_element().first_element_child()?;
        let defs = metadata.next_sibling_element()?;
        let mut paths = HashMap::new();
        for path in defs.children().filter(Node::is_element) {
            paths.insert(path.attribute("id")?.to_owned(), path.range());
        }
        Some(Self {
            svg: svg.clone(),
            size,
            header: 0..metadata.range().start,
            paths,
            layers: Vec::new(),
        })
    }

    fn record(&mut self, group: Node<'_, '_>, ops: &[Command<'_>]) {
        let mut rows = self.size.height() as usize..0;
        for op in ops {
            rows.start = rows.start.min(op.rows.start);
            rows.end = rows.end.max(op.rows.end);
        }
        self.layers.push(Layer {
            artwork: ops
                .iter()
                .any(|op| matches!(op.shape, super::Shape::Artwork(_))),
            xml: group.range(),
            rows,
        });
    }

    fn damage(&self, old: &Self) -> Option<Range<usize>> {
        if self.size != old.size
            || self.svg[self.header.clone()] != old.svg[old.header.clone()]
            || self.layers.len() != old.layers.len()
        {
            return None;
        }
        // All uses were validated against their own page. Adding or removing
        // an unused definition is harmless, changing a shared outline is not.
        for (id, path) in &self.paths {
            if let Some(previous) = old.paths.get(id)
                && self.svg[path.clone()] != old.svg[previous.clone()]
            {
                return None;
            }
        }
        let height = self.size.height() as usize;
        let mut rows = height..0;
        for (a, b) in self.layers.iter().zip(&old.layers) {
            if self.svg[a.xml.clone()] != old.svg[b.xml.clone()] {
                // A changed figure can also modify paths referenced by another layer.
                if a.artwork || b.artwork {
                    return None;
                }
                rows.start = rows.start.min(a.rows.start).min(b.rows.start);
                rows.end = rows.end.max(a.rows.end).max(b.rows.end).min(height);
            }
        }
        rows.start = rows.start.min(rows.end);
        // A broad reflow is faster through the parallel whole-page renderer.
        (rows.len() < height / 3).then_some(rows)
    }

    /// Draw a generated Notum page at the editor's exact device dimensions.
    /// Supply the previous frame with its matching BGRA bytes to reuse clean
    /// rows. Unsupported pages return None for whole-page GPUI fallback.
    pub fn render_bgra(
        svg: &Arc<String>,
        width: u32,
        height: u32,
        previous: Option<(&Self, &[u8])>,
    ) -> Option<(Self, Vec<u8>)> {
        if width > 4096 || height > 4096 {
            return None;
        }
        let size = IntSize::from_wh(width, height)?;
        let workers = workers();
        let xml = prepare::document(svg.as_bytes())?;
        let page = prepare::Page::parse(&xml, workers)?;
        let original = page.tree.size();
        let scale = Transform::from_scale(
            width as f32 / original.width(),
            height as f32 / original.height(),
        );
        let mut frame = Self::new(svg, size, &xml)?;
        let ops = page.scaled_commands(scale, |group, ops| frame.record(group, ops))?;
        let stride = width as usize * 4;
        let len = stride * height as usize;
        let reuse = previous
            .filter(|(_, bytes)| bytes.len() == len)
            .and_then(|(old, bytes)| Some((frame.damage(old)?, bytes)));
        let (mut pixels, dirty) = if let Some((rows, bytes)) = reuse {
            let mut out = Pixmap::new(width, height)?;
            if !rows.is_empty() {
                paint(&ops, &mut out, rows.clone())?;
            }
            // Painting an overlapping layer can touch pixels outside the
            // band. Restore both clean regions after rendering in page space.
            let dirty = rows.start * stride..rows.end * stride;
            let mut out = out.take();
            out[..dirty.start].copy_from_slice(&bytes[..dirty.start]);
            out[dirty.end..].copy_from_slice(&bytes[dirty.end..]);
            (out, dirty)
        } else {
            (draw(size, &ops, workers)?.take(), 0..len)
        };
        for pixel in pixels[dirty].as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        Some((frame, pixels))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artwork_referenced_far_outside_its_bounds_forces_full_repaint() {
        let svg = Arc::new(r##"<svg xmlns="http://www.w3.org/2000/svg" width="160pt" height="120pt" viewBox="0 0 160 120">
            <metadata>{}</metadata><defs><path id="f0-1" d="M0 0L15 7L8 12Z"/></defs>
            <rect width="100%" height="100%" fill="white"/>
            <g transform="translate(1 2)"><path id="figure" d="M0 0L10 8L4 9Z"/></g>
            <g transform="translate(15 90)"><use href="#figure"/></g>
            <g><use href="#f0-1" x="35" y="35"/></g></svg>"##.to_owned());
        let edited = Arc::new(svg.replace("L4 9", "L2 14"));
        let (old, bytes) = PreviewFrame::render_bgra(&svg, 400, 300, None).unwrap();
        let (new, pixels) =
            PreviewFrame::render_bgra(&edited, 400, 300, Some((&old, &bytes))).unwrap();
        assert!(new.damage(&old).is_none());
        let distant = 220 * 400 * 4;
        assert!(pixels[distant..] != bytes[distant..]);
        assert!(
            pixels
                == PreviewFrame::render_bgra(&edited, 400, 300, None)
                    .unwrap()
                    .1
        );
    }

    #[test]
    fn edit_and_undo_restore_both_sides_of_an_overlapping_figure() {
        let original = Arc::new(r##"<svg xmlns="http://www.w3.org/2000/svg" width="160pt" height="120pt" viewBox="0 0 160 120">
            <metadata>{}</metadata><defs><path id="f0-1" d="M0 0L15 7L8 12Z"/></defs>
            <rect width="100%" height="100%" fill="white"/>
            <g transform="translate(1 2)"><rect width="155" height="100" fill="#776655" fill-opacity=".4"/></g>
            <g fill="#135724"><use href="#f0-1" x="3" y="20"/></g>
            <g><use href="#f0-1" x="35" y="85"/></g></svg>"##.to_owned());
        let moved = Arc::new(original.replace("y=\"20\"", "y=\"32\""));
        let outline = Arc::new(original.replace("L8 12", "L10 15"));
        let figure = Arc::new(original.replace("#776655", "#557799"));
        fn draw(
            svg: &Arc<String>,
            previous: Option<(&PreviewFrame, &[u8])>,
        ) -> (PreviewFrame, Vec<u8>) {
            PreviewFrame::render_bgra(svg, 400, 300, previous).unwrap()
        }
        let (mut frame, mut bytes) = draw(&original, None);
        for (svg, reuse) in [
            (&moved, true),
            (&original, true),
            (&outline, false),
            (&original, false),
            (&figure, false),
        ] {
            let (next, pixels) = draw(svg, Some((&frame, &bytes)));
            assert_eq!(next.damage(&frame).is_some(), reuse);
            assert!(pixels != bytes);
            assert!(pixels == draw(svg, None).1);
            frame = next;
            bytes = pixels;
        }
    }
}
