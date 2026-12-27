use notum_parser::{InlineKind, StatementNumbering, parse_spanned};

#[test]
fn statement_metadata_preserves_numeric_tags_and_titles_separately() {
    let source = r#"# Results
@theorem(name: "Lemma", title: "Bound (A)", counter: claim, numbering: section, tag: "1") { $x > 0$ }
@theorem { Conclusion. }"#;
    let b = parse_spanned(source).unwrap().paper.blocks;
    assert!(b[0].statement.is_none());
    let lemma = b[1].statement.as_ref().unwrap();
    assert_eq!(lemma.name, "Lemma");
    assert_eq!(lemma.title.as_deref(), Some("Bound (A)"));
    assert_eq!(lemma.counter, "claim");
    assert_eq!(lemma.numbering, StatementNumbering::Section);
    assert_eq!(lemma.tag.as_deref(), Some("1"));
    assert_eq!(b[1].prefix, "Lemma 1 (Bound (A)). ");
    let theorem = b[2].statement.as_ref().unwrap();
    assert_eq!(theorem.counter, "Theorem");
    assert_eq!(theorem.numbering, StatementNumbering::Document);
    assert_eq!(theorem.tag, None);
}

#[test]
fn nested_heading_counters_reset_when_a_parent_changes() {
    let source = r#"See @ref("sampling").
@section { First }
@subsection { Methods }
@section(level: 3) { Design }
@subsubsection(id: "sampling") { Sampling }
@subsection { Results }
@subsubsection { Analysis }
@section { Next }
@subsection { Context }
@subsubsection { Literature }"#;
    let blocks = parse_spanned(source).unwrap().paper.blocks;
    for (index, text) in [
        (3, "1.1.1 Design"),
        (4, "1.1.2 Sampling"),
        (6, "1.2.1 Analysis"),
        (9, "2.1.1 Literature"),
    ] {
        assert_eq!(blocks[index].text, text);
    }
    assert!(matches!(&blocks[0].inlines[1].kind,
        InlineKind::Reference { target, label, target_node, custom: false }
            if target=="sampling" && *target_node == blocks[4].node && label=="Section\u{a0}1.1.2"));
}

#[test]
fn reject_missing_parents_unsupported_depth_and_duplicate_statement_labels() {
    for (src, expected) in [
        (
            "@section { First }\n@subsection { Part }\n@section { Next }\n@subsubsection { No parent }",
            "preceding @subsection",
        ),
        ("@section(level: 4) { Deep }", "heading level"),
        (
            "@theorem(id: \"a\") { First }\n@proof(id: \"a\") { Second }",
            "duplicate label",
        ),
        ("@proof { By @ref(\"missing\"). }", "unknown reference"),
    ] {
        let err = parse_spanned(src).unwrap_err();
        assert!(err.message.contains(expected), "{err}");
    }
}

#[test]
fn labels_rebind_to_statements_after_reordering() {
    let bound = r#"@theorem(id: "bound") { $x > 0$. }"#;
    let other = r#"@theorem { Other. }"#;
    for (first, second, n) in [(bound, other, 1), (other, bound, 2)] {
        let src = format!(
            "See @ref(\"proof\").\n{first}\n{second}\n@proof(id: \"proof\") {{ By @ref(\"bound\"). }}"
        );
        let b = parse_spanned(&src).unwrap().paper.blocks;
        assert_eq!(b[n].prefix, format!("Theorem {n}. "));
        assert_eq!(b[3].prefix, "Proof 1. ");
        assert_eq!(&src[b[n].span.clone()], bound);
        assert!(matches!(&b[3].inlines[1].kind,
            InlineKind::Reference {target_node,label,..} if *target_node == b[n].node && label==&format!("Theorem\u{a0}{n}")));
    }
}
