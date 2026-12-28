//! JNI for dev.gpui.android.GpuiSurfaceView. No app-specific symbols.
use super::*;
use jni::{
    EnvUnowned,
    errors::{Error, Result, ThrowRuntimeExAndDefault},
    objects::{JClass, JFloatArray, JIntArray},
};
use std::sync::atomic::Ordering::Acquire;

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_gpui_android_GpuiSurfaceView_attach<'local>(
    mut env: EnvUnowned<'local>,
    _: JClass<'local>,
    previous: i64,
    surface: JObject<'local>,
    density: f32,
) -> i64 {
    env.with_env(|env| -> Result<i64> {
        if previous != ATTACHED.load(Acquire) {
            env.throw("GPUI already has a live surface")?;
            return Ok(0);
        }
        // SAFETY: SurfaceHolder supplied this live Surface for this JNI frame.
        // NativeWindow acquires an independent reference and releases it on drop.
        let window =
            unsafe { NativeWindow::from_surface(env.get_raw().cast(), surface.as_raw().cast()) }
                .ok_or(Error::NullPtr("ANativeWindow_fromSurface"))?;
        Ok(attach(window, density))
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_gpui_android_GpuiSurfaceView_detach(
    mut env: EnvUnowned,
    _: JClass,
    token: i64,
) {
    env.with_env(|_| -> Result<()> {
        detach(token);
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_gpui_android_GpuiSurfaceView_active(
    mut env: EnvUnowned,
    _: JClass,
    resumed: bool,
) {
    env.with_env(|_| -> Result<()> {
        if resumed {
            host::resumed()
        } else {
            TRANSPORT.cancel();
            host::paused()
        }
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_gpui_android_GpuiSurfaceView_cancel(
    mut env: EnvUnowned,
    _: JClass,
    token: i64,
) {
    env.with_env(|_| -> Result<()> {
        if token != 0 && ATTACHED.load(Acquire) == token {
            TRANSPORT.cancel()
        }
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

fn publish(token: i64, s: Sample) -> bool {
    if token == 0 || token != ATTACHED.load(Acquire) {
        return false;
    }
    let ok = TRANSPORT.queue.push(s);
    TRANSPORT.wake();
    ok
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_gpui_android_GpuiSurfaceView_touch(
    _: EnvUnowned,
    _: JClass,
    token: i64,
    time_ns: i64,
    action: i32,
    index: i32,
    flags: i32,
    device: i32,
    id: i32,
    x: f32,
    y: f32,
    id1: i32,
    x1: f32,
    y1: f32,
    pressure: f32,
) -> bool {
    std::panic::catch_unwind(|| {
        let mut contacts = [Contact::default(); MAX];
        contacts[0] = Contact { id, x, y };
        contacts[1] = Contact {
            id: id1,
            x: x1,
            y: y1,
        };
        publish(
            token,
            Sample {
                time_ns,
                device,
                action,
                index: index as usize,
                flags,
                count: if id1 == -1 { 1 } else { 2 },
                contacts,
                pointer: Pointer {
                    pressure: (pressure >= 0.).then_some(pressure),
                    ..Pointer::default()
                },
            },
        )
    })
    .unwrap_or(false)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_gpui_android_GpuiSurfaceView_pointer(
    _: EnvUnowned,
    _: JClass,
    token: i64,
    time_ns: i64,
    action: i32,
    device: i32,
    modifiers: i32,
    x: f32,
    y: f32,
    horizontal: f32,
    vertical: f32,
) -> bool {
    std::panic::catch_unwind(|| {
        let mut contacts = [Contact::default(); MAX];
        contacts[0] = Contact { id: 0, x, y };
        publish(
            token,
            Sample {
                time_ns,
                device,
                action,
                index: 0,
                flags: 0,
                count: 1,
                contacts,
                pointer: Pointer {
                    modifiers,
                    wheel: [horizontal, vertical],
                    pressure: None,
                },
            },
        )
    })
    .unwrap_or(false)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_gpui_android_GpuiSurfaceView_touchMany<'local>(
    mut env: EnvUnowned<'local>,
    _: JClass<'local>,
    token: i64,
    time_ns: i64,
    action: i32,
    index: i32,
    flags: i32,
    device: i32,
    count: i32,
    ids: JIntArray<'local>,
    xs: JFloatArray<'local>,
    ys: JFloatArray<'local>,
) -> bool {
    env.with_env(|env| -> Result<bool> {
        let count = count as usize;
        if token == 0 || token != ATTACHED.load(Acquire) {
            return Ok(false);
        }
        if !(3..=MAX).contains(&count)
            || ids.len(env)? < count
            || xs.len(env)? < count
            || ys.len(env)? < count
        {
            TRANSPORT.cancel();
            return Ok(false);
        }
        let mut id = [0; MAX];
        let mut x = [0.; MAX];
        let mut y = [0.; MAX];
        ids.get_region(env, 0, &mut id[..count])?;
        xs.get_region(env, 0, &mut x[..count])?;
        ys.get_region(env, 0, &mut y[..count])?;
        let contacts = std::array::from_fn(|i| Contact {
            id: id[i],
            x: x[i],
            y: y[i],
        });
        Ok(publish(
            token,
            Sample {
                time_ns,
                device,
                action,
                index: index as usize,
                flags,
                count,
                contacts,
                pointer: Pointer::default(),
            },
        ))
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}
