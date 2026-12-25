//! E06 regression corpus reconstructed from the original expressions, using
//! the same 18 pt Latin Modern Math settings independently of article styles.
use super::{Formula, display};
use notum_parser::parse_spanned;
use roxmltree::Document;
use std::{collections::BTreeSet, path::Path};

fn matrix(size: usize) -> String {
    let rows = (1..=size)
        .map(|i| {
            (1..=size)
                .map(|j| format!("a_{{{i}{j}}}"))
                .collect::<Vec<_>>()
                .join("&")
        })
        .collect::<Vec<_>>()
        .join(r"\\");
    format!(r"\begin{{bmatrix}}{rows}\end{{bmatrix}}")
}

fn source(body: &str) -> String {
    let article = format!("@equation {{ {body} }}");
    parse_spanned(&article).unwrap().paper.blocks.remove(0).text
}

fn proof(formula: &Formula, canvas: (usize, usize)) -> String {
    let (width, height) = canvas;
    let x = (width as f64 - formula.w) / 2.;
    let y = (height as f64 - formula.up - formula.down) / 2.;
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}pt" height="{height}pt" viewBox="0 0 {width} {height}"><g transform="translate({x} {y})">{}</g></svg>"#,
        formula.svg
    )
}

// Raster bounds measure visible ink, independently of layout metrics.
// 2× CSS pixels gives 192 dpi for the control, 3× gives 288 dpi for stress.
fn ink(name: &str, svg: &str, zoom: u32) -> (usize, usize) {
    use resvg::tiny_skia::{Color, Pixmap, Transform};
    let tree = resvg::usvg::Tree::from_str(svg, &Default::default()).unwrap();
    let size = tree.size().to_int_size();
    let mut bitmap = Pixmap::new(size.width() * zoom, size.height() * zoom).unwrap();
    bitmap.fill(Color::WHITE);
    let scale = Transform::from_scale(zoom as f32, zoom as f32);
    resvg::render(&tree, scale, &mut bitmap.as_mut());
    let (width, height) = (bitmap.width() as usize, bitmap.height() as usize);
    let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
    for (y, row) in bitmap.pixels().chunks_exact(width).enumerate() {
        if let Some(x) = row.iter().position(|pixel| pixel.red() < 255) {
            left = left.min(x);
            top = top.min(y);
            right = right.max(row.iter().rposition(|pixel| pixel.red() < 255).unwrap() + 1);
            bottom = y + 1;
        }
    }
    assert!(left < right && top < bottom, "{name} is blank");
    assert!(
        left > 0 && top > 0 && right < width && bottom < height,
        "{name} clips"
    );
    if let Some(dir) = std::env::var_os("NOTUM_MATH_PROOFS") {
        std::fs::write(Path::new(&dir).join(format!("{name}.svg")), svg).unwrap();
        bitmap
            .save_png(Path::new(&dir).join(format!("{name}.png")))
            .unwrap();
    }
    (right - left, bottom - top)
}

