//! Android documents are addressed by content URIs, never inferred filesystem paths.
use notem_ui::{BLANK, DOCUMENTATION, Mode, TEMPLATES};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Serialize, Deserialize)]
pub struct Tab {
    pub id: i64,
    pub name: String,
    pub uri: Option<String>,
    // A transferred project is a private draft, never a URI we can overwrite.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) transfer: Option<String>,
    pub source: Arc<String>,
    pub(super) saved: Arc<String>,
    #[serde(with = "mode")]
    pub mode: Mode,
    pub cursor: usize,
    pub words: usize,
    pub view: Option<[f64; 3]>,
    #[serde(skip)]
    pub external: Option<External>,
}

#[derive(Clone)]
pub enum External {
    Changed(Arc<String>),
    Unavailable,
}

mod mode {
    use super::*;
    pub fn serialize<S: serde::Serializer>(mode: &Mode, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(mode.label())
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Mode, D::Error> {
        let label = String::deserialize(d)?;
        Mode::ALL
            .into_iter()
            .find(|m| m.label() == label)
            .ok_or_else(|| serde::de::Error::custom("unknown editor mode"))
    }
}

impl Tab {
    fn template(id: i64, index: usize) -> Self {
        let preset = &TEMPLATES[index];
        let mut tab = Self::new(id, preset.filename.into(), None, preset.source.into());
        if preset.example {
            tab.mode = Mode::Read;
        }
        tab.cursor = preset
            .placeholder
            .and_then(|s| tab.source.find(s))
            .unwrap_or(0);
        tab
    }

    fn new(id: i64, name: String, uri: Option<String>, source: String) -> Self {
        let source = Arc::new(source);
        Self {
            id,
            name,
            uri,
            transfer: None,
            words: source.unicode_words().count(),
            saved: source.clone(),
            source,
            mode: Mode::Write,
            cursor: 0,
            view: None,
            external: None,
        }
    }

    pub fn dirty(&self) -> bool {
        self.saved != self.source
    }

    pub fn project_uri(&self) -> Option<&str> {
        self.transfer.as_deref().or(self.uri.as_deref())
    }
}

/// An async write commits only the snapshot sent to Android. Typing while a
/// provider writes must leave the newer edits marked as unsaved.
pub struct Save {
    pub id: i64,
    pub source: Arc<String>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Workspace {
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub(super) next_id: i64,
    #[serde(default = "balanced")]
    pub split_ratio: f32,
}

fn balanced() -> f32 {
    0.5
}

impl Workspace {
    pub fn new() -> Self {
        Self {
            tabs: vec![Tab::template(1, DOCUMENTATION)],
            active: 0,
            next_id: 2,
            split_ratio: balanced(),
        }
    }

    pub fn current(&self) -> &Tab {
        &self.tabs[self.active]
    }

    pub fn current_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }

    pub fn dirty(&self) -> bool {
        self.tabs.iter().any(Tab::dirty)
    }

    pub fn create(&mut self, preset: usize) {
        // The saved baseline stays attached to the example during edits and recovery.
        if preset == DOCUMENTATION
            && let Some(index) = self.tabs.iter().position(|tab| {
                tab.saved.as_str() == TEMPLATES[DOCUMENTATION].source
                    && (tab.project_uri().is_none()
                        || tab.name == TEMPLATES[DOCUMENTATION].filename)
            })
        {
            self.active = index;
            return;
        }
        let mut tab = Tab::template(self.next_id, preset);
        self.next_id += 1;
        let original = std::path::Path::new(TEMPLATES[preset].filename);
        let mut number = 1;
        while self.tabs.iter().any(|t| t.name == tab.name) {
            number += 1;
            tab.name = format!(
                "{}-{number}.{}",
                original.file_stem().unwrap().to_string_lossy(),
                original.extension().unwrap().to_string_lossy()
            );
        }
        self.active = self.tabs.len();
        self.tabs.push(tab);
    }

