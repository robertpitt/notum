//! Run with cargo bench --offline -p notum-math --bench expressions
use notum_math::{Engine, Result, Style};
use std::{hint::black_box, time::Instant};

fn main() -> Result<()> {
    let mut engine = Engine::new()?;
    let mut samples = Vec::new();
    for i in 1..=512 {
        let src = format!(r"\frac{{1}}{{{i}}}\sum_{{j=1}}^{{{i}}}\sqrt{{x_j^2+y_j^2}}");
        let start = Instant::now();
        let first = engine.typeset(&src, Style::display())?;
        let uncached = start.elapsed();
        let start = Instant::now();
        for _ in 0..100 {
            black_box(engine.typeset(black_box(&src), Style::display())?);
        }
        samples.push((uncached, start.elapsed() / 100));
        black_box(first);
    }
    assert_eq!(engine.stats().misses, 512);
    assert_eq!(engine.stats().hits, 51200);
    samples.sort_by_key(|s| s.0);
    println!(
        "fresh median {:?}, p95 {:?}",
        samples[255].0, samples[486].0
    );
    samples.sort_by_key(|s| s.1);
    println!(
        "repeat median {:?}, p95 {:?}",
        samples[255].1, samples[486].1
    );
    Ok(())
}
