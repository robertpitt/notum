//! One native window owns independent document workspaces. Only the selected
//! workspace participates in layout and receives keyboard events.
use super::*;
use gpui_kit::component::{Icon, tooltip::Tooltip};

pub(super) enum TabRequest {
    Open(PathBuf),
    New(usize),
    Activate(EntityId),
    Close(EntityId),
    Cycle(bool),
    Saved,
}
impl EventEmitter<TabRequest> for Workspace {}

pub(super) struct Tabs {
    pub(super) documents: Vec<Entity<Workspace>>,
    active: usize,
    pub(super) scroll: ScrollHandle,
    _keys: Subscription,
}

pub(super) const MARKDOWN: usize = 6;
const NAMES: [&str; 7] = [
    "untitled",
    "article",
    "paper",
    "kitchen-sync",
    "fold",
    "graphics",
    "untitled",
];

impl Tabs {
    pub(super) fn new(
        path: Option<PathBuf>,
        source: String,
        template: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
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
            _keys: keys,
        };
        tabs.add(path, source, template, window, cx);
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
    ) {
        let parent = cx.weak_entity();
        let ext = if template == MARKDOWN { "md" } else { "notum" };
        let mut name = format!("{}.{ext}", NAMES[template]);
        if path.is_none() {
            let mut number = 2;
            while self.documents.iter().any(|doc| doc.read(cx).name() == name) {
                name = format!("{} {number}.{ext}", NAMES[template]);
                number += 1;
            }
        }
        let doc = cx.new(|cx| {
            let app = Workspace::new(parent, path, name, text, w, cx);
            if app.path.is_none()
                && let Some(title) = match template {
                    1 => Some("Article title"),
                    2 => Some("Research title"),
                    _ => None,
                }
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
                use notum_ide::authoring::{ARTICLE, PAPER_TEMPLATE};
                let examples = [
                    "",
                    ARTICLE,
                    PAPER_TEMPLATE,
                    EXAMPLE,
                    include_str!("../../../examples/fold.notum"),
                    include_str!("../../../examples/graphics.notum"),
                    "",
                ];
                if (3..=5).contains(n)
                    && let Some(i) = self.documents.iter().position(|doc| {
                        let app = doc.read(cx);
                        app.path.is_none() && app.untitled == format!("{}.notum", NAMES[*n])
                    })
                {
                    self.activate(i, false, w, cx);
                } else {
                    self.add(None, examples[*n].to_owned(), *n, w, cx);
                }
            }
            TabRequest::Open(path) => self.open(path.clone(), w, cx),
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
            TabRequest::Saved => self.refresh(w, cx),
        }
    }

    fn existing(&self, path: &Path, cx: &App) -> Option<usize> {
        self.documents
            .iter()
            .position(|d| d.read(cx).path.as_deref() == Some(path))
    }

    fn open(&mut self, path: PathBuf, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(i) = self.existing(&path, cx) {
            self.activate(i, false, w, cx);
            return;
        }
        cx.spawn_in(w, async move |tabs, cx| {
            let result = cx
                .background_spawn(async move {
                    let text = notum_assets::source(&path).map_err(|e| e.to_string())?;
                    Ok::<_, String>((path, text))
                })
                .await;
            let _ = tabs.update_in(cx, |tabs, w, cx| match result {
                Ok((path, text)) => {
                    // Multiple clicks can finish the same read before the first
                    // one has been presented. Never replace an open buffer.
                    if let Some(i) = tabs.existing(&path, cx) {
                        tabs.activate(i, false, w, cx);
                    } else {
                        files::remember(path.clone(), cx);
                        tabs.add(Some(path), text, 3, w, cx);
                    }
                }
                Err(message) => tabs.current().update(cx, |app, cx| {
                    app.error = Some(message);
                    cx.notify();
                }),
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
                        syntax::set_hover(&app.editor, app.hover_help, cx);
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
        w.set_window_edited(self.documents.iter().any(|doc| doc.read(cx).dirty));
        self.scroll.scroll_to_item(self.active);
        current.update(cx, |app, cx| {
            app.recent = cx.default_global::<files::Recent>().0.clone();
            cx.notify();
        });
        cx.notify();
    }

    // A native close applies to all tabs. A tab close applies only to its
    // original entity, even if focus changes while the sheet is visible.
    fn confirm_close(
        &self,
        target: Option<EntityId>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut snapshot = vec![];
        let mut unsaved = vec![];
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
                unsaved.push(app.name());
            }
        }
        if unsaved.is_empty() {
            return true;
        }
        let choice = w.prompt(
            PromptLevel::Warning,
            "Discard unsaved changes?",
            Some(&unsaved.join("\n")),
            &["Cancel", "Discard"],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            if choice.await == Ok(1) {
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
        })
        .detach();
        false
    }

    fn close(&mut self, target: Option<EntityId>, w: &mut Window, cx: &mut Context<Self>) {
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
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.current().clone()
    }
}

impl Workspace {
    pub(super) fn tab_strip(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let owner = self.tabs.upgrade()?;
        let tabs = owner.read(cx);
        if tabs.documents.len() < 2 {
            return None;
        }
        Some(
            div()
                .id("document-tabs")
                .flex_shrink_0()
                .h(px(29.))
                .w_full()
                .flex()
                .overflow_x_scroll()
                .track_scroll(&tabs.scroll)
                .bg(rgb(0xf4f4f9))
                .border_b_1()
                .border_color(rgb(0xdadbe5))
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
                    div()
                        .id(("tab", id.as_u64()))
                        .flex()
                        .items_center()
                        .h_full()
                        .flex_shrink_0()
                        .max_w(px(190.))
                        .min_w(px(104.))
                        .pl_2()
                        .pr_1()
                        .gap_1()
                        .cursor_pointer()
                        .border_r_1()
                        .border_color(rgb(0xdfdfe9))
                        .when(selected, |el| {
                            el.bg(rgb(0xffffff))
                                .text_color(rgb(0x372a81))
                                .border_b_2()
                                .border_color(rgb(0x7661d3))
                        })
                        .when(!selected, |el| {
                            el.text_color(rgb(0x63647b))
                                .hover(|el| el.bg(rgb(0xebebf3)))
                        })
                        .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                        .on_click(cx.listener(move |_, _, _, cx| cx.emit(TabRequest::Activate(id))))
                        .when(app.dirty, |el| {
                            el.child(
                                div()
                                    .size(px(5.))
                                    .flex_shrink_0()
                                    .rounded_full()
                                    .bg(rgb(0x7757da)),
                            )
                        })
                        .child(div().min_w_0().flex_1().text_xs().truncate().child(name))
                        .child(
                            div()
                                .id(("close-tab", id.as_u64()))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(18.))
                                .rounded_sm()
                                .hover(|el| el.bg(rgb(0xdedeea)))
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
