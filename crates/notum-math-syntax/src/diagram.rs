//! A restricted tikzcd grid lowers to Presentation MathML. Objects occupy
//! even rows/columns. The intervening cells carry labelled morphisms.
use super::{Element, Formula, Row, dimensions};
use std::collections::BTreeMap;

type Point = (usize, usize);
type Nodes = Vec<Element>;
const END: &str = r"\end{tikzcd}";
const LEGACY_END: &str = r"\end{diagram}";

fn coordinate(value: &str) -> Result<Point, String> {
    let parse = |part: &str| {
        part.trim()
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=32).contains(n))
            .map(|n| n - 1)
            .ok_or("invalid tikzcd coordinate")
    };
    let (row, col) = value
        .trim()
        .split_once('-')
        .ok_or("expected tikzcd row-column")?;
    Ok((parse(row)?, parse(col)?))
}

fn direction(from: Point, to: Point) -> Result<&'static str, String> {
    match (
        to.0 as isize - from.0 as isize,
        to.1 as isize - from.1 as isize,
    ) {
        (0, 1) => Ok("r"),
        (0, -1) => Ok("l"),
        (0, 2) => Ok("rr"),
        (0, -2) => Ok("ll"),
        (1, 0) => Ok("d"),
        (-1, 0) => Ok("u"),
        (1, 1) => Ok("dr"),
        (1, -1) => Ok("dl"),
        (-1, 1) => Ok("ur"),
        (-1, -1) => Ok("ul"),
        _ => Err("unsupported tikzcd arrow endpoints".into()),
    }
}

fn arrow_command(name: &str) -> bool {
    matches!(name, "arrow" | "ar" | "rar" | "lar" | "uar" | "dar")
}

fn arrow_glyph(dir: &str, style: &str) -> Result<(isize, isize, char), String> {
    let (dy, dx, glyph) = match dir {
        "r" => (0, 1, '→'),
        "l" => (0, -1, '←'),
        "rr" => (0, 2, '→'),
        "ll" => (0, -2, '←'),
        "d" => (1, 0, '↓'),
        "u" => (-1, 0, '↑'),
        "dr" | "rd" => (1, 1, '↘'),
        "ur" | "ru" => (-1, 1, '↗'),
        "dl" | "ld" => (1, -1, '↙'),
        "ul" | "lu" => (-1, -1, '↖'),
        _ => return Err("tikzcd expects a direction to a neighbouring cell".into()),
    };
    let glyph = match (dir, style) {
        (_, "") => glyph,
        ("r" | "l", "equal") => '=',
        ("d" | "u", "equal") => '∥',
        ("r", "hook" | "hookrightarrow") => '↪',
        ("l", "hook" | "hookleftarrow") => '↩',
        ("r", "mapsto") => '↦',
        ("l", "mapsto") => '↤',
        ("r", "two heads" | "twoheadrightarrow") => '↠',
        ("l", "two heads" | "twoheadleftarrow") => '↞',
        _ => {
            return Err(format!(
                "unsupported tikzcd arrow style {style} for direction {dir}"
            ));
        }
    };
    Ok((dy, dx, glyph))
}

struct Edge {
    from: Point,
    to: Point,
    nodes: Nodes,
}

impl Formula<'_, '_> {
    pub(super) fn diagram_boundary(&self) -> bool {
        self.input.starts_with('&')
            || self.input.starts_with(r"\&")
            || self.input.starts_with(r"\\")
            || self.input.starts_with(END)
            || self.next_command().is_some_and(arrow_command)
    }

