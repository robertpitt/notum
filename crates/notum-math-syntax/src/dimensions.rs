//! Parse finite TeX lengths. Absolute sizes become PDF points (bp). Keep
//! em lengths relative until layout has chosen a script size.
pub(super) fn length(source: &str) -> Result<String, String> {
    scaled(source, 1.)
}

pub(super) fn scaled(source: &str, factor: f64) -> Result<String, String> {
    let source = source.trim();
    let unit = source
        .find(|c: char| c.is_ascii_alphabetic())
        .ok_or("expected a math length unit")?;
    let (number, suffix) = source.split_at(unit);
    let n: f64 = number.trim().parse().map_err(|_| "invalid math length")?;
    let (value, units, bound) = match suffix {
        "em" => (n, "em", 20.),
        "ex" => (n, "ex", 20.),
        "mu" => (n / 18., "em", 20.),
        "pt" => (n, "pt", 200.),
        "bp" => (n, "pt", 200.),
        "in" => (n * 72., "pt", 200.),
        "cm" => (n * 72. / 2.54, "pt", 200.),
        "mm" => (n * 72. / 25.4, "pt", 200.),
        _ => return Err("unsupported math length unit".into()),
    };
    let value = value * factor;
    if !value.is_finite() || value.abs() > bound {
        return Err("math length exceeds 20em or 200pt".into());
    }
    Ok(format!("{value}{units}"))
}
