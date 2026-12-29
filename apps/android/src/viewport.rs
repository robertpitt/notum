//! Page layout and gesture coordinates in logical pixels, below the toolbar.

pub const MIN_ZOOM: f32 = 1.;
pub const MAX_ZOOM: f32 = 5.;
const GAP: f32 = notem_ui::metrics::PAPER_GUTTER;

#[derive(Clone, Copy, Debug)]
pub struct PageRect {
    pub index: usize,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

pub struct Viewport {
    // Paper coordinates in units of the widest sheet, excluding fixed gutters.
    pages: Vec<PageRect>,
    width: f32,
    height: f32,
    zoom: f32,
    left: f32,
    top: f32,
    bottom_clearance: f32,
    pending_restore: Option<[f64; 3]>,
}

impl Default for Viewport {
    fn default() -> Self {
        Self {
            pages: Vec::new(),
            width: 0.,
            height: 0.,
            zoom: MIN_ZOOM,
            left: 0.,
            top: 0.,
            bottom_clearance: 0.,
            pending_restore: None,
        }
    }
}

impl Viewport {
    pub fn set_pages(&mut self, sizes: impl IntoIterator<Item = (f32, f32)>) {
        self.pending_restore = None;
        self.zoom = MIN_ZOOM;
        self.left = 0.;
        self.top = 0.;
        self.update_pages(sizes);
    }

    /// Reflow an edited document without jumping back to the first page.
    pub fn update_pages(&mut self, sizes: impl IntoIterator<Item = (f32, f32)>) {
        // Preserve source indices even if one page has unusable dimensions.
        let sizes: Vec<_> = sizes
            .into_iter()
            .map(|(w, h)| {
                if w > 0. && h > 0. && w.is_finite() && h.is_finite() {
                    (w, h)
                } else {
                    (1., 1.)
                }
            })
            .collect();
        let widest = sizes.iter().map(|&(w, _)| w).fold(0., f32::max);
        self.pages.clear();
        let mut y = 0.;
        for (index, (w, h)) in sizes.into_iter().enumerate() {
            let width = w / widest;
            let height = h / widest;
            self.pages.push(PageRect {
                index,
                x: (1. - width) * 0.5,
                y,
                width,
                height,
            });
            y += height;
        }
        self.clamp_offsets();
    }

    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    /// Store position in page units and center in paper units so rotation,
    /// density and moving between split and full screen keep the same text.
    pub fn snapshot(&self) -> Option<[f64; 3]> {
        if let Some(state) = self.pending_restore {
            return Some(state);
        }
        if self.width <= 0. || self.height <= 0. {
            return None;
        }
        let center = (self.left + self.width * 0.5 - GAP) / self.paper_width();
        Some([self.position()?, self.zoom as f64, center as f64])
    }

    pub fn restore(&mut self, state: [f64; 3]) {
        let [position, zoom, center] = state;
        if !state.into_iter().all(f64::is_finite) || self.pages.is_empty() {
            return;
        }
        if self.width == 0. || self.height == 0. {
            self.pending_restore = Some(state);
            return;
        }
        self.zoom = (zoom as f32).clamp(MIN_ZOOM, MAX_ZOOM);
        self.left = (center as f32).clamp(0., 1.) * self.paper_width() + GAP - self.width * 0.5;
        self.follow(position.max(0.));
    }

    fn paper_width(&self) -> f32 {
        (self.width - 2. * GAP).max(1.) * self.zoom
    }

    fn rect(&self, page: &PageRect) -> PageRect {
        let scale = self.paper_width();
        PageRect {
            index: page.index,
            x: GAP + page.x * scale - self.left,
            y: GAP * (page.index + 1) as f32 + page.y * scale - self.top,
            width: page.width * scale,
            height: page.height * scale,
        }
    }

    fn first_below(&self, y: f32) -> usize {
        self.pages.partition_point(|page| {
            let rect = self.rect(page);
            rect.y + rect.height <= y
        })
    }

    pub fn visible_pages(&self) -> impl Iterator<Item = PageRect> {
        self.pages[self.first_below(0.)..]
            .iter()
            .map(|p| self.rect(p))
            .take_while(|rect| rect.y < self.height)
    }

    pub fn current_page(&self) -> usize {
        let last = self.pages.len().saturating_sub(1);
        if self.top <= 0. {
            0
        } else if self.top >= self.max_top() {
            last
        } else {
            self.first_below(self.height / 3. - GAP / 2.).min(last)
        }
    }

    /// Extend the scroll range, leaving the paper visible under the floating controls.
    pub fn set_bottom_clearance(&mut self, clearance: f32) {
        if self.bottom_clearance != clearance {
            self.bottom_clearance = clearance;
            self.clamp_offsets();
        }
    }

    fn max_top(&self) -> f32 {
        let Some(last) = self.pages.last() else {
            return 0.;
        };
        let paper = (last.y + last.height) * self.paper_width();
        paper + (self.pages.len() + 1) as f32 * GAP - self.height + self.bottom_clearance
    }

