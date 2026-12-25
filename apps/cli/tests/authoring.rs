use notum_svg::{Document, Result, language::parse_spanned};
use roxmltree::Document as Xml;
use std::path::Path;

#[test]
fn the_same_procedure_reflows_in_html_and_prints_across_columns() -> Result<()> {
    let path = Path::new(".");
    let url = "https://example.org:443/guide?q=a&b=2#setup";
    let items = (1..=30)
        .map(|i| format!("Step {i} of the procedure.\n"))
        .collect::<String>();
    let src = format!(
        r#"@page(custom, width: 140mm, height: 90mm, margin: 12mm)
@columns(2) {{
    @section {{ Protocol }}
    @subsection(id: "setup") {{ Setup }}
    See @ref("setup") or @link("{url}") {{ the longer operating procedure and complete safety guide }}.
    @list(ordered) {{
        {items}
    }}
    @list {{
        One sample
        Two samples
    }}
    @code {{
    if a < b && b > 0 {{ @unknown * $ }}
    // keep this
    }}
}}"#
    );
    let parsed = parse_spanned(&src)?;
    let html = notum_html::export(&parsed, path)?;
    assert!(html.contains(r#"<h3 id="setup" class="subsection">1.1 Setup</h3>"#));
    assert_eq!(html.matches("<li id=").count(), 32);
    assert_eq!(html.matches(r#"<ol class="items">"#).count(), 1);
    assert_eq!(html.matches(r#"<ul class="items">"#).count(), 1);
    assert!(html.contains("guide?q=a&amp;b=2#setup"));
    assert!(html.contains(
        "<code>    if a &lt; b &amp;&amp; b &gt; 0 { @unknown * $ }\n    // keep this</code>"
    ));
    let (document, report) = Document::for_output(parsed, path, true)?;
    assert!(document.pages.len() > 1);
    let mut ids = Vec::new();
    let mut columns = std::collections::BTreeSet::new();
    let mut code = String::new();
    let mut linked_rows = 0;
    for svg in &document.pages {
        let page = Xml::parse(svg)?;
        for node in page.descendants().filter(|n| n.has_attribute("data-block")) {
            if node.attribute("data-kind") == Some("ordered-item") {
                columns.insert(node.attribute("data-col").unwrap().to_owned());
                if let Some(id) = node.attribute("id") {
                    ids.push(id.to_owned());
                }
            }
            if node.attribute("data-kind") == Some("code") {
                code.push_str(node.attribute("aria-label").unwrap());
            }
            if node
                .descendants()
                .any(|n| n.has_tag_name("a") && n.attribute("href") == Some(url))
            {
                linked_rows += 1;
            }
        }
    }
    assert_eq!(columns.len(), 2);
    assert_eq!(
        ids,
        (1..=30)
            .map(|i| format!("list-1-item-{i}"))
            .collect::<Vec<_>>()
    );
    assert!(linked_rows >= 2);
    assert_eq!(
        code,
        "    if a < b && b > 0 { @unknown * $ }    // keep this"
    );
    assert!(notum_pdf::export(&document.pages, Path::new(""))?.starts_with(b"%PDF"));
    assert!(notum_pdf::export_placed(&report.pages, Path::new(""))?.starts_with(b"%PDF"));
    assert!(document.preview(1)?.starts_with(b"\x89PNG"));
    Ok(())
}
