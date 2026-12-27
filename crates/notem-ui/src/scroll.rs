//! A monotone cubic Hermite curve between scroll offsets in pixels.
//! Invert the same curve when the preview leads, so changing direction
//! or switching between panes does not change the correspondence.

use notum_session::SourceLocation;

/// A line can span many printed rows and a drawing can span many lines.
/// Compute both limits on the compiler worker, before any scroll events.
#[derive(Clone, Copy)]
#[cfg_attr(target_family = "wasm", derive(serde::Serialize, serde::Deserialize))]
pub struct Marker {
    pub line: usize,
    pub page: usize,
    pub y: f64,
}

/// Build anchors in reading order, excluding out-of-order references.
pub fn markers(source: &str, rows: &[SourceLocation]) -> Vec<Marker> {
    let mut starts = vec![0];
    starts.extend(source.match_indices('\n').map(|(i, _)| i + 1));
    let line = |at| starts.partition_point(|&n| n <= at) - 1;
    let mut points = Vec::with_capacity(rows.len() * 2);
    for row in rows {
        let Some(page) = row.page.checked_sub(1) else {
            continue;
        };
        let first = line(row.span.start);
        let last = line(row.span.end.saturating_sub(1).max(row.span.start));
        let y = row.y.clamp(0., 1.);
        let end = (row.y + row.height).clamp(y, 1.);
        if first == last {
            points.push(Marker {
                line: first,
                page,
                y: (y + end) * 0.5,
            });
        } else {
            points.push(Marker {
                line: first,
                page,
                y,
            });
            points.push(Marker {
                line: last,
                page,
                y: end,
            });
        }
    }
    points.sort_by_key(|p| p.line);
    // A bibliography may print near the end despite being declared at
    // the beginning. Keep the longest run in reading order, so these
    // outliers cannot send the preview backwards or skip most pages.
    let mut tails: Vec<usize> = vec![];
    let mut parent = vec![None; points.len()];
    for (i, p) in points.iter().enumerate() {
        let j = tails.partition_point(|&k| (points[k].page, points[k].y) <= (p.page, p.y));
        if j > 0 {
            parent[i] = Some(tails[j - 1]);
        }
        if j == tails.len() {
            tails.push(i);
        } else {
            tails[j] = i;
        }
    }
    let mut ordered = Vec::with_capacity(tails.len());
    let mut next = tails.last().copied();
    while let Some(i) = next {
        ordered.push(points[i]);
        next = parent[i];
    }
    ordered.reverse();
    ordered
}

#[derive(Clone, Copy, Debug)]
struct Knot {
    x: f64,
    y: f64,
    slope: f64,
}

/// Continuous, reversible mapping between editor and page coordinates.
pub struct ScrollCurve(Vec<Knot>);

impl ScrollCurve {
    /// Build from ordered anchors and positive extents. The spacing groups
    /// nearby points to avoid abrupt changes in scroll velocity.
    pub fn new(
        points: impl Iterator<Item = (f64, f64)>,
        width: f64,
        height: f64,
        spacing: f64,
    ) -> Self {
        let mut knots = vec![Knot {
            x: 0.,
            y: 0.,
            slope: 0.,
        }];
        // Group nearby lines in both panes. Sub-line changes in measured
        // typesetting should not force abrupt changes of scroll velocity.
        let gap = spacing.min(width / 4.).min(height / 4.);
        let mut group = (0., 0., 0.);
        for (x, y) in points {
            if x < gap || y < gap || x > width - gap || y > height - gap {
                continue;
            }
            if group.2 > 0. && x - group.0 / group.2 >= gap && y - group.1 / group.2 >= gap {
                knots.push(Knot {
                    x: group.0 / group.2,
                    y: group.1 / group.2,
                    slope: 0.,
                });
                group = (0., 0., 0.);
            }
            group.0 += x;
            group.1 += y;
            group.2 += 1.;
        }
        if group.2 > 0. {
            knots.push(Knot {
                x: group.0 / group.2,
                y: group.1 / group.2,
                slope: 0.,
            });
        }
        knots.push(Knot {
            x: width,
            y: height,
            slope: 0.,
        });
        // Harmonic means keep tangents positive and no more than twice
        // either neighbouring secant. No overshoot, even for a large figure.
        let mut previous = 0.;
        for i in 1..knots.len() {
            let rate = (knots[i].y - knots[i - 1].y) / (knots[i].x - knots[i - 1].x);
            knots[i - 1].slope = if i == 1 {
                rate
            } else {
                2. * previous * rate / (previous + rate)
            };
            previous = rate;
        }
        knots.last_mut().unwrap().slope = previous;
        Self(knots)
    }

    fn segment(&self, before: impl Fn(&Knot) -> bool) -> (Knot, Knot) {
        let i = self.0.partition_point(before).clamp(1, self.0.len() - 1);
        (self.0[i - 1], self.0[i])
    }

    fn evaluate(a: Knot, b: Knot, t: f64) -> f64 {
        let u = 1. - t;
        a.y + (b.y - a.y) * t * t * (1. + 2. * u)
            + (b.x - a.x) * t * u * (a.slope * u - b.slope * t)
    }

    /// Convert a source position to a preview position.
    pub fn preview(&self, x: f64) -> f64 {
        let (a, b) = self.segment(|p| p.x < x);
        Self::evaluate(a, b, ((x - a.x) / (b.x - a.x)).clamp(0., 1.))
    }

    /// Convert a preview position to a source position.
    pub fn source(&self, y: f64) -> f64 {
        let (a, b) = self.segment(|p| p.y < y);
        if y <= a.y {
            return a.x;
        }
        if y >= b.y {
            return b.x;
        }
        let (mut lo, mut hi) = (0., 1.);
        for _ in 0..36 {
            let t = (lo + hi) * 0.5;
            if Self::evaluate(a, b, t) < y {
                lo = t;
            } else {
                hi = t;
            }
        }
        a.x + (b.x - a.x) * (lo + hi) * 0.5
    }
}

#[cfg(test)]
mod tests {
    use super::ScrollCurve as Curve;
    #[test]
    fn dense_drawing_and_tall_figure_have_continuous_reversible_motion() {
        let c = Curve::new(
            [
                (0., 0.),
                (120., 280.),
                (135., 281.),
                (900., 380.),
                (995., 1140.),
            ]
            .into_iter(),
            1300.,
            1500.,
            36.,
        );
        assert!(c.preview(600.) - c.preview(500.) < 25.);
        assert!(c.preview(980.) - c.preview(930.) > 200.);
        assert_eq!(c.preview(-1.), 0.);
        assert_eq!(c.source(1510.), 1300.);
        for i in 0..13000 {
            let x = i as f64 / 10.;
            let y = c.preview(x);
            assert!(c.preview(x + 0.1) > y);
            assert!((c.source(y) - x).abs() < 1e-5);
        }
        for k in &c.0[1..c.0.len() - 1] {
            let h = 1e-4;
            let left = (k.y - c.preview(k.x - h)) / h;
            let right = (c.preview(k.x + h) - k.y) / h;
            assert!((left - right).abs() < 0.001);
        }
    }
    #[test]
    fn a_single_block_still_scrolls_in_both_directions() {
        let c = Curve::new(std::iter::empty(), 1000., 150., 45.);
        assert_eq!(c.preview(500.), 75.);
        assert!((c.source(75.) - 500.).abs() < 0.001);
    }
}
