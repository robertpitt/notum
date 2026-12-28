//! NativeActivity owns its input queue. Only the window looper reads it.
//! Android serializes lifecycle callbacks on the UI thread. Queue lifetime
//! is protected across threads only while acquiring and finishing an event.
use super::*;
use jni::{EnvUnowned, errors::ThrowRuntimeExAndDefault};
use ndk::{
    asset::AssetManager,
    configuration::Configuration,
    event::{Axis, InputEvent, MotionEvent, ToolType},
    input_queue::InputQueue,
    looper::ForeignLooper,
};
use ndk_sys::{AInputQueue, ANativeActivity as Activity, ANativeWindow};
use std::{
    ffi::c_void,
    ptr::{self, NonNull},
    sync::{
        Mutex,
        atomic::{
            AtomicBool, AtomicPtr,
            Ordering::{Acquire, Release},
        },
    },
};

static CURRENT: AtomicPtr<Activity> = AtomicPtr::new(ptr::null_mut());
static RESUMED: AtomicBool = AtomicBool::new(false);
static INPUT: Mutex<Input> = Mutex::new(Input {
    looper: None,
    queue: None,
});

struct Input {
    looper: Option<ForeignLooper>,
    queue: Option<InputQueue>,
}

impl Input {
    fn attach(&self) {
        if let (Some(looper), Some(queue)) = (&self.looper, &self.queue) {
            // SAFETY: the UI callback keeps the queue alive until detach.
            // The looper is retained by ForeignLooper. No user pointer escapes.
            unsafe {
                ndk_sys::AInputQueue_attachLooper(
                    queue.ptr().as_ptr(),
                    looper.ptr().as_ptr(),
                    -1,
                    Some(ready),
                    ptr::null_mut(),
                );
            }
        }
    }
    fn detach(&mut self) {
        if let Some(queue) = self.queue.take() {
            queue.detach_looper();
            TRANSPORT.cancel();
        }
    }
}

pub(super) fn bind_looper() {
    if !CURRENT.load(Acquire).is_null() {
        let mut state = INPUT.lock().unwrap();
        state.looper = ForeignLooper::for_thread();
        state.attach();
    }
}

fn motion(event: &MotionEvent) -> Option<Sample> {
    let action = i32::from(event.action());
    if !matches!(
        action,
        DOWN | UP | ADD | REMOVE | MOVE | CANCEL | HOVER_ENTER | HOVER_MOVE | HOVER_EXIT | SCROLL
    ) {
        return None;
    }
    let mut pointer = Pointer::default();
    if let Some(p) = event.pointers().next() {
        if action == DOWN
            && p.tool_type() == ToolType::Mouse
            && event.button_state().0 != 0
            && !event.button_state().primary()
        {
            return None;
        }
        if matches!(p.tool_type(), ToolType::Stylus | ToolType::Eraser) {
            pointer.pressure = Some(p.pressure());
        }
        if action == SCROLL {
            pointer.wheel = [p.axis_value(Axis::Hscroll), p.axis_value(Axis::Vscroll)];
        }
        pointer.modifiers = event.meta_state().0 as i32;
    }
    let mut contacts = [Contact::default(); MAX];
    for (dst, p) in contacts.iter_mut().zip(event.pointers()) {
        *dst = Contact {
            id: p.pointer_id(),
            x: p.x(),
            y: p.y(),
        };
    }
    Some(Sample {
        time_ns: event.event_time(),
        device: event.device_id(),
        action,
        index: event.pointer_index(),
        flags: event.flags().0 as i32,
        count: event.pointer_count(),
        contacts,
        pointer,
    })
}

struct BorrowedEvent<'a> {
    queue: &'a InputQueue,
    event: Option<InputEvent>,
    handled: bool,
}

impl Drop for BorrowedEvent<'_> {
    fn drop(&mut self) {
        if let Some(event) = self.event.take() {
            self.queue.finish_event(event, self.handled);
        }
    }
}

extern "C" fn ready(_: i32, _: i32, _: *mut c_void) -> i32 {
    let result = std::panic::catch_unwind(|| {
        // Process out-of-band lifecycle cancellations before a fresh DOWN.
        TRANSPORT.queue.drain(dispatch);
        for _ in 0..crate::queue::CAPACITY {
            let sample = {
                let state = INPUT.lock().unwrap();
                let Some(queue) = state.queue.as_ref() else {
                    break;
                };
                let Ok(Some(event)) = queue.event() else {
                    break;
                };
                if matches!(event, InputEvent::KeyEvent(_)) {
                    if let Some(key) = queue.pre_dispatch(event) {
                        queue.finish_event(key, false);
                    }
                    continue;
                }
                let mut borrowed = BorrowedEvent {
                    queue,
                    event: Some(event),
                    handled: false,
                };
                if !RESUMED.load(Acquire) || ATTACHED.load(Acquire) == 0 {
                    continue;
                }
                let Some(InputEvent::MotionEvent(event)) = &borrowed.event else {
                    continue;
                };
                let Some(sample) = motion(event) else {
                    continue;
                };
                borrowed.handled = sample.valid();
                sample
            };
            // No queue lock or OS event is held during application code.
            dispatch(Some(&sample));
        }
    });
    i32::from(result.is_ok())
}

