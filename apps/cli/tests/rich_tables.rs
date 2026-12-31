#[path = "support/pdf.rs"]
mod pdf;

use notum_svg::{Document, font_dir, language::parse_spanned};
use roxmltree::Document as Xml;
use std::{collections::HashSet, path::Path};

#[test]
fn grids_keep_math_styles_and_associations_in_both_pdf_adapters() {
    let src = r#"@table(caption: "Tests", rich: on, align: [left,center,right]) {
Name | @span(2) { Measurements }
@rows(2) { *Batch A* } | $|x|^2$ | **42**
$\frac{a}{b}$ | 23
@span(3) { End }
}"#;
    let parsed = parse_spanned(src).unwrap();
    let root = Path::new(".");
    let html = notum_html::export(&parsed, root).unwrap();
    assert!(html.contains("<em>Batch A</em>") && html.contains("<strong>42</strong>"));
    assert!(html.contains("colspan=\"2\"") && html.contains("rowspan=\"2\""));
    assert!(html.contains("headers=\"column!table-1!0 column!table-1!1\""));
    let (doc, report) = Document::for_output(parsed, root, true).unwrap();
    let svg = &doc.pages[0];
    assert!(svg.contains("aria-colspan=\"2\"") && svg.contains("aria-rowspan=\"2\""));
    assert_eq!(svg.matches("data-header=\"Measurements\"").count(), 5);
    for text in [svg, &html] {
        assert_eq!(text.matches("<math ").count(), 2);
        assert!(text.contains("<mfrac ") && text.contains("<msup "));
    }
    let pdf = notum_pdf::export_placed(&report.pages, &font_dir()).unwrap();
    assert!(pdf == notum_pdf::export(&doc.pages, &font_dir()).unwrap());
    let parsed = lopdf::Document::load_mem(&pdf).unwrap();
    for (role, key) in [(b"TH", "ColSpan"), (b"TD", "RowSpan")] {
        assert!(
            pdf::elements(&parsed, role).any(|cell| {
                cell.get(b"A")
                    .and_then(lopdf::Object::as_dict)
                    .and_then(|attrs| attrs.get(key.as_bytes()))
                    .and_then(lopdf::Object::as_i64)
                    .ok()
                    == Some(2)
            }),
            "missing {key}"
        );
    }
    assert!(!doc.preview(1).unwrap().is_empty());
}

#[test]
fn no_split_inside_a_merged_group_and_repeated_math_ids_are_local() {
    let mut src = String::from(
        "@page(custom,width: 150mm,height: 90mm,margin: 12mm)\n@columns(2) {\n@table(caption: \"Series\", rich: on) {\nName | $x^2$\n",
    );
    for i in 0..46 {
        src.push_str(&format!("@rows(2) {{ Batch{i} }} | A{i}\nB{i}\n"));
    }
    src.push_str("}\n}");
    let (doc, report) =
        Document::for_output(parse_spanned(&src).unwrap(), Path::new("."), true).unwrap();
    assert!(doc.pages.len() > 1);
    assert!(doc.pages[0].matches("role=\"columnheader\"").count() >= 4);
    let mut count = 0;
    for page in &doc.pages {
        let xml = Xml::parse(page).unwrap();
        let mut ids = HashSet::new();
        let mut pending = None;
        for node in xml.descendants() {
            if let Some(id) = node.attribute("id") {
                assert!(ids.insert(id), "{id}");
            }
            if node.attribute("data-kind") == Some("table") {
                let col = node.attribute("data-col").unwrap();
                if node
                    .descendants()
                    .any(|n| n.attribute("aria-rowspan") == Some("2"))
                {
                    assert!(pending.replace(col).is_none());
                    count += 1;
                } else if let Some(previous) = pending.take() {
                    assert_eq!(col, previous);
                    assert_eq!(
                        node.descendants()
                            .filter(|n| n.attribute("role") == Some("cell"))
                            .count(),
                        1
                    );
                }
            }
        }
        assert!(pending.is_none());
    }
    assert_eq!(count, 46);
    assert!(
        notum_pdf::export_placed(&report.pages, &font_dir()).unwrap()
            == notum_pdf::export(&doc.pages, &font_dir()).unwrap()
    );
}

