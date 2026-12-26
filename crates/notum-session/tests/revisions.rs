use notum_document::SourceKind;
use notum_session::SharedSession;
use std::{path::Path, sync::Arc};

#[test]
fn revised_pages_and_navigation_match_clean_builds() -> notum_svg::Result<()> {
    let dir = Path::new(".");
    let source = (0..180)
        .map(|i| format!("Chapter {i} in the café.\n\n"))
        .collect::<String>();
    let edited = source.replace("Chapter 99", "Section 99");
    let inserted = edited.replace("Chapter 72", "Added paragraph.\n\nChapter 72");
    let deleted = inserted.replace("Chapter 8 in the café.\n\n", "");
    for kind in [SourceKind::Notum, SourceKind::Markdown] {
        let mut session = SharedSession::with_source_map();
        session.update_as(&source, dir, kind)?;
        let first = session.document().unwrap().pages[0].clone();
        for (i, text) in [&edited, &inserted, &deleted, &inserted, &edited, &source]
            .into_iter()
            .enumerate()
        {
            let update = session.update_as(text, dir, kind)?;
            let revision = session.revision().unwrap();
            assert!(revision.reused_blocks() >= 175);
            assert!(Arc::ptr_eq(
                revision.parse().as_ref().unwrap(),
                session.parsed().unwrap()
            ));
            let mut clean = SharedSession::with_source_map();
            clean.update_as(text, dir, kind)?;
            assert!(session.document().unwrap().pages == clean.document().unwrap().pages);
            assert_eq!(session.locations(), clean.locations());
            if i == 0 {
                assert_eq!(update.generated_pages, 1);
                assert!(Arc::ptr_eq(&first, &session.document().unwrap().pages[0]));
            }
        }
        let good = session.parsed().unwrap().clone();
        let pages = session.document().unwrap().pages.clone();
        assert!(session.update_as("invalid\0", dir, kind).is_err());
        assert!(Arc::ptr_eq(&good, session.parsed().unwrap()));
        assert_eq!(session.revision().unwrap().source(), source);
        assert!(pages == session.document().unwrap().pages);
    }
    Ok(())
}
