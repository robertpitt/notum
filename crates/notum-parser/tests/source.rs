//! Exercise the public parser without any fonts, assets or CLI.
use notum_parser::{parse, parse_spanned};

#[test]
fn spans_select_the_raw_blocks_in_utf8_source() {
    let src = concat!(
        "@page(A4)\r\n@columns(2) {\r\n",
        "  @section(id: \"first\") { Écart }\r\n",
        "  Café   et thé\r\n    à midi.  \r\n\r\n",
        "  @equation { x_{i} }\r\n}",
    );
    let parsed = parse_spanned(src).unwrap();
    let raw: Vec<_> = parsed.spans.iter().map(|r| &src[r.clone()]).collect();
    assert_eq!(
        raw,
        [
            r#"@section(id: "first") { Écart }"#,
            "Café   et thé\r\n    à midi.",
            "@equation { x_{i} }",
        ]
    );
    assert_eq!(parsed.paper.blocks.len(), raw.len());
    assert_eq!(parsed.paper.blocks[0].text, "1 Écart");
    assert_eq!(parsed.paper.blocks[1].text, "Café et thé à midi.");
    assert_eq!(parsed.paper.blocks[1].line, Some(4));
}

#[test]
fn unicode_space_runs_and_inline_boundaries_keep_the_original_offsets() {
    let src = "A\\}  \u{2003}*B*\t\r\n  **C**\u{a0}  D\r\n@section { Next }";
    let parsed = parse_spanned(src).unwrap();
    let blocks = &parsed.paper.blocks;
    assert_eq!(blocks[0].text, "A} B C D");
    assert_eq!(&src[blocks[0].inlines[4].span.clone()], "\t\r\n  ");
    assert_eq!(blocks[1].line, Some(3));
}

