use super::{Command, Error, Result};
use crate::source::{delimiter, identifier, is_name, span};
use notum_expr::{Env, Value};

const MAX_ARGUMENTS: usize = 32;

/// The manuscript also reserves the palette shared by all colour fields.
pub(crate) fn declaration_name(src: &str, name: &str) -> Result<()> {
    if notum_schema::PALETTE.contains(&name) {
        return Err(Error::new(
            span(src, name),
            format!("{name} is a reserved palette colour. Choose a different name"),
        ));
    }
    notum_expr::valid_name(name).map_err(|e| Error::new(span(src, name), e.message))
}

fn parameters<'a>(src: &str, input: &'a str) -> Result<Vec<&'a str>> {
    let mut list = Vec::new();
    let mut rest = input;
    if input.trim().is_empty() {
        return Ok(list);
    }
    loop {
        let i = delimiter(rest, b',').unwrap_or(rest.len());
        let part = rest[..i].trim();
        if list.len() >= MAX_ARGUMENTS {
            return Err(Error::new(
                span(src, part),
                format!("expected at most {MAX_ARGUMENTS} arguments"),
            ));
        }
        if part.is_empty() {
            return Err(Error::new(
                span(src, &rest[..i]),
                "empty parameter or argument",
            ));
        }
        list.push(part);
        if i == rest.len() {
            break;
        }
        rest = &rest[i + 1..];
    }
    Ok(list)
}

pub(crate) fn signature<'a>(src: &str, header: &'a str) -> Result<(&'a str, Vec<&'a str>)> {
    let Some((name, args)) = header.strip_suffix(')').and_then(|s| s.split_once('(')) else {
        return Err(Error::new(span(src, header), "expected name(parameters)"));
    };
    let name = name.trim();
    declaration_name(src, name)?;
    let params = parameters(src, args)?;
    for (i, p) in params.iter().enumerate() {
        let (n, ty) = parameter(p);
        if let Some(t) = ty {
            notum_expr::valid_type(t).map_err(|err| Error::new(span(src, t), err.message))?;
        }
        declaration_name(src, n)?;
        if params[..i].iter().any(|prev| parameter(prev).0 == n) {
            return Err(Error::new(span(src, n), "repeated parameter name"));
        }
    }
    Ok((name, params))
}

fn parameter(param: &str) -> (&str, Option<&str>) {
    match param.split_once(':') {
        Some((n, t)) => (n.trim(), Some(t.trim())),
        None => (param, None),
    }
}

/// Match each argument to its declaration before evaluating expressions.
/// Evaluate named values in source order, preserving the caller's byte ranges.
pub(crate) fn component_arguments<'s>(
    src: &str,
    cmd: &Command<'s>,
    params: &[&'s str],
) -> Result<Vec<(&'s str, &'s str)>> {
    let args = parameters(src, cmd.args.unwrap_or_default())?;
    let mut matched = Vec::with_capacity(args.len());
    let mut supplied = [false; MAX_ARGUMENTS];
    let mut named = false;
    let error = |part: &str, message: &str| {
        Error::new(
            span(src, part),
            format!("{message} in call to @{}", cmd.name),
        )
    };
    for (i, arg) in args.into_iter().enumerate() {
        let (index, value) = if let Some(colon) = delimiter(arg, b':') {
            named = true;
            let key = arg[..colon].trim_end();
            let value = arg[colon + 1..].trim_start();
            if !is_name(key) {
                return Err(error(&arg[..=colon], "expected an argument name"));
            }
            let Some(index) = params.iter().position(|p| parameter(p).0 == key) else {
                return Err(error(key, &format!("unknown argument {key}")));
            };
            if supplied[index] {
                return Err(error(key, &format!("duplicate argument {key}")));
            }
            if value.is_empty() {
                return Err(error(arg, &format!("expected a value for {key}")));
            }
            (index, value)
        } else {
            if named {
                return Err(error(
                    arg,
                    "positional arguments must precede named arguments",
                ));
            }
            if i >= params.len() {
                return Err(error(arg, "too many arguments"));
            }
            (i, arg)
        };
        supplied[index] = true;
        matched.push((params[index], value));
    }
    if let Some(index) = supplied[..params.len()].iter().position(|given| !given) {
        let missing = parameter(params[index]).0;
        return Err(error(cmd.name, &format!("missing argument {missing}")));
    }
    Ok(matched)
}

pub(crate) fn expression_error(src: &str, expression: &str, err: notum_expr::Error) -> Error {
    let i = expression.floor_char_boundary(err.offset.min(expression.len()));
    let rest = &expression[i..];
    // Keep the authored spelling of a string key, including any escapes.
    let len = if let Some(text) = rest.strip_prefix('"') {
        let mut chars = text.char_indices();
        let mut end = 1;
        while let Some((at, ch)) = chars.next() {
            if ch == '"' {
                end = at + 2;
                break;
            }
            if ch == '\\' {
                chars.next();
            }
        }
        end
    } else {
        identifier(rest)
            .len()
            .max(rest.chars().next().map_or(0, char::len_utf8))
    };
    Error::new(span(src, &rest[..len]), err.message)
}

pub(crate) fn bind(
    src: &str,
    env: &mut Env,
    param: &str,
    value: Value,
    origin: Option<std::ops::Range<usize>>,
) -> Result<()> {
    let (name, ty) = parameter(param);
    if let Some(t) = ty {
        value
            .check_type(t)
            .map_err(|e| Error::new(span(src, t), e.message))?;
    }
    env.bind_with_origin(name, value, origin)
        .map_err(|e| Error::new(span(src, name), e.message))
}

pub(crate) fn assignment(
    src: &str,
    env: &mut Env,
    kind: &str,
    line: &str,
    work: &mut usize,
) -> Result<()> {
    let Some((left, right)) = line.split_once('=') else {
        return Err(Error::new(span(src, line), "expected = before expression"));
    };
    let left = left.trim();
    let right = right.trim();
    if kind == "let" {
        declaration_name(src, parameter(left).0)?;
        let value = env
            .eval_with_budget(right, work)
            .map_err(|err| expression_error(src, right, err))?;
        bind(src, env, left, value, None)
    } else {
        let (name, params) = signature(src, left)?;
        env.check_binding_name(name)
            .map_err(|e| Error::new(span(src, name), e.message))?;
        env.define(name, &params, right)
            .map_err(|e| expression_error(src, right, e))
    }
}
