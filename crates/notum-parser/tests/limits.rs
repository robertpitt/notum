//! Deterministic parser regressions over character boundaries, no fuzzing runtime.
use notum_parser::parse_spanned;

fn check_ranges(src: &str) {
    match parse_spanned(src) {
        Ok(parsed) => {
            let mut cursor = 0;
            for block in parsed.paper.blocks {
                assert!(block.span.start >= cursor);
                assert!(!src[block.span.clone()].is_empty());
                cursor = block.span.end;
                for inline in block.inlines {
                    assert!(
                        inline.span.start >= block.span.start && inline.span.end <= block.span.end
                    );
                    assert!(!src[inline.span].is_empty());
                }
                for cite in block.cites {
                    for item in cite.targets {
                        assert_eq!(src[item.span], item.key);
                    }
                }
            }
        }
        Err(err) => {
            assert!(src.get(err.span.clone()).is_some());
            let prefix = &src[..err.span.start];
            assert_eq!(err.line, prefix.split('\n').count());
            assert_eq!(
                err.column,
                prefix.rsplit('\n').next().unwrap().chars().count() + 1
            );
        }
    }
}

#[test]
fn utf8_prefixes_and_single_character_mutations_keep_valid_spans() {
    let src = concat!(
        "@sources(\"café.bib\")\r\n@columns(2) {\n",
        "@section(id: \"s\") { Écart }\n",
        "🔥 *départ* and **tea** [@a; @b] @ref(\"s\") $x_{i}$.\n",
        "@equation { \\frac{1}{n} }\n}\n@bibliography"
    );
    assert!(parse_spanned(src).is_ok());
    for (i, ch) in src.char_indices() {
        check_ranges(&src[..i]);
        for replacement in ["", "\0", "☕", "@", "$", "}", "\"", "\n", "*"] {
            let mut revision = src.to_owned();
            revision.replace_range(i..i + ch.len_utf8(), replacement);
            check_ranges(&revision);
        }
    }
}

#[test]
fn unknown_commands_are_diagnosed_before_scope_rules() {
    let src = "@columns(2) { hello }\n  @maths { d_i }";
    let err = parse_spanned(src).unwrap_err();
    assert_eq!(err.message, "unknown command @maths");
    assert_eq!(&src[err.span], "@maths");
    assert_eq!((err.line, err.column), (2, 3));
}

#[test]
fn invalid_xml_controls_are_located_before_whitespace_normalization() {
    let controls = ('\0'..='\u{1f}').filter(|ch| !matches!(ch, '\t' | '\n' | '\r'));
    for ch in controls.chain(['\u{fffe}', '\u{ffff}']) {
        let src = format!("A\r\nÉ☕{ch}tea\u{fffe}\0");
        let Err(err) = parse_spanned(&src) else {
            panic!("accepted XML control {ch:?}");
        };
        assert_eq!((err.line, err.column), (2, 3));
        assert_eq!(&src[err.span], ch.to_string());
    }
    assert!(parse_spanned("A\tB\r\nC\u{fffd}\u{1ffff}").is_ok());
}

fn rejects(src: &str, reason: &str) {
    let Err(err) = parse_spanned(src) else {
        panic!("unexpected success for {reason}")
    };
    assert!(err.message.contains(reason), "{err}");
    assert!(src.get(err.span).is_some());
}

#[test]
fn limit_large_inputs_before_model_expansion() {
    rejects(&"x".repeat((16 << 20) + 1), "16 MiB");
    rejects(&"a\n\n".repeat(32_769), "blocks");
    let opts = (0..33).map(|n| format!(",k{n}: 0")).collect::<String>();
    rejects(&format!("@page(A4{opts})\nText"), "options");
    rejects(
        &format!("@page(A4, header: \"{}\")\nText", "x".repeat(16_385)),
        "option value",
    );
    rejects(&format!("@title {{ {} }}", "{".repeat(300)), "nesting");
    rejects(
        &format!("@table(caption: \"T\") {{ {}\nx }}", "x|".repeat(256)),
        "columns",
    );
    rejects(
        &format!("@equation {{ {} }}", "x".repeat(65_537)),
        "equation",
    );
    rejects(
        &format!("@equation(tag: \"{}\") {{ x }}", "n".repeat(513)),
        "tag",
    );
    rejects(&format!("See [@a{}]", "; @b".repeat(256)), "citation group");
}
