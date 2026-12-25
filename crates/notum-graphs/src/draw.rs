//! Place measured labels, route links and paint an opaque vector diagram.
//! The caller retains ownership of text, maths and graph semantics.
use crate::Graphic;
use kurbo::{BezPath, Ellipse, ParamCurve, Point, Rect, Shape, Vec2};
use notum_graphics::{Rgb, arrowhead, boundary, fill, polyline, stroke};
use notum_model::Graph;
use std::fmt::Write;

const WHITE: Rgb = [255; 3];

pub fn sizes(graph: &Graph, labels: &[(f64, f64)]) -> Vec<(f64, f64)> {
    graph
        .nodes
        .iter()
        .zip(labels)
        .map(|(n, &(w, h))| {
            if let Some(pad) = graph.style.node_padding_pt {
                let (w, h) = (w + 2. * pad, h + 2. * pad);
                return match n.shape.as_str() {
                    "diamond" => (2. * w, 2. * h),
                    "circle" => (w.hypot(h), w.hypot(h)),
                    "ellipse" => (w * std::f64::consts::SQRT_2, h * std::f64::consts::SQRT_2),
                    "pill" => (w + h, h),
                    _ => (w, h),
                };
            }
            // A centred text rectangle fits a diamond if w/W + h/H <= 1.
            match n.shape.as_str() {
                "diamond" => ((2. * w + 14.).max(42.), (2. * h + 11.).max(30.)),
                "circle" => {
                    let d = (w.hypot(h) + 11.).max(24.);
                    (d, d)
                }
                "ellipse" => ((1.45 * w + 13.).max(35.), (1.45 * h + 11.).max(22.)),
                "pill" => ((w + 21.).max(h + 11.), (h + 10.).max(20.)),
                _ => ((w + 17.).max(27.), (h + 10.).max(20.)),
            }
        })
        .collect()
}

fn outline(r: Rect, shape: &str) -> BezPath {
    let c = r.center();
    match shape {
        "circle" | "ellipse" => Ellipse::from_rect(r).to_path(0.015),
        "diamond" => {
            let mut p = polyline([
                Point::new(c.x, r.y0),
                Point::new(r.x1, c.y),
                Point::new(c.x, r.y1),
                Point::new(r.x0, c.y),
            ]);
            p.close_path();
            p
        }
        "pill" => r.to_rounded_rect(r.height() / 2.).to_path(0.015),
        "rounded" => r.to_rounded_rect(5.).to_path(0.015),
        _ => r.to_path(0.015),
    }
}

#[derive(Default)]
struct Canvas {
    svg: String,
    bounds: Option<Rect>,
}
impl Canvas {
    fn extend(&mut self, r: Rect) {
        self.bounds = Some(self.bounds.map_or(r, |b| b.union(r)))
    }
    fn shape(&mut self, p: &BezPath, bg: Option<Rgb>, line: Option<(Rgb, f64)>) {
        // The ordinary three-point canvas padding already covers fine strokes.
        let extra = line.map_or(0., |(_, width)| (width / 2. - 3.).max(0.));
        self.extend(p.bounding_box().inflate(extra, extra));
        if let Some(rgb) = bg {
            fill(&mut self.svg, p, rgb)
        }
        if let Some((rgb, width)) = line {
            stroke(&mut self.svg, p, rgb, width)
        }
    }
}

// Segment against an axis-aligned obstacle, including a segment entirely inside.
fn hits(a: Point, b: Point, r: Rect) -> bool {
    let (mut lo, mut hi) = (0f64, 1f64);
    for (start, delta, min, max) in [(a.x, b.x - a.x, r.x0, r.x1), (a.y, b.y - a.y, r.y0, r.y1)] {
        if delta.abs() < 1e-8 {
            if start < min || start > max {
                return false;
            }
        } else {
            let (l, h) = ((min - start) / delta, (max - start) / delta);
            lo = lo.max(l.min(h));
            hi = hi.min(l.max(h));
            if lo > hi {
                return false;
            }
        }
    }
    true
}

