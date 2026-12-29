//! Classify source for display. The editor and printed code blocks share these
//! rules, so an example looks the same on screen and on the page.
use crate::{Mode, TokenKind, Tree, parse, shortcuts};
use notum_diagnostics::FileId;
use std::ops::Range;

/// The role of a source range. Text without a role keeps its ordinary colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink {
    Command,
    Keyword,
    Field,
    Value,
    Number,
    Unit,
    String,
    Comment,
    Bracket,
    Punctuation,
    Variable,
    Fence,
    Heading,
}

/// Style information usable by both GPUI and a platform text input.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SyntaxStyle {
    /// Packed opaque sRGB (0xRRGGBB).
    pub rgb: u32,
    /// Use a heavier weight for structural tokens.
    pub bold: bool,
    /// Use an italic face for commentary.
    pub italic: bool,
}

/// Match Notum's printed syntax colours and give structural tokens extra weight.
#[must_use]
pub fn syntax_style(ink: Ink) -> SyntaxStyle {
    SyntaxStyle {
        rgb: ink.rgb(),
        bold: matches!(ink, Ink::Command | Ink::Keyword | Ink::Heading),
        italic: ink == Ink::Comment,
    }
}

pub type Run = (Range<usize>, Ink);

impl Ink {
    /// Opaque sRGB, chosen for text on white or a pale tint.
    #[must_use]
    pub const fn rgb(self) -> u32 {
        match self {
            Self::Command => 0x6228b1,
            Self::Keyword => 0x9d2166,
            Self::Field => 0x155baa,
            Self::Value => 0x8d3918,
            Self::Number => 0xaf4706,
            Self::Unit => 0x9a325f,
            Self::String => 0x006a57,
            Self::Comment => 0x637187,
            Self::Bracket => 0x425175,
            Self::Punctuation => 0x626b82,
            Self::Variable => 0x006884,
            Self::Fence => 0x645788,
            Self::Heading => 0x192f60,
        }
    }
}

/// Classify a complete example. Ranges are ordered and never overlap.
#[must_use]
pub fn runs(source: &str) -> Vec<Run> {
    let tree = parse(FileId(0), source);
    runs_for(source, &tree)
}

/// Classify the same source revision as an existing parse. Editors can
/// reuse that tree for syntax-based operations such as folding.
#[must_use]
pub fn runs_for(source: &str, tree: &Tree) -> Vec<Run> {
    let mut out = Vec::new();
    collect(&mut out, source, tree, 0, true);
    let mut marks = Vec::new();
    prose(&mut marks, source, tree);
    // Structural tokens win. Keep only marks in the gaps between them.
    marks.retain(|(mark, _)| {
        let next = out.partition_point(|(run, _)| run.end <= mark.start);
        out.get(next).is_none_or(|(run, _)| run.start >= mark.end)
    });
    out.extend(marks);
    out.sort_by_key(|(run, _)| run.start);
    out
}

/// Heading and list markers, emphasis and label names. The tokenizer leaves
/// them in ordinary text because their meaning depends on the whole line.
fn prose(out: &mut Vec<Run>, source: &str, tree: &Tree) {
    let ordinary = |at: usize| {
        tree.token_at(at)
            .is_some_and(|t| matches!(t.mode, Mode::Document | Mode::Inline))
    };
    let mut line_start = 0;
    for raw in source.split_inclusive('\n') {
        let line = raw.trim_end();
        let text = line.trim_start();
        let start = line_start + line.len() - text.len();
        let end = line_start + line.len();
        line_start += raw.len();
        if text.is_empty() || !ordinary(start) {
            continue;
        }
        let hashes = text.len() - text.trim_start_matches('#').len();
        let digits = text.bytes().take_while(u8::is_ascii_digit).count();
        let marker = match text.as_bytes() {
            _ if (1..=3).contains(&hashes) => hashes,
            [b'-' | b'*' | b'+', ..] => 1,
            _ if (1..=9).contains(&digits) && text[digits..].starts_with('.') => digits + 1,
            _ => 0,
        };
        let marked = marker > 0 && text[marker..].starts_with(' ');
        if marked {
            out.push((start..start + marker, Ink::Keyword));
        }
        if marked && hashes > 0 {
            let title = text.rfind("{#").unwrap_or(text.len());
            let title = text[..title].trim_end().len();
            if title > marker + 1 {
                out.push((start + marker + 1..start + title, Ink::Heading));
            }
        }
        let mut at = start + if marked { marker } else { 0 };
        while let Some(i) = source[at..end].find(['*', '#']) {
            let from = at + i;
            let rest = &source[from..end];
            let (len, ink) = if rest.starts_with('*') {
                (
                    rest.len() - rest.trim_start_matches('*').len(),
                    Ink::Keyword,
                )
            } else {
                let name = rest[1..]
                    .bytes()
                    .take_while(|b| b.is_ascii_alphanumeric() || b"_-.:".contains(b))
                    .count();
                (1 + name, Ink::Variable)
            };
            at = from + len;
            let escaped = source[..from].ends_with('\\');
            let label = len > 1 && source[..from].ends_with(['{', '[', '(']);
            if ordinary(from) && !escaped && (ink == Ink::Keyword || label) {
                out.push((from..at, ink));
            }
        }
    }
}

