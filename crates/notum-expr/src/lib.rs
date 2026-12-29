//! Pure, bounded expression evaluation for Notum source programs.
#![forbid(unsafe_code)]
mod parse;
mod value;
pub use notum_units::Unit;
use parse::{Expr, Node};
use std::{collections::BTreeMap, fmt, ops::Range, sync::Arc};
pub use value::{Value, valid_type};

/// UTF-8 byte offset in the expression being evaluated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub offset: usize,
    pub message: String,
}
impl Error {
    fn at(offset: usize, message: impl Into<String>) -> Self {
        Self {
            offset,
            message: message.into(),
        }
    }
    fn here(mut self, offset: usize) -> Self {
        self.offset = offset;
        self
    }
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for Error {}
type Result<T> = std::result::Result<T, Error>;

const ITEMS: usize = 4096;
const BYTES: usize = 65536;
const DEPTH: usize = 32;

#[derive(Debug)]
enum Binding {
    Data(Value),
    Function {
        params: Vec<(String, String)>,
        body: Node,
    },
}
#[derive(Debug)]
struct Entry {
    id: usize,
    origin: Option<Range<usize>>,
    binding: Binding,
}
#[derive(Debug, Default, Clone)]
struct Scope {
    size: usize,
    entries: BTreeMap<String, Arc<Entry>>,
}

/// A persistent lexical environment. Cloning shares immutable bindings.
/// Rebinding in a scope is rejected. Inner scopes may shadow outer names.
#[derive(Debug, Clone, Default)]
pub struct Env {
    scopes: Vec<Arc<Scope>>,
    size: usize,
    next: usize,
}
impl Env {
    pub fn push_scope(&mut self) {
        self.scopes.push(Default::default())
    }
    pub fn pop_scope(&mut self) {
        if let Some(scope) = self.scopes.pop() {
            self.size -= scope.size;
        }
    }
    fn lookup(&self, name: &str, before: usize) -> Option<&Entry> {
        self.scopes.iter().rev().find_map(|s| {
            s.entries
                .get(name)
                .filter(|e| e.id < before)
                .map(AsRef::as_ref)
        })
    }
    pub fn get(&self, name: &str) -> Option<&Value> {
        match &self.lookup(name, self.next)?.binding {
            Binding::Data(v) => Some(v),
            _ => None,
        }
    }
    pub fn bind(&mut self, name: &str, value: Value) -> Result<()> {
        self.bind_with_origin(name, value, None)
    }
    /// Attach the caller's source range for diagnostics on a forwarded value.
    pub fn bind_with_origin(
        &mut self,
        name: &str,
        value: Value,
        origin: Option<Range<usize>>,
    ) -> Result<()> {
        let bytes = value.size(0)?;
        self.insert(name, Binding::Data(value), bytes, origin)
    }
    /// Return the origin of the visible binding, respecting lexical shadowing.
    pub fn origin(&self, name: &str) -> Option<Range<usize>> {
        self.lookup(name, self.next)?.origin.clone()
    }
    /// Check a declaration before parsing its body, so callers can locate
    /// name errors on the declaration itself. Outer names may be shadowed.
    pub fn check_binding_name(&self, name: &str) -> Result<()> {
        valid_name(name)?;
        if self
            .scopes
            .last()
            .is_some_and(|s| s.entries.contains_key(name))
        {
            return Err(Error::at(0, format!("duplicate binding {name}")));
        }
        Ok(())
    }
    fn insert(
        &mut self,
        name: &str,
        binding: Binding,
        bytes: usize,
        origin: Option<Range<usize>>,
    ) -> Result<()> {
        self.check_binding_name(name)?;
        if self.scopes.is_empty() {
            self.push_scope()
        }
        let scope = Arc::make_mut(self.scopes.last_mut().unwrap());
        let cost = bytes + name.len() + 128;
        if self.size + cost > 4 << 20 {
            return Err(Error::at(0, "expression bindings exceed 4 MiB"));
        }
        scope.entries.insert(
            name.to_owned(),
            Arc::new(Entry {
                id: self.next,
                origin,
                binding,
            }),
        );
        self.next += 1;
        scope.size += cost;
        self.size += cost;
        Ok(())
    }
    /// Define a pure expression function. Parameters are names or `name: type`.
    /// A function only sees earlier bindings and its own arguments.
    pub fn define(&mut self, name: &str, params: &[&str], body: &str) -> Result<()> {
        if params.len() > 32 {
            return Err(Error::at(0, "function accepts at most 32 parameters"));
        }
        let mut parsed: Vec<(String, String)> = Vec::new();
        for p in params {
            let (id, ty) = p.split_once(':').unwrap_or((p, "any"));
            let (id, ty) = (id.trim(), ty.trim());
            valid_name(id)?;
            value::valid_type(ty)?;
            if parsed.iter().any(|(known, _)| known == id) {
                return Err(Error::at(0, format!("duplicate parameter {id}")));
            }
            parsed.push((id.into(), ty.into()));
        }
        let (tree, nodes) = parse::parse(body, self, &parsed)?;
        let size = body.len() + nodes * 128 + parsed.len() * 128;
        self.insert(
            name,
            Binding::Function {
                params: parsed,
                body: tree,
            },
            size,
            None,
        )
    }
    /// Parse and evaluate one expression with a local budget.
    pub fn eval(&self, source: &str) -> Result<Value> {
        self.eval_with_budget(source, &mut (4 << 20))
    }

