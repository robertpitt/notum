//! Lower typed arguments to one validated native value. Only authored
//! arguments are evaluated, never a second pass over inherited defaults.
use crate::{Engine, Error, Result, bindings::expression_error, source::is_name, style::parts};
use notum_expr::{Env, Value};
use notum_schema::{ArgumentSpec, ValueType};
use std::{borrow::Cow, ops::Range};

pub(super) struct Arguments<'a> {
    pub source: &'a str,
    pub env: &'a Env,
    pub work: &'a mut usize,
    pub steps: &'a mut usize,
}

impl Engine<'_> {
    pub(super) fn arguments<'a>(&'a mut self, env: &'a Env) -> Arguments<'a> {
        Arguments {
            source: self.source,
            env,
            work: &mut self.work,
            steps: &mut self.steps,
        }
    }
}

impl Arguments<'_> {
    // Legacy interpolation may already have replaced a header. In that
    // case the generated buffer has no byte-exact offsets into the source.
    fn origin(&self, raw: &str) -> Option<Range<usize>> {
        let start = (raw.as_ptr() as usize).checked_sub(self.source.as_ptr() as usize)?;
        let end = start.checked_add(raw.len())?;
        (end <= self.source.len()).then_some(start..end)
    }

    fn eval(&mut self, raw: &str, at: &Range<usize>) -> Result<Value> {
        *self.steps = self
            .steps
            .checked_sub(1)
            .ok_or_else(|| Error::new(at.clone(), "program exceeds 65536 expansion steps"))?;
        self.env.eval_with_budget(raw, self.work).map_err(|err| {
            if self.origin(raw).is_some() {
                expression_error(self.source, raw, err)
            } else {
                Error::new(at.clone(), err.message)
            }
        })
    }

    /// The plot engine samples x or t later. Preserve that local name
    /// even when an outer binding has the same spelling. Other numeric
    /// bindings are constants, with negative bases grouped for powers.
    pub(super) fn curve<'a>(
        &mut self,
        variable: &str,
        raw: &'a str,
        at: &Range<usize>,
    ) -> Result<Cow<'a, str>> {
        let mut out = String::new();
        let mut offset = 0;
        for word in raw.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
            if word == variable || !is_name(word) || self.env.get(word).is_none() {
                continue;
            }
            let range = crate::source::span(raw, word);
            if raw[range.end..].trim_start().starts_with('(') {
                continue;
            }
            let Value::Number(n) = self.eval(word, at)? else {
                return Err(Error::new(
                    self.origin(word).unwrap_or_else(|| at.clone()),
                    "expected a numeric plot constant",
                ));
            };
            out.push_str(&raw[offset..range.start]);
            if n < 0. {
                out.push_str(&format!("({n})"));
            } else {
                out.push_str(&n.to_string());
            }
            if out.len() > 1024 {
                return Err(Error::new(at.clone(), "plot expression exceeds 1024 bytes"));
            }
            offset = range.end;
        }
        if offset == 0 {
            return Ok(Cow::Borrowed(raw));
        }
        out.push_str(&raw[offset..]);
        Ok(Cow::Owned(out))
    }

    // Keep literal choices, authored identifiers and quoted text intact.
    // Native validation still owns malformed literals, including misspelled
    // palette names. Parentheses force expression lookup in ambiguous cases.
    fn expression(&self, field: &ArgumentSpec, raw: &str) -> bool {
        use ValueType::*;
        if raw.is_empty()
            || raw.starts_with('$')
            || raw
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .is_some_and(|s| !s.contains('"'))
        {
            return false;
        }
        if field.kind == Expression {
            // Plots have their own evaluator for x, t and symbolic functions.
            // Evaluate program constants only when a binding is in use.
            return raw
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .any(|name| !name.is_empty() && self.env.get(name).is_some());
        }
        if field.validate(raw).is_ok() {
            return false;
        }
        if is_name(raw) {
            return self.env.get(raw).is_some() || matches!(raw, "pi" | "e");
        }
        if matches!(field.kind, Color | Ink | HexColor | Enum(_)) && crate::style::identifier(raw) {
            return false;
        }
        raw.contains([
            '(', '[', '{', '+', '-', '*', '/', '^', '%', '!', '=', '<', '>', '&', '|', '.',
        ])
    }

    pub(super) fn value<'a>(
        &mut self,
        field: &ArgumentSpec,
        raw: &'a str,
        fallback: &Range<usize>,
    ) -> Result<Cow<'a, str>> {
        use ValueType::*;
        // Resolve each component independently, retaining authored whitespace.
        let pair = match field.kind {
            Point => raw
                .strip_prefix('(')
                .and_then(|p| p.strip_suffix(')'))
                .and_then(|p| {
                    let mut coords = parts(p, false);
                    let pair = (coords.next()?, coords.next()?, Coordinate);
                    coords.next().is_none().then_some(pair)
                }),
            Interval => {
                let (a, b) = notum_schema::plot_interval(raw).map_err(|message| {
                    Error::new(
                        self.origin(raw).unwrap_or_else(|| fallback.clone()),
                        message,
                    )
                })?;
                Some((a, b, Expression))
            }
            _ => None,
        };
        if let Some((x, y, kind)) = pair {
            let coord = ArgumentSpec { kind, ..*field };
            let a = self.value(&coord, x, fallback)?;
            let b = self.value(&coord, y, fallback)?;
            if a == x && b == y {
                return Ok(Cow::Borrowed(raw));
            }
            let mut out = raw.to_owned();
            for (original, replacement) in [(y, b), (x, a)] {
                out.replace_range(crate::source::span(raw, original), &replacement);
            }
            return Ok(Cow::Owned(out));
        }
        let at = self.origin(raw).unwrap_or_else(|| fallback.clone());
        let env = self.env;
        let fail = |message: std::string::String| {
            Error::new(
                env.origin(raw).unwrap_or_else(|| at.clone()),
                format!("{} {message}", field.name),
            )
        };
        if field.kind == Point || !self.expression(field, raw) {
            // Graphics bodies are otherwise opaque until rendering. Reject
            // invalid pen widths here while we have the exact source span.
            if matches!(field.kind, Stroke | Thickness) {
                field.validate(raw).map_err(fail)?;
            }
            return field.canonical(raw).map_err(fail);
        }
        let value = if matches!(field.kind, TrackWidths | TableWidths | AlignmentList)
            && let Some(list) = raw.strip_prefix('[').and_then(|s| s.strip_suffix(']'))
            && crate::source::delimiter(&raw[1..], b']') == Some(list.len())
        {
            // A mixed list can include native keywords or fr units that are
            // not expression identifiers. Bound strings still pass through
            // the same separator checks as complete collection bindings.
            let mut values = Vec::new();
            for item in parts(list, false) {
                if values.len() >= 256 {
                    return Err(fail("expected at most 256 column options".into()));
                }
                let literal = match field.kind {
                    AlignmentList => matches!(item, "left" | "center" | "right" | "decimal"),
                    _ => {
                        matches!(item, "auto" | "fill")
                            || item
                                .strip_suffix("fr")
                                .is_some_and(|n| n.parse::<f64>().is_ok())
                    }
                };
                values.push(if literal {
                    Value::String(item.into())
                } else {
                    self.eval(item, &at)?
                });
            }
            Value::List(values)
        } else {
            self.eval(raw, &at)?
        };
        if let Value::String(text) = &value
            && (text.contains(['"', '\r', '\n', '\0']) || text.ends_with('\\'))
        {
            return Err(fail(
                "expected a single line without embedded quotes".into(),
            ));
        }
        let literal = match (field.kind, &value) {
            (FeatureMap, Value::String(_)) => {
                return Err(fail(
                    "expected a feature record such as {liga: true}".into(),
                ));
            }
            (TrackWidths | TableWidths | AlignmentList | RegionList, Value::String(_)) => {
                return Err(fail("expected a list in square brackets".into()));
            }
            (String | AssetPath | DatasetColumn | MathLabel | StringOrOff, Value::String(text)) => {
                format!("\"{text}\"")
            }
            (
                Enum(_) | Identifier | Dataset | Node | LanguageTag | Label | Reference | StyleList,
                Value::String(text),
            ) => text.clone(),
            (
                Enum(_) | Expression | Number | Integer(..) | Opacity | Coordinate,
                Value::Number(_),
            )
            | (
                Length(..) | Millimetres(..) | Points(..) | Stroke | Coordinate | Thickness,
                Value::Length(..),
            )
            | (BoxWidth | Percentage, Value::Percent(_)) => value.to_string(),
            (Stroke | Thickness, _) => {
                return Err(fail(format!(
                    "requires an absolute length such as 2pt, found {}",
                    value.type_name()
                )));
            }
            (Length(..) | Millimetres(..) | Points(..), _) => {
                return Err(fail(format!(
                    "requires a length such as 12{}, found {}",
                    field.units()[0],
                    value.type_name()
                )));
            }
            _ => crate::options::binding(field, &value)
                .map_err(fail)?
                .ok_or_else(|| fail(format!("does not accept a {} value", value.type_name())))?,
        };
        field.validate(&literal).map_err(fail)?;
        field
            .canonical(&literal)
            .map(|s| Cow::Owned(s.into_owned()))
            .map_err(fail)
    }
}