    pub fn open(&mut self, uri: String, name: String, source: String) {
        // Never replace an unsaved buffer when a provider returns the same URI.
        if let Some(i) = self.tabs.iter().position(|t| t.uri.as_ref() == Some(&uri)) {
            self.active = i;
            let tab = self.current_mut();
            tab.external = (*tab.saved != source).then(|| External::Changed(Arc::new(source)));
        } else {
            self.active = self.tabs.len();
            let mut tab = Tab::new(self.next_id, name, (!uri.is_empty()).then_some(uri), source);
            self.next_id += 1;
            if tab.uri.as_deref().is_some_and(crate::transfer::is_transfer) {
                tab.transfer = tab.uri.take();
            }
            if tab.uri.is_none() {
                tab.saved = Arc::default();
            }
            self.tabs.push(tab);
        }
    }

    pub fn snapshot(&self) -> Save {
        Save {
            id: self.current().id,
            source: self.current().source.clone(),
        }
    }

    pub fn saved(&mut self, save: Save, uri: String, name: String) {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == save.id) else {
            return;
        };
        tab.external = None;
        tab.uri = Some(uri);
        tab.name = name;
        tab.saved = save.source;
    }

    pub fn close(&mut self) {
        self.tabs.remove(self.active);
        if self.tabs.is_empty() {
            self.create(BLANK);
        }
        self.active = self.active.min(self.tabs.len() - 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn help_returns_to_the_edited_handbook_and_reopens_after_close() {
        let mut docs = Workspace::new();
        let handbook = TEMPLATES[DOCUMENTATION];
        assert_eq!(docs.current().name, handbook.filename);
        assert_eq!(docs.current().mode, Mode::Read);
        docs.current_mut().source = Arc::new("draft".into());
        docs.current_mut().view = Some([0.42, 2., 0.65]);
        docs.create(BLANK);
        docs.create(DOCUMENTATION);
        docs.create(DOCUMENTATION);
        assert_eq!(docs.tabs.len(), 2);
        assert_eq!(docs.current().id, 1);
        assert_eq!(docs.current().view, Some([0.42, 2., 0.65]));
        assert_eq!(docs.current().source.as_str(), "draft");
        docs.close();
        docs.open(
            "content://other".into(),
            handbook.filename.into(),
            "other".into(),
        );
        docs.create(DOCUMENTATION);
        docs.create(DOCUMENTATION);
        assert_eq!(docs.tabs.len(), 3);
        assert_eq!(docs.current().source.as_str(), handbook.source);
    }

    #[test]
    fn edits_during_save_and_duplicate_open_are_preserved() {
        let mut docs = Workspace::new();
        docs.open("content://a".into(), "draft.md".into(), "first".into());
        docs.current_mut().source = Arc::new("second".into());
        let save = docs.snapshot();
        docs.current_mut().source = Arc::new("third".into());
        docs.saved(save, "content://a".into(), "draft.md".into());
        assert!(docs.dirty());
        docs.open("content://a".into(), "draft.md".into(), "second".into());
        assert_eq!(docs.tabs.len(), 2);
        assert_eq!(docs.current().source.as_str(), "third");
        docs.current_mut().source = Arc::new("second".into());
        assert!(!docs.dirty());
    }

    #[test]
    fn closing_last_tab_leaves_a_writable_blank() {
        let mut docs = Workspace::new();
        docs.close();
        docs.create(BLANK);
        assert_eq!(docs.current().name, "untitled-2.notum");
        docs.close();
        assert_eq!(docs.current().name, "untitled.notum");
        assert_eq!(docs.current().mode, Mode::Write);
    }

    #[test]
    fn read_only_imports_get_independent_drafts_and_saves_follow_the_tab() {
        let mut docs = Workspace::new();
        docs.open(String::new(), "Shared.md".into(), "one".into());
        let save = docs.snapshot();
        docs.open(String::new(), "Shared.md".into(), "two".into());
        assert_eq!(docs.tabs.len(), 3);
        assert!(docs.current().dirty());
        assert!(docs.current().uri.is_none());
        docs.saved(save, "content://provider/1".into(), "draft.md".into());
        assert!(!docs.tabs[1].dirty());
        assert_eq!(docs.current().source.as_str(), "two");
        assert!(docs.current().dirty());
    }
}
