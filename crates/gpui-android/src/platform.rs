use crate::{input::*, queue::Queue};
use gpui::{
    App, Modifiers, MouseExitEvent, MouseMoveEvent, PinchEvent, PlatformInput, ScrollDelta,
    ScrollEvent, TouchEvent, TouchId, TouchPhase, Window, point, px,
};
use gpui_mobile::android::host;
pub use gpui_mobile::android::jni as mobile;
use jni::{Env, objects::JObject};
use ndk::{
    looper::{FdEvent, ThreadLooper},
    native_window::NativeWindow,
};
use std::{
    cell::Cell,
    fs::File,
    io::{Read, Write},
    os::fd::{AsFd, FromRawFd},
    sync::{
        LazyLock, Once,
        atomic::{AtomicI64, Ordering::AcqRel},
    },
};

mod native;
mod surface;
pub use native::native_activity;

// Required by the android-activity glue linked by gpui-mobile. Neither of
// these entry points starts a second android-activity event loop.
#[unsafe(no_mangle)]
pub fn android_main(_app: android_activity::AndroidApp) {}

/// Register the current Activity on its UI thread. Recreating it updates
/// the Java reference without constructing another GPUI application.
pub fn start(env: &mut Env, activity: &JObject, launch: fn(&mut App)) -> Result<(), String> {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        android_logger::init_once(
            android_logger::Config::default()
                .with_tag("GPUI")
                .with_max_level(log::LevelFilter::Info),
        );
        mobile::install_panic_hook();
    });
    mobile::set_host_activity(env, activity)?;
    host::start(launch);
    Ok(())
}

struct Transport {
    queue: Queue,
    signal: File,
}

static TRANSPORT: LazyLock<Transport> = LazyLock::new(|| {
    // SAFETY: no borrowed pointers. A successful eventfd returns a new
    // descriptor, owned exclusively by this process-lived File.
    let fd = unsafe { libc::eventfd(0, libc::EFD_NONBLOCK | libc::EFD_CLOEXEC) };
    assert!(fd >= 0, "eventfd: {}", std::io::Error::last_os_error());
    Transport {
        queue: Queue::new(),
        signal: unsafe { File::from_raw_fd(fd) },
    }
});

impl Transport {
    fn wake(&self) {
        if self.queue.request_wake()
            && let Err(e) = (&self.signal).write_all(&1u64.to_ne_bytes())
        {
            log::error!("GPUI input wake failed: {e}");
        }
    }

    fn cancel(&self) {
        self.queue.reset();
        self.wake();
    }
}

static ATTACHED: AtomicI64 = AtomicI64::new(0);
fn attach(window: NativeWindow, density: f32) -> i64 {
    static SERIAL: AtomicI64 = AtomicI64::new(1);
    let token = SERIAL.fetch_add(1, AcqRel);
    TRANSPORT.cancel();
    ATTACHED.store(token, std::sync::atomic::Ordering::Release);
    host::surface_created(window, density);
    token
}

fn detach(token: i64) {
    if token != 0
        && ATTACHED
            .compare_exchange(token, 0, AcqRel, std::sync::atomic::Ordering::Acquire)
            .is_ok()
    {
        TRANSPORT.cancel();
        host::surface_destroyed();
    }
}

thread_local! {
    static PINCH: Cell<Option<gpui::Bounds<gpui::Pixels>>> = const { Cell::new(None) };
}

/// Set on the window thread during layout. Both contacts must be in this
/// region (logical window pixels) to transfer a one-finger gesture to zoom.
pub fn set_pinch_region(region: Option<gpui::Bounds<gpui::Pixels>>) {
    PINCH.set(region);
}

/// Number of input queue overruns since process startup.
pub fn input_overflows() -> u64 {
    TRANSPORT.queue.overflows()
}

