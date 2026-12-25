use notum_program::{expand, uses_options};

#[test]
fn named_positionals_respect_each_command_context() {
    let manuscript = r#"@page(margin: 20mm, paper: A4)
@list(type: ordered) { Apples }
@columns(count: 2, balance: true) {
    @figure(caption: "A", source: "image.png", id: fig:one)
    See @ref(label: fig:one).
    @draw { @point(y: 30, name: p, x: 4) }
    @plot { @point(y: 2, x: 3) }
    @chart(data: numbers, caption: "A") {
        @x(field: "Year")
        @line(field: "Cost")
    }
}"#;
    for line in manuscript
        .lines()
        .filter(|line| line.contains('(') && !line.contains("@chart("))
    {
        assert!(uses_options(line), "{line}");
    }
    let out = expand(manuscript).unwrap();
    for expected in [
        "@page(A4, margin: 20mm)",
        "@list(ordered)",
        "@columns(2, balance: on)",
        r#"@figure("image.png", caption: "A", id: fig:one)"#,
        "@ref(fig:one)",
        "@point(p, 4, 30)",
        "@point(3, 2)",
        r#"@x("Year")"#,
        r#"@line("Cost")"#,
    ] {
        assert!(out.text.contains(expected), "{expected} in {}", out.text);
    }
}

#[test]
fn bound_options_and_styles_have_the_same_vocabulary() {
    let manuscript = r#"@let draft = false
@let sizes = [40%, 60%]
@let columns = ["left", "decimal"]
@let features = {liga: true, kern: false}
@style paper for page { paper: A3, optical: false }
@style narrow for columns { count: 2, balance: true }
@style pair for grid { widths: [1fr, 3fr], regions: [[a, b]] }
@page(style: paper, features: features)
@columns(style: narrow) { C }
@columns(3, style: narrow) { D }
@table(data: values, stripe: draft, widths: sizes, align: columns)
@columns(widths: [auto, fill]) { F }
@pagebreak(widths: [25%, 1fr, 2fr])
@grid(style: pair) {
    @region(name: a) { A }
    @region(name: b) { B }
}"#;
    let out = expand(manuscript).unwrap();
    for expected in [
        r#"@page(A3, features: "kern=0,liga=1", optical: off)"#,
        "@columns(2, balance: on)",
        "@columns(3, balance: on)",
        r#"@table(data: values, stripe: off, widths: "40%,60%", align: "left,decimal")"#,
        r#"@columns(2, widths: "50%,50%")"#,
        r#"@pagebreak(widths: "25%,25%,50%", columns: 3)"#,
        "@box(width: 25%, tracks: 1)",
        "@box(width: 75%, tracks: 1)",
    ] {
        assert!(out.text.contains(expected), "{expected} in {}", out.text);
    }
}

#[test]
fn rewritten_options_keep_authored_spans_for_navigation_and_fixes() {
    let src = "Préface.\n@style report for table { stripe: false }\n@table(id: report:one, data: sales, style: report, widths: [2fr, 1fr], gpa: 3mm)\n@ref(label: report:one)";
    let out = expand(src).unwrap();
    for key in ["report:one", "sales", "gpa"] {
        let actual: Vec<_> = out
            .text
            .match_indices(key)
            .map(|(at, _)| out.original_span(at..at + key.len()))
            .collect();
        let expected: Vec<_> = src
            .match_indices(key)
            .map(|(at, _)| at..at + key.len())
            .collect();
        assert_eq!(actual, expected, "{key}");
    }
}

#[test]
fn duplicate_and_injected_options_are_rejected() {
    for src in [
        "@page(A4, paper: A3)",
        "@list(type: ordered, kind: unordered) { A }",
        "@page(paper: A4, paper: A3)",
        "@plot { @point(y: 3) }",
        "@let a = [\"left,right\"]\n@table(align: a) { A }",
        "@grid(widths: [1fr,0fr]) { }",
        "@columns(widths: [1fr,100%]) { A }",
    ] {
        assert!(expand(src).is_err(), "{src}");
    }
}

#[test]
fn bound_collections_and_switches_are_available_in_style_bodies() {
    let src = r#"@let widths = [40%, 60%]
@let slots = [["left", "right"]]
@let enabled = true
@style pair for grid { widths: widths, regions: slots }
@style sample for table { stripe: enabled }
@grid(style: pair) { @region(left) { A } @region(right) { B } }
@table(style: sample) { C | D
1 | 2 }"#;
    let result = expand(src).unwrap();
    assert!(result.text.contains("stripe: on"));
    assert!(result.text.contains("40%") && result.text.contains("60%"));
}
