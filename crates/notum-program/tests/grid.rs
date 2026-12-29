use notum_program::expand;

#[test]
fn master_properties_follow_scope_and_explicit_overrides() {
    let source = r#"@let gap = 4mm
@master(base) { widths: [35%,65%], balance: off, gap: gap, footer: "{page}/{pages}" }
@master(report, extends: base) { header: "A, B", footer: off }
@page(A4, master: report)
@columns(master: report, gap: 8mm) {
    @master(report) { columns: 3 }
    @pagebreak(master: report)
    News
}
@pagebreak(master: report, header: "Closing")
"#;
    let out = expand(source).unwrap();
    assert!(
        out.text
            .contains(r#"@page(A4, footer: off, header: "A, B")"#),
        "{}",
        out.text
    );
    assert!(
        out.text
            .contains(r#"@columns(2, gap: 8mm, balance: off, widths: [35%,65%])"#)
    );
    assert!(out.text.contains("@pagebreak(columns: 3)"));
    assert!(out.text.contains(r#"@pagebreak(header: "Closing", columns: 2, balance: off, footer: off, gap: 4mm, widths: [35%,65%])"#));
}

#[test]
fn region_order_spans_and_utf8_provenance() {
    let source = r#"@master(menu) { widths: [20%,50%,30%], regions: [[banner,banner,banner],[price,dish,notes]] }
@grid(master: menu, gap: 2mm, widths: [25%,50%,25%]) {
    @region(dish) { Café }
    @region(notes) { 热 }
    @region(banner) { Déjeuner }
    @region(price) { €7 }
}"#;
    let out = expand(source).unwrap();
    assert_eq!(out.text.matches("@row(gap: 2mm").count(), 2);
    assert_eq!(out.text.matches("@box(").count(), 4);
    assert!(out.text.contains("@box(width: 100%, tracks: 3)"));
    assert_eq!(out.text.matches("width: 25%").count(), 2);
    let mut previous = 0;
    for text in ["Déjeuner", "€7", "Café", "热"] {
        let offset = out.text.find(text).unwrap();
        assert!(offset > previous);
        assert_eq!(
            &source[out.original_span(offset..offset + text.len())],
            text
        );
        previous = offset;
    }
}

#[test]
fn loops_components_and_drawing_grids() {
    let source = r#"@define card(n) { @cell { Item ${n} } }
@grid(columns: 3, span: all) {
    // two rows, then one spanning cell
    @for i in 1..=6 { @card(i) }
    @cell(span: 1 + 2) { Summary }
}
@draw { @grid(A, B, step: 12) }"#;
    let out = expand(source).unwrap();
    assert_eq!(out.text.matches("@row(gap: 4mm, span: all)").count(), 3);
    assert_eq!(out.text.matches("@box(").count(), 7);
    assert!(out.text.contains("Item 6"));
    assert!(out.text.ends_with("@draw { @grid(A, B, step: 12) }"));
}

#[test]
fn invalid_masters_tracks_and_cells_are_diagnosed() {
    for src in [
        "@master(empty, extends: absent) {}",
        "@style(body, for: paragraph) { size: 10pt }\n@master(bad, extends: body) {}",
        "@master(bad) { columns: 2, widths: [60%,45%] }",
        "@master(bad) { columns: 2, regions: [[a,b],[a,c]] }",
        "@master(bad) { invalid: 1 }",
        "@grid(master: missing) { @cell { x } }",
        "@grid(columns: 1, gap: -1mm) { @cell { x } }",
        "@grid(columns: 1, gap: 1mm, gap: 2mm) { @cell { x } }",
        "@grid(columns: 2) { @cell { x } }",
        "@grid(columns: 2) { @cell { x } @cell(span: 2) { y } }",
        "@grid(columns: 1) { @cell {} }",
        "@grid(columns: 1) { x }",
        "@grid(columns: 1) { @cell { @grid(columns: 1) { @cell { x } } } }",
        "@grid(columns: 1, regions: [[a]]) { @region(b) { x } }",
        "@grid(columns: 1, regions: [[a]]) { @region(a) { x } @region(a) { y } }",
    ] {
        let e = expand(src).unwrap_err();
        assert!(src.get(e.span).is_some_and(|s| !s.is_empty()), "{src}");
    }
}

#[test]
fn count_and_width_overrides_replace_incompatible_inherited_geometry() {
    let source = r#"@master(pair) { columns: 2, widths: [30%,70%] }
@master(trio, extends: pair) { widths: [20%,30%,50%] }
@columns(master: trio) {
    @pagebreak(master: pair, columns: 1)
    @grid(master: pair, columns: 1) { @cell { Wide } }
    @pagebreak(master: pair, widths: [100%])
}"#;
    let out = expand(source).unwrap();
    assert!(out.text.contains(r#"@columns(3, widths: [20%,30%,50%])"#));
    assert!(out.text.contains("@pagebreak(columns: 1)"));
    assert!(out.text.contains("@box(width: 100%, tracks: 1)"));
    assert!(
        out.text
            .contains(r#"@pagebreak(widths: [100%], columns: 1)"#)
    );
    assert!(expand(r#"@master(bad) { widths: [20%,80%], columns: 3 }"#).is_err());
}