    /// Also debit the caller's cumulative byte budget, including syntax
    /// nodes, evaluated values and repeated function arguments.
    pub fn eval_with_budget(&self, source: &str, remaining: &mut usize) -> Result<Value> {
        let limit = (*remaining).min(4 << 20);
        let mut work = Work {
            steps: 32768,
            bytes: limit,
        };
        let result = (|| {
            work.charge(source.len(), 0)?;
            let (tree, nodes) = parse::parse(source, self, &[])?;
            work.charge(nodes * 128, 0)?;
            let v = Frame {
                env: self,
                before: self.next,
                params: &[],
                args: &[],
            }
            .eval(&tree, 0, &mut work)?;
            v.size(0)?;
            Ok(v)
        })();
        *remaining -= limit - work.bytes;
        result
    }
}

/// Check the spelling of a declaration and protect global expression names.
pub fn valid_name(name: &str) -> Result<()> {
    let kind = match name {
        "true" | "false" => "a boolean literal",
        "pi" | "e" => "a built-in constant",
        _ if value::arity(name).is_some() => "a built-in function",
        _ => return valid_identifier(name),
    };
    Err(Error::at(0, format!("{name} is reserved for {kind}")))
}

// References and record keys may use built-in names.
fn valid_identifier(name: &str) -> Result<()> {
    if name.is_empty()
        || name.len() > 64
        || name.as_bytes()[0].is_ascii_digit()
        || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err(Error::at(
            0,
            "expected a name starting with an ASCII letter or underscore, followed by letters, digits or underscores (64 characters maximum)",
        ));
    }
    Ok(())
}

struct Work {
    steps: usize,
    bytes: usize,
}
impl Work {
    fn charge(&mut self, n: usize, at: usize) -> Result<()> {
        self.bytes = self
            .bytes
            .checked_sub(n)
            .ok_or_else(|| Error::at(at, "expression exceeds allocation budget"))?;
        Ok(())
    }
}

struct Frame<'a> {
    env: &'a Env,
    before: usize,
    params: &'a [(String, String)],
    args: &'a [Value],
}

