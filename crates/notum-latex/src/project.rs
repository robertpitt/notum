//! Project assembly uses emitted block boundaries. Manuscript text never supplies
//! paths, insertion instructions or executable template code.
use crate::{Project, Result, Settings, Template};
use notum_model::Paper;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

impl Settings {
    pub(crate) fn validate(&self) -> Result<()> {
        if self.body_only && (self.custom.is_some() || self.split) {
            return Err(
                "a body-only fragment cannot use a template directory or split project".into(),
            );
        }
        if self.template != Template::Thesis
            && (self.declaration.is_some() || self.acknowledgements.is_some())
        {
            return Err("declaration and acknowledgements require the thesis template".into());
        }
        for text in [&self.declaration, &self.acknowledgements]
            .into_iter()
            .flatten()
        {
            if text.trim().is_empty() || text.len() > 64 * 1024 {
                return Err("expected thesis text between 1 byte and 64 KiB".into());
            }
        }
        if self.custom.is_some()
            && !matches!(
                self.template,
                Template::Article | Template::Report | Template::Book
            )
        {
            return Err("a custom template requires article, report or book conventions".into());
        }
        Ok(())
    }
}

/// A portable archive path, including on case-insensitive Windows volumes.
pub fn valid_filename(name: &str) -> bool {
    name.len() <= 240
        && name.split('/').all(|s| {
            let stem = s.split('.').next().unwrap_or("").to_ascii_uppercase();
            !s.is_empty()
                && !s.starts_with('.')
                && !s.ends_with('.')
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-._".contains(&c))
                && !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
                && !(stem.len() == 4
                    && (stem.starts_with("COM") || stem.starts_with("LPT"))
                    && stem.as_bytes()[3].is_ascii_digit())
        })
}

fn slug(s: &str) -> String {
    let mut result = String::new();
    for word in s
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
    {
        if !result.is_empty() {
            result.push('-');
        }
        result.push_str(&word[..word.len().min(48 - result.len())].to_ascii_lowercase());
        if result.len() >= 47 {
            break;
        }
    }
    result
}

// Original PNGs can contain EXIF, timestamps and author comments. Preserve
// pixels, colour information and transparency while omitting those records.
fn scrub_png(data: &[u8]) -> Result<Vec<u8>> {
    let mut out = data.get(..8).ok_or("truncated PNG")?.to_vec();
    let mut rest = &data[8..];
    while rest.len() >= 12 {
        let n = u32::from_be_bytes(rest[..4].try_into()?) as usize;
        let (chunk, tail) = rest
            .split_at_checked(n.checked_add(12).ok_or("invalid PNG length")?)
            .ok_or("truncated PNG chunk")?;
        let tag = &chunk[4..8];
        if !matches!(tag, b"eXIf" | b"tEXt" | b"zTXt" | b"iTXt" | b"tIME") {
            out.extend_from_slice(chunk);
        }
        if tag == b"IEND" {
            return Ok(out);
        }
        rest = tail;
    }
    Err("missing PNG end marker".into())
}

pub(crate) fn prepare_figures(out: &mut Project, paper: &Paper, settings: &Settings) -> Result<()> {
    if settings.anonymous {
        for (file, data) in &mut out.files {
            if file.ends_with(".png") {
                *data = scrub_png(data)?;
            }
        }
        out.warnings.push("Anonymous review. Inspect the text, self-citations, figure contents and any supplied template files for identifying information.".into());
    }
    if settings.split {
        let mut paths = BTreeMap::new();
        for (&index, file) in &mut out.figure_files {
            let block = &paper.blocks[index];
            let count = paths.len() + 1;
            let new = paths.entry(file.clone()).or_insert_with(|| {
                let desc = if settings.anonymous {
                    String::new()
                } else {
                    slug(block.authored_label.as_deref().unwrap_or(&block.text))
                };
                let suffix = if desc.is_empty() {
                    desc
                } else {
                    format!("-{desc}")
                };
                format!(
                    "figures/figure-{count:02}{suffix}.{}",
                    file.rsplit('.').next().unwrap()
                )
            });
            *file = new.clone();
        }
        for (old, new) in paths {
            let data = out.files.remove(&old).ok_or("missing generated figure")?;
            out.files.insert(new, data);
        }
    }
    Ok(())
}

