//! One native window owns independent document workspaces. Only the selected
//! workspace participates in layout and receives keyboard events.
use super::*;
use gpui_kit::component::Icon;

pub(super) enum TabRequest {
    #[cfg(target_family = "wasm")]
    Import(browser::Opened),
    #[cfg(not(target_family = "wasm"))]
    Open(PathBuf),
    #[cfg(not(target_family = "wasm"))]
    Recovered(PathBuf, String),
    New(usize),
    Activate(EntityId),
    Close(EntityId),
    Cycle(bool),
    #[cfg(not(target_family = "wasm"))]
    Saved,
}
impl EventEmitter<TabRequest> for Workspace {}

pub(super) struct Tabs {
    pub(super) documents: Vec<Entity<Workspace>>,
    active: usize,
    pub(super) scroll: ScrollHandle,
    // One prompt at a time. Menu shortcuts still arrive while it is open.
    closing: bool,
    _keys: Subscription,
}

/// The window that must agree before the application quits.
#[derive(Clone)]
struct Front(AnyWindowHandle, WeakEntity<Tabs>);
impl Global for Front {}

pub(super) fn quit(cx: &mut App) {
    if let Some(Front(window, tabs)) = cx.try_global::<Front>().cloned() {
        let _ = window.update(cx, |_, w, cx| {
            // Unsaved work prompts in the window, so bring it out of the Dock.
            w.activate_window();
            let _ = tabs.update(cx, |tabs, cx| {
                if tabs.confirm_close(None, w, cx) {
                    tabs.close(None, w, cx);
                }
            });
        });
    }
    // Closing the last window quits. Never quit around a window that refused.
    if cx.windows().is_empty() {
        cx.quit();
    }
}

impl Tabs {
    pub(super) fn new(
        path: Option<PathBuf>,
        source: String,
        template: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        #[cfg(target_family = "wasm")]
        {
            browser::enable_pinch(window, cx);
            browser::enable_file_imports(window, cx);
        }
        let target = cx.weak_entity();
        let handle = window.window_handle();
        // Snippet navigation must run before Kit's Tab indentation. One
        // interceptor per window keeps the input cost independent of tab count.
        let keys = cx.intercept_keystrokes(move |e, w, cx| {
            if w.window_handle() != handle {
                return;
            }
            let Some(tabs) = target.upgrade() else { return };
            let doc = tabs.read(cx).current();
            let recording = doc.read(cx).shortcuts.recording.get().is_some();
            if recording
                || matches!(
                    e.keystroke.key.as_str(),
                    "tab" | "escape" | "up" | "down" | "enter"
                )
            {
                doc.clone().update(cx, |app, cx| {
                    if recording {
                        app.record_shortcut(e, w, cx)
                    } else {
                        app.handle_key(e, w, cx)
                    }
                });
            }
        });
        cx.set_global(Front(handle, cx.weak_entity()));
        let target = cx.weak_entity();
        window.on_window_should_close(cx, move |w, cx| {
            target
                .update(cx, |tabs, cx| tabs.confirm_close(None, w, cx))
                .unwrap_or(true)
        });
        let mut tabs = Self {
            documents: vec![],
            active: 0,
            scroll: ScrollHandle::new(),
            closing: false,
            _keys: keys,
        };
        tabs.add(
            path,
            source,
            template,
            window,
            cx,
            #[cfg(target_family = "wasm")]
            Default::default(),
        );
        tabs
    }

    pub(super) fn current(&self) -> &Entity<Workspace> {
        &self.documents[self.active]
    }

    fn index(&self, id: EntityId) -> Option<usize> {
        self.documents.iter().position(|d| d.entity_id() == id)
    }

