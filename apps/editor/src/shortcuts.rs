//! Notum's commands share a keymap across windows. The recorder and filter
//! belong to the individual settings view. Store only differences from defaults.
mod pane;
use super::*;
#[cfg(not(target_family = "wasm"))]
pub(super) use pane::Capture;
pub(super) use pane::Pane;
use std::{collections::BTreeMap, fs, rc::Rc};

type Overrides = BTreeMap<String, String>;

struct Entry {
    id: String,
    label: String,
    cmd: Cmd,
    default: String,
    key: String,
    display: String,
}

struct Registry {
    entries: Vec<Entry>,
    path: Option<PathBuf>,
    error: Option<String>,
    os: OperatingSystem,
}
impl Global for Registry {}

pub(super) fn hint(cmd: Cmd, cx: &App) -> Option<String> {
    cx.global::<Registry>()
        .entries
        .iter()
        .find(|e| e.cmd == cmd && !e.key.is_empty())
        .map(|e| e.display.clone())
}

pub(super) fn tip(label: &str, cmd: Cmd, cx: &App) -> String {
    hint(cmd, cx).map_or_else(|| label.to_owned(), |key| format!("{label}  {key}"))
}

fn source_only(cmd: Cmd) -> bool {
    matches!(
        cmd,
        Cmd::Edit(_)
            | Cmd::Fold(_)
            | Cmd::Insert(_)
            | Cmd::Emphasis(_)
            | Cmd::Suggest
            | Cmd::Definition
    )
}

// Use named commands for persistence. Snippets use their authoring name instead of a list offset.
fn identifier(cmd: Cmd, label: &str) -> String {
    use Cmd::*;
    match cmd {
        New(n) => format!("file.new.{n}"),
        Open => "file.open".into(),
        #[cfg(not(target_family = "wasm"))]
        Recover => "file.recover".into(),
        OpenProject => "file.openProject".into(),
        DownloadProject => "file.downloadProject".into(),
        PdfProfile => "export.pdfProfile".into(),
        #[cfg(not(target_family = "wasm"))]
        ReplayProject => "export.projectSettings".into(),
        #[cfg(not(target_family = "wasm"))]
        CompareProjects => "file.compareProjects".into(),
        #[cfg(target_family = "wasm")]
        ProjectAction(action) => format!("file.project.{action:?}"),
        Save(false) => "file.save".into(),
        Save(true) => "file.saveAs".into(),
        Close => "window.close".into(),
        CycleTab(false) => "tab.next".into(),
        CycleTab(true) => "tab.previous".into(),
        Settings => "settings.open".into(),
        Shortcuts => "settings.shortcuts".into(),
        Mode(mode) => format!("view.{mode:?}"),
        Sidebar => "view.sidebar".into(),
        #[cfg(not(target_family = "wasm"))]
        Explorer => "view.explorer".into(),
        Outline => "view.outline".into(),
        Link => "view.sync".into(),
        Palette(panel) => format!("palette.{panel:?}"),
        Reading(action) => format!("preview.{action:?}"),
        Format(format) => format!("preview.{format:?}"),
        Export(target) => format!("export.{}", target.suffix()),
        Problem(false) => "problem.next".into(),
        Problem(true) => "problem.previous".into(),
        Find(false) => "search.find".into(),
        Find(true) => "search.replace".into(),
        Match(false) => "search.next".into(),
        Match(true) => "search.previous".into(),
        Definition => "code.definition".into(),
        Suggest => "code.suggest".into(),
        Emphasis("**") => "format.bold".into(),
        Emphasis(_) => "format.italic".into(),
        Insert(_) => format!("insert.{}", label.to_ascii_lowercase().replace(' ', "-")),
        Size(n) => format!("view.size.{n}"),
        Edit(op) => format!("edit.{op:?}"),
        Fold(folding::Fold::Level(n)) => format!("fold.level.{n}"),
        Fold(op) => format!("fold.{op:?}"),
    }
}

