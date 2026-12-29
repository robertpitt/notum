//! Shared build, watch and single-page preview pipeline.
use crate::{
    Result, USAGE, benchmark, diagnostic, latex_options, pdf_options, png_workers, publish, watch,
    write_pages,
};
use notum_svg::{Output, Prepared, Raster, font_dir};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    time::Duration,
};

pub fn run(cmd: &str, mut args: impl Iterator<Item = OsString>) -> Result<()> {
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
    let mut watching = false;
    let mut debounce = None;
    let mut open = false;
    let mut profile = None;
    let mut archive = false;
    let mut preview_format = None;
    let mut replay = false;
    let mut bundle = false;
    while let Some(flag) = args.next() {
        match (cmd, flag.to_str()) {
            ("build", Some("--watch")) if !watching => watching = true,
            ("build", Some("--debounce")) if debounce.is_none() => {
                let ms = args
                    .next()
                    .ok_or(USAGE)?
                    .to_str()
                    .ok_or(USAGE)?
                    .parse::<u64>()
                    .map_err(|_| "expected a non-negative number of milliseconds for --debounce")?;
                debounce = Some(Duration::from_millis(ms));
            }
            ("build" | "preview", Some("--open")) if !open => open = true,
            ("build", Some("--profile")) if profile.is_none() => {
                profile = Some(match args.next().ok_or(USAGE)?.to_str() {
                    Some("standard") => "pdf",
                    Some("ua1") => "pdf-ua1",
                    Some("a2u") => "pdf-a2u",
                    Some("x4") => "press-proof",
                    _ => return Err("expected --profile standard, ua1, a2u or x4".into()),
                });
            }
            ("preview", Some("--format")) if preview_format.is_none() => {
                preview_format = Some(match args.next().ok_or(USAGE)?.to_str() {
                    Some("svg") => "svg",
                    Some("png") => "png",
                    _ => return Err("expected --format png or svg for preview".into()),
                });
            }
            ("latex" | "build", Some("--zip")) if !archive => archive = true,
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
            _ => {
                return Err(format!(
                    "unexpected argument '{}'. Try 'notum {cmd} --help'.",
                    flag.to_string_lossy()
                )
                .into());
            }
        }
    }
    if !watching && debounce.is_some() {
        return Err("--debounce requires --watch".into());
    }
    if archive {
        if !formats.is_empty() && !formats.remove("latex") {
            return Err("--zip requires LaTeX output".into());
        }
        formats.insert("latex-zip".into());
    }
    if let Some(profile) = profile {
        if !formats.is_empty() && !formats.remove("pdf") {
            return Err("--profile requires PDF output".into());
        }
        formats.insert(profile.into());
    }
    let compile_err = |e: Box<dyn std::error::Error>| diagnostic(&input, e.as_ref());
    if cmd == "bench" {
        return benchmark::run(&input, runs).map_err(|e| compile_err(e).into());
    }
    if replay && !formats.is_empty() {
        return Err("--project-settings selects its own formats".into());
    }
    if replay && !options.is_empty() {
        return Err("do not override portable LaTeX settings".into());
    }
    if bundle && !replay {
        return Err("--bundle requires --project-settings".into());
    }
    if formats.is_empty() && !replay {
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
    publication.reload()?;
    if replay {
        publication.inputs()?;
    } else {
        publication.targets(&formats)?;
    }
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
    let replace = replace || watching;
    let mut plan = Plan {
        cmd,
        input: &input,
        stem,
        out: &out,
        formats,
        publication,
        settings,
        replace,
        replay,
        bundle,
        page,
        preview_format: preview_format.unwrap_or("png"),
    };
    let open_path = open.then(|| plan.open_path());
    if watching {
        let mut extra = plan.publication.paths();
        if replay {
            let root = input
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or("invalid source name")?;
            extra.push(input.with_file_name(format!("{root}.settings.json")));
        }
        if !crate::help::quiet() {
            let formats = if replay {
                "project settings".into()
            } else {
                plan.formats.iter().cloned().collect::<Vec<_>>().join(", ")
            };
            eprintln!(
                "Notum {}\n\n  Watching  {}\n  Output    {}\n  Formats   {formats}\n\nPress Ctrl+C to stop.\n",
                env!("CARGO_PKG_VERSION"),
                input.display(),
                out.display()
            );
        }
        return watch::run(
            &input,
            &out,
            extra,
            debounce.unwrap_or(Duration::from_millis(150)),
            open_path.as_deref(),
            |cache| {
                plan.publication.reload()?;
                plan.render(Some(cache))
            },
        );
    }
    plan.render(None)?;
    if !crate::help::quiet() && !matches!(cmd, "pdf" | "html" | "preview") {
        println!("{}", out.display());
    }
    if let Some(path) = open_path {
        watch::open(&path)?;
    }
    Ok(())
}

struct Plan<'a> {
    cmd: &'a str,
    input: &'a Path,
    stem: &'a str,
    out: &'a Path,
    formats: std::collections::BTreeSet<String>,
    publication: pdf_options::Publication,
    settings: notum_latex::Settings,
    replace: bool,
    replay: bool,
    bundle: bool,
    page: usize,
    preview_format: &'a str,
}

