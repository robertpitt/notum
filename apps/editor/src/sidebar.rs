//! Expanded workspaces reserve a rail and optionally a pinned panel.
//! Drawers and hover previews float above the editor without reflowing a page.
#[cfg(not(target_family = "wasm"))]
mod explorer;
mod outline;
mod settings;

use super::*;
use ui::color::SUBTLE;

const RAIL: f32 = 44.;
const WIDTH: f32 = 238.;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Section {
    #[cfg(not(target_family = "wasm"))]
    #[default]
    Explorer,
    #[cfg_attr(target_family = "wasm", default)]
    Outline,
}

impl Section {
    const ALL: &'static [Self] = &[
        #[cfg(not(target_family = "wasm"))]
        Self::Explorer,
        Self::Outline,
    ];

    fn title(self) -> &'static str {
        match self {
            #[cfg(not(target_family = "wasm"))]
            Self::Explorer => "Explorer",
            Self::Outline => "Outline",
        }
    }
    fn icon(self) -> IconName {
        match self {
            #[cfg(not(target_family = "wasm"))]
            Self::Explorer => IconName::Folder,
            Self::Outline => IconName::BookOpen,
        }
    }
}

#[derive(Default)]
pub(super) struct Sidebar {
    section: Section,
    pinned: bool,
    peeking: bool,
    on_rail: bool,
    on_panel: bool,
    dismiss: Option<Task<()>>,
    #[cfg(not(target_family = "wasm"))]
    explorer: explorer::Explorer,
    outline: outline::Outline,
    settings: Option<settings::Section>,
}

impl Sidebar {
    pub(super) fn transfer(&mut self, next: &mut Self, _cx: &mut Context<Workspace>) {
        self.dismiss_peek();
        next.section = self.section;
        next.pinned = self.pinned;
        #[cfg(not(target_family = "wasm"))]
        {
            next.explorer = std::mem::take(&mut self.explorer);
            next.explorer.reattach(_cx);
        }
    }

    pub(super) fn settings_open(&self) -> bool {
        self.settings.is_some()
    }
    pub(super) fn requested_width(&self, density: ui::Density) -> f32 {
        if self.pinned {
            RAIL + WIDTH
        } else if density == Compact {
            RAIL
        } else {
            0.
        }
    }
    pub(super) fn drawer_open(&self, layout: &ui::WorkspaceLayout) -> bool {
        layout.navigation == ui::NavigationLayout::Drawer && self.pinned
    }
    pub(super) fn peeking(&self) -> bool {
        self.peeking
    }
    pub(super) fn dismiss_peek(&mut self) {
        self.dismiss = None;
        self.peeking = false;
        self.on_panel = false;
        self.on_rail = false;
    }
}

impl Workspace {
    pub(super) fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sidebar.dismiss_peek();
        self.sidebar.pinned = !self.sidebar.pinned;
        cx.notify();
    }

    #[cfg(not(target_family = "wasm"))]
    pub(super) fn show_explorer(&mut self, cx: &mut Context<Self>) {
        self.sidebar.dismiss_peek();
        self.sidebar.section = Section::Explorer;
        self.sidebar.pinned = true;
        cx.notify();
    }

    pub(super) fn toggle_outline(&mut self, cx: &mut Context<Self>) {
        self.activate_section(Section::Outline, cx);
    }

    fn activate_section(&mut self, section: Section, cx: &mut Context<Self>) {
        self.sidebar.dismiss_peek();
        self.sidebar.pinned = !self.sidebar.pinned || self.sidebar.section != section;
        self.sidebar.section = section;
        cx.notify();
    }

    fn hover_sidebar(&mut self, section: Option<Section>, inside: bool, cx: &mut Context<Self>) {
        let sidebar = &mut self.sidebar;
        if sidebar.pinned || sidebar.settings_open() {
            return;
        }
        if let Some(section) = section {
            sidebar.on_rail = inside;
            if inside {
                sidebar.section = section;
                sidebar.peeking = true;
                cx.notify();
            }
        } else {
            sidebar.on_panel = inside;
        }
        // Crossing the small gap between the icon and its panel briefly
        // leaves both hit regions. Entering either cancels this task.
        sidebar.dismiss = None;
        if sidebar.peeking && !sidebar.on_rail && !sidebar.on_panel {
            sidebar.dismiss = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.sidebar.peeking = false;
                    cx.notify();
                });
            }));
        }
    }

    pub(super) fn sidebar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let rail = ui::rail(RAIL)
            .children(Section::ALL.iter().copied().map(|section| {
                let active = self.sidebar.section == section
                    && (self.sidebar.pinned || self.sidebar.peeking);
                div()
                    .id(section.title())
                    .w_full()
                    .flex()
                    .justify_center()
                    .on_hover(cx.listener(move |this, inside: &bool, _, cx| {
                        this.hover_sidebar(Some(section), *inside, cx)
                    }))
                    .child(
                        ui::kit::rail_tool(
                            ("rail", section as usize),
                            section.icon(),
                            section.title(),
                            active,
                        )
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.activate_section(section, cx)),
                        ),
                    )
            }))
            .child(div().flex_1())
            .child(
                ui::kit::rail_tool(
                    "settings",
                    IconName::Settings,
                    shortcuts::tip("Settings", Cmd::Settings, cx),
                    false,
                )
                .on_click(cx.listener(|this, _, window, cx| this.toggle_settings(window, cx))),
            );
        div()
            .flex()
            .h_full()
            .flex_shrink_0()
            .child(rail)
            .when(self.sidebar.pinned, |el| el.child(self.side_panel(cx)))
            .into_any_element()
    }

    pub(super) fn sidebar_overlay(
        &mut self,
        layout: &ui::WorkspaceLayout,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if layout.navigation == ui::NavigationLayout::Drawer {
            self.sidebar.dismiss_peek();
            return self.sidebar.pinned.then(|| {
                ui::scrim("sidebar-drawer")
                    .justify_start()
                    .child(self.sidebar(cx))
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .id("dismiss-drawer")
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_sidebar(cx))),
                    )
                    .into_any_element()
            });
        }
        self.sidebar.peeking.then(|| {
            ui::panel_overlay(RAIL, WIDTH)
                .on_hover(
                    cx.listener(|this, inside: &bool, _, cx| this.hover_sidebar(None, *inside, cx)),
                )
                .child(self.side_panel(cx))
                .into_any_element()
        })
    }

    fn side_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let section = self.sidebar.section;
        let pin = if self.sidebar.pinned {
            IconName::PanelLeftClose
        } else {
            IconName::PanelLeftOpen
        };
        ui::panel(WIDTH)
            .child(
                ui::panel_title(section.title()).child(
                    ui::kit::tool(
                        "pin-sidebar",
                        if self.sidebar.pinned {
                            "Unpin sidebar"
                        } else {
                            "Pin sidebar"
                        },
                    )
                    .icon(pin)
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_sidebar(cx))),
                ),
            )
            .child(match section {
                #[cfg(not(target_family = "wasm"))]
                Section::Explorer => self.explorer_panel(cx),
                Section::Outline => self.outline_panel(cx),
            })
            .into_any_element()
    }
}
