//! Cross-output tests for the built-in themes and example manuscripts.
use notum_svg::{Document, language::parse_spanned};
use std::path::Path;

#[path = "support/print.rs"]
mod print;
use print::compare;

const CONTROL: &str = include_str!("../../../examples/kitchen-sync.notum");

#[test]
fn paper_dimensions_reach_svg_and_both_pdf_adapters() {
    for (args, width, height) in [
        ("Letter, orientation: landscape", 792., 612.),
        ("A10", 26. * 72. / 25.4, 37. * 72. / 25.4),
        ("JIS-B0", 1030. * 72. / 25.4, 1456. * 72. / 25.4),
    ] {
        let pages = compare(&format!("@page({args})\nHi."));
        assert_eq!(pages.len(), 1);
        let svg = roxmltree::Document::parse(&pages[0]).unwrap();
        for (axis, points) in [("width", width), ("height", height)] {
            let raw = svg.root_element().attribute(axis).unwrap();
            let actual = raw.strip_suffix("pt").unwrap().parse::<f64>().unwrap();
            assert!((actual - points).abs() < 0.001, "{args} {axis}: {raw}");
        }
    }
}

#[test]
fn mixed_sheets_agree_in_both_pdf_paths_and_both_png_paths() {
    use notum_svg::{Raster, font_dir};
    let source = r#"@page(A4, tab: "Z", side_note: "Map")
# Opening {#start}
See [the plate](#plate).
@pagebreak(A3)
# Plate {#plate}
@columns(2) {
    Wide.
    @pagebreak(A4)
    Narrow.
}
Return to [the start](#start).
@margin { Note }
@pagebreak
Still A4."#;
    let pages = compare(source);
    let report = Document::for_print(parse_spanned(source).unwrap(), Path::new(".")).unwrap();
    let bytes = notum_pdf::export_placed(&report.pages, &font_dir()).unwrap();
    let pdf = lopdf::Document::load_mem(&bytes).unwrap();
    let ids = pdf.get_pages();
    let raster = Raster::new(&report).unwrap();
    let doc = Document { pages };
    assert_eq!(ids.len(), 4);
    for (index, sheet) in report.pages.iter().enumerate() {
        let (w, h) = if index == 1 {
            (297., 420.)
        } else {
            (210., 297.)
        };
        let id = ids[&(index as u32 + 1)];
        let page = pdf.get_dictionary(id).unwrap();
        let bounds = page.get(b"MediaBox").unwrap().as_array().unwrap();
        for (axis, mm, points) in [(2, w, sheet.width), (3, h, sheet.height)] {
            assert!((points - mm * 72. / 25.4).abs() < 0.001);
            assert!((f64::from(bounds[axis].as_float().unwrap()) - points).abs() < 0.001);
        }
        let png = raster.preview(index + 1).unwrap();
        assert!(
            png == doc.preview(index + 1).unwrap(),
            "PNG page {}",
            index + 1
        );
        assert_eq!(
            &png[16..20],
            &((w * 96. / 25.4).round() as u32).to_be_bytes()
        );
        assert_eq!(
            &png[20..24],
            &((h * 96. / 25.4).round() as u32).to_be_bytes()
        );
    }
}

#[test]
fn automatic_pages_keep_the_new_sheet_until_the_next_size_change() {
    let source = format!(
        "Opening.\n@pagebreak(A6)\n{}\n@pagebreak(A4)\nClosing.",
        "A line on the smaller sheet.\n\n".repeat(80)
    );
    let print = Document::for_print(parse_spanned(&source).unwrap(), Path::new(".")).unwrap();
    assert!(print.pages.len() > 3);
    for (i, sheet) in print.pages.iter().enumerate() {
        let (width, height) = if i == 0 || i + 1 == print.pages.len() {
            (210., 297.)
        } else {
            (105., 148.)
        };
        assert!((sheet.width - width * 72. / 25.4).abs() < 0.001);
        assert!((sheet.height - height * 72. / 25.4).abs() < 0.001);
    }
}

#[test]
fn repeated_pngs_match_both_pdf_adapters_with_independent_captions() {
    // A translucent red pixel and an opaque blue one.
    let png = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAYAAAD0In+KAAAAEUlEQVR4nGP6z8DQwMDw/z8ADZADgPIJ8T0AAAAASUVORK5CYII=";
    let pages = compare(&format!(
        r#"See [the enlargement](#large).

@figure("{png}", id: "small", width: 20%, alt: "Small") {{ First view. }}

@figure("{png}", width: 35%, alt: "Medium") {{ Second view. }}

@pagebreak

@figure("{png}", id: "large", width: 60%, alt: "Large") {{ Third view. }}

Return to [the original](#small)."#
    ));
    assert_eq!(pages.len(), 2);
    assert_eq!(pages[0].matches(png).count(), 2);
    assert_eq!(pages[1].matches(png).count(), 1);
}

#[test]
fn control_is_identical_across_print_adapters_and_default_variants_match() {
    let pages = compare(CONTROL);
    assert_eq!(pages.len(), 24);
    // Exercise the same body without its custom theme, both with and
    // without an explicit choice of the default.
    let implicit = &CONTROL[CONTROL.find("@page(").unwrap()..];
    let explicit = format!("@theme(article)\n{implicit}");
    assert_eq!(
        Document::from_source(&explicit, Path::new("."))
            .unwrap()
            .pages,
        Document::from_source(implicit, Path::new("."))
            .unwrap()
            .pages
    );
}

#[test]
fn technical_article_has_identical_tags_links_and_paint() {
    let src = r#"@page(A4, template: article, language: "en")
@columns(2) {
@section { Research }
@subsection(id: "method") { Design }
See @ref("method") and @link("https://example.org/data?a=1&b=2") { archived dataset } for $\gamma$.

@list(ordered) {
Print one
Print two
}
@code {
   let x = 2;
   // @literal $x$
}
@equation { \sin(x) = \gamma \text{ if } x > 0 }
}"#;
    let implicit = src.replace("template: article, ", "");
    assert_eq!(
        compare(src),
        Document::from_source(&implicit, Path::new("."))
            .unwrap()
            .pages
    );
}

fn results(span: &str, n: usize) -> String {
    let mut src = format!(
        r#"@page(custom, width: 150mm, height: 95mm, margin: 12mm, grid: 12pt)
@columns(2) {{
See @ref("data") for observations.
@footnote {{ UniqueMarker }}
@figure("data:image/svg+xml;base64,PHN2ZyB3aWR0aD0iODAiIGhlaWdodD0iMTIiIHhtbG5zPSJodHRwOi8vd3d3LnczLm9yZy8yMDAwL3N2ZyI+PHJlY3Qgd2lkdGg9IjgwIiBoZWlnaHQ9IjEyIi8+PC9zdmc+", alt: "Black bar") {{ Observations }}
@section {{ Findings }}
@table(id: "data", span: {span}, caption: "Recorded values") {{
Sample | Value
"#
    );
    for i in 1..=n {
        src.push_str(&format!(
            "Row{i} | {}\n",
            if i % 5 == 0 {
                "some longer values that can wrap in a narrow column"
            } else {
                "short"
            }
        ));
    }
    src.push_str("}\n\nEnd of results.\n@pagebreak(columns: 1)\n@section { Appendix }\n}\n");
    src
}

#[test]
fn narrow_and_spanning_tables_grow_and_shrink_without_losing_rows() {
    for span in ["column", "all"] {
        let original = compare(&results(span, 2));
        let large = compare(&results(span, 54));
        assert!(large.len() > original.len());
        let mut rows = 0;
        for svg in &large {
            let xml = roxmltree::Document::parse(svg).unwrap();
            let mut col = None;
            for tr in xml
                .descendants()
                .filter(|n| n.attribute("data-kind") == Some("table"))
            {
                let c = tr.attribute("data-col");
                assert_eq!(c == Some("0"), span == "all");
                if col != c {
                    assert_eq!(tr.attribute("aria-label"), Some("Sample | Value"));
                    col = c;
                } else {
                    rows += 1;
                    assert!(
                        tr.attribute("aria-label")
                            .unwrap()
                            .starts_with(&format!("Row{rows} |"))
                    );
                }
            }
            if svg.contains("data-kind=\"table-caption\"") {
                assert!(svg.contains("Row1 |"));
            }
        }
        assert_eq!(rows, 54);
        let all = large.concat();
        assert_eq!(all.matches("UniqueMarker").count(), 1);
        assert_eq!(all.matches("data-kind=\"figure\"").count(), 1);
        assert_eq!(all.matches(" id=\"data\"").count(), 1);
        assert_eq!(all.matches("data-kind=\"table-caption\"").count(), 1);
        assert!(large.last().unwrap().contains("Appendix"));
        assert_eq!(original, compare(&results(span, 2)));
    }
}

#[test]
fn impossible_row_is_located_and_actionable() {
    for span in ["column", "all"] {
        let src = results(span, 2).replace(
            "Row2 | short",
            &format!("Row2 | {}", "many words ".repeat(300)),
        );
        let err = Document::from_source(&src, Path::new("."))
            .err()
            .unwrap()
            .to_string();
        for part in ["line 7", "table data row 3", "shorten"] {
            assert!(err.contains(part), "{err}");
        }
    }
}

#[test]
fn shared_chart_data_preserves_fields_and_figure_references() {
    let src = r#"@data(id: grades) {
        Team | Score | Note
        A&B | 1 | confidential
        C | -2 | secret
    }
    @chart(data: grades, id: "fig:scores", caption: "Game scores") {
        @x("Team")
        @bar("Score")
        @reference(y: 0, label: "Tie")
    }
    See @ref("fig:scores")."#;
    let pages = compare(src);
    let xml = roxmltree::Document::parse(&pages[0]).unwrap();
    let json = xml
        .descendants()
        .find(|n| n.attribute("data-role") == Some("chart-data"))
        .unwrap()
        .text()
        .unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(json).unwrap(),
        serde_json::json!([["Team", "Score"], ["A&B", "1"], ["C", "-2"]])
    );
    let html = notum_html::export(&parse_spanned(src).unwrap(), Path::new(".")).unwrap();
    assert!(html.contains("<td>A&amp;B</td>") && !html.contains("secret"));
    for (from, to) in [
        ("data: grades", "data: wrong"),
        ("A&B | 1", "A&B | inf"),
        ("Team | Score", "Team | Team"),
        ("@bar", "@unknown"),
        ("A&B | 1 | confidential", "A&B | 1"),
        ("Score | Note", "Missing | Note"),
    ] {
        assert!(
            Document::from_source(&src.replace(from, to), Path::new(".")).is_err(),
            "{to}"
        );
    }
}

#[test]
fn illustration_paths_and_math_survive_both_pdf_adapters() {
    let src = r#"@draw(id: "fig:tri", caption: "Legs & hypotenuse") {
    @point(A, 15, 15)
    @polygon(A, (15, 60), (80, 60), fill: light-blue)
    @label((40, 14), $x^2$)
    @label((110, 50), "A & B")
}
@plot(id: "fig:sin", domain: -3..=3, range: -1..=1, height: 40mm, caption: "Oscillation") {
    @function(sin(x), color: blue)
    @label(0, 0.75, $f(x)$)
}
See @ref("fig:tri") and @ref("fig:sin")."#;
    let pages = compare(src);
    let page = roxmltree::Document::parse(&pages[0]).unwrap();
    for (role, cmd) in [("draw-data", "@polygon"), ("plot-data", "@function(sin(x)")] {
        let data = page
            .descendants()
            .find(|e| e.attribute("data-role") == Some(role))
            .unwrap();
        let meta: serde_json::Value = serde_json::from_str(data.text().unwrap()).unwrap();
        assert!(meta["source"].as_str().unwrap().contains(cmd));
    }
    assert_eq!(
        page.descendants()
            .filter(|n| n.has_tag_name("math"))
            .count(),
        2
    );
    let html = notum_html::export(&parse_spanned(src).unwrap(), Path::new(".")).unwrap();
    assert!(
        html.contains("Drawing instructions")
            && html.contains("Plot expressions")
            && html.contains("A &amp; B")
    );
    for (from, to) in [
        ("sin(x)", "bad(x)"),
        ("A, (15", "Missing, (15"),
        ("range: -1..=1", "range: 1..=1"),
        ("40mm", "1pt"),
    ] {
        assert!(
            Document::from_source(&src.replace(from, to), Path::new(".")).is_err(),
            "{to}"
        );
    }
}

#[test]
fn article_and_custom_paint_agree_across_print_adapters() {
    let body = "# Evidence {#evidence}\nSee [#evidence] for $x^2$.\n\nA second paragraph.";
    let bare = compare(body);
    assert_eq!(bare, compare(&format!("@theme(article)\n{body}")));
    assert_ne!(bare, compare(&format!("@theme(book)\n{body}")));

    let source = r##"@theme(article) {
    section { size: 16pt, color: "#174a70" }
    paragraph { leading: 14pt }
    draw { stroke: 0.75pt }
    table { header { fill: "#123abc", color: white } cell { color: "#054321" } }
    graph { node { shape: rounded, fill: "#fedcba" } edge { stroke: 1pt } }
}
@style(construction) { dash: dashed, color: gray }
@style(faint) { opacity: 0.4 }
# Evidence {#evidence}
See [#evidence] for $x^2$.

@table {
    Condition | Count
    Active | 5
}
@draw {
    @line((0,0), (80,0), style: [construction, faint])
    @arrow((0,0), (80,30))
}
@graph {
    Alpha -> Beta
}"##;
    let pages = compare(source).join("");
    for expected in [
        "#174a70",
        "#123abc",
        "#054321",
        "#fedcba",
        "stroke-width=\"0.75\"",
        "opacity=\"0.4\"",
    ] {
        assert!(pages.contains(expected), "{expected}");
    }
    let html = notum_html::export(&parse_spanned(source).unwrap(), Path::new(".")).unwrap();
    for expected in ["#174a70", "#123abc", "#054321", "#fedcba"] {
        assert!(html.contains(expected), "{expected}");
    }
}

#[test]
fn plot_areas_and_guides_match_across_print_adapters() {
    compare(
        r#"@plot(domain: -4..=4, range: -1..=5, caption: "Clipped branches") {
        @area(3/sqrt(x^2-1), baseline: 0.5, color: light-teal)
        @function(3/sqrt(x^2-1), color: teal)
        @guide(x: -1, color: orange, dash: dashed)
        @guide(y: 0.5, color: blue)
    }"#,
    );
}

#[test]
fn foldout_sizes_text_and_math_labels_in_both_print_adapters() {
    let src = r#"@draw(bleed: spread, alt: "Factor dimensions") {
        @canvas(width: 672, height: 475)
        @label((31,125), "TVART", size: 14pt)
        @label((115,360), $\mathcal{A} \in \mathbb{R}^{N \times N \times T-1}$, size: 11.5pt)
    }"#;
    let pages = compare(src);
    assert!(pages[0].contains("draw-label"));
}

#[test]
fn graphics_gallery_matches_across_print_adapters() {
    let pages = compare(include_str!("../../../examples/graphics.notum"));
    assert_eq!(pages.len(), 36);
    let mut panels = 0;
    let mut labels = 0;
    let mut formulas = 0;
    for (index, page) in pages.iter().enumerate() {
        let id = if index == 25 {
            "mf-tvart".to_owned()
        } else {
            format!("ref-{}a", index + 1)
        };
        assert!(page.contains(&format!(r#"data-block="{id}""#)), "{id}");
        let svg = roxmltree::Document::parse(page).unwrap();
        for node in svg.descendants() {
            match node.attribute("data-role") {
                Some("vector") => panels += 1,
                Some("draw-label") => {
                    labels += 1;
                    let text = node.attribute("aria-label").unwrap();
                    assert!(!text.is_empty());
                    if text.starts_with('$') {
                        formulas += 1;
                    }
                }
                _ => {}
            }
        }
    }
    assert_eq!((panels, labels, formulas), (54, 908, 664));
}

#[test]
fn research_typography_and_drawing_match_both_pdf_adapters() {
    let source = r##"@theme(article) {
        equation { size: 12pt, tag_size: 8pt, space_before: 2pt, space_after: 4pt }
        theorem { size: 11pt, leading: 13pt }
    }
    @page(font: pagella, math_font: pagella, margin_x: 24mm, margin_y: 18mm,
          running_size: 8pt, running_face: regular, running_gap: 12pt,
          header_left: "Left", header_center: "Centre", header_right: "{page}",
          footer_left: "Foot", footer_center: off, footer_right: "{pages}", link_color: "#000073")
    @master(flip) { header_left: "{page}", header_right: off }
    @abstract(inset: 24pt) { Example abstract }
    @section(text_align: center) { Theory }
    @theorem(name: "Lemma", counter: shared, numbering: section, id: first) { First. }
    @theorem(name: "Claim", counter: shared, numbering: section, title: "Bound") { See @ref(first). }
    @equation { \int_0^1 x^2 dx = \frac{1}{3} }
    @pagebreak(master: flip)
    @draw(detail: high, alt: "Two marks") {
        @path("M 0 0 L 40 20", name: mark)
        @usepath(mark, dx: 10, dy: 10, color: teal)
        @label((10, 20), $x$)
    }"##;
    let pages = compare(source);
    assert_eq!(pages.len(), 2);
    assert!(pages[0].contains("Claim 1.2 (Bound)."));
    assert!(pages[0].contains("#000073"));
    assert!(pages[0].contains("Left") && !pages[1].contains("Left"));
    assert!(pages[1].contains("Centre"));
    let html = notum_html::export(&parse_spanned(source).unwrap(), Path::new(".")).unwrap();
    for needle in [
        "NotumMath",
        "NotumText",
        "article a{color:#000073}",
        "font-size:8pt",
        "margin-top:2pt",
        "<strong>Lemma 1.1.",
    ] {
        assert!(html.contains(needle), "{needle}");
    }
}

#[test]
fn electrical_diagrams_keep_pins_math_and_connections_across_exports() {
    let source = r#"@style(signal) { color: teal, stroke: 1pt }
@draw(id: filter, caption: "Filter and buffer", alt: "A buffered RC filter") {
    @resistor((10,30), (90,30), name: R1, label: $R_1$, style: signal)
    @capacitor(R1.b, (90,100), label: "C & <test>", position: left, gap: 32)
    @ground((90,100))
    @junction(R1.b)
    @opamp(U1, (180,40))
    @wire(R1.b, U1.plus)
    @wire(U1.minus, (135,50), (135,90), (230,90), (230,40))
    @wire(U1.out, (280,40))
    @junction((230,40))
    @net((280,40), OUT)
    @net(U1.out, VOUT)
}
See @ref(filter)."#;
    let pages = compare(source);
    let page = roxmltree::Document::parse(&pages[0]).unwrap();
    let data = page
        .descendants()
        .find(|n| n.attribute("data-role") == Some("draw-data"))
        .unwrap();
    let metadata: serde_json::Value = serde_json::from_str(data.text().unwrap()).unwrap();
    let circuit = &metadata["circuit"];
    let parts = &circuit["components"];
    let amp = &parts[3]["pins"];
    assert_eq!(parts[0]["name"], "R1");
    assert_eq!(parts[0]["pins"]["b"], amp["plus"]);
    assert_eq!(parts[1]["pins"]["a"], amp["plus"]);
    assert_ne!(amp["plus"], amp["minus"]);
    assert_eq!(amp["minus"], amp["out"]);
    assert!(page.descendants().any(|node| node.has_tag_name("math")));
    let html = notum_html::export(&parse_spanned(source).unwrap(), Path::new(".")).unwrap();
    for content in [
        "Circuit connections",
        "C &amp; &lt;test&gt;",
        "minus → OUT",
        "out → OUT",
        "OUT = VOUT",
        "gnd → GND",
    ] {
        assert!(html.contains(content), "{content}");
    }
    let report = Document::for_print(parse_spanned(source).unwrap(), Path::new(".")).unwrap();
    let png = notum_svg::Raster::new(&report).unwrap().preview(1).unwrap();
    assert!(png == Document { pages }.preview(1).unwrap());
}

#[test]
fn release_themes_match_across_print_adapters() {
    for theme in ["article", "report", "book", "letter", "slides"] {
        let source = format!(
            "@theme({theme})\n@title {{ Harbour }}\n# Water {{#water}}\nSee [#water] for $x^2$.\n@pagebreak\n- Tide readings\n\n@table {{ Time | Height\nNoon | 3 m }}"
        );
        assert_eq!(compare(&source).len(), 2, "{theme}");
    }
}
