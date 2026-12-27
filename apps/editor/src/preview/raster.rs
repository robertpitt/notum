//! The desktop executor and the browser raster worker draw the same page.
use super::*;
use notum_svg::PreviewFrame;

type Rendered = (Arc<RenderImage>, Option<PreviewFrame>);

// Bound GPU allocations even for unusual manuscript dimensions.
pub(super) fn dimensions(resolution: u32, aspect: f32) -> (u32, u32) {
    let width = (resolution as f32).min(4096. * aspect).max(1.);
    let height = (width / aspect).clamp(1., 4096.);
    (width.round() as u32, height.round() as u32)
}

fn paint(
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
            bitmap(pixels.width(), pixels.height(), pixels.take())?,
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

#[cfg(target_family = "wasm")]
mod web {
    use super::*;
    use wasm_bindgen::prelude::*;
    use web_sys::js_sys::{Array, Uint8Array};

    #[wasm_bindgen(module = "/web/bridge.js")]
    extern "C" {
        #[wasm_bindgen(catch)]
        async fn raster(
            module: JsValue,
            svg: &str,
            width: u32,
            height: u32,
            png: bool,
        ) -> Result<Array, JsValue>;
    }

    // Runs in raster.js. Copy directly from the image into a transferable buffer.
    #[wasm_bindgen]
    pub fn raster_page(svg: String, width: u32, height: u32, png: bool) -> Result<Array, String> {
        thread_local! {
            static RENDERER: SvgRenderer = SvgRenderer::new(Arc::new(crate::syntax::Assets));
        }
        let (image, _) = RENDERER
            .with(|renderer| paint(&Arc::new(svg), width, height, png, None, renderer))
            .map_err(|e| e.to_string())?;
        let size = image.size(0);
        let data = Uint8Array::from(image.as_bytes(0).ok_or("Missing page pixels")?);
        Ok(Array::of3(
            &size.width.0.into(),
            &size.height.0.into(),
            &data,
        ))
    }

    pub(super) async fn request(
        svg: &str,
        width: u32,
        height: u32,
        png: bool,
    ) -> anyhow::Result<Rendered> {
        let result = raster(wasm_bindgen::module(), svg, width, height, png)
            .await
            .map_err(|e| anyhow::anyhow!("Page worker: {e:?}"))?;
        let w = result.get(0).as_f64().unwrap_or_default() as u32;
        let h = result.get(1).as_f64().unwrap_or_default() as u32;
        let bytes = result
            .get(2)
            .dyn_into::<Uint8Array>()
            .map_err(|_| anyhow::anyhow!("Missing page pixels"))?
            .to_vec();
        Ok((bgra_image(w, h, bytes)?, None))
    }
}

impl Preview {
    pub(super) fn request_page(&mut self, n: usize, resolution: u32, cx: &mut Context<Self>) {
        let page = &self.pages[n];
        let svg = page.svg.clone();
        let tile = self.tiles.entry(n).or_default();
        tile.last_used = self.tick;
        // The settled PNG uses its intrinsic grid. In motion the same SVG
        // can supply a smaller draft without rasterising the entire PNG.
        let png = self.format == Format::Png && resolution != schedule::DRAFT;
        let (width, height) = dimensions(resolution, page.aspect);

        #[cfg(not(target_family = "wasm"))]
        let task = {
            let requested = svg.clone();
            let previous = tile.frame.take().zip(tile.image.clone());
            let renderer = cx.svg_renderer();
            #[cfg(target_os = "macos")]
            let pdf = self.pdf.clone();
            cx.background_spawn(async move {
                #[cfg(target_os = "macos")]
                if let Some(doc) = pdf {
                    return doc.render(n, width, height).map(|image| (image, None));
                }
                let previous = previous
                    .as_ref()
                    .and_then(|(frame, image)| Some((frame, image.as_bytes(0)?)));
                paint(&requested, width, height, png, previous, &renderer)
            })
        };

        tile.pending = Some(cx.spawn(async move |this, cx| {
            #[cfg(not(target_family = "wasm"))]
            let result = task.await;
            #[cfg(target_family = "wasm")]
            let result = web::request(&svg, width, height, png).await;
            let _ = this.update(cx, |view, cx| {
                if let Some(tile) = view.tiles.get_mut(&n) {
                    let stale = !Arc::ptr_eq(&view.pages[n].svg, &svg);
                    let (image, frame) = result.ok().unzip();
                    tile.frame = frame.flatten();
                    tile.resolution = resolution;
                    tile.finish(stale, image);
                    // An offscreen prefetch does not need a full window repaint.
                    if !view.obscured && view.visible().contains(&n) {
                        cx.notify();
                    }
                    view.schedule(cx);
                }
            });
        }));
    }
}
