//! Parse directed or undirected chains in source order. References create
//! implicit nodes, so authors can declare styles before or after the edges.
use super::{Args, Budget, Dataset, Result, quantity, quoted, valid_key};
use notum_model::{Graph, GraphEdge, GraphGroup, GraphStyle, Rgb};
use std::collections::BTreeSet;

fn choice(value: &str, allowed: &[&str]) -> Result<String> {
    if !allowed.contains(&value) {
        return Err(format!(
            "unexpected graph value {value}, expected {}",
            allowed.join(", ")
        ));
    }
    Ok(value.into())
}
fn length(s: &str) -> Result<f64> {
    let v = if s.ends_with("mm") {
        quantity(s, "mm")? * 72. / 25.4
    } else {
        quantity(s, "pt")?
    };
    if v > 4096. {
        return Err("graph length exceeds 4096pt".into());
    }
    Ok(v)
}

const SHAPES: &[&str] = &["rect", "pill", "circle", "diamond", "rounded", "ellipse"];

fn stroke(raw: &str) -> Result<f64> {
    let pt = if raw.ends_with("mm") {
        quantity(raw, "mm")? * 72. / 25.4
    } else {
        quantity(raw.strip_suffix("pt").unwrap_or(raw), "")?
    };
    if pt <= 0. || pt > 64. {
        return Err("expected a graph stroke above 0pt through 64pt".into());
    }
    Ok(pt)
}

pub(super) fn parse(
    data: Option<Dataset>,
    args: &mut Args<'_>,
    body: &str,
    budget: &mut Budget,
    default_theme: bool,
) -> Result<Graph> {
    let layout = choice(
        args.take("layout", "layered"),
        &[
            "layered",
            "layout-rs",
            "tree",
            "circular",
            "grid",
            "force",
            "manual",
        ],
    )?;
    let direction = choice(
        args.take("direction", "down"),
        &["down", "right", "up", "left"],
    )?;
    let routing = choice(
        args.take("routing", "straight"),
        &["straight", "curved", "orthogonal"],
    )?;
    let spacing = length(args.take("spacing", "24pt"))?;
    let width = quantity(args.take("width", "100%"), "%")? / 100.;
    if !(1.0..=512.).contains(&spacing) || width <= 0. || width > 1. {
        return Err("expected graph spacing 1–512pt and width above 0% through 100%".into());
    }
    let columns = if let Some(v) = args.options.remove("columns") {
        if layout != "grid" {
            return Err("graph columns require grid layout".into());
        }
        v.parse::<usize>()
            .ok()
            .filter(|n| (1..=128).contains(n))
            .ok_or("expected 1–128 graph columns")?
    } else {
        0
    };
    let node_color = args.take("node_color", if default_theme { "black" } else { "teal" });
    super::color(node_color)?;
    let style = GraphStyle {
        node_padding_pt: default_theme.then_some(10. / 3.),
        node_shape: choice(args.take("node_shape", "rect"), SHAPES)?,
        node_color: node_color.into(),
        node_fill: args
            .options
            .remove("node_fill")
            .map(super::color)
            .transpose()?
            .or_else(|| default_theme.then_some(Rgb([255; 3]))),
        node_stroke: stroke(args.take("node_stroke", if default_theme { "0.4" } else { "1.1" }))?,
        edge_color: args
            .options
            .remove("edge_color")
            .map(super::color)
            .transpose()?
            .unwrap_or(Rgb(if default_theme { [0; 3] } else { [61, 85, 98] })),
        edge_stroke: stroke(args.take("edge_stroke", if default_theme { "0.4" } else { "1.05" }))?,
    };
    let mut graph = Graph {
        style,
        nodes: vec![],
        edges: vec![],
        groups: vec![],
        layout,
        direction,
        routing,
        spacing,
        width,
        columns,
        data: None,
    };
    let mut input = body;
    if let Some(data) = data {
        let mut opts = arguments(&mut input, "@edge")?;
        let from = quoted(opts.take("from", ""))?;
        let to = quoted(opts.take("to", ""))?;
        opts.finish()?;
        if !input.trim().is_empty() || graph.layout == "manual" {
            return Err("dataset graphs require a single @edge and automatic layout".into());
        }
        graph.data = Some((data, from.into(), to.into()));
    } else {
        Builder {
            graph: &mut graph,
            declared: BTreeSet::new(),
            budget,
        }
        .scope(&mut input, None)?;
        if graph.nodes.is_empty() {
            return Err("graph needs a node".into());
        }
        if graph.layout == "manual" && graph.nodes.iter().any(|n| n.position.is_none()) {
            return Err("manual layout requires x and y for every node".into());
        }
    }
    Ok(graph)
}

