use notum_math::{Definitions, Engine, Expression, Kind, Result, Style};
use roxmltree::Document;
use std::{collections::BTreeSet, sync::Arc};

#[test]
fn display_labels_keep_structural_operands_separate_from_inline_selection() -> Result<()> {
    let mut engine = Engine::new()?;
    let body = r"f(t)=\frac{1}{t}";
    let display = engine.typeset(body, Style::display())?;
    assert_eq!(display.text, "f(t)=(1)/(t)");
    let restored = notum_math::display(engine.font(), display.mathml(), 11.)?;
    assert_eq!(restored.text, display.text);
    assert_eq!(engine.typeset(body, Style::inline())?.text, "f(t)=1t");
    let nested = engine.typeset(r"\frac{x+1}{\sqrt{a^2}}", Style::display())?;
    assert_eq!(nested.text, "(x+1)/(sqrt((a)^(2)))");
    let stack = engine.typeset(r"\binom{n}{k}", Style::display())?;
    assert!(stack.text.contains("stack(n, k)"));
    assert!(!stack.text.contains('/'));
    Ok(())
}

#[test]
fn test_typeset_reuses_an_outline_across_script_sizes() -> Result<()> {
    // -- Setup & Fixtures
    let mut engine = Engine::new()?;
    let mut body = String::from("x^x");
    let style = Style::display();

    // -- Exec
    let original = engine.typeset(&body, style)?;
    body.replace_range(.., "y^y");
    let changed = engine.typeset(&body, style)?;
    let restored = engine.typeset("x^x", style)?;

    // -- Check
    assert!(!Arc::ptr_eq(&original, &changed));
    assert!(Arc::ptr_eq(&original, &restored));
    let svg = restored.standalone_svg();
    let doc = Document::parse(&svg)?;
    assert_eq!(
        doc.descendants().filter(|n| n.has_tag_name("path")).count(),
        1
    );
    let uses: Vec<_> = doc
        .descendants()
        .filter(|n| n.has_tag_name("use"))
        .collect();
    assert_eq!(uses.len(), 2);
    assert_eq!(uses[0].attribute("href"), uses[1].attribute("href"));
    assert_ne!(
        uses[0].attribute("transform"),
        uses[1].attribute("transform")
    );
    Ok(())
}

#[test]
fn expression_cache_and_geometry_are_width_sensitive() -> Result<()> {
    let mut engine = Engine::new()?;
    let body = "a = b + c + d + e + f + g";
    let style = Style::display();
    let wide = engine.typeset(body, style)?;
    assert!(Arc::ptr_eq(&wide, &engine.typeset(body, style)?));
    let narrow = engine.typeset(
        body,
        Style {
            width: Some(38.),
            ..style
        },
    )?;
    assert_eq!(wide.mathml(), narrow.mathml());
    assert!(narrow.width() <= 38. && narrow.height() > wide.height());
    assert_eq!((engine.stats().hits, engine.stats().misses), (1, 2));
    assert!(
        engine
            .typeset(
                "x",
                Style {
                    width: Some(f64::NAN),
                    ..style
                }
            )
            .is_err()
    );
    assert!(
        engine
            .typeset(
                r"\frac{123456789}{1}",
                Style {
                    width: Some(20.),
                    ..style
                }
            )
            .is_err()
    );
    assert!(
        engine
            .typeset(
                "(a+b+c+d+e+f)",
                Style {
                    width: Some(27.),
                    ..style
                }
            )
            .is_err()
    );
    let svg = narrow.standalone_svg();
    let doc = Document::parse(&svg)?;
    let recovered = doc.descendants().find(|n| n.has_tag_name("math")).unwrap();
    let rebuilt = engine.place(&svg[recovered.range()], 11., Some(38.))?;
    assert_eq!(narrow.svg, rebuilt.svg);
    Ok(())
}