    fn diagram_arrow(
        &mut self,
        depth: usize,
        origin: Point,
        command: &str,
        legacy: bool,
    ) -> Result<Edge, String> {
        let source = self.len - self.input.len();
        self.input = &self.input[command.len() + 1..];
        let mut dir = match command {
            "ar" | "arrow" => "",
            _ => &command[..1],
        };
        let mut swap = false;
        let mut style = "";
        let (mut from, mut to) = (None, None);
        let start = self.output.len();
        let mut has_label = false;
        // Both \arrow[r, "f"'] and \arrow{r}[swap]{f} are common.
        loop {
            if self.peek() == Some('{') {
                if dir.is_empty() {
                    dir = self.literal("arrow direction")?.trim();
                    if legacy {
                        let (point, side) = dir.split_once(',').unwrap_or((dir, ""));
                        dir = match point.trim() {
                            "e" => "r",
                            "w" => "l",
                            "n" => "u",
                            "s" => "d",
                            "ne" => "ur",
                            "nw" => "ul",
                            "se" => "dr",
                            "sw" => "dl",
                            _ => {
                                return Err("expected a compass direction for diagram arrow".into());
                            }
                        };
                        swap = match side.trim() {
                            "" | "t" => false,
                            "b" => true,
                            _ => return Err("unsupported diagram label side".into()),
                        };
                    }
                    if dir.is_empty() {
                        return Err("empty tikzcd direction".into());
                    }
                    continue;
                }
                if has_label {
                    return Err("multiple tikzcd labels on one arrow".into());
                }
                if let Some(tail) = self.input.strip_prefix("{}") {
                    self.input = tail;
                } else {
                    self.group(depth + 1)?;
                    has_label = true;
                }
                break;
            }
            if !self.input.starts_with('[') {
                break;
            }
            self.input = &self.input[1..];
            loop {
                if self.peek() == Some('"') {
                    if has_label {
                        return Err("multiple tikzcd labels on one arrow".into());
                    }
                    self.input = &self.input[1..];
                    if self.peek() != Some('"') {
                        self.row(depth + 1, Row::DiagramLabel)?;
                        self.wrap("mrow", start);
                        has_label = true;
                    }
                    self.input = self
                        .input
                        .strip_prefix('"')
                        .ok_or("unclosed tikzcd label")?;
                    if self.peek() == Some('\'') {
                        swap = true;
                        self.input = &self.input[1..];
                    }
                } else {
                    let i = self
                        .input
                        .find([',', ']'])
                        .ok_or("unclosed tikzcd arrow options")?;
                    let opt = self.input[..i].trim();
                    self.input = &self.input[i..];
                    match opt {
                        "swap" => swap = true,
                        s if s.starts_with("from=") && from.is_none() => {
                            from = Some(coordinate(&s[5..])?)
                        }
                        s if s.starts_with("to=") && to.is_none() => {
                            to = Some(coordinate(&s[3..])?)
                        }
                        "" => {}
                        s if dir.is_empty() && s.bytes().all(|b| b"lrud".contains(&b)) => dir = s,
                        s if style.is_empty() => style = s,
                        _ => return Err(format!("unsupported tikzcd arrow option {opt}")),
                    }
                }
                match self.peek() {
                    Some(',') => self.input = &self.input[1..],
                    Some(']') => {
                        self.input = &self.input[1..];
                        break;
                    }
                    _ => return Err("expected a comma or ] after tikzcd option".into()),
                }
            }
        }
        let from = from.unwrap_or(origin);
        if let Some(target) = to {
            if !dir.is_empty() {
                return Err("tikzcd arrow specifies both direction and destination".into());
            }
            dir = direction(from, target)?;
        }
        let (dy, dx, glyph) = arrow_glyph(dir, style)?;
        let to = (
            from.0
                .checked_add_signed(dy)
                .ok_or("tikzcd arrow above grid")?,
            from.1
                .checked_add_signed(dx)
                .ok_or("tikzcd arrow left of grid")?,
        );
        let label = self.output.split_off(start);
        self.output.push(glyph);
        let horizontal = dy == 0;
        self.wrap_with(
            "mo",
            start,
            if dx.unsigned_abs() == 2 {
                r#" stretchy="true" data-arrow-width="2em""#
            } else if horizontal {
                r#" stretchy="true""#
            } else if dx == 0 && style.is_empty() {
                r#" minsize="1.35em""#
            } else {
                ""
            },
        );
        self.mark(source);
        if has_label {
            if horizontal {
                self.output.extend(label);
                self.wrap(if (dx > 0) ^ swap { "mover" } else { "munder" }, start);
            } else {
                let left = (dy < 0) ^ swap;
                let arrow = self.output.split_off(start);
                self.output.extend(label);
                self.wrap_with("mstyle", start, r#" scriptlevel="1""#);
                if left {
                    self.output.extend(arrow);
                } else {
                    let label = self.output.split_off(start);
                    self.output.extend(arrow);
                    self.output.extend(label);
                }
                self.wrap_with(
                    "mrow",
                    start,
                    if left {
                        r#" data-label-side="left""#
                    } else {
                        r#" data-label-side="right""#
                    },
                );
            }
        }
        Ok(Edge {
            from,
            to,
            nodes: self.output.split_off(start),
        })
    }

    pub(super) fn diagram(&mut self, depth: usize, legacy: bool) -> Result<(), String> {
        let end = if legacy { LEGACY_END } else { END };
        let mut separator = "&";
        let mut col_gap = "0.32em".to_owned();
        let mut row_gap = "0.12em".to_owned();
        if !legacy && self.peek() == Some('[') {
            let (spec, tail) = self.input[1..]
                .split_once(']')
                .ok_or("unclosed tikzcd settings")?;
            self.input = tail;
            for option in spec.split(',') {
                let (key, value) = option
                    .split_once('=')
                    .ok_or("expected tikzcd setting=value")?;
                let value = value.trim();
                match key.trim() {
                    "ampersand replacement" if value == r"\&" => separator = r"\&",
                    "column sep" | "row sep" | "sep" => {
                        // A gap spans two MathML boundaries, one on either side of the arrow.
                        let gap = match value {
                            "tiny" => "0em".to_owned(),
                            "small" => "0.1em".to_owned(),
                            "large" => "0.7em".to_owned(),
                            _ => {
                                let parsed = dimensions::length(value)?;
                                let (n, units) = parsed.split_at(parsed.len() - 2);
                                let n =
                                    n.parse::<f64>().map_err(|_| "invalid tikzcd separation")?;
                                if n < 0. {
                                    return Err("negative tikzcd separation".into());
                                }
                                format!("{}{units}", n * 0.5)
                            }
                        };
                        if key.trim() != "row sep" {
                            col_gap = gap.clone()
                        }
                        if key.trim() != "column sep" {
                            row_gap = gap
                        }
                    }
                    _ => return Err(format!("unsupported tikzcd setting {option}")),
                }
            }
        }

        let start = self.output.len();
        let mut extra_gaps = BTreeMap::new();
        let mut objects = BTreeMap::new();
        let mut edges = BTreeMap::new();
        let (mut row, mut col, mut columns) = (0, 0, 0);
        loop {
            if row >= 32 || col >= 32 {
                return Err("tikzcd grid exceeds 32 rows or columns".into());
            }
            let pos = (row, col);
            self.peek();
            if legacy {
                if self.next_command() != Some("node") {
                    return Err(r"expected \node in diagram".into());
                }
                self.input = self.input[5..].trim_start();
                if let Some(rest) = self.input.strip_prefix("{}") {
                    self.input = rest;
                } else {
                    self.group(depth + 1)?;
                }
                self.peek();
            }
            while (!legacy && !self.diagram_boundary())
                || self.next_command().is_some_and(arrow_command)
            {
                if let Some(command) = self.next_command().filter(|c| arrow_command(c)) {
                    let edge = self.diagram_arrow(depth + 1, pos, command, legacy)?;
                    let slot = (edge.from.0 + edge.to.0, edge.from.1 + edge.to.1);
                    if edges.insert(slot, edge).is_some() {
                        return Err("tikzcd arrows occupy the same grid slot".into());
                    }
                } else if let Some(tail) = self.input.strip_prefix("{}") {
                    self.input = tail;
                } else {
                    self.row(depth + 1, Row::Diagram)?;
                }
                self.peek();
            }
            if self.output.len() > start {
                self.wrap("mrow", start);
                objects.insert(pos, self.output.split_off(start));
            }
            columns = columns.max(col + 1);
            if legacy && self.next_command() == Some("node") {
                col += 1;
            } else if !legacy && let Some(tail) = self.input.strip_prefix(separator) {
                self.input = tail;
                if let Some(s) = tail.strip_prefix('[') {
                    let (value, tail) = s.split_once(']').ok_or("unclosed tikzcd column gap")?;
                    let width = dimensions::length(value)?;
                    if width.starts_with('-') {
                        return Err("negative tikzcd column gap".into());
                    }
                    extra_gaps.insert((row * 2, col * 2 + 1), width);
                    self.input = tail;
                }
                col += 1;
            } else {
                if let Some(tail) = self.input.strip_prefix(r"\\") {
                    self.input = tail.trim_start();
                    if !self.input.starts_with(end) {
                        row += 1;
                        col = 0;
                        continue;
                    }
                }
                self.input = self
                    .input
                    .strip_prefix(end)
                    .ok_or("expected tikzcd separator or end")?;
                break;
            }
        }
        if objects.is_empty() {
            return Err("empty tikzcd diagram".into());
        }
        for (&(i, j), edge) in &edges {
            if !objects.contains_key(&edge.from) || !objects.contains_key(&edge.to) {
                return Err("tikzcd arrow requires a source and destination object".into());
            }
            if i % 2 == 0 && j % 2 == 0 && objects.contains_key(&(i / 2, j / 2)) {
                return Err("tikzcd arrow would cover a diagram object".into());
            }
        }
        for i in 0..=2 * row {
            let row_start = self.output.len();
            for j in 0..columns * 2 - 1 {
                let cell = self.output.len();
                let mut attrs = String::new();
                if let Some(edge) = edges.remove(&(i, j)) {
                    attrs = format!(
                        r#" data-from="{}-{}" data-to="{}-{}""#,
                        edge.from.0 + 1,
                        edge.from.1 + 1,
                        edge.to.0 + 1,
                        edge.to.1 + 1
                    );
                    let mut nodes = edge.nodes;
                    // Widen the shaft to the requested minimum separation,
                    // retaining the annotation as a normal math subtree.
                    if let Some(width) = extra_gaps.remove(&(i, j)) {
                        let base = &mut nodes[0];
                        let arrow = if base.has_tag_name("mo") {
                            base
                        } else {
                            &mut base.children[0]
                        };
                        if !matches!(arrow.text(), Some("→" | "←")) {
                            return Err(
                                "tikzcd explicit column gap requires a horizontal arrow".into()
                            );
                        }
                        arrow.attributes.push(("data-arrow-width".into(), width));
                    }
                    self.output.extend(nodes);
                } else if i % 2 == 0
                    && j % 2 == 0
                    && let Some(obj) = objects.remove(&(i / 2, j / 2))
                {
                    self.output.extend(obj);
                } else if let Some(width) = extra_gaps.remove(&(i, j)) {
                    self.wrap_with("mspace", cell, &format!(r#" width="{width}""#));
                } else {
                    self.empty_base()
                }
                self.wrap_with("mtd", cell, &attrs);
            }
            self.wrap("mtr", row_start);
        }
        self.wrap_with(
            "mtable",
            start,
            &format!(
                r#" data-diagram="commutative" columnspacing="{col_gap}" rowspacing="{row_gap}""#
            ),
        );
        Ok(())
    }
}
