use notum_program::{expand, uses_options};

#[test]
fn repeated_paragraphs_respect_lexical_styles_and_map_each_header() {
    let src = r#"@theme(default) { paragraph { color: red, leading: 12pt } }
@style(note) { color: blue }
@paragraph(style: note) { Outer }
@paragraph { Plain }
@box {
    @style(note) { color: teal }
    @paragraph(style: note) { Inner }
}
@with(color: orange) {
    @paragraph { Scoped }
}
@paragraph(style: note) { Again }
@paragraph { Restored }"#;
    let out = expand(src).unwrap();
    for (label, color, selected) in [
        ("Outer", "blue", true),
        ("Plain", "red", false),
        ("Inner", "teal", true),
        ("Scoped", "orange", false),
        ("Again", "blue", true),
        ("Restored", "red", false),
    ] {
        let expected = format!("@paragraph(color: {color}, leading: 12pt) {{ {label} }}");
        let at = out.text.find(&expected).unwrap() + "@paragraph(".len();
        let header = if selected {
            "@paragraph(style: note)"
        } else {
            "@paragraph"
        };
        let start = src.find(&format!("{header} {{ {label} }}")).unwrap();
        assert_eq!(out.original_span(at..at + 1), start..start + header.len());
    }
}

#[test]
fn visual_layers_apply_to_bare_prose_headings_and_scoped_commands() {
    let src = r#"@theme(default) {
    paragraph { leading: 12pt, color: red }
    byline { face: italic }
    section { size: 14pt, color: blue }
    subsection { size: 13pt }
}
@style(alert) { color: orange, face: bold }
@style(calm) { color: teal }
@author { Amy }
# Première {#first}
Bare prose.

@with(color: purple, size: 10pt) {
    Inner prose.
    @section(level: 2, style: [alert, calm]) { Title }
    @paragraph(style: [calm, alert], color: gray) { Override }
}
@subsection { End }
Back to defaults."#;
    let out = expand(src).unwrap();
    for expected in [
        "@theme(default)",
        "@author(face: italic)",
        "color: blue, size: 14pt",
        "@paragraph(color: red, leading: 12pt) {Bare prose.}",
        "@paragraph(color: purple, leading: 12pt, size: 10pt)",
        "@section(level: 2, color: teal, face: bold, size: 10pt)",
        "@paragraph(color: gray, face: bold, leading: 12pt, size: 10pt)",
        "@subsection(size: 13pt)",
        "@paragraph(color: red, leading: 12pt) {Back to defaults.}",
    ] {
        assert!(out.text.contains(expected), "{expected} in {}", out.text);
    }
    for word in [
        "Amy",
        "Première",
        "first",
        "Inner prose.",
        "Back to defaults.",
    ] {
        let at = out.text.find(word).unwrap();
        assert_eq!(&src[out.original_span(at..at + word.len())], word);
    }
}

#[test]
fn table_graph_and_chart_subroles() {
    let src = r#"@theme(default) {
    table { header { color: blue, fill: white } cell { color: teal, padding: 4pt } }
    graph { node { shape: rounded, color: red, fill: white, stroke: 1pt } edge {color: gray, stroke: 2pt} }
    chart { line { color: teal } }
}
@style(mark) { color: purple }
@table(header_fill: orange) { A | B }
@graph { A -> B }
@chart(data: d, caption: "A") {
    @line("A")
    @with(color: red) {
        @bar("B")
        @line("C", style: mark)
    }
}"#;
    let out = expand(src).unwrap().text;
    for expected in [
        "@table(header_fill: orange, cell_color: teal, header_color: blue, padding: 4pt)",
        "@graph(edge_color: gray, edge_stroke: 2pt, node_color: red, node_fill: white, node_shape: rounded, node_stroke: 1pt)",
        r#"@line("A", color: teal)"#,
        r#"@bar("B", color: red)"#,
        r#"@line("C", color: purple)"#,
    ] {
        assert!(out.contains(expected), "{expected} in {out}");
    }
}