impl Frame<'_> {
    fn eval(&self, node: &Node, depth: usize, work: &mut Work) -> Result<Value> {
        let at = node.at;
        if depth > DEPTH || work.steps == 0 {
            return Err(Error::at(at, "expression nesting or work limit exceeded"));
        }
        work.steps -= 1;
        work.charge(16, at)?;
        let run = |n: &Node, w: &mut Work| self.eval(n, depth + 1, w);
        let copy = |v: &Value, w: &mut Work| -> Result<Value> {
            w.charge(v.size(0)?, at)?;
            Ok(v.clone())
        };
        match &node.expr {
            Expr::Literal(v) => copy(v, work),
            Expr::Name(name) => {
                if let Some(i) = self.params.iter().position(|(p, _)| p == name) {
                    return copy(&self.args[i], work);
                }
                if let Some(Entry {
                    binding: Binding::Data(v),
                    ..
                }) = self.env.lookup(name, self.before)
                {
                    return copy(v, work);
                }
                match name.as_str() {
                    "pi" => Ok(Value::Number(std::f64::consts::PI)),
                    "e" => Ok(Value::Number(std::f64::consts::E)),
                    _ => Err(Error::at(at, format!("unknown variable {name}"))),
                }
            }
            Expr::List(nodes) => nodes
                .iter()
                .map(|n| run(n, work))
                .collect::<Result<_>>()
                .map(Value::List),
            Expr::Record(fields) => fields
                .iter()
                .map(|(k, n)| {
                    work.charge(k.len() + 64, at)?;
                    Ok((k.clone(), run(n, work)?))
                })
                .collect::<Result<_>>()
                .map(Value::Record),
            Expr::Field(base, name) => match run(base, work)? {
                Value::Record(mut fields) => fields
                    .remove(name)
                    .ok_or_else(|| Error::at(at, format!("unknown field {name}"))),
                _ => Err(Error::at(at, "field access requires a record")),
            },
            Expr::Index(base, index) => match (run(base, work)?, run(index, work)?) {
                (Value::List(mut items), value) => {
                    let i = value.integer().map_err(|e| e.here(index.at))?;
                    if i < 0 || i >= items.len() as i64 {
                        return Err(Error::at(index.at, "list index out of bounds"));
                    }
                    Ok(items.swap_remove(i as usize))
                }
                (Value::Record(mut fields), Value::String(name)) => fields
                    .remove(&name)
                    .ok_or_else(|| Error::at(index.at, format!("unknown field {name}"))),
                _ => Err(Error::at(
                    at,
                    "index a list by integer or a record by string",
                )),
            },
            Expr::Unary(op, n) => run(n, work)?.unary(*op).map_err(|e| e.here(at)),
            Expr::Binary(op, l, r) => {
                let left = run(l, work)?;
                if matches!(
                    (*op, &left),
                    ("&&", Value::Bool(false)) | ("||", Value::Bool(true))
                ) {
                    return Ok(left);
                }
                let v = left.binary(op, run(r, work)?).map_err(|e| e.here(at))?;
                work.charge(v.size(0)?, at)?;
                Ok(v)
            }
            Expr::Call(name, nodes) => {
                let args = nodes
                    .iter()
                    .map(|n| run(n, work))
                    .collect::<Result<Vec<_>>>()?;
                if let Some(Entry {
                    id,
                    binding: Binding::Function { params, body },
                    ..
                }) = self.env.lookup(name, self.before)
                {
                    for ((arg, (_, ty)), n) in args.iter().zip(params).zip(nodes) {
                        arg.check_type(ty).map_err(|e| e.here(n.at))?;
                    }
                    // The declaration index acts as a visibility fence even if
                    // an inner scope has since rebound a free variable.
                    let frame = Frame {
                        env: self.env,
                        before: *id,
                        params,
                        args: &args,
                    };
                    frame
                        .eval(body, depth + 1, work)
                        .map_err(|e| Error::at(at, format!("{name}: {}", e.message)))
                } else {
                    let v = value::builtin(name, &args).map_err(|e| e.here(at))?;
                    work.charge(v.size(0)?, at)?;
                    Ok(v)
                }
            }
        }
    }
}
