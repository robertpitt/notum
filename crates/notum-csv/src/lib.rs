//! Borrow fields from UTF-8 project CSV or inline pipe-delimited tables.
#![forbid(unsafe_code)]

use std::{borrow::Cow, ops::Range};

/// Text after unquoting and trimming, with its byte range in the original input.
/// Doubled quotes occupy two bytes in the source and one in the decoded text.
#[derive(Debug, PartialEq, Eq)]
pub struct Field<'a> {
    pub text: Cow<'a, str>,
    pub span: Range<usize>,
    pub end_record: bool,
}

/// Streams one field at a time so callers can stop at a column or record limit.
pub struct Fields<'a> {
    source: &'a str,
    pos: Option<usize>,
    delimiter: u8,
}

impl<'a> Fields<'a> {
    /// Commas separate fields. An opening double quote allows embedded commas,
    /// line breaks and doubled quotes. An unfinished quoted field runs to EOF.
    pub fn csv(source: &'a str) -> Self {
        Self::new(source, b',')
    }

    /// As [`Self::csv`], yielding all complete records before the first
    /// invalid UTF-8 byte and then a single error identifying its field.
    pub fn csv_bytes(bytes: &'a [u8]) -> impl Iterator<Item = Result<Field<'a>, String>> {
        let (source, error) = match std::str::from_utf8(bytes) {
            Ok(source) => (source, None),
            Err(err) => {
                let (source, message) = invalid_utf8(&bytes[..=err.valid_up_to()]);
                (source, Some(message))
            }
        };
        Self::csv(source).map(Ok).chain(error.map(Err))
    }

    /// Pipes separate fields and quotes are ordinary characters.
    pub fn pipe(source: &'a str) -> Self {
        Self::new(source, b'|')
    }

    fn new(source: &'a str, delimiter: u8) -> Self {
        Self {
            source,
            pos: first(source.as_bytes()),
            delimiter,
        }
    }
}

impl<'a> Iterator for Fields<'a> {
    type Item = Field<'a>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        let raw = scan(self.source.as_bytes(), self.delimiter, &mut self.pos)?;
        let (text, span) = raw.decode(self.source);
        Some(Field {
            text,
            span,
            end_record: raw.end_record,
        })
    }
}

fn first(bytes: &[u8]) -> Option<usize> {
    let start = if bytes.starts_with(b"\xef\xbb\xbf") {
        3
    } else {
        0
    };
    record_start(bytes, start)
}

fn record_start(bytes: &[u8], mut pos: usize) -> Option<usize> {
    while pos < bytes.len() && matches!(bytes[pos], b'\r' | b'\n') {
        pos += 1;
    }
    (pos < bytes.len()).then_some(pos)
}

// Only ASCII bytes can end a field, so each boundary also splits valid UTF-8.
struct Raw {
    body: Range<usize>,
    suffix: Range<usize>,
    escapes: usize,
    end_record: bool,
}

#[inline]
fn scan(bytes: &[u8], delimiter: u8, pos: &mut Option<usize>) -> Option<Raw> {
    let mut end = (*pos)?;
    let mut escapes = 0;
    let mut quoted = None;
    if delimiter == b',' && bytes.get(end) == Some(&b'"') {
        end += 1;
        let start = end;
        while end < bytes.len() {
            if bytes[end] != b'"' {
                end += 1;
            } else if bytes.get(end + 1) == Some(&b'"') {
                escapes += 1;
                end += 2;
            } else {
                break;
            }
        }
        quoted = Some(start..end);
        end = (end + 1).min(bytes.len());
    }
    // The original reader appends text after a closing quote as unquoted data.
    let start = end;
    while end < bytes.len() && bytes[end] != delimiter && !matches!(bytes[end], b'\n' | b'\r') {
        end += 1;
    }
    let (body, suffix) = match quoted {
        Some(range) => (range, start..end),
        None => (start..end, end..end),
    };
    let end_record = bytes.get(end) != Some(&delimiter);
    // A trailing delimiter produces one more empty field, even at EOF.
    *pos = if end_record {
        record_start(bytes, end)
    } else {
        Some(end + 1)
    };
    Some(Raw {
        body,
        suffix,
        escapes,
        end_record,
    })
}

impl Raw {
    #[inline]
    fn decode<'a>(&self, source: &'a str) -> (Cow<'a, str>, Range<usize>) {
        let head = source[self.body.clone()].trim_start();
        let start = self.body.end - head.len();
        if self.escapes == 0 && self.suffix.is_empty() {
            let text = head.trim_end();
            return (Cow::Borrowed(text), start..start + text.len());
        }
        self.decode_quoted(head, start, source[self.suffix.clone()].trim_end())
    }

    fn decode_quoted<'a>(
        &self,
        mut head: &'a str,
        start: usize,
        suffix: &'a str,
    ) -> (Cow<'a, str>, Range<usize>) {
        let end = if suffix.is_empty() {
            head = head.trim_end();
            start + head.len()
        } else if head.is_empty() {
            let text = suffix.trim_start();
            let end = self.suffix.start + suffix.len();
            return (Cow::Borrowed(text), end - text.len()..end);
        } else {
            self.suffix.start + suffix.len()
        };
        if self.escapes == 0 && suffix.is_empty() {
            return (Cow::Borrowed(head), start..end);
        }
        let mut text = String::with_capacity(head.len() - self.escapes + suffix.len());
        while let Some(quote) = head.find('"') {
            text.push_str(&head[..=quote]);
            head = &head[quote + 2..];
        }
        text.push_str(head);
        text.push_str(suffix);
        (Cow::Owned(text), start..end)
    }
}

// Scan only on invalid input. The final byte of this prefix is the first error.
#[cold]
fn invalid_utf8(prefix: &[u8]) -> (&str, String) {
    let (mut record, mut field, mut byte) = (0, 0, 0);
    let mut pos = first(prefix);
    loop {
        let raw = scan(prefix, b',', &mut pos).unwrap();
        if pos.is_none() {
            // The reported index is within the unescaped, ASCII-trimmed field.
            let leading = prefix[raw.body.clone()]
                .iter()
                .chain(&prefix[raw.suffix.clone()])
                .take_while(|b| b.is_ascii_whitespace())
                .count();
            let index = raw.body.len() + raw.suffix.len() - raw.escapes - leading - 1;
            let line = 1 + prefix[..byte].iter().filter(|&&b| b == b'\n').count();
            let message = format!(
                "CSV parse error: record {record} (line {line}, field: {field}, byte: {byte}): invalid utf-8: invalid UTF-8 in field {field} near byte index {index}"
            );
            return (std::str::from_utf8(&prefix[..byte]).unwrap(), message);
        }
        if raw.end_record {
            record += 1;
            byte = raw.suffix.end + 1;
            field = 0;
        } else {
            field += 1;
        }
    }
}
