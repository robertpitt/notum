//! JNI entry points on the Android UI thread. Only the GPUI thread owns the view.

use crate::Viewer;
use gpui::{App, AppContext, WindowOptions};
use gpui_android::mobile;
use jni::{
    EnvUnowned,
    errors::{Result, ThrowRuntimeExAndDefault},
    objects::{JIntArray, JObject},
};

fn launch(cx: &mut App) {
    let open = cx.open_window(WindowOptions::default(), |window, cx| {
        gpui_android::bind(window, cx);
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
        if let Err(message) = gpui_android::start(env, &activity, launch) {
            return env.throw(message);
        }
        crate::raster::activity_changed();
        Ok(())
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
    #[derive(Clone, Copy, PartialEq)]
    struct Layout(u64, bool, [f32; 4], bool);
    thread_local! { static LAST: std::cell::Cell<Option<Layout>> = const {std::cell::Cell::new(None)}; }
    let layout = Layout(
        crate::raster::activity_generation(),
        visible,
        [top, bottom, width, font_size],
        dirty,
    );
    if LAST.get() == Some(layout) {
        return;
    }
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
        LAST.set(Some(layout));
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
) {
    env.with_env(|env| -> Result<()> {
        let event = match kind.try_to_string(env)?.as_str() {
            "shortcut" => Event::Shortcut(value.try_to_string(env)?),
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
        send(0, event);
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_notum_android_SourceEditor_nativeEdit<'local>(
    mut env: EnvUnowned<'local>,
    _: JClass<'local>,
    buffer: i32,
    revision: i64,
    start: i32,
    removed: i32,
    inserted: JString<'local>,
) {
    env.with_env(|env| -> Result<()> {
        send(
            buffer,
            Event::Changed(crate::edit::Change {
                revision,
                start,
                removed,
                inserted: inserted.try_to_string(env)?,
            }),
        );
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_notum_android_SourceEditor_nativeCursor(
    _: EnvUnowned,
    _: JClass,
    buffer: i32,
    revision: i64,
    offset: i32,
) {
    send(buffer, Event::Cursor { revision, offset });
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
