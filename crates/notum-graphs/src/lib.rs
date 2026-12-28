//! Resolve datasets before measuring text, then place nodes and route edges in points.
#![forbid(unsafe_code)]
mod draw;
mod positions;
pub use notum_model::Graph;
use notum_model::GraphEdge;
use std::error::Error;
type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub type Graphic = notum_graphics::Graphic<(f64, f64)>;

/// The page renderer refuses smaller labels. Try a different placement first.
pub const MIN_LABEL_SCALE: f64 = 0.65;

/// Expand the graph against the same validated data used by charts.
pub fn resolve_with(source: &Graph, tables: &notum_charts::Tables) -> Result<Graph> {
    let mut graph = source.clone();
    if let Some((data, from, to)) = &source.data {
        let rows = tables.get(data)?;
        let field = |name: &str| {
            rows[0]
                .iter()
                .position(|v| v == name)
                .ok_or_else(|| format!("unknown graph field {name}"))
        };
        let (a, b) = (field(from)?, field(to)?);
        if rows.len() > 257 {
            return Err("graph exceeds 256 edges".into());
        }
        let mut node = |name: &str| -> Result<usize> {
            if let Some(index) = graph.nodes.iter().position(|n| n.label == name) {
                return Ok(index);
            }
            let index = graph.nodes.len();
            if index >= 128 {
                return Err("graph exceeds 128 nodes".into());
            }
            graph
                .nodes
                .push(graph.style.node(format!("v{index}"), name.into(), None));
            Ok(index)
        };
        for row in &rows[1..] {
            graph.edges.push(GraphEdge {
                from: node(&row[a])?,
                to: node(&row[b])?,
                label: String::new(),
                directed: true,
            });
        }
    }
    Ok(graph)
}

pub fn labels(g: &Graph) -> impl Iterator<Item = &str> {
    g.nodes
        .iter()
        .map(|n| n.label.as_str())
        .chain(g.edges.iter().map(|e| e.label.as_str()))
        .chain(g.groups.iter().map(|s| s.label.as_str()))
}

/// Place a graph with no vertical limit.
pub fn render_to_width(
    graph: &Graph,
    measurements: &[(f64, f64)],
    max_width: f64,
) -> Result<Graphic> {
    render_to_frame(graph, measurements, max_width, f64::INFINITY)
}

/// Lay out measured labels for a frame in points. Keep the ordinary placement
/// when readable. Return unscaled geometry so the caller can apply its final
/// scale or report a diagram that still cannot fit.
pub fn render_to_frame(
    graph: &Graph,
    measurements: &[(f64, f64)],
    max_width: f64,
    max_height: f64,
) -> Result<Graphic> {
    if graph.nodes.is_empty()
        || labels(graph).count() != measurements.len()
        || graph
            .edges
            .iter()
            .any(|e| e.from >= graph.nodes.len() || e.to >= graph.nodes.len())
    {
        return Err("invalid graph dimensions or endpoints".into());
    }
    let sizes = draw::sizes(graph, &measurements[..graph.nodes.len()]);
    let centers = positions::layout(graph, &sizes)?;
    let mut result = draw::draw(graph, measurements, &sizes, &centers);
    if result.width > max_width
        && graph.groups.is_empty()
        && matches!(graph.layout.as_str(), "force" | "circular")
        && let Some(points) = positions::compact(&centers, &sizes, graph.spacing, max_width)
    {
        let candidate = draw::draw(graph, measurements, &sizes, &points);
        if candidate.width < result.width {
            result = candidate;
        }
    }
    // Score alternatives with the same aspect preference as compact. Decide
    // whether to switch using actual routed bounds, including loops and labels.
    let preferred_height = max_height.min(max_width * 1.25);
    let scale = |g: &Graphic| (max_width / g.width).min(max_height / g.height);
    if graph.groups.is_empty()
        && scale(&result) < MIN_LABEL_SCALE
        && let Some(points) = positions::fit(graph, &centers, &sizes, max_width, preferred_height)
    {
        let candidate = draw::draw(graph, measurements, &sizes, &points);
        if scale(&candidate) > scale(&result) {
            result = candidate;
        }
    }
    if !(result.width > 0.
        && result.height > 0.
        && result.width <= 16384.
        && result.height <= 16384.)
        || result.labels.len() != measurements.len()
    {
        return Err("invalid or oversized graph geometry".into());
    }
    Ok(result)
}
