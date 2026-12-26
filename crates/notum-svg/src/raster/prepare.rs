//! Keep the original page immutable. In a private copy, let usvg resolve
//! group transforms and inherited colours once per run of text. Its normal
//! <use> expansion would parse the same path data once per character.
use resvg::usvg::{
    Tree,
    roxmltree::{Document, Node, ParsingOptions},
};
use std::{collections::HashMap, fmt::Write, ops::Range};

const SVG: &str = "http://www.w3.org/2000/svg";
const PREFIX: &str = "__notum_raster_";
pub(super) const OUTLINES: &str = "__notum_raster_outlines";
pub(super) const RUN: &str = "__notum_raster_run";
pub(super) const ART: &str = "__notum_raster_art";

pub(super) struct Glyph {
    pub outline: usize,
    pub x: f32,
    pub y: f32,
}

pub(super) struct Page {
    pub tree: Tree,
    pub runs: Vec<Range<usize>>,
    pub glyphs: Vec<Glyph>,
    pub outlines: Vec<String>,
}

// Only optimise the closed vocabulary of our page writer. In particular,
// style rules, external references or arbitrary <use> subtrees could make
// even an otherwise invisible change to the group structure observable.
fn supported(root: Node<'_, '_>) -> bool {
    if !root.has_tag_name((SVG, "svg"))
        || !root.has_attribute("viewBox")
        || !root.has_attribute("width")
        || !root.has_attribute("height")
        || root.attributes().any(|a| {
            !matches!(
                a.name(),
                "lang" | "width" | "height" | "viewBox" | "data-font" | "data-math_font"
            )
        })
    {
        return false;
    }
    let mut ids = HashMap::new();
    let mut targets = Vec::new();
    for node in root.descendants().filter(Node::is_element) {
        let tag = node.tag_name().name();
        if let Some(id) = node.attribute("id")
            && (id.starts_with(PREFIX)
                || ids.insert(id, node.has_tag_name((SVG, "path"))).is_some())
        {
            return false;
        }
        if node.attributes().any(|a| {
            matches!(
                a.name(),
                "style"
                    | "class"
                    | "filter"
                    | "clip-path"
                    | "mask"
                    | "transform-origin"
                    | "transform-box"
            ) || matches!(a.name(), "fill" | "stroke") && a.value().contains("url")
        }) {
            return false;
        }
        match tag {
            "path" => {
                if node.has_children() {
                    return false;
                }
            }
            "use" => {
                let Some(id) = node.attribute("href").and_then(|s| s.strip_prefix('#')) else {
                    return false;
                };
                if node.has_children() || node.attributes().any(|a| a.namespace().is_some()) {
                    return false;
                }
                targets.push(id);
            }
            "image" => {
                if !node
                    .attributes()
                    .any(|a| a.name() == "href" && a.value().starts_with("data:image/png;base64,"))
                {
                    return false;
                }
            }
            "g" | "a" | "svg" | "defs" | "rect" | "circle" | "line" | "title" | "metadata" => {}
            _ if node.tag_name().namespace() == Some("http://www.w3.org/1998/Math/MathML") => {}
            _ => return false,
        }
    }
    targets.iter().all(|id| ids.get(id) == Some(&true))
}

fn text_group(group: Node<'_, '_>) -> bool {
    group.descendants().filter(Node::is_element).all(|n| {
        n.tag_name().namespace() == Some(SVG)
            && match n.tag_name().name() {
                "g" | "a" => n.attributes().all(|a| {
                    matches!(
                        a.name(),
                        "transform" | "fill" | "lang" | "role" | "href" | "id"
                    ) || a.name().starts_with("data-")
                        || a.name().starts_with("aria-")
                }),
                "use" => n.attributes().len() == 3 && n.has_attribute("x") && n.has_attribute("y"),
                _ => false,
            }
    })
}

