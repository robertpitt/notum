//! Shortcut presentation is independent of key parsing, persistence and dispatch.
use super::{click, search};
use crate::{Density::Compact, Tone, action, color::*};
use gpui::{App, Div, Entity, ScrollHandle, Window, div, prelude::*, px, rgb};
use gpui_kit::component::{Sizable, input::InputState, tooltip::Tooltip};

/// Commands use the host's registry index even when the list is filtered or sorted.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShortcutAction {
    Lookup,
    Record(usize),
    Cancel,
    Reset(usize),
    ResetAll,
    Swap,
}

/// A single command in the filtered list.
pub struct Shortcut<'a> {
    pub index: usize,
    pub label: &'a str,
    pub binding: &'a str,
    pub customized: bool,
    pub recording: bool,
}

/// A searchable, scrollable list of editable shortcuts. Hosts supply the current
/// input and recording state, and decide whether a change can be committed.
pub struct ShortcutPanel<'a> {
    pub filter: &'a Entity<InputState>,
    pub scroll: &'a ScrollHandle,
    pub shortcuts: Vec<Shortcut<'a>>,
    pub instruction: String,
    pub recording: bool,
    pub error: Option<&'a str>,
    pub can_swap: bool,
}

impl ShortcutPanel<'_> {
    pub fn render(
        self,
        dispatch: impl Fn(&ShortcutAction, &mut Window, &mut App) + 'static,
    ) -> Div {
        use ShortcutAction::*;
        let dispatch = std::rc::Rc::new(dispatch);
        let send = |action| click(dispatch.clone(), action);
        let header = div()
            .flex()
            .items_center()
            .gap_3()
            .py_3()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(search(self.filter, "Search shortcuts").small()),
            )
            .child(
                action("lookup-shortcut", "Find by key", Tone::Primary, Compact)
                    .on_click(send(Lookup)),
            )
            .child(
                action("reset-shortcuts", "Reset all", Tone::Plain, Compact)
                    .on_click(send(ResetAll)),
            );
        let message = |color| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .pb_2()
                .text_sm()
                .text_color(rgb(color))
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(header)
            .child(
                message(if self.recording { ACCENT } else { SUBTLE })
                    .child(div().flex_1().child(self.instruction))
                    .when(self.recording, |el| {
                        el.child(
                            action("cancel-recording", "Cancel", Tone::Plain, Compact)
                                .on_click(send(Cancel)),
                        )
                    }),
            )
            .when_some(self.error, |el, msg| {
                el.child(
                    message(ERROR)
                        .child(msg.to_owned())
                        .when(self.can_swap, |el| {
                            el.child(
                                action("swap-keys", "Swap shortcuts", Tone::Primary, Compact)
                                    .on_click(send(Swap)),
                            )
                        }),
                )
            })
            .child(
                div()
                    .id("shortcut-rows")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(self.scroll)
                    .when(self.shortcuts.is_empty(), |el| {
                        el.child(
                            div()
                                .py_4()
                                .text_sm()
                                .text_color(rgb(SUBTLE))
                                .child("No matching shortcuts"),
                        )
                    })
                    .children(self.shortcuts.into_iter().map(|entry| {
                        let key = if entry.recording {
                            "Press keys…"
                        } else if entry.binding.is_empty() {
                            "Unassigned"
                        } else {
                            entry.binding
                        };
                        let i = entry.index;
                        let tip = format!("Change shortcut for {}", entry.label);
                        div()
                            .flex()
                            .items_center()
                            .py_1p5()
                            .px_1()
                            .gap_2()
                            .border_b_1()
                            .border_color(rgb(PANEL))
                            .when(entry.recording, |el| el.bg(rgb(SELECTED)))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_sm()
                                    .child(entry.label.to_owned()),
                            )
                            .child(div().w(px(62.)).when(entry.customized, |el| {
                                el.child(
                                    action(("reset-key", i), "Reset", Tone::Plain, Compact)
                                        .on_click(send(Reset(i))),
                                )
                            }))
                            .child(
                                action(("record-key", i), key.to_owned(), Tone::Selected, Compact)
                                    .min_w(px(122.))
                                    .aria_label(tip.clone())
                                    .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                                    .on_click(send(Record(i))),
                            )
                    })),
            )
    }
}
