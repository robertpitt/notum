use std::{fs, process::Command};

#[test]
fn migrates_math_only_and_compiles_with_libraries() {
    let dir = std::env::temp_dir().join(format!("notum-import-math-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("math.tex");
    let old = r"\newcommand{\bx}{\mathbf{x}}
\newcommand{\Skip}{\input{other}}
\newcommand{\Bound}[1][\cdot]{\lvert #1 \rvert}
\begin{document}";
    fs::write(&file, old).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_notum"))
        .arg("import-math")
        .arg(&file)
        .output()
        .unwrap();
    assert!(result.status.success());
    assert!(
        String::from_utf8(result.stderr)
            .unwrap()
            .contains("math.tex:2:")
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), old);
    let mut native = String::from_utf8(result.stdout).unwrap();
    assert!(native.contains(r"\newcommand{\Bound}[1][\cdot]{\lvert #1 \rvert}"));
    native.push_str(
        r#"
@math { @use("algebra") @use("probability") @use("statistics") @use("calculus") }
@equation { \E[\norm{\bx}] + \Var(X) + \mean{x} + \Prob(A\given B) }
@equation { \R+\C+\Z+\N+\Q+\inner{a}{b}+\abs{x}+\Tr(A) }
@equation { \deriv{x}{t}+\pderiv{f}{x}+\int x\dd x+\Cov(X,Y)+\Corr(X,Y) }
@equation { \Bound + \Bound[x] }
"#,
    );
    let doc = notum_svg::Document::from_source(&native, &dir).unwrap();
    assert!(doc.pages[0].contains("double-struck"));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn import_fragment_selection_preserves_dependencies() {
    let file =
        std::env::temp_dir().join(format!("notum-import-fragment-{}.tex", std::process::id()));
    fs::write(
        &file,
        r"\section{S} \def\Selected{\Helper} \def\Helper{x} \def\Other{y}",
    )
    .unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_notum"))
        .arg("import-math")
        .arg(&file)
        .args(["--only", "Selected", "--fragments"])
        .output()
        .unwrap();
    fs::remove_file(file).unwrap();
    assert!(result.status.success());
    let output = String::from_utf8(result.stdout).unwrap();
    assert!(output.contains("Selected") && output.contains("Helper") && !output.contains("Other"));
}

#[test]
fn export_the_reviewable_shorthand_vocabulary() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_notum"))
        .args(["import-math", "--shorthands"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let names: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(names["R"], r"\mathbb{R}");
    assert_eq!(names["bx"], r"\bm{x}");
    assert!(names.get("frac").is_none());
}

#[test]
fn recover_selected_notation_for_review_without_evaluating_the_source() {
    let dir = std::env::temp_dir().join(format!("notum-recover-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("paper.tex");
    let src = r"\ifpdf\def\Uncertain{x}\else\def\Uncertain{y}\fi
        \let\Level=\varepsilon
        \newcommand{\Noise}[1]{\Level_{#1}}
        \newcommand{\Skip}{\input{other}}";
    fs::write(&file, src).unwrap();
    let run = |flags: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_notum"))
            .arg("import-math")
            .arg(&file)
            .args(flags)
            .output()
            .unwrap()
    };
    for flags in [
        &["--recover"][..],
        &["--fragments", "--recover", "--only", "Noise"],
        &["--fragments", "--only", "Noise"],
        &["--recover", "--only", "Uncertain,Skip"],
    ] {
        let result = run(flags);
        assert!(!result.status.success() && result.stdout.is_empty());
    }
    let result = run(&["--recover", "--only", "Noise"]);
    assert!(result.status.success());
    let msg = String::from_utf8(result.stderr).unwrap();
    assert!(msg.contains("review original file order"), "{msg}");
    let mut source = String::from_utf8(result.stdout).unwrap();
    assert!(source.contains("Noise") && source.contains("Level"));
    assert!(!source.contains("Uncertain") && !source.contains("Skip"));
    source.push_str(r"@equation { \Noise{t} > 0 }");
    let doc = notum_svg::Document::from_source(&source, &dir).unwrap();
    assert_eq!(doc.pages.len(), 1);
    assert_eq!(fs::read_to_string(&file).unwrap(), src);
    fs::remove_dir_all(dir).unwrap();
}
