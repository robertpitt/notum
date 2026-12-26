//! End-to-end checks against the embedded article fonts.
use notum_layout::typeset;
use notum_parser::parse;
use roxmltree::Document;
use std::path::Path;

fn compile(src: &str) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    typeset(parse(src)?, Path::new("."), Path::new(""))
}

#[test]
fn inline_punctuation_and_aligned_math_survive_placement() {
    let pages = compile(
        r#"@page(A4, template: article, grid: 12.6pt, header: "Methods")
@columns(2) {
    Let $q_i$ be the value at ($t$), where $t > 0$. See @ref("paired").
    @equation(id: "paired", tag: "A") {
        \begin{aligned} x &= 1 \\ y &= 2 \end{aligned}
    }
    @equation { \begin{pmatrix} 1 & 2 \\ 3 & 4 \end{pmatrix} }
}"#,
    )
    .unwrap();
    let page = Document::parse(&pages[0]).unwrap();
    assert_eq!(
        page.descendants()
            .filter(|n| n.attribute("data-role") == Some("inline-math"))
            .count(),
        3
    );
    assert_eq!(
        page.descendants()
            .filter(|n| n.has_tag_name("mtable"))
            .count(),
        2
    );
    assert!(
        page.descendants()
            .any(|n| n.attribute("data-role") == Some("running-header"))
    );
    let text = page
        .descendants()
        .filter(|n| n.attribute("data-kind") == Some("p"))
        .map(|n| n.attribute("aria-label").unwrap())
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        text.contains("(t),") && text.contains("Equation (A)."),
        "{text}"
    );
}

