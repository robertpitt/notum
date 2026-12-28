use notum_latex::{Options, Project, Settings, Template, export_with};
use notum_parser::parse_spanned;
use std::path::Path;

fn settings(template: Template) -> Settings {
    Settings::from(Options {
        template,
        body_only: false,
    })
}

fn project(source: &str, settings: &Settings) -> Project {
    let paper = parse_spanned(source).unwrap().paper;
    export_with(&paper, Path::new("."), settings).unwrap()
}

const STUDY: &str = r#"@sources {
@article{survey, author={Jones, A.}, title={A comparison}, journal={Research}, year={2021}}
}
@title(keywords: "measurement, feedback", conference: "Specific Meeting", location: "New York", doi: "10.1234/example") { Comparing methods }
@author(affiliation: "Sample University", department: "R&D", city: "Leeds", country: "UK", email: "paper_test@example.org", orcid: "0000-0002-1825-0097", corresponding: true) { Anna Smith }
@author(affiliation: "Example Institute", city: "Leeds", country: "UK", email: "b@example.org") { Bob Jones }
@abstract { A brief summary. }
# Results
See [@survey] and @ref(bound), @ref(find), @ref(sample), @ref(pair) and @ref(left).

@theorem(name: "Lemma", title: "A bound", id: bound) { A result. }
@proof { By inspection. }
@theorem(name: "Algorithm", id: find) { Find the smallest of the observations. }

@panel(span: all, id: pair, caption: "Groups") {
 @box(id: left, caption: "First") { Group one }
 @box(id: right, caption: "Second") { Group two }
}

@table(id: sample, caption: "Observations", float: top) {
Sample | Time
One | 1
Two | 2
}
@bibliography"#;

#[test]
fn journal_frontmatter_and_bibliography_follow_the_class() {
    for (template, class, author, keywords, bibliography) in [
        (
            Template::Springer,
            r"[pdflatex,sn-mathphys-num]{sn-jnl}",
            r"\author*[1]{Anna Smith}",
            r"\keywords{measurement, feedback}",
            "",
        ),
        (
            Template::Elsevier,
            r"[preprint,12pt]{elsarticle}",
            r"\author[aff1]{Anna Smith\corref{cor1}}",
            r"measurement \sep feedback",
            "elsarticle-num",
        ),
        (
            Template::Lncs,
            r"[runningheads]{llncs}",
            r"\author{Anna Smith\inst{1}",
            r"\keywords{measurement \and feedback}",
            "splncs04",
        ),
        (
            Template::Revtex,
            r"[aps,prl,reprint,amsmath,amssymb]{revtex4-2}",
            r"\author{Anna Smith}",
            r"\keywords{measurement, feedback}",
            "",
        ),
    ] {
        let s = project(STUDY, &settings(template)).source;
        assert!(s.starts_with(&format!(r"\documentclass{class}")), "{s}");
        for fragment in [
            author,
            keywords,
            "Bob Jones",
            "Sample University",
            "Example Institute",
            r"R\&D",
            r"paper\_test@example.org",
            "0000-0002-1825-0097",
            r"\bibliography{references}",
        ] {
            assert!(s.contains(fragment), "missing {fragment} in {s}");
        }
        assert_eq!(s.matches("A brief summary.").count(), 1);
        let abstract_pos = s.find("A brief summary.").unwrap();
        if template == Template::Elsevier {
            assert!(s.find(r"\begin{frontmatter}").unwrap() < abstract_pos);
            assert!(s.find(r"\end{frontmatter}").unwrap() > abstract_pos);
            assert!(!s.contains(r"\maketitle"));
        } else {
            assert_eq!(
                s.find(r"\maketitle").unwrap() < abstract_pos,
                template == Template::Lncs
            );
        }
        if bibliography.is_empty() {
            assert!(!s.contains(r"\bibliographystyle"));
        } else {
            assert!(s.contains(&format!(r"\bibliographystyle{{{bibliography}}}")));
        }
    }
}

#[test]
fn review_projects_omit_identifying_fields_in_every_template() {
    for template in Template::ALL {
        for body in [false, true] {
            let mut config = settings(template);
            config.anonymous = true;
            config.options.body_only = body;
            let s = project(STUDY, &config).source;
            assert!(s.contains("Comparing methods"));
            assert!(s.contains("A brief summary."));
            for private in [
                "Anna Smith",
                "Bob Jones",
                "Example Institute",
                "Sample University",
                "@example.org",
                "0000-0002-1825-0097",
                "Specific Meeting",
                "10.1234/example",
                "New York",
            ] {
                assert!(!s.contains(private), "{template:?} leaked {private} in {s}");
            }
        }
    }
}

