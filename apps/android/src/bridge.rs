//! JNI entry points on the Android UI thread. Only the GPUI thread owns the view.

use gpui::{App, AppContext, WindowOptions};
use gpui_mobile::android::{host, jni as mobile};
use jni::{
    EnvUnowned,
    errors::{Error, Result, ThrowRuntimeExAndDefault},
    objects::{JFloatArray, JIntArray, JObject},
};
use ndk::native_window::NativeWindow;

use crate::Viewer;

// gpui-mobile also links android-activity's NativeActivity glue, which imports
// this Rust symbol. MainActivity uses nativeStart instead and never calls it.
#[unsafe(no_mangle)]
pub fn android_main(_app: android_activity::AndroidApp) {}

fn launch(cx: &mut App) {
    let open = cx.open_window(WindowOptions::default(), |window, cx| {
        cx.new(|cx| Viewer::new(window, cx))
    });
    cx.spawn(async move |_| match open.await {
        Ok(_) => log::info!("Notum viewer ready"),
        Err(error) => log::error!("Could not open the GPUI window: {error:#}"),
    })
    .detach();
    cx.activate(true);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_notum_android_MainActivity_nativeStart<'local>(
    mut env: EnvUnowned<'local>,
    activity: JObject<'local>,
) {
    env.with_env(|env| -> Result<()> {
        android_logger::init_once(
            android_logger::Config::default()
                .with_tag("Notum")
                .with_max_level(log::LevelFilter::Info),
        );
        mobile::install_panic_hook();
        // Refresh the Activity reference on recreation. The render thread and
        // its GPUI app are process-lived, so start() launches the view once.
        if let Err(message) = mobile::set_host_activity(env, &activity) {
            return env.throw(message);
        }
        crate::raster::activity_changed();
        host::start(launch);
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_notum_android_MainActivity_nativeAttach<'local>(
    mut env: EnvUnowned<'local>,
    _activity: JObject<'local>,
    surface: JObject<'local>,
    density: f32,
) {
    env.with_env(|env| -> Result<()> {
        // SAFETY: MainActivity supplies its live Surface from SurfaceHolder.Callback
        // in this JNI frame. NativeWindow acquires its own reference and releases
        // it on drop. The casts bridge ndk and jni's different jni-sys versions.
        let window =
            unsafe { NativeWindow::from_surface(env.get_raw().cast(), surface.as_raw().cast()) }
                .ok_or(Error::NullPtr("ANativeWindow_fromSurface"))?;
        host::surface_created(window, density);
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_notum_android_MainActivity_nativeDetach(
    mut env: EnvUnowned,
    _activity: JObject,
) {
    env.with_env(|_| -> Result<()> {
        // SurfaceHolder requires us to stop drawing before this callback returns.
        host::surface_destroyed();
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_notum_android_MainActivity_nativeResume(
    mut env: EnvUnowned,
    _activity: JObject,
) {
    env.with_env(|_| -> Result<()> {
        host::resumed();
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_notum_android_MainActivity_nativePause(
    mut env: EnvUnowned,
    _activity: JObject,
) {
    env.with_env(|_| -> Result<()> {
        host::paused();
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_notum_android_MainActivity_nativeTouch<'local>(
    mut env: EnvUnowned<'local>,
    _activity: JObject<'local>,
    action: i32,
    index: i32,
    ids: JIntArray<'local>,
    xs: JFloatArray<'local>,
    ys: JFloatArray<'local>,
) -> bool {
    env.with_env(|env| -> Result<bool> {
        // A MotionEvent has at most 32 distinct pointer IDs. Pass physical
        // coordinates through unchanged. The mobile backend applies density.
        const MAX: usize = 32;
        let len = ids.len(env)?;
        if len > MAX || index as usize >= len || xs.len(env)? != len || ys.len(env)? != len {
            return Ok(false);
        }
        let mut id = [0; MAX];
        let mut x = [0.; MAX];
        let mut y = [0.; MAX];
        ids.get_region(env, 0, &mut id[..len])?;
        xs.get_region(env, 0, &mut x[..len])?;
        ys.get_region(env, 0, &mut y[..len])?;
        let pointers: [host::Pointer; MAX] = std::array::from_fn(|i| host::Pointer {
            id: id[i],
            x: x[i],
            y: y[i],
        });
        Ok(host::motion_event(
            action as u32,
            index as usize,
            &pointers[..len],
        ))
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

// SAF and the IME both require the live Activity. The host wrappers post to
// the Android looper and return before GPUI's next frame, even for a picker.
use crate::host::{Event, send, text};
use jni::{
    Env, jni_sig, jni_str,
    objects::{JClass, JString, JValue},
};

fn with_activity(f: impl FnOnce(&mut Env, &JObject) -> Result<()>) {
    if let Err(message) = mobile::with_env(|env| {
        let activity = mobile::activity(env)?;
        f(env, &activity).map_err(|e| {
            env.exception_clear();
            e.to_string()
        })
    }) {
        send(0, Event::Error(message));
    }
}

pub fn layout(visible: bool, top: f32, bottom: f32, width: f32, font_size: f32, dirty: bool) {
    with_activity(|env, activity| {
        env.call_method(
            activity,
            jni_str!("editorLayout"),
            jni_sig!("(ZFFFFZ)V"),
            &[
                JValue::Bool(visible),
                JValue::Float(top),
                JValue::Float(bottom),
                JValue::Float(width),
                JValue::Float(font_size),
                JValue::Bool(dirty),
            ],
        )?;
        Ok(())
    });
}

pub(super) fn show_article([x, y, width, height]: [f32; 4], html: &[u8]) {
    with_activity(|env, activity| {
        let data = env.byte_array_from_slice(html)?;
        env.call_method(
            activity,
            jni_str!("showArticle"),
            jni_sig!("(FFFF[B)V"),
            &[
                JValue::Float(x),
                JValue::Float(y),
                JValue::Float(width),
                JValue::Float(height),
                JValue::Object(&data),
            ],
        )?;
        Ok(())
    });
}

pub fn settings() -> String {
    let mut json = String::new();
    with_activity(|env, activity| {
        let stored = env
            .call_method(
                activity,
                jni_str!("readSettings"),
                jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        json = JString::cast_local(env, stored)?.try_to_string(env)?;
        Ok(())
    });
    json
}

pub fn save_settings(json: &str) {
    with_activity(|env, activity| {
        let stored = env.new_string(json)?;
        env.call_method(
            activity,
            jni_str!("writeSettings"),
            jni_sig!("(Ljava/lang/String;)V"),
            &[JValue::Object(&stored)],
        )?;
        Ok(())
    });
}

pub fn set_source(source: &str) {
    with_activity(|env, activity| {
        let text = env.new_string(source)?;
        env.call_method(
            activity,
            jni_str!("setSource"),
            jni_sig!("(Ljava/lang/String;I)V"),
            &[
                JValue::Object(&text),
                JValue::Int(crate::host::next_buffer()),
            ],
        )?;
        Ok(())
    });
}

pub fn open() {
    with_activity(|env, activity| {
        env.call_method(activity, jni_str!("openDocument"), jni_sig!("()V"), &[])?;
        Ok(())
    });
}

pub fn finish() {
    with_activity(|env, activity| {
        env.call_method(activity, jni_str!("leaveEditor"), jni_sig!("()V"), &[])?;
        Ok(())
    });
}

pub fn save(uri: Option<&str>, name: &str, source: &str, saved: &str) {
    if source.len() > notum_assets::MAX_SOURCE {
        send(0, Event::Error("Source exceeds 16 MiB".into()));
        return;
    }
    let expected = if uri.is_some() { saved.as_bytes() } else { &[] };
    write_document(
        uri.unwrap_or_default(),
        name,
        "",
        source.as_bytes(),
        expected,
    );
}

pub fn export(name: &str, mime: &str, bytes: &[u8]) {
    write_document("", name, mime, bytes, &[]);
}

fn write_document(uri: &str, name: &str, mime: &str, bytes: &[u8], expected: &[u8]) {
    with_activity(|env, activity| {
        let uri = env.new_string(uri)?;
        let name = env.new_string(name)?;
        let mime = env.new_string(mime)?;
        let data = env.byte_array_from_slice(bytes)?;
        let expected = env.byte_array_from_slice(expected)?;
        env.call_method(
            activity,
            jni_str!("writeDocument"),
            jni_sig!("(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;[B[B)V"),
            &[
                JValue::Object(&uri),
                JValue::Object(&name),
                JValue::Object(&mime),
                JValue::Object(&data),
                JValue::Object(&expected),
            ],
        )?;
        Ok(())
    });
}

pub fn edit(action: &str, arg: &str) {
    editor_command(action, arg, 0, 0);
}

pub fn replace(start: usize, end: usize, text: &str) {
    editor_command("replaceRange", text, start, end);
}

fn editor_command(action: &str, arg: &str, start: usize, end: usize) {
    with_activity(|env, activity| {
        let action = env.new_string(action)?;
        let arg = env.new_string(arg)?;
        env.call_method(
            activity,
            jni_str!("editorCommand"),
            jni_sig!("(Ljava/lang/String;Ljava/lang/String;II)V"),
            &[
                JValue::Object(&action),
                JValue::Object(&arg),
                JValue::Int(start as i32),
                JValue::Int(end as i32),
            ],
        )?;
        Ok(())
    });
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_notum_android_MainActivity_nativeEvent<'local>(
    mut env: EnvUnowned<'local>,
    _: JClass<'local>,
    kind: JString<'local>,
    value: JString<'local>,
    name: JString<'local>,
    source: JString<'local>,
    offset: i32,
    buffer: i32,
) {
    env.with_env(|env| -> Result<()> {
        let event = match kind.try_to_string(env)?.as_str() {
            "shortcut" => Event::Shortcut(value.try_to_string(env)?),
            "changed" => Event::Changed(value.try_to_string(env)?),
            "cursor" => Event::Cursor(text::byte_at(&value.try_to_string(env)?, offset)),
            "filter" => Event::Filter(value.try_to_string(env)?),
            "opened" => Event::Opened {
                uri: value.try_to_string(env)?,
                name: name.try_to_string(env)?,
                source: source.try_to_string(env)?,
            },
            "saved" => Event::Saved {
                uri: value.try_to_string(env)?,
                name: name.try_to_string(env)?,
            },
            "exported" => Event::Exported(name.try_to_string(env)?),
            "error" => Event::Error(value.try_to_string(env)?),
            "cancelled" => Event::Cancelled,
            "back" => Event::Back,
            _ => return Ok(()),
        };
        send(buffer, event);
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_notum_android_SourceEditor_nativeScroll(
    _env: EnvUnowned,
    _: JClass,
    buffer: i32,
    line: f64,
) {
    if line.is_finite() && line >= 0. {
        send(buffer, Event::Scroll(line));
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_notum_android_SourceEditor_nativeHighlight<'local>(
    mut env: EnvUnowned<'local>,
    _: JClass<'local>,
    source: JString<'local>,
) -> JIntArray<'local> {
    env.with_env(|env| -> Result<_> {
        let colors = text::colors(&source.try_to_string(env)?);
        let output = env.new_int_array(colors.len())?;
        output.set_region(env, 0, &colors)?;
        Ok(output)
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_notum_android_SourceEditor_nativePosition<'local>(
    mut env: EnvUnowned<'local>,
    _: JClass<'local>,
    source: JString<'local>,
    offset: i32,
) -> i32 {
    env.with_env(|env| -> Result<i32> {
        Ok(text::units_at(
            &source.try_to_string(env)?,
            offset.max(0) as usize,
        ))
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_notum_android_SourceEditor_nativeExpand<'local>(
    mut env: EnvUnowned<'local>,
    editor: JObject<'local>,
    source: JString<'local>,
    start: i32,
    end: i32,
    action: JString<'local>,
    arg: JString<'local>,
) {
    env.with_env(|env| -> Result<()> {
        if let Some((replacement, offsets)) = text::expand(
            &source.try_to_string(env)?,
            start,
            end,
            &action.try_to_string(env)?,
            &arg.try_to_string(env)?,
        ) {
            let replacement = env.new_string(replacement)?;
            let ranges = env.new_int_array(offsets.len())?;
            ranges.set_region(env, 0, &offsets)?;
            env.call_method(
                &editor,
                jni_str!("applyExpansion"),
                jni_sig!("(Ljava/lang/String;[I)V"),
                &[JValue::Object(&replacement), JValue::Object(&ranges)],
            )?;
        }
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}
