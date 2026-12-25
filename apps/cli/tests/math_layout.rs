//! Check that changing line-break positions or matrix rules never changes
//! the document's mathematical structure or desynchronises PDF painting.
use notum_svg::{Document, Result, font_dir, language::parse_spanned};
use std::path::Path;

#[test]
fn wrapped_math_and_table_rules_match_across_exports() -> Result<()> {
    let src = r#"@page(custom, width: 84mm, height: 170mm, margin: 10mm)
@equation(id: "steps") {
    \begin{aligned}
    L &= a+b+c+d+e+f+g+h+i+j+k+l+m+n+o+p+q+r+s+t+u+v+w+x+y+z\\[0.4em]
    v &= 1
    \end{aligned}
}
@equation {
    \begin{array}{r|l}1&2\\[3pt]\hline 3&4\end{array}
}
See @ref("steps").
"#;
    let dir = Path::new(".");
    let parsed = parse_spanned(src)?;
    let html = notum_html::export(&parsed, dir)?;
    let (doc, report) = Document::for_output(parsed, dir, true)?;
    assert_eq!(doc.pages.len(), 1);
    let svg = &doc.pages[0];
    assert!(svg.matches("data-math-line").count() >= 2);
    assert!(html.contains(r#"rowlines="solid""#));
    let xml = roxmltree::Document::parse(svg)?;
    for node in xml.descendants().filter(|n| n.has_tag_name("math")) {
        let block = svg[node.range()].replacen("<math ", r#"<math display="block" "#, 1);
        assert!(html.contains(&block));
    }
    let pdf = notum_pdf::export(&doc.pages, &font_dir())?;
    let direct = notum_pdf::export_placed(&report.pages, &font_dir())?;
    assert!(pdf == direct, "PDF placements differ");
    Ok(())
}

#[test]
fn wide_tags_move_below_without_clipping_or_changing_pdf_placement() -> Result<()> {
    let dir = Path::new(".");
    let markup = r#"@page(custom, width: 84mm, height: 170mm, margin: 10mm)
@equation(tag: "Retry") { \boxed{T(n)=11+2n \qquad n\in\N_0} }"#;
    let (doc, report) = Document::for_output(parse_spanned(markup)?, dir, true)?;
    assert!(doc.pages[0].contains(r#"data-tag-layout="below""#));
    let pdf = notum_pdf::export(&doc.pages, &font_dir())?;
    assert!(pdf == notum_pdf::export_placed(&report.pages, &font_dir())?);
    let too_wide = markup.replace("T(n)", &"A".repeat(100));
    assert!(Document::from_source(&too_wide, dir).is_err());
    Ok(())
}