#[test]
fn e06_recovers_each_mathml_node_and_rebuilds_identical_geometry() {
    let font = notum_fonts::math(Path::new("")).unwrap();
    let indexed = format!("A={}", matrix(6));
    let samples = [
        (
            "continued",
            r"1+\frac{1}{2+\frac{1}{2+\frac{1}{2+\frac{1}{2+\frac{1}{2}}}}}",
        ),
        (
            "radicals",
            r"y=\sqrt{1+\frac{\sqrt{1+x^2}}{1+\sqrt{1-x^2}}}",
        ),
        (
            "limit",
            r"\lim_{n\to\infty}\,\left(1+\frac{1}{n}\right)^n=e",
        ),
        (
            "series",
            r"\sum_{n=1}^\infty\,\frac{1}{n^2}=\frac{\pi^2}{6}",
        ),
        (
            "gaussian",
            r"\int_{-\infty}^\infty e^{-x^2}\,\mathrm{d}x=\sqrt{\pi}",
        ),
        (
            "determinant",
            r"\begin{vmatrix}1 & a & a^2 \\ 1 & b & b^2 \\ 1 & c & c^2\end{vmatrix}=(b-a)(c-a)(c-b)",
        ),
        (
            "piecewise",
            r"f\left(x\right)=\begin{cases}-x & x<0 \\ 0 & x=0 \\ x & x>0\end{cases}",
        ),
        (
            "transform",
            r"A=\begin{bmatrix}\frac{1}{\sqrt{2}} & \frac{1}{\sqrt{2}} \\ \frac{1}{\sqrt{2}} & -\frac{1}{\sqrt{2}}\end{bmatrix}",
        ),
        (
            "nested",
            r"r_n=\sqrt{\frac{\sum_{i=1}^n\left(x_i-y_i\right)^2}{n}}",
        ),
        ("matrix", indexed.as_str()),
        (
            "binomial",
            r"\left(x+y\right)^n=\sum_{k=0}^n\,\binom{n}{k}x^{n-k}y^k",
        ),
        (
            "cosine",
            r"c=\frac{\sum_{i=1}^n\,x_iy_i}{\sqrt{\sum_{i=1}^n\,x_i^2}\,\sqrt{\sum_{i=1}^n\,y_i^2}}",
        ),
    ];
    let mut total = 0;
    // Hand-checked against the E06 raster controls, in the order above.
    let reference: [(usize, usize); 12] = [
        (315, 172),
        (481, 144),
        (389, 106),
        (251, 126),
        (366, 120),
        (650, 179),
        (422, 179),
        (326, 148),
        (477, 144),
        (642, 340),
        (539, 124),
        (515, 164),
    ];
    for ((name, body), (w, h)) in samples.into_iter().zip(reference) {
        total += check_proof(&font, name, body, (w, h));
    }
    assert_eq!(total, 645);
    println!("{} displays, {total} mapped nodes", samples.len());
}

#[test]
fn growing_expressions_cross_the_e06_frame_limits() {
    let font = notum_fonts::math(Path::new("")).unwrap();
    let mut fits = vec![];
    for (kind, count, threshold) in [
        ("matrix", 12, 10),
        ("fraction", 32, 26),
        ("radical", 12, 10),
    ] {
        let mut last_fit = 0;
        let mut body = "x".to_owned();
        for i in 1..=count {
            body = match kind {
                "matrix" => matrix(i),
                "fraction" => format!(r"\frac{{1}}{{1+{body}}}"),
                _ => format!(r"\sqrt{{1+{body}}}"),
            };
            let formula = display(&font, &source(&body), 18.).unwrap();
            if formula.w <= 534. && formula.up + formula.down <= 234. {
                assert_eq!(last_fit + 1, i);
                last_fit = i;
            }
            // Render the two boundary cases in CI and all sizes on request.
            if i == threshold
                || i == threshold + 1
                || std::env::var_os("NOTUM_MATH_PROOFS").is_some()
            {
                let svg = proof(&formula, (720, 420));
                let (w, h) = ink(&format!("{kind}-{i}"), &svg, 3);
                assert_eq!(
                    w <= 534 * 4 && h <= 234 * 4,
                    i <= threshold,
                    "{kind} size {i}"
                );
            }
        }
        fits.push(last_fit);
    }
    assert_eq!(fits, [10, 26, 10], "measured layout frames in 534 × 234 pt");
}

