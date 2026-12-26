use notum_charts::rows;
use notum_model::Dataset;
use std::{fs, path::Path};

#[test]
fn files_keep_project_boundaries_quoting_and_utf8_diagnostics() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../../target/notum-csv-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let name = "values.csv";
    let data = Dataset::Csv(name.into());
    let path = root.join(name);
    fs::write(&path, "\u{feff} City , Count\r\n\"A, \"\"B\"\"\", 3\r\n").unwrap();
    assert_eq!(
        rows(&data, &root).unwrap(),
        [["City", "Count"], ["A, \"B\"", "3"]]
    );
    assert!(rows(&Dataset::Csv("../values.csv".into()), &root).is_err());
    fs::write(&path, "A,B\r\n\"a\r\nb\",3").unwrap();
    assert!(
        rows(&data, &root)
            .unwrap_err()
            .to_string()
            .contains("nonempty chart cells")
    );
    fs::write(&path, b"A,B\n1,2\nhello,\"c\"\"d\xff\"").unwrap();
    let message = rows(&data, &root).unwrap_err().to_string();
    fs::write(&path, b"A,B\r\n1\r\n2,\xff").unwrap();
    let first_error = rows(&data, &root).unwrap_err().to_string();
    fs::remove_file(path).unwrap();
    fs::remove_dir(root).unwrap();
    assert!(first_error.contains("inconsistent number"), "{first_error}");
    assert!(
        message.contains("record 2 (line 3, field: 1, byte: 8)"),
        "{message}"
    );
    assert!(
        message.contains("invalid UTF-8 in field 1 near byte index 3"),
        "{message}"
    );
}

#[test]
fn chart_cell_validation_and_limits_still_apply_to_pipe_tables() {
    let parse = |s: &str| rows(&Dataset::Inline(s.into()), Path::new("."));
    assert_eq!(
        parse("x|y\n  \r\n\"a\" | b,2 ").unwrap(),
        [["x", "y"], ["\"a\"", "b,2"]]
    );
    for (source, expected) in [
        ("a|a\n1|2", "duplicate data field"),
        ("a|b\n1", "inconsistent number"),
        ("a|b\n1|", "nonempty chart cells"),
        ("a|b\n", "requires headings"),
        (&format!("A\n{}", "x".repeat(129)), "nonempty chart cells"),
        (&format!("{}a\na", "a|".repeat(64)), "64 columns"),
    ] {
        assert!(
            parse(source).unwrap_err().to_string().contains(expected),
            "{source:?}"
        );
    }
    let full = format!("A\n{}", "1\r".repeat(4096));
    assert_eq!(parse(&full).unwrap().len(), 4097);
    assert!(
        parse(&(full + "1"))
            .unwrap_err()
            .to_string()
            .contains("4096 records")
    );
}
