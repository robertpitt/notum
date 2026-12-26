//! Source slices and an inverse map for the expanded revision.
use super::{Error, Result};
use std::ops::Range;

pub(crate) const MAX_BYTES: usize = 16 << 20;

#[derive(Debug)]
struct Piece {
    start: usize,
    original: Range<usize>,
    exact: bool,
}

/// Generated source plus the original location of each piece.
#[derive(Debug, Default)]
pub struct Expansion {
    pub text: String,
    pieces: Vec<Piece>,
    pub(crate) original_len: usize,
    // Expanded byte offsets remain stable when composing source maps.
    pub(crate) paged_entries: Vec<(usize, u8)>,
}

impl Expansion {
    /// Heading level for a generated paragraph with a printed page locator.
    /// The offset is in the expanded text, before mapping to the authored call.
    pub fn outline_level(&self, offset: usize) -> Option<u8> {
        let i = self
            .paged_entries
            .binary_search_by_key(&offset, |&(at, _)| at)
            .ok()?;
        Some(self.paged_entries[i].1)
    }

    /// Compose a second expansion with the authored shortcut revision. A
    /// copied fragment can cross any number of shorthand edits, including
    /// when a loop copies the same source multiple times.
    pub(crate) fn compose(&self, next: Self) -> Result<Self> {
        if let [piece] = self.pieces.as_slice()
            && piece.exact
            && piece.original == (0..self.original_len)
        {
            return Ok(next);
        }
        let mut mapped = Self {
            text: String::with_capacity(next.text.len()),
            pieces: Vec::with_capacity(next.pieces.len()),
            original_len: self.original_len,
            paged_entries: next.paged_entries,
        };
        for (i, piece) in next.pieces.iter().enumerate() {
            if piece.exact {
                self.copy_into(piece.original.clone(), &mut mapped)?;
            } else {
                let end = next.pieces.get(i + 1).map_or(next.text.len(), |p| p.start);
                mapped.write(
                    &next.text[piece.start..end],
                    self.original_span(piece.original.clone()),
                    false,
                )?;
            }
        }
        Ok(mapped)
    }

    /// Map copied text byte-for-byte. Generated values select their authored
    /// interpolation, rewritten headers select their invocation, and component
    /// output selects the call. The caller body has its own precise mapping.
    pub fn original_span(&self, span: Range<usize>) -> Range<usize> {
        let start = span.start.min(self.text.len());
        if start == self.text.len() {
            return self.original_len..self.original_len;
        }
        let next = self.pieces.partition_point(|p| p.start <= start);
        let first = &self.pieces[next - 1];
        let left = if first.exact {
            first.original.start + (start - first.start)
        } else {
            first.original.start
        };
        let end = span.end.min(self.text.len());
        if end <= start {
            return left..left;
        }
        // Most tokens are wholly inside one copied or generated piece.
        // Only search again if the half-open range crosses a boundary.
        let last = if self.pieces.get(next).is_some_and(|p| p.start < end) {
            let tail = &self.pieces[next..];
            &tail[tail.partition_point(|p| p.start < end) - 1]
        } else {
            first
        };
        let right = if last.exact {
            last.original.start + (end - last.start)
        } else {
            last.original.end
        };
        if right < left {
            return first.original.clone();
        }
        left..right
    }

    /// Preserve the existing provenance of an untouched interval when a
    /// second pass replaces an outline with generated links.
    pub(crate) fn copy_into(&self, range: Range<usize>, output: &mut Self) -> Result<()> {
        if range.is_empty() {
            return Ok(());
        }
        let first = self.pieces.partition_point(|p| p.start <= range.start) - 1;
        for (i, piece) in self.pieces.iter().enumerate().skip(first) {
            if piece.start >= range.end {
                break;
            }
            let start = piece.start.max(range.start);
            let end = self
                .pieces
                .get(i + 1)
                .map_or(range.end, |next| next.start.min(range.end));
            let original = if piece.exact {
                let from = piece.original.start + (start - piece.start);
                from..from + (end - start)
            } else {
                piece.original.clone()
            };
            output.write(&self.text[start..end], original, piece.exact)?;
        }
        Ok(())
    }

