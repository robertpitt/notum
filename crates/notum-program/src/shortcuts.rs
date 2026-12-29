//! Lower only the authored revision. Generated strings never get a second
//! chance to become commands, links, or block syntax.
use crate::{
    Error, Expansion, Result, expand_native,
    source::{MAX_BYTES, span},
};
use notum_diagnostics::FileId;
use notum_syntax::{
    Command, Mode, TokenKind, Tree,
    shortcuts::{fence, image, image_path},
};

/// An authored revision and its recoverable syntax. Keeping both together
/// prevents expansion from interpreting token offsets from an earlier edit.
pub struct Revision<'s> {
    syntax: notum_syntax::Snapshot<'s>,
    expansion: std::sync::OnceLock<Result<std::sync::Arc<Expansion>>>,
}

impl<'s> Revision<'s> {
    pub fn parse(file: FileId, source: &'s str) -> Self {
        Self::new(notum_syntax::Snapshot::new(file, source))
    }

    pub fn new(syntax: notum_syntax::Snapshot<'s>) -> Self {
        Self {
            syntax,
            expansion: Default::default(),
        }
    }

    pub fn syntax(&self) -> &notum_syntax::Snapshot<'s> {
        &self.syntax
    }

    pub fn tree(&self) -> &Tree {
        self.syntax.tree()
    }

    pub fn expand(&self) -> Result<Expansion> {
        expand(self.syntax.source(), Some(self.tree()))
    }

    /// Share the immutable expansion and inverse map with validation.
    pub fn shared_expansion(&self) -> Result<std::sync::Arc<Expansion>> {
        self.expansion
            .get_or_init(|| self.expand().map(std::sync::Arc::new))
            .clone()
    }

    pub fn into_tree(self) -> Tree {
        self.syntax.into_tree()
    }
}

/// Conservative dispatch used by the parser and project analysis.
pub fn uses_shortcuts(source: &str) -> bool {
    source.contains('`')
        || source.contains("[#")
        || source.contains("](")
        || source.lines().any(|line| {
            let text = line.trim_start();
            text.starts_with("~~~")
                || text.starts_with("####")
                || heading(text).is_some()
                || item(text).is_some()
                || text.starts_with('|') && text.trim_end().ends_with('|')
        })
}

/// Recover complete authored heading IDs in an incomplete revision. The
/// supplied syntax tree must belong to the same byte-for-byte revision.
/// Never suggest labels from code, examples or embedded languages.
pub fn recover_labels(source: &str, tree: &Tree) -> Vec<std::ops::Range<usize>> {
    source
        .lines()
        .filter_map(|row| {
            let text = row.trim_start_matches([' ', '\t']);
            let (_, title) = heading(text)?;
            let (_, key) = heading_label(title)?;
            (label(key) && block_start(tree, span(source, text).start)).then(|| span(source, key))
        })
        .take(32768)
        .collect()
}

fn block_start(tree: &Tree, at: usize) -> bool {
    tree.token_at(at).is_some_and(|token| {
        token.mode == Mode::Document && token.span.start == at && token.kind == TokenKind::Text
    })
}

fn heading_label(title: &str) -> Option<(&str, &str)> {
    title
        .strip_suffix('}')?
        .rsplit_once("{#")
        .filter(|(body, _)| body.ends_with(char::is_whitespace))
}

pub(super) fn expand(source: &str, tree: Option<&Tree>) -> Result<Expansion> {
    if source.len() > MAX_BYTES || !uses_shortcuts(source) {
        return expand_native(source);
    }
    let lowered = match tree {
        Some(tree) => lower(source, tree)?,
        None => lower(source, &notum_syntax::parse(FileId(0), source))?,
    };
    let expanded = expand_native(&lowered.text)
        .map_err(|e| Error::new(lowered.original_span(e.span), e.message))?;
    lowered.compose(expanded)
}

fn lower(source: &str, tree: &Tree) -> Result<Expansion> {
    let mut shortcuts = Lower {
        source,
        tree,
        out: Expansion::default(),
    };
    shortcuts.out.original_len = source.len();
    shortcuts.blocks()?;
    Ok(shortcuts.out)
}

