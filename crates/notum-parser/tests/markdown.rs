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
