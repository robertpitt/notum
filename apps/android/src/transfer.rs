//! Immutable companions for imported drafts. Android supplies a fresh opaque
//! key per import, never a directory chosen by the document provider.
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

const PREFIX: &str = "notum-project:";

fn identifier(uri: &str) -> Option<&str> {
    uri.strip_prefix(PREFIX).filter(|key| {
        key.len() == 32
            && key
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

pub(super) fn is_transfer(uri: &str) -> bool {
    identifier(uri).is_some()
}

pub(super) fn path(storage: &Path, uri: &str) -> Option<PathBuf> {
    Some(storage.join("transfers").join(identifier(uri)?))
}

#[cfg(any(target_os = "android", test))]
pub(super) fn import(
    storage: &Path,
    key: &str,
    input: impl std::io::Read,
) -> notum_svg::Result<crate::host::Event> {
    use std::io::Read;
    let uri = format!("{PREFIX}{key}");
    let dir = path(storage, &uri).ok_or("Invalid project identifier")?;
    fs::create_dir_all(storage.join("transfers"))?;
    let mut bytes = Vec::new();
    input
        .take(notum_assets::MAX_PACKAGE as u64 + 1)
        .read_to_end(&mut bytes)?;
    let root = notum_svg::unpack_project(&bytes, &dir)?;
    drop(bytes);
    let source = notum_assets::source(&root)?;
    let name = root
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("Invalid project root")?
        .to_owned();
    Ok(crate::host::Event::Opened { uri, name, source })
}

/// Save a companion edit by forking the reviewed snapshot. Neither an
/// overlapping edit nor a stale selection can replace the original project.
/// The importer checks the whole edited dependency graph before installation.
#[cfg(any(target_os = "android", test))]
pub(super) fn fork(
    storage: &Path,
    key: &str,
    input: &[u8],
    member: &str,
    text: String,
) -> notum_svg::Result<crate::host::Event> {
    let mut project = notum_assets::Package::decode(input)?;
    if project.root == member
        || ![".notum", ".bib", ".csv"]
            .iter()
            .any(|suffix| member.ends_with(suffix))
        || text.contains('\0')
    {
        return Err("Choose a UTF-8 chapter, bibliography or CSV file.".into());
    }
    let file = project
        .files
        .get_mut(member)
        .ok_or("The selected file is missing.")?;
    *file = text.into_bytes();
    let bytes = project.encode()?;
    drop(project);
    import(storage, key, &bytes[..])
}

pub(super) fn retained(docs: &crate::Workspace) -> HashSet<String> {
    docs.tabs
        .iter()
        .filter_map(|t| t.transfer.clone())
        .collect()
}

/// Only retire snapshots known to have been in a previous durable checkpoint.
/// An import may already be in flight on the Java provider thread.
pub(super) fn retire(storage: &Path, previous: &HashSet<String>, current: &HashSet<String>) {
    for uri in previous.difference(current) {
        if let Some(dir) = path(storage, uri) {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Workspace, host::Event};
    use std::collections::BTreeMap;

    #[test]
    fn companion_edits_create_independent_generations() -> notum_svg::Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("fork-{}", std::process::id()));
        fs::create_dir(&root)?;
        let package = notum_assets::Package {
            root: "main.notum".into(),
            files: BTreeMap::from([
                (
                    "main.notum".into(),
                    br#"@include("chapter.notum")"#.to_vec(),
                ),
                ("chapter.notum".into(), b"Original".to_vec()),
            ]),
        }
        .encode()?;
        let first = "09136924afc54cb2a3077383ab449baf";
        let second = "8d405440787e4f86bac9a6d42ac13541";
        let edit = |id, member, text: &str| fork(&root, id, &package, member, text.into());
        assert!(edit(first, "main.notum", "Other").is_err());
        assert!(edit(first, "../outside.notum", "No").is_err());
        assert!(edit(first, "chapter.notum", r#"@include("missing.notum")"#).is_err());
        assert!(!root.join("transfers").join(first).exists());
        edit(first, "chapter.notum", "Local Δ")?;
        assert!(edit(first, "chapter.notum", "Stale change").is_err());
        edit(second, "chapter.notum", "Incoming")?;
        let read =
            |id: &str| fs::read_to_string(root.join("transfers").join(id).join("chapter.notum"));
        assert_eq!(read(first)?, "Local Δ");
        assert_eq!(read(second)?, "Incoming");
        assert_eq!(
            notum_assets::Package::decode(&package)?.files["chapter.notum"],
            b"Original"
        );
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn fresh_snapshots_survive_save_as_and_do_not_share_the_input_grant() -> notum_svg::Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("transfer-{}", std::process::id()));
        fs::create_dir(&root)?;
        let archive = notum_assets::Package {
            root: "main.notum".into(),
            files: BTreeMap::from([
                (
                    "main.notum".into(),
                    br#"@include("chapter.notum")"#.to_vec(),
                ),
                ("chapter.notum".into(), "Δ chapter".as_bytes().to_vec()),
            ]),
        }
        .encode()?;
        let first = "f5f0c636bc38428da1d9c2107a116dad";
        let second = "ad4c567c310d407cbe803dfa060a5023";
        let mut damaged = archive.clone();
        *damaged.last_mut().unwrap() ^= 1;
        assert!(import(&root, "../escape", &archive[..]).is_err());
        assert!(import(&root, first, &damaged[..]).is_err());
        assert!(!root.join("transfers").join(first).exists());
        let mut docs = Workspace::new();
        let mut paths = vec![];
        for key in [first, second] {
            let Event::Opened { uri, name, source } = import(&root, key, &archive[..])? else {
                panic!("expected a transferred root");
            };
            paths.push(path(&root, &uri).unwrap());
            docs.open(uri, name, source);
            let doc = docs.current();
            assert!(doc.dirty());
            assert!(doc.uri.is_none());
            assert_eq!(doc.name, "main.notum");
            assert_eq!(doc.source.as_str(), r#"@include("chapter.notum")"#);
        }
        assert!(import(&root, first, &archive[..]).is_err());
        let checkpoint = serde_json::to_vec(&docs)?;
        let mut restored: Workspace = serde_json::from_slice(&checkpoint)?;
        let before = retained(&restored);
        restored.saved(
            restored.snapshot(),
            "content://copy".into(),
            "copy.notum".into(),
        );
        let tab = restored.current();
        assert_eq!(tab.uri.as_deref(), Some("content://copy"));
        assert_eq!(
            path(&root, tab.project_uri().unwrap()),
            Some(paths[1].clone())
        );
        assert!(!tab.dirty());
        restored.close();
        retire(&root, &before, &retained(&restored));
        assert!(!paths[1].exists());
        assert_eq!(
            fs::read_to_string(paths[0].join("chapter.notum"))?,
            "Δ chapter"
        );
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
