//! Project-relative includes refresh independently of the open root document.
use notum_session::Session;
use notum_svg::Result;
use std::{env, fs};

#[test]
fn included_edits_and_errors_are_mapped_to_the_root_directive() -> Result<()> {
    let dir = env::temp_dir().join(format!("notum-include-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let chapter = dir.join("chapters");
    fs::create_dir(&chapter)?;
    let first = chapter.join("one.notum");
    let child = dir.join("details.notum");
    fs::write(
        &first,
        "@section(id: \"section\") { Methods }\n@include(\"details.notum\")\n",
    )?;
    fs::write(&child, "Early revision.\n")?;
    let root = "See @ref(\"section\").\n@pagebreak\n@include(\"chapters/one.notum\")\n";
    let mut session = Session::with_source_map();
    session.update(root, &dir)?;
    assert_eq!(session.document().unwrap().pages.len(), 2);
    assert!(session.document().unwrap().pages[1].contains("Early revision"));
    let offset = root.find("chapters").unwrap();
    assert!(
        session
            .locations()
            .iter()
            .any(|l| l.span.contains(&offset) && l.page == 2)
    );
    fs::write(&child, "Later revision.\n")?;
    let change = session.update(root, &dir)?;
    assert!(change.recompiled);
    let good = session.document().unwrap().pages.clone();
    assert!(good[1].contains("Later revision"));
    fs::write(&child, "@include(\"chapters/one.notum\")\n")?;
    assert!(session.update(root, &dir).is_err());
    assert_eq!(session.document().unwrap().pages, good);
    fs::remove_file(&child)?;
    assert!(session.update(root, &dir).is_err());
    assert_eq!(session.document().unwrap().pages, good);
    fs::remove_file(&first)?;
    fs::remove_dir(&chapter)?;
    fs::remove_dir(dir)?;
    Ok(())
}

#[test]
fn include_is_literal_in_code_and_cannot_escape_the_project() -> Result<()> {
    let dir = env::temp_dir().join(format!("notum-boundary-{}", std::process::id()));
    fs::create_dir(&dir)?;
    fs::create_dir(dir.join("nested"))?;
    fs::write(dir.join("safe.notum"), "Safe.")?;
    let mut session = Session::default();
    session.update("@code {\n@include(\"missing.notum\")\n}", &dir)?;
    assert!(session.document().unwrap().pages[0].contains("missing.notum"));
    assert!(
        session
            .update("@include(\"nested/../safe.notum\")", &dir)
            .is_err()
    );
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("safe.notum", dir.join("alias.notum"))?;
        assert!(session.update("@include(\"alias.notum\")", &dir).is_err());
        fs::remove_file(dir.join("alias.notum"))?;
    }
    fs::remove_file(dir.join("safe.notum"))?;
    fs::remove_dir(dir.join("nested"))?;
    fs::remove_dir(dir)?;
    Ok(())
}
