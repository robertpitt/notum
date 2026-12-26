//! Compile the writer's plain glyph references to draw commands. Keep each
//! transform in SVG order, including each conversion from f64 to f32.
use super::{Command, Shape, prepare::SVG};
use resvg::{
    tiny_skia::{Path, PathBuilder, Transform},
    usvg::{Color, roxmltree::Node},
};
use std::collections::HashMap;

pub(super) struct Outlines<'a>(HashMap<&'a str, Path>);

impl<'a> Outlines<'a> {
    pub(super) fn read(defs: Node<'a, '_>) -> Option<Self> {
        let mut outlines = HashMap::new();
        for path in defs.children().filter(Node::is_element) {
            let id = path.attribute("id")?;
            if !path.has_tag_name((SVG, "path")) || path.attributes().len() != 2 {
                return None;
            }
            let (face, glyph) = id.strip_prefix('f')?.split_once('-')?;
            face.parse::<usize>().ok()?;
            glyph.parse::<u16>().ok()?;
            outlines.insert(id, outline(path.attribute("d")?)?);
        }
        Some(Self(outlines))
    }

    pub(super) fn append<'p>(
        &'p self,
        group: Node<'_, '_>,
        start: usize,
        viewport: Transform,
        ops: &mut Vec<Command<'p>>,
    ) -> Option<()> {
        let style = Style {
            transform: viewport,
            color: Color::black(),
        };
        self.walk(group, start, style, ops, 0)
    }

    fn walk<'p>(
        &'p self,
        group: Node<'_, '_>,
        start: usize,
        style: Style,
        ops: &mut Vec<Command<'p>>,
        depth: usize,
    ) -> Option<()> {
        if depth > 64 {
            return None;
        }
        let style = style.inherit(group)?;
        for node in group.children().filter(Node::is_element) {
            if node.range().start < start {
                continue;
            }
            if !node.has_tag_name("use") {
                self.walk(node, 0, style, ops, depth + 1)?;
                continue;
            }
            let id = node.attribute("href")?.strip_prefix('#')?;
            let path = self.0.get(id)?;
            let transform = style
                .transform
                .pre_translate(offset(node.attribute("x")?)?, offset(node.attribute("y")?)?);
            let bounds = path.bounds().transform(transform)?;
            // A plain fill needs only one extra row for antialiasing.
            ops.push(Command {
                shape: Shape::Glyph(path, style.color),
                transform,
                rows: (bounds.top() - 1.) as usize..(bounds.bottom() + 1.).ceil() as usize,
            });
        }
        Some(())
    }
}

#[derive(Clone, Copy)]
struct Style {
    transform: Transform,
    color: Color,
}

impl Style {
    fn inherit(mut self, group: Node<'_, '_>) -> Option<Self> {
        if let Some(value) = group.attribute("transform") {
            let t = value.parse::<svgtypes::Transform>().ok()?;
            let local = Transform::from_row(
                t.a as f32, t.b as f32, t.c as f32, t.d as f32, t.e as f32, t.f as f32,
            );
            if !local.is_valid() {
                return None;
            }
            self.transform = self.transform.pre_concat(local);
        }
        if let Some(value) = group.attribute("fill") {
            let c = value.parse::<svgtypes::Color>().ok()?;
            if c.alpha != 255 {
                return None;
            }
            self.color = Color::new_rgb(c.red, c.green, c.blue);
        }
        Some(self)
    }
}

fn offset(value: &str) -> Option<f32> {
    // The writer emits unitless user coordinates. SVG numbers are first
    // parsed as f64, then converted to the f32 used by tiny-skia.
    let x = value.parse::<f64>().ok()? as f32;
    x.is_finite().then_some(x)
}

// Use the same path simplifier and coordinate conversion as usvg, once
// per definition. Reject incomplete outlines instead of drawing a prefix.
fn outline(d: &str) -> Option<Path> {
    use svgtypes::SimplePathSegment::*;
    let mut path = PathBuilder::new();
    for step in svgtypes::SimplifyingPathParser::from(d) {
        match step.ok()? {
            MoveTo { x, y } => path.move_to(x as f32, y as f32),
            LineTo { x, y } => path.line_to(x as f32, y as f32),
            Quadratic { x1, y1, x, y } => path.quad_to(x1 as f32, y1 as f32, x as f32, y as f32),
            CurveTo {
                x1,
                y1,
                x2,
                y2,
                x,
                y,
            } => path.cubic_to(
                x1 as f32, y1 as f32, x2 as f32, y2 as f32, x as f32, y as f32,
            ),
            ClosePath => path.close(),
        }
    }
    let path = path.finish()?;
    (path.bounds().width() > 0. && path.bounds().height() > 0.).then_some(path)
}
