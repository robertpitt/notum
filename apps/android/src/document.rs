//! One incremental compiler for the active manuscript. Published documents
//! are immutable, so export can finish while the user keeps editing.
use notem_ui::{Heading, Page, ScrollCurve, export_bytes_in, markers, outline};
use notum_analysis::Analysis;
use notum_diagnostics::{Diagnostic, FileId, Severity};
use notum_document::{ParsedPaper, Revision, SourceKind};
use notum_session::{SharedSession, SourceLocation};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

// Only a folder grant or validated transfer can supply a project snapshot.
// Never derive sibling paths from an individual SAF URI.
fn inline_only() -> &'static Path {
    Path::new("/dev/null")
}

pub(super) const PAGE_UNITS: f64 = 1000.;

#[derive(Debug)]
pub(super) struct Publication {
    pub title: String,
    pub rgb: Vec<u8>,
    pub cmyk: Vec<u8>,
    pub condition: String,
    pub bleed_mm: f64,
    pub approved: String,
}

pub(super) struct Document {
    pub pages: Vec<Page>,
    pub rows: Vec<SourceLocation>,
    pub scroll: ScrollCurve,
    parsed: Arc<ParsedPaper>,
    revision: Arc<Revision>,
    project: PathBuf,
}

impl Document {
    pub(super) fn blocks(&self) -> &[notum_document::language::Block] {
        &self.parsed.paper.blocks
    }

