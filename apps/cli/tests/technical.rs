//! Follow one revision through both publication formats.
use notum_svg::{Document, language::parse_spanned};
use roxmltree::Document as Xml;
use std::collections::BTreeSet;
use std::path::Path;

const FIGURE: &str = r#"@figure("data:image/svg+xml;base64,PHN2ZyB3aWR0aD0iODAiIGhlaWdodD0iMTIiIHhtbG5zPSJodHRwOi8vd3d3LnczLm9yZy8yMDAwL3N2ZyI+PHJlY3Qgd2lkdGg9IjgwIiBoZWlnaHQ9IjEyIi8+PC9zdmc+", id: "fig:bar", alt: "A black bar") { Data from [@notes]. }"#;
const BODY: &str = r#"See @ref("eq:prob") and @ref("fig:bar") in [@Knuth_1984, p. 99].
Compare [@beta; @alpha] for $\sin^2\theta \leq 1$.

@equation(id: "eq:prob", tag: "P") { \Pr(A) \geq 0 \text{ for all events} }"#;

#[test]
fn technical_revisions_keep_every_node_label_and_destination() {
    let assets =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/notum-citations/tests/fixtures");
    for (style, changed) in [("ieee", false), ("ieee", true), ("apa", true)] {
        let (early, before, after) = if changed {
            ("First [@alpha].", "", FIGURE)
        } else {
            ("", FIGURE, "")
        };
        let source = format!(
            "@sources(\"export.bib\")\n@title {{ A proof }}\n{early}\n\n{before}\n\n{BODY}\n\n{after}\n\n@bibliography(style: {style})"
        );
        let parsed = parse_spanned(&source).unwrap();
        let expected: Vec<_> = parsed
            .paper
            .blocks
            .iter()
            .flat_map(|b| {
                b.math
                    .iter()
                    .map(|tree| tree.mathml())
                    .chain((b.kind == "equation").then_some(b.text.as_str()))
                    .map(str::to_owned)
            })
            .collect();
        assert_eq!(expected.len(), 2);
        let html = notum_html::export(&parsed, &assets).unwrap();
        let pages = Document::from_parsed(parsed, &assets).unwrap().pages;
        assert_eq!(pages.len(), 1);
        let svg = Xml::parse(&pages[0]).unwrap();
        let html_source = html.strip_prefix("<!DOCTYPE html>").unwrap();
        let html = Xml::parse(html_source).unwrap();
        let meta: serde_json::Value = serde_json::from_str(
            svg.root_element()
                .first_element_child()
                .unwrap()
                .text()
                .unwrap(),
        )
        .unwrap();
        let expected_targets = if changed {
            vec![
                "bib-alpha",
                "eq:prob",
                "fig:bar",
                "bib-Knuth_1984",
                "bib-alpha",
                "bib-beta",
                "bib-notes",
            ]
        } else {
            vec![
                "bib-notes",
                "eq:prob",
                "fig:bar",
                "bib-Knuth_1984",
                "bib-beta",
                "bib-alpha",
            ]
        };
        let citations = meta["citations"].as_array().unwrap();
        let keys: Vec<_> = citations
            .iter()
            .flat_map(|c| c["keys"].as_array().unwrap())
            .map(|k| k.as_str().unwrap())
            .collect();
        assert_eq!(
            keys,
            expected_targets
                .iter()
                .filter_map(|t| t.strip_prefix("bib-"))
                .collect::<Vec<_>>()
        );
        let labels: Vec<_> = citations
            .iter()
            .map(|c| c["label"].as_str().unwrap())
            .collect();
        if style == "apa" {
            assert_eq!(
                labels,
                [
                    "(García, 2021a)",
                    "(Knuth, 1984, p. 99)",
                    "(García, 2021a; 2021b)",
                    "(Field Notes, n.d.)"
                ]
            );
        } else if changed {
            assert_eq!(labels, ["[1]", "[2, p. 99]", "[1], [3]", "[4]"]);
        } else {
            assert_eq!(labels, ["[1]", "[2, p. 99]", "[3], [4]"]);
        }
        assert_eq!(
            citations
                .iter()
                .filter_map(|c| c["locator"].as_str())
                .collect::<Vec<_>>(),
            ["99"]
        );

        for (doc, src) in [(&svg, pages[0].as_str()), (&html, html_source)] {
            let targets: Vec<_> = doc
                .descendants()
                .filter(|n| n.has_tag_name("a"))
                .map(|n| n.attribute("href").unwrap().strip_prefix('#').unwrap())
                .filter(|t| *t != "notum!main")
                .collect();
            assert_eq!(targets, expected_targets);
            for target in targets {
                assert_eq!(
                    doc.descendants()
                        .filter(|n| n.attribute("id") == Some(target))
                        .count(),
                    1,
                    "unresolved or duplicate destination {target}"
                );
            }
            let equations: Vec<_> = doc
                .descendants()
                .filter(|n| n.has_tag_name("math"))
                .map(|m| src[m.range()].replacen(" display=\"block\"", "", 1))
                .collect();
            assert_eq!(equations, expected);
        }
        let tag = |n: &roxmltree::Node<'_, '_>| n.attribute("id") == Some("eq:prob");
        assert_eq!(
            svg.descendants().find(tag).unwrap().attribute("aria-label"),
            Some("(P)")
        );
        assert_eq!(
            html.descendants()
                .find(tag)
                .unwrap()
                .last_element_child()
                .unwrap()
                .text(),
            Some("(P)")
        );
        let tokens: BTreeSet<_> = svg
            .descendants()
            .filter(|n| n.has_tag_name("math"))
            .flat_map(|m| m.descendants().filter(|n| n.is_element()))
            .map(|n| n.attribute("id").unwrap())
            .collect();
        let owners: BTreeSet<_> = svg
            .descendants()
            .filter_map(|n| n.attribute("data-node"))
            .collect();
        assert_eq!(tokens, owners);
        assert!(html_source.contains("p. 99"));
    }
}