fn score(points: &[Point], boxes: &[Rect], i: usize, j: usize) -> f64 {
    let mut cost = 0.;
    for (k, s) in points.windows(2).enumerate() {
        cost += s[0].distance(s[1]) + 4.;
        for (n, r) in boxes.iter().enumerate() {
            if (n == i && k == 0) || (n == j && k + 2 == points.len()) {
                continue;
            }
            if hits(s[0], s[1], *r) {
                cost += 100_000.;
            }
        }
    }
    cost
}

fn route(i: usize, j: usize, boxes: &[Rect], style: &str, lane: f64) -> Vec<Point> {
    let a = boxes[i].center();
    let b = boxes[j].center();
    let mid = a.midpoint(b);
    let delta = b - a;
    let mut best = Vec::new();
    let mut cost = f64::INFINITY;
    let mut consider = |mut path: Vec<Point>| {
        path.dedup_by(|p, q| p.distance(*q) < 0.01);
        if path.len() < 2 {
            return;
        }
        let c = score(&path, boxes, i, j);
        if c < cost {
            cost = c;
            best = path;
        }
    };
    if i == j || delta.hypot() < 0.01 {
        let r = boxes[i];
        let d = 14. + lane.abs();
        for x in [r.x1 + d, r.x0 - d] {
            for y in [r.y0 - d, r.y1 + d] {
                consider(vec![
                    a,
                    Point::new(x, a.y),
                    Point::new(x, y),
                    Point::new(a.x, y),
                    b,
                ]);
            }
        }
        return best;
    }
    if style != "orthogonal" {
        let normal = Vec2::new(-delta.y, delta.x).normalize();
        let offset = if style == "curved" && lane == 0. {
            (delta.hypot() / 8.).min(17.)
        } else {
            lane
        };
        let direct = if offset == 0. {
            vec![a, b]
        } else {
            vec![a, mid + normal * offset, b]
        };
        if score(&direct, boxes, i, j) < 100_000. {
            return direct;
        }
    }
    // Try the centre channel first. If a node blocks it, also try the
    // horizontal and vertical lanes bordering the obstructing boxes.
    let x_path = |x| vec![a, Point::new(x, a.y), Point::new(x, b.y), b];
    let y_path = |y| vec![a, Point::new(a.x, y), Point::new(b.x, y), b];
    if lane == 0. || (delta.x.abs() > 1. && delta.y.abs() > 1.) {
        let candidates = if delta.x.abs() >= delta.y.abs() {
            [x_path(mid.x + lane), y_path(mid.y + lane)]
        } else {
            [y_path(mid.y + lane), x_path(mid.x + lane)]
        };
        for mut path in candidates {
            path.dedup_by(|p, q| p.distance(*q) < 0.01);
            if score(&path, boxes, i, j) < 100_000. {
                return path;
            }
        }
    }
    let outer = boxes[i].union(boxes[j]);
    let gap = 7. + lane.abs();
    if lane <= 0. {
        consider(x_path(outer.x0 - gap));
        consider(y_path(outer.y0 - gap));
    }
    if lane >= 0. {
        consider(x_path(outer.x1 + gap));
        consider(y_path(outer.y1 + gap));
    }
    if lane == 0. {
        consider(vec![a, Point::new(a.x, b.y), b]);
        consider(vec![a, Point::new(b.x, a.y), b]);
    }
    if cost >= 100_000. {
        let all = boxes.iter().copied().reduce(|a, b| a.union(b)).unwrap();
        for path in [
            x_path(all.x0 - gap),
            x_path(all.x1 + gap),
            y_path(all.y0 - gap),
            y_path(all.y1 + gap),
        ] {
            let c = score(&path, boxes, i, j);
            if c < cost {
                cost = c;
                best = path;
            }
        }
    }
    best
}

fn rounded(points: &[Point]) -> BezPath {
    let mut p = BezPath::new();
    p.move_to(points[0]);
    for s in points.windows(3) {
        let r = (s[0].distance(s[1]).min(s[1].distance(s[2])) * 0.49).min(15.);
        if r < 1e-6 {
            p.line_to(s[1]);
            continue;
        }
        p.line_to(s[1] + (s[0] - s[1]).normalize() * r);
        p.quad_to(s[1], s[1] + (s[2] - s[1]).normalize() * r);
    }
    p.line_to(*points.last().unwrap());
    p
}

