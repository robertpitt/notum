//! Deterministic, single-volume ZIP with stored entries. PNG and PDF assets
//! are already compressed. Reject sizes that would need ZIP64.
use crate::{Project, Result};
use std::io::Write;

impl Project {
    /// Package the editable source and only its dependencies.
    pub fn zip(&self) -> Result<Vec<u8>> {
        let count = u16::try_from(self.files.len() + 1)?;
        let mut data = Vec::new();
        let mut central = Vec::new();
        let source = ("main.tex", self.source.as_bytes());
        for (name, bytes) in std::iter::once(source).chain(
            self.files
                .iter()
                .map(|(name, bytes)| (name.as_str(), bytes.as_slice())),
        ) {
            if name.is_empty()
                || name.starts_with('.')
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b))
                || (name.eq_ignore_ascii_case("main.tex") && !data.is_empty())
            {
                return Err("invalid LaTeX project filename".into());
            }
            let offset = u32::try_from(data.len())?;
            let length = u32::try_from(bytes.len())?;
            let crc = crc32fast::hash(bytes);
            let name_len = u16::try_from(name.len())?;
            // The local header and directory share the version through extra length.
            data.write_all(b"PK\x03\x04")?;
            central.write_all(b"PK\x01\x02\x14\x00")?;
            for header in [&mut data, &mut central] {
                // Version 2.0, no flags, stored, midnight on 1980-01-01.
                header.write_all(&[20, 0, 0, 0, 0, 0, 0, 0, 33, 0])?;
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
