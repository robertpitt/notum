use super::{click, quiet_action};
use crate::{PreviewFormat, color};
use gpui::{AnyElement, App, Div, Pixels, Window, div, prelude::*, px, rgb};
use gpui_kit::assets::IconName;
use gpui_kit::component::{Disableable, Selectable};

fn strip() -> Div {
    div()
        .h(px(35.))
        .px_1()
        .flex()
        .items_center()
        .gap_1()
        .bg(rgb(color::SURFACE))
        .rounded_full()
        .border_1()
        .border_color(rgb(color::RULE))
        .shadow_sm()
        .text_size(px(crate::metrics::DETAIL))
        .text_color(rgb(color::INK))
}

/// A control request. Navigation and persistence stay in the host.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DockAction {
    ToggleMenu,
    Format(PreviewFormat),
    Page(usize),
    Zoom(f32),
    ToggleRead,
}

/// Presentation state of the continuous document controls.
pub struct Dock {
    pub width: Pixels,
    pub current: usize,
    pub count: usize,
    pub at_start: bool,
    pub dimensions: Option<String>,
    pub zoom: f32,
    pub menu: bool,
    pub format: PreviewFormat,
}

impl Dock {
    /// Compose a width-aware set of controls using the host's supported preview formats.
    pub fn render(
        self,
        formats: &[PreviewFormat],
        dispatch: impl Fn(&DockAction, &mut Window, &mut App) + 'static,
    ) -> AnyElement {
        let dispatch = std::rc::Rc::new(dispatch);
        let send = |action| click(dispatch.clone(), action);
        let compact = self.width < px(340.);
        let narrow = self.width < px(280.);
        let top = self.current;
        let count = self.count;
        let dimensions = self.dimensions;
        let fit = (self.zoom - 1.).abs() < 0.001;
        let zoom = if fit {
            "Fit".to_owned()
        } else {
            format!("{:.0}%", self.zoom * 100.)
        };
        let divider = || div().h(px(17.)).w(px(1.)).bg(rgb(color::RULE));
        let icon = |id, icon, tip| quiet_action(id).icon(icon).tooltip(tip);
        let mut row = strip().child(
            quiet_action("format")
                .selected(self.menu)
                .label(self.format.label())
                .tooltip("Preview format")
                .on_click(send(DockAction::ToggleMenu)),
        );
        if self.format != PreviewFormat::Html {
            row = row
                .when(!compact, |dock| dock.child(divider()))
                .child(
                    icon("prev", IconName::ChevronUp, "Previous page")
                        .disabled(self.at_start)
                        .on_click(send(DockAction::Page(top.saturating_sub(1)))),
                )
                .child(if narrow {
                    format!("{}", top + 1)
                } else {
                    format!("{} / {count}", top + 1)
                })
                .child(
                    icon("next", IconName::ChevronDown, "Next page")
                        .disabled(top + 1 >= count)
                        .on_click(send(DockAction::Page(top + 1))),
                )
                .when_some(
                    dimensions.as_ref().filter(|_| self.width >= px(474.)),
                    |dock, label| {
                        dock.child(divider()).child(
                            div()
                                .px_1()
                                .text_color(rgb(color::SUBTLE))
                                .child(label.clone()),
                        )
                    },
                );
        }
        row = row
            .when(!compact, |dock| dock.child(divider()))
            .child(
                icon("out", IconName::Minus, "Zoom out")
                    .disabled(self.zoom <= 0.5)
                    .on_click(send(DockAction::Zoom(self.zoom - 0.1))),
            )
            .child(
                quiet_action("fit")
                    .label(zoom)
                    .tooltip(dimensions.map_or_else(
                        || "Fit width".to_owned(),
                        |label| format!("Fit widest page · Current sheet {label}"),
                    ))
                    .on_click(send(DockAction::Zoom(1.))),
            )
            .child(
                icon("in", IconName::Plus, "Zoom in")
                    .disabled(self.zoom >= 3.)
                    .on_click(send(DockAction::Zoom(self.zoom + 0.1))),
            )
            .when(!compact, |dock| {
                dock.child(divider()).child(
                    icon("read", IconName::Maximize, "Switch between Read and Split")
                        .on_click(send(DockAction::ToggleRead)),
                )
            });
        div()
            .absolute()
            .bottom(px(crate::DOCK_INSET))
            .flex()
            .flex_col()
            .gap_1()
            .items_center()
            .when(self.menu, |dock| {
                dock.child(strip().children(formats.iter().copied().map(|f| {
                    quiet_action(f.label())
                        .selected(f == self.format)
                        .label(f.label())
                        .on_click(send(DockAction::Format(f)))
                })))
            })
            .child(row)
            .into_any_element()
    }
}
