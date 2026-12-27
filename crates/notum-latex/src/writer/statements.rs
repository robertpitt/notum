//! Use known class environments where possible. Shared counters and explicit
//! tags retain the parser's exact printed labels and hyperlink destinations.
use crate::{Result, Template, escape};
use notum_model::{Block, Paper, StatementNumbering};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

pub(super) struct Statements<'a> {
    native: BTreeMap<&'a str, &'static str>,
    declarations: BTreeMap<&'static str, &'a str>,
}

impl<'a> Statements<'a> {
    pub fn new(paper: &'a Paper) -> Self {
        let mut native = BTreeMap::new();
        let mut declarations = BTreeMap::new();
        // A manual tag still consumes a number. Keep the whole affected
        // sequence fixed rather than silently renumbering subsequent links.
        let fixed: BTreeSet<_> = paper
            .blocks
            .iter()
            .filter_map(|b| b.statement.as_deref())
            .filter(|s| {
                s.numbering == StatementNumbering::Document
                    && (s.tag.is_some() || s.name != s.counter)
            })
            .map(|s| s.counter.as_str())
            .collect();
        for b in &paper.blocks {
            let Some(s) = b.statement.as_deref() else {
                continue;
            };
            if s.numbering != StatementNumbering::Document
                || s.counter != s.name
                || fixed.contains(s.counter.as_str())
            {
                continue;
            }
            // Never use arbitrary user-provided strings as environment names.
            let env = match s.name.as_str() {
                "Theorem" => "theorem",
                "Lemma" => "lemma",
                "Proposition" => "proposition",
                "Corollary" => "corollary",
                "Conjecture" => "conjecture",
                "Definition" => "definition",
                "Example" => "example",
                "Algorithm" => "algorithm",
                _ => continue,
            };
            native.insert(b.id.as_str(), env);
            declarations.insert(env, s.name.as_str());
        }
        Self {
            native,
            declarations,
        }
    }

    pub fn packages(&self, tex: &mut String, template: Template) -> Result<()> {
        for (&env, &name) in &self.declarations {
            // These classes already supply theorem families with their own
            // numbering conventions. Algorithm is a prose statement here.
            if matches!(template, Template::Acm | Template::Lncs) && env != "algorithm" {
                continue;
            }
            let upright = matches!(env, "definition" | "example" | "algorithm")
                && !matches!(template, Template::Ieee | Template::Lncs | Template::Acm);
            if upright {
                tex.push_str("\\theoremstyle{definition}\n");
            }
            writeln!(tex, "\\newtheorem{{{env}}}{{{name}}}")?;
            if upright {
                tex.push_str("\\theoremstyle{plain}\n");
            }
        }
        Ok(())
    }

    pub fn numbered(&self, b: &Block) -> bool {
        self.native.contains_key(b.id.as_str())
    }

    pub fn write(&self, tex: &mut String, b: &Block, body: &str) -> Result<()> {
        let id = &b.id;
        if let Some(env) = self.native.get(id.as_str()) {
            write!(tex, "\n\\begin{{{env}}}")?;
            if let Some(title) = b.statement.as_deref().and_then(|s| s.title.as_deref()) {
                // Protect a literal closing bracket inside an optional title.
                write!(tex, "[{{{}}}]", escape(title))?;
            }
            writeln!(tex, "\\label{{{id}}}\n{body}\n\\end{{{env}}}")?;
        } else {
            writeln!(
                tex,
                "\n\\phantomsection\\label{{{id}}}\\noindent\\textbf{{{}}} {body}",
                escape(b.prefix.trim_end())
            )?;
        }
        Ok(())
    }
}
