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
        "check", "build", "preview", "export", "pdf", "html", "bench",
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
    let src = "@page(A4, margin: 20px)\n@columns(1, gpa: 5mm) {\n@sectoin { Hi }\n}";
    p.write(src.as_bytes());
    for action in ["check", "validate", "lint"] {
        let data = report(p.run(action, &["--json"]), false);
        assert_eq!(data["command"], action);
        let diagnostics = data["diagnostics"].as_array().unwrap();
        assert_eq!(diagnostics.len(), 3, "{data}");
        for (d, (code, selected, replacement)) in diagnostics.iter().zip([
            ("F0304", "px", "mm"),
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
fn validate_skips_layout_check_preserves_it() {
    let p = Project::new("no-layout");
    p.write(b"@title { Paper }\n   @figure(\"absent.png\") { Chart }");
    let valid = report(p.run("validate", &["--json"]), true);
    assert!(valid["pages"].is_null());
    let check = report(p.run("check", &["--json"]), false);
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
    let src = r#"@style report for page { paper: A4, widths: [1fr, 2fr] }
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
