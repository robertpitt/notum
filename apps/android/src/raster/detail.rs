//! A bounded, device-resolution crop overlays the base sheet at high zoom.
//! Pan within its overscan without scheduling a new render on every frame.
use super::{Image, PageRect};
use gpui::{Div, ObjectFit, img, prelude::*, px};
use resvg::{tiny_skia, usvg};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Crop {
    pub page_width: u32,
    pub page_height: u32,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

fn axis(offset: f32, pane: u32, page: u32, limit: u32) -> (u32, u32) {
    const STEP: u32 = 128;
    let extent = (pane + STEP * 2).min(limit).min(page);
    // Round down to a grid with at least half a step on either side.
    let start = ((-offset).round() as u32).saturating_sub(STEP / 2) / STEP * STEP;
    (start.min(page - extent), extent)
}

impl Crop {
    pub(super) fn plan(page: PageRect, [w, h]: [f32; 2], scale: f32) -> Option<Self> {
        if !(w > 0. && h > 0. && scale > 0.)
            || page.x >= w
            || page.y >= h
            || page.x + page.width <= 0.
            || page.y + page.height <= 0.
            || (page.width * scale <= 2048. && page.height * scale <= 3072.)
        {
            return None;
        }
        // Two 16 MiB overlays at most, including overscan. Even a larger
        // tablet can cover its entire pane by reducing resolution uniformly.
        let (max_w, max_h) = if w * 1.5 < h {
            (1536, 2688)
        } else if h * 1.5 < w {
            (2688, 1536)
        } else {
            (2048, 2048)
        };
        let scale = scale
            .min((max_w - 256) as f32 / w)
            .min((max_h - 256) as f32 / h);
        let page_width = (page.width * scale).round() as u32;
        let page_height = (page.height * scale).round() as u32;
        if page_width == 0 || page_height == 0 || (page_width <= 2048 && page_height <= 3072) {
            return None;
        }
        let (x, width) = axis(page.x * scale, (w * scale).ceil() as u32, page_width, max_w);
        let (y, height) = axis(
            page.y * scale,
            (h * scale).ceil() as u32,
            page_height,
            max_h,
        );
        Some(Self {
            page_width,
            page_height,
            x,
            y,
            width,
            height,
        })
    }

    pub(super) fn render_svg(self, svg: &str) -> Image {
        // Only the compiler's self-contained page reaches this worker.
        // Never allow an image href to resolve to a path on the device.
        let mut options = usvg::Options::default();
        options.image_href_resolver.resolve_string = Box::new(|_, _| None);
        let tree = usvg::Tree::from_str(svg, &options).map_err(|e| e.to_string())?;
        let mut pixels =
            tiny_skia::Pixmap::new(self.width, self.height).ok_or("Invalid detail size")?;
        pixels.fill(tiny_skia::Color::WHITE);
        let transform = tiny_skia::Transform::from_scale(
            self.page_width as f32 / tree.size().width(),
            self.page_height as f32 / tree.size().height(),
        )
        .post_translate(-(self.x as f32), -(self.y as f32));
        resvg::render(&tree, transform, &mut pixels.as_mut());
        notem_ui::rgba_image(self.width, self.height, pixels.take()).map_err(|e| e.to_string())
    }
}

pub(super) struct Detail {
    pub crop: Crop,
    pub image: Image,
}

impl Detail {
    pub(super) fn overlay(&self, paper: Div, page: PageRect) -> Div {
        let Ok(image) = &self.image else {
            // Keep the base sheet visible on failure, and remember this
            // failed region to avoid retrying it in a tight render loop.
            return paper;
        };
        let crop = self.crop;
        let sx = page.width / crop.page_width as f32;
        let sy = page.height / crop.page_height as f32;
        paper.child(
            img(image.clone())
                .absolute()
                .left(px(crop.x as f32 * sx))
                .top(px(crop.y as f32 * sy))
                .w(px(crop.width as f32 * sx))
                .h(px(crop.height as f32 * sy))
                .object_fit(ObjectFit::Fill),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overscan_covers_the_visible_part_without_rerasterizing_small_moves() {
        let mut page = PageRect {
            index: 0,
            x: -500.,
            y: -800.,
            width: 2400.,
            height: 3200.,
        };
        let clip = |p| Crop::plan(p, [360., 720.], 3.).unwrap();
        let first = clip(page);
        page.y -= 2.;
        assert_eq!(first, clip(page));
        for n in 0..=2000 {
            page.x = -(n as f32);
            page.y = -(n as f32);
            let crop = clip(page);
            assert!(crop.width * crop.height * 4 <= 16 * 1024 * 1024);
            assert!(crop.x <= n * 3 && crop.y <= n * 3);
            assert!(crop.x + crop.width >= n * 3 + 1080);
            assert!(crop.y + crop.height >= n * 3 + 2160);
            assert!(crop.x + crop.width <= crop.page_width);
            assert!(crop.y + crop.height <= crop.page_height);
        }
    }

    #[test]
    fn crop_is_pixel_aligned_with_the_uncropped_vector_page() {
        let source = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100pt" height="120pt" viewBox="0 0 100 120"><rect width="100%" height="100%" fill="white"/><rect x="30" y="60" width="34" height="4" fill="#8844aa"/></svg>"##;
        let page = Crop {
            page_width: 500,
            page_height: 600,
            x: 0,
            y: 0,
            width: 500,
            height: 600,
        };
        let crop = Crop {
            x: 130,
            y: 280,
            width: 202,
            height: 60,
            ..page
        };
        let full = page.render_svg(source).unwrap();
        let zoom = crop.render_svg(source).unwrap();
        let bytes = zoom.as_bytes(0).unwrap();
        assert!(bytes.as_chunks::<4>().0.contains(&[0xaa, 0x44, 0x88, 0xff]));
        for (row, pixels) in bytes.chunks_exact(crop.width as usize * 4).enumerate() {
            let start = ((crop.y as usize + row) * page.width as usize + crop.x as usize) * 4;
            assert_eq!(
                pixels,
                &full.as_bytes(0).unwrap()[start..start + pixels.len()]
            );
        }
    }
}
