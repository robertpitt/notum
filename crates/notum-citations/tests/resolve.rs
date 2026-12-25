use notum_citations::{References, resolve};
use notum_parser::parse;

const BIB: &str = r#"
@book{a, author={Able, Alice}, title={Late Service}, year={2023}, publisher={East}}
@book{z, author={Zulu, Zoe}, title={Early Service}, year={2024}, publisher={West}}
@book{x, author={Other, Olive}, title={Uncited}, year={2025}, publisher={South}}
"#;

fn cite(style: &str) -> References {
    let paper = parse(&format!(
        r#"@sources("works.bib")
First [@z, p. 12].

Together [@z; @a].
@bibliography(style: {style})"#
    ))
    .unwrap();
    resolve(&paper.blocks, BIB, &paper.style).unwrap()
}

#[test]
fn ieee_uses_first_citation_order_and_preserves_locator() {
    let refs = cite("ieee");
    assert_eq!(refs.citations, ["[1, p. 12]", "[1], [2]"]);
    assert_eq!(refs.parts[0][0].0, 0);
    assert_eq!(refs.parts[1][0].0, 0);
    assert_eq!(refs.parts[1][1].0, 1);
    let keys: Vec<_> = refs.entries.iter().map(|(key, _)| key.as_str()).collect();
    assert_eq!(keys, ["z", "a"]);
}

#[test]
fn apa_links_reordered_text_to_original_keys() {
    let refs = cite("apa");
    assert_eq!(
        refs.citations,
        ["(Zulu, 2024, p. 12)", "(Able, 2023; Zulu, 2024)"]
    );
    let group = &refs.parts[1];
    assert_eq!(group.len(), 2);
    assert_eq!(group[0].0, 1);
    assert!(group[0].1.contains("Able"));
    assert_eq!(group[1].0, 0);
    assert!(group[1].1.contains("Zulu"));
    let keys: Vec<_> = refs.entries.iter().map(|(key, _)| key.as_str()).collect();
    assert_eq!(keys, ["a", "z"]);
}

#[test]
fn missing_key_reports_the_originating_block_line() {
    let paper = parse("@sources(\"works.bib\")\n\nSee [@z; @missing].\n@bibliography").unwrap();
    let error = resolve(&paper.blocks, BIB, "ieee")
        .err()
        .expect("missing citation accepted");
    assert_eq!(error.to_string(), "line 3: unknown citation missing");
}
