//! MathML table metrics. Rules and labels use the same cumulative offsets.
//! Each gap list repeats its final entry for the remaining row/column pairs.
use super::*;

fn gaps(list: Option<&str>, count: usize, em: f64, default: f64) -> Result<Vec<f64>> {
    let mut values = Vec::with_capacity(count);
    if let Some(list) = list {
        for token in list.split_whitespace() {
            let value = length(token, em)?;
            if value < 0. {
                return Err("negative math table gap".into());
            }
            values.push(value);
        }
    }
    values.resize(count, values.last().copied().unwrap_or(default));
    Ok(values)
}

fn rules(list: Option<&str>, count: usize) -> Result<Vec<bool>> {
    let mut values = Vec::with_capacity(count);
    for token in list.unwrap_or("").split_whitespace() {
        values.push(match token {
            "solid" => true,
            "none" => false,
            _ => return Err("unsupported math table rule".into()),
        });
    }
    values.resize(count, values.last().copied().unwrap_or(false));
    Ok(values)
}

impl Engine<'_> {
    // Keep matrix cells atomic. For an over-wide alignment, the left-hand
    // side sets the alignment mark, then the right-hand cell can reflow.
    pub(super) fn table(&mut self, n: Elem, level: u8, width: Option<f64>) -> Result<Frame> {
        let em = self.size(level);
        let scale = em / f64::from(self.face.units_per_em());
        let axis = scale * f64::from(self.c.axis_height().value);
        let thickness = scale * f64::from(self.c.fraction_rule_thickness().value);
        let rows = children(n);
        let cols = children(*rows.first().ok_or("empty table")?).len();
        if cols == 0 {
            return Err("empty matrix row".into());
        }
        let alignment = n.attribute("columnalign").unwrap_or("center");
        let align = alignment.split_whitespace().collect::<Vec<_>>();
        let gap = if alignment == "left" { em } else { 0.5 * em };
        let column_gaps = gaps(n.attribute("columnspacing"), cols - 1, em, gap)?;
        let row_gaps = gaps(n.attribute("rowspacing"), rows.len() - 1, em, 0.)?;
        let vertical = rules(n.attribute("columnlines"), cols - 1)?;
        let horizontal = rules(n.attribute("rowlines"), rows.len() - 1)?;
        // The surrounding delimiters already supply side bearings. Leave just
        // a thin buffer, while aligned equations need no exterior padding.
        let outer = if n.attribute("columnspacing").is_some() {
            0.
        } else {
            0.04 * em
        };
        let mut widths = vec![0_f64; cols];
        let mut cells = Vec::with_capacity(rows.len());
        let cell_level = if n.attribute("displaystyle") == Some("true") {
            0
        } else {
            level.max(1)
        };
        for &row in &rows {
            let children = children(row);
            if !row.has_tag_name("mtr") || children.len() != cols {
                return Err("invalid matrix".into());
            }
            let mut line = Vec::with_capacity(cols);
            for (j, cell) in children.into_iter().enumerate() {
                if !cell.has_tag_name("mtd") {
                    return Err("invalid matrix cell".into());
                }
                let b = self.layout(cell, cell_level)?;
                widths[j] = widths[j].max(b.w);
                line.push(b);
            }
            cells.push(line);
        }
        if let Some(width) = width {
            if cols != 2 || alignment != "right left" || n.attribute("columnspacing").is_none() {
                return Err(crate::TooWide.into());
            }
            let available = width - widths[0] - column_gaps[0] - 2. * outer;
            if available <= 0. {
                return Err(crate::TooWide.into());
            }
            widths[1] = 0.;
            for (&row, line) in rows.iter().zip(&mut cells) {
                if line[1].w > available {
                    let right = children(row)[1];
                    let content = right.first_element_child().ok_or("empty alignment")?;
                    if !content.has_tag_name("mrow") {
                        return Err("expected an alignment group".into());
                    }
                    line[1] = self
                        .break_row(content, available, cell_level, true)?
                        .mark(right);
                }
                widths[1] = widths[1].max(line[1].w);
            }
        }
        let mut x = outer;
        let mut offsets = Vec::with_capacity(cols);
        for (j, w) in widths.iter().enumerate() {
            offsets.push(x);
            x += w + column_gaps.get(j).copied().unwrap_or_default();
        }
        let mut out = Frame {
            w: x + outer,
            ..Frame::default()
        };
        let mut placements = Vec::with_capacity(rows.len());
        let mut height = 0.;
        for (i, (&row, line)) in rows.iter().zip(cells).enumerate() {
            // Default 1.2 em array strut above and below the baseline.
            // A tall formula grows only its own row.
            let mut up = 0.84 * em;
            let mut down = 0.36 * em;
            let mut r = Frame {
                w: out.w,
                ..Frame::default()
            };
            for (j, b) in line.into_iter().enumerate() {
                up = up.max(b.up + 0.14 * em);
                down = down.max(b.down + 0.14 * em);
                let offset = match align.get(j).or_else(|| align.last()) {
                    Some(&"right") => widths[j] - b.w,
                    Some(&"left") => 0.,
                    _ => (widths[j] - b.w) / 2.,
                };
                r.put(b, offsets[j] + offset, 0.);
            }
            let baseline = height + up;
            let gap = row_gaps.get(i).copied().unwrap_or_default();
            height = baseline + down + gap;
            placements.push((r.mark(row), baseline, height - gap / 2.));
        }
        let top = -height / 2. - axis;
        for (i, (row, base, border)) in placements.into_iter().enumerate() {
            out.put(row, 0., base + top);
            if horizontal.get(i) == Some(&true) {
                out.rule(0., top + border - thickness / 2., out.w, thickness);
            }
        }
        for (j, solid) in vertical.into_iter().enumerate() {
            if solid {
                out.rule(
                    offsets[j] + widths[j] + (column_gaps[j] - thickness) / 2.,
                    top,
                    thickness,
                    height,
                );
            }
        }
        out.up = -top;
        out.down = height + top;
        Ok(out)
    }
}