fn lifecycle(activity: *mut Activity, f: impl FnOnce() + std::panic::UnwindSafe) {
    if activity == CURRENT.load(Acquire) && std::panic::catch_unwind(f).is_err() {
        log::error!("NativeActivity callback failed");
    }
}

extern "C" fn resume(activity: *mut Activity) {
    lifecycle(activity, || {
        RESUMED.store(true, Release);
        host::resumed();
    });
}
extern "C" fn pause(activity: *mut Activity) {
    lifecycle(activity, || {
        RESUMED.store(false, Release);
        TRANSPORT.cancel();
        host::paused();
    });
}
extern "C" fn focus(activity: *mut Activity, focused: i32) {
    lifecycle(activity, || {
        if focused == 0 {
            TRANSPORT.cancel();
        }
    });
}

extern "C" fn window_created(activity: *mut Activity, ptr: *mut ANativeWindow) {
    lifecycle(activity, || {
        let Some(ptr) = NonNull::new(ptr) else { return };
        // SAFETY: NativeActivity lends both handles for this callback.
        // Acquire our own window reference. Never retain the AssetManager.
        let window = unsafe { NativeWindow::clone_from_ptr(ptr) };
        let density = NonNull::new(unsafe { (*activity).assetManager })
            .and_then(|assets| {
                let assets = unsafe { AssetManager::from_ptr(assets) };
                Configuration::from_asset_manager(&assets).density()
            })
            .unwrap_or(160);
        attach(window, density as f32 / 160.);
    });
}

extern "C" fn window_destroyed(activity: *mut Activity, _: *mut ANativeWindow) {
    lifecycle(activity, || detach(ATTACHED.load(Acquire)));
}

extern "C" fn queue_created(activity: *mut Activity, ptr: *mut AInputQueue) {
    lifecycle(activity, || {
        let Some(ptr) = NonNull::new(ptr) else { return };
        let mut state = INPUT.lock().unwrap();
        state.detach();
        // SAFETY: available exclusively through INPUT until queue_destroyed.
        state.queue = Some(unsafe { InputQueue::from_ptr(ptr) });
        state.attach();
    });
}
extern "C" fn queue_destroyed(activity: *mut Activity, ptr: *mut AInputQueue) {
    lifecycle(activity, || {
        let mut state = INPUT.lock().unwrap();
        if state
            .queue
            .as_ref()
            .is_some_and(|q| q.ptr().as_ptr() == ptr)
        {
            state.detach();
        }
    });
}
extern "C" fn destroy(activity: *mut Activity) {
    lifecycle(activity, || {
        RESUMED.store(false, Release);
        INPUT.lock().unwrap().detach();
        detach(ATTACHED.load(Acquire));
        CURRENT.store(ptr::null_mut(), Release);
    });
}

/// Start the whole-window driver from a custom NativeActivity create callback.
///
/// # Safety
/// Pass the live, unmodified first argument from the platform's creation
/// callback on the UI thread. No other glue may own the callback table.
pub unsafe fn native_activity(activity: *mut c_void, launch: fn(&mut App)) {
    let activity = activity.cast::<Activity>();
    if activity.is_null() {
        return;
    }
    if CURRENT
        .compare_exchange(ptr::null_mut(), activity, AcqRel, Acquire)
        .is_err()
    {
        // SAFETY: an overlapping second Activity is live but unsupported.
        unsafe { ndk_sys::ANativeActivity_finish(activity) };
        return;
    }
    // SAFETY: NativeActivity owns these references and its callback table.
    // They are borrowed only on this UI thread during creation.
    let activity = unsafe { &mut *activity };
    let callbacks = unsafe { &mut *activity.callbacks };
    callbacks.onResume = Some(resume);
    callbacks.onPause = Some(pause);
    callbacks.onWindowFocusChanged = Some(focus);
    callbacks.onNativeWindowCreated = Some(window_created);
    callbacks.onNativeWindowResized = Some(window_created);
    callbacks.onNativeWindowDestroyed = Some(window_destroyed);
    callbacks.onInputQueueCreated = Some(queue_created);
    callbacks.onInputQueueDestroyed = Some(queue_destroyed);
    callbacks.onDestroy = Some(destroy);
    let mut env = unsafe { EnvUnowned::from_raw(activity.env.cast()) };
    env.with_env(|env| -> jni::errors::Result<()> {
        // SAFETY: clazz is the framework's live Activity global reference.
        // start creates a separate global reference before returning.
        let object = unsafe { JObject::from_raw(env, activity.clazz.cast()) };
        if let Err(error) = start(env, &object, launch) {
            return env.throw(error);
        }
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>();
}
