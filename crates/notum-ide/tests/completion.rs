use notum_analysis::{SymbolKind, analyze};
use notum_diagnostics::FileId;
use notum_ide::{Completion, CompletionKind, complete};

fn query(input: &str) -> Vec<Completion> {
    let offset = input.find('¦').unwrap();
    let source = input.replacen('¦', "", 1);
    let analysis = analyze(&source);
    let items = complete(&analysis, FileId(0), offset);
    for item in &items {
        assert!(item.replace.start <= offset && offset <= item.replace.end);
        assert!(source.get(item.replace.clone()).is_some());
    }
    assert!(items.windows(2).all(|pair| pair[0].label < pair[1].label));
    items
}

fn pick(input: &str, label: &str) -> Completion {
    let items = query(input);
    items
        .iter()
        .find(|item| item.label == label)
        .unwrap_or_else(|| panic!("{label} at {input:?} missing from {items:?}"))
        .clone()
}

fn apply(input: &str, label: &str) -> String {
    let item = pick(input, label);
    let mut source = input.replacen('¦', "", 1);
    source.replace_range(item.replace, &item.insert_text);
    source
}

#[test]
fn paper_completions_show_dimensions_and_leave_the_margin_to_the_theme() {
    assert_eq!(pick("@pag¦", "@page").expand("").text, "@page(A4)");
    assert_eq!(pick("@page(Le¦)", "Letter").detail, "215.9 × 279.4 mm");
    assert_eq!(pick("@page(paper: B¦)", "B5").detail, "176 × 250 mm");
    pick("@theme(article) { page { pa¦ } }", "paper");
    pick("@theme(article) { page { paper: Le¦ } }", "Letter");
    assert_eq!(pick("@pagebreak(A¦)", "A3").detail, "297 × 420 mm");
    assert_eq!(
        apply("@pagebreak(paper: Le¦)", "Legal"),
        "@pagebreak(paper: Legal)"
    );
    assert_eq!(
        pick("@style(booklet, for: page) { paper: JIS-B¦ }", "JIS-B5").detail,
        "182 × 257 mm"
    );
    assert_eq!(
        apply("@page(A5, orientation: la¦)", "landscape"),
        "@page(A5, orientation: landscape)"
    );
}

#[test]
fn commands_respect_body_and_existing_delimiters() {
    let root = pick("@col¦", "@columns");
    assert_eq!(root.replace, 0..4);
    assert!(root.snippet.unwrap().contains("${"));
    let nested = pick(
        "@columns(1) { @par¦agraph(size: 12pt) { 内容 } }",
        "@paragraph",
    );
    assert_eq!(nested.snippet, None);
    assert!(
        query("@columns(1) { @¦ }")
            .iter()
            .all(|c| c.label != "@page")
    );
    assert_eq!(pick("@row { @b¦ }", "@box").kind, CompletionKind::Command);
    assert_eq!(
        pick("@math { @de¦ }", "@define").kind,
        CompletionKind::Command
    );
    assert_eq!(apply("中文 👋 @r¦f", "@ref"), "中文 👋 @ref");
}

#[test]
fn named_options_avoid_duplicates_and_replace_the_whole_word() {
    assert_eq!(apply("@paragraph(si¦x)", "size"), "@paragraph(size: )");
    assert_eq!(
        apply("@paragraph(si¦x: 14pt)", "size"),
        "@paragraph(size: 14pt)"
    );
    let items = query("@paragraph(face: italic, ¦)");
    assert!(items.iter().all(|c| c.label != "face"));
    assert!(items.iter().any(|c| c.label == "size"));
    assert_eq!(
        apply("@paragraph(face: bo¦ld)", "bold"),
        "@paragraph(face: bold)"
    );
    assert_eq!(
        pick("@paragraph(face: ¦", "italic").kind,
        CompletionKind::Value
    );
    assert_eq!(
        apply("@paragraph(size: 12p¦x)", "pt"),
        "@paragraph(size: 12pt)"
    );
    assert_eq!(
        apply("@paragraph(size: 1.5e¦)", "em"),
        "@paragraph(size: 1.5em)"
    );
    assert_eq!(
        apply("@table(widths: [16p¦, 1fr])", "px"),
        "@table(widths: [16px, 1fr])"
    );
    assert!(query("@page(margin: 1¦)").iter().all(|c| c.label != "em"));
    assert_eq!(apply("@list(ord¦)", "ordered"), "@list(ordered)");
}

