use super::*;
use SymbolKind::*;
use notum_syntax::{Command, TokenKind};
use std::collections::HashMap;

fn symbol(
    kind: SymbolKind,
    name: &str,
    span: Span,
    owner: Option<&str>,
    scope: Option<Span>,
) -> Symbol {
    Symbol {
        kind,
        name: name.into(),
        span,
        scope,
        owner: owner.map(str::to_owned),
    }
}

pub(super) fn bib(
    out: &mut Vec<Symbol>,
    file: FileId,
    text: &str,
    start: usize,
    errors: &mut Vec<Diagnostic>,
) {
    match biblatex::RawBibliography::parse(text) {
        Err(e) => {
            if errors.len() < 128 {
                let at = if text.get(e.span.clone()).is_some() {
                    e.span
                } else {
                    text.len()..text.len()
                };
                errors.push(Diagnostic::error(
                    "F0403",
                    file,
                    start + at.start..start + at.end,
                    format!("invalid bibliography entry ({})", e.kind),
                ));
            }
        }
        Ok(bib) => {
            for entry in bib.entries {
                let key = entry.v.key;
                out.push(symbol(
                    Citation,
                    key.v,
                    file.span(start + key.span.start..start + key.span.end),
                    None,
                    None,
                ));
            }
        }
    }
}

pub(super) fn csv(out: &mut Vec<Symbol>, file: FileId, text: &str, owner: &str) {
    for field in notum_csv::Fields::csv(text) {
        out.push(symbol(
            Column,
            &field.text,
            file.span(field.span),
            Some(owner),
            None,
        ));
        if field.end_record {
            break;
        }
    }
}

pub(super) fn option(c: &Command, src: &str, key: &str) -> Option<Range<usize>> {
    c.args
        .iter()
        .find(|a| a.name.as_ref().is_some_and(|r| &src[r.clone()] == key))
        .map(|a| inner(src, a.value.clone()))
}

pub(super) fn inner(src: &str, mut r: Range<usize>) -> Range<usize> {
    if src[r.clone()].starts_with('"') {
        r.start += 1;
        if src[r.clone()].ends_with('"') {
            r.end -= 1
        }
    }
    r
}

fn location(source: &str, part: &str) -> Range<usize> {
    let start = part.as_ptr() as usize - source.as_ptr() as usize;
    start..start + part.len()
}

fn parent<'a>(tree: &'a Tree, src: &str, c: &'a Command, name: &str) -> Option<&'a Command> {
    let mut next = c.parent;
    while let Some(i) = next {
        let p = &tree.commands[i];
        if &src[p.name.clone()] == name {
            return Some(p);
        }
        next = p.parent;
    }
    None
}

// A component declares its terminal points at the source span of its name.
// A named net labels a connection without introducing another drawing point.
fn drawing_declaration(
    src: &str,
    c: &Command,
    first: Option<Range<usize>>,
) -> Option<(Range<usize>, &'static [&'static str])> {
    let named = || option(c, src, "name");
    Some(match &src[c.name.clone()] {
        "point" => (first.or_else(named)?, &[]),
        "net" => (
            named().or_else(|| c.args.get(1).map(|a| a.value.clone()))?,
            &[],
        ),
        "transistor" => (first.or_else(named)?, &["base", "collector", "emitter"]),
        "mosfet" => (first.or_else(named)?, &["gate", "drain", "source"]),
        "opamp" => (first.or_else(named)?, &["plus", "minus", "out"]),
        "gate" if option(c, src, "type").is_some_and(|r| &src[r] == "not") => {
            (first.or_else(named)?, &["a", "out"])
        }
        "gate" => (first.or_else(named)?, &["a", "b", "out"]),
        "resistor" | "capacitor" | "inductor" | "battery" | "voltage" | "current" | "switch"
        | "diode" | "led" => (named()?, &["a", "b"]),
        _ => return None,
    })
}