/// Export only the selected template's TeX sources and artwork. No symlink
/// following, executable invocation, implicit parent lookups or shell expansion.
fn load_template(root: &Path, out: &mut Project, styles_only: bool) -> Result<Option<String>> {
    if root.is_symlink() || !root.is_dir() {
        return Err("expected a LaTeX template directory containing main.tex".into());
    }
    let mut remaining = 32 << 20;
    let mut pending = vec![String::new()];
    let mut count = 0;
    let mut main = None;
    while let Some(folder) = pending.pop() {
        for entry in fs::read_dir(root.join(&folder))? {
            count += 1;
            if count > 256 {
                return Err("template exceeds 256 entries".into());
            }
            let entry = entry?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| "invalid template filename")?;
            if name.starts_with('.') {
                continue;
            }
            let path = format!("{folder}{name}");
            if !valid_filename(&path) {
                return Err(format!("invalid template path {path}").into());
            }
            let kind = entry.file_type()?;
            if kind.is_dir() {
                pending.push(format!("{path}/"));
                continue;
            }
            if !kind.is_file() {
                return Err(format!(
                    "symlinks and special files are forbidden in templates: {path}"
                )
                .into());
            }
            if !matches!(
                path.rsplit_once('.').map(|(_, s)| s),
                Some(
                    "tex"
                        | "cls"
                        | "clo"
                        | "sty"
                        | "def"
                        | "cfg"
                        | "bst"
                        | "bbx"
                        | "cbx"
                        | "lbx"
                        | "pdf"
                        | "jpg"
                        | "jpeg"
                        | "png"
                )
            ) {
                continue;
            }
            if path == "main.pdf" {
                continue;
            }
            if styles_only
                && !matches!(
                    path.rsplit_once('.').map(|(_, s)| s),
                    Some("cls" | "clo" | "sty" | "def" | "cfg" | "bst" | "bbx" | "cbx" | "lbx")
                )
            {
                continue;
            }
            let data = notum_assets::latex_file(root, &path, &mut remaining)?;
            if path == "main.tex" {
                main = Some(String::from_utf8(data)?);
            } else if out.files.insert(path.clone(), data).is_some() {
                return Err(format!("template name conflicts with generated file {path}").into());
            }
        }
    }
    Ok(main)
}

// Keep text and origins together when blocks move to named files or slots.
#[derive(Default)]
struct Part {
    text: String,
    lines: usize,
    origins: Vec<(std::ops::Range<usize>, usize)>,
}

impl Part {
    fn push(&mut self, s: &str, origin: Option<usize>) {
        let start = self.lines + 1;
        self.text.push_str(s);
        self.text.push('\n');
        self.lines += 1;
        if let Some(line) = origin {
            if let Some((range, last)) = self.origins.last_mut()
                && *last == line
                && range.end == start
            {
                range.end += 1;
            } else {
                self.origins.push((start..start + 1, line));
            }
        }
    }
    fn append(&mut self, other: &Self) {
        self.text.push_str(&other.text);
        let offset = self.lines;
        self.origins.extend(
            other
                .origins
                .iter()
                .map(|(r, n)| (r.start + offset..r.end + offset, *n)),
        );
        self.lines += other.lines;
    }
    // Leading spaces are ignored in normal paragraph mode. Leave verbatim
    // blocks and the breakable code writer's obeyspaces group byte-for-byte.
    fn indent_environments(&mut self) {
        let mut depth = 0usize;
        let mut literal = None;
        let source = std::mem::take(&mut self.text);
        self.text.reserve(source.len());
        for line in source.lines() {
            let command = line.trim_start();
            if let Some(end) = literal {
                if line == end {
                    literal = None;
                }
            } else if command == r"\begin{verbatim}" {
                literal = Some(r"\end{verbatim}");
            } else if command.ends_with(r"\obeyspaces") {
                literal = Some(r"\endgroup");
            } else {
                if command.starts_with(r"\end{") {
                    depth = depth.saturating_sub(1);
                }
                if !command.is_empty() {
                    let spaces = (depth.min(8) * 2).saturating_sub(line.len() - command.len());
                    self.text.extend(std::iter::repeat_n(' ', spaces));
                }
                if command.starts_with(r"\begin{") && !command.contains(r"\end{") {
                    depth += 1;
                }
            }
            self.text.push_str(line);
            self.text.push('\n');
        }
    }

