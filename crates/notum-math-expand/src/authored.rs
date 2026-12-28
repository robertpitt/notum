//! Bounded, document-local spelling retained for editable handoffs.
use super::{Definitions, MAX_BYTES, Scope, import, shorthand_expansion};
use std::collections::BTreeSet;

/// The spelling and visible definitions of one expression. This is authored
/// mathematics, never a string of trusted executable TeX.
#[derive(Debug)]
pub struct Authored {
    expression: String,
    definitions: Definitions,
}

/// One literal mathematical definition in the scope of a use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeclarationRef<'a> {
    pub name: &'a str,
    pub args: usize,
    pub default: Option<&'a str>,
    pub body: &'a str,
}

impl Authored {
    pub fn expression(&self) -> &str {
        &self.expression
    }

    /// Replay the captured expression in its original lexical environment.
    pub fn expand_mapped(&self) -> Result<super::Mapped<'_>, super::Error> {
        self.definitions.expand_mapped(&self.expression)
    }

    pub fn declarations(&self) -> impl Iterator<Item = DeclarationRef<'_>> {
        self.definitions.scopes[0]
            .iter()
            .map(|(name, cmd)| DeclarationRef {
                name,
                args: cmd.args,
                default: cmd.default.as_deref(),
                body: &cmd.body,
            })
    }

    /// Built-in shorthand is implicit. Never invent a declaration for it.
    pub fn shorthand(&self, name: &str) -> Option<&'static str> {
        if self.definitions.native && !self.declares(name) {
            shorthand_expansion(name)
        } else {
            None
        }
    }

    pub fn declares(&self, name: &str) -> bool {
        self.definitions.scopes[0].contains_key(name)
    }
}

impl Definitions {
    /// Capture only reachable declarations, including helpers in optional
    /// defaults. Stop retaining metadata if it would exceed the caller's
    /// document-wide allowance. Expansion and layout are unaffected.
    pub fn authored(&self, expression: &str, remaining: &mut usize) -> Option<Authored> {
        if expression.len() > MAX_BYTES || self.scopes.iter().all(Scope::is_empty) {
            return None;
        }
        let mut left = remaining.checked_sub(expression.len() + 128)?;
        let mut commands = Scope::new();
        let mut pending = import::references(expression).collect::<BTreeSet<_>>();
        while let Some(name) = pending.pop_first() {
            if commands.contains_key(name) {
                continue;
            }
            if let Some(cmd) = self.scopes.iter().rev().find_map(|scope| scope.get(name)) {
                let Some(next) = left.checked_sub(
                    128 + name.len() + cmd.body.len() + cmd.default.as_ref().map_or(0, String::len),
                ) else {
                    *remaining = 0;
                    return None;
                };
                left = next;
                pending.extend(cmd.references());
                commands.insert(name.to_owned(), cmd.clone());
            }
        }
        if commands.is_empty() {
            return None;
        }
        *remaining = left;
        Some(Authored {
            expression: expression.to_owned(),
            definitions: Definitions {
                scopes: vec![commands],
                native: self.native,
                saved_native: Vec::new(),
            },
        })
    }
}
