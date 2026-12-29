//! Follow the path, including when another editor replaces the file by rename.
use super::*;
use std::{fs, time::SystemTime};

const INTERVAL: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    modified: SystemTime,
    len: u64,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
}

fn stamp(path: &Path) -> Option<Stamp> {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    let m = fs::metadata(path).ok()?;
    Some(Stamp {
        modified: m.modified().ok()?,
        len: m.len(),
        #[cfg(unix)]
        identity: (m.dev(), m.ino(), m.ctime(), m.ctime_nsec()),
    })
}

fn read_changed(path: &Path, previous: Option<Stamp>) -> Option<(Stamp, String)> {
    let before = stamp(path)?;
    if Some(before) == previous {
        return None;
    }
    let text = notum_assets::source(path).ok()?;
    // Retry a missing, unreadable or concurrently rewritten file next time.
    (stamp(path)? == before).then_some((before, text))
}

impl Workspace {
    /// The tab owns the task. Closing it or saving under a new name cancels
    /// any pending read, including one that has already left the UI thread.
    pub(super) fn watch_source(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.path.clone() else {
            return;
        };
        self.disk_watch = Some(cx.spawn_in(window, async move |this, cx| {
            let mut seen = None;
            loop {
                cx.background_executor().timer(INTERVAL).await;
                let Ok(request) = this.read_with(cx, |app, _| {
                    (!app.dirty && !app.writing).then_some(app.revision)
                }) else {
                    break;
                };
                let Some(revision) = request else { continue };
                let file = path.clone();
                let Some((stamp, text)) = cx
                    .background_spawn(async move { read_changed(&file, seen) })
                    .await
                else {
                    continue;
                };
                let Ok(accepted) = this.update_in(cx, |app, window, cx| {
                    // A keystroke or save can race the read. Also check the
                    // actual buffer in case its Change event is still queued.
                    if app.revision != revision
                        || app.dirty
                        || app.writing
                        || app.path.as_ref() != Some(&path)
                        || app.editor.read(cx).text() != app.saved.as_str()
                    {
                        return false;
                    }
                    if text != app.saved {
                        app.reload_source(text, window, cx);
                    }
                    true
                }) else {
                    break;
                };
                if accepted {
                    seen = Some(stamp);
                }
            }
        }));
    }

    fn reload_source(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.saved = text;
        self.preview_floor = self.revision + 1;
        self.snippets.clear_fields();
        self.editor.update(cx, |editor, cx| {
            let selections = editor.selections();
            let scroll = editor.scroll_offset();
            editor.set_value(self.saved.clone(), window, cx);
            editor.set_selections(selections, cx);
            editor.set_scroll_offset(scroll, cx);
            // set_value resets undo history silently. Run the normal edit
            // pipeline once with the new disk baseline already installed.
            cx.emit(InputEvent::Change);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{fs, read_changed};

    #[test]
    fn skips_unchanged_files_and_follows_replacements() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sample.notum");
        fs::write(&path, "First").unwrap();
        let (seen, text) = read_changed(&path, None).unwrap();
        assert_eq!(text, "First");
        assert!(read_changed(&path, Some(seen)).is_none());
        let temp = dir.path().join("next");
        fs::write(&temp, "Second").unwrap();
        fs::rename(temp, &path).unwrap();
        assert_eq!(read_changed(&path, Some(seen)).unwrap().1, "Second");
    }

    #[test]
    fn retries_after_missing_or_invalid_source() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sample.md");
        assert!(read_changed(&path, None).is_none());
        fs::write(&path, [0xff]).unwrap();
        assert!(read_changed(&path, None).is_none());
        fs::write(&path, "# Café").unwrap();
        assert_eq!(read_changed(&path, None).unwrap().1, "# Café");
    }
}