fn permitted(k: &Keystroke, os: OperatingSystem) -> Result<(), String> {
    let m = k.modifiers;
    let key = k.key.as_str();
    let function = key
        .strip_prefix('f')
        .and_then(|n| n.parse::<u8>().ok())
        .is_some_and(|n| (1..=24).contains(&n));
    let primary = if os == OperatingSystem::Mac {
        m.platform
    } else {
        m.control
    };
    if key.is_empty()
        || key.contains(char::is_whitespace)
        || matches!(key, "escape" | "control" | "shift" | "alt" | "cmd" | "fn")
        || (key == "tab" && (!m.control || m.alt || m.platform))
        || !(function
            || m.control
            || m.platform
            || (m.alt && matches!(key, "up" | "down" | "left" | "right")))
    {
        return Err("Use Command or Control with a key, an Alt arrow, or a function key.".into());
    }
    if (primary
        && !m.alt
        && !m.shift
        && matches!(
            key,
            "q" | "h" | "m" | "a" | "c" | "v" | "x" | "z" | "[" | "]"
        ))
        || (primary && m.shift && key == "z")
        || (m.alt && key == "f4")
        || (os != OperatingSystem::Mac && (m.platform || (m.control && key == "y")))
    {
        return Err("Reserved for system or standard text editing shortcuts.".into());
    }
    Ok(())
}

fn catalog(os: OperatingSystem, overrides: &Overrides) -> Result<Vec<Entry>, String> {
    let defaults = commands::defaults(os);
    let mut entries = vec![];
    let mut taken = BTreeMap::new();
    for (label, cmd) in commands::list(Panel::All) {
        let id = identifier(cmd, &label);
        let default = defaults
            .iter()
            .find(|(_, c)| *c == cmd)
            .map(|(s, _)| Keystroke::parse_with_os(s, os).unwrap().unparse(os))
            .unwrap_or_default();
        let key = overrides.get(&id).unwrap_or(&default);
        let (key, display) = if key.is_empty() {
            (String::new(), String::new())
        } else {
            let stroke = Keystroke::parse_with_os(key, os)
                .map_err(|_| format!("Invalid shortcut for {label}"))?;
            permitted(&stroke, os)?;
            let key = stroke.unparse(os);
            let display = stroke.display(os).to_string();
            if let Some(other) = taken.insert(key.clone(), label.clone()) {
                return Err(format!("{display} conflicts with {other} and {label}."));
            }
            (key, display)
        };
        entries.push(Entry {
            id,
            label,
            cmd,
            default,
            key,
            display,
        });
    }
    Ok(entries)
}

fn read(path: &Path) -> Result<Overrides, String> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Overrides::new()),
        Err(e) => Err(e.to_string()),
    }
}

