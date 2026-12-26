//! Time full SVG layout and drop, excluding source generation and parsing.
//! Each sample starts with a fresh paper and cold paragraph and font caches.
use notum_layout::typeset;
use notum_parser::parse;
use std::{hint::black_box, path::Path, time::Instant};

fn measure(name: &str, margin: usize, mode: &str, body: &str, copies: usize) {
    let mut source =
        format!("@page(A4, template: article-v1, margin: {margin}mm, hyphenate: {mode})\n\n");
    for _ in 0..copies {
        source.push_str(body);
        source.push_str("\n\n");
    }
    let render = |paper| typeset(paper, Path::new("."), Path::new("")).unwrap();
    let pages = render(parse(&source).unwrap());
    let splits: usize = pages
        .iter()
        .map(|s| s.matches("data-continues=\"word\"").count())
        .sum();
    assert_eq!(splits > 0, mode == "en-us");
    let mut samples = [0.; 31];
    for sample in &mut samples {
        let paper = parse(&source).unwrap();
        let now = Instant::now();
        drop(black_box(render(black_box(paper))));
        *sample = now.elapsed().as_secs_f64() * 1e6;
    }
    samples.sort_by(f64::total_cmp);
    println!(
        "{name} {} pages {splits} splits median {:.2} us p95 {:.2} us",
        pages.len(),
        samples[15],
        samples[29]
    );
}

fn main() {
    const PROSE: &str = "Layout observation and internationalization produce a remarkable collection of mathematical representations. The academy considers elementary experiments in algebraically equivalent transformations and numerical approximations.";
    measure(
        "note",
        67,
        "en-us",
        "Demonstration of automatic hyphenation in narrow columns of English text.",
        1,
    );
    measure("prose", 67, "en-us", PROSE, 72);
    measure(
        "overlong",
        78,
        "en-us",
        "@columns(2) {\nInternationalization characterization INTERNATIONALIZATION representation internationalization\n}",
        28,
    );
    measure("off", 67, "off", PROSE, 72);
}
