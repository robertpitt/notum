//! Phone composition of the same mode switch, buttons and rows as the desktop.
use crate::{
    Command as C, Panel, Pending, Viewer,
    accessibility::Accessible,
    viewport::{MAX_ZOOM, MIN_ZOOM},
};
use gpui::{AnyElement, Context, Div, FontWeight, Role, div, prelude::*, px, rgb};
use notem_ui::{Density::Touch, Icon, Mode, Tone, action, color::*, icon_button, mode_button};

pub const BAR: f32 = Touch.bar_height();
pub const HEADER: f32 = notem_ui::metrics::TOUCH_HEADER;

impl Viewer {
    pub(super) fn icon(
        &self,
        icon: Icon,
        name: &'static str,
        command: C,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tone = if !enabled {
            Tone::Muted
        } else if icon == Icon::Save && self.docs.current().dirty() {
            Tone::Primary
        } else {
            Tone::Plain
        };
        let color = match tone {
            Tone::Muted => MUTED,
            Tone::Primary => SURFACE,
            _ => INK,
        };
        icon_button(name, name, tone, self.layout.density)
            .child(icon.paint(color))
            .when(enabled, |b| {
                b.accessible(&self.access, name, &command)
                    .on_click(cx.listener(move |v, _, _, cx| v.dispatch(command.clone(), cx)))
            })
            .into_any_element()
    }

    fn label(&self, name: &'static str, command: C, cx: &mut Context<Self>) -> AnyElement {
        action(name, name, Tone::Plain, self.layout.density)
            .accessible(&self.access, name, &command)
            .on_click(cx.listener(move |v, _, _, cx| v.dispatch(command.clone(), cx)))
            .into_any_element()
    }

    pub(super) fn header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        notem_ui::mode_strip(&self.layout).children(Mode::ALL.map(|mode| {
            mode_button(mode, self.mode(), self.layout.density)
                .accessible(&self.access, mode.label(), &C::Mode(mode))
                .on_click(cx.listener(move |v, _, _, cx| v.dispatch(C::Mode(mode), cx)))
        }))
    }

    pub(super) fn status(&self, cx: &mut Context<Self>) -> Div {
        let tab = self.docs.current();
        let name = tab.name.clone();
        let label = match &self.pending {
            Some(Pending::Save(..)) => "Saving…".to_owned(),
            Some(Pending::Open) => "Opening…".to_owned(),
            Some(Pending::Publication(..)) => "Reviewing output settings…".to_owned(),
            Some(Pending::Member(..)) => "Reading project files…".to_owned(),
            Some(Pending::Export(..)) => "Exporting…".to_owned(),
            None => self.notice.clone().unwrap_or(name),
        };
        let count = self.raster.analysis().map_or(0, |a| a.diagnostics.len());
        let problems = count > 0 || self.error.is_some();
        let hint =
            self.mode() != Mode::Read && self.preferences.hover_help && self.help().is_some();
        let status = if hint {
            "Command help".into()
        } else if count > 0 {
            format!("{count} issue{}", if count == 1 { "" } else { "s" })
        } else if self.error.is_some() {
            "Preview error".to_owned()
        } else {
            format!(
                "{} word{}",
                tab.words,
                if tab.words == 1 { "" } else { "s" }
            )
        };
        let panel = if hint {
            Panel::Help
        } else if problems {
            Panel::Problems
        } else {
            Panel::Outline
        };
        let header = notem_ui::TouchHeader::resolve(
            self.layout.toolbar_region.width,
            tab.dirty(),
            self.can_focus(),
            problems || hint,
            self.mode() == Mode::Write && self.preferences.word_count,
        );
        let ready = self.pending.is_none();
        notem_ui::workspace_status(&self.layout)
            .when(header.documents, |bar| {
                bar.child(self.icon(
                    Icon::Menu,
                    "Documents",
                    C::Panel(Panel::Documents),
                    true,
                    cx,
                ))
            })
            .child(
                notem_ui::document_name(label.clone(), tab.dirty())
                    .accessible(
                        &self.access,
                        &format!(
                            "Documents, {label}{}",
                            if tab.dirty() { ", unsaved" } else { "" }
                        ),
                        &C::Panel(Panel::Documents),
                    )
                    .role(Role::Button)
                    .h(px(Touch.height()))
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(if tab.dirty() { ACCENT } else { INK }))
                    .font_weight(FontWeight::SEMIBOLD)
                    .on_click(
                        cx.listener(|v, _, _, cx| v.dispatch(C::Panel(Panel::Documents), cx)),
                    ),
            )
            .when(header.detail, |bar| {
                bar.child(
                    div()
                        .id("document-detail")
                        .h(px(Touch.height()))
                        .flex()
                        .items_center()
                        .max_w(px(104.))
                        .px(px(6.))
                        .accessible(&self.access, &status, &C::Panel(panel))
                        .role(Role::Button)
                        .flex_none()
                        .text_color(rgb(if problems { ERROR } else { SUBTLE }))
                        .child(div().truncate().child(status))
                        .on_click(cx.listener(move |v, _, _, cx| v.dispatch(C::Panel(panel), cx))),
                )
            })
            .when(header.save, |bar| {
                bar.child(self.icon(Icon::Save, "Save", C::Save(false), ready, cx))
            })
            .when(header.focus, |bar| {
                bar.child(self.icon(Icon::Expand, "Focus reading", C::Focus, true, cx))
            })
            .child(self.icon(
                Icon::Help,
                "Notum documentation",
                C::New(notem_ui::DOCUMENTATION),
                ready,
                cx,
            ))
            .child(self.icon(Icon::More, "Actions", C::Panel(Panel::Main), true, cx))
    }

    pub(super) fn footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let footer = self.layout.footer;
        use notem_ui::EditingAction::*;
        let bar = notem_ui::workspace_footer(&self.layout, |item, label, button| {
            let command = match item {
                Undo => C::Edit("undo"),
                Redo => C::Edit("redo"),
                Bold => C::Wrap("**"),
                Italic => C::Wrap("*"),
                Insert => C::Panel(Panel::Insert),
                Find => C::Edit("find"),
                Tools => C::Panel(Panel::Edit),
            };
            button
                .accessible(&self.access, label, &command)
                .on_click(cx.listener(move |v, _, _, cx| v.dispatch(command.clone(), cx)))
        });
        if !footer.editing && !footer.reading {
            return bar
                .child(self.label("Outline", C::Panel(Panel::Outline), cx))
                .child(self.label("HTML", C::Panel(Panel::Settings), cx))
                .child(self.label("Export", C::Panel(Panel::Export), cx));
        }
        bar
    }

    pub(super) fn reading_dock(&self, width: f32, cx: &mut Context<Self>) -> impl IntoElement {
        use notem_ui::ReadingAction as Read;
        let controls = notem_ui::PageControls {
            current: self.viewport.current_page(),
            count: self.page_count,
            zoom: self.viewport.zoom(),
            min_zoom: MIN_ZOOM,
            max_zoom: MAX_ZOOM,
        };
        controls.dock(width, |item, label, button| {
            let command = match item {
                Read::Previous => C::Previous,
                Read::Next => C::Next,
                Read::Outline => C::Panel(Panel::Outline),
                Read::Smaller => C::Smaller,
                Read::Larger => C::Larger,
                Read::Fit => C::Fit,
            };
            button
                .accessible(&self.access, label, &command)
                .on_click(cx.listener(move |v, _, _, cx| v.dispatch(command.clone(), cx)))
        })
    }
}
