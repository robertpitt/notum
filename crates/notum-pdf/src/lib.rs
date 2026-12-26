//! Export Notum's own fixed-page SVG vocabulary to tagged PDF 1.7.
//! Text is painted with the original fonts at the final glyph coordinates.
//! This is not a general SVG importer or a PDF/UA conformance claim.
#![forbid(unsafe_code)]
mod fonts;
mod paint;
mod serialize;
mod vector;

use fonts::Font;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};
use notum_page::{Bounds, FixedPage, Paint};
use roxmltree::{Document as Xml, Node};
use std::{collections::BTreeMap, fmt::Write, path::Path};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn unicode_hex(text: &str) -> String {
    let mut out = String::new();
    for c in text.encode_utf16() {
        write!(out, "{c:04X}").unwrap();
    }
    out
}

fn pdf_string(text: &str) -> Object {
    let bytes = [0xfe, 0xff]
        .into_iter()
        .chain(text.encode_utf16().flat_map(u16::to_be_bytes))
        .collect();
    Object::String(bytes, lopdf::StringFormat::Hexadecimal)
}

fn number(node: Node<'_, '_>, key: &str) -> Result<f64> {
    let s = node.attribute(key).unwrap_or("0");
    let n = s.strip_suffix("pt").unwrap_or(s).parse::<f64>()?;
    if !n.is_finite() {
        return Err("non-finite page coordinate".into());
    }
    Ok(n)
}

fn dimensions(root: Node<'_, '_>) -> Result<(f64, f64)> {
    let (w, h) = (number(root, "width")?, number(root, "height")?);
    validate_size(w, h)
}

fn validate_size(w: f64, h: f64) -> Result<(f64, f64)> {
    if !(w > 0.0 && h > 0.0 && w <= 14400.0 && h <= 14400.0) {
        return Err("invalid PDF page size".into());
    }
    Ok((w, h))
}

type Targets = BTreeMap<String, (ObjectId, f64, f64)>;

struct Structure {
    root: ObjectId,
    article: ObjectId,
    elements: Vec<Object>,
    numbers: Vec<Object>,
    annotations: Vec<Object>,
    by_block: BTreeMap<String, ObjectId>,
    in_book: bool,
}

impl Structure {
    fn new(doc: &mut Document) -> Self {
        Self {
            root: doc.new_object_id(),
            article: doc.new_object_id(),
            elements: vec![],
            numbers: vec![],
            annotations: vec![],
            by_block: BTreeMap::new(),
            in_book: false,
        }
    }

    fn block(&mut self, doc: &mut Document, n: Node<'_, '_>) -> Result<ObjectId> {
        let id = n.attribute("data-block").ok_or("missing block ID")?;
        let kind = n.attribute("data-kind").unwrap_or("p");
        let language = n.first_element_child().and_then(|g| g.attribute("lang"));
        let text = if matches!(kind, "figure" | "equation") {
            let label = n
                .descendants()
                .find(|e| e.attribute("role") == Some("img"))
                .and_then(|e| e.attribute("aria-label"))
                .or(n.attribute("aria-label"))
                .unwrap_or("");
            if kind == "equation" {
                let formula: String = n
                    .descendants()
                    .filter(|m| m.has_tag_name("math"))
                    .flat_map(|m| {
                        m.descendants()
                            .filter(|t| t.is_text())
                            .filter_map(|t| t.text())
                    })
                    .collect();
                format!("{formula} {label}")
            } else {
                label.into()
            }
        } else {
            String::new()
        };
        self.register(doc, id, kind, language, &text)
    }

