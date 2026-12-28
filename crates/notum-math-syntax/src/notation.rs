//! Conventional mathematical notation. These spellings are intentionally
//! overridable: an explicit definition in the manuscript expands first.
use super::{Formula, Row, symbols};

/// Equation references and margin labels share the same plain Unicode text.
/// Only accept inline maths that has a lossless, one-line representation.
pub(super) fn display_tag(raw: &str) -> Result<String, String> {
    const ERROR: &str = "expected a plain display tag of 1 to 40 characters";
    let mut value = String::new();
    let mut parts = raw.trim().split('$');
    while let Some(text) = parts.next() {
        if text.contains(['{', '\\', '@'])
            || text
                .chars()
                .any(|c| c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}'))
        {
            return Err(ERROR.into());
        }
        value.push_str(text);
        let Some(mut math) = parts.next() else { break };
        if math.trim().is_empty() || parts.clone().next().is_none() {
            return Err(ERROR.into());
        }
        while let Some(c) = math.chars().next() {
            math = &math[c.len_utf8()..];
            value.push(match c {
                '\\' => {
                    let len = math.bytes().take_while(u8::is_ascii_alphabetic).count();
                    let (command, rest) = math.split_at(len);
                    math = rest;
                    symbols::identifier(command)
                        .or_else(|| symbols::operator(command))
                        .ok_or(ERROR)?
                }
                '\'' => '′',
                '*' => '∗',
                '-' => '−',
                c if c.is_alphanumeric() || "()[]+<>=/.,:".contains(c) => c,
                c if c.is_whitespace() => continue,
                _ => return Err(ERROR.into()),
            });
        }
    }
    if value.is_empty() || value.chars().count() > 40 {
        return Err(ERROR.into());
    }
    Ok(value)
}

pub(super) fn extrema(name: &str) -> Option<&'static str> {
    match name {
        "argmin" => Some("arg min"),
        "argmax" => Some("arg max"),
        _ => None,
    }
}

impl Formula<'_, '_> {
    /// Expand bounded column repetitions such as *{3}{c|r} or *{3}c.
    /// Nested repetitions and arbitrary preamble commands are rejected.
    pub(super) fn array_preamble(&mut self) -> Result<String, String> {
        self.input = self
            .input
            .trim_start()
            .strip_prefix('{')
            .ok_or("expected array alignment in braces")?;
        let mut spec = String::new();
        while let Some(c) = self.peek() {
            self.input = &self.input[c.len_utf8()..];
            match c {
                '}' => return Ok(spec),
                '*' => {
                    let n = self
                        .literal("array repetition")?
                        .trim()
                        .parse::<usize>()
                        .ok()
                        .filter(|n| (1..=1024).contains(n))
                        .ok_or("expected 1 to 1024 array repeats")?;
                    let block = if self.peek() == Some('{') {
                        self.literal("repeated columns")?
                    } else {
                        let c = self.peek().ok_or("expected repeated columns")?;
                        let (block, tail) = self.input.split_at(c.len_utf8());
                        self.input = tail;
                        block
                    };
                    let block: String = block.chars().filter(|c| !c.is_whitespace()).collect();
                    if block.is_empty() || block.len().saturating_mul(n) > 2048 - spec.len() {
                        return Err("invalid repeated column specification".into());
                    }
                    spec.push_str(&block.repeat(n));
                }
                _ if spec.len() + c.len_utf8() <= 2048 => spec.push(c),
                _ => return Err("array preamble exceeds 2048 bytes".into()),
            }
        }
        Err("missing closing brace in array alignment".into())
    }

    fn paired_argument(&mut self, depth: usize, left: char, right: char) -> Result<(), String> {
        let start = self.output.len();
        self.fence(left);
        self.group(depth)?;
        self.fence(right);
        self.wrap("mrow", start);
        Ok(())
    }

    fn paren(&mut self, depth: usize) -> Result<(), String> {
        self.peek();
        let Some(tail) = self.input.strip_prefix("[auto]") else {
            return self.paired_argument(depth, '(', ')');
        };
        self.input = tail;
        let start = self.output.len();
        self.delimiter(None)?;
        let after_open = self.output.len();
        self.delimiter(None)?;
        let close = self.output.split_off(after_open);
        self.group(depth)?;
        self.output.extend(close);
        self.wrap("mrow", start);
        Ok(())
    }

