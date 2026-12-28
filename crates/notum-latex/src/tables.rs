//! Keep compact grids as ordinary tabulars. Paragraph columns use the
//! destination's line width rather than assuming Notum's page geometry.
use crate::{Result, escape, math, notation::Notation, typography::breakable};
use notum_model::{Block, CellRun, ColumnWidth, Paper, Table, TableCell, TableRules};
use std::{fmt::Write, ops::Range};

const PAGE_LINES: usize = 26;

struct Layout {
    // Empty for natural-width tabulars.
    fractions: Vec<f64>,
    decimals: Vec<usize>,
    full_width: bool,
    landscape: bool,
    lines: Vec<usize>,
}

impl Layout {
    fn new(t: &Table, conference: bool, span: bool) -> Self {
        let n = t.align.len();
        let mut desired = vec![1; n];
        let mut decimals = vec![0; n];
        for (i, (row, meta)) in t.rows.iter().zip(&t.cells).enumerate() {
            for (text, cell) in row.iter().zip(meta) {
                let len = text.chars().count().div_ceil(cell.columns);
                for width in &mut desired[cell.column..cell.column + cell.columns] {
                    *width = (*width).max(len);
                }
                if i > 0
                    && t.align[cell.column] == "decimal"
                    && text.len() <= 32
                    && let Some((_, frac)) = cell.decimal(text)
                {
                    decimals[cell.column] = decimals[cell.column].max(frac.len());
                }
            }
        }
        let natural = desired.iter().sum::<usize>() + n * 2;
        let full_width = conference && (span || natural > 39);
        // In a full-page class, reserve a rotated page for broad data
        // matrices. Longtable can use the landscape measure on every page.
        let landscape = !conference && n >= 8 && natural > 76;
        // Estimate the budget in average characters for choosing breaks.
        let capacity: usize = if landscape {
            90
        } else if full_width {
            76
        } else if conference {
            39
        } else {
            58
        };
        let mut fractions = vec![];
        if landscape || natural > capacity || t.widths.iter().any(|w| *w != ColumnWidth::Auto) {
            let mut auto = 0.;
            let mut budget = 1.;
            let measure = capacity as f64 * 6.;
            for (i, w) in t.widths.iter().enumerate() {
                let share = match w {
                    ColumnWidth::Auto => {
                        auto += desired[i].clamp(5, 45) as f64;
                        0.
                    }
                    ColumnWidth::Points(pt) => pt / measure,
                    ColumnWidth::Percent(n) => n / 100.,
                    ColumnWidth::Share {
                        percent,
                        subtract_pt,
                    } => percent / 100. - subtract_pt / measure,
                };
                fractions.push(share);
                budget -= share;
            }
            for (i, f) in fractions.iter_mut().enumerate() {
                if t.widths[i] == ColumnWidth::Auto {
                    *f = budget.max(0.) * desired[i].clamp(5, 45) as f64 / auto;
                }
                *f = f.max(3. / capacity as f64);
            }
            let total = fractions.iter().sum::<f64>();
            for f in &mut fractions {
                *f /= total;
            }
        }
        let mut layout = Self {
            fractions,
            decimals,
            full_width,
            landscape,
            lines: Vec::new(),
        };
        for (row, meta) in t.rows.iter().zip(&t.cells) {
            let mut lines = 1;
            if !layout.fractions.is_empty() {
                for (text, cell) in row.iter().zip(meta) {
                    let width = (layout.share(cell) * capacity as f64 - 2.).max(1.) as usize;
                    lines = lines.max(text.chars().count().div_ceil(width));
                }
            }
            layout.lines.push(lines);
        }
        layout
    }

    fn share(&self, cell: &TableCell) -> f64 {
        self.fractions[cell.column..cell.column + cell.columns]
            .iter()
            .sum()
    }

    fn long(&self) -> bool {
        self.lines.iter().sum::<usize>() > PAGE_LINES
    }

    // longtable cannot run in two-column mode. Split conference floats
    // before a row group, never through a vertical span.
    fn parts(&self, t: &Table) -> Vec<Range<usize>> {
        let mut parts = Vec::new();
        let mut begin = 1;
        let mut end = 1;
        let mut used = self.lines[0];
        for (i, row) in t.cells.iter().enumerate().skip(1) {
            if i >= end && i > begin && used + self.lines[i] > PAGE_LINES {
                parts.push(begin..i);
                begin = i;
                used = self.lines[0];
            }
            used += self.lines[i];
            end = end.max(i + row.iter().map(|c| c.rows).max().unwrap_or(1));
        }
        parts.push(begin..t.rows.len());
        parts
    }
}

