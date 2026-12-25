//! A single WebKit child per preview. The compiler snapshot is a cheap Rope
//! clone. Parse and fetch local assets only when the article is requested.
use super::*;
use gpui_kit::component::input::Rope;
use std::path::PathBuf;

#[derive(Default)]
pub(super) struct Article {
    source: Option<(Rope, PathBuf, notum_svg::SourceKind)>,
    pending: Option<Task<()>>,
    html: Option<String>,
    view: Option<notum_macos::Article>,
    error: Option<String>,
}

impl Article {
    pub(super) fn detach(&mut self) {
        if let Some(view) = &mut self.view {
            view.detach();
        }
    }

    fn show(&mut self, window: &mut Window, rect: Bounds<Pixels>, zoom: f32) {
        if rect.size.width <= px(0.) || rect.size.height <= px(0.) {
            self.detach();
            return;
        }
        if let Some(html) = self.html.take() {
            if self.view.is_none() {
                self.view = notum_macos::Article::new();
            }
            if let Some(view) = &mut self.view {
                view.load(&html);
            } else {
                self.error = Some("Could not create the HTML preview".into());
            }
        }
        let frame = [rect.left(), rect.top(), rect.size.width, rect.size.height]
            .map(|v| f64::from(f32::from(v)));
        if let Some(view) = &mut self.view
            && !view.show(window, frame, zoom.into())
        {
            view.detach();
            self.error = Some("Could not attach the HTML preview".into());
        }
    }
}

impl Preview {
    pub(crate) fn article_ready(&self) -> bool {
        self.article.view.is_some()
            && self.article.error.is_none()
            && self.article.pending.is_none()
            && self.article.source.is_none()
            && self.article.html.is_none()
    }
    pub(crate) fn set_article(
        &mut self,
        source: (Rope, PathBuf, notum_svg::SourceKind),
        cx: &mut Context<Self>,
    ) {
        self.article.pending = None;
        self.article.html = None;
        self.article.error = None;
        self.article.source = Some(source);
        if self.format == Format::Html {
            cx.notify();
        }
    }

    pub(super) fn article(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if !self.obscured
            && let Some((text, base, kind)) = self.article.source.take()
        {
            let render = cx.background_spawn(async move {
                notum_svg::Project::parse_as(&text.to_string(), &base, kind)
                    .and_then(|(_, paper)| notum_html::export(&paper, &base))
                    .map_err(|e| e.to_string())
            });
            self.article.pending = Some(cx.spawn(async move |this, cx| {
                let result = render.await;
                let _ = this.update(cx, |preview, cx| {
                    preview.article.pending = None;
                    match result {
                        Ok(html) => preview.article.html = Some(html),
                        Err(error) => preview.article.error = Some(error),
                    }
                    cx.notify();
                });
            }));
        }
        let view = cx.weak_entity();
        let error = self.article.error.clone();
        div()
            .size_full()
            .pb(px(if self.menu { 96. } else { 56. }))
            .child(
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgb(0xffffff))
                    .text_sm()
                    .text_color(rgb(0x636379))
                    .child(error.unwrap_or_else(|| "Preparing article…".into()))
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, _, window, cx| {
                                let _ = view.update(cx, |preview, cx| {
                                    if !preview.obscured
                                        && preview.format == Format::Html
                                        && preview.article.error.is_none()
                                    {
                                        preview.article.show(window, bounds, preview.zoom);
                                        if preview.article.error.is_some() {
                                            cx.notify();
                                        }
                                    }
                                });
                            },
                        )
                        .absolute()
                        .inset_0(),
                    ),
            )
            .into_any_element()
    }
}
