//! One authored revision and its typed manuscript, independent of any output.
#![forbid(unsafe_code)]
pub use language::ParsedPaper;
pub use notum_assets::SourceKind;
pub use notum_parser as language;
pub use project::Project;
mod project;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

use notum_diagnostics::FileId;
use notum_syntax::{Snapshot, Tree};
use std::{
    path::Path,
    sync::{Arc, OnceLock},
};

mod delta;

enum Input {
    Notum(notum_program::Revision<'static>),
    Markdown(String),
    Oversized(String, SourceKind),
}

type Root = std::result::Result<Arc<ParsedPaper>, language::ParseError>;

/// Immutable source, recoverable authored syntax and lazy strict AST. The
/// root has no filesystem dependencies. Resolve them again on each build.
pub struct Revision {
    input: Input,
    root: OnceLock<Root>,
    reused: usize,
}

impl Revision {
    pub fn new(source: String, kind: SourceKind) -> Self {
        Self::build(source, kind, None)
    }

    /// Share exact hits, rebuild on a grammar change, or update the previous
    /// snapshot. The caller decides when a result becomes the current revision.
    pub fn update(
        previous: Option<&Arc<Self>>,
        source: impl Into<String> + AsRef<str>,
        kind: SourceKind,
    ) -> Arc<Self> {
        match previous.filter(|r| r.kind() == kind) {
            Some(old) if old.source() == source.as_ref() => old.clone(),
            Some(old) => Arc::new(old.revise(source.into())),
            None => Arc::new(Self::new(source.into(), kind)),
        }
    }

    /// Accept a complete UTF-8 buffer, including skipped intermediate edits.
    pub fn revise(&self, source: String) -> Self {
        Self::build(source, self.kind(), Some(self))
    }

    fn build(source: String, kind: SourceKind, previous: Option<&Self>) -> Self {
        let input = if source.len() > notum_assets::MAX_SOURCE {
            Input::Oversized(source, kind)
        } else {
            match kind {
                SourceKind::Notum => {
                    let syntax = match previous.and_then(Self::native) {
                        Some(old) => old.syntax().revise(source),
                        None => Snapshot::new(FileId(0), source),
                    };
                    Input::Notum(notum_program::Revision::new(syntax))
                }
                SourceKind::Markdown => Input::Markdown(source),
            }
        };
        let mut next = Self {
            input,
            root: OnceLock::new(),
            reused: 0,
        };
        if let Some(old) = previous
            && let Some(Ok(parsed)) = old.root.get()
            && let Some((updated, count)) = delta::splice(old.source(), parsed, next.source(), kind)
        {
            next.root = OnceLock::from(Ok(Arc::new(updated)));
            next.reused = count;
        }
        next
    }

    pub fn source(&self) -> &str {
        match &self.input {
            Input::Notum(r) => r.syntax().source(),
            Input::Markdown(s) | Input::Oversized(s, _) => s,
        }
    }

    pub fn kind(&self) -> SourceKind {
        match self.input {
            Input::Notum(_) => SourceKind::Notum,
            Input::Markdown(_) => SourceKind::Markdown,
            Input::Oversized(_, kind) => kind,
        }
    }

    pub fn native(&self) -> Option<&notum_program::Revision<'_>> {
        match &self.input {
            Input::Notum(r) => Some(r),
            _ => None,
        }
    }

    /// Markdown never executes Notum commands.
    pub fn tree(&self) -> Option<&Arc<Tree>> {
        self.native().map(|r| r.syntax().tree())
    }

    /// Number of typed blocks retained from the previous revision.
    pub fn reused_blocks(&self) -> usize {
        self.reused
    }

    /// Parse the root in memory. Includes require [Self::resolve].
    pub fn parse(&self) -> &Root {
        self.root.get_or_init(|| {
            match &self.input {
                Input::Notum(r) => language::parse_revision(r),
                Input::Markdown(s) | Input::Oversized(s, SourceKind::Markdown) => {
                    language::parse_markdown(s)
                }
                Input::Oversized(s, SourceKind::Notum) => language::parse_spanned(s),
            }
            .map(Arc::new)
        })
    }

    /// Expand includes and recheck optional artwork at the current root.
    pub fn resolve(&self, dir: &Path) -> Result<(Project<'_>, Arc<ParsedPaper>)> {
        Project::resolve(self, dir)
    }
}

/// Markdown headings in authored order, excluding literal code and examples.
pub fn markdown_headings(doc: &ParsedPaper) -> impl Iterator<Item = (usize, &str, &str)> {
    doc.paper
        .blocks
        .iter()
        .filter(|b| {
            matches!(
                b.kind.as_str(),
                "title" | "section" | "subsection" | "subsubsection"
            )
        })
        .map(|b| (b.span.start, b.kind.as_str(), b.text.as_str()))
}
