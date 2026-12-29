//! Local compilation, transfer and syntax highlighting for the iOS editor.
// SwiftUI uses the same pure layout code as GPUI without linking its renderer.
#[path = "../../../crates/notem-ui/src/layout/mod.rs"]
#[allow(dead_code)]
mod layout;
mod workspace;

use notum_svg::{Document, Project, SourceKind};
use std::{
    ffi::{CStr, c_char, c_void},
    fs,
    io::Read,
    panic::{UnwindSafe, catch_unwind},
    path::{Component, Path},
    slice, str,
};

fn assets(project: Option<&Path>) -> notum_svg::Result<&Path> {
    // Only a folder picker grants access to dependencies. A standalone file
    // must never implicitly resolve against its parent or the process cwd.
    let assets = match project {
        None => Path::new("/dev/null/notum"),
        Some(dir)
            if dir.is_absolute()
                && dir.parent().is_some()
                && !dir.components().any(|c| c == Component::ParentDir)
                && dir.symlink_metadata()?.is_dir() =>
        {
            dir
        }
        Some(_) => return Err("Choose the project folder again.".into()),
    };
    Ok(assets)
}

fn preview(bytes: &[u8], project: Option<&Path>, kind: SourceKind) -> notum_svg::Result<Vec<u8>> {
    let assets = assets(project)?;
    let (_, parsed) = Project::parse_as(str::from_utf8(bytes)?, assets, kind)?;
    let report = Document::for_print(parsed, assets)?;
    notum_pdf::export_placed_in(
        &report.pages,
        &notum_svg::font_dir(),
        notum_pdf::Profile::Standard,
        assets,
    )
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

#[repr(C)]
pub struct PrintSettings {
    title: *const c_char,
    condition: *const c_char,
    rgb: *const u8,
    rgb_length: usize,
    cmyk: *const u8,
    cmyk_length: usize,
    bleed_mm: f64,
    approved: *const c_char,
}

struct Confirmed<'a> {
    request: notum_assets::BuildRequest,
    rgb: Option<&'a [u8]>,
    printer: Option<&'a [u8]>,
}

impl PrintSettings {
    /// # Safety
    /// All strings and buffers must meet the borrowing contract of profile.
    unsafe fn confirmed(&self) -> notum_svg::Result<Confirmed<'_>> {
        if self.approved.is_null() {
            return Err("Review the requested outputs first.".into());
        }
        // SAFETY: Swift lends the approved request until this call returns.
        let request = unsafe { CStr::from_ptr(self.approved) };
        let bytes = |data: *const u8, len: usize| -> notum_svg::Result<Option<&[u8]>> {
            if len == 0 {
                return Ok(None);
            }
            if data.is_null() || len > 16 << 20 {
                return Err("Select a colour profile up to 16 MiB.".into());
            }
            // SAFETY: both pairs come from Swift and are borrowed for this call.
            Ok(Some(unsafe { slice::from_raw_parts(data, len) }))
        };
        Ok(Confirmed {
            request: notum_assets::BuildRequest::decode(request.to_bytes())?,
            rgb: bytes(self.rgb, self.rgb_length)?,
            printer: bytes(self.cmyk, self.cmyk_length)?,
        })
    }

    /// # Safety
    /// The strings and colour profile buffers are borrowed for the duration
    /// of the returned profile. Non-null strings must be NUL-terminated.
    unsafe fn profile(&self, target: &str) -> notum_svg::Result<notum_pdf::Profile<'_>> {
        if self.title.is_null() || self.condition.is_null() {
            return Err("Missing publication settings.".into());
        }
        // SAFETY: settings are borrowed from Swift for this invocation.
        let title = unsafe { CStr::from_ptr(self.title) }.to_str()?;
        if target == "ua1" {
            return Ok(notum_pdf::Profile::Ua1 { title });
        }
        if self.rgb.is_null() || self.rgb_length > 16 << 20 {
            return Err("Select an RGB ICC profile up to 16 MiB.".into());
        }
        // SAFETY: non-null and borrowed with its byte count under the same contract.
        let rgb = unsafe { slice::from_raw_parts(self.rgb, self.rgb_length) };
        if target == "a2u" {
            return Ok(notum_pdf::Profile::A2u { title, rgb });
        }
        if target != "proof" || self.cmyk.is_null() || self.cmyk_length > 16 << 20 {
            return Err("Select a CMYK printer profile up to 16 MiB.".into());
        }
        // SAFETY: both fields were checked for null and are borrowed until return.
        let cmyk = unsafe { slice::from_raw_parts(self.cmyk, self.cmyk_length) };
        let condition = unsafe { CStr::from_ptr(self.condition) }.to_str()?;
        Ok(notum_pdf::Profile::Press {
            title,
            rgb,
            cmyk,
            condition,
            bleed_mm: self.bleed_mm,
        })
    }
}

