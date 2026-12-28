//! One reviewed set of project snapshots per foreground file operation.
//! JNI never returns Rust pointers. Replacing or cancelling a review expires
//! the token, and a decision cannot be applied to different input bytes.
use jni::{
    EnvUnowned,
    errors::{Result, ThrowRuntimeExAndDefault},
    objects::JClass,
    sys::{jbyteArray, jstring},
};
use notum_publish::Review;
use std::{fs::File, io::Read, os::fd::BorrowedFd, panic::catch_unwind, sync::Mutex};

static REVIEW: Mutex<Option<(i64, Review)>> = Mutex::new(None);

/// # Safety
/// Each descriptor is held open by its Java caller throughout the call.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_dev_notum_android_MergeDialog_compare<'local>(
    mut env: EnvUnowned<'local>,
    _: JClass<'local>,
    id: i64,
    base: i32,
    local: i32,
    incoming: i32,
) -> jstring {
    env.with_env(|env| -> Result<jstring> {
        let compare = || -> notum_svg::Result<String> {
            let read = |descriptor: i32| -> notum_svg::Result<Vec<u8>> {
                if descriptor < 0 {
                    return Err("Missing transfer.".into());
                }
                // SAFETY: the Java caller holds each descriptor through return.
                let handle = unsafe { BorrowedFd::borrow_raw(descriptor) }.try_clone_to_owned()?;
                let mut data = Vec::new();
                File::from(handle)
                    .take(notum_assets::MAX_PACKAGE as u64 + 1)
                    .read_to_end(&mut data)?;
                if data.len() > notum_assets::MAX_PACKAGE {
                    return Err("Project exceeds the transfer limit.".into());
                }
                Ok(data)
            };
            let review = Review::new(&read(base)?, &read(local)?, &read(incoming)?)?;
            let summary = format!("{}{}", u8::from(review.has_conflicts()), review.summary());
            *REVIEW.lock().map_err(|_| "Comparison unavailable.")? = Some((id, review));
            Ok(summary)
        };
        match catch_unwind(compare).unwrap_or_else(|_| Err("Comparison failed.".into())) {
            Ok(summary) => Ok(env.new_string(summary)?.into_raw()),
            Err(error) => {
                env.throw(error.to_string())?;
                Ok(std::ptr::null_mut())
            }
        }
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_notum_android_MergeDialog_resolve<'local>(
    mut env: EnvUnowned<'local>,
    _: JClass<'local>,
    id: i64,
    choice: i32,
) -> jbyteArray {
    env.with_env(|env| -> Result<jbyteArray> {
        let mut pending = REVIEW.lock().unwrap_or_else(|e| e.into_inner());
        if !pending.as_ref().is_some_and(|(key, _)| *key == id) {
            if choice != 0 {
                env.throw("The project review expired. Compare again.")?;
            }
            return Ok(std::ptr::null_mut());
        }
        let Some((_, review)) = pending.take() else {
            return Ok(std::ptr::null_mut());
        };
        drop(pending);
        let prefer = match choice {
            0 => return Ok(std::ptr::null_mut()),
            1 => None,
            2 => Some(false),
            3 => Some(true),
            _ => {
                env.throw("Unknown project decision.")?;
                return Ok(std::ptr::null_mut());
            }
        };
        match catch_unwind(|| review.resolve(prefer))
            .unwrap_or_else(|_| Err("Cannot combine projects.".into()))
        {
            Ok(data) => Ok(env.byte_array_from_slice(&data)?.into_raw()),
            Err(error) => {
                env.throw(error.to_string())?;
                Ok(std::ptr::null_mut())
            }
        }
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}
