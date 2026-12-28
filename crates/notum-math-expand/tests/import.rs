use notum_math_expand::{Definitions, extract_latex, extract_recovered};

#[test]
fn inactive_formatting_switch_preserves_the_following_group() {
    let src = r"\newcommand{\paint}{}\newcommand{\discard}[1]{}";
    assert_eq!(extract_latex(src).unwrap().imported, 0);
    let report = extract_recovered(src, &["paint", "discard"]).unwrap();
    assert_eq!(report.imported, 1, "{report:?}");
    assert!(!report.source.contains("discard"));
    let mut defs = Definitions::default();
    defs.load(
        report
            .source
            .strip_prefix("@math {\n")
            .unwrap()
            .strip_suffix("}\n")
            .unwrap(),
    )
    .unwrap();
    let input = r"α\paint\paint{T_r}";
    let mapped = defs.expand_mapped(input).unwrap();
    assert_eq!(mapped.text, "α{T_r}");
    assert_eq!(&input[mapped.original_span(0..2)], "α");
    assert_eq!(&input[mapped.original_span(2..7)], "{T_r}");
    assert!(defs.define("lose", 1, "").is_err());
    assert!(notum_math_syntax::mathml(&defs.expand(r"\paint").unwrap(), 1).is_err());
}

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
\newcommand{\badArg}[1][\unknown]{#1}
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
\newcommand{\bx}[1][#2]{#1}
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

#[test]
fn selected_optional_argument_round_trips_default_dependencies() {
    let source = r"\newcommand{\Pair}[2][\Base]{\left(#1,#2\right)}
        \newcommand{\Base}{\alpha} \newcommand{\Other}{y}";
    let result = notum_math_expand::extract_selected(source, false, &["Pair"]).unwrap();
    assert_eq!(result.imported, 2, "{result:?}");
    assert!(result.diagnostics.is_empty());
    assert!(
        result
            .source
            .contains(r"\newcommand{\Pair}[2][\Base]{\left(#1,#2\right)}")
    );
    assert!(result.source.contains(r#"@define("Base")"#));
    assert!(!result.source.contains("Other"));
    let mut defs = Definitions::default();
    let body = result
        .source
        .strip_prefix("@math {\n")
        .unwrap()
        .strip_suffix("}\n")
        .unwrap();
    defs.load(body).unwrap();
    let expanded = defs.expand(r"\Pair{x}+\Pair[b]{y}").unwrap();
    assert_eq!(expanded, r"\left(\alpha,x\right)+\left(b,y\right)");
    notum_math_syntax::mathml(&expanded, 1).unwrap();
}

#[test]
fn importer_checks_both_forms_and_omits_ambiguous_defaults() {
    for source in [
        r"\newcommand{\Take}[1][12]{\frac#1}",
        r"\newcommand{\Take}[1][\unknown]{#1}",
        r"\newcommand{\Take}[1][\input{file}]{#1}",
        r"\newcommand{\Take}[1][\Base]{#1}\def\Base{x}\def\Base{y}",
        r"\newcommand{\Take}[1][x]{#1}\renewcommand{\Take}[1][y]{#1}",
        r"\newcommand{\Take}[1][\newcommand{\Hidden}{x}]{#1}",
        r"\newcommand{\Take}[1][\newcommand{\Hidden}{x}",
        r"\newcommand{\Take}[0][x]{x}",
    ] {
        let result = extract_latex(source).unwrap();
        assert!(result.source.is_empty(), "{source}: {result:?}");
        assert!(!result.diagnostics.is_empty());
    }
}

#[test]
fn recovery_resumes_after_balanced_scopes_and_selects_only_valid_dependencies() {
    let src = r"% αβ
    \newif\ifdraft
    \ifdraft \def\DraftOnly{x}\else \ifpdf\def\PdfOnly{y}\fi\fi
    \makeatletter \newcommand{\Internal}{z}\def\private@name{w}\makeatother
    \begingroup\def\Local{x}\endgroup
    \ExplSyntaxOn \def\Expl{a}\ExplSyntaxOff
    \newcommand{\Bound}[2][\Small]{#2+#1}
    \newcommand{\Small}{\varepsilon}
    \newcommand{\Small}{\varepsilon}
    \def\Unused{x}";
    let names = ["Bound", "DraftOnly", "PdfOnly", "Internal", "Local", "Expl"];
    for fragments in [false, true] {
        let result = notum_math_expand::extract_selected(src, fragments, &names).unwrap();
        assert!(result.source.is_empty());
    }
    let result = extract_recovered(src, &names).unwrap();
    assert_eq!(result.imported, 2, "{result:?}");
    assert!(result.diagnostics[0].message.contains("review"));
    assert!(
        result
            .source
            .contains(r"\newcommand{\Bound}[2][\Small]{#2+#1}")
    );
    assert_eq!(result.source.matches(r#"@define("Small")"#).count(), 1);
    let mut defs = Definitions::default();
    defs.load(
        result
            .source
            .strip_prefix("@math {\n")
            .unwrap()
            .strip_suffix("}\n")
            .unwrap(),
    )
    .unwrap();
    assert_eq!(defs.expand(r"\Bound{x}").unwrap(), r"x+\varepsilon");
}

#[test]
fn recovery_reports_ambiguous_or_opaque_names_including_dependencies() {
    for marker in [
        r"\ifpdf\def\Helper{x}\fi",
        r"\makeatletter\def\Helper{y}\makeatother",
        r"\def\Helper{y}",
        r"\let\Helper=\omega",
        r"\edef\Helper{x}",
        r"\newcommand{\Helper}{x}",
        r"\renewcommand{\Helper}{x}",
        r"\def\Outer{\def\Helper{x}}",
        r"\begin{equation}\def\Helper{x}\end{equation}",
        r"\catcode \def\Helper{y}",
    ] {
        let src = format!(r"\def\Wanted{{\Helper}} \def\Helper{{x}} {marker}");
        let result = extract_recovered(&src, &["Wanted"]).unwrap();
        assert!(result.source.is_empty(), "{marker}: {result:?}");
        assert!(
            result
                .diagnostics
                .iter()
                .any(|e| e.message.contains("Helper"))
        );
    }
    for marker in [
        r"\ifpdf",
        r"\begingroup",
        r"\makeatletter",
        r"\csname",
        r"\verb",
    ] {
        let result =
            extract_recovered(&format!(r"{marker} \def\Wanted{{x}}"), &["Wanted"]).unwrap();
        assert!(result.source.is_empty(), "{marker}: {result:?}");
    }
    assert!(extract_recovered("", &[]).is_err());
    assert!(extract_recovered(&r"\ifpdf ".repeat(129), &["Wanted"]).is_err());
    assert!(extract_recovered(&r"\def\Same{x}".repeat(4097), &["Same"]).is_err());
}

#[test]
fn recovery_translates_symbol_aliases_and_single_styled_operators() {
    let src = r"\let\lower=\omega
        \let\upper \Delta
        \DeclareMathOperator*{\Mean}{\ensuremath{\mathbb{E}}}
        \DeclareMathOperator{\Link}{\mathrm{Link}}
        \providecommand{\vecx}{\mathbf{x}}
        \renewcommand{\vecy}{\mathbf{y}}";
    let names = ["lower", "upper", "Mean", "Link", "vecx", "vecy"];
    assert!(extract_latex(src).unwrap().source.is_empty());
    let result = extract_recovered(src, &names).unwrap();
    assert_eq!(result.imported, 6, "{result:?}");
    assert!(result.source.contains(r#"@define("lower") { \omega }"#));
    assert!(result.source.contains(r#"@define("upper") { \Delta }"#));
    assert!(result.source.contains(r"\operatorname*{\mathbb{E}}"));
    assert!(result.source.contains(r"\operatorname{\mathrm{Link}}"));
    assert_eq!(
        result
            .diagnostics
            .iter()
            .filter(|e| e.message.contains("earlier definitions"))
            .count(),
        2
    );
}

#[test]
fn recovery_refuses_unsafe_or_incomplete_aliases_and_operators() {
    for src in [
        r"\let\Alias=\read",
        r"\let\Alias=\input{file}",
        r"\let\Alias=\frac",
        r"\let\Alias=\Helper\def\Helper{x}",
        r"\let\Alias=\omega\def\omega{a}",
        r"\let\Alias=\omega@local",
        r"\DeclareMathOperator*{\Alias}{\ensuremath{\mathbb{E}}X}",
        r"\DeclareMathOperator*{\Alias}{\ensuremath{\mathbb{\input{file}}}}",
        r"\providecommand{\Alias}[1][\write{file}]{#1}",
        r"\renewcommand{\Alias}{@include(bad)}",
    ] {
        let report = extract_recovered(src, &["Alias"]).unwrap();
        assert!(report.source.is_empty(), "{src}: {report:?}");
    }
}

#[test]
fn recovery_keeps_forwarded_arguments_and_translates_declared_font_selection() {
    let src = r"\newcommand{\scr}{\mathcal}
        \def\Label{\scr{A}}
        \let\vecstyle=\mathbf
        \def\wide{\widetilde}
        \DeclareMathAlphabet{\Strong}{OML}{cmr}{bx}{it}
        \DeclareMathAlphabet{\Unknown}{OML}{other}{bx}{it}
        \DeclareMathOperator*{\Op}{{arg}}";
    let report = extract_recovered(
        src,
        &["Label", "vecstyle", "wide", "Strong", "Unknown", "Op"],
    )
    .unwrap();
    assert_eq!(report.imported, 6, "{report:?}");
    assert!(report.source.contains(r#"@define("scr") { \mathcal }"#));
    assert!(
        report
            .source
            .contains(r#"@define("Strong", args: 1) { \bm{#1} }"#)
    );
    assert!(report.source.contains(r"\operatorname*{arg}"));
    assert!(!report.source.contains("Unknown"));
    let mut defs = Definitions::default();
    defs.load(
        report
            .source
            .strip_prefix("@math {\n")
            .unwrap()
            .strip_suffix("}\n")
            .unwrap(),
    )
    .unwrap();
    let expr = defs
        .expand(r"\Label+\vecstyle{x}+\wide{y}+\Strong{C}+\Op")
        .unwrap();
    assert_eq!(
        expr,
        r"\mathcal{A}+\mathbf{x}+\widetilde{y}+\bm{C}+\operatorname*{arg}"
    );
    notum_math_syntax::mathml(&expr, 1).unwrap();
}

#[test]
fn recover_only_redundant_math_wrappers() {
    let src = r"\newcommand{\Space}[1]{\ensuremath{#1} \xspace}
        \newcommand{\Nested}[1]{\Space{\mathsf{#1}}}
        \newcommand{\Angle}[1]{\ensuremath \left\langle #1\right\rangle}
        \newcommand{\Extra}{\ensuremath{a}+\xspace}
        \newcommand{\Mid}{\ensuremath{a}\xspace+b}
        \newcommand{\Invalid}{\ensuremath{a}\xspace\input{bad}}";
    let report = extract_recovered(src, &["Nested", "Angle", "Extra", "Mid", "Invalid"]).unwrap();
    assert_eq!(report.imported, 3, "{report:?}");
    assert!(
        report
            .source
            .contains(r#"@define("Space", args: 1) { \ensuremath{#1} }"#)
    );
    assert!(report.source.contains(r#"\left\langle #1\right\rangle"#));
    assert!(!report.source.contains("xspace"));
    let shadowed = format!(r"{src} \def\xspace{{+b}}");
    let report = extract_recovered(&shadowed, &["Space"]).unwrap();
    assert_eq!(report.imported, 2, "{report:?}");
    assert!(report.source.contains(r"\ensuremath{#1} \xspace"));
}

#[test]
fn recovery_checks_both_text_or_math_branches_and_respects_local_meanings() {
    let good = r"\newcommand{\Letter}{\TextOrMath{$\eta $\xspace}{\eta}}
        \newcommand{\With}[1]{\TextOrMath{$\textup{#1}$}{\textup{#1}}}";
    assert_eq!(extract_latex(good).unwrap().imported, 0);
    let result = extract_recovered(good, &["Letter", "With"]).unwrap();
    assert_eq!(result.imported, 2, "{result:?}");
    assert!(result.source.contains(r#"@define("Letter") { \eta }"#));
    assert!(
        result
            .source
            .contains(r#"@define("With", args: 1) { \textup{#1} }"#)
    );
    assert!(!result.source.contains('$'));
    for body in [
        r"\TextOrMath{$x$}{y}",
        r"\TextOrMath{$x$}{x}+\input{file}",
        r"\TextOrMath{\input{file}$x$}{x}",
        r"\TextOrMath{$\input{file}$}{\input{file}}",
        r"\TextOrMath{$@include(file)$}{@include(file)}",
    ] {
        let doc = format!(r"\def\Letter{{{body}}}");
        let result = extract_recovered(&doc, &["Letter"]).unwrap();
        assert!(result.source.is_empty(), "{doc}: {result:?}");
    }
    for local in [r"\def\TextOrMath#1#2{x}", r"\def\xspace{y}"] {
        let report = extract_recovered(&format!("{local} {good}"), &["Letter"]).unwrap();
        assert!(report.source.is_empty(), "{local}: {report:?}");
    }
}

const LIFT: &str = r"\makeatletter
    \newcommand{\Lift}[1]{\mathpalette{\private@lift{#1}}}
    \newcommand{\private@lift}[3]{\raisebox{#1}{$#2#3$}}
    \makeatother";

#[test]
fn recovery_recognises_a_complete_raised_box_with_forwarded_dimensions() {
    let source = format!(
        r"{LIFT}
        \newcommand{{\Stack}}[3]{{#1_{{\Lift{{#3}}{{#2}}}}}}
        \newcommand{{\Shift}}[2][2pt]{{\Lift{{#1}}{{#2}}}}
        \newcommand{{\Bad}}[1]{{\Lift{{x}}{{#1}}}}
        \DeclareMathOperator*{{\Best}}{{arg\,min}}"
    );
    let report = extract_recovered(&source, &["Stack", "Shift", "Best", "Bad"]).unwrap();
    assert_eq!(report.imported, 4, "{report:?}");
    assert!(
        report
            .source
            .contains(r#"@define("Lift", args: 2) { \raisemathbox{#1}{#2} }"#)
    );
    assert!(report.source.contains(r"\operatorname*{arg\,min}"));
    assert!(!report.source.contains("private") && !report.source.contains('$'));
    assert!(!report.source.contains("Bad"));
    let mut defs = Definitions::default();
    defs.load(
        report
            .source
            .strip_prefix("@math {\n")
            .unwrap()
            .strip_suffix("}\n")
            .unwrap(),
    )
    .unwrap();
    let expr = defs.expand(r"\Best \Stack{A}{j}{.5pt}+\Shift{x}").unwrap();
    let mathml = notum_math_syntax::mathml(&expr, 1).unwrap();
    assert!(mathml.contains('\u{2009}'));
    assert_eq!(mathml.matches("voffset=").count(), 2);
}

#[test]
fn raised_box_recovery_rejects_partial_or_redefined_pairs() {
    for source in [
        LIFT.replace("private@lift{", "private@other{"),
        LIFT.replace("#2#3", "#3#2"),
        LIFT.replace(r"\raisebox", r"\input"),
        LIFT.replace(r"\makeatother", ""),
        LIFT.replace(r"\makeatother", r"\input{file}\makeatother"),
        LIFT.replace(r"\makeatletter", ""),
        LIFT.replace(r"\makeatletter", r"\ifdraft\makeatletter"),
        LIFT.replace(r"\makeatletter", r"\makeatletter\def\Other{x}"),
        format!(r"\def\Lift{{x}} {LIFT}"),
        format!(r"{LIFT} \def\Lift{{x}}"),
        format!(r"{LIFT} \makeatletter\def\private@lift{{X}}\makeatother"),
        format!(r"{LIFT} \def\raisebox{{x}}"),
        format!(r"{LIFT} \def\mathpalette{{x}}"),
        format!(r"{LIFT} \def\raisemathbox{{x}}"),
    ] {
        let report = extract_recovered(&source, &["Lift"]).unwrap();
        assert!(report.source.is_empty(), "{source}: {report:?}");
    }
    assert!(
        notum_math_expand::extract_selected(LIFT, true, &["Lift"])
            .unwrap()
            .source
            .is_empty()
    );
}

#[test]
fn review_can_read_ordinary_commands_when_the_changed_character_is_absent() {
    let src = r"\makeatletter\newcommand{\Label}{\mathbf{u}}\makeatother";
    assert!(extract_latex(src).unwrap().source.is_empty());
    let report = extract_recovered(src, &["Label"]).unwrap();
    assert_eq!(report.imported, 1, "{report:?}");
    let altered = src.replace(r"\mathbf{u}", r"\internal@name");
    assert!(
        extract_recovered(&altered, &["Label"])
            .unwrap()
            .source
            .is_empty()
    );
}

#[test]
fn duplicate_equivalence_is_limited_to_verified_single_identifiers() {
    let src = r"\newcommand{\Letter}{\beta}
        \def\Letter{{\beta}}
        \newcommand{\Calligraphic}{\mathcal B}
        \def\Calligraphic{\mathcal{B}}";
    let result = extract_recovered(src, &["Letter", "Calligraphic"]).unwrap();
    assert_eq!(result.imported, 2, "{result:?}");
    assert!(result.source.contains(r#"@define("Letter") { \beta }"#));
    assert!(
        result
            .source
            .contains(r#"@define("Calligraphic") { \mathcal B }"#)
    );
    assert_eq!(
        result
            .diagnostics
            .iter()
            .filter(|d| d.message.contains("same identifier"))
            .count(),
        2
    );
    assert_eq!(extract_latex(src).unwrap().imported, 0);
    for source in [
        r"\newcommand{\Letter}{\beta}\def\Letter{{\gamma}}",
        r"\newcommand{\Letter}{\beta}\def\Letter{{\beta}}\def\beta{x}",
        r"\newcommand{\Letter}{\alpha}\def\Letter{{\alpha}}\def\Letter{x}",
        r"\newcommand{\Letter}{\mathcal A}\def\Letter{\mathcal{B}}",
        r"\newcommand{\Letter}{\times}\def\Letter{{\times}}",
        r"\newcommand{\Letter}{\sin}\def\Letter{{\sin}}",
        r"\newcommand{\Letter}{\Custom}\def\Letter{{\Custom}}\def\Custom{\beta}",
        r"\newcommand{\Letter}{\beta+x}\def\Letter{{\beta+x}}",
        r"\newcommand{\Letter}[1]{\beta}\def\Letter#1{{\beta}}",
        r"\newcommand{\Letter}{\beta}\renewcommand{\Letter}{{\beta}}",
    ] {
        let result = extract_recovered(source, &["Letter"]).unwrap();
        assert!(result.source.is_empty(), "{source}: {result:?}");
    }
}
