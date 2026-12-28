//! One incremental compiler per document. The queue holds only the newest edit.
#[cfg(not(target_family = "wasm"))]
use async_channel::{Receiver, Sender};
use gpui_kit::component::input::Rope;
pub(super) use notem_ui::{Heading, Marker, Page, at_byte, on_page};
use notem_ui::{markers, outline};
use notum_session::{SharedSession, SourceLocation};
use std::{path::PathBuf, sync::Arc};
use web_time::Instant;

/// Per-tab reuse shared by background workers. Only source and grammar
/// participate in this cache. No file reads, layout or rendering under the lock.
#[derive(Clone, Default)]
pub(crate) struct Revisions {
    latest: Arc<std::sync::Mutex<Option<Arc<notum_document::Revision>>>>,
    markdown: Arc<std::sync::atomic::AtomicBool>,
}

impl Revisions {
    pub fn set_kind(&self, kind: notum_svg::SourceKind) {
        self.markdown.store(
            kind == notum_svg::SourceKind::Markdown,
            std::sync::atomic::Ordering::Relaxed,
        );
    }

    pub fn kind(&self) -> notum_svg::SourceKind {
        if self.markdown.load(std::sync::atomic::Ordering::Relaxed) {
            notum_svg::SourceKind::Markdown
        } else {
            notum_svg::SourceKind::Notum
        }
    }

    pub fn snapshot(
        &self,
        text: &Rope,
        kind: notum_svg::SourceKind,
    ) -> Arc<notum_document::Revision> {
        let source = text.to_string();
        let mut slot = self.latest.lock().unwrap();
        let next = notum_document::Revision::update(slot.as_ref(), source, kind);
        *slot = Some(next.clone());
        next
    }
}

pub struct Revision {
    #[cfg(target_family = "wasm")]
    pub mount: Option<notum_assets::Mount>,
    pub id: u64,
    pub kind: notum_svg::SourceKind,
    pub text: Rope,
    pub base: PathBuf,
}

#[cfg_attr(target_family = "wasm", derive(serde::Serialize, serde::Deserialize))]
pub struct Document {
    #[cfg(target_os = "macos")]
    pub base: PathBuf,
    #[cfg(not(target_family = "wasm"))]
    pub parsed: Arc<notum_document::ParsedPaper>,
    #[cfg_attr(target_family = "wasm", serde(skip))]
    pub pages: Vec<Page>,
    pub headings: Vec<Heading>,
    pub rows: Vec<SourceLocation>,
    pub markers: Vec<Marker>,
    pub elapsed_ms: u128,
}

impl Document {
    pub(super) fn compile(
        session: &mut SharedSession,
        revision: &Revision,
        revisions: &Revisions,
    ) -> Result<Self, String> {
        let start = Instant::now();
        let snapshot = revisions.snapshot(&revision.text, revision.kind);
        let source = snapshot.source();
        if source.len() > notum_assets::MAX_SOURCE {
            return Err("Source exceeds 16 MiB".into());
        }
        session
            .update_revision(snapshot.clone(), &revision.base)
            .map_err(|err| err.to_string())?;
        let pages = Page::from_svgs(&session.document().unwrap().pages)?;
        let mut rows = session.locations().to_vec();
        rows.sort_by_key(|row| (row.span.start, row.page));
        let headings = outline(&snapshot, &rows);
        Ok(Self {
            #[cfg(target_os = "macos")]
            base: revision.base.clone(),
            #[cfg(not(target_family = "wasm"))]
            parsed: session.parsed().unwrap().clone(),
            pages,
            headings,
            markers: markers(source, &rows),
            rows,
            elapsed_ms: start.elapsed().as_millis(),
        })
    }
}

pub struct Build {
    pub revision: u64,
    pub result: Result<Document, String>,
}

#[cfg(target_family = "wasm")]
pub(super) use crate::browser::worker;