/// The command name and trimmed title of a Markdown heading line.
pub fn heading(text: &str) -> Option<(&'static str, &str)> {
    let after = text.trim_start_matches('#');
    let name = match text.len() - after.len() {
        1 => "@section",
        2 => "@subsection",
        3 => "@subsubsection",
        _ => return None,
    };
    after
        .starts_with([' ', '\t'])
        .then_some((name, after.trim()))
}

/// Item counters come from ordinary Notum list numbering.
fn item(text: &str) -> Option<(bool, &str)> {
    let (ordered, after) = if let Some(after) = text.strip_prefix(['-', '*', '+']) {
        (false, after)
    } else {
        let after = text.trim_start_matches(|c: char| c.is_ascii_digit());
        if after.len() == text.len() {
            return None;
        }
        (true, after.strip_prefix('.')?)
    };
    let body = after.trim_start();
    (after.len() > body.len() && !body.is_empty()).then_some((ordered, body))
}

fn label(key: &str) -> bool {
    !key.is_empty()
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.:".contains(&b))
}

struct Lower<'s, 'tree> {
    source: &'s str,
    tree: &'tree Tree,
    out: Expansion,
}

fn line(input: &str) -> &str {
    input.split_once('\n').map_or(input, |(line, _)| line)
}

fn escape_text(out: &mut String, text: &str) {
    for c in text.chars() {
        if "@~{}*$[]\\/".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
}

impl<'s, 'tree> Lower<'s, 'tree> {
    fn copy(&mut self, text: &str) -> Result<()> {
        self.out.write(text, span(self.source, text), true)
    }

    fn emit(&mut self, text: &str, origin: &str) -> Result<()> {
        self.out.write(text, span(self.source, origin), false)
    }

    fn token(&self, text: &str) -> Option<(Mode, TokenKind)> {
        let at = span(self.source, text).start;
        let token = self.tree.token_at(at)?;
        (token.span.start == at).then_some((token.mode, token.kind))
    }

    fn blocks(&mut self) -> Result<()> {
        let mut rest = self.source;
        while !rest.is_empty() {
            let raw = line(rest);
            let text = raw.trim_start_matches([' ', '\t']);
            // Only candidate block starts need a syntax lookup. Ordinary
            // prose and command lines still pass through inline lowering.
            let token = match text.as_bytes().first() {
                Some(b'`' | b'~' | b'|' | b'#' | b'!' | b'-' | b'*' | b'+' | b'0'..=b'9') => {
                    self.token(text)
                }
                _ => None,
            };
            let block = token == Some((Mode::Document, TokenKind::Text));
            let len = match token {
                Some((_, TokenKind::FencedCode)) => {
                    let input = &rest[raw.len() - text.len()..];
                    raw.len() - text.len() + self.code(input, None)?
                }
                Some((_, TokenKind::PipeRow)) => self.table(rest)?,
                _ if block
                    && text.starts_with("####")
                    && text.trim_start_matches('#').starts_with([' ', '\t']) =>
                {
                    return Err(Error::new(
                        span(self.source, text),
                        "headings support three levels. Use ### Details or a bold paragraph",
                    ));
                }
                _ if block && text.starts_with("![") && self.figure(text.trim_end())? => raw.len(),
                _ if block && let Some((name, title)) = heading(text) => {
                    self.heading(text.trim_end(), name, title)?;
                    raw.len()
                }
                _ if block && let Some((ordered, _)) = item(text) => self.list(rest, ordered)?,
                _ if let Some((start, cmd, input)) = self.fenced_command(raw) => {
                    self.inline(&raw[..start])?;
                    self.code(input, Some(cmd))?;
                    cmd.span.end - span(self.source, raw).start
                }
                _ => {
                    self.inline(raw)?;
                    raw.len()
                }
            };
            rest = &rest[len..];
            if rest.starts_with('\n') {
                self.copy(&rest[..1])?;
                rest = &rest[1..];
            }
        }
        Ok(())
    }

    fn figure(&mut self, text: &str) -> Result<bool> {
        let Some(img) = image(text).filter(|img| img.len == text.len()) else {
            return Ok(false);
        };
        let Some(path) = image_path(img.destination) else {
            return Ok(false);
        };
        let mut figure = format!("@figure(\"{path}\"");
        if !img.alt.is_empty() && !img.alt.contains(['"', '\\']) && !img.alt.contains("${") {
            figure.push_str(&format!(", alt: \"{}\"", img.alt));
        }
        figure.push_str(") { ");
        let caption = img.title.filter(|t| !t.is_empty()).unwrap_or(img.alt);
        escape_text(&mut figure, if caption.is_empty() { path } else { caption });
        figure.push_str(" }");
        self.emit(&figure, text)?;
        Ok(true)
    }

    fn heading(&mut self, line: &'s str, name: &str, title: &'s str) -> Result<()> {
        let hashes = &line[..line.len() - line.trim_start_matches('#').len()];
        self.emit(name, hashes)?;
        let mut text = title;
        if let Some((body, key)) = heading_label(title) {
            if !label(key) {
                return Err(Error::new(
                    span(self.source, key),
                    "expected a label after {#",
                ));
            }
            self.emit("(id: \"", hashes)?;
            self.copy(key)?;
            self.emit("\")", key)?;
            text = body.trim_end();
        }
        if text.is_empty() {
            return Err(Error::new(
                span(self.source, hashes),
                "expected a heading title",
            ));
        }
        self.emit(" { ", hashes)?;
        self.inline(text)?;
        self.emit(" }", line)
    }

    fn list(&mut self, rest: &'s str, ordered: bool) -> Result<usize> {
        let first = line(rest);
        let indent = |s: &str| {
            s.chars()
                .take_while(|c| c.is_whitespace())
                .map(|c| if c == '\t' { 4 } else { 1 })
                .sum::<usize>()
        };
        let base = indent(first);
        let mut previous = base;
        self.emit("@list(markers: on) {\n", first)?;
        let mut end = 0;
        let mut last = first;
        for raw in rest.split_inclusive('\n') {
            let row = line(raw).trim_end();
            let text = row.trim_start();
            let depth = indent(row);
            if text.is_empty() || depth < base {
                break;
            }
            if let Some((kind, body)) = item(text) {
                if !block_start(self.tree, span(self.source, text).start)
                    || depth == base && kind != ordered
                {
                    break;
                }
                if end != 0 {
                    self.emit("\n", last)?;
                }
                self.copy(&row[..row.len() - body.len()])?;
                self.inline(body)?;
                previous = depth;
            } else if depth > previous
                && !text.starts_with(['#', '}'])
                && !text.starts_with("//")
                && (!text.starts_with('@')
                    || text.starts_with("@ref(")
                    || text.starts_with("@link(")
                    || text.starts_with("@literal")
                    || notum_syntax::shortcuts::mention(text))
                && self
                    .tree
                    .token_at(span(self.source, text).start)
                    .is_some_and(|t| {
                        t.mode == Mode::Document
                            || matches!(t.kind, TokenKind::CodeSpan | TokenKind::Dollar)
                    })
            {
                self.emit(" ", &row[..row.len() - text.len()])?;
                self.inline(text)?;
            } else {
                break;
            }
            last = row;
            end = span(rest, line(raw)).end;
        }
        self.emit("\n}", last)?;
        Ok(end)
    }

    fn table(&mut self, rest: &'s str) -> Result<usize> {
        let first = line(rest).trim();
        let mut rows = rest.split_inclusive('\n');
        rows.next();
        let align = rows.next().and_then(|row| {
            let row = row.trim();
            matches!(self.token(row), Some((_, TokenKind::PipeRow)))
                .then(|| notum_syntax::shortcuts::alignment(&row[1..row.len() - 1]))?
        });
        let open = match &align {
            Some(value) => format!("@table(escaped: on, align: [{value}]) {{\n"),
            None => "@table(escaped: on) {\n".into(),
        };
        self.emit(&open, first)?;
        let mut end = 0;
        let mut last = first;
        for (i, raw) in rest.split_inclusive('\n').enumerate() {
            let row = raw.trim();
            if !matches!(self.token(row), Some((_, TokenKind::PipeRow))) {
                break;
            }
            last = row;
            end = span(rest, line(raw)).end;
            if i == 1 && align.is_some() {
                continue;
            }
            // Keep commands and unmatched braces inert. Only complete,
            // authored scalar substitutions pass through to the evaluator.
            let cells = &row[1..row.len() - 1];
            let mut rest = cells;
            while let Some(i) = rest.find("${") {
                let Some(end) = notum_syntax::program::delimiter(&rest[i + 2..], b'}') else {
                    break;
                };
                if let Some(len) = notum_syntax::program::grouped_math(&rest[i..]) {
                    self.cell_data(&rest[..i + len])?;
                    rest = &rest[i + len..];
                    continue;
                }
                let len = end + 3;
                let escaped = rest[..i].bytes().rev().take_while(|&b| b == b'\\').count() % 2 == 1;
                if escaped {
                    self.cell_data(&rest[..i + len])?;
                } else {
                    self.cell_data(&rest[..i])?;
                    self.copy(&rest[i..i + len])?;
                }
                rest = &rest[i + len..];
            }
            self.cell_data(rest)?;
            self.emit("\n", row)?;
        }
        self.emit("}", last)?;
        Ok(end)
    }

    fn cell_data(&mut self, data: &str) -> Result<()> {
        if !data.contains(['@', '$', '{', '}', '\\', '/']) {
            return self.copy(data);
        }
        let mut escaped = String::with_capacity(data.len());
        for c in data.chars() {
            if matches!(c, '@' | '$' | '{' | '}' | '\\' | '/') {
                escaped.push('\\');
            }
            escaped.push(c);
        }
        self.emit(&escaped, data)
    }

    // The header may follow a container opener, e.g. @box { @code(...).
    // Only the syntax tree can distinguish such a command from literal text.
    fn fenced_command(&self, raw: &str) -> Option<(usize, &'tree Command, &'s str)> {
        raw.match_indices("@code").find_map(|(start, marker)| {
            let at = span(self.source, marker).start;
            let cmd = self.tree.command_at(at)?;
            if cmd.span.start != at || &self.source[cmd.name.clone()] != "code" {
                return None;
            }
            let last = self.tree.token_at(cmd.span.end - 1)?;
            (last.kind == TokenKind::FencedCode)
                .then(|| (start, cmd, &self.source[last.span.clone()]))
        })
    }

    fn code(&mut self, input: &str, cmd: Option<&Command>) -> Result<usize> {
        let parsed = fence(input);
        if !parsed.closed {
            return Err(Error::new(
                span(self.source, line(input)),
                "expected matching closing code fence",
            ));
        }
        let block = &input[..parsed.end];
        let hint = input[..parsed.content.start]
            .trim_start_matches(input.as_bytes()[0] as char)
            .trim();
        let content = &input[parsed.content];
        if content.len() > 256 * 1024 {
            return Err(Error::new(
                span(self.source, block),
                "code block exceeds 256 KiB",
            ));
        }
        let mut encoded = String::new();
        if let Some(cmd) = cmd {
            if !hint.is_empty() {
                return Err(Error::new(
                    span(self.source, hint),
                    "expected a bare fence after @code. Put language and options on @code",
                ));
            }
            for key in cmd.args.iter().filter_map(|arg| arg.name.as_ref()) {
                if &self.source[key.clone()] == "escaped" {
                    return Err(Error::new(
                        key.clone(),
                        "escaped is internal to fenced code",
                    ));
                }
            }
            // Keep expressions in authored options mapped byte for byte.
            let header = &self.source[cmd.span.start..cmd.name.end];
            self.emit("@code(escaped: on", header)?;
            if let Some(args) = &cmd.arguments
                && !self.source[args.clone()].trim().is_empty()
            {
                self.emit(", ", header)?;
                self.copy(&self.source[args.clone()])?;
            }
        } else {
            encoded.push_str("@code(escaped: on");
            // A standalone hint can hold any text. Only a plain first word names a language.
            if let Some(language) = hint.split_whitespace().next().filter(|word| {
                word.len() <= 64
                    && word.starts_with(|c: char| c.is_ascii_alphabetic())
                    && word.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            }) {
                encoded.push_str(", language: ");
                encoded.push_str(language);
            }
        }
        encoded.push_str(") {\n");
        for c in content.chars() {
            if matches!(c, '{' | '}' | '\\') {
                encoded.push('\\');
            }
            encoded.push(c);
        }
        encoded.push_str("\n}");
        self.emit(&encoded, block)?;
        Ok(parsed.end)
    }

    fn inline(&mut self, text: &'s str) -> Result<()> {
        let mut rest = text;
        let mut copied = 0;
        while let Some(i) = rest.bytes().position(|b| matches!(b, b'[' | b'`')) {
            rest = &rest[i..];
            let at = span(self.source, rest).start;
            let Some(token) = self.tree.token_at(at) else {
                break;
            };
            let start = text.len() - rest.len();
            if token.span.start == at
                && token.kind == TokenKind::CodeSpan
                && token.span.len() <= rest.len()
            {
                let len = token.span.len();
                let literal = &rest[1..len - 1];
                self.copy(&text[copied..start])?;
                if literal.contains(['{', '}', '\\']) || literal.trim().is_empty() {
                    let mut escaped = String::new();
                    escape_text(&mut escaped, literal);
                    self.emit(&escaped, &rest[..len])?;
                } else {
                    self.emit("@literal { ", &rest[..1])?;
                    self.copy(literal)?;
                    self.emit(" }", &rest[len - 1..len])?;
                }
                copied = start + len;
                rest = &rest[len..];
                continue;
            }
            if !matches!(token.mode, Mode::Document | Mode::Inline)
                || token.kind != TokenKind::Text
                || token.span.start != at
                || !rest.starts_with('[')
            {
                rest = &rest[1..];
                continue;
            }
            // Inline artwork and non-local destinations use their alt text.
            if start > copied
                && text[..start].ends_with('!')
                && !text[..start].ends_with("\\!")
                && let Some(img) = image(&text[start - 1..])
            {
                self.copy(&text[copied..start - 1])?;
                copied = start - 1 + img.len;
                let mut alt = String::new();
                escape_text(&mut alt, img.alt);
                self.emit(&alt, &text[start - 1..copied])?;
                rest = &text[copied..];
                continue;
            }
            let Some(close) = rest[1..].find(['[', ']']) else {
                break;
            };
            let close = close + 1;
            if rest.as_bytes()[close] != b']' {
                rest = &rest[close..];
                continue;
            }
            let body = &rest[1..close];
            let len = if let Some(key) = body.strip_prefix('#') {
                if !label(key) {
                    return Err(Error::new(
                        span(self.source, body),
                        "expected a label in [#label]",
                    ));
                }
                self.copy(&text[copied..start])?;
                self.emit("@ref(\"", &rest[..2])?;
                self.copy(key)?;
                self.emit("\")", &rest[close..=close])?;
                close + 1
            } else if let Some(target) = rest[close + 1..].strip_prefix('(')
                && let Some(end) = target.bytes().take(2049).position(|b| b == b')')
            {
                let url = &target[..end];
                if body.contains(['{', '}', '\\']) || url.contains(['"', '\\', '{', '}']) {
                    return Err(Error::new(
                        span(self.source, url),
                        "expected a plain link label and HTTPS URL",
                    ));
                }
                self.copy(&text[copied..start])?;
                let len = close + 3 + end;
                if let Some(key) = url.strip_prefix('#') {
                    if !label(key) || body.is_empty() || body.contains(['"', '@', '$']) {
                        return Err(Error::new(
                            span(self.source, &rest[..len]),
                            "use [plain text](#label) for an internal link",
                        ));
                    }
                    self.emit("@ref(\"", &rest[..1])?;
                    self.copy(key)?;
                    self.emit("\", text: \"", &rest[..1])?;
                    self.copy(body)?;
                    self.emit("\")", &rest[len - 1..len])?;
                } else {
                    self.emit("@link(\"", &rest[..1])?;
                    self.copy(url)?;
                    self.emit("\") { ", &rest[..1])?;
                    self.copy(body)?;
                    self.emit(" }", &rest[len - 1..len])?;
                }
                len
            } else {
                rest = &rest[close + 1..];
                continue;
            };
            copied = start + len;
            rest = &rest[len..];
        }
        self.copy(&text[copied..])
    }
}
