//! Source-level program delimiters shared with the offline expander.
use super::{Mode, Parser, TokenKind};

/// Split only between options. Quoted commas, colons and multiline headers
/// belong to their values. Parentheses can contain coordinates.
pub fn fields(text: &str, body: bool) -> impl Iterator<Item = &str> {
    let mut quoted = false;
    let mut depth = 0usize;
    text.split(move |c| {
        match c {
            '"' => quoted = !quoted,
            '(' | '[' | '{' if !quoted => depth += 1,
            ')' | ']' | '}' if !quoted => depth = depth.saturating_sub(1),
            _ => {}
        }
        !quoted && depth == 0 && (c == ',' || (body && matches!(c, '\n' | ';')))
    })
}

/// Find the next delimiter outside nested expressions and quoted values.
/// Substitutions ending in `}` are line-oriented so an incomplete expression
/// cannot consume the following blocks or repeatedly rescan the document.
pub fn delimiter(input: &str, target: u8) -> Option<usize> {
    let mut depth = 0usize;
    let mut quote = false;
    let mut escape = false;
    for (i, b) in input.bytes().enumerate() {
        if target == b'}' && matches!(b, b'\r' | b'\n') {
            return None;
        }
        if escape {
            escape = false;
            continue;
        }
        if b == b'\\' {
            escape = true;
            continue;
        }
        if b == b'"' {
            quote = !quote;
            continue;
        }
        if quote {
            continue;
        }
        if depth == 0 && b == target {
            return Some(i);
        }
        match b {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    None
}

/// Preserve a complete braced inline equation such as `${x+y}$`. Two
/// adjacent substitutions (`${x}${y}`) have no closing math delimiter.
pub fn grouped_math(text: &str) -> Option<usize> {
    let body = text.strip_prefix("${")?;
    let closing = delimiter(body, b'}')? + 3;
    let suffix = &text[closing..];
    // A grouped nucleus can be followed by scripts, operators or more
    // terms before its closing dollar. A spaced opening dollar starts a
    // new inline formula after an interpolation.
    let end = suffix.find(['$', '\n', '\r'])?;
    let tail = &suffix[end..];
    if !tail.starts_with('$')
        || tail.starts_with("${")
        || suffix[..end].ends_with(char::is_whitespace)
        // A literal price after a substitution cannot close inline math.
        || suffix[..end].bytes().rev().take_while(|&b| b == b'\\').count() % 2 == 1
    {
        return None;
    }
    Some(closing + end + 1)
}

pub(super) fn directive(mode: Mode, name: &str) -> bool {
    !matches!(
        mode,
        Mode::Math | Mode::Notation | Mode::Code | Mode::Bibliography
    ) && matches!(
        name,
        "for"
            | "if"
            | "else"
            | "define"
            | "style"
            | "template"
            | "master"
            | "fn"
            | "let"
            | "content"
    )
}

impl Parser<'_> {
    pub(super) fn program_header(&mut self, index: usize, name: &str) {
        self.space_inline();
        let start = self.pos;
        let rest = self.rest();
        let line = rest.split(['\n', '\r']).next().unwrap();
        let simple = matches!(name, "fn" | "let");
        let len = if simple {
            delimiter(line, b'}').unwrap_or(line.len())
        } else {
            delimiter(line, b'{').unwrap_or(line.len())
        };
        let trimmed = line[..len].trim_end().len();
        if trimmed > 0 {
            self.emit(TokenKind::Text, trimmed);
        } else {
            self.missing("F0104", "expected a directive header", "");
        }
        self.tree.commands[index].arguments = Some(start..self.pos);
        if !simple && !self.rest().trim_start().starts_with('{') {
            self.missing("F0102", "expected { after directive", "{");
        }
    }

    fn space_inline(&mut self) {
        let len = self.rest().len() - self.rest().trim_start_matches([' ', '\t']).len();
        if len > 0 {
            self.emit(TokenKind::Whitespace, len);
        }
    }

    /// A substitution is opaque to the structural parser. Expressions
    /// have their own grammar, strings, record braces and nested arguments.
    pub(super) fn interpolation(&mut self) {
        if let Some(end) = delimiter(&self.rest()[2..], b'}') {
            self.emit(TokenKind::Text, end + 3);
        } else {
            let len = self.rest().find(['\n', '\r']).unwrap_or(self.rest().len());
            self.emit(TokenKind::Text, len);
            self.missing("F0102", "expected } after expression", "}");
        }
    }
}

/// Current nested theme role and unfinished property, given the portion of
/// a theme's body up to the caret. Strings, expression braces, feature
/// records and lists cannot change the role stack.
pub fn theme_cursor(prefix: &str) -> Option<(String, &str)> {
    let mut roles = Vec::new();
    let mut start = 0;
    let mut quoted = false;
    let mut escaped = false;
    let mut nested = 0usize;
    for (at, ch) in prefix.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' => escaped = true,
            '"' => quoted = !quoted,
            _ if quoted => {}
            '[' | '(' => nested += 1,
            '{' if nested != 0 || prefix[start..at].contains(':') => nested += 1,
            ']' | ')' | '}' if nested != 0 => nested -= 1,
            _ if nested != 0 => {}
            '{' => {
                let role = prefix[start..at].trim();
                if roles.len() >= 2 || role.is_empty() || role.len() > 64 {
                    return None;
                }
                roles.push(role);
                start = at + 1;
            }
            '}' => {
                roles.pop()?;
                start = at + 1;
            }
            ',' | ';' | '\n' => start = at + 1,
            _ => {}
        }
    }
    Some((roles.join("."), &prefix[start..]))
}
