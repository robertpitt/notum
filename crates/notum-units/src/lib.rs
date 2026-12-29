//! Lengths in manuscript commands. Font-relative sizes need a text context.
#![forbid(unsafe_code)]

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Pt,
    Mm,
    Cm,
    In,
    Px,
    Em,
}

impl Unit {
    pub fn from_suffix(suffix: &str) -> Option<Self> {
        match suffix {
            "pt" => Some(Self::Pt),
            "mm" => Some(Self::Mm),
            "cm" => Some(Self::Cm),
            "in" => Some(Self::In),
            "px" => Some(Self::Px),
            "em" => Some(Self::Em),
            _ => None,
        }
    }

    pub fn suffix(self) -> &'static str {
        match self {
            Self::Pt => "pt",
            Self::Mm => "mm",
            Self::Cm => "cm",
            Self::In => "in",
            Self::Px => "px",
            Self::Em => "em",
        }
    }

    fn per_inch(self) -> Option<f64> {
        Some(match self {
            Self::Pt => 72.,
            Self::Mm => 25.4,
            Self::Cm => 2.54,
            Self::In => 1.,
            Self::Px => 96.,
            Self::Em => return None,
        })
    }

    /// Preserve the caller's unit unless an absolute conversion is requested.
    pub fn convert(self, value: f64, target: Self) -> Option<f64> {
        let n = if self == target {
            value
        } else if (self, target) == (Self::Mm, Self::Pt) {
            // Keep the original order of operations for fixed-page geometry.
            value * 72. / 25.4
        } else {
            value * (target.per_inch()? / self.per_inch()?)
        };
        n.is_finite().then_some(n)
    }

    /// Split a unit suffix from a number or plot operand without slicing UTF-8.
    pub fn split(raw: &str) -> Option<(&str, Self)> {
        let (number, suffix) = raw.split_at_checked(raw.len().checked_sub(2)?)?;
        Some((number, Self::from_suffix(suffix)?))
    }

    /// Parse a finite absolute length, leaving sign and field limits to the caller.
    pub fn absolute(raw: &str) -> Option<(f64, Self)> {
        let (s, unit) = Self::split(raw)?;
        let n = s.parse::<f64>().ok()?;
        (n.is_finite() && unit != Self::Em).then_some((n, unit))
    }

    /// Resolve a text length in points after the inherited font size is known.
    pub fn text_points(raw: &str, em_pt: f64) -> Option<f64> {
        if let Some(n) = raw.strip_suffix("em") {
            let points = n.parse::<f64>().ok()? * em_pt;
            return points.is_finite().then_some(points);
        }
        Self::Pt.read(raw)
    }

    /// Parse an absolute length in the requested unit.
    pub fn read(self, raw: &str) -> Option<f64> {
        let (n, unit) = Self::absolute(raw)?;
        unit.convert(n, self)
    }
}

#[cfg(test)]
mod tests {
    use super::Unit;

    #[test]
    fn absolute_lengths_share_a_fixed_scale() {
        for raw in ["72pt", "25.4mm", "2.54cm", "1in", "96px"] {
            assert!((Unit::Pt.read(raw).unwrap() - 72.).abs() < 1e-12);
            assert!((Unit::Mm.read(raw).unwrap() - 25.4).abs() < 1e-12);
        }
        assert_eq!(Unit::Pt.read("1em"), None);
        assert_eq!(Unit::text_points("1.25em", 10.), Some(12.5));
        assert_eq!(Unit::Em.convert(1., Unit::Mm), None);
    }

    #[test]
    fn malformed_and_nonfinite_input_is_rejected() {
        for raw in [
            "", "λa", "3", "mm", "2rem", "2fr", "NaNin", "infpt", "1e309cm",
        ] {
            assert_eq!(Unit::absolute(raw), None);
        }
        assert_eq!(Unit::Pt.read("1e308in"), None);
        assert_eq!(Unit::text_points("1e308em", 12.), None);
    }
}
