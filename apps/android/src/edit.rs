//! The GPUI owner applies ordered UTF-16 changes to its UTF-8 source. Keep
//! one exact offset pair so adjacent typing need not rescan the manuscript.
#[derive(Default)]
pub struct Editor {
    pub revision: i64,
    units: usize,
    byte: usize,
}

#[derive(Debug)]
pub struct Change {
    pub revision: i64,
    pub start: i32,
    pub removed: i32,
    pub inserted: String,
}

impl Editor {
    fn position(&self, source: &str, target: usize) -> Option<usize> {
        let (mut units, mut byte) = (self.units, self.byte);
        if units > target && target < units - target {
            units = 0;
            byte = 0;
        }
        if units > target {
            for c in source[..byte].chars().rev() {
                units -= c.len_utf16();
                byte -= c.len_utf8();
                if units <= target {
                    break;
                }
            }
        } else if units < target {
            for c in source[byte..].chars() {
                units += c.len_utf16();
                byte += c.len_utf8();
                if units >= target {
                    break;
                }
            }
        }
        (units == target).then_some(byte)
    }

    pub fn cursor(&mut self, source: &str, offset: i32) -> Option<usize> {
        let units = offset.try_into().ok()?;
        let byte = self.position(source, units)?;
        self.units = units;
        self.byte = byte;
        Some(byte)
    }

    /// A negative start denotes an explicit recovery snapshot. A gap or
    /// split surrogate must never partly mutate the last good source.
    pub fn apply(&mut self, source: &mut String, change: Change) -> Option<()> {
        if change.start == -1 && change.revision >= self.revision {
            *source = change.inserted;
            *self = Self {
                revision: change.revision,
                ..Self::default()
            };
            return Some(());
        }
        if change.revision != self.revision.checked_add(1)? {
            return None;
        }
        let start = usize::try_from(change.start).ok()?;
        let end = start.checked_add(change.removed.try_into().ok()?)?;
        let from = self.position(source, start)?;
        let to = if start == end {
            from
        } else {
            self.position(source, end)?
        };
        source.replace_range(from..to, &change.inserted);
        self.byte = from + change.inserted.len();
        self.units = start + change.inserted.encode_utf16().count();
        self.revision = change.revision;
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_track_utf16_in_both_directions_and_recover_from_gaps() {
        let mut e = Editor::default();
        let mut text = String::from("a😀β\r\nz");
        let edit = |revision, start, removed, value: &str| Change {
            revision,
            start,
            removed,
            inserted: value.into(),
        };
        assert_eq!(e.cursor(&text, 4), Some(7));
        assert_eq!(e.cursor(&text, 2), None);
        assert_eq!(e.apply(&mut text, edit(1, 2, 1, "bad")), None);
        assert_eq!(text, "a😀β\r\nz");
        e.apply(&mut text, edit(1, 1, 2, "𐐀é")).unwrap();
        e.apply(&mut text, edit(2, 4, 0, "!")).unwrap();
        assert_eq!(text, "a𐐀é!β\r\nz");
        assert_eq!(e.cursor(&text, 3), Some(5));
        assert_eq!(e.cursor(&text, 6), Some(10));
        assert_eq!(e.apply(&mut text, edit(4, 0, 1, "")), None);
        assert_eq!(e.apply(&mut text, edit(3, 0, 99, "")), None);
        assert_eq!(e.revision, 2);
        e.apply(&mut text, edit(4, -1, 0, "recovered")).unwrap();
        assert_eq!(text, "recovered");
        assert_eq!(e.cursor(&text, 9), Some(9));
    }
}
