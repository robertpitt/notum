//! Geometry of a paginated Notum document. Coordinates are in points (72 per
//! inch), with the origin at the top left and positive y towards the bottom.
//! Multiple fragments, including those on later pages, can share a block id.
#![forbid(unsafe_code)]

use serde_json::Value;
use std::{borrow::Cow, fmt, sync::Arc};
use tiny_skia::Pixmap;

/// Delimit structural operands in a display's plain-text alternative. Both
/// typed placements and cached SVG use MathML child order. Inline selection
/// text and visible glyphs are independent of these markers.
pub fn formula_delimiters(
    name: &str,
    rule: Option<&str>,
) -> (&'static str, &'static str, &'static str) {
    match name {
        // A binomial or stacked pair has no division bar.
        "mfrac" if rule == Some("0") => ("stack(", ", ", ")"),
        "mfrac" => ("(", ")/(", ")"),
        "msqrt" => ("sqrt(", "", ")"),
        "mroot" => ("root(", ", index ", ")"),
        "msub" => ("(", ")_(", ")"),
        "msup" => ("(", ")^(", ")"),
        "msubsup" => ("subsup(", ", ", ")"),
        "munder" => ("under(", ", ", ")"),
        "mover" => ("over(", ", ", ")"),
        "munderover" => ("underover(", ", ", ")"),
        "mtable" => ("[", "; ", "]"),
        "mtr" => ("", ", ", ""),
        _ => ("", "", ""),
    }
}

/// Escape text for double-quoted attributes and text nodes in SVG and HTML.
/// Most labels, identifiers and roles can be emitted without copying.
pub fn escape(text: &str) -> Cow<'_, str> {
    let mut out = String::new();
    let mut start = 0;
    for (i, b) in text.bytes().enumerate() {
        let entity = match b {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            b'"' => "&quot;",
            _ => continue,
        };
        out.push_str(&text[start..i]);
        out.push_str(entity);
        start = i + 1;
    }
    if start == 0 {
        return Cow::Borrowed(text);
    }
    out.push_str(&text[start..]);
    Cow::Owned(out)
}

/// An axis-aligned region in page coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Bounds {
    #[must_use]
    pub fn union(self, other: Self) -> Self {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Self {
            x,
            y,
            width: (self.x + self.width).max(other.x + other.width) - x,
            height: (self.y + self.height).max(other.y + other.height) - y,
        }
    }
}

/// A line, display or image placed by the layout engine. The SVG fragment
/// contains positioned glyphs in local coordinates. Its label is logical text.
pub struct Fragment<'a> {
    pub id: &'a str,
    pub role: &'a str,
    pub text: &'a str,
    pub bounds: Bounds,
    /// One-based column, or zero for a full-width block.
    pub column: usize,
    pub svg: &'a str,
    /// Document-local targets in the order used by the fragment.
    pub links: &'a [String],
}

/// One fixed page. Fragments are stored in reading order, including continuations.
pub struct Page<'a> {
    pub number: usize,
    pub width: f64,
    pub height: f64,
    pub footer: String,
    pub fragments: Vec<Fragment<'a>>,
    pub metadata: Value,
}

/// A placed glyph. Baseline coordinates include shaping offsets.
#[derive(Debug, Clone, Copy)]
pub struct Glyph {
    pub id: u16,
    pub x: f64,
    pub baseline: f64,
}

/// One visual hit area of a logical link. Continuations may share a target.
#[derive(Debug, PartialEq)]
pub struct LinkRegion {
    pub target: String,
    pub bounds: Bounds,
}

/// Format a coordinate exactly as `{value:.DIGITS$}` in an SVG transform.
pub fn fixed<const DIGITS: usize>(value: f64) -> impl fmt::Display {
    fmt::from_fn(move |out| {
        let Some((scaled, _)) = rounded::<DIGITS>(value) else {
            return write!(out, "{value:.DIGITS$}");
        };
        // Emit the whole coordinate in one write. The rounded value fits
        // in 52 bits (16 decimal digits), plus a point and optional sign.
        let mut buf = [b'0'; 18];
        let mut pos = buf.len();
        let mut digits = scaled.abs() as u64;
        if DIGITS != 0 {
            for _ in 0..DIGITS {
                pos -= 1;
                buf[pos] += (digits % 10) as u8;
                digits /= 10;
            }
            pos -= 1;
            buf[pos] = b'.';
        }
        loop {
            pos -= 1;
            buf[pos] += (digits % 10) as u8;
            digits /= 10;
            if digits == 0 {
                break;
            }
        }
        if scaled.is_sign_negative() {
            pos -= 1;
            buf[pos] = b'-';
        }
        out.write_str(std::str::from_utf8(&buf[pos..]).expect("ASCII coordinate"))
    })
}

/// Match the decimal rounding of a fixed-precision SVG coordinate, including
/// ties. This is used only for fields the page writer emits with a precision.
pub fn precision<const DIGITS: usize>(value: f64) -> f64 {
    if let Some((scaled, scale)) = rounded::<DIGITS>(value) {
        return scaled / f64::from(scale);
    }
    format!("{value:.DIGITS$}").parse().unwrap_or(value)
}

fn rounded<const DIGITS: usize>(value: f64) -> Option<(f64, u32)> {
    // Below 2^52 every half-integer is exactly representable. Scaling can
    // land ON a rounding boundary, but cannot jump across it. Let Rust's
    // formatter resolve these ambiguous cases and uncommon precisions.
    if DIGITS <= 6 {
        let scale = 10_u32.pow(DIGITS as u32);
        let scaled = value * f64::from(scale);
        if scaled.abs() < (1_u64 << 52) as f64 && scaled.fract().abs() != 0.5 {
            return Some((scaled.round(), scale));
        }
    }
    None
}