    fn add(
        &mut self,
        path: Option<PathBuf>,
        text: String,
        template: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
        #[cfg(target_family = "wasm")] project: browser::Project,
    ) {
        let parent = cx.weak_entity();
        let template = ui::TEMPLATES[template];
        let mut name = template.filename.to_owned();
        if path.is_none() {
            let (stem, ext) = template
                .filename
                .rsplit_once('.')
                .expect("template extension");
            let mut number = 2;
            while self.documents.iter().any(|doc| doc.read(cx).name() == name) {
                name = format!("{stem} {number}.{ext}");
                number += 1;
            }
        }
        let doc = cx.new(|cx| {
            let app = Workspace::new(
                parent,
                path,
                name,
                text,
                w,
                cx,
                #[cfg(target_family = "wasm")]
                project,
            );
            if app.path.is_none()
                && let Some(title) = template.placeholder
                && let Some(at) = app.saved.find(title)
            {
                app.editor
                    .update(cx, |ed, cx| ed.set_selected_range(at..at + title.len(), cx));
            }
            app
        });
        cx.subscribe_in(&doc, w, Self::request).detach();
        self.documents.push(doc);
        self.activate(self.documents.len() - 1, true, w, cx);
    }

    fn request(
        &mut self,
        _: &Entity<Workspace>,
        request: &TabRequest,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match request {
            TabRequest::New(n) => {
                let template = ui::TEMPLATES[*n];
                if template.example
                    && let Some(i) = self.documents.iter().position(|doc| {
                        let app = doc.read(cx);
                        if *n == ui::DOCUMENTATION {
                            // The bundled tab can have a numbered name after a filename collision.
                            app.path
                                .as_deref()
                                .is_some_and(|p| p.ends_with("docs/documentation.notum"))
                                || (app.path.is_none() || app.name() == template.filename)
                                    && app.saved == template.source
                        } else {
                            app.path.is_none() && app.untitled == template.filename
                        }
                    })
                {
                    self.activate(i, false, w, cx);
                } else {
                    self.add(
                        None,
                        template.source.to_owned(),
                        *n,
                        w,
                        cx,
                        #[cfg(target_family = "wasm")]
                        Default::default(),
                    );
                }
            }
            #[cfg(target_family = "wasm")]
            TabRequest::Import(doc) => self.add(
                Some(doc.path.clone()),
                doc.text.clone(),
                0,
                w,
                cx,
                doc.project.clone(),
            ),
            #[cfg(not(target_family = "wasm"))]
            TabRequest::Open(path) => self.open(path.clone(), w, cx),
            #[cfg(not(target_family = "wasm"))]
            TabRequest::Recovered(path, text) => {
                let template = match notum_assets::SourceKind::for_path(path) {
                    Some(notum_assets::SourceKind::Markdown) => ui::MARKDOWN,
                    _ => ui::BLANK,
                };
                self.add(None, text.clone(), template, w, cx);
                self.current().update(cx, |app, cx| {
                    app.saved.clear();
                    app.dirty = true;
                    app.status = "Recovered copy · Save As to keep it".into();
                    cx.notify();
                });
                self.refresh(w, cx);
            }
            TabRequest::Activate(id) => {
                if let Some(i) = self.index(*id) {
                    self.activate(i, false, w, cx);
                }
            }
            TabRequest::Cycle(previous) => {
                let n = self.documents.len();
                let next = (self.active + if *previous { n - 1 } else { 1 }) % n;
                self.activate(next, false, w, cx);
            }
            TabRequest::Close(id) => {
                if self.confirm_close(Some(*id), w, cx) {
                    self.close(Some(*id), w, cx);
                }
            }
            #[cfg(not(target_family = "wasm"))]
            TabRequest::Saved => self.refresh(w, cx),
        }
    }

    #[cfg(not(target_family = "wasm"))]
    fn existing(&self, path: &Path, cx: &App) -> Option<usize> {
        self.documents
            .iter()
            .position(|d| d.read(cx).path.as_deref() == Some(path))
    }

    #[cfg(not(target_family = "wasm"))]
    pub(super) fn open(&mut self, path: PathBuf, w: &mut Window, cx: &mut Context<Self>) {
        let path = std::path::absolute(&path).unwrap_or(path);
        if let Some(i) = self.existing(&path, cx) {
            self.activate(i, false, w, cx);
            return;
        }
        cx.spawn_in(w, async move |tabs, cx| {
            let result = cx
                .background_spawn(async move {
                    match notum_assets::source(&path) {
                        Ok(text) => Ok((path, text)),
                        Err(e) => {
                            let gone = matches!(path.try_exists(), Ok(false));
                            Err((e.to_string(), gone.then_some(path)))
                        }
                    }
                })
                .await;
            let _ = tabs.update_in(cx, |tabs, w, cx| match result {
                Ok((path, text)) => {
                    // Multiple clicks can finish the same read before the first
                    // one has been presented. Never replace an open buffer.
                    if let Some(i) = tabs.existing(&path, cx) {
                        tabs.activate(i, false, w, cx);
                    } else {
                        preferences::remember(path.clone(), cx);
                        tabs.add(Some(path), text, 3, w, cx);
                    }
                }
                Err((message, gone)) => {
                    // Recent files outlive the session, so some will have moved.
                    let message = gone.map_or(message, |path| {
                        preferences::forget(&path, cx);
                        format!("Could not find {}", path.display())
                    });
                    tabs.current().update(cx, |app, cx| {
                        app.recent = preferences::recent(cx);
                        app.error = Some(message);
                        cx.notify();
                    })
                }
            });
        })
        .detach();
    }

