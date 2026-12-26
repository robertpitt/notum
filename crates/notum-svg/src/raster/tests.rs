use super::{Command, Shape, band_edges, glyph, prepare, render, vector};
use crate::{Document, Result, render_page, render_svg};
use resvg::{
    tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Rect, Transform},
    usvg::Color,
};
use std::path::Path;

const GLYPH: &str = r##"<use href="#f0-1" x="0" y="0"/>"##;

fn page(contents: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" lang="en" width="160pt" height="120pt" viewBox="0 0 160 120"><metadata>{{}}</metadata><defs><path id="f0-1" d="M-2 0Q40 55 60 0C60 80 0 80 -2 0Z"/></defs><rect width="100%" height="100%" fill="white"/>{contents}</svg>"#
    )
}

// The dev dependency keeps the full renderer available as an independent
// reference even when exercising the CLI without the raster-images feature.
fn reference(svg: &[u8]) -> Result<Pixmap> {
    let tree = resvg::usvg::Tree::from_data(svg, &Default::default())?;
    let size = tree.size().to_int_size();
    let mut out = Pixmap::new(size.width(), size.height()).unwrap();
    out.fill(resvg::tiny_skia::Color::WHITE);
    resvg::render(&tree, Transform::identity(), &mut out.as_mut());
    Ok(out)
}

#[test]
fn embedded_png_survives_cached_replay_and_page_fallback() -> Result<()> {
    let mut pix = Pixmap::new(7, 4).unwrap();
    for (i, pixel) in pix.pixels_mut().iter_mut().enumerate() {
        *pixel = resvg::tiny_skia::ColorU8::from_rgba(9, 97, 163, (i * 37) as u8).premultiply();
    }
    let data = notum_base64::encode(&pix.encode_png()?);
    let svg = page(&format!(
        r##"<g transform="translate(8.11 4.25)">{GLYPH}</g>
        <g transform="translate(9.25 11.39)"><image y="5" width="80.28" height="45.874" href="data:image/png;base64,{data}"/><g transform="translate(12.75 6.9)" fill="#2e7120">{GLYPH}</g></g>"##
    ));
    compare(svg.as_bytes())?;
    let fallback = svg.replace("<metadata>{}</metadata>", "");
    assert!(render(fallback.as_bytes(), 1).is_none());
    assert!(render_page(fallback.as_bytes(), 1)? == reference(svg.as_bytes())?);
    Ok(())
}

fn compare(svg: &[u8]) -> Result<()> {
    let expected = reference(svg)?;
    assert!(
        render_svg(svg)? == expected,
        "whole-page replay changed pixels"
    );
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

#[cfg(feature = "raster-images")]
#[test]
fn editor_preview_matches_whole_page_at_exact_device_sizes() -> Result<()> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/kitchen-sync.notum");
    let doc = Document::compile(&path)?;
    for page in [1, 7, 13, 21] {
        let svg = std::sync::Arc::new(doc.pages[page - 1].clone());
        let tree = resvg::usvg::Tree::from_data(svg.as_bytes(), &Default::default())?;
        // GPUI rounds both dimensions independently and starts on transparent pixels.
        for (width, height) in [(256, 362), (1536, 2172), (2048, 2896)] {
            let mut expected = Pixmap::new(width, height).unwrap();
            let scale = Transform::from_scale(
                width as f32 / tree.size().width(),
                height as f32 / tree.size().height(),
            );
            resvg::render(&tree, scale, &mut expected.as_mut());
            let (_, actual) = super::PreviewFrame::render_bgra(&svg, width, height, None)
                .ok_or("unexpected fallback")?;
            for pixel in expected.data_mut().as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
            assert!(actual == expected.data(), "page {page} at {width}×{height}");
        }
    }
    let svg = std::sync::Arc::new(doc.pages[0].clone());
    assert!(super::PreviewFrame::render_bgra(&svg, 0, 1, None).is_none());
    assert!(super::PreviewFrame::render_bgra(&svg, 1, 4097, None).is_none());
    let other = std::sync::Arc::new("<svg/>".to_owned());
    assert!(super::PreviewFrame::render_bgra(&other, 256, 362, None).is_none());
    Ok(())
}

