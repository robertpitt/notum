//! Solid paths and embedded SVG viewports. The general renderer makes a
//! second RGBA layer for a clip, converts it to a mask, applies that mask,
//! then samples the layer back onto the page. For a single clip we can draw
//! coverage directly and combine the last two passes. See NOTICE.txt for the
//! resvg 0.49 layer geometry and tiny-skia 0.12 blending rules.
use resvg::{
    tiny_skia::{FillRule, FilterQuality, Mask, Paint, Pixmap, PixmapMut, PixmapPaint, Transform},
    usvg::{self, Node},
};

const MAX_DEPTH: usize = 64;

/// A failed check must leave the destination pristine for resvg::render_node.
pub(super) fn draw(node: &Node, ts: Transform, dst: &mut PixmapMut<'_>) -> Option<()> {
    if dst.width() > super::MAX_AA_COORD || dst.height() > super::MAX_AA_COORD {
        return None;
    }
    let Node::Group(wrapper) = node else {
        return None;
    };
    let [_, art] = wrapper.children() else {
        return None;
    };
    // prepare::artwork already verified the hidden anchor and the exact
    // round trip through render_node's bounding-box translation.
    let origin = node.abs_layer_bounding_box()?;
    let viewport = ts
        .pre_translate(-origin.x(), -origin.y())
        .pre_concat(wrapper.transform());
    if simple(art, MAX_DEPTH) {
        paint(std::slice::from_ref(art), viewport, dst);
        Some(())
    } else {
        figure(art, viewport, dst, MAX_DEPTH)
    }
}

/// The typed renderer has already applied the page and figure transforms.
pub(super) fn draw_tree(tree: &usvg::Tree, ts: Transform, dst: &mut PixmapMut<'_>) -> Option<()> {
    if dst.width() > super::MAX_AA_COORD || dst.height() > super::MAX_AA_COORD {
        return None;
    }
    let [node] = tree.root().children() else {
        return None;
    };
    figure(node, ts, dst, MAX_DEPTH)
}

// The writer puts the viewport first, followed by labels. Validate all
// trailing paint before descending. Only the first branch can have a clip.
fn figure(node: &Node, t: Transform, dst: &mut PixmapMut<'_>, depth: usize) -> Option<()> {
    let remaining = depth.checked_sub(1)?;
    let Node::Group(g) = node else {
        return None;
    };
    let ts = t.pre_concat(g.transform());
    if !g.should_isolate() {
        let (child, tail) = g.children().split_first()?;
        if !tail.iter().all(|n| simple(n, remaining)) {
            return None;
        }
        figure(child, ts, dst, remaining)?;
        paint(tail, ts, dst);
        return Some(());
    }
    let clip = g.clip_path()?;
    if clip.clip_path().is_some()
        || g.mask().is_some()
        || g.opacity().get() != 1.
        || g.blend_mode() != usvg::BlendMode::Normal
        || !g.filters().is_empty()
    {
        return None;
    }
    let [Node::Path(p)] = clip.root().children() else {
        return None;
    };
    if !p.is_visible()
        || p.fill()?.rule() != usvg::FillRule::NonZero
        || p.data().bounds().width() == 0.
        || p.data().bounds().height() == 0.
    {
        return None;
    }
    // All fallible work stays in this temporary layer. For example, a
    // translucent guide line may have a separate opacity group.
    let (mut layer, local, x, y) = new_layer(g, ts, dst)?;
    for child in g.children() {
        if simple(child, remaining) {
            paint(std::slice::from_ref(child), local, &mut layer.as_mut());
        } else {
            opacity_group(child, local, &mut layer.as_mut(), remaining)?;
        }
    }
    let mut mask = Mask::new(layer.width(), layer.height())?;
    mask.fill_path(
        p.data(),
        FillRule::Winding,
        p.rendering_mode().use_shape_antialiasing(),
        local.pre_concat(clip.transform()),
    );
    combine(dst, x, y, &layer, &mask);
    Some(())
}

fn opacity_group(node: &Node, t: Transform, dst: &mut PixmapMut<'_>, depth: usize) -> Option<()> {
    let Node::Group(g) = node else {
        return None;
    };
    if depth == 0
        || g.opacity().get() == 1.
        || g.clip_path().is_some()
        || g.mask().is_some()
        || !g.filters().is_empty()
        || g.blend_mode() != usvg::BlendMode::Normal
        || !g.children().iter().all(|n| simple(n, depth - 1))
    {
        return None;
    }
    // Composite the group as a unit. Passing opacity to each path would
    // change overlapping strokes. The layer is integer-aligned and in bounds.
    let (mut pixels, local, x, y) = new_layer(g, t.pre_concat(g.transform()), dst)?;
    paint(g.children(), local, &mut pixels.as_mut());
    let style = PixmapPaint {
        opacity: g.opacity().get(),
        quality: FilterQuality::Bilinear,
        ..Default::default()
    };
    dst.draw_pixmap(
        x as i32,
        y as i32,
        pixels.as_ref(),
        &style,
        Transform::identity(),
        None,
    );
    Some(())
}

