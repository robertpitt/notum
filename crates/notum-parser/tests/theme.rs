use notum_parser::{Rgb, TextFace, parse_spanned};

#[test]
fn article_is_implicit_and_matches_the_page_template() {
    for opening in [
        "",
        "@page(A4)",
        "@theme(article)",
        "@theme(name: article)",
        "@page(A4, template: article)",
        "@style(paper, for: page, extends: article) { paper: A4 }\n@page(style: paper)",
    ] {
        let paper = parse_spanned(&format!("{opening}\nText")).unwrap().paper;
        assert_eq!(paper.template, "article", "{opening}");
        assert_eq!(paper.margin_mm, 20.);
    }
}

#[test]
fn theme_scope_composition_and_explicit_overrides_preserve_author_spans() {
    let input = r##"@theme(article) {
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
    let input = r##"@theme(article) {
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
        "@theme(article)\n@theme(article)\nText",
        "Text\n@theme(article)",
        "@theme(article) { section { id: oops } }\nText",
        "@theme(article) { graph { node { fill: invalid } } }\nText",
        "@theme(article) { paragraph { leading: 0pt } }\nText",
        "@style(path) { stroke: 1pt }\n@paragraph(style: path) { Example }",
        "@theme(book)\n@page(A4, template: article)\nText",
    ] {
        let err = parse_spanned(src).expect_err(src);
        assert!(src.get(err.span).is_some(), "{src}");
    }
}

#[test]
fn nested_theme_errors_select_the_authored_utf8_value_or_key() {
    for (setting, token) in [("fill: indigo", "indigo"), ("colour: gray", "colour")] {
        let text = format!(
            "// Épreuve\n@theme(article) {{\n graph {{ node {{ {setting} }} }}\n}}\n# Étude"
        );
        let err = parse_spanned(&text).unwrap_err();
        assert_eq!(&text[err.span], token);
    }
}

#[test]
fn release_themes_supply_geometry_and_overridable_roles() {
    for (name, width, height, margin, size) in [
        ("report", 210., 297., 25., 11.),
        ("book", 148., 210., 19., 10.5),
        ("letter", 210., 297., 25., 11.),
        ("slides", 224., 126., 11., 18.),
    ] {
        let source = format!("@theme({name})\n# Étude {{#study}}\nRésumé.");
        let paper = parse_spanned(&source).unwrap().paper;
        assert_eq!(paper.template, name);
        assert_eq!(
            (paper.width_mm, paper.height_mm, paper.margin_mm),
            (width, height, margin)
        );
        assert_eq!(paper.font, "pagella");
        assert_eq!(paper.blocks[0].authored_label.as_deref(), Some("study"));
        assert_eq!(paper.blocks[1].size_pt, Some(size));
        assert_eq!(&source[paper.blocks[1].span.clone()], "Résumé.");
        let source = format!(
            "@theme(name: {name}) {{ paragraph {{ size: 1.5em }} }}\n@page(Letter, margin: 17mm)\nBody.\n\n@paragraph(size: 12pt) {{ Local }}"
        );
        let p = parse_spanned(&source).unwrap().paper;
        assert_eq!((p.width_mm, p.margin_mm), (215.9, 17.));
        assert_eq!(p.blocks[0].size_pt, Some(size * 1.5));
        assert_eq!(p.blocks[1].size_pt, Some(12.));
    }
    let quoted = parse_spanned(
        r#"@theme(name: "book")
Text"#,
    )
    .unwrap()
    .paper;
    assert_eq!(quoted.width_mm, 148.);
    let p = parse_spanned("@theme(slides) { page { paper: A4 } }\nText")
        .unwrap()
        .paper;
    assert_eq!((p.width_mm, p.height_mm), (210., 297.));
    assert!(parse_spanned("@theme(book) { paragraph { size: 12pt, size: 14pt } }\nBody").is_err());
    assert!(parse_spanned("@theme(report)\n@page(template: article)\nText").is_err());
}
