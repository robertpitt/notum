//! Line-local tests shared by the container, paragraph and table readers.
use super::inline;
pub(super) const SPACE: [char; 2] = [' ', '\t'];

pub(super) fn blank(text: &str) -> bool {
    text.trim_start_matches(SPACE).is_empty()
}

/// Return the width in columns and the byte offset after the indentation.
pub(super) fn indentation(text: &str, limit: usize) -> (usize, usize) {
    let mut width = 0;
    let mut offset = 0;
    for byte in text.bytes() {
        if width >= limit {
            break;
        }
        match byte {
            b' ' => width += 1,
            b'\t' => width += 4 - width % 4,
            _ => break,
        }
        offset += 1;
    }
    (width, offset)
}

pub(super) fn unindent(text: &str) -> Option<&str> {
    let (width, bytes) = indentation(text, 4);
    (width < 4).then_some(&text[bytes..])
}

fn marker_len(s: &str, marker: u8) -> usize {
    s.bytes().take_while(|b| *b == marker).count()
}

pub(super) fn atx(text: &str) -> Option<(u8, &str)> {
    let n = marker_len(text, b'#');
    if !(1..=6).contains(&n) || !(text[n..].is_empty() || text[n..].starts_with(SPACE)) {
        return None;
    }
    let mut body = text[n..].trim_matches(SPACE);
    while body.ends_with('#') {
        let prefix = body.trim_end_matches('#');
        if !prefix.is_empty() && !prefix.ends_with(SPACE) {
            break;
        }
        body = prefix.trim_end_matches(SPACE);
    }
    Some((n as u8, body))
}

pub(super) fn underline(text: &str) -> Option<u8> {
    let text = unindent(text)?.trim_end_matches(SPACE);
    let first = *text.as_bytes().first()?;
    (matches!(first, b'=' | b'-') && marker_len(text, first) == text.len())
        .then_some(if first == b'=' { 1 } else { 2 })
}

pub(super) fn rule(text: &str) -> bool {
    let Some(marker @ (b'*' | b'-' | b'_')) = text.bytes().next() else {
        return false;
    };
    let mut count = 0;
    for b in text.bytes() {
        if b == marker {
            count += 1;
        } else if !matches!(b, b' ' | b'\t') {
            return false;
        }
    }
    count >= 3
}

pub(super) struct Fence {
    marker: u8,
    len: usize,
    pub math: bool,
}

impl Fence {
    pub fn open(text: &str) -> Option<Self> {
        let marker @ (b'`' | b'~' | b'$') = text.bytes().next()? else {
            return None;
        };
        let len = marker_len(text, marker);
        if len < (if marker == b'$' { 2 } else { 3 }) {
            return None;
        }
        let info = &text[len..];
        if marker != b'~' && info.as_bytes().contains(&marker) {
            return None;
        }
        let lang = info.trim_start_matches(SPACE).split(SPACE).next()?;
        let math = marker == b'$'
            || lang == "math"
            || (lang.contains(['\\', '&']) && inline::decode(lang) == "math");
        Some(Self { marker, len, math })
    }

    pub fn closes(&self, text: &str) -> bool {
        let Some(text) = unindent(text) else {
            return false;
        };
        let n = marker_len(text, self.marker);
        n >= self.len && blank(&text[n..])
    }
}

pub(super) struct Marker {
    pub delimiter: u8,
    pub number: Option<usize>,
    pub indent: usize,
    pub offset: usize,
}

pub(super) fn list_marker(line: &str) -> Option<Marker> {
    let text = unindent(line)?;
    let digits = text.bytes().take(10).take_while(u8::is_ascii_digit).count();
    let delimiter = *text.as_bytes().get(digits)?;
    let number = match (digits, delimiter) {
        (0, b'-' | b'+' | b'*') => None,
        (1..=9, b'.' | b')') => Some(text[..digits].parse().ok()?),
        _ => return None,
    };
    let body = &text[digits + 1..];
    if !body.is_empty() && !body.starts_with(SPACE) {
        return None;
    }
    let start = line.len() - body.len();
    let mut indent = start;
    let mut offset = start;
    for b in body.bytes() {
        match b {
            b' ' => indent += 1,
            b'\t' => indent += 4 - indent % 4,
            _ => break,
        }
        offset += 1;
        if indent - start > 4 {
            break;
        }
    }
    if offset == line.len() || indent - start > 4 {
        offset = (start + 1).min(line.len());
        indent = start + 1;
    }
    Some(Marker {
        delimiter,
        number,
        indent,
        offset,
    })
}

pub(super) fn quoted(line: &str) -> Option<usize> {
    let body = unindent(line)?.strip_prefix('>')?;
    Some(line.len() - body.len() + usize::from(body.starts_with(SPACE)))
}

pub(super) fn footnote(text: &str) -> Option<(&str, &str)> {
    let body = text.strip_prefix("[^")?;
    let close = body.bytes().take(1000).position(|b| b == b']')?;
    let id = &body[..close];
    if id.is_empty() || id.contains([' ', '\t', '[']) {
        return None;
    }
    Some((id, body[close + 1..].strip_prefix(':')?))
}

