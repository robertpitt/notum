use notum_html::export;
use notum_parser::parse_spanned;
use std::path::Path;

#[test]
fn spanning_boxes_keep_logical_order_and_css_gutters() {
    let src = r#"@grid(widths: "20%,50%,30%", gap: 3mm) {
        @cell(span: 2) { First }
        @cell { Second }
        @for i in 1..=3 { @cell { Part ${i} } }
    }"#;
    let paper = parse_spanned(src).unwrap();
    let html = export(&paper, Path::new(".")).unwrap();
    assert!(html.contains("grid-column:span 2"));
    assert!(html.contains("minmax(0,0.35fr) minmax(0,0.35fr) minmax(0,0.3fr);gap:3mm"));
    assert_eq!(html.matches("class=\"notum-box\"").count(), 5);
    assert!(html.find("First").unwrap() < html.find("Second").unwrap());
    assert!(html.find("Second").unwrap() < html.find("Part 1").unwrap());
}
