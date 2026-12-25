//! Subdivide in physical space. If the interpolation error remains large even
//! at maximum depth, lift the pen instead of drawing across a suspected jump.
use super::Result;
use kurbo::{BezPath, PathEl, Point, Rect};

pub fn path(
    bounds: Rect,
    domain: (f64, f64),
    eval: impl Fn(f64) -> Point,
    dashed: bool,
    remaining: &mut usize,
) -> Result<BezPath> {
    let count = (bounds.width() / 2.).ceil().max(123.) as usize;
    sample(bounds, domain, eval, dashed, remaining, count)
}

pub fn guide(
    bounds: Rect,
    p: Point,
    q: Point,
    dashed: bool,
    remaining: &mut usize,
) -> Result<BezPath> {
    sample(bounds, (0., 1.), |t| p.lerp(q, t), dashed, remaining, 1)
}

fn sample(
    bounds: Rect,
    domain: (f64, f64),
    eval: impl Fn(f64) -> Point,
    dashed: bool,
    remaining: &mut usize,
    count: usize,
) -> Result<BezPath> {
    let mut s = Sampler {
        eval,
        bounds,
        remaining,
        path: BezPath::new(),
        last: None,
        dashed,
        phase: 0.,
    };
    let (start, end) = domain;
    let mut a = start;
    let mut p = s.at(a)?;
    for i in 1..=count {
        let b = start + (end - start) * (i as f64 / count as f64);
        let q = s.at(b)?;
        s.interval((a, p), (b, q), 0)?;
        a = b;
        p = q;
    }
    Ok(s.path)
}

/// Clip the *area*, not just its outline. A curve above the viewport
/// still fills up to the top edge. Leave undefined samples as pen lifts.
pub fn area(
    bounds: Rect,
    domain: (f64, f64),
    eval: impl Fn(f64) -> Point,
    baseline: f64,
    remaining: &mut usize,
) -> Result<BezPath> {
    let curve = path(
        bounds,
        domain,
        |t| {
            let mut p = eval(t);
            if p.is_finite() {
                p.y = p.y.clamp(bounds.y0, bounds.y1);
            }
            p
        },
        false,
        remaining,
    )?;
    let base = baseline.clamp(bounds.y0, bounds.y1);
    let mut result = BezPath::new();
    // Close each continuous run separately, including at poles and holes.
    for run in curve
        .elements()
        .chunk_by(|_, next| !matches!(next, PathEl::MoveTo(_)))
    {
        let [PathEl::MoveTo(first), .., PathEl::LineTo(last)] = run else {
            continue;
        };
        *remaining = remaining
            .checked_sub(3)
            .ok_or("plot path limit exceeded; narrow the domain")?;
        result.extend(run.iter().copied());
        result.line_to((last.x, base));
        result.line_to((first.x, base));
        result.close_path();
    }
    Ok(result)
}

struct Sampler<'a, F> {
    eval: F,
    bounds: Rect,
    remaining: &'a mut usize,
    path: BezPath,
    last: Option<Point>,
    dashed: bool,
    phase: f64,
}

