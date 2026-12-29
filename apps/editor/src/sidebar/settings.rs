//! The settings screen replaces the editor and preview without dropping
//! either entity, so returning to the document preserves selections and undo.
use super::*;
use ui::{kit::toggle, setting as item};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Section {
    #[default]
    Editor,
    Preview,
    Shortcuts,
    Performance,
}

impl Section {
    const ALL: [Self; 4] = [
        Self::Editor,
        Self::Preview,
        Self::Shortcuts,
        Self::Performance,
    ];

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

fn stepper(
    id: &'static str,
    value: String,
    adjust: fn(&mut Workspace, i32, &mut Context<Workspace>),
    cx: &Context<Workspace>,
) -> Div {
    let control = |step: i32, icon| {
        ui::kit::tool(
            (id, usize::from(step > 0)),
            format!("{} {id}", if step < 0 { "Decrease" } else { "Increase" }),
        )
        .icon(icon)
        .on_click(cx.listener(move |this, _, _, cx| {
            adjust(this, step, cx);
            cx.notify();
        }))
    };
    ui::stepper(
        value,
        control(-1, IconName::Minus),
        control(1, IconName::Plus),
    )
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

    pub(crate) fn settings_screen(
        &self,
        layout: &ui::WorkspaceLayout,
        cx: &Context<Self>,
    ) -> AnyElement {
        let current = self.sidebar.settings.unwrap_or_default();
        let title = ui::kit::title_bar().child(
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(div().font_weight(FontWeight::SEMIBOLD).child("Settings")),
        );
        let note = div().p_2().text_xs().text_color(rgb(SUBTLE));
        let sheet = layout.panels == ui::PanelPresentation::Sheet;
        let nav = if sheet {
            div()
                .id("settings-navigation")
                .flex()
                .w_full()
                .flex_none()
                .overflow_x_scroll()
                .child(
                    ui::icon_button("back", "Back to document", Tone::Plain, layout.density)
                        .child(ui::Icon::Back.paint(color::INK))
                        .on_click(cx.listener(|this, _, w, cx| this.close_settings(w, cx))),
                )
                .children(Section::ALL.map(|section| {
                    let tone = if section == current {
                        Tone::Selected
                    } else {
                        Tone::Plain
                    };
                    ui::action(section.title(), section.title(), tone, layout.density).on_click(
                        cx.listener(move |app, _, _, cx| {
                            app.shortcuts.cancel();
                            app.sidebar.settings = Some(section);
                            cx.notify();
                        }),
                    )
                }))
                .into_any_element()
        } else {
            ui::kit::settings_sidebar(
                cx.listener(|this, _, window, cx| this.close_settings(window, cx)),
            )
            .children(Section::ALL.map(|section| {
                ui::kit::settings_link(section.title(), section.icon(), section == current)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.shortcuts.cancel();
                        this.sidebar.settings = Some(section);
                        cx.notify();
                    }))
            }))
            .child(div().flex_1())
            .child(if current == Section::Shortcuts {
                note.child("Applies to all windows")
            } else if let Some(error) = preferences::error(cx) {
                note.text_color(rgb(color::ERROR)).child(error)
            } else {
                note.child("Kept for the next launch")
            })
            .into_any_element()
        };
        let content = div()
            .id(current.title())
            .flex_1()
            .min_w_0()
            .h_full()
            .when(current != Section::Shortcuts, |el| el.overflow_y_scroll())
            .p_6()
            .when(sheet, |el| el.p_2().min_h_0())
            .child(
                ui::settings_page(current.title(), current == Section::Shortcuts).children(
                    match current {
                        Section::Shortcuts => vec![self.shortcut_preferences(cx)],
                        Section::Editor => self.editor_preferences(cx).into(),
                        Section::Preview => self.preview_preferences(cx).into(),
                        Section::Performance => self.performance_preferences(cx).into(),
                    },
                ),
            );
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(color::SURFACE))
            .child(title)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .when(sheet, |el| el.flex_col())
                    .child(nav)
                    .child(content),
            )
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
        let formats = ui::segments().children(preview::FORMATS.into_iter().map(|format| {
            ui::segment(format.label(), format == current, Compact).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.preview
                        .update(cx, |view, cx| view.choose_format(format, cx));
                    cx.notify();
                },
            ))
        }));
        let scale = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                ui::action("fit", "Fit", Tone::Plain, Compact).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.preview.update(cx, |view, cx| view.set_zoom(1., cx));
                        cx.notify();
                    },
                )),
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
