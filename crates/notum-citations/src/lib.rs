//! Resolve an article's citation clusters and bibliography before line breaking.
//! Callers supply the bibliography text and retain ownership of all source files.
#![forbid(unsafe_code)]
use hayagriva::{
    BibliographyDriver, BibliographyRequest, CitationItem, CitationRequest, ElemChild, ElemMeta,
    LocatorPayload, SpecificLocator,
    citationberg::{
        FontStyle, FontVariant, FontWeight, IndependentStyle, TextDecoration, VerticalAlign,
        taxonomy::Locator,
    },
    io::{BibLaTeXError, from_biblatex_str},
};
use notum_parser::{Block, CitationKey, NodeId, ParseError};
use serde::Serialize;

mod styles;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// CSL styles reduced to renderer-independent text runs. The optional entry
/// is the zero-based source key index within this occurrence, before sorting.
#[derive(Clone, Debug, Default)]
pub struct StyledRun {
    pub text: String,
    pub italic: bool,
    pub bold: bool,
    pub small_caps: bool,
    pub underline: bool,
    pub superscript: bool,
    pub subscript: bool,
    pub entry: Option<usize>,
}

#[derive(Debug)]
pub struct Occurrence {
    pub id: NodeId,
    pub targets: Vec<CitationKey>,
    /// Original CSL spelling, even when a collapsed numeric range is expanded
    /// in the linked runs to keep every interior work keyboard accessible.
    pub original_label: String,
    pub runs: Vec<StyledRun>,
}

fn collect(child: &ElemChild, entry: Option<usize>, out: &mut Vec<StyledRun>) {
    match child {
        ElemChild::Elem(e) => {
            let index = match e.meta {
                Some(ElemMeta::Entry(i)) => Some(i),
                _ => entry,
            };
            for c in &e.children.0 {
                collect(c, index, out);
            }
        }
        ElemChild::Text(t) | ElemChild::Link { text: t, .. } => {
            let f = t.formatting;
            out.push(StyledRun {
                text: t.text.clone(),
                italic: f.font_style == FontStyle::Italic,
                bold: f.font_weight == FontWeight::Bold,
                small_caps: f.font_variant == FontVariant::SmallCaps,
                underline: f.text_decoration == TextDecoration::Underline,
                superscript: f.vertical_align == VerticalAlign::Sup,
                subscript: f.vertical_align == VerticalAlign::Sub,
                entry,
            });
        }
        ElemChild::Markup(text) => out.push(StyledRun {
            text: text.clone(),
            entry,
            ..Default::default()
        }),
        ElemChild::Transparent { .. } => {}
    }
}

/// The labels, linked pieces and bibliography produced by one CSL run.
#[derive(Serialize, Default)]
pub struct References {
    #[serde(skip)]
    pub occurrences: Vec<Occurrence>,
    #[serde(skip)]
    pub styled_entries: Vec<(String, Vec<StyledRun>)>,
    /// One whitespace-normalized label per citation cluster in reading order.
    pub citations: Vec<String>,
    /// For each cluster, its pieces in display order. Each pair holds an index
    /// into the original cluster's keys and the text to link, including adjacent
    /// punctuation. A style may reorder items or collapse a range.
    #[serde(skip)]
    pub parts: Vec<Vec<(usize, String)>>,
    /// Cited works in bibliography order as (source key, formatted entry).
    pub entries: Vec<(String, String)>,
}