#[test]
fn limit_positions_depend_on_display_style() {
    let font = notum_fonts::math(Path::new("")).unwrap();
    let sum = source(r"\sum_{i=1}^n");
    let display_size = display(&font, &sum, 18.).unwrap();
    let inline_size = display(
        &font,
        &sum.replace("<math ", r#"<math display="inline" "#),
        18.,
    )
    .unwrap();
    // Inline limits belong beside the operator. Stacked limits break line height.
    assert!(inline_size.up + inline_size.down < 1.8 * 18.);
    assert!(display_size.up + display_size.down > 2. * 18.);
    let top = display(&font, &source(r"\sum^n"), 18.).unwrap();
    let base = display(&font, &source(r"\sum"), 18.).unwrap();
    assert!(top.up > base.up && (top.down - base.down).abs() < 0.001);
}

#[test]
fn paired_alignment_keeps_relations_in_the_same_column() {
    let font = notum_fonts::math(Path::new("")).unwrap();
    let xml = source(r"\begin{aligned} x &= 2 & a+b &= 0 \\ x+y &= 3 & b &= 5 \end{aligned}");
    let formula = display(&font, &xml, 18.).unwrap();
    let svg = proof(&formula, (540, 240));
    let doc = Document::parse(&svg).unwrap();
    let mut columns = Vec::new();
    for equal in doc
        .descendants()
        .filter(|n| n.has_tag_name("mo") && n.text() == Some("="))
    {
        let placed = doc
            .descendants()
            .find(|n| n.attribute("data-node") == equal.attribute("id"))
            .unwrap();
        let x: f64 = placed
            .ancestors()
            .filter_map(|a| a.attribute("transform"))
            .filter_map(|t| t.strip_prefix("translate("))
            .map(|t| t.split_whitespace().next().unwrap().parse::<f64>().unwrap())
            .sum();
        columns.push(x);
    }
    assert_eq!(columns.len(), 4);
    assert!(columns[1] > columns[0] + 36.);
    assert!((columns[2] - columns[0]).abs() < 0.01);
    assert!((columns[3] - columns[1]).abs() < 0.01);
    assert!(xml.contains(r#"columnalign="right left right left""#));
    assert!(xml.contains(r#"columnspacing="0em 2em 0em""#));
}

#[test]
fn v04_recovers_functions_text_scripts_and_relations() {
    let font = notum_fonts::math(Path::new("")).unwrap();
    let samples = [
        ("trig", r"\sin^2 \theta + \cos^2 \theta = 1", (365, 46)),
        (
            "gamma",
            r"\Gamma(\alpha+1) = \alpha\Gamma(\alpha)",
            (368, 48),
        ),
        ("logarithm", r"\log_{2} x \geq \ln x", (253, 54)),
        (
            "condition",
            r"\begin{cases}1 & \text{if x is positive}\\0 & \text{otherwise}\end{cases}",
            (400, 116),
        ),
        ("rank", r"\operatorname{rank}(A) \leq n", (259, 48)),
        ("sets", r"x\in A\cap B\Rightarrow x\in B", (409, 38)),
    ];
    for (name, body, expected) in samples {
        check_proof(&font, name, body, expected);
    }
}

fn check_proof(font: &[u8], name: &str, body: &str, (w, h): (usize, usize)) -> usize {
    let tree = source(body);
    let laid = display(font, &tree, 18.).unwrap();
    assert!(
        laid.w <= 534. && laid.up + laid.down <= 234.,
        "{name} overflow"
    );
    let svg = proof(&laid, (540, 240));
    let (width, height) = ink(name, &svg, 2);
    assert!(
        width.abs_diff(w) <= 1 && height.abs_diff(h) <= 1,
        "{name} expected {w}×{h}, got {width}×{height}"
    );
    let xml = Document::parse(&svg).unwrap();
    let math = xml.descendants().find(|n| n.has_tag_name("math")).unwrap();
    let recovered = &svg[math.range()];
    assert_eq!(tree, recovered);
    let ids = math
        .descendants()
        .filter(|n| n.is_element())
        .map(|n| n.attribute("id").unwrap())
        .collect::<BTreeSet<_>>();
    let mut owners = BTreeSet::new();
    for group in xml.descendants().filter(|n| n.has_attribute("data-node")) {
        let bounds: Vec<_> = group
            .attribute("data-box")
            .unwrap()
            .split_whitespace()
            .map(|v| v.parse::<f64>().unwrap())
            .collect();
        assert_eq!(bounds.len(), 4);
        assert!(bounds.iter().all(|n| n.is_finite()) && bounds[2] > 0. && bounds[3] >= 0.);
        assert!(
            owners.insert(group.attribute("data-node").unwrap()),
            "{name} duplicate visual node"
        );
    }
    assert_eq!(ids, owners, "{name} lacks a visual node");

    let rebuilt = display(font, recovered, 18.).unwrap();
    assert!(laid.svg == rebuilt.svg, "{name} changed after recovery");
    ids.len()
}

#[test]
fn math_face_covers_the_command_vocabulary_and_space_advances() {
    let font = notum_fonts::math(Path::new("")).unwrap();
    for names in [
        "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma tau upsilon phi chi psi omega",
        "Alpha Beta Gamma Delta Epsilon Zeta Eta Theta Iota Kappa Lambda Mu Nu Xi Omicron Pi Rho Sigma Tau Upsilon Phi Chi Psi Omega",
        "varepsilon vartheta varkappa varpi varrho varsigma varphi",
        "rightarrow leftarrow leftrightarrow mapsto Rightarrow Leftarrow Leftrightarrow",
        "infty int partial nabla times cdot pm mp div circ oplus otimes",
        "leq geq neq ll gg approx equiv sim simeq cong propto perp parallel mid",
        "in notin subset supset subseteq supseteq emptyset cap cup land lor neg forall exists nexists",
        "ldots cdots vdots ddots",
        "ell hbar imath jmath Re Im wp aleph beth prime dagger ddagger",
        "langle rangle lvert rvert lVert rVert lceil rceil lfloor rfloor lbrace rbrace",
        "ast star setminus amalg longrightarrow longleftrightarrow colon hookrightarrow",
        "therefore because emptyset varnothing iint iiint oint",
        "sin cos tan cot sec csc arcsin arccos arctan sinh cosh tanh coth log ln lg exp arg det dim gcd ker Pr",
    ] {
        let commands = names
            .split_whitespace()
            .map(|n| format!(r"\{n}"))
            .collect::<String>();
        let formula = display(&font, &source(&commands), 18.).unwrap();
        assert!(!formula.svg.is_empty());
        assert!(formula.w > 0. && formula.w.is_finite());
    }
    let words = display(&font, &source(r"\text{A & B}"), 18.).unwrap();
    let joined = display(&font, &source(r"\text{A&B}"), 18.).unwrap();
    assert_eq!(words.text, "A & B");
    assert!(words.w > joined.w);
}

#[test]
fn styled_displays_retain_all_nodes_and_use_actual_font_ink() {
    let font = notum_fonts::math(Path::new("")).unwrap();
    for (name, body) in [
        (
            "legacy",
            r"\underline{A}_{\rm MW} = {\bf B} \quad \ket{\psi} \bra{0} \quad \textrm{where} \liminf_{i} a_i",
        ),
        (
            "accents",
            r"\hat{x}_i' + \tilde{y} + \vec{v} + \bar{x} + \overline{AB} + \ddot{q} + \widehat{XYZ} + \widetilde{ab}",
        ),
        (
            "variants",
            r"\mathbb{R}^2 \quad \mathcal{L} \mathbf{M} \mathfrak{g} \boldsymbol{\theta} \bm{\varphi} \mathtt{abc}",
        ),
        (
            "array",
            r"\left\{\begin{array}{rl} x& a \\ y & b \end{array}\right\}",
        ),
        ("split", r"\begin{split}f(x)&=x+1\\&=1+x\end{split}"),
        ("align", r"\begin{align}x&=1\\y&=x+2\end{align}"),
        (
            "gather",
            r"\begin{gather} f''(x)=1 \\ g(x)=x'_i\end{gather}",
        ),
        (
            "spacing",
            r"\bigl(\left\| x \right\| \;y\!z \bigr) \quad \bigcup_{j=1}^n A_j",
        ),
    ] {
        let xml = source(body);
        let formula = display(&font, &xml, 18.).unwrap_or_else(|e| panic!("{name}: {e}"));
        let svg = proof(&formula, (520, 140));
        ink(name, &svg, 2);
        let page = Document::parse(&svg).unwrap();
        let tree = Document::parse(&xml).unwrap();
        let original: BTreeSet<_> = tree
            .descendants()
            .filter_map(|n| n.attribute("id"))
            .collect();
        let placed: BTreeSet<_> = page
            .descendants()
            .filter_map(|n| n.attribute("data-node"))
            .collect();
        assert_eq!(placed, original, "{name}");
    }
}

// Exercise the layout boundary separately from source parsing. Each MathML
// fragment has explicit IDs so the SVG and PDF geometry can be rebuilt later.
fn fragment(body: &str) -> Formula {
    let font = notum_fonts::math(Path::new("")).unwrap();
    let xml = format!(r#"<math id="eq" xmlns="http://www.w3.org/1998/Math/MathML">{body}</math>"#);
    let f = display(&font, &xml, 18.).unwrap();
    let svg = proof(&f, (480, 160));
    let doc = Document::parse(&svg).unwrap();
    let ids = doc
        .descendants()
        .filter(|n| {
            n.tag_name().namespace() == Some("http://www.w3.org/1998/Math/MathML") && n.is_element()
        })
        .map(|n| n.attribute("id").unwrap())
        .collect::<BTreeSet<_>>();
    let placed = doc
        .descendants()
        .filter_map(|n| n.attribute("data-node"))
        .collect::<BTreeSet<_>>();
    assert_eq!(ids, placed);
    f
}

#[test]
fn scoped_math_styles_and_equation_spacing() {
    let width = |style: &str| {
        fragment(&format!(
            r#"<mstyle id="style" scriptlevel="{style}"><mi id="x">x</mi></mstyle>"#
        ))
        .w
    };
    assert!(width("0") > width("1") && width("1") > width("2"));
    let f = |style: &str| {
        fragment(&format!(
            r#"<mstyle id="style" displaystyle="{style}"><mfrac id="q"><mn id="a">1</mn><mn id="b">2</mn></mfrac></mstyle>"#
        ))
    };
    assert!(f("true").w > f("false").w);
    let plain = fragment(r#"<mi id="a">a</mi><mo id="b">−</mo><mi id="c">b</mi>"#);
    let unary = fragment(r#"<mo id="b">−</mo><mi id="a">a</mi><mi id="c">b</mi>"#);
    assert!((plain.w - unary.w - 8.).abs() < 0.001);
}

#[test]
fn boxed_radical_prescripts_and_repeated_glyphs() {
    let f = fragment(
        r#"<menclose id="box" notation="box"><mroot id="r"><mmultiscripts id="s"><mi id="x">x</mi><mprescripts id="pre"/><mn id="low">3</mn><mn id="high">3</mn></mmultiscripts><mn id="degree">3</mn></mroot></menclose>"#,
    );
    assert_eq!(f.svg.matches("<rect ").count(), 5);
    assert_eq!(f.svg.matches("<path id=").count(), 3);
    assert_eq!(f.svg.matches("<use ").count(), 5);
    ink("boxed-root", &proof(&f, (180, 100)), 2);
}

#[test]
fn horizontal_assembly_braces_and_arrows() {
    for (element, attr, mark) in [
        ("munder", "accentunder", "⏟"),
        ("mover", "accent", "⏞"),
        ("mover", "accent", "→"),
    ] {
        let f = fragment(&format!(
            r#"<{element} id="a" {attr}="true"><mtext id="b">Extended expression across the row</mtext><mo id="c" stretchy="true">{mark}</mo></{element}>"#
        ));
        assert!(f.svg.contains("data-assembly"), "{element} {mark}");
        ink(
            &format!(
                "horizontal-{element}-{}",
                mark.chars().next().unwrap() as u32
            ),
            &proof(&f, (480, 110)),
            2,
        );
    }
}

#[test]
fn matrix_gaps_rules_and_display_cases_share_metrics() {
    let font = notum_fonts::math(Path::new("")).unwrap();
    let measure = |body: &str| display(&font, &source(body), 18.).unwrap();
    let plain = measure(r"\begin{array}{r|l}1&2\\3&4\\5&6\end{array}");
    let ruled = measure(r"\begin{array}{r|l}1&2\\[4pt]\hline 3&4\\[0.5em]5&6\end{array}");
    assert!((ruled.height() - plain.height() - 13.).abs() < 0.0001);
    assert!((ruled.width() - plain.width()).abs() < 0.0001);
    assert_eq!(ruled.svg.matches("<rect ").count(), 2);
    ink("ruled-matrix", &proof(&ruled, (180, 150)), 2);
    let normal = measure(r"\begin{cases}\frac{x}{2} & x>0\\0 & x\le 0\end{cases}");
    let display = measure(r"\begin{dcases}\frac{x}{2} & x>0\\0 & x\le 0\end{dcases}");
    assert!(display.height() > normal.height());
    assert!(display.width() > normal.width());
    let script = fragment(
        r#"<mi id="a" mathvariant="bold-script">A</mi><mspace id="s" width="2pt"/><mi id="b" mathvariant="script">G</mi>"#,
    );
    assert_eq!(script.svg.matches("<path id=").count(), 2);
}

#[test]
fn display_breaks_preserve_ids_and_only_wrap_legal_runs() {
    let font = notum_fonts::math(Path::new("")).unwrap();
    let bodies = [
        r"\begin{aligned}x&=a+b+c+d+e+f+g+h\\y&=1\end{aligned}",
        r"\displaystyle a+b+c+d+e+f+g+h",
        r"a, b, c, d, e, f, g, h, i, j",
        r"\begin{pmatrix}1&2\end{pmatrix}\quad\begin{pmatrix}3&4\end{pmatrix}\quad\begin{pmatrix}5&6\end{pmatrix}",
    ];
    for (i, body) in bodies.iter().enumerate() {
        let xml = source(body);
        let narrow =
            super::fit(&font, &xml, 18., Some(90.)).unwrap_or_else(|e| panic!("{body}: {e}"));
        assert!(narrow.w <= 90.);
        assert!(narrow.svg.matches("data-math-line").count() > 1);
        let svg = proof(&narrow, (220, 280));
        ink(&format!("broken-{i}"), &svg, 2);
        let doc = Document::parse(&svg).unwrap();
        let src = doc
            .descendants()
            .filter(|n| {
                n.is_element()
                    && n.tag_name().namespace() == Some("http://www.w3.org/1998/Math/MathML")
            })
            .map(|n| n.attribute("id").unwrap())
            .collect::<BTreeSet<_>>();
        let placed = doc
            .descendants()
            .filter_map(|n| n.attribute("data-node"))
            .collect::<Vec<_>>();
        assert_eq!(placed.len(), src.len());
        assert_eq!(placed.into_iter().collect::<BTreeSet<_>>(), src);
    }
    for body in [
        r"\left(a+b+c+d+e+f+g\right)",
        r"|a+b+c+d+e+f|",
        r"\begin{matrix}a&b&c&d&e&f\end{matrix}",
    ] {
        assert!(
            super::fit(&font, &source(body), 18., Some(90.)).is_err(),
            "{body}"
        );
    }
}

#[test]
fn extended_controls() {
    use sha2::{Digest, Sha256};
    let font = notum_fonts::math(Path::new("")).unwrap();
    let mut record = String::new();
    let mut mismatches = Vec::new();
    let controls = include_str!("../tests/visual.tsv");
    assert_eq!(controls.lines().count(), 320);
    for line in controls.lines() {
        let mut fields = line.split('\t');
        let key = fields.next().unwrap();
        let tex = fields.next().unwrap();
        let formula = display(&font, &source(tex), 18.).unwrap();
        let svg = proof(&formula, (540, 240));
        let (width, height) = ink(key, &svg, 2);
        let digest = format!("{:x}", Sha256::digest(svg.as_bytes()));
        let output = format!("{key}\t{tex}\t{width}x{height}\t{digest}");
        if output != line {
            mismatches.push(key);
        }
        record.push_str(&output);
        record.push('\n');
    }
    if let Some(path) = std::env::var_os("NOTUM_MATH_PROOFS") {
        std::fs::write(Path::new(&path).join("visual.tsv"), record).unwrap();
    }
    assert!(mismatches.is_empty(), "rendering drift: {mismatches:?}");
}
