//! A monotone cubic Hermite curve between scroll offsets in pixels.
//! Invert the same curve when the preview leads, so changing direction
//! or switching between panes does not change the correspondence.

#[derive(Clone, Copy, Debug)]
struct Knot {
    x: f64,
    y: f64,
    slope: f64,
}

pub(super) struct Curve(Vec<Knot>);

impl Curve {
    pub(super) fn new(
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

    pub(super) fn preview(&self, x: f64) -> f64 {
        let (a, b) = self.segment(|p| p.x < x);
        Self::evaluate(a, b, ((x - a.x) / (b.x - a.x)).clamp(0., 1.))
    }

    pub(super) fn source(&self, y: f64) -> f64 {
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
    use super::Curve;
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
