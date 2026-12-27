use notum_fonts::ShapeCache;
use notum_layout::{PageCache, ParagraphCache, typeset, typeset_for_output};
use notum_parser::parse_spanned;
use std::path::Path;

fn svg(source: &str) -> Vec<String> {
    typeset(
        parse_spanned(source).unwrap().paper,
        Path::new("."),
        Path::new(""),
    )
    .unwrap()
}

#[test]
fn classic_article_indents_only_ordinary_first_lines() {
    let src = r#"@title { A short paper }
@author { Ana }
@section(id: "results") { Results }
First paragraph.

Second paragraph.

See @ref("results") and the note@footnote{A remark}."#;
    let (pages, report) = typeset_for_output(
        parse_spanned(src).unwrap().paper,
        Path::new("."),
        Path::new(""),
        true,
    )
    .unwrap();
    let page = &pages[0];
    assert!(page.contains("#000000"));
    assert!(!page.contains("#006964") && !page.contains("#162936"));
    let sheet = roxmltree::Document::parse(page).unwrap();
    let shift = |label| {
        sheet
            .descendants()
            .find(|n| n.attribute("aria-label") == Some(label))
            .unwrap()
            .descendants()
            .find_map(|n| n.attribute("transform").filter(|s| s.ends_with(".000 0)")))
            .unwrap()
    };
    assert_eq!(shift("First paragraph."), "translate(0.000 0)");
    assert_eq!(shift("Second paragraph."), "translate(15.000 0)");
    let lines = &report.pages[0].lines;
    for role in ["title", "byline"] {
        let bounds = &lines.iter().find(|line| line.role == role).unwrap().bounds;
        assert!((2. * bounds.x + bounds.width - report.pages[0].width).abs() < 0.001);
    }
    assert!(
        lines
            .iter()
            .filter(|r| r.role == "p")
            .all(|r| r.bounds.height == 12.)
    );
    assert_eq!(page, &svg(&format!("@theme(default)\n{src}"))[0]);
    let legacy = svg(&format!("@page(A4, template: article-v1)\n{src}"));
    assert!(legacy[0].contains("#006964") && legacy[0].contains("#162936"));
}

#[test]
fn drawing_labels_follow_the_body_size_while_axis_ticks_remain_small() {
    let source = r#"@draw {
    @line((0,0), (80,0))
    @label((40,25), "Length")
}
@plot(domain: -2..2, range: -1..1, height: 40mm) {
    @function(sin(x))
}"#;
    for (theme, expected) in [("default", 10.), ("article-v1", 8.5)] {
        let pages = svg(&format!("@theme({theme})\n{source}"));
        let tree = roxmltree::Document::parse(&pages[0]).unwrap();
        for (role, size) in [("draw-label", expected), ("plot-label", 8.5)] {
            let glyphs = tree
                .descendants()
                .find(|n| n.attribute("data-role") == Some(role))
                .unwrap()
                .descendants()
                .filter_map(|n| n.attribute("transform"))
                .find(|s| s.starts_with("scale("))
                .unwrap();
            let scale = size / 1000.;
            assert_eq!(glyphs, format!("scale({scale:.6} -{scale:.6})"));
        }
    }
}

#[test]
fn heading_leading_and_repeated_table_styles_are_measured_and_painted() {
    let src = format!(
        r##"@page(custom, width: 160mm, height: 80mm, margin: 12mm)
@section(size: 18pt, face: italic, leading: 24pt, space_after: 7pt, color: "#433431") {{ Heading }}
@paragraph(leading: 16pt) {{ Results. }}
@table(caption: "Times", rules: grid, header_face: italic, cell_face: bold, header_fill: "#223345", header_color: "#fffabc", cell_color: "#533515") {{
Name | Value
{}
}}"##,
        "Milk | 40\n".repeat(35)
    );
    let (pages, report) = typeset_for_output(
        parse_spanned(&src).unwrap().paper,
        Path::new("."),
        Path::new(""),
        true,
    )
    .unwrap();
    assert!(pages.len() > 1);
    let rows = &report.pages[0].lines;
    let heading = rows.iter().find(|l| l.role == "section").unwrap();
    assert_eq!(heading.bounds.height, 12. + 24. + 7.);
    assert_eq!(
        rows.iter().find(|l| l.role == "p").unwrap().bounds.height,
        16.
    );
    assert!(pages[0].contains("#433431") && pages[0].contains("#f2-"));
    for page in pages {
        let tree = roxmltree::Document::parse(&page).unwrap();
        for (role, face) in [("columnheader", "#f2-"), ("cell", "#f1-")] {
            let item = tree
                .descendants()
                .find(|n| n.attribute("role") == Some(role))
                .unwrap();
            let glyphs = item
                .descendants()
                .filter_map(|n| n.attribute("href"))
                .collect::<Vec<_>>();
            assert!(!glyphs.is_empty() && glyphs.iter().all(|href| href.starts_with(face)));
        }
        for color in ["#223345", "#fffabc", "#533515"] {
            assert!(page.contains(color), "{color}");
        }
    }
}