    fn clamp_offsets(&mut self) {
        let max_left = (self.paper_width() + 2. * GAP - self.width).max(0.);
        self.left = self.left.clamp(0., max_left);
        let max_top = self.max_top();
        self.top = if max_top < 0. {
            max_top * 0.5 // centre a short document vertically
        } else {
            self.top.clamp(0., max_top)
        };
    }

    /// Positive deltas move the viewport right and down through the document.
    pub fn scroll_by(&mut self, dx: f32, dy: f32) {
        if dx.is_finite() && dy.is_finite() {
            self.left += dx;
            self.top += dy;
            self.clamp_offsets();
        }
    }

    /// Linked scrolling includes the gutter in each page's travel. Otherwise
    /// crossing any page break would cause a discontinuous jump of GAP pixels.
    pub fn follow(&mut self, position: f64) {
        let i = (position as usize).min(self.pages.len().saturating_sub(1));
        if let Some(page) = self.pages.get(i) {
            let rect = self.rect(page);
            let fraction = (position - i as f64).clamp(0., 1.) as f32;
            self.top += rect.y - GAP + fraction * (rect.height + GAP);
            self.clamp_offsets();
        }
    }

    pub fn position(&self) -> Option<f64> {
        let page = self.visible_pages().next()?;
        let offset = ((GAP - page.y) / (page.height + GAP)).clamp(0., 1.);
        Some(page.index as f64 + offset as f64)
    }

    pub fn go_to(&mut self, index: usize) {
        self.reveal(index, 0.);
    }

    pub fn reveal(&mut self, index: usize, y: f32) {
        if let Some(page) = self.pages.get(index) {
            let rect = self.rect(page);
            self.top += rect.y + rect.height * y - GAP;
            self.clamp_offsets();
        }
    }

    pub fn resize(&mut self, width: f32, height: f32) {
        if width <= 0. || height <= 0. || !width.is_finite() || !height.is_finite() {
            return;
        }
        if (width, height) == (self.width, self.height) {
            return;
        }
        // On rotation, keep the top line and the horizontal centre in view.
        if self.width > 0. {
            self.rescale(width, self.zoom, self.width * 0.5, GAP);
        } else {
            self.width = width;
        }
        self.height = height;
        self.clamp_offsets();
        if let Some(state) = self.pending_restore.take() {
            self.restore(state);
        }
    }

    /// Multiply the current zoom about a point in the reading area.
    pub fn zoom_at(&mut self, factor: f32, x: f32, y: f32) {
        if factor <= 0. || !factor.is_finite() || !x.is_finite() || !y.is_finite() {
            return;
        }
        let zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        if self.zoom != zoom {
            self.rescale(self.width, zoom, x, y);
            self.clamp_offsets();
        }
    }

    pub fn fit_width(&mut self) {
        self.rescale(self.width, MIN_ZOOM, self.width * 0.5, self.height / 3.);
        self.clamp_offsets();
    }

