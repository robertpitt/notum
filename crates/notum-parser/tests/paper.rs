use notum_parser::{Paper, parse};

fn page(declarations: &str) -> Paper {
    parse(&format!("{declarations}\nHi.")).unwrap_or_else(|e| panic!("{declarations}: {e}"))
}

#[test]
fn standalone_page_declarations_trigger_expansion() {
    for kind in ["master", "template"] {
        let input = format!("@{kind}(pocket) {{ paper: A6 }}\n@page({kind}: pocket)");
        let p = page(&input);
        assert_eq!((p.width_mm, p.height_mm), (105., 148.));
    }
}

#[test]
fn named_sizes_and_custom_dimensions_resolve_before_applying_margins() {
    for (args, width, height) in [
        ("A5", 148., 210.),
        ("orientation: landscape", 297., 210.),
        ("Letter, orientation: landscape", 279.4, 215.9),
        (r#"paper: "Legal", orientation: "portrait""#, 215.9, 355.6),
        ("Ledger", 431.8, 279.4),
        ("Ledger, orientation: landscape", 431.8, 279.4),
        ("Ledger, orientation: portrait", 279.4, 431.8),
        ("custom, width: 100mm, height: 80mm", 100., 80.),
        (
            "custom, width: 100mm, height: 80mm, orientation: portrait",
            80.,
            100.,
        ),
        (
            "custom, width: 80mm, height: 80mm, orientation: landscape",
            80.,
            80.,
        ),
    ] {
        let p = page(&format!("@page({args}, margin_x: 12mm, margin_y: 6mm)"));
        assert_eq!((p.width_mm, p.height_mm), (width, height), "{args}");
        assert_eq!((p.margin_mm, p.margin_y_mm), (12., Some(6.)));
    }
    // The wider horizontal margin fits only after rotation.
    page("@page(A5, orientation: landscape, margin_x: 80mm)");
}

#[test]
fn page_background_cascades_from_theme_to_style_to_local_colour() {
    let theme = r##"@theme(default) { page { background: "#FAF8F3" } }"##;
    let style = "@style(proof, for: page) { background: blue }";
    assert!(page("").background.is_none());
    for (local, expected) in [
        ("", "#faf8f3"),
        ("@page(A4)", "#faf8f3"),
        ("@page(style: proof)", "#2c5fa3"),
        ("@page(style: proof, background: white)", "#ffffff"),
    ] {
        let paper = page(&format!("{theme}\n{style}\n{local}"));
        assert_eq!(paper.background.unwrap().to_string(), expected);
    }
    for source in [
        r##"@page(background: "#fff")"##,
        "@theme(default) { page { background: unknown } }",
    ] {
        assert!(parse(&format!("{source}\nText.")).is_err());
    }
}

#[test]
fn paper_and_typography_can_be_selected_independently() {
    let p = page("@theme(article-v1)\n@page(B5)");
    assert_eq!(p.template, "article");
    assert_eq!((p.width_mm, p.height_mm, p.margin_mm), (176., 250., 20.));
    let p = page("@theme(default) { page { orientation: landscape } }");
    assert_eq!((p.width_mm, p.height_mm), (297., 210.));
    let style = "@style(booklet, for: page) { paper: JIS-B5, orientation: landscape }";
    let p = page(&format!("{style}\n@page(style: booklet)"));
    assert_eq!((p.width_mm, p.height_mm), (257., 182.));
    let p = page(&format!(
        "{style}\n@page(A6, style: booklet, orientation: portrait)"
    ));
    assert_eq!((p.width_mm, p.height_mm), (105., 148.));
}

#[test]
fn theme_paper_applies_to_implicit_pages_and_yields_to_styles_and_local_settings() {
    let theme = r#"@theme(default) { page { paper: "Letter", orientation: landscape } }"#;
    let style = "@style(booklet, for: page) { paper: A5 }";
    for (local, width, height) in [
        ("", 279.4, 215.9),
        ("@page(margin: 12mm)", 279.4, 215.9),
        ("@page(style: booklet)", 210., 148.),
        (
            "@page(A6, style: booklet, orientation: portrait)",
            105.,
            148.,
        ),
    ] {
        let p = page(&format!("{theme}\n{style}\n{local}"));
        assert_eq!((p.width_mm, p.height_mm), (width, height), "{local}");
    }
    let theme = "@theme(article-v1) { page { paper: custom, width: 90mm, height: 50mm } }";
    for (local, width, height) in [
        ("", 90., 50.),
        ("@page(custom, width: 110mm)", 110., 50.),
        (
            "@master(card) { paper: custom, width: 70mm }\n@page(master: card)",
            70.,
            50.,
        ),
        ("@page(style: booklet)", 148., 210.),
        ("@page(paper: Letter)", 215.9, 279.4),
    ] {
        let p = page(&format!("{theme}\n{style}\n{local}"));
        assert_eq!((p.width_mm, p.height_mm), (width, height), "{local}");
    }
    assert!(parse("@theme(default) { page { paper: A11 } }\n@page(A4)\nHi.").is_err());
}

#[test]
fn defaults_fit_the_smallest_sheets_and_preserve_existing_custom_pages() {
    let p = page("@page(A10)");
    assert_eq!((p.width_mm, p.height_mm), (26., 37.));
    assert_eq!(p.margin_mm, 26. / 6.);
    assert_eq!(page("@page(A10, margin: 2mm)").margin_mm, 2.);
    assert_eq!(
        page("@page(custom, width: 74mm, height: 105mm)").margin_mm,
        20.
    );
    assert_eq!(
        page("@page(custom, width: 210mm, height: 297mm)").margin_mm,
        page("Text.").margin_mm
    );
}

#[test]
fn page_breaks_change_the_sheet_without_mutating_the_opening_geometry() {
    let p = page(
        r#"@page(A4, margin_x: 14mm)
One.
@pagebreak("A3")
Two.
@pagebreak(orientation: landscape)
Three.
@pagebreak(paper: A4)
Four.
@pagebreak
Five."#,
    );
    let opening = p.opening_geometry();
    assert_eq!((opening.width_mm, opening.height_mm), (210., 297.));
    let changes: Vec<_> = p
        .blocks
        .iter()
        .filter_map(|b| b.page_change.as_deref())
        .map(|c| c.geometry)
        .collect();
    let large = changes[0].unwrap();
    assert_eq!((large.width_mm, large.height_mm), (297., 420.));
    assert_eq!((large.margin_x_mm, large.margin_y_mm), (14., 20.));
    let wide = changes[1].unwrap();
    assert_eq!((wide.width_mm, wide.height_mm), (420., 297.));
    assert_eq!(changes[2], Some(opening));
    assert_eq!(changes[3], None);
}

#[test]
fn masters_and_styles_can_change_paper_at_a_break() {
    let p = page(
        r#"@master(poster) { paper: A3, margin: 12mm }
@style(card, for: page) { paper: custom, width: 150mm, height: 75mm }
@style(letter, extends: card) { paper: Letter }
One.
@pagebreak(master: poster)
Two.
@pagebreak(style: card)
Three.
@pagebreak(A5, style: card)
Four.
@pagebreak(style: letter)
Five."#,
    );
    let changes: Vec<_> = p
        .blocks
        .iter()
        .filter_map(|b| b.page_change.as_ref()?.geometry)
        .collect();
    assert_eq!(
        changes.iter().map(|s| s.width_mm).collect::<Vec<_>>(),
        [297., 150., 148., 215.9]
    );
    assert!(changes.iter().all(|s| s.margin_y_mm == 12.));
}

#[test]
fn page_break_validation_uses_the_active_sheet() {
    for body in [
        "@pagebreak(A4, paper: A3)\nX",
        "@pagebreak(A5, margin_x: 80mm)\nX",
        "@pagebreak(A5, margin_y: 105mm)\nX",
        "@pagebreak(custom, width: 50mm)\nX",
        "@pagebreak(A10, columns: 6)\nX",
        "@pagebreak(A10)\n@columns(6) { X }",
        "@pagebreak(A3)\n@draw(bleed: spread, alt: \"Band\") { @line((0,0),(12,12)) }",
    ] {
        assert!(parse(&format!("Start.\n{body}")).is_err(), "{body}");
    }
    page("Start.\n@pagebreak(A3)\n@columns(3, gap: 80mm) { X }");
}

#[test]
fn invalid_paper_settings_are_rejected() {
    for args in [
        "A11",
        "A5, width: 100mm",
        "Letter, height: 100mm",
        "B5, orientation: sideways",
        "custom, height: 100mm",
        "custom, width: 25mm, height: 501mm, orientation: landscape",
        "A5, margin_x: 80mm",
        "C10, margin: 14mm",
        r#"A10, tab: "A""#,
    ] {
        assert!(parse(&format!("@page({args})\nHi.")).is_err(), "{args}");
    }
}
