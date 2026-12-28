//! Literal, top-level declarations only. This deliberately does not interpret TeX.
mod recovery;
use super::{Command, Definitions, Error, MAX_DEFS, MAX_WORK, arity, group, optional, plain_maths};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

/// Input is read into memory once and is never executed.
pub const MAX_IMPORT: usize = 16 << 20;

#[derive(Debug, Default)]
pub struct Migration {
    /// Standalone Notum block, empty if nothing was accepted.
    pub source: String,
    /// Offsets refer to the original TeX bytes, even after comment removal.
    pub diagnostics: Vec<Error>,
    pub imported: usize,
}

// A skipped declaration can still typeset under a different, implicit meaning.
// Keep this advice on the existing omission, outside the exported manuscript.
fn omission(offset: usize, name: &str, message: impl Into<String>) -> Error {
    let mut error = Error::new(offset, message);
    if let Some(body) = super::shorthand_expansion(name) {
        error.message.push_str(&format!(
            ". Notum defaults to {body} for \\{name}. Review with @math(shorthand: off) before using this notation."
        ));
    }
    error
}

// Preserve byte offsets while ignoring comments and escaped percent signs.
fn mask_comments(src: &str) -> String {
    let mut masked = String::with_capacity(src.len());
    for line in src.split_inclusive('\n') {
        let mut escaped = false;
        let mut comment = false;
        for ch in line.chars() {
            if ch == '%' && !escaped {
                comment = true
            }
            if comment && ch != '\n' {
                for _ in 0..ch.len_utf8() {
                    masked.push(' ');
                }
            } else {
                masked.push(ch);
            }
            escaped = !escaped && ch == '\\';
        }
    }
    masked
}

fn word<'a>(s: &mut &'a str) -> &'a str {
    let n = s.bytes().take_while(u8::is_ascii_alphabetic).count();
    let name = &s[..n];
    *s = &s[n..];
    name
}

fn macro_name<'a>(s: &mut &'a str) -> Option<&'a str> {
    let name = if let Some(unwrapped) = group(s) {
        let mut key = unwrapped.trim().strip_prefix('\\')?;
        let name = word(&mut key);
        if !key.is_empty() {
            return None;
        }
        name
    } else {
        *s = s.trim_start().strip_prefix('\\')?;
        word(s)
    };
    (!name.is_empty() && name.len() <= 64).then_some(name)
}

fn replacement(
    kind: &str,
    star: bool,
    rest: &mut &str,
    recover: bool,
) -> Result<Command, &'static str> {
    let mut args = 0;
    let mut default = None;
    if kind == "DeclareMathAlphabet" {
        return recovery::alphabet(rest);
    }
    if kind == "let" {
        return recovery::alias(rest);
    }
    if matches!(kind, "def" | "gdef") {
        while let Some(next) = rest.strip_prefix('#') {
            args += 1;
            if args > 9 || next.as_bytes().first() != Some(&(b'0' + args as u8)) {
                return Err("expected consecutive parameters #1 through #9");
            }
            *rest = &next[1..];
        }
    } else if kind == "NewDocumentCommand"
        || recover && matches!(kind, "RenewDocumentCommand" | "ProvideDocumentCommand")
    {
        let spec = group(rest).ok_or("expected a literal argument specification")?;
        for token in spec.split_ascii_whitespace().flat_map(str::bytes) {
            if token != b'm' || args == 9 {
                return Err("only mandatory m arguments are supported");
            }
            args += 1;
        }
    } else if let Some(tail) = rest.trim_start().strip_prefix('[') {
        let (n, next) = tail.split_once(']').ok_or("missing argument count")?;
        *rest = next;
        if let Some(value) = optional(rest)? {
            if !(kind == "newcommand"
                || recover && matches!(kind, "renewcommand" | "providecommand"))
                || !plain_maths(value)
            {
                return Err("expected a literal optional default on newcommand");
            }
            default = Some(value.to_owned());
        }
        args = arity(n)?;
    }
    let body = group(rest)
        .ok_or("expected a braced body without parameter delimiters")?
        .trim();
    if !(plain_maths(body)
        || recover && body.len() <= 4096 && recovery::text_or_math(body).is_some_and(plain_maths))
    {
        return Err("expected at most 4096 bytes of plain maths");
    }
    if kind == "DeclareMathOperator" {
        let body = recovery::operator_body(body, recover)
            .filter(|_| args == 0)
            .ok_or("expected a plain operator name")?;
        let suffix = if star { "*" } else { "" };
        Ok(Command {
            args: 0,
            default: None,
            body: format!(r"\operatorname{suffix}{{{body}}}"),
        })
    } else {
        Ok(Command {
            args,
            default,
            body: body.to_owned(),
        })
    }
}

