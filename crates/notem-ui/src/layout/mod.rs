//! Shared workspace decisions in logical pixels. Keep this module independent of GPUI.
mod geometry;
mod toolbar;
use geometry::extent;

// Measurements shared with GPUI's segment track and touch labels.
pub(crate) const SEGMENT_SPACING: f32 = 3.;
pub(crate) const TOUCH_SEGMENT_PADDING: f32 = 8.;

// Workspace thresholds after system and host reservations.
pub const DOCK_INSET: f32 = 12.;
pub const DOCK_CLEARANCE: f32 = Density::Touch.height() + DOCK_INSET;
const MEDIUM: f32 = 600.;
const EXPANDED: f32 = 1024.;
const MIN_COLUMN: f32 = 240.;
const MIN_ROW: f32 = 96.;

pub use geometry::{Insets, LayoutRect};
pub use toolbar::{FooterLayout, ToolbarAction, ToolbarLayout};

/// Visible editor panes. The layout preserves the selected mode across resizes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Write,
    Split,
    Read,
}

impl Mode {
    /// Conventional order in the mode switch.
    pub const ALL: [Self; 3] = [Self::Write, Self::Split, Self::Read];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Write => "Write",
            Self::Split => "Split",
            Self::Read => "Read",
        }
    }
}

/// Choose spacing by input method, independently of the OS.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Density {
    Compact,
    Touch,
}

impl Density {
    /// Full height including the mode switch track.
    #[must_use]
    pub const fn bar_height(self) -> f32 {
        self.height() + 2. * SEGMENT_SPACING
    }

    /// Standard non-interactive status strip height.
    #[must_use]
    pub const fn status_height(self) -> f32 {
        match self {
            Self::Touch => 32.,
            Self::Compact => 24.,
        }
    }

    /// Logical height of a standard control.
    #[must_use]
    pub const fn height(self) -> f32 {
        match self {
            Self::Compact => 28.,
            Self::Touch => 48.,
        }
    }
}

/// Input available in this window, independent of screen dimensions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputMethod {
    Pointer,
    Keyboard,
    Touch,
    /// Touch with a keyboard or pointer. Retain touch-sized targets.
    Hybrid,
}

impl InputMethod {
    #[must_use]
    pub const fn density(self) -> Density {
        match self {
            Self::Pointer | Self::Keyboard => Density::Compact,
            Self::Touch | Self::Hybrid => Density::Touch,
        }
    }
}

/// Transient window measurements in logical pixels, before subtracting any insets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiEnvironment {
    pub width: f32,
    pub height: f32,
    pub input: InputMethod,
    /// System cutouts and edge exclusions.
    pub safe_area: Insets,
    /// Bottom occlusion from the viewport edge, including the bottom safe area.
    pub keyboard_height: f32,
    /// Additional space occupied around the panes by bars, tabs and rails.
    pub chrome: Insets,
    /// System text multiplier. Values below one never reduce minimum sizes.
    pub text_scale: f32,
    /// Separating fold or hinge in viewport coordinates.
    pub hinge: Option<LayoutRect>,
    /// Total header width reserved for gaps, padding and custom host controls.
    pub toolbar_reserved: f32,
    /// Measured mode switch width including padding at the current text scale.
    pub modes_width: Option<f32>,
    /// False for continuous articles without page controls or a minimap.
    pub paginated: bool,
}

impl UiEnvironment {
    /// Start with an unobstructed window, unscaled text and estimated label widths.
    #[must_use]
    pub fn new(width: f32, height: f32, input: InputMethod) -> Self {
        Self {
            width,
            height,
            input,
            safe_area: Insets::default(),
            keyboard_height: 0.,
            chrome: Insets::default(),
            text_scale: 1.,
            hinge: None,
            toolbar_reserved: 0.,
            modes_width: None,
            paginated: true,
        }
    }

