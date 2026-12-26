use super::*;
#[cfg(not(target_family = "wasm"))]
use std::fs;

// Most edits change the length, so the full comparison is rarely needed.
fn differs(text: &Rope, saved: &str) -> bool {
    text.len() != saved.len() || *text != *saved
}

#[cfg(not(target_family = "wasm"))]
fn save_file(
    mut path: PathBuf,
    default_extension: &str,
    current: Option<PathBuf>,
    saved: String,
    text: Rope,
    other_tabs: &[PathBuf],
) -> Result<(PathBuf, String), String> {
    if path.extension().is_none() {
        path.set_extension(default_extension);
        if path.try_exists().map_err(|e| e.to_string())? {
            return Err("Choose the full filename to replace an existing file".into());
        }
    }
    if notum_assets::SourceKind::for_path(&path).is_none() {
        return Err("Choose a .notum, .md or .markdown filename".into());
    }
    if !other_tabs.is_empty() {
        let target = path.canonicalize().ok();
        if other_tabs.iter().any(|other| {
            *other == path
                || target
                    .as_ref()
                    .is_some_and(|target| other.canonicalize().as_ref().ok() == Some(target))
        }) {
            return Err("That file is open in another tab. Choose a different name.".into());
        }
    }
    if let Some(old) = current
        && (old == path
            || old
                .canonicalize()
                .is_ok_and(|p| Some(p) == path.canonicalize().ok()))
        && !notum_assets::source(&old).is_ok_and(|disk| disk == saved)
    {
        return Err("File changed on disk. Use Save As to keep your work.".into());
    }
    let text = text.to_string();
    if text.len() > notum_assets::MAX_SOURCE {
        return Err("Source exceeds 16 MiB".into());
    }
    fs::write(&path, &text).map_err(|e| e.to_string())?;
    Ok((path, text))
}

impl Workspace {
    pub(super) fn open_template(&self, index: usize, cx: &mut Context<Self>) {
        cx.emit(TabRequest::New(index));
    }

    #[cfg(not(target_family = "wasm"))]
    pub(super) fn open_path(&self, path: PathBuf, cx: &mut Context<Self>) {
        cx.emit(TabRequest::Open(path));
    }

