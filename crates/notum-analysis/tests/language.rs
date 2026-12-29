use notum_analysis::{SymbolKind, analyze};
use notum_diagnostics::FileId;

#[test]
fn outline_uses_authored_utf8_offsets_and_ignores_literals() {
    let source = "é\n  # Intro {#start}\n~~~\n# Hidden\n~~~\n## Δ\n";
    let tree = notum_syntax::parse(FileId(0), source);
    let headings: Vec<_> = notum_analysis::authored_headings(source, &tree).collect();
    assert_eq!(
        headings,
        [
            (5, "section", "Intro {#start}"),
            (source.find("## Δ").unwrap(), "subsection", "Δ"),
        ]
    );
    assert!(analyze(source).markdown_headings(FileId(0)).eq(headings));
}

#[test]
fn unchanged_expansion_preserves_authored_tree_through_edits() {
    let original = "@code { [#literal] }\n@section(id: ok) { Café }\nSee @ref(ok). ";
    for source in [
        original,
        &original.replace("@ref(ok)", "@ref(other)"),
        original,
    ] {
        assert!(notum_parser::uses_program(source));
        assert_eq!(notum_program::expand(source).unwrap().text, source);
        let result = notum_analysis::analyze_project(source, std::path::Path::new("."));
        let tree = notum_syntax::parse(FileId(0), source);
        assert_eq!(result.trees[0].tokens, tree.tokens);
        assert_eq!(result.trees[0].commands, tree.commands);
        assert_eq!(result.diagnostics.is_empty(), source == original);
        assert_eq!(
            result.lint()[0].primary.range,
            source.len() - 1..source.len()
        );
    }
}

#[test]
fn kitchen_sync_has_no_diagnostics() {
    let a = analyze(include_str!("../../../examples/kitchen-sync.notum"));
    assert!(
        a.diagnostics.is_empty(),
        "{:#?}",
        &a.diagnostics[..a.diagnostics.len().min(4)]
    );
    assert!(a.symbols.len() > 20);
}

