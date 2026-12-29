//! Translate platform measurements and bind shared header actions to editor commands.
use super::*;
use ui::{Density, LayoutOptions, NavigationLayout, ToolbarAction, UiEnvironment, WorkspaceLayout};

const NATIVE_TITLE: f32 = 44.;
const STATUS: f32 = 29.;

pub(super) fn expanded(layout: &WorkspaceLayout) -> bool {
    layout.navigation == NavigationLayout::Sidebar && layout.density == Compact
}

impl Workspace {
    pub(super) fn layout(&self, window: &Window, cx: &Context<Self>) -> WorkspaceLayout {
        let size = window.viewport_size();
        #[cfg(target_family = "wasm")]
        let input = browser::input_method();
        #[cfg(not(target_family = "wasm"))]
        let input = ui::InputMethod::Pointer;
        let mut env = UiEnvironment::new(size.width.into(), size.height.into(), input);
        // GPUI Kit reserves space for the native window controls. Narrow web
        // headers use the shared bar directly, without title bar padding.
        env.toolbar_reserved = if cfg!(target_family = "wasm") {
            0.
        } else if cfg!(target_os = "macos") {
            if window.is_fullscreen() { 92. } else { 80. }
        } else {
            160.
        };
        let density = input.density();
        env.chrome.top = if cfg!(target_family = "wasm") {
            if density == Density::Touch {
                ui::metrics::TOUCH_HEADER
            } else {
                density.bar_height()
            }
        } else {
            NATIVE_TITLE
        };
        if self
            .tabs
            .upgrade()
            .is_some_and(|t| t.read(cx).documents.len() > 1)
        {
            env.chrome.top += density.height() + 1.;
        }
        env.chrome.bottom = match density {
            Density::Touch if self.mode == Mode::Read => 0.,
            Density::Touch => density.bar_height(),
            Compact => STATUS,
        };
        env.paginated = self.preview.read(cx).format() != ui::PreviewFormat::Html;
        let options = LayoutOptions {
            sidebar_width: self.sidebar.requested_width(density),
            ..Default::default()
        };
        let mut plan = WorkspaceLayout::resolve(&env, &options, self.mode);
        // The expanded browser toolbar uses the same title component as desktop.
        if cfg!(target_family = "wasm") && expanded(&plan) {
            env.chrome.top += NATIVE_TITLE - density.bar_height();
            plan = WorkspaceLayout::resolve(&env, &options, self.mode);
        }
        plan
    }

    pub(super) fn touch_footer(
        &self,
        layout: &WorkspaceLayout,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        use gpui_kit::component::input::{Redo, Undo};
        use ui::EditingAction as Edit;
        ui::workspace_footer(layout, |item, _, button| {
            button.on_click(cx.listener(move |app, _, w, cx| {
                let command = match item {
                    Edit::Undo | Edit::Redo => {
                        cx.focus_view(&app.editor, w);
                        if item == Edit::Undo {
                            w.dispatch_action(Box::new(Undo), cx);
                        } else {
                            w.dispatch_action(Box::new(Redo), cx);
                        }
                        return;
                    }
                    Edit::Bold => Cmd::Emphasis("**"),
                    Edit::Italic => Cmd::Emphasis("*"),
                    Edit::Insert => Cmd::Palette(Panel::Insert),
                    Edit::Find => Cmd::Find(false),
                    Edit::Tools => Cmd::Palette(Panel::Tools),
                };
                app.run(&command, w, cx);
            }))
        })
    }

    fn modes(&self, density: Density, wide: bool, cx: &Context<Self>) -> Div {
        div().flex().items_center().children(Mode::ALL.map(|mode| {
            let tip = shortcuts::tip(mode.label(), Cmd::Mode(mode), cx);
            ui::mode_button(mode, self.mode, density)
                .when(wide, |tab| tab.h(px(NATIVE_TITLE)).px(px(20.)))
                .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                .on_click(cx.listener(move |this, _, window, cx| this.set_mode(mode, window, cx)))
        }))
    }

    pub(super) fn can_focus_reading(&self, cx: &Context<Self>) -> bool {
        // Native HTML views sit above GPUI, so they would cover the exit button.
        self.mode == Mode::Read
            && self.error.is_none()
            && !self.pages.is_empty()
            && self.preview.read(cx).format() != ui::PreviewFormat::Html
    }

