//! Exercise the installed command interface in isolated, writable projects.
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
};

struct Project(PathBuf);
impl Project {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("notum-cli-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn write(&self, source: &[u8]) {
        fs::write(self.0.join("paper.notum"), source).unwrap()
    }
    fn command(&self, action: &str) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_notum"));
        command
            .current_dir(&self.0)
            .arg(action)
            .arg("paper.notum")
            .env_remove("NOTUM_FONT_DIR")
            .env_remove("NOTUM_FALLBACK_FONTS");
        command
    }
    fn run(&self, cmd: &str, args: &[&str]) -> Output {
        self.command(cmd).args(args).output().unwrap()
    }
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn success(out: Output) {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
fn failure(out: Output, expected: &str) {
    let e = String::from_utf8(out.stderr).unwrap();
    assert!(
        !out.status.success() && e.contains(expected),
        "{e:?} missing {expected}"
    );
    assert!(!e.contains("panicked"));
}

#[test]
fn diagnostics_reach_every_command() {
    let p = Project::new("errors");
    p.write(b"First line\n  See @ref(\"lost\").");
    for action in [
        "check", "build", "preview", "export", "pdf", "html", "latex", "bench",
    ] {
        failure(
            p.run(action, &[]),
            "paper.notum:2:7: unknown reference lost",
        );
    }
    assert!(!p.0.join("build").exists());
    p.write(b"\xff");
    failure(p.run("check", &[]), "UTF-8");
    p.write(b"@title { Paper }\n   @figure(\"absent.png\") { Chart }");
    for action in ["check", "html", "pdf"] {
        failure(p.run(action, &[]), "paper.notum:2:4:");
    }
    p.write(b"@equation { x = \\oops }");
    failure(p.run("check", &[]), "paper.notum:1:17:");
    p.write(b"Safe text.");
    failure(
        p.command("preview")
            .env("NOTUM_FONT_DIR", &p.0)
            .output()
            .unwrap(),
        "NOTUM_FONT_DIR",
    );
    fs::write(p.0.join("blocked"), "retain").unwrap();
    for action in ["pdf", "html", "build", "export", "preview"] {
        assert!(!p.run(action, &["--out", "blocked"]).status.success());
    }
    assert_eq!(fs::read(p.0.join("blocked")).unwrap(), b"retain");
}

#[test]
fn complete_generations_only() {
    let p = Project::new("publication");
    p.write(&include_bytes!("../../../examples/kitchen-sync.notum")[..]);
    for action in ["pdf", "html", "export"] {
        success(p.run(action, &[]));
    }
    let pdf = p.0.join("build/pdf/paper.pdf");
    let html = p.0.join("build/html/paper.html");
    let good = fs::read(&pdf).unwrap();
    assert!(good.starts_with(b"%PDF-"));
    let article = fs::read_to_string(&html).unwrap();
    assert!(article.contains("<table") && article.contains("<math"));
    let svg = p.0.join("build/export");
    assert!(svg.join("notum-2.svg").is_file());
    p.write(b"@columns(2) { broken");
    for action in ["pdf", "html", "export"] {
        let flags = if action == "export" {
            &["--replace"][..]
        } else {
            &[]
        };
        failure(p.run(action, flags), "missing closing brace");
    }
    assert_eq!(fs::read(&pdf).unwrap(), good);
    assert_eq!(fs::read_to_string(&html).unwrap(), article);
    p.write(b"One paragraph.");
    // Reproduce an interruption after the old directory was stashed.
    let backup = p.0.join("build/.export.previous");
    fs::rename(&svg, &backup).unwrap();
    failure(p.run("export", &["--replace"]), "inspect saved output");
    fs::rename(&backup, &svg).unwrap();
    let extra = svg.join("unrelated");
    fs::write(&extra, b"keep").unwrap();
    failure(p.run("export", &["--replace"]), "contents changed");
    fs::remove_file(extra).unwrap();
    success(p.run("export", &["--replace"]));
    assert!(!svg.join("notum-2.svg").exists());
    let page = svg.join("notum-1.svg");
    fs::write(&page, b"author edit").unwrap();
    failure(p.run("export", &["--replace"]), "modified page");
    assert_eq!(fs::read(page).unwrap(), b"author edit");
}

#[test]
fn format_selection_and_replacing_a_multi_output_build() {
    let p = Project::new("mixed");
    p.write(b"One.\n@pagebreak\nTwo.\n@pagebreak\nThree.\n@pagebreak\nFour.\n@pagebreak\nFive.");
    success(p.run("build", &["--format", "png,html,svg"]));
    let dir = p.0.join("build/paper");
    let manifest = fs::read_to_string(dir.join(".notum-pages")).unwrap();
    let mut names = manifest
        .lines()
        .skip(1)
        .map(|line| line.split_once(' ').unwrap().1);
    for n in 1..=5 {
        let svg = format!("notum-{n}.svg");
        let png = format!("paper-{n}.png");
        assert_eq!(names.next(), Some(svg.as_str()));
        assert_eq!(names.next(), Some(png.as_str()));
        let pixels = notum_svg::render(&fs::read(dir.join(svg)).unwrap()).unwrap();
        let encoded = fs::read(dir.join(png)).unwrap();
        let decoded = resvg::tiny_skia::Pixmap::decode_png(&encoded).unwrap();
        assert!(decoded.data() == pixels.data(), "page {n} lost pixels");
    }
    assert_eq!(names.next(), None);
    success(p.run("preview", &["--page", "4"]));
    assert_eq!(
        fs::read(p.0.join("build/preview/paper-4.png")).unwrap(),
        fs::read(dir.join("paper-4.png")).unwrap()
    );
    for invalid in ["0", "6"] {
        failure(
            p.run("preview", &["--page", invalid]),
            "choose a page from 1 to 5",
        );
    }
    assert!(!dir.join("paper.pdf").exists());
    let article = dir.join("paper.html");
    let original = fs::read(&article).unwrap();
    fs::write(&article, "edited").unwrap();
    p.write(b"New edition.");
    failure(p.run("build", &["--replace"]), "modified page");
    assert_eq!(fs::read(&article).unwrap(), b"edited");
    fs::write(&article, original).unwrap();
    success(p.run("build", &["--replace"]));
    assert!(dir.join("paper.pdf").exists());
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
    for action in ["png", "svg"] {
        success(p.run(action, &[]));
    }
    success(p.run("build", &["--format", "html", "--replace"]));
    assert!(article.exists() && !dir.join("paper.pdf").exists());
    failure(
        p.run("build", &["--format", "pdf,"]),
        "unknown output format",
    );
}

fn report(out: Output, expected: bool) -> serde_json::Value {
    assert_eq!(out.status.code(), Some(i32::from(!expected)), "{out:?}");
    assert!(out.stderr.is_empty(), "{out:?}");
    let value: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(value["ok"], expected);
    assert_eq!(value["input"], "paper.notum");
    value
}

#[test]
fn diagnostic_commands_report_each_mistake_without_writing_files() {
    let p = Project::new("validate");
    let src = "@page(A4, margin: 20mx)\n@columns(1, gpa: 5mm) {\n@sectoin { Hi }\n}";
    p.write(src.as_bytes());
    for action in ["check", "validate", "lint"] {
        let data = report(p.run(action, &["--json"]), false);
        assert_eq!(data["command"], action);
        let diagnostics = data["diagnostics"].as_array().unwrap();
        assert_eq!(diagnostics.len(), 3, "{data}");
        for (d, (code, selected, replacement)) in diagnostics.iter().zip([
            ("F0304", "mx", "mm"),
            ("F0202", "gpa", "gap"),
            ("F0201", "sectoin", "section"),
        ]) {
            let span = &d["primary"];
            assert_eq!(d["severity"], "error");
            assert_eq!(d["code"], code);
            assert_eq!(span["path"], "paper.notum");
            assert_eq!(span["start"], src.find(selected).unwrap());
            assert_eq!(span["end"], src.find(selected).unwrap() + selected.len());
            assert_eq!(d["fixes"][0]["span"], *span);
            assert_eq!(d["fixes"][0]["replacement"], replacement);
        }
        let text = p.run(action, &[]);
        assert!(!text.status.success());
        let diagnostic = String::from_utf8(text.stderr).unwrap();
        for hint in ["paper.notum:1:21:", "F0304", "^^", "mm", "gap", "section"] {
            assert!(diagnostic.contains(hint), "{diagnostic:?} missing {hint}");
        }
    }
    assert_eq!(fs::read_to_string(p.0.join("paper.notum")).unwrap(), src);
    assert_eq!(fs::read_dir(&p.0).unwrap().count(), 1);
}

#[test]
fn included_diagnostics_keep_original_unicode_positions() {
    let p = Project::new("included-errors");
    p.write(b"@include(\"chapter.notum\")\n");
    let src = "Heading.\r\n🍽 See @ref(\"lost\").";
    fs::write(p.0.join("chapter.notum"), src).unwrap();
    for action in ["validate", "check"] {
        let data = report(p.run(action, &["--json"]), false);
        let span = &data["diagnostics"][0]["primary"];
        assert_eq!(span["path"], "chapter.notum");
        assert_eq!(span["line"], 2);
        assert_eq!(span["column"], 13);
        assert_eq!(span["end_column"], 17);
        assert_eq!(span["start"], src.find("lost").unwrap());
    }
}

#[test]
fn lint_is_advisory_and_never_rewrites() {
    let p = Project::new("lint");
    let src = "Hello.  \n";
    p.write(src.as_bytes());
    let valid = report(p.run("validate", &["--json"]), true);
    assert_eq!(valid["diagnostics"], serde_json::json!([]));
    let lint = report(p.run("lint", &["--json"]), true);
    let d = &lint["diagnostics"][0];
    assert_eq!(d["severity"], "warning");
    assert_eq!(d["code"], "F0701");
    assert_eq!(d["fixes"][0]["replacement"], "");
    assert_eq!(fs::read_to_string(p.0.join("paper.notum")).unwrap(), src);
    let data = report(p.run("check", &["--json"]), true);
    assert_eq!(data["pages"], 1);
    assert_eq!(data["diagnostics"], serde_json::json!([]));
}

#[test]
fn syntax_only_skips_layout_while_validate_checks_assets() {
    let p = Project::new("no-layout");
    p.write(b"@title { Paper }\n   @figure(\"absent.png\") { Chart }");
    let valid = report(p.run("validate", &["--syntax-only", "--json"]), true);
    assert!(valid["pages"].is_null());
    let check = report(p.run("validate", &["--json"]), false);
    let d = &check["diagnostics"][0];
    assert_eq!(d["code"], "F0801");
    assert_eq!(d["primary"]["line"], 2);
    assert_eq!(d["primary"]["column"], 4);
    assert!(d["message"].as_str().unwrap().contains("absent.png"));
}

#[test]
fn json_also_covers_input_errors_and_related_locations() {
    let p = Project::new("json");
    for action in ["validate", "check", "lint"] {
        let data = report(p.run(action, &["--json"]), false);
        assert_eq!(data["diagnostics"][0]["code"], "F0601");
        assert!(data["diagnostics"][0]["primary"].is_null());
    }
    p.write(b"@section(id: \"one\") { One }\n@section(id: \"one\") { Again }");
    let data = report(p.run("validate", &["--json"]), false);
    let duplicate = data["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["code"] == "F0402")
        .unwrap();
    assert_eq!(duplicate["related"][0]["span"]["line"], 1);
    assert_eq!(duplicate["primary"]["line"], 2);
    failure(p.run("lint", &["--replace"]), "notum lint");
    failure(p.run("validate", &["--json", "--json"]), "notum validate");
}

#[test]
fn suggested_edits_round_trip_in_the_included_file() {
    let p = Project::new("fix-roundtrip");
    p.write(b"@include(\"chapter.notum\")\r\n");
    let child = p.0.join("chapter.notum");
    let src = "Café. $\\frca{1}{2} + \\frca{3}{4}$.  \r\n@sectoin { Results }\r\n";
    fs::write(&child, src).unwrap();
    let result = report(p.run("lint", &["--json"]), false);
    let diagnostics = result["diagnostics"].as_array().unwrap();
    assert_eq!(diagnostics.len(), 4, "{result}");
    assert_eq!(fs::read_to_string(&child).unwrap(), src);
    // A client applies non-overlapping edits from the end of the original
    // revision so a change in length cannot shift an earlier location.
    let mut revised = src.to_owned();
    for d in diagnostics.iter().rev() {
        let fix = &d["fixes"][0];
        let span = &fix["span"];
        assert_eq!(span["path"], "chapter.notum");
        let byte = |field: &str| span[field].as_u64().unwrap() as usize;
        revised.replace_range(
            byte("start")..byte("end"),
            fix["replacement"].as_str().unwrap(),
        );
    }
    assert_eq!(
        revised,
        "Café. $\\frac{1}{2} + \\frac{3}{4}$.\r\n@section { Results }\r\n"
    );
    fs::write(&child, revised).unwrap();
    for cmd in ["check", "validate", "lint"] {
        let checked = report(p.run(cmd, &["--json"]), true);
        assert_eq!(checked["diagnostics"], serde_json::json!([]));
    }
}

#[test]
fn preparation_freezes_dependencies_for_all_outputs_and_reloads_next_revision() {
    use notum_svg::{Prepared, font_dir, language::parse_spanned};
    let project = Project::new("prepared");
    let dir = &project.0;
    let src = r#"@sources("works.bib")
A station manual [@survey].
@figure("strip.svg") { Station marker }
@data(id: routes, source: "routes.csv")
@chart(data: routes, caption: "Station loads") {
    @x("Source")
    @bar("Load")
}
@graph(data: routes, layout: layered, caption: "Route") {
    @edge(from: "Source", to: "Target")
}
@bibliography(style: ieee)"#;
    fs::write(
        dir.join("works.bib"),
        "@book{survey, author={Vale, Ada}, title={Survey Manual}, publisher={Press}, year={2023}}",
    )
    .unwrap();
    fs::write(dir.join("strip.svg"), r#"<svg width="80" height="12" xmlns="http://www.w3.org/2000/svg"><rect width="80" height="12"/></svg>"#).unwrap();
    fs::write(
        dir.join("routes.csv"),
        "Source,Target,Load\nPier,Hill,4\nHill,Park,2\n",
    )
    .unwrap();
    let prepare = || Prepared::new(parse_spanned(src).unwrap().paper, dir);
    let prepared = prepare().unwrap();
    for name in ["works.bib", "strip.svg", "routes.csv"] {
        fs::remove_file(dir.join(name)).unwrap();
    }
    let latex = notum_latex::export_prepared(&prepared, Default::default()).unwrap();
    assert!(latex.source.contains(r"\citep{survey}"));
    assert!(
        std::str::from_utf8(&latex.files["references.bib"])
            .unwrap()
            .contains("Survey Manual")
    );
    assert_eq!(
        latex.files.keys().filter(|k| k.ends_with(".pdf")).count(),
        3
    );
    let html = notum_html::export_prepared(&prepared).unwrap();
    assert!(html.contains("Survey Manual") && html.contains("Pier") && html.contains("Park"));
    let (pages, report) = prepared
        .typeset(&font_dir(), notum_svg::Output::SvgAndPrint)
        .unwrap();
    assert_eq!(pages.len(), report.pages.len());
    assert!(pages.join("").contains("Pier"));
    assert!(prepare().is_err());
}

#[test]
fn shortcuts_and_native_syntax_share_cli_validation() {
    let p = Project::new("shortcuts");
    let src = r#"@style(report, for: page) { paper: A4, widths: [1fr, 2fr] }
@page(style: report, footer: "${page} / ${pages}", features: {liga: true})
# Café {#intro}
@with(size: 12pt) {
    See [#intro] and @ref(intro).
}
@columns(style: report) {
    - Peas
    - Rice
    @columnbreak
    Served@footnote{After six.} daily.
}
| Dish | Price |
| Soup | 2.50 |
@math { @define ratio(a, b) { \frac{${a}}{${b}} } }
@equation { \ratio{2}{3} }
```text
@include("missing.notum")
{
```"#;
    p.write(src.as_bytes());
    for action in ["validate", "check", "lint"] {
        success(p.run(action, &["--json"]));
    }
    success(p.run("build", &["--format", "svg,html,pdf,png"]));
    for broken in [
        src.replace("[#intro]", "[#absent]"),
        src.replace("2fr", "0fr"),
        src.replace("liga: true", "liga: wrong"),
    ] {
        p.write(broken.as_bytes());
        for action in ["validate", "check", "lint"] {
            let result = p.run(action, &["--json"]);
            assert!(!result.status.success(), "{action} accepted {broken}");
            let report = serde_json::from_slice::<serde_json::Value>(&result.stdout).unwrap();
            assert!(!report["diagnostics"].as_array().unwrap().is_empty());
        }
    }
}

#[test]
fn standalone_markdown_checks_and_builds_offline_without_notum_expansion() {
    let p = Project::new("markdown");
    let source = r#"# Café

@include("not-a-manuscript.notum")

<script>alert("raw HTML")</script>

See [results](#results) or [web](https://example.com)[intro](#café)$x$.

## Results

- One
  - Two
- Three

![Local figure](sample.png)

![Missing figure](missing.png)

![Remote figure](https://example.com/sample.png)

| Test | Value |
| --- | ---: |
| A | $1 \lt 2$ |

$$
x^2 + y^2
$$
"#;
    fs::write(p.0.join("paper.MD"), source).unwrap();
    resvg::tiny_skia::Pixmap::new(8, 4)
        .unwrap()
        .save_png(p.0.join("sample.png"))
        .unwrap();
    let run = |action: &str, args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_notum"))
            .current_dir(&p.0)
            .arg(action)
            .arg("paper.MD")
            .args(args)
            .env_remove("NOTUM_FONT_DIR")
            .env_remove("NOTUM_FALLBACK_FONTS")
            .output()
            .unwrap()
    };
    for command in ["validate", "lint", "check"] {
        success(run(command, &["--json"]));
    }
    success(run(
        "build",
        &["--format", "pdf,svg,html,png", "--out", "review"],
    ));
    let dir = p.0.join("review");
    let html = fs::read_to_string(dir.join("paper.html")).unwrap();
    for token in [
        "Café",
        "@include",
        "&lt;script&gt;",
        "href=\"#results\"",
        "href=\"#md:u:",
        "<table",
        "<math",
        "data:image/png",
        "Missing figure",
        "Remote figure",
    ] {
        assert!(html.contains(token), "missing {token}");
    }
    assert!(!html.contains("<script>") && !html.contains("https://example.com/sample.png"));
    assert_eq!(html.matches("<img ").count(), 1);
    assert!(
        fs::read(dir.join("paper.pdf"))
            .unwrap()
            .starts_with(b"%PDF")
    );
    assert!(dir.join("notum-1.svg").is_file() && dir.join("paper-1.png").is_file());
    assert_eq!(fs::read_to_string(p.0.join("paper.MD")).unwrap(), source);
    fs::write(p.0.join("sample.png"), b"invalid").unwrap();
    assert!(!run("check", &[]).status.success());
}

#[test]
fn latex_projects_share_preparation_and_protect_edited_files() {
    let p = Project::new("latex");
    p.write(
        br#"@sources {
@book{a_1, author={Smith, Ada}, title={First}, publisher={Press}, year={2020}}
@book{unused, author={Smith, Ada}, title={Unrelated}, year={2024}}
}
@title { Water & wind }
# Results

See @ref(eq:mean) and [@a_1, p. 12].

@equation(id: eq:mean) { \frac{x+y}{2} }
@bibliography"#,
    );
    let check = report(p.run("check", &["--target", "latex", "--json"]), true);
    assert!(check["pages"].is_null());
    assert!(!p.0.join("build").exists());
    success(p.run("build", &["--format", "latex,html,latex-zip,pdf,svg"]));
    let dir = p.0.join("build/paper");
    let source = fs::read_to_string(dir.join("paper.tex")).unwrap();
    assert!(source.contains(r"\title{Water \& wind}"));
    assert!(source.contains(r"\eqref{eq:mean}"));
    assert!(source.contains(r"\citep[p.~12]{a_1}"));
    assert!(source.contains(r"\bibliography{references}"));
    let bib = fs::read_to_string(dir.join("references.bib")).unwrap();
    assert!(bib.contains("@book{a_1,") && !bib.contains("unused"));
    let archive = fs::read(dir.join("paper.zip")).unwrap();
    assert!(dir.join("paper.pdf").is_file() && dir.join("notum-1.svg").is_file());
    success(p.run("latex", &["--zip"]));
    assert_eq!(
        archive,
        fs::read(p.0.join("build/latex/paper.zip")).unwrap()
    );
    success(p.run("build", &["--format", "latex", "--body-only", "--replace"]));
    let body = fs::read_to_string(dir.join("paper.tex")).unwrap();
    assert!(!body.contains(r"\documentclass"));
    assert!(body.contains(r"\section{Results}"));
    assert!(!dir.join("paper.zip").exists());
    fs::write(dir.join("references.bib"), "edited").unwrap();
    failure(
        p.run("build", &["--format", "latex", "--replace"]),
        "modified",
    );
    assert_eq!(
        fs::read_to_string(dir.join("references.bib")).unwrap(),
        "edited"
    );
}

#[test]
fn latex_profiles_and_errors_skip_page_layout() {
    let p = Project::new("latex-check");
    p.write(b"@chapter { Data }\nResults.");
    success(
        p.command("latex")
            .args(["--template", "report"])
            .env("NOTUM_FONT_DIR", &p.0)
            .output()
            .unwrap(),
    );
    let dest = p.0.join("build/latex/paper.tex");
    let original = fs::read_to_string(&dest).unwrap();
    assert!(original.starts_with(r"\documentclass{report}"));
    failure(
        p.run("latex", &["--template", "unknown"]),
        "expected LaTeX template",
    );
    failure(p.run("build", &["--body-only"]), "require latex");
    p.write("Test\n\n@equation { Ж x }".as_bytes());
    let failure_report = report(p.run("check", &["--target", "latex", "--json"]), false);
    assert!(
        failure_report
            .to_string()
            .contains("unsupported LaTeX math symbol"),
        "{failure_report}"
    );
    failure(p.run("latex", &["--replace"]), "unsupported LaTeX");
    assert_eq!(fs::read_to_string(dest).unwrap(), original);
}

/// Exercise an actual multi-pass TeX engine when a populated cache is available.
#[test]
#[ignore = "requires Tectonic and cached standard LaTeX resources"]
fn latex_compiles_with_bibtex_and_numbered_links() {
    let p = Project::new("latex-engine");
    p.write(
        br#"@sources {
@book{a, author={Smith, Ada}, title={An Example}, publisher={Press}, address={London}, year={2020}}
}
@title { Proof & example }
@author { A. Researcher }
@abstract { A test of probability bounds. }
# Measurements

See @ref(prob), @ref(bound), @ref(steps) and [@a, p. 99].

@equation(id: prob, tag: "P") { \Pr(A) \geq 0 }
@equation(id: bound) { \Pr(A) \leq 1 }
@graph(id: steps, direction: right, alt: "Setup followed by measurement", caption: "Workflow") {
    Setup -> Measure
}
@bibliography"#,
    );
    for class in ["article", "report", "book", "ieee", "acm"] {
        success(p.run("latex", &["--template", class, "--out", class]));
        let dir = p.0.join(class);
        let run = Command::new("tectonic")
            .args([
                "--only-cached",
                "--untrusted",
                "--keep-logs",
                "--keep-intermediates",
                "paper.tex",
            ])
            .current_dir(&dir)
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(
            run.status.success() && !stderr.contains("already defined"),
            "{stderr}"
        );
        // Verify destinations and the actual BibTeX run for every class.
        let aux = fs::read_to_string(dir.join("paper.aux")).unwrap();
        for key in ["prob", "bound", "steps"] {
            assert!(aux.contains(&format!(r"\newlabel{{{key}}}")), "{aux}");
        }
        let style = match class {
            "ieee" => "IEEEtran.bst",
            "acm" => "ACM-Reference-Format.bst",
            _ => "IEEEtran.bst",
        };
        let blg = fs::read_to_string(dir.join("paper.blg")).unwrap();
        assert!(
            blg.contains(style) && !blg.contains("error message"),
            "{blg}"
        );
        assert!(
            fs::read_to_string(dir.join("paper.bbl"))
                .unwrap()
                .contains("An Example")
        );
        assert!(
            !stderr.contains("could not represent character"),
            "{stderr}"
        );
        let log = fs::read_to_string(dir.join("paper.log")).unwrap();
        for issue in [
            "undefined references",
            "undefined citations",
            "Missing character",
        ] {
            assert!(!log.contains(issue), "{class}: {issue}");
        }
        assert!(dir.join("paper.pdf").is_file());
    }
}

#[test]
fn check_and_export_conference_manuscripts() {
    let p = Project::new("conference-exports");
    p.write(
        br#"@sources {
@book{a, author={Smith, Ana}, title={One Book}, publisher={Press}, year={2021}}
}
@title { Results }
@author { Ana Smith }
@abstract { Summary. }
# Introduction

See [@a, p. 3].
@bibliography(style: apa)"#,
    );
    for (profile, class, style) in [
        ("ieee", "[conference]{IEEEtran}", "IEEEtran"),
        ("acm", "[sigconf]{acmart}", "ACM-Reference-Format"),
    ] {
        let check = report(
            p.run(
                "check",
                &["--target", "latex", "--template", profile, "--json"],
            ),
            true,
        );
        assert!(check["pages"].is_null());
        let messages = check["diagnostics"].to_string();
        assert!(messages.contains("conference draft") && messages.contains("APA"));
        assert!(!p.0.join(profile).exists());
        success(p.run(
            "build",
            &[
                "--format",
                "latex,latex-zip,pdf",
                "--template",
                profile,
                "--out",
                profile,
            ],
        ));
        let dir = p.0.join(profile);
        let src = fs::read_to_string(dir.join("paper.tex")).unwrap();
        assert!(src.starts_with(&format!(r"\documentclass{class}")));
        assert!(src.contains(&format!(r"\bibliographystyle{{{style}}}")));
        assert!(src.contains(r"\cite[p.~3]{a}"));
        assert!(!src.contains("plainnat") && !src.contains("unsrtnat"));
        assert!(dir.join("references.bib").is_file() && dir.join("paper.pdf").is_file());
        let archive = fs::read(dir.join("paper.zip")).unwrap();
        assert!(archive.windows(src.len()).any(|w| w == src.as_bytes()));
        success(p.run(
            "latex",
            &[
                "--template",
                profile,
                "--body-only",
                "--out",
                profile,
                "--replace",
            ],
        ));
        let body = fs::read_to_string(dir.join("paper.tex")).unwrap();
        assert!(!body.contains(r"\documentclass") && !body.contains(r"\maketitle"));
        assert!(body.contains(&format!(r"\bibliographystyle{{{style}}}")));
    }
    failure(p.run("check", &["--template", "acm"]), "--target latex");
}

#[test]
fn replace_checks_the_generated_font_and_license_files() {
    let p = Project::new("latex-fonts");
    p.write("Rice 米 and ماء.".as_bytes());
    success(p.run("latex", &[]));
    let dir = p.0.join("build/latex");
    for file in [
        "NotumArabic-Regular.ttf",
        "OFL-Arabic.txt",
        "NotumHan-Regular.ttf",
        "OFL-Han.txt",
    ] {
        assert!(dir.join(file).is_file());
    }
    p.write("Rice 米.".as_bytes());
    success(p.run("latex", &["--replace"]));
    assert!(!dir.join("NotumArabic-Regular.ttf").exists());
    fs::write(dir.join("OFL-Han.txt"), "changed").unwrap();
    failure(p.run("latex", &["--replace"]), "modified");
    assert_eq!(
        fs::read_to_string(dir.join("OFL-Han.txt")).unwrap(),
        "changed"
    );
}

#[test]
#[ignore = "requires Tectonic with cached packages and fonts"]
fn kitchen_sync_latex_has_all_glyphs_and_fits_the_lines() {
    let p = Project::new("kitchen-latex");
    p.write(include_bytes!("../../../examples/kitchen-sync.notum"));
    for template in ["article", "ieee", "acm"] {
        success(p.run("latex", &["--template", template, "--out", template]));
        let dir = p.0.join(template);
        let tex = fs::read_to_string(dir.join("paper.tex")).unwrap();
        assert!(tex.contains("ابدأ بتحضير") && tex.contains("现在开始做米饭"));
        assert!(!tex.contains(r"\hfuzz") && !tex.contains(r"\hbadness"));
        success(
            Command::new("tectonic")
                .current_dir(&dir)
                .args([
                    "--only-cached",
                    "--untrusted",
                    "--keep-logs",
                    "--keep-intermediates",
                    "paper.tex",
                ])
                .output()
                .unwrap(),
        );
        let log = fs::read_to_string(dir.join("paper.log")).unwrap();
        for issue in [
            "Missing character",
            "Overfull",
            "undefined references",
            "undefined citations",
        ] {
            assert!(
                !log.contains(issue),
                "unexpected {issue} in Kitchen Sync ({template})"
            );
        }
        if template == "article" {
            assert!(!log.contains("Underfull"));
        }
    }
}

#[test]
fn help_is_scoped_to_the_public_commands() {
    let help = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_notum"))
            .args(args)
            .output()
            .unwrap();
        let text = String::from_utf8(out.stdout.clone()).unwrap();
        success(out);
        assert!(!text.contains('\x1b'));
        assert!(text.contains("Examples"));
        text
    };
    let top = help(&[]);
    assert_eq!(top, help(&["--help"]));
    let commands = top
        .split_once("Commands\n")
        .unwrap()
        .1
        .split_once("\n\n")
        .unwrap()
        .0;
    assert_eq!(
        commands
            .lines()
            .map(|line| line.split_whitespace().next().unwrap())
            .collect::<Vec<_>>(),
        [
            "build", "preview", "validate", "editor", "update", "rollback"
        ]
    );
    for (name, flag) in [
        ("build", "--watch"),
        ("preview", "--page"),
        ("validate", "--lint"),
        ("editor", "--read"),
        ("update", "--check"),
        ("rollback", "offline"),
    ] {
        let text = help(&[name, "--help"]);
        assert!(text.contains(flag));
        assert_eq!(text, help(&["help", name]));
    }
    let out = Command::new(env!("CARGO_BIN_EXE_notum"))
        .args(["watch", "paper.notum"])
        .output()
        .unwrap();
    failure(out, "unknown command");
}

#[test]
fn maintenance_rejects_unmanaged_installs_and_invalid_options_offline() {
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_notum"))
            .args(args)
            .output()
            .unwrap()
    };
    success(run(&["--version"]));
    failure(run(&["update", "--version"]), "requires MAJOR.MINOR.PATCH");
    failure(run(&["update", "--version", "1.0.0-rc.1"]), "only stable");
    failure(
        run(&["update", "--check", "--version=1.2.3"]),
        "invalid arguments",
    );
    failure(run(&["rollback", "--check"]), "invalid arguments");
    for args in [
        &["update"][..],
        &["update", "--version=1.2.3"],
        &["rollback"],
    ] {
        failure(run(args), "official installer");
    }
}

