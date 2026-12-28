//! Desktop project exchange and publication candidates. The title and
//! printer settings belong to this export, never the manuscript.
use super::*;
use notum_pdf::Profile;
use std::{
    fs,
    io::{Read, Write},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Field {
    Title,
    Condition,
    Bleed,
}

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Accessible,
    Archive,
    Press(f64),
}

#[derive(Clone)]
pub(super) enum Choice {
    Export(String, Kind),
    Print(String),
    Condition(String),
    Bleed(f64),
}

#[derive(Default)]
pub(super) struct Settings {
    title: String,
    condition: String,
}

impl Field {
    pub fn hint(self) -> &'static str {
        match self {
            Self::Title => "Enter the publication title, then choose a PDF profile",
            Self::Condition => "Enter the printer’s agreed printing condition",
            Self::Bleed => "Bleed in mm inside the existing page edge",
        }
    }
    pub fn choices(self, text: &str) -> Vec<(String, Choice)> {
        let text = text.trim();
        if text.is_empty() {
            return vec![];
        }
        match self {
            Self::Title => vec![
                (
                    "PDF/UA-1 · Validate and review with a screen reader".into(),
                    Choice::Export(text.into(), Kind::Accessible),
                ),
                (
                    "PDF/A-2u · Choose an RGB ICC profile".into(),
                    Choice::Export(text.into(), Kind::Archive),
                ),
                (
                    "Print proof · Set trim and colour profiles".into(),
                    Choice::Print(text.into()),
                ),
            ],
            Self::Condition => vec![(
                "Set the bleed for this printing condition".into(),
                Choice::Condition(text.into()),
            )],
            Self::Bleed => match text.parse::<f64>() {
                Ok(mm) if mm.is_finite() && mm > 0.0 => vec![(
                    format!("Trim {mm} mm from each edge · Choose RGB and printer ICC files"),
                    Choice::Bleed(mm),
                )],
                _ => vec![],
            },
        }
    }
}

fn read_file(path: &Path, max: usize) -> notum_svg::Result<Vec<u8>> {
    if path.is_symlink() || !path.is_file() || path.metadata()?.len() > max as u64 {
        return Err("Choose a regular file within the size limit".into());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(max as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > max {
        return Err("File grew beyond size limit".into());
    }
    Ok(bytes)
}

fn write_new(mut path: PathBuf, ext: &str, bytes: &[u8]) -> notum_svg::Result<()> {
    if path.extension().is_none() {
        path.set_extension(ext);
    }
    if path
        .extension()
        .is_none_or(|s| !s.eq_ignore_ascii_case(ext))
    {
        return Err(format!("Choose a new .{ext} filename").into());
    }
    let mut file =
        fs::File::create_new(&path).map_err(|e| format!("Choose a new filename. {e}"))?;
    if let Err(err) = file.write_all(bytes).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(err.into());
    }
    Ok(())
}

async fn select(
    cx: &mut AsyncApp,
    prompt: &'static str,
    folder: bool,
) -> Result<Option<PathBuf>, String> {
    let selection = cx.update(|cx| {
        cx.prompt_for_paths(PathPromptOptions {
            files: !folder,
            directories: folder,
            multiple: false,
            prompt: Some(prompt.into()),
        })
    });
    match selection.await {
        Ok(Ok(Some(mut files))) => Ok(files.pop()),
        Ok(Err(e)) => Err(e.to_string()),
        _ => Ok(None),
    }
}

enum Output {
    Project(String),
    Replay(String, Box<notum_assets::BuildRequest>),
    Pdf(Kind, Settings, Vec<Arc<String>>),
}

impl Output {
    fn suffix(&self) -> &'static str {
        match self {
            Self::Project(_) => "notum-project",
            Self::Replay(..) => "delivery.zip",
            Self::Pdf(Kind::Accessible, ..) => "ua1.pdf",
            Self::Pdf(Kind::Archive, ..) => "a2u.pdf",
            Self::Pdf(Kind::Press(_), ..) => "proof.pdf",
        }
    }

    fn generate(
        self,
        root: &Path,
        rgb: Option<PathBuf>,
        printer: Option<PathBuf>,
    ) -> notum_svg::Result<Vec<u8>> {
        let (kind, config, pages) = match self {
            Self::Project(text) => return notum_svg::pack_project(root, &text),
            Self::Replay(text, request) => {
                let load = |p: PathBuf| read_file(&p, 16 << 20);
                let rgb = rgb.map(load).transpose()?;
                let cmyk = printer.map(load).transpose()?;
                return notum_publish::replay_confirmed(
                    root,
                    &text,
                    rgb.as_deref(),
                    cmyk.as_deref(),
                    &request,
                );
            }
            Self::Pdf(kind, config, pages) => (kind, config, pages),
        };
        let title = &config.title;
        let load = |file: Option<PathBuf>| read_file(&file.ok_or("missing ICC profile")?, 16 << 20);
        let profile = match kind {
            Kind::Accessible => Profile::Ua1 { title },
            Kind::Archive => Profile::A2u {
                title,
                rgb: &load(rgb)?,
            },
            Kind::Press(bleed_mm) => Profile::Press {
                title,
                condition: &config.condition,
                bleed_mm,
                rgb: &load(rgb)?,
                cmyk: &load(printer)?,
            },
        };
        let pages = pages.iter().map(|p| p.as_str()).collect::<Vec<_>>();
        notum_pdf::export_svg_in(
            &pages,
            &notum_svg::font_dir(),
            profile,
            root.parent().ok_or("missing project directory")?,
        )
    }
}

