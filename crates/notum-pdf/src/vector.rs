//! Preserve ordinary vector artwork as paths. Non-opaque groups need
//! compositing, so the caller uses a bounded raster fallback for those.
use crate::Result;
use resvg::usvg::{Group, Node, Paint};
use std::fmt::Write;
use tiny_skia::PathSegment;

pub(super) fn opaque(group: &Group) -> bool {
    group.opacity().get() == 1.
        && group.children().iter().all(|n| match n {
            Node::Group(g) => opaque(g),
            Node::Path(p) => {
                p.fill().is_none_or(|f| f.opacity().get() == 1.)
                    && p.stroke().is_none_or(|s| s.opacity().get() == 1.)
            }
            _ => false,
        })
}

pub(super) fn draw(group: &Group, out: &mut String) -> Result<()> {
    for n in group.children() {
        if let Node::Group(g) = n {
            draw(g, out)?;
            continue;
        }
        let Node::Path(p) = n else {
            return Err("unsupported figure element".into());
        };
        let t = p.abs_transform();
        writeln!(
            out,
            "q {:.7} {:.7} {:.7} {:.7} {:.7} {:.7} cm",
            t.sx, t.ky, t.kx, t.sy, t.tx, t.ty
        )?;
        for (paint, op) in [
            (p.fill().map(|f| f.paint()), "rg"),
            (p.stroke().map(|s| s.paint()), "RG"),
        ] {
            if let Some(Paint::Color(c)) = paint {
                writeln!(
                    out,
                    "{:.6} {:.6} {:.6} {op}",
                    f64::from(c.red) / 255.,
                    f64::from(c.green) / 255.,
                    f64::from(c.blue) / 255.
                )?;
            }
        }
        if let Some(stroke) = p.stroke() {
            writeln!(out, "{:.6} w", stroke.width().get())?;
        }
        let mut prev = tiny_skia::Point::from_xy(0., 0.);
        for segment in p.data().segments() {
            match segment {
                PathSegment::MoveTo(a) => {
                    writeln!(out, "{:.6} {:.6} m", a.x, a.y)?;
                    prev = a;
                }
                PathSegment::LineTo(a) => {
                    writeln!(out, "{:.6} {:.6} l", a.x, a.y)?;
                    prev = a;
                }
                PathSegment::QuadTo(c, end) => {
                    writeln!(
                        out,
                        "{:.6} {:.6} {:.6} {:.6} {:.6} {:.6} c",
                        (prev.x + 2. * c.x) / 3.,
                        (prev.y + 2. * c.y) / 3.,
                        (end.x + 2. * c.x) / 3.,
                        (end.y + 2. * c.y) / 3.,
                        end.x,
                        end.y
                    )?;
                    prev = end;
                }
                PathSegment::CubicTo(a, b, end) => {
                    writeln!(
                        out,
                        "{:.6} {:.6} {:.6} {:.6} {:.6} {:.6} c",
                        a.x, a.y, b.x, b.y, end.x, end.y
                    )?;
                    prev = end;
                }
                PathSegment::Close => out.push_str("h\n"),
            }
        }
        out.push_str(match (p.fill(), p.stroke()) {
            (Some(_), Some(_)) => "B Q\n",
            (Some(_), None) => "f Q\n",
            (None, Some(_)) => "S Q\n",
            _ => "n Q\n",
        });
    }
    Ok(())
}