#[test]
fn builtins_aliases_and_scoped_defaults() {
    let fraction = pick(r"$\fr¦$ ", r"\frac");
    assert_eq!(
        fraction.snippet.as_deref(),
        Some(r"\frac{${1:numerator}}{${2:denominator}}${0}")
    );
    assert!(
        pick(r"@equation { \fr¦{a}{b} }", r"\frac")
            .snippet
            .is_none()
    );
    assert!(notum_math_syntax::builtin_names().all(notum_math_syntax::is_builtin));
    pick(r"@equation { \upal¦ }", r"\upalpha");
    pick(r"$\bx¦$", r"\bx");
    assert!(
        query("@math(shorthand: off)\n$\\bx¦$")
            .iter()
            .all(|c| c.label != r"\bx")
    );
    pick("@columns(1) {\n@math(shorthand: off)\n}\n$\\bx¦$", r"\bx");
    assert!(query(r"$\\fr¦$").is_empty());
}

#[test]
fn silent_in_literal_regions_and_invalid_positions() {
    for input in [
        "// @col¦",
        "@code { @col¦ }",
        "@sources { @col¦ }",
        "@data(id: samples) { @col¦ }",
        r"literal \fr¦",
        r#"@figure("x/@col¦")"#,
    ] {
        assert!(query(input).is_empty(), "{input}");
    }
    let a = analyze("💡");
    for (id, i) in [(0, 1), (0, usize::MAX), (1, 0)] {
        assert!(complete(&a, FileId(id), i).is_empty());
    }
}

#[test]
fn chart_columns_follow_the_dataset_binding() {
    let source = "@data(id: sales) {\nYear | Gross profit\n2024 | 36\n}\n@data(id: costs) {\nYear | Overhead\n2024 | 15\n}\n";
    assert_eq!(
        pick(&format!("{source}@chart(data: sa¦)"), "sales").kind,
        CompletionKind::Symbol(SymbolKind::Dataset)
    );
    let input = format!("{source}@chart(data: sales) {{ @series(\"Gr¦\") }}");
    assert_eq!(
        apply(&input, "Gross profit"),
        format!("{source}@chart(data: sales) {{ @series(\"Gross profit\") }}")
    );
    let items = query(&format!("{source}@graph(data: costs) {{ @edge(from: ¦) }}"));
    assert!(items.iter().any(|c| c.label == "Overhead"));
    assert!(items.iter().all(|c| c.label != "Gross profit"));
}

#[test]
fn citation_and_reference_namespaces_are_independent() {
    let source = "@sources {\n@book{design, author={A. Teal}, title={A book}, year={2025}}\n}\n@section(id: \"sec:design\") { Design }\n";
    let input = format!("{source}See @ref(\"sec:d¦zz\")");
    assert_eq!(
        apply(&input, "sec:design"),
        format!("{source}See @ref(\"sec:design\")")
    );
    let input = format!("{source}See [@other; @de¦]");
    assert_eq!(
        apply(&input, "design"),
        format!("{source}See [@other; @design]")
    );
    assert!(
        query(&format!("{source}See [@¦]"))
            .iter()
            .all(|c| c.kind == CompletionKind::Symbol(SymbolKind::Citation))
    );
}

#[test]
fn test_reference_completion_keeps_first_visible_definition() {
    let source = "See [#";
    let mut analysis = analyze(source);
    for (name, owner) in [("z", "first"), ("a", "other"), ("z", "second")] {
        analysis.symbols.push(notum_analysis::Symbol {
            name: name.into(),
            kind: SymbolKind::Label,
            span: FileId(0).span(0..1),
            scope: None,
            owner: Some(owner.into()),
        });
    }

    let items = complete(&analysis, FileId(0), source.len());
    let suggestions: Vec<_> = items
        .iter()
        .map(|item| (item.insert_text.as_str(), item.detail.as_str()))
        .collect();
    assert_eq!(suggestions, [("a]", "other"), ("z]", "first")]);
}

