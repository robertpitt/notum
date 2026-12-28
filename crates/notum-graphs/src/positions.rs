//! Measured boxes in, centers in source order out. No renderer-owned labels.
use notum_model::Graph;
use std::collections::BTreeSet;

type Point = (f64, f64);
type Edge = (usize, usize);
type Centers = Result<Vec<Point>, String>;

struct Cluster {
    size: Point,
    members: Vec<(usize, Point)>,
}

pub fn layout(g: &Graph, sizes: &[Point]) -> Centers {
    if sizes.len() != g.nodes.len() || sizes.is_empty() {
        return Err("expected a measured size for each graph node".into());
    }
    if g.layout == "manual" {
        let mut points = g
            .nodes
            .iter()
            .map(|n| {
                n.position
                    .ok_or_else(|| format!("missing position for {}", n.id))
            })
            .collect::<Centers>()?;
        normalize(&mut points, sizes);
        return Ok(points);
    }
    let mut result = vec![(0., 0.); sizes.len()];
    for (i, p) in cluster(g, sizes, None)?.members {
        result[i] = p;
    }
    Ok(result)
}

// Collapse each child group to a box. Project only edges that cross box
// boundaries onto the parent graph, then expand without moving siblings.
fn cluster(g: &Graph, sizes: &[Point], parent: Option<usize>) -> Result<Cluster, String> {
    let mut items = Vec::new();
    for (i, node) in g.nodes.iter().enumerate() {
        if node.group == parent {
            items.push(Cluster {
                size: sizes[i],
                members: vec![(i, (0., 0.))],
            });
        }
    }
    for (i, group) in g.groups.iter().enumerate() {
        if group.parent == parent {
            items.push(cluster(g, sizes, Some(i))?);
        }
    }
    if items.is_empty() {
        return Err("empty graph group".into());
    }
    items.sort_by_key(|item| item.members[0].0);
    let mut owner = vec![None; sizes.len()];
    let mut dims = Vec::new();
    for (j, item) in items.iter().enumerate() {
        dims.push(item.size);
        for &(i, _) in &item.members {
            owner[i] = Some(j);
        }
    }
    let mut seen = BTreeSet::new();
    let edges = g
        .edges
        .iter()
        .filter_map(|e| {
            let (u, v) = (owner[e.from]?, owner[e.to]?);
            // Parallel, reciprocal and self edges still render independently.
            (u != v && seen.insert((u.min(v), u.max(v)))).then_some((u, v))
        })
        .collect::<Vec<_>>();
    let mut centers = arrange(g, &dims, &edges, g.columns)?;
    let (mut w, mut h) = normalize(&mut centers, &dims);
    let content_width = w;
    let mut members = Vec::new();
    if let Some(i) = parent {
        w = w.max(g.groups[i].label.chars().count() as f64 * 6.) + 14.;
        h += 27.;
    }
    let (cx, cy) = if parent.is_some() {
        (content_width / 2., h / 2. - 20.)
    } else {
        (0., 0.)
    };
    for ((x, y), item) in centers.into_iter().zip(items) {
        for (i, (dx, dy)) in item.members {
            members.push((i, (x + dx - cx, y + dy - cy)));
        }
    }
    Ok(Cluster {
        size: (w, h),
        members,
    })
}

fn normalize(points: &mut [Point], sizes: &[Point]) -> Point {
    let mut x = f64::INFINITY;
    let mut y = f64::INFINITY;
    for (&(cx, cy), &(w, h)) in points.iter().zip(sizes) {
        x = x.min(cx - w / 2.);
        y = y.min(cy - h / 2.);
    }
    let (mut width, mut height) = (0_f64, 0_f64);
    for ((cx, cy), &(w, h)) in points.iter_mut().zip(sizes) {
        *cx -= x;
        *cy -= y;
        width = width.max(*cx + w / 2.);
        height = height.max(*cy + h / 2.);
    }
    (width, height)
}

