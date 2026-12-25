//! A reused line must still acquire its current owner, line and page.
use notum_session::{Session, Update};
use notum_svg::{Document, Result};
use std::path::Path;

const BODY: &str = "The office opens at nine. Each worker collects the tickets from the shelf and walks through the hall to the pass.";

fn compare(session: &mut Session, text: &str) -> Result<Update> {
    let dir = Path::new(".");
    let change = session.update(text, dir)?;
    let expected = Document::from_source(text, dir)?;
    assert!(
        session.document().unwrap().pages == expected.pages,
        "stale SVG for {text}"
    );
    Ok(change)
}

#[test]
fn shifting_ids_and_column_regions_still_match_clean_rendering() -> Result<()> {
    let mut session = Session::default();
    let old = format!("@columns(2) {{\n{BODY}\n\n{BODY}\n}}");
    let initial = compare(&mut session, &old)?;
    assert_eq!(
        initial.paragraphs.retained, 1,
        "identical paragraphs share one entry"
    );
    let new = format!(
        "@columns(2) {{\nInsert a paragraph.\n\n{BODY}\n@pagebreak(columns: 1)\n{BODY}\n}}"
    );
    let moved = compare(&mut session, &new)?;
    assert_eq!(moved.paragraphs.reused, 1);
    assert_eq!(moved.paragraphs.retained, 2);
    let again = compare(&mut session, &old)?;
    assert_eq!(again.paragraphs.reused, 2);
    assert_eq!(again.paragraphs.retained, 1);
    assert!(session.preview(1)? == Document::from_source(&old, Path::new("."))?.preview(1)?);
    Ok(())
}

#[test]
fn incompatible_styles_and_attached_content_force_recomposition() -> Result<()> {
    let mut session = Session::default();
    for setting in [
        "margin: 25mm",
        "grid: 12.6pt",
        "optical: on",
        "hyphenate: en-us",
        "language: \"de\"",
        "features: \"liga=0\"",
        "face: bold",
        "dropcap: 2",
    ] {
        compare(&mut session, BODY)?;
        let updated = compare(&mut session, &format!("@page(A4, {setting})\n{BODY}"))?;
        assert_eq!(updated.paragraphs.reused, 0, "{setting}");
    }
    for revised in [
        format!("@paragraph(size: 14pt) {{ {BODY} }}"),
        format!("@paragraph(face: italic) {{ {BODY} }}"),
        format!("@paragraph(span: all) {{ {BODY} }}"),
        format!("{BODY}\n@footnote {{ A note on the opening. }}"),
        format!("{BODY} A calculation $q_i$ follows."),
    ] {
        compare(&mut session, BODY)?;
        let updated = compare(&mut session, &revised)?;
        assert_eq!(updated.paragraphs.retained, 0, "{revised}");
    }
    Ok(())
}

#[test]
fn repeated_hits_preserve_fallback_outlines_and_failed_edits_keep_cache() -> Result<()> {
    let mut session = Session::default();
    let original = "现在开始做米饭，四分钟后再开始准备沙拉。两道菜要一起送到客人桌上。";
    let source = format!("@paragraph(lang: \"zh-Hans\") {{ {original} }}");
    compare(&mut session, &source)?;
    let invalid = format!("{source}\n@figure(\"missing.png\") {{ Missing }}");
    assert!(session.update(&invalid, Path::new(".")).is_err());
    for suffix in ["First.", "Second.", "Third."] {
        let edit = compare(&mut session, &format!("{source}\n\n{suffix}"))?;
        assert_eq!(edit.paragraphs.reused, 1);
    }
    Ok(())
}

#[test]
fn moving_a_target_changes_earlier_links_even_at_the_same_page_count() -> Result<()> {
    let mut session = Session::default();
    let heading = r#"@section(id: "target") { Target }"#;
    let first = "See @ref(\"target\").\n@pagebreak\n";
    let a = format!("{first}{heading}\nContent.\n@pagebreak\nEnd.");
    let b = format!("{first}Content.\n@pagebreak\n{heading}\nEnd.");
    for (source, page) in [(&a, 2), (&b, 3), (&a, 2)] {
        let update = compare(&mut session, source)?;
        assert_eq!(update.pages, 3);
        assert!(!session.page_unchanged(0));
        assert!(session.document().unwrap().pages[0].contains(&format!("notum-{page}.svg#target")));
    }
    Ok(())
}

#[test]
fn column_policy_and_page_totals_match_clean_builds_after_edit_and_undo() -> Result<()> {
    let mut session = Session::default();
    let base = r#"@page(A4, footer: "Page {page} of {pages}")
@columns(3) {
A.
@paragraph(keep_next: off, widows: 2, orphans: 2) { B. }
C.

D.

E.

F.
@pagebreak(columns: 2, header: "Notes")
End.
}"#;
    compare(&mut session, base)?;
    for edit in [
        base.replace("keep_next: off", "keep_next: on"),
        base.replace("(3)", "(3, balance: off)"),
        base.replace("C.", "@columnbreak\nC."),
        base.replace("header: \"Notes\"", "footer: off"),
        base.replace("End.", "End.\n@pagebreak\nExtra."),
        base.replace("(3)", "(4, gap: 5mm)"),
    ] {
        compare(&mut session, &edit)?;
        compare(&mut session, base)?;
    }
    Ok(())
}

#[test]
fn cached_prose_tracks_fill_spacing_and_line_limits() -> Result<()> {
    let mut session = Session::default();
    let base = format!(
        "@columns(3) {{\n@paragraph(color: \"#203040\", space_after: 8pt, orphans: 1) {{ {BODY} }}\nSecond.\n}}"
    );
    compare(&mut session, &base)?;
    for edit in [
        base.replace("#203040", "#703020"),
        base.replace("8pt", "0pt"),
        base.replace("orphans: 1", "orphans: 16"),
    ] {
        compare(&mut session, &edit)?;
        compare(&mut session, &base)?;
    }
    Ok(())
}

#[test]
fn moving_a_list_item_between_levels_updates_numbers_and_indent() -> Result<()> {
    let mut session = Session::default();
    let base = "@list(ordered) {\nA\nB\nC\n}";
    compare(&mut session, base)?;
    compare(&mut session, &base.replace("B", "    B"))?;
    compare(&mut session, base)?;
    Ok(())
}
