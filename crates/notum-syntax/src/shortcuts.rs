//! Lexical boundaries shared by the language service and shortcut lowering.
//! Fences and pipe rows are line-oriented. They must never introduce commands
//! (in particular file dependencies) during project discovery.

use std::ops::Range;

/// A one-line Markdown image in Notum prose. Keep the contents opaque
/// while discovering commands and dependencies in the authored revision.
pub struct Image<'a> {
    pub alt: &'a str,
    pub destination: &'a str,
    pub title: Option<&'a str>,
    pub len: usize,
}

pub fn image(text: &str) -> Option<Image<'_>> {
    let rest = text.strip_prefix("![")?;
    let close = rest.find(['[', ']', '\r', '\n'])?;
    let alt = &rest[..close];
    let args = rest[close..].strip_prefix("](")?;
    let mut depth = 0;
    let mut quoted = false;
    for (i, byte) in args.bytes().take(4097).enumerate() {
        match byte {
            b'\r' | b'\n' => return None,
            b'"' => quoted = !quoted,
            b'(' if !quoted => depth += 1,
            b')' if !quoted && depth > 0 => depth -= 1,
            b')' if !quoted => {
                let raw = args[..i].trim();
                let (destination, title) =
                    match raw.strip_suffix('"').and_then(|v| v.rsplit_once(" \"")) {
                        Some((path, title)) => (path.trim_end(), Some(title)),
                        None => (raw, None),
                    };
                let destination = destination
                    .strip_prefix('<')
                    .and_then(|s| s.strip_suffix('>'))
                    .unwrap_or(destination);
                return Some(Image {
                    alt,
                    destination,
                    title,
                    len: text.len() - args.len() + i + 1,
                });
            }
            _ => {}
        }
    }
    None
}

/// Local Markdown artwork is always a relative PNG or SVG. The asset
/// loader still checks each component and validates the actual file.
pub fn image_path(url: &str) -> Option<&str> {
    use std::path::{Component, Path};
    let path = url.trim_start_matches("./");
    (path.len() <= 4096
        && (path.ends_with(".png") || path.ends_with(".svg"))
        && !path.contains([':', '\\', '"'])
        && !path.contains("${")
        && Path::new(path)
            .components()
            .all(|c| matches!(c, Component::Normal(_))))
    .then_some(path)
}

pub fn is_fence(text: &str) -> bool {
    text.starts_with("```") || text.starts_with("~~~")
}

pub struct Fence {
    /// Content following the opening line, excluding the final line break.
    pub content: Range<usize>,
    /// End of closing delimiter, or end of input for an incomplete fence.
    pub end: usize,
    pub closed: bool,
}

/// Scan a block starting on the first marker, after checking [is_fence].
pub fn fence(text: &str) -> Fence {
    let marker = text.as_bytes()[0];
    let width = text.bytes().take_while(|b| *b == marker).count();
    let start = text.find('\n').map_or(text.len(), |i| i + 1);
    let mut at = start;
    for line in text[start..].split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.len() >= width && trimmed.bytes().all(|b| b == marker) {
            let body = &text[start..at];
            let content = body
                .strip_suffix("\r\n")
                .or_else(|| body.strip_suffix('\n'))
                .unwrap_or(body);
            return Fence {
                content: start..start + content.len(),
                end: at + line.trim_end_matches(['\r', '\n']).len(),
                closed: true,
            };
        }
        at += line.len();
    }
    Fence {
        content: start..text.len(),
        end: text.len(),
        closed: false,
    }
}

pub(super) fn code_span(text: &str) -> Option<usize> {
    let end = text[1..].find(['`', '\n', '\r'])? + 1;
    (end > 1 && text.as_bytes()[end] == b'`').then_some(end + 1)
}

pub fn pipe_row(text: &str) -> Option<&str> {
    let row = text.split('\n').next()?.trim_end();
    (row.len() > 2 && row.starts_with('|') && row.ends_with('|')).then_some(row)
}

/// A number followed by prose or another price is currency. Keep delimited
/// numeric expressions ($5$, $2x + 1$) available to the maths reader.
pub fn price(text: &str) -> bool {
    let Some(after) = text.strip_prefix('$') else {
        return false;
    };
    if !after.as_bytes().first().is_some_and(u8::is_ascii_digit) {
        return false;
    }
    let Some(end) = after.find(['$', '\n', '\r']) else {
        return true;
    };
    let before = &after[..end];
    // A numeric coefficient immediately followed by a TeX control word
    // identifies units or a multiplier even beside another number.
    if after.as_bytes()[end] == b'$'
        && !before.ends_with('\\')
        && before
            .trim_start_matches(|c: char| c.is_ascii_digit())
            .strip_prefix('\\')
            .is_some_and(|s| s.starts_with(|c: char| c.is_ascii_alphabetic()))
    {
        return false;
    }
    after.as_bytes()[end] != b'$'
        || before.ends_with('\\')
        || ((before.ends_with(char::is_whitespace) || before.ends_with('|'))
            && after[end + 1..]
                .starts_with(|c: char| !c.is_whitespace() && !".,;:!?)}]|".contains(c)))
        || after
            .as_bytes()
            .get(end + 1)
            .is_some_and(u8::is_ascii_digit)
}

