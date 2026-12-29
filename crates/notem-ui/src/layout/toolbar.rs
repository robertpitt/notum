use super::{Density, Mode, SEGMENT_SPACING, TOUCH_SEGMENT_PADDING};

/// A header action or group. Hosts bind these to their own commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolbarAction {
    /// Opens the menu containing every displaced action.
    More,
    /// Save the active document.
    Save,
    /// The entire Write, Split, Read switch.
    Modes,
    /// Open or select the handbook.
    Help,
    /// Open an existing document.
    Open,
    /// Create a document.
    New,
    /// Switch documents.
    Documents,
    /// Export the active document.
    Export,
}

impl ToolbarAction {
    /// Retention priority, independent of visual or keyboard traversal order.
    pub const ALL: [Self; 8] = [
        Self::More,
        Self::Save,
        Self::Help,
        Self::Modes,
        Self::Open,
        Self::New,
        Self::Documents,
        Self::Export,
    ];
}

/// Placement of header actions in a single row of adjacent square buttons
/// and one mode switch. Hosts reserve outer padding and gaps before resolving.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToolbarLayout {
    visible: usize,
    scroll: bool,
}

impl ToolbarLayout {
    pub(super) fn resolve(
        width: f32,
        density: Density,
        scale: f32,
        modes_width: Option<f32>,
    ) -> Self {
        let target = density.height();
        // One gap between segments and two padded ends. A measured
        // switch already includes text scaling and all internal spacing.
        let count = Mode::ALL.len() as f32;
        let track = (count + 1.) * SEGMENT_SPACING;
        let modes = modes_width
            .filter(|w| w.is_finite() && *w > 0.)
            .unwrap_or_else(|| {
                let padding = match density {
                    Density::Touch => TOUCH_SEGMENT_PADDING,
                    Density::Compact => 12., // px_3 at the default 16 px rem
                };
                track + count * (2. * padding + 40. * scale)
            })
            .max(count * target + track);

        // Touch hosts put Help beside the document title in the status row.
        // Stop at the first displaced item so growing the window never
        // removes a previously visible command. More always stays reachable.
        let mut used = target;
        let mut visible = 1;
        for action in &ToolbarAction::ALL[1..] {
            used += match action {
                ToolbarAction::Help if density == Density::Touch => 0.,
                ToolbarAction::Modes => modes,
                _ => target,
            };
            if used > width {
                break;
            }
            visible += 1;
        }
        Self {
            visible,
            scroll: width < target,
        }
    }

    /// Whether to render this action directly in the header.
    #[must_use]
    pub fn shows(self, action: ToolbarAction) -> bool {
        ToolbarAction::ALL[..self.visible].contains(&action)
    }

    /// Whether the host should expose this action in the More menu.
    #[must_use]
    pub fn overflows(self, action: ToolbarAction) -> bool {
        !self.shows(action)
    }

    /// The row cannot fit even More. Keep its full target and allow scrolling.
    #[must_use]
    pub const fn needs_scroll(self) -> bool {
        self.scroll
    }
}

/// Action groups for the touch footer. Hosts provide the commands.
/// In a narrow split, page commands stay available through More.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FooterLayout {
    pub editing: bool,
    pub reading: bool,
    pub formatting: bool,
    pub tools: bool,
    pub page_count: bool,
    pub fit: bool,
    /// Horizontal inset on each side of the footer.
    pub padding: f32,
}

impl FooterLayout {
    pub(super) fn resolve(width: f32, mode: Mode, paginated: bool, scale: f32) -> Self {
        let room = width / scale;
        let editing = mode != Mode::Read;
        let reading = paginated && (mode == Mode::Read || (mode == Mode::Split && room >= 770.));
        Self {
            editing,
            reading,
            formatting: editing && room >= 345.,
            tools: editing && room >= 560.,
            page_count: reading && room >= 345.,
            fit: reading && room >= 422.,
            padding: if room >= 360. { 10. } else { 2. },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Density::*, ToolbarAction::*, ToolbarLayout};

    #[test]
    fn more_remains_reachable_at_the_smallest_widths() {
        for density in [Touch, Compact] {
            let width = density.height();
            let narrow = ToolbarLayout::resolve(width - 0.5, density, 1., None);
            assert!(narrow.needs_scroll());
            assert!(narrow.shows(More));
            assert!(narrow.overflows(Save));
            assert!(narrow.overflows(Modes));
            assert!(!ToolbarLayout::resolve(width, density, 1., None).needs_scroll());
        }
    }

    #[test]
    fn measured_modes_move_as_one_group_without_scaling_twice() {
        // More, Save, and a 210 px measured mode switch.
        let resolve = |width| ToolbarLayout::resolve(width, Touch, 2., Some(210.));
        assert!(resolve(305.5).overflows(Modes));
        let exact = resolve(306.);
        assert!(exact.shows(Save));
        assert!(exact.shows(Modes));
        assert!(exact.overflows(Open));
        assert!(resolve(354.).shows(Open));
        assert!(resolve(402.).shows(New));
        assert!(resolve(450.).shows(Documents));
        assert!(resolve(498.).shows(Export));
        let narrow = ToolbarLayout::resolve(200., Compact, 1., None);
        assert!(narrow.shows(Help) && narrow.overflows(Modes));
    }

    #[test]
    fn fallback_reserves_space_for_large_text_and_touch_targets() {
        let phone = ToolbarLayout::resolve(320., Touch, 1., None);
        assert!(phone.shows(Modes));
        for invalid in [0., -10., f32::NAN, f32::INFINITY] {
            assert_eq!(
                ToolbarLayout::resolve(320., Touch, 1., Some(invalid)),
                phone
            );
        }
        assert!(ToolbarLayout::resolve(320., Touch, 2., None).overflows(Modes));
        assert!(ToolbarLayout::resolve(250., Touch, 1., Some(100.)).overflows(Modes));
    }
}