    fn register(
        &mut self,
        doc: &mut Document,
        id: &str,
        kind: &str,
        language: Option<&str>,
        text: &str,
    ) -> Result<ObjectId> {
        let role = match kind {
            "title" => "H1",
            "chapter" | "appendix" => {
                self.in_book = true;
                "H2"
            }
            "section" if self.in_book => "H3",
            "subsection" if self.in_book => "H4",
            "subsubsection" if self.in_book => "H5",
            "section" | "bibliography" | "index" => "H2",
            "subsection" => "H3",
            "subsubsection" => "H4",
            "theorem" | "proof" => "Div",
            "code" => "Code",
            "ordered-item" | "unordered-item" => "LI",
            "figure" => "Figure",
            "equation" => "Formula",
            "entry" => "BibEntry",
            "footnote" | "margin" => "Note",
            "table" | "table-caption" => "Table",
            _ => "P",
        };
        let key = if let Some(key) = self.by_block.get(id) {
            *key
        } else if role == "LI" {
            // A list owner and its items may span page boundaries. Group
            // identifiers use an internal namespace outside authored labels.
            let (list, _) = id.rsplit_once("-item-").ok_or("missing list owner")?;
            let group = format!("list!{list}");
            let parent = *self.by_block.entry(group).or_insert_with(|| {
                let list=doc.add_object(dictionary! {"Type"=>"StructElem","S"=>"L","P"=>self.article,"K"=>Object::Array(vec![])});
                self.elements.push(list.into());
                list
            });
            let item = Self::child(doc, parent, "LI")?;
            let key = Self::child(doc, item, "LBody")?;
            self.by_block.insert(id.into(), key);
            key
        } else {
            let mut element = dictionary! {"Type"=>"StructElem","S"=>role,"P"=>self.article,"K"=>Object::Array(vec![])};
            if let Some(lang) = language {
                element.set("Lang", Object::string_literal(lang));
            }
            if role == "Div" {
                let title = if kind == "theorem" {
                    "Theorem"
                } else {
                    "Proof"
                };
                element.set("T", Object::string_literal(title));
            }
            if role == "Figure" || role == "Formula" {
                element.set("Alt", pdf_string(text));
            }
            let key = doc.add_object(element);
            self.elements.push(key.into());
            self.by_block.insert(id.into(), key);
            key
        };
        Ok(key)
    }

    fn child(doc: &mut Document, parent: ObjectId, role: &str) -> Result<ObjectId> {
        let mut node =
            dictionary! {"Type"=>"StructElem","S"=>role,"P"=>parent,"K"=>Object::Array(vec![])};
        if role == "TH" {
            node.set("A", dictionary! {"O"=>"Table","Scope"=>"Column"});
        }
        let child = doc.add_object(node);
        doc.get_object_mut(parent)?
            .as_dict_mut()?
            .get_mut(b"K")?
            .as_array_mut()?
            .push(child.into());
        Ok(child)
    }

    fn cell(
        doc: &mut Document,
        parent: ObjectId,
        heading: bool,
        columns: usize,
        rows: usize,
    ) -> Result<ObjectId> {
        let id = Self::child(doc, parent, if heading { "TH" } else { "TD" })?;
        if columns > 1 || rows > 1 {
            let mut attrs = dictionary! {"O"=>"Table"};
            if heading {
                attrs.set("Scope", "Column");
            }
            if columns > 1 {
                attrs.set("ColSpan", columns as i64);
            }
            if rows > 1 {
                attrs.set("RowSpan", rows as i64);
            }
            doc.get_object_mut(id)?.as_dict_mut()?.set("A", attrs);
        }
        Ok(id)
    }
    fn mark(
        painter: &mut paint::Painter<'_, '_, '_>,
        page: ObjectId,
        nodes: &mut Vec<Object>,
        key: ObjectId,
    ) -> Result<()> {
        let mcid = nodes.len();
        let children = painter
            .doc
            .get_object_mut(key)?
            .as_dict_mut()?
            .get_mut(b"K")?
            .as_array_mut()?;
        children.push(dictionary! {"Type"=>"MCR","Pg"=>page,"MCID"=>mcid as i64}.into());
        nodes.push(key.into());
        writeln!(painter.content, "/Span << /MCID {mcid} >> BDC")?;
        painter.owner = Some(key);
        Ok(())
    }

