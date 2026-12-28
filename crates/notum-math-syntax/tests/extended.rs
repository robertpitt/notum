use notum_math_syntax::{inline_mathml, is_builtin, mapped, mathml};
use roxmltree::Document;

fn tree(body: &str, check: impl FnOnce(Document<'_>)) {
    let result = mathml(body, 13).unwrap();
    let tree = Document::parse(&result).unwrap();
    let mut ids = std::collections::BTreeSet::new();
    for n in tree.descendants().filter(|n| n.is_element()) {
        assert!(ids.insert(n.attribute("id").unwrap()));
    }
    check(tree);
}

#[test]
fn register_and_map_nested_expressions() {
    for cmd in [
        "mathbf",
        "lVert",
        "Gamma",
        "textstyle",
        "coprod",
        "overset",
        "tag",
    ] {
        assert!(is_builtin(cmd));
    }
    for arbitrary in ["bx", "E", "R", "write", "input"] {
        assert!(!is_builtin(arbitrary));
    }
    let body = r"θ+\frac{x_i}{3}";
    let (xml, spans) = mapped(body, 13).unwrap();
    assert_eq!(xml, mathml(body, 13).unwrap());
    let tree = Document::parse(&xml).unwrap();
    let mut ids = std::collections::BTreeSet::new();
    for (serial, span) in spans {
        assert!(ids.insert(serial));
        let id = if serial == 0 {
            String::from("math-13")
        } else {
            format!("math-13-{serial}")
        };
        let n = tree
            .descendants()
            .find(|n| n.attribute("id") == Some(id.as_str()))
            .unwrap();
        let part = &body[span];
        match n.tag_name().name() {
            "math" => assert_eq!(part, body),
            "mfrac" => assert_eq!(part, r"\frac{x_i}{3}"),
            "msub" => assert_eq!(part, "x_i"),
            "mi" => assert_eq!(n.text(), Some(part)),
            _ => {}
        }
    }
    assert!(ids.len() >= 9);
}

#[test]
fn styles_fractions_roots_and_new_limits() {
    tree(
        r"\dfrac12+\frac{x}y+{\scriptstyle x^2}+{n\choose k}+\sqrt[3]{y}+\int\limits_a^b+\sum\nolimits_i+\bigotimes_{a=1}^n",
        |d| {
            assert_eq!(
                d.descendants().filter(|n| n.has_tag_name("mfrac")).count(),
                3
            );
            let root = d.descendants().find(|n| n.has_tag_name("mroot")).unwrap();
            let values: Vec<_> = root
                .descendants()
                .filter(|n| n.is_text())
                .map(|n| n.text().unwrap())
                .collect();
            assert_eq!(values, ["y", "3"]);
            assert_eq!(
                d.descendants()
                    .filter(|n| n.has_tag_name("munderover"))
                    .count(),
                2
            );
            assert!(d.descendants().any(|n| n.has_tag_name("msub")));
            assert!(
                d.descendants()
                    .any(|n| n.attribute("scriptlevel") == Some("1"))
            );
        },
    );
}

#[test]
fn stack_order_accents_and_prescripts() {
    tree(
        r"\overset{a}{b}+\underset{j}{=}\boxed{\underbrace{xy}_{k}}+\prescript{14}{6}{C} + {}_1F_1 + u'^{2} + \xrightarrow[b]{a}",
        |d| {
            let over = d.descendants().find(|n| n.has_tag_name("mover")).unwrap();
            let chars: Vec<_> = over
                .descendants()
                .filter(|n| n.is_text())
                .filter_map(|n| n.text())
                .collect();
            assert_eq!(chars, ["b", "a"]);
            for tag in [
                "munder",
                "menclose",
                "msub",
                "mmultiscripts",
                "munderover",
                "mprescripts",
            ] {
                assert!(d.descendants().any(|n| n.has_tag_name(tag)), "{tag}");
            }
        },
    );
}

#[test]
fn annotated_arrays_stacks_and_nested_text() {
    tree(r"\begin{array}{c|}x\end{array}", |d| {
        assert!(
            d.descendants()
                .any(|n| n.attribute("data-frame") == Some("0 1 0 0"))
        );
    });
    tree(
        r"\begin{array}{r|ll}x&y&\textbf{A \& B}\\z&\text{if $x_1>0$}&\substack{i\\j}\end{array}",
        |d| {
            assert!(
                d.descendants()
                    .any(|n| n.attribute("columnlines") == Some("solid none"))
            );
            assert!(d.descendants().any(|n| n.has_tag_name("mtext")
                && n.attribute("mathvariant") == Some("bold")
                && n.text() == Some("A & B")));
            assert!(d.descendants().any(|n| n.has_tag_name("msub")));
        },
    );
    tree(
        r"\begin{dcases} \mathbf{F_i} & \\ \boldsymbol{\hat{x}} \end{dcases}",
        |d| {
            assert_eq!(d.descendants().filter(|n| n.has_tag_name("mtd")).count(), 4);
        },
    );
}

#[test]
fn tag_escaping_and_syntax_boundaries() {
    tree(r#"x\tag*{A "&" < B}"#, |d| {
        assert_eq!(d.root_element().attribute("data-tag"), Some(r#"A "&" < B"#));
        assert_eq!(d.root_element().attribute("data-tag-star"), Some("true"));
    });
    assert!(inline_mathml(r"x\tag{T}", "5").is_err());
    for body in [
        r"x\tag{1}\tag{2}",
        r"\tag{A}",
        r"x\tag{\input}",
        r"\sqrt[3{x}",
        r"\overset{a}",
        r"\hspace{NaNem}",
        r"z\limits_a",
        r"\text{bad $x}",
        r"{x\over y\over z}",
        r"\begin{array}{c|||}x\end{array}",
        r"\begin{array}{cc}\multicolumn{3}{c}{x}\end{array}",
        r"\begin{array}{|cc|}\multicolumn{2}{c}{x}\end{array}",
        r"\begin{array}{cc}\hline\hline\hline x\end{array}",
        r"\rule[-3pt]{0pt}{2pt}",
    ] {
        assert!(mathml(body, 1).is_err(), "{body}");
    }
    for word in [r"\displaystyle ", r"\sqrt ", r"\frac12 ", r"\mathbf "] {
        let result = mathml(&(word.repeat(120) + "x"), 1);
        if word == r"\frac12 " {
            assert!(result.is_ok());
        } else {
            assert!(result.is_err());
        }
    }
}

#[test]
fn multiline_hints_leave_the_presentation_grid_unchanged() {
    use notum_math_syntax::{MathEnvironment, display_tree};
    let gathered = display_tree(r"\begin{gather}u=v \\ v=w\end{gather}", 1).unwrap();
    assert_eq!(
        gathered.root().children[0].environment,
        Some(MathEnvironment::Gathered)
    );
    for name in ["multline", "multline*", "multlined"] {
        let source = format!(r"\begin{{{name}}}u=v \\ v=w\end{{{name}}}");
        let parsed = display_tree(&source, 1).unwrap();
        assert_eq!(parsed.mathml(), gathered.mathml());
        assert_eq!(
            parsed.root().children[0].environment,
            Some(MathEnvironment::Multlined)
        );
        assert!(display_tree(&source.replace("u=v", "u&=v"), 1).is_err());
    }
}
