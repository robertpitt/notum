//! Scan small, opaque outlines on the same 4×4 sample grid as tiny-skia.
//! The common case needs a handful of crossings per row. Keeping them on the
//! stack avoids building an edge list and a blending pipeline for every letter.
//! The fixed-point and coverage rules follow tiny-skia 0.12 (see NOTICE.txt).
use resvg::{
    tiny_skia::{Path, PixmapMut, Point, Transform},
    usvg::Color,
};
use tiny_skia_path::{PathVerb, path_geometry};

// These caps bound both stack use and the range of the fixed-point arithmetic.
const MAX_SIDE: usize = 24;
const MAX_POINTS: usize = 160;
const SAMPLES: usize = 4;

/// Returning None always leaves the destination untouched for fill_path.
pub(super) fn draw(canvas: &mut PixmapMut<'_>, path: &Path, ts: Transform, c: Color) -> Option<()> {
    if canvas.width() > super::MAX_AA_COORD
        || canvas.height() > super::MAX_AA_COORD
        || !ts.is_scale_translate()
        || path.points().len() > MAX_POINTS
    {
        return None;
    }
    let bounds = path.bounds().transform(ts)?;
    if bounds.left() < 0.
        || bounds.right() > canvas.width() as f32
        || bounds.top() < 0.
        || bounds.bottom() > canvas.height() as f32
        || bounds.width() < 0.1
        || bounds.height() < 0.1
    {
        return None;
    }
    let left = bounds.left() as usize;
    let top = bounds.top() as usize;
    let w = bounds.right().ceil() as usize - left;
    let h = bounds.bottom().ceil() as usize - top;
    if w > MAX_SIDE || h > MAX_SIDE {
        return None;
    }

    let mut crossings = [Scan::default(); MAX_SIDE * SAMPLES];
    let rows = &mut crossings[..h * SAMPLES];
    scan(path, ts, left, top, rows)?;

    // A full pixel accumulates 64 + 64 + 64 + 63. Partial spans always
    // contribute 16 per sample, including on the fourth subrow.
    let mut mask = [[0u8; MAX_SIDE]; MAX_SIDE];
    for (samples, row) in rows.as_chunks::<SAMPLES>().0.iter().zip(&mut mask) {
        for (sample, full) in samples.iter().zip([64, 64, 64, 63]) {
            sample.coverage(&mut row[..w], full)?;
        }
    }

    // Preserve the low-precision pipeline's rounding for each RGBA byte.
    let stride = canvas.width() as usize;
    let pixels = canvas.data_mut().as_chunks_mut::<4>().0;
    let src = [c.red, c.green, c.blue, 255];
    for (row, coverage) in pixels[top * stride..]
        .chunks_exact_mut(stride)
        .zip(&mask[..h])
    {
        for (px, &alpha) in row[left..left + w].iter_mut().zip(coverage) {
            if alpha != 0 {
                let a = u16::from(alpha);
                for (channel, color) in px.iter_mut().zip(src) {
                    *channel =
                        ((u16::from(*channel) * (255 - a) + u16::from(color) * a + 255) >> 8) as u8;
                }
            }
        }
    }
    Some(())
}

fn scan(path: &Path, ts: Transform, left: usize, top: usize, rows: &mut [Scan]) -> Option<()> {
    let mut points = [Point::zero(); MAX_POINTS];
    let pts = &mut points[..path.points().len()];
    pts.copy_from_slice(path.points());
    ts.map_points(pts);
    // Round in absolute device coordinates before subtracting the origin.
    // Moving the transform itself changes the last bits at fractional origins.
    let fixed = |p: Point| Fixed {
        x: (p.x * 256.) as i32 - (left as i32 * 256),
        y: (p.y * 256.) as i32 - (top as i32 * 256),
    };
    let mut pos = 0;
    let mut start = None;
    let mut last = Fixed::default();
    for verb in path.verbs() {
        match verb {
            PathVerb::Move => {
                if start.is_some() {
                    return None;
                }
                last = fixed(pts[pos]);
                pos += 1;
                start = Some(last);
            }
            PathVerb::Close => {
                line(rows, last, start.take()?)?;
            }
            PathVerb::Line => {
                let next = fixed(pts[pos]);
                pos += 1;
                line(rows, last, next)?;
                last = next;
            }
            PathVerb::Cubic => {
                // Use the same derivative roots as tiny-skia. Only cubics
                // without interior Y extrema can be marched in one direction.
                let (a, b, c, d) = (pts[pos - 1].y, pts[pos].y, pts[pos + 1].y, pts[pos + 2].y);
                if path_geometry::find_unit_quad_roots(
                    d - a + 3. * (b - c),
                    2. * (a - b - b + c),
                    b - a,
                    &mut path_geometry::new_t_values(),
                ) != 0
                {
                    return None;
                }
                let next = fixed(pts[pos + 2]);
                cubic(rows, last, fixed(pts[pos]), fixed(pts[pos + 1]), next)?;
                last = next;
                pos += 3;
            }
            PathVerb::Quad => return None,
        }
    }
    start.is_none().then_some(())
}

// Each subrow stores the sorted 16.16 X crossings with the direction in
// the low bit. Sorting before rounding preserves the nonzero winding rule.
#[derive(Clone, Copy, Default)]
struct Scan {
    events: [i32; 12],
    len: usize,
}

