//! Export the approved fixed-page revision in order, without touching the disk.
use crate::MAX_ARCHIVE;
use notum_assets::StoredZip;
use notum_svg::{Document, Result};
use std::borrow::Borrow;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFormat {
    Svg,
    Png,
}

impl ImageFormat {
    pub fn suffix(self) -> &'static str {
        match self {
            Self::Svg => "svg.zip",
            Self::Png => "png.zip",
        }
    }

    /// Return a complete ZIP or an error. Keep only one raster in memory
    /// alongside the document and the growing, size-limited archive.
    pub fn archive<P: Borrow<String>>(self, doc: &Document<P>) -> Result<Vec<u8>> {
        if doc.pages.is_empty() {
            return Err("No pages to export".into());
        }
        let mut zip = StoredZip::new(MAX_ARCHIVE);
        for (i, page) in doc.pages.iter().enumerate() {
            let n = i + 1;
            match self {
                Self::Svg => zip.add(&format!("page-{n}.svg"), page.borrow().as_bytes())?,
                Self::Png => zip.add(&format!("page-{n}.png"), &doc.preview_serial(n)?)?,
            }
        }
        zip.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn archive_matches_each_standalone_page() -> Result<()> {
        let doc = Document::from_source("First.\n@pagebreak(A3)\nSecond.", Path::new("."))?;
        assert_eq!(doc.pages.len(), 2);
        for kind in [ImageFormat::Svg, ImageFormat::Png] {
            let mut expected = StoredZip::new(MAX_ARCHIVE);
            for n in 1..=2 {
                match kind {
                    ImageFormat::Svg => {
                        expected.add(&format!("page-{n}.svg"), doc.pages[n - 1].as_bytes())?
                    }
                    ImageFormat::Png => expected.add(&format!("page-{n}.png"), &doc.preview(n)?)?,
                }
            }
            assert_eq!(kind.archive(&doc)?, expected.finish()?);
        }
        Ok(())
    }

    #[test]
    fn no_empty_or_partial_archive() {
        let mut doc = Document::<String> { pages: vec![] };
        assert!(ImageFormat::Svg.archive(&doc).is_err());
        doc.pages
            .push(r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"/>"#.into());
        doc.pages.push("broken".into());
        assert!(ImageFormat::Png.archive(&doc).is_err());
    }
}
