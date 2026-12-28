mod benchmark;
mod diagnostics;
mod latex_options;
mod pdf_options;
use notum_latex::check as latex_check;
mod publish;
mod transfer;
use notum_svg::{Output, Prepared, Raster, Result, font_dir, language::ParseError};
use sha2::{Digest, Sha256};
use std::{
    env,
    path::{Path, PathBuf},
    process,
};

const USAGE: &str = "notum editor [INPUT.notum | INPUT.md | --smoke-test | --headless-smoke-test]
notum check INPUT.notum [--json] [--target latex [--template NAME] [--compile [--engine NAME]]]
  Offline LaTeX engines: tectonic (default), pdflatex, xelatex, lualatex
notum validate INPUT.notum [--json]  (check project language without layout)
notum lint INPUT.notum [--json]      (validate and suggest improvements)
notum import-math --shorthands  (default control names and replacements as JSON)
notum import-math INPUT.tex [--fragments] [--only NAME,NAME]  (print a reviewable @math block)
notum import-math INPUT.tex --recover --only NAME,NAME  (recover literal candidates for review)
notum preview INPUT.notum [--page N] [--out DIR]
notum pack INPUT.notum --out DIR
notum pack INPUT.notum --inspect
notum build INPUT.notum --project-settings [--bundle] [--out DIR] [--replace]
notum unpack FILE.notum-project --out NEW_DIR
notum reconcile BASE LOCAL INCOMING [--prefer local|incoming | --local PATH --incoming PATH ...] [--out NEW_DIR]
notum build INPUT.notum [--format pdf,html,png,svg,latex,latex-zip,pdf-ua1,pdf-a2u,press-proof] [--out DIR] [--replace] (default PDF)
  Additional build formats for independent validation, each requires --pdf-title TEXT
    pdf-ua1
    pdf-a2u --rgb-icc FILE
    press-proof --rgb-icc FILE --printer-icc FILE --print-condition TEXT --bleed-mm N
  Press proofs target PDF/X-4. Trim is inside the page. Preflight with your printer.
notum png INPUT.notum [--out DIR] [--replace]
notum svg INPUT.notum [--out DIR] [--replace]
notum export INPUT.notum [--out DIR] [--replace]
notum pdf INPUT.notum [--out DIR]
notum html INPUT.notum [--out DIR]
notum latex INPUT.notum [--zip] [--out DIR] [--replace]
  LaTeX options for latex, build and check --target latex:
    [--template article|report|book|thesis|ieee|acm|springer|elsevier|lncs|revtex|DIR]
    [--template-assets DIR] [--split] [--anonymous] [--language CODE] [--bibliography bibtex|biblatex] [--bib-style NAME]
    [--declaration TEXT] [--acknowledgements TEXT] (thesis)
  Use --body-only with latex or build to export a fragment.
notum bench INPUT.notum [--runs N]
notum fonts
notum --version
Manuscript commands also accept standalone .md and .markdown files.";

fn main() -> process::ExitCode {
    match run() {
        Ok(status) => status,
        Err(e) => {
            eprintln!("notum: {e}");
            process::ExitCode::FAILURE
        }
    }
}

fn describe_fonts() -> Result<()> {
    let dir = font_dir();
    let mut data = notum_fonts::text_faces(&dir)?;
    data.insert(3, notum_fonts::math_face(&dir)?);
    println!(
        "Font source: {}",
        if dir.as_os_str().is_empty() {
            "embedded".into()
        } else {
            dir.display().to_string()
        }
    );
    if let Some(dir) = notum_fonts::shared_fallback_dir()? {
        println!("Packaged fallbacks: {}", dir.display());
    }
    let names = notum_fonts::NAMES
        .map(PathBuf::from)
        .into_iter()
        .chain(notum_fonts::fallback_paths())
        .chain(notum_fonts::FALLBACK_NAMES.map(PathBuf::from))
        .chain([PathBuf::from(notum_fonts::MONO_NAME)]);
    for (name, bytes) in names.zip(data) {
        println!("{:x}  {}", Sha256::digest(bytes), name.display());
    }
    Ok(())
}

