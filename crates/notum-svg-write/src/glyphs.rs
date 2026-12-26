//! Collect text glyphs in the footer and body, and emit only this page's
//! outlines in the document-wide path order.
use memchr::memchr_iter;
use notum_page::Page;
use std::{
    collections::BTreeMap,
    fmt::{self, Write},
};

pub(super) fn write_paths(
    doc: &mut String,
    page: &Page<'_>,
    paths: &BTreeMap<(usize, u16), String>,
) -> fmt::Result {
    // Glyph IDs are 16-bit and repeat throughout a page. A per-face
    // bitmap avoids hashing a pair for every letter of the document.
    // Keep the primary face out of the map lookup on each glyph.
    let mut regular = Vec::new();
    let mut used = BTreeMap::<usize, Vec<u64>>::new();
    for svg in std::iter::once(page.footer.as_str()).chain(page.fragments.iter().map(|f| f.svg)) {
        for (face, glyph) in glyphs(svg.as_bytes()) {
            let bits = if face == 0 {
                &mut regular
            } else {
                used.entry(face).or_default()
            };
            let word = usize::from(glyph / 64);
            if bits.len() <= word {
                bits.resize(word + 1, 0);
            }
            bits[word] |= 1 << (glyph % 64);
        }
    }
    used.insert(0, regular);
    for ((font, id), d) in paths {
        let present = used
            .get(font)
            .and_then(|bits| bits.get(usize::from(id / 64)));
        if !d.is_empty() && present.is_some_and(|word| word & (1 << (id % 64)) != 0) {
            write!(doc, r#"<path id="f{font}-{id}" d="{d}"/>"#)?;
        }
    }
    Ok(())
}

// Search for one byte per glyph. Check the full reference before accepting it.
fn glyphs(svg: &[u8]) -> impl Iterator<Item = (usize, u16)> + '_ {
    memchr_iter(b'#', svg).filter_map(|at| {
        svg[..at].strip_suffix(b"<use href=\"")?;
        let id = svg[at..].strip_prefix(b"#f")?;
        let (face, tail) = match id {
            [n @ b'0'..=b'9', b'-', tail @ ..] => (usize::from(n - b'0'), tail),
            _ => decimal(id, b'-')?,
        };
        let (glyph, _) = decimal(tail, b'"')?;
        Some((face, glyph.try_into().ok()?))
    })
}

// Read through the delimiter in a single pass instead of finding both
// separators and then parsing the two short integers for every glyph.
fn decimal(bytes: &[u8], delimiter: u8) -> Option<(usize, &[u8])> {
    let bytes = bytes.strip_prefix(b"+").unwrap_or(bytes);
    let mut n = 0usize;
    for (i, &byte) in bytes.iter().enumerate() {
        if byte == delimiter && i > 0 {
            return Some((n, &bytes[i + 1..]));
        }
        if !byte.is_ascii_digit() {
            return None;
        }
        n = n.checked_mul(10)?.checked_add(usize::from(byte - b'0'))?;
    }
    None
}

// region:    --- Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_glyphs_numeric_boundaries() {
        // -- Setup & Fixtures
        let svg = br##"
            <use href="#f0-0"/><use href="#f12-65535"/>
            <a href="#f42-7"/><use href="#f444444444444444444444444444444444444444444444444-9"/>
            <use href="#f1-65536"/><use href="#f-2"/><use href="#f0-"/>
            <use href="#f1-2x"/><use href="#f+42-+007"/><use href="#f3-5
        "##;

        // -- Exec
        let found = glyphs(svg).collect::<Vec<_>>();

        // -- Check
        assert_eq!(found, [(0, 0), (12, u16::MAX), (42, 7)]);
    }
}
// endregion: --- Tests