#[test]
fn utf8_ranges_cover_the_fraction_and_its_children() -> Result<()> {
    let src = r"\frac{x_1}{2} + \text{café}";
    let expr = Expression::parse(src, 18)?;
    assert_eq!(expr.kind, Kind::Math);
    assert_eq!(expr.children[0].kind, Kind::Fraction);
    assert_eq!(src[expr.children[0].span.clone()].trim(), r"\frac{x_1}{2}");
    assert_eq!(expr.children.len(), 3);
    assert_eq!(src[expr.children[2].span.clone()].trim(), r"\text{café}");
    Ok(())
}

#[test]
fn native_sweep_preserves_unique_nodes_and_glyph_references() -> Result<()> {
    let mut engine = Engine::new()?;
    let mut defs = Definitions::default();
    defs.load(r#"@define("E"){\mathbb{E}} @define("R"){\mathbb{R}} \newcommand{\bx}{\mathbf{x}} @define("norm", args: 1){\left\lVert #1 \right\rVert}"#)?;
    let patterns = [
        r"\E[X^{N}] \in \R",
        r"\norm{\bx}_{N}",
        r"\overset{N}{=}",
        r"\underbrace{x+x}_{N}",
        r"\sqrt[3]{N}",
        r"\boxed{N^2}",
        r"\dfrac{N}{N+1}",
        r"\sum\limits_{i=1}^{N}i",
        r"\prescript{N}{2}{X}",
        r"\overbrace{a+b}^{N}",
        r"\underset{N}{\longrightarrow}",
        r"\tfrac{N}{2}",
        r"\begin{bmatrix}1&N\\3&4\end{bmatrix}",
        r"\textbf{Trial}\;N",
        r"\int\nolimits_0^N x\,dx",
        r"\begin{aligned}x&=N\\y&=N+1\end{aligned}",
    ];
    for (i, pat) in patterns.iter().enumerate() {
        for n in 1..=64 {
            let src = pat.replace('N', &n.to_string());
            let f = engine
                .typeset_with(
                    &src,
                    Style {
                        number: 64 * i + n,
                        ..Style::display()
                    },
                    &defs,
                )
                .map_err(|e| format!("{src}: {e}"))?;
            let svg = f.standalone_svg();
            let xml = Document::parse(&svg)?;
            let mut ids = BTreeSet::new();
            let mut marks = BTreeSet::new();
            let mut paths = BTreeSet::new();
            for node in xml.descendants().filter(|n| n.is_element()) {
                if let Some(id) = node.attribute("id") {
                    if node.has_tag_name("path") {
                        assert!(paths.insert(id));
                    } else {
                        assert!(ids.insert(id));
                    }
                }
                if let Some(id) = node.attribute("data-node") {
                    assert!(marks.insert(id));
                }
                if let Some(href) = node.attribute("href") {
                    assert!(paths.contains(&href[1..]));
                }
            }
            assert!(!paths.is_empty() && !ids.is_empty());
            assert_eq!(marks, ids, "{src}");
            assert!(f.width() > 0. && f.height() > 0.);
        }
    }
    Ok(())
}

#[test]
fn calls_map_back_to_authored_text_and_batch_recovers() -> Result<()> {
    let mut defs = Definitions::default();
    defs.define("bx", 0, r"\mathbf{x}")?;
    let body = r"1 + \bx";
    let expr = Expression::parse_with(body, 1, &defs)?;
    assert_eq!(&body[expr.children.last().unwrap().span.clone()], r"\bx");
    let mut engine = Engine::new()?;
    let batch = engine.typeset_many(["x", r"\unknown", "y"], Style::display());
    assert!(batch[0].is_ok() && batch[1].is_err());
    assert!(batch[2].as_ref().unwrap().mathml().contains("math-3"));
    Ok(())
}

#[test]
fn conditional_bar_allows_breaks_after_parentheses() -> Result<()> {
    let mut engine = Engine::new()?;
    let formula = engine.typeset(
        "P(A|B) = P(A|B) + P(C)",
        Style {
            width: Some(60.),
            ..Style::display()
        },
    )?;
    assert!(formula.width() <= 60.);
    assert!(formula.standalone_svg().contains("data-math-line=\"2\""));
    Ok(())
}

#[test]
fn native_and_reimported_mathml_have_identical_geometry() -> Result<()> {
    let mut engine = Engine::new()?;
    for source in [
        r"\begin{array}{c|r}a&b\\[4pt]\hline c&d\end{array}",
        r"\text{time} < \frac{\sqrt{x}}{y^2}",
        r"\begin{alignedat}{1}x&=1\\y&=2\end{alignedat}",
    ] {
        let style = Style::display();
        let native = engine.typeset(source, style)?;
        let recovered = notum_math::display(engine.font(), native.mathml(), style.em)?;
        assert!(
            native.standalone_svg() == recovered.standalone_svg(),
            "{source}"
        );
    }
    Ok(())
}

fn display(number: usize) -> Style {
    Style {
        number,
        ..Style::display()
    }
}

#[test]
fn standalone_cache_clears_after_512_placements() -> Result<()> {
    let mut engine = Engine::new()?;
    let first = engine.typeset("x", display(1))?;
    for number in 2..=512 {
        engine.typeset("x", display(number))?;
    }
    assert!(Arc::ptr_eq(&first, &engine.typeset("x", display(1))?));
    let next = engine.typeset("x", display(513))?;
    assert!(!Arc::ptr_eq(&first, &engine.typeset("x", display(1))?));
    assert!(Arc::ptr_eq(&next, &engine.typeset("x", display(513))?));
    Ok(())
}

#[test]
fn sequential_scans_keep_a_bounded_prefix_and_release_old_documents() -> Result<()> {
    let mut engine = Engine::new()?;
    for pass in 0..2 {
        engine.begin_revision();
        let before = engine.stats();
        for number in 1..=1032 {
            engine.typeset("x", display(number))?;
        }
        assert_eq!(engine.stats().hits - before.hits, pass * 1024);
    }

    // A completely new document gets the whole budget back after one pass.
    engine.begin_revision();
    engine.typeset("y", display(1))?;
    engine.begin_revision();
    let first = engine.typeset("y", display(1))?;
    engine.begin_revision();
    assert!(Arc::ptr_eq(&first, &engine.typeset("y", display(1))?));
    assert!(engine.typeset(r"\unknown", display(2)).is_err());
    let edited = engine.typeset("z", display(1))?;
    assert_ne!(first.svg, edited.svg);
    engine.begin_revision();
    assert!(Arc::ptr_eq(&first, &engine.typeset("y", display(1))?));
    assert!(engine.typeset(r"\unknown", display(2)).is_err());
    Ok(())
}

#[test]
fn cache_respects_the_serialised_payload_budget_for_each_mode() -> Result<()> {
    let body = r"\frac{x}{y}+".repeat(32) + "z";
    for (revisions, budget, count) in [(false, 8 << 20, 512), (true, 32 << 20, 1024)] {
        let mut engine = Engine::new()?;
        if revisions {
            engine.begin_revision();
        }
        let mut bytes = 0;
        let mut retained = 0;
        for number in 1..=count {
            let formula = engine.typeset(&body, display(number))?;
            bytes += body.len() + formula.mathml().len() + formula.svg.len() + formula.text.len();
            if bytes > budget {
                break;
            }
            retained += 1;
        }
        assert!((1..count).contains(&retained));
        if revisions {
            engine.begin_revision();
            for number in 1..=retained + 1 {
                engine.typeset(&body, display(number))?;
            }
            assert_eq!(engine.stats().hits, retained);
        } else {
            // Standalone overflow replaces the old entries with the latest one.
            engine.typeset(&body, display(retained + 1))?;
            assert_eq!(engine.stats().hits, 1);
            engine.typeset(&body, display(1))?;
            assert_eq!(engine.stats().hits, 1);
        }
    }
    Ok(())
}
