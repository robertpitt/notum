//! Resolve named pins in the same coordinate space as ordinary drawing points.
//! Only electrical commands contribute to the connectivity of a schematic.
use super::*;
use notum_circuits::{Bipole, Device, Symbol, bipole, device, ground};

fn centred(command: &str, args: &mut Args) -> Result<(&'static str, Device)> {
    use Device::*;
    let (variant, kind) = match command {
        "transistor" => match args.opt("type", "npn") {
            "npn" => ("npn", Npn),
            "pnp" => ("pnp", Pnp),
            other => return Err(format!("unknown transistor type {other}")),
        },
        "mosfet" => match args.opt("type", "nmos") {
            "nmos" => ("nmos", Nmos),
            "pmos" => ("pmos", Pmos),
            other => return Err(format!("unknown MOSFET type {other}")),
        },
        "opamp" => ("opamp", OpAmp),
        "gate" => match args.opt("type", "and") {
            "and" => ("and", And),
            "or" => ("or", Or),
            "not" => ("not", Not),
            "nand" => ("nand", Nand),
            "nor" => ("nor", Nor),
            "xor" => ("xor", Xor),
            "xnor" => ("xnor", Xnor),
            other => return Err(format!("unknown gate type {other}")),
        },
        _ => unreachable!(),
    };
    Ok((variant, kind))
}

fn mirror(args: &mut Args) -> Result<bool> {
    match args.opt("mirror", "off") {
        "off" | "false" => Ok(false),
        "on" | "true" => Ok(true),
        _ => Err("expected on or off for mirror".into()),
    }
}

impl Drawing {
    pub(super) fn electrical(&mut self, command: &str, args: &mut Args) -> Result<()> {
        let rgb = color(args.opt("color", self.ink()))?;
        if command == "net" {
            let p = self.point(args.take()?)?;
            let name = args.take()?;
            if !is_drawing_name(name) {
                return Err(format!("invalid net name {name}"));
            }
            self.circuit.net(p, name);
            return self.annotation(args, p, p - Vec2::new(0., 10.), Some(name.into()), rgb);
        }

        let width = self.stroke_width(args, "1")?;
        let (kind, name, center, symbol) = match command {
            "wire" => {
                let mut points = vec![self.point(args.take()?)?, self.point(args.take()?)?];
                while let Some(arg) = args.values.pop() {
                    points.push(self.point(arg)?);
                }
                if points.windows(2).any(|pair| pair[0] == pair[1]) {
                    return Err("wire requires distinct consecutive points".into());
                }
                self.circuit.wire(&points);
                let path = polyline(points);
                self.charge(path.elements().len())?;
                self.extend(path.bounding_box().inflate(width / 2., width / 2.));
                stroke(&mut self.svg, &path, rgb, width);
                return Ok(());
            }
            "junction" => {
                let p = self.point(args.take()?)?;
                self.circuit.junction(p);
                let dot = Circle::new(p, 2. + width / 2.).to_path(0.01);
                self.charge(dot.elements().len())?;
                self.extend(dot.bounding_box());
                fill(&mut self.svg, &dot, rgb);
                return Ok(());
            }
            "ground" => {
                let p = self.point(args.take()?)?;
                (
                    command,
                    None,
                    p,
                    ground(p, scalar(args.opt("rotate", "0"))?),
                )
            }
            "transistor" | "mosfet" | "opamp" | "gate" => {
                let id = args.take()?;
                let p = self.point(args.take()?)?;
                let (kind, variant) = centred(command, args)?;
                let degrees = scalar(args.opt("rotate", "0"))?;
                (
                    kind,
                    Some(id),
                    p,
                    device(variant, p, degrees, mirror(args)?),
                )
            }
            _ => {
                use Bipole::*;
                let a = self.point(args.take()?)?;
                let b = self.point(args.take()?)?;
                let (kind, variant) = match command {
                    "resistor" => (command, Resistor),
                    "capacitor" => (command, Capacitor),
                    "inductor" => (command, Inductor),
                    "battery" => (command, Battery),
                    "voltage" => (command, Voltage),
                    "current" => (command, Current),
                    "diode" => (command, Diode),
                    "led" => (command, Led),
                    "switch" => match args.opt("state", "open") {
                        "open" => ("switch-open", SwitchOpen),
                        "closed" => ("switch-closed", SwitchClosed),
                        other => return Err(format!("unknown switch state {other}")),
                    },
                    _ => return Err(format!("unknown electrical command @{command}")),
                };
                (
                    kind,
                    args.options.remove("name"),
                    a.midpoint(b),
                    bipole(variant, a, b, mirror(args)?)?,
                )
            }
        };

        if let Some(id) = name {
            if !is_drawing_name(id)
                || self.points.contains_key(id)
                || !self.components.insert(id.into())
            {
                return Err(format!("invalid or duplicate component name {id}"));
            }
            for (pin, p) in &symbol.pins {
                self.points.insert(format!("{id}.{pin}"), *p);
            }
        }
        let text = if command == "ground" {
            None
        } else {
            args.options.remove("label").map(label).transpose()?
        };
        self.circuit
            .component(kind, name, text.as_deref(), &symbol.pins);
        if command != "ground" {
            self.annotation(args, center, symbol.label, text, rgb)?;
        }
        self.draw_symbol(symbol, rgb, width)
    }