impl Command {
    pub(super) fn references(&self) -> impl Iterator<Item = &str> {
        references(&self.body).chain(self.default.as_deref().into_iter().flat_map(references))
    }
}

pub(super) fn unsafe_command(value: &str) -> bool {
    references(value).any(reserved)
}

// Only mathematical commands and declared aliases may occur in replacements.
// A name skipped during validation cannot remain as a dangling dependency.
pub(super) fn references(body: &str) -> impl Iterator<Item = &str> {
    control_words(body).map(|(name, _)| name)
}

fn control_words(body: &str) -> impl Iterator<Item = (&str, &str)> {
    let mut rest = body;
    std::iter::from_fn(move || {
        while let Some((_, tail)) = rest.split_once('\\') {
            rest = tail;
            let name = word(&mut rest);
            if !name.is_empty() {
                return Some((name, rest));
            }
            rest = &rest[rest.chars().next().map_or(0, char::len_utf8)..];
        }
        None
    })
}

fn reserved(name: &str) -> bool {
    matches!(
        name,
        "input"
            | "include"
            | "write"
            | "openin"
            | "openout"
            | "read"
            | "special"
            | "csname"
            | "catcode"
            | "directlua"
            | "usepackage"
            | "def"
            | "newcommand"
            | "renewcommand"
            | "providecommand"
    )
}

fn declaration_kind(kind: &str) -> bool {
    matches!(
        kind,
        "newcommand"
            | "def"
            | "gdef"
            | "DeclareRobustCommand"
            | "NewDocumentCommand"
            | "DeclareMathOperator"
            | "renewcommand"
            | "providecommand"
            | "RenewDocumentCommand"
            | "ProvideDocumentCommand"
    )
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Preamble,
    Fragments,
    Recover,
}

/// Extract conservative candidates for review. Duplicate and redefined names
/// are omitted, even when one declaration would have worked independently.
/// Each accepted definition must expand and parse with a sample argument per
/// parameter. A passing sample cannot guarantee equivalence for other inputs.
pub fn extract_latex(src: &str) -> Result<Migration, Error> {
    extract_selected(src, false, &[])
}

/// Select literal names and their complete transitive dependencies. An empty
/// list requests all candidates. Fragment mode is intended for review of
/// concatenated sources whose document boundaries do not reflect file order.
pub fn extract_selected(src: &str, fragments: bool, only: &[&str]) -> Result<Migration, Error> {
    extract(
        src,
        if fragments {
            Mode::Fragments
        } else {
            Mode::Preamble
        },
        only,
    )
}

/// Recover specifically named candidates for manual review from concatenated
/// files. Skips balanced conditionals and local scopes without evaluating them.
/// Check the original declaration order and package defaults before adoption.
pub fn extract_recovered(src: &str, only: &[&str]) -> Result<Migration, Error> {
    if only.is_empty() {
        return Err(Error::new(0, "recovery requires explicit command names"));
    }
    extract(src, Mode::Recover, only)
}

