//! Enumerate one level per request on GPUI's background executor. Only
//! expanded folders retain reads. A collapsed branch cancels its children.
use super::*;
use gpui_kit::component::tooltip::Tooltip;
use std::{borrow::Cow, collections::HashMap, fs, io};

#[derive(Debug)]
struct Entry {
    path: PathBuf,
    depth: usize,
    folder: bool,
    expanded: bool,
}

fn name(path: &Path) -> Cow<'_, str> {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
}

fn path_tip(path: &Path) -> impl Fn(&mut Window, &mut App) -> AnyView + use<> {
    let full = path.display().to_string();
    move |window, cx| Tooltip::new(full.clone()).build(window, cx)
}

fn entries(path: &Path, depth: usize) -> io::Result<Vec<Entry>> {
    let mut children = Vec::new();
    for item in fs::read_dir(path)? {
        let item = item?;
        if item.file_name().as_encoded_bytes().starts_with(b".") {
            continue;
        }
        let kind = item.file_type()?;
        let path = item.path();
        if kind.is_dir() || (kind.is_file() && notum_assets::SourceKind::for_path(&path).is_some())
        {
            children.push(Entry {
                path,
                depth,
                folder: kind.is_dir(),
                expanded: false,
            });
        }
    }
    children.sort_by_cached_key(|entry| (!entry.folder, name(&entry.path).to_lowercase()));
    Ok(children)
}

#[derive(Default)]
pub(super) struct Explorer {
    root: PathBuf,
    document: Option<PathBuf>,
    active: Option<PathBuf>,
    rows: Vec<Entry>,
    scroll: UniformListScrollHandle,
    pending: HashMap<PathBuf, Task<()>>,
    error: Option<String>,
}

impl Explorer {
    // Scans report back to the workspace that started them. Resume any
    // pending reads on the newly selected tab without losing expanded rows.
    pub(super) fn reattach(&mut self, cx: &mut Context<Workspace>) {
        for path in std::mem::take(&mut self.pending).into_keys() {
            let depth = self
                .rows
                .iter()
                .find(|e| e.path == path)
                .map_or(0, |e| e.depth + 1);
            self.scan(path, depth, cx);
        }
    }

    fn sync(&mut self, document: Option<&Path>, cx: &mut Context<Workspace>) {
        if self.root.as_os_str().is_empty() || self.document.as_deref() != document {
            self.document = document.map(Path::to_owned);
            self.active = document.map(|p| std::path::absolute(p).unwrap_or_else(|_| p.to_owned()));
            if self.root.as_os_str().is_empty()
                || self
                    .active
                    .as_ref()
                    .is_some_and(|p| !p.starts_with(&self.root))
            {
                let root = self
                    .active
                    .as_deref()
                    .and_then(Path::parent)
                    .map(Path::to_owned)
                    .unwrap_or_else(|| {
                        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
                    });
                self.set_root(root, cx);
            }
        }
    }

    fn set_root(&mut self, root: PathBuf, cx: &mut Context<Workspace>) {
        self.scroll = UniformListScrollHandle::new();
        self.root = root.clone();
        self.rows.clear();
        self.pending.clear();
        self.error = None;
        self.scan(root, 0, cx);
    }

    fn scan(&mut self, path: PathBuf, depth: usize, cx: &mut Context<Workspace>) {
        let key = path.clone();
        let task = cx.spawn(async move |this, cx| {
            let input = path.clone();
            let result = cx
                .background_spawn(async move { entries(&input, depth) })
                .await;
            let _ = this.update(cx, |this, cx| {
                let explorer = &mut this.sidebar.explorer;
                explorer.pending.remove(&path);
                match result {
                    Ok(items) => explorer.insert(&path, items),
                    Err(error) => explorer.error = Some(format!("{} · {error}", name(&path))),
                }
                cx.notify();
            });
        });
        self.pending.insert(key, task);
    }

    fn insert(&mut self, path: &Path, entries: Vec<Entry>) {
        if self.root == path {
            self.rows = entries;
        } else if let Some(parent) = self.rows.iter().position(|e| e.expanded && e.path == path) {
            self.rows.splice(parent + 1..parent + 1, entries);
        }
    }

