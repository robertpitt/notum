//! A successful revision must invalidate stale first-page pixels, including
//! changes that leave the manuscript and resource paths byte-identical.
use notum_session::Session;
use notum_svg::{Document, Result};
use std::{env, fs, path::Path, process::Command};

fn refreshed(session: &mut Session, src: &str, project: &Path) -> Result<Vec<u8>> {
    let change = session.update(src, project)?;
    assert!(change.recompiled);
    assert_eq!(change.pages, 1);
    assert_eq!(change.reused_previews, 0);
    let clean = Document::from_source(src, project)?;
    assert!(
        session.document().unwrap().pages == clean.pages,
        "stale SVG"
    );
    let png = session.preview(1)?.to_owned();
    assert!(png == clean.preview(1)?, "stale PNG");
    Ok(png)
}

#[test]
fn editing_external_figure_in_place_invalidates_preview() -> Result<()> {
    let dir = env::temp_dir().join(format!("notum-figure-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let path = dir.join("chart.svg");
    let mut session = Session::default();
    let source = r#"@figure("chart.svg", width: 50%, alt: "One bar") { Traffic }"#;
    let mut draw = |color: &str| -> Result<Vec<u8>> {
        fs::write(
            &path,
            format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="40"><rect x="1" y="3" width="65" height="25" fill="{color}"/></svg>"#
            ),
        )?;
        refreshed(&mut session, source, &dir)
    };
    let before = draw("#116655")?;
    let after = draw("#883311")?;
    assert!(
        before != after,
        "same-length SVG change did not affect pixels"
    );
    fs::remove_file(path)?;
    assert!(session.update(source, &dir).is_err());
    assert!(session.preview(1)? == after, "lost last good preview");
    fs::remove_dir(dir)?;
    Ok(())
}

#[test]
fn changing_citation_style_and_reverting_matches_clean_previews() -> Result<()> {
    let mut session = Session::default();
    let mut style = |name: &str| {
        let src = format!(
            r#"@sources {{
  @book{{pass, author={{Vale, Ada}}, title={{The Pass}}, year={{2023}}, publisher={{East}}}}
}}
Read [@pass].
@bibliography(style: {name})"#
        );
        refreshed(&mut session, &src, Path::new("."))
    };
    let numeric = style("ieee")?;
    let author_date = style("apa")?;
    assert!(numeric != author_date, "style edit did not affect pixels");
    assert!(
        numeric == style("ieee")?,
        "reverting the style changed pixels"
    );
    Ok(())
}

