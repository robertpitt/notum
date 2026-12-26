use super::*;
use gpui_kit::component::{Disableable, Selectable};

fn strip() -> Div {
    div()
        .h(px(35.))
        .px_1()
        .flex()
        .items_center()
        .gap_1()
        .bg(rgb(0xffffff))
        .rounded_lg()
        .shadow_md()
        .text_xs()
        .text_color(rgb(0x25253c))
}

impl Preview {
    pub(super) fn controls(&self, cx: &mut Context<Self>) -> AnyElement {
        let compact = self.viewport.size.width < px(340.);
        let narrow = self.viewport.size.width < px(280.);
        let top = self.current;
        let dimensions = self
            .pages
            .get(top)
            .filter(|_| self.format != Format::Html)
            .map(Page::dimensions);
        let count = self.pages.len();
        let start = self.list.logical_scroll_top();
        let at_start = start.item_ix == 0 && start.offset_in_item < px(1.);
        let fit = (self.zoom - 1.).abs() < 0.001;
        let zoom = if fit {
            "Fit".to_owned()
        } else {
            format!("{:.0}%", self.zoom * 100.)
        };
        let divider = || div().h(px(17.)).w(px(1.)).bg(rgb(0xd9d9e4));
        let icon = |id, icon, tip| Button::new(id).xsmall().ghost().icon(icon).tooltip(tip);
        let mut row = strip().child(
            Button::new("format")
                .xsmall()
                .ghost()
                .selected(self.menu)
                .label(self.format.label())
                .tooltip("Preview format")
                .on_click(cx.listener(|view, _, _, cx| {
                    view.menu = !view.menu;
                    cx.notify();
                })),
        );
        if self.format != Format::Html {
            row = row
                .when(!compact, |dock| dock.child(divider()))
                .child(
                    icon("prev", IconName::ChevronUp, "Previous page")
                        .disabled(at_start)
                        .on_click(
                            cx.listener(move |view, _, _, cx| view.jump(top.saturating_sub(1), cx)),
                        ),
                )
                .child(if narrow {
                    format!("{}", top + 1)
                } else {
                    format!("{} / {count}", top + 1)
                })
                .child(
                    icon("next", IconName::ChevronDown, "Next page")
                        .disabled(top + 1 >= count)
                        .on_click(cx.listener(move |view, _, _, cx| view.jump(top + 1, cx))),
                )
                .when_some(
                    dimensions
                        .as_ref()
                        .filter(|_| self.viewport.size.width >= px(474.)),
                    |dock, label| {
                        dock.child(divider())
                            .child(div().px_1().text_color(rgb(0x53546b)).child(label.clone()))
                    },
                );
        }
        row = row
            .when(!compact, |dock| dock.child(divider()))
            .child(
                icon("out", IconName::Minus, "Zoom out")
                    .disabled(self.zoom <= 0.5)
                    .on_click(cx.listener(|view, _, _, cx| view.set_zoom(view.zoom - 0.1, cx))),
            )
            .child(
                Button::new("fit")
                    .xsmall()
                    .ghost()
                    .label(zoom)
                    .tooltip(dimensions.map_or_else(
                        || "Fit width".to_owned(),
                        |label| format!("Fit widest page · Current sheet {label}"),
                    ))
                    .on_click(cx.listener(|view, _, _, cx| view.set_zoom(1., cx))),
            )
            .child(
                icon("in", IconName::Plus, "Zoom in")
                    .disabled(self.zoom >= 3.)
                    .on_click(cx.listener(|view, _, _, cx| view.set_zoom(view.zoom + 0.1, cx))),
            )
            .when(!compact, |dock| {
                dock.child(divider()).child(
                    icon("read", IconName::Maximize, "Switch between Read and Split")
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(ToggleRead))),
                )
            });
        div()
            .absolute()
            .bottom(px(12.))
            .flex()
            .flex_col()
            .gap_1()
            .items_center()
            .when(self.menu, |dock| {
                dock.child(strip().children(Format::ALL.into_iter().map(|f| {
                    Button::new(f.label())
                        .xsmall()
                        .ghost()
                        .selected(f == self.format)
                        .label(f.label())
                        .on_click(cx.listener(move |view, _, _, cx| view.choose_format(f, cx)))
                })))
            })
            .child(row)
            .into_any_element()
    }
}