#[test]
fn test_small_outlines_match_tiny_skia_at_fractional_positions() {
    let mut path = PathBuilder::new();
    path.move_to(1., 0.);
    path.cubic_to(7., 0., 11., 4., 11., 13.);
    path.line_to(1., 13.);
    path.close();
    path.move_to(3., 5.);
    path.line_to(3., 10.);
    path.line_to(7., 10.);
    path.cubic_to(7., 8., 6., 6., 4., 5.);
    path.close();
    let path = path.finish().unwrap();
    let mut fast = Pixmap::new(40, 40).unwrap();
    let mut reference = fast.clone();
    // Paint repeatedly over transparent and partially covered pixels.
    for i in 0..64 {
        let f = i as f32 / 64.;
        let ts = Transform::from_row(1.13, 0., 0., -0.92, 3. + f, 25. - f);
        let c = Color::new_rgb(17 + i, 239 - i, 178);
        glyph::draw(&mut fast.as_mut(), &path, ts, c).expect("expected small outline");
        let mut paint = Paint::default();
        paint.set_color_rgba8(c.red, c.green, c.blue, 255);
        reference.fill_path(&path, &paint, FillRule::Winding, ts, None);
        assert!(fast == reference, "coverage changed at offset {f}");
    }
}

#[test]
fn test_nearly_flat_cubic_preserves_the_subpixel_crossing() {
    // The Y derivative has no interior root, but the quantised controls
    // (6, 43, 5, 43) produce one backwards step in the 16.16 accumulator.
    let mut path = PathBuilder::new();
    path.move_to(0., 6. / 256.);
    path.cubic_to(0., 43. / 256., 23., 5.875 / 256., 23., 43.875 / 256.);
    path.line_to(0., 43.875 / 256.);
    path.close();
    let path = path.finish().unwrap();
    let ts = Transform::from_translate(2., 2.);
    let mut fast = Pixmap::new(32, 32).unwrap();
    let mut reference = fast.clone();
    glyph::draw(&mut fast.as_mut(), &path, ts, Color::black()).expect("expected small outline");
    reference.fill_path(&path, &Paint::default(), FillRule::Winding, ts, None);
    assert!(fast == reference);
}

#[test]
fn test_glyph_fallback_never_paints_a_prefix() {
    let mut dense = PathBuilder::new();
    for x in 0..7 {
        dense.push_rect(Rect::from_xywh(x as f32 * 2., 1., 1., 3.).unwrap());
    }
    let mut curve = PathBuilder::new();
    curve.move_to(1., 2.);
    curve.line_to(4., 14.);
    curve.cubic_to(5., 20., 9., 10., 12., 15.);
    curve.close();
    let mut canvas = Pixmap::new(40, 40).unwrap();
    canvas.data_mut().fill(128);
    let original = canvas.clone();
    for path in [
        dense.finish().unwrap(),
        curve.finish().unwrap(),
        PathBuilder::from_rect(Rect::from_xywh(0., 0., 25., 15.).unwrap()),
        PathBuilder::from_rect(Rect::from_xywh(-5., 1., 6., 6.).unwrap()),
    ] {
        assert!(
            glyph::draw(
                &mut canvas.as_mut(),
                &path,
                Transform::from_translate(0.75, 0.5),
                Color::black()
            )
            .is_none()
        );
        assert!(canvas == original);
    }
}

