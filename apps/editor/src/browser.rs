//! Browser host for the same workspace and incremental compiler as desktop.
mod profile;
mod project;
mod typeset;
use super::*;
use async_channel::{Receiver, Sender};
use document::{Build, Document, Page, Revisions};
use notum_assets::SourceKind;
use notum_session::SharedSession;
pub(super) use project::{Action, Opened, Project, enable_file_imports};
use wasm_bindgen::prelude::*;
use web_sys::Worker;

#[wasm_bindgen(module = "/web/bridge.js")]
extern "C" {
    #[wasm_bindgen(catch)]
    fn compiler(module: JsValue) -> Result<Worker, JsValue>;
    #[wasm_bindgen(catch)]
    async fn compile(
        worker: &Worker,
        source: &str,
        markdown: bool,
        files: JsValue,
    ) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch)]
    fn download(name: &str, bytes: &[u8]) -> Result<(), JsValue>;
    pub(super) fn unsaved(dirty: bool);
    fn coarse_pointer() -> bool;
    fn fine_pointer() -> bool;
    fn install_pinch(dispatch: JsValue);
}

// The browser host has one window. Dispatch through GPUI so hit testing,
// tab selection and the preview's zoom anchor match native pinch events.
pub(super) fn enable_pinch(window: &Window, cx: &App) {
    let mut window = window.to_async(cx);
    let dispatch = Closure::<dyn FnMut(f32, f32, f32) -> bool>::own_aborting(move |x, y, scale| {
        let event = PinchEvent {
            position: point(px(x), px(y)),
            delta: scale - 1.,
            phase: TouchPhase::Moved,
            ..Default::default()
        };
        window
            .update(|w, cx| !w.dispatch_event(PlatformInput::Pinch(event), cx).propagate)
            .unwrap_or(false)
    });
    install_pinch(dispatch.into_js_value());
}

#[wasm_bindgen(module = "/web/projects.js")]
extern "C" {
    #[wasm_bindgen(catch)]
    async fn export_images(
        module: JsValue,
        name: String,
        pages: web_sys::js_sys::Array,
        png: bool,
    ) -> Result<JsValue, JsValue>;
}

pub(super) fn input_method() -> ui::InputMethod {
    if !coarse_pointer() {
        ui::InputMethod::Pointer
    } else if fine_pointer() {
        ui::InputMethod::Hybrid
    } else {
        ui::InputMethod::Touch
    }
}

/// Runs in the archive worker, separate from the interactive preview.
#[wasm_bindgen]
pub fn image_archive(pages: Vec<String>, png: bool) -> Result<Vec<u8>, String> {
    use notum_publish::ImageFormat;
    let format = if png {
        ImageFormat::Png
    } else {
        ImageFormat::Svg
    };
    format
        .archive(&notum_svg::Document { pages })
        .map_err(|e| e.to_string())
}

pub(super) fn fonts(cx: &App) {
    use std::borrow::Cow;
    let faces: &[&'static [u8]] = &[
        include_bytes!("../web/fonts/NotoSans-Regular.ttf"),
        include_bytes!("../web/fonts/FiraMono-Medium.ttf"),
    ];
    cx.text_system()
        .add_fonts(faces.iter().copied().map(Cow::Borrowed).collect())
        .expect("web UI fonts");
}

// Each tab has one dedicated worker and at most one pending edit. The worker
// keeps the parsed paper, caches and source map across revisions.
#[wasm_bindgen]
pub struct Compiler {
    mount: Option<notum_assets::Mount>,
    session: SharedSession,
    revisions: Revisions,
}

#[wasm_bindgen]
impl Compiler {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self {
            mount: None,
            session: SharedSession::with_source_map(),
            revisions: Revisions::default(),
        }
    }

    pub fn update(
        &mut self,
        source: String,
        markdown: bool,
        files: JsValue,
    ) -> Result<String, String> {
        // The main instance validated and froze these companions before opening
        // the tab. Transfer only on initial load and after a companion edit.
        if !files.is_undefined() {
            self.mount = Some(notum_assets::Mount::new(project::files(files)?));
            self.session = SharedSession::with_source_map();
        }
        let revision = Revision {
            mount: None,
            text: Rope::from(source),
            kind: if markdown {
                SourceKind::Markdown
            } else {
                SourceKind::Notum
            },
            base: self
                .mount
                .as_ref()
                .map_or(Path::new("."), notum_assets::Mount::base)
                .to_owned(),
            id: 0,
        };
        let doc = Document::compile(&mut self.session, &revision, &self.revisions)?;
        // A null entry retains the previous SVG allocation, including the
        // raster cache keyed by its pointer. Never transfer the parsed AST.
        let pages: Vec<_> = doc
            .pages
            .iter()
            .enumerate()
            .map(|(i, p)| (!self.session.page_unchanged(i)).then_some(p.svg.as_str()))
            .collect();
        serde_json::to_string(&(&doc, pages)).map_err(|e| e.to_string())
    }
}

