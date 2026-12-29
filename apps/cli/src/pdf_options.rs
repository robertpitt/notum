//! Profile resources are application inputs, never manuscript directives.
use crate::{Result, USAGE};
use notum_pdf::Profile;
use std::{
    collections::BTreeSet,
    ffi::{OsStr, OsString},
    fs,
    io::Read,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub(crate) struct Publication {
    title: Option<String>,
    rgb_path: Option<PathBuf>,
    printer_path: Option<PathBuf>,
    rgb: Option<Vec<u8>>,
    printer: Option<Vec<u8>>,
    condition: Option<String>,
    bleed: Option<f64>,
}

fn icc(path: &OsStr) -> Result<Vec<u8>> {
    let path = Path::new(path);
    let limit = 16 << 20;
    if !path.is_file() || path.metadata()?.len() > limit {
        return Err("expected a regular ICC file up to 16 MiB".into());
    }
    let mut data = Vec::new();
    fs::File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut data)?;
    if data.len() as u64 > limit {
        return Err("oversized ICC profile".into());
    }
    Ok(data)
}

type ProfileInputs<'a> = (Option<&'a [u8]>, Option<&'a [u8]>);

impl Publication {
    pub fn paths(&self) -> Vec<PathBuf> {
        self.rgb_path
            .iter()
            .chain(&self.printer_path)
            .cloned()
            .collect()
    }

    pub fn reload(&mut self) -> Result<()> {
        self.rgb = self
            .rgb_path
            .as_deref()
            .map(|p| icc(p.as_os_str()))
            .transpose()?;
        self.printer = self
            .printer_path
            .as_deref()
            .map(|p| icc(p.as_os_str()))
            .transpose()?;
        Ok(())
    }

    pub fn inputs(&self) -> Result<ProfileInputs<'_>> {
        if self.title.is_some() || self.condition.is_some() || self.bleed.is_some() {
            return Err("do not override portable PDF settings".into());
        }
        Ok((self.rgb.as_deref(), self.printer.as_deref()))
    }

    pub fn parse(
        &mut self,
        flag: &OsStr,
        args: &mut impl Iterator<Item = OsString>,
    ) -> Result<bool> {
        let mut value = || args.next().ok_or(USAGE);
        match flag.to_str() {
            Some("--pdf-title") if self.title.is_none() => {
                self.title = Some(value()?.into_string().map_err(|_| USAGE)?)
            }
            Some("--rgb-icc") if self.rgb_path.is_none() => self.rgb_path = Some(value()?.into()),
            Some("--printer-icc") if self.printer_path.is_none() => {
                self.printer_path = Some(value()?.into())
            }
            Some("--print-condition") if self.condition.is_none() => {
                self.condition = Some(value()?.into_string().map_err(|_| USAGE)?)
            }
            Some("--bleed-mm") if self.bleed.is_none() => {
                self.bleed = Some(value()?.to_str().ok_or(USAGE)?.parse()?)
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    pub fn targets(&self, formats: &BTreeSet<String>) -> Result<Vec<(&'static str, Profile<'_>)>> {
        let ua = formats.contains("pdf-ua1");
        let archive = formats.contains("pdf-a2u");
        let press = formats.contains("press-proof");
        if !press && (self.printer.is_some() || self.condition.is_some() || self.bleed.is_some()) {
            return Err("printer settings require --format press-proof".into());
        }
        if !archive && !press && self.rgb.is_some() {
            return Err("--rgb-icc requires pdf-a2u or press-proof".into());
        }
        if !(ua || archive || press) {
            if self.title.is_some() {
                return Err("--pdf-title requires a publication profile".into());
            }
            return Ok(Vec::new());
        }
        let title = self
            .title
            .as_deref()
            .ok_or("publication profiles require --pdf-title")?;
        let mut targets = Vec::new();
        if ua {
            targets.push(("ua1", Profile::Ua1 { title }));
        }
        if archive || press {
            let rgb = self
                .rgb
                .as_deref()
                .ok_or("pdf-a2u and press-proof require --rgb-icc")?;
            if archive {
                targets.push(("a2u", Profile::A2u { title, rgb }));
            }
            if press {
                targets.push((
                    "proof",
                    Profile::Press {
                        title,
                        rgb,
                        cmyk: self.printer.as_deref().ok_or("missing --printer-icc")?,
                        condition: self
                            .condition
                            .as_deref()
                            .ok_or("missing --print-condition")?,
                        bleed_mm: self.bleed.ok_or("missing --bleed-mm")?,
                    },
                ));
            }
        }
        Ok(targets)
    }
}
