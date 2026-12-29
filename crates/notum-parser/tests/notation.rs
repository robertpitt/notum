use notum_parser::{parse, parse_spanned};

#[test]
fn plot_axes_include_both_limits_while_loops_can_stop_short() {
    let paper = parse(
        "@for i in 1..4 { @paragraph { Label ${i} } }\n\
         @plot(domain: 1..=4, range: 0..=4) { @guide(x: 4) }",
    )
    .unwrap();
    assert_eq!(paper.blocks.len(), 4);
    assert_eq!(paper.blocks[2].text, "Label 3");
    let axes = paper.blocks[3]
        .artwork
        .as_ref()
        .unwrap()
        .axes
        .as_ref()
        .unwrap();
    assert_eq!(axes.domain, "1..=4");
    assert_eq!(axes.range, "0..=4");
    for key in ["domain", "range"] {
        let input = format!("@plot({key}: 1..4) {{ @function(x) }}");
        let err = parse(&input).expect_err("bare plot interval");
        assert!(err.contains("1..=4"), "{err}");
    }
}

#[test]
fn display_padding_preserves_an_escaped_final_space_and_original_span() {
    let source = r"@equation { x\    }";
    let paper = parse_spanned(source).unwrap().paper;
    let b = &paper.blocks[0];
    assert_eq!(&source[b.span.clone()], source);
    assert!(b.text.contains("mspace"), "{}", b.text);
    assert!(b.auto_span && !b.span_all);
    let explicit = parse(r"@equation(span: column) { x\\  }").unwrap();
    assert!(!explicit.blocks[0].auto_span);
    assert!(!explicit.blocks[0].text.contains("mspace"));
    assert!(parse(r"@equation { x\}").is_err());
}

