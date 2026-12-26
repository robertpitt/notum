//! Native popovers use in-process LSP values. Project resolution runs off-thread.
use super::*;
use gpui_kit::AppContext;
use gpui_kit::base::input::{CompletionProvider, HoverProvider};
use lsp_types::{
    CompletionContext, CompletionItem, CompletionResponse, CompletionTextEdit, Hover,
    HoverContents, MarkedString, TextEdit,
};

use notum_diagnostics::FileId;
use std::path::{Path, PathBuf};

pub(super) struct Service(pub Revisions);

// Kit inserts plain TextEdits. Retain their tab stops beside the menu and
// match the accepted edit against the exact original UTF-8 replacement.
#[derive(Default)]
pub(crate) struct Completions {
    revisions: Revisions,
    base: RefCell<PathBuf>,
    kind: std::cell::Cell<notum_svg::SourceKind>,
    pending: Rc<RefCell<Candidates>>,
}

impl Completions {
    pub(crate) fn new(revisions: Revisions) -> Self {
        Self {
            revisions,
            ..Default::default()
        }
    }
    pub(crate) fn set_base(&self, base: PathBuf, kind: notum_svg::SourceKind) {
        self.kind.set(kind);
        self.base.replace(base);
    }

    pub(crate) fn prepare(&self, range: Range<usize>, edit: notum_ide::Expansion) {
        self.pending.replace(vec![(range, edit)]);
    }

    pub(crate) fn accepted(&self, change: &InputEdit, text: &Rope) -> Option<Vec<Range<usize>>> {
        self.pending.take().into_iter().find_map(|(range, edit)| {
            (range.start == change.start_byte
                && range.end == change.old_end_byte
                && edit.text.len() == change.new_end_byte - change.start_byte
                && text.slice(change.start_byte..change.new_end_byte) == edit.text.as_str())
            .then_some(edit.stops)
        })
    }
}

type Candidates = Vec<(Range<usize>, notum_ide::Expansion)>;

fn positions(rope: &Rope, range: Range<usize>) -> lsp_types::Range {
    lsp_types::Range::new(
        rope.offset_to_position(range.start),
        rope.offset_to_position(range.end),
    )
}

fn suggestions(
    revisions: &Revisions,
    rope: &Rope,
    offset: usize,
    base: &Path,
) -> (Vec<CompletionItem>, Candidates) {
    let revision = revisions.snapshot(rope, notum_svg::SourceKind::Notum);
    let source = revision.source();
    let Some(prefix) = source.get(..offset) else {
        return (vec![], vec![]);
    };
    let line = prefix.rsplit('\n').next().unwrap_or_default();
    let indent = &line[..line.len() - line.trim_start().len()];
    let analysis = notum_analysis::inspect_revision(&revision, base, false);
    let mut candidates = vec![];
    let items = notum_ide::complete(&analysis, FileId(0), offset)
        .into_iter()
        .map(|item| {
            let expansion = item.expand(indent);
            let text = if expansion.stops.len() > 1 {
                let text = expansion.text.clone();
                candidates.push((item.replace.clone(), expansion));
                text
            } else {
                expansion.text
            };
            CompletionItem {
                label: item.label,
                detail: Some(item.detail),
                text_edit: Some(CompletionTextEdit::Edit(TextEdit::new(
                    positions(rope, item.replace),
                    text,
                ))),
                ..Default::default()
            }
        })
        .collect();
    (items, candidates)
}

fn help(revisions: &Revisions, rope: &Rope, offset: usize) -> Option<Hover> {
    let revision = revisions.snapshot(rope, revisions.kind());
    let command = revision.tree()?.command_at(offset)?;
    let name = command.span.start..command.name.end;
    if !name.contains(&offset) {
        return None;
    }
    let analysis = notum_analysis::analyze_revision(&revision);
    let docs = notum_ide::command_help(&analysis, FileId(0), offset)?;
    let mut content = format!("`{}`\n\n{}", docs.signature, docs.description);
    if let Some(body) = docs.body {
        content.push_str(&format!("\n\n    {body}"));
    }
    Some(Hover {
        contents: HoverContents::Scalar(MarkedString::String(content)),
        range: Some(positions(rope, name)),
    })
}

