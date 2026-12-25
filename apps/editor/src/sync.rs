//! Follow the viewport, independently of click navigation and text selection.
mod curve;
use super::*;
use crate::preview::PageScroll;
use curve::Curve;
use document::Marker;
use gpui_kit::component::{Icon, Selectable};
use preview::Paper;

pub(super) struct ScrollSync {
    _source: Subscription,
    _preview: Subscription,
    pub(super) markers: Vec<Marker>,
    cached: Option<Mapping>,
}

impl ScrollSync {
    pub(super) fn new(
        editor: &Entity<EditorState>,
        preview: &Entity<Preview>,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Self {
        // GPUI Kit consumes wheel events, so observe its resulting vertical
        // position. Exclude caret jumps, horizontal motion and preview-driven
        // scrolls. They must never scroll the preview back.
        let mut top = editor.read(cx).scroll_y_f64();
        let source = cx.observe_in(editor, window, move |app, editor, window, cx| {
            let state = editor.read(cx);
            let y = state.scroll_y_f64();
            if app.mode == Mode::Write {
                top = y;
                app.follow_minimap(cx);
                return;
            }
            if std::mem::replace(&mut top, y) == y
                || !app.sync_active()
                || !state.input_bounds().contains(&window.mouse_position())
            {
                return;
            }
            app.follow_source(cx);
        });
        let preview = cx.subscribe(preview, |app, _, _: &PageScroll, cx| {
            if app.sync_active() {
                app.follow_preview(cx);
            }
        });
        Self {
            _source: source,
            _preview: preview,
            markers: vec![],
            cached: None,
        }
    }

    pub(super) fn replace(&mut self, markers: Vec<Marker>) {
        self.markers = markers;
        self.cached = None;
    }

    fn mapping(&mut self, editor: &EditorState, preview: &Preview) -> Option<&Mapping> {
        let map = editor.display_map();
        let line = f64::from(editor.line_height()?);
        let viewport = f64::from(editor.input_bounds().size.height);
        let extent = editor.content_height_f64() - viewport;
        let size = preview.paper_size()?;
        if line <= 0. || viewport <= 0. || extent <= 0. {
            return None;
        }
        let key = Geometry {
            version: map.version(),
            size,
            extent,
            viewport,
            line,
        };
        if self.cached.as_ref().is_none_or(|m| m.key != key) {
            let paper = preview.paper(size);
            if paper.max <= 0. {
                return None;
            }
            let anchors = self.markers.iter().filter_map(|m| {
                let row = map.buffer_line_to_display_row(m.line);
                let x = (row as f64 + 0.5) * line - viewport / 2.;
                Some((x, paper.position(m)?))
            });
            let curve = Curve::new(anchors, extent, paper.max, line * 3.);
            self.cached = Some(Mapping { key, paper, curve });
        }
        self.cached.as_ref()
    }
}

#[derive(PartialEq)]
struct Geometry {
    version: usize,
    size: Size<Pixels>,
    extent: f64,
    viewport: f64,
    line: f64,
}

struct Mapping {
    key: Geometry,
    paper: Paper,
    curve: Curve,
}

pub(super) fn center_source(editor: &mut EditorState, byte: usize, cx: &mut Context<EditorState>) {
    let Some(line_height) = editor.line_height() else {
        return;
    };
    let row = editor.display_map().offset_to_display_row(byte, false);
    let center = (row as f64 + 0.5) * f64::from(line_height);
    let half = f64::from(editor.input_bounds().size.height) / 2.;
    editor.set_scroll_y_f64((half - center).min(0.), cx);
}

impl Workspace {
    fn sync_active(&self) -> bool {
        self.linked_scroll
            && self.mode == Mode::Split
            && self.mapped_revision == Some(self.revision)
    }

    pub(super) fn sync_button(&self, cx: &Context<Self>) -> impl IntoElement {
        Button::new("link-scroll")
            .small()
            .ghost()
            .icon(Icon::new(gpui_kit::assets::IconName::Link))
            .selected(self.linked_scroll)
            .tooltip(if self.linked_scroll {
                "Unlink scrolling"
            } else {
                "Link source and preview scrolling"
            })
            .on_click(cx.listener(|this, _, _, cx| this.toggle_sync(cx)))
    }

    pub(super) fn toggle_sync(&mut self, cx: &mut Context<Self>) {
        let linked = !self.linked_scroll;
        self.linked_scroll = linked;
        preferences::change(cx, |p| p.linked_scroll = linked);
        if self.sync_active() {
            self.follow_source(cx);
        }
        cx.notify();
    }

    fn follow_source(&mut self, cx: &mut Context<Self>) {
        let editor = self.editor.read(cx);
        let Some(mapping) = self.sync.mapping(editor, self.preview.read(cx)) else {
            return;
        };
        let target = mapping.curve.preview(-editor.scroll_y_f64());
        self.preview
            .update(cx, |view, cx| mapping.paper.scroll(view, target, cx));
    }

    fn follow_preview(&mut self, cx: &mut Context<Self>) {
        let view = self.preview.read(cx);
        let Some(mapping) = self.sync.mapping(self.editor.read(cx), view) else {
            return;
        };
        let target = mapping.curve.source(mapping.paper.offset(view));
        self.editor
            .update(cx, |editor, cx| editor.set_scroll_y_f64(-target, cx));
    }

    pub(super) fn jump_to_heading(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.mapped_revision != Some(self.revision) {
            return;
        }
        let Some(heading) = self.headings.get(index) else {
            return;
        };
        self.source_highlight.clear(cx);
        if self.mode != Mode::Read {
            self.editor.update(cx, |editor, cx| {
                editor.unfold_at(lsp_types::Position::new(heading.line, 0), cx);
                let position = editor.text().offset_to_position(heading.byte);
                editor.set_cursor_position(position, window, cx);
                center_source(editor, heading.byte, cx);
            });
        }
        // A group points at a page break. Its first following row may be
        // farther away than the previous page's final row.
        let next = self
            .rows
            .partition_point(|row| row.span.start < heading.byte);
        self.preview.update(cx, |preview, cx| {
            if let Some(row) = self.rows.get(next) {
                preview.reveal(row, cx);
            } else {
                preview.jump(heading.page, cx);
            }
        });
    }
}
