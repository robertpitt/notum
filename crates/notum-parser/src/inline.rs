//! Resolve forward links after numbering. Typed inlines carry author intent.
use super::*;

// Collapse only author whitespace. Generated labels contain non-breaking spaces.
fn normalized(part: &str) -> String {
    let mut out = String::with_capacity(part.len());
    // Copy whole spans of unchanged text, including ordinary single spaces.
    let mut start = 0;
    let mut space = false;
    for (i, ch) in part.char_indices() {
        let whitespace = ch.is_whitespace();
        if whitespace && (space || ch != ' ') {
            out.push_str(&part[start..i]);
            if !space {
                out.push(' ');
            }
            start = i + ch.len_utf8();
        }
        space = whitespace;
    }
    out.push_str(&part[start..]);
    out
}

/// Calculate key positions in increasing order, visiting each byte at most once.
struct Positions {
    offset: usize,
    line: usize,
    column: usize,
}

impl Positions {
    fn key(&mut self, source: &str, key: &str, start: usize) -> CitationKey {
        for ch in source[self.offset..start].chars() {
            if ch == '\n' {
                self.line += 1;
                self.column = 1;
            } else {
                self.column += 1;
            }
        }
        self.offset = start;
        CitationKey {
            key: key.to_owned(),
            line: self.line,
            column: self.column,
            span: start..start + key.len(),
        }
    }
}

fn citation(
    source: &str,
    input: &str,
    positions: &mut Positions,
    occurrence: NodeId,
    budget: &mut Budget,
) -> Result<Cite> {
    let (group, page) = match input.split_once(',') {
        Some((key, p)) => {
            let page = p.trim().strip_prefix("p.").unwrap_or("").trim();
            if key.contains(';') || page.parse::<u32>().is_err() {
                return Err("use [@key, p. 12] for a page locator".into());
            }
            (key, Some(page.into()))
        }
        None => (input, None),
    };
    let mut keys = Vec::with_capacity(1);
    let mut targets = Vec::with_capacity(1);
    for item in group.split(';') {
        if keys.len() >= 256 {
            return Err("citation group exceeds 256 items".into());
        }
        if budget.keys >= 65_536 {
            return Err("too many citation keys (maximum 65536)".into());
        }
        budget.keys += 1;
        let key = item
            .trim()
            .strip_prefix('@')
            .filter(|k| valid_key(k))
            .ok_or("expected [@key] or [@one; @two]")?;
        keys.push(key.into());
        targets.push(positions.key(source, key, offset(source, key)));
    }
    Ok(Cite {
        keys,
        page,
        targets,
        occurrence,
    })
}

// Both substrings always borrow the same, immutable source revision.
// Pointer addresses yield an unambiguous byte position even for repeated text.
fn offset(source: &str, part: &str) -> usize {
    part.as_ptr() as usize - source.as_ptr() as usize
}

impl<'a> Parser<'a> {
    // Materialise note bodies before numbering later blocks. The normal inline
    // pass handles references, citations and math in the note's lexical scope.
    pub(super) fn inline_notes(
        &mut self,
        prose: &'a str,
        context: BlockContext,
        mut line: usize,
    ) -> Result<()> {
        let tree = notum_syntax::parse(notum_diagnostics::FileId(0), prose);
        let base = offset(self.source, prose);
        let mut previous = self.paper.blocks.last().unwrap().span.start;
        for cmd in tree.commands {
            if &prose[cmd.name] != "footnote" {
                continue;
            }
            let span = base + cmd.span.start..base + cmd.span.end;
            self.budget.error_position = Some(self.source.as_ptr() as usize + span.start);
            if context != BlockContext::Body || cmd.parent.is_some() {
                return Err("inline footnotes require an ordinary paragraph outside a box".into());
            }
            let body = cmd
                .body
                .filter(|_| cmd.arguments.is_none() && prose[cmd.span].ends_with('}'))
                .map(|r| prose[r].trim())
                .filter(|body| !body.is_empty())
                .ok_or("expected @footnote { text }")?;
            if self.paper.blocks.len() >= MAX_BLOCKS {
                return Err("too many blocks (maximum 32768)".into());
            }
            line += self.source[previous..span.start].matches('\n').count();
            previous = span.start;
            let n = self.counts.entry("footnote").or_default();
            *n += 1;
            self.budget.inline_notes.insert(span.start, (span.end, *n));
            self.bodies.push(body);
            self.paper.blocks.push(Block {
                kind: "footnote".into(),
                id: format!("footnote-{n}"),
                note: n.to_string(),
                inline_note: true,
                line: Some(line),
                node: NodeId(self.paper.blocks.len() + 1),
                span,
                ..Block::default()
            });
            self.budget.error_position = None;
        }
        Ok(())
    }
}