#[test]
fn literal_cells_are_opt_in_and_invalid_spans_are_diagnosed() {
    let old = "@table(caption: \"Prices\") { Item | Cost\n**Sale** | $5 }";
    let formatted = Document::from_source(old, Path::new(".")).unwrap();
    assert!(formatted.pages[0].contains("Sale | $5"));
    let literal = old.replace("@table(", "@table(rich: false, ");
    let doc = Document::from_source(&literal, Path::new(".")).unwrap();
    assert!(doc.pages[0].contains("**Sale** | $5"));
    for body in [
        "@rows(2) { A } | B\nX | Y",
        "A | B\n@span(0) { X }",
        "A | B\n@rows(2) { X } | Y",
        "A | B | C\nX | @rows(2) { Y } | Z\n@span(2) { W }",
        "A | B\n$X | Y",
        "A | B\nX | *Y",
    ] {
        let src = format!("@table(caption: \"Bad\", rich: on) {{\n{body}\n}}");
        assert!(parse_spanned(&src).is_err(), "{src}");
    }
}

#[test]
fn ruled_decimal_tables_keep_styling_and_layout_in_both_print_paths() {
    let src = r#"@theme(article)
@table(caption: "Results", widths: [40%,auto,24mm], rules: grid, padding: 4pt, stripe: on, header: shaded, align: [left,decimal,right], rich: on) {
Name | Value | Count
@rows(2) { Batch A } | 0.125 | **8**
123 | 12
@span(2) { Total } | 20
}"#;
    let parsed = parse_spanned(src).unwrap();
    let html = notum_html::export(&parsed, Path::new(".")).unwrap();
    for needle in [
        "<colgroup>",
        "width:40%",
        "padding:4pt",
        "padding-right:calc",
        "border:0.4pt",
        "background:#edf6f5",
    ] {
        assert!(html.contains(needle), "{needle}");
    }
    let (doc, report) = Document::for_output(parsed, Path::new("."), true).unwrap();
    let page = &doc.pages[0];
    assert!(page.contains("#edf6f5") && page.contains("#d9eeec"));
    let xml = Xml::parse(page).unwrap();
    let offset = |s| {
        xml.descendants()
            .find(|n| n.attribute("role") == Some("cell") && n.attribute("aria-label") == Some(s))
            .unwrap()
            .first_element_child()
            .unwrap()
            .attribute("transform")
            .unwrap()
            .strip_prefix("translate(")
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .parse::<f64>()
            .unwrap()
    };
    assert!((offset("0.125") - offset("123") - 8.5).abs() < 0.1);
    let pdf = notum_pdf::export_placed(&report.pages, &font_dir()).unwrap();
    assert!(pdf == notum_pdf::export(&doc.pages, &font_dir()).unwrap());
}

#[test]
fn wide_automatic_table_repeats_headings_and_keeps_cell_order_in_both_print_paths() {
    let mut source = String::from(
        "@page(custom, width: 85mm, height: 182mm, margin: 12mm)\n@table(caption: \"Observations\", rules: grid, stripe: on, header: shaded) {\nPopulation | Longitude | Latitude | Elevation | Temperature | Precipitation | Visibility\n",
    );
    for i in 0..25 {
        source.push_str(&format!(
            "Region-{i} | 12.40 | 30.12 | 501 | $x_{{{i}}}$ | | **Clear**\n"
        ));
    }
    source.push_str("}\n");
    let parsed = parse_spanned(&source).unwrap();
    let root = Path::new(".");
    let html = notum_html::export(&parsed, root).unwrap();
    assert_eq!(html.matches("<td ").count(), 25 * 7);
    let (doc, report) = Document::for_output(parsed, root, true).unwrap();
    assert!(doc.pages.len() > 1);
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    assert_eq!(
        doc.pages
            .concat()
            .matches("data-kind=\"table-caption\"")
            .count(),
        1
    );
    let mut records = Vec::new();
    let raster = notum_svg::Raster::new(&report).unwrap();
    for (i, page) in doc.pages.iter().enumerate() {
        let sheet = &report.pages[i];
        let margin = 12. * 72. / 25.4 - 0.001;
        let mut left = margin;
        for line in sheet.lines.iter().filter(|line| line.role == "table") {
            let b = &line.bounds;
            assert!(b.x >= left && b.x + b.width <= sheet.width - margin);
            assert!(b.y >= margin && b.y + b.height <= sheet.height - margin);
            left = b.x + b.width - 0.001;
        }
        let xml = Xml::parse(page).unwrap();
        let mut rows = xml
            .descendants()
            .filter(|n| n.attribute("role") == Some("row"));
        let header = rows.next().unwrap();
        assert_eq!(header.attribute("aria-rowindex"), Some("1"));
        assert_eq!(
            header
                .children()
                .filter(|c| c.attribute("role") == Some("columnheader"))
                .count(),
            7
        );
        let previous = records.len();
        for row in rows {
            let cells: Vec<_> = row
                .children()
                .filter(|c| c.attribute("role") == Some("cell"))
                .collect();
            assert_eq!(cells.len(), 7);
            records.push(cells[0].attribute("aria-label").unwrap().to_owned());
            assert!(cells[4].descendants().any(|n| n.has_tag_name("math")));
        }
        assert!(previous < records.len());
        assert!(raster.preview(i + 1).unwrap() == doc.preview(i + 1).unwrap());
    }
    assert_eq!(
        records,
        (0..25).map(|n| format!("Region-{n}")).collect::<Vec<_>>()
    );
    let pdf = notum_pdf::export_placed(&report.pages, &font_dir()).unwrap();
    assert!(pdf == notum_pdf::export(&doc.pages, &font_dir()).unwrap());
    let file = lopdf::Document::load_mem(&pdf).unwrap();
    assert_eq!(pdf::elements(&file, b"TD").count(), 25 * 7);
    assert_eq!(pdf::elements(&file, b"TH").count(), doc.pages.len() * 7);
}

