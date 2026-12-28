//! Notum's phone and tablet layout. GPUI owns the app, action panels and
//! paginated preview. The platform text view occupies the source pane only.

mod accessibility;
mod actions;
#[cfg(target_os = "android")]
mod bridge;
mod document;
mod edit;
mod host;
mod menu;
mod raster;
mod recovery;
mod toolbar;
mod transfer;
mod viewport;
mod workspace;

use actions::{Command, Panel};
use gpui::{
    ClickEvent, Context, Div, ObjectFit, PinchEvent, ScrollEvent, TouchPhase, Window, div, img,
    prelude::*, px, rgb,
};
use notem_ui::{Mode, Preferences, PreviewFormat, color};
use raster::Raster;
use toolbar::{BAR, STATUS};
use viewport::{PageRect, Viewport};
use workspace::{Save, Workspace};

#[derive(Clone, Copy, Default)]
struct Panes {
    editor_width: f32,
    editor_height: f32,
    left: f32,
    top: f32,
    width: f32,
    height: f32,
}

impl Panes {
    fn layout(mode: Mode, width: f32, height: f32, hinge: Option<[f32; 4]>, ratio: f32) -> Self {
        let available = (height - BAR * 2. - STATUS).max(0.);
        let mut p = Self {
            top: BAR + STATUS,
            width,
            height: available,
            ..Self::default()
        };
        if mode != Mode::Read {
            p.editor_width = width;
            p.editor_height = available;
        }
        if mode == Mode::Split {
            let bottom = height - BAR;
            if let Some([x, y, right, end]) = hinge
                && end - y > right - x
                && x >= 140.
                && width - right >= 140.
            {
                p.editor_width = x;
                p.left = right;
                p.width -= right;
            } else if let Some([x, y, right, end]) = hinge
                && right - x > end - y
                && y - p.top >= 72.
                && bottom - end >= 72.
            {
                p.editor_height = y - p.top;
                p.top = end;
                p.height = bottom - end;
            } else if width >= 600. || width > height {
                p.editor_width = (width * ratio).floor();
                p.left = p.editor_width;
                p.width -= p.left;
            } else {
                p.editor_height = (available * ratio).floor();
                p.top += p.editor_height;
                p.height -= p.editor_height;
            }
        }
        p
    }

    fn local(self, x: f32, y: f32) -> (f32, f32) {
        (x - self.left, y - self.top)
    }
}

pub struct Viewer {
    docs: Workspace,
    recovery: recovery::Recovery,
    hinge: Option<[f32; 4]>,
    access: accessibility::Controls,
    editor: edit::Editor,
    page_count: usize,
    error: Option<String>,
    notice: Option<String>,
    width: f32,
    panes: Panes,
    viewport: Viewport,
    raster: Raster,
    pinch: Option<(f32, f32)>,
    panel: Option<Panel>,
    menu_scroll: gpui::ScrollHandle,
    query: String,
    preferences: Preferences,
    pending: Option<Pending>,
}

enum Pending {
    Open,
    Save(Save, bool),
    Export(String, bool),
    Member(Save),
    Publication(Save, &'static str, String),
}

const FORMATS: [PreviewFormat; 4] = [
    PreviewFormat::Svg,
    PreviewFormat::Png,
    PreviewFormat::Pdf,
    PreviewFormat::Html,
];

fn load_preferences(json: &str) -> Preferences {
    // Allow the phone layout a little more time to coalesce soft-keyboard edits.
    serde_json::from_str(json)
        .map(|data| Preferences::parse(&data, &FORMATS))
        .unwrap_or(Preferences {
            font_size: 15.,
            linked_scroll: true,
            compile_delay: 120,
            ..Preferences::default()
        })
}

impl Viewer {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        host::listen(cx);
        let (recovery, docs, notice) = recovery::Recovery::start();
        let mut view = Self {
            editor: edit::Editor::default(),
            docs,
            recovery,
            hinge: None,
            access: accessibility::Controls::default(),
            page_count: 0,
            error: None,
            notice,
            width: window.viewport_size().width.into(),
            panes: Panes::default(),
            viewport: Viewport::default(),
            raster: Raster::start(cx),
            pinch: None,
            panel: None,
            menu_scroll: gpui::ScrollHandle::new(),
            query: String::new(),
            preferences: load_preferences(&host::settings()),
            pending: None,
        };
        view.raster.set_format(view.preferences.format);
        view.raster.set_delay(view.preferences.compile_delay);
        view.activate();
        view
    }

    fn minimap(&self) -> bool {
        self.mode() == Mode::Write
            && self.width >= 600.
            && self.preferences.format != PreviewFormat::Html
    }

    fn mode(&self) -> Mode {
        self.docs.current().mode
    }

