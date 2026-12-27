//! Editable LaTeX projects generated from the logical manuscript, before pagination.
#![forbid(unsafe_code)]

mod archive;
mod figures;
mod fonts;
mod math;
mod metadata;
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
}

impl Template {
    pub fn name(self) -> &'static str {
        match self {
            Self::Article => "article",
            Self::Report => "report",
            Self::Book => "book",
            Self::Ieee => "ieee",
            Self::Acm => "acm",
        }
    }
}

#[derive(Default, Clone, Copy, Debug)]
pub struct Options {
    pub template: Template,
    pub body_only: bool,
}

/// Relative, generated filenames only. Source is separate so the caller can name it.
#[derive(Default)]
pub struct Project {
    pub source: String,
    pub files: BTreeMap<String, Vec<u8>>,
    figure_files: BTreeMap<usize, String>,
    pub warnings: Vec<String>,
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
        let i = self
            .lines
            .partition_point(|(range, _)| range.end <= tex_line);
        self.lines
            .get(i)
            .filter(|(range, _)| range.contains(&tex_line))
            .map(|(_, n)| *n)
    }
}

pub fn export(paper: &Paper, assets: &Path, options: Options) -> Result<Project> {
    article(paper, &Resources::load(paper, assets)?, options)
}

pub fn export_prepared(prepared: &Prepared, options: Options) -> Result<Project> {
    let (paper, resources) = prepared.article();
    article(paper, resources, options)
}

fn article(paper: &Paper, resources: &Resources, options: Options) -> Result<Project> {
    let mut out = Project::default();
    for block in &paper.blocks {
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
    references::collect(paper, resources, &mut out, options.template)?;
    out.source = writer::write(paper, &mut out, options)?;
    let lines = out.source.lines().count();
    fonts::prepare(&mut out, options, paper)?;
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
