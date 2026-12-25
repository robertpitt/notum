//! One manuscript exercises parsing, pagination, rendering and the public CLI.
use notum_svg::{
    Document, Result,
    language::{Rgb, Sources, TextFace, parse, parse_spanned},
    render,
};
use roxmltree::Document as Xml;
use std::{collections::HashSet, path::Path, process::Command};

const SOURCE: &str = include_str!("../../../examples/kitchen-sync.notum");
const FILE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../examples/kitchen-sync.notum"
);

// Section, text columns and vector figures in reading order.
const TOPICS: [(&str, u8, usize); 24] = [
    ("sec:type", 1, 1),
    ("sec:system", 1, 2),
    ("sec:layout", 2, 2),
    ("sec:seats", 1, 1),
    ("sec:cards", 3, 1),
    ("sec:pass", 2, 2),
    ("sec:math", 2, 0),
    ("sec:notation", 1, 0),
    ("sec:routes", 1, 1),
    ("sec:dispatch", 1, 0),
    ("pass", 2, 0),
    ("sec:charts", 1, 6),
    ("sec:axes", 1, 6),
    ("sec:plots", 1, 6),
    ("sec:curves", 1, 5),
    ("sec:graphs", 1, 10),
    ("sec:trees", 1, 8),
    ("sec:networks", 1, 10),
    ("sec:drawing", 1, 5),
    ("sec:plans", 1, 5),
    ("sec:art", 2, 2),
    ("sec:scale", 1, 1),
    ("sec:book", 3, 1),
    ("sec:key", 2, 0),
];
const LINKS: usize = 112;

#[test]
fn standalone_article_covers_the_language() {
    let paper = parse(SOURCE).unwrap();
    assert_eq!(paper.template, "article");
    assert_eq!((paper.width_mm, paper.height_mm), (210., 297.));
    assert!(!paper.optical && !paper.headwords && !paper.hyphenate);
    assert!(paper.features.is_empty() && paper.grid_pt.is_none() && paper.dropcap.is_none());
    assert_eq!(paper.margin_mm, 15.);
    for (topic, _, _) in TOPICS {
        let heading = paper.blocks.iter().find(|b| b.id == topic).unwrap();
        assert_eq!(heading.kind, "section");
        assert_eq!(heading.size_pt, Some(29.));
        assert_eq!(heading.leading_pt, Some(39.));
        assert_eq!(heading.face, Some(TextFace::Bold));
        assert_eq!(heading.color, Some(Rgb([0x10, 0x2e, 0x38])));
        assert_eq!(heading.space_after_pt, Some(6.));
    }
    assert_eq!(
        paper
            .blocks
            .iter()
            .filter_map(|b| b.language.as_deref())
            .collect::<Vec<_>>(),
        ["ar", "zh-Hans"]
    );
    assert!(matches!(paper.sources, Some(Sources::Inline(_))));
    assert_eq!(paper.columns, 1);
    assert!(paper.full_width_references);
    let count = |kind: &str| paper.blocks.iter().filter(|b| b.kind == kind).count();
    for (kind, n) in [
        ("title", 1),
        ("byline", 1),
        ("abstract", 1),
        ("chapter", 2),
        ("appendix", 1),
        ("index", 1),
        ("index-entry", 23),
        ("margin", 3),
        ("section", 26),
        ("subsection", 8),
        ("subsubsection", 1),
        ("theorem", 1),
        ("proof", 1),
        ("pagebreak", TOPICS.len() - 1),
        ("columnbreak", 8),
        ("footnote", 1),
        ("equation", 39),
        ("figure", 76),
        ("code", 35),
        ("table", 2),
        ("bibliography", 1),
    ] {
        assert_eq!(count(kind), n, "{kind}");
    }
    for (key, _) in paper.blocks.iter().filter_map(|b| b.image.as_ref()) {
        assert!(
            key.starts_with("data:image/png;base64,")
                || key.starts_with("data:image/svg+xml;base64,")
        );
    }
    let cites: Vec<_> = paper.blocks.iter().flat_map(|b| &b.cites).collect();
    assert_eq!(cites.len(), 7);
    assert!(cites.iter().any(|c| c.keys.len() > 1));
    assert!(cites.iter().any(|c| c.page.as_deref() == Some("12")));
}

