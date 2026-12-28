//! Walk native page text directly. Only embedded artwork and the root
//! viewport need the general SVG converter. Keep the original XML immutable.
use super::{Command, Shape, text::Outlines};
use resvg::{
    tiny_skia::Transform,
    usvg::{
        self, Tree,
        roxmltree::{Document, Node, ParsingOptions},
    },
};
use std::{collections::HashMap, fmt::Write, thread};

pub(super) const SVG: &str = "http://www.w3.org/2000/svg";
const PREFIX: &str = "__notum_raster_";
const ART: &str = "__notum_raster_art";

enum Layer<'a> {
    // Start at a direct child boundary for a caption following artwork.
    Text { group: Node<'a, 'a>, start: usize },
    Artwork(Node<'a, 'a>),
}

pub(super) struct Page<'a> {
    pub tree: Tree,
    layers: Vec<Layer<'a>>,
    outlines: Outlines<'a>,
    uses: usize,
}

pub(super) fn document(bytes: &[u8]) -> Option<Document<'_>> {
    if bytes.len() > 4 * 1024 * 1024 || !bytes.starts_with(b"<svg xmlns=") {
        return None;
    }
    Document::parse_with_options(
        std::str::from_utf8(bytes).ok()?,
        ParsingOptions {
            nodes_limit: 50_000,
            ..Default::default()
        },
    )
    .ok()
}

// Only optimise the closed vocabulary of our page writer. In particular,
// style rules, external references or arbitrary <use> subtrees could make
// even an otherwise invisible change to the group structure observable.
fn checked_uses(root: Node<'_, '_>) -> Option<usize> {
    if !root.has_tag_name((SVG, "svg"))
        || !root.has_attribute("viewBox")
        || !root.has_attribute("width")
        || !root.has_attribute("height")
        || root.attributes().any(|a| {
            !matches!(
                a.name(),
                "lang"
                    | "width"
                    | "height"
                    | "viewBox"
                    | "data-font"
                    | "data-math_font"
                    | "data-project_fonts"
            )
        })
    {
        return None;
    }
    let mut ids = HashMap::new();
    let mut targets = Vec::new();
    for node in root.descendants().filter(Node::is_element) {
        let tag = node.tag_name().name();
        if let Some(id) = node.attribute("id")
            && (id.starts_with(PREFIX)
                || ids.insert(id, node.has_tag_name((SVG, "path"))).is_some())
        {
            return None;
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
            return None;
        }
        match tag {
            "path" => {
                if node.has_children() {
                    return None;
                }
            }
            "use" => {
                let id = node.attribute("href")?.strip_prefix('#')?;
                if node.has_children() || node.attributes().any(|a| a.namespace().is_some()) {
                    return None;
                }
                targets.push(id);
            }
            "image" => {
                if !node
                    .attributes()
                    .any(|a| a.name() == "href" && a.value().starts_with("data:image/png;base64,"))
                {
                    return None;
                }
            }
            "g" | "a" | "svg" | "defs" | "rect" | "circle" | "line" | "title" | "metadata" => {}
            _ if node.tag_name().namespace() == Some("http://www.w3.org/1998/Math/MathML") => {}
            _ => return None,
        }
    }
    targets
        .iter()
        .all(|id| ids.get(id) == Some(&true))
        .then_some(targets.len())
}

