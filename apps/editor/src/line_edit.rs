//! Line commands operate on the editor's original UTF-8 byte ranges. Build
//! one replacement for the touched region, so even a block of comments is
//! one language-service update and one native undo step.
use super::*;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Edit {
    ToggleComment,
    DuplicateUp,
    DuplicateDown,
    MoveUp,
    MoveDown,
    DeleteLine,
    SelectLine,
    SelectNext,
    SelectAllMatches,
}

// GPUI returns the active selection first. The flag preserves its direction.
type Selection = (Range<usize>, bool);

fn occurrences(text: &Rope, mut selections: Vec<Selection>, all: bool) -> Vec<Selection> {
    let (active, reversed) = &mut selections[0];
    if active.start == active.end {
        // word_range doesn't inspect an offset one past the document.
        let at = active.start.min(text.len().saturating_sub(1));
        let Some(word) = text.word_range(at) else {
            return selections;
        };
        *active = word;
        *reversed = false;
        if !all {
            return selections;
        }
    }
    let needle = text.slice(active.clone()).to_string();
    let active = active.clone();
    let source = text.to_string();
    if all {
        selections.truncate(1);
        // Anchor the search at the original selection even if the same
        // needle could match across one of its boundaries.
        for section in [0..active.start, active.end..source.len()] {
            selections.extend(
                source[section.clone()]
                    .match_indices(&needle)
                    .map(|(offset, _)| {
                        let start = section.start + offset;
                        (start..start + needle.len(), false)
                    }),
            );
        }
    } else {
        let mut taken: Vec<_> = selections.iter().map(|s| &s.0).collect();
        taken.sort_unstable_by_key(|r| r.start);
        for section in [active.end..source.len(), 0..active.start] {
            let found = source[section.clone()]
                .match_indices(&needle)
                .find_map(|(offset, _)| {
                    let start = section.start + offset;
                    let end = start + needle.len();
                    let next = taken.partition_point(|r| r.end <= start);
                    taken
                        .get(next)
                        .is_none_or(|r| end <= r.start)
                        .then_some(start..end)
                });
            if let Some(range) = found {
                selections.insert(0, (range, false));
                break;
            }
        }
    }
    selections
}

fn rows(text: &Rope, selection: &Range<usize>) -> Range<usize> {
    let first = text.offset_to_point(selection.start).row;
    let end = text.offset_to_point(selection.end);
    // An exclusive end at column zero belongs to the previous line.
    first..end.row + usize::from(selection.is_empty() || end.column > 0)
}

fn select_lines(text: &Rope, selections: &mut [Selection]) {
    for (range, reversed) in selections {
        let lines = rows(text, range);
        let start = text.line_start_offset(lines.start);
        let end = text.line_start_offset(lines.end);
        *range = if *range == (start..end) {
            start..text.line_start_offset(lines.end + 1)
        } else {
            start..end
        };
        *reversed = false;
    }
}

struct Block {
    lines: Range<usize>,
    cursors: Vec<usize>,
}

// Adjacent lines move as a unit. Two cursors on the same line must never
// apply a line command twice.
fn blocks(text: &Rope, selections: &[Selection]) -> Vec<Block> {
    let mut order: Vec<_> = selections
        .iter()
        .enumerate()
        .map(|(i, (r, _))| (rows(text, r), i))
        .collect();
    order.sort_unstable_by_key(|(lines, _)| lines.start);
    let mut result: Vec<Block> = vec![];
    for (lines, i) in order {
        if let Some(last) = result.last_mut()
            && lines.start <= last.lines.end
        {
            last.lines.end = last.lines.end.max(lines.end);
            last.cursors.push(i);
        } else {
            result.push(Block {
                lines,
                cursors: vec![i],
            });
        }
    }
    result
}

// Use the actual line break, keeping CRLF together when swapping with
// an unterminated last line.
fn separator(text: &Rope, end: usize) -> &'static str {
    if end >= 2 && text.byte(end - 2) == b'\r' {
        "\r\n"
    } else {
        "\n"
    }
}

fn comments(source: &str, start: usize, cursors: &[usize], selections: &mut [Selection]) -> String {
    let blank = source.trim().is_empty();
    let uncomment = !blank
        && source
            .lines()
            .filter(|line| !line.trim().is_empty())
            .all(|line| line.trim_start_matches([' ', '\t']).starts_with("//"));
    let mut output = String::new();
    let mut changes = Vec::new();
    let mut offset = start;
    for line in source.split('\n') {
        if offset != start {
            output.push('\n');
        }
        let code = line.trim_start_matches([' ', '\t']);
        let indent = line.len() - code.len();
        let pos = offset + indent;
        if !blank && code.trim().is_empty() {
            output.push_str(line);
        } else {
            output.push_str(&line[..indent]);
            let removed = if uncomment {
                if code.starts_with("// ") { 3 } else { 2 }
            } else {
                output.push_str("// ");
                0
            };
            changes.push((pos, removed, start + output.len()));
            output.push_str(&code[removed..]);
        }
        offset += line.len() + 1;
    }
    let translate = |at: usize| {
        let index = changes.partition_point(|&(pos, _, _)| pos <= at);
        if index == 0 {
            return at;
        }
        let (pos, removed, after) = changes[index - 1];
        after + at.saturating_sub(pos + removed)
    };
    for &i in cursors {
        let range = &mut selections[i].0;
        let from = if range.start == start && range.end > start + source.len() {
            start
        } else {
            translate(range.start)
        };
        *range = from..translate(range.end);
    }
    output
}