fn compile(
    source: &[u8],
    folder: Option<&Path>,
    filename: &Path,
    target: &str,
    page: usize,
    profile: Option<notum_pdf::Profile<'_>>,
    approved: Option<Confirmed<'_>>,
) -> notum_svg::Result<Vec<u8>> {
    if filename.parent() != Some(Path::new("")) {
        return Err("Expected a filename.".into());
    }
    let kind = SourceKind::for_path(filename).ok_or("Unsupported manuscript type.")?;
    if target == "project" {
        return notum_svg::pack_project(&assets(folder)?.join(filename), str::from_utf8(source)?);
    }
    if target == "pdf" {
        return preview(source, folder, kind);
    }

    let assets = assets(folder)?;
    if matches!(target, "review" | "requested") {
        folder.ok_or("Open a project folder first.")?;
        if target == "review" {
            return notum_assets::BuildRequest::read(
                assets,
                filename.to_str().ok_or("Invalid filename.")?,
            )?
            .ok_or("No shared output settings for this manuscript.")?
            .encode();
        }
        let review = approved.ok_or("Review the requested outputs first.")?;
        return notum_publish::replay_confirmed(
            &assets.join(filename),
            str::from_utf8(source)?,
            review.rgb,
            review.printer,
            &review.request,
        );
    }
    let (_, parsed) = Project::parse_as(str::from_utf8(source)?, assets, kind)?;
    match target {
        "ua1" | "a2u" | "proof" => {
            let profile = profile.ok_or("Missing PDF settings.")?;
            let report = Document::for_print(parsed, assets)?;
            notum_pdf::export_placed_in(&report.pages, &notum_svg::font_dir(), profile, assets)
        }
        "html" => Ok(notum_html::export(&parsed, assets)?.into_bytes()),
        "svg.zip" | "png.zip" => {
            let doc = Document::from_parsed(parsed, assets)?;
            let kind = if target == "svg.zip" {
                notum_publish::ImageFormat::Svg
            } else {
                notum_publish::ImageFormat::Png
            };
            kind.archive(&doc)
        }
        "svg" | "png" => {
            let doc = Document::from_parsed(parsed, assets)?;
            if page == 0 || page > doc.pages.len() {
                return Err("Choose a page in the current preview.".into());
            }
            if target == "svg" {
                Ok(doc.pages.into_iter().nth(page - 1).unwrap().into_bytes())
            } else {
                doc.preview_serial(page)
            }
        }
        _ => {
            let name = target
                .strip_prefix("latex:")
                .ok_or("Unknown export type.")?;
            let template = notum_latex::Template::ALL
                .into_iter()
                .find(|template| template.name() == name)
                .ok_or("Unknown LaTeX template.")?;
            let options = notum_latex::Options {
                template,
                body_only: false,
            };
            notum_latex::export(&parsed.paper, assets, options)?.zip()
        }
    }
}

/// Expand only in an app-owned staging location. The caller publishes a
/// complete folder after this check or discards the staging area on error.
fn import(path: &Path, staging: &Path) -> notum_svg::Result<Vec<u8>> {
    let metadata = path.symlink_metadata()?;
    if !metadata.is_file() || metadata.len() > notum_assets::MAX_PACKAGE as u64 {
        return Err("Expected a bounded .notum-project file.".into());
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    fs::File::open(path)?
        .take(notum_assets::MAX_PACKAGE as u64 + 1)
        .read_to_end(&mut bytes)?;
    let root = notum_svg::unpack_project(&bytes, staging)?;
    let name = root
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("Invalid root name.")?;
    Ok(name.as_bytes().to_vec())
}

fn respond(
    context: *mut c_void,
    receive: Receive,
    operation: impl FnOnce() -> notum_svg::Result<Vec<u8>> + UnwindSafe,
) {
    let result = catch_unwind(|| operation().map_err(|e| e.to_string()));
    let (ok, bytes): (_, &[u8]) = match &result {
        Ok(Ok(output)) => (true, output),
        Ok(Err(message)) => (false, message.as_bytes()),
        Err(_) => (false, b"Notum operation failed."),
    };
    receive(context, ok, bytes.as_ptr(), bytes.len());
}

/// # Safety
/// Non-null source must be readable and immutable for len bytes until return.
/// Filename, target and any non-null folder must be NUL-terminated and borrowed for
/// the whole call. The folder must be authorised by the user.
/// Non-null settings and their strings and buffers must meet the borrowing
/// contract of PrintSettings::profile for the entire synchronous invocation.
/// The receiver must accept context, return normally and only borrow the result
/// bytes for the duration of the callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn notum_compile(
    source: *const u8,
    len: usize,
    folder: *const c_char,
    filename: *const c_char,
    target: *const c_char,
    page: usize,
    settings: *const PrintSettings,
    context: *mut c_void,
    receive: Receive,
) {
    respond(context, receive, || {
        let project = if folder.is_null() {
            None
        } else {
            // SAFETY: the caller lends a NUL-terminated path for this call.
            let path = unsafe { CStr::from_ptr(folder) };
            Some(Path::new(path.to_str()?))
        };
        // SAFETY: the filename, format, optional print settings and source
        // are borrowed only for this synchronous call.
        unsafe {
            let name = Path::new(CStr::from_ptr(filename).to_str()?);
            let output = CStr::from_ptr(target).to_str()?;
            let (profile, approved) = match (output, settings.as_ref()) {
                ("requested", Some(s)) => (None, Some(s.confirmed()?)),
                (_, Some(s)) => (Some(s.profile(output)?), None),
                (_, None) => (None, None),
            };
            with_source(source, len, |bytes| {
                compile(bytes, project, name, output, page, profile, approved)
            })?
        }
    });
}

