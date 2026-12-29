//! Flow shaped text, figures, maths and references into SVG pages.
mod article_v1;
mod book;
mod code;
mod containers;
use notum_math as display;
mod illustration;
pub use illustration::FigureFonts;
mod incremental;
mod margins;
pub use incremental::PageCache;
mod paragraph;
mod prepare;
mod print;
pub use prepare::{Prepared, Resources};
use print::PrintDrawings;
mod reflow;
mod regions;
pub use reflow::{ParagraphCache, ParagraphStats};
mod source;
pub use source::SourceLocation;
mod table;
mod theme;
mod tracks;
mod words;
use notum_citations as citations;
use notum_fonts::{FontSet, Fonts};
use notum_page::{Bounds, Drawing, FixedPage, Paint, Placed, escape as esc};
use notum_parser::{Bleed, Block, Float, InlineKind, Paper, Sources, TextFace};
use paragraph::{Inline, compose, lines};
use std::sync::Arc;
use words::{Word, plain};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
use article_v1::MM;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
    path::Path,
};
use theme::Theme;
#[derive(Clone, Copy)]
struct Layout {
    theme: Theme,
    width: f64,
    height: f64,
    margin: f64,
    margin_y: f64,
    gap: f64,
    columns: u8,
    widths: Option<[f64; 6]>,
    balance: bool,
    grid: Option<f64>,
}
impl Layout {
    fn validate_columns(self) -> Result<()> {
        if !(1..=6).contains(&self.columns)
            || !self.column_width().is_finite()
            || self.column_width() <= 0.
        {
            return Err("expected 1 to 6 columns with usable width".into());
        }
        Ok(())
    }
    fn column_width(self) -> f64 {
        let width = self.width - 2. * self.margin;
        let columns = f64::from(self.columns);
        (width - (columns - 1.) * self.gap) / columns
    }
    #[cfg(test)]
    fn test_page(single: bool) -> Self {
        Self {
            theme: Theme::ArticleV1,
            width: 210. * MM,
            height: 297. * MM,
            margin: 20. * MM,
            margin_y: 20. * MM,
            gap: 6. * MM,
            columns: if single { 1 } else { 2 },
            widths: None,
            balance: true,
            grid: None,
        }
    }
}

#[derive(Clone, Default)]
struct Row {
    children: Vec<(f64, f64, Row)>,
    ink: Drawing,
    print_slot: Option<std::num::NonZeroUsize>,
    language: Option<String>,
    alt: Option<String>,
    // Relative indices survive paragraph cache hits in a different revision.
    words: std::ops::Range<usize>,
    id: String,
    kind: String,
    text: String,
    // Centre the placement itself so the editor and PDF hit boxes follow the ink.
    x_offset: f64,
    w: f64,
    h: f64,
    links: Vec<String>,
    locator: Option<Box<book::Locator>>,
    svg: Arc<str>,
    line: usize,
    keep: bool,
    break_after: bool,
    track_break: u8,
    anchored: bool,
    full_bleed: bool,
    protrusion: f64,
    span_all: bool,
    repeat: Option<Arc<Row>>,
}

fn row(id: &str, kind: &str, text: impl Into<String>, w: f64, h: f64, svg: String) -> Row {
    Row {
        id: id.into(),
        kind: kind.into(),
        text: text.into(),
        w,
        h,
        svg: svg.into(),
        line: 1,
        ..Row::default()
    }
}
fn header(rows: &[Row]) -> Option<&Row> {
    rows.first()?.repeat.as_deref()
}
fn split(rows: &[Row], height: f64) -> usize {
    let mut used = header(rows).map_or(0., |h| h.h);
    let mut end = 0;
    for (i, r) in rows.iter().enumerate() {
        used += r.h;
        if used > height {
            break;
        }
        if !r.keep {
            end = i + 1;
        }
        if r.break_after {
            break;
        }
    }
    end
}
struct Placement<'a> {
    page: usize,
    col: u8,
    measure: f64,
    x: f64,
    y: f64,
    line: &'a Row,
}
impl<'a> Placement<'a> {
    fn full_width(line: &'a Row, page: usize, x: f64, top: &mut f64) -> Self {
        let y = *top;
        *top += line.h;
        Self {
            line,
            page,
            col: 0,
            measure: 0.,
            x,
            y,
        }
    }

    fn bounds(&self) -> Bounds {
        Bounds {
            x: self.x,
            y: self.y,
            width: self.line.w,
            height: self.line.h,
        }
    }

    fn warning(&self, layout: Layout, available: f64) -> Option<String> {
        let b = self.bounds();
        let issue = if b.x < 0.
            || b.y < 0.
            || b.x + b.width > layout.width + 0.01
            || b.y + b.height > layout.height + 0.01
        {
            "extends outside the page".to_owned()
        } else if b.width > available + self.line.protrusion + 0.01 {
            format!(
                "exceeds the available width by {:.2} pt",
                b.width - available
            )
        } else {
            return None;
        };
        Some(format!(
            "line {}: {} on page {} {issue}, shorten the content or increase the available space",
            self.line.line, self.line.id, self.page
        ))
    }
}

// When a figure will not fit, move it to the next column and let
// following prose use the space. Never jump a section or another float.
fn defer_figure(rows: &mut [Row], avail: f64) {
    let i = split(rows, avail);
    if i == 0
        || rows[i - 1].break_after
        || rows
            .get(i)
            .is_none_or(|r| r.kind != "figure" || r.break_after || r.anchored)
    {
        return;
    }
    let free =
        avail - header(rows).map_or(0., |h| h.h) - rows[..i].iter().map(|r| r.h).sum::<f64>();
    let following = rows[i + 1..]
        .iter()
        .take_while(|r| r.kind == "p" && !r.break_after)
        .count();
    let take = split(&rows[i + 1..i + 1 + following], free);
    rows[i..=i + take].rotate_left(1);
}
fn snap(h: f64, grid: f64) -> f64 {
    ((h / grid) - 1e-8).ceil() * grid
}

// Find the closest legal split of the last pair of columns.
fn balance(rows: &[Row], avail: f64, mut left: usize) -> usize {
    let total = rows.iter().map(|r| r.h).sum::<f64>();
    let mut h = 0.;
    let mut best = f64::INFINITY;
    for (i, r) in rows.iter().enumerate() {
        h += r.h;
        let a = h + header(rows).map_or(0., |r| r.h);
        let b = total - h + header(&rows[i + 1..]).map_or(0., |r| r.h);
        let diff = (a - b).abs();
        if !r.keep && a <= avail && b <= avail && diff < best {
            left = i + 1;
            best = diff;
        }
    }
    left
}

/// Greedily fill each column, stopping at authored boundaries. For a short
/// final sheet, minimise its tallest column, then spread ties across columns.
fn column_ends(rows: &mut [Row], avail: f64, ends: &mut [usize], balanced: bool) {
    let mut offset = 0;
    for end in ends.iter_mut() {
        if offset < rows.len() {
            defer_figure(&mut rows[offset..], avail);
            offset += split(&rows[offset..], avail);
        }
        *end = offset;
    }
    if !balanced || ends.len() == 1 || offset < rows.len() || rows.iter().any(|r| r.break_after) {
        return;
    }
    if ends.len() == 2 {
        ends[0] = balance(rows, avail, ends[0]);
        return;
    }

    let mut lo = 0.;
    let mut hi = avail;
    let mut trial = [0; 6];
    // Keep the existing splits up to 500 mm. One more bisection resolves
    // even the largest named sheet (1456 mm) to within 0.01 pt.
    let probes = if avail > 500. * MM { 19 } else { 18 };
    for _ in 0..probes {
        let height = (lo + hi) / 2.;
        let mut offset = 0;
        for end in &mut trial[..ends.len()] {
            offset += split(&rows[offset..], height);
            *end = offset;
        }
        if offset == rows.len() {
            hi = height;
            ends.copy_from_slice(&trial[..ends.len()]);
        } else {
            lo = height;
        }
    }
    // A greedy tie can leave the last column empty (e.g. four equal
    // paragraphs in three columns). Redistribute from the right inward.
    for _ in 1..ends.len() {
        let mut changed = false;
        for i in (0..ends.len() - 1).rev() {
            let start = if i == 0 { 0 } else { ends[i - 1] };
            let end = start + balance(&rows[start..ends[i + 1]], hi, ends[i] - start);
            changed |= end != ends[i];
            ends[i] = end;
        }
        if !changed {
            break;
        }
    }
}

