#[path = "support/pdf.rs"]
mod pdf;

use notum_svg::{Document, Result, font_dir, language::parse_spanned};
use std::path::Path;

#[test]
fn referenced_theorems_and_proofs_keep_structure_across_pages() -> Result<()> {
    let source = r#"@columns(2) {
See @ref("claim"), @ref("detail") and @ref("argument").
@pagebreak
@section { Theory }
@subsection { Bounds }
@subsubsection(id: "detail") { Margins }
@theorem(id: "claim") { The **difference** is $x-y$. }
@proof(id: "argument") { Subtract $y$ from $x$ to obtain @ref("claim"). }
}"#;
    let base = Path::new(".");
    let parsed = parse_spanned(source)?;
    let html = notum_html::export(&parsed, base)?;
    assert!(html.contains(r#"<h4 id="detail" class="subsubsection">1.1.1 Margins</h4>"#));
    assert!(html.contains(r#"<p id="claim" class="theorem"><strong>Theorem 1.</strong> The <strong>difference</strong>"#));
    assert!(html.contains(r#"<p id="argument" class="proof"><em>Proof 1.</em> Subtract"#));
    let (doc, report) = Document::for_output(parsed, base, true)?;
    assert_eq!(doc.pages.len(), 2);
    let xml = roxmltree::Document::parse(&doc.pages[1])?;
    for (id, kind, label) in [
        ("detail", "subsubsection", "1.1.1"),
        ("claim", "theorem", "Theorem 1."),
        ("argument", "proof", "Proof 1."),
    ] {
        let row = xml
            .descendants()
            .find(|n| n.attribute("id") == Some(id))
            .unwrap();
        assert_eq!(row.attribute("data-kind"), Some(kind));
        assert!(row.attribute("aria-label").unwrap().starts_with(label));
        assert!(doc.pages[0].contains(&format!("notum-2.svg#{id}")));
        assert!(html.contains(&format!("href=\"#{id}\"")));
    }
    assert!(report.warnings.is_empty());
    let bytes = notum_pdf::export_placed(&report.pages, &font_dir())?;
    assert!(bytes == notum_pdf::export(&doc.pages, &font_dir())?);
    let parsed = lopdf::Document::load_mem(&bytes)?;
    assert_eq!(pdf::elements(&parsed, b"H4").count(), 1);
    for title in ["Theorem", "Proof"] {
        assert!(
            pdf::elements(&parsed, b"Div").any(|element| {
                element.get(b"T").and_then(lopdf::Object::as_str).ok() == Some(title.as_bytes())
            }),
            "missing {title}"
        );
    }
    Ok(())
}
