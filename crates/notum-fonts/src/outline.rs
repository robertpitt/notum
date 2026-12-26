use std::fmt::Write;
use ttf_parser::OutlineBuilder;

/// An SVG path in unscaled font coordinates, built by ttf-parser.
#[derive(Default)]
pub struct Outline(pub String);

impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.command('M', [x, y]);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.command('L', [x, y]);
    }
    fn quad_to(&mut self, x: f32, y: f32, a: f32, b: f32) {
        self.command('Q', [x, y, a, b]);
    }
    fn curve_to(&mut self, x: f32, y: f32, a: f32, b: f32, c: f32, d: f32) {
        self.command('C', [x, y, a, b, c, d]);
    }
    fn close(&mut self) {
        self.0.push('Z')
    }
}

/// Write a path segment in font units.
impl Outline {
    fn command<const N: usize>(&mut self, mut separator: char, coordinates: [f32; N]) {
        for coordinate in coordinates {
            self.0.push(separator);
            // Bundled outlines mostly use whole font units. Only use integer
            // formatting on an exact round trip, preserving even negative zero.
            let units = coordinate as i16;
            if f32::from(units).to_bits() == coordinate.to_bits() {
                let _ = write!(self.0, "{units}");
            } else {
                let _ = write!(self.0, "{coordinate}");
            }
            separator = ' ';
        }
    }
}

// region:    --- Tests
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_outline_command_preserves_font_units_and_fractions() {
        // -- Setup & Fixtures
        let mut path = Outline::default();

        // -- Exec
        path.move_to(-0., 0.);
        path.line_to(-32768., 32767.);
        path.quad_to(12.5, -5.25, 32768., -32769.);
        path.curve_to(-32., -1., 3., 0.00001, 0., 20.);
        path.close();

        // -- Check
        assert_eq!(
            path.0,
            "M-0 0L-32768 32767Q12.5 -5.25 32768 -32769C-32 -1 3 0.00001 0 20Z"
        );
    }
}
// endregion: --- Tests
