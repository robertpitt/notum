//! Offline replay of explicitly selected project output settings.
#![forbid(unsafe_code)]
mod images;
mod review;
pub use images::ImageFormat;
use notum_svg::Result;
pub use review::{Change, Review};
use std::path::Path;
pub const MAX_ARCHIVE: usize = 64 << 20;

use notum_assets::{BuildRequest, Mount, Package, StoredZip};
use notum_latex::{Settings, Template};
use notum_pdf::Profile;
use notum_svg::{Output, Prepared, Project, Raster, SourceKind, font_dir};
use sha2::{Digest, Sha256};

/// Build a portable delivery ZIP without running any TeX or writing to disk.
/// The caller chooses the destination only after a successful revision.
pub fn replay(
    root: &Path,
    text: &str,
    rgb: Option<&[u8]>,
    printer: Option<&[u8]>,
) -> Result<Vec<u8>> {
    let name = root
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("invalid project root")?;
    let request = BuildRequest::read(root.parent().ok_or("missing project folder")?, name)?
        .ok_or("no shared settings for this manuscript")?;
    replay_confirmed(root, text, rgb, printer, &request)
}

/// Reject changes made to a request while the author reviews it or chooses
/// colour profiles. Render only from a complete immutable source snapshot.
pub fn replay_confirmed(
    root: &Path,
    text: &str,
    rgb: Option<&[u8]>,
    printer: Option<&[u8]>,
    approved: &BuildRequest,
) -> Result<Vec<u8>> {
    let mut archive = StoredZip::new(MAX_ARCHIVE);
    deliver(root, text, rgb, printer, approved, |name, bytes| {
        archive.add(name, bytes)
    })?;
    archive.finish()
}

/// Emit members into a private staging area. Discard all members on error.
pub fn deliver(
    root: &Path,
    text: &str,
    rgb: Option<&[u8]>,
    printer: Option<&[u8]>,
    approved: &BuildRequest,
    mut add: impl FnMut(&str, &[u8]) -> Result<()>,
) -> Result<()> {
    let Package {
        root: name,
        mut files,
    } = Package::decode(&notum_svg::pack_project(root, text)?)?;
    files.remove(&name);
    let snapshot = Mount::new(files);
    let base = snapshot.base();
    let req = BuildRequest::read(base, &name)?.ok_or("no shared settings for this manuscript")?;
    if &req != approved {
        return Err("project settings changed. Review them before exporting".into());
    }
    for (label, input, pin) in [
        ("RGB", rgb, &req.rgb_sha256),
        ("printer", printer, &req.printer_sha256),
    ] {
        if input.is_some_and(|p| p.len() > 16 << 20)
            || input.map(|b| format!("{:x}", Sha256::digest(b))) != *pin
        {
            return Err(
                format!("select the {label} ICC profile matching the project settings").into(),
            );
        }
    }
    let root = Path::new(&name);
    let stem = root
        .file_stem()
        .and_then(|n| n.to_str())
        .ok_or("invalid root name")?;
    let (_, parsed) = Project::parse_as(
        text,
        base,
        SourceKind::for_path(root).ok_or("invalid source kind")?,
    )?;
    let prepared = Prepared::new(parsed.paper, base)?;
    let has = |fmt: &str| req.formats.iter().any(|f| f == fmt);
    if has("html") {
        add(
            &format!("{stem}.html"),
            notum_html::export_prepared(&prepared)?.as_bytes(),
        )?;
    }
    if has("latex") || has("latex-zip") {
        let mut settings = Settings {
            split: req.split,
            anonymous: req.anonymous,
            ..Default::default()
        };
        if let Some(t) = &req.template {
            settings.options.template = Template::ALL
                .into_iter()
                .find(|a| a.name() == t)
                .ok_or("unsupported template")?;
        }
        let project = notum_latex::export_prepared_with(&prepared, &settings)?;
        let file = if req.anonymous { "submission" } else { stem };
        if has("latex") {
            let tex = if req.split { "main" } else { file };
            add(&format!("{tex}.tex"), project.source.as_bytes())?;
            for (n, b) in &project.files {
                add(n, b)?;
            }
        }
        if has("latex-zip") {
            add(&format!("{file}.zip"), &project.zip()?)?;
        }
    }
    let fixed = has("pdf") || has("png") || has("pdf-ua1") || has("pdf-a2u") || has("press-proof");
    let target = match (fixed, has("svg")) {
        (true, true) => Output::SvgAndPrint,
        (true, false) => Output::Print,
        (false, true) => Output::Svg,
        (false, false) => return Ok(()),
    };
    let faces = font_dir();
    let (pages, report) = prepared.typeset(&faces, target)?;
    let title = req.title.as_deref().unwrap_or_default();
    let mut pdf = |suffix: &str, profile| {
        add(
            &format!("{stem}{suffix}.pdf"),
            &notum_pdf::export_placed_in(&report.pages, &faces, profile, base)?,
        )
    };
    if has("pdf") {
        pdf("", Profile::Standard)?;
    }
    if has("pdf-ua1") {
        pdf(".ua1", Profile::Ua1 { title })?;
    }
    if has("pdf-a2u") {
        pdf(
            ".a2u",
            Profile::A2u {
                title,
                rgb: rgb.ok_or("missing RGB profile")?,
            },
        )?;
    }
    if has("press-proof") {
        pdf(
            ".proof",
            Profile::Press {
                title,
                rgb: rgb.ok_or("missing RGB profile")?,
                cmyk: printer.ok_or("missing printer profile")?,
                condition: req.condition.as_deref().ok_or("missing print condition")?,
                bleed_mm: req.bleed_mm.ok_or("missing bleed")?,
            },
        )?;
    }
    for (i, svg) in pages.iter().enumerate() {
        add(&format!("notum-{}.svg", i + 1), svg.as_bytes())?;
    }
    if has("png") {
        let raster = Raster::new(&report)?;
        for n in 1..=raster.page_count() {
            add(&format!("{stem}-{n}.png"), &raster.preview_serial(n)?)?;
        }
    }
    Ok(())
}
