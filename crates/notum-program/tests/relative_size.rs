use notum_program::expand;

#[test]
fn relative_sizes_cascade_in_order_and_leave_spacing_for_the_parser() {
    let source = r#"@theme(default) { paragraph { size: 10pt, leading: 1.25em } }
@style(larger, for: paragraph) { size: 1.2em }
@style(title, extends: larger) { size: 1.5em }
@style(half) { size: 0.5em }
@with(size: 2em) {
    @paragraph(style: [title, half], size: 1.5em, space_after: 0.25em) { Local }
    @paragraph(style: title, size: 16px) { Absolute }
    @with(size: 0.75em) {
Nested prose.
    }
Outer prose.
}
Back home."#;
    let out = expand(source).unwrap().text;
    for expected in [
        "@paragraph(size: 27pt, space_after: 0.25em, leading: 1.25em) { Local }",
        "@paragraph(size: 16px, leading: 1.25em) { Absolute }",
        "@paragraph(leading: 1.25em, size: 15pt) {Nested prose.}",
        "@paragraph(leading: 1.25em, size: 20pt) {Outer prose.}",
        "@paragraph(leading: 1.25em, size: 10pt) {Back home.}",
    ] {
        assert!(out.contains(expected), "{expected} in {out}");
    }
}

#[test]
fn relative_sizes_stay_relative_without_an_absolute_base() {
    let source = r#"@style(big) { size: 1.5em }
@with(size: 2em) {
    @paragraph(style: big, size: 0.5em) { Relative }
}"#;
    let out = expand(source).unwrap().text;
    assert!(
        out.contains("@paragraph(size: 1.5em) { Relative }"),
        "{out}"
    );
}

#[test]
fn page_paragraph_and_extended_styles_use_their_own_size_bases() {
    let source = r#"@theme(default) { paragraph { size: 12pt } }
@style(body, for: paragraph) { size: 1.5em }
@style(book, for: page) { paragraph: body }
@style(base, for: paragraph) { size: 4mm }
@style(smaller, extends: base) { size: 0.75em }
@let factor = 1.5em
@page(A4, style: book)
@paragraph(size: factor) { Page }
@paragraph(style: smaller, size: factor) { Style }"#;
    let out = expand(source).unwrap().text;
    assert!(out.contains("@paragraph(size: 27pt) { Page }"), "{out}");
    assert!(out.contains("@paragraph(size: 4.5mm) { Style }"), "{out}");
}

#[test]
fn a_large_intermediate_size_is_kept_until_the_last_multiplier() {
    let source = r#"@with(size: 40pt) {
    @with(size: 2em) {
        @paragraph(size: 0.5em) { Normal }
    }
}"#;
    let out = expand(source).unwrap().text;
    assert!(out.contains("@paragraph(size: 40pt) { Normal }"), "{out}");
}

#[test]
fn targeted_with_sizes_scale_once_and_stay_local_to_their_role() {
    let source = r#"@theme(default) { paragraph { size: 10pt } section { size: 12pt } }
@style(prose, for: paragraph) { size: 1.5em }
@style(fixed, for: paragraph) { size: 16px }
@with(size: 2em) {
    @with(style: prose, size: 0.5em) {
        @paragraph { Scaled }
        @section { Heading }
    }
    @with(style: fixed, size: 1.5em) {
        @paragraph { Fixed }
        @section { Other }
    }
}"#;
    let out = expand(source).unwrap().text;
    for expected in [
        "@paragraph(size: 15pt) { Scaled }",
        "@section(size: 12pt) { Heading }",
        "@paragraph(size: 24px) { Fixed }",
        "@section(size: 36pt) { Other }",
    ] {
        assert!(out.contains(expected), "{expected} in {out}");
    }
}

#[test]
fn cached_headers_do_not_rescale_or_leak_into_other_contexts() {
    let source = r#"@theme(default) { paragraph { size: 12pt } }
@style(big) { size: 1.5em }
@paragraph(style: big) { First }
@with(size: 2em) {
    @paragraph(style: big) { Within }
}
@paragraph(style: big) { Again }"#;
    let out = expand(source).unwrap().text;
    for expected in [
        "@paragraph(size: 18pt) { First }",
        "@paragraph(size: 36pt) { Within }",
        "@paragraph(size: 18pt) { Again }",
    ] {
        assert!(out.contains(expected), "{expected} in {out}");
    }
}
