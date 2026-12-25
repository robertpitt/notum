use std::fmt::Write;
use ttf_parser::OutlineBuilder;

/// An SVG path in unscaled font coordinates, built by ttf-parser.
#[derive(Default)]
pub struct Outline(pub String);

impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        write!(self.0, "M{x} {y}").unwrap()
    }
    fn line_to(&mut self, x: f32, y: f32) {
        write!(self.0, "L{x} {y}").unwrap()
    }
    fn quad_to(&mut self, x: f32, y: f32, a: f32, b: f32) {
        write!(self.0, "Q{x} {y} {a} {b}").unwrap()
    }
    fn curve_to(&mut self, x: f32, y: f32, a: f32, b: f32, c: f32, d: f32) {
        write!(self.0, "C{x} {y} {a} {b} {c} {d}").unwrap()
    }
    fn close(&mut self) {
        self.0.push('Z')
    }
}
