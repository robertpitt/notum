//! One set of actions for native menus, keyboard bindings and the palette.
use super::*;
use gpui_kit::component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};
use notum_ide::authoring::{BLOCKS, TEXT};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Panel {
    All,
    Outline,
    Line,
    Problems,
    Insert,
    Export,
    Tools,
}

#[derive(Clone, Copy, Debug, PartialEq, gpui_kit::Action)]
#[action(namespace=notum, no_json)]
pub(super) enum Cmd {
    New(usize),
    Open,
    Save(bool),
    Close,
    CycleTab(bool),
    Settings,
    Shortcuts,
    Edit(line_edit::Edit),
    Fold(folding::Fold),
    Mode(super::Mode),
    Sidebar,
    Explorer,
    Outline,
    Link,
    Palette(Panel),
    Format(preview::Format),
    Export(&'static str),
    Problem(bool),
    Find(bool),
    Match(bool),
    Definition,
    Suggest,
    Emphasis(&'static str),
    Insert(usize),
    Size(i32),
}
use Cmd::*;
const FILE: &[(&str, Cmd)] = &[
    ("New blank document", New(0)),
    ("New Markdown document", New(tabs::MARKDOWN)),
    ("New article", New(1)),
    ("New two-column paper", New(2)),
    ("Kitchen Sync", New(3)),
    ("Fold example", New(4)),
    ("Graphics example", New(5)),
    ("Open…", Open),
    ("Save", Save(false)),
    ("Save As…", Save(true)),
    ("Close Tab", Close),
];
const VIEW: &[(&str, Cmd)] = &[
    ("Write", Cmd::Mode(super::Mode::Write)),
    ("Split", Cmd::Mode(super::Mode::Split)),
    ("Read", Cmd::Mode(super::Mode::Read)),
    ("Next tab", CycleTab(false)),
    ("Previous tab", CycleTab(true)),
    ("Toggle sidebar", Sidebar),
    ("Show explorer", Explorer),
    ("Toggle outline", Outline),
    ("Link or unlink scrolling", Link),
    ("Increase text size", Size(1)),
    ("Decrease text size", Size(-1)),
    ("Reset text size", Size(0)),
    ("Settings…", Settings),
    ("Shortcuts…", Shortcuts),
];
const TOOLS: &[(&str, Cmd)] = &[
    ("Search and commands", Palette(Panel::All)),
    ("Go to line…", Palette(Panel::Line)),
    ("Search outline…", Palette(Panel::Outline)),
    ("Find in source", Find(false)),
    ("Find and replace", Find(true)),
    ("Next match", Match(false)),
    ("Previous match", Match(true)),
    ("Problems and quick fixes", Palette(Panel::Problems)),
    ("Next problem", Problem(false)),
    ("Previous problem", Problem(true)),
    ("Go to definition", Definition),
];
use folding::Fold as F;
use line_edit::Edit as E;
const EDITING: &[(&str, Cmd)] = &[
    ("Toggle line comment", Edit(E::ToggleComment)),
    ("Select next occurrence", Edit(E::SelectNext)),
    ("Select all occurrences", Edit(E::SelectAllMatches)),
    ("Select line", Edit(E::SelectLine)),
    ("Delete line", Edit(E::DeleteLine)),
    ("Move lines up", Edit(E::MoveUp)),
    ("Move lines down", Edit(E::MoveDown)),
    ("Duplicate lines up", Edit(E::DuplicateUp)),
    ("Duplicate lines down", Edit(E::DuplicateDown)),
    ("Fold current block", Fold(F::Current)),
    ("Unfold current block", Fold(F::OpenCurrent)),
    ("Fold all", Fold(F::All)),
    ("Unfold all", Fold(F::OpenAll)),
    ("Fold level 1", Fold(F::Level(1))),
    ("Fold level 2", Fold(F::Level(2))),
    ("Fold level 3", Fold(F::Level(3))),
    ("Fold level 4", Fold(F::Level(4))),
    ("Fold level 5", Fold(F::Level(5))),
    ("Fold level 6", Fold(F::Level(6))),
];
const INSERT: &[(&str, Cmd)] = &[
    ("Suggest", Suggest),
    ("Bold", Emphasis("**")),
    ("Italic", Emphasis("*")),
];
const EXPORT: &[(&str, Cmd)] = &[
    ("Export PDF…", Export("pdf")),
    ("Export HTML…", Export("html")),
    ("Export current SVG page…", Export("svg")),
];

fn insertions() -> impl Iterator<Item = (&'static str, Cmd)> {
    INSERT.iter().copied().chain(
        TEXT.iter()
            .chain(BLOCKS)
            .enumerate()
            .map(|(i, (label, _, _))| (*label, Insert(i))),
    )
}

pub(super) fn list(panel: Panel) -> Vec<(String, Cmd)> {
    let mut entries = vec![];
    let all = panel == Panel::All;
    if all {
        entries.extend(FILE);
        entries.push(("References and citations…", Palette(Panel::Insert)));
        entries.push(("Export options…", Palette(Panel::Export)));
        entries.push(("Editing tools…", Palette(Panel::Tools)));
    }
    if all || panel == Panel::Tools {
        entries.extend(TOOLS);
        entries.extend(EDITING);
        entries.extend(VIEW);
    }
    if all || panel == Panel::Export {
        entries.extend(EXPORT);
    }
    if all || panel == Panel::Insert {
        entries.extend(insertions());
    }
    let mut entries: Vec<_> = entries
        .into_iter()
        .map(|(label, cmd): (&str, Cmd)| (label.to_owned(), cmd))
        .collect();
    if all || panel == Panel::Tools {
        entries.extend(preview::Format::ALL.map(|f| (format!("Preview {}", f.label()), Format(f))));
    }
    entries
}

pub(super) fn defaults(os: OperatingSystem) -> Vec<(&'static str, Cmd)> {
    macro_rules! shortcut {
        ($key:literal) => {
            if os == OperatingSystem::Mac {
                concat!("cmd-", $key)
            } else {
                concat!("ctrl-", $key)
            }
        };
    }
    vec![
        (shortcut!("n"), New(0)),
        (shortcut!("o"), Open),
        (shortcut!("s"), Save(false)),
        (shortcut!("shift-s"), Save(true)),
        (shortcut!("w"), Close),
        ("ctrl-tab", CycleTab(false)),
        ("ctrl-shift-tab", CycleTab(true)),
        (shortcut!("b"), Sidebar),
        (shortcut!("shift-l"), Link),
        (shortcut!("shift-o"), Palette(Panel::Outline)),
        (shortcut!("1"), Cmd::Mode(super::Mode::Write)),
        (shortcut!("2"), Cmd::Mode(super::Mode::Split)),
        (shortcut!("3"), Cmd::Mode(super::Mode::Read)),
        (shortcut!("k"), Palette(Panel::All)),
        (shortcut!("g"), Palette(Panel::Line)),
        (shortcut!(","), Settings),
        (shortcut!("shift-b"), Emphasis("**")),
        (shortcut!("i"), Emphasis("*")),
        (shortcut!("f"), Find(false)),
        (shortcut!("alt-f"), Find(true)),
        ("f3", Match(false)),
        ("shift-f3", Match(true)),
        ("f8", Problem(false)),
        ("shift-f8", Problem(true)),
        ("f12", Definition),
        ("ctrl-space", Suggest),
        (shortcut!("="), Size(1)),
        (shortcut!("-"), Size(-1)),
        (shortcut!("0"), Size(0)),
        (shortcut!("/"), Edit(E::ToggleComment)),
        (shortcut!("d"), Edit(E::SelectNext)),
        (shortcut!("l"), Edit(E::SelectLine)),
        (shortcut!("shift-k"), Edit(E::DeleteLine)),
        ("alt-up", Edit(E::MoveUp)),
        ("alt-down", Edit(E::MoveDown)),
        (
            if os == OperatingSystem::Linux {
                "ctrl-alt-shift-up"
            } else {
                "alt-shift-up"
            },
            Edit(E::DuplicateUp),
        ),
        (
            if os == OperatingSystem::Linux {
                "ctrl-alt-shift-down"
            } else {
                "alt-shift-down"
            },
            Edit(E::DuplicateDown),
        ),
        (
            if os == OperatingSystem::Mac {
                "cmd-ctrl-g"
            } else {
                "ctrl-alt-shift-d"
            },
            Edit(E::SelectAllMatches),
        ),
        (
            if os == OperatingSystem::Mac {
                "cmd-alt-["
            } else {
                "ctrl-shift-["
            },
            Fold(F::Current),
        ),
        (
            if os == OperatingSystem::Mac {
                "cmd-alt-]"
            } else {
                "ctrl-shift-]"
            },
            Fold(F::OpenCurrent),
        ),
        (shortcut!("alt-shift-["), Fold(F::All)),
        (shortcut!("alt-shift-]"), Fold(F::OpenAll)),
    ]
}

pub(super) fn menus(cx: &mut App) {
    let item = |(label, cmd): (&'static str, Cmd)| MenuItem::action(label, cmd);
    cx.set_menus([
        Menu::new("Notum").items([
            MenuItem::action("Settings…", Settings),
            MenuItem::action("Shortcuts…", Shortcuts),
        ]),
        Menu::new("File").items(FILE.iter().chain(EXPORT).copied().map(item)),
        Menu::new("Edit").items(
            [
                MenuItem::action("Undo", Undo),
                MenuItem::action("Redo", Redo),
                MenuItem::Separator,
                MenuItem::action("Cut", Cut),
                MenuItem::action("Copy", Copy),
                MenuItem::action("Paste", Paste),
                MenuItem::action("Select All", SelectAll),
            ]
            .into_iter()
            .chain(TOOLS.iter().copied().map(item)),
        ),
        Menu::new("Code").items(EDITING.iter().copied().map(item)),
        Menu::new("Insert").items(insertions().map(item).chain([MenuItem::action(
            "References and citations…",
            Palette(Panel::Insert),
        )])),
        Menu::new("View").items(
            VIEW.iter().copied().map(item).chain(
                preview::Format::ALL
                    .map(|f| MenuItem::action(format!("Preview {}", f.label()), Format(f))),
            ),
        ),
    ]);
}

impl Workspace {
    pub(super) fn run(&mut self, cmd: &Cmd, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.is_some() {
            self.hide_palette(window, cx);
        }
        if self.sidebar.settings_open() && !matches!(cmd, Settings | Shortcuts | Close) {
            self.close_settings(window, cx);
        }
        if matches!(
            cmd,
            Insert(_) | Emphasis(_) | Edit(_) | Fold(_) | Definition | Find(_) | Match(_) | Suggest
        ) {
            if self.mode == super::Mode::Read {
                self.set_mode(super::Mode::Split, window, cx);
            }
            cx.focus_view(&self.editor, window);
        }
        match *cmd {
            New(n) => self.open_template(n, cx),
            Open => self.open(cx),
            Save(choose) => self.save(choose, window, cx),
            Close => cx.emit(TabRequest::Close(cx.entity_id())),
            CycleTab(previous) => cx.emit(TabRequest::Cycle(previous)),
            Settings => self.toggle_settings(window, cx),
            Shortcuts => self.open_shortcuts(window, cx),
            Edit(op) => self.line_edit(op, window, cx),
            Fold(op) => self.fold(op, cx),
            Cmd::Mode(mode) => self.set_mode(mode, window, cx),
            Sidebar => self.toggle_sidebar(cx),
            Explorer => self.show_explorer(cx),
            Outline => self.toggle_outline(cx),
            Link => self.toggle_sync(cx),
            Palette(panel) => self.show_palette(panel, window, cx),
            Format(f) => {
                if self.mode == super::Mode::Write {
                    self.set_mode(super::Mode::Split, window, cx);
                }
                self.preview.update(cx, |view, cx| view.set_format(f, cx));
            }
            Export(ext) => self.export(ext, cx),
            Problem(back) => self.problem(back, window, cx),
            Find(replace) => self
                .editor
                .update(cx, |editor, cx| editor.open_search(replace, cx)),
            Match(back) => self.editor.update(cx, |editor, cx| {
                if back {
                    editor.previous_search_match(cx);
                } else {
                    editor.next_search_match(cx);
                }
            }),
            Definition => self.definition(self.editor.read(cx).cursor(), window, cx),
            Suggest => self
                .editor
                .update(cx, |editor, cx| editor.show_completions(window, cx)),
            Emphasis(mark) => self.emphasis(mark, window, cx),
            Insert(index) => self.insert_example(index, window, cx),
            Size(step) => {
                self.font_size = if step == 0 {
                    14.
                } else {
                    (self.font_size + step as f32).clamp(10., 28.)
                };
                cx.notify();
            }
        }
    }
}