/// Bind exactly one GPUI window, from the open_window callback.
pub fn bind(window: &Window, cx: &App) {
    OWNER.with_borrow_mut(|slot| {
        assert!(slot.is_none(), "only one primary GPUI window is supported");
        *slot = Some(Owner {
            context: window.to_async(cx),
            recognizer: Recognizer::default(),
        });
    });
    let looper = ThreadLooper::for_thread().expect("bind on GPUI's Android looper");
    looper
        .add_fd_with_callback(TRANSPORT.signal.as_fd(), FdEvent::INPUT, move |_, _| {
            // The mobile host polls this looper outside its App borrow. No GPUI
            // state or framework MotionEvent ever crosses a thread boundary.
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _ = (&TRANSPORT.signal).read_exact(&mut [0; 8]);
                TRANSPORT.queue.drain(dispatch);
                if TRANSPORT.queue.rearm() {
                    TRANSPORT.wake();
                }
            }));
            result.is_ok()
        })
        .expect("register GPUI input eventfd");
    native::bind_looper();
}

impl From<Phase> for TouchPhase {
    fn from(phase: Phase) -> Self {
        match phase {
            Phase::Start => Self::Started,
            Phase::Move => Self::Moved,
            Phase::End => Self::Ended,
            Phase::Cancel => Self::Cancelled,
        }
    }
}

struct Owner {
    context: gpui::AsyncWindowContext,
    recognizer: Recognizer,
}

thread_local! {
    static OWNER: std::cell::RefCell<Option<Owner>> = const {std::cell::RefCell::new(None)};
}

fn dispatch(sample: Option<&Sample>) {
    OWNER.with_borrow_mut(|slot| {
        let Some(Owner {
            context,
            recognizer,
        }) = slot.as_mut()
        else {
            return;
        };
        let _ = context.update(|window, cx| {
            let scale = window.scale_factor();
            let position = |x, y| point(px(x / scale), px(y / scale));
            let eligible =
                |p: Contact| PINCH.get().is_some_and(|b| b.contains(&position(p.x, p.y)));
            let send = |g| {
                let input = match g {
                    Gesture::Touch(id, phase, p) => PlatformInput::Touch(TouchEvent {
                        id: TouchId(id),
                        phase: phase.into(),
                        position: position(p.x, p.y),
                        predicted_position: None,
                        force: sample.and_then(|s| s.force(phase, p)),
                    }),
                    Gesture::Pinch(phase, x, y, delta) => PlatformInput::Pinch(PinchEvent {
                        phase: phase.into(),
                        position: position(x, y),
                        delta,
                        modifiers: Default::default(),
                    }),
                    Gesture::Hover(p, false, keys) => PlatformInput::MouseMove(MouseMoveEvent {
                        position: position(p.x, p.y),
                        pressed_button: None,
                        modifiers: modifiers(keys),
                    }),
                    Gesture::Hover(p, true, keys) => PlatformInput::MouseExited(MouseExitEvent {
                        position: position(p.x, p.y),
                        pressed_button: None,
                        modifiers: modifiers(keys),
                    }),
                    Gesture::Wheel(p, [dx, dy], keys) => PlatformInput::Scroll(ScrollEvent {
                        position: position(p.x, p.y),
                        delta: ScrollDelta::Lines(point(dx, dy)),
                        modifiers: modifiers(keys),
                        touch_phase: TouchPhase::Moved,
                        ..ScrollEvent::default()
                    }),
                };
                window.dispatch_event(input, cx);
            };
            match sample {
                Some(sample) => recognizer.process(sample, eligible, send),
                None => recognizer.cancel(send),
            }
        });
    });
}

fn modifiers(keys: i32) -> Modifiers {
    // Android MotionEvent.getMetaState and AMotionEvent_getMetaState agree.
    let state = ndk::event::MetaState(keys as u32);
    Modifiers {
        control: state.ctrl_on(),
        shift: state.shift_on(),
        alt: state.alt_on(),
        platform: state.meta_on(),
        function: state.function_on(),
    }
}
