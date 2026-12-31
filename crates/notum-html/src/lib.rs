//! Standalone semantic articles in source order. References and emphasis use
//! typed runs. Arithmetic is emitted as native MathML. Figures are embedded
//! only after project path and image validation by notum-assets.
#![forbid(unsafe_code)]

use notum_citations::{Occurrence, StyledRun};
use notum_parser::{Block, InlineKind, NodeId, Paper, ParsedPaper, Table, TextFace};
use std::{collections::BTreeMap, fmt::Write, path::Path};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

use notum_page::escape as esc;
mod code;

fn styled(out: &mut String, run: &StyledRun) {
    let tags = [
        (run.italic, "<em>", "</em>"),
        (run.bold, "<strong>", "</strong>"),
        (run.small_caps, "<span class=\"caps\">", "</span>"),
        (run.underline, "<u>", "</u>"),
        (run.superscript, "<sup>", "</sup>"),
        (run.subscript, "<sub>", "</sub>"),
    ];
    for (enabled, open, _) in tags {
        if enabled {
            out.push_str(open);
        }
    }
    out.push_str(&esc(&run.text));
    for (enabled, _, close) in tags.into_iter().rev() {
        if enabled {
            out.push_str(close);
        }
    }
}

fn citation(out: &mut String, cite: &Occurrence) -> Result<()> {
    for group in cite.runs.chunk_by(|a, b| a.entry == b.entry) {
        let key = group[0].entry;
        if let Some(i) = key {
            let target = cite.targets.get(i).ok_or("invalid citation item")?;
            write!(
                out,
                r##"<a role="doc-biblioref" href="#bib-{}">"##,
                esc(&target.key)
            )?;
        }
        for run in group {
            styled(out, run);
        }
        if key.is_some() {
            out.push_str("</a>");
        }
    }
    Ok(())
}

