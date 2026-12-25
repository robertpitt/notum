use notum_page::{Bounds, Fragment, Page};
use notum_svg_write::write;
use roxmltree::Document;
use std::collections::BTreeMap;

fn fragment<'a>(id: &'a str, text: &'a str, svg: &'a str, links: &'a [String]) -> Fragment<'a> {
    Fragment {
        id,
        role: "p",
        text,
        bounds: Bounds {
            x: 2.,
            y: 10.,
            width: 10.,
            height: 12.,
        },
        column: 1,
        svg,
        links,
    }
}

#[test]
fn continuation_has_one_anchor_and_resolved_links() {
    let starts = BTreeMap::from([("intro", 1), ("end", 2)]);
    let paths = BTreeMap::from([((0, 12), "M0 0Z".into()), ((1, 99), "M1 1Z".into())]);
    let links = ["intro".into()];
    let text = "“hello” < & > \"world\"";
    let body = r##"<a href="DEST:intro:"><use href="#f0-12"/></a>"##;
    for n in 1..=2 {
        let mut fragments = vec![
            fragment("intro", text, body, &links),
            fragment("intro", text, body, &links),
        ];
        if n == 2 {
            fragments.push(fragment("end","equation","<metadata><math xmlns=\"http://www.w3.org/1998/Math/MathML\"><mi>x</mi></math></metadata>",&[]))
        }
        let page = Page {
            number: n,
            width: 100.,
            height: 200.,
            footer: String::new(),
            fragments,
            metadata: serde_json::json!({"page":n}),
        };
        let svg = write(&page, &paths, &starts).unwrap();
        let xml = Document::parse(&svg).unwrap();
        assert_eq!(
            xml.descendants()
                .filter(|e| e.attribute("id") == Some("intro"))
                .count(),
            usize::from(n == 1)
        );
        assert_eq!(
            xml.descendants()
                .filter(|e| e.attribute("aria-label") == Some(text))
                .count(),
            2
        );
        assert_eq!(
            xml.descendants().filter(|e| e.has_tag_name("path")).count(),
            1
        );
        assert_eq!(
            xml.descendants().filter(|e| e.has_tag_name("math")).count(),
            usize::from(n == 2)
        );
        let references = xml
            .descendants()
            .filter(|e| e.has_tag_name("a"))
            .map(|e| e.attribute("href").unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            references,
            [if n == 1 {
                "#intro"
            } else {
                "notum-1.svg#intro"
            }; 2]
        );
        assert!(!svg.contains("DEST:"));
        assert!(write(&page, &paths, &BTreeMap::new()).is_err());
    }
}

#[test]
fn label_prefix_does_not_capture_another_destination() {
    let links = ["item".into(), "item:detail".into()];
    let svg = r#"<a href="DEST:item:"></a><a href="DEST:item:detail:"></a>"#;
    let page = Page {
        number: 1,
        width: 100.,
        height: 200.,
        footer: String::new(),
        metadata: serde_json::json!({}),
        fragments: vec![fragment("item", "Read both", svg, &links)],
    };
    let starts = BTreeMap::from([("item", 1), ("item:detail", 2)]);
    let output = write(&page, &BTreeMap::new(), &starts).unwrap();
    assert!(output.contains("href=\"notum-2.svg#item:detail\""));
}

#[test]
fn glyph_usage_is_scoped_to_the_face_across_bitmap_boundaries() {
    let paths = BTreeMap::from([
        ((0, 63), "M1 1Z".into()),
        ((1, 63), "M2 2Z".into()),
        ((1, 64), "M3 3Z".into()),
        ((1, u16::MAX), "M4 4Z".into()),
    ]);
    let page = Page {
        number: 1,
        width: 100.,
        height: 200.,
        footer: r##"<use href="#f0-63"/>"##.into(),
        fragments: vec![fragment(
            "body",
            "",
            r##"<use href="#f1-64"/><use href="#f1-65535"/>"##,
            &[],
        )],
        metadata: serde_json::json!({}),
    };
    let svg = write(&page, &paths, &BTreeMap::new()).unwrap();
    assert!(svg.contains("M1 1Z") && !svg.contains("M2 2Z"));
    assert!(svg.contains("M3 3Z") && svg.contains("M4 4Z"));
}
