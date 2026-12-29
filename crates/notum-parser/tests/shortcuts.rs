use notum_diagnostics::FileId;
use notum_parser::{InlineKind, parse_spanned, parse_with_syntax};

#[test]
fn test_parse_with_syntax_shortcuts_and_includes() -> Result<(), Box<dyn std::error::Error>> {
    // -- Setup & Fixtures
    let source = "# Café {#menu}\r\n@for i in 1..3 {\r\n- ${i} [#menu]\r\n}\r\n```\r\n@include(\"example.notum\")\r\n```";

    // -- Exec
    let (tree, result) = parse_with_syntax(FileId(12), source);
    let parsed = result?;
    let expected = parse_spanned(source)?;

    // -- Check
    assert!(tree.diagnostics.is_empty());
    assert_eq!(parsed.spans, expected.spans);
    assert_eq!(parsed.paper.blocks.len(), 4);
    for (span, block) in parsed.spans.iter().zip(&parsed.paper.blocks) {
        assert_eq!(span, &block.span);
    }
    assert_eq!(parsed.paper.blocks[3].text, "@include(\"example.notum\")");

    // -- Exec & Check
    for invalid in [
        "# Café\n@include(\"example.notum\")",
        "# Café\n@if false {\n@include(\"example.notum\")\n}",
        "# Café\n@paragraph { Missing brace",
        "@paragraph(size: 12pt { Missing parenthesis }",
    ] {
        let (_, result) = parse_with_syntax(FileId(12), invalid);
        let error = result.err().ok_or("editor accepted an invalid revision")?;
        assert_eq!(Some(error), parse_spanned(invalid).err(), "{invalid}");
    }
    Ok(())
}

#[test]
fn markdown_headings_links_lists_and_original_spans() {
    let source = "# Café {#cafe}\r\n## Détails\r\n### ☕\nSee [#cafe] or [menu](https://example.org/menu).\n- Salé\n  - Doux\n- Café\n1. Read\n2. Order";
    let parsed = parse_spanned(source).unwrap();
    let blocks = &parsed.paper.blocks;
    assert_eq!(blocks[0].authored_label.as_deref(), Some("cafe"));
    assert_eq!(&source[blocks[0].span.clone()], "# Café {#cafe}");
    assert_eq!(&source[blocks[0].inlines[0].span.clone()], "Café");
    assert_eq!(blocks[2].kind, "subsubsection");
    let links = &blocks[3].inlines;
    assert_eq!(&source[links[1].span.clone()], "[#cafe]");
    assert_eq!(
        &source[links[3].span.clone()],
        "[menu](https://example.org/menu)"
    );
    assert!(
        matches!(&links[3].kind, InlineKind::External {url,label} if url=="https://example.org/menu" && label=="menu")
    );
    assert_eq!(blocks[5].item.as_ref().unwrap().depth, 1);
    assert_eq!(blocks[8].prefix, "2. ");
    for block in blocks {
        assert_eq!(
            block.line,
            Some(source[..block.span.start].matches('\n').count() + 1)
        );
        for run in &block.inlines {
            assert!(source.get(run.span.clone()).is_some());
        }
    }
}

#[test]
fn pipe_rows_support_separator_or_simple_form() {
    let source = "| Menu | Price |\n| :--- | ---: |\n| Café | 2 |\n\n| A | B |\n| 1 | 2 |";
    let parsed = parse_spanned(source).unwrap();
    assert_eq!(parsed.paper.blocks.len(), 2);
    let table = parsed.paper.blocks[0].table.as_ref().unwrap();
    assert_eq!(table.align, ["left", "right"]);
    assert_eq!(table.rows[1], ["Café", "2"]);
    assert_eq!(
        &source[parsed.paper.blocks[1].span.clone()],
        "| A | B |\n| 1 | 2 |"
    );
    assert!(parse_spanned("| A | B |\n| a |").is_err());
}

#[test]
fn code_is_literal_including_unclosed_braces_commands_and_includes() {
    let raw = r#"}{
    # Title
@include("missing.notum")
@let x = "a"
${x} \\ \\{ # [#unknown] \}
~~~ 
}"#;
    let source = format!("@columns(2) {{\n```rust\n{raw}\n```\nWrite `@ref(\"x\")` or `{{`.\n}}");
    let parsed = parse_spanned(&source).unwrap();
    assert_eq!(parsed.paper.blocks[0].text, raw);
    assert_eq!(parsed.paper.blocks[1].text, "Write @ref(\"x\") or {.");
    assert!(
        parse_spanned("```rust\nlet x = 1;")
            .unwrap_err()
            .message
            .contains("fence")
    );
    assert!(parse_spanned("~~~\n{\n~~~").is_ok());
}

