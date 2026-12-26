//! Preferences and recent files outlive the window. Each has a small JSON file
//! beside the shortcut overrides. The smoke test keeps both in memory.
use super::*;
use preview::Format;
use serde_json::{Map, Value, json};
use std::{fs, io, io::Write, ops::RangeInclusive};

pub(super) const TEXT_SIZE: RangeInclusive<f32> = 10.0..=30.0;
pub(super) const COMPILE_DELAY: RangeInclusive<u64> = 0..=1000;
const RECENT: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Preferences {
    pub font_size: f32,
    pub word_count: bool,
    pub hover_help: bool,
    pub linked_scroll: bool,
    pub compile_delay: u64,
    pub format: Format,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            font_size: 14.,
            word_count: true,
            hover_help: true,
            linked_scroll: false,
            compile_delay: 0,
            format: Format::default(),
        }
    }
}

impl Preferences {
    // A value that is missing, damaged or meant for another platform falls
    // back on its own, without discarding the rest.
    fn parse(data: &Map<String, Value>) -> Self {
        let base = Self::default();
        let flag = |key: &str, or| data.get(key).and_then(Value::as_bool).unwrap_or(or);
        Self {
            font_size: data
                .get("textSize")
                .and_then(Value::as_f64)
                .map_or(base.font_size, |n| {
                    (n.round() as f32).clamp(*TEXT_SIZE.start(), *TEXT_SIZE.end())
                }),
            word_count: flag("wordCount", base.word_count),
            hover_help: flag("hoverDocumentation", base.hover_help),
            linked_scroll: flag("linkedScrolling", base.linked_scroll),
            compile_delay: data
                .get("previewDelay")
                .and_then(Value::as_u64)
                .map_or(base.compile_delay, |n| {
                    n.clamp(*COMPILE_DELAY.start(), *COMPILE_DELAY.end())
                }),
            format: data
                .get("outputFormat")
                .and_then(Value::as_str)
                .and_then(|name| Format::ALL.into_iter().find(|f| f.label() == name))
                .unwrap_or(base.format),
        }
    }

    fn entries(&self) -> [(&'static str, Value); 6] {
        [
            ("textSize", json!(self.font_size as u32)),
            ("wordCount", json!(self.word_count)),
            ("hoverDocumentation", json!(self.hover_help)),
            ("linkedScrolling", json!(self.linked_scroll)),
            ("previewDelay", json!(self.compile_delay)),
            ("outputFormat", json!(self.format.label())),
        ]
    }
}

#[derive(Default)]
struct Store {
    folder: Option<PathBuf>,
    current: Preferences,
    recent: Vec<PathBuf>,
    error: Option<String>,
}
impl Global for Store {}

fn load<T: Default>(path: &Path, parse: impl FnOnce(Value) -> Option<T>) -> Result<T, String> {
    let data = match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| e.to_string())?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(T::default()),
        Err(e) => return Err(e.to_string()),
    };
    parse(data).ok_or_else(|| "Unexpected contents.".into())
}

fn load_settings(folder: &Path) -> Result<Map<String, Value>, String> {
    load(&folder.join("settings.json"), |data| match data {
        Value::Object(data) => Some(data),
        _ => None,
    })
}

fn load_recent(folder: &Path) -> Result<Vec<PathBuf>, String> {
    load(&folder.join("recent.json"), |data| {
        let paths = data.as_array()?.iter().filter_map(Value::as_str);
        Some(paths.map(PathBuf::from).take(RECENT).collect())
    })
}

// Replace the file in one step, so another editor never reads half of it.
fn save(path: &Path, data: &Value) -> io::Result<()> {
    let folder = path.parent().unwrap();
    fs::create_dir_all(folder)?;
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    file.write_all(&serde_json::to_vec_pretty(data)?)?;
    file.persist(path)?;
    Ok(())
}

impl Store {
    fn open(folder: Option<PathBuf>) -> Self {
        let mut store = Self::default();
        if let Some(folder) = &folder {
            match load_settings(folder) {
                Ok(data) => store.current = Preferences::parse(&data),
                Err(e) => {
                    store.error = Some(format!("Using defaults. Could not load settings. {e}"))
                }
            }
            // A damaged list is only a lost convenience. The next file replaces it.
            store.recent = load_recent(folder).unwrap_or_default();
        }
        store.folder = folder;
        store
    }

