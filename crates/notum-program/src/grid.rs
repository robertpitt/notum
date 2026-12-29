//! Expand grid children first so conditionals, components and loops can
//! contribute cells. Only wrappers are synthetic. Contents keep their spans.
use crate::{
    Command, Engine, Error, Expansion, Result, Scope, Styles, identifier, span,
    style::{self, Fields},
};
use std::{collections::BTreeMap, ops::Range};

const MAX_CELLS: usize = 4096;

fn list(text: &str) -> Option<&str> {
    text.strip_prefix('[')?.strip_suffix(']')
}

fn widths(fields: &Fields, limit: usize, at: &Range<usize>) -> Result<Vec<f64>> {
    let fail = |msg| Error::new(at.clone(), msg);
    let count = fields
        .get("columns")
        .map(|n| {
            n.parse::<usize>()
                .ok()
                .filter(|n| (1..=limit).contains(n))
                .ok_or_else(|| fail("invalid column count"))
        })
        .transpose()?;
    let Some(raw) = fields.get("widths") else {
        let n = count.ok_or_else(|| fail("specify columns or widths for the grid"))?;
        return Ok(vec![100. / n as f64; n]);
    };
    let mut shares = Vec::new();
    for value in list(raw)
        .ok_or_else(|| fail("expected a list of widths"))?
        .split(',')
    {
        let width = value
            .trim()
            .strip_suffix('%')
            .and_then(|n| n.parse::<f64>().ok())
            .filter(|w| *w > 0. && *w <= 100.)
            .ok_or_else(|| fail("expected positive width percentages"))?;
        if shares.len() == limit {
            return Err(Error::new(at.clone(), format!("at most {limit} widths")));
        }
        shares.push(width);
    }
    if count.is_some_and(|n| n != shares.len()) || (shares.iter().sum::<f64>() - 100.).abs() > 1e-6
    {
        return Err(fail("expected one width per column totalling 100%"));
    }
    Ok(shares)
}

// Each name occupies one contiguous interval in a single row.
fn regions<'a>(
    fields: &'a Fields,
    count: usize,
    at: &Range<usize>,
) -> Result<Vec<(&'a str, usize)>> {
    let Some(raw) = fields.get("regions") else {
        return Ok(Vec::new());
    };
    let mut names = std::collections::BTreeSet::new();
    let mut order: Vec<(&str, usize)> = Vec::new();
    let invalid = || Error::new(at.clone(), "expected a list of region rows");
    let pattern = list(raw).ok_or_else(invalid)?;
    for row in style::parts(pattern, false) {
        let mut columns = 0;
        for name in list(row).ok_or_else(invalid)?.split(',').map(str::trim) {
            if columns > 0
                && let Some((prev, n)) = order.last_mut()
                && *prev == name
            {
                *n += 1;
            } else {
                if !style::identifier(name) || !names.insert(name) {
                    return Err(Error::new(
                        at.clone(),
                        format!("invalid or disjoint region {name}"),
                    ));
                }
                if order.len() == MAX_CELLS {
                    return Err(Error::new(at.clone(), "maximum 4096 regions per grid"));
                }
                order.push((name, 1));
            }
            columns += 1;
        }
        if columns != count {
            return Err(Error::new(
                at.clone(),
                format!("expected {count} region names per row"),
            ));
        }
    }
    Ok(order)
}

pub(super) fn validate_master(fields: &Fields, at: Range<usize>) -> Result<()> {
    if fields.contains_key("columns")
        || fields.contains_key("widths")
        || fields.contains_key("regions")
    {
        let shares = widths(fields, 6, &at)?;
        regions(fields, shares.len(), &at)?;
    }
    Ok(())
}

fn options(styles: &Styles, args: &str, at: &Range<usize>) -> Result<Fields> {
    let mut fields = Fields::new();
    let spec = notum_schema::command("grid").expect("grid specification");
    for part in style::parts(args, false).filter(|s| !s.is_empty()) {
        let (key, value) = part
            .split_once(':')
            .ok_or_else(|| Error::new(at.clone(), "expected key: value in grid options"))?;
        let (key, value) = (key.trim(), value.trim());
        let arg = spec
            .option(key)
            .ok_or_else(|| Error::new(at.clone(), format!("unknown grid option {key}")))?;
        arg.validate(value)
            .map_err(|e| Error::new(at.clone(), format!("grid.{key} {e}")))?;
        if fields.insert(key.to_owned(), value.to_owned()).is_some() {
            return Err(Error::new(
                at.clone(),
                format!("duplicate grid option {key}"),
            ));
        }
    }
    if let Some(id) = fields.remove("master") {
        crate::master::inherit(&mut fields, styles.master(&id, at.clone())?);
        fields.retain(|k, _| {
            matches!(
                k.as_str(),
                "columns" | "gap" | "widths" | "regions" | "span"
            )
        });
    }
    Ok(fields)
}

struct Cell {
    body: Range<usize>,
    origin: Range<usize>,
    tracks: usize,
}

