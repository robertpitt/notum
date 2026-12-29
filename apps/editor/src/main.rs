#![forbid(unsafe_code)]

extern crate gpui_kit as gpui;
mod commands;
#[cfg(not(target_family = "wasm"))]
mod desktop;
mod document;
mod folding;
mod latex;
mod line_edit;
mod palette;
mod preferences;
#[cfg(not(target_family = "wasm"))]
mod publication;
mod responsive;
mod review;
mod shortcuts;
mod sidebar;
mod snippets;
mod sync;
mod tabs;
use commands::{Cmd, Panel};
use std::{collections::VecDeque, sync::Arc};
use tabs::{TabRequest, Tabs};
use web_time::Instant;

#[cfg(target_family = "wasm")]
mod browser;
mod files;
mod preview;
#[cfg(not(target_family = "wasm"))]
mod recovery;
#[cfg(not(target_family = "wasm"))]
mod reload;
#[cfg(not(target_family = "wasm"))]
mod smoke;
mod syntax;

use document::{Heading, Revision};
use gpui_kit::{
    component::{
        IconName, Sizable, Theme, ThemeMode, TitleBar, h_resizable,
        input::{
            EditorState, InputEvent, InputHitArea, RangeDecoration, RangeDecorationCollection,
            Rope, RopeExt,
        },
        resizable_panel,
        tooltip::Tooltip,
        v_resizable,
    },
    prelude::*,
    *,
};
use notum_session::SourceLocation;
use preview::{PageClick, Preview};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use notem_ui::{self as ui, Density::Compact, Mode, Tone, color};
#[cfg(any(not(target_family = "wasm"), test))]
const EXAMPLE: &str = ui::TEMPLATES[ui::KITCHEN_SYNC].source;

struct Workspace {
    editor: Entity<EditorState>,
    source_highlight: RangeDecorationCollection,
    focus: FocusHandle,
    preview: Entity<Preview>,
    minimap: Option<Entity<Preview>>,
    path: Option<PathBuf>,
    #[cfg(target_family = "wasm")]
    project: browser::Project,
    saved: String,
    dirty: bool,
    writing: bool,
    #[cfg(not(target_family = "wasm"))]
    draft: recovery::Draft,
    #[cfg(not(target_family = "wasm"))]
    disk_watch: Option<Task<()>>,
    mode: Mode,
    focused_reading: bool,
    sidebar: sidebar::Sidebar,
    sync: sync::ScrollSync,
    snippets: snippets::Snippets,
    shortcuts: shortcuts::Pane,
    palette: Option<palette::Palette>,
    latex: latex::Config,
    #[cfg(not(target_family = "wasm"))]
    publication: publication::Settings,
    review: Option<review::Review>,
    // Outlives the review during an edit, so the status bar does not blink.
    summary: review::Summary,
    analysis_job: Option<Task<()>>,
    problem_index: Option<usize>,
    pages: Vec<Arc<String>>,
    #[cfg(not(target_family = "wasm"))]
    parsed: Option<Arc<notum_document::ParsedPaper>>,
    revisions: document::Revisions,
    #[cfg(not(target_family = "wasm"))]
    recent: Vec<PathBuf>,
    exporting: bool,
    font_size: f32,
    word_count: bool,
    hover_help: bool,
    linked_scroll: bool,
    compile_delay: u64,
    last_build_ms: u128,
    frame_times: VecDeque<f64>,
    _toggle_read: Subscription,
    _cursor: Subscription,
    tabs: WeakEntity<Tabs>,
    untitled: String,
    headings: Vec<Heading>,
    rows: Vec<SourceLocation>,
    mapped_revision: Option<u64>,
    status: String,
    error: Option<String>,
    layout_error: Option<String>,
    revision: u64,
    // During a burst the worker may finish a valid intermediate revision.
    // Never display one from before a save, blank buffer or delayed edit.
    preview_floor: u64,
    submit: async_channel::Sender<Revision>,
    debounce: Option<Task<()>>,
    _change: Subscription,
    _page_click: Subscription,
}

