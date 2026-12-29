//! Compare the exact inputs to the SVG writer after pagination. Source spans
//! stay out of the key because navigation is rebuilt on every edit.
use super::{Options, Paper, ParagraphCache, Placement, Result, SourceLocation, compose_pages};
use notum_fonts::ShapeCache;
use notum_page::Page;
use std::{path::Path, sync::Arc};

const MAX_PAGE_PAYLOAD: usize = 64 << 20;

#[derive(PartialEq)]
struct Key {
    theme: super::Theme,
    fonts: [u8; 32],
    inputs: Vec<u8>,
    fragments: Vec<Arc<str>>,
}

impl Key {
    fn new(
        theme: super::Theme,
        fonts: [u8; 32],
        page: &Page<'_>,
        rows: &[&Placement<'_>],
    ) -> Result<Self> {
        // One buffer for small fields instead of cloning each row's
        // strings. Prefix lengths so boundaries in user text are unambiguous.
        fn text(out: &mut Vec<u8>, s: &str) {
            out.extend(s.len().to_le_bytes());
            out.extend_from_slice(s.as_bytes());
        }
        let mut inputs = Vec::with_capacity(page.footer.len() + 160 * rows.len());
        inputs.extend(page.width.to_le_bytes());
        inputs.extend(page.height.to_le_bytes());
        // Includes the paper background (also on bleed pages), running text and page count.
        text(&mut inputs, &page.footer);
        // Independent regions can use different measures on the same sheet.
        // Note markers are included in both the links and the painted SVG.
        for row in rows {
            inputs.extend(row.measure.to_le_bytes());
        }
        for f in &page.fragments {
            inputs.extend(f.bounds.x.to_le_bytes());
            inputs.extend(f.bounds.y.to_le_bytes());
            inputs.extend(f.bounds.width.to_le_bytes());
            inputs.extend(f.bounds.height.to_le_bytes());
            inputs.extend(f.column.to_le_bytes());
            text(&mut inputs, f.id);
            text(&mut inputs, f.role);
            text(&mut inputs, f.text);
            inputs.extend(f.links.len().to_le_bytes());
            for link in f.links {
                text(&mut inputs, link);
            }
        }
        // Includes the selected text and maths families, project font digest, page totals and destinations.
        // Running regions are in page.footer, link ink and display settings in row SVG.
        serde_json::to_writer(&mut inputs, &page.metadata)?;
        // Resolved colours, indent, heading spacing and table backgrounds
        // live in fragment SVG and bounds, including sideways rows and repeated
        // table heads. Sheet height is also part of the table reflow key.
        // Mixed list markers, compound emphasis and formatted cells are
        // already in line.svg, including inline notes in table captions. Link labels and destinations are keyed above.
        // Outline page numbers are resolved before this check. Their leaders
        // are in line.svg and their linked digits in the fragment text.
        // Drawing paths, meshes, circuit connections, label transforms, ink and
        // alt text are in line.svg, including nets with identical visible geometry.
        // Bleed drawings include the panorama crop in the row transform.
        // A foldout also changes page.width above, even with identical artwork.
        // Retain it even when a height cap leaves the fragment bounds unchanged.
        let fragments = rows.iter().map(|r| Arc::clone(&r.line.svg)).collect();
        Ok(Self {
            theme,
            fonts,
            inputs,
            fragments,
        })
    }

    fn payload(&self) -> usize {
        self.inputs.capacity()
            + self.fragments.capacity() * size_of::<Arc<str>>()
            + self.fragments.iter().map(|svg| svg.len()).sum::<usize>()
    }
}

/// Inputs for the preceding successful revision. Share immutable row SVG
/// with the line cache and keep at most 64 MiB of page input payload.
#[derive(Default)]
pub struct PageCache(Vec<Key>);

impl PageCache {
    /// Keep a contiguous prefix of pages. Charge shared SVG in full so the
    /// budget still holds when a row drops out of the paragraph cache.
    fn record(&mut self, key: Key, prior: &Self, remaining: &mut usize) -> bool {
        let Some(left) = remaining.checked_sub(key.payload()) else {
            return false;
        };
        *remaining = left;
        let hit = prior.0.get(self.0.len()) == Some(&key);
        self.0.push(key);
        hit
    }

    /// Each None means keep the preceding SVG at this index. Apply the
    /// returned changes only on success and discard any trailing old pages.
    pub fn typeset(
        &mut self,
        paper: impl std::borrow::Borrow<Paper>,
        assets: &Path,
        faces: &Path,
        shapes: &mut ShapeCache,
        paragraphs: &mut ParagraphCache,
        mapping: Option<(&str, &mut Vec<SourceLocation>)>,
    ) -> Result<Vec<Option<String>>> {
        let options = Options {
            cache: Some(shapes),
            paragraphs: Some(paragraphs),
            mapping,
            ..Default::default()
        };
        let mut next = Self::default();
        let mut remaining = MAX_PAGE_PAYLOAD;
        let paper = paper.borrow();
        let theme = super::Theme::from_template(&paper.template);
        let changes = compose_pages(
            (paper, &super::Resources::load(paper, assets)?),
            faces,
            options,
            |page, fonts, starts, rows| {
                let index = page.number - 1;
                let write = || notum_svg_write::write(&page, fonts.paths(), starts).map(Some);
                // Once over budget, emit the rest of the document normally.
                let Some(font_id) = fonts.fingerprint().filter(|_| index == next.0.len()) else {
                    return write();
                };
                let key = Key::new(theme, font_id, &page, rows)?;
                if next.record(key, self, &mut remaining) {
                    Ok(None)
                } else {
                    write()
                }
            },
        )?;
        *self = next;
        Ok(changes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_rows_can_fill_but_never_exceed_the_page_budget() {
        // Each key accounts for 1 MiB without allocating 64 MiB in the test.
        let row: Arc<str> = "x".repeat((64 << 10) - size_of::<Arc<str>>()).into();
        let page = || Key {
            theme: Default::default(),
            fonts: [0; 32],
            inputs: Vec::new(),
            fragments: vec![row.clone(); 16],
        };
        let mut prior = PageCache::default();
        for pass in 0..2 {
            let mut next = PageCache::default();
            let mut remaining = MAX_PAGE_PAYLOAD;
            for _ in 0..64 {
                assert_eq!(next.record(page(), &prior, &mut remaining), pass == 1);
            }
            assert_eq!(remaining, 0);
            assert!(!next.record(page(), &prior, &mut remaining));
            assert_eq!(next.0.len(), 64);
            prior = next;
        }
    }
}
