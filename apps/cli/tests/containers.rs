use notum_svg::{Document, font_dir, language::parse_spanned};
use std::path::Path;

const SAMPLE: &str = r#"
@page(A4, margin: 20mm)
See @ref("foo") and @ref("left") and @ref("right").
@row(gap: 6mm) {
    @box(width: 60%) { First content in left paragraph. }
    @box(width: 40%) { Right content **bold** or *italic*. }
}
@panel(id: "foo", caption: "My caption", gap: 4mm) {
    @box(width: 40%, id: "left", caption: "First") { Left side }
    @box(width: 60%, id: "right", caption: "Second") { Right side }
}
@panel(id: "bar", caption: "Two figures") {
    @box(id: "circle", caption: "Circle") { @draw { @circle((50,50), 23) } }
    @box(id: "square", caption: "Square") { @draw { @rect((0,0),(100,80)) } }
}
@draw(id: "three", caption: "Third") { @circle((15,15),10) }
See @ref("three") and @ref("circle").
"#;

#[test]
fn rows_and_panels_preserve_placement_numbering_and_links() {
    let base = Path::new(".");
    let parsed = parse_spanned(SAMPLE).unwrap();
    let html = notum_html::export(&parsed, base).unwrap();
    let (doc, report) = Document::for_output(parsed, base, true).unwrap();
    assert_eq!(doc.pages.len(), 1);
    let svg = &doc.pages[0];
    roxmltree::Document::parse(svg).unwrap();
    for id in ["foo", "left", "right", "bar", "circle", "square", "three"] {
        for rendered in [svg.as_str(), html.as_str()] {
            assert_eq!(
                rendered.matches(&format!(r#"id="{id}""#)).count(),
                1,
                "{id}"
            );
        }
    }
    for id in ["foo", "left", "right", "circle", "three"] {
        assert!(html.contains(&format!(r##"href="#{id}""##)));
    }
    for caption in [
        "Figure 1(a)",
        "Figure 1(b)",
        "Figure 2(a)",
        "Figure 3. Third",
    ] {
        assert!(html.replace('\u{a0}', " ").contains(caption), "{caption}");
    }
    let lines = &report.pages[0].lines;
    let pos = |id: &str| {
        &lines
            .iter()
            .find(|l| l.id.as_deref() == Some(id))
            .unwrap()
            .bounds
    };
    assert_eq!(pos("p-2").y, pos("p-3").y);
    assert!((pos("p-3").x - pos("p-2").x - (164. * 0.6 + 6.) * 72. / 25.4).abs() < 0.01);
    assert!(pos("foo").y > pos("left").y && pos("foo").y > pos("right").y);
    let svg_pdf = notum_pdf::export(&doc.pages, &font_dir()).unwrap();
    let placed_pdf = notum_pdf::export_placed(&report.pages, &font_dir()).unwrap();
    assert!(svg_pdf == placed_pdf);
}

#[test]
fn row_moves_together_to_next_page() {
    let src = r#"@page(custom, width: 120mm, height: 60mm, margin: 10mm, template: article-v1)
Before one

Before two

Before three

Before four

@row {
    @box { Left one

Left two

Left three

Left four }
    @box { Right }
}"#;
    let doc = Document::from_source(src, Path::new(".")).unwrap();
    assert_eq!(doc.pages.len(), 2);
    for word in ["Left", "Right"] {
        assert!(!doc.pages[0].contains(word));
        assert!(doc.pages[1].contains(word));
    }
}

#[test]
fn invalid_containers_are_rejected() {
    for source in [
        "@row { @box(width: 0%) { A } }",
        "@row { @box(width: 80%) { A } @box(width: 30%) { B } }",
        "@row { @box { @row { @box { nested } } } }",
        "@row { @box { } }",
        "@box { Missing row }",
        r#"@panel(caption: "Only") { @box { A } }"#,
        r#"@panel(caption: "Pair") { @box(id: "a") { A } @box(id: "a") { B } }"#,
    ] {
        assert!(parse_spanned(source).is_err(), "{source}");
    }
}

#[test]
fn full_width_panel_accepts_direct_graphics_and_auto_widths() {
    let source = r#"@page(A4, margin: 20mm, grid: 12pt)
@columns(2) {
    @panel(span: all, caption: "Shapes") {
        @draw(id: "one", caption: "Circle") { @circle((20,20),10) }
        @subfigure(id: "two", caption: "Square", width: 40%) { @draw { @rect((0,0),(40,40)) } }
    }
    See @ref("one") and @ref("two").
}"#;
    let (_, report) =
        Document::for_output(parse_spanned(source).unwrap(), Path::new("."), true).unwrap();
    let lines = &report.pages[0].lines;
    let pos = |id: &str| {
        &lines
            .iter()
            .find(|l| l.id.as_deref() == Some(id))
            .unwrap()
            .bounds
    };
    assert_eq!(pos("one").y, pos("two").y);
    assert!((pos("two").x - pos("one").x - (166. * 0.6 + 4.) * 72. / 25.4).abs() < 0.01);
}

#[test]
fn oversized_rows_fail_without_clipping() {
    for source in [
        "@row(gap: 180mm) { @box { Left } @box { Right } }",
        "@page(custom, width: 120mm, height: 60mm, margin: 10mm, template: article-v1)\n@row { @box { One\n\nTwo\n\nThree\n\nFour\n\nFive\n\nSix\n\nSeven\n\nEight } }",
    ] {
        let parsed = parse_spanned(source).unwrap();
        assert!(Document::for_output(parsed, Path::new("."), true).is_err());
    }
}
