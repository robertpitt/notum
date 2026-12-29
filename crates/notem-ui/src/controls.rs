use crate::color::*;
use crate::layout::{SEGMENT_SPACING, TOUCH_SEGMENT_PADDING};
use crate::{Density, Icon, Mode};
use gpui::{
    Animation, AnimationExt as _, Div, ElementId, FontWeight, Role, SharedString, Stateful, div,
    prelude::*, px, relative, rgb,
};
use std::time::Duration;

/// Logical sizes used by the GPUI hosts, independent of manuscript typography.
pub mod metrics {
    pub const TITLE: f32 = 17.;
    pub const CONTROL: f32 = 15.;
    pub const LABEL: f32 = 14.;
    pub const DETAIL: f32 = 13.;
    pub const GAP: f32 = 8.;
    pub const MODE_MIN: f32 = 86.;
    pub const TOUCH_HEADER: f32 = 2. * crate::Density::Touch.height();
    pub const PAPER_GUTTER: f32 = 10.;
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
        .text_size(px(if density == Density::Touch {
            metrics::CONTROL
        } else {
            metrics::DETAIL
        }))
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
        .gap(px(SEGMENT_SPACING))
        .items_center()
        .p(px(SEGMENT_SPACING))
        .rounded_lg()
        .bg(rgb(TRACK))
}

/// One segment. Compose a subset of [Mode::ALL] if space is limited.
pub fn mode_button(mode: Mode, active: Mode, density: Density) -> Stateful<Div> {
    let selected = mode == active;
    let touch = density == Density::Touch;
    let color = if selected { ACCENT } else { SUBTLE };
    let glyph = match mode {
        Mode::Write => Icon::Write,
        Mode::Split => Icon::Split,
        Mode::Read => Icon::Read,
    };
    div()
        .id(mode.label())
        .role(Role::Button)
        .aria_label(mode.label())
        .aria_selected(selected)
        .on_any_mouse_down(|_, window, _| window.prevent_default())
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .cursor_pointer()
        .text_color(rgb(color))
        .text_size(px(metrics::LABEL))
        .font_weight(if selected {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .when(touch, |el| {
            el.flex_1()
                .min_w(px(metrics::MODE_MIN))
                .max_w(px(156.))
                .h(px(density.height()))
                .child(glyph.sized(color, 18.))
        })
        .when(!touch, |el| el.h(px(34.)).px(px(12.)))
        .hover(|el| el.bg(rgb(HOVER)))
        .active(|el| el.bg(rgb(PRESSED)))
        .child(mode.label())
        .when(selected, |el| {
            el.child(
                div()
                    .absolute()
                    .bottom_0()
                    .left(relative(0.1))
                    .w(relative(0.8))
                    .h(px(2.))
                    .rounded_full()
                    .bg(rgb(ACCENT))
                    .with_animation(
                        "mode-underline",
                        Animation::new(Duration::from_millis(140)),
                        |line, t| line.opacity(0.35 + t * 0.65),
                    ),
            )
        })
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
                .px(px(TOUCH_SEGMENT_PADDING))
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