#[test]
fn namespaces_and_scope() {
    let source = r#"@sources { @book{clock, title={Clock}} }
@math { @define("E") { \mathbb{E} } @use("probability") \newcommand{\foo}[1]{#1} }
@data(id: sales) { Month | Orders
Jan | 42 }
@columns(1) {
@section(id: "intro") { Intro }
@draw(caption: "Plot") { @point(P, 1, 1) }
@graph(caption: "Flow") { A -> B }
See @ref("intro") and [@clock].
}"#;
    let a = analyze(source);
    for (kind, name) in [
        (SymbolKind::Citation, "clock"),
        (SymbolKind::Label, "intro"),
        (SymbolKind::Dataset, "sales"),
        (SymbolKind::Column, "Orders"),
        (SymbolKind::Point, "P"),
        (SymbolKind::Node, "B"),
        (SymbolKind::Math, "foo"),
        (SymbolKind::Math, "E"),
    ] {
        let s = a
            .symbols
            .iter()
            .find(|s| s.kind == kind && s.name == name)
            .unwrap_or_else(|| panic!("{kind:?} {name}"));
        assert_eq!(a.files.slice(&s.span), Some(name));
    }
    assert!(
        !a.visible(FileId(0), source.len())
            .any(|s| s.kind == SymbolKind::Point)
    );
}

#[test]
fn reports_multiple_exact_issues_and_edits() {
    let a = analyze("@page(A4, margin: 20mx)\n@columns(1, gpa: 5mm) {\n@sectoin { Hi }\n}");
    for (token, fix) in [("mx", "mm"), ("gpa", "gap"), ("sectoin", "section")] {
        let d = a
            .diagnostics
            .iter()
            .find(|d| a.files.slice(&d.primary) == Some(token))
            .unwrap_or_else(|| panic!("missing {token}: {:?}", a.diagnostics));
        assert_eq!(d.fixes[0].replacement, fix);
    }
}

#[test]
fn strict_and_tree_lowering_match() {
    let src = include_str!("../../../examples/kitchen-sync.notum");
    let direct = notum_parser::parse_spanned(src).unwrap();
    let (tree, lowered) = notum_parser::parse_with_syntax(FileId(0), src);
    assert!(tree.diagnostics.is_empty());
    let lowered = lowered.unwrap();
    assert_eq!(direct.spans, lowered.spans);
    assert!(format!("{direct:?}") == format!("{lowered:?}"));
}

#[test]
fn two_math_errors_keep_authored_commands() {
    let a = analyze(
        r#"@columns(1) {
@math { @define("bad") { \nonesuch } }
@equation { \bad }
More $x + \frca{1}{2}$.
}"#,
    );
    let hits: Vec<_> = a
        .diagnostics
        .iter()
        .map(|d| a.files.slice(&d.primary).unwrap())
        .collect();
    assert_eq!(hits, [r"\bad", r"\frca"]);
    assert_eq!(a.diagnostics[1].fixes[0].replacement, r"\frac");
}

#[test]
fn disabled_shorthand_explains_the_default_without_offering_a_spelling_fix() {
    let source = r#"Before $\R$.
@columns(1) {
@math(shorthand: off)
Café $\R + \bx$.
@math { @define("R") { r } }
Explicit $\R$.
@equation { \calA }
}
After $\calA$."#;
    let a = analyze(source);
    assert_eq!(a.diagnostics.len(), 3, "{:?}", a.diagnostics);
    for (issue, (cmd, expansion)) in a.diagnostics.iter().zip([
        (r"\R", r"\mathbb{R}"),
        (r"\bx", r"\bm{x}"),
        (r"\calA", r"\mathcal{A}"),
    ]) {
        assert_eq!(issue.code, "F0502");
        assert_eq!(a.files.slice(&issue.primary), Some(cmd));
        assert!(issue.fixes.is_empty(), "{issue:?}");
        let help = issue.help.as_deref().unwrap();
        assert!(help.contains(expansion));
        assert!(help.contains(&format!("@define {}()", &cmd[1..])));
    }
    assert_eq!(
        a.diagnostics[0].primary.range.start,
        source.find(r"\R +").unwrap()
    );
    let valid = source.replace("shorthand: off", "shorthand: on");
    assert!(analyze(&valid).diagnostics.is_empty());
}

#[test]
fn precise_errors_do_not_cascade() {
    let a = analyze("@page(A4, margin: 20mx)\n@columns(1) { Hi }");
    assert_eq!(a.diagnostics.len(), 1, "{:?}", a.diagnostics);
    let a = analyze("@columns(1) {\n@sect");
    assert_eq!(
        a.diagnostics.iter().filter(|d| !d.incomplete).count(),
        0,
        "{:?}",
        a.diagnostics
    );
}

#[test]
fn tracks_targets_and_related_duplicates() {
    let src = r#"@columns(1) {
See @ref("one") and @ref("onx").
@section(id: "one") { First }
@section(id: "one") { Again }
}"#;
    let a = analyze(src);
    assert_eq!(
        a.files.slice(
            a.definition_at(FileId(0), src.find("one").unwrap())
                .unwrap()
        ),
        Some("one")
    );
    let duplicate = a.diagnostics.iter().find(|d| d.code == "F0402").unwrap();
    assert_eq!(a.files.slice(&duplicate.related[0].span), Some("one"));
    let missing = a.diagnostics.iter().find(|d| d.code == "F0401").unwrap();
    assert_eq!(missing.fixes[0].replacement, "one");
}

#[test]
fn separate_data_and_geometry_scopes() {
    let src = r#"@data(id: a) { Time | Price
1 | 2 }
@columns(1) {
@chart(data: a, caption: "Prices") { @x("Time") @line("Priec") }
@draw(caption: "First") { @point(A, 1, 1) }
@draw(caption: "Second") { @line(A, (1,2)) }
}"#;
    let a = analyze(src);
    let unknown: Vec<_> = a
        .diagnostics
        .iter()
        .filter(|d| d.code == "F0401")
        .map(|d| a.files.slice(&d.primary).unwrap())
        .collect();
    assert_eq!(unknown, ["Priec", "A"], "{:?}", a.diagnostics);
}