impl Workspace {
    fn new(
        tabs: WeakEntity<Tabs>,
        path: Option<PathBuf>,
        untitled: String,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
        #[cfg(target_family = "wasm")] project: browser::Project,
    ) -> Self {
        let revisions = document::Revisions::default();
        revisions.set_kind(
            notum_svg::SourceKind::for_path(path.as_deref().unwrap_or(Path::new(&untitled)))
                .unwrap_or_default(),
        );
        let editor = cx.new(|cx| {
            let mut state = EditorState::new(window, cx)
                .language("notum")
                .soft_wrap(false)
                .line_number(true)
                .folding(true)
                .searchable(true)
                .replaceable(true)
                .default_value(text.clone());
            syntax::configure(&mut state, revisions.clone(), cx);
            state
        });
        let source_highlight = editor.update(cx, |editor, cx| {
            editor.create_range_decorations_collection(vec![], cx)
        });
        let preferences = preferences::current(cx);
        if !preferences.hover_help {
            syntax::set_hover(&editor, false, &revisions, cx);
        }
        let preview = cx.new(|cx| {
            let mut preview = Preview::new(cx);
            preview.set_format(preferences.format, cx);
            preview
        });
        let shortcuts = shortcuts::Pane::new(window, cx);
        cx.subscribe_in(
            &preview,
            window,
            |app: &mut Self, _, action: &ui::ReadingAction, w, cx| {
                app.run(&Cmd::Reading(*action), w, cx);
            },
        )
        .detach();
        let toggle_read = cx.subscribe_in(
            &preview,
            window,
            |app: &mut Self, _, _: &preview::ToggleRead, w, cx| {
                let mode = if app.mode == Mode::Read {
                    Mode::Split
                } else {
                    Mode::Read
                };
                app.set_mode(mode, w, cx);
            },
        );
        let sync = sync::ScrollSync::new(&editor, &preview, window, cx);
        let snippets = snippets::Snippets::new(&editor, revisions.clone(), window, cx);
        let mut last = 0;
        let cursor = cx.observe(&editor, move |_: &mut Self, state, cx| {
            let at = state.read(cx).cursor();
            if last != at {
                last = at;
                cx.notify();
            }
        });
        let page_click = cx.subscribe_in(
            &preview,
            window,
            |this: &mut Self, _, hit: &PageClick, window, cx| {
                let handled = this.snap_preview(hit, window, cx);
                if !handled && this.focused_reading {
                    this.focused_reading = false;
                    cx.notify();
                }
            },
        );
        let (submit, receive) = document::worker(revisions.clone());
        let change = cx.subscribe_in(
            &editor,
            window,
            |this: &mut Self, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    let began = Instant::now();
                    cx.on_next_frame(window, move |app, _, _| {
                        if app.frame_times.len() == 240 {
                            app.frame_times.pop_front();
                        }
                        app.frame_times
                            .push_back(began.elapsed().as_secs_f64() * 1000.);
                    });
                    if this.review.take().is_some() {
                        this.editor.update(cx, |editor, _| {
                            let text = editor.text().clone();
                            if let Some(set) = editor.diagnostics_mut() {
                                set.reset(&text);
                            }
                        });
                        this.refresh_palette(cx);
                    }
                    this.layout_error = None;
                    this.problem_index = None;
                    this.update_dirty(window, cx);
                    this.revision += 1;
                    if this.mapped_revision.take().is_some() {
                        this.source_highlight.clear(cx);
                        this.preview
                            .update(cx, |preview, cx| preview.clear_highlight(cx));
                        if let Some(map) = &this.minimap {
                            map.update(cx, |map, cx| map.clear_position(cx));
                        }
                    }
                    this.status = "Editing".into();
                    this.error = None;
                    #[cfg(target_family = "wasm")]
                    this.schedule_recovery(window, cx);
                    #[cfg(not(target_family = "wasm"))]
                    this.checkpoint(cx);
                    this.schedule(cx);
                    cx.notify();
                }
            },
        );
        cx.spawn(async move |this, cx| {
            while let Ok(build) = receive.recv().await {
                if this
                    .update(cx, |this, cx| {
                        if build.revision != this.revision {
                            // One serial worker produces revisions in order. During
                            // continuous typing show completed pages, but never
                            // publish stale errors, navigation or export data.
                            if build.revision >= this.preview_floor
                                && this.compile_delay == 0
                                && let Ok(doc) = build.result
                            {
                                this.show_preview(doc.pages, cx);
                            }
                            return;
                        }
                        match build.result {
                            Ok(doc) => {
                                this.status = format!(
                                    "{}   ·   {} ms",
                                    review::count(doc.pages.len(), "page"),
                                    doc.elapsed_ms
                                );
                                this.last_build_ms = doc.elapsed_ms;
                                this.pages = doc.pages.iter().map(|p| p.svg.clone()).collect();
                                #[cfg(not(target_family = "wasm"))]
                                {
                                    this.parsed = Some(doc.parsed.clone());
                                }
                                this.headings = doc.headings;
                                this.sync.replace(doc.markers);
                                this.rows = doc.rows;
                                this.mapped_revision = Some(build.revision);
                                this.show_preview(doc.pages, cx);
                                #[cfg(target_os = "macos")]
                                this.preview.update(cx, |view, cx| {
                                    view.set_article((doc.parsed, doc.base), cx)
                                });
                            }
                            Err(message) => {
                                this.status = "Preview paused".into();
                                this.preview.update(cx, |view, cx| {
                                    view.set_placeholder(
                                        "Fix the problems in the source to see a preview.",
                                        cx,
                                    )
                                });
                                this.layout_error = Some(message.clone());
                                this.error = Some(message);
                                this.report_layout_error(cx);
                            }
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let mut app = Self {
            editor,
            source_highlight,
            focus: cx.focus_handle(),
            preview,
            minimap: None,
            path,
            #[cfg(target_family = "wasm")]
            project,
            saved: text,
            dirty: false,
            writing: false,
            #[cfg(not(target_family = "wasm"))]
            draft: recovery::Draft::default(),
            #[cfg(not(target_family = "wasm"))]
            disk_watch: None,
            mode: Mode::Split,
            focused_reading: false,
            sidebar: sidebar::Sidebar::default(),
            sync,
            snippets,
            review: None,
            summary: Default::default(),
            shortcuts,
            palette: None,
            latex: latex::Config::default(),
            #[cfg(not(target_family = "wasm"))]
            publication: publication::Settings::default(),
            problem_index: None,
            analysis_job: None,
            pages: vec![],
            #[cfg(not(target_family = "wasm"))]
            parsed: None,
            revisions,
            #[cfg(not(target_family = "wasm"))]
            recent: preferences::recent(cx),
            exporting: false,
            font_size: preferences.font_size,
            word_count: preferences.word_count,
            hover_help: preferences.hover_help,
            linked_scroll: preferences.linked_scroll,
            compile_delay: preferences.compile_delay,
            last_build_ms: 0,
            frame_times: VecDeque::with_capacity(240),
            _toggle_read: toggle_read,
            _cursor: cursor,
            tabs,
            untitled,
            status: "Typesetting…".into(),
            error: None,
            layout_error: None,
            headings: vec![],
            rows: vec![],
            mapped_revision: None,
            revision: 0,
            preview_floor: 0,
            submit,
            debounce: None,
            _change: change,
            _page_click: page_click,
        };
        app.submit(cx);
        #[cfg(not(target_family = "wasm"))]
        app.watch_source(window, cx);
        app
    }

    fn source_path(&self) -> &Path {
        self.path
            .as_deref()
            .unwrap_or_else(|| Path::new(&self.untitled))
    }

    fn name(&self) -> String {
        self.path.as_ref().and_then(|p| p.file_name()).map_or_else(
            || self.untitled.clone(),
            |s| s.to_string_lossy().into_owned(),
        )
    }

    fn show_preview(&self, pages: Vec<document::Page>, cx: &mut Context<Self>) {
        if let Some(map) = &self.minimap {
            map.update(cx, |map, cx| map.replace(pages.clone(), cx));
        }
        self.preview.update(cx, |view, cx| {
            #[cfg(target_os = "macos")]
            {
                view.project_base = self
                    .source_path()
                    .parent()
                    .unwrap_or(Path::new("."))
                    .to_owned();
            }
            view.replace(pages, cx)
        });
    }

    fn schedule(&mut self, cx: &mut Context<Self>) {
        let delay = self.compile_delay;
        if delay == 0 {
            // Avoid even a zero-duration executor timer. The bounded compiler
            // queue already coalesces edits while the worker is busy.
            self.debounce = None;
            self.submit(cx);
            return;
        }
        self.preview_floor = self.revision;
        self.debounce = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(delay))
                .await;
            let _ = this.update(cx, |this, cx| {
                this.debounce = None;
                this.submit(cx);
            });
        }));
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        // Share a rope snapshot. The compiler thread flattens and parses it.
        let text = self.editor.read(cx).text().clone();
        let base = self
            .path
            .as_deref()
            .and_then(Path::parent)
            .unwrap_or(Path::new("."))
            .to_owned();
        let kind = notum_svg::SourceKind::for_path(self.source_path()).unwrap_or_default();
        self.revisions.set_kind(kind);
        self.snippets.set_base(base.clone(), kind);
        self.analyze(text.clone(), base.clone(), kind, cx);
        // The compiler rejects a manuscript without content. That is where
        // every new document starts, so wait for text instead of reporting it.
        if text.chars().all(char::is_whitespace) {
            self.preview_floor = self.revision;
            self.status = "Empty document".into();
            self.preview.update(cx, |view, cx| {
                view.set_placeholder("Start writing to see a preview.", cx)
            });
            cx.notify();
            return;
        }
        let job = Revision {
            #[cfg(target_family = "wasm")]
            mount: self.project.mount.clone(),
            kind,
            id: self.revision,
            text,
            base,
        };
        if self.submit.force_send(job).is_err() {
            self.error = Some("Preview worker stopped".into());
        }
    }

    fn source_click(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.modifiers.secondary(cx)
            && let Some(hit) = self.editor.read(cx).hit_test(event.position)
            && let InputHitArea::Text { offset, .. } = hit.area
        {
            self.definition(offset, window, cx);
            return;
        }
        if self.mode == Mode::Read
            || event.click_count != 1
            || event.modifiers != Modifiers::default()
        {
            return;
        }
        let editor = self.editor.read(cx);
        if editor.selected_range().is_empty()
            && let Some(hit) = editor.hit_test(event.position)
            && let InputHitArea::Text { offset, .. } = hit.area
            && offset == editor.cursor()
        {
            self.snap_source(offset, cx);
        }
    }

    fn snap_source(&mut self, byte: usize, cx: &mut Context<Self>) -> bool {
        if self.mapped_revision != Some(self.revision) {
            return false;
        }
        let Some(row) = document::at_byte(&self.rows, byte) else {
            return false;
        };
        self.source_highlight.clear(cx);
        if let Some(map) = &self.minimap {
            map.update(cx, |map, cx| map.reveal_miniature(row, cx));
        } else {
            self.preview
                .update(cx, |preview, cx| preview.reveal(row, cx));
        }
        true
    }

    fn snap_preview(
        &mut self,
        hit: &PageClick,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.mapped_revision != Some(self.revision) {
            return false;
        }
        if self.mode == Mode::Read {
            return self
                .preview
                .update(cx, |view, cx| view.follow_link(hit, cx));
        }
        let Some(row) = document::on_page(&self.rows, hit.page, hit.aspect, hit.x, hit.y) else {
            return false;
        };
        let byte = row.span.start;
        // Decorate rather than select the source. Typing after a jump must
        // never replace an entire paragraph or figure.
        self.source_highlight.set(
            vec![
                RangeDecoration::new(row.span.clone())
                    .with_color(rgba(color::HIGHLIGHT_RGBA).into()),
            ],
            cx,
        );
        self.minimap
            .as_ref()
            .unwrap_or(&self.preview)
            .update(cx, |preview, cx| preview.mark(row, cx));
        // Restore the source key context after clicking either paper view.
        cx.focus_view(&self.editor, window);
        self.editor.update(cx, |editor, cx| {
            let position = editor.text().offset_to_position(byte);
            editor.unfold_at(position, cx);
            editor.set_cursor_position(position, window, cx);
            sync::center_source(editor, byte, cx);
        });
        true
    }

    /// Zero restores the default size.
    fn step_text_size(&mut self, step: i32, cx: &mut Context<Self>) {
        let size = if step == 0 {
            preferences::Preferences::default().font_size
        } else {
            let range = preferences::TEXT_SIZE;
            (self.font_size + step as f32).clamp(*range.start(), *range.end())
        };
        self.font_size = size;
        preferences::change(cx, |p| p.font_size = size);
        cx.notify();
    }

    fn set_mode(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        self.mode = mode;
        self.focused_reading = false;
        if mode == Mode::Read {
            self.focus.focus(window, cx);
        } else {
            cx.focus_view(&self.editor, window);
        }
        cx.notify();
    }

    // The tab strip names each document once there is more than one.
    fn document_name(&self, cx: &Context<Self>) -> Option<impl IntoElement> {
        if self.tabs.upgrade()?.read(cx).documents.len() > 1 {
            return None;
        }
        let name = self.name();
        let mut tip = self
            .path
            .as_ref()
            .map_or_else(|| name.clone(), |path| path.display().to_string());
        if self.dirty {
            tip.push_str("   ·   Unsaved changes");
        }
        Some(
            ui::document_name(name, self.dirty)
                // Do not measure a long name as part of the title bar.
                .absolute()
                .top_0()
                .bottom_0()
                .left(px(10.))
                .right_0()
                .role(Role::Button)
                .aria_label("Documents")
                .child(ui::Icon::Chevron.sized(color::SUBTLE, 14.))
                .on_click(cx.listener(|app, _, w, cx| app.show_palette(Panel::Documents, w, cx)))
                .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx)),
        )
    }

    fn panel_button(
        &self,
        id: &'static str,
        label: &'static str,
        tip: &'static str,
        panel: Panel,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        ui::action(id, label, Tone::Plain, Compact)
            .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
            .on_click(cx.listener(move |app, _, w, cx| app.show_palette(panel, w, cx)))
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let layout = self.layout(window, cx);
        if layout.minimap.is_none() {
            self.minimap = None;
        }
        let settings = self.sidebar.settings_open();
        let obscure = settings
            || self.mode == Mode::Write
            || self.palette.is_some()
            || self.sidebar.drawer_open(&layout)
            || (self.sidebar.peeking() && self.mode == Mode::Read);
        // Long lines must remain readable without horizontal panning on
        // touch devices. Only change wrapping on a density transition so
        // ordinary resizes keep the selection and scroll position.
        let touch = layout.density == ui::Density::Touch;
        if self.preview.read(cx).touch != touch {
            self.editor
                .update(cx, |state, cx| state.set_soft_wrap(touch, window, cx));
        }
        self.focused_reading &= !obscure && self.can_focus_reading(cx);
        let focused = self.focused_reading;
        let reading = self.mode == Mode::Read;
        self.preview.update(cx, |view, cx| {
            if view.touch != touch || view.focused_reading != focused || view.reading != reading {
                view.reading = reading;
                view.focused_reading = focused;
                view.touch = touch;
                cx.notify();
            }
            view.set_obscured(obscure, cx);
        });
        let root = ui::workspace()
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::run));
        if settings {
            return root.child(self.settings_screen(&layout, cx));
        }
        if focused {
            let exit = div()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(color::SURFACE))
                .shadow_sm()
                .rounded_full()
                .child(self.reading_focus(layout.density, cx));
            return root
                .child(div().flex_1().min_h_0().child(self.preview.clone()))
                .child(div().absolute().top(px(10.)).right(px(12.)).child(exit));
        }
        let source = div()
            .size_full()
            .bg(rgb(color::SURFACE))
            .overflow_hidden()
            .key_context("NotumSource")
            .capture_any_mouse_down(cx.listener(Self::fold_click))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::source_click))
            .child(ui::kit::source_editor(
                &self.editor,
                if cfg!(target_family = "wasm") {
                    "Fira Mono"
                } else {
                    "Menlo"
                },
                self.font_size,
            ));
        let body = match self.mode {
            Mode::Write => div()
                .size_full()
                .flex()
                .child(div().flex_1().min_w_0().h_full().child(source))
                .when_some(layout.minimap, |body, rect| {
                    body.child(
                        div()
                            .w(px(rect.width))
                            .h_full()
                            .flex_shrink_0()
                            .border_l_1()
                            .border_color(rgb(color::RULE))
                            .child(self.write_minimap(window, cx)),
                    )
                })
                .into_any_element(),
            Mode::Split => {
                // Separate GPUI state IDs preserve each axis's drag position on rotation.
                let group = if layout.panes == ui::PaneLayout::Stacked {
                    v_resizable("source-preview-stacked")
                } else {
                    h_resizable("source-preview")
                };
                let pane =
                    || resizable_panel().size_range(px(layout.minimum_pane_extent())..Pixels::MAX);
                group
                    .child(pane().child(source))
                    .child(pane().child(self.preview.clone()))
                    .into_any_element()
            }
            Mode::Read => self.preview.clone().into_any_element(),
        };
        let side = layout.sidebar.map(|_| self.sidebar(cx));
        let overlay = self.sidebar_overlay(&layout, cx);
        root.when(touch, |root| root.child(self.touch_status(&layout, cx)))
            .child(self.header(&layout, cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .children(side)
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .h_full()
                            .flex()
                            .flex_col()
                            .children(self.tab_strip(layout.density, cx))
                            .child(div().flex_1().min_h_0().w_full().child(body)),
                    )
                    .children(overlay),
            )
            .when(layout.density == Compact, |root| {
                root.child(self.footer(&layout, cx))
            })
            .when(touch && self.mode != Mode::Read, |root| {
                root.child(self.touch_footer(&layout, cx))
            })
            .children(self.palette_view(&layout, cx))
    }
}