    fn table_row<'src>(
        painter: &mut paint::Painter<'_, '_, 'src>,
        page: ObjectId,
        nodes: &mut Vec<Object>,
        key: ObjectId,
        n: Node<'_, 'src>,
    ) -> Result<()> {
        let row = Self::child(painter.doc, key, "TR")?;
        let g = n.first_element_child().ok_or("empty table row")?;
        let position = paint::Position::default().then(n)?.then(g)?;
        for cell in g.children().filter(|c| c.is_element()) {
            let role = match cell.attribute("role") {
                Some("columnheader") => Some("TH"),
                Some("cell") => Some("TD"),
                _ => None,
            };
            if let Some(role) = role {
                let cols = cell.attribute("aria-colspan").unwrap_or("1").parse()?;
                let rows = cell.attribute("aria-rowspan").unwrap_or("1").parse()?;
                let item = Self::cell(painter.doc, row, role == "TH", cols, rows)?;
                Self::mark(painter, page, nodes, item)?;
            } else {
                painter.content.push_str("/Artifact BMC\n");
            }
            painter.paint(cell, position)?;
            painter.content.push_str("EMC\n");
        }
        Ok(())
    }

    fn placed<'src>(
        &mut self,
        painter: &mut paint::Painter<'_, '_, 'src>,
        page: ObjectId,
        nodes: &mut Vec<Object>,
        fixed: &'src FixedPage,
    ) -> Result<()> {
        for line in &fixed.lines {
            let pos = paint::Position::at(line.bounds.x, line.bounds.y);
            if let Some(id) = line.id.as_deref() {
                let mut key = self.register(
                    painter.doc,
                    id,
                    &line.role,
                    line.language.as_deref(),
                    &line.label,
                )?;
                match line.role.as_str() {
                    "table" => {
                        let row = Self::child(painter.doc, key, "TR")?;
                        for cell in &line.ink.0 {
                            if let Paint::Cell {
                                heading,
                                columns,
                                rows,
                                ..
                            } = cell
                            {
                                let child =
                                    Self::cell(painter.doc, row, *heading, *columns, *rows)?;
                                Self::mark(painter, page, nodes, child)?;
                            } else {
                                painter.content.push_str("/Artifact BMC\n");
                            }
                            painter.draw_op(cell, pos)?;
                            painter.content.push_str("EMC\n");
                        }
                        continue;
                    }
                    "table-caption" => key = Self::child(painter.doc, key, "Caption")?,
                    _ => {}
                }
                Self::mark(painter, page, nodes, key)?;
            } else {
                painter.content.push_str("/Artifact BMC\n");
                painter.owner = None;
            }
            painter.draw(&line.ink, pos)?;
            painter.content.push_str("EMC\n");
        }
        Ok(())
    }

    fn finish(mut self, doc: &mut Document) {
        self.numbers.append(&mut self.annotations);
        let tree = doc.add_object(dictionary! {"Nums"=>self.numbers});
        doc.objects.insert(
            self.article,
            dictionary! {"Type"=>"StructElem","S"=>"Document","P"=>self.root,"K"=>self.elements}
                .into(),
        );
        doc.objects.insert(
            self.root,
            dictionary! {"Type"=>"StructTreeRoot","K"=>self.article,"ParentTree"=>tree}.into(),
        );
    }
}

/// Export a complete ordered set of compiler-generated SVG pages. The font
/// directory must match the one used for layout. Empty selects bundled faces.
///
/// Returns an error before writing any bytes if geometry, input images, links or
/// font resources cannot be resolved.
pub fn export(pages: &[String], faces: &Path) -> Result<Vec<u8>> {
    export_svg(&pages.iter().map(String::as_str).collect::<Vec<_>>(), faces)
}

/// Use borrowed pages directly when a preview already owns the SVG buffers.
pub fn export_svg(pages: &[&str], faces: &Path) -> Result<Vec<u8>> {
    export_pages(Pages::Svg(pages), faces)
}

/// Export from layout operations without parsing generated SVG pages.
/// Use the same faces used to lay out the document.
pub fn export_placed(pages: &[FixedPage], faces: &Path) -> Result<Vec<u8>> {
    export_pages(Pages::Fixed(pages), faces)
}