#[test]
fn test_viewport_clip_and_layer_rounding() -> Result<()> {
    let svg = page(&format!(
        r##"<g><rect width="145" height="111" fill="#935127"/></g>
        <g transform="translate(22.35 20.27)"><svg width="39.2" height="26.7">
        <rect x="-4" y="-5" width="61" height="45" fill="#81aae8" fill-opacity=".76"/>
        <path d="M10 12L31 7L46 19Z" fill="#518001" stroke="#611097" stroke-width=".7"/>
        <g opacity=".43"><rect x="3.1" y="4.72" width="25" height="10" fill="#11ec52"/>
        <path d="M3 8L33 13" stroke="#ac41f2" stroke-width="2.7"/></g>
        </svg><circle cx="40" cy="25" r="7.35" fill="#374683" fill-opacity=".5"/></g>
        <g opacity=".7"><g>{GLYPH}</g></g>"##
    ));
    let xml = prepare::document(svg.as_bytes()).unwrap();
    let prepared = prepare::Page::parse(&xml, 1).unwrap();
    let mut output = Pixmap::new(213, 160).unwrap();
    let commands = prepared.commands().unwrap();
    assert_eq!(commands.len(), 3);
    for (i, op) in commands.iter().enumerate() {
        let Shape::Artwork(node) = op.shape else {
            panic!("expected artwork")
        };
        let previous = output.clone();
        let result = vector::draw(node, op.transform, &mut output.as_mut());
        if i < 2 {
            assert!(result.is_some() && output != previous);
        } else {
            assert!(result.is_none() && output == previous);
        }
    }
    compare(svg.as_bytes())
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
        assert!(render_page(svg.as_bytes(), 4)? == reference(svg.as_bytes())?);
    }
    assert!(render_page(b"<svg", 4).is_err());
    Ok(())
}

#[test]
fn typed_grid_preserves_local_rectangle_rounding() -> Result<()> {
    // A 0.4pt divider's right edge lands on an antialiasing sample at
    // exactly 108.125px. Translating the origin first rounds one ULP lower.
    let source = "@page(A4, margin: 15mm)\n\n@table(rules: grid, widths: [38.37405319213867pt, auto]) {\nA | B\n2 | 3\n}\n";
    let base = Path::new(".");
    let parsed = crate::Project::parse(source, base)?.1;
    let (svg, report) = Document::for_output(parsed, base, true)?;
    let raster = crate::Raster::new(&report)?;
    assert!(
        raster.render(1, 1)? == reference(svg.pages[0].as_bytes())?,
        "grid divider moved"
    );
    Ok(())
}

#[test]
fn typed_pages_match_standalone_svg_without_serialising_pages() -> Result<()> {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let source = include_str!("../../../../examples/kitchen-sync.notum");
    let parsed = crate::Project::parse(source, &base)?.1;
    let prepared = crate::Prepared::new(parsed.paper, &base)?;
    let (empty, report) = prepared.typeset(&crate::font_dir(), crate::Output::Print)?;
    assert!(empty.is_empty());
    let raster = crate::Raster::new(&report)?;
    let svg = Document::from_source(source, &base)?;
    assert_eq!(raster.page_count(), svg.pages.len());
    // Different scripts, math, charts, clipped vectors, embedded PNG and book furniture.
    for n in [1, 3, 7, 13, 19, 21, 24] {
        let expected = reference(svg.pages[n - 1].as_bytes())?;
        for workers in [1, super::MAX_LANES] {
            assert!(
                raster.render(n, workers)? == expected,
                "page {n} with {workers} workers"
            );
        }
    }
    assert!(raster.preview(0).is_err());
    assert!(raster.preview_serial(raster.page_count() + 1).is_err());
    Ok(())
}

#[test]
fn typed_preview_retains_only_the_selected_page() -> Result<()> {
    let base = Path::new(".");
    let source = "@page(font: pagella, math_font: latin-modern)\n\nFirst.\n\n@pagebreak\n\nSecond with $x^2$.\n";
    let layout = |page| {
        let parsed = crate::Project::parse(source, base)?.1;
        crate::Prepared::new(parsed.paper, base)?
            .typeset(&crate::font_dir(), crate::Output::PrintPage(page))
    };
    let (svgs, report) = layout(2)?;
    assert!(svgs.is_empty());
    assert_eq!(report.page_count, 2);
    let raster = crate::Raster::new(&report)?;
    assert_eq!(raster.page_count(), 1);
    let expected = Document::from_source(source, base)?.preview(2)?;
    assert!(raster.preview(1)? == expected);
    assert!(raster.preview_serial(1)? == expected);
    for page in [0, 3] {
        let err = layout(page).err().expect("invalid preview");
        assert_eq!(err.to_string(), "choose a page from 1 to 2");
    }
    Ok(())
}
