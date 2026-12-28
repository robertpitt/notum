//! MathML table metrics. Rules and labels use the same cumulative offsets.
//! Each gap list repeats its final entry for the remaining row/column pairs.
use super::*;

fn gaps(
    list: Option<&str>,
    count: usize,
    em: f64,
    default: f64,
    face: &Face<'_>,
) -> Result<Vec<f64>> {
    let mut values = Vec::with_capacity(count);
    if let Some(list) = list {
        for token in list.split_whitespace() {
            let value = length(token, em, face)?;
            if value < 0. {
                return Err("negative math table gap".into());
            }
            values.push(value);
        }
    }
    values.resize(count, values.last().copied().unwrap_or(default));
    Ok(values)
}

fn rules(list: Option<&str>, double: Option<&str>, count: usize) -> Result<Vec<u8>> {
    let mut values = Vec::with_capacity(count);
    for token in list.unwrap_or("").split_whitespace() {
        values.push(match token {
            "solid" => 1,
            "none" => 0,
            _ => return Err("unsupported math table rule".into()),
        });
    }
    values.resize(count, values.last().copied().unwrap_or(0));
    for index in double.unwrap_or("").split_whitespace() {
        let i = index
            .parse::<usize>()?
            .checked_sub(1)
            .ok_or("invalid repeated rule")?;
        let line = values
            .get_mut(i)
            .filter(|n| **n == 1)
            .ok_or("invalid repeated rule")?;
        *line = 2;
    }
    Ok(values)
}

fn frame_rules(n: Elem) -> Result<[u8; 4]> {
    match (n.attribute("frame"), n.attribute("data-frame")) {
        (Some("solid"), None) => Ok([1; 4]),
        (None, None) => Ok([0; 4]),
        (None, Some(values)) => {
            let mut parts = values.split_whitespace();
            let mut frame = [0; 4];
            for side in &mut frame {
                *side = parts
                    .next()
                    .and_then(|n| n.parse().ok())
                    .filter(|&n| n <= 2)
                    .ok_or("invalid math table frame")?;
            }
            if parts.next().is_some() {
                return Err("invalid math table frame".into());
            }
            Ok(frame)
        }
        _ => Err("invalid math table frame".into()),
    }
}