    fn change(&mut self, change: impl FnOnce(&mut Preferences)) {
        let before = self.current.entries();
        change(&mut self.current);
        let changed: Vec<_> = self
            .current
            .entries()
            .into_iter()
            .zip(before)
            .filter(|(new, old)| new != old)
            .map(|((key, value), _)| (key.to_owned(), value))
            .collect();
        let Some(folder) = self.folder.as_ref().filter(|_| !changed.is_empty()) else {
            return;
        };
        // Another editor may have changed a different preference, and a later
        // version may have added one. Only write what changed here.
        let mut data = load_settings(folder).unwrap_or_default();
        data.extend(changed);
        self.error = save(&folder.join("settings.json"), &data.into())
            .err()
            .map(|e| format!("Could not save settings. {e}"));
    }

    fn change_recent(&mut self, change: impl FnOnce(&mut Vec<PathBuf>)) {
        if let Some(folder) = &self.folder {
            // Start from the files that another editor has opened since.
            let mut recent = load_recent(folder).unwrap_or_default();
            for path in self.recent.drain(..) {
                if !recent.contains(&path) {
                    recent.push(path);
                }
            }
            self.recent = recent;
        }
        change(&mut self.recent);
        self.recent.truncate(RECENT);
        if let Some(folder) = &self.folder {
            let paths: Vec<_> = self.recent.iter().filter_map(|p| p.to_str()).collect();
            if let Err(e) = save(&folder.join("recent.json"), &json!(paths)) {
                self.error = Some(format!("Could not save recent files. {e}"));
            }
        }
    }

    fn remember(&mut self, path: PathBuf) {
        self.change_recent(|recent| {
            recent.retain(|p| *p != path);
            recent.insert(0, path);
        });
    }

    #[cfg(not(target_family = "wasm"))]
    fn forget(&mut self, path: &Path) {
        if self.recent.iter().any(|p| p == path) {
            self.change_recent(|recent| recent.retain(|p| p != path));
        }
    }
}

/// The smoke test must neither depend on the user's files nor change them.
pub(super) fn folder(smoke: bool) -> Option<PathBuf> {
    (!smoke)
        .then(|| dirs::config_dir().map(|dir| dir.join("Notum/Editor")))
        .flatten()
}

pub(super) fn install(cx: &mut App, smoke: bool) {
    cx.set_global(Store::open(folder(smoke)));
}

pub(super) fn current(cx: &App) -> Preferences {
    cx.global::<Store>().current
}

/// Record a choice for later documents and launches.
pub(super) fn change(cx: &mut App, change: impl FnOnce(&mut Preferences)) {
    cx.global_mut::<Store>().change(change);
}

pub(super) fn error(cx: &App) -> Option<String> {
    cx.global::<Store>().error.clone()
}

#[cfg(not(target_family = "wasm"))]
pub(super) fn recent(cx: &App) -> Vec<PathBuf> {
    cx.global::<Store>().recent.clone()
}

pub(super) fn remember(path: PathBuf, cx: &mut App) {
    cx.global_mut::<Store>().remember(path);
}

#[cfg(not(target_family = "wasm"))]
pub(super) fn forget(path: &Path, cx: &mut App) {
    cx.global_mut::<Store>().forget(path);
}

#[cfg(test)]
mod tests {
    use super::{Format, Path, PathBuf, Preferences, RECENT, Store, Value, fs};

    fn open(folder: &Path) -> Store {
        Store::open(Some(folder.join("Notum/Editor")))
    }

    fn settings(folder: &Path) -> Value {
        serde_json::from_slice(&fs::read(folder.join("Notum/Editor/settings.json")).unwrap())
            .unwrap()
    }

