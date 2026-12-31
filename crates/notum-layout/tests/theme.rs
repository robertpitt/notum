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
fn paper_is_the_first_artifact_on_bleed_and_resized_pages() {
    use notum_page::Paint;
    let source = r##"@theme(article) { page { background: "#FAF8F3" } }
@page(A5, header: "Proof")
@draw(bleed: page, alt: "Cover") {
    @canvas(width: 100,height: 140)
    @rect((0,0),(100,140),fill: blue)
}
@title { Specimen }
@pagebreak(Letter, orientation: landscape)
Body."##;
    let (pages, report) = typeset_for_output(
        parse_spanned(source).unwrap().paper,
        Path::new("."),
        Path::new(""),
        true,
    )
    .unwrap();
    assert_eq!(pages.len(), 2);
    assert_eq!(report.pages.len(), 2);
    for (svg, fixed) in pages.iter().zip(report.pages) {
        let xml = roxmltree::Document::parse(svg).unwrap();
        let first = xml
            .root_element()
            .children()
            .find(|n| n.has_tag_name("g"))
            .unwrap();
        assert_eq!(first.attribute("data-role"), Some("page-background"));
        let rect = first.first_element_child().unwrap();
        let layer = &fixed.lines[0];
        assert_eq!(layer.role, "artifact");
        assert!(layer.id.is_none() && layer.source.is_none());
        let [Paint::Fill(color, ink)] = layer.ink.0.as_slice() else {
            panic!("expected a solid paper colour");
        };
        assert_eq!(color, "#faf8f3");
        assert_eq!(rect.attribute("fill"), Some(color.as_ref()));
        let [Paint::Rect(sheet)] = ink.0.as_slice() else {
            panic!("expected a full sheet");
        };
        assert_eq!((sheet.x, sheet.y), (0., 0.));
        assert_eq!((sheet.width, sheet.height), (fixed.width, fixed.height));
        for (key, value) in [("width", fixed.width), ("height", fixed.height)] {
            assert_eq!(rect.attribute(key).unwrap().parse::<f64>().unwrap(), value);
        }
    }
    assert!(!pages[0].contains("running-header"));
    assert!(pages[1].contains("running-header"));
    check_edits_and_undo(&[
        source.to_string(),
        source.replace("#FAF8F3", "#eeddcc"),
        source.replace(r##"background: "#FAF8F3""##, ""),
    ]);
}

#[test]
fn book_indents_only_ordinary_first_lines() {
    let src = r#"@title { A short paper }
@author { Ana }
@section(id: "results") { Results }
First paragraph.

Second paragraph.

See @ref("results") and the note@footnote{A remark}."#;
    let (pages, report) = typeset_for_output(
        parse_spanned(&format!("@theme(book)\n{src}"))
            .unwrap()
            .paper,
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
            .all(|r| r.bounds.height == 14.)
    );
    assert_eq!(svg(src), svg(&format!("@theme(article)\n{src}")));
    let article = svg(&format!("@page(A4, template: article)\n{src}"));
    assert!(article[0].contains("#006964") && article[0].contains("#162936"));
}

#[test]
fn long_network_labels_reflow_without_changing_edges_or_explicit_columns() {
    let mut grid = String::from(
        "@theme(book)\n@page(A4, font: latin-modern, margin: 44mm)\n@graph(layout: grid, caption: \"Workstations\") {\n",
    );
    for i in 0..10 {
        grid.push_str(&format!(
            "@node(p{i}, label: \"Regional Processing Unit {i:02}\")\n"
        ));
    }
    grid.push_str("p0 -> p1 -> p2 -> p3 -> p4 -> p5 -> p6 -> p7 -> p8 -> p9\n}");
    let forced = grid.replace("layout: grid", "layout: grid, columns: 4");
    let failed = typeset(
        parse_spanned(&forced).unwrap().paper,
        Path::new("."),
        Path::new(""),
    )
    .unwrap_err();
    assert!(failed.to_string().contains("graph labels too small"));

    let edits = [
        grid.replace("Regional Processing Unit", "Unit"),
        grid.clone(),
        grid.replace("grid", "circular"),
        grid.replace("grid", "force")
            .replace("p9\n}", "p9 -> p7\n}"),
    ];
    for source in &edits {
        let pages = svg(source);
        assert_eq!(pages.len(), 1);
        let paper = parse_spanned(source).unwrap().paper;
        let resources = notum_layout::Resources::load(&paper, Path::new(".")).unwrap();
        let figure = notum_layout::FigureFonts::for_families(&paper.font, &paper.math_font)
            .unwrap()
            .html_prepared(&paper.blocks[0], &resources, "Workstations", &paper)
            .unwrap();
        let expected = paper.blocks[0].graph.as_ref().unwrap();
        let paths = |s: &str| {
            let xml = roxmltree::Document::parse(s).unwrap();
            let vector = xml
                .descendants()
                .find(|n| n.attribute("data-role") == Some("vector"))
                .unwrap();
            let labels = xml
                .descendants()
                .filter(|n| n.attribute("data-role") == Some("graph-node"))
                .map(|n| n.attribute("aria-label").unwrap());
            assert!(labels.eq(expected.nodes.iter().map(|node| node.label.as_str())));
            assert_eq!(
                vector
                    .descendants()
                    .filter(|n| n.has_attribute("data-edge"))
                    .count(),
                expected.edges.len()
            );
            vector
                .descendants()
                .filter_map(|n| n.attribute("d").map(str::to_owned))
                .collect::<Vec<_>>()
        };
        assert_eq!(paths(&pages[0]), paths(&format!("<div>{figure}</div>")));
    }
    check_edits_and_undo(&edits);
}

#[test]
fn drawing_labels_follow_the_body_size_while_axis_ticks_remain_small() {
    let source = r#"@draw {
    @line((0,0), (80,0))
    @label((40,25), "Length")
}
@plot(domain: -2..=2, range: -1..=1, height: 40mm) {
    @function(sin(x))
}"#;
    for (theme, expected) in [("book", 10.), ("article", 8.5)] {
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
        r##"@theme(book)
@page(custom, width: 160mm, height: 80mm, margin: 12mm)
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
        format!("@theme(book)\n{src}"),
    ];
    check_edits_and_undo(&edits);
}

