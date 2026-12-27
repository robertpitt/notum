//! One incremental compiler for the active manuscript. Published documents
//! are immutable, so export can finish while the user keeps editing.
use notem_ui::{Heading, Page, ScrollCurve, export_bytes, markers, outline};
use notum_analysis::Analysis;
use notum_diagnostics::{Diagnostic, FileId, Severity};
use notum_document::{ParsedPaper, Revision, SourceKind};
use notum_session::{SharedSession, SourceLocation};
use std::{path::Path, sync::Arc};

// SAF grants access to the selected manuscript only. A non-directory base
// keeps includes and asset lookups from reaching the process working directory.
fn inline_only() -> &'static Path {
    Path::new("/dev/null")
}

pub(super) const PAGE_UNITS: f64 = 1000.;

pub(super) struct Document {
    pub pages: Vec<Page>,
    pub rows: Vec<SourceLocation>,
    pub scroll: ScrollCurve,
    parsed: Arc<ParsedPaper>,
}

impl Document {
    fn layout(session: &mut SharedSession, revision: &Arc<Revision>) -> Result<Self, String> {
        if revision.source().len() > notum_assets::MAX_SOURCE {
            return Err("Source exceeds 16 MiB".into());
        }
        if revision.source().trim().is_empty() {
            return Err("Start writing to see a preview.".into());
        }
        session
            .update_revision(revision.clone(), inline_only())
            .map_err(|error| error.to_string())?;
        let document = session.document().ok_or("Missing document")?;
        if document.pages.is_empty() {
            return Err("Notum produced no pages".into());
        }
        let pages = Page::from_svgs(&document.pages)?;
        let mut rows = session.locations().to_vec();
        rows.sort_by_key(|row| (row.span.start, row.page));
        // Use a fixed number of units per page so the curve survives rotation
        // and changes in zoom. Logical lines exclude soft wraps.
        let source = revision.source();
        let scroll = ScrollCurve::new(
            markers(source, &rows)
                .into_iter()
                .map(|m| (m.line as f64, (m.page as f64 + m.y) * PAGE_UNITS)),
            source.lines().count().max(1) as f64,
            pages.len() as f64 * PAGE_UNITS,
            3.,
        );
        Ok(Self {
            scroll,
            pages,
            rows,
            parsed: session.parsed().ok_or("Missing manuscript")?.clone(),
        })
    }

    pub fn export(&self, ext: &str, page: usize) -> Result<Vec<u8>, String> {
        let pages: Vec<_> = self.pages.iter().map(|p| p.svg.clone()).collect();
        export_bytes(ext, &pages, page, || {
            notum_html::export(&self.parsed, inline_only())
        })
        .map(|bytes| bytes.into_owned())
        .map_err(|error| error.to_string())
    }
}

pub(super) struct Build {
    pub blank: bool,
    pub analysis: Analysis,
    pub headings: Vec<Heading>,
    pub result: Result<Arc<Document>, String>,
}

pub(super) struct Compiler {
    session: SharedSession,
    revision: Option<Arc<Revision>>,
}

impl Compiler {
    pub fn new() -> Self {
        Self {
            session: SharedSession::with_source_map(),
            revision: None,
        }
    }

