use notum_session::Session;
use notum_svg::{Document, Result};
use std::path::Path;

#[test]
fn spanned_boxes_share_gutters_and_reuse_matches_clean_geometry() -> Result<()> {
    let src = r#"@master(menu) { widths: [20%,50%,30%], gap: 4mm, regions: [[title,title,number],[price,dish,notes]], header: "Menu", footer: off }
@page(A4, master: menu, margin: 20mm)
@grid(master: menu) {
    @region(dish) { Café }
    @region(number) { Issue }
    @region(notes) { Served }
    @region(title) { Déjeuner }
    @region(price) { Cost }
}"#;
    let dir = Path::new(".");
    let mut session = Session::with_source_map();
    let changed = src.replace("20%,50%,30%", "25%,30%,45%");
    for (source, share) in [(src, 0.7), (changed.as_str(), 0.55), (src, 0.7)] {
        session.update(source, dir)?;
        assert_eq!(
            session.document().unwrap().pages,
            Document::from_source(source, dir)?.pages
        );
        let locate = |word: &str| {
            session
                .locations()
                .iter()
                .find(|r| r.span.contains(&source.find(word).unwrap()))
                .unwrap()
        };
        let top = locate("Issue");
        let bottom = locate("Served");
        assert!(top.y < bottom.y);
        assert!((top.x - bottom.x).abs() < 1e-8);
        assert!(
            (top.x - ((20. + 162. * share + 8.) / 210.)).abs() < 1e-6,
            "{}",
            top.x
        );
        assert!(locate("Café").x < bottom.x);
    }
    let good = session.document().unwrap().pages.clone();
    assert!(
        session
            .update(&src.replace("region(price)", "region(bad)"), dir)
            .is_err()
    );
    assert_eq!(session.document().unwrap().pages, good);
    Ok(())
}

#[test]
fn repeated_grid_pages_and_master_changes_reflow_cleanly() -> Result<()> {
    let source = r#"@master(newspaper) { widths: [35%,65%], gap: 5mm, header: "First", footer: "{page} of {pages}" }
@master(reverse, extends: newspaper) { widths: [65%,35%], header: "Second" }
@page(A4, margin: 20mm, master: newspaper)
@columns(master: newspaper) {
    First article.
    @columnbreak
    Continuation.
    @pagebreak(master: reverse)
    Later article.
    @columnbreak
    Results.
    @pagebreak(columns: 1)
    @grid(columns: 3) {
        @for i in 1..=240 { @cell { Item ${i} } }
    }
}"#;
    let mut session = Session::with_source_map();
    let dir = Path::new(".");
    let changed = source.replace("65%,35%", "50%,50%");
    for (src, share) in [(source, 0.65), (changed.as_str(), 0.5), (source, 0.65)] {
        session.update(src, dir)?;
        let pages = &session.document().unwrap().pages;
        assert_eq!(*pages, Document::from_source(src, dir)?.pages);
        assert!(pages.len() >= 4);
        let result = session
            .locations()
            .iter()
            .find(|r| r.span.contains(&src.find("Results.").unwrap()))
            .unwrap();
        assert_eq!(result.page, 2);
        assert!((result.x - (20. + 165. * share + 5.) / 210.).abs() < 1e-6);
    }
    Ok(())
}
