//! Desktop recovery is separate from the source file and from explicit saves.
//! Only confirmed saves, undo to the saved text or a deliberate discard retire
//! a draft. Dropping a window unexpectedly leaves the last complete file.
use super::*;
use std::{
    fs::{self, File},
    io::{self, Write},
    sync::Mutex,
};
use tempfile::NamedTempFile;

#[derive(Default)]
pub(super) struct Draft {
    task: Option<Task<()>>,
    slot: Arc<Mutex<Slot>>,
}

#[derive(Default)]
struct Slot {
    generation: u64,
    // Hold an exclusive lock while this tab is live. A second editor can
    // recover abandoned drafts but cannot claim a working copy.
    published: Option<(PathBuf, File)>,
}

impl Slot {
    fn retire(&mut self) {
        if let Some((path, handle)) = self.published.take() {
            drop(handle);
            // A failed cleanup can leave a duplicate, never lose an edit.
            let _ = fs::remove_file(path);
        }
    }
}

#[cfg(unix)]
impl Drop for Slot {
    fn drop(&mut self) {
        // A child between fork and exec can still hold a copy of the file
        // descriptor. Release the lock when the last editor owner goes away,
        // leaving the checkpoint in place for recovery.
        if let Some((_, file)) = &self.published {
            let _ = file.unlock();
        }
    }
}

impl Draft {
    fn next(&mut self) -> u64 {
        self.task = None;
        let mut slot = self.slot.lock().unwrap();
        slot.generation += 1;
        slot.generation
    }

    pub(super) fn discard(&mut self) {
        self.next();
        self.slot.lock().unwrap().retire();
    }
}

