//! Opt-in editor cache. A changed revision goes through the normal compiler,
//! including citation resolution and pagination. Only byte-identical SVG pages
//! at the same position can retain their rendered preview. Call update on every
//! source, font or asset change, even if the manuscript itself did not change.
#![forbid(unsafe_code)]
use notum_document::{ParsedPaper, Revision};
pub use notum_layout::SourceLocation;
use notum_svg::{
    Document, ParagraphCache, Result, ShapeCache,
    language::{Paper, Sources},
};
pub use notum_svg::{ParagraphStats, ShapeStats};
use std::{borrow::Borrow, collections::VecDeque, env, path::Path, sync::Arc};

/// Summary of the last successful update. Reused pages refer to retained SVG
/// allocations. Only reused previews also avoid rendering and PNG encoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Update {
    pub recompiled: bool,
    /// Activity of the word cache during this update. An identical-source
    /// shortcut reports zero hits and misses while retaining the payload.
    pub shapes: ShapeStats,
    /// Plain paragraphs reused before pagination and current cache size.
    pub paragraphs: ParagraphStats,
    pub pages: usize,
    pub reused_pages: usize,
    /// Pages for which the SVG writer actually ran, even if bytes matched.
    pub generated_pages: usize,
    pub removed_pages: usize,
    pub reused_previews: usize,
}

/// Standard editing session with owned SVG strings.
pub type Session = EditSession<String>;

/// Share immutable SVG buffers with preview and paint workers, including
/// when the worker is still presenting an older revision.
pub type SharedSession = EditSession<Arc<String>>;

/// One successful revision and at most four recently displayed PNG pages.
#[derive(Default)]
pub struct EditSession<P> {
    locations: Option<Vec<SourceLocation>>,
    revision: Option<Arc<Revision>>,
    parsed: Option<Arc<ParsedPaper>>,
    cacheable: bool,
    shapes: ShapeCache,
    paragraphs: ParagraphCache,
    page_cache: notum_layout::PageCache,
    unchanged: Vec<bool>,
    document: Option<Document<P>>,
    previews: VecDeque<(usize, Vec<u8>)>,
}

fn pinned_fonts() -> bool {
    env::var_os("NOTUM_FONT_DIR").is_none() && env::var_os("NOTUM_FALLBACK_FONTS").is_none()
}

fn self_contained(paper: &Paper) -> bool {
    if [&paper.font, &paper.math_font]
        .iter()
        .any(|name| !matches!(name.as_str(), "" | "pagella" | "latin-modern"))
    {
        return false;
    }
    !matches!(paper.sources, Some(Sources::File(_)))
        && paper.blocks.iter().all(|b| {
            b.graph.as_ref().is_none_or(|graph| graph.is_inline())
                && b.chart.as_ref().is_none_or(|chart| chart.is_inline())
                && b.image
                    .as_ref()
                    .is_none_or(|(name, _)| name.starts_with("data:"))
        })
}

impl<P: Default + From<String> + Borrow<String>> EditSession<P> {
    /// Track physical line positions for editor navigation after each update.
    pub fn with_source_map() -> Self {
        Self {
            locations: Some(Vec::new()),
            ..Self::default()
        }
    }

    /// Locations belong to the last successful revision, even after errors.
    pub fn locations(&self) -> &[SourceLocation] {
        self.locations.as_deref().unwrap_or_default()
    }

    /// Borrow the last successful document, including after a failed update.
    pub fn document(&self) -> Option<&Document<P>> {
        self.document.as_ref()
    }

    /// Whether the SVG at a zero-based index is unchanged from the prior
    /// successful revision, including exact source hits.
    pub fn page_unchanged(&self, index: usize) -> bool {
        self.unchanged.get(index).copied().unwrap_or(false)
    }

    /// Compile raw Notum source. Exact source hits skip compilation only with
    /// embedded fonts and no external images or bibliography. All changes to
    /// source or possible dependencies trigger fresh pagination before page reuse.
    pub fn update(&mut self, source: &str, assets: &Path) -> Result<Update> {
        self.update_as(source, assets, notum_svg::SourceKind::Notum)
    }