    /// Visible viewport before reserving the host's chrome or accounting for a fold.
    #[must_use]
    pub fn safe_bounds(&self) -> LayoutRect {
        LayoutRect {
            width: extent(self.width),
            height: extent(self.height),
            ..Default::default()
        }
        .inset(Insets {
            bottom: extent(self.safe_area.bottom).max(extent(self.keyboard_height)),
            ..self.safe_area
        })
    }
}

/// Host choices preserved when the viewport temporarily cannot accommodate them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutOptions {
    /// Preferred fraction for the source pane, initially one half.
    pub split_ratio: f32,
    /// Requested open sidebar width. Zero keeps navigation closed.
    pub sidebar_width: f32,
    /// Allow a minimap in Write mode. Disable for formats without page images.
    pub minimap: bool,
}

impl Default for LayoutOptions {
    fn default() -> Self {
        Self {
            split_ratio: 0.5,
            sidebar_width: 0.,
            minimap: true,
        }
    }
}

/// How navigation opens, independently of whether it is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavigationLayout {
    Drawer,
    Sidebar,
}

/// Presentation for transient commands and settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelPresentation {
    Sheet,
    Dialog,
}

/// Arrangement of the main document panes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaneLayout {
    Single,
    Stacked,
    SideBySide,
}

/// A stateless placement plan. Hidden surfaces have no rectangle. A visible
/// surface can have zero extent while a window is minimized or fully obscured.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorkspaceLayout {
    pub density: Density,
    pub navigation: NavigationLayout,
    /// Space occupied by open, persistent navigation. Drawers overlay the body.
    pub sidebar: Option<LayoutRect>,
    pub panels: PanelPresentation,
    /// Contiguous body area for transient panels, excluding any persistent sidebar.
    pub panel_region: LayoutRect,
    /// Contiguous safe area in which to anchor the header before host padding.
    pub toolbar_region: LayoutRect,
    /// Horizontal padding per side already deducted from the action budget.
    pub header_padding: f32,
    pub toolbar: ToolbarLayout,
    pub footer: FooterLayout,
    minimum_extent: f32,
    pub panes: PaneLayout,
    pub source: Option<LayoutRect>,
    pub preview: Option<LayoutRect>,
    pub minimap: Option<LayoutRect>,
}

impl WorkspaceLayout {
    /// Lower bound for a draggable pane along the split axis. A single
    /// surface has no divider. A separating hinge fixes the divider position.
    #[must_use]
    pub fn minimum_pane_extent(&self) -> f32 {
        self.minimum_extent
    }

