use notum_model::Dataset;
use notum_parser::{parse, parse_spanned};

#[test]
fn graph_shares_figure_numbers_and_keeps_node_order() {
    let src = r#"@figure("logo.svg") { Logo }
@graph(id: "pipeline", caption: "From *input* to proof.", routing: orthogonal, direction: right, spacing: 8mm, width: 75%) {
    Source->Parser->Layout
    Layout -> Preview [label: "screen, [RGB]"]
    Layout -- Print
    @node(Source, label: "Manuscript", shape: pill, color: purple)
    @group("Computer") {
        Parser
        @group("Output") { Layout }
    }
}
See @ref("pipeline")."#;
    let p = parse(src).unwrap();
    let b = &p.blocks[1];
    assert_eq!(b.kind, "figure");
    assert!(b.text.starts_with("Figure 2."));
    assert!(p.blocks[2].text.contains("Figure 2"));
    let g = b.graph.as_ref().unwrap();
    assert_eq!(g.routing, "orthogonal");
    assert_eq!(g.direction, "right");
    assert_eq!(g.width, 0.75);
    assert!((g.spacing - 8. * 72. / 25.4).abs() < 1e-8);
    assert_eq!(g.nodes.len(), 5);
    assert_eq!(g.nodes[0].label, "Manuscript");
    assert_eq!(g.nodes[0].shape, "pill");
    assert_eq!(g.nodes[0].color, "purple");
    assert_eq!(g.nodes[1].group, Some(0));
    assert_eq!(g.nodes[2].group, Some(1));
    assert_eq!(g.groups[1].parent, Some(0));
    assert_eq!(g.edges.len(), 4);
    assert_eq!(g.edges[2].label, "screen, [RGB]");
    assert!(!g.edges[3].directed);
    assert_eq!((g.edges[3].from, g.edges[3].to), (2, 4));
}

#[test]
fn math_and_manual_placement() {
    let p = parse(
        r#"@graph(layout: manual) {
        @node(a, x: 0pt, y: 2pt) { $\frac{x}{y}$ }
        @node(b, x: 45pt, y: 2pt, label: $f(x,y)$)
        a -> b [label: $g(x,y)$]
    }"#,
    )
    .unwrap();
    let g = p.blocks[0].graph.as_ref().unwrap();
    assert_eq!(g.nodes[0].position, Some((0., 2.)));
    assert_eq!(g.nodes[0].label, r"$\frac{x}{y}$");
    assert_eq!(g.nodes[1].label, "$f(x,y)$");
    assert_eq!(g.edges[0].label, "$g(x,y)$");
}

#[test]
fn datasets_are_deferred_and_retain_declaration_spans() {
    for declaration in [
        "@data(id: links, source: \"links.csv\")",
        "@data(id: links) { A | B\nx | y }",
    ] {
        let src = format!("{declaration}\n@graph(data: links) {{ @edge(from: \"A\", to: \"B\") }}");
        let p = parse_spanned(&src).unwrap();
        let b = &p.paper.blocks[0];
        assert_eq!(&src[b.data_span.clone().unwrap()], declaration);
        let (data, from, to) = b.graph.as_ref().unwrap().data.as_ref().unwrap();
        assert_eq!(from, "A");
        assert_eq!(to, "B");
        assert_eq!(
            matches!(data, Dataset::Csv(_)),
            declaration.contains(".csv")
        );
    }
}

#[test]
fn invalid_graphs_are_located_and_bounded() {
    for line in [
        "@graph { @node(a) @node(a) }",
        "@graph { @node(a, shape: egg) }",
        "@graph { @node(a, label: $\\unknown$) }",
        "@graph { @node(a, x: 1pt, y: 2pt) }",
        "@graph { a -> }",
        "@graph { a -> b [label: \"missing\") }",
        "@graph { @group(\"G\") {} }",
        "@graph(data: x) { @edge(from: \"a\", to: \"b\") }",
        "@graph(layout: manual) { a -> b }",
        "@graph(layout: grid, columns: 0) { a }",
        "@graph(width: 110%) { a }",
        "@graph { a [label: $x$] }",
    ] {
        assert_eq!(
            parse_spanned(&format!("Heading\n{line}")).unwrap_err().line,
            2,
            "{line}"
        );
    }
    let ids = (0..129)
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join(" -> ");
    assert!(parse(&format!("@graph {{ {ids} }}")).is_err());
    assert!(parse(&format!("@graph {{ {} }}", "a -> b\n".repeat(257))).is_err());
}
