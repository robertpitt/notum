//! Layout surfaces for document workspaces. All controls are composable:
//! their event handlers and children are supplied by the host.
use crate::{Density, bar, color::*, row};
use gpui::{
    Div, ElementId, FontWeight, MouseButton, ScrollHandle, Stateful, div, prelude::*, px, relative,
    rgb, rgba,
};

/// Base surface for an editor window.
pub fn workspace() -> Div {
    div()
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .bg(rgb(SURFACE))
        .text_color(rgb(INK))
}

/// A horizontal group with the document title and actions balanced around the mode switch.
pub fn toolbar(
    leading: impl IntoElement,
    modes: impl IntoElement,
    trailing: impl IntoElement,
) -> Div {
    div()
        .size_full()
        .flex()
        .items_center()
        .pr_3()
        .gap_2()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .relative()
                .flex()
                .items_center()
                .child(leading),
        )
        .child(modes)
        .child(
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_end()
                .gap_2()
                .child(trailing),
        )
}

/// A document label and its unsaved marker, sized independently of the title length.
pub fn document_name(name: String, dirty: bool) -> Stateful<Div> {
    div()
        .id("document-name")
        .flex()
        .items_center()
        .gap_2()
        .min_w_0()
        .text_sm()
        .text_color(rgb(INK))
        .child(div().min_w_0().truncate().child(name))
        .when(dirty, |el| el.child(dirty_mark()))
}

fn dirty_mark() -> Div {
    div()
        .size(px(6.))
        .flex_shrink_0()
        .rounded_full()
        .bg(rgb(MARK))
}

/// A scrollable row of open documents. The owning app keeps the scroll position.
pub fn tab_strip(scroll: &ScrollHandle, density: Density) -> Stateful<Div> {
    bar(density.height() + 1.)
        .id("document-tabs")
        .role(gpui::Role::TabList)
        .overflow_x_scroll()
        .track_scroll(scroll)
        .bg(rgb(PANEL))
        .border_b_1()
        .border_color(rgb(RULE))
}

/// A tab body. Append a close button after the title if the document can be closed.
pub fn tab(id: impl Into<ElementId>, name: String, selected: bool, dirty: bool) -> Stateful<Div> {
    div()
        .id(id)
        .role(gpui::Role::Tab)
        .aria_label(name.clone())
        .aria_selected(selected)
        .flex()
        .items_center()
        .h_full()
        .flex_shrink_0()
        .max_w(px(190.))
        .min_w(px(104.))
        .pl_2()
        .pr_1()
        .gap_1()
        .cursor_pointer()
        .border_r_1()
        .border_color(rgb(RULE))
        .when(selected, |el| {
            el.bg(rgb(SURFACE))
                .text_color(rgb(STRONG))
                .border_b_2()
                .border_color(rgb(MARK))
        })
        .when(!selected, |el| {
            el.text_color(rgb(SUBTLE)).hover(|el| el.bg(rgb(HOVER)))
        })
        .when(dirty, |el| el.child(dirty_mark()))
        .child(div().min_w_0().flex_1().text_xs().truncate().child(name))
}

/// A small affordance within a row, e.g. a disclosure arrow or close button.
pub fn inline_button(id: impl Into<ElementId>, label: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .role(gpui::Role::Button)
        .aria_label(label)
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .size(px(18.))
        .rounded_sm()
        .hover(|el| el.bg(rgb(PRESSED)))
}

/// A permanent vertical strip of section buttons.
pub fn rail(width: f32) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .w(px(width))
        .h_full()
        .flex_shrink_0()
        .py_2()
        .gap_1()
        .bg(rgb(CHROME))
        .border_r_1()
        .border_color(rgb(RULE))
}

/// A docked sidebar or settings navigation surface.
pub fn panel(width: f32) -> Div {
    div()
        .w(px(width))
        .h_full()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .bg(rgb(PANEL))
        .border_r_1()
        .border_color(rgb(RULE))
        .p_2()
}

/// Title and optional trailing action for a sidebar.
pub fn panel_title(title: &'static str) -> Div {
    div()
        .h(px(35.))
        .flex_shrink_0()
        .mb_2()
        .pl_2()
        .border_b_1()
        .border_color(rgb(RULE))
        .flex()
        .items_center()
        .justify_between()
        .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
}

