//! Graphs and technical figures share vector geometry and native labels.
//! Keep labels separate from paths so they retain their MathML and PDF text.
use super::*;
use notum_graphs::{Graph, MIN_LABEL_SCALE};
use serde_json::json;
use std::borrow::Cow;

#[derive(Default)]
struct Label {
    w: f64,
    h: f64,
    baseline: f64,
    svg: String,
    ink: Drawing,
}
struct Caption<'a> {
    role: &'static str,
    index: usize,
    text: &'a str,
    math: bool,
    size_pt: Option<f64>,
    paint: notum_draw::LabelPaint,
}
fn typeset(
    fonts: &mut Fonts,
    math: &[u8],
    b: &Block,
    labels: &[Caption<'_>],
    scale: f64,
) -> Result<Vec<Label>> {
    let mut out = Vec::new();
    for (i, caption) in labels.iter().enumerate() {
        let text = caption.text;
        let size = caption.size_pt.unwrap_or(
            if caption.role == "graph-node"
                || (caption.role == "draw-label"
                    && b.artwork.as_ref().is_some_and(|spec| spec.default_theme))
            {
                10.
            } else {
                8.5
            },
        ) * scale;
        let label = if text.is_empty() {
            Label::default()
        } else if caption.math
            && let Some(expr) = text.strip_prefix('$').and_then(|s| s.strip_suffix('$'))
        {
            let id = format!("900000{:06}{i:04}", b.node.0);
            let ml = notum_math_syntax::inline_tree(expr, &id, false)?;
            let eq = display::from_tree(math, &ml, size, None)?;
            Label {
                w: eq.w,
                h: eq.up + eq.down,
                baseline: 0.,
                svg: eq.svg,
                ink: eq.ink,
            }
        } else {
            let (w, svg, ink) =
                fonts.draw_word(usize::from(caption.role == "graph-group"), text, size)?;
            Label {
                w,
                h: size,
                baseline: size * 0.31,
                svg,
                ink,
            }
        };
        out.push(label);
    }
    Ok(out)
}

pub(super) struct Diagram {
    pub svg: String,
    pub bounds: Bounds,
    pub ink: Drawing,
    circuit: Option<notum_draw::Connectivity>,
}

pub(super) fn diagram(
    fonts: &mut Fonts,
    math: &[u8],
    b: &Block,
    graph: Option<&Graph>,
    cw: f64,
    space: f64,
) -> Result<Diagram> {
    compose_diagram(fonts, math, b, graph, cw, space, space)
}

fn compose_diagram(
    fonts: &mut Fonts,
    math: &[u8],
    b: &Block,
    graph: Option<&Graph>,
    cw: f64,
    space: f64,
    graph_height: f64,
) -> Result<Diagram> {
    let artwork;
    let mut circuit = None;
    let mut captions = vec![];
    let (kind, mut metadata, max_width, graphic, measured_labels) = if let Some(g) = graph {
        for (i, text) in notum_graphs::labels(g).enumerate() {
            let (role, index) = if i < g.nodes.len() {
                ("graph-node", i)
            } else if i < g.nodes.len() + g.edges.len() {
                ("graph-edge", i - g.nodes.len())
            } else {
                ("graph-group", i - g.nodes.len() - g.edges.len())
            };
            captions.push(Caption {
                role,
                index,
                text,
                size_pt: None,
                paint: Default::default(),
                math: g.data.is_none() && role != "graph-group",
            });
        }
        let labels = typeset(fonts, math, b, &captions, 1.)?;
        let measured = labels.iter().map(|l| (l.w, l.h)).collect::<Vec<_>>();
        let height = graph_height.min(b.max_height_pt.unwrap_or(f64::INFINITY));
        let graphic = notum_graphs::render_to_frame(g, &measured, cw * g.width, height)?;
        let metadata = json!({
            "layout":g.layout,
            "nodes":g.nodes.iter().map(|n|json!({"id":n.id,"label":n.label,"group":n.group})).collect::<Vec<_>>(),
            "edges":g.edges.iter().map(|e|json!({"from":g.nodes[e.from].id,"to":g.nodes[e.to].id,"directed":e.directed,"label":e.label})).collect::<Vec<_>>(),
            "groups":g.groups.iter().map(|v|json!({"label":v.label,"parent":v.parent})).collect::<Vec<_>>()
        });
        ("graph", metadata, cw * g.width, graphic, Some(labels))
    } else {
        let spec = b.artwork.as_ref().ok_or("missing vector figure")?;
        let w = cw * spec.width;
        let mut label_paint = std::collections::BTreeMap::new();
        let mut label_sizes = std::collections::BTreeMap::new();
        let (kind, role, metadata) = if let Some(axes) = &spec.axes {
            artwork = notum_plots::render_themed(&spec.body, axes, w, spec.default_theme)?;
            (
                "plot",
                "plot-label",
                json!({"domain":axes.domain,"range":axes.range,"grid":axes.grid,"height_pt":axes.height_pt,"width":spec.width,"source":spec.body}),
            )
        } else {
            let drawing =
                notum_draw::render_detailed(&spec.body, spec.default_theme, spec.high_detail)?;
            artwork = drawing.graphic;
            label_sizes = drawing.label_sizes;
            label_paint = drawing.label_paint;
            circuit = drawing.circuit;
            let mut data = json!({"width":spec.width,"source":spec.body});
            if let Some(connections) = &circuit {
                data["circuit"] = serde_json::to_value(connections)?;
            }
            ("draw", "draw-label", data)
        };
        let mut positions = Vec::new();
        for (index, (text, x, y)) in artwork.labels.iter().enumerate() {
            captions.push(Caption {
                role,
                index,
                text,
                paint: label_paint.get(&index).copied().unwrap_or_default(),
                size_pt: label_sizes.get(&index).copied(),
                math: true,
            });
            positions.push((*x, *y));
        }
        let graphic = notum_graphics::Graphic {
            width: artwork.width,
            height: artwork.height,
            svg: artwork.svg,
            labels: positions,
        };
        (kind, metadata, w, graphic, None)
    };
    // Crop a panorama once, then shift the right page by exactly one trim width.
    let frame = match b.bleed {
        Some(Bleed::Left | Bleed::Right) => 2. * cw,
        _ => cw,
    };
    let mut scale = if b.bleed.is_some() {
        (frame / graphic.width).max(space / graphic.height)
    } else {
        (max_width / graphic.width).min(1.)
    };
    if let Some(height) = b.max_height_pt {
        scale = scale.min(height / graphic.height);
    }
    if graph.is_some_and(|g| {
        matches!(g.layout.as_str(), "force" | "circular")
            || (g.layout == "grid" && g.columns == 0 && g.groups.is_empty())
    }) {
        scale = scale.min(space / graphic.height);
    }
    if scale < MIN_LABEL_SCALE {
        return Err(
            format!("{kind} labels too small to fit, use a smaller canvas or span: all").into(),
        );
    }
    let labels = match measured_labels {
        Some(labels) if scale == 1. => labels,
        _ => typeset(fonts, math, b, &captions, scale)?,
    };
    let x0 = (frame - scale * graphic.width) * b.graphic_align.unwrap_or(0.5)
        - if b.bleed == Some(Bleed::Right) {
            cw
        } else {
            0.
        };
    let y0 = if b.bleed.is_some() {
        (space - scale * graphic.height) / 2.
    } else {
        5.
    };
    // Match page metadata ordering, including nested graph nodes and edges.
    metadata.sort_all_objects();
    let vector = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{}" height="{}"><metadata data-role="{kind}-data">{}</metadata>{}</svg>"#,
        graphic.width,
        graphic.height,
        esc(&metadata.to_string()),
        graphic.svg
    );
    let mut svg = format!(
        r#"<g data-role="vector" transform="translate({x0} {y0}) scale({scale})">{vector}</g>"#
    );
    let mut ink = Drawing::default();
    if fonts.printing() {
        ink.put(
            x0,
            y0,
            Drawing::one(Paint::Vector {
                source: vector,
                scale,
            }),
        );
    }
    for ((caption, label), (cx, cy)) in captions.iter().zip(labels).zip(graphic.labels) {
        if label.svg.is_empty() {
            continue;
        }
        let mut label = label;
        if let Some([r, g, b]) = caption.paint.color {
            let color = format!("#{r:02x}{g:02x}{b:02x}");
            label.svg = format!(r#"<g fill="{color}">{}</g>"#, label.svg);
            label.ink = label.ink.fill(color);
        }
        let degrees = caption.paint.degrees;
        let rotated = degrees != 0.;
        let x = x0 + cx * scale - if rotated { 0. } else { label.w / 2. };
        let dy = if label.baseline == 0. {
            -label.h / 2.
        } else {
            label.baseline
        };
        let y = y0 + cy * scale + if rotated { 0. } else { dy };
        if rotated {
            let dx = -label.w / 2.;
            label.svg = format!(
                r#"<g transform="rotate({degrees})"><g transform="translate({dx} {dy})">{}</g></g>"#,
                label.svg
            );
            let mut centered = Drawing::default();
            centered.put(dx, dy, label.ink);
            label.ink = Drawing::one(Paint::Rotate(degrees, centered));
        }
        write!(
            svg,
            r#"<g data-role="{}" data-index="{}" aria-label="{}" transform="translate({x} {y})">{}</g>"#,
            caption.role,
            caption.index,
            esc(caption.text),
            label.svg
        )?;
        ink.put(x, y, label.ink);
    }
    Ok(Diagram {
        svg,
        bounds: if b.bleed.is_some() {
            Bounds {
                x: 0.,
                y: 0.,
                width: cw,
                height: space,
            }
        } else {
            Bounds {
                x: x0,
                y: y0,
                width: graphic.width * scale,
                height: graphic.height * scale,
            }
        },
        ink,
        circuit,
    })
}

fn circuit_table(out: &mut String, circuit: &notum_draw::Connectivity, b: &Block) -> Result<()> {
    if circuit.components.is_empty() {
        return Ok(());
    }
    out.push_str("<details><summary>Circuit connections</summary><table><thead><tr><th>Component</th><th>Label</th><th>Terminal and net</th></tr></thead><tbody>");
    for (i, part) in circuit.components.iter().enumerate() {
        write!(out, "<tr><th scope=\"row\">{}", esc(&part.kind))?;
        if let Some(name) = &part.name {
            write!(out, " {}", esc(name))?;
        } else {
            write!(out, " #{}", i + 1)?;
        }
        out.push_str("</th><td>");
        if let Some(label) = &part.label {
            if let Some(expr) = label.strip_prefix('$').and_then(|s| s.strip_suffix('$')) {
                out.push_str(&notum_math_syntax::inline_mathml(
                    expr,
                    &format!("920000{:06}{i:04}", b.node.0),
                )?);
            } else {
                out.push_str(&esc(label));
            }
        }
        out.push_str("</td><td>");
        for (j, (pin, &net)) in part.pins.iter().enumerate() {
            if j > 0 {
                out.push_str(", ");
            }
            write!(out, "{} → ", esc(pin))?;
            if let Some(name) = circuit.nets[net].first() {
                out.push_str(&esc(name));
            } else {
                write!(out, "#{}", net + 1)?;
            }
        }
        out.push_str("</td></tr>");
    }
    out.push_str("</tbody></table>");
    // Show aliases once per net, even on a rail with hundreds of pins.
    for aliases in circuit.nets.iter().filter(|names| names.len() > 1) {
        write!(out, "<p>{}</p>", esc(&aliases.join(" = ")))?;
    }
    out.push_str("</details>");
    Ok(())
}

fn figure_measure(b: &Block, sheet: notum_parser::PageGeometry) -> (f64, f64) {
    match b.bleed {
        Some(mode) => (
            sheet.width_mm * MM * if mode == Bleed::Spread { 2. } else { 1. },
            sheet.height_mm * MM,
        ),
        None => (
            (sheet.width_mm - 2. * sheet.margin_x_mm) * MM,
            f64::INFINITY,
        ),
    }
}

/// Load embedded faces once per article, even for many diagrams.
pub struct FigureFonts {
    data: Vec<Cow<'static, [u8]>>,
    math: Cow<'static, [u8]>,
}
impl FigureFonts {
    pub fn for_families(text: &str, math: &str) -> Result<Self> {
        Self::for_project(text, math, &notum_assets::ProjectFonts::default())
    }
    pub fn for_project(text: &str, math: &str, fonts: &notum_assets::ProjectFonts) -> Result<Self> {
        let faces = std::env::var_os("NOTUM_FONT_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_default();
        Ok(Self {
            data: fonts.text(&faces, text)?,
            math: fonts.math(&faces, math)?,
        })
    }

    /// Compose one prepared illustration for a separate print asset. Keep the
    /// caption and its links in the enclosing document. Full-page drawings use
    /// the same sheet crop as the HTML article.
    pub fn standalone(
        &self,
        b: &Block,
        resources: &Resources,
        paper: &Paper,
        sheet: notum_parser::PageGeometry,
    ) -> Result<FixedPage> {
        let set = FontSet::from_bytes(&self.data)?;
        let mut fonts = set.cached_session(None, &paper.features)?;
        fonts.set_language(paper.language.as_deref())?;
        fonts.record_drawing();
        let (measure, space) = figure_measure(b, sheet);
        let (_, bounds, graphic) =
            figure_content(&mut fonts, &self.math, b, resources, measure, space, true)?;
        let mut ink = Drawing::default();
        ink.put(-bounds.x, -bounds.y, graphic);
        Ok(FixedPage {
            project_fonts: resources.fonts.identity().map(str::to_owned),
            font: paper.font.clone(),
            math_font: paper.math_font.clone(),
            width: bounds.width,
            height: bounds.height,
            language: paper.language.clone().unwrap_or_else(|| "en".into()),
            lines: vec![Placed {
                id: Some(b.id.clone()),
                role: "figure".into(),
                language: b.language.clone(),
                label: b.alt.as_ref().unwrap_or(&b.text).clone(),
                anchor: false,
                bounds: Bounds {
                    x: 0.,
                    y: 0.,
                    ..bounds
                },
                source: Some(b.span.clone()),
                ink,
            }],
        })
    }

    /// Reflowable articles include a standalone vector view and a relationship list.
    pub fn html_prepared(
        &self,
        b: &Block,
        resources: &Resources,
        alt: &str,
        paper: &Paper,
    ) -> Result<String> {
        self.html_prepared_on(b, resources, alt, paper, paper.opening_geometry())
    }

    /// Preserve the active sheet's crop for full-page artwork in a logical article.
    pub fn html_prepared_on(
        &self,
        b: &Block,
        resources: &Resources,
        alt: &str,
        paper: &Paper,
        sheet: notum_parser::PageGeometry,
    ) -> Result<String> {
        let graph = resources.graph(b);
        let set = FontSet::from_bytes(&self.data)?;
        let mut fonts = set.cached_session(None, &paper.features)?;
        fonts.set_language(paper.language.as_deref())?;
        let (width, space) = figure_measure(b, sheet);
        // Prefer the sheet's network placement without shrinking the article's
        // labels to a page height. The HTML figure can grow vertically.
        let height = (sheet.height_mm - 2. * sheet.margin_y_mm) * MM;
        let d = compose_diagram(&mut fonts, &self.math, b, graph, width, space, height)?;
        let prefix = format!("graph!{}-", b.node.0);
        let mut out = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" role="img" aria-label="{}" viewBox="0 0 {width} {}" style="width:100%"><defs>"#,
            esc(alt),
            if b.bleed.is_some() {
                space
            } else {
                d.bounds.height + 10.
            }
        );
        for ((face, id), path) in fonts.paths() {
            write!(out, r#"<path id="{prefix}f{face}-{id}" d="{path}"/>"#)?;
        }
        out.push_str("</defs>");
        out.push_str(&d.svg.replace("href=\"#f", &format!("href=\"#{prefix}f")));
        out.push_str("</svg>");
        if let Some(spec) = &b.artwork {
            if let Some(circuit) = &d.circuit {
                circuit_table(&mut out, circuit, b)?;
            }
            let label = if spec.axes.is_some() {
                "Plot expressions"
            } else {
                "Drawing instructions"
            };
            write!(
                out,
                "<details><summary>{label}</summary><pre>{}</pre></details>",
                esc(&spec.body)
            )?;
            return Ok(out);
        }
        let graph = graph.ok_or("missing graph")?;
        out.push_str("<details><summary>Nodes and connections</summary><ul>");
        let accessible = |text: &str, i: usize| -> Result<String> {
            if graph.data.is_none()
                && let Some(expr) = text.strip_prefix('$').and_then(|s| s.strip_suffix('$'))
            {
                return Ok(notum_math_syntax::inline_mathml(
                    expr,
                    &format!("910000{:06}{i:04}", b.node.0),
                )?);
            }
            Ok(esc(text).into_owned())
        };
        for (i, n) in graph.nodes.iter().enumerate() {
            write!(out, "<li>{}", accessible(&n.label, i)?)?;
            if let Some(group) = n.group {
                write!(out, " ({})", esc(&graph.groups[group].label))?;
            }
            out.push_str("</li>");
        }
        out.push_str("</ul>");
        if !graph.edges.is_empty() {
            out.push_str("<table><thead><tr><th>From</th><th>Connection</th><th>To</th><th>Label</th></tr></thead><tbody>");
            for (j, e) in graph.edges.iter().enumerate() {
                write!(
                    out,
                    "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                    esc(&graph.nodes[e.from].label),
                    if e.directed { "directed" } else { "undirected" },
                    esc(&graph.nodes[e.to].label),
                    accessible(&e.label, graph.nodes.len() + j)?
                )?;
            }
            out.push_str("</tbody></table>");
        }
        out.push_str("</details>");
        Ok(out)
    }
}
