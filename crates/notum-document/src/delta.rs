//! Splice independent prose paragraphs. Use the actual grammar for the changed
//! window. Any non-local construct or ambiguous boundary takes the full path.
use super::{
    ParsedPaper, SourceKind,
    language::{self, Block, Inline, InlineKind, NodeId},
};
use std::ops::Range;

fn paragraphs(source: &str) -> Option<Vec<Range<usize>>> {
    // Single lines separated by a blank line, with no indentation, commands,
    // definitions, list markers, escapes, markup or inline dependencies.
    let mut spans = Vec::new();
    let mut at = 0;
    for line in source.split_inclusive('\n') {
        let end = at + line.trim_end_matches('\n').len();
        if end != at {
            let text = &source[at..end];
            if !text.starts_with(char::is_alphabetic)
                || text.ends_with(char::is_whitespace)
                || text.bytes().any(|b| {
                    matches!(
                        b,
                        b'@' | b'['
                            | b']'
                            | b'$'
                            | b'{'
                            | b'}'
                            | b'\\'
                            | b'`'
                            | b'~'
                            | b'*'
                            | b'_'
                            | b'<'
                            | b'>'
                            | b'&'
                            | b'|'
                            | b'\r'
                    )
                })
                || spans
                    .last()
                    .is_some_and(|prev: &Range<usize>| !source[prev.end..at].contains("\n\n"))
            {
                return None;
            }
            if spans.len() == language::MAX_BLOCKS {
                return None;
            }
            spans.push(at..end);
        }
        at += line.len();
    }
    Some(spans)
}

pub(super) fn splice(
    old: &str,
    parsed: &ParsedPaper,
    source: &str,
    kind: SourceKind,
) -> Option<(ParsedPaper, usize)> {
    if source.len() > notum_assets::MAX_SOURCE || parsed.spans.len() < 2 {
        return None;
    }
    let blocks = &parsed.paper.blocks;
    // These checks also exclude invisible directives that set document defaults.
    if paragraphs(old)? != parsed.spans {
        return None;
    }
    let spans = paragraphs(source)?;
    let n = spans.len();
    if n < 2 {
        return None;
    }
    let same = |i: usize, j: usize| old[parsed.spans[i].clone()] == source[spans[j].clone()];
    let mut left = 0;
    let mut right = 0;
    let common = n.min(blocks.len());
    while left < common && same(left, left) {
        left += 1;
    }
    while left + right < common && same(blocks.len() - right - 1, n - right - 1) {
        right += 1;
    }
    // Include an adjacent block for a pure deletion so the grammar supplies
    // document defaults even when the replacement has no text.
    if left + right == n {
        if left != 0 {
            left -= 1;
        } else {
            right -= 1;
        }
    }
    if left + right == 0 {
        return None;
    }
    let window = &source[spans[left].start..spans[n - right - 1].end];
    let mut next = match kind {
        SourceKind::Notum => language::parse_spanned(window),
        SourceKind::Markdown => language::parse_markdown(window),
    }
    .ok()?;
    if next.paper.blocks.len() != n - left - right {
        return None;
    }
    let mut result = Vec::with_capacity(n);
    let mut line = 1;
    let mut at = 0;
    for (i, span) in spans.iter().enumerate() {
        let b = if i < left {
            &blocks[i]
        } else if i >= n - right {
            &blocks[blocks.len() - (n - i)]
        } else {
            &next.paper.blocks[i - left]
        };
        let [run] = b.inlines.as_slice() else {
            return None;
        };
        let InlineKind::Text(text) = &run.kind else {
            return None;
        };
        if b.kind != "p"
            || run.span != b.span
            || text != &b.text
            || text != &source[span.clone()]
            || run.format != Default::default()
        {
            return None;
        }
        line += source[at..span.start].matches('\n').count();
        at = span.end;
        let (node, inline, id) = match kind {
            SourceKind::Notum => (i + 1, n + i + 1, format!("p-{}", i + 1)),
            SourceKind::Markdown => (2 * i + 1, 2 * i + 2, format!("md:{}", 2 * i + 1)),
        };
        result.push(Block {
            node: NodeId(node),
            id,
            line: Some(line),
            kind: b.kind.clone(),
            text: b.text.clone(),
            span: span.clone(),
            inlines: vec![Inline {
                id: NodeId(inline),
                span: span.clone(),
                format: run.format,
                kind: InlineKind::Text(text.clone()),
            }],
            ..Default::default()
        });
    }
    next.paper.blocks = result;
    next.spans = spans;
    Some((next, left + right))
}
