use notum_svg::{Document, language::parse_spanned};
use std::path::Path;

const SPEC: &str = include_str!("../../../docs/language.notum");
const DOCUMENTATION: &str = include_str!("../../../docs/documentation.notum");

fn check(source: &str, location: &str) {
    let analysis = notum_analysis::analyze(source);
    assert!(
        analysis.diagnostics.is_empty(),
        "{location}: {:?}",
        analysis.diagnostics
    );
    Document::from_source(source, Path::new(".")).unwrap_or_else(|err| panic!("{location}: {err}"));
}

#[test]
fn specification_is_a_complete_manuscript() {
    check(SPEC, "language.notum");
    let parsed = parse_spanned(SPEC).unwrap();
    // Escaping source examples in a formatted cell must leave literal markup
    // for the reader, including both dollar signs around an inline formula.
    let rows = parsed
        .paper
        .blocks
        .iter()
        .filter_map(|block| block.table.as_ref())
        .flat_map(|table| &table.rows);
    for sample in ["$5 to $10", "$2x + 1$", "${x}_{i}$", "${count} people"] {
        assert!(
            rows.clone()
                .any(|row| row.iter().any(|cell| cell == sample)),
            "missing literal {sample}"
        );
    }
    let article = notum_html::export(&parsed, Path::new(".")).unwrap();
    assert!(article.contains("Notum Language Specification"));

    // The second page must contain exactly one generated link per section,
    // in reading order, even when a heading is renamed or moved.
    let contents = article.split(r#"<hr class="pagebreak"/>"#).nth(1).unwrap();
    let sections = parsed
        .paper
        .blocks
        .iter()
        .filter(|b| matches!(b.kind.as_str(), "section" | "subsection"));
    assert_eq!(contents.matches("<a ").count(), sections.clone().count());
    let mut remaining = contents;
    for section in sections {
        let number = section.prefix.trim();
        let title = section.text.strip_prefix(&section.prefix).unwrap();
        let id = section.authored_label.as_ref().expect("section label");
        let entry = format!(r##"<a href="#{id}">Section {number}</a> — {title}"##);
        remaining = remaining
            .split_once(&entry)
            .unwrap_or_else(|| panic!("missing or misplaced contents entry for {title}"))
            .1;
    }
    for link in article.split("href=\"#").skip(1) {
        let id = link.split_once('"').unwrap().0;
        assert!(
            article.contains(&format!("id=\"{id}\"")),
            "missing destination {id}"
        );
    }
}

// Some handbook rows build on earlier rows or show the contents of several files.
// Supply those dependencies explicitly so every listing is still checked.
fn handbook_example(source: &str, location: &str) {
    let base = Path::new("tests/fixtures/handbook");
    let press = "@data(id: press) {\nRun | Sheets\nA | 20\nB | 60\nC | 40\n}";
    let pocket = "@master(pocket) { paper: A6, margin: 12mm }\n@page(master: pocket)\nProof";
    let books = "@sources {\n@book{bell, author={Bell, Ada}, title={Type on Paper}, year={2024}}\n@book{reed, author={Reed, May}, title={Ink}, year={2025}}\n}";
    let sample = match source {
        s if s.starts_with("See ") && (s.contains("#paper)") || s.contains("@ref(paper")) => {
            format!("# Pages {{#paper}}\n\n{s}")
        }
        s if s.contains("[type size](#type)") => format!("# Type {{#type}}\n# Flow {{#flow}}\n{s}"),
        s if s.starts_with("@sources {") => format!("{s}\nSee [@bell].\n\n@bibliography"),
        s if s.contains("[@bell") && s.contains("@bibliography") => format!("{books}\n{s}"),
        s if s.contains("[@bell") => format!("{books}\n{s}\n@bibliography"),
        s if s.starts_with("@style(large, extends: ink)") => {
            format!("@style(ink) {{ face: italic, color: blue }}\n{s}")
        }
        s if s.starts_with("@data(id: press)") => format!("{s}\n@table(data: press)"),
        s if s.starts_with("@chart(data: press") => format!("{press}\n{s}"),
        s if s.starts_with("@usepath") => {
            format!("@draw {{\n@path(\"M 8 64 Q 8 12 36 12 Z\", name: leaf)\n{s}}}")
        }
        s if ["@point(", "@wire(", "@gate("]
            .iter()
            .any(|p| s.starts_with(p)) =>
        {
            format!("@draw {{\n@canvas(width: 100, height: 80)\n{s}}}")
        }
        s if s.starts_with("@master(wide, extends: pocket)")
            || s.starts_with("@pagebreak(master: pocket") =>
        {
            format!("{pocket}\n\n{s}")
        }
        s if s.starts_with("// book.notum") => {
            let (root, file) = s.split_once("\n// ").unwrap();
            let (name, contents) = file.split_once('\n').unwrap();
            let path = match name {
                "parts/title.notum" | "label.notum" | "parts/page.notum" => base.join(name),
                _ => panic!("missing companion file for {location}"),
            };
            assert_eq!(
                std::fs::read_to_string(path).unwrap(),
                contents,
                "{location}"
            );
            root.to_owned()
        }
        _ => source.to_owned(),
    };
    let analysis = notum_analysis::inspect(&sample, base, notum_assets::SourceKind::Notum, false);
    assert!(
        analysis.diagnostics.is_empty(),
        "{location}: {:?}",
        analysis.diagnostics
    );
    Document::from_source(&sample, base).unwrap_or_else(|err| panic!("{location}: {err}"));
}

/// Compile fenced examples. Returns the accepted and rejected counts.
fn examples(manuscript: &str, name: &str) -> (usize, usize) {
    let mut lines = manuscript.lines().enumerate();
    let (mut valid, mut invalid) = (0, 0);
    while let Some((index, line)) = lines.next() {
        if !matches!(line, "~~~notum" | "~~~invalid") {
            continue;
        }
        let location = format!("{name} line {}", index + 2);
        let mut source = String::new();
        loop {
            let (_, text) = lines.next().expect("unclosed example");
            if text == "~~~" {
                break;
            }
            source.push_str(text);
            source.push('\n');
        }
        if line == "~~~notum" {
            if name == "documentation.notum" {
                handbook_example(&source, &location);
            } else {
                check(&source, &location);
            }
            valid += 1;
        } else {
            assert!(parse_spanned(&source).is_err(), "{location}");
            assert!(
                !notum_analysis::analyze(&source).diagnostics.is_empty(),
                "{location}"
            );
            invalid += 1;
        }
    }
    (valid, invalid)
}

#[test]
fn specification_examples_obey_their_declared_outcomes() {
    let (valid, invalid) = examples(SPEC, "language.notum");
    assert!(valid >= 25 && invalid >= 3);
}

#[test]
fn documentation_and_its_samples_compile() {
    check(DOCUMENTATION, "documentation.notum");
    // Each lesson and reference table is laid out to fit a fixed page.
    let doc = Document::from_source(DOCUMENTATION, Path::new(".")).unwrap();
    assert_eq!(doc.pages.len(), 65);
    let lesson = roxmltree::Document::parse(&doc.pages[22]).unwrap();
    let proofs = lesson.descendants().filter(|node| {
        node.attribute("data-role") == Some("vector") && node.attribute("role") == Some("img")
    });
    assert_eq!(
        proofs
            .filter(|node| node.has_attribute("aria-label"))
            .count(),
        5
    );
    assert_eq!(examples(DOCUMENTATION, "documentation.notum"), (176, 8));
}

#[test]
fn previous_authoring_examples_still_compile() {
    // Retain the original thirty regression inputs independently of editorial changes.
    let samples = include_str!("fixtures/authoring.txt").split("\n// ---\n");
    assert_eq!(samples.clone().count(), 30);
    for (index, source) in samples.enumerate() {
        check(source, &format!("authoring sample {}", index + 1));
    }
}
