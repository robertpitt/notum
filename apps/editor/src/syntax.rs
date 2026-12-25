//! Adapt Notum's UTF-8 syntax spans to GPUI Kit's editor. The editor keeps
//! the rope, selections and undo history. A cancellable task owns each parse.
mod colors;
mod gutter;
pub use gutter::Assets;
pub(crate) mod service;
use colors::Ink;
use gpui_kit::{
    App, Context, HighlightStyle, SharedString, Task, Window,
    base::input::{
        AutoClosingPair, EditorState, FoldRange, HighlightStyleResolver, InputEdit,
        InputHighlighter, Rope, RopeExt, language_config::LanguageConfig, set_language_config,
    },
};
use notum_diagnostics::FileId;
use notum_syntax::{TokenKind, parse};
use std::{cell::RefCell, ops::Range, rc::Rc, time::Duration};

pub fn install(cx: &mut App) {
    // An apostrophe in prose must not insert a closing quote.
    let pairs = [("(", ")"), ("[", "]"), ("{", "}"), ("\"", "\"")];
    set_language_config(
        "notum",
        LanguageConfig::default()
            .auto_closing_pairs(pairs.map(|(open, close)| AutoClosingPair::new(open, close))),
        cx,
    );
}

pub fn configure(state: &mut EditorState, cx: &mut Context<EditorState>) {
    state.lsp_mut().hover_provider = Some(Rc::new(service::Service));
    let syntax = Rc::new(RefCell::new(Syntax::default()));
    state.create_line_decorations_collection(Rc::new(gutter::Dots(syntax.clone())), cx);
    state.set_highlighter_factory(
        Rc::new(move |language| {
            if language != "notum" {
                return None;
            }
            Some(Box::new(Highlighter {
                syntax: syntax.clone(),
                pending: None,
            }))
        }),
        cx,
    );
}

pub fn set_hover(editor: &gpui_kit::Entity<EditorState>, enabled: bool, cx: &mut App) {
    editor.update(cx, |state, cx| {
        state.lsp_mut().hover_provider = if enabled {
            Some(Rc::new(service::Service))
        } else {
            None
        };
        cx.notify();
    });
}

type Run = (Range<usize>, Ink);

#[derive(Default)]
struct Syntax {
    dots: Vec<(usize, u32)>,
    runs: Vec<Run>,
    folds: Vec<FoldRange>,
}

fn analyze(rope: &Rope, folding: bool) -> Syntax {
    let source = rope.to_string();
    let tree = parse(FileId(0), &source);
    let mut syntax = Syntax {
        dots: gutter::collect(&source),
        ..Default::default()
    };
    if folding {
        let spans = tree.commands.iter().map(|c| &c.span).chain(
            tree.tokens
                .iter()
                .filter(|t| t.kind == TokenKind::FencedCode)
                .map(|t| &t.span),
        );
        for span in spans {
            let start = rope.offset_to_point(span.start).row;
            let mut end = rope.offset_to_point(span.end).row;
            if end <= start {
                continue;
            }
            let tail = source[span.end..]
                .split('\n')
                .next()
                .unwrap_or_default()
                .trim();
            if !tail.is_empty() && !tail.starts_with("//") {
                end -= 1;
            }
            if end > start {
                syntax.folds.push(FoldRange::new(start, end));
            }
        }
        syntax
            .folds
            .sort_unstable_by_key(|f| (f.start_line, std::cmp::Reverse(f.end_line)));
        syntax.folds.dedup_by_key(|f| f.start_line);
    }
    colors::collect(&mut syntax.runs, &source, &tree, 0, true);
    syntax
}

impl Syntax {
    // Keep unaffected colours in place until the new parse arrives. Invalidate
    // intersecting runs so a paste cannot leave a style inside a UTF-8 scalar.
    fn shift(&mut self, edit: InputEdit) {
        self.folds.clear();
        let delta = edit.new_end_position.row as isize - edit.old_end_position.row as isize;
        self.dots.retain_mut(|(line, _)| {
            if *line > edit.old_end_position.row {
                *line = line.saturating_add_signed(delta);
                true
            } else {
                *line < edit.start_position.row
            }
        });
        let first = self
            .runs
            .partition_point(|(span, _)| span.end <= edit.start_byte);
        let last = self
            .runs
            .partition_point(|(span, _)| span.start < edit.old_end_byte);
        self.runs.drain(first..last);
        let delta = edit.new_end_byte as isize - edit.old_end_byte as isize;
        if delta != 0 {
            for (range, _) in &mut self.runs[first..] {
                range.start = range.start.saturating_add_signed(delta);
                range.end = range.end.saturating_add_signed(delta);
            }
        }
    }