/// A drawing assembled by the same layout operations that create the SVG.
/// Translations use points, except for font-local glyph offsets in a run.
#[derive(Clone, Debug, Default)]
pub struct Drawing(pub Vec<Paint>);

/// A validated PNG shared by every occurrence of the same figure.
/// Larger documents can keep only compressed bytes for infrequent images.
#[derive(Clone, Debug)]
pub struct Png(Arc<PngData>);

#[derive(Debug)]
struct PngData {
    bytes: Vec<u8>,
    dimensions: (u32, u32),
    decoded: Option<Arc<Pixmap>>,
}

impl Png {
    /// The asset loader checks file and dimension limits before decoding.
    /// Charge the document cache once, independently of the number of placements.
    pub fn decode(
        bytes: Vec<u8>,
        remaining: &mut usize,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let pixels = Pixmap::decode_png(&bytes)?;
        let dimensions = (pixels.width(), pixels.height());
        let decoded = remaining.checked_sub(pixels.data().len()).map(|left| {
            *remaining = left;
            Arc::new(pixels)
        });
        Ok(Self(Arc::new(PngData {
            bytes,
            dimensions,
            decoded,
        })))
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0.bytes
    }

    pub fn dimensions(&self) -> (u32, u32) {
        self.0.dimensions
    }

    pub fn cached(&self) -> Option<&Arc<Pixmap>> {
        self.0.decoded.as_ref()
    }

    pub fn pixels(&self) -> Result<Arc<Pixmap>, Box<dyn std::error::Error>> {
        match self.cached() {
            Some(pixmap) => Ok(Arc::clone(pixmap)),
            None => Ok(Arc::new(Pixmap::decode_png(self.bytes())?)),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Paint {
    Translate(f64, f64, Drawing),
    /// Clockwise degrees around the current origin.
    Rotate(f64, Drawing),
    Fill(std::borrow::Cow<'static, str>, Drawing),
    Replacement(String, Drawing),
    Link(String, Drawing),
    Cell {
        heading: bool,
        columns: usize,
        rows: usize,
        content: Drawing,
    },
    Glyphs {
        /// None denotes the document's mathematical face.
        face: Option<usize>,
        scale: f64,
        glyphs: Box<[Glyph]>,
        cluster: Option<String>,
    },
    /// Coordinates are local to the shape. Keeping the origin here preserves
    /// the SVG writer's order of rounding when mapping a rectangle to pixels.
    Rect(Bounds),
    Rule {
        y: f64,
        length: f64,
        weight: f64,
        /// Centre-to-centre distance between round dots, or None for solid rules.
        dot_spacing: Option<f64>,
        color: &'static str,
    },
    Png {
        image: Png,
        bounds: Bounds,
    },
    Vector {
        source: String,
        scale: f64,
    },
}

impl Drawing {
    pub fn one(op: Paint) -> Self {
        Self(vec![op])
    }
    pub fn put(&mut self, x: f64, y: f64, content: Self) {
        if !content.0.is_empty() {
            self.0.push(Paint::Translate(x, y, content))
        }
    }
    fn wrap(self, paint: impl FnOnce(Self) -> Paint) -> Self {
        if self.0.is_empty() {
            self
        } else {
            Self::one(paint(self))
        }
    }
    pub fn fill(self, color: impl Into<std::borrow::Cow<'static, str>>) -> Self {
        self.wrap(|drawing| Paint::Fill(color.into(), drawing))
    }
    pub fn actual(self, text: &str) -> Self {
        self.wrap(|drawing| Paint::Replacement(text.into(), drawing))
    }
    pub fn link(self, target: &str) -> Self {
        self.wrap(|drawing| Paint::Link(target.into(), drawing))
    }
}

/// Fixed physical line or indivisible object. A missing id is page furniture.
/// The optional source span is private to the compiler, never embedded in PDF.
pub struct Placed {
    pub id: Option<String>,
    pub role: String,
    pub language: Option<String>,
    pub label: String,
    pub anchor: bool,
    pub bounds: Bounds,
    pub source: Option<std::ops::Range<usize>>,
    pub ink: Drawing,
}

pub struct FixedPage {
    pub project_fonts: Option<String>,
    pub font: String,
    pub math_font: String,
    pub width: f64,
    pub height: f64,
    pub language: String,
    pub lines: Vec<Placed>,
}

#[cfg(test)]
mod tests {
    use super::{fixed, precision};

    #[test]
    fn rounded_placements_match_svg_including_ties_and_signed_zero() {
        fn check<const D: usize>() {
            let compare = |x: f64| {
                let expected = format!("{x:.D$}");
                assert_eq!(fixed::<D>(x).to_string(), expected, "{x:?}, {D} places");
                assert_eq!(
                    Ok(precision::<D>(x).to_bits()),
                    expected.parse::<f64>().map(f64::to_bits),
                    "{x:?}, {D} places"
                );
            };
            for x in [
                -0.0,
                0.,
                1e-15,
                -1e-15,
                1e24,
                1.2345,
                -123.00001,
                999.99999999,
                -((1_u64 << 52) as f64 - 1.) / 10f64.powi(D as i32),
                f64::MAX,
                f64::INFINITY,
                f64::NEG_INFINITY,
            ] {
                compare(x);
            }
            for n in -1024..=1024 {
                let x = (f64::from(n) + 0.5) / 10f64.powi(D as i32);
                for value in [x.next_down(), x, x.next_up()] {
                    compare(value);
                }
            }
        }
        check::<0>();
        check::<1>();
        check::<2>();
        check::<3>();
        check::<4>();
        check::<5>();
        check::<6>();
        check::<7>();
    }
}
