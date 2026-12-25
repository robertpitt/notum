use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{ffi::c_void, ptr::NonNull};

unsafe extern "C" {
    fn notum_pdf_open(bytes: *const u8, length: usize) -> *mut c_void;
    fn notum_pdf_close(pdf: *mut c_void);
    fn notum_pdf_render(
        pdf: *mut c_void,
        page: usize,
        rgba: *mut u8,
        width: usize,
        height: usize,
    ) -> bool;
    fn notum_article_new() -> *mut c_void;
    fn notum_article_free(view: *mut c_void);
    fn notum_article_detach(view: *mut c_void);
    fn notum_article_show(view: *mut c_void, parent: *mut c_void, frame: *const f64, zoom: f64);
    fn notum_article_load(view: *mut c_void, bytes: *const u8, length: usize);
}

/// A Core Graphics document owned by one preview worker. Never shared across threads.
pub struct Pdf(NonNull<c_void>);

impl Pdf {
    /// Parse a complete PDF from an owned copy of the supplied bytes.
    pub fn open(bytes: &[u8]) -> Option<Self> {
        // SAFETY: Core Graphics copies the slice before returning a retained document.
        NonNull::new(unsafe { notum_pdf_open(bytes.as_ptr(), bytes.len()) }).map(Self)
    }

    /// Rasterize a one-based page into premultiplied RGBA with an opaque white background.
    pub fn render(&mut self, page: usize, width: usize, height: usize) -> Option<Vec<u8>> {
        if page == 0 || !(1..=4096).contains(&width) || !(1..=4096).contains(&height) {
            return None;
        }
        let mut rgba = vec![255; width * height * 4];
        // SAFETY: the exclusive document and full-size buffer remain live during the
        // synchronous call. The bitmap context is released before the buffer returns.
        unsafe { notum_pdf_render(self.0.as_ptr(), page, rgba.as_mut_ptr(), width, height) }
            .then_some(rgba)
    }
}
impl Drop for Pdf {
    fn drop(&mut self) {
        // SAFETY: one release for the document retained by notum_pdf_open.
        unsafe { notum_pdf_close(self.0.as_ptr()) };
    }
}

/// Main-thread WebKit child for a generated article. Never loads from the filesystem.
pub struct Article(NonNull<c_void>);

impl Article {
    /// Fails outside the main AppKit thread. The result cannot be sent to other threads.
    pub fn new() -> Option<Self> {
        // SAFETY: the Objective-C constructor checks the calling thread and returns
        // a retained view on success. NonNull keeps ownership on that thread.
        NonNull::new(unsafe { notum_article_new() }).map(Self)
    }

    /// Load a self-contained Notum HTML article, replacing the previous one.
    pub fn load(&mut self, html: &str) {
        // SAFETY: WebKit receives a copied NSString. No pointer into html escapes.
        unsafe { notum_article_load(self.0.as_ptr(), html.as_ptr(), html.len()) };
    }

    /// Place in top-left AppKit point coordinates [x, y, width, height].
    pub fn show(&mut self, window: &impl HasWindowHandle, frame: [f64; 4], zoom: f64) -> bool {
        let Ok(handle) = window.window_handle() else {
            return false;
        };
        let RawWindowHandle::AppKit(parent) = handle.as_raw() else {
            return false;
        };
        if !frame.iter().all(|v| v.is_finite())
            || frame[2] <= 0.
            || frame[3] <= 0.
            || !(0.5..=3.).contains(&zoom)
        {
            return false;
        }
        // SAFETY: the borrowed AppKit window handle supplies a live NSView. The
        // frame slice is read synchronously. AppKit manages parent/child lifetimes.
        unsafe {
            notum_article_show(
                self.0.as_ptr(),
                parent.ns_view.as_ptr(),
                frame.as_ptr(),
                zoom,
            )
        };
        true
    }

    /// Remove the view while preserving scroll position for the next attachment.
    pub fn detach(&mut self) {
        // SAFETY: the view stays retained until Drop.
        unsafe { notum_article_detach(self.0.as_ptr()) };
    }
}
impl Drop for Article {
    fn drop(&mut self) {
        // SAFETY: balance exactly one retained Objective-C reference on its main thread.
        unsafe { notum_article_free(self.0.as_ptr()) };
    }
}
