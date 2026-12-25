//! Literal lines use the paper's regular face. Preserve spaces and source
//! offsets even when a line has to continue in another column.
use super::{Block, Fonts, Result, Row, esc, row};

pub(super) fn rows(
    fonts: &mut Fonts,
    b: &Block,
    width: f64,
    color: &'static str,
) -> Result<Vec<Row>> {
    let mut rows = Vec::new();
    let mut offset = 0;
    for raw in b.text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let mut start = 0;
        loop {
            let rest = &line[start..];
            // Only measure a bounded window, even on a very long line.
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
                let w = fonts.word_width(0, &rest[..ends[mid]].replace('\t', "    "), 9.)?;
                if w <= width {
                    lo = mid + 1;
                } else {
                    hi = mid;
                }
            }
            if lo == 0 {
                return Err("a character of @code exceeds the column width".into());
            }
            let end = ends[lo - 1];
            let fragment = &rest[..end];
            let (w, glyphs, ink) = fonts.draw_word(0, &fragment.replace('\t', "    "), 9.)?;
            let logical = esc(fragment).replace('\t', "&#9;");
            // The logical span must end before restoring the colour (and
            // font) in PDF. Readers use the active font to place its text.
            let svg = format!(
                r#"<g fill="{color}" transform="translate(0 9)"><g data-logical="{logical}">{glyphs}</g></g>"#
            );
            let mut r = row(&b.id, "code", fragment, w, 12., svg);
            if fonts.printing() {
                r.ink.put(0., 9., ink.actual(fragment).fill(color));
            }
            r.words = offset + start..offset + start + end;
            rows.push(r);
            start += end;
            if start >= line.len() {
                break;
            }
        }
        offset += raw.len() + 1;
    }
    Ok(rows)
}
