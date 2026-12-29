//! Native text pages reuse glyph geometry within one render. Unrecognised
//! structures take the ordinary resvg path in the caller.
#[cfg(not(feature = "raster-images"))]
pub(super) mod cached;
mod glyph;
mod placed;
mod png;
pub use placed::Raster;
mod prepare;
mod text;
pub use text::links::{InternalLink, anchor_position, internal_links};
mod vector;

use prepare::Page;
use resvg::{
    tiny_skia::{FillRule, Paint, Path, Pixmap, Transform},
    usvg::{self, Node},
};
use std::{ops::Range, thread};

const MAX_LANES: usize = 8;
const CANVAS_BUDGET: usize = 32 << 20;
const MIN_COMMANDS_PER_LANE: usize = 96;
// tiny-skia switches to different clipping and sampling at 8192 pixels.
const MAX_AA_COORD: u32 = 8191;

pub(super) fn workers() -> usize {
    thread::available_parallelism()
        .map_or(1, usize::from)
        .min(MAX_LANES)
}

pub(super) fn render(svg: &[u8], workers: usize) -> Option<Pixmap> {
    let xml = prepare::document(svg)?;
    let page = Page::parse(&xml, workers)?;
    let size = page.tree.size().to_int_size();
    let ops = page.commands()?;
    draw(size, &ops, workers)
}

#[cfg(feature = "raster-images")]
mod preview;
#[cfg(feature = "raster-images")]
pub use preview::PreviewFrame;

fn draw(size: resvg::tiny_skia::IntSize, ops: &[Command<'_>], workers: usize) -> Option<Pixmap> {
    let mut pixels = Pixmap::new(size.width(), size.height())?;
    let bytes = pixels.data().len();
    // Match the CLI's 32 MiB canvas budget. One caller already owns the final
    // bitmap. Sparse or oversized pages stay on the calling thread.
    let lanes = workers
        .min(CANVAS_BUDGET / bytes)
        .min(ops.len() / MIN_COMMANDS_PER_LANE)
        .min(size.height() as usize)
        .max(1);
    if lanes == 1 || !parallel(ops, &mut pixels, lanes) {
        paint(ops, &mut pixels, 0..size.height() as usize)?;
    }
    Some(pixels)
}

struct Command<'a> {
    shape: Shape<'a>,
    transform: Transform,
    rows: Range<usize>,
}
impl<'a> Command<'a> {
    fn glyph(path: &'a Path, color: usvg::Color, transform: Transform) -> Option<Self> {
        let bounds = path.bounds().transform(transform)?;
        // A plain fill needs only one extra row for antialiasing.
        Some(Self {
            shape: Shape::Glyph(path, color),
            transform,
            rows: (bounds.top() - 1.) as usize..(bounds.bottom() + 1.).ceil() as usize,
        })
    }
}

enum Shape<'a> {
    Glyph(&'a Path, usvg::Color),
    Artwork(&'a Node),
    Element(placed::Element),
}

fn paint(ops: &[Command<'_>], pix: &mut Pixmap, rows: Range<usize>) -> Option<()> {
    let stride = pix.width() as usize * 4;
    pix.data_mut()[rows.start * stride..rows.end * stride].fill(255);
    let mut canvas = pix.as_mut();
    let mut paint = Paint::default();
    for op in ops {
        if op.rows.end <= rows.start || op.rows.start >= rows.end {
            continue;
        }
        match op.shape {
            Shape::Glyph(path, c) => {
                if glyph::draw(&mut canvas, path, op.transform, c).is_none() {
                    paint.set_color_rgba8(c.red, c.green, c.blue, 255);
                    canvas.fill_path(path, &paint, FillRule::Winding, op.transform, None);
                }
            }
            Shape::Element(ref e) => e.paint(op.transform, &mut canvas)?,
            Shape::Artwork(node) => {
                if vector::draw(node, op.transform, &mut canvas).is_none() {
                    #[cfg(feature = "raster-images")]
                    resvg::render_node(node, op.transform, &mut canvas);
                    #[cfg(not(feature = "raster-images"))]
                    cached::artwork(node, op.transform, &mut canvas)?;
                }
            }
        }
    }
    Some(())
}

// Equal-height bands leave workers waiting on dense text and can paint a
// whole figure twice. Charge each band for every command it intersects.
// For rows a..b that is work[b].started minus work[a].finished.
#[derive(Clone, Copy, Default)]
struct Work {
    started: usize,
    finished: usize,
}

fn band_edges(ops: &[Command<'_>], height: usize, lanes: usize) -> Vec<usize> {
    // Bound the table even for unusually tall viewports.
    if height >= 16_384 {
        return (0..=lanes).map(|i| height * i / lanes).collect();
    }
    let mut work = vec![Work::default(); height + 1];
    for op in ops {
        let start = op.rows.start;
        let end = op.rows.end.min(height);
        if start >= end {
            continue;
        }
        // The pixel height of a figure is a cheap estimate of its cost
        // in glyphs. We never need to walk the artwork tree to schedule it.
        let cost = match op.shape {
            Shape::Glyph(..) => 1,
            Shape::Artwork(_) | Shape::Element(_) => end - start,
        };
        work[start + 1].started += cost;
        work[end].finished += cost;
    }
    for y in 1..=height {
        work[y].started += work[y - 1].started;
        work[y].finished += work[y - 1].finished;
    }

    // Find the smallest load limit that covers the whole page. For a
    // fixed limit, extend each band as far up the page as it can go.
    // A shorter band can only leave more work for the remaining lanes.
    let mut edges = Vec::with_capacity(lanes + 1);
    let mut low = work[height].started / lanes;
    let mut high = work[height].started;
    loop {
        let limit = low + (high - low) / 2;
        let mut end = height;
        edges.clear();
        edges.push(end);
        for _ in 0..lanes {
            let target = work[end].started.saturating_sub(limit);
            let start = work.partition_point(|row| row.finished < target);
            if start >= end {
                break;
            }
            edges.push(start);
            end = start;
            if end == 0 {
                break;
            }
        }
        if end != 0 {
            low = limit + 1;
        } else if low == limit {
            edges.reverse();
            return edges;
        } else {
            high = limit;
        }
    }
}

// Keep absolute device coordinates, antialiasing and the original clip on
// every worker. Translating a glyph to a band-local origin changes rounding.
// Only the assigned rows are read, in the original SVG painter's order.
fn parallel(ops: &[Command<'_>], pix: &mut Pixmap, lanes: usize) -> bool {
    let w = pix.width();
    let h = pix.height();
    let stride = w as usize * 4;
    let edges = band_edges(ops, h as usize, lanes);
    let lanes = edges.len() - 1;
    thread::scope(|scope| {
        let mut handles = Vec::with_capacity(lanes - 1);
        for i in 0..lanes - 1 {
            let rows = edges[i]..edges[i + 1];
            let job = thread::Builder::new().spawn_scoped(scope, move || {
                let mut buffer = Pixmap::new(w, h)?;
                paint(ops, &mut buffer, rows.clone())?;
                Some((buffer, rows.start * stride..rows.end * stride))
            });
            let Ok(handle) = job else { return false };
            handles.push(handle);
        }
        if paint(ops, pix, edges[lanes - 1]..h as usize).is_none() {
            return false;
        }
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
