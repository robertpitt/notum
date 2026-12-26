//! Relate unpositioned word indices to the current revision only after layout.
//! Two identical paragraphs can have different whitespace and source offsets.
use super::{Block, InlineKind, Placement, regions::Settings};
use std::{collections::HashMap, ops::Range};

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(target_family = "wasm", derive(serde::Serialize, serde::Deserialize))]
pub struct SourceLocation {
    /// Half-open byte range in the original UTF-8 input.
    pub span: Range<usize>,
    /// One-based page. Coordinates are fractions of the full page.
    pub page: usize,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

fn words(source: &str, b: &Block) -> Vec<Range<usize>> {
    let raw = |span: &Range<usize>| source.get(span.clone()).unwrap_or_default();
    if b.kind == "code" {
        let text = raw(&b.span);
        let after = text.find('{').map_or(0, |i| i + 1);
        let Some(offset) = text[after..].find(&b.text) else {
            return vec![];
        };
        let start = b.span.start + after + offset;
        return std::iter::once(start..start + b.text.len()).collect();
    }
    if b.kind == "table" {
        let text = raw(&b.span);
        let body = if text.starts_with('|') {
            text
        } else if let Some((_, body)) = text.split_once('{') {
            body
        } else {
            return vec![];
        };
        let bordered = body.trim_start().starts_with('|');
        let base = b.span.end - body.len();
        let mut offset = base;
        return body
            .trim_end_matches('}')
            .split_inclusive('\n')
            .filter_map(|line| {
                let start = offset;
                offset += line.len();
                let row = line.trim();
                let from = start + line.len() - line.trim_start().len();
                (!row.is_empty()).then_some(from..from + row.len())
            })
            .enumerate()
            .filter_map(|(i, span)| {
                (!(bordered && i == 1 && notum_parser::table_alignment_row(raw(&span))))
                    .then_some(span)
            })
            .collect();
    }
    if b.inlines.is_empty() || b.kind == "figure" {
        return vec![];
    }
    let generated = b.prefix.split_whitespace().count() + usize::from(b.kind == "footnote");
    let mut spans = vec![b.span.start..b.span.start; generated];
    if b.kind == "index-entry" {
        spans.extend(b.inlines.iter().filter_map(|run| match run.kind {
            InlineKind::Reference { .. } => Some(run.span.clone()),
            _ => None,
        }));
        return spans;
    }
    // Mirror whitespace in the word builder. Inline references and formulae
    // are indivisible, even when their source contains spaces.
    let mut open = false;
    let mut append = |range: Range<usize>, joined: bool| {
        if joined && let Some(last) = spans.last_mut() {
            last.end = range.end;
        } else {
            spans.push(range);
        }
    };
    for run in &b.inlines {
        match run.kind {
            InlineKind::Text(_) | InlineKind::Strong(_) | InlineKind::Emphasis(_) => {
                let mut at = run.span.start;
                for piece in raw(&run.span).split_inclusive(char::is_whitespace) {
                    let token = piece.trim_end();
                    if !token.is_empty() {
                        append(at..at + token.len(), open);
                    }
                    open = piece.len() == token.len();
                    at += piece.len();
                }
            }
            InlineKind::External { .. } | InlineKind::Literal(_) => {
                // Select the right row for a wrapped label. Attach the
                // command and any URL to the first visible word.
                let authored = raw(&run.span);
                let body = if let Some(label) =
                    authored.strip_prefix('[').and_then(|s| s.split_once("]("))
                {
                    label.0
                } else if let Some((_, body)) = authored.split_once('{') {
                    body
                } else {
                    authored.trim_matches('`')
                };
                let text = body.strip_suffix('}').unwrap_or(body).trim();
                let mut at = run.span.start
                    + (body.trim_start().as_ptr() as usize - authored.as_ptr() as usize);
                let text_end = at + text.len();
                for (i, piece) in text.split_inclusive(char::is_whitespace).enumerate() {
                    let token = piece.trim_end();
                    if !token.is_empty() {
                        let start = if i == 0 { run.span.start } else { at };
                        let end = at + token.len();
                        let end = if end == text_end { run.span.end } else { end };
                        append(start..end, i == 0 && open);
                    }
                    at += piece.len();
                }
                open = true;
            }
            InlineKind::Citation(i) => {
                for (idx, key) in b.cites[i].targets.iter().enumerate() {
                    append(key.span.clone(), idx == 0 && open);
                }
                open = true;
            }
            _ => {
                append(run.span.clone(), open);
                open = true;
            }
        }
    }
    spans
}

pub(super) fn locations(
    source: &str,
    blocks: &[Block],
    placed: &[Placement<'_>],
    measures: &[Settings],
    bibliography: Option<&str>,
) -> Vec<SourceLocation> {
    // A cited inline BibTeX record can be printed in a different order.
    // Link its definition to its resolved entry, never to its ordinal.
    let mut definitions = HashMap::new();
    if let Some(bib) = bibliography
        && let Some(base) = source.find(bib)
    {
        let mut offset = base;
        let mut previous = None;
        for line in bib.split_inclusive('\n') {
            if let Some(record) = line.trim_start().strip_prefix('@')
                && let Some((_, fields)) = record.split_once(['{', '('])
                && let Some((key, _)) = fields.split_once(',')
            {
                if let Some((key, start)) = previous.take() {
                    definitions.insert(key, start..offset);
                }
                previous = Some((key.trim(), offset));
            }
            offset += line.len();
        }
        if let Some((key, start)) = previous {
            definitions.insert(key, start..offset);
        }
    }
    let by_id: HashMap<_, _> = blocks
        .iter()
        .map(|b| (b.id.as_str(), (b, words(source, b))))
        .collect();
    let mut locations = Vec::new();
    let mut mapped_data = std::collections::HashSet::new();
    for item in placed {
        let row = item.line;
        let span = if let Some(definition) =
            row.id.strip_prefix("bib-").and_then(|k| definitions.get(k))
        {
            definition.clone()
        } else if let Some((b, words)) = by_id.get(row.id.as_str()) {
            let range = &row.words;
            if row.kind == "code"
                && let Some(body) = words.first()
            {
                body.start + range.start..body.start + range.end
            } else if row.kind == "table-caption" {
                b.span.start..words.first().map_or(b.span.end, |r| r.start)
            } else if row.kind == "index-entry" || b.outline_level.is_some() {
                b.span.clone()
            } else if !range.is_empty()
                && let Some(slice) = words.get(range.clone())
            {
                let start = if range.start == 0 && row.kind != "table" {
                    b.span.start
                } else {
                    slice[0].start
                };
                let end = if range.end == words.len() {
                    b.span.end
                } else {
                    slice[slice.len() - 1].end
                };
                start..end
            } else {
                b.span.clone()
            }
        } else {
            continue;
        };
        let layout = measures[item.page - 1].layout;
        let location = SourceLocation {
            span,
            page: item.page,
            x: item.x / layout.width,
            y: item.y / layout.height,
            width: row.w / layout.width,
            height: row.h / layout.height,
        };
        if row.kind == "index-entry"
            && let Some((_, words)) = by_id.get(row.id.as_str())
            && let Some(slice) = words.get(row.words.clone())
        {
            // Each locator comes from a separate @entry, possibly out of source order.
            for span in slice.iter().filter(|s| !s.is_empty()) {
                locations.push(SourceLocation {
                    span: span.clone(),
                    ..location.clone()
                });
            }
        }
        if let Some((b, _)) = by_id.get(row.id.as_str())
            && let Some(declaration) = &b.data_span
            && mapped_data.insert(declaration.start)
        {
            locations.push(SourceLocation {
                span: declaration.clone(),
                ..location.clone()
            });
        }
        locations.push(location);
    }
    locations
}
