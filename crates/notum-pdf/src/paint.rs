//! Translate Notum's axis-aligned page vocabulary to PDF graphics operations.
use super::{Font, Result, number, reuse};
use lopdf::{Dictionary, Document, ObjectId, Stream, dictionary};
use notum_page::{Bounds, Drawing, Glyph, LinkRegion, Paint, precision};
use roxmltree::{Node, StringStorage};
use std::{
    borrow::{Borrow, Cow},
    collections::{HashMap, hash_map::Entry},
    fmt::Write,
};
use tiny_skia::Pixmap;

#[derive(Clone, Copy)]
pub(super) struct Position {
    pub x: f64,
    pub y: f64,
    sx: f64,
    sy: f64,
}
impl Default for Position {
    fn default() -> Self {
        Self {
            x: 0.,
            y: 0.,
            sx: 1.,
            sy: 1.,
        }
    }
}
impl Position {
    pub fn at(x: f64, y: f64) -> Self {
        Self {
            x,
            y,
            ..Self::default()
        }
    }
    pub fn then(self, n: Node<'_, '_>) -> Result<Self> {
        let Some(raw) = n.attribute("transform") else {
            return Ok(self);
        };
        let t = raw.parse::<svgtypes::Transform>()?;
        if t.b != 0. || t.c != 0. || ![t.a, t.d, t.e, t.f].iter().all(|x| x.is_finite()) {
            return Err("unsupported page transform".into());
        }
        Ok(Self {
            x: self.x + t.e * self.sx,
            y: self.y + t.f * self.sy,
            sx: self.sx * t.a,
            sy: self.sy * t.d,
        })
    }
}

// Each export reads either typed pages or SVG. Both keys refer to the same
// original PNG data within their own adapter. Exact equality handles collisions.
#[derive(Hash, PartialEq, Eq)]
enum ImageKey<'src> {
    Png(&'src [u8]),
    Uri(Cow<'src, str>),
    // Vector fallback resolution depends on the placement's scale.
    Vector(&'src str, u32, u32),
}

#[derive(Default)]
pub(super) struct ImageCache<'src>(HashMap<ImageKey<'src>, ObjectId>);

// PDF TJ adjustments are subtracted from the current position in
// thousandths of the text size. Track the emitted pen, including rounding,
// so the error from each adjustment does not accumulate across the line.
#[derive(Clone, Copy, PartialEq)]
struct TextStyle {
    face: usize,
    bank: usize,
    size: f64,
    y: f64,
}

struct TextLine {
    style: TextStyle,
    next_x: f64,
    glyphs: usize,
    end: usize,
}

impl TextLine {
    const CLOSE: &'static str = ">]TJ ET\n";

    fn start(
        out: &mut String,
        style: TextStyle,
        x: f64,
        track: &mut reuse::Page,
        math: bool,
    ) -> Result<Self> {
        let TextStyle {
            face,
            bank,
            size,
            y,
        } = style;
        let start = out.len();
        write!(out, "BT /F{face}_{bank} {size} Tf ")?;
        let head = out.len();
        write!(out, "{x} {y} Td[<")?;
        track.run(start, head, out.len() - 1, x, y, math);
        Ok(Self {
            style,
            next_x: x,
            glyphs: 0,
            end: 0,
        })
    }

    fn accepts(&self, style: TextStyle, x: f64) -> bool {
        // Periodic absolute origins bound drift in single-precision readers.
        // Start a new object for distant placements instead of a huge TJ value.
        self.style == style && self.glyphs < 256 && (self.next_x - x).abs() < 16. * style.size
    }

    fn position(&mut self, out: &mut String, x: f64, track: &mut reuse::Page) -> Result<()> {
        let delta = self.next_x - x;
        if delta.abs() > 0.00001 {
            let adjustment = precision::<3>(delta * 1000. / self.style.size);
            if adjustment.fract() == 0. {
                write!(out, ">{}<", adjustment as i64)?;
            } else {
                write!(out, ">{adjustment}<")?;
            }
            self.next_x -= adjustment * self.style.size / 1000.;
            if adjustment < -150. {
                track.word(out.len() - 1, self.next_x);
            }
        }
        Ok(())
    }
}

pub(super) struct Painter<'a, 'f, 'src> {
    pub doc: &'a mut Document,
    fonts: &'a mut [Font<'f>],
    h: f64,
    text: Option<TextLine>,
    pub content: String,
    pub images: Dictionary,
    pub graphics_states: Dictionary,
    image_cache: &'a mut ImageCache<'src>,
    pub links: Vec<(LinkRegion, ObjectId)>,
    pub owner: Option<ObjectId>,
    pub reuse: reuse::Page,
}