    pub(crate) fn write(&mut self, text: &str, original: Range<usize>, exact: bool) -> Result<()> {
        if text.is_empty() {
            return Ok(());
        }
        if self.text.len() + text.len() > MAX_BYTES || self.pieces.len() >= 262144 {
            return Err(Error::new(
                original,
                "expanded manuscript exceeds 16 MiB or 262144 source pieces",
            ));
        }
        let start = self.text.len();
        self.text.push_str(text);
        if let Some(previous) = self.pieces.last_mut()
            && previous.exact == exact
        {
            if exact && previous.original.end == original.start {
                previous.original.end = original.end;
                return Ok(());
            }
            if !exact && previous.original == original {
                return Ok(());
            }
        }
        self.pieces.push(Piece {
            start,
            original,
            exact,
        });
        Ok(())
    }
}

/// All scanner fragments borrow the original buffer, even empty slices.
pub(crate) fn span(source: &str, part: &str) -> Range<usize> {
    let i = part.as_ptr() as usize - source.as_ptr() as usize;
    i..i + part.len()
}

pub(crate) fn identifier(input: &str) -> &str {
    let length = input
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
        .count();
    &input[..length]
}

pub(crate) fn is_name(input: &str) -> bool {
    input
        .as_bytes()
        .first()
        .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
        && input.len() <= 64
        && identifier(input) == input
}

pub(crate) use notum_syntax::program::delimiter;

pub(crate) fn raw_body(name: &str) -> bool {
    matches!(name, "code" | "literal" | "sources" | "math" | "equation")
}

/// Skip a nested header's expression syntax. In literal bodies even text
/// resembling a declaration must retain the raw brace rules.
fn nested_end(input: &str, at: usize) -> Option<usize> {
    let after = &input[at + 1..];
    let name = identifier(after);
    let tail = &after[name.len()..];
    if name != "literal"
        && !input[..at]
            .trim_end_matches([' ', '\t', '\r'])
            .ends_with(['{', '}', '\n'])
    {
        return Some(at);
    }
    let start = at + 1 + name.len();
    if matches!(name, "let" | "fn") {
        let line = tail.split(['\n', '\r']).next().unwrap();
        return Some(start + delimiter(line, b'}').unwrap_or(line.len()));
    }
    if matches!(name, "if" | "for") {
        return Some(start + delimiter(tail, b'{')?);
    }
    let rest = if let Some(args) = tail.trim_start().strip_prefix('(') {
        &args[delimiter(args, b')')? + 1..]
    } else {
        tail
    };
    let next = rest.trim_start();
    if raw_body(name) && next.starts_with('{') {
        return Some(input.len() - next.len() + body_end(next, false)? + 1);
    }
    // Retain line endings so the next line can start a comment.
    Some(input.len() - rest.len())
}

/// The first '{' is included in the input. Ordinary prose quotes are literal.
/// Scan each complete expression as a unit so its strings can contain braces.
pub(crate) fn body_end(input: &str, comments: bool) -> Option<usize> {
    let mut depth = 0;
    let mut escaped = false;
    let mut line_start = false;
    let mut comment = false;
    let mut scan_headers = comments;
    let mut next = 0;
    while let Some(&b) = input.as_bytes().get(next) {
        let i = next;
        next += 1;
        if b == b'\n' {
            line_start = true;
            comment = false;
            escaped = false;
            continue;
        }
        if comments && line_start && !b.is_ascii_whitespace() {
            comment = input[i..].starts_with("//");
            line_start = false;
        }
        if comment {
            continue;
        }
        if escaped {
            escaped = false;
            continue;
        }
        match b {
            b'\\' => escaped = true,
            b'@' if scan_headers => {
                // Fall back to brace counting on a damaged header, without
                // repeatedly scanning the remaining manuscript.
                if let Some(end) = nested_end(input, i) {
                    next = next.max(end);
                } else {
                    scan_headers = false;
                }
            }
            b'$' if scan_headers && input[i..].starts_with("${") => {
                if let Some(end) = delimiter(&input[i + 2..], b'}') {
                    next = i + 3 + end;
                } else {
                    scan_headers = false;
                }
            }
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}
