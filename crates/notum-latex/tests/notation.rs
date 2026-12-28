//! A LaTeX handoff should retain safe imported commands without overriding a class.
use notum_latex::{Options, Template, export};
use notum_parser::parse_spanned;
use std::path::Path;

const EXAMPLE: &str = r#"@math {
    @define("epl") { \varepsilon }
    @define("R") { \mathbb{R} }
    @define("vect", args: 1) { \mathbf{#1} }
    \newcommand{\Power}[2][2]{#2^{#1}}
    \newcommand{\Ratio}[2]{\frac{#1}{#2}}
    \newcommand{\Mean}[1]{\Ratio{#1}{\Power{x}}}
    \newcommand{\Discarded}{x}
}
Let $\vect{x} \in \R$ and $\Power[3]{x}$.
@equation(id: bound) { \vect{x} \in \R, \quad \epl > 0 }
See @ref(bound).
@table(caption: "Statistics") {
    Name | Example
    Value | $\Mean{y}$
}
"#;

fn manuscript(input: &str) -> String {
    let paper = parse_spanned(input).unwrap().paper;
    export(&paper, Path::new("."), Options::default())
        .unwrap()
        .source
}

#[test]
fn editable_inline_display_and_cell_commands_have_one_definition_per_project() {
    let paper = parse_spanned(EXAMPLE).unwrap().paper;
    for template in Template::ALL {
        let out = export(
            &paper,
            Path::new("."),
            Options {
                template,
                body_only: false,
            },
        )
        .unwrap();
        let tex = &out.source;
        for definition in [
            r"\newcommand{\epl}{\varepsilon}",
            r"\newcommand{\R}{\mathbb{R}}",
            r"\newcommand{\vect}[1]{\mathbf{#1}}",
            r"\newcommand{\Power}[2][2]{#2^{#1}}",
            r"\newcommand{\Ratio}[2]{\frac{#1}{#2}}",
            r"\newcommand{\Mean}[1]{\Ratio{#1}{\Power{x}}}",
        ] {
            assert_eq!(
                tex.matches(definition).count(),
                1,
                "missing {definition} in {tex}"
            );
        }
        assert!(!tex.contains("Discarded"));
        let (preamble, body) = tex.split_once(r"\begin{document}").unwrap();
        assert!(preamble.contains(r"\NotumDeclare{vect}"));
        assert!(body.contains(r"\vect{x} \in \R, \quad \epl > 0"));
        assert!(body.contains(r"\Power[3]{x}"));
        assert!(body.contains(r"\Mean{y}"));
        assert!(body.contains(r"\mathbf{x}\in\mathbb{R},\quad\varepsilon>0"));
        assert!(body.contains(r"\label{bound}"));
    }
}

#[test]
fn unknown_tokens_in_unused_arguments_and_control_names_cannot_escape() {
    for invalid in [
        r"\OnlyFirst{x}{\input{private}}",
        r"\OnlyFirst{x}{^^5cinput{private}}",
        r"\OnlyFirst{x}{\write18{private}}",
        r"\OnlyFirst{x}{\csname private\endcsname}",
    ] {
        let tex = manuscript(&format!(
            "@math {{ \\newcommand{{\\OnlyFirst}}[2]{{#1}} }}\n@equation {{ {invalid} }}"
        ));
        assert!(
            !tex.contains("private") && !tex.contains("OnlyFirst"),
            "{tex}"
        );
        assert!(tex.contains("  x\n"));
    }
    let tex = manuscript("@math { \\newcommand{\\input}{y} }\n@equation { \\input }");
    assert!(!tex.contains(r"\input") && tex.contains("  y\n"));
}

#[test]
fn no_definition_leaks_across_lexical_scopes_or_into_a_fragment() {
    let tex = manuscript(
        r"@math { \newcommand{\Local}{x} }
Outer $\Local$.
@columns(2) {
    @math { \newcommand{\Local}{y} }
    Inside $\Local$.
}
Outside $\Local$.",
    );
    assert!(!tex.contains(r"\newcommand{\Local}"), "{tex}");
    assert!(
        tex.contains("Outer $x$.") && tex.contains("Inside $y$.") && tex.contains("Outside $x$.")
    );
    let paper = parse_spanned(EXAMPLE).unwrap().paper;
    let opts = Options {
        body_only: true,
        ..Default::default()
    };
    let fragment = export(&paper, Path::new("."), opts).unwrap();
    assert!(!fragment.source.contains(r"\vect"));
    assert!(fragment.source.contains(r"\mathbf{x}"));
}

#[test]
#[ignore = "requires a locally installed offline TeX engine"]
fn template_conflict_uses_expansion_and_unaffected_edited_commands_stay_live() {
    let engine = std::env::var("NOTUM_TEST_TEX_ENGINE").unwrap_or_else(|_| "tectonic".into());
    let engine = notum_latex::check::Engine::parse(&engine).unwrap();
    let paper = parse_spanned(EXAMPLE).unwrap().paper;
    let mut project = export(&paper, Path::new("."), Options::default()).unwrap();
    // Pretend the template owns epl. Neither the declaration nor the invocation
    // may replace or execute its definition. The unrelated Power edit must run.
    project.source = project.source.replace(
        r"\makeatletter",
        r"
\newcommand{\epl}{\errmessage{Class command executed}}
\let\NotumSavedEpl\epl
\makeatletter",
    );
    project.source = project.source.replace(
        r"\newcommand{\Power}[2][2]{#2^{#1}}",
        r"
\newcommand{\Power}[2][3]{\gdef\NotumPowerSeen{yes}#2^{#1}}",
    );
    project.source = project.source.replace(
        r"\end{document}",
        r"
\ifx\epl\NotumSavedEpl\else\errmessage{Class command overwritten}\fi
\ifdefined\NotumPowerSeen\else\errmessage{Edited Power macro unused}\fi
\end{document}",
    );
    let report = engine
        .check(&project)
        .unwrap_or_else(|e| panic!("{e}\n{}", project.source));
    assert!(
        !report.issues.iter().any(|(error, _)| *error),
        "{:?}",
        report.issues
    );
}

#[test]
fn long_editable_displays_keep_the_template_width_check() {
    let tex = manuscript(
        r"@math { \newcommand{\Foo}{x} }
@equation { \Foo + abcdefghijklmnopqrstuvwxyz + abcdefghijklmnopqrstuvwxyz }",
    );
    assert!(tex.contains(r"\NotumFit{\Foo +"), "{tex}");
}

const STYLES: &str = r"@math {
    \newcommand{\shiftup}[2]{\raisemathbox{#1}{#2}}
    \newcommand{\epssub}{\shiftup{.2pt}{\varepsilon}}
    \newcommand{\scr}{\mathcal}
    \newcommand{\wt}{\widetilde}
    \newcommand{\fieldof}[1]{\mathds{#1}}
    \newcommand{\adj}[1]{\ket{#1}\!\bra{#1}}
}
@equation { x_{\epssub} + \shiftup{-0.1em}{\scr{F}} + \wt{w} \in \fieldof{R} }
@equation { \operatorname{arg\,min} x + \textit{DP\/} + \mathring{z} + \mathbbm{Q} }
@equation { A \mathbin{+} B \mathrel{=} \mathord{C}_{\raisemathbox{.2pt}{x}} }
@equation { \begin{aligned} x & = \adj{y} \\ y & = \sum_{\substack{i \in A \\ j \in B}} \scr{G}_{ij} \end{aligned} \tag{A} }
@equation { \begin{cases} x & \text{if $x \in \fieldof{R}$} \\ y & \text{otherwise} \end{cases} }
";

#[test]
fn style_forwarding_raised_subscripts_and_literal_grids_remain_editable() {
    let tex = manuscript(STYLES);
    for token in [
        r"\newcommand{\NotumRaiseMath}[2]",
        r"\newcommand{\shiftup}[2]{\NotumRaiseMath{#1}{#2}}",
        r"\newcommand{\epssub}{\shiftup{.2pt}{\varepsilon}}",
        r"\newcommand{\scr}{\mathcal}",
        r"\newcommand{\wt}{\widetilde}",
        r"\newcommand{\fieldof}[1]{\mathbb{#1}}",
        r"\operatorname{arg\,min}",
        r"\textit{DP\/}",
        r"\mathring{z}",
        r"\mathbb{Q}",
        r"\mathbin{+}",
        r"\mathord{C}",
        r"\NotumRaiseMath{0.2pt}{x}",
        r"\begin{aligned} x & = \adj{y}",
        r"\text{if \(x \in \fieldof{R}\)}",
    ] {
        assert!(tex.contains(token), "missing {token} in {tex}");
    }
    assert_eq!(tex.matches(r"\tag{A}").count(), 1);
    assert!(!tex.contains(r"\raisemathbox") && !tex.contains(r"\mathds"));
}

#[test]
#[ignore = "requires a locally installed offline TeX engine"]
fn recompile_styles_and_raised_subscripts() {
    let engine = std::env::var("NOTUM_TEST_TEX_ENGINE").unwrap_or_else(|_| "tectonic".into());
    let engine = notum_latex::check::Engine::parse(&engine).unwrap();
    let paper = parse_spanned(STYLES).unwrap().paper;
    let project = export(&paper, Path::new("."), Options::default()).unwrap();
    let report = engine
        .check(&project)
        .unwrap_or_else(|e| panic!("{e}\n{}", project.source));
    assert!(
        !report.issues.iter().any(|(error, _)| *error),
        "{:?}",
        report.issues
    );
}

#[test]
fn consuming_commands_and_latex_text_preserve_native_meaning() {
    for equation in [
        r"\sqrt\Alias",
        r"\sqrt[3]\Alias",
        r"\frac\Alias{2}",
        r"\frac{1}\Alias",
        r"\widehat\Alias",
        r"\mathbf\Alias",
        r"\Alias + \text{a_b}",
        r"\Alias + \textit{a^b}",
        r"\Alias + \operatorname{a_b}",
        r"\Label{a_b}",
        r"\Root{\Alias}",
    ] {
        let tex = manuscript(&format!(
            r"@math {{
                \newcommand{{\Alias}}{{x+y}}
                \newcommand{{\Label}}[1]{{\text{{#1}}}}
                \newcommand{{\Root}}[1]{{\sqrt#1}}
            }}
            @equation {{ {equation} }}"
        ));
        assert!(
            !tex.contains(r"\NotumDeclare"),
            "ambiguous {equation} in {tex}"
        );
    }
}

#[test]
fn deliberate_ieee_break_is_retained_for_an_editable_display() {
    let input = r"@math { \newcommand{\Alias}{x} }
@equation { \begin{array}{cccc}\Alias&x&y&z\end{array}\qquad w = u }";
    let paper = parse_spanned(input).unwrap().paper;
    let out = export(
        &paper,
        Path::new("."),
        Options {
            template: Template::Ieee,
            body_only: false,
        },
    )
    .unwrap();
    assert!(
        out.source
            .contains(r"\begin{gathered}\begin{array}{cccc}\Alias"),
        "{}",
        out.source
    );
    assert_eq!(
        out.source.matches(r"\begin{gathered}").count(),
        2,
        "{}",
        out.source
    );
}

#[test]
fn raised_labels_keep_their_default_style_across_nested_helpers() {
    let tex = manuscript(
        r"@math {
    \newcommand{\shift}[2]{\raisemathbox{#1}{#2}}
    \newcommand{\offset}[2]{#1_{\shift{.2pt}{\hspace*{-0.1ex}\scriptscriptstyle #2}}}
    \newcommand{\smallE}{\varepsilon}
}
@equation { \offset{A}{b} + \frac1\smallE }",
    );
    assert!(
        tex.contains(r"\newcommand{\shift}[2]{\NotumRaiseMath{#1}{#2}}"),
        "{tex}"
    );
    assert!(tex.contains(
        r"\newcommand{\offset}[2]{#1_{\shift{.2pt}{\hspace*{-0.1ex}\scriptscriptstyle #2}}}"
    ));
    assert!(tex.contains(r"\offset{A}{b} + \frac1\smallE"));
}

#[test]
fn unicode_digit_runs_and_prescripts_use_portable_tex() {
    let tex = manuscript(
        r"@math { \newcommand{\vDigit}{\mathbf{v}} }
@equation { \vDigit₁₂ = \prescript{\vDigit^\#}{}{\mathbf{F}} }",
    );
    assert!(
        tex.contains(r"\vDigit_{12} = \prescript{\vDigit^\#}{}{\mathbf{F}}"),
        "{tex}"
    );
    assert!(!tex.contains("₁₂"));
}
