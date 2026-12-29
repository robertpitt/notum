use notum_session::Session;
use notum_svg::{Document, Result};
use std::path::Path;

#[test]
fn wrap_repeated_words_and_rebase_cached_positions() -> Result<()> {
    let mut session = Session::with_source_map();
    let dir = Path::new(".");
    let paragraph = "Café cream follows the first course. The second course is roast chicken. The last course is a warm apple pie.";
    let mut src = format!(
        "@page(custom, width: 82mm, height: 128mm, margin: 14mm)\n{paragraph}\n@pagebreak\n{paragraph}"
    );
    for expected_writes in [2, 0] {
        let update = session.update(&src, dir)?;
        assert!(update.recompiled);
        assert_eq!(update.generated_pages, expected_writes);
        let rows = session.locations();
        let last = src.rfind("apple").unwrap();
        let row = rows.iter().find(|r| r.span.contains(&last)).unwrap();
        assert_eq!(row.page, 2);
        assert!(row.y > rows.iter().find(|r| r.page == 2).unwrap().y);
        assert!(rows.iter().all(|r| src.get(r.span.clone()).is_some()));
        assert_eq!(
            session.document().unwrap().pages,
            Document::from_source(&src, dir)?.pages
        );
        src = src.replace("course. The", "course.  \n    The");
    }
    Ok(())
}

#[test]
fn table_rows_and_equation_body_have_their_own_destinations() -> Result<()> {
    let src = r#"@title { Test }
@table(caption: "Tickets") {
Order | Wait
First | 2
Second | 4
}
@pagebreak
@equation {
 x = 2
}"#;
    let mut session = Session::with_source_map();
    session.update(src, Path::new("."))?;
    let locate = |word: &str| {
        session
            .locations()
            .iter()
            .find(|r| r.span.contains(&src.find(word).unwrap()))
            .unwrap()
    };
    assert!(locate("First").y < locate("Second").y);
    assert_eq!(locate("x =").page, 2);
    Ok(())
}

#[test]
fn embedded_records_follow_the_resolved_bibliography() -> Result<()> {
    let source = include_str!("../../../examples/kitchen-sync.notum");
    let mut session = Session::with_source_map();
    session.update(source, Path::new("."))?;
    let pos = source.find("The Kitchen Pass").unwrap();
    let last_page = session.document().unwrap().pages.len();
    assert!(
        session
            .locations()
            .iter()
            .any(|r| r.page == last_page && r.span.contains(&pos))
    );
    Ok(())
}

#[test]
fn display_placements_survive_unrelated_edits() -> Result<()> {
    let dir = Path::new(".");
    let mut session = Session::default();
    let src = "First.\n@equation { x + 1 }\n@equation { y + 2 }";
    let first = session.update(src, dir)?;
    assert_eq!(first.paragraphs.math_misses, 2);
    let changed = session.update(&src.replace("First", "Second"), dir)?;
    assert_eq!(
        (changed.paragraphs.math_hits, changed.paragraphs.math_misses),
        (2, 0)
    );
    let revised = src.replace("y + 2", "y + 3");
    let last = session.update(&revised, dir)?;
    assert_eq!(
        (last.paragraphs.math_hits, last.paragraphs.math_misses),
        (1, 1)
    );
    assert_eq!(
        session.document().unwrap().pages,
        Document::from_source(&revised, dir)?.pages
    );
    Ok(())
}

#[test]
fn a_prose_edit_and_undo_reuse_a_long_run_of_equations() -> Result<()> {
    let dir = Path::new(".");
    let mut source = String::from("Opening.\n@pagebreak\n");
    for n in 1..=513 {
        source.push_str(&format!("@equation {{ x = {n} }}\n"));
    }
    let edited = source.replacen("Opening", "Résumé", 1);
    let mut session = Session::with_source_map();
    session.update(&source, dir)?;
    for text in [&edited, &source] {
        let update = session.update(text, dir)?;
        assert_eq!(update.paragraphs.math_hits, 513);
        assert_eq!(update.paragraphs.math_misses, 0);
        assert_eq!(update.generated_pages, 1);
        assert!(!session.page_unchanged(0));
        let mut clean = Session::with_source_map();
        clean.update(text, dir)?;
        assert!(session.document().unwrap().pages == clean.document().unwrap().pages);
        assert_eq!(session.locations(), clean.locations());
    }
    Ok(())
}

