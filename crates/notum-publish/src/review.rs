//! File-level three-way comparison of offline handoffs. The author supplies
//! the common base. Never infer parentage from a timestamp or file name.
use notum_assets::{MAX_PACKAGE_BYTES, Package};
use notum_svg::{Result, decode_project};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Local,
    Incoming,
    SameEdit,
    Conflict,
}

/// Snapshots remain private so a decision always refers to the reviewed bytes.
pub struct Review {
    local: Package,
    incoming: Package,
    changes: BTreeMap<String, Change>,
}

impl Review {
    /// All three byte strings must be independently usable portable projects.
    pub fn new(base: &[u8], local: &[u8], incoming: &[u8]) -> Result<Self> {
        let base = decode_project(base)?;
        let local = decode_project(local)?;
        let incoming = decode_project(incoming)?;
        if base.root != local.root || base.root != incoming.root {
            return Err("choose three versions with the same manuscript filename".into());
        }
        let mut changes = BTreeMap::new();
        for name in base
            .files
            .keys()
            .chain(local.files.keys())
            .chain(incoming.files.keys())
            .collect::<BTreeSet<_>>()
        {
            let old = base.files.get(name);
            let left = local.files.get(name);
            let right = incoming.files.get(name);
            let change = match (left != old, right != old) {
                (false, false) => continue,
                (true, false) => Change::Local,
                (false, true) => Change::Incoming,
                (true, true) if left == right => Change::SameEdit,
                (true, true) => Change::Conflict,
            };
            changes.insert(name.clone(), change);
        }
        Ok(Self {
            local,
            incoming,
            changes,
        })
    }

    pub fn changes(&self) -> &BTreeMap<String, Change> {
        &self.changes
    }
    pub fn has_conflicts(&self) -> bool {
        self.changes.values().any(|c| *c == Change::Conflict)
    }
    /// Show both file identities without displaying untrusted manuscript contents.
    pub fn describe(&self, name: &str) -> Option<String> {
        use sha2::{Digest, Sha256};
        self.changes.get(name)?;
        let info = |pkg: &Package| match pkg.files.get(name) {
            None => "deleted".into(),
            Some(bytes) => format!(
                "{} bytes · SHA-256 {:x}",
                bytes.len(),
                Sha256::digest(bytes)
            ),
        };
        Some(format!(
            "{name}\n\nLocal   {}\nIncoming   {}",
            info(&self.local),
            info(&self.incoming)
        ))
    }

    pub fn summary(&self) -> String {
        if self.changes.is_empty() {
            return "All three projects match.".into();
        }
        self.changes
            .iter()
            .map(|(name, change)| {
                let label = match change {
                    Change::Local => "Local",
                    Change::Incoming => "Incoming",
                    Change::SameEdit => "Same edit",
                    Change::Conflict => "Conflict",
                };
                let removed = match (
                    self.local.files.contains_key(name),
                    self.incoming.files.contains_key(name),
                ) {
                    (false, false) => " (both deleted)",
                    (false, true) if *change != Change::Incoming => " (local deletion)",
                    (true, false) if *change != Change::Local => " (incoming deletion)",
                    _ => "",
                };
                format!("{label}   {name}{removed}")
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Keep one-sided changes and shared edits. For every conflict choose
    /// local (false) or incoming (true). None refuses ambiguous decisions.
    /// Revalidate the resulting dependency closure before returning any bytes.
    pub fn resolve(&self, prefer_incoming: Option<bool>) -> Result<Vec<u8>> {
        self.resolve_files(|_| prefer_incoming)
    }

    /// Let a caller decide independently for each conflicting file.
    pub fn resolve_files(&self, mut choose: impl FnMut(&str) -> Option<bool>) -> Result<Vec<u8>> {
        let mut files = BTreeMap::new();
        let mut remaining = MAX_PACKAGE_BYTES;
        let keys = self
            .local
            .files
            .keys()
            .chain(self.incoming.files.keys())
            .collect::<BTreeSet<_>>();
        for name in keys {
            let incoming = match self.changes.get(name) {
                Some(Change::Incoming) => true,
                Some(Change::Conflict) => choose(name).ok_or_else(|| {
                    format!("unresolved change in {name}. Choose a version explicitly")
                })?,
                _ => false,
            };
            let branch = if incoming {
                &self.incoming
            } else {
                &self.local
            };
            if let Some(b) = branch.files.get(name) {
                remaining = remaining
                    .checked_sub(b.len())
                    .ok_or("combined project exceeds the transfer limit")?;
                files.insert(name.clone(), b.clone());
            }
        }
        let merged = Package {
            root: self.local.root.clone(),
            files,
        }
        .encode()?;
        decode_project(&merged)
            .map_err(|e| format!("these changes cannot be built together: {e}"))?;
        Ok(merged)
    }
}
