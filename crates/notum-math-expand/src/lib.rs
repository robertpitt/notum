//! Bounded, lexical shorthand for mathematical expressions. Definitions only
//! produce math source. They cannot execute TeX, read files or emit Notum blocks.
#![forbid(unsafe_code)]

mod authored;
mod import;
mod libraries;
mod shorthand;
pub use authored::{Authored, DeclarationRef};
pub use import::{MAX_IMPORT, Migration, extract_latex, extract_recovered, extract_selected};

use std::{borrow::Cow, collections::BTreeMap, fmt, ops::Range};

/// Bare control sequence names and arities exported by a bundled library.
/// Unknown libraries yield no commands.
pub fn library_commands(name: &str) -> impl Iterator<Item = (&'static str, usize)> {
    libraries::entries(name)
        .into_iter()
        .flatten()
        .map(|&(name, args, _)| (name, args))
}

/// Bare control sequences available when native math shorthand is enabled.
pub fn shorthand_commands() -> impl Iterator<Item = (&'static str, usize)> {
    shorthand::SYMBOLS
        .iter()
        .map(|(name, cmd)| (name.as_str(), cmd.args))
}

/// Default replacement for a bare shorthand name, for migration diagnostics.
/// This ignores lexical overrides. Use [Definitions::expand] to resolve a use.
pub fn shorthand_expansion(name: &str) -> Option<&'static str> {
    shorthand::SYMBOLS.get(name).map(|cmd| cmd.body.as_str())
}

const MAX_BYTES: usize = 64 << 10;
const MAX_DEFS: usize = 512;
const MAX_WORK: usize = 1 << 20;

#[derive(Debug, PartialEq, Eq)]
pub struct Error {
    /// Byte offset in the declaration list or the authored expression.
    pub offset: usize,
    pub message: String,
}
impl Error {
    fn new(offset: usize, message: impl Into<String>) -> Self {
        Self {
            offset,
            message: message.into(),
        }
    }
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for Error {}

#[derive(Clone, Debug)]
struct Command {
    args: usize,
    default: Option<String>,
    body: String,
}

type Scope = BTreeMap<String, Command>;

#[derive(Clone, Debug)]
pub struct Definitions {
    scopes: Vec<Scope>,
    native: bool,
    saved_native: Vec<bool>,
}

impl Default for Definitions {
    fn default() -> Self {
        Self {
            scopes: vec![Scope::new()],
            native: false,
            saved_native: vec![],
        }
    }
}

/// Consume a balanced argument. Escaped delimiters are ordinary characters.
fn group<'a>(input: &mut &'a str) -> Option<&'a str> {
    let rest = input.trim_start().strip_prefix('{')?;
    let mut depth = 0usize;
    let mut chars = rest.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' => {
                chars.next();
            }
            '{' => depth += 1,
            '}' if depth == 0 => {
                *input = &rest[i + 1..];
                return Some(&rest[..i]);
            }
            '}' => depth -= 1,
            _ => {}
        }
    }
    None
}

// A required operand of an explicit command can also be a single letter,
// digit or control word. Never consume a delimiter or a row break as an operand.
fn single_token<'a>(input: &mut &'a str) -> Option<&'a str> {
    let rest = input.trim_start();
    let len = if let Some(word) = rest.strip_prefix('\\') {
        let letters = word.bytes().take_while(u8::is_ascii_alphabetic).count();
        if letters == 0 {
            return None;
        }
        1 + letters
    } else {
        rest.chars()
            .next()
            .filter(|c| c.is_alphanumeric())?
            .len_utf8()
    };
    let (token, after) = rest.split_at(len);
    *input = after;
    Some(token)
}

/// TeX closes an optional argument at the first ungrouped closing bracket.
/// Require braces around nested pairs to avoid silently losing a suffix.
/// On malformed input do not resume an import inside the optional value.
fn optional<'a>(input: &mut &'a str) -> Result<Option<&'a str>, &'static str> {
    let Some(rest) = input.trim_start().strip_prefix('[') else {
        return Ok(None);
    };
    let mut chars = rest.char_indices();
    let mut braces = 0usize;
    let mut nested = 0usize;
    let mut ambiguous = false;
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' => {
                chars.next();
            }
            '{' => braces += 1,
            '}' if braces == 0 => break,
            '}' => braces -= 1,
            '[' if braces == 0 => {
                nested += 1;
                ambiguous = true;
            }
            ']' if braces == 0 && nested != 0 => nested -= 1,
            ']' if braces == 0 => {
                *input = &rest[i + 1..];
                if ambiguous {
                    return Err("group nested square brackets in braces");
                }
                return Ok(Some(&rest[..i]));
            }
            _ => {}
        }
    }
    *input = "";
    Err("unclosed optional maths argument")
}