    fn visible(&self, range: &Range<usize>) -> Vec<(Range<usize>, HighlightStyle)> {
        let mut pos = range.start;
        let mut styles = Vec::new();
        let first = self.runs.partition_point(|(span, _)| span.end <= pos);
        for (span, name) in &self.runs[first..] {
            if span.start >= range.end {
                break;
            }
            if pos < span.start {
                styles.push((pos..span.start, HighlightStyle::default()));
            }
            let end = range.end.min(span.end);
            styles.push((span.start.max(pos)..end, name.style()));
            pos = end;
        }
        if pos < range.end {
            styles.push((pos..range.end, HighlightStyle::default()));
        }
        styles
    }
}

#[derive(Default)]
struct Highlighter {
    syntax: Rc<RefCell<Syntax>>,
    pending: Option<Task<()>>,
}

impl Highlighter {
    fn schedule(
        &mut self,
        text: &Rope,
        folding: bool,
        window: &mut Window,
        cx: &mut Context<EditorState>,
    ) {
        // Rope clones share storage. Dropping the previous task cancels its
        // publication, even when the worker is already processing the snapshot.
        let text = text.clone();
        let current = self.syntax.clone();
        self.pending = Some(cx.spawn_in(window, async move |entity, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(16))
                .await;
            let next = cx
                .background_executor()
                .spawn(async move { analyze(&text, folding) })
                .await;
            let folds = next.folds.clone();
            *current.borrow_mut() = next;
            let _ = entity.update(cx, |editor, cx| {
                editor.apply_highlighter_fold_candidates(folds, cx);
            });
        }));
    }
}

impl InputHighlighter for Highlighter {
    fn language(&self) -> SharedString {
        "notum".into()
    }
    fn update(
        &mut self,
        edit: Option<InputEdit>,
        text: &Rope,
        folding: bool,
        window: &mut Window,
        cx: &mut Context<EditorState>,
    ) {
        if let Some(edit) = edit {
            self.syntax.borrow_mut().shift(edit);
        } else {
            *self.syntax.borrow_mut() = Syntax::default();
        }
        self.schedule(text, folding, window, cx);
    }
    fn update_batch(
        &mut self,
        edits: &[(InputEdit, Rope)],
        folding: bool,
        window: &mut Window,
        cx: &mut Context<EditorState>,
    ) {
        if let Some((_, text)) = edits.last() {
            for (edit, _) in edits {
                self.syntax.borrow_mut().shift(*edit);
            }
            self.schedule(text, folding, window, cx);
        }
    }
    fn styles(
        &self,
        range: &Range<usize>,
        _resolver: &dyn HighlightStyleResolver,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        self.syntax.borrow().visible(range)
    }
    fn fold_ranges(&self, _: &Rope) -> Vec<FoldRange> {
        self.syntax.borrow().folds.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn kitchen_sync_uses_original_spans_and_literal_examples() {
        let source = include_str!("../../../examples/kitchen-sync.notum");
        let syntax = analyze(&Rope::from(source), true);
        assert!(syntax.folds.len() > 35);
        assert_eq!(
            syntax.runs.iter().filter(|(_, s)| *s == Ink::Fence).count(),
            70
        );
        assert!(
            syntax
                .runs
                .iter()
                .any(|(r, s)| *s == Ink::Command && &source[r.clone()] == "theme")
        );
        assert!(syntax.dots.contains(&(889, 0xff754b)));
        let hash = source.find("#FF754B").unwrap();
        let hash_style = syntax.visible(&(hash..hash + 1))[0].1;
        assert_eq!(hash_style, Ink::String.style());
        assert!(hash_style.background_color.is_none() && hash_style.underline.is_none());
        let example = source.find("```notum\n@style").unwrap() + 10;
        assert!(
            syntax
                .runs
                .iter()
                .any(|(r, c)| r.contains(&example) && *c == Ink::Command)
        );
        for (word, expected) in [
            ("size:", Ink::Field),
            ("45pt", Ink::Number),
            ("pt,", Ink::Unit),
            ("bold,", Ink::Value),
        ] {
            let at = source.find(word).unwrap();
            assert!(
                syntax
                    .runs
                    .iter()
                    .any(|(r, c)| r.contains(&at) && *c == expected),
                "{word}"
            );
        }
        let styles = syntax.visible(&(0..source.len()));
        let mut start = 0;
        for (span, _) in styles {
            assert_eq!(span.start, start);
            assert!(source.get(span.clone()).is_some());
            start = span.end;
        }
        assert_eq!(start, source.len());
    }
}
