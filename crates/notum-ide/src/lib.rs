//! Contextual editor completions for a single analysed Notum revision.
//! No I/O, document layout or reparse takes place during a query.
#![forbid(unsafe_code)]

mod arguments;
pub mod authoring;
mod expansion;
pub mod navigation;
pub use expansion::Expansion;
mod math;
mod program;
pub use program::{CommandHelp, command_help};
mod shortcuts;
mod theme;

use notum_analysis::{Analysis, SymbolKind};
use notum_diagnostics::FileId;
use notum_schema::{Context, commands};
use notum_syntax::{Command, Mode, TokenKind, Tree};
use std::ops::Range;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CompletionKind {
    Command,
    Option,
    Value,
    Unit,
    Symbol(SymbolKind),
    Math,
    Expression,
}

/// Apply either the plain insertion or the snippet to the same byte range.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Completion {
    pub kind: CompletionKind,
    pub label: String,
    pub detail: String,
    /// Half-open UTF-8 bytes in the queried file and revision.
    pub replace: Range<usize>,
    pub insert_text: String,
    /// Optional alternative with numbered tab stops and a final ${0}.
    pub snippet: Option<String>,
}

impl Completion {
    fn new(
        kind: CompletionKind,
        label: impl Into<String>,
        detail: &str,
        replace: Range<usize>,
    ) -> Self {
        let label = label.into();
        Self {
            kind,
            label: label.clone(),
            detail: detail.into(),
            replace,
            insert_text: label,
            snippet: None,
        }
    }
}

/// Complete at a UTF-8 byte boundary. Unknown files and invalid offsets
/// return no candidates. Matching is case-sensitive and prefix based.
pub fn complete(analysis: &Analysis, file: FileId, offset: usize) -> Vec<Completion> {
    let (Some(source), Some(tree)) = (analysis.files.source(file), analysis.trees.get(file.0))
    else {
        return vec![];
    };
    if !source.is_char_boundary(offset) {
        return vec![];
    }
    let query = Query {
        analysis,
        file,
        offset,
        source,
        tree,
    };
    let mut items = query.candidates();
    // Stable sorting keeps local definitions ahead of fallback spellings.
    items.sort_by(|a, b| a.label.cmp(&b.label));
    items.dedup_by(|a, b| a.label == b.label);
    items
}

struct Query<'a> {
    analysis: &'a Analysis,
    file: FileId,
    offset: usize,
    source: &'a str,
    tree: &'a Tree,
}

fn covers(range: &Range<usize>, offset: usize) -> bool {
    range.start <= offset && offset <= range.end
}

impl<'a> Query<'a> {
    fn word(&self, allowed: impl Fn(char) -> bool) -> Range<usize> {
        let left = self.source[..self.offset].trim_end_matches(&allowed).len();
        let right =
            self.source.len() - self.source[self.offset..].trim_start_matches(allowed).len();
        left..right
    }