pub(super) fn collect(
    tree: &Tree,
    src: &str,
    file: FileId,
    out: &mut Vec<Symbol>,
    refs: &mut Vec<Reference>,
    errors: &mut Vec<Diagnostic>,
) {
    let mut headings = notum_syntax::shortcuts::HeadingIds::default();
    let mut generated_targets = Vec::new();
    let mut drawing_names = HashMap::new();
    for c in &tree.commands {
        let name = &src[c.name.clone()];
        let first = c
            .args
            .first()
            .filter(|a| a.name.is_none())
            .map(|a| inner(src, a.value.clone()));
        let id = option(c, src, "id");
        if let Some(generated) = headings.next_id(name, option(c, src, "level").map(|r| &src[r]))
            && id.is_none()
            && let Some(body) = c.body.clone()
        {
            let title = src[body].trim();
            let r = file.span(location(src, title));
            generated_targets.push((generated, r.clone(), name));
            if let Some(key) = notum_syntax::shortcuts::heading_key(title) {
                out.push(symbol(Label, &key, r, Some("implicit"), None));
            }
        }
        if name != "data"
            && let Some(r) = id.clone()
        {
            out.push(symbol(
                Label,
                &src[r.clone()],
                file.span(r),
                Some(name),
                None,
            ));
        }
        if let Some(r) = option(c, src, "data") {
            refs.push(Reference::new(Dataset, src, file, r, None, None));
        }
        match name {
            "sources" => {
                if let Some(r) = c.body.clone() {
                    bib(out, file, &src[r.clone()], r.start, errors)
                }
            }
            "entry" => {
                if let Some(r) = option(c, src, "target") {
                    refs.push(Reference::new(Label, src, file, r, None, None));
                }
            }
            "ref" => {
                if let Some(r) = first {
                    refs.push(Reference::new(Label, src, file, r, None, None))
                }
            }
            "data" => {
                if let Some(r) = id.or(first) {
                    let dataset = &src[r.clone()];
                    out.push(symbol(Dataset, dataset, file.span(r), None, None));
                    if let Some(body) = c.body.clone()
                        && let Some(header) = src[body].trim().lines().next()
                    {
                        for col in header.split('|').map(str::trim).filter(|s| !s.is_empty()) {
                            out.push(symbol(
                                Column,
                                col,
                                file.span(location(src, col)),
                                Some(dataset),
                                None,
                            ));
                        }
                    }
                }
            }
            "math" => {
                if let Some(body) = &c.body {
                    let scope = Some(math_scope(tree, c, file, src.len()));
                    for tail in src[body.clone()]
                        .match_indices("\\newcommand")
                        .map(|(i, s)| &src[body.start + i + s.len()..body.end])
                    {
                        if let Some((key, rest)) = tail
                            .trim_start()
                            .strip_prefix('{')
                            .and_then(|s| s.split_once('}'))
                            && let Some(key) = key.trim().strip_prefix('\\')
                        {
                            let count = rest
                                .trim_start()
                                .strip_prefix('[')
                                .and_then(|s| s.split_once(']'))
                                .map_or("0", |p| p.0);
                            out.push(symbol(
                                Math,
                                key,
                                file.span(location(src, key)),
                                Some(count),
                                scope.clone(),
                            ));
                        }
                    }
                }
            }
            "define" | "use" => {
                if let (Some(r), Some(block)) = (first, parent(tree, src, c, "math")) {
                    let scope = Some(math_scope(tree, block, file, src.len()));
                    let key = &src[r.clone()];
                    if name == "define" {
                        let arity = option(c, src, "args").map_or("0", |v| &src[v]);
                        out.push(symbol(Math, key, file.span(r), Some(arity), scope));
                    } else {
                        for (cmd, n) in notum_math_expand::library_commands(key) {
                            out.push(symbol(
                                Math,
                                cmd,
                                file.span(r.clone()),
                                Some(&n.to_string()),
                                scope.clone(),
                            ));
                        }
                    }
                }
            }
            "graph" => {
                if let Some(body) = &c.body {
                    let mut seen = std::collections::HashSet::new();
                    for line in src[body.clone()]
                        .lines()
                        .map(str::trim)
                        .filter(|s| !s.starts_with(['@', '/', '}']))
                    {
                        for segment in line.split("->").flat_map(|s| s.split("--")) {
                            let key = segment
                                .trim_start()
                                .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                                .next()
                                .unwrap_or_default();
                            if !key.is_empty() && seen.insert(key) {
                                out.push(symbol(
                                    Node,
                                    key,
                                    file.span(location(src, key)),
                                    Some("implicit"),
                                    Some(file.span(c.span.clone())),
                                ));
                            }
                        }
                    }
                }
            }
            "node" | "group" => {
                if let (Some(r), Some(owner)) = (first, parent(tree, src, c, "graph")) {
                    out.push(symbol(
                        if name == "node" { Node } else { Group },
                        &src[r.clone()],
                        file.span(r),
                        None,
                        Some(file.span(owner.span.clone())),
                    ));
                }
            }
            _ => {
                let Some((r, pins)) = drawing_declaration(src, c, first) else {
                    continue;
                };
                let Some(draw) = parent(tree, src, c, "draw") else {
                    continue;
                };
                let key = &src[r.clone()];
                if name != "point" && !notum_schema::is_drawing_name(key) {
                    if errors.len() < 128 {
                        errors.push(Diagnostic::error("F0301", file, r,
                            "expected a component or net name of up to 64 bytes starting with a letter or _"));
                    }
                    continue;
                }
                if name == "net" {
                    continue;
                }
                let span = file.span(r);
                let original = drawing_names
                    .entry((draw.span.start, key))
                    .or_insert_with(|| span.clone());
                if *original != span {
                    if errors.len() < 128 {
                        errors.push(
                            Diagnostic::error(
                                "F0402",
                                file,
                                span.range,
                                format!("duplicate drawing name ‘{key}’"),
                            )
                            .related(original.clone(), "first declared here"),
                        );
                    }
                    continue;
                }
                let scope = Some(file.span(draw.span.clone()));
                if pins.is_empty() {
                    out.push(symbol(Point, key, span, None, scope));
                } else {
                    for pin in pins {
                        out.push(symbol(
                            Point,
                            &format!("{key}.{pin}"),
                            span.clone(),
                            Some(name),
                            scope.clone(),
                        ));
                    }
                }
            }
        }
    }
    for token in tree.tokens.iter().filter(|t| t.kind == TokenKind::Citation) {
        for key in src[token.span.clone()].split('@').skip(1) {
            let key = key.split([']', ';', ',']).next().unwrap_or_default().trim();
            if !key.is_empty() {
                refs.push(Reference::new(
                    Citation,
                    src,
                    file,
                    location(src, key),
                    None,
                    None,
                ));
            }
        }
    }
    // Outline entries target numbered destinations. Keep those synthetic
    // names out of ordinary documents that do not reference them.
    if !generated_targets.is_empty() {
        let used: std::collections::HashSet<_> = refs
            .iter()
            .filter(|r| r.kind == Label && r.span.file == file)
            .map(|r| r.name.as_str())
            .collect();
        for (id, span, name) in generated_targets {
            if used.contains(id.as_str()) {
                out.push(symbol(Label, &id, span, Some(name), None));
            }
        }
    }
}

