//! Sequential column flow. Width-dependent line breaks and deferred artwork
//! must agree on the current track before the next block can be measured.
//! Store indices, not references, while the body vector is still growing.
use super::{Block, Float, Layout, Placement, Result, Row, header, snap, split};

impl Layout {
    fn usable(self) -> f64 {
        self.width - 2. * self.margin - f64::from(self.columns - 1) * self.gap
    }

    pub(super) fn track(self, col: u8) -> f64 {
        self.widths.map_or_else(
            || self.column_width(),
            |w| w[usize::from(col - 1)] * self.usable(),
        )
    }

    fn x(self, col: u8) -> f64 {
        self.margin + (1..col).map(|i| self.track(i) + self.gap).sum::<f64>()
    }

    fn height_of(self, h: f64) -> f64 {
        self.grid.map_or(h, |g| snap(h, g))
    }
}

#[derive(Clone, Copy)]
struct Cursor {
    page: usize,
    col: u8,
    top: f64,
    y: f64,
    bottom: f64,
    notes: f64,
}

impl Cursor {
    fn new(page: usize, top: f64) -> Self {
        Self {
            page,
            col: 1,
            top,
            y: top,
            bottom: top,
            notes: 0.,
        }
    }

    fn next(&mut self, layout: Layout) {
        if self.col == layout.columns {
            *self = Self::new(self.page + 1, layout.margin_y);
        } else {
            self.col += 1;
            self.y = self.top;
            self.notes = 0.;
        }
    }

    fn push(&mut self, h: f64) {
        self.y += h;
        self.bottom = self.bottom.max(self.y);
    }
}

/// A heading, kept paragraph end or footnote anchor already measured in
/// the previous block. It travels with the first line if that line moves.
#[derive(Clone, Copy, Default)]
struct Keep {
    count: usize,
    height: f64,
    width: f64,
}

/// The same inexpensive cursor is used for measuring and committing a
/// paragraph. A queued float reserves the top of the following column.
#[derive(Clone, Copy)]
pub(super) struct Tracks {
    layout: Layout,
    current: Cursor,
    future: Option<Cursor>,
    keep: Keep,
}

impl Tracks {
    pub(super) fn width(&self) -> f64 {
        self.layout.track(self.current.col)
    }

    pub(super) fn narrowest(&self) -> f64 {
        (1..=self.layout.columns)
            .map(|i| self.layout.track(i))
            .fold(f64::INFINITY, f64::min)
    }

    fn free(&self) -> f64 {
        if self.keep.width > self.width() + 0.01 {
            return -1.;
        }
        self.layout.height - self.layout.margin_y - self.current.y - self.current.notes
    }

    pub(super) fn advance(&mut self) {
        if let Some(mut reserved) = self.future.take() {
            if reserved.page == self.current.page {
                reserved.bottom = reserved.bottom.max(self.current.bottom);
            }
            self.current = reserved;
        } else {
            self.current.next(self.layout);
        }
        self.current.push(self.keep.height);
    }

    fn try_line(&mut self, height: f64) -> bool {
        let h = self.layout.height_of(height);
        if h > self.free() + 1e-8 {
            return false;
        }
        self.current.push(h);
        true
    }
    /// Commit a track at a time. Look ahead in the *destination* width when
    /// protecting the last few lines. Two narrow lines may fit on one wide one.
    pub(super) fn wrap(
        mut self,
        b: &Block,
        cap_rows: usize,
        len: usize,
        measure: impl Fn(usize, usize, f64) -> (usize, f64),
        ends: &mut Vec<usize>,
    ) -> Result<Vec<(f64, u8)>> {
        let orphans = usize::from(b.orphans.unwrap_or(2)).max(cap_rows);
        let widows = usize::from(b.widows.unwrap_or(2));
        let mut lines = Vec::new();
        let mut skips = 0;
        let mut start = 0;
        while start < len {
            let first = ends.len();
            let width = self.width();
            while start < len {
                let (end, h) = measure(start, ends.len(), width);
                if start == end || !self.try_line(h) {
                    break;
                }
                ends.push(end);
                lines.push((width, if ends.len() == first + 1 { skips } else { 0 }));
                start = end;
            }
            if start == len {
                break;
            }
            let keep = std::mem::take(&mut self.keep);
            self.advance();
            // A bounded probe is enough. No line after the widow threshold
            // could affect this boundary.
            while ends.len() > first {
                let mut probe = start;
                for line in 0..widows - 1 {
                    let (end, _) = measure(probe, ends.len() + line, self.width());
                    if end == probe {
                        break;
                    }
                    probe = end;
                    if probe == len {
                        break;
                    }
                }
                if probe < len && (first != 0 || ends.len() >= orphans) {
                    break;
                }
                ends.pop();
                lines.pop();
                start = ends.last().copied().unwrap_or(0);
            }
            if ends.is_empty() {
                self.keep = keep;
                self.current.push(keep.height);
            }
            skips = if ends.len() > first { 1 } else { skips + 1 };
            if skips > self.layout.columns + 1 {
                return Err(format!("cannot fit {} in a column with its line limits", b.id).into());
            }
        }
        Ok(lines)
    }
}

