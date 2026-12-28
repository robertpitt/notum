//! Portable, uncompressed project. A bounded JSON directory precedes the bytes.
//! Hashes detect damage, not authorship. Treat all inputs as untrusted.
use super::{MAX_BIB, MAX_IMAGE, MAX_SOURCE, MAX_VECTOR, Result, SourceKind};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use unicode_normalization::UnicodeNormalization;

const HEADER: usize = 256 << 10;
pub const MAX_PACKAGE_BYTES: usize = 32 << 20;
pub const MAX_PACKAGE_FILES: usize = 128;

/// Upper bound for reading a .notum-project from a file picker.
pub const MAX_PACKAGE: usize = 4 + HEADER + MAX_PACKAGE_BYTES;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub root: String,
    pub files: BTreeMap<String, Vec<u8>>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: u8,
    // Early version-one archives predate the font set identity.
    #[serde(default)]
    fonts: Option<String>,
    root: String,
    files: Vec<Entry>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    path: String,
    size: usize,
    sha256: String,
}

pub(super) fn component(s: &str) -> bool {
    let base = s
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    !s.is_empty()
        && s.len() <= 255
        && !s.starts_with('.')
        && !s.ends_with(['.', ' '])
        && !s.contains(['\\', ':', '*', '?', '"', '<', '>', '|'])
        && !s.chars().any(char::is_control)
        && !matches!(
            base.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        && !["COM", "LPT"].iter().any(|p| {
            base.strip_prefix(p).is_some_and(|suffix| {
                matches!(
                    suffix,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        })
}

fn limit(path: &str, root: &str) -> Result<usize> {
    if path.len() > 1024 || path.split('/').count() > 16 || !path.split('/').all(component) {
        return Err(format!("invalid project path {path:?}").into());
    }
    if path == root {
        if path.contains('/') || SourceKind::for_path(Path::new(path)).is_none() {
            return Err("expected a top-level Notum or Markdown root".into());
        }
        return Ok(MAX_SOURCE);
    }
    if path.strip_suffix(".settings.json") == Some(root) {
        return Ok(super::settings::MAX_SETTINGS);
    }
    if let Some(max) = super::fonts::limit(path) {
        return Ok(max);
    }
    match Path::new(path).extension().and_then(|s| s.to_str()) {
        Some("notum") => Ok(MAX_SOURCE),
        Some("bib") => Ok(MAX_BIB),
        Some("csv" | "svg") => Ok(MAX_VECTOR),
        Some("png") => Ok(MAX_IMAGE),
        _ => Err(format!("unsupported project dependency {path:?}").into()),
    }
}

impl Package {
    /// Check paths on case-sensitive hosts as strictly as on other receivers.
    pub fn validate(&self) -> Result<()> {
        if !self.files.contains_key(&self.root) || self.files.len() > MAX_PACKAGE_FILES {
            return Err("project root missing or too many files".into());
        }
        let mut remaining = MAX_PACKAGE_BYTES;
        let mut names = BTreeMap::new();
        for (path, bytes) in &self.files {
            if bytes.len() > limit(path, &self.root)?.min(remaining) {
                return Err(format!("project size limit exceeded at {path}").into());
            }
            remaining -= bytes.len();
            // Compare every prefix so two directory spellings cannot silently merge.
            for end in path.match_indices('/').map(|(i, _)| i).chain([path.len()]) {
                let name = &path[..end];
                let key: String = name.to_lowercase().nfc().collect();
                let entry = (name, end == path.len());
                if names.insert(key, entry).is_some_and(|old| old != entry) {
                    return Err(format!("conflicting project path {path}").into());
                }
            }
            if path.ends_with(".settings.json") {
                super::BuildRequest::decode(bytes)?;
            } else if super::fonts::limit(path).is_some() {
                super::fonts::validate(path, bytes)?;
            } else if path.ends_with(".svg") {
                super::drawing(std::str::from_utf8(bytes)?)?;
            } else if path.ends_with(".png") {
                super::png(bytes.clone(), &mut 0)?;
            } else {
                if std::str::from_utf8(bytes)?.contains('\0') {
                    return Err(format!("unexpected NUL in {path}").into());
                }
            }
        }
        Ok(())
    }

    pub fn encode(&self) -> Result<Vec<u8>> {
        self.validate()?;
        let files = self
            .files
            .iter()
            .map(|(path, bytes)| Entry {
                path: path.clone(),
                size: bytes.len(),
                sha256: format!("{:x}", Sha256::digest(bytes)),
            })
            .collect();
        let json = serde_json::to_vec(&Manifest {
            version: 1,
            fonts: Some(notum_fonts::bundle_fingerprint()?.to_owned()),
            root: self.root.clone(),
            files,
        })?;
        if json.len() > HEADER {
            return Err("oversized project manifest".into());
        }
        let mut out = (json.len() as u32).to_le_bytes().to_vec();
        out.extend(json);
        for data in self.files.values() {
            out.extend_from_slice(data);
        }
        Ok(out)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self> {
        if !(4..=MAX_PACKAGE).contains(&bytes.len()) {
            return Err("invalid project length".into());
        }
        let len = u32::from_le_bytes(bytes[..4].try_into()?) as usize;
        if len > HEADER || len > bytes.len() - 4 || bytes.len() - 4 - len > MAX_PACKAGE_BYTES {
            return Err("invalid project manifest length".into());
        }
        let (json, mut data) = bytes[4..].split_at(len);
        let manifest: Manifest = serde_json::from_slice(json)?;
        if manifest.version != 1 || manifest.files.len() > MAX_PACKAGE_FILES {
            return Err("unsupported project version or file count".into());
        }
        if let Some(expected) = manifest.fonts
            && expected != notum_fonts::bundle_fingerprint()?
        {
            return Err(
                "project font set differs from this installation, use a matching build".into(),
            );
        }
        let mut files = BTreeMap::new();
        for entry in manifest.files {
            let (file, rest) = data
                .split_at_checked(entry.size)
                .ok_or("truncated project file")?;
            if format!("{:x}", Sha256::digest(file)) != entry.sha256 {
                return Err(format!("checksum mismatch for {:?}", entry.path).into());
            }
            if files.insert(entry.path, file.to_vec()).is_some() {
                return Err("duplicate project entry".into());
            }
            data = rest;
        }
        if !data.is_empty() {
            return Err("unexpected trailing project data".into());
        }
        let result = Self {
            root: manifest.root,
            files,
        };
        result.validate()?;
        Ok(result)
    }
}

/// Package an in-memory root and only the files discovered during compilation.
pub fn pack(root: &Path, source: &[u8], files: &[PathBuf]) -> Result<Vec<u8>> {
    let base = root.parent().ok_or("invalid root")?;
    let name = root
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("expected UTF-8 root name")?;
    if source.len() > MAX_SOURCE {
        return Err("oversized project root".into());
    }
    let mut remaining = MAX_PACKAGE_BYTES - source.len();
    let mut package = Package {
        root: name.into(),
        files: BTreeMap::from([(name.into(), source.to_vec())]),
    };
    for path in files {
        let relative = path
            .strip_prefix(base)?
            .to_str()
            .ok_or("expected UTF-8 project path")?
            .replace(std::path::MAIN_SEPARATOR, "/");
        if package.files.contains_key(&relative) {
            continue;
        }
        if package.files.len() == MAX_PACKAGE_FILES {
            return Err("too many project files".into());
        }
        let max = limit(&relative, name)?.min(remaining);
        let data = super::project(base, &relative, max)?;
        remaining -= data.len();
        package.files.insert(relative, data);
    }
    package.encode()
}

/// Extract into a new directory under a caller-controlled parent. Never merge
/// with existing files. Roll back only entries created by this invocation.
pub fn unpack(bytes: &[u8], new_directory: &Path) -> Result<PathBuf> {
    let package = Package::decode(bytes)?;
    fs::create_dir(new_directory)?;
    let mut directories = BTreeSet::new();
    let mut written = Vec::new();
    let result = (|| {
        for (path, data) in package.files {
            let mut full = new_directory.to_path_buf();
            let mut parts = path.split('/').peekable();
            while let Some(part) = parts.next() {
                full.push(part);
                if parts.peek().is_some() && !directories.contains(&full) {
                    fs::create_dir(&full)?;
                    directories.insert(full.clone());
                }
            }
            let mut file = fs::File::create_new(&full)?;
            written.push(full);
            file.write_all(&data)?;
            file.sync_all()?;
        }
        Ok(new_directory.join(package.root))
    })();
    if result.is_err() {
        for path in written {
            let _ = fs::remove_file(path);
        }
        for dir in directories.into_iter().rev() {
            let _ = fs::remove_dir(dir);
        }
        let _ = fs::remove_dir(new_directory);
    }
    result
}