    fn store(mut self, name: &str, out: &mut Project) -> Result<()> {
        if out.files.contains_key(name) {
            return Err(format!("duplicate project filename {name}").into());
        }
        if name.starts_with("chapters/") {
            self.indent_environments();
        }
        out.file_lines.insert(name.to_owned(), self.origins);
        out.files.insert(name.to_owned(), self.text.into_bytes());
        Ok(())
    }
}

#[derive(Default)]
struct Parts {
    preamble: Part,
    title: Part,
    abstract_text: Part,
    body: Part,
    references: Part,
}

impl Parts {
    fn merge(self, template: &str) -> Result<Part> {
        let mut result = Part::default();
        let mut seen = BTreeSet::new();
        let mut inside = false;
        let mut ended = false;
        let has_marker = |marker| template.lines().any(|line| line.trim() == marker);
        for line in template.lines() {
            let trim = line.trim();
            if trim == r"\begin{document}" {
                inside = true;
            }
            if trim == r"\end{document}" {
                inside = false;
                ended = true;
            }
            let Some(key) = trim.strip_prefix("% NOTUM:") else {
                result.push(line, None);
                continue;
            };
            if !seen.insert(key) {
                return Err(format!("duplicate template marker {key}").into());
            }
            if ended || (key == "PREAMBLE") == inside {
                return Err(format!("misplaced template marker {key}").into());
            }
            match key {
                "PREAMBLE" => result.append(&self.preamble),
                "TITLE" => result.append(&self.title),
                "ABSTRACT" => {
                    // Keep the default title before an explicitly placed abstract.
                    if !has_marker("% NOTUM:TITLE") {
                        result.append(&self.title);
                    }
                    result.append(&self.abstract_text);
                }
                "BODY" => {
                    if !seen.contains("ABSTRACT") {
                        if !seen.contains("TITLE") {
                            result.append(&self.title);
                        }
                        result.append(&self.abstract_text);
                    }
                    result.append(&self.body);
                    if !has_marker("% NOTUM:BIBLIOGRAPHY") {
                        result.append(&self.references);
                    }
                }
                "BIBLIOGRAPHY" if seen.contains("BODY") => result.append(&self.references),
                _ => return Err(format!("unknown or misplaced template marker {key}").into()),
            }
            if matches!(key, "TITLE" | "ABSTRACT") && seen.contains("BODY") {
                return Err(format!("{key} must precede BODY").into());
            }
        }
        if !seen.contains("PREAMBLE") || !seen.contains("BODY") || !ended {
            return Err("main.tex needs % NOTUM:PREAMBLE before the document and % NOTUM:BODY inside it, each on its own line".into());
        }
        Ok(result)
    }
}

fn chapter_name(index: usize, label: &str) -> String {
    let id = slug(label);
    format!(
        "chapters/{index:02}-{}.tex",
        if id.is_empty() { "chapter" } else { &id }
    )
}