    fn activate(&mut self, i: usize, new: bool, w: &mut Window, cx: &mut Context<Self>) {
        if i != self.active {
            let next = self.documents[i].clone();
            self.current().update(cx, |old, cx| {
                old.preview
                    .update(cx, |preview, cx| preview.set_obscured(true, cx));
                old.palette = None;
                old.shortcuts.cancel();
                next.update(cx, |app, cx| {
                    old.sidebar.transfer(&mut app.sidebar, cx);
                    app.font_size = old.font_size;
                    app.word_count = old.word_count;
                    app.compile_delay = old.compile_delay;
                    if app.hover_help != old.hover_help {
                        app.hover_help = old.hover_help;
                        syntax::set_hover(&app.editor, app.hover_help, &app.revisions, cx);
                    }
                    if new {
                        app.mode = old.mode;
                        app.linked_scroll = old.linked_scroll;
                        let format = old.preview.read(cx).format();
                        app.preview.update(cx, |p, cx| p.set_format(format, cx));
                    }
                });
            });
            self.active = i;
        }
        let app = self.current().read(cx);
        if app.mode == Mode::Read || app.sidebar.settings_open() {
            app.focus.clone().focus(w, cx);
        } else {
            cx.focus_view(&app.editor.clone(), w);
        }
        self.refresh(w, cx);
    }

    fn refresh(&self, w: &mut Window, cx: &mut Context<Self>) {
        let current = self.current();
        w.set_window_title(&current.read(cx).name());
        files::set_edited(w, self.documents.iter().any(|doc| doc.read(cx).dirty));
        self.scroll.scroll_to_item(self.active);
        current.update(cx, |_app, cx| {
            #[cfg(not(target_family = "wasm"))]
            {
                _app.recent = preferences::recent(cx);
            }
            cx.notify();
        });
        cx.notify();
    }

    // A native close applies to all tabs. A tab close applies only to its
    // original entity, even if focus changes while the sheet is visible.
    fn confirm_close(
        &mut self,
        target: Option<EntityId>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // The browser owns the sole top-level window.
        if cfg!(target_family = "wasm") && (target.is_none() || self.documents.len() == 1) {
            return false;
        }
        if self.closing {
            return false;
        }
        let mut snapshot = vec![];
        let mut unsaved = vec![];
        let mut names = vec![];
        for doc in &self.documents {
            if target.is_some_and(|id| id != doc.entity_id()) {
                continue;
            }
            let app = doc.read(cx);
            if app.writing || app.exporting {
                return false;
            }
            snapshot.push((doc.entity_id(), app.revision));
            if app.dirty {
                unsaved.push(doc.clone());
                names.push(app.name());
            }
        }
        if unsaved.is_empty() {
            return true;
        }
        let (title, detail, save, discard) = match names.as_slice() {
            [name] => (
                format!("Save changes to “{name}”?"),
                "Your changes will be lost if you don’t save them.".to_owned(),
                "Save",
                "Don’t Save",
            ),
            _ => (
                format!("Save changes to {} documents?", names.len()),
                names.join("\n"),
                "Save All",
                "Discard All",
            ),
        };
        let choice = w.prompt(
            PromptLevel::Warning,
            &title,
            Some(&detail),
            &[
                PromptButton::ok(save),
                PromptButton::new(discard),
                PromptButton::cancel("Cancel"),
            ],
            cx,
        );
        self.closing = true;
        cx.spawn_in(w, async move |this, cx| {
            let choice = choice.await;
            let _ = this.update(cx, |tabs, _| tabs.closing = false);
            match choice {
                Ok(0) => {
                    for doc in unsaved {
                        // Show each document, so its file dialog and any error have context.
                        let shown = this.update_in(cx, |tabs, w, cx| {
                            let i = tabs.index(doc.entity_id())?;
                            tabs.activate(i, false, w, cx);
                            Some(())
                        });
                        if !matches!(shown, Ok(Some(()))) {
                            return;
                        }
                        // Saving reads the tab list, so release it first.
                        let saved =
                            cx.update(|w, cx| doc.update(cx, |app, cx| app.save(false, w, cx)));
                        let Ok(saved) = saved else { return };
                        if !saved.await {
                            return;
                        }
                    }
                    let _ = this.update_in(cx, |tabs, w, cx| {
                        // Text can change while a file dialog is open. Ask again.
                        if tabs.confirm_close(target, w, cx) {
                            tabs.close(target, w, cx);
                        }
                    });
                }
                Ok(1) => {
                    let _ = this.update_in(cx, |tabs, w, cx| {
                        if (target.is_some() || snapshot.len() == tabs.documents.len())
                            && snapshot.iter().all(|(id, revision)| {
                                tabs.index(*id).is_some_and(|i| {
                                    let app = tabs.documents[i].read(cx);
                                    app.revision == *revision && !app.writing && !app.exporting
                                })
                            })
                        {
                            tabs.close(target, w, cx);
                        }
                    });
                }
                _ => {}
            }
        })
        .detach();
        false
    }

