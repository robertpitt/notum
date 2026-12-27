//! Literal lines use the paper's regular face unless a style asks for the
//! fixed-width one. Preserve spaces and source offsets even when a line has to
//! continue in another column.
use super::{Block, Fonts, Result, Row, esc, row};
use notum_page::{Bounds, Drawing, Paint};
use notum_parser::{CodeStyle, Rgb};
use notum_syntax::highlight;
use std::{borrow::Cow, fmt::Write, ops::Range};

/// Space between the frame and its text, and either side of a line number.
const PAD_X: f64 = 8.;
const PAD_Y: f64 = 6.;
const RULE: f64 = 0.6;
/// The heavier left edge identifies a sample at a glance.
const EDGE: f64 = 2.4;
/// Rows of one frame overlap by this much, which hides antialiased seams.
const LAP: f64 = 0.4;

fn expand(text: &str) -> Cow<'_, str> {
    if text.contains('\t') {
        text.replace('\t', "    ").into()
    } else {
        text.into()
    }
}

/// Paint in SVG and, for a printed page, as typed operations.
struct Canvas {
    svg: String,
    ink: Drawing,
    printing: bool,
}

impl Canvas {
    fn rect(&mut self, x: f64, y: f64, width: f64, height: f64, color: Rgb) -> Result<()> {
        write!(
            self.svg,
            r#"<rect x="{x}" y="{y}" width="{width}" height="{height}" fill="{color}"/>"#
        )?;
        if self.printing {
            let rect = Paint::Rect(Bounds {
                x,
                y,
                width,
                height,
            });
            self.ink
                .0
                .push(Paint::Fill(color.to_string().into(), Drawing::one(rect)));
        }
        Ok(())
    }

    /// Paint one run. The logical span must end before restoring the colour
    /// (and font) in PDF. Readers use the active font to place its text.
    fn text(
        &mut self,
        (x, y): (f64, f64),
        color: Cow<'static, str>,
        (glyphs, ink): (&str, Drawing),
        logical: &str,
    ) -> Result<()> {
        write!(
            self.svg,
            r#"<g fill="{color}" transform="translate({x} {y})"><g data-logical="{}">{glyphs}</g></g>"#,
            esc(logical).replace('\t', "&#9;")
        )?;
        if self.printing {
            self.ink.put(x, y, ink.actual(logical).fill(color));
        }
        Ok(())
    }
}

/// Coloured pieces of one printed fragment, covering it exactly. Whitespace
/// joins the preceding piece because it has no visible colour.
fn pieces(text: &str, span: &Range<usize>, runs: &[highlight::Run]) -> Vec<(usize, Option<u32>)> {
    let mut out: Vec<(usize, Option<u32>)> = Vec::new();
    let mut push = |end: usize, start: usize, color: Option<u32>| {
        let part = &text[start..end];
        if let Some(last) = out.last_mut() {
            last.0 = start + part.len() - part.trim_start().len();
            if last.1 == color {
                last.0 = end;
            }
            if last.0 == end {
                return;
            }
        }
        out.push((end, color));
    };
    let mut at = span.start;
    let first = runs.partition_point(|(r, _)| r.end <= span.start);
    for (run, ink) in &runs[first..] {
        if run.start >= span.end {
            break;
        }
        let start = run.start.max(at);
        let end = run.end.min(span.end);
        if start > at {
            push(start, at, None);
        }
        if end > start {
            push(end, start, Some(ink.rgb()));
            at = end;
        }
    }
    if at < span.end || span.is_empty() {
        push(span.end, at, None);
    }
    out
}

