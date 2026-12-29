use notum_program::expand;

#[test]
fn ordered_lexical_bindings_and_typed_functions() {
    let src = r#"@let spacing: length = 6mm
@let count: int = 3
@fn width(x: int) = spacing * x
@columns(2, gap: spacing) {
    @let spacing = 4mm
    @for i in 1..=count {
        @paragraph { ${i}. ${width(i)} vs ${spacing*i} }
    }
}
Outside ${spacing}."#;
    let out = expand(src).unwrap();
    assert!(out.text.contains("@columns(2, gap: 6mm)"));
    for i in 1..=3 {
        assert!(
            out.text
                .contains(&format!("{i}. {}mm vs {}mm", i * 6, i * 4)),
            "{}",
            out.text
        );
    }
    assert!(out.text.ends_with("Outside 6mm."));
}

#[test]
fn empty_list_and_lazy_branches() {
    let src = r#"@if false { ${unknown} } @else { Active }
@for item in [] { ${unknown} }
@if true { Enabled } @else { ${unknown} }"#;
    let out = expand(src).unwrap();
    assert_eq!(
        out.text.split_whitespace().collect::<Vec<_>>(),
        ["Active", "Enabled"]
    );
    assert!(expand("@if 2 { Bad }").is_err());
    assert!(expand("@for i in 1 { Bad }").is_err());
    assert!(expand("@if true { @let a = 2 }\n${a}").is_err());
}

#[test]
fn lexical_components_and_caller_slot() {
    let src = r#"@let unit = "cm"
@define note(label: string) {
    @paragraph(face: bold) { ${label} in ${unit} }
    @content
}
@columns(1) {
    @let unit = "mm"
    @note("Measurements") {
        @paragraph { Source ${unit} }
    }
}"#;
    let out = expand(src).unwrap();
    assert!(out.text.contains("Measurements in cm"), "{}", out.text);
    assert!(out.text.contains("Source mm"), "{}", out.text);
    let start = out.text.find("Source").unwrap();
    assert_eq!(&src[out.original_span(start..start + 6)], "Source");
    let title = out.text.find("Measurements").unwrap();
    assert!(src[out.original_span(title..title + 1)].starts_with("@note("));
    assert!(expand("@define bad() { @bad() }\n@bad()").is_err());
    assert!(expand("@define bad(x) { ${x} }\n@bad()").is_err());
    assert!(expand("@define bad() { @content }\n@bad()").is_err());
}

#[test]
fn generated_graphics_and_note_records() {
    let src = r#"@let points = [{x: 10, y: 2}, {x: 20, y: 4}]
@draw(caption: "Samples") {
    @for p in points {
        @circle((p.x, p.y), p.y + 1, fill: teal)
    }
}"#;
    let out = expand(src).unwrap();
    assert!(out.text.contains("@circle((10, 2), 3, fill: teal)"));
    assert!(out.text.contains("@circle((20, 4), 5, fill: teal)"));
}

#[test]
fn comments_code_literal_and_notation_remain_lossless() {
    let src = r#"@code {
@let x = 3
${x}
}
\@let x = 2
// ${x} and @if false {
@literal { ${x} }
@math { @define("x") { \mathbb{X} } }
@sources { @book{x,title={${unresolved}}} }
Plain prose."#;
    let out = expand(src).unwrap();
    assert_eq!(out.text, src);
    assert_eq!(out.original_span(0..src.len()), 0..src.len());
}

