use lopdf::Document;
use notum_pdf::export;
use std::path::Path;

const FONTS: &str = "";

#[test]
fn only_single_page_figures_name_their_page() -> Result<(), Box<dyn std::error::Error>> {
    let page = |ids: &[&str]| {
        let mut svg = String::from(r#"<svg width="90pt" height="110pt">"#);
        for id in ids {
            svg.push_str(&format!(
                r##"<g data-kind="figure" data-block="{id}" aria-label="Sketch">
                <g transform="scale(0.01 -0.01)"><use href="#f0-27"/></g></g>"##
            ));
        }
        svg + "</svg>"
    };
    let pages = [
        page(&["split"]),
        page(&["split", "local", "local"]),
        page(&["split"]),
    ];
    let pdf = Document::load_mem(&export(&pages, Path::new(FONTS))?)?;
    let page_ids = pdf.get_pages();
    let mut figures = 0;
    for object in pdf.objects.values() {
        let Ok(element) = object.as_dict() else {
            continue;
        };
        if element.get(b"S").and_then(|s| s.as_name()).ok() != Some(b"Figure") {
            continue;
        }
        let fragments = element.get(b"K")?.as_array()?;
        let pages = fragments
            .iter()
            .map(|item| item.as_dict()?.get(b"Pg")?.as_reference())
            .collect::<lopdf::Result<Vec<_>>>()?;
        if pages.len() == 2 {
            assert_eq!(pages, [page_ids[&2]; 2]);
            assert_eq!(element.get(b"Pg")?.as_reference()?, page_ids[&2]);
        } else {
            assert_eq!(pages, [page_ids[&1], page_ids[&2], page_ids[&3]]);
            assert!(!element.has(b"Pg"));
        }
        figures += 1;
    }
    assert_eq!(figures, 2);
    Ok(())
}

#[test]
fn cached_display_preserves_fraction_and_radical_in_formula_description() {
    let page = r##"<svg width="200pt" height="100pt">
      <g data-kind="equation" data-block="eq" aria-label="(1)">
        <metadata><math><mfrac><mrow><mi>x</mi><mo>+</mo><mn>1</mn></mrow><msqrt><msup><mi>a</mi><mn>2</mn></msup></msqrt></mfrac></math></metadata>
        <g transform="scale(0.01 -0.01)"><use href="#f0-27"/></g>
      </g></svg>"##;
    let bytes = notum_pdf::export_svg_with(
        &[page],
        Path::new(FONTS),
        notum_pdf::Profile::Ua1 { title: "Formula" },
    )
    .unwrap();
    let pdf = Document::load_mem(&bytes).unwrap();
    let labels = pdf
        .objects
        .values()
        .filter_map(|o| o.as_dict().ok())
        .filter(|d| d.get(b"S").and_then(|s| s.as_name()).ok() == Some(b"Formula"))
        .map(|d| d.get(b"Alt").unwrap().as_str().unwrap())
        .collect::<Vec<_>>();
    let expected = "\u{feff}(x+1)/(sqrt((a)^(2))) (1)"
        .encode_utf16()
        .flat_map(u16::to_be_bytes)
        .collect::<Vec<_>>();
    assert_eq!(labels, [expected.as_slice()]);
}

#[test]
fn linked_pages_embed_font_text_and_structure() {
    let svg = |id: &str, target: &str| {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="100pt" height="200pt">
      <g data-kind="p" id="{id}" data-block="{id}" aria-label="A" transform="translate(10 20)">
        <a href="{target}"><g transform="scale(0.012 -0.012)"><use href="#f0-27" x="0" y="0"/></g></a>
      </g></svg>"##
        )
    };
    let bytes = export(
        &[svg("a", "notum-2.svg#b"), svg("b", "notum-1.svg#a")],
        Path::new(FONTS),
    )
    .unwrap();
    let pdf = Document::load_mem(&bytes).unwrap();
    let pages = pdf.get_pages();
    assert_eq!(pages.len(), 2);
    assert!(pdf.catalog().unwrap().has(b"StructTreeRoot"));
    for (page, id) in &pages {
        let annotations = pdf.get_page_annotations(*id).unwrap();
        assert_eq!(annotations.len(), 1);
        let target = annotations[0].get(b"Dest").unwrap().as_array().unwrap();
        assert_eq!(target[0].as_reference().unwrap(), pages[&(3 - page)]);
        let fonts = pdf.get_page_fonts(*id).unwrap();
        assert_eq!(fonts.len(), 1);
        let font = fonts.values().next().unwrap();
        assert!(font.has(b"ToUnicode"));
        let child = font.get(b"DescendantFonts").unwrap().as_array().unwrap()[0]
            .as_reference()
            .unwrap();
        assert!(pdf.get_dictionary(child).unwrap().has(b"FontDescriptor"));
    }
}

#[test]
fn malformed_or_missing_destinations_fail_before_publication() {
    assert!(export(&[], Path::new(FONTS)).is_err());
    assert!(export(&["<svg/>".into()], Path::new(FONTS)).is_err());
    let broken = r##"<svg width="20pt" height="20pt"><g data-kind="p" data-block="p"><a href="#lost"><use href="#f0-27"/></a></g></svg>"##;
    assert!(export(&[broken.into()], Path::new(FONTS)).is_err());
}