#[test]
fn thesis_has_one_contents_page_and_keeps_chapter_numbers_live() {
    let mut config = settings(Template::Thesis);
    config.declaration = Some(r"Original work by A & B. \input{bad}".into());
    config.acknowledgements = Some("Thanks to Prof. Smith.".into());
    let source = "@title { Research }\n@author { Ada }\n@abstract { A study. }\n@chapter(id: intro) { Introduction }\n# Results\nRead @ref(intro).\n@appendix { Notes }";
    let s = project(source, &config).source;
    let mut cursor = s.as_str();
    for part in [
        r"\frontmatter",
        r"\maketitle",
        r"\chapter*{Abstract}",
        r"\chapter*{Declaration}",
        r"Original work by A \& B. \textbackslash{}input\{bad\}",
        r"\chapter*{Acknowledgements}",
        r"\tableofcontents",
        r"\mainmatter",
        r"\chapter{Introduction}\label{intro}",
        r"\section{Results}",
        r"Chapter~\ref{intro}",
        r"\appendix",
        r"\chapter{Notes}",
    ] {
        cursor = cursor
            .split_once(part)
            .unwrap_or_else(|| panic!("missing {part} in {s}"))
            .1;
    }
    assert_eq!(s.matches(r"\tableofcontents").count(), 1);
    config.anonymous = true;
    let anonymous = project(source, &config).source;
    assert!(!anonymous.contains("Original work") && !anonymous.contains("Prof. Smith"));
}

#[test]
fn thesis_promotes_top_level_sections_only_until_an_appendix() {
    let s = project("@section(id: results) { Results }\n## Measurements\nSee @ref(results).\n@appendix { Notes }\n# Sources", &settings(Template::Thesis)).source;
    for part in [
        r"\chapter{Results}\label{results}",
        r"\section{Measurements}",
        r"Chapter~\ref{results}",
        r"\chapter{Notes}",
        r"\section{Sources}",
    ] {
        assert!(s.contains(part), "missing {part} in {s}");
    }
}

#[test]
fn native_statement_names_and_titles_are_escaped_and_tagged_sequences_are_preserved() {
    for name in [
        "Lemma",
        "Definition",
        "Proposition",
        "Example",
        "Corollary",
        "Algorithm",
    ] {
        let src = format!(
            "@theorem(name: \"{name}\", id: result, title: \"Data ] & test\") {{ A result. }}\nSee @ref(result)."
        );
        let s = project(&src, &Settings::default()).source;
        let env = name.to_lowercase();
        assert!(
            s.contains(&format!(r"\newtheorem{{{env}}}{{{name}}}")),
            "{s}"
        );
        assert!(
            s.contains(&format!(
                r"\begin{{{env}}}[{{Data ] \& test}}]\label{{result}}"
            )),
            "{s}"
        );
        assert!(s.contains(&format!(r"{name}~\ref{{result}}")));
    }
    let s = project("@theorem(name: \"Lemma\", id: first, tag: \"1\") { First. }\n@theorem(name: \"Lemma\", id: second) { Second. }\nRead @ref(first) and @ref(second).", &Settings::default()).source;
    assert!(!s.contains(r"\begin{lemma}"));
    assert!(s.contains(r"\hyperref[first]") && s.contains(r"\hyperref[second]"));
}

#[test]
fn floating_preferences_and_panel_width_follow_the_manuscript() {
    let src = r#"@graph(id: diag, float: top, span: all, height: 200pt, align: right, caption: "Data & results") {
  A -> B
}
@graph(float: here) {
  B -> C
}
@table(id: times, span: all, float: next, caption: "Times") {
  Time | Value
  14 | 5
}"#;
    let s = project(src, &settings(Template::Ieee)).source;
    for part in [
        r"\begin{figure*}[!t]",
        r"\makebox[\linewidth][r]",
        r"200.000bp",
        r"\caption{Data \& results}\label{diag}",
        r"\end{figure*}",
        r"\begin{figure}[!ht]",
        r"\begin{table*}[p]",
    ] {
        assert!(s.contains(part), "missing {part} in {s}");
    }
    let panels = project(STUDY, &settings(Template::Acm)).source;
    assert_eq!(panels.matches(r"\begin{figure*}").count(), 1);
    assert_eq!(panels.matches(r"\end{figure*}").count(), 1);
    assert_eq!(panels.matches(r"\begin{subfigure}").count(), 2);
    assert_eq!(panels.matches(r"\caption{Groups}").count(), 1);
}

