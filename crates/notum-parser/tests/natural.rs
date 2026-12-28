use notum_parser::{InlineKind, parse_spanned};

#[test]
fn prose_prices_and_math_can_share_a_line() {
    let src = "@page(margin: 20mm, language: en)\n@paragraph(face: \"bold\", lang: zh-Hant) { ~20% pay $5 to $10 for $2x + 1$ or $5$. }";
    let paper = parse_spanned(src).unwrap().paper;
    assert_eq!(paper.margin_mm, 20.);
    let b = &paper.blocks[0];
    assert_eq!(b.text, "~20% pay $5 to $10 for $2x + 1$ or $5$.");
    assert_eq!(b.math.len(), 2);
    assert_eq!(
        parse_spanned("@ada can you check this?")
            .unwrap()
            .paper
            .blocks[0]
            .text,
        "@ada can you check this?"
    );
}

#[test]
fn mixed_lists_and_continuations_keep_their_order_and_ranges() {
    let src = "- Café\r\n  3. Read\r\n     **this**\r\n  4. Go\r\n- Done";
    let paper = parse_spanned(src).unwrap().paper;
    assert_eq!(paper.blocks.len(), 4);
    let child = &paper.blocks[1];
    assert_eq!(child.item.as_ref().unwrap().depth, 1);
    assert_eq!(child.prefix, "3. ");
    assert_eq!(&src[child.inlines[1].span.clone()], "**this**");
    assert_eq!(paper.blocks[2].prefix, "4. ");
    assert_eq!(paper.blocks[3].item.as_ref().unwrap().index, 2);
}

#[test]
fn outline_and_links_work_before_implicit_headings() {
    let src = "@outline(sections)\nSee Section [#first-steps] and [details](#more).\n# First steps\n## Details {#more}\n@section(level: 3) { Last }";
    let paper = parse_spanned(src).unwrap().paper;
    assert_eq!(paper.blocks.len(), 7);
    for i in 0..3 {
        let b = &paper.blocks[i];
        assert!(
            matches!(&b.inlines[0].kind, InlineKind::Reference{target_node,..} if *target_node==paper.blocks[i+4].node)
        );
    }
    assert!(paper.blocks[4].authored_label.is_none());
    assert_eq!(paper.blocks[3].text, "See Section 1 and details.");
}

#[test]
fn helpful_diagnostics_for_foreign_constructs() {
    for (src, hint) in [
        ("## Details", "# Heading"),
        ("# Start\n### Details", "## Subheading"),
        ("#### Details", "### "),
        ("@title(\"Report\")", "@title {"),
        ("$$x^2$$", "@equation"),
    ] {
        assert!(
            parse_spanned(src).unwrap_err().message.contains(hint),
            "{src}"
        );
    }
}

#[test]
fn duplicate_headings_require_an_explicit_target() {
    let source = "@outline(sections)\n# Test\n# Test\nSee [#test].";
    let e = parse_spanned(source).unwrap_err();
    assert_eq!(&source[e.span], "[#test]");
    assert!(e.message.contains("ambiguous"));
    let paper = parse_spanned(&source.replace("# Test\nSee", "# Test {#test}\nSee"))
        .unwrap()
        .paper;
    assert!(
        matches!(&paper.blocks[4].inlines[1].kind,InlineKind::Reference{target_node,..} if *target_node==paper.blocks[3].node)
    );
}

#[test]
fn tables_do_not_allow_value_injection_and_literal_cells_are_available() {
    assert!(parse_spanned("@let x = \"a|b\"\n| Key | Value |\n| A | ${x} |").is_err());
    let src = "@table(rich: false) {\n| Thing | Cost |\n| --- | ---: |\n| **Tea** | $x$ |\n}";
    let p = parse_spanned(src).unwrap();
    assert_eq!(
        p.paper.blocks[0].table.as_ref().unwrap().rows[1],
        ["**Tea**", "$x$"]
    );
}

