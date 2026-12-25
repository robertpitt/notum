//! Pack each unbreakable row as a single pagination item. Expand back into
//! ordinary placements before building anchors, links or PDF semantics.
use super::*;
use notum_parser::Container;

pub(super) fn bounds(c: &Container, width: f64) -> Result<(f64, f64)> {
    let gap = c.gap_mm * MM;
    let available = width - gap * (f64::from(c.tracks.iter().sum::<u8>()) - 1.);
    if !available.is_finite() || available <= 0. {
        return Err("no room in row after gaps".into());
    }
    Ok(if let Some(i) = c.column {
        (
            available * c.widths[..i].iter().sum::<f64>()
                + gap * f64::from(c.tracks[..i].iter().sum::<u8>()),
            available * c.widths[i] + gap * (f64::from(c.tracks[i]) - 1.),
        )
    } else {
        (0., width)
    })
}

#[derive(Default)]
pub(super) struct Pack {
    children: Vec<(f64, f64, Row)>,
    bottom: [f64; 8],
    height: f64,
}
impl Pack {
    pub fn append(
        &mut self,
        c: &Container,
        x: f64,
        width: f64,
        lines: impl Iterator<Item = Row>,
    ) -> Result<()> {
        let mut y = c.column.map_or(self.height, |i| self.bottom[i]);
        for line in lines {
            if line.w > width + line.protrusion + 0.01 {
                return Err(format!(
                    "line {}: {} exceeds its box, widen the box or shorten the content",
                    line.line, line.id
                )
                .into());
            }
            let top = y;
            y += line.h;
            self.children.push((x, top, line));
        }
        self.height = self.height.max(y);
        if let Some(i) = c.column {
            self.bottom[i] = y;
        }
        Ok(())
    }
    pub fn finish(&mut self, c: &Container, width: f64) -> Result<Row> {
        let packed = std::mem::take(self);
        let (_, _, child) = packed.children.first().ok_or("empty row")?;
        let mut item = row(
            &child.id,
            if c.panel { "panel" } else { "row" },
            "",
            width,
            packed.height,
            String::new(),
        );
        item.line = child.line;
        item.span_all = c.span;
        item.children = packed.children;
        Ok(item)
    }
}

pub(super) fn expand<'a>(batch: Vec<Placement<'a>>, placed: &mut Vec<Placement<'a>>) {
    for mut item in batch {
        if item.line.children.is_empty() {
            item.x += item.line.x_offset;
            placed.push(item);
            continue;
        }
        for (dx, dy, line) in &item.line.children {
            placed.push(Placement {
                line,
                page: item.page,
                col: item.col,
                measure: item.measure,
                x: item.x + dx + line.x_offset,
                y: item.y + dy,
            });
        }
    }
}