/// The end marker for a raw HTML block. An empty marker means a blank line.
/// HTML is inert source here, never part of a generated document's markup.
pub(super) fn html(text: &str, interrupt: bool) -> Option<&'static str> {
    let body = text.strip_prefix('<')?;
    if body.starts_with("!--") {
        return Some("-->");
    }
    if body.starts_with('?') {
        return Some("?>");
    }
    if body.starts_with("![CDATA[") {
        return Some("]]>");
    }
    if body.starts_with('!') && body.as_bytes().get(1).is_some_and(u8::is_ascii_alphabetic) {
        return Some(">");
    }
    let tag = body.strip_prefix('/').unwrap_or(body);
    let size = tag
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'-')
        .count();
    if size == 0 || !tag.as_bytes()[0].is_ascii_alphabetic() {
        return None;
    }
    let after = &tag[size..];
    if !(after.is_empty() || after.starts_with([' ', '\t', '>']) || after.starts_with("/>")) {
        return None;
    }
    let name = tag[..size].to_ascii_lowercase();
    if !body.starts_with('/') {
        match name.as_str() {
            "pre" => return Some("</pre>"),
            "script" => return Some("</script>"),
            "style" => return Some("</style>"),
            "textarea" => return Some("</textarea>"),
            _ => (),
        }
    }
    if matches!(
        name.as_str(),
        "address"
            | "article"
            | "aside"
            | "base"
            | "basefont"
            | "blockquote"
            | "body"
            | "caption"
            | "center"
            | "col"
            | "colgroup"
            | "dd"
            | "details"
            | "dialog"
            | "dir"
            | "div"
            | "dl"
            | "dt"
            | "fieldset"
            | "figcaption"
            | "figure"
            | "footer"
            | "form"
            | "frame"
            | "frameset"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "head"
            | "header"
            | "hr"
            | "html"
            | "iframe"
            | "legend"
            | "li"
            | "link"
            | "main"
            | "menu"
            | "menuitem"
            | "nav"
            | "noframes"
            | "ol"
            | "optgroup"
            | "option"
            | "p"
            | "param"
            | "search"
            | "section"
            | "summary"
            | "table"
            | "tbody"
            | "td"
            | "tfoot"
            | "th"
            | "thead"
            | "title"
            | "tr"
            | "track"
            | "ul"
    ) {
        return Some("");
    }
    (!interrupt && inline::tag_len(text).is_some_and(|n| blank(&text[n..]))).then_some("")
}

pub(super) fn interrupts(line: &str) -> bool {
    let Some(text) = unindent(line) else {
        return false;
    };
    match text.as_bytes().first() {
        None | Some(b'>') => true,
        Some(b'#') => atx(text).is_some(),
        Some(b'~' | b'$' | b'`') => Fence::open(text).is_some(),
        Some(b'<') => html(text, true).is_some(),
        Some(b'[') => footnote(text).is_some(),
        Some(b'_' | b'*' | b'+' | b'-' | b'0'..=b'9') => {
            rule(text)
                || list_marker(line).is_some_and(|m| {
                    matches!(m.number, None | Some(1)) && !blank(&line[m.offset..])
                })
        }
        _ => false,
    }
}

pub(super) fn table_row(line: &str) -> bool {
    if line.starts_with('|') {
        return true;
    }
    // Preserve where the previous GFM reader ended a table. At column
    // zero it reserved possible block openers, including 'e' and 'i',
    // before deciding whether the construct actually matched.
    if line.starts_with(['e', 'i', '#', '$', '*', '>', '_', '`', '{', '~']) {
        return false;
    }
    let Some(text) = unindent(line) else {
        return false;
    };
    !interrupts(line) && list_marker(line).is_none() && html(text, false).is_none()
}

pub(super) fn cells(mut line: &str) -> impl Iterator<Item = &str> {
    line = line.trim_matches(SPACE);
    line = line.strip_prefix('|').unwrap_or(line);
    std::iter::from_fn(move || {
        if line.is_empty() {
            return None;
        }
        let mut escape = false;
        for (i, b) in line.bytes().enumerate() {
            if b == b'|' && !escape {
                let cell = &line[..i];
                line = &line[i + 1..];
                return Some(cell.trim_matches(SPACE));
            }
            escape = b == b'\\' && !escape;
        }
        Some(std::mem::take(&mut line).trim_matches(SPACE))
    })
}

pub(super) fn alignment(header: &str, separator: &str) -> Option<Vec<&'static str>> {
    let sep = unindent(separator)?;
    if !sep.starts_with(['|', ':', '-']) || !sep.contains(['|', ':']) {
        return None;
    }
    let mut align = Vec::new();
    let mut columns = 0;
    for cell in cells(sep) {
        let left = cell.starts_with(':');
        let right = cell.ends_with(':');
        let rule = cell.strip_prefix(':').unwrap_or(cell);
        let rule = rule.strip_suffix(':').unwrap_or(rule);
        if rule.is_empty() || !rule.bytes().all(|b| b == b'-') {
            return None;
        }
        columns += 1;
        if align.len() <= super::MAX_COLUMNS {
            align.push(match (left, right) {
                (true, true) => "center",
                (false, true) => "right",
                _ => "left",
            });
        }
    }
    (columns > 0 && columns == cells(header).count()).then_some(align)
}
