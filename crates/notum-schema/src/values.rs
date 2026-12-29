use super::{ArgumentSpec, ValueType::*};
use notum_units::Unit;

fn number(s: &str) -> Option<f64> {
    s.parse::<f64>().ok().filter(|n| n.is_finite())
}

fn coordinate(raw: &str) -> bool {
    let value = Unit::Pt.read(raw).or_else(|| number(raw));
    value.is_some_and(|x| x.abs() <= 16384.)
}

fn point(raw: &str) -> bool {
    if let Some(pair) = raw.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
        return pair
            .split_once(',')
            .is_some_and(|(x, y)| coordinate(x.trim()) && coordinate(y.trim()));
    }
    if let Some((part, pin)) = raw.split_once('.') {
        return is_drawing_name(part) && is_drawing_name(pin);
    }
    !raw.is_empty() && raw.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn quoted(raw: &str) -> Option<&str> {
    raw.strip_prefix('"')?
        .strip_suffix('"')
        .filter(|s| !s.is_empty() && !s.contains('"'))
}

fn key(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 512
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.:".contains(&b))
}

fn language(tag: &str) -> bool {
    let mut parts = tag.split('-');
    let primary = parts.next().unwrap_or_default();
    tag.len() <= 63
        && (2..=8).contains(&primary.len())
        && primary.bytes().all(|b| b.is_ascii_alphabetic())
        && parts.all(|p| (1..=8).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphanumeric()))
}

pub(crate) fn metadata(name: &str) -> bool {
    matches!(
        name,
        "affiliation"
            | "department"
            | "city"
            | "country"
            | "email"
            | "orcid"
            | "keywords"
            | "short_title"
            | "conference"
            | "date"
            | "location"
            | "doi"
            | "isbn"
    )
}

fn orcid(value: &str) -> bool {
    // ISO 7064 MOD 11-2, with the final symbol X representing 10.
    let bytes = value.as_bytes();
    if bytes.len() != 19 {
        return false;
    }
    let mut rem = 0;
    for (i, &b) in bytes[..18].iter().enumerate() {
        match (i % 5, b) {
            (4, b'-') => continue,
            (4, _) => return false,
            (_, b'0'..=b'9') => rem = ((rem + b - b'0') * 2) % 11,
            _ => return false,
        }
    }
    bytes[18] == b"0123456789X"[usize::from((12 - rem) % 11)]
}

fn validate_metadata(name: &str, raw: &str) -> Result<(), std::string::String> {
    let text = quoted(raw).unwrap_or_default();
    let value = text.trim();
    if value.is_empty() || value.len() > 512 || text.contains(char::is_control) {
        return Err(format!(
            "expected a single-line quoted {name} of 1 to 512 bytes"
        ));
    }
    let valid = match name {
        "email" => {
            !value.contains(char::is_whitespace)
                && value.split_once('@').is_some_and(|(local, domain)| {
                    !local.is_empty() && !domain.is_empty() && !domain.contains('@')
                })
        }
        "orcid" => orcid(value),
        "doi" => {
            !value.contains(char::is_whitespace)
                && value
                    .strip_prefix("10.")
                    .and_then(|s| s.split_once('/'))
                    .is_some_and(|(prefix, suffix)| {
                        !prefix.is_empty()
                            && prefix.bytes().all(|b| b.is_ascii_digit())
                            && !suffix.is_empty()
                    })
        }
        "keywords" => value.split(',').all(|word| !word.trim().is_empty()),
        _ => true,
    };
    if !valid {
        return Err(format!("expected a valid {name}"));
    }
    Ok(())
}

