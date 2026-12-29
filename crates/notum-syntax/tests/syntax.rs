use notum_diagnostics::FileId;
use notum_syntax::{Mode, TokenKind, Tree, parse};

fn checked(source: &str) -> Tree {
    let tree = parse(FileId(7), source);
    let mut offset = 0;
    for token in &tree.tokens {
        assert_eq!(token.span.start, offset);
        assert!(source.get(token.span.clone()).is_some());
        assert_eq!(token.kind == TokenKind::Missing, token.span.is_empty());
        if !token.span.is_empty() {
            assert_eq!(tree.token_at(offset), Some(token));
        }
        offset = token.span.end;
    }
    assert_eq!(offset, source.len());
    assert_eq!(tree.token_at(offset), None);
    for (index, cmd) in tree.commands.iter().enumerate() {
        assert!(source[cmd.span.clone()].starts_with('@'));
        assert_eq!(tree.command_at(cmd.span.start), Some(cmd));
        assert_eq!(cmd.name.start, cmd.span.start + 1);
        assert!(cmd.name.end <= cmd.span.end);
        if let Some(parent) = cmd.parent {
            assert!(parent < index);
            let body = tree.commands[parent].body.as_ref().unwrap();
            assert!(body.start <= cmd.span.start && cmd.span.end <= body.end);
        }
        for arg in &cmd.args {
            let args = cmd.arguments.as_ref().unwrap();
            assert!(args.start <= arg.value.start && arg.value.end <= args.end);
            let text = &source[arg.value.clone()];
            assert_eq!(text.trim(), text);
        }
    }
    for diagnostic in &tree.diagnostics {
        assert_eq!(diagnostic.primary.file, FileId(7));
        assert!(source.get(diagnostic.primary.range.clone()).is_some());
    }
    tree
}

#[test]
fn prose_tokens_preserve_utf8_and_whitespace_boundaries() {
    let source = "Aé\u{a0}B \u{2003}Δ\r\n中\t🙂";
    let tree = checked(source);
    let tokens: Vec<_> = tree
        .tokens
        .iter()
        .map(|token| (token.kind, &source[token.span.clone()]))
        .collect();
    use TokenKind::{Text, Whitespace};
    assert_eq!(
        tokens,
        [
            (Text, "Aé\u{a0}B"),
            (Whitespace, " \u{2003}"),
            (Text, "Δ"),
            (Whitespace, "\r\n"),
            (Text, "中"),
            (Whitespace, "\t"),
            (Text, "🙂"),
        ]
    );
}

#[test]
fn kitchen_sync_is_structurally_complete() {
    let source = include_str!("../../../examples/kitchen-sync.notum");
    let tree = checked(source);
    assert!(tree.diagnostics.is_empty(), "{:#?}", tree.diagnostics);
    for label in [
        "theme", "equation", "define", "row", "box", "point", "span", "rows",
    ] {
        assert!(
            tree.commands
                .iter()
                .any(|cmd| &source[cmd.name.clone()] == label),
            "{label}"
        );
    }
    assert!(tree.tokens.iter().any(|t| t.kind == TokenKind::FencedCode));
    for mode in [
        Mode::Document,
        Mode::Inline,
        Mode::Math,
        Mode::Bibliography,
        Mode::Data,
        Mode::Table,
        Mode::Graph,
        Mode::Chart,
        Mode::Draw,
        Mode::Plot,
        Mode::Notation,
    ] {
        assert!(
            tree.tokens.iter().any(|token| token.mode == mode),
            "{mode:?}"
        );
    }
}

#[test]
fn kitchen_sync_keeps_documentation_examples_literal() {
    let source = include_str!("../../../examples/kitchen-sync.notum");
    let tree = checked(source);
    // A reader can copy a file-based figure or define a card from the guide.
    // Neither snippet should add a dependency or a second live definition.
    let commands = |name: &str| {
        tree.commands
            .iter()
            .filter(|cmd| &source[cmd.name.clone()] == name)
            .map(|cmd| &source[cmd.span.clone()])
            .collect::<Vec<_>>()
    };
    assert_eq!(commands("theme").len(), 1);
    assert_eq!(commands("page").len(), 1);
    assert_eq!(
        commands("define")
            .iter()
            .filter(|s| s.starts_with("@define card("))
            .count(),
        1
    );
    let literal = r#"@figure("plates.svg""#;
    assert!(
        tree.tokens
            .iter()
            .any(|t| t.kind == TokenKind::FencedCode && source[t.span.clone()].contains(literal))
    );
    assert!(!commands("figure").iter().any(|s| s.contains(literal)));
}

