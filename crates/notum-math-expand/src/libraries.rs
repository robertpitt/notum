//! Library names are fixed, local identifiers. No network or file access.
pub(super) type Entry = (&'static str, usize, &'static str);

pub(super) fn entries(name: &str) -> Option<&'static [Entry]> {
    Some(match name {
        "probability" => &[
            ("E", 0, r"\mathbb{E}"),
            ("Prob", 0, r"\mathbb{P}"),
            ("given", 0, r"\,\mid\,"),
        ],
        "statistics" => &[
            ("Var", 0, r"\operatorname{Var}"),
            ("Cov", 0, r"\operatorname{Cov}"),
            ("Corr", 0, r"\operatorname{Corr}"),
            ("mean", 1, r"\overline{#1}"),
        ],
        "algebra" => &[
            ("R", 0, r"\mathbb{R}"),
            ("C", 0, r"\mathbb{C}"),
            ("N", 0, r"\mathbb{N}"),
            ("Z", 0, r"\mathbb{Z}"),
            ("Q", 0, r"\mathbb{Q}"),
            ("norm", 1, r"\left\lVert #1 \right\rVert"),
            ("abs", 1, r"\left\lvert #1 \right\rvert"),
            ("Tr", 0, r"\operatorname{Tr}"),
            ("inner", 2, r"\left\langle #1,#2 \right\rangle"),
        ],
        "calculus" => &[
            ("dd", 0, r"\,\mathrm{d}"),
            ("deriv", 2, r"\frac{\mathrm{d}#1}{\mathrm{d}#2}"),
            ("pderiv", 2, r"\frac{\partial #1}{\partial #2}"),
        ],
        "vectors" => &[
            ("bu", 0, r"\bm{u}"),
            ("bv", 0, r"\bm{v}"),
            ("bw", 0, r"\bm{w}"),
            ("bx", 0, r"\bm{x}"),
            ("by", 0, r"\bm{y}"),
            ("bz", 0, r"\bm{z}"),
            ("vect", 1, r"\bm{#1}"),
            ("matr", 1, r"\mathbf{#1}"),
            ("transpose", 1, r"{#1}^{\top}"),
        ],
        "sets" => &[
            ("powerset", 1, r"\mathcal{P}\left(#1\right)"),
            ("card", 1, r"\left\lvert #1\right\rvert"),
            ("setof", 2, r"\left\{#1\,\middle|\,#2\right\}"),
        ],
        "optimization" => &[
            ("prox", 0, r"\operatorname{prox}"),
            ("dom", 0, r"\operatorname{dom}"),
            ("epi", 0, r"\operatorname{epi}"),
            ("conv", 0, r"\operatorname{conv}"),
            ("aff", 0, r"\operatorname{aff}"),
        ],
        _ => return None,
    })
}