#[test]
fn electrical_terminals_resolve_to_the_component_name_in_this_drawing() {
    let source = r#"@draw(alt: "Étude") {
    @transistor(center: (80, 40), name: Q1, type: pnp)
    @resistor((0, 40), Q1.base, name: R1, label: $R_1$)
    @gate(U1, (120, 40), type: not)
    @wire(Q1.collector, (90, 10), U1.a)
    @ground(Q1.emitter)
    @label(R1.b, "β")
    @with(stroke: 1pt) {
        @mosfet(M-2, (190, 40), type: pmos)
        @wire(U1.out, M-2.gate)
    }
    @net(start: M-2.source, name: VCC)
}"#;
    let a = analyze(source);
    assert!(a.diagnostics.is_empty(), "{:?}", a.diagnostics);
    for terminal in [
        "Q1.base",
        "Q1.collector",
        "Q1.emitter",
        "U1.a",
        "R1.b",
        "M-2.source",
    ] {
        let target = a
            .definition_at(FileId(0), source.find(terminal).unwrap() + 3)
            .unwrap();
        let name = terminal.split_once('.').unwrap().0;
        assert_eq!(a.files.slice(target), Some(name));
        assert_eq!(target.range.start, source.find(name).unwrap());
    }
    for (bad, expected) in [
        (source.replace("U1.a", "U1.b"), "U1.b"),
        (source.replace("Q1.base", "Q1.bsae"), "Q1.bsae"),
        (format!("{source}\n@draw {{ @junction(R1.a) }}"), "R1.a"),
        (source.replace("name: R1", "name: Q1"), "Q1"),
        (source.replace("name: R1", "name: a.b"), "a.b"),
        (source.replace("@gate", "@point(Q1, 0, 0)\n@gate"), "Q1"),
        (source.replace("@gate", "@net(R1.a, 3V)\n@gate"), "3V"),
        (
            source.replace("@gate", "@wire(R1.a, U1.out)\n@gate"),
            "U1.out",
        ),
    ] {
        let a = analyze(&bad);
        assert_eq!(
            a.files.slice(&a.diagnostics[0].primary),
            Some(expected),
            "{:?}",
            a.diagnostics
        );
    }
}

#[test]
fn malformed_bibliography_points_inside_the_source_block() {
    let a = analyze("@sources { @article{x, title = } }\nBody.");
    let d = a.diagnostics.iter().find(|d| d.code == "F0403").unwrap();
    assert!(d.primary.range.start >= 10 && a.files.slice(&d.primary).is_some());
}

#[test]
fn partial_reference_does_not_report_a_missing_target() {
    let a = analyze("See @ref(\"part");
    assert!(!a.diagnostics.iter().any(|d| d.code == "F0401"));
    assert!(a.diagnostics.iter().any(|d| d.incomplete));
}

#[test]
fn multiple_math_errors_keep_author_offsets_and_ignore_code() {
    let src = "𝑎 $\\oops$\n@equation { x + \\bad + \\alsoBad }\n@code { \\bad }\n@equation { \\frac{x} }\n@equation { \\other }";
    let a = analyze(src);
    let selected: Vec<_> = a
        .diagnostics
        .iter()
        .map(|d| a.files.slice(&d.primary).unwrap().trim())
        .collect();
    assert_eq!(
        selected,
        [r"\oops", r"\bad", r"\alsoBad", r"\frac{x}", r"\other"]
    );
}

#[test]
fn repeated_math_typos_have_separate_fixes() {
    let src = r"Repeated $\frca{a}{b} + \frca{b}{c}$.";
    let a = analyze(src);
    let mut repaired = src.to_owned();
    assert_eq!(a.diagnostics.len(), 2);
    for d in a.diagnostics.iter().rev() {
        let fix = &d.fixes[0];
        repaired.replace_range(fix.span.range.clone(), &fix.replacement);
    }
    assert!(analyze(&repaired).diagnostics.is_empty());
}

#[test]
fn raw_program_tree_and_generated_references_agree() {
    let source = r#"@let title = "Café"
@style(note, for: paragraph) { size: 12pt, face: italic }
@template(report, extends: article) { paragraph: note }
@page(A4, template: report)
@outline(sections)
@outline(figures)
@outline(tables)
@section(id: "hello") { ${title} }
@draw(id: "map", caption: "Map") {
    @canvas(width: 200, height: 100)
    @circle((15, 15), 8)
}
@table(id: "times", caption: "Times") {
Order | Wait
A | 4
}
See @ref("hello")."#;
    let a = analyze(source);
    assert!(a.diagnostics.is_empty(), "{:?}", a.diagnostics);
    assert!(
        a.trees[0]
            .commands
            .iter()
            .any(|c| &source[c.name.clone()] == "template")
    );
    let dest = a
        .definition_at(FileId(0), source.rfind("hello").unwrap())
        .unwrap();
    assert_eq!(a.files.slice(dest), Some("hello"));
    assert_eq!(
        a.references
            .iter()
            .filter(|r| r.kind == SymbolKind::Label && r.target.is_some())
            .count(),
        4
    );
    let bad = source.replace("${title}", "${missing}");
    let failure = analyze(&bad);
    assert_eq!(failure.diagnostics.len(), 1);
    let d = &failure.diagnostics[0];
    assert_eq!(d.code, "F0901");
    assert!(
        d.primary.range.contains(&bad.find("missing").unwrap()),
        "{d:?}"
    );
}

