//! Stage output next to its destination. Existing exports can be replaced only
//! when every file still matches Notum's own generation manifest.
use notum_svg::Result;
use sha2::{Digest, Sha256};
use std::{fs, io::Write, path::Path, process};

// On macOS sync_all invokes F_FULLFSYNC, draining the entire drive queue.
// fsync each staged member first. The manifest's sync_all then covers all
// those files on the same device before the directory can be published.
fn sync_member(file: &fs::File) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        rustix::io::retry_on_intr(|| rustix::fs::fsync(file))?;
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    file.sync_all()
}

fn write(
    path: &Path,
    bytes: &[u8],
    sync: impl FnOnce(&fs::File) -> std::io::Result<()>,
) -> Result<()> {
    let mut file = fs::File::create_new(path)?;
    if let Err(err) = file.write_all(bytes).and_then(|_| sync(&file)) {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(err.into());
    }
    Ok(())
}
pub fn file(dir: &Path, name: &str, data: &[u8]) -> Result<()> {
    fs::create_dir_all(dir)?;
    let dest = dir.join(name);
    let tmp = dir.join(format!(".{name}.{}.tmp", process::id()));
    write(&tmp, data, fs::File::sync_all)?;
    if let Err(e) = fs::rename(&tmp, &dest) {
        let _ = fs::remove_file(tmp);
        return Err(e.into());
    }
    if !crate::help::quiet() {
        println!("{}", dest.display());
    }
    Ok(())
}

const MANIFEST: &str = ".notum-pages";
fn check_existing(dir: &Path, replace: bool) -> Result<bool> {
    if dir.is_symlink() {
        return Err("refusing a symlink output directory".into());
    }
    if !dir.try_exists()? {
        return Ok(false);
    }
    if fs::read_dir(dir)?.next().is_none() {
        return Ok(true);
    }
    if !replace {
        return Err("use a new directory or --replace for a previous Notum export".into());
    }
    let path = dir.join(MANIFEST);
    if path.is_symlink() || !path.is_file() || path.metadata()?.len() > 4 << 20 {
        return Err("unrecognised export directory".into());
    }
    let expected = fs::read_to_string(&path)?;
    // Walk the actual tree without following links, including empty extra
    // directories. Only remove the prior generation if every leaf is known.
    let mut names = std::collections::BTreeSet::new();
    let mut pending = vec![String::new()];
    let count = expected.lines().count();
    while let Some(prefix) = pending.pop() {
        let mut empty = true;
        for entry in fs::read_dir(dir.join(&prefix))? {
            empty = false;
            let entry = entry?;
            let leaf = entry
                .file_name()
                .into_string()
                .map_err(|_| "export directory contents changed")?;
            let name = format!("{prefix}{leaf}");
            if name == MANIFEST {
                continue;
            }
            let kind = entry.file_type()?;
            if kind.is_dir() && notum_latex::valid_filename(&name) {
                pending.push(format!("{name}/"));
            } else if kind.is_file() {
                names.insert(name);
            } else {
                return Err("export directory contents changed".into());
            }
            if names.len() + pending.len() > count {
                return Err("export directory contents changed".into());
            }
        }
        if empty {
            return Err("export directory contents changed".into());
        }
    }
    if names.len() != count || count == 0 {
        return Err("export directory contents changed".into());
    }
    for (i, line) in expected.lines().enumerate() {
        // Earlier SVG-only manifests listed page hashes in numerical order.
        let old_name = format!("notum-{}.svg", i + 1);
        let (digest, name) = line.split_once(' ').unwrap_or((line, &old_name));
        if (Path::new(name).file_name().is_none_or(|n| n != name)
            && !notum_latex::valid_filename(name))
            || !(matches!(
                name,
                "NotumArabic-Regular.ttf"
                    | "NotumHan-Regular.ttf"
                    | "OFL-Arabic.txt"
                    | "OFL-Han.txt"
            ) || matches!(
                Path::new(name).extension().and_then(|ext| ext.to_str()),
                Some(
                    "pdf"
                        | "html"
                        | "png"
                        | "svg"
                        | "tex"
                        | "bib"
                        | "zip"
                        | "cls"
                        | "clo"
                        | "sty"
                        | "def"
                        | "cfg"
                        | "bst"
                        | "bbx"
                        | "cbx"
                        | "lbx"
                        | "jpg"
                        | "jpeg"
                )
            ))
            || !names.remove(name)
        {
            return Err("invalid output manifest".into());
        }
        let page = dir.join(name);
        if page.is_symlink()
            || !page.is_file()
            || digest != {
                let mut hash = Sha256::new();
                std::io::copy(&mut fs::File::open(&page)?, &mut hash)?;
                format!("{:x}", hash.finalize())
            }
        {
            return Err(format!("refusing to replace modified page {}", page.display()).into());
        }
    }
    Ok(true)
}

