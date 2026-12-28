//! One parser for export and preflight. These choices never enter .notum.
use crate::{Result, USAGE};
use notum_latex::{Bibliography, Settings, Template};
use std::{
    collections::BTreeSet,
    ffi::{OsStr, OsString},
    path::PathBuf,
};

#[derive(Default)]
pub(crate) struct LatexOptions {
    settings: Settings,
    backend: Option<String>,
    style: Option<String>,
    seen: BTreeSet<String>,
}

impl LatexOptions {
    pub fn is_empty(&self) -> bool {
        self.seen.is_empty()
    }

    pub fn parse(
        &mut self,
        flag: &OsStr,
        args: &mut impl Iterator<Item = OsString>,
    ) -> Result<bool> {
        let Some(flag) = flag.to_str() else {
            return Ok(false);
        };
        let mut text = || args.next().ok_or(USAGE)?.into_string().map_err(|_| USAGE);
        match flag {
            "--template" => {
                let name = args.next().ok_or(USAGE)?;
                if let Some(template) = Template::ALL
                    .into_iter()
                    .find(|t| name.eq_ignore_ascii_case(t.name()))
                {
                    self.settings.options.template = template;
                } else {
                    let path = PathBuf::from(&name);
                    if !path.is_dir() {
                        return Err("expected LaTeX template article, report, book, thesis, ieee, acm, springer, elsevier, lncs, revtex or a template directory".into());
                    }
                    self.settings.custom = Some(path);
                }
            }
            "--template-assets" => {
                self.settings.template_assets = Some(PathBuf::from(args.next().ok_or(USAGE)?))
            }
            "--anonymous" => self.settings.anonymous = true,
            "--split" => self.settings.split = true,
            "--body-only" => self.settings.options.body_only = true,
            "--bibliography" => self.backend = Some(text()?),
            "--bib-style" => self.style = Some(text()?),
            "--language" => self.settings.language = Some(text()?),
            "--declaration" => self.settings.declaration = Some(text()?),
            "--acknowledgements" => self.settings.acknowledgements = Some(text()?),
            _ => return Ok(false),
        }
        if !self.seen.insert(flag.to_owned()) {
            return Err(format!("duplicate LaTeX option {flag}").into());
        }
        Ok(true)
    }

    pub fn finish(mut self, latex: bool, check: bool) -> Result<Settings> {
        if !latex && !self.seen.is_empty() {
            return Err(if check {
                "LaTeX options require --target latex"
            } else {
                "LaTeX options require latex or latex-zip output"
            }
            .into());
        }
        if check && self.settings.body_only {
            return Err("check requires a complete document".into());
        }
        self.settings.bibliography = match self.backend.as_deref() {
            None | Some("auto") if self.style.is_none() => Bibliography::Auto,
            None | Some("bibtex") => {
                Bibliography::Bibtex(self.style.unwrap_or_else(|| "IEEEtran".into()))
            }
            Some("biblatex") => {
                Bibliography::Biblatex(self.style.unwrap_or_else(|| "numeric".into()))
            }
            _ => {
                return Err(
                    "expected --bibliography bibtex or biblatex with an optional --bib-style"
                        .into(),
                );
            }
        };
        Ok(self.settings)
    }
}