#[test]
fn native_and_tex_notation_cover_display_inline_rich_cells_and_labels() {
    let p = parse(
        r#"
@math {
    @define("E") { \mathbb{E} }
    \newcommand{\bx}{\mathbf{x}}
    @define("norm", args: 1) { \left\lVert #1 \right\rVert }
}
The vector $\bx$.
@equation { \E [\norm{\bx}^2] }
@table(caption: "Data") {
    Name | Value
    Sample | $\norm{\bx}$
}
@draw { @label((4,10), $\bx$) }
@code { $\bx$ }
"#,
    )
    .unwrap();
    assert_eq!(p.blocks.len(), 5);
    assert!(p.blocks[0].math[0].contains("bold"));
    assert!(p.blocks[1].text.contains("double-struck"));
    assert!(p.blocks[2].table.is_some());
    assert!(
        p.blocks[3]
            .artwork
            .as_ref()
            .unwrap()
            .body
            .contains(r"$\mathbf{x}$")
    );
    assert!(p.blocks[4].text.contains(r"\bx"));
}

#[test]
fn definitions_obey_source_order_and_box_boundaries() {
    assert!(
        parse(
            r#"Before $\Local$.
@math { @define("Local") { x } }
After $\Local$."#
        )
        .is_err()
    );
    let p = parse(
        r#"
@math { @define("Local") { x } }
@columns(2) {
@math { @define("Local") { y } }
@row {
@box {
@math { @define("Local") { z } }
First $\Local$.
}
@box { Second $\Local$. }
}
Third $\Local$.
}
"#,
    )
    .unwrap();
    for (b, expected) in p.blocks.iter().zip([">z<", ">y<", ">y<"]) {
        assert!(b.math[0].contains(expected), "{}", b.math[0]);
    }
}

#[test]
fn mapped_errors_select_the_definition_or_call() {
    for source in [
        r#"@math { @define("Pair", args: 2) { #1 + #2 } }
@equation {
    \Pair{a}
}"#,
        r#"@math { @define("Pair", args: 2) { #1 + #2 } }
The value is $\Pair{a}$."#,
    ] {
        let e = parse_spanned(source).unwrap_err();
        assert_eq!(&source[e.span], r"\Pair");
    }
    let source = r#"@math {
    @define("Bad") { #1 }
}
Text."#;
    let e = parse_spanned(source).unwrap_err();
    assert_eq!(&source[e.span], "@define");
}

#[test]
fn tex_tags_drive_references_and_conflict_with_native_tags() {
    let p = parse(
        r#"
See @ref("a") and @ref("b").
@equation(id: "a") { x \tag{A.2} }
@equation(id: "b") { y \tag*{B} }
"#,
    )
    .unwrap();
    assert_eq!(p.blocks[1].note, "(A.2)");
    assert_eq!(p.blocks[2].note, "B");
    assert!(p.blocks[0].text.contains("(A.2)"));
    assert!(p.blocks[0].text.contains('B'));
    assert!(parse(r#"@equation(tag: "X") { x \tag{Y} }"#).is_err());
}

#[test]
fn graph_and_plot_labels_expand_without_altering_quoted_artwork() {
    let p = parse(
        r#"
@math { @define("bx") { \mathbf{x} } }
@graph {
    @node(a, label: $\bx$)
    a -> b [label: $\bx$]
}
@plot {
    @label(0,1,$\bx$)
    @label(1,2,"$5")
}
"#,
    )
    .unwrap();
    let g = p.blocks[0].graph.as_ref().unwrap();
    assert_eq!(g.nodes[0].label, r"$\mathbf{x}$");
    assert_eq!(g.edges[0].label, r"$\mathbf{x}$");
    let art = &p.blocks[1].artwork.as_ref().unwrap().body;
    assert!(art.contains(r"$\mathbf{x}$") && art.contains("$5"));
}

#[test]
fn documented_example_resolves_the_declared_tag() {
    let source = include_str!("../../../docs/language.notum")
        .split_once("{#maths}\n")
        .unwrap()
        .1
        .split_once("\n~~~notum\n")
        .unwrap()
        .1
        .split_once("\n~~~\n")
        .unwrap()
        .0;
    let p = parse(source).unwrap();
    assert_eq!(p.blocks[1].note, "(M)");
    assert!(p.blocks[2].text.contains("(M)"));
}

#[test]
fn text_inside_equations_is_never_interpreted_as_a_tag() {
    let p = parse(
        r#"@equation { \text{sample data-tag=test} }
@equation(tag: "B") { \text{sample data-tag=test} }
"#,
    )
    .unwrap();
    assert_eq!(p.blocks[0].note, "(1)");
    assert_eq!(p.blocks[1].note, "(B)");
}

#[test]
fn native_shorthand_can_be_disabled_for_review() {
    assert!(
        parse(
            r"@math(shorthand: off)
@equation { \R }"
        )
        .is_err()
    );
    let doc = parse(
        r#"@math(shorthand: off)
@math { @define("R") { r } }
@equation { \R }
@math(shorthand: on)
Native $\bx$ and $\R$."#,
    )
    .unwrap();
    assert!(doc.blocks[0].text.contains(">r<"));
    assert!(doc.blocks[1].math[0].contains("bold"));
    assert!(doc.blocks[1].math[1].contains(">r<"));
}

#[test]
fn reserved_words_and_library_exports_match_the_specification() {
    use std::collections::BTreeSet;
    let paper = parse(include_str!("../../../docs/language.notum")).unwrap();
    let entries = |heading: &str| {
        let table = paper
            .blocks
            .iter()
            .filter_map(|b| b.table.as_ref())
            .find(|t| t.rows[0][0] == heading)
            .unwrap_or_else(|| panic!("missing {heading} table"));
        table
            .rows
            .iter()
            .skip(1)
            .map(|row| (row[0].as_str(), row[1].as_str()))
    };

    let mut reserved = BTreeSet::new();
    for (_, words) in entries("Initial") {
        for word in words.split(", ") {
            assert!(reserved.insert(word), "duplicate {word}");
        }
    }
    assert_eq!(reserved, notum_math_syntax::builtin_names().collect());

    let mut names = BTreeSet::new();
    for (name, exports) in entries("Library") {
        assert!(names.insert(format!("\"{name}\"")));
        let actual: Vec<_> = notum_math_expand::library_commands(name)
            .map(|(cmd, arity)| {
                if arity == 0 {
                    cmd.to_owned()
                } else {
                    format!("{cmd}/{arity}")
                }
            })
            .collect();
        assert_eq!(exports, actual.join(", "), "{name}");
    }
    let imports = notum_schema::lookup(notum_schema::Context::Math, "use")
        .unwrap()
        .option("library")
        .unwrap();
    assert_eq!(
        names,
        imports.choices().iter().map(|s| s.to_string()).collect()
    );
}

#[test]
fn notation_metadata_tracks_only_reachable_lexical_definitions_and_defaults() {
    let paper = parse_spanned(
        r"@math {
    \newcommand{\Alphabet}{X}
    \newcommand{\Hidden}{Y}
    \newcommand{\Default}[2][\Alphabet]{#1_{#2}}
}
Outer $\Default[Z]{i}$.
@columns(2) {
    @math { \newcommand{\Alphabet}{Q} }
    @equation { \Default{j} }
}
Last $\Default{k}$.",
    )
    .unwrap()
    .paper;
    let mut expansions = Vec::new();
    for block in &paper.blocks {
        for notation in block.math_sources.values() {
            let names = notation.declarations().map(|d| d.name).collect::<Vec<_>>();
            assert_eq!(names, ["Alphabet", "Default"]);
            expansions.push(notation.expand_mapped().unwrap().text.into_owned());
        }
    }
    assert_eq!(expansions, ["Z_{i}", "Q_{j}", "X_{k}"]);
}