impl Plan<'_> {
    fn open_path(&self) -> PathBuf {
        let stem = self.stem;
        if self.cmd == "preview" {
            return self
                .out
                .join(format!("{stem}-{}.{}", self.page, self.preview_format));
        }
        for (format, extension) in [
            ("pdf", "pdf"),
            ("pdf-ua1", "ua1.pdf"),
            ("pdf-a2u", "a2u.pdf"),
            ("press-proof", "proof.pdf"),
            ("html", "html"),
            ("latex-zip", "zip"),
        ] {
            if self.formats.contains(format) {
                let name = if format == "latex-zip" && self.settings.anonymous {
                    "submission"
                } else {
                    stem
                };
                return self.out.join(format!("{name}.{extension}"));
            }
        }
        self.out.to_owned()
    }

    fn replay(&self) -> Result<()> {
        let Self {
            input,
            stem,
            out,
            replace,
            bundle,
            ref publication,
            ..
        } = *self;
        let compile_err = |e: Box<dyn std::error::Error>| diagnostic(input, e.as_ref());
        let root = input
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("invalid source name")?;
        let request = notum_assets::BuildRequest::read(
            input.parent().ok_or("missing project directory")?,
            root,
        )?
        .ok_or("no shared settings for this manuscript")?;
        let src = notum_assets::source(input).map_err(compile_err)?;
        let (rgb, printer) = publication.inputs()?;
        if request.title.is_some() {
            eprintln!(
                "warning: profile candidates require independent validation and human review"
            );
        }
        publish::stage(out, replace, |files| {
            if bundle {
                let zip = notum_publish::replay_confirmed(input, &src, rgb, printer, &request)?;
                let name = if request.anonymous {
                    "submission"
                } else {
                    stem
                };
                return files.add(&format!("{name}.delivery.zip"), &zip);
            }
            notum_publish::deliver(input, &src, rgb, printer, &request, |name, bytes| {
                files.add(name, bytes)
            })
        })
    }

    fn render(&self, mut cache: Option<&mut watch::Cache>) -> Result<()> {
        if self.replay {
            return self.replay();
        }
        let Self {
            cmd,
            input,
            stem,
            out,
            ref formats,
            ref publication,
            ref settings,
            replace,
            page,
            preview_format,
            ..
        } = *self;
        let tex = formats.contains("latex");
        let zip = formats.contains("latex-zip");
        let compile_err = |e: Box<dyn std::error::Error>| diagnostic(input, e.as_ref());
        let profiles = publication.targets(formats)?;
        let src = notum_assets::source(input).map_err(compile_err)?;
        let base = input.parent().unwrap_or(Path::new("."));
        let kind = notum_svg::SourceKind::for_path(input).unwrap_or_default();
        let prepared = if let Some(cache) = cache.as_deref_mut() {
            cache.prepare(src, base, kind).map_err(compile_err)?
        } else {
            let (_, parsed) =
                notum_document::Project::parse_as(&src, base, kind).map_err(compile_err)?;
            Prepared::new(parsed.paper, base).map_err(compile_err)?
        };
        let html = formats
            .contains("html")
            .then(|| notum_html::export_prepared(&prepared))
            .transpose()
            .map_err(compile_err)?;
        if cmd == "html"
            && let Some(article) = &html
        {
            return publish::file(out, &format!("{stem}.html"), article.as_bytes());
        }
        let latex = (tex || zip)
            .then(|| notum_latex::export_prepared_with(&prepared, settings))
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
            return publish::stage(out, replace, logical);
        }
        let target = match (pdf || png, svg) {
            (true, false) => Output::Print,
            (true, true) => Output::SvgAndPrint,
            (false, _) if cmd == "preview" && preview_format == "svg" => Output::Preview(page),
            (false, _) if cmd == "preview" => Output::PrintPage(page),
            (false, _) => Output::Svg,
        };
        let faces = font_dir();
        let caches = cache
            .as_deref_mut()
            .map(|c| (&mut c.shapes, &mut c.paragraphs));
        let (pages, report) = prepared
            .typeset_with_caches(&faces, target, caches)
            .map_err(compile_err)?;
        if let Some(cache) = cache {
            cache.pages = Some(report.page_count);
        }
        for warning in &report.warnings {
            eprintln!("warning: {warning}");
        }
        match cmd {
            "preview" if preview_format == "svg" => {
                publish::file(out, &format!("{stem}-{page}.svg"), pages[0].as_bytes())?
            }
            "preview" => publish::file(
                out,
                &format!("{stem}-{page}.png"),
                &Raster::new(&report)?.preview(1)?,
            )?,
            "pdf" => publish::file(
                out,
                &format!("{stem}.pdf"),
                &notum_pdf::export_placed_in(
                    &report.pages,
                    &faces,
                    notum_pdf::Profile::Standard,
                    base,
                )
                .map_err(compile_err)?,
            )?,
            _ => publish::stage(out, replace, |files| {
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
}