    fn layout(
        session: &mut SharedSession,
        revision: &Arc<Revision>,
        project: &Path,
    ) -> Result<Self, String> {
        if revision.source().len() > notum_assets::MAX_SOURCE {
            return Err("Source exceeds 16 MiB".into());
        }
        if revision.source().trim().is_empty() {
            return Err("Start writing to see a preview.".into());
        }
        session
            .update_revision(revision.clone(), project)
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
            revision: revision.clone(),
            project: project.to_owned(),
        })
    }

    fn root(&self, name: &str) -> Result<PathBuf, String> {
        if Path::new(name).file_name().and_then(|s| s.to_str()) != Some(name)
            || name.contains(['\\', ':'])
            || SourceKind::for_path(Path::new(name)) != Some(self.revision.kind())
        {
            return Err("Save the manuscript with its original file type first".into());
        }
        Ok(self.project.join(name))
    }

    pub fn review(&self, name: &str) -> Result<String, String> {
        self.root(name)?;
        if self.project == inline_only() {
            return Err("Open a project folder or transfer first.".into());
        }
        let request = notum_assets::BuildRequest::read(&self.project, name)
            .map_err(|e| e.to_string())?
            .ok_or("No shared output settings for this manuscript.")?;
        String::from_utf8(request.encode().map_err(|e| e.to_string())?).map_err(|e| e.to_string())
    }

    pub fn requested(&self, name: &str, settings: &Publication) -> Result<Vec<u8>, String> {
        let approved = notum_assets::BuildRequest::decode(settings.approved.as_bytes())
            .map_err(|e| e.to_string())?;
        notum_publish::replay_confirmed(
            &self.root(name)?,
            self.revision.source(),
            (!settings.rgb.is_empty()).then_some(settings.rgb.as_slice()),
            (!settings.cmyk.is_empty()).then_some(settings.cmyk.as_slice()),
            &approved,
        )
        .map_err(|e| e.to_string())
    }

    pub fn package(&self, name: &str) -> Result<Vec<u8>, String> {
        notum_svg::pack_project(&self.root(name)?, self.revision.source())
            .map_err(|e| e.to_string())
    }

    pub fn publish(&self, ext: &str, settings: &Publication) -> Result<Vec<u8>, String> {
        use notum_pdf::Profile;
        let title = &settings.title;
        let profile = match ext {
            "ua1.pdf" => Profile::Ua1 { title },
            "a2u.pdf" => Profile::A2u {
                title,
                rgb: &settings.rgb,
            },
            "proof.pdf" => Profile::Press {
                title,
                rgb: &settings.rgb,
                cmyk: &settings.cmyk,
                condition: &settings.condition,
                bleed_mm: settings.bleed_mm,
            },
            _ => return Err("Unknown publication type".into()),
        };
        let pages = self
            .pages
            .iter()
            .map(|p| p.svg.as_str())
            .collect::<Vec<_>>();
        notum_pdf::export_svg_in(&pages, &notum_svg::font_dir(), profile, &self.project)
            .map_err(|e| e.to_string())
    }

    pub fn export(&self, ext: &str, page: usize) -> Result<Vec<u8>, String> {
        if let Some(template) = notum_latex::Template::ALL
            .into_iter()
            .find(|t| t.name() == ext)
        {
            return notum_latex::export(
                &self.parsed.paper,
                &self.project,
                notum_latex::Options {
                    template,
                    body_only: false,
                },
            )
            .and_then(|project| project.zip())
            .map_err(|e| e.to_string());
        }
        let pages: Vec<_> = self.pages.iter().map(|p| p.svg.clone()).collect();
        if matches!(ext, "svg.zip" | "png.zip") {
            let kind = if ext == "svg.zip" {
                notum_publish::ImageFormat::Svg
            } else {
                notum_publish::ImageFormat::Png
            };
            return kind
                .archive(&notum_svg::Document { pages })
                .map_err(|e| e.to_string());
        }
        export_bytes_in(ext, &pages, page, &self.project, || {
            notum_html::export(&self.parsed, &self.project)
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

    #[cfg(test)]
    pub fn compile(&mut self, source: String, kind: SourceKind) -> Build {
        self.compile_for(source, kind, None)
    }

    pub fn compile_for(&mut self, source: String, kind: SourceKind, uri: Option<&str>) -> Build {
        // Only snapshots granted by the folder picker or a validated transfer have assets.
        let project = uri
            .filter(|uri| uri.contains("/tree/") || crate::transfer::is_transfer(uri))
            .and_then(crate::host::project_path);
        self.compile_in(source, kind, project.as_deref().unwrap_or(inline_only()))
    }

    fn compile_in(&mut self, source: String, kind: SourceKind, project: &Path) -> Build {
        let revision = Revision::update(self.revision.as_ref(), source, kind);
        // Diagnostics and the outline must survive malformed input. Never
        // expose the session's retained pages or source map on a failed edit.
        let mut analysis = notum_analysis::inspect_revision(&revision, project, true);
        let result = Document::layout(&mut self.session, &revision, project).map(Arc::new);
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
mod qualification;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paper_transfers_only_its_inputs_and_exports_editable_templates() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../cli/tests/fixtures/roadmap/paper");
        let source = notum_assets::source(&dir.join("main.notum")).unwrap();
        let doc = Compiler::new()
            .compile_in(source, SourceKind::Notum, &dir)
            .result
            .unwrap();
        assert!(doc.package("../outside.notum").is_err());
        assert!(doc.package("wrong.md").is_err());
        let archive = doc.package("main.notum").unwrap();
        let package = notum_assets::Package::decode(&archive).unwrap();
        assert_eq!(package.files.len(), 5);
        assert!(package.files.contains_key("method.notum"));
        for template in notum_latex::Template::ALL {
            let zip = doc.export(template.name(), 0).unwrap();
            assert!(zip.starts_with(b"PK"));
            assert!(zip.windows(8).any(|w| w == b"main.tex"));
        }
        let settings = Publication {
            title: "Test paper".into(),
            approved: String::new(),
            condition: "Test".into(),
            bleed_mm: 3.,
            rgb: vec![],
            cmyk: vec![],
        };
        assert!(
            doc.publish("ua1.pdf", &settings)
                .unwrap()
                .starts_with(b"%PDF-")
        );
        assert!(doc.publish("a2u.pdf", &settings).is_err());
        assert!(doc.publish("proof.pdf", &settings).is_err());
    }

    #[test]
    fn folder_grants_scope_both_preview_and_export_to_the_selected_snapshot() {
        use std::fs;

        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("project-test-{}", std::process::id()));
        let a = root.join("a");
        let b = root.join("b");
        for (project, title) in [(&a, "First"), (&b, "Second")] {
            fs::create_dir_all(project.join("chapters")).unwrap();
            fs::write(
                project.join("chapters/start.notum"),
                format!("{title} chapter."),
            )
            .unwrap();
            fs::write(
                project.join("plot.svg"),
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"><rect width="20" height="20"/></svg>"#,
            )
            .unwrap();
        }
        let source = "@include(\"chapters/start.notum\")\n@figure(\"plot.svg\") { Diagram }";
        let mut compiler = Compiler::new();
        let one = compiler
            .compile_in(source.into(), SourceKind::Notum, &a)
            .result
            .unwrap();
        let two = compiler
            .compile_in(source.into(), SourceKind::Notum, &b)
            .result
            .unwrap();
        for (doc, title) in [(&one, "First"), (&two, "Second")] {
            assert!(doc.pages[0].svg.contains(title));
            let html = String::from_utf8(doc.export("html", 0).unwrap()).unwrap();
            assert!(html.contains(title));
            assert!(html.contains("data:image/svg+xml"));
        }
        assert!(
            compiler
                .compile(source.into(), SourceKind::Notum)
                .result
                .is_err()
        );
        assert!(
            compiler
                .compile_in(
                    "@include(\"../a/chapters/start.notum\")".into(),
                    SourceKind::Notum,
                    &b,
                )
                .result
                .is_err()
        );
        fs::remove_dir_all(root).unwrap();
    }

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
        for ext in ["svg", "png"] {
            let archive = doc.export(&format!("{ext}.zip"), 1).unwrap();
            let mut expected = notum_assets::StoredZip::new(notum_publish::MAX_ARCHIVE);
            for page in 0..2 {
                expected
                    .add(
                        &format!("page-{}.{ext}", page + 1),
                        &doc.export(ext, page).unwrap(),
                    )
                    .unwrap();
            }
            assert_eq!(archive, expected.finish().unwrap());
        }
        assert!(doc.export("pdf", 0).unwrap().starts_with(b"%PDF-"));
        let png = doc.export("png", 1).unwrap();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(&png[16..20], &1123_u32.to_be_bytes());
        assert_eq!(&png[20..24], &1587_u32.to_be_bytes());
    }
}
