//! Editable LaTeX projects generated from the logical manuscript, before pagination.
#![forbid(unsafe_code)]

mod archive;
mod project;
pub use project::valid_filename;
pub use references::Bibliography;
#[cfg(not(target_family = "wasm"))]
pub mod check;
mod figures;
mod fonts;
mod math;
mod metadata;
mod notation;
mod references;
mod tables;
mod typography;
mod writer;

use notum_layout::{Prepared, Resources};
use notum_model::Paper;
use references::{bibliography, bibliography_preamble, citation};
use std::{collections::BTreeMap, path::Path};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Template {
    #[default]
    Article,
    Report,
    Book,
    Ieee,
    Acm,
    Springer,
    Elsevier,
    Lncs,
    Revtex,
    Thesis,
}

impl Template {
    pub const ALL: [Self; 10] = [
        Self::Article,
        Self::Report,
        Self::Book,
        Self::Thesis,
        Self::Ieee,
        Self::Acm,
        Self::Springer,
        Self::Elsevier,
        Self::Lncs,
        Self::Revtex,
    ];

    pub fn conference(self) -> bool {
        matches!(self, Self::Ieee | Self::Acm)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Article => "article",
            Self::Report => "report",
            Self::Book => "book",
            Self::Ieee => "ieee",
            Self::Acm => "acm",
            Self::Springer => "springer",
            Self::Elsevier => "elsevier",
            Self::Lncs => "lncs",
            Self::Revtex => "revtex",
            Self::Thesis => "thesis",
        }
    }
}

#[derive(Default, Clone, Copy, Debug)]
pub struct Options {
    pub template: Template,
    pub body_only: bool,
}

/// Application-selected publication settings. Never inferred from the manuscript.
#[derive(Default, Clone, Debug)]
pub struct Settings {
    pub options: Options,
    pub anonymous: bool,
    pub split: bool,
    pub bibliography: Bibliography,
    pub language: Option<String>,
    pub declaration: Option<String>,
    pub acknowledgements: Option<String>,
    /// User-selected directory containing a template with explicit insertion points.
    pub custom: Option<std::path::PathBuf>,
    /// Class and style files supplied separately by a publisher.
    pub template_assets: Option<std::path::PathBuf>,
}

impl From<Options> for Settings {
    fn from(options: Options) -> Self {
        Self {
            options,
            ..Self::default()
        }
    }
}
impl std::ops::Deref for Settings {
    type Target = Options;
    fn deref(&self) -> &Options {
        &self.options
    }
}

/// Relative, generated filenames only. Source is separate so the caller can name it.
#[derive(Default)]
pub struct Project {
    pub source: String,
    pub files: BTreeMap<String, Vec<u8>>,
    figure_files: BTreeMap<usize, String>,
    pub warnings: Vec<String>,
    pub requires_unicode: bool,
    pub biber: bool,
    custom: bool,
    blocks: Vec<(usize, std::ops::Range<usize>)>,
    file_lines: BTreeMap<String, Vec<(std::ops::Range<usize>, usize)>>,
    /// Destination keys and first manuscript use, for checking resolved auxiliary files.
    pub referenced_labels: BTreeMap<String, Option<usize>>,
    /// Cited keys and first manuscript use, including locators and grouped citations.
    pub cited_keys: BTreeMap<String, Option<usize>>,
    // One contiguous generated line range per block. Kept out of ZIP contents.
    lines: Vec<(std::ops::Range<usize>, usize)>,
}

impl Project {
    /// Map a one-based TeX body line to its original one-based manuscript line.
    /// Generated package declarations have no corresponding block.
    pub fn manuscript_line(&self, tex_line: usize) -> Option<usize> {
        self.file_line("main.tex", tex_line)
    }

    /// Resolve a one-based line in generated source, including split chapters.
    pub fn file_line(&self, path: &str, tex_line: usize) -> Option<usize> {
        let lines = if path == "main.tex" {
            &self.lines
        } else {
            self.file_lines.get(path)?
        };
        let i = lines.partition_point(|(range, _)| range.end <= tex_line);
        lines
            .get(i)
            .filter(|(range, _)| range.contains(&tex_line))
            .map(|(_, n)| *n)
    }
}

pub fn export(paper: &Paper, assets: &Path, options: Options) -> Result<Project> {
    export_with(paper, assets, &options.into())
}

pub fn export_prepared(prepared: &Prepared, options: Options) -> Result<Project> {
    export_prepared_with(prepared, &options.into())
}

pub fn export_with(paper: &Paper, assets: &Path, settings: &Settings) -> Result<Project> {
    article(paper, &Resources::load(paper, assets)?, settings)
}

pub fn export_prepared_with(prepared: &Prepared, settings: &Settings) -> Result<Project> {
    let (paper, resources) = prepared.article();
    article(paper, resources, settings)
}

fn article(paper: &Paper, resources: &Resources, settings: &Settings) -> Result<Project> {
    let mut conventions;
    let settings = if settings.custom.is_some()
        && settings.template == Template::Article
        && paper.blocks.iter().any(|b| b.kind == "chapter")
    {
        conventions = settings.clone();
        conventions.options.template = Template::Report;
        &conventions
    } else {
        settings
    };
    settings.validate()?;
    let mut out = Project::default();
    if settings.custom.is_some() || settings.template_assets.is_some() {
        out.warnings.push("Custom template. Compile only trusted TeX files and check the class and bibliography requirements.".into());
    }
    for block in &paper.blocks {
        if settings.anonymous && block.kind == "byline" {
            continue;
        }
        for cite in &block.cites {
            for key in &cite.keys {
                out.cited_keys.entry(key.clone()).or_insert(block.line);
            }
        }
        for run in &block.inlines {
            if let notum_model::InlineKind::Reference { target, .. } = &run.kind {
                out.referenced_labels
                    .entry(target.clone())
                    .or_insert(block.line);
            }
        }
    }
    figures::collect(paper, resources, &mut out)?;
    project::prepare_figures(&mut out, paper, settings)?;
    references::collect(paper, resources, &mut out, settings)?;
    out.source = writer::write(paper, &mut out, settings)?;
    let lines = out.source.lines().count();
    fonts::prepare(&mut out, settings, paper)?;
    // The project can travel without the CLI or editor that created it.
    // Keep the class declaration first for tools that inspect the first line.
    if !out.warnings.is_empty() {
        let notes = out
            .warnings
            .iter()
            .map(|w| format!("% {w}\n"))
            .collect::<String>();
        let at = out.source.find('\n').map_or(0, |i| i + 1);
        out.source.insert_str(at, &notes);
    }
    // Fonts and notes are inserted after the class, before any mapped lines.
    let extra = out.source.lines().count() - lines;
    for (range, _) in &mut out.lines {
        range.start += extra;
        range.end += extra;
    }
    for (_, range) in &mut out.blocks {
        range.start += extra;
        range.end += extra;
    }
    project::finish(&mut out, paper, settings)?;
    Ok(out)
}

fn figure_name(index: usize, out: &Project) -> Option<&str> {
    out.figure_files.get(&index).map(String::as_str)
}

fn escape(text: &str) -> String {
    fonts::escape(text)
}

fn escape_plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str(r"\textbackslash{}"),
            '^' => out.push_str(r"\textasciicircum{}"),
            '~' => out.push_str(r"\textasciitilde{}"),
            '{' | '}' | '&' | '$' | '%' | '#' | '_' => {
                out.push('\\');
                out.push(ch);
            }
            '\n' | '\r' | '\t' => out.push(' '),
            c if c.is_control() => out.push('\u{fffd}'),
            c => out.push(c),
        }
    }
    out
}