    fn parent(&self, cmd: &Command) -> Option<&'a Command> {
        cmd.parent.map(|i| &self.tree.commands[i])
    }

    fn name(&self, cmd: &Command) -> &'a str {
        &self.source[cmd.name.clone()]
    }

    fn option(&self, cmd: &Command, name: &str) -> Option<&'a str> {
        cmd.args.iter().find_map(|arg| {
            let key = arg.name.as_ref()?;
            (&self.source[key.clone()] == name).then(|| &self.source[arg.value.clone()])
        })
    }

    fn context(&self, parent: Option<&Command>, at: usize) -> Context {
        let prefix = self.source[..at].rsplit('\n').next().unwrap_or_default();
        let block = prefix.trim().is_empty() || prefix.trim_end().ends_with('{');
        let mut container = parent;
        while let Some(c) =
            container.filter(|c| matches!(self.name(c), "with" | "if" | "else" | "for"))
        {
            container = self.parent(c);
        }
        if let Some(c) = container
            .filter(|c| matches!(self.name(c), "draw" | "graph" | "group" | "plot" | "chart"))
        {
            return notum_analysis::context(Some(self.name(c)), block);
        }
        notum_analysis::context(parent.map(|c| self.name(c)), block)
    }

    fn candidates(&self) -> Vec<Completion> {
        let offset = self.offset;
        let token = offset
            .checked_sub(1)
            .and_then(|pos| self.tree.token_at(pos));
        let mode = token.map_or(Mode::Document, |t| t.mode);
        let kind = token.map(|t| t.kind);
        if matches!(mode, Mode::Bibliography | Mode::Data) || kind == Some(TokenKind::Comment) {
            return vec![];
        }
        let command = self.tree.command_at(offset);
        if mode == Mode::Math || kind == Some(TokenKind::MathCommand) {
            if let Some(cmd) = command
                && self.name(cmd) == "define"
                && let Some(values) = self.math_parameters(cmd)
            {
                return values;
            }
            return self.math();
        }
        let style = command
            .is_some_and(|c| matches!(self.name(c), "template" | "style" | "master" | "theme"));
        if mode == Mode::Code && !style {
            if kind == Some(TokenKind::FencedCode)
                && token.is_some_and(|t| offset == t.span.start + 3)
                && notum_syntax::shortcuts::is_fence(&self.source[offset - 3..offset])
            {
                return self.shortcuts(Mode::Document).unwrap_or_default();
            }
            return vec![];
        }
        if let Some(t) = token
            && mode != Mode::Notation
            && let Some(items) = self.program(t, command)
        {
            return items;
        }
        if let Some(cmd) = command
            && cmd.arguments.as_ref().is_some_and(|r| covers(r, offset))
        {
            return self.arguments(cmd);
        }
        if kind == Some(TokenKind::String) {
            return vec![];
        }
        if matches!(mode, Mode::Document | Mode::Inline)
            && let Some(items) = self.shortcuts(mode)
        {
            return items;
        }
        if kind == Some(TokenKind::Citation) {
            let key = self.word(|c| c.is_alphanumeric() || "_-.:".contains(c));
            return if self.source[..key.start].ends_with('@') {
                self.symbols(SymbolKind::Citation, key, None, false)
            } else {
                vec![]
            };
        }
        if matches!(kind, Some(TokenKind::Name | TokenKind::At))
            && let Some(cmd) = self.tree.command_at(offset - 1)
            && covers(&cmd.name, offset)
        {
            let name = cmd.span.start..cmd.name.end;
            let context = self.context(self.parent(cmd), name.start);
            let prefix = &self.source[name.start + 1..offset];
            let suffix = self.source[name.end..].trim_start_matches([' ', '\t']);
            // A paragraph may start with an inline command. Rich table
            // cells can also mix table-specific and inline commands.
            let inline = matches!(
                context,
                Context::Document | Context::Body | Context::Box | Context::Table
            );
            let mut items: Vec<_> = commands(context)
                .chain(commands(Context::Inline).filter(|_| inline))
                .filter(|c| c.name.starts_with(prefix))
                .map(|c| {
                    let label = format!("@{}", c.name);
                    let mut item = Completion::new(
                        CompletionKind::Command,
                        label,
                        c.description,
                        name.clone(),
                    );
                    if !suffix.starts_with(['(', '{']) && c.snippet != item.label {
                        item.snippet = Some(c.snippet.to_owned());
                    }
                    item
                })
                .collect();
            if context != Context::Inline && mode != Mode::Notation {
                items.extend(self.components(name));
            }
            return items;
        }
        if mode == Mode::Graph {
            let node = self.word(|c| c.is_ascii_alphanumeric() || c == '_');
            return self.symbols(SymbolKind::Node, node, None, false);
        }
        vec![]
    }

    fn symbols(
        &self,
        kind: SymbolKind,
        range: Range<usize>,
        owner: Option<&str>,
        quoted: bool,
    ) -> Vec<Completion> {
        let prefix = self.source[range.start..self.offset].trim_start_matches('"');
        let mut matches: Vec<_> = self
            .analysis
            .visible(self.file, self.offset)
            .filter(|s| {
                s.kind == kind
                    && !s.name.is_empty()
                    && s.name.starts_with(prefix)
                    && (s.span.file != self.file || s.span.range != range)
                    && (!quoted || !s.name.contains(['"', '\r', '\n']))
                    && (kind != SymbolKind::Column
                        || owner.is_some() && owner == s.owner.as_deref())
            })
            .collect();
        // A bare [# can match every label. Sort references and discard
        // duplicates before allocating the strings for each suggestion.
        matches.sort_by(|a, b| a.name.cmp(&b.name));
        matches.dedup_by(|a, b| a.name == b.name);
        matches
            .into_iter()
            .map(|s| {
                let detail = s.owner.as_deref().unwrap_or(match kind {
                    SymbolKind::Citation => "Citation key",
                    SymbolKind::Label => "Document label",
                    SymbolKind::Node => "Graph node",
                    SymbolKind::Point => "Drawing point",
                    SymbolKind::Dataset => "Dataset",
                    _ => "Document symbol",
                });
                Completion {
                    kind: CompletionKind::Symbol(kind),
                    label: s.name.clone(),
                    detail: detail.into(),
                    replace: range.clone(),
                    insert_text: if quoted {
                        format!("\"{}\"", s.name)
                    } else {
                        s.name.clone()
                    },
                    snippet: None,
                }
            })
            .collect()
    }
}