    pub(super) fn reading_focus(&self, density: Density, cx: &Context<Self>) -> impl IntoElement {
        let (icon, label) = if self.focused_reading {
            (ui::Icon::Close, "Exit focus")
        } else {
            (ui::Icon::Expand, "Focus reading")
        };
        ui::icon_button("focus-reading", label, Tone::Plain, density)
            .child(icon.sized(color::INK, if density == Compact { 18. } else { 22. }))
            .tooltip(move |w, cx| Tooltip::new(label).build(w, cx))
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.focused_reading = !this.focused_reading;
                cx.notify();
            }))
    }

    pub(super) fn header_action(
        &self,
        layout: &WorkspaceLayout,
        action: ToolbarAction,
        cx: &Context<Self>,
    ) -> AnyElement {
        use ui::Icon;
        let (icon, label, command) = match action {
            ToolbarAction::Help => (
                Icon::Help,
                "Notum documentation",
                Cmd::New(ui::DOCUMENTATION),
            ),
            ToolbarAction::More => (Icon::More, "Actions", Cmd::Palette(Panel::More)),
            ToolbarAction::Modes => {
                return self.modes(layout.density, false, cx).into_any_element();
            }
            ToolbarAction::Open => (Icon::Open, "Open", Cmd::Open),
            ToolbarAction::New => (Icon::Add, "New", Cmd::New(ui::BLANK)),
            ToolbarAction::Documents => (Icon::Menu, "Documents", Cmd::Palette(Panel::Documents)),
            ToolbarAction::Save => (
                Icon::Save,
                if cfg!(target_family = "wasm") {
                    "Download source"
                } else {
                    "Save"
                },
                Cmd::Save(false),
            ),
            ToolbarAction::Export => (Icon::Export, "Export", Cmd::Palette(Panel::Export)),
        };
        let (tone, ink) = if action == ToolbarAction::Save && self.dirty {
            (Tone::Primary, color::SURFACE)
        } else {
            (Tone::Plain, color::INK)
        };
        let tip = shortcuts::tip(label, command, cx);
        ui::icon_button(label, label, tone, layout.density)
            .child(icon.paint(ink))
            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
            .on_click(cx.listener(move |app, _, window, cx| app.run(&command, window, cx)))
            .into_any_element()
    }

    pub(super) fn header(&self, layout: &WorkspaceLayout, cx: &Context<Self>) -> AnyElement {
        if layout.density == Density::Touch {
            return ui::mode_strip(layout)
                .children(Mode::ALL.map(|mode| {
                    ui::mode_button(mode, self.mode, layout.density).on_click(
                        cx.listener(move |this, _, window, cx| this.set_mode(mode, window, cx)),
                    )
                }))
                .into_any_element();
        }
        if !expanded(layout) {
            let bar = ui::workspace_header(layout, |action| self.header_action(layout, action, cx));
            return if cfg!(target_family = "wasm") {
                bar.into_any_element()
            } else {
                ui::kit::title_bar().child(bar).into_any_element()
            };
        }
        self.title(layout, cx).into_any_element()
    }
    fn title(&self, layout: &WorkspaceLayout, cx: &Context<Self>) -> impl IntoElement {
        let leading = div().relative().size_full().flex().items_center().child(
            ui::kit::tool(
                "toggle-sidebar",
                shortcuts::tip("Toggle sidebar", Cmd::Sidebar, cx),
            )
            .icon(IconName::PanelLeft)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_sidebar(cx))),
        );
        #[cfg(target_family = "wasm")]
        let leading = leading.child(self.panel_button(
            "project",
            "Project",
            "Open, edit and save projects",
            Panel::Projects,
            cx,
        ));
        let title = self.document_name(cx);
        let leading = leading
            .when(title.is_none(), |bar| {
                bar.child(self.header_action(layout, ToolbarAction::Documents, cx))
            })
            .child(div().relative().flex_1().h_full().min_w_0().children(title));
        let modes = self.modes(layout.density, true, cx);
        let (label, tip) = if cfg!(target_family = "wasm") {
            ("Download", "Download source")
        } else if self.writing {
            ("Saving…", "Save")
        } else {
            ("Save", "Save")
        };
        let save_tip = shortcuts::tip(tip, Cmd::Save(false), cx);
        let actions = div()
            .flex()
            .items_center()
            .gap_2()
            .when(self.mode == Mode::Split, |el| {
                el.child(self.sync_button(cx))
            })
            .when(self.can_focus_reading(cx), |el| {
                el.child(self.reading_focus(Compact, cx))
            })
            .when(self.mode != Mode::Read, |el| {
                el.child(self.panel_button("insert", "Insert", "Insert", Panel::Insert, cx))
            })
            .child(self.header_action(layout, ToolbarAction::Help, cx))
            .child(self.panel_button("export", "Export", "Export document", Panel::Export, cx))
            .child(
                ui::action("save", label, Tone::Primary, Compact)
                    .tooltip(move |w, cx| Tooltip::new(save_tip.clone()).build(w, cx))
                    .on_click(
                        cx.listener(|this, _, window, cx| this.save(false, window, cx).detach()),
                    ),
            )
            .child(self.header_action(layout, ToolbarAction::More, cx));
        ui::kit::title_bar().child(ui::toolbar(leading, modes, actions))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Cmd, LayoutOptions, Mode, Panel, ToolbarAction, UiEnvironment, WorkspaceLayout, commands,
        expanded, ui,
    };

    #[test]
    fn narrow_header_keeps_every_displaced_action_reachable() {
        let env = UiEnvironment::new(320., 568., ui::InputMethod::Touch);
        let plan = WorkspaceLayout::resolve(&env, &LayoutOptions::default(), Mode::Split);
        assert!(!expanded(&plan));
        assert!(plan.toolbar.shows(ToolbarAction::More));
        let menu = commands::list(Panel::More);
        for required in [
            Cmd::Open,
            Cmd::New(ui::BLANK),
            Cmd::New(ui::DOCUMENTATION),
            Cmd::Palette(Panel::Documents),
            Cmd::Palette(Panel::Export),
            Cmd::Save(false),
            Cmd::Mode(Mode::Write),
            Cmd::Mode(Mode::Split),
            Cmd::Mode(Mode::Read),
            Cmd::Sidebar,
            Cmd::Settings,
        ] {
            assert!(
                menu.iter().any(|(_, command)| *command == required),
                "{required:?}"
            );
        }
    }

    #[test]
    fn wide_hybrid_windows_keep_the_touch_header() {
        let layout = |input| {
            WorkspaceLayout::resolve(
                &UiEnvironment::new(1320., 880., input),
                &LayoutOptions::default(),
                Mode::Write,
            )
        };
        assert!(expanded(&layout(ui::InputMethod::Pointer)));
        assert!(!expanded(&layout(ui::InputMethod::Hybrid)));
    }
}
