//! Lossless Notum syntax for one source revision. All ranges index the
//! original UTF-8 bytes. The caller keeps the source alongside the tree.
use notum_diagnostics::{Diagnostic, FileId};
use std::ops::Range;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tree {
    pub tokens: Vec<Token>,
    /// Preorder. Every parent precedes its descendants.
    pub commands: Vec<Command>,
    pub diagnostics: Vec<Diagnostic>,
}

impl Tree {
    /// Returns the token containing this byte, skipping synthetic tokens.
    pub fn token_at(&self, offset: usize) -> Option<&Token> {
        self.tokens
            .get(self.tokens.partition_point(|t| t.span.end <= offset))
    }

    /// Innermost command containing this cursor position, including its end.
    pub fn command_at(&self, offset: usize) -> Option<&Command> {
        let mut index = self
            .commands
            .partition_point(|cmd| cmd.span.start <= offset)
            .checked_sub(1)?;
        loop {
            let command = &self.commands[index];
            if offset <= command.span.end {
                return Some(command);
            }
            index = command.parent?;
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    /// The entire command including its @ and any delimiters.
    pub span: Range<usize>,
    pub name: Range<usize>,
    /// Interior ranges exclude delimiters, even on incomplete input.
    pub arguments: Option<Range<usize>>,
    pub body: Option<Range<usize>>,
    pub args: Vec<Argument>,
    pub parent: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Argument {
    pub name: Option<Range<usize>>,
    /// Trimmed, retaining quotes if present.
    pub value: Range<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub mode: Mode,
    pub span: Range<usize>,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Mode {
    Document,
    Inline,
    Math,
    Code,
    Bibliography,
    Data,
    Table,
    Graph,
    Chart,
    Draw,
    Plot,
    Notation,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum TokenKind {
    At,
    Name,
    OpenParen,
    CloseParen,
    OpenBrace,
    CloseBrace,
    Comma,
    Colon,
    String,
    Whitespace,
    Text,
    Comment,
    MathCommand,
    Dollar,
    Citation,
    /// A complete fenced block, including its delimiters (or through EOF).
    FencedCode,
    /// An inline backtick span, including its delimiters.
    CodeSpan,
    /// A pipe-delimited row at a document boundary.
    PipeRow,
    Number,
    Unit,
    Identifier,
    /// Zero-width placeholder for syntax required at this position.
    Missing,
}

mod snapshot;
pub use snapshot::Snapshot;
mod arguments;
pub mod highlight;
pub mod program;
pub mod shortcuts;

const MAX_COMMAND_DEPTH: usize = 64;
const MAX_TOKENS: usize = 1 << 20;
const MAX_ERRORS: usize = 64;

/// Parses without copying the source, performing I/O or requiring a valid document.
pub fn parse(file: FileId, source: &str) -> Tree {
    let mut parser = Parser::new(file, source, 0..source.len(), false);
    parser.content(None, 0);
    parser.tree
}

struct Parser<'a> {
    file: FileId,
    source: &'a str,
    pos: usize,
    mode: Mode,
    tree: Tree,
    end: usize,
    record: bool,
    starts: Vec<usize>,
}

impl<'a> Parser<'a> {
    fn new(file: FileId, source: &'a str, scan: Range<usize>, record: bool) -> Self {
        Self {
            file,
            source,
            pos: scan.start,
            end: scan.end,
            record,
            starts: vec![],
            mode: Mode::Document,
            tree: Tree {
                tokens: Vec::with_capacity((scan.len() / 3).min(65536)),
                ..Tree::default()
            },
        }
    }

    fn rest(&self) -> &'a str {
        &self.source[self.pos..]
    }

    fn byte(&self) -> Option<u8> {
        self.rest().as_bytes().first().copied()
    }

    fn emit(&mut self, kind: TokenKind, len: usize) {
        let start = self.pos;
        self.pos += len;
        self.tree.tokens.push(Token {
            mode: self.mode,
            kind,
            span: start..self.pos,
        });
    }

    fn error(&mut self, diagnostic: Diagnostic) {
        if self.tree.diagnostics.len() < MAX_ERRORS {
            self.tree.diagnostics.push(diagnostic);
        }
    }

    fn missing(&mut self, code: &'static str, message: &'static str, fix: &'static str) {
        self.emit(TokenKind::Missing, 0);
        let span = self.pos..self.pos;
        let mut error = Diagnostic::error(code, self.file, span.clone(), message).incomplete();
        if !fix.is_empty() {
            error = error.fix(self.file.span(span), fix);
        }
        self.error(error);
    }

    fn limit(&mut self, message: &'static str) {
        self.error(Diagnostic::error(
            "F0107",
            self.file,
            self.pos..self.pos,
            message,
        ));
        // Preserve the remainder as a single leaf, even if parsing is curtailed.
        if !self.rest().is_empty() {
            self.emit(TokenKind::Text, self.rest().len());
        }
    }

    #[inline]
    fn available(&mut self) -> bool {
        if self.pos == self.source.len() {
            return false;
        }
        if self.tree.tokens.len() >= MAX_TOKENS {
            self.limit("syntax token limit exceeded");
            return false;
        }
        true
    }

    #[inline]
    fn space(&mut self) -> bool {
        let rest = self.rest();
        // Most calls are at the start of a word or an ordinary space. Only
        // decode Unicode if the ASCII whitespace run reaches a non-ASCII byte.
        let mut len = rest
            .bytes()
            .take_while(|b| matches!(b, b' ' | b'\t'..=b'\r'))
            .count();
        if rest.as_bytes().get(len).is_some_and(|b| !b.is_ascii()) {
            len = rest.len() - rest[len..].trim_start().len();
        }
        if len > 0 {
            self.emit(TokenKind::Whitespace, len);
        }
        len > 0
    }

    fn line_start(&self) -> bool {
        self.source[..self.pos]
            .bytes()
            .rev()
            .find(|b| !matches!(b, b' ' | b'\t' | b'\r'))
            .is_none_or(|b| b == b'\n')
    }

    fn command(&mut self, parent: Option<usize>, depth: usize) {
        use TokenKind::*;
        if depth >= MAX_COMMAND_DEPTH {
            self.limit("command nesting exceeds 64 levels");
            return;
        }
        let start = self.pos;
        self.emit(At, 1);
        let name = self.pos..self.pos + identifier_len(self.rest());
        let index = self.tree.commands.len();
        self.tree.commands.push(Command {
            span: start..name.end,
            name: name.clone(),
            arguments: None,
            body: None,
            args: Vec::new(),
            parent,
        });
        if name.is_empty() {
            self.emit(Missing, 0);
            self.error(
                Diagnostic::error(
                    "F0101",
                    self.file,
                    start..self.pos,
                    "expected a command name after @",
                )
                .incomplete(),
            );
            return;
        }
        self.emit(Name, name.len());
        let label = &self.source[name];
        let directive = program::directive(self.mode, label)
            && !matches!(label, "style" | "template" | "master");
        let math_signature = self.mode == Mode::Notation
            && label == "define"
            && self
                .rest()
                .trim_start()
                .starts_with(|c: char| c.is_ascii_alphabetic());
        if math_signature || directive && !matches!(label, "else" | "content") {
            self.program_header(index, label);
            if matches!(label, "let" | "fn") {
                self.tree.commands[index].span.end = self.pos;
                return;
            }
        } else if self.rest().trim_start().starts_with('(') {
            self.space();
            self.arguments(index);
        }
        if self.rest().trim_start().starts_with('{') {
            self.space();
            self.emit(OpenBrace, 1);
            let body_start = self.pos;
            let outer_mode = self.mode;
            self.mode = body_mode(outer_mode, label);
            self.content(Some(index), depth + 1);
            self.mode = outer_mode;
            self.tree.commands[index].body = Some(body_start..self.pos);
            if self.byte() == Some(b'}') {
                self.emit(CloseBrace, 1);
            } else {
                self.missing("F0102", "expected } to close the command body", "}");
            }
        } else if label == "code"
            && self.mode == Mode::Document
            && let Some(next) = self
                .rest()
                .trim_start_matches([' ', '\t', '\r'])
                .strip_prefix('\n')
            && shortcuts::is_fence(next.trim_start_matches([' ', '\t']))
        {
            self.space();
            let body = self.fenced_code();
            self.tree.commands[index].body = Some(body);
        }
        self.tree.commands[index].span.end = self.pos;
    }

    // Keep the entire fence opaque even when the closing line is missing.
    fn fenced_code(&mut self) -> Range<usize> {
        let start = self.pos;
        let fence = shortcuts::fence(self.rest());
        let mode = self.mode;
        self.mode = Mode::Code;
        self.emit(TokenKind::FencedCode, fence.end);
        if !fence.closed {
            self.missing("F0102", "expected matching closing code fence", "");
        }
        self.mode = mode;
        start + fence.content.start..start + fence.content.end
    }

    fn content(&mut self, parent: Option<usize>, depth: usize) {
        use TokenKind::*;
        let mut braces = 0usize;
        let owner = parent.map(|i| &self.tree.commands[i]);
        let node_label = owner.is_some_and(|c| &self.source[c.name.clone()] == "node")
            && self.rest().trim_start().starts_with('$');
        let comments = self.mode == Mode::Document
            || owner.is_some_and(|c| &self.source[c.name.clone()] == "list");
        let plain_table = self.mode == Mode::Table
            && owner.is_some_and(|c| {
                !c.args.iter().any(|arg| {
                    arg.name
                        .as_ref()
                        .is_some_and(|n| &self.source[n.clone()] == "rich")
                        && matches!(&self.source[arg.value.clone()], "on" | "true")
                })
            });
        let prose =
            matches!(self.mode, Mode::Document | Mode::Inline | Mode::Table) && !plain_table;
        let raw = matches!(self.mode, Mode::Code | Mode::Data | Mode::Bibliography) || plain_table;
        while self.pos < self.end && self.available() {
            let rest = self.rest();
            let byte = rest.as_bytes()[0];
            if byte == b'['
                && matches!(self.mode, Mode::Document | Mode::Inline)
                && self.source[..self.pos].ends_with('!')
                && let Some(image) = shortcuts::image(&self.source[self.pos - 1..])
            {
                self.emit(Text, image.len - 1);
                continue;
            }
            match byte {
                b'`' | b'~'
                    if self.mode == Mode::Document
                        && self.line_start()
                        && shortcuts::is_fence(rest) =>
                {
                    self.fenced_code();
                }
                b'`' if matches!(self.mode, Mode::Document | Mode::Inline)
                    && let Some(len) = shortcuts::code_span(rest) =>
                {
                    let mode = self.mode;
                    self.mode = Mode::Code;
                    self.emit(CodeSpan, len);
                    self.mode = mode;
                }
                b'|' if self.mode == Mode::Document
                    && self.line_start()
                    && let Some(row) = shortcuts::pipe_row(rest) =>
                {
                    self.mode = Mode::Table;
                    self.emit(PipeRow, row.len());
                    self.mode = Mode::Document;
                }
                b'}' if braces > 0 => {
                    braces -= 1;
                    self.emit(CloseBrace, 1);
                }
                b'}' if parent.is_some() => break,
                b'}' => {
                    let range = self.pos..self.pos + 1;
                    self.error(
                        Diagnostic::error(
                            "F0103",
                            self.file,
                            range.clone(),
                            "unexpected closing brace",
                        )
                        .fix(self.file.span(range), ""),
                    );
                    self.emit(CloseBrace, 1);
                }
                b'{' => {
                    braces += 1;
                    self.emit(OpenBrace, 1);
                }
                b'\\' => self.escape(),
                b'/' if rest.starts_with("//")
                    && (self.mode == Mode::Graph || comments && self.line_start()) =>
                {
                    self.emit(Comment, rest.find(['\r', '\n']).unwrap_or(rest.len()));
                }
                b'@' if !raw && self.synchronizes() => break,
                b'@' if !raw && self.mode != Mode::Math && self.command_start() => {
                    self.command(parent, depth);
                }
                b'[' if prose && rest.starts_with("[@") => self.citation(),
                b'$' if !matches!(
                    self.mode,
                    Mode::Code | Mode::Bibliography | Mode::Notation | Mode::Math
                ) && rest.starts_with("${")
                    && program::grouped_math(rest).is_none() =>
                {
                    self.interpolation()
                }
                b'$' if prose && shortcuts::price(rest) => self.emit(Text, 1),
                b'$' if prose || node_label || self.mode == Mode::Graph => self.inline_math(),
                b'"' if self.mode == Mode::Graph => self.string(),
                b'\0' => {
                    self.error(Diagnostic::error(
                        "F0002",
                        self.file,
                        self.pos..self.pos + 1,
                        "unexpected NUL character",
                    ));
                    self.emit(Text, 1);
                }
                _ if (byte <= b' ' || !byte.is_ascii()) && self.space() => {
                    if self.record
                        && parent.is_none()
                        && braces == 0
                        && self.pos < self.source.len()
                        && self.source[self.tree.tokens.last().unwrap().span.clone()].contains('\n')
                    {
                        self.starts.push(self.pos);
                    }
                }
                _ => self.text(),
            }
        }
    }

    fn command_start(&self) -> bool {
        if matches!(self.mode, Mode::Document | Mode::Inline) && shortcuts::mention(self.rest()) {
            return false;
        }
        // Midword @ is ordinary prose in addresses, but an inline command may
        // follow punctuation or a word without a space.
        !matches!(self.mode, Mode::Document | Mode::Inline | Mode::Table)
            || !self.source[..self.pos].ends_with(char::is_alphanumeric)
            || self.rest().starts_with("@ref(")
            || self.rest().starts_with("@link(")
            || self.rest().starts_with("@literal")
            || self.rest().starts_with("@footnote")
    }

    fn synchronizes(&self) -> bool {
        // A block command cannot be a continuation of inline text, a
        // formula or a graphics statement. Leave it for the enclosing parser.
        if self.mode == Mode::Document || !self.line_start() {
            return false;
        }
        let tail = &self.rest()[1..];
        let name = &tail[..identifier_len(tail)];
        !program::directive(self.mode, name)
            && notum_schema::command(name).is_some()
            && notum_schema::lookup(context(self.mode), name).is_none()
    }

    fn text(&mut self) {
        // Scan ordinary prose bytewise. Only ASCII can terminate a run, so
        // the next token always starts at a UTF-8 boundary.
        const BREAKS: [bool; 256] = {
            let mut table = [false; 256];
            let mut byte = 0;
            while byte < table.len() {
                table[byte] = (byte as u8).is_ascii_whitespace()
                    || matches!(
                        byte as u8,
                        b'{' | b'}' | b'`' | b'\\' | b'/' | b'@' | b'[' | b'$' | b'"' | 0
                    );
                byte += 1;
            }
            table
        };
        let rest = self.rest();
        let len = rest.as_bytes()[1..]
            .iter()
            .position(|&b| BREAKS[b as usize])
            .map_or(rest.len(), |n| n + 1);
        self.emit(TokenKind::Text, len);
    }

    fn escape(&mut self) {
        let tail = &self.rest()[1..];
        let math = self.mode == Mode::Math;
        let len = if math && tail.starts_with(|c: char| c.is_ascii_alphabetic()) {
            tail.bytes().take_while(u8::is_ascii_alphabetic).count()
        } else {
            tail.chars().next().map_or(0, char::len_utf8)
        };
        self.emit(
            if math {
                TokenKind::MathCommand
            } else {
                TokenKind::Text
            },
            1 + len,
        );
    }

    fn citation(&mut self) {
        let start = self.pos;
        self.pos += 2;
        while !self.rest().is_empty() && !matches!(self.byte(), Some(b']' | b'}' | b'{')) {
            if self.byte() == Some(b'@') && self.line_start() && self.synchronizes_block() {
                break;
            }
            self.pos += self.rest().chars().next().unwrap().len_utf8();
        }
        let closed = self.byte() == Some(b']');
        let len = self.pos - start + usize::from(closed);
        self.pos = start;
        self.emit(TokenKind::Citation, len);
        if !closed {
            self.missing("F0106", "expected ] after citation", "]");
        }
    }

    fn synchronizes_block(&self) -> bool {
        let tail = &self.rest()[1..];
        notum_schema::command(&tail[..identifier_len(tail)]).is_some()
    }

    fn inline_math(&mut self) {
        use TokenKind::*;
        let outer = self.mode;
        self.mode = Mode::Math;
        self.emit(Dollar, 1);
        let mut braces = 0;
        while self.available() {
            match self.byte().unwrap() {
                b'$' => break,
                b'@' if self.line_start() && self.synchronizes_block() => break,
                b'\\' => self.escape(),
                b'{' => {
                    braces += 1;
                    self.emit(OpenBrace, 1);
                }
                b'}' if braces > 0 => {
                    braces -= 1;
                    self.emit(CloseBrace, 1);
                }
                b'}' => break,
                _ if self.space() => {}
                _ => self.text(),
            }
        }
        if self.byte() == Some(b'$') {
            self.emit(Dollar, 1);
        } else {
            self.missing("F0106", "expected $ after inline math", "$");
        }
        self.mode = outer;
    }
}

fn identifier_len(text: &str) -> usize {
    text.bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        .count()
}

fn context(mode: Mode) -> notum_schema::Context {
    use notum_schema::Context;
    match mode {
        Mode::Inline => Context::Inline,
        Mode::Chart => Context::Chart,
        Mode::Graph => Context::Graph,
        Mode::Draw => Context::Draw,
        Mode::Plot => Context::Plot,
        Mode::Notation | Mode::Math => Context::Math,
        Mode::Table => Context::Table,
        _ => Context::Document,
    }
}

fn body_mode(outer: Mode, name: &str) -> Mode {
    use notum_schema::BodyKind::*;
    if name == "with" || program::directive(outer, name) && matches!(name, "for" | "if" | "else") {
        return outer;
    }
    let spec = notum_schema::lookup(context(outer), name)
        .or_else(|| notum_schema::lookup(notum_schema::Context::Inline, name))
        .or_else(|| notum_schema::command(name));
    match spec.map(|s| s.body) {
        Some(Math) if name == "math" => Mode::Notation,
        Some(Math) => Mode::Math,
        Some(Literal) => Mode::Code,
        Some(Table) => Mode::Table,
        Some(Data) => Mode::Data,
        Some(Bibliography) => Mode::Bibliography,
        Some(Graph) => Mode::Graph,
        Some(Chart) => Mode::Chart,
        Some(Draw) => Mode::Draw,
        Some(Plot) => Mode::Plot,
        Some(Blocks | Row | Panel) => Mode::Document,
        Option::None if outer == Mode::Document => Mode::Document,
        _ => Mode::Inline,
    }
}
