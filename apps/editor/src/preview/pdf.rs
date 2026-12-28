//! A document snapshot shared by the visible tiles. Only background jobs
//! touch the exporter and the thread-local Core Graphics handles.
use super::{Page, RenderImage};
use anyhow::{Context, Result};
use std::sync::{Arc, OnceLock};

pub(super) struct Document {
    pages: Vec<Arc<String>>,
    base: std::path::PathBuf,
    bytes: OnceLock<Result<Vec<u8>, String>>,
}

impl Document {
    pub(super) fn new(pages: &[Page], base: &std::path::Path) -> Arc<Self> {
        Arc::new(Self {
            pages: pages.iter().map(|p| p.svg.clone()).collect(),
            base: base.to_owned(),
            bytes: OnceLock::new(),
        })
    }

    pub(super) fn render(&self, index: usize, width: u32, height: u32) -> Result<Arc<RenderImage>> {
        let bytes = self
            .bytes
            .get_or_init(|| {
                let pages = self.pages.iter().map(|p| p.as_str()).collect::<Vec<_>>();
                notum_pdf::export_svg_in(
                    &pages,
                    &notum_svg::font_dir(),
                    notum_pdf::Profile::Standard,
                    &self.base,
                )
                .map_err(|e| e.to_string())
            })
            .as_ref()
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        let mut doc = notum_macos::Pdf::open(bytes).context("Cannot open PDF")?;
        let data = doc
            .render(index + 1, width as usize, height as usize)
            .context("Cannot draw PDF page")?;
        super::bitmap(width, height, data)
    }
}