fn offset(value: &str) -> Option<f32> {
    // The writer emits unitless user coordinates. SVG numbers are first
    // parsed as f64, then converted to the f32 used by tiny-skia.
    let x = value.parse::<f64>().ok()? as f32;
    x.is_finite().then_some(x)
}

impl Page {
    pub(super) fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > 4 * 1024 * 1024 || !bytes.starts_with(b"<svg xmlns=") {
            return None;
        }
        let svg = std::str::from_utf8(bytes).ok()?;
        let xml = Document::parse_with_options(
            svg,
            ParsingOptions {
                nodes_limit: 50_000,
                ..Default::default()
            },
        )
        .ok()?;
        let root = xml.root_element();
        let mut children = root.children().filter(Node::is_element);
        let metadata = children.next()?;
        let defs = children.next()?;
        let background = children.next()?;
        if !metadata.has_tag_name((SVG, "metadata"))
            || metadata.children().any(|n| n.is_element())
            || !defs.has_tag_name((SVG, "defs"))
            || &svg[background.range()] != r#"<rect width="100%" height="100%" fill="white"/>"#
            || !supported(root)
        {
            return None;
        }

        let mut ids = HashMap::new();
        let mut outlines = Vec::new();
        for path in defs.children().filter(Node::is_element) {
            let id = path.attribute("id")?;
            if !path.has_tag_name((SVG, "path"))
                || path.attributes().len() != 2
                || !path.has_attribute("d")
                || !id.starts_with('f')
            {
                return None;
            }
            ids.insert(id, outlines.len());
            outlines.push(id.to_owned());
        }
        if outlines.is_empty() {
            return None;
        }

        // Expose the paths once to usvg. They remain available by ID for
        // references in figures. The drawing pass skips this whole group.
        let mut compact = String::with_capacity(svg.len() / 2);
        compact.push_str(&svg[..metadata.range().start]);
        write!(compact, r#"<g id="{OUTLINES}">"#).ok()?;
        compact.push_str(
            svg[defs.range()]
                .strip_prefix("<defs>")?
                .strip_suffix("</defs>")?,
        );
        compact.push_str("</g>");
        let mut runs = Vec::new();
        let mut glyphs = Vec::new();
        for (index, group) in children.enumerate() {
            let range = group.range();
            if !group.has_tag_name("g") {
                return None;
            }
            if !text_group(group) {
                // render_node positions a subtree relative to its bounding
                // box. Anchor it at the page origin to avoid losing fractional
                // viewport offsets when moving it back to page coordinates.
                write!(
                    compact,
                    r#"<g id="{ART}{index}"><path d="M0 0L1 1Z" visibility="hidden"/>"#
                )
                .ok()?;
                compact.push_str(&svg[range]);
                compact.push_str("</g>");
                continue;
            }
            let mut cursor = range.start;
            for node in group.descendants().filter(|n| n.has_tag_name("use")) {
                let span = node.range();
                let id = node.attribute("href")?.strip_prefix('#')?;
                let glyph = Glyph {
                    outline: *ids.get(id)?,
                    x: offset(node.attribute("x")?)?,
                    y: offset(node.attribute("y")?)?,
                };
                if cursor != span.start {
                    compact.push_str(&svg[cursor..span.start]);
                    // A stand-in carries the group's resolved fill and transform.
                    // The painter substitutes the original glyphs in order.
                    write!(compact, r#"<path id="{RUN}{}" d="M0 0L1 1Z"/>"#, runs.len()).ok()?;
                    runs.push(glyphs.len()..glyphs.len());
                }
                glyphs.push(glyph);
                runs.last_mut()?.end = glyphs.len();
                cursor = span.end;
            }
            compact.push_str(&svg[cursor..range.end]);
        }
        if runs.is_empty() {
            return None;
        }
        compact.push_str("</svg>");
        let tree = Tree::from_str(&compact, &Default::default()).ok()?;
        Some(Self {
            tree,
            runs,
            glyphs,
            outlines,
        })
    }
}