fn diagnostic(input: &Path, e: &(dyn std::error::Error + 'static)) -> String {
    let file = input.display();
    if let Some(err) = e.downcast_ref::<ParseError>() {
        let hint = if err.message.contains("unknown reference") {
            " (check the target id)"
        } else if err.message.contains("unknown citation") {
            " (check @sources)"
        } else {
            ""
        };
        return format!("{file}:{}:{}: {}{hint}", err.line, err.column, err.message);
    }
    let message = e.to_string();
    if let Some((line, reason)) = message
        .strip_prefix("line ")
        .and_then(|s| s.split_once(": "))
        && let Ok(n) = line.parse::<usize>()
    {
        let column = notum_assets::source(input)
            .ok()
            .and_then(|s| {
                s.lines()
                    .nth(n.saturating_sub(1))
                    .map(|line| 1 + line.chars().take_while(|c| c.is_whitespace()).count())
            })
            .unwrap_or(1);
        return format!("{file}:{n}:{column}: {reason}");
    }
    format!("{file}: {message}")
}

fn import_math(input: &Path, mode: Option<&str>, only: &[&str]) -> Result<()> {
    use notum_math_expand::{MAX_IMPORT, extract_recovered, extract_selected};
    use std::{
        fs::File,
        io::{Read, Write},
    };
    let file = File::open(input)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > MAX_IMPORT as u64 {
        return Err("expected a regular TeX source file up to 16 MiB".into());
    }
    let mut src = String::new();
    file.take(MAX_IMPORT as u64 + 1).read_to_string(&mut src)?;
    let migration = if mode == Some("--recover") {
        extract_recovered(&src, only)?
    } else {
        extract_selected(&src, mode == Some("--fragments"), only)?
    };
    let mut line = 1;
    let mut prev = 0;
    for diagnostic in &migration.diagnostics {
        line += src[prev..diagnostic.offset]
            .bytes()
            .filter(|&c| c == b'\n')
            .count();
        prev = diagnostic.offset;
        eprintln!("{}:{line}: {}", input.display(), diagnostic.message);
    }
    if migration.imported == 0 {
        return Err("no compatible mathematical declarations found".into());
    }
    std::io::stdout()
        .lock()
        .write_all(migration.source.as_bytes())?;
    Ok(())
}

fn run() -> Result<process::ExitCode> {
    let mut args = env::args_os().skip(1);
    let command = args.next().ok_or(USAGE)?;
    let cmd = command.to_str().ok_or(USAGE)?;
    if matches!(cmd, "check" | "validate" | "lint") {
        return diagnostics::run(cmd, args);
    }
    execute(cmd, args)?;
    Ok(process::ExitCode::SUCCESS)
}

fn execute(cmd: &str, mut args: impl Iterator<Item = std::ffi::OsString>) -> Result<()> {
    match cmd {
        "reconcile" => return transfer::reconcile(args),
        "pack" | "unpack" => return transfer::run(cmd, args),
        "--help" | "-h" => {
            println!("{USAGE}");
            return Ok(());
        }
        "--version" | "-V" => {
            println!("notum {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        "import-math" => {
            let input = args.next().ok_or(USAGE)?;
            if input == "--shorthands" {
                if args.next().is_some() {
                    return Err(USAGE.into());
                }
                let defaults = notum_math_expand::shorthand_commands()
                    .filter_map(|(name, _)| {
                        notum_math_expand::shorthand_expansion(name).map(|value| (name, value))
                    })
                    .collect::<std::collections::BTreeMap<_, _>>();
                println!("{}", serde_json::to_string(&defaults)?);
                return Ok(());
            }
            let mut mode = None;
            let mut selected = None;
            while let Some(flag) = args.next() {
                match flag.to_str() {
                    Some("--fragments") if mode.is_none() => mode = Some("--fragments"),
                    Some("--recover") if mode.is_none() => mode = Some("--recover"),
                    Some("--only") if selected.is_none() => {
                        selected = Some(args.next().ok_or(USAGE)?.into_string().map_err(|_| USAGE)?)
                    }
                    _ => return Err(USAGE.into()),
                }
            }
            let names = selected
                .as_deref()
                .into_iter()
                .flat_map(|s| s.split(','))
                .collect::<Vec<_>>();
            return import_math(Path::new(&input), mode, &names);
        }
        "editor" => {
            // Resolve only the companion from our own installation. Ordinary
            // CLI commands also work when this binary is installed alone.
            let editor = env::current_exe()?
                .with_file_name(format!("notum-editor{}", env::consts::EXE_SUFFIX));
            if !editor.is_file() {
                return Err("notum-editor is missing. Install the editor beside notum or use ./notum editor from the checkout".into());
            }
            let mut child = process::Command::new(editor);
            child.args(args);
            #[cfg(unix)]
            {
                use std::os::unix::process::CommandExt;
                return Err(child.exec().into());
            }
            #[cfg(not(unix))]
            {
                process::exit(child.status()?.code().unwrap_or(1));
            }
        }
        "fonts" if args.next().is_none() => return describe_fonts(),
        "preview" | "export" | "build" | "bench" | "pdf" | "html" | "png" | "svg" | "latex" => {}
        _ => return Err(USAGE.into()),
    }
    let input = PathBuf::from(args.next().ok_or(USAGE)?);
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|name| !matches!(*name, "." | ".."))
        .ok_or("invalid source name")?;
    let mut formats = std::collections::BTreeSet::new();
    let mut out = Path::new("build").join(if cmd == "build" { stem } else { cmd });
    let (mut page, mut runs, mut replace) = (1, 11, false);
    let mut options = latex_options::LatexOptions::default();
    let mut publication = pdf_options::Publication::default();
    let mut replay = false;
    let mut bundle = false;
    while let Some(flag) = args.next() {
        match (cmd, flag.to_str()) {
            ("latex", Some("--zip")) => {
                formats.insert("latex-zip".to_owned());
            }
            ("latex" | "build", _) if options.parse(&flag, &mut args)? => {}
            ("build", _) if publication.parse(&flag, &mut args)? => {}
            ("build" | "png" | "svg" | "export" | "latex", Some("--replace")) => replace = true,
            ("build", Some("--bundle")) if !bundle => bundle = true,
            ("build", Some("--project-settings")) if !replay => replay = true,
            ("build", Some("--format")) => {
                let list = args.next().ok_or(USAGE)?;
                for format in list.to_str().ok_or(USAGE)?.split(',').map(str::trim) {
                    if !matches!(
                        format,
                        "pdf"
                            | "html"
                            | "png"
                            | "svg"
                            | "latex"
                            | "latex-zip"
                            | "pdf-ua1"
                            | "pdf-a2u"
                            | "press-proof"
                    ) {
                        return Err(format!(
                            "unknown output format '{format}', expected pdf, html, png, svg, latex, latex-zip, pdf-ua1, pdf-a2u or press-proof"
                        )
                        .into());
                    }
                    formats.insert(format.to_owned());
                }
            }
            (
                "preview" | "build" | "export" | "html" | "pdf" | "png" | "svg" | "latex",
                Some("--out"),
            ) => out = args.next().ok_or(USAGE)?.into(),
            ("preview", Some("--page")) => {
                page = args.next().ok_or(USAGE)?.to_str().ok_or(USAGE)?.parse()?
            }
            ("bench", Some("--runs")) => {
                runs = args.next().ok_or(USAGE)?.to_str().ok_or(USAGE)?.parse()?
            }
            _ => return Err(USAGE.into()),
        }
    }
    let compile_err = |e: Box<dyn std::error::Error>| diagnostic(&input, e.as_ref());
    if cmd == "bench" {
        return benchmark::run(&input, runs).map_err(|e| compile_err(e).into());
    }
    if replay {
        if !formats.is_empty() {
            return Err("--project-settings selects its own formats".into());
        }
        let root = input
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("invalid source name")?;
        let request = notum_assets::BuildRequest::read(
            input.parent().ok_or("missing project directory")?,
            root,
        )?
        .ok_or("no shared settings for this manuscript")?;
        if !options.is_empty() {
            return Err("do not override portable LaTeX settings".into());
        }
        let src = notum_assets::source(&input).map_err(compile_err)?;
        let (rgb, printer) = publication.inputs()?;
        if request.title.is_some() {
            eprintln!(
                "warning: profile candidates require independent validation and human review"
            );
        }
        return publish::generation(&out, replace, |files| {
            if bundle {
                let zip = notum_publish::replay_confirmed(&input, &src, rgb, printer, &request)?;
                let name = if request.anonymous {
                    "submission"
                } else {
                    stem
                };
                return files.add(&format!("{name}.delivery.zip"), &zip);
            }
            notum_publish::deliver(&input, &src, rgb, printer, &request, |name, bytes| {
                files.add(name, bytes)
            })
        });
    }
    if bundle {
        return Err("--bundle requires --project-settings".into());
    }
    if formats.is_empty() {
        formats.insert(
            match cmd {
                "export" => "svg",
                "build" => "pdf",
                _ => cmd,
            }
            .to_owned(),
        );
    }
    let tex = formats.contains("latex");
    let profiles = publication.targets(&formats)?;
    let zip = formats.contains("latex-zip");
    let settings = options.finish(tex || zip, false)?;
    if settings.anonymous
        && formats
            .iter()
            .any(|f| !matches!(f.as_str(), "latex" | "latex-zip"))
    {
        eprintln!(
            "warning: --anonymous applies only to LaTeX. Other formats retain author details."
        );
    }
    let src = notum_assets::source(&input).map_err(compile_err)?;
    let base = input.parent().unwrap_or(Path::new("."));
    let (_, parsed) = notum_document::Project::parse_as(
        &src,
        base,
        notum_svg::SourceKind::for_path(&input).unwrap_or_default(),
    )
    .map_err(compile_err)?;
    let prepared = Prepared::new(parsed.paper, base).map_err(compile_err)?;
    let html = formats
        .contains("html")
        .then(|| notum_html::export_prepared(&prepared))
        .transpose()
        .map_err(compile_err)?;
    if cmd == "html"
        && let Some(article) = &html
    {
        return publish::file(&out, &format!("{stem}.html"), article.as_bytes());
    }
    let latex = (tex || zip)
        .then(|| notum_latex::export_prepared_with(&prepared, &settings))
        .transpose()
        .map_err(compile_err)?;
    if let Some(project) = &latex {
        for warning in &project.warnings {
            eprintln!("warning: {warning}");
        }
    }
    let logical = |files: &mut publish::Files<'_>| -> Result<()> {
        if let Some(article) = &html {
            files.add(&format!("{stem}.html"), article.as_bytes())?;
        }
        if let Some(project) = &latex {
            if tex {
                let root = if settings.custom.is_some() || settings.split {
                    "main"
                } else if settings.anonymous {
                    "submission"
                } else {
                    stem
                };
                files.add(&format!("{root}.tex"), project.source.as_bytes())?;
                for (name, bytes) in &project.files {
                    files.add(name, bytes)?;
                }
            }
            if zip {
                let name = if settings.anonymous {
                    "submission"
                } else {
                    stem
                };
                files.add(&format!("{name}.zip"), &project.zip()?)?;
            }
        }
        Ok(())
    };
    let png = formats.contains("png");
    let pdf = formats.contains("pdf") || !profiles.is_empty();
    let svg = formats.contains("svg");
    if !png && !pdf && !svg && cmd != "preview" {
        return publish::generation(&out, replace, logical);
    }
    let target = match (pdf || png, svg) {
        (true, false) => Output::Print,
        (true, true) => Output::SvgAndPrint,
        (false, _) if cmd == "preview" => Output::PrintPage(page),
        (false, _) => Output::Svg,
    };
    let faces = font_dir();
    let (pages, report) = prepared.typeset(&faces, target).map_err(compile_err)?;
    for warning in &report.warnings {
        eprintln!("warning: {warning}");
    }
    match cmd {
        "preview" => publish::file(
            &out,
            &format!("{stem}-{page}.png"),
            &Raster::new(&report)?.preview(1)?,
        )?,
        "pdf" => publish::file(
            &out,
            &format!("{stem}.pdf"),
            &notum_pdf::export_placed_in(&report.pages, &faces, notum_pdf::Profile::Standard, base)
                .map_err(compile_err)?,
        )?,
        _ => publish::generation(&out, replace, |files| {
            logical(files)?;
            if formats.contains("pdf") {
                files.add(
                    &format!("{stem}.pdf"),
                    &notum_pdf::export_placed_in(
                        &report.pages,
                        &faces,
                        notum_pdf::Profile::Standard,
                        base,
                    )
                    .map_err(compile_err)?,
                )?;
            }
            for (suffix, profile) in profiles {
                let data = notum_pdf::export_placed_in(&report.pages, &faces, profile, base)
                    .map_err(compile_err)?;
                files.add(&format!("{stem}.{suffix}.pdf"), &data)?;
                eprintln!(
                    "warning: {suffix} is a candidate for independent validation and human review"
                );
            }
            if svg || png {
                let png = png
                    .then(|| {
                        // The largest actual canvas can be a later sheet or a spread.
                        let limit = report
                            .pages
                            .iter()
                            .map(|p| png_workers(p.width, p.height))
                            .min()
                            .unwrap_or(1);
                        Raster::new(&report).map(|r| (r, limit))
                    })
                    .transpose()?;
                write_pages(&pages, files, stem, png)?;
            }
            Ok(())
        })?,
    }
    Ok(())
}