fn arrange(g: &Graph, dims: &[Point], edges: &[Edge], columns: usize) -> Centers {
    let horizontal = matches!(g.direction.as_str(), "left" | "right");
    let flip = matches!(g.direction.as_str(), "up" | "left");
    let swap = |(w, h)| if horizontal { (h, w) } else { (w, h) };
    let sizes = dims.iter().copied().map(swap).collect::<Vec<_>>();
    let gap = g.spacing;
    if dims.len() == 1 {
        return Ok(vec![(0., 0.)]);
    }
    let mut points = match g.layout.as_str() {
        "grid" => grid(&sizes, gap, columns),
        "circular" | "force" => network(&sizes, edges, gap, g.layout == "force"),
        "tree" => tree(&sizes, edges, gap)?,
        "layered" | "layout-rs" if edges.is_empty() => grid(&sizes, gap, sizes.len()),
        "layered" | "layout-rs" => {
            // Both third-party placers assert their internal invariants. A
            // rejected input must leave the editor's last valid preview intact.
            std::panic::catch_unwind(|| {
                if g.layout == "layout-rs" {
                    alternate(&sizes, edges, gap)
                } else {
                    sugiyama(&sizes, edges, gap)
                }
            })
            .map_err(|_| "layout rejected this graph")?
        }
        _ => return Err(format!("unknown graph layout {}", g.layout)),
    };
    for p in &mut points {
        if !p.0.is_finite() || !p.1.is_finite() {
            return Err("invalid graph position".into());
        }
        if flip {
            p.1 = -p.1;
        }
        *p = swap(*p);
    }
    Ok(points)
}

fn sugiyama(sizes: &[Point], edges: &[Edge], gap: f64) -> Vec<Point> {
    use gen_sugiyama::{
        Config, Edge, RankingType, Vertex, assign_coordinates, run_sugiyama_algorithm,
    };
    use petgraph::stable_graph::{NodeIndex, StableDiGraph};
    let mut graph = StableDiGraph::new();
    let config = Config {
        ranking_type: RankingType::Up,
        ..Default::default()
    };
    // gen-sugiyama measures along +x in integer units. Work in hundredths
    // of a point, transposing both sizes and results.
    for (i, &(w, h)) in sizes.iter().enumerate() {
        let mut v = Vertex::new(NodeIndex::new(i));
        v.set_size(
            ((h * 100.).ceil() as u64, (w * 100.).ceil() as u64),
            gap * 100.,
        );
        graph.add_node(v);
    }
    for &(a, b) in edges {
        graph.add_edge(NodeIndex::new(a), NodeIndex::new(b), Edge::default());
    }
    let mut layers = run_sugiyama_algorithm(&mut graph, &config);
    let mut points = vec![(f64::NAN, f64::NAN); sizes.len()];
    for (node, (y, x)) in assign_coordinates(&mut layers, &mut graph) {
        if let Some(p) = points.get_mut(node.index()) {
            *p = (x as f64 / 100., y as f64 / 100.);
        }
    }
    points
}

fn alternate(sizes: &[Point], edges: &[Edge], gap: f64) -> Vec<Point> {
    use layout::{
        core::{
            base::Orientation::TopToBottom,
            geometry::{Point, Position},
            style::StyleAttr,
        },
        std_shapes::shapes::{Arrow, Element, ShapeKind},
        topo::{layout::VisualGraph, placer::Placer},
    };
    let mut graph = VisualGraph::new(TopToBottom);
    let nodes = sizes
        .iter()
        .map(|&(w, h)| {
            let size = Point::new(w, h);
            let id = graph.add_node(Element::create(
                ShapeKind::new_box(""),
                StyleAttr::simple(),
                TopToBottom,
                size,
            ));
            *graph.pos_mut(id) =
                Position::new(Point::zero(), size, Point::zero(), Point::splat(gap));
            id
        })
        .collect::<Vec<_>>();
    for &(a, b) in edges {
        graph.add_edge(Arrow::simple(""), nodes[a], nodes[b]);
    }
    // Run the geometry passes without layout-rs's built-in text resizing.
    graph.to_valid_dag();
    graph.split_long_edges(false);
    Placer::new(&mut graph).layout(false);
    nodes
        .into_iter()
        .map(|n| {
            let p = graph.pos(n).center();
            (p.x, p.y)
        })
        .collect()
}

