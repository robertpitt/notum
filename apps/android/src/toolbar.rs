//! Phone composition of the same mode switch, buttons and rows as the desktop.
use crate::{
    Command as C, Panel, Pending, Viewer,
    accessibility::Accessible,
    viewport::{MAX_ZOOM, MIN_ZOOM},
};
use gpui::{AnyElement, Context, Div, FontWeight, Role, div, prelude::*, px, rgb};
use notem_ui::{
    Density::Touch, Icon, Mode, Tone, action, bar, color::*, icon_button, mode_button, segments,
};

pub const BAR: f32 = 54.;
pub const STATUS: f32 = 32.;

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
        icon_button(name, name, tone, Touch)
            .child(icon.paint(color))
            .when(enabled, |b| {
                b.accessible(&self.access, name, &command)
                    .on_click(cx.listener(move |v, _, _, cx| v.dispatch(command.clone(), cx)))
            })
            .into_any_element()
    }

    fn label(&self, name: &'static str, command: C, cx: &mut Context<Self>) -> AnyElement {
        action(name, name, Tone::Plain, Touch)
            .accessible(&self.access, name, &command)
            .on_click(cx.listener(move |v, _, _, cx| v.dispatch(command.clone(), cx)))
            .into_any_element()
    }

    pub(super) fn header(&self, cx: &mut Context<Self>) -> Div {
        let ready = self.pending.is_none();
        let wide = self.width > 610.;
        let switch = segments().children(Mode::ALL.into_iter().map(|mode| {
            mode_button(mode, self.mode(), Touch)
                .accessible(&self.access, mode.label(), &C::Mode(mode))
                .on_click(cx.listener(move |v, _, _, cx| v.dispatch(C::Mode(mode), cx)))
        }));
        bar(BAR)
            .bg(rgb(CHROME))
            .justify_between()
            .when(self.width >= 340., |b| b.px(px(6.)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .when(self.width >= 317., |r| {
                        r.child(self.icon(Icon::Open, "Open", C::Open, ready, cx))
                    })
                    .when(self.width >= 370., |r| {
                        r.child(self.icon(Icon::Add, "New", C::Panel(Panel::New), ready, cx))
                    })
                    .when(wide, |r| {
                        r.child(self.icon(
                            Icon::Documents,
                            "Documents",
                            C::Panel(Panel::Documents),
                            true,
                            cx,
                        ))
                    }),
            )
            .child(switch)
            .child(
                div()
                    .flex()
                    .items_center()
                    .when(wide, |r| {
                        r.child(self.icon(
                            Icon::Export,
                            "Export",
                            C::Panel(Panel::Export),
                            ready,
                            cx,
                        ))
                    })
                    .child(self.icon(Icon::Save, "Save", C::Save(false), ready, cx))
                    .child(self.icon(Icon::More, "Actions", C::Panel(Panel::Main), true, cx)),
            )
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
        } else if self.mode() == Mode::Write && self.preferences.word_count {
            format!(
                "{} word{}",
                tab.words,
                if tab.words == 1 { "" } else { "s" }
            )
        } else if self.preferences.format == notem_ui::PreviewFormat::Html {
            "HTML".to_owned()
        } else if self.page_count > 0 {
            format!(
                "{} page{}",
                self.page_count,
                if self.page_count == 1 { "" } else { "s" }
            )
        } else {
            String::new()
        };
        bar(STATUS)
            .px(px(14.))
            .gap(px(8.))
            .text_size(px(13.))
            .border_b_1()
            .border_color(rgb(RULE))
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
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(if tab.dirty() { ACCENT } else { INK }))
                    .font_weight(FontWeight::MEDIUM)
                    .on_click(
                        cx.listener(|v, _, _, cx| v.dispatch(C::Panel(Panel::Documents), cx)),
                    ),
            )
            .child(
                div()
                    .id("document-detail")
                    .accessible(
                        &self.access,
                        &status,
                        &C::Panel(if hint {
                            Panel::Help
                        } else if problems {
                            Panel::Problems
                        } else {
                            Panel::Outline
                        }),
                    )
                    .role(Role::Button)
                    .flex_none()
                    .text_color(rgb(if problems { ERROR } else { SUBTLE }))
                    .child(status)
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.dispatch(
                            C::Panel(if hint {
                                Panel::Help
                            } else if problems {
                                Panel::Problems
                            } else {
                                Panel::Outline
                            }),
                            cx,
                        )
                    })),
            )
    }

    pub(super) fn footer(&self, cx: &mut Context<Self>) -> Div {
        let bar = bar(BAR)
            .border_t_1()
            .border_color(rgb(RULE))
            .justify_between()
            .px(px(if self.width >= 360. { 10. } else { 2. }));
        let article = self.preferences.format == notem_ui::PreviewFormat::Html;
        if self.mode() == Mode::Read && article {
            return bar
                .child(self.label("Outline", C::Panel(Panel::Outline), cx))
                .child(self.label("HTML", C::Panel(Panel::Settings), cx))
                .child(self.label("Export", C::Panel(Panel::Export), cx));
        }
        if self.mode() == Mode::Read {
            return bar
                .child(self.page_controls(cx))
                .child(self.zoom_controls(cx));
        }
        bar.child(self.icon(Icon::Undo, "Undo", C::Edit("undo"), true, cx))
            .child(self.icon(Icon::Redo, "Redo", C::Edit("redo"), true, cx))
            .when(self.width >= 345., |b| {
                b.child(self.label("Bold", C::Wrap("**"), cx))
                    .child(self.label("Italic", C::Wrap("*"), cx))
            })
            .child(self.label("Insert", C::Panel(Panel::Insert), cx))
            .child(self.icon(Icon::Find, "Find", C::Edit("find"), true, cx))
            .when(self.width >= 560., |b| {
                b.child(self.icon(
                    Icon::Tools,
                    "Editing tools",
                    C::Panel(Panel::Edit),
                    true,
                    cx,
                ))
            })
            .when(
                self.mode() == Mode::Split && !article && self.width >= 770.,
                |b| {
                    b.child(self.page_controls(cx))
                        .child(self.zoom_controls(cx))
                },
            )
    }

    fn page_controls(&self, cx: &mut Context<Self>) -> Div {
        let i = self.viewport.current_page();
        let count = self.page_count;
        let label = if count == 0 {
            "—".to_owned()
        } else if self.width < 345. {
            format!("{}", i + 1)
        } else {
            format!("{} / {count}", i + 1)
        };
        div()
            .flex()
            .items_center()
            .child(self.icon(Icon::Previous, "Previous page", C::Previous, i > 0, cx))
            .child(
                action("outline", label.clone(), Tone::Plain, Touch)
                    .accessible(
                        &self.access,
                        &format!("Outline, page {label}"),
                        &C::Panel(Panel::Outline),
                    )
                    .on_click(cx.listener(|v, _, _, cx| v.dispatch(C::Panel(Panel::Outline), cx))),
            )
            .child(self.icon(Icon::Next, "Next page", C::Next, i + 1 < count, cx))
    }

    fn zoom_controls(&self, cx: &mut Context<Self>) -> Div {
        let zoom = self.viewport.zoom();
        let present = self.page_count > 0;
        div()
            .flex()
            .items_center()
            .bg(rgb(PANEL))
            .rounded(px(12.))
            .child(self.icon(
                Icon::Smaller,
                "Zoom out",
                C::Smaller,
                present && zoom > MIN_ZOOM,
                cx,
            ))
            .child(
                action("fit", format!("{:.0}%", zoom * 100.), Tone::Selected, Touch)
                    .aria_label("Fit width")
                    .accessible(
                        &self.access,
                        &format!("Fit width, {:.0} percent", zoom * 100.),
                        &C::Fit,
                    )
                    .on_click(cx.listener(|v, _, _, cx| v.dispatch(C::Fit, cx))),
            )
            .child(self.icon(
                Icon::Larger,
                "Zoom in",
                C::Larger,
                present && zoom < MAX_ZOOM,
                cx,
            ))
            .when(self.width >= 422., |r| {
                r.child(self.icon(Icon::Fit, "Fit width", C::Fit, present, cx))
            })
    }
}
