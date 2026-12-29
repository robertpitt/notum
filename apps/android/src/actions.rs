//! The same action dispatch serves quick controls and the searchable menu.
use super::*;
use host::Event;
use notum_diagnostics::FileId;
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Main,
    Documents,
    New,
    Insert,
    Edit,
    Outline,
    Problems,
    Suggestions,
    Export,
    Settings,
    Discard,
    Help,
    Conflict,
}

#[derive(Clone)]
pub enum Command {
    Panel(Panel),
    Dismiss,
    Filter,
    Mode(Mode),
    Focus,
    Open,
    Project,
    ProofTeX,
    Merge,
    Member,
    Reload,
    Resize,
    Save(bool),
    Export(&'static str),
    Share(&'static str),
    New(usize),
    Switch(usize),
    Close,
    Discard,
    Previous,
    Next,
    Smaller,
    Larger,
    Fit,
    Edit(&'static str),
    Wrap(&'static str),
    Snippet(usize),
    Insert(String),
    Definition,
    Jump(usize),
    Fix(usize, usize),
    Complete(usize),
    Font(i8),
    Link,
    Format(PreviewFormat),
    Shortcuts,
    Words,
    Help,
    Delay,
    Problem(bool),
}

impl Viewer {
    fn check_current_file(&self) {
        if self.pending.is_none() {
            let tab = self.docs.current();
            if let Some(uri) = &tab.uri {
                host::check_external(tab.id, uri, &tab.saved);
            }
        }
    }

    fn writing(&mut self) {
        if self.mode() == Mode::Read {
            self.docs.current_mut().mode = Mode::Write;
        }
    }

    fn edit(&mut self, action: &str, arg: &str) {
        self.writing();
        host::edit(action, arg);
    }

    fn jump(&mut self, byte: usize) {
        self.edit("at", &byte.to_string());
        self.reveal_source(byte);
    }

    pub(super) fn dispatch(&mut self, cmd: Command, cx: &mut Context<Self>) {
        use Command as C;
        cx.notify();
        if matches!(cmd, C::Filter) {
            host::edit("filter", &self.query);
            return;
        }
        let closing = self.panel == Some(Panel::Discard);
        self.menu_scroll.set_offset(gpui::point(px(0.), px(0.)));
        self.query.clear();
        self.panel = None;
        self.notice = None;
        if self.pending.is_some()
            && matches!(
                cmd,
                C::Open
                    | C::Project
                    | C::ProofTeX
                    | C::Merge
                    | C::Member
                    | C::Reload
                    | C::Share(_)
                    | C::Save(_)
                    | C::Export(_)
                    | C::New(_)
                    | C::Switch(_)
                    | C::Close
                    | C::Discard
            )
        {
            self.notice = Some("Please wait for the current file operation".into());
            return;
        }
        let before = self.preferences;
        self.remember_view();
        match cmd {
            C::Dismiss | C::Filter => {}
            C::Panel(panel) => self.panel = Some(panel),
            C::Focus => self.focused_reading = !self.focused_reading && self.can_focus(),
            C::Mode(mode) => {
                self.focused_reading = false;
                self.pinch = None;
                self.docs.current_mut().mode = mode;
            }
            C::New(i) => {
                let previous = self.docs.active;
                self.docs.create(i);
                if self.docs.active != previous {
                    self.activate();
                }
            }
            C::Switch(i) => {
                if i < self.docs.tabs.len() && i != self.docs.active {
                    self.docs.active = i;
                    self.activate();
                    self.check_current_file();
                }
                if self.docs.current().external.is_some() {
                    self.panel = Some(Panel::Conflict);
                }
            }
            C::Close if self.docs.current().dirty() => self.panel = Some(Panel::Discard),
            C::Discard | C::Close => {
                host::forget(self.docs.current().id);
                self.docs.close();
                self.activate();
                self.check_current_file();
            }
            C::Member => {
                let name = self.docs.current().name.clone();
                match self.raster.export("notum-project", 0, name, None, cx) {
                    Ok(()) => self.pending = Some(Pending::Member(self.docs.snapshot())),
                    Err(error) => self.notice = Some(error),
                }
            }
            C::Merge => {
                self.pending = Some(Pending::Export("Combined.notum-project".into(), false));
                host::publication("merge", "");
            }
            C::ProofTeX => {
                self.pending = Some(Pending::Export("LaTeX-proof.pdf".into(), false));
                host::publication("tex", "");
            }
            C::Project => {
                self.pending = Some(Pending::Open);
                host::open_project();
            }
            C::Resize => {
                self.docs.split_ratio = if self.docs.split_ratio < 0.5 {
                    0.5
                } else if self.docs.split_ratio < 0.6 {
                    0.6
                } else {
                    0.4
                };
                self.docs.current_mut().mode = Mode::Split;
                self.notice = Some(format!(
                    "Source {:.0}% · Preview {:.0}%",
                    self.docs.split_ratio * 100.,
                    (1. - self.docs.split_ratio) * 100.
                ));
            }
            C::Reload => {
                let doc = self.docs.current_mut();
                if !doc.dirty()
                    && let Some(workspace::External::Changed(source)) = doc.external.take()
                {
                    host::forget(doc.id);
                    doc.cursor = source.floor_char_boundary(doc.cursor.min(source.len()));
                    doc.words =
                        unicode_segmentation::UnicodeSegmentation::unicode_words(source.as_str())
                            .count();
                    doc.source = source.clone();
                    doc.saved = source;
                    self.activate();
                }
            }
            C::Open => {
                self.pending = Some(Pending::Open);
                host::open();
            }
            C::Save(as_new) => {
                let doc = self.docs.current();
                if !as_new && doc.external.is_some() {
                    self.panel = Some(Panel::Conflict);
                    return;
                }
                let snapshot = self.docs.snapshot();
                let uri = if as_new { None } else { doc.uri.as_deref() };
                host::save(uri, &doc.name, &snapshot.source, &doc.saved);
                self.pending = Some(Pending::Save(snapshot, closing));
            }
            C::Export(ext) | C::Share(ext) => {
                let share = matches!(cmd, C::Share(_));
                let doc = self.docs.current();
                let stem = Path::new(&doc.name)
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy();
                let index = self.viewport.current_page();
                let name = if matches!(ext, "png" | "svg") {
                    format!("{stem}-{}.{ext}", index + 1)
                } else if notum_latex::Template::ALL.iter().any(|t| t.name() == ext) {
                    format!("{stem}.{ext}.zip")
                } else {
                    format!("{stem}.{ext}")
                };
                if matches!(ext, "ua1.pdf" | "a2u.pdf" | "proof.pdf" | "requested.zip") {
                    let request = if ext == "requested.zip" {
                        let Some(current) = self.raster.document() else {
                            self.notice = Some("Wait for a successful preview first.".into());
                            return;
                        };
                        match current.review(&doc.name) {
                            Ok(value) => value,
                            Err(error) => {
                                self.notice = Some(error);
                                return;
                            }
                        }
                    } else {
                        String::new()
                    };
                    self.pending = Some(Pending::Publication(self.docs.snapshot(), ext, name));
                    host::publication(ext, &request);
                    return;
                }
                match self.raster.export(ext, index, doc.name.clone(), None, cx) {
                    Ok(()) => self.pending = Some(Pending::Export(name, share)),
                    Err(error) => self.notice = Some(error),
                }
            }
            C::Previous | C::Next => {
                let page = self.viewport.current_page();
                self.viewport.go_to(if matches!(cmd, C::Next) {
                    page + 1
                } else {
                    page.saturating_sub(1)
                });
                self.sync_source();
            }
            C::Smaller => self.zoom_center(0.8),
            C::Larger => self.zoom_center(1.25),
            C::Fit => self.viewport.fit_width(),
            C::Edit(action) => self.edit(action, ""),
            C::Wrap(mark) => self.edit("wrap", mark),
            C::Insert(text) => self.edit("insert", &text),
            C::Snippet(i) => self.edit("snippet", &i.to_string()),
            C::Jump(at) => self.jump(at),
            C::Definition => {
                let at = self.docs.current().cursor;
                let target = self
                    .raster
                    .analysis()
                    .and_then(|a| {
                        a.definition_at(FileId(0), at)
                            .or_else(|| a.definition_at(FileId(0), at.checked_sub(1)?))
                    })
                    .filter(|span| span.file == FileId(0));
                if let Some(span) = target {
                    self.jump(span.range.start);
                } else {
                    self.notice = Some("No local definition at the cursor".into());
                }
            }
            C::Fix(i, j) => {
                self.writing();
                if let Some(fix) = self
                    .raster
                    .analysis()
                    .and_then(|a| a.diagnostics.get(i))
                    .and_then(|d| d.fixes.get(j))
                    .filter(|f| f.span.file == FileId(0))
                {
                    host::replace(fix.span.range.start, fix.span.range.end, &fix.replacement);
                }
            }
            C::Complete(i) => {
                self.writing();
                if let Some(item) = self.completions().get(i) {
                    let before = &self.docs.current().source[..item.replace.start];
                    let line = before.rsplit('\n').next().unwrap_or_default();
                    let indent = &line[..line.len() - line.trim_start().len()];
                    host::replace(
                        item.replace.start,
                        item.replace.end,
                        &item.expand(indent).text,
                    );
                }
            }
            C::Font(step) => {
                self.preferences.font_size = if step == 0 {
                    15.
                } else {
                    (self.preferences.font_size + step as f32).clamp(10., 30.)
                };
                self.writing();
                self.notice = Some(format!("Text size  {:.0}", self.preferences.font_size));
            }
            C::Link => {
                self.preferences.linked_scroll = !self.preferences.linked_scroll;
                self.notice = Some(
                    if self.preferences.linked_scroll {
                        "Scrolling linked"
                    } else {
                        "Scrolling unlinked"
                    }
                    .into(),
                );
            }
            C::Shortcuts => host::edit("shortcuts", ""),
            C::Help => {
                self.preferences.hover_help = !self.preferences.hover_help;
                self.panel = Some(Panel::Settings);
            }
            C::Words => {
                self.preferences.word_count = !self.preferences.word_count;
                self.panel = Some(Panel::Settings);
            }
            C::Delay => {
                let ms = &mut self.preferences.compile_delay;
                *ms = match *ms {
                    0 => 120,
                    1..=120 => 250,
                    121..=250 => 500,
                    251..=500 => 1000,
                    _ => 0,
                };
                self.raster.set_delay(*ms);
                self.panel = Some(Panel::Settings);
            }
            C::Problem(previous) => {
                let cursor = self.docs.current().cursor;
                if let Some(analysis) = self.raster.analysis() {
                    let targets = analysis
                        .diagnostics
                        .iter()
                        .filter(|d| d.primary.file == FileId(0))
                        .map(|d| d.primary.range.start);
                    let target = if previous {
                        targets
                            .clone()
                            .filter(|&b| b < cursor)
                            .max()
                            .or_else(|| targets.max())
                    } else {
                        targets
                            .clone()
                            .filter(|&b| b > cursor)
                            .min()
                            .or_else(|| targets.min())
                    };
                    if let Some(byte) = target {
                        self.jump(byte);
                    } else {
                        self.notice = Some("No problems found".into());
                    }
                }
            }
            C::Format(format) => {
                self.preferences.format = format;
                self.raster.set_format(format);
                if self.mode() == Mode::Write {
                    self.docs.current_mut().mode = Mode::Read;
                }
            }
        }
        if self.preferences != before {
            let json = serde_json::Value::Object(
                self.preferences
                    .entries()
                    .into_iter()
                    .map(|(k, v)| (k.to_owned(), v))
                    .collect(),
            );
            host::save_settings(&json.to_string());
        }
        self.checkpoint(false);
    }

    pub(super) fn help(&self) -> Option<notum_ide::CommandHelp> {
        let analysis = self.raster.analysis()?;
        let at = self.docs.current().cursor;
        notum_ide::command_help(analysis, FileId(0), at)
            .or_else(|| notum_ide::command_help(analysis, FileId(0), at.checked_sub(1)?))
    }

    pub(super) fn completions(&self) -> Vec<notum_ide::Completion> {
        self.raster
            .analysis()
            .map(|a| notum_ide::complete(a, FileId(0), self.docs.current().cursor))
            .unwrap_or_default()
    }

    fn exported_bytes(&mut self, ext: &str, result: Result<Vec<u8>, String>) {
        if let Some(Pending::Member(snapshot)) = &self.pending {
            let doc = self.docs.current();
            if doc.id != snapshot.id || doc.source != snapshot.source {
                self.pending = None;
                self.notice = Some("The root changed. Choose a project file again.".into());
            } else {
                match result {
                    Ok(bytes) => {
                        self.pending = Some(Pending::Open);
                        host::edit_member(&bytes);
                    }
                    Err(error) => {
                        self.pending = None;
                        self.notice = Some(error);
                    }
                }
            }
            return;
        }
        let Some(Pending::Export(name, share)) = &self.pending else {
            return;
        };
        match result {
            Ok(bytes) => {
                let mime = match ext {
                    "pdf" | "ua1.pdf" | "a2u.pdf" | "proof.pdf" => "application/pdf",
                    "html" => "text/html",
                    "svg" => "image/svg+xml",
                    "png" => "image/png",
                    "notum-project" => "application/octet-stream",
                    _ => "application/zip",
                };
                host::export(name, mime, &bytes, *share);
            }
            Err(error) => {
                self.pending = None;
                self.notice = Some(error);
            }
        }
    }

    pub(super) fn exported(
        &mut self,
        ext: &'static str,
        result: Result<Vec<u8>, String>,
        cx: &mut Context<Self>,
    ) {
        self.exported_bytes(ext, result);
        cx.notify();
    }

    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub(super) fn host_event(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            Event::Accessibility(enabled, reading) => self.access.enable(enabled, reading),
            Event::AccessibleAction(action) => {
                if matches!(action.as_str(), "forward" | "backward") {
                    let forward = action == "forward";
                    if self.panel.is_some() {
                        let amount = self.menu_scroll.bounds().size.height
                            * if forward { -0.8 } else { 0.8 };
                        let mut offset = self.menu_scroll.offset();
                        offset.y += amount;
                        self.menu_scroll.set_offset(offset);
                    } else if self.mode() != Mode::Write {
                        self.dispatch(
                            if forward {
                                Command::Next
                            } else {
                                Command::Previous
                            },
                            cx,
                        );
                    }
                } else if let Some(cmd) = self.access.command(&action) {
                    self.dispatch(cmd, cx);
                }
            }
            Event::TextScale(scale) => self.env.text_scale = scale,
            Event::Hinge(hinge) => {
                self.env.hinge = hinge.map(|[x, y, right, bottom]| notem_ui::LayoutRect {
                    x,
                    y,
                    width: right - x,
                    height: bottom - y,
                });
            }
            Event::RecoveryError(error) => self.notice = Some(error),
            Event::Checkpoint => self.checkpoint(true),
            Event::Resume => self.check_current_file(),
            Event::Unchanged { id, uri } => {
                let active = self.docs.current().id == id;
                if let Some(tab) = self
                    .docs
                    .tabs
                    .iter_mut()
                    .find(|t| t.id == id && t.uri.as_ref() == Some(&uri))
                {
                    tab.external = None;
                    if active && self.panel == Some(Panel::Conflict) {
                        self.panel = None;
                    }
                }
            }
            Event::External { id, uri, source } => {
                let active = self.docs.current().id == id;
                if let Some(tab) = self
                    .docs
                    .tabs
                    .iter_mut()
                    .find(|t| t.id == id && t.uri.as_ref() == Some(&uri))
                {
                    tab.external = match source {
                        Some(text) if text == *tab.saved => None,
                        Some(text) => Some(workspace::External::Changed(std::sync::Arc::new(text))),
                        None => Some(workspace::External::Unavailable),
                    };
                    if active && tab.external.is_some() && self.pending.is_none() {
                        self.panel = Some(Panel::Conflict);
                    }
                }
            }
            Event::Shortcut(key) => {
                use Command as C;
                let i = self.docs.active;
                let len = self.docs.tabs.len();
                let cmd = match key.as_str() {
                    "new" => C::New(notem_ui::BLANK),
                    "open" => C::Open,
                    "save" => C::Save(false),
                    "saveAs" => C::Save(true),
                    "close" => C::Close,
                    "nextTab" => C::Switch((i + 1) % len),
                    "previousTab" => C::Switch((i + len - 1) % len),
                    "commands" => C::Panel(Panel::Main),
                    "write" => C::Mode(Mode::Write),
                    "split" => C::Mode(Mode::Split),
                    "read" => C::Mode(Mode::Read),
                    "larger" => C::Font(1),
                    "smaller" => C::Font(-1),
                    "reset" => C::Font(0),
                    "bold" => C::Wrap("**"),
                    "italic" => C::Wrap("*"),
                    "find" => C::Edit("find"),
                    "replace" => C::Edit("replace"),
                    "go" => C::Edit("go"),
                    _ => return,
                };
                self.dispatch(cmd, cx);
            }
            Event::Changed(change) => {
                let doc = self.docs.current_mut();
                if change.revision <= self.editor.revision {
                    return;
                }
                if self
                    .editor
                    .apply(std::sync::Arc::make_mut(&mut doc.source), change)
                    .is_none()
                {
                    host::edit("snapshot", "");
                    return;
                }
                self.notice = None;
                self.error = None;
                doc.cursor = doc
                    .source
                    .floor_char_boundary(doc.cursor.min(doc.source.len()));
                self.raster
                    .compile_for((*doc.source).clone(), &doc.name, false, doc.project_uri());
                self.checkpoint(false);
            }
            Event::Cursor { revision, offset } => {
                let doc = self.docs.current_mut();
                if revision == self.editor.revision
                    && let Some(byte) = self.editor.cursor(&doc.source, offset)
                {
                    doc.cursor = byte;
                    self.checkpoint(false);
                }
            }
            Event::Scroll(line) => {
                if (self.minimap() || self.mode() == Mode::Split && self.preferences.linked_scroll)
                    && let Some(doc) = self.raster.document()
                {
                    let y = doc.scroll.preview(line) / document::PAGE_UNITS;
                    self.viewport.follow(y);
                    self.checkpoint(false);
                }
            }
            Event::Filter(query) => self.query = query.trim().to_lowercase(),
            Event::Opened { uri, name, source } => {
                if matches!(self.pending, Some(Pending::Open)) {
                    self.pending = None;
                }
                self.remember_view();
                self.docs.open(uri, name, source);
                self.panel = self
                    .docs
                    .current()
                    .external
                    .is_some()
                    .then_some(Panel::Conflict);
                self.activate();
                self.checkpoint(self.docs.current().transfer.is_some());
            }
            Event::Saved { uri, name } => {
                if let Some(Pending::Save(snapshot, closing)) = self.pending.take() {
                    self.notice = Some(format!("Saved {name}"));
                    let active = self.docs.current().id == snapshot.id;
                    let old_name = self.docs.current().name.clone();
                    let old_uri = self.docs.current().uri.clone();
                    self.docs.saved(snapshot, uri, name);
                    let doc = self.docs.current();
                    if active && closing && !doc.dirty() {
                        host::forget(doc.id);
                        self.docs.close();
                        self.notice = None;
                        self.activate();
                        self.check_current_file();
                    } else if active && (old_name != doc.name || old_uri != doc.uri) {
                        self.raster.compile_for(
                            (*doc.source).clone(),
                            &doc.name,
                            false,
                            doc.project_uri(),
                        );
                    }
                    self.checkpoint(true);
                }
            }
            Event::Shared(name) => {
                self.pending = None;
                self.notice = Some(format!("Ready to share {name}"));
            }
            Event::Publication(settings) => {
                if !matches!(self.pending, Some(Pending::Publication(..))) {
                    return;
                }
                let Some(Pending::Publication(snapshot, ext, name)) = self.pending.take() else {
                    return;
                };
                let doc = self.docs.current();
                if doc.id != snapshot.id || doc.source != snapshot.source {
                    self.notice = Some("Document changed. Export again.".into());
                    return;
                }
                match self
                    .raster
                    .export(ext, 0, doc.name.clone(), Some(settings), cx)
                {
                    Ok(()) => self.pending = Some(Pending::Export(name, false)),
                    Err(error) => self.notice = Some(error),
                }
            }
            Event::Exported(name) => {
                self.pending = None;
                self.notice = Some(format!("Exported {name}"));
            }
            Event::Error(error) => {
                self.pending = None;
                self.notice = Some(error);
            }
            Event::Cancelled => self.pending = None,
            Event::Back => match self.panel {
                Some(Panel::Main | Panel::Discard | Panel::Conflict) => {
                    self.dispatch(Command::Dismiss, cx)
                }
                Some(_) => self.dispatch(Command::Panel(Panel::Main), cx),
                None if self.focused_reading => self.dispatch(Command::Focus, cx),
                None => host::finish(),
            },
        }
    }
}