#[test]
fn inline_formula_and_discretionary_break_have_local_replacement_text() {
    let svg = r##"<svg width="90pt" height="110pt">
        <g data-kind="p" data-block="p" aria-label="ti leg">
        <g data-continues="word">
        <g data-role="inline-math"><metadata><math><msub><mi>t</mi><mi>i</mi></msub></math></metadata></g>
        <g transform="scale(0.01 -0.01)"><use href="#f0-27"/></g>
        </g></g></svg>"##;
    let bytes = export(&[svg.into()], Path::new(FONTS)).unwrap();
    let doc = Document::load_mem(&bytes).unwrap();
    let content = String::from_utf8(doc.get_page_content(doc.get_pages()[&1]).unwrap()).unwrap();
    assert!(content.contains("/ActualText <FEFF00740069>"));
    assert!(content.contains("/ActualText <FEFF006C00650067>"));
}

#[test]
fn repeated_images_share_rgb_and_mask_without_merging_different_opacities()
-> Result<(), Box<dyn std::error::Error>> {
    let image = |alpha| {
        let mut pix = tiny_skia::Pixmap::new(1, 1).unwrap();
        pix.fill(tiny_skia::Color::from_rgba8(255, 0, 0, alpha));
        notum_base64::encode(&pix.encode_png().unwrap())
    };
    let (a, b) = (image(128), image(64));
    let page = |src: &str| format!(r#"<svg width="100pt" height="100pt"><g>{src}</g></svg>"#);
    let place = |data: &str, x, size| {
        format!(
            r#"<image x="{x}" width="{size}" height="{size}" href="data:image/png;base64,{data}"/>"#
        )
    };
    let pages = [
        page(&place(&a, 0, 8)),
        page(&[place(&b, 0, 10), place(&a, 15, 20), place(&a, 40, 30)].concat()),
    ];
    let doc = Document::load_mem(&export(&pages, Path::new(FONTS))?)?;
    // Resolve the actual draw instructions through each page's own resources.
    let mut ids = Vec::new();
    for id in doc.get_pages().into_values() {
        let resources = doc.get_dict_in_dict(doc.get_dictionary(id)?, b"Resources")?;
        let images = doc.get_dict_in_dict(resources, b"XObject")?;
        for op in doc.get_and_decode_page_content(id)?.operations {
            if op.operator == "Do" {
                ids.push(images.get(op.operands[0].as_name()?)?.as_reference()?);
            }
        }
    }
    assert_eq!(ids.len(), 4);
    assert_eq!(ids[2..], [ids[0], ids[0]]);
    assert_ne!(ids[0], ids[1]);
    for (&id, alpha) in ids.iter().zip([128, 64, 128, 128]) {
        let rgb = doc.get_object(id)?.as_stream()?;
        assert_eq!(rgb.get_plain_content()?, [255, 0, 0]);
        let mask = rgb.dict.get(b"SMask")?.as_reference()?;
        assert_eq!(
            doc.get_object(mask)?.as_stream()?.get_plain_content()?,
            [alpha]
        );
    }
    Ok(())
}

#[test]
fn grouped_text_keeps_kerning_spaces_baselines_and_replacement_boundaries()
-> Result<(), Box<dyn std::error::Error>> {
    let face = ttf_parser::Face::parse(notum_fonts::regular_face(), 0)?;
    let glyph = face.glyph_index('A').unwrap();
    let id = glyph.0;
    let w = face.glyph_hor_advance(glyph).unwrap();
    assert_eq!(face.units_per_em(), 1000);
    let kerned = 2 * w - 28;
    let word = kerned + w + 350;
    let svg = format!(
        r##"<svg width="200pt" height="100pt">
        <g data-kind="p" data-block="p">
        <g transform="scale(0.01 -0.01)">
            <use href="#f0-{id}"/><use href="#f0-{id}" x="{w}"/>
            <use href="#f0-{id}" x="{kerned}"/>
        </g>
        <g transform="scale(0.01 -0.01)">
            <use href="#f0-{id}" x="{word}"/><use href="#f0-{id}" y="100"/>
        </g>
        <g data-logical="A" transform="scale(0.01 -0.01)">
            <use href="#f0-{id}" x="{w}" y="100"/>
        </g>
        </g></svg>"##
    );
    let pdf = Document::load_mem(&export(&[svg], Path::new(FONTS))?)?;
    let page = pdf.get_and_decode_page_content(pdf.get_pages()[&1])?;
    let arrays = page
        .operations
        .iter()
        .filter(|op| op.operator == "TJ")
        .map(|op| op.operands[0].as_array())
        .collect::<lopdf::Result<Vec<_>>>()?;
    assert_eq!(arrays.len(), 3);
    let line = arrays[0];
    assert_eq!(line.len(), 5);
    assert_eq!(line[0].as_str()?, &[0, 1, 0, 1]);
    assert_eq!(line[1].as_i64()?, 28);
    assert_eq!(line[2].as_str()?, &[0, 1]);
    assert_eq!(line[3].as_i64()?, -350);
    assert_eq!(line[4].as_str()?, &[0, 1]);
    Ok(())
}