fn verify_links(doc: &Document) -> Result<usize> {
    let mut ids = HashSet::new();
    let mut targets = vec![];
    let mut forward = false;
    let mut backward = false;
    for (i, svg) in doc.pages.iter().enumerate() {
        let file = format!("notum-{}.svg", i + 1);
        let page = Xml::parse(svg)?;
        for node in page.descendants().filter(|n| n.is_element()) {
            if let Some(id) = node.attribute("id") {
                assert!(ids.insert(format!("{file}#{id}")), "duplicate {file}#{id}");
            }
            if node.has_tag_name("a") {
                let href = node.attribute("href").unwrap();
                let dest = if href.starts_with('#') {
                    format!("{file}{href}")
                } else {
                    let dest: usize = href
                        .strip_prefix("notum-")
                        .unwrap()
                        .split_once(".svg#")
                        .unwrap()
                        .0
                        .parse()?;
                    forward |= dest > i + 1;
                    backward |= dest < i + 1;
                    href.to_owned()
                };
                targets.push(dest);
            }
        }
    }
    for link in &targets {
        assert!(ids.contains(link), "broken link {link}");
    }
    assert!(
        forward && backward,
        "expected cross-page navigation in both directions"
    );
    Ok(targets.len())
}

#[test]
fn each_topic_starts_on_its_own_page_and_previews_match_the_svg() -> Result<()> {
    let doc = Document::compile(Path::new(FILE))?;
    let paper = parse(SOURCE)?;
    assert_eq!(doc.pages.len(), TOPICS.len());
    assert_eq!(verify_links(&doc)?, LINKS);
    assert!(doc.pages[8].contains("→") && doc.pages[8].contains("↓"));
    assert!(doc.pages[9].contains(r#"data-tag-layout="below""#));
    let mut equations = 0;
    let (mut figures, mut vectors, mut inline, mut cells) = (0, 0, 0, 0);
    for (i, (topic, columns, expected_vectors)) in TOPICS.into_iter().enumerate().rev() {
        let xml = Xml::parse(&doc.pages[i])?;
        assert!(
            xml.descendants()
                .any(|n| n.attribute("data-block") == Some(topic))
        );
        if i > 0 {
            assert!(
                xml.descendants()
                    .any(|n| n.has_tag_name("a")
                        && n.attribute("href") == Some("notum-1.svg#sec:type")),
                "{topic} needs a link back to the guide"
            );
        }
        for line in xml
            .descendants()
            .filter(|n| n.attribute("data-kind") == Some("p"))
        {
            let text = line.attribute("aria-label").unwrap();
            assert!(
                !text.starts_with('[')
                    || !text.as_bytes().get(1).is_some_and(u8::is_ascii_digit)
                    || text.contains(' '),
                "detached citation: {text}"
            );
        }
        let meta: serde_json::Value = serde_json::from_str(
            xml.root_element()
                .first_element_child()
                .unwrap()
                .text()
                .unwrap(),
        )?;
        for (id, index) in meta["order"]
            .as_array()
            .unwrap()
            .iter()
            .zip(meta["source_indices"].as_array().unwrap())
        {
            let index = index.as_u64().unwrap() as usize;
            if let Some(block) = paper.blocks.get(index) {
                assert_ne!(block.kind, "pagebreak");
                assert_eq!(block.id, id.as_str().unwrap());
            }
        }
        let mut keys = std::collections::BTreeSet::new();
        for item in meta["citations"].as_array().unwrap() {
            assert!(meta["order"].as_array().unwrap().contains(&item["id"]));
            for k in item["keys"].as_array().unwrap() {
                keys.insert(k.as_str().unwrap());
            }
        }
        keys.extend(
            xml.descendants()
                .filter_map(|e| e.attribute("data-block")?.strip_prefix("bib-")),
        );
        assert_eq!(
            meta["bibliography"]
                .as_array()
                .unwrap()
                .iter()
                .map(|entry| entry[0].as_str().unwrap())
                .collect::<std::collections::BTreeSet<_>>(),
            keys
        );
        assert_eq!(
            meta["order"].as_array().unwrap().len(),
            meta["source_indices"].as_array().unwrap().len()
        );
        if i + 1 < doc.pages.len() {
            assert!(
                !meta["destinations"]
                    .as_object()
                    .unwrap()
                    .contains_key("bibliography")
            );
        } else {
            assert_eq!(keys.len(), 5);
        }
        let present: HashSet<_> = xml
            .descendants()
            .filter_map(|n| n.attribute("data-col"))
            .map(|col| col.parse::<u8>().unwrap())
            .filter(|&col| col > 0)
            .collect();
        assert_eq!(present, (1..=columns).collect(), "{topic}");
        let page_vectors = xml
            .descendants()
            .filter(|n| n.attribute("data-role") == Some("vector"))
            .count();
        // Each graphic stays on its intended sheet, including both sides of a row.
        assert_eq!(page_vectors, expected_vectors, "{topic}");
        vectors += page_vectors;
        cells += xml
            .descendants()
            .filter(|n| n.attribute("role") == Some("cell") && n.attribute("data-header").is_some())
            .count();
        inline += xml
            .descendants()
            .filter(|n| n.attribute("data-role") == Some("inline-math"))
            .count();
        equations += xml
            .descendants()
            .filter(|n| {
                n.has_tag_name("math")
                    && !n.ancestors().any(|a| {
                        matches!(
                            a.attribute("data-role"),
                            Some("graph-node" | "graph-edge" | "draw-label" | "plot-label")
                        )
                    })
            })
            .count();
        if topic == "sec:networks" {
            assert_eq!(
                xml.descendants().filter(|n| n.has_tag_name("math")).count(),
                25
            );
        }
        figures += xml
            .descendants()
            .filter(|n| n.has_tag_name("image"))
            .count();
        let png = resvg::tiny_skia::Pixmap::decode_png(&doc.preview(i + 1)?)?;
        assert_eq!(png.data(), render(doc.pages[i].as_bytes())?.data());
    }
    assert_eq!(
        (equations - inline, inline, figures, vectors, cells),
        (39, 10, 1, 75, 49)
    );
    assert!(doc.preview(0).is_err() && doc.preview(TOPICS.len() + 1).is_err());
    Ok(())
}

#[test]
fn showcase_glossary_and_integral() -> Result<()> {
    let doc = Document::compile(Path::new(FILE))?;
    let page = Xml::parse(doc.pages.last().unwrap())?;
    for (headword, translation) in [
        ("Attente", "Wait."),
        ("Départ", "Start."),
        ("Écart", "Gap."),
        ("Envoi", "Dispatch."),
    ] {
        let prefix = format!("{headword} {translation} ");
        let line = page
            .descendants()
            .find(|n| {
                n.attribute("data-kind") == Some("p")
                    && n.attribute("aria-label")
                        .is_some_and(|s| s.starts_with(&prefix))
            })
            .unwrap_or_else(|| panic!("missing glossary entry {headword}"));
        let words = line.first_element_child().unwrap();
        let mut runs = words.children().filter(|n| n.is_element());
        for face in ["#f1-", "#f2-", "#f0-"] {
            let run = runs.next().expect("headword, translation and definition");
            let mut glyphs = run
                .descendants()
                .filter(|n| n.has_tag_name("use"))
                .peekable();
            assert!(glyphs.peek().is_some());
            assert!(glyphs.all(|n| n.attribute("href").unwrap().starts_with(face)));
        }
    }
    let page = Xml::parse(&doc.pages[6])?;
    let limits = page
        .descendants()
        .find(|n| {
            n.has_tag_name("msubsup")
                && n.first_element_child()
                    .is_some_and(|base| base.text() == Some("∫"))
        })
        .expect("integral with both limits");
    let symbols: Vec<_> = limits
        .descendants()
        .filter(|n| n.is_text())
        .filter_map(|n| n.text())
        .collect();
    assert_eq!(symbols, ["∫", "0", "T"]);
    Ok(())
}

#[test]
fn showcase_columns_align_when_a_grid_is_requested() -> Result<()> {
    // Body rows use two nested translations, for row origin and text baseline.
    fn y(node: roxmltree::Node<'_, '_>) -> f64 {
        let translation = node
            .attribute("transform")
            .unwrap()
            .strip_prefix("translate(")
            .unwrap()
            .strip_suffix(')')
            .unwrap();
        translation.split_once(' ').unwrap().1.parse().unwrap()
    }
    // Leave room for the grid to increase leading. Compare equal-sized body
    // text, since the guide mixes small labels, headings and prose in one column.
    let source = SOURCE.replacen(
        "@page(A4, margin: 15mm,",
        "@page(custom, width: 210mm, height: 430mm, margin: 15mm, grid: 12.6pt,",
        1,
    );
    let mut parsed = parse_spanned(&source)?;
    for block in &mut parsed.paper.blocks {
        if block.kind == "p" {
            block.size_pt = Some(10.);
        }
    }
    let doc = Document::from_parsed(parsed, Path::new("."))?;
    assert_eq!(doc.pages.len(), TOPICS.len());
    for ((topic, columns, _), svg) in TOPICS.into_iter().zip(&doc.pages) {
        // The book's three columns contain index entries only.
        if columns == 1 || topic == "sec:book" {
            continue;
        }
        let xml = Xml::parse(svg)?;
        let baselines = |col: &str| {
            xml.descendants()
                .filter(|n| {
                    n.attribute("data-kind") == Some("p") && n.attribute("data-col") == Some(col)
                })
                .map(|n| y(n) + y(n.first_element_child().unwrap()))
                .collect::<Vec<_>>()
        };
        let left = baselines("1");
        let right = baselines("2");
        // Compare all three columns of station cards.
        if columns == 3 {
            assert_eq!(left.len(), 16);
            assert_eq!(left, right);
            assert_eq!(left, baselines("3"));
            continue;
        }
        assert!(!left.is_empty() && !right.is_empty());
        // Figures at column tops may delay the first line by several grid steps.
        for y in left.iter().chain(&right) {
            let steps = (y - left[0]) / 12.6;
            assert!(
                (steps - steps.round()).abs() * 12.6 <= 0.1,
                "baseline at {y} is off grid"
            );
        }
    }
    Ok(())
}

#[test]
fn showcase_long_glossary_keeps_every_entry_and_link_in_order() -> Result<()> {
    const COPIES: usize = 40;
    let start = SOURCE.find("@paragraph(orphans: 4) { **Attente**").unwrap();
    let (entries, _) = SOURCE[start..].split_once("\n\n@bibliography").unwrap();
    let mut expanded = String::new();
    let mut expected = Vec::new();
    for _ in 0..COPIES {
        for entry in entries.split("\n\n") {
            let key = format!("Term{:03}", expected.len() + 1);
            let (options, body) = entry.split_once("{ ").unwrap();
            expanded.push_str(&format!("{options}{{ {key} {body}\n\n"));
            let text = body
                .strip_suffix(" }")
                .unwrap()
                .replace('*', "")
                .replace("[#eq:area]", "Equation (6)")
                .replace("[#fig:clock]", "Figure 73");
            expected.push(format!(
                "{key} {}",
                text.split_whitespace().collect::<Vec<_>>().join(" ")
            ));
        }
    }
    assert_eq!(expected.len(), COPIES * 4);
    let revision = SOURCE.replacen(entries, &expanded, 1);
    let resized = revision.replacen("id: fig:clock,", "id: fig:clock, width: 67%,", 1);
    assert_ne!(revision, resized);
    for revision in [&revision, &resized] {
        let doc = Document::from_source(revision, Path::new("."))?;
        assert!(doc.pages.len() > TOPICS.len());
        let links = verify_links(&doc)?;
        assert_eq!(links, LINKS + (COPIES - 1) * 2);
        let mut actual = Vec::new();
        let mut splits = 0;
        let mut last = None;
        for (page, svg) in doc.pages.iter().enumerate() {
            let xml = Xml::parse(svg)?;
            for line in xml
                .descendants()
                .filter(|n| n.attribute("data-kind") == Some("p"))
            {
                let text = line.attribute("aria-label").unwrap();
                let position = (page, line.attribute("data-col").unwrap().parse::<u8>()?);
                if text.starts_with("Term") {
                    actual.push(text.to_owned());
                } else if let Some(entry) = actual.last_mut() {
                    if last != Some(position) {
                        splits += 1;
                    }
                    entry.push(' ');
                    entry.push_str(text);
                }
                last = Some(position);
            }
        }
        assert_eq!(splits, 0, "short glossary entries must stay together");
        assert_eq!(actual.len(), expected.len());
        for (found, wanted) in actual.iter().zip(&expected) {
            assert_eq!(found, wanted);
        }
        println!(
            "{} pages, {links} links, {splits} entry breaks across columns or pages",
            doc.pages.len()
        );
    }
    Ok(())
}

#[test]
fn revisions_reflow_and_broken_inputs_fail() -> Result<()> {
    let revision = SOURCE
        .replace("\n@bibliography\n", "\n@bibliography(style: apa)\n")
        .replace("@pagebreak(columns: 2", "@pagebreak(columns: 1")
        .replace("@pagebreak(columns: 3", "@pagebreak(columns: 1")
        .replace("widths: [36%, 64%]", "columns: 1")
        .replace("float: next", "float: here")
        .replace("@columns(3)", "@columns(1)")
        .replace("\n@columnbreak\n", "\n");
    let document = Document::from_source(&revision, Path::new("."))?;
    assert!(document.pages.iter().all(|p| !p.contains("data-col=\"2\"")));
    assert!(document.pages.iter().any(|p| p.contains("2023a")));
    verify_links(&document)?;
    for (old, new, reason) in [
        ("[@pass, p. 12]", "[@missing]", "unknown citation missing"),
        ("fig:pairs", "fig:clock", "duplicate label"),
        ("[#eq:gap]", "[#lost]", "unknown reference lost"),
        ("id: fig:clock,", "id: fig:clock, width: 125%,", "width"),
        ("\\sum", "\\unsupported", "unsupported"),
        ("}\n\n@title", "\n@title", "closing brace"),
    ] {
        assert!(SOURCE.contains(old), "missing revision anchor {old}");
        let err = Document::from_source(&SOURCE.replace(old, new), Path::new("."))
            .err()
            .expect("invalid revision accepted");
        assert!(err.to_string().contains(reason), "{err}");
    }
    Ok(())
}

#[test]
fn benchmark_checks_the_actual_manuscript() -> Result<()> {
    let command = || Command::new(env!("CARGO_BIN_EXE_notum"));
    let result = command().args(["bench", FILE, "--runs", "2"]).output()?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let data: serde_json::Value = serde_json::from_slice(&result.stdout)?;
    assert_eq!(data["pages"], TOPICS.len());
    assert_eq!(data["svg_sha256"].as_str().unwrap().len(), 64);
    assert_eq!(data["samples_ms"].as_array().unwrap().len(), 2);
    assert!(data["ms"]["total"]["median"].as_f64().unwrap() > 0.);
    for args in [
        ["bench", FILE, "--runs", "0"],
        ["build", FILE, "--format", "pdf,other"],
        ["preview", "compiled.pdf", "--page", "1"],
    ] {
        assert!(!command().args(args).output()?.status.success());
    }
    Ok(())
}

#[test]
fn command_outputs_and_failed_revision() -> Result<()> {
    // Copy only the manuscript into an empty directory. No checkout-relative assets.
    let dir = std::env::temp_dir().join(format!("notum-kitchen-{}", std::process::id()));
    std::fs::create_dir(&dir)?;
    let file = dir.join("revision.notum");
    std::fs::write(&file, SOURCE)?;
    let call = |name: &str, flags: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_notum"))
            .current_dir(&dir)
            .args([name, "revision.notum"])
            .args(flags)
            .output()
    };
    assert!(call("check", &[])?.status.success());
    assert_eq!(std::fs::read_dir(&dir)?.count(), 1);
    for cmd in ["build", "export", "preview"] {
        let result = call(cmd, &[])?;
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
    let pdf_path = dir.join("build/revision/revision.pdf");
    let good = std::fs::read(&pdf_path)?;
    assert!(good.starts_with(b"%PDF-"));
    let multi = call(
        "build",
        &["--format", "png,svg", "--format", "pdf,html", "--replace"],
    )?;
    assert!(
        multi.status.success(),
        "{}",
        String::from_utf8_lossy(&multi.stderr)
    );
    assert_eq!(std::fs::read(&pdf_path)?, good);
    assert!(dir.join("build/revision/revision.html").is_file());
    for n in 1..=TOPICS.len() {
        let svg = std::fs::read(dir.join(format!("build/export/notum-{n}.svg")))?;
        assert_eq!(
            svg,
            std::fs::read(dir.join(format!("build/revision/notum-{n}.svg")))?
        );
        let png = std::fs::read(dir.join(format!("build/revision/revision-{n}.png")))?;
        assert_eq!(
            resvg::tiny_skia::Pixmap::decode_png(&png)?.data(),
            render(&svg)?.data()
        );
    }
    assert!(dir.join("build/preview/revision-1.png").is_file());
    assert!(!call("export", &[])?.status.success());
    std::fs::write(&file, SOURCE.replace("[@pass, p. 12]", "[@missing]"))?;
    let broken = call("build", &["--replace"])?;
    assert!(!broken.status.success());
    assert!(String::from_utf8_lossy(&broken.stderr).contains("unknown citation missing"));
    assert_eq!(std::fs::read(&pdf_path)?, good);
    std::fs::write(&file, "A plate\r\nÉcart @ref(\"lost\").")?;
    let check = call("check", &[])?;
    assert!(!check.status.success());
    let diagnostic = String::from_utf8(check.stderr)?;
    assert!(
        diagnostic.contains("revision.notum:2:7: unknown reference lost"),
        "{diagnostic}"
    );
    std::fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
fn advanced_layout_and_scripts_survive_the_complete_manuscript() -> Result<()> {
    let source = SOURCE.replacen(
        SOURCE.lines().find(|line| line.starts_with("@page(")).unwrap(),
        r#"@page(A4, margin: 15mm, headwords: auto, tab: "K", side_note: "Vol. 01", optical: true, dropcap: 2)"#,
        1,
    );
    let doc = Document::from_source(&source, Path::new("."))?;
    let mut tags = vec![];
    let mut chinese = String::new();
    let mut arabic = Vec::new();
    for svg in &doc.pages {
        let page = Xml::parse(svg)?;
        for role in ["tab", "sidenote"] {
            assert!(
                page.descendants()
                    .any(|n| n.attribute("data-kind") == Some(role)),
                "missing {role}"
            );
        }
        for row in page.descendants().filter(|n| n.has_attribute("data-block")) {
            let text = row.attribute("aria-label").unwrap();
            if row.attribute("data-kind") == Some("equation") {
                tags.push(text.to_owned());
            }
            if let Some(group) = row.first_element_child() {
                match group.attribute("lang") {
                    Some("ar") => {
                        assert_eq!(group.attribute("data-direction"), Some("rtl"));
                        assert!(group.descendants().any(|e| e.has_attribute("data-cluster")));
                        arabic.push(text.to_owned());
                    }
                    Some("zh-Hans") => chinese.push_str(text),
                    _ => {}
                }
            }
        }
    }
    assert_eq!(
        &tags[6..],
        [
            "(I)", "(A)", "(B)", "(C)", "(D)", "(E)", "(F)", "(G)", "(H)", "(J)", "(V)", "(RMS)",
            "(S)", "(T)", "(M)", "(Var)", "(GM)", "(Log)", "(Odds)", "(Sum)", "(Late)", "(Flow)",
            "", "(Map)", "(Ker)", "(Seq)", "(Fit)", "(Best)", "(Cost)", "(Time)", "(Slack)",
            "(Retry)", "(38)"
        ]
    );
    assert!(SOURCE.contains(&arabic.join(" ")) && arabic.join(" ").contains("4 دقائق"));
    assert!(SOURCE.contains(&chinese) && chinese.contains("四分钟"));
    assert!(doc.pages[0].contains(r#"data-role="dropcap""#));
    // The cards have justified text with punctuation on a column edge.
    assert!(doc.pages[4].contains("data-optical="));
    assert!(
        doc.pages
            .last()
            .unwrap()
            .contains(r#"data-role="running-headwords" aria-label="Attente – Envoi""#)
    );
    Ok(())
}
