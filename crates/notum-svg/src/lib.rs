//! Compile a Notum manuscript into standalone SVG pages or a bitmap.
// Preserve existing library imports while the implementation lives in leaf crates.
pub use notum_assets::SourceKind;
pub use notum_fonts::{ShapeCache, ShapeStats};
pub use notum_layout::{Output, ParagraphCache, ParagraphStats, Prepared, Report};
pub use notum_parser as language;
mod project;
mod raster;
pub use project::Project;
pub use raster::Raster;

use resvg::{
    tiny_skia::{Color, Pixmap, Transform},
    usvg::Tree,
};
use std::{
    env,
    path::{Path, PathBuf},
};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Standalone builds own their pages. An editing session can share the same
/// buffers with a display worker using `Document<Arc<String>>`.
pub struct Document<P = String> {
    pub pages: Vec<P>,
}

/// Empty path selects the pinned faces embedded in the binary.
pub fn font_dir() -> PathBuf {
    env::var_os("NOTUM_FONT_DIR")
        .map(PathBuf::from)
        .unwrap_or_default()
}

impl Document {
    /// Build SVG and optionally retain the same placements for printing.
    pub fn for_output(
        parsed: language::ParsedPaper,
        assets: &Path,
        print: bool,
    ) -> Result<(Self, Report)> {
        let (pages, report) =
            notum_layout::typeset_for_output(parsed.paper, assets, &font_dir(), print)?;
        Ok((Self { pages }, report))
    }

    /// Build the PDF placements and diagnostics without retaining SVG pages.
    pub fn for_print(parsed: language::ParsedPaper, assets: &Path) -> Result<Report> {
        notum_layout::typeset_for_print(parsed.paper, assets, &font_dir())
    }

    pub fn compile(path: &Path) -> Result<Self> {
        let text = notum_assets::source(path)?;
        let assets = path.parent().unwrap_or(Path::new("."));
        let kind = SourceKind::for_path(path).ok_or("unknown source type")?;
        Self::from_parsed(Project::parse_as(&text, assets, kind)?.1, assets)
    }

    /// Compile a revision without writing a second manuscript to disk.
    pub fn from_source(text: &str, assets: &Path) -> Result<Self> {
        if text.len() > notum_assets::MAX_SOURCE {
            return Err("source exceeds 16 MiB".into());
        }
        Self::from_parsed(Project::parse(text, assets)?.1, assets)
    }

    /// Reuse a parsed revision after checking its asset dependencies.
    pub fn from_parsed(parsed: language::ParsedPaper, assets: &Path) -> Result<Self> {
        let pages = notum_layout::typeset(parsed.paper, assets, &font_dir())?;
        Ok(Self { pages })
    }
}

impl<P: std::borrow::Borrow<String>> Document<P> {
    /// Rasterize a one-based page directly from its SVG.
    pub fn preview(&self, page: usize) -> Result<Vec<u8>> {
        self.encode_page(page, raster::workers())
    }

    /// Encode one page on the calling thread when an exporter already runs
    /// several pages concurrently. Uses the same pixels and PNG settings.
    pub fn preview_serial(&self, page: usize) -> Result<Vec<u8>> {
        self.encode_page(page, 1)
    }

    fn encode_page(&self, page: usize, workers: usize) -> Result<Vec<u8>> {
        if page == 0 || page > self.pages.len() {
            return Err(format!("choose a page from 1 to {}", self.pages.len()).into());
        }
        let pix = render_page(self.pages[page - 1].borrow().as_bytes(), workers)?;
        encode(pix)
    }
}

fn encode(pix: Pixmap) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, pix.width(), pix.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    // Document pages are mostly flat colours and repeating glyphs.
    // Filtering their rows costs more and breaks useful byte matches.
    encoder.set_filter(png::Filter::NoFilter);
    encoder.set_deflate_compression(png::DeflateCompression::Level(2));
    // The white background usually leaves every alpha byte at 255.
    // Reduce the alpha channel in one vectorisable pass and avoid
    // rewriting the entire bitmap when its RGBA bytes are already final.
    let alpha = pix.pixels().iter().fold(255, |a, p| a & p.alpha());
    let data = if alpha == 255 {
        pix.take()
    } else {
        pix.take_demultiplied()
    };
    encoder.write_header()?.write_image_data(&data)?;
    Ok(out)
}

pub fn render(svg: &[u8]) -> Result<Pixmap> {
    render_page(svg, raster::workers())
}

fn render_page(svg: &[u8], workers: usize) -> Result<Pixmap> {
    if let Some(pixmap) = raster::render(svg, workers) {
        return Ok(pixmap);
    }
    render_svg(svg)
}

fn render_svg(svg: &[u8]) -> Result<Pixmap> {
    let tree = Tree::from_data(svg, &Default::default())?;
    let size = tree.size().to_int_size();
    let mut pix = Pixmap::new(size.width(), size.height()).ok_or("invalid page size")?;
    pix.fill(Color::WHITE);
    resvg::render(&tree, Transform::identity(), &mut pix.as_mut());
    Ok(pix)
}
