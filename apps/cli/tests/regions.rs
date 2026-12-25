use notum_svg::{Document, font_dir, language::parse_spanned};
use std::path::Path;

#[test]
fn multiple_regions_and_footnote_markers_agree_across_exporters() {
    let src = r#"Start.
@columns(2) {
    Left.

    Right.
}
Middle.
@columns(2, widths: "33%,67%") {
    One.
    @columnbreak
    Two.
}
End.

Rice@footnote{Long grain} and peas@footnote{**Fresh** or frozen}."#;
    let parsed = parse_spanned(src).unwrap();
    let root = Path::new(".");
    let html = notum_html::export(&parsed, root).unwrap();
    assert_eq!(html.matches(r#"role="doc-noteref""#).count(), 2);
    assert_eq!(html.matches(r#"role="doc-backlink""#).count(), 2);
    assert!(html.contains("Rice<sup>") && html.contains("</sup> and peas<sup>"));
    let (doc, report) = Document::for_output(parsed, root, true).unwrap();
    assert_eq!(doc.pages.len(), 1);
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    let position = |text| {
        &report.pages[0]
            .lines
            .iter()
            .find(|r| r.label == text)
            .unwrap()
            .bounds
    };
    assert_eq!(position("Left.").y, position("Right.").y);
    assert!(position("Left.").x < position("Right.").x);
    assert!(position("Start.").y < position("Left.").y);
    assert!(position("Right.").y < position("Middle.").y);
    assert_eq!(position("One.").y, position("Two.").y);
    assert!(position("Two.").x < position("Right.").x);
    assert!(position("Middle.").y < position("One.").y);
    assert!(position("Two.").y < position("End.").y);
    assert_eq!(position("Start.").x, position("End.").x);
    for n in 1..=2 {
        assert!(doc.pages[0].contains(&format!("href=\"#footnote-{n}\"")));
    }
    let pdf = notum_pdf::export_placed(&report.pages, &font_dir()).unwrap();
    assert!(pdf == notum_pdf::export(&doc.pages, &font_dir()).unwrap());
}

#[test]
fn resized_right_aligned_drawing_has_equivalent_print_paths() {
    let src = r#"@draw(width: 75%, align: right, height: 60pt, caption: "Circle") { @circle((30,30), 20) }"#;
    let parsed = parse_spanned(src).unwrap();
    let (doc, report) = Document::for_output(parsed, Path::new("."), true).unwrap();
    let pdf = notum_pdf::export_placed(&report.pages, &font_dir()).unwrap();
    assert!(pdf == notum_pdf::export(&doc.pages, &font_dir()).unwrap());
}

#[test]
fn column_changes_keep_footnotes_below_the_continuing_text() {
    let src = r#"@page(A4, grid: 13pt)
Start@footnote{Opening note}.
@columns(widths: [1fr, 2fr]) {
    Left@footnote{Second note}.
    @columnbreak
    Right@footnote{Third note}.
}
After@footnote{Closing note}.
@columns(2) {
    More text.

    Last text.
}
End."#;
    let (doc, report) =
        Document::for_output(parse_spanned(src).unwrap(), Path::new("."), true).unwrap();
    assert_eq!(doc.pages.len(), 1);
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    let lines = &report.pages[0].lines;
    let notes = lines
        .iter()
        .filter(|line| line.role == "footnote")
        .collect::<Vec<_>>();
    assert_eq!(notes.len(), 4);
    let body_end = lines
        .iter()
        .filter(|line| line.role == "p")
        .map(|line| line.bounds.y + line.bounds.height)
        .fold(0., f64::max);
    assert!(notes[0].bounds.y > body_end);
    assert!(notes[0].bounds.y < notes[1].bounds.y);
    assert_eq!(notes[1].bounds.y, notes[2].bounds.y);
    assert!(notes[2].bounds.y < notes[3].bounds.y);
    let pdf = notum_pdf::export_placed(&report.pages, &font_dir()).unwrap();
    assert!(pdf == notum_pdf::export(&doc.pages, &font_dir()).unwrap());
}
