//! Technical drawing commands. All geometry is emitted as paths in
//! points. Text stays separate for the host's shaping and formula engines.
#![forbid(unsafe_code)]
mod circuits;
mod paths;
use kurbo::{Arc, BezPath, Circle, Ellipse, ParamCurve, Point, Rect, Shape, Vec2};
pub use notum_circuits::Connectivity;
pub use notum_graphics::Graphic;
use notum_graphics::{Rgb, arrowhead, fill, polyline, stroke};
use notum_schema::is_drawing_name;
use notum_units::Unit;
use std::collections::{BTreeMap, BTreeSet};
type Result<T> = std::result::Result<T, String>;

fn scalar(value: &str) -> Result<f64> {
    value
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && v.abs() <= 16384.)
        .ok_or_else(|| format!("invalid drawing number {value}"))
}

fn length(s: &str) -> Result<f64> {
    let x = match Unit::Pt.read(s) {
        Some(x) => x,
        None => scalar(s)?,
    };
    if x.abs() > 16384. {
        return Err("drawing length exceeds 16384 pt".into());
    }
    Ok(x)
}

fn positive(s: &str) -> Result<f64> {
    let n = length(s)?;
    if n <= 0. {
        return Err("expected positive drawing length".into());
    }
    Ok(n)
}

fn color(raw: &str) -> Result<Rgb> {
    notum_model::Rgb::parse(raw)
        .map(|rgb| rgb.0)
        .ok_or_else(|| format!("unknown drawing color {raw}"))
}

fn label(s: &str) -> Result<String> {
    if s.len() > 512 {
        return Err("drawing label exceeds 512 bytes".into());
    }
    if let Some(t) = s.strip_prefix('"').and_then(|v| v.strip_suffix('"'))
        && !t.trim().is_empty()
        && !t.contains('"')
    {
        return Ok(t.into());
    }
    if let Some(t) = s.strip_prefix('$').and_then(|v| v.strip_suffix('$'))
        && !t.trim().is_empty()
        && !t.contains('$')
    {
        return Ok(s.into());
    }
    Err("expected a quoted label or $formula$".into())
}

#[derive(Default)]
struct Args<'a> {
    values: Vec<&'a str>,
    options: BTreeMap<&'a str, &'a str>,
}
impl<'a> Args<'a> {
    // Quoted text, maths and coordinate pairs may all contain commas.
    fn parse(line: &'a str) -> Result<(&'a str, Self)> {
        let (name, body) = line
            .strip_prefix('@')
            .and_then(|s| s.strip_suffix(')'))
            .and_then(|s| s.split_once('('))
            .ok_or("expected @command(...)")?;
        let mut args = Self::default();
        let (mut quote, mut pair, mut start) = (None, false, 0);
        for (i, c) in body.char_indices().chain([(body.len(), ',')]) {
            if let Some(end) = quote {
                if c == end {
                    quote = None;
                }
            } else {
                match c {
                    '$' | '"' => quote = Some(c),
                    '(' if !pair => pair = true,
                    ')' if pair => pair = false,
                    '(' | ')' => return Err("unbalanced coordinate pair".into()),
                    ',' if !pair => {
                        let arg = body[start..i].trim();
                        if arg.is_empty() {
                            return Err("missing drawing argument".into());
                        }
                        if let Some((k, v)) =
                            arg.split_once(':').filter(|_| !arg.starts_with(['"', '$']))
                        {
                            if args.options.insert(k.trim(), v.trim()).is_some() {
                                return Err(format!("duplicate option {k}"));
                            }
                        } else {
                            args.values.push(arg)
                        }
                        start = i + 1;
                    }
                    _ => {}
                }
            }
        }
        if pair || quote.is_some() {
            return Err("unclosed drawing argument".into());
        }
        args.values.reverse();
        Ok((name.trim(), args))
    }
    fn take(&mut self) -> Result<&'a str> {
        self.values
            .pop()
            .ok_or_else(|| "missing drawing argument".into())
    }
    fn opt(&mut self, key: &str, default: &'a str) -> &'a str {
        self.options.remove(key).unwrap_or(default)
    }
    fn finish(self) -> Result<()> {
        if let Some(k) = self.values.last().or_else(|| self.options.keys().next()) {
            return Err(format!("unexpected drawing argument {k}"));
        }
        Ok(())
    }
}

