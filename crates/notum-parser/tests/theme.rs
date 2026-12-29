use notum_parser::{Rgb, TextFace, parse_spanned};

#[test]
fn bare_and_explicit_default_share_geometry_and_article_is_pinned() {
    for input in ["Text", "@theme(default)\nText", "@page(A4)\nText"] {
        let paper = parse_spanned(input).unwrap().paper;
        assert_eq!(paper.template, "default");
        assert!((paper.margin_mm - 44.37).abs() < 0.01);
    }
    for opening in [
        "@theme(article-v1)",
        "@page(A4, template: article-v1)",
        "@style(old, for: page, extends: article-v1) { paper: A4 }\n@page(style: old)",
    ] {
        let paper = parse_spanned(&format!("{opening}\nText")).unwrap().paper;
        assert_eq!(paper.template, "article", "{opening}");
        assert_eq!(paper.margin_mm, 20.);
    }
}

#[test]
fn theme_scope_composition_and_explicit_overrides_preserve_author_spans() {
    let input = r##"@theme(default) {
    section {
        color: "#006644"
        size: 17pt
    }
    paragraph { leading: 14pt, size: 11pt }
}
@style(accent) { color: red, face: italic }
@style(loud) { color: blue, size: 15pt }
@page(A4, margin: 19mm)
# Résultats {#out}
@with(color: gray, size: 13pt) {
    Première.

    @paragraph(style: [accent, loud], size: 16pt) { Deuxième. }
}
Troisième.
@section { Discussion }"##;
    let paper = parse_spanned(input).unwrap().paper;
    assert_eq!(paper.margin_mm, 19.);
    let b = &paper.blocks;
    assert_eq!(b.len(), 5);
    assert_eq!(b[0].authored_label.as_deref(), Some("out"));
    assert_eq!(b[0].size_pt, Some(17.));
    assert_eq!(b[0].color, Some(Rgb([0, 102, 68])));
    assert_eq!(b[0].color, b[4].color);
    assert_eq!(b[0].size_pt, b[4].size_pt);
    assert_eq!(b[1].size_pt, Some(13.));
    assert_eq!(b[2].size_pt, Some(16.));
    assert_eq!(b[2].color, Rgb::parse("blue"));
    assert_eq!(b[2].face, Some(TextFace::Italic));
    assert_eq!(b[3].size_pt, Some(11.));
    assert_eq!(b[3].color, None);
    for block in &b[1..4] {
        assert_eq!(block.leading_pt, Some(14.));
        assert!(input[block.span.clone()].contains(&block.text));
    }
}

#[test]
fn nested_defaults_reach_inferred_nodes_and_markdown_table_cells() {
    let input = r##"@theme(default) {
    graph {
        node { shape: rounded, fill: light-blue }
        edge { color: "#123456", stroke: 1pt }
    }
    table {
        header { color: white, fill: black }
        cell { padding: 5pt }
    }
}
@graph {
    A -> B
    @node(B, fill: red)
}
| A | B |
| --- | --- |
| 1 | 2 |"##;
    let paper = parse_spanned(input).unwrap().paper;
    let graph = paper.blocks[0].graph.as_ref().unwrap();
    assert_eq!(graph.style.edge_color, Rgb([18, 52, 86]));
    assert_eq!(graph.style.edge_stroke, 1.);
    assert_eq!(graph.nodes[0].shape, "rounded");
    assert_eq!(graph.nodes[0].fill, Rgb::parse("light-blue"));
    assert_eq!(graph.nodes[1].fill, Rgb::parse("red"));
    let table = paper.blocks[1].table.as_ref().unwrap();
    assert_eq!(table.header_fill, Some(Rgb([0; 3])));
    assert_eq!(table.header_color, Some(Rgb([255; 3])));
    assert_eq!(table.padding_pt, Some(5.));
}

#[test]
fn invalid_theme_or_style_never_silently_changes_output() {
    for src in [
        "@theme(latex)\nText",
        "@theme(default)\n@theme(default)\nText",
        "Text\n@theme(default)",
        "@theme(default) { section { id: oops } }\nText",
        "@theme(default) { graph { node { fill: invalid } } }\nText",
        "@theme(default) { paragraph { leading: 0pt } }\nText",
        "@style(path) { stroke: 1pt }\n@paragraph(style: path) { Example }",
        "@theme(default)\n@page(A4, template: article-v1)\nText",
    ] {
        let err = parse_spanned(src).expect_err(src);
        assert!(src.get(err.span).is_some(), "{src}");
    }
}

#[test]
fn nested_theme_errors_select_the_authored_utf8_value_or_key() {
    for (setting, token) in [("fill: indigo", "indigo"), ("colour: gray", "colour")] {
        let text = format!(
            "// Épreuve\n@theme(default) {{\n graph {{ node {{ {setting} }} }}\n}}\n# Étude"
        );
        let err = parse_spanned(&text).unwrap_err();
        assert_eq!(&text[err.span], token);
    }
}
