use notum_citations::resolve;
use notum_parser::{ParseError, parse};

const BIB: &str = r#"
@book{a, author={Able, Alice}, title={Early Work}, year={2023}, publisher={East}}
@book{z, author={Zulu, Zoe}, title={Late Work}, year={2024}, publisher={West}}
@book{b, author={Able, Alice}, title={Other Work}, year={2023}, publisher={East}}"#;

#[test]
fn missing_key_uses_the_authored_position_even_after_a_multibyte_edit() {
    let src = "@sources(\"bib.bib\")\r\n  Première ligne\r\nÉté  [@a; @absent].\r\n@bibliography";
    let paper = parse(src).unwrap();
    let failure = resolve(&paper.blocks, BIB, "ieee").err().unwrap();
    let err = failure.downcast_ref::<ParseError>().unwrap();
    assert_eq!(&src[err.span.clone()], "absent");
    assert_eq!((err.line, err.column), (3, 12));
}

#[test]
fn every_member_of_a_numeric_range_remains_linkable() {
    let paper =
        parse("@sources(\"bib.bib\")\nSee [@z; @a; @b], again [@a].\n@bibliography").unwrap();
    let refs = resolve(&paper.blocks, BIB, "ieee").unwrap();
    assert_eq!(refs.parts[0].len(), 3);
    assert_eq!(
        refs.parts[0].iter().map(|part| part.0).collect::<Vec<_>>(),
        [0, 1, 2]
    );
    assert_eq!(refs.citations[1], "[2]");
    assert_ne!(refs.occurrences[0].id, refs.occurrences[1].id);
    assert_eq!(refs.occurrences[0].id, paper.blocks[0].cites[0].occurrence);
    assert!(
        refs.styled_entries[0]
            .1
            .iter()
            .any(|r| r.italic && r.text.contains("Late Work"))
    );
}

#[test]
fn apa_preserves_disambiguation_after_reordering() {
    let paper =
        parse("@sources(\"bib.bib\")\nSee [@b; @a] and [@a].\n@bibliography(style: apa)").unwrap();
    let refs = resolve(&paper.blocks, BIB, "apa").unwrap();
    assert_eq!(refs.parts[0].len(), 2);
    assert!(refs.citations[0].contains("2023a") && refs.citations[0].contains("2023b"));
    let repeated = refs.parts[0].iter().find(|(i, _)| *i == 1).unwrap();
    let suffix = if repeated.1.contains("2023b") {
        "2023b"
    } else {
        "2023a"
    };
    assert!(refs.citations[1].contains(suffix));
    assert!(
        refs.entries
            .iter()
            .any(|(key, entry)| key == "a" && entry.contains(suffix))
    );
    assert!(refs.occurrences[0].runs.iter().any(|r| r.entry == Some(1)));
}