    #[test]
    fn live_preview_is_the_default_and_explicit_delays_survive_relaunch() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        assert_eq!(store.current.compile_delay, 0);
        store.change(|p| p.compile_delay = 100);
        let mut store = open(root.path());
        assert_eq!(store.current.compile_delay, 100);
        store.change(|p| p.compile_delay = 0);
        assert_eq!(open(root.path()).current.compile_delay, 0);
    }

    #[test]
    fn preferences_return_in_the_next_session() {
        let root = tempfile::tempdir().unwrap();
        let mut store = open(root.path());
        assert_eq!(store.current, Preferences::default());
        assert!(store.error.is_none(), "a first launch is not an error");
        store.change(|p| p.font_size = 14.);
        assert!(
            !root.path().join("Notum").exists(),
            "an unchanged value writes nothing"
        );
        let expected = Preferences {
            font_size: 19.,
            word_count: false,
            hover_help: false,
            linked_scroll: true,
            compile_delay: 350,
            format: Format::Png,
        };
        store.change(|p| *p = expected);
        assert!(store.error.is_none());
        assert_eq!(open(root.path()).current, expected);
    }

    #[test]
    fn a_change_keeps_what_other_editors_wrote() {
        let root = tempfile::tempdir().unwrap();
        let (mut one, mut two) = (open(root.path()), open(root.path()));
        one.change(|p| p.word_count = false);
        two.change(|p| p.font_size = 20.);
        let merged = open(root.path()).current;
        assert!(!merged.word_count);
        assert_eq!(merged.font_size, 20.);

        let path = root.path().join("Notum/Editor/settings.json");
        fs::write(&path, r#"{"later": [1], "outputFormat": "Other"}"#).unwrap();
        one.change(|p| p.font_size = 11.);
        assert_eq!(
            settings(root.path()),
            serde_json::json!({"later": [1], "outputFormat": "Other", "textSize": 11})
        );
    }

    #[test]
    fn damaged_settings_fall_back_without_blocking_the_editor() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("Notum/Editor");
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("settings.json");
        fs::write(
            &path,
            r#"{"textSize": 900, "previewDelay": -4, "wordCount": "no", "linkedScrolling": true}"#,
        )
        .unwrap();
        let store = open(root.path());
        assert!(store.error.is_none());
        assert_eq!(
            store.current,
            Preferences {
                font_size: 30.,
                linked_scroll: true,
                ..Default::default()
            }
        );
        for bad in ["{bad", "[]"] {
            fs::write(&path, bad).unwrap();
            fs::write(folder.join("recent.json"), bad.replace("[]", "{}")).unwrap();
            let mut store = open(root.path());
            assert_eq!(store.current, Preferences::default());
            assert!(store.recent.is_empty());
            assert!(store.error.is_some());
            assert_eq!(
                fs::read_to_string(&path).unwrap(),
                bad,
                "loading only reads"
            );
            store.change(|p| p.font_size = 16.);
            assert!(store.error.is_none());
            assert_eq!(open(root.path()).current.font_size, 16.);
        }
    }

    #[test]
    fn recent_files_return_newest_first_and_merge() {
        let root = tempfile::tempdir().unwrap();
        let path = |n: usize| PathBuf::from(format!("/papers/café {n}.notum"));
        let mut one = open(root.path());
        for n in 0..RECENT + 3 {
            one.remember(path(n));
        }
        one.remember(path(5));
        let mut two = open(root.path());
        assert_eq!(two.recent, one.recent);
        assert_eq!(two.recent.len(), RECENT);
        assert_eq!(two.recent[..2], [path(5), path(RECENT + 2)]);

        two.remember(path(90));
        one.remember(path(91));
        assert_eq!(open(root.path()).recent[..3], [path(91), path(90), path(5)]);
        one.forget(&path(90));
        assert_eq!(open(root.path()).recent[..2], [path(91), path(5)]);
    }

    #[test]
    fn an_unwritable_folder_keeps_the_session_working() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("Notum"), "a file, not a folder").unwrap();
        let mut store = open(root.path());
        store.change(|p| p.font_size = 18.);
        assert_eq!(store.current.font_size, 18.);
        assert!(store.error.as_ref().unwrap().contains("Could not save"));
        store.remember("/a.notum".into());
        store.remember("/b.notum".into());
        assert_eq!(store.recent, [Path::new("/b.notum"), Path::new("/a.notum")]);
    }

    #[test]
    fn a_session_without_a_folder_stays_in_memory() {
        let mut store = Store::open(None);
        store.change(|p| p.word_count = false);
        store.remember("/a.notum".into());
        assert!(!store.current.word_count);
        assert_eq!(store.recent.len(), 1);
        assert!(store.error.is_none());
    }
}
