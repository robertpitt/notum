use std::path::Path;
fn html(src: &str) -> String {
    notum_html::export(&notum_parser::parse_spanned(src).unwrap(), Path::new(".")).unwrap()
}

#[test]
fn compound_emphasis_keeps_semantics() {
    let page = html(
        "# Price list\n**Read *this* [first](https://example.org) or [the list](#price-list) with $x$**.\n\n*The **other** way* and ***both***.",
    );
    assert!(page.contains(r##"<strong>Read <em>this</em> <a href="https://example.org">first</a> or <a href="#section-1">the list</a> with <math"##));
    assert!(page.contains("</math></strong>."));
    assert!(
        page.contains("<em>The <strong>other</strong> way</em> and <strong><em>both</em></strong>")
    );
}

#[test]
fn mixed_lists_are_nested_and_closed_at_the_correct_depth() {
    let page = html("- One\n  3. A\n    - B\n  4. C\n- Two\n  1. D\n\nAfter.");
    let page = page.replace('\n', "");
    assert!(page.contains(r#"One<ol class="items" start="3"><li"#));
    assert!(page.contains("B</li></ul></li>"));
    assert!(page.contains("C</li></ol></li>"));
    assert!(page.contains("D</li></ol></li></ul>"));
}

#[test]
fn upgrade_a_pipe_table_without_rewriting_rows() {
    let body = "| Product | Price |\n| --- | ---: |\n| **Tea** | $5 |\n| *Coffee* | $x$ |\n| Cake | $10 |\n| Guests | ${n} |";
    for table in [
        body.to_string(),
        format!("@table(caption: \"Menu\") {{\n{body}\n}}"),
    ] {
        let page = html(&format!("@let n = 4\n{table}"));
        assert!(page.contains("<strong>Tea</strong>"));
        assert!(page.contains("<em>Coffee</em>"));
        assert!(page.contains("<math "));
        for value in ["$5", "$10", "4"] {
            assert!(page.contains(&format!("class=\"right\">{value}</td>")));
        }
        assert!(!page.contains("---"));
    }
}

#[test]
fn framed_code_copies_as_its_source() {
    let source = "@box { A < B }\n\nEnd";
    let plain = html(&format!("~~~notum\n{source}\n~~~"));
    assert!(plain.contains("><code>@box { A &lt; B }\n\nEnd</code></pre>"));
    assert!(!plain.contains("listing"));
    let page = html(&format!(
        "@theme(default) {{ code {{ frame: on, numbers: on, highlight: on, border: blue }} }}\n~~~notum\n{source}\n~~~"
    ));
    let at = page.find("<pre id").unwrap();
    let end = page.find("</pre>").unwrap() + 6;
    let block = roxmltree::Document::parse(&page[at..end]).unwrap();
    assert_eq!(
        block.root_element().attribute("class"),
        Some("listing framed numbered")
    );
    let text: String = block
        .descendants()
        .filter_map(|n| n.is_text().then(|| n.text()).flatten())
        .collect();
    assert_eq!(text, format!("{source}\n"));
    assert!(
        page.contains(r#"<span style="color:#6228b1">@box</span>"#)
            || page.contains("color:#6228b1")
    );
}