fn math_scope(tree: &Tree, block: &Command, file: FileId, len: usize) -> Span {
    let end = block
        .parent
        .and_then(|i| tree.commands[i].body.as_ref())
        .map_or(len, |b| b.end);
    file.span(block.span.end..end)
}

pub(super) fn resolve(a: &mut Analysis) {
    // An explicit destination takes precedence across the whole manuscript.
    // Repeated titles are fine until someone tries to link by title.
    let mut titles = HashMap::<String, (usize, bool)>::new();
    for s in a.symbols.iter().filter(|s| s.kind == Label) {
        let (count, explicit) = titles.entry(s.name.clone()).or_default();
        if s.owner.as_deref() == Some("implicit") {
            *count += 1;
        } else {
            *explicit = true;
        }
    }
    a.symbols.retain(|s| {
        s.kind != Label || s.owner.as_deref() != Some("implicit") || titles[&s.name] == (1, false)
    });
    let mut defs = HashMap::new();
    for s in &a.symbols {
        if s.kind == Math || s.name.is_empty() {
            continue;
        }
        let column = if s.kind == Column {
            s.owner.as_deref()
        } else {
            None
        };
        let key = (s.kind, s.name.as_str(), column, s.scope.as_ref());
        if let Some(old) = defs.insert(key, s)
            && old.owner.as_deref() != Some("implicit")
            && a.diagnostics.len() < 128
        {
            a.diagnostics.push(
                Diagnostic::error(
                    "F0402",
                    s.span.file,
                    s.span.range.clone(),
                    format!("duplicate {:?} ‘{}’", s.kind, s.name),
                )
                .related(old.span.clone(), "first declared here"),
            );
        }
    }
    for r in &mut a.references {
        if let Some(s) = defs.get(&(
            r.kind,
            r.name.as_str(),
            r.owner.as_deref(),
            r.scope.as_ref(),
        )) {
            if r.kind == Point
                && a.trees[r.span.file.0]
                    .command_at(r.span.range.start)
                    .is_some_and(|c| !s.available_before(c.span.start))
            {
                if a.diagnostics.len() < 128 {
                    a.diagnostics.push(Diagnostic::error(
                        "F0401",
                        r.span.file,
                        r.span.range.clone(),
                        format!("declare the component before using terminal ‘{}’", r.name),
                    ));
                }
            } else {
                r.target = Some(s.span.clone());
            }
        } else if !r.name.is_empty() && a.diagnostics.len() < 128 {
            if a.trees[r.span.file.0]
                .diagnostics
                .iter()
                .any(|d| d.incomplete && d.primary.range.start == r.span.range.end)
            {
                continue;
            }
            if r.kind == Column
                && !a
                    .symbols
                    .iter()
                    .any(|s| s.kind == Column && s.owner == r.owner)
            {
                continue;
            }
            if r.kind == Label && titles.get(&r.name).is_some_and(|(count, _)| *count > 1) {
                a.diagnostics.push(Diagnostic::error(
                    "F0401",
                    r.span.file,
                    r.span.range.clone(),
                    format!(
                        "ambiguous heading {}. Give each heading a distinct {{#label}}",
                        r.name
                    ),
                ));
                continue;
            }
            let message = if r.kind == Point && r.name.contains('.') {
                format!("unknown terminal ‘{}’", r.name)
            } else {
                format!("unknown {:?} ‘{}’", r.kind, r.name)
            };
            let diagnostic = Diagnostic::error("F0401", r.span.file, r.span.range.clone(), message);
            a.diagnostics.push(crate::validate::suggest(
                diagnostic,
                &r.name,
                defs.keys()
                    .filter(|(k, _, owner, scope)| {
                        *k == r.kind && *owner == r.owner.as_deref() && *scope == r.scope.as_ref()
                    })
                    .map(|(_, n, _, _)| *n),
            ));
        }
    }
}

