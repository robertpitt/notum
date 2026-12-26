//! Paint a validated PNG in premultiplied colour, matching usvg's default
//! image viewport and resvg's edge sampling (see NOTICE.txt).
use notum_page::Bounds;
use resvg::{
    tiny_skia::{
        FilterQuality, NonZeroRect, Paint, Pattern, Pixmap, PixmapMut, Rect, Size, SpreadMode,
        Transform,
    },
    usvg::ImageRendering,
};

pub(super) fn placement((w, h): (u32, u32), b: Bounds) -> Option<Transform> {
    // SVG defaults to xMidYMid meet. Keep both f32 rectangle constructions:
    // computing the scale before positioning can round boundary pixels differently.
    let viewport = NonZeroRect::from_xywh(b.x as f32, b.y as f32, b.width as f32, b.height as f32)?;
    let source = Size::from_wh(w as f32, h as f32)?;
    // Match Size::scale_to while allowing extreme f32 input to fail cleanly.
    let fit = if viewport.height() * source.width() / source.height() >= viewport.width() {
        source.scale_to_width(viewport.width())?
    } else {
        source.scale_to_height(viewport.height())?
    };
    let dest = NonZeroRect::from_xywh(
        viewport.x() + (viewport.width() - fit.width()) * 0.5,
        viewport.y() + (viewport.height() - fit.height()) * 0.5,
        fit.width(),
        fit.height(),
    )?;
    Some(Transform::from_row(
        dest.width() / source.width(),
        0.,
        0.,
        dest.height() / source.height(),
        dest.x(),
        dest.y(),
    ))
}

pub(super) fn draw(
    image: &Pixmap,
    transform: Transform,
    rendering: ImageRendering,
    dst: &mut PixmapMut<'_>,
) {
    let quality = match rendering {
        ImageRendering::HighQuality | ImageRendering::OptimizeQuality => FilterQuality::Bicubic,
        ImageRendering::Smooth => FilterQuality::Bilinear,
        ImageRendering::OptimizeSpeed | ImageRendering::CrispEdges | ImageRendering::Pixelated => {
            FilterQuality::Nearest
        }
    };
    // draw_pixmap disables edge antialiasing. A padded pattern retains it at
    // fractional placements and clamps filter taps to the last source pixel.
    let paint = Paint {
        shader: Pattern::new(
            image.as_ref(),
            SpreadMode::Pad,
            quality,
            1.,
            Transform::identity(),
        ),
        ..Paint::default()
    };
    // Pixmap guarantees positive dimensions.
    let rect = Rect::from_xywh(0., 0., image.width() as f32, image.height() as f32).unwrap();
    dst.fill_rect(rect, &paint, transform, None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use resvg::{
        tiny_skia::Color,
        usvg::{ImageKind, Options, Tree},
    };
    use std::sync::Arc;

    #[test]
    fn invalid_or_underflowing_viewports_fail_cleanly() {
        for width in [
            0.,
            -1.,
            f64::NAN,
            f64::INFINITY,
            f64::from(f32::from_bits(1)),
        ] {
            let bounds = Bounds {
                x: 0.,
                y: 0.,
                width,
                height: 5.,
            };
            assert!(placement((7, 1), bounds).is_none());
        }
    }

    #[test]
    fn transparent_png_matches_svg_sampling_and_letterboxing() {
        let mut source = Pixmap::new(7, 3).unwrap();
        for (i, pixel) in source.pixels_mut().iter_mut().enumerate() {
            *pixel = Color::from_rgba8((13 * i % 251) as u8, 128, 191, (i * 47) as u8)
                .premultiply()
                .to_color_u8();
        }
        let bytes = Arc::new(source.encode_png().unwrap());
        let image = Pixmap::decode_png(&bytes).unwrap();
        let mut options = Options::default();
        options.image_href_resolver.resolve_string =
            Box::new(move |_, _| Some(ImageKind::PNG(bytes.clone())));
        let ts = Transform::from_row(1.33, 0.13, -0.13, 1.33, 3.7, 2.1);
        for (width, height) in [(34.127, 12.0), (25.25, 29.125), (3.0, 2.5)] {
            let b = Bounds {
                x: 4.625,
                y: 3.17,
                width,
                height,
            };
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="64" height="64"><image x="{}" y="{}" width="{width}" height="{height}" xlink:href="sample.png"/></svg>"#,
                b.x, b.y
            );
            let transform = ts.pre_concat(placement((image.width(), image.height()), b).unwrap());
            for mode in [
                ImageRendering::default(),
                ImageRendering::Smooth,
                ImageRendering::Pixelated,
            ] {
                options.image_rendering = mode;
                let tree = Tree::from_str(&svg, &options).unwrap();
                let mut reference = Pixmap::new(64, 64).unwrap();
                reference.fill(Color::WHITE);
                let mut direct = reference.clone();
                resvg::render(&tree, ts, &mut reference.as_mut());
                draw(&image, transform, mode, &mut direct.as_mut());
                assert!(direct == reference, "{b:?} {mode:?}");
            }
        }
    }
}
