use notum_parser::{InlineKind, parse_spanned};

#[test]
fn moving_a_subsection_rebinds_the_reference_to_the_current_node() {
    let a = r#"@subsection(id: "mix") { Mix }"#;
    let b = r#"@section(level: 2, id: "dry") { Dry }"#;
    for (first, second, n) in [(a, b, 1), (b, a, 2)] {
        let src = format!(
            "See @ref(\"mix\").\n@section {{ Preparation }}\n{first}\n{second}\n@section {{ Results }}\n@subsection {{ Scores }}"
        );
        let blocks = parse_spanned(&src).unwrap().paper.blocks;
        let mix = &blocks[1 + n];
        assert_eq!(mix.text, format!("1.{n} Mix"));
        assert_eq!(blocks[5].text, "2.1 Scores");
        assert!(matches!(&blocks[0].inlines[1].kind,
            InlineKind::Reference { target, label, target_node, custom: false }
                if target=="mix" && *target_node==mix.node && label==&format!("Section\u{a0}1.{n}")));
    }
}

#[test]
fn comments_escapes_and_code_have_independent_scopes() {
    let src = r#"// @unknown
\@section \{ \} \$ \* \~ \[\@key\] \\
// comment
@literal { @ref("x") *bold* [@missing] }
@code {
    // keep
    if x { $ @ref("unresolved") ~ * }
}
@list(ordered) {
   read
   // skip { even this
   \// print
}
@list { done }
"#;
    let blocks = parse_spanned(src).unwrap().paper.blocks;
    assert_eq!(blocks.len(), 6);
    assert_eq!(blocks[0].text, "@section { } $ * ~ [@key] \\");
    assert_eq!(blocks[1].text, r#"@ref("x") *bold* [@missing]"#);
    assert!(blocks[2].inlines.is_empty());
    assert_eq!(
        blocks[2].text,
        "    // keep\n    if x { $ @ref(\"unresolved\") ~ * }"
    );
    assert_eq!(blocks[3].text, "1. read");
    assert_eq!(blocks[4].text, "2. // print");
    assert_eq!(&src[blocks[4].span.clone()], r"\// print");
    assert_eq!(blocks[4].line, Some(12));
    assert_eq!(blocks[5].text, "• done");
}

#[test]
fn malformed_commands_and_links_select_the_offending_token() {
    for (input, expected) in [
        ("@subsection { No parent }", "@subsection"),
        ("@section(level: 3) { Unknown }", "@section"),
        ("@list(unknown) { X }", "@list"),
        ("@list { // none\n}", "@list"),
        ("@code { unclosed", "@code"),
        ("@literal { }", "@literal"),
        ("Read @link(\"https://example.org\")", "@link"),
        ("Read @link(\"https://example.org\") { }", "@link"),
        (
            "@list {\n Good\n Bad @ref(\"missing\")\n}",
            "@ref(\"missing\")",
        ),
    ] {
        let error = parse_spanned(input).unwrap_err();
        assert_eq!(&input[error.span], expected, "{input}");
    }
    for bad in [
        "javascript:alert(1)",
        "file:///tmp/a",
        "http://example.org",
        "//example.org",
        "https://",
        "https://good.org@evil.org",
        "https://bad\\evil.org",
        "https://example.org:90000",
        "https://127.1",
        "https://999.1.2.3",
        "https://invalid..org",
        "https://example.org/unsafe path",
        "https://example.org/%x",
    ] {
        let src = format!("First.\n  É @link(\"{bad}\") {{ site }}");
        let error = parse_spanned(&src).unwrap_err();
        assert_eq!((error.line, error.column), (2, 5), "{bad}: {error}");
        assert_eq!(&src[error.span], "@link");
    }
}

#[test]
fn indentation_preserves_ordinals_spans_and_local_counters() {
    let src = "@list(ordered) {\r\n  Tea\r\n      Café\r\n        Milk\r\n      // skip\r\n      Black\r\n  Juice\r\n  \tApple\r\n}";
    let blocks = parse_spanned(src).unwrap().paper.blocks;
    assert_eq!(
        blocks.iter().map(|b| b.prefix.as_str()).collect::<Vec<_>>(),
        ["1. ", "1.1. ", "1.1.1. ", "1.2. ", "2. ", "2.1. "]
    );
    assert_eq!(
        blocks
            .iter()
            .map(|b| b.item.as_ref().unwrap().depth)
            .collect::<Vec<_>>(),
        [0, 1, 2, 1, 0, 1]
    );
    assert_eq!(&src[blocks[1].span.clone()], "Café");
    assert_eq!(blocks[3].line, Some(6));
    assert_eq!(blocks[5].id, "list-1-item-6");
    let err = parse_spanned("@list {\nA\n    B\n  C\n}").unwrap_err();
    assert_eq!(err.line, 4);
    assert!(err.message.contains("indentation"));
    let deep = (0..9)
        .map(|n| format!("{}Item\n", " ".repeat(n)))
        .collect::<String>();
    let err = parse_spanned(&format!("@list {{\n{deep}}}")).unwrap_err();
    assert_eq!(err.line, 10);
    assert!(err.message.contains("eight levels"));
}
