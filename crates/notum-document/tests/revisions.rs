use notum_document::{Revision, SourceKind, language};
use std::{path::Path, sync::Arc};

fn check(revision: &Revision) {
    let source = revision.source();
    let clean = match revision.kind() {
        SourceKind::Notum => language::parse_spanned(source),
        SourceKind::Markdown => language::parse_markdown(source),
    };
    // Compare all fields, including generated IDs, inline spans and physical lines.
    let actual = format!("{:?}", revision.parse());
    let expected = format!("{clean:?}");
    assert_eq!(actual, expected, "{source:?} {:?}", revision.kind());
}

#[test]
fn insert_delete_edit_and_undo() {
    for kind in [SourceKind::Notum, SourceKind::Markdown] {
        let start = "One.\n\nCafé two.\n\nThree.\n";
        let mut revision = Revision::new(start.into(), kind);
        check(&revision);
        let root = revision.parse().as_ref().unwrap();
        assert!(Arc::ptr_eq(
            root,
            &revision.resolve(Path::new(".")).unwrap().1
        ));
        for text in [
            "One.\n\nCaffè!\n\nThree.\n",
            "One.\n\nCaffè!\n\nNew.\n\nThree.\n",
            "One.\n\nThree.\n",
            "\n\nAdded.\n\nOne.\n\nThree.",
            start,
        ] {
            revision = revision.revise(text.into());
            check(&revision);
            assert!(
                revision.reused_blocks() > 0,
                "{kind:?} {text} {:?}",
                revision.parse().as_ref().unwrap().spans
            );
        }
    }
}

#[test]
fn nonlocal_edits_and_invalid_input_use_the_full_grammar() {
    for kind in [SourceKind::Notum, SourceKind::Markdown] {
        let plain = Revision::new("One.\n\nTwo.\n\nThree.".into(), kind);
        check(&plain);
        for edit in [
            "@section { Change }",
            "Two **bold**.",
            "Three\ncontinued",
            "@section {",
            "# Text",
            "![Alt](file.png)",
            "Two\0",
            "Two\r\n",
            "~~~\n@foo\n~~~",
            "[a]: ref",
            "More $x$",
        ] {
            let revised = plain.revise(format!("One.\n\n{edit}\n\nThree."));
            check(&revised);
            assert_eq!(revised.reused_blocks(), 0, "{edit:?}");
            check(&revised.revise(plain.source().into()));
        }
    }
}

#[test]
fn command_boundaries_use_the_same_strict_grammar_as_one_shot_builds() {
    for source in [
        "One.\n@pagebreak2\nLast.",
        "@section_1 { Name }",
        "@section(id: \"two\",) { Two }",
        "@section(id: \"a:b\") { Name }",
        "@section(id: [a,b]) { Name }",
    ] {
        check(&Revision::new(source.into(), SourceKind::Notum));
    }
}

#[test]
fn exact_hits_are_shared_but_grammar_switches_are_distinct() {
    let text = "One.\n@pagebreak\nTwo.";
    let a = Revision::update(None, text, SourceKind::Notum);
    let b = Revision::update(Some(&a), text, SourceKind::Notum);
    assert!(Arc::ptr_eq(&a, &b));
    let md = Revision::update(Some(&b), text, SourceKind::Markdown);
    assert!(md.tree().is_none());
    assert_ne!(
        a.parse().as_ref().unwrap().spans,
        md.parse().as_ref().unwrap().spans
    );
}
