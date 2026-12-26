//! Split logical flow at explicit page changes and lexical column boundaries.
//! A boundary starts a new measure, but only @pagebreak forces a new page.
use super::{Block, Layout, MM, Placement, Result, Row};
use notum_parser::{ColumnRegion, PageGeometry};
use std::ops::Range;

#[derive(Clone, Copy)]
pub(super) struct Settings<'a> {
    pub layout: Layout,
    pub running: [Option<&'a str>; 6],
    pub automatic_notum: bool,
}

impl Layout {
    fn set_sheet(&mut self, sheet: PageGeometry) {
        self.width = sheet.width_mm * MM;
        self.height = sheet.height_mm * MM;
        self.margin = sheet.margin_x_mm * MM;
        self.margin_y = sheet.margin_y_mm * MM;
    }
}

pub(super) struct Region<'a> {
    pub blocks: Range<usize>,
    pub settings: Settings<'a>,
    pub fresh_page: bool,
    pub art: Option<Row>,
    pub head: Vec<Row>,
    pub body: Vec<Row>,
    pub tail: Vec<Row>,
}

pub(super) fn split<'a>(
    blocks: &'a [Block],
    regions: &[ColumnRegion],
    mut settings: Settings<'a>,
) -> Result<Vec<Region<'a>>> {
    let mut result = vec![];
    let mut scopes = regions.iter().peekable();
    let mut outer = None;
    let mut first = 0;
    let mut fresh_page = true;
    for i in 0..=blocks.len() {
        let boundary = blocks.get(i).filter(|b| b.kind == "pagebreak");
        let opening = scopes.peek().is_some_and(|r| i == r.blocks.start);
        let closing = outer.is_some_and(|(end, _)| i == end);
        if i < blocks.len() && !opening && !closing && boundary.is_none() {
            continue;
        }
        if i > first {
            result.push(Region {
                blocks: first..i,
                settings,
                fresh_page,
                art: None,
                head: vec![],
                body: vec![],
                tail: vec![],
            });
            fresh_page = false;
        }
        first = i;
        if closing {
            settings = outer.take().unwrap().1;
        }
        if opening {
            let scope = scopes.next().unwrap();
            outer = Some((scope.blocks.end, settings));
            settings.layout.columns = scope.columns;
            settings.layout.gap = scope.gap_mm * MM;
            settings.layout.widths = scope.widths;
            settings.layout.balance = scope.balance;
        }
        if let Some(b) = boundary {
            first += 1;
            fresh_page = true;
            let layout = &mut settings.layout;
            if let Some(count) = b.new_columns {
                layout.columns = count;
                layout.widths = None;
            }
            if let Some(change) = &b.page_change {
                if let Some(sheet) = change.geometry {
                    layout.set_sheet(sheet);
                    // A column scope can end partway down the new page.
                    // Restore its outer tracks without changing sheets.
                    if let Some((_, prior)) = &mut outer {
                        prior.layout.set_sheet(sheet);
                    }
                }
                if let Some(gap) = change.gap_mm {
                    layout.gap = gap * MM;
                }
                layout.widths = change.widths.or(layout.widths);
                layout.balance = change.balance.unwrap_or(layout.balance);
                // The legacy footer reset restores numbering, while an explicit
                // centre slot (including off) replaces the automatic notum.
                if !matches!(change.footer, notum_parser::RunningText::Inherit) {
                    settings.automatic_notum =
                        matches!(change.footer, notum_parser::RunningText::Off);
                }
                if !matches!(change.running[4], notum_parser::RunningText::Inherit) {
                    settings.automatic_notum = false;
                }
                settings.running[0] = change.header.resolve(settings.running[0]);
                settings.running[4] = change.footer.resolve(settings.running[4]);
                for (slot, pattern) in settings.running.iter_mut().zip(&change.running) {
                    *slot = pattern.resolve(*slot);
                }
            }
        }
        settings.layout.validate_columns()?;
    }
    Ok(result)
}

/// For ordinary column flow, insert each note's lines immediately after
/// the marker line before calculating legal breaks. Pagination moves their
/// ink to the foot of the column. Paragraph keeps transfer to the note end.
pub(super) fn attach_notes(body: &mut Vec<Row>) -> Result<()> {
    let end = body
        .iter()
        .rposition(|r| r.kind != "footnote")
        .ok_or("missing note owner")?
        + 1;
    let owner = &body[end - 1].id;
    let start = end
        - body[..end]
            .iter()
            .rev()
            .take_while(|r| &r.id == owner)
            .count();
    let mut notes = std::collections::HashMap::<_, Vec<Row>>::new();
    for row in body.drain(end..) {
        notes.entry(row.id.clone()).or_default().push(row);
    }
    for mut row in body.split_off(start) {
        let mut attached = Vec::new();
        for id in &row.links {
            if let Some(group) = notes.remove(id) {
                attached.extend(group);
            }
        }
        if let Some(last) = attached.last_mut() {
            last.keep = row.keep;
            row.keep = true;
        }
        body.push(row);
        body.extend(attached);
    }
    if !notes.is_empty() {
        return Err("missing inline footnote marker".into());
    }
    Ok(())
}

/// Space already used by earlier column scopes on the last sheet. Both
/// paginators take a starting height. Include existing notes in that budget,
/// then translate only the prose on the shared sheet back to its actual top.
#[derive(Default)]
pub(super) struct Continuation {
    text_end: f64,
    notes: f64,
}

impl Continuation {
    pub fn start(&mut self, layout: Layout, fresh: bool) -> f64 {
        if fresh {
            self.text_end = layout.margin_y;
            self.notes = 0.;
        }
        (self.text_end + self.notes).min(layout.height - layout.margin_y)
    }

    pub fn finish(
        &mut self,
        layout: Layout,
        placed: &mut [Placement<'_>],
        batch: &mut [Placement<'_>],
    ) {
        let bottom = layout.height - layout.margin_y;
        let page = batch.last().unwrap().page;
        let prior = placed.last().map_or(0, |p| p.page);
        let mut added = 0_f64;
        let mut text_end = layout.margin_y;
        let mut notes = 0_f64;
        for p in batch {
            if p.line.kind == "footnote" {
                // Different columns share a band as tall as their longest note stack.
                if p.page == prior {
                    added = added.max(bottom - p.y);
                }
                if p.page == page {
                    notes = notes.max(bottom - p.y);
                }
            } else {
                if p.page == prior {
                    p.y -= self.notes;
                }
                if p.page == page {
                    text_end = text_end.max(p.y + p.line.h);
                }
            }
        }
        // Earlier scopes' notes sit above the new band in reading order.
        if self.notes > 0. && added > 0. {
            for p in placed.iter_mut().rev().take_while(|p| p.page == prior) {
                if p.line.kind == "footnote" {
                    p.y -= added;
                }
            }
        }
        self.text_end = text_end;
        self.notes = if page == prior {
            self.notes + notes
        } else {
            notes
        };
    }
}