// The structural parser deliberately leaves theme bodies, declaration
// signatures and record literals opaque. Scan just those regions, never prose.
fn fields(out: &mut Vec<Run>, mut start: usize, mut text: &str) {
    use Ink::*;
    while let Some(c) = text.chars().next() {
        let (len, ink) = match c {
            '"' => {
                let len = text[1..].find(['"', '\n']).map_or(text.len(), |i| {
                    i + 1 + usize::from(text.as_bytes()[i + 1] == b'"')
                });
                (len, Some(String))
            }
            '/' if text.starts_with("//") => (text.find('\n').unwrap_or(text.len()), Some(Comment)),
            '0'..='9' => (
                text.bytes()
                    .take_while(|b| b.is_ascii_digit() || *b == b'.')
                    .count(),
                Some(Number),
            ),
            'a'..='z' | 'A'..='Z' | '_' => {
                let n = text
                    .bytes()
                    .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                    .count();
                let next = text[n..].trim_start();
                let role = if next.starts_with(':') {
                    Field
                } else if next.starts_with(['{', '(']) {
                    Command
                } else if matches!(&text[..n], "pt" | "mm" | "fr") {
                    Unit
                } else {
                    Value
                };
                (n, Some(role))
            }
            '%' => (1, Some(Unit)),
            '{' | '}' | '(' | ')' | '[' | ']' => (1, Some(Bracket)),
            ':' | ',' | '=' | ';' => (1, Some(Punctuation)),
            _ => (c.len_utf8(), None),
        };
        if let Some(ink) = ink {
            out.push((start..start + len, ink));
        }
        text = &text[len..];
        start += len;
    }
}

/// Append the runs of a parsed source, offset by `base`. `examples` also
/// classifies the contents of fenced Notum examples, one level deep.
pub fn collect(out: &mut Vec<Run>, source: &str, tree: &Tree, base: usize, examples: bool) {
    use TokenKind::*;
    let mut resume = 0;
    for t in &tree.tokens {
        if t.span.is_empty() || t.span.start < resume {
            continue;
        }
        let text = &source[t.span.clone()];
        let start = base + t.span.start;
        let end = base + t.span.end;
        let owner = || tree.command_at(t.span.start);
        let ink = match t.kind {
            At | Name
                if matches!(
                    text,
                    "define" | "fn" | "for" | "if" | "else" | "let" | "content"
                ) =>
            {
                Ink::Keyword
            }
            At | Name => Ink::Command,
            Identifier
                if owner().is_some_and(|c| {
                    c.args.iter().any(|arg| arg.name.as_ref() == Some(&t.span))
                }) =>
            {
                Ink::Field
            }
            Identifier => Ink::Value,
            Number => Ink::Number,
            Unit => Ink::Unit,
            Citation => Ink::Variable,
            Comment => Ink::Comment,
            MathCommand | Dollar => Ink::Keyword,
            String | CodeSpan => Ink::String,
            FencedCode if examples => {
                let body = shortcuts::fence(text).content;
                let language = match owner().filter(|c| &source[c.name.clone()] == "code") {
                    Some(cmd) => cmd
                        .args
                        .iter()
                        .find_map(|arg| {
                            (&source[arg.name.clone()?] == "language")
                                .then(|| &source[arg.value.clone()])
                        })
                        .unwrap_or(""),
                    None => text[..body.start].trim_start_matches(['`', '~']).trim(),
                };
                out.push((start..start + body.start, Ink::Fence));
                if !body.is_empty() {
                    if language.eq_ignore_ascii_case("notum") {
                        let example = &text[body.clone()];
                        collect(
                            out,
                            example,
                            &parse(FileId(0), example),
                            start + body.start,
                            false,
                        );
                    } else {
                        out.push((start + body.start..start + body.end, Ink::String));
                    }
                }
                if start + body.end < end {
                    out.push((start + body.end..end, Ink::Fence));
                }
                continue;
            }
            FencedCode => Ink::String,
            OpenBrace => {
                out.push((start..end, Ink::Bracket));
                if let Some(c) = owner()
                    && matches!(
                        &source[c.name.clone()],
                        "theme" | "style" | "template" | "master"
                    )
                    && let Some(body) = &c.body
                    && body.start == t.span.end
                {
                    fields(out, end, &source[body.clone()]);
                    resume = body.end;
                }
                continue;
            }
            OpenParen | CloseParen | CloseBrace => Ink::Bracket,
            Comma | Colon => Ink::Punctuation,
            Text if text.starts_with("${") && t.mode != Mode::Code => Ink::Variable,
            Text if t.mode == Mode::Math => Ink::Variable,
            Text if owner().is_some_and(|c| {
                c.arguments
                    .as_ref()
                    .is_some_and(|a| a.contains(&t.span.start))
            }) =>
            {
                fields(out, start, text);
                continue;
            }
            Text if owner().is_some_and(|c| {
                matches!(
                    &source[c.name.clone()],
                    "title" | "section" | "subsection" | "subsubsection" | "chapter" | "appendix"
                )
            }) =>
            {
                Ink::Heading
            }
            _ => continue,
        };
        out.push((start..end, ink));
    }
}