fn new_layer(
    g: &usvg::Group,
    ts: Transform,
    dst: &PixmapMut<'_>,
) -> Option<(Pixmap, Transform, usize, usize)> {
    // Keep resvg's two-pixel antialiasing margin and its layer-local
    // transform. Cropping the layer would change curve rounding.
    let bbox = g.layer_bounding_box().transform(ts)?;
    let x = bbox.x().floor() - 2.;
    let y = bbox.y().floor() - 2.;
    let w = bbox.width().ceil() + 4.;
    let h = bbox.height().ceil() + 4.;
    if x < 0. || y < 0. || x + w > dst.width() as f32 || y + h > dst.height() as f32 {
        return None;
    }
    let layer = Pixmap::new(w as u32, h as u32)?;
    let local = Transform::from_translate(-x, -y).pre_concat(ts);
    Some((layer, local, x as usize, y as usize))
}

#[cfg(not(feature = "raster-images"))]
pub(super) fn draw_solid(node: &Node, ts: Transform, dst: &mut PixmapMut<'_>) -> Option<()> {
    if !simple(node, MAX_DEPTH) {
        return None;
    }
    paint(std::slice::from_ref(node), ts, dst);
    Some(())
}

fn simple(n: &Node, depth: usize) -> bool {
    match n {
        Node::Group(g) => {
            depth > 0
                && !g.should_isolate()
                && g.children().iter().all(|child| simple(child, depth - 1))
        }
        Node::Path(p) => {
            p.paint_order() == usvg::PaintOrder::FillAndStroke
                && p.fill()
                    .is_none_or(|f| matches!(f.paint(), usvg::Paint::Color(_)))
                && p.stroke()
                    .is_none_or(|f| matches!(f.paint(), usvg::Paint::Color(_)))
        }
        _ => false,
    }
}

fn paint(nodes: &[Node], t: Transform, dst: &mut PixmapMut<'_>) {
    for n in nodes {
        match n {
            Node::Group(g) => paint(g.children(), t.pre_concat(g.transform()), dst),
            Node::Path(p) if p.is_visible() => paint_path(p, t, dst),
            _ => {}
        }
    }
}

fn paint_path(path: &usvg::Path, ts: Transform, dst: &mut PixmapMut<'_>) {
    let mut paint = Paint {
        anti_alias: path.rendering_mode().use_shape_antialiasing(),
        ..Paint::default()
    };
    let data = path.data();
    if data.bounds().width() > 0.
        && data.bounds().height() > 0.
        && let Some(fill) = path.fill()
        && let usvg::Paint::Color(c) = fill.paint()
    {
        let rule = match fill.rule() {
            usvg::FillRule::NonZero => FillRule::Winding,
            usvg::FillRule::EvenOdd => FillRule::EvenOdd,
        };
        let opaque = fill.opacity().get() == 1.;
        if !paint.anti_alias
            || rule != FillRule::Winding
            || !opaque
            || super::glyph::draw(dst, data, ts, *c).is_none()
        {
            paint.set_color_rgba8(c.red, c.green, c.blue, fill.opacity().to_u8());
            dst.fill_path(data, &paint, rule, ts, None);
        }
    }
    if let Some(stroke) = path.stroke()
        && let usvg::Paint::Color(c) = stroke.paint()
    {
        paint.set_color_rgba8(c.red, c.green, c.blue, stroke.opacity().to_u8());
        dst.stroke_path(data, &paint, &stroke.to_tiny_skia(), ts, None);
    }
}

fn combine(dst: &mut PixmapMut<'_>, x: usize, y: usize, layer: &Pixmap, mask: &Mask) {
    let stride = dst.width() as usize;
    let w = layer.width() as usize;
    let pixels = dst.data_mut().as_chunks_mut::<4>().0;
    let source = layer.data().as_chunks::<4>().0;
    for ((row, source), clip) in pixels[y * stride..]
        .chunks_exact_mut(stride)
        .zip(source.chunks_exact(w))
        .zip(mask.data().chunks_exact(w))
    {
        for ((dst, src), &coverage) in row[x..].iter_mut().zip(source).zip(clip) {
            if src[3] == 0 || coverage == 0 {
                continue;
            }
            if src[3] == 255 && coverage == 255 {
                *dst = *src;
                continue;
            }
            // DestinationIn first rounds the masked layer to 8-bit channels.
            // The integer-aligned SourceOver pass rounds to nearest /255.
            // Fusing the two roundings would change translucent borders.
            let masked = |v: u8| (u16::from(v) * u16::from(coverage) + 255) >> 8;
            let inv = 255 - masked(src[3]);
            for (channel, &value) in dst.iter_mut().zip(src) {
                let behind = (u16::from(*channel) * inv + 127) / 255;
                *channel = (masked(value) + behind).min(255) as u8;
            }
        }
    }
}
