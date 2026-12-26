use notum_svg::{Document, Result, font_dir, language::parse_spanned, render};
use std::path::Path;

#[test]
fn fold_is_self_contained_and_both_pdf_paths_agree() -> Result<()> {
    let source = include_str!("../../../examples/fold.notum");
    let parsed = parse_spanned(source)?;
    assert!(parsed.paper.blocks.iter().all(|b| b.image.is_none()));
    let root = Path::new(".");
    let html = notum_html::export(&parsed, root)?;
    assert_eq!(html.matches("<summary>Drawing instructions").count(), 8);
    assert!(html.contains("<math") && !html.contains("<img "));
    assert!(!html.contains("color:#fff1d5"));
    let (doc, report) = Document::for_output(parsed, root, true)?;
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    assert_eq!(report.pages.len(), 8);
    for (index, page) in report.pages.iter().enumerate() {
        let width = if matches!(index + 1, 5 | 7) {
            432.
        } else {
            216.
        };
        assert!((page.width - width).abs() < 0.001);
        assert!((page.height - 288.).abs() < 0.001);
        assert_eq!(page.lines[0].role, "figure");
        assert_eq!(page.lines[0].bounds.width, page.width);
        assert!(!doc.pages[index].contains("<image "));
    }
    let typed = notum_pdf::export_placed(&report.pages, &font_dir())?;
    let cached = notum_pdf::export(&doc.pages, &font_dir())?;
    assert!(typed == cached, "foldout PDF adapters diverged");
    assert!(!typed.windows(6).any(|w| w == b"/Image"));
    Ok(())
}

#[test]
fn a_spread_uses_the_new_sheet_and_a_plain_break_restores_its_width() -> Result<()> {
    let source = r#"@page(A3)
Opening.
@pagebreak(A5)
@draw(bleed: spread, alt: "Two A5 sheets") {
    @canvas(width: 296, height: 210)
    @rect((0,0), (296,210), fill: blue, color: none)
}
@pagebreak
Closing."#;
    let base = Path::new(".");
    let parsed = parse_spanned(source)?;
    let html = notum_html::export(&parsed, base)?;
    let (doc, report) = Document::for_output(parsed, base, true)?;
    assert_eq!(report.pages.len(), 3);
    let spread = &report.pages[1];
    let last = &report.pages[2];
    assert!((last.width - 148. * 72. / 25.4).abs() < 0.001);
    assert!((last.height - 210. * 72. / 25.4).abs() < 0.001);
    assert_eq!(spread.width, 2. * last.width);
    assert_eq!(spread.height, last.height);
    assert!(html.contains(&format!(
        r#"viewBox="0 0 {} {}""#,
        spread.width, spread.height
    )));
    assert!(
        notum_pdf::export_placed(&report.pages, &font_dir())?
            == notum_pdf::export(&doc.pages, &font_dir())?
    );
    Ok(())
}

#[test]
fn facing_pages_reassemble_the_wide_drawing() -> Result<()> {
    // A different aspect ratio exercises the centred crop as well as the shift.
    let art = r#"@draw(bleed: MODE, alt: "Bands") {
        @canvas(width: 216,height: 144)
        @rect((0,0),(216,144),color: none,fill: blue)
        @rect((42,0),(130,144),color: none,fill: red)
        @rect((130,0),(176,144),color: none,fill: gold)
    }"#;
    let mut src = "@page(custom,width: 25.4mm,height: 50.8mm,margin: 4mm)\n".to_owned();
    for mode in ["left", "right", "spread"] {
        src += &art.replace("MODE", mode);
        src += "\n@pagebreak\n";
    }
    src += "Ordinary page.";
    let doc = Document::from_source(&src, Path::new("."))?;
    let pages = doc
        .pages
        .iter()
        .map(|svg| render(svg.as_bytes()))
        .collect::<Result<Vec<_>>>()?;
    assert_eq!(pages.len(), 4);
    assert_eq!(pages[3].width(), pages[0].width());
    for (i, half) in pages[..2].iter().enumerate() {
        let w = half.width() as usize;
        assert_eq!(pages[2].width() as usize, w * 2);
        for (row, full) in half.pixels().chunks(w).zip(pages[2].pixels().chunks(w * 2)) {
            assert_eq!(row, &full[i * w..(i + 1) * w]);
        }
    }
    Ok(())
}

#[test]
fn reject_ambiguous_page_art() {
    let art = r#"@draw(bleed: page, alt: "Disc") { @circle((10,10), 5) }"#;
    for (src, expected) in [
        (format!("Intro.\n{art}"), "@pagebreak"),
        (art.replace("page,", "page, width: 50%,"), "sizing"),
        (art.replace("page,", "page, caption: \"A\","), "caption"),
        (art.replace(", alt: \"Disc\"", ""), "alt"),
        (
            format!("@page(A3)\n{}", art.replace("page", "spread")),
            "500mm",
        ),
    ] {
        let err = parse_spanned(&src).unwrap_err();
        assert!(err.message.contains(expected), "{err}");
    }
}
