//! The CLI's SVG benchmark replays writer output, including pages that
//! bypass native preparation. resvg's broad image feature is off here.
//! Only descend into groups containing a bitmap. Leave vector subtrees,
//! including clips and transparency, with the ordinary renderer.
use super::{png, vector};
use resvg::{
    tiny_skia::{Pixmap, PixmapMut, Transform},
    usvg::{Group, ImageKind, Node},
};

fn contains_image(group: &Group) -> bool {
    group.children().iter().any(|node| match node {
        Node::Image(_) => true,
        Node::Group(group) => contains_image(group),
        _ => false,
    })
}

fn draw(group: &Group, ts: Transform, dst: &mut PixmapMut<'_>) -> Option<()> {
    // Generated PNG figures are only nested in positioning groups.
    if group.should_isolate() {
        return None;
    }
    let ts = ts.pre_concat(group.transform());
    for node in group.children() {
        match node {
            Node::Group(child) if contains_image(child) => draw(child, ts, dst)?,
            Node::Image(image) => {
                let ImageKind::PNG(bytes) = image.kind() else {
                    return None;
                };
                if image.is_visible() {
                    let pixels = Pixmap::decode_png(bytes).ok()?;
                    png::draw(&pixels, ts, image.rendering_mode(), dst);
                }
            }
            _ => {
                // render_node subtracts the absolute bounding-box origin.
                if let Some(b) = node.abs_layer_bounding_box() {
                    let origin = ts.pre_translate(b.x(), b.y());
                    if origin.pre_translate(-b.x(), -b.y()) == ts {
                        resvg::render_node(node, origin, dst);
                    } else {
                        // A large page coordinate can lose a fractional
                        // translation. Keep the original transform for captions.
                        vector::draw_solid(node, ts, dst)?;
                    }
                }
            }
        }
    }
    Some(())
}

pub(crate) fn page(tree: &resvg::usvg::Tree, dst: &mut PixmapMut<'_>) -> Option<()> {
    if contains_image(tree.root()) {
        draw(tree.root(), Transform::identity(), dst)
    } else {
        resvg::render(tree, Transform::identity(), dst);
        Some(())
    }
}

pub(super) fn artwork(node: &Node, ts: Transform, dst: &mut PixmapMut<'_>) -> Option<()> {
    if let Node::Group(group) = node
        && contains_image(group)
    {
        let b = node.abs_layer_bounding_box()?;
        draw(group, ts.pre_translate(-b.x(), -b.y()), dst)
    } else {
        resvg::render_node(node, ts, dst);
        Some(())
    }
}