pub struct Files<'a> {
    stage: &'a Path,
    hashes: String,
}

impl Files<'_> {
    pub fn add(&mut self, name: &str, bytes: &[u8]) -> Result<()> {
        if name.contains(['\n', '\r']) {
            return Err("line break in output name".into());
        }
        let path = self.stage.join(name);
        if Path::new(name).file_name().is_none_or(|n| n != name) {
            if !notum_latex::valid_filename(name) {
                return Err("invalid project path".into());
            }
            fs::create_dir_all(path.parent().ok_or("missing project root")?)?;
        }
        write(&path, bytes, sync_member)?;
        self.hashes
            .push_str(&format!("{:x} {name}\n", Sha256::digest(bytes)));
        Ok(())
    }
}

pub fn generation(
    dir: &Path,
    replace: bool,
    render: impl FnOnce(&mut Files) -> Result<()>,
) -> Result<()> {
    stage(dir, replace, render)?;
    if !crate::help::quiet() {
        println!("{}", dir.display());
    }
    Ok(())
}

pub fn stage(
    dir: &Path,
    replace: bool,
    render: impl FnOnce(&mut Files) -> Result<()>,
) -> Result<()> {
    let name = dir
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("choose a named output directory")?;
    let parent = dir.parent().ok_or("invalid output directory")?;
    fs::create_dir_all(parent)?;
    let backup = parent.join(format!(".{name}.previous"));
    if backup.try_exists()? || backup.is_symlink() {
        return Err(format!("inspect saved output {} before retrying", backup.display()).into());
    }
    let stage = parent.join(format!(".{name}.{}.tmp", process::id()));
    fs::create_dir(&stage)?;
    let result = (|| -> Result<()> {
        let mut files = Files {
            stage: &stage,
            hashes: String::new(),
        };
        render(&mut files)?;
        write(
            &stage.join(MANIFEST),
            files.hashes.as_bytes(),
            fs::File::sync_all,
        )?;
        let prior = check_existing(dir, replace)?;
        if prior {
            fs::rename(dir, &backup)?
        }
        if let Err(err) = fs::rename(&stage, dir) {
            if prior {
                fs::rename(&backup, dir)
                    .map_err(|e| format!("could not restore {}: {e}", backup.display()))?;
            }
            return Err(err.into());
        }
        if prior {
            fs::remove_dir_all(&backup)?
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(stage);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_failure_keeps_the_previous_generation_and_discards_staging() {
        let dir = std::env::temp_dir().join(format!("notum-sync-test-{}", process::id()));
        fs::create_dir(&dir).unwrap();
        let dest = dir.join("output");
        generation(&dest, false, |files| files.add("a.svg", b"original")).unwrap();
        let err = generation(&dest, true, |files| {
            files.add("a.svg", b"replacement")?;
            let path = files.stage.join("b.svg");
            let result = write(&path, b"partial", |_| {
                Err(std::io::Error::other("sync failed"))
            });
            assert!(!path.exists());
            result
        })
        .unwrap_err();

        assert_eq!(err.to_string(), "sync failed");
        assert_eq!(fs::read(dest.join("a.svg")).unwrap(), b"original");
        assert!(check_existing(&dest, true).unwrap());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }
}
