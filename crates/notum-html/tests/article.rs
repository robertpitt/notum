use notum_html::export;
use notum_parser::parse_spanned;
use roxmltree::Document;
use std::{collections::HashSet, path::Path};

fn check_links(xml: &Document<'_>) {
    let mut ids = HashSet::new();
    for id in xml.descendants().filter_map(|n| n.attribute("id")) {
        assert!(ids.insert(id), "duplicate {id}");
    }
    for link in xml.descendants().filter(|n| n.has_tag_name("a")) {
        let target = link.attribute("href").unwrap().strip_prefix('#').unwrap();
        assert!(ids.contains(target), "missing {target}");
        assert!(link.attribute("tabindex").is_none());
    }
}

#[test]
fn semantic_order_and_navigation_survive_the_kitchen_sync_export() {
    let parsed = parse_spanned(include_str!("../../../examples/kitchen-sync.notum")).unwrap();
    let html = export(&parsed, Path::new(".")).unwrap();
    let doc = Document::parse(html.strip_prefix("<!DOCTYPE html>").unwrap()).unwrap();
    check_links(&doc);
    for (language, term) in [("ar", "4 دقائق"), ("zh-Hans", "四分钟")] {
        let line = doc
            .descendants()
            .find(|n| n.attribute("lang") == Some(language))
            .unwrap();
        assert_eq!(line.attribute("dir"), Some("auto"));
        assert!(line.text().unwrap().contains(term));
    }
    assert_eq!(
        doc.descendants()
            .filter(|n| n.has_tag_name("hr") && n.attribute("class") == Some("pagebreak"))
            .count(),
        23
    );
    let specimens: Vec<_> = doc
        .descendants()
        .filter(|n| n.is_text() && n.text() == Some("Salt, lemon & thyme"))
        .map(|n| {
            let parent = n.parent_element().unwrap();
            let paragraph = parent.ancestors().find(|a| a.has_tag_name("p")).unwrap();
            assert!(
                paragraph
                    .attribute("style")
                    .unwrap()
                    .contains("font-size:15pt")
            );
            parent.tag_name().name()
        })
        .collect();
    assert_eq!(specimens, ["p", "em", "strong"]);
    assert!(!html.contains("{cite}"));
    assert!(!html.contains("~bib-"));
    assert!(!html.contains("@book{"));
    assert!(html.contains("Café") || html.contains("café"));
    let sections: Vec<_> = doc.descendants().filter(|n| n.has_tag_name("h2")).collect();
    let topics: Vec<_> = sections.iter().filter_map(|n| n.attribute("id")).collect();
    for (i, topic) in [
        (0, "sec:type"),
        (1, "sec:system"),
        (6, "sec:math"),
        (10, "pass"),
        (11, "sec:charts"),
        (13, "sec:plots"),
        (15, "sec:graphs"),
        (18, "sec:drawing"),
        (21, "sec:scale"),
    ] {
        assert_eq!(topics[i], topic);
    }
    let linked: Vec<_> = doc
        .descendants()
        .filter(|n| n.has_tag_name("a") && n.attribute("role") == Some("doc-biblioref"))
        .collect();
    assert!(!linked.is_empty());
    assert!(
        doc.descendants()
            .any(|n| n.has_tag_name("em") && n.ancestors().any(|a| a.has_tag_name("li")))
    );
}

#[test]
fn notes_math_tables_and_untrusted_text() {
    let parsed = parse_spanned(
        r#"@title { A & B <script>alert(1)</script> }
@columns(2) {
Look at @ref("times"). Use **care** with $x_i$ and *tests*.
@footnote { A <b>note</b>. }
@table(id: "times", caption: "A & B", align: [left,right]) {
  <A> | Count
  Coffee | 4
}
@equation { x_i }
}"#,
    )
    .unwrap();
    let html = export(&parsed, Path::new(".")).unwrap();
    let doc = Document::parse(html.strip_prefix("<!DOCTYPE html>").unwrap()).unwrap();
    check_links(&doc);
    assert!(!html.contains("<script>"));
    assert!(html.contains("width=device-width"));
    assert!(html.contains("overflow-x:auto"));
    assert!(
        doc.descendants()
            .any(|n| n.attribute("tabindex") == Some("0"))
    );
    assert_eq!(
        doc.descendants().filter(|n| n.has_tag_name("math")).count(),
        2
    );
    assert_eq!(
        doc.descendants()
            .filter(|n| n.has_tag_name("th") && n.attribute("scope") == Some("col"))
            .count(),
        2
    );
    assert!(
        doc.descendants()
            .any(|n| n.attribute("role") == Some("doc-footnote"))
    );
    assert!(
        doc.descendants()
            .any(|n| n.has_tag_name("strong") && n.text() == Some("care"))
    );
}

#[test]
fn external_svg_must_validate_and_html_is_self_contained() {
    let dir = std::env::temp_dir().join(format!("notum-html-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = r#"@figure("drawing.svg", alt: "A & B") { Figure }"#;
    let parsed = parse_spanned(src).unwrap();
    let path = dir.join("drawing.svg");
    std::fs::write(&path, r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><script>alert(1)</script></svg>"#).unwrap();
    assert!(export(&parsed, &dir).is_err());
    std::fs::write(&path, r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><circle cx="4" cy="4" r="3" /></svg>"#).unwrap();
    let html = export(&parsed, &dir).unwrap();
    assert!(!html.contains("drawing.svg"));
    assert!(html.contains("data:image/svg+xml;base64,"));
    assert!(html.contains("alt=\"A &amp; B\""));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn column_breaks_preserve_reading_order_and_prose_print_hints() {
    let source = r#"@page(A4, footer: "Page {page}")
@columns(3) {
First.
@columnbreak
@paragraph(keep_next: on, widows: 3, orphans: 2, face: bold) { Second. }
Third.
}"#;
    let html = export(&parse_spanned(source).unwrap(), Path::new(".")).unwrap();
    assert!(html.find("First.").unwrap() < html.find("Second.").unwrap());
    assert!(html.find("Second.").unwrap() < html.find("Third.").unwrap());
    assert!(html.contains("break-after:avoid;widows:3;orphans:2;font-weight:bold"));
    assert!(!html.contains("Page {page}"));
}
