//! Parse, resolve document labels, lower equations and drop the resulting paper.
//! Keep fixture generation, asset reads, bibliography formatting and layout out.
use notum_parser::{ParseError, ParsedPaper, parse_markdown, parse_spanned};
use std::{hint::black_box, time::Instant};

const SOURCE: &str = include_str!("../../../examples/kitchen-sync.notum");
const SAMPLES: usize = 31;

fn measure(name: &str, source: &str, parse: fn(&str) -> Result<ParsedPaper, ParseError>) {
    let blocks = parse(source).unwrap().paper.blocks.len();
    let batch = (512 * 1024 / source.len()).max(1);
    let mut samples = [0.; SAMPLES];
    for elapsed in &mut samples {
        let start = Instant::now();
        for _ in 0..batch {
            drop(black_box(parse(black_box(source)).unwrap()));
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
    measure("kitchen-sync", SOURCE, parse_spanned);
    for copies in [128, 1024] {
        let article = SOURCE.replacen(prose, &prose.repeat(copies), 1);
        measure(&format!("prose x{copies}"), &article, parse_spanned);
    }

    let note = "# Café notes\n\nA short **review** of [the results](#results) with `code` and naïve text.\n\n## Results\n\n- First\n- Second\n";
    measure("Markdown note", note, parse_markdown);
    let prose = "Ordinary paragraphs form most of this longer manuscript. Unicode text includes café, naïve and 東京.\n\n".repeat(1024);
    measure("Markdown prose", &prose, parse_markdown);
    let mixed = r#"## Results

An **important** [link](https://example.org) with _emphasis_, `code`, an entity &amp; $x^2$.

- [x] First
- [ ] Second

| City | Value |
|:-----|------:|
| Café | **42** |

> A quoted sentence.

~~~rust
let n = 42;
~~~

"#
    .repeat(256);
    measure("Markdown mixed", &mixed, parse_markdown);
}
