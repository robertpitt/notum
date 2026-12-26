//! Anchor notes only after pagination. They consume no space in the text frame.
use super::{Layout, Placement, Result, Row, regions::Settings};

pub(super) type Furniture = std::collections::BTreeMap<[u64; 4], Vec<(Row, f64, f64)>>;

pub(super) fn sheet_key(layout: Layout) -> [u64; 4] {
    [layout.width, layout.height, layout.margin, layout.margin_y].map(f64::to_bits)
}

#[derive(Default)]
pub(super) struct Notes<'a>(Vec<(&'a str, Vec<Row>)>);

impl<'a> Notes<'a> {
    pub fn add(
        &mut self,
        owner: &'a str,
        mut rows: Vec<Row>,
        line: usize,
        width: f64,
    ) -> Result<()> {
        if rows.is_empty() || rows.iter().any(|r| r.w > width + 0.001) {
            return Err("margin note needs a wider page margin or shorter words".into());
        }
        for row in &mut rows {
            row.line = line;
        }
        self.0.push((owner, rows));
        Ok(())
    }

    pub fn place<'r>(
        &'r self,
        placed: &mut Vec<Placement<'r>>,
        measures: &[Settings],
        furniture: &Furniture,
    ) -> Result<()> {
        if self.0.is_empty() {
            return Ok(());
        }
        let mut current = 0;
        let mut free = 0.;
        // Deferring artwork never reorders paragraphs. Walk the anchors once.
        let mut pending = self.0.iter().peekable();
        let mut body = std::mem::take(placed).into_iter().peekable();
        placed.reserve(body.len());
        while let Some(anchor) = body.next() {
            let id = anchor.line.id.as_str();
            let page = anchor.page;
            let top = anchor.y;
            placed.push(anchor);
            let Some((_, rows)) = pending.next_if(|(owner, _)| *owner == id) else {
                continue;
            };
            // Keep reading order on the first page, even when the paragraph splits.
            while let Some(line) = body.next_if(|r| r.page == page && r.line.id == id) {
                placed.push(line);
            }
            let layout = measures[page - 1].layout;
            let bottom = layout.height - layout.margin_y;
            let tab = furniture
                .get(&sheet_key(layout))
                .and_then(|rows| rows.iter().find(|(r, _, _)| r.kind == "tab"));
            if current != page {
                free = layout.margin_y;
                current = page;
            }
            let height: f64 = rows.iter().map(|r| r.h).sum();
            let mut y = top.min(bottom - height).max(free);
            if let Some((tab, _, start)) = tab
                && y < start + tab.h + 3.
                && y + height > start - 3.
            {
                let after = start + tab.h + 3.;
                y = if after + height <= bottom {
                    after
                } else {
                    start - 3. - height
                };
            }
            if y < free || y + height > bottom + 0.001 {
                return Err(format!(
                    "line {}: no room for margin note on page {page}",
                    rows[0].line
                )
                .into());
            }
            for line in rows {
                placed.push(Placement {
                    page,
                    col: 0,
                    measure: 0.,
                    x: layout.width - layout.margin + 6.,
                    y,
                    line,
                });
                y += line.h;
            }
            free = y + 4.;
        }
        if pending.next().is_some() {
            return Err("missing margin note anchor".into());
        }
        Ok(())
    }
}
