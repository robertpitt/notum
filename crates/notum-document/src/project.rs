//! Expand only directives reached by the native parser at a block boundary.
//! Each splice records its inverse for editor navigation and diagnostics.
use super::{
    Result,
    language::{ParsedPaper, parse_spanned},
};
use std::{borrow::Cow, ops::Range, path::Path, sync::Arc};

struct Splice {
    start: usize,
    old: usize,
    new: usize,
    name: String,
    line: usize,
    lines: usize,
}

pub struct Project<'a> {
    pub source: Cow<'a, str>,
    edits: Vec<Splice>,
}

/// Only an optional image may fall back to its caption. An explicit @figure
/// always goes through the asset loader, including when the file is absent.
fn missing(
    block: &super::language::Block,
    source: &str,
    dir: &Path,
    kind: super::SourceKind,
) -> bool {
    block.image.as_ref().is_some_and(|(name, _)| {
        (kind == super::SourceKind::Markdown
            || source
                .get(block.span.clone())
                .is_some_and(|s| s.starts_with("![")))
            && !notum_assets::has_project_file(dir, name)
    })
}

fn resolve_images(parsed: &mut ParsedPaper, source: &str, dir: &Path, kind: super::SourceKind) {
    for block in &mut parsed.paper.blocks {
        if missing(block, source, dir, kind) {
            block.image = None;
            block.alt = None;
            block.kind = "p".into();
        }
    }
}

impl<'a> Project<'a> {
    /// Markdown never executes Notum directives. A missing local image
    /// leaves the original alt text available in both output pipelines.
    pub fn parse_as(
        source: &'a str,
        dir: &Path,
        kind: super::SourceKind,
    ) -> Result<(Self, ParsedPaper)> {
        if kind == super::SourceKind::Notum {
            return Self::parse(source, dir);
        }
        let mut parsed = super::language::parse_markdown(source)?;
        resolve_images(&mut parsed, source, dir, kind);
        Ok((
            Self {
                source: Cow::Borrowed(source),
                edits: vec![],
            },
            parsed,
        ))
    }

    pub(super) fn resolve(
        revision: &'a super::Revision,
        dir: &Path,
    ) -> Result<(Self, Arc<ParsedPaper>)> {
        let source = revision.source();
        let kind = revision.kind();
        let root = match revision.parse() {
            Ok(parsed) => parsed,
            Err(error)
                if error.message == super::language::INCLUDE_DIRECTIVE
                    && kind == super::SourceKind::Notum =>
            {
                let (project, parsed) = Self::expand(source, dir, Some(error.clone()))?;
                return Ok((project, Arc::new(parsed)));
            }
            Err(error) => return Err(error.clone().into()),
        };
        // Missing artwork changes the logical block. Build an owned fallback
        // only in that case, keeping the shared AST independent of the directory.
        if source.contains("![")
            && root
                .paper
                .blocks
                .iter()
                .any(|b| missing(b, source, dir, kind))
        {
            let (project, parsed) = Self::parse_as(source, dir, kind)?;
            return Ok((project, Arc::new(parsed)));
        }
        Ok((
            Self {
                source: Cow::Borrowed(source),
                edits: vec![],
            },
            root.clone(),
        ))
    }

    pub fn has_includes(&self) -> bool {
        !self.edits.is_empty()
    }

    /// Positions in a child file select the outermost include in the editor.
    pub fn original_span(&self, mut span: Range<usize>) -> Range<usize> {
        for e in self.edits.iter().rev() {
            let back = |pos: usize, end: bool| {
                if pos <= e.start {
                    pos
                } else if pos >= e.start + e.new {
                    pos - e.new + e.old
                } else if end {
                    e.start + e.old
                } else {
                    e.start
                }
            };
            span = back(span.start, false)..back(span.end, true);
        }
        span
    }

    fn origin(&self, mut line: usize) -> (usize, Vec<(&str, usize)>) {
        let mut chain = Vec::new();
        for e in self.edits.iter().rev() {
            if line >= e.line + e.lines {
                line -= e.lines - 1
            } else if line >= e.line {
                chain.push((e.name.as_str(), line - e.line + 1));
                line = e.line;
            }
        }
        (line, chain)
    }

    pub fn parse(source: &'a str, dir: &Path) -> Result<(Self, ParsedPaper)> {
        Self::expand(source, dir, None)
    }

    fn expand(
        source: &'a str,
        dir: &Path,
        mut first_include: Option<super::language::ParseError>,
    ) -> Result<(Self, ParsedPaper)> {
        let mut project = Self {
            source: Cow::Borrowed(source),
            edits: vec![],
        };
        let mut work = 0;
        loop {
            // Stop at the first include, so definitions and forward references
            // have exactly the same scope as in a single manuscript. Cap the
            // cumulative reparse cost as well as depth and expanded size.
            work += project.source.len();
            if work > 256 << 20 {
                return Err("include expansion work limit exceeded".into());
            }
            let mut err = match first_include
                .take()
                .map_or_else(|| parse_spanned(&project.source), Err)
            {
                Ok(mut parsed) => {
                    resolve_images(&mut parsed, &project.source, dir, super::SourceKind::Notum);
                    if project.has_includes() {
                        for b in &mut parsed.paper.blocks {
                            if let Some(n) = b.line {
                                b.line = Some(project.origin(n).0)
                            }
                        }
                    }
                    return Ok((project, parsed));
                }
                Err(e) => e,
            };
            let (root, chain) = project.origin(err.line);
            let segment = &project.source[err.span.start..];
            let line = segment.split('\n').next().unwrap_or("");
            if err.message != super::language::INCLUDE_DIRECTIVE || !line.starts_with("@include") {
                if let Some((name, n)) = chain.first() {
                    err.message = format!("{name}:{n}:{}: {}", err.column, err.message);
                    err.column = 1;
                }
                err.line = root;
                err.span = project.original_span(err.span);
                return Err(err.into());
            }
            let name = line["@include".len()..]
                .trim()
                .strip_prefix('(')
                .and_then(|s| s.strip_suffix(')'))
                .map(str::trim)
                .map(|arg| {
                    arg.strip_prefix("path")
                        .and_then(|tail| tail.trim_start().strip_prefix(':'))
                        .map(str::trim_start)
                        .unwrap_or(arg)
                })
                .and_then(|s| s.strip_prefix('"'))
                .and_then(|s| s.strip_suffix('"'))
                .filter(|s| !s.contains('"') && !s.is_empty())
                .ok_or_else(|| {
                    format!("line {root}: expected @include(\"chapter.notum\") on its own line")
                })?;
            if chain.iter().any(|(p, _)| Path::new(p) == Path::new(name)) {
                return Err(format!("line {root}: include cycle at {name}").into());
            }
            if chain.len() >= 16 || project.edits.len() >= 128 {
                return Err(
                    format!("line {root}: include limit exceeded (16 levels, 128 files)").into(),
                );
            }
            let child = notum_assets::fragment(dir, name)
                .map_err(|e| format!("line {root}: {name}: {e}"))?;
            let child = child.trim_end_matches(['\n', '\r']);
            if project.source.len() - line.len() + child.len() > notum_assets::MAX_SOURCE {
                return Err(format!("line {root}: expanded manuscript exceeds 16 MiB").into());
            }
            let edit = Splice {
                start: err.span.start,
                old: line.len(),
                new: child.len(),
                name: name.into(),
                line: err.line,
                lines: 1 + child.bytes().filter(|b| *b == b'\n').count(),
            };
            project
                .source
                .to_mut()
                .replace_range(edit.start..edit.start + edit.old, child);
            project.edits.push(edit);
        }
    }
}
