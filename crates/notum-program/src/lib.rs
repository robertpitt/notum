//! Deterministic, offline source expansion for Notum programs.
#![forbid(unsafe_code)]

mod arguments;
mod bindings;
mod command;
mod grid;
mod interpolate;
mod master;
mod notation;
mod options;
mod prose;
pub use options::uses_options;
mod outline;
mod shortcuts;
mod source;
mod style;
mod theme;
pub use shortcuts::{Revision, heading, recover_labels, uses_shortcuts};

use bindings::{assignment, bind, component_arguments, expression_error, signature};
use command::Command;
use notum_expr::{Env, Value};
pub use source::Expansion;
use source::{MAX_BYTES, identifier, span};
use std::{collections::BTreeMap, fmt, ops::Range, rc::Rc};
use style::Styles;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    /// Half-open UTF-8 byte range in the original source.
    pub span: Range<usize>,
    pub message: String,
}

impl Error {
    pub fn new(span: Range<usize>, message: impl Into<String>) -> Self {
        Self {
            span,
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
type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Default)]
struct Scope<'s> {
    env: Env,
    styles: Styles,
    components: Vec<BTreeMap<&'s str, Rc<Component<'s>>>>,
    slot: Option<Rc<Slot<'s>>>,
}

struct Component<'s> {
    params: Vec<&'s str>,
    body: &'s str,
    captured: Scope<'s>,
}

struct Slot<'s> {
    body: &'s str,
    caller: Scope<'s>,
}

impl Scope<'_> {
    fn push(&mut self) {
        self.env.push_scope();
        self.styles.push();
        self.components.push(BTreeMap::new());
    }
    fn pop(&mut self) {
        self.env.pop_scope();
        self.styles.pop();
        self.components.pop();
    }
}

struct Engine<'s> {
    source: &'s str,
    out: Expansion,
    work: usize,
    steps: usize,
    depth: usize,
    call: Option<Range<usize>>,
    active: Vec<&'s str>,
    controls: usize,
    in_grid: bool,
    parent: Option<&'s str>,
    implicit_page: Option<(usize, Range<usize>)>,
}

/// Expand a raw UTF-8 source revision. No files are read. Existing block
/// syntax stays intact for the regular Notum parser and its resource limits.
pub fn expand(source: &str) -> Result<Expansion> {
    shortcuts::expand(source, None)
}

fn expand_native(source: &str) -> Result<Expansion> {
    if source.len() > MAX_BYTES {
        return Err(Error::new(0..0, "manuscript exceeds 16 MiB"));
    }
    let mut engine = Engine {
        source,
        out: Expansion::default(),
        work: 128 << 20,
        steps: 65536,
        depth: 0,
        call: None,
        active: vec![],
        controls: 0,
        in_grid: false,
        parent: None,
        implicit_page: None,
    };
    engine.out.original_len = source.len();
    let mut scope = Scope::default();
    scope.push();
    engine.walk(&mut scope, source)?;
    if let Some((offset, at)) = engine.implicit_page
        && let Some(fields) = scope.styles.defaults("page")
    {
        engine.out = theme::insert_page(engine.out, offset, at, fields)?;
    }
    outline::render(engine.out)
}

impl<'s> Engine<'s> {
    fn charge(&mut self, n: usize, at: &Range<usize>) -> Result<()> {
        self.work = self
            .work
            .checked_sub(n)
            .ok_or_else(|| Error::new(at.clone(), "program work exceeds 128 MiB"))?;
        Ok(())
    }

    fn step(&mut self, at: &Range<usize>) -> Result<()> {
        self.steps = self
            .steps
            .checked_sub(1)
            .ok_or_else(|| Error::new(at.clone(), "program exceeds 65536 expansion steps"))?;
        Ok(())
    }

    fn copy(&mut self, text: &str) -> Result<()> {
        if text.is_empty() {
            return Ok(());
        }
        let destination = self.call.clone().unwrap_or_else(|| span(self.source, text));
        self.out.write(text, destination, self.call.is_none())
    }

    fn generated(&mut self, value: &str, from: &str) -> Result<()> {
        self.out.write(
            value,
            self.call.clone().unwrap_or_else(|| span(self.source, from)),
            false,
        )
    }