    fn activate(&mut self) {
        self.page_count = 0;
        self.error = None;
        self.pinch = None;
        self.viewport.set_pages([]);
        let doc = self.docs.current();
        self.editor = edit::Editor::default();
        host::set_source(&doc.source, doc.id, doc.cursor);
        self.raster
            .compile_for((*doc.source).clone(), &doc.name, true, doc.project_uri());
        if let Some(state) = doc.view {
            self.raster.restore_on_open(state);
        }
    }

    fn remember_view(&mut self) {
        if self.mode() != Mode::Write
            && self.preferences.format != PreviewFormat::Html
            && let Some(state) = self.viewport.snapshot()
        {
            self.docs.current_mut().view = Some(state);
        }
    }

    fn checkpoint(&mut self, immediate: bool) {
        self.remember_view();
        self.recovery.queue(&self.docs, immediate);
    }

    fn zoom_center(&mut self, factor: f32) {
        self.viewport
            .zoom_at(factor, self.panes.width * 0.5, self.panes.height / 3.);
    }

    fn reveal_source(&mut self, byte: usize) {
        if let Some(row) = notem_ui::at_byte(self.raster.rows(), byte) {
            self.viewport
                .reveal(row.page.saturating_sub(1), row.y as f32);
        }
    }

    fn byte_at(&self, x: f32, y: f32) -> Option<usize> {
        let page = self
            .viewport
            .visible_pages()
            .find(|page| y >= page.y && y <= page.y + page.height)?;
        let x = (x - page.x) / page.width;
        let y = (y - page.y) / page.height;
        notem_ui::on_page(
            self.raster.rows(),
            page.index + 1,
            (page.width / page.height) as f64,
            x as f64,
            y as f64,
        )
        .map(|row| row.span.start)
    }

    fn sync_source(&self) {
        if self.preferences.linked_scroll
            && self.mode() == Mode::Split
            && let Some(doc) = self.raster.document()
            && let Some(position) = self.viewport.position()
        {
            let line = doc.scroll.source(position * document::PAGE_UNITS);
            host::edit("scroll", &line.to_string());
        }
    }

    fn scroll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.pinch.is_some() {
            return;
        }
        let delta = event.delta.pixel_delta(px(24.));
        self.viewport
            .scroll_by(-f32::from(delta.x), -f32::from(delta.y));
        self.sync_source();
        self.checkpoint(false);
        cx.notify();
    }

    fn pinch(&mut self, event: &PinchEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (x, y) = self
            .panes
            .local(event.position.x.into(), event.position.y.into());
        match event.phase {
            TouchPhase::Started => {
                if (0. ..self.panes.height).contains(&y) && (0. ..self.panes.width).contains(&x) {
                    self.pinch = Some((x, y));
                }
            }
            TouchPhase::Moved => {
                if let Some((prev_x, prev_y)) = self.pinch {
                    self.viewport.zoom_at(1. + event.delta, prev_x, prev_y);
                    self.viewport.scroll_by(prev_x - x, prev_y - y);
                    self.pinch = Some((x, y));
                    cx.notify();
                }
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                self.pinch = None;
                self.checkpoint(false);
                cx.notify();
            }
        }
    }

    fn tap(&mut self, event: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.pinch.is_some() {
            return;
        }
        let p = event.position();
        let (x, y) = self.panes.local(p.x.into(), p.y.into());
        if event.click_count() == 2 && !self.minimap() {
            let factor = if self.viewport.zoom() > 1.01 {
                1. / self.viewport.zoom()
            } else {
                2.
            };
            self.viewport.zoom_at(factor, x, y);
            self.checkpoint(false);
            cx.notify();
        } else if (self.mode() == Mode::Split || self.minimap())
            && let Some(byte) = self.byte_at(x, y)
        {
            host::edit("at", &byte.to_string());
        }
    }

    fn sheet(&self, page: PageRect) -> Div {
        let paper = notem_ui::sheet()
            .absolute()
            .left(px(page.x))
            .top(px(page.y))
            .w(px(page.width))
            .h(px(page.height))
            .flex()
            .items_center()
            .justify_center();
        match self.raster.image(page.index) {
            Some(Ok(image)) => self.raster.decorate(
                paper.child(img(image.clone()).size_full().object_fit(ObjectFit::Fill)),
                page,
            ),
            Some(Err(message)) => paper.child(message.clone()),
            None => paper.child(format!("Page {}", page.index + 1)),
        }
    }

    fn preview(&mut self, scale: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.panes;
        self.viewport.resize(p.width, p.height);
        let visible: Vec<_> = self.viewport.visible_pages().collect();
        self.raster.schedule(
            &visible,
            self.page_count,
            scale,
            self.pinch.is_some(),
            [p.width, p.height],
        );
        let pages = notem_ui::preview_canvas(self.minimap())
            .id("paper")
            .absolute()
            .top(px(p.top))
            .left(px(p.left))
            .w(px(p.width))
            .h(px(p.height))
            .items_center()
            .text_size(px(15.))
            .text_color(rgb(color::SUBTLE))
            .on_scroll(cx.listener(Self::scroll))
            .on_click(cx.listener(Self::tap));
        let pages = if self.minimap() {
            pages
        } else {
            self.access.page(
                pages,
                self.raster.document(),
                &self.docs.current().source,
                self.viewport.current_page(),
            )
        };
        if let Some(error) = &self.error
            && self.page_count == 0
        {
            pages.child(
                div()
                    .p_4()
                    .text_color(rgb(color::ERROR))
                    .child(error.clone()),
            )
        } else if self.docs.current().source.trim().is_empty() {
            pages.child("Start writing to see your preview")
        } else if self.page_count == 0 {
            pages.child("Typesetting document…")
        } else {
            pages.children(visible.into_iter().map(|page| self.sheet(page)))
        }
    }
}

