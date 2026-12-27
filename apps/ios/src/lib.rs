//! Syntax highlighting and in-memory PDF preview for the iOS document editor.
use notum_svg::{Document, Project};
use std::{ffi::c_void, panic::catch_unwind, path::Path, slice, str};

fn preview(bytes: &[u8]) -> notum_svg::Result<Vec<u8>> {
    // Files grants access to one document. Never resolve siblings or the app's cwd.
    let assets = Path::new("/dev/null/notum");
    let (_, parsed) = Project::parse(str::from_utf8(bytes)?, assets)?;
    let report = Document::for_print(parsed, assets)?;
    notum_pdf::export_placed(&report.pages, &notum_svg::font_dir())
}

/// # Safety
/// Non-null input must be readable and immutable for len bytes during the call.
unsafe fn with_source<T>(
    source: *const u8,
    len: usize,
    process: impl FnOnce(&[u8]) -> T,
) -> Result<T, String> {
    if len > notum_assets::MAX_SOURCE {
        return Err("Manuscript exceeds 16 MiB.".to_owned());
    }
    if source.is_null() && len != 0 {
        return Err("Missing manuscript.".to_owned());
    }
    let bytes = if len == 0 {
        &[]
    } else {
        // SAFETY: the caller lends this non-null buffer for the entire call.
        unsafe { slice::from_raw_parts(source, len) }
    };
    Ok(process(bytes))
}

type Receive = extern "C" fn(*mut c_void, bool, *const u8, usize);

/// # Safety
/// A non-null source must be readable and immutable for len bytes until return.
/// The receiver must accept context, return normally and only borrow the result
/// bytes for the duration of the callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn notum_preview(
    source: *const u8,
    len: usize,
    context: *mut c_void,
    receive: Receive,
) {
    let result = catch_unwind(|| {
        // SAFETY: source is borrowed for this synchronous call.
        unsafe {
            with_source(source, len, |bytes| {
                preview(bytes).map_err(|e| e.to_string())
            })
        }
        .flatten()
    });
    let (ok, bytes): (_, &[u8]) = match &result {
        Ok(Ok(pdf)) => (true, pdf),
        Ok(Err(message)) => (false, message.as_bytes()),
        Err(_) => (false, b"Preview failed."),
    };
    receive(context, ok, bytes.as_ptr(), bytes.len());
}

#[repr(C)]
pub struct Highlight {
    location: u32,
    length: u32,
    rgb: u32,
    bold: bool,
    italic: bool,
}

fn highlights(bytes: &[u8]) -> Vec<Highlight> {
    use notum_syntax::highlight::{runs, syntax_style};

    let Ok(source) = str::from_utf8(bytes) else {
        return Vec::new();
    };
    // UIKit counts UTF-16 code units. Advance between starts so nested
    // emphasis inside headings can overlap. The source limit fits in u32.
    let (mut byte, mut location) = (0, 0);
    runs(source)
        .into_iter()
        .map(|(range, ink)| {
            location += source[byte..range.start].encode_utf16().count() as u32;
            byte = range.start;
            let style = syntax_style(ink);
            Highlight {
                location,
                length: source[range].encode_utf16().count() as u32,
                rgb: style.rgb,
                bold: style.bold,
                italic: style.italic,
            }
        })
        .collect()
}

/// # Safety
/// Source has the same requirements as in [notum_preview]. The callback may
/// only read the borrowed array during this call and must return normally.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn notum_highlight(
    source: *const u8,
    len: usize,
    context: *mut c_void,
    receive: extern "C" fn(*mut c_void, *const Highlight, usize),
) {
    let spans = catch_unwind(|| {
        // SAFETY: source is borrowed for this synchronous call.
        unsafe { with_source(source, len, highlights) }.unwrap_or_default()
    })
    .unwrap_or_default();
    receive(context, spans.as_ptr(), spans.len());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn syntax_offsets_follow_utf16_even_during_incomplete_edits() {
        let prefix = "🧑‍🍳 Café\n";
        let source = format!("{prefix}// 文🦀\n@theme(");
        let spans = highlights(source.as_bytes());
        let comment = spans.iter().find(|s| s.italic).unwrap();
        assert_eq!(comment.location as usize, prefix.encode_utf16().count());
        assert_eq!(comment.length as usize, "// 文🦀".encode_utf16().count());
        assert!(spans.iter().any(|s| s.bold));
        assert!(highlights(&[0xff]).is_empty());
    }

    #[test]
    fn preview_and_invalid_revisions() {
        let pdf = preview("Café".as_bytes()).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        assert!(preview(&[0xff]).is_err());
        assert!(preview(b"@include(\"missing.notum\")").is_err());
    }
}