/// Format all citations together so numbering and disambiguation span the article.
///
/// Pass blocks in logical reading order, BibTeX or BibLaTeX text, and a bundled
/// style name. Notum-native accepts `ieee` and `apa`.
///
/// # Errors
///
/// Returns an error for invalid bibliography data, missing citation keys,
/// unavailable or dependent styles, or a style without a bibliography.
pub fn resolve(blocks: &[Block], bib: &str, style: &str) -> Result<References> {
    let lib = from_biblatex_str(bib).map_err(|errors| {
        errors
            .into_iter()
            .map(|error| {
                let (offset, reason) = match error {
                    BibLaTeXError::Parse(e) => (e.span.start, e.kind.to_string()),
                    BibLaTeXError::Type(e) => (e.span.start, e.kind.to_string()),
                };
                let Some(prefix) = bib.get(..offset) else {
                    return format!("bibliography: {reason}");
                };
                let line = 1 + prefix.bytes().filter(|&b| b == b'\n').count();
                let column = 1 + prefix
                    .rsplit('\n')
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .count();
                format!("bibliography line {line}, column {column}: {reason}")
            })
            .collect::<Vec<_>>()
            .join("\n")
    })?;
    let apa = style == "apa";
    let (mut style, locales) = styles::load(style)?;
    let sources: Vec<_> = blocks
        .iter()
        .flat_map(|b| b.cites.iter().map(move |c| (b, c)))
        .collect();
    let run =
        |style: &IndependentStyle, seed: &[&hayagriva::Entry]| -> Result<hayagriva::Rendered> {
            let mut driver = BibliographyDriver::new();
            for &entry in seed {
                driver.citation(CitationRequest::from_items(
                    vec![CitationItem::with_entry(entry)],
                    style,
                    locales,
                ));
            }
            for &(block, cite) in &sources {
                let mut items = Vec::new();
                for (i, legacy) in cite.keys.iter().enumerate() {
                    let target = cite.targets.get(i);
                    let key = target.map_or(legacy.as_str(), |t| t.key.as_str());
                    let Some(entry) = lib.get(key) else {
                        let message = format!("unknown citation {key}");
                        if let Some(t) = target {
                            return Err(ParseError {
                                message,
                                line: t.line,
                                column: t.column,
                                span: t.span.clone(),
                            }
                            .into());
                        }
                        return Err(match block.line {
                            Some(n) => format!("line {n}: {message}"),
                            None => format!("{}: {message}", block.id),
                        }
                        .into());
                    };
                    let mut item = CitationItem::with_entry(entry);
                    if let Some(p) = cite.page.as_deref() {
                        item.locator = Some(SpecificLocator(Locator::Page, LocatorPayload::Str(p)));
                    }
                    items.push(item);
                }
                driver.citation(CitationRequest::from_items(items, style, locales));
            }
            let mut result = driver.finish(BibliographyRequest {
                style,
                locale: None,
                locale_files: locales,
            });
            result.citations.drain(..seed.len());
            Ok(result)
        };
    let mut result = run(&style, &[])?;
    // Hayagriva assigns APA suffixes in encounter order. When authors and
    // years coincide, seed that order from CSL's sorted bibliography. These
    // requests never appear in the output or participate in IEEE numbering.
    let mut seed = Vec::new();
    if apa && let Some(list) = &result.bibliography {
        let mut seen = std::collections::HashSet::new();
        let mut ambiguous = false;
        for item in &list.items {
            let entry = lib.get(&item.key).ok_or("unknown bibliography key")?;
            if let (Some(authors), Some(date)) = (entry.authors(), entry.date_any()) {
                ambiguous |= !seen.insert((authors, date.year));
                seed.push(entry);
            }
        }
        if ambiguous {
            // Tied author/year pairs in one cluster need the same title
            // tiebreaker as their entries, regardless of source order.
            style.to_mut().citation.sort = style.bibliography.as_ref().and_then(|b| b.sort.clone());
            result = run(&style, &seed)?;
        } else {
            seed.clear();
        }
    }
    let originals = result
        .citations
        .iter()
        .map(|c| format!("{:#}", c.citation))
        .collect::<Vec<_>>();
    let collapsed = result.citations.iter().zip(&sources).any(|(c, (_, src))| {
        c.citation
            .0
            .iter()
            .filter(
                |v| matches!(v, ElemChild::Elem(e) if matches!(e.meta,Some(ElemMeta::Entry(_)))),
            )
            .count()
            < src.keys.len()
    });
    if collapsed && style.citation.collapse.is_some() {
        style.to_mut().citation.collapse = None;
        result = run(&style, &seed)?;
    }
    let mut occurrences = Vec::with_capacity(sources.len());
    // Preserve CSL's mapping back to the original items, even if it reordered
    // the cluster. Attach punctuation to its nearest linked item.
    let mut citations = Vec::with_capacity(sources.len());
    let mut parts = Vec::with_capacity(sources.len());
    for ((cite, (_, src)), original_label) in
        result.citations.into_iter().zip(sources).zip(originals)
    {
        let mut runs = Vec::new();
        for child in &cite.citation.0 {
            collect(child, None, &mut runs);
        }
        occurrences.push(Occurrence {
            id: src.occurrence,
            targets: src.targets.clone(),
            original_label,
            runs,
        });
        let label = format!("{:#}", cite.citation);
        citations.push(label.split_whitespace().collect::<Vec<_>>().join(" "));
        let mut prefix = String::new();
        let mut group: Vec<(usize, String)> = vec![];
        for child in cite.citation.0 {
            if let ElemChild::Elem(e) = &child
                && let Some(ElemMeta::Entry(i)) = e.meta
            {
                group.push((i, format!("{prefix}{child:#}")));
                prefix.clear();
            } else if let Some((_, s)) = group.last_mut() {
                s.push_str(&format!("{child:#}"));
            } else {
                prefix.push_str(&format!("{child:#}"));
            }
        }
        let mut seen = vec![false; src.keys.len()];
        for (index, _) in &group {
            *seen
                .get_mut(*index)
                .ok_or("unexpected citation item index")? = true;
        }
        if seen.contains(&false) {
            return Err("citation style did not identify every cited work".into());
        }
        parts.push(group);
    }
    let mut styled_entries = Vec::new();
    let entries = result
        .bibliography
        .ok_or("missing bibliography")?
        .items
        .into_iter()
        .map(|b| -> Result<_> {
            let content = format!("{:#}", b.content);
            // IEEE can print only the number and APA only the missing-date
            // placeholder when the input has no usable fields.
            if content.trim().is_empty() || (apa && content.trim() == "(n.d.).") {
                return Err(format!("bibliography: no printable information for {}", b.key).into());
            }
            let mut runs = Vec::new();
            if let Some(num) = &b.first_field {
                collect(num, None, &mut runs);
                runs.push(StyledRun {
                    text: " ".into(),
                    ..Default::default()
                });
            }
            for child in &b.content.0 {
                collect(child, None, &mut runs);
            }
            styled_entries.push((b.key.clone(), runs));
            let title = match b.first_field {
                Some(num) => format!("{num:#} {content}"),
                None => content,
            };
            Ok((b.key, title))
        })
        .collect::<Result<_>>()?;
    Ok(References {
        styled_entries,
        occurrences,
        citations,
        parts,
        entries,
    })
}
