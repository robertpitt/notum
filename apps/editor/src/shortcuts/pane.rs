use super::*;
use gpui_kit::component::input::{Input, InputState};
use std::cell::Cell;

const MUTED: u32 = 0x666880;
const ACCENT: u32 = 0x5139bd;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Capture {
    Lookup,
    Assign(Cmd),
}

pub(crate) struct Pane {
    pub(crate) filter: Entity<InputState>,
    pub(crate) recording: Rc<Cell<Option<Capture>>>,
    notice: Option<String>,
    swap: Option<[(Cmd, String); 2]>,
    pub(crate) scroll: ScrollHandle,
    _change: Subscription,
}

impl Pane {
    fn propose(&mut self, cmd: Cmd, key: String, cx: &mut App) {
        self.swap = None;
        let entries = &cx.global::<Registry>().entries;
        if !key.is_empty()
            && let Some(other) = entries.iter().find(|e| e.cmd != cmd && e.key == key)
        {
            let current = entries.iter().find(|e| e.cmd == cmd).unwrap();
            self.notice = Some(format!("{} is assigned to {}.", other.display, other.label));
            if !current.key.is_empty() {
                self.swap = Some([(cmd, key), (other.cmd, current.key.clone())]);
            }
            return;
        }
        self.notice = change(&[(cmd, key)], cx).err();
        if self.notice.is_none() {
            self.cancel();
        }
    }

    pub(crate) fn confirm_swap(&mut self, cx: &mut App) {
        let Some(pair) = self.swap.take() else { return };
        let entries = &cx.global::<Registry>().entries;
        if !entries
            .iter()
            .any(|e| e.cmd == pair[0].0 && e.key == pair[1].1)
            || !entries
                .iter()
                .any(|e| e.cmd == pair[1].0 && e.key == pair[0].1)
        {
            self.notice = Some("Shortcuts changed in another window. Try again.".into());
            return;
        }
        self.cancel();
        self.notice = change(&pair, cx).err();
    }

    pub(crate) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let filter =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search by command or shortcut"));
        let scroll = ScrollHandle::new();
        let change = cx.subscribe(&filter, |app, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                app.shortcuts.cancel();
                app.shortcuts.scroll.scroll_to_item(0);
                cx.notify();
            }
        });
        Self {
            filter,
            scroll,
            recording: Rc::default(),
            notice: None,
            swap: None,
            _change: change,
        }
    }
    pub(crate) fn cancel(&mut self) {
        self.recording.set(None);
        self.notice = None;
        self.swap = None;
    }
}

fn normalize(text: &str) -> String {
    let text = text
        .to_lowercase()
        .replace("command", "cmd")
        .replace("control", "ctrl")
        .replace("option", "alt")
        .replace(['+', ' '], "")
        .replace("cmd-", "cmd")
        .replace("ctrl-", "ctrl")
        .replace("shift-", "shift")
        .replace("alt-", "alt");
    // GPUI serializes modifiers in a fixed order. Accept user-entered orders too.
    let mut rest = text.as_str();
    let mut mods = [false; 4];
    let names = ["ctrl", "alt", "cmd", "shift"];
    while let Some((index, tail)) = names
        .iter()
        .enumerate()
        .find_map(|(i, name)| rest.strip_prefix(name).map(|tail| (i, tail)))
    {
        mods[index] = true;
        rest = tail;
    }
    let mut result = String::new();
    for (name, active) in names.into_iter().zip(mods) {
        if active {
            result.push_str(name);
        }
    }
    result.push_str(rest);
    result
}

impl Workspace {
    pub(crate) fn start_recording(
        &mut self,
        capture: Capture,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.shortcuts.cancel();
        self.shortcuts.recording.set(Some(capture));
        self.focus.focus(w, cx);
        cx.notify();
    }

    pub(crate) fn record_shortcut(
        &mut self,
        e: &KeystrokeEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(capture) = self.shortcuts.recording.get() else {
            return;
        };
        w.prevent_default();
        cx.stop_propagation();
        let stroke = &e.keystroke;
        let os = cx.platform_info().os;
        if stroke.key == "escape" {
            self.shortcuts.cancel();
            cx.notify();
            return;
        }
        let Capture::Assign(cmd) = capture else {
            self.shortcuts.cancel();
            self.shortcuts.filter.update(cx, |field, cx| {
                field.set_value(format!("\"{}\"", stroke.display(os)), w, cx)
            });
            cx.focus_view(&self.shortcuts.filter, w);
            cx.notify();
            return;
        };
        let key = match stroke.key.as_str() {
            "backspace" | "delete" if stroke.modifiers == Modifiers::default() => String::new(),
            _ => stroke.unparse(os),
        };
        self.shortcuts.propose(cmd, key, cx);
        cx.notify();
    }