fn grid(sizes: &[Point], gap: f64, cols: usize) -> Vec<Point> {
    let n = sizes.len();
    let cols = if cols == 0 {
        (n as f64).sqrt().ceil() as usize
    } else {
        cols.min(n)
    };
    let mut widths = vec![0_f64; cols];
    let mut heights = vec![0_f64; n.div_ceil(cols)];
    for (i, &(w, h)) in sizes.iter().enumerate() {
        widths[i % cols] = widths[i % cols].max(w);
        heights[i / cols] = heights[i / cols].max(h);
    }
    for axis in [&mut widths, &mut heights] {
        let mut pos = 0.;
        for len in axis {
            let center = pos + *len / 2.;
            pos += *len + gap;
            *len = center;
        }
    }
    (0..n)
        .map(|i| (widths[i % cols], heights[i / cols]))
        .collect()
}

// Allocate disjoint horizontal intervals for subtrees, center each parent
// above its children and use a common baseline for nodes at the same depth.
fn tree(sizes: &[Point], edges: &[Edge], gap: f64) -> Centers {
    let n = sizes.len();
    let mut children = vec![Vec::new(); n];
    let mut roots = vec![true; n];
    for &(a, b) in edges {
        if !roots[b] {
            return Err("tree node has more than one parent".into());
        }
        roots[b] = false;
        children[a].push(b);
    }
    let mut order = roots
        .iter()
        .enumerate()
        .filter_map(|(i, &root)| root.then_some(i))
        .collect::<Vec<_>>();
    let mut depths = vec![0; n];
    let mut heights = vec![0_f64; n];
    for i in 0..n {
        let &u = order.get(i).ok_or("tree layout needs acyclic edges")?;
        heights[depths[u]] = heights[depths[u]].max(sizes[u].1);
        for &v in &children[u] {
            depths[v] = depths[u] + 1;
            order.push(v);
        }
    }
    let mut widths = vec![0.; n];
    let mut spans = vec![0.; n];
    for &u in order.iter().rev() {
        spans[u] = children[u].iter().map(|&v| widths[v] + gap).sum::<f64>() - gap;
        widths[u] = sizes[u].0.max(spans[u]);
    }
    let mut y = 0.;
    for h in &mut heights {
        let center = y + *h / 2.;
        y += *h + gap;
        *h = center;
    }
    let mut next = 0.;
    let mut pos = vec![(0., 0.); n];
    for u in order {
        if roots[u] {
            pos[u].0 = next + widths[u] / 2.;
            next += widths[u] + gap;
        }
        pos[u].1 = heights[depths[u]];
        let mut x = pos[u].0 - spans[u] / 2.;
        for &v in &children[u] {
            pos[v].0 = x + widths[v] / 2.;
            x += widths[v] + gap;
        }
    }
    Ok(pos)
}

fn network(sizes: &[Point], edges: &[Edge], gap: f64, force: bool) -> Vec<Point> {
    use std::f64::consts::{PI, TAU};
    let n = sizes.len();
    let k = sizes.iter().map(|&(w, h)| w.hypot(h)).fold(0., f64::max) + gap;
    let r = k / (2. * (PI / n as f64).sin());
    let mut pos = (0..n)
        .map(|i| {
            let a = TAU * i as f64 / n as f64;
            (r * a.sin(), -r * a.cos())
        })
        .collect::<Vec<_>>();
    if !force {
        return pos;
    }
    // Fruchterman-Reingold with a deterministic circular seed and fixed
    // cooling budget. Bound each displacement even for nearly coincident nodes.
    for iter in 0..96 {
        let mut delta = vec![(0., 0.); n];
        let mut apply = |i: usize, j: usize, attract: bool| {
            let x = pos[i].0 - pos[j].0;
            let y = pos[i].1 - pos[j].1;
            let d = x.hypot(y).max(0.01);
            let f = if attract { -d / k } else { (k / d).powi(2) };
            delta[i].0 += x * f;
            delta[i].1 += y * f;
            delta[j].0 -= x * f;
            delta[j].1 -= y * f;
        };
        for i in 0..n {
            for j in 0..i {
                apply(i, j, false)
            }
        }
        for &(a, b) in edges {
            apply(a, b, true)
        }
        for (p, (dx, dy)) in pos.iter_mut().zip(delta) {
            let step = (k * (96 - iter) as f64 / 192. / dx.hypot(dy).max(0.01)).min(1.);
            p.0 += dx * step;
            p.1 += dy * step;
        }
    }
    // Forces operate on centers. Expand uniformly if the corresponding
    // rectangles would overlap, preserving angles as well as relative lengths.
    let mut scale = 1_f64;
    for (i, &(x, y)) in pos.iter().enumerate() {
        for (j, &(u, v)) in pos[..i].iter().enumerate() {
            let x_ratio = ((sizes[i].0 + sizes[j].0) / 2. + gap * 0.25) / (x - u).abs();
            let y_ratio = ((sizes[i].1 + sizes[j].1) / 2. + gap * 0.25) / (y - v).abs();
            scale = scale.max(x_ratio.min(y_ratio));
        }
    }
    for (x, y) in &mut pos {
        *x *= scale;
        *y *= scale;
    }
    pos
}

