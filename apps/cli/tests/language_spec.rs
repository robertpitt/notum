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

/// Compile every fenced example alone. Returns the accepted and rejected counts.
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
            check(&source, &location);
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
    // Most page numbers are typed into the artwork, so a spill would misnumber them.
    let doc = Document::from_source(DOCUMENTATION, Path::new(".")).unwrap();
    assert_eq!(doc.pages.len(), 38);
    assert!(examples(DOCUMENTATION, "documentation.notum").0 >= 35);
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
