use notum_math_syntax::{is_builtin, mapped, mathml};

#[test]
fn paired_arguments_and_derivatives_build_the_same_trees_as_primitives() {
    for (short, primitive) in [
        (r"\norm{x_1}", r"\left\lVert{x_1}\right\rVert"),
        (r"\abs{x}", r"\left\lvert{x}\right\rvert"),
        (r"\diff{x}", r"{\,\mathrm{d}}{x}"),
        (r"\dv ux", r"\frac{\mathrm{d}u}{\mathrm{d}x}"),
        (r"\pdv{f}{t}", r"\frac{\partial{f}}{\partial{t}}"),
        (r"\Tilde{A}+\Vec v", r"\tilde{A}+\vec v"),
        (r"\rank+\sgn", r"\operatorname{rank}+\operatorname{sgn}"),
        (r"\eps+\veps", r"\epsilon+\varepsilon"),
    ] {
        assert_eq!(
            mathml(short, 4).unwrap(),
            mathml(primitive, 4).unwrap(),
            "{short}"
        );
    }
}

#[test]
fn automatic_parens_keep_invisible_sides() {
    let xml = mathml(r"\paren[auto]\{.{x+y}", 4).unwrap();
    assert_eq!(xml.matches("fence=\"true\"").count(), 1);
    assert!(xml.contains(">{</mo>"));
    assert!(mathml(r"\paren[auto]{x}", 4).is_err());
}

#[test]
fn nested_quantities_and_limits_keep_source_spans() {
    let src = r"\argmin_{x}\qty[(1+x)+\qty(\sqrt[3]{x})]";
    let (xml, ranges) = mapped(src, 1).unwrap();
    assert!(xml.contains("<munder"));
    assert_eq!(xml.matches("stretchy=\"true\"").count(), 6);
    assert!(
        ranges
            .iter()
            .any(|(_, r)| &src[r.clone()] == r"\qty(\sqrt[3]{x})")
    );
    assert!(
        ranges
            .iter()
            .any(|(_, r)| &src[r.clone()] == r"\argmin_{x}")
    );
    for name in ["argmin", "norm", "Vec", "Tr"] {
        assert!(!is_builtin(name));
    }
}

#[test]
fn malformed_conventional_notation_fails_closed() {
    for src in [
        r"\qty[x)",
        r"\qty[]",
        r"\qty((x)",
        r"\qty[x",
        r"\dv{x}",
        r"\norm",
        r"\norm[]",
        r"\norm[x]",
        r"\abs[x]",
        r"\inner{x}",
        r"\unknown{x}",
    ] {
        assert!(mathml(src, 1).is_err(), "{src}");
    }
    let deep = format!(r"\qty{}x{}", "(".repeat(200), ")".repeat(200));
    assert!(mathml(&deep, 1).is_err());
}

#[test]
fn explicit_breaks_tags_and_array_repeats() {
    let xml = mathml(r"\tsum\nolimits_{k=0}^n x_k\\ y\text{}\tag{$\star$}", 1).unwrap();
    assert_eq!(xml.matches("<mtr").count(), 2);
    assert!(xml.contains("data-tag=\"⋆\""));
    assert!(xml.contains("<msubsup"));
    assert!(mathml(r"x\\", 1).unwrap() == mathml("x", 1).unwrap());
    assert!(notum_math_syntax::inline_mathml(r"x\\y", "2").is_err());
    assert_eq!(
        mathml(r"\begin{array}{*{2}{lr}*{1}c}a&b&c&d&e\end{array}", 1).unwrap(),
        mathml(r"\begin{array}{lrlrc}a&b&c&d&e\end{array}", 1).unwrap()
    );
    for bad in [
        r"\begin{array}{*{0}c}x\end{array}",
        r"\begin{array}{*{99999999}l}x\end{array}",
        r"\begin{array}{*{2}{*{1}r}}x\end{array}",
        r"x\\\\y",
        r"x\tag{$\input$}",
    ] {
        assert!(mathml(bad, 1).is_err(), "{bad}");
    }
}
