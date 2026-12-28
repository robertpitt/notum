//! App-private checkpoints, independent of the user's Save operation and SAF grants.
//! The window only snapshots references to immutable strings. One worker serializes
//! the latest state, so a slow disk cannot queue up old manuscripts.
use crate::{host, workspace::Workspace};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, BufWriter, Read, Write},
    path::Path,
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};

const LIMIT: u64 = 128 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct Checkpoint {
    version: u8,
    workspace: Workspace,
}

fn read(path: &Path) -> io::Result<Workspace> {
    let mut bytes = Vec::new();
    File::open(path)?.take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err(io::Error::other("Recovery file exceeds the size limit"));
    }
    let Checkpoint {
        version,
        mut workspace,
    } = serde_json::from_slice(&bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    let mut seen = HashSet::new();
    if version != 1
        || workspace.active >= workspace.tabs.len()
        || !(0.4..=0.6).contains(&workspace.split_ratio)
        || workspace.next_id >= i64::MAX / 2
        || workspace.tabs.iter().any(|t| {
            t.id <= 0
                || t.id >= workspace.next_id
                || !seen.insert(t.id)
                || t.transfer
                    .as_deref()
                    .is_some_and(|key| !crate::transfer::is_transfer(key))
                || !t.source.is_char_boundary(t.cursor)
                || t.view.is_some_and(|v| v.iter().any(|n| !n.is_finite()))
        })
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid workspace checkpoint",
        ));
    }
    for tab in &mut workspace.tabs {
        if !tab.dirty() {
            tab.saved = tab.source.clone();
        }
    }
    Ok(workspace)
}

fn write(root: &Path, workspace: Workspace) -> io::Result<()> {
    let path = root.join("workspace.json");
    let temp = root.join("workspace.tmp");
    let mut file = BufWriter::new(File::create(&temp)?);
    serde_json::to_writer(
        &mut file,
        &Checkpoint {
            version: 1,
            workspace,
        },
    )?;
    file.flush()?;
    if file.get_ref().metadata()?.len() > LIMIT {
        fs::remove_file(temp)?;
        return Err(io::Error::other(
            "Workspace exceeds the 128 MiB recovery limit",
        ));
    }
    file.get_ref().sync_all()?;
    fs::rename(temp, path)?;
    File::open(root)?.sync_all()
}

struct Pending {
    workspace: Workspace,
    first: Instant,
    due: Instant,
}

#[derive(Default)]
struct Writer {
    pending: Mutex<Option<Pending>>,
    ready: Condvar,
}

impl Writer {
    fn take(&self) -> Workspace {
        let mut state = self.pending.lock().unwrap();
        loop {
            if let Some(pending) = &*state {
                let delay = pending.due.saturating_duration_since(Instant::now());
                if delay.is_zero() {
                    return state.take().unwrap().workspace;
                }
                state = self.ready.wait_timeout(state, delay).unwrap().0;
            } else {
                state = self.ready.wait(state).unwrap();
            }
        }
    }
}

pub struct Recovery(Option<Arc<Writer>>);

impl Recovery {
    pub fn start() -> (Self, Workspace, Option<String>) {
        let Some(root) = host::recovery_path() else {
            return (Self(None), Workspace::new(), None);
        };
        let mut message = None;
        let path = root.join("workspace.json");
        let workspace = match read(&path) {
            Ok(docs) => {
                #[cfg(target_os = "android")]
                crate::bridge::retain(&docs.tabs.iter().map(|t| t.id).collect::<Vec<_>>());
                if docs.dirty() {
                    message = Some("Recovered unsaved changes".into());
                }
                docs
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                #[cfg(target_os = "android")]
                crate::bridge::retain(&[]);
                Workspace::new()
            }
            Err(e) => {
                // Preserve the unreadable checkpoint for recovery. Never replace
                // a file that failed to open because of a transient I/O error.
                let broken = root.join(format!("workspace-{}.json", std::process::id()));
                if e.kind() != io::ErrorKind::InvalidData
                    && e.kind() != io::ErrorKind::UnexpectedEof
                    || fs::rename(path, broken).is_err()
                {
                    return (
                        Self(None),
                        Workspace::new(),
                        Some(format!("Recovery unavailable. Save your work. {e}")),
                    );
                }
                message = Some("Could not restore the last session".into());
                #[cfg(target_os = "android")]
                crate::bridge::retain(&[]);
                Workspace::new()
            }
        };
        let writer = Arc::new(Writer::default());
        let worker = writer.clone();
        let mut previous = crate::transfer::retained(&workspace);
        let started = std::thread::Builder::new()
            .name("drafts".into())
            .spawn(move || {
                loop {
                    let next = worker.take();
                    let current = crate::transfer::retained(&next);
                    if let Err(error) = write(&root, next) {
                        #[cfg(target_os = "android")]
                        host::send(
                            0,
                            host::Event::RecoveryError(format!("Draft backup failed. {error}")),
                        );
                        #[cfg(not(target_os = "android"))]
                        eprintln!("{error}");
                    } else {
                        crate::transfer::retire(&root, &previous, &current);
                        previous = current;
                    }
                }
            });
        if started.is_err() {
            return (
                Self(None),
                workspace,
                Some("Draft backup unavailable".into()),
            );
        }
        (Self(Some(writer)), workspace, message)
    }

    pub fn queue(&self, docs: &Workspace, immediate: bool) {
        let Some(writer) = &self.0 else { return };
        let now = Instant::now();
        let mut state = writer.pending.lock().unwrap();
        let first = state.as_ref().map_or(now, |p| p.first);
        let due = if immediate || state.as_ref().is_some_and(|p| p.due <= now) {
            now
        } else {
            (now + Duration::from_millis(350)).min(first + Duration::from_secs(2))
        };
        *state = Some(Pending {
            workspace: docs.clone(),
            first,
            due,
        });
        writer.ready.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restores_drafts_baselines_and_positions_after_interrupted_write() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("recovery-test-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let mut docs = Workspace::new();
        docs.open(
            "content://a".into(),
            "draft.notum".into(),
            "original".into(),
        );
        let doc = docs.current_mut();
        doc.source = Arc::new("Δ🙂".into());
        doc.cursor = 2;
        doc.mode = notem_ui::Mode::Split;
        doc.view = Some([0.42, 2., 0.65]);
        let id = doc.id;
        write(&root, docs).unwrap();
        fs::write(root.join("workspace.tmp"), b"{").unwrap();
        let mut docs = read(&root.join("workspace.json")).unwrap();
        let doc = docs.current();
        assert_eq!(doc.id, id);
        assert_eq!(doc.mode, notem_ui::Mode::Split);
        assert_eq!(doc.view, Some([0.42, 2., 0.65]));
        assert_eq!(doc.cursor, 2);
        assert_eq!(doc.source.as_str(), "Δ🙂");
        assert_eq!(doc.saved.as_str(), "original");
        assert!(docs.dirty());
        assert_eq!(docs.tabs.len(), 2);
        docs.current_mut().cursor = 1;
        write(&root, docs).unwrap();
        assert!(read(&root.join("workspace.json")).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
