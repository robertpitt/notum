//! The settings screen replaces the editor and preview without dropping
//! either entity, so returning to the document preserves selections and undo.
use super::*;
use gpui_kit::component::switch::Switch;
use preview::Format;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Section {
    #[default]
    Editor,
    Preview,
    Shortcuts,
    Performance,
}

impl Section {
    fn title(self) -> &'static str {
        match self {
            Self::Editor => "Editor",
            Self::Preview => "Preview",
            Self::Shortcuts => "Shortcuts",
            Self::Performance => "Performance",
        }
    }
    fn icon(self) -> gpui_kit::assets::IconName {
        use gpui_kit::assets::IconName;
        match self {
            Self::Editor => IconName::FileText,
            Self::Preview => IconName::Eye,
            Self::Shortcuts => IconName::Keyboard,
            Self::Performance => IconName::Cpu,
        }
    }
}

fn item(title: &'static str, description: &'static str, control: impl IntoElement) -> Div {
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

fn toggle(title: &'static str, checked: bool) -> Switch {
    Switch::new(title)
        .accessibility_label(title)
        .checked(checked)
        .color(rgb(ACCENT))
}

fn stepper(
    id: &'static str,
    value: String,
    adjust: fn(&mut Workspace, i32, &mut Context<Workspace>),
    cx: &Context<Workspace>,
) -> Div {
    let control = |step: i32, icon| {
        Button::new((id, usize::from(step > 0)))
            .small()
            .ghost()
            .icon(icon)
            .tooltip(format!(
                "{} {id}",
                if step < 0 { "Decrease" } else { "Increase" }
            ))
            .on_click(cx.listener(move |this, _, _, cx| {
                adjust(this, step, cx);
                cx.notify();
            }))
    };
    div()
        .flex()
        .items_center()
        .border_1()
        .border_color(rgb(RULE))
        .rounded_md()
        .child(control(-1, IconName::Minus))
        .child(div().w(px(70.)).text_center().child(value))
        .child(control(1, IconName::Plus))
}

fn frame_summary(samples: &std::collections::VecDeque<f64>) -> String {
    if samples.is_empty() {
        return "No samples yet".into();
    }
    let mut times = Vec::from_iter(samples.iter().copied());
    times.sort_unstable_by(f64::total_cmp);
    let p95 = times[(times.len() * 95).div_ceil(100) - 1];
    format!("{p95:.2} / {:.2} ms", times[times.len() - 1])
}

impl Workspace {
    pub(crate) fn open_shortcuts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sidebar.dismiss_peek();
        self.sidebar.settings = Some(Section::Shortcuts);
        cx.focus_view(&self.shortcuts.filter, window);
        cx.notify();
    }

    pub(crate) fn toggle_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sidebar.settings_open() {
            self.close_settings(window, cx);
        } else {
            self.sidebar.dismiss_peek();
            self.sidebar.settings = Some(Section::Editor);
            self.focus.focus(window, cx);
            cx.notify();
        }
    }

    pub(crate) fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shortcuts.cancel();
        self.sidebar.settings = None;
        if self.mode == Mode::Read {
            self.focus.focus(window, cx);
        } else {
            cx.focus_view(&self.editor, window);
        }
        cx.notify();
    }

    pub(crate) fn settings_screen(&self, cx: &Context<Self>) -> AnyElement {
        let current = self.sidebar.settings.unwrap_or_default();
        let title = TitleBar::new()
            .h(px(44.))
            .bg(rgb(0xf2f2f8))
            .border_b_1()
            .border_color(rgb(RULE))
            .child(
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("Settings")),
            );
        let note = div().p_2().text_xs().text_color(rgb(SUBTLE));
        let nav = div()
            .w(px(202.))
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap_1()
            .bg(rgb(PANEL))
            .border_r_1()
            .border_color(rgb(RULE))
            .p_3()
            .child(
                div()
                    .mb_1()
                    .pb_2()
                    .border_b_1()
                    .border_color(rgb(RULE))
                    .child(
                        row("back", false)
                            .h(px(35.))
                            .text_color(rgb(ACCENT))
                            .child(Icon::new(IconName::ChevronLeft).small())
                            .child("Back to document")
                            .on_click(
                                cx.listener(|this, _, window, cx| this.close_settings(window, cx)),
                            ),
                    ),
            )
            .children(
                [
                    Section::Editor,
                    Section::Preview,
                    Section::Shortcuts,
                    Section::Performance,
                ]
                .map(|section| {
                    row(section.title(), false)
                        .h(px(35.))
                        .gap_2()
                        .when(section == current, |el| {
                            el.bg(rgb(0xffffff)).shadow_sm().text_color(rgb(ACCENT))
                        })
                        .child(Icon::new(section.icon()).small())
                        .child(section.title())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.shortcuts.cancel();
                            this.sidebar.settings = Some(section);
                            cx.notify();
                        }))
                }),
            )
            .child(div().flex_1())
            .child(if current == Section::Shortcuts {
                note.child("Applies to all windows")
            } else if let Some(error) = preferences::error(cx) {
                note.text_color(rgb(0xa72e42)).child(error)
            } else {
                note.child("Kept for the next launch")
            });
        let content = div()
            .id(current.title())
            .flex_1()
            .min_w_0()
            .h_full()
            .when(current != Section::Shortcuts, |el| el.overflow_y_scroll())
            .p_6()
            .child(
                div()
                    .w_full()
                    .when(current == Section::Shortcuts, |el| el.h_full())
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
                            .child(current.title()),
                    )
                    .children(match current {
                        Section::Shortcuts => vec![self.shortcut_preferences(cx)],
                        Section::Editor => self.editor_preferences(cx).into(),
                        Section::Preview => self.preview_preferences(cx).into(),
                        Section::Performance => self.performance_preferences(cx).into(),
                    }),
            );
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0xffffff))
            .child(title)
            .child(div().flex_1().min_h_0().flex().child(nav).child(content))
            .into_any_element()
    }

    fn editor_preferences(&self, cx: &Context<Self>) -> [Div; 3] {
        [
            item(
                "Source text size",
                "Changes the code editor only.",
                stepper(
                    "source text size",
                    format!("{:.0} pt", self.font_size),
                    |this, d, cx| this.step_text_size(d, cx),
                    cx,
                ),
            ),
            item(
                "Hover documentation",
                "Show help when the pointer rests on a command.",
                toggle("Hover documentation", self.hover_help).on_change(cx.listener(
                    |this, value: &bool, _, cx| {
                        this.hover_help = *value;
                        preferences::change(cx, |p| p.hover_help = *value);
                        syntax::set_hover(&this.editor, *value, &this.revisions, cx);
                        cx.notify();
                    },
                )),
            ),
            item(
                "Word count",
                "Include source words in the status bar.",
                toggle("Word count", self.word_count).on_change(cx.listener(
                    |this, value: &bool, _, cx| {
                        this.word_count = *value;
                        preferences::change(cx, |p| p.word_count = *value);
                        cx.notify();
                    },
                )),
            ),
        ]
    }

    fn preview_preferences(&self, cx: &Context<Self>) -> [Div; 3] {
        let zoom = self.preview.read(cx).zoom();
        let current = self.preview.read(cx).format();
        let formats = div()
            .flex()
            .items_center()
            .gap_1()
            .p_1()
            .rounded_md()
            .bg(rgb(0xeeeef6))
            .children(Format::ALL.into_iter().map(|format| {
                div()
                    .id(format.label())
                    .rounded_md()
                    .cursor_pointer()
                    .px_2()
                    .py_1()
                    .when(format == current, |el| {
                        el.bg(rgb(0xffffff)).shadow_sm().text_color(rgb(ACCENT))
                    })
                    .when(format != current, |el| el.hover(|el| el.bg(rgb(0xe6e6f2))))
                    .child(format.label())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.preview
                            .update(cx, |view, cx| view.choose_format(format, cx));
                        cx.notify();
                    }))
            }));
        let scale = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                Button::new("fit")
                    .small()
                    .ghost()
                    .label("Fit")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.preview.update(cx, |view, cx| view.set_zoom(1., cx));
                        cx.notify();
                    })),
            )
            .child(stepper(
                "page zoom",
                format!("{:.0}%", zoom * 100.),
                |this, d, cx| {
                    this.preview.update(cx, |view, cx| {
                        view.set_zoom((view.zoom() + 0.1 * d as f32).clamp(0.5, 3.), cx)
                    });
                },
                cx,
            ));
        [
            item(
                "Linked scrolling",
                "Link the source and fixed pages in Split view.",
                toggle("Linked scrolling", self.linked_scroll).on_change(cx.listener(
                    |this, value: &bool, _, cx| {
                        if this.linked_scroll != *value {
                            this.toggle_sync(cx);
                        }
                    },
                )),
            ),
            item(
                "Output format",
                "Choose how to preview this document.",
                formats,
            ),
            item(
                "Page zoom",
                "Fit uses the available pane width. Applies to this document.",
                scale,
            ),
        ]
    }

    fn performance_preferences(&self, cx: &Context<Self>) -> [Div; 3] {
        [
            item(
                "Edit to next frame",
                "95th percentile and longest wait, including scheduling time.",
                frame_summary(&self.frame_times),
            ),
            item(
                "Preview delay",
                "Live updates start immediately. Add a delay to reduce work while typing.",
                stepper(
                    "preview delay",
                    if self.compile_delay == 0 {
                        "Live".into()
                    } else {
                        format!("{} ms", self.compile_delay)
                    },
                    |this, d, cx| {
                        let range = preferences::COMPILE_DELAY;
                        let delay = this
                            .compile_delay
                            .saturating_add_signed(50 * i64::from(d))
                            .clamp(*range.start(), *range.end());
                        this.compile_delay = delay;
                        if this.debounce.take().is_some() {
                            this.schedule(cx);
                        }
                        preferences::change(cx, |p| p.compile_delay = delay);
                    },
                    cx,
                ),
            ),
            item(
                "Last successful build",
                "Time spent compiling the document on the background worker.",
                if self.last_build_ms == 0 && self.mapped_revision.is_none() {
                    "No build yet".into()
                } else {
                    format!("{} ms", self.last_build_ms)
                },
            ),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::frame_summary;
    #[test]
    fn performance_readout_orders_frames_without_reordering_the_buffer() {
        let samples = (1..=20).rev().map(f64::from).collect();
        assert_eq!(frame_summary(&samples), "19.00 / 20.00 ms");
        assert_eq!(samples.front(), Some(&20.));
        assert_eq!(frame_summary(&Default::default()), "No samples yet");
    }
}
