use lopdf::Document;
use notum_pdf::export;
use std::path::Path;

const FONTS: &str = "";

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
