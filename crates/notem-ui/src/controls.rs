use crate::color::*;
use gpui::{Div, ElementId, FontWeight, Role, SharedString, Stateful, div, prelude::*, px, rgb};

/// Visible editor panes. Hosts choose how to arrange a split.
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
    /// Logical height of a standard control.
    #[must_use]
    pub const fn height(self) -> f32 {
        match self {
            Self::Compact => 28.,
            Self::Touch => 48.,
        }
    }
}

/// Visual emphasis. For unavailable actions, use Muted and omit the click listener.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Tone {
    Plain,
    Primary,
    Selected,
    Muted,
}

/// Horizontal control surface. The host supplies outer spacing and dividers.
pub fn bar(height: f32) -> Div {
    div()
        .w_full()
        .h(px(height))
        .flex_none()
        .flex()
        .items_center()
        .bg(rgb(SURFACE))
        .text_color(rgb(INK))
}

fn button(
    id: impl Into<ElementId>,
    label: SharedString,
    tone: Tone,
    density: Density,
) -> Stateful<Div> {
    let base = div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        // A title-bar action must not transfer focus from the editor to the
        // window or start a drag. Keep the selection and input connection live.
        .on_any_mouse_down(|_, window, _| window.prevent_default())
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .text_size(px(if density == Density::Touch { 14. } else { 13. }))
        .font_weight(FontWeight::MEDIUM)
        .min_w(px(density.height()))
        .h(px(density.height()))
        .rounded(px(if density == Density::Touch { 12. } else { 6. }));
    match tone {
        Tone::Muted => base.text_color(rgb(MUTED)),
        Tone::Primary => base
            .cursor_pointer()
            .bg(rgb(ACCENT))
            .text_color(rgb(SURFACE))
            .hover(|el| el.bg(rgb(STRONG)))
            .active(|el| el.bg(rgb(STRONG))),
        Tone::Plain | Tone::Selected => base
            .cursor_pointer()
            .text_color(rgb(INK))
            .when(tone == Tone::Selected, |el| {
                el.bg(rgb(SELECTED)).text_color(rgb(ACCENT))
            })
            .when(tone == Tone::Plain, |el| el.hover(|el| el.bg(rgb(HOVER))))
            .active(|el| el.bg(rgb(PRESSED))),
    }
}

/// A labelled action. Bind its click and keyboard shortcut in the host.
pub fn action(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    tone: Tone,
    density: Density,
) -> Stateful<Div> {
    let label = label.into();
    button(id, label.clone(), tone, density)
        .px(px(if density == Density::Touch { 10. } else { 8. }))
        .child(label)
}

/// A square accessible button. Add the glyph as a child.
pub fn icon_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    tone: Tone,
    density: Density,
) -> Stateful<Div> {
    button(id, label.into(), tone, density).w(px(density.height()))
}

/// Track for a group of mutually exclusive options.
pub fn segments() -> Div {
    div()
        .flex_none()
        .flex()
        .gap(px(3.))
        .items_center()
        .p(px(3.))
        .rounded_lg()
        .bg(rgb(TRACK))
}

/// One segment. Compose a subset of [Mode::ALL] if space is limited.
pub fn mode_button(mode: Mode, active: Mode, density: Density) -> Stateful<Div> {
    segment(mode.label(), mode == active, density)
}

/// One text segment in a group such as preview format or editor mode.
pub fn segment(label: &'static str, selected: bool, density: Density) -> Stateful<Div> {
    div()
        .id(label)
        .role(Role::Button)
        .aria_label(label)
        .aria_selected(selected)
        .on_any_mouse_down(|_, window, _| window.prevent_default())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .when(density == Density::Touch, |el| {
            el.h(px(density.height()))
                .min_w(px(density.height()))
                .px(px(8.))
                .text_size(px(14.))
        })
        .when(density == Density::Compact, |el| el.px_3().py_1().text_sm())
        .rounded_md()
        .cursor_pointer()
        .when(selected, |el| {
            el.bg(rgb(SURFACE)).text_color(rgb(INK)).shadow_sm()
        })
        .when(!selected, |el| {
            el.text_color(rgb(SUBTLE))
                .hover(|el| el.bg(rgb(HOVER)))
                .active(|el| el.bg(rgb(PRESSED)))
        })
        .child(label)
}

/// A single navigable row in a menu, sidebar, or document list.
pub fn row(id: impl Into<ElementId>, active: bool, density: Density) -> Stateful<Div> {
    div()
        .id(id)
        .aria_selected(active)
        .flex()
        .items_center()
        .gap_2()
        .w_full()
        .h(px(density.height()))
        .px_2()
        .rounded_md()
        .cursor_pointer()
        .text_sm()
        .when(active, |el| el.bg(rgb(SELECTED)).text_color(rgb(ACCENT)))
        .when(!active, |el| {
            el.hover(|el| el.bg(rgb(HOVER)))
                .active(|el| el.bg(rgb(PRESSED)))
        })
}
