//! Normalize the authored argument vocabulary before style resolution. Leave
//! unchanged headers borrowed so their original source offsets survive.
use crate::arguments::Arguments;
use crate::{Error, Result, style::parts};
use notum_expr::Value;
use notum_schema::{ArgumentSpec, CommandSpec, Context, ValueType};
use std::{borrow::Cow, collections::BTreeSet, ops::Range, sync::OnceLock};

/// Cheap conservative dispatch for the parser's unexpanded fast path. Build
/// positional names from the catalog so adding a command doesn't require a
/// second list of aliases.
pub fn uses_options(source: &str) -> bool {
    use Context::*;
    static POSITIONALS: OnceLock<BTreeSet<&str>> = OnceLock::new();
    let names = POSITIONALS.get_or_init(|| {
        [
            Document, Grid, Inline, Table, Draw, Chart, Graph, Plot, Math,
        ]
        .into_iter()
        .flat_map(notum_schema::commands)
        .flat_map(|cmd| cmd.arguments)
        .filter(|a| a.position.is_some() && !a.variadic)
        .map(|a| a.name)
        .collect()
    });
    // Most documents have labelled headings. Only graph nodes use id as
    // a positional argument, so leave ordinary section IDs on the fast path.
    if source.contains("@theme")
        || source.contains("@style(")
        || source.match_indices('@').any(|(i, _)| {
            let after = &source[i + 1..];
            let name = crate::source::identifier(after);
            let Some(tail) = after[name.len()..].trim_start().strip_prefix('(') else {
                return false;
            };
            // Constant arithmetic and built-in calls need expansion even
            // without any @let or @fn in this manuscript. Stop at the first
            // nested call or pair, keeping this scan linear on broken input.
            let args = tail.split(['(', ')']).next().unwrap();
            tail[args.len()..].starts_with('(')
                || args.contains([
                    '+', '-', '*', '/', '^', '[', '{', '!', '=', '<', '>', '&', '|',
                ])
                || args
                    .split([',', ':'])
                    .any(|s| matches!(s.trim(), "pi" | "e") || s.contains(" %"))
                || tail.trim_start().starts_with('"')
                    && matches!(name, "page" | "pagebreak" | "list" | "columns")
        })
    {
        return true;
    }
    let graphics = source.contains("@draw") || source.contains("@plot");
    let nodes = source.contains("@node");
    source.match_indices(':').any(|(idx, _)| {
        let tail = source[idx + 1..].trim_start();
        if tail.starts_with(['[', '{']) || tail.starts_with("true") || tail.starts_with("false") {
            return true;
        }
        let before = source[..idx].trim_end();
        let key = before
            .rsplit(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .next()
            .unwrap();
        let prev = before[..before.len() - key.len()].trim_end();
        (key != "id" || nodes)
            && prev.ends_with(['(', ','])
            && (tail.starts_with('"') && key != "id"
                || names.contains(key)
                || matches!(key, "type" | "style" | "widths")
                || graphics
                    && matches!(
                        key,
                        "stroke" | "fill" | "color" | "dash" | "arrows" | "opacity" | "thickness"
                    ))
    })
}

pub(super) fn property<'a>(
    target: &str,
    key: &str,
    value: &'a str,
    env: &mut Arguments<'_>,
    at: &Range<usize>,
) -> Result<Cow<'a, str>> {
    let name = match (target, key) {
        ("master", "regions") => "grid",
        ("master", _) => "pagebreak",
        _ => target,
    };
    match notum_schema::command(name).and_then(|c| c.option(key)) {
        Some(field) => env.value(field, value, at),
        None => Ok(Cow::Borrowed(value)),
    }
}

pub(super) fn catalog(name: &str, parent: Option<&str>) -> Option<&'static CommandSpec> {
    use Context::*;
    let ctx = match parent {
        Some("chart") => Chart,
        Some("plot") => Plot,
        Some("draw") => Draw,
        Some("graph" | "group") => Graph,
        Some("table") => Table,
        Some("math") => Math,
        Some("grid") => Grid,
        _ => Document,
    };
    notum_schema::lookup(ctx, name)
        .or_else(|| notum_schema::command(name))
        .or_else(|| notum_schema::lookup(Inline, name))
        .or_else(|| notum_schema::lookup(Grid, name))
}