fn cells(inner: &Expansion, order: Vec<(&str, usize)>, at: &Range<usize>) -> Result<Vec<Cell>> {
    let mut result = Vec::new();
    let mut named = BTreeMap::new();
    let mut rest = inner.text.trim_start();
    while !rest.is_empty() {
        if rest.starts_with("//") {
            rest = rest
                .split_once('\n')
                .map_or("", |(_, tail)| tail.trim_start());
            continue;
        }
        let name = rest.strip_prefix('@').map(identifier).unwrap_or_default();
        if !matches!(name, "cell" | "region") {
            let start = inner.text.len() - rest.len();
            return Err(Error::new(
                inner.original_span(start..start + rest.chars().next().unwrap().len_utf8()),
                "expected @cell or @region inside @grid",
            ));
        }
        let cmd = Command::parse(&inner.text, rest, name)
            .map_err(|e| Error::new(inner.original_span(e.span), e.message))?;
        rest = rest[cmd.raw.len()..].trim_start();
        let header = cmd
            .body
            .map_or(cmd.raw, |body| &cmd.raw[..span(cmd.raw, body).start]);
        let origin = inner.original_span(span(&inner.text, header));
        let fail = |msg| Error::new(origin.clone(), msg);
        if named.len() + result.len() >= MAX_CELLS {
            return Err(fail("maximum 4096 cells per grid"));
        }
        let body = cmd
            .body
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| fail("expected non-empty braced cell content"))?;
        let body = span(&inner.text, body);
        let args = cmd.args.unwrap_or_default().trim();
        if name == "region" {
            if order.is_empty() || !style::identifier(args) {
                return Err(fail("@region(name) requires a named regions pattern"));
            }
            let cell = Cell {
                body,
                origin: origin.clone(),
                tracks: 1,
            };
            if named.insert(args, cell).is_some() {
                return Err(Error::new(origin, format!("duplicate region {args}")));
            }
        } else {
            if !order.is_empty() {
                return Err(fail("use @region(name) for a named grid"));
            }
            let tracks = if args.is_empty() {
                1
            } else {
                args.split_once(':')
                    .filter(|(key, _)| key.trim() == "span")
                    .and_then(|(_, v)| v.trim().parse().ok())
                    .filter(|n| (1..=8).contains(n))
                    .ok_or_else(|| fail("expected span: 1 to 8 in @cell"))?
            };
            result.push(Cell {
                body,
                origin,
                tracks,
            });
        }
    }
    for (name, tracks) in order {
        let mut cell = named
            .remove(name)
            .ok_or_else(|| Error::new(at.clone(), format!("missing region {name}")))?;
        cell.tracks = tracks;
        result.push(cell);
    }
    if let Some((name, cell)) = named.into_iter().next() {
        return Err(Error::new(cell.origin, format!("unknown region {name}")));
    }
    if result.is_empty() {
        return Err(Error::new(at.clone(), "expected at least one cell in grid"));
    }
    Ok(result)
}

impl<'s> Engine<'s> {
    pub(super) fn grid(
        &mut self,
        scope: &mut Scope<'s>,
        cmd: Command<'s>,
        at: Range<usize>,
    ) -> Result<()> {
        if self.in_grid {
            return Err(Error::new(at, "nested grids are not supported"));
        }
        let args = self.options(&scope.env, cmd.args.unwrap_or_default())?;
        let parent = self.parent;
        let args = crate::options::normalize(
            "grid",
            &args,
            at.clone(),
            Some(&mut self.arguments(&scope.env)),
            parent,
        )?;
        let page_style = style::parts(&args, false).find_map(|part| {
            let (key, value) = part.split_once(':')?;
            (key.trim() == "style" && scope.styles.is_page(value.trim())).then_some(part)
        });
        let styled = if let Some(part) = page_style {
            Some(args.replacen(part, &part.replacen("style", "master", 1), 1))
        } else {
            scope.styles.resolve("grid", &args, at.clone())?
        };
        let fields = options(&scope.styles, styled.as_deref().unwrap_or(&args), &at)?;
        let widths = widths(&fields, 8, &at)?;
        let order = regions(&fields, widths.len(), &at)?;
        let gap = fields.get("gap").map_or("4mm", String::as_str);
        let span = fields.get("span").map_or("column", String::as_str);
        let row = format!("@row(gap: {gap}, span: {span}) {{\n");

        let mut inner = std::mem::take(&mut self.out);
        self.out.original_len = self.source.len();
        self.in_grid = true;
        scope.push();
        self.walk(scope, cmd.body.unwrap())?;
        scope.pop();
        self.in_grid = false;
        std::mem::swap(&mut inner, &mut self.out);
        self.charge(inner.text.len(), &at)?;
        let mut column = 0;
        for cell in cells(&inner, order, &at)? {
            if column == 0 {
                self.generated(&row, cmd.raw)?;
            }
            let end = column + cell.tracks;
            let Some(shares) = widths.get(column..end) else {
                return Err(Error::new(
                    cell.origin,
                    "cell span exceeds remaining tracks",
                ));
            };
            let width = shares.iter().sum::<f64>().min(100.);
            let head = format!("@box(width: {width}%, tracks: {}) {{\n", cell.tracks);
            self.out.write(&head, cell.origin.clone(), false)?;
            inner.copy_into(cell.body, &mut self.out)?;
            self.out.write("\n}\n", cell.origin, false)?;
            column = end;
            if end == widths.len() {
                self.generated("}\n", cmd.raw)?;
                column = 0;
            }
        }
        if column != 0 {
            return Err(Error::new(
                at,
                "incomplete grid row: fill all tracks with cells or a span",
            ));
        }
        Ok(())
    }
}