#[test]
fn headers_repeat_and_table_records_stay_in_order() {
    let mut src = r#"@columns(2) {
    @table(id: "observations",caption: "Minute pairs",align: "left,right,center") {
        Ticket | Before | After
"#
    .to_owned();
    for n in 1..=180 {
        src.push_str(&format!("Row{n} | {} | 2\n", n + 3));
    }
    src.push_str("}\n}\n");
    let pages = compile(&src).unwrap();
    assert!(pages.len() > 1);
    let mut next = 1;
    for svg in &pages {
        let page = Document::parse(svg).unwrap();
        let mut col = None;
        for r in page
            .descendants()
            .filter(|n| n.attribute("data-kind") == Some("table"))
        {
            if r.attribute("data-col") != col {
                col = r.attribute("data-col");
                assert_eq!(
                    r.descendants()
                        .filter(|n| n.attribute("role") == Some("columnheader"))
                        .count(),
                    3
                );
            } else {
                let values: Vec<_> = r
                    .descendants()
                    .filter(|n| n.attribute("role") == Some("cell"))
                    .collect();
                assert_eq!(values.len(), 3);
                assert_eq!(
                    values[0].attribute("aria-label").unwrap(),
                    format!("Row{next}")
                );
                assert_eq!(values[2].attribute("data-header"), Some("After"));
                next += 1;
            }
        }
    }
    assert_eq!(next, 181);
}

#[test]
fn short_entries_and_notes_stay_with_their_anchors_across_pages() {
    let mut src = "@page(A4, margin: 20mm, grid: 12.6pt)\n@columns(2) {\n".to_string();
    for n in 0..100 {
        src.push_str(&format!("Entry {n} begins here. This definition should occupy two or three lines and stay in a single column.\n\n"));
    }
    src.push_str("Check the aggregate.\n@footnote { All measurements are illustrative. }\n}\n");
    let pages = compile(&src).unwrap();
    let mut labels = std::collections::HashMap::new();
    let mut notes = 0;
    for (i, svg) in pages.iter().enumerate() {
        let page = Document::parse(svg).unwrap();
        for r in page
            .descendants()
            .filter(|n| n.attribute("data-kind") == Some("p"))
        {
            let col = r.attribute("data-col").unwrap().parse::<usize>().unwrap();
            let key = r.attribute("data-block").unwrap().to_owned();
            if let Some(previous) = labels.insert(key, (i, col)) {
                assert_eq!(previous, (i, col));
            }
            let y = r
                .attribute("transform")
                .unwrap()
                .trim_end_matches(')')
                .split_whitespace()
                .last()
                .unwrap()
                .parse::<f64>()
                .unwrap();
            let step = (y - 20. * 72. / 25.4) / 12.6;
            assert!((step - step.round()).abs() < 0.001);
            if r.attribute("aria-label") == Some("Check the aggregate.") {
                let link = r.descendants().find(|n| n.has_tag_name("a")).unwrap();
                assert_eq!(link.attribute("href"), Some("#footnote-1"));
                let note = page
                    .descendants()
                    .find(|n| n.attribute("id") == Some("footnote-1"))
                    .unwrap();
                assert_eq!(r.attribute("data-col"), note.attribute("data-col"));
                notes += 1;
            }
        }
    }
    assert_eq!(notes, 1);
    assert_eq!(labels.len(), 101);
}

#[test]
fn layout_diagnostics_name_the_offending_line() {
    for src in [
        format!("@columns(2) {{\n{}\n}}", "w".repeat(100)),
        format!("@columns(2) {{\n@equation {{ {} }}\n}}", "x".repeat(100)),
        format!(
            "@columns(2) {{\n@table(caption: \"Wide\") {{ABC | DEF\n 1 | {} }}\n}}",
            "M".repeat(100)
        ),
    ] {
        let err = compile(&src).unwrap_err();
        assert!(err.to_string().starts_with("line 2:"), "{err}");
    }
}

#[test]
fn spanning_vector_keeps_heading_alt_text_and_caption_before_columns_resume() {
    let src = r#"@columns(2) {
Before the schedule.
@section { Today's work }
@figure("data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSIxMDAiIGhlaWdodD0iMjAiPjxyZWN0IHdpZHRoPSI1MCIgaGVpZ2h0PSIyMCIgZmlsbD0iIzAwNjk2NCIvPjwvc3ZnPg==",span: all,alt: "A & B",id: "schedule") { Team schedule. }
After the schedule. See @ref("schedule").
}"#;
    let pages = compile(src).unwrap();
    let page = Document::parse(&pages[0]).unwrap();
    let shape = page
        .descendants()
        .find(|n| n.attribute("id") == Some("schedule"))
        .unwrap();
    assert_eq!(shape.attribute("data-col"), Some("0"));
    assert!(
        shape
            .descendants()
            .any(|n| n.attribute("aria-label") == Some("A & B")
                && n.attribute("data-role") == Some("vector"))
    );
    assert!(
        shape
            .descendants()
            .any(|n| n.attribute("data-role") == Some("caption"))
    );
    assert!(
        page.descendants()
            .any(|n| n.attribute("href") == Some("#schedule"))
    );
    assert_eq!(
        shape.next_sibling_element().unwrap().attribute("data-col"),
        Some("1")
    );
}

#[test]
fn decorative_initial_keeps_logical_text_and_surrounding_lines() {
    let src = format!(
        "@page(A4, dropcap: 3)\n@columns(2) {{\nKitchen service {}\n\nAnother paragraph.\n}}",
        "takes time and preparation. ".repeat(10)
    );
    let pages = compile(&src).unwrap();
    let page = Document::parse(&pages[0]).unwrap();
    let first = page
        .descendants()
        .find(|n| n.attribute("data-kind") == Some("p"))
        .unwrap();
    assert!(
        first
            .attribute("aria-label")
            .unwrap()
            .starts_with("Kitchen service")
    );
    let capitals = page
        .descendants()
        .filter(|n| n.attribute("data-role") == Some("dropcap"))
        .count();
    assert_eq!(capitals, 1);
    let lines = page
        .descendants()
        .filter(|n| n.attribute("data-block") == first.attribute("data-block"))
        .take(3);
    assert!(
        lines
            .into_iter()
            .all(|line| line.attribute("data-col") == Some("1"))
    );
}

#[test]
fn explicit_hyphen_breaks_do_not_add_hyphens_to_logical_text() {
    let word = "column\u{ad}".repeat(20);
    let pages = compile(&format!("@columns(2) {{\n{word}\n}}")).unwrap();
    let page = Document::parse(&pages[0]).unwrap();
    let labels = page
        .descendants()
        .filter(|n| n.attribute("data-kind") == Some("p"))
        .map(|n| n.attribute("aria-label").unwrap())
        .collect::<Vec<_>>();
    assert!(labels.len() > 1);
    assert_eq!(labels.join(""), "column".repeat(20));
}

#[test]
fn opt_in_english_dictionary_breaks_overlong_words_without_changing_text() {
    let word = "internationalization";
    let article = format!("@page(A4, margin: 78mm)\n@columns(2) {{\n{word}\n}}");
    assert!(
        compile(&article)
            .unwrap_err()
            .to_string()
            .contains("overfull")
    );
    let pages = compile(&article.replace("A4,", "A4, hyphenate: en-us,")).unwrap();
    let mut reconstructed = String::new();
    let mut count = 0;
    for svg in &pages {
        let doc = Document::parse(svg).unwrap();
        for line in doc
            .descendants()
            .filter(|n| n.attribute("data-kind") == Some("p"))
        {
            reconstructed.push_str(line.attribute("aria-label").unwrap());
            count += 1;
        }
    }
    assert!(count > 1);
    assert_eq!(reconstructed, word);
}

#[test]
fn shared_grid_survives_figure_resizing() {
    let source = include_str!("../../../examples/kitchen-sync.notum");
    for resized in [false, true] {
        let mut paper = parse(source).unwrap();
        paper.grid_pt = Some(12.6);
        // Keep the same baseline offset for all paragraphs in this test.
        // The guide normally mixes small labels, headings and body text.
        for block in &mut paper.blocks {
            if block.kind == "p" {
                block.size_pt = Some(10.);
            }
        }
        if resized {
            let figure = paper
                .blocks
                .iter_mut()
                .find(|b| b.id == "fig:clock")
                .unwrap();
            figure.image.as_mut().unwrap().1 *= 0.67;
        }
        let pages = typeset(paper, Path::new("."), Path::new("")).unwrap();
        let mut count = 0;
        let mut matches = 0;
        let y = |node: roxmltree::Node<'_, '_>| {
            node.attribute("transform")
                .unwrap()
                .trim_end_matches(')')
                .split_whitespace()
                .last()
                .unwrap()
                .parse::<f64>()
                .unwrap()
        };
        for svg in &pages {
            let page = Document::parse(svg).unwrap();
            let baselines = |col: &str| {
                page.descendants()
                    .filter(|n| {
                        n.attribute("data-kind") == Some("p")
                            && n.attribute("data-col") == Some(col)
                    })
                    .map(|n| y(n) + y(n.first_element_child().unwrap()))
                    .collect::<Vec<_>>()
            };
            let right = baselines("2");
            for left in baselines("1") {
                let delta = right
                    .iter()
                    .map(|v| (left - v).abs())
                    .fold(f64::INFINITY, f64::min);
                if delta <= 6.3 {
                    count += 1;
                    if delta <= 0.1 {
                        matches += 1;
                    }
                }
            }
        }
        assert!(count > 0);
        assert_eq!(matches, count);
        println!(
            "fig:clock resized={resized}, {} pages, {matches}/{count} matched baselines",
            pages.len()
        );
    }
}

#[test]
fn article_opening_wraps_and_bibliography_flows_past_one_page() {
    let mut source = "@page(A4, template: article)\n@sources {\n".to_owned();
    for i in 1..=96 {
        source.push_str(&format!("@book{{ref{i}, title={{Kitchen studies {i}}}, author={{River, Alice}}, publisher={{Town}}, year={{2020}}}}\n"));
    }
    source.push_str(&format!(
        "}}\n@title {{ {} }}\n@author {{ Mira }}\n@author {{ Luca }}\n@columns(2) {{\n",
        "An extended title for the proceedings of the service design workshop ".repeat(3)
    ));
    for i in 1..=96 {
        source.push_str(&format!("See [@ref{i}]. "));
    }
    source.push_str("\n}\n@bibliography(style: ieee)");
    let pages = compile(&source).unwrap();
    let first = Document::parse(&pages[0]).unwrap();
    let opening = |kind: &str| {
        first
            .descendants()
            .filter(|n| n.attribute("data-kind") == Some(kind))
            .count()
    };
    assert!(opening("title") >= 2);
    assert_eq!(opening("byline"), 2);
    let mut entries = std::collections::HashSet::new();
    let mut ref_pages = 0;
    for svg in &pages {
        let page = Document::parse(svg).unwrap();
        let initial = entries.len();
        for r in page
            .descendants()
            .filter(|n| n.attribute("data-kind") == Some("entry"))
        {
            assert_eq!(r.attribute("data-col"), Some("0"));
            entries.insert(r.attribute("data-block").unwrap().to_string());
        }
        ref_pages += usize::from(entries.len() > initial);
    }
    assert!(ref_pages > 1);
    assert_eq!(entries.len(), 96);
}

#[test]
fn overlong_english_words_keep_their_case_and_exact_breaks() {
    let src = "@page(A4, template: article-v1, margin: 78mm, hyphenate: en-us)\n@columns(2) {\nInternationalization characterization INTERNATIONALIZATION representation internationalization\n}";
    let pages = compile(src).unwrap();
    let page = Document::parse(&pages[0]).unwrap();
    let lines: Vec<_> = page
        .descendants()
        .filter(|n| n.attribute("data-kind") == Some("p"))
        .map(|n| n.attribute("aria-label").unwrap())
        .collect();
    assert_eq!(
        lines,
        [
            "International",
            "ization",
            "characteriza",
            "tion",
            "INTERNA",
            "TIONALIZA",
            "TION repre",
            "sentation",
            "international",
            "ization"
        ]
    );
}

#[test]
fn english_hyphenation_can_use_remaining_space_for_a_word_that_fits_on_its_own() {
    let src = "@page(A4, template: article-v1, margin: 78mm, hyphenate: en-us)\n@columns(2) {\nLayout observation\n}";
    let pages = compile(src).unwrap();
    let page = Document::parse(&pages[0]).unwrap();
    let lines = page
        .descendants()
        .filter(|n| n.attribute("data-kind") == Some("p"))
        .collect::<Vec<_>>();
    assert_eq!(lines.len(), 2);
    assert!(
        lines[0]
            .descendants()
            .any(|n| n.attribute("data-continues") == Some("word"))
    );
    assert_eq!(
        lines
            .iter()
            .map(|n| n.attribute("aria-label").unwrap())
            .collect::<String>(),
        "Layout observation"
    );
}

#[test]
fn article_grid_styles_the_title_of_a_cited_book() {
    let src = r#"@page(A4, grid: 12.6pt)
@sources {
    @book{w, title={Waiting}, author={Vale, Ada}, publisher={Town}, year={2025}}
}
See [@w].
@bibliography"#;
    let pages = compile(src).unwrap();
    let page = Document::parse(&pages[0]).unwrap();
    let entry = page
        .descendants()
        .find(|n| n.attribute("data-kind") == Some("entry"))
        .unwrap();
    assert!(entry.attribute("aria-label").unwrap().contains("Waiting"));
    assert!(
        entry
            .descendants()
            .any(|n| n.attribute("href").is_some_and(|h| h.starts_with("#f2-")))
    );
}

#[test]
fn poster_and_custom_pages_keep_margin_content_on_every_page() {
    for (paper, w, h) in [
        ("A3", 297., 420.),
        ("custom, width: 240mm, height: 180mm", 240., 180.),
    ] {
        let src = format!(
            "@page({paper}, template: article-v1, margin: 26mm, side_note: \"A & B\", tab: \"M\")\n@columns(2) {{\n{}\n}}",
            "A sample record.\n\n".repeat(150)
        );
        let pages = compile(&src).unwrap();
        assert!(pages.len() > 1);
        for svg in pages {
            let page = Document::parse(&svg).unwrap();
            for (attr, num) in [("width", w), ("height", h)] {
                let actual = page
                    .root_element()
                    .attribute(attr)
                    .unwrap()
                    .trim_end_matches("pt")
                    .parse::<f64>()
                    .unwrap();
                assert!((actual - num * 72. / 25.4).abs() < 0.001);
            }
            for (role, label) in [("tab", "M"), ("sidenote", "A & B")] {
                assert!(
                    page.descendants()
                        .any(|r| r.attribute("data-kind") == Some(role)
                            && r.attribute("aria-label") == Some(label))
                );
            }
        }
    }
    for bad in [
        "A4, tab: \"AA\"",
        "A4, tab: \"K\", margin: 5mm",
        "custom, width: 50000mm, height: 200mm",
        "custom, height: 100mm",
    ] {
        assert!(parse(&format!("@page({bad})\nBody")).is_err(), "{bad}");
    }
}

#[test]
fn typed_inline_nodes_are_sufficient_for_fixed_layout() {
    let source = include_str!("../../../examples/kitchen-sync.notum");
    let control = compile(source).unwrap();
    let mut paper = parse(source).unwrap();
    for block in &mut paper.blocks {
        // Display MathML and literal code use this field as their canonical
        // payload. Only prose has a redundant legacy spelling to discard.
        if !matches!(block.kind.as_str(), "equation" | "code") {
            block.text.clear();
        }
    }
    let actual = typeset(paper, Path::new("."), Path::new("")).unwrap();
    assert_eq!(actual.len(), control.len());
    for (i, (page, expected)) in actual.iter().zip(control).enumerate() {
        assert!(
            page == &expected,
            "page {} changed without legacy prose",
            i + 1
        );
    }
}

#[test]
fn references_named_math_are_distinct_from_inline_formula_slots() {
    let source = r#"@section(id: "math:0") { Test }
See (@ref("math:0")) and ($x_i$)."#;
    let svg = compile(source).unwrap();
    let page = Document::parse(&svg[0]).unwrap();
    assert_eq!(
        page.descendants()
            .filter(|n| n.attribute("href") == Some("#math:0"))
            .count(),
        1
    );
    assert_eq!(
        page.descendants()
            .filter(|n| n.attribute("data-role") == Some("inline-math"))
            .count(),
        1
    );
}

#[test]
fn grid_paragraphs_do_not_leave_single_lines_across_columns_or_pages() {
    let mut article =
        "@page(custom, width: 140mm, height: 110mm, margin: 14mm, grid: 12.6pt)\n@columns(2) {\n"
            .to_owned();
    for i in 0..28 {
        article.push_str(&format!(
            "Record {i}. {}\n\n",
            "The crew logs the time of the next order. ".repeat(4 + i % 6)
        ));
    }
    article.push('}');
    let pages = compile(&article).unwrap();
    assert!(pages.len() > 3);
    let mut fragments = std::collections::BTreeMap::new();
    for (i, svg) in pages.iter().enumerate() {
        let xml = Document::parse(svg).unwrap();
        for line in xml
            .descendants()
            .filter(|n| n.attribute("data-kind") == Some("p"))
        {
            let id = line.attribute("data-block").unwrap().to_owned();
            let col = line
                .attribute("data-col")
                .unwrap()
                .parse::<usize>()
                .unwrap();
            *fragments.entry((id, i, col)).or_insert(0) += 1;
        }
    }
    assert!(fragments.len() > 28);
    for (owner, lines) in fragments {
        assert!(lines >= 2, "stranded line in {owner:?}");
    }
}

#[test]
fn fixed_pages_preserve_the_exact_mathml_of_compound_displays() {
    let source = r#"@page(A4)
A variable $x_i$ and $\sqrt{t}$.
@equation { \begin{matrix} \frac{x}{2} & y^2 \\ 3 & \sqrt{z} \end{matrix} }
@equation { \begin{bmatrix} 1 & 2 \\ 3 & 4 \end{bmatrix} }
@equation { \begin{pmatrix} a_i & b \\ c & d \end{pmatrix} }
@equation(tag: "S") { \begin{aligned} x &= \sum_{i=1}^n q_i \\ y &= \int_0^T q(t)dt \end{aligned} }"#;
    let parsed = notum_parser::parse_spanned(source).unwrap();
    let mut trees = Vec::new();
    for block in &parsed.paper.blocks {
        trees.extend(block.math.iter().map(|t| t.mathml().to_owned()));
        if block.kind == "equation" {
            trees.push(block.text.clone());
        }
    }
    assert_eq!(trees.len(), 6);
    let pages = typeset(parsed.paper, Path::new("."), Path::new("")).unwrap();
    let mut recovered = Vec::new();
    for svg in &pages {
        let xml = Document::parse(svg).unwrap();
        for math in xml.descendants().filter(|n| n.has_tag_name("math")) {
            recovered.push(&svg[math.range()]);
        }
    }
    assert_eq!(recovered, trees);
}

#[test]
fn each_page_region_has_independent_columns_and_global_links() {
    let pages = compile(
        r#"@title { Guide }
See @ref("end").
@pagebreak(columns: 2)
@paragraph(face: bold, size: 22pt, span: all) { Both columns }
Left.

Right.
@pagebreak
Left.

Right.
@pagebreak(columns: 1)
@section(id: "end") { End }
One.

Two."#,
    )
    .unwrap();
    assert_eq!(pages.len(), 4);
    assert!(pages[0].contains("notum-4.svg#end"));
    for (i, page) in pages.iter().enumerate() {
        assert_eq!(page.contains("data-col=\"2\""), [1, 2].contains(&i));
        assert!(!page.contains("data-kind=\"pagebreak\""));
    }
    let xml = Document::parse(&pages[1]).unwrap();
    let span = xml
        .descendants()
        .find(|node| node.attribute("aria-label") == Some("Both columns"))
        .unwrap();
    assert_eq!(span.attribute("data-col"), Some("0"));
    assert!(
        span.first_element_child()
            .unwrap()
            .attribute("transform")
            .unwrap()
            .ends_with(" 22)")
    );
}

#[test]
fn explicit_break_before_full_width_references() {
    let pages = compile(
        r#"@sources {
@book{ref, title={Sample}, author={River, Ann}, year={2024}, publisher={Tree}}
}
Read this [@ref].
@pagebreak
@bibliography(style: ieee)"#,
    )
    .unwrap();
    assert_eq!(pages.len(), 2);
    assert!(pages[0].contains("notum-2.svg#bib-ref"));
    assert!(pages[1].contains("References"));
}

