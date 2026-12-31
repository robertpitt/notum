use notum_diagnostics::FileId;
use notum_syntax::{Mode, TokenKind, parse};

#[test]
fn incomplete_fences_keep_hidden_dependencies_opaque() {
    let src = "@columns(2) {\r\n~~~~rust\r\n@include(\"ignored.notum\")\r\n} ${x} @data\r\n~~~\r\n~~~~\r\n\n`@unknown`\r\n| A | B |\r\n| @unknown | 2 |\r\n}";
    for (n, _) in src.char_indices() {
        let tree = parse(FileId(0), &src[..n]);
        assert_eq!(
            tree.tokens
                .iter()
                .map(|t| &src[t.span.clone()])
                .collect::<String>(),
            &src[..n]
        );
        assert!(
            !tree
                .commands
                .iter()
                .any(|cmd| &src[cmd.name.clone()] == "include")
        );
    }
    let tree = parse(FileId(0), src);
    assert!(tree.diagnostics.is_empty(), "{:?}", tree.diagnostics);
    assert_eq!(tree.commands.len(), 1);
    let fence = tree.token_at(src.find("ignored").unwrap()).unwrap();
    assert_eq!(
        (fence.mode, fence.kind),
        (Mode::Code, TokenKind::FencedCode)
    );
    assert_eq!(
        tree.token_at(src.find("unknown").unwrap()).unwrap().kind,
        TokenKind::CodeSpan
    );
    assert_eq!(
        tree.token_at(src.rfind("unknown").unwrap()).unwrap().kind,
        TokenKind::PipeRow
    );
}

#[test]
fn nested_visual_blocks_preserve_raw_arguments_and_language_modes() {
    let src = "@theme(article) { graph { node { fill: blue } } }\n@style(base) { stroke: 1pt }\n@draw { @with(style: [base, dark]) { @line(A,B) } }";
    let tree = parse(FileId(0), src);
    assert!(tree.diagnostics.is_empty(), "{:?}", tree.diagnostics);
    assert_eq!(tree.commands.len(), 5);
    assert_eq!(&src[tree.commands[1].args[0].value.clone()], "base");
    assert_eq!(&src[tree.commands[3].args[0].value.clone()], "[base, dark]");
    assert_eq!(
        tree.token_at(src.find("@line").unwrap()).unwrap().mode,
        Mode::Draw
    );
    let cursor = notum_syntax::program::theme_cursor(
        "page { features: { liga: false } } graph { node { color: bl",
    )
    .unwrap();
    assert_eq!(cursor.0, "graph.node");
    assert_eq!(cursor.1.trim(), "color: bl");
}

#[test]
fn code_command_owns_the_fence_and_its_raw_interior() {
    let src = "@columns(2) {\r\n    @code(language: notum, numbers: on) \r\n ~~~~\r\n@include(\"π.notum\")\r\n{ ${x}\r\n~~~\r\n  ~~~~~\r\n}\r\nAfter.";
    let tree = parse(FileId(0), src);
    assert!(tree.diagnostics.is_empty(), "{:?}", tree.diagnostics);
    assert_eq!(tree.commands.len(), 2);
    let code = &tree.commands[1];
    assert_eq!(code.parent, Some(0));
    assert_eq!(code.args.len(), 2);
    assert!(src[code.span.clone()].ends_with("~~~~~"));
    assert_eq!(
        &src[code.body.clone().unwrap()],
        "@include(\"π.notum\")\r\n{ ${x}\r\n~~~"
    );
    assert_eq!(tree.command_at(src.find("include").unwrap()), Some(code));
    let token = tree.token_at(src.find("include").unwrap()).unwrap();
    assert_eq!(
        (token.kind, token.mode),
        (TokenKind::FencedCode, Mode::Code)
    );
    for (n, _) in src.char_indices() {
        let prefix = &src[..n];
        let partial = parse(FileId(0), prefix);
        assert!(
            partial
                .commands
                .iter()
                .all(|c| &prefix[c.name.clone()] != "include")
        );
        assert_eq!(
            partial
                .tokens
                .iter()
                .map(|t| &prefix[t.span.clone()])
                .collect::<String>(),
            prefix
        );
    }
}
