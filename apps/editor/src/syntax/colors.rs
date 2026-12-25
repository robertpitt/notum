//! Colours are resolved for the visible lines only. All parsing (including
//! literal examples) happens alongside folding on the background executor.
use super::Run;
use gpui_kit::{FontStyle, FontWeight, HighlightStyle, rgb};
use notum_diagnostics::FileId;
use notum_syntax::{Mode, TokenKind, Tree, parse, shortcuts};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ink {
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

impl Ink {
    pub(super) fn style(self) -> HighlightStyle {
        use Ink::*;
        let color = match self {
            Command => 0x6228b1,
            Keyword => 0x9d2166,
            Field => 0x155baa,
            Value => 0x8d3918,
            Number => 0xaf4706,
            Unit => 0x9a325f,
            String => 0x006a57,
            Comment => 0x637187,
            Bracket => 0x425175,
            Punctuation => 0x626b82,
            Variable => 0x006884,
            Fence => 0x645788,
            Heading => 0x192f60,
        };
        HighlightStyle {
            color: Some(rgb(color).into()),
            font_weight: matches!(self, Command | Keyword | Heading)
                .then_some(FontWeight::SEMIBOLD),
            font_style: (self == Comment).then_some(FontStyle::Italic),
            ..Default::default()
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

pub(super) fn collect(out: &mut Vec<Run>, source: &str, tree: &Tree, base: usize, examples: bool) {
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
                let language = text[..body.start].trim_start_matches(['`', '~']).trim();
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
                    && matches!(&source[c.name.clone()], "theme" | "style")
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
