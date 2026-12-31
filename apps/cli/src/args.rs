//! Keep the public commands small while accepting older scripts unchanged.
use crate::{Result, help};
use std::{ffi::OsString, path::Path, process::ExitCode, time::Instant};

fn takes_value(flag: &str) -> bool {
    matches!(
        flag,
        "--out"
            | "--format"
            | "--page"
            | "--debounce"
            | "--profile"
            | "--pdf-title"
            | "--rgb-icc"
            | "--printer-icc"
            | "--print-condition"
            | "--bleed-mm"
            | "--target"
            | "--engine"
            | "--template"
            | "--template-assets"
            | "--language"
            | "--bibliography"
            | "--bib-style"
            | "--declaration"
            | "--acknowledgements"
            | "--runs"
            | "--only"
            | "--prefer"
            | "--local"
            | "--incoming"
    )
}

fn long(flag: &str) -> &str {
    match flag {
        "-o" => "--out",
        "-f" => "--format",
        "-p" => "--page",
        "-t" => "--template",
        "-w" => "--watch",
        "--title" => "--pdf-title",
        "--bleed" => "--bleed-mm",
        other => other,
    }
}

pub fn run() -> Result<ExitCode> {
    let mut options = help::Console::default();
    let mut command = None;
    let mut input = None;
    let mut flags = Vec::new();
    let mut help_requested = false;
    let mut version = false;
    let mut literal = false;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        let text = arg.to_str().unwrap_or_default();
        if !literal && text.starts_with('-') {
            let (name, value) = text
                .split_once('=')
                .map_or((text, None), |(k, v)| (k, Some(v)));
            let name = long(name);
            if command.as_deref() == Some("update") && name == "--version" {
                let pin = value
                    .map(OsString::from)
                    .or_else(|| args.next())
                    .ok_or("notum update --version requires MAJOR.MINOR.PATCH")?;
                flags.extend([OsString::from(name), pin]);
                continue;
            }
            if let Some(value) = value {
                if !takes_value(name) || value.is_empty() {
                    return Err(format!("unexpected value for {name}").into());
                }
                flags.extend([OsString::from(name), OsString::from(value)]);
                continue;
            }
            match name {
                "--" => literal = true,
                "-h" | "--help" => help_requested = true,
                "-V" | "--version" => version = true,
                "-q" | "--quiet" => options.quiet = true,
                "-v" | "--verbose" => options.verbose = true,
                "--no-color" => options.no_color = true,
                _ => {
                    flags.push(OsString::from(name));
                    if takes_value(name) {
                        let value = args
                            .next()
                            .ok_or_else(|| format!("{name} requires a value"))?;
                        if value.as_encoded_bytes().starts_with(b"--")
                            || matches!(
                                value.to_str(),
                                Some("-w" | "-q" | "-v" | "-h" | "-f" | "-t" | "-o" | "-p" | "-V")
                            )
                        {
                            return Err(format!("{name} requires a value").into());
                        }
                        flags.push(value);
                    }
                }
            }
        } else if command.is_none() && text == "help" && !literal {
            help_requested = true;
        } else if command.is_none()
            && !literal
            && notum_assets::SourceKind::for_path(Path::new(&arg)).is_none()
        {
            command = Some(arg.into_string().map_err(|_| "invalid command")?);
        } else if input.is_none() {
            command.get_or_insert_with(|| "build".into());
            input = Some(arg);
        } else {
            flags.push(arg);
        }
    }
    if options.quiet && options.verbose {
        return Err("choose either --quiet or --verbose".into());
    }
    help::configure(options);
    if version {
        println!("notum {}", env!("CARGO_PKG_VERSION"));
        return Ok(ExitCode::SUCCESS);
    }
    let cmd = command.as_deref().unwrap_or_default();
    let public = match cmd {
        "pdf" | "html" | "png" | "svg" | "export" | "latex" => "build",
        "check" | "lint" => "validate",
        other => other,
    };
    if help_requested || (cmd.is_empty() && flags.is_empty()) {
        help::show(public)?;
        return Ok(ExitCode::SUCCESS);
    }
    if cmd.is_empty() {
        return Err("expected a document or command. Try 'notum --help'.".into());
    }
    if matches!(cmd, "update" | "rollback") {
        use notum_update::Action;
        let action = match (cmd, input, flags.as_slice()) {
            ("update", None, []) => Action::Update(None),
            ("update", None, [flag]) if flag == "--check" => Action::Check,
            ("update", None, [flag, pin]) if flag == "--version" => {
                Action::Update(Some(pin.to_str().ok_or("expected a UTF-8 version")?))
            }
            ("rollback", None, []) => Action::Rollback,
            _ => {
                let message =
                    format!("invalid arguments for notum {cmd}. Try 'notum {cmd} --help'.");
                return Err(message.into());
            }
        };
        let message = notum_update::run(action)?;
        if !help::quiet() {
            println!("{message}");
        }
        return Ok(ExitCode::SUCCESS);
    }
    if cmd == "watch" {
        return Err("unknown command 'watch'. Use 'notum <input> --watch'.".into());
    }
    if !matches!(
        cmd,
        "build"
            | "preview"
            | "validate"
            | "editor"
            | "check"
            | "lint"
            | "pdf"
            | "html"
            | "png"
            | "svg"
            | "export"
            | "latex"
            | "pack"
            | "unpack"
            | "reconcile"
            | "import-math"
            | "bench"
            | "fonts"
    ) {
        return Err(format!("unknown command '{cmd}'. Try 'notum --help'.").into());
    }
    if input.is_none() && !matches!(cmd, "editor" | "import-math" | "fonts") {
        return Err(format!("missing input for notum {cmd}. Try 'notum {public} --help'.").into());
    }
    let started = Instant::now();
    let json = flags.iter().any(|arg| arg == "--json");
    let args = input.into_iter().chain(flags);
    let result = match cmd {
        "validate" | "check" | "lint" => crate::diagnostics::run(cmd, args),
        _ => crate::execute(cmd, args).map(|_| ExitCode::SUCCESS),
    };
    if help::verbose() && !json {
        eprintln!(
            "notum {cmd} finished in {:.1} ms",
            started.elapsed().as_secs_f64() * 1000.
        );
    }
    result.map_err(|err| {
        if err.to_string() == crate::USAGE {
            format!("invalid arguments for notum {cmd}. Try 'notum {public} --help'.").into()
        } else {
            err
        }
    })
}