// A bound collection is data, never command source. Reject separators within
// strings, and run the normal typed option checks on the assembled literal.
pub(super) fn binding(
    arg: &ArgumentSpec,
    value: &Value,
) -> std::result::Result<Option<String>, String> {
    use ValueType::*;
    let scalar = |v: &Value| {
        let text = v.render().map_err(|e| e.message)?;
        if text.len() > 512 || text.contains([',', '[', ']', '{', '}', ':', '"', '\n', '\r']) {
            return Err("expected a single structured option value".to_owned());
        }
        Ok(text)
    };
    let literal = match (arg.kind, value) {
        (Color | Ink | HexColor, Value::String(text)) => {
            // Quote only a complete hexadecimal colour. Palette names remain
            // bare, and neither path can introduce command delimiters.
            let value = if text.starts_with('#') && text.len() == 7 {
                format!("\"{text}\"")
            } else if arg.choices().contains(&text.as_str()) {
                text.clone()
            } else {
                return Err("expected a palette name or #RRGGBB colour".into());
            };
            arg.validate(&value)?;
            return Ok(Some(value));
        }
        (_, Value::Bool(b)) if arg.choices().contains(&"true") => {
            return Ok(Some(if *b { "on" } else { "off" }.to_owned()));
        }
        (TrackWidths | TableWidths | AlignmentList, Value::List(items)) => {
            if items.len() > 256 {
                return Err("expected at most 256 column options".into());
            }
            let list = items
                .iter()
                .map(scalar)
                .collect::<std::result::Result<Vec<_>, _>>()?;
            format!("[{}]", list.join(","))
        }
        (RegionList, Value::List(items)) => {
            let mut rows = Vec::new();
            for item in items {
                if let Value::List(row) = item {
                    if row.len() > 8 {
                        return Err("expected at most eight columns in a region row".into());
                    }
                    let cells = row
                        .iter()
                        .map(scalar)
                        .collect::<std::result::Result<Vec<_>, _>>()?;
                    rows.push(format!("[{}]", cells.join(",")));
                } else {
                    rows.push(scalar(item)?);
                }
            }
            format!("[{}]", rows.join(","))
        }
        (FeatureMap, Value::Record(fields)) => {
            if fields.len() > 32 {
                return Err("expected at most 32 OpenType settings".into());
            }
            let mut pairs = Vec::with_capacity(fields.len());
            for (key, v) in fields {
                // A quoted expression key must still name exactly one tag.
                if key.contains([',', ':']) {
                    return Err("expected a four-character OpenType tag".into());
                }
                pairs.push(format!("{key}:{}", scalar(v)?));
            }
            format!("{{{}}}", pairs.join(","))
        }
        _ => return Ok(None),
    };
    Ok(Some(literal))
}

pub(super) fn normalize<'a>(
    name: &str,
    args: &'a str,
    span: Range<usize>,
    mut env: Option<&mut Arguments<'_>>,
    parent: Option<&str>,
) -> Result<Cow<'a, str>> {
    if args.is_empty() {
        return Ok(Cow::Borrowed(args));
    }
    let Some(spec) = catalog(name, parent) else {
        return Ok(Cow::Borrowed(args));
    };
    let fail = |message: String| Error::new(span.clone(), format!("@{name}: {message}"));
    let mut resolve = |field: &ArgumentSpec, raw: &'a str| match env.as_deref_mut() {
        Some(env) if field.kind == ValueType::Expression && field.position.is_some() => {
            match name {
                "area" | "function" => env.curve("x", raw, &span),
                "polar" | "parametric" => env.curve("t", raw, &span),
                _ => env.value(field, raw, &span),
            }
        }
        Some(env) => env.value(field, raw, &span),
        None => field.canonical(raw).map_err(&fail),
    };
    let mut positional = Vec::<Option<&str>>::new();
    let mut named = vec![];
    let mut modified = false;
    let mut columns = false;
    let mut widths = None;
    let mut supplied_named = false;
    for piece in parts(args, false) {
        if named.len() + positional.len() > 256 {
            return Err(fail("too many arguments".into()));
        }
        let pair = piece.split_once(':').filter(|(key, _)| {
            crate::source::is_name(key.trim())
                && (name != "ref"
                    || key.trim() == "label"
                    || key.trim() == "text" && !positional.is_empty())
        });
        let Some((key, v)) = pair else {
            if supplied_named || piece.is_empty() {
                // Let the native parser report malformed or unfinished headers.
                return Ok(Cow::Borrowed(args));
            }
            positional.push(Some(piece));
            continue;
        };
        supplied_named = true;
        let key = key.trim();
        let raw = v.trim();
        let Some(field) = spec.option(key) else {
            named.push(Cow::Borrowed(piece));
            continue;
        };
        if let Some(i) = field.position {
            if positional.len() <= i {
                positional.resize(i + 1, None);
            }
            if positional[i].replace(raw).is_some() {
                return Err(fail(format!("duplicate argument {}", field.name)));
            }
            modified = true;
            continue;
        }
        let value = resolve(field, raw)?;
        columns |= key == "columns";
        if key == "widths" {
            widths = Some(value.split(',').count());
        }
        if value != raw || (name == "page" && key == "style") {
            let key = if name == "page" && key == "style" {
                "template"
            } else {
                key
            };
            named.push(Cow::Owned(format!("{key}: {value}")));
            modified = true;
        } else {
            named.push(Cow::Borrowed(piece));
        }
    }
    if let Some(count) = widths
        && !columns
    {
        match name {
            "columns" if positional.is_empty() => {
                named.insert(0, Cow::Owned(count.to_string()));
                modified = true;
            }
            "pagebreak" => {
                named.push(Cow::Owned(format!("columns: {count}")));
                modified = true;
            }
            _ => {}
        }
    }
    let mut result = Vec::with_capacity(named.len() + positional.len());
    for (index, value) in positional.into_iter().enumerate() {
        let value = value.ok_or_else(|| fail("missing positional argument".into()))?;
        if value.is_empty() {
            return Err(fail("expected an argument value".into()));
        }
        if let Some(field) = spec.positional(index) {
            let canonical = resolve(field, value)?;
            modified |= canonical != value;
            result.push(canonical);
        } else {
            result.push(Cow::Borrowed(value));
        }
    }
    if !modified {
        return Ok(Cow::Borrowed(args));
    }
    result.extend(named);
    Ok(Cow::Owned(result.join(", ")))
}