    fn walk(&mut self, scope: &mut Scope<'s>, input: &'s str) -> Result<()> {
        let at = span(self.source, input);
        self.charge(input.len(), &at)?;
        if self.depth >= 48 {
            return Err(Error::new(at, "program nesting exceeds 48 levels"));
        }
        self.depth += 1;
        let mut pos = 0;
        let mut copied = 0;
        while pos < input.len() {
            let styled = matches!(
                self.parent,
                None | Some("box" | "columns" | "cell" | "region" | "subfigure")
            ) && scope.styles.implicit();
            if styled
                && (pos == 0 || input[..pos].ends_with('\n'))
                && let Some(length) = prose::paragraph(&input[pos..])
            {
                self.copy(&input[copied..pos])?;
                let body = &input[pos..pos + length];
                let fields = scope
                    .styles
                    .resolve("paragraph", "", span(self.source, body))?
                    .unwrap_or_default();
                let head = if fields.is_empty() {
                    "@paragraph {".to_string()
                } else {
                    format!("@paragraph({fields}) {{")
                };
                self.generated(&head, body)?;
                let parent = self.parent.replace("paragraph");
                self.walk(scope, body)?;
                self.parent = parent;
                self.generated("}", body)?;
                pos += length;
                copied = pos;
                continue;
            }
            let Some(skip) = input[pos..]
                .bytes()
                .position(|b| matches!(b, b'@' | b'$' | b'/' | b'\\') || styled && b == b'\n')
            else {
                break;
            };
            pos += skip;
            let rest = &input[pos..];
            let beginning = || {
                let before = input[..pos].trim_end_matches([' ', '\t', '\r']);
                before.is_empty() || before.ends_with('\n')
            };
            if let Some(after) = rest.strip_prefix('\\') {
                pos += 1 + after.chars().next().map_or(0, char::len_utf8);
                continue;
            }
            if rest.starts_with("//") && beginning() {
                pos += rest.find('\n').unwrap_or(rest.len());
                continue;
            }
            if rest.starts_with("${") {
                if let Some(len) = notum_syntax::program::grouped_math(rest) {
                    pos += len;
                    continue;
                }
                self.copy(&input[copied..pos])?;
                let (value, len) = self.interpolate(&scope.env, rest, false, false)?;
                if self.parent == Some("table") && value.contains('|') {
                    return Err(Error::new(
                        span(self.source, &rest[..len]),
                        "a table substitution cannot introduce a column separator",
                    ));
                }
                self.generated(&value, &rest[..len])?;
                pos += len;
                copied = pos;
                continue;
            }
            let Some(after) = rest.strip_prefix('@') else {
                pos += 1;
                continue;
            };
            let name = identifier(after);
            if after[name.len()..].starts_with("${") {
                return Err(Error::new(
                    span(self.source, &rest[..1 + name.len() + 2]),
                    "command names cannot be interpolated",
                ));
            }
            let command_start = beginning()
                || input[..pos].trim_end().ends_with('}')
                || matches!(name, "literal" | "ref" | "link")
                || (self.parent == Some("table")
                    && matches!(name, "span" | "rows")
                    && input[..pos].trim_end().ends_with('|'))
                || (name == "content" && !input[..pos].ends_with(char::is_alphanumeric));
            if name.is_empty() || !command_start {
                pos += 1;
                continue;
            }
            self.copy(&input[copied..pos])?;
            let cmd = Command::parse(self.source, rest, name)?;
            let taken = cmd.raw.len();
            let extra = self.run(scope, cmd, &rest[taken..])?;
            pos += taken + extra;
            copied = pos;
        }
        self.copy(&input[copied..])?;
        self.depth -= 1;
        Ok(())
    }