fn paginate<'a>(
    head: &'a [Row],
    body: &'a mut [Row],
    layout: Layout,
    mut top: f64,
) -> Result<Vec<Placement<'a>>> {
    let Layout {
        margin_y: margin,
        gap,
        columns,
        grid,
        height,
        ..
    } = layout;
    // An explicit page boundary or the end of the document wins over a
    // trailing keep request. This keeps unfinished previews usable.
    if let Some(last) = body.last_mut() {
        last.keep = false;
    }
    let mut out = Vec::with_capacity(head.len() + body.len());
    for r in head {
        out.push(Placement::full_width(r, 1, layout.margin, &mut top));
    }
    if top > height - margin {
        return Err("opening exceeds the page".into());
    }
    if let Some(grid) = grid {
        top = margin + snap(top - margin, grid);
        for r in &mut *body {
            r.h = snap(r.h, grid);
        }
    }
    let mut page = 1;
    let mut rest = body;
    // A span ends the current column region. Balance its columns, place
    // the full-width row, then resume normal columns below it.
    while !rest.is_empty() {
        let count = rest.iter().position(|r| r.span_all).unwrap_or(rest.len());
        let (mut rows, remaining) = rest.split_at_mut(count);
        while !rows.is_empty() {
            let avail = height - margin - top;
            let mut ends = [0; 6];
            let ends = &mut ends[..usize::from(columns)];
            column_ends(rows, avail, ends, layout.balance);
            let end = ends[ends.len() - 1];
            if end == 0 && top > margin {
                page += 1;
                top = margin;
                continue;
            }
            if end == 0 {
                return Err(format!(
                    "line {}: cannot fit {} on page {page}",
                    rows[0].line, rows[0].id
                )
                .into());
            }
            let (current, tail) = rows.split_at_mut(end);
            let mut bottom = top;
            let mut start = 0;
            for (i, &stop) in ends.iter().enumerate() {
                let col = i as u8 + 1;
                let part = &current[start..stop];
                start = stop;
                let mut y = top;
                let x = layout.margin + f64::from(col - 1) * (layout.column_width() + gap);
                let note_height = part
                    .iter()
                    .filter(|r| r.kind == "footnote")
                    .map(|r| r.h)
                    .sum::<f64>();
                let mut note_y = height - margin - note_height;
                for r in header(part).into_iter().chain(part) {
                    let pos = if r.kind == "footnote" {
                        &mut note_y
                    } else {
                        &mut y
                    };
                    out.push(Placement {
                        page,
                        col,
                        measure: layout.column_width(),
                        x,
                        y: *pos,
                        line: r,
                    });
                    *pos += r.h;
                    bottom = bottom.max(*pos);
                }
            }
            rows = tail;
            if rows.is_empty() {
                top = bottom;
            } else {
                page += 1;
                top = margin;
            }
        }
        let Some((span, tail)) = remaining.split_first_mut() else {
            break;
        };
        let needed = if span.keep {
            span.h
                + tail.iter().take_while(|r| r.keep).map(|r| r.h).sum::<f64>()
                + tail.iter().find(|r| !r.keep).map_or(0., |r| r.h)
        } else {
            span.h
        };
        if needed > height - 2. * margin {
            return Err(format!(
                "line {}: cannot fit spanning {} {} on a page",
                span.line, span.kind, span.id
            )
            .into());
        }
        if needed > height - margin - top {
            page += 1;
            top = margin;
            // A wide table flows one complete row at a time. At a page
            // boundary reserve its header before committing the next row.
            if let Some(heading) = span.repeat.as_deref() {
                if heading.h + needed > height - 2. * margin {
                    return Err(format!("line {}: cannot fit table {} row {} with its header, shorten the cells or increase page height", span.line, span.id, span.words.start + 1).into());
                }
                out.push(Placement::full_width(
                    heading,
                    page,
                    layout.margin,
                    &mut top,
                ));
            }
        }
        out.push(Placement::full_width(span, page, layout.margin, &mut top));
        rest = tail;
    }
    Ok(out)
}

// Continue at full width below the deepest balanced column.
fn append_references<'a>(
    placed: &mut Vec<Placement<'a>>,
    mut rows: &'a [Row],
    layout: Layout,
    initial: f64,
) -> Result<()> {
    let Layout {
        height,
        margin_y: margin,
        ..
    } = layout;
    let mut page = placed.last().map_or(1, |r| r.page);
    let mut top = placed
        .iter()
        .filter(|r| r.page == page)
        .map(|r| r.y + r.line.h)
        .fold(if placed.is_empty() { initial } else { margin }, f64::max);
    while !rows.is_empty() {
        let count = split(rows, height - margin - top);
        if count == 0 && top == margin {
            return Err("reference cannot fit on one page".into());
        }
        for r in &rows[..count] {
            placed.push(Placement::full_width(r, page, layout.margin, &mut top));
        }
        rows = &rows[count..];
        page += 1;
        top = margin;
    }
    Ok(())
}

fn footnote_rows(
    fonts: &mut Fonts,
    block: &Block,
    words: Vec<Word<'_>>,
    width: f64,
    inline: &Inline,
) -> Result<Vec<Row>> {
    let accent = inline.theme.accent();
    let mut rows = compose(fonts, &block.id, "footnote", words, width, inline)?;
    for row in &mut rows {
        row.keep = true;
        row.line = block.line.unwrap_or(1);
    }
    let first = rows.first_mut().ok_or("empty footnote")?;
    first.svg = format!(
        r#"<path d="M0 3H40" stroke="{accent}" stroke-width="0.5"/><g transform="translate(0 6)">{}</g>"#,
        first.svg
    ).into();
    if fonts.printing() {
        let mut content = Drawing::one(Paint::Rule {
            dot_spacing: None,
            y: 3.,
            length: 40.,
            weight: 0.5,
            color: accent,
        });
        content.put(0., 6., std::mem::take(&mut first.ink));
        first.ink = content;
    }
    first.language = None;
    first.h += 6.;
    Ok(rows)
}

