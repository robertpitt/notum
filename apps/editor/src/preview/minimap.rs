//! A separate, low-resolution list shares the compiled SVGs. Scroll offsets,
//! zoom, output format and cached tiles of the full preview stay untouched.
use super::*;
use crate::{Workspace, document::Marker};
use std::ops::Range;

fn location(markers: &[Marker], row: f64, display: impl Fn(usize) -> usize) -> f64 {
    // Interpolate in visible rows so long source blocks and folded blocks
    // move the indicator proportionately. Markers are in reading order.
    let next = markers.partition_point(|m| display(m.line) as f64 <= row);
    let pos = |m: &Marker| m.page as f64 + m.y;
    if next == 0 {
        return pos(&markers[0]);
    }
    let a = &markers[next - 1];
    let Some(b) = markers.get(next) else {
        return pos(a);
    };
    let start = display(a.line) as f64;
    let end = display(b.line) as f64;
    pos(a) + (pos(b) - pos(a)) * (row - start) / (end - start)
}

pub(super) fn band(range: &Range<f64>, index: usize) -> Option<Range<f32>> {
    let start = (range.start - index as f64).max(0.) as f32;
    let end = (range.end - index as f64).min(1.) as f32;
    (end > start).then_some(start..end)
}

impl Workspace {
    pub(crate) fn write_minimap(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<Preview> {
        if self.minimap.is_none() {
            let pages = self.preview.read(cx).pages.clone();
            let map = cx.new(|cx| {
                let mut p = Preview::new(cx);
                p.miniature = true;
                p.replace(pages, cx);
                p
            });
            cx.subscribe_in(&map, w, |app, _, hit: &PageClick, w, cx| {
                app.snap_preview(hit, w, cx);
            })
            .detach();
            self.minimap = Some(map);
        }
        self.follow_minimap(cx);
        self.minimap.as_ref().unwrap().clone()
    }

    pub(crate) fn follow_minimap(&self, cx: &mut Context<Self>) {
        let Some(map) = &self.minimap else { return };
        let markers = &self.sync.markers;
        if self.mapped_revision != Some(self.revision) || markers.is_empty() {
            return;
        }
        let editor = self.editor.read(cx);
        let Some(line) = editor.line_height().map(f64::from).filter(|n| *n > 0.) else {
            return;
        };
        let top = -editor.scroll_y_f64() / line;
        let bottom = top + f64::from(editor.input_bounds().size.height) / line;
        let display = |row| editor.display_map().buffer_line_to_display_row(row);
        let start = location(markers, top, display);
        let end = location(markers, bottom, display);
        let area = start.min(end - 0.035).max(0.)..end.max(start + 0.035);
        if map.read(cx).lens.as_ref() != Some(&area) {
            map.update(cx, |map, cx| {
                map.lens = Some(area);
                map.center_lens();
                cx.notify();
            });
        }
    }
}

impl Preview {
    pub(crate) fn clear_position(&mut self, cx: &mut Context<Self>) {
        self.lens = None;
        self.highlight = None;
        cx.notify();
    }

    pub(crate) fn reveal_miniature(&mut self, row: &SourceLocation, cx: &mut Context<Self>) {
        self.mark(row, cx);
        self.center_on(row.page.saturating_sub(1) as f64 + row.y + row.height / 2.);
    }

    pub(super) fn center_lens(&mut self) {
        if let Some(lens) = &self.lens {
            self.center_on((lens.start + lens.end) * 0.5);
        }
    }

    fn center_on(&mut self, position: f64) {
        let Some(viewport) = self.paper_size() else {
            return;
        };
        let page = (position as usize).min(self.pages.len() - 1);
        let item_height = camera::height(viewport.width, self.pages[page].aspect);
        let top = camera::normalize(
            ListOffset {
                item_ix: page,
                offset_in_item: INSET + BORDER + item_height * (position - page as f64) as f32
                    - viewport.height / 2.,
            },
            &self.pages,
            viewport.width,
        );
        self.current = page;
        let bottom = camera::normalize(
            ListOffset {
                item_ix: top.item_ix,
                offset_in_item: top.offset_in_item + viewport.height + px(260.),
            },
            &self.pages,
            viewport.width,
        );
        self.tiles
            .retain(|&n, _| n >= top.item_ix.saturating_sub(4) && n <= bottom.item_ix + 2);
        self.list.scroll_to(top);
    }
}

#[cfg(test)]
mod tests {
    use super::{Marker, band, location};
    #[test]
    fn viewport_crosses_pages_and_folds_without_regressing() {
        let markers = [
            Marker {
                line: 0,
                page: 0,
                y: 0.25,
            },
            Marker {
                line: 10,
                page: 1,
                y: 0.25,
            },
            Marker {
                line: 20,
                page: 1,
                y: 0.75,
            },
        ];
        assert_eq!(location(&markers, 5., |i| i), 0.75);
        assert_eq!(location(&markers, 0., |i| i.saturating_sub(10)), 1.25);
        assert_eq!(location(&markers, 99., |i| i), 1.75);
        assert_eq!(band(&(0.75..1.25), 0), Some(0.75..1.));
        assert_eq!(band(&(0.75..1.25), 1), Some(0.0..0.25));
        assert_eq!(band(&(0.75..1.25), 2), None);
    }
}