#[test]
fn errors_and_fixes_after_expansion_use_authored_utf8() {
    let src = "@let label = \"Français\"\n@paragraph { ${label} }\n@paragraf { Prêt }";
    let result = analyze(src);
    let d = result
        .diagnostics
        .iter()
        .find(|d| !d.fixes.is_empty())
        .unwrap();
    assert_eq!(
        result
            .files
            .slice(&d.fixes[0].span)
            .unwrap()
            .trim_start_matches('@'),
        "paragraf"
    );
    let generated = "@define card() { @paragraf { example } }\n@card()";
    let result = analyze(generated);
    assert!(!result.diagnostics.is_empty());
    assert!(
        result
            .diagnostics
            .iter()
            .all(|d| d.fixes.is_empty() && generated.get(d.primary.range.clone()).is_some())
    );
}

#[test]
fn visual_names_link_to_the_nearest_author_declaration() {
    let src = "@style(a) { color: red }\n@style(b) { size: 12pt }\n@columns(1) {\n@style(a) { color: black }\n@paragraph(style: [b, a]) { Café }\n}\n";
    let result = analyze(src);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    for (at, label) in [
        (src.find("[b").unwrap() + 1, "b"),
        (src.find("a]").unwrap(), "a"),
    ] {
        let target = result.definition_at(FileId(0), at).unwrap();
        assert_eq!(
            target.range.start,
            src.rfind(&format!("({label})")).unwrap() + 1
        );
        assert_eq!(result.files.slice(target), Some(label));
    }
}

#[test]
fn declarations_link_names_and_parents_in_authored_order() {
    let src = "@style(ink) { color: teal }\n\
               @style(for: paragraph, name: note, extends: ink) { face: italic }\n\
               @template(name: report) { paragraph: note }\n\
               @master(sheet) { columns: 2 }\n\
               @master(name: wide, extends: sheet) { gap: 4mm }\n\
               @page(template: report)\n\
               @paragraph(style: note) { Café }\n\
               @pagebreak(master: wide)\nText";
    let a = analyze(src);
    assert!(a.diagnostics.is_empty(), "{:?}", a.diagnostics);
    for name in ["ink", "note", "report", "sheet", "wide"] {
        let target = a
            .definition_at(FileId(0), src.rfind(name).unwrap())
            .unwrap();
        assert_eq!(a.files.slice(target), Some(name));
        assert_eq!(target.range.start, src.find(name).unwrap());
    }
}

#[test]
fn nested_themes_are_typed_even_for_unused_roles() {
    let src = r##"@theme(default) {
    section { size: 14pt, color: red }
    paragraph { leading: 12pt }
    draw { stroke: 1pt, line { opacity: 0.5 } }
    graph { node { shape: rounded } edge { color: gray } }
    table { header { fill: white, face: bold } cell { padding: 4pt, face: regular } }
}
@style(emphasis) { face: italic }
@style(accent) { color: "#334455" }
# Café {#cafe}
@with(style: [emphasis, accent]) {
    See [#cafe].
}
@graph {
    A -> B
}
@table {
    Item | Count
    Rice | 4
}
"##;
    let result = analyze(src);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    let named = src.replace("@style(accent)", "@style(name: accent)");
    let result = analyze(&named);
    let dest = result
        .definition_at(FileId(0), named.rfind("accent").unwrap())
        .unwrap();
    assert_eq!(result.files.slice(dest), Some("accent"));
    for (valid, bad) in [
        ("default", "latex"),
        ("0.5", "1.5"),
        ("shape: rounded", "id: target"),
        ("leading: 12pt", "leading: 76pt"),
    ] {
        let input = src.replacen(valid, bad, 1);
        let invalid = analyze(&input);
        assert!(!invalid.diagnostics.is_empty(), "{bad}");
        assert!(
            invalid
                .diagnostics
                .iter()
                .all(|d| invalid.files.slice(&d.primary).is_some())
        );
    }
}