// The default SVG viewport uses 96 pixels per inch. Budget 32 MiB for
// concurrent RGBA canvases. Parsed trees and encoder buffers are additional.
fn png_workers(width_pt: f64, height_pt: f64) -> usize {
    let pixels = |pt: f64| (pt * 96. / 72.).ceil() as usize;
    let area = pixels(width_pt) * pixels(height_pt);
    ((8 << 20) / area.max(1)).clamp(1, 8)
}

fn write_pages(
    pages: &[String],
    files: &mut publish::Files<'_>,
    stem: &str,
    png: Option<(Raster<'_>, usize)>,
) -> Result<()> {
    let write_svg = |files: &mut publish::Files<'_>, n: usize| -> Result<()> {
        if let Some(svg) = pages.get(n - 1) {
            files.add(&format!("notum-{n}.svg"), svg.as_bytes())?;
        }
        Ok(())
    };
    let Some((ref raster, limit)) = png else {
        for n in 1..=pages.len() {
            write_svg(files, n)?;
        }
        return Ok(());
    };
    let count = raster.page_count();
    let cpus = std::thread::available_parallelism().map_or(1, usize::from);
    let workers = limit.min(count).min(cpus);
    std::thread::scope(|scope| {
        // Keep one encoded page ahead per lane. A slow page or filesystem
        // sync needn't stall every painter. The writer still owns file order.
        let mut lanes = Vec::with_capacity(workers);
        for first in 1..=workers {
            let (send, recv) = std::sync::mpsc::sync_channel(1);
            let worker = workers > 1
                && std::thread::Builder::new()
                    .spawn_scoped(scope, move || {
                        for n in (first..=count).step_by(workers) {
                            let image = raster.preview_serial(n).map_err(|e| e.to_string());
                            if send.send(image).is_err() {
                                break;
                            }
                        }
                    })
                    .is_ok();
            // A single page, or a lane that failed to spawn, runs here.
            lanes.push(worker.then_some(recv));
        }
        for index in 0..count {
            let n = index + 1;
            write_svg(files, n)?;
            let image = match &lanes[index % workers] {
                Some(rx) => rx.recv()??,
                None if workers > 1 => raster.preview_serial(n)?,
                None => raster.preview(n)?,
            };
            files.add(&format!("{stem}-{n}.png"), &image)?;
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::png_workers;

    #[test]
    fn parallel_pngs_fit_the_canvas_budget() {
        let mm = |w, h| png_workers(w * 72. / 25.4, h * 72. / 25.4);
        assert_eq!(mm(215.9, 279.4), 8);
        assert_eq!(mm(210., 297.), 8);
        assert_eq!(mm(297., 420.), 4);
        assert_eq!(mm(500., 500.), 2);
        assert_eq!(mm(25., 25.), 8);
        assert_eq!(mm(1030., 1456.), 1);
    }
}
