use notum_svg::{Document, font_dir, language::parse_spanned};
use std::path::Path;

fn origins(svg: &str, kind: &str) -> Vec<(f64, f64)> {
    roxmltree::Document::parse(svg)
        .unwrap()
        .descendants()
        .filter(|n| n.attribute("data-kind") == Some(kind))
        .map(|n| {
            let xy = n
                .attribute("transform")
                .unwrap()
                .strip_prefix("translate(")
                .unwrap()
                .strip_suffix(')')
                .unwrap();
            let (x, y) = xy.split_once(' ').unwrap();
            (x.parse().unwrap(), y.parse().unwrap())
        })
        .collect()
}

#[test]
fn notes_stack_around_the_tab_without_moving_body_and_survive_export() {
    let src = r#"@page(A4, margin: 22mm, tab: "A")
@columns(1) {
@section(id: "s") { Sign off }
First line.
@margin { **Count** the plates twice. }
Second line.
@margin { See @ref("s"). }
@pagebreak
Third line.
@margin { Done. }
}"#;
    let root = Path::new(".");
    let parsed = parse_spanned(src).unwrap();
    let html = notum_html::export(&parsed, root).unwrap();
    assert_eq!(html.matches("<aside class=\"margin\"").count(), 3);
    assert!(html.contains("<strong>Count</strong>"));
    let (doc, report) = Document::for_output(parsed, root, true).unwrap();
    let clean = src
        .lines()
        .map(|line| {
            if line.starts_with("@margin") {
                ""
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    let clean = Document::from_source(&clean, root).unwrap();
    assert_eq!(doc.pages.len(), 2);
    for (i, page) in doc.pages.iter().enumerate() {
        assert_eq!(origins(page, "p"), origins(&clean.pages[i], "p"));
        let notes = origins(page, "margin");
        let tab = origins(page, "tab")[0];
        assert!(notes[0].0 > 530. && notes[0].1 >= tab.1 + 18.);
        assert!(notes.windows(2).all(|p| p[1].1 - p[0].1 >= 9.99));
    }
    assert!(origins(&doc.pages[0], "margin").len() >= 3);
    let typed = notum_pdf::export_placed(&report.pages, &font_dir()).unwrap();
    let cached = notum_pdf::export(&doc.pages, &font_dir()).unwrap();
    assert!(typed == cached, "PDF adapters disagree");
}

#[test]
fn reject_orphan_empty_and_clipped_notes() {
    for src in [
        "@margin { Alone }",
        "Text.\n@margin { }",
        "@row { @box { Text. } }\n@margin { Outside }",
    ] {
        assert!(parse_spanned(src).is_err(), "{src}");
    }
    for text in ["W".repeat(100), "a b c ".repeat(500)] {
        let src = format!("@page(A4, margin: 15mm)\nText.\n@margin {{ {text} }}");
        let err = Document::from_source(&src, Path::new("."))
            .err()
            .unwrap()
            .to_string();
        assert!(
            err.contains("margin note") || err.contains("overfull margin-1"),
            "{err}"
        );
    }
}
