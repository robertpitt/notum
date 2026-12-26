#[path = "support/pdf.rs"]
mod pdf;

use notum_svg::{Document, Result, font_dir, language::parse_spanned};
use std::path::Path;

#[test]
fn outline_and_index_link_the_same_targets_in_reflowable_and_fixed_outputs() -> Result<()> {
    let source = r#"@title { Field manual }
@outline(sections)
@pagebreak
@chapter(id: "intro") { Get started }
@section { Steps }
@subsection { Kitchens }
@subsubsection(id: "detail") { Bread }
Read @ref("notes").
@pagebreak
@appendix(id: "notes") { Recipes }
@section { Timings }
See @ref("intro").
@entry("Wheat", target: "notes")
@entry("Wheat", target: "detail")
@entry("Bread & butter", target: "intro")
@pagebreak
@index"#;
    let base = Path::new(".");
    let parsed = parse_spanned(source)?;
    let html = notum_html::export(&parsed, base)?;
    assert!(html.contains(r#"<h5 id="detail" class="subsubsection">1.1.1.1 Bread</h5>"#));
    let index = html.split_once(r#"role="doc-index""#).unwrap().1;
    assert!(index.contains("Bread &amp; butter"));
    assert!(index.contains(
        r##"Wheat <a href="#detail">Section 1.1.1.1</a>, <a href="#notes">Appendix A</a>"##
    ));
    let (doc, report) = Document::for_output(parsed, base, true)?;
    assert_eq!(doc.pages.len(), 4);
    for id in [
        "notum-2.svg#intro",
        "notum-2.svg#detail",
        "notum-3.svg#notes",
    ] {
        assert!(doc.pages[0].contains(id), "outline omitted {id}");
        assert!(doc.pages[3].contains(id), "index omitted {id}");
    }
    let index = roxmltree::Document::parse(&doc.pages[3])?;
    let lines: Vec<_> = index
        .descendants()
        .filter(|n| n.attribute("data-kind") == Some("index-entry"))
        .filter_map(|n| n.attribute("aria-label"))
        .collect();
    assert_eq!(lines, ["Bread & butter 2", "Wheat 2, 3"]);
    assert!(report.warnings.is_empty());
    let pdf = notum_pdf::export_placed(&report.pages, &font_dir())?;
    assert!(pdf == notum_pdf::export(&doc.pages, &font_dir())?);
    let parsed = lopdf::Document::load_mem(&pdf)?;
    assert_eq!(pdf::elements(&parsed, b"H5").count(), 1);
    Ok(())
}

#[test]
fn wrapped_index_locators_keep_logical_order_across_columns() -> Result<()> {
    use std::fmt::Write;
    let mut source = String::from("@columns(1) {\n");
    for i in 1..=12 {
        writeln!(
            source,
            r#"@chapter(id: "c{i}") {{ Book {i} }}
Some text."#
        )?;
        if i < 12 {
            writeln!(source, "@pagebreak")?;
        }
    }
    writeln!(source, "@pagebreak(columns: 3)")?;
    for i in (1..=12).rev() {
        writeln!(source, r#"@entry("Books", target: "c{i}")"#)?;
    }
    source.push_str("@index\n}");
    let doc = Document::from_source(&source, Path::new("."))?;
    assert_eq!(doc.pages.len(), 13);
    let index = roxmltree::Document::parse(&doc.pages[12])?;
    let rows: Vec<_> = index
        .descendants()
        .filter(|n| n.attribute("data-kind") == Some("index-entry"))
        .filter_map(|n| n.attribute("aria-label"))
        .collect();
    assert!(rows.len() > 1);
    assert_eq!(
        rows.join(" "),
        "Books 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12"
    );
    for i in 1..=12 {
        assert!(doc.pages[12].contains(&format!("notum-{i}.svg#c{i}\"")));
    }
    Ok(())
}

#[test]
fn paged_outline_wraps_and_links_only_fixed_page_locators() -> Result<()> {
    use std::fmt::Write;
    let mut source = String::from(
        r#"@page(margin: 20mm)
@columns(2) { @outline(sections, pages: on, depth: 2) }
@pagebreak
# Start
## A long title that wraps across lines in a narrow column of the table of contents {#long}
### Hidden
Example.
"#,
    );
    for n in 3..=10 {
        writeln!(source, "@pagebreak\nPage {n}.")?;
    }
    source.push_str("# End {#end}\nDone.");
    let base = Path::new(".");
    let parsed = parse_spanned(&source)?;
    let html = notum_html::export(&parsed, base)?;
    let contents = html.split_once("<h2 ").unwrap().0;
    assert!(contents.contains("href=\"#long\""));
    assert!(!contents.contains("Hidden"));
    assert!(!contents.contains("End 10"));
    let (doc, report) = Document::for_output(parsed, base, true)?;
    let first = &doc.pages[0];
    assert_eq!(first.matches("data-role=\"leaders\"").count(), 3);
    assert_eq!(first.matches("notum-2.svg#long\"").count(), 2);
    assert!(first.contains("aria-label=\"2 End 10\""));
    assert!(report.warnings.is_empty());
    assert!(
        notum_pdf::export_placed(&report.pages, &font_dir())?
            == notum_pdf::export(&doc.pages, &font_dir())?
    );
    Ok(())
}
