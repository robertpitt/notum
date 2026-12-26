//! Pair delimiter runs after code spans and link labels have been consumed.
//! Store formatting changes at the two ends instead of revisiting every
//! enclosed character for each enclosing pair.
use super::{InlineFormat, Parsed, Part, Range, Token};

#[derive(Default)]
pub(super) struct Style {
    italic: usize,
    bold: usize,
    deleted: usize,
}

impl Style {
    pub(super) fn depth(&self) -> usize {
        self.italic + self.bold + self.deleted
    }

    pub(super) fn format(&self) -> InlineFormat {
        InlineFormat {
            bold: self.bold > 0,
            italic: self.italic > 0,
        }
    }

    // A run such as *one****two** can close, leave literal punctuation
    // and reopen. The middle characters inherit only the outer style.
    pub(super) fn apply(&mut self, d: &Delimiter) -> InlineFormat {
        if d.marker == b'~' {
            self.deleted = self.deleted + usize::from(d.opens > 0) - usize::from(d.closes > 0);
            return self.format();
        }
        self.italic -= d.closes - 2 * d.strong_close;
        self.bold -= d.strong_close;
        let between = self.format();
        self.italic += d.opens - 2 * d.strong_open;
        self.bold += d.strong_open;
        between
    }
}

#[derive(Clone, Copy)]
pub(super) struct Delimiter {
    marker: u8,
    can_open: bool,
    can_close: bool,
    size: usize,
    opens: usize,
    closes: usize,
    strong_open: usize,
    strong_close: usize,
}

impl Delimiter {
    fn free(&self) -> usize {
        self.size - self.opens - self.closes
    }

    pub(super) fn matched(&self) -> bool {
        self.opens + self.closes != 0
    }

    pub(super) fn leftover(&self, span: &Range<usize>) -> Option<Range<usize>> {
        (self.opens > 0 && self.closes > 0 && self.free() > 0)
            .then_some(span.start + self.closes..span.end - self.opens)
    }

    pub(super) fn boundaries(&self, span: &Range<usize>) -> (usize, usize) {
        let start = if self.closes > 0 {
            span.start
        } else {
            span.end - self.opens
        };
        let end = if self.opens > 0 {
            span.end
        } else {
            span.start + self.closes
        };
        (start, end)
    }

    fn accepts(self, open: Self) -> bool {
        if self.marker != open.marker {
            return false;
        }
        if self.marker == b'~' {
            return self.size == open.size;
        }
        // CommonMark's rule of three for intraword delimiter runs.
        !(self.can_open || open.can_close)
            || !(self.free() + open.free()).is_multiple_of(3)
            || self.free().is_multiple_of(3)
    }
}

fn punct(c: char) -> bool {
    c.is_ascii_punctuation() || (!c.is_ascii() && !c.is_alphanumeric() && !c.is_whitespace())
}

pub(super) fn delimiter(input: &str, span: Range<usize>, marker: u8) -> Option<Delimiter> {
    let size = span.len();
    if marker == b'~' && size > 2 {
        return None;
    }
    let before = input[..span.start].chars().next_back().unwrap_or(' ');
    let after = input[span.end..].chars().next().unwrap_or(' ');
    let left = !after.is_whitespace() && (!punct(after) || before.is_whitespace() || punct(before));
    let right =
        !before.is_whitespace() && (!punct(before) || after.is_whitespace() || punct(after));
    // GFM permits emphasis adjacent to another formatting marker.
    let adjacent = |c| marker != b'~' && matches!(c, '*' | '_' | '~');
    let left = left || adjacent(after);
    let right = right || adjacent(before);
    let can_open = left && (marker != b'_' || !right || punct(before));
    let can_close = right && (marker != b'_' || !left || punct(after));
    (can_open || can_close).then_some(Delimiter {
        marker,
        size,
        can_open,
        can_close,
        opens: 0,
        closes: 0,
        strong_open: 0,
        strong_close: 0,
    })
}

pub(super) fn pair(parts: &mut [Part]) -> Parsed<()> {
    let mut stack: Vec<usize> = Vec::new();
    // A failed match rules out the same prefix for later closers of this
    // marker, direction and length modulo three.
    let mut floor = [0usize; 18];
    for i in 0..parts.len() {
        let (previous, tail) = parts.split_at_mut(i);
        let Token::Delimiter(close) = &mut tail[0].token else {
            continue;
        };
        let group = match close.marker {
            b'*' => 0,
            b'_' => 6,
            _ => 12,
        };
        while close.can_close && close.free() != 0 {
            let key = group + 3 * usize::from(close.can_open) + close.free() % 3;
            let found = stack
                .iter()
                .enumerate()
                .rev()
                .take_while(|&(_, &j)| j >= floor[key])
                .find(
                    |&(_, &j)| matches!(previous[j].token, Token::Delimiter(d) if close.accepts(d)),
                );
            let Some((pos, &j)) = found else {
                floor[key] = i;
                break;
            };
            let Token::Delimiter(open) = &mut previous[j].token else {
                unreachable!()
            };
            let n = open.free().min(close.free()).min(2);
            open.opens += n;
            close.closes += n;
            open.strong_open += n / 2;
            close.strong_close += n / 2;
            if open.opens > 256 || close.closes > 256 {
                return Err((tail[0].span.clone(), "Markdown nesting exceeds 128 levels"));
            }
            stack.truncate(pos + usize::from(open.free() > 0));
        }
        if close.can_open && close.free() > 0 {
            stack.push(i);
        }
    }
    Ok(())
}
