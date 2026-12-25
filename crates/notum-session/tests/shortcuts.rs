use notum_session::Session;
use notum_svg::{Document, Result};
use std::path::Path;

#[test]
fn scoped_typography_and_graphic_edits_match_clean_pages() -> Result<()> {
    let src = r#"# Dinner {#dinner}
@with(size: 12pt) {
    See [#dinner].
}
@draw(align: left, height: 58pt, caption: "Circle") {
    @canvas(width: 85, height: 75)
    @circle((30,30), 20)
}"#;
    let mut session = Session::with_source_map();
    let root = Path::new(".");
    let changed = src.replace("left", "right");
    let smaller = changed.replace("58pt", "52pt");
    let larger = smaller.replace("12pt", "16pt");
    let mut prior = None;
    for text in [src, &changed, &smaller, &larger, src] {
        session.update(text, root)?;
        let pages = &session.document().unwrap().pages;
        assert_eq!(*pages, Document::from_source(text, root)?.pages);
        assert_ne!(prior.as_ref(), Some(pages));
        prior = Some(pages.clone());
    }
    assert!(session.update("# Broken\nSee [#missing].", root).is_err());
    assert_eq!(prior.as_ref(), Some(&session.document().unwrap().pages));
    Ok(())
}

#[test]
fn authoring_changes_and_undo_match_clean_builds() -> Result<()> {
    let root = Path::new(".");
    let mut session = Session::with_source_map();
    let src = "@page(margin: 20mm)\n@outline(sections)\n# Menu\n- Tea\n  3. Hot\n     or cold\n- Coffee\n\n**See [prices](#menu) for $5 to $10 or $x$.**\n\n| Day | Price |\n| Mon | **$5** |";
    let mut prior = None;
    for change in [
        src.to_string(),
        src.replace("3.", "7."),
        src.replace("**See", "*See").replace("$.**", "$.*"),
        src.replace("**$5**", "$5"),
        src.to_string(),
    ] {
        session.update(&change, root)?;
        let pages = &session.document().unwrap().pages;
        assert_eq!(*pages, Document::from_source(&change, root)?.pages);
        assert_ne!(prior.as_ref(), Some(pages));
        prior = Some(pages.clone());
    }
    assert!(
        session
            .update(&src.replace("#menu", "#absent"), root)
            .is_err()
    );
    assert_eq!(prior.as_ref(), Some(&session.document().unwrap().pages));
    Ok(())
}
