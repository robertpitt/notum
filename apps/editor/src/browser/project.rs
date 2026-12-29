//! A selected folder is a private snapshot, never an implicit write handle.
//! Each tab and worker owns its mount. Every companion edit changes the base.
use super::*;
use notum_assets::{MAX_PACKAGE, MAX_PACKAGE_BYTES, MAX_PACKAGE_FILES, MAX_SOURCE, Mount, Package};
use std::collections::BTreeMap;
use web_sys::js_sys::{Array, Uint8Array};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Action {
    Folder,
    Restore,
    Store,
    Edit,
    Replay,
    Typeset,
    Compare,
}

#[wasm_bindgen(module = "/web/projects.js")]
extern "C" {
    fn install_file_imports(dispatch: JsValue, limit: usize);
    #[wasm_bindgen(catch)]
    async fn pick(
        folder: bool,
        limit: usize,
        package_limit: usize,
        bytes: usize,
        count: usize,
    ) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch)]
    async fn restore() -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch)]
    async fn rejected(reason: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch)]
    async fn versions(limit: usize) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch)]
    async fn resolve(summary: String, conflicts: Array) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch)]
    async fn store(
        previous: JsValue,
        root: &str,
        text: &str,
        bundle: JsValue,
    ) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch)]
    async fn edit(files: JsValue) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch)]
    async fn share(
        filename: &str,
        included: String,
        omitted: String,
        bytes: Uint8Array,
    ) -> Result<JsValue, JsValue>;

    type Selection;
    #[wasm_bindgen(method, getter)]
    fn root(this: &Selection) -> Option<String>;
    #[wasm_bindgen(method, getter)]
    fn entries(this: &Selection) -> JsValue;
    #[wasm_bindgen(method, getter)]
    fn standalone(this: &Selection) -> Option<String>;
    #[wasm_bindgen(method, getter)]
    fn payload(this: &Selection) -> JsValue;
    #[wasm_bindgen(method, getter)]
    fn copy(this: &Selection) -> JsValue;
    #[wasm_bindgen(method, getter)]
    fn draft(this: &Selection) -> Option<String>;
}

// Resolve the active workspace only after the file has been read. The user
// may have switched tabs or closed the original one in the meantime.
pub(crate) fn enable_file_imports(window: &Window, cx: &Context<Tabs>) {
    let tabs = cx.weak_entity();
    let mut window = window.to_async(cx);
    let dispatch =
        Closure::<dyn FnMut(JsValue) -> Result<(), JsValue>>::own_aborting(move |input| {
            let doc = Opened::parse(input).map_err(|e| JsValue::from_str(&e.to_string()))?;
            window
                .update(|_, cx| {
                    let tabs = tabs.upgrade().ok_or("The editor has closed.")?;
                    let current = tabs.read(cx).current().clone();
                    current.update(cx, |_, cx| cx.emit(TabRequest::Import(doc)));
                    Ok(())
                })
                .map_err(|e| JsValue::from_str(&e.to_string()))?
        });
    install_file_imports(dispatch.into_js_value(), MAX_SOURCE);
}

#[derive(Clone, Default)]
pub(crate) struct Project {
    pub(crate) mount: Option<Mount>,
    pub(crate) changed: bool,
    copy: JsValue,
}

pub(crate) struct Opened {
    pub(crate) path: PathBuf,
    pub(crate) text: String,
    pub(crate) project: Project,
}

pub(super) fn companions(mount: Option<&Mount>) -> JsValue {
    let entries = Array::new();
    if let Some(mount) = mount {
        for (name, data) in mount.files().iter() {
            entries.push(&Array::of2(
                &name.into(),
                &Uint8Array::from(data.as_slice()),
            ));
        }
    }
    entries.into()
}

pub(super) fn files(data: JsValue) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let rows = data.dyn_into::<Array>().map_err(|_| "Invalid project")?;
    let mut files = BTreeMap::new();
    let mut remaining = MAX_PACKAGE_BYTES;
    for row in rows.iter() {
        let row = row
            .dyn_into::<Array>()
            .map_err(|_| "Invalid project entry")?;
        let name = row.get(0).as_string().ok_or("Invalid project file name")?;
        let bytes = row
            .get(1)
            .dyn_into::<Uint8Array>()
            .map_err(|_| "Invalid project bytes")?;
        if files.len() == MAX_PACKAGE_FILES || bytes.length() as usize > remaining {
            return Err("Project exceeds file or byte limits".into());
        }
        remaining -= bytes.length() as usize;
        if files.insert(name, bytes.to_vec()).is_some() {
            return Err("Duplicate project file".into());
        }
    }
    Ok(files)
}

