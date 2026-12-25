use notum_svg::{Document, Output, Prepared, font_dir, language::parse_spanned};
use std::path::Path;

pub fn compare(source: &str) -> Vec<String> {
    let base = Path::new(".");
    let parsed = parse_spanned(source).unwrap();
    let html = notum_html::export(&parsed, base).unwrap();
    let prepared = Prepared::new(parsed.paper, base).unwrap();
    assert_eq!(notum_html::export_prepared(&prepared).unwrap(), html);
    let (checked, check) = prepared.typeset(&font_dir(), Output::Check).unwrap();
    assert!(checked.is_empty() && check.pages.is_empty());
    let (doc, report) = Document::for_output(parse_spanned(source).unwrap(), base, true).unwrap();
    assert_eq!(check.page_count, doc.pages.len());
    assert_eq!(check.warnings, report.warnings);
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    assert_eq!(
        doc.pages,
        Document::from_source(source, base).unwrap().pages
    );
    assert_eq!(doc.pages.len(), report.pages.len());
    let old = notum_pdf::export(&doc.pages, &font_dir()).unwrap();
    let new = notum_pdf::export_placed(&report.pages, &font_dir()).unwrap();
    let print = Document::for_print(parse_spanned(source).unwrap(), base).unwrap();
    assert_eq!(print.warnings, report.warnings);
    assert!(new == notum_pdf::export_placed(&print.pages, &font_dir()).unwrap());
    assert!(
        old == new,
        "PDF differs at byte {:?}, lengths {} and {}",
        old.iter().zip(&new).position(|(a, b)| a != b),
        old.len(),
        new.len()
    );
    for sheet in report.pages {
        for l in sheet.lines {
            let b = l.bounds;
            assert!(
                b.x >= 0.
                    && b.y >= 0.
                    && b.x + b.width <= sheet.width + 0.01
                    && b.y + b.height <= sheet.height + 0.01
            );
            if let Some(span) = &l.source {
                assert!(!source[span.clone()].is_empty());
            }
            if l.role == "table" {
                assert!(source[l.source.as_ref().unwrap().clone()].starts_with("@table"));
            }
        }
    }
    assert!(!html.is_empty());
    doc.pages
}
