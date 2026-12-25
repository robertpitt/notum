use notum_math_syntax::mathml;

#[test]
fn primes_variants_and_accent_scope() {
    let body = mathml(r"\hat{x}'_i = \mathcal{A}\vec{v} + \mathbb{R} \; y''", 1).unwrap();
    let tree = roxmltree::Document::parse(&body).unwrap();
    let sub = tree
        .descendants()
        .find(|n| n.has_tag_name("msubsup"))
        .unwrap();
    let nodes: Vec<_> = sub.children().filter(|n| n.is_element()).collect();
    assert_eq!(nodes[0].attribute("accent"), Some("true"));
    assert_eq!(nodes[1].text(), Some("i"));
    assert_eq!(nodes[2].text(), Some("′"));
    assert!(body.contains("′′"));
    assert!(body.contains(r#"mathvariant="script">A"#));
    assert!(body.contains(r#"mathvariant="double-struck">R"#));
}

#[test]
fn invalid_array_and_unfinished_accent_are_located() {
    for source in [
        r"\begin{array}{ll}x&y&z\end{array}",
        r"\begin{array}{p}x\end{array}",
        r"\begin{gather}x&y\end{gather}",
        r"\hat",
        r"\mathbf{}",
        r"\mathcal{\input}",
        r"\vec{}",
        r"\left\langle x",
        r"\left\input x \right.",
        r"x^2'",
    ] {
        assert!(mathml(source, 1).is_err(), "{source}");
    }
}