fn column(align: &str, share: Option<f64>) -> String {
    let (letter, declaration) = match align {
        "right" | "decimal" => ("r", "raggedleft"),
        "center" => ("c", "centering"),
        _ => ("l", "raggedright"),
    };
    match share {
        None => letter.into(),
        Some(f) => format!(
            r">{{\{declaration}\arraybackslash}}p{{\dimexpr{f:.6}\linewidth-2\tabcolsep\relax}}"
        ),
    }
}

pub(crate) fn packages(out: &mut String, paper: &Paper, conference: bool) {
    let mut wrap = false;
    let mut long = false;
    let mut landscape = false;
    let mut multi = false;
    for b in &paper.blocks {
        if let Some(t) = &b.table {
            let layout = Layout::new(t, conference, b.span_all);
            wrap |= !layout.fractions.is_empty();
            long |= layout.landscape || (!conference && layout.long());
            landscape |= layout.landscape;
            multi |= t.cells.iter().flatten().any(|c| c.rows > 1);
        }
    }
    if wrap {
        out.push_str("\\usepackage{array}\n");
    }
    if landscape {
        out.push_str("\\usepackage{lscape}\n");
    }
    if long {
        out.push_str("\\usepackage{longtable}\n");
    }
    if multi {
        out.push_str("\\usepackage{multirow}\n");
    }
}

/// Return whether a two-column class received multiple continuation floats.
pub(crate) fn write(
    out: &mut String,
    b: &Block,
    conference: bool,
    note: &str,
    notation: &Notation<'_>,
) -> Result<bool> {
    let t = b.table.as_ref().ok_or("missing table")?;
    let layout = Layout::new(t, conference, b.span_all);
    let spacing = if layout.fractions.is_empty() {
        ""
    } else {
        "\\setlength{\\tabcolsep}{3pt}\n"
    };
    let columns = t
        .align
        .iter()
        .enumerate()
        .map(|(i, a)| column(a, layout.fractions.get(i).copied()))
        .collect::<String>();
    let caption = escape(&t.caption);
    let id = &b.id;
    if !conference && (layout.landscape || layout.long()) {
        if layout.landscape {
            out.push_str("\n\\begin{landscape}\n");
        }
        writeln!(
            out,
            "\n\\begingroup\n{spacing}\\begin{{longtable}}{{{columns}}}"
        )?;
        // longtable steps the counter even without a caption.
        if !caption.is_empty() {
            writeln!(out, "\\caption{{{caption}}}\\label{{{id}}}\\\\")?;
        } else {
            writeln!(out, "\\noalign{{\\label{{{id}}}}}")?;
        }
        header(out, t, &layout, notation)?;
        out.push_str("\\endfirsthead\n");
        header(out, t, &layout, notation)?;
        out.push_str("\\endhead\n");
        rows(out, t, &layout, 1..t.rows.len(), notation)?;
        out.push_str("\\end{longtable}\n");
        if !note.is_empty() {
            writeln!(out, "\\noindent{{\\small {note}\\par}}")?;
        }
        out.push_str("\\endgroup\n");
        if layout.landscape {
            out.push_str("\\end{landscape}\n");
        }
    } else {
        let parts = layout.parts(t);
        let env = if layout.full_width || parts.len() > 1 {
            "table*"
        } else {
            "table"
        };
        // Bound repeated content when an unusually large header would
        // otherwise get copied once for every body row.
        let mut head = String::new();
        header(&mut head, t, &layout, notation)?;
        if (head.len() + columns.len()).saturating_mul(parts.len().saturating_sub(1)) > 8 << 20 {
            return Err("repeated table headings exceed 8 MiB".into());
        }
        let continued = parts.len() > 1;
        for (i, part) in parts.into_iter().enumerate() {
            // Avoid exhausting the standard class's deferred float queue.
            if i > 0 && i % 12 == 0 {
                out.push_str("\\clearpage\n");
            }
            let placement = crate::writer::placement(b.float, env == "table*");
            writeln!(out, "\n\\begin{{{env}}}[{placement}]\n\\centering")?;
            if i == 0 {
                if caption.is_empty() {
                    out.push_str(
                        r"\ifdefined\phantomcaption\phantomcaption\else\refstepcounter{table}\fi",
                    );
                } else {
                    write!(out, "\\caption{{{caption}}}")?;
                }
                writeln!(out, "\\label{{{id}}}")?;
                if !caption.is_empty() {
                    out.push_str("\\smallskip\n");
                }
            } else {
                writeln!(out, "\\tablename~\\ref{{{id}}} (continued)\\par\\smallskip")?;
            }
            writeln!(out, "{spacing}\\begin{{tabular}}{{{columns}}}")?;
            out.push_str(&head);
            rows(out, t, &layout, part, notation)?;
            out.push_str("\\end{tabular}\n");
            if i == 0 && !note.is_empty() {
                writeln!(out, "\\par{{\\small\\raggedright {note}\\par}}")?;
            }
            writeln!(out, "\\end{{{env}}}")?;
        }
        return Ok(continued);
    }
    Ok(false)
}

