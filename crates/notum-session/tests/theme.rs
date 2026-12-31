use notum_session::Session;
use notum_svg::{Document, Result};
use std::path::Path;

#[test]
fn theme_edits_and_undo_match_clean_pages_and_bad_style_keeps_preview() -> Result<()> {
    let root = Path::new(".");
    let original = "@theme(article) { section { color: teal } draw { stroke: 1pt } }\n# A\nText.\n@draw {\n@line((0,0), (60,20))\n}";
    let changed = original.replace("teal", "red");
    let thicker = changed.replace("1pt", "3pt");
    let report = thicker.replace("article", "report");
    let mut session = Session::with_source_map();
    let mut last = None;
    for text in [original, &changed, &thicker, &report, original] {
        session.update(text, root)?;
        let pages = &session.document().unwrap().pages;
        assert_eq!(pages, &Document::from_source(text, root)?.pages);
        assert_ne!(last.as_ref(), Some(pages));
        last = Some(pages.clone());
    }
    assert!(
        session
            .update(&original.replace("teal", "unknown"), root)
            .is_err()
    );
    assert_eq!(last.as_ref(), Some(&session.document().unwrap().pages));
    Ok(())
}

#[test]
fn typography_and_path_changes_match_clean_rebuilds() -> Result<()> {
    let root = Path::new(".");
    let original = r##"@page(font: pagella, math_font: pagella, link_color: "#000073", margin_x: 22mm, margin_y: 18mm, header_center: "Title", footer_right: "{page}")
@section { Section }
@theorem(name: "Claim", numbering: section, id: st) { A result. }
See @ref(st) and the integral.
@equation(space_before: 2pt, tag_size: 8pt) { \int_0^1 x dx }
@draw {
@canvas(width: 150, height: 100)
@path("M 10 10 L 50 50", name: example)
@usepath(example, dx: 40)
}"##;
    let mut session = Session::with_source_map();
    session.update(original, root)?;
    let baseline = session.document().unwrap().pages.clone();
    for (key, value) in [
        ("font: pagella,", "font: latin-modern,"),
        ("math_font: pagella", "math_font: latin-modern"),
        ("#000073", "#990022"),
        ("22mm", "20mm"),
        ("18mm", "19mm"),
        ("Title", "Edited"),
        ("Claim", "Lemma"),
        ("2pt", "5pt"),
        ("dx: 40", "dx: 20"),
    ] {
        let source = original.replace(key, value);
        session.update(&source, root)?;
        let pages = &session.document().unwrap().pages;
        assert_ne!(pages, &baseline, "{key}");
        assert_eq!(pages, &Document::from_source(&source, root)?.pages);
        session.update(original, root)?;
        assert_eq!(session.document().unwrap().pages, baseline);
    }
    for bad in ["missing", "../escape"] {
        assert!(
            session
                .update(&original.replace("pagella", bad), root)
                .is_err()
        );
        assert_eq!(session.document().unwrap().pages, baseline);
    }
    Ok(())
}

#[test]
fn switching_release_themes_reuses_only_matching_pages() -> Result<()> {
    let root = Path::new(".");
    let mut session = Session::with_source_map();
    let mut previous = None;
    for theme in [
        "article", "report", "book", "letter", "slides", "letter", "book", "report", "article",
    ] {
        let source =
            format!("@theme({theme})\n# Étude {{#part}}\nSee [#part].\n@pagebreak\nMore text.");
        session.update(&source, root)?;
        let pages = &session.document().unwrap().pages;
        assert_eq!(pages, &Document::from_source(&source, root)?.pages);
        assert_ne!(previous.as_ref(), Some(pages));
        previous = Some(pages.clone());
    }
    assert!(session.update("@theme(unknown)\nHello", root).is_err());
    assert_eq!(previous.as_ref(), Some(&session.document().unwrap().pages));
    Ok(())
}
