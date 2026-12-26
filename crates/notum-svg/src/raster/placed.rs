//! Rasterise the typed page shared with PDF export. Layout has already rounded
//! translations, baselines and scales to the writer's decimal precision.
//! Apply each transform separately in f32, in page-to-glyph order.
use super::{Command, Shape, png};
use crate::{Report, Result};
use notum_page::{Drawing, FixedPage, Paint, Png};
use resvg::{
    tiny_skia::{
        self, FillRule, LineCap, Path, PathBuilder, Pixmap, PixmapMut, Rect, Size, Stroke,
        StrokeDash, Transform,
    },
    usvg::{Color, ImageRendering, Tree},
};
use std::sync::OnceLock;
use ttf_parser::{Face, GlyphId, OutlineBuilder};

/// One set of glyph outlines for all workers and pages in this revision.
pub struct Raster<'a> {
    pages: &'a [FixedPage],
    fonts: Vec<Font<'a>>,
}

struct Font<'a> {
    face: Face<'a>,
    paths: Vec<OnceLock<Option<Box<Path>>>>,
}

impl<'a> Font<'a> {
    fn new(bytes: &'a [u8]) -> Result<Self> {
        let face = Face::parse(bytes, 0)?;
        let paths = (0..face.number_of_glyphs())
            .map(|_| OnceLock::new())
            .collect();
        Ok(Self { face, paths })
    }

    fn path(&self, id: u16) -> Option<&Path> {
        self.paths
            .get(usize::from(id))?
            .get_or_init(|| {
                let mut builder = Outline::default();
                self.face.outline_glyph(GlyphId(id), &mut builder);
                builder.0.finish().map(Box::new)
            })
            .as_deref()
    }
}

#[derive(Default)]
struct Outline(PathBuilder);
impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.0.quad_to(x1, y1, x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.cubic_to(x1, y1, x2, y2, x, y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

impl<'a> Raster<'a> {
    /// Share glyph outlines across workers, without reopening font files.
    pub fn new(report: &'a Report) -> Result<Self> {
        if report.pages.is_empty() || report.faces.is_empty() {
            return Err("rasterisation requires typed output".into());
        }
        let fonts = report
            .faces
            .iter()
            .map(|bytes| Font::new(bytes))
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            pages: &report.pages,
            fonts,
        })
    }

    /// Number of retained pages, one for a single-page preview.
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// Encode a one-based page, distributing horizontal bands across workers.
    pub fn preview(&self, n: usize) -> Result<Vec<u8>> {
        crate::encode(self.render(n, super::workers())?)
    }

    /// Encode on the calling thread when a caller parallelises across pages.
    pub fn preview_serial(&self, n: usize) -> Result<Vec<u8>> {
        crate::encode(self.render(n, 1)?)
    }

    pub(super) fn render(&self, n: usize, workers: usize) -> Result<Pixmap> {
        let page = n
            .checked_sub(1)
            .and_then(|i| self.pages.get(i))
            .ok_or_else(|| format!("choose a page from 1 to {}", self.pages.len()))?;
        // Default SVG sizing is 96 dpi with a centred, aspect-preserving viewBox.
        let (w, h) = (page.width as f32, page.height as f32);
        let size = Size::from_wh(w * 96. / 72., h * 96. / 72.).ok_or("invalid page size")?;
        let scale = (size.width() / w).min(size.height() / h);
        let view = Transform::from_row(
            scale,
            0.,
            0.,
            scale,
            (size.width() - w * scale) * 0.5,
            (size.height() - h * scale) * 0.5,
        );
        let mut commands = Vec::with_capacity(page.lines.len() * 40);
        for line in &page.lines {
            let ts = view.pre_translate(line.bounds.x as f32, line.bounds.y as f32);
            self.append(&line.ink, ts, Color::black(), &mut commands)?;
        }
        super::draw(size.to_int_size(), &commands, workers)
            .ok_or_else(|| "failed to rasterise page".into())
    }

    fn append<'p>(
        &'p self,
        drawing: &Drawing,
        ts: Transform,
        color: Color,
        ops: &mut Vec<Command<'p>>,
    ) -> Result<()> {
        for op in &drawing.0 {
            match op {
                Paint::Translate(x, y, d) => {
                    self.append(d, ts.pre_translate(*x as f32, *y as f32), color, ops)?
                }
                Paint::Rotate(degrees, d) => {
                    let (s, c) = degrees.to_radians().sin_cos();
                    let rotation =
                        Transform::from_row(c as f32, s as f32, -s as f32, c as f32, 0., 0.);
                    self.append(d, ts.pre_concat(rotation), color, ops)?;
                }
                Paint::Fill(value, d) => self.append(d, ts, rgb(value)?, ops)?,
                Paint::Replacement(_, d) | Paint::Link(_, d) | Paint::Cell { content: d, .. } => {
                    self.append(d, ts, color, ops)?
                }
                Paint::Glyphs {
                    face,
                    scale,
                    glyphs,
                    ..
                } => {
                    let font = self
                        .fonts
                        .get(face.unwrap_or(self.fonts.len() - 1))
                        .ok_or("invalid raster face")?;
                    let scaled = ts.pre_scale(*scale as f32, -*scale as f32);
                    for g in glyphs {
                        let Some(path) = font.path(g.id) else {
                            continue;
                        };
                        let transform = scaled.pre_translate(g.x as f32, g.baseline as f32);
                        ops.push(
                            Command::glyph(path, color, transform).ok_or("invalid glyph bounds")?,
                        );
                    }
                }
                Paint::Rect(b) => {
                    if let Some(rect) =
                        Rect::from_xywh(b.x as f32, b.y as f32, b.width as f32, b.height as f32)
                    {
                        Element::path(PathBuilder::from_rect(rect), color, None).append(ts, ops)?;
                    }
                }
                Paint::Rule {
                    y,
                    length,
                    weight,
                    dot_spacing,
                    color,
                } => {
                    let mut builder = PathBuilder::new();
                    builder.move_to(0., *y as f32);
                    builder.line_to(*length as f32, *y as f32);
                    let mut stroke = Stroke {
                        width: *weight as f32,
                        ..Stroke::default()
                    };
                    if let Some(step) = dot_spacing {
                        stroke.line_cap = LineCap::Round;
                        stroke.dash = StrokeDash::new(vec![0., *step as f32], 0.);
                    }
                    if let Some(path) = builder.finish() {
                        Element::path(path, rgb(color)?, Some(stroke)).append(ts, ops)?;
                    }
                }
                Paint::Vector { source, scale } => {
                    let scale = *scale as f32;
                    Element::art(source)?.append(ts.pre_scale(scale, scale), ops)?;
                }
                Paint::Png { image, bounds } => {
                    let local = png::placement(image.dimensions(), *bounds)
                        .ok_or("invalid PNG placement")?;
                    Element::Png(image.clone()).append(ts.pre_concat(local), ops)?;
                }
            }
        }
        Ok(())
    }
}

