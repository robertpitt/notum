//! M35 bounded grammar extensions. Compare the typed tree and serialised
//! forms to keep SVG, HTML and the editor consistent.
use notum_math_syntax::{Element, Kind, display_tree, inline_mathml, is_builtin, mathml};

fn walk<'a>(e: &'a Element, elements: &mut Vec<&'a Element>) {
    elements.push(e);
    for child in &e.children {
        walk(child, elements)
    }
}
fn check(src: &str, assertion: impl FnOnce(&[&Element])) {
    let tree = display_tree(src, 3).unwrap_or_else(|e| panic!("{src}: {e}"));
    let xml = roxmltree::Document::parse(tree.mathml()).unwrap();
    let mut nodes = vec![];
    walk(tree.root(), &mut nodes);
    let mut ids = std::collections::HashSet::new();
    let elems: Vec<_> = xml.descendants().filter(|n| n.is_element()).collect();
    assert_eq!(elems.len(), nodes.len());
    for (node, elem) in nodes.iter().zip(elems) {
        assert!(ids.insert(&node.id));
        assert_eq!(elem.attribute("id"), Some(node.id.as_str()));
        assert!(elem.has_tag_name(node.kind.name()));
        assert_eq!(elem.text(), node.text());
        for (k, v) in &node.attributes {
            assert_eq!(elem.attribute(k.as_str()), Some(v.as_str()));
        }
    }
    assertion(&nodes)
}

#[test]
fn rules_spacing_and_trailing_cells() {
    check(
        r"\begin{array}{l|r} \text{Wait} & 2 \cr \hline x \\[4pt] y&3 \end{array}",
        |nodes| {
            let table = nodes[1];
            assert_eq!(table.kind, Kind::Table);
            assert_eq!(table.attribute("rowspacing"), Some("0em 4pt"));
            assert_eq!(table.attribute("rowlines"), Some("solid none"));
            assert_eq!(table.attribute("columnlines"), Some("solid"));
            assert_eq!(table.children.len(), 3);
            for row in &table.children {
                assert_eq!(row.children.len(), 2);
            }
            assert_eq!(
                table.children[1].children[1].children[0].children[0].kind,
                Kind::Space
            );
        },
    );
    check(
        r"\begin{dcases}\frac{1}{2}& x>0 \\ 1 & x<0\end{dcases}",
        |nodes| {
            let table = nodes.iter().find(|n| n.kind == Kind::Table).unwrap();
            assert_eq!(table.attribute("rowspacing"), Some("0.24em"));
            assert_eq!(table.attribute("displaystyle"), Some("true"));
        },
    );
    check(
        r"\begin{alignedat}{2} x &= 3 & y &= 4 \\[.25em] z &= 7 \end{alignedat}",
        |nodes| {
            assert_eq!(nodes[1].attribute("columnspacing"), Some("0em 0em 0em"));
            assert_eq!(nodes[1].attribute("rowspacing"), Some("0.25em"));
            assert_eq!(
                nodes[1].attribute("columnalign"),
                Some("right left right left")
            );
            assert_eq!(nodes[1].children[1].children.len(), 4);
        },
    );
}

#[test]
fn mixed_text_and_symbols() {
    check(
        r"\text{a \textbf{rush} \textit{ticket}\, $x∈Ω$} \text{A\textendash B}",
        |nodes| {
            assert!(nodes.iter().any(|n|n.text()==Some("rush")&&n.attribute("mathvariant")==Some("bold")));
            assert!(nodes.iter().any(
                |n| n.text() == Some("ticket") && n.attribute("mathvariant") == Some("italic")
            ));
            assert!(
                nodes
                    .iter()
                    .any(|n| n.text() == Some("∈") && n.kind == Kind::Operator)
            );
            assert!(nodes.iter().any(|n| n.text() == Some("A–B")));
        },
    );
    check(
        r"\uptau \not= \mathbfcal{F} \not\in \left\llbracket n \right\rrbracket",
        |nodes| {
            assert_eq!(nodes[1].attribute("mathvariant"), Some("normal"));
            assert_eq!(nodes[2].text(), Some("≠"));
            assert_eq!(nodes[3].attribute("mathvariant"), Some("bold-script"));
            assert_eq!(nodes[4].text(), Some("∉"));
            assert!(nodes.iter().any(|n| n.text() == Some("⟧")));
        },
    );
    check(r"\hspace*{1in} x\hspace{9mu}y", |nodes| {
        assert_eq!(nodes[1].attribute("width"), Some("72pt"));
        assert_eq!(nodes[3].attribute("width"), Some("0.5em"));
    });
}

#[test]
fn side_scripts_and_suppression() {
    check(r"\sideset{^a_b}{_c^d}\sum x_i\nonumber", |nodes| {
        assert_eq!(nodes[0].attribute("data-unnumbered"), Some("true"));
        assert_eq!(nodes[1].kind, Kind::SubSup);
        assert_eq!(nodes[2].kind, Kind::MultiScripts);
        assert_eq!(nodes[2].children[2].text(), Some("b"));
        assert_eq!(nodes[2].children[3].text(), Some("a"));
        assert_eq!(nodes[1].children[1].text(), Some("c"));
        assert_eq!(nodes[1].children[2].text(), Some("d"));
    });
    check(r"\sideset{}{'}\sum_{i=1}^n x_i", |nodes| {
        assert_eq!(nodes[1].kind, Kind::UnderOver);
        assert_eq!(nodes[2].kind, Kind::Superscript);
        assert_eq!(nodes[2].children[1].text(), Some("′"));
    });
    assert!(inline_mathml(r"x\notag", "4").is_err());
    for word in [
        "sideset", "hline", "not", "digamma", "uptau", "pmb", "nonumber",
    ] {
        assert!(is_builtin(word));
    }
}
#[test]
fn malformed_extensions_fail_closed() {
    for src in [
        r"\begin{array}{cc}x&y&z\end{array}",
        r"\begin{alignedat}{0}x\end{alignedat}",
        r"\begin{matrix}a\\[0.5em]\end{matrix}",
        r"\begin{matrix}a\\\hline\end{matrix}",
        r"\begin{matrix}a\\[2invalid]b\end{matrix}",
        r"\sideset{^a^b}{}\sum",
        r"\text{A\textbf{\input{f}}}",
        r"\hspace{-1000mm}",
        r"\hspace{Infinitypt}",
        r"\not\input",
        r"x\notag\tag{B}",
        r"\R",
    ] {
        assert!(mathml(src, 1).is_err(), "{src}");
    }
    let nested = format!("{}x{}", r"\textbf{".repeat(100), "}".repeat(100));
    assert!(mathml(&nested, 1).is_err());
    let padded = format!(r"\begin{{array}}{{{}}}x\end{{array}}", "c".repeat(1200));
    assert!(mathml(&padded, 1).is_err());
}