/// Link uses of author notation. Built-ins have no authored destination.
pub(super) fn link_math(a: &mut Analysis) {
    let mut by_name = HashMap::<_, Vec<_>>::new();
    for s in a.symbols.iter().filter(|s| s.kind == Math) {
        if let Some(scope) = &s.scope {
            by_name
                .entry((scope.file, s.name.as_str()))
                .or_default()
                .push((scope, s));
        }
    }
    if by_name.is_empty() {
        return;
    }
    for file in a.files.ids() {
        let src = a.files.source(file).unwrap();
        for token in &a.trees[file.0].tokens {
            if token.kind != TokenKind::MathCommand {
                continue;
            }
            let r = token.span.clone();
            let Some(defs) = by_name.get(&(file, &src[r.start + 1..r.end])) else {
                continue;
            };
            if let Some((_, def)) = defs
                .iter()
                .filter(|(scope, _)| scope.range.contains(&r.start))
                .min_by_key(|(scope, _)| scope.range.len())
            {
                let mut reference = Reference::new(Math, src, file, r.start + 1..r.end, None, None);
                reference.target = Some(def.span.clone());
                a.references.push(reference);
            }
        }
    }
}

#[cfg(test)]
mod csv_tests {
    use super::*;

    #[test]
    fn column_symbols_use_original_header_spelling_only() {
        let text = "\u{feff}\r\n\" café, á \",\"k\"\"g\", raw\"quote\nOther,1,2\n";
        let mut symbols = Vec::new();
        csv(&mut symbols, FileId(3), text, "values");
        assert_eq!(symbols.len(), 3);
        for (symbol, (name, source)) in symbols.iter().zip([
            ("café, á", "café, á"),
            ("k\"g", "k\"\"g"),
            ("raw\"quote", "raw\"quote"),
        ]) {
            assert_eq!(symbol.kind, Column);
            assert_eq!(symbol.name, name);
            assert_eq!(symbol.owner.as_deref(), Some("values"));
            assert_eq!(symbol.span.file, FileId(3));
            assert_eq!(&text[symbol.span.range.clone()], source);
        }
    }
}
