use notum_session::Session;
use notum_svg::{Document, Result};
use std::{env, fs, path::Path};

mod support;
use support::{SOURCE, cascading_edit, local_edit};

#[test]
fn kitchen_sync_recipe_edits_and_undo_only_change_the_batch_page() -> Result<()> {
    let mut session = Session::default();
    let assets = Path::new(".");
    session.update(SOURCE, assets)?;
    let original = session.preview(22)?.to_owned();
    for portions in [8, 4, 12] {
        // The second occurrence is a literal example of the declaration.
        let source = SOURCE.replacen(
            "@let portions: int = 12",
            &format!("@let portions: int = {portions}"),
            1,
        );
        let update = session.update(&source, assets)?;
        assert_eq!(update.generated_pages, 1);
        let clean = Document::from_source(&source, assets)?;
        assert_eq!(session.document().unwrap().pages, clean.pages);
        let batch = &clean.pages[21];
        assert!(batch.contains(&format!("{} g of rice", 80 * portions)));
        assert!(batch.contains(&format!("Pan {}", portions / 4)));
        assert!(!batch.contains(&format!("Pan {}", portions / 4 + 1)));
        assert_eq!(session.preview(22)?, clean.preview(22)?);
    }
    assert_eq!(session.preview(22)?, original);
    Ok(())
}

#[test]
fn same_local_cascading_and_shortened_edits_match_clean_output() -> Result<()> {
    let mut session = Session::default();
    let assets = Path::new(".");
    assert!(session.preview(1).is_err());
    let first = session.update(SOURCE, assets)?;
    assert!(first.recompiled && first.reused_pages == 0);
    assert!(first.pages >= 2);
    assert_eq!(first.generated_pages, first.pages);
    let original = session.preview(1)?.to_owned();
    assert!(first.shapes.shaped > 0);
    assert_eq!(first.shapes.reused, 0);
    let local = local_edit();
    assert_ne!(local, SOURCE);
    let clean = Document::from_source(&local, assets)?;
    let affected = session
        .document()
        .unwrap()
        .pages
        .iter()
        .zip(&clean.pages)
        .position(|(before, after)| before != after)
        .expect("fixture edit must change a page")
        + 1;
    assert!(affected > 1, "the edited paragraph should follow page one");
    let last = session.preview(affected)?.to_owned();
    let hit = session.update(SOURCE, assets)?;
    if env::var_os("NOTUM_FONT_DIR").is_none() && env::var_os("NOTUM_FALLBACK_FONTS").is_none() {
        assert!(!hit.recompiled);
    }
    assert_eq!(hit.reused_previews, 2);
    assert_eq!(session.preview(1)?, original);
    let changed = session.update(&local, assets)?;
    assert!(changed.recompiled && changed.reused_pages >= 1);
    assert_eq!(changed.reused_previews, 1);
    assert_eq!(changed.generated_pages, 1);
    assert!(session.page_unchanged(0));
    assert!(!session.page_unchanged(affected - 1));
    assert_eq!(session.preview(1)?, original);
    assert_ne!(session.preview(affected)?, last);
    assert!(changed.shapes.reused > changed.shapes.shaped);
    assert!(changed.shapes.shaped > 0);
    assert_eq!(session.document().unwrap().pages, clean.pages);
    assert_eq!(session.preview(affected)?, clean.preview(affected)?);

    let expanded = cascading_edit();
    let cascade = session.update(&expanded, assets)?;
    assert!(cascade.pages > first.pages);
    assert_eq!(cascade.generated_pages, cascade.pages);
    assert!(cascade.shapes.reused > 0);
    assert!(
        session.preview(1)? != original,
        "opening edit must invalidate page one"
    );
    let clean = Document::from_source(&expanded, assets)?;
    assert_eq!(session.document().unwrap().pages, clean.pages);
    assert_eq!(
        session.preview(cascade.pages)?,
        clean.preview(cascade.pages)?
    );
    assert!(session.update("@unknown", assets).is_err());
    assert_eq!(session.document().unwrap().pages, clean.pages);

    let short = session.update("A short article.", assets)?;
    assert_eq!(short.removed_pages, cascade.pages - 1);
    assert!(session.preview(0).is_err());
    assert!(session.preview(2).is_err());
    assert_eq!(
        session.preview(1)?,
        Document::from_source("A short article.", assets)?.preview(1)?
    );
    Ok(())
}

#[test]
fn unchanged_markup_with_changed_external_references_requires_a_new_build() -> Result<()> {
    let dir = env::temp_dir().join(format!("notum-session-{}", std::process::id()));
    fs::create_dir_all(&dir)?;
    let bib = dir.join("data.bib");
    let src = "@sources(\"data.bib\")\nRead [@x].\n@bibliography";
    let mut session = Session::default();
    for title in ["First", "Second"] {
        fs::write(
            &bib,
            format!(
                "@book{{x, author={{Able, Ada}}, title={{{title}}}, year={{2024}}, publisher={{East}}}}"
            ),
        )?;
        let change = session.update(src, &dir)?;
        assert!(change.recompiled);
        assert!(session.document().unwrap().pages[0].contains(title));
        let clean = Document::from_source(src, &dir)?;
        assert!(session.document().unwrap().pages == clean.pages);
        assert!(session.preview(1)? == clean.preview(1)?);
        if title == "Second" {
            assert!(change.shapes.reused > 0 && change.shapes.shaped > 0);
        }
    }
    fs::remove_file(bib)?;
    assert!(session.update(src, &dir).is_err());
    fs::remove_dir(dir)?;
    Ok(())
}

