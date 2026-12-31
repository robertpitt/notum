//! Exercise the same authored revision through validation and strict parsing.
use notum_analysis::analyze;
use notum_parser::parse_spanned;

fn check_error(source: &str, token: &str, message: &str) {
    let analysis = analyze(source);
    let [d] = analysis.diagnostics.as_slice() else {
        panic!("{source:?}: {:?}", analysis.diagnostics);
    };
    assert_eq!(d.code, "F0901", "{source:?}: {d:?}");
    assert_eq!(
        analysis.files.slice(&d.primary),
        Some(token),
        "{source:?}: {d:?}"
    );
    assert!(d.message.contains(message), "{source:?}: {d:?}");
    let strict = parse_spanned(source).unwrap_err();
    assert_eq!(strict.span, d.primary.range, "{source:?}");
}

#[test]
fn wrong_reference_kinds() {
    for (source, token, reason) in [
        ("@let n = 3\n${n()}", "n", "not callable"),
        ("@fn f(n) = n\n${f}", "f", "requires a call"),
        ("@fn f(count) = count([])\nHi", "count", "not callable"),
        ("@fn f(n) = n\n@let v = f()\nHi", "f", "expects 1"),
        ("${upper}", "upper", "requires a call"),
        ("${pi()}", "pi", "not callable"),
    ] {
        check_error(source, token, reason);
    }
}