fn plain_maths(value: &str) -> bool {
    value.len() <= 4096
        && !value.contains(['@', '$', '%'])
        && !value.contains("//")
        && !value
            .chars()
            .any(|c| c.is_control() && !c.is_ascii_whitespace())
}

fn arity(s: &str) -> Result<usize, &'static str> {
    s.trim()
        .parse()
        .ok()
        .filter(|n| *n <= 9)
        .ok_or("expected argument count 0 through 9")
}

struct Declaration<'a> {
    name: &'a str,
    args: usize,
    default: Option<&'a str>,
    body: &'a str,
}

fn declaration<'a>(input: &mut &'a str) -> Result<Declaration<'a>, &'static str> {
    let mut default = None;
    let (name, args) = if let Some(tail) = input.strip_prefix("@define") {
        let (opts, rest) = tail
            .trim_start()
            .strip_prefix('(')
            .and_then(|s| s.split_once(')'))
            .ok_or("expected @define(\"name\", args: 1)")?;
        *input = rest;
        let (key, count) = if let Some((k, opts)) = opts.split_once(',') {
            let (k2, val) = opts.split_once(':').ok_or("expected args: count")?;
            if k2.trim() != "args" {
                return Err("expected args: count");
            }
            (k, arity(val)?)
        } else {
            (opts, 0)
        };
        (
            key.trim()
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .ok_or("expected quoted math name")?,
            count,
        )
    } else if let Some(tail) = input.strip_prefix("\\newcommand") {
        *input = tail;
        let name = group(input)
            .and_then(|s| s.trim().strip_prefix('\\'))
            .ok_or("expected \\newcommand{\\name}")?;
        let args = if let Some(tail) = input.trim_start().strip_prefix('[') {
            let (n, rest) = tail.split_once(']').ok_or("missing ] in \\newcommand")?;
            *input = rest;
            default = optional(input)?;
            arity(n)?
        } else {
            0
        };
        (name, args)
    } else {
        return Err("expected @define or \\newcommand in @math");
    };
    let body = group(input).ok_or("expected braced mathematical replacement")?;
    Ok(Declaration {
        name,
        args,
        default,
        body: body.trim(),
    })
}

/// Generated bytes select the outermost authored invocation, including
/// its arguments. Unchanged parts retain their own source positions.
#[derive(Debug)]
pub struct Mapped<'a> {
    pub text: Cow<'a, str>,
    edits: Vec<Edit>,
}

#[derive(Debug)]
struct Edit {
    source: Range<usize>,
    output: Range<usize>,
}

impl Mapped<'_> {
    /// Convert a UTF-8 byte range in the expanded expression to the author's input.
    pub fn original_span(&self, span: Range<usize>) -> Range<usize> {
        let locate = |pos: usize, is_end: bool| {
            // An empty switch between two atoms belongs to neither atom.
            // End the left span before it and start the right span after it.
            let index = self.edits.partition_point(|e| {
                e.output.end < pos || (e.output.end == pos && !(is_end && e.output.is_empty()))
            });
            if let Some(edit) = self.edits.get(index)
                && pos > edit.output.start
            {
                return if is_end {
                    edit.source.end
                } else {
                    edit.source.start
                };
            }
            if index == 0 {
                pos
            } else {
                let prev = &self.edits[index - 1];
                prev.source.end + (pos - prev.output.end)
            }
        };
        let left = locate(span.start, false);
        if span.is_empty() {
            left..left
        } else {
            left..locate(span.end, true)
        }
    }
}

impl Definitions {
    /// Native document notation. Literal TeX migration uses Default instead.
    pub fn notum() -> Self {
        Self {
            native: true,
            ..Self::default()
        }
    }

    fn lookup(&self, name: &str) -> Option<&Command> {
        self.scopes
            .iter()
            .rev()
            .find_map(|s| s.get(name))
            .or_else(|| {
                if self.native {
                    shorthand::SYMBOLS.get(name)
                } else {
                    None
                }
            })
    }

    pub fn is_empty(&self) -> bool {
        !self.native && self.scopes.iter().all(Scope::is_empty)
    }

    /// Set document shorthand for the remainder of this lexical scope.
    pub fn set_shorthand(&mut self, enabled: bool) {
        self.native = enabled;
    }

    pub fn push_scope(&mut self) {
        self.saved_native.push(self.native);
        self.scopes.push(Scope::new());
    }

    pub fn pop_scope(&mut self) {
        if self.scopes.len() > 1 {
            self.native = self.saved_native.pop().expect("matching push_scope");
            self.scopes.pop();
        }
    }

    pub fn define(&mut self, name: &str, args: usize, body: &str) -> Result<(), Error> {
        self.define_command(name, args, None, body)
    }

