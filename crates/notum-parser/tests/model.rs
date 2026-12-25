use notum_parser::{InlineKind, parse, parse_spanned};
use std::collections::HashSet;

#[test]
fn authored_ranges_and_ids_survive_a_new_revision() {
    for prefix in ["", "Café révisé.\r\n\r\n"] {
        let src = format!(
            "@sources(\"x.bib\")\r\n{prefix}**Écart** et *temps*. [@one;  \r\n  @two] @ref(\"eq:x\").\r\n@equation(id: \"eq:x\", tag: \"A\") {{ x }}\r\n@bibliography"
        );
        let parsed = parse_spanned(&src).unwrap();
        let blocks = &parsed.paper.blocks;
        let mut ids = HashSet::new();
        for (block, span) in blocks.iter().zip(parsed.spans) {
            assert!(ids.insert(block.node));
            assert_eq!(block.span, span);
            for run in &block.inlines {
                assert!(ids.insert(run.id));
                assert!(src.get(run.span.clone()).is_some());
            }
        }
        let para = &blocks[blocks.len() - 3];
        let equation = &blocks[blocks.len() - 2];
        assert_eq!(equation.authored_label.as_deref(), Some("eq:x"));
        assert!(matches!(&para.inlines[0].kind, InlineKind::Strong(text) if text=="Écart"));
        assert!(matches!(&para.inlines[2].kind, InlineKind::Emphasis(text) if text=="temps"));
        assert!(para.inlines.iter().any(|i| matches!(&i.kind, InlineKind::Reference{target, label, ..} if target=="eq:x" && label=="Equation\u{a0}(A)")));
        assert_eq!(
            para.text,
            "Écart et temps. [@one;  \r\n  @two] Equation\u{a0}(A)."
        );
        let cite = &para.cites[0];
        assert!(
            para.inlines
                .iter()
                .any(|i| i.id == cite.occurrence && matches!(i.kind, InlineKind::Citation(0)))
        );
        let spellings: Vec<_> = cite.targets.iter().map(|k| &src[k.span.clone()]).collect();
        assert_eq!(spellings, ["one", "two"]);
        assert_eq!(cite.targets[1].column, 4);
    }
}

#[test]
fn article_features_lower_into_consumer_fields() {
    let src = r#"@page(A4, grid: 12.6pt, template: article, dropcap: 2, hyphenate: en-us, header: "Tests")
@columns(2) {
See @ref("pairs") and $\frac{x_i}{2}$, then $q$.
@footnote { A note. }
@table(id: "pairs", caption: "Times", align: "left,right") {
  Pair | Wait
  A | 5
  B | 6
}
@figure("chart.svg", alt: "Wait times", span: all) { Times }
}"#;
    let paper = parse(src).unwrap();
    assert_eq!(paper.grid_pt, Some(12.6));
    assert!(paper.hyphenate);
    assert_eq!(paper.dropcap, Some(2));
    assert_eq!(paper.running_head.as_deref(), Some("Tests"));
    assert_eq!(paper.blocks[0].math.len(), 2);
    assert!(paper.blocks[0].math[0].contains("<mfrac"));
    assert!(paper.blocks[0].text.contains("~math:0~,"));
    assert_eq!(paper.blocks[1].note, "1");
    let table = paper.blocks[2].table.as_ref().unwrap();
    assert_eq!(table.rows.len(), 3);
    assert_eq!(table.rows[0], ["Pair", "Wait"]);
    assert_eq!(table.align, ["left", "right"]);
    assert_eq!(paper.blocks[2].text, "Table 1. Times");
    assert!(paper.blocks[3].span_all);
    assert_eq!(paper.blocks[3].alt.as_deref(), Some("Wait times"));
}

#[test]
fn rejects_unsupported_layout_and_math_at_the_input() {
    for src in [
        "@page(A4, dropcap: 4)\nA",
        "@page(A4, hyphenate: unknown)\nA",
        "@page(A4, grid: 0pt)\nA",
        "@page(A4, template: unknown)\nA",
        "@table(caption: \"Bad\") { A | B\n1 }",
        "@table(caption: \"Bad\", align: \"left\") { A | B\n1 | 2 }",
        "@footnote { No owner }",
        "@figure(\"../x.svg\") { Bad }",
        "A $x_1",
        "A $\\unsupported{x}$",
    ] {
        assert!(parse(src).is_err(), "{src}");
    }
}

