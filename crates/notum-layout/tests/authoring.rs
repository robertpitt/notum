use notum_layout::typeset_mapped;
use notum_parser::parse_spanned;
use roxmltree::Document;
use std::path::Path;

#[test]
fn wrapped_code_and_list_locations_point_back_to_the_right_utf8_bytes() {
    let example = "éclair_".repeat(30);
    let src = format!(
        "@page(custom, width: 95mm, height: 160mm, margin: 15mm)\r\n@list {{\r\n    Prepare\r\n    Mix ingredients\r\n}}\r\n@code {{\r\n    {example}\r\n\r\n\t@ref(\"x\")\r\n}}"
    );
    let paper = parse_spanned(&src).unwrap().paper;
    let mut locations = Vec::new();
    let pages = typeset_mapped(
        paper,
        Path::new("."),
        Path::new(""),
        None,
        None,
        Some((&src, &mut locations)),
    )
    .unwrap();
    let mut fragments = Vec::new();
    for page in &pages {
        let xml = Document::parse(page).unwrap();
        for group in xml
            .descendants()
            .filter(|n| n.attribute("data-kind") == Some("code"))
        {
            let token = group
                .descendants()
                .find_map(|n| n.attribute("data-logical"))
                .unwrap();
            fragments.push(token.to_owned());
        }
    }
    assert!(fragments.len() > 4);
    assert_eq!(fragments.concat(), format!("    {example}\t@ref(\"x\")"));
    assert_eq!(&src[locations[0].span.clone()], "Prepare");
    assert_eq!(&src[locations[1].span.clone()], "Mix ingredients");
    assert_eq!(locations.len(), fragments.len() + 2);
    for (loc, text) in locations[2..].iter().zip(fragments) {
        assert_eq!(src[loc.span.clone()], text);
        assert!(loc.x + loc.width <= 1.);
    }
}

#[test]
fn wrapped_link_rows_have_distinct_editor_ranges() {
    let src = r#"@page(custom, width: 75mm, height: 160mm, margin: 15mm)
@link("https://example.org/guide") { one two three four five six seven eight nine ten eleven twelve }."#;
    let paper = parse_spanned(src).unwrap().paper;
    let mut locations = Vec::new();
    typeset_mapped(
        paper,
        Path::new("."),
        Path::new(""),
        None,
        None,
        Some((src, &mut locations)),
    )
    .unwrap();
    assert!(locations.len() >= 2);
    let first = &src[locations[0].span.clone()];
    let last = &src[locations.last().unwrap().span.clone()];
    assert!(first.starts_with("@link(") && first.contains("one"));
    assert!(last.ends_with("twelve }."));
    assert!(
        locations
            .windows(2)
            .all(|rows| rows[0].span.end < rows[1].span.start)
    );
}
