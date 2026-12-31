//! Shared terminal presentation. Nothing here affects machine-readable output.
use std::{env, io::IsTerminal, sync::OnceLock};

#[derive(Default)]
pub struct Console {
    pub quiet: bool,
    pub verbose: bool,
    pub no_color: bool,
}

static CONSOLE: OnceLock<Console> = OnceLock::new();

pub fn configure(options: Console) {
    let _ = CONSOLE.set(options);
}

pub fn quiet() -> bool {
    CONSOLE.get().is_some_and(|o| o.quiet)
}

pub fn verbose() -> bool {
    CONSOLE.get().is_some_and(|o| o.verbose)
}

fn color() -> bool {
    !CONSOLE.get().is_some_and(|o| o.no_color)
        && env::var_os("NO_COLOR").is_none()
        && env::var_os("TERM").is_none_or(|v| v != "dumb")
}

pub fn status(code: &str, text: &str) -> String {
    if color() && std::io::stderr().is_terminal() {
        format!("\x1b[{code}m{text}\x1b[0m")
    } else {
        text.to_owned()
    }
}

const GLOBAL: &str = "Global options
  -h, --help               Show help
  -V, --version            Show version
  -q, --quiet              Suppress progress and success messages
  -v, --verbose            Show additional details
      --no-color           Disable terminal colours";

pub fn show(command: &str) -> crate::Result<()> {
    let body = match command {
        "" => include_str!("help/main.txt"),
        "build" => include_str!("help/build.txt"),
        "preview" => include_str!("help/preview.txt"),
        "validate" => include_str!("help/validate.txt"),
        "editor" => include_str!("help/editor.txt"),
        "update" => include_str!("help/update.txt"),
        "rollback" => include_str!("help/rollback.txt"),
        _ => return Err(format!("unknown command '{command}'. Try 'notum --help'.").into()),
    };
    let (before, examples) = body.split_once("Examples\n").unwrap();
    let version = env!("CARGO_PKG_VERSION");
    let global = if command == "update" {
        GLOBAL.replace("-V, --version", "-V           ")
    } else {
        GLOBAL.to_owned()
    };
    let output = format!("Notum {version}\n{before}{global}\n\nExamples\n{examples}");
    if !color() || !std::io::stdout().is_terminal() {
        print!("{output}");
        return Ok(());
    }
    for (i, line) in output.lines().enumerate() {
        if i == 0 {
            println!("\x1b[1mNotum\x1b[0m \x1b[90m{version}\x1b[0m");
        } else if let Some(command) = line.strip_prefix("  $ ") {
            println!("  \x1b[90m$\x1b[0m {command}");
        } else if !line.starts_with(' ') && !line.is_empty() && !line.ends_with('.') {
            println!("\x1b[1;33m{line}\x1b[0m");
        } else if let Some((label, text)) = line.trim_start().split_once("  ") {
            let indent = line.len() - line.trim_start().len();
            let code = if label.starts_with(['<', '[']) {
                36
            } else {
                32
            };
            println!("{:indent$}\x1b[{code}m{label}\x1b[0m  {text}", "");
        } else {
            println!("{line}");
        }
    }
    Ok(())
}