#[test]
fn kitchen_sync_compatibility_matches_typed_runs_in_both_line_endings() {
    use std::fmt::Write;
    let source = include_str!("../../../examples/kitchen-sync.notum");
    for src in [source.to_owned(), source.replace('\n', "\r\n")] {
        let parsed = parse_spanned(&src).unwrap();
        let legacy = parse(&src).unwrap();
        assert_eq!(legacy.blocks.len(), parsed.paper.blocks.len());
        for (b, old) in parsed.paper.blocks.iter().zip(legacy.blocks) {
            assert_eq!(b.id, old.id);
            if b.inlines.is_empty() {
                assert_eq!(b.text, old.text);
                continue;
            }
            let mut text = b.prefix.clone();
            let mut cursor = b.inlines[0].span.start;
            for run in &b.inlines {
                // Linked entries are generated as a unit. Each run maps
                // to the entire authored directive.
                let outline = &src[run.span.clone()] == "@outline(tables)";
                if outline {
                    assert_eq!(run.span, b.span);
                } else if b.kind == "index-entry" {
                    // Grouped references can refer to disjoint declarations
                    // in either source order. Generated commas have no bytes.
                    assert_eq!(&src[b.span.clone()], "@index");
                    match &run.kind {
                        InlineKind::Reference { target, .. } => assert_eq!(
                            &src[run.span.clone()],
                            format!(r#"@entry("{}", target: {target})"#, b.prefix.trim_end())
                        ),
                        InlineKind::Text(s) => {
                            assert_eq!(s, ", ");
                            assert!(run.span.is_empty());
                            assert!(src[run.span.start..].starts_with("@entry("));
                        }
                        _ => panic!("unexpected index run"),
                    }
                } else {
                    assert_eq!(cursor, run.span.start);
                }
                cursor = run.span.end;
                let spelling = &src[run.span.clone()];
                match &run.kind {
                    InlineKind::Text(value) | InlineKind::Literal(value) => text.push_str(value),
                    InlineKind::Strong(value) => write!(text, "**{value}**").unwrap(),
                    InlineKind::Emphasis(value) => write!(text, "*{value}*").unwrap(),
                    InlineKind::Reference { target, label, .. } => {
                        if outline {
                            assert!(matches!(target.as_str(), "tab:summary" | "tab:times"));
                        } else if spelling.starts_with("@band(") {
                            // The component creates the return link. Its source
                            // is the invocation on this page, not the definition.
                            assert_eq!(run.span, b.span);
                            assert_eq!(target, "sec:type");
                            assert_eq!(label, "KITCHEN SYNC");
                        } else {
                            assert!(spelling.contains(target), "{spelling} -> {target}");
                        }
                        write!(text, "~{target}~{label}").unwrap();
                    }
                    InlineKind::External { label, .. } => text.push_str(label),
                    InlineKind::Footnote(_) => assert!(spelling.starts_with("@footnote")),
                    InlineKind::Citation(i) => {
                        assert_eq!(run.id, b.cites[*i].occurrence);
                        assert!(spelling.starts_with("[@"));
                        text.push_str("{cite}");
                    }
                    InlineKind::Math(i) => {
                        assert!(spelling.starts_with('$') && b.math[*i].starts_with("<math "));
                        write!(text, "~math:{i}~").unwrap();
                    }
                }
            }
            assert_eq!(text, old.text, "{}", b.id);
            assert!(!b.text.contains('~') && !b.text.contains("{cite}"));
        }
    }
}

#[test]
fn grouped_formulas_and_substitutions_can_share_a_paragraph() {
    let source = r#"@let n = 3
@paragraph { ${n} trials for $y$, ${x}_{i}$ and ${\text{score}} \uparrow$. }"#;
    let parsed = parse_spanned(source).unwrap();
    assert_eq!(parsed.paper.blocks[0].math.len(), 3);
    assert!(parsed.paper.blocks[0].text.starts_with("3 trials"));
    for bad in [
        "@if false {\n@include(\"x.notum\")\n}",
        "@let name = \"test\"\n@include(\"${name}.notum\")",
    ] {
        let err = parse_spanned(bad).unwrap_err();
        assert_ne!(err.message, notum_parser::INCLUDE_DIRECTIVE);
        assert!(bad[err.span].contains("@include"));
    }
}

#[test]
fn statement_sequences_reset_across_sections_and_divisions() {
    let source = r#"@section { First }
@theorem(name: "Lemma", numbering: section, counter: results) { One. }
@theorem(name: "Claim", numbering: section, counter: results, tag: "A") { Two. }
@theorem(name: "Lemma", numbering: section, counter: results) { Three. }
@section { Second }
@theorem(name: "Lemma", numbering: section, counter: results) { Four. }
@appendix { End }
@theorem(name: "Fact", numbering: division, id: fact, title: "Proof sketch") { Five. }
@theorem(name: "Fact", numbering: off) { See @ref(fact). }"#;
    let parsed = parse_spanned(source).unwrap();
    let blocks = &parsed.paper.blocks;
    let prefixes = blocks
        .iter()
        .filter(|b| b.kind == "theorem")
        .map(|b| b.prefix.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        prefixes,
        [
            "Lemma 1.1. ",
            "Claim A. ",
            "Lemma 1.3. ",
            "Lemma 2.1. ",
            "Fact A.1 (Proof sketch). ",
            "Fact. "
        ]
    );
    let last = blocks.last().unwrap();
    assert!(last.text.contains("Fact A.1"));
    assert!(source[last.span.clone()].contains("@ref(fact)"));
}

#[test]
fn invalid_paper_and_display_options_fail_at_the_source() {
    for input in [
        "@page(margin_x: 106mm)\nTest.",
        "@page(margin_y: 149mm)\nTest.",
        "@page(header: off, header_left: off)\nTest.",
        "@page(font: ../bad)\nTest.",
        "@page(link_color: bad)\nTest.",
        "@equation(tag_size: 5pt) { x }",
        "@equation(space_before: 145pt) { x }",
        "@theorem(numbering: section) { No section. }",
        "@theorem(numbering: off, tag: \"X\") { Wrong. }",
    ] {
        assert!(parse_spanned(input).is_err(), "{input}");
    }
}
