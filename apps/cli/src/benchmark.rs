//! Warm in-process trials. Every iteration rebuilds the manuscript from disk.
use notum_svg::{Document, Result, render};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{hint::black_box, path::Path, time::Instant};

fn stats(mut values: Vec<f64>) -> serde_json::Value {
    values.sort_by(f64::total_cmp);
    let n = values.len();
    json!({"median":(values[(n-1)/2]+values[n/2])/2.,"p95":values[(95*n).div_ceil(100)-1]})
}

pub fn run(input: &Path, runs: usize) -> Result<()> {
    if runs == 0 || runs > 1000 {
        return Err("--runs must be between 1 and 1000".into());
    }
    let mut samples = Vec::new();
    let mut sizes = None;
    let mut fingerprint = String::new();
    for i in 0..=runs {
        let start = Instant::now();
        let doc = Document::compile(input)?;
        let laid_out = Instant::now();
        black_box(render(doc.pages[0].as_bytes())?);
        let painted = Instant::now();
        for svg in &doc.pages[1..] {
            black_box(render(svg.as_bytes())?);
        }
        let end = Instant::now();
        let mut digest = Sha256::new();
        for svg in &doc.pages {
            digest.update(svg.as_bytes());
        }
        let hash = format!("{:x}", digest.finalize());
        if i == 0 {
            fingerprint = hash;
        } else if hash != fingerprint {
            return Err("document changed between trials".into());
        }
        // A separate task includes compilation and PNG encoding.
        let preview_start = Instant::now();
        black_box(Document::compile(input)?.preview(1)?);
        let preview = preview_start.elapsed();
        let metrics = (
            doc.pages.len(),
            doc.pages.iter().map(String::len).sum::<usize>(),
        );
        if let Some(previous) = sizes
            && previous != metrics
        {
            return Err("output size changed between trials".into());
        }
        sizes = Some(metrics);
        if i > 0 {
            samples.push(
                [
                    laid_out - start,
                    painted - laid_out,
                    end - laid_out,
                    end - start,
                    preview,
                ]
                .map(|d| d.as_secs_f64() * 1000.),
            );
        }
    }
    let (pages, svg) = sizes.unwrap();
    let labels = [
        "compile",
        "paint_first",
        "paint_all",
        "total",
        "source_to_preview_png",
    ];
    let mut times = serde_json::Map::new();
    for (index, name) in labels.into_iter().enumerate() {
        times.insert(
            name.into(),
            stats(samples.iter().map(|s| s[index]).collect()),
        );
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "source":input, "runs":runs,"warmups":1, "pages":pages,"svg_bytes":svg,
            "svg_sha256":fingerprint, "ms":times,
            "profile":if cfg!(debug_assertions) {"debug"}else{"release"},
            "platform":format!("{}-{}",std::env::consts::OS,std::env::consts::ARCH),
            "sample_columns":labels,"samples_ms":samples
        }))?
    );
    Ok(())
}
