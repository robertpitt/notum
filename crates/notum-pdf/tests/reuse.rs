use lopdf::{Document, ObjectId, content::Content};
use notum_pdf::{Profile, export_svg_with};
use std::{fmt::Write, path::Path};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn page(n: u8, colour: &str, replacement: bool) -> String {
    let font = ttf_parser::Face::parse(notum_fonts::regular_face(), 0).unwrap();
    let mut svg = String::from(r#"<svg width="500pt" height="250pt">"#);
    for line in 0..3 {
        let y = 20 + n * 4 + line * 15;
        let logical = if replacement {
            r#" data-logical="test""#
        } else {
            ""
        };
        write!(
            svg,
            r#"<g data-block="p{n}" data-kind="p" transform="translate(12 {y})" fill="{colour}">
            <g transform="scale(0.01 -0.01)"{logical}>"#
        )
        .unwrap();
        let mut x = 0;
        if line == 0 {
            let first = font.glyph_index(char::from(b'0' + n)).unwrap().0;
            write!(svg, r##"<use href="#f0-{first}"/>"##).unwrap();
            x += 1000;
        }
        for c in "Copies of a printed publication carry the same type and colour".chars() {
            let glyph = font.glyph_index(c).unwrap();
            write!(svg, r##"<use href="#f0-{}" x="{x}"/>"##, glyph.0).unwrap();
            x += u32::from(font.glyph_hor_advance(glyph).unwrap());
        }
        svg.push_str("</g></g>");
    }
    svg + "</svg>"
}

fn form(doc: &Document, page: ObjectId) -> Result<Option<ObjectId>> {
    let resources = doc.get_dict_in_dict(doc.get_dictionary(page)?, b"Resources")?;
    let objects = doc.get_dict_in_dict(resources, b"XObject")?;
    for op in doc.get_and_decode_page_content(page)?.operations {
        if op.operator == "Do" {
            return Ok(Some(
                objects.get(op.operands[0].as_name()?)?.as_reference()?,
            ));
        }
    }
    Ok(None)
}

#[test]
fn repeated_paragraphs_keep_unique_prefixes_coordinates_and_markers() -> Result<()> {
    let mut pages: Vec<_> = (1..=3).map(|n| page(n, "#123456", false)).collect();
    pages.push(page(4, "#123457", false));
    let refs = pages.iter().map(String::as_str).collect::<Vec<_>>();
    let export = || export_svg_with(&refs, Path::new(""), Profile::Standard);
    let bytes = export()?;
    assert_eq!(bytes, export()?);
    let doc = Document::load_mem(&bytes)?;
    let ids = doc.get_pages();
    let shared = form(&doc, ids[&1])?.unwrap();
    assert_eq!(form(&doc, ids[&4])?, None);
    let mut seen = std::collections::HashSet::new();
    for n in 1..=3 {
        let page = ids[&n];
        assert_eq!(form(&doc, page)?, Some(shared));
        let ops = doc.get_and_decode_page_content(page)?.operations;
        let ops = ops
            .iter()
            .map(|op| (op.operator.as_str(), &op.operands))
            .collect::<Vec<_>>();
        assert_eq!(ops.first().unwrap().0, "BDC");
        assert_eq!(ops.last().unwrap().0, "EMC");
        assert_eq!(ops.iter().filter(|o| o.0 == "BDC").count(), 1);
        let offset = ops.iter().find(|o| o.0 == "cm").unwrap().1;
        assert_eq!(offset[5].as_i64()?, 230 - 4 * i64::from(n));
        let prefix = ops.iter().find(|o| o.0 == "TJ").unwrap().1;
        assert!(seen.insert(prefix[0].as_array()?[0].as_str()?.to_vec()));
    }
    let stream = doc.get_object(shared)?.as_stream()?;
    assert_eq!(stream.dict.get(b"Subtype")?.as_name()?, b"Form");
    let ops = Content::decode(&stream.get_plain_content()?)?.operations;
    assert!(!ops.iter().any(|o| o.operator == "BDC"));
    let positions = ops
        .iter()
        .filter(|o| o.operator == "Td")
        .map(|o| {
            (
                o.operands[0].as_i64().unwrap(),
                o.operands[1].as_i64().unwrap(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(positions, [(22, 0), (12, -15), (12, -30)]);
    Ok(())
}

#[test]
fn replacement_strings_and_specialist_publications_stay_on_the_page() -> Result<()> {
    for (replacement, profile) in [
        (true, Profile::Standard),
        (false, Profile::Ua1 { title: "Book" }),
    ] {
        let pages: Vec<_> = (1..=4).map(|n| page(n, "#123456", replacement)).collect();
        let refs = pages.iter().map(String::as_str).collect::<Vec<_>>();
        let doc = Document::load_mem(&export_svg_with(&refs, Path::new(""), profile)?)?;
        for page in doc.get_pages().into_values() {
            assert_eq!(form(&doc, page)?, None);
            let body = String::from_utf8(doc.get_page_content(page)?)?;
            assert_eq!(body.contains("/ActualText"), replacement);
        }
    }
    Ok(())
}

#[test]
fn recurring_equation_keeps_its_number_and_description_on_each_page() -> Result<()> {
    let ink = (0..20)
        .map(|n| format!(r##"<use href="#math-g27" x="{}"/>"##, n * 1000))
        .collect::<String>();
    let pages = (1..=3)
        .map(|n| {
            format!(
                r##"<svg width="320pt" height="250pt">
        <g data-block="eq{n}" data-kind="equation" aria-label="({n})" transform="translate(10 50)">
            <g transform="scale(0.01 -0.01)">{ink}</g>
            <g transform="scale(0.01 -0.01)"><use href="#f0-{}" x="24000"/></g>
        </g></svg>"##,
                26 + n
            )
        })
        .collect::<Vec<_>>();
    let refs = pages.iter().map(String::as_str).collect::<Vec<_>>();
    let doc = Document::load_mem(&export_svg_with(&refs, Path::new(""), Profile::Standard)?)?;
    let ids = doc.get_pages();
    let shared = form(&doc, ids[&1])?.unwrap();
    let mut labels = std::collections::HashSet::new();
    for id in ids.into_values() {
        assert_eq!(form(&doc, id)?, Some(shared));
        let ops = doc.get_and_decode_page_content(id)?.operations;
        let number = ops.iter().find(|op| op.operator == "TJ").unwrap();
        assert!(labels.insert(number.operands[0].as_array()?[0].as_str()?.to_vec()));
    }
    let descriptions = doc
        .objects
        .values()
        .filter_map(|obj| obj.as_dict().ok())
        .filter_map(|dict| dict.get(b"Alt").ok()?.as_str().ok())
        .collect::<std::collections::HashSet<_>>();
    assert_eq!(descriptions.len(), 3);
    Ok(())
}