impl ArgumentSpec {
    pub fn choices(&self) -> &'static [&'static str] {
        match self.kind {
            Enum(items) => items,
            Color => crate::PALETTE,
            Ink => crate::visual::INKS,
            _ => &[],
        }
    }

    pub fn units(&self) -> &'static [&'static str] {
        match self.kind {
            Millimetres(..) => &["mm", "cm", "in", "pt", "px"],
            Points(..)
                if matches!(
                    self.name,
                    "size" | "leading" | "space_after" | "space_before" | "inset" | "tag_size"
                ) =>
            {
                &["pt", "mm", "cm", "in", "px", "em"]
            }
            Points(..) | Thickness | Length(..) | Coordinate | Stroke => {
                &["pt", "mm", "cm", "in", "px"]
            }
            Percentage => &["%"],
            BoxWidth => &["%", "fr"],
            _ => &[],
        }
    }

    /// Check one value without resolving files or symbols. Embedded languages
    /// retain their own expression parsers and resource limits.
    pub fn validate(&self, raw: &str) -> Result<(), std::string::String> {
        let canonical = self.canonical(raw.trim())?;
        let raw = canonical.as_ref();
        let expected = match self.kind {
            String if metadata(self.name) => return validate_metadata(self.name, raw),
            Enum(items) => {
                if !items.contains(&raw) {
                    if self.name == "paper" {
                        return Err(
                            "expected a named size such as A4, B5 or Letter, or custom".into()
                        );
                    }
                    return Err(format!("expected one of {}", items.join(", ")));
                }
                return Ok(());
            }
            Integer(min, max) => {
                if raw.parse::<usize>().is_ok_and(|n| (min..=max).contains(&n)) {
                    return Ok(());
                }
                return Err(format!("expected an integer from {min} to {max}"));
            }
            Millimetres(min, max) | Points(min, max) | Length(min, max) => {
                let units = self.units();
                // The parser checks contextual bounds after style resolution.
                if units.contains(&"em")
                    && let Some(n) = raw.strip_suffix("em").and_then(number)
                {
                    if n > 0. || (min == 0 && n == 0.) {
                        return Ok(());
                    }
                    return Err("expected nonnegative em spacing or a positive font size".into());
                }
                let target = if matches!(self.kind, Millimetres(..)) {
                    Unit::Mm
                } else {
                    Unit::Pt
                };
                let value = target.read(raw);
                if value.is_some_and(|v| {
                    v >= f64::from(min) && (max == u16::MAX || v <= f64::from(max))
                }) {
                    return Ok(());
                }
                let unit = units[0];
                return Err(if max == u16::MAX {
                    format!("expected a nonnegative length in {unit}")
                } else {
                    format!(
                        "expected {min}{unit} to {max}{unit} ({})",
                        units.join(" or ")
                    )
                });
            }
            BoxWidth
                if !matches!(raw, "auto" | "fill")
                    && !raw
                        .strip_suffix("fr")
                        .and_then(number)
                        .is_some_and(|n| n > 0.)
                    && !raw
                        .strip_suffix('%')
                        .and_then(number)
                        .is_some_and(|n| n > 0. && n <= 100.) =>
            {
                "a positive fr share, percentage, auto or fill"
            }
            Percentage
                if !raw
                    .strip_suffix('%')
                    .and_then(number)
                    .is_some_and(|n| n > 0. && n <= 100.) =>
            {
                "a percentage above 0% and at most 100%"
            }
            Number if number(raw).is_none() => "a finite number",
            Coordinate if !coordinate(raw) => "a coordinate within 16384pt of zero",
            Point if !point(raw) => {
                "a point name, a terminal such as Q1.base or a pair such as (10, 20)"
            }
            Thickness
                if !Unit::Pt
                    .read(raw)
                    .is_some_and(|pt| (0.1..=10.).contains(&pt)) =>
            {
                "an absolute length from 0.1pt to 10pt, such as 1pt"
            }
            Stroke => return stroke_points(raw).map(|_| ()),
            StyleList if !styles(raw) => "a style name or a list such as [base, lead]",
            Opacity if !number(raw).is_some_and(|n| (0.0..=1.0).contains(&n)) => {
                "an opacity from 0 to 1"
            }
            Color | Ink if self.choices().contains(&raw) => return Ok(()),
            Color | Ink | HexColor
                if !quoted(raw).is_some_and(|v| {
                    v.len() == 7
                        && v.starts_with('#')
                        && v[1..].bytes().all(|b| b.is_ascii_hexdigit())
                }) =>
            {
                "a palette colour or quoted #RRGGBB colour"
            }
            StringOrOff if raw != "off" && quoted(raw).is_none() => "quoted text or off",
            String | DatasetColumn | AssetPath if quoted(raw).is_none() => {
                "a nonempty double-quoted string"
            }
            LanguageTag if !language(quoted(raw).unwrap_or(raw)) => {
                r#"a language tag such as "en" or "zh-Hant""#
            }
            Identifier
                if matches!(self.name, "font" | "math_font" | "counter")
                    && (raw.len() > 64
                        || !raw.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                        || !raw
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))) =>
            {
                return Err("expected a family or counter identifier of up to 64 bytes".into());
            }
            Identifier | Dataset | Node if !key(raw) => {
                "an identifier using letters, digits, _, -, . or :"
            }
            Label | Reference if !key(quoted(raw).unwrap_or(raw)) => {
                r#"a label such as sec:methods or "sec:methods""#
            }
            Label
                if ["bib-", "math-", "f0-", "f1-", "f2-"]
                    .iter()
                    .any(|p| quoted(raw).unwrap_or(raw).starts_with(p)) =>
            {
                "a label without a reserved prefix"
            }
            MathLabel
                if quoted(raw).is_none()
                    && !(raw.starts_with('$') && raw.ends_with('$') && raw.len() > 2) =>
            {
                "quoted text or a dollar-delimited formula"
            }
            Interval => return plot_interval(raw).map(|_| ()),
            _ if raw.is_empty() => "a value",
            _ => return Ok(()),
        };
        Err(format!("expected {expected}"))
    }
}

/// Split a closed plot interval without evaluating its endpoint expressions.
/// Return slices of the original source so expansion can map errors precisely.
pub fn plot_interval(raw: &str) -> Result<(&str, &str), std::string::String> {
    const EXPECTED: &str = "expected a closed plot interval such as -2..=2";
    let (lower, rest) = raw.split_once("..").ok_or(EXPECTED)?;
    let lower = lower.trim();
    let upper = rest.strip_prefix('=').unwrap_or(rest).trim();
    if lower.is_empty()
        || upper.is_empty()
        || upper.contains("..")
        || lower.contains('=')
        || upper.contains('=')
    {
        return Err(EXPECTED.into());
    }
    if !rest.starts_with('=') {
        if raw.len() <= 128 && !raw.contains(char::is_control) {
            return Err(format!(
                "plot intervals include both endpoints, write {lower}..={upper}"
            ));
        }
        return Err(EXPECTED.into());
    }
    Ok((lower, upper))
}

/// Names of drawing components, nets and paths use the same spelling as styles.
pub fn is_drawing_name(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && s.len() <= 64
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

fn styles(raw: &str) -> bool {
    if let Some(inner) = raw.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        inner
            .split(',')
            .enumerate()
            .all(|(i, s)| i < 32 && is_drawing_name(s.trim()))
    } else {
        is_drawing_name(raw)
    }
}

/// Parse a drawing or graph stroke as an absolute length in points.
pub fn stroke_points(raw: &str) -> Result<f64, std::string::String> {
    Unit::Pt
        .read(raw)
        .filter(|pt| *pt > 0. && *pt <= 64.)
        .ok_or_else(|| {
            "expected a positive stroke width up to 64pt with a unit, such as 2pt".into()
        })
}
