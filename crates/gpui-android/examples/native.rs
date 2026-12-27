//! NativeActivity example with no app Java. A tap changes the whole surface.
#![cfg(target_os = "android")]

use gpui::{App, Context, Window, WindowOptions, div, prelude::*, rgb};

/// # Safety
/// Called only by NativeActivity using android.app.func_name.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gpui_create(
    activity: *mut std::ffi::c_void,
    _saved: *mut std::ffi::c_void,
    _length: usize,
) {
    // SAFETY: this is the framework creation callback and we own its table.
    unsafe { gpui_android::native_activity(activity, launch) }
}

fn launch(cx: &mut App) {
    let open = cx.open_window(WindowOptions::default(), |window, cx| {
        gpui_android::bind(window, cx);
        cx.new(|_| Example(false))
    });
    cx.spawn(async move |_| {
        if let Err(error) = open.await {
            log::error!("open_window: {error:#}");
        }
    })
    .detach();
    cx.activate(true);
}

struct Example(bool);

impl Render for Example {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("surface")
            .size_full()
            .bg(rgb(if self.0 { 0xffa226 } else { 0x12665e }))
            .on_click(cx.listener(|view, _, _, cx| {
                view.0 = !view.0;
                log::info!("NativeActivity tap: {}", view.0);
                cx.notify();
            }))
    }
}