fn paragraph_columns(page: &str) -> Vec<u8> {
    Document::parse(page)
        .unwrap()
        .descendants()
        .filter(|n| n.attribute("data-kind") == Some("p"))
        .map(|n| n.attribute("data-col").unwrap().parse().unwrap())
        .collect()
}

#[test]
fn flowing_columns_balance_and_respect_manual_boundaries() {
    let source = "@columns(3) {\nA.\n\nB.\n\nC.\n\nD.\n\nE.\n\nF.\n}";
    let pages = compile(source).unwrap();
    assert_eq!(paragraph_columns(&pages[0]), [1, 1, 2, 2, 3, 3]);
    let pages = compile(&source.replace("(3)", "(3, balance: off)")).unwrap();
    assert_eq!(paragraph_columns(&pages[0]), [1; 6]);
    let pages = compile(&source.replace("(3)", "(6)")).unwrap();
    assert_eq!(paragraph_columns(&pages[0]), [1, 2, 3, 4, 5, 6]);

    let pages =
        compile("@columns(3) {\nA.\n@columnbreak\nB.\n\nC.\n@columnbreak\nD.\n@columnbreak\nE.\n}")
            .unwrap();
    assert_eq!(pages.len(), 2);
    assert_eq!(paragraph_columns(&pages[0]), [1, 2, 2, 3]);
    assert_eq!(paragraph_columns(&pages[1]), [1]);
}

