//! Compound paths and projected grids. Parse coordinates only, never markup.
use super::{Drawing, Result, color, positive, scalar};
use kurbo::{BezPath, Point, Shape};
use notum_graphics::{fill, polyline, stroke};

pub(super) fn quoted(raw: &str) -> Result<&str> {
    raw.strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .ok_or_else(|| "expected quoted geometry".into())
}

pub(super) fn path(raw: &str) -> Result<BezPath> {
    let mut words = quoted(raw)?.split_ascii_whitespace();
    let mut out = BezPath::new();
    let mut open = false;
    let mut segment = false;
    while let Some(op) = words.next() {
        let mut number = || scalar(words.next().ok_or("expected path coordinate")?);
        let mut point = || -> Result<Point> { Ok(Point::new(number()?, number()?)) };
        match op {
            "M" => {
                out.move_to(point()?);
                open = true;
                continue;
            }
            "L" if open => out.line_to(point()?),
            "Q" if open => out.quad_to(point()?, point()?),
            "C" if open => out.curve_to(point()?, point()?, point()?),
            "Z" if open => {
                out.close_path();
                open = false;
                continue;
            }
            _ => return Err("expected M followed by L, Q, C or Z in drawing path".into()),
        }
        segment = true;
    }
    if !segment {
        return Err("drawing path needs a line or curve".into());
    }
    Ok(out)
}

impl Drawing {
    /// A row-major grid of projected vertices with one colour per face.
    pub(super) fn mesh(&mut self, points: &str, colors: &str, weight: &str) -> Result<()> {
        let width = positive(weight)?;
        if width > 64. {
            return Err("drawing stroke exceeds 64 pt".into());
        }
        let mut palette = quoted(colors)?.split_ascii_whitespace();
        let mut previous = Vec::<Point>::new();
        let mut faces = 0;
        for row in quoted(points)?.split(';') {
            let mut current = Vec::new();
            for pair in row.split_ascii_whitespace() {
                let (x, y) = pair.split_once(',').ok_or("expected mesh vertex x,y")?;
                current.push(Point::new(scalar(x)?, scalar(y)?));
            }
            if current.len() < 2 || (!previous.is_empty() && current.len() != previous.len()) {
                return Err("mesh needs equal rows of at least two vertices".into());
            }
            for (a, b) in previous.windows(2).zip(current.windows(2)) {
                let token = palette.next().ok_or("missing mesh face colour")?;
                let rgb = if token.starts_with('#') {
                    color(&format!(r#""{token}""#))?
                } else {
                    color(token)?
                };
                let mut face = polyline([a[0], a[1], b[1], b[0]]);
                face.close_path();
                self.charge(face.elements().len())?;
                self.extend(face.bounding_box().inflate(width / 2., width / 2.));
                fill(&mut self.svg, &face, rgb);
                stroke(
                    &mut self.svg,
                    &face,
                    rgb.map(|v| (u16::from(v) * 4 / 5) as u8),
                    width,
                );
                faces += 1;
            }
            previous = current;
        }
        if faces == 0 || palette.next().is_some() {
            return Err("mesh needs at least two rows and one colour per face".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{render, render_sized};

    #[test]
    fn compound_paths_only_accept_bounded_absolute_geometry() {
        let p = path(r#""M 0 0 Q 2 3 4 5 C 6 7 8 9 10 11 Z M 0 0 L 1 1""#).unwrap();
        assert_eq!(p.elements().len(), 6);
        for bad in [
            "M 0 0",
            "L 1 1",
            "M 0 0 Q 1 2",
            "M 0 0 L NaN 1",
            "M 0 0 L 20000 1",
            "M 0 0 Z L 2 3",
            "M 0 0 L 1 1 <script>",
        ] {
            assert!(path(&format!("\"{bad}\"")).is_err(), "{bad}");
        }
        assert!(
            render(&format!(
                "@path(\"M 0 0 {}\", color: none, fill: teal)",
                "L 1 2 ".repeat(32768)
            ))
            .is_err()
        );
    }

    #[test]
    fn meshes_require_one_colour_per_face() {
        let grid = "0,0 10,0 20,0;0,10 10,10 20,10";
        let draw =
            |points: &str, colors: &str| render(&format!("@mesh(\"{points}\", \"{colors}\")"));
        let svg = draw(grid, "teal #112233").unwrap().svg;
        assert_eq!(svg.matches("<path").count(), 4);
        for invalid in ["teal", "red red red", "black #zzzzzz"] {
            assert!(draw(grid, invalid).is_err());
        }
        for invalid in [
            "0,0 1,1",
            "0,0;1,1",
            "0,0 1,1;1,1 2,2 3,3",
            "0,0 1,1;1,1 2,NaN",
        ] {
            assert!(draw(invalid, "red").is_err());
        }
    }

    #[test]
    fn rotation_swaps_automatic_label_extents() {
        let body = r##"@label((5,5), "Long annotation", rotate: -90, color: "#123456")"##;
        let d = render_sized(body, true).unwrap();
        assert_eq!(d.label_paint[&0].color, Some([18, 52, 86]));
        assert_eq!(
            d.graphic.height,
            render_sized(&body.replace("-90", "0"), true)
                .unwrap()
                .graphic
                .width
        );
        assert!(d.graphic.height > d.graphic.width);
        assert!(render(&body.replace("-90", "NaN")).is_err());
    }
}

#[test]
fn high_detail_and_references_still_charge_every_copy() {
    use crate::render_detailed;
    let body = format!(
        "@path(\"M 0 0 L 1 1\", name: motif)\n{}",
        "@usepath(motif, dx: 3)\n".repeat(1024)
    );
    assert!(
        render_detailed(&body, true, false)
            .err()
            .unwrap()
            .contains("1024")
    );
    assert!(render_detailed(&body, true, true).is_ok());
    let large = format!(
        "@path(\"M 0 0 {}\", name: m)\n{}",
        "L 1 1 ".repeat(2000),
        "@usepath(m)\n".repeat(32)
    );
    assert!(
        render_detailed(&large, true, true)
            .err()
            .unwrap()
            .contains("65536")
    );
    for invalid in [
        "@usepath(missing)",
        "@path(\"M 0 0 L 1 1\", name: a)\n@path(\"M 1 2 L 2 3\", name: a)",
    ] {
        assert!(render_detailed(invalid, true, true).is_err());
    }
}
