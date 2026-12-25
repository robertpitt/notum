use notum_fonts::ShapeCache;
use notum_layout::{PageCache, ParagraphCache, Report, typeset, typeset_for_output};
use notum_parser::parse;
use std::path::Path;

fn render(source: &str) -> Report {
    let (_, r) =
        typeset_for_output(parse(source).unwrap(), Path::new("."), Path::new(""), true).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    r
}
const MM: f64 = 72. / 25.4;

#[test]
fn one_paragraph_rewraps_at_track_and_page_boundaries() {
    let text = (0..1350)
        .map(|i| format!("w{i}"))
        .collect::<Vec<_>>()
        .join(" ");
    let source = format!(
        r#"@page(custom, width: 160mm, height: 120mm, margin: 10mm, grid: 13pt)
@columns(2, widths: "30%, 70%", gap: 10mm) {{
{text}
}}"#
    );
    let report = render(&source);
    assert!(report.pages.len() > 2);
    let mut labels = vec![];
    for (i, page) in report.pages.iter().enumerate() {
        let mut wide = false;
        for row in page.lines.iter().filter(|r| r.role == "p") {
            labels.push(row.label.as_str());
            let b = &row.bounds;
            if b.x < 11. * MM {
                assert!(!wide);
                assert!(b.width <= 39. * MM + 0.01);
            } else {
                assert!((b.x - 59. * MM).abs() < 0.01);
                assert!(b.width <= 91. * MM + 0.01);
                wide |= b.width > 80. * MM;
            }
        }
        if i + 1 < report.pages.len() {
            assert!(wide);
        }
    }
    assert_eq!(labels.join(" "), text);
}

const DRAW: &str = r#"@draw(float: next, caption: "Deferred") {
    @canvas(width: 200, height: 50)
    @circle((25, 25), 10, color: teal)
}"#;

#[test]
fn deferred_drawing_uses_destination_width_and_allows_backfill() {
    let s = format!(
        "@page(A4, margin: 20mm)\n@columns(2, widths: \"35%,65%\") {{\nBefore.\n{DRAW}\nAfter.\n@columnbreak\nBelow.\n}}"
    );
    let report = render(&s);
    assert_eq!(report.pages.len(), 1);
    let rows = &report.pages[0].lines;
    let figure = &rows.iter().find(|r| r.role == "figure").unwrap().bounds;
    let after = &rows.iter().find(|r| r.label == "After.").unwrap().bounds;
    let below = &rows.iter().find(|r| r.label == "Below.").unwrap().bounds;
    assert!((figure.x - (20. + 164. * 0.35 + 6.) * MM).abs() < 0.01);
    assert!(figure.width > 95. * MM);
    assert!(after.x < figure.x && after.y > figure.y);
    assert!(below.x == figure.x && below.y >= figure.y + figure.height - 0.01);
}

#[test]
fn top_table_is_placed_now_or_deferred_until_next_sheet() {
    let table = r#"@table(float: top, caption: "Sampling", align: "left,right") {
Name | Unit
Time | s
}"#;
    let report = render(&format!(
        "@page(A4, margin: 20mm)\n{table}\nBody.\n{table}\nStill here."
    ));
    assert_eq!(report.pages.len(), 2);
    assert!(
        report.pages[0]
            .lines
            .iter()
            .any(|r| r.label == "Still here.")
    );
    for page in &report.pages {
        let row = page
            .lines
            .iter()
            .find(|r| r.role == "table-caption")
            .unwrap();
        assert!((row.bounds.y - 20. * MM).abs() < 0.01);
    }
}

#[test]
fn width_and_float_edits_and_undo_match_cold_pages() {
    let original = format!(
        "@columns(2, widths: \"35%,65%\") {{\nBefore.\n{DRAW}\n{}\n}}",
        "lake sky shore ".repeat(420)
    );
    let wider = original.replace("35%,65%", "57%,43%");
    let anchored = wider.replace("float: next", "float: here");
    let mut pages = PageCache::default();
    let mut shapes = ShapeCache::default();
    let mut paragraphs = ParagraphCache::default();
    let mut output = Vec::new();
    for s in [&original, &wider, &anchored, &wider, &original] {
        let changes = pages
            .typeset(
                parse(s).unwrap(),
                Path::new("."),
                Path::new(""),
                &mut shapes,
                &mut paragraphs,
                None,
            )
            .unwrap();
        output.resize(changes.len(), String::new());
        for (slot, change) in output.iter_mut().zip(changes) {
            if let Some(svg) = change {
                *slot = svg;
            }
        }
        let expected = typeset(parse(s).unwrap(), Path::new("."), Path::new("")).unwrap();
        assert!(output == expected);
    }
}

