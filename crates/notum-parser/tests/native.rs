//! Keep the v0.1 author contract executable without fonts or a local CLI install.
use notum_parser::parse;
use roxmltree::Document;

#[test]
fn same_word_can_be_a_reference_and_a_citation() {
    let article = parse(
        r#"@sources("refs.bib")
@columns(2) { See @ref("datum") and [@datum].
@section(id: "datum") { Reference level }
A new paragraph.
@bibliography(style: apa)
}"#,
    )
    .unwrap();
    assert_eq!(article.blocks[0].cites[0].keys, ["datum"]);
    assert!(article.blocks[0].text.contains("Section"));
    assert!(!article.full_width_references);
}

#[test]
fn each_survey_equation_can_be_pasted_from_tex() {
    for body in [
        r"d_i=b_i-a_i",
        r"m=\frac{1}{6}\sum_{i=1}^6(d_i-h)",
        r"s=\sqrt{\frac{1}{6}\sum_{i=1}^6(d_i-h-m)^2}",
    ] {
        let document = parse(&format!("@equation {{ {body} }}")).unwrap();
        let math = Document::parse(&document.blocks[0].text).unwrap();
        assert!(math.descendants().any(|elem| elem.has_tag_name("msub")));
        for (command, tag) in [
            (r"\frac", "mfrac"),
            (r"\sqrt", "msqrt"),
            (r"\sum", "munderover"),
        ] {
            assert_eq!(
                math.descendants()
                    .filter(|elem| elem.has_tag_name(tag))
                    .count(),
                body.matches(command).count()
            );
        }
    }
}

#[test]
fn compact_scope_and_diagnostics() {
    let paper = parse("@columns(2) { A short paragraph. }").unwrap();
    assert_eq!(paper.blocks[0].text, "A short paragraph.");
    assert!(parse("@p { Internal names are private }").is_err());
    for bad in [
        r"@equation { \frac{1} }",
        r"@equation { x_i_i }",
        r"@equation { \unknown{x} }",
        r"@columns(2) { text",
        r"@page(A4, margin: 120mm)",
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
}
