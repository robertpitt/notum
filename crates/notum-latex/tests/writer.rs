use notum_latex::{Options, Template, export};
use notum_parser::parse_spanned;
use std::path::Path;

fn source(src: &str, options: Options) -> String {
    let paper = parse_spanned(src).unwrap().paper;
    export(&paper, Path::new("."), options).unwrap().source
}

#[test]
fn operators_colours_symbols_and_table_rules_stay_editable() {
    let manuscript = r#"@equation(id: eq:star) { \operatorname{\mathbb{E}}_{\digamma} \mathrel{\equiv} \textcolor{red}{\utilde{x}} \tag{$\star$} }
See @ref(eq:star).
@equation { \arraycolsep1ex \renewcommand{\arraystretch}{1.5} \begin{array}{|c||c|} \hline \multicolumn{2}{|c|}{\rule[-1pt]{0pt}{8pt}\text{Heading}} \\ \hline\hline x&y \\ \hline\end{array} \tag{Test$(\Omega)$} }
@equation { \parbox{72pt}{\tiny One $x$ \\ two} }"#;
    let tex = source(manuscript, Options::default());
    for command in [
        r"\operatorname{\mathbb{E}}",
        r"\digamma",
        r"\mathrel{\equiv}",
        r"\usepackage{xcolor}",
        r"\textcolor[HTML]{FF0000}",
        r"\underset{\sim}{x}",
        r"\ensuremath{\star}",
        r"\ensuremath{\Omega}",
        r"\eqref{eq:star}",
        r"\setlength{\arraycolsep}{1ex}",
        r"\renewcommand{\arraystretch}{1.5}",
        r"\begin{array}{|c||c|}",
        r"\multicolumn{2}{|c|}",
        r"\hline\hline",
        r"\parbox{72pt}{\tiny One",
    ] {
        assert!(tex.contains(command), "missing {command} in\n{tex}");
    }
    assert!(!source("@equation { x }", Options::default()).contains(r"\usepackage{xcolor}"));
}

#[test]
fn article_retains_frontmatter_and_live_references() {
    let manuscript = r#"@title { Evidence & argument }
@author { A. Example }
@author { B. Researcher }
@abstract { We test **the claim**. }

@section(id: sec:start) { Start }
See @ref(eq:x) and @ref(sec:start, text: "the opening"). Equation @ref(eq:y) follows.

@equation(id: eq:x, tag: "A") { x = 1 }
@equation(id: eq:y) { y = 2 }
@equation { a = b \notag }
@theorem(id: thm:l) { A claim. }
@proof { An argument. }"#;
    let tex = source(manuscript, Options::default());
    for fragment in [
        r"\documentclass{article}",
        r"\title{Evidence \& argument}",
        r"\author{A. Example \and B. Researcher}",
        r"\begin{abstract}",
        r"We test \textbf{the claim}.",
        r"\section{Start}\label{sec:start}",
        r"Equation~\eqref{eq:x}",
        r"\hyperref[sec:start]{the opening}",
        r"Equation \eqref{eq:y}",
        r"\tag{A}",
        r"\label{eq:x}",
        r"\begin{equation*}",
        r"\begin{theorem}\label{thm:l}",
        r"\begin{proof}",
    ] {
        assert!(tex.contains(fragment), "missing {fragment} in\n{tex}");
    }
    assert_eq!(tex.matches(r"\stepcounter{equation}").count(), 1);
    assert_eq!(tex.matches(r"\tag").count(), 1);
}

#[test]
fn body_and_book_preserve_divisions() {
    let src = "@title { Thesis }\n@author { A. Example }\n@abstract { Summary }\n@chapter(id: intro) { Introduction }\n# Data\nNotes.\n@appendix { Sources }";
    let book = source(
        src,
        Options {
            template: Template::Book,
            body_only: false,
        },
    );
    assert!(book.contains(r"\documentclass{book}"));
    assert!(book.contains(r"\chapter*{Abstract}"));
    assert!(book.contains(r"\appendix"));
    let body = source(
        src,
        Options {
            template: Template::Report,
            body_only: true,
        },
    );
    assert!(!body.contains(r"\documentclass"));
    assert!(!body.contains(r"\begin{document}"));
    assert!(body.contains(r"\chapter{Introduction}\label{intro}"));
    assert!(body.contains(r"\section{Data}"));
    assert!(body.contains("Thesis") && body.contains("A. Example"));
    assert!(
        body.lines()
            .filter(|l| l.contains(r"\usepackage"))
            .all(|l| l.starts_with('%'))
    );
}

