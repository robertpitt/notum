//! Serialize a fixed page from trusted compiler fragments. Only the first
//! fragment of a block gets an anchor, on the page where that block starts.
#![forbid(unsafe_code)]

mod glyphs;
mod math_paths;
use notum_page::{Page, escape, fixed};
use std::{
    collections::{BTreeMap, HashSet},
    fmt::Write,
};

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
    for key in ["font", "math_font", "project_fonts"] {
        if let Some(name) = page.metadata[key].as_str() {
            families.push_str(&format!(r#" data-{key}="{}""#, escape(name)));
        }
    }
    let mut doc = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" lang="{}"{families} width="{w}pt" height="{h}pt" viewBox="0 0 {w} {h}"><metadata>{}</metadata><defs>"#,
        escape(page.metadata["language"].as_str().unwrap_or("en")),
        escape(&page.metadata.to_string())
    );
    glyphs::write_paths(&mut doc, page, paths)?;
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
            r#" data-block="{id}" data-col="{}" data-kind="{}" aria-label="{}" transform="translate({} {})">"#,
            line.column,
            escape(line.role),
            escape(line.text),
            fixed::<4>(line.bounds.x),
            fixed::<4>(line.bounds.y)
        )?;
        math.append(&inner, &mut doc);
        doc.push_str("</g>");
    }
    doc.push_str("</svg>");
    Ok(doc)
}