fn rgb(value: &str) -> Result<Color> {
    let c = value.parse::<svgtypes::Color>()?;
    Ok(Color::new_rgb(c.red, c.green, c.blue))
}

pub(super) enum Element {
    Path(Box<(Path, Color, Option<Stroke>)>),
    Png(Png),
    Art(Box<Tree>),
}

impl Element {
    fn path(path: Path, color: Color, stroke: Option<Stroke>) -> Self {
        Self::Path(Box::new((path, color, stroke)))
    }

    // Keep nested viewport clipping and opacity groups with the general
    // renderer. Only embedded vector artwork goes through usvg.
    fn art(content: &str) -> Result<Self> {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="1" height="1">{content}</svg>"#
        );
        let mut options = resvg::usvg::Options::default();
        // Only prepared, in-memory artwork belongs on this path.
        options.image_href_resolver.resolve_string = Box::new(|_, _| None);
        Ok(Self::Art(Box::new(Tree::from_str(&svg, &options)?)))
    }

    fn append(self, transform: Transform, ops: &mut Vec<Command<'_>>) -> Result<()> {
        let bounds = match &self {
            Self::Path(p) => p.0.bounds(),
            Self::Png(image) => {
                let (w, h) = image.dimensions();
                Rect::from_xywh(0., 0., w as f32, h as f32).ok_or("invalid PNG size")?
            }
            Self::Art(tree) => tree.root().layer_bounding_box().to_rect(),
        }
        .transform(transform)
        .ok_or("invalid drawing bounds")?;
        ops.push(Command {
            shape: Shape::Element(self),
            transform,
            rows: (bounds.top() - 4.) as usize..(bounds.bottom() + 4.).ceil() as usize,
        });
        Ok(())
    }

    pub(super) fn paint(&self, ts: Transform, dst: &mut PixmapMut<'_>) -> Option<()> {
        match self {
            Self::Png(image) => {
                // Images outside the decoded-pixel budget stay compressed
                // until this draw call, so they never accumulate across a page.
                let pixels = image.pixels().ok()?;
                png::draw(&pixels, ts, ImageRendering::default(), dst);
            }
            Self::Path(p) => {
                let (path, c, stroke) = p.as_ref();
                let mut paint = tiny_skia::Paint::default();
                paint.set_color_rgba8(c.red, c.green, c.blue, 255);
                if let Some(stroke) = stroke {
                    dst.stroke_path(path, &paint, stroke, ts, None);
                } else {
                    dst.fill_path(path, &paint, FillRule::Winding, ts, None);
                }
            }
            Self::Art(tree) => {
                if super::vector::draw_tree(tree, ts, dst).is_none() {
                    resvg::render(tree, ts, dst);
                }
            }
        }
        Some(())
    }
}

#[test]
fn uncached_png_matches_cached_pixels() {
    use notum_page::Bounds;
    use tiny_skia::IntSize;

    let mut source = Pixmap::new(3, 5).unwrap();
    source.fill(tiny_skia::Color::from_rgba8(19, 97, 216, 137));
    let bytes = source.encode_png().unwrap();
    let draw = |mut budget| {
        let can_cache = budget >= source.data().len();
        let image = Png::decode(bytes.clone(), &mut budget).unwrap();
        assert_eq!(image.cached().is_some(), can_cache);
        let drawing = Drawing::one(Paint::Png {
            image,
            bounds: Bounds {
                x: 1.625,
                y: 3.,
                width: 25.,
                height: 22.75,
            },
        });
        let raster = Raster {
            pages: &[],
            fonts: Vec::new(),
        };
        let mut commands = Vec::new();
        raster
            .append(
                &drawing,
                Transform::identity(),
                Color::black(),
                &mut commands,
            )
            .unwrap();
        super::draw(IntSize::from_wh(32, 32).unwrap(), &commands, 1).unwrap()
    };
    let cached = draw(source.data().len());
    assert!(cached.data().iter().any(|&b| b != 255));
    assert_eq!(cached, draw(0));
}
