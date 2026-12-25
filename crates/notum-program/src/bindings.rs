use super::{Error, Result};
use crate::source::{delimiter, identifier, is_name, span};
use notum_expr::{Env, Value};

pub(crate) fn parameters<'a>(src: &str, input: &'a str) -> Result<Vec<&'a str>> {
    let mut list = Vec::new();
    let mut rest = input;
    if input.trim().is_empty() {
        return Ok(list);
    }
    loop {
        if list.len() >= 32 {
            return Err(Error::new(
                span(src, input),
                "expected at most 32 arguments",
            ));
        }
        let i = delimiter(rest, b',').unwrap_or(rest.len());
        let part = rest[..i].trim();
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
    if !is_name(name) {
        return Err(Error::new(
            span(src, name),
            "invalid function or component name",
        ));
    }
    let params = parameters(src, args)?;
    for (i, p) in params.iter().enumerate() {
        let (n, ty) = parameter(p);
        if let Some(t) = ty {
            notum_expr::valid_type(t).map_err(|err| Error::new(span(src, t), err.message))?;
        }
        notum_expr::valid_name(n).map_err(|e| Error::new(span(src, n), e.message))?;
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

pub(crate) fn bind(src: &str, env: &mut Env, param: &str, value: Value) -> Result<()> {
    let (name, ty) = parameter(param);
    if let Some(t) = ty {
        value
            .check_type(t)
            .map_err(|e| Error::new(span(src, t), e.message))?;
    }
    env.bind(name, value)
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
        let value = env
            .eval_with_budget(right, work)
            .map_err(|err| expression_error(src, right, err))?;
        bind(src, env, left, value)
    } else {
        let (name, params) = signature(src, left)?;
        env.check_binding_name(name)
            .map_err(|e| Error::new(span(src, name), e.message))?;
        env.define(name, &params, right)
            .map_err(|e| expression_error(src, right, e))
    }
}
