use notum_diagnostics::FileId;
use notum_syntax::parse;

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