fn private_folder(folder: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(folder)?;
    let meta = folder.symlink_metadata()?;
    if !meta.is_dir() {
        return Err(io::Error::other("Expected a private recovery directory"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.mode() & 0o077 != 0 {
            return Err(io::Error::other(
                "Recovery folder is accessible to other users",
            ));
        }
    }
    Ok(())
}

fn stage(folder: &Path, text: &str) -> io::Result<NamedTempFile> {
    if text.len() > notum_assets::MAX_SOURCE {
        return Err(io::Error::other("Source exceeds 16 MiB"));
    }
    let mut temp = NamedTempFile::new_in(folder)?;
    temp.write_all(text.as_bytes())?;
    temp.as_file().sync_all()?;
    Ok(temp)
}

fn publish(
    slot: &Mutex<Slot>,
    generation: u64,
    folder: &Path,
    name: &Path,
    text: &str,
) -> io::Result<()> {
    private_folder(folder)?;
    let staged = stage(folder, text)?;
    let stem: String = name
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
        .take(40)
        .collect();
    let suffix = match notum_assets::SourceKind::for_path(name) {
        Some(notum_assets::SourceKind::Markdown) => "md",
        _ => "notum",
    };
    let id = staged.path().file_name().unwrap().to_string_lossy();
    let path = folder.join(format!("{stem}-{id}.{suffix}"));
    staged.as_file().try_lock()?;
    let mut slot = slot.lock().unwrap();
    if slot.generation == generation {
        let handle = staged.persist_noclobber(&path)?;
        #[cfg(unix)]
        File::open(folder)?.sync_all()?;
        slot.retire();
        slot.published = Some((path, handle));
    }
    Ok(())
}

fn available(folder: &Path) -> io::Result<Vec<PathBuf>> {
    private_folder(folder)?;
    let mut entries = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let path = entry.path();
        if notum_assets::SourceKind::for_path(&path).is_none() || !entry.file_type()?.is_file() {
            continue;
        }
        if let Ok(file) = File::open(&path)
            && file.try_lock().is_ok()
            && let Ok(modified) = file.metadata()?.modified()
        {
            entries.push((modified, path));
        }
    }
    entries.sort_unstable_by(|a, b| b.cmp(a));
    Ok(entries.into_iter().map(|(_, path)| path).collect())
}

impl Workspace {
    pub(super) fn checkpoint(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = preferences::recovery_folder(cx) else {
            return;
        };
        if !self.dirty {
            self.draft.discard();
            return;
        }
        let generation = self.draft.next();
        let slot = self.draft.slot.clone();
        let name = self.source_path().to_owned();
        let text = self.editor.read(cx).text().clone();
        self.draft.task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(700))
                .await;
            let result = cx
                .background_spawn(async move {
                    publish(&slot, generation, &folder, &name, &text.to_string())
                })
                .await;
            if let Err(error) = result {
                let _ = this.update(cx, |app, cx| {
                    app.error = Some(format!("Draft checkpoint failed. {error}"));
                    cx.notify();
                });
            }
        }));
    }

    pub(super) fn recover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = preferences::recovery_folder(cx) else {
            self.error = Some("Draft recovery is unavailable for this session.".into());
            cx.notify();
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let root = folder.clone();
            let entries = cx.background_spawn(async move { available(&root) }).await;
            let paths = match entries {
                Ok(list) => list,
                Err(e) => {
                    let _ = this.update(cx, |app, cx| {
                        app.error = Some(format!("Could not list drafts. {e}"));
                        cx.notify();
                    });
                    return;
                }
            };
            if paths.is_empty() {
                let _ = this.update_in(cx, |_, w, cx| {
                    drop(w.prompt(
                        PromptLevel::Info,
                        "No interrupted drafts found",
                        None,
                        &["Close"],
                        cx,
                    ));
                });
                return;
            }
            for (i, path) in paths.iter().enumerate().cycle() {
                let candidate = path.clone();
                let result = cx
                    .background_spawn(async move {
                        if !candidate.symlink_metadata().is_ok_and(|m| m.is_file()) {
                            return Err("Draft no longer available".to_owned());
                        }
                        notum_assets::source(&candidate).map_err(|e| e.to_string())
                    })
                    .await;
                let text = match result {
                    Ok(text) => text,
                    Err(error) => {
                        let _ = this.update(cx, |app, cx| {
                            app.error = Some(error);
                            cx.notify();
                        });
                        return;
                    }
                };
                let title = format!("Recover draft {} of {}?", i + 1, paths.len());
                let excerpt: String = text.chars().take(140).collect();
                let detail = format!(
                    "{}\n\n{excerpt}\n\nOpening a copy leaves the checkpoint and original on disk.",
                    path.file_name().unwrap().to_string_lossy(),
                );
                let Ok(choice) = this.update_in(cx, |_, w, cx| {
                    let mut buttons = vec![
                        PromptButton::ok("Open copy"),
                        PromptButton::new("Show folder"),
                    ];
                    if paths.len() > 1 {
                        buttons.push(PromptButton::new("Next"));
                    }
                    buttons.push(PromptButton::cancel("Cancel"));
                    w.prompt(PromptLevel::Info, &title, Some(&detail), &buttons, cx)
                }) else {
                    return;
                };
                match choice.await {
                    Ok(0) => {
                        let _ = this.update(cx, |_, cx| {
                            cx.emit(TabRequest::Recovered(path.clone(), text))
                        });
                        return;
                    }
                    Ok(1) => {
                        let _ = this.update(cx, |_, cx| cx.reveal_path(&folder));
                        return;
                    }
                    Ok(2) if paths.len() > 1 => continue,
                    _ => return,
                }
            }
        })
        .detach();
    }
}

// Write and sync the proposed revision before touching an existing source.
// A new path, including Save As, must still be vacant at publication time.
const CONFLICT: &str = "File changed on disk. Use Save As to keep your work.";

fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

pub(super) fn save(path: &Path, expected: Option<&str>, text: &str) -> Result<(), String> {
    let folder = parent(path);
    if let Some(base) = expected {
        check_base(path, base)?;
    }
    let staged = stage(folder, text).map_err(|e| e.to_string())?;
    if let Some(base) = expected {
        replace(staged, path, base, text)?;
    } else {
        staged.persist_noclobber(path).map_err(|e| {
            if e.error.kind() == io::ErrorKind::AlreadyExists {
                "That file already exists. Choose a new name.".to_owned()
            } else {
                e.to_string()
            }
        })?;
    }
    #[cfg(unix)]
    File::open(folder)
        .and_then(|dir| dir.sync_all())
        .map_err(|e| format!("Could not confirm the save. {e}"))?;
    Ok(())
}

