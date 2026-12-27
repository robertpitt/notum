//! Android documents are addressed by content URIs, never inferred filesystem paths.
use notem_ui::{BLANK, KITCHEN_SYNC, Mode, TEMPLATES};
use unicode_segmentation::UnicodeSegmentation;

pub struct Tab {
    pub name: String,
    pub uri: Option<String>,
    pub source: String,
    pub(super) saved: String,
    pub mode: Mode,
    pub cursor: usize,
    pub words: usize,
}

impl Tab {
    fn template(index: usize) -> Self {
        let preset = &TEMPLATES[index];
        let mut tab = Self::new(preset.filename.into(), None, preset.source.into());
        if preset.example {
            tab.mode = Mode::Read;
        }
        tab.cursor = preset
            .placeholder
            .and_then(|s| tab.source.find(s))
            .unwrap_or(0);
        tab
    }

    fn new(name: String, uri: Option<String>, source: String) -> Self {
        Self {
            name,
            uri,
            words: source.unicode_words().count(),
            saved: source.clone(),
            source,
            mode: Mode::Write,
            cursor: 0,
        }
    }

    pub fn dirty(&self) -> bool {
        self.saved != self.source
    }

    pub fn changed(&mut self, source: String) {
        self.words = source.unicode_words().count();
        self.source = source;
        self.cursor = self
            .source
            .floor_char_boundary(self.cursor.min(self.source.len()));
    }
}

/// An async write commits only the snapshot sent to Android. Typing while a
/// provider writes must leave the newer edits marked as unsaved.
pub struct Save {
    index: usize,
    pub source: String,
}

pub struct Workspace {
    pub tabs: Vec<Tab>,
    pub active: usize,
}

impl Workspace {
    pub fn new() -> Self {
        Self {
            tabs: vec![Tab::template(KITCHEN_SYNC)],
            active: 0,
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
        let mut tab = Tab::template(preset);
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
        } else {
            self.active = self.tabs.len();
            self.tabs.push(Tab::new(name, Some(uri), source));
        }
    }

    pub fn snapshot(&self) -> Save {
        Save {
            index: self.active,
            source: self.current().source.clone(),
        }
    }

    pub fn saved(&mut self, save: Save, uri: String, name: String) {
        let tab = &mut self.tabs[save.index];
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
    fn edits_during_save_and_duplicate_open_are_preserved() {
        let mut docs = Workspace::new();
        docs.open("content://a".into(), "draft.md".into(), "first".into());
        docs.current_mut().changed("second".into());
        let save = docs.snapshot();
        docs.current_mut().changed("third".into());
        docs.saved(save, "content://a".into(), "draft.md".into());
        assert!(docs.dirty());
        docs.open("content://a".into(), "draft.md".into(), "second".into());
        assert_eq!(docs.tabs.len(), 2);
        assert_eq!(docs.current().source, "third");
        docs.current_mut().changed("second".into());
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
}