fn prose(out: &mut String, b: &Block, cites: &BTreeMap<NodeId, &Occurrence>) -> Result<()> {
    match b.kind.as_str() {
        "theorem" => write!(out, "<strong>{}</strong> ", esc(b.prefix.trim_end()))?,
        "proof" => write!(out, "<em>{}</em> ", esc(b.prefix.trim_end()))?,
        _ if b.item.is_none() => out.push_str(&esc(&b.prefix)),
        _ => {}
    }
    let mut bold = false;
    let mut italic = false;
    for run in &b.inlines {
        let next = run.format;
        if italic && (!next.italic || bold != next.bold) {
            out.push_str("</em>");
        }
        if bold && !next.bold {
            out.push_str("</strong>");
        }
        if !bold && next.bold {
            out.push_str("<strong>");
        }
        if next.italic && (!italic || bold != next.bold) {
            out.push_str("<em>");
        }
        bold = next.bold;
        italic = next.italic;
        match &run.kind {
            InlineKind::Text(t) => out.push_str(&esc(t)),
            InlineKind::Literal(t) => write!(out, "<code>{}</code>", esc(t))?,
            InlineKind::Emphasis(t) => write!(out, "<em>{}</em>", esc(t))?,
            InlineKind::Strong(t) => write!(out, "<strong>{}</strong>", esc(t))?,
            InlineKind::External { url, label } => {
                if !notum_parser::valid_https(url) {
                    return Err("invalid external link".into());
                }
                write!(out, r#"<a href="{}">{}</a>"#, esc(url), esc(label))?
            }
            InlineKind::Reference { target, label, .. } => {
                write!(out, r##"<a href="#{}">{}</a>"##, esc(target), esc(label))?
            }
            InlineKind::Math(i) => out.push_str(b.math.get(*i).ok_or("missing inline equation")?),
            InlineKind::Footnote(n) => write!(
                out,
                r##"<sup><a id="mark!footnote-{n}" role="doc-noteref" href="#footnote-{n}" aria-label="Footnote {n}">{n}</a></sup>"##
            )?,
            InlineKind::Citation(_) => citation(
                out,
                cites.get(&run.id).ok_or("missing citation occurrence")?,
            )?,
        }
    }
    if italic {
        out.push_str("</em>");
    }
    if bold {
        out.push_str("</strong>");
    }
    Ok(())
}

fn table(
    out: &mut String,
    b: &Block,
    table: &Table,
    classic: bool,
    cites: &BTreeMap<NodeId, &Occurrence>,
) -> Result<()> {
    use notum_parser::{ColumnWidth, TableRules};
    let id = esc(&b.id);
    let fixed = table.widths.iter().any(|w| *w != ColumnWidth::Auto);
    let mut container = "";
    let mut cols = String::new();
    let mut layout = String::new();
    if fixed {
        let mut pt = 0.;
        let mut pct = 0.;
        cols.push_str("<colgroup>");
        for width in &table.widths {
            match width {
                ColumnWidth::Auto => cols.push_str("<col/>"),
                ColumnWidth::Share {
                    percent,
                    subtract_pt,
                } => {
                    // Browsers can discard a mixed percentage/length calc on a
                    // table column. Resolve it against the scroll wrapper first.
                    container = r#" style="container-type:inline-size""#;
                    write!(
                        cols,
                        r#"<col style="width:calc({percent}cqi - {subtract_pt}pt)"/>"#
                    )?;
                }
                ColumnWidth::Percent(n) => {
                    pct += n;
                    write!(cols, r#"<col style="width:{n}%"/>"#)?;
                }
                ColumnWidth::Points(n) => {
                    pt += n;
                    write!(cols, r#"<col style="width:{n}pt"/>"#)?;
                }
            }
        }
        cols.push_str("</colgroup>");
        let w = if table
            .widths
            .iter()
            .any(|w| matches!(w, ColumnWidth::Auto | ColumnWidth::Share { .. }))
        {
            "100%".to_owned()
        } else {
            format!("calc({pct}% + {pt}pt)")
        };
        layout = format!(r#" style="table-layout:fixed;width:{w}""#);
    }
    let mut decimals = vec![0; table.align.len()];
    for (row, cells) in table.rows.iter().zip(&table.cells).skip(1) {
        for (text, cell) in row.iter().zip(cells) {
            if table.align[cell.column] == "decimal"
                && let Some((_, frac)) = cell.decimal(text)
            {
                decimals[cell.column] = decimals[cell.column].max(frac.len());
            }
        }
    }
    if table.caption.is_empty() {
        write!(
            out,
            r#"<div class="scroll"{container} tabindex="0"><table id="{id}"{layout}>{cols}<thead><tr>"#
        )?;
    } else {
        write!(
            out,
            r#"<div class="scroll"{container} tabindex="0" role="region" aria-labelledby="caption!{id}"><table id="{id}"{layout}><caption id="caption!{id}">"#
        )?;
        if b.inlines.is_empty() {
            out.push_str(&esc(&b.text));
        } else {
            prose(out, b, cites)?;
        }
        write!(out, "</caption>{cols}<thead><tr>")?;
    }
    use notum_parser::CellRun;
    let mut owners = vec![0; table.align.len()];
    for (i, (row, cells)) in table.rows.iter().zip(&table.cells).enumerate() {
        if i == 1 {
            out.push_str("</thead><tbody>");
        }
        if i != 0 {
            out.push_str("<tr>");
        }
        for (text, cell) in row.iter().zip(cells) {
            let col = cell.column;
            let range = col..col + cell.columns;
            if i == 0 {
                owners[range].fill(col);
                write!(out, r#"<th id="column!{id}!{col}" scope="col""#)?;
            } else {
                let mut ids = owners[range].to_vec();
                ids.dedup();
                let headers = ids
                    .iter()
                    .map(|k| format!("column!{id}!{k}"))
                    .collect::<Vec<_>>()
                    .join(" ");
                write!(out, r#"<td headers="{headers}""#)?;
            }
            if cell.columns > 1 {
                write!(out, r#" colspan="{}""#, cell.columns)?;
            }
            if cell.rows > 1 {
                write!(out, r#" rowspan="{}""#, cell.rows)?;
            }
            let mut style = String::new();
            if fixed {
                style.push_str("white-space:normal;overflow-wrap:anywhere;");
            }
            if let Some(p) = table.padding_pt {
                write!(style, "padding:{p}pt;")?;
            }
            match table.rules {
                TableRules::Grid if classic => style.push_str("border:0.4pt solid #000000;"),
                TableRules::Grid => style.push_str("border:0.4pt solid #006e6b;"),
                TableRules::None => style.push_str("border:none;"),
                TableRules::Header if i > 0 => style.push_str("border:none;"),
                _ => {}
            }
            let face = if i == 0 {
                table.header_face
            } else {
                table.cell_face
            };
            style.push_str(match face {
                Some(TextFace::Bold) => "font-weight:bold;",
                Some(TextFace::Italic) => "font-weight:normal;font-style:italic;",
                Some(TextFace::Regular) => "font-style:normal;font-weight:normal;",
                None => "",
            });
            let color = if i == 0 {
                table.header_color
            } else {
                table.cell_color
            };
            if let Some(color) = color {
                write!(style, "color:{color};")?;
            }
            if i == 0
                && let Some(fill) = table.header_fill
            {
                write!(style, "background:{fill};")?;
            } else if i == 0 && table.shaded_header {
                style.push_str(if classic {
                    "background:#e6e6e6;"
                } else {
                    "background:#d9eeec;"
                });
            } else if i > 0 && i % 2 == 0 && table.stripe {
                style.push_str(if classic {
                    "background:#f5f5f5;"
                } else {
                    "background:#edf6f5;"
                });
            }
            if table.align[col] == "decimal" {
                style.push_str("text-align:right;");
                if i > 0
                    && let Some((_, frac)) = cell.decimal(text)
                {
                    let missing = decimals[col] - frac.len();
                    if missing > 0 {
                        let padding = table.padding_pt.map_or_else(
                            || if classic { ".3rem" } else { ".6rem" }.to_string(),
                            |p| format!("{p}pt"),
                        );
                        let gap = if frac.is_empty() {
                            format!("{}ch + .25em", missing - 1)
                        } else {
                            format!("{missing}ch")
                        };
                        write!(style, "padding-right:calc({padding} + {gap});")?;
                    }
                }
            }
            if !style.is_empty() {
                write!(out, r#" style="{style}""#)?;
            }
            write!(out, r#" class="{}">"#, esc(&table.align[col]))?;
            if cell.runs.is_empty() {
                out.push_str(&esc(text));
            }
            for run in &cell.runs {
                match run {
                    CellRun::Text(s) => out.push_str(&esc(s)),
                    CellRun::Strong(s) => write!(out, "<strong>{}</strong>", esc(s))?,
                    CellRun::Emphasis(s) => write!(out, "<em>{}</em>", esc(s))?,
                    CellRun::Math(xml) => out.push_str(xml),
                }
            }
            out.push_str(if i == 0 { "</th>" } else { "</td>" });
        }
        out.push_str("</tr>");
    }
    out.push_str("</tbody></table></div>");
    Ok(())
}

fn plain(b: &Block) -> String {
    let mut text = b.prefix.clone();
    for i in &b.inlines {
        match &i.kind {
            InlineKind::Text(t) | InlineKind::Emphasis(t) | InlineKind::Strong(t) => {
                text.push_str(t)
            }
            InlineKind::Literal(label)
            | InlineKind::Reference { label, .. }
            | InlineKind::External { label, .. } => text.push_str(label),
            _ => {}
        }
    }
    text
}

/// Export a freshly parsed manuscript to a self-contained HTML string.
/// `assets` is the manuscript directory. No network or output files are used.
/// Keep compiler-generated MathML intact when passing parsed articles here.
pub fn export(parsed: &ParsedPaper, assets: &Path) -> Result<String> {
    let resources = notum_layout::Resources::load(&parsed.paper, assets)?;
    article(&parsed.paper, &resources)
}

/// Borrow the same logical revision and citation mappings used by fixed pages.
pub fn export_prepared(prepared: &notum_layout::Prepared) -> Result<String> {
    let (paper, resources) = prepared.article();
    article(paper, resources)
}

fn typography(p: &Paper, resources: &notum_layout::Resources) -> Result<String> {
    let dir = std::env::var_os("NOTUM_FONT_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_default();
    let mut css = String::new();
    if p.template == "slides" {
        css.push_str("article li{font-size:18pt;line-height:25pt}article table,article figcaption,article caption{font-size:14pt}");
    }
    if let Some(color) = p.background {
        write!(css, ":root{{background:{color}}}")?;
    }
    if let Some(ink) = p.link_color {
        write!(css, "article a{{color:{ink}}}")?;
    }
    if p.blocks.iter().any(|b| b.code.is_some()) {
        css.push_str(code::CSS);
    }
    let mut embed = |name: &str, style: &str, bytes: &[u8]| -> Result<()> {
        write!(
            css,
            "@font-face{{font-family:{name};{style}src:url(data:font/otf;base64,"
        )?;
        notum_base64::encode_into(bytes, &mut css);
        css.push_str(")}");
        Ok(())
    };
    if !p.font.is_empty() {
        let bytes = resources.fonts.text(&dir, &p.font)?;
        for (data, style) in bytes
            .iter()
            .zip(["", "font-weight:bold;", "font-style:italic;"])
        {
            embed("NotumText", style, data)?;
        }
    }
    if !p.math_font.is_empty() {
        embed("NotumMath", "", &resources.fonts.math(&dir, &p.math_font)?)?;
        css.push_str("math{font-family:NotumMath,math}");
    }
    if !p.font.is_empty() {
        css.push_str("article{font-family:NotumText,serif}")
    }
    Ok(css)
}

fn article(p: &Paper, resources: &notum_layout::Resources) -> Result<String> {
    let classic = p.is_book();
    let references = &resources.references;
    let cites: BTreeMap<_, _> = references.occurrences.iter().map(|c| (c.id, c)).collect();
    let title = p
        .blocks
        .iter()
        .find(|b| b.kind == "title")
        .map(plain)
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "Notum article".into());
    let numbering = if p
        .blocks
        .iter()
        .any(|b| b.item.as_ref().is_some_and(|i| i.ordered && i.depth > 0))
    {
        r#"ol.items ol.items > li::marker{content:counters(list-item, ".") ". "}
"#
    } else {
        ""
    };
    let css = typography(p, resources)?;
    let font_policy = if p.font.is_empty() && p.math_font.is_empty() {
        ""
    } else {
        " font-src data:;"
    };
    let mut out = format!(
        r##"<!DOCTYPE html>
<html lang="{}"><head><meta charset="utf-8"/><meta name="viewport" content="width=device-width, initial-scale=1"/>
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:;{font_policy} style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'"/>
<title>{}</title><style>{}{numbering}{css}</style></head>
<body><a class="skip" href="#notum!main">Skip to article</a><main id="notum!main" tabindex="-1"><article>
"##,
        esc(p.language.as_deref().unwrap_or("en")),
        esc(&title),
        if classic {
            include_str!("book.css")
        } else {
            include_str!("article.css")
        }
    );
    if let Some(tab) = p.tab {
        write!(out, r#"<span class="tab">{tab}</span>"#)?;
    }
    if let Some(note) = &p.side_note {
        write!(out, r#"<aside class="sidenote">{}</aside>"#, esc(note))?;
    }
    let mut figure_fonts = None;
    let mut sheet = p.opening_geometry();
    let mut in_book = false;
    let mut on_art = false;
    let mut list_tags = Vec::new();
    for (index, b) in p.blocks.iter().enumerate() {
        if let Some(next) = b.page_change.as_ref().and_then(|change| change.geometry) {
            sheet = next;
        }
        if b.kind == "pagebreak" || b.bleed.is_some() {
            on_art = b.bleed.is_some();
        }
        let id = esc(&b.id);
        if let Some(c) = &b.container {
            if index == c.first {
                if c.panel {
                    write!(
                        out,
                        r#"<figure class="notum-panel" id="{}">"#,
                        esc(&p.blocks[c.end - 1].id)
                    )?;
                }
                let tracks = c
                    .widths
                    .iter()
                    .enumerate()
                    .flat_map(|(i, w)| {
                        let n = c.tracks[i];
                        std::iter::repeat_n(
                            format!("minmax(0,{}fr)", w / f64::from(n)),
                            usize::from(n),
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                write!(
                    out,
                    r#"<div class="notum-row" style="grid-template-columns:{tracks};gap:{}mm">"#,
                    c.gap_mm
                )?;
            }
            if let Some(column) = c.column
                && (index == c.first
                    || p.blocks[index - 1]
                        .container
                        .as_ref()
                        .and_then(|b| b.column)
                        != Some(column))
            {
                if c.tracks[column] > 1 {
                    write!(
                        out,
                        r#"<div class="notum-box" style="grid-column:span {}">"#,
                        c.tracks[column]
                    )?;
                } else {
                    out.push_str(r#"<div class="notum-box">"#);
                }
                if c.panel && b.kind != "figure" {
                    let caption = p.blocks[index..c.end]
                        .iter()
                        .find(|child| child.kind == "subcaption")
                        .ok_or("missing subcaption")?;
                    write!(out, r#"<figure id="{}">"#, esc(&caption.id))?;
                }
            }
        }
        match b.kind.as_str() {
            "panel" | "subcaption" => {
                out.push_str("<figcaption>");
                prose(&mut out, b, &cites)?;
                out.push_str("</figcaption></figure>");
            }

            "columnbreak" => {}
            "pagebreak" => out.push_str(r#"<hr class="pagebreak"/>"#),
            "ordered-item" | "unordered-item" => {
                let item = b.item.as_ref().ok_or("missing list metadata")?;
                let tag = if item.ordered { "ol" } else { "ul" };
                if item.index == 1 {
                    list_tags.push(tag);
                    write!(out, r#"<{tag} class="items""#)?;
                    if item.ordered && item.start != 1 {
                        write!(out, r#" start="{}""#, item.start)?;
                    }
                    out.push('>');
                }
                write!(out, r#"<li id="{id}">"#)?;
                prose(&mut out, b, &cites)?;
                let next = p
                    .blocks
                    .get(index + 1)
                    .and_then(|b| b.item.as_ref())
                    .filter(|next| next.group == item.group);
                // The next child opens its list inside this still-open <li>.
                if next.is_none_or(|next| next.depth <= item.depth) {
                    out.push_str("</li>");
                    let keep = next.map_or(0, |n| usize::from(n.depth) + usize::from(n.index != 1));
                    while list_tags.len() > keep {
                        let tag = list_tags.pop().unwrap();
                        write!(out, "</{tag}>")?;
                        if list_tags.len() > keep || next.is_some_and(|n| n.index != 1) {
                            out.push_str("</li>");
                        }
                    }
                }
            }
            "code" => match b.code {
                None => write!(out, r#"<pre id="{id}"><code>{}</code></pre>"#, esc(&b.text))?,
                Some(style) => code::listing(&mut out, b, style)?,
            },
            "index" => write!(
                out,
                r#"<section role="doc-index" aria-labelledby="{id}"><h2 id="{id}">Index</h2><ul>"#
            )?,
            "index-entry" => {
                write!(out, r#"<li id="{id}">"#)?;
                prose(&mut out, b, &cites)?;
                out.push_str("</li>");
                if p.blocks
                    .get(index + 1)
                    .is_none_or(|b| b.kind != "index-entry")
                {
                    out.push_str("</ul></section>");
                }
            }
            "title" | "chapter" | "appendix" | "section" | "subsection" | "subsubsection"
            | "theorem" | "proof" | "p" | "abstract" | "byline" => {
                let tag = match b.kind.as_str() {
                    "title" => "h1",
                    "chapter" | "appendix" => {
                        in_book = true;
                        "h2"
                    }
                    "section" if in_book => "h3",
                    "subsection" if in_book => "h4",
                    "subsubsection" if in_book => "h5",
                    "section" => "h2",
                    "subsection" => "h3",
                    "subsubsection" => "h4",
                    _ => "p",
                };
                write!(out, r#"<{tag} id="{id}" class="{}""#, esc(&b.kind))?;
                if let Some(lang) = &b.language {
                    write!(out, r#" lang="{}" dir="auto""#, esc(lang))?;
                }
                let face = b.face.or_else(|| {
                    if !classic {
                        return None;
                    }
                    match b.kind.as_str() {
                        "p" => Some(p.face),
                        "byline" => Some(p.byline_face),
                        _ => None,
                    }
                    .filter(|f| *f != TextFace::Regular)
                });
                if b.text_align.is_some()
                    || b.inset_pt.is_some()
                    || b.size_pt.is_some()
                    || b.leading_pt.is_some()
                    || face.is_some()
                    || b.color.is_some()
                    || b.space_after_pt.is_some()
                    || b.keep_next
                    || b.widows.is_some()
                    || b.orphans.is_some()
                {
                    out.push_str(" style=\"");
                    if let Some(align) = b.text_align {
                        let name = match align {
                            notum_parser::TextAlign::Left => "left",
                            notum_parser::TextAlign::Center => "center",
                            notum_parser::TextAlign::Right => "right",
                        };
                        write!(out, "text-align:{name};text-indent:0;")?;
                    }
                    if let Some(inset) = b.inset_pt {
                        write!(out, "margin-inline:min({inset}pt,10%);")?;
                    }
                    if let Some(size) = b.size_pt {
                        write!(out, "font-size:{size}pt;")?;
                        if b.leading_pt.is_none() {
                            out.push_str(if classic {
                                "line-height:1.2;"
                            } else {
                                "line-height:1.26;"
                            });
                        }
                    }
                    // Text reflows below the drawing. Use the reader’s ink and
                    // natural spacing without the offsets for type over artwork.
                    if !on_art && let Some(leading) = b.leading_pt {
                        write!(out, "line-height:{leading}pt;")?;
                    }
                    if !on_art && let Some(color) = b.color {
                        write!(out, "color:{color};")?;
                    }
                    if !on_art && let Some(space) = b.space_after_pt {
                        write!(out, "margin-bottom:{space}pt;")?;
                    }
                    if b.keep_next {
                        out.push_str("break-after:avoid;");
                    }
                    if let Some(limit) = b.widows {
                        write!(out, "widows:{limit};")?;
                    }
                    if let Some(limit) = b.orphans {
                        write!(out, "orphans:{limit};")?;
                    }
                    out.push_str(match face {
                        Some(TextFace::Bold) => "font-weight:bold",
                        Some(TextFace::Italic) if tag.starts_with('h') => {
                            "font-weight:normal;font-style:italic"
                        }
                        Some(TextFace::Italic) => "font-style:italic",
                        Some(TextFace::Regular) => "font-style:normal;font-weight:normal",
                        None => "",
                    });
                    out.push('"');
                }
                out.push('>');
                prose(&mut out, b, &cites)?;
                if let Some(note) = p
                    .blocks
                    .get(index + 1)
                    .filter(|n| n.kind == "footnote" && !n.inline_note)
                {
                    write!(
                        out,
                        r##"<sup><a id="mark!{}" role="doc-noteref" href="#{}" aria-label="Footnote {}">{}</a></sup>"##,
                        esc(&note.id),
                        esc(&note.id),
                        esc(&note.note),
                        esc(&note.note)
                    )?;
                }
                write!(out, "</{tag}>")?;
            }
            "margin" => {
                write!(out, r#"<aside class="margin" id="{id}"><p>"#)?;
                prose(&mut out, b, &cites)?;
                out.push_str("</p></aside>");
            }
            "footnote" => {
                write!(
                    out,
                    r#"<aside role="doc-footnote" id="{id}"><p><sup>{}</sup> "#,
                    esc(&b.note)
                )?;
                prose(&mut out, b, &cites)?;
                write!(
                    out,
                    r##" <a href="#mark!{id}" role="doc-backlink">Back to text</a></p></aside>"##
                )?;
            }
            "figure" if b.graph.is_some() || b.artwork.is_some() => {
                let fonts = match &figure_fonts {
                    Some(f) => f,
                    None => figure_fonts.insert(notum_layout::FigureFonts::for_project(
                        &p.font,
                        &p.math_font,
                        &resources.fonts,
                    )?),
                };
                let alt = b.alt.clone().unwrap_or_else(|| plain(b));
                write!(
                    out,
                    r#"<figure id="{id}">{}"#,
                    fonts.html_prepared_on(b, resources, &alt, p, sheet)?
                )?;
                if b.bleed.is_none() {
                    out.push_str("<figcaption>");
                    prose(&mut out, b, &cites)?;
                    out.push_str("</figcaption>");
                }
                out.push_str("</figure>");
            }
            "figure" if b.chart.is_some() => {
                let spec = b.chart.as_ref().unwrap();
                let w = 464. * spec.width;
                let h = spec.height_mm * 72. / 25.4;
                let chart = resources.tables.render(spec, w, h)?;
                let alt = b.alt.clone().unwrap_or_else(|| plain(b));
                write!(
                    out,
                    r#"<figure id="{id}"><svg xmlns="http://www.w3.org/2000/svg" role="img" aria-label="{}" viewBox="0 0 {w} {h}" style="width:{}%{}">{}"#,
                    esc(&alt),
                    spec.width * 100.,
                    graphic_style(b),
                    chart.svg
                )?;
                for label in chart.labels {
                    let anchor = if label.anchor == 0. {
                        "start"
                    } else if label.anchor == 1. {
                        "end"
                    } else {
                        "middle"
                    };
                    write!(
                        out,
                        r#"<text x="{}" y="{}" font-size="8" text-anchor="{anchor}">{}</text>"#,
                        label.x,
                        label.y,
                        esc(&label.text)
                    )?;
                }
                out.push_str("</svg><figcaption>");
                prose(&mut out, b, &cites)?;
                out.push_str("</figcaption><details><summary>Chart data</summary><table>");
                for (i, row) in chart.rows.iter().enumerate() {
                    let tag = if i == 0 { "th" } else { "td" };
                    out.push_str("<tr>");
                    for cell in row {
                        write!(out, "<{tag}>{}</{tag}>", esc(cell))?;
                    }
                    out.push_str("</tr>");
                }
                out.push_str("</table></details></figure>");
            }
            "figure" => {
                let (name, scale) = b.image.as_ref().ok_or("missing figure")?;
                let image = resources.image(name)?;
                let alt = b.alt.clone().unwrap_or_else(|| plain(b));
                write!(
                    out,
                    r#"<figure id="{id}"><img src="{}" alt="{}" style="width:{}%{}"/><figcaption>"#,
                    image.uri(),
                    esc(&alt),
                    scale * 100.,
                    graphic_style(b)
                )?;
                prose(&mut out, b, &cites)?;
                out.push_str("</figcaption></figure>");
            }
            "equation" => {
                let mut style = String::new();
                for (attr, v) in [
                    ("font-size", b.size_pt),
                    ("margin-top", b.space_before_pt),
                    ("margin-bottom", b.space_after_pt),
                ] {
                    if let Some(pt) = v {
                        write!(style, "{attr}:{pt}pt;")?;
                    }
                }
                if !style.is_empty() {
                    style = format!(r#" style="{style}padding:0""#);
                }
                let tag = b
                    .tag_size_pt
                    .map_or_else(String::new, |pt| format!(r#" style="font-size:{pt}pt""#));
                let math = b.text.replacen("<math ", r#"<math display="block" "#, 1);
                write!(
                    out,
                    r#"<div class="equation" id="{id}"{style}>{math}<span{tag}>{}</span></div>"#,
                    esc(&b.note)
                )?;
            }
            "table" => table(
                &mut out,
                b,
                b.table.as_ref().ok_or("missing table")?,
                classic,
                &cites,
            )?,
            "bibliography" => {
                write!(
                    out,
                    r#"<section role="doc-bibliography" aria-labelledby="{id}"><h2 id="{id}">References</h2><ol>"#
                )?;
                for (key, runs) in &references.styled_entries {
                    write!(out, r#"<li id="bib-{}">"#, esc(key))?;
                    for run in runs {
                        styled(&mut out, run);
                    }
                    out.push_str("</li>");
                }
                out.push_str("</ol></section>");
            }
            kind => return Err(format!("unknown block {kind}").into()),
        }
        if let Some(c) = &b.container
            && let Some(column) = c.column
            && (index + 1 == c.end
                || p.blocks[index + 1]
                    .container
                    .as_ref()
                    .and_then(|b| b.column)
                    != Some(column))
        {
            out.push_str("</div>");
            if column + 1 == c.widths.len() {
                out.push_str("</div>");
            }
        }
        out.push('\n');
    }
    out.push_str("</article></main></body></html>\n");
    Ok(out)
}

fn graphic_style(block: &Block) -> String {
    let mut style = match block.graphic_align {
        Some(1.) => ";display:block;margin-left:auto",
        Some(0.5) => ";display:block;margin-inline:auto",
        Some(_) => ";display:block;margin-right:auto",
        None => "",
    }
    .to_owned();
    if let Some(height) = block.max_height_pt {
        let position = match block.graphic_align {
            Some(1.) => "right",
            Some(0.5) => "center",
            _ => "left",
        };
        write!(
            style,
            ";max-height:{height}pt;object-fit:contain;object-position:{position}"
        )
        .unwrap();
    }
    style
}
