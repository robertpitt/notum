//! Shared view data, hit testing and output encoders for manuscript previews.
use notum_session::SourceLocation;
use std::sync::Arc;

/// One typeset sheet, sized relative to the widest sheet in its document.
#[derive(Clone)]
pub struct Page {
    pub svg: Arc<String>,
    pub aspect: f32,
    pub width_pt: f32,
    /// Fraction of the widest physical sheet in this revision.
    pub scale: f32,
}

impl Page {
    /// Read physical dimensions without parsing the artwork until it is visible.
    pub fn from_svgs(svgs: &[Arc<String>]) -> Result<Vec<Self>, String> {
        let mut pages = svgs.iter().map(Self::new).collect::<Result<Vec<_>, _>>()?;
        let widest = pages.iter().map(|p| p.width_pt).fold(0., f32::max);
        for page in &mut pages {
            page.scale = page.width_pt / widest;
        }
        Ok(pages)
    }

    fn new(svg: &Arc<String>) -> Result<Self, String> {
        let (width_pt, height_pt) = svg
            .split_once("viewBox=\"0 0 ")
            .and_then(|(_, dims)| dims.split_once('"'))
            .and_then(|(dims, _)| dims.split_once(' '))
            .and_then(|(w, h)| Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?)))
            .filter(|(w, h)| w.is_finite() && *w > 0. && h.is_finite() && *h > 0.)
            .ok_or_else(|| "Invalid page geometry".to_owned())?;
        Ok(Self {
            svg: svg.clone(),
            width_pt,
            aspect: width_pt / height_pt,
            scale: 1.,
        })
    }

    /// Paper size in millimetres for the preview status bar.
    pub fn dimensions(&self) -> String {
        let mm = |pt: f32| (pt * 2540. / 72.).round() / 100.;
        format!(
            "{} × {} mm",
            mm(self.width_pt),
            mm(self.width_pt / self.aspect)
        )
    }
}

/// An outline entry with zero-based page, line and UTF-8 byte positions.
#[cfg_attr(target_family = "wasm", derive(serde::Serialize, serde::Deserialize))]
pub struct Heading {
    pub title: String,
    pub line: u32,
    pub page: usize,
    pub byte: usize,
    pub depth: usize,
}

/// Find the nearest row to a UTF-8 byte offset. At a shared boundary,
/// prefer the next row over the equally close end of the previous one.
pub fn at_byte(rows: &[SourceLocation], byte: usize) -> Option<&SourceLocation> {
    rows.iter().min_by_key(|row| {
        let span = &row.span;
        (
            span.start.saturating_sub(byte) + byte.saturating_sub(span.end),
            !span.contains(&byte),
            span.len(),
        )
    })
}

/// Locate the closest text on a one-based page using coordinates in fractions
/// of the page and the sheet width divided by its height.
pub fn on_page(
    rows: &[SourceLocation],
    page: usize,
    aspect: f64,
    x: f64,
    y: f64,
) -> Option<&SourceLocation> {
    // Normalise both axes to page heights before comparing distances.
    // Two columns can share the same y coordinate.
    let distance = |row: &SourceLocation| {
        let dx = (row.x - x).max(x - row.x - row.width).max(0.) * aspect;
        let dy = (row.y - y).max(y - row.y - row.height).max(0.);
        dx * dx + dy * dy
    };
    rows.iter().filter(|row| row.page == page).min_by(|a, b| {
        distance(a)
            .total_cmp(&distance(b))
            .then_with(|| (a.width * a.height).total_cmp(&(b.width * b.height)))
    })
}

// Kitchen Sync labels groups with a page range comment before a page break.
// The numbers are editorial labels only. Always use the actual typeset page.
fn group(before: &str) -> Option<&str> {
    let last = before
        .trim_end()
        .lines()
        .next_back()?
        .trim()
        .strip_prefix("//")?
        .trim();
    let (range, label) = last.split_once(char::is_whitespace)?;
    let (first, last) = range.split_once(['–', '-'])?;
    first.parse::<usize>().ok()?;
    last.parse::<usize>().ok()?;
    Some(label.trim())
}

/// Build a nested outline. Supply rows ordered by their source byte offset.
pub fn outline(revision: &notum_document::Revision, rows: &[SourceLocation]) -> Vec<Heading> {
    let source = revision.source();
    let mut entries: Vec<_> = match revision.tree() {
        None => revision
            .parse()
            .iter()
            .flat_map(|paper| notum_document::markdown_headings(paper))
            .collect(),
        Some(tree) => {
            let mut entries: Vec<_> = notum_analysis::authored_headings(source, tree).collect();
            for command in &tree.commands {
                let byte = command.span.start;
                let name = &source[command.name.clone()];
                let title = match name {
                    "pagebreak" => {
                        let Some(label) = group(&source[..byte]) else {
                            continue;
                        };
                        label
                    }
                    "abstract" => "Abstract",
                    "bibliography" => "Bibliography",
                    "index" => "Index",
                    "title" | "chapter" | "appendix" | "section" | "subsection"
                    | "subsubsection" => command
                        .body
                        .as_ref()
                        .map_or(name, |body| &source[body.clone()]),
                    _ => continue,
                };
                entries.push((byte, name, title));
            }
            entries
        }
    };
    entries.sort_by_key(|entry| entry.0);
    let mut parents = Vec::new();
    let mut headings = Vec::new();
    let (mut previous, mut line) = (0, 0);
    for (byte, name, title) in entries {
        let level = match name {
            "pagebreak" | "title" => 0,
            "chapter" | "appendix" => 1,
            "subsection" => 3,
            "subsubsection" => 4,
            _ => 2,
        };
        while parents.last().is_some_and(|&parent| parent >= level) {
            parents.pop();
        }
        line += source[previous..byte]
            .bytes()
            .filter(|&b| b == b'\n')
            .count() as u32;
        previous = byte;
        let page = rows
            .get(rows.partition_point(|row| row.span.start < byte))
            .or_else(|| rows.last())
            .map_or(0, |row| row.page.saturating_sub(1));
        let title = title.trim();
        let title = title
            .strip_suffix('}')
            .and_then(|s| s.rsplit_once(" {#"))
            .map_or(title, |(text, _)| text);
        headings.push(Heading {
            title: title.split_whitespace().collect::<Vec<_>>().join(" "),
            byte,
            page,
            line,
            depth: parents.len(),
        });
        parents.push(level);
    }
    headings
}