#[test]
fn missing_reference_points_into_the_original_multiline_paragraph() {
    let src = "Café\r\n  Été   @ref(\"missing\").";
    let err = parse_spanned(src).unwrap_err();
    assert_eq!((err.line, err.column), (2, 9));
    assert_eq!(&src[err.span.clone()], r#"@ref("missing")"#);
    assert_eq!(err.message, "unknown reference missing");
    assert_eq!(err.to_string(), "line 2: unknown reference missing");
}

#[test]
fn source_errors_are_safe_to_slice() {
    for (src, expected) in [
        ("\n  @columns(2) {\n  Hello", "@columns"),
        ("   }", "}"),
        ("  @page(A4, margin: 120mm)\nText", "@page"),
        ("@page(A4)\n  @columns(2, gap: 180mm) { Text }", "@columns"),
        ("@section { Écart [@bad!] }", "[@bad!]"),
        ("\n\t@wrong(3)", "@wrong"),
        (
            "@section { Title }\n@section(id: \"section-1\") { Again }",
            "@section",
        ),
        ("\n  ", ""),
    ] {
        let err = parse_spanned(src).unwrap_err();
        assert_eq!(&src[err.span], expected, "{src:?}");
    }
}

#[test]
fn quoted_commas_parentheses_and_inline_assets_survive_parsing() {
    let data = format!("data:image/png;base64,{}", "a".repeat(128 * 1024));
    let src = format!(
        r#"@figure("plots/(a,b).png", width: 25%) {{ Café }}
@figure("{data}") {{ Second }}"#
    );
    let paper = parse(&src).unwrap();
    assert_eq!(
        paper.blocks[0].image,
        Some(("plots/(a,b).png".into(), 0.25))
    );
    assert_eq!(paper.blocks[1].image, Some((data, 1.0)));
    assert_eq!(paper.blocks[1].text, "Figure 2. Second");
}

#[test]
fn inline_links_keep_unbreakable_labels_and_normalize_surrounding_spaces() {
    let src = r#"@sources("refs.bib")
See    @ref("a")   and [@a; @b]   café.
@section(id: "a") { Physics }
@bibliography"#;
    let parsed = parse(src).unwrap();
    let para = &parsed.blocks[0];
    assert_eq!(para.text, "See ~a~Section\u{a0}1 and {cite} café.");
    assert_eq!(para.cites[0].keys, ["a", "b"]);
}

#[test]
fn malformed_inline_markup_is_rejected_in_place() {
    for (src, token) in [
        (r#"See @ref("~")"#, "~"),
        ("@section { See [@{name}] }", "{"),
    ] {
        let err = parse_spanned(src).unwrap_err();
        assert_eq!(&src[err.span], token);
        assert_eq!(err.message, "unexpected reserved character in prose");
    }
}

#[test]
fn plain_at_signs_and_adjacent_links_keep_their_spacing() {
    let at_signs = "@".repeat(64 * 1024);
    let src = format!(
        r#"@sources("refs.bib")
@section(id: "a") {{ Écart }}
A{at_signs}   [@a]  [@b]@ref("a"),   @ref("a") [@c].
@bibliography"#
    );
    let parsed = parse(&src).unwrap();
    assert_eq!(
        parsed.blocks[1].text,
        format!("A{at_signs} {{cite}} {{cite}}~a~Section\u{a0}1, ~a~Section\u{a0}1 {{cite}}.")
    );
}

#[test]
fn page_boundaries_and_specimens_are_typed_and_spanned() {
    let source = "One.\n@pagebreak(columns: 2)\n@paragraph(size: 22.5pt, face: italic, span: all) { Two. }\n@pagebreak\nThree.";
    let parsed = parse_spanned(source).unwrap();
    let blocks = &parsed.paper.blocks;
    assert_eq!(blocks[1].new_columns, Some(2));
    assert_eq!(&source[blocks[1].span.clone()], "@pagebreak(columns: 2)");
    assert_eq!(blocks[2].size_pt, Some(22.5));
    assert_eq!(blocks[2].face, Some(notum_parser::TextFace::Italic));
    assert!(blocks[2].span_all);
    assert_eq!(blocks[3].new_columns, None);
    for invalid in [
        "@pagebreak\nOne.",
        "One.\n@pagebreak",
        "One.\n@pagebreak\n@pagebreak\nTwo.",
        "One.\n@pagebreak(columns: 7)\nTwo.",
        "@paragraph(size: 3pt) { Small }",
        "@paragraph(size: 65pt) { Big }",
        "@paragraph(size: 18fr) { Wrong unit }",
        "@paragraph(face: script) { Unknown }",
        "@paragraph(span: neither) { Unknown }",
    ] {
        assert!(parse_spanned(invalid).is_err(), "{invalid}");
    }
}

#[test]
fn page_regions_validate_effective_gaps_and_prose_controls() {
    let src = r#"@page(A4, footer: "Page {page} / {pages}")
@columns(3, gap: 4mm, balance: off) {
    One.
    @columnbreak
    @paragraph(keep_next: on, widows: 3, orphans: 4) { Two. }
    Three.
    @pagebreak(columns: 6, gap: 2mm, balance: on, header: "Index", footer: off)
    Four.
}"#;
    let paper = parse(src).unwrap();
    assert_eq!(paper.columns, 3);
    assert!(!paper.balance);
    assert_eq!(&src[paper.blocks[1].span.clone()], "@columnbreak");
    let p = &paper.blocks[2];
    assert!(p.keep_next);
    assert_eq!((p.widows, p.orphans), (Some(3), Some(4)));
    let change = paper.blocks[4].page_change.as_ref().unwrap();
    assert_eq!(change.gap_mm, Some(2.));
    assert_eq!(change.balance, Some(true));
    assert_eq!(change.header.resolve(None), Some("Index"));
    assert_eq!(change.footer.resolve(paper.running_foot.as_deref()), None);
    for invalid in [
        "@columns(7) {\nOne.\n}",
        "@columns(6, gap: 34mm) {\nOne.\n}",
        "@columns(3, balance: yes) {\nOne.\n}",
        "One.\n@columnbreak\nTwo.",
        "@columns(3) {\nOne.\n@columnbreak\n}",
        "@columns(3) {\nOne.\n@columnbreak\n@pagebreak\nTwo.\n}",
        "One.\n@pagebreak(columns: 2, gap: 80mm)\nTwo.\n@pagebreak(columns: 4)\nThree.",
        r##"@paragraph(color: "#abcdef;") { Text. }"##,
        r##"@paragraph(color: "#abô01") { Text. }"##,
        "@paragraph(space_after: 145pt) { Text. }",
        "@paragraph(widows: 0) { Text. }",
        "@paragraph(orphans: 17) { Text. }",
        "@paragraph(keep_next: yes) { Text. }",
    ] {
        assert!(parse(invalid).is_err(), "{invalid}");
    }
}
