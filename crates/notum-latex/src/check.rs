//! Optional, offline validation of a generated project. No TeX invocation on
//! ordinary export, and never run a typesetter in the manuscript directory.
use crate::Project;
use crate::Result;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const MAX_LOG: u64 = 16 << 20;
const TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Clone, Copy)]
pub struct Engine(&'static str);

impl Engine {
    pub fn parse(name: &str) -> Result<Self> {
        ["tectonic", "pdflatex", "xelatex", "lualatex"]
            .into_iter()
            .find(|&s| name == s)
            .map(Self)
            .ok_or_else(|| "expected --engine tectonic, pdflatex, xelatex or lualatex".into())
    }

    pub fn name(self) -> &'static str {
        self.0
    }

    pub fn check(self, project: &Project) -> Result<Report> {
        if project.biber && self.0 == "tectonic" {
            return Err(
                "BibLaTeX validation needs Biber. Use --engine xelatex, lualatex or pdflatex."
                    .into(),
            );
        }
        if self.0 == "pdflatex"
            && (project.requires_unicode || project.files.keys().any(|f| f.ends_with(".ttf")))
        {
            return Err("The supplied script fonts require a Unicode engine. Use --engine xelatex, lualatex or tectonic.".into());
        }
        project.validate_paths()?;
        let work = Work::new()?;
        fs::write(work.dir.join("main.tex"), &project.source)?;
        for (file, bytes) in &project.files {
            let path = work.dir.join(file);
            if let Some(dir) = path.parent() {
                fs::create_dir_all(dir)?;
            }
            fs::write(path, bytes)?;
        }
        let bibliography = !project.cited_keys.is_empty();
        if self.0 == "tectonic" {
            work.run(
                self.0,
                &[
                    "--only-cached",
                    "--untrusted",
                    "--keep-logs",
                    "--keep-intermediates",
                    "main.tex",
                ],
                project,
            )?;
        } else {
            let pass = || {
                work.run(
                    self.0,
                    &[
                        "-no-shell-escape",
                        "-halt-on-error",
                        "-interaction=nonstopmode",
                        "-file-line-error",
                        "main.tex",
                    ],
                    project,
                )
            };
            pass()?;
            if bibliography {
                let backend = if project.biber { "biber" } else { "bibtex" };
                work.run(backend, &["main"], project)?;
            }
            // Resolve forward labels, citations and table widths. Some classes
            // require a further pass after the first populated bibliography.
            for _ in 0..3 {
                pass()?;
                let log = read(&work.dir.join("main.log"))?;
                if !log.contains("Rerun")
                    && !log.contains("rerun LaTeX")
                    && !log.contains("undefined references")
                {
                    break;
                }
            }
        }
        let log = read(&work.dir.join("main.log"))?;
        if !fs::metadata(work.dir.join("main.pdf")).is_ok_and(|m| m.len() > 0) {
            return Err("LaTeX produced no PDF".into());
        }
        let mut report = inspect(project, &log);
        if !project.referenced_labels.is_empty() || bibliography {
            let aux = read(&work.dir.join("main.aux"))?;
            let bbl = if bibliography {
                read(&work.dir.join("main.bbl"))?
            } else {
                String::new()
            };
            if bibliography
                && !bbl.contains(if project.biber {
                    r"\entry{"
                } else {
                    r"\bibitem"
                })
            {
                return Err("no bibliography entries produced".into());
            }
            for (data, command, kind, expected) in [
                (&aux, r"\newlabel{", "reference", &project.referenced_labels),
                if project.biber {
                    (&bbl, r"\entry{", "citation", &project.cited_keys)
                } else {
                    (&aux, r"\bibcite{", "citation", &project.cited_keys)
                },
            ] {
                let labels: BTreeSet<_> = data
                    .lines()
                    .filter_map(|s| {
                        s.trim_start()
                            .strip_prefix(command)?
                            .split_once('}')
                            .map(|(id, _)| id)
                    })
                    .collect();
                for (target, line) in expected {
                    if !labels.contains(target.as_str()) {
                        report.push(
                            *line,
                            &format!("No LaTeX destination for {kind} {target}"),
                            true,
                        );
                    }
                }
            }
        }
        if bibliography {
            let blg = read(&work.dir.join("main.blg"))?;
            for message in blg
                .lines()
                .filter(|line| line.starts_with("Warning--") || line.contains("WARN - "))
            {
                let error = message.contains("didn't find a database entry");
                report.push(None, message, error);
            }
        }
        report.summary = Some(Summary {
            reference_targets: project.referenced_labels.len(),
            cited_works: project.cited_keys.len(),
            figure_files: project
                .files
                .keys()
                .filter(|file| file.starts_with("figure-") || file.starts_with("figures/figure-"))
                .count(),
        });
        Ok(report)
    }
}

