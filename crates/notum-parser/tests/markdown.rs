use notum_parser::{CellRun, InlineKind, parse_markdown};
use std::collections::HashSet;

#[test]
fn whole_markdown_document_uses_original_utf8_ranges_and_real_targets() {
    let source = "Café 📝\r\n=======\r\n\r\nSee [this](#next-1) and **_now_**.\r\n\r\n## Next\r\n\r\n## Next\r\n\r\n@end // literal\r\n";
    let doc = parse_markdown(source).unwrap();
    let b = &doc.paper.blocks;
    assert_eq!(b[0].text, "Café 📝");
    assert_eq!(
        &source[b[1].span.clone()],
        "See [this](#next-1) and **_now_**."
    );
    assert_eq!(b[3].id, "next-1");
    assert!(
        matches!(b[1].inlines[1].kind, InlineKind::Reference { target_node, .. } if target_node == b[3].node)
    );
    assert!(
        b[1].inlines
            .iter()
            .any(|r| r.format.bold && r.format.italic && &source[r.span.clone()] == "now")
    );
    assert_eq!(b[4].text, "@end // literal");
    let mut ids = HashSet::new();
    for (block, span) in b.iter().zip(doc.spans) {
        assert_eq!(span, block.span);
        assert!(ids.insert(block.node.0));
        for run in &block.inlines {
            assert!(source.get(run.span.clone()).is_some());
            assert!(ids.insert(run.id.0));
        }
    }
}

#[test]
fn tables_equations_and_code_fences_use_distinct_models() {
    let doc = parse_markdown(
        r#"| A | B |
|:--|--:|
|**test**|$x \lt y$|

> $$
> x^2 \gt 0
> $$

~~~math
x = y
~~~

~~~mermaid
flowchart TD
 A --> B
~~~

- [x] Done

  3. Nested
- Parent

  $$
  x \cdot y
  $$
"#,
    )
    .unwrap();
    let b = &doc.paper.blocks;
    let table = b[0].table.as_ref().unwrap();
    assert_eq!(table.align, ["left", "right"]);
    assert!(matches!(table.cells[1][1].runs[0], CellRun::Math(_)));
    assert!(b[1].display_tree.is_some() && b[2].display_tree.is_some());
    assert_eq!(b[3].kind, "code");
    assert!(b[3].text.contains("A --> B"));
    assert!(b[4].text.contains("[x] Done"));
    assert_eq!(b[5].item.as_ref().unwrap().start, 3);
    assert_eq!(b[5].item.as_ref().unwrap().depth, 1);
    assert_eq!(b[6].math.len(), 1);
}

#[test]
fn image_and_link_references_do_not_grant_filesystem_or_network_access() {
    let doc = parse_markdown(
        r#"![Here][chart]

![Away](https://example.com/image.png)

![Above](../outside.png)

[Go][site] and [bad](javascript:bad)

[chart]: ./images/chart.png
[site]: https://example.com/path
"#,
    )
    .unwrap();
    let b = &doc.paper.blocks;
    assert_eq!(b[0].image.as_ref().unwrap().0, "images/chart.png");
    assert_eq!(b[0].alt.as_deref(), Some("Here"));
    assert!(b[1..].iter().all(|block| block.image.is_none()));
    assert_eq!(b[1].text, "Away");
    assert!(matches!(b[3].inlines[0].kind, InlineKind::External { .. }));
    assert!(matches!(b[3].inlines[2].kind, InlineKind::Text(_)));
}

#[test]
fn unsupported_math_is_readable_but_resource_errors_are_reported() {
    let doc = parse_markdown(r"See $\unsupported{x}$ here.").unwrap();
    assert!(matches!(
        doc.paper.blocks[0].inlines[1].kind,
        InlineKind::Literal(_)
    ));
    assert!(parse_markdown(&format!("${}$", "x".repeat(65537))).is_err());
    assert_eq!(parse_markdown("é\u{1}").unwrap_err().span, 2..3);
}

#[test]
fn stripped_container_prefixes_preserve_original_breaks_and_utf8_locations() {
    let source = "\u{feff}> Café  \r\n>   **déjà**\r\n\r\n> café\r\n>  encore\r\n";
    let blocks = parse_markdown(source).unwrap().paper.blocks;
    assert_eq!(blocks.len(), 2);
    let first = &blocks[0];
    assert_eq!(first.text, "│ Café\ndéjà");
    assert_eq!(&source[first.span.clone()], "Café  \r\n>   **déjà**");
    assert_eq!(&source[first.inlines[1].span.clone()], "  \r\n");
    assert_eq!(&source[first.inlines[2].span.clone()], "déjà");
    assert!(first.inlines[2].format.bold);
    assert_eq!(blocks[1].line, Some(4));
    assert_eq!(blocks[1].text, "│ café  encore");
    assert_eq!(
        &source[blocks[1].inlines[0].span.clone()],
        "café\r\n>  encore"
    );
}

#[test]
fn multiline_references_bind_the_first_definition_and_keep_note_labels() {
    let source = r#"[Guide][Full Name] and [^ID].

[Full
Name]:
  <https://example.org/a?x=1&amp;y=2>
  "long
 title"
[full name]: https://other.example

[^id]: first
    second
"#;
    let blocks = parse_markdown(source).unwrap().paper.blocks;
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0].text, "Guide and [id].");
    assert!(matches!(&blocks[0].inlines[0].kind,
        InlineKind::External {url,label}
        if url == "https://example.org/a?x=1&y=2" && label == "Guide"));
    assert_eq!(blocks[1].text, "[id] first second");
}