impl Workspace {
    pub(super) fn export_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.publication = Settings::default();
        self.show_palette(Panel::Publication(Field::Title), window, cx);
    }

    pub(super) fn choose_publication(
        &mut self,
        choice: Choice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let kind = match choice {
            Choice::Print(title) => {
                self.publication.title = title;
                self.show_palette(Panel::Publication(Field::Condition), window, cx);
                return;
            }
            Choice::Condition(value) => {
                self.publication.condition = value;
                self.show_palette(Panel::Publication(Field::Bleed), window, cx);
                return;
            }
            Choice::Bleed(mm) => Kind::Press(mm),
            Choice::Export(title, kind) => {
                self.publication.title = title;
                kind
            }
        };
        let config = std::mem::take(&mut self.publication);
        self.publish_copy(Output::Pdf(kind, config, self.pages.clone()), cx);
    }

    pub(super) fn compare_projects(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use gpui::{PromptButton, PromptLevel};
        cx.spawn_in(window, async move |this, cx| {
            let result: Result<bool, String> = async {
                let mut files = Vec::new();
                for title in [
                    "Choose shared base project",
                    "Choose local project",
                    "Choose incoming project",
                ] {
                    let Some(path) = select(cx, title, false).await? else {
                        return Ok(false);
                    };
                    if path.extension().is_none_or(|s| s != "notum-project") {
                        return Err("Choose three .notum-project packages".into());
                    }
                    files.push(path);
                }
                let folder = files[1].parent().ok_or("missing project directory")?.to_owned();
                let review = cx.background_spawn(async move {
                    let load = |index: usize| read_file(&files[index], notum_assets::MAX_PACKAGE)
                        .map_err(|e| e.to_string());
                    notum_publish::Review::new(&load(0)?, &load(1)?, &load(2)?)
                        .map_err(|e| e.to_string())
                }).await?;
                let prompt = this.update_in(cx, |_, w, cx| {
                    let action = if review.has_conflicts() { "Review conflicts" } else { "Save combined copy" };
                    let detail = format!("Keep independent changes from both copies. Save the result as a new project.\n\n{}", review.summary());
                    w.prompt(PromptLevel::Info, "Compare offline changes", Some(&detail),
                        &[PromptButton::ok(action), PromptButton::cancel("Cancel")], cx)
                }).map_err(|e| e.to_string())?;
                if !matches!(prompt.await, Ok(0)) {
                    return Ok(false);
                }
                let mut decisions = std::collections::BTreeMap::new();
                for (name, change) in review.changes() {
                    if *change != notum_publish::Change::Conflict {
                        continue;
                    }
                    let prompt = this.update_in(cx, |_, w, cx| {
                        let detail = review.describe(name).unwrap_or_default();
                        w.prompt(PromptLevel::Info, "Choose which change to keep", Some(&detail),
                            &[PromptButton::ok("Keep local"), PromptButton::new("Keep incoming"),
                              PromptButton::cancel("Cancel")], cx)
                    }).map_err(|e| e.to_string())?;
                    match prompt.await {
                        Ok(index @ (0 | 1)) => { decisions.insert(name.clone(), index == 1); }
                        _ => return Ok(false),
                    }
                }
                let choose = cx.update(|_, cx| {
                    cx.prompt_for_new_path(&folder, Some("resolved.notum-project"))
                }).map_err(|e| e.to_string())?;
                let path = match choose.await {
                    Ok(Ok(Some(path))) => path,
                    Ok(Err(e)) => return Err(e.to_string()),
                    _ => return Ok(false),
                };
                cx.background_spawn(async move {
                    let bytes = review.resolve_files(|name| decisions.get(name).copied())
                        .map_err(|e| e.to_string())?;
                    write_new(path, "notum-project", &bytes).map_err(|e| e.to_string())
                }).await?;
                Ok(true)
            }.await;
            let _ = this.update(cx, |app, cx| {
                match result {
                    Ok(true) => app.status = "Saved combined copy. Both original projects are unchanged.".into(),
                    Err(e) => app.error = Some(e),
                    _ => return,
                }
                cx.notify();
            });
        }).detach();
    }

    pub(super) fn replay_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use gpui::{PromptButton, PromptLevel};
        let Some(path) = self.path.clone() else {
            self.error = Some("Open a saved manuscript with shared settings first".into());
            cx.notify();
            return;
        };
        let revision = self.revision;
        cx.spawn_in(window, async move |this, cx| {
            let source = path.clone();
            let request = cx.background_spawn(async move {
                let dir = source.parent().ok_or("missing folder")?;
                let root = source.file_name().and_then(|s| s.to_str()).ok_or("invalid source name")?;
                notum_assets::BuildRequest::read(dir, root).map_err(|e| e.to_string())?
                    .ok_or_else(|| format!("No shared settings. Save a {root}.settings.json beside the manuscript."))
            }).await;
            let request = match request {
                Ok(req) => req,
                Err(e) => {
                    let _ = this.update(cx, |app, cx| {
                        app.error = Some(e);
                        cx.notify();
                    });
                    return;
                }
            };
            let detail = format!("{}\n\n{}\n\nCheck specialist PDFs independently.", path.display(), request.summary());
            let Ok(choice) = this.update_in(cx, |_, w, cx| {
                w.prompt(PromptLevel::Info, "Export with these project settings?", Some(&detail),
                    &[PromptButton::ok("Export ZIP"), PromptButton::cancel("Cancel")], cx)
            }) else { return; };
            if let Ok(0) = choice.await {
                let _ = this.update(cx, |app, cx| {
                    if app.revision != revision || app.source_path() != path {
                        app.error = Some("Document changed. Review the settings again.".into());
                        cx.notify();
                        return;
                    }
                    let text = app.editor.read(cx).text().to_string();
                    app.publish_copy(Output::Replay(text, Box::new(request)), cx);
                });
            }
        }).detach();
    }

    pub(super) fn share_project(&mut self, cx: &mut Context<Self>) {
        if self.path.is_none() {
            self.error = Some("Save the manuscript before sharing a project".into());
            cx.notify();
            return;
        }
        let text = self.editor.read(cx).text().to_string();
        self.publish_copy(Output::Project(text), cx);
    }

    fn publish_copy(&mut self, output: Output, cx: &mut Context<Self>) {
        if self.exporting || self.mapped_revision != Some(self.revision) || self.pages.is_empty() {
            self.error = Some("Wait for a valid preview before exporting".into());
            cx.notify();
            return;
        }
        let revision = self.revision;
        let path = self.source_path().to_path_buf();
        let mut name = Path::new(&self.name()).with_extension(output.suffix());
        if matches!(&output, Output::Replay(_, req) if req.anonymous) {
            name = PathBuf::from("submission.delivery.zip");
        }
        self.exporting = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result: Result<Option<&str>, String> = async {
                let mut rgb = None;
                let mut printer = None;
                if matches!(output, Output::Pdf(Kind::Archive | Kind::Press(_), ..))
                    || matches!(&output,Output::Replay(_,r) if r.rgb_sha256.is_some())
                {
                    rgb = select(cx, "Choose RGB ICC profile", false).await?;
                    if rgb.is_none() {
                        return Ok(None);
                    }
                }
                if matches!(output, Output::Pdf(Kind::Press(_), ..))
                    || matches!(&output,Output::Replay(_,r) if r.printer_sha256.is_some())
                {
                    printer = select(cx, "Choose CMYK printer ICC profile", false).await?;
                    if printer.is_none() {
                        return Ok(None);
                    }
                }
                let pick = cx.update(|cx| {
                    cx.prompt_for_new_path(path.parent().unwrap_or(Path::new(".")), name.to_str())
                });
                let dest = match pick.await {
                    Ok(Ok(Some(dest))) => dest,
                    Ok(Err(e)) => return Err(e.to_string()),
                    _ => return Ok(None),
                };
                let project = matches!(output, Output::Project(_));
                let bundle = matches!(output, Output::Replay(..));
                let source = path.clone();
                let bytes = cx
                    .background_spawn(async move {
                        output
                            .generate(&source, rgb, printer)
                            .map_err(|e| e.to_string())
                    })
                    .await?;
                let current = this.update(cx, |app, _| {
                    app.revision == revision
                        && app.mapped_revision == Some(revision)
                        && app.source_path() == path
                });
                if !matches!(current, Ok(true)) {
                    return Err("Document changed. Export again.".into());
                }
                cx.background_spawn(async move {
                    write_new(
                        dest,
                        if project {
                            "notum-project"
                        } else if bundle {
                            "zip"
                        } else {
                            "pdf"
                        },
                        &bytes,
                    )
                    .map_err(|e| e.to_string())
                })
                .await?;
                Ok(Some(if bundle {
                    "Delivery ZIP exported"
                } else if project {
                    "Project copy exported"
                } else {
                    "PDF exported for independent validation and human review"
                }))
            }
            .await;
            let _ = this.update(cx, |app, cx| {
                app.exporting = false;
                match result {
                    Ok(Some(label)) => app.status = label.into(),
                    Ok(None) => {}
                    Err(e) => app.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn open_project(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let result: Result<Option<PathBuf>, String> = async {
                let Some(path) = select(cx, "Open Notum project", false).await? else {
                    return Ok(None);
                };
                if path.extension().is_none_or(|ext| ext != "notum-project") {
                    return Err("Select a .notum-project file".into());
                }
                let Some(parent) =
                    select(cx, "Choose where to create a new project folder", true).await?
                else {
                    return Ok(None);
                };
                cx.background_spawn(async move {
                    import(&path, &parent).map(Some).map_err(|e| e.to_string())
                })
                .await
            }
            .await;
            let _ = this.update(cx, |app, cx| match result {
                Ok(Some(root)) => app.open_path(root, cx),
                Err(message) => {
                    app.error = Some(message);
                    cx.notify();
                }
                _ => {}
            });
        })
        .detach();
    }
}

fn import(path: &Path, parent: &Path) -> notum_svg::Result<PathBuf> {
    let bytes = read_file(path, notum_assets::MAX_PACKAGE)?;
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|name| {
            !name.starts_with('.') && !name.contains(['\\', ':']) && !name.trim().is_empty()
        })
        .ok_or("Invalid project name")?;
    for i in 1..=100 {
        let dir = parent.join(if i == 1 {
            name.to_owned()
        } else {
            format!("{name} ({i})")
        });
        if dir.symlink_metadata().is_ok() {
            continue;
        }
        return notum_svg::unpack_project(&bytes, &dir);
    }
    Err("Choose another project folder".into())
}

