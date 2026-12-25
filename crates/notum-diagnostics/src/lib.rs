//! Source coordinates and structured diagnostics shared by Notum front ends.
#![forbid(unsafe_code)]
use std::{
    ops::Range,
    path::{Path, PathBuf},
};

/// An index within one SourceMap revision.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct FileId(pub usize);

impl FileId {
    pub fn span(self, range: Range<usize>) -> Span {
        Span { file: self, range }
    }
}

/// Half-open UTF-8 bytes, possibly empty for an insertion.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct Span {
    pub file: FileId,
    pub range: Range<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
    Information,
    Hint,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Label {
    pub span: Span,
    pub message: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Fix {
    pub span: Span,
    pub replacement: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Diagnostic {
    pub code: &'static str,
    pub primary: Span,
    pub message: String,
    pub severity: Severity,
    pub incomplete: bool,
    pub help: Option<String>,
    pub related: Vec<Label>,
    /// Suggestions for user review. Each edit is a separate alternative.
    pub fixes: Vec<Fix>,
}

impl Diagnostic {
    pub fn error(
        code: &'static str,
        file: FileId,
        range: Range<usize>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            code,
            primary: file.span(range),
            message: message.into(),
            severity: Severity::Error,
            incomplete: false,
            help: None,
            related: vec![],
            fixes: vec![],
        }
    }
    #[must_use]
    pub fn incomplete(mut self) -> Self {
        self.incomplete = true;
        self
    }
    #[must_use]
    pub fn help(mut self, text: impl Into<String>) -> Self {
        self.help = Some(text.into());
        self
    }
    #[must_use]
    pub fn fix(mut self, span: Span, replacement: impl Into<String>) -> Self {
        self.fixes.push(Fix {
            span,
            replacement: replacement.into(),
        });
        self
    }
    #[must_use]
    pub fn related(mut self, span: Span, message: impl Into<String>) -> Self {
        self.related.push(Label {
            span,
            message: message.into(),
        });
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Scalar,
    Utf16,
}

/// Zero-based line and column. For CLI output, add one to both scalar coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    pub line: usize,
    pub column: usize,
}

#[derive(Debug)]
struct Source {
    path: PathBuf,
    text: String,
    starts: Vec<usize>,
}

#[derive(Default, Debug)]
pub struct SourceMap {
    files: Vec<Source>,
}

impl SourceMap {
    pub fn add(&mut self, path: impl Into<PathBuf>, text: impl Into<String>) -> FileId {
        let id = FileId(self.files.len());
        let text = text.into();
        let starts = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(i, _)| i + 1))
            .collect();
        self.files.push(Source {
            path: path.into(),
            text,
            starts,
        });
        id
    }
    pub fn source(&self, id: FileId) -> Option<&str> {
        Some(&self.files.get(id.0)?.text)
    }
    pub fn path(&self, id: FileId) -> Option<&Path> {
        Some(&self.files.get(id.0)?.path)
    }
    pub fn slice(&self, span: &Span) -> Option<&str> {
        self.source(span.file)?.get(span.range.clone())
    }
    pub fn ids(&self) -> impl ExactSizeIterator<Item = FileId> {
        (0..self.files.len()).map(FileId)
    }
    /// Newline bytes are excluded. Both bytes of CRLF denote the end of the line.
    pub fn line(&self, id: FileId, line: usize) -> Option<&str> {
        let f = self.files.get(id.0)?;
        let start = *f.starts.get(line)?;
        let end = f
            .starts
            .get(line + 1)
            .copied()
            .map_or(f.text.len(), |x| x - 1);
        let s = &f.text[start..end];
        Some(if end < f.text.len() {
            s.strip_suffix('\r').unwrap_or(s)
        } else {
            s
        })
    }
    pub fn position(&self, id: FileId, offset: usize, encoding: Encoding) -> Option<Position> {
        let f = self.files.get(id.0)?;
        if !f.text.is_char_boundary(offset) {
            return None;
        }
        let line = f.starts.partition_point(|&s| s <= offset) - 1;
        let text = self.line(id, line)?;
        let prefix = &text[..text.len().min(offset - f.starts[line])];
        let column = match encoding {
            Encoding::Utf8 => prefix.len(),
            Encoding::Scalar => prefix.chars().count(),
            Encoding::Utf16 => prefix.encode_utf16().count(),
        };
        Some(Position { line, column })
    }
    /// Invalid UTF-8 boundaries, split surrogate pairs and out-of-line columns return None.
    pub fn offset(&self, id: FileId, pos: Position, encoding: Encoding) -> Option<usize> {
        let text = self.line(id, pos.line)?;
        let start = self.files[id.0].starts[pos.line];
        let mut remaining = pos.column;
        for (i, ch) in text.char_indices() {
            if remaining == 0 {
                return Some(start + i);
            }
            remaining = remaining.checked_sub(match encoding {
                Encoding::Utf8 => ch.len_utf8(),
                Encoding::Scalar => 1,
                Encoding::Utf16 => ch.len_utf16(),
            })?;
        }
        (remaining == 0).then_some(start + text.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coordinates_are_file_local_and_reject_partial_characters() {
        let mut files = SourceMap::default();
        let root = files.add("root", "one");
        let f = files.add("child", "ü😀e\u{301}\r\n終\n");
        let p = |column| Position { line: 0, column };
        for (enc, col) in [
            (Encoding::Utf8, 6),
            (Encoding::Scalar, 2),
            (Encoding::Utf16, 3),
        ] {
            assert_eq!(files.position(f, 6, enc), Some(p(col)));
            assert_eq!(files.offset(f, p(col), enc), Some(6));
            assert_eq!(files.position(f, 1, enc), None);
            assert_eq!(files.position(f, 9, enc), files.position(f, 10, enc));
            assert_eq!(
                files.offset(f, Position { line: 2, column: 0 }, enc),
                Some(15)
            );
        }
        assert_eq!(files.offset(f, p(2), Encoding::Utf16), None);
        assert_eq!(files.offset(f, p(1), Encoding::Utf8), None);
        assert_eq!(files.slice(&root.span(0..3)), Some("one"));
        assert_eq!(files.slice(&f.span(2..6)), Some("😀"));
        assert_eq!(files.line(f, 1), Some("終"));
        assert_eq!(files.source(FileId(99)), None);
    }
}