fn text_group(group: Node<'_, '_>) -> bool {
    group.descendants().filter(Node::is_element).all(|n| {
        n.tag_name().namespace() == Some(SVG)
            && match n.tag_name().name() {
                "g" | "a" => n.attributes().all(|a| {
                    if a.namespace().is_some() {
                        return false;
                    }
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

// A figure's caption and labels follow its artwork in the same translated
// block. Keep the prefix intact and replay only the trailing text separately.
fn trailing_text<'a, 's>(group: Node<'a, 's>) -> Option<Node<'a, 's>> {
    if !group.attributes().all(|a| {
        a.namespace().is_none()
            && (matches!(a.name(), "transform" | "id")
                || a.name().starts_with("data-")
                || a.name().starts_with("aria-"))
    }) {
        return None;
    }
    let mut child = group.last_element_child()?;
    let mut first = None;
    while child.has_tag_name((SVG, "g")) && text_group(child) {
        first = Some(child);
        child = child.prev_sibling_element()?;
    }
    first
}

impl<'a> Page<'a> {
    pub(super) fn parse(xml: &'a Document<'a>, workers: usize) -> Option<Self> {
        let svg = xml.input_text();
        let root = xml.root_element();
        let mut children = root.children().filter(Node::is_element);
        let metadata = children.next()?;
        let defs = children.next()?;
        let background = children.next()?;
        if !metadata.has_tag_name((SVG, "metadata"))
            || metadata.children().any(|n| n.is_element())
            || !defs.has_tag_name((SVG, "defs"))
            || !svg[defs.range()].starts_with("<defs>")
            || &svg[background.range()] != r#"<rect width="100%" height="100%" fill="white"/>"#
        {
            return None;
        }

        let uses = checked_uses(root)?;
        if defs.first_element_child().is_none() || uses == 0 {
            return None;
        }

        // Preserve the page's viewBox and the paths referenced by artwork.
        let mut compact = String::with_capacity(svg.len() / 4);
        compact.push_str(&svg[..metadata.range().start]);
        compact.push_str(&svg[defs.range()]);
        compact.push_str(&svg[background.range()]);
        let mut layers = Vec::new();
        for (index, group) in children.enumerate() {
            if !group.has_tag_name((SVG, "g")) {
                return None;
            }
            if text_group(group) {
                layers.push(Layer::Text { group, start: 0 });
                continue;
            }
            // render_node positions a subtree relative to its bounding box.
            // Anchor it at the page origin to preserve fractional offsets.
            write!(
                compact,
                r#"<g id="{ART}{index}"><path d="M0 0L1 1Z" visibility="hidden"/>"#
            )
            .ok()?;
            layers.push(Layer::Artwork(group));
            if let Some(first) = trailing_text(group) {
                let split = first.range().start;
                compact.push_str(&svg[group.range().start..split]);
                compact.push_str("</g>");
                layers.push(Layer::Text {
                    group,
                    start: split,
                });
            } else {
                compact.push_str(&svg[group.range()]);
            }
            compact.push_str("</g>");
        }
        compact.push_str("</svg>");

        // Font decoding and artwork conversion share no mutable state. A
        // serial exporter already distributes pages across threads.
        let overlap = workers > 1
            && uses >= 2 * super::MIN_COMMANDS_PER_LANE
            && layers
                .iter()
                .any(|layer| matches!(layer, Layer::Artwork(_)));
        let (tree, outlines) = thread::scope(|scope| {
            let job = if overlap {
                thread::Builder::new()
                    .spawn_scoped(scope, || Outlines::read(defs))
                    .ok()
            } else {
                None
            };
            let tree = Tree::from_str(&compact, &Default::default()).ok();
            let outlines = match job {
                Some(job) => job.join().ok()??,
                None => Outlines::read(defs)?,
            };
            Some((tree?, outlines))
        })?;
        Some(Self {
            tree,
            layers,
            outlines,
            uses,
        })
    }

    pub(super) fn commands(&self) -> Option<Vec<Command<'_>>> {
        self.scaled_commands(Transform::identity(), |_, _| {})
    }

    pub(super) fn scaled_commands(
        &self,
        scale: Transform,
        mut record: impl FnMut(Node<'_, '_>, &[Command<'_>]),
    ) -> Option<Vec<Command<'_>>> {
        // Retain usvg's exact viewport transform. The white page background
        // is rendered by filling each band, so skip its path here.
        let root = self.tree.root();
        let (body, ts) = match root.children() {
            [usvg::Node::Group(g)] if !g.should_isolate() => {
                (g.as_ref(), scale.pre_concat(g.transform()))
            }
            _ => (root, scale),
        };
        let (usvg::Node::Path(_), art) = body.children().split_first()? else {
            return None;
        };
        let mut art = art.iter();
        let mut ops = Vec::with_capacity(self.uses + self.layers.len());
        for layer in &self.layers {
            let first = ops.len();
            let group = match *layer {
                Layer::Text { group, start } => {
                    self.outlines.append(group, start, ts, &mut ops)?;
                    group
                }
                Layer::Artwork(group) => {
                    ops.push(artwork(art.next()?, ts, scale)?);
                    group
                }
            };
            record(group, &ops[first..]);
        }
        (art.next().is_none()).then_some(ops)
    }
}

fn artwork(node: &usvg::Node, viewport: Transform, scale: Transform) -> Option<Command<'_>> {
    let usvg::Node::Group(group) = node else {
        return None;
    };
    let [usvg::Node::Path(anchor), art] = group.children() else {
        return None;
    };
    if !group.id().starts_with(ART) || anchor.is_visible() {
        return None;
    }
    // Undo the translation resvg::render_node applies. At preview scales
    // the inversion can round differently. Require exact equality at the
    // first visible child after composing the non-isolating wrapper.
    let origin = node.abs_layer_bounding_box()?;
    let transform = viewport.pre_translate(origin.x(), origin.y());
    let actual = transform.pre_translate(-origin.x(), -origin.y());
    if actual != viewport {
        let usvg::Node::Group(inner) = art else {
            return None;
        };
        let initial = |ts: Transform| {
            ts.pre_concat(group.transform())
                .pre_concat(inner.transform())
        };
        if scale.is_identity() || group.should_isolate() || initial(actual) != initial(viewport) {
            return None;
        }
    }
    // A single stroked path can have zero height before stroking. Groups
    // additionally need the bounds of their isolated layers.
    let bounds = match art {
        usvg::Node::Group(g) => g.abs_layer_bounding_box().to_rect(),
        _ => art.abs_stroke_bounding_box(),
    }
    .transform(scale)?;
    Some(Command {
        shape: Shape::Artwork(node),
        transform,
        rows: (bounds.top() - 4.) as usize..(bounds.bottom() + 4.).ceil() as usize,
    })
}