#[test]
fn graph_nodes_and_drawing_points_stay_local() {
    let graph = "@graph {\n@node(Past)\n}\n@graph {\n@node(Present)\nStart -> P¦\n}";
    assert_eq!(
        pick(graph, "Present").kind,
        CompletionKind::Symbol(SymbolKind::Node)
    );
    assert!(query(graph).iter().all(|c| c.label != "Past"));
    let drawing =
        "@draw {\n@point(Past,0,0)\n}\n@draw {\n@point(Present,1,0)\n@line(P¦, (2, 2))\n}";
    assert_eq!(
        pick(drawing, "Present").kind,
        CompletionKind::Symbol(SymbolKind::Point)
    );
    assert!(query(drawing).iter().all(|c| c.label != "Past"));
}

#[test]
fn drawing_commands_complete_the_available_component_terminals() {
    let drawing = "@draw { @mosfet(Q1,(0,0)) }\n@draw {\n@transistor(Q1,(10,10))\n@gate(G,(70,40), type: not)\n@wire(G.a, Q1.¦)\n}";
    let pins = query(drawing);
    assert_eq!(
        pins.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(),
        ["Q1.base", "Q1.collector", "Q1.emitter"]
    );
    assert_eq!(
        apply(&drawing.replace("Q1.¦", "Q1.c¦x"), "Q1.collector"),
        drawing.replace("Q1.¦", "Q1.collector")
    );
    let gates = query(&drawing.replace("Q1.¦", "G.¦"));
    assert_eq!(
        gates.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(),
        ["G.a", "G.out"]
    );
    pick("@draw { @gate(G,(0,0),type: xn¦)", "xnor");
    pick("@draw { @res¦", "@resistor");
    assert!(query("@res¦").iter().all(|c| c.label != "@resistor"));
    pick("@draw {\n@opamp(A,(40,40))\n@wire(A.¦", "A.minus");
    let early = "@draw {\n@wire(M.¦, (20,0))\n@mosfet(M,(0,0))\n}";
    assert!(query(early).is_empty());
}

#[test]
fn local_notation_beats_shorthand_and_imports_supply_arity() {
    let declaration = r"@math { \newcommand{\myInner}[2]{#1 + #2} }";
    let before = format!("$\\myI¦$\n{declaration}");
    assert!(query(&before).is_empty());
    let after = format!("{declaration}\n$\\myI¦$");
    let item = pick(&after, r"\myInner");
    assert_eq!(
        item.snippet.as_deref(),
        Some(r"\myInner{${1:x}}{${2:x}}${0}")
    );

    let input = r#"@math { @define("bx", args: 1) { #1 } }
$\bx¦$"#;
    let item = pick(input, r"\bx");
    assert_eq!(item.kind, CompletionKind::Symbol(SymbolKind::Math));
    assert_eq!(item.snippet.as_deref(), Some(r"\bx{${1:x}}${0}"));
    let input = r#"@math { @use("calculus") }
$\der¦$"#;
    let item = pick(input, r"\deriv");
    assert_eq!(item.snippet.as_deref(), Some(r"\deriv{${1:x}}{${2:x}}${0}"));
    let input = r#"@columns(1) {
@math { @define("myOp") { x } }
}
$\my¦$"#;
    assert!(query(input).iter().all(|c| c.label != r"\myOp"));
}

#[test]
fn plot_suggestions_use_the_curve_variable_and_preserve_surrounding_text() {
    pick("@plot { @area(¦) }", "x");
    pick("@plot { @guide(x: p¦) }", "pi");
    assert!(
        query("@plot { @area(x, baseline: ¦) }")
            .iter()
            .all(|c| c.label != "x")
    );
    let input = "@plot { @function(2*si¦h(x)) }";
    assert_eq!(apply(input, "sin"), "@plot { @function(2*sin(x)) }");
    assert!(pick(input, "sin").snippet.is_none());
    assert_eq!(
        pick("@plot { @polar(co¦) }", "cos").snippet.as_deref(),
        Some("cos(${1:t})${0}")
    );
    assert!(
        query("@plot(domain: -2..=¦)")
            .iter()
            .all(|c| c.label != "x")
    );
    pick("@plot(domain: -2..=p¦)", "pi");
}