#[test]
fn draw_and_plot_wrappers_forward_only_compatible_visual_options() {
    let src = r#"@theme(default) { draw { stroke: 1pt, line { color: blue } } }
@style(thin) { stroke: 0.5pt }
@draw(opacity: 0.8) {
    @canvas(width: 80, height: 60)
    @line((0,0), (1,2))
    @with(style: thin, color: teal) {
        @line((1,1), (2,2), style: dotted)
        @circle((0,0), 4, stroke: 2pt)
    }
}
@plot(color: red, dash: dashed) {
    @function(x)
    @point(0, 0)
}"#;
    let out = expand(src).unwrap().text;
    for expected in [
        "@draw {",
        "@canvas(width: 80, height: 60)",
        "@line((0,0), (1,2), color: blue, opacity: 0.8, stroke: 1pt)",
        "@line((1,1), (2,2), color: teal, dash: dotted, opacity: 0.8, stroke: 0.5pt)",
        "@circle((0,0), 4, stroke: 2pt, color: teal, opacity: 0.8)",
        "@plot {",
        "@function(x, color: red, dash: dashed)",
        "@point(0, 0, color: red)",
    ] {
        assert!(out.contains(expected), "{expected} in {out}");
    }
    for source in [
        "@theme(default)",
        "@style(red) { color: red }",
        "@draw(stroke: 1pt)",
        "@plot(dash: dashed)",
    ] {
        assert!(uses_options(source), "{source}");
    }
}

#[test]
fn rejects_ambiguous_or_unsupported_rules() {
    for source in [
        "@theme(default)\n@theme(default)",
        "@theme(default) { paragraph { size: 4pt } }",
        "@theme(default) { section { id: hidden } }",
        "@theme(default) { graph { node { shape: rounded, shape: circle } } }",
        "@theme(default) { graph { mystery { color: teal } } }",
        "@theme(default) { table { cell { color: nonsense } } }",
        "@theme(default) { table { cell { deeper { color: blue } } } }",
        "@columns(2) { @theme(default) }",
        "@style(alert) { id: secret }",
        "@style(alert) { stroke: 1pt }\n@section(style: alert) { Bad }",
        "@paragraph(style: []) { A }",
        "@with(unknown: purple) { A }",
        "@draw { @line((0,0), (1,1), style: dashed, dash: solid) }",
    ] {
        let error = expand(source).expect_err(source);
        assert!(source.get(error.span).is_some());
    }
}

#[test]
fn inheritance_pins_legacy_rendering_unless_the_document_selects_a_theme() {
    let src = "@style(paper, for: page, extends: article-v1) { margin: 14mm }\n@style(custom, extends: paper) { face: italic }\n@page(A4, style: custom)\nHi";
    assert!(expand(src).unwrap().text.contains("template: article-v1"));
    let explicit = format!("@theme(default)\n{src}");
    assert!(
        !expand(&explicit)
            .unwrap()
            .text
            .contains("template: article-v1")
    );
}

#[test]
fn page_defaults_apply_to_implicit_pages_and_keep_source_positions() {
    let src = "@theme(name: default) { page { margin: 18mm } }\n# Été\nBody";
    let out = expand(src).unwrap();
    assert!(
        out.text
            .starts_with("@theme(default)\n@page(A4, margin: 18mm)")
    );
    let at = out.text.find("Été").unwrap();
    assert_eq!(&src[out.original_span(at..at + "Été".len())], "Été");
    let explicit = src.replace("# Été", "@page(A3, margin: 25mm)");
    let out = expand(&explicit).unwrap();
    assert_eq!(out.text.matches("@page").count(), 1);
    assert!(out.text.contains("@page(A3, margin: 25mm)"));
}

#[test]
fn legacy_dashes_keep_original_spelling_unless_a_named_style_shadows_them() {
    let picture = "@draw { @line((0,0),(1,1),  style: dashed, color: teal) }";
    assert_eq!(expand(picture).unwrap().text, picture);
    let custom = format!("@style(dashed) {{ dash: dotted, stroke: 2pt }}\n{picture}");
    assert!(
        expand(&custom)
            .unwrap()
            .text
            .contains("color: teal, dash: dotted, stroke: 2pt")
    );
}

#[test]
fn targeted_paragraph_style_in_with_does_not_override_headings() {
    let src = "@style(detail, for: paragraph) { size: 10pt, space_after: 8pt }\n@with(style: detail) {\n@section { Heading }\nText.\n}";
    let out = expand(src).unwrap().text;
    assert!(out.contains("@section { Heading }"), "{out}");
    assert!(
        out.contains("@paragraph(size: 10pt, space_after: 8pt) {Text.}"),
        "{out}"
    );
}