#[derive(Clone, Copy)]
enum Pages<'a> {
    Svg(&'a [&'a str]),
    Fixed(&'a [FixedPage]),
}

fn export_pages(pages: Pages<'_>, faces: &Path) -> Result<Vec<u8>> {
    let count = match pages {
        Pages::Svg(s) => s.len(),
        Pages::Fixed(f) => f.len(),
    };
    if count == 0 {
        return Err("no PDF pages".into());
    }
    let mut families = None;
    let mut select = |font: &str, math: &str| -> Result<()> {
        let pair = (font.to_owned(), math.to_owned());
        if families.as_ref().is_some_and(|prior| prior != &pair) {
            return Err("inconsistent PDF font families".into());
        }
        families = Some(pair);
        Ok(())
    };
    let mut doc = Document::with_version("1.7");
    let parent = doc.new_object_id();
    let resources = doc.new_object_id();
    let ids: Vec<_> = (0..count).map(|_| doc.new_object_id()).collect();
    let mut structure = Structure::new(&mut doc);
    let mut destinations = Targets::new();
    let mut language = None;
    // Bind forward and backward links to actual pages before painting.
    match pages {
        Pages::Fixed(fixed) => {
            language = Some(fixed[0].language.clone());
            for (sheet, &id) in fixed.iter().zip(&ids) {
                select(&sheet.font, &sheet.math_font)?;
                validate_size(sheet.width, sheet.height)?;
                for line in sheet.lines.iter().filter(|l| l.anchor) {
                    let key = line.id.as_deref().ok_or("missing anchor ID")?;
                    if destinations
                        .insert(
                            key.into(),
                            (id, line.bounds.x, sheet.height - line.bounds.y),
                        )
                        .is_some()
                    {
                        return Err(format!("duplicate PDF destination {key}").into());
                    }
                }
            }
        }
        Pages::Svg(svg) => {
            for (source, &id) in svg.iter().zip(&ids) {
                let xml = Xml::parse(source)?;
                let root = xml.root_element();
                select(
                    root.attribute("data-font").unwrap_or_default(),
                    root.attribute("data-math_font").unwrap_or_default(),
                )?;
                if language.is_none() {
                    language = root.attribute("lang").map(str::to_owned);
                }
                let (_, height) = dimensions(root)?;
                for line in root.children().filter(|e| e.has_attribute("data-block")) {
                    if let Some(key) = line.attribute("id") {
                        let t = paint::Position::default().then(line)?;
                        if destinations
                            .insert(key.into(), (id, t.x, height - t.y))
                            .is_some()
                        {
                            return Err(format!("duplicate PDF destination {key}").into());
                        }
                    }
                }
            }
        }
    }
    let (font, math) = families.ok_or("no PDF font selection")?;
    let mut bytes = notum_fonts::family_faces(faces, &font)?;
    bytes.push(notum_fonts::family_math(faces, &math)?);
    let mut fonts = bytes
        .iter()
        .map(|v| Font::new(v))
        .collect::<Result<Vec<_>>>()?;
    let mut image_cache = paint::ImageCache::default();
    for (index, &page) in ids.iter().enumerate() {
        let xml;
        let (w, h) = match pages {
            Pages::Svg(svg) => {
                let parsed = Xml::parse(svg[index])?;
                let size = dimensions(parsed.root_element())?;
                xml = Some(parsed);
                size
            }
            Pages::Fixed(f) => {
                xml = None;
                (f[index].width, f[index].height)
            }
        };
        let mut painter = paint::Painter::new(&mut doc, &mut fonts, &mut image_cache, h);
        let mut nodes = Vec::new();
        if let Some(xml) = xml {
            let root = xml.root_element();
            for n in root.children().filter(|e| e.is_element()) {
                if n.has_attribute("data-block") {
                    let mut key = structure.block(painter.doc, n)?;
                    match n.attribute("data-kind") {
                        Some("table") => {
                            Structure::table_row(&mut painter, page, &mut nodes, key, n)?;
                            continue;
                        }
                        Some("table-caption") => {
                            key = Structure::child(painter.doc, key, "Caption")?
                        }
                        _ => {}
                    }
                    Structure::mark(&mut painter, page, &mut nodes, key)?;
                } else if n.has_tag_name("g") {
                    painter.content.push_str("/Artifact BMC\n");
                    painter.owner = None;
                } else if matches!(n.tag_name().name(), "defs" | "metadata" | "rect") {
                    continue;
                } else {
                    return Err("unexpected element outside page content".into());
                }
                painter.paint(n, paint::Position::default())?;
                painter.content.push_str("EMC\n");
            }
        } else if let Pages::Fixed(fixed) = pages {
            structure.placed(&mut painter, page, &mut nodes, &fixed[index])?;
        }
        structure
            .numbers
            .extend([Object::from(index as i64), Object::Array(nodes)]);
        let mut annotations = Vec::new();
        let paint::Painter {
            links,
            content,
            images,
            ..
        } = painter;
        for (notum_page::LinkRegion { target, bounds }, owner) in links {
            let Bounds {
                x,
                y,
                width,
                height,
            } = bounds;
            let number = (count + structure.annotations.len() / 2) as i64;
            let mut annotation = dictionary! {"Type"=>"Annot","Subtype"=>"Link","P"=>page,
            "Rect"=>vec![x.into(),(h-y-height).into(),(x+width).into(),(h-y).into()],
            "Border"=>vec![0.into(),0.into(),0.into()],"StructParent"=>number, "F"=>4};
            if notum_model::valid_https(&target) {
                annotation.set(
                    "A",
                    dictionary! {"S"=>"URI","URI"=>Object::string_literal(target)},
                );
            } else {
                let &(dest, left, top) = destinations
                    .get(&target)
                    .ok_or_else(|| format!("missing PDF target {target}"))?;
                annotation.set(
                    "Dest",
                    vec![
                        Object::from(dest),
                        "XYZ".into(),
                        left.into(),
                        top.into(),
                        Object::Null,
                    ],
                );
            }
            let ann = doc.add_object(annotation);
            let link = doc.add_object(
                dictionary! {"Type"=>"StructElem","S"=>"Link","P"=>owner,"Pg"=>page,
                "K"=>dictionary!{"Type"=>"OBJR","Obj"=>ann,"Pg"=>page}},
            );
            doc.get_object_mut(owner)?
                .as_dict_mut()?
                .get_mut(b"K")?
                .as_array_mut()?
                .push(link.into());
            structure.annotations.extend([number.into(), link.into()]);
            annotations.push(ann.into());
        }
        let content = doc.add_object(Stream::new(dictionary! {}, content.into_bytes()));
        doc.objects.insert(
            page,
            dictionary! {"Type"=>"Page","Parent"=>parent,
            "MediaBox"=>vec![0.into(),0.into(),w.into(),h.into()],
            "Resources"=>dictionary!{"Font"=>resources,"XObject"=>images},
            "Contents"=>content,"StructParents"=>index as i64,"Tabs"=>"S","Annots"=>annotations}
            .into(),
        );
    }
    let mut font_dict = Dictionary::new();
    for (index, font) in fonts.iter().enumerate() {
        font.embed(&mut doc, &mut font_dict, index)?;
    }
    doc.objects.insert(resources, font_dict.into());
    doc.objects.insert(
        parent,
        dictionary! {"Type"=>"Pages","Count"=>ids.len() as i64,
        "Kids"=>ids.into_iter().map(Object::from).collect::<Vec<_>>()}
        .into(),
    );
    let catalog=doc.add_object(dictionary!{"Type"=>"Catalog","Pages"=>parent,
        "Lang"=>Object::string_literal(language.as_deref().unwrap_or("en")),"MarkInfo"=>dictionary!{"Marked"=>true},"StructTreeRoot"=>structure.root});
    structure.finish(&mut doc);
    doc.trailer.set("Root", catalog);
    let entries = serialize::pack(&mut doc)?;
    compress_streams(&mut doc)?;
    serialize::finish(doc, entries)
}