#[test]
fn exact_header_and_nested_ranges() {
    let source = "📐\r\n@draw ( caption: \"Café, π\" ) {\n @label((75, 91), $\\frac{1}{4}$) }";
    let tree = checked(source);
    assert!(tree.diagnostics.is_empty());
    let outer = &tree.commands[0];
    assert_eq!(
        &source[outer.arguments.clone().unwrap()],
        " caption: \"Café, π\" "
    );
    assert_eq!(&source[outer.args[0].name.clone().unwrap()], "caption");
    assert_eq!(&source[outer.args[0].value.clone()], "\"Café, π\"");
    let inner = &tree.commands[1];
    assert_eq!(inner.parent, Some(0));
    assert_eq!(&source[inner.args[0].value.clone()], "(75, 91)");
    assert_eq!(&source[inner.args[1].value.clone()], "$\\frac{1}{4}$");
    let math = tree.token_at(source.find('\\').unwrap()).unwrap();
    assert_eq!(math.kind, TokenKind::MathCommand);
    assert_eq!(math.mode, Mode::Math);
    assert_eq!(&source[math.span.clone()], "\\frac");
}

#[test]
fn embedded_languages_keep_their_own_punctuation() {
    let source = r#"// @title { comment
@code { @foo("bar") { $x } }
@sources { @book{id, title={A book}} }
@data { @row, $9 }
@paragraph { mail@site.org [@alpha; @beta] \@ \} @literal { @ref( ) } }
@math { @define("op") { \{a\} } }"#;
    let tree = checked(source);
    assert!(tree.diagnostics.is_empty(), "{:?}", tree.diagnostics);
    let labels: Vec<_> = tree
        .commands
        .iter()
        .map(|cmd| &source[cmd.name.clone()])
        .collect();
    assert_eq!(
        labels,
        [
            "code",
            "sources",
            "data",
            "paragraph",
            "literal",
            "math",
            "define"
        ]
    );
    assert_eq!(tree.tokens[0].kind, TokenKind::Comment);
    assert_eq!(
        tree.token_at(source.find("@foo").unwrap()).unwrap().mode,
        Mode::Code
    );
    assert_eq!(
        tree.token_at(source.find("@beta").unwrap()).unwrap().kind,
        TokenKind::Citation
    );
}

#[test]
fn errors_recover_at_the_next_block() {
    for (prefix, code) in [
        ("@", "F0101"),
        ("@page(margin: 3mm", "F0102"),
        ("@page(title: \"unfinished", "F0001"),
        ("@paragraph { incomplete", "F0102"),
        ("@equation { \\frac{x}", "F0102"),
        ("text [@key", "F0106"),
        ("text $\\fr", "F0106"),
        ("}", "F0103"),
        ("@page(margin: )", "F0104"),
        ("@page(margin: 2mm grid: 5pt)", "F0105"),
    ] {
        let source = format!("{prefix}\n@section {{ Next }}");
        let tree = checked(&source);
        assert_eq!(tree.diagnostics[0].code, code, "{prefix}");
        let next = tree.commands.last().unwrap();
        assert_eq!(next.parent, None, "{prefix}");
        assert_eq!(&source[next.name.clone()], "section");
    }
}

#[test]
fn retained_partial_values_and_insertion_points() {
    let source = "@columns(2, gap: ";
    let tree = checked(source);
    let args = &tree.commands[0].args;
    assert_eq!(args[1].value, source.len()..source.len());
    assert_eq!(&source[args[1].name.clone().unwrap()], "gap");
    assert!(
        tree.diagnostics
            .iter()
            .all(|d| d.incomplete && d.primary.range == args[1].value)
    );
    assert_eq!(tree.command_at(source.len()), Some(&tree.commands[0]));
}

#[test]
fn all_typing_prefixes_are_lossless() {
    for source in [
        "🔬 @columns(2,gap: 3.0mm){ @paragraph { Hé $\\frac{x}{π}$ @ref(\"φ\") [@hi] } }",
        "@draw { @line((4,2), (0,1), color: black) }",
        "@page(, : , grid: 2pt margin: \")\" ) } @ @@@ \0 End",
    ] {
        for end in source
            .char_indices()
            .map(|(offset, _)| offset)
            .chain([source.len()])
        {
            checked(&source[..end]);
        }
    }
}

#[test]
fn excessive_nesting_and_errors_are_bounded() {
    let tree = checked(&"@columns { ".repeat(1_000));
    assert_eq!(tree.diagnostics[0].code, "F0107");
    let tree = checked(&"}".repeat(1_000));
    assert_eq!(tree.diagnostics.len(), 64);
}

