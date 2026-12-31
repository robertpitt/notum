use crate::{
    Result, archive,
    manifest::{digest, stable},
    name,
};
use semver::Version;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    process::Command,
};
use tempfile::NamedTempFile;

const UNMANAGED: &str =
    "not the active Notum installation. Use the official installer to enable updates";
const HISTORY: &str = "Notum rollback: ";

struct Previous {
    version: Version,
    inventory: String,
}

pub struct Installation<'a> {
    store: PathBuf,
    launcher: PathBuf,
    original: String,
    current: &'a Version,
    previous: Option<Previous>,
    host: &'a str,
    _lock: File,
}

// The launcher itself is the single atomic record of both versions. Recognize
// the original installers' launchers as well, without a separate migration.
fn launcher(version: &Version, host: &str, previous: Option<&Previous>) -> String {
    let windows = host.ends_with("windows-msvc");
    let comment = if windows { "@rem" } else { "#" };
    let history = previous
        .map(|p| format!("{comment} {HISTORY}{} {}\n", p.version, p.inventory))
        .unwrap_or_default();
    let name = name(version, host);
    if windows {
        format!("@rem Managed by the Notum installer\n{history}@echo off\n\"%~dp0..\\{name}\\notum.exe\" %*\n").replace('\n', "\r\n")
    } else {
        format!(
            "#!/bin/sh\n# Managed by the Notum installer\n{history}exec \"$(dirname \"$0\")/../share/notum/{name}/notum\" \"$@\"\n"
        )
    }
}

fn history(text: &str) -> Result<Option<Previous>> {
    let Some(line) = text
        .lines()
        .find_map(|l| l.split_once(HISTORY).map(|(_, v)| v))
    else {
        return Ok(None);
    };
    let (version, inventory) = line.split_once(' ').ok_or(UNMANAGED)?;
    if inventory.len() != 64 || !inventory.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(UNMANAGED.into());
    }
    Ok(Some(Previous {
        version: stable(version)?,
        inventory: inventory.into(),
    }))
}

impl<'a> Installation<'a> {
    pub fn open(exe: &Path, current: &'a Version, host: &'a str) -> Result<Self> {
        let exe = exe.canonicalize()?;
        let active = exe.parent().ok_or(UNMANAGED)?;
        let store = active.parent().ok_or(UNMANAGED)?;
        if active != store.join(name(current, host)) {
            return Err(UNMANAGED.into());
        }
        let path = if host.ends_with("windows-msvc") {
            store.join("bin/notum.cmd")
        } else {
            if !store.ends_with("share/notum") {
                return Err(UNMANAGED.into());
            }
            store.ancestors().nth(2).ok_or(UNMANAGED)?.join("bin/notum")
        };
        if !path.symlink_metadata().is_ok_and(|m| m.is_file()) {
            return Err(UNMANAGED.into());
        }
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(store.join(".update.lock"))?;
        lock.try_lock()
            .map_err(|_| "another Notum update or rollback is in progress")?;
        let original = fs::read_to_string(&path)?;
        let previous = history(&original)?;
        if original != launcher(current, host, previous.as_ref()) {
            return Err(UNMANAGED.into());
        }
        Ok(Self {
            store: store.to_owned(),
            launcher: path,
            original,
            current,
            previous,
            host,
            _lock: lock,
        })
    }

    fn directory(&self, v: &Version) -> PathBuf {
        self.store.join(name(v, self.host))
    }

    pub fn activate(&self, version: &Version, bytes: &[u8]) -> Result<()> {
        let work = tempfile::Builder::new()
            .prefix(".install-")
            .tempdir_in(&self.store)?;
        let staged = work.path().join("package");
        fs::create_dir(&staged)?;
        archive::unpack(bytes, &staged, &name(version, self.host), self.host)?;
        let inventory = inspect(&staged, true)?;
        let target = self.directory(version);
        if target.try_exists()? {
            // A prior rollback or interrupted launch may already have staged it.
            if inspect(&target, true)? != inventory {
                return Err("existing version differs from the signed package".into());
            }
        } else {
            smoke(&staged, version)?;
            fs::rename(&staged, &target)?;
            return self.switch(version, false);
        }
        smoke(&target, version)?;
        self.switch(version, false)
    }

    pub fn rollback(&self) -> Result<&Version> {
        let previous = self
            .previous
            .as_ref()
            .ok_or("no previous Notum version to restore")?;
        let target = self.directory(&previous.version);
        if inspect(&target, true)? != previous.inventory {
            return Err("previous installation changed since activation".into());
        }
        smoke(&target, &previous.version)?;
        self.switch(&previous.version, true)?;
        Ok(&previous.version)
    }