#[test]
fn bound_colours_are_validated_before_substitution() {
    let src = r##"@let primary = "#196B65"
@let accent = "teal"
@theme(default) { section { color: primary } }
@style(name: mark) { color: accent }
# Results
@paragraph(style: mark) { Example }
@draw(fill: primary) { @circle((0,0), 5) }"##;
    let out = expand(src).unwrap().text;
    for expected in [
        r##"@section(color: "#196B65")"##,
        "@paragraph(color: teal)",
        r##"@circle((0,0), 5, fill: "#196B65")"##,
    ] {
        assert!(out.contains(expected), "{expected} in {out}");
    }
    assert!(expand("@let bad = \"red, face: bold\"\n@style(alert) { color: bad }").is_err());
}

#[test]
fn editing_partial_themes_and_empty_legacy_rules_is_safe() {
    let source = "@theme(default) { page { margin: 18mm } graph { node { fill: white } } }\n@style(lead) { face: bold }\n@with(style: [lead]) { Thé ☕ }";
    for (end, _) in source.char_indices() {
        let prefix = &source[..end];
        if let Err(err) = expand(prefix) {
            assert!(prefix.get(err.span).is_some());
        }
    }
    let src = "@style(blank, for: paragraph) {}\n@style(paper, for: page) { paragraph: blank }\n@page(A4, style: paper)\nText";
    assert!(expand(src).unwrap().text.ends_with("Text"));
}

#[test]
fn code_takes_its_theme_role_and_ignores_scoped_prose_settings() {
    let sample = "~~~notum\nA\n~~~";
    let plain = expand(sample).unwrap().text;
    let scoped = expand(&format!("@with(size: 12pt, color: red) {{\n{sample}\n}}")).unwrap();
    assert!(scoped.text.contains(plain.trim()), "{}", scoped.text);
    let themed = expand(&format!(
        "@theme(default) {{ code {{ frame: on, size: 8pt }} }}\n@with(size: 12pt) {{\n{sample}\n}}"
    ))
    .unwrap();
    let header = themed.text.lines().find(|l| l.contains("@code(")).unwrap();
    assert!(
        header.contains("frame: on") && header.contains("size: 8pt"),
        "{header}"
    );
    assert!(header.contains("language: notum"), "{header}");
}

#[test]
fn declarations_share_argument_syntax_and_inherit_compatible_fields() {
    let source = r#"@style(base) { color: teal, size: 10pt }
@style(name: bright, extends: base) { size: 1.2em }
@style(heading, for: section, extends: bright) { face: bold }
@style(extends: heading, name: small) { size: 9pt }
@template(name: report, extends: article-v1) { paragraph: bright }
@master(name: wide) { columns: 2 }
@master(duo, extends: wide) { gap: 4mm }
@page(A4, template: report)
@paragraph { Intro }
@section(style: small) { Methods }
@columns(master: duo) { Body }"#;
    let out = expand(source).unwrap().text;
    assert!(out.contains("@paragraph(color: teal, size: 12pt)"), "{out}");
    assert!(
        out.contains("@section(color: teal, face: bold, size: 9pt)"),
        "{out}"
    );
    assert!(out.contains("@columns(2, gap: 4mm)"), "{out}");
    assert!(expand(&source.replace("@section(", "@paragraph(")).is_err());
}

#[test]
fn reject_ambiguous_or_incompatible_declarations() {
    for header in [
        "@style()",
        "@style(for: paragraph)",
        "@style(a, name: b)",
        "@style(name: a, b)",
        "@style(a, for: paragraph, for: code)",
        "@style(a, extends: a, extends: a)",
        "@style(a, target: section)",
        "@style(a, for: unknown)",
        "@master(a, for: page)",
        "@template(a, for: page)",
        "@template(a,b)",
        "@style(name: 1)",
    ] {
        assert!(
            expand(&format!("{header} {{ color: teal }}")).is_err(),
            "{header}"
        );
    }
    for kind in ["style", "template", "master"] {
        let src = format!("@{kind} old {{}}");
        let err = expand(&src).unwrap_err();
        assert!(err.message.contains(&format!("@{kind}(")), "{err:?}");
    }
    let src = "@style(pen) { stroke: 2pt }\n";
    for child in [
        "@style(heading, for: section, extends: pen) { color: teal }",
        "@template(paper) { paragraph: pen }",
    ] {
        assert!(expand(&format!("{src}{child}")).is_err(), "{child}");
    }
}
