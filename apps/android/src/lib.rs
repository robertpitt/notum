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
use notem_ui::{
    InputMethod, LayoutOptions, LayoutRect, Mode, Preferences, PreviewFormat, UiEnvironment,
    WorkspaceLayout, color,
};
use raster::Raster;
use toolbar::{BAR, HEADER};
use viewport::{PageRect, Viewport};
use workspace::{Save, Workspace};

// The Android content view is already inset for system bars and resized by the IME.
fn environment(width: f32, height: f32) -> UiEnvironment {
    let mut env = UiEnvironment::new(width, height, InputMethod::Touch);
    env.chrome.top = HEADER;
    env.chrome.bottom = BAR;
    env
}

fn preview_bounds(layout: &WorkspaceLayout) -> LayoutRect {
    layout.preview.or(layout.minimap).unwrap_or_default()
}

pub struct Viewer {
    docs: Workspace,
    recovery: recovery::Recovery,
    env: UiEnvironment,
    layout: WorkspaceLayout,
    access: accessibility::Controls,
    editor: edit::Editor,
    page_count: usize,
    error: Option<String>,
    notice: Option<String>,
    viewport: Viewport,
    raster: Raster,
    focused_reading: bool,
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
        let size = window.viewport_size();
        let env = environment(size.width.into(), size.height.into());
        let mut view = Self {
            editor: edit::Editor::default(),
            recovery,
            layout: WorkspaceLayout::resolve(&env, &LayoutOptions::default(), docs.current().mode),
            env,
            access: accessibility::Controls::default(),
            page_count: 0,
            error: None,
            notice,
            docs,
            viewport: Viewport::default(),
            raster: Raster::start(cx),
            focused_reading: false,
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
        self.layout.minimap.is_some()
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
        let p = preview_bounds(&self.layout);
        self.viewport.zoom_at(factor, p.width * 0.5, p.height / 3.);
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
        let p = preview_bounds(&self.layout);
        let x = f32::from(event.position.x) - p.x;
        let y = f32::from(event.position.y) - p.y;
        match event.phase {
            TouchPhase::Started => {
                if (0. ..p.height).contains(&y) && (0. ..p.width).contains(&x) {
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

    fn can_focus(&self) -> bool {
        self.mode() == Mode::Read
            && self.preferences.format != PreviewFormat::Html
            && self.error.is_none()
            && self.page_count > 0
    }

    fn tap(&mut self, event: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.pinch.is_some() {
            return;
        }
        let p = event.position();
        let bounds = preview_bounds(&self.layout);
        let (x, y) = (f32::from(p.x) - bounds.x, f32::from(p.y) - bounds.y);
        if event.click_count() == 2 && !self.minimap() {
            let factor = if self.viewport.zoom() > 1.01 {
                1. / self.viewport.zoom()
            } else {
                2.
            };
            self.viewport.zoom_at(factor, x, y);
            self.checkpoint(false);
            cx.notify();
        } else if self.focused_reading {
            self.focused_reading = false;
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
        let p = preview_bounds(&self.layout);
        let dock =
            !self.minimap() && !self.focused_reading && self.page_count > 0 && p.height >= 128.;
        self.viewport
            .set_bottom_clearance(if dock { notem_ui::DOCK_CLEARANCE } else { 0. });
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
            .top(px(p.y))
            .left(px(p.x))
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
                self.viewport.current_page(),
                cx,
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
            pages
                .children(visible.into_iter().map(|page| self.sheet(page)))
                .when(dock, |pages| pages.child(self.reading_dock(p.width, cx)))
        }
    }
}

impl Render for Viewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let size = window.viewport_size();
        let mode = self.mode();
        let article = self.preferences.format == PreviewFormat::Html;
        self.env.width = size.width.into();
        self.env.height = size.height.into();
        self.env.paginated = !article;
        self.focused_reading &= self.can_focus() && self.panel.is_none() && self.notice.is_none();
        let focused = self.focused_reading;
        self.env.chrome.top = if focused { 0. } else { HEADER };
        let footer = !focused && (mode != Mode::Read || article);
        self.env.chrome.bottom = if footer { BAR } else { 0. };
        let options = LayoutOptions {
            split_ratio: self.docs.split_ratio,
            ..Default::default()
        };
        self.layout = WorkspaceLayout::resolve(&self.env, &options, mode);
        let mini = self.minimap();
        if mini {
            self.viewport.fit_width();
        }
        let p = preview_bounds(&self.layout);
        host::layout(
            self.layout.source.filter(|_| self.panel.is_none()),
            self.env.height,
            self.preferences.font_size,
            self.docs.dirty(),
        );
        #[cfg(target_os = "android")]
        gpui_android::set_pinch_region(
            (mode != Mode::Write && !article && self.panel.is_none()).then(|| {
                gpui::Bounds::new(
                    gpui::point(px(p.x), px(p.y)),
                    gpui::size(px(p.width), px(p.height)),
                )
            }),
        );
        self.raster.article(
            (article && mode != Mode::Write && self.panel.is_none())
                .then_some([p.x, p.y, p.width, p.height]),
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
            .when(!focused, |root| {
                root.child(self.status(cx))
                    .child(self.header(cx))
                    .child(div().flex_1())
                    .when(footer, |root| root.child(self.footer(cx)))
            })
            .when(mode != Mode::Write && article, |root| {
                root.child(
                    div()
                        .absolute()
                        .left(px(p.x))
                        .top(px(p.y))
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
        self.access.finish(root.when(focused, |root| {
            root.child(
                div()
                    .absolute()
                    .occlude()
                    .top(px(8.))
                    .right(px(8.))
                    .rounded_full()
                    .bg(rgb(color::SURFACE))
                    .shadow_sm()
                    .child(self.icon(
                        notem_ui::Icon::Close,
                        "Exit focus",
                        Command::Focus,
                        true,
                        cx,
                    )),
            )
        }))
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
    fn split_tiles_avoid_bars_and_resize_with_the_ime() {
        for (width, height) in [(390., 850.), (850., 390.), (390., 324.)] {
            let env = environment(width, height);
            let plan = WorkspaceLayout::resolve(&env, &LayoutOptions::default(), Mode::Split);
            let editor = plan.source.unwrap();
            let p = preview_bounds(&plan);
            assert_eq!(p.width + p.x, width);
            assert_eq!(p.height + p.y, height - BAR);
            assert_eq!(editor.y, HEADER);
            assert_eq!(
                p.width * p.height + editor.width * editor.height,
                width * (height - BAR - HEADER)
            );
        }
    }

    #[test]
    fn native_editor_and_preview_follow_the_hinge_and_minimap() {
        let mut env = environment(900., 720.);
        env.hinge = Some(LayoutRect {
            x: 400.,
            y: 0.,
            width: 25.,
            height: 720.,
        });
        let options = LayoutOptions::default();
        let book = WorkspaceLayout::resolve(&env, &options, Mode::Split);
        assert_eq!(book.source.unwrap().width, 400.);
        assert_eq!(preview_bounds(&book).x, 425.);
        let write = WorkspaceLayout::resolve(&env, &options, Mode::Write);
        assert_eq!(write.source.unwrap().x, 425.);
        assert!(write.minimap.is_none());
        env.hinge = None;
        let wide = WorkspaceLayout::resolve(&env, &options, Mode::Write);
        assert_eq!(preview_bounds(&wide).x, wide.source.unwrap().width);
        assert_eq!(preview_bounds(&wide).y, HEADER);
    }
}
