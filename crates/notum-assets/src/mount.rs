//! Immutable project directories for browsers and offline transfer validation.
//! Each compiler thread and Wasm instance has a separate registry.
use super::{Path, PathBuf, Result, relative_path};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    rc::{Rc, Weak},
};

type Files = BTreeMap<String, Vec<u8>>;
thread_local! {
    static MOUNTS: RefCell<BTreeMap<PathBuf, Weak<Directory>>> = const { RefCell::new(BTreeMap::new()) };
    static NEXT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// One immutable set of validated project companions. Dropping the last handle
/// releases the files. A replacement receives a new base, even with the same name.
#[derive(Clone)]
pub struct Mount(Rc<Directory>);

struct Directory {
    path: PathBuf,
    files: Files,
}

impl Mount {
    /// Pass the files from a validated package, without its editable root.
    pub fn new(files: Files) -> Self {
        let id = NEXT.with(|n| {
            n.set(n.get() + 1);
            n.get()
        });
        // A stale handle or a different native thread must never resolve a
        // virtual path against a real directory (or another live mount).
        #[cfg(not(target_family = "wasm"))]
        let path = PathBuf::from(format!("/notum/\0{:?}/{id}", std::thread::current().id()));
        #[cfg(target_family = "wasm")]
        let path = PathBuf::from(format!("/notum/{id}"));
        let directory = Rc::new(Directory { path, files });
        MOUNTS.with_borrow_mut(|dirs| {
            dirs.insert(directory.path.clone(), Rc::downgrade(&directory));
        });
        Self(directory)
    }

    pub fn base(&self) -> &Path {
        &self.0.path
    }

    pub fn files(&self) -> &Files {
        &self.0.files
    }

    /// Reclaim the companion bytes after a temporary validation mount.
    pub fn into_files(self) -> Files {
        match Rc::try_unwrap(self.0) {
            Ok(mut dir) => std::mem::take(&mut dir.files),
            Err(shared) => shared.files.clone(),
        }
    }

    pub(super) fn file(&self, name: &str, limit: usize) -> Result<&[u8]> {
        relative_path(name)?;
        match self.files().get(name) {
            None => Err(format!("{name}: file absent from the selected project").into()),
            Some(bytes) if bytes.len() > limit => {
                Err(format!("{name}: expected a file up to {limit} bytes").into())
            }
            Some(bytes) => Ok(bytes),
        }
    }
}

impl Drop for Directory {
    fn drop(&mut self) {
        MOUNTS.with_borrow_mut(|dirs| dirs.remove(&self.path));
    }
}

pub(super) fn lookup(dir: &Path) -> Option<Mount> {
    MOUNTS.with_borrow(|dirs| dirs.get(dir)?.upgrade().map(Mount))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{bibliography, csv, figure, fragment, has_project_file, track};

    #[test]
    fn tab_paths_do_not_alias_or_fall_back_to_other_projects() {
        let mount = Mount::new(BTreeMap::from([
            ("chapters/one.notum".into(), b"Hello".to_vec()),
            ("data.csv".into(), b"x,y\n1,2".to_vec()),
            ("sources.bib".into(), b"@book{test}".to_vec()),
            ("../secret.notum".into(), b"never".to_vec()),
        ]));
        let other = Mount::new(BTreeMap::from([(
            "chapters/one.notum".into(),
            b"New".to_vec(),
        )]));
        let path = mount.base().to_owned();
        assert!(has_project_file(&path, "data.csv"));
        assert!(!has_project_file(&path, "../secret.notum"));
        assert!(fragment(&path, "../secret.notum").is_err());
        assert!(csv(other.base(), "data.csv").is_err());
        assert_eq!(fragment(other.base(), "chapters/one.notum").unwrap(), "New");
        let (_, reads) = track(|| {
            assert_eq!(fragment(&path, "chapters/one.notum").unwrap(), "Hello");
            assert_eq!(bibliography(&path, "sources.bib").unwrap(), "@book{test}");
            assert_eq!(csv(&path, "data.csv").unwrap(), b"x,y\n1,2");
        });
        assert_eq!(
            reads,
            ["chapters/one.notum", "data.csv", "sources.bib"].map(|p| path.join(p))
        );
        assert_eq!(mount.files().len(), 4);
        drop(mount);
        assert!(lookup(&path).is_none());
    }

    #[test]
    fn virtual_inputs_keep_the_native_validators() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="2"><rect width="4" height="2"/></svg>"#;
        let mount = Mount::new(BTreeMap::from([
            (
                "bad.svg".into(),
                br#"<svg><script>oops</script></svg>"#.to_vec(),
            ),
            ("good".into(), svg.to_vec()),
            ("bad.notum".into(), vec![255]),
            ("large.csv".into(), vec![0; (1 << 20) + 1]),
        ]));
        let dir = mount.base();
        assert!(figure(dir, "bad.svg").is_err());
        assert_eq!(figure(dir, "good").unwrap().width, 4.);
        assert!(fragment(dir, "bad.notum").is_err());
        assert!(csv(dir, "large.csv").is_err());
    }
}