fn arguments<'a>(input: &mut &'a str, name: &str) -> Result<Args<'a>> {
    let body = input
        .strip_prefix(name)
        .and_then(|s| s.trim_start().strip_prefix('('))
        .ok_or_else(|| format!("expected {name}(...)"))?;
    let (opts, n) = Args::delimited(body, ')', true)?;
    *input = &body[n..];
    Ok(opts)
}

fn label(s: &str, body: bool, budget: &mut Budget) -> Result<String> {
    if s.len() > 512 || s.is_empty() || s.contains(['\n', '\r']) {
        return Err("expected a short single-line graph label".into());
    }
    let text = if s.starts_with('"') {
        quoted(s)?
    } else if s.starts_with('$') || body {
        s
    } else {
        return Err("expected quoted graph label or $formula$".into());
    };
    if let Some(formula) = text.strip_prefix('$') {
        let expr = formula
            .strip_suffix('$')
            .filter(|s| !s.trim().is_empty() && !s.contains('$'))
            .ok_or("expected one complete math label")?;
        let expr = budget.equation(expr)?;
        if expr.len() > 510 || expr.contains(['\n', '\r']) {
            return Err("expected a short single-line graph label after expansion".into());
        }
        notum_math_syntax::inline_mathml(&expr, "1")?;
        return Ok(format!("${}$", expr));
    }
    Ok(text.into())
}

