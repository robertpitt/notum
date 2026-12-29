//! Precedence-climbing parser with byte locations for all operator nodes.
use super::*;

#[derive(Debug)]
pub(super) struct Node {
    pub at: usize,
    pub expr: Expr,
}
#[derive(Debug)]
pub(super) enum Expr {
    Literal(Value),
    Name(String),
    Binary(&'static str, Box<Node>, Box<Node>),
    Unary(char, Box<Node>),
    Call(String, Vec<Node>),
    List(Vec<Node>),
    Record(BTreeMap<String, Node>),
    Field(Box<Node>, String),
    Index(Box<Node>, Box<Node>),
}

pub(super) fn parse(src: &str, env: &Env, params: &[(String, String)]) -> Result<(Node, usize)> {
    if src.len() > BYTES {
        return Err(Error::at(0, "expression exceeds 64 KiB"));
    }
    let mut p = Parser {
        src,
        at: 0,
        env,
        params,
        nodes: 0,
    };
    let node = p.expr(0, 0)?;
    p.space();
    if !p.rest().is_empty() {
        return Err(Error::at(p.at, "unexpected text after expression"));
    }
    Ok((node, p.nodes))
}

const OPS: &[(&str, u8)] = &[
    ("||", 1),
    ("&&", 2),
    ("==", 3),
    ("!=", 3),
    ("<=", 4),
    (">=", 4),
    ("<", 4),
    (">", 4),
    ("..=", 5),
    ("..", 5),
    ("+", 6),
    ("-", 6),
    ("*", 7),
    ("/", 7),
    ("%", 7),
    ("^", 9),
];
struct Parser<'a> {
    src: &'a str,
    at: usize,
    env: &'a Env,
    params: &'a [(String, String)],
    nodes: usize,
}
impl<'a> Parser<'a> {
    fn rest(&self) -> &'a str {
        &self.src[self.at..]
    }
    fn space(&mut self) {
        self.at = self.src.len() - self.rest().trim_start().len()
    }
    fn eat(&mut self, s: &str) -> bool {
        if !self.rest().starts_with(s) {
            return false;
        }
        self.at += s.len();
        true
    }
    fn need(&mut self, s: &str) -> Result<()> {
        self.space();
        if self.eat(s) {
            Ok(())
        } else {
            Err(Error::at(self.at, format!("expected {s}")))
        }
    }
    fn name(&mut self) -> Result<&'a str> {
        self.space();
        let start = self.at;
        self.at += self
            .rest()
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
            .count();
        let id = &self.src[start..self.at];
        valid_identifier(id).map_err(|e| e.here(start))?;
        Ok(id)
    }
    fn account(&mut self) -> Result<()> {
        self.nodes += 1;
        if self.nodes > 1024 {
            return Err(Error::at(self.at, "expression exceeds 1024 nodes"));
        }
        Ok(())
    }
    fn expr(&mut self, min: u8, depth: usize) -> Result<Node> {
        self.space();
        if depth > DEPTH {
            return Err(Error::at(self.at, "expression nesting limit exceeded"));
        }
        self.account()?;
        let mut lhs = self.atom(depth)?;
        let mut chain = 0;
        loop {
            self.space();
            let mut at = self.at;
            let expr = if self.rest().starts_with('.') && !self.rest().starts_with("..") {
                self.at += 1;
                self.space();
                at = self.at;
                Expr::Field(Box::new(lhs), self.name()?.into())
            } else if self.eat("[") {
                let idx = self.expr(0, depth + 1)?;
                self.need("]")?;
                Expr::Index(Box::new(lhs), Box::new(idx))
            } else {
                let Some(&(op, level)) = OPS.iter().find(|&&(op, _)| self.rest().starts_with(op))
                else {
                    break;
                };
                if level < min {
                    break;
                }
                self.at += op.len();
                let rhs = self.expr(level + u8::from(op != "^"), depth + 1)?;
                Expr::Binary(op, Box::new(lhs), Box::new(rhs))
            };
            lhs = Node { at, expr };
            self.account()?;
            chain += 1;
            if chain > DEPTH {
                return Err(Error::at(at, "expression chain too long"));
            }
        }
        Ok(lhs)
    }

    fn atom(&mut self, depth: usize) -> Result<Node> {
        let at = self.at;
        let next = self
            .rest()
            .chars()
            .next()
            .ok_or_else(|| Error::at(at, "expected an expression"))?;
        let expr = match next {
            '(' => {
                self.at += 1;
                let n = self.expr(0, depth + 1)?;
                self.need(")")?;
                return Ok(n);
            }
            '[' => {
                self.at += 1;
                Expr::List(self.sequence("]", depth)?)
            }
            '{' => {
                self.at += 1;
                Expr::Record(self.record(depth)?)
            }
            '-' | '+' | '!' => {
                self.at += 1;
                Expr::Unary(next, Box::new(self.expr(8, depth + 1)?))
            }
            '"' => Expr::Literal(Value::String(self.string()?)),
            '0'..='9' | '.' => Expr::Literal(self.number()?),
            'A'..='Z' | 'a'..='z' | '_' => {
                let name = self.name()?;
                self.space();
                let param = self.params.iter().any(|(id, _)| id == name);
                // Resolve the name once, before checking how it is used.
                let binding = self.env.lookup(name, self.env.next).map(|e| &e.binding);
                let (variable, arity) = match (param, binding) {
                    (true, _) | (_, Some(Binding::Data(_))) => (true, None),
                    (_, Some(Binding::Function { params, .. })) => (false, Some(params.len())),
                    (_, None) => (
                        matches!(name, "pi" | "e" | "true" | "false"),
                        value::arity(name),
                    ),
                };
                if self.eat("(") {
                    let args = self.sequence(")", depth)?;
                    if variable {
                        return Err(Error::at(
                            at,
                            format!("{name} is a value and is not callable"),
                        ));
                    }
                    let arity =
                        arity.ok_or_else(|| Error::at(at, format!("unknown function {name}")))?;
                    if args.len() != arity {
                        return Err(Error::at(at, format!("{name} expects {arity} arguments")));
                    }
                    Expr::Call(name.into(), args)
                } else if matches!(name, "true" | "false") {
                    Expr::Literal(Value::Bool(name == "true"))
                } else if variable {
                    Expr::Name(name.into())
                } else if arity.is_some() {
                    return Err(Error::at(
                        at,
                        format!("function {name} requires a call with parentheses"),
                    ));
                } else {
                    return Err(Error::at(at, format!("unknown variable {name}")));
                }
            }
            _ => {
                return Err(Error::at(
                    at,
                    "expected a literal, name or parenthesized expression",
                ));
            }
        };
        Ok(Node { at, expr })
    }
    fn sequence(&mut self, end: &str, depth: usize) -> Result<Vec<Node>> {
        let mut seq = Vec::new();
        self.space();
        while !self.eat(end) {
            seq.push(self.expr(0, depth + 1)?);
            self.space();
            if self.eat(end) {
                break;
            }
            self.need(",")?;
            self.space();
        }
        Ok(seq)
    }
    fn record(&mut self, depth: usize) -> Result<BTreeMap<String, Node>> {
        let mut fields = BTreeMap::new();
        self.space();
        while !self.eat("}") {
            let at = self.at;
            let key = if self.rest().starts_with('"') {
                self.string()?
            } else {
                self.name()?.into()
            };
            self.need(":")?;
            if fields.insert(key, self.expr(0, depth + 1)?).is_some() {
                return Err(Error::at(at, "duplicate record field"));
            }
            self.space();
            if self.eat("}") {
                break;
            }
            self.need(",")?;
            self.space();
        }
        Ok(fields)
    }
    fn string(&mut self) -> Result<String> {
        let start = self.at;
        self.at += 1;
        let mut result = String::new();
        while let Some(ch) = self.rest().chars().next() {
            self.at += ch.len_utf8();
            match ch {
                '"' => return Ok(result),
                '\\' => {
                    let escaped = match self.rest().as_bytes().first() {
                        Some(b'n') => '\n',
                        Some(b't') => '\t',
                        Some(b'r') => '\r',
                        Some(b'\\') => '\\',
                        Some(b'"') => '"',
                        _ => return Err(Error::at(self.at - 1, "unknown string escape")),
                    };
                    self.at += 1;
                    result.push(escaped);
                }
                c => result.push(c),
            }
        }
        Err(Error::at(start, "expected a closing quote"))
    }
    fn digits(&mut self) {
        self.at += self.rest().bytes().take_while(u8::is_ascii_digit).count();
    }
    fn number(&mut self) -> Result<Value> {
        let start = self.at;
        self.digits();
        if !self.rest().starts_with("..") && self.eat(".") {
            self.digits()
        }
        // A lower-case e before m starts a relative unit, not an exponent.
        if !self.rest().starts_with("em") && (self.eat("e") || self.eat("E")) {
            if !self.eat("-") {
                self.eat("+");
            }
            self.digits()
        }
        let n = self.src[start..self.at]
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .ok_or_else(|| Error::at(start, "expected a finite number"))?;
        Ok(
            if let Some(unit) = self.rest().get(..2).and_then(Unit::from_suffix) {
                self.at += unit.suffix().len();
                Value::Length(n, unit)
            } else if self.eat("%") {
                Value::Percent(n)
            } else {
                Value::Number(n)
            },
        )
    }
}
