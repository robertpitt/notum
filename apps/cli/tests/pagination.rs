//! Compare the CLI's typed drawing and editor's cached SVG on a changing page grid.
use notum_svg::{Document, font_dir, language::parse_spanned};
use std::path::Path;

#[test]
fn running_text_and_authored_colour_match_across_pdf_adapters() {
    let src = r##"@page(A4, header: "Report & data {page}", footer: "Notum {page} / {pages}")
@columns(3, gap: 5mm) {
    @paragraph(color: "#BE2141", space_after: 9pt, keep_next: on) { Observations }
    Sample 1.
    @columnbreak
    @paragraph(color: "#125147", face: bold) { Sample 2. }
    @columnbreak
    Sample 3.
    @pagebreak(columns: 1, header: off, footer: "Appendix {page}")
    Appendix.
}"##;
    let parsed = parse_spanned(src).unwrap();
    let root = Path::new(".");
    let html = notum_html::export(&parsed, root).unwrap();
    assert!(html.contains("color:#be2141;margin-bottom:9pt;break-after:avoid;"));
    let (doc, report) = Document::for_output(parsed, root, true).unwrap();
    assert_eq!(doc.pages.len(), 2);
    assert!(doc.pages[0].contains("fill=\"#be2141\""));
    assert!(doc.pages[0].contains("data-col=\"3\""));
    assert!(doc.pages[1].contains("Appendix 2"));
    let pdf = notum_pdf::export_placed(&report.pages, &font_dir()).unwrap();
    let svg_pdf = notum_pdf::export(&doc.pages, &font_dir()).unwrap();
    assert!(pdf == svg_pdf, "typed and SVG-based PDF bytes diverged");
}

#[test]
fn nested_items_keep_logical_order_and_hanging_indents_across_exports() {
    let src = r#"@columns(3) {
    @list(ordered) {
        Collect.
            Heat.
                Wait.
            Rest.
        Serve.
            Allow a long description here to flow onto a second line in the narrow column.
    }
    @list {
        Cold.
            Apple.
            Pear.
        Hot.
    }
}"#;
    let parsed = parse_spanned(src).unwrap();
    let root = Path::new(".");
    let html = notum_html::export(&parsed, root).unwrap();
    let article =
        roxmltree::Document::parse(html.strip_prefix("<!DOCTYPE html>").unwrap()).unwrap();
    let items: Vec<_> = article
        .descendants()
        .filter(|n| n.has_tag_name("li"))
        .collect();
    assert_eq!(items.len(), 10);
    assert_eq!(
        items[2]
            .ancestors()
            .filter(|a| a.has_tag_name("ol"))
            .count(),
        3
    );
    assert_eq!(items[3].parent().unwrap().parent(), Some(items[0]));
    assert_eq!(items[4].parent(), items[0].parent());
    assert_eq!(items[7].parent().unwrap().parent(), Some(items[6]));
    assert_eq!(
        items[9]
            .ancestors()
            .filter(|a| a.has_tag_name("ul"))
            .count(),
        1
    );
    let (doc, report) = Document::for_output(parsed, root, true).unwrap();
    assert_eq!(doc.pages.len(), 1);
    let page = roxmltree::Document::parse(&doc.pages[0]).unwrap();
    let third = page
        .descendants()
        .find(|n| n.attribute("id") == Some("list-1-item-3"))
        .unwrap();
    assert_eq!(third.attribute("aria-label"), Some("1.1.1. Wait."));
    assert!(
        third
            .descendants()
            .any(|n| n.attribute("transform") == Some("translate(28.000 0)"))
    );
    assert!(
        page.descendants()
            .filter(|n| n.attribute("data-block") == Some("list-1-item-6"))
            .count()
            > 1
    );
    let pdf = notum_pdf::export_placed(&report.pages, &font_dir()).unwrap();
    assert!(pdf == notum_pdf::export(&doc.pages, &font_dir()).unwrap());
}