fn extract(src: &str, mode: Mode, only: &[&str]) -> Result<Migration, Error> {
    let fragments = mode != Mode::Preamble;
    let recover = mode == Mode::Recover;
    if only.len() > MAX_DEFS
        || only.iter().any(|name| {
            name.is_empty() || name.len() > 64 || !name.bytes().all(|b| b.is_ascii_alphabetic())
        })
    {
        return Err(Error::new(
            0,
            "expected up to 512 names of 1 to 64 ASCII letters",
        ));
    }
    if src.len() > MAX_IMPORT {
        return Err(Error::new(0, "TeX input exceeds 16 MiB"));
    }
    let masked = mask_comments(src);
    let mut rest = masked.as_str();
    let mut migration = Migration::default();
    let mut seen = BTreeSet::new();
    let mut ambiguous = BTreeSet::new();
    let mut skipped = BTreeMap::new();
    let mut literals: BTreeMap<&str, (&str, usize)> = BTreeMap::new();
    let mut boundaries = Vec::new();
    // With no at-sign in the input, changing its category cannot affect
    // the spelling of any command. Keep unclosed regions opaque.
    let last_at_close = if recover && !masked.contains('@') {
        control_words(&masked)
            .filter_map(|(name, tail)| (name == "makeatother").then_some(masked.len() - tail.len()))
            .last()
    } else {
        None
    };
    if recover {
        skipped = recovery::declaration_sites(&masked)?;
        migration.diagnostics.push(Error::new(
            0,
            "recovered candidates only, review original file order, scope and package definitions",
        ));
    }
    let mut candidates = Vec::new();
    let mut depth = 0usize;
    let mut attempts = 0usize;
    let mut environments = Vec::new();
    let mut math_end = None;
    let mut adjusted = false;
    // With explicit selection, bound the scan separately from the number
    // of active definitions so large libraries can supply a small subset.
    let scan_limit = if only.is_empty() { MAX_DEFS } else { 4096 };

    while let Some(c) = rest.chars().next() {
        let start = src.len() - rest.len();
        rest = &rest[c.len_utf8()..];
        match c {
            '{' => {
                depth += 1;
                continue;
            }
            '}' if depth == 0 && fragments => {
                if !adjusted {
                    migration.diagnostics.push(Error::new(
                        start,
                        "unmatched closing brace in fragments, review scope",
                    ));
                    adjusted = true;
                }
                continue;
            }
            '}' if depth == 0 => return Err(Error::new(start, "unexpected closing brace")),
            '}' => {
                depth -= 1;
                continue;
            }
            '$' if depth == 0 && environments.is_empty() && boundaries.is_empty() => {
                if !fragments {
                    break;
                }
                let close = if let Some(tail) = rest.strip_prefix('$') {
                    rest = tail;
                    "$$"
                } else {
                    "$"
                };
                if math_end == Some(close) {
                    math_end = None;
                } else if math_end.is_none() {
                    math_end = Some(close);
                }
                continue;
            }
            '\\' => {}
            _ => continue,
        }
        let kind = word(&mut rest);
        if kind.is_empty() {
            if depth == 0 && environments.is_empty() && boundaries.is_empty() {
                if let Some(close) = math_end {
                    if rest.starts_with(close) && !close.starts_with('$') {
                        math_end = None;
                    }
                } else if rest.starts_with(['[', '(']) {
                    if !fragments {
                        break;
                    }
                    math_end = Some(if rest.starts_with('[') { "]" } else { ")" });
                }
            }
            rest = &rest[rest.chars().next().map_or(0, char::len_utf8)..];
            continue;
        }
        if depth != 0 || math_end.is_some() {
            continue;
        }
        if kind == "makeatletter" && last_at_close.is_some_and(|end| end > start) {
            continue;
        }
        if recover
            && environments.is_empty()
            && boundaries.is_empty()
            && kind == "makeatletter"
            && let Some((name, command)) = recovery::raised_pair(&mut rest, &skipped, &seen)
        {
            skipped.remove(name);
            seen.insert(name);
            candidates.push((name, command, start));
            migration.diagnostics.push(Error::new(
                start,
                format!(
                    "review \\{name}: translated a style-aware raised box to two maths arguments"
                ),
            ));
            continue;
        }
        if recover
            && environments.is_empty()
            && recovery::skip_scope(&mut boundaries, kind, &mut rest, start)?
        {
            continue;
        }
        if fragments && matches!(kind, "begin" | "end") {
            let Some(env) = group(&mut rest) else {
                migration
                    .diagnostics
                    .push(Error::new(start, "stopped at unrecognised environment"));
                break;
            };
            if env == "document" {
                continue;
            }
            if kind == "begin" {
                if environments.len() >= 128 {
                    return Err(Error::new(start, "too many nested environments"));
                }
                environments.push(env);
            } else if environments.pop().is_some_and(|open| open != env) {
                migration
                    .diagnostics
                    .push(Error::new(start, "stopped at mismatched environment"));
                break;
            }
            continue;
        }
        if !environments.is_empty() {
            continue;
        }
        if (!fragments && matches!(kind, "begin" | "end" | "maketitle" | "section" | "chapter"))
            || kind == "endinput"
        {
            break;
        }
        if kind.starts_with("if")
            || matches!(
                kind,
                "verb" | "catcode" | "begingroup" | "csname" | "makeatletter" | "ExplSyntaxOn"
            )
        {
            migration.diagnostics.push(Error::new(
                start,
                "stopped at conditional, scope or altered token syntax",
            ));
            break;
        }
        if !(declaration_kind(kind) || recover && matches!(kind, "let" | "DeclareMathAlphabet")) {
            continue;
        }
        attempts += 1;
        if attempts > scan_limit {
            return Err(Error::new(
                start,
                format!("more than {scan_limit} declarations"),
            ));
        }
        rest = rest.trim_start();
        let star = rest.starts_with('*');
        if star {
            rest = &rest[1..];
        }
        if recover
            && ((matches!(kind, "def" | "gdef" | "let") && !rest.starts_with('\\'))
                || star && matches!(kind, "def" | "gdef" | "let" | "DeclareMathAlphabet"))
        {
            migration
                .diagnostics
                .push(Error::new(start, "expected a literal alias"));
            continue;
        }
        let Some(name) = macro_name(&mut rest) else {
            migration
                .diagnostics
                .push(Error::new(start, "expected a literal command name"));
            continue;
        };
        let mut value = replacement(kind, star, &mut rest, recover);
        let depends_on_prior = matches!(
            kind,
            "renewcommand" | "providecommand" | "RenewDocumentCommand" | "ProvideDocumentCommand"
        );
        if recover {
            if let Some(offsets) = skipped.get_mut(name) {
                offsets.remove(&start);
            }
            let literal = &masked[start..src.len() - rest.len()];
            if kind == "DeclareMathOperator"
                && skipped.contains_key("ensuremath")
                && literal.contains(r"\ensuremath")
            {
                value = Err("ambiguous local ensuremath definition");
            }
            if let Ok(command) = &value {
                if let Some(&(first, index)) = literals.get(name) {
                    if first == literal {
                        continue;
                    }
                    if kind == "def"
                        && first.starts_with(r"\newcommand")
                        && recovery::same_identifier(&candidates[index].1, command, &skipped)
                    {
                        migration.diagnostics.push(Error::new(
                            start,
                            format!("review \\{name}: repeated definition of the same identifier"),
                        ));
                        continue;
                    }
                } else if !seen.contains(name) {
                    literals.insert(name, (literal, candidates.len()));
                }
            }
            if depends_on_prior && value.is_ok() {
                migration.diagnostics.push(Error::new(
                    start,
                    format!("review \\{name}: \\{kind} depends on earlier definitions"),
                ));
            }
            if kind == "DeclareMathAlphabet" && value.is_ok() {
                migration.diagnostics.push(Error::new(
                    start,
                    format!("review \\{name}: using bold italic maths in place of the TeX font selection"),
                ));
            }
        }
        if !seen.insert(name) || (!recover && depends_on_prior) {
            ambiguous.insert(name);
            migration.diagnostics.push(omission(
                start,
                name,
                format!("omitting ambiguous \\{name}"),
            ));
            continue;
        }
        match value {
            Ok(command) => candidates.push((name, command, start)),
            Err(msg) => migration.diagnostics.push(omission(
                start,
                name,
                format!("skipped \\{name}: {msg}"),
            )),
        }
    }

    for (name, offsets) in skipped {
        if let Some(&offset) = offsets.first() {
            seen.insert(name);
            ambiguous.insert(name);
            if only.contains(&name) || literals.contains_key(name) {
                migration.diagnostics.push(omission(
                    offset,
                    name,
                    format!("omitting \\{name}: declaration in unverified scope"),
                ));
            }
        }
    }

    if !only.is_empty() {
        let index = candidates
            .iter()
            .map(|(name, command, _)| (*name, command))
            .collect::<BTreeMap<_, _>>();
        let mut pending = only.to_vec();
        let mut needed = BTreeSet::new();
        while let Some(name) = pending.pop() {
            if !needed.insert(name) {
                continue;
            }
            if let Some(command) = index.get(name) {
                pending.extend(
                    command
                        .references()
                        .filter_map(|ref_name| seen.get(ref_name).copied()),
                );
            } else if !seen.contains(name) {
                migration.diagnostics.push(omission(
                    0,
                    name,
                    format!("no literal declaration for \\{name}"),
                ));
            }
        }
        candidates.retain(|(name, ..)| needed.contains(name));
    }
    if candidates.len() > MAX_DEFS {
        return Err(Error::new(0, "more than 512 selected declarations"));
    }

    let mut defs = Definitions::default();
    let mut valid = Vec::new();
    for (name, mut command, start) in candidates {
        if ambiguous.contains(name) {
            continue;
        }
        if recover && let Some(body) = recovery::math_context_body(&command.body, &seen) {
            command.body = body.to_owned();
            migration.diagnostics.push(Error::new(
                start,
                format!("review \\{name}: normalised for use in maths only"),
            ));
        }
        if reserved(name) || command.references().any(reserved) {
            migration.diagnostics.push(omission(
                start,
                name,
                format!("skipped \\{name}: non-mathematical TeX command"),
            ));
            continue;
        }
        if let Err(err) = defs.define_command(
            name,
            command.args,
            command.default.as_deref(),
            &command.body,
        ) {
            migration.diagnostics.push(omission(
                start,
                name,
                format!("skipped \\{name}: {}", err.message),
            ));
            continue;
        }
        valid.push((name, command, start));
    }

    let mut budget = 16 * MAX_WORK;
    let mut rejected = BTreeSet::new();
    let mut dependents = std::collections::BTreeMap::new();
    for (name, command, start) in &valid {
        let (name, start) = (*name, *start);
        for dependency in command.references().filter(|s| seen.contains(s)) {
            dependents
                .entry(dependency)
                .or_insert_with(Vec::new)
                .push((name, start));
        }
        let mandatory = if recover
            && command.args == 0
            && (command.body.is_empty() || recovery::forwards_argument(&command.body))
        {
            // An inactive formatting switch leaves the next group intact.
            // The whole expression still has to contain actual maths.
            1
        } else {
            command.args - usize::from(command.default.is_some())
        };
        let choices: &[&str] = if command.default.is_some() {
            &["", "[x]"]
        } else {
            &[""]
        };
        for first in choices {
            let call = format!("\\{name}{first}{}", "{x}".repeat(mandatory));
            let test = defs
                .expand_with_budget(&call, &mut budget)
                .map_err(|e| e.message)
                .and_then(|expanded| {
                    if recover && expanded.contains(r"\raisemathbox{x}") {
                        let sample = recovery::probe_length(
                            &defs,
                            &mut budget,
                            name,
                            !first.is_empty(),
                            mandatory,
                        )?;
                        notum_math_syntax::mathml(&sample, 1)
                    } else {
                        notum_math_syntax::mathml(&expanded, 1)
                    }
                });
            if let Err(e) = test {
                rejected.insert(name);
                migration
                    .diagnostics
                    .push(omission(start, name, format!("skipped \\{name}: {e}")));
                break;
            }
        }
    }
    let mut pending = seen
        .iter()
        .copied()
        .filter(|name| rejected.contains(name) || !defs.scopes[0].contains_key(*name))
        .collect::<Vec<_>>();
    while let Some(omitted) = pending.pop() {
        if let Some(users) = dependents.get(omitted) {
            for &(name, start) in users {
                if rejected.insert(name) {
                    migration.diagnostics.push(omission(
                        start,
                        name,
                        format!("skipped \\{name}: dependency \\{omitted} omitted"),
                    ));
                    pending.push(name);
                }
            }
        }
    }
    // A rejected root must not pull unrelated helpers into the output.
    let mut reachable = BTreeSet::new();
    if !only.is_empty() {
        let mut pending = only.to_vec();
        while let Some(name) = pending.pop() {
            if !rejected.contains(name)
                && reachable.insert(name)
                && let Some(def) = defs.scopes[0].get(name)
            {
                pending.extend(def.references().filter(|dep| seen.contains(dep)));
            }
        }
    }
    for (name, command, _) in valid {
        if rejected.contains(name) || (!only.is_empty() && !reachable.contains(name)) {
            continue;
        }
        if migration.imported == 0 {
            migration.source.push_str("@math {\n");
        }
        let Command {
            args,
            default,
            body,
        } = command;
        if let Some(value) = default {
            writeln!(
                migration.source,
                r"    \newcommand{{\{name}}}[{args}][{value}]{{{body}}}"
            )
            .unwrap();
        } else {
            let params = if args > 0 {
                format!(", args: {args}")
            } else {
                String::new()
            };
            writeln!(
                migration.source,
                "    @define(\"{name}\"{params}) {{ {body} }}"
            )
            .unwrap();
        }
        migration.imported += 1;
    }
    if migration.imported > 0 {
        migration.source.push_str("}\n");
    }
    migration.diagnostics.sort_by_key(|d| d.offset);
    Ok(migration)
}
