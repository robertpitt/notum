use notum_session::Session;
use notum_svg::{Document, Result};
use std::path::Path;

#[test]
fn index_numbers_and_links_follow_edits_and_undo() -> Result<()> {
    let original = r#"@title { Manual }
@chapter(id: "intro") { Welcome }
@entry("Introduction", target: "intro")
@pagebreak
@index"#;
    let moved = original.replace("@chapter", "@pagebreak\n@chapter");
    let dir = Path::new(".");
    let mut session = Session::with_source_map();
    for (source, page) in [(original, 1), (moved.as_str(), 2), (original, 1)] {
        session.update(source, dir)?;
        let doc = session.document().unwrap();
        assert!(doc.pages == Document::from_source(source, dir)?.pages);
        let term = source.find("Introduction").unwrap();
        assert!(
            session
                .locations()
                .iter()
                .any(|loc| loc.span.contains(&term) && loc.page == page + 1)
        );
        let index = doc.pages.last().unwrap();
        assert!(index.contains(&format!(r#"aria-label="Introduction {page}""#)));
        assert!(index.contains(&format!("notum-{page}.svg#intro")));
    }
    Ok(())
}

#[test]
fn outline_locators_follow_a_moved_heading_and_undo() -> Result<()> {
    let source =
        "@outline(sections, pages: on)\n@pagebreak\n# First\nText.\n## Later {#later}\nEnd.";
    let edited = source.replace("## Later", "@pagebreak\n## Later");
    let dir = Path::new(".");
    let mut session = Session::with_source_map();
    for (src, page) in [(source, 2), (edited.as_str(), 3), (source, 2)] {
        session.update(src, dir)?;
        let doc = session.document().unwrap();
        assert_eq!(doc.pages, Document::from_source(src, dir)?.pages);
        let toc = doc.pages[0].clone();
        assert!(toc.contains(&format!(r#"aria-label="1.1 Later {page}""#)));
        assert!(toc.contains(&format!("notum-{page}.svg#later")));
        assert!(
            session
                .locations()
                .iter()
                .any(|loc| loc.page == 1
                    && &src[loc.span.clone()] == "@outline(sections, pages: on)")
        );
        assert!(session.update("@outline(sections, depth: 4)", dir).is_err());
        assert_eq!(session.document().unwrap().pages[0], toc);
    }
    Ok(())
}