fn launch(
    path: Option<PathBuf>,
    source: String,
    template: usize,
    mode: Mode,
    #[cfg(not(target_family = "wasm"))] incoming: async_channel::Receiver<PathBuf>,
    cx: &mut App,
) {
    let path = path.map(|p| std::path::absolute(&p).unwrap_or(p));
    if let Some(path) = &path {
        preferences::remember(path.clone(), cx);
    }
    let bounds = Bounds::centered(None, size(px(1320.), px(880.)), cx);
    gpui_kit::open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(380.), px(320.))),
            ..TitleBar::window_options()
        },
        cx,
        move |window, cx| {
            cx.new(|cx| {
                let tabs = Tabs::new(path, source, template, window, cx);
                tabs.current()
                    .update(cx, |doc, cx| doc.set_mode(mode, window, cx));
                #[cfg(not(target_family = "wasm"))]
                desktop::listen(incoming, window, cx);
                tabs
            })
        },
    )
    .detach_and_log_err(cx);
    cx.activate(true);
}

#[cfg(target_family = "wasm")]
fn main() {
    if web_sys::window().is_some() {
        gpui_kit::platform::web_init();
        gpui_kit::platform::single_threaded_web()
            .with_assets(syntax::Assets)
            .run(|cx| {
                browser::fonts(cx);
                initialize(cx, true);
                Theme::global_mut(cx).font_family = "Noto Sans".into();
                Theme::global_mut(cx).mono_font_family = "Fira Mono".into();
                launch(
                    None,
                    ui::TEMPLATES[ui::DOCUMENTATION].source.to_owned(),
                    ui::DOCUMENTATION,
                    Mode::Split,
                    cx,
                );
            });
    }
}