impl CompletionProvider for Completions {
    fn is_completion_trigger(&self, _: usize, typed: &str, _: &mut App) -> bool {
        self.kind.get() == notum_svg::SourceKind::Notum
            && typed.chars().count() == 1
            && typed.ends_with(|c: char| c.is_alphanumeric() || "@\\_#\"-+*|~`.[]:,$".contains(c))
    }

    fn completions(
        &self,
        rope: &Rope,
        offset: usize,
        _: CompletionContext,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<anyhow::Result<CompletionResponse>> {
        let text = rope.clone();
        if self.kind.get() == notum_svg::SourceKind::Markdown {
            return Task::ready(Ok(CompletionResponse::Array(Vec::new())));
        }
        let base = self.base.borrow().clone();
        let pending = self.pending.clone();
        let revisions = self.revisions.clone();
        let task =
            cx.background_spawn(async move { suggestions(&revisions, &text, offset, &base) });
        cx.spawn(async move |_| {
            let (items, candidates) = task.await;
            pending.replace(candidates);
            Ok(CompletionResponse::Array(items))
        })
    }
}

impl HoverProvider for Service {
    fn hover(
        &self,
        rope: &Rope,
        offset: usize,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<anyhow::Result<Option<Hover>>> {
        let text = rope.clone();
        let revisions = self.0.clone();
        let wait = cx.background_executor().timer(Duration::from_millis(1850));
        cx.background_spawn(async move {
            wait.await;
            Ok(help(&revisions, &text, offset))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn kitchen_sync_name_hover_includes_the_local_definition() {
        let source = crate::EXAMPLE;
        let at = source.find("@name(").unwrap();
        let result = help(&Revisions::default(), &Rope::from(source), at + 2).unwrap();
        let HoverContents::Scalar(MarkedString::String(content)) = result.contents else {
            panic!()
        };
        assert!(content.contains("@name(text: string)"));
        assert!(content.contains("@paragraph(style: name)"));
    }

    #[test]
    fn completion_translates_utf8_spans_to_editor_positions_and_expands_fields() {
        let source = "🎉 Café.\n@par";
        let rope = Rope::from(source);
        let (items, candidates) =
            suggestions(&Revisions::default(), &rope, source.len(), Path::new("."));
        let (range, fields) = candidates
            .iter()
            .find(|(_, e)| e.text.starts_with("@paragraph"))
            .unwrap();
        assert!(fields.stops.len() > 1);
        let inserted = Rope::from(format!("{}{}", &source[..range.start], fields.text).as_str());
        let change = InputEdit {
            start_byte: range.start,
            old_end_byte: range.end,
            new_end_byte: inserted.len(),
            start_position: rope.offset_to_point(range.start),
            old_end_position: rope.offset_to_point(range.end),
            new_end_position: inserted.offset_to_point(inserted.len()),
        };
        let provider = Completions::default();
        provider.prepare(range.clone(), fields.clone());
        assert_eq!(
            provider.accepted(&change, &inserted).as_ref(),
            Some(&fields.stops)
        );
        assert!(provider.accepted(&change, &inserted).is_none());
        let item = items.into_iter().find(|x| x.label == "@paragraph").unwrap();
        let Some(CompletionTextEdit::Edit(edit)) = item.text_edit else {
            panic!()
        };
        assert_eq!(edit.range.start, lsp_types::Position::new(1, 0));
        assert_eq!(edit.range.end, lsp_types::Position::new(1, 4));
        assert!(edit.new_text.starts_with("@paragraph"));
        assert!(!edit.new_text.contains("${"));
        let source = Rope::from("🎉 @link(\"https://example.com\") { Hi }");
        let hover = help(&Revisions::default(), &source, 6)
            .unwrap()
            .range
            .unwrap();
        assert_eq!(source.position_to_offset(&hover.start), "🎉 ".len());
        assert_eq!(source.position_to_offset(&hover.end), "🎉 @link".len());
    }
}
