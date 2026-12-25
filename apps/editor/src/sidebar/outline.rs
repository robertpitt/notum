use super::*;
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct Outline {
    revision: Option<u64>,
    active: Option<usize>,
    visible: Vec<usize>,
    closed: HashSet<usize>,
    scroll: UniformListScrollHandle,
    page_changes: Option<Subscription>,
}

impl Outline {
    fn refresh(&mut self, headings: &[Heading]) {
        self.visible.clear();
        let mut limit = usize::MAX;
        for (i, h) in headings.iter().enumerate() {
            if h.depth <= limit {
                self.visible.push(i);
                limit = if self.closed.contains(&i) {
                    h.depth
                } else {
                    usize::MAX
                };
            }
        }
    }

    fn toggle(&mut self, headings: &[Heading], index: usize) {
        if !self.closed.remove(&index) {
            self.closed.insert(index);
        }
        self.refresh(headings);
    }

    // Reveal a new location once. A manual collapse stays closed until the
    // cursor actually crosses into another section.
    fn prepare(&mut self, headings: &[Heading], revision: u64, active: usize) {
        let changed = self.revision != Some(revision);
        if !changed && self.active == Some(active) {
            return;
        }
        if self.revision.is_none() {
            for (i, pair) in headings.windows(2).enumerate().skip(1) {
                if pair[0].depth < pair[1].depth {
                    self.closed.insert(i);
                }
            }
        }
        self.revision = Some(revision);
        self.active = Some(active);
        self.closed.retain(|&index| index < headings.len());
        let mut depth = headings[active].depth;
        let mut expanded = false;
        for i in (0..active).rev() {
            if depth == 0 {
                break;
            }
            if headings[i].depth < depth {
                expanded |= self.closed.remove(&i);
                depth = headings[i].depth;
            }
        }
        if changed || expanded {
            self.refresh(headings);
        }
        let current = self.visible.partition_point(|&i| i < active);
        self.scroll.scroll_to_item(current, ScrollStrategy::Nearest);
    }
}

impl Workspace {
    fn heading_row(&self, index: usize, active: bool, cx: &Context<Self>) -> AnyElement {
        let entry = &self.headings[index];
        let branch = self
            .headings
            .get(index + 1)
            .is_some_and(|h| h.depth > entry.depth);
        let marker = if branch {
            let icon = if self.sidebar.outline.closed.contains(&index) {
                IconName::ChevronRight
            } else {
                IconName::ChevronDown
            };
            div()
                .id(("toggle-heading", index))
                .flex()
                .items_center()
                .justify_center()
                .size(px(18.))
                .rounded_sm()
                .hover(|el| el.bg(rgb(0xd9d7e8)))
                .child(Icon::new(icon).small())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.sidebar.outline.toggle(&this.headings, index);
                    cx.notify();
                }))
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
        let full_title = format!("{}  ·  Line {}", entry.title, entry.line + 1);
        row(("heading", index), active)
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(full_title.clone()).build(window, cx)
            })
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
            .on_click(
                cx.listener(move |this, _, window, cx| this.jump_to_heading(index, window, cx)),
            )
            .into_any_element()
    }

    pub(super) fn outline_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if self.headings.is_empty() {
            return div()
                .p_2()
                .text_sm()
                .text_color(rgb(SUBTLE))
                .child("Headings will appear here.")
                .into_any_element();
        }
        if self.sidebar.outline.page_changes.is_none() {
            let mut page = self.preview.read(cx).current_page();
            self.sidebar.outline.page_changes =
                Some(cx.observe(&self.preview, move |this, preview, cx| {
                    let current = preview.read(cx).current_page();
                    if std::mem::replace(&mut page, current) != current
                        && this.sidebar.section == Section::Outline
                        && (this.sidebar.pinned || this.sidebar.peeking)
                        && !this.sidebar.settings_open()
                    {
                        cx.notify();
                    }
                }));
        }
        let cursor = self.editor.read(cx).cursor();
        let mut selected = self
            .headings
            .partition_point(|h| h.byte <= cursor)
            .saturating_sub(1);
        if self.mode != Mode::Write {
            let page = self.preview.read(cx).current_page();
            if page != self.headings[selected].page
                && let Some(index) = self.headings.iter().position(|h| h.page == page)
            {
                selected = index;
            }
        }
        let outline = &mut self.sidebar.outline;
        outline.prepare(
            &self.headings,
            self.mapped_revision.unwrap_or_default(),
            selected,
        );
        let current = outline
            .visible
            .partition_point(|&i| i <= selected)
            .saturating_sub(1);
        uniform_list(
            "sections",
            outline.visible.len(),
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                range
                    .filter_map(|i| {
                        let index = *this.sidebar.outline.visible.get(i)?;
                        this.headings.get(index)?;
                        Some(this.heading_row(index, i == current, cx))
                    })
                    .collect()
            }),
        )
        .w_full()
        .min_h_0()
        .flex_1()
        .track_scroll(&outline.scroll)
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Heading, Outline};
    #[test]
    fn nested_sections_reopen_for_navigation_but_respect_manual_collapses() {
        let headings = [0, 1, 2, 2, 1, 0].map(|depth| Heading {
            depth,
            byte: 0,
            page: 0,
            line: 0,
            title: String::new(),
        });
        let mut outline = Outline::default();
        outline.prepare(&headings, 1, 0);
        assert_eq!(outline.visible, [0, 1, 4, 5]);
        outline.prepare(&headings, 1, 2);
        assert_eq!(outline.visible, [0, 1, 2, 3, 4, 5]);
        outline.toggle(&headings, 0);
        outline.prepare(&headings, 1, 2);
        assert_eq!(outline.visible, [0, 5]);
        outline.prepare(&headings, 1, 3);
        assert_eq!(outline.visible, [0, 1, 2, 3, 4, 5]);
    }
}
