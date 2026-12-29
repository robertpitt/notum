mod args;
mod benchmark;
mod build;
mod diagnostics;
mod help;
mod latex_options;
mod pdf_options;
mod watch;
use notum_latex::check as latex_check;
mod publish;
mod transfer;
use notum_svg::{Raster, Result, font_dir, language::ParseError};
use sha2::{Digest, Sha256};
use std::{
    env,
    path::{Path, PathBuf},
    process,
};

const USAGE: &str = "invalid command arguments";

fn main() -> process::ExitCode {
    match args::run() {
        Ok(status) => status,
        Err(e) => {
            eprintln!("{}: {e}", help::status("1;31", "notum"));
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

fn execute(cmd: &str, mut args: impl Iterator<Item = std::ffi::OsString>) -> Result<()> {
    match cmd {
        "reconcile" => return transfer::reconcile(args),
        "pack" | "unpack" => return transfer::run(cmd, args),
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
    build::run(cmd, args)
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