impl<F: Fn(f64) -> Point> Sampler<'_, F> {
    fn at(&mut self, t: f64) -> Result<Point> {
        if *self.remaining == 0 {
            return Err("plot sampling limit exceeded; narrow the domain".into());
        }
        *self.remaining -= 1;
        Ok((self.eval)(t))
    }
    fn interval(&mut self, (a, p): (f64, Point), (b, q): (f64, Point), depth: u8) -> Result<()> {
        let t = (a + b) * 0.5;
        let m = self.at(t)?;
        let r = self.bounds;
        if [p, q, m].iter().all(|v| !v.is_finite())
            || (p.x < r.x0 && q.x < r.x0 && m.x < r.x0)
            || (p.y < r.y0 && q.y < r.y0 && m.y < r.y0)
            || (p.x > r.x1 && q.x > r.x1 && m.x > r.x1)
            || (p.y > r.y1 && q.y > r.y1 && m.y > r.y1)
        {
            self.last = None;
        } else if p.is_finite() && q.is_finite() && m.distance(p.lerp(q, 0.5)) <= 0.12 {
            if let Some((u, v)) = clip(p, q, r) {
                self.segment(u, v)?;
            } else {
                self.last = None;
            }
        } else if depth < 10 {
            self.interval((a, p), (t, m), depth + 1)?;
            self.interval((t, m), (b, q), depth + 1)?;
        } else {
            self.last = None;
        }
        Ok(())
    }
    fn line(&mut self, a: Point, b: Point) -> Result<()> {
        if *self.remaining == 0 {
            return Err("plot path limit exceeded; narrow the domain".into());
        }
        *self.remaining -= 1;
        let quantize =
            |p: Point| Point::new((p.x * 100.).round() / 100., (p.y * 100.).round() / 100.);
        let (a, b) = (quantize(a), quantize(b));
        if a == b {
            return Ok(());
        }
        if self.last != Some(a) {
            self.path.move_to(a)
        }
        self.path.line_to(b);
        self.last = Some(b);
        Ok(())
    }
    fn segment(&mut self, a: Point, b: Point) -> Result<()> {
        if !self.dashed {
            return self.line(a, b);
        }
        let length = a.distance(b);
        let mut pos = 0.;
        while pos < length {
            let draw = self.phase < 4.;
            let boundary = if draw { 4. } else { 7. };
            let take = (boundary - self.phase).min(length - pos);
            if draw {
                self.line(a.lerp(b, pos / length), a.lerp(b, (pos + take) / length))?;
            }
            pos += take;
            self.phase += take;
            if self.phase >= 7. {
                self.phase = 0.;
            }
        }
        Ok(())
    }
}

// Clip lines to the viewport before serializing so all backends see identical
// segments, even when the PDF adapter cannot express a nested clip path.
fn clip(a: Point, b: Point, r: Rect) -> Option<(Point, Point)> {
    let (mut lo, mut hi) = (0_f64, 1_f64);
    for (x, dx, min, max) in [(a.x, b.x - a.x, r.x0, r.x1), (a.y, b.y - a.y, r.y0, r.y1)] {
        if dx == 0. {
            if x < min || x > max {
                return None;
            }
        } else {
            let (l, h) = ((min - x) / dx, (max - x) / dx);
            lo = lo.max(l.min(h));
            hi = hi.min(l.max(h));
            if hi < lo {
                return None;
            }
        }
    }
    Some((a.lerp(b, lo), a.lerp(b, hi)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::PathEl;
    #[test]
    fn areas_clip_both_edges_and_close_each_run_without_spanning_holes() {
        use kurbo::Shape;
        let r = Rect::new(0., 0., 100., 100.);
        let region = area(
            r,
            (0., 100.),
            |x| {
                Point::new(
                    x,
                    if (40.0..60.).contains(&x) {
                        f64::NAN
                    } else {
                        -10.
                    },
                )
            },
            120.,
            &mut 10000,
        )
        .unwrap();
        assert_eq!(region.bounding_box(), r);
        assert!(region.contains((20., 50.).into()));
        assert!(!region.contains((50., 50.).into()));
        assert!(region.contains((80., 50.).into()));
        assert_eq!(
            region
                .elements()
                .iter()
                .filter(|e| matches!(e, PathEl::ClosePath))
                .count(),
            2
        );
    }

    #[test]
    fn signed_area_stops_at_the_requested_baseline() {
        use kurbo::Shape;
        let r = Rect::new(0., 0., 100., 100.);
        let region = area(r, (10., 90.), |x| Point::new(x, x), 40., &mut 10000).unwrap();
        assert!(region.contains((20., 30.).into()));
        assert!(region.contains((70., 60.).into()));
        assert!(!region.contains((20., 50.).into()));
        assert!(!region.contains((95., 60.).into()));
    }

    #[test]
    fn gaps_at_jumps_and_asymptotes() {
        let r = Rect::new(-100., -100., 100., 100.);
        for f in [f64::tan as fn(f64) -> f64, |x| 1. / (x - 0.135), f64::floor] {
            let p = path(
                r,
                (-2., 2.),
                |x| Point::new(x * 50., f(x) * 30.),
                false,
                &mut 10000,
            )
            .unwrap();
            assert!(
                p.elements()
                    .iter()
                    .filter(|e| matches!(e, PathEl::MoveTo(_)))
                    .count()
                    >= 2
            );
            for el in p.elements() {
                let (PathEl::MoveTo(v) | PathEl::LineTo(v)) = *el else {
                    panic!()
                };
                assert!(v.x.abs() <= 100. && v.y.abs() <= 100.);
            }
        }
    }
}
