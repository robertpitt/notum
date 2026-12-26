use notum_diagnostics::FileId;
use notum_syntax::{
    TokenKind, parse,
    program::{delimiter, fields},
};

#[test]
fn test_parse_whitespace_mixed_ascii_and_unicode() {
    // -- Setup & Fixtures
    let gap = " \t\u{b}\r\n\u{a0} \u{2003}\n";
    let source = format!("{gap}Été{gap}@page(A4,{gap}margin:{gap}12mm)");

    // -- Exec
    let tree = parse(FileId(7), &source);
    let spaces: Vec<_> = tree
        .tokens
        .iter()
        .filter(|t| t.kind == TokenKind::Whitespace)
        .map(|t| &source[t.span.clone()])
        .collect();

    // -- Check
    assert!(tree.diagnostics.is_empty());
    assert_eq!(spaces, [gap; 4]);
}

#[test]
fn test_program_fields_keep_empty_and_unfinished_values() {
    // -- Setup & Fixtures
    let first = "x: \"Été,;\n☕\"";
    let nested = "y: [(1,2),{key: 3}]";
    let source = format!("{first},{nested};\nz: 4,,");

    // -- Exec & Check
    assert_eq!(
        fields(&source, true).collect::<Vec<_>>(),
        [first, nested, "", "z: 4", "", ""]
    );
    assert_eq!(
        fields(&source, false).collect::<Vec<_>>(),
        [first, "y: [(1,2),{key: 3}];\nz: 4", "", ""]
    );
    for text in ["", "name: [a, b", "name: \"A,B", "x: {a: [1, 2]; y: 3"] {
        assert_eq!(fields(text, true).collect::<Vec<_>>(), [text]);
    }
}

#[test]
fn test_program_delimiter_honors_escapes_quotes_and_line_limits() {
    // -- Setup & Fixtures
    let prefix = r#"f([2, 3]) + ")" + \) + "Été\" )""#;

    // -- Exec & Check
    assert_eq!(delimiter(&format!("{prefix})"), b')'), Some(prefix.len()));
    for text in ["x\\\n}", "\"\r\"}", "f(\n)}"] {
        assert_eq!(delimiter(text, b'}'), None, "{text:?}");
    }
}

#[test]
fn lists_records_and_colon_in_bare_labels_survive_losslessly() {
    let source = "Été.\n@page(paper: A4, features: {kern: true, liga: false})\n@grid(widths: [1fr, 2fr], regions: [[a, b], [c, d]]) { }\n@section(id: sec:notes) { Title }\nSee @ref(sec:notes).";
    let tree = parse(FileId(0), source);
    assert!(tree.diagnostics.is_empty(), "{:?}", tree.diagnostics);
    let values: Vec<_> = tree
        .commands
        .iter()
        .flat_map(|c| &c.args)
        .map(|arg| &source[arg.value.clone()])
        .collect();
    assert_eq!(
        values,
        [
            "A4",
            "{kern: true, liga: false}",
            "[1fr, 2fr]",
            "[[a, b], [c, d]]",
            "sec:notes",
            "sec:notes"
        ]
    );
    assert!(tree.commands.last().unwrap().args[0].name.is_none());
    for (n, _) in source.char_indices() {
        let tree = parse(FileId(0), &source[..n]);
        let round_trip: String = tree
            .tokens
            .iter()
            .map(|t| &source[t.span.clone()])
            .collect();
        assert_eq!(round_trip, &source[..n]);
    }
}

#[test]
fn incomplete_collection_stays_in_its_argument() {
    let source =
        "@page(A4, features: {\n    liga: false,\n    kern: true\n})\n@columns(widths: [1fr, 2f";
    let tree = parse(FileId(0), source);
    assert_eq!(tree.commands[0].args.len(), 2);
    assert_eq!(tree.commands[1].args.len(), 1);
    assert_eq!(&source[tree.commands[1].args[0].value.clone()], "[1fr, 2f");
    assert!(!tree.diagnostics.is_empty());
}
