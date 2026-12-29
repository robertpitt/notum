use notum_parser::parse_spanned;

#[test]
fn physical_lengths_convert_before_field_bounds() {
    let src = "@page(custom, width: 8.5in, height: 27.94cm, margin: 48px)\n@paragraph(size: 16px, leading: 0.25in, space_after: 2.54mm) { Type }";
    let paper = parse_spanned(src).unwrap().paper;
    assert!((paper.width_mm - 215.9).abs() < 1e-10);
    assert!((paper.height_mm - 279.4).abs() < 1e-10);
    assert!((paper.margin_mm - 12.7).abs() < 1e-10);
    let text = &paper.blocks[0];
    assert_eq!(text.size_pt, Some(12.));
    assert_eq!(text.leading_pt, Some(18.));
    assert!((text.space_after_pt.unwrap() - 7.2).abs() < 1e-10);
}

#[test]
fn em_sizes_resolve_before_spacing() {
    let src =
        "@let step = 1.2em\n@paragraph(leading: 1.5em, size: step, space_after: 0.5em) { Text }";
    let paper = parse_spanned(src).unwrap().paper;
    let p = &paper.blocks[0];
    assert_eq!(p.size_pt, Some(12.));
    assert_eq!(p.leading_pt, Some(18.));
    assert_eq!(p.space_after_pt, Some(6.));
    let title = parse_spanned("@title(size: 1em, leading: 1em) { Heading }").unwrap();
    assert_eq!(title.paper.blocks[0].leading_pt, Some(17.28));
    let legacy = parse_spanned("@theme(article-v1)\n@title(size: 1em) { Title }").unwrap();
    assert_eq!(legacy.paper.blocks[0].size_pt, Some(22.));
}

#[test]
fn dimensions_remain_checked_after_conversion() {
    for src in [
        "@page(margin: 1em)\nText",
        "@paragraph(size: 1in) { Too large }",
        "@paragraph(size: 12) { Missing unit }",
        "@paragraph(size: 12fr) { Wrong type }",
        "@paragraph(size: 12pt, leading: 7em) { Too large }",
        "@paragraph(size: 0.1em) { Too small }",
        "@page(margin: NaNpx)\nText",
    ] {
        assert!(parse_spanned(src).is_err(), "{src}");
    }
}

#[test]
fn unannotated_parameters_must_match_the_receiving_field() {
    let template = "@define proofSize(n) { @paragraph(size: n) { @content } }";
    for (value, expected) in [("10.5pt", 10.5), ("16px", 12.), ("1.2em", 12.)] {
        let src = format!("{template}\n@proofSize({value}) {{ Sample }}");
        let paper = parse_spanned(&src).unwrap().paper;
        assert_eq!(paper.blocks[0].size_pt, Some(expected));
    }
    assert!(parse_spanned(&format!("{template}\n@proofSize(14) {{ Sample }}")).is_err());
}

#[test]
fn graph_outlines_require_units_and_convert_to_points() {
    for bad in [
        "@graph(node_stroke: 3) { A -> B }",
        "@graph(edge_stroke: 3) { A -> B }",
        "@graph { @node(A, stroke: 3) }",
    ] {
        assert!(parse_spanned(bad).is_err(), "{bad}");
    }
    let src = "@graph(node_stroke: 4px, edge_stroke: 0.1in) { @node(A, stroke: 1pt) }";
    let paper = parse_spanned(src).unwrap().paper;
    let graph = paper.blocks[0].graph.as_ref().unwrap();
    assert_eq!(graph.style.node_stroke, 3.);
    assert_eq!(graph.style.edge_stroke, 7.2);
    assert_eq!(graph.nodes[0].stroke, 1.);
}
