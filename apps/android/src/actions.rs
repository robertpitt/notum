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
}

#[derive(Clone)]
pub enum Command {
    Panel(Panel),
    Dismiss,
    Filter,
    Mode(Mode),
    Open,
    Save(bool),
    Export(&'static str),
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
        self.query.clear();
        self.panel = None;
        self.notice = None;
        if self.pending.is_some()
            && matches!(
                cmd,
                C::Open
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
        match cmd {
            C::Dismiss | C::Filter => {}
            C::Panel(panel) => self.panel = Some(panel),
            C::Mode(mode) => {
                self.pinch = None;
                self.docs.current_mut().mode = mode;
            }
            C::New(i) => {
                self.docs.create(i);
                self.activate();
            }
            C::Switch(i) => {
                if i < self.docs.tabs.len() && i != self.docs.active {
                    self.docs.active = i;
                    self.activate();
                }
            }
            C::Close if self.docs.current().dirty() => self.panel = Some(Panel::Discard),
            C::Discard | C::Close => {
                self.docs.close();
                self.activate();
            }
            C::Open => {
                self.pending = Some(Pending::Open);
                host::open();
            }
            C::Save(as_new) => {
                let doc = self.docs.current();
                let snapshot = self.docs.snapshot();
                let uri = if as_new { None } else { doc.uri.as_deref() };
                host::save(uri, &doc.name, &snapshot.source, &doc.saved);
                self.pending = Some(Pending::Save(snapshot, closing));
            }
            C::Export(ext) => {
                let doc = self.docs.current();
                let stem = Path::new(&doc.name)
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy();
                let index = self.viewport.current_page();
                let name = if matches!(ext, "png" | "svg") {
                    format!("{stem}-{}.{ext}", index + 1)
                } else {
                    format!("{stem}.{ext}")
                };
                match self.raster.export(ext, index, cx) {
                    Ok(()) => self.pending = Some(Pending::Export(name)),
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
        let Some(Pending::Export(name)) = &self.pending else {
            return;
        };
        match result {
            Ok(bytes) => {
                let mime = match ext {
                    "pdf" => "application/pdf",
                    "html" => "text/html",
                    "svg" => "image/svg+xml",
                    _ => "image/png",
                };
                host::export(name, mime, &bytes);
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
                if self.editor.apply(&mut doc.source, change).is_none() {
                    host::edit("snapshot", "");
                    return;
                }
                self.notice = None;
                self.error = None;
                doc.cursor = doc
                    .source
                    .floor_char_boundary(doc.cursor.min(doc.source.len()));
                self.raster.compile(doc.source.clone(), &doc.name, false);
            }
            Event::Cursor { revision, offset } => {
                let doc = self.docs.current_mut();
                if revision == self.editor.revision
                    && let Some(byte) = self.editor.cursor(&doc.source, offset)
                {
                    doc.cursor = byte;
                }
            }
            Event::Scroll(line) => {
                if (self.minimap() || self.mode() == Mode::Split && self.preferences.linked_scroll)
                    && let Some(doc) = self.raster.document()
                {
                    let y = doc.scroll.preview(line) / document::PAGE_UNITS;
                    self.viewport.follow(y);
                }
            }
            Event::Filter(query) => self.query = query.trim().to_lowercase(),
            Event::Opened { uri, name, source } => {
                self.pending = None;
                self.docs.open(uri, name, source);
                self.activate();
            }
            Event::Saved { uri, name } => {
                if let Some(Pending::Save(snapshot, closing)) = self.pending.take() {
                    self.notice = Some(format!("Saved {name}"));
                    let old_name = self.docs.current().name.clone();
                    self.docs.saved(snapshot, uri, name);
                    let doc = self.docs.current();
                    if closing && !doc.dirty() {
                        self.docs.close();
                        self.notice = None;
                        self.activate();
                    } else if old_name != doc.name {
                        self.raster.compile(doc.source.clone(), &doc.name, false);
                    }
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
                Some(Panel::Main | Panel::Discard) => self.dispatch(Command::Dismiss, cx),
                Some(_) => self.dispatch(Command::Panel(Panel::Main), cx),
                None => host::finish(),
            },
        }
    }
}
