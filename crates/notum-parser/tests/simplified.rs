use notum_parser::{parse, parse_spanned};
#[test]
fn style_defaults_follow_braces_and_local_overrides() {
    let text = r##"@style(body, for: paragraph) { size: 12pt }
@style(base, for: page) { paper: A4, paragraph: body }
@style(report, extends: base) { footer: "Page ${page} of ${pages}" }
@page(style: report)
Before.
@with(size: 15pt, color: "#112233") {
    First line
    second line.

    @with(size: 14pt) { Nested. }
    @paragraph(size: 18pt) { Explicit. }
    Another.
}
After."##;
    let p = parse_spanned(text).unwrap().paper;
    assert_eq!(p.running_foot.as_deref(), Some("Page {page} of {pages}"));
    let blocks = &p.blocks;
    assert_eq!(
        blocks
            .iter()
            .map(|b| b.size_pt.unwrap())
            .collect::<Vec<_>>(),
        [12., 15., 14., 18., 15., 12.]
    );
    assert!(blocks[2].color.is_some());
    assert!(blocks[5].color.is_none());
    assert_eq!(blocks[1].text, "First line second line.");
    for b in blocks {
        assert!(text.get(b.span.clone()).is_some());
    }
}

#[test]
fn bare_labels_outlines_named_math_and_inferred_data() {
    let text = r#"@outline(sections)
@section(id: sec:one) { Counts }
@math { @define ratio(a, b) { \frac{${a}}{${b}} } }
See @ref(sec:one) and $\ratio{2}{3}$.
@data(id: service) {
Time | Orders | Served
18:00 | 15 | 12
18:30 | 17 | 15
}
@table(data: service)
@chart(data: service, caption: "Dinner")
@figure(source: "photo.png", caption: "Kitchen", id: photo, height: 10mm, align: right)
See @ref(label: photo)."#;
    let p = parse(text).unwrap();
    assert!(p.blocks[0].text.contains("Counts"));
    let chart = p.blocks.iter().find_map(|b| b.chart.as_ref()).unwrap();
    assert_eq!(chart.x, "Time");
    assert_eq!(chart.series.len(), 2);
    assert_eq!(chart.series[1].field, "Served");
    let table = p.blocks.iter().find_map(|b| b.table.as_ref()).unwrap();
    assert_eq!(table.align, ["left", "decimal", "decimal"]);
    assert_eq!(
        p.blocks
            .iter()
            .find(|b| b.id == "photo")
            .unwrap()
            .graphic_align,
        Some(1.)
    );
}
#[test]
fn reject_bad_defaults_and_parameters() {
    for text in [
        "@with(size: 90pt) { Test }",
        "@with(other: 12pt) { Test }",
        "@math { @define same(x,x) { ${x} } }\nTest",
        "@math { @define same(x) { ${y} } }\nTest",
        r#"@figure("a.png",caption: "One") { Two }"#,
    ] {
        assert!(parse_spanned(text).is_err(), "{text}");
    }
}

#[test]
fn page_styles_share_geometry_and_headers() {
    let src = r#"@style(report, for: page) {
        paper: A4, margin: 20mm, widths: [1fr,2fr], gap: 6mm,
        regions: [[a,b]], header: "Service"
    }
    @page(style: report)
    @grid(style: report) {
        @region(a) { First }
        @region(b) { Second }
    }
    @columns(style: report) { Third }
    @pagebreak(style: report)
    Fourth"#;
    let p = parse(src).unwrap();
    assert_eq!(p.running_head.as_deref(), Some("Service"));
    assert_eq!(p.column_regions[0].columns, 2);
    assert_eq!(
        p.blocks
            .iter()
            .find(|b| b.kind == "pagebreak")
            .unwrap()
            .new_columns,
        Some(2)
    );
}

#[test]
fn constant_expressions_work_without_declarations() {
    for src in [
        "@paragraph(size: 10pt + 2pt) { Text. }",
        "@paragraph(size: max(11pt, 12pt)) { Text. }",
        "@paragraph(size: (3 * 4pt)) { Text. }",
    ] {
        let parsed = parse_spanned(src).unwrap();
        assert_eq!(parsed.paper.blocks[0].size_pt, Some(12.), "{src}");
    }
}
