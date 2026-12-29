use super::*;
use std::cmp::Ordering;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Number(f64),
    Length(f64, Unit),
    /// The number before the percent sign, so 50% is Percent(50.0).
    Percent(f64),
    Bool(bool),
    String(String),
    List(Vec<Value>),
    Record(BTreeMap<String, Value>),
}

fn err(message: impl Into<String>) -> Error {
    Error::at(0, message)
}

/// Validate a parameter type before binding any values.
pub fn valid_type(name: &str) -> Result<()> {
    match name {
        "number" | "int" | "length" | "percent" | "bool" | "string" | "list" | "record" | "any" => {
            Ok(())
        }
        _ => Err(err(format!("unknown type {name}"))),
    }
}

impl Value {
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Number(_) => "number",
            Self::Length(..) => "length",
            Self::Percent(_) => "percent",
            Self::Bool(_) => "bool",
            Self::String(_) => "string",
            Self::List(_) => "list",
            Self::Record(_) => "record",
        }
    }
    pub fn check_type(&self, name: &str) -> Result<()> {
        valid_type(name)?;
        if name == "any" || self.type_name() == name || (name == "int" && self.integer().is_ok()) {
            Ok(())
        } else {
            Err(err(format!("expected {name}, found {}", self.type_name())))
        }
    }
    pub(super) fn size(&self, depth: usize) -> Result<usize> {
        if depth > DEPTH {
            return Err(err("value nesting exceeds 32 levels"));
        }
        // Use the same logical cost on 32- and 64-bit builds.
        let mut bytes = 48;
        match self {
            Self::String(s) => {
                if s.len() > BYTES {
                    return Err(err("string exceeds 64 KiB"));
                }
                bytes += s.len();
            }
            Self::List(v) => {
                if v.len() > ITEMS {
                    return Err(err("list exceeds 4096 items"));
                }
                for item in v {
                    bytes += item.size(depth + 1)?;
                }
            }
            Self::Record(r) => {
                if r.len() > ITEMS {
                    return Err(err("record exceeds 4096 fields"));
                }
                for (key, item) in r {
                    bytes += key.len() + 64 + item.size(depth + 1)?;
                }
            }
            Self::Number(n) | Self::Length(n, _) | Self::Percent(n) if !n.is_finite() => {
                return Err(err("non-finite value"));
            }
            _ => {}
        }
        if bytes > 1 << 20 {
            return Err(err("expression value exceeds 1 MiB"));
        }
        Ok(bytes)
    }
    /// Return an unquoted scalar for use by the source expander.
    pub fn render(&self) -> Result<String> {
        if matches!(self, Self::List(_) | Self::Record(_)) {
            return Err(err("select a field or list item before rendering"));
        }
        self.size(0)?;
        Ok(self.to_string())
    }
    pub(super) fn integer(&self) -> Result<i64> {
        match self {
            Self::Number(n) if n.fract() == 0. && n.abs() <= 9_007_199_254_740_991. => {
                Ok(*n as i64)
            }
            _ => Err(err("expected an exact integer")),
        }
    }
    fn number(&self) -> Result<f64> {
        if let Self::Number(n) = self {
            Ok(*n)
        } else {
            Err(err("expected a number"))
        }
    }
    fn magnitude(&self) -> Result<f64> {
        match self {
            Self::Number(n) | Self::Length(n, _) | Self::Percent(n) => Ok(*n),
            _ => Err(err("expected a numeric value")),
        }
    }
    fn with_magnitude(&self, n: f64) -> Result<Self> {
        if !n.is_finite() {
            return Err(err("non-finite arithmetic result"));
        }
        match self {
            Self::Length(_, unit) => Ok(Self::Length(n, *unit)),
            Self::Number(_) => Ok(Self::Number(n)),
            Self::Percent(_) => Ok(Self::Percent(n)),
            _ => Err(err("expected a numeric value")),
        }
    }
    fn comparable(&self, rhs: &Self) -> Result<f64> {
        if self.type_name() != rhs.type_name() {
            return Err(err(format!(
                "cannot combine {} and {}",
                self.type_name(),
                rhs.type_name()
            )));
        }
        if let (Self::Length(_, target), Self::Length(n, unit)) = (self, rhs) {
            return unit.convert(*n, *target).ok_or_else(|| {
                if *unit == Unit::Em || *target == Unit::Em {
                    err("cannot combine em and absolute lengths without a font size")
                } else {
                    err("unit conversion overflow")
                }
            });
        }
        rhs.magnitude()
    }
    fn compare(&self, right: &Self) -> Result<Ordering> {
        match (self, right) {
            (Self::String(a), Self::String(b)) => Ok(a.cmp(b)),
            _ => self
                .magnitude()?
                .partial_cmp(&self.comparable(right)?)
                .ok_or_else(|| err("incomparable values")),
        }
    }
    pub(super) fn unary(self, op: char) -> Result<Self> {
        match op {
            '!' => {
                if let Self::Bool(b) = self {
                    Ok(Self::Bool(!b))
                } else {
                    Err(err("expected a boolean after !"))
                }
            }
            '-' => self.with_magnitude(-self.magnitude()?),
            _ => self.with_magnitude(self.magnitude()?),
        }
    }
    pub(super) fn binary(self, op: &str, rhs: Self) -> Result<Self> {
        use Value::*;
        match op {
            "&&" | "||" => match (self, rhs) {
                (Bool(l), Bool(r)) => Ok(Bool(if op == "&&" { l && r } else { l || r })),
                _ => Err(err("logical operators require booleans")),
            },
            "==" | "!=" => {
                let same = if matches!((&self, &rhs), (Length(..), Length(..))) {
                    self.compare(&rhs)?.is_eq()
                } else {
                    self == rhs
                };
                Ok(Bool(same == (op == "==")))
            }
            "<" | "<=" | ">" | ">=" => {
                let c = self.compare(&rhs)?;
                Ok(Bool(match op {
                    "<" => c.is_lt(),
                    "<=" => c.is_le(),
                    ">" => c.is_gt(),
                    _ => c.is_ge(),
                }))
            }
            ".." | "..=" => {
                let begin = self.integer()?;
                let end = rhs.integer()? + i64::from(op == "..=");
                if end - begin > ITEMS as i64 {
                    return Err(err("range exceeds 4096 items"));
                }
                Ok(List((begin..end).map(|i| Number(i as f64)).collect()))
            }
            "+" => match (self, rhs) {
                (String(mut a), String(b)) => {
                    a.push_str(&b);
                    Ok(String(a))
                }
                (List(mut a), List(b)) => {
                    a.extend(b);
                    Ok(List(a))
                }
                (a, b) => a.with_magnitude(a.magnitude()? + a.comparable(&b)?),
            },
            "-" => self.with_magnitude(self.magnitude()? - self.comparable(&rhs)?),
            "*" => match (&self, &rhs) {
                (Number(n), other) | (other, Number(n)) => {
                    other.with_magnitude(n * other.magnitude()?)
                }
                (Percent(n), other) | (other, Percent(n)) => {
                    other.with_magnitude(n / 100. * other.magnitude()?)
                }
                _ => Err(err("scale by a number or percentage")),
            },
            "/" => {
                if rhs.magnitude()? == 0. {
                    return Err(err("division by zero"));
                }
                if let Number(n) = rhs {
                    self.with_magnitude(self.magnitude()? / n)
                } else {
                    Number(0.).with_magnitude(self.magnitude()? / self.comparable(&rhs)?)
                }
            }
            "%" => self.with_magnitude(self.number()? % rhs.number()?),
            "^" => self.with_magnitude(self.number()?.powf(rhs.number()?)),
            _ => Err(err("unknown binary operator")),
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (n, suffix) = match self {
            Self::Number(n) => (n, ""),
            Self::Length(n, unit) => (n, unit.suffix()),
            Self::Percent(n) => (n, "%"),
            Self::String(text) => return f.write_str(text),
            Self::Bool(flag) => return flag.fmt(f),
            Self::Record(_) => return f.write_str("<record>"),
            Self::List(_) => return f.write_str("<list>"),
        };
        if *n == 0. {
            write!(f, "0{suffix}")
        } else {
            write!(f, "{n}{suffix}")
        }
    }
}