pub struct Summary {
    pub reference_targets: usize,
    pub cited_works: usize,
    pub figure_files: usize,
}

#[derive(Default)]
pub struct Report {
    pub summary: Option<Summary>,
    pub pages: Option<usize>,
    pub issues: Vec<(bool, String)>,
}

impl Report {
    fn push(&mut self, line: Option<usize>, message: &str, error: bool) {
        let message = message
            .chars()
            .take(512)
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect::<String>();
        let message = match line {
            Some(n) => format!("line {n}: {message}"),
            None => message,
        };
        self.issues.push((error, message));
    }
}

fn number(s: &str) -> Option<usize> {
    s.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

fn tex_line(s: &str) -> Option<usize> {
    ["main.tex:", "at lines ", "at line ", "input line "]
        .iter()
        .find_map(|key| number(s.split_once(key)?.1))
}

fn location(project: &Project, text: &str) -> Option<usize> {
    if let Some((path, rest)) = text.split_once(".tex:") {
        let prefix = path.split_whitespace().last()?.trim_start_matches("./");
        return project.file_line(&format!("{prefix}.tex"), number(rest)?);
    }
    // Bare paragraph line numbers in multi-file logs do not identify a source file.
    if !project.file_lines.is_empty() || project.custom {
        return None;
    }
    project.manuscript_line(tex_line(text)?)
}

fn inspect(project: &Project, log: &str) -> Report {
    let mut report = Report::default();
    let mut seen = BTreeSet::new();
    // XeTeX omits input lines for missing characters. Attribute a character
    // only if every occurrence is in the same block of the source.
    let mut origins = BTreeMap::new();
    if log.contains("Missing character:") {
        for (path, contents) in std::iter::once(("main.tex", project.source.as_str())).chain(
            project.file_lines.keys().filter_map(|name| {
                Some((
                    name.as_str(),
                    std::str::from_utf8(project.files.get(name)?).ok()?,
                ))
            }),
        ) {
            for (i, text) in contents.lines().enumerate() {
                if text.starts_with('%') {
                    continue;
                }
                let line = project.file_line(path, i + 1);
                for ch in text.chars().filter(|ch| !ch.is_ascii()) {
                    let origin = origins.entry(ch).or_insert(line);
                    if *origin != line {
                        *origin = None;
                    }
                }
            }
        }
    }
    for text in log.lines() {
        if text.starts_with("Output written on main.") {
            report.pages = text.split_once('(').and_then(|(_, s)| number(s));
        }
        let missing = text.starts_with("Missing character:");
        let error = missing
            || text.contains("undefined references")
            || text.contains("undefined citations")
            || text.contains("multiply defined")
            || text.contains("multiply-defined")
            || text.contains("duplicate destination")
            || text.contains("destination with the same identifier")
            || (text.contains("Warning:")
                && text.contains("undefined")
                && (text.contains("Citation") || text.contains("Reference")));
        let warn = text.starts_with("Overfull ")
            || text.contains("Float too large")
            || text.starts_with("Package notum Warning:")
            || text.contains("Rerun to get")
            || text.contains("Rerun LaTeX")
            || text.contains("Table widths have changed");
        if !(error || warn) || !seen.insert(text) {
            continue;
        }
        let mut line = location(project, text);
        // XeTeX omits the input line from its missing-glyph messages.
        if missing
            && let Some(ch) = text
                .split_once("There is no ")
                .and_then(|(_, s)| s.chars().next())
        {
            line = origins.get(&ch).copied().flatten();
        }
        report.push(line, text, error);
    }
    report
}

struct Work {
    dir: PathBuf,
    start: Instant,
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Work {
    fn new() -> Result<Self> {
        let builder = fs::DirBuilder::new();
        #[cfg(unix)]
        let mut builder = builder;
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        for i in 0..100 {
            let dir = std::env::temp_dir().join(format!("notum-latex-{}-{i}", std::process::id()));
            match builder.create(&dir) {
                Ok(()) => {
                    return Ok(Self {
                        dir,
                        start: Instant::now(),
                    });
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        }
        Err("could not create private LaTeX check directory".into())
    }

    fn run(&self, program: &str, args: &[&str], project: &Project) -> Result<()> {
        let transcript = self.dir.join("console.txt");
        let output = fs::File::create(&transcript)?;
        let mut child = Command::new(program).args(args).current_dir(&self.dir)
            .env("openin_any", "p").env("openout_any", "p")
            .env_remove("TEXMFOUTPUT")
            .stdin(Stdio::null()).stdout(output.try_clone()?).stderr(output)
            .spawn().map_err(|e| format!("could not start {program} for LaTeX validation ({e}). Check the engine installation and PATH."))?;
        loop {
            if let Some(status) = child.try_wait()? {
                if status.success() {
                    return Ok(());
                }
                let console = read(&transcript)?;
                let detail = console
                    .lines()
                    .find(|s| {
                        s.contains(".tex:") && (s.starts_with("error: ") || s.starts_with("./"))
                            || s.starts_with("! ")
                    })
                    .or_else(|| {
                        console.lines().find(|s| {
                            s.starts_with("error:")
                                || s.contains("I couldn't open")
                                || s.contains("not found")
                                || s.contains("Error--")
                        })
                    })
                    .or_else(|| console.lines().rev().find(|s| !s.trim().is_empty()))
                    .unwrap_or("compilation failed");
                let loc = location(project, detail)
                    .map(|line| format!("line {line}: "))
                    .unwrap_or_default();
                let detail = detail
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(512)
                    .collect::<String>();
                return Err(format!("{loc}{program} failed ({status}). {detail}").into());
            }
            if self.start.elapsed() > TIMEOUT
                || fs::metadata(&transcript).is_ok_and(|m| m.len() > MAX_LOG)
            {
                let _ = child.kill();
                let _ = child.wait();
                return Err(
                    format!("{program} exceeded the 120 second or 16 MiB log limit").into(),
                );
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

fn read(path: &Path) -> Result<String> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(|e| {
            format!(
                "could not read LaTeX output {:?} ({e})",
                path.file_name().unwrap_or_default()
            )
        })?
        .take(MAX_LOG + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_LOG {
        return Err("LaTeX log exceeds 16 MiB".into());
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_line_numbers_include_packages_and_warnings() {
        let src = "@title { Geometry }\n\n# Notes\n\nA test with 米.\n\nAn unknown ☃.";
        let parsed = notum_parser::parse_spanned(src).unwrap();
        let project = crate::export(&parsed.paper, Path::new("."), Default::default()).unwrap();
        let line = project
            .source
            .lines()
            .position(|s| s.contains("A test"))
            .unwrap()
            + 1;
        assert_eq!(project.manuscript_line(1), None);
        assert_eq!(project.manuscript_line(line), Some(5));
        let log = format!(
            "Overfull \\hbox (2.1pt too wide) in paragraph at lines {line}--{line}\nMissing character: There is no ☃ (U+2603) in font test!\nLaTeX Warning: There were undefined references.\nOutput written on main.xdv (10 pages, 10 bytes)."
        );
        let report = inspect(&project, &log);
        assert_eq!(report.pages, Some(10));
        assert!(!report.issues[0].0 && report.issues[0].1.starts_with("line 5: "));
        assert!(report.issues[1].0 && report.issues[1].1.starts_with("line 7: "));
        assert!(report.issues[2].0);
        assert_eq!(tex_line("./main.tex:35: Missing $ inserted."), Some(35));
    }
}
