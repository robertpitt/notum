//! Touch page navigation and zoom controls shared by the GPUI hosts.
use crate::{DOCK_INSET, Density, Icon, Tone, action, color::*, icon_button};
use gpui::{Div, Stateful, div, prelude::*, px, relative, rgb};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadingAction {
    Previous,
    Next,
    Outline,
    Smaller,
    Larger,
    Fit,
}

/// Current zero-based page, document length and zoom factors (1.0 means fit).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageControls {
    pub current: usize,
    pub count: usize,
    pub zoom: f32,
    pub min_zoom: f32,
    pub max_zoom: f32,
}

impl PageControls {
    /// Mount as the last child of a relative preview. Hit areas stay 48 px
    /// even when the dock must scroll in a narrow resizable pane.
    pub fn dock(
        self,
        width: f32,
        mut bind: impl FnMut(ReadingAction, &str, Stateful<Div>) -> Stateful<Div>,
    ) -> Stateful<Div> {
        use ReadingAction::*;
        let density = Density::Touch;
        let wide = width >= 422.;

        let present = self.count > 0;
        let page = if !present {
            "—".to_owned()
        } else if width >= 345. {
            format!("{} / {}", self.current + 1, self.count)
        } else {
            (self.current + 1).to_string()
        };
        let outline = format!("Outline, page {page}");
        let zoom = format!("{:.0}%", self.zoom * 100.);
        let fit = format!("Fit width, {zoom}");
        let mut icon =
            |cmd, glyph: Icon, label: &'static str, enabled| {
                let tone = if enabled { Tone::Plain } else { Tone::Muted };
                let button = icon_button(label, label, tone, density)
                    .child(glyph.paint(if enabled { INK } else { MUTED }));
                if enabled {
                    bind(cmd, label, button)
                } else {
                    button
                }
            };
        let previous = icon(Previous, Icon::Previous, "Previous page", self.current > 0);
        let next = icon(Next, Icon::Next, "Next page", self.current + 1 < self.count);
        let smaller = icon(
            Smaller,
            Icon::Smaller,
            "Zoom out",
            present && self.zoom > self.min_zoom,
        );
        let larger = icon(
            Larger,
            Icon::Larger,
            "Zoom in",
            present && self.zoom < self.max_zoom,
        );
        let extra = wide.then(|| icon(Fit, Icon::Fit, "Fit width", present));
        let group = || {
            div()
                .flex()
                .flex_grow(1.)
                .flex_shrink_0()
                .justify_center()
                .items_center()
        };
        let number = action("outline", page, Tone::Plain, density)
            .px(px(5.))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .aria_label(outline.clone());
        let percent = action("fit", zoom, Tone::Plain, density)
            .px(px(5.))
            .text_color(rgb(SUBTLE))
            .aria_label(fit.clone());
        div()
            .id("reading-dock")
            .absolute()
            .bottom(px(DOCK_INSET))
            // The preview centres absolute children. A percentage tracks live
            // split drags even before the next canvas measurement is delivered.
            .w(relative(0.94))
            .max_w(px(if wide { 394. } else { 346. }))
            .h(px(density.height()))
            .flex()
            .items_center()
            .justify_between()
            .overflow_x_scroll()
            .occlude()
            .bg(rgb(SURFACE))
            .border_1()
            .border_color(rgb(RULE))
            .rounded_full()
            .shadow_md()
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(
                group()
                    .child(previous)
                    .child(bind(Outline, &outline, number))
                    .child(next),
            )
            .child(
                group()
                    .border_l_1()
                    .border_color(rgb(RULE))
                    .child(smaller)
                    .child(bind(Fit, &fit, percent))
                    .child(larger)
                    .children(extra),
            )
    }
}