    fn rescale(&mut self, width: f32, zoom: f32, x: f32, y: f32) {
        let old = self.paper_width();
        // Only paper scales. In a gutter, anchor to the nearest paper edge
        // and keep the remaining distance to that edge in logical pixels.
        let paper_y = self
            .pages
            .get(self.first_below(y))
            .or(self.pages.last())
            .map_or(0., |page| {
                let rect = self.rect(page);
                page.y + (y - rect.y).clamp(0., rect.height) / old
            });
        let paper_x = (self.left + x - GAP) / old;
        let recenter = (self.width - width) * 0.5;
        self.width = width;
        self.zoom = zoom;
        let delta = self.paper_width() - old;
        self.left += paper_x * delta + recenter;
        self.top += paper_y * delta;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn viewport() -> Viewport {
        let mut v = Viewport::default();
        v.resize(300. + 2. * GAP, 440.);
        v.set_pages([(600., 900.), (450., 900.), (600., 600.)]);
        v
    }

    fn check(a: f32, b: f32) {
        assert!((a - b).abs() < 0.001, "{a} vs {b}");
    }

    #[test]
    fn dock_leaves_last_page_reachable_and_focus_removes_extra_space() {
        let mut v = viewport();
        v.set_bottom_clearance(notem_ui::DOCK_CLEARANCE);
        v.scroll_by(0., 10000.);
        let page = v.visible_pages().last().unwrap();
        check(
            page.y + page.height,
            v.height - GAP - notem_ui::DOCK_CLEARANCE,
        );
        v.set_bottom_clearance(0.);
        let page = v.visible_pages().last().unwrap();
        check(page.y + page.height, v.height - GAP);
    }

    #[test]
    fn linked_motion_is_continuous_through_gutters() {
        let mut v = viewport();
        v.resize(300. + 2. * GAP, 190.);
        for n in 0..=2000 {
            let target = n as f64 / 1000.;
            let previous = v.top;
            v.follow(target);
            assert!((v.position().unwrap() - target).abs() < 1e-5);
            assert!((0.0..0.5).contains(&(v.top - previous)));
        }
    }

    #[test]
    fn edits_preserve_the_view_but_replacement_resets_it() {
        let mut v = viewport();
        v.zoom_at(2., 164., 200.);
        v.reveal(1, 0.25);
        let before = (v.top, v.left, v.zoom());
        v.update_pages([(600., 900.), (450., 900.), (600., 600.)]);
        assert_eq!((v.top, v.left, v.zoom()), before);
        v.update_pages([(600., 900.)]);
        check(v.top, v.max_top());
        v.set_pages([(600., 900.)]);
        assert_eq!((v.top, v.left, v.zoom()), (0., 0., 1.));
    }

    #[test]
    fn pages_keep_relative_size_and_a_fixed_gutter() {
        let mut v = viewport();
        let first = v.visible_pages().next().unwrap();
        assert_eq!(
            (first.x, first.y, first.width, first.height),
            (GAP, GAP, 300., 450.)
        );
        assert_eq!(v.visible_pages().count(), 1);
        v.scroll_by(100., 300.);
        let pages: Vec<_> = v.visible_pages().collect();
        assert_eq!(pages.len(), 2);
        check(pages[1].y - pages[0].y - pages[0].height, GAP);
        check(pages[1].x, GAP + 37.5);
        check(pages[1].width, 225.);
        assert_eq!(v.current_page(), 0);
        v.scroll_by(0., 50.);
        assert_eq!(v.current_page(), 1);
        v.go_to(1);
        check(v.visible_pages().next().unwrap().y, GAP);
    }

    #[test]
    fn focal_point_stays_on_the_same_word_on_later_pages() {
        let mut v = viewport();
        v.scroll_by(0., 387.);
        let word = |v: &Viewport| {
            let page = v.visible_pages().find(|page| page.index == 1).unwrap();
            ((121. - page.x) / page.width, (182. - page.y) / page.height)
        };
        let before = word(&v);
        v.zoom_at(2.4, 121., 182.);
        let after = word(&v);
        check(before.0, after.0);
        check(before.1, after.1);
        v.fit_width();
        check(v.zoom(), 1.);
        check(v.left, 0.);
    }

    #[test]
    fn zoom_in_a_gap_does_not_stretch_the_gap() {
        let mut v = viewport();
        v.scroll_by(0., 450. + GAP - 104.);
        v.zoom_at(2., 121., 109.);
        let pages: Vec<_> = v.visible_pages().collect();
        check(pages[0].y + pages[0].height, 104.);
        check(pages[1].y, 104. + GAP);
    }

    #[test]
    fn pan_and_zoom_stop_at_the_edges() {
        let mut v = viewport();
        v.zoom_at(100., 164., 200.);
        check(v.zoom(), MAX_ZOOM);
        v.scroll_by(1e6, 1e6);
        let last = v.visible_pages().last().unwrap();
        assert_eq!(v.current_page(), 2);
        check(last.x + last.width, v.width - GAP);
        check(last.y + last.height, v.height - GAP);
        v.scroll_by(-1e6, -1e6);
        v.zoom_at(0.01, 164., 200.);
        check(v.zoom(), MIN_ZOOM);
        let first = v.visible_pages().next().unwrap();
        check(first.x, GAP);
        check(first.y, GAP);
    }

    #[test]
    fn rotation_preserves_the_top_line_and_horizontal_centre() {
        let mut v = viewport();
        v.go_to(1);
        v.zoom_at(2., 110., 170.);
        let position = |v: &Viewport| {
            let page = v.visible_pages().next().unwrap();
            (
                (v.width / 2. - page.x) / page.width,
                (GAP - page.y) / page.height,
            )
        };
        let before = position(&v);
        v.resize(540., 300.);
        let after = position(&v);
        assert_eq!(v.current_page(), 1);
        check(before.0, after.0);
        check(before.1, after.1);
    }

    #[test]
    fn snapshots_survive_resize_and_restore_before_first_layout() {
        let mut old = viewport();
        old.zoom_at(2.5, 112., 90.);
        old.follow(1.35);
        let state = old.snapshot().unwrap();
        let mut restored = Viewport::default();
        restored.set_pages([(600., 900.), (450., 900.), (600., 600.)]);
        restored.restore(state);
        assert_eq!(restored.snapshot(), Some(state));
        restored.resize(421., 600.);
        for (expected, actual) in state.into_iter().zip(restored.snapshot().unwrap()) {
            check(expected as f32, actual as f32);
        }
        restored.restore([f64::NAN, 2., 0.5]);
        check(restored.zoom(), 2.5);
        restored.restore([500., 900., -100.]);
        check(restored.zoom(), MAX_ZOOM);
        check(restored.left, 0.);
        check(restored.top, restored.max_top());
    }

    #[test]
    fn empty_and_short_documents_ignore_spurious_events() {
        let mut v = Viewport::default();
        v.resize(300. + 2. * GAP, 440.);
        v.go_to(1);
        assert_eq!(v.current_page(), 0);
        assert_eq!(v.visible_pages().count(), 0);
        v.set_pages([(0., f32::NAN)]);
        v.scroll_by(0., 10.);
        v.resize(0., 0.);
        v.zoom_at(f32::NAN, 0., 0.);
        let page = v.visible_pages().next().unwrap();
        check(page.y + page.height / 2., 220.);
    }
}
