//! Measure columns from their widest unbreakable words. Pagination receives
//! one indivisible row per record and a shared continuation header.
use super::{Arc, Block, Fonts, Inline, Result, Row, Theme, compose, esc, row};
use super::{paragraph::cell_width, words::cell_words};
use notum_page::{Bounds, Drawing, Paint};
use notum_parser::{ColumnWidth, Table, TableCell, TableRules};
use std::{borrow::Cow, fmt::Write};

struct Geometry {
    widths: Vec<f64>,
    decimal_suffixes: Vec<f64>,
    pad: f64,
}

fn suffix(fonts: &mut Fonts, cell: &TableCell, text: &str, style: &Inline) -> Result<Option<f64>> {
    let Some((_, fraction)) = cell.decimal(text) else {
        return Ok(None);
    };
    if fraction.is_empty() {
        return Ok(Some(0.));
    }
    let face = match cell.runs.first() {
        Some(notum_parser::CellRun::Strong(_)) => 1,
        Some(notum_parser::CellRun::Emphasis(_)) => 2,
        _ => style.face.unwrap_or(0),
    };
    Ok(Some(fonts.word_width(
        face,
        fraction,
        style.size_pt.unwrap_or(8.5),
    )?))
}

/// Measure each unbreakable word and both sides of each numeric anchor.
/// Fixed columns do not absorb slack or deficits from spanning headings.
fn measure(
    fonts: &mut Fonts,
    table: &Table,
    width: f64,
    style: &mut Inline,
) -> Result<Option<Geometry>> {
    let cols = table.align.len();
    let mut min = vec![0_f64; cols];
    let mut left = vec![0_f64; cols];
    let mut right = vec![0_f64; cols];
    let mut merged = Vec::new();
    for (i, (labels, cells)) in table.rows.iter().zip(&table.cells).enumerate() {
        style.face = face(table, i);
        for (label, cell) in labels.iter().zip(cells) {
            let j = cell.column;
            let mut widest = 0_f64;
            for word in cell_words(label, cell) {
                widest = widest.max(cell_width(fonts, word, i == 0, style)?);
            }
            if cell.columns > 1 {
                merged.push((j..j + cell.columns, widest));
                continue;
            }
            if i > 0
                && table.align[j] == "decimal"
                && let Some(frac) = suffix(fonts, cell, label, style)?
            {
                left[j] = left[j].max(widest - frac);
                right[j] = right[j].max(frac);
            }
            min[j] = min[j].max(widest).max(left[j] + right[j]);
        }
    }
    let fixed: Vec<_> = table
        .widths
        .iter()
        .map(|w| match w {
            ColumnWidth::Auto => None,
            ColumnWidth::Share {
                percent,
                subtract_pt,
            } => Some(width * percent / 100. - subtract_pt),
            ColumnWidth::Percent(p) => Some(width * p / 100.),
            ColumnWidth::Points(p) => Some(*p),
        })
        .collect();
    let auto = fixed.iter().filter(|x| x.is_none()).count();
    let pads: &[f64] = if let Some(p) = &table.padding_pt {
        std::slice::from_ref(p)
    } else {
        &[3., 2., 1.5, 1.]
    };
    'trial: for &pad in pads {
        let mut widths = Vec::with_capacity(cols);
        for (j, &value) in min.iter().enumerate() {
            let needed = value + 2. * pad;
            let w = fixed[j].unwrap_or(needed);
            if w + 1e-8 < needed {
                continue 'trial;
            }
            widths.push(w);
        }
        for (range, m) in &merged {
            let deficit = m + 2. * pad - widths[range.clone()].iter().sum::<f64>();
            if deficit > 1e-8 {
                let count = fixed[range.clone()].iter().filter(|w| w.is_none()).count();
                if count == 0 {
                    continue 'trial;
                }
                for k in range.clone().filter(|&k| fixed[k].is_none()) {
                    widths[k] += deficit / count as f64;
                }
            }
        }
        let spare = width - widths.iter().sum::<f64>();
        if spare < -1e-8 {
            continue;
        }
        if auto > 0 {
            for (w, _) in widths.iter_mut().zip(&fixed).filter(|(_, f)| f.is_none()) {
                *w += spare / auto as f64;
            }
        }
        return Ok(Some(Geometry {
            widths,
            decimal_suffixes: right,
            pad,
        }));
    }
    Ok(None)
}

