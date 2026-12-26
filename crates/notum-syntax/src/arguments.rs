use super::{Argument, Parser, TokenKind::*, identifier_len};

impl Parser<'_> {
    pub(super) fn arguments(&mut self, index: usize) {
        let label = &self.source[self.tree.commands[index].name.clone()];
        let component = self.mode == super::Mode::Document
            && !matches!(label, "link" | "literal" | "ref")
            && notum_schema::command(label).is_none();
        self.emit(OpenParen, 1);
        let start = self.pos;
        self.space();
        while self.available()
            && !matches!(self.byte(), Some(b')' | b'}' | b'@'))
            && (component || self.byte() != Some(b'{'))
        {
            // A colon is part of a bare reference such as sec:intro.
            let name = if label == "ref"
                && self.tree.commands[index].args.is_empty()
                && &self.rest()[..identifier_len(self.rest())] != "label"
            {
                None
            } else {
                self.option_name()
            };
            if name.is_some() {
                self.space();
                self.emit(Colon, 1);
                self.space();
            }
            let value_start = self.pos;
            self.value(component || name.is_some());
            let value =
                value_start..value_start + self.source[value_start..self.pos].trim_end().len();
            if value.is_empty() {
                self.missing("F0104", "expected an argument value", "");
            }
            self.tree.commands[index]
                .args
                .push(Argument { name, value });
            match self.byte() {
                Some(b',') => {
                    self.emit(Comma, 1);
                    self.space();
                    if self.byte() == Some(b')') {
                        self.missing("F0104", "expected an argument after comma", "");
                    }
                }
                None | Some(b')' | b'{' | b'}' | b'@') => break,
                _ => self.missing("F0105", "expected a comma between arguments", ", "),
            }
        }
        self.tree.commands[index].arguments = Some(start..self.pos);
        if self.byte() == Some(b')') {
            self.emit(CloseParen, 1);
        } else {
            self.missing("F0102", "expected ) to close the arguments", ")");
        }
    }

    fn option_name(&mut self) -> Option<std::ops::Range<usize>> {
        let len = identifier_len(self.rest());
        if !self.rest()[len..].trim_start().starts_with(':') {
            return None;
        }
        let start = self.pos;
        if len == 0 {
            self.missing("F0101", "expected an option name before :", "");
        } else {
            self.emit(Identifier, len);
        }
        Some(start..self.pos)
    }

    fn value(&mut self, structured: bool) {
        let start = self.pos;
        let mut depth = 0usize;
        while self.available() {
            let byte = self.byte().unwrap();
            match byte {
                b'{' | b'[' if structured => {
                    // Internal commas and colons belong to the list or record.
                    let (len, complete) = structured_span(self.rest());
                    self.emit(Text, len);
                    if !complete {
                        self.missing("F0102", "expected end of argument expression", "");
                        break;
                    }
                }
                b'{' | b'}' | b'@' => break,
                b',' | b')' if depth == 0 => break,
                b'(' => {
                    depth += 1;
                    self.emit(OpenParen, 1);
                }
                b')' => {
                    depth -= 1;
                    self.emit(CloseParen, 1);
                }
                b',' => self.emit(Comma, 1),
                b':' => self.emit(Colon, 1),
                b'"' => self.string(),
                b'$' if self.rest().starts_with("${")
                    && super::program::grouped_math(self.rest()).is_none() =>
                {
                    self.interpolation()
                }
                b'$' => self.inline_math(),
                b'0'..=b'9' => self.number(),
                b'a'..=b'z' | b'A'..=b'Z' | b'_' | b'-' => {
                    let len = identifier_len(self.rest());
                    if depth == 0
                        && self.pos > start
                        && self.source[..self.pos].ends_with(char::is_whitespace)
                        && self.rest()[len..].trim_start().starts_with(':')
                    {
                        break;
                    }
                    self.emit(Identifier, len);
                }
                _ if self.space() => {}
                _ => self.emit(Text, self.rest().chars().next().unwrap().len_utf8()),
            }
        }
    }

    fn number(&mut self) {
        let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
        let mut len = digits(self.rest());
        if let Some(after) = self.rest()[len..].strip_prefix('.')
            && after.as_bytes().first().is_some_and(u8::is_ascii_digit)
        {
            len += 1 + digits(after);
        }
        self.emit(Number, len);
        if self.rest().starts_with('%') {
            self.emit(Unit, 1);
        } else if self.rest().starts_with("pt")
            || self.rest().starts_with("mm")
            || self.rest().starts_with("fr")
        {
            self.emit(Unit, 2);
        }
    }

    pub(super) fn string(&mut self) {
        let mut len = 1;
        let mut tail = &self.rest()[1..];
        while let Some(offset) = tail.bytes().position(|b| matches!(b, b'"' | b'\n')) {
            len += offset + 1;
            if tail.as_bytes()[offset] == b'"' {
                self.emit(String, len);
                return;
            }
            tail = &tail[offset + 1..];
            if tail.trim_start_matches([' ', '\t']).starts_with('@') {
                self.emit(String, len - 1);
                self.missing("F0001", "expected a closing quote", "\"");
                return;
            }
        }
        self.emit(String, self.rest().len());
        self.missing("F0001", "expected a closing quote", "\"");
    }
}

/// Keep a partially typed collection in one argument for completion. A
/// closing parenthesis or a fresh command can recover an incomplete header.
fn structured_span(text: &str) -> (usize, bool) {
    let mut closing = Vec::new();
    let mut quoted = false;
    let mut escaped = false;
    for (i, b) in text.bytes().enumerate() {
        if escaped {
            escaped = false;
        } else if b == b'\\' {
            escaped = true;
        } else if b == b'"' {
            quoted = !quoted;
        } else if !quoted {
            match b {
                b'[' => closing.push(b']'),
                b'{' => closing.push(b'}'),
                b'(' => closing.push(b')'),
                b'@' => return (i, false),
                b']' | b'}' | b')' => {
                    if closing.pop() != Some(b) {
                        return (i, false);
                    }
                    if closing.is_empty() {
                        return (i + 1, true);
                    }
                }
                _ => {}
            }
        }
    }
    (text.len(), false)
}