    /// Recompute on resize, input change or new measurements. No document state is needed.
    ///
    /// ```
    /// use notem_ui::{InputMethod, Mode, PaneLayout, UiEnvironment, WorkspaceLayout};
    /// let mut env = UiEnvironment::new(390., 844., InputMethod::Touch);
    /// let options = Default::default();
    /// let phone = WorkspaceLayout::resolve(&env, &options, Mode::Split);
    /// assert_eq!(phone.panes, PaneLayout::Stacked);
    /// env.width = 844.;
    /// env.height = 390.;
    /// let rotated = WorkspaceLayout::resolve(&env, &options, Mode::Split);
    /// assert_eq!(rotated.panes, PaneLayout::SideBySide);
    /// ```
    #[must_use]
    pub fn resolve(env: &UiEnvironment, options: &LayoutOptions, mode: Mode) -> Self {
        let density = env.input.density();
        let scale = extent(env.text_scale).max(1.);
        let safe = env.safe_bounds();
        // The header sits above the body and can span the sidebar.
        let header = safe.contiguous(env.hinge);
        let available = (header.width - extent(env.toolbar_reserved)).max(0.);
        let header_padding = if available >= 340. { 6. } else { 0. };
        let toolbar = ToolbarLayout::resolve(
            available - 2. * header_padding,
            density,
            scale,
            env.modes_width,
        );
        let mut body = safe.inset(env.chrome);
        // Keep overlays on one side of a fold. Split can use both sides
        // when each has room for a pane along the separating axis.
        let divider = body.separated(env.hinge);
        if let Some((_, first, second)) = divider {
            body = first.larger(second);
        }
        let divider = divider.filter(|(axis, a, b)| {
            mode == Mode::Split
                && match axis {
                    PaneLayout::SideBySide => a.width.min(b.width) >= MIN_COLUMN * scale,
                    PaneLayout::Stacked => a.height.min(b.height) >= MIN_ROW * scale,
                    PaneLayout::Single => false,
                }
        });
        let (navigation, sidebar) =
            body.navigation(options.sidebar_width, scale, divider.is_some());
        let wide = body.width >= MEDIUM * scale;
        let mut plan = Self {
            density,
            toolbar,
            toolbar_region: header,
            header_padding,
            footer: FooterLayout::resolve(header.width, mode, env.paginated, scale),
            minimum_extent: 0.,
            panel_region: body,
            sidebar,
            navigation,
            panels: if wide {
                PanelPresentation::Dialog
            } else {
                PanelPresentation::Sheet
            },
            panes: PaneLayout::Single,
            source: None,
            preview: None,
            minimap: None,
        };
        match mode {
            Mode::Read => plan.preview = Some(body),
            Mode::Write => {
                if wide && env.paginated && options.minimap && body.has_area() {
                    let edge = body.width - (body.width * 0.12).clamp(90., 148.);
                    let (source, map) = body.columns(edge, edge);
                    plan.minimap = Some(map);
                    plan.source = Some(source);
                } else {
                    plan.source = Some(body);
                }
            }
            Mode::Split => {
                let (axis, source, preview) =
                    divider.unwrap_or_else(|| body.split(options.split_ratio, scale));
                plan.minimum_extent = match axis {
                    PaneLayout::SideBySide => {
                        (MIN_COLUMN * scale).min(source.width).min(preview.width)
                    }
                    PaneLayout::Stacked => (MIN_ROW * scale).min(source.height).min(preview.height),
                    PaneLayout::Single => 0.,
                };
                plan.panes = axis;
                plan.source = Some(source);
                plan.preview = Some(preview);
            }
        }
        plan
    }
}

impl LayoutRect {
    fn navigation(
        &mut self,
        requested: f32,
        scale: f32,
        across_fold: bool,
    ) -> (NavigationLayout, Option<Self>) {
        let width = extent(requested);
        if across_fold || self.width < EXPANDED * scale || self.width - width < MEDIUM * scale {
            return (NavigationLayout::Drawer, None);
        }
        if width == 0. {
            return (NavigationLayout::Sidebar, None);
        }
        let (sidebar, remainder) = self.columns(width, width);
        *self = remainder;
        (NavigationLayout::Sidebar, Some(sidebar))
    }

    fn split(self, ratio: f32, scale: f32) -> (PaneLayout, Self, Self) {
        let ratio = if ratio.is_finite() {
            ratio.clamp(0., 1.)
        } else {
            0.5
        };
        let edge = |length: f32, minimum: f32| {
            // Share the shortage evenly when neither arrangement can fit.
            let limit = (minimum * scale).min(length / 2.);
            (length * ratio).clamp(limit, length - limit)
        };
        // In a short window (e.g. with the keyboard raised), allow two
        // minimum-width columns instead of two unusably short rows.
        if self.width >= MEDIUM * scale
            || (self.width >= 2. * MIN_COLUMN * scale && self.height < 2. * MIN_ROW * scale)
        {
            let x = edge(self.width, MIN_COLUMN);
            let (source, preview) = self.columns(x, x);
            (PaneLayout::SideBySide, source, preview)
        } else {
            let y = edge(self.height, MIN_ROW);
            let (source, preview) = self.rows(y, y);
            (PaneLayout::Stacked, source, preview)
        }
    }
}