struct Runs<'a> {
    block: &'a mut Block,
    base: usize,
    next: &'a mut usize,
}
impl Runs<'_> {
    fn push(&mut self, start: usize, end: usize, kind: InlineKind) {
        self.block.inlines.push(Inline {
            id: NodeId(*self.next),
            format: InlineFormat::default(),
            span: self.base + start..self.base + end,
            kind,
        });
        *self.next += 1;
    }
    fn text(&mut self, input: &str, start: usize, end: usize) {
        if start < end {
            let value = normalized(&input[start..end]);
            self.block.text.push_str(&value);
            self.push(start, end, InlineKind::Text(value));
        }
    }
}

fn external(after: &str) -> Result<(usize, String, String)> {
    let (mut args, consumed) = Args::parse(after)?;
    let url = quoted(args.required()?)?;
    args.finish()?;
    if !valid_https(url) {
        return Err(
            "expected an absolute HTTPS URL without credentials (maximum 2048 bytes)".into(),
        );
    }
    let rest = after[consumed..].trim_start();
    let body = rest
        .strip_prefix('{')
        .ok_or("expected { label } after @link")?;
    let (label, tail) = body
        .split_once('}')
        .ok_or("missing closing brace after link label")?;
    let label = label.trim();
    if label.is_empty() || label.contains(['{', '\n', '\r']) {
        return Err("expected a single line of plain link text".into());
    }
    if label.split_whitespace().count() > 64 {
        return Err("link labels cannot exceed 64 words".into());
    }
    Ok((after.len() - tail.len(), url.into(), normalized(label)))
}

