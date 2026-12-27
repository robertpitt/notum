//! Navigation components for the desktop and web layouts.
use crate::{Density::Compact, Heading, color::*, inline_button, row};
use gpui::{App, ClickEvent, Div, ElementId, Stateful, Window, div, prelude::*, px, rgb};
use gpui_kit::component::{Icon, IconName, Sizable, tooltip::Tooltip};

/// A single file or directory. `expanded` is absent for leaf nodes.
pub fn file_row(
    id: impl Into<ElementId>,
    label: String,
    active: bool,
    depth: usize,
    expanded: Option<bool>,
) -> Stateful<Div> {
    let icon = match expanded {
        Some(true) => IconName::FolderOpen,
        Some(false) => IconName::Folder,
        None => IconName::FileText,
    };
    row(id, active, Compact)
        .pl(px(5. + 13. * depth.min(9) as f32))
        .when_some(expanded, |el, open| el.aria_expanded(open))
        .child(div().w(px(11.)).when_some(expanded, |el, open| {
            el.child(Icon::new(disclosure(open)).xsmall())
        }))
        .child(Icon::new(icon).small())
        .child(div().flex_1().truncate().child(label))
}

fn disclosure(open: bool) -> IconName {
    if open {
        IconName::ChevronDown
    } else {
        IconName::ChevronRight
    }
}

/// A numbered outline item. Expanding a branch is independent from navigating to it.
pub fn heading_row(
    index: usize,
    entry: &Heading,
    active: bool,
    expanded: Option<bool>,
    toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let marker = if let Some(open) = expanded {
        inline_button(("toggle-heading", index), "Toggle heading")
            .aria_expanded(open)
            .child(Icon::new(disclosure(open)).small())
            .on_click(move |event, window, cx| {
                cx.stop_propagation();
                toggle(event, window, cx)
            })
            .into_any_element()
    } else {
        div()
            .w(px(18.))
            .flex()
            .justify_center()
            .text_color(rgb(SUBTLE))
            .child(Icon::new(IconName::Menu).xsmall())
            .into_any_element()
    };
    let tip = format!("{}  ·  Line {}", entry.title, entry.line + 1);
    row(("heading", index), active, Compact)
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        .pl(px(3. + 12. * entry.depth.min(8) as f32))
        .gap_1()
        .child(marker)
        .child(div().flex_1().truncate().child(entry.title.clone()))
        .child(
            div()
                .text_xs()
                .text_color(rgb(SUBTLE))
                .child((entry.page + 1).to_string()),
        )
}

/// Section switcher in a settings sidebar.
pub fn settings_link(
    label: &'static str,
    icon: gpui_kit::assets::IconName,
    selected: bool,
) -> Stateful<Div> {
    row(label, selected, Compact)
        .h(px(35.))
        .when(selected, |el| {
            el.bg(rgb(SURFACE)).shadow_sm().text_color(rgb(ACCENT))
        })
        .child(Icon::new(icon).small())
        .child(label)
}

/// The top of a settings sidebar carries a persistent route to the document.
pub fn settings_sidebar(back: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Div {
    crate::panel(202.).gap_1().p_3().child(
        div()
            .mb_1()
            .pb_2()
            .border_b_1()
            .border_color(rgb(RULE))
            .child(
                row("back", false, Compact)
                    .h(px(35.))
                    .text_color(rgb(ACCENT))
                    .child(Icon::new(IconName::ChevronLeft).small())
                    .child("Back to document")
                    .on_click(back),
            ),
    )
}