/// Encode one zero-based SVG or PNG page, or the full PDF or HTML manuscript.
/// Only the HTML encoder needs access to the logical paper.
pub fn export_bytes<'a>(
    ext: &str,
    pages: &'a [Arc<String>],
    index: usize,
    html: impl FnOnce() -> notum_svg::Result<String>,
) -> notum_svg::Result<std::borrow::Cow<'a, [u8]>> {
    encode(ext, pages, index, None, html)
}

/// Export a revision from its own project directory or active mount.
pub fn export_bytes_in<'a>(
    ext: &str,
    pages: &'a [Arc<String>],
    index: usize,
    base: &std::path::Path,
    html: impl FnOnce() -> notum_svg::Result<String>,
) -> notum_svg::Result<std::borrow::Cow<'a, [u8]>> {
    encode(ext, pages, index, Some(base), html)
}

fn encode<'a>(
    ext: &str,
    pages: &'a [Arc<String>],
    index: usize,
    base: Option<&std::path::Path>,
    html: impl FnOnce() -> notum_svg::Result<String>,
) -> notum_svg::Result<std::borrow::Cow<'a, [u8]>> {
    use std::borrow::Cow;
    if matches!(ext, "svg" | "png") && index >= pages.len() {
        return Err("Page outside document".into());
    }
    Ok(match ext {
        "svg" => Cow::Borrowed(pages[index].as_bytes()),
        "png" => Cow::Owned(
            notum_svg::Document {
                pages: pages.to_vec(),
            }
            .preview(index + 1)?,
        ),
        "pdf" => {
            let pages = pages.iter().map(|p| p.as_str()).collect::<Vec<_>>();
            let faces = notum_svg::font_dir();
            Cow::Owned(match base {
                Some(base) => {
                    notum_pdf::export_svg_in(&pages, &faces, notum_pdf::Profile::Standard, base)?
                }
                None => notum_pdf::export_svg(&pages, &faces)?,
            })
        }
        "html" => Cow::Owned(html()?.into_bytes()),
        _ => return Err("Unknown export format".into()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outline_nests_markdown_and_notum_under_named_groups() {
        let source = concat!(
            "@title { Guide }\n",
            "// 02–04   Examples\n@pagebreak\n",
            "@section { Café }\n",
            "## Subheading\n",
            "```notum\n# A literal heading\n```\n",
            "@section { Last }\n",
        );
        let entries = outline(
            &notum_document::Revision::new(source.into(), notum_svg::SourceKind::Notum),
            &[],
        );
        let labels = entries
            .iter()
            .map(|heading| (heading.title.as_str(), heading.depth))
            .collect::<Vec<_>>();
        assert_eq!(
            labels,
            [
                ("Guide", 0),
                ("Examples", 0),
                ("Café", 1),
                ("Subheading", 2),
                ("Last", 1)
            ]
        );
        assert_eq!(entries[3].byte, source.find("## Subheading").unwrap());
        assert_eq!(entries[3].line, 4);
    }

    #[test]
    fn snapping_respects_columns_pages_and_half_open_ranges() {
        let left = SourceLocation {
            span: 0..6,
            page: 1,
            x: 0.1,
            y: 0.1,
            width: 0.3,
            height: 0.03,
        };
        let right = SourceLocation {
            span: 6..14,
            x: 0.6,
            ..left.clone()
        };
        let next = SourceLocation {
            span: 28..35,
            page: 2,
            ..right.clone()
        };
        let rows = [left, right, next];
        assert_eq!(at_byte(&rows, 6), Some(&rows[1]));
        assert_eq!(at_byte(&rows, 27), Some(&rows[2]));
        assert_eq!(on_page(&rows, 1, 0.7, 0.8, 0.12), Some(&rows[1]));
        assert_eq!(on_page(&rows, 2, 0.7, 0.8, 0.12), Some(&rows[2]));
        assert_eq!(on_page(&rows, 3, 0.7, 0.8, 0.12), None);
    }

    #[test]
    fn export_handles_an_out_of_range_page_without_panicking() {
        let pages = [Arc::new(String::from("first"))];
        for ext in ["svg", "png"] {
            assert!(export_bytes(ext, &pages, usize::MAX, || unreachable!()).is_err());
        }
        assert_eq!(
            export_bytes("svg", &pages, 0, || unreachable!())
                .unwrap()
                .as_ref(),
            b"first"
        );
    }
}