#[test]
fn default_build_and_preview_support_short_flags() {
    let p = Project::new("implicit");
    p.write(b"First.\n@pagebreak\nSecond.");
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_notum"))
            .current_dir(&p.0)
            .args(args)
            .output()
            .unwrap()
    };
    success(run(&["paper.notum"]));
    let default = fs::read(p.0.join("build/paper/paper.pdf")).unwrap();
    assert!(default.starts_with(b"%PDF-"));
    let output = run(&["-q", "build", "-f", "pdf,html", "paper.notum", "-o", "dist"]);
    assert!(output.stdout.is_empty() && output.stderr.is_empty());
    success(output);
    assert_eq!(fs::read(p.0.join("dist/paper.pdf")).unwrap(), default);
    assert!(p.0.join("dist/paper.html").is_file());
    success(run(&[
        "preview",
        "paper.notum",
        "-p",
        "2",
        "-f",
        "svg",
        "--out=preview",
    ]));
    let svg = fs::read_to_string(p.0.join("preview/paper-2.svg")).unwrap();
    assert!(svg.contains("Second.") && !svg.contains("First."));
    success(run(&[
        "paper.notum",
        "-f",
        "latex",
        "-t",
        "ieee",
        "--zip",
        "-o",
        "submit",
    ]));
    assert!(p.0.join("submit/paper.zip").is_file());
    success(run(&[
        "paper.notum",
        "--profile",
        "ua1",
        "--title",
        "An article",
        "-o",
        "accessible",
    ]));
    assert!(p.0.join("accessible/paper.ua1.pdf").is_file());
    failure(run(&["paper.notum", "--debounce", "3"]), "requires --watch");
    failure(run(&["preview", "paper.notum", "--watch"]), "notum preview");
}

