use notum_math::{Engine, Result, Style};
use roxmltree::Document;
use std::collections::BTreeSet;

#[test]
fn commutative_diagrams_have_addressable_math_and_vector_geometry() -> Result<()> {
    let mut engine = Engine::new()?;
    for (body, edges) in [
        (
            r#"\begin{tikzcd} A \arrow[r, "f"] \arrow[d, "g"'] & B \arrow[d, "h"] \\ C \arrow[r, "k"'] & D \end{tikzcd}"#,
            4,
        ),
        (
            r"\begin{tikzcd} 0 \rar & K \arrow{r}{\iota} & V \arrow{r}{\pi} & V/K \rar & 0 \end{tikzcd}",
            4,
        ),
        (
            r#"\begin{tikzcd}[row sep=tiny] A \ar[dr, "\phi_{i,j}"] & B \ar[l,mapsto] \\ & D \uar[equal] \end{tikzcd}"#,
            3,
        ),
        (
            r#"\begin{tikzcd} \cdots \arrow[r, "P_{1}"] & A^{2} \arrow[r, "P_{2}"] & A_{2} \arrow[r, "P_{1}"] & A^{2} \arrow[r] & J_{m, -\lambda}\\ \end{tikzcd}"#,
            4,
        ),
        (
            r"\begin{tikzcd}[ampersand replacement=\&] K_0(\mathcal{O}) \arrow{r}{\chi_q} \arrow{d}[swap]{\bar{\pi}} \& \mathcal{E}_l \arrow{d}{\pi} \\ X \arrow{r}{\chi_q^{\sigma}} \& \mathcal{E}_l^{\sigma} \\ \end{tikzcd}.",
            4,
        ),
        (
            r#"\begin{tikzcd} V \arrow[r, "{\begin{scriptsize}\begin{pmatrix} x&y\\-y&x \end{pmatrix}\end{scriptsize}}"] &[10em] W \arrow[r] &[4em] Q \end{tikzcd}"#,
            2,
        ),
        (
            r"\begin{diagram}\node{X}\arrow{e}\arrow{se,b}{h}\node{Y}\arrow{s,t}{k}\\\node{}\node{Z}\end{diagram}",
            3,
        ),
        (
            r#"\text{\begin{tikzcd}[ampersand replacement=\&]X\&Y\&Z \arrow["u",from=1-1,to=1-2] \arrow["v",from=1-2,to=1-3]\end{tikzcd} commute}"#,
            2,
        ),
        (
            r"\begin{tikzcd}X\arrow{rr}{f}\arrow[swap]{dr}{g}&&Y\arrow{dl}{h}\\&Z&\end{tikzcd}",
            3,
        ),
    ] {
        let f = engine.typeset(body, Style::display())?;
        let math = Document::parse(f.mathml())?;
        assert_eq!(
            math.descendants()
                .filter(|n| n.has_attribute("data-from") && n.has_attribute("data-to"))
                .count(),
            edges
        );
        let nodes = math
            .descendants()
            .filter_map(|n| n.attribute("id"))
            .collect::<BTreeSet<_>>();
        let svg = f.standalone_svg();
        let doc = Document::parse(&svg)?;
        assert_eq!(
            nodes,
            doc.descendants()
                .filter_map(|n| n.attribute("data-node"))
                .collect()
        );
        assert!(f.width() > 11.);
        assert!(notum_math::display(engine.font(), f.mathml(), 11.)?.standalone_svg() == svg);
    }
    Ok(())
}

#[test]
fn reject_dangling_edges_and_unsupported_settings() -> Result<()> {
    let mut engine = Engine::new()?;
    for body in [
        r"A \rar",
        r"A \uar & B",
        r"A \rar &",
        r"A \ar[r, bend left] & B",
        r"A \arrow[r] & B \lar",
        r"A \arrow[rr] & B & C",
        r"A \arrow[from=0-1,to=1-2] & B",
        r"A \arrow[from=1-1,to=1-4] & B",
        r"A \arrow[from=1-1,to=1-2,r] & B",
        r#"\ar[r,"foo] & B"#,
        r"A \ar[r] & \missing",
        r"[column sep=-2pt] A",
    ] {
        let source = format!(r"\begin{{tikzcd}} {body} \end{{tikzcd}}");
        assert!(
            engine.typeset(&source, Style::display()).is_err(),
            "{source}"
        );
    }
    Ok(())
}
