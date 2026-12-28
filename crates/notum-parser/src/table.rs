//! Parse cell decoration separately from the article inline grammar. Literal
//! mode preserves raw cell values. Formatted cells never execute commands.
use super::{Args, Budget, MAX_COLUMNS, MAX_NODES, Result, Table, quoted};
use notum_model::{Block, CellRun, ColumnWidth, TableCell, TableRules};

fn points(s: &str) -> Result<f64> {
    if s.ends_with("mm") {
        Ok(super::quantity(s, "mm")? * 72. / 25.4)
    } else {
        super::quantity(s, "pt")
    }
}

fn widths(value: Option<&str>, columns: usize) -> Result<Vec<ColumnWidth>> {
    let Some(value) = value else {
        return Ok(vec![ColumnWidth::Auto; columns]);
    };
    let mut out = Vec::new();
    let mut percent = 0.;
    let mut shares = Vec::new();
    let mut points_total = 0.;
    for raw in quoted(value)?.split(',').map(str::trim) {
        let w = if raw == "auto" {
            ColumnWidth::Auto
        } else if raw.ends_with("fr") {
            let weight = super::quantity(raw, "fr")?;
            if weight <= 0. {
                return Err("expected a positive fractional width".into());
            }
            shares.push((out.len(), weight));
            ColumnWidth::Auto
        } else if raw.ends_with('%') {
            let n = super::quantity(raw, "%")?;
            if n <= 0. {
                return Err("column width must be positive".into());
            }
            percent += n;
            ColumnWidth::Percent(n)
        } else {
            let n = points(raw)?;
            if !(0. < n && n <= 2000.) {
                return Err("column width must be above 0 and at most 2000pt".into());
            }
            points_total += n;
            ColumnWidth::Points(n)
        };
        out.push(w);
    }
    if out.len() != columns {
        return Err("expected one width per column".into());
    }
    if percent > 100. + 1e-8
        || (percent >= 100. - 1e-8 && out.iter().any(|w| !matches!(w, ColumnWidth::Percent(_))))
    {
        return Err("column widths exceed table width".into());
    }
    if !shares.is_empty() {
        let total = shares.iter().map(|(_, weight)| weight).sum::<f64>();
        if !total.is_finite()
            || out
                .iter()
                .filter(|w| matches!(w, ColumnWidth::Auto))
                .count()
                != shares.len()
        {
            return Err("expected finite fractional widths for all remaining columns".into());
        }
        for (index, weight) in shares {
            let ratio = weight / total;
            out[index] = ColumnWidth::Share {
                percent: ratio * (100. - percent),
                subtract_pt: ratio * points_total,
            };
        }
    }
    Ok(out)
}

fn span(cell: &str) -> Result<(usize, usize, &str)> {
    let (value, horizontal) = if let Some(s) = cell.strip_prefix("@span(") {
        (s, true)
    } else if let Some(s) = cell.strip_prefix("@rows(") {
        (s, false)
    } else {
        return Ok((1, 1, cell));
    };
    let (number, rest) = value.split_once(')').ok_or("expected ) after cell span")?;
    let size = number
        .trim()
        .parse::<usize>()
        .ok()
        .filter(|s| (2..=MAX_COLUMNS).contains(s))
        .ok_or("cell span must be between 2 and 256")?;
    let body = rest
        .trim()
        .strip_prefix('{')
        .and_then(|s| s.strip_suffix('}'))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("expected { content } after cell span")?;
    if body.starts_with("@span(") || body.starts_with("@rows(") {
        return Err("nested cell spans are unsupported".into());
    }
    Ok(if horizontal {
        (size, 1, body)
    } else {
        (1, size, body)
    })
}