    fn close(&mut self, target: Option<EntityId>, w: &mut Window, cx: &mut Context<Self>) {
        #[cfg(not(target_family = "wasm"))]
        for doc in &self.documents {
            if target.is_none_or(|id| id == doc.entity_id()) {
                doc.update(cx, |app, _| app.draft.discard());
            }
        }
        let Some(id) = target else {
            w.remove_window();
            return;
        };
        let Some(i) = self.index(id) else { return };
        if self.documents.len() == 1 {
            w.remove_window();
            return;
        }
        if i == self.active {
            let next = if i + 1 < self.documents.len() {
                i + 1
            } else {
                i - 1
            };
            self.activate(next, false, w, cx);
        }
        self.documents.remove(i);
        if i < self.active {
            self.active -= 1;
        }
        self.refresh(w, cx);
    }
}

impl Render for Tabs {
    fn render(&mut self, _: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(not(target_family = "wasm"))]
        return div()
            .size_full()
            .relative()
            .on_drop(_cx.listener(|tabs, paths: &ExternalPaths, window, cx| {
                for path in paths.paths() {
                    tabs.open(path.clone(), window, cx);
                }
            }))
            .child(self.current().clone())
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .drag_over::<ExternalPaths>(|style, _, _, _| {
                        style.border_2().border_color(rgb(color::ACCENT))
                    }),
            );
        #[cfg(target_family = "wasm")]
        self.current().clone()
    }
}

impl Workspace {
    pub(super) fn tab_strip(&self, density: ui::Density, cx: &Context<Self>) -> Option<AnyElement> {
        let owner = self.tabs.upgrade()?;
        let tabs = owner.read(cx);
        if tabs.documents.len() < 2 {
            return None;
        }
        Some(
            ui::tab_strip(&tabs.scroll, density)
                .children(tabs.documents.iter().map(|doc| {
                    let id = doc.entity_id();
                    let selected = id == cx.entity_id();
                    let app = if selected { self } else { doc.read(cx) };
                    let name = app.name();
                    let hint = app
                        .path
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| name.clone());
                    ui::tab(("tab", id.as_u64()), name, selected, app.dirty)
                        .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                        .on_click(cx.listener(move |_, _, _, cx| cx.emit(TabRequest::Activate(id))))
                        .child(
                            ui::inline_button(("close-tab", id.as_u64()), "Close tab")
                                .when(density == ui::Density::Touch, |b| {
                                    b.size(px(density.height()))
                                })
                                .child(Icon::new(IconName::Close).xsmall())
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.stop_propagation();
                                    cx.emit(TabRequest::Close(id));
                                })),
                        )
                }))
                .into_any_element(),
        )
    }
}
