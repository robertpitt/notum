//! Link syntax and labels only. The document reader decides which links are
//! safe to activate and which image destinations may be opened as assets.
use super::{Kind, Range, References, decode, identifier};

fn escaped_end(text: &str, stop: u8, invalid: &[u8]) -> Option<usize> {
    let mut escape = false;
    for (i, b) in text.bytes().enumerate() {
        if !escape {
            if b == stop {
                return Some(i);
            }
            if invalid.contains(&b) {
                return None;
            }
        }
        escape = !escape && b == b'\\';
    }
    None
}

fn destination(text: &str) -> Option<(usize, &str)> {
    let start = text
        .strip_prefix('(')?
        .trim_start_matches(char::is_whitespace);
    let (url, rest) = if let Some(inner) = start.strip_prefix('<') {
        let n = escaped_end(inner, b'>', b"<\r\n")?;
        (&inner[..n], &inner[n + 1..])
    } else {
        let mut level = 0;
        let mut end = 0;
        let mut escape = false;
        for b in start.bytes() {
            if b <= b' ' || b == 127 {
                break;
            }
            if !escape {
                match b {
                    b'(' if level >= 32 => return None,
                    b'(' => level += 1,
                    b')' if level == 0 => break,
                    b')' => level -= 1,
                    _ => (),
                }
            }
            escape = !escape && b == b'\\';
            end += 1;
        }
        if level != 0 {
            return None;
        }
        start.split_at(end)
    };
    let mut tail = rest.trim_start_matches(char::is_whitespace);
    if tail.len() < rest.len() && !tail.starts_with(')') {
        let stop = match tail.as_bytes().first()? {
            b'(' => b')',
            q @ (b'"' | b'\'') => *q,
            _ => return None,
        };
        let n = escaped_end(&tail[1..], stop, if stop == b')' { b"(" } else { b"" })?;
        tail = tail[n + 2..].trim_start_matches(char::is_whitespace);
    }
    let after = tail.strip_prefix(')')?;
    Some((text.len() - after.len(), url))
}

pub(super) fn target(
    label: &str,
    suffix: &str,
    refs: &References,
    image: bool,
) -> Option<(usize, Kind)> {
    if let Some((len, url)) = destination(suffix) {
        return Some((
            len,
            if image {
                Kind::Image(decode(url))
            } else {
                Kind::Link(decode(url))
            },
        ));
    }
    if !image
        && !refs.notes.is_empty()
        && label.len() <= 4000
        && let Some(note) = label.strip_prefix('^')
        && refs.notes.contains(&identifier(note))
    {
        return Some((0, Kind::Text));
    }
    if refs.links.is_empty() {
        return None;
    }
    let (len, key) = if let Some(tail) = suffix.strip_prefix('[')
        && let Some(n) = escaped_end(tail, b']', b"[")
    {
        (n + 2, if n == 0 { label } else { &tail[..n] })
    } else {
        (0, label)
    };
    if key.len() > 3996 || key.chars().count() > 999 {
        return None;
    }
    let id = identifier(key);
    refs.links.contains_key(&id).then_some({
        (
            len,
            if image {
                Kind::ImageRef(id)
            } else {
                Kind::LinkRef(id)
            },
        )
    })
}

fn local(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b".-_+".contains(&b)
}

fn mail_domain(host: &str) -> bool {
    host.split('.').all(|label| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    })
}

pub(super) fn email(input: &str, floor: usize, at: usize) -> Option<Range<usize>> {
    let user = input.as_bytes()[floor..at]
        .iter()
        .rev()
        .take_while(|&&b| local(b))
        .count();
    if user == 0 || (at > floor + user && input.as_bytes()[at - user - 1] == b'\\') {
        return None;
    }
    let rest = &input[at + 1..];
    let len = rest
        .bytes()
        .take_while(|&b| b.is_ascii_alphanumeric() || b".-".contains(&b))
        .count();
    let host = rest[..len].trim_end_matches('.');
    (host.contains('.') && mail_domain(host)).then_some(at - user..at + 1 + host.len())
}

fn autolink(value: &str) -> Option<String> {
    if let Some((scheme, _)) = value.split_once(':')
        && (2..=32).contains(&scheme.len())
        && scheme.as_bytes()[0].is_ascii_alphabetic()
        && scheme
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b))
    {
        return Some(value.to_owned());
    }
    let (user, host) = value.split_once('@')?;
    if user.is_empty()
        || !user
            .bytes()
            .all(|b| local(b) || b"!#$%&'*/=?^`{|}~".contains(&b))
        || !mail_domain(host)
    {
        return None;
    }
    Some(format!("mailto:{value}"))
}