fn styled(
    mut input: &str,
    budget: &mut Budget,
    strict: bool,
    block: &mut Block,
) -> Result<(String, Vec<CellRun>)> {
    let mut label = String::new();
    let mut runs = Vec::new();
    while !input.is_empty() {
        budget.cell_runs += 1;
        if budget.cell_runs > MAX_NODES {
            return Err("too many table text runs".into());
        }
        if input.starts_with("\\$") || input.starts_with("\\*") {
            label.push_str(&input[1..2]);
            runs.push(CellRun::Text(input[1..2].into()));
            input = &input[2..];
        } else if input.starts_with(['*', '$']) && !notum_syntax::shortcuts::price(input) {
            let delimiter = if input.starts_with("**") {
                "**"
            } else {
                &input[..1]
            };
            let Some((inner, rest)) = input[delimiter.len()..].split_once(delimiter) else {
                if strict || delimiter == "$" {
                    return Err(format!("missing {delimiter} in rich cell"));
                }
                label.push_str(input);
                runs.push(CellRun::Text(input.into()));
                break;
            };
            if inner.trim().is_empty() {
                return Err("empty formatted cell run".into());
            }
            let run = match delimiter {
                "$" => {
                    let expr = budget.equation(inner)?;
                    let serial = budget.cell_runs.to_string();
                    let xml = notum_math_syntax::inline_tree(&expr, &serial, true)?;
                    budget.retain_notation(block, inner, &xml);
                    CellRun::Math(xml)
                }
                "**" => CellRun::Strong(inner.into()),
                _ => CellRun::Emphasis(inner.into()),
            };
            label.push_str(inner);
            runs.push(run);
            input = rest;
        } else {
            let first = input.chars().next().unwrap().len_utf8();
            let end = first
                + input[first..]
                    .find(['*', '$', '\\'])
                    .unwrap_or(input.len() - first);
            label.push_str(&input[..end]);
            runs.push(CellRun::Text(input[..end].into()));
            input = &input[end..];
        }
    }
    Ok((label, runs))
}

fn decode(data: &str) -> String {
    let mut out = String::with_capacity(data.len());
    let mut chars = data.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' && matches!(chars.peek(), Some('@' | '$' | '{' | '}' | '\\' | '/')) {
            out.push(chars.next().unwrap());
        } else {
            out.push(c);
        }
    }
    out
}

