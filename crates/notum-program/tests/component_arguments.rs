use notum_program::expand;

#[test]
fn mixed_named_and_positional_calls_expand_identically() {
    let definition = r#"@define sample(label: string, rows: int, band) {
    @paragraph(size: band) { ${label} / ${rows} }
    @content
}"#;
    let call = |args: &str| {
        let source = format!("{definition}\n@sample({args}) {{ Café }}");
        let out = expand(&source).unwrap();
        let start = out.text.find("Café").unwrap();
        assert_eq!(
            &source[out.original_span(start..start + "Café".len())],
            "Café"
        );
        out.text
    };
    let positional = call(r#""Page: 3, front", 2, 12pt"#);
    assert!(positional.contains("size: 12pt"));
    assert!(positional.contains("Page: 3, front / 2"));
    assert_eq!(positional, call(r#""Page: 3, front", band: 12pt, rows: 2"#));
    assert_eq!(
        positional,
        call(r#"rows: 2, band: 12pt, label: "Page: 3, front""#)
    );
}

#[test]
fn arguments_keep_nested_delimiters_and_resolve_in_the_callers_scope() {
    let source = r#"@let count = 1
@define specimen(data: record, count, labels: list) {
    ${data.name} / ${count} / ${labels[0].count}
}
@columns(1) {
    @let count = 7
    @specimen({name: "Café: 2, 3"},
        count: max(2, 3),
        labels: [{count: count}])
}"#;
    let out = expand(source).unwrap();
    assert!(out.text.contains("Café: 2, 3 / 3 / 7"), "{}", out.text);
}

#[test]
fn invalid_argument_lists_select_the_offending_call_fragment() {
    for (call, selected, reason) in [
        ("@sample(a: 1, typo: 2)", "typo", "unknown argument typo"),
        ("@sample(a: 1, a: 2)", "a", "duplicate argument a"),
        ("@sample(1, a: 2)", "a", "duplicate argument a"),
        ("@sample(b: 2)", "sample", "missing argument a"),
        ("@sample(1, 2, 3)", "3", "too many arguments"),
        ("@sample(b: 2, 10 + 4)", "10 + 4", "positional"),
        ("@sample(1, b:)", "b:", "expected a value"),
        ("@sample(: 2)", ":", "expected an argument name"),
    ] {
        let src = format!("# Café\n@define sample(a, b) {{ Text }}\n{call} {{ Caller }}");
        let err = expand(&src).unwrap_err();
        let start = src.rfind(call).unwrap() + call.rfind(selected).unwrap();
        assert_eq!(err.span, start..start + selected.len(), "{call}: {err}");
        assert!(err.message.contains(reason), "{call}: {err}");
    }
}

#[test]
fn full_signatures_accept_reordered_names_and_reject_a_thirty_third_argument() {
    let names = (0..32).map(|i| format!("p{i}")).collect::<Vec<_>>();
    let args = names
        .iter()
        .enumerate()
        .rev()
        .map(|(i, name)| format!("{name}: {i}"))
        .collect::<Vec<_>>();
    let definition = format!(
        "@define sample({}) {{ ${{p0}} through ${{p31}} }}",
        names.join(", ")
    );
    let source = format!("{definition}\n@sample({})", args.join(", "));
    assert!(expand(&source).unwrap().text.contains("0 through 31"));
    let excess = format!("{definition}\n@sample({}, p32: 32)", args.join(", "));
    let err = expand(&excess).unwrap_err();
    assert_eq!(&excess[err.span], "p32: 32");
    assert!(err.message.contains("at most 32"));
}

#[test]
fn named_values_retain_their_original_diagnostic_spans() {
    let definitions = r#"@define sample(n, title: string) { @paragraph(size: n) { ${title} } }
@define wrapper(x) { @sample(title: "Café", n: x) }"#;
    for (call, selected) in [
        ("@sample(title: 7 + 1, n: 10pt)", "7 + 1"),
        ("@sample(title: missing, n: 10pt)", "missing"),
        ("@wrapper(x: 7 + 7)", "7 + 7"),
        ("@sample(title: first, n: second)", "first"),
    ] {
        let src = format!("{definitions}\n{call}");
        let err = expand(&src).unwrap_err();
        assert_eq!(&src[err.span], selected, "{call}");
    }
}
