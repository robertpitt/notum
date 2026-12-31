//! Only signed bytes reach this module. Extract into an empty staging tree
//! without delegating name resolution, permissions or link creation to archives.
use crate::Result;
use flate2::read::GzDecoder;
use std::{
    fs,
    io::{self, Cursor, Read},
    path::{Component, Path},
};

pub const MAC_EDITOR: &str = "Notum.app/Contents/MacOS/notum-editor";

pub fn unpack(bytes: &[u8], directory: &Path, name: &str, host: &str) -> Result<()> {
    let mut remaining = 512u64 << 20;
    let mut extract = |path: &Path, size: u64, stream: &mut dyn Read| -> Result<()> {
        let rel = path.strip_prefix(name)?;
        if rel.as_os_str().is_empty()
            || rel.components().any(|c| match c {
                Component::Normal(s) => s.to_str().is_none_or(|s| s.contains([':', '\\'])),
                _ => true,
            })
        {
            return Err("invalid archive path".into());
        }
        remaining = remaining
            .checked_sub(size)
            .ok_or("expanded archive too large")?;
        let path = directory.join(rel);
        fs::create_dir_all(path.parent().unwrap())?;
        let mut file = fs::File::create_new(path)?;
        if io::copy(&mut stream.take(size + 1), &mut file)? != size {
            return Err("incorrect archive member size".into());
        }
        #[cfg(unix)]
        if matches!(
            rel.to_str(),
            Some("notum" | "notum-editor" | MAC_EDITOR | "install-desktop.sh")
        ) {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o755))?;
        }
        Ok(())
    };
    if host.ends_with("windows-msvc") {
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes))?;
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i)?;
            if entry.is_dir() {
                continue;
            }
            if !entry.is_file() {
                return Err("unexpected link in Windows release".into());
            }
            let path = entry.enclosed_name().ok_or("invalid ZIP path")?;
            extract(&path, entry.size(), &mut entry)?;
        }
    } else {
        let mut tar = tar::Archive::new(GzDecoder::new(bytes));
        let mut editor_link = false;
        for entry in tar.entries()? {
            let mut entry = entry?;
            let kind = entry.header().entry_type();
            if kind.is_dir() {
                continue;
            }
            let path = entry.path()?.into_owned();
            if kind.is_file() {
                extract(&path, entry.size(), &mut entry)?;
            } else if !editor_link
                && kind.is_symlink()
                && host.ends_with("apple-darwin")
                && path == Path::new(name).join("notum-editor")
                && entry.link_name()?.as_deref() == Some(Path::new(MAC_EDITOR))
            {
                editor_link = true;
            } else {
                return Err("unexpected link or special file in release".into());
            }
        }
        // The one permitted symlink is created last and has a fixed target.
        if editor_link {
            #[cfg(unix)]
            std::os::unix::fs::symlink(MAC_EDITOR, directory.join("notum-editor"))?;
            #[cfg(not(unix))]
            return Err("unsupported release symlink".into());
        }
    }
    Ok(())
}