/// The largest prefix that fits. Only measure a bounded window, even on a very
/// long line.
fn fit(fonts: &mut Fonts, face: usize, size: f64, rest: &str, width: f64) -> Result<usize> {
    let mut ends: Vec<_> = rest
        .char_indices()
        .take(256)
        .map(|(i, c)| i + c.len_utf8())
        .collect();
    if ends.is_empty() {
        ends.push(0);
    }
    let mut lo = 0;
    let mut hi = ends.len();
    while lo < hi {
        let mid = (lo + hi) / 2;
        if fonts.word_width(face, &expand(&rest[..ends[mid]]), size)? <= width {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    if lo == 0 {
        return Err("a character of @code exceeds the column width".into());
    }
    Ok(ends[lo - 1])
}

pub(super) fn rows(
    fonts: &mut Fonts,
    b: &Block,
    width: f64,
    color: &'static str,
    mono: usize,
) -> Result<Vec<Row>> {
    let style = b.code.unwrap_or_default();
    let face = if style.monospace { mono } else { 0 };
    let size = b.size_pt.unwrap_or(9.);
    let leading = b.leading_pt.unwrap_or(size * 4. / 3.);
    let baseline = (leading - size) / 2. + size * 5. / 6.;
    let ink = b
        .color
        .map_or(Cow::Borrowed(color), |c| Cow::Owned(c.to_string()));
    let fill = style.fill.unwrap_or(CodeStyle::FILL);
    let border = style.border.unwrap_or(CodeStyle::BORDER);
    let runs = if style.highlight {
        highlight::runs(&b.text)
    } else {
        Vec::new()
    };

    let small = size * 0.82;
    let digits = b.text.split('\n').count().max(10).to_string().len();
    let gutter = if style.numbers {
        fonts.word_width(face, &"0".repeat(digits), small)? + PAD_X
    } else {
        0.
    };
    // Both the frame and a gutter need air between them and the code.
    let left = if style.frame { EDGE + PAD_X } else { 0. } + gutter;
    let left = if style.numbers && style.frame {
        left + PAD_X - 2.
    } else {
        left
    };
    let right = if style.frame { PAD_X } else { 0. };
    let measure = width - left - right;

    let mut rows = Vec::new();
    let mut offset = 0;
    for (index, raw) in b.text.split('\n').enumerate() {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let mut start = 0;
        loop {
            let rest = &line[start..];
            let mut end = fit(fonts, face, size, rest, measure)?;
            // Styled samples continue after a space where one follows the indent.
            if b.code.is_some() && end < rest.len() {
                let indent = rest.len() - rest.trim_start().len();
                if let Some(space) = rest[..end].rfind(' ').filter(|i| *i > indent) {
                    end = space + 1;
                }
            }
            let span = offset + start..offset + start + end;
            let mut canvas = Canvas {
                svg: String::new(),
                ink: Drawing::default(),
                printing: fonts.printing(),
            };
            let mut x = left;
            let mut at = span.start;
            for (until, hue) in pieces(&b.text, &span, &runs) {
                let piece = &b.text[at..until];
                let (w, glyphs, drawing) = fonts.draw_word(face, &expand(piece), size)?;
                let hue = hue.map_or_else(|| ink.clone(), |rgb| format!("#{rgb:06x}").into());
                // Readers infer the gap between two runs, as they do for words.
                let logical = match piece.strip_suffix(' ') {
                    Some(text) if until < span.end => text,
                    _ => piece,
                };
                canvas.text((x, baseline), hue, (&glyphs, drawing), logical)?;
                x += w;
                at = until;
            }
            // A wrapped line keeps the number of its first row. The empty
            // logical text keeps numbers out of copied and searched source.
            if style.numbers && start == 0 {
                let label = (index + 1).to_string();
                let (w, glyphs, drawing) = fonts.draw_word(face, &label, small)?;
                let end = left - if style.frame { PAD_X + 2. } else { PAD_X };
                let hue = border.to_string().into();
                canvas.text((end - w, baseline), hue, (&glyphs, drawing), "")?;
            }
            let mut r = row(
                &b.id,
                "code",
                &b.text[span.clone()],
                if style.frame { width } else { x },
                leading,
                canvas.svg,
            );
            r.ink = canvas.ink;
            r.words = span;
            rows.push(r);
            start += end;
            if start >= line.len() {
                break;
            }
        }
        offset += raw.len() + 1;
    }
    if style.frame {
        frame(
            &mut rows,
            width,
            left,
            style.numbers,
            [fill, border],
            fonts.printing(),
        )?;
    }
    let after = b
        .space_after_pt
        .unwrap_or(if style.frame { 8. } else { 0. });
    if after > 0.
        && let Some(last) = rows.last_mut()
    {
        last.h += after;
    }
    Ok(rows)
}

/// Each row carries its own slice of the frame, so a sample can continue on
/// another page or column. The first and last rows close it.
fn frame(
    rows: &mut [Row],
    width: f64,
    left: f64,
    numbers: bool,
    [fill, border]: [Rgb; 2],
    printing: bool,
) -> Result<()> {
    let count = rows.len();
    for (i, r) in rows.iter_mut().enumerate() {
        let (first, last) = (i == 0, i + 1 == count);
        let top = if first { PAD_Y } else { 0. };
        let height = top + r.h + if last { PAD_Y } else { 0. };
        let paint = height + if last { 0. } else { LAP };
        let mut canvas = Canvas {
            svg: String::new(),
            ink: Drawing::default(),
            printing,
        };
        canvas.rect(0., 0., width, paint, fill)?;
        if numbers {
            // A deeper tint of the background separates the numbers.
            let tint = Rgb(std::array::from_fn(|i| {
                ((u16::from(fill.0[i]) * 9 + u16::from(border.0[i])) / 10) as u8
            }));
            canvas.rect(EDGE, 0., left - PAD_X + 2. - EDGE, paint, tint)?;
        }
        canvas.rect(0., 0., EDGE, paint, border)?;
        canvas.rect(width - RULE, 0., RULE, paint, border)?;
        if first {
            canvas.rect(0., 0., width, RULE, border)?;
        }
        if last {
            canvas.rect(0., height - RULE, width, RULE, border)?;
        }
        write!(
            canvas.svg,
            r#"<g transform="translate(0 {top})">{}</g>"#,
            r.svg
        )?;
        canvas.ink.put(0., top, std::mem::take(&mut r.ink));
        r.svg = canvas.svg.into();
        r.ink = canvas.ink;
        r.h = height;
        // Never leave a single line of a longer sample alone with an edge.
        r.keep = count > 1 && (first || i + 2 == count);
    }
    Ok(())
}