/// Distinguish an ordinary mention followed by prose from a command, typo
/// with arguments, or unfinished command on its own line.
pub fn mention(text: &str) -> bool {
    let Some(after) = text.strip_prefix('@') else {
        return false;
    };
    let n = super::identifier_len(after);
    let tail = &after[n..];
    n > 0
        && tail.starts_with([' ', '\t', ',', '.', '!', '?'])
        && !tail
            .trim_start_matches([' ', '\t'])
            .starts_with(['{', '}', '(', '\n', '\r'])
        && !tail.trim().is_empty()
        && notum_schema::command(&after[..n]).is_none()
        && !super::program::directive(super::Mode::Document, &after[..n])
        && notum_schema::lookup(notum_schema::Context::Inline, &after[..n]).is_none()
}

/// The strict parser numbers each heading kind independently for generated
/// destinations, including explicitly labelled headings in the count.
#[derive(Default)]
pub struct HeadingIds([usize; 5]);

impl HeadingIds {
    pub fn next_id(&mut self, name: &str, level: Option<&str>) -> Option<String> {
        const KINDS: [&str; 5] = [
            "chapter",
            "appendix",
            "section",
            "subsection",
            "subsubsection",
        ];
        let name = match (name, level) {
            ("section", Some("2")) => "subsection",
            ("section", Some("3")) => "subsubsection",
            _ => name,
        };
        let i = KINDS.iter().position(|&k| k == name)?;
        self.0[i] += 1;
        Some(format!("{name}-{}", self.0[i]))
    }
}

/// Strip inline command wrappers before deriving a heading key or outline.
/// Work from native inline syntax after Markdown lowering. Never emit the
/// address of a link as part of its visible label.
pub fn heading_text(title: &str) -> std::borrow::Cow<'_, str> {
    use std::borrow::Cow;
    if !title.contains('@') {
        return Cow::Borrowed(title);
    }
    let mut output = String::new();
    let mut rest = title;
    while let Some(at) = rest.find('@') {
        output.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        if let Some(args) = rest.strip_prefix("link(") {
            let Some(end) = super::program::delimiter(args, b')') else {
                break;
            };
            rest = args[end + 1..].trim_start();
        } else if let Some(args) = rest.strip_prefix("ref(") {
            let Some(end) = super::program::delimiter(args, b')') else {
                break;
            };
            let (key, display) = args[..end].split_once(',').unwrap_or((&args[..end], ""));
            let label = display.split_once(':').map_or(key, |(_, s)| s);
            output.push_str(label.trim().trim_matches('"'));
            rest = &args[end + 1..];
            continue;
        } else if let Some(body) = rest.strip_prefix("literal") {
            rest = body.trim_start();
        } else {
            output.push('@');
            continue;
        }
        if let Some((label, after)) = rest.strip_prefix('{').and_then(|s| s.split_once('}')) {
            output.push_str(label.trim());
            rest = after;
        }
    }
    output.push_str(rest);
    Cow::Owned(output)
}

/// A convenience key is never an authored label. Callers discard ambiguous
/// keys and give real destinations precedence.
pub fn heading_key(title: &str) -> Option<String> {
    let mut key = String::new();
    for word in heading_text(title)
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
    {
        if !key.is_empty() {
            key.push('-');
        }
        if key.len() + word.len() > 512 {
            return None;
        }
        key.push_str(&word.to_ascii_lowercase());
    }
    (!key.is_empty()).then_some(key)
}

/// Parse a Markdown alignment row after removing its outer pipes.
pub fn alignment(text: &str) -> Option<String> {
    if text.matches('|').take(256).count() == 256 {
        return None;
    }
    let columns = text
        .split('|')
        .map(|cell| {
            let marker = cell.trim();
            let left = marker.starts_with(':');
            let right = marker.ends_with(':');
            let rule = marker.trim_matches(':');
            if rule.is_empty() || !rule.bytes().all(|b| b == b'-') {
                return None;
            }
            Some(match (left, right) {
                (true, true) => "center",
                (false, true) => "right",
                _ => "left",
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(columns.join(","))
}
