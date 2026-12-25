use notum_session::Session;
use notum_svg::{Document, Result};
use std::path::Path;

#[test]
fn column_region_and_note_edits_undo_and_recovery() -> Result<()> {
    let original = "Before@footnote{Start}\n@columns(2) { Left@footnote{Tea}\n\nRight }\nAfter@footnote{Crème} and tea@footnote{Mint}.";
    let dir = Path::new(".");
    let mut session = Session::with_source_map();
    let changed = original.replace("(2)", "(3)").replace("Crème", "Café");
    for source in [original, &changed, original] {
        session.update(source, dir)?;
        let fresh = Document::from_source(source, dir)?;
        assert!(session.document().unwrap().pages == fresh.pages);
        assert!(session.update("Before@footnote{}", dir).is_err());
        assert!(session.document().unwrap().pages == fresh.pages);
    }
    Ok(())
}
