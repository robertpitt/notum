//! Bounded array declarations. They affect only the enclosing group or
//! cell. No general command definitions execute in a math expression.
use super::{Formula, dimensions};
use std::fmt::Write;

#[derive(Default)]
pub(super) struct Columns {
    pub align: Vec<&'static str>,
    pub left: u8,
    pub right: u8,
    lines: Vec<u8>,
}

impl Columns {
    pub(super) fn parse(spec: &str) -> Result<Self, String> {
        let mut cols = Self::default();
        let mut bars = 0;
        for c in spec.chars().filter(|c| !c.is_whitespace()) {
            if c == '|' {
                bars += 1;
                if bars > 2 {
                    return Err("expected at most two column rules".into());
                }
                continue;
            }
            if cols.align.is_empty() {
                cols.left = bars;
            } else {
                cols.lines.push(bars);
            }
            bars = 0;
            cols.align.push(match c {
                'l' => "left",
                'c' => "center",
                'r' => "right",
                _ => return Err("array alignment requires l, c or r with optional rules".into()),
            });
        }
        if cols.align.is_empty() {
            return Err("empty array alignment".into());
        }
        cols.right = bars;
        Ok(cols)
    }

    pub(super) fn attributes(&self, top: u8, bottom: u8) -> String {
        let mut attrs = format!(r#" columnalign="{}""#, self.align.join(" "));
        line_attributes(&mut attrs, "column", &self.lines);
        if [top, self.right, bottom, self.left] == [1; 4] {
            attrs.push_str(r#" frame="solid""#);
        } else if top + bottom + self.left + self.right > 0 {
            write!(
                attrs,
                r#" data-frame="{top} {} {bottom} {}""#,
                self.right, self.left
            )
            .unwrap();
        }
        attrs
    }
}

// MathML supports 'solid' and 'none'. Retain the indices of repeated
// rules separately so a generic reader can still show every boundary.
pub(super) fn line_attributes(attrs: &mut String, axis: &str, lines: &[u8]) {
    if lines.iter().all(|&n| n == 0) {
        return;
    }
    let solid = lines
        .iter()
        .map(|&n| if n == 0 { "none" } else { "solid" })
        .collect::<Vec<_>>()
        .join(" ");
    write!(attrs, r#" {axis}lines="{solid}""#).unwrap();
    if lines.contains(&2) {
        let repeated = lines
            .iter()
            .enumerate()
            .filter(|(_, n)| **n == 2)
            .map(|(i, _)| (i + 1).to_string())
            .collect::<Vec<_>>()
            .join(" ");
        write!(attrs, r#" data-double-{axis}lines="{repeated}""#).unwrap();
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Spacing<'a> {
    stretch: Option<f64>,
    separation: Option<&'a str>,
}

impl Spacing<'_> {
    pub(super) fn attributes(&self, attrs: &mut String) -> Result<(), String> {
        if let Some(stretch) = self.stretch {
            write!(attrs, r#" data-array-stretch="{stretch}""#).unwrap();
        }
        if let Some(value) = self.separation {
            // Each column contributes one side bearing to the internal gap.
            let gap = dimensions::scaled(value, 2.)?;
            let side = dimensions::length(value)?;
            write!(
                attrs,
                r#" columnspacing="{gap}" data-array-padding="{side}""#
            )
            .unwrap();
        }
        Ok(())
    }
}

impl Formula<'_, '_> {
    pub(super) fn row_rules(&mut self) -> Result<u8, String> {
        self.peek();
        let mut count = 0;
        while self.next_command() == Some("hline") {
            if count == 2 {
                return Err("expected at most two row rules".into());
            }
            count += 1;
            self.input = self.input[6..].trim_start();
        }
        Ok(count)
    }

    /// A complete heading row suppresses interior lines over its span.
    /// Partial spans and changing the array edges are not representable yet.
    pub(super) fn spanning_heading(
        &mut self,
        columns: &Columns,
        depth: usize,
    ) -> Result<(), String> {
        self.input = &self.input["\\multicolumn".len()..];
        let span = self
            .literal("multicolumn")?
            .trim()
            .parse::<usize>()
            .map_err(|_| "invalid multicolumn span")?;
        let header = Columns::parse(&self.array_preamble()?)?;
        if !(2..=1024).contains(&span)
            || span != columns.align.len()
            || header.align.len() != 1
            || (header.left, header.right) != (columns.left, columns.right)
        {
            return Err("expected a full-width heading with matching outer rules".into());
        }
        let at = self.output.len();
        self.group(depth + 1)?;
        self.wrap_with(
            "mtd",
            at,
            &format!(r#" columnspan="{span}" columnalign="{}""#, header.align[0]),
        );
        Ok(())
    }

    /// A zero-width vertical rule is an invisible strut. Carry both extents
    /// through MathML so descenders never disappear below a row boundary.
    pub(super) fn strut(&mut self) -> Result<(), String> {
        let shift = if self.peek() == Some('[') {
            let (value, rest) = self.input[1..]
                .split_once(']')
                .ok_or("unclosed rule shift")?;
            self.input = rest;
            Some(dimensions::length(value)?)
        } else {
            None
        };
        let width = dimensions::length(self.literal("rule")?)?;
        let height = dimensions::length(self.literal("rule")?)?;
        let (h, unit) = height.split_at(height.len() - 2);
        let height = h.parse::<f64>().map_err(|_| "invalid rule height")?;
        let down = if let Some(value) = shift {
            -value
                .strip_suffix(unit)
                .ok_or("rule shift and height require matching units")?
                .parse::<f64>()
                .map_err(|_| "invalid rule shift")?
        } else {
            0.
        };
        if !matches!(width.as_str(), "0pt" | "0em" | "0ex")
            || height <= 0.
            || !(0.0..=height).contains(&down)
        {
            return Err("expected a zero-width strut crossing the baseline".into());
        }
        self.wrap_with(
            "mspace",
            self.output.len(),
            &format!(
                r#" width="0em" height="{}{unit}" depth="{down}{unit}""#,
                height - down
            ),
        );
        Ok(())
    }

    pub(super) fn array_spacing(&mut self, command: &str) -> Result<(), String> {
        self.input = self.input[command.len() + 1..].trim_start();
        if command == "renewcommand" {
            if self.literal(command)?.trim() != r"\arraystretch" {
                return Err(r"only \arraystretch can be set inside an equation".into());
            }
            self.array.stretch = Some(
                self.literal("arraystretch")?
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|n| (0.1..=10.).contains(n))
                    .ok_or("array stretch must be between 0.1 and 10")?,
            );
        } else {
            let raw = self
                .input
                .strip_prefix('=')
                .unwrap_or(self.input)
                .trim_start();
            let end = raw
                .find(|c: char| c.is_ascii_alphabetic())
                .ok_or("missing array separation unit")?
                + 2;
            let value = raw.get(..end).ok_or("invalid array separation unit")?;
            if dimensions::scaled(value, 2.)?.starts_with('-') {
                return Err("negative array separation".into());
            }
            self.input = &raw[end..];
            self.array.separation = Some(value);
        }
        Ok(())
    }
}