struct Change {
    range: Range<usize>,
    replacement: String,
}

fn transform(
    edit: Edit,
    text: &Rope,
    block: &Block,
    selections: &mut [Selection],
) -> Option<Change> {
    let lines = &block.lines;
    let start = text.line_start_offset(lines.start);
    let next = text.line_start_offset(lines.end);
    let has_break = lines.end < text.lines_len();
    let sep = separator(text, if has_break { next } else { start });
    let end = if has_break { next - sep.len() } else { next };
    let body = || text.slice(start..end).to_string();
    let mut ending = sep;
    let (range, replacement, delta) = match edit {
        Edit::ToggleComment => {
            let result = comments(&body(), start, &block.cursors, selections);
            return Some(Change {
                range: start..end,
                replacement: result,
            });
        }
        Edit::DuplicateUp | Edit::DuplicateDown => {
            let added = body() + sep;
            let shift = if edit == Edit::DuplicateDown {
                added.len() as isize
            } else {
                0
            };
            (start..start, added, shift)
        }
        Edit::MoveUp if lines.start > 0 => {
            let previous = text.line_start_offset(lines.start - 1);
            let divider = separator(text, start);
            ending = divider;
            let above = text.slice(previous..start - divider.len());
            (
                previous..end,
                format!("{}{divider}{above}", body()),
                previous as isize - start as isize,
            )
        }
        Edit::MoveDown if has_break => {
            let after = text.line_start_offset(lines.end + 1);
            ending = if lines.end + 1 < text.lines_len() {
                separator(text, after)
            } else {
                ""
            };
            let below_end = after - ending.len();
            let below = text.slice(next..below_end);
            (
                start..below_end,
                format!("{below}{sep}{}", body()),
                (below.len() + sep.len()) as isize,
            )
        }
        Edit::DeleteLine => {
            let from = if !has_break && start > 0 {
                start - separator(text, start).len()
            } else {
                start
            };
            for &i in &block.cursors {
                selections[i] = (from..from, false);
            }
            return Some(Change {
                range: from..next,
                replacement: String::new(),
            });
        }
        _ => return None,
    };
    let shift = |at: usize| {
        if at > end {
            end.saturating_add_signed(delta) + ending.len()
        } else {
            at.saturating_add_signed(delta)
        }
    };
    for &i in &block.cursors {
        let sel = &mut selections[i].0;
        *sel = shift(sel.start)..shift(sel.end);
    }
    Some(Change { range, replacement })
}

// Compose disjoint edits left to right in the original coordinate space.
// Offsets for later groups shift by the net length of preceding edits.
fn plan(edit: Edit, text: &Rope, selections: &mut [Selection]) -> Option<Change> {
    let mut result: Option<Change> = None;
    let mut shift = 0isize;
    for block in blocks(text, selections) {
        let change = transform(edit, text, &block, selections);
        for &i in &block.cursors {
            let range = &mut selections[i].0;
            *range =
                range.start.saturating_add_signed(shift)..range.end.saturating_add_signed(shift);
        }
        let Some(change) = change else { continue };
        shift += change.replacement.len() as isize - change.range.len() as isize;
        if let Some(out) = &mut result {
            out.replacement
                .push_str(&text.slice(out.range.end..change.range.start).to_string());
            out.replacement.push_str(&change.replacement);
            out.range.end = change.range.end;
        } else {
            result = Some(change);
        }
    }
    result
}