#[test]
fn nested_math_links_and_citations_keep_source_identity() {
    let src = "@sources(\"works.bib\")\n# Résultats {#r}\n**See [#r], [@work] and $a*b$ with *café*.**\n@bibliography";
    let p = parse_spanned(src).unwrap();
    let b = &p.paper.blocks[1];
    assert_eq!(&src[b.cites[0].targets[0].span.clone()], "work");
    assert!(b.inlines.iter().all(|i| i.format.bold));
    assert_eq!(b.inlines[3].id, b.cites[0].occurrence);
    assert_eq!(&src[b.inlines[5].span.clone()], "$a*b$");
    assert_eq!(&src[b.inlines[7].span.clone()], "*café*");
    assert!(parse_spanned("**broken *pair**").is_err());
}

#[test]
fn outlines_use_visible_link_text_and_keep_prices() {
    let src =
        "@outline(sections)\n# [A guide](https://example.org/secret) for $5\nSee [#a-guide-for-5].";
    let p = parse_spanned(src).unwrap();
    assert!(p.paper.blocks[0].text.ends_with("A guide for $5"));
    assert!(!p.paper.blocks[0].text.contains("secret"));
    assert!(p.paper.blocks[0].math.is_empty());
}

#[test]
fn prices_and_grouped_math_work_in_compact_tables() {
    let source = "|Cost|Area|\n|$5|$x$|\n|$10|${x}_{1}$|";
    let p = parse_spanned(source).unwrap();
    let table = p.paper.blocks[0].table.as_ref().unwrap();
    for row in [1, 2] {
        assert!(matches!(
            table.cells[row][1].runs.as_slice(),
            [notum_parser::CellRun::Math(_)]
        ));
    }
}

#[test]
fn markdown_image_shortcuts_preserve_source_and_do_not_evaluate_alt_text() {
    let src =
        "Café\r\n\r\n  ![Chart](./assets/a(1).png \"Sales\")\r\n\r\nSee ![icon](icon.svg) below.";
    let doc = parse_spanned(src).unwrap();
    let b = &doc.paper.blocks;
    assert_eq!(b.len(), 3);
    assert_eq!(
        &src[b[1].span.clone()],
        "![Chart](./assets/a(1).png \"Sales\")"
    );
    assert_eq!(b[1].image.as_ref().unwrap().0, "assets/a(1).png");
    assert_eq!(b[1].alt.as_deref(), Some("Chart"));
    assert!(b[1].text.ends_with("Sales"));
    assert_eq!(b[2].text, "See icon below.");

    let src = r#"![Photo of @include("secret.notum") and ${missing}](photo.png)

![Remote](https://example.com/map.png)

![Outside](../outside.png)

~~~md
![Ignored](other.svg)
~~~"#;
    let doc = parse_spanned(src).unwrap();
    assert_eq!(
        doc.paper
            .blocks
            .iter()
            .filter(|b| b.image.is_some())
            .count(),
        1
    );
    assert!(doc.paper.blocks[0].text.contains("@include"));
    assert_eq!(doc.paper.blocks[1].text, "Remote");
    assert_eq!(doc.paper.blocks[2].text, "Outside");
    assert_eq!(doc.paper.blocks[3].kind, "code");
}

#[test]
fn numeric_math_adjacent_to_measurements_does_not_swallow_prices() {
    for src in [
        r"Frequency $2\pi \times $7.4 GHz",
        r"Value $12\alpha$3 and $5 to $10",
    ] {
        let paper = parse_spanned(src).unwrap().paper;
        assert_eq!(paper.blocks[0].math.len(), 1);
    }
    for src in [r"$5 to $10", r"$5 or $8.20", r"$4\$8", r"$1 \$2 and $3"] {
        assert!(parse_spanned(src).unwrap().paper.blocks[0].math.is_empty());
    }
}