#[test]
fn incomplete_strings_and_nested_graph_math() {
    let input = "@section(id: \"sec:intro\") { Heading }\n@ref(\"sec:i¦) and the rest";
    assert!(apply(input, "sec:intro").ends_with("@ref(\"sec:intro\") and the rest"));
    pick("@ref¦", "@ref");
    pick(r"@graph { @node(A) { $\al¦$ } }", r"\alpha");
    for source in ["me@ref¦", r"\@ref¦", r"$@ref¦$", r"@literal { @ref¦ }"] {
        assert!(query(source).is_empty(), "{source}");
    }
}

#[test]
fn incomplete_edits_have_valid_byte_ranges_at_every_cursor() {
    for text in [
        "@graph { @group(\"α\") { @node(X, shape: ci, label: $\\al$) } }",
        "@paragraph(lang: \"ar\", size: 12p, face: it) { źółć }",
        "@chart(data: α) { @series(\"Field, color: blue) }",
        "@plot { @function(sin(2*x) + sqrt(x), domain: 0..=pi) }",
        "@equation { \\frac{x}{\\alpha} }",
    ] {
        let revision = analyze(text);
        for offset in 0..=text.len() {
            for item in complete(&revision, FileId(0), offset) {
                assert!(item.replace.start <= offset && offset <= item.replace.end);
                assert!(text.get(item.replace).is_some());
            }
        }
    }
}