// Keep the usual gutter and avoid turning a wide drawing into a tall one.
pub(super) fn compact(seed: &[Point], sizes: &[Point], gap: f64, width: f64) -> Option<Vec<Point>> {
    rotate(seed, sizes, gap, |w, h| {
        (w + 6. - width).max(0.) + 0.8 * (h - 1.25 * width).max(0.) + 0.14 * h + 0.05 * w
    })
}

/// Last resort for unreadable ungrouped graphs. Maximise the label scale
/// across both axes, including the three-point canvas margin on each side.
pub(super) fn fit(
    g: &Graph,
    seed: &[Point],
    sizes: &[Point],
    width: f64,
    height: f64,
) -> Option<Vec<Point>> {
    let cost = |w: f64, h: f64| ((w + 6.) / width).max((h + 6.) / height);
    match g.layout.as_str() {
        "grid" if g.columns == 0 => {
            // The default square grid counts nodes, not their measured widths.
            // Keep source order and direction, breaking ties toward that grid.
            let preferred = (sizes.len() as f64).sqrt().ceil() as usize;
            let mut best = None;
            let mut score = (f64::INFINITY, usize::MAX);
            for cols in 1..=sizes.len() {
                let mut points = arrange(g, sizes, &[], cols).ok()?;
                let (w, h) = normalize(&mut points, sizes);
                let trial = (cost(w, h).max(1.), cols.abs_diff(preferred));
                if trial < score {
                    best = Some(points);
                    score = trial;
                }
            }
            best
        }
        // Give back half the nominal spacing before reducing the type. The
        // arrowhead gutter is still mandatory. Only the centres can rotate.
        "force" | "circular" => rotate(seed, sizes, g.spacing / 2., cost),
        _ => None,
    }
}

