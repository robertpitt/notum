//! Analyse a revision without loading fonts, paginating or starting a renderer.
#![forbid(unsafe_code)]
use notum_diagnostics::{Diagnostic, FileId, SourceMap, Span};
use notum_document::{Revision, SourceKind};
use notum_syntax::Tree;
use std::{ops::Range, sync::Arc};
mod context;
mod lint;
mod math;
mod styles;
mod symbols;
mod validate;
pub use context::context;
mod program;
mod project;
pub use project::analyze_project;

#[derive(Debug, Clone, Copy, Eq, PartialEq, Hash)]
pub enum SymbolKind {
    Label,
    Citation,
    Dataset,
    Column,
    Math,
    Node,
    Point,
    Group,
    Style,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Symbol {
    pub name: String,
    pub kind: SymbolKind,
    pub span: Span,
    pub scope: Option<Span>,
    pub owner: Option<String>,
}

impl Symbol {
    // Electrical terminals become available after the command that creates them.
    fn available_before(&self, start: usize) -> bool {
        self.kind != SymbolKind::Point || self.owner.is_none() || self.span.range.end <= start
    }
}

#[derive(Debug, Default)]
pub struct Analysis {
    pub files: SourceMap,
    pub trees: Vec<Arc<Tree>>,
    pub symbols: Vec<Symbol>,
    pub references: Vec<Reference>,
    pub diagnostics: Vec<Diagnostic>,
    /// Visual settings on the expanded commands, mapped to authored spans.
    settings: Vec<(Span, String)>,
    headings: Vec<(usize, String, String)>,
}

/// Authored Notum heading shortcuts, excluding literal examples. Supply the
/// syntax tree for this exact source revision. No semantic analysis is needed.
pub fn authored_headings<'a>(
    source: &'a str,
    tree: &'a Tree,
) -> impl Iterator<Item = (usize, &'a str, &'a str)> {
    source.lines().filter_map(move |row| {
        let line = row.trim_start_matches([' ', '\t']);
        let (name, title) = notum_program::heading(line)?;
        let at = line.as_ptr() as usize - source.as_ptr() as usize;
        let token = tree.token_at(at)?;
        (token.mode == notum_syntax::Mode::Document
            && token.kind == notum_syntax::TokenKind::Text
            && token.span.start == at)
            .then_some((at, &name[1..], title))
    })
}

impl Analysis {
    /// Authored Markdown headings in this file, excluding literal examples.
    pub fn markdown_headings(&self, file: FileId) -> impl Iterator<Item = (usize, &str, &str)> {
        let tree = self.trees.get(file.0);
        let src = self.files.source(file).unwrap_or_default();
        self.headings
            .iter()
            .filter(move |_| file == FileId(0))
            .map(|(at, name, title)| (*at, name.as_str(), title.as_str()))
            .chain(
                tree.into_iter()
                    .flat_map(move |t| authored_headings(src, t)),
            )
    }

    pub fn visible(&self, file: FileId, offset: usize) -> impl Iterator<Item = &Symbol> {
        let start = self
            .trees
            .get(file.0)
            .and_then(|tree| tree.command_at(offset))
            .filter(|c| c.arguments.as_ref().is_some_and(|args| offset <= args.end))
            .map_or(offset, |c| c.span.start);
        self.symbols.iter().filter(move |s| {
            s.scope.as_ref().is_none_or(|scope| {
                scope.file == file && scope.range.start <= offset && offset <= scope.range.end
            }) && s.available_before(start)
        })
    }
}
#[derive(Debug, Clone, Eq, PartialEq)]
pub struct Reference {
    pub kind: SymbolKind,
    pub name: String,
    pub span: Span,
    pub target: Option<Span>,
    scope: Option<Span>,
    owner: Option<String>,
}

impl Reference {
    fn new(
        kind: SymbolKind,
        src: &str,
        file: FileId,
        r: Range<usize>,
        scope: Option<Span>,
        owner: Option<String>,
    ) -> Self {
        Self {
            kind,
            name: src[r.clone()].into(),
            span: file.span(r),
            scope,
            owner,
            target: None,
        }
    }
}