#[test]
fn typing_every_prefix_preserves_coordinate_boundaries() {
    let manuscript = r#"@page(A4, margin: 18mm)
@math { @define("area", args: 1) { #1^2 } }
@columns(2, gap: 4mm) {
@section(id: "sec:menu") { Café 🧑‍🍳 }
See @ref("sec:menu") and $\area{r}$.
@equation { \frac{1}{2} }
@draw(caption: "F") { @point(A, 2, 4) @line(A, (1,2)) }
}"#;
    for (at, _) in manuscript.char_indices() {
        let src = &manuscript[..at];
        let a = analyze(src);
        for d in &a.diagnostics {
            assert!(a.files.slice(&d.primary).is_some(), "{src:?} {d:?}");
            for fix in &d.fixes {
                assert!(a.files.slice(&fix.span).is_some());
            }
        }
        for item in complete(&a, FileId(0), at) {
            assert!(src.get(item.replace.clone()).is_some(), "{src:?} {item:?}");
        }
    }
}

#[test]
fn program_names_follow_visibility_and_preserve_interpolation() {
    let source = "@let spacing: length = 6mm\n@fn width(x: int) = spacing * x\n";
    assert_eq!(
        apply(&format!("{source}Café ${{spa¦m}}."), "spacing"),
        format!("{source}Café ${{spacing}}.")
    );
    let width = pick(&format!("{source}@paragraph(size: wi¦)"), "width");
    assert_eq!(width.expand("").text, "width(x)");
    pick("@let body = 11pt\n@paragraph(size: bo¦)", "body");
    pick("@let photo = \"leaf.png\"\n@figure(ph¦)", "photo");
    pick("@for index in 0..3 { @draw { @dot((in¦, 2)) } }", "index");
    pick(&format!("{source}@let total = sp¦"), "spacing");
    pick("@fn scale(scale_factor: int) = 2 * sc¦", "scale_factor");
    pick("@for point in [1] { ${po¦} }", "point");
    pick("@define note(label: string) { ${la¦} }", "label");
    for input in [
        "${sp¦}\n@let spacing = 1",
        "@for spacing in sp¦ { Body }",
        "@columns(1) {\n@let spacing = 1\n}\n${sp¦}",
        "@code { @let spacing = 1 }\n${sp¦}",
        "@let spacing = 1\n// ${sp¦}",
        "@let spacing = 1\n\\${sp¦}",
        "@let spacing = 1\n@code { ${sp¦} }",
    ] {
        assert!(query(input).iter().all(|i| i.label != "spacing"), "{input}");
    }
}

#[test]
fn component_completion_uses_parameters_and_existing_delimiters() {
    let src = "@let title = \"A\"\n@define note(label: string) { ${label} }\n";
    let item = pick(&format!("{src}@no¦"), "@note");
    assert_eq!(item.expand("").text, "@note(label)");
    assert_eq!(pick(&format!("{src}@no¦(title)"), "@note").snippet, None);
    pick(&format!("{src}@note(ti¦)"), "title");
    assert!(
        query("@define note() { @no¦ }")
            .iter()
            .all(|i| i.label != "@note")
    );
    assert!(
        query("@columns(1) { @define note() { Hi } }\n@no¦")
            .iter()
            .all(|i| i.label != "@note")
    );
}

#[test]
fn component_arguments_offer_unused_names_and_keep_value_completions() {
    let src = "@let rowCount = 3\n@define layoutCard(title: string, rows, band) { ${title} }\n";
    let mixed = format!("{src}@layoutCard(\"Café\", ro¦, band: 12)");
    let item = pick(&mixed, "rows");
    assert_eq!(item.kind, CompletionKind::Option);
    assert_eq!(item.expand("").text, "rows: ");
    assert_eq!(
        apply(&mixed, "rows"),
        format!("{src}@layoutCard(\"Café\", rows: , band: 12)")
    );
    assert_eq!(
        apply(&format!("{src}@layoutCard(band: 12, ro¦w: 3)"), "rows"),
        format!("{src}@layoutCard(band: 12, rows: 3)")
    );
    let options = |call: &str| {
        query(&format!("{src}{call}"))
            .into_iter()
            .filter(|x| x.kind == CompletionKind::Option)
            .map(|x| x.label)
            .collect::<Vec<_>>()
    };
    assert_eq!(options("@layoutCard(¦"), ["band", "rows", "title"]);
    assert_eq!(options("@layoutCard(\"A: B\", ¦, rows: 3)"), ["band"]);
    assert_eq!(options("@layoutCard(band: 12, ¦)"), ["rows", "title"]);
    assert!(options("@layoutCard(title: ¦)").is_empty());
    assert!(options("@layoutCard([{x: ro¦}])").is_empty());
    pick(&format!("{src}@layoutCard(rows: ro¦)"), "rowCount");
    pick(&mixed, "rowCount");
}

#[test]
fn component_arguments_use_the_nearest_visible_definition() {
    let src = "@define labelCard(outer) { Text }\n@box { @define labelCard(inner) { Text }\n";
    let inner = query(&format!("{src}@labelCard(¦) }}"));
    assert!(inner.iter().any(|i| i.label == "inner"));
    assert!(inner.iter().all(|i| i.label != "outer"));
    let outer = query(&format!("{src}}}\n@labelCard(¦)"));
    assert!(outer.iter().any(|i| i.label == "outer"));
    assert!(outer.iter().all(|i| i.label != "inner"));
    for input in [
        "@math { @define labelCard(outer) { x } }\n@labelCard(¦)",
        "@code { @define labelCard(outer) { Text } }\n@labelCard(¦)",
        "@labelCard(¦)\n@define labelCard(outer) { Text }",
    ] {
        assert!(query(input).iter().all(|i| i.label != "outer"), "{input}");
    }
}

#[test]
fn style_and_template_names_follow_targets_and_inheritance() {
    let src = "@style(note, for: paragraph) { size: 14pt }\n@style(lead-in, extends: note) { face: bold }\n@style(card, for: panel) { width: 40% }\n@template(report, extends: article) { paragraph: note }\n";
    assert_eq!(
        apply(&format!("{src}@paragraph(style: le¦ad)"), "lead-in"),
        format!("{src}@paragraph(style: lead-in)")
    );
    pick(&format!("{src}@panel(style: ca¦)"), "card");
    pick(&format!("{src}@page(A4, template: re¦)"), "report");
    pick(&format!("{src}@style(detail, extends: no¦)"), "note");
    pick(&format!("{src}@template(brief, extends: re¦)"), "report");
    pick(
        &format!("{src}@template(brief) {{ paragraph: le¦ }}"),
        "lead-in",
    );
    assert!(
        query(&format!("{src}@paragraph(style: ¦)"))
            .iter()
            .all(|i| i.label != "card" && i.label != "report")
    );
}

#[test]
fn declaration_options_and_inherited_fields_follow_the_target() {
    for command in ["style", "master", "template"] {
        pick(&format!("@{command}(na¦)"), "name");
        pick(&format!("@{command}(sample, ex¦)"), "extends");
    }
    pick("@style(name: label, fo¦)", "for");
    let src = "@style(name: ink) { color: teal }\n\
               @style(for: code, name: listing, extends: ink) { highlight: off }\n\
               @style(strokeOnly) { stroke: 1pt }\n\
               @style(thick, extends: strokeOnly) { color: red }\n\
               @master(name: sheet) { columns: 2 }\n";
    pick(
        &format!("{src}@style(block, extends: listing) {{ high¦ }}"),
        "highlight",
    );
    pick(&format!("{src}@code(style: lis¦)"), "listing");
    pick(&format!("{src}@master(book, extends: sh¦)"), "sheet");
    let choices = query(&format!("{src}@style(title, for: section, extends: ¦)"));
    assert!(choices.iter().any(|item| item.label == "ink"));
    for name in ["sheet", "listing", "strokeOnly", "thick", "title"] {
        assert!(!choices.iter().any(|c| c.label == name), "{name}");
    }
    let choices = query(&format!("{src}@template(book, extends: ¦)"));
    assert!(choices.iter().any(|item| item.label == "article"));
    assert!(!choices.iter().any(|item| item.label == "ink"));
}

#[test]
fn complete_layout_commands_in_context() {
    let header = "@master(menu) { columns: 2 }\n";
    pick(&format!("{header}@pagebreak(master: me¦)"), "menu");
    pick(&format!("{header}@master(supper, extends: me¦)"), "menu");
    pick("@grid(columns: 2) { @ce¦ }", "@cell");
    pick(
        "@grid(columns: 2) { @region(dish) { @par¦ } }",
        "@paragraph",
    );
    pick("@draw(float: ne¦)", "next");
    pick(
        "@chapter(id: \"ch:first\") { Menu }\n@entry(\"Soup\", target: \"ch:f¦\")",
        "ch:first",
    );
}

#[test]
fn collections_complete_in_brackets_and_braces_only() {
    assert_eq!(
        apply("@page(features: ¦)", "{liga: true, kern: true}"),
        "@page(features: {liga: true, kern: true})"
    );
    assert_eq!(
        apply("@grid(regions: ¦)", "[[left, right]]"),
        "@grid(regions: [[left, right]])"
    );
    assert!(query(r#"@table(align: "left,de¦")"#).is_empty());
    assert!(query(r#"@page(features: "ke¦")"#).is_empty());
}

#[test]
fn shortcuts_positions_styles_and_structures() {
    assert_eq!(
        apply("# Résumé {#cafe}\nSee [#ca¦", "cafe"),
        "# Résumé {#cafe}\nSee [#cafe]"
    );
    assert_eq!(
        apply("# Résumé {#cafe}\nSee @ref(ca¦", "cafe"),
        "# Résumé {#cafe}\nSee @ref(cafe"
    );
    assert_eq!(apply("@columns(cou¦)", "count"), "@columns(count: )");
    assert_eq!(
        apply("@columns(balance: fa¦)", "false"),
        "@columns(balance: false)"
    );
    assert_eq!(
        apply("@grid(widths: [2f¦, 1fr])", "fr"),
        "@grid(widths: [2fr, 1fr])"
    );
    assert_eq!(
        apply("@table(align: [left, de¦])", "decimal"),
        "@table(align: [left, decimal])"
    );
    assert_eq!(apply("@style(a, for: gr¦)", "grid"), "@style(a, for: grid)");
    pick(
        "@style(a, for: page) { margin: 18mm }\n@page(A4, style: a¦)",
        "a",
    );
    pick(
        "@style(b, for: paragraph) { face: bold }\n@with(style: b¦) { }",
        "b",
    );
    pick("@page(A4, footer: \"${pa¦}\")", "pages");
    pick("Rice@foot¦", "@footnote");
    pick("#¦", "# Heading");
    pick("```¦", "``` Code");
    assert!(query("```notum\n[#ca¦\n```").is_empty());
}

#[test]
fn maths_snippets_teach_named_signatures() {
    assert!(query("@math { @define sq(¦) { x } }").is_empty());
    let block = pick("@mat¦", "@math").expand("");
    let definition = pick("@math { @de¦ }", "@define").expand("");
    assert_eq!(definition.text, "@define name() { x }");
    assert!(block.text.contains(&definition.text));
    let source = format!("{}\n@equation {{ \\name }}", block.text);
    let a = analyze(&source);
    assert!(a.diagnostics.is_empty(), "{:?}", a.diagnostics);
    let input = r"@math { @define sq(x) { (${x})^2 } }
$\sq¦$";
    assert_eq!(pick(input, r"\sq").expand("").text, r"\sq{x}");
}

#[test]
fn named_parameter_and_property_completions() {
    pick("@math { @define ratio(num,den) { ${nu¦} } }", "num");
    pick(
        "@math { @define ratio(num,den) { \\frac{${num}}{${den}} } }\n$\\rat¦$",
        r"\ratio",
    );
    pick("@style(menu, for: page) { wid¦ }", "widths");
    pick("@style(intro, for: paragraph) { face: it¦ }", "italic");
    pick("@list(ty¦)", "type");
}

#[test]
fn binding_completion_and_inherited_style_fields_share_the_schema() {
    let bindings = "@let stripes = true\n@let sizes = [40%, 60%]\n@let options = {liga: true}\n";
    pick(&format!("{bindings}@table(stripe: str¦)"), "stripes");
    pick(&format!("{bindings}@grid(widths: si¦)"), "sizes");
    pick(&format!("{bindings}@page(features: op¦)"), "options");
    assert!(
        query(&format!("{bindings}@table(stripe: ¦)"))
            .iter()
            .all(|c| c.label != "sizes")
    );
    let base = "@style(base, for: page) { paper: A4 }\n";
    pick(&format!("{base}@style(sheet, extends: ba¦)"), "base");
    pick(
        &format!("{base}@style(sheet, extends: base) {{ mar¦ }}"),
        "margin",
    );
    pick(
        &format!("{base}@style(sheet, extends: base) {{ margin: 20m¦ }}"),
        "mm",
    );
    pick(
        &format!("{bindings}@style(sheet, for: page) {{ widths: si¦ }}"),
        "sizes",
    );
    pick("@row { @box(width: 2f¦) { A } }", "fr");
}

#[test]
fn style_lists_and_shortcut_variants_complete_at_the_cursor() {
    assert_eq!(
        apply("@style(sheet, for: page) { widths: [1fr, 2f¦] }", "fr"),
        "@style(sheet, for: page) { widths: [1fr, 2fr] }"
    );
    pick(
        r#"@style(sheet, for: page) { footer: "${page} / ${pa¦}" }"#,
        "pages",
    );
    for (marker, expected) in [("+", "+ Item"), ("*", "* Item"), ("~~~", "~~~ Code")] {
        let expansion = pick(&format!("{marker}¦"), expected).expand("");
        assert!(expansion.text.starts_with(marker));
        assert!(
            notum_analysis::analyze(&expansion.text)
                .diagnostics
                .is_empty()
        );
    }
}

#[test]
fn themes_complete_inside_incomplete_nested_roles() {
    pick("@th¦", "@theme");
    for name in ["article", "report", "book", "letter", "slides"] {
        pick("@theme(¦)", name);
    }
    assert_eq!(
        query("@theme(¦)")
            .iter()
            .filter(|item| item.kind == CompletionKind::Value)
            .count(),
        5
    );
    pick("@theme(article) { sec¦", "section");
    pick("@theme(article) { draw { str¦", "stroke");
    assert_eq!(
        apply(
            "@theme(article) { graph { node { shape: rou¦d } } }",
            "rounded"
        ),
        "@theme(article) { graph { node { shape: rounded } } }"
    );
    pick("@theme(article) { table { header { fill: bl¦", "black");
    pick("@theme(article) { table { cell { padding: 4p¦", "pt");
    pick("@theme(article) { table { cell { face: it¦", "italic");
    pick("@theme(article) { table { header { face: bo¦", "bold");
    pick("@table(header_face: bo¦", "bold");
    pick("@table(cell_face: reg¦", "regular");
    pick(
        "@theme(article) { graph { node { fill: black } edge { stro¦",
        "stroke",
    );
    pick(
        "@theme(article) { section { size: 12pt } paragraph { lead¦",
        "leading",
    );
    pick(
        "@theme(article) { graph { edge { color: light-or¦",
        "light-orange",
    );
    pick("@style(accent) { opac¦", "opacity");
    pick(
        "@style(name: accent) { color: red }\n@section(style: ac¦)",
        "accent",
    );
    pick("@style(accent) { color: gr¦", "gray");
    assert!(
        !query("@theme(article) { section { ¦")
            .iter()
            .any(|c| c.label == "id")
    );
}

#[test]
fn visual_styles_complete_in_lists_and_graphic_scopes() {
    let src = "@style(base) { color: black }\n@style(large) { size: 15pt }\n";
    assert_eq!(
        apply(&format!("{src}@section(style: [base, la¦r])"), "large"),
        format!("{src}@section(style: [base, large])")
    );
    pick(&format!("{src}@with(style: ba¦"), "base");
    pick(&format!("{src}@draw {{ @line(A,B,style: ba¦"), "base");
    pick("@draw { @wi¦", "@with");
    pick("@draw { @with(stroke: 1pt) { @li¦", "@line");
    pick("@draw { @with(stroke: 1pt) { @line(A,B, dash: d¦", "dashed");
    pick("@plot { @function(x, style: d¦", "dashed");
    pick(
        "@graph { @with(stroke: 1pt) { @node(A, shape: rou¦",
        "rounded",
    );
    pick("@table(header_fi¦", "header_fill");
}

#[test]
fn colour_bindings_are_available_in_themes_and_named_styles() {
    let prefix = "@let primary = \"#195994\"\n@let label = \"Service\"\n@let accent = \"purple\"\n";
    pick(
        &format!("{prefix}@theme(article) {{ section {{ color: pri¦"),
        "primary",
    );
    pick(&format!("{prefix}@style(badge) {{ fill: acc¦"), "accent");
    assert!(
        !query(&format!("{prefix}@paragraph(color: ¦)"))
            .iter()
            .any(|c| c.label == "label")
    );
}

#[test]
fn reusable_styles_use_the_actual_command_context() {
    let source = "@style(label) { face: italic }\n@style(path) { stroke: 1pt }\n";
    for (tail, yes, no) in [
        ("@paragraph(style: ¦)", "label", "path"),
        ("@draw { @line(A,B,style: ¦)", "path", "label"),
        ("@section(style: ¦)", "label", "path"),
    ] {
        let items = query(&format!("{source}{tail}"));
        assert!(items.iter().any(|c| c.label == yes), "{tail}");
        assert!(!items.iter().any(|c| c.label == no), "{tail}");
    }
    let items = query(&format!("{source}@chart {{ @line(\"value\", style: ¦)"));
    assert!(!items.iter().any(|c| c.label == "path"));
}

#[test]
fn complete_link_text_destinations_for_unlabelled_headings() {
    assert_eq!(
        apply("# First steps\nSee [here](#fi¦", "first-steps"),
        "# First steps\nSee [here](#first-steps)"
    );
    assert_eq!(
        apply("# First steps\nSee [here](#fi¦)", "first-steps"),
        "# First steps\nSee [here](#first-steps)"
    );
}

#[test]
fn test_complete_math_prefix_matches_vocabulary() {
    // -- Setup & Fixtures
    let mut names: Vec<_> = notum_math_syntax::builtin_names()
        .chain(notum_math_expand::shorthand_commands().map(|(name, _)| name))
        .collect();
    names.sort_unstable();
    names.dedup();

    // -- Exec & Check
    for prefix in ["", "a", "A", "fr", "up", "z", "zzzz", "ZZ"] {
        let source = format!("$\\{prefix}¦$");
        let expected: Vec<_> = names
            .iter()
            .filter(|name| name.starts_with(prefix))
            .map(|name| format!("\\{name}"))
            .collect();
        let actual: Vec<_> = query(&source).into_iter().map(|item| item.label).collect();
        assert_eq!(actual, expected, "{source}");
    }
}

#[test]
fn code_command_fences_complete_without_a_second_language() {
    for fence in ["~~~", "```"] {
        let label = format!("{fence} Code");
        let authored = format!("@code(language: notum, frame: on)\n    {fence}¦");
        let completed = apply(&authored, &label);
        assert_eq!(
            completed,
            format!("@code(language: notum, frame: on)\n    {fence}\ncode\n{fence}")
        );
        assert!(analyze(&completed).diagnostics.is_empty());
        assert!(query(&format!("@code\n{fence}\n@col¦\n{fence}")).is_empty());
        assert_eq!(
            apply(&format!("{fence}¦"), &label),
            format!("{fence}rust\ncode\n{fence}")
        );
    }
}