#[test]
fn repeated_content_keeps_utf8_authored_spans() {
    let src = "@let n = 2\r\n@for i in 0..n {\r\n@paragraph { Café 🧑‍🍳 ${i} }\r\n}\r\nTail.";
    let out = expand(src).unwrap();
    for (at, word) in out.text.match_indices("Café 🧑‍🍳") {
        assert_eq!(&src[out.original_span(at..at + word.len())], word);
    }
    for word in ["0", "1"] {
        let at = out.text.find(word).unwrap();
        assert_eq!(&src[out.original_span(at..at + 1)], "${i}");
    }
    let at = out.text.find("Tail.").unwrap();
    assert_eq!(&src[out.original_span(at..at + 5)], "Tail.");
    let broken = "@let n = 2\r\nÉ ${missing}";
    let err = expand(broken).unwrap_err();
    assert_eq!(&broken[err.span], "missing");
}

#[test]
fn generated_io_and_syntax_are_rejected() {
    for src in [
        "@let i = \"@include\"\n${i}(\"file.notum\")",
        "@include(\"${name}\")",
        "@for i in 1..3 { @include(\"file.notum\") }",
        "@let h = \"\\\")\\n\"\n@page(A4, header: \"${h}\")",
        "@let x = \"1, face: bold\"\n@paragraph(size: ${x}) { Test }",
        "@let x: bool = 4",
        "@let value = 1\n@let value = 2",
    ] {
        assert!(expand(src).is_err(), "{src}")
    }
}

#[test]
fn limits_bound_nested_iteration() {
    let src = "@for i in 0..1024 { @for j in 0..1024 { Test } }";
    let e = expand(src).unwrap_err();
    assert!(e.message.contains("steps"), "{e}");
}

#[test]
fn style_and_template_values_and_overrides() {
    let src = r#"@let size = 12pt
@style(note, for: paragraph) { size: size }
@style(lead, extends: note) { face: bold }
@template(paper, extends: article-v1) { margin: 15mm
paragraph: note }
@page(A4, template: paper)
@paragraph { Small }
@paragraph(style: lead, size: 15pt) { Large }"#;
    let out = expand(src).unwrap();
    assert!(
        out.text
            .contains("@page(A4, margin: 15mm, template: article-v1)")
    );
    assert!(out.text.contains("@paragraph(size: 12pt) { Small }"));
    assert!(
        out.text
            .contains("@paragraph(size: 15pt, face: bold) { Large }")
    );
}

#[test]
fn braced_math_stays_math_and_adjacent_values_expand() {
    let source = r#"@let x = 2
Inline ${x+y}$, $x + y$ and ${x}${x}.
@label((0, 2), ${x+y}$)"#;
    let out = expand(source).unwrap();
    assert!(
        out.text
            .ends_with("Inline ${x+y}$, $x + y$ and 22.\n@label((0, 2), ${x+y}$)")
    );
    assert!(expand("@let x = \"include\"\n@${x}(\"x\")").is_err());
    assert!(expand("@let x = \"lude\"\n@inc${x}(\"x\")").is_err());
}

#[test]
fn malformed_program_prefixes_retain_utf8_spans() {
    let src = "@fn area(x: int) = x*x\n@define card(title: string) { ${title} @content }\n@for n in [1,2] { @card(\"café\") { ${area(n)} } }";
    for (i, _) in src.char_indices() {
        let prefix = &src[..i];
        if let Err(e) = expand(prefix) {
            assert!(prefix.get(e.span).is_some());
        }
    }
    let bad = "@fn wrong(x: typo) = x";
    assert_eq!(&bad[expand(bad).unwrap_err().span], "typo");
    let input = format!("{}{}", "@if true { ".repeat(72), " }".repeat(72));
    assert!(expand(&input).unwrap_err().message.contains("nesting"));
}

