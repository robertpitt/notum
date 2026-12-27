use super::*;
use notem_ui::kit::{Dock, DockAction};

impl Preview {
    pub(super) fn controls(&self, cx: &mut Context<Self>) -> AnyElement {
        let start = self.list.logical_scroll_top();
        Dock {
            width: self.viewport.size.width,
            current: self.current,
            dimensions: self
                .pages
                .get(self.current)
                .filter(|_| self.format != Format::Html)
                .map(Page::dimensions),
            count: self.pages.len(),
            at_start: start.item_ix == 0 && start.offset_in_item < px(1.),
            zoom: self.zoom,
            menu: self.menu,
            format: self.format,
        }
        .render(
            &FORMATS,
            cx.listener(|view, action: &DockAction, _, cx| match *action {
                DockAction::ToggleMenu => {
                    view.menu = !view.menu;
                    cx.notify();
                }
                DockAction::Format(format) => view.choose_format(format, cx),
                DockAction::Page(index) => view.jump(index, cx),
                DockAction::Zoom(zoom) => view.set_zoom(zoom, cx),
                DockAction::ToggleRead => cx.emit(ToggleRead),
            }),
        )
    }
}