#[test]
fn wrong_fields_select_the_authored_key() {
    for (expr, token) in [
        ("items[0].nmae", "nmae"),
        ("items[0].  nmae", "nmae"),
        (r#"items[0]["café"]"#, r#""café""#),
        (r#"items[0]["a\"b"]"#, r#""a\"b""#),
    ] {
        let source = format!("@let items = [{{name: \"米\"}}]\r\n# 🍜 ${{{expr}}}");
        check_error(&source, token, "unknown field");
    }
}

#[test]
fn declaration_errors_point_at_the_rejected_name() {
    for (source, token, reason) in [
        ("@let a = 1\n@fn a() = 2\nOK", "a", "duplicate binding"),
        ("@fn true() = 1\nOK", "true", "reserved"),
        ("@fn f(false: int) = 2\nOK", "false", "reserved"),
        ("@define card(true) { OK }\nHi", "true", "reserved"),
        ("@for false in [] { OK }\nHi", "false", "reserved"),
        ("@let true = 1\nOK", "true", "reserved"),
        ("@fn pi() = 3\n${pi}", "pi", "reserved"),
        ("@fn f(len) = len([])\nHi", "len", "reserved"),
        ("@let red = \"#FF5733\"\nOK", "red", "palette"),
        ("@if true { @let e = 1 }\nOK", "e", "reserved"),
        ("@for teal in [] { OK }\nHi", "teal", "palette"),
        ("@define card(blue) { OK }\nHi", "blue", "palette"),
        ("@fn gold(x) = x\nHi", "gold", "palette"),
        ("@define orange() { Hi }\nOK", "orange", "palette"),
        ("@let sin = 0\nOK", "sin", "reserved"),
    ] {
        check_error(source, token, reason);
    }
}

#[test]
fn field_choices_and_record_keys_remain_local() {
    let source = r#"@let left = 20
@let right = 60
@let brand = {red: "teal"}
@paragraph(text_align: left, color: brand.red) { Example }
@draw(alt: "Line") {
    @line((left, 20), (right, 20), color: red)
}"#;
    let analysis = analyze(source);
    assert!(
        analysis.diagnostics.is_empty(),
        "{:?}",
        analysis.diagnostics
    );
    parse_spanned(source).unwrap();
}

#[test]
fn lookup_respects_scope_and_activation() {
    for source in [
        "${missing}\n@let missing = 3",
        "@let n = missing + 1\nOK",
        "@fn f(n) = n + missing\n@let missing = 1\nOK",
        "@if true { @let missing = 2 }\n${missing}",
        "@for missing in 1..3 { ${missing} }\n${missing}",
        "@define card() { ${missing} }\n@let missing = 1\n@card()",
        "@define card(missing) { @content }\n@card(1) { ${missing} }",
        "@page(A4, header: \"Été ${missing}\")\nOK",
        "@if missing { Yes }",
        "@for n in missing { ${n} }",
        "@style(note, for: paragraph) { size: ${missing} }\nOK",
    ] {
        check_error(source, "missing", "unknown variable");
    }
    let source = "@if false { ${missing} } @else { OK }\n@for n in [] { ${missing} }\n`${missing}`";
    assert!(analyze(source).diagnostics.is_empty());
    assert!(parse_spanned(source).is_ok());
}

#[test]
fn literal_dollars_do_not_turn_substitutions_into_math() {
    check_error("Total ${missing} \\$5", "missing", "unknown variable");
    let source = "@let n = 2\n@paragraph { ${n} items at \\$5 each. }";
    let parsed = parse_spanned(source).unwrap();
    assert_eq!(parsed.paper.blocks[0].text, "2 items at $5 each.");
    assert!(analyze(source).diagnostics.is_empty());
}

#[test]
fn quoted_braces_are_data_inside_expressions() {
    for source in [
        r#"@paragraph { ${len("}")} }"#,
        r#"@paragraph { ${len("{")} }"#,
        "@if true { @let x = \"}\"\n${len(x)} }",
        "@if true {\n@fn f() = len(\"{\")\n${f()}\n}",
        r#"@if true { @if len("}") > 0 { 1 } }"#,
        "@define size(x) { ${len(x)} }\n@if true { @size(\"}\") }",
    ] {
        let parsed = parse_spanned(source).unwrap_or_else(|e| panic!("{source:?}: {e:?}"));
        assert_eq!(parsed.paper.blocks[0].text, "1", "{source:?}");
        assert!(analyze(source).diagnostics.is_empty(), "{source:?}");
    }
}

#[test]
fn nested_code_and_prose_keep_their_own_quote_rules() {
    for source in [
        "@if true {\n@code {\n@let x = \"{\"\n}\n}\n}",
        "@let n = 3\n@paragraph { A \" followed by ${n} }",
        "@if true {\n@page(A4)\n// }\nText\n}",
    ] {
        parse_spanned(source).unwrap_or_else(|e| panic!("{source:?}: {e:?}"));
        assert!(analyze(source).diagnostics.is_empty(), "{source:?}");
    }
}

// A damaged revision can still be valid prose. Either outcome must preserve
// source coordinates, and a strict failure must be visible to the author.
fn check_revision(source: &str) {
    let a = analyze(source);
    let check = |span: &notum_diagnostics::Span| {
        assert!(a.files.slice(span).is_some(), "{source:?}: {span:?}");
    };
    let mut offset = 0;
    for token in &a.trees[0].tokens {
        assert_eq!(token.span.start, offset, "{source:?}");
        assert!(
            source.get(token.span.clone()).is_some(),
            "{source:?}: {token:?}"
        );
        offset = token.span.end;
    }
    assert_eq!(offset, source.len(), "{source:?}");
    for d in a.diagnostics.iter().chain(a.lint().iter()) {
        check(&d.primary);
        for fix in &d.fixes {
            check(&fix.span);
        }
        for related in &d.related {
            check(&related.span);
        }
    }
    for symbol in &a.symbols {
        check(&symbol.span);
    }
    for reference in &a.references {
        check(&reference.span);
        if let Some(target) = &reference.target {
            check(target);
        }
    }
    match parse_spanned(source) {
        Ok(p) => {
            for range in p.spans {
                assert!(source.get(range.clone()).is_some(), "{source:?}: {range:?}");
            }
        }
        Err(e) => {
            assert!(source.get(e.span.clone()).is_some(), "{source:?}: {e:?}");
            assert!(!a.diagnostics.is_empty(), "missed {e:?} in {source:?}");
        }
    }
}

#[test]
fn typing_prefixes_deletions_and_replacements() {
    let seeds = [
        "@let guests: int = 4\r\n@fn portion(n: int) = guests * n\r\n@paragraph { Café 🍜 ${portion(2)} g }",
        "@let items = [{name: \"米\", grams: 2}]\n@for item in items { @if item.grams > 1 { ${item.name} } @else { Skip } }",
        "@define card(t: string) { @paragraph { ${upper(t)} }\n@content }\n@card(\"café\") { Hi }",
        "# Thé 🫖 {#tea}\nSee [#tea] and @ref(tea).\n\n- **Bold**\n- `x` $x^2$",
        "@let show = true\n@page(A4, footer: \"${page}/${pages}\")\n@columns(2, balance: show) { Hello }",
        "@theme(article) { paragraph { color: blue } }\n@style(note) { size: 12pt }\n@paragraph(style: note) { Hé }",
        "@let n = 2\n@paragraph { ${n} and ${n} \\$3 ${x}_{i}$ }",
        "| Item | Qty |\n| :--- | ---: |\n| Thé | 3 |\n\n```\n${x}\n```",
        "@let x = 3\n@grid(columns: 2) { @cell { ${x} } @cell { Ü } }",
        "@section(id: intro) { Intro }\n@outline(sections)\n@ref(intro)\n@equation { \\frac{1}{2} }",
        "@let v = [1,2]\n@draw(caption: \"α\") { @line((0,0), (v[1],2)) }",
        "@page(A4, features: {liga: false})\n@table(align: [left, decimal]) {A | B\n米 | 2}",
    ];
    for seed in seeds {
        let a = analyze(seed);
        assert!(a.diagnostics.is_empty(), "{seed:?}: {:?}", a.diagnostics);
        parse_spanned(seed).unwrap();
        for (at, ch) in seed.char_indices() {
            let before = &seed[..at];
            let after = &seed[at + ch.len_utf8()..];
            check_revision(before);
            for edit in [
                "", "🎵", "é", " ", "\r\n", "@", "$", "{", "}", "(", ")", "[", "]", ".", ",", ":",
                "=", "\\", "\"", "//", "*", "`", "|", "#", "${oops}",
            ] {
                check_revision(&format!("{before}{edit}{after}"));
            }
        }
    }
}

#[test]
fn everyday_prose_and_heading_destinations() {
    let source = "@page(margin: 20mm, language: en)\n@outline(sections)\n# First steps\n@ada can you check ~20% of $5 to $10? See [this part](#first-steps) or [#first-steps].";
    let a = analyze(source);
    assert!(a.diagnostics.is_empty(), "{:?}", a.diagnostics);
    for (at, _) in source.match_indices("first-steps") {
        let target = a.definition_at(notum_diagnostics::FileId(0), at).unwrap();
        assert_eq!(a.files.slice(target), Some("First steps"));
    }
    let advice =
        analyze("Prose // check this\n// hidden\n\nhttps://example.org\n\n`x // code`").lint();
    assert_eq!(advice.len(), 1);
    assert_eq!(advice[0].code, "F0704");
}

#[test]
fn repeated_titles_only_need_labels_when_linked_by_name() {
    let src = "# Results\n## Overview\n## Overview\n";
    assert!(analyze(src).diagnostics.is_empty());
    let a = analyze(&format!("{src}See [#overview] and [details](#overview)."));
    assert_eq!(a.diagnostics.len(), 2, "{:?}", a.diagnostics);
    for d in &a.diagnostics {
        assert!(d.message.contains("ambiguous heading") && d.message.contains("{#label}"));
        assert!(d.fixes.is_empty());
    }
    let a = analyze(&format!("{src}# Summary {{#overview}}\nSee [#overview]."));
    assert!(a.diagnostics.is_empty(), "{:?}", a.diagnostics);
}

#[test]
fn component_argument_errors_select_the_callers_key_or_value() {
    let header = "@define badge(title, size) { @paragraph(size: size) { ${title} } }\n";
    let valid = format!("{header}@badge(size: 12pt, title: \"Café\")");
    assert!(analyze(&valid).diagnostics.is_empty());
    for (arg, token, message) in [
        ("szie: 12pt", "szie", "szie"),
        ("size: 12", "12", "length"),
        ("size: 12pt, title: \"B\"", "title", "title"),
    ] {
        check_error(&format!("{header}@badge(\"Café\", {arg})"), token, message);
    }
}