#[cfg(not(target_family = "wasm"))]
pub fn worker(revisions: Revisions) -> (Sender<Revision>, Receiver<Build>) {
    let (submit, jobs) = async_channel::bounded::<Revision>(1);
    let (complete, results) = async_channel::bounded(1);
    std::thread::spawn(move || {
        let mut session = SharedSession::with_source_map();
        while let Ok(revision) = jobs.recv_blocking() {
            let result = Document::compile(&mut session, &revision, &revisions);
            if complete
                .force_send(Build {
                    revision: revision.id,
                    result,
                })
                .is_err()
            {
                break;
            }
        }
    });
    (submit, results)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_fits_the_widest_sheet_and_preserves_relative_physical_sizes() {
        let source = "One.\n@pagebreak(A3)\nTwo.\n@pagebreak(A4)\nThree.\n@pagebreak\nFour.";
        let revisions = Revisions::default();
        let mut session = SharedSession::with_source_map();
        let mut revision = Revision {
            id: 1,
            text: Rope::from(source),
            base: ".".into(),
            kind: notum_svg::SourceKind::Notum,
        };
        let mixed = Document::compile(&mut session, &revision, &revisions).unwrap();
        assert_eq!(mixed.pages.len(), 4);
        assert_eq!(mixed.pages[1].scale, 1.);
        assert_eq!(mixed.pages[1].dimensions(), "297 × 420 mm");
        for n in [0, 2, 3] {
            assert_eq!(mixed.pages[n].dimensions(), "210 × 297 mm");
            assert!((mixed.pages[n].scale - 210. / 297.).abs() < 1e-6);
            assert!(mixed.rows.iter().any(|row| row.page == n + 1));
        }
        revision.text = Rope::from(source.replace("A3", "A4"));
        revision.id += 1;
        let uniform = Document::compile(&mut session, &revision, &revisions).unwrap();
        assert!(uniform.pages.iter().all(|p| p.scale == 1.));
        assert!(Arc::ptr_eq(&mixed.pages[0].svg, &uniform.pages[0].svg));
    }

    #[test]
    fn scroll_anchors_cover_full_drawings_and_skip_out_of_order_references() {
        let block = SourceLocation {
            span: 2..8,
            page: 1,
            x: 0.2,
            y: 0.1,
            width: 0.3,
            height: 0.2,
        };
        let reference = SourceLocation {
            span: 0..1,
            page: 8,
            ..block.clone()
        };
        let next = SourceLocation {
            span: 8..9,
            page: 2,
            ..block.clone()
        };
        let anchors = markers("a\nb\nc\nd\ne", &[reference, block, next]);
        assert_eq!(
            anchors.iter().map(|m| (m.line, m.page)).collect::<Vec<_>>(),
            [(1, 0), (3, 0), (4, 1)]
        );
        assert!(anchors[1].y > anchors[0].y);
    }

    #[test]
    fn markdown_preview_tracks_original_bytes_and_ignores_directives() {
        let revisions = Revisions::default();
        let mut session = SharedSession::with_source_map();
        let original = "# Café\n\n@include(\"absent.notum\")\n\n## Second\n\n**Body**";
        let mut rev = Revision {
            id: 1,
            text: Rope::from(original),
            base: ".".into(),
            kind: notum_svg::SourceKind::Markdown,
        };
        let parsed = Document::compile(&mut session, &rev, &revisions).unwrap();
        assert_eq!(parsed.headings.len(), 2);
        assert!(
            at_byte(&parsed.rows, original.find("Body").unwrap())
                .unwrap()
                .span
                .contains(&original.find("Body").unwrap())
        );
        rev.text = Rope::from("# Replacement\n\nNew body");
        let changed = Document::compile(&mut session, &rev, &revisions).unwrap();
        assert_ne!(changed.pages[0].svg, parsed.pages[0].svg);
        rev.text = Rope::from(original);
        let restored = Document::compile(&mut session, &rev, &revisions).unwrap();
        assert_eq!(restored.pages[0].svg, parsed.pages[0].svg);
        rev.kind = notum_svg::SourceKind::Notum;
        assert!(Document::compile(&mut session, &rev, &revisions).is_err());
    }

    #[test]
    fn kitchen_sync_compiles_and_keeps_its_pages_on_failure() {
        let revisions = Revisions::default();
        let mut session = SharedSession::with_source_map();
        let mut revision = Revision {
            kind: notum_svg::SourceKind::Notum,
            id: 0,
            text: Rope::from(crate::EXAMPLE),
            base: ".".into(),
        };
        let first = Document::compile(&mut session, &revision, &revisions).unwrap();
        assert!(first.pages.len() > 1);
        assert!(first.headings.iter().any(|h| h.page > 0));
        assert!(
            first
                .headings
                .iter()
                .any(|h| h.title == "Layout system" && h.depth == 0 && h.page == 1)
        );
        // These positions are after multibyte text, and span multiple pages.
        for needle in ["crème brûlée", "Colour & spacing"] {
            let byte = crate::EXAMPLE.find(needle).unwrap();
            let row = at_byte(&first.rows, byte).unwrap();
            assert!(row.span.contains(&byte), "{needle}");
            let back = on_page(
                &first.rows,
                row.page,
                first.pages[row.page - 1].aspect.into(),
                row.x + row.width / 2.,
                row.y + row.height / 2.,
            )
            .unwrap();
            assert!(back.span.contains(&byte), "{needle}");
        }
        revision.text = Rope::from("@unknown");
        assert!(Document::compile(&mut session, &revision, &revisions).is_err());
        revision.text = Rope::from(crate::EXAMPLE);
        let restored = Document::compile(&mut session, &revision, &revisions).unwrap();
        assert!(Arc::ptr_eq(&first.pages[0].svg, &restored.pages[0].svg));
        assert_eq!(first.rows, restored.rows);
    }
}