#[cfg(test)]
mod tests {
    use super::{Choice, Field, Output, fs, import, read_file, write_new};

    #[test]
    fn settings_reject_empty_titles_and_invalid_bleed() {
        assert!(Field::Title.choices("   ").is_empty());
        assert_eq!(Field::Title.choices("Monograph").len(), 3);
        assert!(Field::Condition.choices("").is_empty());
        for value in ["0", "NaN", "-1", "inf", "3.4 mm"] {
            assert!(Field::Bleed.choices(value).is_empty());
        }
        assert!(matches!(
            Field::Bleed.choices(" 3.5 ")[0].1,
            Choice::Bleed(3.5)
        ));
    }

    #[test]
    fn importing_a_second_copy_never_overwrites_the_first_or_the_archive() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let source = "An unsaved revision.";
        let bytes = Output::Project(source.to_owned())
            .generate(&dir.join("paper.notum"), None, None)
            .unwrap();
        let archive = dir.join("paper.notum-project");
        write_new(dir.join("paper"), "notum-project", &bytes).unwrap();
        assert!(write_new(archive.clone(), "notum-project", b"new").is_err());
        assert!(write_new(dir.join("paper.notum"), "pdf", &bytes).is_err());
        let first = import(&archive, dir).unwrap();
        fs::write(&first, "conflict").unwrap();
        let second = import(&archive, dir).unwrap();
        assert_eq!(second, dir.join("paper (2)/paper.notum"));
        assert_eq!(fs::read_to_string(first).unwrap(), "conflict");
        assert_eq!(fs::read_to_string(second).unwrap(), source);
        assert_eq!(fs::read(&archive).unwrap(), bytes);
        assert!(read_file(&archive, bytes.len() - 1).is_err());
        let invalid = dir.join("...notum-project");
        fs::write(&invalid, &bytes).unwrap();
        assert!(import(&invalid, dir).is_err());
    }
}