#[test]
fn table_keeps_escaped_pipes_and_uses_header_width_for_ragged_rows() {
    let source = "Term | Notes\n:-- | --:\nA\\|B | *italic*\nMore\nMore|extra|discard\n";
    let blocks = parse_markdown(source).unwrap().paper.blocks;
    let table = blocks[0].table.as_ref().unwrap();
    assert_eq!(table.align, ["left", "right"]);
    assert_eq!(table.rows[1], ["A|B", "italic"]);
    assert!(matches!(&table.cells[1][1].runs[..], [CellRun::Emphasis(t)] if t == "italic"));
    assert_eq!(table.rows[2], ["More", ""]);
    assert_eq!(table.rows[3], ["More", "extra"]);
}

#[test]
fn nested_lists_preserve_tab_boundaries_and_unclosed_fence_spans() {
    let source = " - one\n   - two\n\t - three\n\n- ~~~\n  @include(Ω)\n";
    let blocks = parse_markdown(source).unwrap().paper.blocks;
    let depths: Vec<_> = blocks
        .iter()
        .map(|b| b.item.as_ref().unwrap().depth)
        .collect();
    assert_eq!(depths, [0, 1, 2, 0]);
    assert_eq!(blocks[2].text, "• three");
    let last = &blocks[3];
    assert_eq!(last.span.end, source.len());
    assert_eq!(last.inlines[0].span.end, last.span.end);
    assert!(matches!(&last.inlines[0].kind,InlineKind::Literal(t) if t=="@include(Ω)"));
}

#[test]
fn resource_limits_apply_before_lowering_deep_or_oversized_markdown() {
    for (source, expected) in [
        (format!("{}x", "> ".repeat(1000)), "nesting exceeds"),
        (format!("{}x", "- ".repeat(9)), "eight list levels"),
        (
            format!("{}\n{}\n", "|a".repeat(257), "|-".repeat(257)),
            "column or cell limit",
        ),
        (
            format!("a|b\n-|-\n{}", "a|b\n".repeat(32_768)),
            "column or cell limit",
        ),
    ] {
        let err = parse_markdown(&source).unwrap_err();
        assert!(err.message.contains(expected), "{err}");
        assert!(source.get(err.span).is_some());
    }
}

#[test]
fn a_tab_crossing_list_indentation_stays_in_prose_but_not_before_emphasis() {
    let source = "- café\n\tété\n\t**warm**\n\n- [x]\r\n   ✅\n";
    let blocks = parse_markdown(source).unwrap().paper.blocks;
    assert_eq!(blocks[0].text, "• café \tété warm");
    assert_eq!(&source[blocks[0].inlines[1].span.clone()], "warm");
    assert_eq!(blocks[1].text, "• [x] ✅");
    assert_eq!(&source[blocks[1].inlines[1].span.clone()], "   ✅");
}

#[test]
fn lazy_continuation_keeps_table_markers_literal() {
    let source = "> quote\na|b\n-|-\n\nOutside\n\na|b\n-|-\n";
    let blocks = parse_markdown(source).unwrap().paper.blocks;
    assert_eq!(blocks.len(), 3);
    assert_eq!(blocks[0].text, "│ quote a|b -|-");
    assert!(blocks[2].table.is_some());
}

#[test]
fn detached_setext_marker_after_a_definition_does_not_consume_the_definition() {
    // The old AST builder panicked on the second underline.
    let source = "[x]: /x\n===\nbar\n===\n";
    let blocks = parse_markdown(source).unwrap().paper.blocks;
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].kind, "title");
    assert_eq!(blocks[0].text, "=== bar");
    assert_eq!(&source[blocks[0].span.clone()], "===\nbar\n===");
}