// At each angle, the closest pair of upright boxes sets a lower bound on
// centre spacing. Every box has room for two opposing arrowheads.
fn rotate(
    seed: &[Point],
    sizes: &[Point],
    gap: f64,
    cost: impl Fn(f64, f64) -> f64,
) -> Option<Vec<Point>> {
    let mut best = None;
    let mut score = f64::INFINITY;
    let gutter = gap.max(14.);
    for step in 0..36 {
        let (s, c) = (step as f64 * std::f64::consts::PI / 36.).sin_cos();
        let mut points = seed
            .iter()
            .map(|&(x, y)| (c * x - s * y, s * x + c * y))
            .collect::<Vec<_>>();
        let mut scale = 0_f64;
        for (i, &(x, y)) in points.iter().enumerate() {
            for (j, &(u, v)) in points[..i].iter().enumerate() {
                let horizontal = ((sizes[i].0 + sizes[j].0) * 0.5 + gutter) / (x - u).abs();
                let vertical = ((sizes[i].1 + sizes[j].1) * 0.5 + gutter) / (y - v).abs();
                scale = scale.max(horizontal.min(vertical));
            }
        }
        if !scale.is_finite() {
            continue;
        }
        for (x, y) in &mut points {
            *x *= scale;
            *y *= scale;
        }
        let (w, h) = normalize(&mut points, sizes);
        let trial = cost(w, h);
        if trial < score {
            best = Some(points);
            score = trial;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use notum_model::{GraphEdge, GraphGroup, GraphNode};
    const SIZES: [Point; 6] = [
        (62., 20.),
        (43., 22.),
        (81., 26.),
        (49., 21.),
        (58., 24.),
        (42., 20.),
    ];
    const EDGES: [Edge; 6] = [(0, 1), (0, 2), (1, 3), (2, 3), (3, 4), (3, 5)];
    fn fixture(kind: &str, edges: &[Edge]) -> Graph {
        Graph {
            style: notum_model::GraphStyle {
                node_padding_pt: None,
                node_shape: "rect".into(),
                node_color: "teal".into(),
                node_fill: None,
                node_stroke: 1.1,
                edge_color: notum_model::Rgb([61, 85, 98]),
                edge_stroke: 1.05,
            },
            nodes: (0..6)
                .map(|i| GraphNode {
                    id: i.to_string(),
                    label: i.to_string(),
                    shape: "rect".into(),
                    color: "teal".into(),
                    fill: None,
                    stroke: 1.1,
                    group: None,
                    position: None,
                })
                .collect(),
            edges: edges
                .iter()
                .map(|&(from, to)| GraphEdge {
                    from,
                    to,
                    directed: true,
                    label: String::new(),
                })
                .collect(),
            groups: vec![],
            layout: kind.into(),
            direction: "down".into(),
            spacing: 24.,
            routing: "straight".into(),
            columns: 0,
            width: 1.,
            data: None,
        }
    }
    fn nonoverlap(points: &[Point]) {
        for (i, &(x, y)) in points.iter().enumerate() {
            for (j, &(xx, yy)) in points[..i].iter().enumerate() {
                assert!(
                    (x - xx).abs() >= (SIZES[i].0 + SIZES[j].0) / 2.
                        || (y - yy).abs() >= (SIZES[i].1 + SIZES[j].1) / 2.,
                    "{points:?}"
                );
            }
        }
    }
    #[test]
    fn compact_networks_preserve_angles_and_keep_upright_boxes_apart() {
        for kind in ["force", "circular"] {
            let g = fixture(kind, &EDGES);
            let seed = layout(&g, &SIZES).unwrap();
            let candidates = || {
                [
                    compact(&seed, &SIZES, 24., 200.).unwrap(),
                    fit(&g, &seed, &SIZES, 120., 150.).unwrap(),
                ]
            };
            assert_eq!(candidates(), candidates());
            let distance =
                |p: &[Point], i: usize, j: usize| (p[i].0 - p[j].0).hypot(p[i].1 - p[j].1);
            for points in candidates() {
                let scale = distance(&points, 0, 1) / distance(&seed, 0, 1);
                for i in 1..points.len() {
                    for j in 0..i {
                        assert!(
                            (distance(&points, i, j) - distance(&seed, i, j) * scale).abs() < 1e-8
                        );
                        let dx = (points[i].0 - points[j].0).abs() - (SIZES[i].0 + SIZES[j].0) / 2.;
                        let dy = (points[i].1 - points[j].1).abs() - (SIZES[i].1 + SIZES[j].1) / 2.;
                        assert!(dx.max(dy) >= 14. - 1e-8);
                    }
                }
            }
        }
    }

    #[test]
    fn automatic_grid_trades_columns_for_rows_and_respects_direction() {
        let mut g = fixture("grid", &EDGES);
        let sizes = [(96., 20.); 6];
        for direction in ["down", "up", "left", "right"] {
            g.direction = direction.into();
            let seed = layout(&g, &sizes).unwrap();
            let mut points = fit(&g, &seed, &sizes, 225., 150.).unwrap();
            assert_eq!(normalize(&mut points, &sizes), (216., 108.));
            match direction {
                "down" => assert!(points[0].1 < points[2].1),
                "up" => assert!(points[0].1 > points[2].1),
                "left" => assert!(points[0].0 > points[3].0),
                _ => assert!(points[0].0 < points[3].0),
            }
        }
        g.columns = 3;
        assert!(fit(&g, &[], &sizes, 225., 150.).is_none());
    }

    #[test]
    fn layouts_are_repeatable_and_allow_unequal_boxes() {
        for kind in ["layered", "layout-rs", "grid", "tree", "circular", "force"] {
            let mut g = fixture(kind, &EDGES);
            if kind == "tree" {
                g.edges.remove(3);
            }
            for dir in ["down", "up", "left", "right"] {
                g.direction = dir.into();
                let p = layout(&g, &SIZES).unwrap();
                nonoverlap(&p);
                assert_eq!(p, layout(&g, &SIZES).unwrap(), "{kind}");
            }
        }
    }
    #[test]
    fn groups_keep_local_layout_and_allow_external_connections() {
        let mut g = fixture("layered", &EDGES);
        for parent in [None, Some(0), Some(0)] {
            g.groups.push(GraphGroup {
                label: "Team".into(),
                parent,
            });
        }
        for (i, node) in g.nodes.iter_mut().enumerate().take(5).skip(1) {
            node.group = Some(i.div_ceil(2));
        }
        let p = layout(&g, &SIZES).unwrap();
        nonoverlap(&p);
        assert!(p[3].1 - p[1].1 > 50.);
    }
    #[test]
    fn disconnected_components_cycles_self_and_duplicate_edges() {
        for kind in ["layered", "layout-rs"] {
            let g = fixture(kind, &[(0, 1), (1, 2), (2, 0), (0, 0), (1, 2), (4, 5)]);
            let p = layout(&g, &SIZES).unwrap();
            nonoverlap(&p);
            assert_eq!(p, layout(&g, &SIZES).unwrap());
        }
    }
    #[test]
    fn force_separates_dense_boxes_even_at_minimum_gap() {
        let edges = (0..6)
            .flat_map(|i| (0..i).map(move |j| (i, j)))
            .collect::<Vec<_>>();
        let mut g = fixture("force", &edges);
        g.spacing = 1.;
        nonoverlap(&layout(&g, &SIZES).unwrap());
    }
    #[test]
    fn manual_preserves_deltas() {
        let mut g = fixture("manual", &EDGES);
        for (i, node) in g.nodes.iter_mut().enumerate() {
            node.position = Some((92. * i as f64, -10.));
        }
        let p = layout(&g, &SIZES).unwrap();
        assert_eq!(p[3].0 - p[1].0, 184.);
    }
    #[test]
    #[ignore = "comparison requires dot on PATH; run with --release --ignored --nocapture"]
    fn compare_engines() {
        use std::{
            io::Write,
            process::{Command, Stdio},
            time::Instant,
        };
        for engine in ["layered", "layout-rs"] {
            let g = fixture(engine, &EDGES);
            let mut p = layout(&g, &SIZES).unwrap();
            let start = Instant::now();
            for _ in 0..1000 {
                assert_eq!(p, layout(&g, &SIZES).unwrap());
            }
            let elapsed = start.elapsed() / 1000;
            nonoverlap(&p);
            println!(
                "{engine}: {elapsed:?} per layout, {:?} pt",
                normalize(&mut p, &SIZES)
            );
        }
        let mut dot = String::from(
            "digraph {node[shape=box,fixedsize=true,label=\"\"];nodesep=0.33333;ranksep=0.33333;",
        );
        for (i, (w, h)) in SIZES.iter().enumerate() {
            dot += &format!("{i}[width={},height={}];", w / 72., h / 72.);
        }
        for (a, b) in EDGES {
            dot += &format!("{a}->{b};");
        }
        dot.push('}');
        let start = Instant::now();
        let mut p = vec![(0., 0.); 6];
        for _ in 0..10 {
            let mut child = Command::new("dot")
                .arg("-Tplain")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            child
                .stdin
                .take()
                .unwrap()
                .write_all(dot.as_bytes())
                .unwrap();
            let output = child.wait_with_output().unwrap();
            assert!(output.status.success());
            for line in String::from_utf8(output.stdout)
                .unwrap()
                .lines()
                .filter(|l| l.starts_with("node "))
            {
                let row = line.split_whitespace().collect::<Vec<_>>();
                p[row[1].parse::<usize>().unwrap()] = (
                    row[2].parse::<f64>().unwrap() * 72.,
                    row[3].parse::<f64>().unwrap() * 72.,
                );
            }
        }
        nonoverlap(&p);
        println!(
            "dot: {:?} per process including launch, {:?} pt",
            start.elapsed() / 10,
            normalize(&mut p, &SIZES)
        );
    }
}