fn constructor(name: &str) -> Option<Unit> {
    match name {
        "inch" => Some(Unit::In),
        "in" => None,
        _ => Unit::from_suffix(name),
    }
}

pub(super) fn arity(name: &str) -> Option<usize> {
    match name {
        "min" | "max" => Some(2),
        "len" | "str" | "upper" | "lower" | "abs" | "round" | "ceil" | "floor" | "sqrt" | "sin"
        | "cos" | "tan" => Some(1),
        _ => constructor(name).map(|_| 1),
    }
}

pub(super) fn builtin(name: &str, args: &[Value]) -> Result<Value> {
    let x = &args[0];
    if let Some(unit) = constructor(name) {
        let target = Value::Length(0., unit);
        let n = match x {
            Value::Number(n) => *n,
            _ => target.comparable(x)?,
        };
        return target.with_magnitude(n);
    }
    match name {
        "len" => Ok(Value::Number(match x {
            Value::String(s) => s.chars().count(),
            Value::List(v) => v.len(),
            Value::Record(v) => v.len(),
            _ => return Err(err("len requires a string, list or record")),
        } as f64)),
        "str" => Ok(Value::String(x.render()?)),
        "upper" | "lower" => {
            let Value::String(s) = x else {
                return Err(err("case conversion requires a string"));
            };
            Ok(Value::String(if name == "upper" {
                s.to_uppercase()
            } else {
                s.to_lowercase()
            }))
        }
        "min" | "max" => {
            let order = x.compare(&args[1])?;
            Ok(if order.is_gt() == (name == "max") {
                x.clone()
            } else {
                args[1].clone()
            })
        }
        _ => x.with_magnitude(match name {
            "abs" => x.magnitude()?.abs(),
            "round" => x.magnitude()?.round(),
            "ceil" => x.magnitude()?.ceil(),
            "floor" => x.magnitude()?.floor(),
            "sqrt" => x.number()?.sqrt(),
            "sin" => x.number()?.sin(),
            "cos" => x.number()?.cos(),
            "tan" => x.number()?.tan(),
            _ => return Err(err("unknown function")),
        }),
    }
}
