use notum_parser::parse_spanned;
use std::path::Path;

#[test]
fn paper_colour_overrides_the_article_stylesheet() {
    let source = r##"@theme(article) { page { background: "#FAF8F3" } }
Text."##;
    let html = notum_html::export(&parse_spanned(source).unwrap(), Path::new(".")).unwrap();
    let (_, overrides) = html.split_once("background:white}").unwrap();
    assert!(overrides.contains(":root{background:#faf8f3}"));
}

#[test]
fn book_print_metrics_and_authored_paint_reach_html() {
    let input = r##"@section(face: italic, color: "#304551", size: 18pt, leading: 23pt) { Heading }
@paragraph(leading: 17pt) { Test. }
@table(caption: "Values", header_face: italic, cell_face: bold, header_fill: "#ff5500", header_color: "#ffffff", cell_color: "#666666", rules: grid) {
Name | Count
Teas | 5
}"##;
    let export = |s: &str| notum_html::export(&parse_spanned(s).unwrap(), Path::new(".")).unwrap();
    let html = export(&format!("@theme(book)\n{input}"));
    assert!(html.contains("text-indent:1.5rem"));
    assert!(html.contains(
        "font-size:18pt;line-height:23pt;color:#304551;margin-bottom:5pt;font-weight:normal;font-style:italic"
    ));
    assert!(html.contains("line-height:17pt;"));
    assert!(
        html.contains("font-weight:normal;font-style:italic;color:#ffffff;background:#ff5500;")
    );
    assert!(html.contains("font-weight:bold;color:#666666;"));
    assert!(!html.contains("#005955"));
    assert!(export(input).contains("#005955"));
    assert_eq!(export(input), export(&format!("@theme(article)\n{input}")));
}

#[test]
fn theme_selectors_paint_markdown_tables() {
    let input = r#"@theme(article) {
    table {
        header { fill: black, color: white, face: regular }
        cell { face: italic }
    }
}
| Name | Count |
| --- | --- |
| Teas | 5 |"#;
    let html = notum_html::export(&parse_spanned(input).unwrap(), Path::new(".")).unwrap();
    assert!(html.contains("font-weight:normal;color:#ffffff;background:#000000;"));
    assert!(html.contains("font-weight:normal;font-style:italic;"));
    assert!(!html.contains("<caption"));
}

#[test]
fn sized_paragraphs_keep_their_theme_leading_unless_overridden() {
    for (theme, leading) in [("article", "1.26"), ("book", "14pt")] {
        let source = format!(
            "@theme({theme})\n@paragraph(size: 20pt) {{ A }}\n@paragraph(size: 20pt, leading: 30pt) {{ B }}"
        );
        let html = notum_html::export(&parse_spanned(&source).unwrap(), Path::new(".")).unwrap();
        assert!(html.contains(&format!("font-size:20pt;line-height:{leading};")));
        assert!(html.contains("font-size:20pt;line-height:30pt;"));
    }
}
