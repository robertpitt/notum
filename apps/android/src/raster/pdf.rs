//! One Android PdfRenderer per revision. All Java calls here run on the
//! page worker, including closing the descriptor on the next source edit.
use super::{Crop, Document, Image};
use gpui_android::mobile;
use jni::{
    Env,
    errors::Error,
    jni_sig, jni_str,
    objects::{JByteArray, JObject, JValue},
    refs::Global,
};

pub(super) struct Pdf(Global<JObject<'static>>);

fn attached<T>(f: impl FnOnce(&mut Env) -> jni::errors::Result<T>) -> Result<T, String> {
    mobile::with_env(|env| {
        f(env).map_err(|error| {
            env.exception_clear();
            format!("PDF preview unavailable ({error})")
        })
    })
}

impl Pdf {
    pub fn open(document: &Document) -> Result<Self, String> {
        let bytes = document.export("pdf", 0)?;
        attached(|env| {
            let activity = mobile::activity(env).map_err(|_| Error::NullPtr("Activity"))?;
            let data = env.byte_array_from_slice(&bytes)?;
            let pdf = env
                .call_method(
                    &activity,
                    jni_str!("openPdf"),
                    jni_sig!("([B)Ldev/notum/android/PdfPreview;"),
                    &[JValue::Object(&data)],
                )?
                .l()?;
            Ok(Self(env.new_global_ref(&pdf)?))
        })
    }

    pub(super) fn render(
        &self,
        index: usize,
        width: u32,
        height: u32,
        crop: Option<Crop>,
    ) -> Image {
        let crop = crop.unwrap_or(Crop {
            page_width: width,
            page_height: height,
            width,
            height,
            x: 0,
            y: 0,
        });
        let pixels = attached(|env| {
            let data = env
                .call_method(
                    &*self.0,
                    jni_str!("page"),
                    jni_sig!("(IIIIIII)[B"),
                    &[
                        JValue::Int(index as i32),
                        JValue::Int(crop.width as i32),
                        JValue::Int(crop.height as i32),
                        JValue::Int(crop.page_width as i32),
                        JValue::Int(crop.page_height as i32),
                        JValue::Int(crop.x as i32),
                        JValue::Int(crop.y as i32),
                    ],
                )?
                .l()?;
            let data = env.cast_local::<JByteArray>(data)?;
            env.convert_byte_array(data)
        })?;
        notem_ui::rgba_image(crop.width, crop.height, pixels).map_err(|error| error.to_string())
    }
}

impl Drop for Pdf {
    fn drop(&mut self) {
        let _ = attached(|env| {
            env.call_method(&*self.0, jni_str!("close"), jni_sig!("()V"), &[])?;
            Ok(())
        });
    }
}
