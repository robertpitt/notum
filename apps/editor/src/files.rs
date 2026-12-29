use super::*;

#[cfg(not(target_family = "wasm"))]
use std::fs;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ExportTarget {
    File(&'static str),
    Images(notum_publish::ImageFormat),
    Project(notum_latex::Template),
    Configured(latex::Config),
}

impl ExportTarget {
    pub(super) fn extension(self) -> &'static str {
        match self {
            Self::File(ext) => ext,
            Self::Configured(c) if c.single => "tex",
            Self::Images(_) | Self::Project(_) | Self::Configured(_) => "zip",
        }
    }

    pub(super) fn filename(self, name: &str) -> std::path::PathBuf {
        if matches!(self,Self::Configured(c) if c.anonymous) {
            return Path::new("submission").with_extension(self.extension());
        }
        Path::new(name).with_extension(self.suffix())
    }
    pub(super) fn suffix(self) -> String {
        match self {
            Self::Images(kind) => kind.suffix().to_owned(),
            Self::Project(template) if template != notum_latex::Template::Article => {
                format!("{}.zip", template.name())
            }
            _ => self.extension().to_owned(),
        }
    }
}

// Logical exports share the current revision on both desktop and web.
// A single-file save must never leave dangling paths to companion files.
pub(super) fn export_bytes<'a>(
    target: ExportTarget,
    pages: &'a [Arc<String>],
    index: usize,
    base: &Path,
    parse: impl FnOnce() -> notum_svg::Result<Arc<notum_document::ParsedPaper>>,
) -> notum_svg::Result<std::borrow::Cow<'a, [u8]>> {
    let config = match target {
        ExportTarget::Images(kind) => {
            let doc = notum_svg::Document {
                pages: pages.to_vec(),
            };
            return kind.archive(&doc).map(std::borrow::Cow::Owned);
        }
        ExportTarget::Configured(c) => c,
        ExportTarget::Project(template) => latex::Config {
            template,
            ..Default::default()
        },
        ExportTarget::File("tex") => latex::Config {
            single: true,
            ..Default::default()
        },
        ExportTarget::File(ext) => {
            return notem_ui::export_bytes_in(ext, pages, index, base, || {
                notum_html::export(&*parse()?, base)
            });
        }
    };
    let mut project = notum_latex::export_with(&parse()?.paper, base, &config.settings())?;
    config.prepare(&mut project)?;
    let bytes = if !config.single {
        project.zip()?
    } else if project.files.is_empty() {
        project.source.into_bytes()
    } else {
        return Err("This manuscript needs companion files. Choose Export LaTeX project (.zip) to include them.".into());
    };
    Ok(std::borrow::Cow::Owned(bytes))
}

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
    let replacing = current.as_ref().is_some_and(|old| {
        old == &path
            || old
                .canonicalize()
                .is_ok_and(|p| Some(p) == path.canonicalize().ok())
    });
    let text = text.to_string();
    recovery::save(&path, replacing.then_some(saved.as_str()), &text)?;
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
                        this.watch_source(window, cx);
                        this.update_dirty(window, cx);
                        this.checkpoint(cx);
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
        #[cfg(target_family = "wasm")]
        let dirty = dirty || self.project.changed;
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
    pub(super) fn export(&mut self, target: ExportTarget, cx: &mut Context<Self>) {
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
        let ext = target.extension();
        let name = target.filename(&self.name());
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
                        export_snapshot(dest, path, target, parsed, base, pages, index)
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
    target: ExportTarget,
    paper: Arc<notum_document::ParsedPaper>,
    base: PathBuf,
    pages: Vec<Arc<String>>,
    index: usize,
) -> notum_svg::Result<()> {
    let ext = target.extension();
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
    let bytes = export_bytes(target, &pages, index, &base, || Ok(paper))?;
    fs::write(dest, bytes)?;
    Ok(())
}

pub(super) fn set_edited(window: &mut Window, dirty: bool) {
    window.set_window_edited(dirty);
    #[cfg(target_family = "wasm")]
    browser::unsaved(dirty);
}

#[cfg(test)]
mod tests {
    use super::{Arc, ExportTarget::*, Path, Rope, differs, export_snapshot, fs, save_file};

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
            File("html"),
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
    fn single_source_export_does_not_leave_missing_figures() {
        let parsed = notum_document::Revision::new(
            "@graph(direction: right) {\n A -> B\n}".to_string(),
            notum_svg::SourceKind::Notum,
        )
        .parse()
        .clone()
        .unwrap();
        let bytes = |ext| super::export_bytes(ext, &[], 0, Path::new("."), || Ok(parsed.clone()));
        assert!(bytes(File("tex")).unwrap_err().to_string().contains(".zip"));
        assert!(
            bytes(Project(notum_latex::Template::Article))
                .unwrap()
                .starts_with(b"PK\x03\x04")
        );
    }

    #[test]
    fn conference_exports_have_distinct_names_and_classes() {
        use notum_latex::Template;
        let parsed = notum_document::Revision::new(
            "@title { Example }\n@author { Lee }\n@abstract { A study. }\n# Results".into(),
            notum_svg::SourceKind::Notum,
        )
        .parse()
        .clone()
        .unwrap();
        for (template, suffix, class) in [
            (Template::Ieee, "ieee.zip", "IEEEtran"),
            (Template::Acm, "acm.zip", "acmart"),
        ] {
            let target = Project(template);
            assert_eq!(target.suffix(), suffix);
            assert_eq!(target.extension(), "zip");
            let bytes =
                super::export_bytes(target, &[], 0, Path::new("."), || Ok(parsed.clone())).unwrap();
            assert!(bytes.windows(class.len()).any(|w| w == class.as_bytes()));
        }
    }

    #[test]
    fn exports_selected_pages_and_complete_documents() {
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
        for target in [
            File("svg"),
            File("png"),
            Images(notum_publish::ImageFormat::Svg),
            Images(notum_publish::ImageFormat::Png),
            File("pdf"),
            File("html"),
            File("tex"),
            Project(notum_latex::Template::Article),
        ] {
            let ext = target.extension();
            let path = root.join(format!("editor-output-{}.{ext}", std::process::id()));
            assert!(!path.exists());
            export_snapshot(
                path.clone(),
                None,
                target,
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
                "tex" => {
                    let tex = String::from_utf8(output).unwrap();
                    assert!(tex.starts_with("\\documentclass{article}"));
                    assert!(tex.contains("First sheet.") && tex.contains("Third sheet."));
                }
                "zip" => assert!(output.starts_with(b"PK\x03\x04")),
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