#[test]
fn plain_table_cells_and_graph_comments_are_opaque() {
    let tree =
        checked("@table { Price | Contact\n $9 | @example }\n@graph { A -> B // @node(C)\n}");
    assert!(tree.diagnostics.is_empty());
    assert_eq!(tree.commands.len(), 2);
    assert!(tree.tokens.iter().any(|t| t.kind == TokenKind::Comment));
}

#[test]
fn braced_graph_node_labels_can_contain_math() {
    let src = r"@graph { @node(A) { $\alpha$ } @node(B) { email@site.org } }";
    let tree = checked(src);
    assert!(tree.diagnostics.is_empty());
    assert_eq!(tree.commands.len(), 3);
    assert_eq!(
        tree.token_at(src.find('\\').unwrap()).unwrap().mode,
        Mode::Math
    );
}

#[test]
fn directive_headers_bodies_and_nested_includes_are_lossless() {
    let src = r#"@let n = 2
@fn twice(a: int) = a*2
@style(heading, for: paragraph) { size: pt(twice(n)) }
@template(paper, extends: article-v1) { margin: 10mm }
@define card(label: string) {
    @paragraph(style: heading) { ${label}: ${n} and ${x+y}$ }
    @content
}
@for i in 0..n {
    @if i == 1 { @card("π") {
        @include("test.notum")
    } } @else { Other }
}
@draw {
    @for i in [1, 2] {
        @circle((i, twice(i)), 3)
    }
}
@math { @define("foo") { \alpha } }"#;
    let tree = checked(src);
    assert!(tree.diagnostics.is_empty(), "{:?}", tree.diagnostics);
    let header = |i: usize| &src[tree.commands[i].arguments.clone().unwrap()];
    assert_eq!(header(0), "n = 2");
    assert_eq!(header(1), "twice(a: int) = a*2");
    for (index, key, value) in [(2, "for", "paragraph"), (3, "extends", "article-v1")] {
        let arg = &tree.commands[index].args[1];
        assert_eq!(&src[arg.name.clone().unwrap()], key);
        assert_eq!(&src[arg.value.clone()], value);
    }
    assert_eq!(header(4), "card(label: string)");
    let mut current = tree.command_at(src.find("@include").unwrap()).unwrap();
    for parent in ["card", "if", "for"] {
        current = &tree.commands[current.parent.unwrap()];
        assert_eq!(&src[current.name.clone()], parent);
    }
    let circle = tree.command_at(src.find("@circle").unwrap()).unwrap();
    assert_eq!(&src[circle.args[0].value.clone()], "(i, twice(i))");
    let math = tree.commands.last().unwrap();
    assert_eq!(&src[math.args[0].value.clone()], "\"foo\"");
    assert_eq!(
        tree.token_at(src.find("\\alpha").unwrap()).unwrap().mode,
        Mode::Math
    );
    for (i, _) in src.char_indices() {
        checked(&src[..i]);
    }
}

#[test]
fn component_records_and_incomplete_interpolation() {
    let src = r#"@card({name: "π", values: [1, 2]}, sizes: [2, 3]) { Content }"#;
    let tree = checked(src);
    assert!(tree.diagnostics.is_empty());
    let args = &tree.commands[0].args;
    assert_eq!(args.len(), 2);
    assert!(args[0].name.is_none());
    assert_eq!(&src[args[1].name.clone().unwrap()], "sizes");
    assert_eq!(&src[args[1].value.clone()], "[2, 3]");
    let src = "Interrupted ${n\n@section { Next }";
    let tree = checked(src);
    assert_eq!(tree.diagnostics.len(), 1);
    assert_eq!(&src[tree.commands[0].name.clone()], "section");
}

#[test]
fn master_headers_are_lossless_and_grids_respect_drawing_context() {
    let src = r#"@master(report, extends: base) { header: "@region {page}", columns: 2 }
@grid(master: report) { @cell { A } @cell { B } }
@draw { @grid(A,B,step: 12) }"#;
    let tree = checked(src);
    assert!(tree.diagnostics.is_empty(), "{:?}", tree.diagnostics);
    let names: Vec<_> = tree.commands.iter().map(|c| &src[c.name.clone()]).collect();
    assert_eq!(names, ["master", "grid", "cell", "cell", "draw", "grid"]);
    assert_eq!(
        &src[tree.commands[0].arguments.clone().unwrap()],
        "report, extends: base"
    );
    assert_eq!(tree.commands[2].parent, Some(1));
    assert_eq!(tree.commands[5].parent, Some(4));
    assert_eq!(
        tree.token_at(src.rfind("@grid").unwrap()).unwrap().mode,
        Mode::Draw
    );
}
