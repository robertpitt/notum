//! Extra checks and translations used when reviewing named mathematical commands.
use super::{Command, Definitions, Error, control_words, declaration_kind, group, word};
use std::collections::{BTreeMap, BTreeSet};

// Count even declarations inside branches, nested groups and discarded
// fragments. A skipped occurrence may change an alias's meaning. Only compare
// literal names here, without recursively looking for matching braces.
pub(super) fn declaration_sites(src: &str) -> Result<BTreeMap<&str, BTreeSet<usize>>, Error> {
    let mut sites = BTreeMap::new();
    let mut total = 0;
    for (kind, tail) in control_words(src) {
        if !declaration_kind(kind)
            && !matches!(
                kind,
                "let"
                    | "edef"
                    | "xdef"
                    | "DeclareDocumentCommand"
                    | "DeclareMathSymbol"
                    | "DeclareMathAlphabet"
                    | "DeclareMathAccent"
            )
            && !kind.starts_with("DeclarePairedDelimiter")
        {
            continue;
        }
        total += 1;
        if total > 4096 {
            return Err(Error::new(
                src.len() - tail.len(),
                "more than 4096 declarations",
            ));
        }
        let offset = src.len() - tail.len() - kind.len() - 1;
        let tail = tail.trim_start();
        let tail = tail.strip_prefix('*').unwrap_or(tail).trim_start();
        let tail = tail.strip_prefix('{').unwrap_or(tail).trim_start();
        if let Some(tail) = tail.strip_prefix('\\') {
            // Track the exact spelling of private helpers as well, so that
            // a second helper in another block invalidates the translation.
            let end = tail
                .bytes()
                .take_while(|c| c.is_ascii_alphabetic() || *c == b'@')
                .count();
            let name = &tail[..end];
            if !name.is_empty() && name.len() <= 64 {
                sites
                    .entry(name)
                    .or_insert_with(BTreeSet::new)
                    .insert(offset);
            }
        }
    }
    Ok(sites)
}

// A later primitive definition can add one group to a single ordinary atom
// without changing it. Never extend this equivalence to operators, expressions,
// argument-taking aliases, or symbols whose meanings depend on the paper.
pub(super) fn same_identifier(
    first: &Command,
    later: &Command,
    sites: &BTreeMap<&str, BTreeSet<usize>>,
) -> bool {
    if first.args != 0 || later.args != 0 || first.body.len() > 65 {
        return false;
    }
    let Some(mut tail) = first.body.strip_prefix('\\') else {
        return false;
    };
    let name = word(&mut tail);
    if !notum_math_syntax::is_builtin(name) || sites.contains_key(name) {
        return false;
    }
    let plain = tail.is_empty() && later.body == format!("{{{}}}", first.body);
    let styled = name == "mathcal"
        && tail.strip_prefix(' ').is_some_and(|letter| {
            letter.len() == 1
                && letter.as_bytes()[0].is_ascii_alphabetic()
                && later.body == format!(r"\mathcal{{{letter}}}")
        });
    if !plain && !styled {
        return false;
    }
    notum_math_syntax::display_tree(&first.body, 1).is_ok_and(|tree| {
        matches!(tree.root().children.as_slice(), [atom] if atom.kind == notum_math_syntax::Kind::Identifier
            && atom.text().is_some_and(|value| value.chars().count() == 1))
    })
}

