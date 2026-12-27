//! Convert between list offsets and paper coordinates. A zoom scales the
//! paper, while its border and gutter remain in device-independent points.
use super::*;

fn margin() -> Pixels {
    INSET + BORDER
}

fn sheet_width(width: Pixels, scale: f32) -> Pixels {
    ((width - INSET * 2.) * scale).max(BORDER * 2. + px(1.))
}

// Horizontal image bounds inside the centred sheet, excluding its border.
pub(super) fn horizontal(width: Pixels, scale: f32) -> (Pixels, Pixels) {
    let inner = sheet_width(width, scale) - BORDER * 2.;
    ((width - inner) * 0.5, inner)
}

pub(super) fn height(width: Pixels, page: &Page) -> Pixels {
    (sheet_width(width, page.scale) / page.aspect - BORDER * 2.).max(px(1.))
}

fn step(width: Pixels, page: &Page) -> Pixels {
    margin() + height(width, page) + BORDER + GAP
}

pub(super) fn normalize(mut top: ListOffset, pages: &[Page], width: Pixels) -> ListOffset {
    top.item_ix = top.item_ix.min(pages.len().saturating_sub(1));
    while top.offset_in_item < px(0.) && top.item_ix > 0 {
        top.item_ix -= 1;
        top.offset_in_item += step(width, &pages[top.item_ix]);
    }
    top.offset_in_item = top.offset_in_item.max(px(0.));
    while top.item_ix + 1 < pages.len() {
        let h = step(width, &pages[top.item_ix]);
        if top.offset_in_item < h {
            break;
        }
        top.offset_in_item -= h;
        top.item_ix += 1;
    }
    top
}

fn zoom_offset(
    top: ListOffset,
    pages: &[Page],
    old_width: Pixels,
    new_width: Pixels,
    focus: Pixels,
) -> ListOffset {
    let mut anchor = normalize(
        ListOffset {
            item_ix: top.item_ix,
            offset_in_item: top.offset_in_item + focus,
        },
        pages,
        old_width,
    );
    let page = &pages[anchor.item_ix];
    let y = (anchor.offset_in_item - margin()) / height(old_width, page);
    anchor.offset_in_item = margin() + height(new_width, page) * y - focus;
    normalize(anchor, pages, new_width)
}

impl Preview {
    pub(crate) fn current_page(&self) -> usize {
        self.current
    }
    pub(crate) fn zoom(&self) -> f32 {
        self.zoom
    }

    pub(crate) fn set_zoom(&mut self, zoom: f32, cx: &mut Context<Self>) {
        self.zoom_at(zoom, self.viewport.center(), cx);
    }

    pub(super) fn zoom_at(&mut self, zoom: f32, pointer: Point<Pixels>, cx: &mut Context<Self>) {
        let zoom = zoom.clamp(0.5, 3.);
        let zoom = if (zoom - 1.).abs() < 0.0001 { 1. } else { zoom };
        if !zoom.is_finite() || self.zoom == zoom {
            return;
        }
        let width = self.viewport.size.width;
        let old = width * self.zoom;
        let new = width * zoom;
        let local = pointer - self.viewport.origin;
        if !self.pages.is_empty()
            && old > margin() * 2.
            && new > margin() * 2.
            && self.format != Format::Html
        {
            let x = (local.x - self.left() - margin()) / (old - margin() * 2.);
            self.pan = (margin() + (new - margin() * 2.) * x - local.x)
                .clamp(px(0.), (new - width).max(px(0.)));
            let anchor = zoom_offset(
                self.list.logical_scroll_top(),
                &self.pages,
                old,
                new,
                local.y,
            );
            self.list.reset(self.pages.len());
            self.list.scroll_to(anchor);
            self.current = anchor.item_ix;
        } else {
            self.pan = self.pan.min((new - width).max(px(0.)));
        }
        self.zoom = zoom;
        cx.notify();
    }

    pub(super) fn left(&self) -> Pixels {
        if self.zoom <= 1. {
            self.viewport.size.width * ((1. - self.zoom) * 0.5)
        } else {
            -self.pan
        }
    }

    pub(super) fn drag(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(start) = self.drag_start else {
            return;
        };
        if !event.dragging() || self.zoom <= 1. {
            self.drag_start = None;
            return;
        }
        let delta = event.position - start;
        if !self.dragged && delta.x.abs().max(delta.y.abs()) < px(4.) {
            return;
        }
        self.dragged = true;
        self.drag_start = Some(event.position);
        let width = self.viewport.size.width * self.zoom;
        self.pan = (self.pan - delta.x).clamp(px(0.), width - self.viewport.size.width);
        if delta.y != px(0.) {
            let mut top = self.list.logical_scroll_top();
            top.offset_in_item -= delta.y;
            let anchor = normalize(top, &self.pages, width);
            self.scroll(anchor.item_ix, anchor.offset_in_item, cx);
            self.scrolled(cx);
        }
        cx.notify();
    }

    pub(super) fn wheel(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.zoom <= 1. {
            return;
        }
        let delta = event.delta.pixel_delta(px(24.));
        let dx = if event.modifiers.shift && delta.x == px(0.) {
            delta.y
        } else {
            delta.x
        };
        if dx != px(0.) {
            self.pan = (self.pan - dx).clamp(px(0.), self.viewport.size.width * (self.zoom - 1.));
            cx.notify();
        }
    }