#[test]
fn invalid_table_options_and_oversized_locked_columns_are_errors() {
    for option in [
        r#"widths: [30%]"#,
        r#"widths: [45%,65%]"#,
        r#"widths: [380pt,auto]"#,
        r#"widths: [600pt,auto]"#,
        "rules: thick",
        "padding: -1pt",
        "stripe: maybe",
        "header: off",
    ] {
        let src = format!(
            "@page(A5, margin: 16mm)\n@table(caption: \"Sizes\", {option}) {{ A | B\nX | Y }}"
        );
        assert!(
            Document::from_source(&src, Path::new(".")).is_err(),
            "{option}"
        );
    }
}

#[test]
fn boolean_aliases_preserve_table_rendering() {
    let source = "@table(stripe: true, rich: false) { A | B\nX | 1\nY | 2 }";
    let old = source.replace("true", "on").replace("false", "off");
    let render = |src: &str| Document::from_source(src, Path::new(".")).unwrap().pages;
    assert_eq!(render(source), render(&old));
}

#[test]
fn fractions_share_the_space_left_after_fixed_lengths() {
    let src = "@row { @box(width: 2fr) { First } @box(width: fill) { Last } }\n@table(widths: [20mm, 1fr, 2fr]) { A | B | C\nX | Y | Z }";
    let parsed = parse_spanned(src).unwrap();
    let widths = &parsed.paper.blocks[0].container.as_ref().unwrap().widths;
    assert!((widths[0] - 2. / 3.).abs() < 1e-8);
    let root = Path::new(".");
    let html = notum_html::export(&parsed, root).unwrap();
    assert!(html.contains("container-type:inline-size"));
    assert_eq!(html.matches("cqi - ").count(), 2);
    assert!(html.contains("width:calc(33.") && html.contains("width:calc(66."));
    let (doc, report) = Document::for_output(parsed, root, true).unwrap();
    assert_eq!(doc.pages.len(), 1);
    assert!(
        notum_pdf::export_placed(&report.pages, &font_dir()).unwrap()
            == notum_pdf::export(&doc.pages, &font_dir()).unwrap()
    );
}

#[test]
fn mixed_authoring_preserves_links_and_both_pdf_paths() {
    let source = "@page(margin: 20mm)\n@outline(sections)\n# Menu\n- First\n  3. **Read *these* [notes](#menu) about $x$**\n     before serving\n- Next\n\n| Item | Cost |\n| --- | ---: |\n| **Tea** | $5 to $10 |\n| *Coffee* | $x^2$ |";
    let parsed = parse_spanned(source).unwrap();
    let (doc, report) = Document::for_output(parsed, Path::new("."), true).unwrap();
    assert!(doc.pages[0].contains("href=\"#section-1\""));
    assert!(doc.pages[0].contains("Tea | $5 to $10"));
    assert!(
        notum_pdf::export_placed(&report.pages, &font_dir()).unwrap()
            == notum_pdf::export(&doc.pages, &font_dir()).unwrap()
    );
}
