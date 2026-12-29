//! Sample mathematical functions as bounded vector paths.
#![forbid(unsafe_code)]
mod expr;
pub use notum_graphics::Graphic;
type Result<T> = std::result::Result<T, String>;
mod sample;
use expr::{Expr, constant};
use kurbo::{Circle, Point, Rect, Shape};
use notum_graphics::{Rgb, fill, polyline, stroke};
use std::collections::BTreeMap;

#[derive(Default)]
struct Args<'a> {
    name: &'a str,
    positional: Vec<&'a str>,
    named: BTreeMap<&'a str, &'a str>,
}
impl<'a> Args<'a> {
    fn parse(input: &mut &'a str) -> Result<Self> {
        let (name, body) = input
            .trim_start()
            .split_once('(')
            .ok_or("expected plot command")?;
        let mut args = Self {
            name: name.trim(),
            ..Default::default()
        };
        let mut start = 0;
        let mut depth = 0;
        let mut quote = None;
        for (i, c) in body.char_indices() {
            if quote.is_some() {
                if quote == Some(c) {
                    quote = None;
                }
                continue;
            }
            match c {
                '"' | '$' => quote = Some(c),
                '(' => depth += 1,
                ')' if depth > 0 => depth -= 1,
                ')' | ',' if depth == 0 => {
                    let arg = body[start..i].trim();
                    if arg.is_empty() || arg.len() > 1024 {
                        return Err("invalid plot argument".into());
                    }
                    if !arg.starts_with(['"', '$'])
                        && let Some((key, val)) = arg.split_once(':')
                    {
                        if args.named.insert(key.trim(), val.trim()).is_some() {
                            return Err(format!("duplicate plot option {key}"));
                        }
                    } else {
                        args.positional.push(arg)
                    }
                    if c == ')' {
                        *input = &body[i + 1..];
                        return Ok(args);
                    }
                    start = i + 1;
                }
                _ => {}
            }
        }
        Err("expected ) after plot command".into())
    }
    fn take(&mut self, key: &str, default: &'a str) -> &'a str {
        self.named.remove(key).unwrap_or(default)
    }
    fn check(&self, n: usize) -> Result<()> {
        if self.positional.len() != n {
            return Err(format!("{} needs {n} positional arguments", self.name));
        }
        if let Some(key) = self.named.keys().next() {
            return Err(format!("unexpected {} option {key}", self.name));
        }
        Ok(())
    }
}
fn range(src: &str) -> Result<(f64, f64)> {
    let (a, b) = notum_schema::plot_interval(src)?;
    let (a, b) = (constant(a)?, constant(b)?);
    if b - a < 1e-9 {
        return Err("expected increasing plot interval of length at least 1e-9".into());
    }
    Ok((a, b))
}
fn color(s: &str) -> Result<Rgb> {
    // Retain the original series palette's slightly brighter gold.
    if s == "gold" {
        return Ok([193, 135, 31]);
    }
    notum_model::Rgb::parse(s)
        .map(|rgb| rgb.0)
        .ok_or_else(|| format!("unknown plot color {s}"))
}
fn length(s: &str) -> Result<f64> {
    notum_units::Unit::Pt
        .read(s)
        .ok_or_else(|| "expected a plot thickness with a unit, such as 1pt".into())
}

struct Axes {
    x: (f64, f64),
    y: (f64, f64),
    rect: Rect,
}
impl Axes {
    fn project(&self, x: f64, y: f64) -> Point {
        let r = self.rect;
        Point::new(
            r.x0 + r.width() * (x - self.x.0) / (self.x.1 - self.x.0),
            r.y1 - r.height() * (y - self.y.0) / (self.y.1 - self.y.0),
        )
    }
    fn draw(&self, g: &mut Graphic, grid: bool, default_theme: bool) {
        let r = self.rect;
        let mut guides = Vec::new();
        for horizontal in [true, false] {
            let (lo, hi) = if horizontal { self.x } else { self.y };
            let count = if horizontal {
                r.width() / 42.
            } else {
                r.height() / 22.
            };
            let raw = (hi - lo) / count.max(2.);
            let unit = 10f64.powf(raw.log10().floor());
            let step = [1., 2., 2.5, 5., 10.]
                .into_iter()
                .map(|m| m * unit)
                .find(|s| *s >= raw)
                .unwrap_or(raw);
            let first = (lo / step).ceil();
            for i in 0..=((hi - lo) / step).ceil() as usize {
                let v = (first + i as f64) * step;
                if v > hi {
                    break;
                }
                let text = if v == 0. {
                    "0".into()
                } else if !(0.001..10000.).contains(&v.abs()) {
                    format!("{v:.1e}")
                } else {
                    format!("{v:.6}")
                        .trim_end_matches('0')
                        .trim_end_matches('.')
                        .into()
                };
                let (a, b) = if horizontal {
                    let x = self.project(v, 0.).x;
                    g.labels.push((text, x.min(g.width - 11.), r.y1 + 10.));
                    (Point::new(x, r.y0), Point::new(x, r.y1))
                } else {
                    let y = self.project(0., v).y;
                    g.labels.push((text, r.x0 - 14., y));
                    (Point::new(r.x0, y), Point::new(r.x1, y))
                };
                if v == 0. {
                    guides.push(polyline([a, b]))
                } else if grid {
                    stroke(
                        &mut g.svg,
                        &polyline([a, b]),
                        if default_theme {
                            [220; 3]
                        } else {
                            [210, 222, 224]
                        },
                        0.45,
                    )
                }
            }
        }
        stroke(
            &mut g.svg,
            &r.to_path(0.01),
            if default_theme {
                [0; 3]
            } else {
                [166, 184, 186]
            },
            if default_theme { 0.4 } else { 0.5 },
        );
        for line in guides {
            stroke(
                &mut g.svg,
                &line,
                if default_theme {
                    [0; 3]
                } else {
                    [85, 103, 112]
                },
                if default_theme { 0.4 } else { 0.75 },
            )
        }
    }
}

/// Project into the actual column width, preserving physical stroke weights.
pub fn render(body: &str, spec: &notum_model::PlotAxes, width: f64) -> Result<Graphic> {
    render_themed(body, spec, width, false)
}

/// Select defaults before sampling. Authored colours and thicknesses always win.
pub fn render_themed(
    mut body: &str,
    spec: &notum_model::PlotAxes,
    width: f64,
    default_theme: bool,
) -> Result<Graphic> {
    let height = spec.height_pt;
    if body.len() > 65536 {
        return Err("plot exceeds 64 KiB".into());
    }
    if !(100.0..=1600.).contains(&width) || !(60.0..=900.).contains(&height) {
        return Err("plot requires width 100–1600 pt and height 60–900 pt".into());
    }
    let axes = Axes {
        x: range(&spec.domain)?,
        y: range(&spec.range)?,
        rect: Rect::new(27., 8., width - 9., height - 18.),
    };
    let mut g = Graphic {
        width,
        height,
        ..Default::default()
    };
    axes.draw(&mut g, spec.grid, default_theme);
    let mut n = 0;
    let mut budget = 65536;
    while !body.trim().is_empty() {
        n += 1;
        if n > 64 {
            return Err("plot exceeds 64 commands".into());
        }
        let mut a = Args::parse(&mut body)?;
        if a.name == "@label" || a.name == "@point" {
            let marker = a.name == "@point";
            let paint = if marker {
                color(a.take("color", if default_theme { "black" } else { "orange" }))?
            } else {
                [0; 3]
            };
            a.check(if marker { 2 } else { 3 })?;
            let p = axes.project(constant(a.positional[0])?, constant(a.positional[1])?);
            if p.x < axes.rect.x0 || p.y < axes.rect.y0 || p.x > axes.rect.x1 || p.y > axes.rect.y1
            {
                return Err("annotation outside plot".into());
            }
            if marker {
                fill(&mut g.svg, &Circle::new(p, 2.6).to_path(0.01), paint);
            } else {
                let label = a.positional[2];
                let text = if label.len() > 2 && label.starts_with('$') && label.ends_with('$') {
                    label
                } else {
                    label
                        .strip_prefix('"')
                        .and_then(|s| s.strip_suffix('"'))
                        .filter(|s| !s.is_empty() && !s.contains('"'))
                        .ok_or("expected quoted label or $formula$")?
                };
                g.labels.push((text.into(), p.x, p.y));
            }
            continue;
        }
        let paint = color(a.take("color", if default_theme { "black" } else { "teal" }))?;
        if a.name == "@area" {
            let baseline = constant(a.take("baseline", "0"))?;
            let (lo, hi) = a
                .named
                .remove("domain")
                .map(range)
                .transpose()?
                .unwrap_or(axes.x);
            a.check(1)?;
            let f = Expr::parse(a.positional[0], "x")?;
            let domain = (lo.max(axes.x.0), hi.min(axes.x.1));
            if domain.0 < domain.1 {
                let region = sample::area(
                    axes.rect,
                    domain,
                    |x| axes.project(x, f.eval(x)),
                    axes.project(0., baseline).y,
                    &mut budget,
                )?;
                if !region.is_empty() {
                    fill(&mut g.svg, &region, paint);
                }
            }
            continue;
        }
        let thickness =
            length(a.take("thickness", if default_theme { "0.4pt" } else { "1.35pt" }))?;
        if !(0.1..=10.).contains(&thickness) {
            return Err("expected plot thickness from 0.1pt to 10pt".into());
        }
        let dashed = match a
            .named
            .remove("dash")
            .unwrap_or_else(|| a.take("style", "solid"))
        {
            "solid" => false,
            "dashed" => true,
            _ => return Err("expected solid or dashed curve".into()),
        };
        if a.name == "@guide" {
            let r = axes.rect;
            let (p, q) = match (a.named.remove("x"), a.named.remove("y")) {
                (Some(x), None) => {
                    let x = constant(x)?;
                    if !(axes.x.0..=axes.x.1).contains(&x) {
                        return Err("guide outside plot".into());
                    }
                    let x = axes.project(x, 0.).x.clamp(r.x0, r.x1);
                    (Point::new(x, r.y1), Point::new(x, r.y0))
                }
                (None, Some(y)) => {
                    let y = constant(y)?;
                    if !(axes.y.0..=axes.y.1).contains(&y) {
                        return Err("guide outside plot".into());
                    }
                    let y = axes.project(0., y).y.clamp(r.y0, r.y1);
                    (Point::new(r.x0, y), Point::new(r.x1, y))
                }
                _ => return Err("@guide requires exactly one of x or y".into()),
            };
            a.check(0)?;
            let line = sample::guide(r, p, q, dashed, &mut budget)?;
            stroke(&mut g.svg, &line, paint, thickness);
            continue;
        }
        let domain = if let Some(raw) = a.named.remove("domain") {
            range(raw)?
        } else if a.name == "@function" {
            axes.x
        } else {
            (0., std::f64::consts::TAU)
        };
        let params = match a.name {
            "@function" | "@polar" => 1,
            "@parametric" => 2,
            _ => return Err(format!("unknown plot command {}", a.name)),
        };
        a.check(params)?;
        let f = Expr::parse(
            a.positional[0],
            if a.name == "@function" { "x" } else { "t" },
        )?;
        let second = a
            .positional
            .get(1)
            .map(|s| Expr::parse(s, "t"))
            .transpose()?;
        let curve = sample::path(
            axes.rect,
            domain,
            |t| {
                let u = f.eval(t);
                if let Some(v) = &second {
                    axes.project(u, v.eval(t))
                } else if a.name == "@polar" {
                    axes.project(u * t.cos(), u * t.sin())
                } else {
                    axes.project(t, u)
                }
            },
            dashed,
            &mut budget,
        )?;
        if !curve.is_empty() {
            stroke(&mut g.svg, &curve, paint, thickness)
        }
    }
    if n == 0 {
        return Err("empty plot".into());
    }
    Ok(g)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn plot(body: &str) -> Result<Graphic> {
        render(
            body,
            &notum_model::PlotAxes {
                domain: "-2..=2".into(),
                range: "-2..=2".into(),
                height_pt: 198.,
                grid: false,
            },
            208.,
        )
    }
    #[test]
    fn plot_intervals_are_closed_for_axes_and_local_domains() {
        assert_eq!(range("-2..=2").unwrap(), (-2., 2.));
        assert!(range("-2..2").unwrap_err().contains("-2..=2"));
        for mark in ["@function(x", "@area(x", "@polar(t", "@parametric(t,t"] {
            let src = format!("{mark}, domain: 0..1)");
            let err = plot(&src).expect_err("bare local domain");
            assert!(err.contains("0..=1"), "{err}");
            plot(&src.replace("0..1", "0..=1")).unwrap();
        }
    }

    #[test]
    fn plot_thickness_needs_an_absolute_length() {
        for bad in ["1", "pi/2", "1em", "0.01pt", "1in"] {
            assert!(plot(&format!("@function(x, thickness: {bad})")).is_err());
        }
        assert_eq!(
            plot("@guide(x: 1, thickness: 4px)").unwrap().svg,
            plot("@guide(x: 1, thickness: 3pt)").unwrap().svg,
        );
    }

    #[test]
    fn all_marks_emit_repeatable_geometry_and_defer_labels() {
        let src = r#"
            @function(sin(x), color: teal, style: dashed, thickness: 1.2pt)
            @parametric(cos(3*t), sin(2*t), domain: 0..=2*pi, color: purple)
            @polar(1+cos(t), color: orange)
            @point(0,1)
            @label(0,1.4,$\frac{1}{2}$)
            @label(0,-1.4,"A & B, <sample>")"#;
        let g = plot(src).unwrap();
        assert_eq!(g.svg, plot(src).unwrap().svg);
        assert_eq!(g.labels.last().unwrap().0, "A & B, <sample>");
        assert!(g.labels.iter().any(|v| v.0 == r"$\frac{1}{2}$"));
        assert!(!g.svg.contains("<sample>"));
        assert!(
            g.svg.contains("#006e6b") && g.svg.contains("#774b91") && g.svg.contains("#cf5529")
        );
        assert!(!g.svg.contains("NaN"));
    }
    #[test]
    fn region_domain_and_guides_use_data_coordinates() {
        let g = plot(
            "@area(1, baseline: -1, domain: -4..=0, color: orange)
                      @guide(x: 2, color: teal)
                      @guide(y: -2, color: blue)",
        )
        .unwrap();
        assert!(g.svg.contains("M27,51"));
        assert!(g.svg.contains("L113,137 L27,137 Z"));
        assert!(g.svg.contains("M199,180 L199,8"));
        assert!(g.svg.contains("M27,180 L199,180"));
        assert_eq!(
            plot("@area(x, domain: 3..=4)").unwrap().svg,
            plot("@area(x, domain: -4..=-3)").unwrap().svg
        );
    }

    #[test]
    fn malformed_or_unbounded_plots_are_diagnostics() {
        for command in [
            "@area(x, baseline: x)",
            "@area(x, domain: 1..=0)",
            "@area(t)",
            "@guide(x: 1, y: 1)",
            "@guide()",
            "@guide(y: 3)",
            "@guide(x: x)",
            "@function(sin())",
            "@function(x, color: #ff0000)",
            "@function(x, color: red, color: teal)",
            "@function(t)",
            "@parametric(x,t)",
            "@polar(t, domain: 1..=1)",
            "@point(999,0)",
            "@label(0,0,bad)",
            "@function(1, style: dotted)",
            "@label(0,0,\"open)",
            "@other(x)",
        ] {
            assert!(plot(command).is_err(), "{command}");
        }
        assert!(plot(&"@point(0,0)".repeat(65)).is_err());
        assert!(plot("@function(sin(1e6*x))").is_err());
    }
}