impl Analysis {
    pub fn definition_at(&self, file: FileId, offset: usize) -> Option<&Span> {
        self.references
            .iter()
            .find(|r| r.span.file == file && r.span.range.contains(&offset))?
            .target
            .as_ref()
    }
    fn finish(&mut self) {
        for file in self.files.ids() {
            let tree = &self.trees[file.0];
            let src = self.files.source(file).unwrap();
            self.diagnostics.extend(
                tree.diagnostics
                    .iter()
                    .take(128usize.saturating_sub(self.diagnostics.len()))
                    .cloned(),
            );
            styles::collect_settings(file, src, tree, &mut self.settings);
            symbols::collect(
                tree,
                src,
                file,
                &mut self.symbols,
                &mut self.references,
                &mut self.diagnostics,
            );
            validate::check(file, src, tree, &mut self.diagnostics, &mut self.references);
        }
        symbols::resolve(self);
        self.diagnostics.truncate(128);
        self.diagnostics
            .sort_by_key(|d| (d.primary.file, d.primary.range.start));
    }
    fn strict_error(&mut self, file: FileId, range: Range<usize>, message: String) {
        let tree = &self.trees[file.0];
        let command = tree.command_at(range.start);
        let duplicate = self.diagnostics.iter().any(|d| {
            if d.primary.file != file {
                return false;
            }
            let r = &d.primary.range;
            (r.end >= range.start && r.start <= range.end)
                || command.is_some_and(|c| {
                    let end = c.body.as_ref().map_or(c.span.end, |b| b.start);
                    range.start <= c.name.end
                        && ((c.span.start..=end).contains(&r.start)
                            || (matches!(d.code, "F0502" | "F0503") && c.span.contains(&r.start)))
                })
        });
        if !duplicate && self.diagnostics.len() < 128 {
            self.diagnostics
                .push(Diagnostic::error("F0501", file, range, message));
        }
        self.diagnostics
            .sort_by_key(|d| (d.primary.file, d.primary.range.start));
    }
}

/// Use the file's grammar for diagnostics. Only Notum manuscripts can
/// include other manuscripts or receive Notum-specific lint suggestions.
pub fn inspect(
    source: &str,
    base: &std::path::Path,
    kind: notum_assets::SourceKind,
    lint: bool,
) -> Analysis {
    inspect_revision(&Revision::new(source.into(), kind), base, lint)
}

/// Inspect the same root as layout. Dependencies are read afresh for this project.
pub fn inspect_revision(revision: &Revision, base: &std::path::Path, lint: bool) -> Analysis {
    if revision.kind() == SourceKind::Markdown {
        return markdown(revision);
    }
    let mut result = project::inspect_root(revision, base);
    if lint {
        let warnings = result.lint();
        result.diagnostics.extend(warnings);
        result
            .diagnostics
            .sort_by_key(|d| (d.primary.file, d.primary.range.start));
    }
    result
}

/// Inspect standalone Markdown without interpreting commands or reading files.
pub fn analyze_markdown(source: &str) -> Analysis {
    markdown(&Revision::new(source.into(), SourceKind::Markdown))
}

fn markdown(revision: &Revision) -> Analysis {
    let mut result = Analysis::default();
    let file = result.files.add("main.md", revision.source());
    result.trees.push(Arc::default());
    match revision.parse() {
        Ok(doc) => result.headings.extend(
            notum_document::markdown_headings(doc)
                .map(|(at, name, title)| (at, name.to_owned(), title.to_owned())),
        ),
        Err(e) => result.diagnostics.push(Diagnostic::error(
            "F0501",
            file,
            e.span.clone(),
            e.message.clone(),
        )),
    }
    result
}

/// Inspect unsaved text without reading any project dependencies.
pub fn analyze(source: &str) -> Analysis {
    analyze_revision(&Revision::new(source.into(), SourceKind::Notum))
}

/// Inspect this buffer without reading project dependencies.
pub fn analyze_revision(revision: &Revision) -> Analysis {
    if revision.kind() == SourceKind::Markdown {
        return markdown(revision);
    }
    let source = revision.source();
    let mut result = Analysis::default();
    let id = result.files.add("main.notum", source);
    let Some(native) = revision.native() else {
        result.trees.push(Arc::default());
        result.diagnostics.push(Diagnostic::error(
            "F0603",
            id,
            0..0,
            "manuscript exceeds 16 MiB",
        ));
        return result;
    };
    result.trees.push(native.syntax().tree().clone());
    if notum_parser::uses_program(source) {
        result.program(
            source,
            native.shared_expansion(),
            revision.parse().is_ok(),
            |range| id.span(range),
        );
        return result;
    }
    let parsed = revision.parse();
    result.finish();
    symbols::link_math(&mut result);
    if let Err(err) = parsed {
        math::recover(id, source, &result.trees[id.0], &mut result.diagnostics);
        result.strict_error(id, err.span.clone(), err.message.clone());
    }
    result
}

/// Extract a root byte position from the compiler's one-based line prefix.
/// A diagnostic without a known source location returns `None`.
pub fn compiler_location<'a>(files: &SourceMap, message: &'a str) -> Option<(usize, &'a str)> {
    use notum_diagnostics::{Encoding, Position};
    let (number, reason) = message.strip_prefix("line ")?.split_once(": ")?;
    let line = number.parse::<usize>().ok()?.checked_sub(1)?;
    let text = files.line(FileId(0), line)?;
    let column = text.len() - text.trim_start().len();
    let at = files.offset(FileId(0), Position { line, column }, Encoding::Utf8)?;
    Some((at, reason))
}
