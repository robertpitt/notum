use super::{Drawing, Result, Row};
use std::num::NonZeroUsize;

/// Pagination borrows rows and can reorder them. Move each body drawing
/// out before that borrow so its final placement can take ownership.
#[derive(Default)]
pub(super) struct PrintDrawings(Vec<Option<Drawing>>);

/// Transfer assembled ink once per body row.
impl PrintDrawings {
    pub(super) fn collect(&mut self, row: &mut Row) {
        // Book entries still need their ink when page numbers are resolved.
        // Repeated table headers live in row.repeat and stay shareable.
        if row.locator.is_none() && row.kind != "index-entry" && !row.ink.0.is_empty() {
            self.0.push(Some(std::mem::take(&mut row.ink)));
            row.print_slot = NonZeroUsize::new(self.0.len());
        }
        for (_, _, child) in &mut row.children {
            self.collect(child);
        }
    }

    pub(super) fn take(&mut self, row: &Row) -> Result<Drawing> {
        match row.print_slot {
            Some(slot) => self.0[slot.get() - 1]
                .take()
                .ok_or_else(|| "body drawing placed twice".into()),
            None => Ok(row.ink.clone()),
        }
    }
}
