use crate::{Project, Result};
impl Project {
    /// Package the editable source and only its dependencies.
    pub fn zip(&self) -> Result<Vec<u8>> {
        self.validate_paths()?;
        let mut archive = notum_assets::StoredZip::new(u32::MAX as usize);
        archive.add("main.tex", self.source.as_bytes())?;
        for (name, bytes) in &self.files {
            archive.add(name, bytes)?;
        }
        archive.finish()
    }
}
