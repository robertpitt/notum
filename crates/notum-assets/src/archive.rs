//! Deterministic, single-volume ZIP with stored entries. No ZIP64 or extraction.
use super::Result;
use std::{collections::BTreeMap, io::Write};
use unicode_normalization::UnicodeNormalization;

pub struct StoredZip {
    data: Vec<u8>,
    central: Vec<u8>,
    count: u16,
    limit: usize,
    paths: BTreeMap<String, (String, bool)>,
}

impl StoredZip {
    pub fn new(limit: usize) -> Self {
        Self {
            data: Vec::new(),
            central: Vec::new(),
            count: 0,
            limit: limit.min(u32::MAX as usize),
            paths: BTreeMap::new(),
        }
    }
    /// Append one regular file. Discard the archive on any error.
    pub fn add(&mut self, name: &str, bytes: &[u8]) -> Result<()> {
        if name.len() > 1024 || !name.split('/').all(super::package::component) {
            return Err("invalid archive path".into());
        }
        for end in name.match_indices('/').map(|(i, _)| i).chain([name.len()]) {
            let prefix = &name[..end];
            let is_file = end == name.len();
            let key: String = prefix.to_lowercase().nfc().collect();
            if self
                .paths
                .insert(key, (prefix.to_owned(), is_file))
                .is_some_and(|(old, file)| file || is_file || old != prefix)
            {
                return Err(format!("conflicting archive entry {name}").into());
            }
        }
        self.count = self.count.checked_add(1).ok_or("too many ZIP entries")?;
        let data = &mut self.data;
        let central = &mut self.central;
        // Two file headers, the path twice and space for the end record.
        if data
            .len()
            .saturating_add(central.len())
            .saturating_add(98 + 2 * name.len())
            .saturating_add(bytes.len())
            > self.limit
        {
            return Err(format!("ZIP exceeds the {} byte limit", self.limit).into());
        }
        let offset = u32::try_from(data.len())?;
        let length = u32::try_from(bytes.len())?;
        let crc = crc32fast::hash(bytes);
        let name_len = u16::try_from(name.len())?;
        // The local header and directory share the version through extra length.
        data.write_all(b"PK\x03\x04")?;
        central.write_all(b"PK\x01\x02\x14\x00")?;
        for header in [&mut *data, &mut *central] {
            // Version 2.0, UTF-8 flag for non-ASCII names, stored, midnight on 1980-01-01.
            header.write_all(&[
                20,
                0,
                0,
                if name.is_ascii() { 0 } else { 8 },
                0,
                0,
                0,
                0,
                33,
                0,
            ])?;
            header.write_all(&crc.to_le_bytes())?;
            header.write_all(&length.to_le_bytes())?;
            header.write_all(&length.to_le_bytes())?;
            header.write_all(&name_len.to_le_bytes())?;
            header.write_all(&[0; 2])?;
        }
        data.write_all(name.as_bytes())?;
        data.write_all(bytes)?;
        central.write_all(&[0; 10])?;
        central.write_all(&offset.to_le_bytes())?;
        central.write_all(name.as_bytes())?;

        Ok(())
    }
    pub fn finish(self) -> Result<Vec<u8>> {
        let Self {
            mut data,
            central,
            count,
            limit,
            ..
        } = self;
        if limit < 22 {
            return Err("ZIP exceeds configured limit".into());
        }
        let start = u32::try_from(data.len())?;
        let size = u32::try_from(central.len())?;
        data.extend(central);
        data.write_all(b"PK\x05\x06\0\0\0\0")?;
        data.write_all(&count.to_le_bytes())?;
        data.write_all(&count.to_le_bytes())?;
        data.write_all(&size.to_le_bytes())?;
        data.write_all(&start.to_le_bytes())?;
        data.write_all(&[0; 2])?;
        Ok(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cap_includes_directory_and_footer() {
        let mut zip = StoredZip::new(101);
        zip.add("a", b"x").unwrap();
        assert_eq!(zip.finish().unwrap().len(), 101);
        assert!(StoredZip::new(100).add("a", b"x").is_err());
        assert!(StoredZip::new(21).finish().is_err());
    }

    #[test]
    fn extraction_paths_are_unambiguous() {
        for (a, b) in [
            ("dir/file", "Dir/second"),
            ("a", "a"),
            ("a", "a/b"),
            ("a/b", "a"),
            ("café", "cafe\u{301}"),
            ("a", "../b"),
            ("a", "/b"),
            ("a", "b\\c"),
        ] {
            let mut zip = StoredZip::new(1000);
            zip.add(a, b"").unwrap();
            assert!(zip.add(b, b"").is_err(), "{b}");
        }
    }
}