pub(crate) fn finish(out: &mut Project, paper: &Paper, settings: &Settings) -> Result<()> {
    if let Some(root) = &settings.template_assets {
        let count = out.files.len();
        load_template(root, out, true)?;
        if count == out.files.len() {
            return Err("no class or style files in --template-assets directory".into());
        }
        out.validate_paths()?;
    }
    if !settings.split && settings.custom.is_none() {
        return Ok(());
    }
    let source = std::mem::take(&mut out.source);
    let mut lines = source.lines();
    let class = lines.next().ok_or("no LaTeX class")?;
    if lines.next_back() != Some(r"\end{document}") {
        return Err("incomplete LaTeX document".into());
    }
    let mut parts = Parts::default();
    let mut body = Part::default();
    let mut chapter: Option<String> = None;
    let mut index = 0;
    let mut front = true;
    let mut pre = true;
    let chapters = paper.blocks.iter().any(|b| b.kind == "chapter");
    let mut blocks = std::mem::take(&mut out.blocks).into_iter().peekable();
    if settings.split
        && let Some(bib) = out.files.remove("references.bib")
    {
        out.files.insert("bibliography/references.bib".into(), bib);
    }
    for (i, line) in lines.enumerate() {
        let n = i + 2;
        if pre && line == r"\begin{document}" {
            pre = false;
            continue;
        }
        if pre {
            let line = if settings.split && line.contains(r"\addbibresource{references.bib}") {
                line.replace(
                    r"\addbibresource{references.bib}",
                    r"\addbibresource{bibliography/references.bib}",
                )
            } else {
                line.to_owned()
            };
            parts.preamble.push(&line, None);
            continue;
        }

        while blocks.peek().is_some_and(|(_, range)| range.end <= n) {
            blocks.next();
        }
        let block = blocks.peek().filter(|(_, r)| r.contains(&n));
        let origin = out.manuscript_line(n);
        let mut kind = "";
        if let Some((id, range)) = block {
            let b = &paper.blocks[*id];
            kind = &b.kind;
            if !matches!(kind, "title" | "byline" | "abstract") {
                front = false;
            }
            if settings.split
                && n == range.start
                && b.container.is_none()
                && (matches!(kind, "chapter" | "appendix") || (!chapters && kind == "section"))
            {
                if let Some(name) = chapter.take() {
                    std::mem::take(&mut body).store(&name, out)?;
                } else {
                    parts.body.append(&std::mem::take(&mut body));
                }
                index += 1;
                let heading = b.text.strip_prefix(&b.prefix).unwrap_or(&b.text);
                if index == 1 {
                    parts.body.push("% Manuscript files in reading order", None);
                }
                let name = chapter_name(index, if settings.anonymous { "" } else { heading });
                parts.body.push(&format!(r"\input{{{name}}}"), origin);
                chapter = Some(name);
            }
        }
        if kind == "bibliography" {
            let line = if settings.split {
                line.replace(
                    r"\bibliography{references}",
                    r"\bibliography{bibliography/references}",
                )
            } else {
                line.to_string()
            };
            if settings.custom.is_some() {
                parts.references.push(&line, origin);
            } else {
                body.push(&line, origin);
            }
        } else if front && kind == "abstract" {
            parts.abstract_text.push(line, origin);
        } else if front {
            parts.title.push(line, origin);
        } else {
            body.push(line, origin);
        }
    }
    if let Some(name) = chapter {
        body.store(&name, out)?;
    } else if settings.split && !body.text.is_empty() {
        body.store("chapters/01-body.tex", out)?;
        parts.body.push(r"\input{chapters/01-body.tex}", None);
    } else {
        parts.body.append(&body);
    }
    if settings.split {
        std::mem::take(&mut parts.preamble).store("preamble.tex", out)?;
        parts
            .preamble
            .push("% Packages, document settings and title metadata", None);
        parts.preamble.push(r"\input{preamble.tex}", None);
    }
    let template = if let Some(dir) = &settings.custom {
        out.custom = true;
        load_template(dir, out, false)?.ok_or("missing main.tex in template directory")?
    } else {
        format!("{class}\n% NOTUM:PREAMBLE\n\\begin{{document}}\n% NOTUM:BODY\n\\end{{document}}\n")
    };
    let main = parts.merge(&template)?;
    out.source = main.text;
    out.lines = main.origins;
    out.validate_paths()?;
    Ok(())
}

impl Project {
    pub(crate) fn validate_paths(&self) -> Result<()> {
        let mut names = BTreeSet::from(["main.tex".to_owned()]);
        for name in self.files.keys() {
            let lower = name.to_ascii_lowercase();
            if !valid_filename(name) || !names.insert(lower.clone()) {
                return Err(format!("invalid LaTeX project filename {name}").into());
            }
        }
        for name in &names {
            if name
                .match_indices('/')
                .any(|(i, _)| names.contains(&name[..i]))
            {
                return Err(format!("project file and directory conflict at {name}").into());
            }
        }
        Ok(())
    }
}
