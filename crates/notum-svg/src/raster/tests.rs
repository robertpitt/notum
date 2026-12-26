use super::render;
use crate::{Document, Result, render_page, render_svg};
use std::path::Path;

const GLYPH: &str = r##"<use href="#f0-1" x="0" y="0"/>"##;

fn page(contents: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" lang="en" width="160pt" height="120pt" viewBox="0 0 160 120"><metadata>{{}}</metadata><defs><path id="f0-1" d="M-2 0Q40 55 60 0C60 80 0 80 -2 0Z"/></defs><rect width="100%" height="100%" fill="white"/>{contents}</svg>"#
    )
}

fn compare(svg: &[u8]) -> Result<()> {
    let expected = render_svg(svg)?;
    for workers in [1, 4, super::MAX_LANES] {
        let image = render(svg, workers).ok_or("unexpected fallback for native page")?;
        assert_eq!(image.width(), expected.width());
        assert_eq!(image.height(), expected.height());
        assert!(
            image.data() == expected.data(),
            "{workers} lanes changed pixels"
        );
    }
    Ok(())
}

#[test]
fn test_page_matches_unmodified_resvg() -> Result<()> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/kitchen-sync.notum");
    let doc = Document::compile(&path)?;
    // Multiple scripts, a footnote rule, mathematics, charts and an image.
    for page in [1, 3, 7, 13, 21] {
        compare(doc.pages[page - 1].as_bytes())?;
    }
    assert!(doc.preview(1)? == doc.preview_serial(1)?);
    assert!(doc.preview_serial(0).is_err());
    assert!(doc.preview_serial(doc.pages.len() + 1).is_err());
    Ok(())
}

#[test]
fn test_overlapping_paint_crosses_worker_boundaries() -> Result<()> {
    let mut uses = String::new();
    for i in 0..420 {
        let x = i % 35 * 5;
        let y = i / 35 * 10;
        uses.push_str(&format!(r##"<use href="#f0-1" x="{x}" y="{y}"/>"##));
    }
    let svg = page(&format!(
        r##"<g transform="translate(-7.317 -2.83)" fill="#272f44">{uses}</g>
        <g opacity="0.57"><rect width="120" height="81" fill="#ff0000"/></g>
        <g transform="translate(61.83 99.37)"><a href="#dest" fill="#00ff00"><g transform="scale(0.8 -1.1)">{GLYPH}</g></a></g>"##
    ));
    compare(svg.as_bytes())
}

#[test]
fn test_unsupported_pages_keep_svg_semantics() -> Result<()> {
    let plain = page(&format!("<g>{GLYPH}</g>"));
    for svg in [
        plain.replace("x=\"0\"", "x=\"1em\""),
        plain.replace("<g>", r#"<g style="opacity:0.3">"#),
        plain.replace("<g>", r#"<g id="__notum_raster_art">"#),
        plain.replace("<g>", r#"<g id="f0-1">"#),
        plain.replace("#f0-1", "#missing"),
        plain.replace("lang=\"en\"", r#"lang="en" stroke="green""#),
        plain.replace("<g>", r#"<g transform-origin="center">"#),
        plain.replace("<g>", r#"<g fill="none">"#),
        plain.replace("<g>", r#"<g><style>use {fill: red}</style>"#),
        plain.replace(
            "<g>",
            r#"<g><use href="https://example.invalid/test.svg"/>"#,
        ),
    ] {
        assert!(
            render(svg.as_bytes(), 4).is_none(),
            "unexpected native page {svg}"
        );
        assert!(render_page(svg.as_bytes(), 4)? == render_svg(svg.as_bytes())?);
    }
    assert!(render_page(b"<svg", 4).is_err());
    Ok(())
}