impl Opened {
    fn parse(input: JsValue) -> notum_svg::Result<Self> {
        let selection: Selection = input.unchecked_into();
        if let Some(text) = selection.standalone() {
            let root = selection.root().ok_or("Missing source name")?;
            if text.len() > MAX_SOURCE || Path::new(&root).file_name() != Some(root.as_ref()) {
                return Err("Invalid source import".into());
            }
            return Ok(Self {
                path: root.into(),
                text,
                project: Project::default(),
            });
        }
        let mut package = if let Some(root) = selection.root() {
            let package = Package {
                root,
                files: files(selection.entries())?,
            };
            package.validate()?;
            package
        } else {
            let bytes = selection
                .payload()
                .dyn_into::<Uint8Array>()
                .map_err(|_| "Invalid package")?;
            if bytes.length() as usize > MAX_PACKAGE {
                return Err("Project is too large".into());
            }
            // A local recovery copy may include unused files and broken
            // edits. External transfers must have exactly the files used.
            if selection.copy().is_undefined() {
                notum_svg::decode_project(&bytes.to_vec())?
            } else {
                Package::decode(&bytes.to_vec())?
            }
        };
        let root = package
            .files
            .remove(&package.root)
            .ok_or("Missing project root")?;
        let text = if let Some(draft) = selection.draft() {
            if !fits(&draft, &package.files) {
                return Err("Offline draft exceeds the source or project size limit".into());
            }
            draft
        } else {
            String::from_utf8(root)?
        };
        let project = Project {
            mount: (!package.files.is_empty()).then(|| Mount::new(package.files)),
            copy: selection.copy(),
            changed: false,
        };
        Ok(Self {
            path: project.base().join(package.root),
            project,
            text,
        })
    }
}

fn fits(text: &str, files: &BTreeMap<String, Vec<u8>>) -> bool {
    text.len() <= MAX_SOURCE
        && text.len() + files.values().map(Vec::len).sum::<usize>() <= MAX_PACKAGE_BYTES
}

impl Project {
    pub(super) fn base(&self) -> &Path {
        self.mount.as_ref().map_or(Path::new("."), Mount::base)
    }

    fn package(&self, root: String, text: &str) -> Package {
        let mut files = self
            .mount
            .as_ref()
            .map(|m| m.files().clone())
            .unwrap_or_default();
        files.insert(root.clone(), text.as_bytes().to_vec());
        Package { root, files }
    }
}

impl Workspace {
    pub(crate) fn open(&mut self, cx: &mut Context<Self>) {
        self.pick_project(None, cx);
    }

    pub(crate) fn open_project(&mut self, cx: &mut Context<Self>) {
        self.open(cx);
    }

    pub(crate) fn share_project(&mut self, cx: &mut Context<Self>) {
        if let Err(e) = self.download_project(cx) {
            self.error = Some(e.to_string());
            cx.notify();
        }
    }

