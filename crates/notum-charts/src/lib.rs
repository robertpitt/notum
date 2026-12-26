//! Chart geometry shared between fixed pages and reflowable HTML.
#![forbid(unsafe_code)]
mod backend;
use backend::{UNIT, Vector, pt};
use notum_csv::{Field, Fields};
use notum_model::{Chart, Dataset, Mark};
use plotters::prelude::*;
use std::{borrow::Cow, path::Path};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub struct Label {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub anchor: f64,
}
pub struct Graphic {
    pub svg: String,
    pub labels: Vec<Label>,
    pub rows: Vec<Vec<String>>,
}
pub fn rows(data: &Dataset, dir: &Path) -> Result<Vec<Vec<String>>> {
    match data {
        Dataset::Csv(name) => read_rows(Fields::csv_bytes(&notum_assets::csv(dir, name)?)),
        Dataset::Inline(body) => read_rows(Fields::pipe(body).map(Ok)),
    }
}

fn read_rows<'a>(
    fields: impl Iterator<Item = std::result::Result<Field<'a>, String>>,
) -> Result<Vec<Vec<String>>> {
    let mut table: Vec<Vec<String>> = Vec::new();
    let mut record = Vec::new();
    for field in fields {
        let field = field?;
        record.push(field.text);
        // Stop at the first extra field, even on a row full of delimiters.
        if !field.end_record && record.len() <= 64 {
            continue;
        }
        if record.len() == 1 && record[0].is_empty() {
            record.clear();
            continue;
        }
        if table
            .first()
            .is_some_and(|header| header.len() != record.len())
        {
            return Err("inconsistent number of fields in chart data".into());
        }
        if record.len() > 64 || table.len() > 4096 {
            return Err("chart exceeds 64 columns or 4096 records".into());
        }
        if record.iter().any(|v| {
            v.is_empty()
                || v.len() > 128
                || v.chars()
                    .any(|c| c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}'))
        }) {
            return Err("expected nonempty chart cells up to 128 bytes".into());
        }
        table.push(record.drain(..).map(Cow::into_owned).collect());
    }
    if table.len() < 2 {
        return Err("chart requires headings and data".into());
    }
    for (i, key) in table[0].iter().enumerate() {
        if table[0][..i].contains(key) {
            return Err(format!("duplicate data field {key}").into());
        }
    }
    Ok(table)
}
fn number(v: &str) -> Result<f64> {
    v.parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && n.abs() <= 1e12 && (*n == 0. || n.abs() >= 1e-9))
        .ok_or_else(|| format!("invalid or out of range chart number {v}").into())
}
fn tick(n: f64) -> String {
    if n != 0. && !(0.001..1e5).contains(&n.abs()) {
        format!("{n:.1e}")
    } else {
        format!("{n:.6}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .into()
    }
}
fn step(span: f64, count: f64) -> f64 {
    let raw = span / count;
    let unit = 10f64.powf(raw.log10().floor());
    [1., 2., 2.5, 5., 10.]
        .into_iter()
        .map(|f| unit * f)
        .find(|&s| s >= raw)
        .unwrap_or(raw)
}
/// Tables belong to one manuscript revision. Only the bounded CSV reader can
/// populate them, so renderers can rely on a header and rectangular data.
#[derive(Default)]
pub struct Tables(std::collections::HashMap<Dataset, Vec<Vec<String>>>);

impl Tables {
    pub fn load(&mut self, data: &Dataset, dir: &Path) -> Result<()> {
        if !self.0.contains_key(data) {
            self.0.insert(data.clone(), rows(data, dir)?);
        }
        Ok(())
    }

    pub fn get(&self, data: &Dataset) -> Result<&[Vec<String>]> {
        self.0
            .get(data)
            .map(Vec::as_slice)
            .ok_or_else(|| "dataset was not prepared".into())
    }

    pub fn render(&self, spec: &Chart, w: f64, h: f64) -> Result<Graphic> {
        render_rows(spec, self.get(&spec.data)?, w, h)
    }
}

fn render_rows(spec: &Chart, table: &[Vec<String>], w: f64, h: f64) -> Result<Graphic> {
    if w < 120. || h < 70. {
        return Err("chart needs at least 120 by 70 points".into());
    }
    let field = |key: &str| {
        table[0]
            .iter()
            .position(|s| s == key)
            .ok_or_else(|| format!("unknown data field {key}"))
    };
    let xi = field(&spec.x)?;
    let data = &table[1..];
    let mut xs = Vec::new();
    for (i, row) in data.iter().enumerate() {
        xs.push(if spec.numeric_x {
            number(&row[xi])?
        } else {
            i as f64
        });
    }
    let (xmin, xmax) = if spec.numeric_x {
        let lo = xs.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        if hi - lo < 1e-9 {
            return Err("linear x needs distinct values at least 1e-9 apart".into());
        }
        (lo, hi)
    } else {
        (-0.5, data.len() as f64 - 0.5)
    };
    let mut totals = vec![0.; data.len()];
    let mut lines = vec![];
    let mut selected = vec![xi];
    let reference = spec.reference.as_ref().map_or(0., |r| r.0);
    let (mut low, mut high) = (reference.min(0.), reference.max(0.));
    for s in &spec.series {
        let col = field(&s.field)?;
        if !selected.contains(&col) {
            selected.push(col);
        }
        let mut points = Vec::new();
        for (i, row) in data.iter().enumerate() {
            let v = number(&row[col])?;
            let mut y = v;
            if s.mark == Mark::Stacked {
                if v < 0. {
                    return Err("stacked values must be nonnegative".into());
                }
                totals[i] += v;
                y = totals[i];
            }
            low = low.min(y);
            high = high.max(y);
            points.push((xs[i], y));
        }
        lines.push(points);
    }
    if high == low {
        high = 1.
    }
    let dy = step(high - low, if h < 110. { 3. } else { 5. });
    let min = (low / dy).floor() as i32;
    let max = (high / dy).ceil() as i32;
    let mut labels = Vec::new();
    let mut svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}">"#);
    let unit = |x: f64| (x * UNIT as f64).round() as i32;
    let root = Vector {
        paths: &mut svg,
        size: (unit(w) as u32, unit(h) as u32),
    }
    .into_drawing_area();
    let mut cursor = 6.;
    let mut top = 6.;
    let ink = RGBColor(73, 92, 98);
    for (i, s) in spec.series.iter().enumerate() {
        if !spec.legend {
            break;
        }
        let [r, g, b] = s.color;
        let len = 22. + s.field.chars().count() as f64 * 5.;
        if len > w {
            return Err("legend label too wide".into());
        }
        if cursor + len > w {
            cursor = 6.;
            top += 13.;
        }
        root.draw(&Rectangle::new(
            [
                (unit(cursor), unit(top)),
                (unit(cursor + 9.), unit(top + 6.)),
            ],
            RGBColor(r, g, b).filled(),
        ))?;
        labels.push(Label {
            text: s.field.clone(),
            x: cursor + 12.,
            y: top + 6.,
            anchor: 0.,
        });
        cursor += len;
        if i + 1 == spec.series.len() {
            top += 15.;
        }
    }
    if let Some((_, name)) = &spec.reference {
        if name.chars().count() as f64 * 5. + 24. > w {
            return Err("reference label too wide".into());
        }
        if cursor + name.chars().count() as f64 * 5. + 18. > w || !spec.legend {
            top += 13.;
            cursor = 6.;
        }
        root.draw(&PathElement::new(
            [
                (unit(cursor), unit(top - 12.)),
                (unit(cursor + 9.), unit(top - 12.)),
            ],
            ink.stroke_width(120),
        ))?;
        labels.push(Label {
            text: name.clone(),
            x: cursor + 12.,
            y: top - 9.,
            anchor: 0.,
        });
    }
    if h - top < 48. {
        return Err("increase chart height for legend".into());
    }
    let left = 10.
        + (min..=max)
            .map(|i| tick(i as f64 * dy).len())
            .max()
            .unwrap_or(1) as f64
            * 5.;
    let mut chart = ChartBuilder::on(&root)
        .margin_left(unit(left))
        .margin_right(unit(18.))
        .margin_top(unit(top))
        .margin_bottom(unit(19.))
        .build_cartesian_2d(xmin..xmax, (min as f64 * dy)..(max as f64 * dy))?;
    for i in min..=max {
        let y = i as f64 * dy;
        let (x0, y0) = chart.plotting_area().map_coordinate(&(xmin, y));
        labels.push(Label {
            text: tick(y),
            x: pt(x0) - 5.,
            y: pt(y0) + 2.6,
            anchor: 1.,
        });
        if spec.grid || i == 0 {
            let stroke = if i == 0 {
                ink.stroke_width(75)
            } else {
                RGBColor(205, 218, 218).stroke_width(45)
            };
            chart.draw_series([PathElement::new([(xmin, y), (xmax, y)], stroke)])?;
        }
    }
    let mut axis_label = |x: f64, text: String| {
        let (u, _) = chart.plotting_area().map_coordinate(&(x, 0.));
        labels.push(Label {
            text,
            x: pt(u),
            y: h - 6.,
            anchor: 0.5,
        });
    };
    if spec.numeric_x {
        let dx = step(xmax - xmin, ((w - left - 18.) / 45.).max(1.));
        let first = (xmin / dx).ceil();
        for i in 0..=((xmax - xmin) / dx).ceil() as usize {
            let x = (first + i as f64) * dx;
            if x <= xmax {
                axis_label(x, tick(x))
            }
        }
    } else {
        let len = data
            .iter()
            .map(|r| r[xi].chars().count())
            .max()
            .unwrap_or(1) as f64
            * 5.
            + 9.;
        let stride = (len * data.len() as f64 / (w - left - 18.)).ceil().max(1.) as usize;
        for i in (0..xs.len()).step_by(stride) {
            axis_label(xs[i], data[i][xi].clone())
        }
    }
    let bars = spec
        .series
        .iter()
        .filter(|s| s.mark == Mark::Bar)
        .count()
        .max(1) as f64;
    let mut bar = 0.;
    for (i, s) in spec.series.iter().enumerate() {
        let points = &lines[i];
        let [r, g, b] = s.color;
        let color = RGBColor(r, g, b);
        let stroke = color.stroke_width(145);
        match s.mark {
            Mark::Stacked | Mark::Bar => {
                let offset = bar * 0.72 / bars - 0.36;
                chart.draw_series(points.iter().enumerate().map(|(j, &(x, y))| {
                    let base = if s.mark == Mark::Stacked && i > 0 {
                        lines[i - 1][j].1
                    } else {
                        0.
                    };
                    Rectangle::new(
                        [(x + offset, base), (x + offset + 0.68 / bars, y)],
                        color.filled(),
                    )
                }))?;
                if s.mark == Mark::Bar {
                    bar += 1.;
                }
            }
            Mark::Step => {
                let mut path = vec![points[0]];
                for p in points.windows(2) {
                    path.extend([(p[1].0, p[0].1), p[1]])
                }
                chart.draw_series(LineSeries::new(path, stroke))?;
            }
            Mark::Area => {
                let tint = |v: u8| 204 + v / 5;
                chart.draw_series(
                    AreaSeries::new(
                        points.iter().copied(),
                        0.,
                        RGBColor(tint(r), tint(g), tint(b)),
                    )
                    .border_style(stroke),
                )?;
            }
            Mark::Lollipop | Mark::Scatter | Mark::Line => {
                if s.mark == Mark::Lollipop {
                    chart.draw_series(
                        points
                            .iter()
                            .map(|&(x, y)| PathElement::new([(x, 0.), (x, y)], stroke)),
                    )?;
                } else if s.mark == Mark::Line {
                    chart.draw_series(LineSeries::new(points.iter().copied(), stroke))?;
                }
                if s.mark != Mark::Line || points.len() <= 48 {
                    chart
                        .draw_series(points.iter().map(|&p| Circle::new(p, 240, color.filled())))?;
                }
            }
        }
    }
    if let Some((y, _)) = spec.reference {
        let d = (xmax - xmin) / ((w - left) / 6.);
        chart.draw_series((0..((xmax - xmin) / d).ceil() as usize).map(|i| {
            let x = xmin + i as f64 * d;
            PathElement::new(
                [(x, y), ((x + d * 0.55).min(xmax), y)],
                ink.stroke_width(95),
            )
        }))?;
    }
    drop(chart);
    drop(root);
    svg.push_str("</svg>");
    Ok(Graphic {
        svg,
        labels,
        // Never publish unrelated CSV columns with the chart.
        rows: table
            .iter()
            .map(|row| selected.iter().map(|&i| row[i].clone()).collect())
            .collect(),
    })
}
