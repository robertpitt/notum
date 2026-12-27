//! A single editor worker serializes incremental layout and page rendering.
//! An edit always supersedes queued work, including speculative page requests.

mod article;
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
use gpui::{AppContext, Context, RenderImage, SvgRenderer};
use notem_ui::{Heading, Page, PreviewFormat};
use notum_analysis::Analysis;
use notum_document::SourceKind;
use notum_session::SourceLocation;

use crate::{
    Viewer,
    document::{Build, Compiler, Document},
    viewport::PageRect,
};

type Image = Result<Arc<RenderImage>, String>;

struct Request {
    index: usize,
    width: u32,
    format: PreviewFormat,
    document: Arc<Document>,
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
    Compile(String, SourceKind, Instant),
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
            Job::Compile(source, kind, due) => {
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
                Reply::Built(Box::new(compiler.compile(source, kind)), words)
            }
            Job::Paint(request) => {
                let image = match request.format {
                    #[cfg(target_os = "android")]
                    PreviewFormat::Pdf => {
                        let (w, h) = dimensions(request.page().aspect, request.width);
                        pdf.get_or_init(|| pdf::Pdf::open(&request.document))
                            .as_ref()
                            .map_err(Clone::clone)
                            .and_then(|pdf| pdf.render(request.index, w, h))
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
}

pub(super) struct Raster {
    article: article::Article,
    requests: Sender<(u64, Job)>,
    revision: u64,
    delay: Duration,
    reset: bool,
    build: Option<Box<Build>>,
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
                                if let Some(waiter) = raster.waiting_export.take() {
                                    let _ = waiter.try_send(build.result.clone());
                                }
                                match &build.result {
                                    Ok(document) => {
                                        view.error = None;
                                        view.page_count = document.pages.len();
                                        let sizes: Vec<_> = document
                                            .pages
                                            .iter()
                                            .map(|p| (p.width_pt, p.width_pt / p.aspect))
                                            .collect();
                                        if raster.reset {
                                            view.viewport.set_pages(sizes);
                                            raster.reset = false;
                                        } else {
                                            view.viewport.update_pages(sizes);
                                        }
                                        // SharedSession retains the Arc only for byte-identical pages.
                                        raster.sheets.retain(|&i, sheet| {
                                            sheet.image.is_ok()
                                                && document.pages.get(i).is_some_and(|p| {
                                                    Arc::ptr_eq(&sheet.svg, &p.svg)
                                                })
                                        });
                                    }
                                    Err(message) => {
                                        view.error = (!build.blank).then(|| message.clone());
                                        view.page_count = 0;
                                        raster.sheets.clear();
                                    }
                                }
                                raster.build = Some(build);
                            }
                            Reply::Painted(request, image) => {
                                raster.pending = false;
                                if raster.format == request.format {
                                    raster.sheets.insert(
                                        request.index,
                                        Sheet {
                                            svg: request.page().svg.clone(),
                                            width: request.width,
                                            native_png: request.native_png(),
                                            image,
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
            build: None,
            waiting_export: None,
            format: PreviewFormat::Svg,
            pending: false,
            sheets: BTreeMap::new(),
        }
    }

    pub fn compile(&mut self, source: String, filename: &str, reset: bool) {
        self.revision += 1;
        self.article.invalidate();
        self.build = None;
        self.pending = false;
        self.waiting_export = None; // Never apply a queued export to a later revision.
        self.reset |= reset;
        let mut due = Instant::now();
        if reset {
            self.sheets.clear();
        } else {
            due += self.delay;
        }
        let kind = SourceKind::for_path(Path::new(filename)).unwrap_or_default();
        let _ = self
            .requests
            .force_send((self.revision, Job::Compile(source, kind, due)));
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
                    cx.background_spawn(async move { doc.export(ext, page) })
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

    pub fn schedule(&mut self, visible: &[PageRect], count: usize, scale: f32, pinching: bool) {
        let (Some(first), Some(last)) = (visible.first(), visible.last()) else {
            return;
        };
        self.sheets.retain(|&index, sheet| {
            (first.index..=last.index).contains(&index)
                || sheet.width <= 1080
                    && (first.index.saturating_sub(1)..=last.index + 1).contains(&index)
        });
        if self.pending {
            return;
        }
        let Some(doc) = self.document() else {
            return;
        };
        let visible_pages = visible.iter().map(|page| {
            let width = (page.width * scale).ceil().clamp(1., 2048.) as u32;
            (page.index, if pinching { width.min(768) } else { width })
        });
        let ahead = [Some(last.index + 1), first.index.checked_sub(1)]
            .into_iter()
            .flatten()
            .filter(|&index| index < count)
            .map(|index| (index, 640));
        // A previous raster remains on screen while zooming. Never downgrade
        // a sharp image to a draft. Only one raster request can be pending.
        if let Some((index, width)) = visible_pages.chain(ahead).find(|&(i, width)| {
            self.sheets
                .get(&i)
                .is_none_or(|sheet| !sheet.native_png && sheet.image.is_ok() && sheet.width < width)
        }) && index < doc.pages.len()
        {
            let request = Request {
                index,
                width,
                format: self.format,
                document: doc.clone(),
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
        raster.compile("Earlier".into(), "draft.notum", true);
        let (waiter, snapshot) = bounded(1);
        raster.waiting_export = Some(waiter);
        raster.compile("# Latest".into(), "new.MD", false);
        assert!(snapshot.is_closed());
        assert!(raster.reset);
        assert_eq!(receiver.len(), 1);
        let Ok((revision, Job::Compile(source, kind, _))) = receiver.try_recv() else {
            panic!("expected the latest source")
        };
        assert_eq!(revision, 2);
        assert_eq!(source, "# Latest");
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
