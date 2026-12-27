//! Typewriter spans usually have no hyphenation points. Allow a little
//! right-edge flexibility locally before TeX retries a difficult paragraph.
use crate::{Options, Template};
use notum_model::{Block, InlineKind};

// The writer ends this group with \par} so the lengths are still in effect
// during line breaking, without changing any subsequent prose.
pub(crate) const CODE_PARAGRAPH: &str =
    r"{\setlength{\rightskip}{0pt plus 1em}\setlength{\emergencystretch}{2em}";

pub(crate) fn inline_code(block: &Block, options: Options) -> bool {
    // Two-column proceedings have less space for unbreakable typewriter
    // runs. In a standard article ten characters span about five em.
    let narrow = matches!(options.template, Template::Ieee | Template::Acm);
    !options.body_only
        && block.inlines.iter().any(|run| {
            let (text, limit) = match &run.kind {
                InlineKind::Literal(_) if narrow => return true,
                InlineKind::Literal(text) if block.inlines.len() > 1 => (text, 10),
                InlineKind::Literal(text)
                | InlineKind::External { label: text, .. }
                | InlineKind::Strong(text)
                | InlineKind::Emphasis(text) => (text, 25),
                InlineKind::Text(text) => (text, 33),
                _ => return false,
            };
            text.split_whitespace()
                .any(|word| word.chars().count() >= limit)
        })
}

/// Add discretionary breaks to unusually long identifiers and visible URLs.
/// Split before escaping, so a break can never land inside generated TeX.
/// Preserve joined scripts as a single run for the font writer.
pub(crate) fn breakable(text: &str, limit: usize) -> String {
    let mut out = String::new();
    let mut start = 0;
    let mut offset = 0;
    for part in text.split_inclusive(char::is_whitespace) {
        let word = part.trim_end();
        if word.len() > limit && word.is_ascii() {
            let mut count = 0;
            for (i, ch) in word.bytes().enumerate() {
                count += 1;
                if i + 1 < word.len() && (count >= limit.min(4) || b"/.-_=?:#&".contains(&ch)) {
                    let end = offset + i + 1;
                    out.push_str(&crate::escape(&text[start..end]));
                    out.push_str(r"\allowbreak{}");
                    count = 0;
                    start = end;
                }
            }
        }
        offset += part.len();
    }
    out.push_str(&crate::escape(&text[start..]));
    out
}

pub(crate) fn code(tex: &mut String, source: &str, narrow: bool) -> crate::Result<()> {
    use std::fmt::Write;
    let limit = if narrow { 44 } else { 64 };
    if !source.contains(r"\end{verbatim}")
        && !source.contains("^^")
        && !crate::fonts::needs_fallback(source)
        && source
            .lines()
            .all(|line| !line.contains('\t') && line.chars().count() <= limit)
    {
        writeln!(tex, "\n\\begin{{verbatim}}\n{source}\n\\end{{verbatim}}")?;
    } else {
        // Verbatim cannot wrap. Keep indentation and blank lines while
        // removing any chance of author text closing the environment.
        tex.push_str("\n\\begingroup\\ttfamily\\raggedright\\obeyspaces\n");
        for line in source.lines() {
            let line = breakable(&line.replace('\t', "    "), limit.min(40));
            writeln!(tex, "\\noindent{{}}\\strut{{}}{line}\\par")?;
        }
        tex.push_str("\\endgroup\n");
    }
    Ok(())
}
