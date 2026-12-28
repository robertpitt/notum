//! Preserve vector paths with ordinary paint and simple transparency.
//! The caller rasterises artwork that needs group compositing.
use crate::Result;
use lopdf::{Dictionary, dictionary};
use resvg::usvg::{BlendMode, FillRule, Group, LineCap, LineJoin, Node, Paint, PaintOrder, Path};
use std::fmt::Write;
use tiny_skia::PathSegment;

pub(super) fn supported(group: &Group) -> bool {
    if group.clip_path().is_some()
        || group.mask().is_some()
        || !group.filters().is_empty()
        || group.blend_mode() != BlendMode::Normal
    {
        return false;
    }
    // Opacity on a group applies once to the composited result. It can
    // only be pushed into the path when there is exactly one paint.
    if group.opacity().get() != 1.
        && !matches!(group.children(), [Node::Path(p)] if p.fill().is_some() != p.stroke().is_some())
    {
        return false;
    }
    group.children().iter().all(|n| match n {
        Node::Group(g) => supported(g),
        Node::Path(p) => {
            p.fill()
                .is_none_or(|f| matches!(f.paint(), Paint::Color(_)))
                && p.stroke().is_none_or(|s| {
                    matches!(s.paint(), Paint::Color(_))
                        && s.linejoin() != LineJoin::MiterClip
                        && s.dasharray().is_none()
                })
                && (p.fill().is_none()
                    || p.stroke().is_none()
                    || p.paint_order() == PaintOrder::FillAndStroke)
        }
        _ => false,
    })
}

fn opacity(p: &Path, alpha: f32, states: &mut Dictionary, out: &mut String) -> Result<()> {
    let fill = p.fill().map_or(1., |f| f.opacity().get() * alpha);
    let stroke = p.stroke().map_or(1., |s| s.opacity().get() * alpha);
    if fill != 1. || stroke != 1. {
        // Keep distinct alpha pairs separate, including nearly opaque values.
        let key = format!("GS{:08X}{:08X}", fill.to_bits(), stroke.to_bits());
        if !states.has(key.as_bytes()) {
            states.set(
                key.as_bytes(),
                dictionary! {
                    "Type" => "ExtGState", "ca" => fill, "CA" => stroke
                },
            );
        }
        writeln!(out, "/{key} gs")?;
    }
    Ok(())
}

pub(super) fn draw(group: &Group, out: &mut String, states: &mut Dictionary) -> Result<()> {
    for n in group.children() {
        if let Node::Group(g) = n {
            draw(g, out, states)?;
            continue;
        }
        let Node::Path(p) = n else {
            return Err("unsupported figure element".into());
        };
        if !p.is_visible() {
            continue;
        }
        let t = p.abs_transform();
        writeln!(
            out,
            "q {:.7} {:.7} {:.7} {:.7} {:.7} {:.7} cm",
            t.sx, t.ky, t.kx, t.sy, t.tx, t.ty
        )?;
        opacity(p, group.opacity().get(), states, out)?;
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
            match stroke.linecap() {
                LineCap::Butt => (),
                LineCap::Round => out.push_str("1 J\n"),
                LineCap::Square => out.push_str("2 J\n"),
            }
            match stroke.linejoin() {
                LineJoin::Miter => writeln!(out, "{} M", stroke.miterlimit().get())?,
                LineJoin::Round => out.push_str("1 j\n"),
                LineJoin::Bevel => out.push_str("2 j\n"),
                LineJoin::MiterClip => return Err("unsupported clipped miter".into()),
            }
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
        out.push_str(match (p.fill().map(|f| f.rule()), p.stroke()) {
            (Some(FillRule::EvenOdd), Some(_)) => "B* Q\n",
            (Some(FillRule::EvenOdd), None) => "f* Q\n",
            (Some(FillRule::NonZero), Some(_)) => "B Q\n",
            (Some(FillRule::NonZero), None) => "f Q\n",
            (None, Some(_)) => "S Q\n",
            _ => "n Q\n",
        });
    }
    Ok(())
}
