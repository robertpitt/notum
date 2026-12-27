//! Check the PDF resources independently of the glyph-code allocator.
use lopdf::{Document, Object};
use notum_pdf::export;
use std::{collections::BTreeSet, fmt::Write, path::Path};
use ttf_parser::{Face, GlyphId};

fn bytes(pdf: &Document, object: &Object) -> Vec<u8> {
    pdf.get_object(object.as_reference().unwrap())
        .unwrap()
        .as_stream()
        .unwrap()
        .get_plain_content()
        .unwrap()
}

fn page(name: &str, text: &str, index: usize, font: &Face<'_>) -> String {
    let mut svg =
        format!(r#"<svg width="100pt" height="100pt"><g data-kind="p" data-block="{name}">"#);
    for c in text.chars() {
        let id = font.glyph_index(c).unwrap().0;
        write!(svg, r##"<g transform="scale(0.01 -0.01)" data-cluster="{c}"><use href="#f{index}-{id}"/></g>"##).unwrap();
    }
    svg.push_str("</g></svg>");
    svg
}

#[test]
fn cff_banks_share_outlines_and_keep_distinct_unicode_sequences() {
    let face = Face::parse(notum_fonts::regular_face(), 0).unwrap();
    let mut seen = BTreeSet::from([face.glyph_index('é').unwrap()]);
    let text = std::iter::once('é')
        .chain(('¡'..='ỿ').filter(|&c| face.glyph_index(c).is_some_and(|g| seen.insert(g))))
        .take(230)
        .collect::<String>();
    assert_eq!(text.chars().count(), 230);
    let pages = [
        page("first", &text, 0, &face),
        page("second", "é", 0, &face).replace('é', "e&#x301;"),
    ];
    let output = export(&pages, Path::new("")).unwrap();
    let pdf = Document::load_mem(&output).unwrap();
    let fonts = pdf.get_page_fonts(pdf.get_pages()[&1]).unwrap();
    assert_eq!(fonts.len(), 2);
    let mut children = BTreeSet::new();
    for bank in 0..2 {
        let font = fonts[format!("F0_{bank}").as_bytes()];
        let child = font.get(b"DescendantFonts").unwrap().as_array().unwrap()[0]
            .as_reference()
            .unwrap();
        children.insert(child);
        assert_eq!(
            font.get(b"Encoding").unwrap().as_name().unwrap(),
            b"Identity-H"
        );
        let unicode = String::from_utf8(bytes(&pdf, font.get(b"ToUnicode").unwrap())).unwrap();
        if bank == 1 {
            // e + acute in bank 1 selects the same CID as é in bank 0.
            assert!(unicode.contains("<0001> <00650301>"));
            continue;
        }
        let cid = pdf.get_dictionary(child).unwrap();
        assert_eq!(
            cid.get(b"Subtype").unwrap().as_name().unwrap(),
            b"CIDFontType0"
        );
        let descriptor = cid.get(b"FontDescriptor").unwrap().as_reference().unwrap();
        let file = pdf
            .get_dictionary(descriptor)
            .unwrap()
            .get(b"FontFile3")
            .unwrap();
        let program = bytes(&pdf, file);
        let subset = ttf_parser::cff::Table::parse(&program).unwrap();
        assert_eq!(subset.number_of_glyphs(), 231); // Includes .notdef.
        for (i, c) in text.chars().enumerate() {
            let id = (i + 1) as u16;
            assert!(unicode.contains(&format!("<{id:04X}> <{:04X}>", c as u32)));
            assert_eq!(subset.glyph_cid(GlyphId(id)), Some(id));
            let mut original = notum_fonts::Outline::default();
            let mut retained = notum_fonts::Outline::default();
            face.outline_glyph(face.glyph_index(c).unwrap(), &mut original);
            subset.outline(GlyphId(id), &mut retained).unwrap();
            assert!(original.0 == retained.0, "{c} changed outline");
        }
    }
    assert_eq!(children.len(), 1);
}

#[test]
fn fallback_subsets_share_one_program_across_pages_and_encoding_banks() {
    let fonts = notum_fonts::load(Path::new("")).unwrap();
    // The fixed-width code face follows the two bundled fallbacks.
    let han_index = fonts.len() - 2;
    let arabic_index = han_index - 1;
    let han = Face::parse(&fonts[han_index], 0).unwrap();
    let arabic = Face::parse(&fonts[arabic_index], 0).unwrap();
    // 230 distinct Han characters cross the 223-code boundary. Reuse one of
    // the first-page glyphs on the second page and check both banks.
    let text = ('一'..='龥')
        .filter(|&c| han.glyph_index(c).is_some())
        .take(230)
        .collect::<String>();
    assert_eq!(text.chars().count(), 230);
    let split = text.char_indices().nth(200).unwrap().0;
    let pages = [
        page("first", &text[..split], han_index, &han),
        page("second", &format!("{}一", &text[split..]), han_index, &han),
        page("third", "أجل", arabic_index, &arabic),
    ];
    let output = export(&pages, Path::new("")).unwrap();
    assert_eq!(output, export(&pages, Path::new("")).unwrap());
    let pdf = Document::load_mem(&output).unwrap();
    let resources = pdf.get_page_fonts(pdf.get_pages()[&1]).unwrap();
    assert_eq!(resources.len(), 3);
    let mut tags = BTreeSet::new();
    let mut files = BTreeSet::new();
    for (index, face, chars) in [
        (han_index, &han, text.as_str()),
        (arabic_index, &arabic, "أجل"),
    ] {
        for (bank, chunk) in chars.chars().collect::<Vec<_>>().chunks(223).enumerate() {
            let resource = &resources[format!("F{index}_{bank}").as_bytes()];
            let name = resource.get(b"BaseFont").unwrap().as_name().unwrap();
            assert_eq!(name[6], b'+');
            assert!(name[..6].iter().all(u8::is_ascii_uppercase));
            tags.insert(&name[..6]);
            let child = resource
                .get(b"DescendantFonts")
                .unwrap()
                .as_array()
                .unwrap()[0]
                .as_reference()
                .unwrap();
            let cid = pdf.get_dictionary(child).unwrap();
            let descriptor = cid.get(b"FontDescriptor").unwrap().as_reference().unwrap();
            let file = pdf
                .get_dictionary(descriptor)
                .unwrap()
                .get(b"FontFile2")
                .unwrap();
            files.insert(file.as_reference().unwrap());
            let program = bytes(&pdf, file);
            assert!(program.len() < fonts[index].len() / 2);
            let subset = Face::parse(&program, 0).unwrap();
            let map = bytes(&pdf, cid.get(b"CIDToGIDMap").unwrap());
            let cmap = String::from_utf8(bytes(&pdf, resource.get(b"ToUnicode").unwrap())).unwrap();
            for (i, &c) in chunk.iter().enumerate() {
                let code = 33 + i;
                let before = face.glyph_index(c).unwrap();
                let after = GlyphId(u16::from_be_bytes(
                    map[2 * code..2 * code + 2].try_into().unwrap(),
                ));
                assert_eq!(
                    face.glyph_hor_advance(before),
                    subset.glyph_hor_advance(after)
                );
                let mut original = notum_fonts::Outline::default();
                let mut retained = notum_fonts::Outline::default();
                face.outline_glyph(before, &mut original).unwrap();
                subset.outline_glyph(after, &mut retained).unwrap();
                assert!(original.0 == retained.0, "{c} changed outline");
                assert!(cmap.contains(&format!("<{code:04X}> <{:04X}>", c as u32)));
            }
        }
    }
    assert_eq!(tags.len(), 2);
    assert_eq!(files.len(), 2);
}

#[test]
fn one_arabic_outline_keeps_two_distinct_unicode_sequences() {
    let fonts = notum_fonts::load(Path::new("")).unwrap();
    let index = fonts.len() - 3;
    let face = Face::parse(&fonts[index], 0).unwrap();
    let glyph = face.glyph_index('أ').unwrap().0;
    // An alef with hamza can be authored as one scalar or a base and mark.
    // Both occurrences use the same precomposed outline.
    let svg = format!(
        r##"<svg width="100pt" height="100pt"><g data-kind="p" data-block="arabic">
       <g transform="scale(0.01 -0.01)" data-cluster="أ"><use href="#f{index}-{glyph}"/></g>
       <g transform="scale(0.01 -0.01)" data-cluster="&#x627;&#x654;"><use href="#f{index}-{glyph}"/></g>
       </g></svg>"##
    );
    let output = export(&[svg], Path::new("")).unwrap();
    let pdf = Document::load_mem(&output).unwrap();
    let resources = pdf.get_page_fonts(pdf.get_pages()[&1]).unwrap();
    let font = resources.values().next().unwrap();
    let child = font.get(b"DescendantFonts").unwrap().as_array().unwrap()[0]
        .as_reference()
        .unwrap();
    let cid = pdf.get_dictionary(child).unwrap();
    let map = bytes(&pdf, cid.get(b"CIDToGIDMap").unwrap());
    let unicode = String::from_utf8(bytes(&pdf, font.get(b"ToUnicode").unwrap())).unwrap();
    assert!(unicode.contains("<0021> <0623>"));
    assert!(unicode.contains("<0022> <06270654>"));
    assert_eq!(&map[66..68], &map[68..70]);
    assert_ne!(&map[66..68], &[0, 0]);
}
