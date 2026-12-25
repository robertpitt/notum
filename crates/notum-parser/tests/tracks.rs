use notum_parser::parse;

#[test]
fn column_percentages_are_validated_against_the_active_count() {
    let paper = parse(
        r#"@columns(2, widths: "30%,70%") {
Before.
@pagebreak(widths: "65%, 35%")
After.
}"#,
    )
    .unwrap();
    assert_eq!(paper.widths.unwrap()[0], 0.3);
    let change = paper.blocks[1].page_change.as_ref().unwrap();
    assert_eq!(change.widths.unwrap()[1], 0.35);
    for bad in [
        "0%,100%",
        "70%,40%",
        "100%",
        "50%,40%,10%",
        "40%,60pt",
        "NaN%,1%",
    ] {
        assert!(
            parse(&format!("@columns(2, widths: \"{bad}\") {{\nText.\n}}")).is_err(),
            "{bad}"
        );
        assert!(
            parse(&format!(
                "@columns(2) {{\nText.\n@pagebreak(widths: \"{bad}\")\nText.\n}}"
            ))
            .is_err(),
            "{bad}"
        );
    }
}
