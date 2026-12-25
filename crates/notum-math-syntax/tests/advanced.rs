use notum_math_syntax::mathml;
use roxmltree::Document;

#[test]
fn cases_determinants_and_binomials_keep_their_delimiters() {
    let xml = mathml(
        r"\begin{cases} \binom{n}{k} & k \le n \\ 0 & k > n \end{cases}",
        1,
    )
    .unwrap();
    let tree = Document::parse(&xml).unwrap();
    let root = tree.root_element();
    let braces = root
        .descendants()
        .filter(|e| e.attribute("fence") == Some("true"))
        .map(|e| e.text().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(braces, ["{", "(", ")"]);
    assert_eq!(
        root.descendants()
            .find(|n| n.has_tag_name("mtable"))
            .unwrap()
            .attribute("columnalign"),
        Some("left")
    );
    assert_eq!(
        root.descendants()
            .find(|n| n.has_tag_name("mfrac"))
            .unwrap()
            .attribute("linethickness"),
        Some("0")
    );
    let xml = mathml(r"\begin{vmatrix}a & b \\ c & d\end{vmatrix}", 1).unwrap();
    assert_eq!(xml.matches(">|</mo>").count(), 2);
}

#[test]
fn limit_operators_scripts_and_roman_differentials_have_distinct_roles() {
    let xml = mathml(
        r"\lim_{n\to\infty}\left(1+\frac{1}{n}\right)^n=\max_i x_i+\min_j x_j+\sum^n y_i",
        1,
    )
    .unwrap();
    let tree = Document::parse(&xml).unwrap();
    let op = tree
        .descendants()
        .filter(|n| n.has_tag_name("munder"))
        .map(|n| n.first_element_child().unwrap().text().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(op, ["lim", "max", "min"]);
    assert!(tree.descendants().any(|n| n.has_tag_name("mover")));
    assert!(xml.contains(">→</mo>") && xml.contains(">∞</mo>"));
    let xml = mathml(r"\int_{-\infty}^\infty e^{-x^2}\,\mathrm{d}x", 1).unwrap();
    assert!(xml.contains(r#"mathvariant="normal">d</mi>"#));
    assert!(xml.contains("<mspace "));
}

#[test]
fn malformed_delimiters_and_matrices_fail_with_a_diagnostic() {
    for (body, expected) in [
        (r"\left(1", "right"),
        (r"\left(1\right", "delimiter"),
        (r"\left!x\right!", "delimiter"),
        (r"\begin{cases}a & b & c\end{cases}", "two columns"),
        (r"\binom{n}", "braced"),
        (r"\mathrm{bad&name}", "roman"),
        (r"\limiting_{n}", "unsupported"),
    ] {
        let error = mathml(body, 2).unwrap_err();
        assert!(error.contains(expected), "{body} gave {error}");
    }
    assert!(
        mathml(
            &format!("{}x{}", r"\left(".repeat(500), r"\right)".repeat(500)),
            2
        )
        .unwrap_err()
        .contains("deeply")
    );
}
