//! JNI entry points on the Android UI thread. Only the GPUI thread owns the view.

mod merge;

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

pub fn layout(source: Option<notem_ui::LayoutRect>, height: f32, font_size: f32, dirty: bool) {
    let visible = source.is_some();
    let rect = source.unwrap_or_default();
    let bottom = (height - rect.y - rect.height).max(0.);
    #[derive(Clone, Copy, PartialEq)]
    struct Layout(u64, bool, [f32; 5], bool);
    thread_local! { static LAST: std::cell::Cell<Option<Layout>> = const {std::cell::Cell::new(None)}; }
    let layout = Layout(
        crate::raster::activity_generation(),
        visible,
        [rect.x, rect.y, bottom, rect.width, font_size],
        dirty,
    );
    if LAST.get() == Some(layout) {
        return;
    }
    with_activity(|env, activity| {
        env.call_method(
            activity,
            jni_str!("editorLayout"),
            jni_sig!("(ZFFFFFZ)V"),
            &[
                JValue::Bool(visible),
                JValue::Float(rect.x),
                JValue::Float(rect.y),
                JValue::Float(bottom),
                JValue::Float(rect.width),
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

pub fn set_source(source: &str, id: i64, cursor: usize) {
    with_activity(|env, activity| {
        let text = env.new_string(source)?;
        env.call_method(
            activity,
            jni_str!("setSource"),
            jni_sig!("(Ljava/lang/String;IJI)V"),
            &[
                JValue::Object(&text),
                JValue::Int(crate::host::next_buffer()),
                JValue::Long(id),
                JValue::Int(cursor as i32),
            ],
        )?;
        Ok(())
    });
}

pub fn forget(id: i64) {
    with_activity(|env, activity| {
        env.call_method(
            activity,
            jni_str!("forgetTab"),
            jni_sig!("(J)V"),
            &[JValue::Long(id)],
        )?;
        Ok(())
    });
}

pub fn retain(ids: &[i64]) {
    with_activity(|env, activity| {
        let tabs = env.new_long_array(ids.len())?;
        tabs.set_region(env, 0, ids)?;
        env.call_method(
            activity,
            jni_str!("retainTabs"),
            jni_sig!("([J)V"),
            &[JValue::Object(&tabs)],
        )?;
        Ok(())
    });
}

pub fn edit_member(bytes: &[u8]) {
    with_activity(|env, activity| {
        let archive = env.byte_array_from_slice(bytes)?;
        env.call_method(
            activity,
            jni_str!("editMember"),
            jni_sig!("([B)V"),
            &[JValue::Object(&archive)],
        )?;
        Ok(())
    });
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_notum_android_MemberDialog_fork<'local>(
    mut env: EnvUnowned<'local>,
    _: JClass<'local>,
    archive: jni::objects::JByteArray<'local>,
    member: JString<'local>,
    text: JString<'local>,
    storage: JString<'local>,
    key: JString<'local>,
) {
    env.with_env(|env| -> Result<()> {
        let input = env.convert_byte_array(&archive)?;
        let member = member.try_to_string(env)?;
        let text = text.try_to_string(env)?;
        let storage = storage.try_to_string(env)?;
        let key = key.try_to_string(env)?;
        match std::panic::catch_unwind(|| {
            crate::transfer::fork(std::path::Path::new(&storage), &key, &input, &member, text)
        }) {
            Ok(Ok(event)) => {
                send(0, event);
                Ok(())
            }
            Ok(Err(error)) => env.throw(error.to_string()),
            Err(_) => env.throw("Could not build the edited project."),
        }
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

pub fn publication(ext: &str, request: &str) {
    with_activity(|env, activity| {
        let kind = env.new_string(ext)?;
        let request = env.new_string(request)?;
        env.call_method(
            activity,
            jni_str!("publication"),
            jni_sig!("(Ljava/lang/String;Ljava/lang/String;)V"),
            &[JValue::Object(&kind), JValue::Object(&request)],
        )?;
        Ok(())
    });
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_notum_android_Publication_nativeSettings<'local>(
    mut env: EnvUnowned<'local>,
    _: JClass<'local>,
    title: JString<'local>,
    condition: JString<'local>,
    bleed_mm: f64,
    rgb: jni::objects::JByteArray<'local>,
    cmyk: jni::objects::JByteArray<'local>,
    approved: JString<'local>,
) {
    env.with_env(|env| -> Result<()> {
        send(
            0,
            Event::Publication(crate::document::Publication {
                title: title.try_to_string(env)?,
                condition: condition.try_to_string(env)?,
                bleed_mm,
                rgb: env.convert_byte_array(&rgb)?,
                cmyk: env.convert_byte_array(&cmyk)?,
                approved: approved.try_to_string(env)?,
            }),
        );
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

pub fn open_project() {
    with_activity(|env, activity| {
        env.call_method(activity, jni_str!("openProject"), jni_sig!("()V"), &[])?;
        Ok(())
    });
}

pub fn recovery_path() -> Option<std::path::PathBuf> {
    let mut path = None;
    with_activity(|env, activity| {
        let value = env
            .call_method(
                activity,
                jni_str!("recoveryPath"),
                jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        let root = JString::cast_local(env, value)?.try_to_string(env)?;
        if !root.is_empty() {
            path = Some(root.into());
        }
        Ok(())
    });
    path
}

pub fn project_path(uri: &str) -> Option<std::path::PathBuf> {
    if crate::transfer::is_transfer(uri) {
        return crate::transfer::path(&recovery_path()?, uri);
    }
    let mut path = None;
    with_activity(|env, activity| {
        let uri = env.new_string(uri)?;
        let value = env
            .call_method(
                activity,
                jni_str!("projectPath"),
                jni_sig!("(Ljava/lang/String;)Ljava/lang/String;"),
                &[JValue::Object(&uri)],
            )?
            .l()?;
        let root = JString::cast_local(env, value)?.try_to_string(env)?;
        if std::path::Path::new(&root).is_absolute() {
            path = Some(root.into());
        }
        Ok(())
    });
    path
}

pub fn check_external(id: i64, uri: &str, saved: &str) {
    with_activity(|env, activity| {
        let uri = env.new_string(uri)?;
        let expected = env.byte_array_from_slice(saved.as_bytes())?;
        env.call_method(
            activity,
            jni_str!("checkExternal"),
            jni_sig!("(JLjava/lang/String;[B)V"),
            &[
                JValue::Long(id),
                JValue::Object(&uri),
                JValue::Object(&expected),
            ],
        )?;
        Ok(())
    });
}

pub fn accessibility(json: &str) {
    with_activity(|env, activity| {
        let nodes = env.new_string(json)?;
        env.call_method(
            activity,
            jni_str!("accessibleControls"),
            jni_sig!("(Ljava/lang/String;)V"),
            &[JValue::Object(&nodes)],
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

pub fn export(name: &str, mime: &str, bytes: &[u8], share: bool) {
    write_document(if share { "share:" } else { "" }, name, mime, bytes, &[]);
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

/// # Safety
/// Documents keeps its ParcelFileDescriptor open for this synchronous call.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_dev_notum_android_MainActivity_nativeImportProject<'local>(
    mut env: EnvUnowned<'local>,
    _: JClass<'local>,
    descriptor: i32,
    storage: JString<'local>,
    key: JString<'local>,
) {
    use std::{os::fd::BorrowedFd, path::Path};
    env.with_env(|env| -> Result<()> {
        let storage = storage.try_to_string(env)?;
        let key = key.try_to_string(env)?;
        // SAF may provide a pipe. Read only the bounded stream, never a
        // provider path. Java retains ownership of the original descriptor.
        let import = || -> notum_svg::Result<Event> {
            // SAFETY: the caller owns the open descriptor until we return.
            let file = unsafe { BorrowedFd::borrow_raw(descriptor) }.try_clone_to_owned()?;
            crate::transfer::import(Path::new(&storage), &key, std::fs::File::from(file))
        };
        send(
            0,
            import().unwrap_or_else(|e| Event::Error(format!("Cannot import project. {e}"))),
        );
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>()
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
            "shared" => Event::Shared(name.try_to_string(env)?),
            "checkpoint" => Event::Checkpoint,
            "resume" => Event::Resume,
            "accessibility" => {
                let mode = value.try_to_string(env)?;
                Event::Accessibility(mode != "false", mode == "read")
            }
            "action" => Event::AccessibleAction(value.try_to_string(env)?),
            "textScale" => Event::TextScale(value.try_to_string(env)?.parse().unwrap_or(1.)),
            "hinge" => Event::Hinge(serde_json::from_str(&value.try_to_string(env)?).ok()),
            kind @ ("external" | "unavailable" | "unchanged") => {
                let Ok(id) = name.try_to_string(env)?.parse() else {
                    return Ok(());
                };
                if kind == "unchanged" {
                    Event::Unchanged {
                        id,
                        uri: value.try_to_string(env)?,
                    }
                } else {
                    Event::External {
                        id,
                        uri: value.try_to_string(env)?,
                        source: if kind == "external" {
                            Some(source.try_to_string(env)?)
                        } else {
                            None
                        },
                    }
                }
            }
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
