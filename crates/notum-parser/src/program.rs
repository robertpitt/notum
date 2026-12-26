//! Bridge between authored revisions and strict lowering. The old path
//! needs neither an owned source buffer nor an inverse map.
use super::{INCLUDE_DIRECTIVE, MAX_SOURCE, ParseError, ParsedPaper, lower};
use notum_program::Revision;

pub fn directive(name: &str) -> bool {
    matches!(
        name,
        "let"
            | "fn"
            | "for"
            | "if"
            | "else"
            | "define"
            | "content"
            | "style"
            | "template"
            | "outline"
            | "master"
            | "grid"
            | "cell"
            | "region"
    )
}

/// Cheap conservative dispatch, including programs defined in another file.
pub fn uses_program(source: &str) -> bool {
    notum_program::uses_shortcuts(source)
        || notum_program::uses_options(source)
        || source.contains("${")
        || source.contains("@with")
        || source.match_indices('@').any(|(at, _)| {
            let tail = &source[at + 1..];
            if !matches!(
                tail.as_bytes().first(),
                Some(
                    b'm' | b'g'
                        | b'r'
                        | b'o'
                        | b'l'
                        | b'f'
                        | b'i'
                        | b'e'
                        | b'd'
                        | b'c'
                        | b's'
                        | b't'
                )
            ) {
                return false;
            }
            let n = tail.bytes().take_while(u8::is_ascii_alphabetic).count();
            matches!(
                &tail[..n],
                "outline" | "grid" | "cell" | "region" | "theme" | "style"
            ) && tail[n..].trim_start().starts_with('(')
                || directive(&tail[..n])
                    && (tail[n..].is_empty() || tail[n..].starts_with([' ', '\t', '\n', '{', '\r']))
        })
}

/// Includes are resolved once before evaluating the document. A conditional
/// or component must never cause the loader to open a dependency.
pub fn check_include(
    source: &str,
    tree: &notum_syntax::Tree,
    cmd: &notum_syntax::Command,
) -> Result<(), &'static str> {
    if source[cmd.span.clone()].contains("${") {
        return Err("expected a literal include path");
    }
    let mut parent = cmd.parent;
    while let Some(i) = parent {
        let ancestor = &tree.commands[i];
        if !matches!(
            &source[ancestor.name.clone()],
            "columns" | "box" | "row" | "panel" | "subfigure" | "with"
        ) {
            return Err("@include must appear outside generated content");
        }
        parent = ancestor.parent;
    }
    Ok(())
}

pub(super) fn parse(
    source: &str,
    revision: Option<&Revision<'_>>,
) -> Result<ParsedPaper, ParseError> {
    if source.len() > MAX_SOURCE || !uses_program(source) {
        // Recovered delimiters are useful to the editor but never authorize a build.
        let commands = revision
            .map(Revision::tree)
            .filter(|tree| tree.diagnostics.is_empty())
            .map_or(&[][..], |tree| tree.commands.as_slice());
        return lower(source, commands);
    }
    let expanded = expand(source, revision)?;
    let map = |r: &mut std::ops::Range<usize>| *r = expanded.original_span(r.clone());
    let mut parsed = lower(&expanded.text, &[]).map_err(|e| {
        let msg = if e.message == INCLUDE_DIRECTIVE {
            "cannot generate @include".to_owned()
        } else {
            e.message
        };
        ParseError::at(source, expanded.original_span(e.span), msg)
    })?;
    let starts: Vec<_> = std::iter::once(0)
        .chain(source.match_indices('\n').map(|(i, _)| i + 1))
        .collect();
    let line = |offset| starts.partition_point(|&n| n <= offset);
    for (b, span) in parsed.paper.blocks.iter_mut().zip(&mut parsed.spans) {
        b.outline_level = expanded.outline_level(b.span.start);
        map(&mut b.span);
        *span = b.span.clone();
        if b.line.is_some() {
            b.line = Some(line(b.span.start));
        }
        if let Some(span) = &mut b.data_span {
            map(span);
        }
        for run in &mut b.inlines {
            map(&mut run.span);
        }
        for key in b.cites.iter_mut().flat_map(|c| &mut c.targets) {
            map(&mut key.span);
            key.line = line(key.span.start);
            key.column = source[starts[key.line - 1]..key.span.start].chars().count() + 1;
        }
    }
    Ok(parsed)
}

// Include validation and shortcuts both inspect the same authored tokens.
fn expand(
    source: &str,
    revision: Option<&Revision<'_>>,
) -> Result<notum_program::Expansion, ParseError> {
    let includes = source.contains("@include");
    let local = (includes && revision.is_none())
        .then(|| Revision::parse(notum_diagnostics::FileId(0), source));
    let revision = revision.or(local.as_ref());
    if includes && let Some(revision) = revision {
        let tree = revision.tree();
        for cmd in &tree.commands {
            if &source[cmd.name.clone()] == "include"
                && tree
                    .token_at(cmd.span.start)
                    .is_some_and(|t| t.mode == notum_syntax::Mode::Document)
            {
                check_include(source, tree, cmd)
                    .map_err(|message| ParseError::at(source, cmd.span.clone(), message))?;
                return Err(ParseError::token(source, cmd.span.start, INCLUDE_DIRECTIVE));
            }
        }
    }
    revision
        .map_or_else(|| notum_program::expand(source), Revision::expand)
        .map_err(|e| ParseError::at(source, e.span, e.message))
}