#[test]
fn repeated_text_uses_final_page_count_and_resets_at_explicit_breaks() {
    let pages = compile(
        r#"@page(A4, header: "Research {page}", footer: "R & D {page} / {pages}")
First.
@pagebreak(columns: 3, gap: 5mm, header: "Results")
Second.
@columnbreak
Third.
@pagebreak(header: off, footer: off)
Last."#,
    )
    .unwrap();
    assert_eq!(pages.len(), 3);
    assert!(pages[0].contains(r#"aria-label="Research 1""#));
    assert!(pages[1].contains(r#"aria-label="Results""#));
    assert!(pages[1].contains(r#"aria-label="R &amp; D 2 / 3""#));
    assert_eq!(paragraph_columns(&pages[1]), [1, 2]);
    assert!(!pages[2].contains("running-header"));
    assert!(!pages[2].contains("running-footer"));
    let long = "Wide ".repeat(60);
    assert!(
        compile(&format!("@page(A4, footer: \"{long}\")\nText."))
            .unwrap_err()
            .to_string()
            .contains("running footer")
    );
}

#[test]
fn keep_with_next_changes_the_balanced_break() {
    let source = "@columns(2) {\nA.\n@paragraph(keep_next: on) { B. }\nC.\n\nD.\n}";
    let pages = compile(source).unwrap();
    let cols = paragraph_columns(&pages[0]);
    assert_eq!(cols.len(), 4);
    assert_eq!(cols[1], cols[2]);
    assert_ne!(cols[0], cols[3]);
    let pages = compile(&source.replace("on)", "off)")).unwrap();
    assert_eq!(paragraph_columns(&pages[0]), [1, 1, 2, 2]);
}

#[test]
fn explicit_line_limits_keep_a_short_paragraph_together() {
    let words = "Observation repeated. ".repeat(14);
    let loose = format!("@columns(2) {{\n@paragraph(widows: 1, orphans: 1) {{ {words} }}\n}}");
    let split = paragraph_columns(&compile(&loose).unwrap()[0]);
    assert!(split.len() > 3 && split.len() < 16);
    assert!(split.contains(&1) && split.contains(&2));
    for setting in ["widows", "orphans"] {
        let strict = loose.replace(&format!("{setting}: 1"), &format!("{setting}: 16"));
        let joined = paragraph_columns(&compile(&strict).unwrap()[0]);
        assert_eq!(joined, vec![1; split.len()]);
    }
}

#[test]
fn explicit_paragraph_spacing_changes_the_next_baseline_by_points() {
    fn next_baseline(points: u8) -> f64 {
        let pages = compile(&format!(
            "@paragraph(space_after: {points}pt) {{ First. }}\nSecond."
        ))
        .unwrap();
        let doc = Document::parse(&pages[0]).unwrap();
        let transform = doc
            .descendants()
            .find(|n| n.attribute("aria-label") == Some("Second."))
            .unwrap()
            .attribute("transform")
            .unwrap();
        transform
            .split_whitespace()
            .last()
            .unwrap()
            .trim_end_matches(')')
            .parse()
            .unwrap()
    }
    assert!((next_baseline(12) - next_baseline(0) - 12.).abs() < 0.001);
}

#[test]
fn kept_introduction_uses_the_width_of_a_following_span() {
    let pages = compile("@columns(3) {\nA.\n@paragraph(keep_next: on) { Intro. }\n@paragraph(span: all) { Wide. }\nB.\n}").unwrap();
    assert_eq!(paragraph_columns(&pages[0]), [1, 0, 0, 1]);
}