#[test]
fn cache_tracks_indent_leading_and_theme_across_edits_and_undo() {
    let text = "Body content for checking the line breaking cache. ".repeat(6);
    let src = format!(
        "@page(A4, margin: 16mm)\n@section {{ Test }}\n@paragraph(leading: 14pt) {{ {text} }}\n@table(caption: \"Results\", header_fill: \"#125634\") {{ N\n1\n}}"
    );
    let edits = [
        src.clone(),
        src.replace("14pt", "18pt"),
        src.replace("@section { Test }", "Introduction."),
        src.replace("#125634", "#246871"),
        src.replace(
            "header_fill",
            "header_face: italic, cell_face: bold, header_fill",
        ),
        format!("@theme(article-v1)\n{src}"),
    ];
    check_edits_and_undo(&edits);
}

#[test]
fn changing_hyphenation_reflows_cached_paragraphs_and_undo_restores_them() {
    let on = "@page(A4, template: article-v1, margin: 67mm, hyphenate: en-us)\n\nDemonstration of automatic hyphenation in narrow columns of English text across several lines.";
    let off = on.replace("en-us", "off");
    assert!(svg(on)[0].contains("data-continues=\"word\""));
    assert!(!svg(&off)[0].contains("data-continues=\"word\""));
    check_edits_and_undo(&[off, on.into()]);
}

fn check_edits_and_undo(edits: &[String]) {
    let mut cache = PageCache::default();
    let mut shapes = ShapeCache::default();
    let mut paragraphs = ParagraphCache::default();
    let mut output = Vec::new();
    for input in edits.iter().chain(edits.iter().rev()) {
        let changes = cache
            .typeset(
                parse_spanned(input).unwrap().paper,
                Path::new("."),
                Path::new(""),
                &mut shapes,
                &mut paragraphs,
                None,
            )
            .unwrap();
        output.resize(changes.len(), String::new());
        for (slot, update) in output.iter_mut().zip(changes) {
            if let Some(page) = update {
                *slot = page;
            }
        }
        assert!(output == svg(input));
    }
}

#[test]
fn resolved_fragments_reflow_and_rebase_across_edits_and_undo() {
    let original = r#"@section(id: "start") { Results }
The **measured** value $x_i$ appears in @ref("start").
@graph(direction: right, caption: "Process") {
    Ticket -> Prep -> Stove
}
@draw(alt: "Scale") {
    @line((0,0), (80,0))
    @label((40,25), "Length")
}
@plot(domain: -2..2, range: -1..1, height: 40mm) {
    @function(sin(x))
}
@table(caption: "Times", rules: grid) {
Name | Value
Milk | 40
}"#;
    let mut cache = PageCache::default();
    let mut shapes = ShapeCache::default();
    let mut paragraphs = ParagraphCache::default();
    let mut pages = Vec::new();
    let edits = [
        original.to_owned(),
        format!("// shifted café\n{original}"),
        original
            .replace("**measured**", "*measured*")
            .replace("x_i", "x_j"),
        original.replace("right", "left").replace("Stove", "Plate"),
        original
            .replace("Scale", "Width")
            .replace("Length", "Depth"),
        original.replace("sin(x)", "cos(x)"),
        original.replace("grid", "rows").replace("Milk", "**Milk**"),
        format!("@page(A4, features: \"liga=0\", math_font: pagella)\n{original}"),
    ];
    for input in edits.iter().chain(edits.iter().rev()) {
        let mut locations = Vec::new();
        let changes = cache
            .typeset(
                parse_spanned(input).unwrap().paper,
                Path::new("."),
                Path::new(""),
                &mut shapes,
                &mut paragraphs,
                Some((input, &mut locations)),
            )
            .unwrap();
        pages.resize(changes.len(), String::new());
        for (page, update) in pages.iter_mut().zip(changes) {
            if let Some(next) = update {
                *page = next;
            }
        }
        let mut expected_locations = Vec::new();
        let expected = notum_layout::typeset_mapped(
            parse_spanned(input).unwrap().paper,
            Path::new("."),
            Path::new(""),
            None,
            None,
            Some((input, &mut expected_locations)),
        )
        .unwrap();
        assert!(pages == expected, "stale SVG after editing {input}");
        assert!(!locations.is_empty());
        assert_eq!(locations, expected_locations);
    }
}

#[test]
fn table_note_links_and_text_survive_edit_and_undo() {
    let source = r#"# Experiment {#lab}
@table(caption: "Observations", note: "Source from @ref(lab).") {
Sample | Result
A | 35
}"#;
    check_edits_and_undo(&[source.into(), source.replace("Source", "Data")]);
}
