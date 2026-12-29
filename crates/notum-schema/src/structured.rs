//! Keep list and record values structured through expansion and strict
//! lowering. Compiler and editor use the same validation and normalisation.
use super::{ArgumentSpec, ValueType};
use std::{borrow::Cow, collections::BTreeSet};

fn positive(value: &str) -> Result<f64, String> {
    value
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && *n > 0.)
        .ok_or_else(|| "expected a positive, finite width".into())
}

fn widths(values: &str, table: bool) -> Result<String, String> {
    let mut percent = 0.;
    let mut weights = 0.;
    let mut parts = Vec::new();
    let mut fixed = false;
    let limit = if table { 256 } else { 8 };
    for value in values.split(',').map(str::trim) {
        if parts.len() >= limit {
            return Err(format!("expected at most {limit} widths"));
        }
        let weight = if let Some(p) = value.strip_suffix('%') {
            percent += positive(p)?;
            0.
        } else if let Some(fr) = value.strip_suffix("fr") {
            positive(fr)?
        } else if table && notum_units::Unit::absolute(value).is_some() {
            positive(&value[..value.len() - 2])?;
            fixed = true;
            0.
        } else if matches!(value, "auto" | "fill") {
            1.
        } else {
            return Err(
                "expected a percentage, auto, fill, a positive fr share or a table length".into(),
            );
        };
        weights += weight;
        parts.push((value, weight));
    }
    // With physical lengths only layout knows the remaining measure. Preserve
    // native table auto sizing for these and for unweighted auto columns.
    let native_auto = table && !parts.iter().any(|(v, _)| v.ends_with("fr"));
    if !weights.is_finite()
        || percent > 100. + 1e-8
        || (weights > 0. && percent >= 100.)
        || (!table && weights == 0. && (percent - 100.).abs() > 1e-6)
    {
        return Err("expected widths totalling 100% with space left for flexible tracks".into());
    }

    let mut result = Vec::new();
    for (value, weight) in parts {
        if weight == 0. {
            result.push(value.to_owned());
        } else if fixed && !native_auto {
            result.push(format!("{weight}fr"));
        } else if native_auto {
            result.push("auto".to_owned());
        } else {
            let share = weight / weights * (100. - percent);
            if share <= 0. {
                return Err("expected representable fractional widths".into());
            }
            result.push(format!("{share}%"));
        }
    }
    Ok(result.join(","))
}

fn features(values: &str) -> Result<String, String> {
    let mut tags = BTreeSet::new();
    let mut settings = Vec::new();
    for item in values.split(',') {
        let (tag, raw) = item
            .split_once(':')
            .ok_or("expected tag: value in features")?;
        let tag = tag.trim();
        if tag.len() != 4 || !tag.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err("expected a four-character OpenType tag".into());
        }
        if !tags.insert(tag) {
            return Err(format!("duplicate OpenType feature {tag}"));
        }
        if tags.len() > 32 {
            return Err("expected at most 32 OpenType settings".into());
        }
        let value = match raw.trim() {
            "true" | "on" => 1,
            "false" | "off" => 0,
            n => n
                .parse::<u16>()
                .map_err(|_| "expected a Boolean or integer feature value")?,
        };
        settings.push(format!("{tag}:{value}"));
    }
    Ok(settings.join(","))
}

fn regions(values: &str) -> Result<String, String> {
    let mut rows = Vec::new();
    let mut rest = values.trim();
    let nested = rest.starts_with('[');
    loop {
        let (row, tail) = if nested {
            rest.strip_prefix('[')
                .and_then(|s| s.split_once(']'))
                .ok_or("expected [name, …] for each grid row")?
        } else {
            (rest, "")
        };
        let mut names = Vec::new();
        for name in row.split(',').map(str::trim) {
            if names.len() >= 8
                || name.is_empty()
                || name.len() > 64
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            {
                return Err("expected one to eight region names per row".into());
            }
            names.push(name);
        }
        rows.push(format!("[{}]", names.join(",")));
        if tail.trim().is_empty() {
            break;
        }
        rest = tail
            .trim()
            .strip_prefix(',')
            .ok_or("expected a comma between region rows")?
            .trim();
    }
    Ok(rows.join(","))
}

impl ArgumentSpec {
    /// Convert structured literals and true/false to the native spellings.
    /// Other values are returned unchanged for normal argument validation.
    pub fn canonical<'a>(&self, raw: &'a str) -> Result<Cow<'a, str>, String> {
        use ValueType::{AlignmentList, FeatureMap, RegionList, TableWidths, TrackWidths};
        let raw = if let ValueType::Enum(items) = self.kind
            && let Some(inner) = raw.strip_prefix('"').and_then(|s| s.strip_suffix('"'))
            && items.contains(&inner)
        {
            inner
        } else {
            raw
        };
        if self.choices().contains(&"true") {
            return Ok(Cow::Borrowed(match raw {
                "true" => "on",
                "false" => "off",
                _ => raw,
            }));
        }
        let (open, close, expected) = match self.kind {
            FeatureMap => (
                '{',
                '}',
                "expected a feature record such as {liga: true, kern: 1}",
            ),
            TrackWidths | TableWidths => ('[', ']', "expected a width list such as [40%, 60%]"),
            AlignmentList => (
                '[',
                ']',
                "expected an alignment list such as [left, decimal]",
            ),
            RegionList => (
                '[',
                ']',
                "expected a list of rows such as [[top, top], [a, b]]",
            ),
            _ => return Ok(Cow::Borrowed(raw)),
        };
        if raw.len() > 16384 {
            return Err("expected an option value of at most 16 KiB".into());
        }
        let inner = raw
            .strip_prefix(open)
            .and_then(|s| s.strip_suffix(close))
            .ok_or(expected)?;
        let content = match self.kind {
            FeatureMap => features(inner)?,
            TrackWidths | TableWidths => widths(inner, self.kind == TableWidths)?,
            RegionList => regions(inner)?,
            AlignmentList => {
                let mut result = Vec::new();
                for item in inner.split(',').map(str::trim) {
                    if result.len() >= 256
                        || !matches!(item, "left" | "center" | "right" | "decimal")
                    {
                        return Err(
                            "expected one alignment per column (left, center, decimal or right)"
                                .into(),
                        );
                    }
                    result.push(item);
                }
                result.join(",")
            }
            _ => unreachable!(),
        };
        Ok(Cow::Owned(format!("{open}{content}{close}")))
    }
}
