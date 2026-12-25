//! Check the page-local outline pool separately from mathematical node IDs.
//! Every formula in this fixture is x²+x. Its standalone display supplies the
//! glyph sequence even if a shared page happens to alias the wrong glyph.
use notum_svg::{Document, Result, font_dir, language::parse_spanned, render};
use roxmltree::Document as Xml;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

fn paths<'a>(doc: &'a Xml<'a>) -> BTreeMap<&'a str, &'a str> {
    let mut glyphs = BTreeMap::new();
    for path in doc.descendants().filter(|n| n.has_tag_name("path")) {
        if let Some(id) = path.attribute("id").filter(|v| v.starts_with("math-")) {
            assert!(glyphs.insert(id, path.attribute("d").unwrap()).is_none());
        }
    }
    glyphs
}

fn formula_uses<'a>(doc: &'a Xml<'a>) -> impl Iterator<Item = roxmltree::Node<'a, 'a>> {
    doc.descendants().filter(|n| {
        n.has_tag_name("use")
            && n.attribute("href")
                .is_some_and(|id| id.starts_with("#math-"))
    })
}

#[test]
fn display_inline_and_cells_share_only_outlines_on_each_page() -> Result<()> {
    let dir = Path::new(".");
    let original = Document::from_source("@equation { x^2+x }", dir)?;
    let single = Xml::parse(&original.pages[0])?;
    let reference = paths(&single);
    assert_eq!(reference.len(), 3);
    let order: Vec<_> = formula_uses(&single)
        .map(|n| reference[&n.attribute("href").unwrap()[1..]])
        .collect();
    assert_eq!(order.len(), 4);

    let source = r#"@equation(id: "first") { x^2+x }
Compare $x^2+x$ and $x^2+x$.
@table(rich: on, caption: "Powers") {
Name | Result
A | $x^2+x$
B | $x^2+x$
}
@pagebreak
Compare $x^2+x$ to @ref("first").
@equation { x^2+x }
@equation { x^2+x }
"#;
    let (doc, report) = Document::for_output(parse_spanned(source)?, dir, true)?;
    assert_eq!(doc.pages.len(), 2);
    assert!(doc.pages[1].contains(r#"href="notum-1.svg#first""#));

    for (page, count) in doc.pages.iter().zip([5, 3]) {
        let xml = Xml::parse(page)?;
        let pool = paths(&xml);
        assert_eq!(pool.len(), reference.len());
        let mut ids = BTreeSet::new();
        let mut nodes = BTreeSet::new();
        let mut markers = BTreeSet::new();
        for n in xml.descendants().filter(|n| n.is_element()) {
            if let Some(id) = n.attribute("id") {
                assert!(ids.insert(id), "duplicate {id}");
                if n.tag_name().namespace() == Some("http://www.w3.org/1998/Math/MathML") {
                    nodes.insert(id);
                }
            }
            if let Some(id) = n.attribute("data-node") {
                assert!(markers.insert(id));
            }
        }
        assert_eq!(nodes, markers);
        assert_eq!(
            xml.descendants().filter(|n| n.has_tag_name("math")).count(),
            count
        );

        // Inline each outline directly using the independently measured order
        // and the original transforms. Compare every rendered pixel.
        let uses: Vec<_> = formula_uses(&xml).collect();
        assert_eq!(uses.len(), count * order.len());
        let mut expanded = page.clone();
        for (i, glyph) in uses.iter().enumerate().rev() {
            let id = &glyph.attribute("href").unwrap()[1..];
            let d = order[i % order.len()];
            assert_eq!(pool.get(id), Some(&d), "missing or misdirected {id}");
            let transform = glyph.attribute("transform").unwrap();
            expanded.replace_range(
                glyph.range(),
                &format!(r#"<path d="{d}" transform="{transform}"/>"#),
            );
        }
        let compact = render(page.as_bytes())?;
        let explicit = render(expanded.as_bytes())?;
        assert!(
            compact.data() == explicit.data(),
            "outline sharing changed pixels"
        );
    }
    let placed = notum_pdf::export_placed(&report.pages, &font_dir())?;
    let recovered = notum_pdf::export(&doc.pages, &font_dir())?;
    assert!(
        placed == recovered,
        "shared outlines changed PDF glyph selection"
    );
    Ok(())
}
