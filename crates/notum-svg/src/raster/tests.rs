use super::{Command, Shape, band_edges, prepare, render};
use crate::{Document, Result, render_page, render_svg};
use resvg::{
    tiny_skia::{PathBuilder, Rect, Transform},
    usvg::Color,
};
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
    for i in 0..840 {
        let x = i % 35 * 5;
        let y = i / 35 * 5;
        uses.push_str(&format!(r##"<use href="#f0-1" x="{x}" y="{y}"/>"##));
    }
    let svg = page(&format!(
        r##"<g transform="translate(-7.317 -2.83)" fill="#272f44">{uses}</g>
        <g opacity="0.57"><rect width="120" height="81" fill="#ff0000"/></g>
        <g><path d="M5 60L142 60" stroke="#241470" stroke-width="23"/></g>
        <g transform="translate(61.83 99.37)"><a href="#dest" fill="#00ff00"><g transform="scale(0.8 -1.1)">{GLYPH}</g></a></g>"##
    ));
    compare(svg.as_bytes())
}

#[test]
fn test_caption_after_artwork_keeps_order_and_inherits_fill() -> Result<()> {
    let svg = page(&format!(
        r##"<g id="figure" data-kind="figure" transform="translate(12.123 32.1)">
            <g opacity=".6"><rect width="90" height="70" fill="#447788"/>{GLYPH}</g>
            <g fill="#207060"><a href="#figure"><g transform="rotate(7) scale(.75 -.38)">{GLYPH}</g></a></g>
            <g transform="translate(15.65 8.49)">{GLYPH}</g>
        </g><g opacity=".4"><rect width="90" height="70"/><g>{GLYPH}</g></g>"##
    ));
    let xml = prepare::document(svg.as_bytes()).unwrap();
    let prepared = prepare::Page::parse(&xml, 1).unwrap();
    let commands = prepared.commands().unwrap();
    // The first two labels are native. The last group composites as a unit.
    assert_eq!(commands.len(), 4);
    assert!(matches!(commands[0].shape, Shape::Artwork(_)));
    assert!(matches!(commands[1].shape, Shape::Glyph(_, c) if c == Color::new_rgb(32,112,96)));
    assert!(matches!(commands[2].shape, Shape::Glyph(_, c) if c == Color::black()));
    assert!(matches!(commands[3].shape, Shape::Artwork(_)));
    compare(svg.as_bytes())
}

#[test]
fn test_band_cost_counts_every_intersecting_glyph() {
    let path = PathBuilder::from_rect(Rect::from_xywh(0., 0., 2., 4.).unwrap());
    let glyph = |rows| Command {
        shape: Shape::Glyph(&path, Color::black()),
        transform: Transform::identity(),
        rows,
    };
    let ops = [
        glyph(0..2),
        glyph(0..3),
        glyph(1..4),
        glyph(2..4),
        glyph(3..8),
        glyph(4..5),
        glyph(5..9),
        glyph(6..12),
        glyph(100..120),
    ];
    let cost = |a, b| {
        ops.iter()
            .filter(|op| op.rows.start < b && op.rows.end > a)
            .count()
    };
    // Check the busiest worker against every possible pair of cuts.
    let mut best = ops.len();
    for a in 1..9 {
        for b in a + 1..10 {
            best = best.min(cost(0, a).max(cost(a, b)).max(cost(b, 10)));
        }
    }
    let edges = band_edges(&ops, 10, 3);
    assert_eq!(edges.first(), Some(&0));
    assert_eq!(edges.last(), Some(&10));
    assert!(edges.len() <= 4 && edges.windows(2).all(|w| w[0] < w[1]));
    assert_eq!(edges.windows(2).map(|w| cost(w[0], w[1])).max(), Some(best));
    assert_eq!(band_edges(&[glyph(0..10)], 10, 8), [0, 10]);
    assert_eq!(band_edges(&[], 16_384, 2), [0, 8192, 16_384]);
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
        plain.replace("<g>", r#"<g fill="rgba(0,0,0,0.5)">"#),
        plain.replace("<g>", r#"<g transform="scale(0)">"#),
        plain.replace("<defs>", r#"<defs transform="scale(2)">"#),
        plain.replace("Q40 55", "Qbroken 55"),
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