    pub(crate) fn browser_action(
        &mut self,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            Action::Folder | Action::Restore => self.pick_project(Some(action), cx),
            Action::Store => self.save_offline(window, cx),
            Action::Edit => self.edit_file(window, cx),
            Action::Replay => self.replay(cx),
            Action::Typeset => self.typeset(cx),
            Action::Compare => self.compare(cx),
        }
    }

    fn compare(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let result = compare_versions().await;
            let _ = this.update(cx, |app, cx| {
                match result {
                    Ok(true) => app.status = "Merged project download requested".into(),
                    Ok(false) => return,
                    Err(e) => app.error = Some(e.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn pick_project(&mut self, action: Option<Action>, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let result = if action == Some(Action::Restore) {
                restore().await
            } else {
                pick(
                    action == Some(Action::Folder),
                    MAX_SOURCE,
                    MAX_PACKAGE,
                    MAX_PACKAGE_BYTES,
                    MAX_PACKAGE_FILES,
                )
                .await
            };
            let opened = match result {
                Ok(value) if value.is_null() => return,
                Ok(value) => Opened::parse(value).map_err(|e| e.to_string()),
                Err(e) => Err(message(e)),
            };
            match opened {
                Ok(doc) => {
                    let _ = this.update(cx, |_, cx| cx.emit(TabRequest::Import(doc)));
                }
                Err(e) => {
                    let _ = rejected(&e).await;
                }
            }
        })
        .detach();
    }

    fn edit_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entries = companions(self.project.mount.as_ref());
        let revision = self.revision;
        cx.spawn_in(window, async move |this, cx| {
            let result = edit(entries).await;
            let _ = this.update_in(cx, |app, _, cx| {
                let changed = match result {
                    Ok(value) if value.is_null() => return,
                    Ok(_) if app.revision != revision => {
                        Err("Document changed. Reopen the project file.".into())
                    }
                    Ok(value) => files(value),
                    Err(e) => Err(message(e)),
                };
                let result = changed.and_then(|mut files| {
                    let root = app.name();
                    files.insert(
                        root.clone(),
                        app.editor.read(cx).text().to_string().into_bytes(),
                    );
                    let mut package = Package { root, files };
                    package.validate().map_err(|e| e.to_string())?;
                    package.files.remove(&package.root);
                    Ok(package)
                });
                match result {
                    Ok(package) => {
                        app.project.mount = Some(Mount::new(package.files));
                        app.project.changed = true;
                        app.path = Some(app.project.base().join(package.root));
                        app.preview_floor = app.revision + 1;
                        app.editor.update(cx, |_, cx| cx.emit(InputEvent::Change));
                    }
                    Err(e) => {
                        app.error = Some(e);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    // A fresh compilation discovers the files this revision actually used.
    // Recovery copies keep all selected files, but handoff never sends those
    // extra files, previous drafts or editor settings.
    fn download_project(&mut self, cx: &mut Context<Self>) -> notum_svg::Result<()> {
        if self.mapped_revision != Some(self.revision) || self.pages.is_empty() {
            return Err("Wait for a valid preview before sharing a project".into());
        }
        let text = self.editor.read(cx).text().to_string();
        let base = self.project.base();
        let root = base.join(self.name());
        let bytes = notum_svg::pack_project(&root, &text)?;
        let files = Package::decode(&bytes)?.files;
        let mut included = vec![self.name()];
        let mut omitted = Vec::new();
        if let Some(mount) = &self.project.mount {
            for name in mount.files().keys() {
                if files.contains_key(name) {
                    included.push(name.clone());
                } else {
                    omitted.push(name.clone());
                }
            }
        }
        let filename = Path::new(&self.name())
            .with_extension("notum-project")
            .to_string_lossy()
            .into_owned();
        let revision = self.revision;
        cx.spawn(async move |this, cx| {
            let result = share(
                &filename,
                included.join("\n"),
                omitted.join("\n"),
                Uint8Array::from(bytes.as_slice()),
            )
            .await;
            let _ = this.update(cx, |app, cx| {
                if app.revision != revision {
                    return;
                }
                match result {
                    Ok(v) if v.is_truthy() => app.status = "Project download requested".into(),
                    Ok(_) => return,
                    Err(e) => app.error = Some(message(e)),
                }
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }

    pub(crate) fn schedule_recovery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.project.copy.is_undefined() || self.writing {
            return;
        }
        let revision = self.revision;
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(450))
                .await;
            let _ = this.update_in(cx, |app, w, cx| {
                if app.revision == revision && app.dirty {
                    app.save_offline(w, cx);
                }
            });
        })
        .detach();
    }

    fn save_offline(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.writing {
            return;
        }
        let text = self.editor.read(cx).text().to_string();
        let root = self.name();
        if text.len() > MAX_SOURCE
            || self
                .project
                .mount
                .as_ref()
                .is_some_and(|m| !fits(&text, m.files()))
        {
            self.error = Some("Offline draft exceeds the source or project size limit".into());
            cx.notify();
            return;
        }
        let copy = self.project.copy.clone();
        // Keep ordinary keystrokes independent of artwork size.
        let payload = if copy.is_undefined() || self.project.changed {
            match self.project.package(root.clone(), &text).encode() {
                Ok(bytes) => Uint8Array::from(bytes.as_slice()).into(),
                Err(e) => {
                    self.error = Some(e.to_string());
                    cx.notify();
                    return;
                }
            }
        } else {
            JsValue::UNDEFINED
        };
        self.writing = true;
        let base = self.project.base().to_owned();
        self.status = "Saving offline…".into();
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = store(copy, &root, &text, payload).await;
            let _ = this.update_in(cx, |app, w, cx| {
                app.writing = false;
                match result {
                    Ok(value) => {
                        app.project.copy = value;
                        app.saved = text;
                        app.project.changed = app.project.base() != base;
                        app.update_dirty(w, cx);
                        if app.dirty {
                            app.schedule_recovery(w, cx);
                        } else {
                            app.status = "Saved offline".into();
                        }
                    }
                    Err(e) => app.error = Some(message(e)),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

// Each choice is bound to a specific path in the three immutable inputs.
// No writes to the open document, original files or saved offline heads.
async fn compare_versions() -> notum_svg::Result<bool> {
    let versions = versions(MAX_PACKAGE).await.map_err(message)?;
    if versions.is_null() {
        return Ok(false);
    }
    let versions = versions
        .dyn_into::<Array>()
        .map_err(|_| "Invalid versions")?;
    let read = |i| {
        versions
            .get(i)
            .dyn_into::<Uint8Array>()
            .ok()
            .filter(|bytes| bytes.length() as usize <= MAX_PACKAGE)
            .map(|bytes| bytes.to_vec())
            .ok_or("Invalid project version")
    };
    let review = notum_publish::Review::new(&read(0)?, &read(1)?, &read(2)?)?;
    drop(versions);
    let paths = Array::new();
    for (path, change) in review.changes() {
        if *change == notum_publish::Change::Conflict {
            paths.push(&path.into());
        }
    }
    let choices = resolve(review.summary(), paths).await.map_err(message)?;
    if choices.is_null() {
        return Ok(false);
    }
    let picked: BTreeMap<String, bool> =
        serde_json::from_str(&choices.as_string().ok_or("Missing choices")?)?;
    let output = review.resolve_files(|path| picked.get(path).copied())?;
    download("merged.notum-project", &output).map_err(message)?;
    Ok(true)
}
