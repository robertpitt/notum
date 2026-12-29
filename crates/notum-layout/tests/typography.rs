use notum_layout::typeset;
use notum_parser::parse_spanned;
use roxmltree::Document;
use std::path::Path;

fn compile(src: &str) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    typeset(parse_spanned(src)?.paper, Path::new("."), Path::new(""))
}

#[test]
fn first_and_last_bold_terms_follow_page_breaks_after_edits() {
    for height in [95, 147] {
        let mut source = format!(
            r#"@page(custom, width: 170mm, height: {height}mm, margin: 15mm, header: "Service", headwords: auto, grid: 12.6pt, tab: "S", side_note: "Draft")
@columns(2) {{
"#
        );
        for i in 1..=80 {
            source.push_str(&format!(
                "**Dish{i}** Here is an **unrelated** remark about plating the order.\n\n"
            ));
        }
        source.push('}');
        let pages = compile(&source).unwrap();
        assert!(pages.len() >= 3);
        let mut seen = 0;
        for svg in pages {
            let xml = Document::parse(&svg).unwrap();
            let headwords = xml
                .descendants()
                .filter(|node| node.attribute("data-role") == Some("running-headwords"))
                .collect::<Vec<_>>();
            assert_eq!(headwords.len(), 1);
            let terms = xml
                .descendants()
                .filter(|node| node.attribute("data-kind") == Some("p"))
                .filter_map(|node| node.attribute("aria-label")?.split_whitespace().next())
                .filter(|word| word.starts_with("Dish"))
                .collect::<Vec<_>>();
            let expected = if terms.len() == 1 {
                terms[0].to_string()
            } else {
                format!("{} – {}", terms[0], terms.last().unwrap())
            };
            assert_eq!(headwords[0].attribute("aria-label").unwrap(), expected);
            assert!(
                svg.contains("running-header")
                    && svg.contains("sidenote")
                    && svg.contains("data-kind=\"tab\"")
            );
            seen += terms.len();
        }
        assert_eq!(seen, 80);
    }
}

#[test]
fn missing_terms_and_colliding_headers() {
    let clean = compile("@page(A4, headwords: auto)\nA **term** in the middle.").unwrap();
    assert!(!clean[0].contains("running-headwords"));
    let singleton = compile("@page(A4, headwords: auto)\n**Écart** Difference.").unwrap();
    assert!(singleton[0].contains(r#"data-role="running-headwords" aria-label="Écart""#));
    let collision = compile(r#"@page(custom, width: 65mm, height: 150mm, margin: 15mm, header: "Definitions", headwords: auto)
**Headword** A definition."#).unwrap_err();
    assert!(
        collision.to_string().contains("running headwords"),
        "{collision}"
    );
}

#[test]
fn alternate_faces_and_ligature_setting_reach_visible_glyphs() {
    let mut counts = Vec::new();
    for ligatures in [0, 1] {
        let source = format!(
            r#"@page(A4, face: bold, byline_face: italic, features: {{liga: {ligatures}}})
@author {{ Ada }}
office"#
        );
        let pages = compile(&source).unwrap();
        let xml = Document::parse(&pages[0]).unwrap();
        for (kind, face) in [("byline", "#f2-"), ("p", "#f1-")] {
            let line = xml
                .descendants()
                .find(|n| n.attribute("data-kind") == Some(kind))
                .unwrap();
            let glyphs = line
                .descendants()
                .filter_map(|n| n.attribute("href"))
                .collect::<Vec<_>>();
            assert!(!glyphs.is_empty() && glyphs.iter().all(|id| id.starts_with(face)));
            if kind == "p" {
                assert_eq!(line.attribute("aria-label"), Some("office"));
                counts.push(glyphs.len());
            }
        }
    }
    assert_eq!(counts[0], 6);
    assert!(counts[1] < counts[0]);
}

#[test]
fn optical_hanging_preserves_line_breaks_and_shifts_only_the_ink() {
    let text = "“Wait,” said the cook, as the last plate went out. ".repeat(10);
    let source =
        format!("@page(A4, template: article-v1, optical: on)\n@columns(2) {{\n{text}\n}}");
    let pages = compile(&source).unwrap();
    let plain = compile(&source.replace("optical: on", "optical: off")).unwrap();
    let lines = |svg: &str| {
        Document::parse(svg)
            .unwrap()
            .descendants()
            .filter(|n| n.attribute("data-kind") == Some("p"))
            .map(|n| n.attribute("aria-label").unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(lines(&pages[0]), lines(&plain[0]));
    assert!(pages[0].contains(r#"transform="translate(-1.800 0)""#));
    let xml = Document::parse(&pages[0]).unwrap();
    assert!(
        xml.descendants()
            .filter_map(|n| n.attribute("data-optical"))
            .any(|value| value.ends_with(" 1.800"))
    );
    assert!(!plain[0].contains("data-optical"));
    let tight = compile(&source.replace("@columns(2)", "@columns(2, gap: 1mm)")).unwrap();
    let xml = Document::parse(&tight[0]).unwrap();
    let protrusion = xml
        .descendants()
        .find_map(|n| n.attribute("data-optical"))
        .unwrap();
    let left: f64 = protrusion
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!((left - 0.5 * 72. / 25.4).abs() < 0.001);
}
