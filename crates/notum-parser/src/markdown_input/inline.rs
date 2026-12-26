//! Scan only syntax-bearing bytes. Keep ordinary text as gaps between tokens
//! until links and paired delimiters have been resolved. All offsets refer to
//! the original paragraph, including escaped punctuation and entities.
use super::*;

mod emphasis;
mod links;

pub(super) use links::tag_len;

type Parsed<T> = Result<T, (Range<usize>, &'static str)>;

pub(super) fn identifier(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    for word in label.split_ascii_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    if out.is_ascii() {
        out.make_ascii_lowercase();
        out
    } else {
        out.to_lowercase().to_uppercase().to_lowercase()
    }
}

fn entity(text: &str, out: &mut String) -> Option<usize> {
    // Longest HTML name is 31 bytes. Never rescan the rest of a paragraph
    // for a missing semicolon after every ampersand.
    let end = text.bytes().take(32).position(|b| b == b';')?;
    let name = &text[..end];
    if let Some(number) = name.strip_prefix('#') {
        let (digits, radix, limit) = match number.strip_prefix(['x', 'X']) {
            Some(s) => (s, 16, 6),
            None => (number, 10, 7),
        };
        if digits.len() > limit || digits.starts_with('+') {
            return None;
        }
        let n = u32::from_str_radix(digits, radix).ok()?;
        let c = char::from_u32(n).filter(|c| !c.is_control() || matches!(c, '\t' | '\n' | '\r'));
        out.push(c.unwrap_or(char::REPLACEMENT_CHARACTER));
    } else {
        out.push_str(entities::named(name)?);
    }
    Some(end + 1)
}

pub(super) fn decode(mut text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    while let Some(i) = text.find(['\\', '&', '\r', '\n']) {
        if matches!(text.as_bytes()[i], b'\r' | b'\n') {
            out.push_str(text[..i].trim_end_matches([' ', '\t']));
            out.push(text.as_bytes()[i] as char);
            text = text[i + 1..].trim_start_matches([' ', '\t']);
            continue;
        }
        out.push_str(&text[..i]);
        let rest = &text[i + 1..];
        if text.as_bytes()[i] == b'&' {
            if let Some(n) = entity(rest, &mut out) {
                text = &rest[n..];
                continue;
            }
            out.push('&');
        } else if let Some(&byte) = rest.as_bytes().first().filter(|b| b.is_ascii_punctuation()) {
            out.push(byte as char);
            text = &rest[1..];
            continue;
        } else {
            out.push('\\');
        }
        text = rest;
    }
    out.push_str(text);
    out
}

enum Token {
    // Depth is retained when nested labels are flattened to plain text.
    Value(Kind, String, usize),
    Delimiter(emphasis::Delimiter),
}

struct Part {
    span: Range<usize>,
    token: Token,
}

struct Bracket {
    start: usize,
    first: usize,
    image: bool,
}

// A text run begins on the first authored character it contributes.
// Leading escape punctuation and discarded soft-break spaces do not
// contribute to the range, but stay in the source used to decode it.
fn prose(input: &str, mut span: Range<usize>, format: InlineFormat) -> Run {
    let raw = &input[span.clone()];
    let trimmed = raw.trim_end_matches([' ', '\t']);
    if trimmed.ends_with(['\r', '\n']) {
        span.end -= raw.len() - trimmed.len();
    }
    if raw.starts_with('\\') && raw.as_bytes().get(1).is_some_and(u8::is_ascii_punctuation) {
        span.start += 1;
    } else if let Some(tail) = raw.strip_prefix(' ')
        && tail.starts_with(['\n', '\r'])
    {
        span.start += 1;
    }
    Run {
        span,
        format,
        kind: Kind::Text,
        text: decode(raw),
    }
}

// Only delimiters wholly inside a label can affect its formatting. Once a
// link closes, fold its contents into one run and discard its delimiters.
fn finish(
    input: &str,
    mut parts: Vec<Part>,
    range: Range<usize>,
    depth: usize,
) -> Parsed<(Vec<Run>, usize)> {
    emphasis::pair(&mut parts)?;
    let mut height = 0;
    let mut out = Vec::with_capacity(parts.len() + 1);
    let mut from = range.start;
    let mut style = emphasis::Style::default();
    for Part { span, token } in parts {
        let (end, next) = match &token {
            Token::Delimiter(d) if !d.matched() => continue,
            Token::Delimiter(d) => d.boundaries(&span),
            Token::Value(..) => (span.start, span.end),
        };
        if from < end {
            out.push(prose(input, from..end, style.format()));
        }
        match token {
            Token::Value(kind, text, levels) => {
                height = height.max(style.depth() + levels);
                if depth + height > 128 {
                    return Err((span, "Markdown nesting exceeds 128 levels"));
                }
                out.push(Run {
                    span,
                    format: style.format(),
                    text,
                    kind,
                });
            }
            Token::Delimiter(d) => {
                let between = style.apply(&d);
                if let Some(leftover) = d.leftover(&span) {
                    out.push(prose(input, leftover, between));
                }
                height = height.max(style.depth());
                if depth + height > 128 {
                    return Err((span, "Markdown nesting exceeds 128 levels"));
                }
            }
        }
        from = next;
        if input[..from].ends_with(['\n', '\r']) {
            let rest = &input[from..range.end];
            from += rest.len() - rest.trim_start_matches([' ', '\t']).len();
        }
    }
    if from < range.end {
        out.push(prose(input, from..range.end, style.format()));
    }
    if out.len() > MAX_NODES {
        return Err((range, "too many Markdown nodes"));
    }
    Ok((out, height))
}

fn count(bytes: &[u8], marker: u8) -> usize {
    bytes.iter().take_while(|&&c| c == marker).count()
}

/// Valid code spans and math usually find their closing run immediately.
/// On the first miss, index the last occurrence of each remaining run
/// length. A series of distinct unpaired runs then costs one extra scan.
#[derive(Default)]
struct Fences {
    last: Option<HashMap<usize, usize>>,
}

impl Fences {
    fn end(&mut self, text: &str, marker: u8, size: usize) -> Option<usize> {
        if let Some(last) = &self.last
            && *last.get(&size)? >= text.len()
        {
            return None;
        }
        let runs = |mut at: usize| {
            std::iter::from_fn(move || {
                at += text[at..].find(marker as char)?;
                let start = at;
                let n = count(&text.as_bytes()[at..], marker);
                at += n;
                Some((start, n))
            })
        };
        for (start, n) in runs(size) {
            if n == size {
                return Some(start + n);
            }
        }
        self.last = Some(
            runs(size)
                .map(|(start, n)| (n, text.len() - start))
                .collect(),
        );
        None
    }
}

fn verbatim(mut content: &str, cell: bool) -> String {
    if content.starts_with(' ') && content.ends_with(' ') && !content.trim_matches(' ').is_empty() {
        content = &content[1..content.len() - 1];
    }
    if cell {
        content.replace("\\|", "|")
    } else {
        content.into()
    }
}

pub(super) fn parse(
    input: &str,
    refs: &References,
    in_cell: bool,
    depth: usize,
) -> Parsed<Vec<Run>> {
    if depth > 128 {
        return Err((0..input.len(), "Markdown nesting exceeds 128 levels"));
    }
    let bytes = input.as_bytes();
    let mut parts: Vec<Part> = Vec::new();
    let mut brackets: Vec<Bracket> = Vec::new();
    let mut last_link = 0;
    let mut fences = [Fences::default(), Fences::default()];
    let mut html = links::Html::default();
    let mut i = 0;
    while i < bytes.len() {
        if parts.len() >= MAX_NODES || brackets.len() >= MAX_NODES {
            return Err((i..i, "too many Markdown nodes"));
        }
        let start = i;
        let byte = bytes[i];
        i += 1;
        if !byte.is_ascii() {
            continue;
        }
        let rest = &input[start..];
        let (end, kind, value) = match byte {
            b'\\' if bytes.get(i).is_some_and(u8::is_ascii_punctuation) => {
                i += 1;
                continue;
            }
            b'\\' | b' ' if matches!(bytes.get(i), Some(b'\n' | b'\r' | b' ')) => {
                if byte == b' ' {
                    i = start + count(&bytes[start..], b' ');
                }
                if !matches!(bytes.get(i), Some(b'\n' | b'\r')) {
                    continue;
                }
                let end = i + 1 + usize::from(bytes[i..].starts_with(b"\r\n"));
                if byte == b' ' && i == start + 1 {
                    // A single trailing space is dropped before a soft break.
                    // Keep both pieces of prose in the same text node.
                    i = end;
                    continue;
                }
                (end, Kind::Break, "\n".into())
            }
            b'`' | b'$' => {
                let n = count(&bytes[start..], byte);
                i = start + n;
                let fences = &mut fences[usize::from(byte == b'$')];
                let Some(len) = fences.end(rest, byte, n) else {
                    continue;
                };
                let kind = if byte == b'`' {
                    Kind::Literal
                } else {
                    Kind::Math
                };
                (start + len, kind, verbatim(&rest[n..len - n], in_cell))
            }
            b'*' | b'_' | b'~' => {
                i = start + count(&bytes[start..], byte);
                if let Some(d) = emphasis::delimiter(input, start..i, byte) {
                    parts.push(Part {
                        span: start..i,
                        token: Token::Delimiter(d),
                    });
                }
                continue;
            }
            b'[' | b'!' if byte == b'[' || bytes.get(i) == Some(&b'[') => {
                let image = byte == b'!';
                i += usize::from(image);
                brackets.push(Bracket {
                    start,
                    first: parts.len(),
                    image,
                });
                continue;
            }
            b']' if !brackets.is_empty() => {
                let Bracket {
                    start: open,
                    first,
                    image,
                } = brackets.pop().unwrap();
                if !image && open < last_link {
                    continue;
                }
                let from = open + 1 + usize::from(image);
                let label = &input[from..start];
                let Some((suffix, kind)) = links::target(label, &input[i..], refs, image) else {
                    continue;
                };
                let end = i + suffix;
                let mut levels = 0;
                let text = if matches!(kind, Kind::Text) {
                    format!("[{}]", identifier(&label[1..]))
                } else {
                    let mut text = String::new();
                    let (children, height) =
                        finish(input, parts.split_off(first), from..start, depth + 1)?;
                    levels = height + 1;
                    for r in children {
                        if !matches!(r.kind, Kind::Image(_) | Kind::ImageRef(_) | Kind::Break) {
                            text.push_str(&r.text);
                        }
                    }
                    text
                };
                parts.truncate(first);
                if !image {
                    last_link = end;
                }
                parts.push(Part {
                    span: open..end,
                    token: Token::Value(kind, text, levels),
                });
                i = end;
                continue;
            }
            b'<' => {
                let Some((len, kind, text)) = html.angle(rest) else {
                    continue;
                };
                (start + len, kind, text)
            }
            b'h' | b'H' | b'w' | b'W' => {
                let Some((len, url)) = links::bare(input, start) else {
                    continue;
                };
                (start + len, Kind::Link(url), rest[..len].into())
            }
            b'@' if brackets.is_empty() => {
                let floor = parts.last().map_or(0, |part| part.span.end);
                if let Some(span) = links::email(input, floor, start) {
                    let address = &input[span.clone()];
                    i = span.end;
                    parts.push(Part {
                        span,
                        token: Token::Value(
                            Kind::Link(format!("mailto:{address}")),
                            address.into(),
                            0,
                        ),
                    });
                }
                continue;
            }
            _ => continue,
        };
        parts.push(Part {
            span: start..end,
            token: Token::Value(kind, value, 0),
        });
        i = end;
    }
    finish(input, parts, 0..input.len(), depth).map(|(runs, _)| runs)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(input: &str) -> Vec<Run> {
        let runs = parse(input, &References::default(), false, 1).unwrap();
        assert!(runs.iter().all(|r| input.get(r.span.clone()).is_some()));
        assert!(runs.windows(2).all(|p| p[0].span.end <= p[1].span.start));
        runs
    }

    #[test]
    fn emphasis_keeps_literal_remainders_and_observes_intraword_boundaries() {
        let input = "*one****two** naïve_id ***both***";
        let runs = read(input);
        assert_eq!(
            runs.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(),
            ["one", "*", "two", " naïve_id ", "both"]
        );
        assert!(runs[0].format.italic && !runs[0].format.bold);
        assert_eq!(runs[1].span, 5..6);
        assert_eq!(runs[1].format, InlineFormat::default());
        assert!(runs[2].format.bold && !runs[2].format.italic);
        assert!(runs[4].format.bold && runs[4].format.italic);
    }

    #[test]
    fn character_references_and_backslashes_decode_once() {
        let input = r"\* &amp;lt; &#x1F642; &NotEqualTilde; &#0; &bad; \&copy;";
        let runs = read(input);
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].text, "* &lt; 🙂 ≂\u{338} � &bad; &copy;");
        assert_eq!(runs[0].span, 1..input.len());
    }

    #[test]
    fn code_preserves_indentation_and_html_keeps_escaped_text_literal() {
        let input = "α `a\r\n  b` <!-- &amp;\n  hi -->";
        let runs = read(input);
        assert_eq!(runs[1].text, "a\r\n  b");
        assert_eq!(runs[3].text, "<!-- &amp;\nhi -->");
        assert!(matches!(runs[3].kind, Kind::Literal));
        assert_eq!(&input[runs[3].span.clone()], "<!-- &amp;\n  hi -->");
    }

    #[test]
    fn explicit_link_overrides_a_literal_url_and_trailing_punctuation_stays_outside() {
        let input = "[https://a.test][REF] (https://b.test/α(β)).";
        let mut refs = References::default();
        refs.links.insert("ref".into(), "https://c.test".into());
        let runs = parse(input, &refs, false, 1).unwrap();
        assert!(matches!(&runs[0].kind,Kind::LinkRef(key) if key=="ref"));
        assert_eq!(runs[0].text, "https://a.test");
        assert!(matches!(&runs[2].kind,Kind::Link(url) if url=="https://b.test/α(β)"));
        assert_eq!(runs[3].text, ").");
    }

    #[test]
    fn malformed_hosts_leave_later_links_and_trailing_emphasis_intact() {
        let prefix = "http://a_b/".repeat(8192);
        let input = format!("{prefix}https://ok.test/path _https://example.org_");
        let runs = read(&input);
        assert_eq!(runs[0].text, prefix);
        assert!(matches!(&runs[1].kind, Kind::Link(url) if url == "https://ok.test/path"));
        assert!(matches!(&runs[3].kind, Kind::Link(url) if url == "https://example.org"));
        assert!(runs[3].format.italic);
    }

    #[test]
    fn limits_count_nested_images_even_when_their_alt_text_is_flattened() {
        let text = format!("{}a{}", "![".repeat(130), "](a)".repeat(130));
        assert!(parse(&text, &References::default(), false, 1).is_err());
    }
}