/// Additional paint for a text or formula label, around its centre.
#[derive(Clone, Copy, Default, Debug)]
pub struct LabelPaint {
    pub color: Option<Rgb>,
    pub degrees: f64,
}

#[derive(Default)]
struct Drawing {
    high_detail: bool,
    paths: BTreeMap<String, BezPath>,
    default_theme: bool,
    canvas: Option<(f64, f64)>,
    bounds: Option<Rect>,
    points: BTreeMap<String, Point>,
    components: BTreeSet<String>,
    circuit: notum_circuits::Circuit,
    svg: String,
    labels: Vec<(String, f64, f64)>,
    label_sizes: BTreeMap<usize, f64>,
    label_paint: BTreeMap<usize, LabelPaint>,
    segments: usize,
}
impl Drawing {
    fn ink(&self) -> &'static str {
        if self.default_theme { "black" } else { "ink" }
    }
    fn point(&self, s: &str) -> Result<Point> {
        if let Some(pair) = s.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
            let (x, y) = pair.split_once(',').ok_or("expected (x, y)")?;
            return Ok(Point::new(length(x.trim())?, length(y.trim())?));
        }
        self.points.get(s).copied().ok_or_else(|| {
            if s.contains('.') {
                format!("unknown terminal {s}")
            } else {
                format!("unknown point {s}")
            }
        })
    }
    fn extend(&mut self, r: Rect) {
        self.bounds = Some(self.bounds.map_or(r, |b| b.union(r)));
    }
    fn text(&mut self, p: Point, text: String, size: Option<f64>) -> Result<()> {
        if self.labels.len() >= 256 {
            return Err("maximum 256 labels per drawing".into());
        }
        let default = if self.default_theme { 10. } else { 8.5 };
        let scale = if let Some(pt) = size {
            self.label_sizes.insert(self.labels.len(), pt);
            pt / default
        } else {
            1.
        };
        let half = text.chars().count() as f64 * 3. * scale;
        let height = 8. * scale;
        let angle = self
            .label_paint
            .get(&self.labels.len())
            .map_or(0., |p| p.degrees.to_radians());
        let (sin, cos) = angle.sin_cos();
        let dx = half * cos.abs() + height * sin.abs();
        let dy = half * sin.abs() + height * cos.abs();
        self.extend(Rect::new(p.x - dx, p.y - dy, p.x + dx, p.y + dy));
        self.labels.push((text, p.x, p.y));
        Ok(())
    }
    fn charge(&mut self, count: usize) -> Result<()> {
        self.segments += count;
        let max = if self.high_detail { 65536 } else { 32768 };
        if self.segments > max {
            return Err(format!("drawing exceeds {max} path elements"));
        }
        Ok(())
    }
    fn stroke_width(&self, args: &mut Args, weight: f64) -> Result<f64> {
        match args.options.remove("stroke") {
            Some(raw) => notum_schema::stroke_points(raw),
            None if self.default_theme => Ok(0.4),
            None => Ok(weight),
        }
    }
    fn paint(
        &mut self,
        path: BezPath,
        args: &mut Args,
        base: &'static str,
        arrows: &'static str,
        weight: f64,
    ) -> Result<()> {
        let base = if base == "ink" { self.ink() } else { base };
        let ink = args.opt("color", base);
        let width = self.stroke_width(args, weight)?;
        self.extend(path.bounding_box().inflate(width / 2., width / 2.));
        let bg = args.opt("fill", "none");
        if bg != "none" {
            fill(&mut self.svg, &path, color(bg)?);
        }
        if ink == "none" {
            self.charge(path.elements().len())?;
            if bg == "none" {
                return Err("invisible shape".into());
            }
            return Ok(());
        }
        let rgb = color(ink)?;
        let style = args
            .options
            .remove("dash")
            .unwrap_or_else(|| args.opt("style", "solid"));
        let pattern: &[f64] = match style {
            "solid" => &[],
            "dashed" => &[5., 3.],
            "dotted" => &[1., 2.5],
            _ => return Err(format!("unknown drawing style {style}")),
        };
        let dashed;
        let line = if pattern.is_empty() {
            &path
        } else {
            dashed = kurbo::dash(path.iter(), 0., pattern)
                .take(32769)
                .collect::<BezPath>();
            &dashed
        };
        self.charge(line.elements().len())?;
        stroke(&mut self.svg, line, rgb, width);
        let heads = args.opt("arrows", arrows);
        if !matches!(heads, "both" | "start" | "end" | "none") {
            return Err(format!("unknown arrow placement {heads}"));
        }
        let mut head = |from, tip| {
            let p = arrowhead(from, tip, (4. + width * 1.8).min(20.));
            self.extend(p.bounding_box());
            fill(&mut self.svg, &p, rgb);
        };
        if matches!(heads, "start" | "both")
            && let Some(seg) = path.segments().next()
        {
            head(seg.eval(0.001), seg.start())
        }
        if matches!(heads, "end" | "both")
            && let Some(seg) = path.segments().last()
        {
            head(seg.eval(0.999), seg.end())
        }
        Ok(())
    }
    fn command(&mut self, line: &str) -> Result<()> {
        let (name, mut a) = Args::parse(line)?;
        let opacity = if matches!(name, "canvas" | "label" | "point" | "net") {
            1.
        } else {
            scalar(a.opt("opacity", "1"))?
        };
        if !(0.0..=1.).contains(&opacity) {
            return Err("expected opacity from 0 to 1".into());
        }
        if opacity < 1. {
            self.svg.push_str(&format!(r#"<g opacity="{opacity}">"#));
        }
        match name {
            "wire" | "junction" | "net" | "ground" | "resistor" | "capacitor" | "inductor"
            | "battery" | "voltage" | "current" | "switch" | "diode" | "led" | "transistor"
            | "mosfet" | "opamp" | "gate" => self.electrical(name, &mut a)?,
            "path" => {
                let path = paths::path(a.take()?)?;
                if let Some(key) = a.options.remove("name")
                    && (!is_drawing_name(key)
                        || self.paths.insert(key.into(), path.clone()).is_some())
                {
                    return Err(format!("invalid or duplicate path {key}"));
                }
                self.paint(path, &mut a, "ink", "none", 1.)?;
            }
            "usepath" => {
                let key = a.take()?;
                let path = self
                    .paths
                    .get(key)
                    .ok_or_else(|| format!("unknown path {key}"))?;
                let path = kurbo::Affine::translate((
                    length(a.opt("dx", "0"))?,
                    length(a.opt("dy", "0"))?,
                )) * path;
                self.paint(path, &mut a, "ink", "none", 1.)?;
            }
            "mesh" => {
                let width = self.stroke_width(&mut a, 0.4)?;
                self.mesh(a.take()?, a.take()?, width)?;
            }
            "canvas" => {
                if self.canvas.is_some() {
                    return Err("duplicate @canvas".into());
                }
                self.canvas = Some((
                    positive(a.opt("width", ""))?,
                    positive(a.opt("height", ""))?,
                ));
            }
            "point" => {
                let id = a.take()?;
                if !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                    || self.points.contains_key(id)
                    || self.components.contains(id)
                {
                    return Err(format!("invalid or duplicate point {id}"));
                }
                let p = Point::new(length(a.take()?)?, length(a.take()?)?);
                self.points.insert(id.into(), p);
            }
            "label" => {
                let p = self.point(a.take()?)?;
                let text = label(a.take()?)?;
                let gap = length(a.opt("gap", "10"))?;
                let offset = match a.opt("position", "center") {
                    "center" => Vec2::ZERO,
                    "above" => Vec2::new(0., -gap),
                    "below" => Vec2::new(0., gap),
                    "left" => Vec2::new(-gap, 0.),
                    "right" => Vec2::new(gap, 0.),
                    v => return Err(format!("unknown label position {v}")),
                };
                let size = a
                    .options
                    .remove("size")
                    .map(|raw| {
                        let base = if self.default_theme { 10. } else { 8.5 };
                        let pt =
                            Unit::text_points(raw, base).ok_or("label size requires a length")?;
                        if !(6.0..=64.).contains(&pt) {
                            return Err("label size must be 6–64 pt".to_string());
                        }
                        Ok(pt)
                    })
                    .transpose()?;
                let degrees = scalar(a.opt("rotate", "0"))?;
                let color = a.options.remove("color").map(color).transpose()?;
                if degrees != 0. || color.is_some() {
                    self.label_paint
                        .insert(self.labels.len(), LabelPaint { degrees, color });
                }
                self.text(p + offset, text, size)?;
            }
            "dimension" => {
                let p = self.point(a.take()?)?;
                let q = self.point(a.take()?)?;
                let offset = length(a.opt("offset", "14"))?;
                let d = q - p;
                if d.hypot() < 0.001 {
                    return Err("dimension endpoints must differ".into());
                }
                let normal = Vec2::new(-d.y, d.x).normalize();
                let v = normal * offset;
                let tip = v + normal * (offset.signum() * 3.);
                let rgb = color(
                    a.options
                        .get("color")
                        .copied()
                        .unwrap_or_else(|| self.ink()),
                )?;
                for x in [p, q] {
                    let extension = polyline([x, x + tip]);
                    self.extend(extension.bounding_box());
                    stroke(&mut self.svg, &extension, rgb, 0.5);
                }
                let text = match a.options.remove("label") {
                    Some(s) => label(s)?,
                    None => format!("{:.1} pt", d.hypot()),
                };
                // Keep a horizontal label clear of a vertical measurement line.
                let gap = 8. + normal.x.abs() * (text.chars().count() as f64 * 2.6 - 4.).max(0.);
                self.text(
                    p.lerp(q, 0.5) + v + normal * (offset.signum() * gap),
                    text,
                    None,
                )?;
                self.paint(polyline([p + v, q + v]), &mut a, "ink", "both", 0.7)?;
            }
            "grid" => {
                let r = Rect::from_points(self.point(a.take()?)?, self.point(a.take()?)?);
                let step = positive(a.opt("step", "10"))?;
                if (r.width() + r.height()) / step > 512. {
                    return Err("grid exceeds 512 divisions".into());
                }
                let mut path = BezPath::new();
                for i in 0..=(r.width() / step).floor() as usize {
                    let x = r.x0 + i as f64 * step;
                    path.move_to((x, r.y0));
                    path.line_to((x, r.y1));
                }
                for i in 0..=(r.height() / step).floor() as usize {
                    let y = r.y0 + i as f64 * step;
                    path.move_to((r.x0, y));
                    path.line_to((r.x1, y));
                }
                self.paint(path, &mut a, "light-gray", "none", 0.5)?;
            }
            _ => {
                let p = self.point(a.take()?)?;
                let mut path = BezPath::new();
                match name {
                    "line" | "arrow" => path = polyline([p, self.point(a.take()?)?]),
                    "polyline" | "polygon" => {
                        path.move_to(p);
                        path.line_to(self.point(a.take()?)?);
                        if name == "polygon" {
                            path.line_to(self.point(a.take()?)?);
                        }
                        while let Some(s) = a.values.pop() {
                            path.line_to(self.point(s)?)
                        }
                        if name == "polygon" {
                            path.close_path()
                        }
                    }
                    "rect" => {
                        let r = Rect::from_points(p, self.point(a.take()?)?);
                        let radius = length(a.opt("radius", "0"))?;
                        if radius < 0. {
                            return Err("expected nonnegative corner radius".into());
                        }
                        path = r.to_rounded_rect(radius).to_path(0.01);
                    }
                    "dot" | "circle" => {
                        let r = if name == "dot" {
                            let ink = a
                                .options
                                .get("color")
                                .copied()
                                .unwrap_or_else(|| self.ink());
                            a.options.entry("fill").or_insert(ink);
                            positive(a.opt("radius", "2"))?
                        } else {
                            positive(a.take()?)?
                        };
                        path = Circle::new(p, r).to_path(0.01);
                    }
                    "ellipse" => {
                        let radii = (positive(a.take()?)?, positive(a.take()?)?);
                        path = Ellipse::new(p, radii, scalar(a.opt("rotate", "0"))?.to_radians())
                            .to_path(0.01);
                    }
                    "arc" => {
                        let radius = positive(a.take()?)?;
                        let start = scalar(a.take()?)?;
                        let sweep = scalar(a.take()?)? - start;
                        if sweep.abs() > 360. || sweep == 0. {
                            return Err("expected arc spanning up to one turn".into());
                        }
                        path = Arc::new(
                            p,
                            (radius, radius),
                            start.to_radians(),
                            sweep.to_radians(),
                            0.,
                        )
                        .to_path(0.01);
                    }
                    "bezier" => {
                        path.move_to(p);
                        path.curve_to(
                            self.point(a.take()?)?,
                            self.point(a.take()?)?,
                            self.point(a.take()?)?,
                        );
                    }
                    "quadratic" => {
                        path.move_to(p);
                        path.quad_to(self.point(a.take()?)?, self.point(a.take()?)?);
                    }
                    _ => return Err(format!("unknown drawing command @{name}")),
                }
                self.paint(
                    path,
                    &mut a,
                    "ink",
                    if name == "arrow" { "end" } else { "none" },
                    1.,
                )?;
            }
        }
        if opacity < 1. {
            self.svg.push_str("</g>");
        }
        a.finish()
    }
}

pub fn render(body: &str) -> Result<Graphic> {
    render_themed(body, false)
}

/// Select the manuscript's unstyled stroke and ink without changing coordinates.
pub fn render_themed(body: &str, default_theme: bool) -> Result<Graphic> {
    Ok(render_sized(body, default_theme)?.graphic)
}

/// Geometry and explicit font sizes in drawing points, keyed by label index.
pub struct SizedDrawing {
    pub graphic: Graphic,
    pub label_paint: BTreeMap<usize, LabelPaint>,
    pub label_sizes: BTreeMap<usize, f64>,
    /// Resolved terminals and net indices, local to this drawing.
    pub circuit: Option<Connectivity>,
}

/// Preserve label overrides for hosts that typeset the text and maths.
pub fn render_sized(body: &str, default_theme: bool) -> Result<SizedDrawing> {
    render_detailed(body, default_theme, false)
}

/// High detail raises only the per-drawing command and path budgets.
pub fn render_detailed(body: &str, default_theme: bool, high_detail: bool) -> Result<SizedDrawing> {
    let mut d = Drawing {
        high_detail,
        default_theme,
        ..Drawing::default()
    };
    if body.len() > 262144 {
        return Err("drawing exceeds 256 KiB".into());
    }
    let mut count = 0;
    for (i, line) in body.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        count += 1;
        let limit = if high_detail { 4096 } else { 1024 };
        if count > limit {
            return Err(format!("maximum {limit} drawing commands"));
        }
        d.command(line)
            .map_err(|e| format!("drawing line {}: {e}", i + 1))?;
        if d.svg.len() > 1 << 20 {
            return Err("drawing exceeds 1 MiB of vector geometry".into());
        }
    }
    let r = d.bounds.ok_or("empty drawing")?.inflate(3., 3.);
    let (width, height) = if let Some(size) = d.canvas {
        if d.labels
            .iter()
            .any(|(_, x, y)| *x < 0. || *y < 0. || *x > size.0 || *y > size.1)
        {
            return Err("label center outside drawing canvas".into());
        }
        size
    } else {
        if r.width() > 16384. || r.height() > 16384. {
            return Err("drawing bounds exceed 16384 pt".into());
        }
        for (_, x, y) in &mut d.labels {
            *x -= r.x0;
            *y -= r.y0;
        }
        d.svg = format!(
            r#"<g transform="translate({} {})">{}</g>"#,
            -r.x0, -r.y0, d.svg
        );
        (r.width(), r.height())
    };
    Ok(SizedDrawing {
        circuit: d.circuit.resolve()?,
        label_paint: d.label_paint,
        label_sizes: d.label_sizes,
        graphic: Graphic {
            width,
            height,
            svg: d.svg,
            labels: d.labels,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_paint_and_authored_overrides_keep_geometry() {
        let body = "@canvas(width: 100, height: 50)\n@line((0,0), (75,20))";
        let graphic = render_themed(body, true).unwrap();
        assert!(
            graphic
                .svg
                .contains(r##"stroke-width="0.4" stroke-linejoin="round" stroke="#000000""##)
        );
        let explicit = render_themed(
            &body.replace(
                "20))",
                "20), stroke: 2pt, opacity: 0.5, color: \"#123456\")",
            ),
            true,
        )
        .unwrap();
        assert_eq!(
            (graphic.width, graphic.height),
            (explicit.width, explicit.height)
        );
        for needle in ["opacity=\"0.5\"", "stroke-width=\"2\"", "#123456"] {
            assert!(explicit.svg.contains(needle), "{needle}");
        }
        let dash = "@line((0,0), (75,20), dash: dashed)";
        assert_eq!(
            render(dash).unwrap().svg,
            render(&dash.replace("dash:", "style:")).unwrap().svg
        );
        for option in [
            "opacity: 1.1",
            "opacity: NaN",
            "dash: bad",
            "color: \"#00\"",
        ] {
            assert!(render(&format!("@line((0,0), (75,20), {option})")).is_err());
        }
    }
    #[test]
    fn explicit_label_sizes_follow_dimensions_and_expand_automatic_bounds() {
        let body = r#"@dimension((0,0),(10,0))
@label((5,5), $x_i$, size: 24pt)"#;
        let drawing = render_sized(body, true).unwrap();
        assert_eq!(drawing.label_sizes, BTreeMap::from([(1, 24.)]));
        assert!(
            drawing.graphic.width
                > render_themed(&body.replace("24pt", "10pt"), true)
                    .unwrap()
                    .width
        );
        for size in ["32px", "2.4em"] {
            let converted = render_sized(&body.replace("24pt", size), true).unwrap();
            assert_eq!(converted.label_sizes, drawing.label_sizes);
        }
        for bad in ["5pt", "65pt", "NaNpt", "30mm", "12"] {
            assert!(render(&body.replace("24pt", bad)).is_err());
        }
    }

    #[test]
    fn labels_stay_out_of_paths_and_share_normalization() {
        let graphic = render(
            r#"@point(A, -20, -3)
@point(B, 20, -3)
@arrow(A, B, color: orange)
@label(A, "Start: x, y <tag>")
@label(B, $x_i$, position: above)"#,
        )
        .unwrap();
        assert_eq!(graphic.labels[0].0, "Start: x, y <tag>");
        assert!(!graphic.svg.contains("tag") && !graphic.svg.contains("x_i"));
        assert_eq!(graphic.labels[1].1 - graphic.labels[0].1, 40.);
        assert_eq!(graphic.labels[1].2 - graphic.labels[0].2, -10.);
        assert_eq!(graphic.svg.matches("<path").count(), 2);
        for (_, x, y) in graphic.labels {
            assert!(x > 0. && x < graphic.width && y > 0. && y < graphic.height)
        }
    }
    #[test]
    fn signed_dimension_offsets_and_units() {
        let g = render(
            r#"@canvas(width: 50.8mm, height: 25.4mm)
@point(A, 20pt, 20pt)
@point(B, 120pt, 20pt)
@dimension(A, B, offset: 10)
@dimension(A, (20, 40), offset: -25, label: "height")"#,
        )
        .unwrap();
        assert!((g.width - 144.).abs() < 0.001 && (g.height - 72.).abs() < 0.001);
        assert_eq!(g.labels[0], ("100.0 pt".into(), 70., 38.));
        assert_eq!(g.labels[1], ("height".into(), 64.6, 30.));
    }

    #[test]
    fn curves_and_dashes_are_reproducible_path_geometry() {
        let src = r#"@grid((0, 0), (120, 60), step: 12)
@rect((0, 0), (120, 60), radius: 6, color: none, fill: light-blue)
@line((10, 15), (100, 15), style: dotted)
@arc((50, 20), 16, 0, 180, style: dashed, arrows: both)
@ellipse((30, 20), 15, 10, rotate: 30)
@circle((30, 20), 6, color: red)
@dot((30, 20))
@bezier((0, 0), (10, 20), (30, 20), (40, 0))
@quadratic((0, 0), (10, 20), (40, 0))
@polyline((0, 0), (10, 20), (40, 0))
@polygon((0, 0), (10, 20), (40, 0), fill: light-teal)"#;
        let g = render(src).unwrap();
        assert_eq!(g.svg, render(src).unwrap().svg);
        assert!(g.svg.contains('C') && g.svg.contains('Q') && !g.svg.contains("dasharray"));
        assert!(!g.svg.contains("NaN"));
    }

    #[test]
    fn bounded_and_strict() {
        for bad in [
            "@grid((0,0),(100,100), step: 0.0001)",
            "@point(A,0,1)\n@point(A,2,3)",
            "@line((1,2),Missing)",
            "@circle((5,6),NaN)",
            "@arc((0,0),1,10,9000)",
            "@circle((5,6),0)",
            "@dot((5,6), color: red, color: teal)",
            "@line((1,2),(3,4),style: scribble)",
            "@line((1,2),(3,4),stroke: 1in)",
            "@line((1,2),(3,4),stroke: 2)",
            r#"@mesh("0,0 1,0;0,1 1,1","teal",stroke: 1)"#,
            "@junction((10,10), stroke: 1)",
            "@dimension((1,2),(1,2))",
            "@polygon((1,2),(3,4))",
            "@label((1,2), $x)",
            "@label((1,2), <script>)",
            "@label((1,2), \"Hi\", wrong: value)",
            "@circle((1,2), 4, color: url(bad))",
        ] {
            assert!(render(bad).is_err(), "{bad}");
        }
    }
}
