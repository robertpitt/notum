//! Immutable editor syntax. A restart point lies after a complete root-level
//! whitespace token, at a new line, outside all delimiters and embedded modes.
use super::*;
use std::{borrow::Cow, sync::Arc};

pub struct Snapshot<'s> {
    file: FileId,
    source: Cow<'s, str>,
    tree: Arc<Tree>,
    starts: Vec<usize>,
    scanned: Range<usize>,
}

impl<'s> Snapshot<'s> {
    pub fn new(file: FileId, source: impl Into<Cow<'s, str>>) -> Self {
        let source = source.into();
        let mut parser = Parser::new(file, &source, 0..source.len(), true);
        parser.content(None, 0);
        Self {
            file,
            scanned: 0..source.len(),
            tree: Arc::new(parser.tree),
            starts: parser.starts,
            source,
        }
    }

    pub fn source(&self) -> &str {
        &self.source
    }
    pub fn tree(&self) -> &Arc<Tree> {
        &self.tree
    }
    pub fn into_tree(self) -> Tree {
        Arc::unwrap_or_clone(self.tree)
    }

    /// Byte range scanned in this revision. Offsets in the suffix still
    /// move when the replacement has a different byte length.
    pub fn scanned(&self) -> Range<usize> {
        self.scanned.clone()
    }

    /// Accept a whole buffer, including when the editor coalesced several changes.
    pub fn revise(&self, source: String) -> Snapshot<'static> {
        match self.splice(&source) {
            Some((tree, starts, scanned)) => Snapshot {
                file: self.file,
                source: Cow::Owned(source),
                tree: Arc::new(tree),
                starts,
                scanned,
            },
            None => Snapshot::new(self.file, source),
        }
    }

    fn splice(&self, source: &str) -> Option<(Tree, Vec<usize>, Range<usize>)> {
        if !self.tree.diagnostics.is_empty() || self.starts.is_empty() {
            return None;
        }
        let old = self.source.as_bytes();
        let new = source.as_bytes();
        // The common ends need not be scalar boundaries. Only recorded
        // parser positions are ever used to slice the UTF-8 strings.
        let mut first = common(old, new);
        // A changed scalar may share leading bytes with the old value.
        // Restart before it, even if it became whitespace after a command.
        while !self.source.is_char_boundary(first) {
            first -= 1;
        }
        let last = old.len() - common_end(&old[first..], &new[first..]);
        let shift = new.len() as isize - old.len() as isize;
        let left = self.starts.partition_point(|&n| n < first);
        let start = self.starts[..left].last().copied().unwrap_or(0);
        // Include the next unchanged newline. Indentation can affect whether
        // the first token in the suffix starts a fence or a comment.
        let newline = old[last..]
            .iter()
            .position(|&b| b == b'\n')
            .map_or(old.len(), |i| last + i);
        let right = self.starts.partition_point(|&n| n <= newline);
        let until = self.starts.get(right).copied().unwrap_or(old.len());
        let end = until.checked_add_signed(shift)?;
        if start == 0 && end == new.len() {
            return None;
        }
        let mut p = Parser::new(self.file, source, start..end, true);
        p.content(None, 0);
        // A fence, interpolation or newly opened body may consume the old
        // boundary. Never splice into a different grammatical context.
        if p.pos != end
            || !p.tree.diagnostics.is_empty()
            || (end < new.len() && p.starts.last() != Some(&end))
        {
            return None;
        }
        let old = &self.tree;
        let a = old.tokens.partition_point(|t| t.span.start < start);
        let b = old.tokens.partition_point(|t| t.span.start < until);
        let size = a + p.tree.tokens.len() + old.tokens.len() - b;
        if size >= MAX_TOKENS {
            return None;
        }
        let mut tokens = Vec::with_capacity(size);
        tokens.extend_from_slice(&old.tokens[..a]);
        tokens.append(&mut p.tree.tokens);
        let move_span = |s: &mut Range<usize>| {
            s.start = s.start.strict_add_signed(shift);
            s.end = s.end.strict_add_signed(shift);
        };
        tokens.extend(old.tokens[b..].iter().cloned().map(|mut t| {
            move_span(&mut t.span);
            t
        }));
        let a = old.commands.partition_point(|c| c.span.start < start);
        let b = old.commands.partition_point(|c| c.span.start < until);
        let mut commands = Vec::with_capacity(a + p.tree.commands.len() + old.commands.len() - b);
        commands.extend_from_slice(&old.commands[..a]);
        commands.extend(p.tree.commands.into_iter().map(|mut c| {
            c.parent = c.parent.map(|n| n + a);
            c
        }));
        let base = commands.len();
        for mut c in old.commands[b..].iter().cloned() {
            c.parent = c.parent.map(|n| base + (n - b));
            move_span(&mut c.span);
            move_span(&mut c.name);
            for span in c.arguments.iter_mut().chain(&mut c.body) {
                move_span(span);
            }
            for arg in &mut c.args {
                if let Some(name) = &mut arg.name {
                    move_span(name);
                }
                move_span(&mut arg.value);
            }
            commands.push(c);
        }
        let mut starts = self.starts[..left].to_vec();
        starts.extend(p.starts);
        starts.extend(
            self.starts
                .iter()
                .skip(right + 1)
                .map(|n| n.strict_add_signed(shift)),
        );
        Some((
            Tree {
                tokens,
                commands,
                diagnostics: vec![],
            },
            starts,
            start..end,
        ))
    }
}

fn common(a: &[u8], b: &[u8]) -> usize {
    let mut i = 0;
    while i + 64 <= a.len().min(b.len()) && a[i..i + 64] == b[i..i + 64] {
        i += 64;
    }
    i + a[i..]
        .iter()
        .zip(&b[i..])
        .take_while(|(a, b)| a == b)
        .count()
}

fn common_end(a: &[u8], b: &[u8]) -> usize {
    let (mut i, mut j) = (a.len(), b.len());
    while i >= 64 && j >= 64 && a[i - 64..i] == b[j - 64..j] {
        i -= 64;
        j -= 64;
    }
    a.len() - i
        + a[..i]
            .iter()
            .rev()
            .zip(b[..j].iter().rev())
            .take_while(|(a, b)| a == b)
            .count()
}