/// The graphic alone, before numbered captions and notes are added. Bounds
/// select the graphic inside the row, excluding alignment and vertical padding.
fn figure_content(
    fonts: &mut Fonts,
    math: &[u8],
    b: &Block,
    resources: &Resources,
    cw: f64,
    space: f64,
    skip_svg: bool,
) -> Result<(String, Bounds, Drawing)> {
    if b.graph.is_some() || b.artwork.is_some() {
        let d = illustration::diagram(fonts, math, b, resources.graph(b), cw, space)?;
        // Keep authored alternative text separate from the visible caption in cached pages.
        let svg = match &b.alt {
            Some(alt) => format!(r#"<g role="img" aria-label="{}">{}</g>"#, esc(alt), d.svg),
            None => d.svg,
        };
        Ok((svg, d.bounds, d.ink))
    } else {
        use notum_assets::Artwork;
        let mut labels = vec![];
        let chart_image;
        let (image, width, height) = if let Some(spec) = &b.chart {
            let width = cw * spec.width;
            let height = spec.height_mm * MM;
            let chart = resources.tables.render(spec, width, height)?;
            labels = chart.labels;
            let mut vector = chart.svg;
            let rows = serde_json::to_string(&chart.rows)?;
            let metadata = esc(&rows);
            vector.insert_str(
                vector.len() - "</svg>".len(),
                &format!(r#"<metadata data-role="chart-data">{metadata}</metadata>"#),
            );
            chart_image = notum_assets::Figure {
                width,
                height,
                artwork: Artwork::Svg {
                    drawing: vector,
                    uri: String::new(),
                },
            };
            (&chart_image, width, height)
        } else {
            let (name, ratio) = b.image.as_ref().ok_or("missing figure source")?;
            let image = resources.image(name)?;
            let width = (cw * ratio)
                .min(b.max_height_pt.unwrap_or(f64::INFINITY) * image.width / image.height);
            let height = width * image.height / image.width;
            (image, width, height)
        };
        let alt = b.alt.as_deref().map_or_else(String::new, |a| {
            format!(r#" role="img" aria-label="{}""#, esc(a))
        });
        let mut ink = Drawing::default();
        let mut svg = match &image.artwork {
            Artwork::Svg {
                drawing: vector, ..
            } => {
                let scale = width / image.width;
                if fonts.printing() {
                    ink.put(
                        0.,
                        5.,
                        Drawing::one(Paint::Vector {
                            source: vector.clone(),
                            scale,
                        }),
                    );
                }
                format!(
                    r#"<g data-role="vector"{alt} transform="translate(0 5) scale({scale})">{vector}</g>"#
                )
            }
            Artwork::Png { image: png, .. } => {
                if fonts.printing() {
                    ink.0.push(Paint::Png {
                        image: png.clone(),
                        bounds: Bounds {
                            x: 0.,
                            y: 5.,
                            width,
                            height,
                        },
                    });
                }
                if skip_svg {
                    String::new()
                } else {
                    format!(
                        r#"<image width="{width}" height="{height}" y="5"{alt} xlink:href="{}"/>"#,
                        image.uri()
                    )
                }
            }
        };
        for label in labels {
            let (advance, glyph, run) = fonts.draw_word(0, &label.text, 8.)?;
            if advance > width {
                return Err("chart label exceeds available width".into());
            }
            let x = (label.x - advance * label.anchor).clamp(0., width - advance);
            let y = 5. + label.y;
            write!(
                svg,
                r#"<g data-role="chart-label" aria-label="{}" transform="translate({x} {y})">{glyph}</g>"#,
                esc(&label.text)
            )?;
            ink.put(x, y, run);
        }
        let x = (cw - width) * b.graphic_align.unwrap_or(0.);
        if x != 0. {
            svg = format!(r#"<g transform="translate({x} 0)">{svg}</g>"#);
            let mut aligned = Drawing::default();
            aligned.put(x, 0., ink);
            ink = aligned;
        }
        Ok((
            svg,
            Bounds {
                x,
                y: 5.,
                width,
                height,
            },
            ink,
        ))
    }
}

fn diagram(
    fonts: &mut Fonts,
    b: &Block,
    caption: Vec<Word<'_>>,
    resources: &Resources,
    cw: f64,
    inline: &Inline,
    page_height: f64,
) -> Result<Row> {
    let mut caption_rows = Vec::new();
    for (kind, t) in [("caption", caption), ("note", plain(&b.note))] {
        if !t.is_empty() {
            for r in compose(fonts, &b.id, kind, t, cw, inline)? {
                caption_rows.push((kind, r));
            }
        }
    }
    let space = page_height - 16. - caption_rows.iter().map(|(_, r)| r.h).sum::<f64>();
    let (mut svg, bounds, mut ink) =
        figure_content(fonts, inline.font, b, resources, cw, space, inline.skip_svg)?;
    let mut y = bounds.height + 9.;
    let mut links = vec![];
    let mut labels = vec![];
    for (kind, r) in caption_rows {
        let x = r.x_offset;
        write!(
            svg,
            r#"<g data-role="{kind}" transform="translate({x} {y})">{}</g>"#,
            r.svg
        )?;
        ink.put(x, y, r.ink);
        y += r.h;
        links.extend(r.links);
        labels.push(r.text);
    }
    let mut result = row(&b.id, "figure", labels.join(" "), cw, y + 7., svg);
    result.ink = ink;
    result.alt = b.alt.clone();
    result.links = links;
    result.span_all = b.span_all;
    Ok(result)
}

fn face_index(face: TextFace) -> usize {
    match face {
        TextFace::Regular => 0,
        TextFace::Bold => 1,
        TextFace::Italic => 2,
    }
}

/// Resolve headwords after pagination. The paragraph's first fragment owns
/// the headword, even if its definition continues onto a later page.
fn headword_ranges<'a>(
    blocks: &'a [Block],
    starts: &BTreeMap<&str, usize>,
) -> BTreeMap<usize, (&'a str, &'a str)> {
    let mut ranges = BTreeMap::new();
    for block in blocks.iter().filter(|b| b.kind == "p") {
        if let Some(InlineKind::Strong(term)) = block.inlines.first().map(|i| &i.kind)
            && let Some(&page) = starts.get(block.id.as_str())
        {
            let range = ranges.entry(page).or_insert((term.as_str(), term.as_str()));
            range.1 = term;
        }
    }
    ranges
}

// Margin text participates in the page model, so it remains visible to
// the PDF writer. The internal IDs use ! outside the authored label alphabet.
fn margin_content(
    fonts: &mut Fonts,
    layout: Layout,
    note: Option<&str>,
    tab: Option<char>,
) -> Result<Vec<(Row, f64, f64)>> {
    let mut rows = Vec::new();
    let accent = layout.theme.accent();
    let usable = layout.height - 2. * layout.margin_y;
    if let Some(text) = note {
        let mut y = layout.margin_y;
        let content = lines(
            fonts,
            "notum!note",
            "entry",
            text,
            layout.margin - 12.,
            layout.theme,
        )?;
        for mut line in content {
            line.kind = "sidenote".into();
            let h = line.h;
            if y + h > layout.height - layout.margin_y {
                return Err("side note exceeds the left margin".into());
            }
            rows.push((line, 5., y));
            y += h;
        }
    }
    if let Some(letter) = tab {
        let text = letter.to_string();
        let (w, glyph, glyph_ink) = fonts.draw_word(1, &text, 10.)?;
        let y = layout.margin_y + (usable - 18.) * f64::from(letter as u8 - b'A') / 25.;
        if usable < 18. {
            return Err("no room for alphabet tab".into());
        }
        let tab_svg = format!(
            r#"<rect width="22" height="18" fill="{accent}"/><g fill="white" transform="translate({} 12)">{glyph}</g>"#,
            (22. - w) / 2.
        );
        let mut tab = row("notum!tab", "tab", &text, 22., 18., tab_svg);
        if fonts.printing() {
            tab.ink = Drawing::one(Paint::Rect(Bounds {
                x: 0.,
                y: 0.,
                width: 22.,
                height: 18.,
            }))
            .fill(accent);
            tab.ink.put((22. - w) / 2., 12., glyph_ink.fill("white"));
        }
        rows.push((tab, layout.width - 22., y));
    }
    Ok(rows)
}

/// Resolve the parsed paper, paginate it and serialize its ordered SVG pages.
///
/// Pass the manuscript directory as `assets` and the Latin Modern font directory
/// as `faces`. Asset, font, citation and layout failures abort the entire build.
pub fn typeset(paper: Paper, assets: &Path, faces: &Path) -> Result<Vec<String>> {
    typeset_mapped(paper, assets, faces, None, None, None)
}

/// Optionally publish a separate map from the exact parsed UTF-8 revision to
/// physical lines. Mapping never changes SVG bytes or the paragraph cache key.
pub fn typeset_mapped(
    paper: Paper,
    assets: &Path,
    faces: &Path,
    cache: Option<&mut notum_fonts::ShapeCache>,
    paragraphs: Option<&mut ParagraphCache>,
    mapping: Option<(&str, &mut Vec<SourceLocation>)>,
) -> Result<Vec<String>> {
    compose_pages(
        Prepared::new(paper, assets)?.article(),
        faces,
        Options {
            cache,
            paragraphs,
            mapping,
            ..Default::default()
        },
        write_page,
    )
}

#[derive(Default)]
pub struct Report {
    pub warnings: Vec<String>,
    /// Number of physical pages, even when no pages are serialized.
    pub page_count: usize,
    /// Populated only when the caller requests typed output.
    pub pages: Vec<FixedPage>,
    /// Face bytes for typed pages, in text-face order followed by the math face.
    /// Bundled faces borrow static storage. Keep custom faces fixed to this layout.
    pub faces: Vec<std::borrow::Cow<'static, [u8]>>,
}

/// Fixed-page work required by the caller. HTML uses the logical paper directly.
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Output {
    Check,
    /// Serialize only this one-based page after checking the whole document.
    Preview(usize),
    #[default]
    Svg,
    Print,
    /// Retain only this one-based typed page after checking the whole document.
    PrintPage(usize),
    SvgAndPrint,
}

pub fn typeset_for_output(
    paper: Paper,
    assets: &Path,
    faces: &Path,
    print: bool,
) -> Result<(Vec<String>, Report)> {
    let output = if print {
        Output::SvgAndPrint
    } else {
        Output::Svg
    };
    Prepared::new(paper, assets)?.typeset(faces, output)
}

pub fn typeset_for_print(paper: Paper, assets: &Path, faces: &Path) -> Result<Report> {
    Ok(Prepared::new(paper, assets)?
        .typeset(faces, Output::Print)?
        .1)
}

fn artifact(x: f64, y: f64, ink: Drawing) -> Placed {
    Placed {
        id: None,
        role: "artifact".into(),
        language: None,
        label: String::new(),
        anchor: false,
        bounds: Bounds {
            x,
            y,
            width: 0.,
            height: 0.,
        },
        source: None,
        ink,
    }
}

fn running_text(pattern: Option<&str>, page: usize, pages: usize) -> Option<String> {
    pattern.map(|s| {
        s.replace("{page}", &page.to_string())
            .replace("{pages}", &pages.to_string())
    })
}

fn page_furniture(
    fonts: &mut Fonts,
    settings: regions::Settings<'_>,
    page: usize,
    pages: usize,
    paper: &Paper,
    headwords: Option<(&str, &str)>,
    full_bleed: bool,
) -> Result<(String, Vec<Placed>)> {
    let Layout {
        margin,
        margin_y,
        width,
        height,
        theme,
        ..
    } = settings.layout;
    let mut fixed = Vec::new();
    let mut svg = String::new();
    // Both export paths paint the paper first, outside the reading order.
    // A bleed drawing may cover only part of the sheet.
    if let Some(color) = paper.background {
        write!(
            svg,
            r#"<g data-role="page-background"><rect x="0" y="0" width="{width}" height="{height}" fill="{color}"/></g>"#
        )?;
        if fonts.printing() {
            let sheet = Drawing::one(Paint::Rect(Bounds {
                x: 0.,
                y: 0.,
                width,
                height,
            }));
            fixed.push(artifact(0., 0., sheet.fill(color.to_string())));
        }
    }
    if full_bleed {
        return Ok((svg, fixed));
    }
    let gap = paper.running_gap.unwrap_or(margin_y / 2.);
    // Keep historical paint order. Each lane is checked against its actual neighbours.
    for footer in [true, false] {
        let mut end = margin;
        let y = if footer {
            height - margin_y + gap
        } else {
            margin_y - gap
        };
        let role = if footer { "footer" } else { "header" };
        for slot in 0..3 {
            let pattern = settings.running[slot + if footer { 3 } else { 0 }];
            let automatic = footer && slot == 1 && settings.automatic_notum;
            let words = !footer && slot == 2 && headwords.is_some();
            let mut face = if footer { 0 } else { 2 };
            let color = if footer || words {
                theme.ink()
            } else {
                theme.accent()
            };
            let mut size = if !footer {
                9.
            } else if theme == Theme::Default {
                10.
            } else {
                8.
            };
            let mut label = role;
            let text = if let Some((first, last)) = headwords.filter(|_| words) {
                if pattern.is_some() {
                    return Err("running headwords conflict with header_right".into());
                }
                label = "headwords";
                face = 1;
                if first == last {
                    first.to_owned()
                } else {
                    format!("{first} – {last}")
                }
            } else if automatic && margin_y >= 14. {
                page.to_string()
            } else if let Some(text) = running_text(pattern, page, pages) {
                text
            } else {
                continue;
            };
            if text.is_empty() {
                continue;
            }
            size = paper.running_size.unwrap_or(size);
            face = paper.running_face.map(face_index).unwrap_or(face);
            let (w, content, ink) = fonts.draw_word(face, &text, size)?;
            let x = match slot {
                0 => margin,
                1 => (width - w) / 2.,
                _ => width - margin - w,
            };
            let custom = paper.running_gap.is_some() || paper.running_size.is_some();
            let room = if custom {
                let above = if footer { gap } else { margin_y - gap };
                above >= size * 0.8 && margin_y - above >= size * 0.2
            } else {
                automatic || margin_y >= 20.
            };
            if !room || x < end - 1e-6 || x + w > width - margin + 1e-6 {
                return Err(
                    format!("running {label} exceeds available space on page {page}").into(),
                );
            }
            end = x + w + 12.;
            if fonts.printing() {
                fixed.push(artifact(x, y, ink.fill(color)))
            }
            svg.push_str("<g");
            if !automatic {
                write!(
                    svg,
                    r#" data-role="running-{label}" aria-label="{}""#,
                    esc(&text)
                )?;
            }
            write!(
                svg,
                r#" fill="{color}" transform="translate({x} {y})">{content}</g>"#
            )?;
        }
    }
    Ok((svg, fixed))
}

fn equation(
    fonts: &mut Fonts,
    equations: &mut display::Engine,
    b: &Block,
    cw: f64,
    emit_svg: bool,
) -> Result<Row> {
    let size = b.size_pt.unwrap_or(11.);
    let tag_size = b.tag_size_pt.unwrap_or(9.);
    let before = b.space_before_pt.unwrap_or(6.);
    let after = b.space_after_pt.unwrap_or(7.);
    let (num, tag, ink) = fonts.draw_word(0, &b.note, tag_size)?;
    let available = if b.note.is_empty() {
        cw
    } else {
        cw - 32_f64.max(2. * (num + 4.))
    };
    // Keep the requested size and a centred display whenever possible. A wide
    // indivisible term can borrow the number's space by putting
    // the tag on a separate baseline, before trying a smaller size.
    if num > cw {
        return Err("equation tag wider than column".into());
    }
    let mut place = |em, width| {
        if let Some(tree) = &b.display_tree {
            equations.place_tree(tree, em, Some(width))
        } else {
            equations.place(&b.text, em, Some(width))
        }
    };
    let mut placed = place(size, available);
    for em in [size, (size - 1.).max(6.), (size - 2.).max(6.)] {
        if !placed
            .as_ref()
            .is_err_and(|e| e.is::<notum_math::TooWide>())
        {
            break;
        }
        if em != size || cw > available {
            placed = place(em, cw);
        }
    }
    let eq = placed?;
    let (w, h) = (eq.w, eq.height());
    let below = w > available && !b.note.is_empty();
    let line = if b.note.is_empty() || below || (b.tag_size_pt.is_none() && b.size_pt.is_none()) {
        h
    } else {
        h.max(tag_size)
    };
    let top = before + (line - h) / 2.;
    let tag_y = before
        + if below {
            h + tag_size + 3.
        } else {
            line / 2. + tag_size / 3.
        };
    let svg = if emit_svg {
        let inner = &eq.svg;
        let tag_layout = if below { "below" } else { "beside" };
        format!(
            r#"<g data-tag-layout="{tag_layout}" transform="translate({} {top})">{inner}</g><g transform="translate({} {tag_y})">{tag}</g>"#,
            (cw - w) / 2.,
            cw - num
        )
    } else {
        String::new()
    };
    let mut r = row(
        &b.id,
        "equation",
        &b.note,
        cw,
        before + line + after + if below { tag_size + 4. } else { 0. },
        svg,
    );
    if fonts.printing() {
        r.alt = Some(format!("{} {}", eq.text, b.note));
        r.ink.put((cw - w) / 2., top, eq.ink.clone());
        r.ink.put(cw - num, tag_y, ink);
    }
    Ok(r)
}

struct PageContext<'a> {
    pages: usize,
    style: &'a str,
    language: &'a str,
    order: &'a std::collections::HashMap<&'a str, usize>,
    starts: &'a BTreeMap<&'a str, usize>,
    occurrences: &'a [serde_json::Value],
    entries: &'a [(String, String)],
}

impl PageContext<'_> {
    fn metadata(&self, page: usize, fragments: &[notum_page::Fragment<'_>]) -> serde_json::Value {
        // Only carry public data for blocks on this page and their targets.
        // Keep original sequence numbers to reconstruct order across columns,
        // deferred figures and blocks whose fragments continue on other pages.
        let local: BTreeSet<_> = fragments.iter().map(|f| f.id).collect();
        let mut page_order: Vec<_> = local
            .iter()
            .filter_map(|&id| self.order.get(id).map(|&i| (i, id)))
            .collect();
        page_order.sort_unstable_by_key(|&(i, _)| i);
        let citations: Vec<_> = self
            .occurrences
            .iter()
            .filter(|item| item["id"].as_str().is_some_and(|id| local.contains(id)))
            .collect();
        let mut targets = local;
        targets.extend(
            fragments
                .iter()
                .flat_map(|f| f.links.iter().map(String::as_str)),
        );
        let destinations: BTreeMap<_, _> = targets
            .iter()
            .filter_map(|id| self.starts.get(id).map(|p| (*id, p)))
            .collect();
        let mut keys: BTreeSet<_> = targets
            .iter()
            .filter_map(|id| id.strip_prefix("bib-"))
            .collect();
        for occurrence in &citations {
            if let Some(items) = occurrence["keys"].as_array() {
                keys.extend(items.iter().filter_map(serde_json::Value::as_str));
            }
        }
        let bibliography: Vec<_> = self
            .entries
            .iter()
            .filter(|(key, _)| keys.contains(key.as_str()))
            .collect();
        serde_json::json!({
            "page": page, "pages": self.pages, "style": self.style,
            "language": self.language,
            "citations": citations, "bibliography": bibliography,
            "order": page_order.iter().map(|(_,id)| id).collect::<Vec<_>>(),
            "source_indices": page_order.iter().map(|(i,_)| i).collect::<Vec<_>>(),
            "destinations": destinations
        })
    }
}

#[derive(Default)]
struct Options<'a> {
    cache: Option<&'a mut notum_fonts::ShapeCache>,
    paragraphs: Option<&'a mut ParagraphCache>,
    mapping: Option<(&'a str, &'a mut Vec<SourceLocation>)>,
    report: Option<&'a mut Report>,
    output: Output,
}

fn write_page(
    page: notum_page::Page<'_>,
    fonts: &Fonts<'_>,
    starts: &BTreeMap<&str, usize>,
    _: &[&Placement<'_>],
) -> Result<String> {
    notum_svg_write::write(&page, fonts.paths(), starts)
}

fn compose_pages<T>(
    (paper, resources): (&Paper, &Resources),
    faces: &Path,
    Options {
        cache,
        mut paragraphs,
        mapping,
        mut report,
        output: target,
    }: Options<'_>,
    mut publish: impl FnMut(
        notum_page::Page<'_>,
        &Fonts<'_>,
        &BTreeMap<&str, usize>,
        &[&Placement<'_>],
    ) -> Result<T>,
) -> Result<Vec<T>> {
    let refs = &resources.references;
    let previous_math = paragraphs.as_deref_mut().and_then(|p| p.math.take());
    let mut reflow = reflow::Reflow {
        prior: paragraphs.as_deref(),
        ..Default::default()
    };
    let print = matches!(
        target,
        Output::Print | Output::PrintPage(_) | Output::SvgAndPrint
    );
    let emit_svg = !matches!(target, Output::Check | Output::Print | Output::PrintPage(_));
    let layout = Layout {
        theme: Theme::from_template(&paper.template),
        width: paper.width_mm * MM,
        height: paper.height_mm * MM,
        margin: paper.margin_mm * MM,
        margin_y: paper.margin_y_mm.unwrap_or(paper.margin_mm) * MM,
        gap: paper.gap_mm * MM,
        columns: paper.columns,
        widths: paper.widths,
        balance: paper.balance,
        grid: paper.grid_pt,
    };
    layout.validate_columns()?;
    let blocks = paper.blocks.as_slice();
    let full_width_references = paper.full_width_references;
    // Keep derived geometry out of the shared logical document.
    let mut spans: Vec<_> = blocks.iter().map(|block| block.span_all).collect();
    let data = resources.fonts.text(faces, &paper.font)?;
    let math_font = resources.fonts.math(faces, &paper.math_font)?;
    // Tags and their @ref text may contain mathematical symbols that the
    // prose family lacks. Reuse the final face index in both PDF paths.
    let tag_face = blocks
        .iter()
        .any(|b| b.kind == "equation" && !b.note.is_ascii())
        .then(|| math_font.clone());
    let mut equations = match previous_math {
        Some(engine)
            if std::ptr::eq(engine.font(), math_font.as_ref())
                || engine.font() == math_font.as_ref() =>
        {
            reflow.same_math = true;
            engine
        }
        _ => notum_math::Engine::with_face(math_font)?,
    };
    if paragraphs.is_some() {
        equations.begin_revision();
    }
    let before = equations.stats();
    let shaping_faces: Vec<_> = data.iter().chain(&tag_face).collect();
    let set = FontSet::from_bytes(&shaping_faces)?;
    let mut fonts = set.cached_session(cache.as_deref(), &paper.features)?;
    if print {
        fonts.record_drawing();
    }
    let mut active_language = paper.language.as_deref();
    fonts.set_language(active_language)?;
    let mut dropcap = paper.dropcap;
    let mut flow = words::Flow {
        refs,
        occurrences: vec![],
        citation: 0,
        table: 0,
    };
    let mut pack = containers::Pack::default();
    let mut margins = margins::Notes::default();
    let composing = web_time::Instant::now();
    let mut paginated = std::time::Duration::ZERO;
    let mut regions = regions::split(
        blocks,
        &paper.column_regions,
        regions::Settings {
            layout,
            automatic_notum: paper.running_foot.is_none()
                && matches!(paper.running[4], notum_parser::RunningText::Inherit),
            running: std::array::from_fn(|i| {
                paper.running[i].resolve(match i {
                    0 => paper.running_head.as_deref(),
                    4 => paper.running_foot.as_deref(),
                    _ => None,
                })
            }),
        },
    )?;
    let mut placed = vec![];
    let mut drawings = PrintDrawings::default();
    let mut measures = vec![];
    let mut continuation = regions::Continuation::default();
    let mut pages = 0usize;
    // Keep each region's rows alive through export. A following region can
    // depend on the last balanced baseline even during width-aware reflow.
    let mut spread = false;
    for region in &mut regions {
        let first_block = &blocks[region.blocks.start];
        if region.fresh_page {
            spread = first_block.bleed == Some(Bleed::Spread);
        }
        if spread {
            region.settings.layout.width *= 2.;
        }
        let layout = region.settings.layout;
        let wide = layout.width - 2. * layout.margin;
        if first_block.bleed.is_some() {
            let line = first_block.line.unwrap_or(1);
            let d = illustration::diagram(
                &mut fonts,
                equations.font(),
                first_block,
                None,
                layout.width,
                layout.height,
            )
            .map_err(|err| format!("line {line}: {err}"))?;
            let mut art = row(
                &first_block.id,
                "figure",
                first_block.alt.as_deref().unwrap_or_default(),
                layout.width,
                layout.height,
                d.svg,
            );
            art.line = line;
            art.ink = d.ink;
            art.full_bleed = true;
            region.art = Some(art);
            region.blocks.start += 1;
        }
        // Decide widths before composing attached headings. Keep the
        // successful rows so a fitting display is shaped exactly once.
        let mut displays = BTreeMap::new();
        if layout.columns > 1 && layout.widths.is_none() {
            for i in region.blocks.clone() {
                let b = &blocks[i];
                if b.kind != "equation"
                    || !b.auto_span
                    || b.span_all
                    || b.container.is_some()
                    || (i > region.blocks.start && blocks[i - 1].kind == "columnbreak")
                    || (i + 1 < region.blocks.end && blocks[i + 1].kind == "columnbreak")
                {
                    continue;
                }
                fonts.set_language(b.language.as_deref().or(paper.language.as_deref()))?;
                match equation(
                    &mut fonts,
                    &mut equations,
                    b,
                    layout.column_width(),
                    emit_svg,
                ) {
                    Ok(row) => {
                        displays.insert(i, row);
                    }
                    Err(error) if error.is::<display::TooWide>() => spans[i] = true,
                    // Report all other errors in manuscript order below.
                    Err(_) => {}
                }
            }
            fonts.set_language(active_language)?;
        }
        // Flow an attached heading or paragraph at the width of a following span.
        // Work backwards to propagate the measure through a chain of keep requests.
        let mut followed_by_span = false;
        for i in region.blocks.clone().rev() {
            let b = &blocks[i];
            let attached = b.keep_next
                || matches!(
                    b.kind.as_str(),
                    "chapter" | "appendix" | "index" | "section" | "subsection" | "subsubsection"
                )
                || (b.kind == "footnote" && i > 0 && blocks[i - 1].keep_next);
            followed_by_span = spans[i]
                || b.container.as_ref().is_some_and(|c| c.span)
                || (followed_by_span && attached && b.container.is_none());
            if followed_by_span && attached {
                spans[i] = true;
            }
        }

        let top = continuation.start(layout, region.fresh_page);
        let mut plan = tracks::Plan::new(layout, &blocks[region.blocks.clone()], top);
        let head = &mut region.head;
        let body = &mut region.body;
        for index in region.blocks.clone() {
            let b = &blocks[index];
            if b.inline_note && plan.is_some() {
                // The sequential planner already reserved this note at its marker.
                continue;
            }
            let line = b.line.unwrap_or(1);
            if b.kind == "columnbreak" {
                let previous = body.last_mut().filter(|r| !r.span_all).ok_or_else(|| {
                    format!("line {line}: expected column content before @columnbreak")
                })?;
                if blocks.get(index + 1).is_none_or(|next| {
                    spans[index + 1]
                        || next.container.as_ref().is_some_and(|c| c.span)
                        || (next.kind == "bibliography" && full_width_references)
                }) {
                    return Err(
                        format!("line {line}: expected column content after @columnbreak").into(),
                    );
                }
                previous.keep = false;
                previous.break_after = true;
                if let Some(p) = &mut plan {
                    p.column_break();
                }
                continue;
            }
            let span = spans[index] || b.container.as_ref().is_some_and(|c| c.span);
            let available = if let Some(p) = &mut plan {
                p.begin(b, head, span, body)?
            } else if span {
                wide
            } else {
                layout.column_width()
            };
            let (dx, cw) = match &b.container {
                Some(c) => {
                    containers::bounds(c, available).map_err(|e| format!("line {line}: {e}"))?
                }
                None => (0., available),
            };
            let first = body.len();
            let mut pending_notes = Vec::new();
            let mut heights = std::collections::HashMap::new();
            let cap_rows = usize::from(dropcap.unwrap_or(0));
            let result = (|| -> Result<()> {
                let language = b.language.as_deref().or(paper.language.as_deref());
                if language != active_language {
                    fonts.set_language(language)?;
                    active_language = language;
                }
                let mut inline = Inline {
                    theme: layout.theme,
                    text_align: b.text_align,
                    outline: b.outline_level.is_some(),
                    indent: b.outline_level.is_none()
                        && b.text_align.is_none()
                        && layout.theme == Theme::Default
                        && b.kind == "p"
                        && b.container.is_none()
                        && dropcap.is_none()
                        && index.checked_sub(1).is_none_or(|i| {
                            !matches!(
                                blocks[i].kind.as_str(),
                                "title"
                                    | "byline"
                                    | "abstract"
                                    | "chapter"
                                    | "appendix"
                                    | "section"
                                    | "subsection"
                                    | "subsubsection"
                            )
                        }),
                    leading_pt: b.leading_pt,
                    reservations: None,
                    skip_svg: !emit_svg,
                    tracks: plan.as_ref().and_then(|p| p.lines(b, spans[index])),
                    language,
                    link_color: paper.link_color,
                    font: equations.font(),
                    size_pt: b.size_pt,
                    color: b.color,
                    list_depth: b.outline_level.map_or_else(
                        || b.item.as_ref().map_or(0, |item| item.depth),
                        |level| level.saturating_sub(1),
                    ),
                    space_after_pt: b.space_after_pt,
                    face: match b.kind.as_str() {
                        "p" => Some(face_index(b.face.unwrap_or(paper.face))),
                        "byline" => Some(face_index(b.face.unwrap_or(paper.byline_face))),
                        _ => b.face.map(face_index),
                    },
                    optical_limit: if paper.optical && b.kind == "p" && b.container.is_none() {
                        if layout.columns == 1 {
                            layout.margin
                        } else {
                            layout.margin.min(layout.gap / 2.)
                        }
                    } else {
                        0.
                    },
                    grid: layout.grid,
                    table_height: None,
                    entry_styles: &[],
                    dropcap: if b.kind == "p" && b.outline_level.is_none() {
                        dropcap.take()
                    } else {
                        None
                    },
                    hyphenate: paper.hyphenate,
                    note: blocks
                        .get(index + 1)
                        .filter(|n| n.kind == "footnote" && !n.inline_note && b.kind == "p")
                        .map(|n| (n.id.as_str(), n.note.as_str())),
                };
                if !spans[index]
                    && inline.tracks.is_none()
                    && reflow.append_paragraph(b, cw, &inline, &mut fonts, &mut flow, body)?
                {
                    return Ok(());
                }
                let words = flow.words(b)?;
                if b.kind == "p"
                    && plan.is_some()
                    && blocks.get(index + 1).is_some_and(|n| n.inline_note)
                {
                    // Measure once at the narrowest possible destination. This
                    // avoids a cycle between the marker line and note wrapping.
                    let width = inline.tracks.map_or(cw, |(t, _)| t.narrowest());
                    let note_style = Inline {
                        theme: layout.theme,
                        skip_svg: !emit_svg,
                        language: paper.language.as_deref(),
                        link_color: inline.link_color,
                        font: inline.font,
                        grid: inline.grid,
                        hyphenate: inline.hyphenate,
                        ..Default::default()
                    };
                    fonts.set_language(note_style.language)?;
                    for note in blocks[index + 1..].iter().take_while(|n| n.inline_note) {
                        let rows =
                            footnote_rows(&mut fonts, note, flow.words(note)?, width, &note_style)?;
                        let height = rows
                            .iter()
                            .map(|r| layout.grid.map_or(r.h, |g| snap(r.h, g)))
                            .sum::<f64>();
                        heights.insert(note.id.as_str(), height);
                        pending_notes.extend(rows);
                    }
                    fonts.set_language(language)?;
                    inline.reservations = Some(&heights);
                }
                match b.kind.as_str() {
                    "index-entry" => {
                        let words = book::reserve(words);
                        body.extend(compose(&mut fonts, &b.id, &b.kind, words, cw, &inline)?);
                    }
                    "title" | "byline" | "abstract" => {
                        let inset = b.inset_pt.unwrap_or_default();
                        if 2. * inset >= wide {
                            return Err("abstract inset leaves no text width".into());
                        }
                        let mut rows = compose(
                            &mut fonts,
                            &b.id,
                            &b.kind,
                            words,
                            wide - 2. * inset,
                            &inline,
                        )?;
                        for row in &mut rows {
                            row.x_offset += inset;
                        }
                        head.extend(rows)
                    }
                    "equation" => {
                        body.push(match displays.remove(&index) {
                            Some(row) => row,
                            None => equation(&mut fonts, &mut equations, b, cw, emit_svg)?,
                        });
                    }
                    "panel" | "subcaption" => {
                        body.extend(compose(&mut fonts, &b.id, "caption", words, cw, &inline)?)
                    }
                    "figure" => body.extend(reflow.fragment(
                        b,
                        cw,
                        &inline,
                        &mut fonts,
                        words,
                        Some((resources, layout.height - 2. * layout.margin_y)),
                    )?),
                    "p" | "theorem" | "proof" => {
                        body.extend(reflow.fragment(b, cw, &inline, &mut fonts, words, None)?)
                    }
                    "table" => {
                        if b.container.is_none() && layout.columns == 1 && plan.is_none() {
                            // A preceding heading must fit on the same sheet.
                            let kept: f64 = body
                                .iter()
                                .rev()
                                .take_while(|r| r.keep)
                                .map(|r| layout.grid.map_or(r.h, |g| snap(r.h, g)))
                                .sum();
                            inline.table_height = Some(layout.height - 2. * layout.margin_y - kept);
                        }
                        let records = reflow.fragment(b, cw, &inline, &mut fonts, words, None)?;
                        body.extend(table::paginate(records, layout, b, cw)?);
                    }
                    "margin" => {
                        let owner = index
                            .checked_sub(1)
                            .and_then(|i| blocks.get(i))
                            .filter(|b| b.kind == "p" && b.container.is_none())
                            .ok_or("margin note requires a preceding paragraph")?;
                        let width = layout.margin - 12.;
                        if width <= 0. {
                            return Err("no room for a margin note".into());
                        }
                        let rows = compose(&mut fonts, &b.id, "margin", words, width, &inline)?;
                        margins.add(&owner.id, rows, line, width)?;
                    }
                    "footnote" => {
                        let previous = body
                            .last_mut()
                            .filter(|r| r.kind == "p" || (b.inline_note && r.kind == "footnote"))
                            .ok_or("footnote requires a preceding paragraph")?;
                        let keep_next = previous.keep;
                        if !b.inline_note {
                            previous.keep = true;
                        }
                        let mut note_rows = footnote_rows(&mut fonts, b, words, cw, &inline)?;
                        if !b.inline_note {
                            note_rows.last_mut().unwrap().keep = keep_next;
                        }
                        body.extend(note_rows)
                    }
                    "bibliography" => {
                        let (body, cw) = if full_width_references {
                            (&mut region.tail, wide)
                        } else {
                            (&mut *body, cw)
                        };
                        body.extend(lines(
                            &mut fonts,
                            &b.id,
                            &b.kind,
                            "References",
                            cw,
                            layout.theme,
                        )?);
                        for (index, (k, entry)) in refs.entries.iter().enumerate() {
                            let label = entry.split_whitespace().collect::<Vec<_>>().join(" ");
                            let mut style = Inline {
                                theme: layout.theme,
                                link_color: paper.link_color,
                                ..Default::default()
                            };
                            if layout.grid.is_some() {
                                style.entry_styles = &refs.styled_entries[index].1;
                            }
                            body.extend(compose(
                                &mut fonts,
                                &format!("bib-{k}"),
                                "entry",
                                plain(&label),
                                cw,
                                &style,
                            )?);
                        }
                    }
                    "code" => body.extend(code::rows(
                        &mut fonts,
                        b,
                        cw,
                        layout.theme.ink(),
                        data.len() - 1,
                    )?),
                    "chapter" | "appendix" | "index" | "section" | "subsection"
                    | "subsubsection" | "ordered-item" | "unordered-item" => {
                        body.extend(compose(&mut fonts, &b.id, &b.kind, words, cw, &inline)?)
                    }
                    _ => return Err(format!("unknown block {}", b.kind).into()),
                }
                Ok(())
            })();
            result.map_err(|e| format!("line {line}: {e}"))?;
            // Apply pagination policy after a paragraph cache hit as well as a miss.
            let n = body.len() - first;
            if let Some(item) = &b.item
                && blocks
                    .get(index + 1)
                    .and_then(|b| b.item.as_ref())
                    .is_some_and(|next| next.depth > item.depth)
                && let Some(last) = body[first..].last_mut()
            {
                last.keep = true;
            }
            for (i, r) in body[first..].iter_mut().enumerate() {
                if b.kind == "p" {
                    if i + 1 == n {
                        r.keep = b.keep_next;
                    } else if b.orphans.is_some() || b.widows.is_some() {
                        r.keep = i + 1 < cap_rows.max(usize::from(b.orphans.unwrap_or(2)))
                            || n - i - 1 < usize::from(b.widows.unwrap_or(2));
                    }
                }
                r.line = line;
                r.span_all |= spans[index];
                r.anchored = b.float == Float::Here;
            }
            if let Some(c) = &b.container {
                if let Some(grid) = layout.grid {
                    for row in &mut body[first..] {
                        row.h = snap(row.h, grid);
                    }
                }
                pack.append(c, dx, cw, body.drain(first..))?;
                if index + 1 == c.end {
                    body.push(pack.finish(c, available)?);
                }
            }
            if let Some(p) = &mut plan {
                if !pending_notes.is_empty() {
                    body.extend(pending_notes);
                    regions::attach_notes(body)?;
                }
                p.record(
                    first,
                    &mut body[first..],
                    p.lines(b, spans[index]).is_some(),
                )?;
            } else if b.inline_note && blocks.get(index + 1).is_none_or(|next| !next.inline_note) {
                regions::attach_notes(body)?;
            }
        }
        let started = web_time::Instant::now();
        if print {
            for row in &mut *body {
                drawings.collect(row);
            }
        }
        let mut batch = match plan {
            Some(p) => p.finish(head, body),
            None => paginate(head, body, layout, top)?,
        };
        if !region.tail.is_empty() {
            append_references(&mut batch, &region.tail, layout, top)?;
        }
        let offset = if region.fresh_page {
            pages
        } else {
            pages.saturating_sub(1)
        };
        if let Some(art) = &region.art {
            // Keep artwork out of the flow height, but first in reading and paint order.
            placed.push(Placement {
                page: offset + 1,
                col: 0,
                measure: layout.width,
                x: 0.,
                y: 0.,
                line: art,
            });
            if batch.is_empty() {
                pages = offset + 1;
                measures.push(region.settings);
                continue;
            }
        }
        for item in &mut batch {
            item.page += offset;
        }
        pages = batch.last().ok_or("empty page region")?.page;
        continuation.finish(layout, &mut placed, &mut batch);
        measures.resize(pages, region.settings);
        containers::expand(batch, &mut placed);
        paginated += started.elapsed();
    }
    if active_language != paper.language.as_deref() {
        fonts.set_language(paper.language.as_deref())?;
    }
    if flow.citation != refs.occurrences.len() {
        return Err("unplaced citation occurrence".into());
    }
    // Only the interactive path needs to retain the composition caches.
    // Release one-shot scratch data before allocating the final pages.
    if cache.is_none() {
        fonts.clear_words();
    }
    reflow.next.stats.math_hits = equations.stats().hits - before.hits;
    reflow.next.stats.math_misses = equations.stats().misses - before.misses;
    // A typed export can move the original face out of the formula cache.
    // Interactive SVG revisions keep their engine for the next edit.
    let print_math = if print {
        Some(equations.into_font())
    } else {
        reflow.next.math = paragraphs.is_some().then_some(equations);
        None
    };
    reflow.next.stats.composition = composing.elapsed() - paginated;
    let paginating = web_time::Instant::now();
    let occurrences = flow.occurrences;
    // Preserve indices into the original block list. The page-local filter
    // below excludes unpainted directives such as page breaks.
    let mut order: std::collections::HashMap<_, _> = blocks
        .iter()
        .enumerate()
        .map(|(i, b)| (b.id.as_str(), i))
        .collect();
    let pages = placed.last().ok_or("no content")?.page;
    let numbered;
    if blocks
        .iter()
        .any(|b| b.kind == "index" || b.outline_level.is_some())
    {
        numbered = book::resolve(
            &mut fonts,
            &placed,
            &measures,
            layout.theme,
            paper.language.as_deref(),
            paper.link_color,
            layout.grid,
        )?;
        for (at, row) in &numbered {
            placed[*at].line = row;
        }
    }
    // Reuse repeated notes and tabs once per distinct sheet. A shorter page
    // can change the wrapping or vertical position of the same content.
    let mut furniture = margins::Furniture::default();
    if paper.side_note.is_some() || paper.tab.is_some() {
        for settings in &measures {
            let layout = settings.layout;
            if let std::collections::btree_map::Entry::Vacant(slot) =
                furniture.entry(margins::sheet_key(layout))
            {
                slot.insert(margin_content(
                    &mut fonts,
                    layout,
                    paper.side_note.as_deref(),
                    paper.tab,
                )?);
            }
        }
    }
    margins.place(&mut placed, &measures, &furniture)?;
    for (index, settings) in measures.iter().enumerate() {
        if let Some(rows) = furniture.get(&margins::sheet_key(settings.layout)) {
            for (line, x, y) in rows {
                let next = order.len();
                order.entry(line.id.as_str()).or_insert(next);
                placed.push(Placement {
                    page: index + 1,
                    col: 0,
                    measure: 0.,
                    x: *x,
                    y: *y,
                    line,
                });
            }
        }
    }
    let mut starts = BTreeMap::new();
    // Margin rows follow the body, so a page need not be contiguous.
    // Bucket once rather than rescanning the document for each SVG.
    let mut page_rows = vec![Vec::new(); pages];
    for r in &placed {
        page_rows[r.page - 1].push(r);
        starts.entry(r.line.id.as_str()).or_insert(r.page);
    }
    let headwords = if paper.headwords {
        headword_ranges(blocks, &starts)
    } else {
        BTreeMap::new()
    };
    reflow.next.stats.pagination = paginating.elapsed() + paginated;
    let writing = web_time::Instant::now();
    if let Some(report) = report.as_deref_mut() {
        report.page_count = pages;
    }
    let mut output = Vec::with_capacity(match target {
        Output::Check | Output::Print | Output::PrintPage(_) => 0,
        Output::Preview(_) => 1,
        _ => pages,
    });
    let context = PageContext {
        pages,
        style: paper.style.trim(),
        language: paper.language.as_deref().unwrap_or("en"),
        order: &order,
        starts: &starts,
        occurrences: &occurrences,
        entries: &refs.entries,
    };
    let mut seen = BTreeSet::new();
    for (index, rows) in page_rows.into_iter().enumerate() {
        let page = index + 1;
        let emit_svg = emit_svg && !matches!(target, Output::Preview(n) if page != n);
        let print = print && !matches!(target, Output::PrintPage(n) if page != n);
        let settings = measures[index];
        let layout = settings.layout;
        let wide = layout.width - 2. * layout.margin;
        let full_bleed = rows.first().is_some_and(|r| r.line.full_bleed);
        let (svg, mut fixed) = page_furniture(
            &mut fonts,
            settings,
            page,
            pages,
            paper,
            headwords.get(&page).copied(),
            full_bleed,
        )?;
        if let Some(report) = report.as_deref_mut() {
            for r in &rows {
                let l = r.line;
                let available = if r.col == 0 && !l.full_bleed {
                    wide
                } else {
                    r.measure
                };
                if let Some(warning) = r.warning(layout, available) {
                    report.warnings.push(warning);
                }
                // The SVG writer resolves these while replacing its link placeholders.
                // Other targets must still reject unresolved internal destinations.
                if !emit_svg {
                    for key in &l.links {
                        if !starts.contains_key(key.as_str()) {
                            return Err(format!("broken link {key}").into());
                        }
                    }
                }
                if print {
                    let id = l.id.as_str();
                    let mut bounds = r.bounds();
                    bounds.x = notum_page::precision::<4>(bounds.x);
                    bounds.y = notum_page::precision::<4>(bounds.y);
                    fixed.push(Placed {
                        id: Some(id.to_owned()),
                        role: l.kind.clone(),
                        language: l.language.clone(),
                        label: l.alt.as_ref().unwrap_or(&l.text).clone(),
                        anchor: seen.insert(id),
                        bounds,
                        source: order
                            .get(id)
                            .and_then(|&i| blocks.get(i))
                            .map(|b| b.span.clone()),
                        ink: drawings.take(l)?,
                    });
                }
            }
            if print {
                report.pages.push(FixedPage {
                    project_fonts: resources.fonts.identity().map(str::to_owned),
                    font: paper.font.clone(),
                    math_font: paper.math_font.clone(),
                    width: layout.width,
                    height: layout.height,
                    language: paper.language.clone().unwrap_or_else(|| "en".into()),
                    lines: fixed,
                });
            }
        }
        if !emit_svg {
            continue;
        }
        let fragments: Vec<_> = rows
            .iter()
            .map(|r| notum_page::Fragment {
                id: &r.line.id,
                role: &r.line.kind,
                text: &r.line.text,
                bounds: r.bounds(),
                column: r.col as usize,
                svg: &r.line.svg,
                links: &r.line.links,
            })
            .collect();
        let mut metadata = context.metadata(page, &fragments);
        if let Some(identity) = resources.fonts.identity() {
            metadata["project_fonts"] = serde_json::json!(identity);
        }
        if !paper.font.is_empty() {
            metadata["font"] = serde_json::json!(paper.font);
        }
        if !paper.math_font.is_empty() {
            metadata["math_font"] = serde_json::json!(paper.math_font);
        }
        // GPUI enables serde_json's preserve_order in combined builds. Keep
        // cache inputs and exported SVG identical to a standalone CLI build.
        metadata.sort_all_objects();
        let model = notum_page::Page {
            number: page,
            width: layout.width,
            height: layout.height,
            footer: svg,
            fragments,
            metadata,
        };
        output.push(publish(model, &fonts, &starts, &rows)?);
    }
    if matches!(target, Output::Preview(n) | Output::PrintPage(n) if n == 0 || n > pages) {
        return Err(format!("choose a page from 1 to {pages}").into());
    }
    if let Some((source, map)) = mapping {
        *map = source::locations(
            source,
            blocks,
            &placed,
            &measures,
            match &paper.sources {
                Some(Sources::Inline(raw)) => Some(raw.as_str()),
                _ => None,
            },
        );
    }
    reflow.next.stats.svg = writing.elapsed();
    let next = fonts.into_cache();
    if let (Some(report), Some(math)) = (report, print_math) {
        report.faces = data;
        report.faces.push(math);
    }
    if let Some(cache) = cache {
        *cache = next;
    }
    let next = reflow.next;
    if let Some(paragraphs) = paragraphs {
        *paragraphs = next;
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(id: &str, kind: &str, height: f64) -> Row {
        row(id, kind, id, 10., height, String::new())
    }

    #[test]
    fn bounds_warn_for_clipping_and_overflow_but_allow_optical_margins() {
        let layout = Layout::test_page(false);
        let mut row = line("result", "p", 12.);
        row.w = layout.column_width() + 1.;
        row.line = 27;
        let check = |line: &Row, x| {
            Placement {
                page: 3,
                col: 1,
                measure: layout.column_width(),
                x,
                y: layout.margin,
                line,
            }
            .warning(layout, layout.column_width())
        };
        let warning = check(&row, layout.margin).unwrap();
        assert!(warning.contains("line 27: result on page 3") && warning.contains("1.00 pt"));
        row.protrusion = 1.;
        assert!(check(&row, layout.margin).is_none());
        assert!(
            check(&row, layout.width - 10.)
                .unwrap()
                .contains("outside the page")
        );
    }

    #[test]
    fn deferred_figure_leaves_the_next_section_in_place() {
        let mut rows = [
            line("a", "p", 80.),
            line("chart", "figure", 50.),
            line("b", "p", 10.),
            line("c", "section", 10.),
        ];
        defer_figure(&mut rows, 100.);
        assert_eq!(rows.map(|r| r.id), ["a", "b", "chart", "c"]);
    }

    #[test]
    fn balanced_split_respects_heading_and_caption_groups() {
        let mut rows = [
            line("intro", "p", 30.),
            line("head", "section", 10.),
            line("first", "p", 10.),
            line("chart", "figure", 30.),
        ];
        rows[1].keep = true;
        let p = paginate(
            &[],
            &mut rows,
            Layout::test_page(false),
            Layout::test_page(false).margin,
        )
        .unwrap();
        assert_eq!(p[1].col, p[2].col);
        assert_ne!(p[0].col, p[3].col);
        assert_eq!(p.len(), 4);
    }

    #[test]
    fn reject_oversized_figure_instead_of_looping() {
        let mut rows = [line("huge", "figure", 297. * MM)];
        assert!(
            paginate(
                &[],
                &mut rows,
                Layout::test_page(false),
                Layout::test_page(false).margin
            )
            .is_err()
        );
    }
}
