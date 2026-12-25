use super::*;
use notum_model::{Chart, Dataset, Mark, Series};

fn mark(s: &str) -> Result<Mark> {
    Ok(match s {
        "line" => Mark::Line,
        "bar" => Mark::Bar,
        "scatter" => Mark::Scatter,
        "area" => Mark::Area,
        "step" => Mark::Step,
        "lollipop" => Mark::Lollipop,
        "stacked" => Mark::Stacked,
        _ => return Err(format!("unsupported chart type {s}")),
    })
}
const PALETTE: [&str; 6] = ["teal", "orange", "blue", "gold", "purple", "red"];
fn color(s: &str) -> Result<[u8; 3]> {
    // Retain the original series palette's slightly brighter gold.
    if s == "gold" {
        return Ok([193, 135, 31]);
    }
    notum_model::Rgb::parse(s)
        .map(|rgb| rgb.0)
        .ok_or_else(|| format!("unknown series color {s}"))
}
pub(super) fn chart(data: Dataset, args: &mut Args<'_>, mut body: &str) -> Result<Chart> {
    let default = mark(args.take("type", "line"))?;
    let width = quantity(args.take("width", "100%"), "%")? / 100.;
    let height_mm = quantity(args.take("height", "52mm"), "mm")?;
    if !(0.0 < width && width <= 1. && (25.0..=250.).contains(&height_mm)) {
        return Err("invalid chart dimensions".into());
    }
    let mut x = None;
    let mut numeric_x = false;
    let mut series = Vec::new();
    let mut reference = None;
    let switch = |s| match s {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => Err("expected on or off"),
    };
    let grid = switch(args.take("grid", "on"))?;
    let legend = switch(args.take("legend", "on"))?;
    while !body.trim().is_empty() {
        let (cmd, rest) = body
            .trim_start()
            .split_once('(')
            .ok_or("expected chart command")?;
        let (mut a, n) = Args::parse(rest)?;
        body = &rest[n..];
        match cmd.trim() {
            "@x" if x.is_none() => {
                x = Some(quoted(a.required()?)?.into());
                numeric_x = match a.take("scale", "category") {
                    "linear" => true,
                    "category" => false,
                    _ => return Err("expected linear or category scale".into()),
                };
            }
            "@reference" if reference.is_none() => {
                let y = a
                    .take("y", "")
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && v.abs() <= 1e12 && (*v == 0. || v.abs() >= 1e-9))
                    .ok_or("invalid reference y")?;
                reference = Some((y, quoted(a.take("label", ""))?.to_string()));
            }
            c if c.starts_with('@') => {
                let fallback = *PALETTE
                    .get(series.len())
                    .ok_or("maximum six chart series")?;
                let mark = if c == "@series" {
                    default
                } else {
                    mark(&c[1..])?
                };
                series.push(Series {
                    field: quoted(a.required()?)?.into(),
                    mark,
                    color: color(a.take("color", fallback))?,
                });
            }
            _ => return Err("expected @x, @series or @reference".into()),
        }
        a.finish()?;
    }
    // Infer only from local rectangular data. CSV dependencies are opened
    // later, so parsing never needs file access.
    if (x.is_none() || series.is_empty())
        && let Dataset::Inline(rows) = &data
    {
        let mut lines = rows.lines().map(str::trim).filter(|s| !s.is_empty());
        let fields: Vec<_> = lines
            .next()
            .unwrap_or("")
            .split('|')
            .map(str::trim)
            .take(65)
            .collect();
        if !(2..=64).contains(&fields.len()) {
            return Err("chart inference requires 2 to 64 fields".into());
        }
        if x.is_none() {
            if series.iter().any(|s| s.field == fields[0]) {
                return Err("specify @x when the first field is a series".into());
            }
            x = Some(fields[0].to_owned());
        }
        if series.is_empty() {
            let mut numeric = vec![true; fields.len()];
            for row in lines {
                let mut values = row.split('|');
                for column in &mut numeric {
                    *column &= values
                        .next()
                        .ok_or("missing chart value")?
                        .trim()
                        .parse::<f64>()
                        .is_ok_and(f64::is_finite);
                }
                if values.next().is_some() {
                    return Err("extra chart value".into());
                }
            }
            for (field, usable) in fields.into_iter().zip(numeric) {
                if usable && Some(field) != x.as_deref() {
                    let name = *PALETTE
                        .get(series.len())
                        .ok_or("choose up to six series explicitly")?;
                    series.push(Series {
                        field: field.into(),
                        mark: default,
                        color: color(name)?,
                    });
                }
            }
        }
    }
    if series.is_empty() {
        return Err("missing chart series".into());
    }
    if series.iter().any(|s| s.mark == Mark::Stacked)
        && series.iter().any(|s| s.mark != Mark::Stacked)
    {
        return Err("stacked charts require all stacked series".into());
    }
    if numeric_x
        && series
            .iter()
            .any(|s| matches!(s.mark, Mark::Bar | Mark::Stacked))
    {
        return Err("bars require a category axis".into());
    }
    Ok(Chart {
        data,
        x: x.ok_or("missing @x")?,
        series,
        reference,
        grid,
        legend,
        width,
        height_mm,
        numeric_x,
    })
}