fn check_base(path: &Path, base: &str) -> Result<(), String> {
    if !path.symlink_metadata().is_ok_and(|m| m.is_file())
        || !notum_assets::source(path).is_ok_and(|bytes| bytes == base)
    {
        return Err(CONFLICT.into());
    }
    Ok(())
}

// A final read followed by an overwriting rename leaves a race. Always keep
// the actual displaced entry until the exchange and both revisions check out.
fn replace(staged: NamedTempFile, path: &Path, base: &str, text: &str) -> Result<(), String> {
    let mut builder = tempfile::Builder::new();
    builder.prefix(".notum-save-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let reserve = builder
        .tempdir_in(parent(path))
        .map_err(|e| e.to_string())?;
    let prior = reserve.path().join(path.file_name().unwrap());
    check_base(path, base)?;
    let permissions = path.metadata().map_err(|e| e.to_string())?.permissions();
    if permissions.readonly() {
        return Err("Read-only file. Use Save As to keep your work.".into());
    }
    staged
        .as_file()
        .set_permissions(permissions)
        .map_err(|e| e.to_string())?;

    // Never let a TempDir destructor delete a displaced external edit.
    let directory = reserve.keep();
    let result = commit(staged, path, &prior, base)
        .and_then(|()| check_base(path, text))
        .and_then(|()| check_base(&prior, base));
    if let Err(error) = result {
        if prior.try_exists().unwrap_or(true) {
            return Err(format!(
                "{error} A separate copy remains at {}.",
                prior.display()
            ));
        }
        let _ = fs::remove_dir(directory);
        return Err(error);
    }
    fs::remove_file(&prior)
        .map_err(|e| format!("Previous version kept at {}. {e}", prior.display()))?;
    let _ = fs::remove_dir(directory);
    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn commit(staged: NamedTempFile, path: &Path, prior: &Path, base: &str) -> Result<(), String> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    use std::os::unix::fs::MetadataExt;

    let handle = staged.persist_noclobber(prior).map_err(|e| e.to_string())?;
    let swap = || renameat_with(CWD, path, CWD, prior, RenameFlags::EXCHANGE);
    swap().map_err(|e| format!("Cannot exchange files safely. Use Save As. {e}"))?;
    if check_base(prior, base).is_err() {
        // Restore the raced edit only if our own inode is still installed.
        // If someone else intervenes even during rollback, both names survive.
        if let Ok(ours) = handle.metadata()
            && let Ok(now) = path.symlink_metadata()
            && ours.dev() == now.dev()
            && ours.ino() == now.ino()
        {
            let _ = swap();
        }
        return Err(CONFLICT.into());
    }
    Ok(())
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn commit(staged: NamedTempFile, path: &Path, prior: &Path, base: &str) -> Result<(), String> {
    claim_and_install(staged, path, prior, base)
}

// Where exchange is unavailable, reserve the old entry first. Neither
// publication nor rollback may replace a third writer's new destination.
#[cfg(any(test, not(any(target_os = "linux", target_os = "macos"))))]
fn claim_and_install(
    staged: NamedTempFile,
    path: &Path,
    prior: &Path,
    base: &str,
) -> Result<(), String> {
    fs::rename(path, prior).map_err(|e| format!("{CONFLICT} {e}"))?;
    let result = check_base(prior, base).and_then(|()| {
        staged
            .persist_noclobber(path)
            .map(|_| ())
            .map_err(|e| format!("{CONFLICT} {e}"))
    });
    if result.is_err() && fs::hard_link(prior, path).is_ok() {
        let _ = fs::remove_file(prior);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::{
        Draft, Path, available, claim_and_install, commit, fs, private_folder, publish, replace,
        save, stage,
    };
    fn temp() -> tempfile::TempDir {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build");
        fs::create_dir_all(&root).unwrap();
        tempfile::tempdir_in(root).unwrap()
    }

    #[test]
    fn last_durable_drafts_survive_a_restart_but_live_tabs_are_private() {
        let root = temp();
        let folder = root.path().join("Recovery");
        let source = root.path().join("ideas.md");
        fs::write(&source, "original").unwrap();
        let mut one = Draft::default();
        let mut two = Draft::default();
        let first = one.next();
        publish(&one.slot, first, &folder, &source, "first").unwrap();
        let latest = one.next();
        publish(&one.slot, latest, &folder, &source, "reader’s copy").unwrap();
        publish(&one.slot, first, &folder, &source, "stale task").unwrap();
        let other = two.next();
        publish(&two.slot, other, &folder, &source, "editor’s copy").unwrap();
        assert!(available(&folder).unwrap().is_empty());
        // An interrupted write does not publish a partial file.
        fs::write(folder.join(".tmp-partial"), "partial").unwrap();
        drop(one);
        let drafts = available(&folder).unwrap();
        assert_eq!(drafts.len(), 1);
        assert_eq!(drafts[0].extension().unwrap(), "md");
        assert_eq!(notum_assets::source(&drafts[0]).unwrap(), "reader’s copy");
        drop(two);
        let both = available(&folder).unwrap();
        assert_eq!(both.len(), 2);
        assert!(
            both.iter()
                .any(|p| notum_assets::source(p).unwrap() == "editor’s copy")
        );
        assert_eq!(notum_assets::source(&source).unwrap(), "original");
    }

    #[test]
    fn restart_after_interrupted_checkpoint() {
        const CHILD: &str = "NOTUM_RECOVERY_CHECK_CHILD";
        const REVISION: &str = "Revision two · café 🧭\n@equation {";
        if std::env::var_os(CHILD).is_some() {
            let folder = Path::new("Recovery");
            let source = Path::new("article.notum");
            let mut draft = Draft::default();
            for text in ["Revision one", REVISION] {
                let generation = draft.next();
                publish(&draft.slot, generation, folder, source, text).unwrap();
            }
            let _in_flight = stage(folder, "unfinished third revision").unwrap();
            assert!(available(folder).unwrap().is_empty());
            // Bypass Drop on both the live draft and the uncommitted file.
            // The next process must recover the last durable revision alone.
            std::process::exit(73);
        }

        let root = temp();
        let source = root.path().join("article.notum");
        fs::write(&source, "last confirmed save").unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .current_dir(root.path())
            .env(CHILD, "1")
            .args([
                "--exact",
                "recovery::tests::restart_after_interrupted_checkpoint",
            ])
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(73));
        let drafts = available(&root.path().join("Recovery")).unwrap();
        assert_eq!(drafts.len(), 1);
        assert_eq!(notum_assets::source(&drafts[0]).unwrap(), REVISION);
        assert_eq!(
            notum_assets::source(&source).unwrap(),
            "last confirmed save"
        );
        save(&source, Some("last confirmed save"), REVISION).unwrap();
        assert_eq!(notum_assets::source(&source).unwrap(), REVISION);
    }

    #[test]
    fn discard_invalidates_inflight_writes_and_preserves_another_tab() {
        let root = temp();
        let folder = root.path().join("Recovery");
        let name = Path::new("Untitled.notum");
        let mut deleted = Draft::default();
        let mut retained = Draft::default();
        let n = deleted.next();
        publish(&deleted.slot, n, &folder, name, "discarded").unwrap();
        let m = retained.next();
        publish(&retained.slot, m, &folder, name, "incomplete @equation {").unwrap();
        deleted.discard();
        publish(&deleted.slot, n, &folder, name, "late").unwrap();
        drop(deleted);
        drop(retained);
        let paths = available(&folder).unwrap();
        assert_eq!(paths.len(), 1);
        assert_eq!(
            notum_assets::source(&paths[0]).unwrap(),
            "incomplete @equation {"
        );
    }

    #[test]
    fn unsuccessful_checkpoint_keeps_the_previous_revision() {
        let root = temp();
        let folder = root.path().join("Recovery");
        let name = Path::new("draft.notum");
        let mut draft = Draft::default();
        let n = draft.next();
        publish(&draft.slot, n, &folder, name, "durable").unwrap();
        let next = draft.next();
        let file = root.path().join("occupied");
        fs::write(&file, "").unwrap();
        assert!(publish(&draft.slot, next, &file, name, "failed").is_err());
        drop(draft);
        let paths = available(&folder).unwrap();
        assert_eq!(paths.len(), 1);
        assert_eq!(notum_assets::source(&paths[0]).unwrap(), "durable");
    }

    #[cfg(unix)]
    #[test]
    fn inherited_descriptor_does_not_hide_an_abandoned_draft() {
        let root = temp();
        let folder = root.path().join("Recovery");
        let draft = Draft::default();
        publish(&draft.slot, 0, &folder, Path::new("paper.notum"), "draft").unwrap();
        // Model the duplicate descriptor a child holds between fork and exec.
        let inherited = {
            let slot = draft.slot.lock().unwrap();
            let (_, file) = slot.published.as_ref().unwrap();
            file.try_clone().unwrap()
        };
        assert!(available(&folder).unwrap().is_empty());
        drop(draft);
        let drafts = available(&folder).unwrap();
        assert_eq!(drafts.len(), 1);
        assert_eq!(notum_assets::source(&drafts[0]).unwrap(), "draft");
        drop(inherited);
    }

    #[test]
    fn disk_edit_after_staging_is_restored_without_losing_the_draft() {
        let root = temp();
        let path = root.path().join("paper.notum");
        save(&path, None, "initial").unwrap();
        save(&path, Some("initial"), "saved").unwrap();
        let staged = stage(root.path(), "proposed").unwrap();
        let folder = root.path().join("Recovery");
        let draft = Draft::default();
        publish(&draft.slot, 0, &folder, &path, "proposed").unwrap();
        fs::write(&path, "external").unwrap();
        let err = replace(staged, &path, "saved", "proposed").unwrap_err();
        assert!(err.contains("Save As"), "{err}");
        assert_eq!(notum_assets::source(&path).unwrap(), "external");
        assert!(save(&path, None, "new tab").is_err());
        assert_eq!(notum_assets::source(&path).unwrap(), "external");
        drop(draft);
        let drafts = available(&folder).unwrap();
        assert_eq!(drafts.len(), 1);
        assert_eq!(notum_assets::source(&drafts[0]).unwrap(), "proposed");
    }

    #[test]
    fn a_racing_edit_between_final_check_and_commit_survives() {
        for install in [commit, claim_and_install] {
            let root = temp();
            let path = root.path().join("paper.notum");
            let prior = root.path().join("prior.notum");
            let staged = stage(root.path(), "unsaved").unwrap();
            fs::write(&path, "new writer").unwrap();
            assert!(install(staged, &path, &prior, "base").is_err());
            assert_eq!(notum_assets::source(&path).unwrap(), "new writer");
            if prior.exists() {
                assert_eq!(notum_assets::source(&prior).unwrap(), "unsaved");
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn symlink_targets_and_public_draft_folders_are_refused() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let root = temp();
        let source = root.path().join("file.notum");
        let link = root.path().join("alias.notum");
        fs::write(&source, "actual").unwrap();
        symlink(&source, &link).unwrap();
        assert!(save(&link, Some("actual"), "changed").is_err());
        assert_eq!(notum_assets::source(&source).unwrap(), "actual");
        let folder = root.path().join("Recovery");
        private_folder(&folder).unwrap();
        assert_eq!(folder.metadata().unwrap().permissions().mode() & 0o077, 0);
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(private_folder(&folder).is_err());
    }
}