#[cfg(not(target_family = "wasm"))]
fn main() -> notum_svg::Result<()> {
    let mut paths = Vec::new();
    let mut mode = None;
    let mut smoke = false;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        let requested = match arg.to_str() {
            Some("-h" | "--help") => {
                print!(
                    "Notum {}\n{}",
                    env!("CARGO_PKG_VERSION"),
                    include_str!("../../cli/src/help/editor.txt")
                );
                return Ok(());
            }
            Some("-V" | "--version") => {
                println!("notum {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            Some("--read") => Mode::Read,
            Some("--split") => Mode::Split,
            Some("--write") => Mode::Write,
            Some("-q" | "--quiet" | "-v" | "--verbose" | "--no-color") => continue,
            Some("--") => {
                paths.extend(args.map(PathBuf::from));
                break;
            }
            Some("--headless-smoke-test") if paths.is_empty() && args.len() == 0 => {
                return smoke::headless();
            }
            Some("--smoke-test") if paths.is_empty() && args.len() == 0 => {
                smoke = true;
                break;
            }
            _ if !arg.as_encoded_bytes().starts_with(b"-") => {
                paths.push(PathBuf::from(arg));
                continue;
            }
            _ => return Err("unexpected argument. Try 'notum editor --help'.".into()),
        };
        if mode.replace(requested).is_some() {
            return Err("choose one of --write, --split or --read".into());
        }
    }
    let mut paths = paths.into_iter();
    let path = paths.next();
    let mode = mode.unwrap_or(Mode::Split);
    let source = match path.as_ref() {
        _ if smoke => String::new(),
        Some(path) => notum_assets::source(path)?,
        None => ui::TEMPLATES[ui::DOCUMENTATION].source.to_owned(),
    };
    let app = gpui_kit::application().with_assets(syntax::Assets);
    let incoming = desktop::open_requests(&app, paths);
    app.run(move |cx| {
        initialize(cx, smoke);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        if smoke {
            smoke::start(cx);
        } else {
            launch(path, source, ui::DOCUMENTATION, mode, incoming, cx);
        }
    });
    Ok(())
}

fn initialize(cx: &mut App, in_memory: bool) {
    gpui_kit::init(cx);
    Theme::change(ThemeMode::Light, None, cx);
    if let Ok(fonts) = notum_fonts::bundled_fallbacks() {
        let _ = cx
            .text_system()
            .add_fonts(fonts.into_iter().map(std::borrow::Cow::Borrowed).collect());
    }
    syntax::install(cx);
    commands::install(cx);
    shortcuts::install(cx, in_memory);
    preferences::install(cx, in_memory);
}
