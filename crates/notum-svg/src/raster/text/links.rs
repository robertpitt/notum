//! Navigation for fixed pages. Use the writer's positioned glyphs so links in
//! generated text, columns and tables work without a source-file lookup.
use super::{Outlines, Style};
use crate::raster::{Shape, prepare};
use resvg::{
    tiny_skia::{Rect, Transform},
    usvg::{Color, roxmltree::Node},
};

/// A clickable area in fractions of the rendered sheet. Pages are zero-based.
#[derive(Debug)]
pub struct InternalLink {
    pub page: usize,
    pub anchor: String,
    pub bounds: notum_page::Bounds,
}

fn sheet(root: Node<'_, '_>) -> Option<(f64, f64)> {
    let (w, h) = root
        .attribute("viewBox")?
        .strip_prefix("0 0 ")?
        .split_once(' ')?;
    let (w, h) = (w.parse::<f64>().ok()?, h.parse::<f64>().ok()?);
    (w > 0. && h > 0. && w.is_finite() && h.is_finite()).then_some((w, h))
}

fn placement(node: Node<'_, '_>) -> Option<Transform> {
    let mut style = Style {
        transform: Transform::identity(),
        color: Color::black(),
    };
    let ancestors: Vec<_> = node.ancestors().filter(|a| a.has_tag_name("g")).collect();
    for group in ancestors.into_iter().rev() {
        style = style.inherit(group)?;
    }
    Some(style.transform)
}

/// Locate the top-left of an authored or generated destination on a Notum SVG sheet.
pub fn anchor_position(svg: &str, anchor: &str) -> Option<(f32, f32)> {
    let xml = prepare::document(svg.as_bytes())?;
    let root = xml.root_element();
    let (w, h) = sheet(root)?;
    let block = root
        .children()
        .find(|n| n.has_attribute("data-block") && n.attribute("id") == Some(anchor))?;
    let t = placement(block)?;
    Some((t.tx / w as f32, t.ty / h as f32))
}

fn link(
    outlines: &Outlines<'_>,
    node: Node<'_, '_>,
    page: usize,
    w: f64,
    h: f64,
) -> Option<InternalLink> {
    let (file, anchor) = node.attribute("href")?.split_once('#')?;
    let page = if file.is_empty() {
        page
    } else {
        file.strip_prefix("notum-")?
            .strip_suffix(".svg")?
            .parse::<usize>()
            .ok()?
            .checked_sub(1)?
    };
    let mut glyphs = Vec::new();
    outlines.append(node, 0, placement(node)?, &mut glyphs)?;
    let mut area: Option<Rect> = None;
    for glyph in glyphs {
        let Shape::Glyph(path, _) = glyph.shape else {
            continue;
        };
        let rect = path.bounds().transform(glyph.transform)?;
        area = Some(match area {
            Some(bounds) => bounds.join(&rect)?,
            None => rect,
        });
    }
    // Include the baseline and a little space around small reference marks.
    let rect = area?.outset(1., 2.)?;
    Some(InternalLink {
        page,
        anchor: anchor.to_owned(),
        bounds: notum_page::Bounds {
            x: f64::from(rect.left()) / w,
            y: f64::from(rect.top()) / h,
            width: f64::from(rect.width()) / w,
            height: f64::from(rect.height()) / h,
        },
    })
}

/// Read document-local links from one compiler-produced page. Ignore external
/// URLs and imported artwork. No target is opened or loaded here.
pub fn internal_links(svg: &str, page: usize) -> Vec<InternalLink> {
    if !svg.contains("<a href=") {
        return Vec::new();
    }
    let Some(xml) = prepare::document(svg.as_bytes()) else {
        return Vec::new();
    };
    let root = xml.root_element();
    let Some((w, h)) = sheet(root) else {
        return Vec::new();
    };
    let Some(outlines) = root
        .children()
        .find(|n| n.has_tag_name("defs"))
        .and_then(Outlines::read)
    else {
        return Vec::new();
    };
    let mut links = Vec::new();
    for row in root.children().filter(|n| n.has_attribute("data-block")) {
        let start = links.len();
        let mut leaders = false;
        for node in row.descendants().filter(Node::is_element) {
            leaders |= node.attribute("data-role") == Some("leaders");
            if node.has_tag_name("a")
                && !node
                    .ancestors()
                    .any(|n| n.attribute("data-role") == Some("vector"))
                && let Some(hit) = link(&outlines, node, page, w, h)
            {
                links.push(hit);
            }
        }
        // On a contents line the section number and page number flank the
        // title and dotted leaders. Treat the whole entry as a single link.
        if leaders
            && let [first, last] = &mut links[start..]
            && first.page == last.page
            && first.anchor == last.anchor
        {
            first.bounds = first.bounds.union(last.bounds);
            links.pop();
        }
    }
    links
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Document, language};
    use std::path::Path;

    #[test]
    fn readme_links_use_resolved_heading_ids_on_the_same_sheet() {
        let source = "# Readme\n\nGo to [Setup](#setup), [second](#setup-1) or [online](https://example.org/#setup).\n\n## Setup\n\nFirst.\n\n## Setup\n\nSecond.";
        let doc = Document::from_parsed(language::parse_markdown(source).unwrap(), Path::new("."))
            .unwrap();
        let svg = &doc.pages[0];
        let links = internal_links(svg, 0);
        assert_eq!(links.len(), 2);
        assert_eq!(links[0].page, 0);
        assert_eq!(links[0].anchor, "setup");
        assert_eq!(links[1].anchor, "setup-1");
        assert!(links[0].bounds.x + links[0].bounds.width < links[1].bounds.x);
        let first = anchor_position(svg, &links[0].anchor).unwrap();
        let second = anchor_position(svg, &links[1].anchor).unwrap();
        assert!(first.1 < second.1);
    }

    #[test]
    fn contents_titles_and_page_numbers_share_a_destination() {
        let source =
            "@outline(sections, pages: on)\n@pagebreak\n@section(id: paper) { Page sizes }\nText.";
        let doc = Document::from_source(source, Path::new(".")).unwrap();
        let links = internal_links(&doc.pages[0], 0);
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].page, 1);
        assert_eq!(links[0].anchor, "paper");
        assert!(links[0].bounds.width > 0.5);
        assert!(anchor_position(&doc.pages[0], "paper").is_none());
        assert!(anchor_position(&doc.pages[1], "paper").is_some());
    }
}