#[test]
fn generated_style_edit_and_undo_match_clean_pages() -> Result<()> {
    let src = r##"@style(callout, for: paragraph) { color: "#008877", size: 14pt }
@template(lab, extends: article-v1) { paragraph: callout, footer: "Test {page}/{pages}" }
@page(A4, template: lab)
@let guests = 3
@fn total(count: int) = count * 2
@define card(n: int) {
    @paragraph { Group ${n} }
    @content
}
Plain opening.
@pagebreak
@for i in 1..=guests {
    @card(i) {
        @paragraph { Café ${total(i)} }
    }
}"##;
    let dir = Path::new(".");
    let mut session = Session::with_source_map();
    let recolored = src.replace("#008877", "#bb3377");
    let more = src.replace("guests = 3", "guests = 5");
    for (rev, writes) in [
        (src, 2),
        (recolored.as_str(), 1),
        (more.as_str(), 1),
        (src, 1),
    ] {
        let update = session.update(rev, dir)?;
        assert_eq!(update.generated_pages, writes);
        let pages = &session.document().unwrap().pages;
        assert_eq!(*pages, Document::from_source(rev, dir)?.pages);
        assert!(pages[1].contains(if rev == recolored {
            "#bb3377"
        } else {
            "#008877"
        }));
        assert!(
            session
                .locations()
                .iter()
                .all(|s| rev.get(s.span.clone()).is_some())
        );
        assert!(
            session
                .locations()
                .iter()
                .any(|s| s.page == 2 && s.span.contains(&rev.rfind("Café").unwrap()))
        );
    }
    let saved = session.document().unwrap().pages.clone();
    assert!(
        session
            .update(&src.replace("total(i)", "missing(i)"), dir)
            .is_err()
    );
    assert_eq!(session.document().unwrap().pages, saved);
    Ok(())
}

#[test]
fn note_edits_reuse_other_pages_and_locate_the_margin() -> Result<()> {
    let mut session = Session::with_source_map();
    let dir = Path::new(".");
    let src = "@page(A4, margin: 20mm)\nFirst.\n@pagebreak\nSecond.\n@margin { Wait. }";
    for (word, writes) in [("Wait", 2), ("Serve", 1), ("Wait", 1)] {
        let edit = src.replace("Wait", word);
        let result = session.update(&edit, dir)?;
        assert_eq!(result.generated_pages, writes);
        assert_eq!(
            session.document().unwrap().pages,
            Document::from_source(&edit, dir)?.pages
        );
        let at = edit.find(word).unwrap();
        assert!(
            session
                .locations()
                .iter()
                .any(|r| r.page == 2 && r.x > 0.9 && r.span.contains(&at))
        );
        assert!(
            session
                .update(&edit.replace(word, &"W".repeat(100)), dir)
                .is_err()
        );
        assert_eq!(
            session.document().unwrap().pages,
            Document::from_source(&edit, dir)?.pages
        );
    }
    Ok(())
}

#[test]
fn markdown_alignment_rows_do_not_shift_preview_links() -> Result<()> {
    let body = "| Dish | Price |\n| --- | ---: |\n| **Thé** | $5 |\n| Cake | $6 |";
    for src in [
        body.to_owned(),
        format!("@table(caption: \"Menu\") {{\n{body}\n}}"),
    ] {
        let mut session = Session::with_source_map();
        session.update(&src, Path::new("."))?;
        let locate = |s: &str| {
            session
                .locations()
                .iter()
                .find(|r| r.span.contains(&src.find(s).unwrap()))
                .unwrap()
                .y
        };
        assert!(locate("Dish") < locate("Thé") && locate("Thé") < locate("Cake"));
    }
    Ok(())
}

#[test]
fn named_component_arguments_survive_reordering_edits_and_undo() -> Result<()> {
    let dir = Path::new(".");
    let mut session = Session::with_source_map();
    let src =
        "@define card(label, size) { @paragraph(size: size) { ${label} } }\n@card(\"Café\", 12pt)";
    session.update(src, dir)?;
    let initial = session.document().unwrap().pages.clone();
    let named = src.replace("\"Café\", 12pt", "size: 12pt, label: \"Café\"");
    session.update(&named, dir)?;
    assert_eq!(session.document().unwrap().pages, initial);
    let bad = named.replace("label:", "lable:");
    assert!(session.update(&bad, dir).is_err());
    assert_eq!(session.document().unwrap().pages, initial);
    let edit = named.replace("12pt", "14pt");
    session.update(&edit, dir)?;
    assert_ne!(session.document().unwrap().pages, initial);
    assert_eq!(
        session.document().unwrap().pages,
        Document::from_source(&edit, dir)?.pages
    );
    session.update(src, dir)?;
    assert_eq!(session.document().unwrap().pages, initial);
    Ok(())
}
