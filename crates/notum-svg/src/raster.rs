//! Native text pages reuse glyph geometry within one render. Unrecognised
//! structures take the ordinary resvg path in the caller.
mod prepare;

use prepare::{ART, OUTLINES, Page, RUN};
use resvg::{
    tiny_skia::{FillRule, Paint, Path, Pixmap, Transform},
    usvg::{self, Group, Node},
};
use std::{ops::Range, thread};

const MAX_LANES: usize = 6;
const CANVAS_BUDGET: usize = 32 << 20;
const MIN_COMMANDS_PER_LANE: usize = 96;
// Allow for subpixel coverage and resvg's layer padding.
const PADDING: f32 = 4.;

pub(super) fn workers() -> usize {
    thread::available_parallelism()
        .map_or(1, usize::from)
        .min(MAX_LANES)
}

pub(super) fn render(svg: &[u8], workers: usize) -> Option<Pixmap> {
    let page = Page::parse(svg)?;
    let size = page.tree.size().to_int_size();
    let ops = commands(&page)?;
    let mut pixels = Pixmap::new(size.width(), size.height())?;
    let bytes = pixels.data().len();
    // Match the CLI's 32 MiB canvas budget. One caller already owns the final
    // bitmap. Sparse or oversized pages stay on the calling thread.
    let lanes = workers
        .min(CANVAS_BUDGET / bytes)
        .min(ops.len() / MIN_COMMANDS_PER_LANE)
        .min(size.height() as usize)
        .max(1);
    if lanes == 1 || !parallel(&ops, &mut pixels, lanes) {
        paint(&ops, &mut pixels, 0..size.height() as usize);
    }
    Some(pixels)
}

struct Command<'a> {
    shape: Shape<'a>,
    transform: Transform,
    top: f32,
    bottom: f32,
}
enum Shape<'a> {
    Glyph(&'a Path, usvg::Color),
    Artwork(&'a Node),
}

fn commands(page: &Page) -> Option<Vec<Command<'_>>> {
    let root = page.tree.root();
    // usvg adds a group for a non-identity viewBox transform.
    let (body, ts) = match root.children() {
        [Node::Group(g)] if !g.should_isolate() => (g.as_ref(), g.transform()),
        _ => (root, Transform::identity()),
    };
    let (Node::Group(outlines), content) = body.children().split_first()? else {
        return None;
    };
    if outlines.id() != OUTLINES || outlines.children().len() != page.outlines.len() {
        return None;
    }
    let mut paths = Vec::with_capacity(page.outlines.len());
    for (node, name) in outlines.children().iter().zip(&page.outlines) {
        let Node::Path(p) = node else { return None };
        let bounds = p.data().bounds();
        if p.id() != name || bounds.width() == 0. || bounds.height() == 0. {
            return None;
        }
        paths.push(p.data());
    }
    let mut ops = Vec::with_capacity(page.glyphs.len() + content.len());
    let mut next = 0;
    for node in content {
        let Node::Group(group) = node else {
            return None;
        };
        if group.id().starts_with(ART) {
            let [Node::Path(anchor), art] = group.children() else {
                return None;
            };
            if anchor.is_visible() {
                return None;
            }
            let origin = node.abs_layer_bounding_box()?;
            let transform = ts.pre_translate(origin.x(), origin.y());
            // Undo exactly the translation resvg::render_node applies. If
            // floating point rounding would move the artwork, use full resvg.
            if transform.pre_translate(-origin.x(), -origin.y()) != ts {
                return None;
            }
            let bounds = art.abs_layer_bounding_box()?;
            ops.push(Command {
                shape: Shape::Artwork(node),
                transform,
                top: bounds.top(),
                bottom: bounds.bottom(),
            });
        } else {
            text(group, ts, &paths, page, &mut next, &mut ops)?;
        }
    }
    (next == page.runs.len()).then_some(ops)
}

