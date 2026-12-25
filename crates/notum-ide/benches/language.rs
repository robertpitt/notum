use notum_analysis::analyze;
use notum_diagnostics::FileId;
use notum_ide::complete;
use std::{hint::black_box, time::Instant};

fn sample<T>(name: &str, count: usize, mut run: impl FnMut() -> T) {
    let mut samples = [0.; 31];
    for t in &mut samples {
        let started = Instant::now();
        for _ in 0..count {
            drop(black_box(run()));
        }
        *t = started.elapsed().as_secs_f64() * 1e6 / count as f64;
    }
    samples.sort_by(f64::total_cmp);
    println!(
        "{name} median {:.2} µs, p95 {:.2} µs",
        samples[15], samples[29]
    );
}

fn main() {
    let src = include_str!("../../../examples/kitchen-sync.notum");
    let revision = analyze(src);
    assert!(revision.diagnostics.is_empty());
    sample("Kitchen Sync analysis", 4, || analyze(black_box(src)));
    let incomplete = src.replacen("@paragraph", "@par", 1);
    assert!(!analyze(&incomplete).diagnostics.is_empty());
    sample("Incomplete command", 4, || analyze(black_box(&incomplete)));
    let start = src.find("A risotto").unwrap();
    let end = src.find("# Replaying an order {#sec:trial}").unwrap();
    let prose = &src[start..end];
    let large = src.replacen(prose, &prose.repeat(1024), 1);
    assert!(analyze(&large).diagnostics.is_empty());
    sample("Prose x1024 analysis", 1, || analyze(black_box(&large)));
    for (name, query) in [("command", "@par"), ("reference", "[#"), ("math", "\\fr")] {
        let offset = src.find(query).unwrap() + query.len();
        assert!(!complete(&revision, FileId(0), offset).is_empty());
        sample(name, 200, || {
            complete(black_box(&revision), FileId(0), black_box(offset))
        });
    }
}
