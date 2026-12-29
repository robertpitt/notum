//! Scan one directive or native command, keeping borrowed source slices.
use super::{Error, Result};
use crate::source::{body_end, delimiter, raw_body, span};

pub(crate) struct Command<'s> {
    pub raw: &'s str,
    pub name: &'s str,
    pub args: Option<&'s str>,
    pub body: Option<&'s str>,
}

impl<'s> Command<'s> {
    pub fn parse(src: &str, input: &'s str, name: &'s str) -> Result<Self> {
        let mut end = 1 + name.len();
        let fail = |message| Error::new(span(src, &input[..1 + name.len()]), message);
        let mut tail = &input[end..];
        if matches!(name, "let" | "fn") {
            let line = tail.split(['\n', '\r']).next().unwrap();
            return Ok(Self {
                raw: &input[..end + line.len()],
                name,
                args: Some(line.trim()),
                body: None,
            });
        }
        let directive = matches!(name, "for" | "if" | "define");
        let declaration = matches!(name, "style" | "template" | "master");
        let mut args = None;
        if directive {
            let i = delimiter(tail, b'{').ok_or_else(|| fail("expected { after directive"))?;
            args = Some(tail[..i].trim());
            tail = &tail[i..];
        } else if let Some(after) = tail.trim_start().strip_prefix('(') {
            let i = delimiter(after, b')').ok_or_else(|| fail("expected ) after arguments"))?;
            args = Some(&after[..i]);
            tail = &after[i + 1..];
            end = input.len() - tail.len();
        } else if declaration {
            let example = match name {
                "style" => "@style(lead, for: paragraph)",
                "template" => "@template(report, extends: article-v1)",
                _ => "@master(wide)",
            };
            return Err(Error::new(
                span(src, &input[..end]),
                format!("expected parenthesized arguments for @{name}, such as {example}"),
            ));
        }
        let mut body = None;
        let next = tail.trim_start();
        if next.starts_with('{') {
            let raw = raw_body(name);
            let i =
                body_end(next, !raw).ok_or_else(|| fail("expected closing brace } after body"))?;
            body = Some(&next[1..i]);
            end = input.len() - (next.len() - i - 1);
        } else if directive || declaration || name == "else" {
            return Err(fail("expected a braced body"));
        }
        Ok(Self {
            raw: &input[..end],
            name,
            args,
            body,
        })
    }
}