#[test]
fn notes_lists_tables_and_sensitive_characters() {
    let src = r#"A paragraph@footnote { First **note**. } with 50% & tea.

See @link("https://example.com/a_b?q=x%20y&n=1#p") { data }.
@footnote { Last note. }
@list(ordered) {
    One
        Child
    Two
}
@table(rich: true, caption: "Checks & balances") {
    | Group | @span(2) { Metric } |
    | @rows(2) { *Test* } | A | $x$ |
    | B | 4 |
}
@code { \end{verbatim}\input{bad} }
"#;
    let tex = source(src, Options::default());
    for fragment in [
        r"A paragraph\footnote{First \textbf{note}.} with 50\% \& tea.",
        r"\href{https://example.com/a\_b?q=x\%20y\&n=1\#p}{data}.\footnote{Last note.}",
        r"\caption{Checks \& balances}",
        r"\multicolumn{2}",
        r"\multirow{2}{*}{\emph{Test}} & A & $x$",
        r" & B & 4",
    ] {
        assert!(tex.contains(fragment), "missing {fragment} in\n{tex}");
    }
    assert_eq!(tex.matches(r"\begin{enumerate}").count(), 2);
    assert_eq!(tex.matches(r"\end{enumerate}").count(), 2);
    assert_eq!(tex.matches(r"\footnote{").count(), 2);
    assert!(!tex.contains(r"\input{bad}"));
    assert!(tex.contains(r"\textbackslash{}input"));
}

#[test]
fn unsupported_list_depth_reports_source_line() {
    let src = "@list(ordered) {\nA\n  B\n    C\n      D\n        E\n}";
    let paper = parse_spanned(src).unwrap().paper;
    let error = export(&paper, Path::new("."), Options::default())
        .err()
        .unwrap();
    assert!(error.to_string().contains("line 6"), "{error}");
}

#[test]
fn custom_and_starred_targets_keep_authored_link_text() {
    let manuscript = r#"@theorem(name: "Lemma", id: lemma, tag: "A") { Claim. }
@equation(id: mass) { m = 1 \tag*{Mass} }
Read @ref(lemma, text: "Claim & proof") and @ref(mass)."#;
    let tex = source(manuscript, Options::default());
    assert!(tex.contains(r"\phantomsection\label{lemma}"));
    assert!(tex.contains(r"\hyperref[lemma]{Claim \& proof}"));
    assert!(tex.contains(r"\tag*{Mass}"));
    assert!(tex.contains(r"Equation~\ref{mass}"));
}

#[test]
fn invalid_display_tag_reports_the_block() {
    let mut paper = parse_spanned("@equation { x }").unwrap().paper;
    paper.blocks[0].note = "é".into();
    let err = export(&paper, Path::new("."), Options::default())
        .err()
        .unwrap();
    assert!(err.to_string().starts_with("line 1: equation:"), "{err}");
}

const CONFERENCE: &str = r#"@sources {
@book{work, author={Smith, Ada}, title={First}, publisher={Press}, year={2020}}
}
@title { Evidence & argument }
@author { A. Example }
@author { B. Researcher }
@abstract { A short summary. }

# Methods
See @ref(thm:p) and [@work].

@theorem(id: thm:p) { The result is $x$. }
@proof { An argument. }
@figure("data:image/svg+xml;base64,PHN2ZyB3aWR0aD0iODAiIGhlaWdodD0iMTIiIHhtbG5zPSJodHRwOi8vd3d3LnczLm9yZy8yMDAwL3N2ZyI+PHJlY3Qgd2lkdGg9IjgwIiBoZWlnaHQ9IjEyIi8+PC9zdmc+", id: "fig:bar", alt: "A & B") { The bar. }
@bibliography"#;

#[test]
fn ieee_uses_conference_authors_proofs_and_bibliography() {
    let tex = source(
        CONFERENCE,
        Options {
            template: Template::Ieee,
            body_only: false,
        },
    );
    assert!(tex.starts_with(r"\documentclass[conference]{IEEEtran}"));
    assert!(tex.contains(
        r"\author{\IEEEauthorblockN{A. Example}
\and
\IEEEauthorblockN{B. Researcher}}"
    ));
    assert!(tex.find(r"\maketitle").unwrap() < tex.find(r"\begin{abstract}").unwrap());
    assert!(tex.contains(r"\begin{IEEEproof}"));
    assert!(tex.contains(r"\bibliographystyle{IEEEtran}"));
    assert!(tex.contains(r"\cite{work}"));
    assert!(tex.contains(r"author affiliations"));
    assert!(!tex.contains(r"\usepackage{amsthm}"));
    assert!(!tex.contains(r"\usepackage{natbib}"));
}