    pub fn compile(&mut self, source: String, kind: SourceKind) -> Build {
        let revision = Revision::update(self.revision.as_ref(), source, kind);
        // Diagnostics and the outline must survive malformed input. Never
        // expose the session's retained pages or source map on a failed edit.
        let mut analysis = notum_analysis::inspect_revision(&revision, inline_only(), true);
        let result = Document::layout(&mut self.session, &revision).map(Arc::new);
        let blank = revision.source().trim().is_empty();
        if blank {
            analysis
                .diagnostics
                .retain(|d| d.severity != Severity::Error);
        } else if let Err(message) = &result
            && !analysis
                .diagnostics
                .iter()
                .any(|d| d.severity == Severity::Error)
        {
            let (at, reason) = notum_analysis::compiler_location(&analysis.files, message)
                .unwrap_or((0, message.as_str()));
            analysis
                .diagnostics
                .push(Diagnostic::error("F0801", FileId(0), at..at, reason));
        }
        let rows = result.as_ref().map_or(&[][..], |doc| doc.rows.as_slice());
        let headings = outline(&revision, rows);
        self.revision = Some(revision);
        Build {
            blank,
            analysis,
            headings,
            result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn front_matter_never_scrolls_to_the_bibliography() {
        let mut compiler = Compiler::new();
        let source = notem_ui::TEMPLATES[notem_ui::KITCHEN_SYNC].source;
        let doc = compiler
            .compile(source.into(), SourceKind::Notum)
            .result
            .unwrap();
        assert_eq!(doc.scroll.preview(0.), 0.);
        assert!(doc.scroll.preview(3.) < PAGE_UNITS);
        for line in 0..source.lines().count() {
            let y = doc.scroll.preview(line as f64);
            assert_eq!(doc.scroll.source(y).round() as usize, line);
        }
    }

    #[test]
    fn shipped_templates_are_self_contained() {
        let mut compiler = Compiler::new();
        for template in notem_ui::TEMPLATES {
            if template.source.is_empty() {
                continue;
            }
            let kind = SourceKind::for_path(Path::new(template.filename)).unwrap();
            compiler
                .compile(template.source.into(), kind)
                .result
                .unwrap_or_else(|error| panic!("{}: {error}", template.filename));
        }
    }

    #[test]
    fn failed_edits_keep_diagnostics_and_recover_without_stale_pages() {
        let mut compiler = Compiler::new();
        let first = compiler
            .compile("First.".into(), SourceKind::Notum)
            .result
            .unwrap();
        let broken = compiler.compile("@section {".into(), SourceKind::Notum);
        assert!(broken.result.is_err());
        assert!(
            broken
                .analysis
                .diagnostics
                .iter()
                .any(|d| d.severity == Severity::Error)
        );
        let blank = compiler.compile(" ".into(), SourceKind::Notum);
        assert!(blank.result.is_err());
        assert!(
            blank
                .analysis
                .diagnostics
                .iter()
                .all(|d| d.severity != Severity::Error)
        );
        let new = compiler.compile("@section { Second }\nText.".into(), SourceKind::Notum);
        assert_eq!(new.headings[0].title, "Second");
        let new = new.result.unwrap();
        assert_ne!(new.pages[0].svg, first.pages[0].svg);
        assert!(!new.rows.is_empty());
        let html = String::from_utf8(first.export("html", 0).unwrap()).unwrap();
        assert!(html.contains("First."));
        assert!(!html.contains("Second"));
    }

    #[test]
    fn switching_grammars_rebuilds_the_same_text_and_selects_the_requested_page() {
        let source = "# Heading\n\nFirst sheet.\n@pagebreak(A3)\nSecond sheet.";
        let mut compiler = Compiler::new();
        let md = compiler.compile(source.into(), SourceKind::Markdown);
        assert_eq!(md.headings[0].title, "Heading");
        let md = md.result.unwrap();
        assert_eq!(md.pages.len(), 1);
        assert!(
            String::from_utf8(md.export("html", 0).unwrap())
                .unwrap()
                .contains("@pagebreak")
        );
        let doc = compiler
            .compile(source.into(), SourceKind::Notum)
            .result
            .unwrap();
        assert_eq!(doc.pages.len(), 2);
        assert_eq!(doc.export("svg", 1).unwrap(), doc.pages[1].svg.as_bytes());
        assert!(doc.export("svg", 2).is_err());
        assert!(doc.export("pdf", 0).unwrap().starts_with(b"%PDF-"));
        let png = doc.export("png", 1).unwrap();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(&png[16..20], &1123_u32.to_be_bytes());
        assert_eq!(&png[20..24], &1587_u32.to_be_bytes());
    }
}