    pub(crate) fn shortcut_preferences(&self, cx: &Context<Self>) -> Div {
        let registry = cx.global::<Registry>();
        let pane = &self.shortcuts;
        let q = normalize(&pane.filter.read(cx).value());
        let exact = q.strip_prefix('"').and_then(|s| s.strip_suffix('"'));
        let recording = pane.recording.get();
        let error = pane.notice.as_ref().or(registry.error.as_ref());
        let mut list: Vec<_> = registry
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                if let Some(key) = exact {
                    return !e.key.is_empty()
                        && (normalize(&e.display) == key || normalize(&e.key) == key);
                }
                q.is_empty()
                    || normalize(&e.label).contains(&q)
                    || normalize(&e.display).contains(&q)
                    || normalize(&e.key).contains(&q)
                    || (e.key.is_empty() && "unassigned".contains(&q))
            })
            .collect();
        list.sort_by_key(|(_, e)| (e.key.is_empty(), e.label.to_lowercase()));
        let header = div()
            .flex()
            .items_center()
            .gap_3()
            .py_3()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&pane.filter).small()),
            )
            .child(
                Button::new("lookup-shortcut")
                    .small()
                    .label("Find by key")
                    .on_click(
                        cx.listener(|app, _, w, cx| app.start_recording(Capture::Lookup, w, cx)),
                    ),
            )
            .child(
                Button::new("reset-shortcuts")
                    .small()
                    .ghost()
                    .label("Reset all")
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.shortcuts.cancel();
                        app.shortcuts.notice = change(&[], cx).err();
                        cx.notify();
                    })),
            );
        let tip = if recording == Some(Capture::Lookup) {
            "Press a shortcut to look it up. Esc cancels.".to_string()
        } else if let Some(Capture::Assign(cmd)) = recording {
            let label = &registry
                .entries
                .iter()
                .find(|e| e.cmd == cmd)
                .unwrap()
                .label;
            format!("Recording {label}   ·   Esc to cancel   ·   Backspace to clear")
        } else {
            "Click a shortcut to change it. Changes apply to all windows.".to_string()
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(header)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pb_2()
                    .text_sm()
                    .text_color(rgb(if recording.is_some() { ACCENT } else { MUTED }))
                    .child(div().flex_1().child(tip))
                    .when(recording.is_some(), |el| {
                        el.child(
                            Button::new("cancel-recording")
                                .small()
                                .ghost()
                                .label("Cancel")
                                .on_click(cx.listener(|app, _, _, cx| {
                                    app.shortcuts.cancel();
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .when_some(error, |el, msg| {
                el.child(
                    div()
                        .pb_2()
                        .text_sm()
                        .text_color(rgb(0xab3a29))
                        .flex()
                        .gap_2()
                        .items_center()
                        .child(msg.clone())
                        .when(pane.swap.is_some(), |el| {
                            el.child(
                                Button::new("swap-keys")
                                    .small()
                                    .label("Swap shortcuts")
                                    .on_click(cx.listener(|app, _, _, cx| {
                                        app.shortcuts.confirm_swap(cx);
                                        cx.notify();
                                    })),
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
                    .track_scroll(&pane.scroll)
                    .when(list.is_empty(), |el| {
                        el.child(
                            div()
                                .py_4()
                                .text_sm()
                                .text_color(rgb(MUTED))
                                .child("No matching shortcuts"),
                        )
                    })
                    .children(list.into_iter().map(|(i, e)| {
                        let cmd = e.cmd;
                        let active = recording == Some(Capture::Assign(cmd));
                        let default = e.default.clone();
                        let label = if active {
                            "Press keys…".to_string()
                        } else if e.key.is_empty() {
                            "Unassigned".to_string()
                        } else {
                            e.display.clone()
                        };
                        div()
                            .flex()
                            .items_center()
                            .py_1p5()
                            .px_1()
                            .gap_2()
                            .border_b_1()
                            .border_color(rgb(0xeeeef4))
                            .when(active, |el| el.bg(rgb(0xf2efff)))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_sm()
                                    .child(e.label.clone()),
                            )
                            .child(div().w(px(62.)).when(e.key != e.default, |el| {
                                el.child(
                                    Button::new(("reset-key", i))
                                        .small()
                                        .ghost()
                                        .label("Reset")
                                        .on_click(cx.listener(move |app, _, _, cx| {
                                            app.shortcuts.cancel();
                                            app.shortcuts.propose(cmd, default.clone(), cx);
                                            cx.notify();
                                        })),
                                )
                            }))
                            .child(
                                Button::new(("record-key", i))
                                    .small()
                                    .min_w(px(122.))
                                    .label(label)
                                    .tooltip(format!("Change shortcut for {}", e.label))
                                    .on_click(cx.listener(move |app, _, w, cx| {
                                        app.start_recording(Capture::Assign(cmd), w, cx)
                                    })),
                            )
                    })),
            )
    }
}
