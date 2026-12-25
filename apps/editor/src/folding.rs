//! Group folds by syntax nesting across the whole buffer, including children
//! that are currently hidden. GPUI Kit stores fold lines in buffer coordinates.
use super::{Context, InputHitArea, MouseButton, MouseDownEvent, Window, Workspace};
use gpui_kit::component::input::{FoldRange, GutterColumn};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fold {
    All,
    OpenAll,
    Current,
    OpenCurrent,
    Level(usize),
}

fn current(ranges: &[FoldRange], row: usize) -> Option<usize> {
    ranges[..ranges.partition_point(|range| range.start_line <= row)]
        .iter()
        .rev()
        .find(|range| row <= range.end_line)
        .map(|range| range.start_line)
}

fn peers(ranges: &[FoldRange], clicked: usize) -> Option<Vec<usize>> {
    let index = ranges
        .binary_search_by_key(&clicked, |r| r.start_line)
        .ok()?;
    // Kit sorts candidates by start and deduplicates their starts. End lines
    // distinguish a new sibling from a child even when several blocks close
    // on one line, or the source uses inconsistent indentation.
    let mut ends = Vec::new();
    let levels: Vec<_> = ranges
        .iter()
        .map(|range| {
            while ends.last().is_some_and(|&end| end < range.end_line) {
                ends.pop();
            }
            ends.push(range.end_line);
            ends.len()
        })
        .collect();
    Some(
        ranges
            .iter()
            .zip(&levels)
            .filter_map(|(range, &level)| (level == levels[index]).then_some(range.start_line))
            .collect(),
    )
}

fn retain_other_levels(folded: &[FoldRange], lines: &[usize]) -> Vec<usize> {
    folded
        .iter()
        .map(|r| r.start_line)
        .filter(|line| lines.binary_search(line).is_err())
        .collect()
}

impl Workspace {
    pub(super) fn fold(&mut self, op: Fold, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| match op {
            Fold::All => editor.fold_all(cx),
            Fold::OpenAll => editor.unfold_all(cx),
            Fold::Current | Fold::OpenCurrent => {
                let row = editor.cursor_position().line as usize;
                if let Some(start) = current(editor.fold_candidates(), row) {
                    editor.set_folded(start, op == Fold::Current, cx);
                }
            }
            Fold::Level(level) => editor.fold_at_level(level, cx),
        });
    }

    pub(super) fn fold_click(
        &mut self,
        event: &MouseDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button != MouseButton::Left
            || !(event.modifiers.secondary(cx)
                || cfg!(target_os = "windows") && event.modifiers.platform)
        {
            return;
        }
        let state = self.editor.read(cx);
        let Some(hit) = state.hit_test(event.position) else {
            return;
        };
        if hit.spacer
            || !matches!(
                hit.area,
                InputHitArea::Gutter {
                    column: Some(GutterColumn::FoldIcons),
                    ..
                }
            )
        {
            return;
        }
        let Some(row) = hit.row else { return };
        let Some(lines) = peers(state.fold_candidates(), row) else {
            return;
        };

        // Capture before the individual Kit chevron gets its mouse-down.
        cx.stop_propagation();
        self.editor.update(cx, |editor, cx| {
            let before = editor.display_map().buffer_line_to_display_row(row);
            // Install known candidates in one batch. Calling set_folded per
            // peer would rebuild the whole display map for each line.
            if editor.display_map().is_folded_at(row) {
                let keep = retain_other_levels(editor.display_map().folded_ranges(), &lines);
                editor.unfold_all(cx);
                editor.set_initial_folded_lines(keep, cx);
            } else {
                editor.set_initial_folded_lines(lines, cx);
            }
            // Keep the clicked icon under the pointer as preceding peers shrink.
            let after = editor.display_map().buffer_line_to_display_row(row);
            if before != after
                && let Some(height) = editor.line_height()
            {
                editor.scroll_by_y_f64((before as f64 - after as f64) * f64::from(height), cx);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{FoldRange, current, peers, retain_other_levels};

    fn ranges() -> Vec<FoldRange> {
        [(1, 16), (2, 8), (3, 8), (9, 13), (18, 29), (22, 26)]
            .into_iter()
            .map(|(start, end)| FoldRange::new(start, end))
            .collect()
    }

    #[test]
    fn modifier_click_groups_across_parents_and_keeps_other_levels() {
        let ranges = ranges();
        assert_eq!(peers(&ranges, 18).unwrap(), [1, 18]);
        assert_eq!(peers(&ranges, 3).unwrap(), [3]);
        let group = peers(&ranges, 9).unwrap();
        assert_eq!(group, [2, 9, 22]);
        assert_eq!(retain_other_levels(&ranges, &group), [1, 3, 18]);
        assert_eq!(peers(&ranges, 10), None);
    }

    #[test]
    fn keyboard_targets_innermost_block_at_caret() {
        let ranges = ranges();
        assert_eq!(current(&ranges, 0), None);
        assert_eq!(current(&ranges, 2), Some(2));
        assert_eq!(current(&ranges, 5), Some(3));
        assert_eq!(current(&ranges, 8), Some(3));
        assert_eq!(current(&ranges, 15), Some(1));
        assert_eq!(current(&ranges, 17), None);
    }
}
