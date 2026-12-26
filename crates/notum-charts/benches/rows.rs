//! Includes the bounded asset read, CSV validation, cell ownership and drop.
//! The inline case isolates the same table builder without filesystem I/O.
use notum_charts::rows;
use notum_model::Dataset;
use std::{fmt::Write, fs, hint::black_box, path::Path, time::Instant};

fn measure(root: &Path, name: &str, data: Dataset, bytes: usize, count: usize) {
    assert_eq!(rows(&data, root).unwrap().len(), count + 1);
    let mut samples = [0.0; 31];
    let batch = (512 * 1024 / bytes).clamp(1, 128);
    for time in &mut samples {
        let start = Instant::now();
        for _ in 0..batch {
            drop(black_box(rows(black_box(&data), root).unwrap()));
        }
        *time = start.elapsed().as_secs_f64() * 1e6 / batch as f64;
    }
    samples.sort_by(f64::total_cmp);
    println!(
        "{name}: {bytes} bytes, {count} records, 31 batches of {batch}, median {:.2} µs, p95 {:.2} µs",
        samples[15], samples[29]
    );
}

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
    fs::create_dir_all(&root).unwrap();
    let name = format!("bench-rows-{}.csv", std::process::id());
    let path = root.join(&name);
    for count in [32, 4096] {
        let mut data = String::from("city,week,orders,revenue\r\n");
        for i in 0..count {
            write!(
                data,
                "\"Zürich, \"\"West\"\"\",{i}, {},{}.50\r\n",
                i % 43,
                i * 5
            )
            .unwrap();
        }
        fs::write(&path, &data).unwrap();
        measure(
            &root,
            "quoted CSV",
            Dataset::Csv(name.clone()),
            data.len(),
            count,
        );
    }
    fs::remove_file(path).unwrap();
    let mut inline = String::from("city|week|orders|revenue\n");
    for i in 0..4096 {
        writeln!(inline, "Zürich West|{i}| {}|{}.50", i % 43, i * 5).unwrap();
    }
    let bytes = inline.len();
    measure(&root, "inline", Dataset::Inline(inline.into()), bytes, 4096);
}