/// Floating panel over the document; does not affect the editor's width.
pub fn panel_overlay(left: f32, width: f32) -> Stateful<Div> {
    div()
        .id("sidebar-overlay")
        .absolute()
        .left(px(left))
        .top_0()
        .bottom_0()
        .w(px(width))
        .occlude()
        .shadow_lg()
}

/// Muted label for a group of document or navigation commands.
pub fn caption(text: impl IntoElement) -> Div {
    div()
        .pl_2()
        .py_1()
        .text_xs()
        .text_color(rgb(SUBTLE))
        .child(text)
}

/// Diagnostic and document information along the bottom of the window.
pub fn status_bar() -> Div {
    bar(29.)
        .gap_2()
        .px_2()
        .bg(rgb(PANEL))
        .border_t_1()
        .border_color(rgb(RULE))
        .text_xs()
        .text_color(rgb(SUBTLE))
}

/// Truncate long diagnostics so status actions remain available.
pub fn status_message(message: String, error: bool) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .truncate()
        .text_color(rgb(if error { ERROR } else { WARNING }))
        .child(message)
}

/// Stable width prevents build progress from shifting the caret readout.
pub fn build_status(text: String) -> Div {
    div().min_w(px(112.)).flex().justify_end().child(text)
}

/// Modal backdrop. The host binds dismissal and focus restoration.
pub fn scrim(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .absolute()
        .inset_0()
        .flex()
        .items_start()
        .justify_center()
        .occlude()
        .bg(rgba(0x19173425))
}

/// Inset command surface. Mouse events inside stay off the dismissible backdrop.
pub fn command_panel() -> Stateful<Div> {
    div()
        .id("command-surface")
        .w(px(570.))
        .max_w(relative(0.92))
        .flex()
        .flex_col()
        .p_2()
        .bg(rgb(SURFACE))
        .border_1()
        .border_color(rgb(RULE))
        .rounded_xl()
        .shadow_lg()
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

/// Search results beneath a palette input.
pub fn command_list(scroll: &ScrollHandle) -> Stateful<Div> {
    div()
        .id("commands")
        .role(gpui::Role::ListBox)
        .max_h(px(300.))
        .mt_1()
        .overflow_y_scroll()
        .track_scroll(scroll)
}

/// A command label with optional keyboard hint.
pub fn command_row(
    index: usize,
    label: String,
    hint: Option<String>,
    selected: bool,
    density: Density,
) -> Stateful<Div> {
    row(("choice", index), selected, density)
        .role(gpui::Role::ListBoxOption)
        .aria_label(label.clone())
        .flex_shrink_0()
        .child(div().flex_1().min_w_0().truncate().child(label))
        .when_some(hint, |el, hint| {
            el.child(div().text_xs().text_color(rgb(SUBTLE)).child(hint))
        })
}

/// A settings row that keeps the control beside its title and explanation.
pub fn setting(title: &'static str, description: &'static str, control: impl IntoElement) -> Div {
    div()
        .w_full()
        .flex()
        .items_center()
        .gap_5()
        .py_4()
        .border_b_1()
        .border_color(rgb(RULE))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(div().font_weight(FontWeight::MEDIUM).child(title))
                .child(div().text_sm().text_color(rgb(SUBTLE)).child(description)),
        )
        .child(div().flex_shrink_0().text_sm().child(control))
}

/// Stepper with equal space reserved for the value at either limit.
pub fn stepper(value: String, decrease: impl IntoElement, increase: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .border_1()
        .border_color(rgb(RULE))
        .rounded_md()
        .child(decrease)
        .child(div().w(px(70.)).text_center().child(value))
        .child(increase)
}

/// Heading and content column for a settings page.
pub fn settings_page(title: &'static str, fill: bool) -> Div {
    div()
        .w_full()
        .when(fill, |el| el.h_full())
        .max_w(px(740.))
        .flex()
        .flex_col()
        .child(
            div()
                .text_xl()
                .font_weight(FontWeight::SEMIBOLD)
                .pb_4()
                .border_b_1()
                .border_color(rgb(RULE))
                .child(title),
        )
}