    fn define_command(
        &mut self,
        name: &str,
        args: usize,
        default: Option<&str>,
        body: &str,
    ) -> Result<(), Error> {
        if name.is_empty() || name.len() > 64 || !name.bytes().all(|c| c.is_ascii_alphabetic()) {
            return Err(Error::new(
                0,
                "math name must contain 1 to 64 ASCII letters",
            ));
        }
        if self.scopes.iter().map(Scope::len).sum::<usize>() >= MAX_DEFS {
            return Err(Error::new(0, "maximum 512 active math definitions"));
        }
        if notum_math_syntax::is_builtin(name) {
            return Err(Error::new(
                0,
                format!("cannot redefine built-in maths command \\{name}"),
            ));
        }
        if args > 9
            || (args > 0 && body.trim().is_empty())
            || body.len() > 4096
            || body.contains('$')
        {
            return Err(Error::new(
                0,
                "expected up to 9 arguments and at most 4096 bytes of maths without $. Only a command without arguments can be empty",
            ));
        }
        if let Some(value) = default
            && (args == 0
                || !plain_maths(value)
                || value.contains('#')
                || import::unsafe_command(value))
        {
            return Err(Error::new(
                0,
                "expected an optional first argument with at most 4096 bytes of literal maths",
            ));
        }
        for (i, _) in body.match_indices('#') {
            if !matches!(body.as_bytes().get(i+1), Some(n @ b'1'..=b'9') if (n-b'0') as usize <= args)
            {
                return Err(Error::new(
                    0,
                    format!("invalid argument marker for \\{name}"),
                ));
            }
        }
        let scope = self.scopes.last_mut().unwrap();
        if scope.contains_key(name) {
            return Err(Error::new(0, format!("duplicate maths command \\{name}")));
        }
        scope.insert(
            name.to_owned(),
            Command {
                args,
                default: default.map(str::to_owned),
                body: body.to_owned(),
            },
        );
        Ok(())
    }

    fn load_one<'a>(&mut self, rest: &mut &'a str, added: &mut Vec<&'a str>) -> Result<(), Error> {
        if let Some(tail) = rest.strip_prefix("@use") {
            let Some((name, next)) = tail
                .trim_start()
                .strip_prefix('(')
                .and_then(|s| s.split_once(')'))
            else {
                return Err(Error::new(0, r#"expected @use("library")"#));
            };
            *rest = next;
            let entries=name.trim().strip_prefix('"').and_then(|s|s.strip_suffix('"'))
                .and_then(libraries::entries)
                .ok_or_else(||Error::new(0,"expected quoted notation library probability, statistics, algebra or calculus"))?;
            for &(name, args, body) in entries {
                self.define(name, args, body)?;
                added.push(name);
            }
        } else {
            let Declaration {
                name,
                args,
                default,
                body,
            } = declaration(rest).map_err(|e| Error::new(0, e))?;
            self.define_command(name, args, default, body)?;
            added.push(name);
        }
        Ok(())
    }

    /// Load a sequence of declarations atomically, without the outer @math.
    pub fn load(&mut self, source: &str) -> Result<(), Error> {
        let mut rest = source.trim_start();
        let mut added = Vec::new();
        while !rest.is_empty() {
            let offset = source.len() - rest.len();
            if let Err(mut e) = self.load_one(&mut rest, &mut added) {
                e.offset = offset;
                for name in added {
                    self.scopes.last_mut().unwrap().remove(name);
                }
                return Err(e);
            }
            rest = rest.trim_start();
        }
        Ok(())
    }

    pub fn expand<'a>(&self, expression: &'a str) -> Result<Cow<'a, str>, Error> {
        let mut remaining = MAX_WORK;
        self.expand_with_budget(expression, &mut remaining)
    }

    /// Expand with a compact mapping from generated bytes to author input.
    pub fn expand_mapped<'a>(&self, expression: &'a str) -> Result<Mapped<'a>, Error> {
        let mut edits = Vec::new();
        let mut remaining = MAX_WORK;
        let text = self.run(expression, &mut remaining, Some(&mut edits))?;
        Ok(Mapped { text, edits })
    }

    /// Charge intermediate input bytes against both caller and per-formula budgets.
    pub fn expand_with_budget<'a>(
        &self,
        expression: &'a str,
        remaining: &mut usize,
    ) -> Result<Cow<'a, str>, Error> {
        self.run(expression, remaining, None)
    }

    fn run<'a>(
        &self,
        expression: &'a str,
        remaining: &mut usize,
        edits: Option<&mut Vec<Edit>>,
    ) -> Result<Cow<'a, str>, Error> {
        if expression.len() > MAX_BYTES {
            return Err(Error::new(0, "equation exceeds 64 KiB"));
        }
        if self.is_empty() || !expression.contains('\\') {
            return Ok(Cow::Borrowed(expression));
        }
        let mut pass = Pass {
            defs: self,
            edits,
            work: MAX_WORK.min(*remaining),
            calls: 0,
        };
        let initial = pass.work;
        let result = pass.expand(expression, 0, None);
        *remaining -= initial - pass.work;
        result.map(Cow::Owned)
    }
}

