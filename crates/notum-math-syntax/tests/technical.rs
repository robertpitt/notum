use notum_math_syntax::{inline_mathml, mathml};
use roxmltree::Document;

#[test]
fn functions_relations_and_greek_keep_semantic_tokens() {
    let xml = mathml(
        r"\sin^2 \theta + \cos^2 \theta = 1 \Rightarrow \Gamma \neq \gamma",
        12,
    )
    .unwrap();
    let tree = Document::parse(&xml).unwrap();
    let root = tree.root_element();
    let op = root.first_element_child().unwrap();
    assert!(op.has_tag_name("msup"));
    let name = op.first_element_child().unwrap();
    assert!(name.has_tag_name("mo"));
    assert_eq!(name.text(), Some("sin"));
    assert_eq!(name.attribute("form"), Some("prefix"));
    assert_eq!(
        root.descendants()
            .filter(|n| n.has_tag_name("mi") && n.text() == Some("θ"))
            .count(),
        2
    );
    let upper = root
        .descendants()
        .find(|n| n.is_element() && n.text() == Some("Γ"))
        .unwrap();
    assert_eq!(upper.attribute("mathvariant"), Some("normal"));
    for value in ["≠", "⇒"] {
        assert!(
            root.descendants()
                .any(|n| n.has_tag_name("mo") && n.text() == Some(value))
        );
    }
}

#[test]
fn text_keeps_spaces_and_cannot_inject_markup_or_split_a_cell() {
    let xml = mathml(
        r"\begin{cases} 1 & \text{A & B < 2} \\ 0 & \text{all   other cases} \end{cases}",
        1,
    )
    .unwrap();
    let tree = Document::parse(&xml).unwrap();
    assert_eq!(
        tree.descendants().filter(|n| n.has_tag_name("mtd")).count(),
        4
    );
    assert_eq!(
        tree.descendants()
            .filter(|n| n.has_tag_name("mtext"))
            .filter_map(|n| n.text())
            .collect::<Vec<_>>(),
        ["A & B < 2", "all other cases"]
    );
    let xml = inline_mathml(r"\operatorname{rank}(M) \geq 1 \text{ <script> }", "7").unwrap();
    let tree = Document::parse(&xml).unwrap();
    assert!(
        tree.descendants()
            .any(|n| n.has_tag_name("mo") && n.text() == Some("rank"))
    );
    assert!(!tree.descendants().any(|n| n.has_tag_name("script")));
    assert!(xml.contains("&lt;script&gt;"));
    for bad in [
        r"\text",
        r"\text{}",
        r"\operatorname{   }",
        r"\text{a\input{b}}",
        r"\text{unclosed",
        r"\text{a {b} c}",
        r"\text{x$y}",
        "\\text{a\0b}",
        r"\sine",
    ] {
        assert!(mathml(bad, 1).is_err(), "accepted {bad:?}");
    }
}

#[test]
fn arrow_commands_inside_fences_do_not_end_the_group() {
    let xml = mathml(r"\left(x\rightarrow y\leftrightarrow z\right)", 3).unwrap();
    let tree = Document::parse(&xml).unwrap();
    let ops = tree
        .descendants()
        .filter(|n| n.has_tag_name("mo"))
        .filter_map(|n| n.text())
        .collect::<Vec<_>>();
    assert_eq!(ops, ["(", "→", "↔", ")"]);
}
