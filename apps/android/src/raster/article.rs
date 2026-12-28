//! GPUI positions the native WebView. Only the visible HTML preview needs
//! an article, and only a fresh document or Activity needs the full bytes.
use super::{Raster, Viewer};
use gpui::{AppContext, Context, Task};
use std::sync::atomic::{AtomicU64, Ordering};

static ACTIVITY: AtomicU64 = AtomicU64::new(0);

#[cfg(target_os = "android")]
pub(crate) fn activity_changed() {
    ACTIVITY.fetch_add(1, Ordering::Release);
}

pub(crate) fn activity_generation() -> u64 {
    ACTIVITY.load(Ordering::Acquire)
}

#[derive(Default)]
pub(super) struct Article {
    generation: u64,
    placement: Option<[f32; 4]>,
    pending: Option<Task<()>>,
    html: Option<Result<Vec<u8>, String>>,
    sent: bool,
}

impl Article {
    pub fn invalidate(&mut self) {
        self.pending = None;
        self.html = None;
        self.sent = false;
    }

    fn place(&mut self, rect: Option<[f32; 4]>) {
        let generation = activity_generation();
        if self.generation != generation {
            self.generation = generation;
            self.placement = None;
            self.sent = false;
        }
        let html = self.html.as_ref().and_then(|result| result.as_deref().ok());
        let target = rect.filter(|r| html.is_some() && r[2] > 0. && r[3] > 0.);
        let send = target.is_some() && !self.sent;
        if target == self.placement && !send {
            return;
        }
        self.placement = target;
        self.sent |= send;
        #[cfg(target_os = "android")]
        crate::bridge::show_article(
            target.unwrap_or_default(),
            html.filter(|_| send).unwrap_or_default(),
        );
    }
}

impl Raster {
    pub fn article(&mut self, rect: Option<[f32; 4]>, cx: &mut Context<Viewer>) {
        if rect.is_some()
            && self.article.pending.is_none()
            && self.article.html.is_none()
            && let Some(doc) = self.preview_document().cloned()
        {
            let revision = self.revision;
            let export = cx.background_spawn(async move { doc.export("html", 0) });
            self.article.pending = Some(cx.spawn(async move |this, cx| {
                let result = export.await;
                let _ = this.update(cx, |view, cx| {
                    if view.raster.revision == revision {
                        view.raster.article.html = Some(result);
                        view.raster.article.pending = None;
                        cx.notify();
                    }
                });
            }));
        }
        self.article.place(rect);
    }

    pub fn article_status(&self) -> &str {
        if self.build.as_ref().is_some_and(|build| build.blank) {
            return "Start writing to see your preview";
        }
        match &self.article.html {
            Some(Err(message)) => message,
            Some(Ok(_)) => "",
            None => "Preparing article…",
        }
    }
}

#[cfg(all(test, not(target_os = "android")))]
mod tests {
    use super::*;

    #[test]
    fn loading_or_invalidating_content_removes_the_native_overlay() {
        let mut article = Article::default();
        let rect = Some([0., 120., 320., 480.]);
        article.place(rect);
        assert!(article.placement.is_none());
        article.html = Some(Ok(b"<article>First</article>".to_vec()));
        article.place(rect);
        assert_eq!(article.placement, rect);
        assert!(article.sent);
        article.place(None); // Opening the menu hides the overlay but preserves its DOM.
        assert!(article.placement.is_none());
        assert!(article.sent);
        article.place(rect);
        article.invalidate();
        article.place(rect);
        assert!(!article.sent);
        assert!(article.placement.is_none());
        article.html = Some(Err("No article".into()));
        article.place(rect);
        assert!(article.placement.is_none());
    }
}