struct Position {
    page: usize,
    col: u8,
    y: f64,
    index: usize,
    repeated: bool,
}

pub(super) struct Plan {
    tracks: Tracks,
    positions: Vec<Position>,
    top: f64,
    deferred: bool,
}

impl Plan {
    pub(super) fn new(layout: Layout, blocks: &[Block], top: f64) -> Option<Self> {
        if layout.widths.is_none()
            && !blocks
                .iter()
                .take_while(|b| b.kind != "pagebreak")
                .any(|b| matches!(b.float, Float::Top | Float::Next))
        {
            return None;
        }
        let tracks = Tracks {
            layout,
            current: Cursor::new(1, top),
            future: None,
            keep: Keep::default(),
        };
        Some(Self {
            tracks,
            positions: vec![],
            top,
            deferred: false,
        })
    }

    pub(super) fn column_break(&mut self) {
        self.tracks.advance();
    }

    pub(super) fn lines<'a>(&'a self, b: &'a Block) -> Option<(&'a Tracks, &'a Block)> {
        (b.kind == "p"
            && b.container.is_none()
            && !b.span_all
            && self.tracks.layout.widths.is_some())
        .then_some((&self.tracks, b))
    }

    /// Reserve a future track without advancing the prose cursor. A span
    /// closes all open tracks and starts the next flow below its baseline.
    pub(super) fn begin(
        &mut self,
        b: &Block,
        opening: &[Row],
        span: bool,
        body: &[Row],
    ) -> Result<f64> {
        let t = &mut self.tracks;
        let l = t.layout;
        if self.positions.is_empty() && t.current.page == 1 && t.current.col == 1 {
            t.current = Cursor::new(1, self.top + l.height_of(opening.iter().map(|r| r.h).sum()));
            if t.free() < 0. {
                return Err("opening exceeds the page".into());
            }
        }
        self.deferred = b.float == Float::Next
            || (b.float == Float::Top && (t.current.y > t.current.top || t.future.is_some()));
        if self.deferred {
            let mut target = t.future.unwrap_or_else(|| {
                let mut cursor = t.current;
                if span {
                    cursor = Cursor::new(cursor.page + 1, l.margin_y);
                } else {
                    cursor.next(l);
                }
                cursor
            });
            if span && (target.page == t.current.page || target.col != 1) {
                target = Cursor::new(target.page + 1, l.margin_y);
            }
            t.future = Some(target);
        } else if span && t.future.is_some() {
            t.advance();
        }
        if span {
            return Ok(l.width - 2. * l.margin);
        }
        if self.deferred {
            return Ok(l.track(t.future.unwrap().col));
        }
        for p in self.positions.iter().rev() {
            let row = &body[p.index];
            let anchor = b.kind == "footnote" && t.keep.count == 0;
            if p.col != t.current.col
                || p.page != t.current.page
                || p.repeated
                || p.y < 0.
                || (!row.keep && !anchor)
            {
                break;
            }
            t.keep.count += 1;
            t.keep.height += row.h;
            t.keep.width = t.keep.width.max(row.w - row.protrusion);
        }
        Ok(t.width())
    }

    pub(super) fn record(&mut self, start: usize, rows: &mut [Row], fluid: bool) -> Result<()> {
        let mut t = self.tracks;
        self.tracks.keep = Keep::default();
        if rows.is_empty() {
            return Ok(());
        }
        if self.deferred {
            t.advance();
        }
        let l = t.layout;
        let mut i = 0;
        // The final keep crosses a block boundary. It cannot prevent a
        // self-contained block from fitting at the end of a region.
        let last = rows.len() - 1;
        let keep = std::mem::take(&mut rows[last].keep);
        for r in rows.iter_mut() {
            r.h = l.height_of(r.h);
        }
        while i < rows.len() {
            let r = &rows[i];
            for _ in 0..r.track_break {
                t.advance();
            }
            let span = r.span_all;
            if span {
                t.current = Cursor::new(t.current.page, t.current.bottom);
            }
            let mut attempts = 0;
            let count = loop {
                let group = &rows[i..];
                let count = if fluid {
                    usize::from(r.h <= t.free() + 1e-8)
                } else {
                    split(group, t.free() + 1e-8)
                };
                if count > 0
                    && (span
                        || rows[i..i + count]
                            .iter()
                            .all(|r| r.w <= t.width() + r.protrusion + 0.01))
                {
                    break count;
                }
                attempts += 1;
                if fluid || attempts > l.columns + 1 {
                    return Err(format!("line {}: cannot fit {} in a column", r.line, r.id).into());
                }
                if span {
                    t.current = Cursor::new(t.current.page + 1, l.margin_y);
                } else {
                    t.advance();
                }
            };
            if t.keep.count > 0 {
                let dy = t.current.y - self.tracks.current.y;
                if t.current.page != self.tracks.current.page
                    || t.current.col != self.tracks.current.col
                {
                    for p in self.positions.iter_mut().rev().take(t.keep.count) {
                        p.y += dy;
                        p.page = t.current.page;
                        p.col = t.current.col;
                    }
                }
                t.keep = Keep::default();
            }
            let group = &rows[i..i + count];
            for (j, row) in header(group).into_iter().chain(group).enumerate() {
                let repeated = j == 0 && header(group).is_some();
                let index = start + i + j.saturating_sub(usize::from(header(group).is_some()));
                let c = &mut t.current;
                let mut y = c.y;
                if row.kind == "footnote" {
                    c.notes += row.h;
                    c.bottom = l.height - l.margin_y;
                    y = -c.notes;
                } else {
                    c.push(row.h);
                }
                self.positions.push(Position {
                    page: c.page,
                    col: if span { 0 } else { c.col },
                    y,
                    index,
                    repeated,
                });
            }
            i += count;
            if span {
                t.current = Cursor::new(t.current.page, t.current.bottom);
            }
            if !fluid && i < rows.len() {
                if span {
                    t.current = Cursor::new(t.current.page + 1, l.margin_y);
                } else {
                    t.advance();
                }
            }
        }
        rows[last].keep = keep;
        if self.deferred {
            self.tracks.future = Some(t.current);
        } else {
            self.tracks = t;
        }
        Ok(())
    }

    pub(super) fn finish<'a>(self, head: &'a [Row], rows: &'a [Row]) -> Vec<Placement<'a>> {
        let l = self.tracks.layout;
        let mut out = Vec::with_capacity(self.positions.len() + head.len());
        let mut top = l.margin_y;
        for r in head {
            out.push(Placement::full_width(r, 1, l.margin, &mut top));
        }
        let mut notes = std::collections::BTreeMap::new();
        for p in &self.positions {
            if p.y < 0. {
                notes.insert((p.page, p.col), l.height - l.margin_y + p.y);
            }
        }
        for p in self.positions {
            let mut line = &rows[p.index];
            if p.repeated {
                line = line.repeat.as_deref().unwrap();
            }
            let mut y = p.y;
            if y < 0. {
                let next = notes.get_mut(&(p.page, p.col)).unwrap();
                y = *next;
                *next += line.h;
            }
            out.push(Placement {
                page: p.page,
                col: p.col,
                measure: l.track(p.col.max(1)),
                x: l.x(p.col),
                y,
                line,
            });
        }
        out.sort_by_key(|p| p.page);
        out
    }
}
