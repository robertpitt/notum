//! First identify blocks and collect link definitions. Prose still borrows the
//! source at this point, so forward references need no second scan for markup.
use super::{
    Kind, MAX_COLUMNS, MAX_NODES, ParseError, Range, Read, References, Run, inline, markers::*,
};
use std::borrow::Cow;

pub(super) struct Node<'a> {
    pub span: Range<usize>,
    pub line: usize,
    pub form: Form<'a>,
}

pub(super) enum Form<'a> {
    Prose(Content<'a>),
    Heading(u8, Content<'a>),
    Code { math: bool, value: String },
    Html(String),
    Rule,
    Definition,
    Quote(Vec<Node<'a>>),
    Note(String, Vec<Node<'a>>),
    List(Option<usize>, Vec<Item<'a>>),
    Table(Vec<&'static str>, Vec<&'a str>),
}

pub(super) struct Item<'a> {
    pub span: Range<usize>,
    pub line: usize,
    pub checked: Option<bool>,
    pub children: Vec<Node<'a>>,
}

/// For multi-line paragraphs the start of a physical line can include an
/// indentation, list marker or blockquote prefix. Only the gaps need a map.
pub(super) struct Content<'a> {
    pub text: Cow<'a, str>,
    start: usize,
    gaps: Vec<(usize, usize)>,
    partial_tabs: Vec<usize>,
}

impl<'a> Content<'a> {
    pub fn new(source: &str, text: &'a str) -> Self {
        // text is always a slice of the supplied manuscript.
        let start = text.as_ptr().addr() - source.as_ptr().addr();
        Self {
            text: Cow::Borrowed(text),
            start,
            gaps: Vec::new(),
            partial_tabs: Vec::new(),
        }
    }

    pub fn span(&self, span: Range<usize>) -> Range<usize> {
        let offset = |at, start| {
            let n = self
                .gaps
                .partition_point(|&(i, _)| i < at || (start && i == at));
            if n == 0 || at == 0 {
                self.start
            } else {
                self.gaps[n - 1].1
            }
        };
        let from = span.start + offset(span.start, true);
        from..if span.is_empty() {
            from
        } else {
            span.end + offset(span.end, false)
        }
    }

    // A tab can span the end of a list/quote prefix. The ordinary inline
    // pass removes continuation indentation. In this rare case the final
    // authored whitespace byte still belongs to the text run.
    pub fn locate(&self, run: &mut Run) {
        if !self.partial_tabs.is_empty() && matches!(run.kind, Kind::Text) {
            let start = self
                .partial_tabs
                .partition_point(|&at| at + 1 < run.span.start);
            let mut from = run.span.start;
            let mut text = String::new();
            for &at in &self.partial_tabs[start..] {
                if at >= run.span.end {
                    break;
                }
                if from <= at {
                    text.push_str(&inline::decode(&self.text[from..at]));
                } else {
                    run.span.start = at;
                }
                text.push(self.text.as_bytes()[at] as char);
                from = at + 1;
            }
            if !text.is_empty() {
                text.push_str(&inline::decode(&self.text[from..run.span.end]));
                run.text = text;
            }
        }
        run.span = self.span(run.span.clone());
    }

    // Task syntax only applies to the start of the first paragraph of an item.
    // Consume one separator or a soft break, preserving a hard break for inline.
    fn task(&mut self) -> Option<bool> {
        let [
            b'[',
            c @ (b'x' | b'X' | b' '),
            b']',
            b' ' | b'\t' | b'\r' | b'\n',
            ..,
        ] = self.text.as_bytes()
        else {
            return None;
        };
        let checked = *c != b' ';
        let body = &self.text[3..];
        let trimmed = body.trim_start_matches(SPACE);
        let (skip, origin) = if trimmed.starts_with(['\n', '\r']) {
            if body.starts_with("  ") {
                (3, 3)
            } else {
                let eol = 1 + usize::from(trimmed.starts_with("\r\n"));
                let from = self.text.len() - trimmed.len() + eol;
                let leading = self.text[from..].trim_start_matches(SPACE);
                (self.text.len() - leading.len(), from)
            }
        } else {
            (4, 4)
        };
        for (idx, base) in &mut self.gaps {
            *idx = idx.saturating_sub(skip);
            *base += skip;
        }
        // A lazy continuation may retain indentation outside the marker.
        if skip > origin && !matches!(self.gaps.first(), Some((0, _))) {
            self.gaps.insert(0, (0, self.start + skip));
        }
        self.partial_tabs.retain_mut(|at| {
            if *at < skip {
                return false;
            }
            *at -= skip;
            true
        });
        self.start += origin;
        self.text = match std::mem::take(&mut self.text) {
            Cow::Borrowed(t) => Cow::Borrowed(&t[skip..]),
            Cow::Owned(mut t) => {
                t.drain(..skip);
                Cow::Owned(t)
            }
        };
        Some(checked)
    }
}

// This is an index into a validated <=16 MiB source. Strip container prefixes
// by advancing the start in place. Even a deeply nested quote needs one index.
struct Line {
    start: u32,
    end: u32,
    // A tab crossing a container boundary belongs to both levels.
    remaining: u8,
    lazy: bool,
}

struct Blocks<'a> {
    source: &'a str,
    lines: Vec<Line>,
    refs: References,
    count: usize,
    cells: usize,
}

pub(super) fn scan(source: &str) -> Read<(Vec<Node<'_>>, References)> {
    let mut lines = Vec::new();
    let mut start = if source.starts_with('\u{feff}') { 3 } else { 0 };
    while start < source.len() {
        let rest = &source[start..];
        let end = start + rest.find(['\n', '\r']).unwrap_or(rest.len());
        lines.push(Line {
            start: start as u32,
            end: end as u32,
            remaining: 0,
            lazy: false,
        });
        start = end + 1 + usize::from(source[end..].starts_with("\r\n"));
    }
    let end = lines.len();
    let mut blocks = Blocks {
        source,
        lines,
        refs: References::default(),
        count: 0,
        cells: 0,
    };
    let nodes = blocks.read(0..end, 0, 0)?;
    Ok((nodes, blocks.refs))
}

impl<'a> Blocks<'a> {
    fn text(&self, i: usize) -> &'a str {
        let l = &self.lines[i];
        &self.source[l.start as usize..l.end as usize]
    }

    fn strip(&mut self, i: usize, bytes: usize) {
        self.lines[i].start += bytes as u32;
        self.lines[i].remaining = 0;
    }

    fn prefix(&mut self, i: usize, bytes: usize, width: usize) {
        let remainder = if bytes != 0 && self.text(i).as_bytes()[bytes - 1] == b'\t' {
            (4 - width % 4) % 4
        } else {
            0
        };
        self.strip(i, bytes);
        self.lines[i].remaining = remainder as u8;
    }

    fn start(&self, i: usize) -> usize {
        let line = &self.lines[i];
        line.start as usize - usize::from(line.remaining > 0)
    }

    fn span(&self, i: usize, end: usize) -> Range<usize> {
        self.start(i)..self.lines[end - 1].end as usize
    }

    fn charge(&mut self, i: usize, depth: usize) -> Read<()> {
        self.count += 1;
        let msg = if depth > 128 {
            "Markdown nesting exceeds 128 levels"
        } else if self.count > MAX_NODES {
            "too many Markdown nodes"
        } else {
            return Ok(());
        };
        Err(ParseError::at(self.source, self.span(i, i + 1), msg))
    }

    fn content(&self, lines: Range<usize>, prose: bool) -> Content<'a> {
        let first = lines.start;
        let last = lines.end - 1;
        let mut start = self.start(first);
        let mut end = self.lines[last].end as usize;
        if prose {
            start += self.text(first).len() - self.text(first).trim_start_matches(SPACE).len();
            end -= self.text(last).len() - self.text(last).trim_end_matches(SPACE).len();
        }
        let mut gaps = Vec::new();
        let mut partial_tabs = Vec::new();
        let mut copy = String::new();
        let mut from = start;
        for i in first + 1..=last {
            let eol = self.lines[i - 1].end as usize;
            let next = eol
                + if self.source[eol..].starts_with("\r\n") {
                    2
                } else {
                    1
                };
            // Preserve indentation within inline code and math. The inline
            // reader can trim prose after it recognizes these runs.
            let row = self.start(i);
            if row > next {
                if gaps.is_empty() {
                    copy.reserve(end - start);
                }
                copy.push_str(&self.source[from..next]);
                gaps.push((copy.len(), row - copy.len()));
                from = row;
            }
            if prose && self.lines[i].remaining != 0 {
                let spaces = self.text(i).len() - self.text(i).trim_start_matches(SPACE).len();
                partial_tabs.push(copy.len() + row - from + spaces);
            }
        }
        let text = if gaps.is_empty() {
            Cow::Borrowed(&self.source[start..end])
        } else {
            copy.push_str(&self.source[from..end]);
            Cow::Owned(copy)
        };
        Content {
            text,
            start,
            gaps,
            partial_tabs,
        }
    }

    fn read(&mut self, range: Range<usize>, depth: usize, lists: usize) -> Read<Vec<Node<'a>>> {
        let mut nodes: Vec<Node<'a>> = Vec::new();
        let end = range.end;
        let mut i = range.start;
        let mut adjacent = false;
        let mut container_end = None;
        while i < end {
            let line = self.text(i);
            if blank(line) {
                adjacent = false;
                i += 1;
                continue;
            }
            self.charge(i, depth + 1)?;
            let first = i;
            let mut start = self.start(i);
            let mut include_ending = false;
            // Link definitions are consumed at the front of a paragraph.
            // The next line can only start a block that interrupts prose.
            let previous = nodes.last().filter(|_| adjacent).map(|n| &n.form);
            let after_definition = matches!(previous, Some(Form::Definition));
            let after_container = container_end == Some(i);
            let after_underline = matches!(previous, Some(Form::Heading(..)))
                && underline(self.text(i - 1)).is_some();
            let detached_underline =
                (after_definition || after_underline) && underline(line).is_some();
            adjacent = true;
            let remaining = self.lines[i].remaining as usize;
            let (width, offset) = indentation(line, 4 - remaining);
            let text = if width + remaining >= 4 {
                ""
            } else {
                &line[offset..]
            };
            let form = if text.is_empty() && !after_definition {
                let stop = if after_container { i + 1 } else { end };
                self.indented(&mut i, stop)
            } else if let Some(fence) = Fence::open(text) {
                let indent = line.len() - text.len();
                start += indent;
                i += 1;
                while i < end && !fence.closes(self.text(i)) {
                    let (_, off) = indentation(self.text(i), indent);
                    self.strip(i, off);
                    i += 1;
                }
                let value = if i > first + 1 {
                    self.content(first + 1..i, false).text.into_owned()
                } else {
                    String::new()
                };
                if i < end {
                    i += 1;
                } else {
                    include_ending = i == self.lines.len() && (!after_container || i > first + 1);
                }
                Form::Code {
                    math: fence.math,
                    value,
                }
            } else if let Some((n, body)) = atx(text) {
                i += 1;
                Form::Heading(n, Content::new(self.source, body))
            } else if rule(text) && !detached_underline {
                i += 1;
                Form::Rule
            } else if text.starts_with('>') {
                i = self.quote_end(i, end);
                Form::Quote(self.read(first..i, depth + 1, lists)?)
            } else if (!after_definition
                || container_end.is_some_and(|n| i == n + 1)
                || interrupts(line))
                && let Some(marker) = list_marker(line)
            {
                if lists >= 8 {
                    return Err(ParseError::at(
                        self.source,
                        self.span(i, i + 1),
                        "maximum eight list levels",
                    ));
                }
                self.list(&mut i, end, marker, depth, lists)?
            } else if let Some((name, body)) = footnote(text) {
                let id = inline::identifier(name);
                self.refs.notes.insert(id.clone());
                self.strip(i, line.len() - body.trim_start_matches(SPACE).len());
                i = self.continuation(i, end, 4, false);
                Form::Note(id, self.read(first..i, depth + 1, lists)?)
            } else if let Some((next, label, url)) = self.definition(i, end, text) {
                self.refs
                    .links
                    .entry(inline::identifier(&label))
                    .or_insert_with(|| inline::decode(url));
                i = next;
                Form::Definition
            } else if let Some(close) = html(text, after_definition) {
                let mut open = !close.is_empty();
                while i < end && (!close.is_empty() || !blank(self.text(i))) {
                    let row = self.text(i);
                    i += 1;
                    if !close.is_empty()
                        && row
                            .as_bytes()
                            .windows(close.len())
                            .any(|w| w.eq_ignore_ascii_case(close.as_bytes()))
                    {
                        open = false;
                        break;
                    }
                }
                let mut value = self.content(first..i, false).text.into_owned();
                include_ending =
                    open && i == self.lines.len() && (!after_container || i > first + 1);
                if include_ending {
                    value.push_str(&self.source[self.lines[i - 1].end as usize..]);
                }
                Form::Html(value)
            } else if let Some(align) = self.table(i, end) {
                i += 2;
                while i < end && table_row(self.text(i)) {
                    i += 1;
                }
                self.cells += (i - first - 1) * align.len();
                if self.cells > 65_536 || align.len() > MAX_COLUMNS {
                    return Err(ParseError::at(
                        self.source,
                        self.span(first, i),
                        "table exceeds column or cell limit",
                    ));
                }
                let rows = (first..i)
                    .filter(|&n| n != first + 1)
                    .map(|n| self.text(n))
                    .collect();
                Form::Table(align, rows)
            } else {
                self.paragraph(&mut i, end, after_container, detached_underline)
            };
            // An unterminated verbatim block consumes the final newline.
            // Its containing list item or note must cover the same range.
            if include_ending {
                self.lines[i - 1].end = self.source.len() as u32;
            }
            if matches!(form, Form::Quote(_) | Form::List(..) | Form::Note(..)) {
                container_end = Some(i);
            }
            nodes.push(Node {
                span: start..self.lines[i - 1].end as usize,
                line: first + 1,
                form,
            });
        }
        Ok(nodes)
    }

    fn indented(&mut self, at: &mut usize, end: usize) -> Form<'a> {
        let first = *at;
        let mut i = first;
        let mut last = i;
        while i < end {
            let row = self.text(i);
            let remaining = self.lines[i].remaining as usize;
            let (width, off) = indentation(row, 4 - remaining);
            if width + remaining >= 4 {
                last = i;
            } else if !blank(row) {
                break;
            }
            self.strip(i, off);
            i += 1;
        }
        i = last + 1;
        *at = i;
        let value_end = i - usize::from(self.text(last).is_empty());
        Form::Code {
            math: false,
            value: self.content(first..value_end, false).text.into_owned(),
        }
    }

    fn quote_end(&mut self, mut i: usize, end: usize) -> usize {
        let mut fence: Option<Fence> = None;
        while i < end {
            if let Some(off) = quoted(self.text(i)) {
                self.prefix(i, off, off);
                let body = self.text(i);
                if let Some(open) = &fence {
                    if open.closes(body) {
                        fence = None;
                    }
                } else {
                    fence = unindent(body).and_then(Fence::open);
                }
            } else if fence.is_some() || !self.lazy(i) {
                break;
            } else {
                self.lines[i].lazy = true;
            }
            i += 1;
        }

        i
    }

    fn paragraph(
        &self,
        at: &mut usize,
        end: usize,
        after_container: bool,
        detached_underline: bool,
    ) -> Form<'a> {
        let first = *at;
        let mut i = first + 1;
        let mut level = None;
        while i < end {
            let line = self.text(i);
            if blank(line) {
                break;
            }
            // A complete container permits a fresh list with any ordinal.
            // An underline with no paragraph above it is literal prose, but
            // a new block like a definition can still start on the next line.
            if i == first + 1 && (after_container || detached_underline) {
                if list_marker(line).is_some() {
                    break;
                }
                if detached_underline
                    && unindent(line).is_none_or(|text| {
                        html(text, false).is_some() || self.definition(i, end, text).is_some()
                    })
                {
                    break;
                }
            }
            if !self.lines[i].lazy {
                level = underline(line);
            }
            if level.is_some() || interrupts(line) || self.table(i, end).is_some() {
                break;
            }
            i += 1;
        }
        let body = self.content(first..i, true);
        *at = i + usize::from(level.is_some());
        if let Some(level) = level {
            Form::Heading(level, body)
        } else {
            Form::Prose(body)
        }
    }

    fn table(&self, i: usize, end: usize) -> Option<Vec<&'static str>> {
        if i + 1 >= end || self.lines[i].lazy || self.lines[i + 1].lazy {
            return None;
        }
        alignment(self.text(i), self.text(i + 1))
    }

    // Paragraph continuation lines may omit a container marker. Blank lines
    // and a new block close the container unless explicitly nested.
    fn lazy(&self, i: usize) -> bool {
        let row = self.text(i);
        let prev = self.text(i - 1);
        !blank(row)
            && !blank(prev)
            && !interrupts(row)
            && list_marker(row).is_none()
            && !unindent(row).is_some_and(|t| html(t, false).is_some())
            && (self.lines[i - 1].lazy
                || unindent(prev)
                    .is_some_and(|t| atx(t).is_none() && !rule(t) && Fence::open(t).is_none()))
    }

    fn continuation(&mut self, first: usize, end: usize, indent: usize, list: bool) -> usize {
        let mut i = first + 1;
        if list && blank(self.text(first)) && i < end && blank(self.text(i)) {
            return i;
        }
        while i < end {
            let row = self.text(i);
            if self.lines[i].lazy {
                i += 1;
                continue;
            }
            let remaining = self.lines[i].remaining as usize;
            let need = indent.saturating_sub(remaining);
            let (width, off) = indentation(row, need);
            if need == 0 {
                self.lines[i].remaining -= indent as u8;
            } else if width >= need {
                self.prefix(i, off, need);
            } else if !blank(row) {
                if !self.lazy(i) {
                    break;
                }
                self.lines[i].lazy = true;
            }
            i += 1;
        }
        i
    }

    fn list(
        &mut self,
        at: &mut usize,
        end: usize,
        mut marker: Marker,
        depth: usize,
        lists: usize,
    ) -> Read<Form<'a>> {
        let number = marker.number;
        let mut items = Vec::new();
        loop {
            let first = *at;
            self.charge(first, depth + 2)?;
            let start = self.start(first);
            let indent = marker.indent + self.lines[first].remaining as usize;
            self.prefix(first, marker.offset, marker.indent);
            let mut i = self.continuation(first, end, indent, true);
            let mut children = self.read(first..i, depth + 2, lists + 1)?;
            let span = start..self.lines[i - 1].end as usize;
            let checked = match children.first_mut() {
                Some(Node {
                    form: Form::Prose(content),
                    ..
                }) => content.task(),
                _ => None,
            };
            items.push(Item {
                span,
                line: first + 1,
                checked,
                children,
            });
            *at = i;
            while i < end && blank(self.text(i)) {
                i += 1;
            }
            if i >= end {
                break;
            }
            let Some(next) = list_marker(self.text(i)) else {
                break;
            };
            if next.delimiter != marker.delimiter || rule(self.text(i).trim_start_matches(SPACE)) {
                break;
            }
            *at = i;
            marker = next;
        }
        Ok(Form::List(number, items))
    }

    fn definition(
        &self,
        mut i: usize,
        end: usize,
        line: &'a str,
    ) -> Option<(usize, String, &'a str)> {
        let mut label = line.strip_prefix('[')?;
        let mut joined = String::new();
        let mut rest = loop {
            let mut escaped = false;
            let mut close = None;
            for (index, ch) in label.char_indices().take(1000) {
                if !escaped && ch == '[' {
                    return None;
                }
                if !escaped && ch == ']' {
                    close = Some(index);
                    break;
                }
                escaped = !escaped && ch == '\\';
            }
            if let Some(index) = close {
                joined.push_str(&label[..index]);
                break label[index + 1..]
                    .strip_prefix(':')?
                    .trim_start_matches(SPACE);
            }
            if joined.len() + label.len() >= 4 * 999 || i + 1 >= end || blank(self.text(i + 1)) {
                return None;
            }
            joined.push_str(label);
            joined.push(' ');
            i += 1;
            label = self.text(i).trim_start_matches(SPACE);
        };
        if joined.trim().is_empty() || joined.chars().count() > 999 {
            return None;
        }
        if rest.is_empty() {
            i += 1;
            if i >= end {
                return None;
            }
            rest = self.text(i).trim_start_matches(SPACE);
        }
        let (url, tail) = destination(rest)?;
        let title = tail.trim_start_matches(SPACE);
        if !title.is_empty() {
            if title.len() == tail.len() {
                return None;
            }
            i = self.title(i, end, title)?;
        } else if i + 1 < end
            && let Some(last) = self.title(i + 1, end, self.text(i + 1).trim_start_matches(SPACE))
        {
            i = last;
        }
        Some((i + 1, joined, url))
    }

    fn title(&self, mut i: usize, end: usize, line: &str) -> Option<usize> {
        let open @ (b'\'' | b'"' | b'(') = *line.as_bytes().first()? else {
            return None;
        };
        let close = if open == b'(' { b')' } else { open };
        let mut body = &line[1..];
        loop {
            let mut escape = false;
            for (j, b) in body.bytes().enumerate() {
                if !escape && b == close {
                    return blank(&body[j + 1..]).then_some(i);
                }
                if !escape && b == open {
                    return None;
                }
                escape = b == b'\\' && !escape;
            }
            i += 1;
            if i >= end || blank(self.text(i)) {
                return None;
            }
            body = self.text(i);
        }
    }
}

fn destination(text: &str) -> Option<(&str, &str)> {
    let angle = text.starts_with('<');
    let mut depth = 0;
    let mut escaped = false;
    let mut last = text.len();
    for (i, c) in text.bytes().enumerate().skip(usize::from(angle)) {
        if !escaped {
            match c {
                b'<' if angle => return None,
                b'>' if angle => return Some((&text[1..i], &text[i + 1..])),
                b' ' | b'\t' if !angle => {
                    last = i;
                    break;
                }
                b'(' if !angle => depth += 1,
                b')' if !angle => {
                    depth -= 1;
                    if depth < 0 {
                        return None;
                    }
                }
                _ => (),
            }
        }
        escaped = c == b'\\' && !escaped;
    }
    (!angle && depth == 0 && last > 0).then(|| text.split_at(last))
}