#[repr(C)]
pub struct Archive {
    data: *const u8,
    length: usize,
}

impl Archive {
    /// # Safety
    /// Non-null input is borrowed for at least length bytes while reading.
    unsafe fn bytes(&self) -> notum_svg::Result<&[u8]> {
        if self.data.is_null() || !(4..=notum_assets::MAX_PACKAGE).contains(&self.length) {
            return Err("Expected a bounded project transfer.".into());
        }
        // SAFETY: Swift lends this checked non-null buffer and its byte count.
        Ok(unsafe { slice::from_raw_parts(self.data, self.length) })
    }
}

/// # Safety
/// All archives are immutable and borrowed until the synchronous receiver
/// returns. The receiver follows the same rules as [notum_compile].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn notum_compare(
    base: Archive,
    local: Archive,
    incoming: Archive,
    choice: u8,
    context: *mut c_void,
    receive: Receive,
) {
    respond(context, receive, || {
        // SAFETY: the three input buffers remain borrowed for this call.
        let review = unsafe {
            notum_publish::Review::new(base.bytes()?, local.bytes()?, incoming.bytes()?)?
        };
        match choice {
            0 => {
                let mut summary = vec![u8::from(review.has_conflicts())];
                summary.extend_from_slice(review.summary().as_bytes());
                Ok(summary)
            }
            1 => review.resolve(None),
            2 => review.resolve(Some(false)),
            3 => review.resolve(Some(true)),
            _ => Err("Unknown resolution.".into()),
        }
    });
}

/// # Safety
/// Path and staging must be NUL-terminated and borrowed until return. Staging
/// must be a fresh child in an app-private directory. The receiver follows
/// the same rules as [notum_compile].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn notum_import_project(
    path: *const c_char,
    staging: *const c_char,
    context: *mut c_void,
    receive: Receive,
) {
    respond(context, receive, || {
        // SAFETY: both paths are borrowed for this synchronous call.
        let (file, dir) = unsafe { (CStr::from_ptr(path), CStr::from_ptr(staging)) };
        import(Path::new(file.to_str()?), Path::new(dir.to_str()?))
    });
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
/// Source has the same requirements as in [notum_compile]. The callback may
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
    fn all_pages_match_individual_exports() -> notum_svg::Result<()> {
        let render = |target: &str, page| {
            compile(
                b"First sheet.\n@pagebreak(A3)\nSecond sheet.",
                None,
                Path::new("paper.notum"),
                target,
                page,
                None,
                None,
            )
        };
        for extension in ["svg", "png"] {
            let mut expected = notum_assets::StoredZip::new(notum_publish::MAX_ARCHIVE);
            for page in 1..=2 {
                expected.add(
                    &format!("page-{page}.{extension}"),
                    &render(extension, page)?,
                )?;
            }
            let archive = render(&format!("{extension}.zip"), 1)?;
            assert_eq!(archive, expected.finish()?);
        }
        Ok(())
    }

    #[test]
    fn preview_and_invalid_revisions() {
        let pdf = preview("Café".as_bytes(), None, SourceKind::Notum).unwrap();
        assert!(pdf.starts_with(b"%PDF-"));
        assert!(preview(&[0xff], None, SourceKind::Notum).is_err());
        let literal = b"@include(\"missing.notum\")";
        assert!(preview(literal, None, SourceKind::Notum).is_err());
        assert!(preview(literal, None, SourceKind::Markdown).is_ok());
    }

    #[test]
    fn project_edits_refresh_assets_without_expanding_the_file_grant() {
        use std::fs;
        let root = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .join(format!("ios-project-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let folder = root.join("Book");
        fs::create_dir_all(folder.join("parts")).unwrap();
        let chapter = folder.join("parts/chapter.notum");
        let source = b"@include(\"parts/chapter.notum\")";
        let render = || preview(source, Some(&folder), SourceKind::Notum);
        fs::write(&chapter, b"# Before").unwrap();
        let before = render().unwrap();
        assert!(preview(source, None, SourceKind::Notum).is_err());
        fs::write(&chapter, b"# After").unwrap();
        assert_ne!(before, render().unwrap());
        fs::write(&chapter, b"@include(\"../outside.notum\")").unwrap();
        fs::write(root.join("outside.notum"), b"Private").unwrap();
        assert!(render().is_err());
        fs::write(&chapter, b"# Before").unwrap();
        assert_eq!(before, render().unwrap());
        #[cfg(unix)]
        {
            fs::remove_file(&chapter).unwrap();
            std::os::unix::fs::symlink(root.join("outside.notum"), &chapter).unwrap();
            assert!(render().is_err());
        }
        fs::remove_dir_all(root).unwrap();
    }
}
