//! Compile a document's visual defaults once. Declarations are data, never
//! executable blocks. The same argument schemas validate direct and inherited
//! values, including values that will never be used.
mod presets;

use crate::arguments::Arguments;
use crate::{Error, Result, source::body_end, style::Fields};
use notum_schema::{ArgumentSpec, DEFAULT_PAPER, theme_role};
use std::{collections::BTreeMap, ops::Range};

#[derive(Default)]
pub(super) struct Theme {
    roles: BTreeMap<String, Fields>,
    pub(super) paragraph: std::cell::OnceCell<String>,
}

fn target<'a>(path: &'a str, key: &'a str) -> (&'a str, String) {
    match path {
        "graph.node" => ("graph", format!("node_{key}")),
        "graph.edge" => ("graph", format!("edge_{key}")),
        "table.header" => ("table", format!("header_{key}")),
        "table.cell" if key == "padding" => ("table", key.to_owned()),
        "table.cell" => ("table", format!("cell_{key}")),
        _ => (path, key.to_owned()),
    }
}

pub(super) fn property(
    spec: &ArgumentSpec,
    raw: &str,
    env: &mut Arguments<'_>,
    at: &Range<usize>,
) -> Result<String> {
    let fail = |e: String| Error::new(at.clone(), format!("{} {e}", spec.name));
    let value = env.value(spec, raw, at)?;
    spec.validate(&value).map_err(fail)?;
    Ok(value.into_owned())
}

impl Theme {
    pub(super) fn get(&self, role: &str) -> Option<&Fields> {
        self.roles.get(role)
    }

    pub(super) fn read(
        name: &str,
        body: &str,
        env: &mut Arguments<'_>,
        origin: &dyn Fn(&str) -> Range<usize>,
    ) -> Result<Self> {
        if body.len() > 65536 {
            return Err(Error::new(origin(""), "theme exceeds 64 KiB"));
        }
        let mut authored = Self::default();
        authored.block("", body, env, origin)?;
        let Some(preset) = presets::roles(name) else {
            return Ok(authored);
        };
        // Validate the built-in layer independently. Two authored assignments
        // still conflict, and preset offsets never point into the manuscript.
        let mut theme = Self::default();
        theme.block("", preset, env, &|_| origin(""))?;
        for (role, fields) in authored.roles {
            let page = role == "page";
            let base = theme.roles.entry(role).or_default();
            if page && fields.get("paper").is_some_and(|p| p != "custom") {
                base.remove("width");
                base.remove("height");
            }
            for (key, value) in fields {
                crate::style::set_field(base, &key, &value);
            }
        }
        Ok(theme)
    }

    fn block(
        &mut self,
        path: &str,
        mut text: &str,
        env: &mut Arguments<'_>,
        origin: &dyn Fn(&str) -> Range<usize>,
    ) -> Result<()> {
        let role = (!path.is_empty()).then(|| theme_role(path)).flatten();
        while !text.is_empty() {
            text = text.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, ',' | ';'));
            if text.is_empty() {
                break;
            }
            if text.starts_with("//") {
                text = text.split_once('\n').map_or("", |(_, rest)| rest);
                continue;
            }
            let name = crate::source::identifier(text);
            let fail = |message: String| Error::new(origin(name), message);
            if name.is_empty() || name.len() > 64 {
                return Err(fail("expected a theme role or property".into()));
            }
            text = text[name.len()..].trim_start();
            if text.starts_with('{') {
                if path.contains('.') {
                    return Err(fail("themes allow one nested role per selector".into()));
                }
                let child = match (path, name) {
                    ("", "byline") => "author".into(),
                    ("", _) => name.to_owned(),
                    _ => format!("{path}.{name}"),
                };
                if theme_role(&child).is_none() {
                    return Err(fail(format!("unknown theme role {child}")));
                }
                let end =
                    body_end(text, true).ok_or_else(|| fail("unterminated theme role".into()))?;
                self.block(&child, &text[1..end], env, origin)?;
                text = &text[end + 1..];
                continue;
            }
            let Some(after) = text.strip_prefix(':') else {
                return Err(fail(format!(
                    "expected a block or property value after {name}"
                )));
            };
            let raw = notum_syntax::program::fields(after, true)
                .next()
                .unwrap_or("");
            let arg = role
                .and_then(|r| r.option(name))
                .filter(|a| a.is_theme_property())
                .ok_or_else(|| {
                    fail(format!(
                        "unknown visual property {name} for theme role {path}"
                    ))
                })?;
            let value = raw.trim();
            let at = origin(if value.is_empty() { name } else { value });
            let value = property(arg, value, env, &at)?;
            let (role, key) = target(path, name);
            let fields = self.roles.entry(role.into()).or_default();
            if fields.insert(key, value).is_some() {
                return Err(fail(format!("duplicate theme property {path}.{name}")));
            }
            text = &after[raw.len()..];
        }
        Ok(())
    }
}

/// Only synthesize a page if a page role was supplied and expansion (including
/// conditional and component output) did not produce an explicit page.
pub(super) fn insert_page(
    input: crate::Expansion,
    offset: usize,
    at: Range<usize>,
    fields: &Fields,
) -> Result<crate::Expansion> {
    let mut output = crate::Expansion::default();
    output.original_len = input.original_len;
    input.copy_into(0..offset, &mut output)?;
    let paper = fields
        .get("paper")
        .map_or(DEFAULT_PAPER.name, String::as_str);
    let mut header = format!("\n@page({paper}");
    for (key, value) in fields {
        if key != "paper" {
            header.push_str(&format!(", {key}: {value}"));
        }
    }
    header.push_str(")\n");
    output.write(&header, at, false)?;
    input.copy_into(offset..input.text.len(), &mut output)?;
    Ok(output)
}
