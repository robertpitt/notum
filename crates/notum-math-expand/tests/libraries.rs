use notum_math_expand::Definitions;

#[test]
fn all_library_names_are_scoped_and_parseable() {
    let mut d = Definitions::default();
    d.push_scope();
    d.load(r#"@use("algebra") @use("calculus") @use("probability") @use("statistics")"#)
        .unwrap();
    for expr in [
        r"\E[X] + \Prob(A\given B)",
        r"\Var(X) + \Cov(X,Y) + \Corr(X,Y) + \mean{x}",
        r"\R+\C+\Z+\N+\Q+\inner{a}{b}+\norm{v}+\abs{x}+\Tr(A)",
        r"\deriv{x}{t} + \pderiv{f}{x} + \int x\dd x",
    ] {
        let expanded = d.expand(expr).unwrap();
        notum_math_syntax::mathml(&expanded, 1).unwrap_or_else(|e| panic!("{expanded} {e}"));
    }
    d.pop_scope();
    assert!(d.is_empty());
}

#[test]
fn failed_import_rolls_back_earlier_entries_and_keeps_prior_scope() {
    let mut d = Definitions::default();
    d.define("Z", 0, "z").unwrap();
    let bad = r#"@use("probability") @use("algebra")"#;
    let e = d.load(bad).unwrap_err();
    assert_eq!(e.offset, bad.rfind("@use").unwrap());
    assert!(e.message.contains("duplicate"));
    assert_eq!(d.expand(r"\E+\R+\Z").unwrap(), r"\E+\R+z");
    assert!(d.load(r#"@use("../notation")"#).is_err());
}

#[test]
fn vectors_sets_and_optimization_share_a_scope() {
    let mut defs = Definitions::default();
    defs.load(r#"@use("vectors") @use("sets") @use("optimization")"#)
        .unwrap();
    for src in [
        r"\transpose{\bx}\matr{A}\by+\inprod{\bz}{\vect{x}}",
        r"\bu+\bv+\bw",
        r"\card{\powerset{S}}=2^{\card{S}}, S=\setof{i}{i>0}",
        r"\prox_{f}(\bx) = \argmin_{\by \in \dom f}\norm{\bx-\by}^2+f(\by)",
        r"\epi f \subseteq \conv S \subseteq \aff S",
    ] {
        let expanded = defs.expand(src).unwrap();
        notum_math_syntax::mathml(&expanded, 1).unwrap_or_else(|e| panic!("{expanded}: {e}"));
    }
}

#[test]
fn conventional_names_can_still_have_an_authored_meaning() {
    let mut defs = Definitions::default();
    defs.define("norm", 1, r"\nu(#1)").unwrap();
    defs.define("Tr", 0, r"\tau").unwrap();
    assert_eq!(defs.expand(r"\norm{\Tr}").unwrap().trim(), r"\nu(\tau)");
}

#[test]
fn document_defaults_yield_to_local_notation() {
    let mut defs = Definitions::notum();
    assert_eq!(
        defs.expand(r"\R+\bx+\cF+\bbN").unwrap(),
        r"\mathbb{R}+\bm{x}+\mathcal{F}+\mathbb{N}"
    );
    defs.define("R", 0, "r").unwrap();
    defs.push_scope();
    defs.load(r#"@use("algebra")"#).unwrap();
    assert_eq!(defs.expand(r"\R").unwrap(), r"\mathbb{R}");
    defs.pop_scope();
    assert_eq!(defs.expand(r"\R+\unknown").unwrap(), r"r+\unknown");
    assert_eq!(Definitions::default().expand(r"\R+\bx").unwrap(), r"\R+\bx");
}
