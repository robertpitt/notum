//! Parse, resolve document labels, lower equations and drop the resulting paper.
//! Keep fixture generation, asset reads, bibliography formatting and layout out.
use notum_parser::parse_spanned;
use std::{hint::black_box, time::Instant};

const SOURCE: &str = include_str!("../../../examples/kitchen-sync.notum");
const SAMPLES: usize = 31;

fn measure(name: &str, source: &str) {
    let blocks = parse_spanned(source).unwrap().paper.blocks.len();
    let batch = (512 * 1024 / source.len()).max(1);
    let mut samples = [0.; SAMPLES];
    for elapsed in &mut samples {
        let start = Instant::now();
        for _ in 0..batch {
            drop(black_box(parse_spanned(black_box(source)).unwrap()));
        }
        *elapsed = start.elapsed().as_secs_f64() / batch as f64;
    }
    samples.sort_by(f64::total_cmp);
    let median = samples[SAMPLES / 2];
    let p95 = samples[(95 * SAMPLES).div_ceil(100) - 1];
    println!(
        "{name}: {} bytes, {blocks} blocks, {SAMPLES} batches of {batch}, median {:.1} µs, p95 {:.1} µs, {:.1} MiB/s",
        source.len(),
        median * 1e6,
        p95 * 1e6,
        source.len() as f64 / median / 1048576.
    );
}

fn main() {
    // Repeat just the opening paragraphs. Definitions stay unique and every
    // forward reference and citation still has its original destination.
    let start = SOURCE.find("A risotto").unwrap();
    let end = SOURCE.find("# Replaying an order {#sec:trial}").unwrap();
    let prose = &SOURCE[start..end];
    measure("kitchen-sync", SOURCE);
    for copies in [128, 1024] {
        let article = SOURCE.replacen(prose, &prose.repeat(copies), 1);
        measure(&format!("prose x{copies}"), &article);
    }
}
