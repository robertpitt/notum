//! Compile once to bounded postfix code. No allocation or recursive calls per sample.
use super::Result;
use std::f64::consts::{E, PI};

const LIMIT: usize = 128;
enum Op {
    Number(f64),
    Variable,
    Unary(fn(f64) -> f64),
    Binary(fn(f64, f64) -> f64),
}
pub struct Expr(Vec<Op>);

impl Expr {
    pub fn parse(src: &str, var: &str) -> Result<Self> {
        if src.len() > 1024 {
            return Err("plot expression exceeds 1024 bytes".into());
        }
        let mut parser = Parser {
            input: src,
            code: Vec::new(),
            var,
        };
        parser.read(0, 0)?;
        if !parser.input.trim().is_empty() {
            return Err(format!("unexpected expression tail {}", parser.input));
        }
        Ok(Self(parser.code))
    }
    pub fn eval(&self, x: f64) -> f64 {
        let mut stack = [0.; LIMIT];
        let mut n = 0;
        for op in &self.0 {
            let value = match *op {
                Op::Number(v) => v,
                Op::Variable => x,
                Op::Unary(f) => {
                    n -= 1;
                    f(stack[n])
                }
                Op::Binary(f) => {
                    n -= 2;
                    f(stack[n], stack[n + 1])
                }
            };
            if !value.is_finite() {
                return f64::NAN;
            }
            stack[n] = value;
            n += 1;
        }
        stack[0]
    }
}
pub fn constant(s: &str) -> Result<f64> {
    let n = Expr::parse(s, "")?.eval(0.);
    if n.is_finite() && n.abs() <= 1e9 {
        Ok(n)
    } else {
        Err("expected finite plot constant of magnitude at most 1e9".into())
    }
}
struct Parser<'a> {
    input: &'a str,
    var: &'a str,
    code: Vec<Op>,
}
impl Parser<'_> {
    fn emit(&mut self, op: Op) -> Result<()> {
        if self.code.len() >= LIMIT {
            return Err("plot expression exceeds 128 operations".into());
        }
        self.code.push(op);
        Ok(())
    }
    fn read(&mut self, min: u8, depth: usize) -> Result<()> {
        if depth >= 32 {
            return Err("plot expression nested too deeply".into());
        }
        self.input = self.input.trim_start();
        let first = *self
            .input
            .as_bytes()
            .first()
            .ok_or("missing plot operand")?;
        match first {
            b'+' | b'-' => {
                self.input = &self.input[1..];
                self.read(3, depth + 1)?;
                if first == b'-' {
                    self.emit(Op::Unary(|v| -v))?;
                }
            }
            b'0'..=b'9' | b'.' => {
                let len = self
                    .input
                    .bytes()
                    .take_while(|c| c.is_ascii_digit() || *c == b'.')
                    .count();
                let mut end = len;
                if self.input[len..].starts_with(['e', 'E']) {
                    end += 1;
                    if self.input[end..].starts_with(['-', '+']) {
                        end += 1
                    }
                    end += self.input[end..]
                        .bytes()
                        .take_while(u8::is_ascii_digit)
                        .count();
                }
                let n = self.input[..end]
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite())
                    .ok_or("invalid plot number")?;
                self.input = &self.input[end..];
                self.emit(Op::Number(n))?;
            }
            _ => {
                let n = self
                    .input
                    .bytes()
                    .take_while(u8::is_ascii_alphanumeric)
                    .count();
                let name = &self.input[..n];
                self.input = self.input[n..].trim_start();
                match name {
                    "pi" => self.emit(Op::Number(PI))?,
                    "e" => self.emit(Op::Number(E))?,
                    _ if !name.is_empty() && name == self.var => self.emit(Op::Variable)?,
                    _ => {
                        self.input = self
                            .input
                            .strip_prefix('(')
                            .ok_or_else(|| format!("expected operand or function, found {name}"))?;
                        self.read(0, depth + 1)?;
                        self.input = self
                            .input
                            .trim_start()
                            .strip_prefix(')')
                            .ok_or("expected ) in plot expression")?;
                        if !name.is_empty() {
                            let f: fn(f64) -> f64 = match name {
                                "sin" => f64::sin,
                                "cos" => f64::cos,
                                "tan" => f64::tan,
                                "asin" => f64::asin,
                                "acos" => f64::acos,
                                "atan" => f64::atan,
                                "sinh" => f64::sinh,
                                "cosh" => f64::cosh,
                                "tanh" => f64::tanh,
                                "exp" => f64::exp,
                                "ln" => f64::ln,
                                "log10" => f64::log10,
                                "sqrt" => f64::sqrt,
                                "abs" => f64::abs,
                                "floor" => f64::floor,
                                "ceil" => f64::ceil,
                                "round" => f64::round,
                                "sign" => |x| if x == 0. { 0. } else { x.signum() },
                                _ => return Err(format!("unknown plot function {name}")),
                            };
                            self.emit(Op::Unary(f))?;
                        }
                    }
                }
            }
        }
        loop {
            self.input = self.input.trim_start();
            let (prec, op): (u8, fn(f64, f64) -> f64) = match self.input.as_bytes().first() {
                Some(b'+') => (1, |a, b| a + b),
                Some(b'-') => (1, |a, b| a - b),
                Some(b'*') => (2, |a, b| a * b),
                Some(b'/') => (2, |a, b| a / b),
                Some(b'^') => (4, f64::powf),
                _ => break,
            };
            if prec < min {
                break;
            }
            self.input = &self.input[1..];
            self.read(if prec == 4 { prec } else { prec + 1 }, depth + 1)?;
            self.emit(Op::Binary(op))?;
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn precedence_and_functions() {
        assert_eq!(constant("2^3^2 - 2^-1").unwrap(), 511.5);
        assert_eq!(constant("-2^2 + (3+4)*2").unwrap(), 10.);
        assert_eq!(constant("1e-2 + sin(pi/2)").unwrap(), 1.01);
        assert_eq!(Expr::parse("abs(x)*sign(x)", "x").unwrap().eval(-3.), -3.);
        for bad in [
            "1e-", "x", "t", "1/0", "π", "y(2)", "1 2", "sqrt(-1)", "(()", "1+", "sinx", "",
        ] {
            assert!(constant(bad).is_err(), "{bad}");
        }
        assert!(constant(&"-".repeat(100)).is_err());
        assert!(constant(&"2+".repeat(140)).is_err());
    }
}
