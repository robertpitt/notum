//! One incremental compiler per document. The queue holds only the newest edit.
#[cfg(not(target_family = "wasm"))]
use async_channel::{Receiver, Sender};
use gpui_kit::component::input::Rope;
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
    pub id: u64,
    pub kind: notum_svg::SourceKind,
    pub text: Rope,
    pub base: PathBuf,
}

#[derive(Clone)]
pub struct Page {
    pub svg: Arc<String>,
    pub aspect: f32,
    pub width_pt: f32,
    /// Fraction of the widest physical sheet in this revision.
    pub scale: f32,
}

impl Page {
    // Read only the dimensions emitted by Notum. The preview parses paths
    // on demand when a page enters the viewport.
    pub(crate) fn from_svgs(svgs: &[Arc<String>]) -> Result<Vec<Self>, String> {
        let mut pages = svgs.iter().map(Self::new).collect::<Result<Vec<_>, _>>()?;
        let widest = pages.iter().map(|p| p.width_pt).fold(0., f32::max);
        for page in &mut pages {
            page.scale = page.width_pt / widest;
        }
        Ok(pages)
    }

    fn new(svg: &Arc<String>) -> Result<Self, String> {
        let (width_pt, height_pt) = svg
            .split_once("viewBox=\"0 0 ")
            .and_then(|(_, dims)| dims.split_once('"'))
            .and_then(|(dims, _)| dims.split_once(' '))
            .and_then(|(w, h)| Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?)))
            .filter(|(w, h)| w.is_finite() && *w > 0. && h.is_finite() && *h > 0.)
            .ok_or_else(|| "Invalid page geometry".to_owned())?;
        Ok(Self {
            svg: svg.clone(),
            width_pt,
            aspect: width_pt / height_pt,
            scale: 1.,
        })
    }

    pub fn dimensions(&self) -> String {
        let mm = |pt: f32| (pt * 2540. / 72.).round() / 100.;
        format!(
            "{} × {} mm",
            mm(self.width_pt),
            mm(self.width_pt / self.aspect)
        )
    }
}