    fn switch(&self, version: &Version, rollback: bool) -> Result<()> {
        let previous = match inspect(&self.directory(self.current), false) {
            Ok(inventory) => Some(Previous {
                version: self.current.clone(),
                inventory,
            }),
            // A damaged current installation should not block recovery. Keep
            // the files, but never offer them as a known-good rollback target.
            Err(err) if rollback => {
                eprintln!(
                    "warning: cannot keep a rollback pointer to the damaged installation: {err}"
                );
                None
            }
            Err(err) => return Err(err),
        };
        let mut file = NamedTempFile::new_in(self.launcher.parent().ok_or(UNMANAGED)?)?;
        file.write_all(launcher(version, self.host, previous.as_ref()).as_bytes())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.as_file()
                .set_permissions(fs::Permissions::from_mode(0o755))?;
        }
        file.as_file().sync_all()?;
        if fs::read_to_string(&self.launcher)? != self.original {
            return Err("launcher changed while updating".into());
        }
        file.persist(&self.launcher)?;
        // Only the superseded rollback slot belongs to us. Never prune by age
        // or directory pattern, and never fail an activated update on cleanup.
        if let Some(old) = &self.previous
            && old.version != *version
            && old.version != *self.current
        {
            let path = self.directory(&old.version);
            if inspect(&path, true).is_ok_and(|id| id == old.inventory) {
                if let Err(err) = fs::remove_dir_all(&path) {
                    eprintln!("warning: could not remove {}: {err}", path.display());
                }
            } else if path.exists() {
                eprintln!("warning: retained modified installation {}", path.display());
            }
        }
        Ok(())
    }
}

fn smoke(dir: &Path, version: &Version) -> Result<()> {
    let cli = dir.join(format!("notum{}", std::env::consts::EXE_SUFFIX));
    if !dir
        .join(format!("notum-editor{}", std::env::consts::EXE_SUFFIX))
        .is_file()
    {
        return Err("missing packaged editor".into());
    }
    let run = |args: &[&str]| -> Result<Vec<u8>> {
        let output = Command::new(&cli)
            .args(args)
            .current_dir(dir)
            .env_remove("CARGO_MANIFEST_DIR")
            .env_remove("NOTUM_FONT_DIR")
            .env_remove("NOTUM_FALLBACK_FONTS")
            .output()?;
        if !output.status.success() {
            return Err(format!(
                "Notum {version} failed its {} check: {}",
                args[0],
                String::from_utf8_lossy(&output.stderr)
            )
            .into());
        }
        Ok(output.stdout)
    };
    if String::from_utf8(run(&["--version"])?)?.trim() != format!("notum {version}") {
        return Err("unexpected packaged CLI version".into());
    }
    run(&["fonts"])?;
    run(&["validate", "examples/kitchen-sync.notum"])?;
    Ok(())
}

// Compare the actual directory tree against the sealed SHA256SUMS inventory.
// Never use a path supplied by SHA256SUMS to open a file.
fn inspect(root: &Path, strict: bool) -> Result<String> {
    if !root.symlink_metadata()?.is_dir() {
        return Err("expected a release directory".into());
    }
    let file = root.join("SHA256SUMS");
    if !file.symlink_metadata()?.is_file() {
        return Err("missing release inventory".into());
    }
    let inventory = fs::read_to_string(&file)?;
    let mut expected = BTreeMap::new();
    for line in inventory.lines() {
        let (hash, path) = line.split_once("  ").ok_or("invalid release inventory")?;
        if expected.insert(path, hash).is_some() {
            return Err("duplicate inventory entry".into());
        }
    }
    for binary in ["notum", "notum-editor"] {
        let key = format!("{binary}{}", std::env::consts::EXE_SUFFIX);
        if !expected.contains_key(key.as_str()) {
            return Err(format!("missing {key} from inventory").into());
        }
    }
    let mut dirs = vec![root.to_owned()];
    while let Some(dir) = dirs.pop() {
        for item in fs::read_dir(&dir)? {
            let item = item?;
            let path = item.path();
            if path == file {
                continue;
            }
            let rel = path
                .strip_prefix(root)?
                .to_str()
                .ok_or("unexpected non-UTF-8 path")?
                .replace(std::path::MAIN_SEPARATOR, "/");
            let kind = item.file_type()?;
            if kind.is_dir() {
                let prefix = format!("{rel}/");
                if expected
                    .range(prefix.as_str()..)
                    .next()
                    .is_some_and(|(p, _)| p.starts_with(&prefix))
                {
                    dirs.push(path);
                } else if strict {
                    return Err(format!("unexpected directory {rel}").into());
                }
                continue;
            }
            let Some(hash) = expected.remove(rel.as_str()) else {
                if strict {
                    return Err(format!("unexpected file {rel}").into());
                }
                continue;
            };
            if !kind.is_file()
                && !(kind.is_symlink()
                    && rel == "notum-editor"
                    && path.read_link()? == Path::new(archive::MAC_EDITOR))
            {
                return Err(format!("unexpected link or special file {rel}").into());
            }
            let mut hasher = Sha256::new();
            io::copy(&mut File::open(&path)?, &mut hasher)?;
            if format!("{:x}", hasher.finalize()) != hash {
                return Err(format!("modified Notum file {rel}").into());
            }
        }
    }
    if let Some(path) = expected.keys().next() {
        return Err(format!("missing Notum file {path}").into());
    }
    Ok(digest(inventory.as_bytes()))
}