/// Streams are independent once object IDs and fonts have been assigned.
/// On long papers deflating page content dominated export. Borrow streams in
/// place so parallel compression leaves object order and output bytes intact.
fn compress_streams(doc: &mut Document) -> Result<()> {
    use std::{sync::Mutex, thread};

    let mut streams: Vec<_> = doc
        .objects
        .values_mut()
        .filter_map(|object| match object {
            Object::Stream(s) if s.allows_compression && !s.dict.has(b"Filter") => Some(s),
            _ => None,
        })
        .collect();
    let bytes: usize = streams.iter().map(|s| s.content.len()).sum();
    let workers = thread::available_parallelism()
        .map_or(1, usize::from)
        .min(8)
        .min(streams.len())
        .min(bytes.div_ceil(128 * 1024));
    if workers <= 1 {
        for stream in streams {
            deflate(stream)?;
        }
        return Ok(());
    }
    // Start large streams first to avoid leaving one worker behind with a
    // large figure. The calling thread drains the queue if a spawn fails.
    streams.sort_unstable_by_key(|s| s.content.len());
    let queue = Mutex::new(streams);
    let work = || -> lopdf::Result<()> {
        loop {
            let Some(stream) = queue.lock().unwrap().pop() else {
                return Ok(());
            };
            deflate(stream)?;
        }
    };
    thread::scope(|scope| -> Result<()> {
        let handles: Vec<_> = (1..workers)
            .filter_map(|_| thread::Builder::new().spawn_scoped(scope, work).ok())
            .collect();
        work()?;
        for h in handles {
            h.join().map_err(|_| "PDF compression worker panicked")??;
        }
        Ok(())
    })
}