    fn draw_symbol(&mut self, symbol: Symbol, rgb: Rgb, width: f64) -> Result<()> {
        self.charge(symbol.outline.elements().len() + symbol.solid.elements().len())?;
        self.extend(
            symbol
                .outline
                .bounding_box()
                .inflate(width / 2., width / 2.),
        );
        stroke(&mut self.svg, &symbol.outline, rgb, width);
        if !symbol.solid.is_empty() {
            self.extend(symbol.solid.bounding_box());
            fill(&mut self.svg, &symbol.solid, rgb);
        }
        Ok(())
    }

    // Explicit directions are page-relative. A gap alone keeps the symbol's normal.
    fn annotation(
        &mut self,
        args: &mut Args,
        center: Point,
        anchor: Point,
        text: Option<String>,
        rgb: Rgb,
    ) -> Result<()> {
        let delta = anchor - center;
        let gap = args
            .options
            .remove("gap")
            .map(length)
            .transpose()?
            .unwrap_or(delta.hypot());
        let direction = match args.options.remove("position") {
            None => delta.normalize(),
            Some("above") => Vec2::new(0., -1.),
            Some("below") => Vec2::new(0., 1.),
            Some("left") => Vec2::new(-1., 0.),
            Some("right") => Vec2::new(1., 0.),
            Some(other) => return Err(format!("unknown label position {other}")),
        };
        // A shared style can specify placement for unlabelled components too.
        let Some(text) = text else { return Ok(()) };
        self.label_paint.insert(
            self.labels.len(),
            LabelPaint {
                degrees: 0.,
                color: Some(rgb),
            },
        );
        self.text(center + direction * gap, text, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_follow_transforms_and_work_in_ordinary_point_arguments() {
        let body = r#"@canvas(width: 180, height: 160)
@transistor(Q1, (100,100), mirror: on, rotate: 90)
@resistor((20,80), Q1.base, name: R1, label: $R_B$, color: red)
@wire(Q1.collector, (80,140), (40,140))
@net((40,140), VCC, position: left, gap: 16)
@ground(Q1.emitter)
@label(R1.b, "base")
@label(Q1.collector, "collector")
@label(Q1.emitter, "emitter")"#;
        let d = render_sized(body, true).unwrap();
        let c = d.circuit.unwrap();
        let q = &c.components[0].pins;
        assert_eq!(q["base"], c.components[1].pins["b"]);
        assert_eq!(q["collector"], c.wires[0]);
        assert_eq!(c.nets[q["collector"]], ["VCC"]);
        assert_eq!(c.nets[q["emitter"]], ["GND"]);
        assert_eq!(d.label_paint[&0].color, Some(color("red").unwrap()));
        assert_eq!(
            d.graphic.labels,
            [
                ("$R_B$".into(), 60., 62.),
                ("VCC".into(), 24., 140.),
                ("base".into(), 100., 80.),
                ("collector".into(), 80., 110.),
                ("emitter".into(), 120., 110.),
            ]
        );
        assert!(!d.graphic.svg.contains("VCC"));
        let unlabelled = render("@resistor((0,0),(50,0), position: above, gap: 15pt)").unwrap();
        assert!(unlabelled.labels.is_empty());
    }

    #[test]
    fn electrical_commands_share_drawing_limits_and_report_the_failing_line() {
        for bad in [
            "@gate(U1,(0,0), type: invalid)",
            "@ground(Q1.gate)",
            "@wire(Q1.base, Q1.base)",
            "@resistor((0,0),(0,0))",
            "@switch((0,0),(50,0), state: stuck)",
            "@diode((0,0),(50,0), name: Q1)",
            "@point(Q1,0,0)",
            "@net(Q1.base, bad.name)",
            "@mosfet(M1,(10,10), mirror: maybe)",
            "@junction((10,10), stroke: 65pt)",
            "@voltage((0,0),(60,0), label: unquoted)",
            "@transistor(Q2,(20,20), rotate: NaN)",
        ] {
            let err = render(&format!("@transistor(Q1,(10,10))\n{bad}")).unwrap_err();
            assert!(err.contains("drawing line 2:"), "{bad}: {err}");
        }
        assert!(
            render(&"@net((10,20), A)\n".repeat(257))
                .unwrap_err()
                .contains("256 labels")
        );
        assert!(
            render_sized("@line((0,0),(20,20))", true)
                .unwrap()
                .circuit
                .is_none()
        );
    }
}