#[test]
fn acm_defers_counters_and_metadata_to_the_class() {
    let tex = source(
        CONFERENCE,
        Options {
            template: Template::Acm,
            body_only: false,
        },
    );
    assert!(tex.starts_with(r"\documentclass[sigconf]{acmart}"));
    assert!(tex.contains(r"\acmDOI{}") && tex.contains(r"\acmConference[]{}{}{}"));
    assert!(tex.contains(r"\renewcommand{\footnotetextcopyrightpermission}[1]{}"));
    assert!(tex.contains("author affiliations"));
    assert_eq!(tex.matches(r"\author{").count(), 2);
    assert!(!tex.contains(r"\affiliation{"));
    assert_eq!(tex.matches("A short summary.").count(), 1);
    assert!(tex.find(r"\end{abstract}").unwrap() < tex.find(r"\maketitle").unwrap());
    assert!(tex.contains(r"\Description{A \& B}"));
    assert!(tex.contains(r"\bibliographystyle{ACM-Reference-Format}"));
    assert!(tex.contains(r"Theorem~\ref{thm:p}"));
    for duplicate in [
        r"\newtheorem{theorem}",
        r"\usepackage{amsthm}",
        r"\usepackage{graphicx}",
        r"\usepackage[hidelinks]{hyperref}",
        r"\usepackage{natbib}",
    ] {
        assert!(!tex.contains(duplicate), "{duplicate}");
    }
}

#[test]
fn acm_body_does_not_capture_a_second_title_block() {
    let tex = source(
        "@title { Example }\n@abstract { Short summary. }\n# Results",
        Options {
            template: Template::Acm,
            body_only: true,
        },
    );
    assert!(tex.contains(r"\section*{Abstract}"));
    assert!(tex.contains("Short summary."));
    assert!(!tex.contains(r"\begin{abstract}"));
    assert!(!tex.contains(r"\maketitle"));
    assert!(!tex.contains(r"\acmConference"));
}

#[test]
fn literal_code_preserves_spaces_inside_script_runs() {
    let tex = source("@code {print(مرحبا بكم)  print(漢字)}", Options::default());
    assert!(!tex.contains(r"\begin{verbatim}"));
    assert!(tex.contains(r"\NotumArabic{مرحبا بكم}"));
    assert!(tex.contains(r"\NotumHan{漢字}"));
    assert!(tex.contains(r"\obeyspaces"));
}

const METADATA: &str = r#"@title(keywords: "analysis, data", conference: "Science & Tools", date: "May 2026", location: "Chicago", doi: "10.1234/report", isbn: "978-1-4028-9462-6") { A study }
@author(affiliation: "University", department: "R&D", city: "Chicago", country: "USA", email: "a_b@example.org", orcid: "0000-0002-1825-0097", corresponding: true) { A. Writer }
@abstract { Summary. }
# Method
Details."#;

#[test]
fn metadata_maps_to_class_fields_with_keywords_in_the_right_place() {
    for template in [Template::Article, Template::Ieee, Template::Acm] {
        let tex = source(
            METADATA,
            Options {
                template,
                body_only: false,
            },
        );
        for fragment in [
            r"Science \& Tools",
            "10.1234/report",
            "978-1-4028-9462-6",
            r"R\&D",
            r"a\_b@example.org",
            "0000-0002-1825-0097",
            "Corresponding author",
        ] {
            assert!(tex.contains(fragment), "{fragment} in {tex}");
        }
        assert!(!tex.contains("Complete author affiliations"));
        assert_eq!(tex.matches("analysis, data").count(), 1);
        let terms = tex.find("analysis, data").unwrap();
        assert!(terms > tex.find(r"\end{abstract}").unwrap());
        match template {
            Template::Acm => {
                for line in [
                    r"\authornote{Corresponding author.}",
                    r"\orcid{0000-0002-1825-0097}",
                    r"\email{a\_b@example.org}",
                    r"\institution{University}",
                    r"\country{USA}",
                    r"\keywords{analysis, data}",
                    r"\acmConference[]{Science \& Tools}{May 2026}{Chicago}",
                ] {
                    assert!(tex.contains(line), "{line} in {tex}");
                }
                assert!(terms < tex.find(r"\maketitle").unwrap());
            }
            Template::Ieee => {
                assert!(tex.contains(r"\IEEEauthorblockA{"));
                assert!(tex.contains(r"\begin{IEEEkeywords}"));
            }
            _ => {
                assert!(tex.contains(r"\thanks{"));
                assert!(tex.contains(r"\textbf{Keywords}"));
            }
        }
    }
}

#[test]
fn body_only_and_incomplete_affiliations_preserve_authored_fields() {
    let body = source(
        METADATA,
        Options {
            template: Template::Acm,
            body_only: true,
        },
    );
    for field in [
        r"R\&D",
        "10.1234/report",
        "0000-0002-1825-0097",
        "analysis, data",
    ] {
        assert!(body.contains(field), "{field} in {body}");
    }
    let acm = source(
        "@title { Work }\n@author(affiliation: \"School\") { Ada }\n# Start",
        Options {
            template: Template::Acm,
            body_only: false,
        },
    );
    assert!(acm.contains("Complete author affiliations"));
    assert!(acm.contains(r"\institution{School}"));
    assert!(acm.contains(r"\country{}"));
    assert!(!acm.contains(r"\email{"));
}