fn header(s: &mut String, t: &Table, layout: &Layout, notation: &Notation<'_>) -> Result<()> {
    if t.rules != TableRules::None {
        s.push_str("\\hline\n");
    }
    rows(s, t, layout, 0..1, notation)
}

fn rows(
    s: &mut String,
    t: &Table,
    layout: &Layout,
    range: Range<usize>,
    notation: &Notation<'_>,
) -> Result<()> {
    let wrapped = !layout.fractions.is_empty();
    let mut span_end = 0;
    for i in range {
        let mut col = 0;
        for (text, cell) in t.rows[i].iter().zip(&t.cells[i]) {
            while col < cell.column {
                if col > 0 {
                    s.push_str(" & ");
                }
                col += 1;
            }
            if col > 0 {
                s.push_str(" & ");
            }
            let share = wrapped.then(|| layout.share(cell));
            if cell.columns > 1 {
                let spec = column(&t.align[col], share);
                write!(s, "\\multicolumn{{{}}}{{{spec}}}{{", cell.columns)?;
            }
            if cell.rows > 1 {
                span_end = span_end.max(i + cell.rows);
                let width = if wrapped { "=" } else { "*" };
                write!(s, "\\multirow{{{}}}{{{width}}}{{", cell.rows)?;
            }
            if i == 0 {
                s.push_str("\\textbf{");
            }
            let content = |text: &str| {
                if text.len() <= 32 && cell.decimal(text).is_some() {
                    return escape(text);
                }
                if let Some(f) = share {
                    breakable(text, (f * 45. - 2.).max(1.) as usize)
                } else {
                    escape(text)
                }
            };
            if cell.runs.is_empty() {
                s.push_str(&content(text));
            } else {
                for run in &cell.runs {
                    match run {
                        CellRun::Text(t) => s.push_str(&content(t)),
                        CellRun::Strong(t) => write!(s, "\\textbf{{{}}}", content(t))?,
                        CellRun::Emphasis(t) => write!(s, "\\emph{{{}}}", content(t))?,
                        CellRun::Math(tree) => {
                            s.push('$');
                            s.push_str(&notation.select(tree, math::render(tree)?));
                            s.push('$');
                        }
                    }
                }
            }
            if i == 0 {
                s.push('}');
            } else if let Some((_, frac)) = cell.decimal(text)
                && layout.decimals[col] > frac.len()
            {
                // Reserve absent digits and the point without editing the number.
                let missing = layout.decimals[col] - frac.len();
                let point = usize::from(frac.is_empty());
                write!(
                    s,
                    "\\hphantom{{{}{}}}",
                    if point == 1 { "." } else { "" },
                    "0".repeat(missing - point)
                )?;
            }
            if cell.rows > 1 {
                s.push('}');
            }
            if cell.columns > 1 {
                s.push('}');
            }
            col += cell.columns;
        }
        s.push_str(if i + 1 < span_end {
            " \\\\*\n"
        } else {
            " \\\\\n"
        });
        if i + 1 >= span_end
            && match t.rules {
                TableRules::None => false,
                TableRules::Header => i == 0 || i + 1 == t.rows.len(),
                TableRules::Grid | TableRules::Rows => true,
            }
        {
            s.push_str("\\hline\n");
        }
    }
    Ok(())
}
