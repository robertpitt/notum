use notum_math_expand::{Definitions, extract_latex};

#[test]
fn round_trip_preamble_and_dependencies() {
    let src = r"\documentclass{article}
% \newcommand{\Bad}{invalid}
\newcommand*{\Expected}[1]{\E\left[#1\right]}
\newcommand\E{\mathbb{E}}
\def\norm#1{\left\lVert #1 \right\rVert}
\DeclareMathOperator{\Var}{Var}
\begin{document}
\def\later{x}
";
    let report = extract_latex(src).unwrap();
    assert_eq!(report.imported, 4, "{report:?}");
    assert!(report.diagnostics.is_empty());
    assert!(!report.source.contains("Bad") && !report.source.contains("later"));
    let mut defs = Definitions::default();
    defs.load(
        report
            .source
            .strip_prefix("@math {")
            .unwrap()
            .trim_end()
            .strip_suffix('}')
            .unwrap(),
    )
    .unwrap();
    let expr = defs.expand(r"\Expected{\norm{x}}+\Var(X)").unwrap();
    assert!(expr.contains(r"\mathbb{E}"));
    assert!(expr.contains(r"\operatorname{Var}"));
    notum_math_syntax::mathml(&expr, 1).unwrap();
}

#[test]
fn unsafe_ambiguous_and_context_dependent_candidates_are_omitted() {
    let src = r"% Unicode α β
\newcommand{\Bad}{\input{secrets.tex}}
\newcommand{\Block}{@include(foo)}
\def\dup{a}
\renewcommand{\dup}{b}
\newcommand{\looping}{\looping}
\newcommand{\badArg}[1][2]{#1}
\newcommand{\frac}{f}
\newcommand{\Good}{x}
\iftrue
\newcommand{\Ignore}{y}";
    let report = extract_latex(src).unwrap();
    assert_eq!(report.source, "@math {\n    @define(\"Good\") { x }\n}\n");
    assert_eq!(
        report.diagnostics[0].offset,
        src.find("\\newcommand").unwrap()
    );
    assert_eq!(report.diagnostics.len(), 7, "{report:?}");
    assert!(extract_latex(&r"\def\X{a}".repeat(513)).is_err());
}

#[test]
fn no_dangling_aliases_even_when_a_specific_argument_parses() {
    let report = extract_latex(
        r"\def\half#1{\frac#1}
\newcommand{\ratio}{\half{12}}
\newcommand{\alias}{\ratio}
\newcommand{\input}{x}
\newcommand{\Other}{y}",
    )
    .unwrap();
    assert_eq!(report.source, "@math {\n    @define(\"Other\") { y }\n}\n");
    assert_eq!(report.diagnostics.len(), 4);
}

#[test]
fn select_forward_dependencies_without_unrelated_or_failed_helpers() {
    let src = r"
        \NewDocumentCommand{\ratio}{m m}{\frac{\sq{#1}}{\sq{#2}}}
        \DeclareRobustCommand{\sq}[1]{\pow{#1}{2}}
        \gdef\pow#1#2{{#1}^{#2}}
        \def\Unused{x}
        \def\Unsupported{\Orphan+\input{file}}
        \def\Orphan{y}
        \NewDocumentCommand{\Optional}{O{3} m}{#1+#2}";
    let report =
        notum_math_expand::extract_selected(src, false, &["ratio", "Unsupported", "Optional"])
            .unwrap();
    assert_eq!(report.imported, 3, "{report:?}");
    for name in ["ratio", "sq", "pow"] {
        assert!(report.source.contains(&format!("\"{name}\"")));
    }
    assert!(!report.source.contains("Orphan"));
    assert!(notum_math_expand::extract_selected(src, false, &["!bad"]).is_err());
}

#[test]
fn nested_fragment_scope_and_redefinitions_remain_excluded() {
    let src = r"\maketitle \section{A}
    \begin{document}
    \begin{equation}\def\hidden{x}\end{equation}
    $\def\inline{x}$ $$\def\display{x}$$ \(\def\other{x}\) \[\def\mathonly{x}\]
    {\def\local{x}} \def\dupe{a}
    \end{document}
    \def\Good{X} \def\dupe{b}
    \iftrue \def\TooLate{X} \fi";
    assert_eq!(extract_latex(src).unwrap().imported, 0);
    let report = notum_math_expand::extract_selected(src, true, &[]).unwrap();
    assert_eq!(report.source, "@math {\n    @define(\"Good\") { X }\n}\n");
    assert_eq!(report.diagnostics.len(), 2);
}

#[test]
fn explicit_selection_can_reduce_large_libraries_to_one_alias() {
    let src = r"\def\Unused{x}".repeat(530) + r"\def\Wanted{y}";
    let report = notum_math_expand::extract_selected(&src, false, &["Wanted"]).unwrap();
    assert_eq!(report.imported, 1);
    assert!(report.source.contains("Wanted"));
}

#[test]
fn omitted_conventions_warn_without_changing_the_imported_source() {
    let tex = r"% β
\newcommand{\R}{r}
\renewcommand{\R}{s}
\newcommand{\bx}[1][0]{#1}
\newcommand{\calA}{\unknown}
\newcommand{\E}{e}
\newcommand{\Ordinary}{\unknown}";
    let result = extract_latex(tex).unwrap();
    assert_eq!(result.imported, 1);
    assert_eq!(result.source, "@math {\n    @define(\"E\") { e }\n}\n");
    assert_eq!(result.diagnostics.len(), 4, "{result:?}");
    for (issue, declaration, expansion) in [
        (&result.diagnostics[0], r"\renewcommand{\R}", r"\mathbb{R}"),
        (&result.diagnostics[1], r"\newcommand{\bx}", r"\bm{x}"),
        (
            &result.diagnostics[2],
            r"\newcommand{\calA}",
            r"\mathcal{A}",
        ),
    ] {
        assert_eq!(issue.offset, tex.find(declaration).unwrap());
        assert!(issue.message.contains(expansion), "{issue:?}");
        assert!(issue.message.contains("@math(shorthand: off)"));
    }
    assert!(!result.diagnostics[3].message.contains("shorthand"));
}

#[test]
fn missing_selected_conventions_report_the_actual_default() {
    let defs = Definitions::notum();
    for (name, _) in notum_math_expand::shorthand_commands() {
        let result = notum_math_expand::extract_selected("", false, &[name]).unwrap();
        assert!(result.source.is_empty());
        assert_eq!(result.diagnostics.len(), 1);
        let cmd = format!("\\{name}");
        let expansion = defs.expand(&cmd).unwrap();
        assert_ne!(expansion, cmd);
        let msg = &result.diagnostics[0].message;
        assert!(msg.contains(expansion.as_ref()), "{msg}");
        assert!(msg.contains("@math(shorthand: off)"));
    }
}
