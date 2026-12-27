//! Per-document settings for the export palette. Quick export commands retain
//! their original defaults, independent of this panel.
use notum_latex::{Bibliography, Options, Settings, Template};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Config {
    pub template: Template,
    pub anonymous: bool,
    pub split: bool,
    pub single: bool,
    pub body: bool,
    pub engine: Option<&'static str>,
    pub language: Option<&'static str>,
    pub style: Option<&'static str>,
    #[cfg(not(target_family = "wasm"))]
    pub compile: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Selection {
    Export,
    Reset,
    Class(Template),
    Engine(Option<&'static str>),
    Style(Option<&'static str>),
    Language(Option<&'static str>),
    Split,
    Single,
    Anonymous,
    Body,
    #[cfg(not(target_family = "wasm"))]
    Compile,
}

impl Config {
    pub fn settings(self) -> Settings {
        Settings {
            options: Options {
                template: self.template,
                body_only: self.body,
            },
            split: self.split,
            anonymous: self.anonymous,
            language: self.language.map(str::to_string),
            bibliography: match self.style {
                Some(name @ ("numeric" | "authoryear" | "apa" | "alphabetic")) => {
                    Bibliography::Biblatex(name.into())
                }
                Some(name) => Bibliography::Bibtex(name.into()),
                None => Bibliography::Auto,
            },
            ..Default::default()
        }
    }

    pub fn choices(self) -> Vec<(String, Selection)> {
        use Selection::*;
        let on = |b| if b { "On" } else { "Off" };
        let mut rows = vec![
            (
                format!(
                    "Export now    ·    {}    ·    {}",
                    self.template.name(),
                    if self.single {
                        "Source .tex"
                    } else {
                        "Project .zip"
                    }
                ),
                Export,
            ),
            (
                format!("Anonymous review    ·    {}", on(self.anonymous)),
                Anonymous,
            ),
            (
                format!(
                    "Split project into chapter files    ·    {}",
                    on(self.split)
                ),
                Split,
            ),
            (
                format!("Single source file (.tex)    ·    {}", on(self.single)),
                Single,
            ),
            (
                format!(
                    "Body only for an existing document    ·    {}",
                    on(self.body)
                ),
                Body,
            ),
        ];
        #[cfg(not(target_family = "wasm"))]
        rows.push((
            format!("Compile before saving    ·    {}", on(self.compile)),
            Compile,
        ));
        let mut option = |group: &str, name: &str, selected: bool, action| {
            let mark = if selected { "✓" } else { "  " };
            rows.push((format!("{mark}    {group}    {name}"), action));
        };
        for class in Template::ALL {
            option(
                "Template",
                class.name(),
                class == self.template,
                Class(class),
            );
        }
        option(
            "Bibliography",
            "Automatic",
            self.style.is_none(),
            Style(None),
        );
        if matches!(
            self.template,
            Template::Article | Template::Report | Template::Book | Template::Thesis
        ) {
            for name in [
                "IEEEtran",
                "plain",
                "plainnat",
                "apacite",
                "numeric",
                "authoryear",
                "alphabetic",
                "apa",
            ] {
                let family = if matches!(name, "numeric" | "authoryear" | "alphabetic" | "apa") {
                    "BibLaTeX + Biber"
                } else {
                    "BibTeX"
                };
                option(
                    "Bibliography",
                    &format!("{family}    {name}"),
                    self.style == Some(name),
                    Style(Some(name)),
                );
            }
        }
        option("Engine", "Automatic", self.engine.is_none(), Engine(None));
        for name in ["tectonic", "pdflatex", "xelatex", "lualatex"] {
            option(
                "Engine",
                name,
                self.engine == Some(name),
                Engine(Some(name)),
            );
        }
        option(
            "Language",
            "Use manuscript",
            self.language.is_none(),
            Language(None),
        );
        for name in [
            "en-US", "en-GB", "fr", "de", "es", "it", "pt", "pt-BR", "nl", "ru", "uk", "el", "ar",
            "he",
        ] {
            option(
                "Language",
                name,
                self.language == Some(name),
                Language(Some(name)),
            );
        }
        rows.push(("Reset LaTeX export options".into(), Reset));
        rows
    }

    pub fn select(&mut self, selection: Selection) {
        use Selection::*;
        match selection {
            Export => {}
            Reset => *self = Self::default(),
            Class(t) => {
                self.template = t;
                if !matches!(
                    t,
                    Template::Article | Template::Report | Template::Book | Template::Thesis
                ) {
                    self.style = None;
                }
            }
            Engine(e) => self.engine = e,
            Style(s) => self.style = s,
            Language(lang) => self.language = lang,
            Anonymous => self.anonymous = !self.anonymous,
            Single => {
                self.single = !self.single;
                self.split = false;
            }
            Split => {
                self.split = !self.split;
                self.single = false;
                self.body = false;
            }
            Body => {
                self.body = !self.body;
                self.split = false;
                #[cfg(not(target_family = "wasm"))]
                {
                    self.compile = false;
                }
            }
            #[cfg(not(target_family = "wasm"))]
            Compile => {
                self.compile = !self.compile;
                self.body = false;
            }
        }
    }

    pub fn prepare(self, project: &mut notum_latex::Project) -> notum_latex::Result<()> {
        let engine = self
            .engine
            .unwrap_or(if project.biber || project.requires_unicode {
                "xelatex"
            } else {
                "tectonic"
            });
        if project.biber && engine == "tectonic" {
            return Err("Select XeLaTeX, LuaLaTeX or pdfLaTeX for Biber.".into());
        }
        if project.requires_unicode && engine == "pdflatex" {
            return Err("Select a Unicode engine for this manuscript.".into());
        }
        #[cfg(not(target_family = "wasm"))]
        if self.compile {
            let report = notum_latex::check::Engine::parse(engine)?.check(project)?;
            if let Some((_, message)) = report.issues.iter().find(|(error, _)| *error) {
                return Err(message.clone().into());
            }
            if !report.issues.is_empty() {
                // TeX diagnostics may echo source. Only write a fixed comment.
                let at = project.source.find('\n').map_or(0, |i| i + 1);
                project.source.insert_str(at,"% The TeX engine reported warnings. Review the compiled document before submitting.\n");
            }
        }
        if let Some(engine) = self.engine {
            project
                .source
                .insert_str(0, &format!("% !TeX program = {engine}\n"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_do_not_create_invalid_file_combinations() {
        let mut c = Config::default();
        c.select(Selection::Single);
        c.select(Selection::Split);
        assert!(c.split && !c.single);
        c.select(Selection::Body);
        assert!(c.body && !c.split);
        c.select(Selection::Style(Some("apa")));
        assert!(c.settings().bibliography.biblatex());
        c.select(Selection::Class(Template::Acm));
        assert!(c.style.is_none());
        c.select(Selection::Reset);
        assert_eq!(c, Config::default());
    }
}