#[test]
fn replacing_a_font_at_the_same_path_invalidates_preview() -> Result<()> {
    // Set the override only in a child so concurrent tests keep their own fonts.
    const CHILD: &str = "NOTUM_SESSION_TEST_FONTS";
    if env::var_os(CHILD).is_none() {
        let dir = env::temp_dir().join(format!("notum-font-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let output = Command::new(env::current_exe()?)
            .args([
                "--exact",
                "replacing_a_font_at_the_same_path_invalidates_preview",
            ])
            .current_dir(&dir)
            .env(CHILD, "1")
            .env("NOTUM_FONT_DIR", "faces")
            .env_remove("NOTUM_FALLBACK_FONTS")
            .output()?;
        let exercised = dir.join("faces/lmroman10-regular.otf").is_file();
        fs::remove_dir_all(&dir)?;
        assert!(
            output.status.success() && exercised,
            "child font test failed\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return Ok(());
    }

    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../notum-fonts/assets");
    let faces = Path::new("faces");
    fs::create_dir(faces)?;
    for file in [
        "lmroman10-regular.otf",
        "lmroman10-bold.otf",
        "lmroman10-italic.otf",
        "latinmodern-math.otf",
    ] {
        fs::copy(assets.join(file), faces.join(file))?;
    }
    let mut session = Session::default();
    let src = "One long sentence about the kitchen staff, whose duties vary by the day and the hour, under two different fonts.";
    let regular = refreshed(&mut session, src, Path::new("."))?;
    fs::copy(
        assets.join("lmroman10-italic.otf"),
        faces.join("lmroman10-regular.otf"),
    )?;
    let italic = refreshed(&mut session, src, Path::new("."))?;
    assert!(regular != italic, "font edit did not affect pixels");
    Ok(())
}

#[test]
fn feature_and_language_changes_cannot_reuse_an_incompatible_run() -> Result<()> {
    let project = Path::new(".");
    let mut session = Session::default();
    let article = r#"@page(A4, language: "en", features: {liga: 1})
The office opens.
@paragraph(lang: "fr") { Écart entre les lignes. }"#;
    let first = session.update(article, project)?;
    assert_eq!(first.shapes.reused, 0);
    let edited = article.replace("opens", "closes");
    let local = session.update(&edited, project)?;
    assert_eq!(local.shapes.shaped, 1);
    assert!(local.shapes.reused > 0);
    let switched = edited.replace("fr", "de");
    let language = session.update(&switched, project)?;
    assert!(language.shapes.reused > 0);
    assert!(language.shapes.shaped > 1);
    let clean = Document::from_source(&switched, project)?;
    assert!(session.document().unwrap().pages == clean.pages);
    let changed = switched.replace("liga: 1", "liga: 0");
    let style = session.update(&changed, project)?;
    assert_eq!(style.shapes.reused, 0);
    assert!(style.shapes.shaped > 0);
    let clean = Document::from_source(&changed, project)?;
    assert!(session.document().unwrap().pages == clean.pages);
    assert!(session.preview(1)? == clean.preview(1)?);
    // Fail inside layout after shaping has already begun. A failed layout
    // must not displace the committed generation of the cache.
    let bad = format!("{article}\n@figure(\"missing.png\") {{ Missing }}");
    assert!(session.update(&bad, project).is_err());
    assert!(session.preview(1)? == clean.preview(1)?);
    let recovered = session.update(&changed.replace("closes", "opens"), project)?;
    assert_eq!(recovered.shapes.shaped, 1);
    assert_eq!(recovered.shapes.reused + 1, style.shapes.retained);
    Ok(())
}

#[test]
fn editing_csv_refreshes_chart_and_preserves_last_good_preview() -> Result<()> {
    let dir = env::temp_dir().join(format!("notum-chart-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let path = dir.join("scores.csv");
    let src = r#"@data(id: scores, source: "scores.csv")
@chart(data: scores, caption: "Scores", type: bar) {
    @x("Team")
    @series("Points")
}"#;
    let mut session = Session::with_source_map();
    fs::write(&path, "Team,Points,Private\n\"A,B\",2,hidden\nC,5,hidden")?;
    let before = refreshed(&mut session, src, &dir)?;
    assert!(
        session
            .locations()
            .iter()
            .any(|l| l.span.contains(&src.find("scores.csv").unwrap()))
    );
    let svg = &session.document().unwrap().pages[0];
    assert!(svg.contains("A,B") && !svg.contains("hidden"));
    fs::write(&path, "Team,Points,Private\n\"A,B\",4,hidden\nC,5,hidden")?;
    let after = refreshed(&mut session, src, &dir)?;
    assert!(before != after);
    fs::write(&path, "Team,Points\nC,NaN")?;
    assert!(session.update(src, &dir).is_err());
    assert!(session.preview(1)? == after);
    fs::remove_file(path)?;
    fs::remove_dir(dir)?;
    Ok(())
}

#[test]
fn graph_data_edit_is_local_and_invalid_csv_keeps_last_revision() -> Result<()> {
    let dir = env::temp_dir().join(format!("notum-graph-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let path = dir.join("links.csv");
    let src = r#"@data(id: routes, source: "links.csv")
@graph(data: routes, layout: force, caption: "Delivery") {
    @edge(from: "Source", to: "Target")
}
@pagebreak
This page is independent."#;
    let mut session = Session::with_source_map();
    let first = "Source,Target,Private\nA&B,Table,hidden\nTable,Pass,hidden";
    fs::write(&path, first)?;
    session.update(src, &dir)?;
    let before = session.document().unwrap().pages.clone();
    assert!(
        before[0].contains("graph-data")
            && before[0].contains("A&amp;B")
            && !before[0].contains("hidden")
    );
    fs::write(&path, first.replace("Table", "Booth"))?;
    let change = session.update(src, &dir)?;
    assert_eq!(change.reused_pages, 1);
    let last = session.document().unwrap().pages.clone();
    fs::write(&path, "Source,Other\nA,B")?;
    assert!(session.update(src, &dir).is_err());
    assert_eq!(session.document().unwrap().pages, last);
    fs::write(&path, first)?;
    session.update(src, &dir)?;
    assert_eq!(session.document().unwrap().pages, before);
    fs::remove_file(path)?;
    fs::remove_dir(dir)?;
    Ok(())
}

#[test]
fn editing_a_plot_reuses_drawing_and_rejects_invalid_function() -> Result<()> {
    let src = r#"@draw(caption: "Circle") {
    @circle((15, 15), 10)
}
@pagebreak
@plot(domain: -3..=3, range: -2..=2, caption: "Curve") {
    @function(sin(x))
}"#;
    let mut session = Session::with_source_map();
    let root = Path::new(".");
    session.update(src, root)?;
    let changed = src.replace("sin(x)", "cos(x)");
    let revision = session.update(&changed, root)?;
    assert_eq!(revision.reused_pages, 1);
    assert!(
        session
            .locations()
            .iter()
            .any(|l| l.page == 2 && l.span.contains(&changed.find("cos(x)").unwrap()))
    );
    let good = session.document().unwrap().pages.clone();
    assert!(
        session
            .update(&changed.replace("cos(x)", "cos("), root)
            .is_err()
    );
    assert_eq!(session.document().unwrap().pages, good);
    Ok(())
}

#[test]
fn markdown_image_appearing_and_disappearing_rechecks_the_same_source() -> Result<()> {
    let dir = env::temp_dir().join(format!("notum-md-image-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let path = dir.join("chart.svg");
    let src = "# Test\n\n![Chart](chart.svg)";
    let mut session = Session::with_source_map();
    let fallback = refreshed(&mut session, src, &dir)?;
    fs::write(
        &path,
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="20"><rect width="80" height="20" fill="#116655"/></svg>"##,
    )?;
    let rendered = refreshed(&mut session, src, &dir)?;
    assert_ne!(fallback, rendered);
    fs::remove_file(path)?;
    assert_eq!(fallback, refreshed(&mut session, src, &dir)?);
    assert!(
        session
            .update(r#"@figure("chart.svg") { Chart }"#, &dir)
            .is_err()
    );
    fs::remove_dir(dir)?;
    Ok(())
}

#[test]
fn fenced_code_reflows_and_recovers_after_an_unfinished_edit() -> Result<()> {
    let dir = Path::new(".");
    let mut session = Session::default();
    let src = "@code(frame: on, numbers: on)\n~~~\n@paragraph {\n@include(\"absent.notum\")\n~~~";
    let initial = refreshed(&mut session, src, dir)?;
    let changed = src.replace("paragraph", "title");
    let edited = refreshed(&mut session, &changed, dir)?;
    assert!(initial != edited);
    let unfinished = changed.trim_end_matches('~');
    assert!(session.update(unfinished, dir).is_err());
    assert!(session.preview(1)? == edited);
    assert!(refreshed(&mut session, src, dir)? == initial);
    Ok(())
}