#[test]
fn generated_outlines_keep_order_provenance_and_links() {
    let src = r#"@section(id: "start") { **Start** }
@outline(sections)
@subsection { Unlabelled }
@for i in 1..=2 {
    @subsection(id: "steps:${i}") { Étape ${i} }
}
@outline(figures)
@draw(id: "drawing", caption: "Drawing $x_1$") {}
@figure("image.svg", id: "image") { Inline **caption** }
@table(id: "data", caption: "Table caption") { A | B }
@outline(tables)
@paragraph { Finish }"#;
    let out = expand(src).unwrap();
    let refs = out
        .text
        .lines()
        .filter(|line| line.contains("@ref"))
        .collect::<Vec<_>>();
    let expected = [
        ("start", "Start", "sections"),
        ("subsection-1", "Unlabelled", "sections"),
        ("steps:1", "Étape 1", "sections"),
        ("steps:2", "Étape 2", "sections"),
        ("drawing", "Drawing x_1", "figures"),
        ("image", "Inline caption", "figures"),
        ("data", "Table caption", "tables"),
    ];
    assert_eq!(refs.len(), expected.len());
    for (line, (id, title, group)) in refs.into_iter().zip(expected) {
        assert!(
            line.contains(&format!("@ref(\"{id}\") — {title}")),
            "{line}"
        );
        let start = out.text.find(line).unwrap();
        assert_eq!(
            &src[out.original_span(start..start + line.len())],
            format!("@outline({group})")
        );
    }
    for word in ["**Start**", "Unlabelled", "Finish"] {
        let start = out.text.rfind(word).unwrap();
        assert_eq!(&src[out.original_span(start..start + word.len())], word);
    }
    let step = out.text.rfind("Étape 2").unwrap() + "Étape ".len();
    assert_eq!(&src[out.original_span(step..step + 1)], "${i}");
}

#[test]
fn outline_summaries_cannot_introduce_markup() {
    let input = format!(
        "@outline(tables)\n@table(id: \"t\", caption: \"@include(next) [@cite] *text* {}\") {{ cells }}",
        "π".repeat(250)
    );
    let result = expand(&input).unwrap();
    let first = result.text.lines().next().unwrap();
    assert_eq!(first.matches('@').count(), 2);
    assert!(first.ends_with("… }"));
    assert_eq!(expand("@outline(tables)").unwrap().text, "");
    let raw = "@code { @outline(tables) }\n// @outline(figures)";
    assert_eq!(expand(raw).unwrap().text, raw);
    for bad in [
        "@outline",
        "@outline(foreign)",
        "@outline(sections) { content }",
    ] {
        assert_eq!(expand(bad).unwrap_err().span, 0..bad.len());
    }
}

#[test]
fn error_spans_point_to_the_bad_call_and_preserve_editor_diagnostics() {
    let bad = "@define print(x: int) { ${x} }\n@print(\"bad\")";
    assert_eq!(&bad[expand(bad).unwrap_err().span], "\"bad\"");
    let e = expand("@let n = 2\n@paragraph { unfinished").unwrap_err();
    assert!(e.message.contains("expected closing brace"));
}

#[test]
fn outline_depth_filters_after_expansion_without_renumbering() {
    let source = r#"@outline(sections, depth: 1)
@outline(kind: sections, pages: true, depth: 2)
@chapter { Guide }
# Start
@for i in 1..=2 {
    @section(level: 2) { Step ${i} }
    ### Details
}
@appendix { Notes }"#;
    let text = expand(source).unwrap().text;
    assert_eq!(text.matches("@ref(\"chapter-1\")").count(), 2);
    assert_eq!(text.matches("@ref(\"section-1\")").count(), 2);
    assert_eq!(text.matches("@ref(\"appendix-1\")").count(), 2);
    assert_eq!(text.matches("@ref(\"subsection-2\")").count(), 1);
    assert!(!text.contains("@ref(\"subsubsection-"));
    for bad in [
        "depth: 0",
        "depth: 4",
        "depth: 2, depth: 1",
        "pages: maybe",
        "pages: on, pages: off",
        "unknown: on",
        "1",
    ] {
        let bad = format!("@outline(sections, {bad})");
        assert!(expand(&bad).is_err(), "{bad}");
    }
    assert!(expand("@outline(tables, depth: 2)").is_err());
    assert!(expand("@outline(figures, pages: on)").is_err());
}
