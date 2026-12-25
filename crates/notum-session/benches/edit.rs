//! Alternate revisions, compare like-for-like source to PNG, and separately
//! time the compilation portion. File reads and writes are excluded.
use notum_session::Session;
use notum_svg::{Document, Result};
use std::{hint::black_box, path::Path, time::Instant};

#[path = "../tests/support/mod.rs"]
mod support;
use support::{SOURCE, cascading_edit, local_edit};
const TRIALS: usize = 21;

#[derive(Default)]
struct Samples {
    layout: [f64; TRIALS],
    png: [f64; TRIALS],
}

impl Samples {
    fn summary(mut self) -> String {
        self.png.sort_by(f64::total_cmp);
        self.layout.sort_by(f64::total_cmp);
        let median = TRIALS / 2;
        let p95 = (95 * TRIALS).div_ceil(100) - 1;
        format!(
            "PNG {:.4}/{:.4} ms, compile {:.4}/{:.4} ms",
            self.png[median], self.png[p95], self.layout[median], self.layout[p95]
        )
    }
}

fn measure(label: &str, revision: &str, page: usize) -> Result<()> {
    let dir = Path::new(".");
    let mut session = Session::default();
    let original_pages = session.update(SOURCE, dir)?.pages;
    let mut written = 0;
    let mut revised_pages = 0;
    session.preview(page)?;
    let mut clean = Samples::default();
    let mut cached = Samples::default();
    let (mut hits, mut reused, mut shaped, mut payload) = (0, 0, 0, 0);
    let mut paragraphs = 0;
    for i in 0..TRIALS {
        let input = if i % 2 == 0 { revision } else { SOURCE };
        let start = Instant::now();
        let doc = Document::from_source(black_box(input), dir)?;
        clean.layout[i] = start.elapsed().as_secs_f64() * 1000.;
        let reference = doc.preview(page)?;
        clean.png[i] = start.elapsed().as_secs_f64() * 1000.;
        let start = Instant::now();
        let stats = session.update(black_box(input), dir)?;
        cached.layout[i] = start.elapsed().as_secs_f64() * 1000.;
        let preview = session.preview(page)?;
        cached.png[i] = start.elapsed().as_secs_f64() * 1000.;
        if i == 0 {
            revised_pages = stats.pages;
        }
        written += stats.generated_pages;
        hits += stats.reused_previews;
        paragraphs += stats.paragraphs.reused;
        reused += stats.shapes.reused;
        shaped += stats.shapes.shaped;
        payload = payload.max(stats.shapes.payload_bytes);
        assert!(preview == reference, "preview differs: {label} trial {i}");
        assert!(
            session.document().unwrap().pages == doc.pages,
            "SVG differs: {label} trial {i}"
        );
    }
    println!(
        "{label} ({original_pages}→{revised_pages} pages, viewing {page}): clean {}, session {}, {written} SVG writes over {TRIALS} trials, PNG hits {hits}/{TRIALS}, prior paragraphs {paragraphs}, prior words {reused}, fresh words {shaped}, max shape payload {payload} B",
        clean.summary(),
        cached.summary()
    );
    Ok(())
}

fn main() -> Result<()> {
    if !std::env::args_os().any(|arg| arg == "--bench") {
        return Ok(());
    }
    let local = local_edit();
    let cascade = cascading_edit();
    let first_change = Document::from_source(SOURCE, Path::new("."))?
        .pages
        .into_iter()
        .zip(Document::from_source(&local, Path::new("."))?.pages)
        .position(|(a, b)| a != b)
        .expect("local edit did not change any page")
        + 1;
    assert!(
        first_change > 1,
        "local edit should preserve the first page"
    );
    assert_ne!(cascade, SOURCE);
    println!("{TRIALS} alternating trials. Median/P95. Compile is included in PNG.");
    measure("identical", SOURCE, 1)?;
    measure("late edit, viewing page one", &local, 1)?;
    measure("late edit, viewing changed page", &local, first_change)?;
    measure("early insertion", &cascade, 1)
}