#[cfg_attr(target_family = "wasm", derive(serde::Serialize, serde::Deserialize))]
pub struct Heading {
    pub title: String,
    pub line: u32,
    pub page: usize,
    pub byte: usize,
    pub depth: usize,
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

// A range ends immediately before the next byte. At a shared boundary,
// prefer the next row over the equally close end of the previous one.
pub fn at_byte(rows: &[SourceLocation], byte: usize) -> Option<&SourceLocation> {
    rows.iter().min_by_key(|row| {
        let span = &row.span;
        (
            span.start.saturating_sub(byte) + byte.saturating_sub(span.end),
            !span.contains(&byte),
            span.len(),
        )
    })
}

pub fn on_page(
    rows: &[SourceLocation],
    page: usize,
    aspect: f64,
    x: f64,
    y: f64,
) -> Option<&SourceLocation> {
    // Normalise both axes to page heights before comparing distances.
    // Two columns can share the same y coordinate.
    let distance = |row: &SourceLocation| {
        let dx = (row.x - x).max(x - row.x - row.width).max(0.) * aspect;
        let dy = (row.y - y).max(y - row.y - row.height).max(0.);
        dx * dx + dy * dy
    };
    rows.iter().filter(|row| row.page == page).min_by(|a, b| {
        distance(a)
            .total_cmp(&distance(b))
            .then_with(|| (a.width * a.height).total_cmp(&(b.width * b.height)))
    })
}

// Kitchen Sync labels groups with a page range comment before a page break.
// The numbers are editorial labels only. Always use the actual typeset page.
fn group(before: &str) -> Option<&str> {
    let last = before
        .trim_end()
        .lines()
        .next_back()?
        .trim()
        .strip_prefix("//")?
        .trim();
    let (range, label) = last.split_once(char::is_whitespace)?;
    let (first, last) = range.split_once(['–', '-'])?;
    first.parse::<usize>().ok()?;
    last.parse::<usize>().ok()?;
    Some(label.trim())
}

fn outline(revision: &notum_document::Revision, rows: &[SourceLocation]) -> Vec<Heading> {
    let source = revision.source();
    let mut entries: Vec<_> = match revision.tree() {
        None => revision
            .parse()
            .iter()
            .flat_map(|paper| notum_document::markdown_headings(paper))
            .collect(),
        Some(tree) => {
            let mut entries: Vec<_> = notum_analysis::authored_headings(source, tree).collect();
            for command in &tree.commands {
                let byte = command.span.start;
                let name = &source[command.name.clone()];
                let title = match name {
                    "pagebreak" => {
                        let Some(label) = group(&source[..byte]) else {
                            continue;
                        };
                        label
                    }
                    "abstract" => "Abstract",
                    "bibliography" => "Bibliography",
                    "index" => "Index",
                    "title" | "chapter" | "appendix" | "section" | "subsection"
                    | "subsubsection" => command
                        .body
                        .as_ref()
                        .map_or(name, |body| &source[body.clone()]),
                    _ => continue,
                };
                entries.push((byte, name, title));
            }
            entries
        }
    };
    entries.sort_by_key(|entry| entry.0);
    let mut parents = Vec::new();
    let mut headings = Vec::new();
    let (mut previous, mut line) = (0, 0);
    for (byte, name, title) in entries {
        let level = match name {
            "pagebreak" | "title" => 0,
            "chapter" | "appendix" => 1,
            "subsection" => 3,
            "subsubsection" => 4,
            _ => 2,
        };
        while parents.last().is_some_and(|&parent| parent >= level) {
            parents.pop();
        }
        line += source[previous..byte]
            .bytes()
            .filter(|&b| b == b'\n')
            .count() as u32;
        previous = byte;
        let page = rows
            .get(rows.partition_point(|row| row.span.start < byte))
            .or_else(|| rows.last())
            .map_or(0, |row| row.page.saturating_sub(1));
        let title = title.trim();
        let title = title
            .strip_suffix('}')
            .and_then(|s| s.rsplit_once(" {#"))
            .map_or(title, |(text, _)| text);
        headings.push(Heading {
            title: title.split_whitespace().collect::<Vec<_>>().join(" "),
            byte,
            page,
            line,
            depth: parents.len(),
        });
        parents.push(level);
    }
    headings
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

// A line can span many printed rows and a drawing can span many lines.
// Compute both limits on the compiler worker, before any scroll events.
#[derive(Clone, Copy)]
#[cfg_attr(target_family = "wasm", derive(serde::Serialize, serde::Deserialize))]
pub struct Marker {
    pub line: usize,
    pub page: usize,
    pub y: f64,
}

fn markers(source: &str, rows: &[SourceLocation]) -> Vec<Marker> {
    let mut starts = vec![0];
    starts.extend(source.match_indices('\n').map(|(i, _)| i + 1));
    let line = |at| starts.partition_point(|&n| n <= at) - 1;
    let mut points = Vec::with_capacity(rows.len() * 2);
    for row in rows {
        let Some(page) = row.page.checked_sub(1) else {
            continue;
        };
        let first = line(row.span.start);
        let last = line(row.span.end.saturating_sub(1).max(row.span.start));
        let y = row.y.clamp(0., 1.);
        let end = (row.y + row.height).clamp(y, 1.);
        if first == last {
            points.push(Marker {
                line: first,
                page,
                y: (y + end) * 0.5,
            });
        } else {
            points.push(Marker {
                line: first,
                page,
                y,
            });
            points.push(Marker {
                line: last,
                page,
                y: end,
            });
        }
    }
    points.sort_by_key(|p| p.line);
    // A bibliography may print near the end despite being declared at
    // the beginning. Keep the longest run in reading order, so these
    // outliers cannot send the preview backwards or skip most pages.
    let mut tails: Vec<usize> = vec![];
    let mut parent = vec![None; points.len()];
    for (i, p) in points.iter().enumerate() {
        let j = tails.partition_point(|&k| (points[k].page, points[k].y) <= (p.page, p.y));
        if j > 0 {
            parent[i] = Some(tails[j - 1]);
        }
        if j == tails.len() {
            tails.push(i);
        } else {
            tails[j] = i;
        }
    }
    let mut ordered = Vec::with_capacity(tails.len());
    let mut next = tails.last().copied();
    while let Some(i) = next {
        ordered.push(points[i]);
        next = parent[i];
    }
    ordered.reverse();
    ordered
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
    fn outline_nests_markdown_and_notum_under_named_groups() {
        let source = concat!(
            "@title { Guide }\n",
            "// 02–04   Examples\n@pagebreak\n",
            "@section { Café }\n",
            "## Subheading\n",
            "```notum\n# A literal heading\n```\n",
            "@section { Last }\n",
        );
        let entries = outline(
            &notum_document::Revision::new(source.into(), notum_svg::SourceKind::Notum),
            &[],
        );
        let labels = entries
            .iter()
            .map(|heading| (heading.title.as_str(), heading.depth))
            .collect::<Vec<_>>();
        assert_eq!(
            labels,
            [
                ("Guide", 0),
                ("Examples", 0),
                ("Café", 1),
                ("Subheading", 2),
                ("Last", 1)
            ]
        );
        assert_eq!(entries[3].byte, source.find("## Subheading").unwrap());
        assert_eq!(entries[3].line, 4);
    }

    #[test]
    fn snapping_respects_columns_pages_and_half_open_ranges() {
        let left = SourceLocation {
            span: 0..6,
            page: 1,
            x: 0.1,
            y: 0.1,
            width: 0.3,
            height: 0.03,
        };
        let right = SourceLocation {
            span: 6..14,
            x: 0.6,
            ..left.clone()
        };
        let next = SourceLocation {
            span: 28..35,
            page: 2,
            ..right.clone()
        };
        let rows = [left, right, next];
        assert_eq!(at_byte(&rows, 6), Some(&rows[1]));
        assert_eq!(at_byte(&rows, 27), Some(&rows[2]));
        assert_eq!(on_page(&rows, 1, 0.7, 0.8, 0.12), Some(&rows[1]));
        assert_eq!(on_page(&rows, 2, 0.7, 0.8, 0.12), Some(&rows[2]));
        assert_eq!(on_page(&rows, 3, 0.7, 0.8, 0.12), None);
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