fn save(path: &Path, data: &Overrides) -> std::io::Result<()> {
    use std::io::Write;
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let file = fs::File::create_new(&tmp)?;
    let result = (move || {
        let mut file = file;
        file.write_all(&serde_json::to_vec_pretty(data)?)?;
        file.sync_all()
    })()
    .and_then(|()| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn toolkit(cx: &App) -> Vec<KeyBinding> {
    cx.key_bindings()
        .borrow()
        .bindings()
        .filter(|binding| {
            let action = binding.action();
            // Notum handles Find so clearing its key must also remove Kit's alias.
            !action.as_any().is::<Cmd>()
                && !action.as_any().is::<gpui_kit::component::input::Search>()
        })
        .cloned()
        .collect()
}

fn bindings(entries: &[Entry], cx: &App) -> Result<Vec<KeyBinding>, String> {
    let mut all = toolkit(cx);
    let input = KeyBindingContextPredicate::parse("Input").unwrap();
    let source = Rc::new(KeyBindingContextPredicate::parse("NotumSource").unwrap());
    for entry in entries.iter().filter(|e| !e.key.is_empty()) {
        let binding = KeyBinding::load(
            &entry.key,
            Box::new(entry.cmd),
            source_only(entry.cmd).then(|| source.clone()),
            false,
            None,
            cx,
        )
        .map_err(|e| e.to_string())?;
        if entry.key != entry.default
            && let Some(conflict) = all.iter().find(|b| {
                b.predicate().is_none_or(|p| *p == input)
                    && b.match_keystrokes(binding.keystrokes()).is_some()
            })
        {
            let action = conflict
                .action()
                .name()
                .rsplit("::")
                .next()
                .unwrap_or("editor action");
            return Err(format!(
                "{} is used by {action}. Choose another shortcut.",
                entry.display
            ));
        }
        all.push(binding);
    }
    Ok(all)
}

fn apply(keys: Vec<KeyBinding>, cx: &mut App) {
    cx.clear_key_bindings();
    cx.bind_keys(keys);
    commands::menus(cx);
}

pub(super) fn install(cx: &mut App, smoke: bool) {
    let os = cx.platform_info().os;
    let path = preferences::folder(smoke).map(|dir| dir.join("shortcuts.json"));
    let loaded = match &path {
        Some(path) => read(path),
        None if smoke => Ok(Overrides::new()),
        None => Err("No user settings folder available".to_owned()),
    };
    let prepare = |data: Overrides| {
        let entries = catalog(os, &data)?;
        let keys = bindings(&entries, cx)?;
        Ok::<_, String>((entries, keys))
    };
    let mut error = None;
    let (entries, keys) = loaded.and_then(prepare).unwrap_or_else(|e| {
        error = Some(format!("Using defaults. Could not load shortcuts. {e}"));
        prepare(Overrides::new()).expect("valid default keymap")
    });
    cx.set_global(Registry {
        entries,
        path,
        error,
        os,
    });
    apply(keys, cx);
}

// Commit a swap as one validated keymap and one preferences write.
pub(super) fn change(updates: &[(Cmd, String)], cx: &mut App) -> Result<(), String> {
    let registry = cx.global::<Registry>();
    let mut data = Overrides::new();
    if !updates.is_empty() {
        if let Some(error) = &registry.error {
            return Err(error.clone());
        }
        for entry in &registry.entries {
            let value = updates
                .iter()
                .find(|(cmd, _)| *cmd == entry.cmd)
                .map_or(&entry.key, |(_, key)| key);
            if *value != entry.default {
                data.insert(entry.id.clone(), value.clone());
            }
        }
    }
    let entries = catalog(registry.os, &data)?;
    let keys = bindings(&entries, cx)?;
    if let Some(path) = &registry.path {
        save(path, &data).map_err(|e| format!("Could not save shortcuts. {e}"))?;
    } else if registry.error.is_some() {
        return Err("No user settings folder available.".into());
    }
    let registry = cx.global_mut::<Registry>();
    registry.entries = entries;
    registry.error = None;
    apply(keys, cx);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        Cmd, OperatingSystem, Overrides, Path, catalog, commands, folding, fs, read, save,
    };
    use std::collections::HashSet;
    #[test]
    fn catalog_covers_every_default_once_on_each_platform() {
        for os in [
            OperatingSystem::Mac,
            OperatingSystem::Windows,
            OperatingSystem::Linux,
        ] {
            let entries = catalog(os, &Overrides::new()).unwrap();
            let mut names = HashSet::new();
            for entry in &entries {
                assert!(names.insert(&entry.id), "{}", entry.id);
                assert_eq!(
                    entries
                        .iter()
                        .filter(|other| other.cmd == entry.cmd)
                        .count(),
                    1
                );
            }
            assert_eq!(
                entries.iter().filter(|e| !e.key.is_empty()).count(),
                commands::defaults(os).len()
            );
        }
    }
    #[test]
    fn conflicting_and_reserved_shortcuts_leave_the_map_unchanged() {
        for key in [
            "cmd-k",
            "cmd-c",
            "cmd-q",
            "cmd-shift-z",
            "a",
            "shift-b",
            "tab",
            "escape",
            "alt-e",
            "cmd-s cmd-c",
        ] {
            let changes = Overrides::from([("format.bold".into(), key.into())]);
            assert!(catalog(OperatingSystem::Mac, &changes).is_err(), "{key}");
        }
        let changes = Overrides::from([
            ("format.bold".into(), "cmd-i".into()),
            ("format.italic".into(), "cmd-shift-b".into()),
        ]);
        assert!(catalog(OperatingSystem::Mac, &changes).is_ok());
    }
    #[test]
    fn overrides_round_trip_including_an_explicitly_cleared_key() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target")
            .join(format!("shortcut-test-{}", std::process::id()));
        let path = root.join("shortcuts.json");
        let changes = Overrides::from([
            ("format.bold".into(), "".into()),
            ("fold.level.3".into(), "cmd-shift-b".into()),
        ]);
        assert!(read(&path).unwrap().is_empty());
        save(&path, &changes).unwrap();
        let entries = catalog(OperatingSystem::Mac, &read(&path).unwrap()).unwrap();
        assert!(
            entries
                .iter()
                .any(|e| e.cmd == Cmd::Emphasis("**") && e.key.is_empty())
        );
        assert!(
            entries
                .iter()
                .any(|e| e.cmd == Cmd::Fold(folding::Fold::Level(3)) && e.key == "cmd-shift-b")
        );
        save(&path, &Overrides::new()).unwrap();
        assert!(read(&path).unwrap().is_empty());
        fs::write(&path, b"{bad").unwrap();
        assert!(read(&path).is_err());
        fs::remove_file(path).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
