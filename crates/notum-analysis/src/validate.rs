use super::*;
use notum_schema::{ArgumentSpec, Context, ValueType, commands, lookup};
use notum_syntax::Command;

pub(super) fn suggest<'a>(
    d: Diagnostic,
    word: &str,
    items: impl Iterator<Item = &'a str>,
) -> Diagnostic {
    if let Some(name) = notum_schema::closest(word, items) {
        let span = d.primary.clone();
        d.help(format!("Did you mean {name}?")).fix(span, name)
    } else {
        d
    }
}

fn invalid(
    file: FileId,
    range: Range<usize>,
    raw: &str,
    field: &ArgumentSpec,
    message: String,
) -> Diagnostic {
    let units = field.units();
    let number = raw.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '%');
    let suffix = &raw[number.len()..];
    if !units.is_empty() && !units.contains(&suffix) && number.parse::<f64>().is_ok() {
        let at = range.start + number.len()..range.end;
        let mut d = Diagnostic::error(
            "F0304",
            file,
            at.clone(),
            format!("expected {} in {}", field.name, units.join(" or ")),
        );
        for unit in units {
            if field.validate(&format!("{number}{unit}")).is_ok() {
                d = d.fix(file.span(at.clone()), *unit)
            }
        }
        return d;
    }
    let d = Diagnostic::error("F0301", file, range, format!("{} {message}", field.name));
    suggest(d, raw, field.choices().iter().copied())
}

fn has(c: &Command, src: &str, name: &str) -> bool {
    c.args
        .iter()
        .any(|arg| arg.name.as_ref().is_some_and(|r| &src[r.clone()] == name))
}

pub(super) fn check(
    file: FileId,
    src: &str,
    tree: &Tree,
    errors: &mut Vec<Diagnostic>,
    refs: &mut Vec<Reference>,
) {
    let mut used = std::collections::HashMap::new();
    for c in &tree.commands {
        if errors.len() >= 128 {
            break;
        }
        let name = &src[c.name.clone()];
        if name.is_empty() {
            continue;
        }
        let parent = c.parent.map(|i| &tree.commands[i]);
        let outer = parent.map(|p| &src[p.name.clone()]);
        let ctx = context(outer, true);
        let inline = matches!(
            ctx,
            Context::Body | Context::Box | Context::Document | Context::Table
        );
        let spec = lookup(ctx, name).or_else(|| {
            if inline {
                lookup(Context::Inline, name)
            } else {
                None
            }
        });
        let Some(spec) = spec else {
            let d = Diagnostic::error(
                "F0201",
                file,
                c.name.clone(),
                format!("unknown command @{name} in {ctx:?}"),
            );
            let d = if c.name.end == src.len() && commands(ctx).any(|s| s.name.starts_with(name)) {
                d.incomplete()
            } else {
                d
            };
            errors.push(suggest(d, name, commands(ctx).map(|s| s.name)));
            continue;
        };
        let mut position = 0;
        used.clear();
        let before = errors.len();
        for arg in &c.args {
            if errors.len() >= 128 {
                return;
            }
            let field = if let Some(range) = arg.name.clone() {
                let key = &src[range.clone()];
                if let Some(first) = used.insert(key, range.clone()) {
                    errors.push(
                        Diagnostic::error("F0203", file, range, format!("duplicate option {key}"))
                            .related(file.span(first), "first supplied here"),
                    );
                    continue;
                }
                let Some(field) = spec.option(key) else {
                    let d = Diagnostic::error(
                        "F0202",
                        file,
                        range,
                        format!("unknown option {key} for @{name}"),
                    );
                    errors.push(suggest(
                        d,
                        key,
                        spec.arguments
                            .iter()
                            .filter(|a| a.position.is_none())
                            .map(|a| a.name),
                    ));
                    continue;
                };
                field
            } else {
                position += 1;
                let Some(field) = spec.positional(position - 1) else {
                    errors.push(Diagnostic::error(
                        "F0204",
                        file,
                        arg.value.clone(),
                        if matches!(name,"title"|"author"|"abstract"|"paragraph"|"section"|"subsection"|"subsubsection") {
                            format!("put text in braces, e.g. @{name} {{ Text }}. Parentheses hold settings")
                        } else {format!("unexpected positional argument for @{name}")},
                    ));
                    continue;
                };
                field
            };
            let raw = &src[arg.value.clone()];
            if raw.is_empty() {
                continue;
            }
            if let Err(reason) = field.validate(raw) {
                errors.push(invalid(file, arg.value.clone(), raw, field, reason));
                continue;
            }
            match field.kind {
                ValueType::DatasetColumn => {
                    if let Some(p) = parent
                        && let Some(dataset) = symbols::option(p, src, "data")
                    {
                        refs.push(Reference::new(
                            SymbolKind::Column,
                            src,
                            file,
                            symbols::inner(src, arg.value.clone()),
                            None,
                            Some(src[dataset].to_string()),
                        ));
                    }
                }
                ValueType::Point if !raw.starts_with('(') => {
                    if let Some(p) = parent {
                        refs.push(Reference::new(
                            SymbolKind::Point,
                            src,
                            file,
                            arg.value.clone(),
                            Some(file.span(p.span.clone())),
                            None,
                        ));
                    }
                }
                _ => {}
            }
        }
        if errors.len() != before
            || tree
                .diagnostics
                .iter()
                .any(|d| (c.span.start..=c.span.end).contains(&d.primary.range.start))
        {
            continue;
        }
        for field in spec.arguments.iter().filter(|a| a.required) {
            if !field
                .position
                .map_or_else(|| used.contains_key(field.name), |i| i < position)
            {
                let at = c.arguments.as_ref().map_or(c.name.end, |r| r.end);
                errors.push(
                    Diagnostic::error(
                        "F0302",
                        file,
                        at..at,
                        format!("@{name} requires {}", field.name),
                    )
                    .incomplete()
                    .help(field.description),
                );
            }
        }
        let conditional = match name {
            "data" => !has(c, src, "source"),
            "figure" => !has(c, src, "caption"),
            "sources" => position == 0,
            "table" => !has(c, src, "data"),
            "math" => !has(c, src, "shorthand"),
            _ => false,
        };
        if c.body.is_none() && (spec.requires_body() || conditional) && before == errors.len() {
            let at = c.span.end..c.span.end;
            errors.push(
                Diagnostic::error(
                    "F0303",
                    file,
                    at.clone(),
                    format!("expected a body after @{name}"),
                )
                .incomplete()
                .fix(file.span(at), " { }"),
            );
        }
    }
}