    /// Emit only fixed sRGB colours, with no CSS, URLs or author markup.
    pub(super) fn color(&mut self) -> Result<&'static str, String> {
        match self.literal("color")?.trim() {
            "black" => Ok(r##" mathcolor="#000000""##),
            "white" => Ok(r##" mathcolor="#ffffff""##),
            "red" => Ok(r##" mathcolor="#ff0000""##),
            "green" => Ok(r##" mathcolor="#00ff00""##),
            "blue" => Ok(r##" mathcolor="#0000ff""##),
            "cyan" => Ok(r##" mathcolor="#00ffff""##),
            "magenta" => Ok(r##" mathcolor="#ff00ff""##),
            "yellow" => Ok(r##" mathcolor="#ffff00""##),
            "gray" => Ok(r##" mathcolor="#808080""##),
            _ => Err("unsupported math colour".into()),
        }
    }

    // qty(a + b) and qty[a + b] must honour nested ordinary delimiters
    // as well as nested commands such as sqrt[3]{x}.
    pub(super) fn quantity(&mut self, depth: usize) -> Result<(), String> {
        let left = self.peek().ok_or("expected a quantity")?;
        let right = match left {
            '(' => ')',
            '[' => ']',
            '{' => return self.paired_argument(depth, '{', '}'),
            '|' => '|',
            _ => return Err("expected (, [, { or | after quantity".into()),
        };
        self.input = &self.input[1..];
        let start = self.output.len();
        self.fence(left);
        self.row(depth + 1, Row::Quantity(right))?;
        self.input = self.input.strip_prefix(right).ok_or("unclosed quantity")?;
        self.fence(right);
        self.wrap("mrow", start);
        Ok(())
    }

    fn differential(&mut self, partial: bool) {
        if partial {
            self.leaf("mo", '∂');
        } else {
            let start = self.output.len();
            self.output.push('d');
            self.wrap_with("mi", start, r#" mathvariant="normal""#);
        }
    }

    fn derivative(&mut self, depth: usize, partial: bool) -> Result<(), String> {
        let start = self.output.len();
        for _ in 0..2 {
            let part = self.output.len();
            self.differential(partial);
            self.atom(depth + 1)?;
            self.wrap("mrow", part);
        }
        self.wrap("mfrac", start);
        Ok(())
    }

    pub(super) fn notation(&mut self, name: &str, depth: usize) -> Result<(), String> {
        let start = self.output.len();
        match name {
            "diag" | "rank" | "rk" | "Tr" | "tr" | "trace" | "sgn" | "sign" | "dist" | "diam"
            | "supp" | "codim" | "dim" | "id" | "Id" | "Ker" | "Hom" | "Aut" | "End" | "Ext"
            | "Tor" | "Pic" | "Spec" | "Gal" | "GL" | "SL" | "SO" | "SU" | "PGL" | "Der"
            | "Var" | "Cov" | "Corr" | "KL" | "sech" | "csch" | "arccot" | "arcsec" | "arccsc"
            | "lcm" | "span" | "nullity" | "grad" | "curl" | "divergence" => {
                self.output.push_str(name);
                self.function(start);
            }
            "abs" => self.paired_argument(depth, '|', '|')?,
            "norm" => self.paired_argument(depth, '‖', '‖')?,
            "paren" => self.paren(depth)?,
            "pqty" => self.paired_argument(depth, '(', ')')?,
            "set" | "brace" | "Bqty" => self.paired_argument(depth, '{', '}')?,
            "bracks" | "bqty" => self.paired_argument(depth, '[', ']')?,
            "floor" => self.paired_argument(depth, '⌊', '⌋')?,
            "ceil" => self.paired_argument(depth, '⌈', '⌉')?,
            "qty" | "quantity" => self.quantity(depth)?,
            "inprod" | "inner" => {
                self.fence('⟨');
                self.group(depth)?;
                self.leaf("mo", ',');
                self.group(depth)?;
                self.fence('⟩');
                self.wrap("mrow", start);
            }
            "deriv" | "dv" | "pderiv" | "pdv" => self.derivative(depth, name.starts_with('p'))?,
            "diff" | "dd" | "ud" => {
                self.wrap_with("mspace", start, r#" width="0.166667em""#);
                self.differential(false);
                self.wrap("mrow", start);
            }
            "tsum" | "tprod" | "dsum" | "dprod" => {
                self.leaf("mo", if name.ends_with("sum") { '∑' } else { '∏' });
                let style = if name.starts_with('t') {
                    "textstyle"
                } else {
                    "displaystyle"
                };
                self.wrap_with("mstyle", start, super::symbols::declaration(style).unwrap());
            }
            "eps" => self.leaf("mi", 'ϵ'),
            "veps" => self.leaf("mi", 'ε'),
            "eqdef" | "defeq" => self.leaf("mo", '≔'),
            "mrm" => self.variant("mathrm", depth)?,
            "bold" | "matr" => self.variant("mathbf", depth)?,
            "vect" => self.variant("boldsymbol", depth)?,
            _ => return Err(format!("unsupported maths command \\{name}")),
        }
        Ok(())
    }
}
