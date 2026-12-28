//! Project handoff with a freshly evaluated set of manuscript dependencies.
use crate::{Output, Prepared, Project, Result, SourceKind, font_dir};
use notum_assets::{Mount, Package};
use std::path::{Path, PathBuf};

fn dependencies(base: &Path, root: &Path, text: &str) -> Result<Vec<PathBuf>> {
    let kind = SourceKind::for_path(root).ok_or("missing source kind")?;
    if text.contains('\0') {
        return Err("binary project source".into());
    }
    let (result, files) = notum_assets::track(|| -> Result<()> {
        let (_, parsed) = Project::parse_as(text, base, kind)?;
        notum_assets::BuildRequest::read(
            base,
            root.file_name()
                .and_then(|s| s.to_str())
                .ok_or("expected UTF-8 root")?,
        )?;
        let faces = font_dir();
        for family in [&parsed.paper.font, &parsed.paper.math_font] {
            if (!matches!(family.as_str(), "" | "latin-modern" | "pagella")
                && !notum_assets::is_project_family(family))
                || (family.is_empty() && !faces.as_os_str().is_empty())
                || !notum_fonts::fallback_paths().is_empty()
            {
                return Err("project transfer requires bundled faces. Select an approved project family, latin-modern or pagella for both font and math_font and unset NOTUM_FALLBACK_FONTS".into());
            }
        }
        Prepared::new(parsed.paper, base)?.typeset(&faces, Output::Print)?;
        Ok(())
    });
    result?;
    Ok(files)
}

/// Discover the dependency closure of the supplied revision from a clean
/// layout. A changing project must be saved and retried before handoff.
pub fn pack_project(root: &Path, text: &str) -> Result<Vec<u8>> {
    let base = root.parent().ok_or("missing project directory")?;
    let snapshot = || -> Result<Vec<u8>> {
        let files = dependencies(base, root, text)?;
        notum_assets::pack(root, text.as_bytes(), &files)
    };
    let bytes = snapshot()?;
    if bytes != snapshot()? {
        return Err("project changed during export, save and try again".into());
    }
    Ok(bytes)
}

/// Check the exact set of inputs in an isolated directory. Never read
/// missing companions from the receiver's filesystem.
pub fn decode_project(bytes: &[u8]) -> Result<Package> {
    let Package { root, mut files } = Package::decode(bytes)?;
    let source = files.remove(&root).ok_or("missing project root")?;
    let mount = Mount::new(files);
    let required = dependencies(
        mount.base(),
        Path::new(&root),
        std::str::from_utf8(&source)?,
    )?;
    if mount
        .files()
        .keys()
        .any(|name| !required.contains(&mount.base().join(name)))
    {
        return Err("unexpected project file outside the dependency set".into());
    }
    let mut files = mount.into_files();
    files.insert(root.clone(), source);
    Ok(Package { root, files })
}

/// Validate before creating files. The directory must not already exist.
pub fn unpack_project(bytes: &[u8], new_directory: &Path) -> Result<PathBuf> {
    decode_project(bytes)?;
    notum_assets::unpack(bytes, new_directory)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::BTreeMap, fs};

    #[test]
    fn validate_before_writing_and_never_replace_a_project() -> Result<()> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target")
            .join(format!("project-transfer-{}", std::process::id()));
        let fresh = dir.join("received");
        fs::create_dir(&dir)?;
        fs::write(dir.join("neighbor.notum"), "Private neighboring text")?;
        let mut package = Package {
            root: "main.notum".into(),
            files: BTreeMap::from([
                (
                    "main.notum".into(),
                    br#"@include("parts/one.notum")"#.to_vec(),
                ),
                ("parts/one.notum".into(), b"Hello".to_vec()),
            ]),
        };
        let valid = package.encode()?;
        package
            .files
            .insert("extra.notum".into(), b"Unrelated".to_vec());
        assert!(unpack_project(&package.encode()?, &fresh).is_err());
        assert!(!fresh.exists());
        package.files.remove("extra.notum");
        for invalid in [
            r#"@include("../neighbor.notum")"#,
            r#"@include("missing.notum")"#,
            r#"@include("parts/one.notum")"#,
        ] {
            package
                .files
                .insert("parts/one.notum".into(), invalid.as_bytes().to_vec());
            assert!(unpack_project(&package.encode()?, &fresh).is_err());
            assert!(!fresh.exists());
        }
        let root = unpack_project(&valid, &fresh)?;
        assert_eq!(pack_project(&root, &notum_assets::source(&root)?)?, valid);
        fs::write(&root, "new edits")?;
        assert!(unpack_project(&valid, &fresh).is_err());
        assert_eq!(fs::read_to_string(root)?, "new edits");
        assert_eq!(
            fs::read_to_string(dir.join("neighbor.notum"))?,
            "Private neighboring text"
        );
        fs::remove_dir_all(dir)?;
        Ok(())
    }
}