fn rectangle(
    svg: &mut String,
    ink: &mut Drawing,
    printing: bool,
    x: f64,
    w: f64,
    h: f64,
    color: impl Into<Cow<'static, str>>,
) -> Result<()> {
    let color = color.into();
    write!(
        svg,
        r#"<rect x="{x}" y="0" width="{w}" height="{h}" fill="{color}"/>"#
    )?;
    if printing {
        let rect = Paint::Rect(Bounds {
            x,
            y: 0.,
            width: w,
            height: h,
        });
        ink.0.push(Paint::Fill(color, Drawing::one(rect)));
    }
    Ok(())
}

fn face(table: &Table, row: usize) -> Option<usize> {
    (if row == 0 {
        table.header_face
    } else {
        table.cell_face
    })
    .map(super::face_index)
}

pub(super) fn rows(
    fonts: &mut Fonts,
    b: &Block,
    text: Vec<super::Word<'_>>,
    width: f64,
    inline: &Inline,
) -> Result<Vec<Row>> {
    let table = b.table.as_ref().ok_or("missing table data")?;

    let cols = table.align.len();
    let accent = inline.theme.accent();
    let classic = inline.theme == Theme::Default;
    let mut style = Inline {
        theme: inline.theme,
        link_color: inline.link_color,
        font: inline.font,
        skip_svg: inline.skip_svg,
        ..Inline::default()
    };
    let mut geometry = None;
    // First recover padding, then try smaller faces. Never scale below 6.5pt.
    for size in [None, Some(8.), Some(7.5), Some(7.), Some(6.5)] {
        style.size_pt = size;
        if let Some(fit) = measure(fonts, table, width, &mut style)? {
            geometry = Some(fit);
            break;
        }
    }
    let Geometry {
        widths,
        decimal_suffixes,
        pad,
    } = geometry.ok_or_else(|| {
        format!(
            "table {} too wide for column, shorten cell words or use a wider column",
            b.id
        )
    })?;
    let width = widths.iter().sum::<f64>().min(width);
    let mut headers = vec![""; cols];
    for (label, cell) in table.rows[0].iter().zip(&table.cells[0]) {
        headers[cell.column..cell.column + cell.columns].fill(label);
    }
    let mut rows = if table.caption.is_empty() {
        Vec::new()
    } else {
        compose(fonts, &b.id, "caption", text, width, inline)?
    };
    for line in &mut rows {
        line.keep = true;
        line.kind = "table-caption".into();
    }
    let mut repeat = None;
    let mut until = vec![0; cols];
    let mut divider = vec![true; cols + 1];
    let mut positions = vec![0.];
    for w in widths {
        positions.push(positions.last().unwrap() + w);
    }
    for (i, cells) in table.rows.iter().enumerate() {
        style.face = face(table, i);
        style.color = if i == 0 {
            table.header_color
        } else {
            table.cell_color
        };
        let mut svg = String::new();

        let mut ink = Drawing::default();
        let mut height = 0_f64;
        for (cell, meta) in cells.iter().zip(&table.cells[i]) {
            let j = meta.column;
            let x = positions[j];
            let w = positions[j + meta.columns] - x;
            until[j..j + meta.columns].fill(i + meta.rows);
            divider[j] = true;
            divider[j + 1..j + meta.columns].fill(false);
            let mut spans = String::new();
            if meta.columns > 1 {
                write!(spans, r#" aria-colspan="{}""#, meta.columns)?;
            }
            if meta.rows > 1 {
                write!(spans, r#" aria-rowspan="{}""#, meta.rows)?;
            }
            let role = if i == 0 { "columnheader" } else { "cell" };
            let kind = if i == 0 { "table-head" } else { "cell" };
            let align = table.align.get(j).map_or("left", String::as_str);
            let mut y = pad;
            let mut cell_ink = Drawing::default();
            write!(
                svg,
                r#"<g role="{role}" aria-colindex="{}"{spans} data-header="{}" aria-label="{}" transform="translate({x} 0)">"#,
                j + 1,
                esc(headers[j]),
                esc(cell)
            )?;
            let content = if cell.trim().is_empty() {
                Vec::new()
            } else {
                compose(
                    fonts,
                    &b.id,
                    kind,
                    cell_words(cell, meta),
                    w - 2. * pad + 1e-8,
                    &style,
                )?
            };
            for line in content {
                let offset = match align {
                    "center" => (w - line.w) / 2.,
                    "decimal" if i > 0 => {
                        let adjustment = if let Some(frac) = suffix(fonts, meta, cell, &style)? {
                            decimal_suffixes[j] - frac
                        } else {
                            0.
                        };
                        w - pad - line.w - adjustment
                    }
                    "right" | "decimal" => w - pad - line.w,
                    _ => pad,
                };
                write!(
                    svg,
                    r#"<g transform="translate({offset} {y})">{}</g>"#,
                    line.svg
                )?;
                cell_ink.put(offset, y, line.ink);
                y += line.h;
            }
            svg.push_str("</g>");
            if fonts.printing() {
                let mut content = Drawing::default();
                content.put(x, 0., cell_ink);
                ink.0.push(Paint::Cell {
                    heading: i == 0,
                    columns: meta.columns,
                    rows: meta.rows,
                    content,
                });
            }

            height = height.max(y + pad);
        }
        let grid = table.rules == TableRules::Grid;
        let mut opening = format!(r#"<g role="row" aria-rowindex="{}">"#, i + 1);
        let shade = if i == 0
            && let Some(fill) = table.header_fill
        {
            Some(Cow::Owned(fill.to_string()))
        } else if i == 0 && table.shaded_header {
            Some(Cow::Borrowed(if classic { "#e6e6e6" } else { "#d9eeec" }))
        } else if i > 0 && i % 2 == 0 && table.stripe {
            Some(Cow::Borrowed(if classic { "#f5f5f5" } else { "#edf6f5" }))
        } else {
            None
        };
        if (grid || shade.is_some())
            && let Some(step) = inline.grid
        {
            height = super::snap(height, step);
        }
        if let Some(color) = shade {
            let mut back = Drawing::default();
            rectangle(
                &mut opening,
                &mut back,
                fonts.printing(),
                0.,
                width,
                height,
                color,
            )?;
            back.0.append(&mut ink.0);
            ink = back;
        }
        svg.insert_str(0, &opening);
        if grid {
            if i == 0 {
                rectangle(&mut svg, &mut ink, fonts.printing(), 0., width, 0.4, accent)?;
            }
            for (&x, &visible) in positions.iter().zip(&divider) {
                if visible {
                    rectangle(
                        &mut svg,
                        &mut ink,
                        fonts.printing(),
                        (x - 0.2).clamp(0., (width - 0.4).max(0.)),
                        0.4,
                        height,
                        accent,
                    )?;
                }
            }
        }
        let weight = if i == 0 { 0.8 } else { 0.25 };
        // Keep a spanned group together and leave its interior rule open.
        // The leading row reserves the full height of each starting cell.
        let mut start = 0;
        while start < cols
            && (grid
                || table.rules == TableRules::Rows
                || i == 0 && table.rules == TableRules::Header)
        {
            if until[start] > i + 1 {
                start += 1;
                continue;
            }
            let mut end = start + 1;
            while end < cols && until[end] <= i + 1 {
                end += 1;
            }
            let x = positions[start];
            let length = if start == 0 && end == cols {
                width
            } else {
                positions[end] - x
            };
            let translation = if x == 0. {
                String::new()
            } else {
                format!(r#" transform="translate({x} 0)""#)
            };
            write!(
                svg,
                r#"<path{translation} d="M0 {height}H{length}" stroke="{accent}" stroke-width="{weight}"/>"#
            )?;
            if fonts.printing() {
                ink.put(
                    x,
                    0.,
                    Drawing::one(Paint::Rule {
                        dot_spacing: None,
                        y: height,
                        length,
                        weight,
                        color: accent,
                    }),
                );
            }
            start = end;
        }
        svg.push_str("</g>");
        let mut r = row(&b.id, "table", cells.join(" | "), width, height, svg);
        r.ink = ink;
        r.keep = until.iter().any(|&end| end > i + 1);
        r.words = i..i + 1;
        if i == 0 {
            r.keep = true;
            if let Some(grid) = inline.grid {
                r.h = super::snap(r.h, grid);
            }
            repeat = Some(Arc::new(r.clone()));
        } else {
            r.repeat = repeat.clone();
        }
        rows.push(r);
    }
    Ok(rows)
}

/// Reject an impossible table before pagination can orphan a caption or put
/// a continuation heading on a page without a complete row below it.
pub(super) fn validate_fit(rows: &[Row], layout: super::Layout, b: &Block) -> Result<()> {
    let available = layout.height - 2. * layout.margin_y;
    let height = |row: &Row| layout.grid.map_or(row.h, |g| super::snap(row.h, g));
    let mut opening = 0.;
    let mut heading = 0.;
    let mut group = 0.;
    for r in rows {
        if r.kind == "table-caption" {
            opening += height(r);
            continue;
        }
        if r.words.start == 0 {
            heading = height(r);
            continue;
        }
        group += height(r);
        if group + heading + opening > available {
            return Err(format!("cannot fit table {} row {} with its header{} on one page, shorten the cells or increase page height",
                b.id, r.words.start+1, if opening>0. {" and caption"}else{""}).into());
        }
        if !r.keep {
            opening = 0.;
            group = 0.;
        }
    }
    Ok(())
}