struct Pass<'a> {
    edits: Option<&'a mut Vec<Edit>>,
    defs: &'a Definitions,
    work: usize,
    calls: usize,
}

// Preserve control-word boundaries without rescanning accumulated output.
// Individual fragments are scanned once even when a macro repeats a parameter.
#[derive(Default)]
struct Output {
    text: String,
    control_word: bool,
}
impl Output {
    fn append(&mut self, part: &str, offset: usize) -> Result<(), Error> {
        if part.is_empty() {
            return Ok(());
        }
        if part.as_bytes()[0].is_ascii_alphabetic() && self.control_word {
            self.text.push(' ');
        }
        if self.text.len() + part.len() > MAX_BYTES {
            return Err(Error::new(offset, "expanded equation exceeds 64 KiB"));
        }
        let prefix = part.trim_end_matches(|c: char| c.is_ascii_alphabetic());
        self.control_word = prefix.len() != part.len()
            && prefix.bytes().rev().take_while(|c| *c == b'\\').count() % 2 == 1;
        self.text.push_str(part);
        Ok(())
    }
}

impl Pass<'_> {
    // A joining space before a literal belongs to the preceding command.
    fn literal(
        &mut self,
        out: &mut Output,
        text: &str,
        depth: usize,
        offset: usize,
    ) -> Result<(), Error> {
        out.append(text, offset)?;
        if depth == 0
            && let Some(last) = self.edits.as_mut().and_then(|v| v.last_mut())
        {
            last.output.end = out.text.len() - text.len();
        }
        Ok(())
    }

    fn expand(
        &mut self,
        input: &str,
        depth: usize,
        origin: Option<usize>,
    ) -> Result<String, Error> {
        if depth > 32 {
            return Err(Error::new(
                origin.unwrap_or(0),
                "recursive maths command or expansion depth above 32",
            ));
        }
        self.work = self
            .work
            .checked_sub(input.len())
            .ok_or_else(|| Error::new(origin.unwrap_or(0), "math expansion work limit exceeded"))?;
        let mut out = Output::default();
        let mut rest = input;
        let mut pending = input;
        while let Some((_, tail)) = rest.split_once('\\') {
            let offset = origin.unwrap_or(input.len() - tail.len() - 1);
            let size = tail.bytes().take_while(u8::is_ascii_alphabetic).count();
            if size == 0 {
                // An escaped character such as the second slash in a matrix row break.
                rest = &tail[tail.chars().next().map_or(0, char::len_utf8)..];
                continue;
            }
            let name = &tail[..size];
            rest = &tail[size..];
            let Some(cmd) = self.defs.lookup(name) else {
                continue;
            };
            self.calls += 1;
            if self.calls > 4096 {
                return Err(Error::new(
                    offset,
                    "more than 4096 maths substitutions in one equation",
                ));
            }
            self.literal(
                &mut out,
                &pending[..pending.len() - tail.len() - 1],
                depth,
                offset,
            )?;
            let mut args = Vec::with_capacity(cmd.args);
            if let Some(default) = &cmd.default {
                let value = optional(&mut rest)
                    .map_err(|e| Error::new(offset, e))?
                    .unwrap_or(default);
                args.push(self.expand(value, depth + 1, Some(offset))?);
            }
            for i in args.len() + 1..=cmd.args {
                let arg = group(&mut rest)
                    .or_else(|| single_token(&mut rest))
                    .ok_or_else(|| {
                        Error::new(offset, format!("expected argument {i} for \\{name}"))
                    })?;
                args.push(self.expand(arg, depth + 1, Some(offset))?);
            }
            let mut replaced = Output::default();
            let mut body = cmd.body.as_str();
            while let Some((prefix, t)) = body.split_once('#') {
                replaced.append(prefix, offset)?;
                replaced.append(&args[(t.as_bytes()[0] - b'1') as usize], offset)?;
                body = &t[1..];
            }
            replaced.append(body, offset)?;
            let value = self.expand(&replaced.text, depth + 1, Some(offset))?;
            let start = out.text.len();
            out.append(&value, offset)?;
            if depth == 0
                && let Some(edits) = self.edits.as_mut()
            {
                edits.push(Edit {
                    source: offset..input.len() - rest.len(),
                    output: start..out.text.len(),
                });
            }
            pending = rest;
        }
        self.literal(&mut out, pending, depth, origin.unwrap_or(0))?;
        Ok(out.text)
    }
}