#[test]
fn changing_hyphenation_reflows_cached_paragraphs_and_undo_restores_them() {
    let on = "@page(A4, template: article, margin: 67mm, hyphenate: en-us)\n\nDemonstration of automatic hyphenation in narrow columns of English text across several lines.";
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
fn an_indivisible_display_can_widen_with_its_heading_but_respects_a_forced_column() {
    let short = "@columns(2) {\nBefore.\n@section { Measurements }\n@equation(id: result) { x }\nSee @ref(result).\n}";
    let long = short.replace("{ x }", &format!(r"{{ \text{{{}}} }}", "W".repeat(33)));
    let force = |source: &str, span: &str| {
        source.replace("@equation(", &format!("@equation(span: {span}, "))
    };
    let column = force(short, "column");
    let wide = force(&long, "all");
    assert!(svg(short) == svg(&column));
    assert!(svg(&long) == svg(&wide));
    let failed = typeset(
        parse_spanned(&force(&long, "column")).unwrap().paper,
        Path::new("."),
        Path::new(""),
    )
    .unwrap_err();
    assert!(
        failed.to_string().contains("equation wider than column"),
        "{failed}"
    );
    check_edits_and_undo(&[column, long, wide, short.to_owned()]);
}

#[test]
fn a_symbolic_display_tag_and_reference_share_the_selected_math_face() {
    let star = r"@equation(id: bound) { x \tag{$\star$} }
See @ref(bound).";
    let text = star.replace(r"$\star$", "A");
    let (pages, report) = typeset_for_output(
        parse_spanned(star).unwrap().paper,
        Path::new("."),
        Path::new(""),
        true,
    )
    .unwrap();
    assert!(pages[0].contains("Equation (⋆)"));
    assert!(
        report.pages[0]
            .lines
            .iter()
            .any(|r| r.role == "equation" && r.label.ends_with(" (⋆)"))
    );
    check_edits_and_undo(&[
        text,
        star.into(),
        format!("@page(math_font: pagella)\n{star}"),
    ]);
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
@plot(domain: -2..=2, range: -1..=1, height: 40mm) {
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
        format!("@page(A4, features: {{liga: 0}}, math_font: pagella)\n{original}"),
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
fn wide_tables_track_page_height_kept_headings_and_upright_edits() {
    let narrow = r#"@page(custom, width: 85mm, height: 182mm, margin: 12mm)
@section(id: "region") { Survey }
@table(caption: "Observations", note: "See @ref(region).") {
Population | Longitude | Latitude | Elevation | Temperature | Precipitation | Visibility
North | 12.4 | 30.1 | 501 | $x_1$ | 5.50 | Clear
}"#;
    let short = narrow.replace("182mm", "155mm");
    let wide = narrow.replace("85mm", "205mm");
    let pages = svg(narrow);
    assert_eq!(pages.len(), 1);
    assert!(pages[0].contains("rotate(-90)"));
    assert!(pages[0].contains("href=\"#region\""));
    assert!(!svg(&wide)[0].contains("rotate(-90)"));
    check_edits_and_undo(&[narrow.into(), short, narrow.replace("North", "South"), wide]);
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

#[test]
fn relative_text_and_physical_page_units_survive_edits_and_undo() {
    let src = "@page(margin: 1in)\n@paragraph(size: 1.2em, leading: 1.5em, space_after: 0.5em) { Type }\nMore.";
    let absolute = "@page(margin: 25.4mm)\n@paragraph(size: 12pt, leading: 18pt, space_after: 6pt) { Type }\nMore.";
    assert_eq!(svg(src), svg(absolute));
    check_edits_and_undo(&[
        src.into(),
        src.replace("1.2em", "1.4em"),
        src.replace("1in", "64px"),
    ]);
}

#[test]
fn table_lengths_and_fractions_share_the_remaining_measure() {
    let src = "@table(widths: [2.54cm, 96px, 1fr]) {\nA | B | C\n1 | 2 | 3\n}";
    assert_eq!(svg(src), svg(&src.replace("2.54cm, 96px", "72pt, 72pt")));
}