fn label_box(path: &BezPath, size: (f64, f64), obstacles: &[Rect]) -> Rect {
    // Prefer a clear, central label. If the corridor is too narrow,
    // try above and below the link as well as alongside it.
    let mut best = Rect::ZERO;
    let mut cost = f64::INFINITY;
    let size = (size.0 + 5., size.1 + 2.);
    let center = path.bounding_box().center();
    for segment in path.segments() {
        for t in [0.5, 0.33, 0.67] {
            let p = segment.eval(t);
            for delta in [
                (0., 0.),
                (0., -size.1),
                (0., size.1),
                (-size.0 * 0.65, 0.),
                (size.0 * 0.65, 0.),
            ] {
                let r = Rect::from_center_size(p + Vec2::from(delta), size);
                let overlap: f64 = obstacles.iter().map(|b| b.intersect(r).area()).sum();
                let c = overlap * 100. + r.center().distance(center);
                if c < cost {
                    cost = c;
                    best = r
                }
            }
        }
    }
    best
}

pub fn draw(
    graph: &Graph,
    labels: &[(f64, f64)],
    sizes: &[(f64, f64)],
    centers: &[(f64, f64)],
) -> Graphic {
    let mut canvas = Canvas::default();
    let mut positions = centers.to_vec();
    positions.resize(labels.len(), (0., 0.));
    let boxes: Vec<_> = centers
        .iter()
        .zip(sizes)
        .map(|(&c, &s)| Rect::from_center_size(c, s))
        .collect();
    let mut obstacles: Vec<_> = boxes.iter().map(|r| r.inflate(2., 2.)).collect();
    let outlines: Vec<_> = graph
        .nodes
        .iter()
        .zip(&boxes)
        .map(|(n, &r)| outline(r, &n.shape))
        .collect();
    let mut groups: Vec<Option<Rect>> = vec![None; graph.groups.len()];
    let base = boxes.len() + graph.edges.len();
    for (n, &r) in graph.nodes.iter().zip(&boxes) {
        if let Some(k) = n.group {
            groups[k] = Some(groups[k].map_or(r, |b| b.union(r)))
        }
    }
    for (i, g) in graph.groups.iter().enumerate().rev() {
        if let Some(r) = groups[i] {
            let (width, height) = labels[base + i];
            let dx = 7f64.max((width + 12. - r.width()) / 2.);
            let dy = 20f64.max(height + 8.);
            let frame = Rect::new(r.x0 - dx, r.y0 - dy, r.x1 + dx, r.y1 + 7.);
            groups[i] = Some(frame);
            positions[base + i] = (r.center().x, frame.y0 + dy / 2.);
            obstacles.push(Rect::from_center_size(
                positions[base + i],
                (width + 4., height + 2.),
            ));
            if let Some(k) = g.parent {
                groups[k] = Some(groups[k].map_or(frame, |b| b.union(frame)))
            }
        }
    }
    for (i, group) in groups.into_iter().enumerate() {
        if let Some(frame) = group {
            write!(canvas.svg, r#"<g data-group="{i}">"#).unwrap();
            canvas.shape(
                &outline(frame, "rounded"),
                Some([246, 249, 249]),
                Some(([165, 188, 189], 0.7)),
            );
            canvas.svg.push_str("</g>");
        }
    }

    let fixed_obstacles = obstacles.len();
    let mut badges = Vec::new();
    let mut labelled_edges = Vec::new();
    for (k, e) in graph.edges.iter().enumerate() {
        let (i, j) = (e.from, e.to);
        let mut count = 0;
        let mut index = 0;
        for (other, g) in graph.edges.iter().enumerate() {
            if (g.from == i && g.to == j) || (g.from == j && g.to == i) {
                count += 1;
                if other < k {
                    index += 1
                }
            }
        }
        let mut lane = (index as f64 - (count - 1) as f64 / 2.) * 14.;
        if i == j {
            lane = index as f64 * 10.
        } else if i > j && graph.routing != "orthogonal" {
            lane = -lane
        }
        let mut points = route(i, j, &obstacles[..fixed_obstacles], &graph.routing, lane);
        let last = points.len() - 1;
        if let Some(p) = boundary(&outlines[i], points[0], points[1]) {
            points[0] = p
        }
        if let Some(p) = boundary(&outlines[j], points[last], points[last - 1]) {
            points[last] = p
        }
        let path = if graph.routing == "curved" {
            rounded(&points)
        } else {
            polyline(points.iter().copied())
        };
        write!(
            canvas.svg,
            r#"<g data-edge="{k}" data-from="{i}" data-to="{j}">"#
        )
        .unwrap();
        canvas.shape(
            &path,
            None,
            Some((graph.style.edge_color.0, graph.style.edge_stroke)),
        );
        if e.directed {
            let arrow = arrowhead(points[last - 1], points[last], 5.4);
            canvas.shape(&arrow, Some(graph.style.edge_color.0), None);
            obstacles.push(arrow.bounding_box());
        }
        canvas.svg.push_str("</g>");
        if !e.label.is_empty() {
            labelled_edges.push((boxes.len() + k, path));
        }
    }
    // Delay captions until we can avoid every arrowhead, even for later edges.
    for (idx, path) in labelled_edges {
        let badge = label_box(&path, labels[idx], &obstacles);
        positions[idx] = badge.center().into();
        obstacles.push(badge);
        badges.push(badge);
    }
    for badge in badges {
        canvas.shape(
            &outline(badge, "rounded"),
            Some(WHITE),
            Some(([203, 217, 218], 0.45)),
        )
    }
    for (i, (node, p)) in graph.nodes.iter().zip(&outlines).enumerate() {
        let rgb = notum_model::Rgb::parse(&node.color).map_or([0; 3], |c| c.0);
        let tint = node
            .fill
            .map_or_else(|| rgb.map(|c| 229 + c / 10), |fill| fill.0);
        write!(canvas.svg, r#"<g data-node="{i}">"#).unwrap();
        canvas.shape(p, Some(tint), Some((rgb, node.stroke)));
        canvas.svg.push_str("</g>");
    }
    let bounds = canvas.bounds.unwrap_or(Rect::ZERO).inflate(3., 3.);
    for p in &mut positions {
        p.0 -= bounds.x0;
        p.1 -= bounds.y0;
    }
    Graphic {
        width: bounds.width(),
        height: bounds.height(),
        svg: format!(
            r#"<g transform="translate({} {})">{}</g>"#,
            -bounds.x0, -bounds.y0, canvas.svg
        ),
        labels: positions,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_avoid_intervening_box() {
        let boxes = [0., 50., 100.].map(|x| Rect::from_center_size((x, 0.), (30., 16.)));
        for style in ["orthogonal", "straight", "curved"] {
            let points = route(0, 2, &boxes, style, 0.);
            assert!(points.len() >= 3);
            assert!(points.windows(2).all(|s| !hits(s[0], s[1], boxes[1])));
        }
    }
    #[test]
    fn separate_lanes_and_loop() {
        let boxes = [0., 60.].map(|x| Rect::from_center_size((x, 0.), (20., 14.)));
        for style in ["orthogonal", "straight", "curved"] {
            let first = route(0, 1, &boxes, style, 7.);
            let second = route(0, 1, &boxes, style, -7.);
            assert_ne!(first, second);
            let loop_points = route(0, 0, &boxes, style, 0.);
            assert_eq!(loop_points.first(), loop_points.last());
            assert!(loop_points.len() >= 5);
        }
    }
    #[test]
    fn perimeter_anchors_stay_on_shape() {
        let r = Rect::from_center_size((0., 0.), (60., 30.));
        for shape in ["rect", "pill", "rounded", "diamond", "ellipse"] {
            let p = outline(r, shape);
            let q = boundary(&p, Point::ORIGIN, Point::new(80., 40.)).unwrap();
            assert!((q.x - 2. * q.y).abs() < 0.01);
            assert!(p.contains(q.lerp(Point::ORIGIN, 0.02)));
            assert!(!p.contains(q.lerp(Point::ORIGIN, -0.02)));
        }
    }
}
