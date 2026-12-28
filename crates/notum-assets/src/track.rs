use std::{
    cell::RefCell,
    collections::BTreeSet,
    path::{Path, PathBuf},
};

thread_local! {
    static READS: RefCell<Vec<BTreeSet<PathBuf>>> = const { RefCell::new(Vec::new()) };
}

/// Collect successful bounded reads on this thread, including nested calls.
/// Paths use the caller's base directory. Start with a fresh compilation to
/// discover all dependencies, since a cache hit performs no read.
pub fn track<T>(compile: impl FnOnce() -> T) -> (T, Vec<PathBuf>) {
    struct Scope;
    impl Drop for Scope {
        fn drop(&mut self) {
            READS.with_borrow_mut(|stack| stack.pop());
        }
    }
    READS.with_borrow_mut(|stack| stack.push(BTreeSet::new()));
    let scope = Scope;
    let result = compile();
    let paths = READS.with_borrow_mut(|stack| std::mem::take(stack.last_mut().unwrap()));
    drop(scope);
    (result, paths.into_iter().collect())
}

pub(super) fn record(path: &Path) {
    READS.with_borrow_mut(|stack| {
        for paths in stack {
            paths.insert(path.to_owned());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scopes_are_nested_and_isolated() {
        let (_, paths) = track(|| {
            record(Path::new("root"));
            let (_, inner) = track(|| record(Path::new("chapter")));
            assert_eq!(inner, [PathBuf::from("chapter")]);
            record(Path::new("chapter"));
            std::thread::spawn(|| record(Path::new("other")))
                .join()
                .unwrap();
        });
        assert_eq!(paths, [PathBuf::from("chapter"), PathBuf::from("root")]);
        let _ = std::panic::catch_unwind(|| track(|| panic!("aborted build")));
        READS.with_borrow(|stack| assert!(stack.is_empty()));
    }

    #[test]
    fn collects_only_reads_that_pass_the_file_policy() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let (text, files) = track(|| {
            assert!(crate::fragment(&dir, "../bad.notum").is_err());
            assert!(crate::fragment(&dir, "absent.notum").is_err());
            crate::read(&dir.join("track.rs"), 100_000).unwrap()
        });
        assert!(!text.is_empty());
        assert_eq!(files, [dir.join("track.rs")]);
    }
}