pub(super) fn table(
    body: &str,
    args: &mut Args<'_>,
    budget: &mut Budget,
    dataset: bool,
    block: &mut Block,
) -> Result<Table> {
    let caption = args.quoted("caption")?.unwrap_or_default();
    let escaped = args.switch("escaped", "on")?;
    let mode = args.options.remove("rich");
    let rich = match mode {
        Some("on") => true,
        Some("off") => false,
        None => !dataset,
        _ => return Err("expected rich: true or false".into()),
    };
    let mut separator = None;
    let mut lines = body
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .peekable();
    let bordered = !escaped
        && !dataset
        && lines
            .peek()
            .is_some_and(|s| notum_syntax::shortcuts::pipe_row(s).is_some());
    let mut rows = Vec::new();
    let mut cells = Vec::new();
    let mut columns = 0;
    // Exclusive row index where each column becomes free again.
    let mut until = [0; MAX_COLUMNS];
    for (physical, line) in lines.enumerate() {
        let line = if bordered {
            notum_syntax::shortcuts::pipe_row(line)
                .map(|s| &s[1..s.len() - 1])
                .ok_or("begin and end every row with a pipe, or omit both outer pipes")?
        } else {
            line
        };
        if physical == 1
            && bordered
            && let Some(align) = notum_syntax::shortcuts::alignment(line)
        {
            separator = Some(format!("\"{align}\""));
            continue;
        }
        let i = rows.len();
        let decoded;
        let line = if escaped {
            decoded = decode(line);
            decoded.as_str()
        } else {
            line
        };
        let mut row = Vec::new();
        let mut meta = Vec::new();
        let mut col = 0;
        // Vertical bars inside formula delimiters are mathematical content.
        let mut in_math = false;
        let mut slash = false;
        let mut offset = 0;
        for raw in line.split(|c: char| {
            let at = offset;
            offset += c.len_utf8();
            if rich
                && !slash
                && c == '$'
                && (in_math || !notum_syntax::shortcuts::price(&line[at..]))
            {
                in_math = !in_math;
            }
            slash = c == '\\' && !slash;
            c == '|' && !in_math
        }) {
            let raw = raw.trim();
            while col < columns && until[col] > i {
                col += 1;
            }
            let (width, height, value) = if rich && !escaped {
                span(raw).map_err(|e| format!("table row {}: {e}", i + 1))?
            } else {
                (1, 1, raw)
            };
            if col + width > MAX_COLUMNS {
                return Err("too many table columns (maximum 256)".into());
            }
            if i == 0 && height > 1 {
                return Err("a cell cannot span the table header and body".into());
            }
            if until[col..col + width].iter().any(|&end| end > i) {
                return Err(format!("overlapping spans in table row {}", i + 1));
            }
            budget.cells += width * height;
            if budget.cells > 65536 {
                return Err("too many table cells (maximum 65536)".into());
            }
            let (text, runs) = if rich && (mode.is_some() || value.contains(['*', '$'])) {
                styled(value, budget, mode.is_some(), block)
                    .map_err(|e| format!("table row {}, column {}: {e}", i + 1, col + 1))?
            } else {
                (value.into(), Vec::new())
            };
            row.push(text);
            meta.push(TableCell {
                column: col,
                columns: width,
                rows: height,
                runs,
            });
            until[col..col + width].fill(i + height);
            col += width;
        }
        if i == 0 {
            columns = col;
        }
        if col > columns
            || until[..columns].iter().any(|&end| end <= i)
            || i == 0 && row.iter().any(String::is_empty)
        {
            return Err(format!(
                "expected named table headings and the same number of cells in each row (row {})",
                i + 1
            ));
        }
        rows.push(row);
        cells.push(meta);
    }
    if rows.len() < 2 {
        return Err("expected table headings and at least one data row".into());
    }
    if until.iter().any(|&end| end > rows.len()) {
        return Err("cell span extends past the final table row".into());
    }
    let align = match args.options.remove("align").or(separator.as_deref()) {
        Some(value) => {
            let align: Vec<_> = quoted(value)?
                .split(',')
                .map(|s| s.trim().to_owned())
                .collect();
            if align.len() != columns
                || align
                    .iter()
                    .any(|a| !matches!(a.as_str(), "left" | "right" | "center" | "decimal"))
            {
                return Err(
                    "expected one alignment per column (left, center, decimal or right)".into(),
                );
            }
            align
        }
        None => {
            // Only infer alignment for complete, unmerged numeric columns.
            let mut numeric = vec![true; columns];
            for (row, meta) in rows.iter().zip(&cells).skip(1) {
                for (text, cell) in row.iter().zip(meta) {
                    if cell.columns != 1 || !text.parse::<f64>().is_ok_and(f64::is_finite) {
                        numeric[cell.column..cell.column + cell.columns].fill(false);
                    }
                }
            }
            numeric
                .into_iter()
                .map(|n| if n { "decimal" } else { "left" }.into())
                .collect()
        }
    };
    let widths = widths(args.options.remove("widths"), columns)?;
    let padding_pt = args.options.remove("padding").map(points).transpose()?;
    if padding_pt.is_some_and(|p| p > 72.) {
        return Err("table padding exceeds 72pt".into());
    }
    let rules = match args.take("rules", "rows") {
        "grid" => TableRules::Grid,
        "none" => TableRules::None,
        "rows" => TableRules::Rows,
        "header" => TableRules::Header,
        _ => return Err("expected rules: grid, rows, header or none".into()),
    };
    let stripe = match args.take("stripe", "off") {
        "on" => true,
        "off" => false,
        _ => return Err("expected stripe: on or off".into()),
    };
    let shaded_header = match args.take("header", "plain") {
        "shaded" => true,
        "plain" => false,
        _ => return Err("expected header: shaded or plain".into()),
    };
    Ok(Table {
        header_face: args
            .options
            .remove("header_face")
            .map(super::text_face)
            .transpose()?,
        cell_face: args
            .options
            .remove("cell_face")
            .map(super::text_face)
            .transpose()?,
        header_fill: args
            .options
            .remove("header_fill")
            .map(super::color)
            .transpose()?,
        header_color: args
            .options
            .remove("header_color")
            .map(super::color)
            .transpose()?,
        cell_color: args
            .options
            .remove("cell_color")
            .map(super::color)
            .transpose()?,
        widths,
        padding_pt,
        rules,
        stripe,
        shaded_header,
        rows,
        cells,
        align,
        caption: caption.to_owned(),
    })
}