    fn run(&mut self, scope: &mut Scope<'s>, cmd: Command<'s>, after: &'s str) -> Result<usize> {
        let src = self.source;
        let at = span(src, cmd.raw);
        self.step(&at)?;
        let header = cmd.args.unwrap_or_default();
        match cmd.name {
            "let" | "fn" => assignment(src, &mut scope.env, cmd.name, header, &mut self.work)?,
            "grid" if cmd.body.is_some() => self.grid(scope, cmd, at)?,
            "theme" => {
                if self.depth != 1 {
                    return Err(Error::new(at, "@theme must be at document scope"));
                }
                let raw = style::declaration_name(header);
                let name = raw
                    .strip_prefix('"')
                    .and_then(|v| v.strip_suffix('"'))
                    .filter(|name| notum_schema::THEMES.contains(name))
                    .unwrap_or(raw);
                let body = self.options(&scope.env, cmd.body.unwrap_or_default())?;
                // Interpolated bodies have no byte-for-byte correspondence.
                // Anchor those diagnostics to the declaration, otherwise point
                // directly to the offending property, including nested roles.
                scope
                    .styles
                    .theme(name, &body, &mut self.arguments(&scope.env), |part| {
                        if !part.is_empty() && matches!(body, std::borrow::Cow::Borrowed(_)) {
                            span(src, part)
                        } else {
                            at.clone()
                        }
                    })?;
                if name != header.trim() {
                    self.generated("@theme(", cmd.raw)?;
                    self.copy(name)?;
                    self.generated(")", cmd.raw)?;
                } else {
                    let end = cmd
                        .body
                        .map_or(cmd.raw.len(), |body| span(cmd.raw, body).start - 1);
                    self.copy(cmd.raw[..end].trim_end())?;
                }
                if scope.styles.defaults("page").is_some() {
                    self.implicit_page = Some((self.out.text.len(), at));
                }
            }
            "style" | "template" | "master" => {
                let body = self.options(&scope.env, cmd.body.unwrap())?;
                scope.styles.declare(
                    cmd.name,
                    header,
                    &body,
                    &mut self.arguments(&scope.env),
                    at,
                )?;
            }
            "with" => {
                let body = cmd
                    .body
                    .ok_or_else(|| Error::new(at.clone(), "expected a body for @with"))?;
                let values = self.options(&scope.env, header)?;
                let values = options::normalize("with", &values, at.clone(), None, self.parent)?;
                let mut local = scope.clone();
                local.push();
                local
                    .styles
                    .with(&values, &mut self.arguments(&scope.env), at)?;
                self.generated("\n", cmd.raw)?;
                self.walk(&mut local, body)?;
                self.generated("\n", cmd.raw)?;
            }
            "define" => {
                let (name, params) = signature(src, header)?;
                let reserved = notum_schema::command(name).is_some()
                    || matches!(
                        name,
                        "content"
                            | "else"
                            | "let"
                            | "fn"
                            | "if"
                            | "for"
                            | "define"
                            | "style"
                            | "template"
                            | "master"
                            | "cell"
                            | "region"
                            | "ref"
                            | "link"
                            | "literal"
                    );
                if reserved {
                    return Err(Error::new(span(src, name), "reserved component name"));
                }
                if scope.components.iter().map(BTreeMap::len).sum::<usize>() >= 256 {
                    return Err(Error::new(at, "expected at most 256 visible components"));
                }
                let definition = Component {
                    params,
                    body: cmd.body.unwrap(),
                    captured: scope.clone(),
                };
                if scope
                    .components
                    .last_mut()
                    .unwrap()
                    .insert(name, Rc::new(definition))
                    .is_some()
                {
                    return Err(Error::new(span(src, name), "duplicate component name"));
                }
            }
            "if" => {
                let Value::Bool(test) = scope
                    .env
                    .eval_with_budget(header, &mut self.work)
                    .map_err(|e| expression_error(src, header, e))?
                else {
                    return Err(Error::new(
                        span(src, header),
                        "expected a boolean condition",
                    ));
                };
                let next = after.trim_start();
                let mut extra = 0;
                let mut chosen = test.then_some(cmd.body.unwrap());
                if let Some(tail) = next.strip_prefix('@')
                    && identifier(tail) == "else"
                {
                    let other = Command::parse(src, next, "else")?;
                    if other.args.is_some() {
                        return Err(Error::new(
                            span(src, other.raw),
                            "unexpected @else arguments",
                        ));
                    }
                    if !test {
                        chosen = other.body;
                    }
                    extra = after.len() - next.len() + other.raw.len();
                }
                if let Some(body) = chosen {
                    scope.push();
                    self.controls += 1;
                    self.walk(scope, body)?;
                    self.controls -= 1;
                    scope.pop();
                }
                return Ok(extra);
            }
            "else" => return Err(Error::new(at, "@else requires a preceding @if")),
            "for" => self.repeat(scope, header, cmd.body.unwrap())?,
            "content" => {
                if cmd.args.is_some() || cmd.body.is_some() {
                    return Err(Error::new(
                        at,
                        "@content takes neither arguments nor a body",
                    ));
                }
                let Some(slot) = scope.slot.clone() else {
                    return Err(Error::new(at, "@content requires a component body"));
                };
                let mut caller = slot.caller.clone();
                caller.push();
                let call = self.call.take();
                self.walk(&mut caller, slot.body)?;
                self.call = call;
            }
            "include" => {
                if self.controls != 0 || !self.active.is_empty() || cmd.raw.contains("${") {
                    return Err(Error::new(
                        at,
                        "@include must use a literal path outside generated content",
                    ));
                }
                self.copy(cmd.raw)?;
            }
            name => {
                if let Some(component) = scope.components.iter().rev().find_map(|m| m.get(name)) {
                    self.invoke(scope, &cmd, component)?;
                } else if self.active.contains(&name) {
                    return Err(Error::new(
                        at,
                        "recursive component calls are not supported",
                    ));
                } else {
                    self.native(scope, &cmd)?
                }
            }
        }
        Ok(0)
    }

