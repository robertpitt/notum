//! Geometry shared by chart and network renderers. Distances are in points.
//! Emit only opaque SVG primitives supported by the native PDF vector adapter.
#![forbid(unsafe_code)]

use kurbo::{BezPath, Point};
use std::fmt::Write;

pub type Rgb = [u8; 3];

pub fn polyline(points: impl IntoIterator<Item = Point>) -> BezPath {
    let mut path = BezPath::new();
    for (i, p) in points.into_iter().enumerate() {
        if i == 0 {
            path.move_to(p)
        } else {
            path.line_to(p)
        }
    }
    path
}

pub fn fill(out: &mut String, path: &BezPath, [r, g, b]: Rgb) {
    write!(
        out,
        r##"<path d="{}" fill="#{r:02x}{g:02x}{b:02x}"/>"##,
        path.to_svg()
    )
    .unwrap();
}

pub fn stroke(out: &mut String, path: &BezPath, [r, g, b]: Rgb, width: f64) {
    write!(out,r##"<path d="{}" fill="none" stroke-width="{width}" stroke-linejoin="round" stroke="#{r:02x}{g:02x}{b:02x}"/>"##,path.to_svg()).unwrap();
}

/// First intersection of a ray from an interior point to a shape's boundary.
/// Extend the ray to handle a short guide segment ending inside the node.
pub fn boundary(path: &BezPath, center: Point, toward: Point) -> Option<Point> {
    use kurbo::{Line, Shape};
    let bounds = path.bounding_box();
    let d = toward - center;
    if d.hypot() < 1e-8 {
        return None;
    }
    let end = center + d.normalize() * (bounds.width() + bounds.height() + 1.);
    let ray = Line::new(center, end);
    path.segments()
        .flat_map(|s| s.intersect_line(ray))
        .map(|hit| hit.line_t)
        .min_by(f64::total_cmp)
        .map(|t| center.lerp(end, t))
}

/// Solid arrowhead oriented along the incoming tangent.
pub fn arrowhead(from: Point, tip: Point, length: f64) -> BezPath {
    if from.distance(tip) < 1e-8 {
        return BezPath::new();
    }
    let v = (tip - from).normalize() * length;
    let side = kurbo::Vec2::new(-v.y, v.x) * 0.44;
    let mut path = polyline([tip, tip - v + side, tip - v - side]);
    path.close_path();
    path
}

/// A local point-space canvas. Only trusted paths go into SVG. Label text is
/// shaped by the host document and centered on its corresponding (x, y).
#[derive(Debug, Default)]
pub struct Graphic<L = (String, f64, f64)> {
    pub width: f64,
    pub height: f64,
    pub svg: String,
    pub labels: Vec<L>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::{Circle, Shape};
    #[test]
    fn clip_short_and_long_rays_to_circle() {
        let path = Circle::new(Point::ORIGIN, 10.).to_path(0.01);
        for p in [Point::new(3., 4.), Point::new(300., 400.)] {
            let q = boundary(&path, Point::ORIGIN, p).unwrap();
            assert!(q.distance(Point::new(6., 8.)) < 0.01);
        }
        assert_eq!(boundary(&path, Point::ORIGIN, Point::ORIGIN), None);
    }
}
