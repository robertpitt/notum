//! Explicit project families. A manuscript never selects an arbitrary font path.
//! The author records transfer and embedding rights separately from OS/2 flags.
use super::{Result, project};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{borrow::Cow, collections::BTreeMap, path::Path};

const MAX_FACE: usize = 8 << 20;
type Bytes = Cow<'static, [u8]>;
const TEXT: [&str; 3] = ["regular.otf", "bold.otf", "italic.otf"];

pub fn is_project_family(name: &str) -> bool {
    name.starts_with("project-")
        && (9..=64).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
}

pub(super) fn limit(path: &str) -> Option<usize> {
    let mut parts = path.split('/');
    match (parts.next()?, parts.next()?, parts.next()?, parts.next()) {
        ("fonts", family, file, None) if is_project_family(family) => match file {
            "regular.otf" | "bold.otf" | "italic.otf" | "math.otf" => Some(MAX_FACE),
            "LICENSE.txt" => Some(64 << 10),
            "permit.json" => Some(4096),
            _ => None,
        },
        _ => None,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Permit {
    transfer: bool,
    embed: bool,
    sha256: BTreeMap<String, String>,
}

fn permit(bytes: &[u8]) -> Result<Permit> {
    let p: Permit = serde_json::from_slice(bytes)?;
    if !p.transfer
        || !p.embed
        || p.sha256
            .keys()
            .any(|k| !TEXT.contains(&k.as_str()) && k != "math.otf" && k != "LICENSE.txt")
        || p.sha256
            .values()
            .any(|v| v.len() != 64 || !v.bytes().all(|c| c.is_ascii_hexdigit()))
    {
        return Err(
            "project fonts require explicit transfer and embedding approval and file hashes".into(),
        );
    }
    Ok(p)
}

pub(super) fn validate(name: &str, bytes: &[u8]) -> Result<()> {
    if name.ends_with("/permit.json") {
        permit(bytes)?;
    } else if name.ends_with("/LICENSE.txt") {
        if std::str::from_utf8(bytes)?.trim().is_empty() || bytes.contains(&0) {
            return Err("missing project font licence text".into());
        }
    } else {
        let font = ttf_parser::Face::parse(bytes, 0)
            .map_err(|_| format!("invalid project face {name}"))?;
        if bytes.starts_with(b"ttcf")
            || !font.is_outline_embedding_allowed()
            || !font.is_subsetting_allowed()
            || !matches!(
                font.permissions(),
                Some(ttf_parser::Permissions::Installable | ttf_parser::Permissions::Editable)
            )
        {
            return Err(format!(
                "project face {name} needs editable outline embedding and subsetting rights"
            )
            .into());
        }
        if name.ends_with("/math.otf") && font.tables().math.is_none() {
            return Err(format!("missing MATH table in {name}").into());
        }
    }
    Ok(())
}

/// Only explicitly requested faces are loaded. A permission record is an
/// assertion from the provider, not a signature or proof of licensing.
#[derive(Default)]
pub struct ProjectFonts {
    text: Option<(String, Vec<Vec<u8>>)>,
    math: Option<(String, Vec<u8>)>,
    identity: Option<String>,
}

impl ProjectFonts {
    pub fn load(base: &Path, text: &str, math: &str) -> Result<Self> {
        let mut hash = Sha256::new();
        let mut load = |family: &str, names: &[&str]| -> Result<Vec<Vec<u8>>> {
            let read = |file: &str| {
                let path = format!("fonts/{family}/{file}");
                let max = limit(&path).ok_or("invalid project font name")?;
                let bytes = project(base, &path, max).map_err(|e| format!("{path}: {e}"))?;
                validate(&path, &bytes)?;
                Ok::<_, Box<dyn std::error::Error>>(bytes)
            };
            let permission = permit(&read("permit.json")?)?;
            let mut checked = |name: &str| -> Result<Vec<u8>> {
                let bytes = read(name)?;
                let digest = format!("{:x}", Sha256::digest(&bytes));
                if permission.sha256.get(name) != Some(&digest) {
                    return Err(format!("project font digest mismatch in {family}/{name}").into());
                }
                hash.update(digest);
                Ok(bytes)
            };
            checked("LICENSE.txt")?;
            names.iter().map(|n| checked(n)).collect()
        };
        let mut set = Self::default();
        if is_project_family(text) {
            set.text = Some((text.into(), load(text, &TEXT)?));
        }
        if is_project_family(math) {
            let mut bytes = load(math, &["math.otf"])?;
            set.math = Some((math.into(), bytes.remove(0)));
        }
        if set.text.is_some() || set.math.is_some() {
            set.identity = Some(format!("{:x}", hash.finalize()));
        }
        Ok(set)
    }

    pub fn identity(&self) -> Option<&str> {
        self.identity.as_deref()
    }

    pub fn text(&self, dir: &Path, name: &str) -> Result<Vec<Bytes>> {
        if !is_project_family(name) {
            return notum_fonts::family_faces(dir, name);
        }
        let (_, bytes) = self
            .text
            .as_ref()
            .filter(|(family, _)| family == name)
            .ok_or("prepare the project text faces first")?;
        notum_fonts::with_fallbacks(bytes.iter().cloned().map(Cow::Owned).collect())
    }

    pub fn math(&self, dir: &Path, name: &str) -> Result<Bytes> {
        if !is_project_family(name) {
            return notum_fonts::family_math(dir, name);
        }
        let (_, bytes) = self
            .math
            .as_ref()
            .filter(|(family, _)| family == name)
            .ok_or("prepare the project math face first")?;
        Ok(Cow::Owned(bytes.clone()))
    }
}
