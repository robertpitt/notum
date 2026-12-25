use notum_parser::{InlineKind, parse_spanned, parse_with_syntax};
use std::collections::HashSet;

#[test]
fn book_headings_restart_local_counters_but_preserve_global_labels() {
    let source = r#"@section { Preface }
@chapter { One }
@section { Main }
@subsection { Sub }
@section(level: 3) { Detail }
@chapter { Two }
@section { More }
@appendix(id: "a") { Notes }
@section { Proofs }
@appendix { Tables }
@section { Values }
See @ref("a") and @ref("section-5")."#;
    let blocks = parse_spanned(source).unwrap().paper.blocks;
    for (i, prefix) in [
        "1",
        "Chapter 1",
        "1.1",
        "1.1.1",
        "1.1.1.1",
        "Chapter 2",
        "2.1",
        "Appendix A",
        "A.1",
        "Appendix B",
        "B.1",
    ]
    .iter()
    .enumerate()
    {
        assert_eq!(blocks[i].prefix.trim(), *prefix);
    }
    assert_eq!(
        blocks.last().unwrap().text,
        "See Appendix A and Section B.1."
    );
    let source = "@appendix { Data }\n".repeat(27);
    assert_eq!(
        parse_spanned(&source).unwrap().paper.blocks[26].prefix,
        "Appendix AA "
    );
}

#[test]
fn index_preserves_unique_ids_and_maps_each_target_to_its_own_source() {
    let source = r#"@entry("Rice", target: "notes")
@entry("rice", target: "intro")
@entry("Rice", target: "notes")
@entry("Apples", target: "intro")
@chapter(id: "intro") { First }
@appendix(id: "notes") { Last }
@index"#;
    let parsed = parse_spanned(source).unwrap();
    let (_, recovered) = parse_with_syntax(notum_diagnostics::FileId(0), source);
    assert_eq!(parsed.spans, recovered.unwrap().spans);
    let blocks = parsed.paper.blocks;
    assert_eq!(blocks.len(), 5);
    assert_eq!(blocks[3].text, "Apples Chapter 1");
    assert_eq!(blocks[4].text, "Rice Chapter 1, Appendix A");
    let mut ids = HashSet::new();
    for b in blocks {
        assert!(ids.insert(b.node.0));
        for run in b.inlines {
            assert!(ids.insert(run.id.0));
            if let InlineKind::Reference { target, .. } = run.kind {
                let original = &source[run.span];
                assert!(original.starts_with("@entry("));
                assert!(original.ends_with(&format!(r#"target: "{target}")"#)));
            }
        }
    }
}

#[test]
fn invalid_book_structure_is_diagnosed() {
    for (source, expected) in [
        (
            "@section { One }\n@chapter { Book }\n@subsection { Missing }",
            "preceding @section",
        ),
        (
            "@chapter(id: \"a\") { One }\n@appendix(id: \"a\") { Two }",
            "duplicate label",
        ),
        ("@entry(\"Rice\")\n@index", "requires a target"),
        ("@entry(\"Rice\", target: \"x\")", "following @index"),
        (
            "@entry(\"Rice\", target: \"x\")\n@index",
            "defined before @index",
        ),
        ("@index", "preceding @entry"),
        (
            "@chapter(id: \"a\") { One }\n@entry(\"Rice\", target: \"a\")\n@index\n@entry(\"Rice\", target: \"a\")",
            "precede @index",
        ),
    ] {
        let err = parse_spanned(source).unwrap_err();
        assert!(err.message.contains(expected), "{err}");
    }
}
