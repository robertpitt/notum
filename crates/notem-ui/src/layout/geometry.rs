//! Geometry shared by the workspace, pane and toolbar decisions.
use super::PaneLayout;

/// Distances inward from each edge, in logical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Insets {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

/// A rectangle in logical pixels from the top left of the viewport.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LayoutRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

pub(super) fn extent(value: f32) -> f32 {
    if value.is_finite() { value.max(0.) } else { 0. }
}

impl LayoutRect {
    pub(super) fn inset(self, edges: Insets) -> Self {
        let left = extent(edges.left).min(self.width);
        let top = extent(edges.top).min(self.height);
        Self {
            x: self.x + left,
            y: self.y + top,
            width: (self.width - left - extent(edges.right)).max(0.),
            height: (self.height - top - extent(edges.bottom)).max(0.),
        }
    }

    // Both ordinary dividers and separating hinges leave two disjoint regions.
    pub(super) fn columns(self, start: f32, end: f32) -> (Self, Self) {
        (
            Self {
                width: start,
                ..self
            },
            Self {
                x: self.x + end,
                width: self.width - end,
                ..self
            },
        )
    }

    pub(super) fn rows(self, start: f32, end: f32) -> (Self, Self) {
        (
            Self {
                height: start,
                ..self
            },
            Self {
                y: self.y + end,
                height: self.height - end,
                ..self
            },
        )
    }

    /// Only an obstruction spanning the entire cross axis separates a surface.
    /// A fold line can have zero thickness.
    pub(super) fn separated(self, hinge: Option<Self>) -> Option<(PaneLayout, Self, Self)> {
        let h = hinge?;
        let right = h.x + h.width;
        let bottom = h.y + h.height;
        if ![h.x, h.y, right, bottom].into_iter().all(f32::is_finite)
            || h.width < 0.
            || h.height < 0.
        {
            return None;
        }
        if h.y <= self.y
            && bottom >= self.y + self.height
            && h.x < self.x + self.width
            && right > self.x
        {
            let (left, right) =
                self.columns((h.x - self.x).max(0.), (right - self.x).min(self.width));
            return Some((PaneLayout::SideBySide, left, right));
        }
        if h.x <= self.x
            && right >= self.x + self.width
            && h.y < self.y + self.height
            && bottom > self.y
        {
            let (top, bottom) =
                self.rows((h.y - self.y).max(0.), (bottom - self.y).min(self.height));
            return Some((PaneLayout::Stacked, top, bottom));
        }
        None
    }

    pub(super) fn larger(self, other: Self) -> Self {
        if other.width > self.width || other.height > self.height {
            other
        } else {
            self
        }
    }

    pub(super) fn has_area(self) -> bool {
        self.width > 0. && self.height > 0.
    }

    pub(super) fn contiguous(self, hinge: Option<Self>) -> Self {
        self.separated(hinge).map_or(self, |(_, a, b)| a.larger(b))
    }
}
