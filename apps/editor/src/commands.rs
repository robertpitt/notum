//! One set of actions for native menus, keyboard bindings and the palette.
use super::*;
use gpui_kit::component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};
use notum_ide::authoring::{BLOCKS, TEXT};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Panel {
    All,
    More,
    Documents,
    #[cfg(target_family = "wasm")]
    Projects,
    Outline,
    Line,
    Problems,
    Insert,
    Export,
    Latex,
    #[cfg(not(target_family = "wasm"))]
    Publication(publication::Field),
    Tools,
}

#[derive(Clone, Copy, Debug, PartialEq, gpui_kit::Action)]
#[action(namespace=notum, no_json)]
pub(super) enum Cmd {
    New(usize),
    Open,
    OpenProject,
    DownloadProject,
    PdfProfile,
    #[cfg(not(target_family = "wasm"))]
    ReplayProject,
    #[cfg(not(target_family = "wasm"))]
    CompareProjects,
    #[cfg(target_family = "wasm")]
    ProjectAction(browser::Action),
    Save(bool),
    #[cfg(not(target_family = "wasm"))]
    Recover,
    Close,
    CycleTab(bool),
    Settings,
    Shortcuts,
    Edit(line_edit::Edit),
    Fold(folding::Fold),
    Mode(super::Mode),
    Sidebar,
    #[cfg(not(target_family = "wasm"))]
    Explorer,
    Outline,
    Link,
    Palette(Panel),
    Format(preview::Format),
    Reading(ui::ReadingAction),
    Export(files::ExportTarget),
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

/// Commands that belong to the application or its window. Their keys are fixed
/// by the platform, so they stay out of the palette and the shortcut editor.
#[derive(Clone, Copy, Debug, PartialEq, gpui_kit::Action)]
#[action(namespace=notum, no_json)]
pub(super) enum System {
    Quit,
    Hide,
    HideOthers,
    ShowAll,
    Minimize,
    Zoom,
}

// A native menu draws a separator between groups. The palette joins them.
type Groups = &'static [&'static [(&'static str, Cmd)]];
const fn template(index: usize) -> (&'static str, Cmd) {
    (ui::TEMPLATES[index].label, New(index))
}
const FILE: Groups = &[
    &[
        template(ui::BLANK),
        template(ui::MARKDOWN),
        template(ui::ARTICLE),
        template(ui::PAPER),
    ],
    &[
        ("Open…", Open),
        ("Open project (.notum-project)…", OpenProject),
        template(ui::DOCUMENTATION),
        template(ui::KITCHEN_SYNC),
        template(ui::FOLD),
        template(ui::GRAPHICS),
    ],
    #[cfg(not(target_family = "wasm"))]
    &[
        ("Save", Save(false)),
        ("Save As…", Save(true)),
        ("Recover draft…", Recover),
    ],
    #[cfg(target_family = "wasm")]
    &[
        (
            "Open project folder…",
            ProjectAction(browser::Action::Folder),
        ),
        (
            "Open offline project…",
            ProjectAction(browser::Action::Restore),
        ),
        (
            "Save project offline",
            ProjectAction(browser::Action::Store),
        ),
        ("Edit project file…", ProjectAction(browser::Action::Edit)),
        ("Download source", Save(false)),
    ],
    #[cfg(target_family = "wasm")]
    &[
        ("Download project…", DownloadProject),
        (
            "Compare project changes…",
            ProjectAction(browser::Action::Compare),
        ),
        (
            "Build from project settings…",
            ProjectAction(browser::Action::Replay),
        ),
        (
            "Compile LaTeX offline…",
            ProjectAction(browser::Action::Typeset),
        ),
    ],
    #[cfg(not(target_family = "wasm"))]
    &[
        ("Export project…", DownloadProject),
        ("Compare project changes…", CompareProjects),
    ],
    &[("Close Tab", Close)],
];
const VIEW: Groups = &[
    &[
        ("Write", Cmd::Mode(super::Mode::Write)),
        ("Split", Cmd::Mode(super::Mode::Split)),
        ("Read", Cmd::Mode(super::Mode::Read)),
    ],
    &[
        ("Next tab", CycleTab(false)),
        ("Previous tab", CycleTab(true)),
    ],
    &[
        ("Toggle sidebar", Sidebar),
        #[cfg(not(target_family = "wasm"))]
        ("Show explorer", Explorer),
        ("Toggle outline", Outline),
        ("Link or unlink scrolling", Link),
    ],
    &[
        ("Increase text size", Size(1)),
        ("Decrease text size", Size(-1)),
        ("Reset text size", Size(0)),
    ],
];
const PREFERENCES: &[(&str, Cmd)] = &[("Settings…", Settings), ("Shortcuts…", Shortcuts)];
const TOOLS: Groups = &[
    &[
        ("Search and commands", Palette(Panel::All)),
        ("Go to line…", Palette(Panel::Line)),
        ("Search outline…", Palette(Panel::Outline)),
    ],
    &[
        ("Find in source", Find(false)),
        ("Find and replace", Find(true)),
        ("Next match", Match(false)),
        ("Previous match", Match(true)),
    ],
    &[
        ("Problems and quick fixes", Palette(Panel::Problems)),
        ("Next problem", Problem(false)),
        ("Previous problem", Problem(true)),
        ("Go to definition", Definition),
    ],
];
use folding::Fold as F;
use line_edit::Edit as E;
const EDITING: Groups = &[
    &[
        ("Toggle line comment", Edit(E::ToggleComment)),
        ("Select next occurrence", Edit(E::SelectNext)),
        ("Select all occurrences", Edit(E::SelectAllMatches)),
        ("Select line", Edit(E::SelectLine)),
        ("Delete line", Edit(E::DeleteLine)),
    ],
    &[
        ("Move lines up", Edit(E::MoveUp)),
        ("Move lines down", Edit(E::MoveDown)),
        ("Duplicate lines up", Edit(E::DuplicateUp)),
        ("Duplicate lines down", Edit(E::DuplicateDown)),
    ],
    &[
        ("Fold current block", Fold(F::Current)),
        ("Unfold current block", Fold(F::OpenCurrent)),
        ("Fold all", Fold(F::All)),
        ("Unfold all", Fold(F::OpenAll)),
    ],
    &[
        ("Fold level 1", Fold(F::Level(1))),
        ("Fold level 2", Fold(F::Level(2))),
        ("Fold level 3", Fold(F::Level(3))),
        ("Fold level 4", Fold(F::Level(4))),
        ("Fold level 5", Fold(F::Level(5))),
        ("Fold level 6", Fold(F::Level(6))),
    ],
];
const INSERT: &[(&str, Cmd)] = &[
    ("Suggest", Suggest),
    ("Bold", Emphasis("**")),
    ("Italic", Emphasis("*")),
];
use files::ExportTarget::{File, Images, Project};
use notum_latex::Template;
use notum_publish::ImageFormat;
const EXPORT: &[(&str, Cmd)] = &[
    ("Export PDF…", Export(File("pdf"))),
    ("Export PDF profile…", PdfProfile),
    #[cfg(not(target_family = "wasm"))]
    ("Build from project settings…", ReplayProject),
    ("Export HTML…", Export(File("html"))),
    (
        "Export LaTeX project (.zip)…",
        Export(Project(Template::Article)),
    ),
    (
        "Export IEEE conference LaTeX (.zip)…",
        Export(Project(Template::Ieee)),
    ),
    (
        "Export ACM conference LaTeX (.zip)…",
        Export(Project(Template::Acm)),
    ),
    ("Configure LaTeX export…", Palette(Panel::Latex)),
    ("Export LaTeX source (.tex)…", Export(File("tex"))),
    ("Export current SVG page…", Export(File("svg"))),
    ("Export current PNG page…", Export(File("png"))),
    (
        "Export all SVG pages (.zip)…",
        Export(Images(ImageFormat::Svg)),
    ),
    (
        "Export all PNG pages (.zip)…",
        Export(Images(ImageFormat::Png)),
    ),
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
    #[cfg(target_family = "wasm")]
    if panel == Panel::Projects {
        entries.extend(FILE.concat().into_iter().filter(|(_, cmd)| {
            matches!(
                cmd,
                Open | OpenProject | ProjectAction(_) | DownloadProject | Save(_)
            )
        }));
    }
    if panel == Panel::More {
        // Keep common actions at the top without changing palette search order.
        entries.extend([
            template(ui::BLANK),
            ("Open…", Open),
            ("Documents…", Palette(Panel::Documents)),
            #[cfg(target_family = "wasm")]
            ("Download source", Save(false)),
            #[cfg(not(target_family = "wasm"))]
            ("Save", Save(false)),
            ("Export…", Palette(Panel::Export)),
            template(ui::DOCUMENTATION),
            #[cfg(target_family = "wasm")]
            ("Projects…", Palette(Panel::Projects)),
        ]);
        entries.extend(VIEW[0]);
        use ui::ReadingAction as Read;
        entries.extend([
            ("Previous page", Reading(Read::Previous)),
            ("Next page", Reading(Read::Next)),
            ("Outline…", Reading(Read::Outline)),
            ("Zoom out", Reading(Read::Smaller)),
            ("Zoom in", Reading(Read::Larger)),
            ("Fit width", Reading(Read::Fit)),
        ]);
        entries.extend([
            ("Toggle sidebar", Sidebar),
            ("Insert…", Palette(Panel::Insert)),
            ("Editing tools…", Palette(Panel::Tools)),
            ("Link or unlink scrolling", Link),
            ("Settings…", Settings),
            ("All commands…", Palette(Panel::All)),
        ]);
    }
    if all {
        entries.extend(FILE.concat());
        entries.push(("References and citations…", Palette(Panel::Insert)));
        entries.push(("Export options…", Palette(Panel::Export)));
        entries.push(("Editing tools…", Palette(Panel::Tools)));
    }
    if all || panel == Panel::Tools {
        entries.extend(TOOLS.concat());
        entries.extend(
            EDITING
                .concat()
                .into_iter()
                .filter(|(_, cmd)| !cfg!(target_family = "wasm") || !matches!(cmd, Fold(_))),
        );
        entries.extend(VIEW.concat());
        entries.extend(PREFERENCES);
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
    if all || matches!(panel, Panel::Tools | Panel::More) {
        entries.extend(preview::FORMATS.map(|f| (format!("Preview {}", f.label()), Format(f))));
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

/// Bind the platform's own shortcuts before Notum's keymap loads, so the
/// shortcut editor reports a conflict instead of replacing one.
pub(super) fn install(cx: &mut App) {
    // Kit selects input shortcuts at compile time. Wasm needs the host OS.
    #[cfg(target_family = "wasm")]
    if cx.platform_info().is_mac() {
        cx.bind_keys([
            KeyBinding::new("cmd-z", Undo, Some("Input")),
            KeyBinding::new("cmd-shift-z", Redo, Some("Input")),
            KeyBinding::new("cmd-a", SelectAll, Some("Input")),
            KeyBinding::new("cmd-c", Copy, Some("Input")),
            KeyBinding::new("cmd-x", Cut, Some("Input")),
            KeyBinding::new("cmd-v", Paste, Some("Input")),
        ]);
    }
    if cfg!(target_os = "macos") {
        cx.bind_keys([
            KeyBinding::new("cmd-q", System::Quit, None),
            KeyBinding::new("cmd-h", System::Hide, None),
            KeyBinding::new("cmd-alt-h", System::HideOthers, None),
            KeyBinding::new("cmd-m", System::Minimize, None),
        ]);
    } else {
        cx.bind_keys([KeyBinding::new("ctrl-q", System::Quit, None)]);
    }
    cx.on_action(|action: &System, cx| {
        let action = *action;
        // The active window is borrowed until its own dispatch has finished.
        cx.defer(move |cx| match action {
            System::Quit => tabs::quit(cx),
            System::Hide => cx.hide(),
            System::HideOthers => cx.hide_other_apps(),
            System::ShowAll => cx.unhide_other_apps(),
            System::Minimize | System::Zoom => {
                if let Some(window) = cx.active_window() {
                    let _ = window.update(cx, |_, w, _| {
                        if action == System::Zoom {
                            w.zoom_window();
                        } else {
                            w.minimize_window();
                        }
                    });
                }
            }
        });
    });
}

fn grouped(groups: impl IntoIterator<Item = Vec<MenuItem>>) -> Vec<MenuItem> {
    let mut items = vec![];
    for group in groups {
        if !items.is_empty() {
            items.push(MenuItem::Separator);
        }
        items.extend(group);
    }
    items
}

pub(super) fn menus(cx: &mut App) {
    let item = |(label, cmd): (&'static str, Cmd)| MenuItem::action(label, cmd);
    let group = |entries: &&[(&'static str, Cmd)]| entries.iter().copied().map(item).collect();
    let mut app = vec![group(&PREFERENCES)];
    if cfg!(target_os = "macos") {
        app.push(vec![
            MenuItem::action("Hide Notum", System::Hide),
            MenuItem::action("Hide Others", System::HideOthers),
            MenuItem::action("Show All", System::ShowAll),
        ]);
    }
    app.push(vec![MenuItem::action("Quit Notum", System::Quit)]);
    let mut file: Vec<Vec<MenuItem>> = FILE.iter().map(group).collect();
    file.insert(FILE.len() - 1, group(&EXPORT));
    let edit = [
        vec![
            MenuItem::action("Undo", Undo),
            MenuItem::action("Redo", Redo),
        ],
        vec![
            MenuItem::action("Cut", Cut),
            MenuItem::action("Copy", Copy),
            MenuItem::action("Paste", Paste),
            MenuItem::action("Select All", SelectAll),
        ],
    ];
    let formats = preview::FORMATS
        .map(|f| MenuItem::action(format!("Preview {}", f.label()), Format(f)))
        .into();
    let mut menus = vec![
        Menu::new("Notum").items(grouped(app)),
        Menu::new("File").items(grouped(file)),
        Menu::new("Edit").items(grouped(edit.into_iter().chain(TOOLS.iter().map(group)))),
        Menu::new("Code").items(grouped(EDITING.iter().map(group))),
        Menu::new("Insert").items(insertions().map(item).chain([MenuItem::action(
            "References and citations…",
            Palette(Panel::Insert),
        )])),
        Menu::new("View").items(grouped(VIEW.iter().map(group).chain([formats]))),
    ];
    if cfg!(target_os = "macos") {
        // AppKit adds the open windows to a menu with this name.
        menus.push(Menu::new("Window").items([
            MenuItem::action("Minimize", System::Minimize),
            MenuItem::action("Zoom", System::Zoom),
        ]));
    }
    cx.set_menus(menus);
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
            #[cfg(not(target_family = "wasm"))]
            Recover => self.recover(window, cx),
            OpenProject => self.open_project(cx),
            DownloadProject => self.share_project(cx),
            PdfProfile => self.export_profile(window, cx),
            #[cfg(not(target_family = "wasm"))]
            ReplayProject => self.replay_project(window, cx),
            #[cfg(not(target_family = "wasm"))]
            CompareProjects => self.compare_projects(window, cx),
            #[cfg(target_family = "wasm")]
            ProjectAction(action) => self.browser_action(action, window, cx),
            Save(choose) => self.save(choose, window, cx).detach(),
            Close => cx.emit(TabRequest::Close(cx.entity_id())),
            CycleTab(previous) => cx.emit(TabRequest::Cycle(previous)),
            Settings => self.toggle_settings(window, cx),
            Shortcuts => self.open_shortcuts(window, cx),
            Edit(op) => self.line_edit(op, window, cx),
            Fold(op) => self.fold(op, cx),
            Cmd::Mode(mode) => self.set_mode(mode, window, cx),
            Sidebar => self.toggle_sidebar(cx),
            #[cfg(not(target_family = "wasm"))]
            Explorer => self.show_explorer(cx),
            Outline => self.toggle_outline(cx),
            Link => self.toggle_sync(cx),
            Palette(panel) => self.show_palette(panel, window, cx),
            Reading(ui::ReadingAction::Outline) => self.show_palette(Panel::Outline, window, cx),
            Reading(item) => {
                use ui::ReadingAction::*;
                if self.mode == super::Mode::Write {
                    self.set_mode(super::Mode::Split, window, cx);
                }
                self.preview.update(cx, |view, cx| match item {
                    Previous => view.jump(view.current_page().saturating_sub(1), cx),
                    Next => view.jump(view.current_page() + 1, cx),
                    Smaller => view.set_zoom(view.zoom() / 1.25, cx),
                    Larger => view.set_zoom(view.zoom() * 1.25, cx),
                    Fit => view.set_zoom(1., cx),
                    Outline => unreachable!(),
                });
            }
            Format(f) => {
                if self.mode == super::Mode::Write {
                    self.set_mode(super::Mode::Split, window, cx);
                }
                self.preview
                    .update(cx, |view, cx| view.choose_format(f, cx));
            }
            Export(target) => self.export(target, cx),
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
            Size(step) => self.step_text_size(step, cx),
        }
    }
}