/// Attach the canonical key to each argument, including the implicit keys
/// of values given positionally. Used only on headers that need rewriting.
fn keyed<'a>(
    name: &'a str,
    spec: Option<&'static CommandSpec>,
    args: &'a str,
) -> impl Iterator<Item = (&'a str, &'a str, &'a str)> {
    let mut index = 0;
    parts(args, false)
        .filter(|s| !s.is_empty())
        .map(move |piece| {
            if let Some((key, value)) = piece.split_once(':').filter(|(key, _)| {
                crate::source::is_name(key.trim())
                    && (name != "ref" || key.trim() == "label" || key.trim() == "text" && index > 0)
            }) {
                let key = key.trim();
                let key = spec.and_then(|s| s.option(key)).map_or(key, |a| a.name);
                (key, piece, value.trim())
            } else {
                let key = spec
                    .and_then(|s| s.positional(index))
                    .map_or("", |a| a.name);
                index += 1;
                (key, piece, piece)
            }
        })
}

impl crate::Engine<'_> {
    /// Preserve byte-exact positions of local values when a sibling argument
    /// is expanded, renamed or moved. Inherited options point to the header.
    pub(super) fn write_options(
        &mut self,
        name: &str,
        header: &str,
        args: &str,
        values: &str,
    ) -> Result<()> {
        // With no local arguments every value maps to the header. A lone
        // style selection is likewise consumed during style resolution.
        let generated = args.is_empty()
            || (name == "paragraph"
                && crate::style::single_style(args).is_some()
                && !values.contains("style"));
        if generated {
            self.generated("(", header)?;
            for (i, piece) in parts(values, false).filter(|s| !s.is_empty()).enumerate() {
                if i != 0 {
                    self.generated(", ", header)?;
                }
                self.generated(piece, header)?;
            }
            return self.generated(")", header);
        }
        let spec = catalog(name, self.parent);
        let mut authored = std::collections::BTreeMap::new();
        for (key, piece, raw) in keyed(name, spec, args).take(257) {
            authored
                .entry(key)
                .or_insert_with(std::collections::VecDeque::new)
                .push_back((piece, raw));
        }
        self.generated("(", header)?;
        for (i, (key, piece, value)) in keyed(name, spec, values).enumerate() {
            if i > 0 {
                self.generated(", ", header)?;
            }
            match authored.get_mut(key).and_then(|v| v.pop_front()) {
                Some((original, _)) if original == piece => self.copy(original)?,
                Some((_, raw)) if raw == piece => self.copy(raw)?,
                Some((original, raw)) if value == raw && !raw.is_empty() => {
                    self.generated(&piece[..piece.len() - raw.len()], original)?;
                    self.copy(raw)?;
                }
                Some((original, raw)) => {
                    let prefix = &piece[..piece.len() - value.len()];
                    if !prefix.is_empty() {
                        self.generated(prefix, original)?;
                    }
                    self.generated(value, raw)?;
                }
                None => self.generated(piece, header)?,
            }
        }
        self.generated(")", header)
    }
}
