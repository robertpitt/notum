//! Common GPUI page painter. The host schedules work and chooses its texture budget.
use gpui::{DevicePixels, RenderImage, SvgRenderer, SvgSize, size};
use notum_svg::PreviewFrame;
use std::sync::Arc;

type Rendered = (Arc<RenderImage>, Option<PreviewFrame>);

/// Convert an opaque RGBA bitmap to a GPUI texture.
pub fn rgba_image(width: u32, height: u32, mut rgba: Vec<u8>) -> anyhow::Result<Arc<RenderImage>> {
    // The PNG export and Core Graphics draw RGBA on white. GPUI uses BGRA.
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    bgra_image(width, height, rgba)
}

/// Wrap BGRA bytes from a renderer or a browser worker.
pub fn bgra_image(width: u32, height: u32, bgra: Vec<u8>) -> anyhow::Result<Arc<RenderImage>> {
    let pixels = image::RgbaImage::from_raw(width, height, bgra)
        .ok_or_else(|| anyhow::anyhow!("Invalid page bitmap"))?;
    Ok(Arc::new(RenderImage::new([image::Frame::new(pixels)])))
}

// Notum emits dimensions in points. Keep the native PNG grid for zooming,
// except for sheets larger than our texture budget.
fn png_fits(svg: &str) -> bool {
    svg.split_once("viewBox=\"0 0 ")
        .and_then(|(_, rest)| rest.split_once('"'))
        .and_then(|(dims, _)| dims.split_once(' '))
        .is_some_and(|(w, h)| {
            [w, h]
                .iter()
                .all(|n| n.parse::<f32>().is_ok_and(|v| v > 0. && v <= 3072.))
        })
}

/// Paint a sheet on a worker thread. Supply a previous frame and matching
/// pixels to reuse unchanged rows. PNG mode uses the export pixel grid.
pub fn paint_sheet(
    svg: &Arc<String>,
    width: u32,
    height: u32,
    png: bool,
    previous: Option<(&PreviewFrame, &[u8])>,
    renderer: &SvgRenderer,
) -> anyhow::Result<Rendered> {
    if png && png_fits(svg) {
        let pixels = notum_svg::render(svg.as_bytes()).map_err(|e| anyhow::anyhow!("{e}"))?;
        return Ok((
            rgba_image(pixels.width(), pixels.height(), pixels.take())?,
            None,
        ));
    }
    if let Some((frame, bytes)) = PreviewFrame::render_bgra(svg, width, height, previous) {
        return Ok((bgra_image(width, height, bytes)?, Some(frame)));
    }
    let parsed = renderer.parse_svg(svg.as_bytes())?;
    let size = size(DevicePixels(width as i32), DevicePixels(height as i32));
    Ok((
        renderer.render_parsed(&parsed, SvgSize::ExactSize(size))?,
        None,
    ))
}

#[cfg(test)]
mod tests {
    #[test]
    fn intrinsic_png_pixels_obey_the_texture_budget_and_gpui_channel_order() {
        assert!(super::png_fits(
            r#"<svg width="595pt" height="842pt" viewBox="0 0 595 842">"#
        ));
        assert!(!super::png_fits(r#"<svg viewBox="0 0 3100 840">"#));
        let image = super::rgba_image(1, 1, vec![31, 125, 204, 255]).unwrap();
        assert_eq!(image.as_bytes(0).unwrap(), &[204, 125, 31, 255]);
    }
}