// Recognise one complete idiom. No TeX tokenisation rules change in the
// scanner, and no private command or inline dollar reaches the manuscript.
pub(super) fn raised_pair<'a>(
    input: &mut &'a str,
    sites: &BTreeMap<&str, BTreeSet<usize>>,
    seen: &BTreeSet<&str>,
) -> Option<(&'a str, Command)> {
    fn declaration<'a>(rest: &mut &'a str, arity: &str) -> Option<(&'a str, &'a str)> {
        *rest = rest.trim_start().strip_prefix(r"\newcommand")?;
        let name = group(rest)?.trim().strip_prefix('\\')?;
        *rest = rest.trim_start().strip_prefix(arity)?;
        Some((name, group(rest)?.trim()))
    }

    let mut rest = *input;
    let (outer, call) = declaration(&mut rest, "[1]")?;
    let (helper, body) = declaration(&mut rest, "[3]")?;
    rest = rest.trim_start().strip_prefix('\\')?;
    let (left, right) = helper.split_once('@')?;
    if word(&mut rest) != "makeatother"
        || rest.starts_with('@')
        || [left, right, outer]
            .iter()
            .any(|part| part.is_empty() || !part.bytes().all(|b| b.is_ascii_alphabetic()))
        || [helper, outer].iter().any(|name| {
            name.len() > 64 || seen.contains(name) || sites.get(name).is_none_or(|s| s.len() != 1)
        })
        || [
            "makeatletter",
            "makeatother",
            "mathpalette",
            "raisebox",
            "raisemathbox",
            "newcommand",
        ]
        .iter()
        .any(|name| sites.contains_key(name))
        || call != format!(r"\mathpalette{{\{helper}{{#1}}}}")
        || body != r"\raisebox{#1}{$#2#3$}"
    {
        return None;
    }
    *input = rest;
    Some((
        outer,
        Command {
            args: 2,
            default: None,
            body: r"\raisemathbox{#1}{#2}".into(),
        },
    ))
}

// A normal "x" probe cannot stand in for a dimension. Trace each supplied
// parameter through actual expansion before substituting a length at those
// positions alone. Never repair a malformed literal dimension in the body.
pub(super) fn probe_length(
    defs: &Definitions,
    budget: &mut usize,
    name: &str,
    explicit: bool,
    mandatory: usize,
) -> Result<String, String> {
    let call = |arg: &dyn Fn(usize) -> String| {
        let mut text = format!("\\{name}");
        if explicit {
            text.push_str(&format!("[{}]", arg(0)));
        }
        for index in 1..=mandatory {
            text.push_str(&format!("{{{}}}", arg(index)));
        }
        text
    };
    let markers = call(&|i| format!("Probe{i}"));
    let expanded = defs
        .expand_with_budget(&markers, budget)
        .map_err(|err| err.message)?;
    let sample = call(&|i| {
        if expanded.contains(&format!(r"\raisemathbox{{Probe{i}}}")) {
            "1pt".into()
        } else {
            "x".into()
        }
    });
    defs.expand_with_budget(&sample, budget)
        .map(|s| s.into_owned())
        .map_err(|err| err.message)
}

// Do not try to choose a TeX branch or interpret a local scope. Resume only
// after the matching control sequence. Unknown token syntax still stops us.
fn boundary(kind: &str) -> Option<&'static str> {
    match kind {
        "begingroup" => Some("endgroup"),
        "bgroup" => Some("egroup"),
        "makeatletter" => Some("makeatother"),
        "ExplSyntaxOn" => Some("ExplSyntaxOff"),
        "iff" | "ifthenelse" => None, // mathematical operator or braced arguments
        s if s.starts_with("if") => Some("fi"),
        _ => None,
    }
}

pub(super) fn skip_scope(
    boundaries: &mut Vec<&'static str>,
    kind: &str,
    rest: &mut &str,
    start: usize,
) -> Result<bool, Error> {
    if kind == "newif"
        && let Some(mut next) = rest.trim_start().strip_prefix('\\')
        && word(&mut next).starts_with("if")
    {
        *rest = next;
        return Ok(true);
    }
    if let Some(end) = boundary(kind) {
        if boundaries.len() >= 128 {
            return Err(Error::new(start, "too many nested scopes"));
        }
        boundaries.push(end);
        return Ok(true);
    }
    if boundaries.last() == Some(&kind) {
        boundaries.pop();
        return Ok(true);
    }

    // These require the strict scanner to stop even inside a branch.
    if matches!(kind, "catcode" | "verb" | "csname") {
        return Ok(false);
    }
    Ok(!boundaries.is_empty() || matches!(kind, "iff" | "ifthenelse" | "endinput"))
}

pub(super) fn alphabet(rest: &mut &str) -> Result<Command, &'static str> {
    // Use the declared encoding, family, series and shape rather than
    // assuming a particular spelling of the author's command.
    if ["OML", "cmr", "bx", "it"]
        .into_iter()
        .any(|expected| group(rest) != Some(expected))
    {
        return Err("unsupported math alphabet selection");
    }
    Ok(Command {
        args: 1,
        default: None,
        body: r"\bm{#1}".to_owned(),
    })
}

