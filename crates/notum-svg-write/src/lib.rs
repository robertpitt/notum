//! Serialize a fixed page from trusted compiler fragments. Only the first
//! fragment of a block gets an anchor, on the page where that block starts.
#![forbid(unsafe_code)]

mod math_paths;
use notum_page::{Page, escape};
use std::{
    collections::{BTreeMap, HashSet},
    fmt::Write,
};

// Search for one byte per glyph instead of matching a multi-byte delimiter
// repeatedly across the whole SVG. Check the full element before accepting it.
fn glyphs(svg: &str) -> impl Iterator<Item = (usize, u16)> + '_ {
    memchr::memchr_iter(b'#', svg.as_bytes()).filter_map(|at| {
        svg[..at].strip_suffix("<use href=\"")?;
        let id = svg[at..].strip_prefix("#f")?.split_once('"')?.0;
        let (face, glyph) = id.split_once('-')?;
        Some((face.parse().ok()?, glyph.parse().ok()?))
    })
}

/// Write a self-contained Notum SVG page. The metadata is supplied by layout
/// and should include only public document data. External page targets use
/// relative file names. Missing destinations fail the export.
pub fn write(
    page: &Page<'_>,
    paths: &BTreeMap<(usize, u16), String>,
    starts: &BTreeMap<&str, usize>,
) -> Result<String, Box<dyn std::error::Error>> {
    let (w, h) = (page.width, page.height);
    let mut families = String::new();
    for key in ["font", "math_font"] {
        if let Some(name) = page.metadata[key].as_str() {
            families.push_str(&format!(r#" data-{key}="{}""#, escape(name)));
        }
    }
    let mut doc = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" lang="{}"{families} width="{w}pt" height="{h}pt" viewBox="0 0 {w} {h}"><metadata>{}</metadata><defs>"#,
        escape(page.metadata["language"].as_str().unwrap_or("en")),
        escape(&page.metadata.to_string())
    );
    // The compiler emits a canonical <use> for every text glyph. Exclude
    // outlines used only on other pages, including fallback faces.
    // Glyph IDs are 16-bit and repeat throughout a page. A per-face
    // bitmap avoids hashing a pair for every letter of the document.
    let mut used = BTreeMap::<usize, Vec<u64>>::new();
    for (face, glyph) in std::iter::once(page.footer.as_str())
        .chain(page.fragments.iter().map(|f| f.svg))
        .flat_map(glyphs)
    {
        let bits = used.entry(face).or_default();
        let word = usize::from(glyph / 64);
        if bits.len() <= word {
            bits.resize(word + 1, 0);
        }
        bits[word] |= 1 << (glyph % 64);
    }
    for ((font, id), d) in paths {
        let present = used
            .get(font)
            .and_then(|bits| bits.get(usize::from(id / 64)));
        if !d.is_empty() && present.is_some_and(|word| word & (1 << (id % 64)) != 0) {
            write!(doc, r#"<path id="f{font}-{id}" d="{d}"/>"#)?;
        }
    }
    doc.push_str(r#"</defs><rect width="100%" height="100%" fill="white"/>"#);
    doc.push_str(&page.footer);
    // Include the group wrapper in the estimate to avoid growing a whole page for its closing tags.
    doc.reserve_exact(
        page.fragments
            .iter()
            .map(|f| f.svg.len() + f.text.len() + 144)
            .sum(),
    );
    let mut math = math_paths::Outlines::default();
    let mut anchored = HashSet::new();
    let mut table_headers = HashSet::new();
    for line in &page.fragments {
        let id = escape(line.id);
        doc.push_str("<g ");
        if anchored.insert(line.id) && starts.get(line.id) == Some(&page.number) {
            write!(doc, r#"id="{id}""#)?;
        }
        let mut inner = std::borrow::Cow::Borrowed(line.svg);
        // A table can continue in the second column on the same page.
        // Namespace the repeated header's formula references together.
        if line.role == "table"
            && line.svg.contains(r#"aria-rowindex="1""#)
            && !table_headers.insert(line.id)
            && line.svg.contains("math-cell-")
        {
            for prefix in [r#"id=""#, r#"data-node=""#, r##"href="#"##] {
                inner = std::borrow::Cow::Owned(inner.replace(
                    &format!("{prefix}math-cell-"),
                    &format!("{prefix}math-repeat-"),
                ));
            }
        }
        for key in line.links {
            let dest = starts
                .get(key.as_str())
                .ok_or_else(|| format!("broken link {key}"))?;
            let file = if *dest == page.number {
                String::new()
            } else {
                format!("notum-{dest}.svg")
            };
            // A colon may occur inside a label. Match the complete attribute
            // so a reference to "item" cannot capture "item:detail".
            inner = std::borrow::Cow::Owned(inner.replace(
                &format!(r#"href="DEST:{key}:""#),
                &format!(r#"href="{file}#{}""#, escape(key)),
            ));
        }
        write!(
            doc,
            r#" data-block="{id}" data-col="{}" data-kind="{}" aria-label="{}" transform="translate({:.4} {:.4})">"#,
            line.column,
            escape(line.role),
            escape(line.text),
            line.bounds.x,
            line.bounds.y
        )?;
        math.append(&inner, &mut doc);
        doc.push_str("</g>");
    }
    doc.push_str("</svg>");
    Ok(doc)
}
