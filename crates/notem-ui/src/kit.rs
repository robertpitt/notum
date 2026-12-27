//! Components for GPUI Kit hosts (desktop and web). Mobile uses the core
//! components without requiring an additional platform backend.
use crate::color::*;
use gpui::{
    App, ClickEvent, ElementId, Entity, SharedString, Window, prelude::*, px, relative, rgb,
};
use gpui_kit::component::{
    IconName, Selectable, Sizable, TitleBar,
    button::{Button, ButtonVariants},
    input::{Editor, EditorState, Input, InputState},
    switch::Switch,
};

/// Host title bar with space for the native window controls.
pub fn title_bar() -> TitleBar {
    TitleBar::new()
        .h(px(44.))
        .bg(rgb(CHROME))
        .border_b_1()
        .border_color(rgb(RULE))
}

/// A code surface backed by the caller's editable state.
pub fn source_editor(state: &Entity<EditorState>, font: &'static str, size: f32) -> Editor {
    Editor::new(state)
        .bordered(false)
        .appearance(false)
        .h(relative(1.))
        .font_family(font)
        .text_size(px(size))
        .aria_label("Notum source")
}

/// A compact icon or text action with a tooltip supplied by the host.
pub fn tool(id: impl Into<ElementId>, tip: impl Into<SharedString>) -> Button {
    Button::new(id).small().ghost().tooltip(tip)
}

/// A small control for the page dock and status line.
pub fn quiet_action(id: impl Into<ElementId>) -> Button {
    Button::new(id).xsmall().ghost()
}

/// A labelled settings switch.
pub fn toggle(title: &'static str, checked: bool) -> Switch {
    Switch::new(title)
        .accessibility_label(title)
        .checked(checked)
        .color(rgb(ACCENT))
}

mod dock;
pub use dock::{Dock, DockAction};

/// A navigation rail action; expose the selected section to keyboard and pointer users.
pub fn rail_tool(
    id: impl Into<ElementId>,
    icon: IconName,
    tip: impl Into<SharedString>,
    active: bool,
) -> Button {
    Button::new(id)
        .ghost()
        .icon(icon)
        .tooltip(tip)
        .selected(active)
}

/// An accessible filter field for a palette or list.
pub fn search(state: &Entity<InputState>, label: &'static str) -> Input {
    Input::new(state).aria_label(label)
}

mod shortcuts;
pub use shortcuts::{Shortcut, ShortcutAction, ShortcutPanel};

mod navigation;
pub use navigation::{file_row, heading_row, settings_link, settings_sidebar};

/// Bind one request to a shared event sink.
fn click<A: 'static>(
    dispatch: std::rc::Rc<impl Fn(&A, &mut Window, &mut App) + 'static>,
    action: A,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |_, window, cx| dispatch(&action, window, cx)
}