#[test]
fn opening_height_does_not_leak_into_later_regions_and_widths_can_reset() {
    let r = render(
        r#"@page(A4, margin: 20mm)
@title { Full measure title }
@abstract { This introduction belongs entirely to page one. }
@columns(2) {
A.
@pagebreak(widths: "30%,70%")
@paragraph(span: all) { Second. }
B.
@columnbreak
C.
@pagebreak
D.
@columnbreak
E.
@pagebreak(columns: 2)
F.
@columnbreak
G.
}"#,
    );
    assert_eq!(r.pages.len(), 4);
    let bounds = |i: usize, name: &str| {
        &r.pages[i]
            .lines
            .iter()
            .find(|line| line.label == name)
            .unwrap()
            .bounds
    };
    assert!((bounds(1, "Second.").y - 20. * MM).abs() < 0.01);
    assert_eq!(bounds(1, "C.").x, bounds(2, "E.").x);
    assert!(bounds(3, "G.").x > bounds(2, "E.").x);
}

#[test]
fn headings_and_notes_travel_with_text_that_moves_to_the_next_track() {
    for (pair, role) in [
        ("@section { Test }\nText.", "section"),
        ("Text.\n@footnote { Detail. }", "footnote"),
        ("@paragraph(keep_next: on) { Kept. }\nText.", "p"),
    ] {
        let source = format!(
            r#"@page(custom, width: 150mm, height: 50mm, margin: 10mm)
@columns(2, widths: "40%,60%") {{
@paragraph(space_after: 52pt) {{ Filler. }}
{pair}
}}"#
        );
        let report = render(&source);
        assert_eq!(report.pages.len(), 1);
        let rows = &report.pages[0].lines;
        let text = rows.iter().find(|r| r.label == "Text.").unwrap();
        let partner = rows
            .iter()
            .find(|r| r.role == role && r.label != "Filler.")
            .unwrap();
        assert_eq!(partner.bounds.x, text.bounds.x);
        assert!(text.bounds.x > 40. * MM, "{pair}");
    }
}

#[test]
fn changing_regions_restore_outer_geometry_and_running_text() {
    let source = r#"@page(A4, margin: 20mm, header: "Original")
Introduction.
@pagebreak(columns: 2)
Left.
@columns(3) {
    Interior.
    @pagebreak(header: "Inside")
    Third sheet.
}
@pagebreak
First.
@columnbreak
Second."#;
    let report = render(source);
    assert_eq!(report.pages.len(), 4);
    let last = &report.pages[3].lines;
    let x = |name| last.iter().find(|r| r.label == name).unwrap().bounds.x;
    assert!((x("Second.") - x("First.") - 88. * MM).abs() < 0.01);
    let pages = typeset(parse(source).unwrap(), Path::new("."), Path::new("")).unwrap();
    assert!(pages[2].contains("Inside") && pages[3].contains("Original"));
}

#[test]
fn inline_notes_follow_their_markers_across_pages() {
    let source = format!(
        "@page(custom, width: 105mm, height: 100mm, margin: 12mm)\nStart@footnote{{First note}} {} End@footnote{{Last note}}.",
        "some more words ".repeat(300)
    );
    let report = render(&source);
    assert!(report.pages.len() >= 3);
    for (page, label) in [
        (report.pages.first(), "1. First note"),
        (report.pages.last(), "2. Last note"),
    ] {
        assert!(page.unwrap().lines.iter().any(|r| r.label == label));
    }
}

#[test]
fn inline_note_reservations_follow_changing_track_widths() {
    let source = format!(
        "@page(custom, width: 155mm, height: 110mm, margin: 12mm, grid: 13pt)\n@columns(widths: [1fr,2fr]) {{\nStart@footnote{{First note}} {} End@footnote{{Last note}}.\n}}",
        "some more words ".repeat(300)
    );
    let report = render(&source);
    assert!(report.pages.len() >= 3);
    for (page, label) in [
        (report.pages.first(), "1. First note"),
        (report.pages.last(), "2. Last note"),
    ] {
        assert!(page.unwrap().lines.iter().any(|r| r.label == label));
    }
}