    fn repeat(&mut self, scope: &mut Scope<'s>, header: &'s str, body: &'s str) -> Result<()> {
        let name = identifier(header);
        let tail = header[name.len()..].trim_start();
        let Some(expression) = tail
            .strip_prefix("in")
            .filter(|s| s.starts_with(char::is_whitespace))
        else {
            return Err(Error::new(
                span(self.source, header),
                "expected @for item in expression",
            ));
        };
        bindings::declaration_name(self.source, name)?;
        let Value::List(values) = scope
            .env
            .eval_with_budget(expression, &mut self.work)
            .map_err(|e| expression_error(self.source, expression, e))?
        else {
            return Err(Error::new(
                span(self.source, expression),
                "expected a list or range",
            ));
        };
        let at = span(self.source, header);
        self.controls += 1;
        for (index, value) in values.into_iter().enumerate() {
            self.step(&at)?;
            if index > 0
                && !body
                    .trim_start_matches([' ', '\t'])
                    .starts_with(['\n', '\r'])
                && !self.out.text.ends_with('\n')
            {
                self.generated("\n", header)?;
            }
            scope.push();
            bind(self.source, &mut scope.env, name, value, None)?;
            self.walk(scope, body)?;
            scope.pop();
        }
        self.controls -= 1;
        Ok(())
    }

    fn invoke(
        &mut self,
        scope: &Scope<'s>,
        cmd: &Command<'s>,
        component: &Component<'s>,
    ) -> Result<()> {
        let src = self.source;
        let at = span(src, cmd.raw);
        if self.active.len() >= 16 {
            return Err(Error::new(at, "component call depth exceeds 16"));
        }
        let args = component_arguments(src, cmd, &component.params)?;
        let mut local = component.captured.clone();
        local.push();
        for (param, expr) in args {
            let value = scope
                .env
                .eval_with_budget(expr, &mut self.work)
                .map_err(|e| expression_error(src, expr, e))?;
            // Forward the original argument through wrappers that pass it unchanged.
            let origin = scope.env.origin(expr).unwrap_or_else(|| span(src, expr));
            bind(src, &mut local.env, param, value, Some(origin.clone()))
                .map_err(|e| Error::new(origin, e.message))?;
        }
        local.slot = cmd.body.map(|body| {
            Rc::new(Slot {
                body,
                caller: scope.clone(),
            })
        });
        self.active.push(cmd.name);
        let previous = self.call.clone();
        self.call.get_or_insert(at);
        self.controls += 1;
        self.walk(&mut local, component.body)?;
        self.controls -= 1;
        self.active.pop();
        self.call = previous;
        Ok(())
    }

    fn native(&mut self, scope: &mut Scope<'s>, cmd: &Command<'s>) -> Result<()> {
        let src = self.source;
        if cmd.name == "page" {
            self.implicit_page = None;
        }
        let args = cmd.args.unwrap_or_default();
        let header_end = cmd
            .args
            .map_or(1 + cmd.name.len(), |a| span(cmd.raw, a).end + 1);
        let header = &cmd.raw[..header_end];
        let options = self.options(&scope.env, args)?;
        let parent = self.parent;
        let options = options::normalize(
            cmd.name,
            &options,
            span(src, header),
            Some(&mut self.arguments(&scope.env)),
            parent,
        )?;
        let master = master::resolve(&scope.styles, cmd.name, &options, span(src, header))?;
        let options = master.as_deref().unwrap_or(&options);
        let resolved =
            scope
                .styles
                .resolve_in(cmd.name, options, self.parent, span(src, header))?;
        let values = resolved.as_deref().unwrap_or(options);
        let wrapper = scope.styles.wrapper(cmd.name, values, span(src, header))?;
        let values = wrapper.as_ref().map_or(values, |(_, kept)| kept.as_str());
        if values != args {
            self.copy(&header[..1 + cmd.name.len()])?;
            // A style can itself supply named positionals, e.g. paper or count.
            let values =
                options::normalize(cmd.name, values, span(src, header), None, self.parent)?;
            if !values.is_empty() {
                self.write_options(cmd.name, header, args, &values)?;
            }
        } else {
            self.copy(header)?
        }
        if let Some(body) = cmd.body {
            let range = span(cmd.raw, body);
            self.copy(&cmd.raw[header_end..range.start])?;
            if cmd.name == "math" {
                self.notation(body)?;
            } else if matches!(cmd.name, "code" | "literal" | "sources") {
                self.copy(body)?;
            } else {
                scope.push();
                let saved = wrapper
                    .map(|(fields, _)| std::mem::replace(&mut scope.styles.layer, Rc::new(fields)));
                let parent = self.parent.replace(cmd.name);
                self.walk(scope, body)?;
                self.parent = parent;
                if let Some(layer) = saved {
                    scope.styles.layer = layer;
                }
                scope.pop();
            }
            self.copy(&cmd.raw[range.end..])?;
        }
        Ok(())
    }
}
