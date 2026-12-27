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

fn university(case: &Case) {
    let dir = case.0.join("university");
    fs::create_dir_all(dir.join("style")).unwrap();
    fs::write(
        dir.join("main.tex"),
        r"\documentclass{college}
\usepackage{style/colours}
% NOTUM:PREAMBLE
\begin{document}
% NOTUM:TITLE
% NOTUM:ABSTRACT
% NOTUM:BODY
% NOTUM:BIBLIOGRAPHY
\end{document}
",
    )
    .unwrap();
    fs::write(
        dir.join("college.cls"),
        "\\NeedsTeXFormat{LaTeX2e}\n\\ProvidesClass{college}\n\\LoadClass{article}\n",
    )
    .unwrap();
    fs::write(
        dir.join("style/colours.sty"),
        "\\ProvidesPackage{style/colours}\n",
    )
    .unwrap();
    fs::write(dir.join(".private.tex"), "not part of submission").unwrap();
    fs::write(dir.join("unrelated.notum"), "other work").unwrap();
}

#[test]
fn custom_project_merges_slots_and_respects_edited_files() {
    let case = Case::new("template");
    university(&case);
    fs::write(case.0.join("paper.notum"), PAPERS[2]).unwrap();
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_notum"))
            .current_dir(&case.0)
            .args([
                "latex",
                "paper.notum",
                "--template",
                "university",
                "--split",
                "--replace",
                "--out",
                "out",
            ])
            .output()
            .unwrap()
    };
    let initial = run();
    assert!(
        initial.status.success(),
        "{}",
        String::from_utf8_lossy(&initial.stderr)
    );
    let dir = case.0.join("out");
    let main = fs::read_to_string(dir.join("main.tex")).unwrap();
    for cmd in [
        r"\documentclass{college}",
        r"\input{preamble.tex}",
        r"\maketitle",
        r"\begin{abstract}",
        r"\input{chapters/",
        r"\bibliography{bibliography/references}",
    ] {
        assert_eq!(main.matches(cmd).count(), 1, "{main}");
    }
    assert!(
        !main.contains("NOTUM:")
            && !dir.join(".private.tex").exists()
            && !dir.join("unrelated.notum").exists()
    );
    assert!(dir.join("college.cls").is_file());
    assert!(run().status.success());
    let template = case.0.join("university/main.tex");
    let contents = fs::read_to_string(&template).unwrap();
    fs::write(
        &template,
        contents
            .replace("% NOTUM:TITLE", "")
            .replace("% NOTUM:BIBLIOGRAPHY", ""),
    )
    .unwrap();
    assert!(run().status.success());
    let main = fs::read_to_string(dir.join("main.tex")).unwrap();
    assert_eq!(main.matches(r"\maketitle").count(), 1);
    assert!(main.find(r"\maketitle").unwrap() < main.find(r"\begin{abstract}").unwrap());
    assert_eq!(
        main.matches(r"\bibliography{bibliography/references}")
            .count(),
        1
    );
    fs::write(dir.join("style/colours.sty"), "user edit").unwrap();
    assert!(!run().status.success());
    assert_eq!(
        fs::read_to_string(dir.join("style/colours.sty")).unwrap(),
        "user edit"
    );
}

#[test]
fn publisher_assets_exclude_example_papers_and_warn_about_mixed_outputs() {
    let case = Case::new("assets");
    university(&case);
    fs::write(case.0.join("university/example.tex"), "Sample paper").unwrap();
    fs::write(case.0.join("university/logo.png"), "Sample artwork").unwrap();
    fs::write(
        case.0.join("paper.notum"),
        "@title { Study }\n@author { Lee Jones }\n\n# Results\nA result.",
    )
    .unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_notum"))
        .current_dir(&case.0)
        .args([
            "build",
            "paper.notum",
            "--format",
            "latex,html",
            "--template-assets",
            "university",
            "--anonymous",
            "--out",
            "out",
        ])
        .output()
        .unwrap();
    let messages = String::from_utf8_lossy(&result.stderr);
    assert!(result.status.success(), "{messages}");
    assert!(messages.contains("applies only to LaTeX"));
    let dir = case.0.join("out");
    assert!(dir.join("college.cls").is_file());
    assert!(dir.join("style/colours.sty").is_file());
    for file in ["main.tex", "example.tex", "logo.png", "unrelated.notum"] {
        assert!(!dir.join(file).exists(), "{file}");
    }
    assert!(
        !fs::read_to_string(dir.join("submission.tex"))
            .unwrap()
            .contains("Lee Jones")
    );
    assert!(
        fs::read_to_string(dir.join("paper.html"))
            .unwrap()
            .contains("Lee Jones")
    );
}

#[test]
fn custom_template_rejects_malformed_slots_and_collisions() {
    let case = Case::new("rejected");
    university(&case);
    let root = case.0.join("university");
    let main = root.join("main.tex");
    let original = fs::read_to_string(&main).unwrap();
    let run = || {
        case.command(PAPERS[2])
            .args(["--template", "university", "--split"])
            .output()
            .unwrap()
    };
    for text in [
        original.replace("% NOTUM:BODY", ""),
        original.replace("% NOTUM:BODY", "% NOTUM:BODY\n% NOTUM:BODY"),
        original.replace("% NOTUM:TITLE", "% NOTUM:UNRECOGNISED"),
    ] {
        fs::write(&main, text).unwrap();
        assert!(!run().status.success());
    }
    fs::write(&main, original).unwrap();
    assert!(run().status.success());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("../source.notum", root.join("leak.tex")).unwrap();
        assert!(!run().status.success());
        fs::remove_file(root.join("leak.tex")).unwrap();
    }
    fs::write(root.join("preamble.tex"), "conflict").unwrap();
    assert!(!run().status.success());
}

#[test]
#[ignore = "uses installed TeX and Biber"]
fn compile_custom_split_and_multilingual_manuscripts() {
    let engine = std::env::var("NOTUM_TEST_TEX_ENGINE").unwrap_or_else(|_| "tectonic".into());
    let case = Case::new("advanced");
    university(&case);
    let check = |source: &str, options: &[&str]| {
        let output = case
            .command(source)
            .args(["--compile", "--engine", &engine, "--split"])
            .args(options)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    };
    check(PAPERS[2], &["--template", "university"]);
    check(PAPERS[0], &["--template", "thesis", "--anonymous"]);
    if engine != "tectonic" {
        check(
            PAPERS[2],
            &["--bibliography", "biblatex", "--bib-style", "numeric"],
        );
        if engine != "pdflatex" {
            check(
                include_str!("../../../crates/notum-latex/tests/fixtures/multilingual.notum"),
                &[
                    "--language",
                    "en",
                    "--bibliography",
                    "biblatex",
                    "--bib-style",
                    "authoryear",
                ],
            );
        }
    }
}