    /// Select a grammar for this revision. Optional Markdown images can
    /// appear on disk without an edit, so always recheck those dependencies.
    pub fn update_as(
        &mut self,
        source: &str,
        assets: &Path,
        kind: notum_svg::SourceKind,
    ) -> Result<Update> {
        let revision = Revision::update(self.revision.as_ref(), source, kind);
        self.update_revision(revision, assets)
    }

    /// Last successfully compiled source and syntax, even after a failed edit.
    pub fn revision(&self) -> Option<&Revision> {
        self.revision.as_deref()
    }

    /// The resolved logical document used to generate the current pages.
    pub fn parsed(&self) -> Option<&Arc<ParsedPaper>> {
        self.parsed.as_ref()
    }

    /// Compile the same immutable revision used by the editor's language services.
    pub fn update_revision(&mut self, revision: Arc<Revision>, assets: &Path) -> Result<Update> {
        let source = revision.source();
        let kind = revision.kind();
        let pinned = pinned_fonts() && kind == notum_svg::SourceKind::Notum;
        if pinned
            && self.cacheable
            && self.revision().is_some_and(|old| old.source() == source)
            && let Some(doc) = &self.document
        {
            let pages = doc.pages.len();
            self.unchanged.fill(true);
            return Ok(Update {
                recompiled: false,
                paragraphs: ParagraphStats {
                    retained: self.paragraphs.stats().retained,
                    payload_bytes: self.paragraphs.stats().payload_bytes,
                    ..ParagraphStats::default()
                },
                shapes: ShapeStats {
                    reused: 0,
                    shaped: 0,
                    ..self.shapes.stats()
                },
                pages,
                reused_pages: pages,
                generated_pages: 0,
                removed_pages: 0,
                reused_previews: self.previews.len(),
            });
        }
        let (project, parsed) = revision.resolve(assets)?;
        // A missing image shortcut is plain text in the resolved paper.
        // Recheck the asset even when the source has not changed.
        let cacheable = pinned
            && !project.has_includes()
            && !source.contains("![")
            && self_contained(&parsed.paper);
        let changes = self.page_cache.typeset(
            &parsed.paper,
            assets,
            &notum_svg::font_dir(),
            &mut self.shapes,
            &mut self.paragraphs,
            self.locations
                .as_mut()
                .map(|map| (project.source.as_ref(), map)),
        )?;
        if project.has_includes()
            && let Some(rows) = self.locations.as_mut()
        {
            for row in rows {
                row.span = project.original_span(row.span.clone());
            }
        }
        let pages = changes.len();
        let doc = self
            .document
            .get_or_insert_with(|| Document { pages: Vec::new() });
        let removed_pages = doc.pages.len().saturating_sub(pages);
        doc.pages.resize_with(pages, P::default);
        let mut generated_pages = 0;
        self.unchanged.clear();
        for (old, change) in doc.pages.iter_mut().zip(changes) {
            generated_pages += usize::from(change.is_some());
            if let Some(svg) = change
                && svg != *P::borrow(old)
            {
                *old = svg.into();
                self.unchanged.push(false);
            } else {
                self.unchanged.push(true);
            }
        }
        self.previews
            .retain(|(i, _)| self.unchanged.get(*i) == Some(&true));
        let reused_pages = self.unchanged.iter().filter(|&&same| same).count();
        self.cacheable = cacheable;
        self.revision = Some(revision);
        self.parsed = Some(parsed);
        Ok(Update {
            recompiled: true,
            shapes: self.shapes.stats(),
            paragraphs: self.paragraphs.stats(),
            pages,
            reused_pages,
            generated_pages,
            removed_pages,
            reused_previews: self.previews.len(),
        })
    }

    /// Borrow the PNG for a one-based page. Render directly from the SVG already
    /// resident in this session.
    pub fn preview(&mut self, page: usize) -> Result<&[u8]> {
        let doc = self.document.as_ref().ok_or("compile a manuscript first")?;
        let index = page.checked_sub(1).ok_or("pages start at 1")?;
        if index >= doc.pages.len() {
            return Err("page outside document".into());
        }
        let item = if let Some(i) = self.previews.iter().position(|(p, _)| *p == index) {
            self.previews.remove(i).unwrap()
        } else {
            let png = doc.preview(page)?;
            if self.previews.len() == 4 {
                self.previews.pop_back();
            }
            (index, png)
        };
        self.previews.push_front(item);
        Ok(&self.previews[0].1)
    }
}