#[test]
fn elsevier_keeps_the_class_footer_and_trims_only_its_spurious_trailing_space() {
    let mut style = settings(Template::Elsevier);
    let tex = project(STUDY, &style).source;
    assert!(tex.contains(r"\@ifclasslater{elsarticle}{2020/11/20}"));
    assert!(tex.contains(r"\@ifclasslater{elsarticle}{2020/11/21}"));
    assert!(tex.contains(r"\def\@oddfoot{\notum@footer\unskip}"));
    assert!(!tex.contains("nopreprintline"));
    assert!(!tex.contains(r"\hfuzz"));
    style.options.body_only = true;
    assert!(!project(STUDY, &style).source.contains("pprintTitle"));
    assert!(
        !project(STUDY, &settings(Template::Article))
            .source
            .contains("pprintTitle")
    );
}

#[test]
fn acm_prints_the_corresponding_mark_before_guarding_the_metadata_pass() {
    let mut style = settings(Template::Acm);
    let tex = project(STUDY, &style).source;
    let (before, after) = tex.split_once(r"\maketitle").unwrap();
    assert!(before.contains(r"\authornote{Corresponding author.}"));
    assert!(!before.contains("authornotemark"));
    assert!(after.contains(r"\@ifundefined{hyxmp@parse@acmart}"));
    assert!(after.contains(r"\patchcmd{\hyxmp@parse@acmart}{\hbox{\addresses}}"));
    assert!(after.contains(r"\hbox{\let\@authornotemark\relax\addresses}"));
    assert_eq!(tex.matches("authornotemark").count(), 1);
    assert!(!tex.contains(r"\hfuzz"));

    let ordinary = STUDY.replace(", corresponding: true", "");
    assert!(!project(&ordinary, &style).source.contains("authornotemark"));
    style.anonymous = true;
    assert!(!project(STUDY, &style).source.contains("authornotemark"));
    style.anonymous = false;
    style.options.body_only = true;
    assert!(!project(STUDY, &style).source.contains("authornotemark"));
}

#[test]
#[ignore = "requires local TeX with the publisher classes and bibliography styles"]
fn compile_available_publisher_classes_and_thesis() {
    let name = std::env::var("NOTUM_TEST_TEX_ENGINE").unwrap_or_else(|_| "tectonic".into());
    let engine = notum_latex::check::Engine::parse(&name).unwrap();
    for template in [
        Template::Thesis,
        Template::Elsevier,
        Template::Lncs,
        Template::Revtex,
        Template::Ieee,
        Template::Acm,
    ] {
        let p = project(STUDY, &settings(template));
        let report = engine
            .check(&p)
            .unwrap_or_else(|e| panic!("{template:?}: {e}\n{}", p.source));
        assert!(
            !report.issues.iter().any(|(error, _)| *error),
            "{template:?} {:?}",
            report.issues
        );
        assert!(
            !report
                .issues
                .iter()
                .any(|(_, message)| message.contains("Overfull")),
            "{template:?} title page or body overflow: {:?}",
            report.issues
        );
    }
}

#[test]
fn wide_equations_and_running_titles_use_the_selected_class() {
    let src = r#"@title(short_title: "Rates & samples") { Comparing rates }
@author(affiliation: "Research lab") { A. Example }
@columns(2) {
    @equation(id: first, span: all) { a=b }
    @equation(id: second) { x=y }
}
See @ref(first) and @ref(second)."#;
    let revtex = project(src, &settings(Template::Revtex));
    let (_, display) = revtex.source.split_once(r"\begin{widetext}").unwrap();
    let (wide, rest) = display.split_once(r"\end{widetext}").unwrap();
    assert!(wide.contains(r"\label{first}"));
    assert!(rest.contains(r"\label{second}"));
    assert!(!rest.contains("widetext"));
    assert!(!revtex.source.contains("titlerunning"));
    let lncs = project(src, &settings(Template::Lncs));
    assert!(lncs.source.contains(r"\titlerunning{Rates \& samples}"));
    assert!(!lncs.source.contains("widetext"));
}