#[test]
fn validate_lint_preserves_page_counts_and_strict_status() {
    let p = Project::new("strict");
    p.write(b"Test.  \n");
    for strict in [false, true] {
        let mut args = vec!["--lint", "--json"];
        if strict {
            args.push("--strict");
        }
        let data = report(p.run("validate", &args), !strict);
        assert_eq!(data["command"], "validate");
        assert_eq!(data["pages"], 1);
        assert_eq!(data["diagnostics"][0]["code"], "F0701");
        assert_eq!(data["diagnostics"][0]["severity"], "warning");
    }
    assert_eq!(fs::read_dir(&p.0).unwrap().count(), 1);
}

#[test]
fn watch_tracks_dependencies_recovers_and_protects_manual_edits() {
    use std::{
        process::Stdio,
        thread,
        time::{Duration, Instant},
    };
    struct Watcher(std::process::Child);
    impl Drop for Watcher {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let p = Project::new("watch");
    let chapter = p.0.join("chapter.notum");
    let log = p.0.join("watch.log");
    let out = p.0.join("build/paper");
    let html = out.join("paper.html");
    let pdf = out.join("paper.pdf");
    let wait = |ready: &dyn Fn() -> bool| {
        let start = Instant::now();
        while !ready() {
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "{}",
                fs::read_to_string(&log).unwrap_or_default()
            );
            thread::sleep(Duration::from_millis(40));
        }
    };
    let logged = |s: &str| fs::read_to_string(&log).is_ok_and(|t| t.contains(s));
    let rendered = |s: &str| fs::read_to_string(&html).is_ok_and(|t| t.contains(s));
    p.write(b"Original.");
    let _watch = Watcher(
        Command::new(env!("CARGO_BIN_EXE_notum"))
            .current_dir(&p.0)
            .args([
                "paper.notum",
                "--watch",
                "--debounce",
                "15",
                "-f",
                "pdf,html",
            ])
            .stdout(Stdio::null())
            .stderr(fs::File::create(&log).unwrap())
            .spawn()
            .unwrap(),
    );
    wait(&|| rendered("Original."));
    let first = fs::read(&pdf).unwrap();
    p.write(b"@include(\"chapter.notum\")");
    wait(&|| logged("Build failed"));
    assert_eq!(fs::read(&pdf).unwrap(), first);
    fs::write(&chapter, "New chapter.").unwrap();
    wait(&|| rendered("New chapter."));
    assert_ne!(fs::read(&pdf).unwrap(), first);
    fs::write(&chapter, "Another revision.").unwrap();
    wait(&|| rendered("Another revision."));
    p.write(b"Original.");
    wait(&|| rendered("Original."));
    assert_eq!(fs::read(&pdf).unwrap(), first);
    fs::write(&html, "keep my edits").unwrap();
    p.write(b"Last revision.");
    wait(&|| logged("modified page"));
    assert_eq!(fs::read_to_string(&html).unwrap(), "keep my edits");
    assert_eq!(fs::read(pdf).unwrap(), first);
}