impl Render for Viewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let size = window.viewport_size();
        self.width = size.width.into();
        let height = f32::from(size.height);
        let mode = self.mode();
        self.panes = Panes::layout(mode, self.width, height, self.hinge, self.docs.split_ratio);
        let mini = self.minimap();
        if mini {
            let w = (self.width * 0.18).round().min(160.);
            self.panes.editor_width = self.width - w;
            self.panes.left = self.panes.editor_width;
            self.panes.width = w;
            self.viewport.fit_width();
        }
        let p = self.panes;
        host::layout(
            mode != Mode::Read && self.panel.is_none(),
            BAR + STATUS,
            (height - BAR - STATUS - p.editor_height).max(0.),
            p.editor_width,
            self.preferences.font_size,
            self.docs.dirty(),
        );
        let article = self.preferences.format == PreviewFormat::Html;
        #[cfg(target_os = "android")]
        gpui_android::set_pinch_region(
            (mode != Mode::Write && !article && self.panel.is_none()).then(|| {
                gpui::Bounds::new(
                    gpui::point(px(p.left), px(p.top)),
                    gpui::size(px(p.width), px(p.height)),
                )
            }),
        );
        self.raster.article(
            (article && mode != Mode::Write && self.panel.is_none())
                .then_some([p.left, p.top, p.width, p.height]),
            cx,
        );
        let root = notem_ui::workspace()
            .bg(rgb(color::CANVAS))
            .text_size(px(15.));
        self.access.start();
        if let Some(panel) = self.panel {
            return self.access.finish(root.child(self.menu(panel, cx)));
        }
        let root = root
            .child(self.header(cx))
            .child(self.status(cx))
            .child(div().flex_1())
            .child(self.footer(cx))
            .when(mode != Mode::Write && article, |root| {
                root.child(
                    div()
                        .absolute()
                        .left(px(p.left))
                        .top(px(p.top))
                        .w(px(p.width))
                        .h(px(p.height))
                        .p_4()
                        .child(
                            self.error
                                .as_deref()
                                .unwrap_or_else(|| self.raster.article_status())
                                .to_owned(),
                        ),
                )
            })
            .when(mini, |root| {
                root.child(self.preview(window.scale_factor(), cx))
            })
            .when(mode != Mode::Write && !article, |root| {
                root.capture_pinch(cx.listener(Self::pinch))
                    .child(self.preview(window.scale_factor(), cx))
            });
        self.access.finish(root)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phone_preferences_survive_restart_and_invalid_values() {
        let defaults = load_preferences("");
        assert_eq!(defaults.compile_delay, 120);
        let prefs = load_preferences(r#"{"textSize":42,"previewDelay":250,"outputFormat":"PDF"}"#);
        assert_eq!(prefs.format, PreviewFormat::Pdf);
        assert_eq!(prefs.compile_delay, 250);
        assert_eq!(prefs.font_size, 30.);
    }

    #[test]
    fn split_tiles_avoid_bars_and_transform_pointers() {
        for (width, height) in [(390., 850.), (850., 390.), (390., 324.)] {
            let p = Panes::layout(Mode::Split, width, height, None, 0.5);
            assert_eq!(p.width + p.left, width);
            assert_eq!(p.height + p.top, height - BAR);
            assert_eq!(p.local(p.left, p.top), (0., 0.));
            assert_eq!(
                p.width * p.height + p.editor_width * p.editor_height,
                width * (height - BAR * 2. - STATUS)
            );
        }
    }

    #[test]
    fn split_respects_separating_hinges_in_both_orientations() {
        let book = Panes::layout(Mode::Split, 900., 720., Some([400., 0., 425., 720.]), 0.5);
        assert_eq!(
            (book.editor_width, book.left, book.width),
            (400., 425., 475.)
        );
        let table = Panes::layout(Mode::Split, 900., 720., Some([0., 330., 900., 352.]), 0.5);
        assert_eq!(table.editor_height + BAR + STATUS, 330.);
        assert_eq!(table.height + table.top + BAR, 720.);
        assert_eq!(table.top, 352.);
    }
}
