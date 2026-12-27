use kurbo::{Affine, BezPath, Circle, Point, Shape, Vec2};
use notum_graphics::arrowhead;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bipole {
    Resistor,
    Capacitor,
    Inductor,
    Battery,
    Voltage,
    Current,
    SwitchOpen,
    SwitchClosed,
    Diode,
    Led,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    Npn,
    Pnp,
    Nmos,
    Pmos,
    OpAmp,
    And,
    Or,
    Not,
    Nand,
    Nor,
    Xor,
    Xnor,
}

/// Paths and anchors in drawing points. Stroke the outline and fill the
/// solid marks with the same ink. The host typesets an upright label.
#[derive(Debug, Default)]
pub struct Symbol {
    pub outline: BezPath,
    pub solid: BezPath,
    pub pins: Vec<(&'static str, Point)>,
    pub label: Point,
}

fn frame(center: Point, axis: Vec2, mirror: bool) -> Affine {
    let normal = if mirror { -axis } else { axis };
    Affine::new([axis.x, axis.y, -normal.y, normal.x, center.x, center.y])
}

fn placement(center: Point, degrees: f64, mirror: bool) -> Affine {
    let mut axis = Vec2::from_angle((degrees % 360.).to_radians());
    if degrees % 90. == 0. {
        // Keep grid-aligned pins exact at quarter turns.
        axis = axis.round();
    }
    frame(center, axis, mirror)
}

impl Symbol {
    fn place(mut self, transform: Affine) -> Self {
        for (_, pin) in &mut self.pins {
            *pin = transform * *pin;
        }
        self.outline.apply_affine(transform);
        self.solid.apply_affine(transform);
        self.label = transform * self.label;
        self
    }
}

type Pair = (f64, f64);

fn line(path: &mut BezPath, from: Pair, to: Pair) {
    path.move_to(from);
    path.line_to(to);
}

fn circle(path: &mut BezPath, center: Pair, radius: f64) {
    path.extend(Circle::new(center, radius).path_elements(0.01));
}

fn arrow(path: &mut BezPath, from: Pair, tip: Pair, length: f64) {
    path.extend(arrowhead(from.into(), tip.into(), length));
}

// Draw after placement so the signs stay upright at every angle.
fn polarity(path: &mut BezPath, plus: Point, minus: Point, size: f64) {
    let dx = Vec2::new(size, 0.);
    let dy = Vec2::new(0., size);
    for mark in [plus, minus] {
        path.move_to(mark - dx);
        path.line_to(mark + dx);
    }
    path.move_to(plus - dy);
    path.line_to(plus + dy);
}

/// Centre a two-terminal body on a directed segment and extend the leads to
/// its endpoints. Below 30 pt the body shrinks uniformly to leave both leads.
pub fn bipole(kind: Bipole, a: Point, b: Point, mirror: bool) -> Result<Symbol, String> {
    use Bipole::*;
    let length = a.distance(b);
    if !length.is_finite() || length < 1e-8 {
        return Err("component needs two distinct, finite endpoints".into());
    }
    let mut s = Symbol::default();
    let p = &mut s.outline;
    let half_width = match kind {
        Resistor => {
            p.move_to((-12., 0.));
            for x in [-10., -2., 6.] {
                p.line_to((x, -5.));
                p.line_to((x + 4., 5.));
            }
            p.line_to((12., 0.));
            12.
        }
        Capacitor => {
            for x in [-2.5, 2.5] {
                line(p, (x, -9.), (x, 9.));
            }
            2.5
        }
        Inductor => {
            for x in [-12., -6., 0., 6.] {
                // Separate the loops to avoid a sharp join at each reversal.
                p.move_to((x, 0.));
                p.curve_to((x, -7.), (x + 6., -7.), (x + 6., 0.));
            }
            12.
        }
        Battery => {
            for x in [-6., 2.] {
                line(p, (x, -9.), (x, 9.));
                line(p, (x + 4., -5.), (x + 4., 5.));
            }
            6.
        }
        Voltage | Current => {
            circle(p, (0., 0.), 10.);
            if kind == Current {
                line(p, (-6., 0.), (6., 0.));
                arrow(&mut s.solid, (-6., 0.), (6., 0.), 5.);
            }
            10.
        }
        SwitchOpen | SwitchClosed => {
            for x in [-10., 10.] {
                circle(p, (x, 0.), 1.5);
            }
            if kind == SwitchOpen {
                line(p, (-8.8, -0.9), (7., -10.));
            } else {
                line(p, (-8.5, 0.), (8.5, 0.));
            }
            11.5
        }
        Diode | Led => {
            line(p, (-6., -7.), (6., 0.));
            p.line_to((-6., 7.));
            p.close_path();
            line(p, (6., -7.), (6., 7.));
            if kind == Led {
                for x in [-4., 2.] {
                    let tip = (x + 8., -16.);
                    line(p, (x, -8.), tip);
                    arrow(&mut s.solid, (x, -8.), tip, 4.);
                }
            }
            6.
        }
    };
    let center = a.midpoint(b);
    let axis = (b - a) / length;
    let scale = (length / 30.).min(1.);
    let transform = frame(center, axis * scale, mirror);
    p.apply_affine(transform);
    s.solid.apply_affine(transform);
    if kind == Voltage {
        let minus = center + axis * (4.5 * scale);
        let plus = center - axis * (4.5 * scale);
        polarity(p, plus, minus, 2.5 * scale);
    }
    for (end, x) in [(a, -half_width), (b, half_width)] {
        p.move_to(end);
        p.line_to(transform * Point::new(x, 0.));
    }
    s.pins = vec![("a", a), ("b", b)];
    let gap = if kind == Led { 25. } else { 18. };
    s.label = frame(center, axis, mirror) * Point::new(0., -gap - 5. * axis.y.abs());
    Ok(s)
}

/// Place a centred symbol, reflecting in the local horizontal axis before
/// rotating clockwise. Terminal coordinates and artwork share one transform.
pub fn device(kind: Device, center: Point, degrees: f64, mirror: bool) -> Symbol {
    use Device::*;
    let mut s = Symbol::default();
    let p = &mut s.outline;
    match kind {
        Npn | Pnp | Nmos | Pmos => {
            let bipolar = matches!(kind, Npn | Pnp);
            let (input, top, bottom) = if bipolar {
                ("base", "collector", "emitter")
            } else {
                ("gate", "drain", "source")
            };
            s.pins = vec![
                (input, (-20., 0.).into()),
                (top, (10., -20.).into()),
                (bottom, (10., 20.).into()),
            ];
            s.label = (25., 0.).into();
            if bipolar {
                line(p, (-20., 0.), (-5., 0.));
                line(p, (-5., -11.), (-5., 11.));
                for side in [-1., 1.] {
                    line(p, (-5., 4. * side), (10., 13. * side));
                    p.line_to((10., 20. * side));
                }
                if kind == Npn {
                    arrow(&mut s.solid, (-5., 4.), (9., 12.4), 6.);
                } else {
                    arrow(&mut s.solid, (10., 13.), (-4., 4.6), 6.);
                }
            } else {
                // Insulated gate, broken channel and source-tied body.
                line(p, (-20., 0.), (-7., 0.));
                line(p, (-7., -10.), (-7., 10.));
                for y in [-8., 0., 8.] {
                    line(p, (-4., y - 2.5), (-4., y + 2.5));
                    line(p, (-4., y), (10., y));
                }
                line(p, (10., -8.), (10., -20.));
                line(p, (10., 0.), (10., 20.));
                if kind == Nmos {
                    arrow(&mut s.solid, (10., 0.), (-3., 0.), 6.);
                } else {
                    arrow(&mut s.solid, (-4., 0.), (9., 0.), 6.);
                }
            }
        }
        OpAmp => {
            s.pins = vec![
                ("plus", (-30., -10.).into()),
                ("minus", (-30., 10.).into()),
                ("out", (30., 0.).into()),
            ];
            s.label = (0., -28.).into();
            line(p, (-15., -19.), (19., 0.));
            p.line_to((-15., 19.));
            p.close_path();
            for y in [-10., 10.] {
                line(p, (-30., y), (-15., y));
            }
            line(p, (19., 0.), (30., 0.));
        }
        And | Nand | Or | Nor | Xor | Xnor | Not => {
            s.label = (0., -25.).into();
            if kind == Not {
                line(p, (-15., -15.), (15., 0.));
                p.line_to((-15., 15.));
                p.close_path();
                line(p, (-30., 0.), (-15., 0.));
                s.pins.push(("a", (-30., 0.).into()));
            } else {
                let input_x = if matches!(kind, And | Nand) {
                    line(p, (-15., -15.), (0., -15.));
                    p.curve_to((8.28, -15.), (15., -8.28), (15., 0.));
                    p.curve_to((15., 8.28), (8.28, 15.), (0., 15.));
                    p.line_to((-15., 15.));
                    p.close_path();
                    -15.
                } else {
                    p.move_to((-18., -15.));
                    p.quad_to((5., -15.), (15., 0.));
                    p.quad_to((5., 15.), (-18., 15.));
                    p.quad_to((-3.6, 0.), (-18., -15.));
                    p.close_path();
                    if matches!(kind, Xor | Xnor) {
                        p.move_to((-22., 15.));
                        p.quad_to((-7.6, 0.), (-22., -15.));
                    }
                    // The input curve crosses y = ±10 at x = −14.
                    -14.
                };
                for (pin, y) in [("a", -10.), ("b", 10.)] {
                    line(p, (-30., y), (input_x, y));
                    s.pins.push((pin, (-30., y).into()));
                }
            }
            let inverted = matches!(kind, Nand | Nor | Not | Xnor);
            if inverted {
                circle(p, (17.5, 0.), 2.5);
            }
            line(p, (if inverted { 20. } else { 15. }, 0.), (30., 0.));
            s.pins.push(("out", (30., 0.).into()));
        }
    }
    let transform = placement(center, degrees, mirror);
    let mut s = s.place(transform);
    if kind == OpAmp {
        polarity(
            &mut s.outline,
            transform * Point::new(-9.5, -10.),
            transform * Point::new(-9.5, 10.),
            2.5,
        );
    }
    s
}

/// Ground points down at zero degrees. The supplied anchor is the wire end.
pub fn ground(at: Point, degrees: f64) -> Symbol {
    let mut s = Symbol::default();
    line(&mut s.outline, (0., 0.), (0., 8.));
    for (y, width) in [(8., 8.), (11., 5.), (14., 2.)] {
        line(&mut s.outline, (-width, y), (width, y));
    }
    s.pins.push(("gnd", Point::ORIGIN));
    s.label = (0., 24.).into();
    s.place(placement(at, degrees, false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::ParamCurve;

    fn check_leads(s: &Symbol) {
        assert!(s.outline.is_finite() && s.solid.is_finite() && s.label.is_finite());
        for (name, at) in &s.pins {
            assert!(
                s.outline
                    .segments()
                    .any(|seg| seg.start() == *at || seg.end() == *at),
                "missing lead at {name}"
            );
        }
    }

    #[test]
    fn bipoles_keep_the_authored_ends_and_shrink_short_bodies() {
        use Bipole::*;
        let a = Point::new(1., 3.);
        let b = Point::new(3., 5.);
        for kind in [
            Resistor,
            Capacitor,
            Inductor,
            Battery,
            Voltage,
            Current,
            SwitchOpen,
            SwitchClosed,
            Diode,
            Led,
        ] {
            let s = bipole(kind, a, b, true).unwrap();
            assert_eq!(s.pins, [("a", a), ("b", b)]);
            check_leads(&s);
            assert!(s.outline.bounding_box().width() < 4.);
            assert!(s.outline.bounding_box().height() < 4.);
        }
        assert!(bipole(Resistor, a, a, false).is_err());
        assert!(bipole(Resistor, a, Point::new(f64::NAN, 0.), false).is_err());
    }

    #[test]
    fn directed_marks_follow_the_terminals() {
        let a = Point::new(30., 5.);
        let b = Point::new(-30., 5.);
        let s = bipole(Bipole::Current, a, b, false).unwrap();
        let bounds = s.solid.bounding_box();
        assert_eq!((bounds.x0, bounds.x1), (-6., -1.));
        for kind in [Bipole::Current, Bipole::Led] {
            let plain = bipole(kind, b, a, false).unwrap();
            let flipped = bipole(kind, b, a, true).unwrap();
            assert_eq!(flipped.label.y + plain.label.y, 10.);
            assert_eq!(
                flipped.solid.bounding_box().y1 + plain.solid.bounding_box().y0,
                10.
            );
        }
    }

    #[test]
    fn opamp_polarity_marks_stay_upright_at_the_rotated_inputs() {
        let s = device(Device::OpAmp, Point::ORIGIN, 90., false);
        let has_line = |from: Pair, to: Pair| {
            s.outline
                .segments()
                .any(|seg| seg.start() == Point::from(from) && seg.end() == Point::from(to))
        };
        assert!(has_line((-12.5, -9.5), (-7.5, -9.5)));
        assert!(has_line((10., -12.), (10., -7.)));
    }

    #[test]
    fn reflection_precedes_rotation_and_keeps_the_grid_exact() {
        use Device::*;
        let center = Point::new(70., 80.);
        for kind in [
            Npn, Pnp, Nmos, Pmos, OpAmp, And, Or, Not, Nand, Nor, Xor, Xnor,
        ] {
            let s = device(kind, center, 90., true);
            check_leads(&s);
            assert_eq!(s.pins.len(), if kind == Not { 2 } else { 3 });
            let local = device(kind, Point::ORIGIN, 0., false);
            for ((pin, at), (name, original)) in s.pins.iter().zip(local.pins) {
                assert_eq!(*pin, name);
                assert_eq!(*at, center + Vec2::new(original.y, original.x));
            }
        }
        let g = ground(center, -90.);
        check_leads(&g);
        assert_eq!(g.outline.bounding_box().x1, 84.);
    }
}
