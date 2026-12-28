//! A single editor worker serializes incremental layout and page rendering.
//! An edit always supersedes queued work, including speculative page requests.

mod article;
mod detail;
#[cfg(target_os = "android")]
pub(crate) use article::{activity_changed, activity_generation};
#[cfg(target_os = "android")]
mod pdf;

use std::{
    collections::BTreeMap,
    path::Path,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use async_channel::{Receiver, Sender, bounded};
use gpui::{AppContext, Context, Div, RenderImage, SvgRenderer};
use notem_ui::{Heading, Page, PreviewFormat};
use notum_analysis::Analysis;
use notum_document::SourceKind;
use notum_session::SourceLocation;

use crate::{
    Viewer,
    document::{Build, Compiler, Document},
    viewport::PageRect,
};
use detail::{Crop, Detail};

type Image = Result<Arc<RenderImage>, String>;

struct Request {
    index: usize,
    width: u32,
    format: PreviewFormat,
    document: Arc<Document>,
    crop: Option<Crop>,
}

impl Request {
    fn page(&self) -> &Page {
        &self.document.pages[self.index]
    }

    fn native_png(&self) -> bool {
        // The native PNG grid uses 96 pixels per 72 points. Keep even
        // unusual sheet sizes inside the mobile texture budget.
        self.format == PreviewFormat::Png
            && self.page().width_pt <= 2048. * 0.75
            && self.page().width_pt / self.page().aspect <= 3072. * 0.75
    }

    fn paint(&self, renderer: &SvgRenderer) -> Image {
        if let Some(crop) = self.crop {
            return crop.render_svg(&self.page().svg);
        }
        let (width, height) = dimensions(self.page().aspect, self.width);
        notem_ui::paint_sheet(
            &self.page().svg,
            width,
            height,
            self.native_png(),
            None,
            renderer,
        )
        .map(|(image, _)| image)
        .map_err(|error| error.to_string())
    }
}

fn dimensions(aspect: f32, requested: u32) -> (u32, u32) {
    // No page exceeds 24 MiB, even when pinching on a high-density display.
    let width = requested.min(2048).min((3072. * aspect) as u32).max(1);
    let height = (width as f32 / aspect).round().clamp(1., 3072.) as u32;
    (width, height)
}

enum Job {
    Compile(String, SourceKind, Option<String>, Instant),
    Paint(Request),
}

enum Reply {
    Built(Box<Build>, usize),
    Painted(Request, Image),
}

fn run(requests: Receiver<(u64, Job)>, replies: Sender<(u64, Reply)>, renderer: SvgRenderer) {
    let mut compiler = Compiler::new();
    #[cfg(target_os = "android")]
    let mut pdf = std::cell::OnceCell::new();
    while let Ok((revision, job)) = requests.recv_blocking() {
        let reply = match job {
            Job::Compile(source, kind, uri, due) => {
                // Typing coalesces into one slot. Account for time already
                // spent waiting behind a previous compile or page render.
                if let Some(delay) = due.checked_duration_since(Instant::now()) {
                    thread::sleep(delay);
                }
                if !requests.is_empty() {
                    continue;
                }
                #[cfg(target_os = "android")]
                pdf.take();
                use unicode_segmentation::UnicodeSegmentation;
                let words = source.unicode_words().count();
                Reply::Built(
                    Box::new(compiler.compile_for(source, kind, uri.as_deref())),
                    words,
                )
            }
            Job::Paint(request) => {
                let image = match request.format {
                    #[cfg(target_os = "android")]
                    PreviewFormat::Pdf => {
                        let (w, h) = dimensions(request.page().aspect, request.width);
                        pdf.get_or_init(|| pdf::Pdf::open(&request.document))
                            .as_ref()
                            .map_err(Clone::clone)
                            .and_then(|pdf| pdf.render(request.index, w, h, request.crop))
                    }
                    PreviewFormat::Svg | PreviewFormat::Png => request.paint(&renderer),
                    _ => Err("Unsupported preview format".into()),
                };
                Reply::Painted(request, image)
            }
        };
        if replies.send_blocking((revision, reply)).is_err() {
            break;
        }
    }
}

struct Sheet {
    svg: Arc<String>,
    width: u32,
    native_png: bool,
    image: Image,
    detail: Option<Detail>,
}

pub(super) struct Raster {
    article: article::Article,
    requests: Sender<(u64, Job)>,
    revision: u64,
    delay: Duration,
    reset: bool,
    restore: Option<[f64; 3]>,
    build: Option<Box<Build>>,
    last_good: Option<Arc<Document>>,
    waiting_export: Option<Sender<Result<Arc<Document>, String>>>,
    format: PreviewFormat,
    pending: bool,
    sheets: BTreeMap<usize, Sheet>,
}

impl Raster {
    pub fn start(cx: &mut Context<Viewer>) -> Self {
        let (requests, jobs) = bounded(1);
        let (results, replies) = bounded(1);
        let renderer = cx.svg_renderer();
        let worker = thread::Builder::new()
            .name("notum-pages".into())
            .stack_size(16 * 1024 * 1024)
            .spawn(move || run(jobs, results, renderer));

        cx.spawn(async move |this, cx| {
            while let Ok((revision, reply)) = replies.recv().await {
                if this
                    .update(cx, |view, cx| {
                        let raster = &mut view.raster;
                        if revision != raster.revision {
                            return;
                        }
                        match reply {
                            Reply::Built(build, words) => {
                                view.docs.current_mut().words = words;
                                view.error = raster.accept(build, &mut view.viewport);
                                view.page_count =
                                    raster.last_good.as_ref().map_or(0, |doc| doc.pages.len());
                            }
                            Reply::Painted(request, image) => {
                                raster.pending = false;
                                if raster.format != request.format {
                                    cx.notify();
                                    return;
                                }
                                if let Some(crop) = request.crop {
                                    if let Some(sheet) = raster.sheets.get_mut(&request.index) {
                                        sheet.detail = Some(Detail { crop, image });
                                    }
                                } else {
                                    raster.sheets.insert(
                                        request.index,
                                        Sheet {
                                            svg: request.page().svg.clone(),
                                            width: request.width,
                                            native_png: request.native_png(),
                                            image,
                                            detail: None,
                                        },
                                    );
                                }
                            }
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    return;
                }
            }
            // A bad manuscript is a recoverable Build error. Only a dead
            // worker closes this channel.
            let message = worker.err().map_or_else(
                || "Page renderer stopped".to_owned(),
                |error| error.to_string(),
            );
            let _ = this.update(cx, |view, cx| {
                view.raster.waiting_export = None;
                view.error = Some(message);
                cx.notify();
            });
        })
        .detach();
        Self::new(requests)
    }

    fn new(requests: Sender<(u64, Job)>) -> Self {
        Self {
            requests,
            article: article::Article::default(),
            revision: 0,
            delay: Duration::from_millis(120),
            reset: true,
            restore: None,
            build: None,
            last_good: None,
            waiting_export: None,
            format: PreviewFormat::Svg,
            pending: false,
            sheets: BTreeMap::new(),
        }
    }

    fn accept(&mut self, build: Box<Build>, viewport: &mut crate::Viewport) -> Option<String> {
        if let Some(waiter) = self.waiting_export.take() {
            let _ = waiter.try_send(build.result.clone());
        }
        // Preserve the previous preview on a bad edit, but never use it for
        // exporting or mapping stale source ranges in the current revision.
        let mut error = None;
        match &build.result {
            Ok(document) => {
                self.last_good = Some(document.clone());
                let sizes = document
                    .pages
                    .iter()
                    .map(|p| (p.width_pt, p.width_pt / p.aspect));
                if self.reset {
                    viewport.set_pages(sizes);
                    if let Some(saved) = self.restore.take() {
                        viewport.restore(saved);
                    }
                    self.reset = false;
                } else {
                    viewport.update_pages(sizes);
                }
                // SharedSession retains the Arc only for byte-identical pages.
                self.sheets.retain(|&i, sheet| {
                    sheet.image.is_ok()
                        && document
                            .pages
                            .get(i)
                            .is_some_and(|p| Arc::ptr_eq(&sheet.svg, &p.svg))
                });
            }
            Err(_) if build.blank => {
                self.last_good = None;
                self.sheets.clear();
                viewport.set_pages([]);
            }
            Err(message) => error = Some(message.clone()),
        }
        self.build = Some(build);
        error
    }

    pub fn restore_on_open(&mut self, state: [f64; 3]) {
        self.restore = Some(state);
    }

    pub fn compile_for(&mut self, source: String, filename: &str, reset: bool, uri: Option<&str>) {
        self.revision += 1;
        self.article.invalidate();
        self.build = None;
        self.pending = false;
        self.waiting_export = None; // Never apply a queued export to a later revision.
        self.reset |= reset;
        let mut due = Instant::now();
        if reset {
            self.last_good = None;
            self.sheets.clear();
            self.restore = None;
        } else {
            due += self.delay;
        }
        let kind = SourceKind::for_path(Path::new(filename)).unwrap_or_default();
        let _ = self.requests.force_send((
            self.revision,
            Job::Compile(source, kind, uri.map(str::to_owned), due),
        ));
    }

    pub fn analysis(&self) -> Option<&Analysis> {
        self.build.as_ref().map(|b| &b.analysis)
    }

    pub fn headings(&self) -> &[Heading] {
        self.build.as_ref().map_or(&[], |b| &b.headings)
    }

    pub(super) fn document(&self) -> Option<&Arc<Document>> {
        self.build.as_ref()?.result.as_ref().ok()
    }

    fn preview_document(&self) -> Option<&Arc<Document>> {
        // While an edit is coalescing do not enqueue a paint that would
        // supersede its compile request.
        self.build.as_ref()?;
        self.last_good.as_ref()
    }

    pub fn rows(&self) -> &[SourceLocation] {
        self.document().map_or(&[], |doc| &doc.rows)
    }

    pub fn set_delay(&mut self, ms: u64) {
        self.delay = Duration::from_millis(ms);
    }

    pub fn set_format(&mut self, format: PreviewFormat) {
        if self.format != format {
            self.format = format;
            self.sheets.clear();
        }
    }

    pub fn export(
        &mut self,
        ext: &'static str,
        page: usize,
        filename: String,
        settings: Option<crate::document::Publication>,
        cx: &mut Context<Viewer>,
    ) -> Result<(), String> {
        // A tap just after an edit waits for that exact revision, never a
        // previous successful layout. Dropping the sender cancels the wait.
        let (ready, snapshot) = bounded(1);
        if let Some(build) = &self.build {
            let _ = ready.try_send(Ok(build.result.clone()?));
        } else if self.waiting_export.is_some() || self.requests.is_closed() {
            return Err("Cannot export while the renderer is unavailable".into());
        } else {
            self.waiting_export = Some(ready);
        }
        cx.spawn(async move |this, cx| {
            let result = match snapshot.recv().await {
                Ok(Ok(doc)) => {
                    cx.background_spawn(async move {
                        if let Some(settings) = settings {
                            if ext == "requested.zip" {
                                doc.requested(&filename, &settings)
                            } else {
                                doc.publish(ext, &settings)
                            }
                        } else if ext == "notum-project" {
                            doc.package(&filename)
                        } else {
                            doc.export(ext, page)
                        }
                    })
                    .await
                }
                Ok(Err(message)) => Err(message),
                Err(_) => Err("Document changed before export. Try again.".into()),
            };
            let _ = this.update(cx, |view, cx| view.exported(ext, result, cx));
        })
        .detach();
        Ok(())
    }

    pub fn image(&self, index: usize) -> Option<&Image> {
        self.sheets.get(&index).map(|sheet| &sheet.image)
    }

    pub fn decorate(&self, paper: Div, page: PageRect) -> Div {
        match self
            .sheets
            .get(&page.index)
            .and_then(|sheet| sheet.detail.as_ref())
        {
            Some(detail) => detail.overlay(paper, page),
            None => paper,
        }
    }

    pub fn schedule(
        &mut self,
        visible: &[PageRect],
        count: usize,
        scale: f32,
        pinching: bool,
        pane: [f32; 2],
    ) {
        let (Some(first), Some(last)) = (visible.first(), visible.last()) else {
            return;
        };
        self.sheets.retain(|&index, sheet| {
            (first.index..=last.index).contains(&index)
                || sheet.width <= 1080
                    && (first.index.saturating_sub(1)..=last.index + 1).contains(&index)
        });
        // Keep at most two detailed regions. A pinch reuses the old images
        // until it ends, when the new scale can be rasterized once.
        let mut regions = visible
            .iter()
            .filter_map(|page| Some((page.index, Crop::plan(*page, pane, scale)?)))
            .take(2);
        let detail = [regions.next(), regions.next()];
        for (index, sheet) in &mut self.sheets {
            if !pinching && !detail.iter().flatten().any(|(i, _)| i == index) {
                sheet.detail = None;
            }
        }
        if self.pending {
            return;
        }
        let Some(doc) = self.preview_document() else {
            return;
        };
        let mut visible_pages = visible.iter().map(|page| {
            // A viewport crop supplies the fine detail at high zoom. Keep
            // the coarser fallback cheap to upload on those pages.
            let cap = if pinching {
                768.
            } else if matches!(self.format, PreviewFormat::Svg | PreviewFormat::Pdf)
                && detail.iter().flatten().any(|(i, _)| *i == page.index)
            {
                1280.
            } else {
                2048.
            };
            (
                page.index,
                (page.width * scale).ceil().clamp(1., cap) as u32,
            )
        });
        let mut ahead = [Some(last.index + 1), first.index.checked_sub(1)]
            .into_iter()
            .flatten()
            .filter(|&index| index < count)
            .map(|index| (index, 640));
        // A previous raster remains on screen while zooming. Never downgrade
        // a sharp image to a draft. Only one raster request can be pending.
        let needs_sheet = |&(i, width): &(usize, u32)| {
            self.sheets
                .get(&i)
                .is_none_or(|sheet| !sheet.native_png && sheet.image.is_ok() && sheet.width < width)
        };
        let next_detail = || {
            if pinching || !matches!(self.format, PreviewFormat::Svg | PreviewFormat::Pdf) {
                return None;
            }
            detail.into_iter().flatten().find_map(|(index, crop)| {
                let sheet = self.sheets.get(&index)?;
                (sheet.image.is_ok() && sheet.detail.as_ref().is_none_or(|d| d.crop != crop))
                    .then_some((index, sheet.width, Some(crop)))
            })
        };
        if let Some((index, width, crop)) = visible_pages
            .find(needs_sheet)
            .map(|(i, w)| (i, w, None))
            .or_else(next_detail)
            .or_else(|| ahead.find(needs_sheet).map(|(i, w)| (i, w, None)))
            && index < doc.pages.len()
        {
            let request = Request {
                index,
                width,
                format: self.format,
                document: doc.clone(),
                crop,
            };
            self.pending = self
                .requests
                .try_send((self.revision, Job::Paint(request)))
                .is_ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_edits_replace_work_and_cancel_outdated_exports() {
        let (sender, receiver) = bounded(1);
        let mut raster = Raster::new(sender);
        raster.compile_for("Earlier".into(), "draft.notum", true, None);
        let (waiter, snapshot) = bounded(1);
        raster.waiting_export = Some(waiter);
        raster.compile_for(
            "# Latest".into(),
            "new.MD",
            false,
            Some("content://project/new"),
        );
        assert!(snapshot.is_closed());
        assert!(raster.reset);
        assert_eq!(receiver.len(), 1);
        let Ok((revision, Job::Compile(source, kind, uri, _))) = receiver.try_recv() else {
            panic!("expected the latest source")
        };
        assert_eq!(revision, 2);
        assert_eq!(source, "# Latest");
        assert_eq!(uri.as_deref(), Some("content://project/new"));
        assert_eq!(kind, SourceKind::Markdown);
        assert!(raster.analysis().is_none());
        assert!(raster.rows().is_empty());
    }

    #[test]
    fn preview_bounds_keep_the_sheet_aspect() {
        assert_eq!(dimensions(210. / 297., 1080), (1080, 1527));
        assert_eq!(dimensions(210. / 297., u32::MAX), (2048, 2896));
        assert_eq!(dimensions(1. / 3., u32::MAX), (1024, 3072));
        assert_eq!(dimensions(3., 0), (1, 1));
    }

    #[test]
    fn invalid_edit_keeps_only_preview_and_undo_matches_a_clean_layout() {
        let (sender, receiver) = bounded(1);
        let mut raster = Raster::new(sender);
        let mut viewport = crate::Viewport::default();
        viewport.resize(360., 640.);
        raster.restore_on_open([0.25, 3., 0.4]);
        let mut compiler = Compiler::new();
        let first = compiler.compile("Original.".into(), SourceKind::Notum);
        assert!(raster.accept(Box::new(first), &mut viewport).is_none());
        let original = raster.document().unwrap().clone();
        assert_eq!(viewport.zoom(), 3.);

        raster.compile_for("@section {".into(), "test.notum", false, None);
        let visible: Vec<_> = viewport.visible_pages().collect();
        raster.schedule(&visible, 1, 3., false, [360., 640.]);
        assert!(matches!(receiver.try_recv(), Ok((_, Job::Compile(..)))));
        let (waiter, result) = bounded(1);
        raster.waiting_export = Some(waiter);
        let failed = compiler.compile("@section {".into(), SourceKind::Notum);
        assert!(raster.accept(Box::new(failed), &mut viewport).is_some());
        assert!(Arc::ptr_eq(raster.preview_document().unwrap(), &original));
        assert!(raster.rows().is_empty());
        assert!(raster.document().is_none());
        assert!(result.try_recv().unwrap().is_err());
        raster.schedule(&visible, 1, 3., false, [360., 640.]);
        assert!(matches!(receiver.try_recv(), Ok((_, Job::Paint(_)))));
        for source in ["Changed.", "Original."] {
            let edit = compiler.compile(source.into(), SourceKind::Notum);
            assert!(raster.accept(Box::new(edit), &mut viewport).is_none());
            let clean = Compiler::new().compile(source.into(), SourceKind::Notum);
            assert_eq!(
                raster.preview_document().unwrap().pages[0].svg,
                clean.result.unwrap().pages[0].svg
            );
        }
        raster.compile_for(" ".into(), "new.notum", true, None);
        assert!(raster.last_good.is_none());
    }

    #[test]
    fn detail_waits_for_the_end_of_pinch_and_respects_the_native_png_grid() {
        let (sender, receiver) = bounded(1);
        let mut raster = Raster::new(sender);
        let mut viewport = crate::Viewport::default();
        viewport.resize(360., 640.);
        let build = Compiler::new().compile("Sample.".into(), SourceKind::Notum);
        raster.accept(Box::new(build), &mut viewport);
        viewport.zoom_at(5., 200., 280.);
        let visible: Vec<_> = viewport.visible_pages().collect();
        let svg = raster.document().unwrap().pages[0].svg.clone();
        let base = notem_ui::rgba_image(1, 1, vec![255; 4]).unwrap();
        raster.sheets.insert(
            0,
            Sheet {
                svg,
                width: 2048,
                native_png: false,
                image: Ok(base),
                detail: None,
            },
        );
        raster.schedule(&visible, 1, 3., true, [360., 640.]);
        assert!(receiver.is_empty());
        raster.schedule(&visible, 1, 3., false, [360., 640.]);
        let (_, Job::Paint(request)) = receiver.try_recv().unwrap() else {
            panic!("missing crop")
        };
        let clip = request.crop.unwrap();
        assert!(clip.page_width > 4096);
        assert!(clip.width * clip.height * 4 <= 16 * 1024 * 1024);
        let image = request.paint(&SvgRenderer::new(Arc::new(()))).unwrap();
        assert_eq!(image.size(0).width.0, clip.width as i32);
        raster.pending = false;
        raster.format = PreviewFormat::Png;
        raster.schedule(&visible, 1, 3., false, [360., 640.]);
        assert!(receiver.is_empty());
    }

    #[test]
    fn every_bundled_page_renders_offline() {
        let template = notem_ui::TEMPLATES[notem_ui::KITCHEN_SYNC];
        let doc = Compiler::new()
            .compile(template.source.into(), SourceKind::Notum)
            .result
            .unwrap();
        assert_eq!(doc.pages.len(), 24);
        let renderer = SvgRenderer::new(Arc::new(()));
        for index in 0..doc.pages.len() {
            let mut job = Request {
                index,
                document: doc.clone(),
                width: 256,
                format: PreviewFormat::Svg,
                crop: None,
            };
            let image = job.paint(&renderer).unwrap();
            let size = image.size(0);
            assert_eq!((size.width.0, size.height.0), (256, 362));
            let pixels = image.as_bytes(0).unwrap();
            assert!(pixels.iter().any(|&channel| channel < 128));
            if index == 0 {
                // Kitchen Sync's #FF754B specimen in GPUI channel order.
                assert!(pixels.as_chunks::<4>().0.contains(&[0x4b, 0x75, 0xff, 255]));
                job.format = PreviewFormat::Png;
                assert_ne!(job.paint(&renderer).unwrap().size(0), size);
            }
        }
    }
}