    #[cfg(not(target_family = "wasm"))]
    pub fn open(&mut self, cx: &mut Context<Self>) {
        let selection = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Open Notum document".into()),
        });
        cx.spawn(async move |this, cx| {
            let selection = selection.await;
            let _ = this.update(cx, |app, cx| match selection {
                Ok(Ok(Some(mut files))) if !files.is_empty() => app.open_path(files.remove(0), cx),
                Ok(Err(e)) => {
                    app.error = Some(e.to_string());
                    cx.notify();
                }
                _ => {}
            });
        })
        .detach();
    }

    /// Resolves to true once the text is on disk. Cancelling the file dialog
    /// or failing to write resolves to false.
    #[cfg(not(target_family = "wasm"))]
    pub fn save(
        &mut self,
        choose: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        if self.writing {
            return Task::ready(false);
        }
        let current = self.path.clone();
        let extension = self
            .source_path()
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("notum")
            .to_owned();
        let mut other_tabs = vec![];
        let pick = (choose || current.is_none()).then(|| {
            if let Some(tabs) = self.tabs.upgrade() {
                other_tabs = tabs
                    .read(cx)
                    .documents
                    .iter()
                    .filter(|doc| doc.entity_id() != cx.entity_id())
                    .filter_map(|doc| doc.read(cx).path.clone())
                    .collect();
            }
            let base = current
                .as_deref()
                .and_then(Path::parent)
                .unwrap_or(Path::new("."));
            cx.prompt_for_new_path(base, Some(&self.name()))
        });
        let saved = self.saved.clone();
        let text = self.editor.read(cx).text().clone();
        self.writing = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let path = match pick {
                Some(receiver) => match receiver.await {
                    Ok(result) => result.map_err(|e| e.to_string()),
                    Err(_) => Ok(None),
                },
                None => Ok(current.clone()),
            };
            let result = match path {
                Ok(Some(path)) => cx
                    .background_spawn(async move {
                        save_file(path, &extension, current, saved, text, &other_tabs)
                    })
                    .await
                    .map(Some),
                Ok(None) => Ok(None),
                Err(message) => Err(message),
            };
            this.update_in(cx, |this, window, cx| {
                this.writing = false;
                let written = matches!(result, Ok(Some(_)));
                match result {
                    Ok(Some((path, saved))) => {
                        preferences::remember(path.clone(), cx);
                        this.recent = preferences::recent(cx);
                        this.path = Some(path);
                        this.saved = saved;
                        this.update_dirty(window, cx);
                        this.error = None;
                        cx.emit(TabRequest::Saved);
                        this.revision += 1;
                        this.preview_floor = this.revision;
                        this.debounce = None;
                        this.submit(cx);
                    }
                    Ok(None) => {}
                    Err(message) => this.error = Some(message),
                }
                cx.notify();
                written
            })
            .unwrap_or(false)
        })
    }

    /// Undoing back to the text on disk leaves nothing to save.
    pub(super) fn update_dirty(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dirty = differs(self.editor.read(cx).text(), &self.saved);
        // Typing rarely changes the answer. Leave the native window alone.
        if std::mem::replace(&mut self.dirty, dirty) == dirty {
            return;
        }
        let elsewhere = self.tabs.upgrade().is_some_and(|tabs| {
            tabs.read(cx)
                .documents
                .iter()
                .any(|doc| doc.entity_id() != cx.entity_id() && doc.read(cx).dirty)
        });
        set_edited(window, dirty || elsewhere);
    }

    #[cfg(not(target_family = "wasm"))]
    pub(super) fn export(&mut self, ext: &'static str, cx: &mut Context<Self>) {
        if self.exporting || self.mapped_revision != Some(self.revision) || self.pages.is_empty() {
            self.error = Some("Wait for a valid preview before exporting".into());
            cx.notify();
            return;
        }
        let path = Some(self.source_path().to_owned());
        let base = path
            .as_deref()
            .and_then(Path::parent)
            .unwrap_or(Path::new("."))
            .to_owned();
        let name = Path::new(&self.name()).with_extension(ext);
        let pick = cx.prompt_for_new_path(&base, name.to_str());
        let Some(parsed) = self.parsed.clone() else {
            return;
        };
        let pages = self.pages.clone();
        let index = self.preview.read(cx).current_page().min(pages.len() - 1);
        self.exporting = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = match pick.await {
                Ok(Ok(Some(dest))) => {
                    cx.background_spawn(async move {
                        export_snapshot(dest, path, ext, parsed, base, pages, index)
                            .map(|_| true)
                            .map_err(|e| e.to_string())
                    })
                    .await
                }
                Ok(Err(e)) => Err(e.to_string()),
                _ => Ok(false),
            };
            let _ = this.update(cx, |app, cx| {
                app.exporting = false;
                match result {
                    Err(message) => app.error = Some(message),
                    Ok(true) => app.status = format!("{} exported", ext.to_uppercase()),
                    Ok(false) => {}
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(not(target_family = "wasm"))]
fn export_snapshot(
    mut dest: PathBuf,
    path: Option<PathBuf>,
    ext: &str,
    paper: Arc<notum_document::ParsedPaper>,
    base: PathBuf,
    pages: Vec<Arc<String>>,
    index: usize,
) -> notum_svg::Result<()> {
    if dest.extension().is_none() {
        dest.set_extension(ext);
        if dest.try_exists()? {
            return Err("Choose the complete filename to replace an existing export".into());
        }
    }
    if !dest
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
        || path.as_ref().is_some_and(|p| {
            p.canonicalize()
                .is_ok_and(|src| Some(src) == dest.canonicalize().ok())
        })
    {
        return Err(format!("Choose a separate .{ext} output file").into());
    }
    let bytes = export_bytes(ext, &pages, index, || notum_html::export(&paper, &base))?;
    fs::write(dest, bytes)?;
    Ok(())
}

pub(super) fn set_edited(window: &mut Window, dirty: bool) {
    window.set_window_edited(dirty);
    #[cfg(target_family = "wasm")]
    browser::unsaved(dirty);
}

// Native saves and browser downloads use identical page selection and encoders.
// Only HTML needs the logical paper.
pub(super) fn export_bytes<'a>(
    ext: &str,
    pages: &'a [Arc<String>],
    index: usize,
    html: impl FnOnce() -> notum_svg::Result<String>,
) -> notum_svg::Result<std::borrow::Cow<'a, [u8]>> {
    use std::borrow::Cow;
    Ok(match ext {
        "svg" => Cow::Borrowed(pages[index].as_bytes()),
        "png" => Cow::Owned(
            notum_svg::Document {
                pages: pages.to_vec(),
            }
            .preview(index + 1)?,
        ),
        "pdf" => Cow::Owned(notum_pdf::export_svg(
            &pages.iter().map(|p| p.as_str()).collect::<Vec<_>>(),
            &notum_svg::font_dir(),
        )?),
        "html" => Cow::Owned(html()?.into_bytes()),
        _ => return Err("Unknown export format".into()),
    })
}

#[cfg(test)]
mod tests {
    use super::{Arc, Path, Rope, differs, export_snapshot, fs, save_file};

    #[test]
    fn only_text_that_differs_from_disk_counts_as_unsaved() {
        assert!(!differs(&Rope::from("A café."), "A café."));
        assert!(differs(&Rope::from("A cafe."), "A café."));
        assert!(differs(&Rope::from("A cafés"), "A café."));
        assert!(!differs(&Rope::from(""), ""));
    }

    #[test]
    fn save_checks_external_changes_and_extension_conflicts() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build");
        fs::create_dir_all(&root).unwrap();
        let stem = root.join(format!("editor-save-{}", std::process::id()));
        let path = stem.with_extension("notum");
        assert!(!path.exists());
        let (saved_path, saved) = save_file(
            stem.clone(),
            "notum",
            None,
            String::new(),
            Rope::from("A café."),
            &[],
        )
        .unwrap();
        assert_eq!(path, saved_path);
        assert_eq!(notum_assets::source(&path).unwrap(), "A café.");
        assert!(
            save_file(
                path.clone(),
                "notum",
                None,
                String::new(),
                Rope::from("Other tab"),
                std::slice::from_ref(&path)
            )
            .is_err()
        );
        assert_eq!(notum_assets::source(&path).unwrap(), "A café.");
        fs::write(&path, "External edit").unwrap();
        assert!(
            save_file(
                path.clone(),
                "notum",
                Some(path.clone()),
                saved,
                Rope::from("New draft"),
                &[]
            )
            .is_err()
        );
        assert!(
            save_file(
                stem,
                "notum",
                None,
                String::new(),
                Rope::from("New draft"),
                &[]
            )
            .is_err()
        );
        assert_eq!(notum_assets::source(&path).unwrap(), "External edit");
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn new_markdown_tab_saves_and_exports_with_markdown_grammar() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build");
        fs::create_dir_all(&root).unwrap();
        let stem = root.join(format!("editor-markdown-{}", std::process::id()));
        let text = Rope::from("# Sample\n\n![Photo](unavailable.png)\n\n@pagebreak");
        let (path, _) =
            save_file(stem.clone(), "md", None, String::new(), text.clone(), &[]).unwrap();
        assert_eq!(path, stem.with_extension("md"));
        let out = stem.with_extension("html");
        export_snapshot(
            out.clone(),
            Some("untitled.md".into()),
            "html",
            notum_document::Revision::new(text.to_string(), notum_svg::SourceKind::Markdown)
                .resolve(&root)
                .unwrap()
                .1,
            root,
            vec![],
            0,
        )
        .unwrap();
        let html = fs::read_to_string(&out).unwrap();
        fs::remove_file(path).unwrap();
        fs::remove_file(out).unwrap();
        assert!(html.contains("Photo") && html.contains("@pagebreak"));
    }

    #[test]
    fn exports_selected_svg_and_png_full_pdf_and_logical_html() {
        let source = "First sheet.\n@pagebreak(A3)\nSecond sheet.\n@pagebreak(A4)\nThird sheet.";
        let pages: Vec<_> = notum_svg::Document::from_source(source, Path::new("."))
            .unwrap()
            .pages
            .into_iter()
            .map(Arc::new)
            .collect();
        assert_eq!(pages.len(), 3);
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build");
        fs::create_dir_all(&root).unwrap();
        for ext in ["svg", "png", "pdf", "html"] {
            let path = root.join(format!("editor-output-{}.{ext}", std::process::id()));
            assert!(!path.exists());
            export_snapshot(
                path.clone(),
                None,
                ext,
                notum_document::Revision::new(source.into(), notum_svg::SourceKind::Notum)
                    .parse()
                    .clone()
                    .unwrap(),
                ".".into(),
                pages.clone(),
                1,
            )
            .unwrap();
            let output = fs::read(&path).unwrap();
            fs::remove_file(path).unwrap();
            match ext {
                "svg" => assert_eq!(output, pages[1].as_bytes()),
                "png" => {
                    assert!(output.starts_with(b"\x89PNG\r\n\x1a\n"));
                    assert_eq!(&output[16..20], &1123_u32.to_be_bytes());
                    assert_eq!(&output[20..24], &1587_u32.to_be_bytes());
                }
                "pdf" => {
                    assert!(output.starts_with(b"%PDF-"));
                    #[cfg(target_os = "macos")]
                    assert!(
                        notum_macos::Pdf::open(&output)
                            .unwrap()
                            .render(2, 64, 96)
                            .is_some()
                    );
                }
                _ => {
                    let html = String::from_utf8(output).unwrap();
                    assert!(html.contains("First sheet.") && html.contains("Second sheet."));
                }
            }
        }
    }
}
