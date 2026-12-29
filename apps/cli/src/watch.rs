//! Watch the compiler's inputs, not a directory tree that includes our outputs.
use crate::{Result, help};
use notum_document::{Revision, SourceKind};
use notum_svg::{ParagraphCache, ShapeCache};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    thread,
    time::{Duration, Instant, SystemTime},
};

#[derive(Default)]
pub struct Cache {
    previous: Option<Arc<Revision>>,
    pub shapes: ShapeCache,
    pub paragraphs: ParagraphCache,
    pub pages: Option<usize>,
    fonts: Vec<PathBuf>,
}

impl Cache {
    pub fn prepare(
        &mut self,
        source: String,
        base: &Path,
        kind: SourceKind,
    ) -> Result<notum_svg::Prepared> {
        let revision = Revision::update(self.previous.as_ref(), source, kind);
        let (_, parsed) = revision.resolve(base)?;
        self.previous = Some(revision);
        self.fonts.clear();
        let dir = notum_svg::font_dir();
        if !dir.as_os_str().is_empty() {
            self.fonts
                .extend(notum_fonts::NAMES.map(|name| dir.join(name)));
            for family in [&parsed.paper.font, &parsed.paper.math_font] {
                if !family.is_empty()
                    && family.len() <= 64
                    && family
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
                {
                    for name in ["regular.otf", "bold.otf", "italic.otf", "math.otf"] {
                        self.fonts.push(dir.join(family).join(name));
                    }
                }
            }
        }
        notum_svg::Prepared::from_revision(parsed, base)
    }
}

pub fn open(path: &Path) -> Result<()> {
    // Pass the generated path directly, never through a shell.
    let app = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer.exe"
    } else {
        "xdg-open"
    };
    // Some Linux viewers keep xdg-open alive until the viewer closes.
    let mut child = Command::new(app).arg(std::path::absolute(path)?).spawn()?;
    thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

// Stat only the paths used by the last build. This also detects atomic saves,
// deletions and a missing companion appearing, without holding a file open.
#[derive(PartialEq, Eq)]
struct Stamp {
    modified: SystemTime,
    size: u64,
    #[cfg(unix)]
    inode: u64,
}

fn stamp(path: &Path) -> Option<Stamp> {
    let metadata = fs::metadata(path).ok()?;
    Some(Stamp {
        modified: metadata.modified().ok()?,
        size: metadata.len(),
        #[cfg(unix)]
        inode: std::os::unix::fs::MetadataExt::ino(&metadata),
    })
}

type Observed = BTreeMap<PathBuf, Option<Stamp>>;

fn changed(inputs: &mut Observed) -> bool {
    let mut changed = false;
    for (path, old) in inputs {
        let current = stamp(path);
        if *old != current {
            *old = current;
            changed = true;
            if help::verbose() {
                eprintln!("Changed  {}", path.display());
            }
        }
    }
    changed
}

pub fn run(
    input: &Path,
    output: &Path,
    mut extra: Vec<PathBuf>,
    debounce: Duration,
    mut open_once: Option<&Path>,
    mut build: impl FnMut(&mut Cache) -> Result<()>,
) -> Result<()> {
    let output = std::path::absolute(output)?;
    if std::path::absolute(input)?.starts_with(&output) {
        return Err("keep the manuscript outside the watched output directory".into());
    }
    extra.push(input.to_owned());
    extra.extend(notum_fonts::fallback_paths());
    let mut inputs: Observed = extra.iter().map(|p| (p.clone(), stamp(p))).collect();
    let mut cache = Cache::default();
    let mut last_good = std::collections::BTreeSet::new();
    loop {
        let started = Instant::now();
        let start_time = SystemTime::now();
        cache.pages = None;
        let (result, dependencies) = notum_assets::track_inputs(|| build(&mut cache));
        // A failed parse can stop before the compiler reaches an existing
        // dependency. Keep those inputs until a successful resolution.
        let mut next = Observed::new();
        for path in dependencies
            .into_iter()
            .chain(extra.iter().chain(&cache.fonts).cloned())
        {
            if next.contains_key(&path) || std::path::absolute(&path)?.starts_with(&output) {
                continue;
            }
            let before = inputs
                .remove(&path)
                .unwrap_or_else(|| stamp(&path).filter(|s| s.modified < start_time));
            next.insert(path, before);
        }
        if result.is_err() {
            next.extend(
                inputs
                    .into_iter()
                    .filter(|(path, _)| last_good.contains(path)),
            );
        } else {
            last_good = next.keys().cloned().collect();
        }
        inputs = next;
        match result {
            Ok(()) => {
                if !help::quiet() {
                    let pages = cache
                        .pages
                        .map(|n| format!(" {n} page{}", if n == 1 { "" } else { "s" }))
                        .unwrap_or_default();
                    eprintln!(
                        "{}{} in {:.1} ms",
                        help::status("32", "Built"),
                        pages,
                        started.elapsed().as_secs_f64() * 1000.
                    );
                }
                if help::verbose() {
                    eprintln!(
                        "  Inputs watched  {}    Paragraphs reused  {}",
                        inputs.len(),
                        cache.paragraphs.stats().reused
                    );
                }
                if let Some(path) = open_once.take()
                    && let Err(e) = open(path)
                {
                    eprintln!("Could not open {}: {e}", path.display());
                }
            }
            Err(e) => {
                eprintln!("{}", help::status("1;31", "Build failed"));
                if !crate::diagnostics::explain(input) {
                    eprintln!("  {e}");
                }
            }
        }
        let mut last_change = None;
        loop {
            if changed(&mut inputs) {
                last_change = Some(Instant::now());
            }
            if last_change.is_some_and(|t| t.elapsed() >= debounce) {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
    }
}
