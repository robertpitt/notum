use notum_parser::{InlineKind, parse_spanned};

#[test]
fn scoped_columns_leave_the_logical_document_intact() {
    let src = "Before\n@columns(2) { First }\nAfter\n@columns(3) { Next }\nLast";
    let p = parse_spanned(src).unwrap().paper;
    assert_eq!(p.blocks.len(), 5);
    assert_eq!(p.column_regions[0].blocks, 1..2);
    assert_eq!(p.column_regions[1].blocks, 3..4);
    assert_eq!(p.columns, 1);
    assert!(parse_spanned("@columns(2) { Text }\n@columnbreak\nAfter").is_err());
    assert!(parse_spanned("@columns(2) { @columns(2) { Text } }").is_err());
}

#[test]
fn inline_and_block_footnotes_share_one_counter_and_keep_spans() {
    let src = "Café@footnote{**Dark** roast.} and tea@footnote { See @ref(\"s\"). }.\n@section(id: \"s\") { Drinks }\nWater.\n@footnote { Still. }";
    let p = parse_spanned(src).unwrap().paper;
    assert_eq!(p.blocks[0].text, "Café and tea.");
    assert_eq!(p.blocks[1].note, "1");
    assert_eq!(p.blocks[2].note, "2");
    assert_eq!(p.blocks[5].note, "3");
    assert!(matches!(
        p.blocks[0].inlines[1].kind,
        InlineKind::Footnote(1)
    ));
    assert!(matches!(p.blocks[1].inlines[0].kind, InlineKind::Strong(_)));
    assert_eq!(&src[p.blocks[1].span.clone()], "@footnote{**Dark** roast.}");
    assert_eq!(
        &src[p.blocks[0].inlines[3].span.clone()],
        "@footnote { See @ref(\"s\"). }"
    );
    assert!(p.blocks[2].text.contains("Section"));
    for bad in [
        "Tea@footnote{}",
        "Tea@footnote{nested@footnote{no}}",
        "@row { @box { Tea@footnote{no} } }",
    ] {
        assert!(parse_spanned(bad).is_err(), "{bad}");
    }
    let literal = parse_spanned("Say @literal { @footnote{One} }.").unwrap();
    assert_eq!(literal.paper.blocks.len(), 1);
}
