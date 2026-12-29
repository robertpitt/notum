//! Notum's placeholders are UTF-8 byte ranges. Track only changes made
//! inside the current field and leave normal Tab handling to GPUI Kit.
use super::*;
use crate::syntax::service::Completions;
use gpui_kit::base::input::InputEditsEvent;
use notum_ide::{
    Expansion,
    authoring::{BLOCKS, TEXT, snippet, toggle},
};
use std::{ops::Range, rc::Rc};

struct Fields {
    ranges: Vec<Range<usize>>,
    index: usize,
}

impl Fields {
    fn new(start: usize, mut ranges: Vec<Range<usize>>) -> Self {
        for range in &mut ranges {
            range.start += start;
            range.end += start;
        }
        Self { ranges, index: 0 }
    }

    fn includes(&self, range: &Range<usize>) -> bool {
        let current = &self.ranges[self.index];
        current.start <= range.start && range.end <= current.end
    }

    fn edited(&mut self, old: Range<usize>, end: usize) -> bool {
        if !self.includes(&old) {
            return false;
        }
        let delta = end as isize - old.end as isize;
        let boundary = self.ranges[self.index].end;
        for (n, range) in self.ranges.iter_mut().enumerate() {
            // Tab order need not match source order, e.g. label then URL.
            if n == self.index {
                range.end = range.end.saturating_add_signed(delta);
            } else if range.start >= boundary {
                range.start = range.start.saturating_add_signed(delta);
                range.end = range.end.saturating_add_signed(delta);
            }
        }
        true
    }

    fn select(&self, editor: &Entity<EditorState>, cx: &mut App) {
        let range = self.ranges[self.index].clone();
        editor.update(cx, |state, cx| {
            state.dismiss_completion_overlay(cx);
            state.set_selected_range(range, cx);
        });
    }
}

pub(super) struct Snippets {
    completions: Rc<Completions>,
    active: Option<Fields>,
    _edits: Subscription,
}

impl Snippets {
    pub(super) fn new(
        editor: &Entity<EditorState>,
        revisions: crate::document::Revisions,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let completions = Rc::new(Completions::new(revisions));
        editor.update(cx, |state, _| {
            state.lsp_mut().completion_provider = Some(completions.clone());
        });
        let edits = cx.subscribe_in(
            editor,
            window,
            |app, editor, event: &InputEditsEvent, _, cx| {
                let snippets = &mut app.snippets;
                for (change, text) in event.edits() {
                    let start = change.start_byte;
                    if let Some(ranges) = snippets.completions.accepted(change, text) {
                        let fields = Fields::new(start, ranges);
                        fields.select(editor, cx);
                        snippets.active = (fields.ranges.len() > 1).then_some(fields);
                    } else if let Some(fields) = snippets.active.as_mut()
                        && !fields.edited(start..change.old_end_byte, change.new_end_byte)
                    {
                        snippets.active = None;
                    }
                }
            },
        );
        Self {
            completions,
            active: None,
            _edits: edits,
        }
    }

    pub(super) fn set_base(&self, base: PathBuf, kind: notum_svg::SourceKind) {
        self.completions.set_base(base, kind);
    }

    #[cfg(not(target_family = "wasm"))]
    pub(super) fn clear_fields(&mut self) {
        self.active = None;
    }
}

impl Workspace {
    pub(super) fn insert_example(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(&(_, template, placement)) = TEXT.iter().chain(BLOCKS).nth(index) else {
            return;
        };
        let editor = self.editor.read(cx);
        let (range, edit) = snippet(
            &editor.text().to_string(),
            editor.selected_range(),
            template,
            placement,
        );
        self.apply_expansion(range, edit, window, cx);
    }

    pub(super) fn emphasis(&mut self, mark: &str, window: &mut Window, cx: &mut Context<Self>) {
        let editor = self.editor.read(cx);
        if let Some((range, edit)) =
            toggle(&editor.text().to_string(), editor.selected_range(), mark)
        {
            self.apply_expansion(range, edit, window, cx);
        }
    }

    pub(super) fn apply_expansion(
        &mut self,
        range: Range<usize>,
        edit: Expansion,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if edit.stops.is_empty()
            || edit
                .stops
                .iter()
                .any(|r| edit.text.get(r.clone()).is_none())
            || self
                .editor
                .read(cx)
                .text()
                .try_slice(range.clone())
                .is_err()
        {
            return;
        }
        if self.mode == Mode::Read {
            self.set_mode(Mode::Split, window, cx);
        }
        // Use Kit's own atomic completion path for undo, IME and focus.
        let item = lsp_types::CompletionItem {
            label: edit.text.clone(),
            ..Default::default()
        };
        self.snippets.completions.prepare(range.clone(), edit);
        self.editor.update(cx, |editor, cx| {
            editor.dismiss_completion_overlay(cx);
            editor.insert_completion(&item, range, window, cx);
        });
    }

    pub(super) fn snippet_key(
        &mut self,
        event: &KeystrokeEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(fields) = self.snippets.active.as_mut() else {
            return false;
        };
        let editor = self.editor.read(cx);
        if !editor.focus_handle(cx).is_focused(window) {
            return false;
        }
        if !fields.includes(&editor.selected_range()) {
            self.snippets.active = None;
            return false;
        }
        let modifiers = event.keystroke.modifiers;
        if modifiers.platform || modifiers.control || modifiers.alt {
            return false;
        }
        match event.keystroke.key.as_str() {
            "escape" => {
                self.snippets.active = None;
                return false;
            }
            "tab" if modifiers.shift => fields.index = fields.index.saturating_sub(1),
            "tab" => fields.index += 1,
            _ => return false,
        }
        fields.select(&self.editor, cx);
        if fields.index + 1 == fields.ranges.len() {
            self.snippets.active = None;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::Fields;
    use notum_ide::authoring::{TEXT, snippet};

    #[test]
    fn backwards_tab_order_tracks_unicode_edits_and_abandons_external_edits() {
        let (_, edit) = snippet("", 0..0, TEXT[0].1, TEXT[0].2);
        let mut text = edit.text;
        let mut fields = Fields::new(0, edit.stops);
        assert_eq!(&text[fields.ranges[0].clone()], "Link text");
        for (n, replacement) in ["Café 🎉", "abc"].into_iter().enumerate() {
            fields.index = n;
            let range = fields.ranges[n].clone();
            text.replace_range(range.clone(), replacement);
            assert!(fields.edited(range.clone(), range.start + replacement.len()));
        }
        assert_eq!(&text[fields.ranges[0].clone()], "Café 🎉");
        assert_eq!(&text[fields.ranges[1].clone()], "abc");
        assert_eq!(fields.ranges[2], text.len()..text.len());
        assert!(!fields.edited(0..0, 1));
    }
}
