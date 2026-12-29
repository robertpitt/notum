use notum_program::{expand, uses_options};

#[test]
fn collection_options_reject_strings_at_the_source() {
    for (src, expected) in [
        (r#"@page(features: "liga=1")"#, "record"),
        (r#"@columns(2, widths: "30%,70%") { A }"#, "list"),
        (r#"@pagebreak(widths: "100%")"#, "list"),
        (r#"@master(pair) { widths: "40%,60%" }"#, "list"),
        (r#"@grid(columns: 2, regions: "a b") { }"#, "list"),
        (
            r#"@style(pair, for: table) { align: "left,right" }"#,
            "list",
        ),
        (r#"@table(widths: "1fr,1fr") { }"#, "list"),
        (
            r#"@let v = "left,right"
@table(align: v) { }"#,
            "list",
        ),
        (
            r#"@let feature = "liga=1"
@page(features: "${feature}")"#,
            "record",
        ),
    ] {
        let error = expand(src).expect_err(src);
        assert!(error.message.contains(expected), "{src}: {error:?}");
        assert!(src.get(error.span).is_some_and(|val| !val.is_empty()));
    }
}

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
@style(paper, for: page) { paper: A3, optical: false }
@style(narrow, for: columns) { count: 2, balance: true }
@style(pair, for: grid) { widths: [1fr, 3fr], regions: [[a, b]] }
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
        r#"@page(A3, features: {kern:0,liga:1}, optical: off)"#,
        "@columns(2, balance: on)",
        "@columns(3, balance: on)",
        r#"@table(data: values, stripe: off, widths: [40%,60%], align: [left,decimal])"#,
        r#"@columns(2, widths: [50%,50%])"#,
        r#"@pagebreak(widths: [25%,25%,50%], columns: 3)"#,
        "@box(width: 25%, tracks: 1)",
        "@box(width: 75%, tracks: 1)",
    ] {
        assert!(out.text.contains(expected), "{expected} in {}", out.text);
    }
}

#[test]
fn rewritten_options_keep_authored_spans_for_navigation_and_fixes() {
    let src = "Préface.\n@style(report, for: table) { stripe: false }\n@table(id: report:one, data: sales, style: report, widths: [2fr, 1fr], gpa: 3mm)\n@ref(label: report:one)";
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
        "@let tags = {\"liga:1,kern\": 0}\n@page(features: tags)",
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
@style(pair, for: grid) { widths: widths, regions: slots }
@style(sample, for: table) { stripe: enabled }
@grid(style: pair) { @region(left) { A } @region(right) { B } }
@table(style: sample) { C | D
1 | 2 }"#;
    let result = expand(src).unwrap();
    assert!(result.text.contains("stripe: on"));
    assert!(result.text.contains("40%") && result.text.contains("60%"));
}

#[test]
fn native_arguments_accept_typed_expressions_without_interpolation() {
    let src = r##"@let a = [60, 30, "North"]
@let palette = ["#164A76", "teal"]
@let item = {file: "plot.png", size: 11pt}
@fn shift(x, y) = x + y
@style(cap, for: paragraph) { size: item.size + 1pt }
@theme(default) { paragraph { leading: item.size * 2 } }
@paragraph(style: cap) { Position ${a[2]} }
@figure(source: item.file, caption: upper(a[2]))
@draw {
    @with(stroke: pt(shift(1, 2))) {
        @label((a[0], a[1]), a[2], size: item.size, color: palette[0])
        @line((shift(a[0], 5), a[1] - 2), (90, 60), color: palette[1])
    }
}"##;
    let out = expand(src).unwrap();
    for fragment in [
        "size: 12pt",
        "leading: 22pt",
        "Position North",
        r#"@figure("plot.png", caption: "NORTH")"#,
        r##"@label((60, 30), "North", size: 11pt, color: "#164A76")"##,
        "@line((65, 28), (90, 60), color: teal, stroke: 3pt)",
    ] {
        assert!(out.text.contains(fragment), "{fragment} in {}", out.text);
    }
}

#[test]
fn direct_values_preserve_source_locations_and_protect_literal_choices() {
    let src = r##"@let brandRed = "#00FF00"
@let size = 11pt
@paragraph(color: brandRed, size: size + 1pt) { Café }
@draw { @line(A, Q1.base, fill: light-blue) }"##;
    let out = expand(src).unwrap();
    let i = out.text.find("12pt").unwrap();
    assert_eq!(&src[out.original_span(i..i + 4)], "size + 1pt");
    assert!(out.text.contains(r##"color: "#00FF00""##));
    assert!(out.text.contains("@line(A, Q1.base, fill: light-blue)"));
    let bad = "@let p = {x: 42}\nCafé\n@draw { @dot((p.x, p.missing)) }";
    let error = expand(bad).unwrap_err();
    assert_eq!(&bad[error.span], "missing");
}

#[test]
fn typed_expressions_cannot_change_argument_structure() {
    for src in [
        r#"@let n = "12pt"
@paragraph(size: n) { Test }"#,
        r#"@let bad = "a\", size: 16pt"
@draw { @label((10, 10), bad) }"#,
        r#"@let bad = "a\n@pagebreak"
@figure(bad)"#,
        r#"@let bad = "teal, stroke: 2pt"
@draw { @circle((1, 2), 3, fill: bad) }"#,
        "@let x = [1, 2]\n@draw { @line((1, x), (3, 4)) }",
    ] {
        assert!(expand(src).is_err(), "{src}");
    }
}

#[test]
fn native_literals_mix_with_expressions_in_tables_and_plots() {
    let src = r#"@let width = 20%
@let hi = 3
@let target = 1
@table(widths: [width, auto, 2fr]) { A | B | C }
@plot(domain: -hi..=hi) {
    @function(sin(x))
    @guide(y: target + 1)
}
See @ref(sec:methods)."#;
    let out = expand(src).unwrap();
    assert_eq!(
        out.text,
        expand(&src.replace("[width, auto, 2fr]", "[20%, auto, 2fr]"))
            .unwrap()
            .text
    );
    assert!(out.text.contains("@plot(domain: -3..=3)"));
    assert!(out.text.contains("@function(sin(x))"));
    assert!(out.text.contains("@guide(y: 2)"));
    assert!(out.text.contains("@ref(sec:methods)"));
}

#[test]
fn old_argument_interpolation_matches_direct_values() {
    let old = r#"@let a = [30, 40, "East"]
@let size = 11pt
@draw { @label((${a[0]}, ${a[1]}), "${a[2]}", size: ${size}) }"#;
    let new = r#"@let a = [30, 40, "East"]
@let size = 11pt
@draw { @label((a[0], a[1]), a[2], size: size) }"#;
    let out = expand(new).unwrap();
    assert_eq!(expand(old).unwrap().text, out.text);
    assert!(out.text.contains(r#"@label((30, 40), "East", size: 11pt)"#));
}

#[test]
fn curves_keep_their_independent_variable_and_capture_numeric_constants() {
    let src = r#"@let x = 2
@let t = 3
@let amplitude = 4
@let shift = -2
@plot {
    @function(x^2)
    @area(amplitude*sin(x), baseline: x)
    @polar(shift^2*cos(t))
    @parametric(x*cos(t), sin(t))
    @point(x, t)
}"#;
    let out = expand(src).unwrap();
    for fragment in [
        "@function(x^2)",
        "@area(4*sin(x), baseline: 2)",
        "@polar((-2)^2*cos(t))",
        "@parametric(2*cos(t), sin(t))",
        "@point(2, 3)",
    ] {
        assert!(out.text.contains(fragment), "{fragment} in {}", out.text);
    }
}

#[test]
fn direct_parameter_errors_select_the_callers_argument() {
    let definition = "@define proofSize(n) { @paragraph(size: n) { @content } }";
    for bad in ["14", "50%", r#""14pt""#, "72pt"] {
        let src =
            format!("{definition}\n@proofSize(10.5pt) {{ Café }}\n@proofSize({bad}) {{ Body }}");
        let error = expand(&src).unwrap_err();
        assert_eq!(&src[error.span], bad);
        assert!(error.message.contains("size"), "{}", error.message);
        if bad == "14" {
            assert!(error.message.contains("length"), "{}", error.message);
        }
    }
    let nested =
        format!("{definition}\n@define wrapper(x) {{ @proofSize(x) {{ Text }} }}\n@wrapper(7 + 7)");
    let error = expand(&nested).unwrap_err();
    assert_eq!(&nested[error.span], "7 + 7");
}

#[test]
fn each_use_checks_its_own_field_and_respects_shadowing() {
    let src = "@define sample(n) { @paragraph(size: n, leading: n) { Text } }\n@sample(12pt)";
    assert!(expand(src).is_ok());
    let conflict = src.replace("leading: n", "color: n");
    let error = expand(&conflict).unwrap_err();
    assert_eq!(&conflict[error.span], "12pt");
    assert!(error.message.contains("color"));
    let local = "@define sample(n) { @if true {\n@let n = 14\n@paragraph(size: n) { Text }\n} }\n@sample(12pt)";
    let error = expand(local).unwrap_err();
    assert_eq!(&local[error.span], "n");
}

#[test]
fn pen_widths_require_lengths_even_in_expressions_and_defaults() {
    for bad in [
        "@draw(stroke: 2) { @line((0,0), (3,4)) }",
        "@draw { @line((0,0), (3,4), stroke: 1 + 1) }",
        "@plot { @function(x, thickness: 2) }",
        "@let w = 2\n@plot { @guide(y: 0, thickness: w) }",
        "@style(thin) { stroke: 2 }",
        "@theme(default) { graph { edge { stroke: 2 } } }",
        "@draw { @with(stroke: 2) { @line((0,0), (3,4)) } }",
    ] {
        let err = expand(bad).unwrap_err();
        assert!(err.message.contains("pt"), "{} in {bad}", err.message);
    }
    let src = "@define pen(w) { @draw(stroke: w) { @line((0,0), (3,4)) } }\n@pen(3)";
    let err = expand(src).unwrap_err();
    assert_eq!(&src[err.span], "3");
    let src = "@let n = 2\n@plot {\n@function(x, thickness: pt(n + 1))\n@guide(y: 0, thickness: 2 * 2px)\n}";
    let out = expand(src).unwrap();
    assert!(out.text.contains("thickness: 3pt"), "{}", out.text);
    assert!(out.text.contains("thickness: 4px"), "{}", out.text);
}
