//! Selection-aware authoring commands. Ranges and tab stops are UTF-8 bytes.
use crate::{Completion, CompletionKind, Expansion};
use std::{borrow::Cow, ops::Range};

#[derive(Clone, Copy, PartialEq)]
pub enum Placement {
    Inline,
    Block,
    List,
    // A diagram or table has no natural place for arbitrary source text.
    AfterSelection,
}
use Placement::*;

pub const TEXT: &[(&str, &str, Placement)] = &[
    (
        "Link",
        r#"@link("${2:https://example.org}") { ${1:Link text} }"#,
        Inline,
    ),
    ("Inline math", "$${1:x^2}$", Inline),
];
pub const BLOCKS: &[(&str, &str, Placement)] = &[
    ("Section", "@section { ${1:Heading} }", Block),
    ("Bulleted list", "@list", List),
    ("Numbered list", "@list(ordered)", List),
    ("Equation", "@equation { ${1:x^2 + y^2 = z^2} }", Block),
    ("Code block", "@code {\n${1:print(42)}\n}", Block),
    (
        "Side by side",
        "@row(gap: 6mm) {\n    @box(width: 50%) { ${1:Left} }\n    @box(width: 50%) { ${2:Right} }\n}",
        Block,
    ),
    (
        "Table",
        "@table(caption: \"${1:Results}\") {\n    ${2:Name} | ${3:Value}\n    ${4:Sample} | ${5:42}\n}",
        AfterSelection,
    ),
    (
        "Drawing",
        "@draw(caption: \"${1:A circle}\") {\n    @circle((50, 50), ${2:23})\n}",
        AfterSelection,
    ),
];

fn trim_selection(source: &str, mut range: Range<usize>) -> Range<usize> {
    let selected = &source[range.clone()];
    range.start += selected.len() - selected.trim_start().len();
    range.end = range.start + selected.trim().len();
    range
}

// Also recognise the markers just outside the selection left by the last toggle.
pub fn toggle(source: &str, range: Range<usize>, mark: &str) -> Option<(Range<usize>, Expansion)> {
    let mut range = trim_selection(source, range);
    let mut body = &source[range.clone()];
    let mut target = mark;
    if !body.is_empty() {
        for style in ["***", "**", "*"] {
            if let Some(inner) = body.strip_prefix(style).and_then(|s| s.strip_suffix(style)) {
                body = inner;
            } else if source[..range.start].ends_with(style)
                && source[range.end..].starts_with(style)
            {
                range.start -= style.len();
                range.end += style.len();
            } else {
                continue;
            }
            // Marker lengths encode italic (1) and bold (2) independently.
            target = match style.len() ^ mark.len() {
                0 => "",
                1 => "*",
                2 => "**",
                _ => "***",
            };
            break;
        }
        if body.is_empty() || body.contains("\n\n") {
            return None;
        }
    } else {
        body = "text";
    }
    let text = format!("{target}{body}{target}");
    let mut stops = Vec::with_capacity(2);
    stops.push(target.len()..target.len() + body.len());
    if !target.is_empty() {
        stops.push(text.len()..text.len());
    }
    Some((range, Expansion { text, stops }))
}

pub fn snippet(
    source: &str,
    range: Range<usize>,
    template: &str,
    placement: Placement,
) -> (Range<usize>, Expansion) {
    let range = if placement == AfterSelection {
        range.end..range.end
    } else {
        trim_selection(source, range)
    };
    let line = source[..range.start].rsplit('\n').next().unwrap();
    let indent = &line[..line.len() - line.trim_start_matches([' ', '\t']).len()];
    let mut template = template.to_owned();
    let mut selected = Cow::Borrowed(&source[range.clone()]);
    if placement == List {
        // Selected lines are already a complete list. Preserve any nesting.
        if selected.contains('\n') {
            template.push_str(" {\n    ${1}\n}");
            selected = Cow::Owned(selected.replace('\n', "\n    "));
        } else {
            template.push_str(" {\n    ${1:First item}\n    ${2:Second item}\n}");
        }
    }
    if placement != Inline {
        if !line.trim().is_empty() {
            template.insert(0, '\n');
        }
        if !source[range.end..]
            .split('\n')
            .next()
            .unwrap()
            .trim()
            .is_empty()
        {
            template.push('\n');
        }
    }
    let mut edit = Completion {
        kind: CompletionKind::Command,
        label: String::new(),
        detail: String::new(),
        replace: range.clone(),
        insert_text: String::new(),
        snippet: Some(template),
    }
    .expand(indent);
    // Substitute only after expansion. Literal source can contain "${...}".
    if !range.is_empty() {
        let first = edit.stops.remove(0);
        edit.text.replace_range(first.clone(), &selected);
        for stop in &mut edit.stops {
            if stop.start >= first.end {
                stop.start = stop.start - first.len() + selected.len();
                stop.end = stop.end - first.len() + selected.len();
            }
        }
    }
    (range, edit)
}

pub const ARTICLE: &str =
    "@title { Article title }\n@author { Your name }\n\n# Introduction\n\nStart writing here.\n";
pub const PAPER_TEMPLATE: &str = r#"@page(margin: 20mm)
@title { Research title }
@author { Your name }
@abstract { Summarise the question, method and main finding. }

@columns(2, gap: 6mm) {
    # Introduction
    State the question and why it matters.

    # Method
    Describe the observations and calculate their mean.

    @equation { \bar{x} = \frac{1}{n} \sum_{i=1}^{n} x_i }

    # Results
    Present the evidence.

    # Discussion
    Explain the implications and limitations.
}
"#;