fn column_count(row: Elem) -> Result<usize> {
    if let [cell] = row.children.as_slice()
        && let Some(value) = cell.attribute("columnspan")
    {
        let count = value.parse::<usize>()?;
        if !(2..=1024).contains(&count) {
            return Err("invalid math column span".into());
        }
        return Ok(count);
    }
    if row
        .children
        .iter()
        .any(|c| c.attribute("columnspan").is_some())
    {
        return Err("expected a full-width heading".into());
    }
    Ok(row.children.len())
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
        let cols = column_count(rows.first().ok_or("empty table")?)?;
        if cols == 0 {
            return Err("empty matrix row".into());
        }
        let paragraph = if n.attribute("data-parbox") == Some("true") {
            let width = length(
                n.attribute("width").ok_or("missing paragraph width")?,
                em,
                &self.face,
            )?;
            if width <= 0. || cols != 1 {
                return Err("invalid paragraph box".into());
            }
            Some(width)
        } else {
            None
        };
        let alignment = n.attribute("columnalign").unwrap_or("center");
        let align = alignment.split_whitespace().collect::<Vec<_>>();
        let gap = if alignment == "left" { em } else { 0.5 * em };
        let column_gaps = gaps(n.attribute("columnspacing"), cols - 1, em, gap, &self.face)?;
        let row_gaps = gaps(
            n.attribute("rowspacing"),
            rows.len() - 1,
            em,
            0.,
            &self.face,
        )?;
        let vertical = rules(
            n.attribute("columnlines"),
            n.attribute("data-double-columnlines"),
            cols - 1,
        )?;
        let horizontal = rules(
            n.attribute("rowlines"),
            n.attribute("data-double-rowlines"),
            rows.len() - 1,
        )?;
        let [above, right, below, left] = frame_rules(n)?;
        // The surrounding delimiters already supply side bearings. Leave just
        // a thin buffer, while aligned equations need no exterior padding.
        let outer = if let Some(value) = n.attribute("data-array-padding") {
            let side = length(value, em, &self.face)?;
            if side < 0. {
                return Err("negative array separation".into());
            }
            side
        } else if n.attribute("columnspacing").is_some() || paragraph.is_some() {
            0.
        } else {
            0.04 * em
        };
        let outer = if left + right > 0 {
            outer.max(0.25 * em)
        } else {
            outer
        };
        let stretch = n
            .attribute("data-array-stretch")
            .unwrap_or("1")
            .parse::<f64>()?;
        if !(0.1..=10.).contains(&stretch) {
            return Err("invalid array stretch".into());
        }
        let mut widths = vec![0_f64; cols];
        let mut heading_width = 0_f64;
        let mut cells = Vec::with_capacity(rows.len());
        let cell_level = if n.attribute("displaystyle") == Some("true") {
            0
        } else {
            level.max(1)
        };
        for &row in &rows {
            let children = children(row);
            if !row.has_tag_name("mtr") || column_count(row)? != cols {
                return Err("invalid matrix".into());
            }
            let mut line = Vec::with_capacity(children.len());
            for (j, cell) in children.into_iter().enumerate() {
                if !cell.has_tag_name("mtd") {
                    return Err("invalid matrix cell".into());
                }
                let mut b = self.layout(cell, cell_level)?;
                if let Some(limit) = paragraph
                    && b.w > limit
                {
                    let body = cell
                        .first_element_child()
                        .filter(|n| n.has_tag_name("mrow"))
                        .ok_or("expected paragraph row")?;
                    b = self.break_row(body, limit, cell_level, true)?.mark(cell);
                }
                if cell.attribute("columnspan").is_some() {
                    heading_width = heading_width.max(b.w);
                } else {
                    widths[j] = widths[j].max(b.w);
                }
                line.push(b);
            }
            cells.push(line);
        }
        if let Some(limit) = paragraph {
            widths[0] = limit
        }
        let content_width = widths.iter().sum::<f64>() + column_gaps.iter().sum::<f64>();
        if heading_width > content_width {
            let extra = (heading_width - content_width) / cols as f64;
            for w in &mut widths {
                *w += extra
            }
        }
        if let Some(width) = width {
            // A second alignment pair often holds a short row condition.
            // Keep its natural measure and wrap only the first right-hand side.
            let has_condition = cols == 4
                && alignment == "right left right left"
                && n.attribute("columnspacing") == Some("0em 2em 0em")
                && widths[2] == 0.;
            if (!has_condition && (cols != 2 || alignment != "right left"))
                || n.attribute("columnlines").is_some()
                || cells.iter().any(|line| line.len() != cols)
            {
                return Err(crate::TooWide.into());
            }
            let available = width
                - widths[0]
                - widths[2..].iter().sum::<f64>()
                - column_gaps.iter().sum::<f64>()
                - 2. * outer;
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
        let mut segments = Vec::new();
        let mut start = 0.;
        for (i, (&row, line)) in rows.iter().zip(cells).enumerate() {
            // Default 1.2 em array strut above and below the baseline.
            // A tall formula grows only its own row.
            let mut up = 0.84 * em * stretch;
            let mut down = 0.36 * em * stretch;
            let mut r = Frame {
                w: out.w,
                ..Frame::default()
            };
            let heading = line.len() != cols;
            for (j, b) in line.into_iter().enumerate() {
                up = up.max(b.up + 0.14 * em);
                down = down.max(b.down + 0.14 * em);
                let (alignment, room) = if heading {
                    (row.children[j].attribute("columnalign"), out.w - 2. * outer)
                } else {
                    (align.get(j).or_else(|| align.last()).copied(), widths[j])
                };
                let offset = match alignment {
                    Some("right") => room - b.w,
                    Some("left") => 0.,
                    _ => (room - b.w) / 2.,
                };
                r.put(b, offsets[j] + offset, 0.);
            }
            let baseline = height + up;
            let gap = row_gaps.get(i).copied().unwrap_or_default();
            if heading {
                let boundary = height - i.checked_sub(1).map_or(0., |j| row_gaps[j] / 2.);
                if boundary > start {
                    segments.push((start, boundary));
                }
                start = baseline + down + gap / 2.;
            }
            height = baseline + down + gap;
            placements.push((r.mark(row), baseline, height - gap / 2.));
        }
        if height > start {
            segments.push((start, height))
        }
        let top = -height / 2. - axis;
        for (i, (row, base, border)) in placements.into_iter().enumerate() {
            out.put(row, 0., base + top);
            for dy in shifts(horizontal.get(i).copied().unwrap_or(0), thickness) {
                out.rule(0., top + border - thickness / 2. + dy, out.w, thickness);
            }
        }
        for (j, count) in vertical.into_iter().enumerate() {
            for dx in shifts(count, thickness) {
                for &(start, end) in &segments {
                    out.rule(
                        offsets[j] + widths[j] + (column_gaps[j] - thickness) / 2. + dx,
                        top + start,
                        thickness,
                        end - start,
                    );
                }
            }
        }
        for i in 0..above {
            out.rule(0., top + f64::from(i) * 3. * thickness, out.w, thickness)
        }
        for i in 0..below {
            out.rule(
                0.,
                top + height - (1. + f64::from(i) * 3.) * thickness,
                out.w,
                thickness,
            )
        }
        for i in 0..left {
            out.rule(f64::from(i) * 3. * thickness, top, thickness, height)
        }
        for i in 0..right {
            out.rule(
                out.w - (1. + f64::from(i) * 3.) * thickness,
                top,
                thickness,
                height,
            )
        }
        out.up = -top;
        out.down = height + top;
        Ok(out)
    }
}

fn shifts(count: u8, thickness: f64) -> impl Iterator<Item = f64> {
    (0..count).map(move |i| {
        if count == 1 {
            0.
        } else {
            (f64::from(i) - 0.5) * 3. * thickness
        }
    })
}
