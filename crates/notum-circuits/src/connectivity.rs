//! A net joins coincident vertices, explicitly wired points and equal names.
//! Crossings alone have no electrical meaning.
use kurbo::{Line, ParamCurveNearest, Point};
use serde::Serialize;
use std::collections::BTreeMap;

const PRECISION: f64 = 1e-6;
const MAX_CHECKS: usize = 1 << 23;

/// Component terminals map to zero-based indices in `Connectivity::nets`.
#[derive(Debug, Serialize)]
pub struct Component {
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub pins: BTreeMap<String, usize>,
}

/// Each net lists its names in lexical order. Components, wires and junctions
/// retain declaration order. Wires and junctions store their net indices.
#[derive(Debug, Serialize)]
pub struct Connectivity {
    pub nets: Vec<Vec<String>>,
    pub components: Vec<Component>,
    pub wires: Vec<usize>,
    pub junctions: Vec<usize>,
}

/// Accumulate one drawing in its original, finite point coordinates.
#[derive(Default)]
pub struct Circuit {
    vertices: BTreeMap<(i64, i64), usize>,
    parent: Vec<usize>,
    names: BTreeMap<String, usize>,
    components: Vec<Component>,
    wires: Vec<usize>,
    segments: Vec<(Line, usize)>,
    junctions: Vec<(Point, usize)>,
}

// Path compression keeps long wire chains cheap. Always link to an earlier
// root so net numbers follow the first encounter of any of their vertices.
fn join(parent: &mut [usize], a: usize, b: usize) {
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let a = root(parent, a);
    let b = root(parent, b);
    parent[a.max(b)] = a.min(b);
}

impl Circuit {
    fn vertex(&mut self, p: Point) -> usize {
        // Rotations and unit conversions can disagree in the last few bits.
        let key = |v: f64| (v / PRECISION).round() as i64;
        *self
            .vertices
            .entry((key(p.x), key(p.y)))
            .or_insert_with(|| {
                let i = self.parent.len();
                self.parent.push(i);
                i
            })
    }

    pub fn wire(&mut self, points: &[Point]) {
        let Some(&first) = points.first() else { return };
        let start = self.vertex(first);
        self.wires.push(start);
        for pair in points.windows(2) {
            let end = self.vertex(pair[1]);
            join(&mut self.parent, start, end);
            self.segments.push((Line::new(pair[0], pair[1]), start));
        }
    }

    pub fn junction(&mut self, p: Point) {
        let i = self.vertex(p);
        self.junctions.push((p, i));
    }

    pub fn net(&mut self, p: Point, name: &str) {
        let i = self.vertex(p);
        if let Some(other) = self.names.insert(name.into(), i) {
            join(&mut self.parent, i, other);
        }
    }

    /// A component never shorts its pins. Ground is an implicit GND label.
    pub fn component(
        &mut self,
        kind: &str,
        name: Option<&str>,
        label: Option<&str>,
        pins: &[(&str, Point)],
    ) {
        let mut terminals = BTreeMap::new();
        for &(pin, p) in pins {
            if kind == "ground" {
                self.net(p, "GND");
            }
            terminals.insert(pin.into(), self.vertex(p));
        }
        self.components.push(Component {
            kind: kind.into(),
            name: name.map(String::from),
            label: label.map(String::from),
            pins: terminals,
        });
    }

    /// Resolve junctions after collecting every wire, regardless of paint order.
    pub fn resolve(mut self) -> Result<Option<Connectivity>, String> {
        if self.parent.is_empty() {
            return Ok(None);
        }
        if self.segments.len().saturating_mul(self.junctions.len()) > MAX_CHECKS {
            return Err(format!(
                "circuit exceeds {MAX_CHECKS} wire segment and junction checks"
            ));
        }
        for (segment, i) in self.segments {
            for &(p, j) in &self.junctions {
                if segment.nearest(p, PRECISION).distance_sq <= PRECISION * PRECISION {
                    join(&mut self.parent, i, j);
                }
            }
        }

        // Every parent precedes its children. Replace parent links with compact
        // net indices in a single forward pass, then remap all terminal uses.
        let mut nets = Vec::new();
        let mut index = self.parent;
        for i in 0..index.len() {
            if index[i] == i {
                index[i] = nets.len();
                nets.push(Vec::new());
            } else {
                index[i] = index[index[i]];
            }
        }
        for (name, i) in self.names {
            nets[index[i]].push(name);
        }
        for component in &mut self.components {
            for pin in component.pins.values_mut() {
                *pin = index[*pin];
            }
        }
        Ok(Some(Connectivity {
            components: self.components,
            nets,
            wires: self.wires.into_iter().map(|i| index[i]).collect(),
            junctions: self.junctions.into_iter().map(|(_, i)| index[i]).collect(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: Point = Point::new(0., 0.);
    const B: Point = Point::new(10., 10.);
    const C: Point = Point::new(0., 10.);
    const D: Point = Point::new(10., 0.);

    #[test]
    fn only_a_junction_connects_wire_interiors() {
        let crossing = |junction| {
            let mut c = Circuit::default();
            c.wire(&[A, B]);
            if let Some(p) = junction {
                c.junction(p);
            }
            c.wire(&[C, D]);
            c.resolve().unwrap().unwrap()
        };
        assert_eq!(crossing(None).wires, [0, 1]);
        let joined = crossing(Some(Point::new(5., 5.)));
        assert_eq!(joined.wires, [0, 0]);
        assert_eq!(joined.junctions, [0]);
        let beyond = crossing(Some(Point::new(20., 20.)));
        assert_eq!(beyond.nets.len(), 3);
        assert_eq!(beyond.junctions, [1]);
    }

    #[test]
    fn transformed_pins_join_vertices_without_shorting_the_component() {
        let mut c = Circuit::default();
        c.component("diode", Some("D1"), Some("bias"), &[("a", A), ("b", B)]);
        c.wire(&[C, Point::new(-1e-11, 0.), D]);
        c.wire(&[B, Point::new(20., 10.)]);
        c.net(D, "IN");
        let resolved = c.resolve().unwrap().unwrap();
        assert_eq!(resolved.wires, [0, 1]);
        assert_eq!(resolved.nets[0], ["IN"]);
        assert_eq!(resolved.components[0].pins["a"], 0);
        assert_eq!(resolved.components[0].pins["b"], 1);
    }

    #[test]
    fn ground_and_repeated_names_merge_remote_aliases() {
        let mut c = Circuit::default();
        c.net(A, "RETURN");
        c.component("ground", None, None, &[("gnd", B)]);
        c.net(C, "RETURN");
        c.component("ground", None, None, &[("gnd", D)]);
        c.wire(&[C, D]);
        let resolved = c.resolve().unwrap().unwrap();
        assert_eq!(resolved.nets, [["GND", "RETURN"]]);
        assert_eq!(resolved.components[0].pins["gnd"], 0);
    }

    #[test]
    fn no_circuit_is_distinct_from_excessive_junction_work() {
        assert!(Circuit::default().resolve().unwrap().is_none());
        let mut c = Circuit::default();
        c.wire(&[A, B].repeat(4097));
        for _ in 0..1024 {
            c.junction(A);
        }
        assert!(c.resolve().unwrap_err().contains("junction"));
    }
}