impl<'a, 'f, 'src> Painter<'a, 'f, 'src> {
    pub fn new(
        doc: &'a mut Document,
        fonts: &'a mut [Font<'f>],
        image_cache: &'a mut ImageCache<'src>,
        h: f64,
    ) -> Self {
        Self {
            doc,
            fonts,
            h,
            text: None,
            content: String::new(),
            images: Dictionary::new(),
            graphics_states: Dictionary::new(),
            image_cache,
            links: Vec::new(),
            owner: None,
            reuse: reuse::Page::default(),
        }
    }

    fn embed(doc: &mut Document, pixmap: &Pixmap) -> ObjectId {
        let (width, height) = (pixmap.width(), pixmap.height());
        let mut rgb = Vec::with_capacity(width as usize * height as usize * 3);
        let mut alpha = Vec::with_capacity(width as usize * height as usize);
        for px in pixmap.pixels() {
            let px = px.demultiply();
            rgb.extend([px.red(), px.green(), px.blue()]);
            alpha.push(px.alpha());
        }
        let mut info = dictionary! {"Type"=>"XObject","Subtype"=>"Image","BitsPerComponent"=>8,
        "Width"=>width as i64,"Height"=>height as i64,"ColorSpace"=>"DeviceRGB"};
        if alpha.iter().any(|a| *a < 255) {
            let mut mask = info.clone();
            mask.set("ColorSpace", "DeviceGray");
            info.set("SMask", doc.add_object(Stream::new(mask, alpha)));
        }
        doc.add_object(Stream::new(info, rgb))
    }

    fn image<T: Borrow<Pixmap>>(
        &mut self,
        key: ImageKey<'src>,
        pixels: impl FnOnce() -> Result<T>,
        p: Position,
        w: f64,
        h: f64,
    ) -> Result<()> {
        // The stream and its soft mask belong to the document. Keep page-local
        // resource names, transforms and marked content in placement order.
        let object = match self.image_cache.0.entry(key) {
            Entry::Occupied(entry) => *entry.get(),
            Entry::Vacant(entry) => *entry.insert(Self::embed(self.doc, pixels()?.borrow())),
        };
        let name = format!("I{}", self.images.len());
        self.images.set(name.clone(), object);
        writeln!(
            self.content,
            "q {w:.5} 0 0 {h:.5} {:.5} {:.5} cm /{name} Do Q",
            p.x,
            self.h - p.y - h
        )?;
        Ok(())
    }

    fn run(
        &mut self,
        face: usize,
        scale: f64,
        glyphs: impl IntoIterator<Item = Glyph>,
        cluster: Option<&str>,
    ) -> Result<Bounds> {
        // The last face supplies formulae. Keep their individual placements
        // so readers preserve the mapping of ActualText to mathematical ink.
        let math = Some(face) == self.fonts.len().checked_sub(1);
        let font = self.fonts.get_mut(face).ok_or("invalid PDF font index")?;
        let em = font.em();
        let size = em * scale;
        let digits = font.code_digits();
        let mut area = None::<Bounds>;
        let pdf_size = precision::<5>(size);
        // Every run leaves a complete text object. A new word can reopen
        // it only when no graphics or marked-content operator intervened.
        let mut line = self
            .text
            .take()
            .filter(|line| line.end == self.content.len());
        if let Some(previous) = &line {
            self.content.truncate(previous.end - TextLine::CLOSE.len());
        }
        for g in glyphs {
            let (bank, code, advance) = font.encode(g.id, cluster)?;
            let style = TextStyle {
                face,
                bank,
                size: pdf_size,
                y: precision::<5>(self.h - g.baseline),
            };
            let x = precision::<5>(g.x);
            let current = if let Some(current) = &mut line
                && !math
                && current.accepts(style, x)
            {
                current.position(&mut self.content, x, &mut self.reuse)?;
                current
            } else {
                if line.is_some() {
                    self.content.push_str(TextLine::CLOSE);
                }
                line.insert(TextLine::start(
                    &mut self.content,
                    style,
                    x,
                    &mut self.reuse,
                    math,
                )?)
            };
            current.glyphs += 1;
            current.next_x += advance / em * pdf_size;
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            for byte in &code.to_be_bytes()[2 - digits / 2..] {
                self.content.push(char::from(HEX[usize::from(byte >> 4)]));
                self.content.push(char::from(HEX[usize::from(byte & 15)]));
            }
            let b = Bounds {
                x: g.x,
                y: g.baseline - size * 0.85,
                width: size * advance / em,
                height: size * 1.1,
            };
            area = Some(area.map_or(b, |a| a.union(b)));
        }
        let area = area.ok_or("empty glyph run")?;
        if let Some(mut line) = line {
            self.content.push_str(TextLine::CLOSE);
            line.end = self.content.len();
            self.reuse.close(line.end);
            self.text = Some(line);
        }
        Ok(area)
    }

    fn glyph_group(&mut self, n: Node<'_, '_>, p: Position) -> Result<Bounds> {
        let mut index = None;
        let mut glyphs = Vec::new();
        for node in n.children().filter(|e| e.has_tag_name("use")) {
            let pos = p.then(node)?;
            let href = node.attribute("href").ok_or("missing glyph ID")?;
            let (face, id) = if let Some(rest) = href.strip_prefix("#f") {
                let (font, id) = rest.split_once('-').ok_or("malformed glyph ID")?;
                (font.parse::<usize>()?, id)
            } else {
                let (_, id) = href.rsplit_once("-g").ok_or("malformed formula glyph ID")?;
                (self.fonts.len() - 1, id)
            };
            if index.is_some_and(|(i, s)| i != face || s != pos.sx) {
                return Err("mixed font run".into());
            }
            index = Some((face, pos.sx));
            glyphs.push(Glyph {
                id: id.parse()?,
                x: pos.x + number(node, "x")? * pos.sx,
                baseline: pos.y + number(node, "y")? * pos.sy,
            });
        }
        let (face, scale) = index.ok_or("missing PDF glyph run")?;
        self.run(face, scale, glyphs, n.attribute("data-cluster"))
    }

    fn vector(&mut self, data: &'src str, p: Position) -> Result<()> {
        let tree = resvg::usvg::Tree::from_str(data, &Default::default())?;
        let w = f64::from(tree.size().width()) * p.sx;
        let h = f64::from(tree.size().height()) * p.sy;
        if crate::vector::supported(tree.root()) {
            writeln!(
                self.content,
                "q {:.8} 0 0 {:.8} {:.6} {:.6} cm 0 0 {:.6} {:.6} re W n",
                p.sx,
                -p.sy,
                p.x,
                self.h - p.y,
                tree.size().width(),
                tree.size().height()
            )?;
            crate::vector::draw(tree.root(), &mut self.content, &mut self.graphics_states)?;
            self.content.push_str("Q\n");
        } else {
            let (width, height) = ((w * 3.).ceil() as u32, (h * 3.).ceil() as u32);
            if u64::from(width) * u64::from(height) > 16_000_000 {
                return Err("PDF vector preview too large".into());
            }
            let render = || {
                let mut image = Pixmap::new(width, height).ok_or("invalid vector size")?;
                let transform = tiny_skia::Transform::from_scale(
                    width as f32 / tree.size().width(),
                    height as f32 / tree.size().height(),
                );
                resvg::render(&tree, transform, &mut image.as_mut());
                Ok(image)
            };
            self.image(ImageKey::Vector(data, width, height), render, p, w, h)?;
        }
        Ok(())
    }
    fn png(uri: &str) -> Result<Pixmap> {
        let data = notum_base64::decode(
            uri.strip_prefix("data:image/png;base64,")
                .ok_or("expected embedded PNG")?,
        )?;
        let pixmap = Pixmap::decode_png(&data)?;
        Ok(pixmap)
    }
    fn fill(&mut self, color: &str) -> Result<()> {
        let c = color.parse::<svgtypes::Color>()?;
        writeln!(
            self.content,
            "q {} {} {} rg",
            precision::<6>(f64::from(c.red) / 255.),
            precision::<6>(f64::from(c.green) / 255.),
            precision::<6>(f64::from(c.blue) / 255.)
        )?;
        Ok(())
    }

    // SVG rotates clockwise in page space. PDF uses an upward y axis.
    fn rotate(
        &mut self,
        origin: Position,
        angle: f64,
        paint: impl FnOnce(&mut Self) -> Result<Option<Bounds>>,
    ) -> Result<Option<Bounds>> {
        if !angle.is_finite() {
            return Err("invalid label rotation".into());
        }
        let (s, c) = angle.to_radians().sin_cos();
        let (x, y) = (origin.x, self.h - origin.y);
        let (e, f) = (x - c * x - s * y, y + s * x - c * y);
        writeln!(
            self.content,
            "q {c:.10} {:.10} {s:.10} {c:.10} {e:.8} {f:.8} cm",
            -s
        )?;
        let area = paint(self)?;
        self.content.push_str("Q\n");
        Ok(area.map(|b| {
            let dx = b.x + b.width / 2. - origin.x;
            let dy = b.y + b.height / 2. - origin.y;
            let width = c.abs() * b.width + s.abs() * b.height;
            let height = s.abs() * b.width + c.abs() * b.height;
            Bounds {
                x: origin.x + c * dx - s * dy - width / 2.,
                y: origin.y + s * dx + c * dy - height / 2.,
                width,
                height,
            }
        }))
    }

    fn begin_rule(&mut self, color: &str, weight: f64, dot_spacing: Option<f64>) -> Result<()> {
        let c = color.parse::<svgtypes::Color>()?;
        writeln!(
            self.content,
            "q {} {} {} RG {} w",
            precision::<6>(f64::from(c.red) / 255.),
            precision::<6>(f64::from(c.green) / 255.),
            precision::<6>(f64::from(c.blue) / 255.),
            precision::<5>(weight)
        )?;
        if let Some(step) = dot_spacing {
            if !step.is_finite() || step <= 0. {
                return Err("invalid dot spacing".into());
            }
            writeln!(self.content, "1 J [0 {step}] 0 d")?;
        }
        Ok(())
    }

    pub fn draw(&mut self, ink: &'src Drawing, p: Position) -> Result<Option<Bounds>> {
        let mut area = None::<Bounds>;
        for op in &ink.0 {
            if let Some(b) = self.draw_op(op, p)? {
                area = Some(area.map_or(b, |a| a.union(b)));
            }
        }
        Ok(area)
    }

    pub fn draw_op(&mut self, op: &'src Paint, p: Position) -> Result<Option<Bounds>> {
        match op {
            Paint::Rotate(degrees, child) => {
                return self.rotate(p, *degrees, |this| this.draw(child, p));
            }
            Paint::Translate(x, y, child) => {
                return self.draw(child, Position::at(p.x + x, p.y + y));
            }
            Paint::Fill(color, child) => {
                self.fill(color)?;
                let area = self.draw(child, p)?;
                self.content.push_str("Q\n");
                return Ok(area);
            }
            Paint::Replacement(text, child) => {
                writeln!(
                    self.content,
                    "/Span << /ActualText <FEFF{}> >> BDC",
                    super::unicode_hex(text)
                )?;
                let area = self.draw(child, p)?;
                self.content.push_str("EMC\n");
                return Ok(area);
            }
            Paint::Link(target, child) => {
                let bounds = self.draw(child, p)?.ok_or("empty link")?;
                self.links.push((
                    LinkRegion {
                        target: target.clone(),
                        bounds,
                    },
                    self.owner.ok_or("link outside content")?,
                ));
                return Ok(Some(bounds));
            }
            Paint::Cell { content, .. } => return self.draw(content, p),
            Paint::Glyphs {
                face,
                scale,
                glyphs,
                cluster,
            } => {
                let face = face.unwrap_or(self.fonts.len() - 1);
                let positioned = glyphs.iter().map(|g| Glyph {
                    id: g.id,
                    x: p.x + g.x * scale,
                    baseline: p.y - g.baseline * scale,
                });
                return self
                    .run(face, *scale, positioned, cluster.as_deref())
                    .map(Some);
            }
            Paint::Rect(b) => writeln!(
                self.content,
                "{:.5} {:.5} {:.5} {:.5} re f",
                p.x + b.x,
                self.h - (p.y + b.y) - b.height,
                b.width,
                b.height
            )?,
            Paint::Rule {
                y,
                length,
                weight,
                color,
                dot_spacing,
            } => {
                self.begin_rule(color, *weight, *dot_spacing)?;
                let height = self.h - p.y - y;
                writeln!(
                    self.content,
                    "{:.5} {height:.5} m\n{:.5} {height:.5} l\nS Q",
                    p.x,
                    p.x + length
                )?;
            }
            Paint::Vector { source, scale } => self.vector(
                source,
                Position {
                    sx: *scale,
                    sy: *scale,
                    ..p
                },
            )?,
            Paint::Png { image, bounds: b } => self.image(
                ImageKey::Png(image.bytes()),
                || image.pixels(),
                Position::at(p.x + b.x, p.y + b.y),
                b.width,
                b.height,
            )?,
        }
        Ok(None)
    }

    pub fn paint(&mut self, n: Node<'_, 'src>, parent: Position) -> Result<Option<Bounds>> {
        if n.has_tag_name("g")
            && let Some(angle) = n
                .attribute("transform")
                .and_then(|s| s.strip_prefix("rotate("))
                .and_then(|s| s.strip_suffix(')'))
        {
            let mut children = n.children().filter(|c| c.is_element());
            let child = children.next().ok_or("empty rotated label")?;
            if children.next().is_some() {
                return Err("expected one centred label".into());
            }
            return self.rotate(parent, angle.parse()?, |this| this.paint(child, parent));
        }
        let p = parent.then(n)?;
        if n.has_tag_name("metadata") || n.has_tag_name("defs") {
            return Ok(None);
        }
        // Restrict replacement text to the affected token. Replacing an entire
        // line can corrupt a reader's character-to-position mapping.
        let replacement = if n.attribute("data-direction") == Some("rtl") {
            // Preserve the logical order of the whole RTL line across visual runs.
            n.parent_element()
                .and_then(|row| row.attribute("aria-label"))
                .map(str::to_owned)
        } else if n
            .ancestors()
            .skip(1)
            .any(|a| a.attribute("data-direction") == Some("rtl"))
        {
            None
        } else if let Some(logical) = n.attribute("data-logical") {
            Some(logical.to_owned())
        } else if n.attribute("data-role") == Some("inline-math") {
            n.descendants().find(|m| m.has_tag_name("math")).map(|m| {
                m.descendants()
                    .filter(|t| t.is_text())
                    .filter_map(|t| t.text())
                    .collect::<String>()
            })
        } else if n.next_sibling_element().is_none()
            && n.parent_element()
                .is_some_and(|p| p.attribute("data-continues") == Some("word"))
        {
            // A line-end hyphen is ink only. Keep the author's fragment as
            // logical text. Readers may still emit a line break between halves.
            n.ancestors()
                .find(|e| e.has_attribute("data-block"))
                .and_then(|e| e.attribute("aria-label"))
                .and_then(|s| s.split_whitespace().next_back())
                .map(str::to_owned)
        } else {
            None
        };
        if let Some(text) = &replacement {
            writeln!(
                self.content,
                "/Span << /ActualText <FEFF{}> >> BDC",
                super::unicode_hex(text)
            )?;
        }
        let fill = n.attribute("fill");
        if let Some(color) = fill {
            self.fill(color)?;
        }
        let mut area = None::<Bounds>;
        match n.tag_name().name() {
            "image" => {
                let uri = n
                    .attribute_node(("http://www.w3.org/1999/xlink", "href"))
                    .or_else(|| n.attribute_node("href"))
                    .ok_or("missing PNG")?;
                // The XML tree is transient. Borrow from the page buffer,
                // copying only attributes normalized by the XML parser.
                let key = match uri.value_storage() {
                    StringStorage::Borrowed(s) => Cow::Borrowed(*s),
                    StringStorage::Owned(s) => Cow::Owned(s.to_string()),
                };
                let origin = Position {
                    x: p.x + number(n, "x")? * p.sx,
                    y: p.y + number(n, "y")? * p.sy,
                    ..p
                };
                self.image(
                    ImageKey::Uri(key),
                    || Self::png(uri.value()),
                    origin,
                    number(n, "width")? * p.sx,
                    number(n, "height")? * p.sy,
                )?;
            }
            "path" => {
                let stroke = n.attribute("stroke").ok_or("missing rule color")?;
                let width = number(n, "stroke-width")?;
                let spacing = n
                    .attribute("stroke-dasharray")
                    .map(|pattern| -> Result<f64> {
                        let step = pattern.strip_prefix("0 ").ok_or("invalid dotted rule")?;
                        Ok(step.parse()?)
                    })
                    .transpose()?;
                self.begin_rule(stroke, width, spacing)?;
                let commands =
                    svgtypes::SimplifyingPathParser::from(n.attribute("d").ok_or("empty rule")?);
                for command in commands {
                    use svgtypes::SimplePathSegment::*;
                    let (x, y, op) = match command? {
                        MoveTo { x, y } => (x, y, "m"),
                        LineTo { x, y } => (x, y, "l"),
                        _ => return Err("invalid rule shape".into()),
                    };
                    writeln!(
                        self.content,
                        "{:.5} {:.5} {op}",
                        p.x + x * p.sx,
                        self.h - p.y - y * p.sy
                    )?;
                }
                self.content.push_str("S Q\n");
            }
            "rect" => {
                let x = p.x + number(n, "x")? * p.sx;
                let y = p.y + number(n, "y")? * p.sy;
                let width = number(n, "width")? * p.sx;
                let height = number(n, "height")? * p.sy;
                writeln!(
                    self.content,
                    "{x:.5} {:.5} {width:.5} {height:.5} re f",
                    self.h - y - height
                )?;
            }
            "g" if n.attribute("data-role") == Some("vector") => {
                let child = n.first_element_child().ok_or("empty vector")?;
                let data = &child.document().input_text()[child.range()];
                self.vector(data, p)?;
            }
            "g" | "a" => {
                if n.children().any(|e| e.has_tag_name("use")) {
                    area = Some(self.glyph_group(n, p)?);
                }
                for child in n
                    .children()
                    .filter(|e| e.is_element() && !e.has_tag_name("use"))
                {
                    if let Some(b) = self.paint(child, p)? {
                        area = Some(area.map_or(b, |a| a.union(b)))
                    }
                }
                if n.has_tag_name("a") {
                    let href = n.attribute("href").ok_or("missing link")?;
                    let target = if href.starts_with("https://") {
                        href
                    } else {
                        let (_, id) = href.split_once('#').ok_or("missing link anchor")?;
                        if id.contains('/') {
                            return Err("invalid internal link".into());
                        }
                        id
                    };
                    self.links.push((
                        LinkRegion {
                            target: target.to_owned(),
                            bounds: area.ok_or("empty link")?,
                        },
                        self.owner.ok_or("link outside content")?,
                    ));
                }
            }
            tag => return Err(format!("unsupported Notum SVG element {tag}").into()),
        };
        if fill.is_some() {
            self.content.push_str("Q\n");
        }
        if replacement.is_some() {
            self.content.push_str("EMC\n");
        }
        Ok(area)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalized_image_key_outlives_the_xml_tree() -> Result<()> {
        let png = Pixmap::new(1, 1).unwrap().encode_png()?;
        let uri = format!("data:image/png;base64,{}", notum_base64::encode(&png));
        let plain = format!(r#"<image href="{uri}" width="1" height="1"/>"#);
        let escaped = plain.replace("data:", "data&#58;");
        let mut doc = Document::with_version("1.7");
        let mut cache = ImageCache::default();
        let mut painter = Painter::new(&mut doc, &mut [], &mut cache, 100.);
        for source in [&escaped, &plain] {
            let xml = roxmltree::Document::parse(source)?;
            painter.paint(xml.root_element(), Position::default())?;
        }
        assert_eq!(painter.images.get(b"I0")?, painter.images.get(b"I1")?);
        Ok(())
    }

    #[test]
    fn vector_raster_reuse_respects_pixel_size() -> Result<()> {
        // A pair of overlapping shapes requires true group compositing.
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="3">
            <g opacity=".5"><rect width="2" height="3"/><circle cx="1" cy="1" r="1"/></g>
        </svg>"#;
        let mut doc = Document::with_version("1.7");
        let mut cache = ImageCache::default();
        let mut painter = Painter::new(&mut doc, &mut [], &mut cache, 100.);
        painter.vector(svg, Position::default())?;
        painter.vector(svg, Position::at(4., 5.))?;
        painter.vector(
            svg,
            Position {
                sx: 2.,
                ..Position::default()
            },
        )?;
        assert_eq!(painter.images.get(b"I0")?, painter.images.get(b"I1")?);
        assert_ne!(painter.images.get(b"I0")?, painter.images.get(b"I2")?);
        assert_eq!(painter.content.matches(" Do Q").count(), 3);
        Ok(())
    }
}
