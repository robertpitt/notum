//! Apply the appropriate subset of a lexical master to a native command.
use crate::{
    Error, Result, Styles,
    style::{Fields, parts},
};
use std::{collections::BTreeMap, ops::Range};

// Changing a count reverts incompatible inherited widths to equal tracks.
// Explicit widths carry their own count unless both options are set locally.
fn fits(widths: &str, columns: Option<&str>) -> bool {
    columns.is_none_or(|n| n.parse::<usize>().ok() == Some(widths.split(',').count()))
}

// A local field overrides the same physical slot even when the parent
// used the older short spelling.
fn alias(key: &str) -> Option<&str> {
    match key {
        "header" => Some("header_left"),
        "header_left" => Some("header"),
        "footer" => Some("footer_center"),
        "footer_center" => Some("footer"),
        _ => None,
    }
}

pub(super) fn inherit(local: &mut Fields, base: &Fields) {
    let widths = local.contains_key("widths");
    for (key, value) in base {
        if alias(key).is_some_and(|other| local.contains_key(other))
            || (key == "columns" && widths)
            || (key == "widths" && !fits(value, local.get("columns").map(String::as_str)))
            || (matches!(key.as_str(), "width" | "height")
                && local.get("paper").is_some_and(|p| p != "custom"))
        {
            continue;
        }
        local.entry(key.clone()).or_insert_with(|| value.clone());
    }
}

pub(super) fn resolve(
    styles: &Styles,
    name: &str,
    args: &str,
    at: Range<usize>,
) -> Result<Option<String>> {
    if !matches!(name, "page" | "columns" | "pagebreak")
        || (!args.contains("master") && !args.contains("style"))
    {
        return Ok(None);
    }
    let mut master = None;
    let mut explicit = BTreeMap::new();
    let mut values = Vec::new();
    for part in parts(args, false) {
        if let Some((key, value)) = part.split_once(':').filter(|_| !part.starts_with('"')) {
            if key.trim() == "master"
                || (name != "page" && key.trim() == "style" && styles.is_page(value.trim()))
            {
                if master.replace(value.trim()).is_some() {
                    return Err(Error::new(at, "duplicate master"));
                }
                continue;
            }
            explicit.insert(key.trim(), value.trim());
        } else if name == "columns" {
            explicit.insert("columns", part);
        } else {
            explicit.insert("paper", part);
        }
        values.push(part.to_string());
    }
    let Some(id) = master else { return Ok(None) };
    let fields = styles.master(id, at.clone())?;
    if name != "page" && !explicit.contains_key("columns") {
        let count = explicit
            .get("widths")
            .copied()
            .or_else(|| fields.get("widths").map(String::as_str))
            .map(|w| w.split(',').count().to_string())
            .or_else(|| fields.get("columns").cloned());
        match count {
            Some(n) if name == "columns" => values.insert(0, n),
            Some(n) => values.push(format!("columns: {n}")),
            None if name == "columns" => {
                return Err(Error::new(
                    at,
                    "specify a column count or master widths for @columns",
                ));
            }
            None => {}
        }
    }
    for (key, value) in fields {
        let applies = match key.as_str() {
            "paper" | "orientation" | "margin" | "margin_x" | "margin_y" => name != "columns",
            "width" | "height" => {
                name != "columns" && explicit.get("paper").is_none_or(|&size| size == "custom")
            }
            "gap" | "balance" => name != "page",
            "widths" => name != "page" && fits(value, explicit.get("columns").copied()),
            "header" | "footer" => name != "columns",
            key if key.starts_with("header_") || key.starts_with("footer_") => name != "columns",
            _ => false,
        };
        if applies
            && !explicit.contains_key(key.as_str())
            && !alias(key).is_some_and(|other| explicit.contains_key(other))
        {
            if key == "paper" {
                // Style resolution receives a normalised header with paper first.
                values.insert(0, value.clone());
            } else {
                values.push(format!("{key}: {value}"));
            }
        }
    }
    Ok(Some(values.join(", ")))
}
