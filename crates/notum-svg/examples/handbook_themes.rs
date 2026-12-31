//! Refresh the inline specimens with cargo run -p notum-svg --example handbook_themes.
//! Keep the editable listings and their output together in the offline handbook.
use notum_svg::{Document, Result};
use resvg::{
    tiny_skia::{PathSegment, Point},
    usvg::{Group, Node, Options, Paint, Tree, roxmltree},
};
use std::{fmt::Write, fs, path::Path};

// Imported SVG allows plain paths, not glyph references or transforms.
// Flatten the compiler's glyphs and table fills in paint order.
fn collect<'a>(group: &'a Group, paths: &mut Vec<&'a resvg::usvg::Path>) -> Result<()> {
    for child in group.children() {
        match child {
            Node::Group(g) => collect(g, paths)?,
            Node::Path(p) if p.stroke().is_none() => paths.push(p),
            _ => return Err("expected only filled paths in a theme specimen".into()),
        }
    }
    Ok(())
}

fn specimen(source: &str) -> Result<String> {
    let paper = notum_svg::language::parse_spanned(source)?.paper;
    // Use the bundled faces, even when the author has a local font directory.
    let pages = notum_layout::typeset(paper, Path::new("."), Path::new(""))?;
    let [page] = pages.as_slice() else {
        return Err("expected a one-page specimen".into());
    };
    // Keep the glyph definitions and the body, omitting the sheet and folio.
    let xml = roxmltree::Document::parse(page)?;
    let mut svg = String::from(r#"<svg xmlns="http://www.w3.org/2000/svg">"#);
    for node in xml.root_element().children() {
        if node.has_tag_name("defs") || node.has_attribute("data-block") {
            svg.push_str(&page[node.range()]);
        }
    }
    svg.push_str("</svg>");
    let tree = Tree::from_str(
        &svg,
        &Options {
            dpi: 72.,
            ..Options::default()
        },
    )?;
    let mut paths = Vec::new();
    collect(tree.root(), &mut paths)?;

    // Crop to ink, leaving one point around the lettering. Store integer
    // coordinates at 1/32 pt so small counters survive at print resolution.
    if paths.is_empty() {
        return Err("empty proof".into());
    }
    let bounds = tree.root().abs_bounding_box();
    let width = ((bounds.width() + 2.) * 32.).ceil();
    let height = ((bounds.height() + 2.) * 32.).ceil();
    let mut out =
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}">"#);
    for path in paths {
        let Some(Paint::Color(c)) = path.fill().map(|f| f.paint()) else {
            return Err("expected a solid fill".into());
        };
        write!(
            out,
            r##"<path fill="#{:02x}{:02x}{:02x}" d=""##,
            c.red, c.green, c.blue
        )?;
        let point = |mut p: Point| {
            path.abs_transform().map_point(&mut p);
            let x = ((p.x - bounds.left() + 1.) * 32.).round() as i32;
            let y = ((p.y - bounds.top() + 1.) * 32.).round() as i32;
            format!("{x} {y}")
        };
        for segment in path.data().segments() {
            match segment {
                PathSegment::MoveTo(p) => write!(out, "M{}", point(p))?,
                PathSegment::LineTo(p) => write!(out, "L{}", point(p))?,
                PathSegment::QuadTo(a, b) => write!(out, "Q{} {}", point(a), point(b))?,
                PathSegment::CubicTo(a, b, c) => {
                    write!(out, "C{} {} {}", point(a), point(b), point(c))?
                }
                PathSegment::Close => out.push('Z'),
            }
        }
        out.push_str("\"/>");
    }
    out.push_str("</svg>");
    Ok(format!(
        "data:image/svg+xml;base64,{}",
        notum_base64::encode(out.as_bytes())
    ))
}

fn refresh(handbook: &mut String) -> Result<()> {
    let (_, body) = handbook
        .split_once("@subsection(id: themes,")
        .ok_or("missing theme lesson")?;
    let (lesson, _) = body
        .split_once("@lessonFoot()")
        .ok_or("missing lesson footer")?;
    let lesson = lesson.replace("\r\n", "\n");
    let mut listings = lesson.split("~~~notum\n").skip(1);
    for name in ["article", "report", "book", "letter", "slides"] {
        let (source, _) = listings
            .next()
            .and_then(|s| s.split_once("\n~~~"))
            .ok_or("missing or unclosed listing")?;
        if !source.starts_with(&format!("@theme({name})\n")) {
            return Err(format!("expected the {name} listing").into());
        }
        let uri = specimen(source)?;
        let marker = format!("@let {name}Proof = \"");
        let at = handbook.find(&marker).ok_or("missing proof")? + marker.len();
        let end = handbook[at..].find('"').ok_or("unclosed proof")? + at;
        handbook.replace_range(at..end, &uri);
    }
    Ok(())
}

fn main() -> Result<()> {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/documentation.notum");
    let mut handbook = fs::read_to_string(&file)?;
    refresh(&mut handbook)?;
    Document::from_source(&handbook, Path::new("."))?;
    fs::write(file, handbook)?;
    Ok(())
}

#[test]
fn proofs_match_their_listings() -> Result<()> {
    let source = include_str!("../../../docs/documentation.notum");
    let mut updated = source.to_owned();
    refresh(&mut updated)?;
    assert!(
        updated == source,
        "refresh with cargo run -p notum-svg --example handbook_themes"
    );
    Ok(())
}