impl Workspace {
    pub(super) fn line_edit(&mut self, edit: Edit, window: &mut Window, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| {
            editor.dismiss_completion_overlay(cx);
            let mut selections = editor.selections();
            let text = editor.text();
            match edit {
                Edit::SelectNext | Edit::SelectAllMatches => {
                    selections = occurrences(text, selections, edit == Edit::SelectAllMatches);
                    let position = text.offset_to_position(selections[0].0.start);
                    editor.unfold_at(position, cx);
                }
                Edit::SelectLine => select_lines(text, &mut selections),
                _ => {
                    if !editor.is_editable() {
                        return;
                    }
                    let Some(change) = plan(edit, text, &mut selections) else {
                        return;
                    };
                    editor.begin_undo_group();
                    editor.set_selected_range(change.range, cx);
                    editor.replace(change.replacement, window, cx);
                    editor.set_selections(selections, cx);
                    editor.end_undo_group();
                    return;
                }
            }
            editor.set_selections(selections, cx);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{Edit, Edit::*, Rope, Selection, occurrences, plan, select_lines};

    fn run(edit: Edit, source: &str, selections: &mut [Selection]) -> String {
        let mut next = source.to_owned();
        if let Some(change) = plan(edit, &Rope::from(source), selections) {
            next.replace_range(change.range, &change.replacement);
        }
        for (range, _) in selections {
            assert!(
                next.get(range.clone()).is_some(),
                "{edit:?} produced {range:?} in {next:?}"
            );
        }
        next
    }

    #[test]
    fn comments_preserve_indentation_blank_lines_direction_and_exclusive_ends() {
        let source = "  Café\n\n\t茶\nNext";
        let original = [(0..source.find("Next").unwrap(), true)];
        let mut selected = original.clone();
        let commented = run(ToggleComment, source, &mut selected);
        assert_eq!(commented, "  // Café\n\n\t// 茶\nNext");
        assert_eq!(selected[0], (0..commented.find("Next").unwrap(), true));
        assert_eq!(run(ToggleComment, &commented, &mut selected), source);
        assert_eq!(selected, original);
        let mut caret = [(1..1, false)];
        assert_eq!(run(ToggleComment, "//title", &mut caret), "title");
        assert_eq!(caret[0].0, 0..0);
        assert_eq!(run(ToggleComment, "", &mut caret), "// ");
        assert_eq!(caret[0].0, 3..3);
    }

    #[test]
    fn moving_and_duplicating_whole_blocks_respect_eof_and_crlf() {
        let source = "É\r\n茶\r\nβ\r\nlast";
        let from = source.find("茶").unwrap();
        let end = source.find("last").unwrap();
        let mut selected = [(from..end, false)];
        let moved = run(MoveDown, source, &mut selected);
        assert_eq!(moved, "É\r\nlast\r\n茶\r\nβ");
        assert_eq!(&moved[selected[0].0.clone()], "茶\r\nβ");
        assert_eq!(run(MoveDown, &moved, &mut selected), moved);
        assert_eq!(run(MoveUp, &moved, &mut selected), source);
        let mut cursor = [(end..end, false)];
        let duplicate = run(DuplicateDown, source, &mut cursor);
        assert_eq!(duplicate, "É\r\n茶\r\nβ\r\nlast\r\nlast");
        assert_eq!(cursor[0].0.start, duplicate.rfind("last").unwrap());
        assert_eq!(run(DeleteLine, &duplicate, &mut cursor), source);
        let mut second = [(3..3, false)];
        assert_eq!(run(DuplicateUp, "ab\ncd", &mut second), "ab\ncd\ncd");
        assert_eq!(second[0].0, 3..3);
    }

    #[test]
    fn multiple_cursors_on_one_line_apply_once_and_later_selections_shift() {
        let mut cursors = [(7..8, true), (0..0, false), (2..2, false)];
        let changed = run(ToggleComment, "abc\nxx\nz", &mut cursors);
        assert_eq!(changed, "// abc\nxx\n// z");
        assert_eq!(cursors, [(13..14, true), (3..3, false), (5..5, false)]);
        assert_eq!(run(DeleteLine, &changed, &mut cursors), "xx");
    }

    #[test]
    fn next_selects_unicode_words_then_wraps_without_repeating() {
        let source = "cafe\u{301} 茶 cafe\u{301} 茶";
        let text = Rope::from(source);
        let next = occurrences(&text, vec![(source.len()..source.len(), false)], false);
        assert_eq!(next[0].0, source.rfind('茶').unwrap()..source.len());
        let both = occurrences(&text, next, false);
        assert_eq!(both.len(), 2);
        assert_eq!(both[0].0.start, source.find('茶').unwrap());
        assert_eq!(occurrences(&text, both.clone(), false), both);
        let all = occurrences(&text, vec![(2..2, false)], true);
        assert_eq!(all.len(), 2);
        for (range, _) in all {
            assert_eq!(&source[range], "cafe\u{301}");
        }
        let mut selected = [(2..2, false)];
        let lines = Rope::from("é\nβ\nç");
        select_lines(&lines, &mut selected);
        assert_eq!(selected[0].0, 0..3);
        select_lines(&lines, &mut selected);
        assert_eq!(selected[0].0, 0..6);
    }

    #[test]
    fn every_line_command_keeps_utf8_boundaries_across_mixed_newlines() {
        let source = "я\r\n// café\n茶\r\n\n";
        let offsets: Vec<_> = source
            .char_indices()
            .map(|(at, _)| at)
            .chain([source.len()])
            .collect();
        for (i, &from) in offsets.iter().enumerate() {
            for &to in &offsets[i..] {
                for edit in [
                    ToggleComment,
                    DuplicateUp,
                    DuplicateDown,
                    MoveUp,
                    MoveDown,
                    DeleteLine,
                ] {
                    run(edit, source, &mut [(from..to, false)]);
                }
            }
        }
    }
}