#[test]
fn program_scopes_and_outline_see_shortcuts_once() {
    let source = "@outline(sections)\n# Café {#cafe}\n@for n in 1..3 {\n- ${n} [#cafe]\n}\n@let x = \"# This stays prose\"\n${x}";
    let parsed = parse_spanned(source).unwrap();
    let blocks = &parsed.paper.blocks;
    assert!(blocks[0].text.contains("Café"));
    assert_eq!(blocks[1].kind, "section");
    assert!(blocks[2].text.contains('1'));
    assert!(blocks[3].text.contains('2'));
    assert_eq!(&source[blocks[3].inlines[1].span.clone()], "[#cafe]");
    assert_eq!(blocks[4].text, "# This stays prose");
}

#[test]
fn command_escapes_and_opaque_bodies_remain_literal() {
    let source = r#"@code {
# Header
- One
1. Two
| table |
[#x]
}
@paragraph { \[#target\] }
@literal { [#y] }
"#;
    let parsed = parse_spanned(source).unwrap();
    let blocks = &parsed.paper.blocks;
    assert!(blocks[0].text.contains("# Header"));
    assert_eq!(blocks[1].text, "[#target]");
    assert_eq!(blocks[2].text, "[#y]");
    assert!(parse_spanned("[a](http://example.org)").is_err());
    assert!(parse_spanned("[a](https://a.example/\") @ref(\"x\")").is_err());
}

#[test]
fn pipe_cells_expand_values_but_never_execute_commands() {
    let source = r#"@let x = 42
| Source | Value |
| @let x = 0 | ${x} |
| // comment | } |
| @outline(sections) | \{ |
| @ref(missing) | https://example.org |
After ${x}."#;
    let parsed = parse_spanned(source).unwrap();
    let blocks = &parsed.paper.blocks;
    let table = blocks[0].table.as_ref().unwrap();
    assert_eq!(table.rows[1], ["@let x = 0", "42"]);
    assert_eq!(table.rows[2], ["// comment", "}"]);
    assert_eq!(table.rows[3], ["@outline(sections)", r"\{"]);
    assert_eq!(table.rows[4], ["@ref(missing)", "https://example.org"]);
    assert_eq!(blocks[1].text, "After 42.");
}

#[test]
fn explicit_fenced_code_preserves_options_and_original_source() {
    let raw = "@include(\"missing.notum\")\r\n@paragraph {\r\n${unknown} \\{ \\} \\\\ π  ";
    for mark in ["```", "~~~~"] {
        let code = format!(
            "@code(language: notum, frame: on, numbers: on, highlight: on, size: textSize)\r\n{mark}\r\n{raw}\r\n{mark}"
        );
        let source = format!("@let textSize = 12pt\r\n@columns(1) {{\r\n  {code}\r\nAfter.\r\n}}");
        let (tree, result) = parse_with_syntax(FileId(12), &source);
        assert!(tree.diagnostics.is_empty(), "{:?}", tree.diagnostics);
        let parsed = result.unwrap();
        assert_eq!(parsed.spans, parse_spanned(&source).unwrap().spans);
        let blocks = &parsed.paper.blocks;
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].kind, "code");
        assert_eq!(blocks[0].text, raw);
        assert_eq!(blocks[0].size_pt, Some(12.));
        let style = blocks[0].code.as_ref().unwrap();
        assert!(style.frame && style.numbers && style.highlight);
        assert_eq!(&source[blocks[0].span.clone()], code);
        assert_eq!(blocks[1].text, "After.");
    }
}

#[test]
fn explicit_fenced_code_can_omit_options_and_rejects_malformed_bodies() {
    for header in ["@code", "@code()", "@code(\n frame: on\n)"] {
        let source = format!("{header}\n  ~~~\n}}\n  ~~~");
        assert_eq!(parse_spanned(&source).unwrap().paper.blocks[0].text, "}");
    }
    for source in [
        "@code(frame: on)\n```notum\n{\n```",
        "@code\n~~~(frame: on)\n{\n~~~",
        "@code\n```~~~\n{\n```",
        "@code(escaped: off)\n~~~\n{\n~~~",
        "@code(escaped: on)\n~~~\n{\n~~~",
        "@code(language: notum)\n~~~~\n@paragraph {\n~~~",
    ] {
        let err = parse_spanned(source).unwrap_err();
        assert!(err.message.contains("fence"), "{err:?}");
        assert!(source.get(err.span).is_some());
    }
}