impl Scan {
    fn add(&mut self, x: i32, up: bool) -> Option<()> {
        let value = x * 2 + i32::from(up);
        let mut i = self.len;
        if i == self.events.len() {
            return None;
        }
        while i > 0 && self.events[i - 1] > value {
            self.events[i] = self.events[i - 1];
            i -= 1;
        }
        self.events[i] = value;
        self.len += 1;
        Some(())
    }

    fn coverage(&self, mask: &mut [u8], full: u8) -> Option<()> {
        let mut winding = 0;
        let mut start = 0;
        let mut prev = -1;
        for &event in &self.events[..self.len] {
            let position = event >> 1;
            let x = ((position + 0x8000) >> 16) as usize;
            // Leave ambiguous coincident edges and curve overshoot to the
            // general edge walker. Both can affect the end of an AA span.
            if x > mask.len() * SAMPLES || (self.len > 2 && position == prev) {
                return None;
            }
            prev = position;
            if winding == 0 {
                start = x;
            }
            winding += if event & 1 == 0 { 1 } else { -1 };
            if winding == 0 && x > start {
                let mut i = start;
                while i < x {
                    let pixel = i / SAMPLES;
                    let next = x.min((pixel + 1) * SAMPLES);
                    let a = if next - i == SAMPLES {
                        full
                    } else {
                        ((next - i) * 16) as u8
                    };
                    mask[pixel] = mask[pixel].saturating_add(a);
                    i = next;
                }
            }
        }
        (winding == 0).then_some(())
    }
}

// 26.6 coordinates on the supersampled grid (256 units per device pixel).
#[derive(Clone, Copy, Default)]
struct Fixed {
    x: i32,
    y: i32,
}

fn line(rows: &mut [Scan], a: Fixed, b: Fixed) -> Option<()> {
    if a.y > b.y {
        edge(rows, b, a, true)
    } else {
        edge(rows, a, b, false)
    }
}

// Each edge covers a half-open range of subrows. Evaluate X at the first
// sample centre, then step by the 16.16 slope of the segment.
fn edge(rows: &mut [Scan], a: Fixed, b: Fixed, up: bool) -> Option<()> {
    let top = (a.y + 32) >> 6;
    let end = (b.y + 32) >> 6;
    if top == end {
        return Some(());
    }
    let slope = ((b.x - a.x) << 16) / (b.y - a.y);
    let offset = (top << 6) + 32 - a.y;
    let dx = (i64::from(slope) * i64::from(offset)) >> 16;
    let mut x = (a.x + dx as i32) << 10;
    for row in rows.get_mut(top as usize..end as usize)? {
        row.add(x, up)?;
        x += slope;
    }
    Some(())
}

// Approximate deviations at t=1/3 and 2/3 using tiny-skia's 19/512
// approximation to 1/27. This decides how many chords make up the curve.
fn deviation(a: i32, b: i32, c: i32, d: i32) -> i32 {
    let l = ((8 * a - 15 * b + 6 * c + d) * 19) >> 9;
    let r = ((a + 6 * b - 15 * c + 8 * d) * 19) >> 9;
    l.abs().max(r.abs())
}

// Forward differences for one component of a cubic. Each step advances
// position and its first two differences using only additions and shifts.
struct Axis {
    pos: i32,
    first: i32,
    second: i32,
    third: i32,
}

impl Axis {
    fn new(a: i32, b: i32, c: i32, d: i32, shift: u32) -> Self {
        let scale = 6.max(10 - shift);
        let linear = (3 * (b - a)) << scale;
        let quadratic = (3 * (a - 2 * b + c)) << scale;
        let cubic = (d + 3 * (b - c) - a) << scale;
        let third = (3 * cubic) >> (shift - 1);
        Self {
            pos: a << 10,
            first: linear + (quadratic >> shift) + (cubic >> (2 * shift)),
            second: 2 * quadratic + third,
            third,
        }
    }

    fn step(&mut self, shift: u32) {
        self.pos += self.first >> shift.saturating_sub(4);
        self.first += self.second >> shift;
        self.second += self.third;
    }
}

fn cubic(rows: &mut [Scan], a: Fixed, b: Fixed, c: Fixed, d: Fixed) -> Option<()> {
    if (a.y + 32) >> 6 == (d.y + 32) >> 6 {
        return Some(());
    }
    let up = a.y > d.y;
    let (a, b, c, d) = if up { (d, c, b, a) } else { (a, b, c, d) };
    let dx = deviation(a.x, b.x, c.x, d.x);
    let dy = deviation(a.y, b.y, c.y, d.y);
    let dist = (dx.max(dy) + dx.min(dy) / 2 + 16) >> 5;
    let shift = (((32 - dist.leading_zeros()) >> 1) + 1).min(6);
    let mut x = Axis::new(a.x, b.x, c.x, d.x, shift);
    let mut y = Axis::new(a.y, b.y, c.y, d.y, shift);
    let mut prev = a;
    for _ in 1..1 << shift {
        // Pin the accumulator itself before quantising. Near a horizontal
        // tangent a negative step can be smaller than one 26.6 unit.
        let old_y = y.pos;
        x.step(shift);
        y.step(shift);
        y.pos = y.pos.max(old_y);
        let next = Fixed {
            x: x.pos >> 10,
            y: y.pos >> 10,
        };
        edge(rows, prev, next, up)?;
        prev = next;
    }
    if prev.y > d.y {
        return None;
    }
    edge(rows, prev, d, up)
}