#[test]
fn relocating_multilingual_runs_rebuilds_source_order_and_reuses_placements() -> Result<()> {
    let dir = Path::new(".");
    let ar = r#"@paragraph(lang: "ar") { ابدأ بتحضير الأرز الآن. }"#;
    let zh = r#"@paragraph(lang: "zh-Hans") { 现在开始做米饭。 }"#;
    let mut session = Session::default();
    let before = format!("{ar}\n{zh}");
    let first = session.update(&before, dir)?;
    let preview = session.preview(1)?.to_owned();
    let after = format!("{zh}\n{ar}");
    let moved = session.update(&after, dir)?;
    assert_eq!(moved.shapes.reused, first.shapes.retained);
    assert_eq!(moved.shapes.shaped, 0);
    assert_eq!(moved.reused_previews, 0);
    let clean = Document::from_source(&after, dir)?;
    assert!(session.document().unwrap().pages == clean.pages);
    assert!(session.preview(1)? == clean.preview(1)?);
    assert!(session.preview(1)? != preview);
    Ok(())
}

#[test]
fn plot_area_and_guide_edits_match_clean_builds_and_survive_invalid_input() -> Result<()> {
    let base = Path::new(".");
    let original =
        "Introduction\n@pagebreak\n@plot {\n@area(x, baseline: 0, color: teal)\n@guide(x: 1)\n}";
    let shaded = original.replace("baseline: 0", "baseline: 1");
    let moved = shaded.replace("x: 1", "x: 2");
    let mut session = Session::default();
    session.update(original, base)?;
    for src in [shaded.as_str(), moved.as_str(), shaded.as_str(), original] {
        let edit = session.update(src, base)?;
        assert_eq!(edit.reused_pages, 1);
        let clean = Document::from_source(src, base)?;
        assert_eq!(session.document().unwrap().pages, clean.pages);
        let preview = clean.preview(2)?;
        assert_eq!(session.preview(2)?, preview);
        assert!(
            session
                .update(&src.replace("baseline:", "baseline: x +"), base)
                .is_err()
        );
        assert_eq!(session.preview(2)?, preview);
    }
    Ok(())
}

#[test]
fn drawing_label_size_edit_and_undo_preserve_the_previous_good_preview() -> Result<()> {
    let base = Path::new(".");
    let source = "@draw {\n@canvas(width: 200, height: 70)\n@label((100,35), $x_i$, size: 10pt)\n}";
    let larger = source.replace("10pt", "20pt");
    let mut session = Session::default();
    session.update(source, base)?;
    for revision in [larger.as_str(), source] {
        let before = session.preview(1)?.to_vec();
        session.update(revision, base)?;
        let clean = Document::from_source(revision, base)?;
        assert_eq!(session.document().unwrap().pages, clean.pages);
        assert_ne!(session.preview(1)?, before);
        let preview = clean.preview(1)?;
        assert!(
            session
                .update(&source.replace("10pt", "100pt"), base)
                .is_err()
        );
        assert_eq!(session.preview(1)?, preview);
    }
    Ok(())
}

#[test]
fn path_mesh_and_label_edits_match_clean_builds_and_undo() -> Result<()> {
    let base = Path::new(".");
    let source = r#"@draw(alt: "Chart") {
@canvas(width: 160, height: 100)
@mesh("0,0 40,0;0,40 40,40", "teal")
@path("M 10 10 Q 20 60 50 50")
@label((85,50), $x_i$, color: red, rotate: -45)
}"#;
    let mut session = Session::default();
    session.update(source, base)?;
    for change in [
        source.replace("Chart", "Chart & legend"),
        source.replace("teal", "blue"),
        source.replace("20 60", "70 60"),
        source.replace("red", "blue"),
        source.replace("-45", "45"),
    ] {
        for revision in [change.as_str(), source] {
            let previous = session.preview(1)?.to_vec();
            let previous_svg = session.document().unwrap().pages[0].clone();
            session.update(revision, base)?;
            let clean = Document::from_source(revision, base)?;
            assert_eq!(session.document().unwrap().pages, clean.pages);
            assert!(clean.pages[0] != previous_svg);
            // Alternative text changes the accessible SVG without changing any pixels.
            assert_eq!(session.preview(1)? == previous, change.contains("legend"));
            assert!(session.update(&revision.replace("Q", "bad"), base).is_err());
            assert_eq!(session.preview(1)?, clean.preview(1)?);
        }
    }
    Ok(())
}

#[test]
fn circuit_edits_reuse_only_unchanged_pages_and_recover_from_a_bad_pin() -> Result<()> {
    let base = Path::new(".");
    let original = r#"Introduction
@pagebreak
@draw(alt: "Logic output") {
    @gate(U1, (50, 50), type: and)
    @resistor(U1.out, (140,50), name: R1)
    @net(R1.b, OUT)
}"#;
    let mut session = Session::with_source_map();
    session.update(original, base)?;
    for change in [
        original.replace("R1", "R2"),
        original.replace("type: and", "type: nor, rotate: 90"),
    ] {
        for source in [change.as_str(), original] {
            let before = session.preview(2)?.to_owned();
            let edit = session.update(source, base)?;
            assert_eq!((edit.generated_pages, edit.reused_pages), (1, 1));
            let clean = Document::from_source(source, base)?;
            assert_eq!(session.document().unwrap().pages, clean.pages);
            let preview = clean.preview(2)?;
            // Renaming a component only changes its metadata.
            assert_eq!(preview == before, change.contains("R2"));
            assert!(
                session
                    .update(&source.replace("U1.out", "U1.bad"), base)
                    .is_err()
            );
            assert_eq!(session.document().unwrap().pages, clean.pages);
            assert_eq!(session.preview(2)?, preview);
        }
    }
    Ok(())
}
