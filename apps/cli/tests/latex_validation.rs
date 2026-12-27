//! The ordinary suite checks every export offline. CI also exercises external
//! TeX distributions with the same manuscript paths and check command as users.
use serde_json::Value;
use std::{fs, path::PathBuf, process::Command};

const CLASSES: [&str; 5] = ["article", "report", "book", "ieee", "acm"];
const PAPERS: [&str; 4] = [
    include_str!("fixtures/latex-references.notum"),
    include_str!("fixtures/latex-study.notum"),
    include_str!("fixtures/latex-journal.notum"),
    include_str!("fixtures/latex-mixed.notum"),
];

struct Case(PathBuf);
impl Case {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("notum-tex-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn command(&self, source: &str) -> Command {
        fs::write(self.0.join("source.notum"), source).unwrap();
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_notum"));
        cmd.current_dir(&self.0)
            .args(["check", "source.notum", "--target", "latex", "--json"]);
        cmd
    }
    fn check(&self, source: &str, template: &str, engine: Option<&str>) {
        let mut cmd = self.command(source);
        cmd.args(["--template", template]);
        if let Some(name) = engine {
            cmd.args(["--compile", "--engine", name]);
        }
        let output = cmd.output().unwrap();
        let report: Value = serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&output.stderr)));
        assert!(
            output.status.success() && report["ok"] == true,
            "{template} {engine:?} {} {report}",
            source.lines().next().unwrap_or_default()
        );
        if let Some(name) = engine {
            assert_eq!(report["engine"], name);
            assert!(report["pages"].as_u64().is_some_and(|n| n > 0), "{report}");
            if source == PAPERS[0] {
                assert_eq!(report["latex"]["reference_targets"], 12, "{report}");
            }
            if source == PAPERS[2] {
                assert_eq!(report["latex"]["cited_works"], 2, "{report}");
                assert_eq!(report["latex"]["reference_targets"], 2, "{report}");
                // The full distributions used here include apacite. TeX Live
                // looks for .bst files on a separate BibTeX search path.
                assert!(
                    !report["diagnostics"]
                        .to_string()
                        .contains("apacite unavailable"),
                    "{report}"
                );
            }
            assert!(
                !report["diagnostics"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|d| d["message"].as_str().unwrap().contains("Overfull")),
                "{template} {name} {} {report}",
                source.lines().next().unwrap_or_default()
            );
        }
        assert_eq!(fs::read_dir(&self.0).unwrap().count(), 1);
    }
}
impl Drop for Case {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn compilation_is_opt_in_and_engine_names_are_closed() {
    let case = Case::new("flags");
    for args in [
        vec!["--engine", "xelatex"],
        vec!["--compile", "--engine", "./engine"],
    ] {
        assert!(
            !case
                .command("Hello")
                .args(args)
                .output()
                .unwrap()
                .status
                .success()
        );
    }
    let output = case
        .command("Hello")
        .env("PATH", "")
        .arg("--compile")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(
        report["diagnostics"]
            .to_string()
            .contains("could not start tectonic")
    );
    let output = case
        .command(PAPERS[3])
        .args(["--compile", "--engine", "pdflatex"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("Unicode engine"));
}

fn corpus(case: &Case, engine: Option<&str>) {
    let samples = [
        include_str!("fixtures/authoring.txt"),
        include_str!("fixtures/latex-academic.txt"),
    ];
    for source in samples
        .into_iter()
        .flat_map(|sample| sample.split("\n// ---\n"))
    {
        // One legacy sample embeds the bundled Arabic and Han fonts.
        if engine == Some("pdflatex") && source.contains("@paragraph(lang: ar)") {
            continue;
        }
        case.check(source, "article", engine);
    }
    for (i, source) in PAPERS.iter().enumerate() {
        if i == 3 && engine == Some("pdflatex") {
            continue;
        }
        for class in CLASSES {
            case.check(source, class, engine);
        }
    }
}

#[test]
fn corpus_exports_without_tex() {
    corpus(&Case::new("export"), None);
}

#[test]
#[ignore = "requires the selected offline TeX distribution"]
fn compile_corpus() {
    let engine = std::env::var("NOTUM_TEST_TEX_ENGINE").unwrap_or_else(|_| "tectonic".into());
    let case = Case::new("compile");
    corpus(&case, Some(&engine));
}

#[test]
fn caption_notes_keep_live_citations_and_reference_text_is_explicit() {
    let case = Case::new("links");
    for (index, source) in [PAPERS[0], PAPERS[2]].iter().enumerate() {
        let file = case.0.join("paper.notum");
        fs::write(&file, source).unwrap();
        let out = case.0.join(index.to_string());
        let output = Command::new(env!("CARGO_BIN_EXE_notum"))
            .args(["build"])
            .arg(&file)
            .args(["--format", "latex,html,svg,pdf", "--out"])
            .arg(&out)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let tex = fs::read_to_string(out.join("paper.tex")).unwrap();
        if index == 0 {
            assert!(tex.contains(r"\hyperref[method]{1}"));
            assert!(tex.contains(r"\ref{left}"));
            assert!(tex.contains(r"\ref{notes}"));
        } else {
            assert!(tex.contains(r"Source adapted from \citep{Jones}"));
            let html = fs::read_to_string(out.join("paper.html")).unwrap();
            assert!(
                html.split_once("Source adapted from")
                    .unwrap()
                    .1
                    .split_once("</caption>")
                    .unwrap()
                    .0
                    .contains("#bib-Jones")
            );
            let svg = fs::read_to_string(out.join("notum-1.svg")).unwrap();
            assert!(svg.contains("Source adapted from"));
        }
    }
}

#[test]
#[ignore = "requires the selected offline TeX distribution"]
fn compiled_long_tables_and_kitchen_sync() {
    let engine = std::env::var("NOTUM_TEST_TEX_ENGINE").unwrap_or_else(|_| "tectonic".into());
    let case = Case::new("pagination");
    let mut text = String::from(
        "@title { Measurements }\n@author(affiliation: \"Lab\", city: \"York\", country: \"UK\", email: \"a@example.org\") { Research Team }\n@abstract { A summary of the readings. }\n# Results\nSee @ref(rows).\n@table(id: rows, caption: \"Readings\") {\nTrial | Observation | Value\n",
    );
    for i in 1..=80 {
        text.push_str(&format!("Test {i} | A sample taken from the upper surface after cooling to room temperature | {i}.25\n"));
    }
    text.push('}');
    for template in ["article", "ieee", "acm"] {
        case.check(&text, template, Some(&engine));
        if engine != "pdflatex" {
            case.check(
                include_str!("../../../examples/kitchen-sync.notum"),
                template,
                Some(&engine),
            );
        }
    }
}

#[test]
#[ignore = "requires the selected offline TeX distribution"]
fn compilation_reports_unavailable_glyphs_at_the_source_block() {
    let engine = std::env::var("NOTUM_TEST_TEX_ENGINE").unwrap_or_else(|_| "tectonic".into());
    let output = Case::new("missing")
        .command("# Example\n\nAn unsupported glyph \u{10FFFD}.")
        .args(["--compile", "--engine", &engine])
        .output()
        .unwrap();
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(!output.status.success(), "{report}");
    assert!(
        report["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "F0803" && d["primary"]["line"] == 3),
        "{report}"
    );
}