pub(super) fn alias(rest: &mut &str) -> Result<Command, &'static str> {
    *rest = rest.trim_start();
    *rest = rest.strip_prefix('=').unwrap_or(rest).trim_start();
    *rest = rest
        .strip_prefix('\\')
        .ok_or("expected a literal built-in symbol")?;
    let target = word(rest);
    // TeX copies the current meaning. A reference to a user-defined
    // command could instead acquire a later meaning when expanded.
    if !notum_math_syntax::is_builtin(target) || rest.starts_with('@') {
        return Err("expected a literal built-in symbol");
    }
    Ok(Command {
        args: 0,
        default: None,
        body: format!("\\{target}"),
    })
}

// In maths mode an outer ensuremath is redundant. Retain the style and the
// operator's limits placement, and require the whole argument to match.
pub(super) fn operator_body(mut body: &str, recover: bool) -> Option<&str> {
    let plain = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|x| x.is_ascii_alphabetic() || b" .-".contains(&x))
    };
    if recover && let Some(mut rest) = body.strip_prefix(r"\ensuremath") {
        body = group(&mut rest)?.trim();
        if !rest.is_empty() {
            return None;
        }
    }
    if recover && body.starts_with('{') {
        let mut rest = body;
        body = group(&mut rest)?.trim();
        if !rest.is_empty() {
            return None;
        }
    }
    if plain(body) || recover && body.split(r"\,").all(plain) {
        return Some(body);
    }
    let mut rest = body.strip_prefix('\\')?;
    (recover
        && matches!(
            word(&mut rest),
            "mathbb"
                | "mathbf"
                | "mathrm"
                | "mathsf"
                | "mathit"
                | "mathtt"
                | "mathcal"
                | "mathfrak"
                | "mathscr"
        )
        && plain(group(&mut rest)?)
        && rest.is_empty())
    .then_some(body)
}

// A command forwarding a style or accent takes no parameters of its own.
// Probe it with the next token in the caller, keeping its actual arity.
pub(super) fn forwards_argument(body: &str) -> bool {
    matches!(
        body,
        r"\mathbb"
            | r"\mathbf"
            | r"\mathrm"
            | r"\mathsf"
            | r"\mathit"
            | r"\mathtt"
            | r"\mathcal"
            | r"\mathfrak"
            | r"\mathscr"
            | r"\bm"
            | r"\boldsymbol"
            | r"\widetilde"
            | r"\widehat"
            | r"\bar"
            | r"\hat"
            | r"\tilde"
            | r"\vec"
            | r"\overline"
            | r"\underline"
            | r"\textup"
            | r"\textrm"
            | r"\textsf"
            | r"\textbf"
            | r"\textit"
            | r"\textnormal"
            | r"\texttt"
    )
}

// Both branches must spell the same formula. The only allowed extra
// material in the prose branch is a trailing space command.
pub(super) fn text_or_math(body: &str) -> Option<&str> {
    let mut rest = body.strip_prefix(r"\TextOrMath")?;
    let prose = group(&mut rest)?.trim();
    let maths = group(&mut rest)?.trim();
    let prose = prose.strip_suffix(r"\xspace").unwrap_or(prose).trim_end();
    let inline = prose.strip_prefix('$')?.strip_suffix('$')?.trim();
    (rest.is_empty() && !maths.is_empty() && inline == maths).then_some(maths)
}

// Only normalise syntax whose effects are confined to use outside maths.
// A locally declared command can have different semantics.
pub(super) fn math_context_body<'a>(body: &'a str, seen: &BTreeSet<&str>) -> Option<&'a str> {
    if !seen.contains("TextOrMath")
        && !seen.contains("xspace")
        && let Some(maths) = text_or_math(body)
    {
        return Some(maths);
    }
    let mut rest = body.strip_prefix(r"\ensuremath")?;
    if seen.contains("ensuremath") {
        return None;
    }
    if rest.starts_with(char::is_whitespace)
        && let Some(delimiter) = rest.trim_start().strip_prefix(r"\left")
        && !delimiter.starts_with(|c: char| c.is_ascii_alphabetic())
    {
        return Some(rest.trim_start());
    }
    group(&mut rest)?;
    (!seen.contains("xspace") && rest.trim_start() == r"\xspace")
        .then(|| body[..body.len() - rest.len()].trim_end())
}