    fn collapse(&mut self, index: usize) {
        let row = &mut self.rows[index];
        row.expanded = false;
        let depth = row.depth;
        self.pending.retain(|p, _| !p.starts_with(&row.path));
        let n = self.rows[index + 1..]
            .iter()
            .take_while(|e| e.depth > depth)
            .count();
        self.rows.drain(index + 1..index + 1 + n);
    }
}

impl Workspace {
    pub(crate) fn open_folder(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.sidebar.explorer.set_root(path, cx);
        cx.notify();
    }

    // Resolve the same row geometry used by the native desktop smoke check.
    pub(crate) fn explorer_point(&self, filename: &str) -> Option<Point<Pixels>> {
        let explorer = &self.sidebar.explorer;
        let index = explorer
            .rows
            .iter()
            .position(|row| name(&row.path) == filename)?;
        let state = explorer.scroll.0.borrow();
        let bounds = state.base_handle.bounds();
        let y = bounds.top()
            + state.base_handle.offset().y
            + state.last_item_size?.contents.height / explorer.rows.len() as f32
                * (index as f32 + 0.5);
        let p = point(bounds.center().x, y);
        bounds.contains(&p).then_some(p)
    }

    fn choose_folder(&mut self, cx: &mut Context<Self>) {
        let selection = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Open folder".into()),
        });
        cx.spawn(async move |this, cx| {
            let result = selection.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(Ok(Some(paths))) if !paths.is_empty() => {
                        this.open_folder(paths[0].clone(), cx)
                    }
                    Ok(Err(e)) => this.sidebar.explorer.error = Some(e.to_string()),
                    _ => return,
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn entry_row(&self, index: usize, cx: &Context<Self>) -> AnyElement {
        let explorer = &self.sidebar.explorer;
        let entry = &explorer.rows[index];
        let path = entry.path.clone();
        let active = explorer.active.as_ref() == Some(&path);
        let icon = match (entry.folder, entry.expanded) {
            (false, _) => IconName::FileText,
            (_, true) => IconName::FolderOpen,
            _ => IconName::Folder,
        };
        row(("file", index), active)
            .tooltip(path_tip(&path))
            .pl(px(5. + 13. * entry.depth.min(9) as f32))
            .child(div().w(px(11.)).when(entry.folder, |el| {
                el.child(
                    Icon::new(if entry.expanded {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .xsmall(),
                )
            }))
            .child(Icon::new(icon).small())
            .child(div().flex_1().truncate().child(name(&path).into_owned()))
            .on_click(cx.listener(move |this, _, _, cx| {
                let explorer = &mut this.sidebar.explorer;
                // Another async read can insert rows above the clicked file.
                let Some(index) = explorer.rows.iter().position(|entry| entry.path == path) else {
                    return;
                };
                let entry = &mut explorer.rows[index];
                if !entry.folder {
                    if explorer.active.as_ref() != Some(&path) {
                        this.open_path(path.clone(), cx);
                    }
                    return;
                }
                if entry.expanded {
                    explorer.collapse(index);
                } else {
                    entry.expanded = true;
                    let depth = entry.depth + 1;
                    explorer.scan(path.clone(), depth, cx);
                }
                cx.notify();
            }))
            .into_any_element()
    }

    pub(super) fn explorer_panel(&mut self, cx: &mut Context<Self>) -> AnyElement {
        self.sidebar.explorer.sync(self.path.as_deref(), cx);
        let explorer = &self.sidebar.explorer;
        let label = |title: &'static str| {
            div()
                .pl_2()
                .py_1()
                .text_xs()
                .text_color(rgb(SUBTLE))
                .child(title)
        };
        let header = div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .pl_2()
            .text_sm()
            .text_color(rgb(SUBTLE))
            .child(
                div()
                    .id("root-path")
                    .tooltip(path_tip(&explorer.root))
                    .flex_1()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .child(name(&explorer.root).into_owned()),
            )
            .child(
                Button::new("choose-folder")
                    .small()
                    .ghost()
                    .icon(IconName::FolderOpen)
                    .tooltip("Open folder")
                    .on_click(cx.listener(|this, _, _, cx| this.choose_folder(cx))),
            )
            .child(
                Button::new("refresh-files")
                    .small()
                    .ghost()
                    .icon(IconName::RefreshCw)
                    .tooltip("Refresh files")
                    .on_click(cx.listener(|this, _, _, cx| {
                        let explorer = &mut this.sidebar.explorer;
                        explorer.set_root(explorer.root.clone(), cx);
                        cx.notify();
                    })),
            );
        let recent = self
            .recent
            .iter()
            .filter(|p| Some(*p) != self.path.as_ref())
            .take(4)
            .cloned()
            .collect::<Vec<_>>();
        let shortcuts = div()
            .id("shortcuts")
            .overflow_y_scroll()
            .max_h(relative(0.45))
            .border_t_1()
            .border_color(rgb(RULE))
            .pt_2()
            .when(!recent.is_empty(), |el| el.child(label("Recent")))
            .children(recent.into_iter().enumerate().map(|(index, path)| {
                row(("recent", index), false)
                    .tooltip(path_tip(&path))
                    .child(Icon::new(IconName::FileText).small())
                    .child(div().flex_1().truncate().child(name(&path).into_owned()))
                    .on_click(cx.listener(move |this, _, _, cx| this.open_path(path.clone(), cx)))
            }))
            .child(label("Examples"))
            .children(
                ["kitchen-sync.notum", "fold.notum", "graphics.notum"]
                    .into_iter()
                    .enumerate()
                    .map(|(index, label)| {
                        row(
                            ("example", index),
                            self.path.is_none() && self.name() == label,
                        )
                        .child(Icon::new(IconName::FileText).small())
                        .child(label)
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.open_template(3 + index, cx)),
                        )
                    }),
            );
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_1()
            .child(header)
            .when_some(explorer.error.clone(), |el, error| {
                el.child(div().p_2().text_xs().text_color(rgb(0xa72e42)).child(error))
            })
            .when(explorer.rows.is_empty() && explorer.error.is_none(), |el| {
                el.child(label(if explorer.pending.is_empty() {
                    "No folders or Notum files here."
                } else {
                    "Reading folder…"
                }))
            })
            .child(
                uniform_list(
                    "files",
                    explorer.rows.len(),
                    cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                        range
                            .filter(|&i| i < this.sidebar.explorer.rows.len())
                            .map(|i| this.entry_row(i, cx))
                            .collect()
                    }),
                )
                .track_scroll(&explorer.scroll)
                .w_full()
                .min_h_0()
                .flex_1(),
            )
            .child(shortcuts)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Entry, Explorer, Path};
    #[test]
    fn directory_entries_are_sorted_and_restricted_to_notum_files_and_folders() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../build")
            .join(format!("editor-explorer-{}", std::process::id()));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::create_dir(&path).unwrap();
        for folder in ["Zeta", ".hidden", "alpha"] {
            std::fs::create_dir(path.join(folder)).unwrap();
        }
        for file in [
            "note.txt",
            "Book.notum",
            "apple.notum",
            ".draft.notum",
            "Guide.md",
            "notes.markdown",
        ] {
            std::fs::write(path.join(file), []).unwrap();
        }
        let rows = super::entries(&path, 2).unwrap();
        std::fs::remove_dir_all(path).unwrap();
        assert_eq!(
            rows.iter()
                .map(|entry| super::name(&entry.path))
                .collect::<Vec<_>>(),
            [
                "alpha",
                "Zeta",
                "apple.notum",
                "Book.notum",
                "Guide.md",
                "notes.markdown"
            ]
        );
        assert!(rows.iter().all(|entry| entry.depth == 2 && !entry.expanded));
    }
    #[test]
    fn collapses_only_descendants_and_ignores_late_reads() {
        let row = |p: &str, d| Entry {
            path: p.into(),
            depth: d,
            folder: true,
            expanded: true,
        };
        let mut explorer = Explorer {
            root: "root".into(),
            rows: vec![row("root/a", 0), row("root/b", 0)],
            ..Default::default()
        };
        explorer.insert(
            Path::new("root/a"),
            vec![row("root/a/c", 1), row("root/a/c/d", 2)],
        );
        assert_eq!(explorer.rows.len(), 4);
        explorer.collapse(0);
        explorer.insert(Path::new("root/a"), vec![row("root/a/c", 1)]);
        assert_eq!(explorer.rows.len(), 2);
        assert_eq!(explorer.rows[1].path, Path::new("root/b"));
    }
}