pub(super) fn lower(
    block: &mut Block,
    input: &str,
    labels: &BTreeMap<String, (NodeId, String)>,
    source: &str,
    next: &mut usize,
    budget: &mut Budget,
) -> Result<(), ParseError> {
    let base = offset(source, input);
    let mut positions = None;
    let mut runs = Runs { block, base, next };
    runs.block.text.reserve(input.len());
    // Delimiters surround arbitrary semantic runs. At most one open pair
    // per face, so even adversarial input is linear and stack bounded.
    let mut open: Vec<(usize, usize, usize)> = Vec::new();
    let mut literal = 0;
    let mut checked_until = 0;
    let mut cursor = 0;
    while let Some(i) = input[cursor..]
        .bytes()
        .position(|b| matches!(b, b'\\' | b'[' | b'@' | b'~' | b'{' | b'}' | b'*' | b'$'))
    {
        cursor += i;
        let rest = &input[cursor..];
        let start = base + cursor;
        let fail = |len, msg| ParseError::at(source, start..start + len, msg);
        // Markup can emit both leading text and the construct itself.
        if *runs.next >= MAX_NODES {
            return Err(fail(1, "too many inline nodes".into()));
        }
        let check_reserved = |part: &str| {
            if let Some(i) = part.bytes().position(|b| matches!(b, b'~' | b'{' | b'}')) {
                return Err(ParseError::at(
                    source,
                    start + i..start + i + 1,
                    "unexpected reserved character in prose",
                ));
            }
            Ok(())
        };
        if rest.starts_with('~') || notum_syntax::shortcuts::price(rest) {
            cursor += 1;
            continue;
        }
        if rest.starts_with("$$") {
            return Err(fail(
                2,
                "use @equation { x^2 } for display maths or $x^2$ inline".into(),
            ));
        }
        if rest.starts_with('\\') {
            if let Some(&byte) = rest.as_bytes().get(1)
                && b"@~{}*$[]\\/".contains(&byte)
            {
                runs.text(input, literal, cursor);
                let ch = char::from(byte);
                runs.block.text.push(ch);
                runs.push(cursor, cursor + 2, InlineKind::Text(ch.into()));
                cursor += 2;
            } else {
                cursor += 1;
                continue;
            }
        } else if rest.starts_with("@footnote")
            && let Some((end, number)) = budget.inline_notes.remove(&start)
        {
            runs.text(input, literal, cursor);
            runs.push(cursor, end - base, InlineKind::Footnote(number));
            cursor = end - base;
        } else if is_literal(rest) {
            let opening = rest.find('{').unwrap();
            let mut depth = 0usize;
            let closing = rest[opening..]
                .bytes()
                .position(|b| {
                    match b {
                        b'{' => depth += 1,
                        b'}' => depth -= 1,
                        _ => {}
                    }
                    depth == 0
                })
                .ok_or_else(|| fail(8, "missing closing brace after @literal".into()))?
                + opening;
            let value = rest[opening + 1..closing].trim();
            if value.is_empty() || value.contains(['\n', '\r']) {
                return Err(fail(8, "expected a single line of literal text".into()));
            }
            let text = normalized(value);
            runs.text(input, literal, cursor);
            runs.block.text.push_str(&text);
            runs.push(cursor, cursor + closing + 1, InlineKind::Literal(text));
            cursor += closing + 1;
        } else if let Some(after) = rest.strip_prefix("@link(") {
            let (consumed, url, label) = external(after).map_err(|e| fail(5, e))?;
            runs.text(input, literal, cursor);
            runs.block.text.push_str(&label);
            let end = cursor + "@link(".len() + consumed;
            runs.push(cursor, end, InlineKind::External { url, label });
            cursor = end;
        } else if rest.starts_with("[@") {
            let close = rest
                .find(']')
                .ok_or_else(|| fail(2, "missing ] after citation".into()))?;
            check_reserved(&rest[..close])?;
            runs.text(input, literal, cursor);
            // Only the first citation needs the indentation before the block.
            let positions = positions.get_or_insert_with(|| Positions {
                offset: runs.block.span.start,
                line: runs.block.line.unwrap_or(1),
                column: 1 + source[..runs.block.span.start]
                    .rsplit('\n')
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .count(),
            });
            let cite = citation(
                source,
                &rest[1..close],
                positions,
                NodeId(*runs.next),
                budget,
            )
            .map_err(|e| fail(close + 1, e))?;
            runs.push(
                cursor,
                cursor + close + 1,
                InlineKind::Citation(runs.block.cites.len()),
            );
            runs.block.cites.push(cite);
            runs.block.text.push_str(&rest[..=close]);
            cursor += close + 1;
        } else if let Some(after) = rest.strip_prefix("@ref(") {
            let close = notum_syntax::program::delimiter(after, b')')
                .ok_or_else(|| fail(5, "missing ) after reference".into()))?
                + 5;
            check_reserved(&rest[..close])?;
            let (raw, custom) = if let Some((key, tail)) = rest[5..close].split_once(',') {
                let value = tail
                    .split_once(':')
                    .filter(|(key, _)| key.trim() == "text")
                    .map(|(_, value)| value)
                    .ok_or_else(|| fail(close + 1, "expected text: \"link text\"".into()))?;
                let text = quoted(value.trim()).map_err(|e| fail(close + 1, e))?;
                if text.contains(['\n', '\r'])
                    || text.trim().is_empty()
                    || text.split_whitespace().count() > 64
                {
                    return Err(fail(
                        close + 1,
                        "expected 1 to 64 words of link text on one line".into(),
                    ));
                }
                (key, Some(normalized(text.trim())))
            } else {
                (&rest[5..close], None)
            };
            let key = label_key(raw.trim()).map_err(|e| fail(close + 1, e))?;
            let key = if labels.contains_key(key) {
                key
            } else {
                match budget.aliases.get(key) {
                    Some(Some(id)) => id.as_str(),
                    Some(None) => {
                        return Err(fail(
                            close + 1,
                            format!(
                                "ambiguous heading {key}. Give each heading a distinct {{#label}}"
                            ),
                        ));
                    }
                    None => key,
                }
            };
            let (target_node, label) = labels
                .get(key)
                .ok_or_else(|| fail(close + 1, format!("unknown reference {key}")))?;
            // The author may have supplied the type in the surrounding prose.
            let label = custom.as_deref().unwrap_or_else(|| {
                if let Some((kind, number)) = label.split_once('\u{a0}')
                    && input[..cursor].ends_with(char::is_whitespace)
                    && input[..cursor]
                        .split_whitespace()
                        .next_back()
                        .is_some_and(|word| word.eq_ignore_ascii_case(kind))
                {
                    number
                } else {
                    label
                }
            });
            runs.text(input, literal, cursor);
            runs.push(
                cursor,
                cursor + close + 1,
                InlineKind::Reference {
                    target: key.into(),
                    target_node: *target_node,
                    custom: custom.is_some(),
                    label: label.into(),
                },
            );
            runs.block.text.push_str(label);
            cursor += close + 1;
        } else if let Some(after) = rest.strip_prefix('$') {
            let close = after
                .find('$')
                .ok_or_else(|| fail(1, "missing $ after inline maths".into()))?;
            runs.text(input, literal, cursor);
            let expr = budget.equation(&after[..close]).map_err(|e| {
                ParseError::token(source, budget.error_at(source).unwrap_or(start), e)
            })?;
            let value = notum_math_syntax::inline_tree(&expr, &runs.next.to_string(), false)
                .map_err(|e| {
                    let message = budget.math_error(&after[..close], e);
                    if let Some(at) = budget.error_at(source) {
                        ParseError::token(source, at, message)
                    } else {
                        fail(close + 2, message)
                    }
                })?;
            let index = runs.block.math.len();
            runs.push(cursor, cursor + close + 2, InlineKind::Math(index));
            budget.retain_notation(runs.block, &after[..close], &value);
            runs.block.math.push(value);
            runs.block.text.push_str(&rest[..close + 2]);
            cursor += close + 2;
        } else if rest.starts_with('*') {
            let stars = rest.bytes().take(3).take_while(|&b| b == b'*').count();
            runs.text(input, literal, cursor);
            if let Some(&(width, at, first)) = open.last()
                && (stars == width || stars == 3)
                && !input[..cursor].ends_with(char::is_whitespace)
            {
                open.pop();
                if first == runs.block.inlines.len() {
                    return Err(fail(width, "empty emphasis".into()));
                }
                let children = &mut runs.block.inlines[first..];
                if let [child] = children
                    && child.format == InlineFormat::default()
                    && let InlineKind::Text(value) = &mut child.kind
                {
                    let text = std::mem::take(value);
                    child.kind = if width == 2 {
                        InlineKind::Strong(text)
                    } else {
                        InlineKind::Emphasis(text)
                    };
                    child.span = base + at..start + width;
                } else {
                    for child in children {
                        if width == 2 {
                            child.format.bold = true
                        } else {
                            child.format.italic = true
                        }
                    }
                }
                cursor += width;
            } else {
                let width = stars.min(2);
                if open.iter().any(|&(w, _, _)| w == width)
                    || rest[width..].starts_with(char::is_whitespace)
                {
                    return Err(fail(
                        width,
                        "place emphasis markers against the words, e.g. *this* or **this**".into(),
                    ));
                }
                open.push((width, cursor, runs.block.inlines.len()));
                cursor += width;
            }
        } else {
            check_reserved(&rest[..1])?;
            // A long word containing many @ signs must only scan once.
            if rest.starts_with('@') && cursor >= checked_until {
                let word = rest.split_whitespace().next().unwrap();
                if word.contains('(') {
                    return Err(fail(
                        1,
                        "unknown inline command, use [@key] or @ref(\"label\")".into(),
                    ));
                }
                checked_until = cursor + word.len();
            }
            cursor += 1;
            continue;
        }
        literal = cursor;
    }
    if let Some((width, at, _)) = open.pop() {
        return Err(ParseError::at(
            source,
            base + at..base + at + width,
            "unclosed emphasis",
        ));
    }
    if literal < input.len() && *runs.next > MAX_NODES {
        return Err(ParseError::token(
            source,
            base + literal,
            "too many inline nodes",
        ));
    }
    if literal == 0 && !input.is_empty() {
        // Plain paragraphs need one run. Avoid retaining spare slots for
        // several more Inline values in every paragraph of a long document.
        runs.block.inlines.reserve_exact(1);
    }
    runs.text(input, literal, input.len());
    Ok(())
}