struct Builder<'a> {
    graph: &'a mut Graph,
    declared: BTreeSet<usize>,
    budget: &'a mut Budget,
}
impl Builder<'_> {
    fn scope(&mut self, input: &mut &str, parent: Option<usize>) -> Result<()> {
        loop {
            *input = input.trim_start();
            if input.is_empty() {
                return if parent.is_none() {
                    Ok(())
                } else {
                    Err("unclosed @group".into())
                };
            }
            if let Some(tail) = input.strip_prefix('}') {
                *input = tail;
                return if parent.is_some() {
                    Ok(())
                } else {
                    Err("unexpected graph brace".into())
                };
            }
            if input.starts_with("//") {
                *input = input.split_once('\n').map_or("", |(_, s)| s);
                continue;
            }
            if input.starts_with("@group") {
                let mut args = arguments(input, "@group")?;
                let name = label(args.required()?, false, self.budget)?;
                args.finish()?;
                *input = input
                    .trim_start()
                    .strip_prefix('{')
                    .ok_or("expected @group body")?;
                let index = self.graph.groups.len();
                if index >= 16 || name.len() > 128 {
                    return Err("maximum 16 groups with labels up to 128 bytes".into());
                }
                self.graph.groups.push(GraphGroup {
                    label: name,
                    parent,
                });
                self.scope(input, Some(index))?;
                if !self.graph.nodes.iter().any(|n| n.group == Some(index))
                    && self.graph.groups.len() == index + 1
                {
                    return Err("empty graph group".into());
                }
            } else if input.starts_with("@node") {
                self.node(input, parent)?;
            } else {
                self.chain(input, parent)?;
            }
        }
    }

    fn index(&mut self, id: &str, group: Option<usize>) -> Result<usize> {
        if !valid_key(id) {
            return Err(format!("invalid graph node {id}"));
        }
        if let Some(i) = self.graph.nodes.iter().position(|n| n.id == id) {
            let existing = &mut self.graph.nodes[i];
            if let Some(g) = group {
                if existing.group.is_some_and(|v| v != g) {
                    return Err(format!("node {id} belongs to multiple groups"));
                }
                existing.group = Some(g);
            }
            return Ok(i);
        }
        let i = self.graph.nodes.len();
        if i >= 128 {
            return Err("maximum 128 graph nodes".into());
        }
        self.graph
            .nodes
            .push(self.graph.style.node(id.into(), id.into(), group));
        Ok(i)
    }

    fn node(&mut self, input: &mut &str, group: Option<usize>) -> Result<()> {
        let mut args = arguments(input, "@node")?;
        let id = args.required()?;
        let i = self.index(id, group)?;
        if !self.declared.insert(i) {
            return Err(format!("duplicate @node {id}"));
        }
        let n = &mut self.graph.nodes[i];
        if let Some(value) = args.options.remove("shape") {
            n.shape = choice(value, SHAPES)?;
        }
        if let Some(value) = args.options.remove("color") {
            super::color(value)?;
            n.color = value.into();
        }
        if let Some(value) = args.options.remove("fill") {
            n.fill = Some(super::color(value)?);
        }
        if let Some(value) = args.options.remove("stroke") {
            n.stroke = stroke(value)?;
        }
        match (args.options.remove("x"), args.options.remove("y")) {
            (Some(x), Some(y)) if self.graph.layout == "manual" => {
                n.position = Some((length(x)?, length(y)?))
            }
            (None, None) => {}
            _ => return Err("supply both x and y in a manual layout".into()),
        }
        if let Some(s) = args.options.remove("label") {
            n.label = label(s, false, self.budget)?;
        } else if let Some(body) = input.trim_start().strip_prefix('{') {
            let mut depth = 1usize;
            let mut escaped = false;
            let end = body
                .char_indices()
                .find_map(|(i, c)| {
                    if escaped {
                        escaped = false;
                        return None;
                    }
                    match c {
                        '\\' => escaped = true,
                        '{' => depth += 1,
                        '}' => depth -= 1,
                        _ => {}
                    }
                    (depth == 0).then_some(i)
                })
                .ok_or("missing closing brace for @node")?;
            n.label = label(body[..end].trim(), true, self.budget)?;
            *input = &body[end + 1..];
        }
        args.finish()
    }

    fn chain(&mut self, input: &mut &str, group: Option<usize>) -> Result<()> {
        let mut from = self.index(identifier(input)?, group)?;
        loop {
            let rest = input.trim_start_matches([' ', '\t']);
            let directed = if rest.starts_with("->") {
                true
            } else if rest.starts_with("--") {
                false
            } else if rest.is_empty()
                || rest.starts_with(['\n', '\r', '}', '@'])
                || rest.starts_with("//")
            {
                return Ok(());
            } else {
                return Err("expected -> or -- between graph nodes".into());
            };
            *input = rest[2..].trim_start_matches([' ', '\t']);
            let to = self.index(identifier(input)?, group)?;
            if self.graph.edges.len() >= 256 {
                return Err("maximum 256 graph edges".into());
            }
            let text = if let Some(rest) = input.trim_start_matches([' ', '\t']).strip_prefix('[') {
                let (mut args, n) = Args::delimited(rest, ']', true)?;
                *input = &rest[n..];
                let s = label(args.take("label", ""), false, self.budget)?;
                args.finish()?;
                s
            } else {
                String::new()
            };
            self.graph.edges.push(GraphEdge {
                from,
                to,
                directed,
                label: text,
            });
            from = to;
        }
    }
}

fn identifier<'a>(input: &mut &'a str) -> Result<&'a str> {
    let n = input
        .char_indices()
        .find(|(i, c)| {
            c.is_whitespace()
                || matches!(c, ']' | '[' | '}' | '@')
                || (*c == '-' && (input[*i..].starts_with("->") || input[*i..].starts_with("--")))
        })
        .map_or(input.len(), |(i, _)| i);
    if n == 0 {
        return Err("expected graph node identifier".into());
    }
    let (name, tail) = input.split_at(n);
    *input = tail;
    Ok(name)
}
