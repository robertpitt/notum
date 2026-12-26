//! The rail is permanent. Peeking floats above the editor so moving across
//! the rail never reflows a page, while pinning reserves space in the split.
#[cfg(not(target_family = "wasm"))]
mod explorer;
mod outline;
mod settings;

use super::*;
use gpui_kit::component::Icon;

const RAIL: f32 = 44.;
const WIDTH: f32 = 238.;
const PANEL: u32 = 0xf5f5fa;
const RULE: u32 = 0xdadbe5;
const SUBTLE: u32 = 0x666880;
const ACCENT: u32 = 0x5139bd;
const SELECTED: u32 = 0xe7e3fc;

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

fn row(id: impl Into<ElementId>, active: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap_2()
        .w_full()
        .h(px(28.))
        .px_2()
        .rounded_md()
        .cursor_pointer()
        .text_sm()
        .when(active, |el| el.bg(rgb(SELECTED)).text_color(rgb(ACCENT)))
        .when(!active, |el| el.hover(|el| el.bg(rgb(0xe9e9f1))))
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
        let rail = div()
            .flex()
            .flex_col()
            .items_center()
            .w(px(RAIL))
            .h_full()
            .flex_shrink_0()
            .py_2()
            .gap_1()
            .bg(rgb(0xefeff7))
            .border_r_1()
            .border_color(rgb(RULE))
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
                        div()
                            .rounded_md()
                            .when(active, |el| {
                                el.bg(rgb(0xffffff)).shadow_sm().text_color(rgb(ACCENT))
                            })
                            .child(
                                Button::new(("rail", section as usize))
                                    .ghost()
                                    .icon(section.icon())
                                    .tooltip(section.title())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.activate_section(section, cx)
                                    })),
                            ),
                    )
            }))
            .child(div().flex_1())
            .child(
                Button::new("settings")
                    .ghost()
                    .icon(IconName::Settings)
                    .tooltip(shortcuts::tip("Settings", Cmd::Settings, cx))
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

    pub(super) fn sidebar_overlay(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.sidebar.peeking.then(|| {
            div()
                .id("sidebar-overlay")
                .absolute()
                .left(px(RAIL))
                .top_0()
                .bottom_0()
                .w(px(WIDTH))
                .occlude()
                .shadow_lg()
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
        div()
            .w(px(WIDTH))
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .bg(rgb(PANEL))
            .border_r_1()
            .border_color(rgb(RULE))
            .p_2()
            .child(
                div()
                    .h(px(35.))
                    .flex_shrink_0()
                    .mb_2()
                    .pl_2()
                    .border_b_1()
                    .border_color(rgb(RULE))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(section.title()),
                    )
                    .child(
                        Button::new("pin-sidebar")
                            .small()
                            .ghost()
                            .icon(pin)
                            .tooltip(if self.sidebar.pinned {
                                "Unpin sidebar"
                            } else {
                                "Pin sidebar"
                            })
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