fn text<'a>(
    group: &Group,
    parent: Transform,
    paths: &[&'a Path],
    page: &Page,
    next: &mut usize,
    ops: &mut Vec<Command<'a>>,
) -> Option<()> {
    if group.should_isolate() {
        return None;
    }
    let ts = parent.pre_concat(group.transform());
    for child in group.children() {
        match child {
            Node::Group(g) => text(g, ts, paths, page, next, ops)?,
            Node::Path(p) => {
                let idx = p.id().strip_prefix(RUN)?.parse::<usize>().ok()?;
                let fill = p.fill()?;
                if idx != *next
                    || !p.is_visible()
                    || p.stroke().is_some()
                    || fill.opacity().get() != 1.
                    || fill.rule() != usvg::FillRule::NonZero
                    || !p.rendering_mode().use_shape_antialiasing()
                {
                    return None;
                }
                let usvg::Paint::Color(color) = fill.paint() else {
                    return None;
                };
                *next += 1;
                for glyph in &page.glyphs[page.runs.get(idx)?.clone()] {
                    let path = paths[glyph.outline];
                    let transform = ts.pre_translate(glyph.x, glyph.y);
                    let bounds = path.bounds().transform(transform)?;
                    ops.push(Command {
                        shape: Shape::Glyph(path, *color),
                        transform,
                        top: bounds.top(),
                        bottom: bounds.bottom(),
                    });
                }
            }
            _ => return None,
        }
    }
    Some(())
}

fn paint(ops: &[Command<'_>], pix: &mut Pixmap, rows: Range<usize>) {
    let stride = pix.width() as usize * 4;
    pix.data_mut()[rows.start * stride..rows.end * stride].fill(255);
    let mut canvas = pix.as_mut();
    let mut paint = Paint::default();
    for op in ops {
        if op.bottom + PADDING < rows.start as f32 || op.top - PADDING > rows.end as f32 {
            continue;
        }
        match op.shape {
            Shape::Glyph(path, c) => {
                paint.set_color_rgba8(c.red, c.green, c.blue, 255);
                canvas.fill_path(path, &paint, FillRule::Winding, op.transform, None);
            }
            Shape::Artwork(node) => {
                resvg::render_node(node, op.transform, &mut canvas);
            }
        }
    }
}

// A shape that crosses a boundary is painted by both workers. Prefer a
// nearby gap in the text, especially if it avoids repeating a whole figure.
fn band_edges(ops: &[Command<'_>], height: usize, lanes: usize) -> Vec<usize> {
    let mut edges: Vec<_> = (0..=lanes).map(|i| height * i / lanes).collect();
    // Bound the row table to 64 KiB even for unusually tall viewports.
    if height >= 16_384 {
        return edges;
    }
    // Accumulate changes at the two ends of each interval, then a single
    // prefix sum gives the estimated duplication cost at each possible cut.
    let mut cost = vec![0_i32; height + 1];
    for op in ops {
        let weight = match op.shape {
            Shape::Glyph(..) => 1,
            Shape::Artwork(_) => 64,
        };
        let start = ((op.top - PADDING).ceil() as usize).min(height);
        let end = ((op.bottom + PADDING + 1.) as usize).min(height);
        cost[start] += weight;
        cost[end] -= weight;
    }
    for y in 1..height {
        cost[y] += cost[y - 1];
    }
    // Limit shifts to a third of a band so adjacent cuts stay in order.
    let radius = height / lanes / 3;
    for edge in &mut edges[1..lanes] {
        let middle = *edge;
        *edge = (middle - radius..=middle + radius)
            .min_by_key(|&y| (cost[y], middle.abs_diff(y)))
            .unwrap_or(middle);
    }
    edges
}

// Keep absolute device coordinates, antialiasing and the original clip on
// every worker. Translating a glyph to a band-local origin changes rounding.
// Only the assigned rows are read, in the original SVG painter's order.
fn parallel(ops: &[Command<'_>], pix: &mut Pixmap, lanes: usize) -> bool {
    let w = pix.width();
    let h = pix.height();
    let stride = w as usize * 4;
    let edges = band_edges(ops, h as usize, lanes);
    thread::scope(|scope| {
        let mut handles = Vec::with_capacity(lanes - 1);
        for i in 0..lanes - 1 {
            let rows = edges[i]..edges[i + 1];
            let job = thread::Builder::new().spawn_scoped(scope, move || {
                let mut buffer = Pixmap::new(w, h)?;
                paint(ops, &mut buffer, rows.clone());
                Some((buffer, rows.start * stride..rows.end * stride))
            });
            let Ok(handle) = job else { return false };
            handles.push(handle);
        }
        paint(ops, pix, edges[lanes - 1]..h as usize);
        for h in handles {
            let Ok(Some((buffer, range))) = h.join() else {
                return false;
            };
            pix.data_mut()[range.clone()].copy_from_slice(&buffer.data()[range]);
        }
        true
    })
}

#[cfg(test)]
mod tests;
