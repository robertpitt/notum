//! Human and JSON views of the same analysis. Output commands retain their
//! existing fail-fast handling and never pay for an extra analysis pass.
use crate::{
    ParseError, Result, USAGE,
    latex_check::{Engine, Summary},
};
use notum_analysis::{Analysis, inspect};
use notum_diagnostics::{Diagnostic, Encoding, FileId, Severity, SourceMap, Span};
use notum_document::{Project, SourceKind};
use notum_svg::{Output, Prepared, font_dir};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::ExitCode,
};
use unicode_width::UnicodeWidthStr;

const ROOT: FileId = FileId(0);

pub fn run(cmd: &str, args: impl Iterator<Item = OsString>) -> Result<ExitCode> {
    let mut input = None;
    let mut json = false;
    let mut latex = false;
    let mut lint = cmd == "lint";
    let mut syntax_only = cmd == "lint";
    let mut strict = false;
    let mut options = crate::latex_options::LatexOptions::default();
    let mut compile = false;
    let mut engine = None;
    let mut args = args;
    while let Some(arg) = args.next() {
        if arg == "--json" && !json {
            json = true;
        } else if arg == "--lint" && !lint {
            lint = true;
        } else if arg == "--strict" && !strict {
            strict = true;
        } else if arg == "--syntax-only" && !syntax_only {
            syntax_only = true;
        } else if cmd != "lint" && arg == "--target" && !latex {
            if !args.next().is_some_and(|v| v == "latex") {
                return Err("expected --target latex".into());
            }
            latex = true;
        } else if cmd != "lint" && options.parse(&arg, &mut args)? {
            continue;
        } else if cmd != "lint" && arg == "--compile" && !compile {
            compile = true;
        } else if cmd != "lint" && arg == "--engine" && engine.is_none() {
            let name = args.next().ok_or(USAGE)?;
            engine = Some(Engine::parse(name.to_str().ok_or(USAGE)?)?);
        } else if !arg.as_encoded_bytes().starts_with(b"--") && input.is_none() {
            input = Some(PathBuf::from(arg));
        } else {
            return Err(USAGE.into());
        }
    }
    if syntax_only && latex {
        return Err("--syntax-only cannot be combined with --target latex".into());
    }
    let settings = options.finish(latex, true)?;
    if compile && !latex {
        return Err("--compile requires --target latex".into());
    }
    if engine.is_some() && !compile {
        return Err("--engine requires --compile".into());
    }
    if compile && engine.is_none() {
        engine = Some(Engine::parse("tectonic")?);
    }
    let latex = latex.then_some((settings, engine));
    let input = input.ok_or(USAGE)?;
    let base = input.parent().unwrap_or(Path::new("."));
    let kind = SourceKind::for_path(&input).unwrap_or_default();
    let (analysis, pages, summary) = match notum_assets::source(&input) {
        Err(e) => {
            let mut a = Analysis::default();
            a.diagnostics
                .push(Diagnostic::error("F0601", ROOT, 0..0, e.to_string()));
            (a, None, None)
        }
        Ok(src) if !syntax_only => check(src, base, kind, latex, lint),
        Ok(src) => (inspect(&src, base, kind, lint), None, None),
    };
    let view = View {
        input: &input,
        files: &analysis.files,
    };
    let ok = !analysis
        .diagnostics
        .iter()
        .any(|d| d.severity == Severity::Error || (strict && d.severity == Severity::Warning));
    if json {
        let diagnostics: Vec<_> = analysis.diagnostics.iter().map(|d| view.json(d)).collect();
        let mut result = json!({"command":cmd, "input":input.to_string_lossy(), "ok":ok, "pages":pages, "diagnostics":diagnostics});
        if let Some(engine) = engine {
            result["engine"] = json!(engine.name());
        }
        if let Some(stats) = summary {
            result["latex"] = json!({"reference_targets":stats.reference_targets,"cited_works":stats.cited_works,"figure_files":stats.figure_files});
        }
        println!("{result}");
    } else {
        for d in &analysis.diagnostics {
            view.print(d);
        }
        if ok && !crate::help::quiet() {
            if let Some(stats) = summary {
                println!(
                    "LaTeX checked {} reference targets, {} cited works and {} figure files",
                    stats.reference_targets, stats.cited_works, stats.figure_files
                );
            }
            match pages {
                Some(n) => println!(
                    "{} passed ({n} page{})",
                    input.display(),
                    if n == 1 { "" } else { "s" }
                ),
                None => println!("{} passed", input.display()),
            }
        }
    }
    Ok(if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// Add excerpts and suggested fixes to failed watch builds without paying
/// for a second analysis pass on the successful path.
pub fn explain(input: &Path) -> bool {
    let Ok(src) = notum_assets::source(input) else {
        return false;
    };
    let base = input.parent().unwrap_or(Path::new("."));
    let kind = SourceKind::for_path(input).unwrap_or_default();
    let analysis = inspect(&src, base, kind, false);
    let view = View {
        input,
        files: &analysis.files,
    };
    let mut explained = false;
    for diagnostic in &analysis.diagnostics {
        if diagnostic.severity == Severity::Error {
            view.print(diagnostic);
            explained = true;
        }
    }
    explained
}

// Keep the compiler authoritative for layout and resource limits.
fn check(
    src: String,
    base: &Path,
    kind: SourceKind,
    latex: Option<(notum_latex::Settings, Option<Engine>)>,
    lint: bool,
) -> (Analysis, Option<usize>, Option<Summary>) {
    let compiled = Project::parse_as(&src, base, kind).and_then(|(_, parsed)| {
        let prepared = Prepared::new(parsed.paper, base)?;
        if let Some((settings, engine)) = latex {
            let project = notum_latex::export_prepared_with(&prepared, &settings)?;
            let mut validation = Default::default();
            if let Some(engine) = engine {
                validation =
                    engine
                        .check(&project)
                        .unwrap_or_else(|error| crate::latex_check::Report {
                            issues: vec![(true, error.to_string())],
                            ..Default::default()
                        });
            }
            Ok((
                validation.pages,
                project.warnings,
                validation.issues,
                validation.summary,
            ))
        } else {
            let (_, report) = prepared.typeset(&font_dir(), Output::Check)?;
            Ok((Some(report.page_count), report.warnings, vec![], None))
        }
    });
    match compiled {
        Ok((pages, warnings, issues, summary)) => {
            let mut a = if lint {
                inspect(&src, base, kind, true)
            } else {
                Analysis::default()
            };
            if !warnings.is_empty() || !issues.is_empty() {
                if !lint {
                    a.files.add("main.notum", src);
                }
                for warning in warnings {
                    let mut d = compiler_message(&a.files, "F0802", &warning);
                    d.severity = Severity::Warning;
                    a.diagnostics.push(d);
                }
                for (error, message) in issues {
                    let mut d =
                        compiler_message(&a.files, if error { "F0803" } else { "F0804" }, &message);
                    if !error {
                        d.severity = Severity::Warning;
                    }
                    a.diagnostics.push(d);
                }
            }
            (a, pages, summary)
        }
        Err(e) => {
            let mut a = inspect(&src, base, kind, false);
            if let Some(err) = e.downcast_ref::<ParseError>() {
                if a.diagnostics.is_empty() {
                    a.diagnostics.push(Diagnostic::error(
                        "F0501",
                        ROOT,
                        err.span.clone(),
                        &err.message,
                    ));
                } else if err.message.starts_with("unknown reference ")
                    && let Some(d) = a.diagnostics.iter_mut().find(|d| {
                        d.code == "F0401"
                            && d.primary.file == ROOT
                            && err.span.contains(&d.primary.range.start)
                    })
                {
                    // Keep the traditional @ref command location alongside the exact key.
                    d.related.push(notum_diagnostics::Label {
                        span: ROOT.span(err.span.clone()),
                        message: err.message.clone(),
                    });
                }
            } else if a.diagnostics.is_empty() {
                a.diagnostics
                    .push(compiler_message(&a.files, "F0801", &e.to_string()));
            }
            (a, None, None)
        }
    }
}

fn compiler_message(files: &SourceMap, code: &'static str, message: &str) -> Diagnostic {
    if let Some((at, reason)) = notum_analysis::compiler_location(files, message) {
        return Diagnostic::error(code, ROOT, at..at, reason);
    }
    // A font loading failure, for example, has no source position.
    Diagnostic::error(code, FileId(usize::MAX), 0..0, message)
}

struct View<'a> {
    input: &'a Path,
    files: &'a SourceMap,
}

#[derive(Serialize)]
struct Location {
    path: String,
    start: usize,
    end: usize,
    line: usize,
    column: usize,
    end_line: usize,
    end_column: usize,
}

impl Location {
    fn label(&self) -> String {
        format!("{}:{}:{}", self.path, self.line, self.column)
    }
}

fn severity(s: Severity) -> &'static str {
    match s {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Information => "information",
        Severity::Hint => "hint",
    }
}

