//! Portable output preferences. Paths, active content, local profiles, build
//! destinations and permission to overwrite never come from the sender.
use super::{Result, mount, project};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, path::Path};

pub(super) const MAX_SETTINGS: usize = 16 << 10;

#[derive(Serialize, Deserialize, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct BuildRequest {
    pub version: u8,
    pub share: bool,
    pub formats: Vec<String>,
    pub template: Option<String>,
    #[serde(default)]
    pub split: bool,
    #[serde(default)]
    pub anonymous: bool,
    pub title: Option<String>,
    pub condition: Option<String>,
    pub bleed_mm: Option<f64>,
    pub rgb_sha256: Option<String>,
    pub printer_sha256: Option<String>,
}

impl BuildRequest {
    pub fn encode(&self) -> Result<Vec<u8>> {
        let bytes = serde_json::to_vec(self)?;
        Self::decode(&bytes)?;
        Ok(bytes)
    }
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > MAX_SETTINGS {
            return Err("project settings exceed 16 KiB".into());
        }
        let req: Self = serde_json::from_slice(bytes)?;
        if req.version != 1 || !req.share {
            return Err("expected version 1 settings approved for transfer with share=true".into());
        }
        let formats: BTreeSet<_> = req.formats.iter().map(String::as_str).collect();
        if formats.is_empty()
            || formats.len() != req.formats.len()
            || formats.iter().any(|s| {
                !matches!(
                    *s,
                    "pdf"
                        | "html"
                        | "svg"
                        | "png"
                        | "latex"
                        | "latex-zip"
                        | "pdf-ua1"
                        | "pdf-a2u"
                        | "press-proof"
                )
            })
        {
            return Err("expected a nonempty list of distinct supported formats".into());
        }
        let latex = formats.contains("latex") || formats.contains("latex-zip");
        if req.template.as_deref().is_some_and(|t| {
            !matches!(
                t,
                "article"
                    | "book"
                    | "report"
                    | "thesis"
                    | "ieee"
                    | "acm"
                    | "elsevier"
                    | "springer"
                    | "revtex"
                    | "lncs"
            )
        }) || (!latex && (req.template.is_some() || req.anonymous || req.split))
            || (req.anonymous && formats.iter().any(|t| !matches!(*t, "latex" | "latex-zip")))
        {
            return Err(
                "invalid LaTeX request. Anonymous builds must contain only LaTeX outputs".into(),
            );
        }
        let press = formats.contains("press-proof");
        let rgb = press || formats.contains("pdf-a2u");
        let title = rgb || formats.contains("pdf-ua1");
        let valid =
            |s: &str| !s.trim().is_empty() && s.len() <= 512 && !s.chars().any(char::is_control);
        if [req.title.as_deref(), req.condition.as_deref()]
            .into_iter()
            .flatten()
            .any(|s| !valid(s))
            || title != req.title.is_some()
            || press != req.condition.is_some()
            || press != req.bleed_mm.is_some()
            || req.bleed_mm.is_some_and(|v| !v.is_finite() || v <= 0.)
        {
            return Err("PDF profiles require a title. Only a press proof uses a condition and positive bleed".into());
        }
        for (needed, value) in [(rgb, &req.rgb_sha256), (press, &req.printer_sha256)] {
            if needed != value.is_some()
                || value.as_ref().is_some_and(|v| {
                    v.len() != 64
                        || !v
                            .bytes()
                            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
                })
            {
                return Err("pin each required ICC profile by its lowercase SHA-256".into());
            }
        }
        Ok(req)
    }

    /// Human-readable confirmation of the actions and local inputs required.
    pub fn summary(&self) -> String {
        let mut lines = vec![format!("Outputs   {}", self.formats.join(", "))];
        if self.formats.iter().any(|f| f.starts_with("latex")) {
            let class = self.template.as_deref().unwrap_or("article");
            let split = if self.split { " · split" } else { "" };
            let review = if self.anonymous { " · anonymous" } else { "" };
            lines.push(format!("LaTeX   {class}{split}{review}"));
        }
        if let Some(title) = &self.title {
            lines.push(format!("Title   {title}"));
        }
        if let (Some(press), Some(mm)) = (&self.condition, self.bleed_mm) {
            lines.push(format!("Print   {press} · {mm} mm bleed"));
        }
        for (kind, pin) in [("RGB", &self.rgb_sha256), ("Printer", &self.printer_sha256)] {
            if let Some(pin) = pin {
                lines.push(format!("{kind} ICC   SHA-256 {pin}"));
            }
        }
        lines.join("\n")
    }

    /// Optional companion of a specific root. Never replay it implicitly.
    pub fn read(dir: &Path, root: &str) -> Result<Option<Self>> {
        let path = super::relative_path(root)?;
        if path.file_name().and_then(|file| file.to_str()) != Some(root)
            || super::SourceKind::for_path(path).is_none()
        {
            return Err("settings require a root manuscript filename".into());
        }
        let name = format!("{root}.settings.json");
        if let Some(mount) = mount::lookup(dir) {
            if !mount.files().contains_key(&name) {
                return Ok(None);
            }
        } else {
            // A standalone browser tab has no filesystem and no companion
            // files. Projects supplied by the host use the mount above.
            #[cfg(target_family = "wasm")]
            return Ok(None);
            #[cfg(not(target_family = "wasm"))]
            if let Err(err) = dir.join(&name).symlink_metadata() {
                if err.kind() == std::io::ErrorKind::NotFound {
                    return Ok(None);
                }
                return Err(err.into());
            }
        }
        Self::decode(&project(dir, &name, MAX_SETTINGS)?).map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_are_scoped_to_a_manuscript() {
        for root in [
            "../book.notum",
            "dir/book.notum",
            "/main.notum",
            "a\\b.notum",
            "out.zip",
            "./a.notum",
        ] {
            assert!(BuildRequest::read(Path::new("."), root).is_err());
        }
    }

    #[test]
    fn only_explicitly_shared_and_consistent_settings_can_travel() {
        let req = br#"{"share":true,"version":1,"formats":["pdf","html"]}"#;
        let mut settings = BuildRequest::decode(req).unwrap();
        settings.share = false;
        assert!(settings.encode().is_err());
        settings.share = true;
        settings.anonymous = true;
        assert!(settings.encode().is_err());
        settings.anonymous = false;
        settings.formats.push("pdf".into());
        assert!(settings.encode().is_err());
        settings.formats = vec!["press-proof".into()];
        settings.title = Some("Guide".into());
        settings.bleed_mm = Some(3.0);
        settings.condition = Some("Draft".into());
        settings.rgb_sha256 = Some("a".repeat(64));
        assert!(settings.encode().is_err());
        settings.printer_sha256 = Some("b".repeat(64));
        assert_eq!(
            BuildRequest::decode(&settings.encode().unwrap()).unwrap(),
            settings
        );
        settings.printer_sha256 = Some("b".repeat(63));
        assert!(settings.encode().is_err());
    }
}