fn receive(data: JsValue, cached: &mut Vec<Arc<String>>) -> Result<Document, String> {
    let data = data.as_string().ok_or("Invalid compiler response")?;
    let (mut doc, pages): (Document, Vec<Option<String>>) =
        serde_json::from_str(&data).map_err(|e| e.to_string())?;
    let svgs = pages
        .into_iter()
        .enumerate()
        .map(|(i, svg)| {
            svg.map(Arc::new)
                .or_else(|| cached.get(i).cloned())
                .ok_or("Missing cached page")
        })
        .collect::<Result<Vec<_>, _>>()?;
    doc.pages = Page::from_svgs(&svgs)?;
    *cached = svgs;
    Ok(doc)
}

fn message(value: JsValue) -> String {
    value.as_string().unwrap_or_else(|| format!("{value:?}"))
}

pub(super) fn worker(_: Revisions) -> (Sender<Revision>, Receiver<Build>) {
    let (submit, jobs) = async_channel::bounded::<Revision>(1);
    let (complete, results) = async_channel::bounded(1);
    wasm_bindgen_futures::spawn_local(async move {
        let mut cached = Vec::new();
        let worker = compiler(wasm_bindgen::module()).map_err(message);
        let mut mounted = None;
        while let Ok(job) = jobs.recv().await {
            let files = if job.mount.is_some() && mounted.as_ref() != Some(&job.base) {
                project::companions(job.mount.as_ref())
            } else {
                JsValue::UNDEFINED
            };
            let result = match &worker {
                Ok(worker) => compile(
                    worker,
                    &job.text.to_string(),
                    job.kind == SourceKind::Markdown,
                    files,
                )
                .await
                .map_err(message)
                .and_then(|data| receive(data, &mut cached)),
                Err(error) => Err(error.clone()),
            };
            if result.is_ok() {
                mounted = Some(job.base);
            }
            if complete
                .force_send(Build {
                    revision: job.id,
                    result,
                })
                .is_err()
            {
                break;
            }
        }
        if let Ok(worker) = worker {
            worker.terminate();
        }
    });
    (submit, results)
}

impl Workspace {
    pub fn save(&mut self, _: bool, _: &mut Window, cx: &mut Context<Self>) -> Task<bool> {
        let source = self.editor.read(cx).text().to_string();
        match download(&self.name(), source.as_bytes()) {
            Ok(()) => self.status = "Source download requested".into(),
            Err(e) => self.error = Some(message(e)),
        }
        cx.notify();
        // A download cannot confirm a disk write. Keep the dirty flag.
        Task::ready(false)
    }

    pub(super) fn export(&mut self, target: files::ExportTarget, cx: &mut Context<Self>) {
        if self.exporting || self.mapped_revision != Some(self.revision) || self.pages.is_empty() {
            self.error = Some("Wait for a valid preview before exporting".into());
        } else if let files::ExportTarget::Images(kind) = target {
            let name = target.filename(&self.name()).to_string_lossy().into_owned();
            let pages = self.pages.iter().map(|s| JsValue::from_str(s)).collect();
            let png = kind == notum_publish::ImageFormat::Png;
            self.exporting = true;
            cx.spawn(async move |this, cx| {
                let result = export_images(wasm_bindgen::module(), name, pages, png).await;
                let _ = this.update(cx, |app, cx| {
                    app.exporting = false;
                    match result {
                        Ok(value) if value.is_truthy() => {
                            app.status = "Image ZIP download requested".into()
                        }
                        Ok(_) => (),
                        Err(error) => app.error = Some(message(error)),
                    }
                    cx.notify();
                });
            })
            .detach();
        } else {
            let index = self
                .preview
                .read(cx)
                .current_page()
                .min(self.pages.len() - 1);
            let ext = target.extension();
            let name = target.filename(&self.name());
            let output =
                files::export_bytes(target, &self.pages, index, self.project.base(), || {
                    let revision = self
                        .revisions
                        .snapshot(self.editor.read(cx).text(), self.revisions.kind());
                    let (_, parsed) = revision.resolve(self.project.base())?;
                    Ok(parsed)
                })
                .map_err(|e| e.to_string());
            match output
                .and_then(|bytes| download(&name.to_string_lossy(), &bytes).map_err(message))
            {
                Ok(()) => self.status = format!("{} download requested", ext.to_uppercase()),
                Err(e) => self.error = Some(e),
            }
        }
        cx.notify();
    }
}