fn deflate(stream: &mut Stream) -> lopdf::Result<()> {
    use flate2::{Compression, write::ZlibEncoder};
    use std::io::Write;

    // Keep lopdf's minimum savings after accounting for /Filter/FlateDecode.
    const FILTER_COST: usize = 19;
    if stream.content.len() <= FILTER_COST {
        return Ok(());
    }
    // Page text benefits little from the much longer match search at level 9.
    // Spend one more level on images, including their grayscale soft masks.
    let level = match stream.dict.get(b"Subtype").and_then(Object::as_name) {
        Ok(b"Image") => 6,
        _ => 5,
    };
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::new(level));
    encoder.write_all(&stream.content)?;
    let compressed = encoder.finish()?;
    if compressed.len() + FILTER_COST < stream.content.len() {
        stream.dict.set("Filter", "FlateDecode");
        stream.set_content(compressed);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_compression_matches_serial_writer() {
        let mut doc = Document::with_version("1.7");
        for i in 0..12 {
            let dict = if i % 2 == 0 {
                dictionary! { "Subtype" => "Image" }
            } else {
                dictionary! {}
            };
            let stream = Stream::new(dict, vec![i; 64 * 1024]).with_compression(i != 0);
            doc.add_object(stream);
        }
        let mut serial = doc.clone();
        for object in serial.objects.values_mut() {
            let stream = object.as_stream_mut().unwrap();
            if stream.allows_compression {
                deflate(stream).unwrap();
            }
        }
        compress_streams(&mut doc).unwrap();
        assert_eq!(serial.objects, doc.objects);
        for (i, object) in doc.objects.values().enumerate() {
            let stream = object.as_stream().unwrap();
            assert_eq!(stream.dict.has(b"Filter"), i != 0);
            assert_eq!(
                stream.get_plain_content().unwrap(),
                vec![i as u8; 64 * 1024]
            );
        }
    }

    #[test]
    fn filtered_and_unprofitable_streams_stay_intact() {
        let mut doc = Document::with_version("1.7");
        doc.add_object(Stream::new(
            dictionary! {"Filter" => "ASCIIHexDecode"},
            vec![b'0'; 1024],
        ));
        doc.add_object(Stream::new(dictionary! {}, vec![0; 20]));
        doc.add_object(Stream::new(dictionary! {}, (0..=255).collect()));
        let original = doc.objects.clone();
        compress_streams(&mut doc).unwrap();
        assert_eq!(original, doc.objects);
    }
}