    pub(super) fn resize(&mut self, bounds: Bounds<Pixels>, cx: &mut Context<Self>) {
        let old = std::mem::replace(&mut self.viewport, bounds);
        if old.size == bounds.size {
            return;
        }
        self.pan = self.pan.min(bounds.size.width * (self.zoom - 1.).max(0.));
        if self.miniature {
            self.center_lens();
        } else if let Some(row) = self.highlight.clone() {
            self.follow(&row, cx);
        }
        cx.notify();
    }

    pub(crate) fn follow(&mut self, row: &SourceLocation, cx: &mut Context<Self>) {
        if self.format == Format::Html {
            return;
        }
        let Some(page) = self.pages.get(row.page - 1) else {
            return;
        };
        let width = self.viewport.size.width * self.zoom;
        let y = (row.y + row.height / 2.) as f32;
        let anchor = normalize(
            ListOffset {
                item_ix: row.page - 1,
                offset_in_item: margin() + height(width, page) * y - self.viewport.size.height / 2.,
            },
            &self.pages,
            width,
        );
        if self.zoom > 1. {
            let x = (row.x + row.width / 2.) as f32;
            let (left, inner) = horizontal(width, page.scale);
            self.pan = (left + inner * x - self.viewport.size.width / 2.)
                .clamp(px(0.), width - self.viewport.size.width);
        }
        self.scroll(anchor.item_ix, anchor.offset_in_item, cx);
        self.current = row.page - 1;
    }

    pub(super) fn scrolled(&mut self, cx: &mut Context<Self>) {
        if self.pages.is_empty() || self.format == Format::Html || self.obscured {
            return;
        }
        let mut top = self.list.logical_scroll_top();
        self.track_motion(top, cx);
        self.current = top.item_ix.min(self.pages.len() - 1);
        top.item_ix = self.current;
        top.offset_in_item += self.viewport.size.height / 2.;
        let width = self.viewport.size.width * self.zoom;
        let center = normalize(top, &self.pages, width);
        self.current = center.item_ix;
        self.schedule(cx);
        cx.emit(PageScroll);
        cx.notify();
    }
}

// Absolute paper coordinates include the fixed gutters. An offset
// in a page gap is just as valid as an offset inside its image.
pub(crate) struct Paper {
    starts: Vec<f64>,
    heights: Vec<f64>,
    pub max: f64,
    half: f64,
}

impl Paper {
    pub(crate) fn position(&self, marker: &crate::document::Marker) -> Option<f64> {
        Some(
            self.starts.get(marker.page)?
                + f64::from(margin())
                + self.heights[marker.page] * marker.y
                - self.half,
        )
    }

    pub(crate) fn offset(&self, preview: &Preview) -> f64 {
        let top = preview.list.logical_scroll_top();
        self.starts
            .get(top.item_ix)
            .map_or(self.max, |start| *start + f64::from(top.offset_in_item))
    }

    pub(crate) fn scroll(&self, view: &mut Preview, target: f64, cx: &mut Context<Preview>) {
        let index = self
            .starts
            .partition_point(|&start| start <= target)
            .saturating_sub(1);
        view.scroll(index, px((target - self.starts[index]) as f32), cx);
        view.track_motion(view.list.logical_scroll_top(), cx);
        view.current = self
            .starts
            .partition_point(|&start| start <= target + self.half)
            .saturating_sub(1);
    }
}

impl Preview {
    pub(crate) fn paper_size(&self) -> Option<Size<Pixels>> {
        if self.pages.is_empty() || self.format == Format::Html || self.obscured {
            return None;
        }
        let width = self.viewport.size.width * self.zoom;
        let height = self.viewport.size.height;
        (width > margin() * 2. && height > px(0.)).then(|| size(width, height))
    }

    pub(crate) fn paper(&self, viewport: Size<Pixels>) -> Paper {
        let mut y = 0.;
        let mut starts = Vec::with_capacity(self.pages.len());
        let mut heights = Vec::with_capacity(self.pages.len());
        for page in &self.pages {
            starts.push(y);
            heights.push(f64::from(height(viewport.width, page)));
            y += f64::from(step(viewport.width, page));
        }
        Paper {
            starts,
            heights,
            max: (y + f64::from(DOCK_SPACE - viewport.height)).max(0.),
            half: f64::from(viewport.height) * 0.5,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Arc, ListOffset, Page, height, margin, normalize, px, step, zoom_offset};

    fn pages() -> [Page; 3] {
        [1.0, 2.0, 0.5].map(|aspect| Page {
            svg: Arc::default(),
            aspect,
            width_pt: 600.,
            scale: 1.,
        })
    }

    #[test]
    fn pinch_keeps_the_same_point_on_a_sheet_after_a_gap() {
        let pages = pages();
        let old = px(622.);
        let new = px(1244.);
        let focus = px(151.);
        let top = ListOffset {
            item_ix: 0,
            offset_in_item: step(old, &pages[0]) - px(40.),
        };
        let after = zoom_offset(top, &pages, old, new, focus);
        let anchor = normalize(
            ListOffset {
                item_ix: after.item_ix,
                offset_in_item: after.offset_in_item + focus,
            },
            &pages,
            new,
        );
        assert_eq!(anchor.item_ix, 1);
        let y = (anchor.offset_in_item - margin()) / height(new, &pages[1]);
        let expected = px(100.) / height(old, &pages[1]);
        assert!((y - expected).abs() < 0.0001);
    }

    #[test]
    fn gutter_does_not_scale_when_revealing_a_previous_page() {
        let width = px(622.);
        let anchor = normalize(
            ListOffset {
                item_ix: 2,
                offset_in_item: px(-70.),
            },
            &pages(),
            width,
        );
        assert_eq!(anchor.item_ix, 1);
        assert_eq!(anchor.offset_in_item, px(244.));
    }
}