// A complete CommonMark tag can also begin a raw HTML block. Keep this
// recognizer shared so malformed tags remain ordinary, escapable prose.
pub(in super::super) fn tag_len(text: &str) -> Option<usize> {
    let body = text.strip_prefix('<')?;
    let tag = body.strip_prefix('/').unwrap_or(body);
    if !tag.as_bytes().first()?.is_ascii_alphabetic() {
        return None;
    }
    let end = tag.find(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))?;
    let mut rest = &tag[end..];
    let closing = body.starts_with('/');
    let space = [' ', '\n', '\r', '\t'];
    loop {
        let attr = rest.trim_start_matches(space);
        if attr.starts_with('>') {
            return Some(text.len() - attr.len() + 1);
        }
        if closing {
            return None;
        }
        if attr.starts_with("/>") {
            return Some(text.len() - attr.len() + 2);
        }
        if attr.len() == rest.len()
            || !matches!(attr.as_bytes().first()?, b'A'..=b'Z'|b'a'..=b'z'|b':'|b'_')
        {
            return None;
        }
        rest = attr.trim_start_matches(|c: char| {
            c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '.' | '-')
        });
        let Some(value) = rest.trim_start_matches(space).strip_prefix('=') else {
            continue;
        };
        let value = value.trim_start_matches(space);
        rest = match value.as_bytes().first()? {
            q @ (b'"' | b'\'') => &value[value[1..].find(*q as char)? + 2..],
            _ => {
                let n = value.find(|c: char| {
                    space.contains(&c) || matches!(c, '"' | '\'' | '=' | '<' | '>' | '\u{60}')
                })?;
                if n == 0 {
                    return None;
                }
                &value[n..]
            }
        };
    }
}

// Once a closing sequence is absent, later starts in the same paragraph
// cannot find it either. Avoid rescanning long runs of incomplete comments.
#[derive(Default)]
pub(super) struct Html {
    absent: [bool; 4],
}

impl Html {
    fn until(&mut self, text: &str, index: usize, start: usize, end: &str) -> Option<usize> {
        if self.absent[index] {
            return None;
        }
        let at = text[start..].find(end);
        self.absent[index] = at.is_none();
        Some(start + at? + end.len())
    }

    pub(super) fn angle(&mut self, text: &str) -> Option<(usize, Kind, String)> {
        let body = text.strip_prefix('<')?;
        if let Some(i) = body.find(|c: char| c <= ' ' || matches!(c, '<' | '>'))
            && body.as_bytes()[i] == b'>'
            && let Some(url) = autolink(&body[..i])
        {
            return Some((i + 2, Kind::Link(url), body[..i].to_owned()));
        }
        let len = if text.starts_with("<!--") {
            self.until(text, 0, 2, "-->")?
        } else if text.starts_with("<?") {
            self.until(text, 1, 2, "?>")?
        } else if text.starts_with("<![CDATA[") {
            self.until(text, 2, 9, "]]>")?
        } else if text.starts_with("<!") && text.as_bytes().get(2)?.is_ascii_alphabetic() {
            self.until(text, 3, 2, ">")?
        } else {
            tag_len(text)?
        };
        let mut literal = String::with_capacity(len);
        for row in text[..len].split_inclusive(['\n', '\r']) {
            literal.push_str(row.trim_start_matches([' ', '\t']));
        }
        Some((len, Kind::Literal, literal))
    }
}

fn valid_host(host: &str) -> bool {
    host.chars().any(char::is_alphanumeric)
        && !host.rsplit('.').take(2).any(|part| part.contains('_'))
}

pub(super) fn bare(input: &str, start: usize) -> Option<(usize, String)> {
    if start > 0 {
        let b = input.as_bytes()[start - 1];
        let www = matches!(input.as_bytes()[start], b'w' | b'W');
        if b.is_ascii_alphabetic()
            || (www
                && !matches!(
                    b,
                    b' ' | b'\t' | b'\r' | b'\n' | b'(' | b'*' | b'_' | b'~' | b'[' | b']'
                ))
        {
            return None;
        }
    }
    let text = &input[start..];
    let scheme = ["https://", "http://", "www."].into_iter().find(|s| {
        text.get(..s.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(s))
    })?;
    // Reject malformed hosts before walking the path. Otherwise each
    // "http://a_b/" in a long uninterrupted run scans the entire suffix.
    let host = text[scheme.len()..]
        .split(|c: char| !matches!(c, '-' | '.' | '_') && !c.is_alphanumeric())
        .next()?;
    let host_end = scheme.len() + host.len();
    let valid = valid_host(host);
    // Trailing punctuation can still turn "example.org_" into a valid host.
    if !valid && !host.ends_with(['.', '_']) {
        return None;
    }
    let mut balance = 0i32;
    let mut end = host_end;
    for (offset, c) in text[host_end..].char_indices() {
        let i = host_end + offset;
        if c.is_whitespace()
            || c == '<'
            || (c == ']' && matches!(text.as_bytes().get(i + 1), Some(b'(' | b'[')))
        {
            break;
        }
        match c {
            '/' if !valid => return None,
            '(' => balance += 1,
            ')' => balance -= 1,
            _ => (),
        }
        end = i + c.len_utf8();
    }
    while end > scheme.len() {
        match text.as_bytes()[end - 1] {
            b'?' | b'!' | b'.' | b',' | b':' | b'*' | b'_' | b'~' | b'"' | b'\'' | b']' => (),
            b')' if balance < 0 => balance += 1,
            b';' => {
                let head = text[..end - 1].trim_end_matches(|c: char| c.is_ascii_alphabetic());
                if let Some(prefix) = head.strip_suffix('&') {
                    end = prefix.len();
                    continue;
                }
            }
            _ => break,
        }
        end -= 1;
    }
    let valid = if end < host_end {
        valid_host(&text[scheme.len()..end])
    } else {
        valid
    };
    if !valid {
        return None;
    }
    let value = &text[..end];
    let url = if scheme == "www." {
        format!("http://{value}")
    } else {
        value.into()
    };
    Some((end, url))
}