impl View<'_> {
    fn location(&self, span: &Span) -> Option<Location> {
        let start = self
            .files
            .position(span.file, span.range.start, Encoding::Scalar)?;
        let end = self
            .files
            .position(span.file, span.range.end, Encoding::Scalar)?;
        let path = if span.file == ROOT {
            self.input.to_owned()
        } else {
            self.input.parent()?.join(self.files.path(span.file)?)
        };
        Some(Location {
            path: path.to_string_lossy().into_owned(),
            start: span.range.start,
            end: span.range.end,
            line: start.line + 1,
            column: start.column + 1,
            end_line: end.line + 1,
            end_column: end.column + 1,
        })
    }

    fn json(&self, d: &Diagnostic) -> Value {
        let related: Vec<_> = d
            .related
            .iter()
            .map(|r| json!({"span":self.location(&r.span),"message":r.message}))
            .collect();
        let fixes: Vec<_> = d
            .fixes
            .iter()
            .map(|f| json!({"span":self.location(&f.span),"replacement":f.replacement}))
            .collect();
        json!({"code":d.code,"severity":severity(d.severity),"message":d.message,"incomplete":d.incomplete,
               "primary":self.location(&d.primary),"help":d.help,"related":related,"fixes":fixes})
    }

    fn print(&self, d: &Diagnostic) {
        let pos = self.location(&d.primary);
        let label = pos
            .as_ref()
            .map_or_else(|| self.input.display().to_string(), Location::label);
        eprintln!(
            "{label}: {} [{} {}]",
            d.message,
            crate::help::status(
                if d.severity == Severity::Error {
                    "31"
                } else {
                    "33"
                },
                severity(d.severity)
            ),
            d.code
        );
        if let Some(pos) = pos
            && let Some(line) = self.files.line(d.primary.file, pos.line - 1)
        {
            excerpt(line, pos.column - 1, d.primary.range.len());
        }
        for note in &d.related {
            if let Some(loc) = self.location(&note.span) {
                eprintln!("  {}: {}", loc.label(), note.message);
            }
        }
        if let Some(help) = &d.help {
            eprintln!("  help: {help}");
        }
        for fix in &d.fixes {
            if let Some(loc) = self.location(&fix.span) {
                let action = if fix.replacement.is_empty() {
                    "delete selection".to_string()
                } else if fix.span.range.is_empty() {
                    format!("insert {:?}", fix.replacement)
                } else {
                    format!("replace selection with {:?}", fix.replacement)
                };
                eprintln!("  fix at {}: {action}", loc.label());
            }
        }
    }
}

// Limit output even on lines containing large embedded images. Character
// positions address the source. Carets follow terminal display columns.
fn excerpt(line: &str, column: usize, len: usize) {
    let mut chars = line.chars().skip(column.saturating_sub(48));
    let prefix: String = chars.by_ref().take(column.min(48)).collect();
    let visible: String = chars.take(96).collect();
    let selected = &visible[..visible.floor_char_boundary(len.min(visible.len()))];
    let clean = |s: &str| s.replace('\t', "    ").replace(char::is_control, "�");
    let prefix = clean(&prefix);
    let pad = " ".repeat(prefix.width());
    let carets = "^".repeat(clean(selected).width().max(1));
    eprintln!("  | {prefix}{}\n  | {pad}{carets}", clean(&visible));
}
