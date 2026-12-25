//! Scaling of full-document reflow, separate from viewing a page.
//! Generated data remains in memory. Compare every SVG byte on every edit.
use notum_session::Session;
use notum_svg::{Document, Result, language::parse_spanned};
use std::{fmt::Write, hint::black_box, path::Path, time::Instant};

fn manuscript(count: usize) -> String {
    let mut src = "@page(A4, grid: 12.6pt, margin: 18mm)\n@columns(2) {\n".to_owned();
    for i in 1..=count {
        writeln!(src,
            "Ticket {i} arrived at station {}. The cook checked the time and began the order. The waiter returned {} minutes later to take both plates to the table.\n",
            i % 8 + 1, i % 12 + 1
        ).unwrap();
    }
    src.push_str("The last plate is ready.\n}\n");
    src
}

fn milliseconds(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}

fn median(mut samples: Vec<f64>) -> f64 {
    samples.sort_by(f64::total_cmp);
    samples[samples.len() / 2]
}

fn run(count: usize, name: &str, base: &str, edited: &str, trials: usize) -> Result<()> {
    let dir = Path::new(".");
    let mut session = Session::default();
    let pages = session.update(base, dir)?.pages;
    let mut parse = vec![];
    let mut layout = vec![];
    let mut clean = vec![];
    let mut warm = vec![];
    let mut composition = vec![];
    let mut pagination = vec![];
    let mut svg = vec![];
    let mut same = 0;
    let mut fresh = 0;
    let mut rows = 0;
    let mut retained = 0;
    let mut written = 0;
    let mut edited_pages = 0;
    for trial in 0..trials {
        let input = if trial % 2 == 0 { edited } else { base };
        let start = Instant::now();
        let parsed = parse_spanned(black_box(input))?;
        parse.push(milliseconds(start));
        let after_parse = Instant::now();
        let doc = Document::from_parsed(parsed, dir)?;
        layout.push(milliseconds(after_parse));
        clean.push(milliseconds(start));
        let start = Instant::now();
        let update = session.update(black_box(input), dir)?;
        warm.push(milliseconds(start));
        composition.push(update.paragraphs.composition.as_secs_f64() * 1e3);
        pagination.push(update.paragraphs.pagination.as_secs_f64() * 1e3);
        svg.push(update.paragraphs.svg.as_secs_f64() * 1e3);
        assert!(update.recompiled);
        assert!(update.paragraphs.reused > 0);
        assert!(update.paragraphs.retained <= 4096);
        assert!(update.paragraphs.payload_bytes <= 32 << 20);
        assert!(
            session.document().unwrap().pages == doc.pages,
            "{name} trial {trial}: a stale page was reused"
        );
        if trial == 0 {
            edited_pages = update.pages;
        }
        written += update.generated_pages;
        same += update.reused_pages;
        fresh += update.shapes.shaped;
        rows += update.paragraphs.reused;
        retained = retained.max(update.paragraphs.payload_bytes);
    }
    println!(
        "{count:>4} records {pages:>2}→{edited_pages:<2} pages, {name:>7}, parse {:.2}, layout+SVG {:.2}, clean {:.2}, session {:.2} ms (compose {:.2}, paginate {:.2}, SVG {:.2}). {written} SVG writes over {trials} trials, mean identical pages {:.1}, fresh words {:.1}, reused paragraphs {:.1}, max paragraph payload {:.1} MiB",
        median(parse),
        median(layout),
        median(clean),
        median(warm),
        median(composition),
        median(pagination),
        median(svg),
        same as f64 / trials as f64,
        fresh as f64 / trials as f64,
        rows as f64 / trials as f64,
        retained as f64 / 1048576.
    );
    Ok(())
}

fn main() -> Result<()> {
    if !std::env::args_os().any(|arg| arg == "--bench") {
        return Ok(());
    }
    let trials = std::env::var("NOTUM_REFLOW_TRIALS").map_or(Ok(9), |v| v.parse::<usize>())?;
    assert!(
        trials % 2 == 1 && trials <= 101,
        "choose an odd trial count from 1 to 101"
    );
    println!(
        "Median of {trials} alternating revision pairs. Layout+SVG includes font loading. Skips PNG and file I/O."
    );
    for count in [80, 400, 1400, 2500] {
        let base = manuscript(count);
        let local = base.replace("plate is ready", "plate is hot");
        let cascade = base.replacen(
            "Ticket 1 arrived",
            &format!("{}\n\nTicket 1 arrived", "Follow the handoff. ".repeat(28)),
            1,
        );
        run(count, "local", &base, &local, trials)?;
        run(count, "cascade", &base, &cascade, trials)?;
    }
    Ok(())
}
