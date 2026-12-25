use notum_math_syntax::mathml;
use roxmltree::Document;

#[test]
fn reversed_scripts_keep_source_ids_and_render_in_mathml_order() {
    let xml = mathml("x^2_i", 7).unwrap();
    assert_eq!(
        xml,
        concat!(
            r#"<math xmlns="http://www.w3.org/1998/Math/MathML" id="math-7">"#,
            r#"<msubsup id="math-7-4"><mi id="math-7-1">x</mi>"#,
            r#"<mi id="math-7-3">i</mi><mn id="math-7-2">2</mn></msubsup></math>"#
        )
    );
}

#[test]
fn grouped_limits_and_nested_expressions_keep_their_structure() {
    let xml = mathml(
        r"\sum_{i=1}^n \frac{\sqrt{x_i}}{\beta} < \int_0^T q(t) dt",
        3,
    )
    .unwrap();
    let math = Document::parse(&xml).unwrap();
    let root = math.root_element();
    assert_eq!(
        root.tag_name().namespace(),
        Some("http://www.w3.org/1998/Math/MathML")
    );
    let mut parts = root.children().filter(|n| n.is_element());
    let sum = parts.next().unwrap();
    assert!(sum.has_tag_name("munderover"));
    assert_eq!(sum.first_element_child().unwrap().text(), Some("∑"));
    assert_eq!(sum.last_element_child().unwrap().text(), Some("n"));
    let frac = parts.next().unwrap();
    assert!(frac.has_tag_name("mfrac"));
    let numerator = frac.first_element_child().unwrap();
    assert!(numerator.descendants().any(|n| n.has_tag_name("msqrt")));
    assert!(numerator.descendants().any(|n| n.has_tag_name("msub")));
    assert_eq!(
        frac.last_element_child()
            .unwrap()
            .first_element_child()
            .unwrap()
            .text(),
        Some("β")
    );
    assert_eq!(parts.next().unwrap().text(), Some("<"));
    let integral = parts.next().unwrap();
    assert!(integral.has_tag_name("msubsup"));
    assert_eq!(integral.first_element_child().unwrap().text(), Some("∫"));
}

#[test]
fn invalid_expressions_fail_before_rendering() {
    for (body, message) in [
        ("", "expected a nonempty maths expression"),
        ("x_i_j", "duplicate _ script"),
        ("x^2^3", "duplicate ^ script"),
        (
            r"\frac{x}",
            "expected a braced maths argument or single token",
        ),
        (r"\sqrt{1", "missing closing brace in equation"),
        ("x}", "unexpected closing brace in equation"),
        ("x^", "expected a maths argument"),
        (r"\input{file}", r"unsupported maths command \input"),
        ("α & β", "unexpected & in equation"),
    ] {
        assert_eq!(mathml(body, 1).unwrap_err(), message, "{body:?}");
    }
}

#[test]
fn recursion_budget_covers_groups_scripts_and_commands() {
    for (opening, limit) in [("{", 64), ("x_{", 32), (r"\sqrt{", 32)] {
        let nested = |count| format!("{}a{}", opening.repeat(count), "}".repeat(count));
        assert!(mathml(&nested(limit), 1).is_ok(), "{opening}");
        for count in [limit + 1, 10_000] {
            assert_eq!(
                mathml(&nested(count), 1).unwrap_err(),
                "equation nested too deeply"
            );
        }
    }
}

#[test]
fn inline_ids_are_escaped_by_validation_and_distinct_from_displays() {
    let xml = notum_math_syntax::inline_mathml("x_i", "math-inline-5").unwrap();
    assert!(xml.contains(r#"id="math-inline-5-1""#));
    assert!(xml.contains(r#"display="inline""#));
    assert!(notum_math_syntax::inline_mathml("x", "<&").is_err());
}

#[test]
fn matrices_and_aligned_systems_have_rows_cells_and_fences() {
    for env in ["pmatrix", "bmatrix", "matrix", "aligned"] {
        let xml = mathml(
            &format!(r"\begin{{{env}}} a & b \\ c & \sqrt{{d}} \end{{{env}}}"),
            9,
        )
        .unwrap();
        let tree = Document::parse(&xml).unwrap();
        let count = |name: &str| tree.descendants().filter(|n| n.has_tag_name(name)).count();
        assert_eq!(count("mtable"), 1);
        assert_eq!(count("mtr"), 2);
        assert_eq!(count("mtd"), 4);
        assert_eq!(
            xml.matches("fence=").count(),
            if matches!(env, "pmatrix" | "bmatrix") {
                2
            } else {
                0
            }
        );
        assert_eq!(xml.contains("right left"), env == "aligned");
    }
    for source in [
        r"\begin{array} x \end{array}",
        r"\begin{matrix}a & b \\ c \end{matrix}",
        r"\begin{matrix}a & \end{matrix}",
        r"\begin{matrix}a & b \end{aligned}",
        r"\begin{matrix}a & b",
    ] {
        assert!(mathml(source, 1).is_err(), "{source}");
    }
}

#[test]
fn xml_characters_are_escaped_once_at_export() {
    let tree = notum_math_syntax::display_tree(r"x<y>z\&\text{< &lt; \& >}", 1).unwrap();
    let doc = Document::parse(tree.mathml()).unwrap();
    let text: String = doc
        .descendants()
        .filter(|n| n.is_text())
        .filter_map(|n| n.text())
        .collect();
    assert_eq!(text, "x<y>z&< &lt; & >");
}
